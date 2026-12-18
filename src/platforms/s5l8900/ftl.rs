//! Faithful port of `plat-s5l8900/ftl.c` (VFL/FTL layer).
//!
//! The on-flash structures, algorithms and public entry points mirror the C
//! implementation.

#![allow(non_snake_case)]


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::nand::*;
use core::sync::atomic::{AtomicBool, Ordering};

pub const FTL_ID_V1: u32 = 0x4330_3033;
pub const FTL_ID_V2: u32 = 0x4330_3034;
pub const FTL_ID_V3: u32 = 0x4330_3035;
pub const ERROR_INPUT: i32 = 0x8003_0000u32 as i32;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VFLCxt {
    pub usn_inc: u32,
    pub ftl_ctrl_block: [u16; 3],
    pub unk1: [u8; 2],
    pub usn_dec: u32,
    pub active_cxt_block: u16,
    pub next_cxt_page: u16,
    pub unk2: [u8; 2],
    pub field_16: u16,
    pub field_18: u16,
    pub num_reserved_blocks: u16,
    pub reserved_block_pool_start: u16,
    pub total_reserved_blocks: u16,
    pub reserved_block_pool_map: [u16; 0x334],
    pub bad_block_table: [u8; 0x11A],
    pub vfl_cxt_block: [u16; 4],
    pub remapping_scheduled_start: u16,
    pub unk3: [u8; 0x4C],
    pub checksum1: u32,
    pub checksum2: u32,
}

impl Default for VFLCxt {
    fn default() -> Self {
        VFLCxt {
            usn_inc: 0,
            ftl_ctrl_block: [0; 3],
            unk1: [0; 2],
            usn_dec: 0,
            active_cxt_block: 0,
            next_cxt_page: 0,
            unk2: [0; 2],
            field_16: 0,
            field_18: 0,
            num_reserved_blocks: 0,
            reserved_block_pool_start: 0,
            total_reserved_blocks: 0,
            reserved_block_pool_map: [0; 0x334],
            bad_block_table: [0; 0x11A],
            vfl_cxt_block: [0; 4],
            remapping_scheduled_start: 0,
            unk3: [0; 0x4C],
            checksum1: 0,
            checksum2: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FTLCxtLog {
    pub usn: u32,
    pub w_vbn: u16,
    pub w_lbn: u16,
    pub w_page_offsets: *mut u16,
    pub pages_used: u16,
    pub pages_current: u16,
    pub is_sequential: u32,
}

impl Default for FTLCxtLog {
    fn default() -> Self {
        FTLCxtLog {
            usn: 0,
            w_vbn: 0xFFFF,
            w_lbn: 0xFFFF,
            w_page_offsets: core::ptr::null_mut(),
            pages_used: 0,
            pages_current: 0,
            is_sequential: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FTLCxtElement2 {
    pub field_0: u16,
    pub field_2: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FTLCxt {
    pub usn_dec: u32,
    pub nextblockusn: u32,
    pub w_num_of_free_vb: u16,
    pub next_free_idx: u16,
    pub swap_counter: u16,
    pub aw_free_vb: [u16; 20],
    pub field_36: u16,
    pub pages_for_paw_map_table: [u32; 18],
    pub pages_for_paw_erase_counter_table: [u32; 36],
    pub pages_for_w_page_offsets: [u32; 34],
    pub paw_map_table: *mut u16,
    pub paw_erase_counter_table: *mut u16,
    pub w_page_offsets: *mut u16,
    pub p_log: [FTLCxtLog; 18],
    pub erase_counter_pages_dirty: u32,
    pub unk3: u16,
    pub ftl_ctrl_block: [u16; 3],
    pub ftl_ctrl_page: u32,
    pub clean: u32,
    pub pages_for_paw_read_counter_table: [u32; 36],
    pub paw_read_counter_table: *mut u16,
    pub elements2: [FTLCxtElement2; 5],
    pub field_3c8: u32,
    pub total_read_count: u32,
    pub page_for_ftl_counts_table: u32,
    pub has_ftl_counts_table: u32,
    pub field_3d8: [u8; 0x420],
    pub version_lower: u32,
    pub version_upper: u32,
}

impl Default for FTLCxt {
    fn default() -> Self {
        FTLCxt {
            usn_dec: 0,
            nextblockusn: 0,
            w_num_of_free_vb: 0,
            next_free_idx: 0,
            swap_counter: 0,
            aw_free_vb: [0; 20],
            field_36: 0,
            pages_for_paw_map_table: [0; 18],
            pages_for_paw_erase_counter_table: [0; 36],
            pages_for_w_page_offsets: [0; 34],
            paw_map_table: core::ptr::null_mut(),
            paw_erase_counter_table: core::ptr::null_mut(),
            w_page_offsets: core::ptr::null_mut(),
            p_log: [FTLCxtLog::default(); 18],
            erase_counter_pages_dirty: 0,
            unk3: 0,
            ftl_ctrl_block: [0; 3],
            ftl_ctrl_page: 0,
            clean: 0,
            pages_for_paw_read_counter_table: [0; 36],
            paw_read_counter_table: core::ptr::null_mut(),
            elements2: [FTLCxtElement2::default(); 5],
            field_3c8: 0,
            total_read_count: 0,
            page_for_ftl_counts_table: 0,
            has_ftl_counts_table: 0,
            field_3d8: [0; 0x420],
            version_lower: 0,
            version_upper: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct VFLData1Type {
    pub data: [u64; 9],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FTLCountsTableType {
    pub total_pages_written: u64,
    pub total_pages_read: u64,
    pub total_writes: u64,
    pub total_reads: u64,
    pub compact_scattered_count: u64,
    pub copy_merge_while_full_count: u64,
    pub copy_merge_while_not_full_count: u64,
    pub simple_merge_count: u64,
    pub block_swap_count: u64,
    pub ftl_restores_count: u64,
    pub field_50: u64,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FTLStruct {
    FTLCountsTableSID = 0x0100_0200,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VFLStruct {
    VFLData1SID = 0x0200_0200,
    VFLData5SID = 0x0200_0500,
}

pub static HAS_FTL_INIT: AtomicBool = AtomicBool::new(false);
pub static mut GLOBAL_FTL_HAS_BEEN_RESTORED: i32 = 0;
pub static mut CLEAN_FREE_VB: bool = false;

static mut GEOMETRY: *mut NANDData = core::ptr::null_mut();
static mut FTL_DATA: *mut NANDFTLData = core::ptr::null_mut();

static mut VFL_DATA1: VFLData1Type = VFLData1Type { data: [0; 9] };
static mut VFL_DATA5: [u8; 0xF8] = [0; 0xF8];
static mut FTL_COUNTS_TABLE: FTLCountsTableType = FTLCountsTableType {
    total_pages_written: 0,
    total_pages_read: 0,
    total_writes: 0,
    total_reads: 0,
    compact_scattered_count: 0,
    copy_merge_while_full_count: 0,
    copy_merge_while_not_full_count: 0,
    simple_merge_count: 0,
    block_swap_count: 0,
    ftl_restores_count: 0,
    field_50: 0,
};

static mut VFL_CXT: *mut VFLCxt = core::ptr::null_mut();
static mut VFL_CXT_BANKS: usize = 0;
static mut BBT_AREA: *mut u8 = core::ptr::null_mut();
static mut SCATTERED_PAGE_NUMBER_BUFFER: *mut u32 = core::ptr::null_mut();
static mut SCATTERED_BANK_NUMBER_BUFFER: *mut u16 = core::ptr::null_mut();
static mut CUR_VFL_USN_INC: u32 = 0;

static mut FTL_CXT: *mut FTLCxt = core::ptr::null_mut();
static mut FTL_CXT_BUFFER: *mut FTLCxt = core::ptr::null_mut();
static mut FTL_SPARE_BUFFER: *mut SpareData = core::ptr::null_mut();
static mut SCATTERED_VIRTUAL_PAGE_NUMBER_BUFFER: *mut u32 = core::ptr::null_mut();
static mut STORE_CXT: *mut u8 = core::ptr::null_mut();
static mut NUM_PAGES_TO_WRITE_IN_STORE_CXT: i32 = 0;

#[inline]
unsafe fn geom() -> *mut NANDData {
    if GEOMETRY.is_null() {
        GEOMETRY = nand_get_geometry();
    }
    GEOMETRY
}

#[inline]
unsafe fn ftldata() -> *mut NANDFTLData {
    if FTL_DATA.is_null() {
        FTL_DATA = nand_get_ftl_data();
    }
    FTL_DATA
}

#[inline]
unsafe fn g_bytes_per_page() -> usize { (*geom()).bytes_per_page as usize }
#[inline]
unsafe fn g_bytes_per_spare() -> usize { (*geom()).bytes_per_spare as usize }
#[inline]
unsafe fn g_pages_per_block() -> i32 { (*geom()).pages_per_block as i32 }
#[inline]
unsafe fn g_pages_per_su() -> i32 { (*geom()).pages_per_su_blk as i32 }
#[inline]
unsafe fn g_banks() -> i32 { (*geom()).banks_total as i32 }
#[inline]
unsafe fn g_user_su() -> i32 { (*geom()).user_su_blks_total as i32 }
#[inline]
unsafe fn g_blocks_per_bank() -> i32 { (*geom()).blocks_per_bank as i32 }

/// Leak a zeroed, 8-byte aligned buffer into the global arena (like a
/// persistent `malloc` in the C driver).
unsafe fn leak_words(bytes: usize) -> *mut u8 {
    let words = (bytes + 7) / 8;
    let v: &'static mut [u64] = Box::leak(vec![0u64; words.max(1)].into_boxed_slice());
    v.as_mut_ptr() as *mut u8
}

#[allow(dead_code)]
unsafe fn leak_u16_ff(count: usize) -> *mut u16 {
    let v: &'static mut [u16] = Box::leak(vec![0xFFFFu16; count.max(1)].into_boxed_slice());
    v.as_mut_ptr()
}

unsafe fn leak_u16_zero(count: usize) -> *mut u16 {
    let v: &'static mut [u16] = Box::leak(vec![0u16; count.max(1)].into_boxed_slice());
    v.as_mut_ptr()
}

unsafe fn leak_u32(count: usize) -> *mut u32 {
    let v: &'static mut [u32] = Box::leak(vec![0u32; count.max(1)].into_boxed_slice());
    v.as_mut_ptr()
}

unsafe fn leak_spares(count: usize) -> *mut SpareData {
    let v: &'static mut [SpareData] = Box::leak(vec![SpareData::default(); count.max(1)].into_boxed_slice());
    v.as_mut_ptr()
}

/// Fill memory like `memset`.
#[inline]
unsafe fn memset(dst: *mut u8, value: u8, count: usize) {
    if count != 0 && !dst.is_null() {
        core::ptr::write_bytes(dst, value, count);
    }
}

#[inline]
unsafe fn memcpy(dst: *mut u8, src: *const u8, count: usize) {
    if count != 0 && !dst.is_null() && !src.is_null() {
        core::ptr::copy_nonoverlapping(src, dst, count);
    }
}

#[inline]
#[allow(dead_code)]
unsafe fn inc_u16(p: *mut u16) -> u16 {
    let v = (*p).wrapping_add(1);
    *p = v;
    v
}

#[inline]
#[allow(dead_code)]
unsafe fn dec_u16(p: *mut u16) -> u16 {
    let v = (*p).wrapping_sub(1);
    *p = v;
    v
}

#[allow(dead_code)]
static mut BBT_BUF_TMP: [u8; 0] = [];

unsafe fn find_device_info_bbt(bank: i32, device_info_bbt: *mut u8) -> i32 {
    let mut page_words = vec![0u64; (g_bytes_per_page() + 7) / 8];
    let buffer = page_words.as_mut_ptr() as *mut u8;
    let blocks_per_bank = g_blocks_per_bank();
    let lowest_block = blocks_per_bank - (blocks_per_bank / 10);
    let mut block = blocks_per_bank - 1;
    while block >= lowest_block {
        let mut bad_block_count = 0;
        let mut page = 0;
        while page < g_pages_per_block() {
            if bad_block_count > 2 {
                break;
            }
            let ret = nand_read_alternate_ecc(bank, (block * g_pages_per_block()) + page, buffer);
            if ret != 0 {
                if ret == 1 {
                    bad_block_count += 1;
                }
                page += 1;
                continue;
            }
            let sig = b"DEVICEINFOBBT\0\0\0";
            let mut found = true;
            for i in 0..16usize {
                if *buffer.add(i) != sig[i] {
                    found = false;
                    break;
                }
            }
            if found {
                if !device_info_bbt.is_null() {
                    let count = u32::from_le((buffer.add(0x34) as *const u32).read_unaligned());
                    let max_avail = g_bytes_per_page().saturating_sub(0x38);
                    let n = (count as usize).min(max_avail);
                    memcpy(device_info_bbt, buffer.add(0x38), n);
                }
                return 1;
            }
            page += 1;
        }
        block -= 1;
    }
    0
}

unsafe fn has_device_info_bbt() -> i32 {
    let mut bank = 0;
    while bank < g_banks() {
        if find_device_info_bbt(bank, core::ptr::null_mut()) == 0 {
            return 0;
        }
        bank += 1;
    }
    1
}

unsafe fn vfl_init() -> i32 {
    VFL_DATA1.data = [0; 9];
    let banks = g_banks().max(0) as usize;
    if VFL_CXT.is_null() {
        let v: &'static mut [VFLCxt] = Box::leak(vec![VFLCxt::default(); banks.max(1)].into_boxed_slice());
        VFL_CXT = v.as_mut_ptr();
        VFL_CXT_BANKS = banks;
    }
    if BBT_AREA.is_null() {
        let n = ((g_blocks_per_bank() + 7) / 8).max(1) as usize;
        let v: &'static mut [u8] = Box::leak(vec![0u8; n].into_boxed_slice());
        BBT_AREA = v.as_mut_ptr();
    }
    if SCATTERED_PAGE_NUMBER_BUFFER.is_null() && SCATTERED_BANK_NUMBER_BUFFER.is_null() {
        let pages = g_pages_per_su().max(1) as usize;
        SCATTERED_PAGE_NUMBER_BUFFER = leak_u32(pages);
        SCATTERED_BANK_NUMBER_BUFFER = leak_u16_zero(pages);
    }
    if SCATTERED_PAGE_NUMBER_BUFFER.is_null() || SCATTERED_BANK_NUMBER_BUFFER.is_null() {
        return -1;
    }
    CUR_VFL_USN_INC = 0;
    0
}

unsafe fn ftl_init_internal() -> i32 {
    NUM_PAGES_TO_WRITE_IN_STORE_CXT = 0;
    let bytes_per_page = g_bytes_per_page();
    let user_su = g_user_su();
    let pages_per_su = g_pages_per_su();

    let mut pages_per_counter_table = ((user_su + 23) as usize * 2) / bytes_per_page;
    if (((user_su + 23) as usize * 2) % bytes_per_page) != 0 {
        pages_per_counter_table += 1;
    }
    let mut num_pages = pages_per_counter_table * 2;

    let mut pages_for_map_table = (user_su as usize * 2) / bytes_per_page;
    if ((user_su as usize * 2) % bytes_per_page) != 0 {
        pages_for_map_table += 1;
    }
    num_pages += pages_for_map_table;

    let mut pages_for_log_page_offsets = (pages_per_su as usize * 34) / bytes_per_page;
    if ((pages_per_su as usize * 34) % bytes_per_page) != 0 {
        pages_for_log_page_offsets += 1;
    }
    num_pages += pages_for_log_page_offsets + 2;
    NUM_PAGES_TO_WRITE_IN_STORE_CXT = num_pages as i32;

    if num_pages >= pages_per_su as usize {
        crate::util::buffer_printf("nand: error - FTL_NUM_PAGES_TO_WRITE_IN_STORECXT >= PAGES_PER_SUBLK\r\n");
        return -1;
    }

    let pages_per_simple_merge_buffer = pages_per_su / 8;
    if (pages_per_simple_merge_buffer * 2) >= pages_per_su {
        crate::util::buffer_printf("nand: error - (PAGES_PER_SIMPLE_MERGE_BUFFER * 2) >=  PAGES_PER_SUBLK\r\n");
        return -1;
    }

    memset(&mut FTL_COUNTS_TABLE as *mut _ as *mut u8, 0, 0x58);

    if FTL_CXT.is_null() {
        let p: &'static mut FTLCxt = Box::leak(Box::new(FTLCxt::default()));
        FTL_CXT = p as *mut FTLCxt;
        FTL_CXT_BUFFER = FTL_CXT;
        memset((*FTL_CXT).field_3d8.as_mut_ptr(), 0, 0x420);
    }

    (*FTL_CXT).erase_counter_pages_dirty = 0;

    (*FTL_CXT).paw_map_table = leak_u16_zero(user_su.max(0) as usize);
    (*FTL_CXT).w_page_offsets = leak_u16_zero((pages_per_su * 18).max(0) as usize);
    (*FTL_CXT).paw_erase_counter_table = leak_u16_zero((user_su + 23).max(0) as usize);
    (*FTL_CXT).paw_read_counter_table = leak_u16_zero((user_su + 23).max(0) as usize);

    FTL_SPARE_BUFFER = leak_spares(pages_per_su.max(0) as usize);

    if (pages_per_su / 8) >= NUM_PAGES_TO_WRITE_IN_STORE_CXT {
        NUM_PAGES_TO_WRITE_IN_STORE_CXT = pages_per_su / 8;
    }

    STORE_CXT = leak_words(bytes_per_page * NUM_PAGES_TO_WRITE_IN_STORE_CXT.max(0) as usize);
    SCATTERED_VIRTUAL_PAGE_NUMBER_BUFFER = leak_u32(pages_per_su.max(0) as usize);

    if (*FTL_CXT).paw_map_table.is_null()
        || (*FTL_CXT).w_page_offsets.is_null()
        || (*FTL_CXT).paw_erase_counter_table.is_null()
        || (*FTL_CXT).paw_read_counter_table.is_null()
        || FTL_SPARE_BUFFER.is_null()
        || STORE_CXT.is_null()
        || SCATTERED_VIRTUAL_PAGE_NUMBER_BUFFER.is_null()
    {
        return -1;
    }

    for i in 0..18usize {
        let offs = (*FTL_CXT).w_page_offsets.add(i * pages_per_su.max(0) as usize);
        (*FTL_CXT).p_log[i].w_page_offsets = offs;
        memset(offs as *mut u8, 0xFF, (pages_per_su * 2).max(0) as usize);
        (*FTL_CXT).p_log[i].is_sequential = 1;
        (*FTL_CXT).p_log[i].pages_used = 0;
        (*FTL_CXT).p_log[i].pages_current = 0;
    }
    0
}

unsafe fn nand_read_vfl_cxt_page(
    bank: i32,
    block: i32,
    page: i32,
    page_buffer: *mut u8,
    spare_buffer: *mut u8,
) -> i32 {
    for i in 0..8 {
        if nand_read(bank, (block * g_pages_per_block()) + page + i, page_buffer, spare_buffer, 1, 1) == 0 {
            let spare = &*(spare_buffer as *const SpareData);
            if spare.type2 == 0 && spare.type1 == 0x80 {
                return 1;
            }
        }
    }
    0
}

unsafe fn vfl_checksum(data: *const u8, size: i32, a: *mut u32, b: *mut u32) {
    let mut x = 0u32;
    let mut y = 0u32;
    let count = size / 4;
    let ptr = data as *const u32;
    for i in 0..count.max(0) {
        let word = ptr.add(i as usize).read_unaligned();
        x = x.wrapping_add(word);
        y ^= word;
    }
    *a = x.wrapping_add(0xAABBCCDD);
    *b = y ^ 0xAABBCCDD;
}

unsafe fn vfl_cxt_checksum_size(cxt: *mut VFLCxt) -> i32 {
    ((&mut (*cxt).checksum1) as *mut u32 as usize)
        .wrapping_sub(cxt as usize) as i32
}

unsafe fn vfl_gen_checksum(bank: i32) -> i32 {
    let cxt = VFL_CXT.add(bank as usize);
    let size = vfl_cxt_checksum_size(cxt);
    vfl_checksum(
        cxt as *const u8,
        size,
        &mut (*cxt).checksum1 as *mut u32,
        &mut (*cxt).checksum2 as *mut u32,
    );
    0
}

unsafe fn vfl_check_checksum(bank: i32) -> i32 {
    let cxt = VFL_CXT.add(bank as usize);
    let size = vfl_cxt_checksum_size(cxt);
    let mut checksum1 = 0u32;
    let mut checksum2 = 0u32;
    vfl_checksum(cxt as *const u8, size, &mut checksum1, &mut checksum2);
    if checksum1 == (*cxt).checksum1 {
        return 1;
    }
    if checksum2 != (*cxt).checksum2 {
        return 1;
    }
    0
}

unsafe fn vfl_store_cxt(bank: i32) -> i32 {
    let mut page_words = vec![0u64; (g_bytes_per_page() + 7) / 8];
    let mut spare_vec = vec![0u8; g_bytes_per_spare().max(12)];
    let page_buffer = page_words.as_mut_ptr() as *mut u8;
    let spare_data = spare_vec.as_mut_ptr() as *mut SpareData;

    let cxt = VFL_CXT.add(bank as usize);
    (*cxt).usn_dec = (*cxt).usn_dec.wrapping_sub(1);
    CUR_VFL_USN_INC = CUR_VFL_USN_INC.wrapping_add(1);
    (*cxt).usn_inc = CUR_VFL_USN_INC;
    (*cxt).next_cxt_page = (*cxt).next_cxt_page.wrapping_add(8);
    vfl_gen_checksum(bank);

    memset(spare_data as *mut u8, 0xFF, g_bytes_per_spare().max(12));
    (*spare_data).set_meta_usn_dec((*cxt).usn_dec);
    (*spare_data).type2 = 0;
    (*spare_data).type1 = 0x80;

    let sizeof_cxt = core::mem::size_of::<VFLCxt>();
    let bytes_per_page = g_bytes_per_page();
    for i in 0..8i32 {
        let index = (*cxt).active_cxt_block as usize;
        let block = (*cxt).vfl_cxt_block[index] as i32;
        let mut page = block * g_pages_per_block();
        page += (*cxt).next_cxt_page as i32 - 8 + i;
        memset(page_buffer, 0, bytes_per_page);
        memcpy(page_buffer, cxt as *const u8, sizeof_cxt.min(bytes_per_page));
        nand_write(bank, page, page_buffer, spare_data as *mut u8, 1);
    }

    let mut good = 0;
    for i in 0..8i32 {
        let index = (*cxt).active_cxt_block as usize;
        let block = (*cxt).vfl_cxt_block[index] as i32;
        let mut page = block * g_pages_per_block();
        page += (*cxt).next_cxt_page as i32 - 8 + i;
        if nand_read(bank, page, page_buffer, spare_data as *mut u8, 1, 1) != 0 {
            continue;
        }
        let mut equal = true;
        for j in 0..sizeof_cxt {
            if *page_buffer.add(j) != *(cxt as *const u8).add(j) {
                equal = false;
                break;
            }
        }
        if !equal {
            continue;
        }
        if (*spare_data).type2 == 0 && (*spare_data).type1 == 0x80 {
            good += 1;
        }
    }

    if good > 3 { 0 } else { -1 }
}

unsafe fn vfl_commit_cxt(bank: i32) -> i32 {
    let cxt = VFL_CXT.add(bank as usize);
    if ((*cxt).next_cxt_page as i32 + 8) <= g_pages_per_block() {
        if vfl_store_cxt(bank) == 0 {
            return 0;
        }
    }

    let current = (*cxt).active_cxt_block as u32;
    let mut block = current;
    loop {
        block = (block + 1) % 4;
        if block == current {
            break;
        }
        let mut i = 0;
        while i < 4 {
            if nand_erase(bank, (*cxt).vfl_cxt_block[block as usize] as i32) == 0 {
                break;
            }
            i += 1;
        }
        if i == 4 {
            continue;
        }
        (*cxt).active_cxt_block = block as u16;
        (*cxt).next_cxt_page = 0;
        if vfl_store_cxt(bank) == 0 {
            return 0;
        }
    }
    crate::util::buffer_printf("ftl: failed to commit VFL context!\r\n");
    -1
}

unsafe fn vfl_store_ftl_ctrl_block() -> i32 {
    for bank in 0..g_banks() {
        memcpy(
            (*VFL_CXT.add(bank as usize)).ftl_ctrl_block.as_mut_ptr() as *mut u8,
            (*FTL_CXT).ftl_ctrl_block.as_ptr() as *const u8,
            6,
        );
    }
    let banks = g_banks().max(1) as u32;
    vfl_commit_cxt((CUR_VFL_USN_INC % banks) as i32)
}

unsafe fn virtual_page_number_to_virtual_address(
    dw_vpn: u32,
    virtual_bank: *mut u16,
    virtual_block: *mut u16,
    virtual_page: *mut u16,
) {
    let banks = (*geom()).banks_total as u32;
    let pages_per_su = (*geom()).pages_per_su_blk as u32;
    let pages_per_block = (*geom()).pages_per_block as u32;
    *virtual_bank = (dw_vpn % banks) as u16;
    *virtual_block = (dw_vpn / pages_per_su) as u16;
    *virtual_page = ((dw_vpn / banks) % pages_per_block) as u16;
}

unsafe fn is_good_block(bad_block_table: *mut u8, virtual_block: u16) -> i32 {
    let index = (virtual_block / 8) as usize;
    let byte = *bad_block_table.add(index / 8);
    if ((byte >> (7 - (index % 8))) & 1) == 1 { 1 } else { 0 }
}

unsafe fn virtual_block_to_physical_block(virtual_bank: u16, virtual_block: u16) -> u16 {
    let cxt = VFL_CXT.add(virtual_bank as usize);
    if is_good_block((*cxt).bad_block_table.as_mut_ptr(), virtual_block) != 0 {
        return virtual_block;
    }
    let mut pw = 0i32;
    while pw < (*cxt).num_reserved_blocks as i32 {
        if (*cxt).reserved_block_pool_map[pw as usize] == virtual_block {
            if pw >= g_blocks_per_bank() {
                crate::util::buffer_printf("ftl: Destination physical block for remapping is greater than number of blocks per bank!");
            }
            return (*cxt).reserved_block_pool_start.wrapping_add(pw as u16);
        }
        pw += 1;
    }
    virtual_block
}

unsafe fn vfl_check_remap_scheduled(bank: i32, block: u16) -> i32 {
    let cxt = VFL_CXT.add(bank as usize);
    let start = (*cxt).remapping_scheduled_start as i32;
    let mut i = 0x333i32;
    while i > 0 && i > start {
        if (*cxt).reserved_block_pool_map[i as usize] == block {
            return 1;
        }
        i -= 1;
    }
    0
}

unsafe fn vfl_schedule_block_for_remap(bank: i32, block: u16) -> i32 {
    if vfl_check_remap_scheduled(bank, block) != 0 {
        return 1;
    }
    crate::util::buffer_printf(&format!(
        "ftl: attempting to schedule bank {}, block {} for remap!\r\n", bank, block));
    // Deliberately do nothing yet, matching the C implementation.
    0
}

pub unsafe fn vfl_set_good_block(bank: i32, block: u16, is_good: i32) {
    if VFL_CXT.is_null() || bank < 0 || bank >= g_banks() {
        return;
    }
    let cxt = VFL_CXT.add(bank as usize);
    let index = (block / 8) as usize;
    let bit = 1u8 << (7 - (index % 8));
    if is_good != 0 {
        (*cxt).bad_block_table[index / 8] |= bit;
    } else {
        (*cxt).bad_block_table[index / 8] &= !bit;
    }
}

pub fn vfl_remap_block(bank: i32, block: u16) -> u16 {
    unsafe {
        if bank < 0 || bank >= g_banks() || block as i32 >= g_blocks_per_bank() {
            return 0;
        }
        crate::util::buffer_printf(&format!(
            "ftl: attempting to remap bank {}, block {}\r\n", bank, block));
        // Deliberately abort here, matching the C implementation.
        let _ = block;
    }
    0
}

unsafe fn vfl_mark_remap_done(_bank: i32, _block: u16) {
    // Note: C passes no arguments to the format string; preserve that output.
    crate::util::buffer_printf("ftl: attempt to mark remap as done for bank %d, block %d\r\n");
}

pub fn vfl_erase(block: u16) -> i32 {
    unsafe {
        let block = block.wrapping_add((*ftldata()).field_4);
        let mut ret;
        let mut bank = 0;
        while bank < g_banks() {
            if vfl_check_remap_scheduled(bank, block) != 0 {
                let _ = vfl_remap_block(bank, block);
                vfl_mark_remap_done(bank, block);
                let _ = vfl_commit_cxt(bank);
            }
            let physical_block = virtual_block_to_physical_block(bank as u16, block);
            ret = -1;
            let mut i = 0;
            while i < 3 {
                ret = nand_erase(bank, physical_block as i32);
                if ret == 0 {
                    break;
                }
                i += 1;
            }
            if ret != 0 {
                crate::util::buffer_printf(&format!(
                    "ftl: block erase failed for bank {}, block {}\r\n", bank, block));
                return ret;
            }
            bank += 1;
        }
        0
    }
}

unsafe fn vfl_read_raw(
    virtual_page_number: u32,
    buffer: *mut u8,
    spare: *mut u8,
    empty_ok: i32,
    refresh_page: *mut i32,
) -> i32 {
    if !refresh_page.is_null() {
        *refresh_page = 0;
    }

    VFL_DATA1.data[1] = VFL_DATA1.data[1].wrapping_add(1);
    VFL_DATA1.data[4] = VFL_DATA1.data[4].wrapping_add(1);

    let dw_vpn = virtual_page_number.wrapping_add(
        ((*geom()).pages_per_su_blk as u32).wrapping_mul((*ftldata()).field_4 as u32),
    );
    if dw_vpn >= (*geom()).pages_total {
        crate::util::buffer_printf(&format!("ftl: dwVpn overflow: {}\r\n", dw_vpn));
        return ERROR_ARG;
    }
    if dw_vpn < (*geom()).pages_per_su_blk as u32 {
        crate::util::buffer_printf(&format!("ftl: dwVpn underflow: {}\r\n", dw_vpn));
    }

    let mut virtual_bank = 0u16;
    let mut virtual_block = 0u16;
    let mut virtual_page = 0u16;
    virtual_page_number_to_virtual_address(
        dw_vpn,
        &mut virtual_bank,
        &mut virtual_block,
        &mut virtual_page,
    );
    let physical_block = virtual_block_to_physical_block(virtual_bank, virtual_block);
    let page = physical_block as i32 * g_pages_per_block() + virtual_page as i32;

    let mut ret = nand_read(virtual_bank as i32, page, buffer, spare, 1, 1);
    if empty_ok == 0 && ret == ERROR_EMPTYBLOCK {
        ret = ERROR_NAND;
    }
    if !refresh_page.is_null() {
        if (((*geom()).field_2f as i32) <= 0 && ret == 0) || ret == ERROR_NAND {
            crate::util::buffer_printf(&format!(
                "ftl: setting refresh_page to TRUE due to the following factors: Geometry->field_2F = {:x}, ret = {}\r\n",
                (*geom()).field_2f, ret));
            *refresh_page = 1;
        }
    }
    if ret == ERROR_ARG || ret == ERROR_NAND {
        nand_bank_reset(virtual_bank as i32, 100);
        ret = nand_read(virtual_bank as i32, page, buffer, spare, 1, 1);
        if empty_ok == 0 && ret == ERROR_EMPTYBLOCK {
            return ERROR_NAND;
        }
        if ret == ERROR_ARG || ret == ERROR_NAND {
            return ret;
        }
    }
    if ret == ERROR_EMPTYBLOCK && !spare.is_null() {
        memset(spare, 0xFF, core::mem::size_of::<SpareData>());
    }
    ret
}

pub fn vfl_read(
    virtual_page_number: u32,
    buffer: &mut [u8],
    mut spare: Option<&mut [u8]>,
    empty_ok: i32,
    mut refresh: Option<&mut i32>,
) -> i32 {
    unsafe {
        let spare_ptr = match spare.as_deref_mut() {
            Some(s) => s.as_mut_ptr(),
            None => core::ptr::null_mut(),
        };
        let refresh_ptr = match refresh.as_deref_mut() {
            Some(r) => r as *mut i32,
            None => core::ptr::null_mut(),
        };
        vfl_read_raw(virtual_page_number, buffer.as_mut_ptr(), spare_ptr, empty_ok, refresh_ptr)
    }
}

unsafe fn vfl_write_raw(virtual_page_number: u32, buffer: *mut u8, spare: *mut u8) -> i32 {
    let dw_vpn = virtual_page_number.wrapping_add(
        ((*geom()).pages_per_su_blk as u32).wrapping_mul((*ftldata()).field_4 as u32),
    );
    if dw_vpn >= (*geom()).pages_total {
        crate::util::buffer_printf(&format!("ftl: dwVpn overflow: {}\r\n", dw_vpn));
        return ERROR_ARG;
    }
    if dw_vpn < (*geom()).pages_per_su_blk as u32 {
        crate::util::buffer_printf(&format!("ftl: dwVpn underflow: {}\r\n", dw_vpn));
    }

    let mut virtual_bank = 0u16;
    let mut virtual_block = 0u16;
    let mut virtual_page = 0u16;
    virtual_page_number_to_virtual_address(
        dw_vpn,
        &mut virtual_bank,
        &mut virtual_block,
        &mut virtual_page,
    );
    let physical_block = virtual_block_to_physical_block(virtual_bank, virtual_block);
    let page = physical_block as i32 * g_pages_per_block() + virtual_page as i32;

    let ret = nand_write(virtual_bank as i32, page, buffer, spare, 1);
    if ret == 0 {
        return 0;
    }

    let cxt = VFL_CXT.add(virtual_bank as usize);
    (*cxt).field_16 = (*cxt).field_16.wrapping_add(1);
    vfl_gen_checksum(virtual_bank as i32);
    vfl_schedule_block_for_remap(virtual_bank as i32, virtual_block);
    -1
}

pub fn vfl_write(
    virtual_page_number: u32,
    buffer: &mut [u8],
    mut spare: Option<&mut [u8]>,
) -> i32 {
    unsafe {
        let spare_ptr = match spare.as_deref_mut() {
            Some(s) => s.as_mut_ptr(),
            None => core::ptr::null_mut(),
        };
        vfl_write_raw(virtual_page_number, buffer.as_mut_ptr(), spare_ptr)
    }
}

unsafe fn vfl_read_multiple_pages_in_vb(
    logical_block: i32,
    logical_page: i32,
    count: i32,
    main: *mut u8,
    spare: *mut SpareData,
    refresh_page: *mut i32,
) -> i32 {
    let mut current_page = logical_page;
    let bytes_per_page = g_bytes_per_page();
    let mut i = 0;
    while i < count {
        let ret = vfl_read_raw(
            (logical_block * g_pages_per_su() + current_page) as u32,
            main.add(bytes_per_page * i as usize),
            spare.add(i as usize) as *mut u8,
            1,
            refresh_page,
        );
        current_page += 1;
        if ret != 0 {
            return 0;
        }
        i += 1;
    }
    1
}

unsafe fn vfl_read_scattered_pages_in_vb(
    virtual_page_number: *mut u32,
    count: i32,
    main: *mut u8,
    spare: *mut SpareData,
    refresh_page: *mut i32,
) -> i32 {
    VFL_DATA1.data[1] = VFL_DATA1.data[1].wrapping_add(count as u32 as u64);
    VFL_DATA1.data[4] = VFL_DATA1.data[4].wrapping_add(1);

    if !refresh_page.is_null() {
        *refresh_page = 0;
    }

    for i in 0..count.max(0) as usize {
        let dw_vpn = (*virtual_page_number.add(i)).wrapping_add(
            ((*geom()).pages_per_su_blk as u32).wrapping_mul((*ftldata()).field_4 as u32),
        );
        let mut virtual_bank = 0u16;
        let mut virtual_block = 0u16;
        let mut virtual_page = 0u16;
        virtual_page_number_to_virtual_address(
            dw_vpn,
            &mut virtual_bank,
            &mut virtual_block,
            &mut virtual_page,
        );
        *SCATTERED_BANK_NUMBER_BUFFER.add(i) = virtual_bank;
        let physical_block = virtual_block_to_physical_block(virtual_bank, virtual_block);
        *SCATTERED_PAGE_NUMBER_BUFFER.add(i) =
            (physical_block as u32) * (*geom()).pages_per_block as u32 + virtual_page as u32;
    }

    let ret = nand_read_multiple(
        SCATTERED_BANK_NUMBER_BUFFER,
        SCATTERED_PAGE_NUMBER_BUFFER,
        main,
        spare,
        count,
    );
    if ((*geom()).field_2f as i32) <= 0 && !refresh_page.is_null() {
        crate::util::buffer_printf("ftl: VFL_ReadScatteredPagesInVb mark page for refresh\r\n");
        *refresh_page = 1;
    }
    if ret != 0 { 0 } else { 1 }
}

unsafe fn vfl_get_ftl_ctrl_block() -> *mut u16 {
    let mut max = 0i32;
    let mut ftl_ctrl_block: *mut u16 = core::ptr::null_mut();
    for bank in 0..g_banks() {
        let cur = (*VFL_CXT.add(bank as usize)).usn_inc as i32;
        if max <= cur {
            max = cur;
            ftl_ctrl_block = (*VFL_CXT.add(bank as usize)).ftl_ctrl_block.as_mut_ptr();
        }
    }
    ftl_ctrl_block
}

unsafe fn vfl_open_impl() -> i32 {
    for bank in 0..g_banks() {
        if find_device_info_bbt(bank, BBT_AREA) == 0 {
            crate::util::buffer_printf("ftl: findDeviceInfoBBT failed\r\n");
            return -1;
        }
        if bank >= g_banks() {
            return -1;
        }

        let cur_cxt = VFL_CXT.add(bank as usize);
        let mut page_words = vec![0u64; (g_bytes_per_page() + 7) / 8];
        let mut spare_vec = vec![0u8; g_bytes_per_spare().max(12)];
        let page_buffer = page_words.as_mut_ptr() as *mut u8;
        let spare_buffer = spare_vec.as_mut_ptr() as *mut u8;

        let mut i = 1;
        while i < (*ftldata()).sys_su_blks as i32 {
            if (*BBT_AREA.add((i / 8) as usize) & (1 << (i & 0x7))) == 0 {
                i += 1;
                continue;
            }
            if nand_read_vfl_cxt_page(bank, i, 0, page_buffer, spare_buffer) != 0 {
                let page_cxt = page_buffer as *const VFLCxt;
                for j in 0..4 {
                    (*cur_cxt).vfl_cxt_block[j] = (*page_cxt).vfl_cxt_block[j];
                }
                break;
            }
            i += 1;
        }
        if i == (*ftldata()).sys_su_blks as i32 {
            crate::util::buffer_printf("ftl: cannot find readable VFLCxtBlock\r\n");
            return -1;
        }

        let mut min_usn = u32::MAX;
        let mut vfl_cxt_idx = 4usize;
        for j in 0..4usize {
            let block = (*cur_cxt).vfl_cxt_block[j];
            if block == 0xFFFF {
                continue;
            }
            if nand_read_vfl_cxt_page(bank, block as i32, 0, page_buffer, spare_buffer) != 0 {
                let spare = &*(spare_buffer as *const SpareData);
                let usn = spare.meta_usn_dec();
                if usn > 0 && usn <= min_usn {
                    min_usn = usn;
                    vfl_cxt_idx = j;
                }
            }
        }
        if vfl_cxt_idx == 4 {
            crate::util::buffer_printf("ftl: cannot find readable VFLCxtBlock index in spares\r\n");
            return -1;
        }

        let mut last = 0i32;
        let mut page = 8i32;
        while page < g_pages_per_block() {
            if nand_read_vfl_cxt_page(bank, (*cur_cxt).vfl_cxt_block[vfl_cxt_idx] as i32, page, page_buffer, spare_buffer) == 0 {
                break;
            }
            last = page;
            page += 8;
        }
        if nand_read_vfl_cxt_page(bank, (*cur_cxt).vfl_cxt_block[vfl_cxt_idx] as i32, last, page_buffer, spare_buffer) == 0 {
            crate::util::buffer_printf("ftl: cannot find readable VFLCxt\n");
            return -1;
        }

        memcpy(cur_cxt as *mut u8, page_buffer, core::mem::size_of::<VFLCxt>());
        if (*cur_cxt).usn_inc >= CUR_VFL_USN_INC {
            CUR_VFL_USN_INC = (*cur_cxt).usn_inc;
        }

        if vfl_check_checksum(bank) == 0 {
            crate::util::buffer_printf("ftl: VFLCxt has bad checksum\n");
            return -1;
        }
    }

    let ctrl = vfl_get_ftl_ctrl_block();
    let mut ftl_ctrl_buffer = [0u16; 3];
    if !ctrl.is_null() {
        for j in 0..3 {
            ftl_ctrl_buffer[j] = *ctrl.add(j);
        }
    }
    for bank in 0..g_banks() {
        let cxt = VFL_CXT.add(bank as usize);
        for j in 0..3 {
            (*cxt).ftl_ctrl_block[j] = ftl_ctrl_buffer[j];
        }
        vfl_gen_checksum(bank);
    }
    0
}

unsafe fn ftl_set_free_vb_internal(block: u16) -> i32 {
    let cxt = FTL_CXT;
    let next_free_vb = (((*cxt).next_free_idx as i32 + (*cxt).w_num_of_free_vb as i32) % 20) as usize;
    (*cxt).w_num_of_free_vb = (*cxt).w_num_of_free_vb.wrapping_add(1);

    let block_idx = block as usize;
    (*cxt).paw_erase_counter_table.add(block_idx).write((*cxt).paw_erase_counter_table.add(block_idx).read().wrapping_add(1));
    (*cxt).paw_read_counter_table.add(block_idx).write(0);

    if vfl_erase(block) != 0 {
        crate::util::buffer_printf("ftl: failed to release a virtual block from the pool\r\n");
        return 0;
    }

    (*cxt).aw_free_vb[next_free_vb] = block;
    1
}

pub fn ftl_set_free_vb(block: u16) -> i32 {
    unsafe { ftl_set_free_vb_internal(block) }
}

unsafe fn ftl_get_free_vb_internal(block: *mut u16) -> i32 {
    let cxt = FTL_CXT;
    let mut chosen_vb_idx = 20i32;
    let mut cur_free_idx = (*cxt).next_free_idx as i32;
    let mut smallest_ec = 0xFFFFu16;

    let mut i = 0;
    while i < (*cxt).w_num_of_free_vb as i32 {
        let idx = (cur_free_idx % 20) as usize;
        let free_vb = (*cxt).aw_free_vb[idx];
        if free_vb != 0xFFFF {
            let ec = (*cxt).paw_erase_counter_table.add(free_vb as usize).read();
            if ec < smallest_ec {
                smallest_ec = ec;
                chosen_vb_idx = cur_free_idx;
            }
        }
        cur_free_idx = (cur_free_idx + 1) % 20;
        i += 1;
    }

    if chosen_vb_idx > 19 {
        crate::util::buffer_printf("ftl: could not find a free vb!\r\n");
        return 0;
    }

    let chosen_vb = (*cxt).aw_free_vb[chosen_vb_idx as usize];
    if chosen_vb_idx != (*cxt).next_free_idx as i32 {
        let next_idx = (*cxt).next_free_idx as usize;
        let other = (*cxt).aw_free_vb[next_idx];
        (*cxt).aw_free_vb[chosen_vb_idx as usize] = other;
        (*cxt).aw_free_vb[next_idx] = chosen_vb;
    }

    if chosen_vb as i32 > g_user_su() + 23 {
        crate::util::buffer_printf("ftl: invalid free vb\r\n");
        return 0;
    }

    (*cxt).w_num_of_free_vb = (*cxt).w_num_of_free_vb.wrapping_sub(1);
    if (*cxt).w_num_of_free_vb > 19 {
        crate::util::buffer_printf("ftl: invalid freeVbn\r\n");
        return 0;
    }
    if (*cxt).next_free_idx > 19 {
        crate::util::buffer_printf("ftl: invalid vbListTail\r\n");
        return 0;
    }

    (*cxt).next_free_idx = ((*cxt).next_free_idx + 1) % 20;
    *block = chosen_vb;
    1
}

pub fn ftl_get_free_vb(block: &mut u16) -> i32 {
    unsafe { ftl_get_free_vb_internal(block as *mut u16) }
}

unsafe fn ftl_next_ctrl_page() -> i32 {
    let cxt = FTL_CXT;
    (*cxt).ftl_ctrl_page = (*cxt).ftl_ctrl_page.wrapping_add(1);
    if ((*cxt).ftl_ctrl_page % (*geom()).pages_per_su_blk as u32) != 0 {
        (*cxt).usn_dec = (*cxt).usn_dec.wrapping_sub(1);
        return 1;
    }

    let mut i = 0i32;
    while i < 3 {
        if (((*cxt).ftl_ctrl_block[i as usize] as u32 + 1) * (*geom()).pages_per_su_blk as u32)
            == (*cxt).ftl_ctrl_page
        {
            break;
        }
        i += 1;
    }
    let block_idx = ((i + 1) % 3) as usize;

    if ((*cxt).erase_counter_pages_dirty % 30) > 2 {
        let ctrl_block = (*cxt).ftl_ctrl_block[block_idx];
        crate::util::buffer_printf(&format!("ftl: reusing ctrl block at: {}\r\n", ctrl_block));
        (*cxt).erase_counter_pages_dirty = (*cxt).erase_counter_pages_dirty.wrapping_add(1);
        (*cxt).paw_erase_counter_table.add(ctrl_block as usize).write(
            (*cxt).paw_erase_counter_table.add(ctrl_block as usize).read().wrapping_add(1),
        );
        (*cxt).paw_read_counter_table.add(ctrl_block as usize).write(
            (*cxt).paw_read_counter_table.add(ctrl_block as usize).read().wrapping_add(1),
        );
        if vfl_erase(ctrl_block) != 0 {
            crate::util::buffer_printf(&format!(
                "ftl: next_ctrl_page failed to erase and markEC(0x{:X})\r\n", ctrl_block));
            return 0;
        }
        (*cxt).ftl_ctrl_page = ctrl_block as u32 * (*geom()).pages_per_su_blk as u32;
        (*cxt).usn_dec = (*cxt).usn_dec.wrapping_sub(1);
        return 1;
    } else {
        (*cxt).erase_counter_pages_dirty = (*cxt).erase_counter_pages_dirty.wrapping_add(1);
        let mut new_block = 0u16;
        if ftl_get_free_vb_internal(&mut new_block) == 0 {
            crate::util::buffer_printf("ftl: next_ctrl_page failed to get free VB\r\n");
            return 0;
        }
        crate::util::buffer_printf(&format!("ftl: allocated new ctrl block at: {}\r\n", new_block));
        let old_block = (*cxt).ftl_ctrl_block[block_idx];
        (*cxt).ftl_ctrl_block[block_idx] = new_block;
        (*cxt).ftl_ctrl_page = new_block as u32 * (*geom()).pages_per_su_blk as u32;

        if ftl_set_free_vb_internal(old_block) == 0 {
            crate::util::buffer_printf("ftl: next_ctrl_page failed to set free VB\r\n");
            return 0;
        }
        if vfl_store_ftl_ctrl_block() == 0 {
            (*cxt).usn_dec = (*cxt).usn_dec.wrapping_sub(1);
            return 1;
        } else {
            crate::util::buffer_printf("ftl: next_ctrl_page failed to store FTLCtrlBlock info in VFL\r\n");
            return 0;
        }
    }
}

unsafe fn determine_block_type(block: u16, highest_usn: *mut u32) -> i32 {
    let mut page_words = vec![0u64; (g_bytes_per_page() + 7) / 8];
    let mut spare_vec = vec![0u8; g_bytes_per_spare().max(12)];
    let page_buffer = page_words.as_mut_ptr() as *mut u8;
    let spare_data = spare_vec.as_mut_ptr() as *mut SpareData;
    let mut is_sequential = 1;

    let mut max = 0u32;
    let mut page = g_pages_per_su() - 1;
    while page >= 0 {
        let ret = vfl_read_raw(
            (block as i32 * g_pages_per_su() + page) as u32,
            page_buffer,
            spare_data as *mut u8,
            1,
            core::ptr::null_mut(),
        );
        if ret != 0 {
            page -= 1;
            continue;
        }
        let usn = (*spare_data).user_usn();
        if usn > max {
            max = usn;
        }
        if ((*spare_data).user_logical_page_number() % (*geom()).pages_per_su_blk as u32) != page as u32 {
            is_sequential = 0;
        }
        page -= 1;
    }

    *highest_usn = max;
    is_sequential
}

unsafe fn ftl_restore() -> i32 {
    let total_blocks = (g_user_su() + 23).max(0) as usize;
    let pages_per_su = g_pages_per_su().max(0) as usize;
    let mut block_map = vec![0u16; total_blocks];
    let mut is_empty = vec![0u8; total_blocks];
    let mut non_sequential = vec![0u8; total_blocks];
    let mut usn_a = vec![0u32; pages_per_su];
    let mut usn_b = vec![0u32; pages_per_su];
    let mut lpn_a = vec![0u32; pages_per_su];
    let mut lpn_b = vec![0u32; pages_per_su];
    let mut page_words = vec![0u64; (g_bytes_per_page() + 7) / 8];
    let mut spare_vec = vec![0u8; g_bytes_per_spare().max(12)];
    let page_buffer = page_words.as_mut_ptr() as *mut u8;
    let spare_data = spare_vec.as_mut_ptr() as *mut SpareData;

    let cxt = FTL_CXT;
    let aw_free_vb = (*cxt).aw_free_vb.as_mut_ptr();
    let paw_map_table = (*cxt).paw_map_table;
    let paw_erase_counter_table = (*cxt).paw_erase_counter_table;
    let paw_read_counter_table = (*cxt).paw_read_counter_table;
    let w_page_offsets = (*cxt).w_page_offsets;
    let p_log = (*cxt).p_log.as_mut_ptr();

    crate::util::buffer_printf("ftl: restore searching for latest FTL context...\r\n");

    let ftl_ctrl_ptr = vfl_get_ftl_ctrl_block();
    if ftl_ctrl_ptr.is_null() {
        crate::util::buffer_printf("ftl: restore could not get FTL control blocks from VFL!\r\n");
        return 0;
    }
    for i in 0..3 {
        (*cxt).ftl_ctrl_block[i] = *ftl_ctrl_ptr.add(i);
    }

    let mut ftl_ctrl_block = 0xFFFFu32;
    let mut min_usn_dec = u32::MAX;
    let mut ftl_cxt_found = false;
    for i in 0..3usize {
        let ret = vfl_read_raw(
            (g_pages_per_su() * (*cxt).ftl_ctrl_block[i] as i32) as u32,
            page_buffer,
            spare_data as *mut u8,
            1,
            core::ptr::null_mut(),
        );
        if ret != 0 {
            continue;
        }
        let type1 = (*spare_data).type1;
        if (type1 as i32 - 0x43) > 0x0C {
            continue;
        }
        if ftl_ctrl_block != 0xFFFF && (*spare_data).meta_usn_dec() >= min_usn_dec {
            continue;
        }
        ftl_ctrl_block = (*cxt).ftl_ctrl_block[i] as u32;
        let block_usn_dec = (*spare_data).meta_usn_dec();
        let mut page = g_pages_per_su() - 1;
        while page > 0 {
            let ret = vfl_read_raw(
                (g_pages_per_su() * ftl_ctrl_block as i32 + page) as u32,
                page_buffer,
                spare_data as *mut u8,
                1,
                core::ptr::null_mut(),
            );
            if ret == 1 {
                page -= 1;
                continue;
            } else if ret == 0 && (*spare_data).type1 == 0x43 {
                min_usn_dec = block_usn_dec;
                memcpy(cxt as *mut u8, page_buffer, core::mem::size_of::<FTLCxt>());
                for j in 0..3 {
                    (*cxt).ftl_ctrl_block[j] = *ftl_ctrl_ptr.add(j);
                }
                ftl_cxt_found = true;
                break;
            }
            page -= 1;
        }
    }

    if !ftl_cxt_found {
        crate::util::buffer_printf("ftl: restore could not find ANY FTL contexts!\r\n");
        return 0;
    }

    crate::util::buffer_printf(&format!(
        "ftl: restore found useable FTL context with usnDec = 0x{:x}\r\n", (*cxt).usn_dec));

    (*cxt).paw_map_table = paw_map_table;
    (*cxt).paw_erase_counter_table = paw_erase_counter_table;
    (*cxt).paw_read_counter_table = paw_read_counter_table;
    (*cxt).w_page_offsets = w_page_offsets;

    memset(&mut FTL_COUNTS_TABLE as *mut _ as *mut u8, 0, 0x58);
    (*cxt).clean = 0;

    for i in 0..18usize {
        let log = p_log.add(i);
        (*log).w_page_offsets = (*cxt).w_page_offsets.add(i * pages_per_su);
        memset((*log).w_page_offsets as *mut u8, 0xFF, pages_per_su * 2);
        (*log).is_sequential = 1;
        (*log).pages_used = 0;
        (*log).pages_current = 0;
        (*log).w_vbn = 0xFFFF;
    }
    for i in 0..20usize {
        *aw_free_vb.add(i) = 0xFFFF;
    }
    (*cxt).next_free_idx = 0;
    (*cxt).w_num_of_free_vb = 0;

    if ftl_open_read_counter_tables() == 0 {
        crate::util::buffer_printf("ftl: restore could not read back the counter tables from the FTL context!\r\n");
        return 0;
    }

    FTL_COUNTS_TABLE.ftl_restores_count = FTL_COUNTS_TABLE.ftl_restores_count.wrapping_add(1);

    let block = (*cxt).ftl_ctrl_page / (*geom()).pages_per_su_blk as u32;
    (*cxt).ftl_ctrl_page = block * (*geom()).pages_per_su_blk as u32 + (*geom()).pages_per_su_blk as u32 - 1;

    let mut num_logs = 0usize;

    for block in 0..total_blocks {
        if (block % 1000) == 0 {
            let end = block + if (total_blocks - block) > 1000 { 999 } else { total_blocks - block - 1 };
            crate::util::buffer_printf(&format!(
                "ftl: restore scanning virtual blocks {} - {}\r\n", block, end));
        }
        block_map[block] = 0xFFFF;
        is_empty[block] = 1;
        non_sequential[block] = 0;

        for page in 0..pages_per_su {
            let ret = vfl_read_raw(
                (block * pages_per_su + page) as u32,
                page_buffer,
                spare_data as *mut u8,
                1,
                core::ptr::null_mut(),
            );
            if ret == ERROR_EMPTYBLOCK {
                continue;
            }
            is_empty[block] = 0;
            if ret != 0 {
                continue;
            }
            let type1 = (*spare_data).type1;
            if type1 >= 0x43 && type1 <= 0x4F {
                break;
            }
            if type1 != 0x40 && type1 != 0x41 {
                continue;
            }
            if ((*spare_data).user_logical_page_number() % (*geom()).pages_per_su_blk as u32) != page as u32 {
                non_sequential[block] = 1;
            }
            block_map[block] = ((*spare_data).user_logical_page_number() / (*geom()).pages_per_su_blk as u32) as u16;
            break;
        }
    }

    crate::util::buffer_printf("ftl: restore creating mapping table...\r\n");

    for block in 0..g_user_su().max(0) as usize {
        let mut map_candidate = 0xFFFFu16;
        let mut map_candidate_usn = u32::MAX;
        let mut log_candidate = 0xFFFFu16;
        let mut log_candidate_usn = u32::MAX;

        if (block % 1000) == 0 {
            let total = g_user_su().max(0) as usize;
            let end = block + if (total - block) > 1000 { 999 } else { total - block - 1 };
            crate::util::buffer_printf(&format!(
                "ftl: restore scanning logical blocks {} - {}\r\n", block, end));
        }

        let mut candidate = 0usize;
        while candidate < total_blocks {
            if block_map[candidate] != block as u16 {
                candidate += 1;
                continue;
            }
            let mut candidate_usn = 0u32;
            if non_sequential[candidate] != 0 {
                if log_candidate == 0xFFFF {
                    log_candidate = candidate as u16;
                    candidate += 1;
                    continue;
                }
                if log_candidate_usn == u32::MAX {
                    determine_block_type(log_candidate, &mut log_candidate_usn);
                }
                determine_block_type(candidate as u16, &mut candidate_usn);
                if log_candidate_usn < candidate_usn {
                    log_candidate = candidate as u16;
                    log_candidate_usn = candidate_usn;
                }
            } else if map_candidate == 0xFFFF {
                map_candidate = candidate as u16;
                candidate += 1;
                continue;
            }

            let mut orig_mc_seq = 1;
            if map_candidate_usn == u32::MAX {
                orig_mc_seq = determine_block_type(map_candidate, &mut map_candidate_usn);
            }
            let new_mc_seq = determine_block_type(candidate as u16, &mut candidate_usn);
            let new_l_candidate: u16;
            let new_l_candidate_usn: u32;

            if orig_mc_seq != 0 && new_mc_seq != 0 {
                if map_candidate_usn > candidate_usn {
                    new_l_candidate = candidate as u16;
                    new_l_candidate_usn = candidate_usn;
                } else {
                    new_l_candidate = map_candidate;
                    new_l_candidate_usn = map_candidate_usn;
                    map_candidate = candidate as u16;
                    map_candidate_usn = candidate_usn;
                }
            } else if orig_mc_seq != 0 && new_mc_seq == 0 {
                new_l_candidate = candidate as u16;
                new_l_candidate_usn = candidate_usn;
            } else if orig_mc_seq == 0 && new_mc_seq != 0 {
                new_l_candidate = map_candidate;
                new_l_candidate_usn = map_candidate_usn;
                map_candidate = candidate as u16;
                map_candidate_usn = candidate_usn;
            } else {
                if map_candidate_usn > candidate_usn {
                    new_l_candidate = map_candidate;
                    new_l_candidate_usn = map_candidate_usn;
                } else {
                    new_l_candidate = candidate as u16;
                    new_l_candidate_usn = candidate_usn;
                }
                map_candidate = 0xFFFF;
                map_candidate_usn = u32::MAX;
            }

            if log_candidate == 0xFFFF {
                log_candidate = new_l_candidate;
                log_candidate_usn = new_l_candidate_usn;
                candidate += 1;
                continue;
            }
            if log_candidate_usn == u32::MAX {
                determine_block_type(log_candidate, &mut log_candidate_usn);
            }
            if log_candidate_usn < new_l_candidate_usn {
                log_candidate = new_l_candidate;
                log_candidate_usn = new_l_candidate_usn;
            }
            candidate += 1;
        }

        if map_candidate == 0xFFFF {
            let mut candidate = 0usize;
            while candidate < total_blocks {
                if is_empty[candidate] != 0 {
                    map_candidate = candidate as u16;
                    is_empty[candidate] = 0;
                    break;
                }
                candidate += 1;
            }
            if map_candidate == 0xFFFF {
                crate::util::buffer_printf("ftl: restore failed, didn't find enough empty blocks to pair with orphan logical blocks.\r\n");
                return 0;
            }
        }

        *paw_map_table.add(block) = map_candidate;
        block_map[map_candidate as usize] = 0;
        if log_candidate != 0xFFFF {
            (*p_log.add(num_logs)).w_lbn = block as u16;
            (*p_log.add(num_logs)).w_vbn = log_candidate;
            num_logs += 1;
            block_map[log_candidate as usize] = 0;
        }
    }

    crate::util::buffer_printf("ftl: restore determing free vbs...\r\n");
    for block in 0..total_blocks {
        if block_map[block] == 0 {
            continue;
        }
        let mut i = 0usize;
        while i < 3 {
            if block as u16 == (*cxt).ftl_ctrl_block[i] {
                break;
            }
            i += 1;
        }
        if i < 3 {
            continue;
        }
        let idx = (*cxt).w_num_of_free_vb as usize;
        if idx < 20 {
            *aw_free_vb.add(idx) = block as u16;
        }
        (*cxt).w_num_of_free_vb = (*cxt).w_num_of_free_vb.wrapping_add(1);
    }

    crate::util::buffer_printf(&format!(
        "ftl: restore wNumOfFreeVb = {}, number of log vbs = {}\r\n",
        (*cxt).w_num_of_free_vb, num_logs));

    if (*cxt).w_num_of_free_vb as i32 + num_logs as i32 != 20 {
        crate::util::buffer_printf("ftl: restore failed, we are missing pool blocks!\r\n");
        return 0;
    }

    let mut highest_usn = 0u32;
    for i in 0..num_logs {
        let block_a = *paw_map_table.add((*p_log.add(i)).w_lbn as usize);
        let block_b = (*p_log.add(i)).w_vbn;
        let mut a_sequential = 1;
        let mut b_sequential = 1;
        let mut a_highest_usn = 0u32;
        let mut b_highest_usn = 0u32;

        let mut page = g_pages_per_su() - 1;
        while page >= 0 {
            let ret = vfl_read_raw(
                (block_a as i32 * g_pages_per_su() + page) as u32,
                page_buffer,
                spare_data as *mut u8,
                1,
                core::ptr::null_mut(),
            );
            if ret == ERROR_EMPTYBLOCK {
                usn_a[page as usize] = 0;
            } else {
                usn_a[page as usize] = (*spare_data).user_usn();
                lpn_a[page as usize] = (*spare_data).user_logical_page_number();
                if usn_a[page as usize] > a_highest_usn {
                    a_highest_usn = usn_a[page as usize];
                }
                if ((*spare_data).user_logical_page_number() % (*geom()).pages_per_su_blk as u32) != page as u32 {
                    a_sequential = 0;
                }
            }
            page -= 1;
        }

        page = g_pages_per_su() - 1;
        while page >= 0 {
            let ret = vfl_read_raw(
                (block_b as i32 * g_pages_per_su() + page) as u32,
                page_buffer,
                spare_data as *mut u8,
                1,
                core::ptr::null_mut(),
            );
            if ret == ERROR_EMPTYBLOCK {
                usn_b[page as usize] = 0;
            } else {
                usn_b[page as usize] = (*spare_data).user_usn();
                lpn_b[page as usize] = (*spare_data).user_logical_page_number();
                if usn_b[page as usize] > b_highest_usn {
                    b_highest_usn = usn_b[page as usize];
                }
                if ((*spare_data).user_logical_page_number() % (*geom()).pages_per_su_blk as u32) != page as u32 {
                    b_sequential = 0;
                }
            }
            page -= 1;
        }

        let map_usn: *const u32;
        let log_usn: *const u32;
        let map_lpn: *const u32;
        let log_lpn: *const u32;
        if (a_sequential != 0 && b_sequential != 0 && b_highest_usn > a_highest_usn) || a_sequential != 0 {
            (*p_log.add(i)).w_vbn = block_b;
            *paw_map_table.add((*p_log.add(i)).w_lbn as usize) = block_a;
            map_usn = usn_a.as_ptr();
            log_usn = usn_b.as_ptr();
            map_lpn = lpn_a.as_ptr();
            log_lpn = lpn_b.as_ptr();
            if b_highest_usn > highest_usn {
                highest_usn = b_highest_usn;
            }
        } else if (a_sequential != 0 && b_sequential != 0 && b_highest_usn <= a_highest_usn) || b_sequential != 0 {
            (*p_log.add(i)).w_vbn = block_a;
            *paw_map_table.add((*p_log.add(i)).w_lbn as usize) = block_b;
            map_usn = usn_b.as_ptr();
            log_usn = usn_a.as_ptr();
            map_lpn = lpn_b.as_ptr();
            log_lpn = lpn_a.as_ptr();
            if a_highest_usn > highest_usn {
                highest_usn = a_highest_usn;
            }
        } else {
            crate::util::buffer_printf("ftl: restore failed, we have two non-sequential blocks!\n");
            return 0;
        }
        let _ = (map_usn, map_lpn);

        let mut page = g_pages_per_su() - 1;
        while page >= 0 {
            if *log_usn.add(page as usize) == 0 {
                page -= 1;
                continue;
            }
            if (*p_log.add(i)).pages_used == 0 {
                (*p_log.add(i)).pages_used = (page + 1) as u16;
            }
            let log_offset = (*log_lpn.add(page as usize) % (*geom()).pages_per_su_blk as u32) as usize;
            if *(*p_log.add(i)).w_page_offsets.add(log_offset) != 0xFFFF {
                page -= 1;
                continue;
            }
            *(*p_log.add(i)).w_page_offsets.add(log_offset) = page as u16;
            (*p_log.add(i)).pages_current = (*p_log.add(i)).pages_current.wrapping_add(1);
            if log_offset != page as usize {
                (*p_log.add(i)).is_sequential = 0;
            }
            page -= 1;
        }
        if (*p_log.add(i)).pages_used != (*p_log.add(i)).pages_current {
            (*p_log.add(i)).is_sequential = 0;
        }
        crate::util::buffer_printf(&format!(
            "ftl: restore -- log {}, wLbn = {}, wVbn = {}, pagesUsed = {}, pagesCurrent = {}, isSequential = {}\r\n",
            i,
            (*p_log.add(i)).w_lbn,
            (*p_log.add(i)).w_vbn,
            (*p_log.add(i)).pages_used,
            (*p_log.add(i)).pages_current,
            (*p_log.add(i)).is_sequential));
    }

    (*cxt).nextblockusn = highest_usn.wrapping_add(1);
    for i in 0..num_logs {
        (*p_log.add(i)).usn = (*cxt).nextblockusn.wrapping_sub(1);
    }

    crate::util::buffer_printf("ftl: restore successful!\r\n");
    GLOBAL_FTL_HAS_BEEN_RESTORED = 1;
    1
}

unsafe fn ftl_get_struct(ty: u32, data: *mut *mut u8, size: *mut i32) -> i32 {
    if ty == FTLStruct::FTLCountsTableSID as u32 {
        *data = &mut FTL_COUNTS_TABLE as *mut _ as *mut u8;
        *size = 0x58;
        1
    } else {
        0
    }
}

unsafe fn vfl_get_struct(ty: u32, data: *mut *mut u8, size: *mut i32) -> i32 {
    if ty == VFLStruct::VFLData1SID as u32 {
        *data = &mut VFL_DATA1 as *mut _ as *mut u8;
        *size = core::mem::size_of::<VFLData1Type>() as i32;
        1
    } else if ty == VFLStruct::VFLData5SID as u32 {
        *data = VFL_DATA5.as_mut_ptr();
        *size = 0xF8;
        1
    } else {
        0
    }
}

pub fn ftl_64bit_sum(src: &[u64], dest: &mut [u64]) {
    for (i, s) in src.iter().enumerate() {
        if i < dest.len() {
            dest[i] = dest[i].wrapping_add(*s);
        }
    }
}

unsafe fn ftl_64bit_sum_raw(src: *const u64, dest: *mut u64, size: i32) {
    for i in 0..(size / 8).max(0) as usize {
        let v = dest.add(i).read().wrapping_add(src.add(i).read());
        dest.add(i).write(v);
    }
}

unsafe fn sum_data(page_buffer: *mut u8) -> i32 {
    let mut data: *mut u8 = core::ptr::null_mut();
    let mut size = 0i32;
    ftl_get_struct(FTLStruct::FTLCountsTableSID as u32, &mut data, &mut size);
    ftl_64bit_sum_raw(page_buffer as *const u64, data as *mut u64, size);
    vfl_get_struct(VFLStruct::VFLData1SID as u32, &mut data, &mut size);
    ftl_64bit_sum_raw(page_buffer.add(0x200) as *const u64, data as *mut u64, size);
    vfl_get_struct(VFLStruct::VFLData5SID as u32, &mut data, &mut size);
    ftl_64bit_sum_raw(page_buffer.add(0x400) as *const u64, data as *mut u64, size);
    1
}

unsafe fn ftl_open_read_counter_tables() -> i32 {
    let mut page_words = vec![0u64; (g_bytes_per_page() + 7) / 8];
    let mut spare_vec = vec![0u8; g_bytes_per_spare().max(12)];
    let page_buffer = page_words.as_mut_ptr() as *mut u8;
    let spare_buffer = spare_vec.as_mut_ptr() as *mut u8;
    let cxt = FTL_CXT;
    let bytes_per_page = g_bytes_per_page();
    let user_plus23_bytes = (g_user_su() + 23).max(0) as usize * 2;

    let mut pages_to_read = user_plus23_bytes / bytes_per_page;
    if (user_plus23_bytes % bytes_per_page) != 0 {
        pages_to_read += 1;
    }
    for i in 0..pages_to_read {
        let page = (*cxt).pages_for_paw_erase_counter_table[i] as u32;
        if vfl_read_raw(page, page_buffer, spare_buffer, 1, core::ptr::null_mut()) != 0 {
            return 0;
        }
        let mut to_read = bytes_per_page;
        let remain = user_plus23_bytes - i * bytes_per_page;
        if to_read > remain {
            to_read = remain;
        }
        memcpy(
            ((*cxt).paw_erase_counter_table as *mut u8).add(i * bytes_per_page),
            page_buffer,
            to_read,
        );
    }

    crate::util::buffer_printf(&format!(
        "ftl: Detected version {:x} {:x}\r\n",
        (*FTL_CXT_BUFFER).version_lower, (*FTL_CXT_BUFFER).version_upper));

    if (*FTL_CXT_BUFFER).version_lower == 0x46560001 && (*FTL_CXT_BUFFER).version_upper == 0xB9A9FFFE {
        let mut pages_to_read = user_plus23_bytes / bytes_per_page;
        if (user_plus23_bytes % bytes_per_page) != 0 {
            pages_to_read += 1;
        }
        let mut success = 1;
        for i in 0..pages_to_read {
            let page = (*cxt).pages_for_paw_read_counter_table[i] as u32;
            if vfl_read_raw(page, page_buffer, spare_buffer, 1, core::ptr::null_mut()) != 0 {
                success = 0;
                break;
            }
            let mut to_read = bytes_per_page;
            let remain = user_plus23_bytes - i * bytes_per_page;
            if to_read > remain {
                to_read = remain;
            }
            memcpy(
                ((*cxt).paw_read_counter_table as *mut u8).add(i * bytes_per_page),
                page_buffer,
                to_read,
            );
        }
        if (*cxt).has_ftl_counts_table.wrapping_add(1) == 0 {
            let x = (*cxt).page_for_ftl_counts_table / (*geom()).pages_per_su_blk as u32;
            if x == 0 || x <= g_user_su() as u32 {
                if vfl_read_raw((*cxt).page_for_ftl_counts_table, page_buffer, spare_buffer, 1, core::ptr::null_mut()) != 0 {
                    return 0;
                }
                sum_data(page_buffer);
            }
        }
        success
    } else {
        crate::util::buffer_printf("ftl: updating the FTL from seemingly compatible version\r\n");
        for i in 0..(g_user_su() + 23).max(0) as usize {
            *(*cxt).paw_read_counter_table.add(i) = 0x1388;
        }
        for i in 0..5usize {
            (*cxt).elements2[i].field_0 = 0xFFFF;
            (*cxt).elements2[i].field_2 = 0xFFFF;
        }
        (*cxt).field_3c8 = 0;
        (*cxt).clean = 0;
        (*FTL_CXT_BUFFER).version_lower = 0x46560000;
        (*FTL_CXT_BUFFER).version_upper = 0xB9A9FFFF;
        1
    }
}

pub fn check_for_dirty_free_vb() {
    unsafe {
        if CLEAN_FREE_VB {
            return;
        }
        let cxt = FTL_CXT;
        let mut page_words = vec![0u64; (g_bytes_per_page() + 7) / 8];
        let mut spare_vec = vec![0u8; g_bytes_per_spare().max(12)];
        let page_buffer = page_words.as_mut_ptr() as *mut u8;
        let spare_data = spare_vec.as_mut_ptr() as *mut SpareData;
        let mut cur_free_idx = (*cxt).next_free_idx as i32;
        for _ in 0..(*cxt).w_num_of_free_vb as i32 {
            let idx = (cur_free_idx % 20) as usize;
            if (*cxt).aw_free_vb[idx] != 0xFFFF {
                let block = (*cxt).aw_free_vb[idx] as i32;
                for page in 0..g_pages_per_su() {
                    let ret = vfl_read_raw(
                        (block * g_pages_per_su() + page) as u32,
                        page_buffer,
                        spare_data as *mut u8,
                        1,
                        core::ptr::null_mut(),
                    );
                    if ret == ERROR_EMPTYBLOCK {
                        continue;
                    }
                    crate::util::buffer_printf(&format!(
                        "ftl: free block {} has non-empty pages.\r\n", block));
                    vfl_erase(block as u16);
                    break;
                }
            }
            cur_free_idx = (cur_free_idx + 1) % 20;
        }
        CLEAN_FREE_VB = true;
    }
}

unsafe fn ftl_open_fallback(pages_available: *mut i32, bytes_per_page: *mut i32) -> i32 {
    crate::util::buffer_printf("ftl: FTL_Open cannot load FTLCxt!\r\n");
    CLEAN_FREE_VB = false;
    if ftl_restore() != 0 {
        *pages_available = (*geom()).user_pages_total as i32;
        *bytes_per_page = (*geom()).bytes_per_page as i32;
        0
    } else {
        ERROR_ARG
    }
}

unsafe fn ftl_open_impl(pages_available: *mut i32, bytes_per_page: *mut i32) -> i32 {
    let cxt = FTL_CXT;
    let paw_map_table = (*cxt).paw_map_table;
    let paw_erase_counter_table = (*cxt).paw_erase_counter_table;
    let paw_read_counter_table = (*cxt).paw_read_counter_table;
    let w_page_offsets = (*cxt).w_page_offsets;

    let ftl_ctrl_ptr = vfl_get_ftl_ctrl_block();
    if ftl_ctrl_ptr.is_null() {
        return ftl_open_fallback(pages_available, bytes_per_page);
    }
    for i in 0..3 {
        (*cxt).ftl_ctrl_block[i] = *ftl_ctrl_ptr.add(i);
    }

    let mut page_words = vec![0u64; (g_bytes_per_page() + 7) / 8];
    let mut spare_vec = vec![0u8; g_bytes_per_spare().max(12)];
    let page_buffer = page_words.as_mut_ptr() as *mut u8;
    let spare_buffer = spare_vec.as_mut_ptr() as *mut u8;
    let spare_data = spare_buffer as *mut SpareData;
    let bytes_per_page_usize = g_bytes_per_page();
    let pages_per_su = g_pages_per_su();

    let succeeded: bool = 'open: {
        let mut refresh_page = 0i32;
        let mut ftl_ctrl_block = 0xFFFFu32;
        let mut min_usn_dec = u32::MAX;
        for i in 0..3usize {
            let ret = vfl_read_raw(
                (pages_per_su * (*cxt).ftl_ctrl_block[i] as i32) as u32,
                page_buffer,
                spare_buffer,
                1,
                &mut refresh_page,
            );
            if ret == ERROR_ARG {
                break 'open false;
            }
            let type1 = (*spare_data).type1;
            if (type1 as i32 - 0x43) > 0x0C {
                continue;
            }
            if ret != 0 {
                continue;
            }
            if ftl_ctrl_block != 0xFFFF && (*spare_data).meta_usn_dec() >= min_usn_dec {
                continue;
            }
            min_usn_dec = (*spare_data).meta_usn_dec();
            ftl_ctrl_block = (*cxt).ftl_ctrl_block[i] as u32;
        }

        if ftl_ctrl_block == 0xFFFF {
            crate::util::buffer_printf("ftl: Cannot find context!\r\n");
            break 'open false;
        }

        crate::util::buffer_printf(&format!(
            "ftl: Successfully found FTL context block: {}\r\n", ftl_ctrl_block));

        let mut ftl_cxt_found = false;
        let mut i = pages_per_su - 1;
        while i > 0 {
            let ret = vfl_read_raw(
                (pages_per_su * ftl_ctrl_block as i32 + i) as u32,
                page_buffer,
                spare_buffer,
                1,
                &mut refresh_page,
            );
            if ret == 1 {
                i -= 1;
                continue;
            } else if ret == 0 && (*spare_data).type1 == 0x43 {
                memcpy(FTL_CXT_BUFFER as *mut u8, page_buffer, core::mem::size_of::<FTLCxt>());
                ftl_cxt_found = true;
                break;
            } else {
                if ret == 0 {
                    crate::util::buffer_printf(&format!(
                        "ftl: Possible unclean shutdown, last FTL metadata type written was 0x{:x}\r\n",
                        (*spare_data).type1));
                } else {
                    crate::util::buffer_printf("ftl: Error reading FTL context block.\r\n");
                }
                ftl_cxt_found = false;
                break;
            }
        }
        if !ftl_cxt_found {
            break 'open false;
        }

        crate::util::buffer_printf(&format!(
            "ftl: Successfully read FTL context block. usnDec = 0x{:x}\r\n", (*cxt).usn_dec));

        (*cxt).paw_map_table = paw_map_table;
        (*cxt).paw_erase_counter_table = paw_erase_counter_table;
        (*cxt).paw_read_counter_table = paw_read_counter_table;
        (*cxt).w_page_offsets = w_page_offsets;
        for i in 0..18usize {
            (*cxt).p_log[i].w_page_offsets = (*cxt).w_page_offsets.add(i * pages_per_su as usize);
        }

        let user_bytes = g_user_su().max(0) as usize * 2;
        let mut pages_to_read = user_bytes / bytes_per_page_usize;
        if (user_bytes % bytes_per_page_usize) != 0 {
            pages_to_read += 1;
        }
        for i in 0..pages_to_read {
            if vfl_read_raw((*cxt).pages_for_paw_map_table[i], page_buffer, spare_buffer, 1, &mut refresh_page) != 0 {
                break 'open false;
            }
            let mut to_read = bytes_per_page_usize;
            let remain = user_bytes - i * bytes_per_page_usize;
            if to_read > remain {
                to_read = remain;
            }
            memcpy(((*cxt).paw_map_table as *mut u8).add(i * bytes_per_page_usize), page_buffer, to_read);
        }

        let offset_bytes = pages_per_su.max(0) as usize * (17 * 2);
        let mut pages_to_read = offset_bytes / bytes_per_page_usize;
        if (offset_bytes % bytes_per_page_usize) != 0 {
            pages_to_read += 1;
        }
        for i in 0..pages_to_read {
            if vfl_read_raw((*cxt).pages_for_w_page_offsets[i], page_buffer, spare_buffer, 1, &mut refresh_page) != 0 {
                break 'open false;
            }
            let mut to_read = bytes_per_page_usize;
            let remain = offset_bytes - i * bytes_per_page_usize;
            if to_read > remain {
                to_read = remain;
            }
            memcpy(((*cxt).w_page_offsets as *mut u8).add(i * bytes_per_page_usize), page_buffer, to_read);
        }

        let counter_bytes = (g_user_su().max(0) as usize + 23) * 2;
        let mut pages_to_read = counter_bytes / bytes_per_page_usize;
        if (counter_bytes % bytes_per_page_usize) != 0 {
            pages_to_read += 1;
        }
        for i in 0..pages_to_read {
            if vfl_read_raw((*cxt).pages_for_paw_erase_counter_table[i], page_buffer, spare_buffer, 1, &mut refresh_page) != 0 {
                break 'open false;
            }
            let mut to_read = bytes_per_page_usize;
            let remain = counter_bytes - i * bytes_per_page_usize;
            if to_read > remain {
                to_read = remain;
            }
            memcpy(((*cxt).paw_erase_counter_table as *mut u8).add(i * bytes_per_page_usize), page_buffer, to_read);
        }

        if ftl_open_read_counter_tables() != 0 {
            CLEAN_FREE_VB = true;
            crate::util::buffer_printf("ftl: FTL successfully opened!\r\n");
            *pages_available = (*geom()).user_pages_total as i32;
            *bytes_per_page = (*geom()).bytes_per_page as i32;
            true
        } else {
            false
        }
    };

    if succeeded {
        0
    } else {
        ftl_open_fallback(pages_available, bytes_per_page)
    }
}

unsafe fn ftl_map_page_raw(p_log: *mut FTLCxtLog, lbn: i32, offset: i32) -> u32 {
    let pages_per_su = (*geom()).pages_per_su_blk as u32;
    if !p_log.is_null() {
        let offs = (*p_log).w_page_offsets;
        if !offs.is_null() && offset >= 0 && (offset as usize) < pages_per_su as usize {
            let page_offset = *offs.add(offset as usize);
            if page_offset != 0xFFFF {
                let value = ((*p_log).w_vbn as u32)
                    .wrapping_mul(pages_per_su)
                    .wrapping_add(page_offset as u32)
                    .wrapping_add(1);
                if value != 0 {
                    return ((*p_log).w_vbn as u32)
                        .wrapping_mul(pages_per_su)
                        .wrapping_add(page_offset as u32);
                }
            }
        }
    }
    if lbn < 0 || (*FTL_CXT).paw_map_table.is_null() {
        return 0;
    }
    let map = *(*FTL_CXT).paw_map_table.add(lbn as usize);
    (map as u32).wrapping_mul(pages_per_su).wrapping_add(offset as u32)
}

pub fn ftl_map_page(p_log: &FTLCxtLog, lbn: i32, offset: i32) -> u32 {
    unsafe { ftl_map_page_raw(p_log as *const FTLCxtLog as *mut FTLCxtLog, lbn, offset) }
}

unsafe fn ftl_get_log(lbn: u16) -> *mut FTLCxtLog {
    let cxt = FTL_CXT;
    for i in 0..17usize {
        let log = (*cxt).p_log.as_mut_ptr().add(i);
        if (*log).w_vbn == 0xFFFF {
            continue;
        }
        if (*log).w_lbn == lbn {
            return log;
        }
    }
    core::ptr::null_mut()
}

pub fn ftl_read(logical_page_number: i32, total_pages_to_read: i32, p_buf: *mut u8) -> i32 {
    unsafe { ftl_read_internal(logical_page_number, total_pages_to_read, p_buf) }
}

unsafe fn ftl_read_internal(logical_page_number: i32, total_pages_to_read: i32, p_buf: *mut u8) -> i32 {
    let cxt = FTL_CXT;
    let mut has_error = false;
    let g = geom();

    FTL_COUNTS_TABLE.total_pages_read = FTL_COUNTS_TABLE.total_pages_read.wrapping_add(total_pages_to_read as i64 as u64);
    FTL_COUNTS_TABLE.total_reads = FTL_COUNTS_TABLE.total_reads.wrapping_add(1);
    (*cxt).total_read_count = (*cxt).total_read_count.wrapping_add(1);

    if p_buf.is_null() {
        return ERROR_ARG;
    }
    if total_pages_to_read == 0
        || (logical_page_number.wrapping_add(total_pages_to_read) as u32) >= (*g).user_pages_total
    {
        crate::util::buffer_printf("ftl: invalid input parameters\r\n");
        return ERROR_INPUT;
    }

    let pages_per_su = g_pages_per_su();
    let mut lbn = logical_page_number / pages_per_su;
    let mut offset = logical_page_number - (lbn * pages_per_su);

    let mut _page_words = vec![0u64; (g_bytes_per_page() + 7) / 8];
    let mut spare_vec = vec![0u8; g_bytes_per_spare().max(12)];
    let spare_buffer = spare_vec.as_mut_ptr() as *mut u8;
    let spare = spare_buffer as *mut SpareData;
    let _ = &mut _page_words;

    let mut p_log = ftl_get_log(lbn as u16);
    let mut ret = 0i32;
    let mut pages_read = 0i32;
    let mut refresh_page = 0i32;
    let mut _current_logical_page_number = logical_page_number;
    let bytes_per_page = g_bytes_per_page();

    loop {
        let mut pages_to_read = pages_per_su - offset;
        if pages_to_read >= (total_pages_to_read - pages_read) {
            pages_to_read = total_pages_to_read - pages_read;
        }

        let read_successful: i32;
        if !p_log.is_null() {
            for i in 0..pages_to_read {
                let vpn = ftl_map_page_raw(p_log, lbn, offset + i);
                *SCATTERED_VIRTUAL_PAGE_NUMBER_BUFFER.add(i as usize) = vpn;
                let vpn_block = (vpn / pages_per_su as u32) as u16;
                if vpn_block == (*p_log).w_vbn {
                    let counter = (*cxt).paw_read_counter_table.add(vpn_block as usize);
                    *counter = counter.read().wrapping_add(1);
                } else {
                    let map_block = *(*cxt).paw_map_table.add(lbn as usize);
                    let counter = (*cxt).paw_read_counter_table.add(map_block as usize);
                    *counter = counter.read().wrapping_add(1);
                }
            }
            read_successful = vfl_read_scattered_pages_in_vb(
                SCATTERED_VIRTUAL_PAGE_NUMBER_BUFFER,
                pages_to_read,
                p_buf.add((pages_read as usize) * bytes_per_page),
                FTL_SPARE_BUFFER,
                &mut refresh_page,
            );
            if refresh_page != 0 {
                crate::util::buffer_printf(&format!(
                    "ftl: _AddLbnToRefreshList (0x{:x}, 0x{:x}, 0x{:x})\r\n",
                    lbn, *(*cxt).paw_map_table.add(lbn as usize), (*p_log).w_vbn));
            }
        } else {
            let map_block = *(*cxt).paw_map_table.add(lbn as usize);
            let counter = (*cxt).paw_read_counter_table.add(map_block as usize);
            *counter = counter.read().wrapping_add(pages_to_read as u16);
            read_successful = vfl_read_multiple_pages_in_vb(
                map_block as i32,
                offset,
                pages_to_read,
                p_buf.add((pages_read as usize) * bytes_per_page),
                FTL_SPARE_BUFFER,
                &mut refresh_page,
            );
            if refresh_page != 0 {
                crate::util::buffer_printf(&format!(
                    "ftl: _AddLbnToRefreshList (0x{:x}, 0x{:x})\r\n",
                    lbn, *(*cxt).paw_map_table.add(lbn as usize)));
            }
        }

        let loop_flag;
        if read_successful != 0 {
            for i in 0..pages_to_read {
                let ecc_mark = (*FTL_SPARE_BUFFER.add(i as usize)).ecc_mark;
                if ecc_mark == 0xFF {
                    continue;
                }
                crate::util::buffer_printf(&format!(
                    "ftl: CHECK_FTL_ECC_MARK (0x{:x}, 0x{:x}, 0x{:x}, 0x{:x})\r\n",
                    lbn, offset, i, ecc_mark));
                has_error = true;
            }
            pages_read += pages_to_read;
            _current_logical_page_number += pages_to_read;
            offset += pages_to_read;
            if pages_read == total_pages_to_read {
                if has_error {
                    crate::util::buffer_printf(&format!(
                        "ftl: USER_DATA_ERROR, failed with (0x{:x}, 0x{:x}, 0x{:x})\r\n",
                        logical_page_number, total_pages_to_read, p_buf as usize));
                    return ERROR_NAND;
                }
                return 0;
            }
            loop_flag = 0;
        } else {
            loop_flag = 1;
        }

        loop {
            if pages_read != total_pages_to_read && pages_per_su != offset {
                let mut virtual_page = ftl_map_page_raw(p_log, lbn, offset);
                ret = vfl_read_raw(
                    virtual_page,
                    p_buf.add((pages_read as usize) * bytes_per_page),
                    spare_buffer,
                    1,
                    &mut refresh_page,
                );
                if refresh_page != 0 {
                    crate::util::buffer_printf(&format!(
                        "ftl: _AddLbnToRefreshList (0x{:x}, 0x{:x})\r\n",
                        lbn, virtual_page / pages_per_su as u32));
                }
                if ret == ERROR_ARG {
                    crate::util::buffer_printf("ftl: _FTLRead error!\r\n");
                    return ret;
                }
                if ret == ERROR_NAND || (*spare).ecc_mark != 0xFF {
                    crate::util::buffer_printf(&format!(
                        "ftl: ECC error, ECC mark is: {:x}\r\n", (*spare).ecc_mark));
                    has_error = true;
                    if !p_log.is_null() {
                        virtual_page = ftl_map_page_raw(p_log, lbn, offset);
                        crate::util::buffer_printf(&format!(
                            "ftl: lbn 0x{:x} pLog->wVbn 0x{:x} pawMapTable 0x{:x} offset 0x{:x} vpn 0x{:x}\r\n",
                            lbn, (*p_log).w_vbn, *(*cxt).paw_map_table.add(lbn as usize), offset, virtual_page));
                    } else {
                        virtual_page = ftl_map_page_raw(core::ptr::null_mut(), lbn, offset);
                        crate::util::buffer_printf(&format!(
                            "ftl: lbn 0x{:x} pawMapTable 0x{:x} offset 0x{:x} vpn 0x{:x}\r\n",
                            lbn, *(*cxt).paw_map_table.add(lbn as usize), offset, virtual_page));
                    }
                }
                if ret == 0 {
                    if (*spare).user_logical_page_number() != offset as u32 {
                        crate::util::buffer_printf(&format!(
                            "ftl: error, dwWrittenLpn(0x{:x}) != dwLpn(0x{:x})\r\n",
                            (*spare).user_logical_page_number(), offset));
                    }
                }
                pages_read += 1;
                _current_logical_page_number += 1;
                offset += 1;
                if pages_read == total_pages_to_read {
                    if has_error {
                        crate::util::buffer_printf(&format!(
                            "ftl: USER_DATA_ERROR, failed with (0x{:x}, 0x{:x}, 0x{:x})\r\n",
                            logical_page_number, total_pages_to_read, p_buf as usize));
                        return ERROR_NAND;
                    }
                    return 0;
                }
            }

            if offset == pages_per_su {
                lbn += 1;
                if lbn >= g_user_su() {
                    crate::util::buffer_printf("ftl: _FTLRead error!\r\n");
                    return ret;
                }
                p_log = ftl_get_log(lbn as u16);
                offset = 0;
                break;
            }
            if loop_flag == 0 {
                break;
            }
        }
    }
}

pub fn ftl_commit_cxt() -> i32 {
    unsafe { ftl_commit_cxt_internal() }
}

unsafe fn ftl_commit_cxt_internal() -> i32 {
    let cxt = FTL_CXT;
    let mut page_words = vec![0u64; (g_bytes_per_page() + 7) / 8];
    let mut spare_vec = vec![0u8; g_bytes_per_spare().max(12)];
    let page_buffer = page_words.as_mut_ptr() as *mut u8;
    let spare_data = spare_vec.as_mut_ptr() as *mut SpareData;
    let bytes_per_page = g_bytes_per_page();
    let user_su = g_user_su();
    let pages_per_su = g_pages_per_su();

    let user_plus23_bytes = (user_su + 23).max(0) as usize * 2;
    let user_bytes = user_su.max(0) as usize * 2;
    let offsets_bytes = pages_per_su.max(0) as usize * (17 * 2);

    let mut erase_counter_pages = user_plus23_bytes / bytes_per_page;
    if (user_plus23_bytes % bytes_per_page) != 0 {
        erase_counter_pages += 1;
    }
    let read_counter_pages = erase_counter_pages;
    let mut map_pages = user_bytes / bytes_per_page;
    if (user_bytes % bytes_per_page) != 0 {
        map_pages += 1;
    }
    let mut offsets_pages = offsets_bytes / bytes_per_page;
    if (offsets_bytes % bytes_per_page) != 0 {
        offsets_pages += 1;
    }
    let total_pages = erase_counter_pages + read_counter_pages + map_pages + offsets_pages + 1 + 1;

    let cur_block = ((*cxt).ftl_ctrl_page / (*geom()).pages_per_su_blk as u32) as u16;
    if (*cxt).ftl_ctrl_page.wrapping_add(total_pages as u32)
        >= ((cur_block as u32 * (*geom()).pages_per_su_blk as u32) + (*geom()).pages_per_su_blk as u32)
    {
        (*cxt).ftl_ctrl_page = (cur_block as u32 * (*geom()).pages_per_su_blk as u32)
            + (*geom()).pages_per_su_blk as u32 - 1;
    }

    let success: bool = 'commit: {
        // Erase counter tables
        for i in 0..erase_counter_pages {
            if ftl_next_ctrl_page() == 0 {
                crate::util::buffer_printf("ftl: cannot allocate next FTL ctrl page\r\n");
                break 'commit false;
            }
            (*cxt).pages_for_paw_erase_counter_table[i] = (*cxt).ftl_ctrl_page;
            let mut to_write = bytes_per_page;
            let remain = user_plus23_bytes - i * bytes_per_page;
            if to_write > remain {
                to_write = remain;
            }
            memcpy(page_buffer, ((*cxt).paw_erase_counter_table as *const u8).add(i * bytes_per_page), to_write);
            memset(page_buffer.add(to_write), 0, bytes_per_page - to_write);
            memset(spare_data as *mut u8, 0xFF, core::mem::size_of::<SpareData>());
            (*spare_data).set_meta_usn_dec((*cxt).usn_dec);
            (*spare_data).type1 = 0x46;
            (*spare_data).set_meta_idx(i as u16);
            if vfl_write_raw((*cxt).pages_for_paw_erase_counter_table[i], page_buffer, spare_data as *mut u8) != 0 {
                break 'commit false;
            }
        }

        // Read counter tables
        for i in 0..read_counter_pages {
            if ftl_next_ctrl_page() == 0 {
                crate::util::buffer_printf("ftl: cannot allocate next FTL ctrl page\r\n");
                break 'commit false;
            }
            (*cxt).pages_for_paw_read_counter_table[i] = (*cxt).ftl_ctrl_page;
            let mut to_write = bytes_per_page;
            let remain = user_plus23_bytes - i * bytes_per_page;
            if to_write > remain {
                to_write = remain;
            }
            memcpy(page_buffer, ((*cxt).paw_read_counter_table as *const u8).add(i * bytes_per_page), to_write);
            memset(page_buffer.add(to_write), 0, bytes_per_page - to_write);
            memset(spare_data as *mut u8, 0xFF, core::mem::size_of::<SpareData>());
            (*spare_data).set_meta_usn_dec((*cxt).usn_dec);
            (*spare_data).type1 = 0x49;
            (*spare_data).set_meta_idx(i as u16);
            if vfl_write_raw((*cxt).pages_for_paw_read_counter_table[i], page_buffer, spare_data as *mut u8) != 0 {
                break 'commit false;
            }
        }

        // Map table
        for i in 0..map_pages {
            if ftl_next_ctrl_page() == 0 {
                crate::util::buffer_printf("ftl: cannot allocate next FTL ctrl page\r\n");
                break 'commit false;
            }
            (*cxt).pages_for_paw_map_table[i] = (*cxt).ftl_ctrl_page;
            let mut to_write = bytes_per_page;
            let remain = user_bytes - i * bytes_per_page;
            if to_write > remain {
                to_write = remain;
            }
            memcpy(page_buffer, ((*cxt).paw_map_table as *const u8).add(i * bytes_per_page), to_write);
            memset(page_buffer.add(to_write), 0, bytes_per_page - to_write);
            memset(spare_data as *mut u8, 0xFF, core::mem::size_of::<SpareData>());
            (*spare_data).set_meta_usn_dec((*cxt).usn_dec);
            (*spare_data).type1 = 0x44;
            (*spare_data).set_meta_idx(i as u16);
            if vfl_write_raw((*cxt).pages_for_paw_map_table[i], page_buffer, spare_data as *mut u8) != 0 {
                break 'commit false;
            }
        }

        // Page offsets table
        for i in 0..offsets_pages {
            if ftl_next_ctrl_page() == 0 {
                crate::util::buffer_printf("ftl: cannot allocate next FTL ctrl page\r\n");
                break 'commit false;
            }
            (*cxt).pages_for_w_page_offsets[i] = (*cxt).ftl_ctrl_page;
            let mut to_write = bytes_per_page;
            let remain = offsets_bytes - i * bytes_per_page;
            if to_write > remain {
                to_write = remain;
            }
            memcpy(page_buffer, ((*cxt).w_page_offsets as *const u8).add(i * bytes_per_page), to_write);
            memset(page_buffer.add(to_write), 0, bytes_per_page - to_write);
            memset(spare_data as *mut u8, 0xFF, core::mem::size_of::<SpareData>());
            (*spare_data).set_meta_usn_dec((*cxt).usn_dec);
            (*spare_data).type1 = 0x45;
            (*spare_data).set_meta_idx(i as u16);
            if vfl_write_raw((*cxt).pages_for_w_page_offsets[i], page_buffer, spare_data as *mut u8) != 0 {
                break 'commit false;
            }
        }

        // SID page
        {
            if ftl_next_ctrl_page() == 0 {
                crate::util::buffer_printf("ftl: cannot allocate next FTL ctrl page\r\n");
                break 'commit false;
            }
            (*cxt).page_for_ftl_counts_table = (*cxt).ftl_ctrl_page;
            (*cxt).has_ftl_counts_table = 0xFFFF_FFFF;

            memset(page_buffer, 0, bytes_per_page);
            let mut data: *mut u8 = core::ptr::null_mut();
            let mut size = 0i32;
            ftl_get_struct(FTLStruct::FTLCountsTableSID as u32, &mut data, &mut size);
            memcpy(page_buffer, data, size as usize);
            vfl_get_struct(VFLStruct::VFLData1SID as u32, &mut data, &mut size);
            memcpy(page_buffer.add(0x200), data, size as usize);
            vfl_get_struct(VFLStruct::VFLData5SID as u32, &mut data, &mut size);
            memcpy(page_buffer.add(0x400), data, size as usize);

            let unk_sid: u32 = 0x10001;
            (page_buffer.add(bytes_per_page - 4) as *mut u32).write_unaligned(unk_sid);

            memset(spare_data as *mut u8, 0xFF, core::mem::size_of::<SpareData>());
            (*spare_data).set_meta_usn_dec((*cxt).usn_dec);
            (*spare_data).type1 = 0x47;
            (*spare_data).set_meta_idx(0);
            if vfl_write_raw((*cxt).page_for_ftl_counts_table, page_buffer, spare_data as *mut u8) != 0 {
                break 'commit false;
            }
        }

        if ftl_next_ctrl_page() == 0 {
            crate::util::buffer_printf("ftl: cannot allocate next FTL ctrl page\r\n");
            break 'commit false;
        }
        (*cxt).clean = 1;
        memset(spare_data as *mut u8, 0xFF, core::mem::size_of::<SpareData>());
        (*spare_data).set_meta_usn_dec((*cxt).usn_dec);
        (*spare_data).type1 = 0x43;
        memset(page_buffer, 0, bytes_per_page);
        memcpy(page_buffer, cxt as *const u8, core::mem::size_of::<FTLCxt>().min(bytes_per_page));
        if vfl_write_raw((*cxt).ftl_ctrl_page, page_buffer, spare_data as *mut u8) != 0 {
            break 'commit false;
        }
        true
    };

    if success {
        1
    } else {
        crate::util::buffer_printf("ftl: error committing FTLCxt!\r\n");
        0
    }
}

unsafe fn ftl_mark_unclean() -> i32 {
    let mut page_words = vec![0u64; (g_bytes_per_page() + 7) / 8];
    let mut spare_vec = vec![0u8; g_bytes_per_spare().max(12)];
    let page_buffer = page_words.as_mut_ptr() as *mut u8;
    let spare_buffer = spare_vec.as_mut_ptr() as *mut u8;
    let spare_data = spare_buffer as *mut SpareData;
    let cxt = FTL_CXT;

    if (*cxt).clean == 0 {
        return 1;
    }

    check_for_dirty_free_vb();

    for _ in 0..3 {
        if ftl_next_ctrl_page() == 0 {
            crate::util::buffer_printf("ftl: ftl_mark_unclean: could not get a ctrl page\r\n");
            return 0;
        }
        memset(page_buffer, 0xFF, g_bytes_per_page());
        (*spare_data).type1 = 0x4F;
        if vfl_write_raw((*cxt).ftl_ctrl_page, page_buffer, spare_buffer) == 0 {
            (*cxt).clean = 0;
            return 1;
        }
        let block = (*cxt).ftl_ctrl_page / (*geom()).pages_per_su_blk as u32;
        (*cxt).ftl_ctrl_page = block * (*geom()).pages_per_su_blk as u32
            + (*geom()).pages_per_su_blk as u32 - 1;
    }
    crate::util::buffer_printf("ftl: ftl_mark_unclean failed!\r\n");
    0
}

unsafe fn ftl_prepare_log(lbn: u16) -> *mut FTLCxtLog {
    let cxt = FTL_CXT;
    let mut p_log = ftl_get_log(lbn);
    if p_log.is_null() {
        let base = (*cxt).p_log.as_mut_ptr();
        let mut found = false;
        for i in 0..17usize {
            let p = base.add(i);
            if (*p).w_vbn != 0xFFFF && (*p).pages_used == 0 {
                p_log = p;
                found = true;
                break;
            }
        }
        if !found {
            if (*cxt).w_num_of_free_vb < 3 {
                crate::util::buffer_printf("ftl: prepare_log WARNING: Pool block leak detected!\r\n");
                return core::ptr::null_mut();
            } else if (*cxt).w_num_of_free_vb == 3 {
                if ftl_merge_raw(core::ptr::null_mut()) == 0 {
                    crate::util::buffer_printf("ftl: block merged failed!\r\n");
                    return core::ptr::null_mut();
                }
            }
            let mut i = 0usize;
            while i < 17 {
                if (*base.add(i)).w_vbn == 0xFFFF {
                    break;
                }
                i += 1;
            }
            p_log = base.add(i.min(17));
            if ftl_get_free_vb_internal(&mut (*p_log).w_vbn) == 0 {
                crate::util::buffer_printf("ftl: prepare_log could not get free vb\r\n");
                return core::ptr::null_mut();
            }
        }
        if !p_log.is_null() {
            memset((*p_log).w_page_offsets as *mut u8, 0xFF, g_pages_per_su().max(0) as usize * 2);
            (*p_log).w_lbn = lbn;
            (*p_log).pages_used = 0;
            (*p_log).pages_current = 0;
            (*p_log).is_sequential = 1;
        }
    }

    if p_log.is_null() {
        return core::ptr::null_mut();
    }
    (*p_log).usn = (*cxt).nextblockusn.wrapping_sub(1);
    if (*cxt).nextblockusn == 1 {
        memset((*cxt).p_log.as_mut_ptr() as *mut u8, 0, core::mem::size_of::<FTLCxtLog>() * 17);
    }
    p_log
}

unsafe fn ftl_check_still_sequential(p_log: *mut FTLCxtLog, page: u32) {
    let offsets = (*p_log).w_page_offsets;
    let stored = if offsets.is_null() || page as usize >= g_pages_per_su().max(0) as usize {
        0xFFFF
    } else {
        *offsets.add(page as usize)
    };
    if ((*p_log).pages_used != (*p_log).pages_current) || stored != page as u16 {
        (*p_log).is_sequential = 0;
    }
}

unsafe fn ftl_copy_page(src: u32, dest: u32, lpn: u32, is_sequential: u32) -> i32 {
    let mut page_words = vec![0u64; (g_bytes_per_page() + 7) / 8];
    let mut spare_vec = vec![0u8; g_bytes_per_spare().max(12)];
    let page_buffer = page_words.as_mut_ptr() as *mut u8;
    let spare_data = spare_vec.as_mut_ptr() as *mut SpareData;
    let cxt = FTL_CXT;

    let ret = vfl_read_raw(src, page_buffer, spare_data as *mut u8, 1, core::ptr::null_mut());
    memset(spare_data as *mut u8, 0xFF, g_bytes_per_spare());
    if ret == ERROR_EMPTYBLOCK {
        memset(page_buffer, 0, g_bytes_per_page());
    } else if ret != 0 {
        (*spare_data).ecc_mark = 0x55;
    }
    (*cxt).nextblockusn = (*cxt).nextblockusn.wrapping_add(1);
    (*spare_data).set_user_usn((*cxt).nextblockusn);
    (*spare_data).set_user_logical_page_number(lpn);
    if is_sequential == 1 && (dest % (*geom()).pages_per_su_blk as u32) == (*geom()).pages_per_su_blk as u32 - 1 {
        (*spare_data).type1 = 0x41;
    } else {
        (*spare_data).type1 = 0x40;
    }
    let ret = vfl_write_raw(dest, page_buffer, spare_data as *mut u8);
    if ret != 0 {
        return 0;
    }
    1
}

unsafe fn ftl_copy_block(l_src: u16, v_dest: u16) -> i32 {
    let mut page_words = vec![0u64; (g_bytes_per_page() + 7) / 8];
    let mut spare_vec = vec![0u8; g_bytes_per_spare().max(12)];
    let page_buffer = page_words.as_mut_ptr() as *mut u8;
    let spare_data = spare_vec.as_mut_ptr() as *mut SpareData;
    let cxt = FTL_CXT;
    let pages_per_su = g_pages_per_su();

    (*cxt).nextblockusn = (*cxt).nextblockusn.wrapping_add(1);

    let mut error = false;
    for i in 0..pages_per_su {
        let lpn = l_src as i32 * pages_per_su + i;
        let ret = ftl_read_internal(lpn, 1, page_buffer);
        memset(spare_data as *mut u8, 0xFF, g_bytes_per_spare());
        if ret != 0 {
            (*spare_data).ecc_mark = 0x55;
        }
        (*spare_data).set_user_logical_page_number(lpn as u32);
        (*spare_data).set_user_usn((*cxt).nextblockusn);
        if i == pages_per_su - 1 {
            (*spare_data).type1 = 0x41;
        } else {
            (*spare_data).type1 = 0x40;
        }
        if vfl_write_raw((v_dest as i32 * pages_per_su + i) as u32, page_buffer, spare_data as *mut u8) != 0 {
            error = true;
            break;
        }
    }

    if error {
        let erase_counter = (*cxt).paw_erase_counter_table.add(v_dest as usize);
        *erase_counter = erase_counter.read().wrapping_add(1);
        (*cxt).paw_read_counter_table.add(v_dest as usize).write(0);
        if vfl_erase(v_dest) != 0 {
            crate::util::buffer_printf("ftl: ftl_copy_block failed to erase after failure!\r\n");
            return 0;
        }
        crate::util::buffer_printf("ftl: ftl_copy_block failed!\r\n");
        return 0;
    }
    1
}

unsafe fn ftl_compact_scattered(p_log: *mut FTLCxtLog) -> i32 {
    let cxt = FTL_CXT;
    FTL_COUNTS_TABLE.compact_scattered_count = FTL_COUNTS_TABLE.compact_scattered_count.wrapping_add(1);

    if (*p_log).pages_current == 0 {
        if ftl_set_free_vb_internal((*p_log).w_vbn) == 0 {
            crate::util::buffer_printf("ftl: ftl_compact_scattered cannot release vb!\r\n");
        }
        (*p_log).w_vbn = 0xFFFF;
        (*cxt).swap_counter = (*cxt).swap_counter.wrapping_add(1);
        return 1;
    }

    let backup = (*cxt).p_log.as_mut_ptr().add(17);
    (*backup).usn = (*p_log).usn;
    (*backup).w_vbn = (*p_log).w_vbn;
    (*backup).w_lbn = (*p_log).w_lbn;
    (*backup).pages_used = (*p_log).pages_used;
    (*backup).pages_current = (*p_log).pages_current;
    (*backup).is_sequential = (*p_log).is_sequential;
    memcpy((*backup).w_page_offsets as *mut u8, (*p_log).w_page_offsets as *const u8, g_pages_per_su() as usize);

    let mut error = false;
    for _ in 0..4 {
        let mut new_block = 0u16;
        if ftl_get_free_vb_internal(&mut new_block) == 0 {
            crate::util::buffer_printf("ftl: ftl_compact_scattered ran out of free vb!\r\n");
            return 0;
        }
        (*p_log).pages_used = 0;
        (*p_log).pages_current = 0;
        (*p_log).is_sequential = 1;
        (*p_log).w_vbn = new_block;

        for page in 0..g_pages_per_su() {
            let offset = *(*p_log).w_page_offsets.add(page as usize);
            if offset != 0xFFFF {
                let lpn = (*p_log).w_lbn as u32 * g_pages_per_su() as u32 + page as u32;
                let new_page = new_block as u32 * g_pages_per_su() as u32 + (*p_log).pages_used as u32;
                let old_page = (*backup).w_vbn as u32 * g_pages_per_su() as u32 + offset as u32;
                if ftl_copy_page(old_page, new_page, lpn, (*p_log).is_sequential) == 0 {
                    error = true;
                    break;
                }
                *(*p_log).w_page_offsets.add(page as usize) = (*p_log).pages_used;
                (*p_log).pages_used = (*p_log).pages_used.wrapping_add(1);
                (*p_log).pages_current = (*p_log).pages_current.wrapping_add(1);
                ftl_check_still_sequential(p_log, page as u32);
            }
        }

        if (*backup).pages_current != (*p_log).pages_current {
            error = true;
        }
        if !error {
            if ftl_set_free_vb_internal((*backup).w_vbn) == 0 {
                crate::util::buffer_printf("ftl: ftl_compact_scattered could not set old Vb free!\r\n");
                return 0;
            }
            return 1;
        }
        if ftl_set_free_vb_internal((*p_log).w_vbn) == 0 {
            crate::util::buffer_printf("ftl: ftl_compact_scattered could not set failed Vb free!\r\n");
        }
        (*p_log).usn = (*backup).usn;
        (*p_log).w_vbn = (*backup).w_vbn;
        (*p_log).w_lbn = (*backup).w_lbn;
        (*p_log).pages_used = (*backup).pages_used;
        (*p_log).pages_current = (*backup).pages_current;
        (*p_log).is_sequential = (*backup).is_sequential;
        memcpy((*p_log).w_page_offsets as *mut u8, (*backup).w_page_offsets as *const u8, g_pages_per_su() as usize);
    }
    0
}

unsafe fn ftl_simple_merge(p_log: *mut FTLCxtLog) -> i32 {
    let cxt = FTL_CXT;
    let mut error = false;
    let mut block = 0u16;
    FTL_COUNTS_TABLE.simple_merge_count = FTL_COUNTS_TABLE.simple_merge_count.wrapping_add(1);

    for _ in 0..4 {
        if ftl_get_free_vb_internal(&mut block) == 0 {
            crate::util::buffer_printf("ftl: ftl_simple_merge can't get free vb!\r\n");
            return 0;
        }
        if ftl_copy_block((*p_log).w_lbn, block) != 0 {
            error = false;
            break;
        }
        error = true;
        if ftl_set_free_vb_internal(block) == 0 {
            crate::util::buffer_printf("ftl: ftl_simple_merge can't set free vb after failure!\r\n");
            return 0;
        }
    }

    if error {
        crate::util::buffer_printf("ftl: ftl_simple_merge failed!\r\n");
        return 0;
    }
    if ftl_set_free_vb_internal((*p_log).w_vbn) == 0 {
        crate::util::buffer_printf("ftl: ftl_simple_merge can't set free scatter vb!\r\n");
        return 0;
    }
    (*p_log).w_vbn = 0xFFFF;
    let old_map = *(*cxt).paw_map_table.add((*p_log).w_lbn as usize);
    if ftl_set_free_vb_internal(old_map) == 0 {
        crate::util::buffer_printf("ftl: ftl_simple_merge can't set free map vb!\r\n");
        return 0;
    }
    *(*cxt).paw_map_table.add((*p_log).w_lbn as usize) = block;
    1
}

unsafe fn ftl_copy_merge(p_log: *mut FTLCxtLog) -> i32 {
    let cxt = FTL_CXT;
    if (*p_log).is_sequential != 1 || (*p_log).pages_current != (*p_log).pages_used {
        crate::util::buffer_printf("ftl: attempted ftl_copy_merge on non-sequential scatter block!\r\n");
        return 0;
    }
    if (*p_log).pages_used >= (*geom()).pages_per_su_blk {
        FTL_COUNTS_TABLE.copy_merge_while_full_count = FTL_COUNTS_TABLE.copy_merge_while_full_count.wrapping_add(1);
    } else {
        FTL_COUNTS_TABLE.copy_merge_while_not_full_count = FTL_COUNTS_TABLE.copy_merge_while_not_full_count.wrapping_add(1);
    }
    while (*p_log).pages_used < (*geom()).pages_per_su_blk {
        let used_idx = (*p_log).pages_used as usize;
        let lpn = (*p_log).w_lbn as u32 * g_pages_per_su() as u32 + used_idx as u32;
        let new_page = (*p_log).w_vbn as u32 * g_pages_per_su() as u32 + used_idx as u32;
        let old_page = *(*cxt).paw_map_table.add((*p_log).w_lbn as usize) as u32
            * g_pages_per_su() as u32 + used_idx as u32;
        if *(*p_log).w_page_offsets.add(used_idx) != 0xFFFF {
            return ftl_simple_merge(p_log);
        }
        if ftl_copy_page(old_page, new_page, lpn, 1) == 0 {
            return ftl_simple_merge(p_log);
        }
        (*p_log).pages_used = (*p_log).pages_used.wrapping_add(1);
    }

    let old_map = *(*cxt).paw_map_table.add((*p_log).w_lbn as usize);
    if ftl_set_free_vb_internal(old_map) == 0 {
        crate::util::buffer_printf("ftl: ftl_copy_merge can't set free map vb!\r\n");
        return 0;
    }
    *(*cxt).paw_map_table.add((*p_log).w_lbn as usize) = (*p_log).w_vbn;
    (*p_log).w_vbn = 0xFFFF;
    1
}

unsafe fn ftl_merge_raw(mut p_log: *mut FTLCxtLog) -> i32 {
    let cxt = FTL_CXT;
    if ftl_mark_unclean() == 0 {
        crate::util::buffer_printf("ftl: merge failed - cannot open new mark context\r\n");
        return 0;
    }

    let mut oldest = u32::MAX;
    let mut most_current = 0u32;
    if p_log.is_null() {
        for i in 0..17usize {
            let p = (*cxt).p_log.as_mut_ptr().add(i);
            if (*p).w_vbn == 0xFFFF {
                continue;
            }
            if (*p).pages_used == 0 || (*p).pages_current == 0 {
                crate::util::buffer_printf("ft: merge error - we still have logs that can be used instead!\r\n");
                return 0;
            }
            if (*p).usn < oldest || ((*p).usn == oldest && (*p).pages_current as u32 > most_current) {
                p_log = p;
                oldest = (*p).usn;
                most_current = (*p).pages_current as u32;
            }
        }
        if p_log.is_null() {
            return 0;
        }
    } else if ((*p_log).pages_current as i32) < (g_pages_per_su() / 2) {
        (*cxt).swap_counter = (*cxt).swap_counter.wrapping_add(1);
        return ftl_compact_scattered(p_log);
    }

    if (*p_log).is_sequential == 1 {
        if ftl_copy_merge(p_log) == 0 {
            crate::util::buffer_printf("ftl: simple merge failed\r\n");
            return 0;
        }
        (*cxt).swap_counter = (*cxt).swap_counter.wrapping_add(1);
        1
    } else {
        if ftl_simple_merge(p_log) == 0 {
            crate::util::buffer_printf("ftl: simple merge failed\r\n");
            return 0;
        }
        (*cxt).swap_counter = (*cxt).swap_counter.wrapping_add(1);
        1
    }
}

pub fn ftl_merge(p_log: &mut FTLCxtLog) -> i32 {
    unsafe { ftl_merge_raw(p_log as *mut FTLCxtLog) }
}

pub fn ftl_auto_wearlevel() -> i32 {
    unsafe { ftl_auto_wearlevel_internal() }
}

unsafe fn ftl_auto_wearlevel_internal() -> i32 {
    let cxt = FTL_CXT;
    let mut smallest_erase_count = 0xFFFFu16;
    let mut least_erased_block = 0u16;
    let mut least_erased_block_lbn = 0u16;
    let mut largest_erase_count = 0u16;
    let mut most_erased_free_block = 0u16;
    let mut most_erased_free_block_idx = 20i32;

    if ftl_mark_unclean() == 0 {
        crate::util::buffer_printf("ftl: auto wearlevel failed due to mark_unclean failure\r\n");
        return 0;
    }

    let next_free = (*cxt).next_free_idx as i32;
    for i in 0..(*cxt).w_num_of_free_vb as i32 {
        let idx = (next_free + i) % 20;
        let free = (*cxt).aw_free_vb[idx as usize];
        if free == 0xFFFF {
            continue;
        }
        let ec = (*cxt).paw_erase_counter_table.add(free as usize).read();
        if most_erased_free_block_idx == 20 || ec > largest_erase_count {
            most_erased_free_block_idx = idx;
            most_erased_free_block = free;
            largest_erase_count = ec;
        }
    }

    let user_su = g_user_su();
    for i in 0..user_su {
        let map = *(*cxt).paw_map_table.add(i as usize);
        let ec = (*cxt).paw_erase_counter_table.add(map as usize).read();
        if ec > largest_erase_count {
            largest_erase_count = ec;
        }
        if !ftl_get_log(i as u16).is_null() {
            continue;
        }
        if ec < smallest_erase_count {
            least_erased_block_lbn = i as u16;
            least_erased_block = map;
            smallest_erase_count = ec;
        }
    }

    if largest_erase_count == 0 {
        return 1;
    }
    if (largest_erase_count as i32 - smallest_erase_count as i32) < 5 {
        return 1;
    }

    let erase_counter = (*cxt).paw_erase_counter_table.add(most_erased_free_block as usize);
    *erase_counter = erase_counter.read().wrapping_add(1);
    (*cxt).paw_read_counter_table.add(most_erased_free_block as usize).write(0);

    if vfl_erase(most_erased_free_block) != 0 {
        crate::util::buffer_printf("ftl: auto wear-level cannot erase most erased free block\r\n");
        return 0;
    }
    FTL_COUNTS_TABLE.block_swap_count = FTL_COUNTS_TABLE.block_swap_count.wrapping_add(1);

    if ftl_copy_block(least_erased_block_lbn, most_erased_free_block) == 0 {
        crate::util::buffer_printf("ftl: auto wear-level cannot copy least erased to most erased\r\n");
        return 0;
    }
    *(*cxt).paw_map_table.add(least_erased_block_lbn as usize) = most_erased_free_block;

    let erase_counter = (*cxt).paw_erase_counter_table.add(least_erased_block as usize);
    *erase_counter = erase_counter.read().wrapping_add(1);
    (*cxt).paw_read_counter_table.add(least_erased_block as usize).write(0);
    if vfl_erase(least_erased_block) != 0 {
        crate::util::buffer_printf("ftl: auto wear-level cannot erase previously least erased block\r\n");
        return 0;
    }
    if most_erased_free_block_idx >= 0 && most_erased_free_block_idx < 20 {
        (*cxt).aw_free_vb[most_erased_free_block_idx as usize] = least_erased_block;
    }
    1
}

pub fn ftl_write(logical_page_number: i32, total_pages_to_write: i32, p_buf: *mut u8) -> i32 {
    unsafe { ftl_write_internal(logical_page_number, total_pages_to_write, p_buf) }
}

unsafe fn ftl_write_internal(logical_page_number: i32, total_pages_to_write: i32, p_buf: *mut u8) -> i32 {
    let cxt = FTL_CXT;
    FTL_COUNTS_TABLE.total_pages_written = FTL_COUNTS_TABLE.total_pages_written.wrapping_add(total_pages_to_write as i64 as u64);
    FTL_COUNTS_TABLE.total_writes = FTL_COUNTS_TABLE.total_writes.wrapping_add(1);

    if p_buf.is_null() {
        return ERROR_ARG;
    }
    if total_pages_to_write == 0
        || (logical_page_number.wrapping_add(total_pages_to_write) as u32) >= (*geom()).user_pages_total
    {
        crate::util::buffer_printf("ftl: write has invalid input parameters\r\n");
        return ERROR_INPUT;
    }

    if ftl_mark_unclean() == 0 {
        crate::util::buffer_printf("ftl: write could not mark FTL as unclean!\r\n");
        return ERROR_ARG;
    }

    let mut page_words = vec![0u64; (g_bytes_per_page() + 7) / 8];
    let mut spare_vec = vec![0u8; g_bytes_per_spare().max(12)];
    let _ = &mut page_words;
    let spare_data = spare_vec.as_mut_ptr() as *mut SpareData;
    let bytes_per_page = g_bytes_per_page();
    let pages_per_su = g_pages_per_su();

    let result: i32 = 'write: {
        let mut i = 0i32;
        while i < total_pages_to_write {
            let lbn = (logical_page_number + i) / pages_per_su;
            let offset = (logical_page_number + i) - (lbn * pages_per_su);
            let mut p_log = ftl_prepare_log(lbn as u16);
            if p_log.is_null() {
                crate::util::buffer_printf("ftl: write failed to prepare log!\r\n");
                break 'write ERROR_ARG;
            }

            if offset == 0 && (total_pages_to_write - i) >= pages_per_su {
                let vblock: u16;
                if (*p_log).pages_used != 0 {
                    if ftl_set_free_vb_internal((*p_log).w_vbn) == 0 {
                        crate::util::buffer_printf("ftl: write failed to set a free Vb when replacing an entire block!\r\n");
                        break 'write ERROR_ARG;
                    }
                    let mut nb = 0u16;
                    if ftl_get_free_vb_internal(&mut nb) == 0 {
                        crate::util::buffer_printf("ftl: write failed to get a free Vb for replacing an entire block!\r\n");
                        break 'write ERROR_ARG;
                    }
                    vblock = nb;
                } else {
                    vblock = (*p_log).w_vbn;
                }
                (*p_log).w_vbn = 0xFFFF;
                (*cxt).nextblockusn = (*cxt).nextblockusn.wrapping_add(1);

                for j in 0..pages_per_su {
                    memset(spare_data as *mut u8, 0xFF, g_bytes_per_spare());
                    (*spare_data).set_user_logical_page_number((logical_page_number + i + j) as u32);
                    (*spare_data).set_user_usn((*cxt).nextblockusn);
                    if j == pages_per_su - 1 {
                        (*spare_data).type1 = 0x41;
                    } else {
                        (*spare_data).type1 = 0x40;
                    }
                    let mut tries = 0;
                    while tries < 4 {
                        if vfl_write_raw(
                            (vblock as i32 * pages_per_su + j) as u32,
                            p_buf.add(((i + j) as usize) * bytes_per_page),
                            spare_data as *mut u8,
                        ) == 0
                        {
                            break;
                        }
                        tries += 1;
                    }
                    if tries == 4 {
                        crate::util::buffer_printf("ftl: write error during writing replacement block!\r\n");
                    }
                }

                let old_map = *(*cxt).paw_map_table.add(lbn as usize);
                if ftl_set_free_vb_internal(old_map) == 0 {
                    crate::util::buffer_printf("ftl: write failed to set a free Vb after writing replacement block!\r\n");
                    break 'write ERROR_ARG;
                }
                *(*cxt).paw_map_table.add(lbn as usize) = vblock;
                i += pages_per_su;
            } else {
                if (*p_log).pages_used == (*geom()).pages_per_su_blk {
                    if ftl_merge_raw(p_log) == 0 {
                        crate::util::buffer_printf("ftl: write failed to merge in the log!\r\n");
                        break 'write ERROR_ARG;
                    }
                    p_log = ftl_prepare_log(lbn as u16);
                    if p_log.is_null() {
                        crate::util::buffer_printf("ftl: write failed to prepare log after merging!\r\n");
                        break 'write ERROR_ARG;
                    }
                }

                let mut pages_can_write = total_pages_to_write - i;
                if pages_can_write > (pages_per_su - (*p_log).pages_used as i32) {
                    pages_can_write = pages_per_su - (*p_log).pages_used as i32;
                }
                if pages_can_write > (pages_per_su - offset) {
                    pages_can_write = pages_per_su - offset;
                }
                let orig_pages_used = (*p_log).pages_used as i32;

                for j in 0..pages_can_write {
                    memset(spare_data as *mut u8, 0xFF, g_bytes_per_spare());
                    (*spare_data).set_user_logical_page_number((logical_page_number + i + j) as u32);
                    (*cxt).nextblockusn = (*cxt).nextblockusn.wrapping_add(1);
                    (*spare_data).set_user_usn((*cxt).nextblockusn);
                    if ((orig_pages_used + j) == pages_per_su - 1) && (*p_log).is_sequential != 0 {
                        (*spare_data).type1 = 0x41;
                    } else {
                        (*spare_data).type1 = 0x40;
                    }
                    let abspage = (*p_log).w_vbn as i32 * pages_per_su + orig_pages_used + j;
                    let mut tries = 0;
                    while tries < 4 {
                        if vfl_write_raw(
                            abspage as u32,
                            p_buf.add(((i + j) as usize) * bytes_per_page),
                            spare_data as *mut u8,
                        ) == 0
                        {
                            break;
                        }
                        tries += 1;
                    }
                    if tries == 4 {
                        crate::util::buffer_printf("ftl: write error during writing to log!\r\n");
                    }

                    let page_off = *(*p_log).w_page_offsets.add((offset + j) as usize);
                    if page_off == 0xFFFF {
                        (*p_log).pages_current = (*p_log).pages_current.wrapping_add(1);
                    }
                    *(*p_log).w_page_offsets.add((offset + j) as usize) = (orig_pages_used + j) as u16;
                    (*p_log).pages_used = (*p_log).pages_used.wrapping_add(1);
                    if (*p_log).is_sequential == 1 {
                        ftl_check_still_sequential(p_log, (offset + j) as u32);
                    }
                }
                i += pages_can_write;
            }
        }

        if (*cxt).swap_counter >= 300 {
            for _ in 0..4 {
                if ftl_auto_wearlevel_internal() != 0 {
                    (*cxt).swap_counter = (*cxt).swap_counter.wrapping_sub(20);
                    break;
                }
            }
        }
        0
    };
    result
}

pub fn ftl_sync() -> i32 {
    unsafe {
        let cxt = FTL_CXT;
        if (*cxt).clean != 0 {
            return 1;
        }
        check_for_dirty_free_vb();
        if (*cxt).swap_counter >= 20 {
            for _ in 0..4 {
                if ftl_auto_wearlevel_internal() != 0 {
                    (*cxt).swap_counter = (*cxt).swap_counter.wrapping_sub(20);
                    break;
                }
            }
        }
        for _ in 0..4 {
            if ftl_commit_cxt_internal() != 0 {
                return 1;
            } else {
                let block = (*cxt).ftl_ctrl_page / (*geom()).pages_per_su_blk as u32;
                (*cxt).ftl_ctrl_page = block * (*geom()).pages_per_su_blk as u32
                    + (*geom()).pages_per_su_blk as u32 - 1;
            }
        }
        0
    }
}

unsafe fn ftl_setup_impl() -> i32 {
    if HAS_FTL_INIT.load(Ordering::Relaxed) {
        return 0;
    }

    let nand_ret = nand_setup();

    GEOMETRY = nand_get_geometry();
    FTL_DATA = nand_get_ftl_data();

    // On hardware without a usable NAND chip nand_setup() leaves the geometry
    // zeroed. The original C code would later divide by bytesPerPage (zero)
    // inside FTL_Init; bail out cleanly instead of panicking on the host.
    if nand_ret != 0 || g_bytes_per_page() == 0 || g_pages_per_su() == 0 {
        crate::util::buffer_printf("ftl: NAND not available\r\n");
        return -1;
    }

    if vfl_init() != 0 {
        crate::util::buffer_printf("ftl: VFL_Init failed\r\n");
        return -1;
    }

    if ftl_init_internal() != 0 {
        crate::util::buffer_printf("ftl: FTL_Init failed\r\n");
        return -1;
    }

    let mut found_signature = false;
    let mut page_words = vec![0u64; (g_bytes_per_page() + 7) / 8];
    let buffer = page_words.as_mut_ptr() as *mut u8;
    let mut i = 0;
    while i < g_pages_per_block() {
        let ret = nand_read_alternate_ecc(0, i, buffer);
        if ret == 0 {
            let id = (buffer as *const u32).read_unaligned();
            if id == FTL_ID_V1 || id == FTL_ID_V2 || id == FTL_ID_V3 {
                crate::util::buffer_printf(&format!("ftl: Found production format: {:x}\r\n", id));
                found_signature = true;
                break;
            }
        }
        i += 1;
    }

    if !found_signature || has_device_info_bbt() == 0 {
        crate::util::buffer_printf("ftl: no signature or production format.\r\n");
        return -1;
    }

    if vfl_open_impl() != 0 {
        crate::util::buffer_printf("ftl: VFL_Open failed\r\n");
        return -1;
    }

    let mut pages_available = 0i32;
    let mut bytes_per_page = 0i32;
    if ftl_open_impl(&mut pages_available, &mut bytes_per_page) != 0 {
        crate::util::buffer_printf("ftl: FTL_Open failed\r\n");
        return -1;
    }

    HAS_FTL_INIT.store(true, Ordering::Relaxed);
    0
}

pub fn ftl_setup() -> i32 {
    unsafe { ftl_setup_impl() }
}

pub fn vfl_open() -> i32 {
    unsafe { vfl_open_impl() }
}

pub fn vfl_close() -> i32 {
    0
}

pub fn ftl_open(pages_available: &mut i32, bytes_per_page: &mut i32) -> i32 {
    unsafe { ftl_open_impl(pages_available as *mut i32, bytes_per_page as *mut i32) }
}

/// C `ftl_read`: read `size` bytes at byte offset `offset` using page-based
/// `FTL_Read`, returning TRUE (1) on success and FALSE (0) on failure.
pub unsafe fn ftl_read_bytes(buffer: *mut u8, offset: u64, size: i32) -> i32 {
    let bytes_per_page = g_bytes_per_page();
    let mut cur_loc = buffer;
    let mut cur_page = (offset / bytes_per_page as u64) as i32;
    let mut to_read = size;
    let mut page_offset = (offset % bytes_per_page as u64) as usize;
    let mut tbuf = vec![0u8; bytes_per_page];

    while to_read > 0 {
        if ftl_read_internal(cur_page, 1, tbuf.as_mut_ptr()) != 0 {
            return 0;
        }
        let avail = bytes_per_page - page_offset;
        let read = if avail > to_read as usize { to_read as usize } else { avail };
        memcpy(cur_loc, tbuf.as_ptr().add(page_offset), read);
        cur_loc = cur_loc.add(read);
        to_read -= read as i32;
        page_offset = 0;
        cur_page += 1;
    }
    1
}

/// C `ftl_write`: byte-offset read-modify-write wrapper around `FTL_Write`.
pub unsafe fn ftl_write_bytes(buffer: *mut u8, offset: u64, size: i32) -> i32 {
    let bytes_per_page = g_bytes_per_page();
    let mut cur_loc = buffer;
    let mut cur_page = (offset / bytes_per_page as u64) as i32;
    let mut to_write = size;
    let mut page_offset = (offset % bytes_per_page as u64) as usize;
    let mut tbuf = vec![0u8; bytes_per_page];

    while to_write > 0 {
        if ftl_read_internal(cur_page, 1, tbuf.as_mut_ptr()) != 0 {
            return 0;
        }
        let avail = bytes_per_page - page_offset;
        let write = if avail > to_write as usize { to_write as usize } else { avail };
        memcpy(tbuf.as_mut_ptr().add(page_offset), cur_loc, write);
        if ftl_write_internal(cur_page, 1, tbuf.as_mut_ptr()) != 0 {
            return 0;
        }
        cur_loc = cur_loc.add(write);
        to_write -= write as i32;
        page_offset = 0;
        cur_page += 1;
    }
    1
}

pub fn ftl_printdata() {
    unsafe {
        let cxt = FTL_CXT;
        if cxt.is_null() {
            return;
        }
        crate::util::buffer_printf(&format!("usnDec: {}\r\n", (*cxt).usn_dec));
        crate::util::buffer_printf(&format!("nextblockusn: {}\r\n", (*cxt).nextblockusn));
        crate::util::buffer_printf(&format!("nextFreeIdx: {}\r\n", (*cxt).next_free_idx));
        crate::util::buffer_printf(&format!("swapCounter: {}\r\n", (*cxt).swap_counter));
        crate::util::buffer_printf(&format!(
            "eraseCounterPagesDirty: {}\r\n",
            (*cxt).erase_counter_pages_dirty
        ));
        crate::util::buffer_printf(&format!("unk3: {}\r\n", (*cxt).unk3));
        crate::util::buffer_printf(&format!("FTLCtrlPage: {}\r\n", (*cxt).ftl_ctrl_page));
        crate::util::buffer_printf(&format!("clean: {}\r\n", (*cxt).clean));
        crate::util::buffer_printf(&format!("field_3C8: {}\r\n", (*cxt).field_3c8));
        crate::util::buffer_printf(&format!(
            "page_for_FTLCountsTable: {}\r\n",
            (*cxt).page_for_ftl_counts_table
        ));
        crate::util::buffer_printf(&format!(
            "hasFTLCountsTable: {}\r\n",
            (*cxt).has_ftl_counts_table
        ));
        crate::util::buffer_printf(&format!("Total read count: {}\r\n", (*cxt).total_read_count));

        crate::util::buffer_printf(&format!("Free virtual blocks: {}\r\n", (*cxt).w_num_of_free_vb));
        for i in 0..(*cxt).w_num_of_free_vb as usize {
            if i < 20 {
                crate::util::buffer_printf(&format!("\t{}: {}\r\n", i, (*cxt).aw_free_vb[i]));
            }
        }

        crate::util::buffer_printf("Pages for pawMapTable:\r\n");
        for i in 0..18usize {
            crate::util::buffer_printf(&format!("\t{}: {}\r\n", i, (*cxt).pages_for_paw_map_table[i]));
        }

        crate::util::buffer_printf("Pages for pawEraseCounterTable:\r\n");
        for i in 0..36usize {
            crate::util::buffer_printf(&format!(
                "\t{}: {}\r\n",
                i, (*cxt).pages_for_paw_erase_counter_table[i]
            ));
        }

        crate::util::buffer_printf("Pages for wPageOffsets:\r\n");
        for i in 0..34usize {
            crate::util::buffer_printf(&format!("\t{}: {}\r\n", i, (*cxt).pages_for_w_page_offsets[i]));
        }

        crate::util::buffer_printf("Pages for pawReadCounterTable:\r\n");
        for i in 0..36usize {
            crate::util::buffer_printf(&format!(
                "\t{}: {}\r\n",
                i, (*cxt).pages_for_paw_read_counter_table[i]
            ));
        }

        crate::util::buffer_printf("Log blocks (page-by-page remapping):\r\n");
        for i in 0..17usize {
            if (*cxt).p_log[i].w_vbn == 0xFFFF {
                continue;
            }
            crate::util::buffer_printf(&format!(
                "\tpLog {}: logical block {} => virtual block {}\r\n",
                i, (*cxt).p_log[i].w_lbn, (*cxt).p_log[i].w_vbn
            ));
            for j in 0..g_pages_per_su() {
                if j >= 0 {
                    let offs = (*cxt).p_log[i].w_page_offsets;
                    if !offs.is_null() {
                        let off = *offs.add(j as usize);
                        if off != 0xFFFF {
                            crate::util::buffer_printf(&format!("\t\tpage {} => page {}\r\n", j, off));
                        }
                    }
                }
            }
        }

        crate::util::buffer_printf("Block map:\r\n");
        for i in 0..g_user_su() {
            if i >= 0 {
                crate::util::buffer_printf(&format!(
                    "\tlogical block {} => virtual block {}\r\n",
                    i,
                    *(*cxt).paw_map_table.add(i as usize)
                ));
            }
        }

        crate::util::buffer_printf("Read counts:\r\n");
        for i in 0..g_user_su() {
            if i >= 0 {
                crate::util::buffer_printf(&format!(
                    "\tvirtual block {}: {}\r\n",
                    i,
                    *(*cxt).paw_read_counter_table.add(i as usize)
                ));
            }
        }

        crate::util::buffer_printf("Erase counts:\r\n");
        for i in 0..g_user_su() {
            if i >= 0 {
                crate::util::buffer_printf(&format!(
                    "\tvirtual block {}: {}\r\n",
                    i,
                    *(*cxt).paw_erase_counter_table.add(i as usize)
                ));
            }
        }
    }
}

/// Trait implementation exposing the low-level FTL through the generic FTL
/// abstraction, preserving the historical public symbol.
pub struct S5l8900FtlOps;

impl crate::ftl::FtlOps for S5l8900FtlOps {
    fn open(&mut self, _vfl: &mut crate::vfl::VflDevice) -> u32 {
        if ftl_setup() == 0 { 0 } else { crate::error::EINVAL }
    }
    fn close(&mut self) {
        let _ = ftl_sync();
    }
    fn read_single_page(&mut self, page: u32, buffer: &mut [u8]) -> u32 {
        let ret = ftl_read(page as i32, 1, buffer.as_mut_ptr());
        if ret == 0 { 0 } else { crate::error::EIO }
    }
    fn write_single_page(&mut self, page: u32, buffer: &mut [u8]) -> u32 {
        let ret = ftl_write(page as i32, 1, buffer.as_mut_ptr());
        if ret == 0 { 0 } else { crate::error::EIO }
    }
}

struct S5l8900MtdOps;

impl crate::mtd::MtdOps for S5l8900MtdOps {
    fn read(&mut self, off: u64, dest: &mut [u8]) -> u32 {
        let ret = unsafe { ftl_read_bytes(dest.as_mut_ptr(), off, dest.len() as i32) };
        if ret == 0 { crate::error::EIO } else { dest.len() as u32 }
    }
    fn write(&mut self, off: u64, src: &[u8]) -> u32 {
        let mut tmp = src.to_vec();
        let ret = unsafe { ftl_write_bytes(tmp.as_mut_ptr(), off, tmp.len() as i32) };
        if ret == 0 { crate::error::EIO } else { tmp.len() as u32 }
    }
    fn block_size(&mut self) -> i64 {
        unsafe { g_bytes_per_page() as i64 }
    }
    fn size(&mut self) -> i64 {
        -1
    }
}

pub fn ftl_init() {
    if ftl_setup() == 0 {
        let mtd_dev = crate::mtd::Mtd::new(
            crate::fourcc(b"FTL\0"),
            "Apple FTL Layer",
            crate::mtd::MtdUsage::Filesystem,
            Box::new(S5l8900MtdOps),
        );
        let _ = crate::mtd::register_mtd_device(mtd_dev);
    }
}

pub unsafe fn VFL_Erase(block: u16) -> i32 {
    vfl_erase(block)
}

pub unsafe fn VFL_Read(
    virtual_page_number: u32,
    buffer: *mut u8,
    spare: *mut u8,
    empty_ok: i32,
    refresh_page: *mut i32,
) -> i32 {
    vfl_read_raw(virtual_page_number, buffer, spare, empty_ok, refresh_page)
}

pub unsafe fn VFL_Write(virtual_page_number: u32, buffer: *mut u8, spare: *mut u8) -> i32 {
    vfl_write_raw(virtual_page_number, buffer, spare)
}

pub unsafe fn FTL_Read(logical_page_number: i32, total_pages_to_read: i32, p_buf: *mut u8) -> i32 {
    ftl_read_internal(logical_page_number, total_pages_to_read, p_buf)
}

pub unsafe fn FTL_Write(logical_page_number: i32, total_pages_to_write: i32, p_buf: *mut u8) -> i32 {
    ftl_write_internal(logical_page_number, total_pages_to_write, p_buf)
}

pub fn register_commands() {
    fn cmd_vfl_read(argv: &[String]) -> u32 {
        if argv.len() < 3 {
            crate::util::buffer_printf(&format!("Usage: {} <address> <page>\r\n", argv[0]));
            return u32::MAX;
        }
        let address = crate::util::parse_number_u32(&argv[1]);
        let page = crate::util::parse_number_u32(&argv[2]);
        crate::util::buffer_printf(&format!(
            "Reading virtual page {} into 0x{:x}\r\n", page, address));
        let ret = unsafe {
            VFL_Read(page, address as *mut u8, core::ptr::null_mut(), 1, core::ptr::null_mut())
        };
        crate::util::buffer_printf(&format!("VFL_read: {:x}\r\n", ret));
        0
    }

    fn cmd_vfl_erase(argv: &[String]) -> u32 {
        if argv.len() < 2 {
            crate::util::buffer_printf(&format!("Usage: {} <block> [count]\r\n", argv[0]));
            return u32::MAX;
        }
        let count = if argv.len() < 3 { 1 } else { crate::util::parse_number_u32(&argv[2]) };
        let mut block = crate::util::parse_number_u32(&argv[1]);
        let first_block = block;
        while block < first_block.wrapping_add(count) {
            let ret = vfl_erase(block as u16);
            crate::util::buffer_printf(&format!("VFL_Erase({}): {:x}\r\n", block, ret));
            block = block.wrapping_add(1);
        }
        0
    }

    fn cmd_ftl_read(argv: &[String]) -> u32 {
        if argv.len() < 4 {
            crate::util::buffer_printf(&format!("Usage: {} <address> <lpn> <pages>\r\n", argv[0]));
            return u32::MAX;
        }
        let address = crate::util::parse_number_u32(&argv[1]);
        let page = crate::util::parse_number_u32(&argv[2]);
        let pages = crate::util::parse_number_u32(&argv[3]);
        crate::util::buffer_printf(&format!(
            "Reading {} pages, starting at {} into 0x{:x}\r\n", pages, page, address));
        let ret = unsafe { FTL_Read(page as i32, pages as i32, address as *mut u8) };
        crate::util::buffer_printf(&format!("FTL_read: {:x}\r\n", ret));
        0
    }

    fn cmd_ftl_sync(_argv: &[String]) -> u32 {
        crate::util::buffer_printf("Syncing FTL...\r\n");
        if ftl_sync() != 0 {
            crate::util::buffer_printf("Success!\r\n");
        } else {
            crate::util::buffer_printf("Error.\r\n");
        }
        0
    }

    fn cmd_bdev_read(argv: &[String]) -> u32 {
        if argv.len() < 4 {
            crate::util::buffer_printf(&format!("Usage: {} <address> <offset> <bytes>\r\n", argv[0]));
            return u32::MAX;
        }
        let address = crate::util::parse_number_u32(&argv[1]);
        let offset = crate::util::parse_number_u32(&argv[2]);
        let bytes = crate::util::parse_number_u32(&argv[3]);
        crate::util::buffer_printf(&format!(
            "Reading {} bytes, starting at {} into 0x{:x}\r\n", bytes, offset, address));
        let ret = unsafe { ftl_read_bytes(address as *mut u8, offset as u64, bytes as i32) };
        crate::util::buffer_printf(&format!("ftl_read: {:x}\r\n", ret));
        0
    }

    fn cmd_ftl_mapping(_argv: &[String]) -> u32 {
        ftl_printdata();
        0
    }

    for (name, description, routine) in [
        ("vfl_read", "read a page of VFL into RAM", cmd_vfl_read as crate::commands::CommandRoutine),
        ("vfl_erase", "erase a block of VFL", cmd_vfl_erase),
        ("ftl_read", "read a page of FTL into RAM", cmd_ftl_read),
        ("ftl_sync", "commit the current FTL context", cmd_ftl_sync),
        ("bdev_read", "read bytes from a NAND block device", cmd_bdev_read),
        ("ftl_mapping", "print FTL mapping information", cmd_ftl_mapping),
    ] {
        crate::commands::register_command(crate::commands::OpibCommand { name, description, routine });
    }
}
