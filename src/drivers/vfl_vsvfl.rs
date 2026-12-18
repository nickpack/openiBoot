//! VSVFL driver (port of `vfl-vsvfl/vsvfl.c`).
//!
//! Implements the newer Apple VFL format used by 3GS and later devices,
//! including vendor-specific virtual/physical bank conversions, context ring
//! rotation, bad-block replacement and the scrub list.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::device::DeviceInfo;
use crate::error::*;
use crate::nand::{self, NandDevice};
use crate::util;
use crate::vfl::{VflDevice, VflInfo, VflOps};
use core::mem::{offset_of, size_of};

/// VSVFL context as stored in flash (0x800 bytes, packed).
#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct VsvflContext {
    pub usn_inc: u32,                          // 0x000
    pub usn_dec: u32,                          // 0x004
    pub ftl_type: u32,                         // 0x008
    pub usn_block: u16,                        // 0x00C
    pub usn_page: u16,                         // 0x00E
    pub active_context_block: u16,             // 0x010
    pub write_failure_count: u16,              // 0x012
    pub bad_block_count: u16,                  // 0x014
    pub replaced_block_count: [u8; 4],         // 0x016
    pub num_reserved_blocks: u16,              // 0x01A
    pub field_1c: u16,                         // 0x01C
    pub total_reserved_blocks: u16,            // 0x01E
    pub field_20: [u8; 6],                     // 0x020
    pub reserved_block_pool_map: [u16; 820],   // 0x026
    pub vfl_context_block: [u16; 4],           // 0x68E
    pub usable_blocks_per_bank: u16,           // 0x696
    pub reserved_block_pool_start: u16,        // 0x698
    pub control_block: [u16; 3],               // 0x69A
    pub scrub_list_length: u16,                // 0x6A0
    pub scrub_list: [u16; 20],                 // 0x6A2
    pub field_6ca: [u32; 4],                   // 0x6CA
    pub vendor_type: u32,                      // 0x6DA
    pub field_6de: [u8; 204],                  // 0x6DE
    pub remapping_schedule_start: u16,         // 0x7AA
    pub unk3: [u8; 0x48],                      // 0x7AC
    pub version: u32,                          // 0x7F4
    pub checksum1: u32,                        // 0x7F8
    pub checksum2: u32,                        // 0x7FC
}

const _: () = {
    assert!(size_of::<VsvflContext>() == 0x800);
    assert!(offset_of!(VsvflContext, usn_block) == 0x00C);
    assert!(offset_of!(VsvflContext, replaced_block_count) == 0x016);
    assert!(offset_of!(VsvflContext, reserved_block_pool_map) == 0x026);
    assert!(offset_of!(VsvflContext, vfl_context_block) == 0x68E);
    assert!(offset_of!(VsvflContext, usable_blocks_per_bank) == 0x696);
    assert!(offset_of!(VsvflContext, control_block) == 0x69A);
    assert!(offset_of!(VsvflContext, scrub_list_length) == 0x6A0);
    assert!(offset_of!(VsvflContext, scrub_list) == 0x6A2);
    assert!(offset_of!(VsvflContext, field_6ca) == 0x6CA);
    assert!(offset_of!(VsvflContext, vendor_type) == 0x6DA);
    assert!(offset_of!(VsvflContext, remapping_schedule_start) == 0x7AA);
    assert!(offset_of!(VsvflContext, version) == 0x7F4);
    assert!(offset_of!(VsvflContext, checksum1) == 0x7F8);
    assert!(offset_of!(VsvflContext, checksum2) == 0x7FC);
};

impl Default for VsvflContext {
    fn default() -> Self {
        let mut uninit = core::mem::MaybeUninit::<VsvflContext>::uninit();
        // SAFETY: all-zero is a valid bit pattern for every field.
        unsafe {
            core::ptr::write_bytes(uninit.as_mut_ptr() as *mut u8, 0, size_of::<VsvflContext>());
            uninit.assume_init()
        }
    }
}

impl VsvflContext {
    pub fn bytes(&self) -> &[u8; 0x800] {
        unsafe { &*(self as *const VsvflContext as *const [u8; 0x800]) }
    }

    pub fn bytes_mut(&mut self) -> &mut [u8; 0x800] {
        unsafe { &mut *(self as *mut VsvflContext as *mut [u8; 0x800]) }
    }

    pub fn from_bytes(data: &[u8]) -> Self {
        let mut ctx = VsvflContext::default();
        let dst = ctx.bytes_mut();
        let n = dst.len().min(data.len());
        dst[..n].copy_from_slice(&data[..n]);
        ctx
    }

    pub fn map_entry(&self, index: usize) -> u16 {
        if index >= 820 {
            return 0;
        }
        unsafe {
            let base = core::ptr::addr_of!(self.reserved_block_pool_map) as *const u16;
            core::ptr::read_unaligned(base.add(index))
        }
    }

    pub fn set_map_entry(&mut self, index: usize, value: u16) {
        if index >= 820 {
            return;
        }
        unsafe {
            let base = core::ptr::addr_of_mut!(self.reserved_block_pool_map) as *mut u16;
            core::ptr::write_unaligned(base.add(index), value);
        }
    }

    pub fn context_block(&self, index: usize) -> u16 {
        if index >= 4 {
            return 0xFFFF;
        }
        unsafe {
            let base = core::ptr::addr_of!(self.vfl_context_block) as *const u16;
            core::ptr::read_unaligned(base.add(index))
        }
    }

    pub fn set_context_block(&mut self, index: usize, value: u16) {
        if index >= 4 {
            return;
        }
        unsafe {
            let base = core::ptr::addr_of_mut!(self.vfl_context_block) as *mut u16;
            core::ptr::write_unaligned(base.add(index), value);
        }
    }

    pub fn context_blocks(&self) -> [u16; 4] {
        unsafe {
            core::ptr::read_unaligned(core::ptr::addr_of!(self.vfl_context_block) as *const [u16; 4])
        }
    }

    pub fn set_context_blocks(&mut self, blocks: [u16; 4]) {
        unsafe {
            core::ptr::write_unaligned(
                core::ptr::addr_of_mut!(self.vfl_context_block) as *mut [u16; 4],
                blocks,
            )
        }
    }

    pub fn control_block(&self) -> [u16; 3] {
        unsafe {
            core::ptr::read_unaligned(core::ptr::addr_of!(self.control_block) as *const [u16; 3])
        }
    }

    pub fn set_control_block(&mut self, cb: [u16; 3]) {
        unsafe {
            core::ptr::write_unaligned(
                core::ptr::addr_of_mut!(self.control_block) as *mut [u16; 3],
                cb,
            )
        }
    }

    pub fn scrub_entry(&self, index: usize) -> u16 {
        if index >= 20 {
            return 0;
        }
        unsafe {
            let base = core::ptr::addr_of!(self.scrub_list) as *const u16;
            core::ptr::read_unaligned(base.add(index))
        }
    }

    pub fn set_scrub_entry(&mut self, index: usize, value: u16) {
        if index >= 20 {
            return;
        }
        unsafe {
            let base = core::ptr::addr_of_mut!(self.scrub_list) as *mut u16;
            core::ptr::write_unaligned(base.add(index), value);
        }
    }

    pub fn replaced_count(&self, index: usize) -> u8 {
        if index >= 4 {
            return 0;
        }
        unsafe {
            let base = core::ptr::addr_of!(self.replaced_block_count) as *const u8;
            core::ptr::read_unaligned(base.add(index))
        }
    }

    pub fn set_replaced_count(&mut self, index: usize, value: u8) {
        if index >= 4 {
            return;
        }
        unsafe {
            let base = core::ptr::addr_of_mut!(self.replaced_block_count) as *mut u8;
            core::ptr::write_unaligned(base.add(index), value);
        }
    }

    pub fn field_6ca(&self) -> [u32; 4] {
        unsafe {
            core::ptr::read_unaligned(core::ptr::addr_of!(self.field_6ca) as *const [u32; 4])
        }
    }

    pub fn set_field_6ca(&mut self, values: [u32; 4]) {
        unsafe {
            core::ptr::write_unaligned(
                core::ptr::addr_of_mut!(self.field_6ca) as *mut [u32; 4],
                values,
            )
        }
    }
}

/// VSVFL spare metadata (0x0C bytes, packed).
#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default)]
pub struct VsvflSpareData {
    pub raw: [u8; 8],
    pub type2: u8,
    pub type1: u8,
    pub ecc_mark: u8,
    pub field_b: u8,
}

const _: () = assert!(size_of::<VsvflSpareData>() == 0x0C);

impl VsvflSpareData {
    pub fn from_bytes(data: &[u8]) -> Self {
        let mut spare = VsvflSpareData::default();
        let dst = unsafe {
            core::slice::from_raw_parts_mut(
                &mut spare as *mut VsvflSpareData as *mut u8,
                size_of::<VsvflSpareData>(),
            )
        };
        let n = dst.len().min(data.len());
        dst[..n].copy_from_slice(&data[..n]);
        spare
    }
    pub fn logical_page_number(&self) -> u32 {
        u32::from_ne_bytes(self.raw[0..4].try_into().unwrap())
    }
    pub fn usn(&self) -> u32 {
        u32::from_ne_bytes(self.raw[4..8].try_into().unwrap())
    }
    pub fn usn_dec(&self) -> u32 {
        u32::from_ne_bytes(self.raw[0..4].try_into().unwrap())
    }
    pub fn idx(&self) -> u16 {
        u16::from_ne_bytes(self.raw[4..6].try_into().unwrap())
    }
    pub fn field_6(&self) -> u8 {
        self.raw[6]
    }
    pub fn field_7(&self) -> u8 {
        self.raw[7]
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct VflVsvflGeometry {
    pub pages_per_block: u16,
    pub pages_per_block_2: u16,
    pub pages_per_sublk: u16,
    pub pages_total: u32,
    pub some_page_mask: u32,
    pub some_sublk_mask: u32,
    pub blocks_per_ce: u16,
    pub bytes_per_page: u16,
    pub num_ecc_bytes: u32,
    pub bytes_per_spare: u32,
    pub one: u32,
    pub num_ce: u16,
    pub ecc_bits: u16,
    pub reserved_blocks: u16,
    pub vfl_blocks: u16,
    pub some_crazy_val: u16,
    pub fs_start_block: u16,
    pub unk: u32,
    pub banks_per_ce: u32,
    pub banks_total: u16,
    pub bank_address_space: u16,
    pub blocks_per_bank: u32,
    pub blocks_per_bank_vfl: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default)]
pub struct VsvflStats {
    pub counter0: u64,
    pub counter1: u64,
    pub counter2: u64,
    pub counter3: u64,
    pub counter4: u64,
    pub counter5: u64,
    pub counter6: u64,
    pub counter7: u64,
    pub counter8: u64,
    pub counter9: u64,
    pub counter10: u64,
    pub counter11: u64,
}

const _: () = assert!(size_of::<VsvflStats>() == 0x60);

// ---------------------------------------------------------------------------
// Vendor-specific virtual <-> physical conversion functions
// ---------------------------------------------------------------------------

pub fn virtual_to_physical_10001(
    _geom: &VflVsvflGeometry,
    v_bank: u32,
    v_page: u32,
) -> (u32, u32) {
    (v_bank, v_page)
}

pub fn physical_to_virtual_10001(
    _geom: &VflVsvflGeometry,
    p_ce: u32,
    p_page: u32,
) -> (u32, u32) {
    (p_ce, p_page)
}

pub fn virtual_to_physical_100014(
    geom: &VflVsvflGeometry,
    v_bank: u32,
    v_page: u32,
) -> (u32, u32) {
    let p_bank = v_bank / geom.num_ce as u32;
    let ppb = geom.pages_per_block as u32;
    let mut p_page = ((ppb - 1) & v_page) | (2 * ((!((ppb - 1) as u32)) & v_page));
    if (p_bank & 1) != 0 {
        p_page |= ppb;
    }
    (v_bank % geom.num_ce as u32, p_page)
}

pub fn physical_to_virtual_100014(
    geom: &VflVsvflGeometry,
    p_ce: u32,
    p_page: u32,
) -> (u32, u32) {
    let ppb = geom.pages_per_block as u32;
    let mut v_bank = (geom.pages_per_block as u32) & p_page;
    let mask = (ppb.wrapping_mul(0xFFFF_FFFE)) & p_page;
    let v_page = ((ppb - 1) & p_page) | (mask / 2);
    if v_bank != 0 {
        v_bank = geom.num_ce as u32;
    }
    (p_ce.wrapping_add(v_bank), v_page)
}

pub fn virtual_to_physical_150011(
    geom: &VflVsvflGeometry,
    v_bank: u32,
    v_page: u32,
) -> (u32, u32) {
    let ppb = geom.pages_per_block as u32;
    let mut p_block = 2 * (v_page / ppb);
    if v_bank % (2 * geom.num_ce as u32) >= geom.num_ce as u32 {
        p_block += 1;
    }
    let p_ce = v_bank % geom.num_ce as u32;
    let p_page = (ppb.wrapping_mul(p_block)) | (v_page % 128);
    (p_ce, p_page)
}

pub fn physical_to_virtual_150011(
    geom: &VflVsvflGeometry,
    p_ce: u32,
    p_page: u32,
) -> (u32, u32) {
    let ppb = geom.pages_per_block as u32;
    let mut v_bank = p_ce;
    let mut p_block = p_page / ppb;
    if (p_block % 2) != 0 {
        p_block -= 1;
        v_bank = geom.num_ce as u32 + p_ce;
    }
    let v_page = (ppb.wrapping_mul(p_block / 2)) | (p_page % 128);
    (v_bank, v_page)
}

type VirtualToPhysicalFn = fn(&VflVsvflGeometry, u32, u32) -> (u32, u32);
type PhysicalToVirtualFn = fn(&VflVsvflGeometry, u32, u32) -> (u32, u32);

pub struct VflVsvflDevice {
    pub current_version: u32,
    pub contexts: Vec<VsvflContext>,
    pub device: *mut NandDevice,
    pub geometry: VflVsvflGeometry,
    pub bbt: [Vec<u8>; 16],
    pub page_buffer: Vec<u32>,
    pub chip_buffer: Vec<u16>,
    pub block_buffer: Vec<u16>,
    pub virtual_to_physical: Option<VirtualToPhysicalFn>,
    pub physical_to_virtual: Option<PhysicalToVirtualFn>,
    pub stats: Box<VsvflStats>,
    ftl_ctrl_block: [u16; 3],
}

unsafe impl Send for VflVsvflDevice {}

impl Default for VflVsvflDevice {
    fn default() -> Self {
        Self::new()
    }
}

impl VflVsvflDevice {
    pub fn new() -> Self {
        let mut dev = VflVsvflDevice {
            current_version: 0,
            contexts: Vec::new(),
            device: core::ptr::null_mut(),
            geometry: VflVsvflGeometry::default(),
            bbt: core::array::from_fn(|_| Vec::new()),
            page_buffer: Vec::new(),
            chip_buffer: Vec::new(),
            block_buffer: Vec::new(),
            virtual_to_physical: None,
            physical_to_virtual: None,
            stats: Box::new(VsvflStats::default()),
            ftl_ctrl_block: [0; 3],
        };
        vfl_vsvfl_device_init(&mut dev);
        dev
    }

    fn checksum_for(ctx: &VsvflContext) -> (u32, u32) {
        let mut x = 0u32;
        let mut y = 0u32;
        let base = ctx as *const VsvflContext as *const u8;
        for i in 0..(0x7F8usize / 4) {
            let word = unsafe { core::ptr::read_unaligned(base.add(i * 4) as *const u32) };
            x = x.wrapping_add(word);
            y ^= word;
        }
        (x.wrapping_add(0xAABBCCDD), y ^ 0xAABBCCDD)
    }

    fn gen_checksum(&mut self, ce: usize) {
        if ce >= self.contexts.len() {
            return;
        }
        let (c1, c2) = Self::checksum_for(&self.contexts[ce]);
        let ctx = &mut self.contexts[ce];
        unsafe {
            core::ptr::write_unaligned(core::ptr::addr_of_mut!(ctx.checksum1), c1);
            core::ptr::write_unaligned(core::ptr::addr_of_mut!(ctx.checksum2), c2);
        }
    }

    fn check_checksum(&self, ce: usize) -> bool {
        if ce >= self.contexts.len() {
            return false;
        }
        let ctx = &self.contexts[ce];
        let (checksum1, checksum2) = Self::checksum_for(ctx);
        let stored1 = unsafe { core::ptr::read_unaligned(core::ptr::addr_of!(ctx.checksum1)) };
        let stored2 = unsafe { core::ptr::read_unaligned(core::ptr::addr_of!(ctx.checksum2)) };
        if checksum1 == stored1 {
            return true;
        }
        if checksum2 != stored2 {
            return true;
        }
        false
    }

    #[allow(dead_code)]
    fn v2p(&self, v_bank: u32, v_page: u32) -> Option<(u32, u32)> {
        self.virtual_to_physical.map(|f| f(&self.geometry, v_bank, v_page))
    }

    #[allow(dead_code)]
    fn p2v(&self, p_ce: u32, p_page: u32) -> Option<(u32, u32)> {
        self.physical_to_virtual.map(|f| f(&self.geometry, p_ce, p_page))
    }

    pub fn virtual_block_to_physical_block(
        &self,
        v_bank: u32,
        v_block: u32,
    ) -> Result<u32, u32> {
        let Some(f) = self.virtual_to_physical else {
            util::buffer_printf("vsvfl: virtual_to_physical hasn't been initialized yet!\r\n");
            return Err(EINVAL);
        };
        let ppb = self.geometry.pages_per_block as u32;
        let (_p_ce, p_page) = f(&self.geometry, v_bank, ppb.wrapping_mul(v_block));
        Ok(p_page / ppb)
    }

    pub fn physical_block_to_virtual_block(&self, p_block: u32) -> Result<(u32, u32), u32> {
        let Some(f) = self.physical_to_virtual else {
            util::buffer_printf("vsvfl: physical_to_virtual hasn't been initialized yet!\r\n");
            return Err(EINVAL);
        };
        let ppb = self.geometry.pages_per_block as u32;
        let (v_bank, v_page) = f(&self.geometry, 0, ppb.wrapping_mul(p_block));
        Ok((
            v_bank / self.geometry.num_ce as u32,
            v_page / ppb,
        ))
    }

    fn is_good_block(bbt: &[u8], block: u32) -> bool {
        let byte = bbt.get((block / 8) as usize).copied().unwrap_or(0);
        (byte & (1u8 << (block % 8))) != 0
    }

    fn remap_block(&self, ce: u32, block: u32) -> u32 {
        let ce_idx = ce as usize;
        if ce_idx >= self.bbt.len() || Self::is_good_block(&self.bbt[ce_idx], block) {
            return block;
        }

        if ce_idx >= self.contexts.len() {
            return block;
        }
        let ctx = &self.contexts[ce_idx];
        let reserved_start = ctx.reserved_block_pool_start as u32;
        let limit = (self.geometry.blocks_per_ce as u32)
            .wrapping_sub(reserved_start.wrapping_mul(self.geometry.banks_per_ce));
        let mut pw_des_pbn: u32 = 0;
        while pw_des_pbn < limit {
            if ctx.map_entry(pw_des_pbn as usize) as u32 == block {
                let per_bank = self
                    .geometry
                    .blocks_per_bank_vfl
                    .wrapping_sub(reserved_start);
                let v_bank = if per_bank == 0 {
                    ce
                } else {
                    ce.wrapping_add(
                        self.geometry.num_ce as u32 * (pw_des_pbn / per_bank),
                    )
                };
                let v_block = if per_bank == 0 {
                    reserved_start
                } else {
                    reserved_start.wrapping_add(pw_des_pbn % per_bank)
                };
                let p_block = match self.virtual_block_to_physical_block(v_bank, v_block) {
                    Ok(p) => p,
                    Err(_) => util::system_panic(
                        "vfl: failed to convert virtual reserved block to physical\r\n",
                    ),
                };
                return p_block;
            }
            pw_des_pbn += 1;
        }

        util::buffer_printf(&format!(
            "vfl: failed to remap CE {} block 0x{:04x}\r\n",
            ce, block
        ));
        block
    }

    fn virtual_page_number_to_physical(&self, vp_num: u32) -> Result<(u32, u32), u32> {
        let banks_total = self.geometry.banks_total as u32;
        let num_ce = self.geometry.num_ce as u32;
        if banks_total == 0 || self.geometry.pages_per_sublk == 0 {
            return Err(EINVAL);
        }
        let v_bank = vp_num % banks_total;
        let ce = v_bank % num_ce;
        let p_block = self.virtual_block_to_physical_block(
            v_bank,
            vp_num / self.geometry.pages_per_sublk as u32,
        )?;
        let p_block = self.remap_block(ce, p_block);
        let blocks_per_bank = self.geometry.blocks_per_bank.max(1);
        let bank_offset = (self.geometry.bank_address_space as u32)
            .wrapping_mul(p_block / blocks_per_bank);
        let page = (self.geometry.pages_per_block_2 as u32)
            .wrapping_mul(
                bank_offset.wrapping_add(p_block % blocks_per_bank),
            )
            .wrapping_add((vp_num % self.geometry.pages_per_sublk as u32) / banks_total);
        Ok((ce, page))
    }

    fn is_block_in_scrub_list(&self, ce: u32, block: u32) -> bool {
        let ce_idx = ce as usize;
        if ce_idx >= self.contexts.len() {
            return false;
        }
        let ctx = &self.contexts[ce_idx];
        let len = ctx.scrub_list_length;
        let mut i = 0u32;
        while i < len as u32 {
            if ctx.scrub_entry(i as usize) as u32 == block {
                return true;
            }
            i += 1;
        }
        false
    }

    fn add_block_to_scrub_list(&mut self, ce: u32, block: u32) -> u32 {
        if self.is_block_in_scrub_list(ce, block) {
            return 0;
        }
        let ce_idx = ce as usize;
        if ce_idx >= self.contexts.len() {
            return EINVAL;
        }
        let len = self.contexts[ce_idx].scrub_list_length;
        if len > 0x13 {
            util::buffer_printf("vfl: too many scrubs!\r\n");
            return 0;
        }
        if !self.check_checksum(ce_idx) {
            util::system_panic("vfl_add_block_to_scrub_list: failed checksum\r\n");
        }
        self.contexts[ce_idx].set_scrub_entry(len as usize, block as u16);
        self.contexts[ce_idx].scrub_list_length = len.wrapping_add(1);
        self.gen_checksum(ce_idx);
        self.store_vfl_cxt(ce)
    }

    fn write_single_page_impl(
        &mut self,
        dw_vpn: u32,
        buffer: &mut [u8],
        mut spare: Option<&mut [u8]>,
        scrub: i32,
    ) -> u32 {
        let (p_ce, p_page) = match self.virtual_page_number_to_physical(dw_vpn) {
            Ok(v) => v,
            Err(ret) => {
                util::buffer_printf(&format!(
                    "vfl_vsvfl_write_single_page: virtual_page_number_to_physical returned an error (dwVpn {})!\r\n",
                    dw_vpn
                ));
                return ret;
            }
        };
        let dev_ptr = self.device;
        if dev_ptr.is_null() {
            return EINVAL;
        }

        let ret = unsafe {
            nand::nand_device_write_single_page(
                &mut *dev_ptr,
                p_ce,
                0,
                p_page,
                buffer,
                spare.as_deref_mut(),
            )
        };

        if failed(ret) {
            if !self.check_checksum(p_ce as usize) {
                util::system_panic("vfl_vsfl_write_single_page: failed checksum\r\n");
            }
            let ctx = &mut self.contexts[p_ce as usize];
            ctx.write_failure_count = ctx.write_failure_count.wrapping_add(1);
            self.gen_checksum(p_ce as usize);

            if scrub != 0 {
                let block = p_page / self.geometry.pages_per_block as u32;
                self.add_block_to_scrub_list(p_ce, block);
            }
            return ret;
        }
        SUCCESS
    }

    fn read_single_page_impl(
        &mut self,
        dw_vpn: u32,
        buffer: &mut [u8],
        mut spare: Option<&mut [u8]>,
        empty_ok: i32,
        refresh_page: Option<&mut i32>,
        disable_aes: u32,
    ) -> u32 {
        if let Some(r) = refresh_page {
            *r = 0;
        }
        let (p_ce, p_page) = match self.virtual_page_number_to_physical(dw_vpn) {
            Ok(v) => v,
            Err(ret) => {
                util::buffer_printf(&format!(
                    "vfl_vsvfl_read_single_page: virtual_page_number_to_physical returned an error (dwVpn {})!\r\n",
                    dw_vpn
                ));
                return ret;
            }
        };
        let dev_ptr = self.device;
        if dev_ptr.is_null() {
            return EINVAL;
        }
        let dev = unsafe { &mut *dev_ptr };

        let mut ret = nand::nand_device_read_single_page(
            dev,
            p_ce,
            0,
            p_page,
            buffer,
            spare.as_deref_mut(),
            disable_aes,
        );

        if empty_ok == 0 && ret == ENOENT {
            ret = EIO;
        } else if empty_ok != 0 && ret == ENOENT {
            if let Some(sp) = spare.as_deref_mut() {
                let n = (self.geometry.bytes_per_spare as usize).min(sp.len());
                sp[..n].fill(0xFF);
            }
            return 1;
        }

        if ret == EINVAL || ret == EIO {
            ret = nand::nand_device_read_single_page(
                dev,
                p_ce,
                0,
                p_page,
                buffer,
                spare.as_deref_mut(),
                disable_aes,
            );
            if empty_ok == 0 && ret == ENOENT {
                return EIO;
            }
            if ret == EINVAL || ret == EIO {
                return ret;
            }
        }

        if ret == ENOENT {
            if let Some(sp) = spare.as_deref_mut() {
                let n = (self.geometry.bytes_per_spare as usize).min(sp.len());
                sp[..n].fill(0xFF);
            }
        }
        ret
    }

    fn write_vfl_cxt_to_flash(&mut self, ce: u32) -> u32 {
        let num_ce = self.geometry.num_ce as u32;
        if ce >= num_ce {
            return EINVAL;
        }
        if !self.check_checksum(ce as usize) {
            util::system_panic("vsvfl_write_vfl_cxt_to_flash: failed checksum\r\n");
        }

        let bytes_per_page = self.geometry.bytes_per_page as usize;
        let bytes_per_spare = self.geometry.bytes_per_spare as usize;
        let mut page_buffer = vec![0u8; bytes_per_page];
        let mut spare_buffer = vec![0u8; bytes_per_spare];

        let version = self.current_version;
        let cur_page: u32;
        let usn_dec: u32;
        {
            let ctx = &mut self.contexts[ce as usize];
            ctx.usn_inc = version;
            cur_page = ctx.usn_page as u32;
            ctx.usn_page = ctx.usn_page.wrapping_add(8);
            ctx.usn_dec = ctx.usn_dec.wrapping_sub(1);
            usn_dec = ctx.usn_dec;
        }
        self.current_version = version.wrapping_add(1);
        self.gen_checksum(ce as usize);

        {
            let ctx_bytes = self.contexts[ce as usize].bytes();
            let n = page_buffer.len().min(0x800);
            page_buffer[..n].copy_from_slice(&ctx_bytes[..n]);
        }

        let ctx_snapshot = self.contexts[ce as usize];
        let usn_block = ctx_snapshot.usn_block as usize;
        let context_block = ctx_snapshot.context_block(usn_block);
        let blocks_per_bank = self.geometry.blocks_per_bank.max(1);
        let bank_address_space = self.geometry.bank_address_space as u32;
        let pages_per_block_2 = self.geometry.pages_per_block_2 as u32;
        let bank_start =
            (context_block as u32 / blocks_per_bank).wrapping_mul(bank_address_space);
        let block_offset = context_block as u32 % blocks_per_bank;

        let dev_ptr = self.device;
        if dev_ptr.is_null() {
            return EINVAL;
        }

        for i in 0..8u32 {
            spare_buffer.fill(0xFF);
            if spare_buffer.len() >= 4 {
                spare_buffer[0..4].copy_from_slice(&usn_dec.to_ne_bytes());
            }
            if spare_buffer.len() > 8 {
                spare_buffer[8] = 0;
            }
            if spare_buffer.len() > 9 {
                spare_buffer[9] = 0x80;
            }
            let page = bank_start
                .wrapping_add(block_offset)
                .wrapping_mul(pages_per_block_2)
                .wrapping_add(cur_page)
                .wrapping_add(i);
            let status = unsafe {
                nand::nand_device_write_single_page(
                    &mut *dev_ptr,
                    ce,
                    0,
                    page,
                    &mut page_buffer,
                    Some(spare_buffer.as_mut_slice()),
                )
            };
            if failed(status) {
                util::buffer_printf("vfl_write_vfl_cxt_to_flash: Failed write\r\n");
                return EIO;
            }
        }

        let mut fails = 0i32;
        for i in 0..8u32 {
            let page = bank_start
                .wrapping_add(block_offset)
                .wrapping_mul(pages_per_block_2)
                .wrapping_add(cur_page)
                .wrapping_add(i);
            let status = unsafe {
                nand::nand_device_read_single_page(
                    &mut *dev_ptr,
                    ce,
                    0,
                    page,
                    &mut page_buffer,
                    Some(spare_buffer.as_mut_slice()),
                    0,
                )
            };
            if failed(status) {
                fails += 1;
                continue;
            }
            let compare_len = 0x6E0usize.min(page_buffer.len()).min(ctx_snapshot.bytes().len());
            let exact = compare_len == 0x6E0
                && page_buffer[..compare_len] == ctx_snapshot.bytes()[..compare_len];
            if !exact {
                fails += 1;
                continue;
            }
            let spare_usn = if spare_buffer.len() >= 4 {
                u32::from_ne_bytes(spare_buffer[0..4].try_into().unwrap())
            } else {
                0xFFFF_FFFF
            };
            let s8 = spare_buffer.get(8).copied().unwrap_or(0xFF);
            let s9 = spare_buffer.get(9).copied().unwrap_or(0xFF);
            if spare_usn != usn_dec || s8 != 0 || s9 != 0x80 {
                fails += 1;
            }
        }

        if fails > 3 {
            EIO
        } else {
            SUCCESS
        }
    }

    fn write_context_impl(&mut self, control_block: &mut [u16; 3]) -> u32 {
        let num_ce = self.geometry.num_ce as u32;
        if num_ce == 0 {
            return EINVAL;
        }
        let cb = *control_block;
        let ce = self.current_version % num_ce;
        let mut i = 0u32;
        while i < num_ce {
            if !self.check_checksum(i as usize) {
                util::system_panic("vsvfl: VFLCxt has bad checksum.\r\n");
            }
            self.contexts[i as usize].set_control_block(cb);
            self.gen_checksum(i as usize);
            i += 1;
        }
        self.ftl_ctrl_block = cb;

        if failed(self.store_vfl_cxt(ce)) {
            util::buffer_printf("vsvfl: context write fail!\r\n");
            return EIO;
        }
        SUCCESS
    }

    fn store_vfl_cxt(&mut self, ce: u32) -> u32 {
        if ce >= self.geometry.num_ce as u32 {
            util::system_panic("vfl: Can't store VFLCxt on non-existent CE\r\n");
        }
        let ce_idx = ce as usize;
        let usn_page = self.contexts[ce_idx].usn_page as u32;
        let need_rotate =
            usn_page.wrapping_add(8) > self.geometry.pages_per_block as u32;
        if need_rotate || failed(self.write_vfl_cxt_to_flash(ce)) {
            let start_block = self.contexts[ce_idx].usn_block as u32;
            let mut next_block = (start_block + 1) % 4;
            while start_block != next_block {
                let ctx_block = self.contexts[ce_idx].context_block(next_block as usize);
                if ctx_block != 0xFFFF {
                    let mut fail = false;
                    for i in 0..4 {
                        let blocks_per_bank = self.geometry.blocks_per_bank.max(1);
                        let bank_start = (ctx_block as u32 / blocks_per_bank)
                            .wrapping_mul(self.geometry.bank_address_space as u32);
                        let block_offset = ctx_block as u32 % blocks_per_bank;
                        let dev_ptr = self.device;
                        if dev_ptr.is_null() {
                            return EINVAL;
                        }
                        let status = unsafe {
                            nand::nand_device_erase_single_block(
                                &mut *dev_ptr,
                                ce,
                                bank_start + block_offset,
                            )
                        };
                        if succeeded(status) {
                            break;
                        }
                        if i == 3 {
                            fail = true;
                        }
                    }
                    if !fail {
                        if !self.check_checksum(ce_idx) {
                            util::system_panic("vsvfl_store_vfl_cxt: failed checksum\r\n");
                        }
                        self.contexts[ce_idx].usn_block = next_block as u16;
                        self.contexts[ce_idx].usn_page = 0;
                        self.gen_checksum(ce_idx);
                        let result = self.write_vfl_cxt_to_flash(ce);
                        if succeeded(result) {
                            return result;
                        }
                    }
                }
                next_block = (next_block + 1) % 4;
            }
            return EIO;
        }
        SUCCESS
    }

    fn replace_bad_block(&mut self, ce: u32, block: u32) -> u32 {
        let ce_idx = ce as usize;
        if ce_idx < self.bbt.len() {
            let byte_idx = (block >> 3) as usize;
            if byte_idx < self.bbt[ce_idx].len() {
                self.bbt[ce_idx][byte_idx] &= !(1u8 << (block & 7));
            }
        }
        if ce_idx >= self.contexts.len() {
            util::system_panic("vsvfl_replace_bad_block: Failed to replace block\r\n");
        }

        let reserved_start = self.contexts[ce_idx].reserved_block_pool_start as u32;
        let banks_per_ce = self.geometry.banks_per_ce;
        let num_reserved_blocks = (self.geometry.blocks_per_ce as u32)
            .wrapping_sub(reserved_start.wrapping_mul(banks_per_ce));
        let mut i: u32 = 0;
        while i < num_reserved_blocks {
            if self.contexts[ce_idx].map_entry(i as usize) as u32 != block {
                i += 1;
                continue;
            }
            let reserved_per_bank = self
                .geometry
                .blocks_per_bank
                .wrapping_sub(reserved_start);
            let (bank, block_number) = if reserved_per_bank == 0 {
                (ce, reserved_start)
            } else {
                (
                    ce.wrapping_add(
                        self.geometry.num_ce as u32 * (i / reserved_per_bank),
                    ),
                    reserved_start.wrapping_add(i % reserved_per_bank),
                )
            };
            if let Ok(p_block) = self.virtual_block_to_physical_block(bank, block_number) {
                let byte_idx = (p_block >> 3) as usize;
                if byte_idx < self.bbt[ce_idx].len() {
                    self.bbt[ce_idx][byte_idx] &= !(1u8 << (p_block & 7));
                }
            }
            i += 1;
        }

        let (mut v_bank, _v_block) = self
            .physical_block_to_virtual_block(block)
            .unwrap_or((0, 0));
        let limit = self
            .geometry
            .blocks_per_bank_vfl
            .wrapping_sub(reserved_start);

        while (v_bank as usize) < 4 {
            let count = self.contexts[ce_idx].replaced_count(v_bank as usize);
            if (count as u32) >= limit {
                break;
            }
            let weird_block = (count as u32).wrapping_add(limit.wrapping_mul(v_bank));
            if weird_block < 820
                && self.contexts[ce_idx].map_entry(weird_block as usize) == 0xFFF0
            {
                self.contexts[ce_idx].set_map_entry(weird_block as usize, block as u16);
                self.contexts[ce_idx]
                    .set_replaced_count(v_bank as usize, count.wrapping_add(1));
                return SUCCESS;
            }
            v_bank = v_bank.wrapping_add(1);
        }

        let mut drbc = [0u16; 16];
        let bank_count = banks_per_ce.min(16) as usize;
        for i in 0..bank_count {
            drbc[i] = i as u16;
        }
        if banks_per_ce != 1 {
            for i in 0..bank_count.saturating_sub(1) {
                for j in (i + 1)..bank_count {
                    let r_j = self.contexts[ce_idx].replaced_count(drbc[j] as usize);
                    let r_i = self.contexts[ce_idx].replaced_count(i);
                    if r_j < r_i {
                        drbc[j] = i as u16;
                        drbc[i] = j as u16;
                    }
                }
            }
        }

        let mut i = 0usize;
        while i < bank_count {
            while i < bank_count {
                let dr = drbc[i] as usize;
                if dr >= 4 {
                    break;
                }
                let count = self.contexts[ce_idx].replaced_count(dr);
                if (count as u32) >= limit {
                    break;
                }
                let weird_block = (count as u32).wrapping_add(limit.wrapping_mul(v_bank));
                if weird_block < 820
                    && self.contexts[ce_idx].map_entry(weird_block as usize) == 0xFFF0
                {
                    self.contexts[ce_idx].set_map_entry(weird_block as usize, block as u16);
                    self.contexts[ce_idx].set_replaced_count(dr, count.wrapping_add(1));
                    return SUCCESS;
                }
                i += 1;
            }
            if i < bank_count {
                i += 1;
            }
        }

        util::system_panic("vsvfl_replace_bad_block: Failed to replace block\r\n");
    }

    fn erase_single_block_impl(&mut self, vbn: u32, replace_bad_block: i32) -> u32 {
        let banks_total = self.geometry.banks_total as u32;
        let num_ce = self.geometry.num_ce as u32;
        let blocks_per_bank = self.geometry.blocks_per_bank.max(1);
        let bank_address_space = self.geometry.bank_address_space as u32;

        let mut bank: u32 = 0;
        while bank < banks_total {
            let p_block = match self.virtual_block_to_physical_block(bank, vbn) {
                Ok(p) => p,
                Err(_) => 0,
            };
            let p_ce = bank % num_ce;
            if (bank as usize) < self.block_buffer.len() {
                self.block_buffer[bank as usize] = p_block as u16;
            }

            if self.is_block_in_scrub_list(p_ce, p_block) {
                self.replace_bad_block(p_ce, p_block);
                self.gen_checksum(p_ce as usize);
                let block_buf_val = self
                    .block_buffer
                    .get(bank as usize)
                    .copied()
                    .unwrap_or(p_block as u16);
                if self.is_block_in_scrub_list(p_ce, block_buf_val as u32) {
                    let ce_idx = p_ce as usize;
                    let len = self.contexts[ce_idx].scrub_list_length;
                    let mut idx: u32 = 0;
                    while idx < len as u32 {
                        if self.contexts[ce_idx].scrub_entry(idx as usize) != block_buf_val {
                            idx += 1;
                            continue;
                        }
                        let cur_len = self.contexts[ce_idx].scrub_list_length;
                        if !self.check_checksum(ce_idx) {
                            util::system_panic(
                                "vfl_erase_single_block: failed checksum\r\n",
                            );
                        }
                        self.contexts[ce_idx].set_scrub_entry(idx as usize, 0);
                        let new_len = cur_len.wrapping_sub(1);
                        self.contexts[ce_idx].scrub_list_length = new_len;
                        if idx != new_len as u32 && new_len != 0 {
                            let last =
                                self.contexts[ce_idx].scrub_entry(new_len as usize);
                            self.contexts[ce_idx].set_scrub_entry(idx as usize, last);
                        }
                        self.gen_checksum(ce_idx);
                        self.store_vfl_cxt(p_ce);
                        break;
                    }
                } else {
                    util::buffer_printf(
                        "vfl_erase_single_block: Failed checking for block in scrub list\r\n",
                    );
                }
            }

            let block_remapped = self.remap_block(p_ce, p_block);
            if (bank as usize) < self.block_buffer.len() {
                self.block_buffer[bank as usize] = ((block_remapped % blocks_per_bank)
                    .wrapping_add(
                        (block_remapped / blocks_per_bank)
                            .wrapping_mul(bank_address_space),
                    )) as u16;
            }
            bank += 1;
        }

        let mut status = EINVAL;
        let mut bank: u32 = 0;
        while bank < banks_total {
            let p_block = match self.virtual_block_to_physical_block(bank, vbn) {
                Ok(p) => p,
                Err(_) => 0,
            };
            let p_ce = bank % num_ce;
            let mut tries: u32 = 0;
            while tries < 3 {
                let block_remapped = self.remap_block(p_ce, p_block);
                let bank_start = (block_remapped / blocks_per_bank)
                    .wrapping_mul(bank_address_space);
                let block_offset = block_remapped % blocks_per_bank;
                let dev_ptr = self.device;
                if dev_ptr.is_null() {
                    return EINVAL;
                }
                status = unsafe {
                    nand::nand_device_erase_single_block(
                        &mut *dev_ptr,
                        p_ce,
                        bank_start + block_offset,
                    )
                };
                if status == 0 {
                    break;
                }

                util::buffer_printf(&format!(
                    "vfl: failed erasing physical block {} on bank {}. status: 0x{:08x}\r\n",
                    block_remapped, bank, status
                ));

                if replace_bad_block == 0 {
                    return EINVAL;
                }

                self.replace_bad_block(p_ce, bank_start + block_offset);
                if !self.check_checksum(p_ce as usize) {
                    util::system_panic("vfl_erase_single_block: failed checksum\r\n");
                }
                let ctx = &mut self.contexts[p_ce as usize];
                ctx.bad_block_count = ctx.bad_block_count.wrapping_add(1);
                self.gen_checksum(p_ce as usize);
                self.store_vfl_cxt(p_ce);
                tries += 1;
            }
            bank += 1;
        }

        if status != 0 {
            util::system_panic(&format!(
                "vfl: failed to erase virtual block {}!\r\n",
                vbn
            ));
        }
        SUCCESS
    }

    fn most_updated_context(&self) -> Option<usize> {
        let num_ce = self.geometry.num_ce as usize;
        let mut max: i32 = 0;
        let mut cxt: Option<usize> = None;
        for ce in 0..num_ce {
            if ce >= self.contexts.len() {
                break;
            }
            let cur = self.contexts[ce].usn_inc as i32;
            if max <= cur {
                max = cur;
                cxt = Some(ce);
            }
        }
        cxt
    }

    fn get_ftl_ctrl_block_impl(&mut self) -> Option<&mut [u16; 3]> {
        let idx = self.most_updated_context()?;
        let cb = self.contexts[idx].control_block();
        self.ftl_ctrl_block = cb;
        Some(&mut self.ftl_ctrl_block)
    }

    fn setup_geometry(&mut self, dev: &mut NandDevice) -> u32 {
        let load_u16 = |dev: &mut NandDevice, item: DeviceInfo| -> Result<u16, u32> {
            let mut b = [0u8; 2];
            let ret = nand::nand_device_get_info(dev, item, &mut b);
            if failed(ret) {
                Err(EINVAL)
            } else {
                Ok(u16::from_ne_bytes(b))
            }
        };
        let load_u32 = |dev: &mut NandDevice, item: DeviceInfo| -> Result<u32, u32> {
            let mut b = [0u8; 4];
            let ret = nand::nand_device_get_info(dev, item, &mut b);
            if failed(ret) {
                Err(EINVAL)
            } else {
                Ok(u32::from_ne_bytes(b))
            }
        };
        let set_u32 = |dev: &mut NandDevice, item: DeviceInfo, val: u32| -> u32 {
            match dev.device_id {
                Some(id) => crate::device::device_set_info(id, item, &val.to_ne_bytes()),
                None => ENOENT,
            }
        };

        let blocks_per_ce = match load_u16(dev, DeviceInfo::BlocksPerCE) {
            Ok(v) => v,
            Err(e) => return e,
        };
        self.geometry.blocks_per_ce = blocks_per_ce;
        util::buffer_printf(&format!("blocks per ce: 0x{:08x}\r\n", blocks_per_ce));

        let blocks_per_bank = match load_u32(dev, DeviceInfo::BlocksPerBankDw) {
            Ok(v) => v,
            Err(e) => return e,
        };
        self.geometry.blocks_per_bank = blocks_per_bank;
        util::buffer_printf(&format!("blocks per bank: 0x{:x}\r\n", blocks_per_bank));

        let banks_per_ce = match load_u32(dev, DeviceInfo::BanksPerCEDw) {
            Ok(v) => v,
            Err(e) => return e,
        };
        self.geometry.banks_per_ce = banks_per_ce;
        util::buffer_printf(&format!("banks per ce: 0x{:08x}\r\n", banks_per_ce));

        let bytes_per_page = match load_u16(dev, DeviceInfo::BytesPerPage) {
            Ok(v) => v,
            Err(e) => return e,
        };
        self.geometry.bytes_per_page = bytes_per_page;
        util::buffer_printf(&format!("bytes per page: 0x{:08x}\r\n", bytes_per_page));

        let bank_address_space = match load_u16(dev, DeviceInfo::BankAddressSpace) {
            Ok(v) => v,
            Err(e) => return e,
        };
        self.geometry.bank_address_space = bank_address_space;
        util::buffer_printf(&format!(
            "bank address space: 0x{:08x}\r\n",
            bank_address_space
        ));

        let num_ce = match load_u16(dev, DeviceInfo::NumCE) {
            Ok(v) => v,
            Err(e) => return e,
        };
        self.geometry.num_ce = num_ce;
        util::buffer_printf(&format!("num ce: 0x{:08x}\r\n", num_ce));

        let pages_per_block = match load_u16(dev, DeviceInfo::PagesPerBlock) {
            Ok(v) => v,
            Err(e) => return e,
        };
        self.geometry.pages_per_block = pages_per_block;
        util::buffer_printf(&format!("pages per block: 0x{:08x}\r\n", pages_per_block));

        let pages_per_block_2 = match load_u16(dev, DeviceInfo::PagesPerBlock2) {
            Ok(v) => v,
            Err(e) => return e,
        };
        self.geometry.pages_per_block_2 = pages_per_block_2;
        util::buffer_printf(&format!(
            "pages per block2: 0x{:08x}\r\n",
            pages_per_block_2
        ));

        let ecc_bits = match load_u16(dev, DeviceInfo::ECCBits) {
            Ok(v) => v,
            Err(e) => return e,
        };
        self.geometry.ecc_bits = ecc_bits;
        util::buffer_printf(&format!("ecc bits: 0x{:08x}\r\n", ecc_bits));

        let z = self.geometry.blocks_per_ce;
        let mut mag: u32 = 1;
        let zz = z;
        while zz != 0 && mag < zz as u32 {
            mag <<= 1;
        }
        mag >>= 10;
        let a = ((mag << 7).wrapping_sub(mag << 3).wrapping_add(mag)) as u16;
        self.geometry.some_page_mask = a as u32;
        util::buffer_printf(&format!(
            "some_page_mask: 0x{:08x}\r\n",
            self.geometry.some_page_mask
        ));

        self.geometry.pages_total = (z as u32)
            .wrapping_mul(self.geometry.pages_per_block as u32)
            .wrapping_mul(self.geometry.num_ce as u32);
        util::buffer_printf(&format!(
            "pages_total: 0x{:08x}\r\n",
            self.geometry.pages_total
        ));

        self.geometry.pages_per_sublk = (self.geometry.pages_per_block as u32)
            .wrapping_mul(self.geometry.banks_per_ce)
            .wrapping_mul(self.geometry.num_ce as u32)
            as u16;
        util::buffer_printf(&format!(
            "pages_per_sublk: 0x{:08x}\r\n",
            self.geometry.pages_per_sublk
        ));

        self.geometry.some_sublk_mask = self
            .geometry
            .some_page_mask
            .wrapping_mul(self.geometry.pages_per_sublk as u32);
        util::buffer_printf(&format!(
            "some_sublk_mask: 0x{:08x}\r\n",
            self.geometry.some_sublk_mask
        ));

        self.geometry.banks_total = (self.geometry.num_ce as u32)
            .wrapping_mul(self.geometry.banks_per_ce)
            as u16;
        util::buffer_printf(&format!(
            "banks_total: 0x{:08x}\r\n",
            self.geometry.banks_total
        ));

        let num_ecc_bytes = match load_u32(dev, DeviceInfo::NumECCBytes) {
            Ok(v) => v,
            Err(e) => return e,
        };
        self.geometry.num_ecc_bytes = num_ecc_bytes;
        util::buffer_printf(&format!("num_ecc_bytes: 0x{:08x}\r\n", num_ecc_bytes));

        let bytes_per_spare = match load_u32(dev, DeviceInfo::MetaPerLogicalPage) {
            Ok(v) => v,
            Err(e) => return e,
        };
        self.geometry.bytes_per_spare = bytes_per_spare;
        util::buffer_printf(&format!("bytes_per_spare: 0x{:08x}\r\n", bytes_per_spare));

        let one = match load_u32(dev, DeviceInfo::ReturnOne) {
            Ok(v) => v,
            Err(e) => return e,
        };
        self.geometry.one = one;
        util::buffer_printf(&format!("one: 0x{:08x}\r\n", one));

        let crazy = if self.geometry.num_ce != 1 {
            (self.geometry.blocks_per_ce as u32)
                .wrapping_sub(27)
                .wrapping_sub(self.geometry.reserved_blocks as u32)
                .wrapping_sub(self.geometry.some_page_mask)
        } else {
            (self.geometry.blocks_per_ce as u32)
                .wrapping_sub(27)
                .wrapping_sub(self.geometry.some_page_mask)
                .wrapping_sub(self.geometry.reserved_blocks as u32)
        };
        self.geometry.some_crazy_val = crazy as u16;
        util::buffer_printf(&format!(
            "some_crazy_val: 0x{:08x}\r\n",
            self.geometry.some_crazy_val
        ));

        self.geometry.vfl_blocks = self.geometry.some_crazy_val.wrapping_add(4);
        util::buffer_printf(&format!(
            "vfl_blocks: 0x{:08x}\r\n",
            self.geometry.vfl_blocks
        ));

        self.geometry.fs_start_block = self
            .geometry
            .vfl_blocks
            .wrapping_add(self.geometry.reserved_blocks);
        util::buffer_printf(&format!(
            "fs_start_block: 0x{:08x}\r\n",
            self.geometry.fs_start_block
        ));

        let _ = set_u32(dev, DeviceInfo::VendorType, 1);
        let _ = set_u32(dev, DeviceInfo::BanksPerCEVfl, 0x10001);
        SUCCESS
    }

    fn open_impl(&mut self, nand: &mut NandDevice) -> u32 {
        if !self.device.is_null() {
            return EINVAL;
        }
        self.device = nand as *mut NandDevice;

        let ret = self.setup_geometry(nand);
        if failed(ret) {
            return ret;
        }

        util::buffer_printf(&format!(
            "vsvfl: Opening 0x{:08x}.\r\n",
            nand as *mut NandDevice as usize
        ));

        let num_ce = self.geometry.num_ce as usize;
        let blocks_per_ce = self.geometry.blocks_per_ce as u32;
        let pages_per_block = self.geometry.pages_per_block as usize;
        let bytes_per_page = self.geometry.bytes_per_page as usize;
        let bytes_per_spare = self.geometry.bytes_per_spare as usize;

        self.contexts = vec![VsvflContext::default(); num_ce];
        self.page_buffer = vec![0u32; pages_per_block];
        self.chip_buffer = vec![0u16; pages_per_block];
        self.block_buffer = vec![0u16; self.geometry.banks_total as usize];
        self.stats = Box::new(VsvflStats::default());
        self.bbt = core::array::from_fn(|_| Vec::new());

        let sig = *b"DEVICEINFOBBT\0\0\0";
        let bbt_len = util::ceil_divide(blocks_per_ce as u64, 8) as usize;
        let mut ce: usize = 0;
        while ce < num_ce {
            if ce >= 16 {
                return EIO;
            }
            self.bbt[ce] = vec![0u8; bbt_len];
            util::buffer_printf(&format!("vsvfl: Checking CE {}.\r\n", ce));

            let ret = nand::nand_device_read_special_page(
                nand,
                ce as u32,
                &sig,
                Some(self.bbt[ce].as_mut_slice()),
                bbt_len,
            );
            if failed(ret) {
                util::buffer_printf("vsvfl: Failed to find DEVICEINFOBBT!\r\n");
                return EIO;
            }

            if ce >= num_ce {
                return EIO;
            }

            let mut page_buffer = vec![0u8; bytes_per_page];
            let mut spare_buffer = vec![0u8; bytes_per_spare];

            let reserved_blocks = self.geometry.reserved_blocks as usize;
            let fs_start_block = self.geometry.fs_start_block as usize;
            let mut i = reserved_blocks;
            while i < fs_start_block {
                let bit = self.bbt[ce].get(i / 8).copied().unwrap_or(0);
                if (bit & (1u8 << (i & 7))) == 0 {
                    i += 1;
                    continue;
                }
                let r = nand::nand_device_read_single_page(
                    nand,
                    ce as u32,
                    i as u32,
                    0,
                    &mut page_buffer,
                    Some(spare_buffer.as_mut_slice()),
                    0,
                );
                if succeeded(r) {
                    let mut cbs = [0u16; 4];
                    for k in 0..4 {
                        let off = 0x68E + k * 2;
                        if off + 2 <= page_buffer.len() {
                            cbs[k] = u16::from_ne_bytes(
                                page_buffer[off..off + 2].try_into().unwrap(),
                            );
                        }
                    }
                    self.contexts[ce].set_context_blocks(cbs);
                    break;
                }
                i += 1;
            }

            if i == fs_start_block {
                util::buffer_printf("vsvfl: cannot find readable VFLCxtBlock\r\n");
                return EIO;
            }

            let context_blocks = self.contexts[ce].context_blocks();
            let mut min_usn: u32 = 0xFFFF_FFFF;
            let mut vfl_cxt_idx: usize = 4;
            for idx in 0..4 {
                let block = context_blocks[idx];
                if block == 0xFFFF {
                    continue;
                }
                let r = nand::nand_device_read_single_page(
                    nand,
                    ce as u32,
                    block as u32,
                    0,
                    &mut page_buffer,
                    Some(spare_buffer.as_mut_slice()),
                    0,
                );
                if failed(r) {
                    continue;
                }
                if spare_buffer.len() >= 4 {
                    let spare = VsvflSpareData::from_bytes(&spare_buffer);
                    let usn_dec = spare.usn_dec();
                    if usn_dec > 0 && usn_dec <= min_usn {
                        min_usn = usn_dec;
                        vfl_cxt_idx = idx;
                    }
                }
            }

            if vfl_cxt_idx == 4 {
                util::buffer_printf("vsvfl: cannot find readable VFLCxtBlock index in spares\r\n");
                return EIO;
            }

            let mut last: usize = 0;
            let mut page: usize = 8;
            while page < pages_per_block {
                let block = context_blocks[vfl_cxt_idx] as u32;
                let r = nand::nand_device_read_single_page(
                    nand,
                    ce as u32,
                    block,
                    page as u32,
                    &mut page_buffer,
                    Some(spare_buffer.as_mut_slice()),
                    0,
                );
                if r != 0 {
                    break;
                }
                last = page;
                page += 8;
            }

            let block = context_blocks[vfl_cxt_idx] as u32;
            let r = nand::nand_device_read_single_page(
                nand,
                ce as u32,
                block,
                last as u32,
                &mut page_buffer,
                Some(spare_buffer.as_mut_slice()),
                0,
            );
            if r != 0 {
                util::buffer_printf("vsvfl: cannot find readable VFLCxt\n");
                return u32::MAX;
            }

            self.contexts[ce] = VsvflContext::from_bytes(&page_buffer);

            let usn_inc = self.contexts[ce].usn_inc;
            if usn_inc >= self.current_version {
                self.current_version = usn_inc;
            }

            if !self.check_checksum(ce) {
                util::buffer_printf("vsvfl: VFLCxt has bad checksum.\r\n");
                return EIO;
            }
            ce += 1;
        }

        // Synchronise global fields from the most up-to-date context.
        if let Some(latest_idx) = self.most_updated_context() {
            let latest_ctx = self.contexts[latest_idx];
            let cb = latest_ctx.control_block();
            let usable = latest_ctx.usable_blocks_per_bank;
            let reserved_start = latest_ctx.reserved_block_pool_start;
            let ftl_type = latest_ctx.ftl_type;
            let field_6ca = latest_ctx.field_6ca();
            for ce in 0..num_ce {
                if ce != latest_idx {
                    self.contexts[ce].set_control_block(cb);
                    self.contexts[ce].usable_blocks_per_bank = usable;
                    self.contexts[ce].reserved_block_pool_start = reserved_start;
                    self.contexts[ce].ftl_type = ftl_type;
                    self.contexts[ce].set_field_6ca(field_6ca);
                    self.gen_checksum(ce);
                }
            }
            self.ftl_ctrl_block = cb;
        }

        // Vendor-specific conversions.
        let mut vendor_type = if self.contexts.is_empty() {
            0
        } else {
            self.contexts[0].vendor_type
        };
        if vendor_type == 0 {
            let mut b = [0u8; 4];
            let ret = nand::nand_device_get_info(nand, DeviceInfo::VendorType, &mut b);
            if failed(ret) {
                return EIO;
            }
            vendor_type = u32::from_ne_bytes(b);
        }

        match vendor_type {
            0x10001 => {
                self.geometry.banks_per_ce = 1;
                self.virtual_to_physical = Some(virtual_to_physical_10001);
                self.physical_to_virtual = Some(physical_to_virtual_10001);
            }
            0x100010 | 0x100014 | 0x120014 => {
                self.geometry.banks_per_ce = 2;
                self.virtual_to_physical = Some(virtual_to_physical_100014);
                self.physical_to_virtual = Some(physical_to_virtual_100014);
            }
            0x150011 => {
                self.geometry.banks_per_ce = 2;
                self.virtual_to_physical = Some(virtual_to_physical_150011);
                self.physical_to_virtual = Some(physical_to_virtual_150011);
            }
            _ => {
                util::buffer_printf(&format!(
                    "vsvfl: unsupported vendor 0x{:06x}\r\n",
                    vendor_type
                ));
                return EIO;
            }
        }

        let set_vendor_ret = match nand.device_id {
            Some(id) => {
                crate::device::device_set_info(id, DeviceInfo::VendorType, &vendor_type.to_ne_bytes())
            }
            None => ENOENT,
        };
        if failed(set_vendor_ret) {
            return EIO;
        }

        self.geometry.pages_per_sublk = (self.geometry.pages_per_block as u32)
            .wrapping_mul(self.geometry.banks_per_ce)
            .wrapping_mul(self.geometry.num_ce as u32)
            as u16;
        self.geometry.banks_total = (self.geometry.num_ce as u32)
            .wrapping_mul(self.geometry.banks_per_ce)
            as u16;
        self.geometry.blocks_per_bank_vfl =
            (self.geometry.blocks_per_ce as u32) / self.geometry.banks_per_ce;

        let banks_per_ce = self.geometry.banks_per_ce;
        let set_banks_ret = match nand.device_id {
            Some(id) => {
                crate::device::device_set_info(id, DeviceInfo::BanksPerCEVfl, &banks_per_ce.to_ne_bytes())
            }
            None => ENOENT,
        };
        if failed(set_banks_ret) {
            return EIO;
        }

        util::buffer_printf(&format!(
            "vsvfl: detected chip vendor 0x{:06x}\r\n",
            vendor_type
        ));

        // Rebuild the BBT from the VFL context's reserved block pool map.
        let num_reserved = self.contexts[0].reserved_block_pool_start as u32;
        let num_non_reserved = self
            .geometry
            .blocks_per_bank_vfl
            .wrapping_sub(num_reserved);
        for ce in 0..num_ce {
            if self.bbt[ce].len() < bbt_len {
                self.bbt[ce].resize(bbt_len, 0xFF);
            }
            self.bbt[ce].fill(0xFF);
            for bank in 0..banks_per_ce {
                for i in 0..num_non_reserved {
                    let map_idx = (bank * num_non_reserved + i) as usize;
                    let map_entry = if map_idx < 820 {
                        self.contexts[ce].map_entry(map_idx)
                    } else {
                        0
                    };
                    if map_entry == 0xFFF0 {
                        continue;
                    }
                    let p_block: u32;
                    if (map_entry as u32) < blocks_per_ce {
                        p_block = map_entry as u32;
                    } else if map_entry > 0xFFF0 {
                        let v_bank = ce as u32 + bank * self.geometry.num_ce as u32;
                        match self.virtual_block_to_physical_block(v_bank, num_reserved + i) {
                            Ok(p) => p_block = p,
                            Err(e) => return e,
                        }
                    } else {
                        util::system_panic(&format!(
                            "vsvfl: bad map table: CE {}, entry {}, value 0x{:08x}\r\n",
                            ce, map_idx, map_entry as u32
                        ));
                    }
                    let byte_idx = (p_block / 8) as usize;
                    if byte_idx < self.bbt[ce].len() {
                        self.bbt[ce][byte_idx] &= !(1u8 << (p_block % 8));
                    }
                }
            }
        }

        util::buffer_printf("vsvfl: VFL successfully opened!\r\n");
        SUCCESS
    }

    fn get_info_impl(&mut self, item: VflInfo, result: &mut [u8]) -> u32 {
        let sz = result.len();
        if sz > 4 || sz == 3 {
            return EINVAL;
        }
        match item {
            VflInfo::PagesPerBlockTotalBanks => {
                util::auto_store_slice(result, self.geometry.pages_per_sublk as u32);
                SUCCESS
            }
            VflInfo::SomethingFromVFLCxt => {
                let v = self.contexts.get(0).map(|c| c.usable_blocks_per_bank).unwrap_or(0) as u32;
                util::auto_store_slice(result, v);
                SUCCESS
            }
            VflInfo::FtlType => {
                let v = self.contexts.get(0).map(|c| c.ftl_type).unwrap_or(0);
                util::auto_store_slice(result, v);
                SUCCESS
            }
            VflInfo::BytesPerPageFtl => {
                let dev_ptr = self.device;
                if !dev_ptr.is_null() {
                    let _ = nand::nand_device_get_info(
                        unsafe { &mut *dev_ptr },
                        DeviceInfo::BytesPerPage,
                        result,
                    );
                }
                SUCCESS
            }
            VflInfo::MetaBytes0xC => {
                util::auto_store_slice(result, 0xC);
                SUCCESS
            }
            VflInfo::Unkn20_1 => {
                util::auto_store_slice(result, 1);
                SUCCESS
            }
            VflInfo::TotalBanks => {
                let dev_ptr = self.device;
                if !dev_ptr.is_null() {
                    let _ = nand::nand_device_get_info(
                        unsafe { &mut *dev_ptr },
                        DeviceInfo::TotalBanksVfl,
                        result,
                    );
                }
                SUCCESS
            }
        }
    }
}

impl VflOps for VflVsvflDevice {
    fn open(&mut self, dev: &mut NandDevice) -> u32 {
        self.open_impl(dev)
    }

    fn close(&mut self) {}

    fn get_device(&mut self) -> *mut NandDevice {
        self.device
    }

    fn get_stats(&mut self, size: &mut u32) -> *mut *mut u8 {
        *size = size_of::<VsvflStats>() as u32;
        self.stats.as_mut() as *mut VsvflStats as *mut *mut u8
    }

    fn read_single_page(
        &mut self,
        page: u32,
        buffer: &mut [u8],
        spare: Option<&mut [u8]>,
        empty_ok: i32,
        refresh: Option<&mut i32>,
        disable_aes: u32,
    ) -> u32 {
        self.read_single_page_impl(page, buffer, spare, empty_ok, refresh, disable_aes)
    }

    fn write_single_page(
        &mut self,
        page: u32,
        buffer: &mut [u8],
        spare: Option<&mut [u8]>,
        scrub: i32,
    ) -> u32 {
        self.write_single_page_impl(page, buffer, spare, scrub)
    }

    fn erase_single_block(&mut self, block: u32, replace_bad_block: i32) -> u32 {
        self.erase_single_block_impl(block, replace_bad_block)
    }

    fn write_context(&mut self, control_block: &mut [u16; 3]) -> u32 {
        self.write_context_impl(control_block)
    }

    fn get_ftl_ctrl_block(&mut self) -> Option<&mut [u16; 3]> {
        self.get_ftl_ctrl_block_impl()
    }

    fn get_info(&mut self, item: VflInfo, result: &mut [u8]) -> u32 {
        self.get_info_impl(item, result)
    }
}

/// Port of `vfl_vsvfl_device_init`.
pub fn vfl_vsvfl_device_init(dev: &mut VflVsvflDevice) {
    dev.current_version = 0;
    dev.contexts.clear();
    dev.device = core::ptr::null_mut();
    dev.bbt = core::array::from_fn(|_| Vec::new());
    dev.page_buffer.clear();
    dev.chip_buffer.clear();
    dev.block_buffer.clear();
    dev.virtual_to_physical = None;
    dev.physical_to_virtual = None;
    dev.stats = Box::new(VsvflStats::default());
    dev.ftl_ctrl_block = [0; 3];
    dev.geometry = VflVsvflGeometry::default();
    if crate::platforms::active_platform() == crate::platforms::Platform::A4
        && !crate::platforms::device_is_ipad_1g()
    {
        dev.geometry.reserved_blocks = 16;
    } else {
        dev.geometry.reserved_blocks = 1;
    }
}

/// Port of `vfl_vsvfl_device_cleanup`.
pub fn vfl_vsvfl_device_cleanup(dev: &mut VflVsvflDevice) {
    let _ = dev;
    *dev = VflVsvflDevice::new();
}

/// Allocate and initialise a VSVFL device as a `VflDevice` wrapper.
pub fn vfl_vsvfl_device_allocate() -> Box<VflDevice> {
    Box::new(VflDevice::with_ops(Box::new(VflVsvflDevice::new())))
}

/// Convenience alias used by callers of the Rust VFL layer.
pub fn allocate() -> Box<VflDevice> {
    vfl_vsvfl_device_allocate()
}
