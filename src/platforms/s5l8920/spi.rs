//! Port of `plat-s5l8920/spi.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::{clock_gate_switch, clock_get_frequency};
use super::interrupt::{interrupt_enable, interrupt_install};
use super::platform::*;
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::{FrequencyBase, SPIClockSource, SPIWordSize, ON};

pub const SPIRegs: [SPIRegister; NUM_SPIPORTS] = [
    SPIRegister { control: SPI0 + 0, config: SPI0 + 4, status: SPI0 + 8, pin: SPI0 + 0xC, tx_data: SPI0 + 0x10, rx_data: SPI0 + 0x20, clk_div: SPI0 + 0x30, rx_count: SPI0 + 0x34, reg20: SPI0 + 0x38, reg24: SPI0 + 0x3C, reg28: SPI0 + 0x40, reg2c: SPI0 + 0x44, reg30: SPI0 + 0x48, tx_count: SPI0 + 0x4C, gate: SPI0_CLOCKGATE, irq: SPI0_IRQ },
    SPIRegister { control: SPI1 + 0, config: SPI1 + 4, status: SPI1 + 8, pin: SPI1 + 0xC, tx_data: SPI1 + 0x10, rx_data: SPI1 + 0x20, clk_div: SPI1 + 0x30, rx_count: SPI1 + 0x34, reg20: SPI1 + 0x38, reg24: SPI1 + 0x3C, reg28: SPI1 + 0x40, reg2c: SPI1 + 0x44, reg30: SPI1 + 0x48, tx_count: SPI1 + 0x4C, gate: SPI1_CLOCKGATE, irq: SPI1_IRQ },
    SPIRegister { control: SPI2 + 0, config: SPI2 + 4, status: SPI2 + 8, pin: SPI2 + 0xC, tx_data: SPI2 + 0x10, rx_data: SPI2 + 0x20, clk_div: SPI2 + 0x30, rx_count: SPI2 + 0x34, reg20: SPI2 + 0x38, reg24: SPI2 + 0x3C, reg28: SPI2 + 0x40, reg2c: SPI2 + 0x44, reg30: SPI2 + 0x48, tx_count: SPI2 + 0x4C, gate: SPI2_CLOCKGATE, irq: SPI2_IRQ },
    SPIRegister { control: SPI3 + 0, config: SPI3 + 4, status: SPI3 + 8, pin: SPI3 + 0xC, tx_data: SPI3 + 0x10, rx_data: SPI3 + 0x20, clk_div: SPI3 + 0x30, rx_count: SPI3 + 0x34, reg20: SPI3 + 0x38, reg24: SPI3 + 0x3C, reg28: SPI3 + 0x40, reg2c: SPI3 + 0x44, reg30: SPI3 + 0x48, tx_count: SPI3 + 0x4C, gate: SPI3_CLOCKGATE, irq: SPI3_IRQ },
    SPIRegister { control: SPI4 + 0, config: SPI4 + 4, status: SPI4 + 8, pin: SPI4 + 0xC, tx_data: SPI4 + 0x10, rx_data: SPI4 + 0x20, clk_div: SPI4 + 0x30, rx_count: SPI4 + 0x34, reg20: SPI4 + 0x38, reg24: SPI4 + 0x3C, reg28: SPI4 + 0x40, reg2c: SPI4 + 0x44, reg30: SPI4 + 0x48, tx_count: SPI4 + 0x4C, gate: SPI4_CLOCKGATE, irq: SPI4_IRQ },
];

#[derive(Clone, Copy)]
pub struct SPIStruct {
    pub registers: SPIRegister,
    pub clock_source: SPIClockSource,
    pub config: u32,
    pub word_size: i32,
    pub tx_buffer: *const u8,
    pub tx_length: u32,
    pub tx_done: u32,
    pub rx_buffer: *mut u8,
    pub rx_length: u32,
    pub rx_done: u32,
}

impl Default for SPIStruct {
    fn default() -> Self {
        SPIStruct {
            registers: SPIRegister { control: 0, config: 0, status: 0, pin: 0, tx_data: 0, rx_data: 0, clk_div: 0, rx_count: 0, reg20: 0, reg24: 0, reg28: 0, reg2c: 0, reg30: 0, tx_count: 0, gate: 0, irq: 0 },
            clock_source: SPIClockSource::Pclk,
            config: 0, word_size: 0,
            tx_buffer: core::ptr::null(), tx_length: 0, tx_done: 0,
            rx_buffer: core::ptr::null_mut(), rx_length: 0, rx_done: 0,
        }
    }
}

pub static mut SPIDATA: [SPIStruct; NUM_SPIPORTS] = [SPIStruct {
    registers: SPIRegister { control: 0, config: 0, status: 0, pin: 0, tx_data: 0, rx_data: 0, clk_div: 0, rx_count: 0, reg20: 0, reg24: 0, reg28: 0, reg2c: 0, reg30: 0, tx_count: 0, gate: 0, irq: 0 }, clock_source: SPIClockSource::Pclk, config: 0,
    word_size: 0, tx_buffer: core::ptr::null(), tx_length: 0, tx_done: 0,
    rx_buffer: core::ptr::null_mut(), rx_length: 0, rx_done: 0,
}; NUM_SPIPORTS];

/// Blocking wait matching the C `while (...) task_yield();` loops. On the
/// host simulator there is no SPI IRQ source, so cap the wait so calls never
/// spin forever.
fn wait_until(mut condition: impl FnMut() -> bool) {
    #[cfg(target_arch = "arm")]
    {
        while !condition() {
            crate::tasks::task_yield();
        }
    }
    #[cfg(not(target_arch = "arm"))]
    {
        for _ in 0..1024 {
            if condition() {
                return;
            }
            core::hint::spin_loop();
        }
    }
}

pub fn spi_set_baud(bus: i32, baud: i32, word_size: SPIWordSize, is_master: i32, cpol: i32, cpha: i32) {
    if bus < 0 || bus as usize >= NUM_SPIPORTS { return; }
    let ws = match word_size {
        SPIWordSize::SpiWordSize8 => 0u32,
        SPIWordSize::SpiWordSize16 => 1,
        SPIWordSize::SpiWordSize32 => 2,
    };
    unsafe {
        let spi = &mut SPIDATA[bus as usize];
        spi.word_size = ws as i32;
        write_reg(0, spi.registers.control, 0);
        spi.config = if is_master != 0 { 0x18 } else { 0 };
        let freq = clock_get_frequency(match spi.clock_source {
            SPIClockSource::Nclk => FrequencyBase::Fixed,
            SPIClockSource::Pclk => FrequencyBase::Peripheral,
        });
        let div = if baud > 0 { freq / baud as u32 } else { 1 };
        spi.config |= ((cpha as u32) << 1) | ((cpol as u32) << 2)
            | (ws << SPISETUP_WORDSIZE_SHIFT) | 0x20;
        if let SPIClockSource::Nclk = spi.clock_source { spi.config |= SPISETUP_CLOCKSOURCE; }
        write_reg(0, spi.registers.clk_div, div);
        write_reg(0, spi.registers.config, spi.config);
        write_reg(0, spi.registers.pin, 2);
        write_reg(0, spi.registers.control, 1);
    }
}

/// Faithful port of the C `spi_txdata`. `from`/`to` are byte lengths which the
/// C implementation shifts right by `wordSize` before indexing typed pointers.
fn spi_txdata(spi: &SPIStruct, buff: *const u8, from: i32, to: i32) {
    if buff.is_null() { return; }
    unsafe {
        let i = from >> spi.word_size;
        let j = to >> spi.word_size;
        match spi.word_size {
            0 => {
                let buf = buff as *const u8;
                for idx in i..j {
                    write_reg(0, spi.registers.tx_data, *buf.offset(idx as isize) as u32);
                }
            }
            1 => {
                let buf = buff as *const u16;
                for idx in i..j {
                    write_reg(0, spi.registers.tx_data, *buf.offset(idx as isize) as u32);
                }
            }
            2 => {
                let buf = buff as *const u32;
                for idx in i..j {
                    write_reg(0, spi.registers.tx_data, *buf.offset(idx as isize));
                }
            }
            _ => {}
        }
    }
}

fn spi_rxdata(spi: &SPIStruct, buff: *mut u8, from: i32, to: i32) {
    if buff.is_null() { return; }
    unsafe {
        let i = from >> spi.word_size;
        let j = to >> spi.word_size;
        match spi.word_size {
            0 => {
                let buf = buff;
                for idx in i..j {
                    *buf.offset(idx as isize) = read_reg(0, spi.registers.rx_data) as u8;
                }
            }
            1 => {
                let buf = buff as *mut u16;
                for idx in i..j {
                    *buf.offset(idx as isize) = read_reg(0, spi.registers.rx_data) as u16;
                }
            }
            2 => {
                let buf = buff as *mut u32;
                for idx in i..j {
                    *buf.offset(idx as isize) = read_reg(0, spi.registers.rx_data);
                }
            }
            _ => {}
        }
    }
}

pub fn spi_rx(port: i32, buffer: *mut u8, len: i32, block: i32, no_transmit_junk: i32) -> i32 {
    if port < 0 || port as usize >= NUM_SPIPORTS { return -1; }
    unsafe {
        let spi = &mut SPIDATA[port as usize];
        let c = read_reg(0, spi.registers.control);
        write_reg(0, spi.registers.control, c | (1 << 2));
        let c = read_reg(0, spi.registers.control);
        write_reg(0, spi.registers.control, c | (1 << 3));

        // Set len to number of words.
        let len = (len + ((1 << spi.word_size) - 1)) >> spi.word_size;

        spi.tx_buffer = core::ptr::null();
        spi.rx_buffer = buffer;
        spi.rx_done = 0;
        spi.rx_length = len as u32;

        if no_transmit_junk == 0 {
            spi.config |= 1;
        } else {
            spi.config |= 0x20_0000;
            write_reg(0, spi.registers.tx_count, len as u32);
        }

        write_reg(0, spi.registers.rx_count, len as u32);
        spi.config |= 0x180;
        write_reg(0, spi.registers.config, spi.config);
        write_reg(0, spi.registers.control, 1);

        if block != 0 {
            wait_until(|| {
                let s = &SPIDATA[port as usize];
                s.rx_buffer.is_null() && s.tx_buffer.is_null()
            });
            return len;
        }
    }
    0
}

pub fn spi_tx(port: i32, buffer: *const u8, len: i32, block: i32, unknown: i32) -> i32 {
    if port < 0 || port as usize >= NUM_SPIPORTS { return -1; }
    unsafe {
        let spi = &mut SPIDATA[port as usize];
        let c = read_reg(0, spi.registers.control);
        write_reg(0, spi.registers.control, c | (1 << 2));
        let c = read_reg(0, spi.registers.control);
        write_reg(0, spi.registers.control, c | (1 << 3));

        // Set len to number of words.
        let len = (len + ((1 << spi.word_size) - 1)) >> spi.word_size;

        spi.tx_buffer = buffer;
        spi.rx_buffer = core::ptr::null_mut();
        spi.tx_length = len as u32;
        if len > MAX_TX_BUFFER as i32 {
            spi.tx_done = MAX_TX_BUFFER;
        } else {
            spi.tx_done = len as u32;
        }

        if unknown == 0 {
            write_reg(0, spi.registers.rx_count, 0);
        } else {
            spi.config |= 0x80;
        }

        spi_txdata(spi, buffer, 0, spi.tx_done as i32);

        spi.config |= 0x20_0100;
        write_reg(0, spi.registers.tx_count, len as u32);
        write_reg(0, spi.registers.config, spi.config);
        write_reg(0, spi.registers.control, 1);

        if block != 0 {
            wait_until(|| {
                let s = &SPIDATA[port as usize];
                s.tx_buffer.is_null()
                    && ((read_reg(0, s.registers.status) >> 6) & 0x1f) == 0
            });
            return len;
        }
    }
    0
}

fn handle_tx(spi: &mut SPIStruct, status: u32) {
    if !spi.tx_buffer.is_null() {
        let avail = MAX_TX_BUFFER - ((status >> 6) & 0x1f);
        let mut left = spi.tx_length.saturating_sub(spi.tx_done);
        let avail = avail.min(left);
        left = avail;
        spi_txdata(spi, spi.tx_buffer, spi.tx_done as i32, (spi.tx_done + left) as i32);
        spi.tx_done += left;
        if spi.tx_done >= spi.tx_length {
            spi.tx_buffer = core::ptr::null();
            spi.tx_length = 0;
            spi.tx_done = 0;
            spi.config &= !0x20_0000;
            unsafe { write_reg(0, spi.registers.config, spi.config); }
        }
    }
}

fn handle_rx(spi: &mut SPIStruct, status: u32) {
    if !spi.rx_buffer.is_null() {
        let mut avail = (status >> 11) & 0x1f;
        let left = spi.rx_length.saturating_sub(spi.rx_done);
        if avail > left { avail = left; }
        if avail > 0 {
            spi_rxdata(spi, spi.rx_buffer, spi.rx_done as i32, (spi.rx_done + avail) as i32);
            spi.rx_done += avail;
        }
        // The C code increments rxDone a second time here.
        spi.rx_done += avail;
        if spi.rx_done >= spi.rx_length {
            spi.rx_buffer = core::ptr::null_mut();
            spi.rx_length = 0;
            spi.rx_done = 0;
            spi.config &= !0x81;
            unsafe { write_reg(0, spi.registers.config, spi.config); }
        }
    }
}

fn handle_complete(spi: &mut SPIStruct) {
    if spi.tx_buffer.is_null() && spi.rx_buffer.is_null() {
        spi.config &= !0x200_181;
        unsafe { write_reg(0, spi.registers.config, spi.config); }
    }
}

fn spi_irq_handler(port: u32) {
    let idx = port as usize;
    if idx >= NUM_SPIPORTS { return; }
    unsafe {
        let spi = &mut SPIDATA[idx];
        let status = read_reg(0, spi.registers.status);

        if (status & 1) != 0 && (status & 0x40_0002) == 0 {
            // goto do_rx
            handle_rx(spi, status);
            handle_complete(spi);
        } else if (status & 0x40_0002) == 0 {
            // goto complete
            handle_complete(spi);
        } else {
            // while (TRUE) { tx; do_rx: rx; complete: ...; break; }
            handle_tx(spi, status);
            handle_rx(spi, status);
            handle_complete(spi);
        }

        write_reg(0, spi.registers.status, status);
    }
}

pub fn spi_setup() -> i32 {
    for i in 0..NUM_SPIPORTS {
        // Only enable SPIs 0-2.
        if ((0x7u32 >> i) & 1) == 0 { continue; }
        unsafe {
            SPIDATA[i] = SPIStruct::default();
            SPIDATA[i].registers = SPIRegs[i];
            SPIDATA[i].clock_source = SPIClockSource::Nclk;
            clock_gate_switch(SPIRegs[i].gate, ON);
            write_reg(0, SPIDATA[i].registers.control, 0);
            interrupt_install(SPIRegs[i].irq as i32, spi_irq_handler, i as u32);
            interrupt_enable(SPIRegs[i].irq as i32);
        }
    }
    0
}

pub fn register_commands() {}
