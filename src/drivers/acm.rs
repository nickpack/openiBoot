//! Abstract Control Model (USB CDC-ACM) driver.
//!
//! Port of `acm/acm.c`.  The driver registers a CDC-ACM-like interface on the
//! Synopsys USB device controller, bridges the USB bulk endpoints to the
//! OpeniBoot command console, and supports chunked `sendfile` / `recvfile`
//! transfers.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::commands;
use crate::drivers::usb_synopsys::{
    self as usb, USBDirection::USBIn, USBDirection::USBOut, USBSetupPacket, USBSpeed,
    USBTransferType::USBBulk, USB_GET_DESCRIPTOR,
};
use crate::error;
use crate::printf;
use crate::tasks;
use crate::util;
use core::sync::atomic::{AtomicI32, Ordering};
use crate::alloc::sync::{Mutex, MutexGuard, OnceLock};

pub const ACM_BUFFER_SIZE: usize = 1024;
pub const ACM_EP_SEND: u8 = 1;
pub const ACM_EP_RECV: u8 = 2;

/// Mirrors the C global `int acm_is_ready`.
pub static ACM_IS_READY: AtomicI32 = AtomicI32::new(0);

#[repr(align(64))]
struct DmaBuffer {
    data: [u8; ACM_BUFFER_SIZE],
}

impl DmaBuffer {
    fn new() -> Self {
        DmaBuffer {
            data: [0u8; ACM_BUFFER_SIZE],
        }
    }
}

struct AcmState {
    send_buffer: Option<Box<DmaBuffer>>,
    recv_buffer: Option<Box<DmaBuffer>>,
    file_ptr: *mut u8,
    file_recv_left: i32,
    file_send_left: i32,
    usb_mps: i32,
    busy: bool,
    is_ready: bool,
    prev_printf_handler: Option<util::PrintfHandler>,
    printf_handler_installed: bool,
}

unsafe impl Send for AcmState {}

impl AcmState {
    fn new() -> Self {
        AcmState {
            send_buffer: None,
            recv_buffer: None,
            file_ptr: core::ptr::null_mut(),
            file_recv_left: 0,
            file_send_left: 0,
            usb_mps: 0,
            busy: false,
            is_ready: false,
            prev_printf_handler: None,
            printf_handler_installed: false,
        }
    }

    fn ensure_buffers(&mut self) {
        if self.send_buffer.is_none() {
            self.send_buffer = Some(Box::new(DmaBuffer::new()));
        }
        if self.recv_buffer.is_none() {
            self.recv_buffer = Some(Box::new(DmaBuffer::new()));
        }
    }

    fn send_ptr(&mut self) -> *mut u8 {
        self.ensure_buffers();
        self.send_buffer.as_mut().unwrap().data.as_mut_ptr()
    }

    fn recv_ptr(&mut self) -> *mut u8 {
        self.ensure_buffers();
        self.recv_buffer.as_mut().unwrap().data.as_mut_ptr()
    }
}

static ACM_STATE: OnceLock<Mutex<AcmState>> = OnceLock::new();
static ACM_PARSE_TASK: OnceLock<Mutex<Option<Box<tasks::TaskDescriptor>>>> = OnceLock::new();

fn acm_state() -> &'static Mutex<AcmState> {
    ACM_STATE.get_or_init(|| Mutex::new(AcmState::new()))
}

fn lock_acm() -> MutexGuard<'static, AcmState> {
    acm_state().lock().unwrap()
}

fn parse_task_slot() -> &'static Mutex<Option<Box<tasks::TaskDescriptor>>> {
    ACM_PARSE_TASK.get_or_init(|| Mutex::new(None))
}

fn set_ready(ready: bool) {
    ACM_IS_READY.store(ready as i32, Ordering::Relaxed);
    lock_acm().is_ready = ready;
}

pub fn acm_is_ready() -> bool {
    ACM_IS_READY.load(Ordering::Relaxed) != 0
}

fn send_file_bulk(data: *mut u8, amount: i32) {
    if amount > 0 {
        usb::usb_send_bulk(ACM_EP_SEND, data, amount);
    }
}

/// Port of `acm_send`.  Called from the endpoint-sent callback and whenever
/// new console output is available.
pub fn acm_send() -> i32 {
    let mut finish_ptr: Option<*mut u8> = None;

    let (send_ptr, amount) = {
        let mut s = lock_acm();

        if s.file_recv_left > 0 {
            s.busy = true;
            return 1;
        }

        if s.file_send_left > 0 {
            s.busy = true;
            let mut amt = s.file_send_left;
            if amt > s.usb_mps {
                amt = s.usb_mps;
            }
            if amt <= 0 {
                return 1;
            }
            let ptr = s.send_ptr();
            unsafe {
                core::ptr::copy_nonoverlapping(s.file_ptr, ptr, amt as usize);
                s.file_ptr = s.file_ptr.add(amt as usize);
            }
            s.file_send_left -= amt;
            if s.file_send_left == 0 {
                finish_ptr = Some(s.file_ptr);
            }
            (ptr, amt)
        } else {
            let scroll_len = util::get_scrollback_len();
            if scroll_len > 0 {
                s.busy = true;
                let mut amt = scroll_len;
                if s.usb_mps > 0 && amt > s.usb_mps as usize {
                    amt = s.usb_mps as usize;
                }
                if amt == 0 {
                    s.busy = false;
                    return 0;
                }
                let data = util::buffer_flush(amt);
                let ptr = s.send_ptr();
                let n = data.len().min(ACM_BUFFER_SIZE);
                unsafe {
                    core::ptr::copy_nonoverlapping(data.as_ptr(), ptr, n);
                }
                (ptr, n as i32)
            } else {
                s.busy = false;
                return 0;
            }
        }
    };

    send_file_bulk(send_ptr, amount);
    if let Some(fp) = finish_ptr {
        util::buffer_printf(&format!(
            "ACM: Sent file (finished at 0x{:08x})!\n",
            fp as usize
        ));
    }
    1
}

/// Entry trampoline for the parser task.  The C implementation passes the
/// byte count as a pointer-sized task argument.
fn acm_parse_entry(arg: *mut u8) {
    let amt = arg as usize as i32;
    acm_parse(amt);
}

/// Port of `acm_parse`.
pub fn acm_parse(mut amt: i32) {
    if amt < 0 {
        amt = 0;
    }
    let n = (amt as usize).min(ACM_BUFFER_SIZE - 1);

    let mut scratch = vec![0u8; ACM_BUFFER_SIZE];
    {
        let mut s = lock_acm();
        let recv = s.recv_ptr();
        unsafe {
            core::ptr::copy_nonoverlapping(
                recv as *const u8,
                scratch.as_mut_ptr(),
                n,
            );
        }
    }

    let mut line_len = n;
    for i in 0..n {
        if scratch[i] == b'\n' || scratch[i] == b'\r' {
            line_len = i;
            break;
        }
    }
    scratch[line_len] = 0;
    if let Some(nul) = scratch[..line_len].iter().position(|&b| b == 0) {
        line_len = nul;
    }
    let line = String::from_utf8_lossy(&scratch[..line_len]).into_owned();

    let argv = commands::command_parse(&line);

    if argv.len() >= 3 && argv[0] == "sendfile" {
        let ptr = util::parse_number(&argv[1]) as usize as *mut u8;
        let len = util::parse_number(&argv[2]) as u32 as i32;
        {
            let mut s = lock_acm();
            s.busy = true;
            s.file_ptr = ptr;
            s.file_recv_left = len;
        }
        commands::RECEIVED_FILE_SIZE.store(len, Ordering::Relaxed);
        util::buffer_printf(&format!(
            "ACM: Started receiving file at 0x{:08x} - 0x{:08x} ({} bytes).\n",
            ptr as usize,
            ptr.wrapping_add(len as usize) as usize,
            len
        ));
    } else if argv.len() >= 3 && argv[0] == "recvfile" {
        let ptr = util::parse_number(&argv[1]) as usize as *mut u8;
        let len = util::parse_number(&argv[2]) as u32 as i32;
        let (send_ptr, hdr_len) = {
            let mut s = lock_acm();
            s.busy = true;
            s.file_ptr = ptr;
            s.file_send_left = len;
            let send_ptr = s.send_ptr();
            let text = format!(
                "ACM: Starting File: {} {}\n",
                ptr as usize as u32 as i32,
                len
            );
            let bytes = text.as_bytes();
            let count = bytes.len().min(ACM_BUFFER_SIZE);
            unsafe {
                core::ptr::copy_nonoverlapping(bytes.as_ptr(), send_ptr, count);
            }
            (send_ptr, count as i32)
        };
        util::buffer_printf(&format!(
            "ACM: Started sending file at 0x{:08x} - 0x{:08x} ({} bytes).\n",
            ptr as usize,
            ptr.wrapping_add(len as usize) as usize,
            len
        ));
        send_file_bulk(send_ptr, hdr_len);
    } else {
        util::buffer_printf(&format!("ACM: Starting {}\n", line));
        let ret = commands::command_run(&argv);
        if error::failed(ret) {
            util::buffer_printf(&format!(
                "ACM: Done: {}. Error: {} (0x{:x}).\n",
                line,
                printf::strerr(ret),
                ret
            ));
        } else if ret != 0 {
            util::buffer_printf(&format!(
                "ACM: Done: {}. Returned: 0x{:x}.\n",
                line, ret
            ));
        } else {
            util::buffer_printf(&format!("ACM: Done: {}.\n", line));
        }
    }

    let (recv_ptr, mps) = {
        let mut s = lock_acm();
        (s.recv_ptr(), s.usb_mps)
    };
    usb::usb_receive_bulk(ACM_EP_RECV, recv_ptr, mps);
    tasks::task_stop();
}

/// Port of `acm_received`, installed as the bulk OUT endpoint handler.
pub fn acm_received(_tkn: u32, amt: i32) {
    let amt = if amt < 0 { 0 } else { amt };

    let file_active = {
        let s = lock_acm();
        !s.file_ptr.is_null() && s.file_recv_left > 0
    };

    if file_active {
        let finished;
        {
            let mut s = lock_acm();
            let left = s.file_recv_left;
            let recv_ptr = s.recv_ptr();
            if amt >= left {
                let copy_len = left.max(0) as usize;
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        recv_ptr as *const u8,
                        s.file_ptr,
                        copy_len,
                    );
                }
                finished = s.file_ptr.wrapping_add(copy_len);
            } else {
                let copy_len = amt as usize;
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        recv_ptr as *const u8,
                        s.file_ptr,
                        copy_len,
                    );
                    s.file_ptr = s.file_ptr.add(copy_len);
                    s.file_recv_left -= amt;
                }
                finished = core::ptr::null_mut();
            }
        }

        if !finished.is_null() {
            util::buffer_printf(&format!(
                "ACM: Received file (finished at 0x{:08x})!\n",
                finished as usize
            ));
            let (recv_ptr, mps) = {
                let mut s = lock_acm();
                s.busy = false;
                s.file_ptr = core::ptr::null_mut();
                s.file_recv_left = 0;
                (s.recv_ptr(), s.usb_mps)
            };
            usb::usb_receive_bulk(ACM_EP_RECV, recv_ptr, mps);
        } else {
            let (recv_ptr, mps) = {
                let mut s = lock_acm();
                (s.recv_ptr(), s.usb_mps)
            };
            usb::usb_receive_bulk(ACM_EP_RECV, recv_ptr, mps);
        }
        return;
    }

    let mut slot = parse_task_slot().lock().unwrap();
    if let Some(task) = slot.as_mut() {
        // The cooperative scheduler stores its running copy in the scheduler
        // table; reset the template descriptor so it can be started again.
        if task.state() != tasks::TaskState::Stopped {
            task.set_state(tasks::TaskState::Stopped);
        }
        let _ = tasks::task_start(task, acm_parse_entry, amt as usize as *mut u8);
    }
}

/// Port of `acm_sent`, installed as the bulk IN endpoint handler.
pub fn acm_sent(_tkn: u32, _amt: i32) {
    acm_send();
}

/// Port of `acm_setup`.
pub fn acm_setup(setup: &mut USBSetupPacket) -> i32 {
    let request = setup.b_request;
    let value = setup.w_value;
    if request == USB_GET_DESCRIPTOR {
        util::buffer_printf(&format!(
            "ACM: Got a strange descriptor request: {}:{}.\n",
            value >> 8,
            value & 0xf
        ));
    }
    0
}

/// Port of `acm_enumerate`.
pub fn acm_enumerate(conf: &mut usb::USBConfiguration) {
    set_ready(false);

    let i_interface = usb::usb_add_string_descriptor("IF0");
    let acm_if = usb::usb_add_interface(conf, 0, 0, 0x0a, 0, 0, i_interface);
    usb::usb_add_endpoint(acm_if, ACM_EP_SEND as i32, USBIn, USBBulk);
    usb::usb_add_endpoint(acm_if, ACM_EP_RECV as i32, USBOut, USBBulk);

    lock_acm().ensure_buffers();
}

/// Port of `acm_buffer_notify`, chained in front of the previous handler.
pub fn acm_buffer_notify(text: &str) {
    let (ready, busy, prev) = {
        let s = lock_acm();
        (s.is_ready, s.busy, s.prev_printf_handler)
    };
    if ready && !busy {
        acm_send();
    }
    if let Some(h) = prev {
        h(text);
    }
}

/// Port of `acm_started`.
pub fn acm_started() {
    set_ready(false);

    let mps = if usb::usb_get_speed() == USBSpeed::USBHighSpeed {
        512
    } else {
        0x80
    };

    usb::usb_enable_endpoint(
        ACM_EP_SEND as i32,
        USBIn,
        USBBulk,
        mps,
    );
    usb::usb_enable_endpoint(
        ACM_EP_RECV as i32,
        USBOut,
        USBBulk,
        mps,
    );

    let (recv_ptr, mps) = {
        let mut s = lock_acm();
        s.usb_mps = mps;
        s.busy = false;
        s.file_ptr = core::ptr::null_mut();
        s.file_recv_left = 0;
        s.file_send_left = 0;
        (s.recv_ptr(), s.usb_mps)
    };

    usb::usb_receive_bulk(ACM_EP_RECV, recv_ptr, mps);
    acm_send();
    set_ready(true);

    util::buffer_printf("ACM: Ready.\n");
}

/// Port of `acm_start`.
pub fn acm_start() {
    {
        let mut slot = parse_task_slot().lock().unwrap();
        *slot = Some(tasks::task_init("ACM", tasks::TASK_DEFAULT_STACK_SIZE));
    }

    usb::usb_setup(acm_enumerate, acm_started);
    usb::usb_install_ep_handler(
        ACM_EP_SEND as i32,
        USBIn,
        acm_sent as usb::USBEndpointHandler,
        0,
    );
    usb::usb_install_ep_handler(
        ACM_EP_RECV as i32,
        USBOut,
        acm_received as usb::USBEndpointHandler,
        0,
    );
    usb::usb_install_setup_handler(acm_setup as usb::USBSetupHandler);

    let prev = util::add_printf_handler(Some(acm_buffer_notify));
    let mut s = lock_acm();
    s.prev_printf_handler = prev;
    s.printf_handler_installed = true;
}

/// Port of `acm_stop`.
pub fn acm_stop() {
    let (restore, installed) = {
        let mut s = lock_acm();
        s.send_buffer = None;
        s.recv_buffer = None;
        s.file_ptr = core::ptr::null_mut();
        s.file_recv_left = 0;
        s.file_send_left = 0;
        s.busy = false;
        s.is_ready = false;
        let prev = s.prev_printf_handler;
        let installed = s.printf_handler_installed;
        s.printf_handler_installed = false;
        s.prev_printf_handler = None;
        (prev, installed)
    };
    ACM_IS_READY.store(0, Ordering::Relaxed);

    let mut slot = parse_task_slot().lock().unwrap();
    if let Some(task) = slot.as_mut() {
        tasks::task_destroy(task);
    }
    *slot = None;
    drop(slot);

    // Restore the previous output handler if ACM installed its own.
    if installed {
        util::add_printf_handler(restore);
    }
}
