//! Port of `plat-s5l8900/als-TSL2561.c`.
#![allow(dead_code)]


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::gpio::{gpio_interrupt_disable, gpio_interrupt_enable, gpio_register_interrupt};
use super::i2c::{i2c_rx, i2c_tx};
use super::multitouch_z2::multitouch_on;
use super::platform::*;
use super::timer::udelay;
use core::sync::atomic::{AtomicI32, Ordering};

const CONTROL: u8 = 0x0;
const TIMING: u8 = 0x1;
const THRESHLOWLOW: u8 = 0x2;
const THRESHLOWHIGH: u8 = 0x3;
const THRESHHIGHLOW: u8 = 0x4;
const THRESHHIGHHIGH: u8 = 0x5;
const INTERRUPT: u8 = 0x6;
const CRC: u8 = 0x8;
const ID: u8 = 0xA;
const DATA0LOW: u8 = 0xC;
const DATA0HIGH: u8 = 0xD;
const DATA1LOW: u8 = 0xE;
const DATA1HIGH: u8 = 0xF;

static USE_CHANNEL: AtomicI32 = AtomicI32::new(0);

fn als_writeb(addr: u8, b: u8) {
    let mut buf = [0x80 | addr, b];
    i2c_tx(ALS_I2C as i32, als_addr(), buf.as_mut_ptr(), 2);
}

fn als_readb(addr: u8) -> u8 {
    let registers = [0x80 | addr];
    let mut ret = [0u8];
    i2c_rx(ALS_I2C as i32, als_addr(), registers.as_ptr(), 1, ret.as_mut_ptr(), 1);
    ret[0]
}

fn als_readw(addr: u8) -> u16 {
    let registers = [0x80 | 0x10 | addr];
    let mut ret = [0u16; 1];
    i2c_rx(
        ALS_I2C as i32,
        als_addr(),
        registers.as_ptr(),
        1,
        ret.as_mut_ptr() as *mut u8,
        2,
    );
    ret[0]
}

fn als_writew(addr: u8, w: u16) {
    let mut buf = [0x80 | 0x10 | addr, 2, (w & 0xFF) as u8, ((w >> 8) & 0xFF) as u8];
    i2c_tx(ALS_I2C as i32, als_addr(), buf.as_mut_ptr(), 4);
}

fn als_clearint() {
    let mut buf = [0x80 | 0x40];
    i2c_tx(ALS_I2C as i32, als_addr(), buf.as_mut_ptr(), 1);
}

fn als_data0() -> u16 { als_readw(DATA0LOW) }
fn als_data1() -> u16 { als_readw(DATA1LOW) }

fn als_int(_token: u32) {
    static LAST_DATA: AtomicI32 = AtomicI32::new(0xFFFF);
    let data1 = als_data1();
    let data0 = als_data0();
    if data0 > 0 { als_setlowthreshold((data0 - 1) as u32) } else { als_setlowthreshold(data0 as u32) }
    if data0 < 0xFFFF { als_sethighthreshold((data0 + 1) as u32) } else { als_sethighthreshold(0xFFFF) }
    if LAST_DATA.swap(data0 as i32, Ordering::Relaxed) != data0 as i32 {
        crate::util::buffer_printf(&format!(
            "als: data = {}\r\n",
            if USE_CHANNEL.load(Ordering::Relaxed) == 0 { data0 } else { data1 }
        ));
    }
    als_clearint();
}

pub fn als_setup() -> i32 {
    multitouch_on();
    als_writeb(CONTROL, 0x0);
    udelay(1000);
    als_writeb(CONTROL, 0x3);
    if als_readb(CONTROL) != 0x3 {
        crate::util::buffer_printf("als: error initializing\r\n");
        return -1;
    }
    als_setchannel(0);
    gpio_register_interrupt(ALS_INT, 1, 0, 0, als_int, 0);
    crate::util::buffer_printf("als: initialized\r\n");
    0
}

pub fn als_init() { let _ = als_setup(); }

pub fn als_setchannel(channel: i32) {
    USE_CHANNEL.store(channel, Ordering::Relaxed);
}

pub fn als_enable_interrupt() {
    let d = als_data0();
    if d > 0 { als_setlowthreshold((d - 1) as u32) } else { als_setlowthreshold(d as u32) }
    if d < 0xFFFF { als_sethighthreshold((d + 1) as u32) } else { als_sethighthreshold(0xFFFF) }
    als_writeb(INTERRUPT, (1 << 4) | 1);
    als_clearint();
    gpio_interrupt_enable(ALS_INT);
}

pub fn als_disable_interrupt() {
    gpio_interrupt_disable(ALS_INT);
    als_writeb(INTERRUPT, 0);
    als_clearint();
}

pub fn als_setlowthreshold(value: u32) { als_writew(THRESHLOWLOW, value as u16); }
pub fn als_sethighthreshold(value: u32) { als_writew(THRESHHIGHLOW, value as u16); }

pub fn als_data() -> u32 {
    (if USE_CHANNEL.load(Ordering::Relaxed) == 0 { als_data0() } else { als_data1() }) as u32
}

pub fn register_commands() {
    fn cmd_als(_argv: &[String]) -> u32 {
        crate::util::buffer_printf(&format!("data = {}\r\n", als_data()));
        0
    }
    fn cmd_als_channel(argv: &[String]) -> u32 {
        if argv.len() < 2 {
            crate::util::buffer_printf(&format!("usage: {} <channel>\r\n", argv[0]));
            return crate::error::EINVAL;
        }
        let channel = crate::util::parse_number_u32(&argv[1]) as i32;
        crate::util::buffer_printf(&format!("Setting als channel to {}\r\n", channel));
        als_setchannel(channel);
        0
    }
    fn cmd_als_en(_argv: &[String]) -> u32 {
        crate::util::buffer_printf("Enabling ALS interrupt.\r\n");
        als_enable_interrupt();
        0
    }
    fn cmd_als_dis(_argv: &[String]) -> u32 {
        crate::util::buffer_printf("Disabling ALS interrupt.\r\n");
        als_disable_interrupt();
        0
    }
    for (name, desc, routine) in [
        ("als", "display ambient light sensor data", cmd_als as crate::commands::CommandRoutine),
        ("als_channel", "set channel to get ALS data from", cmd_als_channel),
        ("als_en", "enable continuous reporting of ALS data", cmd_als_en),
        ("als_dis", "disable continuous reporting of ALS data", cmd_als_dis),
    ] {
        crate::commands::register_command(crate::commands::OpibCommand {
            name,
            description: desc,
            routine,
        });
    }
}
