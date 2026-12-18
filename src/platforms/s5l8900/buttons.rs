//! Port of `plat-s5l8900/buttons.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::gpio::gpio_pin_state;
use super::pmu::pmu_get_reg;
use super::platform::BUTTONS_IIC_STATE;

pub fn buttons_is_pushed(which: i32) -> i32 {
    if gpio_pin_state(which) != 0 && pmu_get_reg(BUTTONS_IIC_STATE as i32) != 0 {
        1
    } else {
        0
    }
}
