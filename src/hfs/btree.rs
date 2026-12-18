//! Generic B-tree implementation (port of `hfs/btree.c`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::hfs::common::*;
use crate::hfs::hfsplus::*;
use crate::hfs::utility::hfs_panic;

pub type CompareFunc = fn(&BTreeKey, &BTreeKey) -> i32;
pub type DataReadFunc = fn(&mut dyn IoFunc, u64) -> Option<BTreeRecord>;
pub type KeyReadFunc = fn(&mut dyn IoFunc, u64) -> Option<BTreeKey>;
pub type KeyWriteFunc = fn(&mut dyn IoFunc, u64, &BTreeKey) -> bool;
pub type KeyPrintFunc = fn(&BTreeKey);

pub struct BTree {
    pub io: Box<dyn IoFunc>,
    pub header_rec: BTHeaderRec,
    pub compare: CompareFunc,
    pub key_read: KeyReadFunc,
    pub key_write: KeyWriteFunc,
    pub key_print: KeyPrintFunc,
    pub data_read: DataReadFunc,
}

#[derive(Clone, Default)]
pub struct SearchResult {
    pub record: Option<BTreeRecord>,
    pub exact: bool,
    pub node_number: u32,
    pub record_number: i32,
}

pub fn read_bt_header_rec(io: &mut dyn IoFunc) -> Option<BTHeaderRec> {
    let mut b = [0u8; SIZEOF_BT_HEADER_REC as usize];
    if !io.read(SIZEOF_BT_NODE_DESCRIPTOR, &mut b) {
        return None;
    }
    let mut h = BTHeaderRec::default();
    h.tree_depth = be_u16(&b[0..2]);
    h.root_node = be_u32(&b[2..6]);
    h.leaf_records = be_u32(&b[6..10]);
    h.first_leaf_node = be_u32(&b[10..14]);
    h.last_leaf_node = be_u32(&b[14..18]);
    h.node_size = be_u16(&b[18..20]);
    h.max_key_length = be_u16(&b[20..22]);
    h.total_nodes = be_u32(&b[22..26]);
    h.free_nodes = be_u32(&b[26..30]);
    h.reserved1 = be_u16(&b[30..32]);
    h.clump_size = be_u32(&b[32..36]);
    h.btree_type = b[36];
    h.key_compare_type = b[37];
    h.attributes = be_u32(&b[38..42]);
    for i in 0..16 {
        h.reserved3[i] = be_u32(&b[42 + i * 4..46 + i * 4]);
    }
    Some(h)
}

pub fn write_bt_header_rec_bytes(h: &BTHeaderRec) -> [u8; SIZEOF_BT_HEADER_REC as usize] {
    let mut b = [0u8; SIZEOF_BT_HEADER_REC as usize];
    put_be_u16(&mut b[0..2], h.tree_depth);
    put_be_u32(&mut b[2..6], h.root_node);
    put_be_u32(&mut b[6..10], h.leaf_records);
    put_be_u32(&mut b[10..14], h.first_leaf_node);
    put_be_u32(&mut b[14..18], h.last_leaf_node);
    put_be_u16(&mut b[18..20], h.node_size);
    put_be_u16(&mut b[20..22], h.max_key_length);
    put_be_u32(&mut b[22..26], h.total_nodes);
    put_be_u32(&mut b[26..30], h.free_nodes);
    put_be_u16(&mut b[30..32], h.reserved1);
    put_be_u32(&mut b[32..36], h.clump_size);
    b[36] = h.btree_type;
    b[37] = h.key_compare_type;
    put_be_u32(&mut b[38..42], h.attributes);
    for i in 0..16 {
        put_be_u32(&mut b[42 + i * 4..46 + i * 4], h.reserved3[i]);
    }
    b
}

pub fn node_descriptor_from_bytes(b: &[u8]) -> BTNodeDescriptor {
    BTNodeDescriptor {
        f_link: be_u32(&b[0..4]),
        b_link: be_u32(&b[4..8]),
        kind: b[8] as i8,
        height: b[9],
        num_records: be_u16(&b[10..12]),
        reserved: be_u16(&b[12..14]),
    }
}

pub fn node_descriptor_to_bytes(d: &BTNodeDescriptor) -> [u8; SIZEOF_BT_NODE_DESCRIPTOR as usize] {
    let mut b = [0u8; SIZEOF_BT_NODE_DESCRIPTOR as usize];
    put_be_u32(&mut b[0..4], d.f_link);
    put_be_u32(&mut b[4..8], d.b_link);
    b[8] = d.kind as u8;
    b[9] = d.height;
    put_be_u16(&mut b[10..12], d.num_records);
    put_be_u16(&mut b[12..14], d.reserved);
    b
}

pub fn read_bt_node_descriptor(num: u32, tree: &mut BTree) -> Option<BTNodeDescriptor> {
    let mut b = [0u8; SIZEOF_BT_NODE_DESCRIPTOR as usize];
    let off = (num as u64).checked_mul(tree.header_rec.node_size as u64)?;
    if !tree.io.read(off, &mut b) {
        return None;
    }
    Some(node_descriptor_from_bytes(&b))
}

fn write_bt_node_descriptor(descriptor: &BTNodeDescriptor, num: u32, tree: &mut BTree) -> bool {
    let b = node_descriptor_to_bytes(descriptor);
    let off = (num as u64) * (tree.header_rec.node_size as u64);
    tree.io.write(off, &b)
}

fn write_bt_header_rec(tree: &mut BTree) -> bool {
    let b = write_bt_header_rec_bytes(&tree.header_rec);
    tree.io.write(SIZEOF_BT_NODE_DESCRIPTOR, &b)
}

pub fn open_b_tree(
    io: Box<dyn IoFunc>,
    compare: CompareFunc,
    key_read: KeyReadFunc,
    key_write: KeyWriteFunc,
    key_print: KeyPrintFunc,
    data_read: DataReadFunc,
) -> Option<BTree> {
    let mut tree = BTree {
        io,
        header_rec: BTHeaderRec::default(),
        compare,
        key_read,
        key_write,
        key_print,
        data_read,
    };
    match read_bt_header_rec(tree.io.as_mut()) {
        Some(h) => {
            tree.header_rec = h;
            Some(tree)
        }
        None => None,
    }
}

pub fn close_b_tree(tree: BTree) {
    drop(tree);
}

pub fn get_record_offset(num: i32, node_num: u32, tree: &mut BTree) -> u64 {
    let node_offset = (node_num as u64) * (tree.header_rec.node_size as u64);
    let pos = node_offset + (tree.header_rec.node_size as u64) - (2u64 * (num as u64 + 1));
    let mut b = [0u8; 2];
    if !tree.io.read(pos, &mut b) {
        hfs_panic("cannot get record offset!");
    }
    let offset = be_u16(&b) as u64;
    node_offset + offset
}

fn get_free_space(node_num: u32, descriptor: &BTNodeDescriptor, tree: &mut BTree) -> u64 {
    let num = descriptor.num_records;
    let node_offset = (node_num as u64) * (tree.header_rec.node_size as u64);
    let freespace_offset_offset =
        node_offset + tree.header_rec.node_size as u64 - 2u64 * (num as u64 + 1);
    let mut b = [0u8; 2];
    if !tree.io.read(freespace_offset_offset, &mut b) {
        hfs_panic("cannot get record offset!");
    }
    let offset = be_u16(&b) as u64;
    let freespace_offset = node_offset + offset;
    freespace_offset_offset.wrapping_sub(freespace_offset)
}

pub fn get_node_number_from_pointer_record(offset: u64, io: &mut dyn IoFunc) -> u32 {
    let mut b = [0u8; 4];
    if !io.read(offset, &mut b) {
        hfs_panic("cannot get node number from pointer record!");
    }
    be_u32(&b)
}

fn read_key(tree: &mut BTree, offset: u64) -> Option<BTreeKey> {
    let f = tree.key_read;
    f(tree.io.as_mut(), offset)
}

fn read_data(tree: &mut BTree, offset: u64) -> Option<BTreeRecord> {
    let f = tree.data_read;
    f(tree.io.as_mut(), offset)
}

fn key_write(tree: &mut BTree, offset: u64, key: &BTreeKey) -> bool {
    let f = tree.key_write;
    f(tree.io.as_mut(), offset, key)
}

fn compare_keys(tree: &BTree, left: &BTreeKey, right: &BTreeKey) -> i32 {
    let f = tree.compare;
    f(left, right)
}

fn search_node(tree: &mut BTree, root: u32, search_key: &BTreeKey) -> SearchResult {
    let descriptor = match read_bt_node_descriptor(root, tree) {
        Some(d) => d,
        None => return SearchResult::default(),
    };

    let mut last_record_data_offset: u64 = 0;
    let mut i: usize = 0;
    let num_records = descriptor.num_records as usize;
    while i < num_records {
        let record_offset = get_record_offset(i as i32, root, tree);
        let key = match read_key(tree, record_offset) {
            Some(k) => k,
            None => return SearchResult::default(),
        };
        let record_data_offset = record_offset + key.key_length() as u64 + 2;
        let res = compare_keys(tree, &key, search_key);
        if res == 0 {
            if descriptor.kind == kBTLeafNode {
                return SearchResult {
                    record: read_data(tree, record_data_offset),
                    exact: true,
                    node_number: root,
                    record_number: i as i32,
                };
            } else {
                let child =
                    get_node_number_from_pointer_record(record_data_offset, tree.io.as_mut());
                return search_node(tree, child, search_key);
            }
        } else if res > 0 {
            break;
        }
        last_record_data_offset = record_data_offset;
        i += 1;
    }

    if last_record_data_offset == 0 {
        // The C implementation panics here; for a leaf node we can return the
        // first record instead of aborting, which keeps attribute/catalog
        // iteration robust when the search key precedes the first record.
        if descriptor.kind == kBTLeafNode {
            let record_number = if num_records == 0 {
                0
            } else if i < num_records {
                i
            } else {
                num_records - 1
            };
            let mut record = None;
            if num_records > 0 {
                let ro = get_record_offset(record_number as i32, root, tree);
                if let Some(key) = read_key(tree, ro) {
                    let rdo = ro + key.key_length() as u64 + 2;
                    record = read_data(tree, rdo);
                }
            }
            return SearchResult {
                record,
                exact: false,
                node_number: root,
                record_number: record_number as i32,
            };
        } else if descriptor.kind == kBTIndexNode && num_records > 0 {
            let ro = get_record_offset(0, root, tree);
            if let Some(key) = read_key(tree, ro) {
                let rdo = ro + key.key_length() as u64 + 2;
                let child = get_node_number_from_pointer_record(rdo, tree.io.as_mut());
                return search_node(tree, child, search_key);
            }
        }
        return SearchResult {
            record: None,
            exact: false,
            node_number: root,
            record_number: i as i32,
        };
    }

    if descriptor.kind == kBTLeafNode {
        SearchResult {
            record: read_data(tree, last_record_data_offset),
            exact: false,
            node_number: root,
            record_number: i as i32,
        }
    } else if descriptor.kind == kBTIndexNode {
        let child = get_node_number_from_pointer_record(last_record_data_offset, tree.io.as_mut());
        search_node(tree, child, search_key)
    } else {
        SearchResult {
            record: None,
            exact: false,
            node_number: root,
            record_number: i as i32,
        }
    }
}

pub fn search(tree: &mut BTree, search_key: &BTreeKey) -> SearchResult {
    let root = tree.header_rec.root_node;
    search_node(tree, root, search_key)
}

fn linear_check(
    height_table: &[u32],
    map: &[u8],
    tree: &mut BTree,
    err_count: &mut u32,
) -> u32 {
    let mut count = 0u32;
    let mut leaf_records = 0u32;
    for level in 0..=(tree.header_rec.tree_depth as usize) {
        let mut node = *height_table.get(level).unwrap_or(&0);
        if node == 0 {
            continue;
        }
        let mut descriptor = match read_bt_node_descriptor(node, tree) {
            Some(d) => d,
            None => continue,
        };
        while descriptor.b_link != 0 {
            node = descriptor.b_link;
            descriptor = match read_bt_node_descriptor(node, tree) {
                Some(d) => d,
                None => break,
            };
        }
        let mut prev_node = 0u32;
        let mut previous_key: Option<BTreeKey> = None;

        if level == 1 && node != tree.header_rec.first_leaf_node {
            crate::util::buffer_printf(&format!(
                "BTREE CONSISTENCY ERROR: First leaf node ({}) is not correct. Should be: {}\r\n",
                tree.header_rec.first_leaf_node, node
            ));
            *err_count += 1;
        }

        while node != 0 {
            let descriptor = match read_bt_node_descriptor(node, tree) {
                Some(d) => d,
                None => break,
            };
            if descriptor.b_link != prev_node {
                crate::util::buffer_printf(&format!(
                    "BTREE CONSISTENCY ERROR: Node {} is not properly linked with previous node {}\n",
                    node, prev_node
                ));
                *err_count += 1;
            }
            if descriptor.height as usize != level {
                crate::util::buffer_printf(&format!(
                    "BTREE CONSISTENCY ERROR: Node {} ({}) is not properly linked with nodes of the same height {}\r\n",
                    node, descriptor.height, level
                ));
                *err_count += 1;
            }
            let mi = node as usize / 8;
            if mi >= map.len() || (map[mi] & (1 << (7 - (node % 8)))) == 0 {
                crate::util::buffer_printf(&format!(
                    "BTREE CONSISTENCY ERROR: Node {} not marked allocated\r\n",
                    node
                ));
                *err_count += 1;
            }

            for j in 0..(descriptor.num_records as usize) {
                let record_offset = get_record_offset(j as i32, node, tree);
                let key = match read_key(tree, record_offset) {
                    Some(k) => k,
                    None => continue,
                };
                if let Some(prev) = previous_key {
                    if compare_keys(tree, &key, &prev) < 0 {
                        crate::util::buffer_printf(&format!(
                            "BTREE CONSISTENCY ERROR: Ordering not preserved during linear check for record {} node {}: ",
                            j, node
                        ));
                        *err_count += 1;
                        (tree.key_print)(&prev);
                        crate::util::buffer_printf(" < ");
                        (tree.key_print)(&key);
                        crate::util::buffer_printf("\r\n");
                    }
                }
                if level == 1 {
                    leaf_records += 1;
                }
                previous_key = Some(key);
            }
            count += 1;
            prev_node = node;
            node = descriptor.f_link;
        }

        if level == 1 && prev_node != tree.header_rec.last_leaf_node {
            crate::util::buffer_printf(&format!(
                "BTREE CONSISTENCY ERROR: Last leaf node ({}) is not correct. Should be: {}\r\n",
                tree.header_rec.last_leaf_node, prev_node
            ));
            *err_count += 1;
        }
    }

    if leaf_records != tree.header_rec.leaf_records {
        crate::util::buffer_printf(&format!(
            "BTREE CONSISTENCY ERROR: leafRecords ({}) is not correct. Should be: {}\r\n",
            tree.header_rec.leaf_records, leaf_records
        ));
        *err_count += 1;
    }
    count
}

fn traverse_node(
    node_num: u32,
    tree: &mut BTree,
    map: &[u8],
    parent_height: i32,
    height_table: &mut [u32],
    err_count: &mut u32,
    display_tree: bool,
) -> (u32, Option<BTreeKey>, Option<BTreeKey>) {
    let descriptor = match read_bt_node_descriptor(node_num, tree) {
        Some(d) => d,
        None => return (0, None, None),
    };
    let mut count = 1u32;
    let mut first_key: Option<BTreeKey> = None;
    let mut last_key: Option<BTreeKey> = None;

    if display_tree {
        for _ in 0..descriptor.height {
            crate::util::buffer_printf("  ");
        }
    }
    if descriptor.kind == kBTLeafNode {
        if display_tree {
            crate::util::buffer_printf(&format!(
                "Leaf {}: {}",
                node_num, descriptor.num_records
            ));
        }
        if descriptor.height != 1 {
            crate::util::buffer_printf(&format!(
                "BTREE CONSISTENCY ERROR: Leaf node {} does not have height 1\r\n",
                node_num
            ));
            *err_count += 1;
        }
    } else if descriptor.kind == kBTIndexNode {
        if display_tree {
            crate::util::buffer_printf(&format!(
                "Index {}: {}",
                node_num, descriptor.num_records
            ));
        }
    } else {
        crate::util::buffer_printf(&format!(
            "BTREE CONSISTENCY ERROR: Unexpected node {} has kind {}\r\n",
            node_num, descriptor.kind
        ));
        *err_count += 1;
    }
    if display_tree {
        crate::util::buffer_printf("\n");
    }

    let mi = node_num as usize / 8;
    if mi >= map.len() || (map[mi] & (1 << (7 - (node_num % 8)))) == 0 {
        crate::util::buffer_printf(&format!(
            "BTREE CONSISTENCY ERROR: Node {} not marked allocated\r\n",
            node_num
        ));
        *err_count += 1;
    }

    if node_num == tree.header_rec.root_node {
        if descriptor.height as u32 != tree.header_rec.tree_depth as u32 {
            crate::util::buffer_printf(&format!(
                "BTREE CONSISTENCY ERROR: Root node {} ({}) does not have the proper height ({})\r\n",
                node_num, descriptor.height, tree.header_rec.tree_depth
            ));
            *err_count += 1;
        }
    } else if descriptor.height as i32 != parent_height - 1 {
        crate::util::buffer_printf(&format!(
            "BTREE CONSISTENCY ERROR: Node {} does not have the proper height\r\n",
            node_num
        ));
        *err_count += 1;
    }

    if (descriptor.height as usize) < height_table.len() {
        height_table[descriptor.height as usize] = node_num;
    }
    let mut previous_key: Option<BTreeKey> = None;
    let mut last_record_data_offset: u64 = 0;
    let num_records = descriptor.num_records as usize;
    for i in 0..num_records {
        let record_offset = get_record_offset(i as i32, node_num, tree);
        let key = match read_key(tree, record_offset) {
            Some(k) => k,
            None => continue,
        };
        let record_data_offset = record_offset + key.key_length() as u64 + 2;
        let node_offset = (node_num as u64) * (tree.header_rec.node_size as u64);
        if record_data_offset.saturating_sub(node_offset)
            > tree.header_rec.node_size as u64
                - 2u64 * (descriptor.num_records as u64 + 1)
        {
            crate::util::buffer_printf(&format!(
                "BTREE CONSISTENCY ERROR: Record data extends past offsets in node {} record {}\r\n",
                node_num, i
            ));
            *err_count += 1;
        }
        if i == 0 {
            first_key = Some(key);
        }
        if i == num_records - 1 {
            last_key = Some(key);
        }
        if let Some(prev) = previous_key {
            if compare_keys(tree, &key, &prev) < 0 {
                crate::util::buffer_printf(&format!(
                    "BTREE CONSISTENCY ERROR(traverse): Ordering between records within node not preserved in record {} node {} for ",
                    i, node_num
                ));
                *err_count += 1;
                (tree.key_print)(&prev);
                crate::util::buffer_printf(" < ");
                (tree.key_print)(&key);
                crate::util::buffer_printf("\r\n");
            }
            previous_key = None;
        }
        if display_tree {
            for _ in 0..(descriptor.height as i32 - 1).max(0) {
                crate::util::buffer_printf("  ");
            }
            (tree.key_print)(&key);
            crate::util::buffer_printf("\r\n");
        }
        if descriptor.kind == kBTIndexNode {
            let child = get_node_number_from_pointer_record(record_data_offset, tree.io.as_mut());
            let (child_count, ret_first, ret_last) = traverse_node(
                child,
                tree,
                map,
                descriptor.height as i32,
                height_table,
                err_count,
                display_tree,
            );
            count += child_count;
            if let Some(rf) = ret_first {
                if compare_keys(tree, &rf, &key) != 0 {
                    crate::util::buffer_printf(&format!(
                        "BTREE CONSISTENCY ERROR: Index node key does not match first key in record {} node {}\r\n",
                        i, node_num
                    ));
                    *err_count += 1;
                }
            }
            if let Some(rl) = ret_last {
                if compare_keys(tree, &rl, &key) < 0 {
                    crate::util::buffer_printf(&format!(
                        "BTREE CONSISTENCY ERROR: Last key is less than the index node key in record {} node {}\r\n",
                        i, node_num
                    ));
                    *err_count += 1;
                }
                previous_key = Some(rl);
            }
        } else {
            previous_key = Some(key);
        }
        if record_offset < last_record_data_offset {
            crate::util::buffer_printf(&format!(
                "BTREE CONSISTENCY ERROR: Record offsets are not in order in node {} starting at record {}\r\n",
                node_num, i
            ));
            *err_count += 1;
        }
        last_record_data_offset = record_data_offset;
    }
    (count, first_key, last_key)
}

fn map_nodes(tree: &mut BTree, num_map_nodes: &mut u32, err_count: &mut u32) -> Vec<u8> {
    let mut map = vec![0u8; (tree.header_rec.total_nodes as usize) / 8 + 1];
    let mut byte_tracker = 0usize;
    let mut free_nodes = 0u32;
    let mut total_nodes = 0u32;
    let mut map_record_start = get_record_offset(2, 0, tree);
    let mut map_record_length = tree.header_rec.node_size as u64 - 256;
    let mut byte_number = 0u64;
    let mut map_node = 0u32;
    *num_map_nodes = 0;

    'outer: loop {
        while byte_number < map_record_length {
            let mut byte = [0u8; 1];
            tree.io.read(map_record_start + byte_number, &mut byte);
            if byte_tracker < map.len() {
                map[byte_tracker] = byte[0];
            }
            byte_tracker += 1;
            byte_number += 1;
            for i in 0..8 {
                if (byte[0] & (1 << (7 - i))) == 0 {
                    free_nodes += 1;
                }
                total_nodes += 1;
                if total_nodes == tree.header_rec.total_nodes {
                    break 'outer;
                }
            }
        }
        let descriptor = match read_bt_node_descriptor(map_node, tree) {
            Some(d) => d,
            None => break,
        };
        map_node = descriptor.f_link;
        *num_map_nodes += 1;
        if map_node == 0 {
            crate::util::buffer_printf(&format!(
                "BTREE CONSISTENCY ERROR: Not enough map nodes allocated! Allocated for: {}, needed: {}\r\n",
                total_nodes, tree.header_rec.total_nodes
            ));
            *err_count += 1;
            break;
        }
        map_record_start = (map_node as u64) * (tree.header_rec.node_size as u64) + 14;
        map_record_length = tree.header_rec.node_size as u64 - 20;
        byte_number = 0;
    }

    if free_nodes != tree.header_rec.free_nodes {
        crate::util::buffer_printf(&format!(
            "BTREE CONSISTENCY ERROR: Free nodes {} differ from actually allocated {}\r\n",
            tree.header_rec.free_nodes, free_nodes
        ));
        *err_count += 1;
    }
    map
}

pub fn debug_b_tree(tree: &mut BTree, display_tree: bool) -> i32 {
    let mut error_count = 0u32;
    crate::util::buffer_printf("Mapping nodes...\n");
    let mut num_map_nodes = 0u32;
    let map = map_nodes(tree, &mut num_map_nodes, &mut error_count);

    crate::util::buffer_printf("Initializing height table...\n");
    let mut height_table = vec![0u32; tree.header_rec.tree_depth as usize + 1];

    let mut traverse_count = 0u32;
    let linear_count: u32;
    if tree.header_rec.root_node == 0 {
        if tree.header_rec.first_leaf_node == 0 && tree.header_rec.last_leaf_node == 0 {
            traverse_count = 0;
            linear_count = 0;
        } else {
            crate::util::buffer_printf(&format!(
                "BTREE CONSISTENCY ERROR: First leaf node ({}) and last leaf node ({}) inconsistent with empty BTree\r\n",
                tree.header_rec.first_leaf_node, tree.header_rec.last_leaf_node
            ));
            if height_table.len() < 2 {
                height_table.resize(2, 0);
            }
            if tree.header_rec.first_leaf_node != 0 {
                height_table[1] = tree.header_rec.first_leaf_node;
            } else {
                height_table[1] = tree.header_rec.last_leaf_node;
            }
            linear_count = linear_check(&height_table, &map, tree, &mut error_count);
        }
    } else {
        crate::util::buffer_printf("Performing tree traversal...\r\n");
        let (tc, _first, _last) = traverse_node(
            tree.header_rec.root_node,
            tree,
            &map,
            0,
            &mut height_table,
            &mut error_count,
            display_tree,
        );
        traverse_count = tc;
        crate::util::buffer_printf("Performing linear traversal...\r\n");
        linear_count = linear_check(&height_table, &map, tree, &mut error_count);
    }

    crate::util::buffer_printf(&format!("Total traverse nodes: {}\r\n", traverse_count));
    crate::util::buffer_printf(&format!("Total linear nodes: {}\r\n", linear_count));
    crate::util::buffer_printf(&format!("Error count: {}\r\n", error_count));
    if traverse_count != linear_count {
        crate::util::buffer_printf(
            "BTREE CONSISTENCY ERROR: Linear count and traverse count are inconsistent\r\n",
        );
    }
    if traverse_count
        != tree
            .header_rec
            .total_nodes
            .wrapping_sub(tree.header_rec.free_nodes)
            .wrapping_sub(num_map_nodes)
            .wrapping_sub(1)
    {
        crate::util::buffer_printf(&format!(
            "BTREE CONSISTENCY ERROR: Free nodes and total nodes ({}) and traverse count are inconsistent\r\n",
            tree.header_rec.total_nodes - tree.header_rec.free_nodes
        ));
    }
    error_count as i32
}

fn find_free(tree: &mut BTree) -> u32 {
    let mut map_record_start = get_record_offset(2, 0, tree);
    let mut map_record_length = tree.header_rec.node_size as u64 - 256;
    let mut map_node = 0u32;
    let mut byte_number = 0u64;
    loop {
        while byte_number < map_record_length {
            let mut byte = [0u8; 1];
            tree.io.read(map_record_start + byte_number, &mut byte);
            if byte[0] != 0xFF {
                for i in 0..8u64 {
                    if (byte[0] & (1 << (7 - i))) == 0 {
                        byte[0] |= 1 << (7 - i);
                        tree.header_rec.free_nodes = tree.header_rec.free_nodes.wrapping_sub(1);
                        hfs_assert(write_bt_header_rec(tree), "writeBTHeaderRec");
                        hfs_assert(
                            tree.io.write(map_record_start + byte_number, &byte),
                            "WRITE",
                        );
                        return ((byte_number * 8) + i) as u32;
                    }
                }
            }
            byte_number += 1;
        }
        let descriptor = match read_bt_node_descriptor(map_node, tree) {
            Some(d) => d,
            None => return 0,
        };
        map_node = descriptor.f_link;
        if map_node == 0 {
            return 0;
        }
        map_record_start = (map_node as u64) * (tree.header_rec.node_size as u64) + 14;
        map_record_length = tree.header_rec.node_size as u64 - 20;
        byte_number = 0;
    }
}

fn mark_used(node: u32, tree: &mut BTree) -> bool {
    let mut map_node = 0u32;
    let mut byte_number = node / 8;
    if byte_number >= (tree.header_rec.node_size as u32 - 256) {
        loop {
            let descriptor = match read_bt_node_descriptor(map_node, tree) {
                Some(d) => d,
                None => return false,
            };
            map_node = descriptor.f_link;
            if byte_number > (tree.header_rec.node_size as u32 - 20) {
                byte_number -= tree.header_rec.node_size as u32 - 20;
            } else {
                break;
            }
        }
    }
    let pos = (map_node as u64) * (tree.header_rec.node_size as u64) + 14 + byte_number as u64;
    let mut byte = [0u8; 1];
    hfs_assert(tree.io.read(pos, &mut byte), "READ");
    byte[0] |= 1 << (7 - (node % 8));
    hfs_assert(tree.io.write(pos, &byte), "WRITE");
    true
}

fn grow_b_tree(tree: &mut BTree) -> bool {
    let node_size = tree.header_rec.node_size as u64;
    let target_size;
    {
        let raw = match tree.io.as_raw_file() {
            Some(r) => r,
            None => return false,
        };
        let fork = unsafe { &mut *raw.fork_data };
        target_size = fork.logical_size + fork.clump_size as u64;
        crate::hfs::rawfile::allocate(raw, target_size);
    }
    let new_logical = {
        let raw = match tree.io.as_raw_file() {
            Some(r) => r,
            None => return false,
        };
        unsafe { (*raw.fork_data).logical_size }
    };
    let increased_nodes = (new_logical / node_size) as i64 - tree.header_rec.total_nodes as i64;
    if increased_nodes <= 0 {
        return false;
    }
    let increased_nodes = increased_nodes as u32;
    let mut new_nodes_start = tree.header_rec.total_nodes / (tree.header_rec.node_size as u32);
    tree.header_rec.free_nodes = tree.header_rec.free_nodes.wrapping_add(increased_nodes);
    tree.header_rec.total_nodes = tree.header_rec.total_nodes.wrapping_add(increased_nodes);
    let mut byte_number = tree.header_rec.total_nodes / 8;
    let buffer = vec![0u8; (tree.header_rec.node_size as usize).saturating_sub(20)];

    if byte_number < (tree.header_rec.node_size as u32 - 256) {
        hfs_assert(write_bt_header_rec(tree), "writeBTHeaderRec");
        return true;
    } else {
        byte_number -= tree.header_rec.node_size as u32 - 256;
        let mut map_node = 0u32;
        loop {
            let mut descriptor = match read_bt_node_descriptor(map_node, tree) {
                Some(d) => d,
                None => return false,
            };
            if descriptor.f_link == 0 {
                descriptor.f_link = new_nodes_start;
                hfs_assert(
                    write_bt_node_descriptor(&descriptor, map_node, tree),
                    "writeBTNodeDescriptor",
                );

                let new_descriptor = BTNodeDescriptor {
                    f_link: 0,
                    b_link: 0,
                    kind: kBTMapNode,
                    height: 0,
                    num_records: 1,
                    reserved: 0,
                };
                hfs_assert(
                    write_bt_node_descriptor(&new_descriptor, descriptor.f_link, tree),
                    "writeBTNodeDescriptor",
                );

                let new_node_offset = (descriptor.f_link as u64) * node_size;
                hfs_assert(
                    tree.io.write(
                        new_node_offset + 14,
                        &buffer[..(tree.header_rec.node_size as usize - 20)],
                    ),
                    "WRITE",
                );
                let mut off = [0u8; 2];
                put_be_u16(&mut off, 14);
                hfs_assert(
                    tree.io.write(new_node_offset + node_size - 2, &off),
                    "WRITE",
                );
                put_be_u16(&mut off, 14 + tree.header_rec.node_size - 20);
                hfs_assert(
                    tree.io.write(new_node_offset + node_size - 4, &off),
                    "WRITE",
                );

                hfs_assert(mark_used(new_nodes_start, tree), "markUsed");
                tree.header_rec.free_nodes = tree.header_rec.free_nodes.wrapping_sub(1);
                new_nodes_start += 1;
                map_node = descriptor.f_link;
            } else {
                map_node = descriptor.f_link;
            }

            if byte_number > (tree.header_rec.node_size as u32 - 20) {
                byte_number -= tree.header_rec.node_size as u32 - 20;
            } else {
                hfs_assert(write_bt_header_rec(tree), "writeBTHeaderRec");
                return true;
            }
        }
    }
}

fn get_new_node(tree: &mut BTree) -> u32 {
    if tree.header_rec.free_nodes == 0 {
        grow_b_tree(tree);
    }
    find_free(tree)
}

fn remove_node(tree: &mut BTree, node: u32) -> bool {
    let mut map_record_start = get_record_offset(2, 0, tree);
    let mut map_record_length = tree.header_rec.node_size as u32 - 256;
    let mut map_node = 0u32;
    let mut map_index = node;
    while (map_index / 8) >= map_record_length {
        let descriptor = match read_bt_node_descriptor(map_node, tree) {
            Some(d) => d,
            None => return false,
        };
        map_node = descriptor.f_link;
        if map_node == 0 {
            hfs_panic("Cannot remove node because I can't map it!");
        }
        map_record_start = (map_node as u64) * (tree.header_rec.node_size as u64) + 14;
        map_record_length = tree.header_rec.node_size as u32 - 20;
        map_index = map_index.wrapping_sub(map_record_length * 8);
    }

    let pos = map_record_start + (map_index / 8) as u64;
    let mut byte = [0u8; 1];
    tree.io.read(pos, &mut byte);
    byte[0] &= !(1 << (7 - (map_index % 8)));
    tree.header_rec.free_nodes = tree.header_rec.free_nodes.wrapping_add(1);

    let descriptor = match read_bt_node_descriptor(node, tree) {
        Some(d) => d,
        None => return false,
    };
    if tree.header_rec.first_leaf_node == node {
        tree.header_rec.first_leaf_node = descriptor.f_link;
    }
    if tree.header_rec.last_leaf_node == node {
        tree.header_rec.last_leaf_node = descriptor.b_link;
    }
    if node == tree.header_rec.root_node {
        tree.header_rec.root_node = 0;
    }
    if descriptor.b_link != 0 {
        if let Some(mut other) = read_bt_node_descriptor(descriptor.b_link, tree) {
            other.f_link = descriptor.f_link;
            hfs_assert(
                write_bt_node_descriptor(&other, descriptor.b_link, tree),
                "writeBTNodeDescriptor",
            );
        }
    }
    if descriptor.f_link != 0 {
        if let Some(mut other) = read_bt_node_descriptor(descriptor.f_link, tree) {
            other.b_link = descriptor.b_link;
            hfs_assert(
                write_bt_node_descriptor(&other, descriptor.f_link, tree),
                "writeBTNodeDescriptor",
            );
        }
    }
    hfs_assert(tree.io.write(pos, &byte), "WRITE");
    hfs_assert(write_bt_header_rec(tree), "writeBTHeaderRec");
    true
}

fn split_node(node: u32, descriptor: &mut BTNodeDescriptor, tree: &mut BTree) -> u32 {
    let nodes_to_move = (descriptor.num_records as i32)
        - ((descriptor.num_records as i32) / 2);
    let half = (descriptor.num_records as i32) / 2;

    let to_move = get_record_offset(half, node, tree);
    let to_move_end = get_record_offset(descriptor.num_records as i32, node, tree);
    let to_move_length = to_move_end.saturating_sub(to_move) as usize;
    let mut buffer = vec![0u8; to_move_length];
    hfs_assert(tree.io.read(to_move, &mut buffer), "READ");

    let node_size = tree.header_rec.node_size as u64;
    let offsets_to_move = (node as u64) * node_size + node_size
        - 2u64 * (descriptor.num_records as u64 + 1);
    let offsets_to_move_length = 2usize * (nodes_to_move as usize + 1);
    let mut offsets_buffer = vec![0u8; offsets_to_move_length];
    hfs_assert(tree.io.read(offsets_to_move, &mut offsets_buffer), "READ");

    let mut offsets = Vec::with_capacity(nodes_to_move as usize + 1);
    for i in 0..(nodes_to_move as usize + 1) {
        offsets.push(be_u16(&offsets_buffer[i * 2..i * 2 + 2]) as i32);
    }
    let internal_offset = offsets[nodes_to_move as usize] - 14;
    for o in offsets.iter_mut() {
        *o -= internal_offset;
    }
    for (i, o) in offsets.iter().enumerate() {
        put_be_u16(
            &mut offsets_buffer[i * 2..i * 2 + 2],
            *o as u16,
        );
    }

    let new_node_num = get_new_node(tree);
    let new_node_offset = (new_node_num as u64) * node_size;

    let new_descriptor = BTNodeDescriptor {
        f_link: descriptor.f_link,
        b_link: node,
        kind: descriptor.kind,
        height: descriptor.height,
        num_records: nodes_to_move as u16,
        reserved: 0,
    };
    hfs_assert(
        write_bt_node_descriptor(&new_descriptor, new_node_num, tree),
        "writeBTNodeDescriptor",
    );

    if new_descriptor.f_link != 0 {
        if let Some(mut f_descriptor) = read_bt_node_descriptor(new_descriptor.f_link, tree) {
            f_descriptor.b_link = new_node_num;
            hfs_assert(
                write_bt_node_descriptor(&f_descriptor, new_descriptor.f_link, tree),
                "writeBTNodeDescriptor",
            );
        }
    }

    descriptor.f_link = new_node_num;
    descriptor.num_records /= 2;
    hfs_assert(
        write_bt_node_descriptor(descriptor, node, tree),
        "writeBTNodeDescriptor",
    );

    hfs_assert(
        tree.io.write(new_node_offset + 14, &buffer[..to_move_length]),
        "WRITE",
    );
    hfs_assert(
        tree.io.write(
            new_node_offset + node_size - (2u64 * (nodes_to_move as u64 + 1)),
            &offsets_buffer[..offsets_to_move_length],
        ),
        "WRITE",
    );

    if descriptor.kind == kBTLeafNode && node == tree.header_rec.last_leaf_node {
        tree.header_rec.last_leaf_node = new_node_num;
        hfs_assert(write_bt_header_rec(tree), "writeBTHeaderRec");
    }
    new_node_num
}

fn move_records_down(
    tree: &mut BTree,
    descriptor: &BTNodeDescriptor,
    record: i32,
    node: u32,
    length: i32,
    move_offsets: i32,
) -> bool {
    let first_record_start = get_record_offset(record, node, tree);
    let last_record_end = get_record_offset(descriptor.num_records as i32, node, tree);
    let record_len = last_record_end.saturating_sub(first_record_start) as usize;
    let mut records = vec![0u8; record_len];
    hfs_assert(tree.io.read(first_record_start, &mut records), "READ");

    let node_size = tree.header_rec.node_size as u64;
    let first_offset_start = (node as u64) * node_size + node_size
        - 2u64 * (descriptor.num_records as u64 + 1);
    let last_offset_end =
        (node as u64) * node_size + node_size - 2u64 * (record as u64);
    let offsets_len = last_offset_end.saturating_sub(first_offset_start) as usize;
    let mut offsets_bytes = vec![0u8; offsets_len];
    hfs_assert(
        tree.io.read(first_offset_start, &mut offsets_bytes),
        "READ",
    );
    let n_offsets = offsets_len / 2;
    for i in 0..n_offsets {
        let mut v = be_u16(&offsets_bytes[i * 2..i * 2 + 2]);
        v = v.wrapping_add(length as i16 as u16);
        put_be_u16(&mut offsets_bytes[i * 2..i * 2 + 2], v);
    }

    let dest = (first_record_start as i64 + length as i64) as u64;
    hfs_assert(tree.io.write(dest, &records[..record_len]), "WRITE");

    // C: moveOffsets > 0 writes at firstOffsetStart - 2; moveOffsets < 0
    // writes at firstOffsetStart + 2. The offset array grows downward.
    let offsets_dest = (first_offset_start as i64 - 2 * move_offsets as i64) as u64;
    hfs_assert(
        tree.io.write(offsets_dest, &offsets_bytes[..offsets_len]),
        "WRITE",
    );
    true
}

fn do_add_record(
    tree: &mut BTree,
    root: u32,
    search_key: &BTreeKey,
    length: usize,
    content: &[u8],
) -> bool {
    let mut descriptor = match read_bt_node_descriptor(root, tree) {
        Some(d) => d,
        None => return false,
    };
    let num_records = descriptor.num_records as usize;
    let mut record_offset: u64 = 0;
    let mut i = 0usize;
    while i < num_records {
        record_offset = get_record_offset(i as i32, root, tree);
        let key = match read_key(tree, record_offset) {
            Some(k) => k,
            None => return false,
        };
        let res = compare_keys(tree, &key, search_key);
        if res == 0 {
            return false;
        } else if res > 0 {
            break;
        }
        i += 1;
    }

    if i != num_records {
        let total = 2 + search_key.key_length() as i32 + length as i32;
        move_records_down(tree, &descriptor, i as i32, root, total, 1);
        hfs_assert(key_write(tree, record_offset, search_key), "WRITE_KEY");
        hfs_assert(
            tree.io.write(
                record_offset + 2 + search_key.key_length() as u64,
                &content[..length],
            ),
            "WRITE",
        );
        let mut off = [0u8; 2];
        put_be_u16(
            &mut off,
            (record_offset - (root as u64) * (tree.header_rec.node_size as u64)) as u16,
        );
        hfs_assert(
            tree.io.write(
                (root as u64) * (tree.header_rec.node_size as u64)
                    + (tree.header_rec.node_size as u64)
                    - 2 * (i as u64 + 1),
                &off,
            ),
            "WRITE",
        );
    } else {
        record_offset = get_record_offset(i as i32, root, tree);
        hfs_assert(key_write(tree, record_offset, search_key), "WRITE_KEY");
        hfs_assert(
            tree.io.write(
                record_offset + 2 + search_key.key_length() as u64,
                &content[..length],
            ),
            "WRITE",
        );
        let mut off = [0u8; 2];
        put_be_u16(
            &mut off,
            ((record_offset + 2 + search_key.key_length() as u64 + length as u64)
                - (root as u64) * (tree.header_rec.node_size as u64)) as u16,
        );
        hfs_assert(
            tree.io.write(
                (root as u64) * (tree.header_rec.node_size as u64)
                    + (tree.header_rec.node_size as u64)
                    - 2 * (descriptor.num_records as u64 + 2),
                &off,
            ),
            "WRITE",
        );
    }

    descriptor.num_records += 1;
    if descriptor.height == 1 {
        tree.header_rec.leaf_records += 1;
    }
    hfs_assert(
        write_bt_node_descriptor(&descriptor, root, tree),
        "writeBTNodeDescriptor",
    );
    hfs_assert(write_bt_header_rec(tree), "writeBTHeaderRec");
    true
}

fn add_record(
    tree: &mut BTree,
    root: u32,
    search_key: &BTreeKey,
    length: usize,
    content: &[u8],
    call_again: &mut bool,
) -> u32 {
    let mut descriptor = match read_bt_node_descriptor(root, tree) {
        Some(d) => d,
        None => return 0,
    };
    let free_space = get_free_space(root, &descriptor, tree);
    let num_records = descriptor.num_records as usize;
    let mut last_record_data_offset: u64 = 0;
    let mut i = 0usize;

    while i < num_records {
        let record_offset = get_record_offset(i as i32, root, tree);
        let key = match read_key(tree, record_offset) {
            Some(k) => k,
            None => return 0,
        };
        let record_data_offset = record_offset + key.key_length() as u64 + 2;
        let res = compare_keys(tree, &key, search_key);
        if res == 0 {
            return 0;
        } else if res > 0 {
            break;
        }
        last_record_data_offset = record_data_offset;
        i += 1;
    }

    if descriptor.kind == kBTLeafNode {
        if free_space
            < (2 + search_key.key_length() as usize + length + 2) as u64
        {
            let new_node = split_node(root, &mut descriptor, tree);
            if i < descriptor.num_records as usize {
                do_add_record(tree, root, search_key, length, content);
            } else {
                do_add_record(tree, new_node, search_key, length, content);
            }
            return new_node;
        } else {
            do_add_record(tree, root, search_key, length, content);
            return 0;
        }
    } else {
        let node_to_traverse: u32;
        if last_record_data_offset == 0 {
            if descriptor.num_records == 0 {
                hfs_panic("empty index node in btree");
            }
            let first_ro = (root as u64) * (tree.header_rec.node_size as u64) + 14;
            let key = match read_key(tree, first_ro) {
                Some(k) => k,
                None => return 0,
            };
            let record_data_offset = first_ro + key.key_length() as u64 + 2;
            let child = get_node_number_from_pointer_record(record_data_offset, tree.io.as_mut());
            if search_key.key_length() != key.key_length() {
                if search_key.key_length() > key.key_length()
                    && free_space < (search_key.key_length() - key.key_length()) as u64
                {
                    *call_again = true;
                    return split_node(root, &mut descriptor, tree);
                }
                move_records_down(
                    tree,
                    &descriptor,
                    1,
                    root,
                    search_key.key_length() as i32 - key.key_length() as i32,
                    0,
                );
            }
            // record_offset is the offset of the first record (computed above).
            let record_offset = first_ro;
            hfs_assert(key_write(tree, record_offset, search_key), "WRITE_KEY");
            hfs_assert(
                tree.io.write(
                    record_offset + 2 + search_key.key_length() as u64,
                    &child.to_be_bytes(),
                ),
                "WRITE",
            );
            node_to_traverse = child;
        } else {
            node_to_traverse = get_node_number_from_pointer_record(
                last_record_data_offset,
                tree.io.as_mut(),
            );
        }

        let new_node = add_record(
            tree,
            node_to_traverse,
            search_key,
            length,
            content,
            call_again,
        );
        if new_node == 0 {
            return 0;
        }
        let key = match read_key(
            tree,
            (new_node as u64) * (tree.header_rec.node_size as u64) + 14,
        ) {
            Some(k) => k,
            None => return 0,
        };
        let content_bytes = new_node.to_be_bytes();
        if free_space
            < (2u64 + key.key_length() as u64 + 4 + 2) as u64
        {
            let split = split_node(root, &mut descriptor, tree);
            let last_left = if descriptor.num_records > 0 {
                let lro = get_record_offset(
                    descriptor.num_records as i32 - 1,
                    root,
                    tree,
                );
                read_key(tree, lro)
            } else {
                None
            };
            let insert_left = match last_left {
                Some(lk) => compare_keys(tree, &key, &lk) <= 0,
                None => true,
            };
            if insert_left {
                do_add_record(tree, root, &key, 4, &content_bytes);
            } else {
                do_add_record(tree, split, &key, 4, &content_bytes);
            }
            return split;
        } else {
            do_add_record(tree, root, &key, 4, &content_bytes);
            return 0;
        }
    }
}

fn increase_height(tree: &mut BTree, new_node: u32) -> bool {
    let old_root = tree.header_rec.root_node;
    let node_size = tree.header_rec.node_size as u64;
    let old_root_key = match read_key(tree, (old_root as u64) * node_size + 14) {
        Some(k) => k,
        None => return false,
    };
    let new_node_key = match read_key(tree, (new_node as u64) * node_size + 14) {
        Some(k) => k,
        None => return false,
    };
    let new_root = get_new_node(tree);
    let new_descriptor = BTNodeDescriptor {
        f_link: 0,
        b_link: 0,
        kind: kBTIndexNode,
        height: tree.header_rec.tree_depth as u8 + 1,
        num_records: 2,
        reserved: 0,
    };

    let old_root_offset: u16 = 14;
    let new_node_offset: u16 =
        old_root_offset + 2 + old_root_key.key_length() + 4;
    let free_offset: u16 =
        new_node_offset + 2 + new_node_key.key_length() + 4;

    tree.header_rec.root_node = new_root;
    tree.header_rec.tree_depth = new_descriptor.height as u16;

    hfs_assert(
        key_write(tree, (new_root as u64) * node_size + old_root_offset as u64, &old_root_key),
        "WRITE_KEY",
    );
    hfs_assert(
        tree.io.write(
            (new_root as u64) * node_size
                + old_root_offset as u64
                + 2
                + old_root_key.key_length() as u64,
            &old_root.to_be_bytes(),
        ),
        "WRITE",
    );
    hfs_assert(
        key_write(tree, (new_root as u64) * node_size + new_node_offset as u64, &new_node_key),
        "WRITE_KEY",
    );
    hfs_assert(
        tree.io.write(
            (new_root as u64) * node_size
                + new_node_offset as u64
                + 2
                + new_node_key.key_length() as u64,
            &new_node.to_be_bytes(),
        ),
        "WRITE",
    );

    let mut b = [0u8; 2];
    put_be_u16(&mut b, old_root_offset);
    hfs_assert(
        tree.io.write(
            (new_root as u64) * node_size + node_size - 2,
            &b,
        ),
        "WRITE",
    );
    put_be_u16(&mut b, new_node_offset);
    hfs_assert(
        tree.io.write(
            (new_root as u64) * node_size + node_size - 4,
            &b,
        ),
        "WRITE",
    );
    put_be_u16(&mut b, free_offset);
    hfs_assert(
        tree.io.write(
            (new_root as u64) * node_size + node_size - 6,
            &b,
        ),
        "WRITE",
    );

    hfs_assert(
        write_bt_node_descriptor(&new_descriptor, new_root, tree),
        "writeBTNodeDescriptor",
    );
    hfs_assert(write_bt_header_rec(tree), "writeBTHeaderRec");
    true
}

pub fn add_to_b_tree(
    tree: &mut BTree,
    search_key: &BTreeKey,
    length: usize,
    content: &[u8],
) -> bool {
    if tree.header_rec.root_node != 0 {
        loop {
            let mut call_again = false;
            let new_node = add_record(
                tree,
                tree.header_rec.root_node,
                search_key,
                length,
                content,
                &mut call_again,
            );
            if new_node != 0 {
                increase_height(tree, new_node);
            }
            if !call_again {
                break;
            }
        }
    } else {
        let root = get_new_node(tree);
        tree.header_rec.root_node = root;
        tree.header_rec.first_leaf_node = root;
        tree.header_rec.last_leaf_node = root;
        tree.header_rec.leaf_records = 1;
        tree.header_rec.tree_depth = 1;

        let new_descriptor = BTNodeDescriptor {
            f_link: 0,
            b_link: 0,
            kind: kBTLeafNode,
            height: 1,
            num_records: 1,
            reserved: 0,
        };
        let node_size = tree.header_rec.node_size as u64;
        let offset: u16 = 14;
        let free_offset: u16 =
            offset + 2 + search_key.key_length() + length as u16;

        hfs_assert(
            key_write(tree, (root as u64) * node_size + offset as u64, search_key),
            "WRITE_KEY",
        );
        hfs_assert(
            tree.io.write(
                (root as u64) * node_size + offset as u64 + 2 + search_key.key_length() as u64,
                &content[..length],
            ),
            "WRITE",
        );

        let mut b = [0u8; 2];
        put_be_u16(&mut b, offset);
        hfs_assert(
            tree.io.write((root as u64) * node_size + node_size - 2, &b),
            "WRITE",
        );
        put_be_u16(&mut b, free_offset);
        hfs_assert(
            tree.io.write((root as u64) * node_size + node_size - 4, &b),
            "WRITE",
        );
        hfs_assert(
            write_bt_node_descriptor(&new_descriptor, root, tree),
            "writeBTNodeDescriptor",
        );
        hfs_assert(write_bt_header_rec(tree), "writeBTHeaderRec");
    }
    true
}

fn remove_record(
    tree: &mut BTree,
    root: u32,
    search_key: &BTreeKey,
    call_again: &mut bool,
    gone: &mut bool,
) -> u32 {
    *gone = false;
    let mut descriptor = match read_bt_node_descriptor(root, tree) {
        Some(d) => d,
        None => return 0,
    };
    let free_space = get_free_space(root, &descriptor, tree);
    let mut check_for_changed_key = false;
    let mut node_to_traverse = 0u32;
    let mut record_offset: u64 = 0;
    let mut child_index: usize = 0;
    let mut found = false;
    let mut i = 0usize;
    let num_records = descriptor.num_records as usize;

    while i < num_records {
        let ro = get_record_offset(i as i32, root, tree);
        let key = match read_key(tree, ro) {
            Some(k) => k,
            None => return 0,
        };
        let rdo = ro + key.key_length() as u64 + 2;
        let res = compare_keys(tree, &key, search_key);
        if res == 0 {
            if descriptor.kind == kBTLeafNode {
                if i != num_records - 1 {
                    let next_ro = get_record_offset(i as i32 + 1, root, tree);
                    let length = (next_ro as i64 - ro as i64) as i32;
                    move_records_down(tree, &descriptor, i as i32 + 1, root, -length, -1);
                }
                descriptor.num_records -= 1;
                tree.header_rec.leaf_records = tree.header_rec.leaf_records.wrapping_sub(1);
                hfs_assert(
                    write_bt_node_descriptor(&descriptor, root, tree),
                    "writeBTNodeDescriptor",
                );
                hfs_assert(write_bt_header_rec(tree), "writeBTHeaderRec");
                if descriptor.num_records >= 1 {
                    return 0;
                } else {
                    remove_node(tree, root);
                    *gone = true;
                    return 0;
                }
            } else {
                node_to_traverse =
                    get_node_number_from_pointer_record(rdo, tree.io.as_mut());
                check_for_changed_key = true;
                child_index = i;
                record_offset = ro;
                found = true;
                break;
            }
        } else if res > 0 {
            if descriptor.kind == kBTLeafNode || i == 0 {
                return 0;
            } else {
                let prev_ro = get_record_offset(i as i32 - 1, root, tree);
                let prev_key = match read_key(tree, prev_ro) {
                    Some(k) => k,
                    None => return 0,
                };
                let prev_rdo = prev_ro + prev_key.key_length() as u64 + 2;
                node_to_traverse =
                    get_node_number_from_pointer_record(prev_rdo, tree.io.as_mut());
                child_index = i - 1;
                record_offset = prev_ro;
                found = true;
                break;
            }
        }
        i += 1;
    }

    if !found {
        if descriptor.kind == kBTLeafNode || descriptor.num_records == 0 {
            return 0;
        }
        let idx = descriptor.num_records as usize - 1;
        let ro = get_record_offset(idx as i32, root, tree);
        let key = match read_key(tree, ro) {
            Some(k) => k,
            None => return 0,
        };
        let rdo = ro + key.key_length() as u64 + 2;
        node_to_traverse = get_node_number_from_pointer_record(rdo, tree.io.as_mut());
        child_index = idx;
        record_offset = ro;
    }

    let mut child_gone = false;
    let new_node = remove_record(
        tree,
        node_to_traverse,
        search_key,
        call_again,
        &mut child_gone,
    );

    if child_gone {
        if child_index != descriptor.num_records as usize - 1 {
            let next_ro = get_record_offset(child_index as i32 + 1, root, tree);
            let length = (next_ro as i64 - record_offset as i64) as i32;
            move_records_down(
                tree,
                &descriptor,
                child_index as i32 + 1,
                root,
                -length,
                -1,
            );
        }
        descriptor.num_records -= 1;
        hfs_assert(
            write_bt_node_descriptor(&descriptor, root, tree),
            "writeBTNodeDescriptor",
        );
    } else if check_for_changed_key {
        let first_ro = get_record_offset(0, node_to_traverse, tree);
        let key = match read_key(tree, first_ro) {
            Some(k) => k,
            None => return 0,
        };
        if search_key.key_length() != key.key_length() {
            if key.key_length() > search_key.key_length()
                && free_space < (key.key_length() - search_key.key_length()) as u64
            {
                *call_again = true;
                return split_node(root, &mut descriptor, tree);
            }
            move_records_down(
                tree,
                &descriptor,
                child_index as i32 + 1,
                root,
                key.key_length() as i32 - search_key.key_length() as i32,
                0,
            );
        }
        hfs_assert(key_write(tree, record_offset, &key), "WRITE_KEY");
        hfs_assert(
            tree.io.write(
                record_offset + 2 + key.key_length() as u64,
                &node_to_traverse.to_be_bytes(),
            ),
            "WRITE",
        );
    }

    if new_node == 0 {
        if descriptor.num_records == 0 {
            remove_node(tree, root);
            *gone = true;
        }
        return 0;
    }

    let key = match read_key(
        tree,
        (new_node as u64) * (tree.header_rec.node_size as u64) + 14,
    ) {
        Some(k) => k,
        None => return 0,
    };
    let content_bytes = new_node.to_be_bytes();
    if free_space < (2u64 + key.key_length() as u64 + 4 + 2) as u64 {
        let split = split_node(root, &mut descriptor, tree);
        let last_left = if descriptor.num_records > 0 {
            let lro = get_record_offset(descriptor.num_records as i32 - 1, root, tree);
            read_key(tree, lro)
        } else {
            None
        };
        let insert_left = match last_left {
            Some(lk) => compare_keys(tree, &key, &lk) <= 0,
            None => true,
        };
        if insert_left {
            do_add_record(tree, root, &key, 4, &content_bytes);
        } else {
            do_add_record(tree, split, &key, 4, &content_bytes);
        }
        if descriptor.num_records == 0 {
            remove_node(tree, root);
            *gone = true;
        }
        return split;
    } else {
        do_add_record(tree, root, &key, 4, &content_bytes);
        return 0;
    }
}

pub fn remove_from_b_tree(tree: &mut BTree, search_key: &BTreeKey) -> bool {
    if tree.header_rec.root_node == 0 {
        return true;
    }
    loop {
        let mut call_again = false;
        let mut gone = false;
        let new_node = remove_record(
            tree,
            tree.header_rec.root_node,
            search_key,
            &mut call_again,
            &mut gone,
        );
        if new_node != 0 {
            increase_height(tree, new_node);
        }
        if !call_again {
            break;
        }
    }
    true
}
