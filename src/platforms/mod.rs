//! SoC/platform support ports of `plat-s5l8900`, `plat-s5l8720`,
//! `plat-s5l8920` and `plat-a4`.
//!
//! Every original C translation unit has a matching Rust module in the
//! corresponding `<soc>` directory. Register definitions live in
//! `registers.rs`/`platform.rs`, while low-level MMIO goes through the shared
//! [`mmio`] module which is host-safe (simulated) off ARM.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
pub mod a4;
pub mod event_impl;
pub mod mmio;
pub mod s5l8720;
pub mod s5l8900;
pub mod s5l8920;
pub mod timer_common;
pub mod types;

pub use types::*;

use core::sync::atomic::AtomicBool;

/// Shared flag used by platform init/LCD code to advertise that a framebuffer
/// has been configured.
pub static FRAMEBUFFER_HAS_INIT: AtomicBool = AtomicBool::new(false);

/// Unified interrupt handler table exported under the original C/assembly
/// symbol name. The largest platform (S5L8920/A4) has 0x80 entries; the other
/// SoCs use the first 0x40 entries. Each entry has the C layout
/// `{handler, token, useEdgeIC}` because `InterruptHandler` is `#[repr(C)]`.
#[no_mangle]
pub static mut InterruptHandlerTable: [InterruptHandler; 0x80] =
    [InterruptHandler { handler_addr: 0, token: 0, use_edge_ic: 0 }; 0x80];

pub use InterruptHandlerTable as INTERRUPT_HANDLER_TABLE;

/// Shared current framebuffer pointer matching the C global `CurFramebuffer`
/// (and the requested `CUR_FRAMEBUFFER` interface).
pub static mut CUR_FRAMEBUFFER: *mut u32 = core::ptr::null_mut();

/// Copy the C `CurFramebuffer` accessor semantics safely.
#[inline]
pub fn current_framebuffer() -> *mut u32 {
    unsafe { core::ptr::read_volatile(core::ptr::addr_of!(CUR_FRAMEBUFFER)) }
}

/// Update the shared current framebuffer pointer.
#[inline]
pub fn set_current_framebuffer(ptr: *mut u32) {
    unsafe {
        core::ptr::write_volatile(core::ptr::addr_of_mut!(CUR_FRAMEBUFFER), ptr);
    }
}

/// Active platform selected at compile time. When `OPENIBOOT_PLATFORM` is not
/// set, it is inferred from the selected device feature (defaulting to
/// `s5l8900`). Override with `OPENIBOOT_PLATFORM=s5l8900|s5l8720|s5l8920|a4`.
pub const ACTIVE_PLATFORM: Option<&str> = option_env!("OPENIBOOT_PLATFORM");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    S5l8900,
    S5l8720,
    S5l8920,
    A4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    IPhone2G,
    IPhone3G,
    IPodTouch1G,
    IPodTouch2G,
    IPhone3GS,
    IPhone4,
    IPad1G,
    ATV2G,
    IPodTouch4G,
}

pub const fn parse_platform_name(name: &str) -> Platform {
    let bytes = name.as_bytes();
    if bytes.len() == 2 && bytes[0] == b'a' && bytes[1] == b'4' {
        return Platform::A4;
    }
    if bytes.len() >= 7 && bytes[3] == b'8' && bytes[4] == b'9' && bytes[5] == b'2' {
        return Platform::S5l8920;
    }
    if bytes.len() >= 7 && bytes[3] == b'8' && bytes[4] == b'7' && bytes[5] == b'2' {
        return Platform::S5l8720;
    }
    Platform::S5l8900
}

pub const fn active_platform() -> Platform {
    match ACTIVE_PLATFORM {
        Some(v) => parse_platform_name(v),
        None => {
            if cfg!(feature = "iphone2g")
                || cfg!(feature = "iphone3g")
                || cfg!(feature = "ipod_touch_1g")
            {
                Platform::S5l8900
            } else if cfg!(feature = "ipod_touch_2g") {
                Platform::S5l8720
            } else if cfg!(feature = "iphone3gs") {
                Platform::S5l8920
            } else if cfg!(feature = "iphone4")
                || cfg!(feature = "ipad_1g")
                || cfg!(feature = "atv2g")
                || cfg!(feature = "ipod_touch_4g")
                || cfg!(feature = "a4")
            {
                Platform::A4
            } else {
                Platform::S5l8900
            }
        }
    }
}

/// Active device variant selected at compile time. Device-specific features
/// mirror the per-device SConscripts of the original build; if none is set the
/// default device for the active SoC is used.
pub const fn active_device() -> Device {
    if cfg!(feature = "iphone2g") {
        Device::IPhone2G
    } else if cfg!(feature = "iphone3g") {
        Device::IPhone3G
    } else if cfg!(feature = "ipod_touch_1g") {
        Device::IPodTouch1G
    } else if cfg!(feature = "ipod_touch_2g") {
        Device::IPodTouch2G
    } else if cfg!(feature = "iphone3gs") {
        Device::IPhone3GS
    } else if cfg!(feature = "iphone4") {
        Device::IPhone4
    } else if cfg!(feature = "ipad_1g") {
        Device::IPad1G
    } else if cfg!(feature = "atv2g") {
        Device::ATV2G
    } else if cfg!(feature = "ipod_touch_4g") {
        Device::IPodTouch4G
    } else {
        match active_platform() {
            Platform::S5l8900 => Device::IPhone2G,
            Platform::S5l8720 => Device::IPodTouch2G,
            Platform::S5l8920 => Device::IPhone3GS,
            Platform::A4 => Device::IPhone4,
        }
    }
}

pub const fn device_is_ipad_1g() -> bool {
    match active_device() {
        Device::IPad1G => true,
        _ => false,
    }
}

pub const fn device_is_iphone4() -> bool {
    match active_device() {
        Device::IPhone4 => true,
        _ => false,
    }
}

pub const fn device_is_atv_2g() -> bool {
    match active_device() {
        Device::ATV2G => true,
        _ => false,
    }
}

pub const fn device_is_ipod_touch_4g() -> bool {
    match active_device() {
        Device::IPodTouch4G => true,
        _ => false,
    }
}

pub const fn device_is_iphone_2g() -> bool {
    match active_device() {
        Device::IPhone2G => true,
        _ => false,
    }
}

pub const fn device_is_iphone_3g() -> bool {
    match active_device() {
        Device::IPhone3G => true,
        _ => false,
    }
}

pub const fn device_is_ipod_touch_1g() -> bool {
    match active_device() {
        Device::IPodTouch1G => true,
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Dispatch functions shared with the core crate.
// ---------------------------------------------------------------------------

pub fn timer_now_microseconds() -> u64 {
    match active_platform() {
        Platform::S5l8900 => s5l8900::timer::timer_get_system_microtime(),
        Platform::S5l8720 => s5l8720::timer::timer_get_system_microtime(),
        Platform::S5l8920 => s5l8920::timer::timer_get_system_microtime(),
        Platform::A4 => a4::timer::timer_get_system_microtime(),
    }
}

pub fn has_elapsed(start_time: u64, elapsed_time: u64) -> i32 {
    match active_platform() {
        Platform::S5l8900 => s5l8900::timer::has_elapsed(start_time, elapsed_time),
        Platform::S5l8720 => s5l8720::timer::has_elapsed(start_time, elapsed_time),
        Platform::S5l8920 => s5l8920::timer::has_elapsed(start_time, elapsed_time),
        Platform::A4 => a4::timer::has_elapsed(start_time, elapsed_time),
    }
}

/// Dispatch `event_add` / `event_readd` to the active platform, matching the
/// per-SoC `event.c` implementations which arm the hardware timer on A4 and
/// S5L8920.
pub fn event_add(
    new_event: &mut crate::event::Event,
    timeout: u64,
    handler: crate::event::EventHandler,
    opaque: *mut u8,
) -> i32 {
    match active_platform() {
        Platform::S5l8900 => s5l8900::event::event_add(new_event, timeout, handler, opaque),
        Platform::S5l8720 => s5l8720::event::event_add(new_event, timeout, handler, opaque),
        Platform::S5l8920 => s5l8920::event::event_add(new_event, timeout, handler, opaque),
        Platform::A4 => a4::event::event_add(new_event, timeout, handler, opaque),
    }
}

pub fn event_readd(event: &mut crate::event::Event, new_interval: u64) -> i32 {
    match active_platform() {
        Platform::S5l8900 => s5l8900::event::event_readd(event, new_interval),
        Platform::S5l8720 => s5l8720::event::event_readd(event, new_interval),
        Platform::S5l8920 => s5l8920::event::event_readd(event, new_interval),
        Platform::A4 => a4::event::event_readd(event, new_interval),
    }
}

pub fn framebuffer_dimensions() -> Option<(u32, u32)> {
    match active_platform() {
        Platform::S5l8900 => s5l8900::lcd::framebuffer_dimensions(),
        Platform::S5l8720 => s5l8720::clcd::framebuffer_dimensions(),
        Platform::S5l8920 => s5l8920::clcd::framebuffer_dimensions(),
        Platform::A4 => a4::clcd::framebuffer_dimensions(),
    }
}

pub fn lcd_fill(color: u32) {
    match active_platform() {
        Platform::S5l8900 => s5l8900::lcd::lcd_fill(color),
        Platform::S5l8720 => s5l8720::clcd::lcd_fill(color),
        Platform::S5l8920 => s5l8920::clcd::lcd_fill(color),
        Platform::A4 => a4::clcd::lcd_fill(color),
    }
}

pub fn platform_init() {
    match active_platform() {
        Platform::S5l8900 => s5l8900::s5l8900::platform_init(),
        Platform::S5l8720 => s5l8720::s5l8720::platform_init(),
        Platform::S5l8920 => s5l8920::s5l8920::platform_init(),
        Platform::A4 => a4::a4::platform_init(),
    }
}

pub fn platform_shutdown() {
    match active_platform() {
        Platform::S5l8900 => s5l8900::s5l8900::platform_shutdown(),
        Platform::S5l8720 => s5l8720::s5l8720::platform_shutdown(),
        Platform::S5l8920 => s5l8920::s5l8920::platform_shutdown(),
        Platform::A4 => a4::a4::platform_shutdown(),
    }
}

pub fn reboot() {
    match active_platform() {
        Platform::S5l8900 => s5l8900::s5l8900::reboot(),
        Platform::S5l8720 => s5l8720::s5l8720::reboot(),
        Platform::S5l8920 => s5l8920::s5l8920::reboot(),
        Platform::A4 => a4::a4::reboot(),
    }
}

/// Shared `udelay` dispatch for code which does not have a SoC module in scope.
pub fn udelay(delay: u64) {
    match active_platform() {
        Platform::S5l8900 => s5l8900::timer::udelay(delay),
        Platform::S5l8720 => s5l8720::timer::udelay(delay),
        Platform::S5l8920 => s5l8920::timer::udelay(delay),
        Platform::A4 => a4::timer::udelay(delay),
    }
}

/// Disable the watchdog (host fallback when no platform module is linked).
pub fn wdt_disable() {
    match active_platform() {
        Platform::S5l8900 => s5l8900::wdt::wdt_disable(),
        Platform::S5l8720 => s5l8720::wdt::wdt_disable(),
        Platform::S5l8920 => s5l8920::wdt::wdt_disable(),
        Platform::A4 => a4::wdt::wdt_disable(),
    }
}

/// Disable the MMU.
pub fn mmu_disable() {
    match active_platform() {
        Platform::S5l8900 => s5l8900::mmu::mmu_disable(),
        Platform::S5l8720 => s5l8720::mmu::mmu_disable(),
        Platform::S5l8920 => s5l8920::mmu::mmu_disable(),
        Platform::A4 => a4::mmu::mmu_disable(),
    }
}

/// Notify the PMU of the current iBoot-compatible boot stage.
pub fn pmu_set_iboot_stage(stage: u8) {
    match active_platform() {
        Platform::S5l8900 => s5l8900::pmu::pmu_set_iboot_stage(stage),
        Platform::S5l8720 => s5l8720::pmu::pmu_set_iboot_stage(stage),
        Platform::S5l8920 => s5l8920::pmu::pmu_set_iboot_stage(stage),
        Platform::A4 => a4::pmu::pmu_set_iboot_stage(stage),
    }
}
