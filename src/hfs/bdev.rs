//! Block-device backed HFS+ I/O (port of `hfs/bdev.c`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use core::cell::RefCell;
use crate::alloc::rc::Rc;

pub use crate::hfs::common::IoFunc;
use crate::hfs::volume::{close_volume, open_volume, Volume};

struct SharedBlockIo {
    inner: Rc<RefCell<Box<dyn crate::bdev::BlockIo>>>,
}

impl IoFunc for SharedBlockIo {
    fn read(&mut self, offset: u64, buf: &mut [u8]) -> bool {
        self.inner.borrow_mut().read_at(offset, buf)
    }

    fn write(&mut self, offset: u64, buf: &[u8]) -> bool {
        self.inner.borrow_mut().write_at(offset, buf)
    }

    fn size(&self) -> Option<u64> {
        let mut io = self.inner.borrow_mut();
        let len = io.length();
        Some(len)
    }
}

/// Wrap a root-crate `BlockIo` in the HFS+ `IoFunc` interface.
pub fn bdevio_open(io: Box<dyn crate::bdev::BlockIo>) -> Box<dyn IoFunc> {
    Box::new(SharedBlockIo {
        inner: Rc::new(RefCell::new(io)),
    })
}

pub fn bdevio_close(io: Box<dyn IoFunc>) {
    io.close();
}

pub struct BdevfsDevice {
    pub io: Box<dyn IoFunc>,
    pub volume: Volume,
    pub handle: usize,
}

impl BdevfsDevice {
    pub fn volume(&mut self) -> &mut Volume {
        &mut self.volume
    }

    pub fn open_volume(&mut self) -> &mut Volume {
        &mut self.volume
    }
}

/// Open an HFS+ filesystem on `(dev_idx, part_idx)` and mount its volume.
pub fn bdevfs_open(dev_idx: i32, part_idx: i32) -> Option<BdevfsDevice> {
    let block_io = crate::bdev::open_partition_io(dev_idx, part_idx)?;
    let shared = Rc::new(RefCell::new(block_io));
    let volume_io = Box::new(SharedBlockIo {
        inner: shared.clone(),
    });
    let device_io = Box::new(SharedBlockIo { inner: shared });
    let volume = match open_volume(volume_io) {
        Some(v) => v,
        None => return None,
    };
    Some(BdevfsDevice {
        io: device_io,
        volume,
        handle: dev_idx as usize,
    })
}

pub fn bdevfs_close(device: BdevfsDevice) {
    let BdevfsDevice { io, volume, .. } = device;
    close_volume(volume);
    bdevio_close(io);
}
