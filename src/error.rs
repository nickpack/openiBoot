//! OpeniBoot error codes (port of `includes/error.h`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
pub const ERROR_BIT: u32 = 0x8000_0000;

pub const fn error(x: u32) -> u32 {
    x | ERROR_BIT
}

pub const fn error_code(x: u32) -> u32 {
    x & !ERROR_BIT
}

pub const fn failed(x: u32) -> bool {
    (x & ERROR_BIT) != 0
}

pub const fn succeeded(x: u32) -> bool {
    (x & ERROR_BIT) == 0
}

pub const fn success_value(x: u32) -> u32 {
    x & !ERROR_BIT
}

pub const SUCCESS: u32 = 0;
pub const EINVAL: u32 = error(1);
pub const EIO: u32 = error(2);
pub const ENOENT: u32 = error(3);
pub const ENOMEM: u32 = error(4);
pub const ETIMEDOUT: u32 = error(5);

pub const ENAND_EMPTY: u32 = error(0x23);
pub const ENAND_ECC: u32 = error(0x24);

pub const ERROR_DMA: u32 = 0x13;
pub const ERROR_BUSY: u32 = 0x15;
pub const ERROR_ALIGN: u32 = 0x9;

#[inline]
pub fn chain_fail(value: u32) -> Result<(), u32> {
    if failed(value) {
        Err(value)
    } else {
        Ok(())
    }
}

#[inline]
pub fn fail_on<T: Copy>(cond: bool, value: T) -> Result<T, T> {
    if cond {
        Err(value)
    } else {
        Ok(value)
    }
}
