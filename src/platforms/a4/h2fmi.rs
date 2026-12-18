//! Port of `plat-a4/h2fmi.c`, `plat-a4/includes/h2fmi.h` and
//! `plat-a4/includes/hardware/h2fmi.h`.
//!
//! Register sequences, state machines, geometry and the unusual return-value
//! mappings follow the original C code.

#![allow(non_camel_case_types, non_snake_case, non_upper_case_globals, dead_code,

         unused_variables, unused_assignments, unreachable_code, static_mut_refs)]

#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::cdma::{dma_cancel, dma_init_channel, dma_set_aes, DmaAes};
use super::clock::{clock_gate_reset, clock_gate_switch, clock_get_frequency};
use super::interrupt::{interrupt_enable, interrupt_install, interrupt_set_int_type};
use super::platform::*;
use super::timer::{has_elapsed, timer_get_system_microtime};
use crate::aes::{aes_835_unwrap_key, aes_89B_decrypt, aes_encrypt, AesKeyLen, AesKeyType};
use crate::arch_arm::arm::{data_cache_operation, enter_critical_section, leave_critical_section};
use crate::device::{self, DeviceInfo, DeviceOps};
use crate::error::*;
use crate::ftl::{self, FtlDevice};
use crate::mtd::{self, MtdUsage};
use crate::nand::{self, NandDevice};
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::{active_device, Device};
use crate::platforms::types::{DMASegmentInfo, FrequencyBase, ON};
use crate::sha1::Sha1Ctx;
use crate::tasks;
use crate::util;
use crate::vfl::{self, VflDevice, VflSignatureStyle};
use core::ptr::null_mut;

pub type dmaAES = DmaAes;

const H2FMI_BUS_COUNT: usize = 2;
const H2FMI_CE_PER_BUS: u32 = 8;
const H2FMI_CHIP_COUNT_USIZE: usize = 16;
const H2FMI_CHIPID_LENGTH_USIZE: usize = 8;
const H2FMI_MAP_SIZE: usize = 16;

/* hardware/h2fmi.h register offsets */
const OFF_PAGE_SIZE: u32 = 0x0;
const OFF_UNK4: u32 = 0x4;
const OFF_UNK8: u32 = 0x8;
const OFF_UNKC: u32 = 0xC;
const OFF_UNK10: u32 = 0x10;
const OFF_DATA: u32 = 0x14;
const OFF_UNK18: u32 = 0x18;
const OFF_UNKREG16: u32 = 0x1C;
const OFF_UNKREG15: u32 = 0x34;
const OFF_UNKREG2: u32 = 0x40000;
const OFF_UNKREG1: u32 = 0x40008;
const OFF_CHIP_MASK: u32 = 0x4000C;
const OFF_UNKREG5: u32 = 0x40010;
const OFF_UNKREG4: u32 = 0x40014;
const OFF_UNKREG9: u32 = 0x40018;
const OFF_UNK41C: u32 = 0x4001C;
const OFF_UNKREG10: u32 = 0x40020;
const OFF_UNKREG8: u32 = 0x40024;
const OFF_UNK440: u32 = 0x40040;
const OFF_UNKREG6: u32 = 0x40044;
const OFF_UNK448: u32 = 0x40048;
const OFF_UNK44C: u32 = 0x4004C;
const OFF_UNK80C: u32 = 0x8000C;
const OFF_UNK810: u32 = 0x80010;
const OFF_UNKREG3: u32 = 0x80014;
const OFF_ECC_BITS: u32 = 0x80008;

#[inline]
unsafe fn fmi_read(_fmi: *mut H2fmiStruct, off: u32) -> u32 { read_reg((*_fmi).base_address, off) }
#[inline]
unsafe fn fmi_write(_fmi: *mut H2fmiStruct, off: u32, val: u32) { write_reg((*_fmi).base_address, off, val) }
#[inline]
unsafe fn fmi_addr(_fmi: *mut H2fmiStruct, off: u32) -> u32 { (*_fmi).base_address.wrapping_add(off) }
#[inline]
unsafe fn fmi_read_abs(addr: u32) -> u32 { read_reg(0, addr) }
#[inline]
unsafe fn fmi_write_abs(addr: u32, val: u32) { write_reg(0, addr, val) }

/* ------------------------------------------------------------------------- */
/* NAND tables                                                               */
/* ------------------------------------------------------------------------- */

#[repr(C, packed)]
#[derive(Clone, Copy, Default)]
pub struct nand_chipid_t {
    pub chipID: u32,
    pub unk1: u32,
}

#[derive(Clone, Copy)]
pub struct nand_smth_struct_t {
    pub some_array: [u8; 8],
    pub symmetric_masks: [u32; 3],
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct nand_chip_info_t {
    pub chipID: nand_chipid_t,
    pub blocks_per_ce: u16,
    pub pages_per_block: u16,
    pub bytes_per_page: u16,
    pub bytes_per_spare: u16,
    pub unk5: u16,
    pub unk6: u16,
    pub unk7: u32,
    pub banks_per_ce: u16,
    pub unk9: u16,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Default)]
pub struct nand_board_id_t {
    pub num_busses: u8,
    pub num_symmetric: u8,
    pub chipID: nand_chipid_t,
    pub unk3: u8,
    pub chipID2: nand_chipid_t,
    pub unk4: u8,
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct nand_board_info_t {
    pub board_id: nand_board_id_t,
    pub vendor_type: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct nand_timing_info_t {
    pub board_id: nand_board_id_t,
    pub unk1: u8,
    pub unk2: u8,
    pub unk3: u8,
    pub unk4: u8,
    pub unk5: u8,
    pub unk6: u8,
    pub unk7: u8,
    pub unk8: u8,
}

pub struct nand_info_t {
    pub chip_info: *const nand_chip_info_t,
    pub board_info: *const nand_board_info_t,
    pub timing_info: *const nand_timing_info_t,
    pub some_mask: *const nand_smth_struct_t,
    pub some_array: *const u32,
}

const fn chi(id: u32, bce: u16, ppb: u16, bpp: u16, bps: u16, u5: u16, u6: u16,
             u7: u32, bank: u16, u9: u16) -> nand_chip_info_t {
    nand_chip_info_t {
        chipID: nand_chipid_t { chipID: id, unk1: 0 },
        blocks_per_ce: bce, pages_per_block: ppb, bytes_per_page: bpp,
        bytes_per_spare: bps, unk5: u5, unk6: u6, unk7: u7,
        banks_per_ce: bank, unk9: u9,
    }
}

const fn bid(nb: u8, ns: u8, id1: u32, u3: u8, id2: u32, u4: u8) -> nand_board_id_t {
    nand_board_id_t {
        num_busses: nb, num_symmetric: ns,
        chipID: nand_chipid_t { chipID: id1, unk1: 0 }, unk3: u3,
        chipID2: nand_chipid_t { chipID: id2, unk1: 0 }, unk4: u4,
    }
}

const fn bi(id: nand_board_id_t, vendor_type: u32) -> nand_board_info_t {
    nand_board_info_t { board_id: id, vendor_type }
}

const fn ti(id: nand_board_id_t, u1: u8, u2: u8, u3: u8, u4: u8,
            u5: u8, u6: u8, u7: u8, u8_: u8) -> nand_timing_info_t {
    nand_timing_info_t {
        board_id: id, unk1: u1, unk2: u2, unk3: u3, unk4: u4,
        unk5: u5, unk6: u6, unk7: u7, unk8: u8_,
    }
}

/* ------------------------------------------------------------------------- */
/* H2FMI structures                                                          */
/* ------------------------------------------------------------------------- */

#[derive(Clone, Copy)]
pub struct H2fmiFailureDetails { pub overall_status: u32 }
pub type h2fmi_failure_details_t = H2fmiFailureDetails;

#[derive(Clone, Copy)]
pub struct H2fmiState { pub state: u32, pub read_state: u32, pub write_state: u32 }
pub type h2fmi_state_t = H2fmiState;

#[derive(Clone, Copy)]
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
    pub unk1A: u16,
    pub unk1C: u32,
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

impl H2fmiGeometry {
    pub const fn const_default() -> Self {
        H2fmiGeometry {
            field_0: 0, num_ce: 0, blocks_per_ce: 0, pages_per_block: 0,
            bytes_per_page: 0, bbt_format: 0, bytes_per_spare: 0,
            banks_per_ce_vfl: 0, banks_per_ce: 0, blocks_per_bank: 0,
            bank_address_space: 0, pages_per_block_2: 0, total_block_space: 0,
            unk1A: 0, unk1C: 0, vendor_type: 0, ecc_bits: 0, ecc_tag: 0,
            num_fmi: 0, blocks_per_bank_32: 0, banks_per_ce_32: 0,
            pages_per_block_32: 0, pages_per_block_2_32: 0,
            page_number_bit_width: 0, page_number_bit_width_2: 0, is_ppn: 0,
            num_ecc_bytes: 0, meta_per_logical_page: 0, field_60: 0, pages_per_ce: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct H2fmiStruct {
    pub bus_num: u32,
    pub base_address: u32,
    pub clock_gate: u32,
    pub bitmap: u32,
    pub num_chips: u32,
    pub dma0: u32,
    pub dma1: u32,
    pub current_page: u32,
    pub unkn_regvalue: u32,
    pub field_8: u32,
    pub field_C: u32,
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
    pub unk40: u32,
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
    pub chips_done_mask: u32,
    pub field_98: u32,
    pub write_setting: u32,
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
    pub field_182: u8,
    pub field_184: u32,
    pub field_188: *mut u32,
    pub fmi_state: u32,
    pub current_mode: u32,
    pub field_1A0: u8,
    pub field_1A2: [u8; 32],
    pub interrupt: u32,
}
pub type h2fmi_struct_t = H2fmiStruct;

impl H2fmiStruct {
    pub const fn const_default() -> Self {
        H2fmiStruct {
            bus_num: 0, base_address: 0, clock_gate: 0, bitmap: 0, num_chips: 0,
            dma0: 0, dma1: 0, current_page: 0, unkn_regvalue: 0, field_8: 0,
            field_C: 0, is_ppn: 0, pages_per_block: 0, bbt_format: 0,
            bytes_per_spare: 0, blocks_per_ce: 0, banks_per_ce_vfl: 0,
            meta_per_logical_page: 0, ecc_bytes: 0, bytes_per_page: 0,
            banks_per_ce: 0, timing_register_cache_408: 0, page_size: 0, unk40: 0,
            ecc_bits: 0, ecc_tag: 0, field_48: 0,
            aes_struct: DmaAes { inverse: 0, type_: 0, key: null_mut(), data_size: 0,
                                 iv_generator: None, iv_parameter: 0 },
            aes_info: null_mut(), aes_iv_pointer: null_mut(),
            state: H2fmiState { state: 0, read_state: 0, write_state: 0 },
            current_page_index: 0, num_pages: 0, field_80: 0, chips_done_mask: 0,
            field_98: 0, write_setting: 0, chips: null_mut(), pages: null_mut(),
            data_segments: null_mut(), meta_segments: null_mut(),
            last_action_time: 0, time_interval: 0, stage_time_interval: 0,
            current_status: 0, needs_address_set: 0, current_chip: 0,
            page_ecc_output: null_mut(), num_pages_empty: 0, num_pages_failed: 0,
            num_pages_ecc_failed: 0, ecc_ptr: null_mut(), pages_done: 0,
            failure_details: H2fmiFailureDetails { overall_status: 0 },
            field_170: 0, field_180: 0, field_182: 0, field_184: 0,
            field_188: null_mut(), fmi_state: 0, current_mode: 0, field_1A0: 0,
            field_1A2: [0; 32], interrupt: 0,
        }
    }
    const fn const_bus(bus: u32, base: u32, gate: u32, irq: u32, dma0: u32, dma1: u32) -> Self {
        let mut f = Self::const_default();
        f.bus_num = bus; f.base_address = base; f.clock_gate = gate;
        f.interrupt = irq; f.dma0 = dma0; f.dma1 = dma1;
        f
    }
}

#[derive(Clone, Copy)]
struct H2fmiTimingSetup {
    freq: u64, c: u32, d: u32, e: u32, f: u32, g: u32, h: u32, i: u32,
    j: u32, k: u32, l: u32, m: u32, n: u32, o: u32, p: u32, q: u32, r: u32,
}
impl Default for H2fmiTimingSetup {
    fn default() -> Self {
        H2fmiTimingSetup { freq: 0, c: 0, d: 0, e: 0, f: 0, g: 0, h: 0, i: 0,
            j: 0, k: 0, l: 0, m: 0, n: 0, o: 0, p: 0, q: 0, r: 0 }
    }
}

#[derive(Clone, Copy)]
struct H2fmiDmaTask { task: *mut tasks::TaskDescriptor, next: *mut H2fmiDmaTask }
#[derive(Clone, Copy)]
struct H2fmiDmaState { signalled: u32, b: u32, head: *mut H2fmiDmaTask, tail: *mut H2fmiDmaTask }
const DMA_STATE_DEFAULT: H2fmiDmaState = H2fmiDmaState { signalled: 0, b: 0, head: null_mut(), tail: null_mut() };

#[derive(Clone, Copy)]
pub struct h2fmi_map_entry_t { pub bus: u32, pub chip: u16 }
const MAP_ENTRY_EMPTY: h2fmi_map_entry_t = h2fmi_map_entry_t { bus: 0, chip: 0 };

pub static mut DKey: [u8; 32] = [0; 32];
pub static mut EMF: [u8; 32] = [0; 32];
pub static mut h2fmi_geometry: H2fmiGeometry = H2fmiGeometry::const_default();
pub static mut FMI0: H2fmiStruct = H2fmiStruct::const_bus(0, H2FMI0_BASE, H2FMI0_CLOCK_GATE, H2FMI0_INTERRUPT, 5, 6);
pub static mut FMI1: H2fmiStruct = H2fmiStruct::const_bus(1, H2FMI1_BASE, H2FMI1_CLOCK_GATE, H2FMI1_INTERRUPT, 7, 8);

static mut H2FMI_DMA_STATE: [H2fmiDmaState; 28] = [DMA_STATE_DEFAULT; 28];
static mut H2FMI_DMA_STATE_INITIALIZED: i32 = 0;
static mut H2FMI_DEVICE: Option<NandDevice> = None;
static mut H2FMI_VFL_DEVICE: Option<Box<VflDevice>> = None;
static mut H2FMI_FTL_DEVICE: Option<Box<FtlDevice>> = None;
static mut H2FMI_MAP: [h2fmi_map_entry_t; H2FMI_MAP_SIZE] = [MAP_ENTRY_EMPTY; H2FMI_MAP_SIZE];
static mut H2FMI_HASH_TABLE: [u32; 256] = [0; 256];
static mut H2FMI_WMR_DATA: *mut u8 = null_mut();
static mut H2FMI_FTL_COUNT: u32 = 0;
static mut H2FMI_FTL_DATABUF: u32 = 0;
static mut H2FMI_FTL_SMTH: [u32; 2] = [0, 0];
pub static mut h2fmi_data_whitening_enabled: u32 = 1;
pub static mut h2fmi_emf: u32 = 0;
pub static mut h2fmi_emf_iv_input: u32 = 0;
pub static mut h2fmi_emf_iv_offset: u32 = 0;
pub static mut h2fmi_emf_sha: u32 = 0;
static mut H2FMI_KEY: *mut u32 = null_mut();
static mut H2FMI_KEYLENGTH: AesKeyLen = AesKeyLen::Aes256;
pub static mut h2fmi_aes_enabled: u32 = 1;
pub static mut isPPN: i32 = 0;

static H2FMI_AES_KEY_1: [u32; 4] = [0x95AE5DF6, 0x426C900E, 0x58CC54B2, 0xCEEE78FC];
static H2FMI_AES_KEY_2: [u32; 4] = [0xAB42A792, 0xBF69C908, 0x12946C00, 0xA579CCD3];


static NAND_CHIP_INFO_IPHONE_4: [nand_chip_info_t; 19] = [
    chi(0x7A94D7EC, 0x1038, 0x80, 0x2000, 0x280, 0x10, 0, 8, 1, 0),
    chi(0x7AD5DEEC, 0x2070, 0x80, 0x2000, 0x280, 0x10, 0, 8, 2, 0),
    chi(0x7294D7EC, 0x1038, 0x80, 0x2000, 0x1B4, 0xC, 0, 8, 1, 0),
    chi(0x72D5DEEC, 0x2070, 0x80, 0x2000, 0x1B4, 0xC, 0, 8, 2, 0),
    chi(0x29D5D7EC, 0x2000, 0x80, 0x1000, 0xDA, 0x8, 0, 2, 2, 0),
    chi(0x2594D7AD, 0x2000, 0x80, 0x1000, 0xE0, 0xC, 0, 3, 1, 0),
    chi(0x3294E798, 0x1004, 0x80, 0x2000, 0x1C0, 0x10, 0, 1, 1, 0),
    chi(0x3294D798, 0x1034, 0x80, 0x2000, 0x178, 0x8, 0, 1, 1, 0),
    chi(0x3295DE98, 0x2068, 0x80, 0x2000, 0x178, 0x8, 0, 1, 2, 0),
    chi(0x3295EE98, 0x2008, 0x80, 0x2000, 0x1C0, 0x18, 0, 1, 2, 0),
    chi(0x4604682C, 0x1000, 0x100, 0x1000, 0xE0, 0xC, 0, 7, 1, 0),
    chi(0xC605882C, 0x2000, 0x100, 0x1000, 0xE0, 0xE0, 0, 7, 2, 0),
    chi(0xCB05A82C, 0x2000, 0x100, 0x2000, 0x1C0, 0x18, 0, 7, 2, 0),
    chi(0x4B04882C, 0x1000, 0x100, 0x2000, 0x1C0, 0x18, 0, 7, 1, 0),
    chi(0x3295DE45, 0x2000, 0x80, 0x2000, 0x178, 0x8, 0, 9, 2, 0),
    chi(0x32944845, 0x1000, 0x80, 0x2000, 0x1C0, 0x8, 0, 9, 1, 0),
    chi(0x32956845, 0x2000, 0x80, 0x2000, 0x1C0, 0x8, 0, 9, 2, 0),
    chi(0x82942D45, 0x1000, 0x100, 0x2000, 0x280, 0x8, 0, 9, 1, 0),
    chi(0x82944D45, 0x1000, 0x100, 0x2000, 0x280, 0x8, 0, 9, 1, 0),
];

static NAND_BOARD_INFO_IPHONE_4: [nand_board_info_t; 24] = [
    bi(bid(2, 1, 0x4604682C, 4, 0x0, 0), 0x120014),
    bi(bid(2, 1, 0xC605882C, 4, 0x0, 0), 0x120014),
    bi(bid(2, 1, 0xCB05A82C, 4, 0x0, 0), 0x120014),
    bi(bid(2, 1, 0x3295DE98, 4, 0x0, 0), 0x150011),
    bi(bid(2, 1, 0x3294D798, 4, 0x0, 0), 0x150011),
    bi(bid(2, 1, 0x3294E798, 4, 0x0, 0), 0x150011),
    bi(bid(2, 1, 0x3295EE98, 4, 0x0, 0), 0x150011),
    bi(bid(2, 1, 0x3295EE98, 8, 0x0, 0), 0x150011),
    bi(bid(2, 1, 0x2594D7AD, 2, 0x0, 0), 0x100014),
    bi(bid(2, 1, 0x2594D7AD, 4, 0x0, 0), 0x100014),
    bi(bid(2, 1, 0x29D5D7EC, 4, 0x0, 0), 0x100014),
    bi(bid(2, 1, 0x7294D7EC, 4, 0x0, 0), 0x100014),
    bi(bid(2, 1, 0x7294D7EC, 2, 0x0, 0), 0x100014),
    bi(bid(2, 1, 0x72D5DEEC, 4, 0x0, 0), 0x100014),
    bi(bid(2, 1, 0x72D5DEEC, 8, 0x0, 0), 0x100014),
    bi(bid(2, 1, 0x7A94D7EC, 4, 0x0, 0), 0x100014),
    bi(bid(2, 1, 0x7AD5DEEC, 4, 0x0, 0), 0x100014),
    bi(bid(2, 1, 0x32944845, 4, 0x0, 0), 0x150011),
    bi(bid(2, 1, 0x32956845, 4, 0x0, 0), 0x150011),
    bi(bid(2, 1, 0x3295DE45, 4, 0x0, 0), 0x150011),
    bi(bid(2, 1, 0x4B04882C, 2, 0x0, 0), 0x120014),
    bi(bid(2, 1, 0x4B04882C, 4, 0x0, 0), 0x120014),
    bi(bid(2, 1, 0x82942D45, 2, 0x0, 0), 0x150011),
    bi(bid(2, 1, 0x82944D45, 4, 0x0, 0), 0x150011),
];

static NAND_TIMING_INFO_IPHONE_4: [nand_timing_info_t; 25] = [
    ti(bid(2, 1, 0x7A94D7EC, 4, 0x0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0xF),
    ti(bid(2, 1, 0x7AD5DEEC, 4, 0x0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0xF),
    ti(bid(2, 1, 0x7294D7EC, 2, 0x0, 0), 0x1E, 0xF, 0xA, 0x1E, 0xF, 0xA, 0x19, 0xF),
    ti(bid(2, 1, 0x7294D7EC, 4, 0x0, 0), 0x1E, 0xF, 0xA, 0x1E, 0xF, 0xA, 0x19, 0xF),
    ti(bid(2, 1, 0x72D5DEEC, 4, 0x0, 0), 0x1E, 0xF, 0xA, 0x1E, 0xF, 0xA, 0x14, 0xF),
    ti(bid(2, 1, 0x72D5DEEC, 8, 0x0, 0), 0x1E, 0xF, 0xA, 0x1E, 0xF, 0xA, 0x19, 0xF),
    ti(bid(2, 1, 0x29D5D7EC, 4, 0x0, 0), 0x1E, 0xF, 0xA, 0x1E, 0xF, 0xA, 0x14, 0xF),
    ti(bid(2, 1, 0x2594D7AD, 4, 0x0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0xF),
    ti(bid(2, 1, 0x2594D7AD, 4, 0x0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0xF),
    ti(bid(2, 1, 0x2594D7AD, 2, 0x0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0xF),
    ti(bid(2, 1, 0x3294D798, 4, 0x0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 1, 0x3295DE98, 4, 0x0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 1, 0x3294E798, 4, 0x0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 1, 0x3295EE98, 4, 0x0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 1, 0x3295EE98, 8, 0x0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 1, 0x4604682C, 4, 0x0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0xF),
    ti(bid(2, 1, 0xC605882C, 4, 0x0, 0), 0x14, 0xA, 0x7, 0x14, 0xA, 0x7, 0x10, 0xF),
    ti(bid(2, 1, 0xCB05A82C, 4, 0x0, 0), 0x14, 0xA, 0x7, 0x14, 0xA, 0x7, 0x10, 0xF),
    ti(bid(2, 1, 0x4B04882C, 2, 0x0, 0), 0x14, 0xA, 0x7, 0x14, 0xA, 0x7, 0x10, 0xF),
    ti(bid(2, 1, 0x4B04882C, 4, 0x0, 0), 0x14, 0xA, 0x7, 0x14, 0xA, 0x7, 0x10, 0xF),
    ti(bid(2, 1, 0x3295DE45, 4, 0x0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x1E),
    ti(bid(2, 1, 0x32944845, 4, 0x0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 1, 0x32956845, 4, 0x0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 1, 0x82942D45, 2, 0x0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 1, 0x82944D45, 4, 0x0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
];

static NAND_SMTH_IPHONE_4: nand_smth_struct_t = nand_smth_struct_t { some_array: [0, 0, 0, 3, 4, 3, 4, 0], symmetric_masks: [0xF0F, 0, 0] };

static NAND_CHIP_INFO_IPOD_TOUCH_4G: [nand_chip_info_t; 11] = [
    chi(0x7A94D7EC, 0x1038, 0x80, 0x2000, 0x280, 0x10, 0, 8, 1, 0),
    chi(0x7AD5DEEC, 0x2070, 0x80, 0x2000, 0x280, 0x10, 0, 8, 2, 0),
    chi(0x7294D7EC, 0x1038, 0x80, 0x2000, 0x1B4, 0xC, 0, 8, 1, 0),
    chi(0x72D5DEEC, 0x2070, 0x80, 0x2000, 0x1B4, 0xC, 0, 8, 2, 0),
    chi(0x9A94D7AD, 0x800, 0x100, 0x2000, 0x1C0, 0x18, 0, 8, 1, 0),
    chi(0x9A95DEAD, 0x1000, 0x100, 0x2000, 0x1C0, 0x18, 0, 8, 2, 0),
    chi(0x3294E798, 0x1004, 0x80, 0x2000, 0x1C0, 0x10, 0, 1, 1, 0),
    chi(0x3295EE98, 0x2008, 0x80, 0x2000, 0x1C0, 0x18, 0, 1, 2, 0),
    chi(0xCB05A82C, 0x2000, 0x100, 0x2000, 0x1C0, 0x18, 0, 7, 2, 0),
    chi(0x4B04882C, 0x1000, 0x100, 0x2000, 0x1C0, 0x18, 0, 7, 1, 0),
    chi(0x32956845, 0x2000, 0x80, 0x2000, 0x1C0, 8, 0, 9, 2, 0),
];

static NAND_BOARD_INFO_IPOD_TOUCH_4G: [nand_board_info_t; 17] = [
    bi(bid(2, 1, 0x7A94D7EC, 2, 0, 0), 0x100014),
    bi(bid(2, 1, 0x7AD5DEEC, 4, 0, 0), 0x100014),
    bi(bid(2, 1, 0x7294D7EC, 2, 0, 0), 0x100014),
    bi(bid(2, 1, 0x7294D7EC, 4, 0, 0), 0x100014),
    bi(bid(2, 1, 0x72D5DEEC, 4, 0, 0), 0x100014),
    bi(bid(2, 2, 0x72D5DEEC, 4, 0x72D5DEEC, 4), 0x100014),
    bi(bid(2, 1, 0x72D5DEEC, 8, 0, 0), 0x100014),
    bi(bid(2, 2, 0x72D5DEEC, 8, 0x72D5DEEC, 8), 0x100014),
    bi(bid(2, 1, 0x9A94D7AD, 2, 0, 0), 0x100014),
    bi(bid(2, 1, 0x9A95DEAD, 4, 0, 0), 0x100014),
    bi(bid(2, 1, 0x3295EE98, 4, 0, 0), 0x150011),
    bi(bid(2, 1, 0x3294E798, 4, 0, 0), 0x150011),
    bi(bid(2, 1, 0x3294E798, 2, 0, 0), 0x150011),
    bi(bid(2, 1, 0x3295EE98, 8, 0, 0), 0x150011),
    bi(bid(2, 1, 0x32956845, 4, 0, 0), 0x150011),
    bi(bid(2, 1, 0xCB05A82C, 4, 0, 0), 0x120014),
    bi(bid(2, 1, 0x4B04882C, 4, 0, 0), 0x120014),
];

static NAND_TIMING_INFO_IPOD_TOUCH_4G: [nand_timing_info_t; 17] = [
    ti(bid(2, 1, 0x7A94D7EC, 2, 0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0xF),
    ti(bid(2, 1, 0x7AD5DEEC, 4, 0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0xF),
    ti(bid(2, 1, 0x7294D7EC, 2, 0, 0), 0x1E, 0xF, 0xA, 0x1E, 0xF, 0xA, 0x19, 0xF),
    ti(bid(2, 1, 0x7294D7EC, 4, 0, 0), 0x1E, 0xF, 0xA, 0x1E, 0xF, 0xA, 0x19, 0xF),
    ti(bid(2, 1, 0x72D5DEEC, 4, 0, 0), 0x1E, 0xF, 0xA, 0x1E, 0xF, 0xA, 0x14, 0xF),
    ti(bid(2, 2, 0x72D5DEEC, 4, 0x72D5DEEC, 4), 0x1E, 0xF, 0xA, 0x1E, 0xF, 0xA, 0x14, 0xF),
    ti(bid(2, 1, 0x72D5DEEC, 8, 0, 0), 0x1E, 0xF, 0xA, 0x1E, 0xF, 0xA, 0x19, 0xF),
    ti(bid(2, 2, 0x72D5DEEC, 8, 0x72D5DEEC, 8), 0x1E, 0xF, 0xA, 0x1E, 0xF, 0xA, 0x19, 0xF),
    ti(bid(2, 1, 0x9A94D7AD, 2, 0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0xF),
    ti(bid(2, 1, 0x9A95DEAD, 4, 0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0xF),
    ti(bid(2, 1, 0x3294E798, 4, 0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 1, 0x3295EE98, 4, 0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 1, 0x3295EE98, 8, 0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 1, 0x3294E798, 2, 0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 1, 0xCB05A82C, 4, 0, 0), 0x14, 0xA, 7, 0x14, 0xA, 7, 0x10, 0xF),
    ti(bid(2, 1, 0x4B04882C, 4, 0, 0), 0x14, 0xA, 7, 0x14, 0xA, 7, 0x10, 0xF),
    ti(bid(2, 1, 0x32956845, 4, 0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
];

static NAND_SMTH_IPOD_TOUCH_4G: nand_smth_struct_t = nand_smth_struct_t { some_array: [0, 0, 0, 5, 5, 5, 5, 0], symmetric_masks: [0x3333, 0xCCCC, 0] };

static NAND_CHIP_INFO_IPAD_1G: [nand_chip_info_t; 9] = [
    chi(0x7294D7EC, 0x1038, 0x80, 0x2000, 0x1B4, 0xC, 0, 8, 1, 0),
    chi(0x72D5DEEC, 0x2070, 0x80, 0x2000, 0x1B4, 0xC, 0, 8, 2, 0),
    chi(0xB614D5AD, 0x1000, 0x80, 0x1000, 0x80, 4, 0, 3, 1, 0),
    chi(0x2594D7AD, 0x2000, 0x80, 0x1000, 0xE0, 0xC, 0, 3, 1, 0),
    chi(0x3294E798, 0x1004, 0x80, 0x2000, 0x1C0, 0x10, 0, 1, 1, 0),
    chi(0x3294D798, 0x1034, 0x80, 0x2000, 0x178, 8, 0, 1, 1, 0),
    chi(0x3295DE98, 0x2068, 0x80, 0x2000, 0x178, 8, 0, 1, 2, 0),
    chi(0x3295EE98, 0x2008, 0x80, 0x2000, 0x1C0, 0x18, 0, 1, 2, 0),
    chi(0x4604682C, 0x1000, 0x100, 0x1000, 0xE0, 0xC, 0, 7, 1, 0),
];

static NAND_BOARD_INFO_IPAD_1G: [nand_board_info_t; 17] = [
    bi(bid(2, 1, 0x7294D7EC, 2, 0, 0), 0x100014),
    bi(bid(2, 2, 0x7294D7EC, 2, 0x7294D7EC, 2), 0x100014),
    bi(bid(2, 2, 0x7294D7EC, 4, 0x7294D7EC, 4), 0x100014),
    bi(bid(2, 2, 0x72D5DEEC, 4, 0x72D5DEEC, 4), 0x100014),
    bi(bid(2, 1, 0x4604682C, 4, 0, 0), 0x120014),
    bi(bid(2, 2, 0x4604682C, 4, 0x4604682C, 4), 0x120014),
    bi(bid(2, 2, 0x4604682C, 2, 0x4604682C, 2), 0x120014),
    bi(bid(2, 2, 0x3294D798, 2, 0x3294D798, 2), 0x150011),
    bi(bid(2, 2, 0x3294D798, 4, 0x3294D798, 4), 0x150011),
    bi(bid(2, 2, 0x3295DE98, 4, 0x3295DE98, 4), 0x150011),
    bi(bid(2, 2, 0x3294E798, 4, 0x3294E798, 4), 0x150011),
    bi(bid(2, 2, 0x3294E798, 2, 0x3294E798, 2), 0x150011),
    bi(bid(2, 2, 0x3295EE98, 4, 0x3295EE98, 4), 0x150011),
    bi(bid(2, 2, 0x2594D7AD, 2, 0x2594D7AD, 2), 0x100014),
    bi(bid(1, 1, 0xB614D5AD, 4, 0, 0), 0x100014),
    bi(bid(2, 1, 0xB614D5AD, 4, 0, 0), 0x100014),
    bi(bid(2, 2, 0xB614D5AD, 4, 0xB614D5AD, 4), 0x100014),
];

static NAND_TIMING_INFO_IPAD_1G: [nand_timing_info_t; 17] = [
    ti(bid(2, 1, 0x7294D7EC, 2, 0, 0), 0x1E, 0xF, 0xA, 0x1E, 0xF, 0xA, 0x19, 0xF),
    ti(bid(2, 2, 0x7294D7EC, 2, 0x7294D7EC, 2), 0x1E, 0xF, 0xA, 0x1E, 0xF, 0xA, 0x19, 0xF),
    ti(bid(2, 2, 0x7294D7EC, 4, 0x7294D7EC, 4), 0x1E, 0xF, 0xA, 0x1E, 0xF, 0xA, 0x19, 0xF),
    ti(bid(2, 2, 0x72D5DEEC, 4, 0x72D5DEEC, 4), 0x1E, 0xF, 0xA, 0x1E, 0xF, 0xA, 0x14, 0xF),
    ti(bid(2, 2, 0x2594D7AD, 2, 0x2594D7AD, 2), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0xF),
    ti(bid(1, 1, 0xB614D5AD, 4, 0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0xF),
    ti(bid(2, 1, 0xB614D5AD, 4, 0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0xF),
    ti(bid(2, 2, 0xB614D5AD, 4, 0xB614D5AD, 4), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0xF),
    ti(bid(2, 2, 0x3294D798, 2, 0x3294D798, 2), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 2, 0x3294D798, 4, 0x3294D798, 4), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 2, 0x3295DE98, 4, 0x3295DE98, 4), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 2, 0x3294E798, 2, 0x3294E798, 2), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 2, 0x3294E798, 4, 0x3294E798, 4), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 2, 0x3295EE98, 4, 0x3295EE98, 4), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 1, 0x4604682C, 4, 0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0xF),
    ti(bid(2, 2, 0x4604682C, 4, 0x4604682C, 4), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0xF),
    ti(bid(2, 2, 0x4604682C, 2, 0x4604682C, 2), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0xF),
];

static NAND_SMTH_IPAD_1G: nand_smth_struct_t = nand_smth_struct_t { some_array: [0, 0, 0, 3, 3, 4, 4, 0], symmetric_masks: [0x3333, 0xCCCC, 0] };

static NAND_CHIP_INFO_ATV_2G: [nand_chip_info_t; 2] = [
    chi(0x7294D7EC, 0x1038, 0x80, 0x2000, 0x1B4, 0xC, 0, 8, 1, 0),
    chi(0x3294E798, 0x1004, 0x80, 0x2000, 0x1C0, 0x10, 0, 1, 1, 0),
];

static NAND_BOARD_INFO_ATV_2G: [nand_board_info_t; 4] = [
    bi(bid(2, 1, 0x7294D7EC, 2, 0, 0), 0x100014),
    bi(bid(2, 2, 0x7294D7EC, 2, 0x7294D7EC, 2), 0x100014),
    bi(bid(2, 1, 0x3294E798, 2, 0, 0), 0x150011),
    bi(bid(2, 2, 0x3294E798, 2, 0x3294E798, 2), 0x150011),
];

static NAND_TIMING_INFO_ATV_2G: [nand_timing_info_t; 4] = [
    ti(bid(2, 1, 0x7294D7EC, 2, 0, 0), 0x1E, 0xF, 0xA, 0x1E, 0xF, 0xA, 0x19, 0xF),
    ti(bid(2, 2, 0x7294D7EC, 2, 0x7294D7EC, 2), 0x1E, 0xF, 0xA, 0x1E, 0xF, 0xA, 0x19, 0xF),
    ti(bid(2, 2, 0x3294E798, 2, 0x3294E798, 2), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
    ti(bid(2, 1, 0x3294E798, 2, 0, 0), 0x19, 0xC, 0xA, 0x19, 0xC, 0xA, 0x14, 0x19),
];

static NAND_SMTH_ATV_2G: nand_smth_struct_t = nand_smth_struct_t { some_array: [0, 0, 0, 3, 3, 3, 4, 0], symmetric_masks: [0x3333, 0xCCCC, 0] };


fn nand_tables() -> (
    &'static [nand_chip_info_t],
    &'static [nand_board_info_t],
    &'static [nand_timing_info_t],
    &'static nand_smth_struct_t,
) {
    match active_device() {
        Device::IPad1G => (
            &NAND_CHIP_INFO_IPAD_1G,
            &NAND_BOARD_INFO_IPAD_1G,
            &NAND_TIMING_INFO_IPAD_1G,
            &NAND_SMTH_IPAD_1G,
        ),
        Device::IPodTouch4G => (
            &NAND_CHIP_INFO_IPOD_TOUCH_4G,
            &NAND_BOARD_INFO_IPOD_TOUCH_4G,
            &NAND_TIMING_INFO_IPOD_TOUCH_4G,
            &NAND_SMTH_IPOD_TOUCH_4G,
        ),
        Device::ATV2G => (
            &NAND_CHIP_INFO_ATV_2G,
            &NAND_BOARD_INFO_ATV_2G,
            &NAND_TIMING_INFO_ATV_2G,
            &NAND_SMTH_ATV_2G,
        ),
        _ => (
            &NAND_CHIP_INFO_IPHONE_4,
            &NAND_BOARD_INFO_IPHONE_4,
            &NAND_TIMING_INFO_IPHONE_4,
            &NAND_SMTH_IPHONE_4,
        ),
    }
}

static NAND_SOME_ARRAY: [u32; 3] = [0xC, 0xA, 0];

fn compare_board_ids(_a: *const nand_board_id_t, _b: *const nand_board_id_t) -> bool {
    unsafe {
        let mut ab = [0u8; 20]; let mut bb = [0u8; 20];
        core::ptr::copy_nonoverlapping(_a as *const u8, ab.as_mut_ptr(), 20);
        core::ptr::copy_nonoverlapping(_b as *const u8, bb.as_mut_ptr(), 20);
        ab == bb
    }
}

fn count_bits(mut _val: u32) -> i32 {
    let mut ret = 0;
    while _val > 0 {
        if _val & 1 != 0 { ret += 1; }
        _val >>= 1;
    }
    ret
}

pub fn sub_5FF174A0(_state: *mut H2fmiState) {
    util::buffer_printf("Hello.\r\n");
}

pub fn h2fmi_irq_handler_0(_fmi: *mut H2fmiStruct) {
    util::buffer_printf("h2fmi_irq_handler_0: This is also doing more. But I'm too lazy. Just return.\n");
}

pub fn h2fmi_irq_handler_1(_fmi: *mut H2fmiStruct) {
    util::system_panic("h2fmi_irq_handler_1: This is doing more. Needs to be investigated.\n");
}

pub fn h2fmi_irq_handler_2(_fmi: *mut H2fmiStruct) {
    util::system_panic("h2fmi_irq_handler_2: The panic only function. Weird!\n");
}

type H2FMIInterruptServiceRoutine = fn(*mut H2fmiStruct);
static h2fmi_irq_handler: [H2FMIInterruptServiceRoutine; 3] = [
    h2fmi_irq_handler_0, h2fmi_irq_handler_1, h2fmi_irq_handler_2,
];

fn h2fmiIRQHandler(token: u32) {
    let _fmi = token as usize as *mut H2fmiStruct;
    unsafe {
        if (*_fmi).current_mode > 2 {
            util::system_panic("h2fmiIRQHandler: omgwtfbbq!\n");
        }
        h2fmi_irq_handler[(*_fmi).current_mode as usize](_fmi);
    }
}

pub fn sub_5FF17160(_struct: *mut u32, a2: i32, a3: i32) {
    unsafe {
        let addr = _struct as usize as u32;
        *_struct.add(3) = addr.wrapping_add(8);
        *_struct.add(2) = addr.wrapping_add(8);
        *_struct.add(0) = a3 as u32;
        *_struct.add(1) = a2 as u32;
    }
}

unsafe fn h2fmi_wait_for_done(_fmi: *mut H2fmiStruct, _reg: u32, _mask: u32, _val: u32) -> i32 {
    let start_time = timer_get_system_microtime();
    while (fmi_read_abs(_reg) & _mask) != _val {
        tasks::task_yield();
        if has_elapsed(start_time, 10000) != 0 {
            util::buffer_printf(&format!("h2fmi: timeout on 0x{:08x} failed.\n", _reg));
            return -1;
        }
    }
    fmi_write_abs(_reg & !0x3, _val);
    0
}

unsafe fn h2fmi_wait_dma_task_pending(_fmi: *mut H2fmiStruct) -> i32 {
    let start_time = timer_get_system_microtime();
    while (fmi_read(_fmi, OFF_UNKREG16) & 0x18) == 0 {
        tasks::task_yield();
        if has_elapsed(start_time, 10000) != 0 {
            util::buffer_printf("h2fmi: timeout on DMA failed.\n");
            return -1;
        }
    }
    0
}

unsafe fn h2fmi_device_reset(_fmi: *mut H2fmiStruct) {
    clock_gate_reset((*_fmi).clock_gate);
    fmi_write(_fmi, OFF_UNK4, 6);
    fmi_write(_fmi, OFF_UNKREG2, 1);
    fmi_write(_fmi, OFF_UNKREG1, (*_fmi).timing_register_cache_408);
}

unsafe fn h2fmi_enable_chip(_fmi: *mut H2fmiStruct, _chip: u8) {
    let chip_fmi = if (_chip >> 3) != 0 { core::ptr::addr_of_mut!(FMI1) } else { core::ptr::addr_of_mut!(FMI0) };
    if (*_fmi).bus_num == 0 && ((*_fmi).bitmap as u16 & 0xFF00) != 0 {
        let fmi = if (*chip_fmi).bus_num == 0 { core::ptr::addr_of_mut!(FMI1) } else { core::ptr::addr_of_mut!(FMI0) };
        fmi_write(fmi, OFF_CHIP_MASK, 0);
    }
    fmi_write(chip_fmi, OFF_CHIP_MASK, 1u32 << (_chip % 8));
}

unsafe fn h2fmi_disable_chip(_chip: u8) {
    let fmi = if (_chip >> 3) != 0 { core::ptr::addr_of_mut!(FMI1) } else { core::ptr::addr_of_mut!(FMI0) };
    let v = fmi_read(fmi, OFF_CHIP_MASK);
    fmi_write(fmi, OFF_CHIP_MASK, v & !(1u32 << (_chip % 8)));
}

unsafe fn h2fmi_set_address_inner(_fmi: *mut H2fmiStruct, _addr: u32) {
    fmi_write(_fmi, OFF_UNK41C, (_addr >> 16) & 0xFF);
    fmi_write(_fmi, OFF_UNKREG9, ((_addr & 0xFF) << 16) | ((_addr >> 8) << 24));
    fmi_write(_fmi, OFF_UNKREG10, 4);
}

unsafe fn h2fmi_pio_write_sector(_fmi: *mut H2fmiStruct, _ptr: *const u8, _amt: i32) -> i32 {
    if h2fmi_wait_dma_task_pending(_fmi) != 0 { return -1; }
    let ptr = _ptr as *const u32;
    let n = _amt / core::mem::size_of::<u32>() as i32;
    let mut i = 0;
    while i < n {
        fmi_write(_fmi, OFF_DATA, ptr.add(i as usize).read_unaligned());
        i += 1;
    }
    0
}

unsafe fn h2fmi_set_address_pio_write(_fmi: *mut H2fmiStruct, page: u32) {
    h2fmi_set_address_inner(_fmi, page);
    let ws = (*_fmi).write_setting;
    if (*_fmi).num_pages != 0 && (ws == 1 || ws == 5) {
        if ((*_fmi).current_page_index & 1) != 0 {
            fmi_write(_fmi, OFF_UNKREG4, 0x81);
        } else {
            fmi_write(_fmi, OFF_UNKREG4, 0x80);
        }
    } else {
        fmi_write(_fmi, OFF_UNKREG4, 0x80);
    }
    fmi_write(_fmi, OFF_UNKREG5, 0x9);
    let mut guard = 0u32;
    while (fmi_read(_fmi, OFF_UNKREG6) & 0x9) != 0x9 {
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 64 { break; }
    }
    fmi_write(_fmi, OFF_UNKREG6, 0x9);
}

unsafe fn h2fmi_set_pio_write(_fmi: *mut H2fmiStruct) {
    if (*_fmi).num_pages != 0 {
        match (*_fmi).write_setting {
            1 | 2 | 3 | 5 => {
                if ((*_fmi).current_page_index & 1) != 0 {
                    fmi_write(_fmi, OFF_UNKREG4, 0x10u32 << (1 << 3));
                } else {
                    fmi_write(_fmi, OFF_UNKREG4, 0x11u32 << (1 << 3));
                }
            }
            _ => fmi_write(_fmi, OFF_UNKREG4, 0x10u32 << (1 << 3)),
        }
    } else {
        fmi_write(_fmi, OFF_UNKREG4, 0x10u32 << (1 << 3));
    }
}

unsafe fn h2fmi_rw_bootpage_ready(_fmi: *mut H2fmiStruct) {
    fmi_write(_fmi, OFF_PAGE_SIZE, 0xF0);
    fmi_write(_fmi, OFF_UNKREG15, 0x20001);
}

unsafe fn h2fmi_tx_wait_page_done(_fmi: *mut H2fmiStruct) -> i32 {
    tasks::task_sleep(2000);
    if ((*_fmi).field_48 & 2) == 0 {
        util::buffer_printf("h2fmi_tx_wait_page_done: fail !!\r\n");
        return -1;
    }
    0
}

unsafe fn h2fmi_inner_function(_fmi: *mut H2fmiStruct, _a: u8, _b: u8) {
    let v = fmi_read(_fmi, OFF_UNKREG1) & !0x100000;
    fmi_write(_fmi, OFF_UNKREG1, v);
    fmi_write(_fmi, OFF_UNK44C, (_a as u32) | ((_b as u32) << 8));
    let val;
    if (*_fmi).state.state == H2FMI_STATE_WRITE {
        if (*_fmi).write_setting == 4 {
            val = if ((*_fmi).current_page_index & 1) != 0 { 0xF2 } else { 0xF1 };
        } else if (*_fmi).write_setting == 5 {
            val = if ((*_fmi).current_page_index & 2) != 0 { 0xF2 } else { 0xF1 };
        } else if (*_fmi).write_setting == 2 {
            val = 0x71;
        } else {
            val = 0x70;
        }
    } else {
        val = 0x70;
    }
    fmi_write(_fmi, OFF_UNKREG4, val);
    fmi_write(_fmi, OFF_UNKREG5, 1);
    let mut guard = 0u32;
    while (fmi_read(_fmi, OFF_UNKREG6) & 1) == 0 {
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 64 { break; }
    }
    fmi_write(_fmi, OFF_UNKREG6, 1);
    h2fmi_hw_reg_int_init(_fmi);
    fmi_write(_fmi, OFF_UNKREG8, 0);
    fmi_write(_fmi, OFF_UNKREG5, 0x50);
}

unsafe fn h2fmi_wait_status(_fmi: *mut H2fmiStruct, a1: u32, a2: u32, status: *mut u32) -> i32 {
    h2fmi_inner_function(_fmi, a1 as u8, a2 as u8);
    fmi_write(_fmi, OFF_UNK440, 0x20);
    fmi_write(_fmi, OFF_UNK10, 0x100);
    tasks::task_sleep(2000);
    if !status.is_null() {
        *status = fmi_read(_fmi, OFF_UNK448) as u8 as u32;
    }
    fmi_write(_fmi, OFF_UNKREG5, 0);
    1
}

unsafe fn h2fmi_tx_pio_ready(_fmi: *mut H2fmiStruct) {
    fmi_write(_fmi, OFF_UNKREG5, 2);
    let mut guard = 0u32;
    while (fmi_read(_fmi, OFF_UNKREG6) & 0x2) != 0x2 {
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 64 { break; }
    }
    fmi_write(_fmi, OFF_UNKREG6, 2);
}

unsafe fn h2fmi_tx_bootpage_pio(_fmi: *mut H2fmiStruct, chip: u16, page: u32, buffer: *mut u8) -> i32 {
    let reg_value = fmi_read(_fmi, OFF_UNKREG1);
    h2fmi_enable_chip(_fmi, chip as u8);
    fmi_write(_fmi, OFF_UNKREG1, reg_value | 0x200000);
    h2fmi_set_address_pio_write(_fmi, page);
    h2fmi_set_pio_write(_fmi);
    h2fmi_rw_bootpage_ready(_fmi);
    let mut buf = buffer;
    let mut num_raw_blob = 0;
    while num_raw_blob != 3 {
        fmi_write(_fmi, OFF_UNK10, 2);
        fmi_write(_fmi, OFF_UNK4, 5);
        h2fmi_pio_write_sector(_fmi, buf, 0x200);
        buf = buf.add(0x200);
        if h2fmi_tx_wait_page_done(_fmi) != 0 {
            util::buffer_printf("h2fmi_tx_wait_page_done: fail !!\r\n");
            return ETIMEDOUT as i32;
        }
        num_raw_blob += 1;
    }
    h2fmi_tx_pio_ready(_fmi);
    let mut status: u32 = 0;
    if h2fmi_wait_status(_fmi, 0x40, 0x40, &mut status) != 0 {
        return 0x8000001Du32 as i32;
    } else {
        fmi_write(_fmi, OFF_UNK10, 0);
        fmi_write(_fmi, OFF_UNKREG1, reg_value);
        h2fmi_disable_chip(chip as u8);
        h2fmi_device_reset(_fmi);
        if (status & 1) != 0 { return 0x80200000u32 as i32; }
        return 0;
    }
}

pub unsafe fn h2fmi_write_bootpage(_ce: u16, page: u32, buffer: *mut u8) -> u32 {
    let bus = H2FMI_MAP.get(_ce as usize).map(|e| e.bus).unwrap_or(0xFFFFFFFF);
    let chip = H2FMI_MAP.get(_ce as usize).map(|e| e.chip).unwrap_or(0);
    if bus as usize >= H2FMI_BUS_COUNT { return 0x80000001; }
    let fmi = if bus == 0 { core::ptr::addr_of_mut!(FMI0) } else { core::ptr::addr_of_mut!(FMI1) };
    data_cache_operation(1, buffer as usize as u32, 0x600);
    let result = h2fmi_tx_bootpage_pio(fmi, chip, page, buffer);
    if result != 0 {
        if (result as u32) != 0x80200000 { return 0x80000001; }
        util::buffer_printf("H2fmiwritebootpage fail!! \r\n");
        return 0x80000005;
    }
    0
}


unsafe fn h2fmi_pio_read_sector(_fmi: *mut H2fmiStruct, _dest: *mut u8, _amt: i32) -> i32 {
    if h2fmi_wait_dma_task_pending(_fmi) != 0 { return -1; }
    let dest = _dest as *mut u32;
    let n = (_amt + core::mem::size_of::<u32>() as i32 - 1) / core::mem::size_of::<u32>() as i32;
    let mut i = 0;
    while i < n {
        dest.add(i as usize).write_unaligned(fmi_read(_fmi, OFF_DATA));
        i += 1;
    }
    0
}

unsafe fn h2fmi_disable_bus(_fmi: *mut H2fmiStruct) {
    fmi_write(_fmi, OFF_CHIP_MASK, 0);
}

unsafe fn h2fmi_init_bus(_fmi: *mut H2fmiStruct) -> i32 {
    clock_gate_switch((*_fmi).clock_gate, ON);
    clock_gate_switch((*_fmi).clock_gate + 1, ON);
    (*_fmi).timing_register_cache_408 = 0xFFFF;
    fmi_write(_fmi, OFF_UNKREG1, (*_fmi).timing_register_cache_408);
    (*_fmi).field_1A0 = 0xFF;
    h2fmi_device_reset(_fmi);
    0
}

unsafe fn h2fmi_nand_reset(_fmi: *mut H2fmiStruct, _chip: u8) -> i32 {
    h2fmi_enable_chip(_fmi, _chip);
    fmi_write(_fmi, OFF_UNKREG4, 0xFF);
    fmi_write(_fmi, OFF_UNKREG5, 1);
    let ret = h2fmi_wait_for_done(_fmi, fmi_addr(_fmi, OFF_UNKREG6), 1, 1);
    h2fmi_disable_chip(_chip);
    ret
}

unsafe fn h2fmi_nand_reset_all(_fmi: *mut H2fmiStruct) -> i32 {
    let mut i = 0u8;
    while i < H2FMI_CHIP_COUNT as u8 {
        let ret = h2fmi_nand_reset(_fmi, i);
        if ret != 0 { return ret; }
        i = i.wrapping_add(1);
    }
    tasks::task_sleep(50);
    0
}

unsafe fn h2fmi_read_chipid(_fmi: *mut H2fmiStruct, _chip: u8, _buffer: *mut u8, _unk: u8) -> i32 {
    h2fmi_enable_chip(_fmi, _chip);
    fmi_write(_fmi, OFF_UNKREG4, 0x90);
    fmi_write(_fmi, OFF_UNKREG9, _unk as u32);
    fmi_write(_fmi, OFF_UNKREG10, 0);
    fmi_write(_fmi, OFF_UNKREG5, 9);
    let mut ret = h2fmi_wait_for_done(_fmi, fmi_addr(_fmi, OFF_UNKREG6), 9, 9);
    if ret == 0 {
        fmi_write(_fmi, OFF_UNKREG15, 0x801);
        fmi_write(_fmi, OFF_UNK4, 3);
        ret = h2fmi_wait_for_done(_fmi, fmi_addr(_fmi, OFF_UNKC), 2, 2);
        if ret == 0 {
            h2fmi_pio_read_sector(_fmi, _buffer, H2FMI_CHIPID_LENGTH as i32);
        }
        h2fmi_init_bus(_fmi);
    }
    h2fmi_disable_chip(_chip);
    ret
}

unsafe fn h2fmi_check_chipid(_fmi: *mut H2fmiStruct, _id: *mut u8, _base: *const u8, _unk: i32) -> i32 {
    let mut ptr = _id;
    (*_fmi).num_chips = 0;
    (*_fmi).bitmap = 0;
    let mut i = 0u8;
    while i < H2FMI_CHIP_COUNT as u8 {
        let mut matches = true;
        for k in 0..6 { if *ptr.add(k) != *_base.add(k) { matches = false; break; } }
        if matches {
            util::buffer_printf(&format!(
                "fmi: Found chip ID {:02x} {:02x} {:02x} {:02x} {:02x} {:02x} on fmi{}:ce{}.\n",
                *ptr.add(0), *ptr.add(1), *ptr.add(2), *ptr.add(3), *ptr.add(4), *ptr.add(5),
                (*_fmi).bus_num, i));
            (*_fmi).bitmap |= 1u32 << i;
            (*_fmi).num_chips += 1;
        } else {
            let all_ff = (0..6).all(|k| *ptr.add(k) == 0xff);
            let all_00 = (0..6).all(|k| *ptr.add(k) == 0);
            if !all_ff && !all_00 {
                util::buffer_printf(&format!(
                    "fmi: Ignoring mismatched chip with ID {:02x} {:02x} {:02x} {:02x} {:02x} {:02x} on fmi{}:ce{}.\n",
                    *ptr.add(0), *ptr.add(1), *ptr.add(2), *ptr.add(3), *ptr.add(4), *ptr.add(5),
                    (*_fmi).bus_num, i));
            }
        }
        ptr = ptr.add(H2FMI_CHIPID_LENGTH_USIZE);
        i = i.wrapping_add(1);
    }
    0
}

unsafe fn h2fmi_reset_and_read_chipids(_fmi: *mut H2fmiStruct, _buffer: *mut u8, _unk: u8) -> i32 {
    let mut buffer = _buffer;
    (*_fmi).num_chips = 0;
    (*_fmi).bitmap = 0;
    let mut ret = h2fmi_nand_reset_all(_fmi);
    if ret != 0 { return ret; }
    let mut i = 0u8;
    while i < H2FMI_CHIP_COUNT as u8 {
        ret = h2fmi_read_chipid(_fmi, i, buffer, _unk);
        if ret != 0 { return ret; }
        buffer = buffer.add(H2FMI_CHIPID_LENGTH_USIZE);
        i = i.wrapping_add(1);
    }
    ret
}

unsafe fn h2fmi_nand_find_info(_id: *const u8, _busses: *const *mut H2fmiStruct, _count: i32) -> Option<Box<nand_info_t>> {
    let (chip_infos, board_infos, timing_infos, nand_smth) = nand_tables();
    let mut chip_id = [0u8; H2FMI_CHIPID_LENGTH_USIZE];
    let mut bitmap = 0u32;
    let mut found = 0i32;
    let mut board_id: nand_board_id_t = core::mem::zeroed();
    let bp = core::ptr::addr_of_mut!(board_id) as *mut u8;
    *bp.add(0) = _count as u8;

    let mut i;
    for i in 0..H2FMI_CHIP_COUNT_USIZE {
        if !(*_busses.add(i)).is_null() {
            let src = _id.add(i * H2FMI_CHIPID_LENGTH_USIZE);
            if found > 0 {
                let mut same = true;
                for k in 0..4 { if chip_id[k] != *src.add(k) { same = false; break; } }
                if !same {
                    let mut b = [0u8; 6];
                    for k in 0..6 { b[k] = *src.add(k); }
                    util::buffer_printf("fmi: ChipIDs do not match.\n");
                    util::buffer_printf(&format!("fmi: {:02x} {:02x} {:02x} {:02x} {:02x} {:02x}\n",
                        chip_id[0], chip_id[1], chip_id[2], chip_id[3], chip_id[4], chip_id[5]));
                    util::buffer_printf(&format!("fmi: {:02x} {:02x} {:02x} {:02x} {:02x} {:02x}\n",
                        b[0], b[1], b[2], b[3], b[4], b[5]));
                    return None;
                }
            } else {
                for k in 0..H2FMI_CHIPID_LENGTH_USIZE { chip_id[k] = *src.add(k); }
            }
            found += 1;
            bitmap |= 1u32 << i;
        }
    }

    i = 0;
    let mut mask = nand_smth.symmetric_masks[0];
    let bit_count = count_bits(bitmap & mask);
    while mask != 0 {
        let bits = bitmap & mask;
        if bits != 0 {
            if count_bits(bits) != bit_count {
                util::buffer_printf("fmi: Chip IDs not symmetric.\n");
                return None;
            }
            *bp.add(1) = (*bp.add(1)).wrapping_add(1);
        }
        i += 1;
        mask = if i < nand_smth.symmetric_masks.len() { nand_smth.symmetric_masks[i] } else { 0 };
    }

    let mut info = Box::new(nand_info_t {
        chip_info: core::ptr::null(), board_info: core::ptr::null(),
        timing_info: core::ptr::null(), some_mask: nand_smth as *const nand_smth_struct_t,
        some_array: NAND_SOME_ARRAY.as_ptr(),
    });

    for ci in chip_infos.iter() {
        let mut idb = [0u8; 4];
        core::ptr::copy_nonoverlapping(ci as *const nand_chip_info_t as *const u8, idb.as_mut_ptr(), 4);
        if chip_id[..4] == idb { info.chip_info = ci as *const nand_chip_info_t; }
    }
    if info.chip_info.is_null() {
        util::buffer_printf("fmi: Unsupported chip.\n");
        return None;
    }

    let num_sym = *bp.add(1);
    let mut chip_id_ptr = bp.add(2);
    let mut unk_ptr = bp.add(10);
    for _ in 0..num_sym {
        for k in 0..4 { *chip_id_ptr.add(k) = chip_id[k]; }
        *unk_ptr = (found / num_sym as i32) as u8;
        chip_id_ptr = chip_id_ptr.add(9);
        unk_ptr = unk_ptr.add(9);
    }

    let nb = *bp.add(0) as u32;
    let ns = *bp.add(1) as u32;
    let c1id = core::ptr::read_unaligned(bp.add(2) as *const u32);
    let c1u1 = core::ptr::read_unaligned(bp.add(6) as *const u32);
    let u3 = *bp.add(10) as u32;
    let c2id = core::ptr::read_unaligned(bp.add(11) as *const u32);
    let c2u1 = core::ptr::read_unaligned(bp.add(15) as *const u32);
    let u4 = *bp.add(19) as u32;
    util::buffer_printf(&format!(
        "fmi: NAND board ID: ({}, {}, 0x{:x}, 0x{:x}, {}, 0x{:x}, 0x{:x}, {}).\n",
        nb, ns, c1id, c1u1, u3, c2id, c2u1, u4));

    for bi in board_infos.iter() {
        if compare_board_ids(bp as *const nand_board_id_t, bi as *const nand_board_info_t as *const nand_board_id_t) {
            info.board_info = bi as *const nand_board_info_t;
        }
    }
    if info.board_info.is_null() {
        util::buffer_printf("fmi: No support for board.\n");
        return None;
    }
    for tii in timing_infos.iter() {
        if compare_board_ids(bp as *const nand_board_id_t, tii as *const nand_timing_info_t as *const nand_board_id_t) {
            info.timing_info = tii as *const nand_timing_info_t;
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
        if !task.is_null() { tasks::task_wake(&mut *task); }
        drop(Box::from_raw(list));
        list = next;
    }
    (*_dma).head = null_mut();
    (*_dma).tail = null_mut();
    leave_critical_section();
}

fn h2fmi_dma_handler(_channel: i32) {
    if _channel < 0 || _channel >= 28 { return; }
    unsafe {
        let base = core::ptr::addr_of_mut!(H2FMI_DMA_STATE) as *mut H2fmiDmaState;
        h2fmi_handle_dma(base.add(_channel as usize));
    }
}

unsafe fn h2fmi_dma_execute_async(_dir: u32, _channel: u32, _segmentsInfo: *mut DMASegmentInfo,
    _reg: u32, _size: u32, _wordSize: u32, _blockSize: u32, _aes: *mut DmaAes) {
    if _channel >= 28 { return; }
    let base = core::ptr::addr_of_mut!(H2FMI_DMA_STATE) as *mut H2fmiDmaState;
    if H2FMI_DMA_STATE_INITIALIZED == 0 {
        H2FMI_DMA_STATE_INITIALIZED = 1;
        for i in 0..28 { h2fmi_init_dma_event(base.add(i), 1, 0); }
    }
    if (*base.add(_channel as usize)).signalled != 0 {
        util::buffer_printf(&format!("fmi: Tried to start DMA transaction on busy channel {}.\r\n", _channel));
        return;
    }
    dma_set_aes(_channel as i32, _aes);
    let dma_err = dma_init_channel(_dir as u8, _channel, _segmentsInfo, _reg, _size,
        _wordSize, _blockSize, Some(h2fmi_dma_handler)) as u32;
    if dma_err != 0 {
        util::buffer_printf(&format!("fmi: Failed to setup DMA transfer, failed with code 0x{:08x}.\r\n", dma_err));
    }
}

unsafe fn h2fmi_dma_wait(_channel: u32, _timeout: u32) -> i32 {
    if _channel >= 28 { return 1; }
    let base = core::ptr::addr_of_mut!(H2FMI_DMA_STATE) as *mut H2fmiDmaState;
    let dma = base.add(_channel as usize);
    let mut ret = 0i32;
    if (*dma).signalled != 0 { return 0; }
    if cfg!(not(target_arch = "arm")) { return 1; }
    enter_critical_section();
    let task = Box::into_raw(Box::new(H2fmiDmaTask { task: tasks::current_running(), next: null_mut() }));
    if (*dma).head.is_null() { (*dma).head = task; } else { (*(*dma).tail).next = task; }
    (*dma).tail = task;
    if _timeout != 0 {
        ret = if tasks::task_wait_timeout(_timeout as i32) == 1 { 0 } else { 1 };
    } else {
        tasks::task_wait();
    }
    leave_critical_section();
    ret
}

unsafe fn h2fmi_dma_cancel(_channel: u32) {
    if _channel >= 28 { return; }
    dma_cancel(_channel as i32);
    let base = core::ptr::addr_of_mut!(H2FMI_DMA_STATE) as *mut H2fmiDmaState;
    h2fmi_init_dma_event(base.add(_channel as usize), 1, 0);
}


unsafe fn h2fmi_store_810(_fmi: *mut H2fmiStruct) { fmi_write(_fmi, OFF_UNK810, 0x1A8); }

unsafe fn h2fmi_set_address(_fmi: *mut H2fmiStruct, _addr: u32) {
    h2fmi_set_address_inner(_fmi, _addr);
    fmi_write(_fmi, OFF_UNKREG4, 0x3000);
    fmi_write(_fmi, OFF_UNKREG5, 0xB);
    let mut guard = 0u32;
    while (fmi_read(_fmi, OFF_UNKREG6) & 0xB) != 0xB {
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 64 { break; }
    }
    fmi_write(_fmi, OFF_UNKREG6, 0xB);
}

unsafe fn h2fmi_enable_and_set_address(_fmi: *mut H2fmiStruct, _bank: u16, _chips: *mut u16, _addrs: *mut u32) {
    let chip = *_chips.add(_bank as usize);
    h2fmi_enable_chip(_fmi, chip as u8);
    h2fmi_set_address(_fmi, *_addrs.add(_bank as usize));
    (*_fmi).field_80 = chip as u32;
    (*_fmi).pages_done = (*_fmi).pages_done.wrapping_add(1);
}

unsafe fn h2fmi_store_80c_810(_fmi: *mut H2fmiStruct) {
    fmi_write(_fmi, OFF_UNK80C, 1);
    h2fmi_store_810(_fmi);
}

unsafe fn h2fmi_hw_reg_int_init(_fmi: *mut H2fmiStruct) {
    fmi_write(_fmi, OFF_UNK440, 0);
    fmi_write(_fmi, OFF_UNK10, 0);
    fmi_write(_fmi, OFF_UNKREG6, 0x31FFFF);
    fmi_write(_fmi, OFF_UNKC, 0xF);
}

pub unsafe fn nand_device_set_interrupt(_fmi: *mut H2fmiStruct) {
    sub_5FF17160((_fmi as *mut u32).add(0x1B), 1, 0);
    (*_fmi).fmi_state = 0;
    h2fmi_hw_reg_int_init(_fmi);
    interrupt_set_int_type((*_fmi).interrupt as i32, 0);
    interrupt_install((*_fmi).interrupt as i32, h2fmiIRQHandler, _fmi as usize as u32);
    interrupt_enable((*_fmi).interrupt as i32);
    sub_5FF17160((_fmi as *mut u32).add(0x5B), 1, 0);
    fmi_write(_fmi, OFF_UNKREG3, 0);
}

unsafe fn h2fmi_read_complete_handler(_fmi: *mut H2fmiStruct) -> u32 {
    h2fmi_hw_reg_int_init(_fmi);
    h2fmi_disable_bus(_fmi);
    0
}

unsafe fn h2fmi_set_ecc_bits(_fmi: *mut H2fmiStruct, _a: u32) {
    fmi_write(_fmi, OFF_PAGE_SIZE, (*_fmi).page_size);
    fmi_write(_fmi, OFF_UNKREG15, (*_fmi).unk40);
    fmi_write(_fmi, OFF_ECC_BITS, ((_a & 0x1F) << 8) | 0x20000);
}

unsafe fn h2fmi_function_1(_fmi: *mut H2fmiStruct, _val: u32, _var: *mut u8,
                           _meta_ptr: *mut u8, _meta_len: u32) -> u32 {
    let mut num_empty = 0u32;
    let mut num_failed = 0u32;
    if !_var.is_null() { *_var = ((_val >> 16) & 0x1F) as u8; }
    let mut i = 0u32;
    while i != _meta_len {
        let status = fmi_read(_fmi, OFF_UNK80C);
        let val: u8;
        if (status & 2) != 0 { val = 0xFE; num_empty = (num_empty + 1) % 256; }
        else if (status & 4) != 0 { val = 0xFF; num_failed = (num_failed + 1) % 256; }
        else if (status & 1) != 0 { val = 0xFF; }
        else { val = ((status >> 16) & 0x1F) as u8; }
        if !_meta_ptr.is_null() { *_meta_ptr.add(i as usize) = val; }
        i += 1;
    }
    fmi_write(_fmi, OFF_UNK4, fmi_read(_fmi, OFF_UNK4) & !(1 << 7));
    if num_empty == _meta_len { return 2; }
    if num_failed == _meta_len { return 0x80000025; }
    if (_val & 8) != 0 { return ENAND_ECC; }
    1
}

unsafe fn h2fmi_some_mysterious_function(_fmi: *mut H2fmiStruct, _val: u32) {
    let mut var_10: u8 = 0;
    let ret = h2fmi_function_1(_fmi, _val, &mut var_10,
        (*_fmi).ecc_ptr, (*_fmi).bbt_format);
    let mut set_field = true;
    if ret == ENAND_ECC { (*_fmi).num_pages_ecc_failed += 1; }
    else if ret == 0x80000025 { (*_fmi).num_pages_failed += 1; }
    else if ret == 2 { (*_fmi).num_pages_empty += 1; }
    else { set_field = false; }
    if set_field && (*_fmi).field_170 == 0xFFFFFFFF {
        let idx = (*_fmi).current_page_index.wrapping_sub(1) as usize;
        (*_fmi).field_170 = *(*_fmi).chips.add(idx) as u32;
    }
    if !(*_fmi).page_ecc_output.is_null() {
        let idx = (*_fmi).current_page_index.wrapping_sub(1) as usize;
        *(*_fmi).page_ecc_output.add(idx) = var_10;
    }
    if !(*_fmi).ecc_ptr.is_null() {
        (*_fmi).ecc_ptr = (*_fmi).ecc_ptr.add((*_fmi).bbt_format as usize);
    }
}

unsafe fn h2fmi_function_2(_fmi: *mut H2fmiStruct) -> u32 {
    if (fmi_read(_fmi, OFF_UNKC) & 0x100) != 0 {
        2
    } else {
        let mut val: u8 = 0;
        if timer_get_system_microtime().wrapping_sub((*_fmi).last_action_time) > (*_fmi).time_interval {
            val = 1;
        }
        (val ^ 1) as u32
    }
}

unsafe fn h2fmi_another_function(_fmi: *mut H2fmiStruct) {
    h2fmi_inner_function(_fmi, 0x40, 0x40);
    fmi_write(_fmi, OFF_UNK440, 0x20);
    fmi_write(_fmi, OFF_UNK10, 0x100);
}

unsafe fn h2fmi_rw_large_page(_fmi: *mut H2fmiStruct) {
    let dir = if (*_fmi).state.state == H2FMI_STATE_READ { 2 } else { 1 };
    h2fmi_dma_execute_async(dir, (*_fmi).dma0, (*_fmi).data_segments,
        fmi_addr(_fmi, OFF_DATA), (*_fmi).bytes_per_page.wrapping_mul((*_fmi).num_pages),
        4, 8, (*_fmi).aes_info);
    h2fmi_dma_execute_async(dir, (*_fmi).dma1, (*_fmi).meta_segments,
        fmi_addr(_fmi, OFF_UNK18), (*_fmi).num_pages.wrapping_mul((*_fmi).ecc_bytes),
        1, 1, null_mut());
}

unsafe fn h2fmi_read_state_2_handler(_fmi: *mut H2fmiStruct) -> u32 {
    let val = h2fmi_function_2(_fmi);
    if val == 0 {
        fmi_write(_fmi, OFF_UNKREG5, 0);
        h2fmi_disable_bus(_fmi);
        (*_fmi).current_status = 0x8000001D;
        (*_fmi).failure_details.overall_status = 0x8000001D;
        (*_fmi).state.read_state = H2FMI_READ_DONE;
        return h2fmi_read_complete_handler(_fmi);
    } else if val != 1 {
        h2fmi_hw_reg_int_init(_fmi);
        fmi_write(_fmi, OFF_UNKREG4, 0);
        fmi_write(_fmi, OFF_UNKREG5, 1);
        let mut guard = 0u32;
        while (fmi_read(_fmi, OFF_UNKREG6) & 1) == 0 {
            guard += 1;
            if cfg!(not(target_arch = "arm")) && guard > 64 { break; }
        }
        fmi_write(_fmi, OFF_UNKREG6, 1);
        (*_fmi).state.read_state = H2FMI_READ_3;
        fmi_write(_fmi, OFF_UNK10, 2);
        if (*_fmi).current_page_index == 0 {
            fmi_write(_fmi, OFF_UNK4, 3);
            h2fmi_rw_large_page(_fmi);
            (*_fmi).last_action_time = timer_get_system_microtime();
        } else {
            fmi_write(_fmi, OFF_UNK4, 0x82);
            fmi_write(_fmi, OFF_UNK4, 3);
            (*_fmi).last_action_time = timer_get_system_microtime();
            let reg = fmi_read(_fmi, OFF_UNK810);
            fmi_write(_fmi, OFF_UNK810, reg);
            h2fmi_some_mysterious_function(_fmi, reg);
        }
    }
    0
}

unsafe fn h2fmi_read_state_4_handler(_fmi: *mut H2fmiStruct) -> u32 {
    if (fmi_read(_fmi, OFF_UNK8) & 4) != 0 {
        if timer_get_system_microtime().wrapping_sub((*_fmi).last_action_time) > (*_fmi).stage_time_interval {
            (*_fmi).current_status = 0;
            (*_fmi).failure_details.overall_status = 0x8000001F;
        } else {
            return 0;
        }
    } else {
        if (*_fmi).current_page_index >= (*_fmi).num_pages {
            let val = fmi_read(_fmi, OFF_UNK810);
            fmi_write(_fmi, OFF_UNK810, val);
            h2fmi_some_mysterious_function(_fmi, val);
        } else {
            h2fmi_another_function(_fmi);
            (*_fmi).last_action_time = timer_get_system_microtime();
            (*_fmi).state.read_state = H2FMI_READ_2;
            return h2fmi_read_state_2_handler(_fmi);
        }
    }
    (*_fmi).state.read_state = H2FMI_READ_DONE;
    h2fmi_read_complete_handler(_fmi)
}

unsafe fn h2fmi_read_state_1_handler(_fmi: *mut H2fmiStruct) -> u32 {
    let mut r5: u32;
    if (*_fmi).needs_address_set == 0 {
        r5 = if (*_fmi).current_page_index >= (*_fmi).num_pages { 0 } else { 1 };
    } else {
        (*_fmi).needs_address_set = 0;
        r5 = 0;
        h2fmi_enable_and_set_address(_fmi, (*_fmi).current_page_index as u16,
            (*_fmi).chips, (*_fmi).pages);
    }
    if (*_fmi).current_page_index + 1 < (*_fmi).num_pages {
        let idx = ((*_fmi).current_page_index + 1) as usize;
        let next_chip = *(*_fmi).chips.add(idx);
        if next_chip == (*_fmi).current_chip {
            (*_fmi).needs_address_set = 1;
        } else {
            (*_fmi).needs_address_set = 0;
            h2fmi_enable_and_set_address(_fmi, (*_fmi).current_page_index as u16,
                (*_fmi).chips, (*_fmi).pages);
            r5 = 1;
        }
        (*_fmi).current_chip = next_chip;
    }
    if r5 != 0 {
        let cur = *(*_fmi).chips.add((*_fmi).current_page_index as usize);
        h2fmi_enable_chip(_fmi, cur as u8);
        (*_fmi).field_80 = cur as u32;
    }
    fmi_write(_fmi, OFF_UNK10, 0x100000);
    (*_fmi).state.read_state = H2FMI_READ_4;
    (*_fmi).last_action_time = timer_get_system_microtime();
    h2fmi_read_state_4_handler(_fmi)
}

unsafe fn h2fmi_read_state_3_handler(_fmi: *mut H2fmiStruct) -> u32 {
    (*_fmi).field_48 = fmi_read(_fmi, OFF_UNKC);
    if ((*_fmi).field_48 & 2) == 0 {
        if timer_get_system_microtime().wrapping_sub((*_fmi).last_action_time) > (*_fmi).time_interval {
            (*_fmi).current_status = 0;
            (*_fmi).failure_details.overall_status = ETIMEDOUT;
            (*_fmi).state.read_state = H2FMI_READ_DONE;
            return h2fmi_read_complete_handler(_fmi);
        }
    } else {
        fmi_write(_fmi, OFF_UNK10, 0);
        (*_fmi).current_page_index += 1;
        (*_fmi).state.read_state = H2FMI_READ_1;
        return h2fmi_read_state_1_handler(_fmi);
    }
    0
}

unsafe fn h2fmi_some_read_timing_thing(_fmi: *mut H2fmiStruct) -> u32 {
    (*_fmi).pages_done = 0;
    (*_fmi).field_170 = 0xFFFFFFFF;
    (*_fmi).failure_details.overall_status = 0;
    (*_fmi).time_interval = (clock_get_frequency(FrequencyBase::Timebase) / 1000000) as u64 * 2000000;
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
    (*_fmi).current_chip = *(*_fmi).chips;
    h2fmi_some_read_timing_thing(_fmi);
    (*_fmi).state.read_state = H2FMI_READ_1;
    h2fmi_read_state_1_handler(_fmi)
}

static READ_STATE_FUNCTIONS: [unsafe fn(*mut H2fmiStruct) -> u32; 6] = [
    h2fmi_read_idle_handler, h2fmi_read_state_1_handler, h2fmi_read_state_2_handler,
    h2fmi_read_state_3_handler, h2fmi_read_state_4_handler, h2fmi_read_complete_handler,
];

unsafe fn h2fmi_read_state_machine(_fmi: *mut H2fmiStruct) -> u32 {
    if (*_fmi).state.state != H2FMI_STATE_READ {
        util::buffer_printf("fmi: read_state_machine called when not reading!\r\n");
        return u32::MAX;
    }
    let state = (*_fmi).state.read_state;
    if state >= READ_STATE_FUNCTIONS.len() as u32 {
        util::buffer_printf("fmi: invalid read state!\r\n");
        (*_fmi).state.read_state = H2FMI_READ_DONE;
        return u32::MAX;
    }
    READ_STATE_FUNCTIONS[state as usize](_fmi)
}

pub unsafe fn h2fmi_read_multi(_fmi: *mut H2fmiStruct, _num_pages: u16, _chips: *mut u16,
    _pages: *mut u32, _data_segments: *mut DMASegmentInfo, _meta_segments: *mut DMASegmentInfo,
    _6: *mut u8, _7: *mut u8) -> u32 {
    enter_critical_section();
    (*_fmi).chips = _chips;
    (*_fmi).pages = _pages;
    (*_fmi).data_segments = _data_segments;
    (*_fmi).num_pages = _num_pages as u32;
    (*_fmi).meta_segments = _meta_segments;
    (*_fmi).page_ecc_output = _6;
    (*_fmi).ecc_ptr = _7;
    (*_fmi).num_pages_empty = 0;
    (*_fmi).num_pages_ecc_failed = 0;
    (*_fmi).num_pages_failed = 0;
    h2fmi_device_reset(_fmi);
    (*_fmi).state.state = H2FMI_STATE_READ;
    (*_fmi).state.read_state = H2FMI_READ_IDLE;
    leave_critical_section();
    h2fmi_store_80c_810(_fmi);
    while (*_fmi).state.read_state != H2FMI_READ_DONE {
        enter_critical_section();
        h2fmi_read_state_machine(_fmi);
        leave_critical_section();
        tasks::task_yield();
    }
    if (*_fmi).current_status != 0 {
        if h2fmi_dma_wait((*_fmi).dma0, 2000000) != 0 || h2fmi_dma_wait((*_fmi).dma1, 2000000) != 0 {
            util::buffer_printf("h2fmi: dma wait failed.\r\n");
            return error(1);
        }
        (*_fmi).failure_details.overall_status = 0;
    }
    h2fmi_dma_cancel((*_fmi).dma0);
    h2fmi_dma_cancel((*_fmi).dma1);
    (*_fmi).state.state = H2FMI_STATE_IDLE;
    if (*_fmi).failure_details.overall_status != 0 {
        return (*_fmi).failure_details.overall_status;
    } else {
        let a = (*_fmi).num_pages_failed;
        let b = (*_fmi).num_pages_empty;
        if b != 0 {
            (*_fmi).failure_details.overall_status = if b >= _num_pages as u32 { 2 } else { ENAND_EMPTY };
        } else if a != 0 {
            (*_fmi).failure_details.overall_status = if a >= _num_pages as u32 { 0x80000025 } else { ENAND_ECC };
        } else if (*_fmi).num_pages_ecc_failed != 0 {
            (*_fmi).failure_details.overall_status = ENAND_ECC;
        }
    }
    h2fmi_hw_reg_int_init(_fmi);
    (*_fmi).failure_details.overall_status
}

pub unsafe fn h2fmi_read_single(_fmi: *mut H2fmiStruct, _chip: u16, _page: u32,
    _data: *mut u8, _wmr: *mut u8, _6: *mut u8, _7: *mut u8) -> u32 {
    let mut data_seg = DMASegmentInfo { ptr: _data as usize as u32, size: (*_fmi).bytes_per_page };
    let mut meta_seg = DMASegmentInfo { ptr: _wmr as usize as u32, size: (*_fmi).ecc_bytes };
    let mut chip = _chip;
    let mut page = _page;
    h2fmi_read_multi(_fmi, 1, &mut chip, &mut page, &mut data_seg, &mut meta_seg, _6, _7)
}


unsafe fn h2fmi_write_set_ce(_fmi: *mut H2fmiStruct) -> i32 {
    let chip = *(*_fmi).chips.add((*_fmi).current_page_index as usize);
    (*_fmi).current_chip = chip;
    h2fmi_enable_chip(_fmi, chip as u8);
    if ((*_fmi).chips_done_mask & (1u32 << (*_fmi).current_chip)) == 0 {
        return 1;
    }
    h2fmi_another_function(_fmi);
    (*_fmi).chips_done_mask &= !(1u32 << (*_fmi).current_chip);
    0
}

unsafe fn h2fmi_enable_set_address_pio_write(_fmi: *mut H2fmiStruct, page: u32) {
    h2fmi_set_address_inner(_fmi, page);
    let ws = (*_fmi).write_setting;
    if (*_fmi).current_mode != H2FMI_STATE_IDLE && (ws == 1 || ws == 5) {
        if ((*_fmi).current_page_index & 1) != 0 {
            fmi_write(_fmi, OFF_UNKREG4, 0x81);
        } else {
            fmi_write(_fmi, OFF_UNKREG4, 0x80);
        }
    } else {
        fmi_write(_fmi, OFF_UNKREG4, 0x80);
    }
    fmi_write(_fmi, OFF_UNKREG5, 0x9);
    let mut guard = 0u32;
    while (fmi_read(_fmi, OFF_UNKREG6) & 0x9) != 0x9 {
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 64 { break; }
    }
    fmi_write(_fmi, OFF_UNKREG6, 0x9);
}

unsafe fn h2fmi_write_set_page(_fmi: *mut H2fmiStruct) {
    (*_fmi).chips_done_mask |= 1u32 << (*_fmi).current_chip;
    (*_fmi).current_page = *(*_fmi).pages.add((*_fmi).current_page_index as usize);
    h2fmi_enable_set_address_pio_write(_fmi, (*_fmi).current_page);
    fmi_write(_fmi, OFF_UNK10, 2);
    fmi_write(_fmi, OFF_UNK4, 5);
    (*_fmi).last_action_time = timer_get_system_microtime();
    (*_fmi).pages_done += 1;
    h2fmi_set_pio_write(_fmi);
}

unsafe fn h2fmi_get_current_chip(_fmi: *mut H2fmiStruct, _value: u8) {
    if (*_fmi).field_170 == 0xFFFFFFFF { (*_fmi).field_170 = (*_fmi).current_chip as u32; }
}

unsafe fn h2fmi_get_current_writable_CE_state(_fmi: *mut H2fmiStruct) -> u32 {
    let val = h2fmi_function_2(_fmi);
    if (fmi_read(_fmi, OFF_UNK448) & 0x80) != 0x80 {
        util::system_panic("h2fmi write failed to get CE state!\r\n");
    }
    val
}

unsafe fn h2fmi_write_complete_handler(_fmi: *mut H2fmiStruct) -> u32 {
    h2fmi_hw_reg_int_init(_fmi);
    h2fmi_disable_bus(_fmi);
    0
}

unsafe fn h2fmi_write_state_4_handler(_fmi: *mut H2fmiStruct) -> u32 {
    if (*_fmi).chips_done_mask == 0 {
        h2fmi_disable_bus(_fmi);
        (*_fmi).state.write_state = H2FMI_WRITE_DONE;
        return 0;
    }
    let mut chip_pos = 0u32;
    while ((*_fmi).chips_done_mask & (1u32 << chip_pos)) == 0 { chip_pos += 1; }
    h2fmi_enable_chip(_fmi, chip_pos as u8);
    if (*_fmi).write_setting.wrapping_sub(4) <= 1 { (*_fmi).current_page_index += 1; }
    (*_fmi).current_chip = chip_pos as u16;
    h2fmi_another_function(_fmi);
    (*_fmi).last_action_time = timer_get_system_microtime();
    (*_fmi).state.write_state = H2FMI_WRITE_5;
    0
}

unsafe fn h2fmi_write_state_5_handler(_fmi: *mut H2fmiStruct) -> u32 {
    let ret = h2fmi_get_current_writable_CE_state(_fmi);
    if ret != 2 {
        if ret != 0 { return 0; }
        h2fmi_get_current_chip(_fmi, ret as u8);
        (*_fmi).state.write_state = H2FMI_WRITE_5;
        (*_fmi).chips_done_mask &= !(1u32 << (*_fmi).current_chip);
        (*_fmi).current_status = ret;
    } else {
        h2fmi_hw_reg_int_init(_fmi);
        let value = fmi_read(_fmi, OFF_UNK448) & 0x1;
        let bValue = (fmi_read(_fmi, OFF_UNK448) & 0x1) as u8;
        if value == 0 {
            (*_fmi).current_status = 0;
            h2fmi_get_current_chip(_fmi, bValue);
        }
        fmi_write(_fmi, OFF_UNKREG5, 0);
        let mut chip_pos = 0u32;
        while ((*_fmi).chips_done_mask & (1u32 << chip_pos)) == 0 { chip_pos += 1; }
        if (*_fmi).write_setting.wrapping_sub(4) <= 1 {
            (*_fmi).chips_done_mask &= 1u32 << chip_pos;
        }
        if (*_fmi).field_98 == 0 { (*_fmi).field_98 = 1; }
        else { (*_fmi).chips_done_mask &= !(1u32 << chip_pos); }
        (*_fmi).current_page_index += 1;
        (*_fmi).current_chip = chip_pos as u16;
    }
    (*_fmi).state.write_state = H2FMI_WRITE_4;
    h2fmi_write_state_4_handler(_fmi);
    0
}

unsafe fn h2fmi_write_state_2_handler(_fmi: *mut H2fmiStruct) -> u32 {
    let mut ret = h2fmi_get_current_writable_CE_state(_fmi);
    if ret != 2 {
        if ret == 0 { return 0; }
        (*_fmi).state.write_state = H2FMI_WRITE_5;
        (*_fmi).chips_done_mask &= !(1u32 << (*_fmi).current_chip);
        (*_fmi).current_status = ret;
    } else {
        h2fmi_hw_reg_int_init(_fmi);
        let value = if (*_fmi).write_setting == 2 {
            fmi_read(_fmi, OFF_UNK448) & 0x1F
        } else {
            fmi_read(_fmi, OFF_UNK448) & 0x1
        };
        fmi_write(_fmi, OFF_UNKREG5, 0);
        ret = fmi_read(_fmi, OFF_UNK448) & 0xFF;
        if value == 0 {
            (*_fmi).state.write_state = H2FMI_WRITE_3;
            h2fmi_write_set_page(_fmi);
            return 0;
        }
        (*_fmi).current_status = 0;
        (*_fmi).state.write_state = H2FMI_WRITE_4;
    }
    h2fmi_get_current_chip(_fmi, ret as u8);
    h2fmi_write_state_4_handler(_fmi)
}

unsafe fn h2fmi_write_state_3_handler(_fmi: *mut H2fmiStruct) -> u32 {
    (*_fmi).unkn_regvalue = fmi_read(_fmi, OFF_UNKC);
    let setting = fmi_read(_fmi, OFF_UNKC) & 2;
    if setting != 0 {
        h2fmi_hw_reg_int_init(_fmi);
        h2fmi_tx_pio_ready(_fmi);
        (*_fmi).current_page_index += 1;
        if (*_fmi).current_page_index >= (*_fmi).num_pages {
            (*_fmi).state.write_state = H2FMI_WRITE_4;
            h2fmi_write_state_4_handler(_fmi);
            return 0;
        } else {
            if h2fmi_write_set_ce(_fmi) != 0 {
                h2fmi_write_set_page(_fmi);
            } else {
                (*_fmi).state.write_state = H2FMI_WRITE_2;
                (*_fmi).last_action_time = timer_get_system_microtime();
                return 0;
            }
        }
    } else {
        let current_time = timer_get_system_microtime();
        if current_time.wrapping_sub((*_fmi).last_action_time) > (*_fmi).time_interval {
            (*_fmi).current_status = setting;
            (*_fmi).state.write_state = H2FMI_WRITE_4;
            return h2fmi_write_state_4_handler(_fmi);
        }
    }
    0
}

unsafe fn h2fmi_write_state_1_handler(_fmi: *mut H2fmiStruct) -> u32 {
    if h2fmi_write_set_ce(_fmi) == 0 {
        (*_fmi).last_action_time = timer_get_system_microtime();
        (*_fmi).state.write_state = H2FMI_WRITE_2;
        0
    } else {
        h2fmi_write_set_page(_fmi);
        (*_fmi).state.write_state = H2FMI_WRITE_3;
        h2fmi_write_state_3_handler(_fmi)
    }
}

unsafe fn h2fmi_write_idle_handler(_fmi: *mut H2fmiStruct) -> u32 {
    (*_fmi).current_page_index = 0;
    (*_fmi).current_status = 1;
    (*_fmi).chips_done_mask = 0;
    (*_fmi).field_98 = 0;
    h2fmi_some_read_timing_thing(_fmi);
    h2fmi_rw_large_page(_fmi);
    (*_fmi).state.write_state = H2FMI_WRITE_1;
    h2fmi_write_state_1_handler(_fmi)
}

static WRITE_STATE_FUNCTIONS: [unsafe fn(*mut H2fmiStruct) -> u32; 7] = [
    h2fmi_write_idle_handler, h2fmi_write_state_1_handler, h2fmi_write_state_2_handler,
    h2fmi_write_state_3_handler, h2fmi_write_state_4_handler, h2fmi_write_state_5_handler,
    h2fmi_write_complete_handler,
];

unsafe fn h2fmi_write_state_machine(_fmi: *mut H2fmiStruct) -> u32 {
    if (*_fmi).state.state != H2FMI_STATE_WRITE {
        util::buffer_printf("fmi: write_state_machine called when not writing!\r\n");
        return u32::MAX;
    }
    let state = (*_fmi).state.write_state;
    if state >= WRITE_STATE_FUNCTIONS.len() as u32 {
        util::buffer_printf("fmi: invalid write state!\r\n");
        (*_fmi).state.write_state = H2FMI_WRITE_DONE;
        return u32::MAX;
    }
    WRITE_STATE_FUNCTIONS[state as usize](_fmi)
}

pub unsafe fn h2fmi_write_multi(_fmi: *mut H2fmiStruct, _num_pages: u16, _chips: *mut u16,
    _pages: *mut u32, _data_segments: *mut DMASegmentInfo, _meta_segments: *mut DMASegmentInfo,
    status: *mut u32, setting: u8) -> i32 {
    if (*_fmi).current_mode != 0 {
        util::system_panic("h2fmi_write_multi: tried to write whilst other action in progress.\r\n");
    }
    let reg_value = fmi_read(_fmi, OFF_UNKREG1);
    enter_critical_section();
    (*_fmi).chips = _chips;
    (*_fmi).pages = _pages;
    (*_fmi).data_segments = _data_segments;
    (*_fmi).num_pages = _num_pages as u32;
    (*_fmi).meta_segments = _meta_segments;
    (*_fmi).write_setting = setting as u32;
    (*_fmi).fmi_state = 0;
    h2fmi_device_reset(_fmi);
    fmi_write(_fmi, OFF_UNKREG1, reg_value | 0x200000);
    (*_fmi).current_mode = 2;
    (*_fmi).state.state = H2FMI_STATE_WRITE;
    (*_fmi).state.write_state = H2FMI_WRITE_IDLE;
    leave_critical_section();
    while (*_fmi).state.write_state != H2FMI_WRITE_DONE {
        enter_critical_section();
        h2fmi_write_state_machine(_fmi);
        leave_critical_section();
        tasks::task_yield();
    }
    if (*_fmi).current_status != 0 {
        if h2fmi_dma_wait((*_fmi).dma0, 2000000) != 0 || h2fmi_dma_wait((*_fmi).dma1, 2000000) != 0 {
            util::buffer_printf("h2fmi: dma wait failed.\r\n");
            return 1;
        }
    }
    h2fmi_dma_cancel((*_fmi).dma0);
    h2fmi_dma_cancel((*_fmi).dma1);
    fmi_write(_fmi, OFF_UNKREG1, reg_value);
    (*_fmi).current_mode = 0;
    (*_fmi).state.state = H2FMI_STATE_IDLE;
    if !(*_fmi).page_ecc_output.is_null() && !status.is_null() {
        *status = if (*_fmi).current_status != 0 { 0 } else { 1 };
    }
    (*_fmi).current_status as i32
}


pub fn h2fmi_aes_handler_1(_param: u32, _segment: u32, _iv: *mut u32) {
    unsafe {
        let mut val = ((_param.wrapping_sub(H2FMI_FTL_DATABUF))
            / ((h2fmi_geometry.bbt_format as u32) << 10))
            .wrapping_add(H2FMI_FTL_SMTH[0]);
        for i in 0..4 {
            if (val & 1) != 0 { val = (val >> 1) ^ 0x80000061; } else { val >>= 1; }
            *_iv.add(i) = val;
        }
    }
}

pub fn h2fmi_aes_handler_2(_param: u32, _segment: u32, _iv: *mut u32) {
    unsafe {
        let fmi = _param as usize as *mut H2fmiStruct;
        if !(*fmi).aes_iv_pointer.is_null() {
            core::ptr::copy_nonoverlapping((*fmi).aes_iv_pointer.add((16 * _segment) as usize),
                _iv as *mut u8, 16);
        } else {
            let mut val = *(*fmi).pages.add(_segment as usize);
            for i in 0..4 {
                if (val & 1) != 0 { val = (val >> 1) ^ 0x80000061; } else { val >>= 1; }
                *_iv.add(i) = val;
            }
        }
    }
}

pub fn h2fmi_set_emf(enable: u32, iv_input: u32) {
    unsafe {
        h2fmi_emf = enable;
        if iv_input != 0 { h2fmi_emf_iv_input = iv_input; }
    }
}

pub fn h2fmi_get_emf() -> u32 { unsafe { h2fmi_emf } }

pub fn h2fmi_aes_handler_emf(_param: u32, _segment: u32, _iv: *mut u32) {
    unsafe {
        let mut val = if h2fmi_emf_sha != 0 { h2fmi_emf_iv_offset } else { h2fmi_emf_iv_input };
        for i in 0..4 {
            if (val & 1) != 0 { val = (val >> 1) ^ 0x80000061; } else { val >>= 1; }
            *_iv.add(i) = val;
        }
        if h2fmi_emf_sha != 0 {
            let mut context = Sha1Ctx::new();
            let key_ptr = if H2FMI_KEY.is_null() {
                core::ptr::addr_of_mut!(EMF) as *const u8
            } else {
                H2FMI_KEY as *const u8
            };
            let key_slice = core::slice::from_raw_parts(key_ptr, 32);
            context.update(key_slice);
            let mut sha1_hash = [0u8; 20];
            context.finalize(&mut sha1_hash);
            let iv_slice = core::slice::from_raw_parts_mut(_iv as *mut u8, 16);
            aes_encrypt(iv_slice, AesKeyType::Custom, Some(&sha1_hash), AesKeyLen::Aes128, None);
            h2fmi_emf_iv_offset = h2fmi_emf_iv_offset.wrapping_add(0x1000);
        }
    }
}

pub unsafe fn h2fmi_set_key(enable: u32, key: *mut u8, key_len: AesKeyLen, sha: u32, offset: u32) {
    if enable != 0 {
        H2FMI_KEY = key as *mut u32;
        H2FMI_KEYLENGTH = key_len;
        h2fmi_emf_sha = sha;
        h2fmi_emf_iv_offset = offset;
    } else {
        H2FMI_KEY = core::ptr::addr_of_mut!(EMF) as *mut u32;
        H2FMI_KEYLENGTH = AesKeyLen::Aes256;
        h2fmi_emf_sha = 0;
        h2fmi_emf_iv_offset = 0;
    }
}

pub fn h2fmi_set_encryption(_arg: u32) {
    unsafe { h2fmi_aes_enabled = _arg; }
}

pub fn h2fmi_set_whitening(_arg: u32) {
    unsafe { h2fmi_data_whitening_enabled = _arg; }
}

unsafe fn h2fmi_setup_aes(_fmi: *mut H2fmiStruct, _enabled: u32, _encrypt: u32, _offset: u32) {
    if _enabled != 0 {
        let bytes_per_page = (*_fmi).bytes_per_page;
        if H2FMI_FTL_DATABUF <= _offset
            && _offset < (bytes_per_page.wrapping_mul(H2FMI_FTL_COUNT)).wrapping_add(H2FMI_FTL_DATABUF)
        {
            (*_fmi).aes_struct.data_size = bytes_per_page;
            (*_fmi).aes_struct.iv_parameter = _offset;
            (*_fmi).aes_struct.iv_generator = Some(h2fmi_aes_handler_1);
            (*_fmi).aes_struct.key = H2FMI_AES_KEY_1.as_ptr() as *mut u32;
            (*_fmi).aes_struct.inverse = if _encrypt == 0 { 1 } else { 0 };
            (*_fmi).aes_struct.type_ = 0;
            if h2fmi_emf != 0 {
                (*_fmi).aes_struct.data_size = 0x1000;
                (*_fmi).aes_struct.key = if H2FMI_KEY.is_null() {
                    core::ptr::addr_of_mut!(EMF) as *mut u32
                } else { H2FMI_KEY };
                (*_fmi).aes_struct.iv_generator = Some(h2fmi_aes_handler_emf);
                match H2FMI_KEYLENGTH {
                    AesKeyLen::Aes128 => (*_fmi).aes_struct.type_ = 0 << 28,
                    AesKeyLen::Aes192 => (*_fmi).aes_struct.type_ = 1 << 28,
                    AesKeyLen::Aes256 => (*_fmi).aes_struct.type_ = 2 << 28,
                }
            }
        } else {
            (*_fmi).aes_struct.data_size = bytes_per_page;
            (*_fmi).aes_struct.iv_parameter = _fmi as usize as u32;
            (*_fmi).aes_struct.iv_generator = Some(h2fmi_aes_handler_2);
            (*_fmi).aes_struct.key = H2FMI_AES_KEY_2.as_ptr() as *mut u32;
            (*_fmi).aes_struct.inverse = if _encrypt == 0 { 1 } else { 0 };
            (*_fmi).aes_struct.type_ = 0;
        }
        (*_fmi).aes_iv_pointer = null_mut();
        (*_fmi).aes_info = core::ptr::addr_of_mut!((*_fmi).aes_struct);
    } else {
        (*_fmi).aes_info = null_mut();
    }
}

pub unsafe fn h2fmi_read_multi_ftl(_ce: u32, _page: u32, _ptr: *mut u8) -> u32 {
    let bus = H2FMI_MAP.get(_ce as usize).map(|e| e.bus).unwrap_or(0);
    let chip = H2FMI_MAP.get(_ce as usize).map(|e| e.chip).unwrap_or(0);
    let fmi = if bus == 0 { core::ptr::addr_of_mut!(FMI0) } else { core::ptr::addr_of_mut!(FMI1) };

    data_cache_operation(3, _ptr as usize as u32, ((*fmi).bytes_per_page + 63) & !63);
    h2fmi_setup_aes(fmi, h2fmi_aes_enabled, 0, _ptr as usize as u32);
    let read_ret = h2fmi_read_single(fmi, chip, _page, _ptr, H2FMI_WMR_DATA, null_mut(), null_mut());
    let ret = if read_ret == 2 {
        1
    } else if read_ret > 2 {
        if read_ret.wrapping_add(0x80000000).wrapping_sub(0x23) > 2 {
            0x80000001
        } else {
            0x80000002
        }
    } else if read_ret != 0 {
        0x80000001
    } else {
        0
    };
    data_cache_operation(3, _ptr as usize as u32, ((*fmi).bytes_per_page + 63) & !63);
    ret
}

pub unsafe fn h2fmi_read_single_page(_ce: u32, _page: u32, _ptr: *mut u8, _meta_ptr: *mut u8,
    _6: *mut u8, _7: *mut u8, _8: u32) -> u32 {
    let bus = H2FMI_MAP.get(_ce as usize).map(|e| e.bus).unwrap_or(0);
    let chip = H2FMI_MAP.get(_ce as usize).map(|e| e.chip).unwrap_or(0);
    let fmi = if bus == 0 { core::ptr::addr_of_mut!(FMI0) } else { core::ptr::addr_of_mut!(FMI1) };

    if !_meta_ptr.is_null() { *_meta_ptr = 0; }
    data_cache_operation(3, _ptr as usize as u32, ((*fmi).bytes_per_page + 63) & !63);
    data_cache_operation(3, H2FMI_WMR_DATA as usize as u32,
        ((*fmi).meta_per_logical_page + 63) & !63);

    let flag = if _8 == 0 && h2fmi_aes_enabled != 0 { 1 } else { 0 };
    h2fmi_setup_aes(fmi, flag, 0, _ptr as usize as u32);
    let read_ret = h2fmi_read_single(fmi, chip, _page, _ptr, H2FMI_WMR_DATA, _6, _7);

    if !_meta_ptr.is_null() {
        core::ptr::copy_nonoverlapping(H2FMI_WMR_DATA, _meta_ptr,
            (*fmi).meta_per_logical_page as usize);
        if h2fmi_data_whitening_enabled != 0 {
            for i in 0..3usize {
                let idx = (i as u32 + _page) % 256;
                let p = _meta_ptr.add(i * 4) as *mut u32;
                p.write_unaligned(p.read_unaligned() ^ H2FMI_HASH_TABLE[idx as usize]);
            }
        }
    }

    let mut ret = EIO;
    if read_ret == ENAND_EMPTY {
        ret = ENOENT;
    } else if read_ret == ENAND_ECC {
        util::buffer_printf(&format!("fmi: UECC ce {} page 0x{:08x}.\r\n", _ce, _page));
        ret = ENOENT;
    } else if read_ret == 0 {
        if !_meta_ptr.is_null() {
            let mut i = 0u32;
            while i < (*fmi).meta_per_logical_page.wrapping_sub((*fmi).ecc_bytes) {
                *_meta_ptr.add(((*fmi).ecc_bytes + i) as usize) = 0xFF;
                i += 1;
            }
        }
        ret = 0;
    } else if read_ret == 2 {
        ret = ENOENT;
    } else {
        util::buffer_printf(&format!("fmi: read_single_page hardware error 0x{:08x}.\r\n", read_ret));
    }

    data_cache_operation(3, _ptr as usize as u32, ((*fmi).bytes_per_page + 63) & !63);
    data_cache_operation(3, H2FMI_WMR_DATA as usize as u32,
        ((*fmi).meta_per_logical_page + 63) & !63);
    ret
}

pub unsafe fn h2fmi_read_sequential_pages(_page_ptr: *mut u32, mut _ptr: *mut u8,
    mut _meta_ptr: *mut u8, pages_to_read: u32, status: *mut u8, mut a1: *mut u8, a2: u32) -> u32 {
    let banks = h2fmi_geometry.num_ce as u32 * h2fmi_geometry.banks_per_ce_vfl as u32;
    if !status.is_null() { *status = 0; }
    let mut pages_read = 0u32;
    let mut page_count = 0u32;
    let mut result = 0u32;
    let mut seq_pages_read = 0u32;
    while seq_pages_read < pages_to_read {
        let mut permutation = 0u32;
        while permutation <= banks {
            let bus = H2FMI_MAP.get((page_count % banks) as usize).map(|e| e.bus).unwrap_or(0);
            let fmi = if bus == 0 { core::ptr::addr_of_mut!(FMI0) } else { core::ptr::addr_of_mut!(FMI1) };
            let mut state: u8 = 0;
            let ret = h2fmi_read_single_page(page_count % banks,
                (*_page_ptr.add(page_count as usize)).wrapping_add(permutation / banks),
                _ptr, _meta_ptr, &mut state, a1, a2);
            if ret != 0 {
                if ret != 1 && ret != 0x80000002 {
                    util::buffer_printf(&format!(
                        "fmi: h2fmi_pead_sequential_pages hardware error 0x{:08x}.\r\n", ret));
                    result = 0x80000001;
                } else {
                    result = ret;
                }
                if ret == 0x80000002 {
                    util::buffer_printf("fmi: h2fmi_read_requential_pages uncorrectable page.\r\n");
                }
                if ret == 1 { pages_read += 1; }
            }
            if !status.is_null() && (*status) < state { *status = state; }
            if !a1.is_null() { a1 = a1.add(h2fmi_geometry.bbt_format as usize); }
            page_count += 1;
            _ptr = _ptr.add((h2fmi_geometry.bbt_format as usize) << 10);
            _meta_ptr = _meta_ptr.add((*fmi).meta_per_logical_page as usize);
            permutation += 1;
        }
        seq_pages_read += banks;
    }
    if pages_read != 0 && pages_read != pages_to_read { result = 0x80000002; }
    result
}

pub unsafe fn h2fmi_read_scattered_pages(_ce_ptr: *const u16, _page_ptr: *const u32,
    mut _ptr: *mut u8, mut _meta_ptr: *mut u8, pages_to_read: u32, status: *mut u8,
    mut a1: *mut u8, a2: u32) -> u32 {
    if !status.is_null() { *status = 0; }
    let mut pages_read = 0u32;
    let mut result = 0u32;
    let mut i = 0u32;
    while i != pages_to_read {
        let ce = *_ce_ptr.add(i as usize);
        let bus = H2FMI_MAP.get(ce as usize).map(|e| e.bus).unwrap_or(0);
        let fmi = if bus == 0 { core::ptr::addr_of_mut!(FMI0) } else { core::ptr::addr_of_mut!(FMI1) };
        let mut state: u8 = 0;
        let ret = h2fmi_read_single_page(ce as u32, *_page_ptr.add(i as usize),
            _ptr, _meta_ptr, &mut state, a1, a2);
        if ret != 0 {
            if ret != 1 && ret != 0x80000002 {
                util::buffer_printf("h2fmi_Read_Scatterd_Pages: hardware error!!\r\n");
                result = 0x80000001;
            } else {
                result = ret;
            }
            if ret == 0x80000002 {
                util::buffer_printf("h2fmi_Read_Scattered_Pages: uncorrectable page!!\r\n");
            }
            if ret == 1 { pages_read += 1; }
        }
        if !status.is_null() && (*status) < state { *status = state; }
        if !a1.is_null() { a1 = a1.add(h2fmi_geometry.bbt_format as usize); }
        _ptr = _ptr.add((h2fmi_geometry.bbt_format as usize) << 0xA);
        _meta_ptr = _meta_ptr.add((*fmi).meta_per_logical_page as usize);
        i += 1;
    }
    if pages_read != 0 && pages_read != pages_to_read { result = 0x80000002; }
    result
}

pub unsafe fn h2fmi_write_single_page(_ce: u32, _page: u32, _data: *mut u8,
    _meta: *mut u8, aes: u8) -> u32 {
    let bus = H2FMI_MAP.get(_ce as usize).map(|e| e.bus).unwrap_or(0);
    let fmi = if bus == 0 { core::ptr::addr_of_mut!(FMI0) } else { core::ptr::addr_of_mut!(FMI1) };
    let mut meta = _meta;
    let mut wbuf: Option<Box<[u8; 0x12]>> = None;

    if !meta.is_null() {
        if h2fmi_data_whitening_enabled != 0 {
            let mut b = Box::new([0u8; 0x12]);
            core::ptr::copy_nonoverlapping(meta as *const u8, b.as_mut_ptr(), 0x12);
            meta = b.as_mut_ptr();
            wbuf = Some(b);
            for i in 0..3usize {
                let idx = (i as u32 + _page) % 256;
                let p = meta.add(i * 4) as *mut u32;
                p.write_unaligned(p.read_unaligned() ^ H2FMI_HASH_TABLE[idx as usize]);
            }
        }
    }

    let mut data_seg = DMASegmentInfo { ptr: _data as usize as u32, size: (*fmi).bytes_per_page };
    let mut meta_seg = DMASegmentInfo { ptr: meta as usize as u32, size: (*fmi).ecc_bytes };
    let mut flag = 1u32.wrapping_sub(aes as u32);
    if flag > 1 { flag = 0; }
    if h2fmi_aes_enabled == 0 { flag = 0; }

    data_cache_operation(3, _data as usize as u32, ((*fmi).bytes_per_page + 63) & !63);
    data_cache_operation(3, meta as usize as u32, ((*fmi).meta_per_logical_page + 63) & !63);
    h2fmi_setup_aes(fmi, flag, 1, _data as usize as u32);

    let mut chip = H2FMI_MAP.get(_ce as usize).map(|e| e.chip).unwrap_or(0);
    let mut page = _page;
    let mut status = 0u32;
    let ret = h2fmi_write_multi(fmi, 1, &mut chip, &mut page, &mut data_seg, &mut meta_seg,
        &mut status, 0);

    drop(wbuf);

    if ret == 0 {
        (*fmi).failure_details.overall_status = 0x80000015;
        return ret as u32;
    }
    (*fmi).failure_details.overall_status = 0x80000001;
    if status == 0 { (*fmi).failure_details.overall_status = 0; }
    (*fmi).failure_details.overall_status
}

unsafe fn h2fmi_wait_erase_status(_fmi: *mut H2fmiStruct, a1: u32, a2: u32, result: *mut u8) -> i32 {
    let mut status = 0u32;
    let ret = h2fmi_wait_status(_fmi, a1, a2, &mut status);
    if ret != 0 && (status & 0x80) == 0 {
        util::system_panic("h2fmi wait for erase status failed !! \r\n");
    }
    if !result.is_null() { *result = status as u8; }
    ret
}

pub unsafe fn h2fmi_erase_blocks(_fmi: *mut H2fmiStruct, num_blocks: u32,
    chip_array: *const u16, block_array: *const u16, status: *mut u32) -> i32 {
    let mut loc_array = [0u32; H2FMI_CHIP_COUNT_USIZE];
    let mut ret = 0i32;
    for i in 0..num_blocks as usize {
        if *chip_array.add(i) >= H2FMI_CHIP_COUNT as u16 {
            util::buffer_printf("h2fmi_erase_blocks: invalid chip id, aborting.\r\n");
            return 0;
        }
    }
    for i in 0..H2FMI_CHIP_COUNT_USIZE { loc_array[i] = 0; }

    let reg_value = fmi_read(_fmi, OFF_UNKREG1);
    fmi_write(_fmi, OFF_UNKREG1, reg_value | 0x200000);
    (*_fmi).pages_done = 0;
    (*_fmi).field_170 = 0xFFFFFFFF;
    (*_fmi).failure_details.overall_status = 0;

    let mut array_index = 0usize;
    let mut result: u8 = 0;
    while array_index < num_blocks as usize {
        let chip0 = *chip_array.add(array_index) as usize;
        if loc_array[chip0] != 1 {
            let mut index = array_index;
            loop {
                let chip = *chip_array.add(index) as usize;
                if loc_array[chip] != 0 { break; }
                h2fmi_enable_chip(_fmi, chip as u8);
                let page_num = h2fmi_geometry.pages_per_block as u32
                    * (*block_array.add(index) as u32);
                fmi_write(_fmi, OFF_UNKREG9,
                    (page_num & 0xFF) | (page_num & 0xFF00) | (page_num & 0xFF0000));
                fmi_write(_fmi, OFF_UNKREG10, 2);
                fmi_write(_fmi, OFF_UNKREG4, 0xD060);
                fmi_write(_fmi, OFF_UNKREG5, 0xB);
                let mut guard = 0u32;
                while (fmi_read(_fmi, OFF_UNKREG6) & 0xB) != 0xB {
                    guard += 1;
                    if cfg!(not(target_arch = "arm")) && guard > 64 { break; }
                }
                fmi_write(_fmi, OFF_UNKREG6, 0xB);
                (*_fmi).pages_done += 1;
                loc_array[chip] = 1;
                index += 1;
                if index >= num_blocks as usize { break; }
            }
        } else {
            let chip = *chip_array.add(array_index) as usize;
            h2fmi_enable_chip(_fmi, chip as u8);
            array_index += 1;
            ret = h2fmi_wait_erase_status(_fmi, 0x40, 0x40, &mut result);
            if ret == 0 {
                util::buffer_printf("h2fmi_erase_blocks: h2fmi_wait_erase_status failed!\r\n");
                let prev = *chip_array.add(array_index - 1) as usize;
                loc_array[prev] = 2;
                (*_fmi).field_170 = *chip_array.add(array_index - 1) as u32;
                break;
            }
            if (result & 0x1) != 0 {
                util::buffer_printf("h2fmi_erase_blocks: h2fmi_wait_erase_status bad result!\r\n");
                let prev = *chip_array.add(array_index - 1) as usize;
                loc_array[prev] = 3;
                (*_fmi).field_170 = *chip_array.add(array_index - 1) as u32;
                ret = 0;
                break;
            }
            loc_array[chip] = 0;
        }
        ret = 1;
    }

    let mut i = array_index;
    while i < num_blocks as usize {
        let chip = *chip_array.add(i) as usize;
        if loc_array[chip] != 1 { i += 1; continue; }
        h2fmi_enable_chip(_fmi, chip as u8);
        let erase_status_ret = h2fmi_wait_erase_status(_fmi, 0x40, 0x40, &mut result);
        if erase_status_ret == 0 || (result & 0x1) != 0 {
            if (*_fmi).field_170 == 0xFFFFFFFF {
                (*_fmi).field_170 = *chip_array.add(i) as u32;
                ret = 0;
            }
            if erase_status_ret == 0 {
                util::buffer_printf("h2fmi_erase_blocks: second h2fmi_wait_erase_status failed!\r\n");
                loc_array[chip] = 2;
            } else if (result & 0x1) != 0 {
                util::buffer_printf("h2fmi_erase_blocks: second h2fmi_wait_erase_status bad result!\r\n");
                loc_array[chip] = 3;
                ret = 0;
            }
        } else {
            loc_array[chip] = 0;
        }
        i += 1;
    }

    fmi_write(_fmi, OFF_UNKREG1, reg_value);
    h2fmi_disable_bus(_fmi);
    if !status.is_null() { *status = if ret != 1 { 1 } else { (ret - 1) as u32 }; }
    ret
}

pub unsafe fn h2fmi_erase_single_block(_ce: u16, _block: u16) -> u32 {
    let bus = H2FMI_MAP.get(_ce as usize).map(|e| e.bus).unwrap_or(0);
    let chip = H2FMI_MAP.get(_ce as usize).map(|e| e.chip).unwrap_or(0);
    let fmi = if bus == 0 { core::ptr::addr_of_mut!(FMI0) } else { core::ptr::addr_of_mut!(FMI1) };
    (*fmi).field_188 = core::ptr::addr_of_mut!((*fmi).field_184);
    let mut status = 0u32;
    let block = _block;
    let ret = h2fmi_erase_blocks(fmi, 1, &chip, &block, &mut status);
    if succeeded(ret as u32) { return 0; }
    if status != 0 {
        util::buffer_printf("h2fmi_erase_blocks_single failed!!\r\n");
        return 0x80000015;
    } else {
        return 0x80000001;
    }
}

pub unsafe fn h2fmi_calculate_ecc_bits(_fmi: *mut H2fmiStruct) -> u8 {
    let val = ((*_fmi).bytes_per_spare.wrapping_sub((*_fmi).ecc_bytes))
        / ((*_fmi).bytes_per_page >> 10);
    let some_array: [u8; 10] = [0x35, 0x1E, 0x33, 0x1D, 0x2C, 0x19, 0x1C, 0x10, 0x1B, 0xF];
    let mut i = 0usize;
    while i < some_array.len() {
        if val >= some_array[i] as u32 { return some_array[i + 1]; }
        i += 2;
    }
    util::buffer_printf(&format!(
        "h2fmi: calculating ecc bits failed (0x{:08x}, 0x{:08x}, 0x{:08x}) -> 0x{:08x}.\r\n",
        (*_fmi).bytes_per_spare, (*_fmi).ecc_bytes, (*_fmi).bytes_per_page, val));
    0
}

pub fn some_math_fn(_a: u8, _b: u8) -> i64 {
    if _a == 0 { return 0; }
    let b = if ((_b % _a) & 0xFF) != 0 { 1u32 } else { 0u32 } + (_b / _a) as u32;
    if b == 0 { return 0; }
    (b - 1) as i64
}

unsafe fn h2fmi_setup_timing(_timing: *mut H2fmiTimingSetup, _buffer: *mut u8) -> u32 {
    let t = &mut *_timing;
    let smth: i64 = (1000000000i64 / (t.freq as i64 / 1000)) / 1000;
    let _r1 = (t.q.wrapping_add(t.g)) as u8;
    let var_28 = some_math_fn(smth as u8, t.q.wrapping_add(t.g) as u8) as u32;
    let var_2c = if t.p <= var_28.wrapping_mul(smth as u32) {
        0
    } else {
        t.p - var_28.wrapping_mul(smth as u32)
    };
    *_buffer.add(0) = some_math_fn(smth as u8, t.k.wrapping_add(t.g) as u8) as u8;
    let some_time = ((*_buffer.add(0) as u32) + 1).wrapping_mul(smth as u32);
    let r3 = t.m.wrapping_add(t.h).wrapping_add(t.g);
    let r1 = core::cmp::max(t.j, r3);
    let lr = if some_time < r1 { r1 - some_time } else { 0 };
    let r4 = if some_time < r3 { r1 - some_time } else { 0 };
    *_buffer.add(1) = some_math_fn(smth as u8,
        core::cmp::max(t.l.wrapping_add(t.f), lr) as u8) as u8;
    let smth_u = smth as u32;
    *_buffer.add(2) = if smth_u != 0 {
        ((((smth_u.wrapping_add(r4).wrapping_sub(1)) / smth_u).wrapping_mul(smth_u)) / smth_u) as u8
    } else { 0 };
    *_buffer.add(3) = var_28 as u8;
    *_buffer.add(4) = some_math_fn(smth as u8,
        core::cmp::max(t.f.wrapping_add(t.r), var_2c) as u8) as u8;
    0
}

pub unsafe fn h2fmi_init_virtual_physical_map() {
    let mut wmr = vec![0u8; 0x400];
    H2FMI_WMR_DATA = wmr.as_mut_ptr();
    core::mem::forget(wmr);
    H2FMI_MAP.fill(h2fmi_map_entry_t { bus: 0xFFFFFFFF, chip: 0xFFFF });
    let mut count = [0u32; H2FMI_BUS_COUNT];
    for i in 0..H2FMI_BUS_COUNT { count[i] = H2FMI_CE_PER_BUS * i as u32; }
    let busses = [core::ptr::addr_of_mut!(FMI0), core::ptr::addr_of_mut!(FMI1)];
    let mut total: u16 = 0;
    for bus in 0..H2FMI_BUS_COUNT { total = total.wrapping_add((*busses[bus]).num_chips as u16); }
    let mut chip = 0u32;
    while chip < total as u32 {
        for bus in 0..H2FMI_BUS_COUNT {
            let fmi = busses[bus];
            if ((*fmi).bitmap & (1u32 << count[bus])) != 0 {
                if (chip as usize) < H2FMI_MAP.len() {
                    H2FMI_MAP[chip as usize].bus = bus as u32;
                    H2FMI_MAP[chip as usize].chip = count[bus] as u16;
                }
                if (chip as usize) < (*fmi).field_1A2.len() {
                    (*fmi).field_1A2[chip as usize] = count[bus] as u8;
                }
                chip += 1;
            }
            count[bus] += 1;
        }
    }
}


/* ------------------------------------------------------------------------- */
/* NAND device callbacks and registration                                    */
/* ------------------------------------------------------------------------- */

fn h2fmi_device_read_single_page(_dev: &mut NandDevice, _chip: u32, _block: u32,
    _page: u32, _buffer: &mut [u8], _spare_buffer: Option<&mut [u8]>, disable_aes: u32) -> u32 {
    unsafe {
        let page = _block.wrapping_mul(h2fmi_geometry.pages_per_block as u32).wrapping_add(_page);
        let spare_ptr = match _spare_buffer {
            Some(s) => s.as_mut_ptr(),
            None => null_mut(),
        };
        h2fmi_read_single_page(_chip, page, _buffer.as_mut_ptr(), spare_ptr, null_mut(),
            null_mut(), disable_aes)
    }
}

fn h2fmi_device_write_single_page(_dev: &mut NandDevice, _chip: u32, _block: u32,
    _page: u32, _buffer: &mut [u8], _spare_buffer: Option<&mut [u8]>) -> u32 {
    unsafe {
        let page = _block.wrapping_mul(h2fmi_geometry.pages_per_block as u32).wrapping_add(_page);
        let spare_ptr = match _spare_buffer {
            Some(s) => s.as_mut_ptr(),
            None => null_mut(),
        };
        h2fmi_write_single_page(_chip, page, _buffer.as_mut_ptr(), spare_ptr, 0)
    }
}

fn h2fmi_device_erase_single_block(_dev: &mut NandDevice, _chip: u32, _block: u32) -> u32 {
    unsafe { h2fmi_erase_single_block(_chip as u16, _block as u16) }
}

fn h2fmi_device_enable_encryption(_dev: &mut NandDevice, _enabled: i32) -> u32 {
    unsafe { h2fmi_aes_enabled = _enabled as u32; }
    SUCCESS
}

fn h2fmi_device_enable_data_whitening(_dev: &mut NandDevice, _enabled: i32) -> u32 {
    unsafe { h2fmi_data_whitening_enabled = _enabled as u32; }
    SUCCESS
}

fn h2fmi_device_set_ftl_region(_lpn: u32, _a2: u32, _count: u32, _buf: *mut u8) {
    unsafe {
        H2FMI_FTL_COUNT = _count;
        H2FMI_FTL_DATABUF = _buf as usize as u32;
        H2FMI_FTL_SMTH[0] = _lpn;
        H2FMI_FTL_SMTH[1] = _a2;
    }
}

struct H2fmiDeviceOps;

impl DeviceOps for H2fmiDeviceOps {
    fn get_info(&mut self, _info: DeviceInfo, _result: &mut [u8]) -> u32 {
        if _result.len() > 4 || _result.len() == 3 {
            return EINVAL;
        }
        unsafe {
            let g = &*core::ptr::addr_of!(h2fmi_geometry);
            let val = match _info {
                DeviceInfo::ReturnOne => 1u32,
                DeviceInfo::BanksPerCE => g.banks_per_ce as u32,
                DeviceInfo::PagesPerBlock2 => g.pages_per_block_2 as u32,
                DeviceInfo::PagesPerBlock => g.pages_per_block as u32,
                DeviceInfo::BlocksPerCE => g.blocks_per_ce as u32,
                DeviceInfo::BytesPerPage => (g.bbt_format as u32) << 10,
                DeviceInfo::BytesPerSpare => g.bytes_per_spare as u32,
                DeviceInfo::VendorType => g.vendor_type,
                DeviceInfo::ECCBits => g.ecc_bits as u32,
                DeviceInfo::ECCBits2 => (*core::ptr::addr_of!(FMI0)).ecc_bits as u32,
                DeviceInfo::TotalBanksVfl => {
                    (g.banks_per_ce_vfl as u32).wrapping_mul(g.num_ce as u32)
                }
                DeviceInfo::BlocksPerBankDw => g.blocks_per_bank_32,
                DeviceInfo::BanksPerCEDw => g.banks_per_ce_32,
                DeviceInfo::PagesPerBlockDw => g.pages_per_block_32,
                DeviceInfo::PagesPerBlock2Dw => g.pages_per_block_2_32,
                DeviceInfo::PageNumberBitWidth => g.page_number_bit_width,
                DeviceInfo::PageNumberBitWidth2 => g.page_number_bit_width_2,
                DeviceInfo::NumCEPerBus => {
                    if g.num_fmi == 0 { 0 } else { g.num_ce as u32 / g.num_fmi }
                }
                DeviceInfo::PPN => g.is_ppn,
                DeviceInfo::BanksPerCEVfl => g.banks_per_ce_vfl as u32,
                DeviceInfo::NumECCBytes => g.num_ecc_bytes,
                DeviceInfo::MetaPerLogicalPage => g.meta_per_logical_page,
                DeviceInfo::PagesPerCE => g.pages_per_ce,
                DeviceInfo::NumCE => g.num_ce as u32,
                DeviceInfo::BankAddressSpace => g.bank_address_space as u32,
                _ => return ENOENT,
            };
            util::auto_store_slice(_result, val);
            SUCCESS
        }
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
                    (*core::ptr::addr_of_mut!(h2fmi_geometry)).banks_per_ce_vfl = value as u16;
                    SUCCESS
                }
                _ => ENOENT,
            }
        }
    }
}

unsafe fn h2fmi_get_encryption_keys() {
    let mut buffer: Vec<u8>;
    let mut locker_offset: usize;

    if !crate::platforms::device_is_ipad_1g() {
        buffer = vec![0u8; h2fmi_geometry.bytes_per_page as usize];
        let page = h2fmi_geometry.pages_per_block as u32 + 16;
        let num_ce = h2fmi_geometry.num_ce as u32;
        if num_ce == 0 { return; }
        let mut found = false;
        for ce in 0..num_ce {
            h2fmi_read_single_page(ce, page, buffer.as_mut_ptr(), null_mut(), null_mut(),
                null_mut(), 1);
            let magic = if buffer.len() >= 0x42 {
                u16::from_ne_bytes([buffer[0x40], buffer[0x41]])
            } else { 0 };
            if magic == 0x4c6b { found = true; break; }
            if ce == num_ce - 1 { return; }
        }
        if !found { return; }
        locker_offset = 0x40;
    } else {
        let dev = match mtd::mtd_find_usage(MtdUsage::BootImages) {
            Some(d) => d,
            None => return,
        };
        let buf = vec![0u8; 0x2000];
        buffer = buf;
        let _ = mtd::mtd_prepare_handle(&dev);
        let _ = mtd::mtd_read_handle(&dev, 0xFA000, &mut buffer);
        mtd::mtd_finish_handle(&dev);
        let mut generation = 0u32;
        let mut selected: Option<usize> = None;
        let mut i = 0usize;
        while i < 0x2000 {
            let magic = u16::from_ne_bytes([buffer[i + 0x40], buffer[i + 0x41]]);
            if magic == 0xffff { i += 0x400; continue; }
            if magic != 0x4c6b { i += 0x400; continue; }
            let gen = u32::from_ne_bytes(buffer[i + 0x38..i + 0x3C].try_into().unwrap());
            if generation < gen {
                generation = gen;
                selected = Some(i + 0x40);
            }
            i += 0x400;
        }
        locker_offset = match selected { Some(o) => o, None => return };
    }

    util::buffer_printf("h2fmi: Found Plog\r\n");
    for i in 0..32 {
        EMF[i] = 0;
        DKey[i] = 0;
    }
    let mut emf_found = false;
    let mut dkey_found = false;
    loop {
        if locker_offset + 8 > buffer.len() { break; }
        let length = u16::from_ne_bytes([
            buffer[locker_offset + 2], buffer[locker_offset + 3]]) as usize;
        if length == 0 || (dkey_found && emf_found) { break; }
        let identifier: [u8; 4] = buffer[locker_offset + 4..locker_offset + 8]
            .try_into().unwrap();

        if &identifier[..3] == b"yek" {
            dkey_found = true;
            util::buffer_printf("h2fmi: Found Dkey\r\n");
            let key_off = locker_offset + 8;
            if key_off < buffer.len() {
                let end = key_off.saturating_add(length).min(buffer.len());
                let mut dkey = DKey;
                aes_835_unwrap_key(&mut dkey, &buffer[key_off..end], None);
                DKey = dkey;
            }
        }

        if &identifier[..3] == b"!FM" {
            emf_found = true;
            util::buffer_printf("h2fmi: Found EMF\r\n");
            let key_off = locker_offset + 8;
            if key_off + 4 <= buffer.len() {
                let emf_len = u32::from_ne_bytes(
                    buffer[key_off..key_off + 4].try_into().unwrap()) as usize;
                let copy_len = emf_len.min(32).min(buffer.len().saturating_sub(key_off + 4));
                let mut emf = EMF;
                for i in 0..copy_len { emf[i] = buffer[key_off + 4 + i]; }
                aes_89B_decrypt(&mut emf, None);
                EMF = emf;
            }
        }

        if &identifier[..] == b"MVwL" {
            emf_found = true;
            util::buffer_printf("h2fmi: Found LwVM\r\n");
            let key_off = locker_offset + 8;
            if key_off < buffer.len() {
                let end = key_off.saturating_add(length).min(buffer.len());
                aes_89B_decrypt(&mut buffer[key_off..end], None);
            }
            if key_off + 48 + 32 <= buffer.len() {
                EMF.copy_from_slice(&buffer[key_off + 48..key_off + 80]);
            } else if key_off + 48 < buffer.len() {
                let avail = (buffer.len() - (key_off + 48)).min(32);
                EMF[..avail].copy_from_slice(&buffer[key_off + 48..key_off + 48 + avail]);
            }
        }

        let next = (locker_offset + 8).saturating_add(length);
        if next <= locker_offset { break; }
        locker_offset = next;
    }
}

unsafe fn h2fmi_init_device() {
    let dev = H2FMI_DEVICE.get_or_insert_with(NandDevice::new);
    dev.name = "NAND".to_string();
    dev.fourcc = crate::fourcc(b"NAND");
    dev.read_single_page = Some(h2fmi_device_read_single_page);
    dev.write_single_page = Some(h2fmi_device_write_single_page);
    dev.erase_single_block = Some(h2fmi_device_erase_single_block);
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

    let dev = H2FMI_DEVICE.as_mut().unwrap();
    let mut vfl_opt = H2FMI_VFL_DEVICE.take();
    let ret = vfl::vfl_detect(
        &mut vfl_opt,
        dev,
        VflSignatureStyle::New,
        crate::drivers::vfl_vfl::allocate,
        crate::drivers::vfl_vsvfl::allocate,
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
    let ret = ftl::ftl_detect_with(&mut ftl_opt, vfl_dev,
        crate::drivers::ftl_yaftl::ftl_yaftl_ftl_device);
    H2FMI_FTL_DEVICE = ftl_opt;
    if failed(ret) {
        util::buffer_printf("fmi: Failed to open FTL!\r\n");
        return;
    }

    h2fmi_get_encryption_keys();
}

pub fn h2fmi_init() {
    unsafe {
        for i in 0..28 {
            H2FMI_DMA_STATE[i] = DMA_STATE_DEFAULT;
        }
        H2FMI_DMA_STATE_INITIALIZED = 0;

        let fmi0 = core::ptr::addr_of_mut!(FMI0);
        let fmi1 = core::ptr::addr_of_mut!(FMI1);
        h2fmi_init_bus(fmi0);
        h2fmi_init_bus(fmi1);

        let mut buff1 = vec![0u8; H2FMI_CHIPID_LENGTH_USIZE * H2FMI_CHIP_COUNT_USIZE * 2];
        let buff1_ptr = buff1.as_mut_ptr();
        let buff2_ptr = buff1_ptr.add(H2FMI_CHIPID_LENGTH_USIZE * H2FMI_CHIP_COUNT_USIZE);
        h2fmi_reset_and_read_chipids(fmi0, buff1_ptr, 0);
        h2fmi_reset_and_read_chipids(fmi1, buff2_ptr, 0);

        let ppn = buff1.len() >= 5 && &buff1[0..4] == b"PPN\x01" && buff1[4] == 0;
        if ppn {
            util::buffer_printf("fmi: PPN Device Detected\n");
            isPPN = 1;
            return;
        }

        h2fmi_check_chipid(fmi0, buff1_ptr, buff1_ptr, 0);
        h2fmi_check_chipid(fmi1, buff2_ptr, buff1_ptr, 0);

        let mut busses = [null_mut::<H2fmiStruct>(); H2FMI_CHIP_COUNT_USIZE];
        for i in 0..H2FMI_CHIP_COUNT_USIZE {
            if ((*fmi1).bitmap & (1u32 << i)) != 0 {
                core::ptr::copy_nonoverlapping(
                    buff2_ptr.add(i * H2FMI_CHIPID_LENGTH_USIZE),
                    buff1_ptr.add(i * H2FMI_CHIPID_LENGTH_USIZE),
                    H2FMI_CHIPID_LENGTH_USIZE);
                busses[i] = fmi1;
            } else if ((*fmi0).bitmap & (1u32 << i)) != 0 {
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
        let some_array = core::slice::from_raw_parts(info.some_array, 3);

        for fmi in [fmi0, fmi1] {
            (*fmi).is_ppn = 0;
            (*fmi).blocks_per_ce = ci.blocks_per_ce as u32;
            (*fmi).banks_per_ce_vfl = 1;
            (*fmi).bbt_format = (ci.bytes_per_page >> 10) as u32;
            (*fmi).pages_per_block = ci.pages_per_block as u32;
            (*fmi).bytes_per_spare = ci.bytes_per_spare as u32;
            (*fmi).ecc_bytes = some_array[1];
            (*fmi).meta_per_logical_page = some_array[0];
            (*fmi).bytes_per_page = ci.bytes_per_page as u32;
            (*fmi).banks_per_ce = ci.banks_per_ce as u32;

            let ecc_bits = h2fmi_calculate_ecc_bits(fmi);
            (*fmi).ecc_bits = ecc_bits;
            if ecc_bits > 8 {
                let z = ((((ecc_bits as u64) << 3).wrapping_mul(0x66666667)) >> 34) as i8;
                (*fmi).ecc_tag = z;
            } else {
                (*fmi).ecc_tag = 8;
            }
            (*fmi).page_size = ((((*fmi).ecc_bits & 0x1F) as u32) << 3) | 5;
            (*fmi).unk40 = (*fmi).bbt_format | 0x40000
                | (((*fmi).ecc_bytes & 0x3F) << 25)
                | (((*fmi).ecc_bytes & 0x3F) << 19);
            util::buffer_printf(&format!(
                "fmi: eccfmt=0x{:08x}, pagefmt=0x{:08x}.\n",
                (*fmi).page_size, (*fmi).unk40));
        }

        let some_mask = &*info.some_mask;
        let ti = &*info.timing_info;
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

        let geom = core::ptr::addr_of_mut!(h2fmi_geometry);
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

        if ((*geom).blocks_per_ce & ((*geom).blocks_per_ce).wrapping_sub(1)) == 0 {
            (*geom).bank_address_space = (*geom).blocks_per_bank;
            (*geom).total_block_space = (*geom).blocks_per_ce;
            (*geom).unk1A = (*geom).blocks_per_ce;
        } else {
            let bank_address_space = util::next_power_of_two((*geom).blocks_per_bank as u32);
            (*geom).bank_address_space = bank_address_space as u16;
            (*geom).total_block_space = (((*geom).banks_per_ce as u32)
                .wrapping_sub(1)
                .wrapping_mul(bank_address_space)
                .wrapping_add((*geom).blocks_per_bank as u32)) as u16;
            (*geom).unk1A = bank_address_space as u16;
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
            (*geom).unk1C = ci.unk7;
            (*geom).vendor_type = (*info.board_info).vendor_type;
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
            fmi_write(fmi, OFF_UNKREG1, t_val);
            util::buffer_printf(&format!("fmi: tVal 0x{:08x}.\n", t_val));
        }

        h2fmi_init_virtual_physical_map();

        let mut val = 0x50F4546Au32;
        for i in 0..256usize {
            val = 0x19660Du32.wrapping_mul(val).wrapping_add(0x3C6EF35F);
            for _j in 1..763 {
                val = 0x19660Du32.wrapping_mul(val).wrapping_add(0x3C6EF35F);
            }
            H2FMI_HASH_TABLE[i] = val;
        }

        util::buffer_printf(&format!(
            "fmi: Initialized NAND memory! {} bytes per page, {} pages per block, {} blocks per CE.\r\n",
            (*fmi0).bytes_per_page, (*geom).pages_per_block, (*geom).blocks_per_ce));

        drop(info);
        h2fmi_init_device();
        drop(buff1);
    }
}


/* ------------------------------------------------------------------------- */
/* Shell commands                                                            */
/* ------------------------------------------------------------------------- */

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
            "Usage: {} [ce] [page] [data] [metadata] [buf1] [buf2] [disable_aes]\r\n",
            argv[0]));
        return EINVAL;
    }
    let ce = util::parse_number_u32(&argv[1]);
    let page = util::parse_number_u32(&argv[2]);
    let data = util::parse_number_u32(&argv[3]);
    let meta = util::parse_number_u32(&argv[4]);
    let buf1 = util::parse_number_u32(&argv[5]);
    let buf2 = util::parse_number_u32(&argv[6]);
    let flag = util::parse_number_u32(&argv[7]);

    unsafe {
        h2fmi_read_single_page(ce, page, data as *mut u8, meta as *mut u8,
            buf1 as *mut u8, buf2 as *mut u8, flag)
    }
}

fn cmd_nand_dump(argv: &[String]) -> u32 {
    if argv.len() < 5 {
        util::buffer_printf(&format!(
            "Usage: {} [ce] [page] [end_page] [data]\r\n", argv[0]));
        return EINVAL;
    }
    unsafe {
        let page_size = (h2fmi_geometry.bbt_format as u32) << 10;
        let spare_size = h2fmi_geometry.meta_per_logical_page;
        let total_size = page_size.wrapping_add(spare_size).wrapping_add(1);
        let ce = util::parse_number_u32(&argv[1]);
        let start = util::parse_number_u32(&argv[2]);
        let end = util::parse_number_u32(&argv[3]);
        let mut ptr = util::parse_number_u32(&argv[4]) as *mut u8;
        if end < start {
            return EINVAL;
        }
        let mut i = start;
        while i < end {
            let ret = h2fmi_read_single_page(ce, i,
                ptr.add(1), ptr.add((page_size + 1) as usize), null_mut(), null_mut(), 1);
            if ret == ENOENT {
                *ptr = b'0';
                core::ptr::write_bytes(ptr.add(1), 0, (total_size - 1) as usize);
            } else {
                *ptr = b'1';
            }
            ptr = ptr.add(total_size as usize);
            i += 1;
        }
    }
    SUCCESS
}

fn cmd_nand_write(argv: &[String]) -> u32 {
    if argv.len() < 6 {
        util::buffer_printf(&format!(
            "Usage: {} [ce] [page] [data] [metadata] [disable_aes]\r\n", argv[0]));
        return EINVAL;
    }
    let ce = util::parse_number_u32(&argv[1]);
    let page = util::parse_number_u32(&argv[2]);
    let data = util::parse_number_u32(&argv[3]);
    let meta = util::parse_number_u32(&argv[4]);
    let flag = util::parse_number_u32(&argv[5]);
    unsafe {
        h2fmi_write_single_page(ce, page, data as *mut u8, meta as *mut u8, flag as u8)
    }
}

fn cmd_nand_write_bootpage(argv: &[String]) -> u32 {
    if argv.len() < 4 {
        util::buffer_printf(&format!(
            "Usage: {} [ce] [page] [data]\r\n", argv[0]));
        return EINVAL;
    }
    let ce = util::parse_number_u32(&argv[1]);
    let page = util::parse_number_u32(&argv[2]);
    let data = util::parse_number_u32(&argv[3]);
    unsafe { h2fmi_write_bootpage(ce as u16, page, data as *mut u8) }
}

fn cmd_nand_erase(argv: &[String]) -> u32 {
    if argv.len() < 3 {
        util::buffer_printf(&format!(
            "Usage: {} [ce] [block]\r\n", argv[0]));
        return EINVAL;
    }
    let ce = util::parse_number_u32(&argv[1]);
    let block = util::parse_number_u32(&argv[2]);
    unsafe { h2fmi_erase_single_block(ce as u16, block as u16) }
}

fn cmd_vfl_read(argv: &[String]) -> u32 {
    if argv.len() < 6 {
        util::buffer_printf(&format!(
            "Usage: {} [page] [data] [metadata] [empty_ok] [disable_aes]\r\n",
            argv[0]));
        return EINVAL;
    }
    let page = util::parse_number_u32(&argv[1]);
    let data = util::parse_number_u32(&argv[2]);
    let meta = util::parse_number_u32(&argv[3]);
    let empty_ok = util::parse_number_u32(&argv[4]);
    let disable_aes = util::parse_number_u32(&argv[5]);

    unsafe {
        let (page_len, meta_len) = {
            let g = &*core::ptr::addr_of!(h2fmi_geometry);
            (g.bytes_per_page as usize, g.meta_per_logical_page as usize)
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
        vfl::vfl_read_single_page(vfl_dev, page, data_buf, meta_buf,
            empty_ok as i32, None, disable_aes)
    }
}

fn cmd_vfl_erase(argv: &[String]) -> u32 {
    util::buffer_printf("Disabled for now.\r\n");
    return 0;
    #[allow(unreachable_code)]
    {
        if argv.len() < 3 {
            util::buffer_printf(&format!(
                "Usage: {} [block] [replace if bad]\r\n", argv[0]));
            return EINVAL;
        }
        let block = util::parse_number_u32(&argv[1]);
        let replace = util::parse_number_u32(&argv[2]);
        unsafe {
            let vfl_dev = match H2FMI_VFL_DEVICE.as_mut() {
                Some(v) => v,
                None => return ENOENT,
            };
            vfl::vfl_erase_single_block(vfl_dev, block, replace as i32)
        }
    }
}

fn cmd_ftl_read(argv: &[String]) -> u32 {
    if argv.len() < 3 {
        util::buffer_printf(&format!(
            "Usage: {} [page] [data]\r\n", argv[0]));
        return EINVAL;
    }
    let page = util::parse_number_u32(&argv[1]);
    let data = util::parse_number_u32(&argv[2]);
    unsafe {
        let len = h2fmi_geometry.bytes_per_page as usize;
        let ftl_dev = match H2FMI_FTL_DEVICE.as_mut() {
            Some(f) => f,
            None => return ENOENT,
        };
        let data_buf = addr_slice_checked(data, len);
        ftl::ftl_read_single_page(ftl_dev, page, data_buf)
    }
}

fn cmd_ftl_write(argv: &[String]) -> u32 {
    if argv.len() < 3 {
        util::buffer_printf(&format!(
            "Usage: {} [page] [data]\r\n", argv[0]));
        return EINVAL;
    }
    let page = util::parse_number_u32(&argv[1]);
    let data = util::parse_number_u32(&argv[2]);
    unsafe {
        let len = h2fmi_geometry.bytes_per_page as usize;
        let ftl_dev = match H2FMI_FTL_DEVICE.as_mut() {
            Some(f) => f,
            None => return ENOENT,
        };
        let data_buf = addr_slice_checked(data, len);
        let ret = ftl::ftl_write_single_page(ftl_dev, page, data_buf);
        util::buffer_printf(&format!(
            "ftl: Command completed with result 0x{:08x}.\r\n", ret));
    }
    SUCCESS
}

fn cmd_ftl_flush(_argv: &[String]) -> u32 {
    crate::drivers::ftl_yaftl::yaftl_flush();
    util::buffer_printf("ftl: Command completed.\r\n");
    SUCCESS
}

fn cmd_emf_enable(argv: &[String]) -> u32 {
    if argv.len() < 2 {
        util::buffer_printf(&format!("Usage: {} [enable]", argv[0]));
        return EINVAL;
    }
    h2fmi_set_emf(util::parse_number_u32(&argv[1]), 0);
    util::buffer_printf("h2fmi: set emf setting\r\n");
    0
}

pub fn register_commands() {
    let cmds = [
        crate::commands::OpibCommand {
            name: "nand_read",
            description: "H2FMI NAND read single page",
            routine: cmd_nand_read,
        },
        crate::commands::OpibCommand {
            name: "nand_dump",
            description: "Dump NAND",
            routine: cmd_nand_dump,
        },
        crate::commands::OpibCommand {
            name: "nand_write",
            description: "H2FMI NAND write single page",
            routine: cmd_nand_write,
        },
        crate::commands::OpibCommand {
            name: "nand_write_bootpage",
            description: "H2FMI NAND write single bootpage",
            routine: cmd_nand_write_bootpage,
        },
        crate::commands::OpibCommand {
            name: "nand_erase",
            description: "H2FMI NAND erase single block",
            routine: cmd_nand_erase,
        },
        crate::commands::OpibCommand {
            name: "vfl_read",
            description: "VFL read single page",
            routine: cmd_vfl_read,
        },
        crate::commands::OpibCommand {
            name: "vfl_erase",
            description: "VFL erase single block",
            routine: cmd_vfl_erase,
        },
        crate::commands::OpibCommand {
            name: "ftl_read",
            description: "FTL read single page",
            routine: cmd_ftl_read,
        },
        crate::commands::OpibCommand {
            name: "ftl_write",
            description: "FTL write single page",
            routine: cmd_ftl_write,
        },
        crate::commands::OpibCommand {
            name: "ftl_flush",
            description: "FTL flush",
            routine: cmd_ftl_flush,
        },
        crate::commands::OpibCommand {
            name: "emf_enable",
            description: "EMF enable",
            routine: cmd_emf_enable,
        },
    ];
    crate::commands::register_commands(&cmds);
}

