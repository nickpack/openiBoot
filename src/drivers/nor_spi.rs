//! SPI NOR flash driver (port of `nor-spi/nor.c`).
//!
//! Supports the Apple NOR chips driven over the S5L/A4 SPI controller
//! (AT25DF081A, SST25*, SGS/Thomson and AMD parts).  SPI, GPIO chip-select and
//! timer access is isolated in the [`hal`] module so a platform port or test
//! harness can provide the actual bus.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::error::*;
use crate::util;

// ---------------------------------------------------------------------------
// hardware/nor.h constants
// ---------------------------------------------------------------------------

pub const NOR_SPI_READ: u8 = 0x03;
pub const NOR_SPI_WREN: u8 = 0x06;
pub const NOR_SPI_WRDI: u8 = 0x04;
pub const NOR_SPI_PRGM: u8 = 0x02;
pub const NOR_SPI_RDSR: u8 = 0x05;
pub const NOR_SPI_WRSR: u8 = 0x01;
pub const NOR_SPI_EWSR: u8 = 0x50;
pub const NOR_SPI_AIPG: u8 = 0xAD;
pub const NOR_SPI_ERSE_4KB: u8 = 0x20;
pub const NOR_SPI_JEDECID: u8 = 0x9F;

pub const NOR_SPI_SR_BUSY: u8 = 0;
pub const NOR_SPI_SR_WEL: u8 = 1;
pub const NOR_SPI_SR_BP0: u8 = 2;
pub const NOR_SPI_SR_BP1: u8 = 3;
pub const NOR_SPI_SR_BP2: u8 = 4;
pub const NOR_SPI_SR_BP3: u8 = 5;
pub const NOR_SPI_SR_AAI: u8 = 6;
pub const NOR_SPI_SR_BPL: u8 = 7;
pub const NOR_SPI_SR_BP_ALL: u8 = (1 << NOR_SPI_SR_BP0)
    | (1 << NOR_SPI_SR_BP1)
    | (1 << NOR_SPI_SR_BP2)
    | (1 << NOR_SPI_SR_BP3);

pub const NOR_T_BP: u32 = 10000;
pub const NOR_T_SE: u32 = 25000;
pub const NOR_TOTAL_SIZE: i64 = 16 * 1024 * 1024;

// Platform defaults for NOR_CS / NOR_SPI / NOR_MAX_READ.
pub const NOR_CS_S5L8720: u32 = 0x406;
pub const NOR_SPI_S5L8720: u32 = 1;
pub const NOR_MAX_READ_S5L8720: usize = 16;

pub const NOR_CS_S5L8920: u32 = 0x1204;
pub const NOR_SPI_S5L8920: u32 = 0;
pub const NOR_MAX_READ_S5L8920: usize = 4;

pub const NOR_CS_S5L8900: u32 = 0x400; // GPIO_SPI0_CS0_IPHONE; runtime default uses device helper
pub const NOR_SPI_S5L8900: u32 = 0;
pub const NOR_MAX_READ_S5L8900: usize = 16;

pub const NOR_CS_A4: u32 = 0x505;
pub const NOR_SPI_A4: u32 = 0;
pub const NOR_MAX_READ_A4: usize = 4;

/// Per-board NOR configuration (the C preprocessor selected one set).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NorSpiConfig {
    pub nor_cs: u32,
    pub nor_spi: u32,
    pub max_read: usize,
}

impl NorSpiConfig {
    pub const S5L8720: Self = Self {
        nor_cs: NOR_CS_S5L8720,
        nor_spi: NOR_SPI_S5L8720,
        max_read: NOR_MAX_READ_S5L8720,
    };
    pub const S5L8920: Self = Self {
        nor_cs: NOR_CS_S5L8920,
        nor_spi: NOR_SPI_S5L8920,
        max_read: NOR_MAX_READ_S5L8920,
    };
    pub const S5L8900: Self = Self {
        nor_cs: NOR_CS_S5L8900,
        nor_spi: NOR_SPI_S5L8900,
        max_read: NOR_MAX_READ_S5L8900,
    };
    pub const A4: Self = Self {
        nor_cs: NOR_CS_A4,
        nor_spi: NOR_SPI_A4,
        max_read: NOR_MAX_READ_A4,
    };
}

impl Default for NorSpiConfig {
    fn default() -> Self {
        match crate::platforms::active_platform() {
            crate::platforms::Platform::S5l8720 => Self::S5L8720,
            crate::platforms::Platform::S5l8920 => Self::S5L8920,
            crate::platforms::Platform::S5l8900 => Self {
                nor_cs: crate::platforms::s5l8900::registers::gpio_spi0_cs0(),
                nor_spi: NOR_SPI_S5L8900,
                max_read: NOR_MAX_READ_S5L8900,
            },
            crate::platforms::Platform::A4 => Self::A4,
        }
    }
}

// ---------------------------------------------------------------------------
// Weak platform adapter (SPI / GPIO / timer)
// ---------------------------------------------------------------------------

pub mod hal {
    //! Platform hooks for the SPI NOR driver.  The default backend is a quiet
    //! stub suitable for host builds; board support installs the real
    //! implementations with [`set_hal`].
    #[cfg(all(feature = "bare-metal", target_os = "none"))]
    #[allow(unused_imports)]
    use crate::bare_prelude::*;

    use crate::alloc::sync::{Mutex, OnceLock};

    pub trait NorSpiHal: Send {
        fn gpio_pin_output(&mut self, pin: u32, value: i32);
        fn spi_set_baud(
            &mut self,
            port: u32,
            baud: u32,
            word_size: u32,
            is_master: i32,
            is_active_low: i32,
            last_clock_edge_missing: i32,
        );
        fn spi_tx(&mut self, port: u32, data: &[u8], block: i32, unknown: i32) -> i32;
        fn spi_rx(&mut self, port: u32, data: &mut [u8], block: i32, no_transmit_junk: i32)
            -> i32;
        fn timer_get_system_microtime(&mut self) -> u64;
    }

    pub struct NullHal;

    impl NorSpiHal for NullHal {
        fn gpio_pin_output(&mut self, _pin: u32, _value: i32) {}
        fn spi_set_baud(
            &mut self,
            _port: u32,
            _baud: u32,
            _word_size: u32,
            _is_master: i32,
            _is_active_low: i32,
            _last_clock_edge_missing: i32,
        ) {
        }
        fn spi_tx(&mut self, _port: u32, data: &[u8], _block: i32, _unknown: i32) -> i32 {
            data.len() as i32
        }
        fn spi_rx(
            &mut self,
            _port: u32,
            data: &mut [u8],
            _block: i32,
            _no_transmit_junk: i32,
        ) -> i32 {
            data.fill(0);
            data.len() as i32
        }
        fn timer_get_system_microtime(&mut self) -> u64 {
            0
        }
    }

    fn slot() -> &'static Mutex<Box<dyn NorSpiHal>> {
        static SLOT: OnceLock<Mutex<Box<dyn NorSpiHal>>> = OnceLock::new();
        SLOT.get_or_init(|| Mutex::new(Box::new(NullHal)))
    }

    pub fn set_hal(hal: Box<dyn NorSpiHal>) {
        *slot().lock().unwrap() = hal;
    }

    pub fn reset_hal() {
        *slot().lock().unwrap() = Box::new(NullHal);
    }

    pub(super) fn with<R>(f: impl FnOnce(&mut dyn NorSpiHal) -> R) -> R {
        let mut h = slot().lock().unwrap();
        f(h.as_mut())
    }
}

// ---------------------------------------------------------------------------
// Driver
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockWriteMode {
    ByByte,
    ByPage,
    ByAaiWord,
}

pub struct NorSpiDevice {
    pub config: NorSpiConfig,
    pub gpio: u32,
    pub spi: u32,
    pub vendor: u32,
    pub device: u32,
    pub block_write_function: BlockWriteMode,
    pub block_size: u32,
    pub block_protect_bits: u32,
    pub page_size: u32,
    pub block_protect_count: i32,
}

impl NorSpiDevice {
    pub fn new() -> Self {
        let config = NorSpiConfig::default();
        Self {
            gpio: config.nor_cs,
            spi: config.nor_spi,
            config,
            vendor: 0,
            device: 0,
            block_write_function: BlockWriteMode::ByByte,
            block_size: 0x1000,
            block_protect_bits: NOR_SPI_SR_BP_ALL as u32,
            page_size: 1,
            block_protect_count: 0,
        }
    }

    pub fn with_config(config: NorSpiConfig) -> Self {
        let mut dev = Self::new();
        dev.config = config;
        dev.gpio = config.nor_cs;
        dev.spi = config.nor_spi;
        dev
    }

    fn spi_tx(&mut self, tx: &[u8]) -> i32 {
        hal::with(|h| h.gpio_pin_output(self.gpio, 0));
        let ret = hal::with(|h| h.spi_tx(self.spi, tx, 1, 0));
        hal::with(|h| h.gpio_pin_output(self.gpio, 1));
        ret
    }

    fn spi_txrx(&mut self, tx: &[u8], rx: &mut [u8]) -> i32 {
        hal::with(|h| h.gpio_pin_output(self.gpio, 0));
        let mut ret = hal::with(|h| h.spi_tx(self.spi, tx, 1, 0));
        if ret >= 0 {
            ret = hal::with(|h| h.spi_rx(self.spi, rx, 1, 0));
        }
        hal::with(|h| h.gpio_pin_output(self.gpio, 1));
        ret
    }

    pub fn prepare(&mut self) -> u32 {
        let spi = self.spi;
        hal::with(|h| h.spi_set_baud(spi, 12_000_000, 8, 1, 0, 0));
        SUCCESS
    }

    pub fn finish(&mut self) {}

    fn get_status(&mut self) -> u8 {
        let command = [NOR_SPI_RDSR];
        let mut data = [0u8; 1];
        self.spi_txrx(&command, &mut data);
        data[0]
    }

    fn has_elapsed(&mut self, start_time: u64, elapsed: u64) -> bool {
        let now = hal::with(|h| h.timer_get_system_microtime());
        now.wrapping_sub(start_time) >= elapsed
    }

    fn wait_for_ready(&mut self, timeout: i32) -> u32 {
        if (self.get_status() & (1 << NOR_SPI_SR_BUSY)) == 0 {
            return SUCCESS;
        }

        let start_time = hal::with(|h| h.timer_get_system_microtime());
        while (self.get_status() & (1 << NOR_SPI_SR_BUSY)) != 0 {
            if self.has_elapsed(start_time, timeout as u64 * 1000) {
                util::buffer_printf("nor: timed out waiting for ready\r\n");
                return ETIMEDOUT;
            }
        }
        SUCCESS
    }

    fn write_enable(&mut self) {
        self.spi_tx(&[NOR_SPI_WREN]);
    }

    fn write_disable(&mut self) {
        self.spi_tx(&[NOR_SPI_WRDI]);
    }

    fn write_status(&mut self, status: u8) {
        let ret = self.wait_for_ready(100);
        if failed(ret) {
            return;
        }

        self.write_enable();
        self.spi_tx(&[NOR_SPI_WRSR, status]);
        self.write_disable();
    }

    fn write_byte(&mut self, offset: u32, data: u8) -> u32 {
        let ret = self.wait_for_ready(100);
        if failed(ret) {
            return ret;
        }

        self.write_enable();
        let command = [
            NOR_SPI_PRGM,
            ((offset >> 16) & 0xFF) as u8,
            ((offset >> 8) & 0xFF) as u8,
            (offset & 0xFF) as u8,
            data,
        ];
        self.spi_tx(&command);
        self.write_disable();
        SUCCESS
    }

    fn write_block_by_byte(&mut self, offset: u32, data: &[u8]) -> u32 {
        for j in 0..self.block_size as usize {
            let ret = self.write_byte(offset + j as u32, data[j]);
            if failed(ret) {
                return ret;
            }
        }
        SUCCESS
    }

    fn write_block_by_page(&mut self, offset: u32, data: &[u8]) -> u32 {
        let page_size = self.page_size as usize;
        let mut command = vec![0u8; 4 + page_size];
        let pages = self.block_size as usize / page_size;
        for j in 0..pages {
            let ret = self.wait_for_ready(100);
            if failed(ret) {
                return ret;
            }

            self.write_enable();
            let page_offset = offset + (j * page_size) as u32;
            command[0] = NOR_SPI_PRGM;
            command[1] = ((page_offset >> 16) & 0xFF) as u8;
            command[2] = ((page_offset >> 8) & 0xFF) as u8;
            command[3] = (page_offset & 0xFF) as u8;
            command[4..4 + page_size]
                .copy_from_slice(&data[j * page_size..(j + 1) * page_size]);
            self.spi_tx(&command);
            self.write_disable();
        }
        SUCCESS
    }

    fn write_block_by_aai_word(&mut self, offset: u32, data: &[u8]) -> u32 {
        let mut command = [0u8; 6];
        self.write_enable();

        // Setup the AAI pointer and send the first word.
        command[0] = NOR_SPI_AIPG;
        command[1] = ((offset >> 16) & 0xFF) as u8;
        command[2] = ((offset >> 8) & 0xFF) as u8;
        command[3] = (offset & 0xFF) as u8;
        command[4] = data[0];
        command[5] = data[1];
        self.spi_tx(&command);

        // Send each subsequent word; AAI automatically increments address.
        let mut j = 2usize;
        while j < self.block_size as usize {
            let ret = self.wait_for_ready(100);
            if failed(ret) {
                return ret;
            }
            command[0] = NOR_SPI_AIPG;
            command[1] = data[j];
            command[2] = data[j + 1];
            self.spi_tx(&command[..3]);
            j += 2;
        }
        self.write_disable();
        SUCCESS
    }

    fn disable_block_protect(&mut self) {
        if self.block_protect_count == 0 {
            let status = self.get_status();
            self.write_status(status & !NOR_SPI_SR_BP_ALL);
        }
        self.block_protect_count += 1;
    }

    fn enable_block_protect(&mut self) {
        if self.block_protect_count == 1 {
            let status = self.get_status();
            self.write_status(status | NOR_SPI_SR_BP_ALL);
        }
        if self.block_protect_count > 0 {
            self.block_protect_count -= 1;
        }
    }

    fn erase_sector(&mut self, offset: u32) -> u32 {
        self.disable_block_protect();

        let ret = self.wait_for_ready(100);
        if failed(ret) {
            return ret;
        }

        self.write_enable();
        let command = [
            NOR_SPI_ERSE_4KB,
            ((offset >> 16) & 0xFF) as u8,
            ((offset >> 8) & 0xFF) as u8,
            (offset & 0xFF) as u8,
        ];
        self.spi_tx(&command);
        self.write_disable();
        self.enable_block_protect();
        SUCCESS
    }

    /// Read `dest.len()` bytes starting at `off`.
    pub fn read(&mut self, dest: &mut [u8], mut off: u64) -> u32 {
        let amt = dest.len();
        self.prepare();

        let ret = self.wait_for_ready(100);
        if failed(ret) {
            return ret;
        }

        let mut pos = 0usize;
        while pos < amt {
            let to_read = (amt - pos).min(self.config.max_read.max(1));
            let command = [
                NOR_SPI_READ,
                ((off >> 16) & 0xFF) as u8,
                ((off >> 8) & 0xFF) as u8,
                (off & 0xFF) as u8,
            ];
            if self.spi_txrx(&command, &mut dest[pos..pos + to_read]) < 0 {
                continue;
            }
            pos += to_read;
            off += to_read as u64;
        }

        success_value(amt as u32)
    }

    pub fn write(&mut self, src: &[u8], off: u64) -> u32 {
        self.prepare();

        let ret = self.wait_for_ready(100);
        if failed(ret) {
            return ret;
        }

        let block_size = self.block_size as u64;
        let start_sector = (off / block_size) as u32;
        let end_sector = ((off + src.len() as u64) / block_size) as u32;
        let num_sectors = (end_sector - start_sector + 1) as usize;
        let mut sectors = vec![0u8; self.block_size as usize * num_sectors];
        let _ = self.read(
            &mut sectors,
            start_sector as u64 * self.block_size as u64,
        );

        let offset_from_start = (off - start_sector as u64 * block_size) as usize;
        if offset_from_start + src.len() <= sectors.len() {
            sectors[offset_from_start..offset_from_start + src.len()].copy_from_slice(src);
        }

        self.disable_block_protect();

        let mut ret = SUCCESS;
        for i in 0..num_sectors {
            let sector_offset = (i as u32 + start_sector) * self.block_size;
            ret = self.erase_sector(sector_offset);
            if failed(ret) {
                break;
            }

            let base = i * self.block_size as usize;
            let cur_sector = &sectors[base..base + self.block_size as usize];
            ret = match self.block_write_function {
                BlockWriteMode::ByByte => self.write_block_by_byte(sector_offset, cur_sector),
                BlockWriteMode::ByPage => self.write_block_by_page(sector_offset, cur_sector),
                BlockWriteMode::ByAaiWord => {
                    self.write_block_by_aai_word(sector_offset, cur_sector)
                }
            };
            if failed(ret) {
                break;
            }
        }

        self.enable_block_protect();
        ret
    }

    pub fn size(&mut self) -> i64 {
        NOR_TOTAL_SIZE
    }

    pub fn block_size(&mut self) -> i64 {
        self.block_size as i64
    }

    /// Port of `nor_setup_chip_info`.
    pub fn setup_chip_info(&mut self) -> u32 {
        let command = [NOR_SPI_JEDECID];
        let mut device_id = [0u8; 3];
        self.spi_txrx(&command, &mut device_id);

        self.vendor = device_id[0] as u32;
        self.device = ((device_id[1] as u32) << 8) | device_id[2] as u32;

        if device_id[0] == 0 {
            util::buffer_printf("NOR not detected.\n");
            return ENOENT;
        }

        util::buffer_printf(&format!(
            "NOR vendor={:x}, device={:x}\r\n",
            self.vendor, self.device
        ));

        let mut found_device = false;
        match self.vendor {
            // vendor: SST
            0xBF => {
                if self.device != 0x41 && self.device != 0x8e && self.device != 0x2505 {
                    // fall through to the unrecognized-device path below
                } else {
                    self.block_write_function = BlockWriteMode::ByAaiWord;
                    self.block_size = 0x1000;
                    self.block_protect_bits = 0x3C;
                    self.page_size = 0x1;
                    found_device = true;
                }
            }
            // vendor: Atmel, AT25DF081A
            0x1F => {
                if self.device == 0x4502 {
                    self.block_write_function = BlockWriteMode::ByPage;
                    self.block_size = 0x1000;
                    self.block_protect_bits = 0xC;
                    self.page_size = 0x100;
                    found_device = true;
                }
            }
            // vendor: SGS/Thomson
            0x20 => {
                if self.device == 0x18 || self.device == 0x16 || self.device == 0x14 {
                    self.block_write_function = BlockWriteMode::ByPage;
                    self.block_size = 0x1000;
                    self.block_protect_bits = 0x1C;
                    self.page_size = 0x100;
                    found_device = true;
                }
            }
            // vendor: AMD
            0x01 => {
                if self.device == 0x18 {
                    self.block_write_function = BlockWriteMode::ByPage;
                    self.block_size = 0x1000;
                    self.block_protect_bits = 0x1C;
                    self.page_size = 0x100;
                    found_device = true;
                }
            }
            _ => {}
        }

        if !found_device {
            util::buffer_printf("nor: Unrecognized Chip Vendor!\r\n");
            self.block_write_function = BlockWriteMode::ByByte;
            self.block_size = 0x1000;
            self.block_protect_bits = 0x3C;
            self.page_size = 0x1;
        }

        SUCCESS
    }

    /// Port of `nor_device_init` (without the MTD registration side effect).
    pub fn init(&mut self) -> u32 {
        self.block_protect_count = 0;
        self.block_write_function = BlockWriteMode::ByByte;
        self.block_protect_bits = NOR_SPI_SR_BP_ALL as u32;
        self.page_size = 1;

        self.prepare();

        let ret = self.setup_chip_info();
        if failed(ret) {
            return ret;
        }

        // Unprotect NOR.
        self.spi_tx(&[NOR_SPI_EWSR]);
        self.spi_tx(&[NOR_SPI_WRSR, 0]);

        self.finish();
        SUCCESS
    }
}

impl crate::mtd::MtdOps for NorSpiDevice {
    fn prepare(&mut self) -> u32 {
        NorSpiDevice::prepare(self)
    }

    fn finish(&mut self) {
        NorSpiDevice::finish(self)
    }

    fn read(&mut self, off: u64, buf: &mut [u8]) -> u32 {
        NorSpiDevice::read(self, buf, off)
    }

    fn write(&mut self, off: u64, buf: &[u8]) -> u32 {
        NorSpiDevice::write(self, buf, off)
    }

    fn size(&mut self) -> i64 {
        NorSpiDevice::size(self)
    }

    fn block_size(&mut self) -> i64 {
        NorSpiDevice::block_size(self)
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

    /// Initialize the SPI NOR and register it as the boot-images MTD.
    pub fn init() -> u32 {
        init_with_config(NorSpiConfig::default())
    }

    pub fn init_with_config(config: NorSpiConfig) -> u32 {
        let mut dev = NorSpiDevice::with_config(config);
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
    pub fn register(dev: NorSpiDevice) -> crate::alloc::sync::Arc<crate::alloc::sync::Mutex<Mtd>> {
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
    crate::mtd::register_commands();
}
