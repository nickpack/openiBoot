//! Port of `plat-s5l8900/s5l8900.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::{aes, clock, dma, event, gpio, i2c, interrupt, lcd, miu, mmu, power, spi, timer, uart, wdt};
use crate::arch_arm::arm;
use crate::platforms::types::OFF;

pub fn platform_init() {
    arm::arm_setup();
    let _ = mmu::mmu_setup();
    crate::tasks::tasks_setup();
    let _ = miu::miu_setup();
    let _ = power::power_setup();
    let _ = clock::clock_setup();
    let _ = interrupt::interrupt_setup();
    let _ = gpio::gpio_setup();
    let _ = timer::timer_setup();
    let _ = event::event_setup();
    let _ = wdt::wdt_setup();
    let _ = uart::uart_setup();
    let _ = i2c::i2c_setup();
    let _ = dma::dma_setup();
    let _ = spi::spi_setup();
    arm::leave_critical_section();
    clock::clock_set_sdiv(0);
    let _ = aes::aes_setup();
    let _ = lcd::lcd_setup();
    let _ = crate::framebuffer::framebuffer_setup();
    crate::audiohw::audiohw_init();
    crate::framebuffer::framebuffer_setdisplaytext(1);
    let _ = OFF;
}

pub fn platform_shutdown() {
    let _ = dma::dma_shutdown();
    wdt::wdt_disable();
    arm::arm_disable_caches();
    mmu::mmu_disable();
}

pub fn reboot() {
    crate::arch_arm::asmhelpers::reboot();
}
