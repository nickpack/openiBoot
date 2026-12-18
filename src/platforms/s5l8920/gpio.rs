//! Port of `plat-s5l8920/gpio.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::chipid;
use super::platform::*;
use super::timer::udelay;
use crate::arch_arm::arm;
use crate::platforms::mmio::{get_bits, read_reg, write_reg};
use crate::platforms::types::{GPIOPDSetting, InterruptServiceRoutine, OnOff};

pub const GPIO_INTTYPE_MASK: u32 = 0x1;
pub const GPIO_INTTYPE_EDGE: u32 = 0x0;
pub const GPIO_INTTYPE_LEVEL: u32 = GPIO_INTTYPE_MASK;
pub const GPIO_INTLEVEL_MASK: u32 = 0x2;
pub const GPIO_INTLEVEL_LOW: u32 = 0x0;
pub const GPIO_INTLEVEL_HIGH: u32 = GPIO_INTLEVEL_MASK;
pub const GPIO_AUTOFLIP_MASK: u32 = 0x4;
pub const GPIO_AUTOFLIP_NO: u32 = 0x0;
pub const GPIO_AUTOFLIP_YES: u32 = GPIO_AUTOFLIP_MASK;

#[derive(Clone, Copy)]
pub struct GpioInterruptGroup {
    pub flags: [u32; 32],
    pub token: [u32; 32],
    pub handler: [Option<InterruptServiceRoutine>; 32],
}

impl Default for GpioInterruptGroup {
    fn default() -> Self {
        GpioInterruptGroup { flags: [0; 32], token: [0; 32], handler: [None; 32] }
    }
}

pub static mut INTERRUPT_GROUPS: [GpioInterruptGroup; GPIO_NUMINTGROUPS] =
    [GpioInterruptGroup { flags: [0; 32], token: [0; 32], handler: [None; 32] }; GPIO_NUMINTGROUPS];

pub static GPIO_RESET_TABLE: [u16; 366] = [
    0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D,
    0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D,
    0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D, 0x1E0D, 0x1E01, 0x3002,
    0x1002, 0x1202, 0x3002, 0x3002, 0x5002, 0x5002, 0x3002, 0x3002, 0x1E00, 0x1E00,
    0x1202, 0x1202, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E01,
    0x1E00, 0x9E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00,
    0x1E00, 0x1E00, 0x3002, 0x3002, 0x1E00, 0x1E00, 0x3002, 0x3002, 0x3002, 0x3002,
    0x3002, 0x3002, 0x1302, 0x3002, 0x3002, 0x3002, 0x1E00, 0x1302, 0x3002, 0x3002,
    0x1E00, 0x1E00, 0x1202, 0x1202, 0x1002, 0x1E00, 0x1E00, 0x1E00, 0x1202, 0x1E00,
    0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1202, 0x1202, 0x1202, 0x1202,
    0x1202, 0x1202, 0x1202, 0x1202, 0x1202, 0x1202, 0x1202, 0x1202, 0x1E00, 0x1302,
    0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1202, 0x1202, 0x1202,
    0x1202, 0x1E00, 0x1302, 0x1302, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00,
    0x1202, 0x1202, 0x1202, 0x1202, 0x1202, 0x1202, 0x1202, 0x1202, 0x3006, 0xB006,
    0xB006, 0xB006, 0xB006, 0xB006, 0x1002, 0x3002, 0x3002, 0x3003, 0x1302, 0x3002,
    0x3002, 0x3002, 0x1202, 0x3002, 0x3002, 0x3002, 0x1302, 0x9002, 0x9002, 0x1002,
    0x1202, 0x1202, 0x9002, 0x9002, 0x1202, 0x1202, 0x1202, 0x1202, 0x1003, 0x1202,
    0x1002, 0x1E00, 0x1202, 0x3002, 0x1302, 0x3002, 0x9002, 0x9002, 0x1202, 0x1E00,
    0x1003, 0x1E00, 0x1002, 0x1002, 0x1E00, 0x3002, 0x3002, 0x1002, 0x3002, 0x3002,
    0x3002, 0x3002, 0x1002, 0x3002, 0x3002, 0x3002, 0x3002, 0x1002, 0x3002, 0x1E00,
    0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00,
    0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00,
    0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1006, 0x1006, 0x1006, 0x1006, 0x1006, 0x1E04,
    0x1006, 0x1006, 0x1006, 0x1006, 0x1006, 0x1006, 0x1006, 0x1006, 0x1006, 0x1E04,
    0x1006, 0x1006, 0x1006, 0x1006, 0x1E04, 0x1E04, 0x1E04, 0x1E04, 0x1E04, 0x1E04,
    0x1E04, 0x1E04, 0x1E04, 0x1E04, 0x1E04, 0x1E04, 0x1E04, 0x1E04, 0x1E04, 0x1E04,
    0x1006, 0x1E04, 0x1006, 0x1E04, 0x1E04, 0x1E04, 0x1E04, 0x1E04, 0x1E04, 0x1E04,
    0x1E04, 0x1E04, 0x1E04, 0x1006, 0x1006, 0x1006, 0x1006, 0x1006, 0x1E04, 0x1006,
    0x1006, 0x1006, 0x1006, 0x1006, 0x1006, 0x1006, 0x1006, 0x1006, 0x1E04, 0x1006,
    0x1006, 0x1006, 0x1006, 0x1202, 0x1202, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00,
    0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00,
    0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00,
    0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00,
    0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00,
    0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1002, 0x1E00, 0x1E00, 0x1E00, 0x1E00,
    0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1E00, 0x1002,
    0x1002, 0x1002, 0x1002, 0x1002, 0x1E00, 0x1E00,
];

pub fn gpio_setup() -> i32 {
    unsafe {
        if read_reg(POWERID, 0) & 1 == 0 {
            for p in [0x107, 0x106, 0x105, 0x104, 0x103, 0x102, 0x101, 0x100] {
                gpio_pin_use_as_input(p);
            }
            udelay(50);
            let mut v = [0u8; 9];
            v[0] = get_bits(chipid::chipid_get_gpio_epoch(), 0, 2) as u8;
            v[1] = gpio_pin_state(0x104) as u8;
            v[2] = gpio_pin_state(0x105) as u8;
            v[3] = gpio_pin_state(0x106) as u8;
            v[4] = gpio_pin_state(0x107) as u8;
            v[5] = gpio_pin_state(0x100) as u8;
            v[6] = gpio_pin_state(0x101) as u8;
            v[7] = gpio_pin_state(0x102) as u8;
            v[8] = gpio_pin_state(0x103) as u8;
            for p in [0x107, 0x106, 0x105, 0x104, 0x103, 0x102, 0x101, 0x100] {
                gpio_pin_reset(p);
            }
            let new_status = ((((v[0] << 3) | (v[1] << 2) | (v[2] << 1) | v[3]) as u32) << 16)
                | ((((v[4] << 3) | (v[5] << 2) | (v[6] << 1) | v[7]) as u32) << 8)
                | 1;
            write_reg(POWERID, 0, (read_reg(POWERID, 0) & 0xFF00_0000) | (new_status & 0x00FF_FFFF));
        }
    }
    0
}

pub fn gpio_register_interrupt(
    interrupt: u32,
    type_: i32,
    level: i32,
    _autoflip: i32,
    handler: InterruptServiceRoutine,
    token: u32,
) {
    let group = (interrupt >> 5) as usize;
    let index = (interrupt & 0x1f) as usize;
    if group >= GPIO_NUMINTGROUPS { return; }
    let mask = !(1u32 << index);
    arm::enter_critical_section();
    unsafe {
        INTERRUPT_GROUPS[group].flags[index] = (if type_ != 0 { GPIO_INTTYPE_LEVEL } else { 0 })
            | (if level != 0 { GPIO_INTLEVEL_HIGH } else { 0 })
            | (if level != 0 { GPIO_AUTOFLIP_YES } else { 0 });
        INTERRUPT_GROUPS[group].handler[index] = Some(handler);
        INTERRUPT_GROUPS[group].token[index] = token;
        let reg = GPIO_INTTYPE + 4 * group as u32;
        let v = read_reg(GPIOIC, reg);
        write_reg(GPIOIC, reg, (v & mask) | ((if type_ != 0 { 1 } else { 0 }) << index));
        let reg = GPIO_INTLEVEL + 4 * group as u32;
        let v = read_reg(GPIOIC, reg);
        write_reg(GPIOIC, reg, (v & mask) | ((if level != 0 { 1 } else { 0 }) << index));
    }
    arm::leave_critical_section();
}

pub fn gpio_interrupt_enable(interrupt: u32) {
    let group = interrupt >> 5;
    let index = interrupt & 0x1f;
    arm::enter_critical_section();
    unsafe {
        write_reg(GPIOIC, GPIO_INTSTAT + 4 * group, 1 << index);
        let v = read_reg(GPIOIC, GPIO_INTEN + 4 * group);
        write_reg(GPIOIC, GPIO_INTEN + 4 * group, v | (1 << index));
    }
    arm::leave_critical_section();
}

pub fn gpio_interrupt_disable(interrupt: u32) {
    let group = interrupt >> 5;
    let index = interrupt & 0x1f;
    arm::enter_critical_section();
    unsafe {
        let v = read_reg(GPIOIC, GPIO_INTEN + 4 * group);
        write_reg(GPIOIC, GPIO_INTEN + 4 * group, v & !(1 << index));
    }
    arm::leave_critical_section();
}

pub fn gpio_pin_state(port: i32) -> i32 {
    let p = port as u32;
    let pin = p & 0x7;
    let port = p >> 8;
    if port == 0x2e { return 0; }
    unsafe { (read_reg(GPIO, (8 * port + pin) * 4) & 1) as i32 }
}

pub fn gpio_custom_io(pinport: i32, mode: i32) {
    let p = pinport as u32;
    let pin = p & 0x7;
    let port = (p >> 8) & 0xFF;
    if port == 0x2e { return; }
    let pin_register = GPIO + ((8 * port + pin) * 4);
    let (value, bitmask): (u16, u16) = match mode {
        0 => (0x210, 0x27E),
        1 => (0x212, 0x27E),
        2 => (0x212, 0x27F),
        3 => (0x213, 0x27F),
        4 => (GPIO_RESET_TABLE[(8 * port + pin) as usize], 0x3FF),
        5 => (0x230, 0x27E),
        6 => (0x250, 0x27E),
        7 => (0x270, 0x27E),
        _ => return,
    };
    unsafe {
        let old = read_reg(0, pin_register);
        write_reg(0, pin_register, (old & !(bitmask as u32)) | (value as u32 & bitmask as u32));
    }
}

pub fn gpio_pin_use_as_input(port: i32) { gpio_custom_io(port, 0); }
pub fn gpio_pin_reset(port: i32) { gpio_custom_io(port, 4); }
pub fn gpio_pin_output(port: i32, bit: i32) { gpio_custom_io(port, (bit & 1) + 2); }

pub fn gpio_pulldown_configure(port: i32, setting: GPIOPDSetting) {
    let p = port as u32;
    let bank = get_bits(p, 8, 5);
    let bit = 1u32 << get_bits(p, 0, 3);
    let reg = GPIO + bank * 0x20;
    unsafe {
        let pud1 = read_reg(0, reg + 8);
        let pud2 = read_reg(0, reg + 12);
        match setting {
            GPIOPDSetting::GpiopdDisabled => {
                write_reg(0, reg + 8, pud1 & !bit);
                write_reg(0, reg + 12, pud2 & !bit);
            }
            GPIOPDSetting::GpiopdUp => {
                write_reg(0, reg + 8, pud1 | bit);
                write_reg(0, reg + 12, pud2 & !bit);
            }
            GPIOPDSetting::GpiopdDown => {
                write_reg(0, reg + 8, pud1 & !bit);
                write_reg(0, reg + 12, pud2 | bit);
            }
        }
    }
}

pub fn gpio_switch(pinport: i32, on_off: OnOff) {
    let p = pinport as u32;
    let pin_register = GPIO + ((((p >> 5) & 0x7F8) + (p & 0x7)) << 2);
    let mut val = on_off;
    if (val as i32) < 0 { val = 0x100; } else if val != 0 { val = 0x80; }
    val &= 0x180;
    unsafe {
        let old = read_reg(0, pin_register);
        write_reg(0, pin_register, (old & 0x180) | val);
    }
}

pub fn register_commands() {}
