//! ARM architecture support, ported from `arch-arm/`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
pub mod arm;
pub mod asmhelpers;
pub mod entry;

pub mod host_context;
