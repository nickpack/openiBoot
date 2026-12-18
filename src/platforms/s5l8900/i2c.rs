//! Port of `plat-s5l8900/i2c.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::{clock_gate_switch, clock_get_frequency};
use super::gpio::gpio_custom_io;
use super::platform::*;
use super::timer::udelay;
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::{FrequencyBase, I2CState, ON};
use crate::util;

pub type I2CError = u32;
pub const I2C_NO_ERROR: I2CError = 0;

fn default_i2c(base: u32, scl: u32, sda: u32) -> I2CInfo {
    I2CInfo {
        field_0: 0,
        frequency: 0,
        error_code: I2C_NO_ERROR,
        is_write: false,
        cursor: 0,
        state: I2CState::I2CDone,
        operation_result: 0,
        address: 0,
        iiccon_settings: 0,
        current_iicstat: 0,
        num_regs: 0,
        registers: core::ptr::null(),
        buffer_len: 0,
        buffer: core::ptr::null_mut(),
        iic_scl_gpio: scl,
        iic_sda_gpio: sda,
        register_iiccon: base + IICCON,
        register_iicstat: base + IICSTAT,
        register_iicadd: base + IICADD,
        register_iicds: base + IICDS,
        register_iiclc: base + IICLC,
        register_14: base + IICREG14,
        register_18: base + IICREG18,
        register_1c: base + IICREG1C,
        register_20: base + IICREG20,
    }
}

pub static mut I2C: [I2CInfo; 2] = [
    I2CInfo {
        field_0: 0, frequency: 0, error_code: 0, is_write: false, cursor: 0,
        state: I2CState::I2CDone, operation_result: 0, address: 0, iiccon_settings: 0,
        current_iicstat: 0, num_regs: 0, registers: core::ptr::null(), buffer_len: 0,
        buffer: core::ptr::null_mut(), iic_scl_gpio: 0, iic_sda_gpio: 0,
        register_iiccon: 0, register_iicstat: 0, register_iicadd: 0, register_iicds: 0,
        register_iiclc: 0, register_14: 0, register_18: 0, register_1c: 0, register_20: 0,
    },
    I2CInfo {
        field_0: 0, frequency: 0, error_code: 0, is_write: false, cursor: 0,
        state: I2CState::I2CDone, operation_result: 0, address: 0, iiccon_settings: 0,
        current_iicstat: 0, num_regs: 0, registers: core::ptr::null(), buffer_len: 0,
        buffer: core::ptr::null_mut(), iic_scl_gpio: 0, iic_sda_gpio: 0,
        register_iiccon: 0, register_iicstat: 0, register_iicadd: 0, register_iicds: 0,
        register_iiclc: 0, register_14: 0, register_18: 0, register_1c: 0, register_20: 0,
    },
];

pub fn i2c_setup() -> i32 {
    unsafe {
        I2C[0] = default_i2c(I2C0, I2C0_SCL_GPIO, I2C0_SDA_GPIO);
        I2C[1] = default_i2c(I2C1, I2C1_SCL_GPIO, I2C1_SDA_GPIO);
    }
    clock_gate_switch(I2C0_CLOCKGATE, ON);
    clock_gate_switch(I2C1_CLOCKGATE, ON);
    unsafe {
        init_i2c(&mut I2C[0], FrequencyBase::Peripheral);
        init_i2c(&mut I2C[1], FrequencyBase::Peripheral);
    }
    0
}

pub fn i2c_rx(bus: i32, iicaddr: i32, registers: *const u8, num_regs: i32, buffer: *mut u8, len: i32) -> I2CError {
    if bus < 0 || bus >= 2 {
        return u32::MAX;
    }
    unsafe {
        let i2c = &mut I2C[bus as usize];
        i2c.address = iicaddr as u32;
        i2c.is_write = false;
        i2c.registers = registers;
        i2c.num_regs = num_regs;
        i2c.buffer_len = len;
        i2c.buffer = buffer;
        i2c_readwrite(i2c)
    }
}

pub fn i2c_tx(bus: i32, iicaddr: i32, buffer: *mut u8, len: i32) -> I2CError {
    if bus < 0 || bus >= 2 {
        return u32::MAX;
    }
    unsafe {
        let i2c = &mut I2C[bus as usize];
        i2c.address = iicaddr as u32;
        i2c.is_write = true;
        i2c.registers = core::ptr::null();
        i2c.num_regs = 0;
        i2c.buffer_len = len;
        i2c.buffer = buffer;
        i2c_readwrite(i2c)
    }
}

fn init_i2c(i2c: &mut I2CInfo, freq_base: FrequencyBase) {
    let freq = clock_get_frequency(freq_base).max(1);
    i2c.frequency = (256_000_000_000u64 / freq as u64) as u32;
    let divisor_required = if i2c.frequency != 0 { 640000 / i2c.frequency } else { 0 };
    let mut prescaler;
    if divisor_required < 512 {
        i2c.iiccon_settings = IICCON_INIT | IICCON_TXCLKSRC_FPCLK16;
        prescaler = ((divisor_required + 0x1F) >> 5).saturating_sub(1);
    } else {
        i2c.iiccon_settings = IICCON_INIT | IICCON_TXCLKSRC_FPCLK512;
        prescaler = ((divisor_required + 0x1FF) >> 9).saturating_sub(1);
    }
    if prescaler == 0 {
        prescaler = 1;
    }
    i2c.iiccon_settings |= prescaler;
    gpio_custom_io(i2c.iic_sda_gpio as i32, 0xE);
    for i in 0..19 {
        gpio_custom_io(i2c.iic_scl_gpio as i32, if i % 2 == 1 { 0xE } else { 0x0 });
        udelay(5);
    }
    gpio_custom_io(i2c.iic_scl_gpio as i32, 0x2);
    gpio_custom_io(i2c.iic_sda_gpio as i32, 0x2);
}

fn i2c_readwrite(i2c: &mut I2CInfo) -> I2CError {
    unsafe {
        write_reg(0, i2c.register_iiccon, i2c.iiccon_settings);
        i2c.iiccon_settings |= IICCON_ACKGEN;
        i2c.state = I2CState::I2CStart;
        i2c.operation_result = 0;
        i2c.error_code = I2C_NO_ERROR;
        write_reg(0, i2c.register_20, IICCON_INIT);
        do_i2c(i2c);
        if i2c.error_code != I2C_NO_ERROR {
            return i2c.error_code;
        }
        let mut guard = 0;
        loop {
            guard += 1;
            let mut hardware_status;
            let mut status_guard = 0;
            loop {
                hardware_status = read_reg(0, i2c.register_20);
                write_reg(0, i2c.register_20, hardware_status);
                i2c.operation_result &= !(hardware_status as i32);
                if hardware_status == 0 {
                    break;
                }
                // Simulated MMIO does not auto-clear interrupt status bits.
                if cfg!(not(target_arch = "arm")) {
                    status_guard += 1;
                    if status_guard > 64 {
                        break;
                    }
                }
            }
            if i2c.state == I2CState::I2CDone {
                break;
            }
            do_i2c(i2c);
            if cfg!(not(target_arch = "arm")) && guard > 64 {
                break;
            }
        }
    }
    i2c.error_code
}

fn do_i2c(i2c: &mut I2CInfo) {
    let mut proceed = false;
    let mut guard = 0;
    loop {
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 256 {
            break;
        }
        if !(i2c.operation_result == 0 || proceed) {
            break;
        }
        proceed = false;
        match i2c.state {
            I2CState::I2CStart => {
                if i2c.num_regs != 0 {
                    unsafe {
                        write_reg(0, i2c.register_iiccon, i2c.iiccon_settings);
                        write_reg(0, i2c.register_iicds, i2c.address & !1);
                    }
                    i2c.operation_result = OPERATION_SEND as i32;
                    i2c.current_iicstat = (IICSTAT_MODE_MASTERTX << IICSTAT_MODE_SHIFT)
                        | (IICSTAT_STARTSTOPGEN_START << IICSTAT_STARTSTOPGEN_SHIFT)
                        | (1 << IICSTAT_DATAOUTPUT_ENABLE_SHIFT);
                    unsafe { write_reg(0, i2c.register_iicstat, i2c.current_iicstat) };
                    i2c.cursor = 0;
                    i2c.state = I2CState::I2CSendRegister;
                } else {
                    i2c.operation_result = 0;
                    i2c.state = I2CState::I2CSetup;
                    proceed = true;
                }
            }
            I2CState::I2CSendRegister => {
                let last = unsafe { read_reg(0, i2c.register_iicstat) } & IICSTAT_LASTRECEIVEDBIT;
                if last == 0 {
                    if i2c.cursor != i2c.num_regs {
                        i2c.operation_result = OPERATION_SEND as i32;
                        let byte = unsafe { *i2c.registers.offset(i2c.cursor as isize) };
                        i2c.cursor += 1;
                        unsafe {
                            write_reg(0, i2c.register_iicds, byte as u32);
                            write_reg(0, i2c.register_iiccon, i2c.iiccon_settings | IICCON_INTPENDING);
                        }
                    } else {
                        i2c.state = I2CState::I2CRegistersDone;
                        proceed = true;
                    }
                } else {
                    util::buffer_printf(&format!("i2c: ack not received before register/command {}\r\n", i2c.cursor));
                    i2c.error_code = u32::MAX;
                    i2c.state = I2CState::I2CFinish;
                    proceed = true;
                }
            }
            I2CState::I2CRegistersDone => {
                if i2c.is_write {
                    i2c.state = I2CState::I2CSetup;
                    proceed = true;
                } else {
                    i2c.operation_result = OPERATION_CONDITIONCHANGE as i32;
                    i2c.current_iicstat = (IICSTAT_MODE_MASTERRX << IICSTAT_MODE_SHIFT)
                        | (IICSTAT_STARTSTOPGEN_MASK << IICSTAT_STARTSTOPGEN_SHIFT);
                    unsafe {
                        write_reg(0, i2c.register_iicstat, i2c.current_iicstat);
                        write_reg(0, i2c.register_iiccon, i2c.iiccon_settings | IICCON_INTPENDING);
                    }
                    i2c.state = I2CState::I2CSetup;
                    proceed = true;
                }
            }
            I2CState::I2CSetup => {
                unsafe {
                    write_reg(0, i2c.register_iiccon, i2c.iiccon_settings | IICCON_ACKGEN);
                }
                i2c.operation_result = OPERATION_SEND as i32;
                if i2c.is_write {
                    unsafe { write_reg(0, i2c.register_iicds, i2c.address & !1) };
                    i2c.current_iicstat = (IICSTAT_MODE_MASTERTX << IICSTAT_MODE_SHIFT)
                        | (IICSTAT_STARTSTOPGEN_START << IICSTAT_STARTSTOPGEN_SHIFT)
                        | (1 << IICSTAT_DATAOUTPUT_ENABLE_SHIFT);
                } else {
                    unsafe { write_reg(0, i2c.register_iicds, i2c.address | 1) };
                    i2c.current_iicstat = (IICSTAT_MODE_MASTERRX << IICSTAT_MODE_SHIFT)
                        | (IICSTAT_STARTSTOPGEN_START << IICSTAT_STARTSTOPGEN_SHIFT)
                        | (1 << IICSTAT_DATAOUTPUT_ENABLE_SHIFT);
                }
                unsafe { write_reg(0, i2c.register_iicstat, i2c.current_iicstat) };
                i2c.cursor = 0;
                i2c.state = if i2c.is_write { I2CState::I2CTx } else { I2CState::I2CRxSetup };
            }
            I2CState::I2CTx => {
                let last = unsafe { read_reg(0, i2c.register_iicstat) } & IICSTAT_LASTRECEIVEDBIT;
                if last == 0 {
                    if i2c.cursor != i2c.buffer_len {
                        i2c.operation_result = OPERATION_SEND as i32;
                        let byte = unsafe { *i2c.buffer.offset(i2c.cursor as isize) };
                        i2c.cursor += 1;
                        unsafe {
                            write_reg(0, i2c.register_iicds, byte as u32);
                            write_reg(
                                0,
                                i2c.register_iiccon,
                                i2c.iiccon_settings | IICCON_INTPENDING | IICCON_ACKGEN,
                            );
                        }
                    } else {
                        i2c.state = I2CState::I2CFinish;
                        proceed = true;
                    }
                } else {
                    util::buffer_printf(&format!("i2c: ack not received before byte {}\r\n", i2c.cursor));
                    i2c.error_code = u32::MAX;
                    i2c.state = I2CState::I2CFinish;
                    proceed = true;
                }
            }
            I2CState::I2CRx => {
                let byte = unsafe { read_reg(0, i2c.register_iicds) } as u8;
                if !i2c.buffer.is_null() && i2c.cursor < i2c.buffer_len {
                    unsafe { *i2c.buffer.offset(i2c.cursor as isize) = byte };
                }
                i2c.cursor += 1;
                // fall through to I2CRxSetup
                let last = unsafe { read_reg(0, i2c.register_iicstat) } & IICSTAT_LASTRECEIVEDBIT;
                if i2c.cursor != 0 || last == 0 {
                    if i2c.cursor != i2c.buffer_len {
                        if i2c.buffer_len - i2c.cursor == 1 {
                            i2c.iiccon_settings &= !IICCON_ACKGEN;
                        }
                        i2c.operation_result = OPERATION_SEND as i32;
                        unsafe {
                            write_reg(0, i2c.register_iiccon, i2c.iiccon_settings | IICCON_INTPENDING);
                        }
                        i2c.state = I2CState::I2CRx;
                    } else {
                        i2c.state = I2CState::I2CFinish;
                    }
                } else {
                    util::buffer_printf("i2c: ack not received for rx\r\n");
                    i2c.error_code = u32::MAX;
                    i2c.state = I2CState::I2CFinish;
                    proceed = true;
                }
            }
            I2CState::I2CRxSetup => {
                let last = unsafe { read_reg(0, i2c.register_iicstat) } & IICSTAT_LASTRECEIVEDBIT;
                if i2c.cursor != 0 || last == 0 {
                    if i2c.cursor != i2c.buffer_len {
                        if i2c.buffer_len - i2c.cursor == 1 {
                            i2c.iiccon_settings &= !IICCON_ACKGEN;
                        }
                        i2c.operation_result = OPERATION_SEND as i32;
                        unsafe {
                            write_reg(0, i2c.register_iiccon, i2c.iiccon_settings | IICCON_INTPENDING);
                        }
                        i2c.state = I2CState::I2CRx;
                    } else {
                        i2c.state = I2CState::I2CFinish;
                    }
                } else {
                    util::buffer_printf("i2c: ack not received for rx\r\n");
                    i2c.error_code = u32::MAX;
                    i2c.state = I2CState::I2CFinish;
                    proceed = true;
                }
            }
            I2CState::I2CFinish => {
                i2c.operation_result = OPERATION_CONDITIONCHANGE as i32;
                i2c.current_iicstat &= !(IICSTAT_STARTSTOPGEN_MASK << IICSTAT_STARTSTOPGEN_SHIFT);
                if i2c.is_write {
                    i2c.current_iicstat &= !(IICSTAT_MODE_SLAVETX << IICSTAT_MODE_SHIFT);
                }
                unsafe {
                    write_reg(0, i2c.register_iicstat, i2c.current_iicstat);
                    write_reg(0, i2c.register_iiccon, i2c.iiccon_settings | IICCON_INTPENDING);
                }
                i2c.state = I2CState::I2CDone;
            }
            I2CState::I2CDone => break,
        }
    }
}

pub fn register_commands() {
    fn cmd_iic_read(argv: &[String]) -> u32 {
        if argv.len() < 4 {
            crate::util::buffer_printf(&format!("usage: {} <bus> <address> <register>\n", argv[0]));
            return crate::error::EINVAL;
        }
        let bus = crate::util::parse_number_u32(&argv[1]) as i32;
        let address = crate::util::parse_number_u32(&argv[2]) as i32;
        let regs = [crate::util::parse_number_u32(&argv[3]) as u8];
        let mut out = [0u8];
        let error = i2c_rx(bus, address, regs.as_ptr(), 1, out.as_mut_ptr(), 1);
        crate::util::buffer_printf(&format!("result: {}, error: {}\r\n", out[0] as i32, error as i32));
        0
    }
    fn cmd_iic_write(argv: &[String]) -> u32 {
        if argv.len() < 5 {
            crate::util::buffer_printf(&format!("usage: {} <bus> <address> <register> <value>\r\n", argv[0]));
            return crate::error::EINVAL;
        }
        let mut buffer = [
            crate::util::parse_number_u32(&argv[3]) as u8,
            crate::util::parse_number_u32(&argv[4]) as u8,
        ];
        let bus = crate::util::parse_number_u32(&argv[1]) as i32;
        let address = crate::util::parse_number_u32(&argv[2]) as i32;
        let error = i2c_tx(bus, address, buffer.as_mut_ptr(), 2);
        crate::util::buffer_printf(&format!("result: {}\r\n", error as i32));
        0
    }
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "iic_read",
        description: "read a IIC register",
        routine: cmd_iic_read,
    });
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "iic_write",
        description: "write a IIC register",
        routine: cmd_iic_write,
    });
}
