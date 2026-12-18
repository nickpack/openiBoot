//! Port of `plat-a4/buttons.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::gpio::gpio_pin_state;
pub fn buttons_is_pushed(which: i32) -> i32 {
    if gpio_pin_state(which) == 0 {
        1
    } else {
        0
    }
}

pub fn register_commands() {}
