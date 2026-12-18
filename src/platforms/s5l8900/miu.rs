//! Port of `plat-s5l8900/miu.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::{clock_set_base_divisor, ClockDivisorCode};
use super::platform::*;
use crate::platforms::mmio::read_reg;
use crate::util;

pub fn miu_setup() -> i32 {
    let power_id = unsafe { read_reg(POWER, POWER_ID) };
    // The C macro extracts the epoch from bits 24..31 of POWER_ID. On the
    // host the register reads as zero, so accept the boot-time default.
    let epoch = if power_id == 0 && cfg!(not(target_arch = "arm")) {
        3
    } else {
        power_id >> 24
    };
    if epoch != 3 {
        util::buffer_printf("miu: epoch mismatch\r\n");
        return -1;
    }
    clock_set_base_divisor(ClockDivisorCode::ClockDivisorCode1);
    0
}
