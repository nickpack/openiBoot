//! Port of `plat-s5l8720/usbphy.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::clock_get_frequency;
use super::platform::*;
use super::timer::udelay;
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::FrequencyBase;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum USBChargerIdentificationMode {
    USBChargerIdentificationNone = 0,
    USBChargerIdentificationDN = 1,
    USBChargerIdentificationDP = 2,
}
pub use USBChargerIdentificationMode::{USBChargerIdentificationDN, USBChargerIdentificationDP, USBChargerIdentificationNone};

pub fn usb_phy_init() {
    unsafe {
        write_reg(USB_PHY, OPHYPWR, OPHYPWR_POWERON);
        udelay(USB_PHYPWRPOWERON_DELAYUS as u64);
        write_reg(USB_PHY, OPHYUNK1, OPHYUNK1_START);
        write_reg(USB_PHY, OPHYUNK2, OPHYUNK2_START);
        let phy = match clock_get_frequency(FrequencyBase::UsbPhy) {
            OPHYCLK_SPEED_12MHZ => OPHYCLK_CLKSEL_12MHZ,
            OPHYCLK_SPEED_24MHZ => OPHYCLK_CLKSEL_24MHZ,
            OPHYCLK_SPEED_48MHZ => OPHYCLK_CLKSEL_48MHZ,
            _ => OPHYCLK_CLKSEL_OTHER,
        };
        let clk = read_reg(USB_PHY, OPHYCLK);
        write_reg(USB_PHY, OPHYCLK, (clk & !OPHYCLK_CLKSEL_MASK) | phy);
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
        write_reg(USB_PHY, OPHYPWR, OPHYPWR_FORCESUSPEND | OPHYPWR_PLLPOWERDOWN
            | OPHYPWR_XOPOWERDOWN | OPHYPWR_ANALOGPOWERDOWN | OPHYPWR_UNKNOWNPOWERDOWN);
        write_reg(USB_PHY, ORSTCON, ORSTCON_PHYSWRESET);
        let v = read_reg(USB_PHY, OPHYUNK1);
        write_reg(USB_PHY, OPHYUNK1, v & !OPHYUNK1_STOP_MASK);
        udelay(USB_RESET_DELAYUS as u64);
    }
}

pub fn usb_set_charger_identification_mode(mode: USBChargerIdentificationMode) {
    let bits = match mode {
        USBChargerIdentificationNone => OPHYCHARGER_NONE,
        USBChargerIdentificationDN => OPHYCHARGER_DN,
        USBChargerIdentificationDP => OPHYCHARGER_DP,
    };
    unsafe {
        let v = read_reg(USB_PHY, OPHYCHARGER);
        write_reg(USB_PHY, OPHYCHARGER, (v & !OPHYCHARGER_MASK) | bits);
    }
}
