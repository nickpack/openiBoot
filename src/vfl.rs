//! VFL (Virtual Flash Layer) abstraction (port of `vfl.c` / `vfl.h`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::error::*;
use crate::nand::{self, NandDevice};
use crate::util;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum VflInfo {
    PagesPerBlockTotalBanks = 0,
    SomethingFromVFLCxt = 1,
    FtlType = 2,
    BytesPerPageFtl = 3,
    MetaBytes0xC = 4,
    Unkn20_1 = 5,
    TotalBanks = 6,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VflSignatureStyle {
    Old = 0x64,
    New = 0x65,
}

/// VFL driver operations. Implemented by the standard VFL and VSVFL ports.
pub trait VflOps: Send {
    fn open(&mut self, _dev: &mut NandDevice) -> u32 {
        ENOENT
    }
    fn close(&mut self) {}
    fn get_device(&mut self) -> *mut NandDevice {
        core::ptr::null_mut()
    }
    fn get_stats(&mut self, _size: &mut u32) -> *mut *mut u8 {
        core::ptr::null_mut()
    }
    fn read_single_page(
        &mut self,
        _page: u32,
        _buffer: &mut [u8],
        _spare: Option<&mut [u8]>,
        _empty_ok: i32,
        _refresh: Option<&mut i32>,
        _disable_aes: u32,
    ) -> u32 {
        ENOENT
    }
    fn write_single_page(
        &mut self,
        _page: u32,
        _buffer: &mut [u8],
        _spare: Option<&mut [u8]>,
        _scrub: i32,
    ) -> u32 {
        ENOENT
    }
    fn erase_single_block(&mut self, _block: u32, _replace_bad_block: i32) -> u32 {
        ENOENT
    }
    fn write_context(&mut self, _control_block: &mut [u16; 3]) -> u32 {
        ENOENT
    }
    fn get_ftl_ctrl_block(&mut self) -> Option<&mut [u16; 3]> {
        None
    }
    fn get_info(&mut self, _item: VflInfo, _result: &mut [u8]) -> u32 {
        ENOENT
    }
}

pub struct VflDevice {
    pub ops: Option<Box<dyn VflOps>>,
}

impl VflDevice {
    pub fn new() -> Self {
        VflDevice { ops: None }
    }

    pub fn with_ops(ops: Box<dyn VflOps>) -> Self {
        VflDevice { ops: Some(ops) }
    }

    pub fn open(&mut self, dev: &mut NandDevice) -> u32 {
        match self.ops.as_mut() {
            Some(o) => o.open(dev),
            None => ENOENT,
        }
    }
    pub fn close(&mut self) {
        if let Some(o) = self.ops.as_mut() {
            o.close();
        }
    }
    pub fn read_single_page(
        &mut self,
        page: u32,
        buffer: &mut [u8],
        spare: Option<&mut [u8]>,
        empty_ok: i32,
        refresh: Option<&mut i32>,
        disable_aes: u32,
    ) -> u32 {
        match self.ops.as_mut() {
            Some(o) => o.read_single_page(page, buffer, spare, empty_ok, refresh, disable_aes),
            None => ENOENT,
        }
    }
    pub fn write_single_page(
        &mut self,
        page: u32,
        buffer: &mut [u8],
        spare: Option<&mut [u8]>,
        scrub: i32,
    ) -> u32 {
        match self.ops.as_mut() {
            Some(o) => o.write_single_page(page, buffer, spare, scrub),
            None => ENOENT,
        }
    }
    pub fn erase_single_block(&mut self, block: u32, replace_bad_block: i32) -> u32 {
        match self.ops.as_mut() {
            Some(o) => o.erase_single_block(block, replace_bad_block),
            None => ENOENT,
        }
    }
    pub fn write_context(&mut self, cb: &mut [u16; 3]) -> u32 {
        match self.ops.as_mut() {
            Some(o) => o.write_context(cb),
            None => ENOENT,
        }
    }
    pub fn get_ftl_ctrl_block(&mut self) -> *mut u16 {
        match self.ops.as_mut() {
            Some(o) => match o.get_ftl_ctrl_block() {
                Some(cb) => cb.as_mut_ptr(),
                None => core::ptr::null_mut(),
            },
            None => core::ptr::null_mut(),
        }
    }
    pub fn get_info(&mut self, item: VflInfo, result: &mut [u8]) -> u32 {
        match self.ops.as_mut() {
            Some(o) => o.get_info(item, result),
            None => ENOENT,
        }
    }
    pub fn get_stats(&mut self, size: &mut u32) -> *mut *mut u8 {
        match self.ops.as_mut() {
            Some(o) => o.get_stats(size),
            None => core::ptr::null_mut(),
        }
    }
    pub fn get_device(&mut self) -> *mut NandDevice {
        match self.ops.as_mut() {
            Some(o) => o.get_device(),
            None => core::ptr::null_mut(),
        }
    }
}

impl Default for VflDevice {
    fn default() -> Self {
        Self::new()
    }
}

pub fn vfl_init(vfl: &mut VflDevice) {
    vfl.ops = None;
}

pub fn vfl_allocate() -> Box<VflDevice> {
    Box::new(VflDevice::new())
}

pub fn vfl_cleanup(_vfl: &mut VflDevice) {}

pub fn vfl_open(vfl: &mut VflDevice, dev: &mut NandDevice) -> u32 {
    vfl.open(dev)
}

pub fn vfl_close(vfl: &mut VflDevice) {
    vfl.close();
}

pub fn vfl_read_single_page(
    vfl: &mut VflDevice,
    page: u32,
    buffer: &mut [u8],
    spare: Option<&mut [u8]>,
    empty_ok: i32,
    refresh: Option<&mut i32>,
    disable_aes: u32,
) -> u32 {
    vfl.read_single_page(page, buffer, spare, empty_ok, refresh, disable_aes)
}

pub fn vfl_write_single_page(
    vfl: &mut VflDevice,
    page: u32,
    buffer: &mut [u8],
    spare: Option<&mut [u8]>,
    scrub: i32,
) -> u32 {
    vfl.write_single_page(page, buffer, spare, scrub)
}

pub fn vfl_erase_single_block(vfl: &mut VflDevice, block: u32, replace: i32) -> u32 {
    vfl.erase_single_block(block, replace)
}

pub fn vfl_write_context(vfl: &mut VflDevice, cb: &mut [u16; 3]) -> u32 {
    vfl.write_context(cb)
}

pub fn vfl_get_ftl_ctrl_block(vfl: &mut VflDevice) -> *mut u16 {
    vfl.get_ftl_ctrl_block()
}

pub fn vfl_get_info(vfl: &mut VflDevice, item: VflInfo, result: &mut [u8]) -> u32 {
    vfl.get_info(item, result)
}

/// Port of `vfl_detect`. The caller supplies factory functions because the
/// concrete VFL/VSVFL implementations live in the driver modules.
pub fn vfl_detect(
    vfl_out: &mut Option<Box<VflDevice>>,
    nand: &mut NandDevice,
    sign: VflSignatureStyle,
    make_old: fn() -> Box<VflDevice>,
    make_new: fn() -> Box<VflDevice>,
) -> u32 {
    let mut sigbuf = [0u8; 264];
    let ret = match sign {
        VflSignatureStyle::Old => {
            util::buffer_printf("vfl: Old-style signature not supported.\r\n");
            return ENOENT;
        }
        VflSignatureStyle::New => {
            let sig_len = sigbuf.len();
            nand::nand_device_read_special_page(
                nand,
                0,
                b"NANDDRIVERSIGN\0\0",
                Some(&mut sigbuf),
                sig_len,
            )
        }
    };
    if failed(ret) {
        return ret;
    }
    if sigbuf[3] != b'C' || sigbuf[1] > b'1' || sigbuf[2] > b'1' || sigbuf[4] > 6 {
        util::buffer_printf("vfl: Incompatible signature.\r\n");
        return ENOENT;
    }
    let flags = u32::from_ne_bytes(sigbuf[4..8].try_into().unwrap());
    if flags & 0x10000 != 0 {
        let _ = nand::nand_device_enable_data_whitening(nand, 1);
    }
    if sigbuf[1] == b'1' {
        util::buffer_printf("vfl: Detected VSVFL.\r\n");
        let mut v = make_new();
        if sign != VflSignatureStyle::New {
            crate::util::system_panic("vfl: VSVFL requires new signature!\r\n");
        }
        let r = v.open(nand);
        *vfl_out = Some(v);
        r
    } else if sigbuf[1] == b'0' {
        util::buffer_printf("vfl: Detected old-style VFL.\r\n");
        let mut v = make_old();
        let r = v.open(nand);
        *vfl_out = Some(v);
        r
    } else {
        util::buffer_printf("vfl: No valid VFL signature found!\r\n");
        ENOENT
    }
}
