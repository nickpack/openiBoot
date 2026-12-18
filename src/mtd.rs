//! Memory Technology Device abstraction (port of `mtd.c` / `mtd.h`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::bdev::{BlockDevice, RawBlockDevice, SeekMode};
use crate::commands::{self, OpibCommand};
use crate::device::{self, DeviceInfo, DeviceOps};
use crate::error::*;
use crate::util;
use crate::alloc::sync::{Arc, Mutex, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MtdUsage {
    BootImages,
    Filesystem,
    Other,
}

impl MtdUsage {
    pub fn as_u32(self) -> u32 {
        match self {
            MtdUsage::BootImages => 0,
            MtdUsage::Filesystem => 1,
            MtdUsage::Other => 2,
        }
    }
}

/// Low-level operations provided by an MTD driver.
pub trait MtdOps: Send {
    fn prepare(&mut self) -> u32 {
        SUCCESS
    }
    fn finish(&mut self) {}
    fn read(&mut self, _off: u64, _buf: &mut [u8]) -> u32 {
        ENOENT
    }
    fn write(&mut self, _off: u64, _buf: &[u8]) -> u32 {
        ENOENT
    }
    fn size(&mut self) -> i64 {
        -1
    }
    fn block_size(&mut self) -> i64 {
        -1
    }
}

pub struct Mtd {
    pub fourcc: u32,
    pub name: String,
    pub usage: MtdUsage,
    pub prepare_count: i32,
    pub bdev_addr: u64,
    pub ops: Option<Box<dyn MtdOps>>,
    pub device_id: Option<usize>,
    pub bdev_id: Option<usize>,
}

impl Mtd {
    pub fn new(
        fourcc: u32,
        name: impl Into<String>,
        usage: MtdUsage,
        ops: Box<dyn MtdOps>,
    ) -> Self {
        Mtd {
            fourcc,
            name: name.into(),
            usage,
            prepare_count: 0,
            bdev_addr: 0,
            ops: Some(ops),
            device_id: None,
            bdev_id: None,
        }
    }

    pub fn new_dynamic(
        fourcc: u32,
        name: impl Into<String>,
        usage: MtdUsage,
        ops: Box<dyn MtdOps>,
    ) -> Self {
        Self::new(fourcc, name, usage, ops)
    }

    pub fn prepare(&mut self) -> u32 {
        if self.prepare_count == 0 {
            if let Some(ops) = self.ops.as_mut() {
                let _ = ops.prepare();
            }
        }
        self.prepare_count += 1;
        // The original mtd_prepare() always reports SUCCESS.
        SUCCESS
    }

    pub fn finish(&mut self) {
        if self.prepare_count == 1 {
            if let Some(ops) = self.ops.as_mut() {
                ops.finish();
            }
        }
        self.prepare_count -= 1;
        if self.prepare_count < 0 {
            self.prepare_count = 0;
        }
    }

    pub fn read(&mut self, off: u64, buf: &mut [u8]) -> u32 {
        match self.ops.as_mut() {
            Some(ops) => ops.read(off, buf),
            None => ENOENT,
        }
    }

    pub fn write(&mut self, off: u64, buf: &[u8]) -> u32 {
        match self.ops.as_mut() {
            Some(ops) => ops.write(off, buf),
            None => ENOENT,
        }
    }

    pub fn size(&mut self) -> i64 {
        match self.ops.as_mut() {
            Some(ops) => ops.size(),
            None => -1,
        }
    }

    pub fn block_size(&mut self) -> i64 {
        match self.ops.as_mut() {
            Some(ops) => ops.block_size(),
            None => -1,
        }
    }
}

/// DeviceOps adapter exposed through the abstract device registry.
struct MtdDeviceOps {
    #[allow(dead_code)]
    owner: crate::alloc::sync::Weak<Mutex<Mtd>>,
}

impl DeviceOps for MtdDeviceOps {
    fn get_info(&mut self, _item: DeviceInfo, _result: &mut [u8]) -> u32 {
        ENOENT
    }
}

/// RawBlockDevice adapter bridging an MTD into the block-device layer.
pub struct MtdBlockIo {
    mtd: Arc<Mutex<Mtd>>,
}

impl MtdBlockIo {
    pub fn new(mtd: Arc<Mutex<Mtd>>) -> Self {
        MtdBlockIo { mtd }
    }
}

impl RawBlockDevice for MtdBlockIo {
    fn prepare(&mut self) -> u32 {
        self.mtd.lock().unwrap().prepare()
    }
    fn finish(&mut self) {
        self.mtd.lock().unwrap().finish();
    }
    fn read(&mut self, dest: &mut [u8]) -> u32 {
        let mut dev = self.mtd.lock().unwrap();
        let addr = dev.bdev_addr;
        let ret = dev.read(addr, dest);
        if succeeded(ret) {
            dev.bdev_addr += dest.len() as u64;
        }
        ret
    }
    fn write(&mut self, src: &[u8]) -> u32 {
        let mut dev = self.mtd.lock().unwrap();
        let addr = dev.bdev_addr;
        let ret = dev.write(addr, src);
        if succeeded(ret) {
            dev.bdev_addr += src.len() as u64;
        }
        ret
    }
    fn seek(&mut self, mode: SeekMode, amt: i64) -> u32 {
        let mut dev = self.mtd.lock().unwrap();
        match mode {
            SeekMode::Begin => dev.bdev_addr = amt as u64,
            SeekMode::End => {
                let sz = dev.size();
                if sz <= 0 {
                    return EIO;
                }
                dev.bdev_addr = (sz - amt) as u64;
            }
            SeekMode::Offset => dev.bdev_addr = dev.bdev_addr.wrapping_add(amt as u64),
        }
        SUCCESS
    }
    fn sync(&mut self) -> u32 {
        SUCCESS
    }
    fn size(&mut self) -> i64 {
        self.mtd.lock().unwrap().size()
    }
    fn block_size(&mut self) -> i64 {
        self.mtd.lock().unwrap().block_size()
    }
    fn read_only(&mut self) -> bool {
        false
    }
}

struct MtdEntry {
    id: usize,
    mtd: Arc<Mutex<Mtd>>,
}

impl Clone for MtdEntry {
    fn clone(&self) -> Self {
        MtdEntry {
            id: self.id,
            mtd: self.mtd.clone(),
        }
    }
}

static MTD_LIST: OnceLock<Mutex<Vec<MtdEntry>>> = OnceLock::new();
static NEXT_ID: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(1);

fn list() -> &'static Mutex<Vec<MtdEntry>> {
    MTD_LIST.get_or_init(|| Mutex::new(Vec::new()))
}

/// Register an MTD with the global registry and device layer.
pub fn mtd_register(mtd: Mtd) -> u32 {
    register_mtd_device(mtd);
    SUCCESS
}

/// Register an MTD and return a shared handle to it.
pub fn register_mtd_device(mut mtd: Mtd) -> Arc<Mutex<Mtd>> {
    let mut dev = device::device_init(mtd.fourcc, &mtd.name);
    let _ = &mut mtd;
    let id = NEXT_ID.fetch_add(1, core::sync::atomic::Ordering::SeqCst);
    let arc = Arc::new(Mutex::new(mtd));
    dev.ops = Some(Box::new(MtdDeviceOps {
        owner: Arc::downgrade(&arc),
    }));
    let dev_id = device::device_register(dev);
    let (name, usage) = {
        let mut m = arc.lock().unwrap();
        m.device_id = Some(dev_id);
        (m.name.clone(), m.usage)
    };
    list().lock().unwrap().push(MtdEntry { id, mtd: arc.clone() });
    util::buffer_printf(&format!("mtd: New device, '{}', registered.\n", name));
    let bdev_id = if usage == MtdUsage::Filesystem {
        let raw: Arc<Mutex<dyn RawBlockDevice>> =
            Arc::new(Mutex::new(MtdBlockIo::new(arc.clone())));
        let block = BlockDevice::new(raw);
        Some(crate::bdev::register_block_device(block))
    } else {
        None
    };
    if bdev_id.is_some() {
        arc.lock().unwrap().bdev_id = bdev_id;
    }
    arc
}

pub fn mtd_unregister(mtd: &Arc<Mutex<Mtd>>) {
    let idev = mtd.lock().unwrap().device_id;
    if let Some(d) = idev {
        device::device_unregister(d);
    }
    let id = mtd.lock().unwrap().device_id;
    let _ = id;
    let bdev = mtd.lock().unwrap().bdev_id;
    list().lock().unwrap().retain(|e| !Arc::ptr_eq(&e.mtd, mtd));
    if let Some(b) = bdev {
        crate::bdev::block_device_unregister(b);
    }
}

/// Find the next registered MTD after `prev_id`.
pub fn mtd_find(prev_id: Option<usize>) -> Option<(usize, Arc<Mutex<Mtd>>)> {
    let l = list().lock().unwrap();
    let start = prev_id.map(|p| p + 1).unwrap_or(0);
    for e in l.iter() {
        if e.id >= start {
            return Some((e.id, e.mtd.clone()));
        }
    }
    None
}

pub fn mtd_find_usage(usage: MtdUsage) -> Option<Arc<Mutex<Mtd>>> {
    let l = list().lock().unwrap();
    for e in l.iter() {
        if e.mtd.lock().unwrap().usage == usage {
            return Some(e.mtd.clone());
        }
    }
    None
}

pub fn mtd_find_by_id(id: usize) -> Option<Arc<Mutex<Mtd>>> {
    let l = list().lock().unwrap();
    l.iter().find(|e| e.id == id).map(|e| e.mtd.clone())
}

pub fn mtd_list() -> Vec<(usize, Arc<Mutex<Mtd>>)> {
    list().lock()
        .unwrap()
        .iter()
        .map(|e| (e.id, e.mtd.clone()))
        .collect()
}

pub fn mtd_prepare_handle(mtd: &Arc<Mutex<Mtd>>) -> u32 {
    mtd.lock().unwrap().prepare()
}
pub fn mtd_finish_handle(mtd: &Arc<Mutex<Mtd>>) {
    mtd.lock().unwrap().finish();
}
pub fn mtd_read_handle(mtd: &Arc<Mutex<Mtd>>, off: u64, buf: &mut [u8]) -> u32 {
    mtd.lock().unwrap().read(off, buf)
}
pub fn mtd_write_handle(mtd: &Arc<Mutex<Mtd>>, off: u64, buf: &[u8]) -> u32 {
    mtd.lock().unwrap().write(off, buf)
}
pub fn mtd_size_handle(mtd: &Arc<Mutex<Mtd>>) -> i64 {
    mtd.lock().unwrap().size()
}
pub fn mtd_block_size_handle(mtd: &Arc<Mutex<Mtd>>) -> i64 {
    mtd.lock().unwrap().block_size()
}

// Aliases matching the original names for plain mutable references.
pub fn mtd_prepare(mtd: &mut Mtd) -> u32 {
    mtd.prepare()
}
pub fn mtd_finish(mtd: &mut Mtd) {
    mtd.finish();
}
pub fn mtd_size(mtd: &mut Mtd) -> i64 {
    mtd.size()
}
pub fn mtd_block_size(mtd: &mut Mtd) -> i64 {
    mtd.block_size()
}
pub fn mtd_read(mtd: &mut Mtd, off: u64, buf: &mut [u8]) -> u32 {
    mtd.read(off, buf)
}
pub fn mtd_write(mtd: &mut Mtd, off: u64, buf: &[u8]) -> u32 {
    mtd.write(off, buf)
}

pub fn mtd_list_devices() -> u32 {
    util::buffer_printf("mtd: Listing Devices:\n");
    for (i, (_, dev)) in mtd_list().iter().enumerate() {
        let name = dev.lock().unwrap().name.clone();
        util::buffer_printf(&format!("mtd:    Device #{} '{}'.\n", i, name));
    }
    SUCCESS
}

fn find_index(idx: usize) -> Option<Arc<Mutex<Mtd>>> {
    let all = mtd_list();
    all.get(idx).map(|(_, d)| d.clone())
}

fn cmd_mtd_list(_argv: &[String]) -> u32 {
    mtd_list_devices()
}

fn cmd_mtd_read(argv: &[String]) -> u32 {
    if argv.len() != 5 {
        util::buffer_printf(&format!(
            "Usage: {} [device] [destination] [offset] [size].\n",
            argv[0]
        ));
        return EINVAL;
    }
    let idx = util::parse_number(&argv[1]) as usize;
    let Some(dev) = find_index(idx) else {
        util::buffer_printf("Invalid MTD index.\n");
        return ENOENT;
    };
    let name = dev.lock().unwrap().name.clone();
    util::buffer_printf(&format!(
        "OK, we are going to read from device '{}'\r\n",
        name
    ));
    let dest = util::parse_number(&argv[2]) as usize;
    let offset = util::parse_number(&argv[3]);
    let len = util::parse_number(&argv[4]) as usize;
    let buf = unsafe { core::slice::from_raw_parts_mut(dest as *mut u8, len) };
    let mut d = dev.lock().unwrap();
    d.prepare();
    let ret = d.read(offset, buf);
    d.finish();
    ret
}

fn cmd_mtd_write(argv: &[String]) -> u32 {
    if argv.len() != 5 {
        util::buffer_printf(&format!(
            "Usage: {} [device] [source] [offset] [size].\n",
            argv[0]
        ));
        return EINVAL;
    }
    let idx = util::parse_number(&argv[1]) as usize;
    let Some(dev) = find_index(idx) else {
        util::buffer_printf("Invalid MTD index.\n");
        return ENOENT;
    };
    let name = dev.lock().unwrap().name.clone();
    util::buffer_printf(&format!(
        "OK, we are going to write to device '{}'\r\n",
        name
    ));
    let src = util::parse_number(&argv[2]) as usize;
    let offset = util::parse_number(&argv[3]);
    let len = util::parse_number(&argv[4]) as usize;
    let buf = unsafe { core::slice::from_raw_parts(src as *const u8, len) };
    let mut d = dev.lock().unwrap();
    d.prepare();
    let ret = d.write(offset, buf);
    d.finish();
    ret
}

pub fn register_commands() {
    crate::commands::register_commands(&[
        OpibCommand {
            name: "mtd_list",
            description: "List all MTD devices.",
            routine: cmd_mtd_list,
        },
        OpibCommand {
            name: "mtd_read",
            description: "Read from a MTD device.",
            routine: cmd_mtd_read,
        },
        OpibCommand {
            name: "mtd_write",
            description: "Write to a MTD device.",
            routine: cmd_mtd_write,
        },
    ]);
    let _ = commands::command_list();
}
