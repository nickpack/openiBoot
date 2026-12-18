//! Port of `plat-s5l8900/sdio.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::clock_gate_switch;
use super::gpio::gpio_pin_output;
use super::interrupt::{interrupt_enable, interrupt_install};
use super::platform::*;
use super::timer::{has_elapsed, timer_get_system_microtime, udelay};
use crate::arch_arm::asmhelpers::clean_and_invalidate_cpu_data_cache;
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::{InterruptServiceRoutine, ON};

pub const SDIO_CARD_BUSY: u32 = 0x8000_0000;
pub const ERROR_TIMEOUT: i32 = -2;
pub const ERROR_ALIGN: i32 = -3;
pub const SUCCESS_NO_DATA: i32 = 0;
pub const SUCCESS_DATA: i32 = 2 << 4;

#[derive(Clone, Copy)]
pub struct SDIOFunction {
    pub blocksize: i32,
    pub max_block_size: i32,
    pub enable_timeout: i32,
    pub irq_handler: Option<InterruptServiceRoutine>,
    pub irq_handler_token: u32,
}

impl Default for SDIOFunction {
    fn default() -> Self {
        SDIOFunction {
            blocksize: 0,
            max_block_size: 0,
            enable_timeout: 0,
            irq_handler: None,
            irq_handler_token: 0,
        }
    }
}

pub static mut RCA: u32 = 0;
pub static mut NUMBER_OF_FUNCTIONS: i32 = 0;
pub static mut SDIO_FUNCTIONS: Option<Vec<SDIOFunction>> = None;

#[inline]
fn sdio_reg(offset: u32) -> u32 {
    SDIO + offset
}

pub fn sdio_setup() -> i32 {
    interrupt_install(0x2a, sdio_handle_interrupt, 0);
    interrupt_enable(0x2a);
    clock_gate_switch(SDIO_CLOCKGATE, ON);

    unsafe {
        write_reg(SDIO, SDIO_CLKDIV, 1 << 7);
        write_reg(SDIO, SDIO_DCTRL, 0x3);
        write_reg(SDIO, SDIO_DCTRL, 0x0);
        write_reg(SDIO, SDIO_CTRL, 0x1);
        write_reg(SDIO, SDIO_STAC, 0xFFFF_FFFF);
        write_reg(SDIO, SDIO_IRQ, 0xFFFF_FFFF);
    }

    if sdio_reset() != 0 {
        crate::util::buffer_printf("sdio: error resetting card\r\n");
        return -1;
    }

    unsafe {
        write_reg(SDIO, SDIO_IRQMASK, 3);
        write_reg(SDIO, SDIO_CSR, 2);
    }

    let mut ocr = 0u32;
    if sdio_send_io_op_cond(0, Some(&mut ocr)) != 0 {
        crate::util::buffer_printf("sdio: error querying card operating conditions\r\n");
        return -1;
    }
    ocr &= !0x7F;
    let num_functions = ((ocr & 0x7000_0000) >> 28) as i32;
    unsafe { NUMBER_OF_FUNCTIONS = num_functions; }

    for i in (0..24).rev() {
        if ocr & (1 << i) != 0 {
            ocr = 1 << i;
            crate::util::buffer_printf(&format!("sdio: selecting voltage index {}\r\n", i));
            if sdio_send_io_op_cond(ocr, None) != 0 {
                crate::util::buffer_printf("sdio: error setting card operating conditions\r\n");
                return -1;
            }
        }
    }

    let mut rca = 0u32;
    if sdio_get_rca(Some(&mut rca)) != 0 {
        crate::util::buffer_printf("sdio: error getting card relative address\r\n");
        return -1;
    }
    unsafe { RCA = rca; }
    if sdio_select_card(rca) != 0 {
        crate::util::buffer_printf("sdio: error selecting card\r\n");
        return -1;
    }

    let mut data = 0u8;
    if sdio_io_rw_direct(false, 0, 0, 0, Some(&mut data)) != 0 {
        crate::util::buffer_printf("sdio: could not read card common control registers\r\n");
        return -1;
    }
    let cccr_version = (data & 0xF) as u16;
    let sdio_version = ((data >> 4) & 0xF) as u16;
    if cccr_version > 2 {
        crate::util::buffer_printf("sdio: unrecognized CCCR version!\r\n");
        return -1;
    }
    if sdio_version > 3 {
        crate::util::buffer_printf("sdio: unrecognized SDIO version!\r\n");
        return -1;
    }

    if sdio_io_rw_direct(false, 0, 0x8, 0, Some(&mut data)) != 0 {
        crate::util::buffer_printf("sdio: could not read card capabilities\r\n");
        return -1;
    }
    let lowspeed = data & (1 << 6) != 0;
    let mut widebus = if lowspeed { data & (1 << 7) != 0 } else { true };
    let _ = &mut widebus;
    let multiblock = data & (1 << 1) != 0;
    let mut highspeed = false;
    if cccr_version >= 2 {
        if sdio_io_rw_direct(false, 0, 0x13, 0, Some(&mut data)) != 0 {
            crate::util::buffer_printf("sdio: could not read high-speed capabilities\r\n");
            return -1;
        }
        highspeed = data & 1 != 0;
    }
    crate::util::buffer_printf(&format!(
        "sdio: cccr version: {}, sdio version: {}, low-speed: {}, high-speed: {}, wide bus: {}, multi-block: {}, functions: {}\r\n",
        cccr_version, sdio_version, lowspeed as i32, highspeed as i32, widebus as i32,
        multiblock as i32, num_functions
    ));

    if !lowspeed {
        unsafe { write_reg(SDIO, SDIO_CLKDIV, 1 << 1); }
    }
    if highspeed {
        if sdio_io_rw_direct(false, 0, 0x13, data, None) != 0 {
            crate::util::buffer_printf("sdio: could not set high-speed\r\n");
            return -1;
        }
    }
    {
        let mut read_back = 0u8;
        if sdio_io_rw_direct(false, 0, 0x7, 0, Some(&mut data)) != 0 {
            crate::util::buffer_printf("sdio: could not get bus interface control\r\n");
            return -1;
        }
        if widebus {
            data = (data & 0x3) | 2;
        }
        if data & (1 << 7) == 0 {
            crate::util::buffer_printf("sdio: turning off pull-up resistor on DAT[3]\r\n");
            data |= 1 << 7;
        }
        if sdio_io_rw_direct(true, 0, 0x7, data, Some(&mut read_back)) != 0 || read_back != data {
            crate::util::buffer_printf("sdio: could not set bus interface control\r\n");
            return -1;
        }
        unsafe {
            write_reg(SDIO, SDIO_CTRL, read_reg(SDIO, SDIO_CTRL) | (1 << 2));
        }
    }

    unsafe {
        SDIO_FUNCTIONS = Some(vec![SDIOFunction::default(); (num_functions + 1) as usize]);
    }
    for i in 0..=num_functions {
        if sdio_read_cis(i) != 0 {
            crate::util::buffer_printf(&format!("sdio: could not read CIS for function {}\r\n", i));
            unsafe { SDIO_FUNCTIONS = None; }
            return -1;
        }
        let max_bs = unsafe { SDIO_FUNCTIONS.as_ref().map(|v| v[i as usize].max_block_size).unwrap_or(0) };
        if sdio_set_block_size(i, max_bs) != 0 {
            crate::util::buffer_printf("sdio: could not set function block size\r\n");
            unsafe { SDIO_FUNCTIONS = None; }
            return -1;
        }
    }
    crate::util::buffer_printf("sdio: Ready!\r\n");
    0
}

pub fn sdio_init() {
    let _ = sdio_setup();
}

fn get_fn(function: i32) -> Option<SDIOFunction> {
    unsafe {
        SDIO_FUNCTIONS.as_ref()
            .and_then(|v| v.get(function as usize).copied())
    }
}

fn set_fn(function: i32, f: SDIOFunction) {
    unsafe {
        if let Some(v) = SDIO_FUNCTIONS.as_mut() {
            if let Some(slot) = v.get_mut(function as usize) {
                *slot = f;
            }
        }
    }
}

pub fn sdio_read_cis(function: i32) -> i32 {
    let mut ptr = 0u32;
    for i in 0..3 {
        let mut data = 0u8;
        if sdio_io_rw_direct(false, 0, (function as u32 * 0x100) + 0x9 + i, 0, Some(&mut data)) != 0 {
            return -1;
        }
        ptr += (data as u32) << (8 * i);
    }
    loop {
        let mut ty = 0u8;
        let mut len = 0u8;
        if sdio_io_rw_direct(false, 0, ptr, 0, Some(&mut ty)) != 0 { return -1; }
        ptr += 1;
        if ty == 0xFF { break; }
        if sdio_io_rw_direct(false, 0, ptr, 0, Some(&mut len)) != 0 { return -1; }
        ptr += 1;
        if ty != 0x22 && ty != 0x20 {
            ptr += len as u32;
            continue;
        }
        let mut buf = vec![0u8; len as usize];
        for b in buf.iter_mut() {
            if sdio_io_rw_direct(false, 0, ptr, 0, Some(b)) != 0 { return -1; }
            ptr += 1;
        }
        if ty == 0x22 {
            let mut f = get_fn(function).unwrap_or_default();
            if function == 0 {
                f.max_block_size = if buf.len() > 2 { buf[1] as i32 | ((buf[2] as i32) << 8) } else { 0 };
                f.enable_timeout = 0;
                crate::util::buffer_printf(&format!("Function: {}, max block size: {}\r\n", function, f.max_block_size));
            } else {
                f.max_block_size = if buf.len() > 13 { buf[12] as i32 | ((buf[13] as i32) << 8) } else { 0 };
                f.enable_timeout = if buf.len() > 29 { (buf[28] as i32 | ((buf[29] as i32) << 8)) * 10 } else { 1000 };
                crate::util::buffer_printf(&format!(
                    "Function: {}, max block size: {}, enable timeout: {} ms\r\n",
                    function, f.max_block_size, f.enable_timeout
                ));
            }
            set_fn(function, f);
        } else if ty == 0x20 && buf.len() >= 4 {
            let manf = buf[0] as i32 | ((buf[1] as i32) << 8);
            let prod = buf[2] as i32 | ((buf[3] as i32) << 8);
            crate::util::buffer_printf(&format!("Manufacturer ID: 0x{:x}, product ID: 0x{:x}\r\n", manf, prod));
        }
    }
    0
}

pub fn sdio_set_block_size(function: i32, blocksize: i32) -> i32 {
    if sdio_io_rw_direct(true, 0, (function as u32 * 0x100) + 0x10, (blocksize & 0xFF) as u8, None) != 0 {
        return -1;
    }
    if sdio_io_rw_direct(true, 0, (function as u32 * 0x100) + 0x11, ((blocksize >> 8) & 0xFF) as u8, None) != 0 {
        return -1;
    }
    let mut f = get_fn(function).unwrap_or_default();
    f.blocksize = blocksize;
    set_fn(function, f);
    0
}

pub fn sdio_wait_for_ready(timeout: i32) -> i32 {
    let start = timer_get_system_microtime();
    let mut guard = 0;
    while unsafe { read_reg(SDIO, SDIO_STATE) } != 0 {
        if has_elapsed(start, timeout.max(0) as u64 * 1000) != 0 {
            return ERROR_TIMEOUT;
        }
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 16 { break; }
    }
    0
}

pub fn sdio_clear_state() {
    unsafe {
        let dsta = read_reg(SDIO, SDIO_DSTA);
        write_reg(SDIO, SDIO_STAC, dsta);
    }
}

pub fn sdio_wait_for_cmd_ready(timeout: i32) -> i32 {
    let start = timer_get_system_microtime();
    let mut guard = 0;
    while unsafe { read_reg(SDIO, SDIO_DSTA) & 1 } == 0 {
        if has_elapsed(start, timeout.max(0) as u64 * 1000) != 0 {
            return ERROR_TIMEOUT;
        }
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 16 { return ERROR_TIMEOUT; }
    }
    0
}

pub fn sdio_execute_command(timeout: i32) -> i32 {
    unsafe { write_reg(SDIO, SDIO_CMD, read_reg(SDIO, SDIO_CMD) | (1 << 31)); }
    let start = timer_get_system_microtime();
    let mut guard = 0;
    while (unsafe { read_reg(SDIO, SDIO_DSTA) } >> 2) & 1 == 0 {
        if has_elapsed(start, timeout.max(0) as u64 * 1000) != 0 {
            return ERROR_TIMEOUT;
        }
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 16 { return ERROR_TIMEOUT; }
    }
    guard = 0;
    while (unsafe { read_reg(SDIO, SDIO_STATE) } >> 4) & 7 != 0 {
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 16 { break; }
    }
    let status = unsafe { read_reg(SDIO, SDIO_DSTA) };
    (status >> 15) as i32
}

pub fn sdio_reset() -> i32 {
    if crate::platforms::device_is_ipod_touch_1g() {
        gpio_pin_output(sdio_gpio_power() as i32, 0);
        udelay(5000);
        gpio_pin_output(sdio_gpio_power() as i32, 1);
        udelay(10000);
    } else {
        gpio_pin_output(sdio_gpio_device_reset() as i32, 1);
        udelay(5000);
        gpio_pin_output(sdio_gpio_device_reset() as i32, 0);
        udelay(10000);
    }
    let ret = sdio_wait_for_ready(100);
    if ret != 0 { return ret; }
    sdio_clear_state();
    0
}

pub fn sdio_send_io_op_cond(ocr: u32, rocr: Option<&mut u32>) -> i32 {
    let ocr = ocr & 0x01FF_FFFF;
    let ret = sdio_wait_for_ready(100);
    if ret != 0 { return ret; }
    let mut response = 0u32;
    let mut ret = 0i32;
    for _ in 0..100 {
        sdio_clear_state();
        unsafe {
            write_reg(SDIO, SDIO_ARGU, ocr);
            write_reg(SDIO, SDIO_CMD, 0x5 | (1 << 6) | (4 << 16));
        }
        ret = sdio_wait_for_cmd_ready(100);
        if ret != 0 { return ret; }
        ret = sdio_execute_command(100);
        if (ret & !8) != SUCCESS_NO_DATA {
            crate::util::buffer_printf(&format!("sdio: sdio_send_io_op_cond error, sdio status flags =  {}\r\n", ret));
            return -1;
        }
        response = unsafe { read_reg(SDIO, SDIO_RESP0) };
        if ocr == 0 { ret = 0; break; }
        if response & SDIO_CARD_BUSY != 0 { ret = 0; break; }
        ret = ERROR_TIMEOUT;
        udelay(100);
        if cfg!(not(target_arch = "arm")) { break; }
    }
    if ret != 0 { return ret; }
    if let Some(r) = rocr { *r = response; }
    0
}

pub fn sdio_get_rca(rca: Option<&mut u32>) -> i32 {
    let ret = sdio_wait_for_ready(100);
    if ret != 0 { return ret; }
    sdio_clear_state();
    unsafe {
        write_reg(SDIO, SDIO_ARGU, 0);
        write_reg(SDIO, SDIO_CMD, 0x3 | (1 << 6) | (6 << 16));
    }
    let ret = sdio_wait_for_cmd_ready(100);
    if ret != 0 { return ret; }
    let ret = sdio_execute_command(100);
    if ret == SUCCESS_NO_DATA {
        if let Some(r) = rca {
            *r = unsafe { read_reg(SDIO, SDIO_RESP0) } >> 16;
        }
        0
    } else {
        -1
    }
}

pub fn sdio_select_card(rca: u32) -> i32 {
    let ret = sdio_wait_for_ready(100);
    if ret != 0 { return ret; }
    sdio_clear_state();
    unsafe {
        write_reg(SDIO, SDIO_ARGU, rca << 16);
        if rca != 0 {
            write_reg(SDIO, SDIO_CMD, 0x7 | (2 << 6) | (1 << 16));
        } else {
            write_reg(SDIO, SDIO_CMD, 0x7 | (2 << 6));
        }
    }
    let ret = sdio_wait_for_cmd_ready(100);
    if ret != 0 { return ret; }
    let ret = sdio_execute_command(100);
    if ret == SUCCESS_NO_DATA { 0 } else { -1 }
}

pub fn sdio_io_rw_direct(is_write: bool, function: i32, address: u32, input: u8, mut out: Option<&mut u8>) -> i32 {
    let ret = sdio_wait_for_ready(100);
    if ret != 0 { return ret; }
    sdio_clear_state();
    let mut arg = 0u32;
    if is_write {
        arg |= 0x8000_0000;
        arg |= input as u32;
    }
    arg |= (function as u32) << 28;
    arg |= address << 9;
    if is_write && out.is_some() {
        arg |= 0x0800_0000;
    }
    unsafe {
        write_reg(SDIO, SDIO_ARGU, arg);
        write_reg(SDIO, SDIO_CMD, 0x34 | (2 << 6) | (5 << 16));
    }
    let ret = sdio_wait_for_cmd_ready(100);
    if ret != 0 { return ret; }
    let ret = sdio_execute_command(100);
    if ret == SUCCESS_NO_DATA {
        let resp = unsafe { read_reg(SDIO, SDIO_RESP0) } as i32;
        let flags = resp >> 8;
        if flags & !0x30 != 0 {
            crate::util::buffer_printf(&format!("sdio: error, response flags = 0x{:x}\r\n", flags));
            return -1;
        }
        if let Some(o) = out.as_deref_mut() {
            *o = (resp & 0xFF) as u8;
        }
        0
    } else {
        crate::util::buffer_printf(&format!("sdio: sdio_io_rw_direct error, sdio status flags = {:x}\r\n", ret));
        -1
    }
}

pub fn sdio_io_rw_extended(
    is_write: bool, function: i32, address: u32, incr_addr: i32, buffer: *mut u8, blocks: i32, count: i32,
) -> i32 {
    if (buffer as u32) & !3 != buffer as u32 { return ERROR_ALIGN; }
    let ret = sdio_wait_for_ready(100);
    if ret != 0 { return ret; }
    sdio_clear_state();
    clean_and_invalidate_cpu_data_cache();
    let blocksize = get_fn(function).map(|f| f.blocksize).unwrap_or(0);
    unsafe {
        write_reg(SDIO, SDIO_BADDR, buffer as u32);
    }
    let mut arg = 0u32;
    if is_write { arg |= 0x8000_0000; }
    arg |= (function as u32) << 28;
    arg |= address << 9;
    arg |= count as u32;
    if incr_addr != 0 { arg |= 0x0400_0000; }
    unsafe {
        if blocks != 0 {
            arg |= 0x0800_0000;
            write_reg(SDIO, SDIO_BLKLEN, blocksize as u32);
            write_reg(SDIO, SDIO_NUMBLK, count as u32);
            write_reg(SDIO, SDIO_CTRL, read_reg(SDIO, SDIO_CTRL) | 0x8000);
        } else {
            write_reg(SDIO, SDIO_BLKLEN, count as u32);
            write_reg(SDIO, SDIO_NUMBLK, 1);
            write_reg(SDIO, SDIO_CTRL, read_reg(SDIO, SDIO_CTRL) & !0x8000);
        }
        write_reg(SDIO, SDIO_DCTRL, 3);
        write_reg(SDIO, SDIO_DCTRL, 0);
        write_reg(SDIO, SDIO_IRQMASK, read_reg(SDIO, SDIO_IRQMASK) & !3);
        write_reg(SDIO, SDIO_ARGU, arg);
        if is_write {
            write_reg(SDIO, SDIO_CMD, 0x35 | (3 << 6) | (1 << 8) | (5 << 16));
        } else {
            write_reg(SDIO, SDIO_CMD, 0x35 | (3 << 6) | (5 << 16));
        }
    }
    let ret = sdio_wait_for_cmd_ready(100);
    if ret != 0 { return ret; }
    let status = sdio_execute_command(100);
    let ret = status & 0xF;
    if ret == 0 {
        let resp = unsafe { read_reg(SDIO, SDIO_RESP0) } as i32;
        let flags = resp >> 8;
        if flags & !0x30 != 0 { return -1; }
        sdio_clear_state();
        unsafe { write_reg(SDIO, SDIO_DCTRL, 0x10); }
        let start = timer_get_system_microtime();
        let mut guard = 0;
        while unsafe { read_reg(SDIO, SDIO_IRQ) } & 1 == 0 {
            if has_elapsed(start, 100 * 1000) != 0 || (cfg!(not(target_arch = "arm")) && guard > 16) {
                return ERROR_TIMEOUT;
            }
            guard += 1;
        }
        unsafe {
            write_reg(SDIO, SDIO_IRQ, 1);
            write_reg(SDIO, SDIO_IRQMASK, read_reg(SDIO, SDIO_IRQMASK) | 3);
        }
        let status = unsafe { read_reg(SDIO, SDIO_DSTA) };
        clean_and_invalidate_cpu_data_cache();
        unsafe { write_reg(SDIO, SDIO_CTRL, read_reg(SDIO, SDIO_CTRL) & !0x8000); }
        (status >> 15) as i32
    } else {
        -1
    }
}

pub fn sdio_io_rw_ext_helper(
    is_write: bool, function: i32, mut address: u32, incr_addr: i32, mut buffer: *mut u8, mut count: i32,
) -> i32 {
    let blocksize = get_fn(function).map(|f| f.blocksize).unwrap_or(0);
    if blocksize > 0 && count >= blocksize {
        let blocks = count / blocksize;
        let ret = sdio_io_rw_extended(is_write, function, address, incr_addr, buffer, 1, blocks);
        if ret < 0 { return ret; }
        if is_write && ret != SUCCESS_DATA { return -1; }
        if !is_write && ret != 0 { return -1; }
        let done = blocks * blocksize;
        address = address.wrapping_add(done as u32);
        buffer = unsafe { buffer.add(done as usize) };
        count -= done;
    }
    if count == 0 { return 0; }
    let ret = sdio_io_rw_extended(is_write, function, address, incr_addr, buffer, 0, count);
    if ret < 0 { return ret; }
    if ret != SUCCESS_DATA { return -1; }
    0
}

pub fn sdio_claim_irq(function: i32, handler: InterruptServiceRoutine, token: u32) -> i32 {
    let mut f = get_fn(function).unwrap_or_default();
    f.irq_handler = Some(handler);
    f.irq_handler_token = token;
    set_fn(function, f);
    let mut reg = 0u8;
    let ret = sdio_io_rw_direct(false, 0, 0x4, 0, Some(&mut reg));
    if ret != 0 { return ret; }
    reg |= 1 << function;
    reg |= 1;
    let ret = sdio_io_rw_direct(true, 0, 0x4, reg, None);
    if ret != 0 { return ret; }
    0
}

pub fn sdio_readb(function: i32, address: u32, err_ret: Option<&mut i32>) -> u8 {
    let mut val = 0u8;
    let ret = sdio_io_rw_direct(false, function, address, 0, Some(&mut val));
    if let Some(e) = err_ret {
        if ret != 0 { *e = ret; return 0xFF; }
        *e = 0;
    }
    if ret != 0 { 0xFF } else { val }
}

pub fn sdio_writeb(function: i32, val: u8, address: u32, err_ret: Option<&mut i32>) {
    let ret = sdio_io_rw_direct(true, function, address, val, None);
    if let Some(e) = err_ret { *e = ret; }
}

pub fn sdio_writesb(function: i32, address: u32, src: *mut u8, count: i32) -> i32 {
    sdio_io_rw_ext_helper(true, function, address, 0, src, count)
}

pub fn sdio_readsb(function: i32, dst: *mut u8, address: u32, count: i32) -> i32 {
    sdio_io_rw_ext_helper(false, function, address, 0, dst, count)
}

pub fn sdio_memcpy_toio(function: i32, address: u32, src: *mut u8, count: i32) -> i32 {
    sdio_io_rw_ext_helper(true, function, address, 0, src, count)
}

pub fn sdio_memcpy_fromio(function: i32, dst: *mut u8, address: u32, count: i32) -> i32 {
    sdio_io_rw_ext_helper(false, function, address, 1, dst, count)
}

fn sdio_handle_interrupt(_token: u32) {
    let status = unsafe { read_reg(SDIO, SDIO_IRQ) };
    unsafe { write_reg(SDIO, SDIO_IRQ, status); }
    if status & 2 != 0 {
        unsafe { write_reg(SDIO, SDIO_IRQMASK, read_reg(SDIO, SDIO_IRQMASK) & !2); }
        let mut reg = 0u8;
        let ret = sdio_io_rw_direct(false, 0, 0x5, 0, Some(&mut reg));
        if ret == 0 {
            for i in 1..=8 {
                if reg & (1 << i) != 0 {
                    if let Some(f) = get_fn(i) {
                        if let Some(h) = f.irq_handler {
                            h(f.irq_handler_token);
                        }
                    }
                }
            }
        }
        unsafe { write_reg(SDIO, SDIO_IRQMASK, read_reg(SDIO, SDIO_IRQMASK) | 2); }
    }
}

pub fn sdio_enable_func(function: i32) -> i32 {
    let mut reg = 0u8;
    let mut ret = sdio_io_rw_direct(false, 0, 0x2, 0, Some(&mut reg));
    if ret != 0 {
        crate::util::buffer_printf(&format!("sdio: failed to enable function {}\n", function));
        return ret;
    }
    reg |= 1 << function;
    ret = sdio_io_rw_direct(true, 0, 0x2, reg, None);
    if ret != 0 {
        crate::util::buffer_printf(&format!("sdio: failed to enable function {}\n", function));
        return ret;
    }
    let start = timer_get_system_microtime();
    let timeout = get_fn(function).map(|f| f.enable_timeout).unwrap_or(1000);
    let mut guard = 0;
    loop {
        ret = sdio_io_rw_direct(false, 0, 0x3, 0, Some(&mut reg));
        if ret != 0 { break; }
        if reg & (1 << function) != 0 { break; }
        if has_elapsed(start, timeout.max(0) as u64 * 1000) != 0 || (cfg!(not(target_arch = "arm")) && guard > 16) {
            ret = ERROR_TIMEOUT;
            break;
        }
        guard += 1;
    }
    if ret != 0 {
        crate::util::buffer_printf(&format!("sdio: failed to enable function {}\n", function));
        return ret;
    }
    crate::util::buffer_printf(&format!("sdio: enabled function {}\n", function));
    0
}

pub fn sdio_status() {
    crate::util::buffer_printf("SDIO controller registers:\n\n");
    let regs = [
        ("ctrl", SDIO_CTRL), ("dctrl", SDIO_DCTRL), ("cmd", SDIO_CMD), ("argu", SDIO_ARGU),
        ("state", SDIO_STATE), ("stac", SDIO_STAC), ("dsta", SDIO_DSTA), ("fsta", SDIO_FSTA),
        ("resp0", SDIO_RESP0), ("resp1", SDIO_RESP1), ("resp2", SDIO_RESP2), ("resp3", SDIO_RESP3),
        ("clkdiv", SDIO_CLKDIV), ("csr", SDIO_CSR), ("irq", SDIO_IRQ), ("irqMask", SDIO_IRQMASK),
        ("baddr", SDIO_BADDR), ("blklen", SDIO_BLKLEN), ("numblk", SDIO_NUMBLK), ("remblk", SDIO_REMBLK),
    ];
    for (name, off) in regs {
        let v = unsafe { read_reg(SDIO, off) };
        crate::util::buffer_printf(&format!("{:<8}= 0x{:08x}\n", name, v));
    }
    crate::util::buffer_printf(&format!("Status: 0x{:x}\r\n", (unsafe { read_reg(SDIO, SDIO_DSTA) } >> 15) & 0xF));
    crate::util::buffer_printf(&format!("OCR: 0x{:x}\r\n", unsafe { read_reg(SDIO, SDIO_RESP0) } >> 7));
    let _ = sdio_reg(0);
}

pub fn register_commands() {
    fn cmd_status(_argv: &[String]) -> u32 {
        sdio_status();
        0
    }
    fn cmd_setup(_argv: &[String]) -> u32 {
        let _ = sdio_setup();
        0
    }
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "sdio_status", description: "display sdio registers", routine: cmd_status,
    });
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "sdio_setup", description: "restart SDIO stuff", routine: cmd_setup,
    });
}
