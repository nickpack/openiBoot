//! Port of `plat-s5l8900/wlan.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::sdio::*;
use super::timer::{has_elapsed, timer_get_system_microtime, udelay};

pub const IF_SDIO_MODEL_8385: i32 = 0x04;
pub const IF_SDIO_MODEL_8686: i32 = 0x0b;
pub const IF_SDIO_MODEL_8688: i32 = 0x10;
pub const IF_SDIO_IOPORT: u32 = 0x00;
pub const IF_SDIO_H_INT_MASK: u32 = 0x04;
pub const IF_SDIO_H_INT_OFLOW: u32 = 0x08;
pub const IF_SDIO_H_INT_UFLOW: u32 = 0x04;
pub const IF_SDIO_H_INT_DNLD: u32 = 0x02;
pub const IF_SDIO_H_INT_UPLD: u32 = 0x01;
pub const IF_SDIO_H_INT_STATUS: u32 = 0x05;
pub const IF_SDIO_H_INT_RSR: u32 = 0x06;
pub const IF_SDIO_H_INT_STATUS2: u32 = 0x07;
pub const IF_SDIO_RD_BASE: u32 = 0x10;
pub const IF_SDIO_STATUS: u32 = 0x20;
pub const IF_SDIO_IO_RDY: u8 = 0x08;
pub const IF_SDIO_CIS_RDY: u8 = 0x04;
pub const IF_SDIO_UL_RDY: u8 = 0x02;
pub const IF_SDIO_DL_RDY: u8 = 0x01;
pub const IF_SDIO_C_INT_MASK: u32 = 0x24;
pub const IF_SDIO_C_INT_STATUS: u32 = 0x28;
pub const IF_SDIO_C_INT_RSR: u32 = 0x2C;
pub const IF_SDIO_SCRATCH: u32 = 0x34;
pub const IF_SDIO_SCRATCH_OLD: u32 = 0x80fe;
pub const IF_SDIO_FW_STATUS: u32 = 0x40;
pub const IF_SDIO_FIRMWARE_OK: u16 = 0xfedc;
pub const IF_SDIO_RX_LEN: u32 = 0x42;
pub const IF_SDIO_RX_UNIT: u32 = 0x43;
pub const IF_SDIO_EVENT: u32 = 0x80fc;
pub const IF_SDIO_BLOCK_SIZE: i32 = 256;
pub const CONFIGURATION_REG: u32 = 0x03;
pub const HOST_POWER_UP: u32 = 1 << 1;

static mut SCRATCH_REG: u32 = 0;
static mut IOPORT: u32 = 0;

fn wlan_read_scratch(err: &mut i32) -> u16 {
    let mut e = 0i32;
    let mut scratch = sdio_readb(1, unsafe { SCRATCH_REG }, Some(&mut e)) as u16;
    if e == 0 {
        let hi = sdio_readb(1, unsafe { SCRATCH_REG } + 1, Some(&mut e)) as u16;
        scratch |= hi << 8;
    }
    *err = e;
    if e != 0 { 0xffff } else { scratch }
}

pub fn wlan_interrupt(_token: u32) {}

pub fn wlan_prog_helper(firmware: &[u8], size: i32) -> i32 {
    let ret = wlan_prog_helper_inner(firmware, size);
    if ret != 0 {
        crate::util::buffer_printf("wlan: failed to load helper firmware\r\n");
    }
    ret
}

fn wlan_prog_helper_inner(firmware: &[u8], size: i32) -> i32 {
    crate::util::buffer_printf("wlan: programming firmware helper...\r\n");
    let mut chunk_buffer = vec![0u8; 64];
    let mut ret = sdio_set_block_size(1, 32);
    if ret != 0 { return ret; }
    let total = size.max(0) as usize;
    let mut off = 0usize;
    let mut fw = &firmware[..firmware.len().min(total)];
    while off < total {
        let start = timer_get_system_microtime();
        let mut guard = 0;
        loop {
            let mut e = 0;
            let status = sdio_readb(1, IF_SDIO_STATUS, Some(&mut e));
            if e != 0 { return e; }
            if status & IF_SDIO_IO_RDY != 0 && status & IF_SDIO_DL_RDY != 0 { break; }
            if has_elapsed(start, 1000 * 1000) != 0 || (cfg!(not(target_arch = "arm")) && guard > 16) {
                return -1;
            }
            udelay(1000);
            guard += 1;
        }
        let chunk_size = (total - off).min(60);
        let mut payload = vec![0u8; 64];
        payload[0..4].copy_from_slice(&(chunk_size as u32).to_le_bytes());
        payload[4..4 + chunk_size].copy_from_slice(&fw[off..off + chunk_size]);
        ret = sdio_writesb(1, unsafe { IOPORT }, payload.as_mut_ptr(), 64);
        if ret != 0 { return ret; }
        off += chunk_size;
        let _ = &mut chunk_buffer;
    }
    let mut end = vec![0u8; 64];
    ret = sdio_writesb(1, unsafe { IOPORT }, end.as_mut_ptr(), 64);
    if ret != 0 { return ret; }
    crate::util::buffer_printf("wlan: waiting for helper to boot\r\n");
    let start = timer_get_system_microtime();
    let mut guard = 0;
    loop {
        let mut e = 0;
        let mut req = sdio_readb(1, IF_SDIO_RD_BASE, Some(&mut e)) as u16;
        if e != 0 { return e; }
        req |= (sdio_readb(1, IF_SDIO_RD_BASE + 1, Some(&mut e)) as u16) << 8;
        if e != 0 { return e; }
        if req != 0 { break; }
        if has_elapsed(start, 1000 * 1000) != 0 || (cfg!(not(target_arch = "arm")) && guard > 16) {
            return -1;
        }
        udelay(10000);
        guard += 1;
    }
    crate::util::buffer_printf("wlan: helper has booted!\r\n");
    let _ = &mut fw;
    0
}

pub fn wlan_prog_real(firmware: &[u8], size: usize) -> i32 {
    let ret = wlan_prog_real_inner(firmware, size);
    if ret != 0 {
        crate::util::buffer_printf("wlan: failed to load firmware\r\n");
    }
    ret
}

fn wlan_prog_real_inner(firmware: &[u8], size: usize) -> i32 {
    crate::util::buffer_printf("wlan: programming firmware...\r\n");
    let mut ret = sdio_set_block_size(1, 32);
    if ret != 0 { return ret; }
    let mut chunk_buffer = vec![0u8; 512];
    let mut off = 0usize;
    while off < size {
        let start = timer_get_system_microtime();
        let mut guard = 0;
        loop {
            let mut e = 0;
            let status = sdio_readb(1, IF_SDIO_STATUS, Some(&mut e));
            if e != 0 { return e; }
            if status & IF_SDIO_IO_RDY != 0 && status & IF_SDIO_DL_RDY != 0 { break; }
            if has_elapsed(start, 1000 * 1000) != 0 || (cfg!(not(target_arch = "arm")) && guard > 16) {
                return -1;
            }
            udelay(1000);
            guard += 1;
        }
        let mut e = 0;
        let mut req = sdio_readb(1, IF_SDIO_RD_BASE, Some(&mut e)) as u32;
        if e != 0 { return e; }
        req |= (sdio_readb(1, IF_SDIO_RD_BASE + 1, Some(&mut e)) as u32) << 8;
        if e != 0 { return e; }
        if req == 0 {
            crate::util::buffer_printf("wlan: firmware helper gave up early\r\n");
            return -1;
        }
        if req & 1 != 0 {
            crate::util::buffer_printf("wlan: firmware helper signalled error\r\n");
            return -1;
        }
        let req = (req as usize).min(size - off);
        let mut left = req;
        while left > 0 {
            let chunk_size = left.min(512);
            chunk_buffer[..chunk_size].copy_from_slice(&firmware[off..off + chunk_size]);
            let to_send = (chunk_size + 31) / 32 * 32;
            ret = sdio_writesb(1, unsafe { IOPORT }, chunk_buffer.as_mut_ptr(), to_send as i32);
            if ret != 0 { return ret; }
            off += chunk_size;
            left -= chunk_size;
        }
    }
    crate::util::buffer_printf("wlan: waiting for firmware to boot\r\n");
    let start = timer_get_system_microtime();
    let mut guard = 0;
    loop {
        let mut e = 0;
        let scratch = wlan_read_scratch(&mut e);
        if e != 0 { return e; }
        if scratch == IF_SDIO_FIRMWARE_OK { break; }
        if has_elapsed(start, 1000 * 1000) != 0 || (cfg!(not(target_arch = "arm")) && guard > 16) {
            return -1;
        }
        udelay(10000);
        guard += 1;
    }
    crate::util::buffer_printf("wlan: firmware booted!\r\n");
    0
}

pub fn wlan_setup() -> i32 {
    unsafe { SCRATCH_REG = 0x34; }
    let ret = sdio_enable_func(1);
    if ret != 0 {
        crate::util::buffer_printf("wlan: cannot enable function\r\n");
        return -1;
    }
    let ret = sdio_claim_irq(1, wlan_interrupt, 0);
    if ret != 0 {
        crate::util::buffer_printf("wlan: cannot claim irq\r\n");
        return -1;
    }
    let mut ret = 0i32;
    let mut ioport = sdio_readb(1, 0, Some(&mut ret)) as u32;
    if ret != 0 {
        crate::util::buffer_printf("wlan: cannot read ioport\r\n");
        return -1;
    }
    ioport |= (sdio_readb(1, 1, Some(&mut ret)) as u32) << 8;
    if ret != 0 {
        crate::util::buffer_printf("wlan: cannot read ioport\r\n");
        return -1;
    }
    ioport |= (sdio_readb(1, 2, Some(&mut ret)) as u32) << 16;
    if ret != 0 {
        crate::util::buffer_printf("wlan: cannot read ioport\r\n");
        return -1;
    }
    unsafe { IOPORT = ioport; }
    crate::util::buffer_printf(&format!("wlan: ioport = 0x{:x}\r\n", ioport));
    let mut err = 0i32;
    let scratch = wlan_read_scratch(&mut err);
    if err != 0 {
        crate::util::buffer_printf("wlan: cannot read scratch register\r\n");
        return -1;
    }
    crate::util::buffer_printf(&format!("wlan: firmware status = 0x{:x}\r\n", scratch));
    0
}

pub fn wlan_init() {
    let _ = wlan_setup();
}

pub fn register_commands() {
    fn parse_args(argv: &[String]) -> Option<(u32, u32)> {
        if argv.len() < 3 { return None; }
        Some((crate::util::parse_number_u32(&argv[1]), crate::util::parse_number_u32(&argv[2])))
    }
    fn cmd_helper(argv: &[String]) -> u32 {
        match parse_args(argv) {
            Some((addr, len)) => {
                let slice = unsafe { core::slice::from_raw_parts(addr as *const u8, len as usize) };
                let _ = wlan_prog_helper(slice, len as i32);
                0
            }
            None => { crate::util::buffer_printf(&format!("Usage: {} <address> <len>\r\n", argv[0])); crate::error::EINVAL }
        }
    }
    fn cmd_real(argv: &[String]) -> u32 {
        match parse_args(argv) {
            Some((addr, len)) => {
                let slice = unsafe { core::slice::from_raw_parts(addr as *const u8, len as usize) };
                let _ = wlan_prog_real(slice, len as usize);
                0
            }
            None => { crate::util::buffer_printf(&format!("Usage: {} <address> <len>\r\n", argv[0])); crate::error::EINVAL }
        }
    }
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "wlan_prog_helper", description: "program wlan fw helper", routine: cmd_helper,
    });
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "wlan_prog_real", description: "program wlan fw", routine: cmd_real,
    });
}
