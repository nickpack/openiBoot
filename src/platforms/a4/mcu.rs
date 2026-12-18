//! Port of `plat-a4/mcu.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;
use super::timer::{has_elapsed, timer_get_system_microtime};
use super::uart::{
    uart_read, uart_send_break_signal, uart_set, uart_set_rx_buf, uart_write, UART_IRQ_MODE,
};
use crate::tasks::{task_init, task_sleep, task_start, TASK_DEFAULT_STACK_SIZE};
use crate::util;

pub static mut MCU_INITED: u32 = 0; // dword_5FF33D40
pub static mut MCU_DATA: u32 = 0; // dword_5FF33D74

#[repr(C)]
#[derive(Clone, Copy)]
pub struct McuBuffer {
    pub type_: u8,
    pub data: [u8; 35],
    pub length: u32,
}

impl Default for McuBuffer {
    fn default() -> Self {
        McuBuffer {
            type_: 0,
            data: [0u8; 35],
            length: 0,
        }
    }
}

pub static mut MCU_BUFFER: McuBuffer = McuBuffer {
    type_: 0,
    data: [0u8; 35],
    length: 0,
};

pub fn mcu_uart_write_char(ureg: i32, c: u8) {
    let _ = uart_write(ureg, &[c]);
}

pub fn mcu_crc16(iv: u16, buffer: &[u8]) -> u16 {
    let mut calced: u16 = iv;
    for &byte in buffer {
        let mut bitmask: u32 = 0x80;
        for _ in 0..8 {
            let mut something: u32 = (calced & 0x8000) as u32;
            calced = calced.wrapping_shl(1);
            if (bitmask & byte as u32) != 0 {
                something ^= 0x8000;
            }
            if something != 0 {
                calced ^= 0x1021;
            }
            bitmask >>= 1;
        }
    }
    calced
}

pub fn mcu_write(arg0: u32, buffer: *const u8, length: u32) -> u32 {
    if length >= 0x10000 {
        return u32::MAX;
    }
    let header: [u8; 6] = [
        0x53,
        0x74,
        arg0 as u8,
        0x1,
        (length >> 8) as u8,
        length as u8,
    ];
    for &b in header.iter() {
        mcu_uart_write_char(4, b);
    }
    let payload: &[u8] = if length == 0 {
        &[]
    } else if buffer.is_null() {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(buffer, length as usize) }
    };
    for &b in payload.iter() {
        mcu_uart_write_char(4, b);
    }
    let calced = mcu_crc16(mcu_crc16(0xFFFF, &header), payload);
    mcu_uart_write_char(4, (calced >> 8) as u8);
    mcu_uart_write_char(4, (calced & 0xFF) as u8);
    0
}

pub fn mcu_read(ureg: i32, timeout: u32) -> u8 {
    let mut buffer: u8 = 0;
    let result = uart_read(ureg, core::slice::from_mut(&mut buffer), timeout as u64);
    if result == 0 || result == -1 {
        return 0xFF;
    }
    buffer
}

pub fn mcu_run(_v: *mut u8) {
    let host = cfg!(not(target_arch = "arm"));
    let mut buffer = McuBuffer::default();
    let mut goto_no_calc: u32 = 0;
    let mut outer_count: u32 = 0;

    'outer: loop {
        outer_count = outer_count.wrapping_add(1);
        if host && outer_count > 1 {
            break;
        }
        let mut goto_start_time: u32 = 0;
        let start_time = timer_get_system_microtime();
        let mut ii: u32 = 0;
        let mut jj: u32 = 0;
        let mut calc: u16 = 0xFFFF;
        let mut read: u8;

        loop {
            read = mcu_read(4, 0);
            if read == 0 || read == 0xFF {
                if has_elapsed(start_time, 1_000_000) != 0 {
                    goto_start_time = 1;
                    break;
                }
                if host {
                    goto_start_time = 1;
                    break;
                }
                task_sleep(10);
                continue;
            }
            if ii == 0 {
                if read != 0x53 {
                    continue;
                }
                if ii < jj + 6 {
                    calc = mcu_crc16(calc, &[read]);
                }
                ii += 1;
                continue;
            }
            if ii == 1 {
                if read != 0x74 {
                    if read == 0x53 {
                        ii = 1;
                    } else {
                        ii = 0;
                    }
                    continue;
                }
            } else if ii == 2 {
                buffer.type_ = read;
            } else if ii == 3 {
                // no-op
            } else if ii == 4 {
                jj = (read as u32) << 8;
            } else {
                if ii == 5 {
                    jj |= read as u32;
                    // fall through to default in the C switch
                }
                if ii < jj + 6 {
                    if ii <= 0x25 {
                        // (&(buffer.type))[ii - 5] = read;
                        let off = (ii - 5) as usize;
                        let bytes = (&mut buffer as *mut McuBuffer) as *mut u8;
                        unsafe {
                            *bytes.add(off) = read;
                        }
                    }
                } else {
                    goto_no_calc = 1;
                }
            }
            if goto_no_calc == 0 {
                if ii < jj + 6 {
                    calc = mcu_crc16(calc, &[read]);
                }
                ii += 1;
                continue;
            }
            goto_no_calc = 0;
            if ii == jj + 6 {
                if read as u32 == calc as u32 {
                    ii += 1;
                    continue;
                } else {
                    goto_start_time = 1;
                    break;
                }
            } else if ii != jj + 7 {
                ii += 1;
                continue;
            }
            break;
        }
        if goto_start_time != 0 {
            continue 'outer;
        }
        if read != (calc as u8) {
            continue 'outer;
        }
        buffer.length = if jj < 0x20 { jj } else { 0x20 };
        if buffer.type_ == 0xFF {
            continue 'outer;
        }

        let mut bla: u8 = buffer.type_;
        if buffer.type_ != 0x9F {
            bla = 1;
        }
        if buffer.type_ <= 5 {
            bla = 0;
        }
        bla &= 1;
        if bla != 0 {
            continue 'outer;
        }

        unsafe {
            MCU_BUFFER = buffer;
            MCU_DATA = 1;
        }

        while unsafe { MCU_DATA } != 0 {
            task_sleep(500);
            if host {
                break;
            }
        }

        if host {
            break;
        }
    }
}

pub fn mcu_set_passthrough_mode(_var: u32) -> u32 {
    if unsafe { MCU_INITED } == 0 {
        return u32::MAX;
    }
    0
}

pub fn mcu_read_imho(
    type_: *mut u8,
    buffer: *mut u8,
    length: u32,
    read_length: *mut u32,
) -> u32 {
    let start_time = timer_get_system_microtime();
    while unsafe { MCU_DATA } == 0 {
        if has_elapsed(start_time, 4_000_000) != 0 {
            return u32::MAX;
        }
        if cfg!(not(target_arch = "arm")) {
            return u32::MAX;
        }
        task_sleep(500);
    }

    unsafe {
        if !type_.is_null() {
            *type_ = MCU_BUFFER.type_;
        }

        if !buffer.is_null() {
            let n = if length < MCU_BUFFER.length {
                length
            } else {
                MCU_BUFFER.length
            };
            let n = n.min(35);
            for i in 0..n as usize {
                *buffer.add(i) = MCU_BUFFER.data[i];
            }
        }

        if !read_length.is_null() {
            *read_length = MCU_BUFFER.length;
        }

        MCU_DATA = 0;
    }
    0
}

pub fn mcu_weird(ureg: i32, char_: *const u8, length: u8) -> u32 {
    let _ = ureg;
    let mut wtf: u32 = 100;
    for i in 0..=6u32 {
        if i == 6 {
            return u32::MAX;
        }
        let mut var1: u8 = 0;
        if mcu_write(4, char_, length as u32) != 0
            || mcu_read_imho(
                &mut var1 as *mut u8,
                core::ptr::null_mut(),
                0,
                core::ptr::null_mut(),
            ) != 0
        {
            continue;
        }
        if var1 == 0x80 {
            break;
        }
        if var1 != 0x84 {
            continue;
        }
        wtf = wtf.wrapping_sub(1);
        if wtf == 0 {
            return u32::MAX;
        } else {
            task_sleep(64);
            continue;
        }
    }
    0
}

pub fn mcu_weird_hook(
    arg0: u8,
    _arg1: *mut u32,
    _arg2: u32,
    _arg3: *mut u8,
) -> u32 {
    mcu_weird(4, &arg0 as *const u8, 1)
}

pub fn mcu_init() -> u32 {
    let _ = uart_set(4, 250000, 8, 0, 1);
    if uart_set_rx_buf(4, UART_IRQ_MODE, 0x400) != 0 {
        util::system_panic("mcu_init: uart_set_rx_buf failed\r\n");
    }

    let _ = uart_send_break_signal(4, ON);
    task_sleep(1);
    let _ = uart_send_break_signal(4, OFF);

    let task = Box::leak(task_init("mcu", TASK_DEFAULT_STACK_SIZE));
    let task_arg = Box::leak(Box::new(0x2000u32));
    let _ = task_start(task, mcu_run, task_arg as *mut u32 as *mut u8);

    let mut var1: u8 = 0;
    let mut var2: u32 = 0;
    let mut buffer = vec![0u8; 0x20];
    if mcu_write(2, core::ptr::null(), 0) != 0
        || mcu_read_imho(
            &mut var1 as *mut u8,
            buffer.as_mut_ptr(),
            0x20,
            &mut var2 as *mut u32,
        ) != 0
        || var1 != 0x80
        || mcu_weird_hook(
            2,
            buffer.as_mut_ptr() as *mut u32,
            var2,
            &mut var1 as *mut u8,
        ) != 0
    {
        unsafe { MCU_INITED = 0 };
        util::buffer_printf("mcu_init: failed\r\n");
        return u32::MAX;
    }
    unsafe { MCU_INITED = 1 };
    0
}

// The C MODULE_INIT(display_init) is commented out, but the platform dispatch
// expects the symbol to exist.
pub fn display_init() {
    if mcu_init() != 0 {
        util::buffer_printf("Oh, damnit.\r\n");
    }
}

fn cmd_mcu_setup(_argv: &[String]) -> u32 {
    util::buffer_printf("setting up MCU\r\n");
    mcu_init()
}

pub fn register_commands() {
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "mcu_setup",
        description: "mcu setup",
        routine: cmd_mcu_setup,
    });
}
