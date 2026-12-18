//! Port of `plat-s5l8720/chipid.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;
use crate::platforms::mmio::read_reg;

pub fn chipid_spi_clocktype() -> i32 {
    unsafe { get_spiclocktype(read_reg(CHIPID, SPICLOCKTYPE)) as i32 }
}

pub fn chipid_get_security_epoch() -> u32 {
    unsafe { chipid_security_epoch(read_reg(CHIPID, CHIPINFO)) }
}

pub fn chipid_get_power_epoch() -> u32 {
    unsafe { chipid_power_epoch(read_reg(CHIPID, CHIPINFO)) }
}
