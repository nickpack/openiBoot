//! Helpers for storing C `void*`/function pointers in fixed 32-bit fields.
//!
//! The original OpeniBoot assembly layouts (`openiboot.S.h`) assume 32-bit
//! ARM pointers. Keeping the C-compatible struct fields 32 bits wide gives
//! identical offsets and sizes on every host architecture. On 32-bit targets
//! pointers fit directly; on 64-bit hosts an opaque handle table preserves
//! full pointer values for simulator/event operation.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
#[cfg(target_pointer_width = "32")]
#[inline]
pub fn encode_addr(addr: usize) -> u32 {
    addr as u32
}

#[cfg(target_pointer_width = "32")]
#[inline]
pub fn decode_addr(handle: u32) -> usize {
    handle as usize
}

#[cfg(not(target_pointer_width = "32"))]
struct PtrMap {
    next: u32,
    by_addr: crate::alloc::collections::HashMap<usize, u32>,
    by_handle: crate::alloc::collections::HashMap<u32, usize>,
}

#[cfg(not(target_pointer_width = "32"))]
fn map() -> &'static crate::alloc::sync::Mutex<PtrMap> {
    static MAP: crate::alloc::sync::OnceLock<crate::alloc::sync::Mutex<PtrMap>> = crate::alloc::sync::OnceLock::new();
    MAP.get_or_init(|| {
        crate::alloc::sync::Mutex::new(PtrMap {
            next: 1,
            by_addr: crate::alloc::collections::HashMap::new(),
            by_handle: crate::alloc::collections::HashMap::new(),
        })
    })
}

#[cfg(not(target_pointer_width = "32"))]
pub fn encode_addr(addr: usize) -> u32 {
    if addr == 0 {
        return 0;
    }
    let mut m = match map().lock() {
        Ok(v) => v,
        Err(poisoned) => poisoned.into_inner(),
    };
    if let Some(&handle) = m.by_addr.get(&addr) {
        return handle;
    }
    let handle = m.next;
    m.next = m.next.wrapping_add(1);
    if m.next == 0 {
        m.next = 1;
    }
    m.by_addr.insert(addr, handle);
    m.by_handle.insert(handle, addr);
    handle
}

#[cfg(not(target_pointer_width = "32"))]
pub fn decode_addr(handle: u32) -> usize {
    if handle == 0 {
        return 0;
    }
    let m = match map().lock() {
        Ok(v) => v,
        Err(poisoned) => poisoned.into_inner(),
    };
    m.by_handle.get(&handle).copied().unwrap_or(0)
}

#[inline]
pub fn encode_ptr<T>(ptr: *mut T) -> u32 {
    encode_addr(ptr as usize)
}

#[inline]
pub fn decode_ptr<T>(handle: u32) -> *mut T {
    decode_addr(handle) as *mut T
}
