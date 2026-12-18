//! Module initialisation registry (port of `init.c` and the linker-section
//! based module init lists from `includes/openiboot.h`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::platforms::{
    active_platform, device_is_iphone_2g, device_is_iphone_3g, device_is_ipod_touch_1g,
    device_is_ipad_1g, Platform,
};
use crate::util;
use crate::alloc::sync::{Mutex, OnceLock};

pub type InitFn = fn();
pub type ExitFn = fn();

struct InitRegistry {
    boot: Vec<InitFn>,
    init: Vec<InitFn>,
    exit: Vec<ExitFn>,
    init_boot_done: bool,
    init_done: bool,
}

static REGISTRY: OnceLock<Mutex<InitRegistry>> = OnceLock::new();

fn registry() -> &'static Mutex<InitRegistry> {
    REGISTRY.get_or_init(|| {
        Mutex::new(InitRegistry {
            boot: Vec::new(),
            init: Vec::new(),
            exit: Vec::new(),
            init_boot_done: false,
            init_done: false,
        })
    })
}

/// Corresponds to `MODULE_INIT_BOOT(fn)`.
pub fn register_boot_init(f: InitFn) {
    let mut r = registry().lock().unwrap();
    if !r.boot.iter().any(|&x| x as usize == f as usize) {
        r.boot.push(f);
    }
}

/// Corresponds to `MODULE_INIT(fn)`.
pub fn register_init(f: InitFn) {
    let mut r = registry().lock().unwrap();
    if !r.init.iter().any(|&x| x as usize == f as usize) {
        r.init.push(f);
    }
}

/// Corresponds to `MODULE_EXIT(fn)`.
pub fn register_exit(f: ExitFn) {
    let mut r = registry().lock().unwrap();
    if !r.exit.iter().any(|&x| x as usize == f as usize) {
        r.exit.push(f);
    }
}

/// The original build produces two targets for each S5L8900 device:
/// `MenuEnv().OpenIBootTarget(...)` and
/// `InstallerEnv().OpenIBootTarget(...)`.  The two targets share all sources
/// except the `menu` vs `installer` module.
fn nor_cfi_boot_init() {
    let _ = crate::drivers::nor_cfi::nor_init();
}

fn nor_spi_boot_init() {
    let _ = crate::drivers::nor_spi::nor_init();
}

pub const fn installer_target() -> bool {
    cfg!(feature = "installer") && !cfg!(feature = "menu")
}

fn register_core_commands() {
    use crate::platforms::Platform;
    let platform = active_platform();

    // base_src command order from SConstruct: device, mtd, audiohw, actions,
    // commands, framebuffer, images, malloc, nvram, syscfg. HFS is linked
    // after platform sources and is registered separately below.
    crate::device::register_commands();
    crate::mtd::register_commands();
    // S5L8720 builds with audiohw.c commented out and only links
    // audiohw-null.c, which contains no commands or module hooks.
    if platform != Platform::S5l8720 {
        crate::audiohw::register_commands();
    }
    crate::actions::register_commands();
    crate::commands::register_builtin_commands();
    crate::framebuffer::register_commands();
    crate::images::register_commands();
    crate::memory::register_commands();
    crate::nvram::register_commands();
    crate::syscfg::register_commands();
}

/// HFS is linked after the platform sources and before device-local sources
/// and modules; register its commands at that point in the linker order.
fn register_hfs_commands() {
    crate::hfs::fs::register_commands();
}

fn register_base_boot_and_init_modules() {
    let platform = active_platform();
    // base_src has audiohw.c before actions.c.  S5L8720 omits audiohw.c
    // (audiohw-null.c has no module hooks).
    if platform != Platform::S5l8720 {
        register_boot_init(crate::audiohw::audiohw_init);
        register_init(crate::audiohw::audiohw_postinit);
    }
    register_boot_init(crate::actions::setup_init);
}

fn register_s5l8900_platform_commands() {
    use crate::platforms::s5l8900 as p;

    // Platform source order from plat-s5l8900/SConscript.
    p::accel::register_commands();
    p::aes::register_commands();
    p::clock::register_commands();
    p::dma::register_commands();
    p::gpio::register_commands();
    p::i2c::register_commands();
    p::lcd::register_commands();
    p::nand::register_commands();
    p::ftl::register_commands();
    p::pmu::register_commands();
    p::sdio::register_commands();
    p::wdt::register_commands();
    p::wlan::register_commands();
}

fn register_s5l8900_device_commands() {
    use crate::platforms::s5l8900 as p;

    if device_is_iphone_2g() {
        p::als_tsl2561::register_commands();
        p::multitouch_z1::register_commands();
        p::vibrator_2g::register_commands();
        crate::drivers::radio_pmb8876::register_commands();
        crate::drivers::nor_cfi::register_commands();
    } else if device_is_iphone_3g() {
        p::multitouch_z2::register_commands();
        p::vibrator_3g::register_commands();
        crate::drivers::radio_pmb8878::register_commands();
        crate::drivers::nor_spi::register_commands();
    } else if device_is_ipod_touch_1g() {
        p::piezo::register_commands();
        p::multitouch_z2::register_commands();
        crate::drivers::nor_cfi::register_commands();
    }

    // Only InstallerEnv targets link the installer module; it is appended
    // after the device modules.
    if installer_target() {
        crate::drivers::installer::register_commands();
    }
}

fn register_platform_s5l8900() {
    use crate::platforms::s5l8900 as p;
    let iphone2g = device_is_iphone_2g();
    let iphone3g = device_is_iphone_3g();
    let ipod1g = device_is_ipod_touch_1g();

    // Platform sources: s5l8900.c, accel, ..., pmu (boot), ..., wlan.
    register_boot_init(p::pmu::pmu_init_boot);
    register_init(p::accel::accel_init);
    register_init(p::nand::nand_init);
    register_init(p::ftl::ftl_init);
    register_init(p::pmu::pmu_init);
    register_init(p::sdio::sdio_init);
    register_init(p::wlan::wlan_init);

    // Device-local sources (before modules in the link order).
    if iphone2g || iphone3g {
        register_init(p::camera::camera_init);
    }
    if iphone2g {
        register_init(p::als_tsl2561::als_init);
    }

    // Modules: platform modules (acm, usb-synopsys) then device modules
    // (radio-pmb8876/pmb8878, nor-cfi/nor-spi).
    register_init(crate::drivers::acm::acm_start);
    if iphone2g {
        register_init(crate::drivers::radio_pmb8876::radio_init);
        register_boot_init(nor_cfi_boot_init);
    } else if iphone3g {
        register_init(crate::drivers::radio_pmb8878::radio_init);
        register_boot_init(nor_spi_boot_init);
    } else if ipod1g {
        register_boot_init(nor_cfi_boot_init);
    }

    // Target module (MenuEnv or InstallerEnv).
    if installer_target() {
        register_boot_init(crate::drivers::installer::installer_init);
    } else {
        register_boot_init(crate::drivers::menu::menu_init_boot);
    }

    register_s5l8900_platform_commands();
    register_hfs_commands();
    register_s5l8900_device_commands();
}

fn register_platform_s5l8720() {
    use crate::platforms::s5l8720 as p;

    // Platform sources: pmu.c provides MODULE_INIT_BOOT(pmu_init_boot) and
    // MODULE_INIT(pmu_init); accel_init is in init; modules follow.
    register_boot_init(p::pmu::pmu_init_boot);
    register_init(p::accel::accel_init);
    register_init(p::pmu::pmu_init);
    register_init(crate::drivers::acm::acm_start);
    register_boot_init(nor_spi_boot_init);

    // Platform source command order.
    p::accel::register_commands();
    p::aes::register_commands();
    p::clcd::register_commands();
    p::clock::register_commands();
    p::dma::register_commands();
    p::gpio::register_commands();
    p::i2c::register_commands();
    p::pmu::register_commands();
    p::spi::register_commands();
    p::wdt::register_commands();
    register_hfs_commands();
    // Device-local audiohw-null has no commands; module order follows.
    crate::drivers::nor_spi::register_commands();
}

fn register_platform_s5l8920() {
    use crate::platforms::s5l8920 as p;

    // Platform sources: clcd.c (display_module_init), h2fmi.c (h2fmi_init).
    register_init(p::clcd::display_module_init);
    register_init(p::h2fmi::h2fmi_init);

    // Modules: acm, nor-spi (boot), vfl, ftl, then device radio-pmb8878.
    register_init(crate::drivers::acm::acm_start);
    register_init(crate::drivers::radio_pmb8878::radio_init);
    register_boot_init(nor_spi_boot_init);

    // Platform source command order.
    p::aes::register_commands();
    p::clock::register_commands();
    p::gpio::register_commands();
    p::cdma::register_commands();
    p::h2fmi::register_commands();
    register_hfs_commands();
    // Device-local audiohw-null has no commands. Platform modules are linked
    // before the device radio module.
    crate::drivers::nor_spi::register_commands();
    crate::drivers::radio_pmb8878::register_commands();
}

fn register_platform_a4() {
    // Platform module hooks.  plat-a4/SConscript adds acm, usb-synopsys,
    // vfl-vfl, vfl-vsvfl and ftl-yaftl.  The device SConscripts add accel.c
    // for iPhone4/iPad1G/iPodTouch4G, mcu.c for aTV2G, nor-spi for iPad1G and
    // radio-xgold618 for iPhone4.
    register_boot_init(crate::platforms::a4::pmu::pmu_init_boot);
    register_init(crate::platforms::a4::pmu::pmu_init);
    register_init(crate::platforms::a4::h2fmi::h2fmi_init);
    if crate::platforms::device_is_iphone4()
        || crate::platforms::device_is_ipad_1g()
        || crate::platforms::device_is_ipod_touch_4g()
    {
        register_init(crate::platforms::a4::accel::accel_init);
    }
    register_init(crate::drivers::acm::acm_start);
    if device_is_ipad_1g() {
        register_boot_init(nor_spi_boot_init);
    }
    if crate::platforms::device_is_iphone4() {
        register_init(crate::drivers::radio_xgold618::radio_init);
    }
    crate::platforms::a4::a4::register_platform_commands();
    register_hfs_commands();
    crate::platforms::a4::a4::register_device_commands();
}

/// Register the core module entry points normally picked up from linker
/// sections. Called lazily at startup; safe to call repeatedly.
pub fn register_default_modules() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        register_core_commands();
        register_base_boot_and_init_modules();

        match active_platform() {
            Platform::S5l8900 => register_platform_s5l8900(),
            Platform::S5l8720 => register_platform_s5l8720(),
            Platform::S5l8920 => register_platform_s5l8920(),
            Platform::A4 => register_platform_a4(),
        }
    });
}

pub fn init_setup() {
    register_default_modules();
    let mut r = registry().lock().unwrap();
    r.init_boot_done = false;
    r.init_done = false;
}

pub fn init_boot_modules() {
    register_default_modules();
    let fns = {
        let mut r = registry().lock().unwrap();
        if r.init_boot_done {
            return;
        }
        r.init_boot_done = true;
        util::buffer_printf("init: Initializing boot modules.\n");
        r.boot.clone()
    };
    for f in fns {
        f();
    }
}

pub fn init_modules() {
    register_default_modules();
    let fns = {
        let mut r = registry().lock().unwrap();
        if r.init_done {
            return;
        }
        r.init_done = true;
        util::buffer_printf("init: Initializing modules.\n");
        r.init.clone()
    };
    for f in fns {
        f();
    }
}

pub fn exit_modules() {
    let fns = {
        let r = registry().lock().unwrap();
        util::buffer_printf("init: Shutting down modules.\n");
        r.exit.clone()
    };
    for f in fns.into_iter().rev() {
        f();
    }
}
