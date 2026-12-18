//! Port of `plat-s5l8920/clock.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::chipid::chipid_get_security_epoch;
use super::platform::*;
use super::timer::{udelay, TICKS_PER_SEC};
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::{FrequencyBase, OnOff, ON};
use crate::util;
use core::sync::atomic::Ordering;

pub static mut PLL_FREQUENCIES: [u32; NUM_PLL] = [600_000_000, 162_000_000, 200_000_000, 24_000_000];
pub static mut CLOCK_FREQUENCIES: [u32; NUM_PERIPHERAL_CLOCK] = [0; NUM_PERIPHERAL_CLOCK];
pub static mut TICKS_FREQ: u32 = 0;

const CLOCK_REFERENCE: [u32; NUM_CLOCK_REFERENCE as usize] = [CLOCK_REFERENCE0, CLOCK_REFERENCE1, CLOCK_REFERENCE2];

const CLOCK_INIT_TABLE: [u32; NUM_DYNAMIC_CLOCKS] = [
    0x300, 0x701, 0x300, 0x300,
    0x300, 0x300, 0x701, 0x300,
    0x300, 0x300, 0x300, 0x300,
    0x300, 0x300, 0x300, 0x70101,
    0x300, 0x300, 0x300, 0x300,
    0x300, 0x300, 0x300, 0x300,
    0x300,
];

const CLOCK_SETUP_TABLE: [u32; NUM_DYNAMIC_CLOCKS] = [
    0x004, 0x202, 0x202, 0x102,
    0x202, 0x202, 0x103, 0x201,
    0x001, 0x202, 0xA0330, 0x300,
    0x001, 0x300, 0x104, 0x301,
    0x318, 0x318, 0x318, 0x301,
    0x104, 0x300, 0x10F, 0x103,
    0x101,
];

pub fn clock_get_frequency(freq_base: FrequencyBase) -> u32 {
    let idx = match freq_base {
        FrequencyBase::Clock => CLOCK_CPU,
        FrequencyBase::Memory => CLOCK_MEMORY,
        FrequencyBase::Bus => CLOCK_BUS,
        FrequencyBase::Peripheral => CLOCK_PERIPHERAL,
        FrequencyBase::Fixed => CLOCK_FIXED,
        FrequencyBase::Timebase => CLOCK_TIMEBASE,
        FrequencyBase::UsbPhy => CLOCK_USB_PHY,
        FrequencyBase::Nand => CLOCK_NAND,
        _ => return 0,
    } as usize;
    unsafe { CLOCK_FREQUENCIES[idx] }
}

pub fn clock_get_base_frequency() -> u32 {
    if chipid_get_security_epoch() == 1 { 24_000_000 } else { 12_000_000 }
}

pub fn clock_gate_switch(gate: u32, on_off: OnOff) {
    if gate > NUM_CLOCK_GATES as u32 { return; }
    let reg = CLOCK_GATE_BASE + 4 * gate;
    unsafe {
        let v = read_reg(0, reg);
        write_reg(0, reg, if on_off == ON { v | 0xF } else { v & !0xF });
    }
}

pub fn clock_gate_reset(gate: u32) {
    let pin = gate.wrapping_sub(35);
    if pin >= 11 { return; }
    if (1u32 << pin) & 0x819 != 0 {
        let reg = CLOCK_GATE_BASE + 4 * gate;
        unsafe {
            let v = read_reg(0, reg);
            write_reg(0, reg, v | 0x8000_0000);
            udelay(1);
            let v = read_reg(0, reg);
            write_reg(0, reg, v & !0x8000_0000);
        }
    }
}

pub fn clock_gate_many(gates: u64, val: OnOff) {
    let mut reg = CLOCK_GATE_BASE;
    let mut bits = gates;
    for _ in 0..NUM_CLOCK_GATES {
        if bits & 1 != 0 {
            unsafe {
                let v = read_reg(0, reg);
                write_reg(0, reg, if val == ON { v | 0xF } else { v & !0xF });
            }
        }
        reg += 4;
        bits >>= 1;
    }
}

pub fn clock_get_pll_freq(pll: u32) -> u32 {
    if pll as usize >= CLOCK_REFERENCE.len() { return 0; }
    unsafe {
        let val = read_reg(0, CLOCK_REFERENCE[pll as usize]);
        let div_factor = (val >> 1) & 0x3;
        let div = (val >> 20) & 0x1F;
        let mul = (val >> 8) & 0xFF;
        if div == 0 { return 0; }
        PLL_FREQUENCIES[3].wrapping_mul(mul) / (div << div_factor)
    }
}

pub fn clock_setup_pll(pll: i32, div: i32, mul: i32, div_factor: i32) {
    if pll < 0 || pll as usize >= CLOCK_REFERENCE.len() { return; }
    let reg = CLOCK_REFERENCE[pll as usize];
    let val = ((div as u32) << 20) | ((mul as u32) << 8) | ((div_factor as u32) << 1) | 0x4000_0001;
    let denominator = (div as u32) << div_factor;
    let freq = if denominator != 0 {
        unsafe { PLL_FREQUENCIES[3].wrapping_mul(mul as u32) / denominator }
    } else { 0 };
    unsafe {
        PLL_FREQUENCIES[pll as usize] = freq;
        util::buffer_printf(&format!("clock: PLL{}, 0x{:x} = {}.\n", pll, val, freq));
        write_reg(0, reg, val);
        let mut guard = 0;
        while read_reg(0, reg) & 0x20000 == 0 {
            guard += 1;
            if cfg!(not(target_arch = "arm")) && guard > 16 { break; }
        }
    }
}

pub fn clock_init() {
    let init_pwr: u64 = 0x2103001000001;
    clock_gate_many(init_pwr, ON);
    clock_gate_many(!init_pwr, OFF);
    let mut reg = DYNAMIC_CLOCK_BASE;
    for idx in 0..NUM_DYNAMIC_CLOCKS {
        let mut val = CLOCK_INIT_TABLE[idx];
        if idx == 15 {
            if val & 0xFF != 0 { val |= 0x40000; }
            val |= 0x80000;
        } else {
            if val & 0xFF != 0 { val |= 0x400; }
            val |= 0x800;
        }
        unsafe { write_reg(0, reg, val); }
        reg += 4;
    }
    unsafe {
        for reg in [CLOCK_REFERENCE0, CLOCK_REFERENCE1, CLOCK_REFERENCE2] {
            write_reg(0, reg, read_reg(0, reg) & !1);
        }
    }
}

pub fn clock_setup() -> u32 {
    clock_init();
    clock_setup_pll(0, 6, 150, 0);
    clock_setup_pll(1, 6, 81, 1);
    clock_setup_pll(2, 6, 100, 1);
    let mut reg = DYNAMIC_CLOCK_BASE;
    for idx in 0..NUM_DYNAMIC_CLOCKS {
        let cfg = CLOCK_SETUP_TABLE[idx];
        let (ocfg, selector, div);
        if idx == 10 {
            selector = (cfg >> 8) & 3;
            let d = (cfg & 0xFF) * ((cfg >> 16) & 0xFF);
            div = d;
            ocfg = if d != 0 { cfg | 0xc00 } else { cfg | 0x800 };
        } else if idx == 15 {
            div = cfg & 0xFF;
            selector = (cfg >> 16) & 0x3;
            ocfg = (cfg & 0xFFFF) | 0xc0000;
        } else {
            div = cfg & 0xFF;
            selector = (cfg >> 8) & 0x3;
            ocfg = if div != 0 { cfg | 0x400 } else { cfg | 0x800 };
        }
        unsafe {
            CLOCK_FREQUENCIES[idx] = if div > 0 { PLL_FREQUENCIES[selector as usize] / div } else { 0 };
            write_reg(0, reg, ocfg);
        }
        reg += 4;
    }
    unsafe {
        CLOCK_FREQUENCIES[25] = 0xAAAA_AAABu32.wrapping_mul(CLOCK_FREQUENCIES[15]);
        CLOCK_FREQUENCIES[26] = PLL_FREQUENCIES[3];
        CLOCK_FREQUENCIES[27] = PLL_FREQUENCIES[3];
        TICKS_FREQ = PLL_FREQUENCIES[3];
        TICKS_PER_SEC.store(TICKS_FREQ, Ordering::Relaxed);
    }
    0
}

pub fn register_commands() {
    fn cmd_frequencies(argv: &[String]) -> u32 {
        if argv.len() > 1 {
            util::buffer_printf(&format!("Usage: {}\n", argv[0]));
            return u32::MAX;
        }
        let freqs = unsafe { CLOCK_FREQUENCIES };
        for (i, f) in freqs.iter().enumerate() {
            util::buffer_printf(&format!("clock: Clock {}, frequency={}.\n", i, f));
        }
        util::buffer_printf(&format!("clock: CPU clocked at {}.\n", freqs[CLOCK_CPU as usize]));
        util::buffer_printf(&format!("clock: Bus clocked at {}.\n", freqs[CLOCK_BUS as usize]));
        util::buffer_printf(&format!("clock: Memory clocked at {}.\n", freqs[CLOCK_MEMORY as usize]));
        0
    }
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "frequencies",
        description: "Display the clock frequencies of the device.",
        routine: cmd_frequencies,
    });
}
