//! OpeniBoot entry points (port of `openiboot.c`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::util;
use crate::alloc::sync::{Mutex, OnceLock};

static MAIN_FUNC: OnceLock<Mutex<Option<fn()>>> = OnceLock::new();

fn main_slot() -> &'static Mutex<Option<fn()>> {
    MAIN_FUNC.get_or_init(|| Mutex::new(None))
}

/// Equivalent to assigning the C global `OpenIBootMain`.
pub fn set_openiboot_main(f: fn()) {
    *main_slot().lock().unwrap() = Some(f);
}

pub fn openiboot_console() {
    crate::init::init_modules();
    util::buffer_printf(&format!(
        "  ___                   _ ____              _   \r\n \
 / _ \\ _ __   ___ _ __ (_) __ )  ___   ___ | |_ \r\n\
| | | | '_ \\ / _ \\ '_ \\| |  _ \\ / _ \\ / _ \\| __|\r\n\
| |_| | |_) |  __/ | | | | |_) | (_) | (_) | |_ \r\n\
 \\___/| .__/ \\___|_| |_|_|____/ \\___/ \\___/ \\__|\r\n\
      |_|                                       \r\n\r\n\
version: {}\r\n",
        crate::OPENIBOOT_VERSION_STR
    ));
    // DebugPrintf is compiled out unless DEBUG is defined.
}

pub fn openiboot_start() {
    crate::platforms::platform_init();
    crate::init::init_setup();
    set_openiboot_main(openiboot_console);
    crate::init::init_boot_modules();
    let main = *main_slot().lock().unwrap();
    if let Some(f) = main {
        f();
    }
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    crate::tasks::tasks_run();
}

pub fn openiboot_shutdown() {
    crate::init::exit_modules();
    crate::platforms::platform_shutdown();
}

/// C-compatible entry points expected by the bare-metal reset vector and
/// original callers of `openiboot.c`.
#[no_mangle]
pub extern "C" fn OpenIBootConsole() {
    openiboot_console();
}

#[no_mangle]
pub extern "C" fn OpenIBootStart() {
    openiboot_start();
}

#[no_mangle]
pub extern "C" fn OpenIBootShutdown() {
    openiboot_shutdown();
}
