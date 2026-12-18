//! Port of `plat-s5l8920/event.c`.
//!
//! The sorted event list lives in the core crate; this module installs the
//! platform timer interrupt and forwards it to the shared event pump.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::interrupt::{interrupt_enable, interrupt_install};
use super::platform::*;
use super::timer::{timer_get_system_microtime, RTC_HAS_INIT, TICKS_PER_SEC};
use crate::platforms::event_impl;
use crate::platforms::mmio::write_reg;
use core::sync::atomic::Ordering;

pub use crate::event::{Event, EventHandler};

fn arm_timer_timeout(microseconds: u64) {
    let ticks_per_us = TICKS_PER_SEC.load(Ordering::Relaxed) as u64 / 1_000_000;
    let ticks = microseconds.wrapping_mul(ticks_per_us);
    let value = if ticks > u32::MAX as u64 { u32::MAX } else { ticks as u32 };
    unsafe {
        write_reg(0, TIMER_REGISTER, value);
        write_reg(0, TIMER_REGISTER_TICK, TIMER_STATE_START);
    }
}

fn event_timer_handler(token: u32) {
    let _ = token;
    unsafe { write_reg(0, TIMER_REGISTER_TICK, TIMER_STATE_MANUALUPDATE) };
    let now = timer_get_system_microtime();
    event_impl::event_poll_at(now);
    if let Some(deadline) = crate::event::next_deadline() {
        let timeout = deadline.saturating_sub(now);
        arm_timer_timeout(timeout);
    }
}

pub fn event_setup() -> i32 {
    unsafe { RTC_HAS_INIT = true; }
    let _ = crate::event::event_setup();
    unsafe {
        write_reg(0, TIMER_REGISTER_TICK, TIMER_STATE_MANUALUPDATE);
    }
    interrupt_install(TIMER_IRQ as i32, event_timer_handler, 0);
    interrupt_enable(TIMER_IRQ as i32);
    0
}

pub fn event_add(new_event: &mut Event, timeout: u64, handler: EventHandler, opaque: *mut u8) -> i32 {
    let mut arm = |timeout: u64| arm_timer_timeout(timeout);
    crate::event::event_add_with(
        new_event,
        timeout,
        handler,
        opaque,
        true,
        Some(&mut arm),
    )
}

pub fn event_readd(event: &mut Event, new_interval: u64) -> i32 {
    crate::event::event_readd_with(event, new_interval, |e, interval, handler, opaque| {
        event_add(e, interval, handler, opaque)
    })
}
