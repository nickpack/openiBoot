//! Port of `plat-s5l8920/power.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;

/// S5L8920 no longer has power_ctrl, only clock gates.
pub fn power_setup() -> i32 { 0 }

pub fn power_ctrl(_device: u32, _on_off: OnOff) -> i32 { 0 }
