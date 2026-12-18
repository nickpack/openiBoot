//! Logical-to-virtual page map (`ftl-yaftl/l2v.c`).
//!
//! Note: the original implementation's search/update/repack routines are
//! stubbed out (search always returns `L2V_VPN_MISS`, update/repack are
//! empty).  The active initialization/open/TOC restore helpers are ported
//! faithfully.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::types::*;
use super::yaftl_common::{read_multi_pages, read_page};
use crate::error::*;
use crate::util;
use crate::alloc::sync::{Mutex, OnceLock};

fn l2v() -> &'static Mutex<L2VDesc> {
    static L2V: OnceLock<Mutex<L2VDesc>> = OnceLock::new();
    L2V.get_or_init(|| Mutex::new(L2VDesc::default()))
}

pub fn l2v_init(total_pages: u32, num_blocks: u32, pages_per_sublk: u32) -> u32 {
    if num_blocks.saturating_mul(pages_per_sublk) > 0x1FF_0001 {
        util::system_panic("L2V: Tree bitspace not sufficient for geometry\r\n");
    }
    let mut l = l2v().lock().unwrap();
    l.num_blocks = num_blocks;
    l.pages_per_sublk = pages_per_sublk;
    l.num_roots = (total_pages >> 15) + 1;
    l.tree = vec![0x7FC_000C; l.num_roots as usize];
    l.tree_nodes = vec![0; l.num_roots as usize];
    l.updates_since_repack = vec![0; l.num_roots as usize];
    // Pool of 0x10000 nodes; C links every 0x10th node into the free list.
    l.node_count = 0;
    let mut nodes = Vec::with_capacity(0x10000);
    for i in 0..0x10000 {
        nodes.push(L2VNode {
            next: if i < 0xFFF0 { (i + 0x10) as i32 } else { -1 },
        });
    }
    // C iterates 0xFFF0 down to 0 and prepends each, so count = 0x1000 and
    // first node becomes index 0.  Track the count directly.
    l.node_count = 0x1000;
    SUCCESS
}

pub fn l2v_open() {
    let mut toc_index: u32 = 0;
    let mut i: u32;
    let mut page_buffer: Vec<u8>;
    let mut spare_array: Vec<SpareData>;

    loop {
        let (toc_len, gc_pages, bytes_per_page) = {
            let st = state().lock().unwrap();
            (st.toc_array_length as u32, st.gc_pages, st.geometry.bytes_per_page as usize)
        };
        if !(toc_index < toc_len && l2v_node_count() > 128) {
            break;
        }
        let mut gc_index: u32 = 0;
        let mut zone: Vec<u32> = Vec::new();
        {
            let st = state().lock().unwrap();
            while gc_index < gc_pages && toc_index < toc_len {
                let ip = st.toc_array[toc_index as usize].index_page;
                if ip != 0xFFFF_FFFF {
                    zone.push(ip);
                    gc_index += 1;
                }
                toc_index += 1;
            }
        }
        page_buffer = vec![0u8; (gc_index as usize) * bytes_per_page];
        spare_array = vec![SpareData::default(); gc_index as usize];
        let mut st = state().lock().unwrap();
        if read_multi_pages(
            &mut st,
            &zone,
            gc_index,
            &mut page_buffer,
            Some(&mut spare_array),
            0,
            0,
        ) != 1
        {
            for j in 0..gc_index as usize {
                let mut buf = vec![0u8; bytes_per_page];
                let r = {
                    let st2 = &mut *st;
                    read_page(
                        st2,
                        zone[j],
                        &mut buf,
                        Some(&mut spare_array[j]),
                        0,
                        1,
                        0,
                    )
                };
                if r != 0 {
                    spare_array[j].lpn = 0xFFFF_FFFF;
                }
                page_buffer[j * bytes_per_page..(j + 1) * bytes_per_page].copy_from_slice(&buf);
            }
        }
        // Update L2V with read data.
        for j in 0..gc_index as usize {
            if l2v_node_count() <= 128 {
                break;
            }
            let lpn = spare_array[j].lpn;
            if (spare_array[j].type_ & PAGETYPE_INDEX) != 0 && lpn < toc_len {
                let buf_start = j * bytes_per_page;
                let mut toc_buf = vec![0u32; bytes_per_page / 4];
                for (k, w) in toc_buf.iter_mut().enumerate() {
                    let s = buf_start + k * 4;
                    if s + 4 <= page_buffer.len() {
                        *w = u32::from_le_bytes([
                            page_buffer[s],
                            page_buffer[s + 1],
                            page_buffer[s + 2],
                            page_buffer[s + 3],
                        ]);
                    }
                }
                l2v_update_from_toc_value(lpn, &toc_buf);
            }
        }
        i = 0;
        let _ = i;
    }
}

fn l2v_node_count() -> u32 {
    l2v().lock().unwrap().node_count
}

fn l2v_update_from_toc_value(_toc_idx: u32, _toc_buf: &[u32]) {
    // Update is stubbed in the C implementation.
}

pub fn l2v_update_from_toc(toc_idx: u32, toc_buffer: &[u32]) {
    let (entries_per_page, node_count) = {
        let st = state().lock().unwrap();
        (st.toc_entries_per_page as u32, l2v_node_count())
    };
    l2v_update_from_toc_impl(toc_idx, entries_per_page, toc_buffer, node_count);
}

/// Like [`l2v_update_from_toc`] but usable while the caller already holds the
/// global YAFTL state lock.
pub fn l2v_update_from_toc_table(toc_idx: u32, entries_per_page: u32, toc_buffer: &[u32]) {
    let node_count = l2v_node_count();
    l2v_update_from_toc_impl(toc_idx, entries_per_page, toc_buffer, node_count);
}

fn l2v_update_from_toc_impl(toc_idx: u32, entries_per_page: u32, toc_buf: &[u32], mut node_count: u32) {
    let mut entry: u32 = 0xFFFF_FFFF;
    let mut count: u32 = 0;
    let mut lpn = toc_idx * entries_per_page;
    let mut first_lpn: u32 = 0xFFFF_FFFF;
    let mut i = 0usize;
    while i < entries_per_page as usize && node_count > 128 {
        let cur = *toc_buf.get(i).unwrap_or(&0xFFFF_FFFF);
        if count == 0 {
            entry = cur;
            first_lpn = lpn;
            count = 1;
            i += 1;
            lpn += 1;
            continue;
        }
        if entry == 0xFFFF_FFFF {
            if cur == 0xFFFF_FFFF {
                count += 1;
                i += 1;
                lpn += 1;
                continue;
            }
            entry = L2V_VPN_SPECIAL;
        } else if entry.wrapping_add(count) == cur {
            count += 1;
            i += 1;
            lpn += 1;
            continue;
        }
        l2v_update(first_lpn, count, entry);
        entry = cur;
        first_lpn = lpn;
        count = 1;
        i += 1;
        lpn += 1;
    }
    let _ = &mut node_count;
}

pub fn l2v_update(_start: u32, _count: u32, _vpn: u32) {}

pub fn l2v_search(c: &mut GCReadC) {
    // Stubbed in the original: always signal a miss and advance the span.
    c.vpn = L2V_VPN_MISS;
    c.span += 1;
}

pub fn l2v_repack(_root_num: u32) {}
