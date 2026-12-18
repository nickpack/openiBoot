//! Port of `plat-a4/miu.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::chipid::chipid_get_power_epoch;
use super::platform::*;
use crate::platforms::mmio::read_reg;
use crate::util;

pub fn miu_setup() -> i32 {
    let power_id = unsafe { read_reg(POWER, POWER_ID) };
    if (power_id >> 24) != chipid_get_power_epoch() {
        // Epoch mismatch
        util::buffer_printf("miu: epoch mismatch\r\n");
        return -1;
    }

    0
}

pub fn register_commands() {}
