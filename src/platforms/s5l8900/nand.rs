//! Port of `plat-s5l8900/nand.c` and `s5l8900/nand.h`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::{clock_gate_switch, clock_get_frequency};
use super::dma::{dma_finish, dma_perform, dma_request};
use super::platform::*;
use super::timer::{has_elapsed, timer_get_system_microtime, udelay};
use crate::arch_arm::asmhelpers::{clean_and_invalidate_cpu_data_cache, clean_cpu_data_cache};
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::{FrequencyBase, ON};
use core::sync::atomic::{AtomicBool, Ordering};

pub const ERROR_ARG: i32 = 0x8001_0000u32 as i32;
pub const ERROR_NAND: i32 = 0x8002_0000u32 as i32;
pub const ERROR_TIMEOUT: i32 = 0x1F;
pub const ERROR_ECC: i32 = 0x17;
pub const ERROR_EMPTYBLOCK: i32 = 1;
const SECTOR_SIZE: usize = 512;

#[derive(Clone, Copy, Debug, Default)]
pub struct NANDDeviceType {
    pub id: u32,
    pub blocks_per_bank: u16,
    pub pages_per_block: u16,
    pub sectors_per_page: u16,
    pub bytes_per_spare: u16,
    pub wp_pulse_time: u8,
    pub we_high_hold_time: u8,
    pub nand_setting3: u8,
    pub nand_setting4: u8,
    pub user_su_blks_total: u32,
    pub ecc1: u32,
    pub ecc2: u32,
}

#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct NANDFTLData {
    pub sys_su_blks: u16,
    pub field_2: u16,
    pub field_4: u16,
    pub field_6: u16,
    pub field_8: u16,
}

#[derive(Clone, Copy, Debug, Default)]
#[repr(C, packed)]
pub struct SpareData {
    // Anonymous union in C: `user` and `meta` share the first eight bytes.
    pub logical_page_number: u32,
    pub usn: u32,
    pub type2: u8,
    pub type1: u8,
    pub ecc_mark: u8,
    pub field_b: u8,
}

impl SpareData {
    #[inline]
    pub fn user_logical_page_number(&self) -> u32 {
        unsafe { (self as *const SpareData as *const u32).read_unaligned() }
    }
    #[inline]
    pub fn set_user_logical_page_number(&mut self, v: u32) {
        unsafe { (self as *mut SpareData as *mut u32).write_unaligned(v); }
    }
    #[inline]
    pub fn user_usn(&self) -> u32 {
        unsafe { (self as *const SpareData as *const u32).add(1).read_unaligned() }
    }
    #[inline]
    pub fn set_user_usn(&mut self, v: u32) {
        unsafe { (self as *mut SpareData as *mut u32).add(1).write_unaligned(v); }
    }
    #[inline]
    pub fn meta_usn_dec(&self) -> u32 { self.user_logical_page_number() }
    #[inline]
    pub fn set_meta_usn_dec(&mut self, v: u32) { self.set_user_logical_page_number(v); }
    #[inline]
    pub fn meta_idx(&self) -> u16 {
        unsafe { (self as *const SpareData as *const u16).add(2).read_unaligned() }
    }
    #[inline]
    pub fn set_meta_idx(&mut self, v: u16) {
        unsafe { (self as *mut SpareData as *mut u16).add(2).write_unaligned(v); }
    }
    #[inline]
    pub fn meta_field_6(&self) -> u8 { unsafe { *((self as *const SpareData as *const u8).add(6)) } }
    #[inline]
    pub fn set_meta_field_6(&mut self, v: u8) { unsafe { *((self as *mut SpareData as *mut u8).add(6)) = v; } }
    #[inline]
    pub fn meta_field_7(&self) -> u8 { unsafe { *((self as *const SpareData as *const u8).add(7)) } }
    #[inline]
    pub fn set_meta_field_7(&mut self, v: u8) { unsafe { *((self as *mut SpareData as *mut u8).add(7)) = v; } }
}

#[derive(Clone, Copy, Debug)]
pub struct NANDData {
    pub field_0: u32,
    pub field_4: u16,
    pub sectors_per_page: u16,
    pub pages_per_block: u16,
    pub pages_per_su_blk: u16,
    pub pages_per_bank: u32,
    pub pages_total: u32,
    pub su_blks_total: u16,
    pub user_su_blks_total: u16,
    pub user_pages_total: u32,
    pub blocks_per_bank: u16,
    pub bytes_per_page: u16,
    pub bytes_per_spare: u16,
    pub field_22: u16,
    pub field_24: u32,
    pub device_id: u32,
    pub banks_total: u16,
    pub field_2e: u8,
    pub field_2f: u8,
    pub banks_table: *mut i32,
}

impl Default for NANDData {
    fn default() -> Self {
        NANDData {
            field_0: 0, field_4: 0, sectors_per_page: 0, pages_per_block: 0,
            pages_per_su_blk: 0, pages_per_bank: 0, pages_total: 0, su_blks_total: 0,
            user_su_blks_total: 0, user_pages_total: 0, blocks_per_bank: 0,
            bytes_per_page: 0, bytes_per_spare: 0, field_22: 0, field_24: 0,
            device_id: 0, banks_total: 0, field_2e: 0, field_2f: 0,
            banks_table: core::ptr::null_mut(),
        }
    }
}

static SUPPORTED_DEVICES: [NANDDeviceType; 15] = [
    NANDDeviceType { id: 0x2555D5EC, blocks_per_bank: 8192, pages_per_block: 128, sectors_per_page: 4, bytes_per_spare: 64, wp_pulse_time: 4, we_high_hold_time: 2, nand_setting3: 4, nand_setting4: 2, user_su_blks_total: 7744, ecc1: 4, ecc2: 6 },
    NANDDeviceType { id: 0xB614D5EC, blocks_per_bank: 4096, pages_per_block: 128, sectors_per_page: 8, bytes_per_spare: 128, wp_pulse_time: 4, we_high_hold_time: 2, nand_setting3: 4, nand_setting4: 2, user_su_blks_total: 3872, ecc1: 4, ecc2: 6 },
    NANDDeviceType { id: 0xB655D7EC, blocks_per_bank: 8192, pages_per_block: 128, sectors_per_page: 8, bytes_per_spare: 128, wp_pulse_time: 4, we_high_hold_time: 2, nand_setting3: 4, nand_setting4: 2, user_su_blks_total: 7744, ecc1: 4, ecc2: 6 },
    NANDDeviceType { id: 0xA514D3AD, blocks_per_bank: 4096, pages_per_block: 128, sectors_per_page: 4, bytes_per_spare: 64, wp_pulse_time: 4, we_high_hold_time: 2, nand_setting3: 4, nand_setting4: 2, user_su_blks_total: 3872, ecc1: 4, ecc2: 6 },
    NANDDeviceType { id: 0xA555D5AD, blocks_per_bank: 8192, pages_per_block: 128, sectors_per_page: 4, bytes_per_spare: 64, wp_pulse_time: 4, we_high_hold_time: 2, nand_setting3: 4, nand_setting4: 2, user_su_blks_total: 7744, ecc1: 4, ecc2: 6 },
    NANDDeviceType { id: 0xB614D5AD, blocks_per_bank: 4096, pages_per_block: 128, sectors_per_page: 8, bytes_per_spare: 128, wp_pulse_time: 4, we_high_hold_time: 2, nand_setting3: 4, nand_setting4: 2, user_su_blks_total: 3872, ecc1: 4, ecc2: 6 },
    NANDDeviceType { id: 0xB655D7AD, blocks_per_bank: 8192, pages_per_block: 128, sectors_per_page: 8, bytes_per_spare: 128, wp_pulse_time: 4, we_high_hold_time: 2, nand_setting3: 4, nand_setting4: 2, user_su_blks_total: 7744, ecc1: 4, ecc2: 6 },
    NANDDeviceType { id: 0xA585D598, blocks_per_bank: 8320, pages_per_block: 128, sectors_per_page: 4, bytes_per_spare: 64, wp_pulse_time: 6, we_high_hold_time: 2, nand_setting3: 4, nand_setting4: 2, user_su_blks_total: 7744, ecc1: 4, ecc2: 6 },
    NANDDeviceType { id: 0xBA94D598, blocks_per_bank: 4096, pages_per_block: 128, sectors_per_page: 8, bytes_per_spare: 216, wp_pulse_time: 6, we_high_hold_time: 2, nand_setting3: 4, nand_setting4: 2, user_su_blks_total: 3872, ecc1: 8, ecc2: 8 },
    NANDDeviceType { id: 0xBA95D798, blocks_per_bank: 8192, pages_per_block: 128, sectors_per_page: 8, bytes_per_spare: 216, wp_pulse_time: 6, we_high_hold_time: 2, nand_setting3: 4, nand_setting4: 2, user_su_blks_total: 7744, ecc1: 8, ecc2: 8 },
    NANDDeviceType { id: 0x3ED5D789, blocks_per_bank: 8192, pages_per_block: 128, sectors_per_page: 8, bytes_per_spare: 216, wp_pulse_time: 4, we_high_hold_time: 2, nand_setting3: 4, nand_setting4: 2, user_su_blks_total: 7744, ecc1: 8, ecc2: 8 },
    NANDDeviceType { id: 0x3E94D589, blocks_per_bank: 4096, pages_per_block: 128, sectors_per_page: 8, bytes_per_spare: 216, wp_pulse_time: 4, we_high_hold_time: 2, nand_setting3: 4, nand_setting4: 2, user_su_blks_total: 3872, ecc1: 8, ecc2: 8 },
    NANDDeviceType { id: 0x3ED5D72C, blocks_per_bank: 8192, pages_per_block: 128, sectors_per_page: 8, bytes_per_spare: 216, wp_pulse_time: 4, we_high_hold_time: 2, nand_setting3: 4, nand_setting4: 2, user_su_blks_total: 7744, ecc1: 8, ecc2: 8 },
    NANDDeviceType { id: 0x3E94D52C, blocks_per_bank: 4096, pages_per_block: 128, sectors_per_page: 8, bytes_per_spare: 216, wp_pulse_time: 4, we_high_hold_time: 2, nand_setting3: 4, nand_setting4: 2, user_su_blks_total: 3872, ecc1: 8, ecc2: 8 },
    NANDDeviceType { id: 0, blocks_per_bank: 0, pages_per_block: 0, sectors_per_page: 0, bytes_per_spare: 0, wp_pulse_time: 0, we_high_hold_time: 0, nand_setting3: 0, nand_setting4: 0, user_su_blks_total: 0, ecc1: 0, ecc2: 0 },
];

pub static HAS_NAND_INIT: AtomicBool = AtomicBool::new(false);
static mut BANKS_TABLE: [i32; NAND_NUM_BANKS] = [0; NAND_NUM_BANKS];
static mut ECC_TYPE: i32 = 0;
static mut WE_HIGH_HOLD_TIME: u8 = 0;
static mut WP_PULSE_TIME: u8 = 0;
static mut NAND_SETTING3: u8 = 0;
static mut NAND_SETTING4: u8 = 0;
static mut TOTAL_ECC_DATA_SIZE: u32 = 0;
static mut ECC_TYPE2: u32 = 0;
static mut NUM_VALID_BANKS: i32 = 0;
static mut LARGE_PAGES: bool = false;
const NO_MULTIBANK_CMD_STATUS: bool = true;
static mut GEOMETRY: NANDData = NANDData {
    field_0: 0, field_4: 0, sectors_per_page: 0, pages_per_block: 0, pages_per_su_blk: 0,
    pages_per_bank: 0, pages_total: 0, su_blks_total: 0, user_su_blks_total: 0,
    user_pages_total: 0, blocks_per_bank: 0, bytes_per_page: 0, bytes_per_spare: 0,
    field_22: 0, field_24: 0, device_id: 0, banks_total: 0, field_2e: 0, field_2f: 0,
    banks_table: core::ptr::null_mut(),
};
static mut FTL_DATA: NANDFTLData = NANDFTLData { sys_su_blks: 0, field_2: 0, field_4: 0, field_6: 0, field_8: 0 };
static mut TEMP_READ_ECC_BUF: Vec<u8> = Vec::new();
static mut TEMP_S_BUF: Vec<u8> = Vec::new();

fn wait_with_timeout(reg_check: impl Fn() -> bool, timeout_ms: i32) -> i32 {
    if reg_check() {
        return 0;
    }
    let start = timer_get_system_microtime();
    let mut guard = 0;
    while !reg_check() {
        if has_elapsed(start, (timeout_ms.max(0) as u64) * 1000) != 0 {
            return ERROR_TIMEOUT;
        }
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 64 {
            return ERROR_TIMEOUT;
        }
        core::hint::spin_loop();
    }
    0
}

fn wait_for_ready(timeout: i32) -> i32 {
    if unsafe { read_reg(NAND, FMCSTAT) & FMCSTAT_READY != 0 } {
        return 0;
    }
    let start = timer_get_system_microtime();
    let mut guard = 0;
    while unsafe { read_reg(NAND, FMCSTAT) & FMCSTAT_READY } == 0 {
        if has_elapsed(start, (timeout.max(0) as u64) * 1000) != 0 { return ERROR_TIMEOUT; }
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 64 { return ERROR_TIMEOUT; }
    }
    0
}

fn wait_for_address_done(timeout: i32) -> i32 {
    if unsafe { read_reg(NAND, FMCSTAT) & (1 << 2) } != 0 {
        unsafe { write_reg(NAND, FMCSTAT, 1 << 2) };
        return 0;
    }
    let r = wait_with_timeout(|| unsafe { read_reg(NAND, FMCSTAT) & (1 << 2) != 0 }, timeout);
    if r == 0 { unsafe { write_reg(NAND, FMCSTAT, 1 << 2) }; }
    r
}

fn wait_for_transfer_done(timeout: i32) -> i32 {
    if unsafe { read_reg(NAND, FMCSTAT) & (1 << 3) } != 0 {
        unsafe { write_reg(NAND, FMCSTAT, 1 << 3) };
        return 0;
    }
    let r = wait_with_timeout(|| unsafe { read_reg(NAND, FMCSTAT) & (1 << 3) != 0 }, timeout);
    if r == 0 { unsafe { write_reg(NAND, FMCSTAT, 1 << 3) }; }
    r
}

pub fn nand_read_status() -> i32 {
    unsafe {
        write_reg(NAND, NAND_REG_44, read_reg(NAND, NAND_REG_44) & !(1 << 4));
        write_reg(NAND, FMCTRL1, FMCTRL1_CLEARALL);
        write_reg(NAND, NAND_CMD, NAND_CMD_READSTATUS as u32);
        write_reg(NAND, FMDNUM, 0);
        write_reg(NAND, FMCTRL1, FMCTRL1_CLEARALL | FMCTRL1_DOREADDATA);
    }
    wait_for_transfer_done(500);
    unsafe {
        let status = read_reg(NAND, FMFIFO) as i32;
        write_reg(NAND, FMCTRL1, FMCTRL1_CLEARALL);
        write_reg(NAND, FMCSTAT, 1 << 3);
        write_reg(NAND, NAND_REG_44, read_reg(NAND, NAND_REG_44) | (1 << 2));
        status
    }
}

fn wait_for_command_done(bank: i32, timeout: i32) -> i32 {
    let start = timer_get_system_microtime();
    let bank = if NO_MULTIBANK_CMD_STATUS { 0 } else { bank & 0xFFFF };
    let to_test = 1u32 << (bank + 4);
    let mut guard = 0;
    while unsafe { read_reg(NAND, FMCSTAT) & to_test } == 0 {
        if has_elapsed(start, (timeout.max(0) as u64) * 1000) != 0 { return ERROR_TIMEOUT; }
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 64 { return ERROR_TIMEOUT; }
    }
    unsafe { write_reg(NAND, FMCSTAT, to_test) };
    0
}

pub fn nand_bank_reset(bank: i32, timeout: i32) -> i32 {
    let bank_index = unsafe { BANKS_TABLE.get(bank as usize).copied().unwrap_or(bank) };
    unsafe {
        write_reg(NAND, FMCTRL0,
            (((WE_HIGH_HOLD_TIME as u32) & FMCTRL_TWH_MASK) << FMCTRL_TWH_SHIFT)
            | (((WP_PULSE_TIME as u32) & FMCTRL_TWP_MASK) << FMCTRL_TWP_SHIFT)
            | (1u32 << (bank_index + 1)) | FMCTRL0_ON | FMCTRL0_WPB);
        write_reg(NAND, NAND_CMD, NAND_CMD_RESET as u32);
    }
    let ret = wait_for_ready(timeout);
    if ret == 0 {
        let ret = wait_for_command_done(bank, timeout);
        udelay(1000);
        ret
    } else {
        udelay(1000);
        ret
    }
}

fn wait_for_nand_bank_ready(bank: i32) -> i32 {
    let bank_index = unsafe { BANKS_TABLE.get(bank as usize).copied().unwrap_or(bank) };
    unsafe {
        write_reg(NAND, FMCTRL0,
            (((WE_HIGH_HOLD_TIME as u32) & FMCTRL_TWH_MASK) << FMCTRL_TWH_SHIFT)
            | (((WP_PULSE_TIME as u32) & FMCTRL_TWP_MASK) << FMCTRL_TWP_SHIFT)
            | (1u32 << (bank_index + 1)) | FMCTRL0_ON | FMCTRL0_WPB);
        let to_test = 1u32 << (bank + 4);
        if read_reg(NAND, FMCSTAT) & to_test != 0 {
            write_reg(NAND, FMCSTAT, to_test);
        }
        write_reg(NAND, FMCTRL1, FMCTRL1_FLUSHFIFOS);
        write_reg(NAND, NAND_CMD, NAND_CMD_READSTATUS as u32);
    }
    wait_for_ready(500);
    let start = timer_get_system_microtime();
    let mut guard = 0;
    loop {
        unsafe {
            write_reg(NAND, FMDNUM, 0);
            write_reg(NAND, FMCTRL1, FMCTRL1_DOREADDATA);
        }
        if wait_for_transfer_done(500) != 0 {
            crate::util::buffer_printf("nand: wait_for_nand_bank_ready: wait for transfer done timed out\r\n");
            return ERROR_TIMEOUT;
        }
        let data = unsafe { read_reg(NAND, FMFIFO) };
        unsafe { write_reg(NAND, FMCTRL1, FMCTRL1_FLUSHRXFIFO) };
        if data & (1 << 6) == 0 {
            if cfg!(not(target_arch = "arm")) || has_elapsed(start, 500 * 1000) != 0 {
                crate::util::buffer_printf("nand: wait_for_nand_bank_ready: wait for bit 6 of DMA timed out\r\n");
                return ERROR_TIMEOUT;
            }
        } else {
            break;
        }
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 64 { break; }
    }
    unsafe { write_reg(NAND, NAND_CMD, 0) };
    wait_for_ready(500);
    0
}

pub fn nand_setup() -> i32 {
    if HAS_NAND_INIT.load(Ordering::Relaxed) {
        return 0;
    }
    unsafe {
        WE_HIGH_HOLD_TIME = 7;
        WP_PULSE_TIME = 7;
        NAND_SETTING3 = 7;
        NAND_SETTING4 = 7;
    }
    crate::util::buffer_printf("nand: Probing flash controller...\r\n");
    clock_gate_switch(NAND_CLOCK_GATE1, ON);
    clock_gate_switch(NAND_CLOCK_GATE2, ON);
    unsafe {
        for bank in 0..NAND_NUM_BANKS {
            BANKS_TABLE[bank] = bank as i32;
        }
        NUM_VALID_BANKS = 0;
        write_reg(NAND, RSCTRL, 0);
        write_reg(NAND, RSCTRL, read_reg(NAND, RSCTRL) | ((ECC_TYPE as u32) << 4));
    }
    let mut nand_type: Option<NANDDeviceType> = None;
    for bank in 0..NAND_NUM_BANKS as i32 {
        nand_bank_reset(bank, 100);
        let bank_index = unsafe { BANKS_TABLE[bank as usize] };
        unsafe {
            write_reg(NAND, FMCTRL1, FMCTRL1_FLUSHFIFOS);
            write_reg(NAND, FMCTRL0,
                (((WE_HIGH_HOLD_TIME as u32) & FMCTRL_TWH_MASK) << FMCTRL_TWH_SHIFT)
                | (((WP_PULSE_TIME as u32) & FMCTRL_TWP_MASK) << FMCTRL_TWP_SHIFT)
                | (1u32 << (bank_index + 1)) | FMCTRL0_ON | FMCTRL0_WPB);
            write_reg(NAND, NAND_CMD, NAND_CMD_ID as u32);
        }
        wait_for_ready(500);
        unsafe {
            write_reg(NAND, FMANUM, 0);
            write_reg(NAND, FMADDR0, 0);
            write_reg(NAND, FMCTRL1, FMCTRL1_DOTRANSADDR);
        }
        wait_for_address_done(500);
        wait_for_command_done(bank, 100);
        unsafe {
            write_reg(NAND, FMDNUM, 8);
            write_reg(NAND, FMCTRL1, FMCTRL1_DOREADDATA);
        }
        wait_for_transfer_done(500);
        let id = unsafe { read_reg(NAND, FMFIFO) };
        for candidate in SUPPORTED_DEVICES.iter() {
            if candidate.id != 0 && candidate.id == id {
                if let Some(found) = nand_type {
                    if found.id != candidate.id {
                        crate::util::buffer_printf(&format!("nand: Mismatched device IDs (0x{:08x} after 0x{:08x})\r\n", id, found.id));
                        return ERROR_ARG;
                    }
                } else {
                    nand_type = Some(*candidate);
                }
                unsafe {
                    BANKS_TABLE[NUM_VALID_BANKS as usize] = bank;
                    NUM_VALID_BANKS += 1;
                }
            }
        }
        unsafe { write_reg(NAND, FMCTRL1, FMCTRL1_FLUSHFIFOS) };
    }
    let nand_type = match nand_type {
        Some(t) => t,
        None => {
            crate::util::buffer_printf("nand: No supported NAND found\r\n");
            return ERROR_ARG;
        }
    };
    let bus = clock_get_frequency(FrequencyBase::Bus) as u64;
    let calc = |v: u8| -> u8 {
        let r = ((bus * (v as u64 + 1) + 99_999_999) / 100_000_000).saturating_sub(1);
        if r > 7 { 7 } else { r as u8 }
    };
    unsafe {
        WP_PULSE_TIME = calc(nand_type.wp_pulse_time);
        WE_HIGH_HOLD_TIME = calc(nand_type.we_high_hold_time);
        NAND_SETTING3 = calc(nand_type.nand_setting3);
        NAND_SETTING4 = calc(nand_type.nand_setting4);
        GEOMETRY.device_id = nand_type.id;
        GEOMETRY.banks_table = BANKS_TABLE.as_mut_ptr();
        GEOMETRY.blocks_per_bank = nand_type.blocks_per_bank;
        GEOMETRY.banks_total = NUM_VALID_BANKS as u16;
        GEOMETRY.sectors_per_page = nand_type.sectors_per_page;
        GEOMETRY.user_su_blks_total = nand_type.user_su_blks_total as u16;
        GEOMETRY.bytes_per_spare = nand_type.bytes_per_spare;
        GEOMETRY.field_2e = 4;
        GEOMETRY.field_2f = 3;
        GEOMETRY.pages_per_block = nand_type.pages_per_block;
        LARGE_PAGES = GEOMETRY.sectors_per_page > 4;
        if nand_type.ecc1 == 6 {
            ECC_TYPE = 4;
            TOTAL_ECC_DATA_SIZE = GEOMETRY.sectors_per_page as u32 * 15;
        } else if nand_type.ecc1 == 8 {
            ECC_TYPE = 8;
            TOTAL_ECC_DATA_SIZE = GEOMETRY.sectors_per_page as u32 * 20;
        } else if nand_type.ecc1 == 4 {
            ECC_TYPE = 0;
            TOTAL_ECC_DATA_SIZE = GEOMETRY.sectors_per_page as u32 * 10;
        }
        ECC_TYPE2 = match nand_type.ecc2 { 6 => 4, 8 => 8, 4 => 0, _ => ECC_TYPE2 };
        GEOMETRY.field_4 = 5;
        GEOMETRY.bytes_per_page = (SECTOR_SIZE as u16) * GEOMETRY.sectors_per_page;
        GEOMETRY.pages_per_bank = GEOMETRY.pages_per_block as u32 * GEOMETRY.blocks_per_bank as u32;
        GEOMETRY.pages_total = GEOMETRY.pages_per_bank * GEOMETRY.banks_total as u32;
        GEOMETRY.pages_per_su_blk = GEOMETRY.pages_per_block * GEOMETRY.banks_total;
        GEOMETRY.user_pages_total = GEOMETRY.user_su_blks_total as u32 * GEOMETRY.pages_per_su_blk as u32;
        GEOMETRY.su_blks_total = ((GEOMETRY.banks_total as u32 * GEOMETRY.blocks_per_bank as u32) / GEOMETRY.banks_total.max(1) as u32) as u16;
        FTL_DATA.field_2 = GEOMETRY.su_blks_total.wrapping_sub(GEOMETRY.user_su_blks_total).wrapping_sub(28);
        FTL_DATA.sys_su_blks = FTL_DATA.field_2.wrapping_add(4);
        FTL_DATA.field_4 = FTL_DATA.field_2.wrapping_add(5);
        FTL_DATA.field_6 = 3;
        FTL_DATA.field_8 = 23;
        if FTL_DATA.field_8 == 0 {
            GEOMETRY.field_22 = 0;
        }
        let mut bits = 0u32;
        let mut i = FTL_DATA.field_8 as i32;
        loop {
            i = i.wrapping_shl(1);
            if i == 0 { break; }
            bits += 1;
        }
        GEOMETRY.field_22 = bits as u16;
        let bytes_per_page = GEOMETRY.bytes_per_page as usize;
        TEMP_READ_ECC_BUF = vec![0u8; bytes_per_page];
        let init_len = bytes_per_page.min(SECTOR_SIZE);
        for b in TEMP_READ_ECC_BUF.iter_mut().take(init_len) { *b = 0xFF; }
        TEMP_S_BUF = vec![0u8; GEOMETRY.bytes_per_spare as usize];
    }
    let g = unsafe { GEOMETRY };
    crate::util::buffer_printf(&format!(
        "nand: DEVICE: {:08x}\r\nnand: BANKS_TOTAL: {}\r\nnand: BLOCKS_PER_BANK: {}\r\nnand: SUBLKS_TOTAL: {}\r\nnand: USER_SUBLKS_TOTAL: {}\r\nnand: PAGES_PER_SUBLK: {}\r\nnand: PAGES_PER_BANK: {}\r\nnand: SECTORS_PER_PAGE: {}\r\nnand: BYTES_PER_SPARE: {}\r\nnand: BYTES_PER_PAGE: {}\r\nnand: PAGES_PER_BLOCK: {}\r\n",
        g.device_id, g.banks_total, g.blocks_per_bank, g.su_blks_total, g.user_su_blks_total,
        g.pages_per_su_blk, g.pages_per_bank, g.sectors_per_page, g.bytes_per_spare,
        g.bytes_per_page, g.pages_per_block));
    HAS_NAND_INIT.store(true, Ordering::Relaxed);
    0
}

pub fn nand_init() {
    let _ = nand_setup();
}

fn transfer_from_flash(buffer: *mut u8, size: i32) -> i32 {
    if (buffer as usize) & 0x3 != 0 {
        return crate::error::ERROR_ALIGN as i32;
    }
    let mut controller = 0;
    let mut channel = 0;
    unsafe {
        write_reg(NAND, FMCTRL0, read_reg(NAND, FMCTRL0) | (1 << FMCTRL0_DMASETTINGSHIFT));
        write_reg(NAND, FMDNUM, (size - 1) as u32);
        write_reg(NAND, FMCTRL1, FMCTRL1_DOREADDATA);
    }
    clean_cpu_data_cache();
    dma_request(crate::platforms::types::DMA_NAND as i32, 4, 4, crate::platforms::types::DMA_MEMORY as i32, 4, 4, &mut controller, &mut channel, None);
    dma_perform(crate::platforms::types::DMA_NAND as u32, buffer as u32, size, 0, &mut controller, &mut channel);
    assign_dma_src_dst(buffer, size);
    if dma_finish(controller, channel, 500) != 0 {
        crate::util::buffer_printf("nand: dma timed out\r\n");
        return ERROR_TIMEOUT;
    }
    if wait_for_transfer_done(500) != 0 {
        crate::util::buffer_printf("nand: waiting for transfer done timed out\r\n");
        return ERROR_TIMEOUT;
    }
    unsafe { write_reg(NAND, FMCTRL1, FMCTRL1_FLUSHFIFOS) };
    clean_and_invalidate_cpu_data_cache();
    0
}

// Fill the buffer for host simulations where the flash controller has no data.
fn assign_dma_src_dst(buffer: *mut u8, size: i32) {
    if cfg!(not(target_arch = "arm")) && size > 0 && !buffer.is_null() {
        unsafe { core::ptr::write_bytes(buffer, 0xFF, size as usize) };
    }
}

fn transfer_to_flash(buffer: *mut u8, size: i32) -> i32 {
    if (buffer as usize) & 0x3 != 0 {
        return crate::error::ERROR_ALIGN as i32;
    }
    let mut controller = 0;
    let mut channel = 0;
    unsafe {
        write_reg(NAND, FMCTRL0, read_reg(NAND, FMCTRL0) | (1 << FMCTRL0_DMASETTINGSHIFT));
        write_reg(NAND, FMDNUM, (size - 1) as u32);
        write_reg(NAND, FMCTRL1, 0x7F4);
    }
    clean_cpu_data_cache();
    dma_request(crate::platforms::types::DMA_MEMORY as i32, 4, 4, crate::platforms::types::DMA_NAND as i32, 4, 4, &mut controller, &mut channel, None);
    dma_perform(buffer as u32, crate::platforms::types::DMA_NAND as u32, size, 0, &mut controller, &mut channel);
    if dma_finish(controller, channel, 500) != 0 {
        crate::util::buffer_printf("nand: dma timed out\r\n");
        return ERROR_TIMEOUT;
    }
    if wait_for_transfer_done(500) != 0 {
        crate::util::buffer_printf("nand: waiting for transfer done timed out\r\n");
        return ERROR_TIMEOUT;
    }
    unsafe { write_reg(NAND, FMCTRL1, FMCTRL1_FLUSHFIFOS) };
    clean_and_invalidate_cpu_data_cache();
    0
}

fn ecc_perform(setting: i32, sectors: i32, sector_data: *mut u8, ecc_data: *mut u8) {
    unsafe {
        write_reg(NANDECC, NANDECC_CLEARINT, 1);
        write_reg(NANDECC, NANDECC_SETUP, (((sectors - 1) & 0x3) as u32) | setting as u32);
        write_reg(NANDECC, NANDECC_DATA, sector_data as u32);
        write_reg(NANDECC, NANDECC_ECC, ecc_data as u32);
    }
    clean_cpu_data_cache();
    unsafe { write_reg(NANDECC, NANDECC_START, 1) };
}

fn ecc_generate(setting: i32, sectors: i32, sector_data: *mut u8, ecc_data: *mut u8) {
    unsafe {
        write_reg(NANDECC, NANDECC_CLEARINT, 1);
        write_reg(NANDECC, NANDECC_SETUP, (((sectors - 1) & 0x3) as u32) | setting as u32);
        write_reg(NANDECC, NANDECC_DATA, sector_data as u32);
        write_reg(NANDECC, NANDECC_ECC, ecc_data as u32);
    }
    clean_and_invalidate_cpu_data_cache();
    unsafe { write_reg(NANDECC, NANDECC_START, 2) };
}

fn wait_for_ecc_interrupt(timeout: i32) -> i32 {
    let start = timer_get_system_microtime();
    let mask = 1u32 << (NANDECC_INT - VIC_INTERRUPT_SEPARATOR);
    let mut guard = 0;
    while unsafe { read_reg(VIC1, VICRAWINTR) & mask } == 0 {
        if has_elapsed(start, timeout.max(0) as u64 * 1000) != 0 { return ERROR_TIMEOUT; }
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 64 { break; }
    }
    unsafe { write_reg(NANDECC, NANDECC_CLEARINT, 1) };
    if unsafe { read_reg(VIC1, VICRAWINTR) & mask } == 0 { 0 } else { ERROR_TIMEOUT }
}

fn ecc_finish() -> i32 {
    let ret = wait_for_ecc_interrupt(500);
    if ret != 0 { return ret; }
    if unsafe { read_reg(NANDECC, NANDECC_STATUS) & 1 } != 0 { return ERROR_ECC; }
    0
}

fn ecc_size(setting: i32) -> Option<usize> {
    match setting { 4 => Some(15), 8 => Some(20), 0 => Some(10), _ => None }
}

fn swap_ecc_bytes(ecc: *mut u8, setting: i32, sectors: i32, ecc_size: usize) -> u8 {
    unsafe {
        for i in 0..sectors {
            let x = ecc.add(ecc_size * i as usize);
            let y = x.add(ecc_size - 1);
            let mut a = x;
            let mut b = y;
            while a < b {
                let t = *b; *b = *a; *a = t;
                a = a.add(1); b = b.sub(1);
            }
        }
    }
    setting as u8
}

fn generate_ecc(setting: i32, data: *mut u8, ecc: *mut u8) -> i32 {
    let ecc_sz = match ecc_size(setting) { Some(s) => s, None => return ERROR_ECC };
    let mut data_ptr = data;
    let mut ecc_ptr = ecc;
    let mut sectors_left = unsafe { GEOMETRY.sectors_per_page as i32 };
    while sectors_left > 0 {
        let to_check = sectors_left.min(4);
        ecc_generate(setting, to_check, data_ptr, ecc_ptr);
        let _ = ecc_finish();
        if unsafe { LARGE_PAGES } {
            swap_ecc_bytes(ecc_ptr, setting, to_check, ecc_sz);
        }
        data_ptr = unsafe { data_ptr.add(to_check as usize * SECTOR_SIZE) };
        ecc_ptr = unsafe { ecc_ptr.add(to_check as usize * ecc_sz) };
        sectors_left -= to_check;
    }
    0
}

fn check_ecc(setting: i32, data: *mut u8, ecc: *mut u8) -> i32 {
    let ecc_sz = match ecc_size(setting) { Some(s) => s, None => return ERROR_ECC };
    let mut data_ptr = data;
    let mut ecc_ptr = ecc;
    let mut sectors_left = unsafe { GEOMETRY.sectors_per_page as i32 };
    while sectors_left > 0 {
        let to_check = sectors_left.min(4);
        if unsafe { LARGE_PAGES } {
            swap_ecc_bytes(ecc_ptr, setting, to_check, ecc_sz);
        }
        ecc_perform(setting, to_check, data_ptr, ecc_ptr);
        if ecc_finish() != 0 { return ERROR_ECC; }
        data_ptr = unsafe { data_ptr.add(to_check as usize * SECTOR_SIZE) };
        ecc_ptr = unsafe { ecc_ptr.add(to_check as usize * ecc_sz) };
        sectors_left -= to_check;
    }
    0
}

fn is_empty_block(buffer: *const u8, size: i32) -> bool {
    let mut found = 0;
    for i in 0..size.max(0) as usize {
        if unsafe { *buffer.add(i) } != 0xFF { found += 1; }
    }
    found <= 1
}

pub fn nand_erase(bank: i32, block: i32) -> i32 {
    let g = unsafe { GEOMETRY };
    if bank < 0 || bank >= g.banks_total as i32 || block < 0 || block >= g.blocks_per_bank as i32 {
        return ERROR_ARG;
    }
    let page_addr = (block as u32) * g.pages_per_block as u32;
    let bank_index = unsafe { BANKS_TABLE[bank as usize] };
    unsafe {
        write_reg(NAND, FMCTRL0,
            (((WE_HIGH_HOLD_TIME as u32) & FMCTRL_TWH_MASK) << FMCTRL_TWH_SHIFT)
            | (((WP_PULSE_TIME as u32) & FMCTRL_TWP_MASK) << FMCTRL_TWP_SHIFT)
            | (1u32 << (bank_index + 1)) | FMCTRL0_ON | FMCTRL0_WPB);
        write_reg(NAND, FMCTRL1, FMCTRL1_CLEARALL);
        write_reg(NAND, NAND_CMD, 0x60);
        write_reg(NAND, FMANUM, 2);
        write_reg(NAND, FMADDR0, page_addr);
        write_reg(NAND, FMCTRL1, FMCTRL1_DOTRANSADDR);
    }
    if wait_for_address_done(500) != 0 {
        crate::util::buffer_printf("nand (nand_erase): wait for address complete failed\r\n");
        return -1;
    }
    unsafe { write_reg(NAND, NAND_CMD, 0xD0) };
    wait_for_ready(500);
    let mut guard = 0;
    while nand_read_status() & (1 << 6) == 0 {
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 8 { break; }
    }
    if nand_read_status() & 1 != 0 { -1 } else { 0 }
}

pub fn nand_calculate_ecc(data: *mut u8, ecc: *mut u8) -> i32 {
    generate_ecc(unsafe { ECC_TYPE }, data, ecc)
}

pub fn nand_read(bank: i32, page: i32, buffer: *mut u8, spare: *mut u8, do_ecc: i32, check_blank: i32) -> i32 {
    let g = unsafe { GEOMETRY };
    if bank < 0 || bank >= g.banks_total as i32 || page < 0 || page >= g.pages_per_bank as i32 {
        return ERROR_ARG;
    }
    if buffer.is_null() && spare.is_null() { return ERROR_ARG; }
    let bank_index = unsafe { BANKS_TABLE[bank as usize] };
    unsafe {
        write_reg(NAND, FMCTRL0,
            (((WE_HIGH_HOLD_TIME as u32) & FMCTRL_TWH_MASK) << FMCTRL_TWH_SHIFT)
            | (((WP_PULSE_TIME as u32) & FMCTRL_TWP_MASK) << FMCTRL_TWP_SHIFT)
            | (1u32 << (bank_index + 1)) | FMCTRL0_ON | FMCTRL0_WPB);
        write_reg(NAND, NAND_CMD, 0);
    }
    if wait_for_ready(500) != 0 {
        crate::util::buffer_printf("nand: bank setting failed\r\n");
        nand_bank_reset(bank, 100);
        return ERROR_NAND;
    }
    unsafe {
        write_reg(NAND, FMANUM, FMANUM_TRANSFERSETTING);
        if !buffer.is_null() {
            write_reg(NAND, FMADDR0, (page as u32) << 16);
            write_reg(NAND, FMADDR1, ((page >> 16) & 0xFF) as u32);
        } else {
            write_reg(NAND, FMADDR0, ((page as u32) << 16) | g.bytes_per_page as u32);
            write_reg(NAND, FMADDR1, ((page >> 16) & 0xFF) as u32);
        }
        write_reg(NAND, FMCTRL1, FMCTRL1_DOTRANSADDR);
    }
    if wait_for_address_done(500) != 0 {
        crate::util::buffer_printf("nand: sending address failed\r\n");
        nand_bank_reset(bank, 100);
        return ERROR_NAND;
    }
    unsafe { write_reg(NAND, NAND_CMD, NAND_CMD_READ as u32) };
    if wait_for_ready(500) != 0 {
        crate::util::buffer_printf("nand: sending read command failed\r\n");
        nand_bank_reset(bank, 100);
        return ERROR_NAND;
    }
    if wait_for_nand_bank_ready(bank) != 0 {
        crate::util::buffer_printf("nand: nand bank not ready after a long time\r\n");
        nand_bank_reset(bank, 100);
        return ERROR_NAND;
    }
    if !buffer.is_null() && transfer_from_flash(buffer, g.bytes_per_page as i32) != 0 {
        crate::util::buffer_printf("nand: transferFromFlash failed\r\n");
        nand_bank_reset(bank, 100);
        return ERROR_NAND;
    }
    let temp_s = unsafe { TEMP_S_BUF.as_mut_ptr() };
    if transfer_from_flash(temp_s, g.bytes_per_spare as i32) != 0 {
        crate::util::buffer_printf("nand: transferFromFlash for spare failed\r\n");
        nand_bank_reset(bank, 100);
        return ERROR_NAND;
    }
    let mut ecc_failed = 0;
    let spare_size = core::mem::size_of::<SpareData>();
    if do_ecc != 0 {
        if !buffer.is_null() {
            ecc_failed = if check_ecc(unsafe { ECC_TYPE }, buffer, unsafe { temp_s.add(spare_size) }) != 0 { 1 } else { 0 };
        }
        let temp_r = unsafe { TEMP_READ_ECC_BUF.as_mut_ptr() };
        unsafe {
            core::ptr::copy_nonoverlapping(temp_s, temp_r, spare_size);
            ecc_perform(ECC_TYPE, 1, temp_r, temp_s.add(spare_size + TOTAL_ECC_DATA_SIZE as usize));
        }
        if ecc_finish() != 0 {
            unsafe { core::ptr::write_bytes(temp_r, 0xFF, SECTOR_SIZE) };
            ecc_failed |= 1;
        }
    }
    if !spare.is_null() {
        unsafe {
            if do_ecc != 0 {
                core::ptr::copy_nonoverlapping(TEMP_READ_ECC_BUF.as_ptr(), spare, spare_size);
            } else {
                core::ptr::copy_nonoverlapping(TEMP_S_BUF.as_ptr(), spare, g.bytes_per_spare as usize);
            }
        }
    }
    if ecc_failed != 0 || check_blank != 0 {
        if is_empty_block(unsafe { TEMP_S_BUF.as_ptr() }, g.bytes_per_spare as i32) {
            return ERROR_EMPTYBLOCK;
        } else if ecc_failed != 0 {
            return ERROR_NAND;
        }
    }
    0
}

pub fn nand_write(bank: i32, page: i32, buffer: *mut u8, spare: *mut u8, do_ecc: i32) -> i32 {
    let g = unsafe { GEOMETRY };
    if bank < 0 || bank >= g.banks_total as i32 || page < 0 || page >= g.pages_per_bank as i32 {
        return ERROR_ARG;
    }
    if buffer.is_null() && spare.is_null() { return ERROR_ARG; }
    let spare_size = core::mem::size_of::<SpareData>();
    let temp_s = unsafe { TEMP_S_BUF.as_mut_ptr() };
    if do_ecc != 0 && !spare.is_null() {
        unsafe { core::ptr::copy_nonoverlapping(spare, temp_s, spare_size) };
        if !buffer.is_null() && generate_ecc(unsafe { ECC_TYPE }, buffer, unsafe { temp_s.add(spare_size) }) != 0 {
            crate::util::buffer_printf("nand: Unexpected error during ECC generation\r\n");
            return ERROR_ARG;
        }
        let temp_r = unsafe { TEMP_READ_ECC_BUF.as_mut_ptr() };
        unsafe {
            core::ptr::write_bytes(temp_r, 0xFF, SECTOR_SIZE);
            core::ptr::copy_nonoverlapping(spare, temp_r, spare_size);
            ecc_generate(ECC_TYPE, 1, temp_r, temp_s.add(spare_size + TOTAL_ECC_DATA_SIZE as usize));
        }
        let _ = ecc_finish();
    }
    let bank_index = unsafe { BANKS_TABLE[bank as usize] };
    unsafe {
        write_reg(NAND, FMCTRL0,
            (((WE_HIGH_HOLD_TIME as u32) & FMCTRL_TWH_MASK) << FMCTRL_TWH_SHIFT)
            | (((WP_PULSE_TIME as u32) & FMCTRL_TWP_MASK) << FMCTRL_TWP_SHIFT)
            | (1u32 << (bank_index + 1)) | FMCTRL0_ON | FMCTRL0_WPB);
        write_reg(NAND, NAND_CMD, 0x80);
    }
    if wait_for_ready(500) != 0 {
        crate::util::buffer_printf("nand: bank setting failed\r\n");
        nand_bank_reset(bank, 100);
        return ERROR_NAND;
    }
    unsafe {
        write_reg(NAND, FMANUM, FMANUM_TRANSFERSETTING);
        if !buffer.is_null() {
            write_reg(NAND, FMADDR0, (page as u32) << 16);
            write_reg(NAND, FMADDR1, ((page >> 16) & 0xFF) as u32);
        } else {
            write_reg(NAND, FMADDR0, ((page as u32) << 16) | g.bytes_per_page as u32);
            write_reg(NAND, FMADDR1, ((page >> 16) & 0xFF) as u32);
        }
        write_reg(NAND, FMCTRL1, FMCTRL1_DOTRANSADDR);
    }
    if wait_for_address_done(500) != 0 {
        crate::util::buffer_printf("nand: setup transfer failed\r\n");
        nand_bank_reset(bank, 100);
        return ERROR_NAND;
    }
    if !buffer.is_null() && transfer_to_flash(buffer, g.bytes_per_page as i32) != 0 {
        crate::util::buffer_printf("nand: transferToFlash failed\r\n");
        nand_bank_reset(bank, 100);
        return ERROR_NAND;
    }
    if transfer_to_flash(temp_s, g.bytes_per_spare as i32) != 0 {
        crate::util::buffer_printf("nand: transferToFlash for spare failed\r\n");
        nand_bank_reset(bank, 100);
        return ERROR_NAND;
    }
    unsafe { write_reg(NAND, NAND_CMD, 0x10) };
    wait_for_ready(500);
    let mut guard = 0;
    while nand_read_status() & (1 << 6) == 0 {
        guard += 1;
        if cfg!(not(target_arch = "arm")) && guard > 8 { break; }
    }
    if nand_read_status() & 1 != 0 { -1 } else { 0 }
}

pub fn nand_get_geometry() -> *mut NANDData {
    core::ptr::addr_of_mut!(GEOMETRY)
}

pub fn nand_get_ftl_data() -> *mut NANDFTLData {
    core::ptr::addr_of_mut!(FTL_DATA)
}

pub fn nand_read_multiple(bank: *const u16, pages: *const u32, main: *mut u8, spare: *mut SpareData, pages_count: i32) -> i32 {
    for i in 0..pages_count.max(0) as usize {
        let b = unsafe { *bank.add(i) as i32 };
        let p = unsafe { *pages.add(i) as i32 };
        let sp = unsafe { (spare as *mut u8).add(i * core::mem::size_of::<SpareData>()) };
        let ret = nand_read(b, p, unsafe { main.add(i * GEOMETRY.bytes_per_page as usize) }, sp, 1, 1);
        if ret > 1 { return ret; }
    }
    0
}

pub fn nand_read_alternate_ecc(bank: i32, page: i32, buffer: *mut u8) -> i32 {
    let temp_s = unsafe { TEMP_S_BUF.as_mut_ptr() };
    let ret = nand_read(bank, page, buffer, temp_s, 0, 1);
    if ret != 0 {
        return ret;
    }
    if check_ecc(unsafe { ECC_TYPE2 as i32 }, buffer, temp_s) != 0 {
        return ERROR_NAND;
    }
    0
}

pub fn register_commands() {
    fn cmd_nand_read(argv: &[String]) -> u32 {
        if argv.len() < 4 {
            crate::util::buffer_printf(&format!("Usage: {} <address> <bank> <page> [pages]\r\n", argv[0]));
            return u32::MAX;
        }
        let mut address = crate::util::parse_number_u32(&argv[1]);
        let bank = crate::util::parse_number_u32(&argv[2]);
        let mut page = crate::util::parse_number_u32(&argv[3]);
        let mut pages = if argv.len() >= 5 { crate::util::parse_number_u32(&argv[4]) } else { 1 };
        crate::util::buffer_printf(&format!(
            "reading bank {}, pages {} - {} into {:x}\r\n",
            bank, page, page.wrapping_add(pages).wrapping_sub(1), address));
        let data = unsafe { *nand_get_geometry() };
        while pages > 0 {
            let ret = nand_read(bank as i32, page as i32, address as *mut u8, core::ptr::null_mut(), 1, 0);
            if ret != 0 { crate::util::buffer_printf(&format!("nand_read: {:x}\r\n", ret)); }
            pages -= 1; page = page.wrapping_add(1);
            address = address.wrapping_add(data.bytes_per_page as u32);
        }
        0
    }
    fn cmd_nand_ecc(argv: &[String]) -> u32 {
        if argv.len() < 3 {
            crate::util::buffer_printf(&format!("Usage: {} <data> <ecc>\r\n", argv[0]));
            return u32::MAX;
        }
        let data = crate::util::parse_number_u32(&argv[1]);
        let ecc = crate::util::parse_number_u32(&argv[2]);
        let ret = nand_calculate_ecc(data as *mut u8, ecc as *mut u8);
        crate::util::buffer_printf(&format!("nand_calculate_ecc({:x}, {:x}) = {}\r\n", data, ecc, ret));
        0
    }
    fn cmd_nand_write(argv: &[String]) -> u32 {
        if argv.len() < 6 {
            crate::util::buffer_printf(&format!("Usage: {} <data> <spare> <bank> <page> <ecc>\r\n", argv[0]));
            return u32::MAX;
        }
        let data = crate::util::parse_number_u32(&argv[1]);
        let spare = crate::util::parse_number_u32(&argv[2]);
        let bank = crate::util::parse_number_u32(&argv[3]);
        let page = crate::util::parse_number_u32(&argv[4]);
        let ecc = crate::util::parse_number_u32(&argv[5]);
        let ret = nand_write(bank as i32, page as i32, data as *mut u8, spare as *mut u8, ecc as i32);
        crate::util::buffer_printf(&format!("nand_write({}, {}, {:x}, {:x}, {}) = {}\r\n", bank, page, data, spare, ecc, ret));
        0
    }
    fn cmd_nand_read_spare(argv: &[String]) -> u32 {
        if argv.len() < 4 {
            crate::util::buffer_printf(&format!("Usage: {} <address> <bank> <page> [pages]\r\n", argv[0]));
            return u32::MAX;
        }
        let mut address = crate::util::parse_number_u32(&argv[1]);
        let bank = crate::util::parse_number_u32(&argv[2]);
        let mut page = crate::util::parse_number_u32(&argv[3]);
        let mut pages = if argv.len() >= 5 { crate::util::parse_number_u32(&argv[4]) } else { 1 };
        crate::util::buffer_printf(&format!(
            "reading bank {}, pages {} - {} spare into {:x}\r\n",
            bank, page, page.wrapping_add(pages).wrapping_sub(1), address));
        let data = unsafe { *nand_get_geometry() };
        while pages > 0 {
            let ret = nand_read(bank as i32, page as i32, core::ptr::null_mut(), address as *mut u8, 0, 0);
            if ret != 0 { crate::util::buffer_printf(&format!("nand_read: {:x}\r\n", ret)); }
            pages -= 1; page = page.wrapping_add(1);
            address = address.wrapping_add(data.bytes_per_spare as u32);
        }
        0
    }
    fn cmd_nand_erase(argv: &[String]) -> u32 {
        if argv.len() < 3 {
            crate::util::buffer_printf(&format!(
                "Usage: {} <bank> <block> -- You probably don't want to do this.\r\n", argv[0]));
            return u32::MAX;
        }
        let bank = crate::util::parse_number_u32(&argv[1]);
        let block = crate::util::parse_number_u32(&argv[2]);
        crate::util::buffer_printf(&format!("Erasing bank {}, block {}...\r\n", bank, block));
        crate::util::buffer_printf(&format!("nand_erase: {}\r\n", nand_erase(bank as i32, block as i32)));
        0
    }
    fn cmd_nand_wipe(argv: &[String]) -> u32 {
        if argv.len() < 2 {
            crate::util::buffer_printf(&format!(
                "Usage: {} <verification> -- You probably don't want to do this, pass an argument else.\r\n",
                argv[0]));
            return crate::error::EINVAL;
        }
        let g = unsafe { GEOMETRY };
        for i in 0..g.banks_total as i32 {
            for j in 0..g.blocks_per_bank as i32 {
                nand_erase(i, j);
            }
        }
        0
    }
    fn cmd_nand_status(_argv: &[String]) -> u32 {
        crate::util::buffer_printf(&format!("nand status: {:x}\r\n", nand_read_status()));
        0
    }
    for (name, description, routine) in [
        ("nand_read", "read a page of NAND into RAM", cmd_nand_read as crate::commands::CommandRoutine),
        ("nand_ecc", "hardware ECC a page", cmd_nand_ecc),
        ("nand_write", "write a page of NAND", cmd_nand_write),
        ("nand_read_spare", "read a page of NAND's spare into RAM", cmd_nand_read_spare),
        ("nand_erase", "erase a NAND block", cmd_nand_erase),
        ("nand_wipe", "wipe the whole NAND", cmd_nand_wipe),
        ("nand_status", "read NAND status", cmd_nand_status),
    ] {
        crate::commands::register_command(crate::commands::OpibCommand { name, description, routine });
    }
}
