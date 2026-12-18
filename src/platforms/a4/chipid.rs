//! Port of `plat-a4/chipid.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;
use crate::platforms::mmio::read_reg;

pub fn chipid_spi_clocktype() -> i32 {
    unsafe { get_bits(read_reg(CHIPID, SPICLOCKTYPE), 24, 4) as i32 }
}

pub fn chipid_get_power_epoch() -> u32 {
    unsafe { get_bits(read_reg(CHIPID, 0), 9, 7) }
}

pub fn chipid_get_gpio_epoch() -> u32 {
    unsafe { get_bits(read_reg(CHIPID, 0), 4, 2) }
}

pub fn chipid_get_nand_epoch() -> u32 {
    let ret = chipid_get_power_epoch();
    if ret == 0 {
        return 1;
    }
    ret
}

pub fn register_commands() {}
