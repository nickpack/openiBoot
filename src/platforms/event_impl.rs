//! Shared platform event-timer implementation (port of `plat-*/event.c`).
//!
//! Every SoC has an `event.rs` module which installs the platform timer ISR and
//! initialises its hardware timer. The list handling itself lives in the core
//! crate (`crate::event`), so the ISR simply pumps due events here.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::event;

/// Platform timer ISR entry point: fire all events whose deadline has passed.
pub fn event_timer_handler() {
    let _ = event::event_poll(crate::platforms::timer_now_microseconds());
}

/// Pump the event queue at an explicit timestamp (used by platforms whose ISR
/// snapshots the clock before dispatching, matching the C implementation).
pub fn event_poll_at(now: u64) {
    let _ = event::event_poll(now);
}

/// Common setup sequence used by all SoC `event_setup` functions.
/// `set_handler` installs the timer callback, `configure` initialises the
/// event timer for 100 Hz and `start` enables it.
pub fn setup_event_timer<F, G, H>(
    set_handler: F,
    configure: G,
    start: H,
) -> i32
where
    F: FnOnce(fn()),
    G: FnOnce(u32, u32),
    H: FnOnce(),
{
    let _ = crate::event::event_setup();
    set_handler(event_timer_handler);
    configure(0, 0);
    start();
    0
}

/// Expose the core event API through the platform namespace as well.
pub use crate::event::{event_add, event_readd};
