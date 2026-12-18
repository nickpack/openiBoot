//! Port of `plat-s5l8720/spi.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::{clock_gate_switch, clock_get_frequency};
use super::interrupt::{interrupt_enable, interrupt_install};
use super::platform::*;
use super::timer::{has_elapsed, timer_get_system_microtime};
use crate::arch_arm::arm;
use crate::platforms::mmio::{get_bits, read_reg, write_reg};
use crate::platforms::types::{FrequencyBase, OnOff, SPIClockSource, SPIWordSize, ON};

pub const SPI_STATUS: u32 = 0x8;

const SPI_REGS: [SPIRegister; 5] = [
    SPIRegister { control: SPI0, setup: SPI0 + SETUP, status: SPI0 + SPI_STATUS, pin: SPI0 + SPIPIN, tx_data: SPI0 + TXDATA, rx_data: SPI0 + RXDATA, clk_divider: SPI0 + CLKDIVIDER, cnt: SPI0 + SPCNT, idd: SPI0 + SPIDD, unk_reg4: SPI0 + UNKREG4, unk_reg5: SPI0 + UNKREG5, unk_reg6: SPI0 + UNKREG6, unk_reg7: SPI0 + UNKREG7, tx_buffer_len: SPI0 + TXBUFFERLEN },
    SPIRegister { control: SPI1, setup: SPI1 + SETUP, status: SPI1 + SPI_STATUS, pin: SPI1 + SPIPIN, tx_data: SPI1 + TXDATA, rx_data: SPI1 + RXDATA, clk_divider: SPI1 + CLKDIVIDER, cnt: SPI1 + SPCNT, idd: SPI1 + SPIDD, unk_reg4: SPI1 + UNKREG4, unk_reg5: SPI1 + UNKREG5, unk_reg6: SPI1 + UNKREG6, unk_reg7: SPI1 + UNKREG7, tx_buffer_len: SPI1 + TXBUFFERLEN },
    SPIRegister { control: SPI2, setup: SPI2 + SETUP, status: SPI2 + SPI_STATUS, pin: SPI2 + SPIPIN, tx_data: SPI2 + TXDATA, rx_data: SPI2 + RXDATA, clk_divider: SPI2 + CLKDIVIDER, cnt: SPI2 + SPCNT, idd: SPI2 + SPIDD, unk_reg4: SPI2 + UNKREG4, unk_reg5: SPI2 + UNKREG5, unk_reg6: SPI2 + UNKREG6, unk_reg7: SPI2 + UNKREG7, tx_buffer_len: SPI2 + TXBUFFERLEN },
    SPIRegister { control: SPI3, setup: SPI3 + SETUP, status: SPI3 + SPI_STATUS, pin: SPI3 + SPIPIN, tx_data: SPI3 + TXDATA, rx_data: SPI3 + RXDATA, clk_divider: SPI3 + CLKDIVIDER, cnt: SPI3 + SPCNT, idd: SPI3 + SPIDD, unk_reg4: SPI3 + UNKREG4, unk_reg5: SPI3 + UNKREG5, unk_reg6: SPI3 + UNKREG6, unk_reg7: SPI3 + UNKREG7, tx_buffer_len: SPI3 + TXBUFFERLEN },
    SPIRegister { control: SPI4, setup: SPI4 + SETUP, status: SPI4 + SPI_STATUS, pin: SPI4 + SPIPIN, tx_data: SPI4 + TXDATA, rx_data: SPI4 + RXDATA, clk_divider: SPI4 + CLKDIVIDER, cnt: SPI4 + SPCNT, idd: SPI4 + SPIDD, unk_reg4: SPI4 + UNKREG4, unk_reg5: SPI4 + UNKREG5, unk_reg6: SPI4 + UNKREG6, unk_reg7: SPI4 + UNKREG7, tx_buffer_len: SPI4 + TXBUFFERLEN },
];

pub static mut SPI_INFO: [SPIInfo; 5] = [
    SPIInfo { word_size: 0, is_active_low: 0, last_clock_edge_missing: 0, clock_source: SPIClockSource::Nclk, baud: 0, is_master: 0, option5: 0, tx_buffer: core::ptr::null(), tx_current_len: 0, tx_total_len: 0, rx_buffer: core::ptr::null_mut(), rx_current_len: 0, rx_total_len: 0, counter: 0, setup_options: 0, tx_done: 0, rx_done: 0 },
    SPIInfo { word_size: 0, is_active_low: 0, last_clock_edge_missing: 0, clock_source: SPIClockSource::Nclk, baud: 0, is_master: 0, option5: 0, tx_buffer: core::ptr::null(), tx_current_len: 0, tx_total_len: 0, rx_buffer: core::ptr::null_mut(), rx_current_len: 0, rx_total_len: 0, counter: 0, setup_options: 0, tx_done: 0, rx_done: 0 },
    SPIInfo { word_size: 0, is_active_low: 0, last_clock_edge_missing: 0, clock_source: SPIClockSource::Nclk, baud: 0, is_master: 0, option5: 0, tx_buffer: core::ptr::null(), tx_current_len: 0, tx_total_len: 0, rx_buffer: core::ptr::null_mut(), rx_current_len: 0, rx_total_len: 0, counter: 0, setup_options: 0, tx_done: 0, rx_done: 0 },
    SPIInfo { word_size: 0, is_active_low: 0, last_clock_edge_missing: 0, clock_source: SPIClockSource::Nclk, baud: 0, is_master: 0, option5: 0, tx_buffer: core::ptr::null(), tx_current_len: 0, tx_total_len: 0, rx_buffer: core::ptr::null_mut(), rx_current_len: 0, rx_total_len: 0, counter: 0, setup_options: 0, tx_done: 0, rx_done: 0 },
    SPIInfo { word_size: 0, is_active_low: 0, last_clock_edge_missing: 0, clock_source: SPIClockSource::Nclk, baud: 0, is_master: 0, option5: 0, tx_buffer: core::ptr::null(), tx_current_len: 0, tx_total_len: 0, rx_buffer: core::ptr::null_mut(), rx_current_len: 0, rx_total_len: 0, counter: 0, setup_options: 0, tx_done: 0, rx_done: 0 },
];

pub fn spi_setup() -> i32 {
    clock_gate_switch(SPI0_CLOCKGATE, ON);
    clock_gate_switch(SPI1_CLOCKGATE, ON);
    clock_gate_switch(SPI2_CLOCKGATE, ON);
    clock_gate_switch(SPI3_CLOCKGATE, ON);
    clock_gate_switch(SPI4_CLOCKGATE, ON);
    unsafe {
        for i in 0..5 {
            SPI_INFO[i] = SPIInfo {
                word_size: 0,
                is_active_low: 0,
                last_clock_edge_missing: 0,
                clock_source: SPIClockSource::Nclk,
                baud: 0,
                is_master: 0,
                option5: 0,
                tx_buffer: core::ptr::null(),
                tx_current_len: 0,
                tx_total_len: 0,
                rx_buffer: core::ptr::null_mut(),
                rx_current_len: 0,
                rx_total_len: 0,
                counter: 0,
                setup_options: 0,
                tx_done: 0,
                rx_done: 0,
            };
            write_reg(0, SPI_REGS[i].control, 0);
        }
    }
    interrupt_install(SPI0_IRQ as i32, spi_irq_handler, 0);
    interrupt_install(SPI1_IRQ as i32, spi_irq_handler, 1);
    interrupt_install(SPI2_IRQ as i32, spi_irq_handler, 2);
    interrupt_install(SPI3_IRQ as i32, spi_irq_handler, 3);
    interrupt_install(SPI4_IRQ as i32, spi_irq_handler, 4);
    interrupt_enable(SPI0_IRQ as i32);
    interrupt_enable(SPI1_IRQ as i32);
    interrupt_enable(SPI2_IRQ as i32);
    interrupt_enable(SPI3_IRQ as i32);
    interrupt_enable(SPI4_IRQ as i32);
    0
}

unsafe fn spi_txdata(port: usize, buff: *const u8, from: i32, to: i32) {
    let ws = SPI_INFO[port].word_size;
    let i0 = from >> ws;
    let j = to >> ws;
    match ws {
        0 => { let b = buff; for i in i0..j { write_reg(0, SPI_REGS[port].tx_data, *b.offset(i as isize) as u32); } }
        1 => { let b = buff as *const u16; for i in i0..j { write_reg(0, SPI_REGS[port].tx_data, *b.offset(i as isize) as u32); } }
        _ => { let b = buff as *const u32; for i in i0..j { write_reg(0, SPI_REGS[port].tx_data, *b.offset(i as isize)); } }
    }
}

unsafe fn spi_rxdata(port: usize, buff: *mut u8, from: i32, to: i32) {
    let ws = SPI_INFO[port].word_size;
    let i0 = from >> ws;
    let j = to >> ws;
    match ws {
        0 => { for i in i0..j { *buff.offset(i as isize) = read_reg(0, SPI_REGS[port].rx_data) as u8; } }
        1 => { let b = buff as *mut u16; for i in i0..j { *b.offset(i as isize) = read_reg(0, SPI_REGS[port].rx_data) as u16; } }
        _ => { let b = buff as *mut u32; for i in i0..j { *b.offset(i as isize) = read_reg(0, SPI_REGS[port].rx_data); } }
    }
}

pub fn spi_tx(port: i32, buffer: &[u8], len: i32, block: i32, unknown: i32) -> i32 {
    if port < 0 || port as usize >= 5 { return -1; }
    let p = port as usize;
    unsafe {
        let c = read_reg(0, SPI_REGS[p].control);
        write_reg(0, SPI_REGS[p].control, c | (1 << 2));
        let c = read_reg(0, SPI_REGS[p].control);
        write_reg(0, SPI_REGS[p].control, c | (1 << 3));
        SPI_INFO[p].tx_buffer = buffer.as_ptr();
        SPI_INFO[p].rx_buffer = core::ptr::null_mut();
        SPI_INFO[p].rx_current_len = 0;
        SPI_INFO[p].rx_total_len = 0;
        SPI_INFO[p].tx_current_len = len.min(MAX_TX_BUFFER as i32);
        SPI_INFO[p].tx_total_len = len;
        SPI_INFO[p].tx_done = 0;
        if unknown == 0 { write_reg(0, SPI_REGS[p].cnt, 0); } else { SPI_INFO[p].setup_options |= SPISETUP_UNKN1 as i32; }
        spi_txdata(p, buffer.as_ptr(), 0, SPI_INFO[p].tx_current_len);
        write_reg(0, SPI_REGS[p].tx_buffer_len, len as u32);
        SPI_INFO[p].setup_options |= (SPISETUP_UNKN2 | SPISETUP_UNKN3) as i32;
        write_reg(0, SPI_REGS[p].setup, SPI_INFO[p].setup_options as u32);
        write_reg(0, SPI_REGS[p].control, 1);
        if block != 0 { // block
            let mut guard = 0u32;
            while SPI_INFO[p].tx_done == 0 || get_bits(read_reg(0, SPI_REGS[p].status), 6, 5) != 0 {
                if cfg!(not(target_arch = "arm")) {
                    guard += 1;
                    if guard > 1024 { break; }
                }
                core::hint::spin_loop();
            }
            len
        } else { 0 }
    }
}

pub fn spi_rx(port: i32, buffer: &mut [u8], len: i32, block: i32, no_transmit_junk: i32) -> i32 {
    if port < 0 || port as usize >= 5 { return -1; }
    let p = port as usize;
    unsafe {
        let c = read_reg(0, SPI_REGS[p].control);
        write_reg(0, SPI_REGS[p].control, c | (1 << 2));
        let c = read_reg(0, SPI_REGS[p].control);
        write_reg(0, SPI_REGS[p].control, c | (1 << 3));
        SPI_INFO[p].rx_buffer = buffer.as_mut_ptr();
        SPI_INFO[p].rx_done = 0;
        SPI_INFO[p].rx_current_len = 0;
        SPI_INFO[p].rx_total_len = len;
        SPI_INFO[p].counter = 0;
        SPI_INFO[p].tx_buffer = core::ptr::null();
        SPI_INFO[p].tx_current_len = 0;
        SPI_INFO[p].tx_total_len = 0;
        write_reg(0, SPI_REGS[p].cnt, ((len + ((1 << SPI_INFO[p].word_size) - 1)) >> SPI_INFO[p].word_size) as u32);
        write_reg(0, SPI_REGS[p].control, 1);
        if no_transmit_junk == 0 { SPI_INFO[p].setup_options |= 1; } else { write_reg(0, SPI_REGS[p].tx_buffer_len, len as u32); SPI_INFO[p].setup_options |= SPISETUP_UNKN3 as i32; }
        SPI_INFO[p].setup_options |= (SPISETUP_UNKN1 | SPISETUP_UNKN2) as i32;
        write_reg(0, SPI_REGS[p].setup, SPI_INFO[p].setup_options as u32);
        if block != 0 { // block
            let start = timer_get_system_microtime();
            while SPI_INFO[p].rx_done == 0 {
                if has_elapsed(start, 1000) != 0 {
                    arm::enter_critical_section();
                    SPI_INFO[p].rx_done = 1;
                    SPI_INFO[p].rx_buffer = core::ptr::null_mut();
                    arm::leave_critical_section();
                    if no_transmit_junk == 0 { SPI_INFO[p].setup_options &= !(SPISETUP_NO_TRANSMIT_JUNK as i32); write_reg(0, SPI_REGS[p].setup, SPI_INFO[p].setup_options as u32); }
                    return -1;
                }
                core::hint::spin_loop();
            }
            if no_transmit_junk == 0 { SPI_INFO[p].setup_options &= !(SPISETUP_NO_TRANSMIT_JUNK as i32); write_reg(0, SPI_REGS[p].setup, SPI_INFO[p].setup_options as u32); }
            len
        } else { 0 }
    }
}

pub fn spi_txrx(port: i32, out_buffer: &[u8], out_len: i32, in_buffer: &mut [u8], in_len: i32, block: i32) -> i32 {
    if port < 0 || port as usize >= 5 { return -1; }
    let p = port as usize;
    unsafe {
        let c = read_reg(0, SPI_REGS[p].control);
        write_reg(0, SPI_REGS[p].control, c | (1 << 2));
        let c = read_reg(0, SPI_REGS[p].control);
        write_reg(0, SPI_REGS[p].control, c | (1 << 3));
        SPI_INFO[p].tx_buffer = out_buffer.as_ptr();
        SPI_INFO[p].tx_current_len = out_len.min(MAX_TX_BUFFER as i32);
        SPI_INFO[p].tx_total_len = out_len;
        SPI_INFO[p].tx_done = 0;
        SPI_INFO[p].rx_buffer = in_buffer.as_mut_ptr();
        SPI_INFO[p].rx_done = 0;
        SPI_INFO[p].rx_current_len = 0;
        SPI_INFO[p].rx_total_len = in_len;
        SPI_INFO[p].counter = 0;
        spi_txdata(p, out_buffer.as_ptr(), 0, SPI_INFO[p].tx_current_len);
        write_reg(0, SPI_REGS[p].cnt, ((in_len + ((1 << SPI_INFO[p].word_size) - 1)) >> SPI_INFO[p].word_size) as u32);
        write_reg(0, SPI_REGS[p].control, 1);
        if block != 0 { // block
            let mut guard = 0u32;
            while SPI_INFO[p].tx_done == 0 || SPI_INFO[p].rx_done == 0 || get_bits(read_reg(0, SPI_REGS[p].status), 6, 5) != 0 {
                if cfg!(not(target_arch = "arm")) {
                    guard += 1;
                    if guard > 1024 { break; }
                }
                core::hint::spin_loop();
            }
            in_len
        } else { 0 }
    }
}

pub fn spi_set_baud(port: i32, baud: i32, word_size: SPIWordSize, is_master: i32, is_active_low: i32, last_clock_edge_missing: i32) {
    if port < 0 || port as usize >= 5 { return; }
    let p = port as usize;
    unsafe {
        write_reg(0, SPI_REGS[p].control, 0);
        SPI_INFO[p].word_size = match word_size { SPIWordSize::SpiWordSize8 => 0, SPIWordSize::SpiWordSize16 => 1, SPIWordSize::SpiWordSize32 => 2 };
        SPI_INFO[p].is_active_low = is_active_low;
        SPI_INFO[p].last_clock_edge_missing = last_clock_edge_missing;
        let clock_frequency = if SPI_INFO[p].clock_source == SPIClockSource::Pclk { clock_get_frequency(FrequencyBase::Peripheral) } else { clock_get_frequency(FrequencyBase::Fixed) };
        let mut divider = clock_frequency / (baud.max(1) as u32);
        if divider == 0 { divider = 1; }
        if divider > MAX_DIVIDER { return; }
        write_reg(0, SPI_REGS[p].clk_divider, divider);
        SPI_INFO[p].baud = baud;
        SPI_INFO[p].is_master = is_master;
        SPI_INFO[p].setup_options = ((last_clock_edge_missing << 1)
            | (is_active_low << 2)
            | ((if is_master != 0 { 0x3 } else { 0 }) << 3)
            | ((if SPI_INFO[p].option5 != 0 { 0x2 } else { 0x1 }) << 5)
            | ((SPI_INFO[p].clock_source as i32) << CLOCK_SHIFT)
            | (SPI_INFO[p].word_size << WORDSIZE_SHIFT)) as i32;
        write_reg(0, SPI_REGS[p].setup, SPI_INFO[p].setup_options as u32);
        write_reg(0, SPI_REGS[p].pin, 2);
        write_reg(0, SPI_REGS[p].control, 1);
    }
}

pub fn spi_on_off(spi: u8, on_off: OnOff) { clock_gate_switch(spi as u32, on_off); }
pub fn spi_status(spi: u8) -> i32 { unsafe { read_reg(0, SPI_REGS[spi as usize].status) as i32 } }

pub fn spi_process_irq_tx_rx(port: u32, status: u32, start_with_tx: Boolean) {
    let p = port as usize;
    if p >= 5 { return; }
    let mut should_do_tx = start_with_tx;
    unsafe {
        loop {
            if should_do_tx {
                if !SPI_INFO[p].tx_buffer.is_null() {
                    if SPI_INFO[p].tx_current_len < SPI_INFO[p].tx_total_len {
                        let mut to_tx = SPI_INFO[p].tx_total_len - SPI_INFO[p].tx_current_len;
                        let can_tx = ((MAX_TX_BUFFER as i32 - ((status >> 6) & 0x1F) as i32) << SPI_INFO[p].word_size).max(0);
                        if to_tx > can_tx { to_tx = can_tx; }
                        if to_tx > 0 {
                            spi_txdata(p, SPI_INFO[p].tx_buffer, SPI_INFO[p].tx_current_len, SPI_INFO[p].tx_current_len + to_tx);
                            SPI_INFO[p].tx_current_len += to_tx;
                        }
                    } else {
                        SPI_INFO[p].tx_done = 1;
                        SPI_INFO[p].tx_buffer = core::ptr::null();
                        SPI_INFO[p].setup_options &= !(SPISETUP_UNKN3 as i32);
                        write_reg(0, SPI_REGS[p].setup, SPI_INFO[p].setup_options as u32);
                    }
                }
            }
            should_do_tx = true;
            if SPI_INFO[p].rx_buffer.is_null() { break; }
            let mut to_rx = SPI_INFO[p].rx_total_len - SPI_INFO[p].rx_current_len;
            let can_rx = (((status >> 11) & 0x1F) as i32) << SPI_INFO[p].word_size;
            if to_rx > can_rx { to_rx = can_rx; }
            if to_rx > 0 {
                spi_rxdata(p, SPI_INFO[p].rx_buffer, SPI_INFO[p].rx_current_len, SPI_INFO[p].rx_current_len + to_rx);
                SPI_INFO[p].rx_current_len += to_rx;
            }
            if SPI_INFO[p].rx_current_len < SPI_INFO[p].rx_total_len { break; }
            SPI_INFO[p].rx_done = 1;
            SPI_INFO[p].rx_buffer = core::ptr::null_mut();
            SPI_INFO[p].setup_options &= !(SPISETUP_UNKN1 as i32);
            write_reg(0, SPI_REGS[p].setup, SPI_INFO[p].setup_options as u32);
        }
    }
}

fn spi_irq_handler(port: u32) {
    let p = port as usize;
    if p >= 5 { return; }
    unsafe {
        let status = read_reg(0, SPI_REGS[p].status);
        write_reg(0, SPI_REGS[p].status, status);
        if status & (1 << 3) != 0 { SPI_INFO[p].counter += 1; }
        if status & 1 != 0 {
            if status & ((1 << 1) | (1 << 22)) != 0 { spi_process_irq_tx_rx(port, status, true); }
            else { spi_process_irq_tx_rx(port, status, false); }
        } else if status & ((1 << 1) | (1 << 22)) != 0 {
            spi_process_irq_tx_rx(port, status, true);
        }
        if SPI_INFO[p].rx_buffer.is_null() && SPI_INFO[p].tx_buffer.is_null() {
            SPI_INFO[p].setup_options &= !(SPISETUP_UNKN2 as i32);
            write_reg(0, SPI_REGS[p].setup, SPI_INFO[p].setup_options as u32);
        }
    }
}

pub fn register_commands() {}
