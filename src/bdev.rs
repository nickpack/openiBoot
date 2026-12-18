//! Block devices, partition tables and handles (port of `bdev.c` / `bdev.h`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::error::*;
use crate::util;
use crate::alloc::sync::{Arc, Mutex, OnceLock};

pub const LwVM_TYPE: [u8; 16] = [
    0x6A, 0x90, 0x88, 0xCF, 0x8A, 0xFD, 0x63, 0x0A, 0xE3, 0x51, 0xE2, 0x48, 0x87, 0xE0, 0xB9, 0x8B,
];
pub const LwVM_TYPE_NOCRC: [u8; 16] = [
    0xB1, 0x89, 0xA5, 0x19, 0x4F, 0x59, 0x4B, 0x1D, 0xAD, 0x44, 0x1E, 0x12, 0x7A, 0xAF, 0x45, 0x39,
];

#[derive(Clone, Copy, Debug, Default)]
pub struct MbrPartitionRecord {
    pub status: u8,
    pub begin_head: u8,
    pub begin_sector_cyl: u8,
    pub begin_cyl: u8,
    pub partition_type: u8,
    pub end_head: u8,
    pub end_sector_cyl: u8,
    pub end_cyl: u8,
    pub begin_lba: u32,
    pub num_sectors: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Mbr {
    pub code: [u8; 0x1B8],
    pub signature: u32,
    pub padding: u16,
    pub partitions: [MbrPartitionRecord; 4],
    pub magic: u16,
}

#[derive(Clone, Copy, Debug)]
pub struct GptPartitionRecord {
    pub partition_type: [u64; 2],
    pub guid: [u64; 2],
    pub begin_lba: u64,
    pub end_lba: u64,
    pub attribute: u64,
    pub partition_name: [u8; 0x48],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Gpt {
    pub signature: u64,
    pub revision: u32,
    pub header_size: u32,
    pub header_checksum: u32,
    pub reserved: u32,
    pub current_lba: u64,
    pub backup_lba: u64,
    pub first_lba: u64,
    pub last_lba: u64,
    pub guid: [u64; 2],
    pub partition_entries_first_lba: u64,
    pub num_partitions: u32,
    pub partition_entry_size: u32,
    pub partition_array_checksum: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct LwvmPartitionRecord {
    pub partition_type: [u64; 2],
    pub guid: [u64; 2],
    pub begin: u64,
    pub end: u64,
    pub attribute: u64,
    pub partition_name: [u8; 0x48],
}

impl Default for Mbr {
    fn default() -> Self {
        Mbr {
            code: [0u8; 0x1B8],
            signature: 0,
            padding: 0,
            partitions: [MbrPartitionRecord::default(); 4],
            magic: 0,
        }
    }
}

impl Default for GptPartitionRecord {
    fn default() -> Self {
        GptPartitionRecord {
            partition_type: [0; 2],
            guid: [0; 2],
            begin_lba: 0,
            end_lba: 0,
            attribute: 0,
            partition_name: [0u8; 0x48],
        }
    }
}

impl Default for LwvmPartitionRecord {
    fn default() -> Self {
        LwvmPartitionRecord {
            partition_type: [0; 2],
            guid: [0; 2],
            begin: 0,
            end: 0,
            attribute: 0,
            partition_name: [0u8; 0x48],
        }
    }
}

impl Default for Lwvm {
    fn default() -> Self {
        Lwvm {
            partition_type: [0; 2],
            guid: [0; 2],
            media_size: 0,
            num_partitions: 0,
            crc32: 0,
            unkn: [0u8; 464],
            partitions: [LwvmPartitionRecord::default(); 12],
            chunks: [0u16; 1024],
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Lwvm {
    pub partition_type: [u64; 2],
    pub guid: [u64; 2],
    pub media_size: u64,
    pub num_partitions: u32,
    pub crc32: u32,
    pub unkn: [u8; 464],
    pub partitions: [LwvmPartitionRecord; 12],
    pub chunks: [u16; 1024],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartitioningMode {
    Unknown = 0,
    Mbr = 1,
    Gpt = 2,
    Lwvm = 3,
    None = 4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeekMode {
    Begin = 0,
    End = 1,
    Offset = 2,
}

/// Low-level block device backend. Position is maintained by the backend, as
/// in the original callback API.
pub trait RawBlockDevice: Send {
    fn prepare(&mut self) -> u32 {
        SUCCESS
    }
    fn finish(&mut self) {}
    fn read(&mut self, _dest: &mut [u8]) -> u32 {
        EIO
    }
    fn write(&mut self, _src: &[u8]) -> u32 {
        EIO
    }
    fn seek(&mut self, _mode: SeekMode, _amt: i64) -> u32 {
        EIO
    }
    fn sync(&mut self) -> u32 {
        SUCCESS
    }
    fn size(&mut self) -> i64 {
        -1
    }
    fn block_size(&mut self) -> i64 {
        1
    }
    fn read_only(&mut self) -> bool {
        false
    }
}

pub struct BlockDevice {
    raw: Option<Arc<Mutex<dyn RawBlockDevice>>>,
    pub setup_done: bool,
    pub part_mode: PartitioningMode,
    pub mbr: Mbr,
    pub gpt: Gpt,
    pub lwvm: Lwvm,
    pub mbr_records: Vec<MbrPartitionRecord>,
    pub gpt_records: Vec<GptPartitionRecord>,
    pub lwvm_records: Vec<LwvmPartitionRecord>,
    pub lwvm_chunks: Vec<Vec<u16>>,
    pub lwvm_range_shift_value: u32,
    pub lwvm_range_byte_count: u32,
    pub lwvm_num_valid_chunks: u32,
}

impl BlockDevice {
    pub fn new(raw: Arc<Mutex<dyn RawBlockDevice>>) -> Self {
        BlockDevice {
            raw: Some(raw),
            setup_done: false,
            part_mode: PartitioningMode::Unknown,
            mbr: Mbr::default(),
            gpt: Gpt::default(),
            lwvm: Lwvm::default(),
            mbr_records: Vec::new(),
            gpt_records: Vec::new(),
            lwvm_records: Vec::new(),
            lwvm_chunks: Vec::new(),
            lwvm_range_shift_value: 0,
            lwvm_range_byte_count: 0,
            lwvm_num_valid_chunks: 0,
        }
    }

    fn raw_read(&mut self, dest: &mut [u8]) -> u32 {
        if let Some(raw) = &self.raw {
            raw.lock().unwrap().read(dest)
        } else {
            EIO
        }
    }
    fn raw_write(&mut self, src: &[u8]) -> u32 {
        if let Some(raw) = &self.raw {
            raw.lock().unwrap().write(src)
        } else {
            EIO
        }
    }
    fn raw_seek(&mut self, mode: SeekMode, amt: i64) -> u32 {
        if let Some(raw) = &self.raw {
            raw.lock().unwrap().seek(mode, amt)
        } else {
            EIO
        }
    }
    fn raw_sync(&mut self) -> u32 {
        if let Some(raw) = &self.raw {
            raw.lock().unwrap().sync()
        } else {
            SUCCESS
        }
    }
    fn raw_prepare(&mut self) -> u32 {
        if let Some(raw) = &self.raw {
            raw.lock().unwrap().prepare()
        } else {
            SUCCESS
        }
    }
    fn raw_finish(&mut self) {
        if let Some(raw) = &self.raw {
            raw.lock().unwrap().finish()
        }
    }

    pub fn setup(&mut self) -> u32 {
        if self.setup_done {
            return SUCCESS;
        }
        self.raw_prepare();
        let result = SUCCESS;
        let mut mbr_bytes = [0u8; 512];
        if succeeded(self.raw_seek(SeekMode::Begin, 0)) && succeeded(self.raw_read(&mut mbr_bytes)) {
            self.mbr = parse_mbr(&mbr_bytes);
            self.mbr_records = self.mbr.partitions.to_vec();
            self.part_mode = PartitioningMode::Mbr;
            let lwvm_raw = parse_lwvm(&mbr_bytes);
            if lwvm_raw.0 == LwVM_TYPE || lwvm_raw.0 == LwVM_TYPE_NOCRC {
                // Re-read full LwVM table (LwVM is 4096 bytes on disk).
                let mut lwvm_buf = vec![0u8; 4096];
                if succeeded(self.raw_seek(SeekMode::Begin, 0))
                    && succeeded(self.raw_read(&mut lwvm_buf))
                {
                    self.lwvm = parse_lwvm_full(&lwvm_buf);
                    let media_size = self.lwvm.media_size;
                    if media_size > 0 {
                        let shift = 32 - ((media_size - 1) >> 10).leading_zeros();
                        self.lwvm_range_shift_value = shift;
                        self.lwvm_range_byte_count = 1u32 << shift;
                        self.lwvm_num_valid_chunks = (media_size >> shift) as u32;
                    }
                    let np = self.lwvm.num_partitions.min(12) as usize;
                    self.lwvm_chunks = Vec::new();
                    for i in 0..np {
                        let mut chunks = vec![0xFFFFu16; 0x400];
                        for j in 1..0x400 {
                            let c = self.lwvm.chunks[j];
                            if (c >> 12) as u32 == i as u32 {
                                chunks[(c & 0x3ff) as usize] = j as u16;
                            }
                        }
                        self.lwvm_chunks.push(chunks);
                        let rec = self.lwvm.partitions[i];
                        let mut name = String::new();
                        for j in 0..36 {
                            let ch = rec.partition_name[j * 2];
                            if ch == 0 {
                                break;
                            }
                            name.push(ch as char);
                        }
                        util::buffer_printf(&format!(
                            "bdev: partition id: {}, name: {}, range: {} - {}\r\n",
                            i, name, rec.begin as u32, rec.end as u32
                        ));
                        if i == 8 {
                            break;
                        }
                    }
                    self.lwvm_records = self.lwvm.partitions.to_vec();
                    self.part_mode = PartitioningMode::Lwvm;
                    self.raw_finish();
                    self.setup_done = true;
                    return SUCCESS;
                }
            }

            let mut is_gpt = false;
            for (i, rec) in self.mbr.partitions.iter().enumerate() {
                if rec.partition_type == 0xee {
                    is_gpt = true;
                    self.part_mode = PartitioningMode::Gpt;
                }
                util::buffer_printf(&format!(
                    "bdev: partition id: {}, type: {:x}, sectors: {} - {}\r\n",
                    i,
                    rec.partition_type,
                    rec.begin_lba,
                    rec.begin_lba.wrapping_add(rec.num_sectors),
                ));
            }
            // Print the original-style line with id index as well (the C
            // format omitted the index argument, so keep the useful output).
            if is_gpt {
                let block_size = self.raw_block_size() as i64;
                if block_size > 0 {
                    let mut gpt_bytes = vec![0u8; 92];
                    if succeeded(self.raw_seek(SeekMode::Begin, block_size))
                        && succeeded(self.raw_read(&mut gpt_bytes))
                    {
                        let mut gpt = parse_gpt(&gpt_bytes);
                        let old_crc = gpt.header_checksum;
                        gpt.header_checksum = 0;
                        let hdr = serialize_gpt(&gpt);
                        let new_crc = util::crc32(None, &hdr[..]);
                        if old_crc != new_crc {
                            util::buffer_printf(
                                "bdev: GPT CRC32 doesn't match, falling back to MBR.\n",
                            );
                            self.part_mode = PartitioningMode::Mbr;
                        } else {
                            util::buffer_printf("bdev: guid partition table detected\n");
                            gpt.header_checksum = old_crc;
                            self.gpt = gpt;
                            let num = gpt.num_partitions.min(128) as usize;
                            let mut entries = vec![0u8; num * 128];
                            if succeeded(self.raw_seek(
                                SeekMode::Begin,
                                (gpt.partition_entries_first_lba * block_size as u64) as i64,
                            )) && succeeded(self.raw_read(&mut entries))
                            {
                                self.gpt_records = Vec::new();
                                for i in 0..num {
                                    let rec = parse_gpt_record(&entries[i * 128..i * 128 + 128]);
                                    self.gpt_records.push(rec);
                                    if rec.partition_type[1] == 0 {
                                        break;
                                    }
                                    util::buffer_printf(&format!(
                                        "bdev: partition id: {}, sectors: {} - {}\r\n",
                                        self.gpt_records.len() - 1,
                                        rec.begin_lba as u32,
                                        rec.end_lba as u32
                                    ));
                                }
                            } else {
                                util::buffer_printf(
                                    "bdev: Failed to read GPT entries, falling back to MBR.\n",
                                );
                                self.part_mode = PartitioningMode::Mbr;
                            }
                        }
                    } else {
                        util::buffer_printf(
                            "bdev: Failed to seek to GPT, falling back to MBR.\n",
                        );
                        self.part_mode = PartitioningMode::Mbr;
                    }
                } else {
                    util::buffer_printf("bdev: Block size invalid, falling back to MBR.\n");
                    self.part_mode = PartitioningMode::Mbr;
                }
            }
            self.raw_finish();
            self.setup_done = true;
        } else {
            util::buffer_printf("bdev: Failed to read MBR from block device.\n");
            self.raw_finish();
            self.setup_done = true;
        }
        result
    }

    fn raw_block_size(&self) -> u32 {
        if let Some(raw) = &self.raw {
            raw.lock().unwrap().block_size() as u32
        } else {
            1
        }
    }

    pub fn size(&mut self) -> i64 {
        if let Some(raw) = &self.raw {
            raw.lock().unwrap().size()
        } else {
            -1
        }
    }
    pub fn block_size(&mut self) -> i64 {
        if let Some(raw) = &self.raw {
            raw.lock().unwrap().block_size()
        } else {
            1
        }
    }

    pub fn partition_count(&self) -> usize {
        match self.part_mode {
            PartitioningMode::None => 1,
            PartitioningMode::Mbr => 4,
            PartitioningMode::Gpt => self.gpt.num_partitions as usize,
            PartitioningMode::Lwvm => self.lwvm.num_partitions as usize,
            PartitioningMode::Unknown => 0,
        }
    }

    pub fn partition_start(&self, pidx: usize) -> u64 {
        let block_size = if let Some(raw) = &self.raw {
            raw.lock().unwrap().block_size() as u64
        } else {
            1
        };
        match self.part_mode {
            PartitioningMode::Mbr => {
                self.mbr_records
                    .get(pidx)
                    .map(|r| r.begin_lba as u64 * block_size)
                    .unwrap_or(0)
            }
            PartitioningMode::Gpt => {
                self.gpt_records
                    .get(pidx)
                    .map(|r| r.begin_lba * block_size)
                    .unwrap_or(0)
            }
            PartitioningMode::Lwvm => {
                if let Some(rec) = self.lwvm_records.get(pidx) {
                    rec.begin + 1020 * block_size
                } else {
                    0
                }
            }
            _ => 0,
        }
    }

    fn lwvm_translate(&self, pidx: usize, amt: u64) -> u64 {
        let shift = self.lwvm_range_shift_value;
        let range = self.lwvm_range_byte_count;
        if shift == 0 || range == 0 {
            return amt;
        }
        let idx = (amt >> shift) as usize;
        let chunk = self
            .lwvm_chunks
            .get(pidx)
            .and_then(|c| c.get(idx))
            .copied()
            .unwrap_or(0xffff);
        ((chunk as u64) << shift) + (amt & (range as u64 - 1))
    }

    pub fn seek_partition(&mut self, pidx: usize, mode: SeekMode, mut amt: i64) -> u32 {
        if mode == SeekMode::Offset {
            return self.raw_seek(mode, amt);
        }
        let block_size = self.block_size();
        match mode {
            SeekMode::Begin => {
                match self.part_mode {
                    PartitioningMode::Mbr => {
                        if let Some(r) = self.mbr_records.get(pidx) {
                            amt += r.begin_lba as i64 * block_size;
                        }
                    }
                    PartitioningMode::Gpt => {
                        if let Some(r) = self.gpt_records.get(pidx) {
                            amt += r.begin_lba as i64 * block_size;
                        }
                    }
                    PartitioningMode::Lwvm => {
                        amt = self.lwvm_translate(pidx, amt as u64) as i64;
                    }
                    _ => {}
                }
                self.raw_seek(SeekMode::Begin, amt)
            }
            SeekMode::End => {
                match self.part_mode {
                    PartitioningMode::Mbr => {
                        if let Some(r) = self.mbr_records.get(pidx) {
                            amt += (r.begin_lba as i64 + r.num_sectors as i64) * block_size;
                        }
                    }
                    PartitioningMode::Gpt => {
                        if let Some(r) = self.gpt_records.get(pidx) {
                            amt += r.end_lba as i64;
                        }
                    }
                    PartitioningMode::Lwvm => {
                        if let Some(r) = self.lwvm_records.get(pidx) {
                            amt += r.end as i64;
                            amt = self.lwvm_translate(pidx, amt as u64) as i64;
                        }
                    }
                    _ => {}
                }
                self.raw_seek(SeekMode::End, amt)
            }
            SeekMode::Offset => unreachable!(),
        }
    }
}

struct Registry {
    devices: Vec<Arc<Mutex<BlockDevice>>>,
}

static BDEV_LIST: OnceLock<Mutex<Registry>> = OnceLock::new();

fn registry() -> &'static Mutex<Registry> {
    BDEV_LIST.get_or_init(|| Mutex::new(Registry { devices: Vec::new() }))
}

pub fn block_device_register(raw: Arc<Mutex<dyn RawBlockDevice>>) -> usize {
    let mut dev = BlockDevice::new(raw);
    dev.setup();
    let mut r = registry().lock().unwrap();
    let idx = r.devices.len();
    r.devices.push(Arc::new(Mutex::new(dev)));
    util::buffer_printf("bdev: Registered new device.\n");
    idx
}

pub fn register_block_device(dev: BlockDevice) -> usize {
    let mut dev = dev;
    dev.setup();
    let mut r = registry().lock().unwrap();
    let idx = r.devices.len();
    r.devices.push(Arc::new(Mutex::new(dev)));
    idx
}

/// Register a block device whose partitioning metadata is already set up.
pub fn register_block_device_without_setup(dev: BlockDevice) -> usize {
    let mut r = registry().lock().unwrap();
    let idx = r.devices.len();
    r.devices.push(Arc::new(Mutex::new(dev)));
    idx
}

/// Remove a previously registered block device.
pub fn block_device_unregister(idx: usize) {
    let r = registry().lock().unwrap();
    if idx < r.devices.len() {
        r.devices[idx].lock().unwrap().raw_finish();
    }
}

pub fn block_device_count() -> usize {
    registry().lock().unwrap().devices.len()
}

pub fn block_device_at(idx: usize) -> Option<Arc<Mutex<BlockDevice>>> {
    registry().lock().unwrap().devices.get(idx).cloned()
}

pub fn block_device_find(last: Option<usize>) -> Option<usize> {
    let r = registry().lock().unwrap();
    let start = last.map(|x| x + 1).unwrap_or(0);
    if start < r.devices.len() {
        Some(start)
    } else {
        None
    }
}

pub fn block_device_size(idx: usize) -> i64 {
    block_device_at(idx)
        .map(|d| d.lock().unwrap().size())
        .unwrap_or(-1)
}

pub fn block_device_block_size(idx: usize) -> i64 {
    block_device_at(idx)
        .map(|d| d.lock().unwrap().block_size())
        .unwrap_or(1)
}

pub fn block_device_partition_count(idx: usize) -> usize {
    block_device_at(idx)
        .map(|d| d.lock().unwrap().partition_count())
        .unwrap_or(0)
}

/// Flush a block device (port of `block_device_sync`). Returns a negative
/// value (`-1`) when the device does not exist or the backend reports failure.
pub fn block_device_sync(idx: usize) -> i32 {
    match block_device_at(idx) {
        Some(d) => d.lock().unwrap().raw_sync() as i32,
        None => -1,
    }
}

// ---------------------------------------------------------------------------
// Partition I/O abstraction used by HFS+
// ---------------------------------------------------------------------------

pub trait BlockIo {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> bool;
    fn write_at(&mut self, offset: u64, buf: &[u8]) -> bool;
    fn length(&mut self) -> u64 {
        0
    }
}

pub struct PartitionIo {
    dev_idx: usize,
    pidx: usize,
}

impl PartitionIo {
    fn seek_abs(&mut self, offset: u64) -> bool {
        let Some(dev) = block_device_at(self.dev_idx) else {
            return false;
        };
        let mut d = dev.lock().unwrap();
        // `seek_partition` with `Begin` adds the partition base for MBR/GPT
        // and performs the LwVM chunk translation for LwVM, matching the
        // original block_device_seek() behaviour.
        succeeded(d.seek_partition(self.pidx, SeekMode::Begin, offset as i64))
    }
}

impl BlockIo for PartitionIo {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> bool {
        if !self.seek_abs(offset) {
            return false;
        }
        let Some(dev) = block_device_at(self.dev_idx) else {
            return false;
        };
        let ret = succeeded(dev.lock().unwrap().raw_read(buf));
        ret
    }
    fn write_at(&mut self, offset: u64, buf: &[u8]) -> bool {
        if !self.seek_abs(offset) {
            return false;
        }
        let Some(dev) = block_device_at(self.dev_idx) else {
            return false;
        };
        let ret = succeeded(dev.lock().unwrap().raw_write(buf));
        ret
    }
    fn length(&mut self) -> u64 {
        block_device_size(self.dev_idx).max(0) as u64
    }
}

/// Open a partition of registered block device `dev_idx` as an offset-based
/// I/O object (the HFS+ integration point).
pub fn open_partition_io(dev_idx: i32, part_idx: i32) -> Option<Box<dyn BlockIo>> {
    if dev_idx < 0 || part_idx < 0 {
        return None;
    }
    let dev_idx = dev_idx as usize;
    let pidx = part_idx as usize;
    let dev = block_device_at(dev_idx)?;
    {
        let mut d = dev.lock().unwrap();
        if pidx >= d.partition_count() {
            return None;
        }
        d.raw_prepare();
    }
    Some(Box::new(PartitionIo { dev_idx, pidx }))
}

// ---------------------------------------------------------------------------
// On-disk structure parsing
// ---------------------------------------------------------------------------

fn parse_mbr(bytes: &[u8]) -> Mbr {
    let mut mbr = Mbr::default();
    mbr.code.copy_from_slice(&bytes[..0x1B8]);
    mbr.signature = u32::from_le_bytes(bytes[0x1B8..0x1BC].try_into().unwrap());
    mbr.padding = u16::from_le_bytes(bytes[0x1BC..0x1BE].try_into().unwrap());
    for i in 0..4 {
        let o = 0x1BE + i * 16;
        let b = &bytes[o..o + 16];
        mbr.partitions[i] = MbrPartitionRecord {
            status: b[0],
            begin_head: b[1],
            begin_sector_cyl: b[2],
            begin_cyl: b[3],
            partition_type: b[4],
            end_head: b[5],
            end_sector_cyl: b[6],
            end_cyl: b[7],
            begin_lba: u32::from_le_bytes(b[8..12].try_into().unwrap()),
            num_sectors: u32::from_le_bytes(b[12..16].try_into().unwrap()),
        };
    }
    mbr.magic = u16::from_le_bytes(bytes[0x1FE..0x200].try_into().unwrap());
    mbr
}

fn parse_gpt(bytes: &[u8]) -> Gpt {
    let mut g = Gpt::default();
    if bytes.len() < 92 {
        return g;
    }
    g.signature = u64::from_le_bytes(bytes[0..8].try_into().unwrap());
    g.revision = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    g.header_size = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
    g.header_checksum = u32::from_le_bytes(bytes[16..20].try_into().unwrap());
    g.reserved = u32::from_le_bytes(bytes[20..24].try_into().unwrap());
    g.current_lba = u64::from_le_bytes(bytes[24..32].try_into().unwrap());
    g.backup_lba = u64::from_le_bytes(bytes[32..40].try_into().unwrap());
    g.first_lba = u64::from_le_bytes(bytes[40..48].try_into().unwrap());
    g.last_lba = u64::from_le_bytes(bytes[48..56].try_into().unwrap());
    g.guid[0] = u64::from_le_bytes(bytes[56..64].try_into().unwrap());
    g.guid[1] = u64::from_le_bytes(bytes[64..72].try_into().unwrap());
    g.partition_entries_first_lba = u64::from_le_bytes(bytes[72..80].try_into().unwrap());
    g.num_partitions = u32::from_le_bytes(bytes[80..84].try_into().unwrap());
    g.partition_entry_size = u32::from_le_bytes(bytes[84..88].try_into().unwrap());
    g.partition_array_checksum = u32::from_le_bytes(bytes[88..92].try_into().unwrap());
    g
}

fn serialize_gpt(g: &Gpt) -> Vec<u8> {
    let mut v = vec![0u8; 92];
    v[0..8].copy_from_slice(&g.signature.to_le_bytes());
    v[8..12].copy_from_slice(&g.revision.to_le_bytes());
    v[12..16].copy_from_slice(&g.header_size.to_le_bytes());
    v[16..20].copy_from_slice(&g.header_checksum.to_le_bytes());
    v[20..24].copy_from_slice(&g.reserved.to_le_bytes());
    v[24..32].copy_from_slice(&g.current_lba.to_le_bytes());
    v[32..40].copy_from_slice(&g.backup_lba.to_le_bytes());
    v[40..48].copy_from_slice(&g.first_lba.to_le_bytes());
    v[48..56].copy_from_slice(&g.last_lba.to_le_bytes());
    v[56..64].copy_from_slice(&g.guid[0].to_le_bytes());
    v[64..72].copy_from_slice(&g.guid[1].to_le_bytes());
    v[72..80].copy_from_slice(&g.partition_entries_first_lba.to_le_bytes());
    v[80..84].copy_from_slice(&g.num_partitions.to_le_bytes());
    v[84..88].copy_from_slice(&g.partition_entry_size.to_le_bytes());
    v[88..92].copy_from_slice(&g.partition_array_checksum.to_le_bytes());
    v
}

fn parse_gpt_record(b: &[u8]) -> GptPartitionRecord {
    let mut r = GptPartitionRecord::default();
    r.partition_type[0] = u64::from_le_bytes(b[0..8].try_into().unwrap());
    r.partition_type[1] = u64::from_le_bytes(b[8..16].try_into().unwrap());
    r.guid[0] = u64::from_le_bytes(b[16..24].try_into().unwrap());
    r.guid[1] = u64::from_le_bytes(b[24..32].try_into().unwrap());
    r.begin_lba = u64::from_le_bytes(b[32..40].try_into().unwrap());
    r.end_lba = u64::from_le_bytes(b[40..48].try_into().unwrap());
    r.attribute = u64::from_le_bytes(b[48..56].try_into().unwrap());
    r.partition_name.copy_from_slice(&b[56..128]);
    r
}

fn parse_lwvm(bytes: &[u8]) -> ([u8; 16], usize) {
    let mut t = [0u8; 16];
    if bytes.len() >= 16 {
        t.copy_from_slice(&bytes[..16]);
    }
    (t, 0)
}

fn parse_lwvm_full(bytes: &[u8]) -> Lwvm {
    let mut l = Lwvm::default();
    if bytes.len() < 72 {
        return l;
    }
    l.partition_type[0] = u64::from_le_bytes(bytes[0..8].try_into().unwrap());
    l.partition_type[1] = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
    l.guid[0] = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
    l.guid[1] = u64::from_le_bytes(bytes[24..32].try_into().unwrap());
    l.media_size = u64::from_le_bytes(bytes[32..40].try_into().unwrap());
    l.num_partitions = u32::from_le_bytes(bytes[40..44].try_into().unwrap());
    l.crc32 = u32::from_le_bytes(bytes[44..48].try_into().unwrap());
    if bytes.len() >= 512 {
        l.unkn.copy_from_slice(&bytes[48..512]);
    }
    let part_off = 512usize;
    for i in 0..12 {
        let o = part_off + i * 0x80;
        if o + 0x80 > bytes.len() {
            break;
        }
        let b = &bytes[o..o + 0x80];
        l.partitions[i] = LwvmPartitionRecord {
            partition_type: [
                u64::from_le_bytes(b[0..8].try_into().unwrap()),
                u64::from_le_bytes(b[8..16].try_into().unwrap()),
            ],
            guid: [
                u64::from_le_bytes(b[16..24].try_into().unwrap()),
                u64::from_le_bytes(b[24..32].try_into().unwrap()),
            ],
            begin: u64::from_le_bytes(b[32..40].try_into().unwrap()),
            end: u64::from_le_bytes(b[40..48].try_into().unwrap()),
            attribute: u64::from_le_bytes(b[48..56].try_into().unwrap()),
            partition_name: {
                let mut n = [0u8; 0x48];
                n.copy_from_slice(&b[56..128]);
                n
            },
        };
    }
    let chunk_off = 0x800usize;
    if chunk_off + 2048 <= bytes.len() {
        for i in 0..1024 {
            l.chunks[i] =
                u16::from_le_bytes(bytes[chunk_off + i * 2..chunk_off + i * 2 + 2].try_into().unwrap());
        }
    }
    l
}
