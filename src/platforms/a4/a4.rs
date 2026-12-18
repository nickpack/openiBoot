//! Port of `plat-a4/a4.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::aes::aes_setup;
use super::cdma::dma_setup;
use super::clcd::{displaypipe_init, lcd_set_backlight_level};
use super::clock::clock_setup;
use super::event::event_setup;
use super::gpio::gpio_setup;
use super::i2c::i2c_setup;
use super::interrupt::interrupt_setup;
use super::miu::miu_setup;
use super::mmu::{mmu_disable, mmu_setup};
use super::pmu::{pmu_setup_gpio, pmu_setup_ldo};
use super::power::power_setup;
use super::spi::spi_setup;
use super::timer::timer_setup;
use super::uart::uart_setup;
use crate::arch_arm::arm::{
    arm_disable_caches, arm_setup, leave_critical_section,
};

pub fn platform_init() {
    let _ = arm_setup();
    let _ = mmu_setup();
    crate::tasks::tasks_setup();

    // Basic prerequisites for everything else
    let _ = miu_setup();
    let _ = power_setup();

    let _ = clock_setup();

    // Need interrupts for everything afterwards
    let _ = interrupt_setup();

    let _ = gpio_setup();

    // For scheduling/sleeping niceties
    let _ = timer_setup();
    let _ = event_setup();

    // Other devices
    let _ = uart_setup();
    let _ = i2c_setup();

    let _ = dma_setup();

    let _ = spi_setup();

    leave_critical_section();

    let _ = aes_setup();

    if displaypipe_init() == 0 {
        let _ = crate::framebuffer::framebuffer_setup();
        crate::framebuffer::framebuffer_setdisplaytext(1);
        lcd_set_backlight_level(1500);
    }

    let _ = pmu_setup_gpio(0, 1, 1);
    let _ = pmu_setup_ldo(10, 1800, 0, 1);
}

pub fn platform_shutdown() {
    //dma_shutdown();
    //wdt_disable();
    arm_disable_caches();
    mmu_disable();
}

pub fn reboot() {
    crate::arch_arm::asmhelpers::reboot();
}

/// Command-bearing A4 platform sources in `plat-a4/SConscript` link order.
pub fn register_platform_commands() {
    super::aes::register_commands();
    super::clock::register_commands();
    super::gpio::register_commands();
    super::clcd::register_commands();
    super::mmu::register_commands();
    super::pmu::register_commands();
    super::cdma::register_commands();
    super::h2fmi::register_commands();
    super::sdio::register_commands();
}

/// Device-local sources and per-device modules, registered after HFS.
pub fn register_device_commands() {
    use crate::platforms::{
        device_is_atv_2g, device_is_ipad_1g, device_is_iphone4, device_is_ipod_touch_4g,
    };

    if device_is_iphone4() || device_is_ipad_1g() || device_is_ipod_touch_4g() {
        super::accel::register_commands();
    }
    if device_is_atv_2g() {
        super::mcu::register_commands();
    }
    if device_is_ipad_1g() {
        crate::drivers::nor_spi::register_commands();
    }
    if device_is_iphone4() {
        crate::drivers::radio_xgold618::register_commands();
    }
}

/// Combined helper kept for callers that want the original combined order.
pub fn register_commands() {
    register_platform_commands();
    crate::hfs::fs::register_commands();
    register_device_commands();
}
