//! Port of `plat-a4/event.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::TicksPerSec;
use super::interrupt::{interrupt_enable, interrupt_install};
use super::platform::*;
use super::timer::{timer_get_system_microtime, RTC_HAS_INIT};
use crate::platforms::event_impl;
use crate::platforms::mmio::write_reg;

pub use crate::event::{Event, EventHandler};

fn us_to_ticks(timeout_us: u64) -> u32 {
    let tps = unsafe { TicksPerSec } as u64;
    let ticks = timeout_us.wrapping_mul(tps / 1_000_000);
    if ticks > u32::MAX as u64 {
        u32::MAX
    } else {
        ticks as u32
    }
}

fn arm_timer_timeout(timeout_us: u64) {
    let time = us_to_ticks(timeout_us);
    unsafe {
        write_reg(0, TIMER_REGISTER, time);
        write_reg(0, TIMER_REGISTER_TICK, TIMER_STATE_START);
    }
}

fn event_timer_handler(_token: u32) {
    unsafe {
        write_reg(0, TIMER_REGISTER_TICK, TIMER_STATE_MANUALUPDATE);
    }

    let cur_time = timer_get_system_microtime();
    event_impl::event_poll_at(cur_time);
    if let Some(deadline) = crate::event::next_deadline() {
        if deadline > cur_time {
            arm_timer_timeout(deadline - cur_time);
        }
    }
}

pub fn event_setup() -> i32 {
    unsafe {
        RTC_HAS_INIT = true;
    }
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

pub fn register_commands() {}
