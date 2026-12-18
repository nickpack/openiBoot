//! HFS+ volume handling (port of `hfs/volume.c`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use core::ops::{Deref, DerefMut};

use crate::hfs::btree::BTree;
use crate::hfs::catalog::{get_metadata_directory_id, open_catalog_tree};
use crate::hfs::common::*;
use crate::hfs::extents::{extent_record_from_bytes, extent_record_to_bytes, open_extents_tree};
use crate::hfs::hfsplus::*;
use crate::hfs::rawfile::{open_raw_file_raw, RawFile};
use crate::hfs::xattr::open_attributes_tree;

pub fn flip_extent_descriptor(d: &mut HFSPlusExtentDescriptor) {
    d.start_block = swap_u32(d.start_block);
    d.block_count = swap_u32(d.block_count);
}

pub fn flip_fork_data(fork_data: &mut HFSPlusForkData) {
    fork_data.logical_size = swap_u64(fork_data.logical_size);
    fork_data.clump_size = swap_u32(fork_data.clump_size);
    fork_data.total_blocks = swap_u32(fork_data.total_blocks);
    for d in fork_data.extents.iter_mut() {
        flip_extent_descriptor(d);
    }
}

pub fn fork_data_from_bytes(b: &[u8]) -> HFSPlusForkData {
    let mut f = HFSPlusForkData::default();
    if b.len() < 80 {
        return f;
    }
    f.logical_size = be_u64(&b[0..8]);
    f.clump_size = be_u32(&b[8..12]);
    f.total_blocks = be_u32(&b[12..16]);
    f.extents = extent_record_from_bytes(&b[16..80]);
    f
}

pub fn fork_data_to_bytes(f: &HFSPlusForkData) -> [u8; 80] {
    let mut b = [0u8; 80];
    put_be_u64(&mut b[0..8], f.logical_size);
    put_be_u32(&mut b[8..12], f.clump_size);
    put_be_u32(&mut b[12..16], f.total_blocks);
    b[16..80].copy_from_slice(&extent_record_to_bytes(&f.extents));
    b
}

pub fn volume_header_from_bytes(b: &[u8]) -> Option<HFSPlusVolumeHeader> {
    if b.len() < 512 {
        return None;
    }
    let mut h = HFSPlusVolumeHeader::default();
    h.signature = be_u16(&b[0..2]);
    h.version = be_u16(&b[2..4]);
    h.attributes = be_u32(&b[4..8]);
    h.last_mounted_version = be_u32(&b[8..12]);
    h.journal_info_block = be_u32(&b[12..16]);
    h.create_date = be_u32(&b[16..20]);
    h.modify_date = be_u32(&b[20..24]);
    h.backup_date = be_u32(&b[24..28]);
    h.checked_date = be_u32(&b[28..32]);
    h.file_count = be_u32(&b[32..36]);
    h.folder_count = be_u32(&b[36..40]);
    h.block_size = be_u32(&b[40..44]);
    h.total_blocks = be_u32(&b[44..48]);
    h.free_blocks = be_u32(&b[48..52]);
    h.next_allocation = be_u32(&b[52..56]);
    h.rsrc_clump_size = be_u32(&b[56..60]);
    h.data_clump_size = be_u32(&b[60..64]);
    h.next_catalog_id = be_u32(&b[64..68]);
    h.write_count = be_u32(&b[68..72]);
    h.encodings_bitmap = be_u64(&b[72..80]);
    for i in 0..8 {
        h.finder_info[i] = be_u32(&b[80 + i * 4..84 + i * 4]);
    }
    h.allocation_file = fork_data_from_bytes(&b[112..192]);
    h.extents_file = fork_data_from_bytes(&b[192..272]);
    h.catalog_file = fork_data_from_bytes(&b[272..352]);
    h.attributes_file = fork_data_from_bytes(&b[352..432]);
    h.startup_file = fork_data_from_bytes(&b[432..512]);
    Some(h)
}

pub fn volume_header_to_bytes(h: &HFSPlusVolumeHeader) -> [u8; 512] {
    let mut b = [0u8; 512];
    put_be_u16(&mut b[0..2], h.signature);
    put_be_u16(&mut b[2..4], h.version);
    put_be_u32(&mut b[4..8], h.attributes);
    put_be_u32(&mut b[8..12], h.last_mounted_version);
    put_be_u32(&mut b[12..16], h.journal_info_block);
    put_be_u32(&mut b[16..20], h.create_date);
    put_be_u32(&mut b[20..24], h.modify_date);
    put_be_u32(&mut b[24..28], h.backup_date);
    put_be_u32(&mut b[28..32], h.checked_date);
    put_be_u32(&mut b[32..36], h.file_count);
    put_be_u32(&mut b[36..40], h.folder_count);
    put_be_u32(&mut b[40..44], h.block_size);
    put_be_u32(&mut b[44..48], h.total_blocks);
    put_be_u32(&mut b[48..52], h.free_blocks);
    put_be_u32(&mut b[52..56], h.next_allocation);
    put_be_u32(&mut b[56..60], h.rsrc_clump_size);
    put_be_u32(&mut b[60..64], h.data_clump_size);
    put_be_u32(&mut b[64..68], h.next_catalog_id);
    put_be_u32(&mut b[68..72], h.write_count);
    put_be_u64(&mut b[72..80], h.encodings_bitmap);
    for i in 0..8 {
        put_be_u32(&mut b[80 + i * 4..84 + i * 4], h.finder_info[i]);
    }
    b[112..192].copy_from_slice(&fork_data_to_bytes(&h.allocation_file));
    b[192..272].copy_from_slice(&fork_data_to_bytes(&h.extents_file));
    b[272..352].copy_from_slice(&fork_data_to_bytes(&h.catalog_file));
    b[352..432].copy_from_slice(&fork_data_to_bytes(&h.attributes_file));
    b[432..512].copy_from_slice(&fork_data_to_bytes(&h.startup_file));
    b
}

fn read_volume_header(io: &mut dyn IoFunc, offset: u64) -> Option<HFSPlusVolumeHeader> {
    let mut b = [0u8; 512];
    if !io.read(offset, &mut b) {
        return None;
    }
    volume_header_from_bytes(&b)
}

fn write_volume_header(
    io: &mut dyn IoFunc,
    volume_header: &HFSPlusVolumeHeader,
    offset: u64,
) -> bool {
    let b = volume_header_to_bytes(volume_header);
    io.write(offset, &b)
}

/// Heap-allocated volume state. `Volume` itself is a copyable handle to this
/// allocation so raw-file objects can safely keep a stable pointer.
pub struct VolumeInner {
    pub image: Box<dyn IoFunc>,
    pub volume_header: *mut HFSPlusVolumeHeader,
    _header_owner: Box<HFSPlusVolumeHeader>,
    pub extents_tree: Option<*mut BTree>,
    pub catalog_tree: Option<*mut BTree>,
    pub attr_tree: Option<*mut BTree>,
    pub allocation_file: Option<Box<dyn IoFunc>>,
    pub metadata_dir: HFSCatalogNodeID,
}

#[derive(Clone, Copy)]
pub struct Volume {
    pub inner: *mut VolumeInner,
}

impl Volume {
    pub fn from_inner(inner: VolumeInner) -> Volume {
        Volume {
            inner: Box::into_raw(Box::new(inner)),
        }
    }

    pub fn inner_ref(&self) -> &VolumeInner {
        unsafe { &*self.inner }
    }

    pub fn inner_mut(&mut self) -> &mut VolumeInner {
        unsafe { &mut *self.inner }
    }

    pub fn inner_ptr(&self) -> *mut VolumeInner {
        self.inner
    }
}

impl Deref for Volume {
    type Target = VolumeInner;

    fn deref(&self) -> &VolumeInner {
        self.inner_ref()
    }
}

impl DerefMut for Volume {
    fn deref_mut(&mut self) -> &mut VolumeInner {
        self.inner_mut()
    }
}

#[cfg(test)]
pub(crate) fn test_volume(image: Box<dyn IoFunc>, header: HFSPlusVolumeHeader) -> Volume {
    let owner = Box::new(header);
    let ptr = (&*owner as *const HFSPlusVolumeHeader) as *mut HFSPlusVolumeHeader;
    Volume::from_inner(VolumeInner {
        image,
        volume_header: ptr,
        _header_owner: owner,
        extents_tree: None,
        catalog_tree: None,
        attr_tree: None,
        allocation_file: None,
        metadata_dir: 0,
    })
}

pub fn volume_raw_file(volume: &mut Volume) -> Option<&mut RawFile> {
    volume
        .allocation_file
        .as_mut()
        .and_then(|io| io.as_raw_file())
}

pub fn update_volume(volume: &mut Volume) -> bool {
    let header = unsafe { *volume.volume_header };
    let backup_offset = (header.total_blocks as u64)
        .saturating_mul(header.block_size as u64)
        .saturating_sub(1024);
    let backup_ok = write_volume_header(volume.image.as_mut(), &header, backup_offset);
    hfs_assert(backup_ok, "writeVolumeHeader");
    write_volume_header(volume.image.as_mut(), &header, 1024)
}

pub fn open_volume(io: Box<dyn IoFunc>) -> Option<Volume> {
    let mut image = io;
    let header = read_volume_header(image.as_mut(), 1024)?;
    let header_owner = Box::new(header);
    let header_ptr = &*header_owner as *const HFSPlusVolumeHeader as *mut HFSPlusVolumeHeader;

    let volume = Volume::from_inner(VolumeInner {
        image,
        volume_header: header_ptr,
        _header_owner: header_owner,
        extents_tree: None,
        catalog_tree: None,
        attr_tree: None,
        allocation_file: None,
        metadata_dir: 0,
    });

    let opened = (|| -> Option<()> {
        let vol_ptr = volume.inner;

        // Extents overflow tree.
        let fork_ptr =
            unsafe { &mut (*header_ptr).extents_file as *mut HFSPlusForkData };
        let file = open_raw_file_raw(kHFS_EXTENTS_FILE_ID, fork_ptr, core::ptr::null_mut(), core::ptr::null_mut(), vol_ptr)?;
        let tree = open_extents_tree(file)?;
        unsafe {
            (*vol_ptr).extents_tree = Some(Box::into_raw(Box::new(tree)));
        }

        // Catalog tree.
        let fork_ptr =
            unsafe { &mut (*header_ptr).catalog_file as *mut HFSPlusForkData };
        let file = open_raw_file_raw(kHFS_CATALOG_FILE_ID, fork_ptr, core::ptr::null_mut(), core::ptr::null_mut(), vol_ptr)?;
        let tree = open_catalog_tree(file)?;
        unsafe {
            (*vol_ptr).catalog_tree = Some(Box::into_raw(Box::new(tree)));
        }

        // Allocation bitmap file.
        let fork_ptr =
            unsafe { &mut (*header_ptr).allocation_file as *mut HFSPlusForkData };
        let alloc = open_raw_file_raw(kHFS_ALLOCATION_FILE_ID, fork_ptr, core::ptr::null_mut(), core::ptr::null_mut(), vol_ptr)?;
        unsafe {
            (*vol_ptr).allocation_file = Some(alloc);
        }

        // Attributes tree (optional: absent on plain HFS+ volumes).
        let fork_ptr =
            unsafe { &mut (*header_ptr).attributes_file as *mut HFSPlusForkData };
        if let Some(file) = open_raw_file_raw(
            kHFS_ATTRIBUTES_FILE_ID,
            fork_ptr,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            vol_ptr,
        ) {
            match open_attributes_tree(file) {
                Some(tree) => unsafe {
                    (*vol_ptr).attr_tree = Some(Box::into_raw(Box::new(tree)));
                },
                None => {}
            }
        }

        let mut vol_mut = volume;
        let md = get_metadata_directory_id(&mut vol_mut);
        unsafe {
            (*vol_ptr).metadata_dir = md;
        }
        Some(())
    })();

    if opened.is_none() {
        close_volume(volume);
        return None;
    }

    Some(volume)
}

pub fn close_volume(volume: Volume) {
    if volume.inner.is_null() {
        return;
    }
    let mut inner = unsafe { Box::from_raw(volume.inner) };

    if let Some(ptr) = inner.attr_tree.take() {
        unsafe {
            drop(Box::from_raw(ptr));
        }
    }
    if let Some(file) = inner.allocation_file.take() {
        drop(file);
    }
    if let Some(ptr) = inner.catalog_tree.take() {
        unsafe {
            drop(Box::from_raw(ptr));
        }
    }
    if let Some(ptr) = inner.extents_tree.take() {
        unsafe {
            drop(Box::from_raw(ptr));
        }
    }
    drop(inner);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_header_roundtrip() {
        let mut h = HFSPlusVolumeHeader::default();
        h.signature = 0x482B;
        h.version = 4;
        h.block_size = 4096;
        h.total_blocks = 12345;
        h.free_blocks = 678;
        h.next_catalog_id = 42;
        h.encodings_bitmap = 0x1122334455667788;
        h.allocation_file.logical_size = 0x123456789abcdef0;
        h.allocation_file.extents[0].start_block = 7;
        h.allocation_file.extents[0].block_count = 9;
        let bytes = volume_header_to_bytes(&h);
        let parsed = volume_header_from_bytes(&bytes).unwrap();
        assert_eq!(parsed.signature, 0x482B);
        assert_eq!(parsed.version, 4);
        assert_eq!(parsed.block_size, 4096);
        assert_eq!(parsed.total_blocks, 12345);
        assert_eq!(parsed.free_blocks, 678);
        assert_eq!(parsed.next_catalog_id, 42);
        assert_eq!(parsed.encodings_bitmap, 0x1122334455667788);
        assert_eq!(parsed.allocation_file.logical_size, 0x123456789abcdef0);
        assert_eq!(parsed.allocation_file.extents[0].start_block, 7);
        assert_eq!(parsed.allocation_file.extents[0].block_count, 9);
    }
}
