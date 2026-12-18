//! YAFTL memory helpers and the offset-based bump allocator (`bufzone`),
//! ported from `ftl-yaftl/yaftl_mem.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::error::{EINVAL, SUCCESS};
use crate::util;

/// Port of `yaftl_alloc`: allocate a zeroed, 64-byte aligned buffer.
pub fn yaftl_alloc(size: usize) -> Vec<u8> {
    let mut v = Vec::new();
    if v.try_reserve_exact(size).is_err() {
        util::system_panic("yaftl_alloc failed\r\n");
    }
    v.resize(size, 0);
    v
}

#[derive(Clone, Debug)]
pub struct BufZone {
    pub buffer: Vec<u8>,
    pub size: usize,
    pub num_allocs: usize,
    pub num_rebases: usize,
    pub paddings_size: usize,
    pub state: u8,
}

impl Default for BufZone {
    fn default() -> Self {
        Self::new()
    }
}

impl BufZone {
    pub fn new() -> Self {
        BufZone {
            buffer: Vec::new(),
            size: 0,
            num_allocs: 0,
            num_rebases: 0,
            paddings_size: 0,
            state: 1,
        }
    }

    /// Port of `bufzone_init`.
    pub fn init(&mut self) {
        *self = BufZone::new();
    }

    /// Port of `bufzone_alloc`. Returns the 64-byte aligned sub-buffer offset.
    pub fn alloc(&mut self, size: usize) -> usize {
        if self.state != 1 {
            util::system_panic("bufzone_alloc: bad state\r\n");
        }
        let old_size_rounded = util::round_up(self.size as u64, 64) as usize;
        self.paddings_size += old_size_rounded - self.size;
        self.size = old_size_rounded + size;
        self.num_allocs += 1;
        old_size_rounded
    }

    /// Port of `bufzone_finished_allocs`.
    pub fn finished_allocs(&mut self) -> u32 {
        if self.state != 1 {
            util::buffer_printf("bufzone_finished_allocs: bad state\r\n");
            return EINVAL;
        }
        self.size = util::round_up(self.size as u64, 64) as usize;
        match crate::memory::dlmalloc(self.size) {
            Some(buff) => self.buffer = buff,
            None => {
                util::buffer_printf("bufzone_finished_alloc: No buffer.\r\n");
                return EINVAL;
            }
        }
        self.state = 2;
        SUCCESS
    }

    /// Port of `bufzone_rebase` (C adds the zone's base address to an offset;
    /// in Rust the offset is returned unchanged and applied at access time).
    pub fn rebase(&mut self, offset: usize) -> usize {
        self.num_rebases += 1;
        offset
    }

    /// Port of `bufzone_finished_rebases`.
    pub fn finished_rebases(&self) -> u32 {
        if self.num_allocs != self.num_rebases {
            util::buffer_printf(
                "WMR_BufZone_FinishedRebases: _zone->numAllocs != _zone->numRebases\r\n",
            );
            return EINVAL;
        }
        SUCCESS
    }

    pub fn slice(&self, offset: usize, len: usize) -> Option<&[u8]> {
        self.buffer.get(offset..offset.checked_add(len)?)
    }

    pub fn slice_mut(&mut self, offset: usize, len: usize) -> Option<&mut [u8]> {
        self.buffer.get_mut(offset..offset.checked_add(len)?)
    }
}

/// C-compatible standalone function aliases (kept for callers/tests porting
/// the original API directly).
pub fn bufzone_init(zone: &mut BufZone) {
    zone.init();
}
pub fn bufzone_alloc(zone: &mut BufZone, size: usize) -> usize {
    zone.alloc(size)
}
pub fn bufzone_finished_allocs(zone: &mut BufZone) -> u32 {
    zone.finished_allocs()
}
pub fn bufzone_rebase(zone: &mut BufZone, offset: usize) -> usize {
    zone.rebase(offset)
}
pub fn bufzone_finished_rebases(zone: &BufZone) -> u32 {
    zone.finished_rebases()
}
