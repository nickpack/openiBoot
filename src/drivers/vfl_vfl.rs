//! Standard VFL driver (port of `vfl-vfl/vfl.c`).
//!
//! This implementation preserves the on-flash VFL context layout and the
//! original mapping/checksum algorithms.  The actual NAND access is delegated
//! to `nand::NandDevice`, so the driver remains usable regardless of which
//! SoC/NAND backend is registered.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::device::DeviceInfo;
use crate::error::*;
use crate::nand::{self, NandDevice};
use crate::util;
use crate::vfl::{VflDevice, VflInfo, VflOps};
use core::mem::{offset_of, size_of};

/// VFL context as stored in flash (0x800 bytes, packed).
#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct VflVflContext {
    pub usn_inc: u32,                          // 0x000
    pub control_block: [u16; 3],               // 0x004
    pub unk1: [u8; 2],                         // 0x00A
    pub usn_dec: u32,                          // 0x00C
    pub active_context_block: u16,             // 0x010
    pub next_context_page: u16,                // 0x012
    pub unk2: [u8; 2],                         // 0x014
    pub field_16: u16,                         // 0x016
    pub field_18: u16,                         // 0x018
    pub num_reserved_blocks: u16,              // 0x01A
    pub reserved_block_pool_start: u16,        // 0x01C
    pub total_reserved_blocks: u16,            // 0x01E
    pub reserved_block_pool_map: [u16; 820],   // 0x020
    pub bad_block_table: [u8; 282],            // 0x688
    pub vfl_context_block: [u16; 4],           // 0x7A2
    pub remapping_schedule_start: u16,         // 0x7AA
    pub unk3: [u8; 0x4C],                      // 0x7AC
    pub checksum1: u32,                        // 0x7F8
    pub checksum2: u32,                        // 0x7FC
}

impl Default for VflVflContext {
    fn default() -> Self {
        // Zero-initialised context matches the C memset in vfl.c.
        #[repr(C, packed)]
        struct Zero([u8; 0x800]);
        let z = Zero([0u8; 0x800]);
        // SAFETY: both types are packed 0x800-byte blobs with no padding.
        unsafe { core::mem::transmute(z) }
    }
}

const _: () = {
    assert!(size_of::<VflVflContext>() == 0x800);
    assert!(offset_of!(VflVflContext, control_block) == 0x004);
    assert!(offset_of!(VflVflContext, active_context_block) == 0x010);
    assert!(offset_of!(VflVflContext, num_reserved_blocks) == 0x01A);
    assert!(offset_of!(VflVflContext, reserved_block_pool_map) == 0x020);
    assert!(offset_of!(VflVflContext, bad_block_table) == 0x688);
    assert!(offset_of!(VflVflContext, vfl_context_block) == 0x7A2);
    assert!(offset_of!(VflVflContext, remapping_schedule_start) == 0x7AA);
    assert!(offset_of!(VflVflContext, checksum1) == 0x7F8);
    assert!(offset_of!(VflVflContext, checksum2) == 0x7FC);
};

impl VflVflContext {
    pub fn bytes(&self) -> &[u8; 0x800] {
        // SAFETY: the context has no padding and is exactly 0x800 bytes.
        unsafe { &*(self as *const VflVflContext as *const [u8; 0x800]) }
    }

    pub fn bytes_mut(&mut self) -> &mut [u8; 0x800] {
        // SAFETY: the context has no padding and is exactly 0x800 bytes.
        unsafe { &mut *(self as *mut VflVflContext as *mut [u8; 0x800]) }
    }

    pub fn from_bytes(data: &[u8]) -> Self {
        let mut ctx = VflVflContext::default();
        let dst = ctx.bytes_mut();
        let n = dst.len().min(data.len());
        dst[..n].copy_from_slice(&data[..n]);
        ctx
    }

    /// Read a 16-bit entry without creating an unaligned reference.
    pub fn map_entry(&self, index: usize) -> u16 {
        if index >= 820 {
            return 0;
        }
        // SAFETY: bounds checked above; read_unaligned handles packed layout.
        unsafe {
            let base = core::ptr::addr_of!(self.reserved_block_pool_map) as *const u16;
            core::ptr::read_unaligned(base.add(index))
        }
    }

    pub fn set_map_entry(&mut self, index: usize, value: u16) {
        if index >= 820 {
            return;
        }
        // SAFETY: bounds checked above; write_unaligned handles packed layout.
        unsafe {
            let base = core::ptr::addr_of_mut!(self.reserved_block_pool_map) as *mut u16;
            core::ptr::write_unaligned(base.add(index), value);
        }
    }

    pub fn control_block(&self) -> [u16; 3] {
        self.control_block
    }

    pub fn set_control_block(&mut self, cb: [u16; 3]) {
        self.control_block = cb;
    }

    pub fn context_blocks(&self) -> [u16; 4] {
        self.vfl_context_block
    }

    pub fn bad_block_table_byte(&self, index: usize) -> u8 {
        if index >= 282 {
            return 0;
        }
        // SAFETY: bounds checked; byte array field is packed.
        unsafe {
            let base = core::ptr::addr_of!(self.bad_block_table) as *const u8;
            core::ptr::read_unaligned(base.add(index))
        }
    }
}

/// VFL spare metadata (0x0C bytes, packed).
#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Default)]
pub struct VflVflSpareData {
    /// Union storage: either `user { logicalPageNumber, usn }` or
    /// `meta { usnDec, idx, field_6, field_7 }`.
    pub raw: [u8; 8],
    pub type2: u8,
    pub type1: u8,
    pub ecc_mark: u8,
    pub field_b: u8,
}

const _: () = assert!(size_of::<VflVflSpareData>() == 0x0C);

impl VflVflSpareData {
    pub fn from_bytes(data: &[u8]) -> Self {
        let mut spare = VflVflSpareData::default();
        let dst = unsafe {
            core::slice::from_raw_parts_mut(
                &mut spare as *mut VflVflSpareData as *mut u8,
                size_of::<VflVflSpareData>(),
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
pub struct VflVflGeometry {
    pub pages_per_block: u16,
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
}

pub struct VflVflDevice {
    pub current_version: u32,
    pub contexts: Vec<VflVflContext>,
    pub device: *mut NandDevice,
    pub geometry: VflVflGeometry,
    pub bbt: Vec<u8>,
    pub page_buffer: Vec<u32>,
    pub chip_buffer: Vec<u16>,
    ftl_ctrl_block: [u16; 3],
}

// The raw device pointer is an ownership/lifetime contract inherited from the
// C driver (the caller guarantees the NAND device outlives the VFL device).
unsafe impl Send for VflVflDevice {}

impl Default for VflVflDevice {
    fn default() -> Self {
        Self::new()
    }
}

impl VflVflDevice {
    pub fn new() -> Self {
        let mut dev = VflVflDevice {
            current_version: 0,
            contexts: Vec::new(),
            device: core::ptr::null_mut(),
            geometry: VflVflGeometry::default(),
            bbt: Vec::new(),
            page_buffer: Vec::new(),
            chip_buffer: Vec::new(),
            ftl_ctrl_block: [0; 3],
        };
        vfl_vfl_device_init(&mut dev);
        dev
    }

    pub fn reset(&mut self) {
        if let Some(dev) = self.device_mut() {
            let _ = dev;
        }
        *self = Self::new();
    }

    fn device_mut(&mut self) -> Option<&mut NandDevice> {
        if self.device.is_null() {
            None
        } else {
            // SAFETY: caller guarantees the NAND device outlives this VFL.
            Some(unsafe { &mut *self.device })
        }
    }

    fn checksum_for(ctx: &VflVflContext) -> (u32, u32) {
        let mut x = 0u32;
        let mut y = 0u32;
        let base = ctx as *const VflVflContext as *const u8;
        for i in 0..(0x7F8usize / 4) {
            // SAFETY: the context is 0x800 bytes; unaligned reads are safe.
            let word = unsafe { core::ptr::read_unaligned(base.add(i * 4) as *const u32) };
            x = x.wrapping_add(word);
            y ^= word;
        }
        (x.wrapping_add(0xAABBCCDD), y ^ 0xAABBCCDD)
    }

    fn gen_checksum(&mut self, bank: usize) {
        if bank >= self.contexts.len() {
            return;
        }
        let (c1, c2) = Self::checksum_for(&self.contexts[bank]);
        let ctx = &mut self.contexts[bank];
        // SAFETY: fields are u32 inside a packed struct; use unaligned writes.
        unsafe {
            core::ptr::write_unaligned(core::ptr::addr_of_mut!(ctx.checksum1), c1);
            core::ptr::write_unaligned(core::ptr::addr_of_mut!(ctx.checksum2), c2);
        }
    }

    fn check_checksum(&self, bank: usize) -> bool {
        if bank >= self.contexts.len() {
            return false;
        }
        let ctx = &self.contexts[bank];
        let (checksum1, checksum2) = Self::checksum_for(ctx);
        let stored1 = unsafe { core::ptr::read_unaligned(core::ptr::addr_of!(ctx.checksum1)) };
        let stored2 = unsafe { core::ptr::read_unaligned(core::ptr::addr_of!(ctx.checksum2)) };

        // Preserve the original (apparently inverted) quirk.
        if checksum1 == stored1 {
            return true;
        }
        if checksum2 != stored2 {
            return true;
        }
        false
    }

    fn is_good_block(bad_block_table: &[u8], virtual_block: u16) -> bool {
        let index = (virtual_block / 8) as usize;
        let byte = bad_block_table.get(index / 8).copied().unwrap_or(0);
        ((byte >> (7 - (index % 8))) & 0x1) == 0x1
    }

    fn virtual_block_to_physical_block(&self, virtual_bank: u16, virtual_block: u16) -> u16 {
        let bank = virtual_bank as usize;
        if bank >= self.contexts.len() {
            return virtual_block;
        }
        let ctx = &self.contexts[bank];
        let mut bbt = [0u8; 282];
        let src = unsafe {
            core::slice::from_raw_parts(
                core::ptr::addr_of!(ctx.bad_block_table) as *const u8,
                bbt.len(),
            )
        };
        bbt.copy_from_slice(src);
        if Self::is_good_block(&bbt, virtual_block) {
            return virtual_block;
        }

        let num_reserved = ctx.num_reserved_blocks;
        let reserved_start = ctx.reserved_block_pool_start;
        let mut pw_des_pbn: usize = 0;
        while pw_des_pbn < num_reserved as usize {
            if ctx.map_entry(pw_des_pbn) == virtual_block {
                if pw_des_pbn >= self.geometry.blocks_per_ce as usize {
                    util::buffer_printf(
                        "ftl: Destination physical block for remapping is greater than number of blocks per bank!",
                    );
                }
                return reserved_start.wrapping_add(pw_des_pbn as u16);
            }
            pw_des_pbn += 1;
        }
        virtual_block
    }

    fn virtual_page_number_to_virtual_address(
        &self,
        vp_num: u32,
    ) -> (u16, u16, u16) {
        let num_ce = self.geometry.num_ce as u32;
        let pages_per_block = self.geometry.pages_per_block as u32;
        let bank = (vp_num % num_ce) as u16;
        let shifted = vp_num / num_ce;
        let block = (shifted / pages_per_block) as u16;
        let page = (shifted % pages_per_block) as u16;
        (bank, block, page)
    }

    pub fn read_single_page_impl(
        &mut self,
        dw_vpn: u32,
        buffer: &mut [u8],
        mut spare: Option<&mut [u8]>,
        empty_ok: i32,
        refresh_page: Option<&mut i32>,
        _disable_aes: u32,
    ) -> u32 {
        if let Some(r) = refresh_page {
            *r = 0;
        }

        let offset = (self.geometry.pages_per_sublk as u32)
            .wrapping_mul(self.geometry.fs_start_block as u32);
        let vpn = dw_vpn.wrapping_add(offset);
        if vpn >= self.geometry.pages_total.wrapping_mul(self.geometry.pages_per_sublk as u32) {
            util::buffer_printf(&format!("ftl: No such virtual page {}.\r\n", vpn));
            return EINVAL;
        }

        let (virtual_bank, virtual_block, virtual_page) =
            self.virtual_page_number_to_virtual_address(vpn);
        let physical_block = self.virtual_block_to_physical_block(virtual_bank, virtual_block);
        let phys_block = physical_block.wrapping_add(self.geometry.reserved_blocks) as u32;
        let bytes_per_spare = self.geometry.bytes_per_spare as usize;

        let Some(dev) = self.device_mut() else {
            return EINVAL;
        };

        let mut ret = nand::nand_device_read_single_page(
            dev,
            virtual_bank as u32,
            phys_block,
            virtual_page as u32,
            buffer,
            spare.as_deref_mut(),
            0,
        );

        if empty_ok == 0 && ret == ENOENT {
            ret = EIO;
        }

        if ret == EINVAL || ret == EIO {
            ret = nand::nand_device_read_single_page(
                dev,
                virtual_bank as u32,
                phys_block,
                virtual_page as u32,
                buffer,
                spare.as_deref_mut(),
                0,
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
                let n = bytes_per_spare.min(sp.len());
                sp[..n].fill(0xFF);
            }
        }

        ret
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
        let set_u32 = |dev: &mut NandDevice, item: DeviceInfo, val: u32| {
            if let Some(id) = dev.device_id {
                let _ = crate::device::device_set_info(id, item, &val.to_ne_bytes());
            }
        };

        let blocks_per_ce = match load_u16(dev, DeviceInfo::BlocksPerCE) {
            Ok(v) => v,
            Err(e) => return e,
        };
        self.geometry.blocks_per_ce = blocks_per_ce;
        util::buffer_printf(&format!("blocks per ce: 0x{:08x}\r\n", blocks_per_ce));

        let bytes_per_page = match load_u16(dev, DeviceInfo::BytesPerPage) {
            Ok(v) => v,
            Err(e) => return e,
        };
        self.geometry.bytes_per_page = bytes_per_page;
        util::buffer_printf(&format!("bytes per page: 0x{:08x}\r\n", bytes_per_page));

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
            .wrapping_mul(num_ce as u32);
        util::buffer_printf(&format!(
            "pages_total: 0x{:08x}\r\n",
            self.geometry.pages_total
        ));

        self.geometry.pages_per_sublk = self
            .geometry
            .pages_per_block
            .wrapping_mul(self.geometry.num_ce);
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

        set_u32(dev, DeviceInfo::VendorType, 1);
        set_u32(dev, DeviceInfo::BanksPerCEVfl, 0x10001);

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
            "vfl: Opening 0x{:08x}.\r\n",
            nand as *mut NandDevice as usize
        ));

        let num_ce = self.geometry.num_ce as usize;
        self.contexts = vec![VflVflContext::default(); num_ce];
        let bbt_len = util::ceil_divide(self.geometry.blocks_per_ce as u64, 8) as usize;
        self.bbt = vec![0u8; bbt_len];
        self.page_buffer = vec![0u32; self.geometry.pages_per_block as usize];
        self.chip_buffer = vec![0u16; self.geometry.pages_per_block as usize];

        let sig = *b"DEVICEINFOBBT\0\0\0";
        let mut bank: usize = 0;
        while bank < num_ce {
            util::buffer_printf(&format!("vfl: Checking bank {}.\r\n", bank));

            let ret = nand::nand_device_read_special_page(
                nand,
                bank as u32,
                &sig,
                Some(self.bbt.as_mut_slice()),
                bbt_len,
            );
            if failed(ret) {
                util::buffer_printf("vfl: Failed to find DEVICEINFOBBT!\r\n");
                return EIO;
            }

            if bank >= num_ce {
                return EIO;
            }

            // Copy out the pieces of the context we mutate while scanning.
            let mut page_buffer = vec![0u8; self.geometry.bytes_per_page as usize];
            let mut spare_buffer = vec![0u8; self.geometry.bytes_per_spare as usize];

            let reserved_blocks = self.geometry.reserved_blocks as usize;
            let fs_start_block = self.geometry.fs_start_block as usize;
            let mut i = reserved_blocks;
            while i < fs_start_block {
                let bit = self.bbt.get(i / 8).copied().unwrap_or(0);
                if (bit & (1u8 << (i & 7))) == 0 {
                    i += 1;
                    continue;
                }

                if nand::nand_device_read_single_page(
                    nand,
                    bank as u32,
                    i as u32,
                    0,
                    &mut page_buffer,
                    Some(spare_buffer.as_mut_slice()),
                    0,
                ) == 0
                {
                    if page_buffer.len() >= 0x7A2 + 8 {
                        let mut cbs = [0u16; 4];
                        for (k, cb) in cbs.iter_mut().enumerate() {
                            let off = 0x7A2 + k * 2;
                            *cb = u16::from_ne_bytes(
                                page_buffer[off..off + 2].try_into().unwrap(),
                            );
                        }
                        self.contexts[bank].vfl_context_block = cbs;
                    }
                    break;
                }
                i += 1;
            }

            if i == fs_start_block {
                util::buffer_printf("vfl: cannot find readable VFLCxtBlock\r\n");
                return EIO;
            }

            let context_blocks = self.contexts[bank].context_blocks();
            let mut min_usn: u32 = 0xFFFF_FFFF;
            let mut vfl_cxt_idx: usize = 4;
            for idx in 0..4 {
                let block = context_blocks[idx];
                if block == 0xFFFF {
                    continue;
                }
                let read_block = block.wrapping_add(self.geometry.reserved_blocks) as u32;
                if nand::nand_device_read_single_page(
                    nand,
                    bank as u32,
                    read_block,
                    0,
                    &mut page_buffer,
                    Some(spare_buffer.as_mut_slice()),
                    0,
                ) != 0
                {
                    continue;
                }
                if spare_buffer.len() >= 4 {
                    let usn_dec = u32::from_ne_bytes(spare_buffer[0..4].try_into().unwrap());
                    if usn_dec > 0 && usn_dec <= min_usn {
                        min_usn = usn_dec;
                        vfl_cxt_idx = idx;
                    }
                }
            }

            if vfl_cxt_idx == 4 {
                util::buffer_printf("vfl: cannot find readable VFLCxtBlock index in spares\r\n");
                return u32::MAX;
            }

            let pages_per_block = self.geometry.pages_per_block as usize;
            let mut last: usize = 0;
            let mut page: usize = 8;
            while page < pages_per_block {
                let read_block = context_blocks[vfl_cxt_idx]
                    .wrapping_add(self.geometry.reserved_blocks) as u32;
                if nand::nand_device_read_single_page(
                    nand,
                    bank as u32,
                    read_block,
                    page as u32,
                    &mut page_buffer,
                    Some(spare_buffer.as_mut_slice()),
                    0,
                ) != 0
                {
                    break;
                }
                last = page;
                page += 8;
            }

            let read_block = context_blocks[vfl_cxt_idx]
                .wrapping_add(self.geometry.reserved_blocks) as u32;
            if nand::nand_device_read_single_page(
                nand,
                bank as u32,
                read_block,
                last as u32,
                &mut page_buffer,
                Some(spare_buffer.as_mut_slice()),
                0,
            ) != 0
            {
                util::buffer_printf("vfl: cannot find readable VFLCxt\n");
                return u32::MAX;
            }

            self.contexts[bank] = VflVflContext::from_bytes(&page_buffer);

            let usn_inc = self.contexts[bank].usn_inc;
            if usn_inc >= self.current_version {
                self.current_version = usn_inc;
            }

            if !self.check_checksum(bank) {
                util::buffer_printf("vfl: VFLCxt has bad checksum.\r\n");
                return EIO;
            }

            bank += 1;
        }

        // Retrieve the FTL control blocks from the latest VFL across banks.
        let mut cb = [0u16; 3];
        let mut found = false;
        let mut max_version: i32 = 0;
        for ctx in self.contexts.iter() {
            let cur = ctx.usn_inc as i32;
            if max_version <= cur {
                max_version = cur;
                cb = ctx.control_block();
                found = true;
            }
        }
        if !found {
            return EIO;
        }

        for bank in 0..num_ce {
            self.contexts[bank].set_control_block(cb);
            self.gen_checksum(bank);
        }
        self.ftl_ctrl_block = cb;

        util::buffer_printf("vfl: VFL successfully opened!\r\n");
        SUCCESS
    }

    pub fn get_ftl_ctrl_block_impl(&mut self) -> Option<&mut [u16; 3]> {
        if self.contexts.is_empty() {
            return None;
        }
        // Keep the cache in sync with the most up-to-date bank.
        let mut cb = None;
        let mut max_version: i32 = 0;
        for ctx in self.contexts.iter() {
            let cur = ctx.usn_inc as i32;
            if max_version <= cur {
                max_version = cur;
                cb = Some(ctx.control_block());
            }
        }
        if let Some(v) = cb {
            self.ftl_ctrl_block = v;
        }
        Some(&mut self.ftl_ctrl_block)
    }
}

impl VflOps for VflVflDevice {
    fn open(&mut self, dev: &mut NandDevice) -> u32 {
        self.open_impl(dev)
    }

    fn close(&mut self) {}

    fn get_device(&mut self) -> *mut NandDevice {
        self.device
    }

    fn get_stats(&mut self, _size: &mut u32) -> *mut *mut u8 {
        core::ptr::null_mut()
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
        _page: u32,
        _buffer: &mut [u8],
        _spare: Option<&mut [u8]>,
        _scrub: i32,
    ) -> u32 {
        ENOENT
    }

    fn erase_single_block(&mut self, _block: u32, _replace_bad_block: i32) -> u32 {
        ENOENT
    }

    fn write_context(&mut self, _control_block: &mut [u16; 3]) -> u32 {
        ENOENT
    }

    fn get_ftl_ctrl_block(&mut self) -> Option<&mut [u16; 3]> {
        self.get_ftl_ctrl_block_impl()
    }

    fn get_info(&mut self, _item: VflInfo, _result: &mut [u8]) -> u32 {
        ENOENT
    }
}

/// Port of `vfl_vfl_device_init`.
pub fn vfl_vfl_device_init(dev: &mut VflVflDevice) {
    dev.current_version = 0;
    dev.contexts.clear();
    dev.device = core::ptr::null_mut();
    dev.bbt.clear();
    dev.page_buffer.clear();
    dev.chip_buffer.clear();
    dev.ftl_ctrl_block = [0; 3];
    dev.geometry = VflVflGeometry::default();
    if crate::platforms::active_platform() == crate::platforms::Platform::A4 {
        dev.geometry.reserved_blocks = 16;
    } else {
        dev.geometry.reserved_blocks = 1;
    }
}

/// Port of `vfl_vfl_device_cleanup`.
pub fn vfl_vfl_device_cleanup(dev: &mut VflVflDevice) {
    dev.contexts.clear();
    dev.bbt.clear();
    dev.page_buffer.clear();
    dev.chip_buffer.clear();
    *dev = VflVflDevice::new();
}

/// Allocate and initialise a standard VFL device as a `VflDevice` wrapper.
pub fn vfl_vfl_device_allocate() -> Box<VflDevice> {
    Box::new(VflDevice::with_ops(Box::new(VflVflDevice::new())))
}

/// Convenience alias used by callers of the Rust VFL layer.
pub fn allocate() -> Box<VflDevice> {
    vfl_vfl_device_allocate()
}
