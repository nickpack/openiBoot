//! Garbage collection for YAFTL (port of `ftl-yaftl/yaftl_gc.c`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::l2v::{l2v_search, l2v_update};
use super::types::*;
use super::yaftl_common::*;
use crate::error::*;
use crate::util;

fn gc_populate_btoc(st: &mut YaftlState, is_index: bool, scrub: u8, max: u32) {
    let chosen = if is_index {
        st.gc.index.chosen_block
    } else {
        st.gc.data.chosen_block
    };
    let data_pages = st.pages_per_sublk() - st.toc_pages_per_block as u32;
    if is_index {
        st.gc.index.data_pages_per_sublk = data_pages;
    } else {
        st.gc.data.data_pages_per_sublk = data_pages;
    }
    if let Some(cache) = get_btoc(st, chosen) {
        if is_index {
            copy_btoc(&mut st.gc.index.btoc, &cache, max);
        } else {
            copy_btoc(&mut st.gc.data.btoc, &cache, max);
        }
        return;
    }
    let pps = st.pages_per_sublk();
    let toc_pages = st.toc_pages_per_block as u32;
    let page = chosen * pps + pps - toc_pages;
    let words = st.gc.data.btoc.len().max(st.gc.index.btoc.len());
    let mut tmp = vec![0xFFFF_FFFFu32; words];
    let mut p_spare = st.gc_spare_buffer;
    let result = read_btoc_pages(st, page, &mut tmp, &mut p_spare, 0, scrub, max);
    st.gc_spare_buffer = p_spare;
    if result == 0 && (p_spare.type_ & PAGETYPE_CLOSED) != 0 {
        if is_index {
            copy_btoc(&mut st.gc.index.btoc, &tmp, max);
        } else {
            copy_btoc(&mut st.gc.data.btoc, &tmp, max);
        }
        return;
    }
    // Must read each page individually.
    let bpp = st.bytes_per_page();
    let _ = bpp;
    let mut page_values = vec![0xFFFF_FFFFu32; (words).min(data_pages as usize)];
    let mut page_buf = if is_index {
        core::mem::take(&mut st.gc.index.page_buffer1)
    } else {
        core::mem::take(&mut st.gc.data.page_buffer1)
    };
    if page_buf.len() < st.bytes_per_page() {
        page_buf.resize(st.bytes_per_page(), 0);
    }
    for i in 0..data_pages as usize {
        let page = chosen * pps + i as u32;
        let mut sp = st.gc_spare_buffer;
        let result = read_page(
            st,
            page,
            &mut page_buf,
            Some(&mut sp),
            0,
            1,
            scrub as u32,
        );
        st.gc_spare_buffer = sp;
        if result == 0 && sp.lpn < max {
            if i < page_values.len() {
                page_values[i] = sp.lpn;
            }
        }
    }
    if is_index {
        st.gc.index.page_buffer1 = page_buf;
        for (dst, val) in st.gc.index.btoc.iter_mut().zip(page_values.iter()) {
            *dst = *val;
        }
    } else {
        st.gc.data.page_buffer1 = page_buf;
        for (dst, val) in st.gc.data.btoc.iter_mut().zip(page_values.iter()) {
            *dst = *val;
        }
    }
}

fn gc_list_pop_front(list: &mut GCList) -> u32 {
    if list.head == list.tail {
        util::system_panic("YAFTL: gcListPopFront was called but list is empty\r\n");
    }
    let block = list.block[list.head as usize];
    list.head += 1;
    if list.head > GCLIST_MAX as u32 {
        list.head = 0;
    }
    block
}

fn gc_fill_index(st: &mut YaftlState, lpn: u32, p_buf: &mut [u32]) -> i32 {
    let base_page = (st.toc_entries_per_page as u32) * lpn;
    let entries = st.toc_entries_per_page as usize;
    let mut i: usize = 0;
    st.gc.index.read_c.span = 0;
    while i < entries {
        if st.gc.index.read_c.span == 0 {
            st.gc.index.read_c.page_index = base_page + i as u32;
            l2v_search(&mut st.gc.index.read_c);
            if st.gc.index.read_c.span == 0 {
                util::system_panic("YAFTL: gcFillIndex -- no such page\r\n");
            }
        }
        let mut vpn = st.gc.index.read_c.vpn;
        let count = (entries - i).min(st.gc.index.read_c.span as usize);
        if vpn == L2V_VPN_MISS {
            return 0;
        } else if vpn == L2V_VPN_SPECIAL {
            for j in 0..count {
                if i + j < p_buf.len() {
                    p_buf[i + j] = 0xFFFF_FFFF;
                }
            }
        } else if l2v_vpn_is_normal(vpn) {
            for j in 0..count {
                if i + j < p_buf.len() {
                    p_buf[i + j] = vpn;
                }
                vpn = vpn.wrapping_add(1);
            }
            st.gc.index.read_c.vpn += count as u32;
        } else {
            util::system_panic("YAFTL: gcFillIndex got an invalid vpn\r\n");
        }
        i += count;
        st.gc.index.read_c.span -= count as u32;
    }
    1
}

fn gc_read_zone_data(st: &mut YaftlState, is_index: bool, scrub: u8) -> u32 {
    let cur_zone_size;
    let zone: Vec<u32>;
    let mut spare_array: Vec<SpareData>;
    let mut page_buffer: Vec<u8>;
    let pps = st.pages_per_sublk();
    let bpp = st.bytes_per_page();
    if is_index {
        let mut read_needed = false;
        cur_zone_size = st.gc.index.cur_zone_size;
        zone = take_or_clone(&mut st.gc.index.zone);
        spare_array = core::mem::take(&mut st.gc.index.spare_array);
        page_buffer = core::mem::take(&mut st.gc.index.page_buffer2);
        if page_buffer.len() < (cur_zone_size as usize) * bpp {
            page_buffer.resize((cur_zone_size as usize) * bpp, 0);
        }
        let btoc = st.gc.index.btoc.clone();
        for i in 0..cur_zone_size as usize {
            let z = *zone.get(i).unwrap_or(&0);
            let entry = *btoc.get((z % pps) as usize).unwrap_or(&0xFFFF_FFFF);
            if i < spare_array.len() {
                spare_array[i].lpn = entry;
            }
            if entry == 0xFFFF_FFFF {
                util::system_panic("YAFTL: gcReadZoneData read an invalid LPN\r\n");
            }
            let mut page_words = vec![0u32; st.toc_entries_per_page as usize];
            if gc_fill_index(st, entry, &mut page_words) == 0 {
                read_needed = true;
                break;
            } else {
                for (k, w) in page_words.iter().enumerate() {
                    let off = i * bpp + k * 4;
                    if off + 4 <= page_buffer.len() {
                        page_buffer[off..off + 4].copy_from_slice(&w.to_le_bytes());
                    }
                }
            }
        }
        if !read_needed {
            st.gc.index.zone = zone;
            st.gc.index.spare_array = spare_array;
            st.gc.index.page_buffer2 = page_buffer;
            return 0;
        }
        let r = read_multi_pages(
            st,
            &zone,
            cur_zone_size,
            &mut page_buffer,
            Some(&mut spare_array),
            1,
            scrub as u32,
        );
        st.gc.index.zone = zone;
        st.gc.index.spare_array = spare_array;
        st.gc.index.page_buffer2 = page_buffer;
        if r != 1 {
            util::system_panic("YAFTL: gcReadZoneData couldn't read multi pages\r\n");
        }
        return 0;
    }
    cur_zone_size = st.gc.data.cur_zone_size;
    zone = take_or_clone(&mut st.gc.data.zone);
    spare_array = core::mem::take(&mut st.gc.data.spare_array);
    page_buffer = core::mem::take(&mut st.gc.data.page_buffer2);
    if page_buffer.len() < (cur_zone_size as usize) * bpp {
        page_buffer.resize((cur_zone_size as usize) * bpp, 0);
    }
    let r = read_multi_pages(
        st,
        &zone,
        cur_zone_size,
        &mut page_buffer,
        Some(&mut spare_array),
        0,
        scrub as u32,
    );
    st.gc.data.zone = zone;
    st.gc.data.spare_array = spare_array;
    st.gc.data.page_buffer2 = page_buffer;
    if r != 1 {
        util::system_panic("YAFTL: gcReadZoneData couldn't read multi pages\r\n");
    }
    0
}

fn take_or_clone(v: &mut Vec<u32>) -> Vec<u32> {
    core::mem::take(v)
}

fn gc_handle_vpn_miss(st: &mut YaftlState, scrub: u8) -> i32 {
    let btoc_idx = st.gc.data.btoc_idx as usize;
    let btoc_entry = *st.gc.data.btoc.get(btoc_idx).unwrap_or(&0xFFFF_FFFF);
    let entries = st.toc_entries_per_page as u32;
    let index_page_no = btoc_entry / entries;
    let toc_array_len = st.toc_array_length as u32;
    if index_page_no >= toc_array_len {
        util::system_panic("YAFTL: gcHandleVpnMiss got an out-of-range index page\r\n");
    }
    let mut page = st.toc_array[index_page_no as usize].index_page;
    let mut cache = st.toc_array[index_page_no as usize].cache_num;
    if cache == 0xFFFF {
        if page == 0xFFFF_FFFF {
            return -2;
        }
        let mut cache_u32 = find_free_toc_cache(st);
        if cache_u32 == 0xFFFF {
            cache_u32 = clear_entry_in_cache(st, 0xFFFF);
            if cache_u32 == 0xFFFF {
                st.gc.data.state = 3;
                return -1;
            }
        }
        cache = cache_u32 as u16;
        let mut buf = core::mem::take(&mut st.toc_caches[cache as usize].buffer);
        let bpp = st.bytes_per_page();
        if buf.len() < bpp {
            buf.resize(bpp, 0);
        }
        let mut p_spare = st.gc_spare_buffer;
        let status = read_page(
            st,
            page,
            &mut buf,
            Some(&mut p_spare),
            0,
            1,
            scrub as u32,
        );
        st.gc_spare_buffer = p_spare;
        st.toc_caches[cache as usize].buffer = buf;
        if status != 0 {
            if st.field_78 {
                write_index_toc(st);
                st.field_78 = true;
            }
            util::system_panic("YAFTL: gcHandleVpnMiss Index UECC page\r\n");
        } else if (p_spare.type_ & PAGETYPE_INDEX) == 0 {
            if st.field_78 {
                write_index_toc(st);
                st.field_78 = true;
            }
            util::system_panic("YAFTL: gcHandleVpnMiss Invalid index metadata\r\n");
        } else {
            st.num_free_caches = st.num_free_caches.wrapping_sub(1);
            let c = &mut st.toc_caches[cache as usize];
            c.state = CACHESTATE_CLEAN;
            c.use_count = 1;
            c.page = index_page_no;
            st.toc_array[index_page_no as usize].cache_num = cache;
        }
    }
    let _ = &mut page;
    let buffer = &st.toc_caches[cache as usize].buffer;
    let off = (btoc_entry % entries) as usize * 4;
    if off + 4 <= buffer.len() {
        i32::from_le_bytes([buffer[off], buffer[off + 1], buffer[off + 2], buffer[off + 3]])
            as u32 as i32
    } else {
        -2
    }
}

fn gc_choose_block(st: &mut YaftlState, is_index: bool, filter: u8) {
    let mut block = if is_index {
        st.gc.index.victim
    } else {
        st.gc.data.victim
    };
    let status_panic_msg = |st: &YaftlState, status: u8| {
        if filter == BLOCKSTATUS_ALLOCATED
            && status != BLOCKSTATUS_CURRENT
            && status != BLOCKSTATUS_GC
        {
            util::system_panic("YAFTL: gcChooseBlock chose a block which doesn't match the filter\r\n");
        } else if filter == BLOCKSTATUS_I_ALLOCATED
            && status != BLOCKSTATUS_I_CURRENT
            && status != BLOCKSTATUS_I_GC
        {
            util::system_panic(
                "YAFTL: gcChooseBlock chose an index block which doesn't match the filter\r\n",
            );
        }
        let _ = st;
    };
    if block != 0xFFFF_FFFF {
        let status = st.block_array[block as usize].status;
        if status == BLOCKSTATUS_I_GC {
            allocate_new_block(st, false);
        }
        let status = st.block_array[block as usize].status;
        if status == BLOCKSTATUS_GC {
            allocate_new_block(st, true);
        }
    }
    let (head, tail) = if is_index {
        (st.gc.index.list.head, st.gc.index.list.tail)
    } else {
        (st.gc.data.list.head, st.gc.data.list.tail)
    };
    if head != tail {
        if block != 0xFFFF_FFFF {
            let list = if is_index {
                &mut st.gc.index.list
            } else {
                &mut st.gc.data.list
            };
            gc_list_push_back(list, block);
        }
        block = {
            let list = if is_index {
                &mut st.gc.index.list
            } else {
                &mut st.gc.data.list
            };
            gc_list_pop_front(list)
        };
        if is_index {
            st.gc.index.victim = block;
        } else {
            st.gc.data.victim = block;
        }
    }
    if block != 0xFFFF_FFFF {
        let b = st.block_array[block as usize];
        let status = b.status;
        let total_valid = (b.valid_pages_d_no as u32) + (b.valid_pages_i_no as u32);
        let ec = b.erase_count;
        if is_index {
            st.gc.index.chosen_block = block;
            st.gc.index.total_valid_pages = total_valid;
            st.gc.index.erase_count = ec;
            st.gc.index.victim = 0xFFFF_FFFF;
        } else {
            st.gc.data.chosen_block = block;
            st.gc.data.total_valid_pages = total_valid;
            st.gc.data.erase_count = ec;
            st.gc.data.victim = 0xFFFF_FFFF;
        }
        if status != filter {
            status_panic_msg(st, status);
        }
        return;
    }
    let mut best: u32 = 0xFFFF_FFFF;
    let mut best_valid: u32 = 0xFFFF_FFFF;
    let mut best_erases: u32 = 0xFFFF_FFFF;
    let n = st.num_blocks();
    for i in 0..n {
        let blk = st.block_array[i as usize];
        let valid = (blk.valid_pages_d_no as u32) + (blk.valid_pages_i_no as u32);
        if blk.status == filter
            && (valid < best_valid || (valid == best_valid && blk.erase_count < best_erases))
        {
            best = i;
            best_valid = valid;
            best_erases = blk.erase_count;
        }
    }
    if best == 0xFFFF_FFFF || best_valid == 0xFFFF_FFFF || best_erases == 0xFFFF_FFFF {
        util::system_panic("YAFTL: gcChooseBlock couldn't find a block\r\n");
    }
    if is_index {
        st.gc.index.chosen_block = best;
        st.gc.index.total_valid_pages = best_valid;
        st.gc.index.erase_count = best_erases;
    } else {
        st.gc.data.chosen_block = best;
        st.gc.data.total_valid_pages = best_valid;
        st.gc.data.erase_count = best_erases;
    }
}

fn gc_sanity_check_valid(st: &mut YaftlState, is_index: bool) {
    let chosen = if is_index {
        st.gc.index.chosen_block
    } else {
        st.gc.data.chosen_block
    };
    let (ino, dno) = {
        let blk = &st.block_array[chosen as usize];
        (blk.valid_pages_i_no as u32, blk.valid_pages_d_no as u32)
    };
    if ino + dno > 0 {
        util::buffer_printf(&format!(
            "YAFTL: something could be wrong with GC, because we have {} valid index and {} valid data\r\n",
            ino, dno
        ));
        let uecc = if is_index {
            st.gc.index.u_ecc
        } else {
            st.gc.data.u_ecc
        };
        if uecc < ino + dno {
            util::system_panic("YAFTL: non-zero validity counter\r\n");
        } else {
            util::buffer_printf("YAFTL: uECCs caused it. fixing up counters\r\n");
            let blk = &mut st.block_array[chosen as usize];
            blk.valid_pages_i_no = 0;
            blk.valid_pages_d_no = 0;
        }
    }
}

fn setup_data_spares(st: &mut YaftlState, spares: &mut [SpareData]) {
    if st.last_written_block != st.latest_index_blk.block_num {
        st.last_written_block = st.latest_index_blk.block_num;
        st.max_index_usn = st.max_index_usn.wrapping_add(1);
    }
    for sp in spares.iter_mut() {
        sp.usn = st.max_index_usn;
        sp.type_ = (sp.type_ & PAGETYPE_MAGIC) | PAGETYPE_LBN;
    }
}

fn sub_80606960(st: &mut YaftlState, lpn: u32, vpn: u32) {
    let pps = st.pages_per_sublk();
    for i in 0..st.unkac_2 as usize {
        if st.unkb4_buffer.get(i).copied().unwrap_or(-1) == (lpn / pps) as i32 {
            if let Some(buf) = st.unkb8_buffer.get_mut(i) {
                let idx = (lpn % pps) as usize;
                if idx < buf.len() {
                    buf[idx] = vpn;
                }
            }
        }
    }
}

fn gc_write_data_pages(st: &mut YaftlState, scrub: u8) -> u32 {
    let mut num_pages = st.gc.data.cur_zone_size;
    let mut page: u32 = 0;
    let user_pages = st.pages_per_sublk() - st.toc_pages_per_block as u32;
    let bpp = st.bytes_per_page();
    let mut spares = core::mem::take(&mut st.gc.data.spare_array);
    let page_buf = st.gc.data.page_buffer2.clone();
    let mut zone = core::mem::take(&mut st.gc.data.zone);
    let mut ret: u32 = 0;
    'outer: while num_pages != 0 {
        if st.latest_user_blk.used_pages < user_pages {
            let pages_to_write = num_pages.min(user_pages - st.latest_user_blk.used_pages);
            let start_page = page as usize;
            let pt = pages_to_write as usize;
            setup_data_spares(st, &mut spares[start_page..start_page + pt]);
            let blk = st.latest_user_blk.block_num;
            let used = st.latest_user_blk.used_pages;
            let off = start_page * bpp;
            let end = off + pt * bpp;
            let buf_slice = if end <= page_buf.len() {
                page_buf[off..end].to_vec()
            } else {
                vec![0u8; pt * bpp]
            };
            let spare_slice = spares[start_page..start_page + pt].to_vec();
            if write_multi_pages(st, blk, used, pt, &buf_slice, &spare_slice, 1) != 0 {
                let chosen = st.gc.data.chosen_block;
                gc_list_push_back(&mut st.gc.data.list, chosen);
                gc_list_push_back(&mut st.gc.data.list, blk);
                allocate_new_block(st, true);
                ret = ERROR_ARG;
                break 'outer;
            }
            for i in 0..pt {
                let offset_in_blk = st.latest_user_blk.used_pages + i as u32;
                if (offset_in_blk as usize) < st.latest_user_blk.toc_buffer.len() {
                    st.latest_user_blk.toc_buffer[offset_in_blk as usize] =
                        spares[start_page + i].lpn;
                }
                let pps = st.pages_per_sublk();
                let old_vpn = *zone.get(start_page + i).unwrap_or(&0);
                sub_80606960(st, blk * pps + offset_in_blk, old_vpn);
                if start_page + i < zone.len() {
                    zone[start_page + i] = blk * pps + offset_in_blk;
                }
            }
            st.latest_user_blk.used_pages += pages_to_write;
            page += pages_to_write;
            num_pages -= pages_to_write;
            if num_pages == 0 {
                break;
            }
        }
        if st.latest_user_blk.used_pages >= user_pages {
            let _ = close_latest_block(st, true);
            allocate_new_block(st, true);
        }
    }
    if ret == 0 {
        let cur_zone_size = st.gc.data.cur_zone_size;
        let entries = st.toc_entries_per_page as u32;
        let pps = st.pages_per_sublk();
        for i in 0..cur_zone_size as usize {
            let lpn = spares[i].lpn;
            let vpn = zone[i];
            l2v_update(lpn, 1, vpn);
            let index_page_no = lpn / entries;
            let toc_entry = (lpn % entries) as usize;
            let (toc_index_page, mut cache) = {
                let t = st.toc_array[index_page_no as usize];
                (t.index_page, t.cache_num)
            };
            if toc_index_page == 0xFFFF_FFFF && cache == 0xFFFF {
                util::system_panic("YAFTL: gcWriteDataPages failed to find TOC\r\n");
            }
            if cache == 0xFFFF {
                let mut c = find_free_toc_cache(st);
                if c == 0xFFFF {
                    c = clear_entry_in_cache(st, 0xFFFF);
                }
                if c == 0xFFFF {
                    util::system_panic("YAFTL: failed to find a TOC cache\r\n");
                }
                cache = c as u16;
                let mut buf = core::mem::take(&mut st.toc_caches[cache as usize].buffer);
                if buf.len() < bpp {
                    buf.resize(bpp, 0);
                }
                let mut spare = st.gc_spare_buffer;
                let status = read_page(
                    st,
                    toc_index_page,
                    &mut buf,
                    Some(&mut spare),
                    0,
                    1,
                    scrub as u32,
                );
                st.gc_spare_buffer = spare;
                st.toc_caches[cache as usize].buffer = buf;
                if status != 0 {
                    if st.field_78 {
                        write_index_toc(st);
                        st.field_78 = false;
                    }
                    util::system_panic("YAFTL: uecc toc page\r\n");
                }
                st.num_free_caches = st.num_free_caches.wrapping_sub(1);
                st.toc_caches[cache as usize].use_count = 0;
            }
            let off = toc_entry * 4;
            let old_vpn = {
                let buf = &st.toc_caches[cache as usize].buffer;
                if off + 4 <= buf.len() {
                    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
                } else {
                    0xFFFF_FFFF
                }
            };
            if old_vpn != 0xFFFF_FFFF {
                let blk = (old_vpn / pps) as usize;
                if st.block_array[blk].valid_pages_d_no == 0 {
                    if st.field_78 {
                        write_index_toc(st);
                        st.field_78 = false;
                    }
                    util::system_panic("YAFTL: gcWriteDataPages tried to move a page from a block with no valid data pages\r\n");
                }
                let b = &mut st.block_array[blk];
                b.valid_pages_d_no = b.valid_pages_d_no.wrapping_sub(1);
                st.block_stats.num_valid_d_pages =
                    st.block_stats.num_valid_d_pages.wrapping_sub(1);
                st.stats.data_pages = st.stats.data_pages.wrapping_sub(1);
            }
            {
                let buf = &mut st.toc_caches[cache as usize].buffer;
                if off + 4 > buf.len() {
                    buf.resize(off + 4, 0xFF);
                }
                buf[off..off + 4].copy_from_slice(&vpn.to_le_bytes());
            }
            let new_blk = (vpn / pps) as usize;
            if let Some(b) = st.block_array.get_mut(new_blk) {
                b.valid_pages_d_no = b.valid_pages_d_no.wrapping_add(1);
            }
            st.block_stats.num_valid_d_pages =
                st.block_stats.num_valid_d_pages.wrapping_add(1);
            st.stats.data_pages = st.stats.data_pages.wrapping_add(1);
            st.toc_caches[cache as usize].page = index_page_no;
            st.toc_array[index_page_no as usize].cache_num = cache;
            let ip = st.toc_array[index_page_no as usize].index_page;
            if ip != 0xFFFF_FFFF {
                let b = (ip / pps) as usize;
                if let Some(blk) = st.block_array.get_mut(b) {
                    blk.valid_pages_i_no = blk.valid_pages_i_no.wrapping_sub(1);
                }
                st.block_stats.num_valid_i_pages =
                    st.block_stats.num_valid_i_pages.wrapping_sub(1);
                st.stats.index_pages = st.stats.index_pages.wrapping_sub(1);
                st.toc_array[index_page_no as usize].index_page = 0xFFFF_FFFF;
            }
            let c = &mut st.toc_caches[cache as usize];
            c.state = CACHESTATE_DIRTY;
            c.use_count = c.use_count.wrapping_add(1);
        }
    }
    st.gc.data.spare_array = spares;
    st.gc.data.zone = zone;
    // page_buffer2 is only read here; preserve its existing contents.
    ret
}

fn gc_free_data_pages(st: &mut YaftlState, num_pages: i32, scrub: u8) -> i32 {
    loop {
        let state = st.gc.data.state;
        if state == 0 {
            while st.block_stats.num_i_available <= 1 {
                gc_free_index_pages(st, 0xFFFF_FFFF, scrub);
            }
            st.stats.field_20 = st.stats.field_20.wrapping_add(1);
            gc_choose_block(st, false, BLOCKSTATUS_ALLOCATED);
            if st.gc.data.total_valid_pages != 0 {
                st.gc.data.btoc_idx = 0;
                st.gc.data.num_invalidated_pages = 0;
                let max = st.total_pages;
                gc_populate_btoc(st, false, scrub, max);
                let chosen = st.gc.data.chosen_block;
                st.block_array[chosen as usize].status = BLOCKSTATUS_CURRENT;
                st.gc.data.u_ecc = 0;
                st.gc.data.state = 1;
                return 0;
            } else {
                st.stats.field_30 = st.stats.field_30.wrapping_add(1);
                st.gc.data.state = 2;
            }
        } else if state == 1 {
            let chosen_block = st.gc.data.chosen_block;
            if st.block_array[chosen_block as usize].valid_pages_i_no != 0 {
                util::system_panic("YAFTL: gcFreeDataPages chose a block with no valid index pages\r\n");
            }
            if st.block_array[chosen_block as usize].valid_pages_d_no == 0 {
                st.gc.data.state = 2;
                continue;
            }
            let mut gc_page_num = st.gc_pages;
            if num_pages > 0 {
                let mut invalid_pages = st.pages_per_sublk()
                    - st.toc_pages_per_block as u32
                    - st.gc.data.total_valid_pages;
                if invalid_pages == 0 {
                    invalid_pages = 1;
                }
                gc_page_num = st.pages_per_sublk() * num_pages as u32 / invalid_pages;
            }
            st.gc.data.cur_zone_size = 0;
            gc_reset_read_cache(&mut st.gc.data.read_c);
            let mut continue_after_while = true;
            let pps = st.pages_per_sublk();
            let data_pages = st.gc.data.data_pages_per_sublk;
            let total_valid = st.gc.data.total_valid_pages;
            while st.gc.data.cur_zone_size < gc_page_num
                && st.gc.data.btoc_idx < data_pages
                && st.gc.data.num_invalidated_pages < total_valid
            {
                let btoc_idx = st.gc.data.btoc_idx as usize;
                let btoc_entry = *st.gc.data.btoc.get(btoc_idx).unwrap_or(&0xFFFF_FFFF);
                if btoc_entry != 0xFFFF_FFFF {
                    if st.gc.data.read_c.span == 0 || st.gc.data.read_c.page_index != btoc_entry {
                        st.gc.data.read_c.page_index = btoc_entry;
                        l2v_search(&mut st.gc.data.read_c);
                        if st.gc.data.read_c.span == 0 {
                            util::system_panic("YAFTL: gcFreeDataPages has called L2V_Search but span is still 0\r\n");
                        }
                        let mut vpn = st.gc.data.read_c.vpn;
                        st.gc.data.read_c.page_index =
                            st.gc.data.read_c.page_index.wrapping_add(1);
                        st.gc.data.read_c.span = st.gc.data.read_c.span.wrapping_sub(1);
                        if l2v_vpn_is_normal(vpn) {
                            st.gc.data.read_c.vpn = st.gc.data.read_c.vpn.wrapping_add(1);
                        } else if vpn == L2V_VPN_MISS {
                            let ret = gc_handle_vpn_miss(st, scrub);
                            if ret >= 0 {
                                vpn = ret as u32;
                            } else {
                                if ret == -1 {
                                    continue_after_while = false;
                                }
                                break;
                            }
                        } else if vpn != L2V_VPN_SPECIAL {
                            util::system_panic("YAFTL: gcFreeDataPages doesn't know what vpn is\r\n");
                        }
                        if vpn != L2V_VPN_SPECIAL {
                            let our_page = st.gc.data.chosen_block * pps + st.gc.data.btoc_idx;
                            if vpn == our_page {
                                let z = st.gc.data.cur_zone_size as usize;
                                if z < st.gc.data.zone.len() {
                                    st.gc.data.zone[z] = vpn;
                                }
                                st.gc.data.cur_zone_size += 1;
                                st.gc.data.num_invalidated_pages =
                                    st.gc.data.num_invalidated_pages.wrapping_add(1);
                            }
                        }
                    }
                }
                if st.gc_pages
                    - (st.latest_user_blk.used_pages % st.geometry.total_banks_ftl.max(1) as u32)
                    <= st.gc.data.cur_zone_size
                {
                    let cb = st.gc.data.chosen_block;
                    if (st.block_array[cb as usize].valid_pages_d_no as u32)
                        < st.gc.data.cur_zone_size
                    {
                        util::system_panic("YAFTL: gcFreeDataPages tried to free more pages than it should\r\n");
                    }
                    if gc_read_zone_data(st, false, scrub) == 0 {
                        if gc_write_data_pages(st, scrub) == 0 {
                            st.gc.data.cur_zone_size = 0;
                        } else {
                            st.gc.data.state = 4;
                            continue_after_while = false;
                            break;
                        }
                    } else {
                        if st.gc.data.state == 1 {
                            st.gc.data.state = 0;
                        }
                        continue_after_while = false;
                        break;
                    }
                }
                st.gc.data.btoc_idx = st.gc.data.btoc_idx.wrapping_add(1);
            }
            if !continue_after_while {
                break;
            }
            if st.gc.data.cur_zone_size > 0 {
                let cb = st.gc.data.chosen_block;
                if (st.block_array[cb as usize].valid_pages_d_no as u32)
                    < st.gc.data.cur_zone_size
                {
                    util::system_panic("YAFTL: gcFreeDataPages had pages left in the zone, but there aren't valid pages at all\r\n");
                }
                if gc_read_zone_data(st, false, scrub) == 0 {
                    if gc_write_data_pages(st, scrub) == 0 {
                        if st.gc.data.data_pages_per_sublk <= st.gc.data.btoc_idx {
                            gc_sanity_check_valid(st, false);
                        }
                        return 0;
                    } else {
                        st.gc.data.state = 4;
                    }
                } else if st.gc.data.state == 1 {
                    st.gc.data.state = 0;
                }
            }
        } else if state == 2 {
            let chosen_block = st.gc.data.chosen_block;
            gc_sanity_check_valid(st, false);
            {
                let b = &mut st.block_array[chosen_block as usize];
                b.unkn5 = 2;
                b.read_count = 0;
                b.valid_pages_i_no = 0;
                b.valid_pages_d_no = 0;
                b.status = BLOCKSTATUS_FREE;
            }
            st.block_stats.num_free = st.block_stats.num_free.wrapping_add(1);
            st.block_stats.num_available = st.block_stats.num_available.wrapping_add(1);
            st.block_stats.num_allocated = st.block_stats.num_allocated.wrapping_sub(1);
            st.stats.free_blocks = st.stats.free_blocks.wrapping_add(1);
            st.gc.data.state = 0;
            if st.gc.data.list.head == st.gc.data.list.tail {
                return 0;
            }
        } else if state == 3 {
            while st.gc.index.list.head != st.gc.index.list.tail {
                gc_free_index_pages(st, 0xFFFF_FFFF, scrub);
            }
            st.gc.data.state = 0;
        } else if state == 4 {
            st.gc.data.state = 0;
        } else {
            return 0;
        }
    }
    // unreachable in normal flow but keep a value
    0
}

fn setup_index_spares(st: &mut YaftlState, spares: &mut [SpareData]) {
    if st.last_written_block != st.latest_index_blk.block_num {
        st.last_written_block = st.latest_index_blk.block_num;
        st.max_index_usn = st.max_index_usn.wrapping_add(1);
    }
    for sp in spares.iter_mut() {
        sp.usn = st.max_index_usn;
        sp.type_ = PAGETYPE_INDEX;
    }
}

fn gc_write_index_pages(st: &mut YaftlState, scrub: u8) -> u32 {
    let _ = scrub;
    let mut spares = core::mem::take(&mut st.gc.index.spare_array);
    let page_buf = st.gc.index.page_buffer2.clone();
    let mut left_to_write = st.gc.index.cur_zone_size;
    let mut page_offset: u32 = 0;
    let pps = st.pages_per_sublk();
    let toc_pages = st.toc_pages_per_block as u32;
    let bpp = st.bytes_per_page();
    let mut ret: u32 = 0;
    while left_to_write > 0 {
        let usable_pages = pps - toc_pages;
        let block = st.latest_index_blk.block_num;
        if st.latest_index_blk.used_pages < usable_pages {
            let to_write = left_to_write.min(usable_pages - st.latest_index_blk.used_pages);
            let po = page_offset as usize;
            let tw = to_write as usize;
            setup_index_spares(st, &mut spares[po..po + tw]);
            let off = po * bpp;
            let end = off + tw * bpp;
            let buf = if end <= page_buf.len() {
                page_buf[off..end].to_vec()
            } else {
                vec![0u8; tw * bpp]
            };
            let spare_slice = spares[po..po + tw].to_vec();
            if write_multi_pages(
                st,
                block,
                st.latest_index_blk.used_pages,
                tw,
                &buf,
                &spare_slice,
                0,
            ) != 0
            {
                let chosen = st.gc.index.chosen_block;
                gc_list_push_back(&mut st.gc.index.list, chosen);
                gc_list_push_back(&mut st.gc.index.list, block);
                allocate_new_block(st, false);
                ret = EIO;
                break;
            }
            for i in 0..tw {
                let page_in_blk = st.latest_index_blk.used_pages + i as u32;
                if (page_in_blk as usize) < st.latest_index_blk.toc_buffer.len() {
                    st.latest_index_blk.toc_buffer[page_in_blk as usize] = spares[po + i].lpn;
                }
                let lpn = spares[po + i].lpn as usize;
                if lpn < st.toc_array.len() {
                    st.toc_array[lpn].index_page = block * pps + page_in_blk;
                }
            }
            {
                let b = &mut st.block_array[block as usize];
                b.valid_pages_i_no = b.valid_pages_i_no.wrapping_add(to_write as u16);
            }
            st.block_stats.num_valid_i_pages =
                st.block_stats.num_valid_i_pages.wrapping_add(to_write);
            st.stats.index_pages = st.stats.index_pages.wrapping_add(to_write as u64);
            st.latest_index_blk.used_pages += to_write;
            page_offset += to_write;
            left_to_write -= to_write;
            if left_to_write == 0 {
                break;
            }
            if st.latest_index_blk.used_pages + to_write < usable_pages {
                continue;
            }
        }
        let _ = close_latest_block(st, false);
        allocate_new_block(st, false);
        if st.latest_index_blk.used_pages != 0 {
            util::system_panic("YAFTL: gcWriteIndexPages got a non-empty block\r\n");
        }
    }
    st.gc.index.spare_array = spares;
    ret
}

pub fn gc_init(st: &mut YaftlState) -> u32 {
    let mut i = st.geometry.total_banks_ftl as u32;
    if i == 0 {
        i = 1;
    }
    while i <= 0xF {
        i <<= 1;
    }
    gc_reset_read_cache(&mut st.gc.data.read_c);
    gc_reset_read_cache(&mut st.gc.index.read_c);
    st.gc_pages = i;
    st.gc.data.state = 0;
    st.gc.data.victim = 0xFFFF_FFFF;
    st.gc.index.victim = 0xFFFF_FFFF;
    let bpp = st.bytes_per_page();
    let toc_words = st.toc_pages_per_block as usize * bpp / 4;
    let gc_pages = st.gc_pages as usize;
    st.gc.data.btoc = vec![0xFFFF_FFFF; toc_words];
    st.gc.data.page_buffer1 = vec![0; bpp];
    st.gc.index.btoc = vec![0xFFFF_FFFF; toc_words];
    st.gc.index.page_buffer1 = vec![0; bpp];
    st.gc_spare_buffer = SpareData::default();
    st.gc.data.page_buffer2 = vec![0; gc_pages * bpp];
    st.gc.index.page_buffer2 = vec![0; gc_pages * bpp];
    st.gc.data.spare_array = vec![SpareData::default(); gc_pages];
    st.gc.index.spare_array = vec![SpareData::default(); gc_pages];
    st.gc.data.zone = vec![0; gc_pages];
    st.gc.index.zone = vec![0; gc_pages];
    if st.gc.data.btoc.is_empty()
        || st.gc.data.page_buffer1.is_empty()
        || st.gc.data.zone.is_empty()
    {
        ENOMEM
    } else {
        SUCCESS
    }
}

pub fn gc_reset_read_cache(read_c: &mut GCReadC) {
    read_c.field_14 = 0xFFFF_FFFF;
    read_c.span = 0;
}

pub fn gc_list_push_back(list: &mut GCList, block: u32) {
    let mut curr = list.head;
    while curr != list.tail {
        if list.block[curr as usize] == block {
            return;
        }
        curr += 1;
        if curr > GCLIST_MAX as u32 {
            curr = 0;
        }
    }
    list.block[list.tail as usize] = block;
    list.tail += 1;
    if list.tail > GCLIST_MAX as u32 {
        list.tail = 0;
    }
    if list.tail == list.head {
        util::system_panic("YAFTL: gcListPushBack -- list is full\r\n");
    }
}

pub fn gc_free_block(st: &mut YaftlState, block: u32, scrub: u8) {
    let chosen_block = st.gc.data.chosen_block;
    let mut curr_block = block;
    if st.gc.data.state != 0
        && chosen_block != 0xFFFF_FFFF
        && st.block_array[chosen_block as usize].status == BLOCKSTATUS_CURRENT
    {
        st.block_array[chosen_block as usize].status = BLOCKSTATUS_ALLOCATED;
    }
    st.gc.data.state = 0;
    loop {
        st.gc.data.victim = curr_block;
        while gc_free_data_pages(st, 0, scrub) == 0 {
            if st.gc.data.state == 0 {
                if st.gc.data.list.head == st.gc.data.list.tail {
                    return;
                }
                curr_block = {
                    let list = &mut st.gc.data.list;
                    gc_list_pop_front(list)
                };
            }
        }
    }
}

pub fn gc_prepare_to_write(st: &mut YaftlState, num_pages: u32) {
    let usable = st.pages_per_sublk() - st.toc_pages_per_block as u32;
    let num_blocks = num_pages / usable.max(1);
    st.gc.data.victim = 0xFFFF_FFFF;
    while st.block_stats.num_available <= num_blocks + 5 {
        if st.block_stats.num_i_available <= 1 {
            gc_free_index_pages(st, 0xFFFF_FFFF, 1);
        }
        gc_free_block(st, 0xFFFF_FFFF, 1);
    }
    if st.block_stats.num_available <= num_blocks + 10 || st.gc.data.state != 0 {
        gc_free_data_pages(st, num_pages as i32, 1);
    }
}

pub fn gc_free_index_pages(st: &mut YaftlState, victim: u32, scrub: u8) {
    st.gc.index.victim = victim;
    st.stats.free_index_ops = st.stats.free_index_ops.wrapping_add(1);
    let pps = st.pages_per_sublk();
    let bpp = st.bytes_per_page();
    loop {
        let mut failure = false;
        gc_choose_block(st, true, BLOCKSTATUS_I_ALLOCATED);
        let block = st.gc.index.chosen_block;
        if st.gc.index.total_valid_pages == 0 {
            st.stats.field_38 = st.stats.field_38.wrapping_add(1);
        } else {
            let max = st.toc_array_length as u32;
            gc_populate_btoc(st, true, scrub, max);
            st.gc.index.num_invalidated_pages = 0;
            st.gc.index.cur_zone_size = 0;
            st.gc.index.u_ecc = 0;
            st.block_array[block as usize].status = 0x80;
            let data_pages = st.gc.index.data_pages_per_sublk;
            let total_valid = st.gc.index.total_valid_pages;
            for i in 0..data_pages {
                if st.gc.index.num_invalidated_pages >= total_valid {
                    break;
                }
                let btoc_entry = *st.gc.index.btoc.get(i as usize).unwrap_or(&0xFFFF_FFFF);
                if btoc_entry == 0xFFFF_FFFF {
                    continue;
                }
                let btoc_idx = btoc_entry as usize;
                if btoc_idx >= st.toc_array.len() {
                    continue;
                }
                let (toc_index_page, toc_cache_num) = {
                    let t = st.toc_array[btoc_idx];
                    (t.index_page, t.cache_num)
                };
                if (toc_index_page == 0xFFFF_FFFF && toc_cache_num == 0xFFFF)
                    || (toc_index_page != 0x0FFF_FFFF
                        && toc_index_page != block * pps + i)
                {
                    continue;
                }
                if toc_cache_num != 0xFFFF {
                    let cache = &mut st.toc_caches[toc_cache_num as usize];
                    if cache.state == CACHESTATE_CLEAN {
                        cache.state = CACHESTATE_DIRTY;
                        if st.toc_array[btoc_idx].index_page == block * pps + i {
                            if st.block_array[block as usize].valid_pages_i_no == 0 {
                                util::system_panic("YAFTL: gcFreeIndexPages tried to invalidate in block with no valid pages\r\n");
                            }
                            let b = &mut st.block_array[block as usize];
                            b.valid_pages_i_no = b.valid_pages_i_no.wrapping_sub(1);
                            st.block_stats.num_valid_i_pages =
                                st.block_stats.num_valid_i_pages.wrapping_sub(1);
                            st.stats.index_pages = st.stats.index_pages.wrapping_sub(1);
                            st.gc.index.num_invalidated_pages =
                                st.gc.index.num_invalidated_pages.wrapping_add(1);
                            st.toc_array[btoc_idx].index_page = 0xFFFF_FFFF;
                        }
                    }
                    continue;
                }
                if toc_index_page == 0xFFFF_FFFF {
                    util::system_panic("YAFTL: gcFreeIndexPages found a TOC which is not cached nor available\r\n");
                }
                if toc_index_page != block * pps + i {
                    util::system_panic("YAFTL: gcFreeIndexPages can't be here\r\n");
                }
                let mut c = find_free_toc_cache(st);
                if c == 0xFFFF {
                    c = 0xFFFF; // distinguish from YAFTL_findFreeTOCCache result below
                }
                if c != 0xFFFF {
                    st.toc_array[btoc_idx].cache_num = c as u16;
                    let cache_idx = c as usize;
                    let mut buf = core::mem::take(&mut st.toc_caches[cache_idx].buffer);
                    if buf.len() < bpp {
                        buf.resize(bpp, 0);
                    }
                    let mut sp = st.spare_buffer18;
                    let rr = read_page(
                        st,
                        block * pps + i,
                        &mut buf,
                        Some(&mut sp),
                        0,
                        1,
                        scrub as u32,
                    );
                    st.spare_buffer18 = sp;
                    st.toc_caches[cache_idx].buffer = buf;
                    if rr != 0 {
                        failure = true;
                        break;
                    }
                    let c_entry = &mut st.toc_caches[cache_idx];
                    c_entry.state = CACHESTATE_DIRTY;
                    c_entry.page = btoc_entry;
                    st.toc_array[btoc_idx].index_page = 0xFFFF_FFFF;
                    if st.block_array[block as usize].valid_pages_i_no == 0 {
                        util::system_panic("YAFTL: gcFreeIndexPages tried to invalidate an index in block with no valid indexes\r\n");
                    }
                    let b = &mut st.block_array[block as usize];
                    b.valid_pages_i_no = b.valid_pages_i_no.wrapping_sub(1);
                    st.block_stats.num_valid_i_pages =
                        st.block_stats.num_valid_i_pages.wrapping_sub(1);
                    st.stats.index_pages = st.stats.index_pages.wrapping_sub(1);
                    st.gc.index.num_invalidated_pages =
                        st.gc.index.num_invalidated_pages.wrapping_add(1);
                    continue;
                }
                // No free cache: free manually.
                if (st.block_array[block as usize].valid_pages_i_no as u32)
                    < st.gc.index.cur_zone_size
                {
                    util::system_panic("YAFTL: gcFreeIndexPages can't invalidate more pages than available\r\n");
                }
                if st.gc_pages
                    - (st.latest_index_blk.used_pages
                        % st.geometry.total_banks_ftl.max(1) as u32)
                    <= st.gc.index.cur_zone_size
                {
                    if gc_read_zone_data(st, true, scrub) != 0
                        || gc_write_index_pages(st, scrub) != 0
                    {
                        failure = true;
                        break;
                    }
                    let cz = st.gc.index.cur_zone_size;
                    let b = &mut st.block_array[block as usize];
                    b.valid_pages_i_no = b.valid_pages_i_no.wrapping_sub(cz as u16);
                    st.block_stats.num_valid_i_pages =
                        st.block_stats.num_valid_i_pages.wrapping_sub(cz);
                    st.stats.index_pages = st.stats.index_pages.wrapping_sub(cz as u64);
                    st.gc.index.num_invalidated_pages += cz;
                    st.gc.index.cur_zone_size = 0;
                }
                let z = st.gc.index.cur_zone_size as usize;
                if z < st.gc.index.zone.len() {
                    st.gc.index.zone[z] = block * pps + i;
                }
                st.gc.index.cur_zone_size += 1;
            }
        }
        if !failure {
            let has_pages = st.gc.index.cur_zone_size != 0
                && st.gc.index.total_valid_pages != 0;
            if has_pages {
                if gc_read_zone_data(st, true, scrub) != 0
                    || gc_write_index_pages(st, scrub) != 0
                {
                    continue;
                }
                let cz = st.gc.index.cur_zone_size;
                st.block_stats.num_valid_i_pages =
                    st.block_stats.num_valid_i_pages.wrapping_sub(cz);
                let b = &mut st.block_array[block as usize];
                b.valid_pages_i_no = b.valid_pages_i_no.wrapping_sub(cz as u16);
                st.stats.index_pages = st.stats.index_pages.wrapping_sub(cz as u64);
                st.gc.index.num_invalidated_pages += cz;
            }
            gc_sanity_check_valid(st, true);
            {
                let b = &mut st.block_array[block as usize];
                b.unkn5 = 4;
                b.read_count = 0;
                b.valid_pages_i_no = 0;
                b.valid_pages_d_no = 0;
                b.status = BLOCKSTATUS_FREE;
            }
            st.block_stats.num_free = st.block_stats.num_free.wrapping_add(1);
            st.block_stats.num_i_available = st.block_stats.num_i_available.wrapping_add(1);
            st.block_stats.num_i_allocated = st.block_stats.num_i_allocated.wrapping_sub(1);
            st.stats.free_blocks = st.stats.free_blocks.wrapping_add(1);
            if st.gc.index.list.head == st.gc.index.list.tail {
                return;
            }
        }
    }
}

pub fn gc_prepare_to_flush(st: &mut YaftlState) {
    while st.num_i_blocks < st.block_stats.num_i_allocated + 2 {
        gc_free_index_pages(st, 0xFFFF_FFFF, 1);
    }
    for i in 0..st.num_toc_caches {
        clear_entry_in_cache(st, i as u16);
    }
}
