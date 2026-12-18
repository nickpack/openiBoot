//! Port of `plat-s5l8720/s5l8720.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::{aes, clcd, clock, dma, event, gpio, i2c, interrupt, miu, mmu, power, spi, timer, uart, wdt};
use super::platform::{BUTTONS_HOLD, BUTTONS_VOLUP};
use crate::arch_arm::arm;
use crate::images;
use crate::tasks::{self, TaskDescriptor, TASK_DEFAULT_STACK_SIZE};
use core::sync::atomic::{AtomicBool, Ordering};
use crate::alloc::sync::{Mutex, OnceLock};

fn load_iboot() {
    crate::framebuffer::framebuffer_clear();
    crate::util::buffer_printf("Loading iBoot...\r\n");
    let mut image = images::images_get(crate::fourcc_str("ibox"));
    if image.is_none() {
        crate::util::buffer_printf("using ibot\r\n");
        image = images::images_get(crate::fourcc_str("ibot"));
        if image.is_none() {
            crate::util::buffer_printf("no usable iboot image\r\n");
        }
    } else {
        crate::util::buffer_printf("using ibox\r\n");
    }
    if let Some(img) = image {
        if let Some(data) = images::images_read(&img) {
            crate::actions::chainload(data.as_ptr() as u32);
        }
    }
}

static BUTTON_PRESSED: AtomicBool = AtomicBool::new(false);
static MESSAGE_SHOWN: AtomicBool = AtomicBool::new(false);
static IBOOT_LOADER_TASK: OnceLock<Mutex<Option<Box<TaskDescriptor>>>> = OnceLock::new();

fn iboot_loader_task_slot() -> &'static Mutex<Option<Box<TaskDescriptor>>> {
    IBOOT_LOADER_TASK.get_or_init(|| Mutex::new(None))
}

fn iboot_loader_run(_arg: *mut u8) {
    let start_time = timer::timer_get_system_microtime();
    let count_time = 10i32;
    let mut count = 0i32;
    loop {
        if gpio::gpio_pin_state(BUTTONS_VOLUP as i32) == 0
            || (count == count_time && !BUTTON_PRESSED.load(Ordering::Relaxed))
        {
            load_iboot();
            tasks::task_stop();
            return;
        }
        if gpio::gpio_pin_state(BUTTONS_HOLD as i32) != 0
            && !BUTTON_PRESSED.load(Ordering::Relaxed)
        {
            BUTTON_PRESSED.store(true, Ordering::Relaxed);
            crate::util::buffer_printf("Automatic booting cancelled\r\n");
        }
        if timer::has_elapsed(start_time, 2 * 1000 * 1000) != 0
            && !MESSAGE_SHOWN.load(Ordering::Relaxed)
        {
            crate::util::buffer_printf("===================\r\n");
            crate::util::buffer_printf("Welcome to the 2g touch experimental openiBoot!\r\n");
            crate::util::buffer_printf("iBoot will be automatically loaded after 10 seconds\r\n");
            crate::util::buffer_printf("Press the power button to cancel automatic booting\r\n");
            crate::util::buffer_printf("Press the volume up button to load ios\r\n");
            crate::util::buffer_printf("===================\r\n");
            crate::util::buffer_printf("\r\n\r\n\r\n");
            MESSAGE_SHOWN.store(true, Ordering::Relaxed);
        }
        if timer::has_elapsed(start_time, count as u64 * 1000 * 1000) != 0
            && !BUTTON_PRESSED.load(Ordering::Relaxed)
        {
            count += 1;
            if count >= 2 {
                crate::util::buffer_printf(&format!(
                    "{} seconds until automatic boot\r\n",
                    count_time - count
                ));
            }
        }
        tasks::task_yield();
    }
}

pub fn platform_init() {
    let _ = arm::arm_setup();
    mmu::mmu_setup();
    tasks::tasks_setup();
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
    let _ = aes::aes_setup();
    let _ = clcd::displaypipe_init();
    let _ = crate::framebuffer::framebuffer_setup();
    crate::framebuffer::framebuffer_setdisplaytext(1);
    clcd::lcd_set_backlight_level(186);

    // Start the experimental 2G-touch iBoot loader task.
    if let Ok(mut slot) = iboot_loader_task_slot().lock() {
        let mut task = tasks::task_init("iboot loader", TASK_DEFAULT_STACK_SIZE);
        let _ = tasks::task_start(task.as_mut(), iboot_loader_run, core::ptr::null_mut());
        *slot = Some(task);
    }
}

pub fn platform_shutdown() {
    dma::dma_shutdown();
    wdt::wdt_disable();
    arm::arm_disable_caches();
    mmu::mmu_disable();
}

pub fn reboot() {
    arm::reboot();
}
