//! Extents overflow B-tree (port of `hfs/extents.c`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::hfs::btree::{add_to_b_tree, open_b_tree, remove_from_b_tree, BTree};
use crate::hfs::common::*;
use crate::hfs::hfsplus::*;
use crate::hfs::utility::print_unicode;

pub fn flip_extent_record(extent_record: &mut HFSPlusExtentRecord) {
    for d in extent_record.iter_mut() {
        d.start_block = swap_u32(d.start_block);
        d.block_count = swap_u32(d.block_count);
    }
}

pub fn extent_descriptor_to_bytes(d: &HFSPlusExtentDescriptor) -> [u8; 8] {
    let mut b = [0u8; 8];
    put_be_u32(&mut b[0..4], d.start_block);
    put_be_u32(&mut b[4..8], d.block_count);
    b
}

pub fn extent_descriptor_from_bytes(b: &[u8]) -> HFSPlusExtentDescriptor {
    HFSPlusExtentDescriptor {
        start_block: be_u32(&b[0..4]),
        block_count: be_u32(&b[4..8]),
    }
}

pub fn extent_record_to_bytes(record: &HFSPlusExtentRecord) -> [u8; 64] {
    let mut out = [0u8; 64];
    for i in 0..8 {
        out[i * 8..i * 8 + 8].copy_from_slice(&extent_descriptor_to_bytes(&record[i]));
    }
    out
}

pub fn extent_record_from_bytes(b: &[u8]) -> HFSPlusExtentRecord {
    let mut record = [HFSPlusExtentDescriptor::default(); 8];
    for i in 0..8 {
        record[i] = extent_descriptor_from_bytes(&b[i * 8..i * 8 + 8]);
    }
    record
}

fn extent_compare(v_left: &BTreeKey, v_right: &BTreeKey) -> i32 {
    let left = match v_left {
        BTreeKey::Extent(k) => k,
        _ => return 0,
    };
    let right = match v_right {
        BTreeKey::Extent(k) => k,
        _ => return 0,
    };

    if left.fork_type < right.fork_type {
        -1
    } else if left.fork_type > right.fork_type {
        1
    } else if left.file_id < right.file_id {
        -1
    } else if left.file_id > right.file_id {
        1
    } else if left.start_block < right.start_block {
        -1
    } else if left.start_block > right.start_block {
        1
    } else if left.key_length == right.key_length {
        0
    } else if left.key_length < right.key_length {
        -1
    } else {
        1
    }
}

fn extent_key_read(io: &mut dyn IoFunc, offset: u64) -> Option<BTreeKey> {
    let mut b = [0u8; SIZEOF_HFS_PLUS_EXTENT_KEY as usize];
    if !io.read(offset, &mut b) {
        return None;
    }
    Some(BTreeKey::Extent(HFSPlusExtentKey {
        key_length: be_u16(&b[0..2]),
        fork_type: b[2],
        pad: b[3],
        file_id: be_u32(&b[4..8]),
        start_block: be_u32(&b[8..12]),
    }))
}

fn extent_key_write(io: &mut dyn IoFunc, offset: u64, to_write: &BTreeKey) -> bool {
    let key = match to_write {
        BTreeKey::Extent(k) => k,
        _ => return false,
    };
    let mut b = [0u8; SIZEOF_HFS_PLUS_EXTENT_KEY as usize];
    put_be_u16(&mut b[0..2], key.key_length);
    b[2] = key.fork_type;
    b[3] = key.pad;
    put_be_u32(&mut b[4..8], key.file_id);
    put_be_u32(&mut b[8..12], key.start_block);
    io.write(offset, &b)
}

fn extent_key_print(to_print: &BTreeKey) {
    if let BTreeKey::Extent(key) = to_print {
        crate::util::buffer_printf(&format!(
            "extent{}:{}:{}",
            key.fork_type as i32, key.file_id as i32, key.start_block as i32
        ));
    }
}

fn extent_data_read(io: &mut dyn IoFunc, offset: u64) -> Option<BTreeRecord> {
    let mut b = [0u8; 64];
    if !io.read(offset, &mut b) {
        return None;
    }
    Some(BTreeRecord::Extents(extent_record_from_bytes(&b)))
}

pub fn open_extents_tree(file: Box<dyn IoFunc>) -> Option<BTree> {
    open_b_tree(
        file,
        extent_compare,
        extent_key_read,
        extent_key_write,
        extent_key_print,
        extent_data_read,
    )
}

// Keep imports used when modules refer to them through this file.
#[allow(dead_code)]
fn _used(_: &mut HFSPlusExtentRecord) {
    let _ = print_unicode;
    let _ = add_to_b_tree;
    let _ = remove_from_b_tree;
}
