//! Port of `plat-s5l8900/*.c` and its hardware headers.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
pub mod accel;
pub mod aes;
pub mod als_isl29003;
pub mod als_tsl2561;
pub mod buttons;
pub mod camera;
pub mod chipid;
pub mod clock;
pub mod dma;
pub mod event;
pub mod ftl;
pub mod gpio;
pub mod i2c;
pub mod interrupt;
pub mod lcd;
pub mod miu;
pub mod mmu;
pub mod multitouch_z1;
pub mod multitouch_z2;
pub mod nand;
pub mod piezo;
pub mod platform;
pub mod pmu;
pub mod power;
pub mod registers;
pub mod s5l8900;
pub mod sdio;
pub mod spi;
pub mod timer;
pub mod uart;
pub mod usbphy;
pub mod vibrator_2g;
pub mod vibrator_3g;
pub mod wdt;
pub mod wlan;
pub mod wm8958;
pub mod wm8991;

pub use registers::*;
