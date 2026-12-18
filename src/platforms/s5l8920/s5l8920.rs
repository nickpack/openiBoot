//! Port of `plat-s5l8920/s5l8920.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::aes::aes_setup;
use super::clock::clock_setup;
use super::cdma::dma_setup;
use super::event::event_setup;
use super::gpio::gpio_setup;
use super::i2c::i2c_setup;
use super::interrupt::interrupt_setup;
use super::miu::miu_setup;
use super::mmu::{mmu_disable, mmu_setup};
use super::power::power_setup;
use super::spi::spi_setup;
use super::timer::timer_setup;
use super::uart::uart_setup;
use crate::arch_arm::arm::{arm_disable_caches, arm_setup, leave_critical_section};

pub fn platform_init() {
    let _ = arm_setup();
    let _ = mmu_setup();
    crate::tasks::tasks_setup();
    let _ = miu_setup();
    let _ = power_setup();
    let _ = clock_setup();
    let _ = interrupt_setup();
    let _ = gpio_setup();
    let _ = timer_setup();
    let _ = event_setup();
    let _ = dma_setup();
    let _ = uart_setup();
    let _ = i2c_setup();
    let _ = spi_setup();
    leave_critical_section();
    let _ = aes_setup();
}

pub fn platform_shutdown() {
    arm_disable_caches();
    mmu_disable();
}

pub fn reboot() {
    crate::arch_arm::asmhelpers::reboot();
}
