//! Port of `plat-a4/*.c` and its hardware headers.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
pub mod accel;
pub mod aes;
pub mod a4;
pub mod buttons;
pub mod cdma;
pub mod chipid;
pub mod clcd;
pub mod clock;
pub mod event;
pub mod gpio;
pub mod h2fmi;
pub mod i2c;
pub mod interrupt;
pub mod mcu;
pub mod mipi_dsim;
pub mod miu;
pub mod mmu;
pub mod platform;
pub mod pmu;
pub mod power;
pub mod registers;
pub mod sdio;
pub mod spi;
pub mod timer;
pub mod uart;
pub mod usbphy;
pub mod wdt;

pub use registers::*;
