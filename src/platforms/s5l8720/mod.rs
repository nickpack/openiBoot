//! Port of `plat-s5l8720/*.c` and its hardware headers.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
pub mod accel;
pub mod aes;
pub mod buttons;
pub mod chipid;
pub mod clcd;
pub mod clock;
pub mod dma;
pub mod event;
pub mod gpio;
pub mod i2c;
pub mod interrupt;
pub mod mipi_dsim;
pub mod miu;
pub mod mmu;
pub mod platform;
pub mod pmu;
pub mod power;
pub mod registers;
pub mod s5l8720;
pub mod spi;
pub mod timer;
pub mod uart;
pub mod usbphy;
pub mod wdt;

pub use registers::*;
