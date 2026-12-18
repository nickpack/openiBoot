//! Boot actions: chainloading, Linux ATAGs and boot entries (port of
//! `actions.c` / `actions.h`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::arch_arm::arm;
use crate::commands::{self, OpibCommand, RECEIVED_FILE_SIZE};
use crate::error::*;
use crate::images;
use crate::scripting;
use crate::syscfg;
use crate::util;
use core::sync::atomic::Ordering;
use crate::alloc::sync::{Mutex, OnceLock};

pub const MACH_APPLE_IPHONE: u32 = 1506;
pub const MACH_ID: u32 = match crate::platforms::active_device() {
    crate::platforms::Device::IPhone2G => 3556,
    crate::platforms::Device::IPhone3G => 3557,
    crate::platforms::Device::IPodTouch1G => 3558,
    crate::platforms::Device::IPodTouch2G => MACH_APPLE_IPHONE,
    crate::platforms::Device::IPhone3GS => 3562,
    crate::platforms::Device::IPhone4 => 3563,
    crate::platforms::Device::IPad1G => 3593,
    crate::platforms::Device::ATV2G => 3594,
    crate::platforms::Device::IPodTouch4G => 3564,
};

pub const MEMORY_START: u32 = 0x0000_0000;
pub const RAM_START: u32 = 0x0000_0000;
pub const RAM_END: u32 = 0x0800_0000;
pub const INITRD_LOAD: u32 = RAM_START + 0x0800_0000;

pub const ATAG_NONE: u32 = 0x0000_0000;
pub const ATAG_CORE: u32 = 0x5441_0001;
pub const ATAG_MEM: u32 = 0x5441_0002;
pub const ATAG_VIDEOTEXT: u32 = 0x5441_0003;
pub const ATAG_RAMDISK: u32 = 0x5441_0004;
pub const ATAG_INITRD2: u32 = 0x5442_0005;
pub const ATAG_SERIAL: u32 = 0x5441_0006;
pub const ATAG_REVISION: u32 = 0x5441_0007;
pub const ATAG_VIDEOLFB: u32 = 0x5441_0008;
pub const ATAG_CMDLINE: u32 = 0x5441_0009;
pub const ATAG_IPHONE_NAND: u32 = 0x5441_1001;
pub const ATAG_IPHONE_WIFI: u32 = 0x5441_1002;
pub const ATAG_IPHONE_PROX_CAL: u32 = 0x5441_1004;
pub const ATAG_IPHONE_MT_CAL: u32 = 0x5441_1005;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootType {
    Auto,
    Linux,
    Image,
    Chainload,
}

#[derive(Clone, Debug)]
pub struct BootEntry {
    pub type_: BootType,
    pub title: Option<String>,
    pub path: Option<String>,
    pub kernel: Option<String>,
    pub ramdisk: Option<String>,
    pub machine: u32,
}

impl Default for BootEntry {
    fn default() -> Self {
        BootEntry {
            type_: BootType::Auto,
            title: Some(String::new()),
            path: None,
            kernel: None,
            ramdisk: None,
            machine: MACH_ID,
        }
    }
}

struct BootState {
    entries: Vec<BootEntry>,
    current: usize,
    default: usize,
}

static BOOT_STATE: OnceLock<Mutex<BootState>> = OnceLock::new();

fn boot_state() -> &'static Mutex<BootState> {
    BOOT_STATE.get_or_init(|| {
        Mutex::new(BootState {
            entries: vec![BootEntry::default()],
            current: 0,
            default: 0,
        })
    })
}

pub fn chainload(address: u32) -> u32 {
    arm::enter_critical_section();
    crate::platforms::wdt_disable();
    arm::arm_disable_caches();
    crate::platforms::mmu_disable();
    crate::arch_arm::asmhelpers::call_arm(address);
    SUCCESS
}

pub fn chainload_image(name: &str) -> u32 {
    let Some(image) = images::images_get(crate::fourcc_str(name)) else {
        return ENOENT;
    };
    let Some(data) = images::images_read(&image) else {
        return EIO;
    };
    chainload(data.as_ptr() as u32)
}

struct KernelImages {
    kernel: Vec<u8>,
    ramdisk: Vec<u8>,
    ramdisk_size: u32,
    ramdisk_real_size: u32,
}

static KERNEL: OnceLock<Mutex<KernelImages>> = OnceLock::new();

fn kernel_store() -> &'static Mutex<KernelImages> {
    KERNEL.get_or_init(|| {
        Mutex::new(KernelImages {
            kernel: Vec::new(),
            ramdisk: Vec::new(),
            ramdisk_size: 0,
            ramdisk_real_size: 0,
        })
    })
}

pub fn set_ramdisk(location: &[u8]) {
    let mut ks = kernel_store().lock().unwrap();
    if location.len() >= 2 && location[0] == 0x1f && location[1] == 0x8b {
        util::buffer_printf("initrd: Detected GZipped InitRD.\n");
        if location.len() >= 4 {
            let n = location.len();
            let size = u32::from_le_bytes(location[n - 4..n].try_into().unwrap());
            ks.ramdisk_real_size = size.wrapping_add(1023) / 1024;
        }
    } else {
        ks.ramdisk_real_size = 0;
    }
    ks.ramdisk_size = location.len() as u32;
    util::buffer_printf("set_ramdisk\n");
    ks.ramdisk = location.to_vec();
    util::buffer_printf("set_ramdisk\n");
}

pub fn set_ramdisk_opt(location: Option<&[u8]>) {
    if let Some(loc) = location {
        set_ramdisk(loc);
    } else {
        let mut ks = kernel_store().lock().unwrap();
        ks.ramdisk_size = 0;
        ks.ramdisk_real_size = 0;
        ks.ramdisk.clear();
    }
}

pub fn set_kernel(location: &[u8]) {
    let mut ks = kernel_store().lock().unwrap();
    ks.kernel = location.to_vec();
}

struct TagBuilder {
    data: Vec<u8>,
}

impl TagBuilder {
    fn new() -> Self {
        TagBuilder { data: Vec::new() }
    }
    fn push_u32(&mut self, v: u32) {
        self.data.extend_from_slice(&v.to_le_bytes());
    }
    fn tag_header(&mut self, tag: u32, size_words: u32) {
        self.push_u32(size_words);
        self.push_u32(tag);
    }
    fn into_bytes(self) -> Vec<u8> {
        self.data
    }
}

fn setup_core_tag(b: &mut TagBuilder, pagesize: u32) {
    b.tag_header(ATAG_CORE, 5);
    b.push_u32(1);
    b.push_u32(pagesize);
    b.push_u32(0);
}

fn setup_mem_tag(b: &mut TagBuilder, start: u32, len: u32) {
    b.tag_header(ATAG_MEM, 4);
    // struct atag_mem has `size` first, then `start`.
    b.push_u32(len);
    b.push_u32(start);
}

fn setup_ramdisk_tag(b: &mut TagBuilder, size: u32) {
    b.tag_header(ATAG_RAMDISK, 5);
    b.push_u32(0);
    b.push_u32(size);
    b.push_u32(0);
}

fn setup_initrd2_tag(b: &mut TagBuilder, mut start: u32, size: u32) {
    b.tag_header(ATAG_INITRD2, 4);
    if start > RAM_START {
        start -= RAM_START;
    }
    b.push_u32(start);
    b.push_u32(size);
}

fn finish_tag(b: &mut TagBuilder, tag_start: usize, words: usize) {
    let target = tag_start + words * 4;
    if b.data.len() < target {
        b.data.resize(target, 0);
    } else if b.data.len() > target {
        b.data.truncate(target);
    }
}

fn setup_cmdline_tag(b: &mut TagBuilder, line: &str) {
    let linelen = line.len() + 1;
    if linelen == 0 {
        return;
    }
    let words = (8 + linelen + 1 + 4) >> 2;
    let tag_start = b.data.len();
    b.tag_header(ATAG_CMDLINE, words as u32);
    b.data.extend_from_slice(line.as_bytes());
    b.data.push(0);
    finish_tag(b, tag_start, words);
}

fn setup_cal_tag(b: &mut TagBuilder, tag: u32, data: &[u8]) {
    let words = (8 + 4 + data.len() + 4) >> 2;
    let tag_start = b.data.len();
    b.tag_header(tag, words as u32);
    b.push_u32(data.len() as u32);
    b.data.extend_from_slice(data);
    finish_tag(b, tag_start, words);
}

fn setup_wifi_tags(b: &mut TagBuilder) {
    // CONFIG_IPHONE_2G || CONFIG_IPHONE_3G only.
    if !crate::platforms::device_is_iphone_2g() && !crate::platforms::device_is_iphone_3g() {
        return;
    }
    // Wi-Fi calibration data is only present on 2G/3G devices; pull it from
    // the linked radio module's NVRAM store when available.
    let (mac, cal) = if crate::platforms::device_is_iphone_2g() {
        let mac = crate::drivers::radio_pmb8876::radio::nvram_get(2);
        let cal = crate::drivers::radio_pmb8876::radio::nvram_get(1);
        (mac, cal)
    } else {
        let mac = crate::drivers::radio_pmb8878::radio::nvram_get(2);
        let cal = crate::drivers::radio_pmb8878::radio::nvram_get(1);
        (mac, cal)
    };
    if let (Some(mac), Some(cal)) = (mac, cal) {
        // sizeof(struct atag_iphone_wifi) is 12: mac[6], two padding bytes
        // before the naturally aligned uint32_t calSize, then the payload.
        let words = (8 + 12 + cal.len() + 4) >> 2;
        let tag_start = b.data.len();
        b.tag_header(ATAG_IPHONE_WIFI, words as u32);
        let mut mac6 = [0u8; 6];
        for (i, &x) in mac.iter().take(6).enumerate() {
            mac6[i] = x;
        }
        b.data.extend_from_slice(&mac6);
        b.data.extend_from_slice(&[0, 0]);
        b.push_u32(cal.len() as u32);
        b.data.extend_from_slice(&cal);
        finish_tag(b, tag_start, words);
    }
}

fn setup_prox_tag(b: &mut TagBuilder) {
    // CONFIG_IPHONE_3G only.
    if !crate::platforms::device_is_iphone_3g() {
        return;
    }
    if let Some(cal) = syscfg::syscfg_get_entry(syscfg::SCFG_PXCL) {
        setup_cal_tag(b, ATAG_IPHONE_PROX_CAL, &cal);
        util::buffer_printf("Proximity calibration data installed.\r\n");
    }
}

fn setup_mt_tag(b: &mut TagBuilder) {
    // #ifndef CONFIG_IPHONE_2G
    if crate::platforms::device_is_iphone_2g() {
        return;
    }
    if let Some(cal) = syscfg::syscfg_get_entry(syscfg::SCFG_MTCL) {
        setup_cal_tag(b, ATAG_IPHONE_MT_CAL, &cal);
        util::buffer_printf("Multi-touch calibration data installed.\r\n");
    }
}

fn setup_tags(command_line: &str) -> Vec<u8> {
    let ks = kernel_store().lock().unwrap();
    let ramdisk_real_size = ks.ramdisk_real_size;
    let ramdisk_size = ks.ramdisk_size;
    drop(ks);
    let mut b = TagBuilder::new();
    setup_core_tag(&mut b, 4096);
    setup_mem_tag(&mut b, MEMORY_START, RAM_END.wrapping_sub(RAM_START));
    if ramdisk_real_size > 0 {
        setup_ramdisk_tag(&mut b, ramdisk_real_size);
    }
    if ramdisk_size > 0 {
        setup_initrd2_tag(&mut b, INITRD_LOAD, ramdisk_size);
    } else {
        setup_initrd2_tag(&mut b, 0, 0);
    }
    setup_cmdline_tag(&mut b, command_line);
    setup_prox_tag(&mut b);
    setup_mt_tag(&mut b);
    setup_wifi_tags(&mut b);
    b.tag_header(ATAG_NONE, 0);
    b.into_bytes()
}

fn load_multitouch_images() -> u32 {
    if crate::platforms::device_is_iphone_2g() {
        let Some(aspeed_image) = images::images_get(crate::fourcc(b"mtza")) else {
            return ENOENT;
        };
        let aspeed_data = images::images_read(&aspeed_image).unwrap_or_default();
        let Some(main_image) = images::images_get(crate::fourcc(b"mtzm")) else {
            return ENOENT;
        };
        let main_data = images::images_read(&main_image).unwrap_or_default();
        let _ = crate::platforms::s5l8900::multitouch_z1::multitouch_setup(
            &aspeed_data,
            &main_data,
        );
    } else if crate::platforms::device_is_iphone_3g()
        || crate::platforms::device_is_ipod_touch_1g()
    {
        let Some(image) = images::images_get(crate::fourcc(b"mtz2")) else {
            return ENOENT;
        };
        let data = images::images_read(&image).unwrap_or_default();
        let _ = crate::platforms::s5l8900::multitouch_z2::multitouch_setup(&data);
    }
    SUCCESS
}

pub fn boot_linux(args: &str, mach_type: u32) {
    let ks = kernel_store().lock().unwrap();
    let kernel_ptr = ks.kernel.as_ptr() as u32;
    let kernel_len = ks.kernel.len();
    let _ramdisk = ks.ramdisk.clone();
    drop(ks);

    let mut exec_at = kernel_ptr;
    let param_at = kernel_ptr.wrapping_sub(0x2000);
    if exec_at > RAM_START {
        exec_at = exec_at - RAM_START + MEMORY_START;
    }

    let _ = kernel_len;
    load_multitouch_images();
    let tags = setup_tags(args);

    arm::enter_critical_section();
    crate::init::exit_modules();
    crate::platforms::platform_shutdown();

    util::buffer_printf(&format!("Booting Linux (0x{:08x})...\r\n", mach_type));

    #[cfg(all(target_arch = "arm", target_os = "none"))]
    unsafe {
        if !_ramdisk.is_empty() && _ramdisk.as_ptr() as u32 != INITRD_LOAD {
            let words = (_ramdisk.len() + 3) / 4;
            let dst = INITRD_LOAD as *mut u32;
            let src = _ramdisk.as_ptr() as *const u32;
            for i in 0..words {
                *dst.add(i) = *src.add(i);
            }
        }
        let param_ptr = param_at as *const u32;
        let tags_vec = core::slice::from_raw_parts(tags.as_ptr() as *const u32, tags.len() / 4);
        let dst = 0x100 as *mut u32;
        for i in 0..1024 {
            let v = *tags_vec.get(i).unwrap_or(&0);
            *dst.add(i) = v;
        }
        let _ = param_ptr;
        core::arch::asm!(
            "MOV R4, {0}",
            "MOV R0, #0",
            "MOV R1, {1}",
            "MOV R2, {2}",
            "BX R4",
            in(reg) exec_at,
            in(reg) mach_type,
            in(reg) 0x100u32,
            options(noreturn)
        );
    }
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    {
        let _ = (exec_at, param_at, tags, mach_type);
    }
}

pub fn setup_init() {
    let mut s = boot_state().lock().unwrap();
    s.entries = vec![BootEntry::default()];
    s.current = 0;
    s.default = 0;
}

pub fn setup_root() -> BootEntry {
    boot_state().lock().unwrap().entries[0].clone()
}

pub fn setup_current() -> BootEntry {
    let s = boot_state().lock().unwrap();
    s.entries.get(s.current).cloned().unwrap_or_default()
}

pub fn setup_default() -> BootEntry {
    let s = boot_state().lock().unwrap();
    s.entries.get(s.default).cloned().unwrap_or_default()
}

pub fn setup_title(title: &str) {
    let mut s = boot_state().lock().unwrap();
    if let Some(idx) = s
        .entries
        .iter()
        .position(|e| e.title.as_deref() == Some(title))
    {
        s.current = idx;
        return;
    }
    let entry = BootEntry {
        title: Some(title.to_string()),
        machine: MACH_ID,
        ..BootEntry::default()
    };
    let idx = s.entries.len();
    s.entries.push(entry);
    s.current = idx;
    if s.default == 0 {
        s.default = idx;
    }
}

pub fn setup_entry(entry: &BootEntry) {
    let mut s = boot_state().lock().unwrap();
    if let Some(idx) = s
        .entries
        .iter()
        .position(|e| e.title == entry.title)
    {
        s.current = idx;
    } else {
        let idx = s.entries.len();
        s.entries.push(entry.clone());
        s.current = idx;
    }
}

/// All non-root boot entries in linked-list order (`rootEntry.list_ptr.next`
/// through the tail). Used by the menu to render and navigate entries.
pub fn setup_entries() -> Vec<BootEntry> {
    let s = boot_state().lock().unwrap();
    s.entries.iter().skip(1).cloned().collect()
}

/// Select the entry following the current one in the circular list, wrapping
/// back to the root console entry.
pub fn setup_next() {
    let mut s = boot_state().lock().unwrap();
    let len = s.entries.len();
    s.current = (s.current + 1) % len;
}

/// Select the entry preceding the current one in the circular list, wrapping
/// from the root console entry to the tail.
pub fn setup_prev() {
    let mut s = boot_state().lock().unwrap();
    let len = s.entries.len();
    s.current = if s.current == 0 { len - 1 } else { s.current - 1 };
}

pub fn setup_auto() {
    let mut s = boot_state().lock().unwrap();
    let cur = s.current;
    if let Some(e) = s.entries.get_mut(cur) {
        e.type_ = BootType::Auto;
    }
}

pub fn setup_kernel(kernel: Option<&str>, args: Option<&str>) {
    let mut s = boot_state().lock().unwrap();
    let cur = s.current;
    if let Some(e) = s.entries.get_mut(cur) {
        e.type_ = BootType::Linux;
        e.kernel = kernel.map(|k| k.to_string());
        e.path = args.map(|a| a.to_string());
    }
}

pub fn setup_initrd(initrd: Option<&str>) {
    let mut s = boot_state().lock().unwrap();
    let cur = s.current;
    if let Some(e) = s.entries.get_mut(cur) {
        e.ramdisk = initrd.map(|i| i.to_string());
    }
}

pub fn setup_image(image: &str) {
    let mut s = boot_state().lock().unwrap();
    let cur = s.current;
    if let Some(e) = s.entries.get_mut(cur) {
        e.type_ = BootType::Image;
        e.path = Some(image.to_string());
    }
}

pub fn setup_boot() -> u32 {
    let entry = setup_current();
    match entry.type_ {
        BootType::Auto => {
            let r = chainload_image("ibox");
            if r != 0 {
                chainload_image("ibot")
            } else {
                SUCCESS
            }
        }
        BootType::Image => match entry.path.as_deref() {
            Some(p) => chainload_image(p),
            None => ENOENT,
        },
        BootType::Linux => {
            let Some(kernel_path) = entry.kernel.as_deref() else {
                util::buffer_printf("setup: Can't boot linux without a kernel!\n");
                return EINVAL;
            };
            let Some(kernel_data) = scripting::script_load_file(kernel_path) else {
                util::buffer_printf("setup: Failed to load kernel!\n");
                return EINVAL;
            };
            util::buffer_printf(&format!(
                "setup: Loaded kernel at 0x{:08x}.\n",
                kernel_data.as_ptr() as usize
            ));
            set_kernel(&kernel_data);
            drop(kernel_data);
            if let Some(rd_path) = entry.ramdisk.as_deref() {
                let Some(rd_data) = scripting::script_load_file(rd_path) else {
                    util::buffer_printf("setup: Failed to load ramdisk.\n");
                    return EINVAL;
                };
                util::buffer_printf(&format!(
                    "setup: Loaded ramdisk at 0x{:08x}.\n",
                    rd_data.as_ptr() as usize
                ));
                set_ramdisk(&rd_data);
                drop(rd_data);
            }
            if let Some(args) = entry.path.as_deref() {
                boot_linux(args, entry.machine);
            } else {
                boot_linux("console=tty root=/dev/ram0 init=/init rw", entry.machine);
            }
            SUCCESS
        }
        BootType::Chainload => {
            let addr = util::parse_number(entry.path.as_deref().unwrap_or("0")) as u32;
            chainload(addr)
        }
    }
}

fn received_file_data() -> Option<Vec<u8>> {
    let size = RECEIVED_FILE_SIZE.load(Ordering::Relaxed);
    if size <= 0 {
        return None;
    }
    #[cfg(all(target_arch = "arm", target_os = "none"))]
    {
        let slice = unsafe { core::slice::from_raw_parts(0x0900_0000 as *const u8, size as usize) };
        Some(slice.to_vec())
    }
    #[cfg(not(all(target_arch = "arm", target_os = "none")))]
    {
        let _ = size;
        None
    }
}

fn cmd_setup_title(argv: &[String]) -> u32 {
    if argv.len() != 2 {
        util::buffer_printf(&format!("Usage: {} [title]\n", argv[0]));
        return EINVAL;
    }
    setup_title(&argv[1]);
    SUCCESS
}

fn cmd_setup_default(argv: &[String]) -> u32 {
    if argv.len() > 1 {
        util::buffer_printf(&format!("Usage: {}\n", argv[0]));
        return EINVAL;
    }
    let mut s = boot_state().lock().unwrap();
    s.default = s.current;
    SUCCESS
}

fn cmd_setup_auto(argv: &[String]) -> u32 {
    if argv.len() > 1 {
        util::buffer_printf(&format!("Usage: {}\n", argv[0]));
        return EINVAL;
    }
    setup_auto();
    SUCCESS
}

fn cmd_setup_kernel(argv: &[String]) -> u32 {
    if argv.len() <= 1 || argv.len() == 2 {
        let Some(data) = received_file_data() else {
            util::buffer_printf("kernel: no received file available\n");
            return EINVAL;
        };
        let ptr = data.as_ptr() as u32;
        let buff = format!("{}+{}", ptr, data.len());
        core::mem::forget(data); // Keep the buffer alive for the address URI.
        if argv.len() <= 1 {
            setup_kernel(Some(&buff), None);
        } else {
            setup_kernel(Some(&buff), Some(&argv[1]));
        }
    } else if argv.len() == 3 {
        setup_kernel(Some(&argv[1]), Some(&argv[2]));
    } else {
        util::buffer_printf(&format!("Usage: {} [kernel] [command line]\n", argv[0]));
        return EINVAL;
    }
    SUCCESS
}

fn cmd_setup_initrd(argv: &[String]) -> u32 {
    if argv.len() <= 1 {
        let Some(data) = received_file_data() else {
            util::buffer_printf("initrd: no received file available\n");
            return EINVAL;
        };
        let ptr = data.as_ptr() as u32;
        let buff = format!("{}+{}", ptr, data.len());
        core::mem::forget(data);
        setup_initrd(Some(&buff));
    } else if argv.len() == 2 {
        setup_initrd(Some(&argv[1]));
    } else {
        util::buffer_printf(&format!("Usage: {} [initrd]\n", argv[0]));
        return EINVAL;
    }
    SUCCESS
}

fn cmd_setup_image(argv: &[String]) -> u32 {
    if argv.len() != 2 {
        util::buffer_printf(&format!("Usage: {} [image]\n", argv[0]));
        return EINVAL;
    }
    setup_image(&argv[1]);
    SUCCESS
}

fn cmd_setup_machine(argv: &[String]) -> u32 {
    if argv.len() != 2 {
        util::buffer_printf(&format!("Usage: {} machine_id\n", argv[0]));
        util::buffer_printf(&format!(
            "Current machine ID: {}.\r\n",
            setup_current().machine
        ));
        return EINVAL;
    }
    let num = if argv[1] == "default" {
        MACH_ID
    } else if argv[1] == "compat" {
        MACH_APPLE_IPHONE
    } else {
        util::parse_number(&argv[1]) as u32
    };
    let mut s = boot_state().lock().unwrap();
    let cur = s.current;
    if let Some(e) = s.entries.get_mut(cur) {
        e.machine = num;
    }
    SUCCESS
}

fn cmd_setup_boot(argv: &[String]) -> u32 {
    if argv.len() > 1 {
        util::buffer_printf(&format!("Usage: {}\n", argv[0]));
        return EINVAL;
    }
    setup_boot();
    SUCCESS
}

fn cmd_go(argv: &[String]) -> u32 {
    let address = if argv.len() < 2 {
        0x0900_0000
    } else {
        util::parse_number(&argv[1]) as u32
    };
    util::buffer_printf(&format!(
        "Jumping to 0x{:x} (interrupts disabled)\r\n",
        address
    ));
    crate::platforms::pmu_set_iboot_stage(0x1F);
    crate::platforms::udelay(100000);
    chainload(address)
}

fn cmd_jump(argv: &[String]) -> u32 {
    if argv.len() < 2 {
        util::buffer_printf(&format!("Usage: {} <address>\r\n", argv[0]));
        return EINVAL;
    }
    let address = util::parse_number(&argv[1]) as u32;
    util::buffer_printf(&format!("Jumping to 0x{:x}\r\n", address));
    crate::platforms::udelay(100000);
    crate::arch_arm::asmhelpers::call_arm(address);
    SUCCESS
}

pub fn register_commands() {
    crate::commands::register_commands(&[
        OpibCommand {
            name: "title",
            description: "Select a boot entry by title.",
            routine: cmd_setup_title,
        },
        OpibCommand {
            name: "default",
            description: "Set the current entry as the default.",
            routine: cmd_setup_default,
        },
        OpibCommand {
            name: "auto",
            description: "Set current boot entry to boot fallback bootloader.\n",
            routine: cmd_setup_auto,
        },
        OpibCommand {
            name: "kernel",
            description: "Set the kernel of the current boot entry.",
            routine: cmd_setup_kernel,
        },
        OpibCommand {
            name: "initrd",
            description: "Set the ramdisk for the current boot entry.",
            routine: cmd_setup_initrd,
        },
        OpibCommand {
            name: "image",
            description: "Set the image to chainload for the current boot entry.",
            routine: cmd_setup_image,
        },
        OpibCommand {
            name: "machine_id",
            description: "Select a machine ID for booting the linux kernel.",
            routine: cmd_setup_machine,
        },
        OpibCommand {
            name: "boot",
            description: "Boot the current boot entry.",
            routine: cmd_setup_boot,
        },
        OpibCommand {
            name: "go",
            description: "jump to a specified address (interrupts disabled)",
            routine: cmd_go,
        },
        OpibCommand {
            name: "jump",
            description: "jump to a specified address (interrupts enabled)",
            routine: cmd_jump,
        },
    ]);
    let _ = commands::command_list();
}
