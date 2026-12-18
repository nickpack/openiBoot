//! Bare-metal global allocator.
//!
//! The original tree bundled Doug Lea's malloc with a "hacky sbrk" anchored
//! at the `_end` linker symbol. This module provides the same service as a
//! `GlobalAlloc`: a first-fit free-list heap carved out of the RAM window
//! that follows the loaded image, bounded per SoC so the heap can never grow
//! into the peripheral regions.
//!
//! Block layout: an 8-byte header (`size` covering everything after the
//! header, `next` free-list link), then alignment slack, then the payload.
//! The number of slack bytes sits in the `u32` immediately before the
//! payload so `dealloc` can recover the header without a lookup table.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

extern "C" {
    /// First byte after the loaded image (provided by `targets/openiboot.ld`).
    static __heap_start: u8;
}

#[repr(C)]
struct FreeBlock {
    size: usize,
    next: *mut FreeBlock,
}

const HEADER_SIZE: usize = core::mem::size_of::<FreeBlock>();
/// Space for the slack `u32` kept in front of every payload.
const SLACK_FIELD: usize = 4;
const MIN_PAYLOAD: usize = 32;
const MIN_SPLIT: usize = HEADER_SIZE + SLACK_FIELD + MIN_PAYLOAD;

/// Heap ceiling for the active SoC. Kept below the peripheral windows and
/// the exception/general stacks configured by `arch_arm::entry`.
const fn heap_limit() -> usize {
    match crate::platforms::active_platform() {
        crate::platforms::Platform::S5l8900 | crate::platforms::Platform::S5l8720 => 0x0F00_0000,
        crate::platforms::Platform::S5l8920 | crate::platforms::Platform::A4 => 0x3E80_0000,
    }
}

struct Inner {
    limit: usize,
    bump: usize,
    free: *mut FreeBlock,
}

pub struct OpenIBootAllocator {
    lock: AtomicBool,
    inner: UnsafeCell<Inner>,
}

impl OpenIBootAllocator {
    pub const fn new() -> Self {
        OpenIBootAllocator {
            lock: AtomicBool::new(false),
            inner: UnsafeCell::new(Inner {
                limit: 0,
                bump: 0,
                free: core::ptr::null_mut(),
            }),
        }
    }

    #[inline]
    fn acquire(&self) {
        while self
            .lock
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Acquire)
            .is_err()
        {
            core::hint::spin_loop();
        }
    }

    #[inline]
    fn release(&self) {
        self.lock.store(false, Ordering::Release);
    }

    unsafe fn alloc_locked(&self, layout: Layout) -> *mut u8 {
        let inner = &mut *self.inner.get();
        if inner.bump == 0 {
            let base = &__heap_start as *const u8 as usize;
            let align = layout.align().max(16);
            inner.bump = (base + HEADER_SIZE + align - 1) & !(align - 1);
            inner.limit = heap_limit();
        }

        let size = layout.size().max(MIN_PAYLOAD);
        let align = layout.align().max(16);

        // First-fit through the free list.
        let mut prev = core::ptr::null_mut::<FreeBlock>();
        let mut node = inner.free;
        while !node.is_null() {
            let header_end = node as usize + HEADER_SIZE;
            let payload = (header_end + SLACK_FIELD + align - 1) & !(align - 1);
            let slack = payload - header_end - SLACK_FIELD;
            let needed = SLACK_FIELD + slack + size;
            if (*node).size >= needed {
                if (*node).size >= needed + MIN_SPLIT {
                    // Split: keep the front piece, hand the back piece out.
                    let keep = node;
                    let back = node as usize + HEADER_SIZE + needed;
                    (*keep).size -= needed;
                    let back_block = back as *mut FreeBlock;
                    (*back_block).size = needed;
                    let out = back + HEADER_SIZE + SLACK_FIELD + slack;
                    *(((out - SLACK_FIELD) as *mut u32)) = slack as u32;
                    return out as *mut u8;
                }
                if prev.is_null() {
                    inner.free = (*node).next;
                } else {
                    (*prev).next = (*node).next;
                }
                *(((payload - SLACK_FIELD) as *mut u32)) = slack as u32;
                return payload as *mut u8;
            }
            prev = node;
            node = (*node).next;
        }

        // Bump allocation.
        let header_end = inner.bump;
        let payload = (header_end + SLACK_FIELD + align - 1) & !(align - 1);
        let slack = payload - header_end - SLACK_FIELD;
        let block_end = payload + size;
        if block_end > inner.limit {
            return core::ptr::null_mut();
        }
        let block = inner.bump as *mut FreeBlock;
        (*block).size = SLACK_FIELD + slack + size;
        inner.bump = (block_end + HEADER_SIZE + 15) & !15;
        *(((payload - SLACK_FIELD) as *mut u32)) = slack as u32;
        payload as *mut u8
    }

    unsafe fn dealloc_locked(&self, ptr: *mut u8, layout: Layout) {
        let inner = &mut *self.inner.get();
        let slack = *(((ptr as usize - SLACK_FIELD) as *const u32)) as usize;
        let block = (ptr as usize - SLACK_FIELD - slack - HEADER_SIZE) as *mut FreeBlock;
        (*block).size = SLACK_FIELD + slack + layout.size().max(MIN_PAYLOAD);

        // Insert address-sorted so a neighbour check can coalesce.
        let mut prev = core::ptr::null_mut();
        let mut node = inner.free;
        while !node.is_null() && (node as usize) < (block as usize) {
            prev = node;
            node = (*node).next;
        }
        if (block as usize) + HEADER_SIZE + (*block).size == node as usize {
            (*block).size += HEADER_SIZE + (*node).size;
            (*block).next = (*node).next;
        } else {
            (*block).next = node;
        }
        if prev.is_null() {
            inner.free = block;
        } else if (prev as usize) + HEADER_SIZE + (*prev).size == block as usize {
            (*prev).size += HEADER_SIZE + (*block).size;
            (*prev).next = (*block).next;
        } else {
            (*prev).next = block;
        }
    }
}

unsafe impl Sync for OpenIBootAllocator {}

unsafe impl GlobalAlloc for OpenIBootAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.acquire();
        let ptr = self.alloc_locked(layout);
        self.release();
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        self.acquire();
        self.dealloc_locked(ptr, layout);
        self.release();
    }
}
