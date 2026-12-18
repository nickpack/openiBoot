//! Port of `plat-s5l8900/als-ISL29003.c`.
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

const COMMAND: u8 = 0x0;
const CONTROL: u8 = 0x1;
const INTTHRESHHIGH: u8 = 0x2;
const INTTHRESHLOW: u8 = 0x3;
const SENSORLOW: u8 = 0x4;
const SENSORHIGH: u8 = 0x5;
const TIMERLOW: u8 = 0x6;
const TIMERHIGH: u8 = 0x7;

static USE_CHANNEL: AtomicI32 = AtomicI32::new(0);

fn als_writeb(addr: u8, b: u8) {
    let mut buf = [addr | (1 << 6), b];
    i2c_tx(ALS_I2C as i32, als_addr(), buf.as_mut_ptr(), 2);
}

fn als_readb(addr: u8) -> u8 {
    let registers = [addr | (1 << 6)];
    let mut ret = [0u8];
    i2c_rx(ALS_I2C as i32, als_addr(), registers.as_ptr(), 1, ret.as_mut_ptr(), 1);
    ret[0]
}

fn als_readw(addr: u8) -> u16 {
    let registers = [addr | (1 << 6)];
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

fn als_int(_token: u32) {
    static LAST_DATA: AtomicI32 = AtomicI32::new(0xFFFF);
    let sensor_data = als_data() as u16;
    als_setlowthreshold((sensor_data >> 8) as u32);
    als_sethighthreshold((sensor_data >> 8) as u32);
    if LAST_DATA.swap(sensor_data as i32, Ordering::Relaxed) != sensor_data as i32 {
        crate::util::buffer_printf(&format!("als: data = {}\r\n", sensor_data));
    }
    als_clearint();
}

pub fn als_setup() -> i32 {
    multitouch_on();
    als_writeb(COMMAND, 0 << 7);
    udelay(1000);
    als_writeb(COMMAND, 1 << 6);
    udelay(1000);
    als_writeb(COMMAND, 0 << 6);
    udelay(1000);
    als_setchannel(0);
    let expected = (1u8 << 7) | ((if USE_CHANNEL.load(Ordering::Relaxed) == 0 { 0 } else { 1 }) << 2);
    if als_readb(COMMAND) != expected {
        crate::util::buffer_printf("als: error initializing\r\n");
        return -1;
    }
    gpio_register_interrupt(ALS_INT, 1, 0, 0, als_int, 0);
    crate::util::buffer_printf("als: initialized\r\n");
    0
}

pub fn als_setchannel(channel: i32) {
    USE_CHANNEL.store(channel, Ordering::Relaxed);
    als_writeb(
        COMMAND,
        (1u8 << 7) | ((if channel == 0 { 0 } else { 1 }) << 2),
    );
    udelay(1000);
}

pub fn als_enable_interrupt() {
    let sensor_data = als_data() as u16;
    als_setlowthreshold((sensor_data >> 8) as u32);
    als_sethighthreshold((sensor_data >> 8) as u32);
    als_writeb(CONTROL, (3 << 2) | 0);
    als_clearint();
    gpio_interrupt_enable(ALS_INT);
}

pub fn als_disable_interrupt() {
    gpio_interrupt_disable(ALS_INT);
    als_clearint();
}

pub fn als_setlowthreshold(value: u32) {
    als_writeb(INTTHRESHHIGH, value as u8);
}

pub fn als_sethighthreshold(value: u32) {
    als_writeb(INTTHRESHLOW, value as u8);
}

pub fn als_data() -> u32 {
    als_readw(SENSORLOW) as u32
}

fn als_clearint() {
    als_setchannel(USE_CHANNEL.load(Ordering::Relaxed));
}
