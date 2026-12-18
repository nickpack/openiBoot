//! Abstract device registry (port of `device.c` / `device.h`).
//!
//! C linked-list linking is replaced with a keyed registry while keeping the
//! fourcc lookup, child-device and ioctl/get_info/set_info semantics.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::error::{ENOENT, SUCCESS};
use crate::util;
use core::any::Any;
use crate::alloc::sync::{Arc, Mutex, OnceLock};

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceInfo {
    PagesPerBlock = 0,
    NumCE,
    BlocksPerCE,
    BytesPerPage,
    BytesPerSpare,
    VendorType,
    ECCBits,
    BanksPerCEVfl,
    TotalBanksVfl,
    PagesPerBlock2,
    ECCBits2,
    BanksPerCE,
    BlocksPerBank,
    BlocksPerBankDw,
    BanksPerCEDw,
    PagesPerBlockDw,
    PagesPerBlock2Dw,
    PageNumberBitWidth,
    PageNumberBitWidth2,
    NumBusses,
    NumCEPerBus,
    PPN,
    ReturnOne,
    NumECCBytes,
    MetaPerLogicalPage,
    PagesPerCE,
    BankAddressSpace,
}

pub trait DeviceOps: Send {
    fn ioctl(
        &mut self,
        _id: u32,
        _input: Option<&mut [u8]>,
        _out: Option<&mut [u8]>,
    ) -> u32 {
        ENOENT
    }
    fn get_info(&mut self, _item: DeviceInfo, _result: &mut [u8]) -> u32 {
        ENOENT
    }
    fn set_info(&mut self, _item: DeviceInfo, _val: &[u8]) -> u32 {
        ENOENT
    }
}

pub struct DeviceInner {
    pub fourcc: u32,
    pub name: String,
    pub ops: Option<Box<dyn DeviceOps>>,
    pub data: Option<Box<dyn Any + Send>>,
    pub children: Vec<usize>,
}

impl core::fmt::Debug for DeviceInner {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Device")
            .field("fourcc", &self.fourcc)
            .field("name", &self.name)
            .finish()
    }
}

pub type DeviceRef = Arc<Mutex<DeviceInner>>;

struct Registry {
    devices: Vec<DeviceRef>,
}

static DEVICES: OnceLock<Mutex<Registry>> = OnceLock::new();

fn registry() -> &'static Mutex<Registry> {
    DEVICES.get_or_init(|| Mutex::new(Registry { devices: Vec::new() }))
}

/// Create a new device object (port of `device_init`).
pub fn device_init(fourcc: u32, name: &str) -> DeviceInner {
    DeviceInner {
        fourcc,
        name: name.to_string(),
        ops: None,
        data: None,
        children: Vec::new(),
    }
}

/// Register a device and return its index in the global registry.
pub fn device_register(dev: DeviceInner) -> usize {
    let mut r = registry().lock().unwrap();
    let idx = r.devices.len();
    r.devices.push(Arc::new(Mutex::new(dev)));
    idx
}

pub fn device_register_ref(dev: DeviceRef) -> usize {
    let mut r = registry().lock().unwrap();
    let idx = r.devices.len();
    r.devices.push(dev);
    idx
}

pub fn device_unregister(idx: usize) {
    let mut r = registry().lock().unwrap();
    if idx < r.devices.len() {
        r.devices[idx] = Arc::new(Mutex::new(DeviceInner {
            fourcc: 0,
            name: String::new(),
            ops: None,
            data: None,
            children: Vec::new(),
        }));
    }
}

pub fn device_count() -> usize {
    registry().lock().unwrap().devices.len()
}

pub fn device_get(idx: usize) -> Option<DeviceRef> {
    registry().lock().unwrap().devices.get(idx).cloned()
}

/// Find the next device with the given fourcc. Pass `Some(last)` to continue
/// a scan. An empty/zero fourcc matches any device.
pub fn device_find(fcc: u32, last: Option<usize>) -> Option<usize> {
    let r = registry().lock().unwrap();
    let start = last.map(|x| x + 1).unwrap_or(0);
    for i in start..r.devices.len() {
        let d = r.devices[i].lock().unwrap();
        if fcc == 0 || d.fourcc == fcc {
            return Some(i);
        }
    }
    None
}

pub fn device_ioctl(
    idx: usize,
    id: u32,
    input: Option<&mut [u8]>,
    out: Option<&mut [u8]>,
) -> u32 {
    let Some(dev) = device_get(idx) else {
        return ENOENT;
    };
    let mut d = dev.lock().unwrap();
    if let Some(ops) = d.ops.as_mut() {
        ops.ioctl(id, input, out)
    } else {
        ENOENT
    }
}

pub fn device_get_info(idx: usize, item: DeviceInfo, result: &mut [u8]) -> u32 {
    let Some(dev) = device_get(idx) else {
        return ENOENT;
    };
    let mut d = dev.lock().unwrap();
    if let Some(ops) = d.ops.as_mut() {
        ops.get_info(item, result)
    } else {
        ENOENT
    }
}

pub fn device_set_info(idx: usize, item: DeviceInfo, val: &[u8]) -> u32 {
    let Some(dev) = device_get(idx) else {
        return ENOENT;
    };
    let mut d = dev.lock().unwrap();
    if let Some(ops) = d.ops.as_mut() {
        ops.set_info(item, val)
    } else {
        ENOENT
    }
}

pub fn cmd_device_list(_argv: &[String]) -> u32 {
    let r = registry().lock().unwrap();
    if r.devices.is_empty() {
        util::buffer_printf("devices: No devices registered.\n");
        return ENOENT;
    }
    util::buffer_printf("devices: Listing devices:\n");
    for d in &r.devices {
        let d = d.lock().unwrap();
        if !d.name.is_empty() {
            util::buffer_printf(&format!("devices:    {}\n", d.name));
        }
    }
    SUCCESS
}

pub fn register_commands() {
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "devices",
        description: "List all registered devices.",
        routine: cmd_device_list,
    });
}
