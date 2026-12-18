//! Raw file and extent allocation (port of `hfs/rawfile.c`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::hfs::btree::{add_to_b_tree, remove_from_b_tree, search, BTree};
use crate::hfs::catalog::update_catalog;
use crate::hfs::common::*;
use crate::hfs::extents::{extent_record_from_bytes, extent_record_to_bytes};
use crate::hfs::hfsplus::*;
use crate::hfs::utility::hfs_panic;
use crate::hfs::volume::{update_volume, Volume, VolumeInner};

pub struct RawFile {
    pub id: HFSCatalogNodeID,
    pub volume: *mut VolumeInner,
    pub fork_data: *mut HFSPlusForkData,
    pub catalog_record: *mut HFSPlusCatalogRecord,
    pub catalog_file: *mut HFSPlusCatalogFile,
    pub extents: Vec<Extent>,
}

pub struct RawFileIo {
    pub raw: RawFile,
}

impl IoFunc for RawFileIo {
    fn read(&mut self, offset: u64, buf: &mut [u8]) -> bool {
        raw_file_read(&mut self.raw, offset, buf)
    }

    fn write(&mut self, offset: u64, buf: &[u8]) -> bool {
        raw_file_write(&mut self.raw, offset, buf)
    }

    fn as_raw_file(&mut self) -> Option<&mut RawFile> {
        Some(&mut self.raw)
    }

    fn size(&self) -> Option<u64> {
        unsafe { Some((*self.raw.fork_data).logical_size) }
    }
}

pub fn is_block_used(volume: &mut Volume, block: u32) -> bool {
    let Some(io) = volume.allocation_file.as_mut() else {
        return false;
    };
    let mut byte = [0u8; 1];
    if !io.read((block / 8) as u64, &mut byte) {
        return false;
    }
    (byte[0] & (1 << (7 - (block % 8)))) != 0
}

pub fn set_block_used(volume: &mut Volume, block: u32, used: bool) -> bool {
    let Some(io) = volume.allocation_file.as_mut() else {
        return false;
    };
    let offset = (block / 8) as u64;
    let mut byte = [0u8; 1];
    if !io.read(offset, &mut byte) {
        return false;
    }
    if used {
        byte[0] |= 1 << (7 - (block % 8));
    } else {
        byte[0] &= !(1 << (7 - (block % 8)));
    }
    hfs_assert(io.write(offset, &byte), "WRITE");
    true
}

fn is_block_used_ptr(vol_ptr: *mut VolumeInner, block: u32) -> bool {
    let mut vol = Volume { inner: vol_ptr };
    is_block_used(&mut vol, block)
}

fn set_block_used_ptr(vol_ptr: *mut VolumeInner, block: u32, used: bool) -> bool {
    let mut vol = Volume { inner: vol_ptr };
    set_block_used(&mut vol, block, used)
}

fn update_catalog_for_raw(raw: &mut RawFile) {
    let mut vol = Volume { inner: raw.volume };
    if !raw.catalog_record.is_null() {
        let mut record = unsafe { (*raw.catalog_record).clone() };
        update_catalog(&mut vol, &mut record);
    } else if !raw.catalog_file.is_null() {
        let mut record = HFSPlusCatalogRecord::File(unsafe { (*raw.catalog_file).clone() });
        update_catalog(&mut vol, &mut record);
    }
}

pub fn read_extents(raw: &mut RawFile) -> bool {
    let fork = unsafe { *raw.fork_data };
    let mut blocks_left = fork.total_blocks;
    let mut current_extent = 0usize;
    let mut current_block = 0u32;
    let mut descriptor = fork.extents;
    let mut last_extent: Option<Extent> = None;
    raw.extents.clear();

    while blocks_left > 0 {
        if current_extent == 8 {
            let tree_ptr = match unsafe { (*raw.volume).extents_tree } {
                Some(p) => p,
                None => {
                    hfs_panic("no extents overflow file loaded yet!");
                }
            };
            let key = BTreeKey::Extent(HFSPlusExtentKey {
                key_length: 10,
                fork_type: 0,
                pad: 0,
                file_id: raw.id,
                start_block: current_block,
            });
            let result = search(unsafe { &mut *tree_ptr }, &key);
            if !result.exact {
                hfs_panic("inconsistent extents information!");
            }
            match result.record {
                Some(BTreeRecord::Extents(ext)) => descriptor = ext,
                _ => {
                    hfs_panic("inconsistent extents information!");
                }
            }
            current_extent = 0;
            continue;
        }

        let d = descriptor[current_extent];
        if d.block_count == 0 {
            hfs_panic("inconsistent extents information!");
        }
        let extent = Extent {
            start_block: d.start_block,
            block_count: d.block_count,
        };
        current_block = current_block.wrapping_add(d.block_count);
        blocks_left = blocks_left.saturating_sub(d.block_count);
        current_extent += 1;
        match last_extent.as_mut() {
            None => {
                raw.extents.push(extent);
                last_extent = Some(extent);
            }
            Some(_) => {
                raw.extents.push(extent);
                last_extent = Some(extent);
            }
        }
    }

    true
}

pub fn remove_extents(raw: &mut RawFile) -> bool {
    let fork = unsafe { *raw.fork_data };
    let mut blocks_left = fork.total_blocks;
    let mut current_extent = 0usize;
    let mut current_block = 0u32;
    let mut descriptor = fork.extents;

    while blocks_left > 0 {
        if current_extent == 8 {
            let tree_ptr = match unsafe { (*raw.volume).extents_tree } {
                Some(p) => p,
                None => {
                    hfs_panic("no extents overflow file loaded yet!");
                }
            };
            let key = BTreeKey::Extent(HFSPlusExtentKey {
                key_length: 10,
                fork_type: 0,
                pad: 0,
                file_id: raw.id,
                start_block: current_block,
            });
            let tree = unsafe { &mut *tree_ptr };
            let result = search(tree, &key);
            if !result.exact {
                hfs_panic("inconsistent extents information!");
            }
            match result.record {
                Some(BTreeRecord::Extents(ext)) => descriptor = ext,
                _ => {
                    hfs_panic("inconsistent extents information!");
                }
            }
            remove_from_b_tree(tree, &key);
            current_extent = 0;
            continue;
        }

        let d = descriptor[current_extent];
        if d.block_count == 0 {
            hfs_panic("inconsistent extents information!");
        }
        current_block = current_block.wrapping_add(d.block_count);
        blocks_left = blocks_left.saturating_sub(d.block_count);
        current_extent += 1;
    }

    true
}

pub fn write_extents(raw: &mut RawFile) -> bool {
    remove_extents(raw);

    let all_extents: Vec<Extent> = raw.extents.clone();
    let fork = unsafe { &mut *raw.fork_data };
    fork.extents = [HFSPlusExtentDescriptor::default(); 8];
    let first_count = all_extents.len().min(8);
    for i in 0..first_count {
        fork.extents[i].start_block = all_extents[i].start_block;
        fork.extents[i].block_count = all_extents[i].block_count;
    }

    if all_extents.len() > 8 {
        let tree_ptr = match unsafe { (*raw.volume).extents_tree } {
            Some(p) => p,
            None => {
                hfs_panic("no extents overflow file loaded yet!");
            }
        };
        let tree = unsafe { &mut *tree_ptr };
        let mut idx = 8usize;
        while idx < all_extents.len() {
            let mut descriptor = [HFSPlusExtentDescriptor::default(); 8];
            let mut count = 0usize;
            while count < 8 && idx < all_extents.len() {
                descriptor[count].start_block = all_extents[idx].start_block;
                descriptor[count].block_count = all_extents[idx].block_count;
                idx += 1;
                count += 1;
            }
            let key = BTreeKey::Extent(HFSPlusExtentKey {
                key_length: 10,
                fork_type: 0,
                pad: 0,
                file_id: raw.id,
                start_block: descriptor[0].start_block,
            });
            let bytes = extent_record_to_bytes(&descriptor);
            add_to_b_tree(tree, &key, 64, &bytes);
        }
    }

    true
}

pub fn allocate(raw: &mut RawFile, size: u64) -> bool {
    let vol_ptr = raw.volume;
    let header_ptr = unsafe { (*vol_ptr).volume_header };
    let block_size = unsafe { (*header_ptr).block_size };
    if block_size == 0 {
        return false;
    }

    let blocks_needed_u64 = size / block_size as u64
        + if size % block_size as u64 == 0 { 0 } else { 1 };
    if blocks_needed_u64 > u32::MAX as u64 {
        return false;
    }
    let blocks_needed = blocks_needed_u64 as u32;
    let total_blocks = unsafe { (*raw.fork_data).total_blocks };

    if blocks_needed > total_blocks {
        let mut blocks_to_allocate = blocks_needed - total_blocks;
        let free_blocks = unsafe { (*header_ptr).free_blocks };
        if blocks_to_allocate > free_blocks {
            return false;
        }

        let mut cur_block: u32;
        if raw.extents.is_empty() {
            raw.extents.push(Extent {
                start_block: 0,
                block_count: 0,
            });
            cur_block = unsafe { (*header_ptr).next_allocation };
        } else {
            let last = raw.extents.last().unwrap();
            cur_block = last.start_block.wrapping_add(last.block_count);
        }

        let zeros = vec![0u8; block_size as usize];
        while blocks_to_allocate > 0 {
            if is_block_used_ptr(vol_ptr, cur_block) {
                if raw
                    .extents
                    .last()
                    .map(|e| e.block_count)
                    .unwrap_or(0)
                    > 0
                {
                    raw.extents.push(Extent {
                        start_block: 0,
                        block_count: 0,
                    });
                }
                cur_block = unsafe { (*header_ptr).next_allocation };
                let next = unsafe { (*header_ptr).next_allocation }.wrapping_add(1);
                let total = unsafe { (*header_ptr).total_blocks };
                unsafe {
                    (*header_ptr).next_allocation = if next >= total { 0 } else { next };
                }
            } else {
                {
                    let last = raw.extents.last_mut().unwrap();
                    if last.block_count == 0 {
                        last.start_block = cur_block;
                    }
                }

                // Zero out the newly allocated block on the backing image.
                let offset = cur_block as u64 * block_size as u64;
                let mut vol = Volume { inner: vol_ptr };
                let ok = vol.image.write(offset, &zeros);
                hfs_assert(ok, "WRITE");

                set_block_used_ptr(vol_ptr, cur_block, true);
                unsafe {
                    (*header_ptr).free_blocks = (*header_ptr).free_blocks.wrapping_sub(1);
                }
                blocks_to_allocate -= 1;
                cur_block = cur_block.wrapping_add(1);
                {
                    let last = raw.extents.last_mut().unwrap();
                    last.block_count = last.block_count.wrapping_add(1);
                }

                let total = unsafe { (*header_ptr).total_blocks };
                if cur_block >= total {
                    cur_block = unsafe { (*header_ptr).next_allocation };
                }
            }
        }
    } else if blocks_needed < total_blocks {
        let old_extents = core::mem::take(&mut raw.extents);
        let mut keep = blocks_needed;
        let mut new_extents: Vec<Extent> = Vec::new();
        let mut iter = old_extents.into_iter();

        while keep > 0 {
            let Some(ext) = iter.next() else {
                break;
            };
            if ext.block_count == 0 {
                continue;
            }
            if keep >= ext.block_count {
                keep -= ext.block_count;
                new_extents.push(ext);
            } else {
                let keep_in_extent = keep;
                let free_start = ext.start_block.wrapping_add(keep_in_extent);
                let free_end = ext.start_block.wrapping_add(ext.block_count);
                let mut cur = free_start;
                while cur != free_end {
                    set_block_used_ptr(vol_ptr, cur, false);
                    unsafe {
                        (*header_ptr).free_blocks =
                            (*header_ptr).free_blocks.wrapping_add(1);
                    }
                    cur = cur.wrapping_add(1);
                }
                new_extents.push(Extent {
                    start_block: ext.start_block,
                    block_count: keep_in_extent,
                });
                keep = 0;
            }
        }

        for ext in iter {
            let mut cur = ext.start_block;
            let end = ext.start_block.wrapping_add(ext.block_count);
            while cur != end {
                set_block_used_ptr(vol_ptr, cur, false);
                unsafe {
                    (*header_ptr).free_blocks = (*header_ptr).free_blocks.wrapping_add(1);
                }
                cur = cur.wrapping_add(1);
            }
        }

        raw.extents = new_extents;
    }

    write_extents(raw);

    unsafe {
        (*raw.fork_data).logical_size = size;
        (*raw.fork_data).total_blocks = blocks_needed;
    }

    {
        let mut vol = Volume { inner: vol_ptr };
        update_volume(&mut vol);
    }
    update_catalog_for_raw(raw);

    true
}

fn raw_file_read(raw: &mut RawFile, location: u64, buffer: &mut [u8]) -> bool {
    if raw.extents.is_empty() {
        return false;
    }
    if buffer.is_empty() {
        return true;
    }
    let vol_ptr = raw.volume;
    let block_size = unsafe { (*vol_ptr).volume_header.as_ref().map(|h| h.block_size).unwrap_or(0) };
    if block_size == 0 {
        return false;
    }
    let block_size = block_size as u64;

    let mut off = location;
    let mut remaining = buffer.len();
    let mut out = 0usize;

    for ext in raw.extents.iter() {
        let ext_len = ext.block_count as u64 * block_size;
        if ext_len == 0 {
            continue;
        }
        if off >= ext_len {
            off -= ext_len;
            continue;
        }
        while remaining > 0 {
            let possible = (ext_len - off) as usize;
            let take = remaining.min(possible);
            let disk_off = ext.start_block as u64 * block_size + off;
            let vol = unsafe { &mut *vol_ptr };
            let ok = vol.image.read(disk_off, &mut buffer[out..out + take]);
            hfs_assert(ok, "READ");
            if !ok {
                return false;
            }
            remaining -= take;
            out += take;
            off += take as u64;
            if off >= ext_len {
                break;
            }
        }
        if remaining == 0 {
            return true;
        }
        off = 0;
    }

    remaining == 0
}

fn raw_file_write(raw: &mut RawFile, location: u64, buffer: &[u8]) -> bool {
    let logical_size = unsafe { (*raw.fork_data).logical_size };
    let end = location.saturating_add(buffer.len() as u64);
    if logical_size < end {
        if !allocate(raw, end) {
            return false;
        }
    }
    if buffer.is_empty() {
        return true;
    }
    if raw.extents.is_empty() {
        return false;
    }

    let vol_ptr = raw.volume;
    let block_size = unsafe { (*vol_ptr).volume_header.as_ref().map(|h| h.block_size).unwrap_or(0) };
    if block_size == 0 {
        return false;
    }
    let block_size = block_size as u64;

    let mut off = location;
    let mut remaining = buffer.len();
    let mut input = 0usize;

    for ext in raw.extents.iter() {
        let ext_len = ext.block_count as u64 * block_size;
        if ext_len == 0 {
            continue;
        }
        if off >= ext_len {
            off -= ext_len;
            continue;
        }
        while remaining > 0 {
            let possible = (ext_len - off) as usize;
            let take = remaining.min(possible);
            let disk_off = ext.start_block as u64 * block_size + off;
            let vol = unsafe { &mut *vol_ptr };
            let ok = vol.image.write(disk_off, &buffer[input..input + take]);
            hfs_assert(ok, "WRITE");
            if !ok {
                return false;
            }
            remaining -= take;
            input += take;
            off += take as u64;
            if off >= ext_len {
                break;
            }
        }
        if remaining == 0 {
            return true;
        }
        off = 0;
    }

    remaining == 0
}

pub fn open_raw_file_raw(
    id: HFSCatalogNodeID,
    fork_data: *mut HFSPlusForkData,
    catalog_record: *mut HFSPlusCatalogRecord,
    catalog_file: *mut HFSPlusCatalogFile,
    volume: *mut VolumeInner,
) -> Option<Box<dyn IoFunc>> {
    let mut raw = RawFile {
        id,
        volume,
        fork_data,
        catalog_record,
        catalog_file,
        extents: Vec::new(),
    };
    if !read_extents(&mut raw) {
        return None;
    }
    Some(Box::new(RawFileIo { raw }))
}

pub fn open_raw_file(
    id: HFSCatalogNodeID,
    fork_data: &mut HFSPlusForkData,
    catalog_record: Option<&mut HFSPlusCatalogRecord>,
    volume: &mut Volume,
) -> Option<Box<dyn IoFunc>> {
    let fork_ptr = fork_data as *mut HFSPlusForkData;
    let record_ptr = match catalog_record {
        Some(record) => record as *mut HFSPlusCatalogRecord,
        None => core::ptr::null_mut(),
    };
    open_raw_file_raw(
        id,
        fork_ptr,
        record_ptr,
        core::ptr::null_mut(),
        volume.inner_ptr(),
    )
}

pub fn open_raw_file_for_file(
    file: &mut HFSPlusCatalogFile,
    volume: &mut Volume,
) -> Option<Box<dyn IoFunc>> {
    let id = file.file_id;
    let fork_ptr = &mut file.data_fork as *mut HFSPlusForkData;
    let file_ptr = file as *mut HFSPlusCatalogFile;
    open_raw_file_raw(
        id,
        fork_ptr,
        core::ptr::null_mut(),
        file_ptr,
        volume.inner_ptr(),
    )
}

pub fn open_raw_file_for_resource(
    file: &mut HFSPlusCatalogFile,
    volume: &mut Volume,
) -> Option<Box<dyn IoFunc>> {
    let id = file.file_id;
    let fork_ptr = &mut file.resource_fork as *mut HFSPlusForkData;
    let file_ptr = file as *mut HFSPlusCatalogFile;
    open_raw_file_raw(
        id,
        fork_ptr,
        core::ptr::null_mut(),
        file_ptr,
        volume.inner_ptr(),
    )
}

// Keep helper imports available for other modules that poke at extents.
#[allow(dead_code)]
fn _unused(record: &HFSPlusExtentRecord, tree: &BTree) {
    let _ = extent_record_from_bytes(&extent_record_to_bytes(record));
    let _ = tree.header_rec.tree_depth;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hfs::common::test_support::MemIo;
    use crate::hfs::volume::{test_volume, volume_header_from_bytes};
    use core::cell::RefCell;
    use crate::alloc::rc::Rc;

    fn test_volume_with_bitmap(
        block_size: u32,
        total_blocks: u32,
        free_blocks: u32,
        next_allocation: u32,
        bitmap: Vec<u8>,
    ) -> (Volume, Rc<RefCell<Vec<u8>>>, Rc<RefCell<Vec<u8>>>) {
        let image_len = (block_size as usize) * (total_blocks as usize).max(1);
        let image = MemIo::new(image_len);
        let image_data = image.data.clone();
        let mut header = HFSPlusVolumeHeader::default();
        header.signature = 0x482B;
        header.version = 4;
        header.block_size = block_size;
        header.total_blocks = total_blocks;
        header.free_blocks = free_blocks;
        header.next_allocation = next_allocation;
        let mut vol = test_volume(Box::new(image), header);
        let bitmap_data = Rc::new(RefCell::new(bitmap));
        vol.allocation_file = Some(Box::new(MemIo::from_shared(bitmap_data.clone())));
        (vol, image_data, bitmap_data)
    }

    #[test]
    fn allocate_write_read_shrink_with_hole() {
        let block_size = 512u32;
        let total_blocks = 16u32;
        // Block 4 and block 6 are already used (bits 3 and 1 in byte 0).
        let bitmap = vec![0x0A, 0x00];
        let (mut vol, image, bitmap) =
            test_volume_with_bitmap(block_size, total_blocks, 14, 4, bitmap);

        let mut fork = HFSPlusForkData::default();
        {
            let mut io = open_raw_file(5, &mut fork, None, &mut vol).unwrap();
            {
                let raw = io.as_raw_file().unwrap();
                assert!(allocate(raw, block_size as u64 * 3));
                assert_eq!(raw.extents.len(), 2);
                assert_eq!(raw.extents[0].start_block, 5);
                assert_eq!(raw.extents[0].block_count, 1);
                assert_eq!(raw.extents[1].start_block, 7);
                assert_eq!(raw.extents[1].block_count, 2);
            }
            assert_eq!(fork.logical_size, block_size as u64 * 3);
            assert_eq!(fork.total_blocks, 3);

            // Bitmap now marks blocks 4,5,6,7 and 8 used.
            assert_eq!(&bitmap.borrow()[..2], &[0x0F, 0x80]);
            assert_eq!(unsafe { (*vol.volume_header).free_blocks }, 11);

            let data: Vec<u8> = (0..(block_size as usize * 3))
                .map(|i| (i % 251) as u8)
                .collect();
            assert!(io.write(0, &data));
            // The two extents are physically discontiguous (5, then 7..8).
            assert_eq!(&image.borrow()[5 * 512..6 * 512], &data[..512]);
            assert_eq!(&image.borrow()[7 * 512..9 * 512], &data[512..]);

            let mut read_back = vec![0u8; data.len()];
            assert!(io.read(0, &mut read_back));
            assert_eq!(read_back, data);

            // Shrink to exactly the first two blocks: keep extent {5,1} and
            // the first block of {7,2}, freeing block 8.
            {
                let raw = io.as_raw_file().unwrap();
                assert!(allocate(raw, block_size as u64 * 2));
                assert_eq!(raw.extents.len(), 2);
                assert_eq!(raw.extents[1].start_block, 7);
                assert_eq!(raw.extents[1].block_count, 1);
            }
            assert_eq!(fork.logical_size, block_size as u64 * 2);
            assert_eq!(fork.total_blocks, 2);
            assert_eq!(&bitmap.borrow()[..2], &[0x0F, 0x00]);
            assert_eq!(unsafe { (*vol.volume_header).free_blocks }, 12);

            let mut shrunk = vec![0u8; block_size as usize * 2];
            assert!(io.read(0, &mut shrunk));
            assert_eq!(&shrunk[..], &data[..block_size as usize * 2]);
        }

        crate::hfs::volume::close_volume(vol);

        // update_volume wrote both the primary (1024) and alternate headers.
        let mut raw_io = MemIo::from_shared(image.clone());
        let mut hb = [0u8; 512];
        assert!(raw_io.read(1024, &mut hb));
        let primary_header = volume_header_from_bytes(&hb).unwrap();
        assert_eq!(primary_header.total_blocks, total_blocks);
        assert_eq!(primary_header.block_size, block_size);
        assert_eq!(primary_header.free_blocks, 12);
        let backup_offset = total_blocks as usize * block_size as usize - 1024;
        let mut backup_hb = [0u8; 512];
        assert!(raw_io.read(backup_offset as u64, &mut backup_hb));
        assert_eq!(backup_hb, hb);
    }

    #[test]
    fn read_extents_merges_nothing_and_returns_false_when_empty() {
        let mut raw = RawFile {
            id: 1,
            volume: core::ptr::null_mut(),
            fork_data: core::ptr::null_mut(),
            catalog_record: core::ptr::null_mut(),
            catalog_file: core::ptr::null_mut(),
            extents: Vec::new(),
        };
        let mut fork = HFSPlusForkData::default();
        fork.total_blocks = 0;
        raw.fork_data = &mut fork as *mut HFSPlusForkData;
        assert!(read_extents(&mut raw));
        assert!(raw.extents.is_empty());
        let mut buf = [0u8; 4];
        assert!(!raw_file_read(&mut raw, 0, &mut buf));
    }
}
