//! Port of `plat-s5l8900/gpio.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::interrupt::{interrupt_enable, interrupt_install};
use super::platform::*;
use crate::platforms::mmio::{get_bits, read_reg, write_reg};
use crate::platforms::types::{GPIOPDSetting, InterruptServiceRoutine, OnOff, ON};
use crate::arch_arm::arm;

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
        GpioInterruptGroup {
            flags: [0; 32],
            token: [0; 32],
            handler: [None; 32],
        }
    }
}

pub static mut INTERRUPT_GROUPS: [GpioInterruptGroup; GPIO_NUMINTGROUPS] =
    [GpioInterruptGroup { flags: [0; 32], token: [0; 32], handler: [None; 32] }; GPIO_NUMINTGROUPS];

const GPIO_BANK_SIZE: u32 = 0x20;

fn gpio_reg(index: u32, off: u32) -> u32 {
    GPIO + index * GPIO_BANK_SIZE + off
}

pub fn gpio_setup() -> i32 {
    unsafe {
        write_reg(GPIOIC, 0x70, 0x32);
        write_reg(GPIOIC, 0x6C, 3);
        let mut guard = 0u32;
        while (read_reg(GPIOIC, 0x7C) & 1) == 0 {
            if cfg!(not(target_arch = "arm")) {
                guard += 1;
                if guard > 1024 { break; }
            }
            core::hint::spin_loop();
        }
        write_reg(GPIOIC, 0x6C, 2);
        for i in 0..GPIO_NUMINTGROUPS {
            let off = i as u32 * 4;
            write_reg(GPIOIC, GPIO_INTSTAT + off, GPIO_INTSTAT_RESET);
            write_reg(GPIOIC, GPIO_INTEN + off, GPIO_INTEN_RESET);
        }
        let groups = core::ptr::addr_of_mut!(INTERRUPT_GROUPS) as *mut [GpioInterruptGroup; GPIO_NUMINTGROUPS];
        for i in 0..GPIO_NUMINTGROUPS {
            core::ptr::write((*groups).as_mut_ptr().add(i), GpioInterruptGroup::default());
        }
    }
    interrupt_install(0x21, gpio_handle_interrupt, 0);
    interrupt_install(0x20, gpio_handle_interrupt, 1);
    interrupt_install(0x1f, gpio_handle_interrupt, 2);
    interrupt_install(0x03, gpio_handle_interrupt, 3);
    interrupt_install(0x02, gpio_handle_interrupt, 4);
    interrupt_install(0x01, gpio_handle_interrupt, 5);
    interrupt_install(0x00, gpio_handle_interrupt, 6);
    interrupt_enable(0x21);
    interrupt_enable(0x20);
    interrupt_enable(0x1f);
    interrupt_enable(0x03);
    interrupt_enable(0x02);
    interrupt_enable(0x01);
    interrupt_enable(0x00);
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
    if group >= GPIO_NUMINTGROUPS {
        return;
    }
    let mask = !(1u32 << index);
    arm::enter_critical_section();
    unsafe {
        INTERRUPT_GROUPS[group].flags[index] = (if type_ != 0 { GPIO_INTTYPE_LEVEL } else { 0 })
            | (if level != 0 { GPIO_INTLEVEL_HIGH } else { 0 })
            | (if level != 0 { GPIO_AUTOFLIP_YES } else { 0 });
        INTERRUPT_GROUPS[group].handler[index] = Some(handler);
        INTERRUPT_GROUPS[group].token[index] = token;
        let ty = read_reg(GPIOIC, GPIO_INTTYPE + 4 * group as u32);
        write_reg(
            GPIOIC,
            GPIO_INTTYPE + 4 * group as u32,
            (ty & mask) | ((if type_ != 0 { 1 } else { 0 }) << index),
        );
        let lv = read_reg(GPIOIC, GPIO_INTLEVEL + 4 * group as u32);
        write_reg(
            GPIOIC,
            GPIO_INTLEVEL + 4 * group as u32,
            (lv & mask) | ((if level != 0 { 1 } else { 0 }) << index),
        );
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
    let mask = !(1u32 << index);
    arm::enter_critical_section();
    unsafe {
        let v = read_reg(GPIOIC, GPIO_INTEN + 4 * group);
        write_reg(GPIOIC, GPIO_INTEN + 4 * group, v & mask);
    }
    arm::leave_critical_section();
}

fn gpio_handle_interrupt(token: u32) {
    let group = token as usize;
    if group >= GPIO_NUMINTGROUPS {
        return;
    }
    let stat_reg = GPIOIC + GPIO_INTSTAT + 4 * token;
    loop {
        let mut stat = unsafe { read_reg(0, stat_reg) };
        if stat == 0 {
            break;
        }
        for i in 0..32usize {
            if stat & 1 != 0 {
                unsafe {
                    let flags = INTERRUPT_GROUPS[group].flags[i];
                    if flags & GPIO_INTTYPE_MASK == GPIO_INTTYPE_EDGE {
                        write_reg(GPIOIC, GPIO_INTSTAT + 4 * token, 1 << i);
                    }
                    if flags & GPIO_AUTOFLIP_MASK == GPIO_AUTOFLIP_YES {
                        let v = read_reg(GPIOIC, GPIO_INTLEVEL + 4 * token);
                        write_reg(GPIOIC, GPIO_INTLEVEL + 4 * token, v ^ (1 << i));
                        INTERRUPT_GROUPS[group].flags[i] = flags ^ GPIO_INTLEVEL_MASK;
                    }
                    if let Some(h) = INTERRUPT_GROUPS[group].handler[i] {
                        h(INTERRUPT_GROUPS[group].token[i]);
                    }
                    write_reg(GPIOIC, GPIO_INTSTAT + 4 * token, 1 << i);
                }
            }
            stat >>= 1;
        }
        if cfg!(not(target_arch = "arm")) {
            break;
        }
    }
}

pub fn gpio_pin_state(port: i32) -> i32 {
    let p = port as u32;
    let bank = get_bits(p, 8, 5);
    let bit = get_bits(p, 0, 3);
    unsafe {
        let dat = read_reg(0, gpio_reg(bank, 4));
        if dat & (1 << bit) != 0 { 1 } else { 0 }
    }
}

pub fn gpio_custom_io(port: i32, bits: i32) {
    let p = port as u32;
    let v = ((get_bits(p, 8, 5) & GPIO_FSEL_MAJMASK) << GPIO_FSEL_MAJSHIFT)
        | ((get_bits(p, 0, 3) & GPIO_FSEL_MINMASK) << GPIO_FSEL_MINSHIFT)
        | (((bits as u32) & GPIO_FSEL_UMASK) << GPIO_FSEL_USHIFT);
    unsafe { write_reg(GPIO, GPIO_FSEL, v) };
}

pub fn gpio_pin_use_as_input(port: i32) {
    gpio_custom_io(port, 0);
}

pub fn gpio_pin_output(port: i32, bit: i32) {
    gpio_custom_io(port, 0xE | bit);
}

pub fn gpio_pin_reset(port: i32) {
    gpio_pin_output(port, 0);
}

pub fn gpio_switch(pinport: i32, on_off: OnOff) {
    gpio_pin_output(pinport, if on_off == ON { 1 } else { 0 });
}

pub fn gpio_pulldown_configure(port: i32, setting: GPIOPDSetting) {
    let p = port as u32;
    let bank = get_bits(p, 8, 5);
    let bit = 1u32 << get_bits(p, 0, 3);
    unsafe {
        let pud1 = gpio_reg(bank, 8);
        let pud2 = gpio_reg(bank, 12);
        match setting {
            GPIOPDSetting::GpiopdDisabled => {
                write_reg(0, pud1, read_reg(0, pud1) & !bit);
                write_reg(0, pud2, read_reg(0, pud2) & !bit);
            }
            GPIOPDSetting::GpiopdUp => {
                write_reg(0, pud1, read_reg(0, pud1) | bit);
                write_reg(0, pud2, read_reg(0, pud2) & !bit);
            }
            GPIOPDSetting::GpiopdDown => {
                write_reg(0, pud1, read_reg(0, pud1) & !bit);
                write_reg(0, pud2, read_reg(0, pud2) | bit);
            }
        }
    }
}

pub fn register_commands() {
    fn cmd_gpio_pinstate(argv: &[String]) -> u32 {
        if argv.len() < 2 {
            crate::util::buffer_printf(&format!("Usage: {} <port>\r\n", argv[0]));
            return crate::error::EINVAL;
        }
        let port = crate::util::parse_number_u32(&argv[1]);
        crate::util::buffer_printf(&format!("Pin 0x{:x} state: 0x{:x}\r\n", port, gpio_pin_state(port as i32)));
        0
    }
    fn cmd_gpio_out(argv: &[String]) -> u32 {
        if argv.len() < 3 {
            crate::util::buffer_printf(&format!("Usage: {} <port> [0|1]\r\n", argv[0]));
            return crate::error::EINVAL;
        }
        let port = crate::util::parse_number_u32(&argv[1]);
        let value = crate::util::parse_number_u32(&argv[2]);
        crate::util::buffer_printf(&format!("Pin 0x{:x} value: {}\r\n", port, value));
        gpio_pin_output(port as i32, value as i32);
        0
    }
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "gpio_pinstate",
        description: "get the state of a GPIO pin",
        routine: cmd_gpio_pinstate,
    });
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "gpio_out",
        description: "set the state of a GPIO pin",
        routine: cmd_gpio_out,
    });
}
