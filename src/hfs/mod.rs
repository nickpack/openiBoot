//! HFS+ filesystem implementation (port of `hfs/*.c` and `includes/hfs/*.h`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
pub mod common;
pub mod hfsplus;
pub mod bdev;
pub mod btree;
pub mod catalog;
pub mod extents;
pub mod fastunicodecompare;
pub mod fs;
pub mod rawfile;
pub mod utility;
pub mod volume;
pub mod xattr;
pub mod hfscompress;

pub use common::IoFunc;
pub use hfsplus::*;
