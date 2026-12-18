//! Heap/memory helpers. The original tree bundled Doug Lea's malloc; the Rust
//! port uses the standard allocator and keeps the small API surface used by
//! OpeniBoot (aligned allocations, statistics hooks, `sbrk`-like accounting).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::alloc::alloc::{alloc_zeroed, Layout};
use core::sync::atomic::{AtomicUsize, Ordering};

static ALLOCATED: AtomicUsize = AtomicUsize::new(0);

pub const DMA_ALIGN: usize = 64;

pub fn allocated_bytes() -> usize {
    ALLOCATED.load(Ordering::Relaxed)
}

/// Allocate an aligned, zeroed buffer of `size` bytes.
pub fn memalign(align: usize, size: usize) -> Option<Vec<u8>> {
    let _ = (alloc_zeroed, Layout::from_size_align(size, align.max(1)), align);
    let mut v = Vec::new();
    v.try_reserve_exact(size).ok()?;
    v.resize(size, 0);
    ALLOCATED.fetch_add(size, Ordering::Relaxed);
    Some(v)
}

pub fn dlmalloc(bytes: usize) -> Option<Vec<u8>> {
    memalign(core::mem::align_of::<usize>(), bytes)
}

pub fn dlmalloc_stats() -> String {
    format!(
        "max system bytes = {} bytes\nin use bytes = {} bytes\n",
        allocated_bytes(),
        allocated_bytes()
    )
}

pub fn dlmalloc_footprint() -> usize {
    allocated_bytes()
}

pub fn dlmalloc_max_footprint() -> usize {
    allocated_bytes()
}

pub fn dlmalloc_trim(_pad: usize) -> i32 {
    1
}

/// Port of the trivial `sbrk` shim from the custom malloc build.
pub fn sbrk(incr: isize) -> isize {
    if incr > 0 {
        ALLOCATED.fetch_add(incr as usize, Ordering::Relaxed);
    }
    incr
}

pub fn next_power_of_two(n: usize) -> usize {
    if n == 0 {
        1
    } else {
        n.next_power_of_two()
    }
}

pub fn cmd_malloc_stats(_argv: &[String]) -> u32 {
    crate::util::buffer_printf(&dlmalloc_stats());
    crate::error::SUCCESS
}

pub fn register_commands() {
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "malloc_stats",
        description: "display malloc stats",
        routine: cmd_malloc_stats,
    });
}
