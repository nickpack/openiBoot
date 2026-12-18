//! Port of `plat-s5l8900/usbphy.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;
use super::timer::udelay;
use crate::platforms::mmio::{read_reg, write_reg};

pub fn usb_phy_init() {
    unsafe {
        write_reg(USB_PHY, OPHYPWR, OPHYPWR_POWERON);
        udelay(USB_PHYPWRPOWERON_DELAYUS);
        let clk = read_reg(USB_PHY, OPHYCLK);
        write_reg(
            USB_PHY,
            OPHYCLK,
            (clk & !OPHYCLK_CLKSEL_MASK) | OPHYCLK_CLKSEL_48MHZ,
        );
        let rst = read_reg(USB_PHY, ORSTCON);
        write_reg(USB_PHY, ORSTCON, rst | ORSTCON_PHYSWRESET);
        udelay(USB_RESET2_DELAYUS);
        let rst = read_reg(USB_PHY, ORSTCON);
        write_reg(USB_PHY, ORSTCON, rst & !ORSTCON_PHYSWRESET);
        udelay(USB_RESET_DELAYUS);
    }
}

pub fn usb_phy_shutdown() {
    unsafe {
        write_reg(
            USB_PHY,
            OPHYPWR,
            OPHYPWR_FORCESUSPEND
                | OPHYPWR_PLLPOWERDOWN
                | OPHYPWR_XOPOWERDOWN
                | OPHYPWR_ANALOGPOWERDOWN
                | OPHYPWR_UNKNOWNPOWERDOWN,
        );
        write_reg(
            USB_PHY,
            ORSTCON,
            ORSTCON_PHYSWRESET | ORSTCON_LINKSWRESET | ORSTCON_PHYLINKSWRESET,
        );
        udelay(USB_RESET_DELAYUS);
    }
}
