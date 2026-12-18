//! Port of `plat-s5l8900/wdt.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::clock_get_frequency;
use super::event::{event_add, event_readd};
use super::platform::*;
use crate::arch_arm::arm;
use crate::event::Event;
use crate::platforms::mmio::write_reg;
use crate::platforms::types::FrequencyBase;
use core::sync::atomic::{AtomicBool, AtomicI32, Ordering};

const PRESCALE: u32 = 15;
const CLOCK_CS: u32 = 4;
const CLOCK_DIV: u32 = 2048;

static COUNT: AtomicI32 = AtomicI32::new(0);
static PERIOD: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static WDT_ENABLED: AtomicBool = AtomicBool::new(false);
static WDT_DISABLED: AtomicBool = AtomicBool::new(false);
static WDT_INIT: AtomicBool = AtomicBool::new(false);
static mut WDT_EVENT: Event = Event::new();

fn wdt_handler(_event: &mut Event, _opaque: *mut u8) {
    arm::enter_critical_section();
    if WDT_ENABLED.load(Ordering::Relaxed) {
        unsafe {
            write_reg(
                WDT_CTRL,
                0,
                WDT_CLR
                    | WDT_ENABLE
                    | ((PRESCALE & WDT_PRE_MASK) << WDT_PRE_SHIFT)
                    | ((CLOCK_CS & WDT_CS_MASK) << WDT_CS_SHIFT),
            );
        }
        unsafe {
            event_readd(&mut *core::ptr::addr_of_mut!(WDT_EVENT), PERIOD.load(Ordering::Relaxed));
        }
        COUNT.fetch_add(1, Ordering::Relaxed);
    } else {
        wdt_disable();
        WDT_DISABLED.store(true, Ordering::Relaxed);
    }
    arm::leave_critical_section();
}

pub fn wdt_setup() -> i32 {
    WDT_INIT.store(true, Ordering::Relaxed);
    WDT_DISABLED.store(true, Ordering::Relaxed);
    WDT_ENABLED.store(false, Ordering::Relaxed);
    wdt_enable();
    0
}

pub fn wdt_enable() {
    // The original contains an unconditional return here: watchdog remains off.
    return;
    #[allow(unreachable_code)]
    {
        if !WDT_INIT.load(Ordering::Relaxed) {
            return;
        }
        arm::enter_critical_section();
        if WDT_DISABLED.load(Ordering::Relaxed) {
            let freq = clock_get_frequency(FrequencyBase::Peripheral) as u64;
            if freq != 0 {
                let period = 1_000_000u64 * 2048 / freq * (PRESCALE as u64 + 1) * CLOCK_DIV as u64 / 4;
                PERIOD.store(period, Ordering::Relaxed);
                COUNT.store(0, Ordering::Relaxed);
                unsafe {
                    event_add(&mut *core::ptr::addr_of_mut!(WDT_EVENT), period, wdt_handler, core::ptr::null_mut());
                }
                unsafe {
                    write_reg(
                        WDT_CTRL,
                        0,
                        WDT_CLR
                            | WDT_ENABLE
                            | ((PRESCALE & WDT_PRE_MASK) << WDT_PRE_SHIFT)
                            | ((CLOCK_CS & WDT_CS_MASK) << WDT_CS_SHIFT),
                    );
                }
            }
        }
        WDT_ENABLED.store(true, Ordering::Relaxed);
        arm::leave_critical_section();
    }
}

pub fn wdt_disable() {
    if !WDT_INIT.load(Ordering::Relaxed) {
        return;
    }
    arm::enter_critical_section();
    if WDT_ENABLED.load(Ordering::Relaxed) {
        unsafe { write_reg(WDT_CTRL, 0, WDT_CLR | WDT_DIS) };
        WDT_ENABLED.store(false, Ordering::Relaxed);
    }
    arm::leave_critical_section();
}

pub fn wdt_counter() -> i32 {
    COUNT.load(Ordering::Relaxed)
}

pub fn register_commands() {
    fn cmd_wdt(_argv: &[String]) -> u32 {
        crate::util::buffer_printf(&format!("counter: {}\r\n", wdt_counter()));
        0
    }
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "wdt",
        description: "display the current wdt stats",
        routine: cmd_wdt,
    });
}
