//! Port of `plat-s5l8900/event.c`.
//!
//! Event list management is provided by the core crate and shared platform
//! implementation. This module owns the hardware timer setup.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;
use crate::platforms::types::ON;
use super::timer::{timer_init, timer_on_off, TIMERS, TICKS_PER_SEC};
use crate::platforms::event_impl;

pub use crate::event::Event;
pub use crate::event::EventHandler;

pub fn event_setup() -> i32 {
    let _ = crate::event::event_setup();
    unsafe {
        TIMERS[EVENT_TIMER].handler2 = Some(event_timer_handler);
    }
    let tick = TICKS_PER_SEC.load(core::sync::atomic::Ordering::Relaxed);
    timer_init(
        EVENT_TIMER as i32,
        tick / 100,
        0,
        0,
        0,
        false,
        false,
        false,
        false,
        true,
    );
    timer_on_off(EVENT_TIMER as i32, ON);
    0
}

fn event_timer_handler() {
    event_impl::event_timer_handler();
}

pub fn event_add(new_event: &mut Event, timeout: u64, handler: EventHandler, opaque: *mut u8) -> i32 {
    crate::event::event_add_with(new_event, timeout, handler, opaque, false, None)
}

pub fn event_readd(event: &mut Event, new_interval: u64) -> i32 {
    crate::event::event_readd_with(event, new_interval, |e, interval, handler, opaque| {
        event_add(e, interval, handler, opaque)
    })
}
