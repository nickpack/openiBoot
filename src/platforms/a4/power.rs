//! Port of `plat-a4/power.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
pub fn power_setup() -> i32 {
    // Deprecated in 2.x
    #[cfg(any())]
    {
        use super::platform::*;
        use crate::platforms::mmio::{read_reg, write_reg};
        unsafe {
            write_reg(POWER, POWER_CONFIG0, POWER_CONFIG0_RESET);
            write_reg(POWER, POWER_CONFIG1, POWER_CONFIG1_RESET);
            write_reg(POWER, POWER_CONFIG2, POWER_CONFIG2_RESET);

            /* turn off everything */
            let to_reset = POWER_DEFAULT_DEVICES | POWER_VROM;
            write_reg(POWER, POWER_OFFCTRL, to_reset);

            /* wait for the new state to take effect */
            while (read_reg(POWER, POWER_SETSTATE) & to_reset)
                != (read_reg(POWER, POWER_STATE) & to_reset)
            {}
        }
    }
    0
}

pub fn register_commands() {}
