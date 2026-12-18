//! Watchdog shim for A4 (no `wdt.c` in the original platform sources).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;
use crate::platforms::mmio::{read_reg, write_reg};

pub fn wdt_disable() {
    unsafe {
        let v = read_reg(WDT_CTRL, 0);
        write_reg(WDT_CTRL, 0, v & !WDT_ENABLE);
        write_reg(WDT_CTRL, WDT_CLR, WDT_DIS);
    }
}

pub fn register_commands() {}
