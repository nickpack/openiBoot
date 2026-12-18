//! Port of `plat-a4/usbphy.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::clock_get_frequency;
use super::platform::*;
use super::timer::udelay;
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::FrequencyBase;

pub fn usb_phy_init() {
    unsafe {
        // power on PHY
        write_reg(USB_PHY, OPHYUNK4, OPHYUNK4_START);
        write_reg(USB_PHY, OPHYPWR, OPHYPWR_PLLPOWERDOWN | OPHYPWR_XOPOWERDOWN);
        write_reg(USB_PHY, OPHYUNK1, OPHYUNK1_START);
        write_reg(USB_PHY, OPHYUNK2, OPHYUNK2_START);

        udelay(USB_PHYPWRPOWERON_DELAYUS as u64);

        // select clock
        let phy_clock_bits = match clock_get_frequency(FrequencyBase::UsbPhy) {
            OPHYCLK_SPEED_12MHZ => OPHYCLK_CLKSEL_12MHZ,
            OPHYCLK_SPEED_24MHZ => OPHYCLK_CLKSEL_24MHZ,
            OPHYCLK_SPEED_48MHZ => OPHYCLK_CLKSEL_48MHZ,
            _ => OPHYCLK_CLKSEL_OTHER,
        };
        let clk = read_reg(USB_PHY, OPHYCLK);
        write_reg(
            USB_PHY,
            OPHYCLK,
            (clk & !OPHYCLK_CLKSEL_MASK) | phy_clock_bits,
        );

        // reset phy
        let rst = read_reg(USB_PHY, ORSTCON);
        write_reg(USB_PHY, ORSTCON, rst | ORSTCON_PHYSWRESET);
        udelay(USB_RESET2_DELAYUS as u64);
        let rst = read_reg(USB_PHY, ORSTCON);
        write_reg(USB_PHY, ORSTCON, rst & !ORSTCON_PHYSWRESET);
        udelay(USB_RESET_DELAYUS as u64);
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
        ); // power down phy
        let v = read_reg(USB_PHY, ORSTCON);
        write_reg(USB_PHY, ORSTCON, v | ORSTCON_PHYSWRESET); // reset phy/link

        udelay(USB_RESET_DELAYUS as u64); // wait a millisecond for the changes to stick

        let v = read_reg(USB_PHY, OPHYUNK1);
        write_reg(USB_PHY, OPHYUNK1, v & !OPHYUNK1_STOP_MASK);
    }
}

pub fn register_commands() {}
