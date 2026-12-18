//! NAND device abstraction (port of `nand.c` / `nand.h`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::device::{self, DeviceInfo, DeviceOps};
use crate::error::*;
use crate::memory::DMA_ALIGN;
use crate::util;
use crate::alloc::sync::Arc;

pub struct NandDevice {
    pub name: String,
    pub fourcc: u32,
    pub read_single_page: Option<
        fn(
            &mut NandDevice,
            u32,
            u32,
            u32,
            &mut [u8],
            Option<&mut [u8]>,
            u32,
        ) -> u32,
    >,
    pub write_single_page: Option<
        fn(&mut NandDevice, u32, u32, u32, &mut [u8], Option<&mut [u8]>) -> u32,
    >,
    pub erase_single_block: Option<fn(&mut NandDevice, u32, u32) -> u32>,
    pub enable_encryption: Option<fn(&mut NandDevice, i32) -> u32>,
    pub enable_data_whitening: Option<fn(&mut NandDevice, i32) -> u32>,
    pub set_ftl_region: Option<fn(u32, u32, u32, *mut u8)>,
    pub device_id: Option<usize>,
}

impl Default for NandDevice {
    fn default() -> Self {
        Self::new()
    }
}

impl NandDevice {
    pub fn new() -> Self {
        NandDevice {
            name: "NAND".to_string(),
            fourcc: crate::fourcc(b"NAND"),
            read_single_page: None,
            write_single_page: None,
            erase_single_block: None,
            enable_encryption: None,
            enable_data_whitening: None,
            set_ftl_region: None,
            device_id: None,
        }
    }
}

pub fn nand_device_init(nand: &mut NandDevice) {
    let dev = device::device_init(crate::fourcc(b"NAND"), "NAND");
    nand.device_id = Some(device::device_register(dev));
}

pub fn nand_device_cleanup(_nand: &mut NandDevice) {}

pub fn nand_device_register(nand: &mut NandDevice) -> u32 {
    let dev = device::device_init(nand.fourcc, &nand.name);
    nand.device_id = Some(device::device_register(dev));
    SUCCESS
}

pub fn nand_device_unregister(nand: &mut NandDevice) {
    if let Some(id) = nand.device_id.take() {
        device::device_unregister(id);
    }
}

pub fn nand_device_read_single_page(
    dev: &mut NandDevice,
    chip: u32,
    block: u32,
    page: u32,
    buffer: &mut [u8],
    spare: Option<&mut [u8]>,
    disable_aes: u32,
) -> u32 {
    match dev.read_single_page {
        Some(f) => f(dev, chip, block, page, buffer, spare, disable_aes),
        None => ENOENT,
    }
}

pub fn nand_device_write_single_page(
    dev: &mut NandDevice,
    chip: u32,
    block: u32,
    page: u32,
    buffer: &mut [u8],
    spare: Option<&mut [u8]>,
) -> u32 {
    match dev.write_single_page {
        Some(f) => f(dev, chip, block, page, buffer, spare),
        None => ENOENT,
    }
}

pub fn nand_device_erase_single_block(dev: &mut NandDevice, chip: u32, block: u32) -> u32 {
    match dev.erase_single_block {
        Some(f) => f(dev, chip, block),
        None => ENOENT,
    }
}

pub fn nand_device_get_info(
    dev: &mut NandDevice,
    item: DeviceInfo,
    result: &mut [u8],
) -> u32 {
    match dev.device_id {
        Some(id) => device::device_get_info(id, item, result),
        None => ENOENT,
    }
}

fn get_u32(dev: &mut NandDevice, item: DeviceInfo) -> Option<u32> {
    let mut b = [0u8; 4];
    if succeeded(nand_device_get_info(dev, item, &mut b)) {
        Some(u32::from_ne_bytes(b))
    } else {
        None
    }
}

pub fn nand_device_read_special_page(
    dev: &mut NandDevice,
    ce: u32,
    page_sig: &[u8; 16],
    out: Option<&mut [u8]>,
    amt_out: usize,
) -> u32 {
    let bytes_per_page = match get_u32(dev, DeviceInfo::BytesPerPage) {
        Some(v) => v as usize,
        None => return EINVAL,
    };
    let blocks_per_ce = match get_u32(dev, DeviceInfo::BlocksPerCE) {
        Some(v) => v as usize,
        None => return EINVAL,
    };
    let pages_per_block = match get_u32(dev, DeviceInfo::PagesPerBlock) {
        Some(v) => v as usize,
        None => return EINVAL,
    };
    let blocks_per_bank = match get_u32(dev, DeviceInfo::BlocksPerBankDw) {
        Some(v) => v as usize,
        None => return EINVAL,
    };
    let mut bank_space_bytes = [0u8; 2];
    if failed(nand_device_get_info(
        dev,
        DeviceInfo::BankAddressSpace,
        &mut bank_space_bytes,
    )) {
        return EINVAL;
    }
    let bank_address_space = u16::from_ne_bytes(bank_space_bytes) as usize;

    let mut buffer = vec![0u8; bytes_per_page];
    let lowest_block = blocks_per_ce.saturating_sub(blocks_per_ce / 10);
    let mut out = out;
    let mut block = blocks_per_ce;
    while block > lowest_block {
        block -= 1;
        let mut bad_block_count = 0;
        for page in 0..pages_per_block {
            let physical_block =
                (block / blocks_per_bank) * bank_address_space + (block % blocks_per_bank);
            if bad_block_count > 2 {
                util::buffer_printf(&format!(
                    "vfl: read_special_page - too many bad pages, skipping block {}\r\n",
                    block
                ));
                break;
            }
            let ret = nand_device_read_single_page(
                dev,
                ce,
                physical_block as u32,
                page as u32,
                &mut buffer,
                None,
                0,
            );
            if ret != 0 {
                if ret == 1 {
                    util::buffer_printf(&format!(
                        "vfl: read_special_page - found 'badBlock' on ce {}, page {}\r\n",
                        ce,
                        block * pages_per_block + page
                    ));
                    bad_block_count += 1;
                }
                util::buffer_printf(&format!(
                    "vfl: read_special_page - skipping ce {}, page {}\r\n",
                    ce,
                    block * pages_per_block + page
                ));
                continue;
            }
            if buffer.len() >= 16 && &buffer[..16] == page_sig {
                if let Some(dst) = out.as_deref_mut() {
                    if buffer.len() >= 0x38 + 8 {
                        let amt = u64::from_le_bytes(buffer[0x68..0x70].try_into().unwrap())
                            as usize;
                        let amt = amt.min(amt_out).min(dst.len());
                        if amt > 0 && 0x38 + amt <= buffer.len() {
                            dst[..amt].copy_from_slice(&buffer[0x38..0x38 + amt]);
                        }
                    }
                }
                return SUCCESS;
            }
        }
    }
    let _ = DMA_ALIGN;
    let _ = amt_out;
    ENOENT
}

pub fn nand_device_enable_encryption(dev: &mut NandDevice, enabled: i32) -> u32 {
    match dev.enable_encryption {
        Some(f) => f(dev, enabled),
        None => ENOENT,
    }
}

pub fn nand_device_enable_data_whitening(dev: &mut NandDevice, enabled: i32) -> u32 {
    match dev.enable_data_whitening {
        Some(f) => f(dev, enabled),
        None => ENOENT,
    }
}

pub fn nand_device_set_ftl_region(
    dev: &mut NandDevice,
    lpn: u32,
    a2: u32,
    count: u32,
    buf: *mut u8,
) -> u32 {
    match dev.set_ftl_region {
        Some(f) => {
            f(lpn, a2, count, buf);
            SUCCESS
        }
        None => ENOENT,
    }
}

/// Adapter for a boxed NandDevice exposing DeviceOps.
pub struct NandDeviceRef {
    pub inner: Arc<crate::alloc::sync::Mutex<NandDevice>>,
}

impl DeviceOps for NandDeviceRef {
    fn get_info(&mut self, _item: DeviceInfo, _result: &mut [u8]) -> u32 {
        ENOENT
    }
}
