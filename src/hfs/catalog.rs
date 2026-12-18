//! HFS+ catalog B-tree and file operations (port of `hfs/catalog.c`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
#[cfg(not(feature = "bare-metal"))]
use std::time::{SystemTime, UNIX_EPOCH};

use crate::hfs::btree::{
    add_to_b_tree, get_record_offset, open_b_tree, read_bt_node_descriptor,
    remove_from_b_tree, search, BTree, SearchResult,
};
use crate::hfs::common::*;
use crate::hfs::fastunicodecompare::fast_unicode_compare;
use crate::hfs::hfsplus::*;
use crate::hfs::rawfile::{allocate, open_raw_file_for_file};
use crate::hfs::utility::print_unicode;
use crate::hfs::volume::{
    fork_data_from_bytes, fork_data_to_bytes, update_volume, Volume,
};
use crate::hfs::xattr::{get_all_extended_attributes, unset_attribute};

// ---------------------------------------------------------------------------
// On-disk structure conversion
// ---------------------------------------------------------------------------

pub fn flip_bsd_info(info: &mut HFSPlusBSDInfo) {
    info.owner_id = swap_u32(info.owner_id);
    info.group_id = swap_u32(info.group_id);
    info.file_mode = swap_u16(info.file_mode);
    info.special = swap_u32(info.special);
}

pub fn flip_point(point: &mut Point) {
    point.v = swap_u16(point.v as u16) as i16;
    point.h = swap_u16(point.h as u16) as i16;
}

pub fn flip_rect(rect: &mut Rect) {
    rect.top = swap_u16(rect.top as u16) as i16;
    rect.left = swap_u16(rect.left as u16) as i16;
    rect.bottom = swap_u16(rect.bottom as u16) as i16;
    rect.right = swap_u16(rect.right as u16) as i16;
}

pub fn flip_folder_info(info: &mut FolderInfo) {
    flip_rect(&mut info.window_bounds);
    info.finder_flags = swap_u16(info.finder_flags);
    flip_point(&mut info.location);
}

pub fn flip_extended_folder_info(info: &mut ExtendedFolderInfo) {
    flip_point(&mut info.scroll_position);
    info.extended_finder_flags = swap_u16(info.extended_finder_flags);
    info.put_away_folder_id = swap_u32(info.put_away_folder_id as u32) as i32;
}

pub fn flip_file_info(info: &mut FileInfo) {
    info.file_type = swap_u32(info.file_type);
    info.file_creator = swap_u32(info.file_creator);
    info.finder_flags = swap_u16(info.finder_flags);
    flip_point(&mut info.location);
}

pub fn flip_extended_file_info(info: &mut ExtendedFileInfo) {
    info.extended_finder_flags = swap_u16(info.extended_finder_flags);
    info.put_away_folder_id = swap_u32(info.put_away_folder_id as u32) as i32;
}

pub fn flip_catalog_folder(record: &mut HFSPlusCatalogFolder) {
    record.record_type = swap_u16(record.record_type as u16) as i16;
    record.flags = swap_u16(record.flags);
    record.valence = swap_u32(record.valence);
    record.folder_id = swap_u32(record.folder_id);
    record.create_date = swap_u32(record.create_date);
    record.content_mod_date = swap_u32(record.content_mod_date);
    record.attribute_mod_date = swap_u32(record.attribute_mod_date);
    record.access_date = swap_u32(record.access_date);
    record.backup_date = swap_u32(record.backup_date);
    flip_bsd_info(&mut record.permissions);
    flip_folder_info(&mut record.user_info);
    flip_extended_folder_info(&mut record.finder_info);
    record.text_encoding = swap_u32(record.text_encoding);
    record.folder_count = swap_u32(record.folder_count);
}

pub fn flip_catalog_file(record: &mut HFSPlusCatalogFile) {
    record.record_type = swap_u16(record.record_type as u16) as i16;
    record.flags = swap_u16(record.flags);
    record.file_id = swap_u32(record.file_id);
    record.create_date = swap_u32(record.create_date);
    record.content_mod_date = swap_u32(record.content_mod_date);
    record.attribute_mod_date = swap_u32(record.attribute_mod_date);
    record.access_date = swap_u32(record.access_date);
    record.backup_date = swap_u32(record.backup_date);
    flip_bsd_info(&mut record.permissions);
    flip_file_info(&mut record.user_info);
    flip_extended_file_info(&mut record.finder_info);
    record.text_encoding = swap_u32(record.text_encoding);
    // Note: reserved1 and reserved2 are left untouched, matching the original.
    let mut df = record.data_fork;
    let mut rf = record.resource_fork;
    crate::hfs::volume::flip_fork_data(&mut df);
    crate::hfs::volume::flip_fork_data(&mut rf);
    record.data_fork = df;
    record.resource_fork = rf;
}

pub fn flip_catalog_thread(record: &mut HFSPlusCatalogThread, out: bool) {
    record.record_type = swap_u16(record.record_type as u16) as i16;
    record.parent_id = swap_u32(record.parent_id);
    let name_length = if out {
        let len = record.node_name.length;
        record.node_name.length = swap_u16(record.node_name.length);
        len
    } else {
        record.node_name.length = swap_u16(record.node_name.length);
        record.node_name.length
    };
    for i in 0..(name_length as usize).min(255) {
        if out {
            if record.node_name.unicode[i] == b':' as u16 {
                record.node_name.unicode[i] = b'/' as u16;
            }
            record.node_name.unicode[i] = swap_u16(record.node_name.unicode[i]);
        } else {
            record.node_name.unicode[i] = swap_u16(record.node_name.unicode[i]);
            if record.node_name.unicode[i] == b'/' as u16 {
                record.node_name.unicode[i] = b':' as u16;
            }
        }
    }
}

pub fn ascii_to_unicode(ascii: &str) -> HFSUniStr255 {
    let mut unistr = HFSUniStr255::default();
    let bytes = ascii.as_bytes();
    let count = bytes.len().min(255);
    for i in 0..count {
        unistr.unicode[i] = bytes[i] as u16;
    }
    unistr.length = count as u16;
    unistr
}

pub fn folder_to_bytes(record: &HFSPlusCatalogFolder) -> [u8; 88] {
    let mut b = [0u8; 88];
    put_be_i16(&mut b[0..2], record.record_type);
    put_be_u16(&mut b[2..4], record.flags);
    put_be_u32(&mut b[4..8], record.valence);
    put_be_u32(&mut b[8..12], record.folder_id);
    put_be_u32(&mut b[12..16], record.create_date);
    put_be_u32(&mut b[16..20], record.content_mod_date);
    put_be_u32(&mut b[20..24], record.attribute_mod_date);
    put_be_u32(&mut b[24..28], record.access_date);
    put_be_u32(&mut b[28..32], record.backup_date);
    put_be_u32(&mut b[32..36], record.permissions.owner_id);
    put_be_u32(&mut b[36..40], record.permissions.group_id);
    b[40] = record.permissions.admin_flags;
    b[41] = record.permissions.owner_flags;
    put_be_u16(&mut b[42..44], record.permissions.file_mode);
    put_be_u32(&mut b[44..48], record.permissions.special);
    put_be_i16(&mut b[48..50], record.user_info.window_bounds.top);
    put_be_i16(&mut b[50..52], record.user_info.window_bounds.left);
    put_be_i16(&mut b[52..54], record.user_info.window_bounds.bottom);
    put_be_i16(&mut b[54..56], record.user_info.window_bounds.right);
    put_be_u16(&mut b[56..58], record.user_info.finder_flags);
    put_be_i16(&mut b[58..60], record.user_info.location.v);
    put_be_i16(&mut b[60..62], record.user_info.location.h);
    put_be_u16(&mut b[62..64], record.user_info.reserved_field);
    put_be_i16(&mut b[64..66], record.finder_info.scroll_position.v);
    put_be_i16(&mut b[66..68], record.finder_info.scroll_position.h);
    put_be_i32(&mut b[68..72], record.finder_info.reserved1);
    put_be_u16(&mut b[72..74], record.finder_info.extended_finder_flags);
    put_be_i16(&mut b[74..76], record.finder_info.reserved2);
    put_be_i32(&mut b[76..80], record.finder_info.put_away_folder_id);
    put_be_u32(&mut b[80..84], record.text_encoding);
    put_be_u32(&mut b[84..88], record.folder_count);
    b
}

pub fn folder_from_bytes(b: &[u8]) -> Option<HFSPlusCatalogFolder> {
    if b.len() < 88 {
        return None;
    }
    let mut r = HFSPlusCatalogFolder::default();
    r.record_type = be_i16(&b[0..2]);
    r.flags = be_u16(&b[2..4]);
    r.valence = be_u32(&b[4..8]);
    r.folder_id = be_u32(&b[8..12]);
    r.create_date = be_u32(&b[12..16]);
    r.content_mod_date = be_u32(&b[16..20]);
    r.attribute_mod_date = be_u32(&b[20..24]);
    r.access_date = be_u32(&b[24..28]);
    r.backup_date = be_u32(&b[28..32]);
    r.permissions.owner_id = be_u32(&b[32..36]);
    r.permissions.group_id = be_u32(&b[36..40]);
    r.permissions.admin_flags = b[40];
    r.permissions.owner_flags = b[41];
    r.permissions.file_mode = be_u16(&b[42..44]);
    r.permissions.special = be_u32(&b[44..48]);
    r.user_info.window_bounds.top = be_i16(&b[48..50]);
    r.user_info.window_bounds.left = be_i16(&b[50..52]);
    r.user_info.window_bounds.bottom = be_i16(&b[52..54]);
    r.user_info.window_bounds.right = be_i16(&b[54..56]);
    r.user_info.finder_flags = be_u16(&b[56..58]);
    r.user_info.location.v = be_i16(&b[58..60]);
    r.user_info.location.h = be_i16(&b[60..62]);
    r.user_info.reserved_field = be_u16(&b[62..64]);
    r.finder_info.scroll_position.v = be_i16(&b[64..66]);
    r.finder_info.scroll_position.h = be_i16(&b[66..68]);
    r.finder_info.reserved1 = be_i32(&b[68..72]);
    r.finder_info.extended_finder_flags = be_u16(&b[72..74]);
    r.finder_info.reserved2 = be_i16(&b[74..76]);
    r.finder_info.put_away_folder_id = be_i32(&b[76..80]);
    r.text_encoding = be_u32(&b[80..84]);
    r.folder_count = be_u32(&b[84..88]);
    Some(r)
}

pub fn file_to_bytes(record: &HFSPlusCatalogFile) -> [u8; 248] {
    let mut b = [0u8; 248];
    put_be_i16(&mut b[0..2], record.record_type);
    put_be_u16(&mut b[2..4], record.flags);
    put_be_u32(&mut b[4..8], record.reserved1);
    put_be_u32(&mut b[8..12], record.file_id);
    put_be_u32(&mut b[12..16], record.create_date);
    put_be_u32(&mut b[16..20], record.content_mod_date);
    put_be_u32(&mut b[20..24], record.attribute_mod_date);
    put_be_u32(&mut b[24..28], record.access_date);
    put_be_u32(&mut b[28..32], record.backup_date);
    put_be_u32(&mut b[32..36], record.permissions.owner_id);
    put_be_u32(&mut b[36..40], record.permissions.group_id);
    b[40] = record.permissions.admin_flags;
    b[41] = record.permissions.owner_flags;
    put_be_u16(&mut b[42..44], record.permissions.file_mode);
    put_be_u32(&mut b[44..48], record.permissions.special);
    put_be_u32(&mut b[48..52], record.user_info.file_type);
    put_be_u32(&mut b[52..56], record.user_info.file_creator);
    put_be_u16(&mut b[56..58], record.user_info.finder_flags);
    put_be_i16(&mut b[58..60], record.user_info.location.v);
    put_be_i16(&mut b[60..62], record.user_info.location.h);
    put_be_u16(&mut b[62..64], record.user_info.reserved_field);
    for i in 0..4 {
        put_be_i16(&mut b[64 + i * 2..66 + i * 2], record.finder_info.reserved1[i]);
    }
    put_be_u16(&mut b[72..74], record.finder_info.extended_finder_flags);
    put_be_i16(&mut b[74..76], record.finder_info.reserved2);
    put_be_i32(&mut b[76..80], record.finder_info.put_away_folder_id);
    put_be_u32(&mut b[80..84], record.text_encoding);
    put_be_u32(&mut b[84..88], record.reserved2);
    b[88..168].copy_from_slice(&fork_data_to_bytes(&record.data_fork));
    b[168..248].copy_from_slice(&fork_data_to_bytes(&record.resource_fork));
    b
}

pub fn file_from_bytes(b: &[u8]) -> Option<HFSPlusCatalogFile> {
    if b.len() < 248 {
        return None;
    }
    let mut r = HFSPlusCatalogFile::default();
    r.record_type = be_i16(&b[0..2]);
    r.flags = be_u16(&b[2..4]);
    r.reserved1 = be_u32(&b[4..8]);
    r.file_id = be_u32(&b[8..12]);
    r.create_date = be_u32(&b[12..16]);
    r.content_mod_date = be_u32(&b[16..20]);
    r.attribute_mod_date = be_u32(&b[20..24]);
    r.access_date = be_u32(&b[24..28]);
    r.backup_date = be_u32(&b[28..32]);
    r.permissions.owner_id = be_u32(&b[32..36]);
    r.permissions.group_id = be_u32(&b[36..40]);
    r.permissions.admin_flags = b[40];
    r.permissions.owner_flags = b[41];
    r.permissions.file_mode = be_u16(&b[42..44]);
    r.permissions.special = be_u32(&b[44..48]);
    r.user_info.file_type = be_u32(&b[48..52]);
    r.user_info.file_creator = be_u32(&b[52..56]);
    r.user_info.finder_flags = be_u16(&b[56..58]);
    r.user_info.location.v = be_i16(&b[58..60]);
    r.user_info.location.h = be_i16(&b[60..62]);
    r.user_info.reserved_field = be_u16(&b[62..64]);
    for i in 0..4 {
        r.finder_info.reserved1[i] = be_i16(&b[64 + i * 2..66 + i * 2]);
    }
    r.finder_info.extended_finder_flags = be_u16(&b[72..74]);
    r.finder_info.reserved2 = be_i16(&b[74..76]);
    r.finder_info.put_away_folder_id = be_i32(&b[76..80]);
    r.text_encoding = be_u32(&b[80..84]);
    r.reserved2 = be_u32(&b[84..88]);
    r.data_fork = fork_data_from_bytes(&b[88..168]);
    r.resource_fork = fork_data_from_bytes(&b[168..248]);
    Some(r)
}

pub fn thread_to_bytes(record: &HFSPlusCatalogThread) -> Vec<u8> {
    let len = (record.node_name.length as usize).min(255);
    let mut b = vec![0u8; 10 + len * 2];
    put_be_i16(&mut b[0..2], record.record_type);
    put_be_i16(&mut b[2..4], record.reserved);
    put_be_u32(&mut b[4..8], record.parent_id);
    put_be_u16(&mut b[8..10], record.node_name.length);
    for i in 0..len {
        let mut c = record.node_name.unicode[i];
        if c == b':' as u16 {
            c = b'/' as u16;
        }
        put_be_u16(&mut b[10 + i * 2..12 + i * 2], c);
    }
    b
}

pub fn thread_from_bytes(b: &[u8], record_type: i16) -> Option<HFSPlusCatalogThread> {
    if b.len() < 10 {
        return None;
    }
    let len = be_u16(&b[8..10]) as usize;
    if len > 255 || b.len() < 10 + len * 2 {
        return None;
    }
    let mut r = HFSPlusCatalogThread::default();
    r.record_type = record_type;
    r.reserved = be_i16(&b[2..4]);
    r.parent_id = be_u32(&b[4..8]);
    r.node_name.length = len as u16;
    for i in 0..len {
        let mut c = be_u16(&b[10 + i * 2..12 + i * 2]);
        if c == b'/' as u16 {
            c = b':' as u16;
        }
        r.node_name.unicode[i] = c;
    }
    Some(r)
}

pub fn catalog_record_to_bytes(record: &HFSPlusCatalogRecord) -> Vec<u8> {
    match record {
        HFSPlusCatalogRecord::Folder(f) => folder_to_bytes(f).to_vec(),
        HFSPlusCatalogRecord::File(f) => file_to_bytes(f).to_vec(),
        HFSPlusCatalogRecord::FolderThread(t) | HFSPlusCatalogRecord::FileThread(t) => {
            thread_to_bytes(t)
        }
    }
}

// ---------------------------------------------------------------------------
// Catalog B-tree callbacks
// ---------------------------------------------------------------------------

fn catalog_key_print(to_print: &BTreeKey) {
    if let BTreeKey::Catalog(key) = to_print {
        crate::util::buffer_printf(&format!("{}:", key.parent_id));
        print_unicode(&key.node_name);
    }
}

pub fn catalog_compare(v_left: &BTreeKey, v_right: &BTreeKey) -> i32 {
    let (left, right) = match (v_left, v_right) {
        (BTreeKey::Catalog(l), BTreeKey::Catalog(r)) => (l, r),
        _ => return 0,
    };
    if left.parent_id < right.parent_id {
        return -1;
    }
    if left.parent_id > right.parent_id {
        return 1;
    }
    let ll = left.node_name.length as usize;
    let rl = right.node_name.length as usize;
    for i in 0..ll {
        if i >= rl {
            return 1;
        }
        let mut c_left = left.node_name.unicode[i];
        let mut c_right = right.node_name.unicode[i];
        if c_left == b':' as u16 {
            c_left = b'/' as u16;
        }
        if c_right == b':' as u16 {
            c_right = b'/' as u16;
        }
        if c_left < c_right {
            return -1;
        }
        if c_left > c_right {
            return 1;
        }
    }
    if ll < rl {
        -1
    } else {
        0
    }
}

pub fn catalog_compare_cs(v_left: &BTreeKey, v_right: &BTreeKey) -> i32 {
    let (left, right) = match (v_left, v_right) {
        (BTreeKey::Catalog(l), BTreeKey::Catalog(r)) => (l, r),
        _ => return 0,
    };
    if left.parent_id < right.parent_id {
        return -1;
    }
    if left.parent_id > right.parent_id {
        return 1;
    }
    fast_unicode_compare(
        &left.node_name.unicode,
        left.node_name.length as usize,
        &right.node_name.unicode,
        right.node_name.length as usize,
    )
}

fn catalog_key_read(io: &mut dyn IoFunc, offset: u64) -> Option<BTreeKey> {
    let mut header = [0u8; 8];
    if !io.read(offset, &mut header) {
        return None;
    }
    let key_length = be_u16(&header[0..2]);
    let parent_id = be_u32(&header[2..6]);
    let name_length = be_u16(&header[6..8]);
    if name_length > 255 {
        return None;
    }
    let mut unicode = [0u16; 255];
    if name_length > 0 {
        let mut bytes = vec![0u8; name_length as usize * 2];
        if !io.read(offset + 8, &mut bytes) {
            return None;
        }
        for i in 0..name_length as usize {
            let mut c = be_u16(&bytes[i * 2..i * 2 + 2]);
            if c == b'/' as u16 {
                c = b':' as u16;
            }
            unicode[i] = c;
        }
    }
    Some(BTreeKey::Catalog(HFSPlusCatalogKey {
        key_length,
        parent_id,
        node_name: HFSUniStr255 {
            length: name_length,
            unicode,
        },
    }))
}

fn catalog_key_write(io: &mut dyn IoFunc, offset: u64, to_write: &BTreeKey) -> bool {
    let key = match to_write {
        BTreeKey::Catalog(k) => k,
        _ => return false,
    };
    let len = (key.node_name.length as usize).min(255);
    let total = 2 + key.key_length as usize;
    let required = 8 + len * 2;
    let total = total.max(required);
    let mut bytes = vec![0u8; total];
    put_be_u16(&mut bytes[0..2], key.key_length);
    put_be_u32(&mut bytes[2..6], key.parent_id);
    put_be_u16(&mut bytes[6..8], key.node_name.length);
    for i in 0..len {
        let mut c = key.node_name.unicode[i];
        if c == b':' as u16 {
            c = b'/' as u16;
        }
        put_be_u16(&mut bytes[8 + i * 2..10 + i * 2], c);
    }
    io.write(offset, &bytes)
}

fn catalog_data_read(io: &mut dyn IoFunc, offset: u64) -> Option<BTreeRecord> {
    let mut rt = [0u8; 2];
    if !io.read(offset, &mut rt) {
        return None;
    }
    let record_type = be_i16(&rt);
    let record = match record_type {
        kHFSPlusFolderRecord => {
            let mut b = [0u8; 88];
            if !io.read(offset, &mut b) {
                return None;
            }
            HFSPlusCatalogRecord::Folder(folder_from_bytes(&b)?)
        }
        kHFSPlusFileRecord => {
            let mut b = [0u8; 248];
            if !io.read(offset, &mut b) {
                return None;
            }
            HFSPlusCatalogRecord::File(file_from_bytes(&b)?)
        }
        kHFSPlusFolderThreadRecord | kHFSPlusFileThreadRecord => {
            let mut len_bytes = [0u8; 2];
            if !io.read(offset + 8, &mut len_bytes) {
                return None;
            }
            let name_length = be_u16(&len_bytes) as usize;
            if name_length > 255 {
                return None;
            }
            let mut b = vec![0u8; 10 + name_length * 2];
            if !io.read(offset, &mut b) {
                return None;
            }
            let thread = thread_from_bytes(&b, record_type)?;
            if record_type == kHFSPlusFolderThreadRecord {
                HFSPlusCatalogRecord::FolderThread(thread)
            } else {
                HFSPlusCatalogRecord::FileThread(thread)
            }
        }
        _ => return None,
    };
    Some(BTreeRecord::Catalog(record))
}

pub fn open_catalog_tree(file: Box<dyn IoFunc>) -> Option<BTree> {
    let mut btree = open_b_tree(
        file,
        catalog_compare,
        catalog_key_read,
        catalog_key_write,
        catalog_key_print,
        catalog_data_read,
    )?;
    if btree.header_rec.key_compare_type == kHFSCaseFolding {
        btree.compare = catalog_compare_cs;
    }
    Some(btree)
}

// ---------------------------------------------------------------------------
// Catalog queries and mutations
// ---------------------------------------------------------------------------

fn catalog_search(volume: &mut Volume, key: &BTreeKey) -> Option<SearchResult> {
    let tree_ptr = (*volume).catalog_tree?;
    let tree = unsafe { &mut *tree_ptr };
    Some(search(tree, key))
}

pub fn get_record_by_cnid(cnid: HFSCatalogNodeID, volume: &mut Volume) -> Option<HFSPlusCatalogRecord> {
    let mut key = HFSPlusCatalogKey::default();
    key.key_length = 6;
    key.parent_id = cnid;
    key.node_name.length = 0;
    let result = catalog_search(volume, &BTreeKey::Catalog(key))?;
    if !result.exact {
        return None;
    }
    let thread = match result.record {
        Some(BTreeRecord::Catalog(HFSPlusCatalogRecord::FolderThread(t)))
        | Some(BTreeRecord::Catalog(HFSPlusCatalogRecord::FileThread(t))) => t,
        _ => return None,
    };
    key.parent_id = thread.parent_id;
    key.node_name = thread.node_name;
    key.key_length = 6 + 2 * key.node_name.length;
    let result = catalog_search(volume, &BTreeKey::Catalog(key))?;
    if !result.exact {
        return None;
    }
    result.record.and_then(|r| r.as_catalog())
}

pub fn get_folder_contents(
    cnid: HFSCatalogNodeID,
    volume: &mut Volume,
) -> Option<Vec<CatalogRecordList>> {
    let tree_ptr = (*volume).catalog_tree?;
    let tree = unsafe { &mut *tree_ptr };
    let mut key = HFSPlusCatalogKey::default();
    key.key_length = 6;
    key.parent_id = cnid;
    key.node_name.length = 0;

    let result = search(tree, &BTreeKey::Catalog(key));
    if result.record.is_none() {
        return None;
    }
    let mut node_number = result.node_number;
    let mut record_number = result.record_number + 1;
    let mut list: Vec<CatalogRecordList> = Vec::new();
    let metadata_dir = volume.metadata_dir;

    while node_number != 0 {
        let descriptor = match read_bt_node_descriptor(node_number, tree) {
            Some(d) => d,
            None => break,
        };
        while record_number < descriptor.num_records as i32 {
            let record_offset = get_record_offset(record_number, node_number, tree);
            let current_key = match (tree.key_read)(tree.io.as_mut(), record_offset) {
                Some(BTreeKey::Catalog(k)) => k,
                _ => break,
            };
            let record_data_offset = record_offset + current_key.key_length as u64 + 2;
            if current_key.parent_id == cnid {
                let mut item_record = (tree.data_read)(tree.io.as_mut(), record_data_offset)
                    .and_then(|r| r.as_catalog());
                if let Some(HFSPlusCatalogRecord::File(f)) = &item_record {
                    if f.user_info.file_type == kHardLinkFileType {
                        let path_buffer = format!("iNode{}", f.permissions.special);
                        let mut nkey = HFSPlusCatalogKey::default();
                        nkey.parent_id = metadata_dir;
                        nkey.node_name = ascii_to_unicode(&path_buffer);
                        nkey.key_length = 6 + 2 * nkey.node_name.length;
                        if let Some(res) =
                            catalog_search(volume, &BTreeKey::Catalog(nkey))
                        {
                            if res.exact {
                                item_record = res.record.and_then(|r| r.as_catalog());
                            } else {
                                item_record = None;
                            }
                        } else {
                            item_record = None;
                        }
                    }
                }
                list.push(CatalogRecordList {
                    name: current_key.node_name,
                    record: item_record,
                });
            } else {
                return Some(list);
            }
            record_number += 1;
        }
        node_number = descriptor.f_link;
        record_number = 0;
    }
    Some(list)
}

pub fn release_catalog_record_list(_list: Vec<CatalogRecordList>) {}

pub fn get_link_target(
    mut record: HFSPlusCatalogRecord,
    parent_id: HFSCatalogNodeID,
    key: &mut HFSPlusCatalogKey,
    volume: &mut Volume,
) -> Option<HFSPlusCatalogRecord> {
    let is_symlink = match &record {
        HFSPlusCatalogRecord::File(f) => {
            (f.permissions.file_mode & S_IFLNK) == S_IFLNK
        }
        _ => false,
    };
    if is_symlink {
        let path = match &mut record {
            HFSPlusCatalogRecord::File(f) => {
                let logical_size = f.data_fork.logical_size as usize;
                let mut buffer = vec![0u8; logical_size];
                if let Some(mut io) = open_raw_file_for_file(f, volume) {
                    io.read(0, &mut buffer);
                }
                let nul = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
                String::from_utf8_lossy(&buffer[..nul]).into_owned()
            }
            _ => return None,
        };
        drop(record);
        return get_record_from_path3(
            &path,
            volume,
            None,
            Some(key),
            true,
            true,
            parent_id,
        );
    }
    let hardlink_inode = match &record {
        HFSPlusCatalogRecord::File(f) if f.user_info.file_type == kHardLinkFileType => {
            Some(f.permissions.special)
        }
        _ => None,
    };
    if let Some(inode) = hardlink_inode {
        let path_buffer = format!("iNode{}", inode);
        let mut nkey = HFSPlusCatalogKey::default();
        nkey.parent_id = volume.metadata_dir;
        nkey.node_name = ascii_to_unicode(&path_buffer);
        nkey.key_length = 6 + 2 * nkey.node_name.length;
        let result = catalog_search(volume, &BTreeKey::Catalog(nkey));
        drop(record);
        return result.and_then(|r| r.record).and_then(|r| r.as_catalog());
    }
    Some(record)
}

const METADATA_DIR: [u16; 21] = [
    0, 0, 0, 0, b'H' as u16, b'F' as u16, b'S' as u16, b'+' as u16, b' ' as u16,
    b'P' as u16, b'r' as u16, b'i' as u16, b'v' as u16, b'a' as u16, b't' as u16,
    b'e' as u16, b' ' as u16, b'D' as u16, b'a' as u16, b't' as u16, b'a' as u16,
];

pub fn get_metadata_directory_id(volume: &mut Volume) -> HFSCatalogNodeID {
    let mut node_name = HFSUniStr255::default();
    node_name.length = METADATA_DIR.len() as u16;
    node_name.unicode[..METADATA_DIR.len()].copy_from_slice(&METADATA_DIR);
    let key = HFSPlusCatalogKey {
        key_length: 4 + 2 + METADATA_DIR.len() as u16 * 2,
        parent_id: kHFS_ROOT_FOLDER_ID,
        node_name,
    };
    if let Some(result) = catalog_search(volume, &BTreeKey::Catalog(key)) {
        if result.exact {
            if let Some(BTreeRecord::Catalog(HFSPlusCatalogRecord::Folder(folder))) = result.record {
                return folder.folder_id;
            }
        }
    }
    0
}

pub fn get_record_from_path(
    path: &str,
    volume: &mut Volume,
    name: Option<&mut String>,
    ret_key: Option<&mut HFSPlusCatalogKey>,
) -> Option<HFSPlusCatalogRecord> {
    get_record_from_path2(path, volume, name, ret_key, true)
}

pub fn get_record_from_path2(
    path: &str,
    volume: &mut Volume,
    name: Option<&mut String>,
    ret_key: Option<&mut HFSPlusCatalogKey>,
    traverse: bool,
) -> Option<HFSPlusCatalogRecord> {
    get_record_from_path3(
        path,
        volume,
        name,
        ret_key,
        traverse,
        true,
        kHFS_ROOT_FOLDER_ID,
    )
}

pub fn get_record_from_path3(
    path: &str,
    volume: &mut Volume,
    mut name: Option<&mut String>,
    mut ret_key: Option<&mut HFSPlusCatalogKey>,
    traverse: bool,
    return_link: bool,
    parent_id: HFSCatalogNodeID,
) -> Option<HFSPlusCatalogRecord> {
    if path.is_empty() || path == "/" {
        if let Some(n) = name.as_deref_mut() {
            *n = path.to_string();
        }
        let mut key = HFSPlusCatalogKey::default();
        key.key_length = 6;
        key.parent_id = kHFS_ROOT_FOLDER_ID;
        key.node_name.length = 0;
        let result = catalog_search(volume, &BTreeKey::Catalog(key))?;
        if result.record.is_none() {
            return None;
        }
        let thread = match result.record {
            Some(BTreeRecord::Catalog(HFSPlusCatalogRecord::FolderThread(t)))
            | Some(BTreeRecord::Catalog(HFSPlusCatalogRecord::FileThread(t))) => t,
            _ => return None,
        };
        key.parent_id = thread.parent_id;
        key.node_name = thread.node_name;
        key.key_length = 6 + 2 * key.node_name.length;
        let result = catalog_search(volume, &BTreeKey::Catalog(key))?;
        return result.record.and_then(|r| r.as_catalog());
    }

    let components: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if components.is_empty() {
        return None;
    }

    let mut key = HFSPlusCatalogKey::default();
    key.parent_id = if path.starts_with('/') {
        kHFS_ROOT_FOLDER_ID
    } else {
        parent_id
    };
    let mut real_parent = 0u32;
    let mut record: Option<HFSPlusCatalogRecord> = None;

    for (idx, component) in components.iter().enumerate() {
        if let Some(n) = name.as_deref_mut() {
            *n = (*component).to_string();
        }
        key.node_name = ascii_to_unicode(component);
        key.key_length = 4 + 2 + 2 * key.node_name.length;
        let result = catalog_search(volume, &BTreeKey::Catalog(key))?;
        if !result.exact {
            return None;
        }
        let mut current = result.record.and_then(|r| r.as_catalog())?;
        let has_more = idx + 1 < components.len();

        if traverse && (has_more || return_link) {
            current = get_link_target(current, key.parent_id, &mut key, volume)?;
        }

        match current {
            HFSPlusCatalogRecord::File(_) => {
                if has_more {
                    return None;
                }
                if let Some(ret) = ret_key.as_deref_mut() {
                    *ret = key;
                }
                return Some(current);
            }
            HFSPlusCatalogRecord::Folder(ref folder) => {
                real_parent = key.parent_id;
                key.parent_id = folder.folder_id;
                record = Some(current);
            }
            _ => {
                return None;
            }
        }
    }

    if let Some(ret) = ret_key.as_deref_mut() {
        *ret = key;
        ret.parent_id = real_parent;
    }
    record
}

pub fn update_catalog(volume: &mut Volume, catalog_record: &mut HFSPlusCatalogRecord) -> bool {
    let record_id = match catalog_record {
        HFSPlusCatalogRecord::Folder(f) => f.folder_id,
        HFSPlusCatalogRecord::File(f) => f.file_id,
        _ => return false,
    };
    let mut key = HFSPlusCatalogKey::default();
    key.key_length = 6;
    key.parent_id = record_id;
    key.node_name.length = 0;

    let result = match catalog_search(volume, &BTreeKey::Catalog(key)) {
        Some(r) => r,
        None => return false,
    };
    let thread = match result.record {
        Some(BTreeRecord::Catalog(HFSPlusCatalogRecord::FolderThread(t)))
        | Some(BTreeRecord::Catalog(HFSPlusCatalogRecord::FileThread(t))) => t,
        _ => return false,
    };
    key.parent_id = thread.parent_id;
    key.node_name = thread.node_name;
    key.key_length = 4 + 2 + 2 * key.node_name.length;

    let bytes = match catalog_record {
        HFSPlusCatalogRecord::Folder(f) => folder_to_bytes(f).to_vec(),
        HFSPlusCatalogRecord::File(f) => file_to_bytes(f).to_vec(),
        _ => return false,
    };

    let tree_ptr = match (*volume).catalog_tree {
        Some(p) => p,
        None => return false,
    };
    let tree = unsafe { &mut *tree_ptr };
    remove_from_b_tree(tree, &BTreeKey::Catalog(key));
    add_to_b_tree(tree, &BTreeKey::Catalog(key), bytes.len(), &bytes)
}

fn split_parent(path: &str) -> (String, String) {
    if let Some(pos) = path.rfind('/') {
        (path[..pos].to_string(), path[pos + 1..].to_string())
    } else {
        ("/".to_string(), path.to_string())
    }
}

pub fn move_file(source: &str, dest: &str, volume: &mut Volume) -> bool {
    let mut src_key = HFSPlusCatalogKey::default();
    let src_rec = match get_record_from_path3(
        source,
        volume,
        None,
        Some(&mut src_key),
        true,
        false,
        kHFS_ROOT_FOLDER_ID,
    ) {
        Some(r) => r,
        None => return false,
    };
    let src_parent_id = src_key.parent_id;
    let mut src_folder_rec = match get_record_by_cnid(src_parent_id, volume) {
        Some(r @ HFSPlusCatalogRecord::Folder(_)) => r,
        _ => return false,
    };
    let src_folder = match &src_folder_rec {
        HFSPlusCatalogRecord::Folder(f) => f,
        _ => return false,
    };
    let (dest_path, dest_name) = split_parent(dest);
    let dest_parent_path = if dest_path.is_empty() { "/" } else { &dest_path };
    let mut dest_rec = match get_record_from_path(dest_parent_path, volume, None, None) {
        Some(r @ HFSPlusCatalogRecord::Folder(_)) => r,
        _ => return false,
    };
    let dest_folder_id = match &dest_rec {
        HFSPlusCatalogRecord::Folder(f) => f.folder_id,
        _ => return false,
    };

    let tree_ptr = match (*volume).catalog_tree {
        Some(p) => p,
        None => return false,
    };
    let tree = unsafe { &mut *tree_ptr };

    remove_from_b_tree(tree, &BTreeKey::Catalog(src_key));

    let source_id = match &src_rec {
        HFSPlusCatalogRecord::Folder(f) => f.folder_id,
        HFSPlusCatalogRecord::File(f) => f.file_id,
        _ => return false,
    };
    let mut thread_key = HFSPlusCatalogKey::default();
    thread_key.key_length = 6;
    thread_key.parent_id = source_id;
    thread_key.node_name.length = 0;
    remove_from_b_tree(tree, &BTreeKey::Catalog(thread_key));

    let mut dest_key = HFSPlusCatalogKey::default();
    dest_key.parent_id = dest_folder_id;
    dest_key.node_name = ascii_to_unicode(&dest_name);
    dest_key.key_length = 4 + 2 + 2 * dest_key.node_name.length;

    let dest_bytes = catalog_record_to_bytes(&src_rec);
    add_to_b_tree(
        tree,
        &BTreeKey::Catalog(dest_key),
        dest_bytes.len(),
        &dest_bytes,
    );

    let mut thread = HFSPlusCatalogThread::default();
    thread.reserved = 0;
    thread.parent_id = dest_folder_id;
    thread.node_name = dest_key.node_name;
    thread.record_type = match &src_rec {
        HFSPlusCatalogRecord::Folder(_) => kHFSPlusFolderThreadRecord,
        HFSPlusCatalogRecord::File(_) => kHFSPlusFileThreadRecord,
        _ => return false,
    };
    let thread_bytes = thread_to_bytes(&thread);
    thread_key.parent_id = source_id;
    thread_key.node_name.length = 0;
    thread_key.key_length = 6;
    add_to_b_tree(
        tree,
        &BTreeKey::Catalog(thread_key),
        thread_bytes.len(),
        &thread_bytes,
    );

    if src_parent_id != dest_folder_id {
        if let HFSPlusCatalogRecord::Folder(f) = &mut src_folder_rec {
            f.valence = f.valence.wrapping_sub(1);
        }
        update_catalog(volume, &mut src_folder_rec);
        if let HFSPlusCatalogRecord::Folder(f) = &mut dest_rec {
            f.valence = f.valence.wrapping_add(1);
        }
        update_catalog(volume, &mut dest_rec);
    } else {
        // Moving within the same folder leaves valence unchanged.
        let _ = src_folder;
    }

    true
}

pub fn remove_file(file_name: &str, volume: &mut Volume) -> bool {
    let mut key = HFSPlusCatalogKey::default();
    let record = match get_record_from_path3(
        file_name,
        volume,
        None,
        Some(&mut key),
        true,
        false,
        kHFS_ROOT_FOLDER_ID,
    ) {
        Some(r) => r,
        None => {
            crate::util::buffer_printf("error: cannot find record\n");
            return false;
        }
    };
    let parent_id = key.parent_id;
    let mut parent_folder = match get_record_by_cnid(parent_id, volume) {
        Some(r @ HFSPlusCatalogRecord::Folder(_)) => r,
        Some(_) => {
            crate::util::buffer_printf("error: parent not folder\n");
            return false;
        }
        None => {
            crate::util::buffer_printf("error: can't find parent\n");
            return false;
        }
    };

    let tree_ptr = match (*volume).catalog_tree {
        Some(p) => p,
        None => return false,
    };
    let tree = unsafe { &mut *tree_ptr };

    match record {
        HFSPlusCatalogRecord::File(ref f) => {
            let file_id = f.file_id;
            let mut file = f.clone();
            if let Some(mut io) = open_raw_file_for_file(&mut file, volume) {
                if let Some(raw) = io.as_raw_file() {
                    allocate(raw, 0);
                }
            }
            remove_from_b_tree(tree, &BTreeKey::Catalog(key));
            for attr in get_all_extended_attributes(file_id, volume) {
                unset_attribute(volume, file_id, &attr);
            }
            let mut thread_key = HFSPlusCatalogKey::default();
            thread_key.key_length = 6;
            thread_key.parent_id = file_id;
            thread_key.node_name.length = 0;
            remove_from_b_tree(tree, &BTreeKey::Catalog(thread_key));
            unsafe {
                (*volume.volume_header).file_count =
                    (*volume.volume_header).file_count.wrapping_sub(1);
            }
        }
        HFSPlusCatalogRecord::Folder(ref f) => {
            if f.valence > 0 {
                crate::util::buffer_printf("error: folder not empty\n");
                return false;
            }
            let folder_id = f.folder_id;
            remove_from_b_tree(tree, &BTreeKey::Catalog(key));
            for attr in get_all_extended_attributes(folder_id, volume) {
                unset_attribute(volume, folder_id, &attr);
            }
            let mut thread_key = HFSPlusCatalogKey::default();
            thread_key.key_length = 6;
            thread_key.parent_id = folder_id;
            thread_key.node_name.length = 0;
            remove_from_b_tree(tree, &BTreeKey::Catalog(thread_key));
            if let HFSPlusCatalogRecord::Folder(p) = &mut parent_folder {
                p.folder_count = p.folder_count.wrapping_sub(1);
            }
            unsafe {
                (*volume.volume_header).folder_count =
                    (*volume.volume_header).folder_count.wrapping_sub(1);
            }
        }
        _ => return false,
    }

    if let HFSPlusCatalogRecord::Folder(p) = &mut parent_folder {
        p.valence = p.valence.wrapping_sub(1);
    }
    update_catalog(volume, &mut parent_folder);
    update_volume(volume);
    true
}

fn now_apple_time() -> u32 {
    #[cfg(feature = "bare-metal")]
    let secs: u32 = 0; // No RTC-backed wall clock on device builds.
    #[cfg(not(feature = "bare-metal"))]
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0);
    unix_to_apple_time(secs)
}

pub fn make_symlink(path_name: &str, target: &str, volume: &mut Volume) -> bool {
    let existing = get_record_from_path3(
        path_name,
        volume,
        None,
        None,
        true,
        false,
        kHFS_ROOT_FOLDER_ID,
    );

    let mut record = if existing.is_none() {
        if new_file(path_name, volume) == 0 {
            return false;
        }
        let mut r = match get_record_from_path(path_name, volume, None, None) {
            Some(r) => r,
            None => return false,
        };
        if let HFSPlusCatalogRecord::File(f) = &mut r {
            f.permissions.file_mode |= S_IFLNK;
            f.user_info.file_type = kSymLinkFileType;
            f.user_info.file_creator = kSymLinkCreator;
        } else {
            return false;
        }
        update_catalog(volume, &mut r);
        r
    } else {
        let r = existing.unwrap();
        match &r {
            HFSPlusCatalogRecord::File(f)
                if (f.permissions.file_mode & S_IFLNK) == S_IFLNK =>
            {
                r
            }
            _ => return false,
        }
    };

    if let HFSPlusCatalogRecord::File(f) = &mut record {
        if let Some(mut io) = open_raw_file_for_file(f, volume) {
            if !io.write(0, target.as_bytes()) {
                return false;
            }
        } else {
            return false;
        }
    } else {
        return false;
    }
    true
}


fn add_parent_update(volume: &mut Volume, mut parent: HFSPlusCatalogRecord) {
    update_catalog(volume, &mut parent);
}

pub fn new_folder(path_name: &str, volume: &mut Volume) -> HFSCatalogNodeID {
    let (parent_path, name) = split_parent(path_name);
    let parent_path = if parent_path.is_empty() { "/" } else { &parent_path };
    let mut parent_record = match get_record_from_path(parent_path, volume, None, None) {
        Some(r @ HFSPlusCatalogRecord::Folder(_)) => r,
        _ => return 0,
    };
    let (parent_id, owner_id, group_id) = match &parent_record {
        HFSPlusCatalogRecord::Folder(f) => (
            f.folder_id,
            f.permissions.owner_id,
            f.permissions.group_id,
        ),
        _ => return 0,
    };

    let new_folder_id = unsafe {
        let h = &mut *volume.volume_header;
        let id = h.next_catalog_id;
        h.next_catalog_id = h.next_catalog_id.wrapping_add(1);
        h.folder_count = h.folder_count.wrapping_add(1);
        id
    };
    let now = now_apple_time();
    let folder = HFSPlusCatalogFolder {
        record_type: kHFSPlusFolderRecord,
        flags: kHFSHasFolderCountMask,
        valence: 0,
        folder_id: new_folder_id,
        create_date: now,
        content_mod_date: now,
        attribute_mod_date: now,
        access_date: now,
        backup_date: now,
        permissions: HFSPlusBSDInfo {
            owner_id,
            group_id,
            admin_flags: 0,
            owner_flags: 0,
            file_mode: S_IFDIR | S_IRWXU | S_IRGRP | S_IXGRP | S_IROTH | S_IXOTH,
            special: 0,
        },
        user_info: FolderInfo::default(),
        finder_info: ExtendedFolderInfo::default(),
        text_encoding: 0,
        folder_count: 0,
    };

    let mut key = HFSPlusCatalogKey::default();
    key.parent_id = parent_id;
    key.node_name = ascii_to_unicode(&name);
    key.key_length = 4 + 2 + 2 * key.node_name.length;

    let mut thread = HFSPlusCatalogThread::default();
    thread.record_type = kHFSPlusFolderThreadRecord;
    thread.reserved = 0;
    thread.parent_id = parent_id;
    thread.node_name = ascii_to_unicode(&name);

    let folder_bytes = folder_to_bytes(&folder);
    let thread_bytes = thread_to_bytes(&thread);
    let tree_ptr = match (*volume).catalog_tree {
        Some(p) => p,
        None => return 0,
    };
    let tree = unsafe { &mut *tree_ptr };
    hfs_assert(
        add_to_b_tree(
            tree,
            &BTreeKey::Catalog(key),
            folder_bytes.len(),
            &folder_bytes,
        ),
        "addToBTree",
    );
    key.parent_id = new_folder_id;
    key.node_name.length = 0;
    key.key_length = 6;
    hfs_assert(
        add_to_b_tree(
            tree,
            &BTreeKey::Catalog(key),
            thread_bytes.len(),
            &thread_bytes,
        ),
        "addToBTree",
    );

    if let HFSPlusCatalogRecord::Folder(p) = &mut parent_record {
        p.folder_count = p.folder_count.wrapping_add(1);
        p.valence = p.valence.wrapping_add(1);
    }
    add_parent_update(volume, parent_record);
    update_volume(volume);
    new_folder_id
}

pub fn new_file(path_name: &str, volume: &mut Volume) -> HFSCatalogNodeID {
    let (parent_path, name) = split_parent(path_name);
    let parent_path = if parent_path.is_empty() { "/" } else { &parent_path };
    let mut parent_record = match get_record_from_path(parent_path, volume, None, None) {
        Some(r @ HFSPlusCatalogRecord::Folder(_)) => r,
        _ => return 0,
    };
    let (parent_id, owner_id, group_id) = match &parent_record {
        HFSPlusCatalogRecord::Folder(f) => (
            f.folder_id,
            f.permissions.owner_id,
            f.permissions.group_id,
        ),
        _ => return 0,
    };

    let new_file_id = unsafe {
        let h = &mut *volume.volume_header;
        let id = h.next_catalog_id;
        h.next_catalog_id = h.next_catalog_id.wrapping_add(1);
        h.file_count = h.file_count.wrapping_add(1);
        id
    };
    let now = now_apple_time();
    let file = HFSPlusCatalogFile {
        record_type: kHFSPlusFileRecord,
        flags: kHFSThreadExistsMask,
        reserved1: 0,
        file_id: new_file_id,
        create_date: now,
        content_mod_date: now,
        attribute_mod_date: now,
        access_date: now,
        backup_date: now,
        permissions: HFSPlusBSDInfo {
            owner_id,
            group_id,
            admin_flags: 0,
            owner_flags: 0,
            file_mode: S_IFREG | S_IRUSR | S_IWUSR | S_IRGRP | S_IROTH,
            special: 0,
        },
        user_info: FileInfo::default(),
        finder_info: ExtendedFileInfo::default(),
        text_encoding: 0,
        reserved2: 0,
        data_fork: HFSPlusForkData::default(),
        resource_fork: HFSPlusForkData::default(),
    };

    let mut key = HFSPlusCatalogKey::default();
    key.parent_id = parent_id;
    key.node_name = ascii_to_unicode(&name);
    key.key_length = 4 + 2 + 2 * key.node_name.length;

    let mut thread = HFSPlusCatalogThread::default();
    thread.record_type = kHFSPlusFileThreadRecord;
    thread.reserved = 0;
    thread.parent_id = parent_id;
    thread.node_name = ascii_to_unicode(&name);

    let file_bytes = file_to_bytes(&file);
    let thread_bytes = thread_to_bytes(&thread);
    let tree_ptr = match (*volume).catalog_tree {
        Some(p) => p,
        None => return 0,
    };
    let tree = unsafe { &mut *tree_ptr };
    hfs_assert(
        add_to_b_tree(
            tree,
            &BTreeKey::Catalog(key),
            file_bytes.len(),
            &file_bytes,
        ),
        "addToBTree",
    );
    key.parent_id = new_file_id;
    key.node_name.length = 0;
    key.key_length = 6;
    hfs_assert(
        add_to_b_tree(
            tree,
            &BTreeKey::Catalog(key),
            thread_bytes.len(),
            &thread_bytes,
        ),
        "addToBTree",
    );

    if let HFSPlusCatalogRecord::Folder(p) = &mut parent_record {
        p.valence = p.valence.wrapping_add(1);
    }
    add_parent_update(volume, parent_record);
    update_volume(volume);
    new_file_id
}

pub fn chmod_file(path_name: &str, mode: i32, volume: &mut Volume) -> bool {
    let mut record = match get_record_from_path(path_name, volume, None, None) {
        Some(r) => r,
        None => return false,
    };
    match &mut record {
        HFSPlusCatalogRecord::Folder(f) => {
            f.permissions.file_mode =
                (f.permissions.file_mode & 0o170000) | (mode as u16);
        }
        HFSPlusCatalogRecord::File(f) => {
            f.permissions.file_mode =
                (f.permissions.file_mode & 0o170000) | (mode as u16);
        }
        _ => return false,
    }
    update_catalog(volume, &mut record)
}

pub fn chown_file(
    path_name: &str,
    owner: u32,
    group: u32,
    volume: &mut Volume,
) -> bool {
    let mut record = match get_record_from_path(path_name, volume, None, None) {
        Some(r) => r,
        None => return false,
    };
    match &mut record {
        HFSPlusCatalogRecord::Folder(f) => {
            f.permissions.owner_id = owner;
            f.permissions.group_id = group;
        }
        HFSPlusCatalogRecord::File(f) => {
            f.permissions.owner_id = owner;
            f.permissions.group_id = group;
        }
        _ => return false,
    }
    update_catalog(volume, &mut record)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_record_roundtrip() {
        let mut f = HFSPlusCatalogFolder::default();
        f.record_type = kHFSPlusFolderRecord;
        f.folder_id = 16;
        f.valence = 3;
        f.permissions.file_mode = S_IFDIR | 0o755;
        f.permissions.owner_id = 501;
        f.permissions.group_id = 20;
        f.user_info.window_bounds.top = 10;
        f.finder_info.scroll_position.h = -4;
        f.text_encoding = 1;
        f.folder_count = 1;
        let bytes = folder_to_bytes(&f);
        let parsed = folder_from_bytes(&bytes).unwrap();
        assert_eq!(parsed.folder_id, 16);
        assert_eq!(parsed.valence, 3);
        assert_eq!(parsed.permissions.file_mode, S_IFDIR | 0o755);
        assert_eq!(parsed.user_info.window_bounds.top, 10);
        assert_eq!(parsed.finder_info.scroll_position.h, -4);
    }

    #[test]
    fn file_record_roundtrip() {
        let mut f = HFSPlusCatalogFile::default();
        f.record_type = kHFSPlusFileRecord;
        f.file_id = 42;
        f.data_fork.logical_size = 123456;
        f.data_fork.total_blocks = 31;
        f.data_fork.extents[0].start_block = 9;
        f.data_fork.extents[0].block_count = 31;
        f.resource_fork.logical_size = 7;
        let bytes = file_to_bytes(&f);
        let parsed = file_from_bytes(&bytes).unwrap();
        assert_eq!(parsed.file_id, 42);
        assert_eq!(parsed.data_fork.logical_size, 123456);
        assert_eq!(parsed.data_fork.extents[0].start_block, 9);
        assert_eq!(parsed.resource_fork.logical_size, 7);
    }

    #[test]
    fn thread_converts_colon_slash() {
        let mut t = HFSPlusCatalogThread::default();
        t.record_type = kHFSPlusFileThreadRecord;
        t.parent_id = 2;
        t.node_name = ascii_to_unicode("a:b");
        let bytes = thread_to_bytes(&t);
        assert_eq!(bytes[10..16], [0, b'a' as u8, 0, b'/' as u8, 0, b'b' as u8]);
        let parsed = thread_from_bytes(&bytes, kHFSPlusFileThreadRecord).unwrap();
        assert_eq!(parsed.node_name.as_slice(), &[b'a' as u16, b':' as u16, b'b' as u16]);
    }
}
