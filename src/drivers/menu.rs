//! OpeniBoot boot menu (port of `menu/menu.c`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::actions::{self, BootEntry};
use crate::framebuffer::{
    self, framebuffer_clear, framebuffer_print_force, framebuffer_setcolors, framebuffer_setdisplaytext,
    framebuffer_setloc,
};
use crate::nvram;
use crate::util;
use crate::{
    scripting, tasks,
};
use crate::alloc::sync::{Mutex, OnceLock};

// Button identifiers follow each platform's `hardware/buttons.h`.
pub fn button_home() -> i32 {
    match crate::platforms::active_platform() {
        crate::platforms::Platform::S5l8900 => crate::platforms::s5l8900::registers::buttons_home() as i32,
        crate::platforms::Platform::S5l8720 => 0xC01,
        crate::platforms::Platform::S5l8920 | crate::platforms::Platform::A4 => 0,
    }
}

pub fn button_volup() -> i32 {
    match crate::platforms::active_platform() {
        crate::platforms::Platform::S5l8900 => crate::platforms::s5l8900::registers::buttons_volup() as i32,
        crate::platforms::Platform::S5l8720 => 0x902,
        crate::platforms::Platform::S5l8920 | crate::platforms::Platform::A4 => 2,
    }
}

pub fn button_voldown() -> i32 {
    match crate::platforms::active_platform() {
        crate::platforms::Platform::S5l8900 => crate::platforms::s5l8900::registers::buttons_voldown() as i32,
        crate::platforms::Platform::S5l8720 => 0xC00,
        crate::platforms::Platform::S5l8920 | crate::platforms::Platform::A4 => 3,
    }
}

pub fn button_hold() -> i32 {
    match crate::platforms::active_platform() {
        crate::platforms::Platform::S5l8900 => 0x1605,
        crate::platforms::Platform::S5l8720 => 0xC02,
        crate::platforms::Platform::S5l8920 | crate::platforms::Platform::A4 => 1,
    }
}

fn menu_task_slot() -> &'static Mutex<Option<Box<tasks::TaskDescriptor>>> {
    static TASK: OnceLock<Mutex<Option<Box<tasks::TaskDescriptor>>>> = OnceLock::new();
    TASK.get_or_init(|| Mutex::new(None))
}

/// Check whether a hardware button is currently pressed.
pub fn buttons_is_pushed(button: i32) -> bool {
    match crate::platforms::active_platform() {
        crate::platforms::Platform::S5l8900 => {
            crate::platforms::s5l8900::buttons::buttons_is_pushed(button) != 0
        }
        crate::platforms::Platform::S5l8720 => {
            crate::platforms::s5l8720::buttons::buttons_is_pushed(button) != 0
        }
        crate::platforms::Platform::S5l8920 => {
            crate::platforms::s5l8920::buttons::buttons_is_pushed(button) != 0
        }
        crate::platforms::Platform::A4 => {
            crate::platforms::a4::buttons::buttons_is_pushed(button) != 0
        }
    }
}

/// Port of `pmu_set_iboot_stage`; forwards to the active platform PMU.
pub fn pmu_set_iboot_stage(stage: u8) {
    crate::platforms::pmu_set_iboot_stage(stage);
}

fn entry_title(entry: &BootEntry) -> &str {
    entry.title.as_deref().unwrap_or("")
}

fn same_entry(a: &BootEntry, b: &BootEntry) -> bool {
    a.title.as_deref() == b.title.as_deref()
}

/// Draw the menu entries, selection highlight and version footer.
pub fn menu_draw() {
    framebuffer_clear();

    let root = actions::setup_root();
    let current = actions::setup_current();
    let entries = actions::setup_entries();

    let mut y = 0;
    for entry in &entries {
        if same_entry(entry, &current) {
            framebuffer_setcolors(framebuffer::COLOR_BLACK, framebuffer::COLOR_WHITE);
        } else {
            framebuffer_setcolors(framebuffer::COLOR_WHITE, framebuffer::COLOR_BLACK);
        }
        framebuffer_setloc(0, y);
        framebuffer_print_force(entry_title(entry));
        y += 1;
    }

    if same_entry(&root, &current) {
        framebuffer_setcolors(framebuffer::COLOR_BLACK, framebuffer::COLOR_WHITE);
    } else {
        framebuffer_setcolors(framebuffer::COLOR_WHITE, framebuffer::COLOR_BLACK);
    }
    framebuffer_setloc(0, y);
    framebuffer_print_force("Console");

    framebuffer_setloc(0, 47);
    framebuffer_setcolors(framebuffer::COLOR_WHITE, framebuffer::COLOR_BLACK);
    framebuffer_print_force(crate::OPENIBOOT_VERSION_STR);
}

fn menu_run(_arg: *mut u8) {
    let has_volume_buttons = !(crate::platforms::active_platform() == crate::platforms::Platform::S5l8900
        && crate::platforms::device_is_ipod_touch_1g());
    loop {
        if has_volume_buttons {
            if buttons_is_pushed(button_hold()) || !buttons_is_pushed(button_voldown()) {
                actions::setup_next();
                menu_draw();
                crate::platforms::udelay(200000);
            }

            if !buttons_is_pushed(button_volup()) {
                actions::setup_prev();
                menu_draw();
                crate::platforms::udelay(200000);
            }
        } else if buttons_is_pushed(button_hold()) {
            actions::setup_next();
            menu_draw();
            crate::platforms::udelay(200000);
        }

        if buttons_is_pushed(button_home()) {
            framebuffer_setdisplaytext(1);
            framebuffer_clear();

            if same_entry(&actions::setup_current(), &actions::setup_root())
            {
                crate::openiboot::openiboot_console();
            } else if crate::error::failed(actions::setup_boot()) {
                continue;
            }

            tasks::task_stop();
            return;
        }

        tasks::task_yield();
    }
}

/// Port of `menu_main`.
pub fn menu_main() {
    {
        let mut slot = menu_task_slot().lock().unwrap();
        *slot = Some(tasks::task_init("menu", tasks::TASK_DEFAULT_STACK_SIZE));
    }

    crate::init::init_modules();

    if scripting::script_run_file("(0)/boot/menu.lst") != 0 {
        util::buffer_printf("menu.lst NOT FOUND - Switching to console...\n");
        crate::openiboot::openiboot_console();
        return;
    }

    if let Some(s_temp_os) = nvram::nvram_getvar("opib-temp-os") {
        if !s_temp_os.is_empty() {
            nvram::nvram_setvar("opib-temp-os", "");
            nvram::nvram_save();
            actions::setup_title(&s_temp_os);
            let _ = actions::setup_boot();
        }
    }

    let def = actions::setup_default();
    actions::setup_entry(&def);

    pmu_set_iboot_stage(0);

    framebuffer_setdisplaytext(0);
    framebuffer_clear();
    menu_draw();

    if let Some(task) = menu_task_slot().lock().unwrap().as_mut() {
        let _ = tasks::task_start(task, menu_run, core::ptr::null_mut());
    }
}

/// Port of `menu_init_boot` (`MODULE_INIT_BOOT(menu_init_boot)`).
pub fn menu_init_boot() {
    framebuffer_clear();
    util::buffer_printf("Loading openiBoot...\n");
    crate::openiboot::set_openiboot_main(menu_main);
}
