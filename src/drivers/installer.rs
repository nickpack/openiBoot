//! Installer splash screen and progress-bar command (port of
//! `installer/installer.c`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::commands::{self, CommandRoutine, OpibCommand};
use crate::error::{EINVAL, SUCCESS};
use crate::framebuffer::{
    framebuffer_clear, framebuffer_draw_image, framebuffer_draw_image_clip, framebuffer_fill_rect,
    framebuffer_height, framebuffer_load_image, framebuffer_setdisplaytext, framebuffer_width,
};
use crate::util;
use crate::alloc::sync::{Mutex, OnceLock};

const INSTALLER_LOGO_PNG: &[u8] = include_bytes!("../../assets/installer/installerLogo.png");
const INSTALLER_BAR_EMPTY_PNG: &[u8] =
    include_bytes!("../../assets/installer/installerBarEmpty.png");
const INSTALLER_BAR_FULL_PNG: &[u8] =
    include_bytes!("../../assets/installer/installerBarFull.png");

struct BarImage {
    pixels: Vec<u32>,
    width: i32,
    height: i32,
}

impl BarImage {
    fn load(data: &[u8]) -> Option<Self> {
        framebuffer_load_image(data).map(|(pixels, width, height)| BarImage {
            pixels,
            width,
            height,
        })
    }
}

fn empty_bar() -> &'static Mutex<Option<BarImage>> {
    static CACHE: OnceLock<Mutex<Option<BarImage>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BarImage::load(INSTALLER_BAR_EMPTY_PNG)))
}

fn full_bar() -> &'static Mutex<Option<BarImage>> {
    static CACHE: OnceLock<Mutex<Option<BarImage>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BarImage::load(INSTALLER_BAR_FULL_PNG)))
}

/// Port of `installer_init`: draw the installer logo centred on screen.
pub fn installer_init() {
    framebuffer_setdisplaytext(0);
    framebuffer_clear();
    if let Some((pixels, w, h)) = framebuffer_load_image(INSTALLER_LOGO_PNG) {
        let x = (framebuffer_width() - w) / 2;
        let y = (framebuffer_height() - h) / 3;
        framebuffer_draw_image(&pixels, x, y, w, h);
    } else {
        framebuffer_setdisplaytext(1);
        util::buffer_printf("Failed to load image...\n");
    }
}

/// Port of `cmd_progress(int argc, char **argv)`.
pub fn cmd_progress(argv: &[String]) -> u32 {
    if argv.len() != 2 {
        util::buffer_printf(&format!("Usage: {} <percentage>\n", argv.first().map(|s| s.as_str()).unwrap_or("progress")));
        return EINVAL;
    }

    let percent = util::parse_number_u32(&argv[1]) as i32;

    let mut empty_guard = empty_bar().lock().unwrap();
    if empty_guard.is_none() {
        *empty_guard = BarImage::load(INSTALLER_BAR_EMPTY_PNG);
    }
    let mut full_guard = full_bar().lock().unwrap();
    if full_guard.is_none() {
        *full_guard = BarImage::load(INSTALLER_BAR_FULL_PNG);
    }
    let empty = match empty_guard.as_ref() {
        Some(b) => b,
        None => return EINVAL,
    };
    let full = match full_guard.as_ref() {
        Some(b) => b,
        None => return EINVAL,
    };

    let x = (framebuffer_width() - empty.width) / 2;
    let y = 2 * ((framebuffer_height() - empty.height) / 3);
    let w = (percent * full.width) / 100;

    if percent < 0 {
        framebuffer_fill_rect(0, x, y, empty.width, empty.height);
    } else if percent > 100 {
        let mut left = ((percent - 100) % 120) - 20;
        let mut right = left + 20;
        if left < 0 {
            left = 0;
        }
        if right > 100 {
            right = 100;
        }
        left = (left * full.width) / 100;
        right = (right * full.width) / 100;

        if right < 100 {
            framebuffer_draw_image(&empty.pixels, x, y, empty.width, empty.height);
        }
        framebuffer_draw_image_clip(
            &full.pixels,
            x,
            y,
            full.width,
            full.height,
            right,
            full.height,
        );
        if left > 0 {
            framebuffer_draw_image_clip(
                &empty.pixels,
                x,
                y,
                empty.width,
                empty.height,
                left,
                empty.height,
            );
        }
    } else {
        framebuffer_draw_image(&empty.pixels, x, y, empty.width, empty.height);
        framebuffer_draw_image_clip(
            &full.pixels,
            x,
            y,
            full.width,
            full.height,
            w,
            full.height,
        );
    }
    SUCCESS
}

fn progress_command(argv: &[String]) -> u32 {
    cmd_progress(argv)
}

/// Register the `progress` command.  Safe to call repeatedly.
pub fn register_commands() {
    let routine: CommandRoutine = progress_command;
    commands::register_command(OpibCommand {
        name: "progress",
        description: "Set the install progress.",
        routine,
    });
}

/// Module entry point equivalent to `MODULE_INIT_BOOT(installer_init)`.
pub fn module_init_boot() {
    installer_init();
}
