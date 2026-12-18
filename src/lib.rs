//! OpeniBoot — iDroid Project bootloader, rewritten in Rust.
//!
//! This crate mirrors the original C tree one-to-one: its core services live
//! at the crate root, filesystem code in [`hfs`], hardware and protocol
//! drivers in [`drivers`], SoC ports in [`platforms`], and host tools in
//! [`tools`].

#![cfg_attr(all(feature = "bare-metal", target_os = "none"), no_std)]
#![cfg_attr(all(feature = "bare-metal", target_os = "none"), feature(alloc_error_handler))]
#![allow(clippy::missing_safety_doc)]
#![allow(clippy::too_many_arguments)]
#![allow(clippy::upper_case_acronyms)]
#![allow(clippy::new_without_default)]
// Ported code keeps the original C identifier names and mutable globals.
#![allow(non_snake_case)]
#![allow(non_camel_case_types)]
#![allow(non_upper_case_globals)]
#![allow(static_mut_refs)]

// On bare-metal targets the crate is `no_std`; the real `alloc` crate is
// pulled in under an alias and re-exported through the `alloc` module below.
#[cfg(all(feature = "bare-metal", target_os = "none"))]
pub extern crate alloc as rust_alloc;

/// Backing store for the `crate::alloc::` paths used across the port. On
/// std builds these are plain `std` re-exports (std's own `alloc` copy
/// hides `sync`/`collections` items behind cfg gates); on bare-metal they
/// come from the real `alloc` crate.
#[cfg(not(all(feature = "bare-metal", target_os = "none")))]
#[doc(hidden)]
pub mod alloc {
    pub use std as root;

    pub mod alloc {
        pub use super::root::alloc::*;
    }
    pub mod sync {
        pub use super::root::sync::*;
    }
    pub mod collections {
        pub use super::root::collections::*;
    }
    pub mod rc {
        pub use super::root::rc::*;
    }
    pub mod boxed {
        pub use super::root::boxed::*;
    }
    pub mod vec {
        pub use super::root::vec::*;
    }
    pub mod string {
        pub use super::root::string::*;
    }
    pub mod borrow {
        pub use super::root::borrow::*;
    }
}

/// Bare-metal variant: the real `alloc` crate plus [`stdshim`] for the
/// spin lock, once-cell and hash map items `alloc` does not carry.
#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[doc(hidden)]
pub mod alloc {
    pub use rust_alloc as root;

    pub mod alloc {
        pub use super::root::alloc::*;
    }
    pub mod sync {
        pub use super::root::sync::{Arc, Weak};
        pub use crate::stdshim::{LockError, Mutex, MutexGuard, OnceLock};
    }
    pub mod collections {
        pub use super::root::collections::*;
        pub use crate::stdshim::HashMap;
    }
    pub mod rc {
        pub use super::root::rc::*;
    }
    pub mod boxed {
        pub use super::root::boxed::*;
    }
    pub mod vec {
        pub use super::root::vec::*;
    }
    pub mod string {
        pub use super::root::string::*;
    }
    pub mod borrow {
        pub use super::root::borrow::*;
    }
}

/// Items the std prelude normally provides; re-imported per module on
/// bare-metal builds via `use crate::bare_prelude::*`.
#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[doc(hidden)]
pub mod bare_prelude {
    pub use crate::alloc::borrow::ToOwned;
    pub use crate::alloc::boxed::Box;
    pub use crate::alloc::root::format;
    pub use crate::alloc::root::vec;
    pub use crate::alloc::rc::Rc;
    pub use crate::alloc::string::{String, ToString};
    pub use crate::alloc::sync::Arc;
    pub use crate::alloc::vec::Vec;
}

pub mod ptrcompat;
pub mod error;
pub mod util;
pub mod printf;
pub mod sha1;
pub mod aes;
pub mod aes_wrap;
pub mod commands;
pub mod scripting;
pub mod tasks;
pub mod event;
pub mod memory;
pub mod device;
pub mod bdev;
pub mod mtd;
pub mod nand;
pub mod vfl;
pub mod ftl;
pub mod nvram;
pub mod syscfg;
pub mod images;
pub mod framebuffer;
pub mod audiohw;
pub mod actions;
pub mod openiboot;
pub mod init;
pub mod arch_arm;
pub mod hfs;
pub mod drivers;
pub mod platforms;
#[cfg(not(all(feature = "bare-metal", target_os = "none")))]
pub mod tools;
pub mod fonts;
#[cfg(feature = "bare-metal")]
pub mod heap;
#[cfg(all(feature = "bare-metal", target_os = "none"))]
pub mod stdshim;

pub use error::*;

#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;

pub const OPENIBOOT_VERSION: &str = "0.3";
pub const OPENIBOOT_VERSION_BUILD: &str = "rust";

pub const fn openiboot_version_config() -> &'static str {
    match platforms::active_device() {
        platforms::Device::IPhone2G => " for iPhone 2G",
        platforms::Device::IPhone3G => " for iPhone 3G",
        platforms::Device::IPodTouch1G => " for iPod Touch 1G",
        platforms::Device::IPodTouch2G => " for iPod Touch 2G",
        platforms::Device::IPhone3GS => " for iPhone 3GS",
        platforms::Device::IPhone4 => " for iPhone 4",
        platforms::Device::IPad1G => " for iPad 1G",
        platforms::Device::ATV2G => " for aTV 2G",
        platforms::Device::IPodTouch4G => " for iPod Touch 4G",
    }
}

pub const fn openiboot_version_str() -> &'static str {
    match platforms::active_device() {
        platforms::Device::IPhone2G => "openiboot 0.3 commit rust for iPhone 2G",
        platforms::Device::IPhone3G => "openiboot 0.3 commit rust for iPhone 3G",
        platforms::Device::IPodTouch1G => "openiboot 0.3 commit rust for iPod Touch 1G",
        platforms::Device::IPodTouch2G => "openiboot 0.3 commit rust for iPod Touch 2G",
        platforms::Device::IPhone3GS => "openiboot 0.3 commit rust for iPhone 3GS",
        platforms::Device::IPhone4 => "openiboot 0.3 commit rust for iPhone 4",
        platforms::Device::IPad1G => "openiboot 0.3 commit rust for iPad 1G",
        platforms::Device::ATV2G => "openiboot 0.3 commit rust for aTV 2G",
        platforms::Device::IPodTouch4G => "openiboot 0.3 commit rust for iPod Touch 4G",
    }
}

/// Compile-time aliases retained for compatibility; they follow `active_device()`.
pub const OPENIBOOT_VERSION_CONFIG: &str = openiboot_version_config();
pub const OPENIBOOT_VERSION_STR: &str = openiboot_version_str();

pub type Error = u32;
pub type FourCC = u32;
pub type ErrorResult<T> = Result<T, Error>;

pub trait FourCCHelper {
    fn fourcc(code: &str) -> u32;
    fn fourcc_to_string(code: u32) -> String;
}

/// C-compatible FourCC encoding: `"img3"` -> big-endian packed 32-bit value.
pub const fn fourcc(code: &[u8; 4]) -> u32 {
    ((code[0] as u32) << 24)
        | ((code[1] as u32) << 16)
        | ((code[2] as u32) << 8)
        | code[3] as u32
}

pub fn fourcc_bytes(code: u32) -> [u8; 4] {
    [
        ((code >> 24) & 0xff) as u8,
        ((code >> 16) & 0xff) as u8,
        ((code >> 8) & 0xff) as u8,
        (code & 0xff) as u8,
    ]
}

/// Matches the original macro `fourcc(char*)` (which ignored the final arg
/// via short-circuiting but still packed all four bytes in the usual order).
pub fn fourcc_str(code: &str) -> u32 {
    let b = code.as_bytes();
    let get = |i: usize| b.get(i).copied().unwrap_or(0);
    ((get(0) as u32) << 24)
        | ((get(1) as u32) << 16)
        | ((get(2) as u32) << 8)
        | get(3) as u32
}

pub fn fourcc_display(code: u32) -> String {
    let b = fourcc_bytes(code);
    b.iter().map(|&c| if c == 0 { ' ' } else { c as char }).collect()
}

//
// Bare-metal language runtime items.
//

#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[global_allocator]
static GLOBAL_ALLOCATOR: heap::OpenIBootAllocator = heap::OpenIBootAllocator::new();

#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[alloc_error_handler]
fn alloc_error_handler(_layout: core::alloc::Layout) -> ! {
    // Mirrors the original MALLOC_FAILURE_ACTION (`while(1)` after printf);
    // printing here could re-enter the allocator, so spin directly.
    loop {
        core::hint::spin_loop();
    }
}

#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[panic_handler]
fn rust_panic(_info: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
