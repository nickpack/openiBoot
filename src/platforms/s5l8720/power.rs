//! Port of `plat-s5l8720/power.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::clock_get_base_frequency;
use super::platform::*;
use crate::platforms::mmio::write_reg;

pub fn power_setup() -> i32 {
    unsafe {
        write_reg(POWER, POWER_CONFIG0, POWER_CONFIG0_RESET);
        write_reg(POWER, POWER_CONFIG2, POWER_CONFIG2_RESET);
        write_reg(POWER, POWER_CONFIG3, clock_get_base_frequency() / POWER_CONFIG3_RESET_DIVIDER);
    }
    0
}

pub fn power_ctrl(_device: u32, _on_off: OnOff) -> i32 {
    0
}
