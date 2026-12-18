//! Host/ARM helpers shared by the per-SoC timer implementations.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
#[cfg(not(feature = "bare-metal"))]
use core::sync::atomic::{AtomicU64, Ordering};

#[cfg(not(feature = "bare-metal"))]
static START: crate::alloc::sync::OnceLock<std::time::Instant> = crate::alloc::sync::OnceLock::new();
#[cfg(not(feature = "bare-metal"))]
static HOST_MICROS: AtomicU64 = AtomicU64::new(0);

/// On host builds the hardware timers are not clocked, so provide a monotonic
/// microsecond clock anchored to the first call. On bare-metal targets the
/// hardware timers own timekeeping and this helper stays at zero.
pub fn host_microseconds() -> u64 {
    #[cfg(feature = "bare-metal")]
    {
        0
    }
    #[cfg(all(not(feature = "bare-metal"), target_arch = "arm"))]
    {
        let now = START.get_or_init(std::time::Instant::now).elapsed();
        now.as_micros() as u64
    }
    #[cfg(all(not(feature = "bare-metal"), not(target_arch = "arm")))]
    {
        let start = START.get_or_init(std::time::Instant::now);
        let now = start.elapsed().as_micros() as u64;
        let prev = HOST_MICROS.fetch_max(now, Ordering::Relaxed);
        prev.max(now)
    }
}

/// Minimal timer IRQ dispatch table helper; each SoC timer module owns its own
/// register layout, but handler storage and software delays are identical.
pub fn busy_delay(start_micros: u64, delay: u64) {
    #[cfg(feature = "bare-metal")]
    {
        // No host clock on device builds: spin proportionally instead.
        let _ = (start_micros, delay);
        for _ in 0..(delay as usize).saturating_mul(100) {
            core::hint::spin_loop();
        }
    }
    #[cfg(not(feature = "bare-metal"))]
    {
        while host_microseconds().wrapping_sub(start_micros) < delay {
            core::hint::spin_loop();
        }
    }
}
