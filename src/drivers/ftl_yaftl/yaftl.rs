//! Main YAFTL FTL implementation (port of `ftl-yaftl/yaftl.c`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::l2v;
use super::types::*;
use super::yaftl_common;
use super::yaftl_gc;
use crate::error::*;
use crate::ftl::{self, FtlCore, FtlDevice, FtlOps};
use crate::util;
use crate::vfl::{VflDevice, VflInfo};
use crate::alloc::sync::{Arc, Mutex, Weak};

fn read_u16(b: &[u8], off: usize) -> u16 {
    if off + 2 <= b.len() {
        u16::from_le_bytes([b[off], b[off + 1]])
    } else {
        0
    }
}

fn read_u32(b: &[u8], off: usize) -> u32 {
    if off + 4 <= b.len() {
        u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
    } else {
        0
    }
}

fn write_u16(b: &mut [u8], off: usize, v: u16) {
    if off + 2 <= b.len() {
        b[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
}

fn write_u32(b: &mut [u8], off: usize, v: u32) {
    if off + 4 <= b.len() {
        b[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
}

fn get_vfl_info_u16(vfl: &mut VflDevice, item: VflInfo) -> (u32, u16) {
    let mut b = [0u8; 2];
    let r = vfl.get_info(item, &mut b);
    (r, u16::from_le_bytes(b))
}

fn vfl_stats_bytes(st: &mut YaftlState) -> Vec<u8> {
    let mut size: u32 = 0;
    let vfl = st.vfl();
    let ptr = vfl.get_stats(&mut size);
    if ptr.is_null() || size == 0 {
        return Vec::new();
    }
    unsafe { core::slice::from_raw_parts(ptr as *const u8, size as usize).to_vec() }
}

fn btoc_init(st: &mut YaftlState) -> u32 {
    st.num_btoc_caches = 4;
    st.btoc_curr_usn = 0;
    st.unkac_2 = 2;
    st.unkb0_1 = 1;
    st.btoc_cache_usn = vec![0; 4];
    st.btoc_cache_blocks = vec![-1; 4];
    st.btoc_cache_missing = (1u32 << 4) - 1;
    st.unk80_3 = 3;
    st.unkb4_buffer = vec![-1; 2];
    let pps = st.pages_per_sublk() as usize;
    st.unkb8_buffer = vec![vec![0xFFFF_FFFFu32; pps]; 2];
    let toc_words = st.toc_pages_per_block as usize * st.bytes_per_page() / 4;
    st.btoc_caches = vec![vec![0xFFFF_FFFFu32; toc_words]; 4];
    SUCCESS
}

fn update_btoc_cache(st: &mut YaftlState) {
    let ub = st.latest_user_blk.block_num as i32;
    let ib = st.latest_index_blk.block_num as i32;
    for b in st.btoc_cache_blocks.iter_mut() {
        if *b == -3 {
            *b = ub;
        }
        if *b == -2 {
            *b = ib;
        }
    }
}

fn yaftl_init(st: &mut YaftlState) -> u32 {
    if st.inited {
        util::system_panic("Oh shit, yaftl already initialized!\r\n");
    }
    let vfl_addr = st.vfl_addr;
    let mut fresh = YaftlState::default();
    fresh.vfl_addr = vfl_addr;
    *st = fresh;

    st.last_toc_page_read = 0xFFFF_FFFF;
    st.ftl_cxt_page = 0xFFFF_FFFF;
    st.num_caches = 10;
    st.num_toc_caches = 10;
    st.unk188_0x63 = 0x63;

    let mut error = 0u32;
    let (r, pps, nb, bpp, tb, meta, unkn) = {
        let vfl = st.vfl();
        let (r0, pps) = get_vfl_info_u16(vfl, VflInfo::PagesPerBlockTotalBanks);
        let (r1, nb) = get_vfl_info_u16(vfl, VflInfo::SomethingFromVFLCxt);
        let (r2, bpp) = get_vfl_info_u16(vfl, VflInfo::BytesPerPageFtl);
        let (r3, tb) = get_vfl_info_u16(vfl, VflInfo::TotalBanks);
        let (r4, meta) = get_vfl_info_u16(vfl, VflInfo::MetaBytes0xC);
        let (r5, unkn) = get_vfl_info_u16(vfl, VflInfo::Unkn20_1);
        (
            r0 | r1 | r2 | r3 | r4 | r5,
            pps,
            nb,
            bpp,
            tb,
            meta,
            unkn,
        )
    };
    st.geometry.pages_per_sublk = pps;
    st.geometry.num_blocks = nb;
    st.geometry.bytes_per_page = bpp;
    st.geometry.total_banks_ftl = tb;
    st.geometry.spare_data_size = meta.wrapping_mul(unkn);
    st.geometry.total_usable_pages =
        (st.geometry.pages_per_sublk as u32).wrapping_mul(st.geometry.num_blocks as u32);
    error |= r;
    if failed(error) {
        util::system_panic("yaftl: vfl get info failed!\r\n");
    }
    if st.geometry.spare_data_size != 0xC {
        util::system_panic("yaftl: spareDataSize isn't 0xC!\r\n");
    }
    util::buffer_printf("yaftl: got information from VFL.\r\n");
    util::buffer_printf(&format!(
        "pagesPerSublk: {}\r\nnumBlocks: {}\r\nbytesPerPage: {}\r\ntotal_banks_ftl: {}\r\ntotal_usable_pages: {}\r\n",
        st.geometry.pages_per_sublk,
        st.geometry.num_blocks,
        st.geometry.bytes_per_page,
        st.geometry.total_banks_ftl,
        st.geometry.total_usable_pages
    ));

    let pps = st.geometry.pages_per_sublk as u64;
    let bpp = st.geometry.bytes_per_page as u64;
    if bpp == 0 {
        util::system_panic("yaftl: bytesPerPage is zero!\r\n");
    }
    let tpb = util::ceil_divide(pps * 4, bpp);
    st.toc_pages_per_block = tpb as u16;
    st.toc_entries_per_page = (bpp / 4) as u16;

    let bpp_usize = st.bytes_per_page();
    let tpb_usize = st.toc_pages_per_block as usize;
    let pps_usize = st.pages_per_sublk() as usize;
    st.page_buffer = vec![0u8; bpp_usize];
    st.toc_page_buffer = vec![0u8; bpp_usize];
    st.page_buffer2 = vec![0u8; bpp_usize.saturating_mul(tpb_usize)];
    st.spare_buffer19 = vec![
        SpareData::default();
        32usize.saturating_mul(st.geometry.total_banks_ftl as usize)
    ];
    st.buffer20 = vec![SpareData::default(); pps_usize];

    let num_blocks = st.geometry.num_blocks as i64;
    let data_pages_per_block = pps as i64 - tpb as i64;
    let num_i_blocks = if data_pages_per_block > 0 {
        let num = (data_pages_per_block - (num_blocks - 8)).max(0);
        let den = data_pages_per_block * st.toc_entries_per_page as i64;
        if den > 0 {
            ((num + den - 1) / den) * 3
        } else {
            0
        }
    } else {
        0
    };
    st.num_i_blocks = num_i_blocks as u32;
    st.unkn_calculated_value1 =
        (num_blocks - num_i_blocks - 3).max(0) as u32;
    let total_pages = (num_blocks - 8) * data_pages_per_block
        - num_i_blocks * st.geometry.pages_per_sublk as i64;
    st.total_pages = total_pages.max(0) as u32;
    st.toc_array_length = util::ceil_divide(
        st.geometry.pages_per_sublk as u64 * st.geometry.num_blocks as u64 * 4,
        bpp,
    ) as u16;

    st.toc_array = vec![TOCStruct::default(); st.toc_array_length as usize];
    st.block_array = vec![BlockStruct::default(); st.geometry.num_blocks as usize];
    st.unkn_buffer3_ftl = vec![0u32; pps_usize];

    st.n_pages_toc_page_indices =
        util::ceil_divide(st.toc_array_length as u64 * 4, bpp) as u32;
    st.n_pages_block_statuses =
        util::ceil_divide(st.geometry.num_blocks as u64, bpp) as u32;
    st.n_pages_block_read_counts =
        util::ceil_divide(st.geometry.num_blocks as u64 * 2, bpp) as u32;
    st.n_pages_block_valid_pages_d_numbers = st.n_pages_block_read_counts;
    st.n_pages_block_valid_pages_i_numbers = st.n_pages_block_read_counts;
    st.n_pages_block_erase_counts =
        util::ceil_divide(st.geometry.num_blocks as u64 * 4, bpp) as u32;

    st.total_erase_count = 0;
    st.field_78 = false;
    st.ctrl_block_page_offset = st.n_pages_toc_page_indices
        + st.n_pages_block_statuses
        + st.n_pages_block_read_counts
        + st.n_pages_block_erase_counts
        + st.n_pages_block_valid_pages_d_numbers
        + st.n_pages_block_valid_pages_i_numbers
        + 2 * st.toc_pages_per_block as u32
        + 2;
    st.ftl_cxt_usn = 0;
    st.ftl_cxt_page = 0xFFFF_FFFF;
    st.block_stats = BlockStats::default();
    st.stats = YaftlStats::default();
    yaftl_gc::gc_reset_read_cache(&mut st.readc);
    if failed(yaftl_gc::gc_init(st)) {
        util::system_panic("YAFTL: GC initialization has failed\r\n");
    }
    if failed(btoc_init(st)) {
        util::system_panic("YAFTL: BTOC initialization has failed\r\n");
    }
    st.latest_user_blk.toc_buffer = yaftl_common::alloc_btoc(st, 0xFFFF_FFFD);
    st.latest_index_blk.toc_buffer = yaftl_common::alloc_btoc(st, 0xFFFF_FFFE);
    if failed(l2v::l2v_init(
        st.total_pages,
        st.geometry.num_blocks as u32,
        st.geometry.pages_per_sublk as u32,
    )) {
        util::system_panic("YAFTL: L2V initialization has failed\r\n");
    }
    st.inited = true;
    SUCCESS
}

fn init_block_stats(st: &mut YaftlState) {
    st.block_stats.num_available = 0;
    st.block_stats.num_allocated = 0;
    st.block_stats.num_i_available = 0;
    st.block_stats.num_i_allocated = 0;
    st.block_stats.num_free = 0;
    for b in st.block_array.iter() {
        match b.status {
            BLOCKSTATUS_ALLOCATED | BLOCKSTATUS_GC => {
                st.block_stats.num_allocated = st.block_stats.num_allocated.wrapping_add(1)
            }
            BLOCKSTATUS_I_ALLOCATED | BLOCKSTATUS_I_GC => {
                st.block_stats.num_i_allocated = st.block_stats.num_i_allocated.wrapping_add(1)
            }
            BLOCKSTATUS_FREE => {
                st.block_stats.num_free = st.block_stats.num_free.wrapping_add(1)
            }
            _ => {}
        }
    }
    st.block_stats.num_i_available = st
        .num_i_blocks
        .wrapping_sub(st.block_stats.num_i_allocated);
    st.block_stats.num_available = st
        .block_stats
        .num_free
        .wrapping_sub(st.block_stats.num_i_available);
}

fn encode_cxt(st: &YaftlState) -> Vec<u8> {
    let mut b = vec![0u8; 0x96];
    b[0..4].copy_from_slice(b"CX01");
    write_u32(&mut b, 0x04, st.num_i_blocks);
    write_u32(&mut b, 0x08, st.total_pages);
    write_u32(&mut b, 0x0C, st.latest_user_blk.block_num);
    write_u32(&mut b, 0x10, st.max_index_usn);
    write_u32(&mut b, 0x14, st.latest_index_blk.block_num);
    write_u32(&mut b, 0x18, st.max_index_usn);
    write_u32(&mut b, 0x1C, st.block_stats.num_available);
    write_u32(&mut b, 0x20, st.block_stats.num_i_available);
    write_u32(&mut b, 0x24, st.block_stats.num_allocated);
    write_u32(&mut b, 0x28, st.block_stats.num_i_allocated);
    write_u32(&mut b, 0x2C, st.num_caches);
    write_u32(&mut b, 0x30, st.field_6c);
    write_u16(&mut b, 0x5C, st.toc_array_length);
    write_u16(&mut b, 0x5E, st.toc_pages_per_block);
    write_u16(&mut b, 0x60, st.toc_entries_per_page);
    write_u16(&mut b, 0x62, st.num_free_caches);
    write_u16(&mut b, 0x64, st.field_5c);
    write_u16(&mut b, 0x66, st.latest_user_blk.used_pages as u16);
    write_u16(&mut b, 0x68, st.latest_index_blk.used_pages as u16);
    b[0x94] = st.unk188_0x63;
    b[0x95] = st.total_erase_count;
    b
}

fn decode_cxt(st: &mut YaftlState, b: &[u8]) {
    st.toc_pages_per_block = read_u16(b, 0x5E);
    st.toc_entries_per_page = read_u16(b, 0x60);
    st.num_i_blocks = read_u32(b, 0x04);
    st.total_pages = read_u32(b, 0x08);
    st.toc_array_length = read_u16(b, 0x5C);
    st.num_free_caches = read_u16(b, 0x62);
    st.latest_user_blk.block_num = read_u32(b, 0x0C);
    st.latest_user_blk.used_pages = read_u16(b, 0x66) as u32;
    st.latest_index_blk.block_num = read_u32(b, 0x14);
    st.latest_index_blk.used_pages = read_u16(b, 0x68) as u32;
    st.block_stats.num_available = read_u32(b, 0x1C);
    st.block_stats.num_i_available = read_u32(b, 0x20);
    st.block_stats.num_allocated = read_u32(b, 0x24);
    st.block_stats.num_i_allocated = read_u32(b, 0x28);
    st.field_5c = read_u16(b, 0x64);
    let usn1 = read_u32(b, 0x10);
    let usn2 = read_u32(b, 0x18);
    st.max_index_usn = usn1.max(usn2);
    st.total_erase_count = b.get(0x95).copied().unwrap_or(0);
    st.field_6c = read_u32(b, 0x30);
    st.num_caches = read_u32(b, 0x2C);
    st.num_toc_caches = st.num_caches;
    st.unk188_0x63 = b.get(0x94).copied().unwrap_or(0);
}

fn toc_words_to_bytes(words: &[u32], len: usize) -> Vec<u8> {
    let mut out = vec![0xFFu8; len];
    let n = (len / 4).min(words.len());
    for i in 0..n {
        out[i * 4..i * 4 + 4].copy_from_slice(&words[i].to_le_bytes());
    }
    out
}

fn bytes_to_toc_words(bytes: &[u8]) -> Vec<u32> {
    let n = bytes.len() / 4;
    let mut out = vec![0u32; n];
    for (i, w) in out.iter_mut().enumerate() {
        *w = u32::from_le_bytes([
            bytes[i * 4],
            bytes[i * 4 + 1],
            bytes[i * 4 + 2],
            bytes[i * 4 + 3],
        ]);
    }
    out
}

fn write_cxt_info(st: &mut YaftlState, page: u32) -> i32 {
    if st.field_78 {
        return 0;
    }
    st.ftl_cxt_usn = st.ftl_cxt_usn.wrapping_add(1);
    let mut spare = st.spare_buffer8;
    yaftl_common::setup_clean_spare(st, &mut spare);
    st.spare_buffer8 = spare;

    let cxt = encode_cxt(st);
    let bpp = st.bytes_per_page();
    let mut page_to_write = page;
    let mut first = vec![0u8; bpp.max(cxt.len())];
    first[..cxt.len()].copy_from_slice(&cxt);
    let r = yaftl_common::write_page(st, page_to_write, &first[..bpp], &spare);
    if r != 0 {
        return r as i32;
    }
    page_to_write = page_to_write.wrapping_add(1);

    let tpb = st.toc_pages_per_block as usize;
    let total = tpb * bpp;
    let user_bytes = toc_words_to_bytes(&st.latest_user_blk.toc_buffer, total);
    for i in 0..tpb {
        let r = yaftl_common::write_page(
            st,
            page_to_write + i as u32,
            &user_bytes[i * bpp..(i + 1) * bpp],
            &spare,
        );
        if r != 0 {
            return r as i32;
        }
    }
    page_to_write = page_to_write.wrapping_add(tpb as u32);

    let idx_bytes = toc_words_to_bytes(&st.latest_index_blk.toc_buffer, total);
    for i in 0..tpb {
        let r = yaftl_common::write_page(
            st,
            page_to_write + i as u32,
            &idx_bytes[i * bpp..(i + 1) * bpp],
            &spare,
        );
        if r != 0 {
            return r as i32;
        }
    }
    page_to_write = page_to_write.wrapping_add(tpb as u32);

    // Statistics page.
    let vstats = vfl_stats_bytes(st);
    let mut stats_page = vec![0u8; bpp];
    let st_bytes = st.stats.to_bytes();
    let n = st_bytes.len().min(bpp);
    stats_page[..n].copy_from_slice(&st_bytes[..n]);
    if bpp > 0x200 && !vstats.is_empty() {
        let n = vstats.len().min(bpp - 0x200);
        stats_page[0x200..0x200 + n].copy_from_slice(&vstats[..n]);
    }
    if bpp > 0x400 {
        let n = st.ftl_stats.len().min(bpp - 0x400);
        stats_page[0x400..0x400 + n].copy_from_slice(&st.ftl_stats[..n]);
    }
    let temp: u32 = 0x10003;
    if bpp >= 4 {
        stats_page[bpp - 4..bpp].copy_from_slice(&temp.to_le_bytes());
    }
    let r = yaftl_common::write_page(st, page_to_write, &stats_page, &spare);
    if r != 0 {
        return r as i32;
    }
    page_to_write = page_to_write.wrapping_add(1);

    // tocArray index pages.
    let per_page = bpp / 4;
    let mut left = st.toc_array_length as u32;
    for i in 0..st.n_pages_toc_page_indices {
        let mut buf = vec![0u8; bpp];
        let count = left.min(per_page as u32) as usize;
        for j in 0..count {
            let idx = i as usize * per_page + j;
            if let Some(t) = st.toc_array.get(idx) {
                write_u32(&mut buf, j * 4, t.index_page);
            }
        }
        let r = yaftl_common::write_page(st, page_to_write + i, &buf, &spare);
        if r != 0 {
            return r as i32;
        }
        left = left.saturating_sub(per_page as u32);
    }
    page_to_write = page_to_write.wrapping_add(st.n_pages_toc_page_indices);

    // Block statuses.
    let per_page = bpp;
    let mut left = st.geometry.num_blocks as u32;
    for i in 0..st.n_pages_block_statuses {
        let mut buf = vec![0u8; bpp];
        let count = left.min(per_page as u32) as usize;
        for j in 0..count {
            let idx = i as usize * per_page + j;
            let mut status = st.block_array.get(idx).map(|b| b.status).unwrap_or(0);
            if status == BLOCKSTATUS_CURRENT {
                status = BLOCKSTATUS_ALLOCATED;
            } else if status == BLOCKSTATUS_I_CURRENT {
                status = BLOCKSTATUS_I_ALLOCATED;
            }
            if j < buf.len() {
                buf[j] = status;
            }
        }
        let r = yaftl_common::write_page(st, page_to_write + i, &buf, &spare);
        if r != 0 {
            return r as i32;
        }
        left = left.saturating_sub(per_page as u32);
    }
    page_to_write = page_to_write.wrapping_add(st.n_pages_block_statuses);

    // Read counts (u16).
    let per_page = bpp / 2;
    let mut left = st.geometry.num_blocks as u32;
    for i in 0..st.n_pages_block_read_counts {
        let mut buf = vec![0u8; bpp];
        let count = left.min(per_page as u32) as usize;
        for j in 0..count {
            let idx = i as usize * per_page + j;
            let v = st.block_array.get(idx).map(|b| b.read_count).unwrap_or(0);
            write_u16(&mut buf, j * 2, v);
        }
        let r = yaftl_common::write_page(st, page_to_write + i, &buf, &spare);
        if r != 0 {
            return r as i32;
        }
        left = left.saturating_sub(per_page as u32);
    }
    page_to_write = page_to_write.wrapping_add(st.n_pages_block_read_counts);

    // Erase counts (u32).
    let per_page = bpp / 4;
    let mut left = st.geometry.num_blocks as u32;
    for i in 0..st.n_pages_block_erase_counts {
        let mut buf = vec![0u8; bpp];
        let count = left.min(per_page as u32) as usize;
        for j in 0..count {
            let idx = i as usize * per_page + j;
            let v = st.block_array.get(idx).map(|b| b.erase_count).unwrap_or(0);
            write_u32(&mut buf, j * 4, v);
        }
        let r = yaftl_common::write_page(st, page_to_write + i, &buf, &spare);
        if r != 0 {
            return r as i32;
        }
        left = left.saturating_sub(per_page as u32);
    }
    page_to_write = page_to_write.wrapping_add(st.n_pages_block_erase_counts);

    // Valid index page counts (u16).
    let per_page = bpp / 2;
    let mut left = st.geometry.num_blocks as u32;
    for i in 0..st.n_pages_block_valid_pages_i_numbers {
        let mut buf = vec![0u8; bpp];
        let count = left.min(per_page as u32) as usize;
        for j in 0..count {
            let idx = i as usize * per_page + j;
            let v = st
                .block_array
                .get(idx)
                .map(|b| b.valid_pages_i_no)
                .unwrap_or(0);
            write_u16(&mut buf, j * 2, v);
        }
        let r = yaftl_common::write_page(st, page_to_write + i, &buf, &spare);
        if r != 0 {
            return r as i32;
        }
        left = left.saturating_sub(per_page as u32);
    }
    page_to_write = page_to_write.wrapping_add(st.n_pages_block_valid_pages_i_numbers);

    // Valid data page counts (u16).
    let mut left = st.geometry.num_blocks as u32;
    for i in 0..st.n_pages_block_valid_pages_d_numbers {
        let mut buf = vec![0u8; bpp];
        let count = left.min(per_page as u32) as usize;
        for j in 0..count {
            let idx = i as usize * per_page + j;
            let v = st
                .block_array
                .get(idx)
                .map(|b| b.valid_pages_d_no)
                .unwrap_or(0);
            write_u16(&mut buf, j * 2, v);
        }
        let r = yaftl_common::write_page(st, page_to_write + i, &buf, &spare);
        if r != 0 {
            return r as i32;
        }
        left = left.saturating_sub(per_page as u32);
    }

    st.ftl_cxt_page = page;
    st.field_78 = true;
    0
}

fn flush_quick_replace(st: &mut YaftlState, failed_block: u32, result: i32) -> i32 {
    let _ = st.vfl().erase_single_block(failed_block, 1);
    if let Some(b) = st.block_array.get_mut(failed_block as usize) {
        b.erase_count = b.erase_count.wrapping_add(1);
    }
    st.total_erase_count = st.total_erase_count.wrapping_add(1);
    if let Some(b) = st.block_array.get_mut(failed_block as usize) {
        b.status = BLOCKSTATUS_FTLCTRL;
    }
    st.sel_ctrl_block_index = (st.sel_ctrl_block_index + 1) % 3;
    let block = st.ftl_ctrl_block[st.sel_ctrl_block_index as usize] as u32;
    if let Some(b) = st.block_array.get_mut(block as usize) {
        b.status = BLOCKSTATUS_FTLCTRL_SEL;
    }
    let _ = st.vfl().erase_single_block(block, 1);
    if let Some(b) = st.block_array.get_mut(block as usize) {
        b.erase_count = b.erase_count.wrapping_add(1);
    }
    st.ftl_cxt_page = 0xFFFF_FFFF;
    st.total_erase_count = st.total_erase_count.wrapping_add(1);
    result
}

fn flush_quick(st: &mut YaftlState) -> i32 {
    if st.field_78 {
        return 0;
    }
    let num_blocks = st.num_blocks();
    let pps = st.pages_per_sublk();
    for block in 0..num_blocks {
        let needs = st.block_array[block as usize].status == BLOCKSTATUS_FREE
            && st.block_array[block as usize].unkn5 != 0;
        if needs {
            if st.field_78 {
                yaftl_common::write_index_toc(st);
                st.field_78 = false;
            }
            if !st.field_79 {
                let r = st.vfl().erase_single_block(block, 1);
                if failed(r) {
                    util::system_panic(&format!("yaftl: erase block {} failed\r\n", block));
                }
                let b = &mut st.block_array[block as usize];
                b.erase_count = b.erase_count.wrapping_add(1);
                st.field_dc[3] = st.field_dc[3].wrapping_add(1);
                let ec = st.block_array[block as usize].erase_count;
                if ec > st.max_block_erase_count {
                    st.max_block_erase_count = ec;
                }
            }
            st.block_array[block as usize].unkn5 = 0;
        }
    }
    st.field_79 = false;

    if st.ftl_cxt_page == 0xFFFF_FFFF {
        let block = st.ftl_ctrl_block[st.sel_ctrl_block_index as usize] as u32;
        let result = write_cxt_info(st, block.wrapping_mul(pps));
        if result != 0 {
            return flush_quick_replace(st, block, result);
        }
        return result;
    }

    let page = st
        .ftl_cxt_page
        .wrapping_add(st.ctrl_block_page_offset)
        .wrapping_add(1);
    let ftl_cxt_block = st.ftl_cxt_page / pps.max(1);
    let last_block = st
        .ftl_cxt_page
        .wrapping_add(2u32.wrapping_mul(st.ctrl_block_page_offset))
        .wrapping_add(2)
        / pps.max(1);
    if ftl_cxt_block == page / pps.max(1) && ftl_cxt_block == last_block {
        let result = write_cxt_info(st, page);
        if result != 0 {
            let block = st.ftl_ctrl_block[st.sel_ctrl_block_index as usize] as u32;
            return flush_quick_replace(st, block, result);
        }
        return 0;
    }

    let block = st.ftl_ctrl_block[st.sel_ctrl_block_index as usize] as u32;
    st.block_array[block as usize].status = BLOCKSTATUS_FTLCTRL;
    st.sel_ctrl_block_index = (st.sel_ctrl_block_index + 1) % 3;
    let next_block = st.ftl_ctrl_block[st.sel_ctrl_block_index as usize] as u32;
    st.block_array[next_block as usize].status = BLOCKSTATUS_FTLCTRL_SEL;
    let _ = st.vfl().erase_single_block(next_block, 1);
    if let Some(b) = st.block_array.get_mut(next_block as usize) {
        b.erase_count = b.erase_count.wrapping_add(1);
    }
    st.total_erase_count = st.total_erase_count.wrapping_add(1);
    let result = write_cxt_info(st, next_block.wrapping_mul(pps));
    if result != 0 {
        return flush_quick_replace(st, next_block, result);
    }
    0
}

fn yaftl_flush_locked(st: &mut YaftlState) {
    yaftl_gc::gc_prepare_to_flush(st);
    if st.num_flushes <= 1000 {
        while flush_quick(st) != 0 {
            util::buffer_printf("yaftl: flushQuick failed\r\n");
        }
        st.field_dc[2] = 0;
        st.field_dc[3] = 0;
        st.stats.flushes = st.stats.flushes.wrapping_add(1);
        st.num_flushes = st.num_flushes.wrapping_add(1);
        return;
    }
    st.num_flushes = 0;
    if st.block_stats.num_available < 3 {
        while flush_quick(st) != 0 {
            util::buffer_printf("yaftl: flushQuick failed\r\n");
        }
        st.field_dc[2] = 0;
        st.field_dc[3] = 0;
        st.stats.flushes = st.stats.flushes.wrapping_add(1);
        return;
    }
    if st.field_78 {
        yaftl_common::write_index_toc(st);
        st.field_78 = false;
    }
    let old_blks = st.ftl_ctrl_block;
    let mut found = 0usize;
    let mut block = 0u32;
    while block < st.num_blocks() && found < 3 {
        let st_blk = &st.block_array[block as usize];
        if st_blk.status != BLOCKSTATUS_FREE
            || st_blk.erase_count + 50 >= st.block_array[old_blks[found] as usize].erase_count
        {
            block += 1;
            continue;
        }
        if st.block_array[block as usize].unkn5 != 0 {
            let r = st.vfl().erase_single_block(block, 1);
            if failed(r) {
                util::system_panic(&format!("yaftl: erase block {} failed\r\n", block));
            }
            st.block_array[block as usize].unkn5 = 0;
        }
        st.block_array[block as usize].status = BLOCKSTATUS_FTLCTRL;
        st.ftl_ctrl_block[found] = block as u16;
        found += 1;
        block += 1;
    }
    if found == 0 {
        while flush_quick(st) != 0 {
            util::buffer_printf("yaftl: flushQuick failed\r\n");
        }
        st.field_dc[2] = 0;
        st.field_dc[3] = 0;
        st.stats.flushes = st.stats.flushes.wrapping_add(1);
        return;
    }
    let mut ctrl = st.ftl_ctrl_block;
    let _ = st.vfl().write_context(&mut ctrl);
    st.ftl_ctrl_block = ctrl;
    st.ftl_cxt_page = 0xFFFF_FFFF;
    st.sel_ctrl_block_index = 0;
    let fb = st.ftl_ctrl_block[0] as usize;
    st.block_array[fb].status = BLOCKSTATUS_FTLCTRL_SEL;
    for i in 0..3 {
        let b = old_blks[i] as u32;
        let _ = st.vfl().erase_single_block(b, 1);
        let blk = &mut st.block_array[b as usize];
        blk.status = BLOCKSTATUS_FREE;
        blk.erase_count = blk.erase_count.wrapping_add(1);
        blk.read_count = 0;
        blk.valid_pages_i_no = 0;
        blk.valid_pages_d_no = 0;
        blk.unkn5 = 0;
        if blk.erase_count > st.max_block_erase_count {
            st.max_block_erase_count = blk.erase_count;
        }
    }
    for i in found..3 {
        let b = st.ftl_ctrl_block[i] as usize;
        st.block_array[b].status = BLOCKSTATUS_FTLCTRL;
    }
    while flush_quick(st) != 0 {
        util::buffer_printf("yaftl: flushQuick failed\r\n");
    }
    st.field_dc[2] = 0;
    st.field_dc[3] = 0;
    st.stats.flushes = st.stats.flushes.wrapping_add(1);
}

/// Public port of `YAFTL_Flush`.
pub fn yaftl_flush() {
    let mut st = state().lock().unwrap();
    yaftl_flush_locked(&mut st);
}

fn set_stats_from_cxt(st: &mut YaftlState, buf: &[u8]) {
    let n = 128.min(buf.len());
    st.stats.assign_from_bytes(&buf[..n]);
    let mut v_size: u32 = 0;
    let ptr = st.vfl().get_stats(&mut v_size);
    if !ptr.is_null() && buf.len() > 0x200 {
        let n = (v_size as usize).min(buf.len() - 0x200);
        if n > 0 {
            unsafe {
                core::ptr::copy_nonoverlapping(
                    buf[0x200..].as_ptr(),
                    ptr as *mut u8,
                    n,
                );
            }
        }
    }
    if buf.len() > 0x400 {
        let n = st.ftl_stats.len().min(buf.len() - 0x400);
        st.ftl_stats[..n].copy_from_slice(&buf[0x400..0x400 + n]);
    }
}

fn read_clean_page(
    st: &mut YaftlState,
    page: u32,
    buf: &mut [u8],
    spare: &mut SpareData,
) -> bool {
    let r = yaftl_common::read_page(st, page, buf, Some(spare), 0, 1, 0);
    r == 0 && (spare.type_ & PAGETYPE_FTL_CLEAN) != 0
}

fn read_cxt_info(
    st: &mut YaftlState,
    page: u32,
    extended: bool,
    p_supported: Option<&mut u32>,
) -> u32 {
    let bpp = st.bytes_per_page();
    let mut buf = vec![0u8; bpp];
    let mut spare = st.spare_buffer5;
    let r = yaftl_common::read_page(st, page, &mut buf, Some(&mut spare), 0, 1, 0);
    if r != 0 {
        st.spare_buffer5 = spare;
        return ERROR_ARG;
    }
    if (spare.type_ & PAGETYPE_FTL_CLEAN) == 0 {
        st.spare_buffer5 = spare;
        return ERROR_ARG;
    }
    if buf.len() < 4 || &buf[0..4] != b"CX01" {
        if let Some(p) = p_supported {
            *p = 0;
        }
        util::buffer_printf(&format!(
            "yaftl: Wrong context version: {}\r\n",
            String::from_utf8_lossy(&buf[..buf.len().min(16)])
        ));
        st.spare_buffer5 = spare;
        return ERROR_ARG;
    }
    if spare.usn != 0xFFFF_FFFF {
        st.ftl_cxt_usn = spare.usn as u64;
    }
    if extended {
        decode_cxt(st, &buf);
        let tpb = st.toc_pages_per_block as usize;
        let total = tpb * bpp;
        // User block TOC.
        let mut toc_bytes = vec![0u8; total];
        let page_to_read = page.wrapping_add(1);
        for i in 0..tpb {
            if !read_clean_page(
                st,
                page_to_read + i as u32,
                &mut toc_bytes[i * bpp..(i + 1) * bpp],
                &mut spare,
            ) {
                st.field_78 = false;
                st.spare_buffer5 = spare;
                return ERROR_ARG;
            }
        }
        st.latest_user_blk.toc_buffer = bytes_to_toc_words(&toc_bytes);
        // Index block TOC.
        let mut idx_bytes = vec![0u8; total];
        let page_to_read = page_to_read.wrapping_add(tpb as u32);
        for i in 0..tpb {
            if !read_clean_page(
                st,
                page_to_read + i as u32,
                &mut idx_bytes[i * bpp..(i + 1) * bpp],
                &mut spare,
            ) {
                st.field_78 = false;
                st.spare_buffer5 = spare;
                return ERROR_ARG;
            }
        }
        st.latest_index_blk.toc_buffer = bytes_to_toc_words(&idx_bytes);
    }

    // Statistics page.
    let stats_page = page
        .wrapping_add(st.toc_pages_per_block as u32 * 2)
        .wrapping_add(1);
    if !read_clean_page(st, stats_page, &mut buf, &mut spare) {
        st.field_78 = false;
        st.spare_buffer5 = spare;
        return ERROR_ARG;
    }
    set_stats_from_cxt(st, &buf);

    let base = page
        .wrapping_add(st.toc_pages_per_block as u32 * 2)
        .wrapping_add(2);

    if extended {
        // tocArray index pages.
        let per_page = bpp / 4;
        let mut left = st.toc_array_length as u32;
        for i in 0..st.n_pages_toc_page_indices {
            if !read_clean_page(st, base + i, &mut buf, &mut spare) {
                st.field_78 = false;
                st.spare_buffer5 = spare;
                return ERROR_ARG;
            }
            let count = left.min(per_page as u32) as usize;
            for j in 0..count {
                let idx = i as usize * per_page + j;
                if let Some(t) = st.toc_array.get_mut(idx) {
                    t.index_page = read_u32(&buf, j * 4);
                }
            }
            left = left.saturating_sub(per_page as u32);
        }
        // blockArray statuses.
        let per_page = bpp;
        let mut left = st.geometry.num_blocks as u32;
        let status_base = base.wrapping_add(st.n_pages_toc_page_indices);
        for i in 0..st.n_pages_block_statuses {
            if !read_clean_page(st, status_base + i, &mut buf, &mut spare) {
                st.field_78 = false;
                st.spare_buffer5 = spare;
                return ERROR_ARG;
            }
            let count = left.min(per_page as u32) as usize;
            for j in 0..count {
                let idx = i as usize * per_page + j;
                if let Some(b) = st.block_array.get_mut(idx) {
                    b.status = buf.get(j).copied().unwrap_or(0);
                }
            }
            left = left.saturating_sub(per_page as u32);
        }
    }

    let rc_base = base
        .wrapping_add(st.n_pages_toc_page_indices)
        .wrapping_add(st.n_pages_block_statuses);
    // Read counts.
    let per_page = bpp / 2;
    let mut left = st.geometry.num_blocks as u32;
    for i in 0..st.n_pages_block_read_counts {
        if !read_clean_page(st, rc_base + i, &mut buf, &mut spare) {
            st.field_78 = false;
            st.spare_buffer5 = spare;
            return ERROR_ARG;
        }
        let count = left.min(per_page as u32) as usize;
        for j in 0..count {
            let idx = i as usize * per_page + j;
            if let Some(b) = st.block_array.get_mut(idx) {
                b.read_count = read_u16(&buf, j * 2);
            }
        }
        left = left.saturating_sub(per_page as u32);
    }
    // Erase counts.
    let ec_base = rc_base.wrapping_add(st.n_pages_block_read_counts);
    let per_page = bpp / 4;
    let mut left = st.geometry.num_blocks as u32;
    for i in 0..st.n_pages_block_erase_counts {
        if !read_clean_page(st, ec_base + i, &mut buf, &mut spare) {
            st.field_78 = false;
            st.spare_buffer5 = spare;
            return ERROR_ARG;
        }
        let count = left.min(per_page as u32) as usize;
        for j in 0..count {
            let idx = i as usize * per_page + j;
            if let Some(b) = st.block_array.get_mut(idx) {
                b.erase_count = read_u32(&buf, j * 4);
            }
        }
        left = left.saturating_sub(per_page as u32);
    }

    if extended {
        // Valid I pages.
        let vi_base = ec_base.wrapping_add(st.n_pages_block_erase_counts);
        let per_page = bpp / 2;
        let mut left = st.geometry.num_blocks as u32;
        for i in 0..st.n_pages_block_valid_pages_i_numbers {
            if !read_clean_page(st, vi_base + i, &mut buf, &mut spare) {
                st.field_78 = false;
                st.spare_buffer5 = spare;
                return ERROR_ARG;
            }
            let count = left.min(per_page as u32) as usize;
            for j in 0..count {
                let idx = i as usize * per_page + j;
                let v = read_u16(&buf, j * 2);
                if let Some(b) = st.block_array.get_mut(idx) {
                    b.valid_pages_i_no = v;
                }
                st.block_stats.num_valid_i_pages =
                    st.block_stats.num_valid_i_pages.wrapping_add(v as u32);
            }
            left = left.saturating_sub(per_page as u32);
        }
        // Valid D pages.
        let vd_base = vi_base.wrapping_add(st.n_pages_block_valid_pages_i_numbers);
        let mut left = st.geometry.num_blocks as u32;
        for i in 0..st.n_pages_block_valid_pages_d_numbers {
            if !read_clean_page(st, vd_base + i, &mut buf, &mut spare) {
                st.field_78 = false;
                st.spare_buffer5 = spare;
                return ERROR_ARG;
            }
            let count = left.min(per_page as u32) as usize;
            for j in 0..count {
                let idx = i as usize * per_page + j;
                let v = read_u16(&buf, j * 2);
                if let Some(b) = st.block_array.get_mut(idx) {
                    b.valid_pages_d_no = v;
                }
                st.block_stats.num_valid_d_pages =
                    st.block_stats.num_valid_d_pages.wrapping_add(v as u32);
            }
            left = left.saturating_sub(per_page as u32);
        }
        st.stats.index_pages = st.block_stats.num_valid_i_pages as u64;
        st.stats.data_pages = st.block_stats.num_valid_d_pages as u64;
    }
    st.spare_buffer5 = spare;
    0
}

/// Port of `YAFTL_Restore`.  The original C implementation calls
/// `system_panic` immediately at entry, before the (unfinished) read-only
/// restore code, so this port preserves that behaviour.
pub fn yaftl_restore(ftl_ctrl_block_present: u8) -> u32 {
    let _ = ftl_ctrl_block_present;
    util::system_panic("yaftl: sorry, no restore + write support yet :(\r\n");
}

fn yaftl_open_locked(st: &mut YaftlState, signature_bit: u32) -> (u32, bool) {
    st.toc_array = vec![
        TOCStruct {
            index_page: 0xFFFF_FFFF,
            cache_num: 0xFFFF,
            toc_unk_member2: 0xFFFF,
        };
        st.toc_array_length as usize
    ];
    st.block_array = vec![
        BlockStruct {
            erase_count: 0,
            valid_pages_d_no: 0,
            valid_pages_i_no: 0,
            read_count: 0,
            status: 0,
            unkn5: 0,
        };
        st.geometry.num_blocks as usize
    ];

    let mut ftl_ctrl_block_buffer = [0xFFFFu16; 3];
    {
        let ptr = st.vfl().get_ftl_ctrl_block();
        if !ptr.is_null() {
            for i in 0..3 {
                ftl_ctrl_block_buffer[i] = unsafe { *ptr.add(i) };
            }
        }
    }
    if ftl_ctrl_block_buffer[0] == 0xFFFF {
        return (yaftl_restore(0), false);
    }
    for i in 0..3 {
        st.ftl_ctrl_block[i] = ftl_ctrl_block_buffer[i];
        let b = ftl_ctrl_block_buffer[i] as usize;
        if b < st.block_array.len() {
            st.block_array[b].status = BLOCKSTATUS_FTLCTRL;
        }
    }

    let pps = st.pages_per_sublk();
    let bpp = st.bytes_per_page();
    let mut page_buf = vec![0u8; bpp];

    let mut max_usn: u32 = 0;
    let mut ftl_ctrl_block: u32 = 0;
    let mut spare = st.spare_buffer6;
    for i in 0..3 {
        let r = yaftl_common::read_page(
            st,
            (ftl_ctrl_block_buffer[i] as u32).wrapping_mul(pps),
            &mut page_buf,
            Some(&mut spare),
            0,
            0,
            0,
        );
        if r == 0 {
            if spare.usn != 0xFFFF_FFFF && spare.usn > max_usn {
                max_usn = spare.usn;
                ftl_ctrl_block = ftl_ctrl_block_buffer[i] as u32;
                st.sel_ctrl_block_index = i as u32;
            }
        }
    }
    st.spare_buffer6 = spare;

    let some_val: u32;
    let mut version_supported: u32 = 1;
    if max_usn == 0 {
        st.block_array[ftl_ctrl_block_buffer[0] as usize].status = BLOCKSTATUS_FTLCTRL_SEL;
        st.sel_ctrl_block_index = 0;
        some_val = 5;
    } else {
        st.block_array[ftl_ctrl_block as usize].status = BLOCKSTATUS_FTLCTRL_SEL;
        let mut i: u32 = 0;
        loop {
            let mut spare = st.spare_buffer6;
            let limit = pps.wrapping_sub(st.ctrl_block_page_offset);
            if i < limit {
                st.ftl_cxt_usn = spare.usn as u64;
            }
            let first_page = pps.wrapping_mul(ftl_ctrl_block).wrapping_add(i);
            let too_far = i >= limit;
            let r = if too_far {
                ERROR_ARG
            } else {
                yaftl_common::read_page(
                    st,
                    first_page,
                    &mut page_buf,
                    Some(&mut spare),
                    0,
                    1,
                    0,
                )
            };
            if too_far || r != 0 {
                util::buffer_printf(
                    "yaftl: no valid context slot was found, a restore is definitely needed.\r\n",
                );
                st.ftl_cxt_page = (!st.ctrl_block_page_offset).wrapping_add(first_page);
                if spare.usn != 0xFFFF_FFFF {
                    st.ftl_cxt_usn = spare.usn as u64;
                }
                st.spare_buffer6 = spare;
                st.field_78 = false;
                let _ = read_cxt_info(
                    st,
                    st.ftl_cxt_page,
                    false,
                    Some(&mut version_supported),
                );
                some_val = 5;
                break;
            }
            let data_page = first_page.wrapping_add(st.ctrl_block_page_offset);
            let r2 = yaftl_common::read_page(
                st,
                data_page,
                &mut page_buf,
                Some(&mut spare),
                0,
                1,
                0,
            );
            st.spare_buffer6 = spare;
            // A successful next slot entry means we must keep looking.  An
            // empty page (1 from VSVFL, or ERROR_ARG with an all-0xFF spare
            // from the legacy VFL path) marks the end of the context chain.
            let next_slot_empty = r2 == 1
                || (failed(r2) && spare.usn == 0xFFFF_FFFF && spare.type_ == 0xFF);
            if next_slot_empty {
                st.ftl_cxt_page = first_page;
                let rr = read_cxt_info(
                    st,
                    st.ftl_cxt_page,
                    true,
                    Some(&mut version_supported),
                );
                if rr != 0 {
                    some_val = 5;
                    st.field_78 = false;
                } else {
                    some_val = 0;
                    st.field_78 = true;
                }
                break;
            }
            i = i
                .wrapping_add(st.ctrl_block_page_offset)
                .wrapping_add(1);
        }
    }

    util::buffer_printf(&format!(
        "yaftl: ftl context is at logical page {}\r\n",
        st.ftl_cxt_page
    ));

    if version_supported != 1 {
        util::buffer_printf("yaftl: unsupported low-level format version.\r\n");
        return (EINVAL, false);
    }
    if st.stats.refreshes == 0xFFFF_FFFF {
        util::buffer_printf("yaftl: clearing refresh stats\r\n");
        st.stats.refreshes = 0;
    }
    if st.ftl_cxt_usn != 0 && st.ftl_cxt_usn != 0xFFFF_FFFF {
        for i in 0..3 {
            let b = st.ftl_ctrl_block[i] as usize;
            if b < st.block_array.len() && st.block_array[b].erase_count == 0 {
                let div = st.ctrl_block_page_offset.max(1);
                st.block_array[b].erase_count =
                    (st.ftl_cxt_usn / (pps / div) as u64) as u32;
            }
        }
    }

    let restore_needed = some_val != 0 || signature_bit != 0;
    if restore_needed {
        st.num_caches = st.num_caches.wrapping_mul(100);
        st.num_toc_caches = st.num_caches;
    }

    st.toc_caches = vec![
        TOCCache {
            buffer: vec![0xFFu8; bpp],
            page: 0xFFFF,
            use_count: 0,
            state: CACHESTATE_FREE,
        };
        st.num_caches as usize
    ];
    if restore_needed {
        return (yaftl_restore(1), false);
    }

    st.pages_available = st.unk188_0x63 as u32 * st.total_pages.saturating_sub(1) / 100;
    st.bytes_per_page = st.geometry.bytes_per_page as u32;

    st.max_block_erase_count = 0;
    st.min_block_erase_count = 0xFFFF_FFFF;
    for i in 0..st.geometry.num_blocks as usize {
        let status = st.block_array[i].status;
        if status != BLOCKSTATUS_FTLCTRL && status != BLOCKSTATUS_FTLCTRL_SEL {
            let ec = st.block_array[i].erase_count;
            if ec > st.max_block_erase_count {
                st.max_block_erase_count = ec;
            }
            if ec < st.min_block_erase_count {
                st.min_block_erase_count = ec;
            }
        }
    }
    init_block_stats(st);
    update_btoc_cache(st);
    util::buffer_printf("yaftl: successfully opened!\r\n");
    (0, true)
}

/// Port of `YAFTL_Open`.
pub fn yaftl_open(signature_bit: u32) -> u32 {
    let (res, call_l2v) = {
        let mut st = state().lock().unwrap();
        yaftl_open_locked(&mut st, signature_bit)
    };
    if res == 0 && call_l2v {
        l2v::l2v_open();
    }
    res
}

fn verify_user_spares(start: u32, spares: &[SpareData], count: usize) -> bool {
    for i in 0..count {
        let sp = &spares[i];
        if sp.lpn != start.wrapping_add(i as u32) {
            util::buffer_printf("YAFTL_Read: mismatch between lpn and metadata!\r\n");
            return false;
        }
        if (sp.type_ & PAGETYPE_MAGIC) != 0 {
            return false;
        }
    }
    true
}

fn flush_read_chunk(
    st: &mut YaftlState,
    lpn: u32,
    pending: &[u32],
    num_pages: usize,
    chunk_start: usize,
    p_buf: &mut [u8],
) -> bool {
    if num_pages == 0 {
        return true;
    }
    let bpp = st.bytes_per_page();
    let off = chunk_start.saturating_mul(bpp);
    let end = off.saturating_add(num_pages.saturating_mul(bpp));
    if end > p_buf.len() {
        return false;
    }
    let mut buffer20 = core::mem::take(&mut st.buffer20);
    if buffer20.len() < num_pages {
        buffer20.resize(num_pages, SpareData::default());
    }
    let ok = yaftl_common::read_multi_pages(
        st,
        &pending[..num_pages],
        num_pages as u32,
        &mut p_buf[off..end],
        Some(&mut buffer20[..num_pages]),
        0,
        1,
    ) == 1
        && verify_user_spares(lpn.wrapping_add(chunk_start as u32), &buffer20, num_pages);
    st.buffer20 = buffer20;
    ok
}

/// Port of `YAFTL_Read`.
fn yaftl_read_locked(
    st: &mut YaftlState,
    lpn: u32,
    n_pages: u32,
    mut p_buf: Option<&mut [u8]>,
) -> u32 {
    let mut ret: u32 = 0;
    if p_buf.is_none() && n_pages != 1 {
        return EINVAL;
    }
    if p_buf.is_some() {
        st.stats.reads = st.stats.reads.wrapping_add(1);
    }
    if lpn.wrapping_add(n_pages) >= st.total_pages {
        return EINVAL;
    }
    st.last_toc_page_read = 0xFFFF_FFFF;
    st.readc.span = 0;
    let test_mode = p_buf.is_none() && n_pages == 1;
    if test_mode && !st.unkn_buffer3_ftl.is_empty() {
        st.unkn_buffer3_ftl[0] = 0xFFFF_FFFF;
    }
    let entries = st.toc_entries_per_page as u32;
    let pps = st.pages_per_sublk();
    let bpp = st.bytes_per_page();
    let mut pending_pages = vec![0u32; pps as usize];
    let mut num_pages: usize = 0;
    let mut chunk_start: usize = 0;
    let mut pages_read: u32 = 0;
    let mut early_return: Option<u32> = None;

    while pages_read != n_pages {
        let toc_page_num = (lpn.wrapping_add(pages_read)) / entries.max(1);
        let idx = toc_page_num as usize;
        let (cache_num, index_page) = match st.toc_array.get(idx) {
            Some(t) => (t.cache_num, t.index_page),
            None => (0xFFFF, 0xFFFF_FFFF),
        };
        if cache_num == 0xFFFF && index_page == 0xFFFF_FFFF {
            if test_mode {
                early_return = Some(0);
                break;
            }
            if num_pages != 0 {
                if let Some(buf) = p_buf.as_deref_mut() {
                    if !flush_read_chunk(
                        st,
                        lpn,
                        &pending_pages,
                        num_pages,
                        chunk_start,
                        buf,
                    ) {
                        ret = EIO;
                    }
                }
                num_pages = 0;
            }
            pages_read += 1;
            continue;
        }
        let toc_entry: u32;
        if cache_num != 0xFFFF {
            let c = cache_num as usize;
            let wi = ((lpn.wrapping_add(pages_read)) % entries.max(1)) as usize;
            if c < st.toc_caches.len() {
                st.toc_caches[c].use_count = st.toc_caches[c].use_count.wrapping_add(1);
                toc_entry = bytes_to_toc_words(&st.toc_caches[c].buffer)
                    .get(wi)
                    .copied()
                    .unwrap_or(0xFFFF_FFFF);
            } else {
                toc_entry = 0xFFFF_FFFF;
            }
        } else {
            let free = yaftl_common::find_free_toc_cache(st);
            if free != 0xFFFF {
                let fi = free as usize;
                if fi < st.toc_caches.len() {
                    let mut cache_buf = core::mem::take(&mut st.toc_caches[fi].buffer);
                    if cache_buf.len() < bpp {
                        cache_buf.resize(bpp, 0);
                    }
                    let rr = yaftl_common::read_page(
                        st,
                        index_page,
                        &mut cache_buf,
                        None,
                        0,
                        1,
                        1,
                    );
                    st.toc_caches[fi].buffer = cache_buf;
                    if rr != 0 {
                        early_return = Some(rr);
                        break;
                    }
                    let words = bytes_to_toc_words(&st.toc_caches[fi].buffer);
                    l2v::l2v_update_from_toc_table(toc_page_num, entries, &words);
                    st.num_free_caches = st.num_free_caches.wrapping_sub(1);
                    st.toc_caches[fi].state = CACHESTATE_CLEAN;
                    st.toc_caches[fi].use_count = 1;
                    st.toc_caches[fi].page = toc_page_num;
                    if let Some(t) = st.toc_array.get_mut(idx) {
                        t.cache_num = free as u16;
                    }
                    let wi = ((lpn.wrapping_add(pages_read)) % entries.max(1)) as usize;
                    toc_entry = words.get(wi).copied().unwrap_or(0xFFFF_FFFF);
                } else {
                    toc_entry = 0xFFFF_FFFF;
                }
            } else {
                if st.last_toc_page_read != toc_page_num {
                    let mut toc_buf = core::mem::take(&mut st.toc_page_buffer);
                    if toc_buf.len() < bpp {
                        toc_buf.resize(bpp, 0);
                    }
                    let rr = yaftl_common::read_page(
                        st,
                        index_page,
                        &mut toc_buf,
                        None,
                        0,
                        1,
                        1,
                    );
                    st.toc_page_buffer = toc_buf;
                    if rr != 0 {
                        early_return = Some(rr);
                        break;
                    }
                    st.last_toc_page_read = toc_page_num;
                }
                let wi = ((lpn.wrapping_add(pages_read)) % entries.max(1)) as usize;
                let words = bytes_to_toc_words(&st.toc_page_buffer);
                toc_entry = words.get(wi).copied().unwrap_or(0xFFFF_FFFF);
            }
        }
        if toc_entry == 0xFFFF_FFFF {
            if test_mode {
                early_return = Some(0);
                break;
            }
            if num_pages != 0 {
                if let Some(buf) = p_buf.as_deref_mut() {
                    if !flush_read_chunk(
                        st,
                        lpn,
                        &pending_pages,
                        num_pages,
                        chunk_start,
                        buf,
                    ) {
                        ret = EIO;
                    }
                }
                num_pages = 0;
            }
        } else {
            if num_pages == 0 {
                chunk_start = pages_read as usize;
            }
            pending_pages[num_pages] = toc_entry;
            num_pages += 1;
            if num_pages == pps as usize {
                if test_mode {
                    early_return = Some(0);
                    break;
                }
                if let Some(buf) = p_buf.as_deref_mut() {
                    if !flush_read_chunk(
                        st,
                        lpn,
                        &pending_pages,
                        num_pages,
                        chunk_start,
                        buf,
                    ) {
                        ret = EIO;
                    }
                }
                num_pages = 0;
            }
        }
        pages_read += 1;
    }

    if let Some(er) = early_return {
        return er;
    }
    if test_mode {
        // Match C's `goto YAFTL_READ_RETURN_NOINDEX` paths in test mode:
        // return before updating read statistics or triggering refreshes.
        return if num_pages == 0 { EIO } else { 0 };
    }
    if num_pages != 0 {
        if let Some(buf) = p_buf.as_deref_mut() {
            if !flush_read_chunk(st, lpn, &pending_pages, num_pages, chunk_start, buf) {
                ret = EIO;
            }
        }
    }

    st.stats.pages_read = st.stats.pages_read.wrapping_add(n_pages as u64);
    if st.refresh_needed {
        for i in 0..st.geometry.num_blocks as usize {
            if st.block_array[i].read_count > REFRESH_TRIGGER {
                let status = st.block_array[i].status;
                if status == BLOCKSTATUS_I_GC || status == BLOCKSTATUS_I_ALLOCATED {
                    st.stats.blocks_refreshed = st.stats.blocks_refreshed.wrapping_add(1);
                    yaftl_gc::gc_free_index_pages(st, i as u32, 1);
                } else if status == BLOCKSTATUS_GC || status == BLOCKSTATUS_ALLOCATED {
                    st.stats.blocks_refreshed = st.stats.blocks_refreshed.wrapping_add(1);
                    yaftl_gc::gc_free_block(st, i as u32, 1);
                }
            }
        }
        st.refresh_needed = false;
    }
    if st.field_dc[2] >= st.geometry.total_usable_pages / 2
        || st.field_dc[3] >= st.geometry.num_blocks as u32 / 2
    {
        yaftl_flush_locked(st);
    }
    ret
}

fn refresh_toc_caches(st: &mut YaftlState, page: u32, p_cache_entry: &mut u32) -> usize {
    let entries = st.toc_entries_per_page as u32;
    let toc_index = page / entries.max(1);
    let index_page = st
        .toc_array
        .get(toc_index as usize)
        .map(|t| t.index_page)
        .unwrap_or(0xFFFF_FFFF);
    let cache_num = st
        .toc_array
        .get(toc_index as usize)
        .map(|t| t.cache_num)
        .unwrap_or(0xFFFF);
    *p_cache_entry = page % entries.max(1);
    let free_cache_slot = if cache_num != 0xFFFF {
        cache_num as usize
    } else {
        let mut slot = yaftl_common::find_free_toc_cache(st);
        if slot == 0xFFFF {
            slot = yaftl_common::clear_entry_in_cache(st, 0xFFFF);
            if slot == 0xFFFF {
                util::system_panic("YAFTL: refreshTOCCaches is out of caches\r\n");
            }
        }
        slot as usize
    };
    if free_cache_slot >= st.toc_caches.len() {
        util::system_panic("YAFTL: refreshTOCCaches cache index out of range\r\n");
    }
    st.toc_caches[free_cache_slot].page = toc_index;
    if let Some(t) = st.toc_array.get_mut(toc_index as usize) {
        t.cache_num = free_cache_slot as u16;
    }
    st.toc_caches[free_cache_slot].state = CACHESTATE_DIRTY;
    st.toc_caches[free_cache_slot].use_count =
        st.toc_caches[free_cache_slot].use_count.wrapping_add(1);
    if index_page != 0xFFFF_FFFF {
        if cache_num == 0xFFFF {
            let bpp = st.bytes_per_page();
            let mut buf = core::mem::take(&mut st.toc_caches[free_cache_slot].buffer);
            if buf.len() < bpp {
                buf.resize(bpp, 0);
            }
            let mut spare = st.spare_buffer13;
            let rr = yaftl_common::read_page(st, index_page, &mut buf, Some(&mut spare), 0, 1, 1);
            st.spare_buffer13 = spare;
            st.toc_caches[free_cache_slot].buffer = buf;
            if rr != 0 {
                if st.field_78 {
                    yaftl_common::write_index_toc(st);
                    st.field_78 = false;
                }
                util::system_panic("YAFTL: refreshTOCCaches failed to read an index page\r\n");
            }
        }
        let block = (index_page / st.pages_per_sublk().max(1)) as usize;
        if block < st.block_array.len() {
            let b = &mut st.block_array[block];
            b.valid_pages_i_no = b.valid_pages_i_no.wrapping_sub(1);
        }
        st.block_stats.num_valid_i_pages = st.block_stats.num_valid_i_pages.wrapping_sub(1);
        st.stats.index_pages = st.stats.index_pages.wrapping_sub(1);
        if let Some(t) = st.toc_array.get_mut(toc_index as usize) {
            t.index_page = 0xFFFF_FFFF;
        }
    }
    free_cache_slot
}

fn invalidate_pages(st: &mut YaftlState, start: u32, count: u32) {
    if st.field_78 {
        yaftl_common::write_index_toc(st);
        st.field_78 = false;
    }
    l2v::l2v_update(start, count, L2V_VPN_SPECIAL);
    let mut blocks_freed: u32 = 0;
    let mut active: Option<(usize, u32)> = None;
    let entries = st.toc_entries_per_page as u32;
    let pps = st.pages_per_sublk();
    for i in 0..count {
        if active.is_none() {
            let mut page_index = 0u32;
            let slot = refresh_toc_caches(st, start.wrapping_add(i), &mut page_index);
            active = Some((slot, page_index));
        }
        let (slot, mut page_index) = active.take().unwrap();
        let val = bytes_to_toc_words(&st.toc_caches[slot].buffer)
            .get(page_index as usize)
            .copied()
            .unwrap_or(0xFFFF_FFFF);
        if val == 0xFFFF_FFFF {
            page_index = page_index.wrapping_add(1);
        } else {
            let block = (val / pps.max(1)) as usize;
            st.block_stats.num_valid_d_pages = st.block_stats.num_valid_d_pages.wrapping_sub(1);
            if block < st.block_array.len() {
                if st.block_array[block].valid_pages_d_no == 0 {
                    util::system_panic(&format!(
                        "YAFTL: tried to invalidate pages in block {}, but it had no valid pages at all!\r\n",
                        block
                    ));
                }
                st.block_array[block].valid_pages_d_no =
                    st.block_array[block].valid_pages_d_no.wrapping_sub(1);
                st.stats.data_pages = st.stats.data_pages.wrapping_sub(1);
                if st.block_array[block].valid_pages_d_no == 0
                    && st.block_array[block].status == BLOCKSTATUS_ALLOCATED
                {
                    blocks_freed = blocks_freed.wrapping_add(1);
                }
            }
            let off = (page_index as usize) * 4;
            if off + 4 <= st.toc_caches[slot].buffer.len() {
                st.toc_caches[slot].buffer[off..off + 4]
                    .copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
            } else if off < st.toc_caches[slot].buffer.len() + 4 {
                st.toc_caches[slot].buffer.resize(off + 4, 0xFF);
                st.toc_caches[slot].buffer[off..off + 4]
                    .copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
            }
            page_index = page_index.wrapping_add(1);
        }
        if page_index < entries {
            active = Some((slot, page_index));
        }
    }
    for _ in 0..blocks_freed {
        yaftl_gc::gc_free_block(st, 0xFFFF_FFFF, 1);
    }
}

fn init_user_spare_datas(st: &mut YaftlState, page: u32, count: u32) {
    if st.last_written_block != st.latest_user_blk.block_num {
        st.last_written_block = st.latest_user_blk.block_num;
        st.max_index_usn = st.max_index_usn.wrapping_add(1);
    }
    if st.spare_buffer19.len() < count as usize {
        st.spare_buffer19
            .resize(count as usize, SpareData::default());
    }
    for i in 0..count as usize {
        st.spare_buffer19[i].lpn = page.wrapping_add(i as u32);
        st.spare_buffer19[i].usn = st.max_index_usn;
        st.spare_buffer19[i].type_ = PAGETYPE_LBN;
    }
}

/// Port of `YAFTL_Write`.
fn yaftl_write_locked(st: &mut YaftlState, page_start: u32, num_pages: u32, p_buf: &[u8]) -> u32 {
    if st.field_78 {
        yaftl_common::write_index_toc(st);
        st.field_78 = false;
    }
    st.stats.writes = st.stats.writes.wrapping_add(1);
    if page_start.wrapping_add(num_pages) >= st.total_pages {
        return EINVAL;
    }
    invalidate_pages(st, page_start, num_pages);

    let mut try_page_start = page_start;
    let mut try_num_pages = num_pages;
    let mut try_buf_offset: usize = 0;
    let mut finished = false;
    let bpp = st.bytes_per_page();
    let pps = st.pages_per_sublk();
    let tpb = st.toc_pages_per_block as u32;
    let entries = st.toc_entries_per_page as u32;
    let total_banks = st.geometry.total_banks_ftl.max(1) as u32;

    while !finished {
        let mut current_page = try_page_start;
        let mut to_write = try_num_pages;
        let mut buf_offset = try_buf_offset;
        yaftl_gc::gc_prepare_to_write(st, to_write);

        while to_write != 0 {
            if st.latest_user_blk.used_pages >= pps.saturating_sub(tpb) {
                let _ = yaftl_common::close_latest_block(st, true);
                yaftl_common::allocate_new_block(st, true);
                try_page_start = current_page;
                try_num_pages = to_write;
                try_buf_offset = buf_offset;
            }
            let phys_write_limit =
                32u32.wrapping_mul(total_banks)
                    .wrapping_sub(st.latest_user_blk.used_pages % total_banks);
            let mut max_write_pages = pps
                .saturating_sub(tpb.wrapping_add(st.latest_user_blk.used_pages));
            if max_write_pages > phys_write_limit {
                max_write_pages = phys_write_limit;
            }
            if max_write_pages > to_write {
                max_write_pages = to_write;
            }
            if max_write_pages == 0 {
                // Defensive: close the current block and retry.
                let _ = yaftl_common::close_latest_block(st, true);
                yaftl_common::allocate_new_block(st, true);
                try_page_start = current_page;
                try_num_pages = to_write;
                try_buf_offset = buf_offset;
                continue;
            }
            init_user_spare_datas(st, current_page, max_write_pages);
            let mut result = SUCCESS;
            for i in 0..max_write_pages {
                let page = st.latest_user_blk.block_num.wrapping_mul(pps)
                    + st.latest_user_blk.used_pages
                    + i;
                let off = buf_offset + (bpp * i as usize);
                if off + bpp > p_buf.len() {
                    result = EINVAL;
                    break;
                }
                let mut page_buf = p_buf[off..off + bpp].to_vec();
                let mut spare_bytes = st.spare_buffer19[i as usize].to_bytes();
                let vfl = st.vfl();
                result = vfl.write_single_page(
                    page,
                    &mut page_buf,
                    Some(&mut spare_bytes),
                    1,
                );
                if failed(result) {
                    break;
                }
            }
            if failed(result) {
                yaftl_common::allocate_new_block(st, true);
                invalidate_pages(st, try_page_start, try_num_pages);
                let lb = st.latest_user_blk.block_num as usize;
                if lb < st.block_array.len()
                    && st.block_array[lb].status != BLOCKSTATUS_FREE
                {
                    yaftl_gc::gc_free_block(st, lb as u32, 1);
                }
                break;
            }
            finished = true;

            let used_before = st.latest_user_blk.used_pages;
            let block_num = st.latest_user_blk.block_num;
            for i in 0..max_write_pages {
                let idx = (used_before + i) as usize;
                if idx >= st.latest_user_blk.toc_buffer.len() {
                    st.latest_user_blk
                        .toc_buffer
                        .resize(idx + 1, 0xFFFF_FFFF);
                }
                st.latest_user_blk.toc_buffer[idx] = current_page.wrapping_add(i);
            }
            l2v::l2v_update(
                current_page,
                max_write_pages,
                used_before.wrapping_add(block_num.wrapping_mul(pps)),
            );
            let base_vpn = used_before.wrapping_add(block_num.wrapping_mul(pps));
            let mut cache_entry: u32 = 0;
            let mut slot = refresh_toc_caches(st, current_page, &mut cache_entry);
            for i in 0..max_write_pages {
                let off = (cache_entry as usize) * 4;
                if off + 4 > st.toc_caches[slot].buffer.len() {
                    st.toc_caches[slot].buffer.resize(off + 4, 0xFF);
                }
                st.toc_caches[slot].buffer[off..off + 4]
                    .copy_from_slice(&(base_vpn.wrapping_add(i)).to_le_bytes());
                cache_entry += 1;
                if cache_entry >= entries {
                    slot = refresh_toc_caches(
                        st,
                        current_page.wrapping_add(i).wrapping_add(1),
                        &mut cache_entry,
                    );
                }
            }

            current_page = current_page.wrapping_add(max_write_pages);
            st.latest_user_blk.used_pages = used_before.wrapping_add(max_write_pages);
            st.block_stats.num_valid_d_pages = st
                .block_stats
                .num_valid_d_pages
                .wrapping_add(max_write_pages);
            let lb = st.latest_user_blk.block_num as usize;
            if lb < st.block_array.len() {
                st.block_array[lb].valid_pages_d_no = st.block_array[lb]
                    .valid_pages_d_no
                    .wrapping_add(max_write_pages as u16);
            }
            st.stats.data_pages = st.stats.data_pages.wrapping_add(max_write_pages as u64);
            to_write -= max_write_pages;
            buf_offset += bpp * max_write_pages as usize;
        }
    }

    st.stats.field_0 = st.stats.field_0.wrapping_add(num_pages as u64);
    st.field_dc[2] = st.field_dc[2].wrapping_add(num_pages);
    if st.field_dc[2] >= st.geometry.total_usable_pages / 2
        || st.field_dc[3] >= st.geometry.num_blocks as u32 / 2
    {
        yaftl_flush_locked(st);
    }
    SUCCESS
}

/// Public port of `YAFTL_Read`.
pub fn yaftl_read(lpn: u32, n_pages: u32, p_buf: Option<&mut [u8]>) -> u32 {
    let mut st = state().lock().unwrap();
    yaftl_read_locked(&mut st, lpn, n_pages, p_buf)
}

/// Public port of `YAFTL_Write`.
pub fn yaftl_write(page_start: u32, num_pages: u32, p_buf: &[u8]) -> u32 {
    let mut st = state().lock().unwrap();
    yaftl_write_locked(&mut st, page_start, num_pages, p_buf)
}

/// Port of `ftl_yaftl_open`.
pub fn ftl_yaftl_open(vfl: &mut VflDevice) -> u32 {
    {
        let mut st = state().lock().unwrap();
        let addr = vfl as *mut VflDevice as usize;
        let mut fresh = YaftlState::default();
        fresh.vfl_addr = addr;
        *st = fresh;
        if failed(yaftl_init(&mut st)) {
            return EIO;
        }
        let (r, _) = yaftl_open_locked(&mut st, 0);
        if failed(r) {
            return EIO;
        }
        let bpp = st.bytes_per_page();
        st.bytes_per_page = bpp as u32;
    }
    l2v::l2v_open();
    SUCCESS
}

/// Port of `ftl_yaftl_read_single_page`.
pub fn ftl_yaftl_read_single_page(page: u32, buffer: &mut [u8]) -> u32 {
    let mut st = state().lock().unwrap();
    yaftl_read_locked(&mut st, page, 1, Some(buffer))
}

/// Port of `ftl_yaftl_write_single_page`.
pub fn ftl_yaftl_write_single_page(page: u32, buffer: &mut [u8]) -> u32 {
    let mut st = state().lock().unwrap();
    yaftl_write_locked(&mut st, page, 1, buffer)
}

struct YaftlFtlOps {
    core: Weak<Mutex<FtlCore>>,
}

impl FtlOps for YaftlFtlOps {
    fn open(&mut self, vfl: &mut VflDevice) -> u32 {
        let r = ftl_yaftl_open(vfl);
        if !failed(r) {
            let bpp = {
                let st = state().lock().unwrap();
                st.bytes_per_page()
            };
            if let Some(core) = self.core.upgrade() {
                if let Ok(mut c) = core.lock() {
                    c.block_size = bpp;
                }
            }
        }
        r
    }

    fn close(&mut self) {}

    fn read_single_page(&mut self, page: u32, buffer: &mut [u8]) -> u32 {
        ftl_yaftl_read_single_page(page, buffer)
    }

    fn write_single_page(&mut self, page: u32, buffer: &mut [u8]) -> u32 {
        ftl_yaftl_write_single_page(page, buffer)
    }
}

/// Rust equivalent of `ftl_yaftl_device_t`.
pub struct FtlYaftlDevice {
    pub ftl: FtlDevice,
}

impl FtlYaftlDevice {
    pub fn new() -> Self {
        let core = Arc::new(Mutex::new(FtlCore {
            ops: None,
            block_size: 0,
        }));
        {
            let mut c = core.lock().unwrap();
            c.ops = Some(Box::new(YaftlFtlOps {
                core: Arc::downgrade(&core),
            }));
        }
        let mut ftl = FtlDevice::from_core(0, core);
        let _ = ftl::ftl_init(&mut ftl);
        FtlYaftlDevice { ftl }
    }

    /// Equivalent of `ftl_yaftl_device_allocate`.
    pub fn allocate() -> Box<Self> {
        Box::new(Self::new())
    }

    pub fn open(&mut self, vfl: &mut VflDevice) -> u32 {
        let r = self.ftl.open(vfl);
        if !failed(r) {
            let bpp = {
                let st = state().lock().unwrap();
                st.bytes_per_page()
            };
            self.ftl.block_size = bpp as u32;
            if let Ok(mut c) = self.ftl.core.lock() {
                c.block_size = bpp;
            }
        }
        r
    }

    pub fn close(&mut self) {
        self.ftl.close();
    }

    pub fn read_single_page(&mut self, page: u32, buffer: &mut [u8]) -> u32 {
        self.ftl.read_single_page(page, buffer)
    }

    pub fn write_single_page(&mut self, page: u32, buffer: &mut [u8]) -> u32 {
        self.ftl.write_single_page(page, buffer)
    }

    pub fn register(&mut self) -> u32 {
        ftl::ftl_register(&mut self.ftl)
    }

    pub fn unregister(&mut self) {
        ftl::ftl_unregister(&mut self.ftl);
    }
}

impl Default for FtlYaftlDevice {
    fn default() -> Self {
        Self::new()
    }
}

/// Port of `ftl_yaftl_device_init`.
pub fn ftl_yaftl_device_init(dev: &mut FtlDevice) -> u32 {
    ftl::ftl_init(dev)
}

/// Port of `ftl_yaftl_device_allocate`.
pub fn ftl_yaftl_device_allocate() -> Box<FtlYaftlDevice> {
    FtlYaftlDevice::allocate()
}

/// Returns a boxed generic `FtlDevice` using the YAFTL implementation, for use
/// with `ftl::ftl_detect_with`.
pub fn ftl_yaftl_ftl_device() -> Box<FtlDevice> {
    Box::new(FtlYaftlDevice::new().ftl)
}
