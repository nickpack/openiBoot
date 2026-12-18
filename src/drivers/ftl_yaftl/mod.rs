//! Port of OpeniBoot's YAFTL FTL implementation (`ftl-yaftl/`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
pub mod l2v;
pub mod types;
pub mod yaftl;
pub mod yaftl_common;
pub mod yaftl_gc;
pub mod yaftl_mem;

pub use types::*;
pub use yaftl::{
    ftl_yaftl_device_allocate, ftl_yaftl_device_init, ftl_yaftl_ftl_device, ftl_yaftl_open,
    ftl_yaftl_read_single_page, ftl_yaftl_write_single_page, yaftl_flush, yaftl_open, yaftl_read,
    yaftl_restore, yaftl_write, FtlYaftlDevice,
};
