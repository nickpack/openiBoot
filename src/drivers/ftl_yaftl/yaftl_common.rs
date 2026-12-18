//! Common YAFTL helpers: page I/O, block allocation, BTOC caches and TOC
//! cache management (port of `ftl-yaftl/yaftl_common.c`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::types::*;
use crate::util;
use crate::vfl::VflInfo;

fn vfl_err_failed(r: u32) -> bool {
    crate::error::failed(r)
}

/// Port of `deallocBTOC` from `yaftl_common.c`.  Locates the cache slot that
/// belongs to the given block instead of comparing raw buffer addresses.
fn dealloc_btoc_block(st: &mut YaftlState, block: u32) {
    for i in 0..st.num_btoc_caches as usize {
        if st.btoc_cache_blocks.get(i).copied().unwrap_or(-1) == block as i32 {
            st.btoc_cache_missing |= 1 << i;
            return;
        }
    }
    // The old pointer may still be associated with a placeholder (-3/-2).
    for i in 0..st.num_btoc_caches as usize {
        let b = st.btoc_cache_blocks.get(i).copied().unwrap_or(-1);
        if b == -3 || b == -2 {
            if (block == st.latest_user_blk.block_num && b == -3)
                || (block == st.latest_index_blk.block_num && b == -2)
            {
                st.btoc_cache_missing |= 1 << i;
                return;
            }
        }
    }
    util::system_panic("YAFTL: couldn't deallocate BTOC\r\n");
}

fn setup_index_spare(st: &mut YaftlState, spare: &mut SpareData, lpn: u32) {
    if st.last_written_block != st.latest_index_blk.block_num {
        st.last_written_block = st.latest_index_blk.block_num;
        st.max_index_usn = st.max_index_usn.wrapping_add(1);
    }
    spare.lpn = lpn;
    spare.type_ = PAGETYPE_INDEX;
    spare.usn = st.max_index_usn;
}

fn sync_latest_toc(st: &mut YaftlState) {
    let ub = st.latest_user_blk.block_num;
    let ib = st.latest_index_blk.block_num;
    let unbuf = st.latest_user_blk.toc_buffer.clone();
    let inbuf = st.latest_index_blk.toc_buffer.clone();
    for i in 0..st.num_btoc_caches as usize {
        if st.btoc_cache_blocks.get(i).copied() == Some(ub as i32) {
            if let Some(c) = st.btoc_caches.get_mut(i) {
                if c.len() == unbuf.len() {
                    c.copy_from_slice(&unbuf);
                }
            }
        }
        if st.btoc_cache_blocks.get(i).copied() == Some(ib as i32) {
            if let Some(c) = st.btoc_caches.get_mut(i) {
                if c.len() == inbuf.len() {
                    c.copy_from_slice(&inbuf);
                }
            }
        }
    }
}

fn write_index_page(st: &mut YaftlState, p_buf: &[u8], spare: &mut SpareData) -> i32 {
    let mut page;
    loop {
        let pages_per_sublk = st.pages_per_sublk();
        let toc_pages = st.toc_pages_per_block as u32;
        if st.latest_index_blk.used_pages >= pages_per_sublk - toc_pages {
            let _ = close_latest_block(st, false);
            allocate_new_block(st, false);
            if st.latest_index_blk.used_pages != 0 {
                util::system_panic("YAFTL: writeIndexPage expected a fresh index block\r\n");
            }
        }
        page = st.latest_index_blk.block_num * pages_per_sublk + st.latest_index_blk.used_pages;
        spare.usn = st.max_index_usn;
        let used = st.latest_index_blk.used_pages as usize;
        if used < st.latest_index_blk.toc_buffer.len() {
            st.latest_index_blk.toc_buffer[used] = spare.lpn;
        }
        if write_page(st, page, p_buf, spare) == 0 {
            break;
        }
        let block = st.latest_index_blk.block_num;
        crate::drivers::ftl_yaftl::yaftl_gc::gc_list_push_back(&mut st.gc.index.list, block);
        allocate_new_block(st, false);
    }
    let b = st.latest_index_blk.block_num as usize;
    if let Some(blk) = st.block_array.get_mut(b) {
        blk.valid_pages_i_no = blk.valid_pages_i_no.wrapping_add(1);
    }
    st.block_stats.num_valid_i_pages = st.block_stats.num_valid_i_pages.wrapping_add(1);
    st.stats.index_pages = st.stats.index_pages.wrapping_add(1);
    st.latest_index_blk.used_pages += 1;
    let lpn = spare.lpn as usize;
    if let Some(t) = st.toc_array.get_mut(lpn) {
        t.index_page = page;
    }
    sync_latest_toc(st);
    0
}

pub fn setup_clean_spare(st: &mut YaftlState, spare: &mut SpareData) {
    st.max_index_usn = st.max_index_usn.wrapping_add(1);
    spare.usn = st.max_index_usn;
    spare.type_ = PAGETYPE_FTL_CLEAN;
}

fn read_page_impl(
    st: &mut YaftlState,
    page: u32,
    data: &mut [u8],
    mut spare: Option<&mut SpareData>,
    disable_aes: u32,
    empty_ok: u32,
    scrub: u32,
) -> u32 {
    let _ = scrub;
    let bytes_per_page = st.bytes_per_page().max(1);
    let block = (page / st.pages_per_sublk().max(1)) as usize;
    let mut spare_local = spare.as_deref().copied().unwrap_or_default();
    let mut refresh_page: i32 = 0;
    let result = {
        let v = st.vfl();
        let mut spare_bytes = spare_local.to_bytes();
        let n = data.len().min(bytes_per_page);
        let ret = v.read_single_page(
            page,
            &mut data[..n],
            Some(&mut spare_bytes),
            empty_ok as i32,
            Some(&mut refresh_page),
            disable_aes,
        );
        spare_local = SpareData::from_bytes(&spare_bytes);
        ret
    };
    if let Some(sp) = spare.as_deref_mut() {
        *sp = spare_local;
    }
    if vfl_err_failed(result) {
        let status = st.block_array.get(block).map(|b| b.status).unwrap_or(0);
        util::buffer_printf(&format!(
            "YAFTL_readPage: We got read failure: page {}, block {}, block status {}, scrub {}.\r\n",
            page, block, status, scrub
        ));
        return ERROR_ARG;
    }
    if let Some(blk) = st.block_array.get_mut(block) {
        blk.read_count = blk.read_count.wrapping_add(1);
        if result != 0 {
            let _ = blk;
        }
    }
    let rc = st.block_array.get(block).map(|b| b.read_count).unwrap_or(0);
    if rc > REFRESH_TRIGGER {
        st.refresh_needed = true;
        if refresh_page == 0 {
            return result;
        }
    } else {
        if refresh_page == 0 {
            return result;
        }
        st.refresh_needed = true;
    }
    util::buffer_printf(&format!("YAFTL: refresh triggered at page {}\r\n", page));
    st.stats.refreshes = st.stats.refreshes.wrapping_add(1);
    if let Some(blk) = st.block_array.get_mut(block) {
        blk.read_count = REFRESH_TRIGGER + 1;
    }
    result
}

pub fn read_page(
    st: &mut YaftlState,
    page: u32,
    data: &mut [u8],
    spare: Option<&mut SpareData>,
    disable_aes: u32,
    empty_ok: u32,
    scrub: u32,
) -> u32 {
    read_page_impl(st, page, data, spare, disable_aes, empty_ok, scrub)
}

pub fn write_page(
    st: &mut YaftlState,
    page: u32,
    data: &[u8],
    spare: &SpareData,
) -> u32 {
    let block = (page / st.pages_per_sublk().max(1)) as usize;
    if st.field_78 {
        write_index_toc(st);
        st.field_78 = false;
    }
    let mut buf = data.to_vec();
    let bytes_per_page = st.bytes_per_page();
    if buf.len() < bytes_per_page {
        buf.resize(bytes_per_page, 0);
    }
    let result = {
        let v = st.vfl();
        let mut spare_bytes = spare.to_bytes();
        let n = buf.len().min(bytes_per_page);
        v.write_single_page(page, &mut buf[..n], Some(&mut spare_bytes), 1)
    };
    if vfl_err_failed(result) {
        let status = st.block_array.get(block).map(|b| b.status).unwrap_or(0);
        util::buffer_printf(&format!(
            "YAFTL_writePage: We got write failure: page {}, block {}, block status {}.\r\n",
            page, block, status
        ));
        return ERROR_ARG;
    }
    0
}

pub fn write_index_toc(st: &mut YaftlState) -> u32 {
    util::buffer_printf("WARNING - You NEED to call ftl_flush before rebooting. - WARNING\r\n");
    let mut spare = SpareData::default();
    setup_clean_spare(st, &mut spare);
    let page = st.ctrl_block_page_offset + st.ftl_cxt_page;
    let toc = st.latest_index_blk.toc_buffer.clone();
    let mut bytes = vec![0u8; st.toc_pages_per_block as usize * st.bytes_per_page()];
    let src_len = bytes.len().min(toc.len() * 4);
    for i in 0..src_len / 4 {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&toc[i].to_le_bytes());
    }
    // Write directly through VFL (as the C implementation does) to avoid
    // recursing back through `write_page` while `field_78` is still set.
    let result = {
        let mut spare_bytes = spare.to_bytes();
        let v = st.vfl();
        v.write_single_page(page, &mut bytes, Some(&mut spare_bytes), 1)
    };
    if vfl_err_failed(result) {
        let ctrl = st.ftl_ctrl_block[st.sel_ctrl_block_index as usize] as u32;
        {
            let v = st.vfl();
            let _ = v.erase_single_block(ctrl, 1);
        }
        if let Some(b) = st.block_array.get_mut(ctrl as usize) {
            b.erase_count = b.erase_count.wrapping_add(1);
            b.status = BLOCKSTATUS_FTLCTRL;
        }
        st.total_erase_count = st.total_erase_count.wrapping_add(1);
        st.sel_ctrl_block_index = (st.sel_ctrl_block_index + 1) % 3;
        let ctrl2 = st.ftl_ctrl_block[st.sel_ctrl_block_index as usize] as u32;
        if let Some(b) = st.block_array.get_mut(ctrl2 as usize) {
            b.status = BLOCKSTATUS_FTLCTRL_SEL;
        }
        {
            let v = st.vfl();
            let _ = v.erase_single_block(ctrl2, 1);
        }
        if let Some(b) = st.block_array.get_mut(ctrl2 as usize) {
            b.erase_count = b.erase_count.wrapping_add(1);
        }
        st.total_erase_count = st.total_erase_count.wrapping_add(1);
        st.ftl_cxt_page = 0xFFFF_FFFF;
    }
    crate::error::SUCCESS
}

pub fn read_multi_pages(
    st: &mut YaftlState,
    pages_array: &[u32],
    n_pages: u32,
    data_buffer: &mut [u8],
    mut meta_buffers: Option<&mut [SpareData]>,
    disable_aes: u32,
    scrub: u32,
) -> i32 {
    let mut tmp_meta: Vec<SpareData>;
    let meta: &mut [SpareData] = if let Some(m) = meta_buffers.as_deref_mut() {
        m
    } else {
        tmp_meta = vec![SpareData::default(); n_pages as usize];
        &mut tmp_meta
    };
    let bpp = st.bytes_per_page();
    let pages_per_sublk = st.pages_per_sublk().max(1);
    let pps = pages_per_sublk as usize;
    let mut pages_to_read = n_pages as i64;

    let read_chunk = |st: &mut YaftlState,
                          meta: &mut [SpareData],
                          pages_array: &[u32],
                          data_buffer: &mut [u8],
                          chunk: usize,
                          count: usize|
     -> bool {
        let mut ok = true;
        for j in 0..count {
            let idx = chunk * pps + j;
            let page = *pages_array.get(idx).unwrap_or(&0xFFFF_FFFF);
            let start = idx * bpp;
            if start + bpp > data_buffer.len() || idx >= meta.len() {
                return false;
            }
            let ret = read_page(
                st,
                page,
                &mut data_buffer[start..start + bpp],
                Some(&mut meta[idx]),
                disable_aes,
                1,
                scrub,
            );
            if ret != 0 {
                ok = false;
            }
        }
        ok
    };

    let mut i = 0usize;
    while pages_to_read > pages_per_sublk as i64 {
        if !read_chunk(st, meta, pages_array, data_buffer, i, pps) {
            util::buffer_printf("yaftl: _readMultiPages: We weren't able to overcome read failure.\r\n");
            return 0;
        }
        // Mirror the C read-ahead bookkeeping: count the next chunk's block.
        let next_page = *pages_array.get((i + 1) * pps).unwrap_or(&0xFFFF_FFFF);
        let block = (next_page / pages_per_sublk) as usize;
        if let Some(b) = st.block_array.get_mut(block) {
            b.read_count = b.read_count.wrapping_add(1);
        }
        pages_to_read -= pages_per_sublk as i64;
        i += 1;
    }

    if pages_to_read == 0 {
        return 1;
    }

    // Final (partial) chunk.
    let first_page = *pages_array.get(i * pps).unwrap_or(&0xFFFF_FFFF);
    let block = (first_page / pages_per_sublk) as usize;
    if let Some(b) = st.block_array.get_mut(block) {
        b.read_count = b.read_count.wrapping_add(1);
    }
    if !read_chunk(st, meta, pages_array, data_buffer, i, pages_to_read as usize) {
        return 0;
    }
    1
}

/// Port of `YAFTL_writeMultiPages`.  In Rust the per-page data and spare
/// offsets are applied for each page (the C code relies on VFL's scattered
/// write path).
pub fn write_multi_pages(
    st: &mut YaftlState,
    block: u32,
    start: u32,
    num_pages: usize,
    p_buf: &[u8],
    p_spare: &[SpareData],
    scrub: u8,
) -> i32 {
    if st.field_78 {
        write_index_toc(st);
        st.field_78 = false;
    }
    let bpp = st.bytes_per_page();
    let pages_per_sublk = st.pages_per_sublk();
    for i in 0..num_pages {
        let page = block * pages_per_sublk + start + i as u32;
        let off = i * bpp;
        if off + bpp > p_buf.len() {
            return 1;
        }
        let mut buf = p_buf[off..off + bpp].to_vec();
        let spare = p_spare.get(i).copied().unwrap_or_default();
        let mut spare_bytes = spare.to_bytes();
        let result = {
            let v = st.vfl();
            v.write_single_page(page, &mut buf, Some(&mut spare_bytes), scrub as i32)
        };
        if vfl_err_failed(result) {
            let status = st.block_array.get(block as usize).map(|b| b.status).unwrap_or(0);
            util::buffer_printf(&format!(
                "YAFTL: writeMultiPages got write failure: block {}, page {}, result {:08x}, block status {}\r\n",
                block,
                start + i as u32,
                result,
                status
            ));
            return 1;
        }
    }
    0
}

pub fn allocate_new_block(st: &mut YaftlState, is_user_block: bool) {
    st.field_dc[0] = st.field_dc[0].wrapping_add(1);
    if is_user_block {
        st.latest_user_blk.usn = st.max_index_usn;
    } else {
        st.latest_index_blk.usn = st.max_index_usn;
    }
    let mut best_blk: u32 = 0xFFFF_FFFF;
    let mut min_erase_cnt: u32 = 0xFFFF_FFFF;
    let num_blocks = st.num_blocks();
    for curr_blk in 0..num_blocks {
        let (status, unkn5, _erase_count) = {
            let b = &st.block_array[curr_blk as usize];
            (b.status, b.unkn5, b.erase_count)
        };
        if status != BLOCKSTATUS_FREE {
            continue;
        }
        if (is_user_block && unkn5 == 2) || (!is_user_block && unkn5 == 4) {
            if st.field_78 {
                write_index_toc(st);
                st.field_78 = false;
            }
            let r = {
                let v = st.vfl();
                v.erase_single_block(curr_blk, 1)
            };
            if vfl_err_failed(r) {
                util::system_panic("YAFTL: YAFTL_allocateNewBlock failed to erase block\r\n");
            }
            {
                let b = &mut st.block_array[curr_blk as usize];
                b.unkn5 = 0;
                b.erase_count = b.erase_count.wrapping_add(1);
            }
            st.field_dc[3] = st.field_dc[3].wrapping_add(1);
            let ec = st.block_array[curr_blk as usize].erase_count;
            if ec > st.max_block_erase_count {
                st.max_block_erase_count = ec;
            }
        }
        if unkn5 != 2 && unkn5 != 5 {
            let b = &st.block_array[curr_blk as usize];
            if b.erase_count < min_erase_cnt {
                if b.valid_pages_i_no != 0 {
                    util::system_panic("YAFTL: YAFTL_allocateNewBlock found an empty block with validPagesINo != 0\r\n");
                }
                if b.valid_pages_d_no != 0 {
                    util::system_panic("YAFTL: YAFTL_allocateNewBlock found an empty block with validPagesDNo != 0\r\n");
                }
                min_erase_cnt = b.erase_count;
                best_blk = curr_blk;
            }
        }
    }
    if best_blk == 0xFFFF_FFFF {
        util::system_panic("YAFTL: YAFTL_allocateNewBlock is out of blocks\r\n");
    }
    let old_block = if is_user_block {
        st.latest_user_blk.block_num
    } else {
        st.latest_index_blk.block_num
    };
    dealloc_btoc_block(st, old_block);

    if st.block_array[best_blk as usize].unkn5 == 1 {
        if st.field_78 {
            write_index_toc(st);
            st.field_78 = false;
        }
        let r = {
            let v = st.vfl();
            v.erase_single_block(best_blk, 1)
        };
        if vfl_err_failed(r) {
            return;
        }
        let b = &mut st.block_array[best_blk as usize];
        b.erase_count = b.erase_count.wrapping_add(1);
        b.unkn5 = 0;
        st.field_dc[3] = st.field_dc[3].wrapping_add(1);
    }

    let toc_len = st.toc_pages_per_block as usize * st.bytes_per_page() / 4;
    let new_toc = alloc_btoc(st, best_blk);
    let _ = toc_len;
    if is_user_block {
        if let Some(b) = st.block_array.get_mut(old_block as usize) {
            b.status = BLOCKSTATUS_ALLOCATED;
        }
        st.latest_user_blk.block_num = best_blk;
        if let Some(b) = st.block_array.get_mut(best_blk as usize) {
            b.status = BLOCKSTATUS_GC;
        }
        st.latest_user_blk.used_pages = 0;
        st.latest_user_blk.toc_buffer = new_toc;
        st.block_stats.num_available = st.block_stats.num_available.wrapping_sub(1);
        st.block_stats.num_allocated = st.block_stats.num_allocated.wrapping_add(1);
    } else {
        if let Some(b) = st.block_array.get_mut(old_block as usize) {
            b.status = BLOCKSTATUS_I_ALLOCATED;
        }
        st.latest_index_blk.block_num = best_blk;
        if let Some(b) = st.block_array.get_mut(best_blk as usize) {
            b.status = BLOCKSTATUS_I_GC;
        }
        st.latest_index_blk.used_pages = 0;
        st.latest_index_blk.toc_buffer = new_toc;
        st.block_stats.num_i_available = st.block_stats.num_i_available.wrapping_sub(1);
        st.block_stats.num_i_allocated = st.block_stats.num_i_allocated.wrapping_add(1);
    }
    st.block_stats.num_free = st.block_stats.num_free.wrapping_sub(1);
    st.stats.free_blocks = st.stats.free_blocks.wrapping_sub(1);
    sync_latest_toc(st);
}

pub fn close_latest_block(st: &mut YaftlState, is_user_block: bool) -> u32 {
    let mut spare = SpareData::default();
    let (used_pages, block_num, toc_buffer) = if is_user_block {
        spare.type_ = PAGETYPE_CLOSED;
        spare.usn = st.latest_user_blk.usn;
        (
            st.latest_user_blk.used_pages,
            st.latest_user_blk.block_num,
            st.latest_user_blk.toc_buffer.clone(),
        )
    } else {
        spare.type_ = PAGETYPE_CLOSED | PAGETYPE_INDEX;
        spare.usn = st.latest_index_blk.usn;
        (
            st.latest_index_blk.used_pages,
            st.latest_index_blk.block_num,
            st.latest_index_blk.toc_buffer.clone(),
        )
    };
    let pages_per_sublk = st.pages_per_sublk();
    let toc_pages = st.toc_pages_per_block as u32;
    let bpp = st.bytes_per_page();
    if used_pages == pages_per_sublk - toc_pages {
        let page = block_num * pages_per_sublk + used_pages;
        let mut raw = vec![0u8; toc_pages as usize * bpp];
        for i in 0..toc_pages as usize {
            let per_page = bpp / 4;
            for j in 0..per_page {
                let wi = i * per_page + j;
                if let Some(w) = toc_buffer.get(wi) {
                    let off = i * bpp + j * 4;
                    if off + 4 <= raw.len() {
                        raw[off..off + 4].copy_from_slice(&w.to_le_bytes());
                    }
                }
            }
        }
        for i in 0..toc_pages as usize {
            let result = write_page(st, page + i as u32, &raw[i * bpp..(i + 1) * bpp], &spare);
            if vfl_err_failed(result) {
                return crate::error::EINVAL;
            }
        }
    }
    crate::error::SUCCESS
}

pub fn alloc_btoc(st: &mut YaftlState, block: u32) -> Vec<u32> {
    let mut min_usn = INT_MAX;
    let mut found: i32 = -1;
    let n = st.unkac_2.max(1);
    st.unkb0_1 = (st.unkb0_1 + 1) % n;
    let b0 = st.unkb0_1 as usize;
    if b0 < st.unkb4_buffer.len() {
        st.unkb4_buffer[b0] = block as i32;
    }
    if let Some(buf) = st.unkb8_buffer.get_mut(b0) {
        buf.fill(0xFFFF_FFFF);
    }
    st.btoc_curr_usn = st.btoc_curr_usn.wrapping_add(1);
    for i in 0..st.num_btoc_caches as usize {
        if (st.unk80_3 & (1 << i)) != 0
            && (st.btoc_cache_missing & (1 << i)) != 0
            && st.btoc_cache_usn.get(i).copied().unwrap_or(0) < min_usn
        {
            found = i as i32;
            min_usn = st.btoc_cache_usn[i];
        }
    }
    if found == -1 {
        util::system_panic("yaftl: couldn't allocate a BTOC\r\n");
    }
    let fi = found as usize;
    st.btoc_cache_missing &= !(1u32 << fi);
    if fi < st.btoc_cache_blocks.len() {
        st.btoc_cache_blocks[fi] = block as i32;
    }
    if fi < st.btoc_cache_usn.len() {
        st.btoc_cache_usn[fi] = st.btoc_curr_usn;
    }
    let toc_words = st.toc_pages_per_block as usize * st.bytes_per_page() / 4;
    if let Some(cache) = st.btoc_caches.get_mut(fi) {
        if cache.len() != toc_words {
            cache.resize(toc_words, 0xFFFF_FFFF);
        }
        cache.fill(0xFFFF_FFFF);
        cache.clone()
    } else {
        vec![0xFFFF_FFFF; toc_words]
    }
}

pub fn get_btoc(st: &mut YaftlState, block: u32) -> Option<Vec<u32>> {
    sync_latest_toc(st);
    let mut cache: Option<Vec<u32>> = None;
    let mut max_usn: i32 = -1;
    for i in 0..st.num_btoc_caches as usize {
        if st.btoc_cache_blocks.get(i).copied().unwrap_or(-1) == block as i32
            && st.btoc_cache_usn.get(i).copied().unwrap_or(-1) > max_usn
        {
            cache = st.btoc_caches.get(i).cloned();
            max_usn = st.btoc_cache_usn.get(i).copied().unwrap_or(-1);
        }
    }
    cache
}

pub fn read_btoc_pages(
    st: &mut YaftlState,
    offset: u32,
    data: &mut [u32],
    spare: &mut SpareData,
    disable_aes: u8,
    scrub: u8,
    max: u32,
) -> u32 {
    let toc_pages = st.toc_pages_per_block as usize;
    let bpp = st.bytes_per_page();
    let mut raw = vec![0u8; toc_pages * bpp];
    for i in 0..toc_pages {
        let result = read_page(
            st,
            offset + i as u32,
            &mut raw[i * bpp..(i + 1) * bpp],
            Some(spare),
            disable_aes as u32,
            1,
            scrub as u32,
        );
        if result != 0 {
            return result;
        }
    }
    let words = raw.len() / 4;
    for j in 0..words.min(data.len()) {
        let v = u32::from_le_bytes([raw[j * 4], raw[j * 4 + 1], raw[j * 4 + 2], raw[j * 4 + 3]]);
        data[j] = if v >= max { 0xFFFF_FFFF } else { v };
    }
    crate::error::SUCCESS
}

pub fn find_free_toc_cache(st: &YaftlState) -> u32 {
    for i in 0..st.num_toc_caches as usize {
        if st.toc_caches.get(i).map(|c| c.state) == Some(CACHESTATE_FREE) {
            return i as u32;
        }
    }
    0xFFFF
}

pub fn clear_entry_in_cache(st: &mut YaftlState, cache_idx: u16) -> u32 {
    #[derive(Clone, Copy)]
    struct Best {
        use_count: u16,
        idx: u16,
    }
    let mut best_dirty = Best {
        use_count: 0xFFFF,
        idx: 0xFFFF,
    };
    let mut best_clean = Best {
        use_count: 0xFFFF,
        idx: 0xFFFF,
    };
    if cache_idx == 0xFFFF {
        for i in 0..st.num_toc_caches as usize {
            let cache = &st.toc_caches[i];
            if cache.state == CACHESTATE_FREE {
                return i as u32;
            } else if cache.state == CACHESTATE_DIRTY && cache.use_count < best_dirty.use_count {
                best_dirty.use_count = cache.use_count;
                best_dirty.idx = i as u16;
            } else if cache.state == CACHESTATE_CLEAN && cache.use_count < best_clean.use_count {
                best_clean.use_count = cache.use_count;
                best_clean.idx = i as u16;
            }
        }
    } else {
        let ci = cache_idx as usize;
        let cache = match st.toc_caches.get(ci) {
            Some(c) => c,
            None => return 0xFFFF,
        };
        if cache.state == CACHESTATE_FREE {
            return cache_idx as u32;
        } else if cache.state == CACHESTATE_CLEAN {
            if cache.use_count != 0xFFFF {
                best_clean.idx = cache_idx;
            }
        } else if cache.state == CACHESTATE_DIRTY {
            if cache.use_count != 0xFFFF {
                best_dirty.idx = cache_idx;
            }
        }
    }
    let bpp = st.bytes_per_page();
    if best_clean.idx != 0xFFFF {
        let ci = best_clean.idx as usize;
        let page = st.toc_caches[ci].page as usize;
        if let Some(t) = st.toc_array.get_mut(page) {
            t.cache_num = 0xFFFF;
        }
        let c = &mut st.toc_caches[ci];
        if c.buffer.len() < bpp {
            c.buffer.resize(bpp, 0xFF);
        }
        c.buffer[..bpp].fill(0xFF);
        c.state = CACHESTATE_FREE;
        c.use_count = 0;
        st.num_free_caches = st.num_free_caches.wrapping_add(1);
        return best_clean.idx as u32;
    }
    if best_dirty.idx != 0xFFFF {
        let ci = best_dirty.idx as usize;
        let old_page = st.toc_caches[ci].page;
        let old_index_page = st
            .toc_array
            .get(old_page as usize)
            .map(|t| t.index_page)
            .unwrap_or(0xFFFF_FFFF);
        if let Some(t) = st.toc_array.get_mut(old_page as usize) {
            t.cache_num = 0xFFFF;
        }
        let mut p_spare = SpareData::default();
        setup_index_spare(st, &mut p_spare, old_page);
        if old_index_page != 0xFFFF_FFFF {
            let old_index_block = (old_index_page / st.pages_per_sublk().max(1)) as usize;
            if st
                .block_array
                .get(old_index_block)
                .map(|b| b.valid_pages_i_no)
                .unwrap_or(0)
                == 0
            {
                util::system_panic("YAFTL: clearEntryInCache tried to invalidate an index page in block with no index pages\r\n");
            }
            if let Some(b) = st.block_array.get_mut(old_index_block) {
                b.valid_pages_i_no = b.valid_pages_i_no.wrapping_sub(1);
            }
            st.block_stats.num_valid_i_pages =
                st.block_stats.num_valid_i_pages.wrapping_sub(1);
            st.stats.index_pages = st.stats.index_pages.wrapping_sub(1);
        }
        let cache_buf = st.toc_caches[ci].buffer.clone();
        let result = write_index_page(st, &cache_buf, &mut p_spare);
        if result != 0 {
            util::system_panic("YAFTL: clearEntryInCache failed to write dirty index page\r\n");
        }
        if let Some(t) = st.toc_array.get_mut(old_page as usize) {
            t.cache_num = 0xFFFF;
        }
        let c = &mut st.toc_caches[ci];
        c.state = CACHESTATE_FREE;
        c.use_count = 0;
        if c.buffer.len() < bpp {
            c.buffer.resize(bpp, 0xFF);
        }
        c.buffer[..bpp].fill(0xFF);
        st.num_free_caches = st.num_free_caches.wrapping_add(1);
        return best_dirty.idx as u32;
    }
    0xFFFF
}

pub fn copy_btoc(dest: &mut [u32], src: &[u32], max_val: u32) {
    let words = dest.len().min(src.len());
    for i in 0..dest.len() {
        if i < src.len() {
            let val = src[i];
            dest[i] = if val >= max_val { 0xFFFF_FFFF } else { val };
        } else {
            dest[i] = 0xFFFF_FFFF;
        }
    }
    let _ = words;
}

// Keep the VflInfo import reachable for callers that re-export geometry
// queries alongside these helpers.
pub fn info_variant_pages_per_block() -> VflInfo {
    VflInfo::PagesPerBlockTotalBanks
}
