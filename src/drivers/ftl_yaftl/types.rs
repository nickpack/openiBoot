//! Types, constants and shared state for the YAFTL FTL port.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::vfl::VflDevice;
use crate::alloc::sync::{Mutex, OnceLock};

// YAFTL errors
pub const ERROR_ARG: u32 = 0x8000_0001;
pub const ERROR_NAND: u32 = 0x8000_0002;
pub const ERROR_EMPTY: u32 = 0x8000_0003;

// Page types
pub const PAGETYPE_INDEX: u8 = 0x04;
pub const PAGETYPE_CLOSED: u8 = 0x08;
pub const PAGETYPE_LBN: u8 = 0x10;
pub const PAGETYPE_FTL_CLEAN: u8 = 0x20;
pub const PAGETYPE_MAGIC: u8 = 0x40;
pub const PAGETYPE_VFL: u8 = 0x80;

// Block status
pub const BLOCKSTATUS_ALLOCATED: u8 = 0x01;
pub const BLOCKSTATUS_FTLCTRL: u8 = 0x02;
pub const BLOCKSTATUS_GC: u8 = 0x04;
pub const BLOCKSTATUS_CURRENT: u8 = 0x08;
pub const BLOCKSTATUS_FTLCTRL_SEL: u8 = 0x10;
pub const BLOCKSTATUS_I_GC: u8 = 0x20;
pub const BLOCKSTATUS_I_ALLOCATED: u8 = 0x40;
pub const BLOCKSTATUS_I_CURRENT: u8 = 0x80;
pub const BLOCKSTATUS_FREE: u8 = 0xFF;

// Cache states
pub const CACHESTATE_DIRTY: u16 = 0x1;
pub const CACHESTATE_CLEAN: u16 = 0x2;
pub const CACHESTATE_FREE: u16 = 0xFFFF;

pub const GCLIST_MAX: usize = 16;
pub const REFRESH_TRIGGER: u16 = 10000;
pub const INT_MAX: i32 = 0x7FFF_FFFF;

pub const L2V_VPN_SPECIAL: u32 = 0x1FF_0002;
pub const L2V_VPN_MISS: u32 = 0x1FF_0003;

#[inline]
pub fn l2v_vpn_is_normal(v: u32) -> bool {
    v < L2V_VPN_SPECIAL
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C, packed)]
pub struct SpareData {
    pub lpn: u32,
    pub usn: u32,
    pub field_8: u8,
    pub type_: u8,
    pub field_a: u16,
}

impl SpareData {
    pub fn to_bytes(&self) -> [u8; 12] {
        let mut b = [0u8; 12];
        b[0..4].copy_from_slice(&self.lpn.to_le_bytes());
        b[4..8].copy_from_slice(&self.usn.to_le_bytes());
        b[8] = self.field_8;
        b[9] = self.type_;
        b[10..12].copy_from_slice(&self.field_a.to_le_bytes());
        b
    }

    pub fn from_bytes(b: &[u8]) -> Self {
        if b.len() < 12 {
            return SpareData::default();
        }
        SpareData {
            lpn: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            usn: u32::from_le_bytes([b[4], b[5], b[6], b[7]]),
            field_8: b[8],
            type_: b[9],
            field_a: u16::from_le_bytes([b[10], b[11]]),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BlockStruct {
    pub erase_count: u32,
    pub valid_pages_d_no: u16,
    pub valid_pages_i_no: u16,
    pub read_count: u16,
    pub status: u8,
    pub unkn5: u8,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TOCStruct {
    pub index_page: u32,
    pub cache_num: u16,
    pub toc_unk_member2: u16,
}

#[derive(Clone, Debug)]
pub struct TOCCache {
    pub buffer: Vec<u8>,
    pub page: u32,
    pub use_count: u16,
    pub state: u16,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BlockStats {
    pub num_allocated: u32,
    pub num_available: u32,
    pub num_valid_d_pages: u32,
    pub num_i_allocated: u32,
    pub num_i_available: u32,
    pub num_valid_i_pages: u32,
    pub num_free: u32,
    pub field_1c: u32,
}

#[derive(Clone, Debug, Default)]
pub struct BlockToUse {
    pub block_num: u32,
    pub toc_buffer: Vec<u32>,
    pub used_pages: u32,
    pub field_a: u16,
    pub usn: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GCList {
    pub block: [u32; GCLIST_MAX + 1],
    pub head: u32,
    pub tail: u32,
}

#[derive(Clone, Debug, Default)]
pub struct GCReadC {
    pub page_index: u32,
    pub field_4: u32,
    pub vpn: u32,
    pub span: u32,
    pub field_14: u32,
    pub next_n_ofs: u32,
    pub node_size: u32,
    pub field_20: u32,
}

#[derive(Clone, Debug, Default)]
pub struct GCData {
    pub victim: u32,
    pub list: GCList,
    pub chosen_block: u32,
    pub total_valid_pages: u32,
    pub erase_count: u32,
    pub btoc: Vec<u32>,
    pub page_buffer1: Vec<u8>,
    pub zone: Vec<u32>,
    pub page_buffer2: Vec<u8>,
    pub spare_array: Vec<SpareData>,
    pub cur_zone_size: u32,
    pub u_ecc: u32,
    pub state: u32,
    pub btoc_idx: u32,
    pub data_pages_per_sublk: u32,
    pub num_invalidated_pages: u32,
    pub read_c: GCReadC,
}

#[derive(Clone, Debug, Default)]
pub struct GC {
    pub data: GCData,
    pub index: GCData,
}

#[derive(Clone, Debug, Default)]
pub struct YaftlGeometry {
    pub pages_per_sublk: u16,
    pub num_blocks: u16,
    pub bytes_per_page: u16,
    pub spare_data_size: u16,
    pub total_banks_ftl: u16,
    pub total_usable_pages: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct YaftlStats {
    pub field_0: u64,
    pub pages_read: u64,
    pub writes: u64,
    pub reads: u64,
    pub field_20: u64,
    pub free_index_ops: u64,
    pub field_30: u64,
    pub field_38: u64,
    pub data_pages: u64,
    pub index_pages: u64,
    pub free_blocks: u64,
    pub field_58: u64,
    pub blocks_refreshed: u64,
    pub wear_levels: u64,
    pub flushes: u64,
    pub refreshes: u64,
}

impl YaftlStats {
    pub fn to_bytes(&self) -> [u8; 16 * 8] {
        let vals = [
            self.field_0,
            self.pages_read,
            self.writes,
            self.reads,
            self.field_20,
            self.free_index_ops,
            self.field_30,
            self.field_38,
            self.data_pages,
            self.index_pages,
            self.free_blocks,
            self.field_58,
            self.blocks_refreshed,
            self.wear_levels,
            self.flushes,
            self.refreshes,
        ];
        let mut out = [0u8; 128];
        for (i, v) in vals.iter().enumerate() {
            out[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
        }
        out
    }

    pub fn from_bytes(b: &[u8]) {
        let _ = b;
    }

    pub fn assign_from_bytes(&mut self, b: &[u8]) {
        if b.len() < 128 {
            return;
        }
        let get = |i: usize| -> u64 {
            u64::from_le_bytes(b[i * 8..i * 8 + 8].try_into().unwrap_or([0u8; 8]))
        };
        self.field_0 = get(0);
        self.pages_read = get(1);
        self.writes = get(2);
        self.reads = get(3);
        self.field_20 = get(4);
        self.free_index_ops = get(5);
        self.field_30 = get(6);
        self.field_38 = get(7);
        self.data_pages = get(8);
        self.index_pages = get(9);
        self.free_blocks = get(10);
        self.field_58 = get(11);
        self.blocks_refreshed = get(12);
        self.wear_levels = get(13);
        self.flushes = get(14);
        self.refreshes = get(15);
    }
}

#[derive(Clone, Debug, Default)]
pub struct L2VNode {
    pub next: i32,
}

#[derive(Clone, Debug, Default)]
pub struct L2VDesc {
    pub num_roots: u32,
    pub tree: Vec<u32>,
    pub tree_nodes: Vec<u32>,
    pub updates_since_repack: Vec<u32>,
    pub num_blocks: u32,
    pub pages_per_sublk: u32,
    pub node_count: u32,
}

pub struct YaftlState {
    pub vfl_addr: usize,
    pub inited: bool,
    pub geometry: YaftlGeometry,
    pub stats: YaftlStats,
    pub ftl_stats: [u8; 0x1C0],
    pub block_stats: BlockStats,
    pub toc_array: Vec<TOCStruct>,
    pub block_array: Vec<BlockStruct>,
    pub toc_caches: Vec<TOCCache>,
    pub num_toc_caches: u32,
    pub num_caches: u32,
    pub num_free_caches: u16,
    pub num_i_blocks: u32,
    pub unkn_calculated_value1: u32,
    pub total_pages: u32,
    pub toc_array_length: u16,
    pub toc_pages_per_block: u16,
    pub toc_entries_per_page: u16,
    pub field_5c: u16,
    pub ftl_cxt_usn: u64,
    pub sel_ctrl_block_index: u32,
    pub field_6c: u32,
    pub total_erase_count: u8,
    pub refresh_needed: bool,
    pub latest_user_blk: BlockToUse,
    pub latest_index_blk: BlockToUse,
    pub max_index_usn: u32,
    pub last_written_block: u32,
    pub field_78: bool,
    pub field_79: bool,
    pub num_btoc_caches: u32,
    pub btoc_curr_usn: i32,
    pub btoc_cache_missing: u32,
    pub unk80_3: u32,
    pub btoc_caches: Vec<Vec<u32>>,
    pub btoc_cache_blocks: Vec<i32>,
    pub btoc_cache_usn: Vec<i32>,
    pub unkac_2: u32,
    pub unkb0_1: u32,
    pub unkb4_buffer: Vec<i32>,
    pub unkb8_buffer: Vec<Vec<u32>>,
    pub field_dc: [u32; 4],
    pub page_buffer2: Vec<u8>,
    pub spare_buffer3: SpareData,
    pub spare_buffer4: SpareData,
    pub spare_buffer5: SpareData,
    pub spare_buffer6: SpareData,
    pub spare_buffer7: SpareData,
    pub spare_buffer8: SpareData,
    pub spare_buffer9: SpareData,
    pub spare_buffer10: SpareData,
    pub spare_buffer11: SpareData,
    pub spare_buffer12: SpareData,
    pub spare_buffer13: SpareData,
    pub spare_buffer14: SpareData,
    pub spare_buffer15: SpareData,
    pub spare_buffer16: SpareData,
    pub spare_buffer17: SpareData,
    pub spare_buffer18: SpareData,
    pub spare_buffer19: Vec<SpareData>,
    pub buffer20: Vec<SpareData>,
    pub page_buffer: Vec<u8>,
    pub toc_page_buffer: Vec<u8>,
    pub last_toc_page_read: u32,
    pub unkn_buffer3_ftl: Vec<u32>,
    pub ctrl_block_page_offset: u32,
    pub n_pages_toc_page_indices: u32,
    pub n_pages_block_statuses: u32,
    pub n_pages_block_read_counts: u32,
    pub n_pages_block_erase_counts: u32,
    pub n_pages_block_valid_pages_d_numbers: u32,
    pub n_pages_block_valid_pages_i_numbers: u32,
    pub ftl_cxt_page: u32,
    pub ftl_ctrl_block: [u16; 3],
    pub max_block_erase_count: u32,
    pub min_block_erase_count: u32,
    pub unk188_0x63: u8,
    pub pages_available: u32,
    pub bytes_per_page: u32,
    pub gc_pages: u32,
    pub gc: GC,
    pub gc_spare_buffer: SpareData,
    pub readc: GCReadC,
    pub num_flushes: u16,
}

impl Default for YaftlState {
    fn default() -> Self {
        YaftlState {
            vfl_addr: 0,
            inited: false,
            geometry: YaftlGeometry::default(),
            stats: YaftlStats::default(),
            ftl_stats: [0u8; 0x1C0],
            block_stats: BlockStats::default(),
            toc_array: Vec::new(),
            block_array: Vec::new(),
            toc_caches: Vec::new(),
            num_toc_caches: 0,
            num_caches: 0,
            num_free_caches: 0,
            num_i_blocks: 0,
            unkn_calculated_value1: 0,
            total_pages: 0,
            toc_array_length: 0,
            toc_pages_per_block: 0,
            toc_entries_per_page: 0,
            field_5c: 0,
            ftl_cxt_usn: 0,
            sel_ctrl_block_index: 0,
            field_6c: 0,
            total_erase_count: 0,
            refresh_needed: false,
            latest_user_blk: BlockToUse::default(),
            latest_index_blk: BlockToUse::default(),
            max_index_usn: 0,
            last_written_block: 0,
            field_78: false,
            field_79: false,
            num_btoc_caches: 0,
            btoc_curr_usn: 0,
            btoc_cache_missing: 0,
            unk80_3: 0,
            btoc_caches: Vec::new(),
            btoc_cache_blocks: Vec::new(),
            btoc_cache_usn: Vec::new(),
            unkac_2: 0,
            unkb0_1: 0,
            unkb4_buffer: Vec::new(),
            unkb8_buffer: Vec::new(),
            field_dc: [0; 4],
            page_buffer2: Vec::new(),
            spare_buffer3: SpareData::default(),
            spare_buffer4: SpareData::default(),
            spare_buffer5: SpareData::default(),
            spare_buffer6: SpareData::default(),
            spare_buffer7: SpareData::default(),
            spare_buffer8: SpareData::default(),
            spare_buffer9: SpareData::default(),
            spare_buffer10: SpareData::default(),
            spare_buffer11: SpareData::default(),
            spare_buffer12: SpareData::default(),
            spare_buffer13: SpareData::default(),
            spare_buffer14: SpareData::default(),
            spare_buffer15: SpareData::default(),
            spare_buffer16: SpareData::default(),
            spare_buffer17: SpareData::default(),
            spare_buffer18: SpareData::default(),
            spare_buffer19: Vec::new(),
            buffer20: Vec::new(),
            page_buffer: Vec::new(),
            toc_page_buffer: Vec::new(),
            last_toc_page_read: 0,
            unkn_buffer3_ftl: Vec::new(),
            ctrl_block_page_offset: 0,
            n_pages_toc_page_indices: 0,
            n_pages_block_statuses: 0,
            n_pages_block_read_counts: 0,
            n_pages_block_erase_counts: 0,
            n_pages_block_valid_pages_d_numbers: 0,
            n_pages_block_valid_pages_i_numbers: 0,
            ftl_cxt_page: 0xFFFF_FFFF,
            ftl_ctrl_block: [0xFFFF; 3],
            max_block_erase_count: 0,
            min_block_erase_count: 0,
            unk188_0x63: 0,
            pages_available: 0,
            bytes_per_page: 0,
            gc_pages: 0,
            gc: GC::default(),
            gc_spare_buffer: SpareData::default(),
            readc: GCReadC::default(),
            num_flushes: 0,
        }
    }
}

unsafe impl Send for YaftlState {}

impl YaftlState {
    pub fn vfl(&mut self) -> &mut VflDevice {
        unsafe { &mut *(self.vfl_addr as *mut VflDevice) }
    }

    pub fn pages_per_sublk(&self) -> u32 {
        self.geometry.pages_per_sublk as u32
    }

    pub fn bytes_per_page(&self) -> usize {
        self.geometry.bytes_per_page as usize
    }

    pub fn num_blocks(&self) -> u32 {
        self.geometry.num_blocks as u32
    }
}

pub fn state() -> &'static Mutex<YaftlState> {
    static STATE: OnceLock<Mutex<YaftlState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(YaftlState::default()))
}

pub fn reset_state() {
    let mut st = state().lock().unwrap();
    let keep_addr = st.vfl_addr;
    *st = YaftlState::default();
    st.vfl_addr = keep_addr;
}

pub fn vfl_info_get(st: &mut YaftlState, item: crate::vfl::VflInfo, out: &mut [u8]) -> u32 {
    st.vfl().get_info(item, out)
}
