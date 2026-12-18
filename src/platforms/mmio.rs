//! Memory-mapped I/O helpers shared by all platform drivers.
//!
//! On embedded ARM targets accesses are performed with volatile pointer
//! operations. On host targets (used for tests and host tools) all accesses go
//! through a simulated register map so that touching an unimplemented hardware
//! address can never fault.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
#[cfg(not(target_arch = "arm"))]
use crate::alloc::sync::{Mutex, OnceLock};

#[cfg(target_arch = "arm")]
#[inline]
pub unsafe fn read8(address: usize) -> u8 {
    core::ptr::read_volatile(address as *const u8)
}

#[cfg(not(target_arch = "arm"))]
#[inline]
pub unsafe fn read8(address: usize) -> u8 {
    let word = sim_read32(address & !3);
    ((word >> ((address & 3) * 8)) & 0xff) as u8
}

#[cfg(target_arch = "arm")]
#[inline]
pub unsafe fn write8(address: usize, value: u8) {
    core::ptr::write_volatile(address as *mut u8, value);
}

#[cfg(not(target_arch = "arm"))]
#[inline]
pub unsafe fn write8(address: usize, value: u8) {
    let aligned = address & !3;
    let shift = (address & 3) * 8;
    let old = sim_read32(aligned);
    let new = (old & !(0xffu32 << shift)) | ((value as u32) << shift);
    sim_write32(aligned, new);
}

#[cfg(target_arch = "arm")]
#[inline]
pub unsafe fn read16(address: usize) -> u16 {
    core::ptr::read_volatile(address as *const u16)
}

#[cfg(not(target_arch = "arm"))]
#[inline]
pub unsafe fn read16(address: usize) -> u16 {
    let word = sim_read32(address & !3);
    ((word >> ((address & 2) * 8)) & 0xffff) as u16
}

#[cfg(target_arch = "arm")]
#[inline]
pub unsafe fn write16(address: usize, value: u16) {
    core::ptr::write_volatile(address as *mut u16, value);
}

#[cfg(not(target_arch = "arm"))]
#[inline]
pub unsafe fn write16(address: usize, value: u16) {
    let aligned = address & !3;
    let shift = (address & 2) * 8;
    let old = sim_read32(aligned);
    let new = (old & !(0xffffu32 << shift)) | ((value as u32) << shift);
    sim_write32(aligned, new);
}

#[cfg(target_arch = "arm")]
#[inline]
pub unsafe fn read32(address: usize) -> u32 {
    core::ptr::read_volatile(address as *const u32)
}

#[cfg(not(target_arch = "arm"))]
#[inline]
pub unsafe fn read32(address: usize) -> u32 {
    sim_read32(address)
}

#[cfg(target_arch = "arm")]
#[inline]
pub unsafe fn write32(address: usize, value: u32) {
    core::ptr::write_volatile(address as *mut u32, value);
}

#[cfg(not(target_arch = "arm"))]
#[inline]
pub unsafe fn write32(address: usize, value: u32) {
    sim_write32(address, value);
}

#[cfg(not(target_arch = "arm"))]
type SimMap = Mutex<crate::alloc::collections::HashMap<u32, u32>>;

#[cfg(not(target_arch = "arm"))]
fn sim_map() -> &'static SimMap {
    static MAP: OnceLock<SimMap> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(crate::alloc::collections::HashMap::new()))
}

#[cfg(not(target_arch = "arm"))]
fn sim_read32(address: usize) -> u32 {
    let addr = address as u32;
    if let Ok(map) = sim_map().lock() {
        if let Some(&value) = map.get(&addr) {
            return value;
        }
    }
    // A few read-only status registers need to report "ready" on the host so
    // that polling drivers terminate instead of spinning forever.
    default_register_value(addr)
}

#[cfg(not(target_arch = "arm"))]
fn sim_write32(address: usize, value: u32) {
    let addr = address as u32;
    if let Ok(mut map) = sim_map().lock() {
        map.insert(addr, value);
    }
}

#[cfg(not(target_arch = "arm"))]
fn default_register_value(addr: u32) -> u32 {
    // Generic UART transmitter-empty / FIFO-ready bits.
    // Register offsets are word aligned; this heuristic covers the common
    // 0x3xxxxxxx UART blocks without hard-coding every SoC's base address.
    let off = addr & 0x0000_ffff;
    if off == 0x10 {
        // UTRSTAT: transmit buffer empty | transmitter empty
        return 0x6;
    }
    if off == 0x18 {
        // UFSTAT: TX FIFO count = 0
        return 0;
    }
    // GPIO data registers and timer status default to zero.
    0
}

/// Read a 32-bit register at `base + offset`.
#[inline]
pub unsafe fn read_reg(base: u32, offset: u32) -> u32 {
    read32(base.wrapping_add(offset) as usize)
}

/// Write a 32-bit register at `base + offset`.
#[inline]
pub unsafe fn write_reg(base: u32, offset: u32, value: u32) {
    write32(base.wrapping_add(offset) as usize, value)
}

/// Read-modify-write a 32-bit register at `base + offset`.
#[inline]
pub unsafe fn update_reg<F: FnOnce(u32) -> u32>(base: u32, offset: u32, f: F) -> u32 {
    let old = read_reg(base, offset);
    let new = f(old);
    write_reg(base, offset, new);
    new
}

/// Common C macro `GET_BITS(x, shift, width)` (LSB-first, shifted down).
#[inline]
pub const fn get_bits(x: u32, shift: u32, width: u32) -> u32 {
    if width >= 32 {
        x >> shift
    } else {
        (x >> shift) & ((1u32 << width) - 1)
    }
}

/// Common `SET_BITS(x, shift, width, value)` style helper.
#[inline]
pub const fn field(value: u32, shift: u32, width: u32) -> u32 {
    if width >= 32 {
        value << shift
    } else {
        (value & ((1u32 << width) - 1)) << shift
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_mmio_roundtrip() {
        unsafe {
            let addr = 0xdead_0000usize;
            write32(addr, 0x1234_5678);
            assert_eq!(read32(addr), 0x1234_5678);
            write16(addr + 2, 0xabcd);
            assert_eq!(read16(addr + 2), 0xabcd);
            write8(addr + 1, 0x77);
            assert_eq!(read8(addr + 1), 0x77);
        }
    }
}
