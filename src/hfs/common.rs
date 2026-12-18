//! Common HFS+ definitions and helpers (port of `includes/hfs/common.h`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::hfs::rawfile::RawFile;

pub const TRUE: i32 = 1;
pub const FALSE: i32 = 0;

pub const TIME_OFFSET_FROM_UNIX: u32 = 2082844800;

pub fn apple_to_unix_time(t: u32) -> u32 {
    t.wrapping_sub(TIME_OFFSET_FROM_UNIX)
}

pub fn unix_to_apple_time(t: u32) -> u32 {
    t.wrapping_add(TIME_OFFSET_FROM_UNIX)
}

/// Unified I/O abstraction used throughout the HFS+ subsystem. This replaces
/// the C `io_func` function-pointer struct.
pub trait IoFunc {
    fn read(&mut self, offset: u64, buf: &mut [u8]) -> bool;
    fn write(&mut self, offset: u64, buf: &[u8]) -> bool;

    /// Close hook. Default does nothing; owned Rust representations are freed
    /// by dropping the box.
    fn close(self: Box<Self>) {}

    /// Access the underlying `RawFile`, if this is a raw-file I/O object.
    fn as_raw_file(&mut self) -> Option<&mut RawFile> {
        None
    }

    /// Total logical size of this stream, when known.
    fn size(&self) -> Option<u64> {
        None
    }
}

pub const fn swap_u16(v: u16) -> u16 {
    v.swap_bytes()
}

pub const fn swap_u32(v: u32) -> u32 {
    v.swap_bytes()
}

pub const fn swap_u64(v: u64) -> u64 {
    v.swap_bytes()
}

// Big-endian on-disk accessors (the host is little-endian, matching FLIPENDIAN).
#[inline]
pub fn be_u16(b: &[u8]) -> u16 {
    u16::from_be_bytes([b[0], b[1]])
}

#[inline]
pub fn be_i16(b: &[u8]) -> i16 {
    i16::from_be_bytes([b[0], b[1]])
}

#[inline]
pub fn be_u32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

#[inline]
pub fn be_i32(b: &[u8]) -> i32 {
    i32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

#[inline]
pub fn be_u64(b: &[u8]) -> u64 {
    u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}

#[inline]
pub fn le_u16(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}

#[inline]
pub fn le_u32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

#[inline]
pub fn le_u64(b: &[u8]) -> u64 {
    u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}

#[inline]
pub fn put_be_u16(b: &mut [u8], v: u16) {
    b[..2].copy_from_slice(&v.to_be_bytes());
}

#[inline]
pub fn put_be_i16(b: &mut [u8], v: i16) {
    b[..2].copy_from_slice(&v.to_be_bytes());
}

#[inline]
pub fn put_be_u32(b: &mut [u8], v: u32) {
    b[..4].copy_from_slice(&v.to_be_bytes());
}

#[inline]
pub fn put_be_i32(b: &mut [u8], v: i32) {
    b[..4].copy_from_slice(&v.to_be_bytes());
}

#[inline]
pub fn put_be_u64(b: &mut [u8], v: u64) {
    b[..8].copy_from_slice(&v.to_be_bytes());
}

#[inline]
pub fn put_le_u16(b: &mut [u8], v: u16) {
    b[..2].copy_from_slice(&v.to_le_bytes());
}

#[inline]
pub fn put_le_u32(b: &mut [u8], v: u32) {
    b[..4].copy_from_slice(&v.to_le_bytes());
}

#[inline]
pub fn put_le_u64(b: &mut [u8], v: u64) {
    b[..8].copy_from_slice(&v.to_le_bytes());
}

/// Read exactly `buf.len()` bytes at `offset`, returning false on failure.
pub fn io_read(io: &mut dyn IoFunc, offset: u64, buf: &mut [u8]) -> bool {
    io.read(offset, buf)
}

pub fn io_write(io: &mut dyn IoFunc, offset: u64, buf: &[u8]) -> bool {
    io.write(offset, buf)
}

/// C `ASSERT(x, m)` semantics: print an error if false, but keep going.
pub fn hfs_assert(cond: bool, msg: &str) {
    if !cond {
        crate::util::buffer_printf(&format!("error: {}\n", msg));
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::IoFunc;
    use core::cell::RefCell;
    use crate::alloc::rc::Rc;

    /// In-memory growable byte stream implementing `IoFunc` for tests.
    pub struct MemIo {
        pub data: Rc<RefCell<Vec<u8>>>,
    }

    impl MemIo {
        pub fn new(len: usize) -> Self {
            MemIo {
                data: Rc::new(RefCell::new(vec![0u8; len])),
            }
        }

        pub fn from_vec(data: Vec<u8>) -> Self {
            MemIo {
                data: Rc::new(RefCell::new(data)),
            }
        }

        pub fn from_shared(data: Rc<RefCell<Vec<u8>>>) -> Self {
            MemIo { data }
        }
    }

    impl IoFunc for MemIo {
        fn read(&mut self, offset: u64, buf: &mut [u8]) -> bool {
            let data = self.data.borrow();
            let Some(start) = usize::try_from(offset).ok() else {
                return false;
            };
            let Some(end) = start.checked_add(buf.len()) else {
                return false;
            };
            if end > data.len() {
                return false;
            }
            buf.copy_from_slice(&data[start..end]);
            true
        }

        fn write(&mut self, offset: u64, buf: &[u8]) -> bool {
            let mut data = self.data.borrow_mut();
            let Some(start) = usize::try_from(offset).ok() else {
                return false;
            };
            let Some(end) = start.checked_add(buf.len()) else {
                return false;
            };
            if end > data.len() {
                data.resize(end, 0);
            }
            data[start..end].copy_from_slice(buf);
            true
        }

        fn size(&self) -> Option<u64> {
            Some(self.data.borrow().len() as u64)
        }
    }
}
