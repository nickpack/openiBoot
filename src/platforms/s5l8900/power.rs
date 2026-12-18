//! Port of `plat-s5l8900/power.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;
use crate::platforms::mmio::{read_reg, write_reg};

pub fn power_setup() -> i32 {
    // Deprecated in 2.x: configuration registers are left untouched.
    0
}

pub fn power_ctrl(device: u32, on_off: OnOff) -> i32 {
    if on_off == ON {
        unsafe { write_reg(POWER, POWER_ONCTRL, device) };
    } else {
        unsafe { write_reg(POWER, POWER_OFFCTRL, device) };
    }
    // Wait for the new state to take effect.
    let mut guard = 0u32;
    unsafe {
        while (read_reg(POWER, POWER_SETSTATE) & device)
            != (read_reg(POWER, POWER_STATE) & device)
        {
            if cfg!(not(target_arch = "arm")) {
                guard += 1;
                if guard > 64 {
                    break;
                }
            }
            core::hint::spin_loop();
        }
    }
    0
}
