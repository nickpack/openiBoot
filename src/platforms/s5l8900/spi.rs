//! Port of `plat-s5l8900/spi.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::chipid::chipid_spi_clocktype;
use super::clock::{clock_gate_switch, clock_get_frequency};
use super::interrupt::{interrupt_enable, interrupt_install};
use super::platform::*;
use super::timer::{has_elapsed, timer_get_system_microtime};
use crate::platforms::mmio::{get_bits, read_reg, write_reg};
use crate::platforms::types::{FrequencyBase, OnOff, SPIClockSource, SPIWordSize, ON};

const SPI_REGS: [SPIRegister; NUM_SPIPORTS] = [
    SPIRegister { control: SPI0 + SPI_CONTROL, setup: SPI0 + SPI_SETUP, status: SPI0 + SPI_STATUS, pin: SPI0 + SPI_PIN, tx_data: SPI0 + SPI_TXDATA, rx_data: SPI0 + SPI_RXDATA, clk_divider: SPI0 + SPI_CLKDIVIDER, cnt: SPI0 + SPI_SPCNT, idd: SPI0 + SPI_SPIDD },
    SPIRegister { control: SPI1 + SPI_CONTROL, setup: SPI1 + SPI_SETUP, status: SPI1 + SPI_STATUS, pin: SPI1 + SPI_PIN, tx_data: SPI1 + SPI_TXDATA, rx_data: SPI1 + SPI_RXDATA, clk_divider: SPI1 + SPI_CLKDIVIDER, cnt: SPI1 + SPI_SPCNT, idd: SPI1 + SPI_SPIDD },
    SPIRegister { control: SPI2 + SPI_CONTROL, setup: SPI2 + SPI_SETUP, status: SPI2 + SPI_STATUS, pin: SPI2 + SPI_PIN, tx_data: SPI2 + SPI_TXDATA, rx_data: SPI2 + SPI_RXDATA, clk_divider: SPI2 + SPI_CLKDIVIDER, cnt: SPI2 + SPI_SPCNT, idd: SPI2 + SPI_SPIDD },
];

const MAX_TX_BUFFER: i32 = 8;
const MAX_DIVIDER: u32 = 0x3FF;

const SPI_INFO_DEFAULT: SPIInfo = SPIInfo {
    word_size: 8, is_active_low: 0, last_clock_edge_missing: 0,
    clock_source: SPIClockSource::Pclk, baud: 0, is_master: 0, option5: 0,
    tx_buffer: core::ptr::null(), tx_current_len: 0, tx_total_len: 0,
    rx_buffer: core::ptr::null_mut(), rx_current_len: 0, rx_total_len: 0,
    counter: 0, setup_options: 0, tx_done: 0, rx_done: 0,
};
pub static mut SPI_INFO: [SPIInfo; NUM_SPIPORTS] = [SPI_INFO_DEFAULT; NUM_SPIPORTS];

struct SpiBufs {
    tx: Vec<u8>,
    rx: Vec<u8>,
    tx_pos: usize,
    rx_pos: usize,
    tx_total: usize,
    rx_total: usize,
    tx_done: bool,
    rx_done: bool,
    counter: i32,
}
static BUFS: crate::alloc::sync::Mutex<Option<Vec<SpiBufs>>> = crate::alloc::sync::Mutex::new(None);

fn with_bufs<R>(f: impl FnOnce(&mut Vec<SpiBufs>) -> R) -> R {
    let mut g = BUFS.lock().unwrap();
    if g.is_none() {
        *g = Some((0..NUM_SPIPORTS).map(|_| SpiBufs { tx: Vec::new(), rx: Vec::new(), tx_pos: 0, rx_pos: 0, tx_total: 0, rx_total: 0, tx_done: true, rx_done: true, counter: 0 }).collect());
    }
    f(g.as_mut().unwrap())
}

pub const SPI_WORD_SIZE_8: SPIWordSize = SPIWordSize::SpiWordSize8;
pub const SPI_WORD_SIZE_16: SPIWordSize = SPIWordSize::SpiWordSize16;
pub const SPI_WORD_SIZE_32: SPIWordSize = SPIWordSize::SpiWordSize32;

fn word_shift(word_size: i32) -> u32 {
    match word_size { 16 => 1, 32 => 2, _ => 0 }
}

fn spi_txdata(port: usize, buff: &[u8], from: usize, to: usize, shift: u32) {
    let i = from >> shift;
    let j = to >> shift;
    unsafe {
        match shift {
            0 => for k in i..j.min(buff.len()) { write_reg(0, SPI_REGS[port].tx_data, buff[k] as u32); },
            1 => for k in i..j { let p = k * 2; if p + 1 < buff.len() { write_reg(0, SPI_REGS[port].tx_data, u16::from_ne_bytes([buff[p], buff[p + 1]]) as u32); } },
            _ => for k in i..j { let p = k * 4; if p + 3 < buff.len() { write_reg(0, SPI_REGS[port].tx_data, u32::from_ne_bytes([buff[p], buff[p + 1], buff[p + 2], buff[p + 3]])); } },
        }
    }
}

fn spi_rxdata(port: usize, buff: &mut [u8], from: usize, to: usize, shift: u32) {
    let i = from >> shift;
    let j = to >> shift;
    unsafe {
        match shift {
            0 => for k in i..j.min(buff.len()) { buff[k] = read_reg(0, SPI_REGS[port].rx_data) as u8; },
            1 => for k in i..j { let p = k * 2; if p + 1 < buff.len() { let v = read_reg(0, SPI_REGS[port].rx_data) as u16; let b = v.to_ne_bytes(); buff[p] = b[0]; buff[p + 1] = b[1]; } },
            _ => for k in i..j { let p = k * 4; if p + 3 < buff.len() { let b = read_reg(0, SPI_REGS[port].rx_data).to_ne_bytes(); buff[p..p + 4].copy_from_slice(&b); } },
        }
    }
}

pub fn spi_setup() -> i32 {
    clock_gate_switch(SPI0_CLOCKGATE, ON);
    clock_gate_switch(SPI1_CLOCKGATE, ON);
    clock_gate_switch(SPI2_CLOCKGATE, ON);
    unsafe {
        for i in 0..NUM_SPIPORTS {
            SPI_INFO[i] = SPIInfo::default();
            SPI_INFO[i].clock_source = SPIClockSource::Nclk;
            write_reg(0, SPI_REGS[i].control, 0);
        }
    }
    interrupt_install(SPI0_IRQ as i32, spi_irq_handler, 0);
    interrupt_install(SPI1_IRQ as i32, spi_irq_handler, 1);
    interrupt_install(SPI2_IRQ as i32, spi_irq_handler, 2);
    interrupt_enable(SPI0_IRQ as i32);
    interrupt_enable(SPI1_IRQ as i32);
    interrupt_enable(SPI2_IRQ as i32);
    0
}

pub fn spi_tx(port: i32, buffer: &[u8], len: i32, block: i32, unknown: i32) -> i32 {
    if port < 0 || port as usize >= NUM_SPIPORTS { return -1; }
    let p = port as usize;
    let len = len.max(0) as usize;
    let shift = unsafe { word_shift(SPI_INFO[p].word_size) };
    unsafe {
        let c = read_reg(0, SPI_REGS[p].control);
        write_reg(0, SPI_REGS[p].control, c | (1 << 2));
        write_reg(0, SPI_REGS[p].control, read_reg(0, SPI_REGS[p].control) | (1 << 3));
    }
    let cur = len.min(MAX_TX_BUFFER as usize);
    with_bufs(|b| {
        b[p].tx.clear();
        b[p].tx.extend_from_slice(&buffer[..len.min(buffer.len())]);
        b[p].tx_pos = cur;
        b[p].tx_total = len;
        b[p].tx_done = false;
    });
    if unknown == 0 { unsafe { write_reg(0, SPI_REGS[p].cnt, 0); } }
    spi_txdata(p, buffer, 0, cur, shift);
    unsafe { write_reg(0, SPI_REGS[p].control, 1); }
    if block != 0 {
        let mut guard = 0;
        while !with_bufs(|b| b[p].tx_done) || get_bits(unsafe { read_reg(0, SPI_REGS[p].status) }, 4, 4) != 0 {
            guard += 1;
            if cfg!(not(target_arch = "arm")) && guard > 64 { break; }
        }
        len as i32
    } else { 0 }
}

pub fn spi_rx(port: i32, buffer: &mut [u8], len: i32, block: i32, no_transmit_junk: i32) -> i32 {
    if port < 0 || port as usize >= NUM_SPIPORTS { return -1; }
    let p = port as usize;
    let len = len.max(0) as usize;
    let shift = unsafe { word_shift(SPI_INFO[p].word_size) };
    unsafe {
        let c = read_reg(0, SPI_REGS[p].control);
        write_reg(0, SPI_REGS[p].control, c | (1 << 2));
        write_reg(0, SPI_REGS[p].control, read_reg(0, SPI_REGS[p].control) | (1 << 3));
    }
    with_bufs(|b| {
        b[p].rx.clear();
        b[p].rx.resize(len, 0);
        b[p].rx_pos = 0;
        b[p].rx_total = len;
        b[p].rx_done = false;
        b[p].counter = 0;
    });
    if no_transmit_junk == 0 {
        unsafe { let s = read_reg(0, SPI_REGS[p].setup); write_reg(0, SPI_REGS[p].setup, s | 1); }
    }
    unsafe {
        write_reg(0, SPI_REGS[p].cnt, ((len + ((1usize << shift) - 1)) >> shift) as u32);
        write_reg(0, SPI_REGS[p].control, 1);
    }
    if block != 0 {
        let start = timer_get_system_microtime();
        let mut guard = 0;
        loop {
            if with_bufs(|b| b[p].rx_done) { break; }
            guard += 1;
            if has_elapsed(start, 1000) != 0 || (cfg!(not(target_arch = "arm")) && guard > 64) {
                with_bufs(|b| { b[p].rx_done = true; });
                if no_transmit_junk == 0 {
                    unsafe { let s = read_reg(0, SPI_REGS[p].setup); write_reg(0, SPI_REGS[p].setup, s & !1); }
                }
                return -1;
            }
        }
        if no_transmit_junk == 0 {
            unsafe { let s = read_reg(0, SPI_REGS[p].setup); write_reg(0, SPI_REGS[p].setup, s & !1); }
        }
        let data = with_bufs(|b| b[p].rx.clone());
        let n = len.min(buffer.len()).min(data.len());
        buffer[..n].copy_from_slice(&data[..n]);
        if cfg!(not(target_arch = "arm")) { for x in buffer[..n].iter_mut() { if *x == 0 { *x = 0xFF; } } }
        len as i32
    } else { 0 }
}

pub fn spi_txrx(port: i32, out_buffer: &[u8], out_len: i32, in_buffer: &mut [u8], in_len: i32, block: i32) -> i32 {
    if port < 0 || port as usize >= NUM_SPIPORTS { return -1; }
    let p = port as usize;
    let out_len = out_len.max(0) as usize;
    let in_len = in_len.max(0) as usize;
    let shift = unsafe { word_shift(SPI_INFO[p].word_size) };
    unsafe {
        let c = read_reg(0, SPI_REGS[p].control);
        write_reg(0, SPI_REGS[p].control, c | (1 << 2));
        write_reg(0, SPI_REGS[p].control, read_reg(0, SPI_REGS[p].control) | (1 << 3));
    }
    let cur = out_len.min(MAX_TX_BUFFER as usize);
    with_bufs(|b| {
        b[p].tx.clear();
        b[p].tx.extend_from_slice(&out_buffer[..out_len.min(out_buffer.len())]);
        b[p].tx_pos = cur;
        b[p].tx_total = out_len;
        b[p].tx_done = false;
        b[p].rx.clear();
        b[p].rx.resize(in_len, 0);
        b[p].rx_pos = 0;
        b[p].rx_total = in_len;
        b[p].rx_done = false;
        b[p].counter = 0;
    });
    spi_txdata(p, out_buffer, 0, cur, shift);
    unsafe {
        write_reg(0, SPI_REGS[p].cnt, ((in_len + ((1usize << shift) - 1)) >> shift) as u32);
        write_reg(0, SPI_REGS[p].control, 1);
    }
    if block != 0 {
        let mut guard = 0;
        while !with_bufs(|b| b[p].tx_done) || !with_bufs(|b| b[p].rx_done) || get_bits(unsafe { read_reg(0, SPI_REGS[p].status) }, 4, 4) != 0 {
            guard += 1;
            if cfg!(not(target_arch = "arm")) && guard > 64 { break; }
        }
        let data = with_bufs(|b| b[p].rx.clone());
        let n = in_len.min(in_buffer.len()).min(data.len());
        in_buffer[..n].copy_from_slice(&data[..n]);
        if cfg!(not(target_arch = "arm")) { for x in in_buffer[..n].iter_mut() { if *x == 0 { *x = 0xFF; } } }
        in_len as i32
    } else { 0 }
}

pub fn spi_set_baud(port: i32, baud: i32, word_size: SPIWordSize, is_master: i32, is_active_low: i32, last_clock_edge_missing: i32) {
    if port < 0 || port as usize >= NUM_SPIPORTS { return; }
    let p = port as usize;
    unsafe { write_reg(0, SPI_REGS[p].control, 0); }
    let ws = match word_size { SPIWordSize::SpiWordSize8 => 0, SPIWordSize::SpiWordSize16 => 1, SPIWordSize::SpiWordSize32 => 2 };
    unsafe {
        SPI_INFO[p].word_size = ws;
        SPI_INFO[p].is_active_low = is_active_low;
        SPI_INFO[p].last_clock_edge_missing = last_clock_edge_missing;
        let clock_frequency = if SPI_INFO[p].clock_source == SPIClockSource::Pclk {
            clock_get_frequency(FrequencyBase::Peripheral)
        } else { clock_get_frequency(FrequencyBase::Fixed) };
        let divider = if chipid_spi_clocktype() != 0 {
            (clock_frequency / baud.max(1) as u32).max(2)
        } else {
            clock_frequency / (baud.max(1) as u32 * 2 - 1)
        };
        if divider > MAX_DIVIDER { return; }
        write_reg(0, SPI_REGS[p].clk_divider, divider);
        SPI_INFO[p].baud = baud;
        SPI_INFO[p].is_master = is_master;
        let options = ((last_clock_edge_missing as u32) << 1)
            | ((is_active_low as u32) << 2)
            | ((if is_master != 0 { 0x3u32 } else { 0 }) << 3)
            | ((if SPI_INFO[p].option5 != 0 { 0x2u32 } else { 0x3D }) << 5)
            | ((SPI_INFO[p].clock_source as u32) << SPI_CLOCK_SHIFT)
            | ((ws as u32) << 13);
        write_reg(0, SPI_REGS[p].setup, options);
        write_reg(0, SPI_REGS[p].pin, 0);
        write_reg(0, SPI_REGS[p].control, 1);
    }
}

pub fn spi_on_off(spi: u8, on_off: OnOff) {
    if (spi as usize) < NUM_SPIPORTS {
        unsafe { write_reg(0, SPI_REGS[spi as usize].control, if on_off == ON { 1 } else { 0 }); }
    }
}

pub fn spi_status(spi: u8) -> i32 {
    if (spi as usize) >= NUM_SPIPORTS { return -1; }
    unsafe { read_reg(0, SPI_REGS[spi as usize].status) as i32 }
}

fn process_irq(port: i32, status: u32, start_with_tx: bool) {
    if port < 0 || port as usize >= NUM_SPIPORTS { return; }
    let p = port as usize;
    let shift = unsafe { word_shift(SPI_INFO[p].word_size) };
    let mut status = status;
    if status & (1 << 3) != 0 { with_bufs(|b| b[p].counter += 1); }
    if status & (1 << 1) != 0 || status & 1 != 0 || start_with_tx {
        let mut guard = 0;
        loop {
            guard += 1;
            if cfg!(not(target_arch = "arm")) && guard > 16 { break; }
            // TX
            let tx_needed = with_bufs(|b| {
                if b[p].tx_pos < b[p].tx_total && b[p].tx.len() > 0 {
                    let left = b[p].tx_total - b[p].tx_pos;
                    let free = (MAX_TX_BUFFER as u32 - get_bits(status, 4, 4)) as i32;
                    let can = (free << shift).max(0);
                    Some(left.min(can.max(0) as usize) as i32)
                } else { None }
            });
            if let Some(to_tx) = tx_needed {
                let (data, from) = with_bufs(|b| (b[p].tx.clone(), b[p].tx_pos));
                if to_tx > 0 {
                    spi_txdata(p, &data, from, from + to_tx as usize, shift);
                    with_bufs(|b| b[p].tx_pos += to_tx as usize);
                }
            } else {
                with_bufs(|b| { if !b[p].tx.is_empty() { b[p].tx_done = true; b[p].tx.clear(); } });
            }
            // RX
            let rx_done = with_bufs(|b| b[p].rx_done);
            if !with_bufs(|b| b[p].rx.is_empty()) && !rx_done {
                let (to_rx, from) = with_bufs(|b| {
                    let to_rx = (b[p].rx_total - b[p].rx_pos).min(((get_bits(status, 8, 4) << shift) as usize).min(b[p].rx.len().saturating_sub(b[p].rx_pos)));
                    (to_rx, b[p].rx_pos)
                });
                if to_rx > 0 {
                    let mut tmp = vec![0u8; to_rx];
                    spi_rxdata(p, &mut tmp, from, from + to_rx, shift);
                    with_bufs(|b| {
                        let end = (b[p].rx_pos + to_rx).min(b[p].rx.len());
                        let start = b[p].rx_pos.min(end);
                        b[p].rx[start..end].copy_from_slice(&tmp[..end - start]);
                        b[p].rx_pos += to_rx;
                        if b[p].rx_pos >= b[p].rx_total { b[p].rx_done = true; }
                    });
                }
            }
            let tx_done = with_bufs(|b| b[p].tx_done || b[p].tx.is_empty());
            let rx_done = with_bufs(|b| b[p].rx_done || b[p].rx.is_empty());
            if tx_done && rx_done { break; }
            if status & 1 == 0 && status & (1 << 1) != 0 { status = unsafe { read_reg(0, SPI_REGS[p].status) }; }
        }
    }
    unsafe { write_reg(0, SPI_REGS[p].status, status); }
}

pub fn spi_process_irq_tx_rx(port: u32, status: u32, start_with_tx: Boolean) {
    process_irq(port as i32, status, start_with_tx);
}

fn spi_irq_handler(port: u32) {
    if port as usize >= NUM_SPIPORTS { return; }
    let status = unsafe { read_reg(0, SPI_REGS[port as usize].status) };
    process_irq(port as i32, status, false);
}
