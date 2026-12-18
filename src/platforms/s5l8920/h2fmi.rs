//! Port of `plat-s5l8920/h2fmi.c`.
//!
//! The hardware state machine, ECC/AES/whitening paths and tables follow the
//! original source. MMIO accesses go through the shared platform helpers and
//! host builds have guard limits around the hardware polling loops.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::aes::{
    aes_835_unwrap_key, aes_89B_decrypt, aes_encrypt, AES128, AES192, AES256, AESCustom,
    AESKeyLen,
};
use super::cdma::{dma_cancel, dma_init_channel, dma_set_aes, DmaAes};
use super::clock::{clock_gate_reset, clock_gate_switch, clock_get_frequency};
use super::platform::*;
use super::timer::{has_elapsed, timer_get_system_microtime, udelay};
use crate::arch_arm::arm::{data_cache_operation, enter_critical_section, leave_critical_section};
use crate::device::{self, DeviceInfo, DeviceOps};
use crate::drivers::ftl_yaftl::ftl_yaftl_ftl_device;
use crate::drivers::vfl_vfl::vfl_vfl_device_allocate;
use crate::drivers::vfl_vsvfl::vfl_vsvfl_device_allocate;
use crate::error::*;
use crate::ftl::{self, FtlDevice};
use crate::mtd::{self, MtdUsage};
use crate::nand::{self, NandDevice};
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::{DMASegmentInfo, FrequencyBase, ON};
use crate::sha1::{sha1_final, sha1_init, sha1_update, Sha1Ctx};
use crate::tasks;
use crate::util;
use crate::vfl::{self, VflDevice, VflSignatureStyle};
use core::ptr::null_mut;

pub const H2FMI_STATE_IDLE: u32 = 0;
pub const H2FMI_STATE_READ: u32 = 1;
pub const H2FMI_STATE_WRITE: u32 = 2;

pub const H2FMI_READ_IDLE: u32 = 0;
pub const H2FMI_READ_1: u32 = 1;
pub const H2FMI_READ_2: u32 = 2;
pub const H2FMI_READ_3: u32 = 3;
pub const H2FMI_READ_4: u32 = 4;
pub const H2FMI_READ_DONE: u32 = 5;

const H2FMI_BUS_COUNT: usize = 2;
const H2FMI_CE_PER_BUS: u32 = 8;
const H2FMI_CHIP_COUNT_USIZE: usize = 16;
const H2FMI_CHIPID_LENGTH_USIZE: usize = 8;
const H2FMI_MAP_SIZE: usize = 16;

#[derive(Clone, Copy, Default)]
pub struct H2fmiGeometry {
    pub field_0: u32,
    pub num_ce: u16,
    pub blocks_per_ce: u16,
    pub pages_per_block: u16,
    pub bytes_per_page: u16,
    pub bbt_format: u16,
    pub bytes_per_spare: u16,
    pub banks_per_ce_vfl: u16,
    pub banks_per_ce: u16,
    pub blocks_per_bank: u16,
    pub bank_address_space: u16,
    pub pages_per_block_2: u16,
    pub total_block_space: u16,
    pub unk1a: u16,
    pub unk1c: u32,
    pub vendor_type: u32,
    pub ecc_bits: u8,
    pub ecc_tag: u8,
    pub num_fmi: u32,
    pub blocks_per_bank_32: u32,
    pub banks_per_ce_32: u32,
    pub pages_per_block_32: u32,
    pub pages_per_block_2_32: u32,
    pub page_number_bit_width: u32,
    pub page_number_bit_width_2: u32,
    pub is_ppn: u32,
    pub num_ecc_bytes: u32,
    pub meta_per_logical_page: u32,
    pub field_60: u32,
    pub pages_per_ce: u32,
}

pub type h2fmi_geometry_t = H2fmiGeometry;

#[derive(Clone, Copy, Default)]
pub struct H2fmiFailureDetails {
    pub overall_status: u32,
}

pub type h2fmi_failure_details_t = H2fmiFailureDetails;

#[derive(Clone, Copy, Default)]
pub struct H2fmiState {
    pub state: u32,
    pub read_state: u32,
}

pub type h2fmi_state_t = H2fmiState;

#[derive(Clone, Copy)]
pub struct H2fmiStruct {
    pub bus_num: u32,
    pub base_address: u32,
    pub clock_gate: u32,
    pub bitmap: u32,
    pub num_chips: u32,
    pub dma0: u32,
    pub dma1: u32,
    pub is_ppn: u32,
    pub pages_per_block: u32,
    pub bbt_format: u32,
    pub bytes_per_spare: u32,
    pub blocks_per_ce: u32,
    pub banks_per_ce_vfl: u32,
    pub meta_per_logical_page: u32,
    pub ecc_bytes: u32,
    pub bytes_per_page: u32,
    pub banks_per_ce: u32,
    pub timing_register_cache_408: u32,
    pub page_size: u32,
    pub ecc_bits: u8,
    pub ecc_tag: i8,
    pub field_48: u32,
    pub aes_struct: DmaAes,
    pub aes_info: *mut DmaAes,
    pub aes_iv_pointer: *mut u8,
    pub state: H2fmiState,
    pub current_page_index: u32,
    pub num_pages: u32,
    pub field_80: u32,
    pub field_100: u32,
    pub chips: *mut u16,
    pub pages: *mut u32,
    pub data_segments: *mut DMASegmentInfo,
    pub meta_segments: *mut DMASegmentInfo,
    pub last_action_time: u64,
    pub time_interval: u64,
    pub stage_time_interval: u64,
    pub current_status: u32,
    pub needs_address_set: u32,
    pub current_chip: u16,
    pub page_ecc_output: *mut u8,
    pub num_pages_empty: u32,
    pub num_pages_failed: u32,
    pub num_pages_ecc_failed: u32,
    pub ecc_ptr: *mut u8,
    pub pages_done: u32,
    pub failure_details: H2fmiFailureDetails,
    pub field_170: u32,
    pub field_180: u32,
    pub field_182: [u8; 32],
}

impl Default for H2fmiStruct {
    fn default() -> Self {
        H2fmiStruct {
            bus_num: 0, base_address: 0, clock_gate: 0, bitmap: 0, num_chips: 0,
            dma0: 0, dma1: 0, is_ppn: 0, pages_per_block: 0, bbt_format: 0,
            bytes_per_spare: 0, blocks_per_ce: 0, banks_per_ce_vfl: 0,
            meta_per_logical_page: 0, ecc_bytes: 0, bytes_per_page: 0,
            banks_per_ce: 0, timing_register_cache_408: 0, page_size: 0,
            ecc_bits: 0, ecc_tag: 0, field_48: 0, aes_struct: DmaAes::default(),
            aes_info: core::ptr::null_mut(), aes_iv_pointer: core::ptr::null_mut(),
            state: H2fmiState::default(), current_page_index: 0, num_pages: 0,
            field_80: 0, field_100: 0, chips: core::ptr::null_mut(),
            pages: core::ptr::null_mut(), data_segments: core::ptr::null_mut(),
            meta_segments: core::ptr::null_mut(), last_action_time: 0,
            time_interval: 0, stage_time_interval: 0, current_status: 0,
            needs_address_set: 0, current_chip: 0, page_ecc_output: core::ptr::null_mut(),
            num_pages_empty: 0, num_pages_failed: 0, num_pages_ecc_failed: 0,
            ecc_ptr: core::ptr::null_mut(), pages_done: 0,
            failure_details: H2fmiFailureDetails::default(), field_170: 0,
            field_180: 0, field_182: [0; 32],
        }
    }
}

pub type h2fmi_struct_t = H2fmiStruct;

pub static mut DKey: [u8; 32] = [0; 32];
pub static mut EMF: [u8; 32] = [0; 32];
pub static mut H2FMI_DATA_WHITENING_ENABLED: u32 = 0;
pub static mut H2FMI_EMF: u32 = 0;
pub static mut H2FMI_EMF_IV_INPUT: u32 = 0;
pub static mut H2FMI_EMF_IV_OFFSET: u32 = 0;
pub static mut H2FMI_EMF_SHA: u32 = 0;

impl H2fmiGeometry {
    pub const fn const_default() -> Self {
        H2fmiGeometry {
            field_0: 0, num_ce: 0, blocks_per_ce: 0, pages_per_block: 0,
            bytes_per_page: 0, bbt_format: 0, bytes_per_spare: 0,
            banks_per_ce_vfl: 0, banks_per_ce: 0, blocks_per_bank: 0,
            bank_address_space: 0, pages_per_block_2: 0, total_block_space: 0,
            unk1a: 0, unk1c: 0, vendor_type: 0, ecc_bits: 0, ecc_tag: 0,
            num_fmi: 0, blocks_per_bank_32: 0, banks_per_ce_32: 0,
            pages_per_block_32: 0, pages_per_block_2_32: 0,
            page_number_bit_width: 0, page_number_bit_width_2: 0, is_ppn: 0,
            num_ecc_bytes: 0, meta_per_logical_page: 0, field_60: 0,
            pages_per_ce: 0,
        }
    }
}

impl H2fmiStruct {
    pub const fn const_default() -> Self {
        H2fmiStruct {
            bus_num: 0, base_address: 0, clock_gate: 0, bitmap: 0, num_chips: 0,
            dma0: 0, dma1: 0, is_ppn: 0, pages_per_block: 0, bbt_format: 0,
            bytes_per_spare: 0, blocks_per_ce: 0, banks_per_ce_vfl: 0,
            meta_per_logical_page: 0, ecc_bytes: 0, bytes_per_page: 0,
            banks_per_ce: 0, timing_register_cache_408: 0, page_size: 0,
            ecc_bits: 0, ecc_tag: 0, field_48: 0, aes_struct: DmaAes {
                inverse: 0, type_: 0, key: core::ptr::null_mut(), data_size: 0,
                iv_generator: None, iv_parameter: 0,
            },
            aes_info: core::ptr::null_mut(), aes_iv_pointer: core::ptr::null_mut(),
            state: H2fmiState { state: 0, read_state: 0 }, current_page_index: 0,
            num_pages: 0, field_80: 0, field_100: 0,
            chips: core::ptr::null_mut(), pages: core::ptr::null_mut(),
            data_segments: core::ptr::null_mut(), meta_segments: core::ptr::null_mut(),
            last_action_time: 0, time_interval: 0, stage_time_interval: 0,
            current_status: 0, needs_address_set: 0, current_chip: 0,
            page_ecc_output: core::ptr::null_mut(), num_pages_empty: 0,
            num_pages_failed: 0, num_pages_ecc_failed: 0,
            ecc_ptr: core::ptr::null_mut(), pages_done: 0,
            failure_details: H2fmiFailureDetails { overall_status: 0 },
            field_170: 0, field_180: 0, field_182: [0; 32],
        }
    }

    const fn const_bus(bus_num: u32, base_address: u32, clock_gate: u32, dma0: u32, dma1: u32) -> Self {
        let mut f = Self::const_default();
        f.bus_num = bus_num;
        f.base_address = base_address;
        f.clock_gate = clock_gate;
        f.dma0 = dma0;
        f.dma1 = dma1;
        f
    }
}

pub static mut H2FMI_GEOMETRY: H2fmiGeometry = H2fmiGeometry::const_default();
pub static mut FMI0: H2fmiStruct = H2fmiStruct::const_bus(0, 0x8120_0000, 0x26, 5, 6);
pub static mut FMI1: H2fmiStruct = H2fmiStruct::const_bus(1, 0x8130_0000, 0x27, 7, 8);

#[derive(Clone, Copy, Default)]
struct NandChipId {
    chip_id: u32,
    unk1: u32,
}

#[derive(Clone, Copy, Default)]
struct NandSmthStruct {
    some_array: [u8; 8],
    symmetric_masks: [u32; 3],
}

#[derive(Clone, Copy)]
#[allow(dead_code)]
struct NandChipInfo {
    chip_id: NandChipId,
    blocks_per_ce: u16,
    pages_per_block: u16,
    bytes_per_page: u16,
    bytes_per_spare: u16,
    unk5: u16,
    unk6: u16,
    unk7: u32,
    banks_per_ce: u16,
    unk9: u16,
}

#[derive(Clone, Copy, Default)]
struct NandBoardId {
    num_busses: u8,
    num_symmetric: u8,
    chip_id: NandChipId,
    unk3: u8,
    chip_id2: NandChipId,
    unk4: u8,
}

#[derive(Clone, Copy)]
struct NandBoardInfo {
    board_id: NandBoardId,
    vendor_type: u32,
}

#[derive(Clone, Copy)]
struct NandTimingInfo {
    board_id: NandBoardId,
    unk1: u8,
    unk2: u8,
    unk3: u8,
    unk4: u8,
    unk5: u8,
    unk6: u8,
    unk7: u8,
    unk8: u8,
}

struct NandInfo {
    chip_info: *const NandChipInfo,
    board_info: *const NandBoardInfo,
    timing_info: *const NandTimingInfo,
    some_mask: *const NandSmthStruct,
    some_array: *const u32,
}

#[derive(Clone, Copy, Default)]
#[allow(dead_code)]
struct H2fmiTimingSetup {
    freq: u64,
    c: u32,
    d: u32,
    e: u32,
    f: u32,
    g: u32,
    h: u32,
    i: u32,
    j: u32,
    k: u32,
    l: u32,
    m: u32,
    n: u32,
    o: u32,
    p: u32,
    q: u32,
    r: u32,
}

#[derive(Clone, Copy)]
struct H2fmiDmaTask {
    task: *mut tasks::TaskDescriptor,
    next: *mut H2fmiDmaTask,
}

#[derive(Clone, Copy)]
struct H2fmiDmaState {
    signalled: u32,
    b: u32,
    head: *mut H2fmiDmaTask,
    tail: *mut H2fmiDmaTask,
}

const DMA_STATE_DEFAULT: H2fmiDmaState = H2fmiDmaState {
    signalled: 0,
    b: 0,
    head: core::ptr::null_mut(),
    tail: core::ptr::null_mut(),
};

#[derive(Clone, Copy)]
struct H2fmiMapEntry {
    bus: u32,
    chip: u16,
}

const MAP_ENTRY_EMPTY: H2fmiMapEntry = H2fmiMapEntry {
    bus: 0xFFFF_FFFF,
    chip: 0xFFFF,
};
static NAND_CHIP_INFO: [NandChipInfo; 22] = [
    NandChipInfo { chip_id: NandChipId { chip_id: 0x7294d7ec, unk1: 0x00000000 }, blocks_per_ce: 0x1038, pages_per_block: 0x0080, bytes_per_page: 0x2000, bytes_per_spare: 0x01b4, unk5: 0x000c, unk6: 0x0000, unk7: 0x00000008, banks_per_ce: 0x0001, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0x72d5deec, unk1: 0x00000000 }, blocks_per_ce: 0x2070, pages_per_block: 0x0080, bytes_per_page: 0x2000, bytes_per_spare: 0x01b4, unk5: 0x000c, unk6: 0x0000, unk7: 0x00000008, banks_per_ce: 0x0002, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0x29d5d7ec, unk1: 0x00000000 }, blocks_per_ce: 0x2000, pages_per_block: 0x0080, bytes_per_page: 0x1000, bytes_per_spare: 0x00da, unk5: 0x0008, unk6: 0x0000, unk7: 0x00000002, banks_per_ce: 0x0002, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0x2994d5ec, unk1: 0x00000000 }, blocks_per_ce: 0x1000, pages_per_block: 0x0080, bytes_per_page: 0x1000, bytes_per_spare: 0x00da, unk5: 0x0008, unk6: 0x0000, unk7: 0x00000002, banks_per_ce: 0x0001, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0xb614d5ec, unk1: 0x00000000 }, blocks_per_ce: 0x1000, pages_per_block: 0x0080, bytes_per_page: 0x1000, bytes_per_spare: 0x0080, unk5: 0x0004, unk6: 0x0000, unk7: 0x00000002, banks_per_ce: 0x0001, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0xb655d7ec, unk1: 0x00000000 }, blocks_per_ce: 0x2000, pages_per_block: 0x0080, bytes_per_page: 0x1000, bytes_per_spare: 0x0080, unk5: 0x0004, unk6: 0x0000, unk7: 0x00000002, banks_per_ce: 0x0002, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0xb614d5ad, unk1: 0x00000000 }, blocks_per_ce: 0x1000, pages_per_block: 0x0080, bytes_per_page: 0x1000, bytes_per_spare: 0x0080, unk5: 0x0004, unk6: 0x0000, unk7: 0x00000003, banks_per_ce: 0x0001, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0x3294e798, unk1: 0x00000000 }, blocks_per_ce: 0x1004, pages_per_block: 0x0080, bytes_per_page: 0x2000, bytes_per_spare: 0x01c0, unk5: 0x0010, unk6: 0x0000, unk7: 0x00000001, banks_per_ce: 0x0001, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0xba94d598, unk1: 0x00000000 }, blocks_per_ce: 0x1000, pages_per_block: 0x0080, bytes_per_page: 0x1000, bytes_per_spare: 0x00da, unk5: 0x0008, unk6: 0x0000, unk7: 0x00000001, banks_per_ce: 0x0001, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0xba95d798, unk1: 0x00000000 }, blocks_per_ce: 0x2000, pages_per_block: 0x0080, bytes_per_page: 0x1000, bytes_per_spare: 0x00da, unk5: 0x0008, unk6: 0x0000, unk7: 0x00000001, banks_per_ce: 0x0002, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0x3294d798, unk1: 0x00000000 }, blocks_per_ce: 0x1034, pages_per_block: 0x0080, bytes_per_page: 0x2000, bytes_per_spare: 0x0178, unk5: 0x0008, unk6: 0x0000, unk7: 0x00000001, banks_per_ce: 0x0001, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0x3295de98, unk1: 0x00000000 }, blocks_per_ce: 0x2068, pages_per_block: 0x0080, bytes_per_page: 0x2000, bytes_per_spare: 0x0178, unk5: 0x0008, unk6: 0x0000, unk7: 0x00000001, banks_per_ce: 0x0002, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0x3295ee98, unk1: 0x00000000 }, blocks_per_ce: 0x2008, pages_per_block: 0x0080, bytes_per_page: 0x2000, bytes_per_spare: 0x01c0, unk5: 0x0018, unk6: 0x0000, unk7: 0x00000001, banks_per_ce: 0x0002, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0x3e94d789, unk1: 0x00000000 }, blocks_per_ce: 0x2000, pages_per_block: 0x0080, bytes_per_page: 0x1000, bytes_per_spare: 0x00da, unk5: 0x0010, unk6: 0x0000, unk7: 0x00000005, banks_per_ce: 0x0001, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0x3ed5d789, unk1: 0x00000000 }, blocks_per_ce: 0x2000, pages_per_block: 0x0080, bytes_per_page: 0x1000, bytes_per_spare: 0x00da, unk5: 0x0008, unk6: 0x0000, unk7: 0x00000006, banks_per_ce: 0x0002, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0x3ed5d72c, unk1: 0x00000000 }, blocks_per_ce: 0x2000, pages_per_block: 0x0080, bytes_per_page: 0x1000, bytes_per_spare: 0x00da, unk5: 0x0008, unk6: 0x0000, unk7: 0x00000005, banks_per_ce: 0x0002, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0x3e94d72c, unk1: 0x00000000 }, blocks_per_ce: 0x2000, pages_per_block: 0x0080, bytes_per_page: 0x1000, bytes_per_spare: 0x00da, unk5: 0x000c, unk6: 0x0000, unk7: 0x00000007, banks_per_ce: 0x0001, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0x4604682c, unk1: 0x00000000 }, blocks_per_ce: 0x1000, pages_per_block: 0x0100, bytes_per_page: 0x1000, bytes_per_spare: 0x00e0, unk5: 0x000c, unk6: 0x0000, unk7: 0x00000007, banks_per_ce: 0x0001, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0x3294d745, unk1: 0x00000000 }, blocks_per_ce: 0x1000, pages_per_block: 0x0080, bytes_per_page: 0x2000, bytes_per_spare: 0x0178, unk5: 0x0008, unk6: 0x0000, unk7: 0x00000009, banks_per_ce: 0x0001, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0x3295de45, unk1: 0x00000000 }, blocks_per_ce: 0x2000, pages_per_block: 0x0080, bytes_per_page: 0x2000, bytes_per_spare: 0x0178, unk5: 0x0008, unk6: 0x0000, unk7: 0x00000009, banks_per_ce: 0x0002, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0x32944845, unk1: 0x00000000 }, blocks_per_ce: 0x1000, pages_per_block: 0x0080, bytes_per_page: 0x2000, bytes_per_spare: 0x01c0, unk5: 0x0008, unk6: 0x0000, unk7: 0x00000009, banks_per_ce: 0x0001, unk9: 0x0000 },
    NandChipInfo { chip_id: NandChipId { chip_id: 0x32956845, unk1: 0x00000000 }, blocks_per_ce: 0x2000, pages_per_block: 0x0080, bytes_per_page: 0x2000, bytes_per_spare: 0x01c0, unk5: 0x0008, unk6: 0x0000, unk7: 0x00000009, banks_per_ce: 0x0002, unk9: 0x0000 },
];
static NAND_BOARD_INFO: [NandBoardInfo; 33] = [
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x7294d7ec, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x7294d7ec, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 2, chip_id: NandChipId { chip_id: 0x7294d7ec, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x7294d7ec, unk1: 0x00000000 }, unk4: 2 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x29d5d7ec, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 1, num_symmetric: 1, chip_id: NandChipId { chip_id: 0xb655d7ec, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x2994d5ec, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x72d5deec, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 1, num_symmetric: 1, chip_id: NandChipId { chip_id: 0xb614d5ec, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 1, num_symmetric: 1, chip_id: NandChipId { chip_id: 0xba94d598, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3294d798, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3294d798, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3295de98, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 2, chip_id: NandChipId { chip_id: 0x3295de98, unk1: 0x00000000 }, unk3: 6, chip_id2: NandChipId { chip_id: 0x3295de98, unk1: 0x00000000 }, unk4: 6 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3294e798, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3294e798, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3295ee98, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 1, num_symmetric: 1, chip_id: NandChipId { chip_id: 0xb614d5ad, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0xb614d5ad, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 2, chip_id: NandChipId { chip_id: 0xb614d5ad, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0xb614d5ad, unk1: 0x00000000 }, unk4: 4 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3e94d789, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 1, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3ed5d789, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3e94d72c, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3e94d72c, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 1, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3ed5d72c, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3294d745, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3295de45, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 2, chip_id: NandChipId { chip_id: 0xba95d798, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0xba95d798, unk1: 0x00000000 }, unk4: 4 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x4604682c, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x4604682c, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 2, chip_id: NandChipId { chip_id: 0x4604682c, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x4604682c, unk1: 0x00000000 }, unk4: 4 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3294d745, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00010001 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x32944845, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00150011 },
    NandBoardInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x32956845, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, vendor_type: 0x00150011 },
];
static NAND_TIMING_INFO: [NandTimingInfo; 32] = [
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x7294d7ec, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x1e, unk2: 0x0f, unk3: 0x0a, unk4: 0x1e, unk5: 0x0f, unk6: 0x0a, unk7: 0x19, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x7294d7ec, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x1e, unk2: 0x0f, unk3: 0x0a, unk4: 0x1e, unk5: 0x0f, unk6: 0x0a, unk7: 0x19, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 2, chip_id: NandChipId { chip_id: 0x7294d7ec, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x7294d7ec, unk1: 0x00000000 }, unk4: 2 }, unk1: 0x1e, unk2: 0x0f, unk3: 0x0a, unk4: 0x1e, unk5: 0x0f, unk6: 0x0a, unk7: 0x19, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x72d5deec, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x1e, unk2: 0x0f, unk3: 0x0a, unk4: 0x1e, unk5: 0x0f, unk6: 0x0a, unk7: 0x14, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x29d5d7ec, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x1e, unk2: 0x0f, unk3: 0x0a, unk4: 0x1e, unk5: 0x0f, unk6: 0x0a, unk7: 0x14, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x2994d5ec, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x1e, unk2: 0x0f, unk3: 0x0a, unk4: 0x1e, unk5: 0x0f, unk6: 0x0a, unk7: 0x14, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 1, num_symmetric: 1, chip_id: NandChipId { chip_id: 0xb614d5ec, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x19, unk2: 0x0c, unk3: 0x05, unk4: 0x1e, unk5: 0x14, unk6: 0x0a, unk7: 0x14, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 1, num_symmetric: 1, chip_id: NandChipId { chip_id: 0xb655d7ec, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x2d, unk2: 0x19, unk3: 0x0f, unk4: 0x32, unk5: 0x19, unk6: 0x0f, unk7: 0x1e, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 1, num_symmetric: 1, chip_id: NandChipId { chip_id: 0xb614d5ad, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x19, unk2: 0x0c, unk3: 0x0a, unk4: 0x19, unk5: 0x0c, unk6: 0x0a, unk7: 0x14, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0xb614d5ad, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x19, unk2: 0x0c, unk3: 0x0a, unk4: 0x19, unk5: 0x0c, unk6: 0x0a, unk7: 0x14, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 2, chip_id: NandChipId { chip_id: 0xb614d5ad, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0xb614d5ad, unk1: 0x00000000 }, unk4: 4 }, unk1: 0x19, unk2: 0x0c, unk3: 0x0a, unk4: 0x19, unk5: 0x0c, unk6: 0x0a, unk7: 0x14, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3294d798, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x19, unk2: 0x0c, unk3: 0x0a, unk4: 0x19, unk5: 0x0c, unk6: 0x0a, unk7: 0x14, unk8: 0x19 },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3294d798, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x19, unk2: 0x0c, unk3: 0x0a, unk4: 0x19, unk5: 0x0c, unk6: 0x0a, unk7: 0x14, unk8: 0x19 },
    NandTimingInfo { board_id: NandBoardId { num_busses: 1, num_symmetric: 1, chip_id: NandChipId { chip_id: 0xba94d598, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x1e, unk2: 0x0f, unk3: 0x0a, unk4: 0x1e, unk5: 0x0f, unk6: 0x0f, unk7: 0x19, unk8: 0x1e },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 2, chip_id: NandChipId { chip_id: 0xba95d798, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0xba95d798, unk1: 0x00000000 }, unk4: 4 }, unk1: 0x1e, unk2: 0x0f, unk3: 0x0a, unk4: 0x1e, unk5: 0x0f, unk6: 0x0f, unk7: 0x19, unk8: 0x1e },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3295de98, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x19, unk2: 0x0c, unk3: 0x0a, unk4: 0x19, unk5: 0x0c, unk6: 0x0a, unk7: 0x14, unk8: 0x19 },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 2, chip_id: NandChipId { chip_id: 0x3295de98, unk1: 0x00000000 }, unk3: 6, chip_id2: NandChipId { chip_id: 0x3295de98, unk1: 0x00000000 }, unk4: 6 }, unk1: 0x19, unk2: 0x0c, unk3: 0x0a, unk4: 0x19, unk5: 0x0c, unk6: 0x0a, unk7: 0x14, unk8: 0x19 },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3294e798, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x19, unk2: 0x0c, unk3: 0x0a, unk4: 0x19, unk5: 0x0c, unk6: 0x0a, unk7: 0x14, unk8: 0x19 },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3295ee98, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x19, unk2: 0x0c, unk3: 0x0a, unk4: 0x19, unk5: 0x0c, unk6: 0x0a, unk7: 0x14, unk8: 0x19 },
    NandTimingInfo { board_id: NandBoardId { num_busses: 1, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3ed5d789, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x19, unk2: 0x0a, unk3: 0x0f, unk4: 0x19, unk5: 0x0a, unk6: 0x0f, unk7: 0x14, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3e94d789, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x14, unk2: 0x0a, unk3: 0x07, unk4: 0x14, unk5: 0x0a, unk6: 0x07, unk7: 0x10, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 1, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3ed5d72c, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x19, unk2: 0x0a, unk3: 0x0f, unk4: 0x19, unk5: 0x0a, unk6: 0x0f, unk7: 0x14, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3e94d72c, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x14, unk2: 0x0a, unk3: 0x07, unk4: 0x14, unk5: 0x0a, unk6: 0x07, unk7: 0x10, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3e94d72c, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x14, unk2: 0x0a, unk3: 0x07, unk4: 0x14, unk5: 0x0a, unk6: 0x07, unk7: 0x10, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x4604682c, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x19, unk2: 0x0c, unk3: 0x0a, unk4: 0x19, unk5: 0x0c, unk6: 0x0a, unk7: 0x14, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x4604682c, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x19, unk2: 0x0c, unk3: 0x0a, unk4: 0x19, unk5: 0x0c, unk6: 0x0a, unk7: 0x14, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 2, chip_id: NandChipId { chip_id: 0x4604682c, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x4604682c, unk1: 0x00000000 }, unk4: 4 }, unk1: 0x19, unk2: 0x0c, unk3: 0x0a, unk4: 0x19, unk5: 0x0c, unk6: 0x0a, unk7: 0x14, unk8: 0x0f },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3294e798, unk1: 0x00000000 }, unk3: 2, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x19, unk2: 0x0c, unk3: 0x0a, unk4: 0x19, unk5: 0x0c, unk6: 0x0a, unk7: 0x14, unk8: 0x19 },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3294d745, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x19, unk2: 0x0c, unk3: 0x0a, unk4: 0x19, unk5: 0x0c, unk6: 0x0a, unk7: 0x14, unk8: 0x1e },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x3295de45, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x19, unk2: 0x0c, unk3: 0x0a, unk4: 0x19, unk5: 0x0c, unk6: 0x0a, unk7: 0x14, unk8: 0x1e },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x32944845, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x19, unk2: 0x0c, unk3: 0x0a, unk4: 0x19, unk5: 0x0c, unk6: 0x0a, unk7: 0x14, unk8: 0x19 },
    NandTimingInfo { board_id: NandBoardId { num_busses: 2, num_symmetric: 1, chip_id: NandChipId { chip_id: 0x32956845, unk1: 0x00000000 }, unk3: 4, chip_id2: NandChipId { chip_id: 0x00000000, unk1: 0x00000000 }, unk4: 0 }, unk1: 0x19, unk2: 0x0c, unk3: 0x0a, unk4: 0x19, unk5: 0x0c, unk6: 0x0a, unk7: 0x14, unk8: 0x19 },
];

static NAND_SMTH: NandSmthStruct = NandSmthStruct {
    some_array: [1, 1, 1, 10, 6, 3, 3, 0],
    symmetric_masks: [0xF0F, 0, 0],
};
static NAND_SOME_ARRAY: [u32; 3] = [0xC, 0xA, 0];

static mut H2FMI_DMA_STATE: [H2fmiDmaState; 28] = [DMA_STATE_DEFAULT; 28];
static mut H2FMI_DMA_STATE_INITIALIZED: i32 = 0;
static mut H2FMI_DEVICE: Option<NandDevice> = None;
static mut H2FMI_VFL_DEVICE: Option<Box<VflDevice>> = None;
static mut H2FMI_FTL_DEVICE: Option<Box<FtlDevice>> = None;
static mut H2FMI_MAP: [H2fmiMapEntry; H2FMI_MAP_SIZE] = [MAP_ENTRY_EMPTY; H2FMI_MAP_SIZE];
static mut H2FMI_HASH_TABLE: [u32; 256] = [0; 256];
static mut H2FMI_WMR_DATA: *mut u8 = null_mut();
static mut H2FMI_FTL_COUNT: u32 = 0;
static mut H2FMI_FTL_DATABUF: u32 = 0;
static mut H2FMI_FTL_SMTH: [u32; 2] = [0, 0];
static mut H2FMI_AES_ENABLED: u32 = 0;
static mut H2FMI_KEY: *mut u32 = core::ptr::addr_of_mut!(EMF) as *mut u32;
static mut H2FMI_KEYLENGTH: AESKeyLen = AES256;
static mut H2FMI_AES_KEY_1: [u32; 4] = [0x95AE5DF6, 0x426C900E, 0x58CC54B2, 0xCEEE78FC];
static mut H2FMI_AES_KEY_2: [u32; 4] = [0xAB42A792, 0xBF69C908, 0x12946C00, 0xA579CCD3];

#[inline]
pub fn h2fmi_reg(fmi: *const H2fmiStruct, offset: u32) -> u32 {
    unsafe { (*fmi).base_address.wrapping_add(offset) }
}

#[inline]
unsafe fn fmi_read(fmi: *const H2fmiStruct, offset: u32) -> u32 {
    read_reg((*fmi).base_address, offset)
}

#[inline]
unsafe fn fmi_write(fmi: *mut H2fmiStruct, offset: u32, value: u32) {
    write_reg((*fmi).base_address, offset, value);
}

#[inline]
unsafe fn fmi_reg_read(address: u32) -> u32 {
    read_reg(address, 0)
}

pub fn h2fmi_set_emf(enable: u32, iv_input: u32) {
    unsafe {
        H2FMI_EMF = enable;
        if iv_input != 0 {
            H2FMI_EMF_IV_INPUT = iv_input;
        }
    }
}

pub fn h2fmi_get_emf() -> u32 {
    unsafe { H2FMI_EMF }
}

pub fn h2fmi_set_key(enable: u32, key: *mut u8, length: u32, sha: u32, offset: u32) {
    unsafe {
        if enable != 0 {
            H2FMI_KEY = key as *mut u32;
            H2FMI_KEYLENGTH = match length {
                0 => AES128,
                1 => AES192,
                2 => AES256,
                _ => AES256,
            };
            H2FMI_EMF_SHA = sha;
            H2FMI_EMF_IV_OFFSET = offset;
        } else {
            H2FMI_KEY = core::ptr::addr_of_mut!(EMF) as *mut u32;
            H2FMI_KEYLENGTH = AES256;
            H2FMI_EMF_SHA = 0;
            H2FMI_EMF_IV_OFFSET = 0;
        }
    }
}

fn compare_board_ids(a: &NandBoardId, b: &NandBoardId) -> bool {
    a.num_busses == b.num_busses
        && a.num_symmetric == b.num_symmetric
        && a.chip_id.chip_id == b.chip_id.chip_id
        && a.chip_id.unk1 == b.chip_id.unk1
        && a.unk3 == b.unk3
        && a.chip_id2.chip_id == b.chip_id2.chip_id
        && a.chip_id2.unk1 == b.chip_id2.unk1
        && a.unk4 == b.unk4
}

fn count_bits(mut val: u32) -> i32 {
    let mut ret = 0;
    while val > 0 {
        if val & 1 != 0 {
            ret += 1;
        }
        val >>= 1;
    }
    ret
}

unsafe fn h2fmi_wait_for_done(_fmi: *mut H2fmiStruct, _reg: u32, _mask: u32, _val: u32) -> i32 {
    let start_time = timer_get_system_microtime();
    let mut guard = 0u32;
    while (fmi_reg_read(_reg) & _mask) != _val {
        tasks::task_yield();
        guard = guard.wrapping_add(1);
        if has_elapsed(start_time, 10000) != 0
            || (cfg!(not(target_arch = "arm")) && guard > 16)
        {
            util::buffer_printf(&format!("h2mi: timout on 0x{:08x} failed.\n", _reg));
            return -1;
        }
    }
    0
}

unsafe fn h2fmi_read(_fmi: *mut H2fmiStruct, _dest: *mut u8, _amt: i32) -> i32 {
    let old_val = fmi_read(_fmi, 0x408);
    fmi_write(_fmi, 0x408, 0);
    fmi_write(_fmi, 0x424, 0);

    if !_dest.is_null() {
        let mut i = 0i32;
        while i < _amt {
            fmi_write(_fmi, 0x410, 0x50);
            udelay(1);
            *_dest.add(i as usize) = fmi_read(_fmi, 0x448) as u8;
            fmi_write(_fmi, 0x410, 0);
            i += 1;
        }
    }

    fmi_write(_fmi, 0x408, old_val);
    0
}

unsafe fn h2fmi_device_reset(_fmi: *mut H2fmiStruct) {
    clock_gate_reset((*_fmi).clock_gate);
    fmi_write(_fmi, 0x400, 1);
    fmi_write(_fmi, 0x408, (*_fmi).timing_register_cache_408);
}

unsafe fn h2fmi_device_reset_814(_fmi: *mut H2fmiStruct) {
    fmi_write(_fmi, 0x814, 0);
}

unsafe fn h2fmi_enable_chip(_fmi: *mut H2fmiStruct, _chip: u8) {
    let chip_fmi = if (_chip >> 3) != 0 {
        core::ptr::addr_of_mut!(FMI1)
    } else {
        core::ptr::addr_of_mut!(FMI0)
    };
    if (*_fmi).bus_num == 0 && (((*_fmi).bitmap as u16) & 0xFF00) != 0 {
        let fmi = if (*chip_fmi).bus_num == 0 {
            core::ptr::addr_of_mut!(FMI1)
        } else {
            core::ptr::addr_of_mut!(FMI0)
        };
        fmi_write(fmi, 0x40C, 0);
    }
    fmi_write(chip_fmi, 0x40C, 1u32 << (_chip % 8));
}

unsafe fn h2fmi_disable_chip(_chip: u8) {
    let fmi = if (_chip & 0x8) != 0 {
        core::ptr::addr_of_mut!(FMI1)
    } else {
        core::ptr::addr_of_mut!(FMI0)
    };
    let current = fmi_read(fmi, 0x40C);
    fmi_write(fmi, 0x40C, current & !(1u32 << (_chip & 0x7)));
}

unsafe fn h2fmi_disable_bus(_fmi: *mut H2fmiStruct) {
    fmi_write(_fmi, 0x40C, 0);
}

unsafe fn h2fmi_init_bus(_fmi: *mut H2fmiStruct) -> i32 {
    clock_gate_switch((*_fmi).clock_gate, ON);
    (*_fmi).bitmap = 0;
    (*_fmi).num_chips = 0;

    (*_fmi).timing_register_cache_408 = 0xFFFF;
    fmi_write(_fmi, 0x408, (*_fmi).timing_register_cache_408);
    (*_fmi).field_180 = 0xFFFFFFFF;

    h2fmi_device_reset(_fmi);
    h2fmi_device_reset_814(_fmi);
    0
}

unsafe fn h2fmi_nand_reset(_fmi: *mut H2fmiStruct, _chip: u8) -> i32 {
    h2fmi_enable_chip(_fmi, _chip);
    fmi_write(_fmi, 0x414, 0xFF);
    fmi_write(_fmi, 0x410, 1);
    let ret = h2fmi_wait_for_done(
        _fmi,
        h2fmi_reg(_fmi, 0x444),
        1,
        1,
    );
    h2fmi_disable_chip(_chip);
    ret
}

unsafe fn h2fmi_nand_reset_all(_fmi: *mut H2fmiStruct) -> i32 {
    let mut i = 0u8;
    while i < H2FMI_CHIP_COUNT as u8 {
        let ret = h2fmi_nand_reset(_fmi, i);
        if ret != 0 {
            return ret;
        }
        i += 1;
    }
    0
}

unsafe fn h2fmi_read_chipid(
    _fmi: *mut H2fmiStruct,
    _chip: u8,
    _buffer: *mut u8,
    _unk: u8,
) -> i32 {
    h2fmi_enable_chip(_fmi, _chip);
    fmi_write(_fmi, 0x414, 0x90);
    fmi_write(_fmi, 0x418, _unk as u32);
    fmi_write(_fmi, 0x420, 0);
    fmi_write(_fmi, 0x410, 9);

    let mut ret = h2fmi_wait_for_done(_fmi, h2fmi_reg(_fmi, 0x444), 9, 9);
    if ret == 0 {
        ret = h2fmi_read(_fmi, _buffer, H2FMI_CHIPID_LENGTH as i32);
    }
    h2fmi_disable_chip(_chip);
    ret
}

unsafe fn h2fmi_check_chipid(
    _fmi: *mut H2fmiStruct,
    mut _id: *mut u8,
    _base: *mut u8,
    _unk: i32,
) -> i32 {
    let _ = _unk;
    (*_fmi).num_chips = 0;
    (*_fmi).bitmap = 0;

    let mut i = 0u8;
    while i < H2FMI_CHIP_COUNT as u8 {
        let mut matched = true;
        let mut all_ff = true;
        let mut all_zero = true;
        for k in 0..6usize {
            let a = *_id.add(k);
            let b = *_base.add(k);
            if a != b {
                matched = false;
            }
            if a != 0xFF {
                all_ff = false;
            }
            if a != 0 {
                all_zero = false;
            }
        }
        if matched {
            util::buffer_printf(&format!(
                "fmi: Found chip ID {:2x} {:2x} {:2x} {:2x} {:2x} {:2x} on fmi{}:ce{}.\n",
                *_id,
                *_id.add(1),
                *_id.add(2),
                *_id.add(3),
                *_id.add(4),
                *_id.add(5),
                (*_fmi).bus_num,
                i
            ));
            (*_fmi).bitmap |= 1u32 << i;
            (*_fmi).num_chips += 1;
        } else if !all_ff && !all_zero {
            util::buffer_printf(&format!(
                "fmi: Ignoring mismatched chip with ID {:2x} {:2x} {:2x} {:2x} {:2x} {:2x} on fmi{}:ce{}.\n",
                *_id,
                *_id.add(1),
                *_id.add(2),
                *_id.add(3),
                *_id.add(4),
                *_id.add(5),
                (*_fmi).bus_num,
                i
            ));
        }
        _id = _id.add(H2FMI_CHIPID_LENGTH_USIZE);
        i += 1;
    }
    0
}

unsafe fn h2fmi_reset_and_read_chipids(
    _fmi: *mut H2fmiStruct,
    mut _buffer: *mut u8,
    _unk: u8,
) -> i32 {
    (*_fmi).num_chips = 0;
    (*_fmi).bitmap = 0;

    let mut ret = h2fmi_nand_reset_all(_fmi);
    if ret != 0 {
        return ret;
    }

    let mut i = 0u8;
    while i < H2FMI_CHIP_COUNT as u8 {
        ret = h2fmi_read_chipid(_fmi, i, _buffer, _unk);
        if ret != 0 {
            return ret;
        }
        _buffer = _buffer.add(H2FMI_CHIPID_LENGTH_USIZE);
        i += 1;
    }
    ret
}

unsafe fn h2fmi_nand_find_info(
    _id: *mut u8,
    _busses: *mut *mut H2fmiStruct,
    _count: i32,
) -> Option<Box<NandInfo>> {
    let mut chip_id = [0u8; H2FMI_CHIPID_LENGTH_USIZE];
    let mut bitmap = 0u32;
    let mut found = 0i32;
    let mut board_id = NandBoardId::default();

    board_id.num_busses = _count as u8;

    let mut i = 0usize;
    while i < H2FMI_CHIP_COUNT_USIZE {
        if !(*_busses.add(i)).is_null() {
            let cur = core::slice::from_raw_parts(_id.add(i * H2FMI_CHIPID_LENGTH_USIZE), H2FMI_CHIPID_LENGTH_USIZE);
            if found > 0 {
                if cur != &chip_id[..] {
                    util::buffer_printf("fmi: ChipIDs do not match.\n");
                    let a0 = board_id.chip_id.chip_id.to_ne_bytes();
                    let a1 = board_id.chip_id.unk1.to_ne_bytes();
                    util::buffer_printf(&format!(
                        "fmi: {:02x} {:02x} {:02x} {:02x} {:02x} {:02x}\n",
                        a0[0], a0[1], a0[2], a0[3], a1[0], a1[1]
                    ));
                    util::buffer_printf(&format!(
                        "fmi: {:02x} {:02x} {:02x} {:02x} {:02x} {:02x}\n",
                        cur[0], cur[1], cur[2], cur[3], cur[4], cur[5]
                    ));
                    return None;
                }
            } else {
                chip_id.copy_from_slice(cur);
            }
            found += 1;
            bitmap |= 1u32 << i;
        }
        i += 1;
    }

    let mut mask_idx = 0usize;
    let mut mask = NAND_SMTH.symmetric_masks[mask_idx];
    let bit_count = count_bits(bitmap & mask);
    while mask != 0 {
        let bits = bitmap & mask;
        if bits != 0 {
            if count_bits(bits) != bit_count {
                util::buffer_printf("fmi: Chip IDs not symmetric.\n");
                return None;
            }
            board_id.num_symmetric = board_id.num_symmetric.wrapping_add(1);
        }
        mask_idx += 1;
        if mask_idx >= NAND_SMTH.symmetric_masks.len() {
            break;
        }
        mask = NAND_SMTH.symmetric_masks[mask_idx];
    }

    let mut info = Box::new(NandInfo {
        chip_info: core::ptr::null(),
        board_info: core::ptr::null(),
        timing_info: core::ptr::null(),
        some_mask: &NAND_SMTH as *const NandSmthStruct,
        some_array: NAND_SOME_ARRAY.as_ptr(),
    });

    for ci in NAND_CHIP_INFO.iter() {
        if chip_id[..4] == ci.chip_id.chip_id.to_ne_bytes() {
            info.chip_info = ci as *const NandChipInfo;
        }
    }
    if info.chip_info.is_null() {
        util::buffer_printf("fmi: Unsupported chip.\n");
        return None;
    }

    if board_id.num_symmetric != 0 {
        let ratio = (found as u32 / board_id.num_symmetric as u32) as u8;
        if board_id.num_symmetric >= 1 {
            board_id.chip_id.chip_id = u32::from_ne_bytes(chip_id[..4].try_into().unwrap());
            board_id.unk3 = ratio;
        }
        if board_id.num_symmetric >= 2 {
            board_id.chip_id2.chip_id = u32::from_ne_bytes(chip_id[..4].try_into().unwrap());
            board_id.unk4 = ratio;
        }
    }

    util::buffer_printf(&format!(
        "fmi: NAND board ID: ({}, {}, 0x{:x}, 0x{:x}, {}, 0x{:x}, 0x{:x}, {}).\n",
        board_id.num_busses,
        board_id.num_symmetric,
        board_id.chip_id.chip_id,
        board_id.chip_id.unk1,
        board_id.unk3,
        board_id.chip_id2.chip_id,
        board_id.chip_id2.unk1,
        board_id.unk4
    ));

    for bi in NAND_BOARD_INFO.iter() {
        if compare_board_ids(&board_id, &bi.board_id) {
            info.board_info = bi as *const NandBoardInfo;
        }
    }
    if info.board_info.is_null() {
        util::buffer_printf("fmi: No support for board.\n");
        return None;
    }

    for ti in NAND_TIMING_INFO.iter() {
        if compare_board_ids(&board_id, &ti.board_id) {
            info.timing_info = ti as *const NandTimingInfo;
        }
    }
    if info.timing_info.is_null() {
        util::buffer_printf("fmi: Failed to find timing info for board.\n");
        return None;
    }

    Some(info)
}

unsafe fn h2fmi_init_dma_event(_dma: *mut H2fmiDmaState, _b: u32, _signalled: u32) {
    (*_dma).signalled = _signalled;
    (*_dma).b = _b;
    (*_dma).head = null_mut();
    (*_dma).tail = null_mut();
}

unsafe fn h2fmi_handle_dma(_dma: *mut H2fmiDmaState) {
    enter_critical_section();
    (*_dma).signalled = 1;
    let mut list = (*_dma).head;
    while !list.is_null() {
        let next = (*list).next;
        let task = (*list).task;
        if !task.is_null() {
            tasks::task_wake(&mut *task);
        }
        drop(Box::from_raw(list));
        list = next;
    }
    (*_dma).head = null_mut();
    (*_dma).tail = null_mut();
    leave_critical_section();
}

fn h2fmi_dma_handler(_channel: i32) {
    if _channel < 0 || _channel >= 28 {
        return;
    }
    unsafe {
        let base = core::ptr::addr_of_mut!(H2FMI_DMA_STATE) as *mut H2fmiDmaState;
        h2fmi_handle_dma(base.add(_channel as usize));
    }
}

unsafe fn h2fmi_dma_execute_async(
    _dir: u32,
    _channel: u32,
    _segments_info: *mut DMASegmentInfo,
    _reg: u32,
    _size: u32,
    _word_size: u32,
    _block_size: u32,
    _aes: *mut DmaAes,
) {
    if _channel >= 28 {
        return;
    }
    let base = core::ptr::addr_of_mut!(H2FMI_DMA_STATE) as *mut H2fmiDmaState;
    if H2FMI_DMA_STATE_INITIALIZED == 0 {
        H2FMI_DMA_STATE_INITIALIZED = 1;
        for i in 0..28 {
            h2fmi_init_dma_event(base.add(i), 1, 0);
        }
    }

    if (*base.add(_channel as usize)).signalled != 0 {
        util::buffer_printf(&format!(
            "fmi: Tried to start DMA transaction on busy channel {}.\r\n",
            _channel
        ));
        return;
    }

    dma_set_aes(_channel as i32, _aes);
    let dma_err = dma_init_channel(
        _dir as u8,
        _channel,
        _segments_info,
        _reg,
        _size,
        _word_size,
        _block_size,
        Some(h2fmi_dma_handler),
    ) as u32;

    if dma_err != 0 {
        util::buffer_printf(&format!(
            "fmi: Failed to setup DMA transfer, failed with code 0x{:08x}.\r\n",
            dma_err
        ));
    }
}

unsafe fn h2fmi_dma_wait(_channel: u32, _timeout: u32) -> i32 {
    if _channel >= 28 {
        return 1;
    }
    let base = core::ptr::addr_of_mut!(H2FMI_DMA_STATE) as *mut H2fmiDmaState;
    let dma = base.add(_channel as usize);

    if (*dma).signalled != 0 {
        return 0;
    }
    if cfg!(not(target_arch = "arm")) {
        return 1;
    }

    let mut ret = 0i32;
    enter_critical_section();
    let task = Box::into_raw(Box::new(H2fmiDmaTask {
        task: tasks::current_running(),
        next: null_mut(),
    }));
    if (*dma).head.is_null() {
        (*dma).head = task;
    } else {
        (*(*dma).tail).next = task;
    }
    (*dma).tail = task;

    if _timeout != 0 {
        ret = if tasks::task_wait_timeout(_timeout as i32) == 1 {
            0
        } else {
            1
        };
    } else {
        tasks::task_wait();
    }
    leave_critical_section();
    ret
}

unsafe fn h2fmi_dma_cancel(_channel: u32) {
    if _channel >= 28 {
        return;
    }
    dma_cancel(_channel as i32);
    let base = core::ptr::addr_of_mut!(H2FMI_DMA_STATE) as *mut H2fmiDmaState;
    h2fmi_init_dma_event(base.add(_channel as usize), 1, 0);
}

unsafe fn h2fmi_store_810(_fmi: *mut H2fmiStruct) {
    fmi_write(_fmi, 0x810, 0x68);
}

unsafe fn h2fmi_set_address_inner(_fmi: *mut H2fmiStruct, _addr: u32) {
    fmi_write(_fmi, 0x41C, (_addr >> 16) & 0xFF);
    fmi_write(
        _fmi,
        0x418,
        ((_addr & 0xFF) << 16) | ((_addr >> 8) << 24),
    );
    fmi_write(_fmi, 0x420, 4);
}

unsafe fn h2fmi_set_address(_fmi: *mut H2fmiStruct, _addr: u32) {
    h2fmi_set_address_inner(_fmi, _addr);
    fmi_write(_fmi, 0x414, 0x3000);
    fmi_write(_fmi, 0x410, 0xB);
    let mut guard = 0u32;
    while (fmi_read(_fmi, 0x444) & 0xB) != 0xB {
        guard = guard.wrapping_add(1);
        if cfg!(not(target_arch = "arm")) && guard > 16 {
            break;
        }
    }
    fmi_write(_fmi, 0x444, 0xB);
}

unsafe fn h2fmi_enable_and_set_address(
    _fmi: *mut H2fmiStruct,
    _bank: u32,
    _chips: *mut u16,
    _addrs: *mut u32,
) {
    if _chips.is_null() || _addrs.is_null() {
        return;
    }
    let chip = *_chips.add(_bank as usize);
    h2fmi_enable_chip(_fmi, chip as u8);
    h2fmi_set_address(_fmi, *_addrs.add(_bank as usize));

    (*_fmi).field_80 = chip as u32;
    (*_fmi).pages_done = (*_fmi).pages_done.wrapping_add(1);
}

unsafe fn h2fmi_store_80c_810(_fmi: *mut H2fmiStruct) {
    fmi_write(_fmi, 0x80C, 1);
    h2fmi_store_810(_fmi);
}

unsafe fn h2fmi_hw_reg_int_init(_fmi: *mut H2fmiStruct) {
    fmi_write(_fmi, 0x440, 0);
    fmi_write(_fmi, 0x10, 0);
    fmi_write(_fmi, 0x444, 0x31FFFF);
    fmi_write(_fmi, 0xC, 0xF);
}

unsafe fn h2fmi_read_complete_handler(_fmi: *mut H2fmiStruct) -> u32 {
    h2fmi_hw_reg_int_init(_fmi);
    h2fmi_disable_bus(_fmi);
    0
}

unsafe fn h2fmi_set_ecc_bits(_fmi: *mut H2fmiStruct, _a: u32) {
    fmi_write(_fmi, 0x0, (*_fmi).page_size);
    fmi_write(_fmi, 0x808, (_a & 0x1F) << 8);
}

unsafe fn h2fmi_function_1(
    _fmi: *mut H2fmiStruct,
    _val: u32,
    _var: *mut u8,
    _a: *mut u8,
    _b: u32,
) -> u32 {
    if _val & 0x40 != 0 {
        if !_a.is_null() {
            for i in 0.._b as usize {
                *_a.add(i) = 0xFE;
            }
        }
        return 2;
    }

    let ret = if _val & 8 != 0 { ENAND_ECC } else { 1 };
    if _var.is_null() {
        return ret;
    }

    let mut ptr = _a;
    let mut counter = 0u32;
    while counter != _b {
        let reg = fmi_read(_fmi, 0x80C);
        let c = ((reg >> 16) & 0x1F) as u8;
        if c > *_var {
            *_var = c;
        }
        if !_a.is_null() {
            if reg & 1 != 0 {
                *ptr = 0xFF;
            } else {
                *ptr = c;
            }
            ptr = ptr.add(1);
        }
        counter += 1;
    }
    ret
}

unsafe fn h2fmi_some_mysterious_function(_fmi: *mut H2fmiStruct, _val: u32) {
    let mut var_10 = 0u8;
    let ret = h2fmi_function_1(
        _fmi,
        _val,
        &mut var_10,
        (*_fmi).ecc_ptr,
        (*_fmi).bbt_format,
    );

    let mut check_field_170 = true;
    if ret == ENAND_ECC {
        (*_fmi).num_pages_ecc_failed += 1;
    } else if ret == 0x80000025 {
        (*_fmi).num_pages_failed += 1;
    } else if ret == 2 {
        (*_fmi).num_pages_empty += 1;
    } else {
        check_field_170 = false;
    }

    if check_field_170 && (*_fmi).field_170 == 0xFFFFFFFF {
        if !(*_fmi).chips.is_null() && (*_fmi).current_page_index > 0 {
            (*_fmi).field_170 =
                *(*_fmi).chips.add(((*_fmi).current_page_index - 1) as usize) as u32;
        }
    }

    if !(*_fmi).page_ecc_output.is_null() && (*_fmi).current_page_index > 0 {
        *(*_fmi)
            .page_ecc_output
            .add(((*_fmi).current_page_index - 1) as usize) = var_10;
    }

    if !(*_fmi).ecc_ptr.is_null() {
        (*_fmi).ecc_ptr = ((*_fmi).ecc_ptr as usize)
            .wrapping_add((*_fmi).bbt_format as usize) as *mut u8;
    }
}

unsafe fn h2fmi_function_2(_fmi: *mut H2fmiStruct) -> u32 {
    if fmi_read(_fmi, 0xC) & 0x100 != 0 {
        2
    } else {
        let val: u8 = if timer_get_system_microtime().wrapping_sub((*_fmi).last_action_time)
            > (*_fmi).time_interval
        {
            1
        } else {
            0
        };
        (val ^ 1) as u32
    }
}

unsafe fn h2fmi_inner_function(_fmi: *mut H2fmiStruct, _a: u8, _b: u8) {
    fmi_write(_fmi, 0x408, fmi_read(_fmi, 0x408) & !0x100000);
    fmi_write(_fmi, 0x44C, (_a as u32) | ((_b as u32) << 8));

    let val;
    if (*_fmi).state.state == H2FMI_STATE_WRITE {
        if (*_fmi).field_100 == 4 {
            if (*_fmi).current_page_index & 1 != 0 {
                val = 0xF2;
            } else {
                val = 0xF1;
            }
        } else if (*_fmi).field_100 == 5 {
            if (*_fmi).current_page_index & 2 != 0 {
                val = 0xF2;
            } else {
                val = 0xF1;
            }
        } else if (*_fmi).field_100 == 2 {
            val = 0x71;
        } else {
            val = 0x70;
        }
    } else {
        val = 0x70;
    }

    fmi_write(_fmi, 0x414, val);
    fmi_write(_fmi, 0x410, 1);
    let mut guard = 0u32;
    while (fmi_read(_fmi, 0x444) & 1) == 0 {
        guard = guard.wrapping_add(1);
        if cfg!(not(target_arch = "arm")) && guard > 16 {
            break;
        }
    }
    fmi_write(_fmi, 0x444, 1);

    h2fmi_hw_reg_int_init(_fmi);
    fmi_write(_fmi, 0x424, 0);
    fmi_write(_fmi, 0x410, 0x50);
}

unsafe fn h2fmi_another_function(_fmi: *mut H2fmiStruct) {
    h2fmi_inner_function(_fmi, 0x40, 0x40);
    fmi_write(_fmi, 0x440, 0x20);
    fmi_write(_fmi, 0x10, 0x100);
}

unsafe fn h2fmi_rw_large_page(_fmi: *mut H2fmiStruct) {
    let dir = if (*_fmi).state.state == H2FMI_STATE_READ {
        2
    } else {
        1
    };

    h2fmi_dma_execute_async(
        dir,
        (*_fmi).dma0,
        (*_fmi).data_segments,
        0x14,
        (*_fmi).bytes_per_page.wrapping_mul((*_fmi).num_pages),
        4,
        8,
        (*_fmi).aes_info,
    );

    h2fmi_dma_execute_async(
        dir,
        (*_fmi).dma1,
        (*_fmi).meta_segments,
        0x18,
        (*_fmi).num_pages.wrapping_mul((*_fmi).ecc_bytes),
        1,
        1,
        null_mut(),
    );
}

unsafe fn h2fmi_read_state_2_handler(_fmi: *mut H2fmiStruct) -> u32 {
    let val = h2fmi_function_2(_fmi);
    if val == 0 {
        fmi_write(_fmi, 0x410, 0);
        h2fmi_disable_bus(_fmi);
        (*_fmi).current_status = 0x8000001D;
        (*_fmi).failure_details.overall_status = 0x8000001D;
        (*_fmi).state.read_state = H2FMI_READ_DONE;
        return h2fmi_read_complete_handler(_fmi);
    } else if val != 1 {
        let reg = fmi_read(_fmi, 0x810);
        fmi_write(_fmi, 0x810, reg);
        h2fmi_hw_reg_int_init(_fmi);

        fmi_write(_fmi, 0x414, 0);
        fmi_write(_fmi, 0x410, 1);
        let mut guard = 0u32;
        while (fmi_read(_fmi, 0x444) & 1) == 0 {
            guard = guard.wrapping_add(1);
            if cfg!(not(target_arch = "arm")) && guard > 16 {
                break;
            }
        }
        fmi_write(_fmi, 0x444, 1);

        (*_fmi).state.read_state = H2FMI_READ_3;
        fmi_write(_fmi, 0x10, 2);
        fmi_write(_fmi, 0x4, 3);

        if (*_fmi).current_page_index == 0 {
            h2fmi_rw_large_page(_fmi);
            (*_fmi).last_action_time = timer_get_system_microtime();
        } else {
            (*_fmi).last_action_time = timer_get_system_microtime();
            h2fmi_some_mysterious_function(_fmi, reg);
        }
    }
    0
}

unsafe fn h2fmi_read_state_4_handler(_fmi: *mut H2fmiStruct) -> u32 {
    if fmi_read(_fmi, 0x8) & 4 != 0 {
        if timer_get_system_microtime().wrapping_sub((*_fmi).last_action_time)
            > (*_fmi).stage_time_interval
        {
            (*_fmi).current_status = 0;
            (*_fmi).failure_details.overall_status = 0x8000001F;
        } else {
            return 0;
        }
    } else if (*_fmi).current_page_index >= (*_fmi).num_pages {
        let val = fmi_read(_fmi, 0x810);
        fmi_write(_fmi, 0x810, val);
        h2fmi_some_mysterious_function(_fmi, val);
    } else {
        h2fmi_another_function(_fmi);
        (*_fmi).last_action_time = timer_get_system_microtime();
        (*_fmi).state.read_state = H2FMI_READ_2;
        return h2fmi_read_state_2_handler(_fmi);
    }

    (*_fmi).state.read_state = H2FMI_READ_DONE;
    h2fmi_read_complete_handler(_fmi)
}

unsafe fn h2fmi_read_state_1_handler(_fmi: *mut H2fmiStruct) -> u32 {
    let mut r5: u32;

    if (*_fmi).needs_address_set == 0 {
        r5 = if (*_fmi).current_page_index >= (*_fmi).num_pages {
            0
        } else {
            1
        };
    } else {
        (*_fmi).needs_address_set = 0;
        r5 = 0;
        let idx = (*_fmi).current_page_index;
        h2fmi_enable_and_set_address(_fmi, idx, (*_fmi).chips, (*_fmi).pages);
    }

    if (*_fmi).current_page_index + 1 < (*_fmi).num_pages {
        if !(*_fmi).chips.is_null() {
            if *(*_fmi)
                .chips
                .add(((*_fmi).current_page_index + 1) as usize)
                == (*_fmi).current_chip
            {
                (*_fmi).needs_address_set = 1;
            } else {
                (*_fmi).needs_address_set = 0;
                let idx = (*_fmi).current_page_index;
                h2fmi_enable_and_set_address(_fmi, idx, (*_fmi).chips, (*_fmi).pages);
                r5 = 1;
            }

            (*_fmi).current_chip =
                *(*_fmi).chips.add(((*_fmi).current_page_index + 1) as usize);
        }
    }

    if r5 != 0 && !(*_fmi).chips.is_null() {
        let chip = *(*_fmi).chips.add((*_fmi).current_page_index as usize);
        h2fmi_enable_chip(_fmi, chip as u8);
        (*_fmi).field_80 = chip as u32;
    }

    fmi_write(_fmi, 0x10, 0x2000);
    (*_fmi).state.read_state = H2FMI_READ_4;
    (*_fmi).last_action_time = timer_get_system_microtime();

    h2fmi_read_state_4_handler(_fmi)
}

unsafe fn h2fmi_read_state_3_handler(_fmi: *mut H2fmiStruct) -> u32 {
    (*_fmi).field_48 = fmi_read(_fmi, 0xC);

    if (*_fmi).field_48 & 2 == 0 {
        if timer_get_system_microtime().wrapping_sub((*_fmi).last_action_time)
            > (*_fmi).time_interval
        {
            (*_fmi).current_status = 0;
            (*_fmi).failure_details.overall_status = 0x8000001C;
            (*_fmi).state.read_state = H2FMI_READ_DONE;
            return h2fmi_read_complete_handler(_fmi);
        }
    } else {
        fmi_write(_fmi, 0x10, 0);
        (*_fmi).current_page_index = (*_fmi).current_page_index.wrapping_add(1);
        (*_fmi).state.read_state = H2FMI_READ_1;
        return h2fmi_read_state_1_handler(_fmi);
    }
    0
}

unsafe fn h2fmi_some_read_timing_thing(_fmi: *mut H2fmiStruct) -> u32 {
    (*_fmi).pages_done = 0;
    (*_fmi).field_170 = 0xFFFFFFFF;
    (*_fmi).failure_details.overall_status = 0;

    let freq = clock_get_frequency(FrequencyBase::Timebase);
    (*_fmi).time_interval = (freq / 1_000_000).wrapping_mul(2_000_000) as u64;
    (*_fmi).stage_time_interval = (*_fmi).time_interval / 4;

    if (*_fmi).state.state == H2FMI_STATE_READ {
        h2fmi_set_ecc_bits(_fmi, 0xF);
    } else {
        h2fmi_set_ecc_bits(_fmi, (*_fmi).ecc_bits as u32 + 1);
        h2fmi_store_810(_fmi);
    }
    0
}

unsafe fn h2fmi_read_idle_handler(_fmi: *mut H2fmiStruct) -> u32 {
    (*_fmi).current_page_index = 0;
    (*_fmi).current_status = 1;
    (*_fmi).needs_address_set = 1;

    (*_fmi).current_chip = if !(*_fmi).chips.is_null() {
        *(*_fmi).chips
    } else {
        0
    };

    h2fmi_some_read_timing_thing(_fmi);
    (*_fmi).state.read_state = H2FMI_READ_1;
    h2fmi_read_state_1_handler(_fmi)
}

unsafe fn h2fmi_read_state_machine(_fmi: *mut H2fmiStruct) -> u32 {
    if (*_fmi).state.state != H2FMI_STATE_READ {
        util::buffer_printf("fmi: read_state_machine called when not reading!\r\n");
        return u32::MAX;
    }

    let state = (*_fmi).state.read_state;
    if state >= 6 {
        util::buffer_printf("fmi: invalid read state!\r\n");
        (*_fmi).state.read_state = H2FMI_READ_DONE;
        return u32::MAX;
    }

    match state {
        0 => h2fmi_read_idle_handler(_fmi),
        1 => h2fmi_read_state_1_handler(_fmi),
        2 => h2fmi_read_state_2_handler(_fmi),
        3 => h2fmi_read_state_3_handler(_fmi),
        4 => h2fmi_read_state_4_handler(_fmi),
        _ => h2fmi_read_complete_handler(_fmi),
    }
}

pub fn h2fmi_read_multi(
    fmi: *mut H2fmiStruct,
    num_pages: u16,
    chips: *mut u16,
    pages: *mut u32,
    data_segments: *mut DMASegmentInfo,
    meta_segments: *mut DMASegmentInfo,
    six: *mut u8,
    seven: *mut u8,
) -> i32 {
    if fmi.is_null() {
        return -1;
    }
    unsafe {
        enter_critical_section();
        (*fmi).chips = chips;
        (*fmi).pages = pages;
        (*fmi).data_segments = data_segments;
        (*fmi).num_pages = num_pages as u32;
        (*fmi).meta_segments = meta_segments;
        (*fmi).page_ecc_output = six;
        (*fmi).ecc_ptr = seven;

        (*fmi).num_pages_empty = 0;
        (*fmi).num_pages_ecc_failed = 0;
        (*fmi).num_pages_failed = 0;

        h2fmi_device_reset(fmi);

        (*fmi).state.state = H2FMI_STATE_READ;
        (*fmi).state.read_state = H2FMI_READ_IDLE;
        leave_critical_section();

        h2fmi_store_80c_810(fmi);

        let mut guard = 0u32;
        while (*fmi).state.read_state != H2FMI_READ_DONE {
            enter_critical_section();
            h2fmi_read_state_machine(fmi);
            leave_critical_section();

            tasks::task_yield();
            guard = guard.wrapping_add(1);
            if cfg!(not(target_arch = "arm")) && guard > 256 {
                (*fmi).current_status = 0;
                (*fmi).failure_details.overall_status = 0x8000001D;
                (*fmi).state.read_state = H2FMI_READ_DONE;
            }
        }

        if (*fmi).current_status != 0 {
            if h2fmi_dma_wait((*fmi).dma0, 2_000_000) != 0
                || h2fmi_dma_wait((*fmi).dma1, 2_000_000) != 0
            {
                util::buffer_printf("h2fmi: dma wait failed.\r\n");
                return error(1) as i32;
            }
            (*fmi).failure_details.overall_status = 0;
        }

        h2fmi_dma_cancel((*fmi).dma0);
        h2fmi_dma_cancel((*fmi).dma1);

        (*fmi).state.state = H2FMI_STATE_IDLE;

        if (*fmi).failure_details.overall_status != 0 {
            return (*fmi).failure_details.overall_status as i32;
        } else {
            let a = (*fmi).num_pages_failed;
            let b = (*fmi).num_pages_empty;
            if b != 0 {
                (*fmi).failure_details.overall_status = if b >= num_pages as u32 {
                    2
                } else {
                    ENAND_EMPTY
                };
            } else if a != 0 {
                (*fmi).failure_details.overall_status = if a >= num_pages as u32 {
                    0x80000025
                } else {
                    ENAND_ECC
                };
            } else if (*fmi).num_pages_ecc_failed != 0 {
                (*fmi).failure_details.overall_status = ENAND_ECC;
            }
        }

        h2fmi_hw_reg_int_init(fmi);
        (*fmi).failure_details.overall_status as i32
    }
}

pub fn h2fmi_read_single(
    fmi: *mut H2fmiStruct,
    chip: u16,
    page: u32,
    data: *mut u8,
    wmr: *mut u8,
    six: *mut u8,
    seven: *mut u8,
) -> u32 {
    if fmi.is_null() {
        return u32::MAX;
    }
    unsafe {
        let mut data_segment = DMASegmentInfo {
            ptr: data as u32,
            size: (*fmi).bytes_per_page,
        };
        let mut meta_segment = DMASegmentInfo {
            ptr: wmr as u32,
            size: (*fmi).ecc_bytes,
        };
        let mut chip_local = chip;
        let mut page_local = page;
        h2fmi_read_multi(
            fmi,
            1,
            &mut chip_local,
            &mut page_local,
            &mut data_segment,
            &mut meta_segment,
            six,
            seven,
        ) as u32
    }
}

fn h2fmi_aes_handler_1(_param: u32, _segment: u32, _iv: *mut u32) { unsafe {
    let _ = _segment;
    let denom = ((*core::ptr::addr_of!(H2FMI_GEOMETRY)).bbt_format as u32).wrapping_shl(9);
    let mut val = if denom == 0 {
        (*core::ptr::addr_of!(H2FMI_FTL_SMTH))[0]
    } else {
        (_param.wrapping_sub(H2FMI_FTL_DATABUF) / denom).wrapping_add(H2FMI_FTL_SMTH[0])
    };
    for i in 0..4usize {
        if val & 1 != 0 {
            val = (val >> 1) ^ 0x80000061;
        } else {
            val >>= 1;
        }
        *_iv.add(i) = val;
    }
} }

fn h2fmi_aes_handler_2(_param: u32, _segment: u32, _iv: *mut u32) { unsafe {
    let fmi = _param as *mut H2fmiStruct;
    if fmi.is_null() {
        return;
    }
    if !(*fmi).aes_iv_pointer.is_null() {
        core::ptr::copy_nonoverlapping(
            (*fmi).aes_iv_pointer.add(16 * _segment as usize),
            _iv as *mut u8,
            16,
        );
    } else {
        let mut val = if !(*fmi).pages.is_null() {
            *(*fmi).pages.add(_segment as usize)
        } else {
            0
        };
        for i in 0..4usize {
            if val & 1 != 0 {
                val = (val >> 1) ^ 0x80000061;
            } else {
                val >>= 1;
            }
            *_iv.add(i) = val;
        }
    }
} }

fn h2fmi_aes_handler_emf(_param: u32, _segment: u32, _iv: *mut u32) { unsafe {
    let _ = _param;
    let _ = _segment;
    let mut val = if H2FMI_EMF_SHA != 0 {
        H2FMI_EMF_IV_OFFSET
    } else {
        H2FMI_EMF_IV_INPUT
    };
    for i in 0..4usize {
        if val & 1 != 0 {
            val = (val >> 1) ^ 0x80000061;
        } else {
            val >>= 1;
        }
        *_iv.add(i) = val;
    }

    if H2FMI_EMF_SHA != 0 {
        let mut context = Sha1Ctx::new();
        let mut sha1_hash = [0u8; 20];
        sha1_init(&mut context);
        let key_ptr = if H2FMI_KEY.is_null() {
            core::ptr::addr_of_mut!(EMF) as *mut u8
        } else {
            H2FMI_KEY as *mut u8
        };
        let key_slice = core::slice::from_raw_parts(key_ptr as *const u8, 32);
        sha1_update(&mut context, key_slice);
        sha1_final(&mut sha1_hash, &mut context);
        aes_encrypt(
            _iv as *mut u8,
            16,
            AESCustom,
            sha1_hash.as_ptr(),
            AES128,
            core::ptr::null(),
        );
        H2FMI_EMF_IV_OFFSET = H2FMI_EMF_IV_OFFSET.wrapping_add(0x1000);
    }
} }

unsafe fn h2fmi_setup_aes(
    _fmi: *mut H2fmiStruct,
    _enabled: u32,
    _encrypt: u32,
    _offset: u32,
) {
    if _fmi.is_null() {
        return;
    }
    if _enabled != 0 {
        let fmi = &mut *_fmi;
        let in_ftl = H2FMI_FTL_DATABUF <= _offset
            && _offset
                < fmi.bytes_per_page
                    .wrapping_mul(H2FMI_FTL_COUNT)
                    .wrapping_add(H2FMI_FTL_DATABUF);
        if in_ftl {
            fmi.aes_struct.data_size = fmi.bytes_per_page;
            fmi.aes_struct.iv_parameter = _offset;
            fmi.aes_struct.iv_generator = Some(h2fmi_aes_handler_1);
            fmi.aes_struct.key = core::ptr::addr_of_mut!(H2FMI_AES_KEY_1) as *mut u32;
            fmi.aes_struct.inverse = if _encrypt != 0 { 0 } else { 1 };
            fmi.aes_struct.type_ = 0;
            if H2FMI_EMF != 0 {
                fmi.aes_struct.data_size = 0x1000;
                fmi.aes_struct.key = if H2FMI_KEY.is_null() {
                    core::ptr::addr_of_mut!(EMF) as *mut u32
                } else {
                    H2FMI_KEY
                };
                fmi.aes_struct.iv_generator = Some(h2fmi_aes_handler_emf);
                match H2FMI_KEYLENGTH {
                    AES128 => fmi.aes_struct.type_ = 0 << 28,
                    AES192 => fmi.aes_struct.type_ = 1 << 28,
                    AES256 => fmi.aes_struct.type_ = 2 << 28,
                }
            }
        } else {
            fmi.aes_struct.data_size = fmi.bytes_per_page;
            fmi.aes_struct.iv_parameter = _fmi as u32;
            fmi.aes_struct.iv_generator = Some(h2fmi_aes_handler_2);
            fmi.aes_struct.key = core::ptr::addr_of_mut!(H2FMI_AES_KEY_2) as *mut u32;
            fmi.aes_struct.inverse = if _encrypt != 0 { 0 } else { 1 };
            fmi.aes_struct.type_ = 0;
        }

        fmi.aes_iv_pointer = null_mut();
        fmi.aes_info = &mut fmi.aes_struct as *mut DmaAes;
    } else {
        (*_fmi).aes_info = null_mut();
    }
}

pub fn h2fmi_read_single_page(
    _ce: u32,
    _page: u32,
    _ptr: *mut u8,
    _meta_ptr: *mut u8,
    _6: *mut u8,
    _7: *mut u8,
    _8: u32,
) -> u32 {
    unsafe {
        if _ce as usize >= H2FMI_MAP_SIZE {
            return EIO;
        }
        let entry = H2FMI_MAP[_ce as usize];
        let bus = entry.bus;
        let chip = entry.chip;
        if bus >= H2FMI_BUS_COUNT as u32 {
            return EIO;
        }
        let fmi = if bus == 0 {
            core::ptr::addr_of_mut!(FMI0)
        } else {
            core::ptr::addr_of_mut!(FMI1)
        };

        if H2FMI_WMR_DATA.is_null() {
            let mut v = vec![0u8; 0x400];
            let p = v.as_mut_ptr();
            core::mem::forget(v);
            H2FMI_WMR_DATA = p;
        }
        let wmr = H2FMI_WMR_DATA;

        if !_meta_ptr.is_null() {
            *_meta_ptr = 0;
        }

        data_cache_operation(
            3,
            _ptr as u32,
            util::round_up((*fmi).bytes_per_page as u64, 64) as u32,
        );
        data_cache_operation(
            3,
            wmr as u32,
            util::round_up((*fmi).meta_per_logical_page as u64, 64) as u32,
        );

        let mut flag = 1u32.wrapping_sub(_8);
        if flag > 1 {
            flag = 0;
        }
        if H2FMI_AES_ENABLED == 0 {
            flag = 0;
        }

        h2fmi_setup_aes(fmi, flag, 0, _ptr as u32);

        let read_ret = h2fmi_read_single(fmi, chip, _page, _ptr, wmr, _6, _7);

        if !_meta_ptr.is_null() {
            let len = (*fmi).meta_per_logical_page as usize;
            if len > 0 {
                core::ptr::copy_nonoverlapping(wmr, _meta_ptr, len);
            }
            if H2FMI_DATA_WHITENING_ENABLED != 0 {
                for i in 0..3usize {
                    let idx = ((i as u32).wrapping_add(_page)) % H2FMI_HASH_TABLE.len() as u32;
                    let p = _meta_ptr.add(i * 4) as *mut u32;
                    p.write_unaligned(p.read_unaligned() ^ H2FMI_HASH_TABLE[idx as usize]);
                }
            }
        }

        let mut ret = EIO;
        if read_ret == ENAND_EMPTY {
            ret = ENOENT;
        } else if read_ret == ENAND_ECC {
            util::buffer_printf(&format!(
                "fmi: UECC ce {} page 0x{:08x}.\r\n",
                _ce, _page
            ));
            ret = ENOENT;
        } else if read_ret == 0 {
            if !_meta_ptr.is_null() {
                let meta = (*fmi).meta_per_logical_page;
                let ecc = (*fmi).ecc_bytes;
                if meta >= ecc {
                    for i in 0..(meta - ecc) as usize {
                        *_meta_ptr.add(ecc as usize + i) = 0xFF;
                    }
                }
            }
            ret = 0;
        } else if read_ret == 2 {
            ret = ENOENT;
        } else {
            util::buffer_printf(&format!(
                "fmi: read_single_page hardware error 0x{:08x}.\r\n",
                read_ret
            ));
        }

        data_cache_operation(
            3,
            _ptr as u32,
            util::round_up((*fmi).bytes_per_page as u64, 64) as u32,
        );
        data_cache_operation(
            3,
            wmr as u32,
            util::round_up((*fmi).meta_per_logical_page as u64, 64) as u32,
        );

        ret
    }
}

unsafe fn h2fmi_calculate_ecc_bits(_fmi: *mut H2fmiStruct) -> u8 {
    let denom = (*_fmi).bytes_per_page >> 9;
    let val = if denom == 0 {
        0
    } else {
        (*_fmi).bytes_per_spare.wrapping_sub((*_fmi).ecc_bytes) / denom
    };
    let some_array = [0x1A, 0x10, 0x0D, 0x08];

    let mut i = 0usize;
    while i < some_array.len() {
        if val >= some_array[i] {
            return some_array[i + 1] as u8;
        }
        i += 2;
    }

    util::buffer_printf(&format!(
        "h2fmi: calculating ecc bits failed (0x{:08x}, 0x{:08x}, 0x{:08x}) -> 0x{:08x}.\r\n",
        (*_fmi).bytes_per_spare, (*_fmi).ecc_bytes, (*_fmi).bytes_per_page, val
    ));
    0
}

unsafe fn h2fmi_config_sectors_to_page_size(_fmi: *mut H2fmiStruct) -> u32 {
    let r5 = if (*_fmi).ecc_bits == 0x10 { 0x4000 } else { 0 };
    let r4 = (*_fmi).ecc_bytes & 0x3F;
    let ps: i32 = match (*_fmi).bbt_format {
        1 => 3,
        4 => 0,
        8 => 1,
        16 => 2,
        _ => {
            util::buffer_printf(&format!(
                "h2fmi: Unsupported page size {}.\r\n",
                (*_fmi).bbt_format
            ));
            -1
        }
    };

    (r4 << 2) | (r4 << 8) | 0x60000 | r5 | (ps as u32)
}

fn some_math_fn(_a: u8, _b: u8) -> i64 {
    if _a == 0 {
        return 0;
    }
    let b = (if (_b % _a) & 0xFF != 0 { 1 } else { 0 } as u32)
        + (_b / _a) as u32;
    if b == 0 {
        return 0;
    }
    b as i64 - 1
}

unsafe fn h2fmi_setup_timing(_timing: *mut H2fmiTimingSetup, _buffer: *mut u8) -> u32 {
    let smth: i64 = if (*_timing).freq == 0 {
        0
    } else {
        (1_000_000_000i64 / (((*_timing).freq as i64) / 1000)) / 1000
    };
    let r1_init = ((*_timing).q.wrapping_add((*_timing).g)) as u8;
    let _ = r1_init;

    let var_28 = some_math_fn(
        smth as u8,
        ((*_timing).q.wrapping_add((*_timing).g)) as u8,
    ) as u32;

    let prod = (var_28 as i64) * smth;
    let var_2c = if ((*_timing).p as i64) <= prod {
        0
    } else {
        ((*_timing).p as i64 - prod) as u32
    };

    *_buffer = some_math_fn(
        smth as u8,
        ((*_timing).k.wrapping_add((*_timing).g)) as u8,
    ) as u8;

    let some_time = (((*_buffer as i64) + 1) * smth) as u32;

    let r3 = (*_timing).m.wrapping_add((*_timing).h).wrapping_add((*_timing).g);
    let r1: u8 = if (*_timing).j > r3 {
        (*_timing).j as u8
    } else {
        r3 as u8
    };

    let lr = if some_time < r1 as u32 {
        (r1 as u32).wrapping_sub(some_time)
    } else {
        0
    };
    let r4 = if some_time < r3 {
        (r1 as u32).wrapping_sub(some_time)
    } else {
        0
    };

    let max_lf = (*_timing).l.wrapping_add((*_timing).f).max(lr);
    *_buffer.add(1) = some_math_fn(smth as u8, max_lf as u8) as u8;

    let buf2 = if smth == 0 {
        0i64
    } else {
        let val = smth + r4 as i64 - 1;
        ((val / smth) * smth) / smth
    };
    *_buffer.add(2) = buf2 as u8;
    *_buffer.add(3) = var_28 as u8;
    let max_fr = (*_timing).f.wrapping_add((*_timing).r).max(var_2c);
    *_buffer.add(4) = some_math_fn(smth as u8, max_fr as u8) as u8;

    0
}

unsafe fn h2fmi_init_virtual_physical_map() {
    if H2FMI_WMR_DATA.is_null() {
        let mut v = vec![0u8; 0x400];
        let p = v.as_mut_ptr();
        core::mem::forget(v);
        H2FMI_WMR_DATA = p;
    }

    let map = core::ptr::addr_of_mut!(H2FMI_MAP) as *mut H2fmiMapEntry;
    for i in 0..H2FMI_MAP_SIZE {
        *map.add(i) = MAP_ENTRY_EMPTY;
    }

    let mut count = [0u32; H2FMI_BUS_COUNT];
    for i in 0..H2FMI_BUS_COUNT {
        count[i] = H2FMI_CE_PER_BUS * i as u32;
    }

    let busses = [
        core::ptr::addr_of_mut!(FMI0),
        core::ptr::addr_of_mut!(FMI1),
    ];
    let mut total: u16 = 0;
    for bus in 0..H2FMI_BUS_COUNT {
        total = total.wrapping_add((*busses[bus]).num_chips as u16);
    }

    let mut chip = 0u32;
    let mut guard = 0u32;
    while chip < total as u32 && guard < 1024 {
        guard += 1;
        for bus in 0..H2FMI_BUS_COUNT {
            let fmi = busses[bus];
            if (*fmi).bitmap & (1u32 << count[bus]) != 0 {
                if chip < H2FMI_MAP_SIZE as u32 {
                    let e = &mut *map.add(chip as usize);
                    e.bus = bus as u32;
                    e.chip = count[bus] as u16;
                    (*fmi).field_182[chip as usize] = count[bus] as u8;
                    chip += 1;
                }
            }
            count[bus] = count[bus].wrapping_add(1);
        }
    }
}

fn h2fmi_device_read_single_page(
    _dev: &mut NandDevice,
    _chip: u32,
    _block: u32,
    _page: u32,
    _buffer: &mut [u8],
    _spare_buffer: Option<&mut [u8]>,
    _disable_aes: u32,
) -> u32 { unsafe {
    let page = _block
        .wrapping_mul((*core::ptr::addr_of!(H2FMI_GEOMETRY)).pages_per_block as u32)
        .wrapping_add(_page);
    let spare_ptr = match _spare_buffer {
        Some(s) => s.as_mut_ptr(),
        None => null_mut(),
    };
    h2fmi_read_single_page(
        _chip,
        page,
        _buffer.as_mut_ptr(),
        spare_ptr,
        null_mut(),
        null_mut(),
        _disable_aes,
    )
} }

struct H2fmiDeviceOps;

impl DeviceOps for H2fmiDeviceOps {
    fn get_info(&mut self, _info: DeviceInfo, _result: &mut [u8]) -> u32 {
        if _result.len() > 4 || _result.len() == 3 {
            return EINVAL;
        }
        unsafe {
            let geom = &*core::ptr::addr_of!(H2FMI_GEOMETRY);
            let val = match _info {
                DeviceInfo::ReturnOne => 1u32,
                DeviceInfo::BanksPerCE => geom.banks_per_ce as u32,
                DeviceInfo::PagesPerBlock2 => geom.pages_per_block_2 as u32,
                DeviceInfo::PagesPerBlock => geom.pages_per_block as u32,
                DeviceInfo::BlocksPerCE => geom.blocks_per_ce as u32,
                DeviceInfo::BytesPerPage => (geom.bbt_format as u32) << 9,
                DeviceInfo::BytesPerSpare => geom.bytes_per_spare as u32,
                DeviceInfo::VendorType => geom.vendor_type,
                DeviceInfo::ECCBits => geom.ecc_bits as u32,
                DeviceInfo::ECCBits2 => (*core::ptr::addr_of!(FMI0)).ecc_bits as u32,
                DeviceInfo::TotalBanksVfl => {
                    (geom.banks_per_ce_vfl as u32).wrapping_mul(geom.num_ce as u32)
                }
                DeviceInfo::BlocksPerBankDw => geom.blocks_per_bank_32,
                DeviceInfo::BanksPerCEDw => geom.banks_per_ce_32,
                DeviceInfo::PagesPerBlockDw => geom.pages_per_block_32,
                DeviceInfo::PagesPerBlock2Dw => geom.pages_per_block_2_32,
                DeviceInfo::PageNumberBitWidth => geom.page_number_bit_width,
                DeviceInfo::PageNumberBitWidth2 => geom.page_number_bit_width_2,
                DeviceInfo::NumCEPerBus => {
                    if geom.num_fmi == 0 {
                        0
                    } else {
                        geom.num_ce as u32 / geom.num_fmi
                    }
                }
                DeviceInfo::PPN => geom.is_ppn,
                DeviceInfo::BanksPerCEVfl => geom.banks_per_ce_vfl as u32,
                DeviceInfo::NumECCBytes => geom.num_ecc_bytes,
                DeviceInfo::MetaPerLogicalPage => geom.meta_per_logical_page,
                DeviceInfo::PagesPerCE => geom.pages_per_ce,
                DeviceInfo::NumCE => geom.num_ce as u32,
                DeviceInfo::BankAddressSpace => geom.bank_address_space as u32,
                _ => return ENOENT,
            };
            util::auto_store_slice(_result, val);
        }
        SUCCESS
    }

    fn set_info(&mut self, _info: DeviceInfo, _val: &[u8]) -> u32 {
        if _val.len() != 4 {
            return EINVAL;
        }
        let value = u32::from_ne_bytes(_val[..4].try_into().unwrap());
        unsafe {
            match _info {
                DeviceInfo::VendorType => SUCCESS,
                DeviceInfo::BanksPerCEVfl => {
                    (*core::ptr::addr_of_mut!(H2FMI_GEOMETRY)).banks_per_ce_vfl = value as u16;
                    SUCCESS
                }
                _ => ENOENT,
            }
        }
    }
}

fn h2fmi_device_enable_encryption(_dev: &mut NandDevice, _enabled: i32) -> u32 {
    unsafe { H2FMI_AES_ENABLED = _enabled as u32; }
    SUCCESS
}

fn h2fmi_device_enable_data_whitening(_dev: &mut NandDevice, _enabled: i32) -> u32 {
    unsafe { H2FMI_DATA_WHITENING_ENABLED = _enabled as u32; }
    SUCCESS
}

fn h2fmi_device_set_ftl_region(
    _lpn: u32,
    _a2: u32,
    _count: u32,
    _buf: *mut u8,
) {
    unsafe {
        H2FMI_FTL_COUNT = _count;
        H2FMI_FTL_DATABUF = _buf as u32;
        H2FMI_FTL_SMTH[0] = _lpn;
        H2FMI_FTL_SMTH[1] = _a2;
    }
}

unsafe fn h2fmi_get_encryption_keys() {
    let dev = match mtd::mtd_find_usage(MtdUsage::BootImages) {
        Some(d) => d,
        None => return,
    };

    let mut buffer = vec![0u8; 0x2000];
    let _ = mtd::mtd_prepare_handle(&dev);
    let _ = mtd::mtd_read_handle(&dev, 0xFA000, &mut buffer);
    mtd::mtd_finish_handle(&dev);

    let mut generation = 0u32;
    let mut locker_offset: Option<usize> = None;
    let mut i = 0usize;
    while i < 0x2000 {
        let magic = u16::from_ne_bytes([buffer[i + 0x40], buffer[i + 0x41]]);
        if magic == 0xFFFF {
            i += 0x400;
            continue;
        }
        if magic != 0x4C6B {
            i += 0x400;
            continue;
        }
        let gen = u32::from_ne_bytes(buffer[i + 0x38..i + 0x3C].try_into().unwrap());
        if generation < gen {
            generation = gen;
            locker_offset = Some(i + 0x40);
        }
        i += 0x400;
    }

    let mut locker = match locker_offset {
        Some(o) => o,
        None => return,
    };

    util::buffer_printf("h2fmi: Found Plog\r\n");

    let emf_ptr = core::ptr::addr_of_mut!(EMF) as *mut u8;
    let dkey_ptr = core::ptr::addr_of_mut!(DKey) as *mut u8;
    for i in 0..32 {
        *emf_ptr.add(i) = 0;
        *dkey_ptr.add(i) = 0;
    }

    let mut emf_found = false;
    let mut dkey_found = false;
    let mut guard = 0u32;
    while guard < 4096 {
        guard += 1;
        if locker + 8 > buffer.len() {
            break;
        }
        let length = u16::from_ne_bytes([buffer[locker + 2], buffer[locker + 3]]) as usize;
        if length == 0 || (dkey_found && emf_found) {
            break;
        }
        let identifier: [u8; 4] = buffer[locker + 4..locker + 8].try_into().unwrap();
        let key_off = locker + 8;

        if &identifier[..3] == b"yek" {
            dkey_found = true;
            util::buffer_printf("h2fmi: Found Dkey\r\n");
            if key_off + length <= buffer.len() {
                aes_835_unwrap_key(
                    dkey_ptr,
                    buffer.as_mut_ptr().add(key_off),
                    length as i32,
                    core::ptr::null(),
                );
            }
        }

        if &identifier[..3] == b"!FM" {
            emf_found = true;
            util::buffer_printf("h2fmi: Found EMF\r\n");
            if key_off + 4 <= buffer.len() {
                let emf_len = u32::from_ne_bytes(
                    buffer[key_off..key_off + 4].try_into().unwrap(),
                ) as usize;
                let copy_len = emf_len
                    .min(32)
                    .min(buffer.len().saturating_sub(key_off + 4));
                if copy_len > 0 {
                    core::ptr::copy_nonoverlapping(
                        buffer.as_ptr().add(key_off + 4),
                        emf_ptr,
                        copy_len,
                    );
                }
                aes_89B_decrypt(emf_ptr, 32, core::ptr::null());
            }
        }

        if identifier == *b"MVwL" {
            emf_found = true;
            util::buffer_printf("h2fmi: Found LwVM\r\n");
            if key_off + length <= buffer.len() {
                aes_89B_decrypt(
                    buffer.as_mut_ptr().add(key_off),
                    length as i32,
                    core::ptr::null(),
                );
                if key_off + 48 + 32 <= buffer.len() {
                    core::ptr::copy_nonoverlapping(
                        buffer.as_ptr().add(key_off + 48),
                        emf_ptr,
                        32,
                    );
                }
            }
        }

        locker = key_off.saturating_add(length);
    }
}

unsafe fn h2fmi_init_device() {
    let dev = H2FMI_DEVICE.get_or_insert_with(NandDevice::new);
    // `nand_device_init` leaves the device named "NAND" with the NAND fourcc.
    dev.name = "NAND".to_string();
    dev.fourcc = crate::fourcc(b"NAND");
    dev.read_single_page = Some(h2fmi_device_read_single_page);
    dev.enable_encryption = Some(h2fmi_device_enable_encryption);
    dev.enable_data_whitening = Some(h2fmi_device_enable_data_whitening);
    dev.set_ftl_region = Some(h2fmi_device_set_ftl_region);
    nand::nand_device_register(dev);

    if let Some(id) = dev.device_id {
        if let Some(d) = device::device_get(id) {
            if let Ok(mut d) = d.lock() {
                d.ops = Some(Box::new(H2fmiDeviceOps));
            }
        }
    }

    let mut vfl_opt = H2FMI_VFL_DEVICE.take();
    let ret = vfl::vfl_detect(
        &mut vfl_opt,
        dev,
        VflSignatureStyle::New,
        vfl_vfl_device_allocate,
        vfl_vsvfl_device_allocate,
    );
    H2FMI_VFL_DEVICE = vfl_opt;
    if failed(ret) {
        util::buffer_printf("fmi: Failed to open VFL!\r\n");
        return;
    }

    let vfl_dev = match H2FMI_VFL_DEVICE.as_mut() {
        Some(v) => v,
        None => {
            util::buffer_printf("fmi: Failed to open FTL!\r\n");
            return;
        }
    };
    let mut ftl_opt = H2FMI_FTL_DEVICE.take();
    let ret = ftl::ftl_detect_with(&mut ftl_opt, vfl_dev, ftl_yaftl_ftl_device);
    H2FMI_FTL_DEVICE = ftl_opt;
    if failed(ret) {
        util::buffer_printf("fmi: Failed to open FTL!\r\n");
        return;
    }

    h2fmi_get_encryption_keys();
}

pub fn h2fmi_setup_ftl(_start_page: u32, _smth: u32, _data_buf: u32, _count: u32) {
    h2fmi_device_set_ftl_region(_start_page, _smth, _count, _data_buf as *mut u8);
}

pub fn h2fmi_clear_ftl() {
    unsafe {
        H2FMI_FTL_COUNT = 0;
        H2FMI_FTL_DATABUF = 0;
        H2FMI_FTL_SMTH = [0, 0];
    }
}

pub fn h2fmi_init() {
    unsafe {
        H2FMI_AES_ENABLED = 1;
        H2FMI_DATA_WHITENING_ENABLED = 0;

        for i in 0..28 {
            H2FMI_DMA_STATE[i] = DMA_STATE_DEFAULT;
        }

        let fmi0 = core::ptr::addr_of_mut!(FMI0);
        let fmi1 = core::ptr::addr_of_mut!(FMI1);
        h2fmi_init_bus(fmi0);
        h2fmi_init_bus(fmi1);

        let mut buff1 = vec![0u8; H2FMI_CHIPID_LENGTH_USIZE * H2FMI_CHIP_COUNT_USIZE * 2];
        let buff1_ptr = buff1.as_mut_ptr();
        let buff2_ptr = buff1_ptr.add(H2FMI_CHIPID_LENGTH_USIZE * H2FMI_CHIP_COUNT_USIZE);
        h2fmi_reset_and_read_chipids(fmi0, buff1_ptr, 0);
        h2fmi_reset_and_read_chipids(fmi1, buff2_ptr, 0);

        h2fmi_check_chipid(fmi0, buff1_ptr, buff1_ptr, 0);
        h2fmi_check_chipid(fmi1, buff2_ptr, buff1_ptr, 0);

        let mut busses = [null_mut::<H2fmiStruct>(); H2FMI_CHIP_COUNT_USIZE];
        for i in 0..H2FMI_CHIP_COUNT_USIZE {
            if (*fmi1).bitmap & (1u32 << i) != 0 {
                core::ptr::copy_nonoverlapping(
                    buff2_ptr.add(i * H2FMI_CHIPID_LENGTH_USIZE),
                    buff1_ptr.add(i * H2FMI_CHIPID_LENGTH_USIZE),
                    H2FMI_CHIPID_LENGTH_USIZE,
                );
                busses[i] = fmi1;
            } else if (*fmi0).bitmap & (1u32 << i) != 0 {
                busses[i] = fmi0;
            }
        }

        let bus_count = (if (*fmi0).num_chips > 0 { 1u32 } else { 0 })
            + (if (*fmi1).num_chips > 0 { 1u32 } else { 0 });
        let chip_count = (*fmi0).num_chips + (*fmi1).num_chips;
        let info_opt = h2fmi_nand_find_info(buff1_ptr, busses.as_mut_ptr(), bus_count as i32);
        let info = match info_opt {
            Some(i) => i,
            None => return,
        };

        let ci = &*info.chip_info;
        let bi = &*info.board_info;
        let ti = &*info.timing_info;
        let some_mask = &*info.some_mask;
        let some_array = core::slice::from_raw_parts(info.some_array, 3);

        for fmi in [fmi0, fmi1] {
            (*fmi).is_ppn = 0;
            (*fmi).blocks_per_ce = ci.blocks_per_ce as u32;
            (*fmi).banks_per_ce_vfl = 1;
            (*fmi).bbt_format = (ci.bytes_per_page >> 9) as u32;
            (*fmi).pages_per_block = ci.pages_per_block as u32;
            (*fmi).bytes_per_spare = ci.bytes_per_spare as u32;
            (*fmi).ecc_bytes = some_array[1];
            (*fmi).meta_per_logical_page = some_array[0];
            (*fmi).bytes_per_page = ci.bytes_per_page as u32;
            (*fmi).banks_per_ce = ci.banks_per_ce as u32;

            let ecc_bits = h2fmi_calculate_ecc_bits(fmi);
            (*fmi).ecc_bits = ecc_bits;
            if ecc_bits > 8 {
                let z = ((((ecc_bits as u64) << 3) * 0x66666667) >> 34) as i8;
                (*fmi).ecc_tag = z;
            } else {
                (*fmi).ecc_tag = 8;
            }

            (*fmi).page_size = h2fmi_config_sectors_to_page_size(fmi);
        }

        let mut timing_setup = H2fmiTimingSetup::default();
        let nand_freq = clock_get_frequency(FrequencyBase::Nand);
        timing_setup.freq = nand_freq as u64;
        timing_setup.f = some_mask.some_array[3] as u32;
        timing_setup.g = some_mask.some_array[4] as u32;
        timing_setup.h = some_mask.some_array[5] as u32;
        timing_setup.i = some_mask.some_array[6] as u32;
        timing_setup.j = ti.unk4 as u32;
        timing_setup.k = ti.unk5 as u32;
        timing_setup.l = ti.unk6 as u32;
        timing_setup.m = ti.unk7 as u32;
        timing_setup.n = ti.unk8 as u32;
        timing_setup.o = 0;
        timing_setup.p = ti.unk1 as u32;
        timing_setup.q = ti.unk2 as u32;
        timing_setup.r = ti.unk3 as u32;

        let mut timing_info = [0u8; 5];
        if h2fmi_setup_timing(&mut timing_setup, timing_info.as_mut_ptr()) != 0 {
            util::buffer_printf("h2fmi: Failed to setup timing array.\r\n");
        }

        let geom = core::ptr::addr_of_mut!(H2FMI_GEOMETRY);
        *geom = H2fmiGeometry::const_default();
        (*geom).num_fmi = bus_count;
        (*geom).num_ce = chip_count as u16;
        (*geom).blocks_per_ce = (*fmi0).blocks_per_ce as u16;
        (*geom).pages_per_block = (*fmi0).pages_per_block as u16;
        (*geom).bytes_per_page = (*fmi0).bytes_per_page as u16;
        (*geom).bbt_format = (*fmi0).bbt_format as u16;
        (*geom).bytes_per_spare = (*fmi0).bytes_per_spare as u16;
        (*geom).banks_per_ce_vfl = (*fmi0).banks_per_ce_vfl as u16;
        (*geom).banks_per_ce = (*fmi0).banks_per_ce as u16;
        (*geom).blocks_per_bank = if (*geom).banks_per_ce == 0 {
            0
        } else {
            (*geom).blocks_per_ce / (*geom).banks_per_ce
        };

        if (*geom).blocks_per_ce & ((*geom).blocks_per_ce).wrapping_sub(1) == 0 {
            (*geom).bank_address_space = (*geom).blocks_per_bank;
            (*geom).total_block_space = (*geom).blocks_per_ce;
            (*geom).unk1a = (*geom).blocks_per_ce;
        } else {
            let bank_address_space =
                util::next_power_of_two((*geom).blocks_per_bank as u32);
            (*geom).bank_address_space = bank_address_space as u16;
            (*geom).total_block_space = (((*geom).banks_per_ce as u32)
                .wrapping_sub(1)
                .wrapping_mul(bank_address_space)
                .wrapping_add((*geom).blocks_per_bank as u32)) as u16;
            (*geom).unk1a = bank_address_space as u16;
        }

        (*geom).pages_per_block_2 =
            util::next_power_of_two((*geom).pages_per_block as u32) as u16;
        (*geom).is_ppn = (*fmi0).is_ppn;
        if (*fmi0).is_ppn != 0 {
        } else {
            (*geom).blocks_per_bank_32 = (*geom).blocks_per_bank as u32;
            (*geom).pages_per_block_32 = (*geom).pages_per_block as u32;
            (*geom).pages_per_block_2_32 = (*geom).pages_per_block as u32;
            (*geom).banks_per_ce_32 = (*geom).banks_per_ce as u32;

            let page_number_bit_width =
                util::next_power_of_two((*geom).pages_per_block as u32);
            (*geom).page_number_bit_width = page_number_bit_width;
            (*geom).page_number_bit_width_2 = page_number_bit_width;
            (*geom).pages_per_ce =
                (*geom).banks_per_ce_vfl as u32 * (*geom).pages_per_block as u32;
            (*geom).unk1c = ci.unk7;
            (*geom).vendor_type = bi.vendor_type;
        }

        (*geom).num_ecc_bytes = some_array[1];
        (*geom).meta_per_logical_page = some_array[0];
        (*geom).field_60 = some_array[2];
        (*geom).ecc_bits = (*fmi0).ecc_bits;
        (*geom).ecc_tag = (*fmi0).ecc_tag as u8;

        for fmi in [fmi0, fmi1] {
            let t_val = ((timing_info[4] & 0xF) as u32)
                | (((timing_info[3] & 0xF) as u32) << 4)
                | (((timing_info[1] & 0xF) as u32) << 8)
                | (((timing_info[0] & 0xF) as u32) << 12)
                | (((timing_info[2] & 0xF) as u32) << 16);
            (*fmi).timing_register_cache_408 = t_val;
            fmi_write(fmi, 0x408, t_val);
        }

        h2fmi_init_virtual_physical_map();

        let mut val = 0x50F4546Au32;
        for i in 0..256usize {
            val = 0x19660D_u32.wrapping_mul(val).wrapping_add(0x3C6EF35F);
            for _j in 1..763 {
                val = 0x19660D_u32.wrapping_mul(val).wrapping_add(0x3C6EF35F);
            }
            H2FMI_HASH_TABLE[i] = val;
        }

        util::buffer_printf(&format!(
            "fmi: Initialized NAND memory! {} bytes per page, {} pages per block, {} blocks per CE.\r\n",
            (*fmi0).bytes_per_page, (*geom).pages_per_block, (*geom).blocks_per_ce
        ));

        h2fmi_init_device();
    }
}

unsafe fn addr_slice_checked(addr: u32, len: usize) -> &'static mut [u8] {
    if addr == 0 {
        let mut v = vec![0u8; len.max(1)];
        let p = v.as_mut_ptr();
        let n = v.len();
        core::mem::forget(v);
        core::slice::from_raw_parts_mut(p, n)
    } else {
        let l = len.max(1);
        core::slice::from_raw_parts_mut(addr as *mut u8, l)
    }
}

fn cmd_nand_read(argv: &[String]) -> u32 {
    if argv.len() < 8 {
        util::buffer_printf(&format!(
            "Usage: {} [ce] [page] [data] [metadata] [buf1] [buf2] [flag]\r\n",
            argv[0]
        ));
        return u32::MAX;
    }
    let ce = util::parse_number_u32(&argv[1]);
    let page = util::parse_number_u32(&argv[2]);
    let data = util::parse_number_u32(&argv[3]);
    let meta = util::parse_number_u32(&argv[4]);
    let buf1 = util::parse_number_u32(&argv[5]);
    let buf2 = util::parse_number_u32(&argv[6]);
    let flag = util::parse_number_u32(&argv[7]);

    h2fmi_read_single_page(
        ce,
        page,
        data as *mut u8,
        meta as *mut u8,
        buf1 as *mut u8,
        buf2 as *mut u8,
        flag,
    )
}

fn cmd_vfl_read(argv: &[String]) -> u32 {
    if argv.len() < 6 {
        util::buffer_printf(&format!(
            "Usage: {} [page] [data] [metadata] [empty_ok] [disable_aes]\r\n",
            argv[0]
        ));
        return u32::MAX;
    }
    let page = util::parse_number_u32(&argv[1]);
    let data = util::parse_number_u32(&argv[2]);
    let meta = util::parse_number_u32(&argv[3]);
    let empty_ok = util::parse_number_u32(&argv[4]);
    let disable_aes = util::parse_number_u32(&argv[5]);

    unsafe {
        let (page_len, meta_len) = {
            let geom = &*core::ptr::addr_of!(H2FMI_GEOMETRY);
            (geom.bytes_per_page as usize, geom.meta_per_logical_page as usize)
        };
        let vfl_dev = match H2FMI_VFL_DEVICE.as_mut() {
            Some(v) => v,
            None => return ENOENT,
        };
        let data_buf = addr_slice_checked(data, page_len);
        let meta_buf = if meta == 0 {
            None
        } else {
            Some(addr_slice_checked(meta, meta_len))
        };
        vfl::vfl_read_single_page(
            vfl_dev,
            page,
            data_buf,
            meta_buf,
            empty_ok as i32,
            None,
            disable_aes,
        )
    }
}

fn cmd_ftl_read(argv: &[String]) -> u32 {
    if argv.len() < 3 {
        util::buffer_printf(&format!(
            "Usage: {} [page] [data]\r\n",
            argv[0]
        ));
        return u32::MAX;
    }
    let page = util::parse_number_u32(&argv[1]);
    let data = util::parse_number_u32(&argv[2]);

    unsafe {
        let len = (*core::ptr::addr_of!(H2FMI_GEOMETRY)).bytes_per_page as usize;
        let ftl_dev = match H2FMI_FTL_DEVICE.as_mut() {
            Some(f) => f,
            None => return ENOENT,
        };
        let data_buf = addr_slice_checked(data, len);
        ftl::ftl_read_single_page(ftl_dev, page, data_buf)
    }
}

pub fn register_commands() {
    let cmds = [
        crate::commands::OpibCommand {
            name: "nand_read",
            description: "H2FMI NAND read single page",
            routine: cmd_nand_read,
        },
        crate::commands::OpibCommand {
            name: "vfl_read",
            description: "VFL read single page",
            routine: cmd_vfl_read,
        },
        crate::commands::OpibCommand {
            name: "ftl_read",
            description: "FTL read single page",
            routine: cmd_ftl_read,
        },
    ];
    crate::commands::register_commands(&cmds);
}
