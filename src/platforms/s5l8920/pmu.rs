//! PMU shim for S5L8920 (stage update is a no-op in the original sources).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
pub fn pmu_set_iboot_stage(_stage: u8) {}
