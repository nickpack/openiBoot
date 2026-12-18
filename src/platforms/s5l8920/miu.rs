//! Port of `plat-s5l8920/miu.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::chipid::chipid_get_power_epoch;
use super::platform::*;
use crate::platforms::mmio::read_reg;
use crate::util;

pub fn miu_setup() -> i32 {
    if unsafe { read_reg(POWERID, 0) } != chipid_get_power_epoch() {
        util::buffer_printf("miu: epoch mismatch\r\n");
        return -1;
    }
    0
}
