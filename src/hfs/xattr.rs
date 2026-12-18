//! HFS+ extended attributes B-tree (port of `hfs/xattr.c`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::hfs::btree::{
    add_to_b_tree, get_record_offset, open_b_tree, read_bt_node_descriptor,
    remove_from_b_tree, search, BTree,
};
use crate::hfs::catalog::ascii_to_unicode;
use crate::hfs::common::*;
use crate::hfs::extents::{extent_record_from_bytes, extent_record_to_bytes};
use crate::hfs::hfsplus::*;
use crate::hfs::utility::print_unicode;
use crate::hfs::volume::{fork_data_from_bytes, fork_data_to_bytes, Volume};

pub fn flip_attr_data(record_type: &mut u32, size: &mut u32) {
    *record_type = swap_u32(*record_type);
    *size = swap_u32(*size);
}

pub fn attr_compare(v_left: &BTreeKey, v_right: &BTreeKey) -> i32 {
    let (left, right) = match (v_left, v_right) {
        (BTreeKey::Attr(l), BTreeKey::Attr(r)) => (l, r),
        _ => return 0,
    };
    if left.file_id < right.file_id {
        return -1;
    }
    if left.file_id > right.file_id {
        return 1;
    }
    let ll = left.name.length as usize;
    let rl = right.name.length as usize;
    for i in 0..ll {
        if i >= rl {
            return 1;
        }
        let cl = left.name.unicode[i];
        let cr = right.name.unicode[i];
        if cl < cr {
            return -1;
        }
        if cl > cr {
            return 1;
        }
    }
    if ll < rl {
        -1
    } else {
        0
    }
}

fn attr_key_read(io: &mut dyn IoFunc, offset: u64) -> Option<BTreeKey> {
    let mut header = [0u8; 14];
    if !io.read(offset, &mut header) {
        return None;
    }
    let key_length = be_u16(&header[0..2]);
    let pad = be_u16(&header[2..4]);
    let file_id = be_u32(&header[4..8]);
    let start_block = be_u32(&header[8..12]);
    let name_length = be_u16(&header[12..14]);
    if name_length > 255 {
        return None;
    }
    let mut unicode = [0u16; 255];
    if name_length > 0 {
        let mut bytes = vec![0u8; name_length as usize * 2];
        if !io.read(offset + 14, &mut bytes) {
            return None;
        }
        for i in 0..name_length as usize {
            unicode[i] = be_u16(&bytes[i * 2..i * 2 + 2]);
        }
    }
    Some(BTreeKey::Attr(HFSPlusAttrKey {
        key_length,
        pad,
        file_id,
        start_block,
        name: HFSUniStr255 {
            length: name_length,
            unicode,
        },
    }))
}

fn attr_key_write(io: &mut dyn IoFunc, offset: u64, to_write: &BTreeKey) -> bool {
    let key = match to_write {
        BTreeKey::Attr(k) => k,
        _ => return false,
    };
    let len = (key.name.length as usize).min(255);
    let total = (2 + key.key_length as usize).max(14 + len * 2);
    let mut bytes = vec![0u8; total];
    put_be_u16(&mut bytes[0..2], key.key_length);
    put_be_u16(&mut bytes[2..4], key.pad);
    put_be_u32(&mut bytes[4..8], key.file_id);
    put_be_u32(&mut bytes[8..12], key.start_block);
    put_be_u16(&mut bytes[12..14], key.name.length);
    for i in 0..len {
        put_be_u16(&mut bytes[14 + i * 2..16 + i * 2], key.name.unicode[i]);
    }
    io.write(offset, &bytes)
}

fn attr_key_print(to_print: &BTreeKey) {
    if let BTreeKey::Attr(key) = to_print {
        crate::util::buffer_printf(&format!("attribute{}:{}:", key.file_id, key.start_block));
        print_unicode(&key.name);
    }
}

fn attr_record_to_bytes(record: &HFSPlusAttrRecord) -> Vec<u8> {
    match record {
        HFSPlusAttrRecord::Inline { size, data } => {
            let n = (*size as usize).min(data.len());
            let mut b = vec![0u8; 16 + n.max(data.len())];
            put_be_u32(&mut b[0..4], kHFSPlusAttrInlineData);
            put_be_u32(&mut b[4..8], 0);
            put_be_u32(&mut b[8..12], 0);
            put_be_u32(&mut b[12..16], *size);
            b[16..16 + data.len()].copy_from_slice(data);
            b
        }
        HFSPlusAttrRecord::ForkData(fd) => {
            let mut b = vec![0u8; 88];
            put_be_u32(&mut b[0..4], kHFSPlusAttrForkData);
            put_be_u32(&mut b[4..8], fd.reserved);
            b[8..88].copy_from_slice(&fork_data_to_bytes(&fd.the_fork));
            b
        }
        HFSPlusAttrRecord::Extents(ext) => {
            let mut b = vec![0u8; 72];
            put_be_u32(&mut b[0..4], kHFSPlusAttrExtents);
            put_be_u32(&mut b[4..8], ext.reserved);
            b[8..72].copy_from_slice(&extent_record_to_bytes(&ext.extents));
            b
        }
    }
}

fn attr_data_read(io: &mut dyn IoFunc, offset: u64) -> Option<BTreeRecord> {
    let mut rt = [0u8; 4];
    if !io.read(offset, &mut rt) {
        return None;
    }
    let record_type = be_u32(&rt);
    match record_type {
        kHFSPlusAttrInlineData => {
            let mut header = [0u8; 16];
            if !io.read(offset, &mut header) {
                return None;
            }
            let size = be_u32(&header[12..16]);
            if size > 64 * 1024 * 1024 {
                return None;
            }
            let mut data = vec![0u8; size as usize];
            if size > 0 && !io.read(offset + 16, &mut data) {
                return None;
            }
            Some(BTreeRecord::Attr(HFSPlusAttrRecord::Inline { size, data }))
        }
        kHFSPlusAttrForkData => {
            let mut b = [0u8; 88];
            if !io.read(offset, &mut b) {
                return None;
            }
            let fd = HFSPlusAttrForkData {
                record_type,
                reserved: be_u32(&b[4..8]),
                the_fork: fork_data_from_bytes(&b[8..88]),
            };
            Some(BTreeRecord::Attr(HFSPlusAttrRecord::ForkData(fd)))
        }
        kHFSPlusAttrExtents => {
            let mut b = [0u8; 72];
            if !io.read(offset, &mut b) {
                return None;
            }
            let ext = HFSPlusAttrExtents {
                record_type,
                reserved: be_u32(&b[4..8]),
                extents: extent_record_from_bytes(&b[8..72]),
            };
            Some(BTreeRecord::Attr(HFSPlusAttrRecord::Extents(ext)))
        }
        _ => None,
    }
}

pub fn open_attributes_tree(file: Box<dyn IoFunc>) -> Option<BTree> {
    open_b_tree(
        file,
        attr_compare,
        attr_key_read,
        attr_key_write,
        attr_key_print,
        attr_data_read,
    )
}

pub fn update_attributes(
    volume: &mut Volume,
    skey: &HFSPlusAttrKey,
    srecord: &HFSPlusAttrRecord,
) -> bool {
    let tree_ptr = match (*volume).attr_tree {
        Some(p) => p,
        None => return false,
    };
    let bytes = attr_record_to_bytes(srecord);
    let tree = unsafe { &mut *tree_ptr };
    let key = BTreeKey::Attr(*skey);
    remove_from_b_tree(tree, &key);
    add_to_b_tree(tree, &key, bytes.len(), &bytes)
}

fn attr_key(file_id: u32, name: &str) -> HFSPlusAttrKey {
    let unicode = ascii_to_unicode(name);
    HFSPlusAttrKey {
        key_length: 12 + 2 * unicode.length,
        pad: 0,
        file_id,
        start_block: 0,
        name: unicode,
    }
}

pub fn get_attribute(volume: &mut Volume, file_id: u32, name: &str) -> Option<Vec<u8>> {
    let tree_ptr = (*volume).attr_tree?;
    let key = attr_key(file_id, name);
    let result = search(unsafe { &mut *tree_ptr }, &BTreeKey::Attr(key));
    if !result.exact {
        return None;
    }
    match result.record {
        Some(BTreeRecord::Attr(HFSPlusAttrRecord::Inline { data, .. })) => Some(data),
        Some(BTreeRecord::Attr(_)) => {
            crate::util::buffer_printf("hfs: unsupported attribute node format\r\n");
            None
        }
        _ => None,
    }
}

pub fn set_attribute(
    volume: &mut Volume,
    file_id: u32,
    name: &str,
    data: &[u8],
) -> bool {
    if (*volume).attr_tree.is_none() {
        return false;
    }
    let key = attr_key(file_id, name);
    let record = HFSPlusAttrRecord::Inline {
        size: data.len() as u32,
        data: data.to_vec(),
    };
    update_attributes(volume, &key, &record)
}

pub fn unset_attribute(volume: &mut Volume, file_id: u32, name: &str) -> bool {
    let tree_ptr = match (*volume).attr_tree {
        Some(p) => p,
        None => return false,
    };
    let key = attr_key(file_id, name);
    remove_from_b_tree(unsafe { &mut *tree_ptr }, &BTreeKey::Attr(key))
}

pub fn get_all_extended_attributes(cnid: HFSCatalogNodeID, volume: &mut Volume) -> Vec<String> {
    let tree_ptr = match (*volume).attr_tree {
        Some(p) => p,
        None => return Vec::new(),
    };
    let tree = unsafe { &mut *tree_ptr };

    let mut key = HFSPlusAttrKey::default();
    key.key_length = 12;
    key.file_id = cnid;
    key.start_block = 0;
    key.name.length = 0;

    let result = search(tree, &BTreeKey::Attr(key));
    if result.record.is_none() {
        return Vec::new();
    }
    let mut node_number = result.node_number;
    let mut record_number = result.record_number;
    let mut list = Vec::new();

    while node_number != 0 {
        let descriptor = match read_bt_node_descriptor(node_number, tree) {
            Some(d) => d,
            None => break,
        };
        while record_number < descriptor.num_records as i32 {
            let record_offset = get_record_offset(record_number, node_number, tree);
            let current_key = match (tree.key_read)(tree.io.as_mut(), record_offset) {
                Some(BTreeKey::Attr(k)) => k,
                _ => return list,
            };
            if current_key.file_id == cnid {
                let mut name = String::new();
                for i in 0..(current_key.name.length as usize).min(255) {
                    name.push((current_key.name.unicode[i] & 0xff) as u8 as char);
                }
                list.push(name);
            } else {
                return list;
            }
            record_number += 1;
        }
        node_number = descriptor.f_link;
        record_number = 0;
    }

    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attr_compare_orders_by_file_then_name() {
        let a = attr_key(5, "com.apple.foo");
        let b = attr_key(5, "com.apple.zoo");
        let c = attr_key(6, "a");
        assert_eq!(attr_compare(&BTreeKey::Attr(a), &BTreeKey::Attr(b)), -1);
        assert_eq!(attr_compare(&BTreeKey::Attr(b), &BTreeKey::Attr(c)), -1);
        assert_eq!(attr_compare(&BTreeKey::Attr(c), &BTreeKey::Attr(c)), 0);
    }

    #[test]
    fn attr_key_serialization_uses_spec_key_length() {
        use crate::hfs::common::test_support::MemIo;
        let key = attr_key(7, "com.apple.decmpfs");
        assert_eq!(key.key_length, 12 + 2 * key.name.length);
        let mut io = MemIo::new(256);
        assert!(attr_key_write(&mut io, 4, &BTreeKey::Attr(key)));
        assert_eq!(&io.data.borrow()[4..6], &key.key_length.to_be_bytes());
        // Name starts right after the 14-byte header (2-byte keyLength field
        // plus 12 bytes of key fields/name length).
        assert_eq!(&io.data.borrow()[4 + 14..4 + 16], &[0x00, b'c']);
        let parsed = match attr_key_read(&mut io, 4).unwrap() {
            BTreeKey::Attr(k) => k,
            _ => panic!("wrong key kind"),
        };
        assert_eq!(parsed.key_length, key.key_length);
        assert_eq!(parsed.file_id, 7);
        assert_eq!(parsed.name.length, key.name.length);
        assert_eq!(parsed.name.as_slice(), key.name.as_slice());
    }
}
