//! Port of `plat-a4/gpio.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::chipid::chipid_get_gpio_epoch;
use super::interrupt::{interrupt_enable, interrupt_install};
use super::platform::*;
use super::timer::udelay;
use crate::arch_arm::arm;
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::{GPIOPDSetting, InterruptServiceRoutine};
use crate::util;

pub const NUM_GPIO: usize = 276;

#[derive(Clone, Copy)]
pub struct GPIOInterrupt {
    pub token: u32,
    pub func: Option<InterruptServiceRoutine>,
}

pub static mut GPIO_INTERRUPTS: [GPIOInterrupt; NUM_GPIO] =
    [GPIOInterrupt { token: 0, func: None }; NUM_GPIO];

/// A4 GPIO reset configuration table (non-iPad devices).
pub const GPIO_RESET_TABLE_NON_IPAD: [u16; 176] = [
    0x210, 0x210, 0x390, 0x390, 0x210, 0x290, 0x213, 0x212,
    0x213, 0x212, 0x213, 0x290, 0x290, 0x390, 0x212, 0x1E,
    0x212, 0x212, 0x390, 0x212, 0x212, 0x290, 0x212, 0x390,
    0x210, 0x1E, 0x290, 0x212, 0x1E, 0x1E, 0x213, 0x212,
    0x390, 0x290, 0x212, 0x1E, 0x390, 0x390, 0x390, 0x1E,
    0x1E, 0x1E, 0x630, 0x630, 0x630, 0x213, 0x630, 0x630,
    0x630, 0x212, 0x630, 0x630, 0x630, 0x212, 0x630, 0x630,
    0x630, 0x630, 0x630, 0x630, 0x1E, 0x1E, 0x630, 0x630,
    0x613, 0x630, 0x630, 0x630, 0x630, 0x630, 0x230, 0x230,
    0x230, 0x1E, 0x1E, 0x230, 0x230, 0x250, 0x250, 0x230,
    0x230, 0xA30, 0xA30, 0xA30, 0xA30, 0xAB0, 0xAB0, 0xBB0,
    0xBB0, 0xAB0, 0xAB0, 0xAB0, 0xAB0, 0xAB0, 0xAB0, 0xAB0,
    0xAB0, 0x81E, 0x81E, 0x81E, 0x81E, 0xA30, 0xA30, 0xA30,
    0xA30, 0xAB0, 0xAB0, 0xBB0, 0xBB0, 0xAB0, 0xAB0, 0xAB0,
    0xAB0, 0xAB0, 0xAB0, 0xAB0, 0xAB0, 0x1E, 0xA30, 0x230,
    0x212, 0x230, 0x213, 0x212, 0x630, 0x630, 0x630, 0x630,
    0x630, 0x630, 0x630, 0x630, 0x630, 0x630, 0x630, 0x630,
    0x630, 0x630, 0x630, 0x1E, 0x212, 0x1E, 0x230, 0x630,
    0x630, 0xE30, 0xFB0, 0xFB0, 0xFB0, 0xFB0, 0xFB0, 0x81E,
    0x81E, 0x81E, 0x81E, 0x1E, 0x1E, 0x1E, 0x210, 0x210,
    0x210, 0x212, 0x210, 0x212, 0x1E, 0x210, 0x210, 0x212,
    0x1E, 0x1E, 0x1E, 0x1E, 0x1E, 0x1E, 0x1E, 0x1E,
];

/// A4 GPIO reset configuration table (iPad 1G).
pub const GPIO_RESET_TABLE_IPAD: [u16; 176] = [
    0x210, 0x210, 0x390, 0x390, 0x210, 0x212, 0x1E, 0x612,
    0x1E, 0x612, 0x612, 0x210, 0x210, 0x390, 0x612, 0x613,
    0x1E, 0x210, 0x390, 0x612, 0x612, 0x290, 0x212, 0x613,
    0x612, 0x1E, 0x210, 0x212, 0x1E, 0x1E, 0x210, 0x1E,
    0x1E, 0x390, 0x212, 0x390, 0x390, 0x390, 0x390, 0x1E,
    0x1E, 0x1E, 0xA30, 0xA30, 0xA30, 0x613, 0xA30, 0xA30,
    0xA30, 0x612, 0xA30, 0xA30, 0xA30, 0x612, 0xA30, 0xA30,
    0xA30, 0xA30, 0xA30, 0xA30, 0x613, 0x613, 0xA30, 0xA30,
    0xA13, 0xA30, 0x213, 0x9E, 0x613, 0x41E, 0xA30, 0xA30,
    0xA30, 0xA30, 0xA30, 0xA30, 0xA30, 0xA50, 0xA50, 0xA30,
    0xA30, 0xA30, 0xA30, 0xA30, 0xA30, 0xA30, 0xA30, 0xA30,
    0xA30, 0xA30, 0xA30, 0xA30, 0xA30, 0xA30, 0xA30, 0xA30,
    0xA30, 0x212, 0x212, 0x212, 0x212, 0xA30, 0xA30, 0xA30,
    0xA30, 0xA30, 0xA30, 0xA30, 0xA30, 0xA30, 0xA30, 0xA30,
    0xA30, 0xA30, 0xA30, 0xA30, 0xA30, 0x212, 0xA30, 0x613,
    0x390, 0xA30, 0x612, 0xA12, 0x1E, 0xA30, 0xA30, 0xA30,
    0xA30, 0xA30, 0xA30, 0xA30, 0xA30, 0xA30, 0x1E, 0xA30,
    0xA30, 0xA30, 0xA30, 0x213, 0x212, 0x1E, 0x230, 0xA30,
    0xA30, 0xA30, 0xBB0, 0xBB0, 0xBB0, 0xBB0, 0xBB0, 0x212,
    0x212, 0x612, 0x212, 0x212, 0x212, 0x612, 0x612, 0x212,
    0x212, 0x612, 0x610, 0x612, 0x612, 0x210, 0x210, 0x212,
    0x1E, 0x1E, 0x1E, 0x1E, 0x1E, 0x1E, 0x1E, 0x1E,
];

fn gpio_handle_interrupt(_token: u32) {
    unsafe {
        loop {
            let gsts = read_reg(GPIO, GPIOIC_INT);
            if gsts == 0 {
                break;
            }

            let block = 31 - gsts.leading_zeros();
            let sts_reg = GPIOIC_INTSTS + core::mem::size_of::<u32>() as u32 * block;
            let sts = read_reg(GPIO, sts_reg);

            if sts != 0 {
                let sub = 31 - sts.leading_zeros();
                let bit = 1u32 << sub;
                let gpio = (sub + 32 * block) as usize;
                let reg = (gpio as u32) << 2;

                let done;
                if (read_reg(GPIO, reg) & 0xC) == 4 {
                    done = true;
                    write_reg(GPIO, sts_reg, bit); // Clear this interrupt
                } else {
                    done = false;
                }

                if gpio < NUM_GPIO {
                    if let Some(func) = GPIO_INTERRUPTS[gpio].func {
                        func(GPIO_INTERRUPTS[gpio].token);
                    }
                }

                if !done {
                    write_reg(GPIO, sts_reg, bit);
                }
            }
        }
    }
}

pub fn gpio_setup() -> i32 {
    // Initialise it
    let mut v = [0u8; 8];
    unsafe {
        if (read_reg(POWER, POWER_ID) & 1) == 0 {
            gpio_custom_io(0x502, 0);
            gpio_custom_io(0x503, 0);
            gpio_custom_io(0x504, 0);
            gpio_pulldown_configure(0x502, GPIOPDSetting::GpiopdDown);
            gpio_pulldown_configure(0x503, GPIOPDSetting::GpiopdDown);
            gpio_pulldown_configure(0x504, GPIOPDSetting::GpiopdDown);
            gpio_custom_io(0x202, 0);
            gpio_custom_io(0x301, 0);
            gpio_custom_io(0x304, 0);
            gpio_custom_io(0x305, 0);
            gpio_pulldown_configure(0x202, GPIOPDSetting::GpiopdDown);
            gpio_pulldown_configure(0x301, GPIOPDSetting::GpiopdDown);
            gpio_pulldown_configure(0x304, GPIOPDSetting::GpiopdDown);
            gpio_pulldown_configure(0x305, GPIOPDSetting::GpiopdDown);
            udelay(100);
            v[0] = chipid_get_gpio_epoch() as u8;
            v[1] = gpio_pin_state(0x504) as u8;
            v[2] = gpio_pin_state(0x503) as u8;
            v[3] = gpio_pin_state(0x502) as u8;
            v[4] = gpio_pin_state(0x305) as u8;
            v[5] = gpio_pin_state(0x304) as u8;
            v[6] = gpio_pin_state(0x301) as u8;
            v[7] = gpio_pin_state(0x202) as u8;
            gpio_custom_io(0x502, 4);
            gpio_custom_io(0x503, 4);
            gpio_custom_io(0x504, 4);
            gpio_custom_io(0x202, 4);
            gpio_custom_io(0x301, 4);
            gpio_custom_io(0x304, 4);
            gpio_custom_io(0x305, 4);
            let upper = (v[0] as u32) << 3
                | (v[1] as u32) << 2
                | (v[2] as u32) << 1
                | (v[3] as u32);
            let lower = (v[4] as u32) << 3
                | (v[5] as u32) << 2
                | (v[6] as u32) << 1
                | (v[7] as u32);
            let new_status = ((upper << 16) | (lower << 8) | 1) as u32;
            let old = read_reg(POWER, POWER_ID);
            write_reg(
                POWER,
                POWER_ID,
                (old & 0xFF00_0000) | (new_status & 0x00FF_FFFF),
            );
        }
    }

    interrupt_install(GPIO_INTERRUPT as i32, gpio_handle_interrupt, 0);
    interrupt_enable(GPIO_INTERRUPT as i32);

    0
}

pub fn gpio_register_interrupt(
    interrupt: u32,
    type_: i32,
    level: i32,
    autoflip: i32,
    handler: Option<InterruptServiceRoutine>,
    token: u32,
) {
    let mode: u32 = if autoflip != 0 {
        0xC
    } else if type_ != 0 {
        if level != 0 {
            0x4
        } else {
            0x6
        }
    } else if level != 0 {
        0x8
    } else {
        0xA
    };

    if interrupt as usize >= NUM_GPIO {
        return;
    }

    unsafe {
        GPIO_INTERRUPTS[interrupt as usize].token = token;
        GPIO_INTERRUPTS[interrupt as usize].func = handler;
    }

    arm::enter_critical_section();

    unsafe {
        let reg = core::mem::size_of::<u32>() as u32 * interrupt;
        let old = read_reg(GPIO, reg);
        write_reg(GPIO, reg, (old & !0xE) | mode | 0x200);
    }

    arm::leave_critical_section();
}

pub fn gpio_interrupt_enable(interrupt: u32) {
    let block = interrupt >> 5;
    let gpio = interrupt & 0x1f;
    let bit = 1u32 << gpio;

    unsafe {
        let reg = core::mem::size_of::<u32>() as u32 * interrupt;
        if (read_reg(GPIO, reg) & 0xC) == 4 {
            let sts_reg = GPIOIC_INTSTS + core::mem::size_of::<u32>() as u32 * block;
            write_reg(GPIO, sts_reg, bit);
        }

        let en_reg = GPIOIC_ENABLE + core::mem::size_of::<u32>() as u32 * block;
        write_reg(GPIO, en_reg, bit);
    }
}

pub fn gpio_interrupt_disable(interrupt: u32) {
    let block = interrupt >> 5;
    let gpio = interrupt & 0x1f;
    let bit = 1u32 << gpio;

    unsafe {
        let ic_reg = GPIOIC_DISABLE + core::mem::size_of::<u32>() as u32 * block;
        write_reg(GPIO, ic_reg, bit);
    }
}

pub fn gpio_pin_state(port: i32) -> i32 {
    let p = port as u32;
    let pin = p & 0x7;
    let port = p >> 8;

    if port == 0x16 {
        // return spi_status(pin);
        0
    } else {
        unsafe { (read_reg(GPIO, (8 * port + pin) * core::mem::size_of::<u32>() as u32) & 1) as i32 }
    }
}

pub fn gpio_pin_use_as_input(port: i32) {
    gpio_custom_io(port, 0);
}

pub fn gpio_pin_output(pinport: i32, bit: i32) {
    let p = pinport as u32;
    let pin = p & 0x7;
    let port = (p >> 8) & 0xFF;

    if port == 0x16 {
        // sub_5FF0EF38(pinport, bit); // SPI related, not yet, sorry.
    } else {
        unsafe {
            let reg = (8 * port + pin) * core::mem::size_of::<u32>() as u32;
            let old = read_reg(GPIO, reg);
            write_reg(GPIO, reg, (old & !1) | ((bit as u32) & 1));
        }
    }
}

pub fn gpio_pulldown_configure(port: i32, setting: GPIOPDSetting) {
    let p = port as u32;
    let pin_register = (((p >> 5) & 0x7F8) + ((p & 0x7) << 2)) as u32;

    unsafe {
        let old = read_reg(GPIO, pin_register);
        match setting {
            GPIOPDSetting::GpiopdDisabled => {
                write_reg(GPIO, pin_register, old & !(0x3 << 7));
            }
            GPIOPDSetting::GpiopdUp => {
                write_reg(GPIO, pin_register, (old & !(0x3 << 7)) | (0x3 << 7));
            }
            GPIOPDSetting::GpiopdDown => {
                write_reg(GPIO, pin_register, (old & !(0x3 << 7)) | (0x1 << 7));
            }
        }
    }
}

pub fn gpio_custom_io(pinport: i32, mode: i32) {
    let p = pinport as u32;
    let pin = p & 0x7;
    let port = (p >> 8) & 0xFF;

    if port == 0x16 {
        // spi_on_off(pin, mode);
        return;
    }

    let pin_register = (8 * port + pin) * core::mem::size_of::<u32>() as u32;
    let (mut value, bitmask): (u16, u16) = match mode {
        0 => (0x210, 0x27E),
        1 => (0x212, 0x27E),
        2 => (0x212, 0x27F),
        3 => (0x213, 0x27F),
        4 => {
            let idx = (8 * port + pin) as usize;
            let table: &[u16; 176] = if crate::platforms::device_is_ipad_1g() {
                &GPIO_RESET_TABLE_IPAD
            } else {
                &GPIO_RESET_TABLE_NON_IPAD
            };
            if idx >= table.len() {
                return;
            }
            (table[idx], 0x3FF)
        }
        5 => (0x230, 0x27E),
        6 => (0x250, 0x27E),
        7 => (0x270, 0x27E),
        _ => return,
    };
    if mode == 5 || mode == 6 || mode == 7 {
        value &= !0x10;
    }

    unsafe {
        let old = read_reg(GPIO, pin_register);
        write_reg(
            GPIO,
            pin_register,
            (old & !(bitmask as u32)) | ((value as u32) & (bitmask as u32)),
        );
    }
}

fn cmd_test_gpioic(argv: &[String]) -> u32 {
    if argv.len() < 3 {
        return crate::error::EINVAL;
    }
    let num = util::parse_number_u32(&argv[1]);
    let flags = util::parse_number_u32(&argv[2]);
    gpio_register_interrupt(
        num,
        (flags & 1) as i32,
        ((flags >> 1) & 1) as i32,
        ((flags >> 2) & 1) as i32,
        None,
        0,
    );
    gpio_interrupt_enable(((num >> 8) * 8) + (num & 0x7));

    crate::error::SUCCESS
}

pub fn register_commands() {
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "test_gpioic",
        description: "Test GPIOIC",
        routine: cmd_test_gpioic,
    });
}
