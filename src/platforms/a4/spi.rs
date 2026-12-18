//! Port of `plat-a4/spi.c`.

#![allow(non_upper_case_globals, non_camel_case_types, non_snake_case, dead_code, unused_variables, unused_assignments, static_mut_refs)]


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::{clock_gate_switch, clock_get_frequency};
use super::interrupt::{interrupt_enable, interrupt_install};
use super::platform::*;
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::{FrequencyBase, SPIClockSource, SPIWordSize, ON};

pub const SPICount: usize = 5;

#[inline]
const fn tx_buffer_left(status: u32) -> u32 {
    (status >> 6) & 0x1f
}

#[inline]
const fn rx_buffer_left(status: u32) -> u32 {
    (status >> 11) & 0x1f
}

pub const MAX_TX_BUFFER: u32 = 0x1f;

pub const SPIRegs: [SPIRegister; SPICount] = [
    SPIRegister {
        control: SPI0 + 0,
        config: SPI0 + 4,
        status: SPI0 + 8,
        pin: SPI0 + 0xC,
        tx_data: SPI0 + 0x10,
        rx_data: SPI0 + 0x20,
        clk_div: SPI0 + 0x30,
        rx_count: SPI0 + 0x34,
        reg20: SPI0 + 0x38,
        reg24: SPI0 + 0x3C,
        reg28: SPI0 + 0x40,
        reg2c: SPI0 + 0x44,
        reg30: SPI0 + 0x48,
        tx_count: SPI0 + 0x4C,
        gate: SPI0_CLOCKGATE,
        irq: SPI0_IRQ,
    },
    SPIRegister {
        control: SPI1 + 0,
        config: SPI1 + 4,
        status: SPI1 + 8,
        pin: SPI1 + 0xC,
        tx_data: SPI1 + 0x10,
        rx_data: SPI1 + 0x20,
        clk_div: SPI1 + 0x30,
        rx_count: SPI1 + 0x34,
        reg20: SPI1 + 0x38,
        reg24: SPI1 + 0x3C,
        reg28: SPI1 + 0x40,
        reg2c: SPI1 + 0x44,
        reg30: SPI1 + 0x48,
        tx_count: SPI1 + 0x4C,
        gate: SPI1_CLOCKGATE,
        irq: SPI1_IRQ,
    },
    SPIRegister {
        control: SPI2 + 0,
        config: SPI2 + 4,
        status: SPI2 + 8,
        pin: SPI2 + 0xC,
        tx_data: SPI2 + 0x10,
        rx_data: SPI2 + 0x20,
        clk_div: SPI2 + 0x30,
        rx_count: SPI2 + 0x34,
        reg20: SPI2 + 0x38,
        reg24: SPI2 + 0x3C,
        reg28: SPI2 + 0x40,
        reg2c: SPI2 + 0x44,
        reg30: SPI2 + 0x48,
        tx_count: SPI2 + 0x4C,
        gate: SPI2_CLOCKGATE,
        irq: SPI2_IRQ,
    },
    SPIRegister {
        control: SPI3 + 0,
        config: SPI3 + 4,
        status: SPI3 + 8,
        pin: SPI3 + 0xC,
        tx_data: SPI3 + 0x10,
        rx_data: SPI3 + 0x20,
        clk_div: SPI3 + 0x30,
        rx_count: SPI3 + 0x34,
        reg20: SPI3 + 0x38,
        reg24: SPI3 + 0x3C,
        reg28: SPI3 + 0x40,
        reg2c: SPI3 + 0x44,
        reg30: SPI3 + 0x48,
        tx_count: SPI3 + 0x4C,
        gate: SPI3_CLOCKGATE,
        irq: SPI3_IRQ,
    },
    SPIRegister {
        control: SPI4 + 0,
        config: SPI4 + 4,
        status: SPI4 + 8,
        pin: SPI4 + 0xC,
        tx_data: SPI4 + 0x10,
        rx_data: SPI4 + 0x20,
        clk_div: SPI4 + 0x30,
        rx_count: SPI4 + 0x34,
        reg20: SPI4 + 0x38,
        reg24: SPI4 + 0x3C,
        reg28: SPI4 + 0x40,
        reg2c: SPI4 + 0x44,
        reg30: SPI4 + 0x48,
        tx_count: SPI4 + 0x4C,
        gate: SPI4_CLOCKGATE,
        irq: SPI4_IRQ,
    },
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
            registers: SPIRegister {
                control: 0,
                config: 0,
                status: 0,
                pin: 0,
                tx_data: 0,
                rx_data: 0,
                clk_div: 0,
                rx_count: 0,
                reg20: 0,
                reg24: 0,
                reg28: 0,
                reg2c: 0,
                reg30: 0,
                tx_count: 0,
                gate: 0,
                irq: 0,
            },
            clock_source: SPIClockSource::Pclk,
            config: 0,
            word_size: 0,
            tx_buffer: core::ptr::null(),
            tx_length: 0,
            tx_done: 0,
            rx_buffer: core::ptr::null_mut(),
            rx_length: 0,
            rx_done: 0,
        }
    }
}

pub static mut SPIData: [SPIStruct; SPICount] = [SPIStruct {
    registers: SPIRegister {
        control: 0,
        config: 0,
        status: 0,
        pin: 0,
        tx_data: 0,
        rx_data: 0,
        clk_div: 0,
        rx_count: 0,
        reg20: 0,
        reg24: 0,
        reg28: 0,
        reg2c: 0,
        reg30: 0,
        tx_count: 0,
        gate: 0,
        irq: 0,
    },
    clock_source: SPIClockSource::Pclk,
    config: 0,
    word_size: 0,
    tx_buffer: core::ptr::null(),
    tx_length: 0,
    tx_done: 0,
    rx_buffer: core::ptr::null_mut(),
    rx_length: 0,
    rx_done: 0,
}; SPICount];

/// Blocking wait matching the C `while (...) task_yield();` loops. The host
/// simulator has no SPI IRQ source, so cap the wait rather than spinning
/// forever there.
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

pub fn spi_set_baud(
    _bus: i32,
    _baud: i32,
    _wordSize: SPIWordSize,
    _isMaster: i32,
    cpol: i32,
    cpha: i32,
) {
    if _bus < 0 || _bus as usize >= SPICount {
        return;
    }

    let word_size: u32 = match _wordSize {
        SPIWordSize::SpiWordSize8 => 0,
        SPIWordSize::SpiWordSize16 => 1,
        SPIWordSize::SpiWordSize32 => 2,
    };

    unsafe {
        let spi = &mut SPIData[_bus as usize];
        spi.word_size = word_size as i32;
        write_reg(0, spi.registers.control, 0);

        spi.config = if _isMaster != 0 { 0x18 } else { 0 }; // ENSCK | MASTER
        let freq = clock_get_frequency(match spi.clock_source {
            SPIClockSource::Nclk => FrequencyBase::Fixed,
            SPIClockSource::Pclk => FrequencyBase::Peripheral,
        });
        let mut div: u32 = 1;

        if _baud > 0 {
            div = freq / _baud as u32;
        }

        spi.config |= ((cpha as u32) << 1)
            | ((cpol as u32) << 2)
            | (word_size << SPISETUP_WORDSIZE_SHIFT)
            | 0x20; // or 0x40, (but this never arises in iBoot). // 0x20 <-- INT / 0x40 <-- DMA

        if spi.clock_source == SPIClockSource::Nclk {
            spi.config |= SPISETUP_CLOCKSOURCE;
        }

        write_reg(0, spi.registers.clk_div, div);
        write_reg(0, spi.registers.config, spi.config);
        write_reg(0, spi.registers.pin, 2);
        write_reg(0, spi.registers.control, 1);
    }
}

fn spi_txdata(_spi: &SPIStruct, buff: *const u8, from: i32, to: i32) {
    if buff.is_null() {
        return;
    }
    let i = from >> _spi.word_size;
    let j = to >> _spi.word_size;
    unsafe {
        match _spi.word_size {
            0 => {
                // 8-bit
                let buf = buff as *const u8;
                for idx in i..j {
                    write_reg(
                        0,
                        _spi.registers.tx_data,
                        *buf.offset(idx as isize) as u32,
                    );
                }
            }
            1 => {
                // 16-bit
                let buf = buff as *const u16;
                for idx in i..j {
                    write_reg(
                        0,
                        _spi.registers.tx_data,
                        *buf.offset(idx as isize) as u32,
                    );
                }
            }
            2 => {
                // 32-bit
                let buf = buff as *const u32;
                for idx in i..j {
                    write_reg(0, _spi.registers.tx_data, *buf.offset(idx as isize));
                }
            }
            _ => {}
        }
    }
}

fn spi_rxdata(_spi: &SPIStruct, buff: *mut u8, from: i32, to: i32) {
    if buff.is_null() {
        return;
    }
    let i = from >> _spi.word_size;
    let j = to >> _spi.word_size;
    unsafe {
        match _spi.word_size {
            0 => {
                // 8-bit
                let buf = buff as *mut u8;
                for idx in i..j {
                    *buf.offset(idx as isize) = read_reg(0, _spi.registers.rx_data) as u8;
                }
            }
            1 => {
                // 16-bit
                let buf = buff as *mut u16;
                for idx in i..j {
                    *buf.offset(idx as isize) = read_reg(0, _spi.registers.rx_data) as u16;
                }
            }
            2 => {
                // 32-bit
                let buf = buff as *mut u32;
                for idx in i..j {
                    *buf.offset(idx as isize) = read_reg(0, _spi.registers.rx_data);
                }
            }
            _ => {}
        }
    }
}

pub fn spi_rx(
    port: i32,
    buffer: *mut u8,
    len: i32,
    block: i32,
    noTransmitJunk: i32,
) -> i32 {
    if port >= SPICount as i32 || port < 0 {
        return -1;
    }

    unsafe {
        let spi = &mut SPIData[port as usize];

        let c = read_reg(0, spi.registers.control);
        write_reg(0, spi.registers.control, c | (1 << 2));
        let c = read_reg(0, spi.registers.control);
        write_reg(0, spi.registers.control, c | (1 << 3));

        // Set len to number of words.
        let len = (len + ((1i32 << spi.word_size) - 1)) >> spi.word_size;

        spi.tx_buffer = core::ptr::null();
        spi.rx_buffer = buffer;
        spi.rx_done = 0;
        spi.rx_length = len as u32;

        if noTransmitJunk == 0 {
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
                let s = &*core::ptr::addr_of!(SPIData[port as usize]);
                s.rx_buffer.is_null() && s.tx_buffer.is_null()
            });
            return len;
        }
    }
    0
}

pub fn spi_tx(
    port: i32,
    buffer: *const u8,
    len: i32,
    block: i32,
    unknown: i32,
) -> i32 {
    if port >= SPICount as i32 || port < 0 {
        return -1;
    }

    unsafe {
        let spi = &mut SPIData[port as usize];

        let c = read_reg(0, spi.registers.control);
        write_reg(0, spi.registers.control, c | (1 << 2));
        let c = read_reg(0, spi.registers.control);
        write_reg(0, spi.registers.control, c | (1 << 3));

        // Set len to number of words.
        let len = (len + ((1i32 << spi.word_size) - 1)) >> spi.word_size;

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
                let s = &*core::ptr::addr_of!(SPIData[port as usize]);
                s.tx_buffer.is_null()
                    && tx_buffer_left(read_reg(0, s.registers.status)) == 0
            });
            return len;
        }
    }
    0
}

fn spi_tx_irq(spi: &mut SPIStruct, status: u32) {
    if !spi.tx_buffer.is_null() {
        let mut avail = MAX_TX_BUFFER.wrapping_sub(tx_buffer_left(status));
        let left = spi.tx_length.wrapping_sub(spi.tx_done);
        if avail > left {
            avail = left;
        }

        if avail > 0 {
            spi_txdata(
                spi,
                spi.tx_buffer,
                spi.tx_done as i32,
                (spi.tx_done + avail) as i32,
            );
            spi.tx_done = spi.tx_done.wrapping_add(avail);
        }

        if spi.tx_done >= spi.tx_length {
            spi.tx_buffer = core::ptr::null();
            spi.tx_length = 0;
            spi.tx_done = 0;

            spi.config &= !0x20_0000;
            unsafe {
                write_reg(0, spi.registers.config, spi.config);
            }
        }
    }
}

fn spi_rx_irq(spi: &mut SPIStruct, status: u32) {
    if !spi.rx_buffer.is_null() {
        let mut avail = rx_buffer_left(status);
        let left = spi.rx_length.wrapping_sub(spi.rx_done);
        if avail > left {
            avail = left;
        }

        if avail > 0 {
            spi_rxdata(
                spi,
                spi.rx_buffer,
                spi.rx_done as i32,
                (spi.rx_done + avail) as i32,
            );
            spi.rx_done = spi.rx_done.wrapping_add(avail);
        }

        if spi.rx_done >= spi.rx_length {
            spi.rx_buffer = core::ptr::null_mut();
            spi.rx_length = 0;
            spi.rx_done = 0;

            spi.config &= !0x81;
            unsafe {
                write_reg(0, spi.registers.config, spi.config);
            }
        }
    }
}

fn spi_complete_irq(spi: &mut SPIStruct) {
    if spi.tx_buffer.is_null() && spi.rx_buffer.is_null() {
        spi.config &= !0x20_0181;
        unsafe {
            write_reg(0, spi.registers.config, spi.config);
        }
    }
}

fn spi_irq_handler(i: u32) {
    let idx = i as usize;
    if idx >= SPICount {
        return;
    }
    unsafe {
        let spi = &mut SPIData[idx];
        let status = read_reg(0, spi.registers.status);

        if (status & 1) != 0 && (status & 0x40_0002) == 0 {
            // goto do_rx
            spi_rx_irq(spi, status);
            spi_complete_irq(spi);
        } else if (status & 0x40_0002) == 0 {
            // goto complete
            spi_complete_irq(spi);
        } else {
            // Enter the C while (TRUE) loop; all paths break after one pass,
            // so execute the tx -> do_rx -> complete sequence once.
            spi_tx_irq(spi, status);
            spi_rx_irq(spi, status);
            spi_complete_irq(spi);
        }

        write_reg(0, spi.registers.status, status);
    }
}

pub fn spi_setup() -> i32 {
    for i in 0..SPICount {
        // Only enable SPIs 1-3 (0x7 enables ports 0, 1 and 2).
        if ((0x7u32 >> i) & 1) == 0 {
            continue;
        }

        unsafe {
            SPIData[i] = SPIStruct::default();
            SPIData[i].registers = SPIRegs[i];
            SPIData[i].clock_source = SPIClockSource::Nclk;

            let regs = SPIRegs[i];

            clock_gate_switch(regs.gate, ON);
            write_reg(0, SPIData[i].registers.control, 0);

            interrupt_install(regs.irq as i32, spi_irq_handler, i as u32);
            interrupt_enable(regs.irq as i32);
        }
    }

    0
}

pub fn register_commands() {}
