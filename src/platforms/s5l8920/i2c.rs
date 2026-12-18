//! Port of `plat-s5l8920/i2c.c` (new three-bus I2C controller).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::clock_gate_switch;
use super::gpio::gpio_custom_io;
use super::interrupt::{interrupt_enable, interrupt_install};
use super::platform::*;
use super::timer::udelay;
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::{I2CNoError, I2CState, ON};

pub type I2CError = u32;
pub const I2C_NO_ERROR: I2CError = I2CNoError;

fn default_i2c(base: u32, scl: u32, sda: u32, irq: u8, gate: u8) -> I2CInfo {
    I2CInfo {
        unkn0: 0, unkn1: 0, is_write: 0, address: 0, operation_result: 0,
        state: I2CState::I2CDone, registers: core::ptr::null(), buffer_len: 0,
        buffer: core::ptr::null_mut(), iic_scl_gpio: scl, iic_sda_gpio: sda,
        interrupt: irq,
        register_0: base + IICREG0, register_8: base + IICREG8,
        register_c: base + IICREGC, register_10: base + IICREG10,
        register_14: base + IICREG14, register_18: base + IICREG18,
        register_20: base + IICREG20, register_24: base + IICREG24,
        clockgate: gate,
    }
}

pub static mut I2C: [I2CInfo; I2C_BUS_COUNT] = [
    I2CInfo {
        unkn0: 0, unkn1: 0, is_write: 0, address: 0, operation_result: 0,
        state: I2CState::I2CDone, registers: core::ptr::null(), buffer_len: 0,
        buffer: core::ptr::null_mut(), iic_scl_gpio: 0, iic_sda_gpio: 0,
        interrupt: 0, register_0: 0, register_8: 0, register_c: 0,
        register_10: 0, register_14: 0, register_18: 0, register_20: 0,
        register_24: 0, clockgate: 0,
    },
    I2CInfo {
        unkn0: 0, unkn1: 0, is_write: 0, address: 0, operation_result: 0,
        state: I2CState::I2CDone, registers: core::ptr::null(), buffer_len: 0,
        buffer: core::ptr::null_mut(), iic_scl_gpio: 0, iic_sda_gpio: 0,
        interrupt: 0, register_0: 0, register_8: 0, register_c: 0,
        register_10: 0, register_14: 0, register_18: 0, register_20: 0,
        register_24: 0, clockgate: 0,
    },
    I2CInfo {
        unkn0: 0, unkn1: 0, is_write: 0, address: 0, operation_result: 0,
        state: I2CState::I2CDone, registers: core::ptr::null(), buffer_len: 0,
        buffer: core::ptr::null_mut(), iic_scl_gpio: 0, iic_sda_gpio: 0,
        interrupt: 0, register_0: 0, register_8: 0, register_c: 0,
        register_10: 0, register_14: 0, register_18: 0, register_20: 0,
        register_24: 0, clockgate: 0,
    },
];

fn i2c_irq_handler(token: u32) {
    let idx = token as usize;
    if idx >= I2C_BUS_COUNT { return; }
    udelay(1);
    unsafe {
        let i2c = &mut I2C[idx];
        let result = read_reg(0, i2c.register_c);
        if i2c.is_write == 0 {
            let mut count = 0usize;
            if result & 0x20 == 0 {
                while (count as i32) < i2c.buffer_len && !i2c.buffer.is_null() {
                    let byte = read_reg(0, i2c.register_20) as u8;
                    *i2c.buffer.add(count) = byte;
                    count += 1;
                }
            }
        }
        write_reg(0, i2c.register_c, result);
        i2c.operation_result = result as i32;
    }
}

fn init_i2c(index: usize) {
    unsafe {
        let i2c = &mut I2C[index];
        clock_gate_switch(i2c.clockgate as u32, ON);
        gpio_custom_io(i2c.iic_sda_gpio as i32, 2);
        for i in 0..19 {
            gpio_custom_io(i2c.iic_scl_gpio as i32, if i % 2 != 0 { 2 } else { 0 });
            udelay(5);
        }
        gpio_custom_io(i2c.iic_scl_gpio as i32, 5);
        gpio_custom_io(i2c.iic_sda_gpio as i32, 5);
        write_reg(0, i2c.register_8, 0x30);
        write_reg(0, i2c.register_c, 0x37);
        i2c.operation_result = 0;
        interrupt_install(i2c.interrupt as i32, i2c_irq_handler, index as u32);
        interrupt_enable(i2c.interrupt as i32);
    }
}

pub fn i2c_setup() -> i32 {
    unsafe {
        I2C[0] = default_i2c(I2C0, 0x400, 0x401, 0x13, 0x39);
        I2C[1] = default_i2c(I2C1, 0x402, 0x403, 0x12, 0x3A);
        I2C[2] = default_i2c(I2C2, 0x404, 0x405, 0x11, 0x3B);
    }
    init_i2c(0);
    init_i2c(1);
    0
}

pub fn i2c_tx(bus: i32, iicaddr: i32, buffer: *mut u8, len: i32) -> I2CError {
    if bus < 0 || bus as usize >= I2C_BUS_COUNT { return u32::MAX; }
    unsafe {
        let i2c = &mut I2C[bus as usize];
        i2c.address = iicaddr as u32;
        i2c.is_write = 1;
        i2c.registers = buffer as *const u8;
        i2c.buffer = if buffer.is_null() { buffer } else { buffer.add(1) };
        i2c.buffer_len = len - 1;
        i2c_readwrite(i2c)
    }
}

pub fn i2c_rx(bus: i32, iicaddr: i32, registers: *const u8, num_regs: i32, buffer: *mut u8, len: i32) -> I2CError {
    if bus < 0 || bus as usize >= I2C_BUS_COUNT || num_regs != 1 { return 1; }
    unsafe {
        let i2c = &mut I2C[bus as usize];
        i2c.address = iicaddr as u32;
        i2c.is_write = 0;
        i2c.registers = registers;
        i2c.buffer_len = len;
        i2c.buffer = buffer;
        i2c_readwrite(i2c)
    }
}

fn i2c_readwrite(i2c: &mut I2CInfo) -> I2CError {
    if i2c.buffer_len > 0x80 { return 1; }
    let mut guard = 0;
    while i2c.state != I2CState::I2CDone {
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 32 { break; }
        core::hint::spin_loop();
    }
    i2c.state = I2CState::I2CStart;
    unsafe {
        write_reg(0, i2c.register_0, i2c.address >> 1);
        write_reg(0, i2c.register_14, 0);
        let reg_byte = if i2c.registers.is_null() { 0 } else { *i2c.registers };
        write_reg(0, i2c.register_10, reg_byte as u32);
        write_reg(0, i2c.register_18, i2c.buffer_len as u32);
        if i2c.is_write != 0 && !i2c.buffer.is_null() {
            for i in 0..i2c.buffer_len.max(0) as usize {
                write_reg(0, i2c.register_20, *i2c.buffer.add(i) as u32);
            }
        }
        write_reg(0, i2c.register_24, (if i2c.is_write != 0 { 1 } else { 0 }) | 4);
        guard = 0;
        while i2c.operation_result == 0 {
            guard += 1;
            if cfg!(not(target_arch = "arm")) && guard > 16 { break; }
            core::hint::spin_loop();
        }
        let result = i2c.operation_result;
        i2c.operation_result = 0;
        i2c.state = I2CState::I2CDone;
        if result & 0x20 != 0 { return 1; }
    }
    I2C_NO_ERROR
}

pub fn register_commands() {}
