//! Parallel CFI NOR flash driver (port of `nor-cfi/nor.c`).
//!
//! The original driver accesses the chip through 16-bit memory-mapped
//! registers at `NOR` (0x24000000).  The register access is isolated in the
//! [`hal`] module so the driver can be exercised on hosts or on platforms with
//! a different mapping without touching the algorithm.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::error::*;
use crate::mtd;
use crate::util;

// ---------------------------------------------------------------------------
// hardware/nor.h constants
// ---------------------------------------------------------------------------

pub const NOR_BASE: u32 = 0x2400_0000;
pub const NOR_COMMAND: u32 = 0xAAAA;
pub const LOCK: u32 = 0x5554;
pub const VENDOR: u32 = 0;
pub const DEVICE: u32 = 2;

pub const DATA_MODE: u16 = 0xFFFF;
pub const COMMAND_UNLOCK: u16 = 0xAAAA;
pub const COMMAND_LOCK: u16 = 0xF0F0;
pub const COMMAND_IDENTIFY: u16 = 0x9090;
pub const COMMAND_WRITE: u16 = 0xA0A0;
pub const COMMAND_ERASE: u16 = 0x8080;
pub const ERASE_DATA: u16 = 0x3030;
pub const LOCK_UNLOCK: u16 = 0x5555;

pub const NOR_BLOCK_SIZE: u32 = 4096;
pub const NOR_TOTAL_SIZE: i64 = 16 * 1024 * 1024;

// ---------------------------------------------------------------------------
// Weak hardware adapter
// ---------------------------------------------------------------------------

pub mod hal {
    //! Hardware access hooks.  The default implementation performs volatile
    //! 16-bit MMIO at [`super::NOR_BASE`].
    #[cfg(all(feature = "bare-metal", target_os = "none"))]
    #[allow(unused_imports)]
    use crate::bare_prelude::*;

    use super::NOR_BASE;
    use crate::alloc::sync::{Mutex, OnceLock};

    pub trait NorCfiHal: Send {
        fn read16(&mut self, offset: u32) -> u16;
        fn write16(&mut self, offset: u32, value: u16);
        fn delay_us(&mut self, us: u64);
    }

    pub struct MmioHal {
        pub base: u32,
    }

    impl NorCfiHal for MmioHal {
        fn read16(&mut self, offset: u32) -> u16 {
            unsafe { crate::platforms::mmio::read16(self.base.wrapping_add(offset) as usize) }
        }

        fn write16(&mut self, offset: u32, value: u16) {
            unsafe { crate::platforms::mmio::write16(self.base.wrapping_add(offset) as usize, value) }
        }

        fn delay_us(&mut self, _us: u64) {}
    }

    fn slot() -> &'static Mutex<Box<dyn NorCfiHal>> {
        static SLOT: OnceLock<Mutex<Box<dyn NorCfiHal>>> = OnceLock::new();
        SLOT.get_or_init(|| Mutex::new(Box::new(MmioHal { base: NOR_BASE })))
    }

    /// Install a custom backend (mostly useful for tests or non-MMIO bridges).
    pub fn set_hal(hal: Box<dyn NorCfiHal>) {
        *slot().lock().unwrap() = hal;
    }

    /// Restore the default memory-mapped backend.
    pub fn reset_hal() {
        *slot().lock().unwrap() = Box::new(MmioHal { base: NOR_BASE });
    }

    pub(super) fn read16(offset: u32) -> u16 {
        slot().lock().unwrap().read16(offset)
    }

    pub(super) fn write16(offset: u32, value: u16) {
        slot().lock().unwrap().write16(offset, value)
    }

    pub(super) fn delay_us(us: u64) {
        slot().lock().unwrap().delay_us(us)
    }
}

// ---------------------------------------------------------------------------
// Driver
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
pub struct NorCfiDevice {
    pub vendor: u32,
    pub device: u32,
    pub write_enabled: i32,
}

impl NorCfiDevice {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn prepare(&mut self) -> u32 {
        SUCCESS
    }

    pub fn finish(&mut self) {}

    /// Port of `nor_device_init` (without the MTD registration side effect).
    pub fn init(&mut self) -> u32 {
        self.write_enabled = 0;

        hal::write16(NOR_COMMAND, COMMAND_UNLOCK);
        hal::write16(LOCK, LOCK_UNLOCK);

        hal::write16(NOR_COMMAND, COMMAND_IDENTIFY);
        let _ = hal::read16(0);
        let _ = hal::read16(0);

        self.vendor = hal::read16(VENDOR) as u32;
        self.device = hal::read16(DEVICE) as u32;

        hal::write16(NOR_COMMAND, COMMAND_LOCK);
        hal::write16(0, DATA_MODE);
        let _ = hal::read16(0);
        let _ = hal::read16(0);

        if self.vendor == 0 {
            util::buffer_printf("NOR not detected.\n");
            return ENOENT;
        }

        util::buffer_printf(&format!(
            "NOR vendor={:x}, device={:x}\r\n",
            self.vendor, self.device
        ));
        SUCCESS
    }

    fn erase_sector(&mut self, offset: u32) -> u32 {
        hal::write16(NOR_COMMAND, COMMAND_UNLOCK);
        hal::write16(LOCK, LOCK_UNLOCK);

        hal::write16(NOR_COMMAND, COMMAND_ERASE);

        hal::write16(NOR_COMMAND, COMMAND_UNLOCK);
        hal::write16(LOCK, LOCK_UNLOCK);

        hal::write16(offset, ERASE_DATA);

        loop {
            hal::delay_us(50000);
            if hal::read16(offset) != 0xFFFF {
                util::buffer_printf(&format!(
                    "failed to erase NOR sector: {:x} {:x}\r\n",
                    hal::read16(offset),
                    hal::read16(0x2000_0000)
                ));
            } else {
                break;
            }
        }

        SUCCESS
    }

    fn write_short(&mut self, offset: u32, data: u16) -> u32 {
        hal::write16(NOR_COMMAND, COMMAND_UNLOCK);
        hal::write16(LOCK, LOCK_UNLOCK);

        hal::write16(NOR_COMMAND, COMMAND_WRITE);
        hal::write16(offset, data);

        loop {
            hal::delay_us(40);
            if hal::read16(offset) != data {
                util::buffer_printf("failed to write to NOR\r\n");
            } else {
                break;
            }
        }

        SUCCESS
    }

    /// Read `dest.len()` bytes starting at byte offset `off`.
    ///
    /// The C implementation reads 16 bits at a time and writes the low byte
    /// of a trailing half-word; this is reproduced exactly.
    pub fn read(&mut self, dest: &mut [u8], mut off: u64) -> u32 {
        let amt = dest.len();
        let mut pos = 0usize;
        while amt - pos >= 2 {
            let word = hal::read16(off as u32);
            let bytes = word.to_le_bytes();
            dest[pos] = bytes[0];
            dest[pos + 1] = bytes[1];
            pos += 2;
            off += 2;
        }
        if pos < amt {
            let last = hal::read16(off as u32);
            dest[pos] = last.to_le_bytes()[0];
        }
        success_value(amt as u32)
    }

    /// Read without converting the byte count return into the MTD convention.
    fn read_raw(&mut self, dest: &mut [u8], off: u64) -> u32 {
        let _ = self.read(dest, off);
        SUCCESS
    }

    pub fn write(&mut self, src: &[u8], off: u64) -> u32 {
        let amt = src.len() as u64;
        let start_sector = (off / NOR_BLOCK_SIZE as u64) as u32;
        let end_sector = ((off + amt) / NOR_BLOCK_SIZE as u64) as u32;
        let num_sectors = (end_sector - start_sector + 1) as usize;
        let mut sectors = vec![0u8; NOR_BLOCK_SIZE as usize * num_sectors];
        self.read_raw(
            &mut sectors,
            start_sector as u64 * NOR_BLOCK_SIZE as u64,
        );

        let offset_from_start = (off - start_sector as u64 * NOR_BLOCK_SIZE as u64) as usize;
        if offset_from_start + src.len() <= sectors.len() {
            sectors[offset_from_start..offset_from_start + src.len()].copy_from_slice(src);
        }

        for i in 0..num_sectors {
            let sector_offset = (i as u32 + start_sector) * NOR_BLOCK_SIZE;
            let ret = self.erase_sector(sector_offset);
            if failed(ret) {
                return ret;
            }
            let base = i * NOR_BLOCK_SIZE as usize;
            let mut j = 0usize;
            while j < NOR_BLOCK_SIZE as usize {
                let word = u16::from_le_bytes([sectors[base + j], sectors[base + j + 1]]);
                let ret = self.write_short(sector_offset + j as u32, word);
                if failed(ret) {
                    return ret;
                }
                j += 2;
            }
        }

        SUCCESS
    }

    pub fn size(&mut self) -> i64 {
        NOR_TOTAL_SIZE
    }

    pub fn block_size(&mut self) -> i64 {
        NOR_BLOCK_SIZE as i64
    }
}

impl crate::mtd::MtdOps for NorCfiDevice {
    fn prepare(&mut self) -> u32 {
        NorCfiDevice::prepare(self)
    }

    fn finish(&mut self) {
        NorCfiDevice::finish(self)
    }

    fn read(&mut self, off: u64, buf: &mut [u8]) -> u32 {
        NorCfiDevice::read(self, buf, off)
    }

    fn write(&mut self, off: u64, buf: &[u8]) -> u32 {
        NorCfiDevice::write(self, buf, off)
    }

    fn size(&mut self) -> i64 {
        NorCfiDevice::size(self)
    }

    fn block_size(&mut self) -> i64 {
        NorCfiDevice::block_size(self)
    }
}

// ---------------------------------------------------------------------------
// MTD / boot integration adapter
// ---------------------------------------------------------------------------

/// MTD driver adapter.  Adjust this block if the MTD registration contract
/// changes.
pub mod adapter {
    #[cfg(all(feature = "bare-metal", target_os = "none"))]
    #[allow(unused_imports)]
    use crate::bare_prelude::*;
    use super::*;
    use crate::mtd::{self, Mtd, MtdOps, MtdUsage};

    pub const NOR_FOURCC: u32 = crate::fourcc(b"NOR\0");
    pub const NOR_NAME: &str = "SPI NOR Flash";

    /// Initialize the CFI NOR and register it as the boot-images MTD.
    pub fn init() -> u32 {
        let mut dev = NorCfiDevice::new();
        let ret = dev.init();
        if failed(ret) {
            return ret;
        }
        mtd::mtd_register(Mtd::new(
            NOR_FOURCC,
            NOR_NAME,
            MtdUsage::BootImages,
            Box::new(dev),
        ));
        let _ = crate::images::images_setup();
        let _ = crate::nvram::nvram_setup();
        let _ = crate::syscfg::syscfg_setup();
        SUCCESS
    }

    /// Convenience alias when the caller wants the shared MTD handle.
    pub fn register(dev: NorCfiDevice) -> crate::alloc::sync::Arc<crate::alloc::sync::Mutex<Mtd>> {
        let mtd: Mtd = Mtd::new(
            NOR_FOURCC,
            NOR_NAME,
            MtdUsage::BootImages,
            Box::new(dev) as Box<dyn MtdOps>,
        );
        mtd::register_mtd_device(mtd)
    }
}

/// Port of the C `nor_init` boot entry point.
pub fn nor_init() -> u32 {
    adapter::init()
}

pub fn register_commands() {
    mtd::register_commands();
}
