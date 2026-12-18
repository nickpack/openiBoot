//! Flash Translation Layer abstraction (port of `ftl.c` / `ftl.h`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::error::*;
use crate::mtd::{self, Mtd, MtdOps, MtdUsage};
use crate::util;
use crate::vfl::VflDevice;
use crate::alloc::sync::{Arc, Mutex};

pub trait FtlOps: Send {
    fn open(&mut self, _vfl: &mut VflDevice) -> u32 {
        ENOENT
    }
    fn close(&mut self) {}
    fn read_single_page(&mut self, _page: u32, _buffer: &mut [u8]) -> u32 {
        ENOENT
    }
    fn write_single_page(&mut self, _page: u32, _buffer: &mut [u8]) -> u32 {
        ENOENT
    }
}

pub struct FtlCore {
    pub ops: Option<Box<dyn FtlOps>>,
    pub block_size: usize,
}

pub struct FtlDevice {
    pub block_size: u32,
    pub core: Arc<Mutex<FtlCore>>,
    pub mtd: Option<Arc<Mutex<Mtd>>>,
}

impl FtlDevice {
    pub fn new(block_size: u32, ops: Box<dyn FtlOps>) -> Self {
        FtlDevice {
            block_size,
            core: Arc::new(Mutex::new(FtlCore {
                ops: Some(ops),
                block_size: block_size as usize,
            })),
            mtd: None,
        }
    }

    pub fn from_core(block_size: u32, core: Arc<Mutex<FtlCore>>) -> Self {
        FtlDevice {
            block_size,
            core,
            mtd: None,
        }
    }

    pub fn open(&mut self, vfl: &mut VflDevice) -> u32 {
        match self.core.lock().unwrap().ops.as_mut() {
            Some(o) => o.open(vfl),
            None => ENOENT,
        }
    }

    pub fn close(&mut self) {
        if let Some(o) = self.core.lock().unwrap().ops.as_mut() {
            o.close();
        }
    }

    pub fn read_single_page(&mut self, page: u32, buffer: &mut [u8]) -> u32 {
        match self.core.lock().unwrap().ops.as_mut() {
            Some(o) => o.read_single_page(page, buffer),
            None => ENOENT,
        }
    }

    pub fn write_single_page(&mut self, page: u32, buffer: &mut [u8]) -> u32 {
        match self.core.lock().unwrap().ops.as_mut() {
            Some(o) => o.write_single_page(page, buffer),
            None => ENOENT,
        }
    }
}

struct FtlMtdOps {
    core: Arc<Mutex<FtlCore>>,
}

impl FtlMtdOps {
    fn block_size(&self) -> usize {
        self.core.lock().unwrap().block_size
    }
}

impl MtdOps for FtlMtdOps {
    fn prepare(&mut self) -> u32 {
        SUCCESS
    }

    fn read(&mut self, off: u64, dest: &mut [u8]) -> u32 {
        let block_size = FtlMtdOps::block_size(self);
        if block_size == 0 {
            return EIO;
        }
        let mut core = self.core.lock().unwrap();
        let ops = match core.ops.as_mut() {
            Some(o) => o,
            None => return ENOENT,
        };
        let mut cur_loc = 0usize;
        let mut cur_page = (off / block_size as u64) as u32;
        let mut to_read = dest.len();
        let mut page_offset = (off - (cur_page as u64 * block_size as u64)) as usize;
        let mut tbuf = vec![0u8; block_size];
        while to_read > 0 {
            let this_amt = to_read.min(block_size - page_offset);
            let ret = ops.read_single_page(cur_page, &mut tbuf);
            if failed(ret) {
                return ret;
            }
            dest[cur_loc..cur_loc + this_amt]
                .copy_from_slice(&tbuf[page_offset..page_offset + this_amt]);
            cur_loc += this_amt;
            to_read -= this_amt;
            page_offset = 0;
            cur_page += 1;
        }
        dest.len() as u32
    }

    fn write(&mut self, off: u64, src: &[u8]) -> u32 {
        let block_size = FtlMtdOps::block_size(self);
        if block_size == 0 {
            return EIO;
        }
        let mut core = self.core.lock().unwrap();
        let ops = match core.ops.as_mut() {
            Some(o) => o,
            None => return ENOENT,
        };
        let mut cur_loc = 0usize;
        let mut cur_page = (off / block_size as u64) as u32;
        let mut to_write = src.len();
        let mut page_offset = (off - (cur_page as u64 * block_size as u64)) as usize;
        let mut tbuf = vec![0u8; block_size];
        while to_write > 0 {
            let this_amt = to_write.min(block_size - page_offset);
            tbuf.fill(0);
            let ret = ops.read_single_page(cur_page, &mut tbuf);
            if failed(ret) {
                return ret;
            }
            tbuf[page_offset..page_offset + this_amt]
                .copy_from_slice(&src[cur_loc..cur_loc + this_amt]);
            let ret = ops.write_single_page(cur_page, &mut tbuf);
            if failed(ret) {
                return ret;
            }
            cur_loc += this_amt;
            to_write -= this_amt;
            page_offset = 0;
            cur_page += 1;
        }
        src.len() as u32
    }

    fn size(&mut self) -> i64 {
        -1
    }

    fn block_size(&mut self) -> i64 {
        FtlMtdOps::block_size(self) as i64
    }
}

pub fn ftl_init(dev: &mut FtlDevice) -> u32 {
    let mtd_dev = Mtd::new(
        crate::fourcc(b"FTL\0"),
        "FTL Layer",
        MtdUsage::Filesystem,
        Box::new(FtlMtdOps {
            core: dev.core.clone(),
        }),
    );
    let handle = mtd::register_mtd_device(mtd_dev);
    dev.mtd = Some(handle);
    SUCCESS
}

pub fn ftl_cleanup(dev: &mut FtlDevice) {
    if let Some(m) = dev.mtd.take() {
        mtd::mtd_unregister(&m);
    }
}

pub fn ftl_register(dev: &mut FtlDevice) -> u32 {
    if dev.mtd.is_none() {
        ftl_init(dev)
    } else {
        SUCCESS
    }
}

pub fn ftl_unregister(dev: &mut FtlDevice) {
    ftl_cleanup(dev);
}

pub fn ftl_open(dev: &mut FtlDevice, vfl: &mut VflDevice) -> u32 {
    dev.open(vfl)
}

pub fn ftl_close(dev: &mut FtlDevice) {
    dev.close();
}

pub fn ftl_read_single_page(dev: &mut FtlDevice, page: u32, buffer: &mut [u8]) -> u32 {
    dev.read_single_page(page, buffer)
}

pub fn ftl_write_single_page(dev: &mut FtlDevice, page: u32, buffer: &mut [u8]) -> u32 {
    dev.write_single_page(page, buffer)
}

/// Port of `ftl_detect`; the concrete YAFTL factory is supplied by the caller.
pub fn ftl_detect_with(
    dev_out: &mut Option<Box<FtlDevice>>,
    vfl: &mut VflDevice,
    make: fn() -> Box<FtlDevice>,
) -> u32 {
    let mut d = make();
    let r = d.open(vfl);
    if failed(r) {
        util::buffer_printf("ftl: Failed to open FTL.\r\n");
        return r;
    }
    if let Some(m) = d.mtd.as_ref() {
        let _ = m;
    } else {
        let _ = ftl_register(&mut d);
    }
    *dev_out = Some(d);
    SUCCESS
}
