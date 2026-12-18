//! Port of `plat-s5l8720/clock.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::chipid::chipid_get_security_epoch;
use super::platform::*;
use crate::platforms::mmio::{read_reg, write_reg};
pub use crate::platforms::types::ClockDivisorCode;
use crate::platforms::types::{FrequencyBase, OnOff, ON};
use crate::util;
use core::sync::atomic::{AtomicU32, Ordering};

pub static mut CLOCK_PLL: u32 = 0;
pub static mut PLL_FREQUENCIES: [u32; NUM_PLL] = [0; NUM_PLL];
pub static mut CLOCK_FREQUENCY: u32 = 0;
pub static mut MEMORY_FREQUENCY: u32 = 0;
pub static mut BUS_FREQUENCY: u32 = 0;
pub static mut PERIPHERAL_FREQUENCY: u32 = 0;
pub static mut UNKNOWN_FREQUENCY: u32 = 0;
pub static mut DISPLAY_FREQUENCY: u32 = 0;
pub static mut FIXED_FREQUENCY: u32 = 0;
pub static mut TIMEBASE_FREQUENCY: u32 = 0;
pub static mut USB_PHY_FREQUENCY: u32 = 0;
pub static mut TICKS_FREQ: u32 = 0;
pub static CLOCK_SDIV_ATOMIC: AtomicU32 = AtomicU32::new(0);

pub fn ticks_per_sec() -> u32 {
    let freq = unsafe { TICKS_FREQ };
    #[cfg(not(target_arch = "arm"))]
    {
        if freq == 0 {
            return 13_500_000;
        }
    }
    freq
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ClockGate {
    pub id: u32,
    pub reg_0_bits: u32,
    pub reg_1_bits: u32,
    pub reg_2_bits: u32,
    pub reg_3_bits: u32,
    pub reg_4_bits: u32,
}

pub static CLOCK_GATE_TABLE: [ClockGate; 29] = [
    ClockGate { id: 0x0, reg_0_bits: 0x80, reg_1_bits: 0, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0 },
    ClockGate { id: 0x1, reg_0_bits: 0, reg_1_bits: 0x4000, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0 },
    ClockGate { id: 0x2, reg_0_bits: 0x4000, reg_1_bits: 0, reg_2_bits: 0, reg_3_bits: 0x4E00, reg_4_bits: 0 },
    ClockGate { id: 0x3, reg_0_bits: 0x800, reg_1_bits: 0, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0 },
    ClockGate { id: 0x4, reg_0_bits: 0x1000, reg_1_bits: 0, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0 },
    ClockGate { id: 0x5, reg_0_bits: 0x220, reg_1_bits: 0, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0 },
    ClockGate { id: 0x6, reg_0_bits: 0, reg_1_bits: 0x1000, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0 },
    ClockGate { id: 0x7, reg_0_bits: 0, reg_1_bits: 0x10, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0x800 },
    ClockGate { id: 0x8, reg_0_bits: 0, reg_1_bits: 0x40, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0x1000 },
    ClockGate { id: 0x9, reg_0_bits: 0x2, reg_1_bits: 0, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0x10000 },
    ClockGate { id: 0xA, reg_0_bits: 0, reg_1_bits: 0x80000, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0 },
    ClockGate { id: 0xB, reg_0_bits: 0, reg_1_bits: 0x2000, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0 },
    ClockGate { id: 0xC, reg_0_bits: 0x400, reg_1_bits: 0, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0 },
    ClockGate { id: 0xD, reg_0_bits: 0x1, reg_1_bits: 0, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0 },
    ClockGate { id: 0xE, reg_0_bits: 0, reg_1_bits: 0x4, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0x2000 },
    ClockGate { id: 0xF, reg_0_bits: 0, reg_1_bits: 0x800, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0x4000 },
    ClockGate { id: 0x10, reg_0_bits: 0, reg_1_bits: 0x8000, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0x8000 },
    ClockGate { id: 0x11, reg_0_bits: 0, reg_1_bits: 0, reg_2_bits: 0x2, reg_3_bits: 0, reg_4_bits: 0x80000 },
    ClockGate { id: 0x12, reg_0_bits: 0, reg_1_bits: 0, reg_2_bits: 0x10, reg_3_bits: 0, reg_4_bits: 0x100000 },
    ClockGate { id: 0x13, reg_0_bits: 0, reg_1_bits: 0x1F800020, reg_2_bits: 0x60, reg_3_bits: 0, reg_4_bits: 0xC0007F },
    ClockGate { id: 0x14, reg_0_bits: 0, reg_1_bits: 0x200, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0x80 },
    ClockGate { id: 0x15, reg_0_bits: 0, reg_1_bits: 0x20000000, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0x100 },
    ClockGate { id: 0x16, reg_0_bits: 0, reg_1_bits: 0x40000000, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0x200 },
    ClockGate { id: 0x17, reg_0_bits: 0, reg_1_bits: 0x80000000, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0x400 },
    ClockGate { id: 0x18, reg_0_bits: 0x4, reg_1_bits: 0, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0 },
    ClockGate { id: 0x19, reg_0_bits: 0, reg_1_bits: 0x8, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0 },
    ClockGate { id: 0x1A, reg_0_bits: 0, reg_1_bits: 0, reg_2_bits: 0x1, reg_3_bits: 0, reg_4_bits: 0 },
    ClockGate { id: 0x1B, reg_0_bits: 0x220, reg_1_bits: 0, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0 },
    ClockGate { id: 0x1C, reg_0_bits: 0x220, reg_1_bits: 0, reg_2_bits: 0, reg_3_bits: 0, reg_4_bits: 0 },
];

pub fn clock_setup() -> u32 {
    let mut config = unsafe { read_reg(CLOCK, CLOCK_CONFIG0) };
    let clock_pll = clock_clockpll(config);
    config = unsafe { read_reg(CLOCK, CLOCK_CONFIG1) };
    let clock_divisor = if clock_clockhasdivider(config) != 0 {
        clock_clockdivider(config)
    } else {
        util::buffer_printf(&format!("PLL {}: off.\n", clock_pll));
        1
    };
    let bus_pll = clock_pll;
    let bus_divisor = if clock_bushasdivider(config) != 0 { clock_busdivider(config) } else { 1 };
    let peripheral_pll = clock_pll;
    let peripheral_divisor = if clock_peripheralhasdivider(config) != 0 { clock_peripheraldivider(config) } else { 1 };
    let memory_pll = clock_pll;
    let memory_divisor = if clock_memoryhasdivider(config) != 0 { clock_memorydivider(config) } else { 1 };
    config = unsafe { read_reg(CLOCK, CLOCK_CONFIG2) };
    let unknown_pll = clock_unknownpll(config);
    let unknown_divisor = clock_unknowndivider(config);
    let display_pll = clock_displaypll(config);
    let display_divisor = clock_displaydivider(config);
    for pll in 0..NUM_PLL {
        let pll_states = unsafe { read_reg(CLOCK, CLOCK_PLLMODE) };
        if clock_pllmode_onoff(pll_states, pll as u32) {
            let input_frequency = if clock_pllmode_use_security_epoch_infreq(pll_states, pll as u32) {
                clock_get_base_frequency()
            } else { CLOCK_STATIC_INFREQ };
            let pll_con_reg = match pll {
                0 => CLOCK + CLOCK_PLL0CON,
                1 => CLOCK + CLOCK_PLL1CON,
                2 => CLOCK + CLOCK_PLL2CON,
                _ => { unsafe { PLL_FREQUENCIES[pll] = 0; } continue; }
            };
            let pll_con = unsafe { read_reg(0, pll_con_reg) };
            let after_mdiv = (input_frequency as u64) * (clock_mdiv(pll_con) as u64);
            let pdiv = clock_pdiv(pll_con).max(1) as u64;
            let after_pdiv = after_mdiv / pdiv;
            let after_sdiv = if pll as u32 != clock_pll {
                after_pdiv / (1u64 << (clock_sdiv(pll_con) + 1))
            } else { after_pdiv };
            unsafe {
                PLL_FREQUENCIES[pll] = after_sdiv as u32;
                util::buffer_printf(&format!("PLL {}: {}\n", pll, PLL_FREQUENCIES[pll]));
            }
        } else {
            unsafe {
                PLL_FREQUENCIES[pll] = 0;
                util::buffer_printf(&format!("PLL {}: off.\n", pll));
            }
            continue;
        }
    }
    unsafe {
        CLOCK_FREQUENCY = PLL_FREQUENCIES[clock_pll as usize] / clock_divisor.max(1);
        MEMORY_FREQUENCY = PLL_FREQUENCIES[memory_pll as usize] / memory_divisor.max(1);
        BUS_FREQUENCY = PLL_FREQUENCIES[bus_pll as usize] / bus_divisor.max(1);
        PERIPHERAL_FREQUENCY = PLL_FREQUENCIES[peripheral_pll as usize] / peripheral_divisor.max(1);
        UNKNOWN_FREQUENCY = PLL_FREQUENCIES[unknown_pll as usize] / unknown_divisor.max(1);
        DISPLAY_FREQUENCY = PLL_FREQUENCIES[display_pll as usize] / display_divisor.max(1);
        FIXED_FREQUENCY = if chipid_get_security_epoch() == 1 { clock_get_base_frequency() } else { 0 };
        TIMEBASE_FREQUENCY = FIXED_FREQUENCY / 4;
        USB_PHY_FREQUENCY = clock_get_base_frequency();
        TICKS_FREQ = FIXED_FREQUENCY / 2;
        #[cfg(not(target_arch = "arm"))]
        {
            // The host timer simulator runs at 13.5 MHz when no fixed clock
            // is configured; keep the clock module in sync with it.
            if TICKS_FREQ == 0 {
                TICKS_FREQ = 13_500_000;
            }
        }
        super::timer::TICKS_PER_SEC.store(TICKS_FREQ, Ordering::Relaxed);
    }
    clock_set_base_divisor(ClockDivisorCode::ClockDivisorCode0);
    0
}

pub fn clock_gate_switch(gate: u32, on_off: OnOff) {
    if gate as usize >= CLOCK_GATE_TABLE.len() { return; }
    let g = CLOCK_GATE_TABLE[gate as usize];
    let regs = [CLOCK + CLOCK_GATES_0, CLOCK + CLOCK_GATES_1, CLOCK + CLOCK_GATES_2, CLOCK + CLOCK_GATES_3, CLOCK + CLOCK_GATES_4];
    let bits = [g.reg_0_bits, g.reg_1_bits, g.reg_2_bits, g.reg_3_bits, g.reg_4_bits];
    unsafe {
        for i in 0..5 {
            let mut data = read_reg(0, regs[i]);
            if on_off == ON { data &= !bits[i]; } else { data |= bits[i]; }
            write_reg(0, regs[i], data);
        }
    }
}

pub fn clock_gate_reset(gate: u32) { clock_gate_switch(gate, crate::platforms::types::OFF); }

pub fn clock_set_base_divisor(code: ClockDivisorCode) -> i32 {
    let base = match code {
        ClockDivisorCode::ClockDivisorCode0 => CLOCK_BASE_DIVISOR_0,
        ClockDivisorCode::ClockDivisorCode1 => CLOCK_BASE_DIVISOR_1,
        ClockDivisorCode::ClockDivisorCode2 => CLOCK_BASE_DIVISOR_2,
        ClockDivisorCode::ClockDivisorCode3 => CLOCK_BASE_DIVISOR_3,
    };
    unsafe {
        let cfg = read_reg(CLOCK, CLOCK_CONFIG0);
        write_reg(CLOCK, CLOCK_CONFIG0, (cfg & !CLOCK_BASE_DIVISOR_MASK) | base);
    }
    0
}

pub fn clock_get_frequency(freq_base: FrequencyBase) -> u32 {
    match freq_base {
        FrequencyBase::Clock => unsafe { CLOCK_FREQUENCY },
        FrequencyBase::Memory => unsafe { MEMORY_FREQUENCY },
        FrequencyBase::Bus => unsafe { BUS_FREQUENCY },
        FrequencyBase::Peripheral => unsafe { PERIPHERAL_FREQUENCY },
        FrequencyBase::Unknown => unsafe { UNKNOWN_FREQUENCY },
        FrequencyBase::Display => unsafe { DISPLAY_FREQUENCY },
        FrequencyBase::Fixed => unsafe { FIXED_FREQUENCY },
        FrequencyBase::Timebase => unsafe { TIMEBASE_FREQUENCY },
        FrequencyBase::UsbPhy => unsafe { USB_PHY_FREQUENCY },
        FrequencyBase::Nand => 0,
    }
}

pub fn clock_get_base_frequency() -> u32 {
    if chipid_get_security_epoch() == 1 { CLOCK_SECURITY_EPOCH_1_FREQUENCY } else { CLOCK_SECURITY_EPOCH_0_FREQUENCY }
}

pub fn tick_frequency() -> u32 { clock_get_frequency(FrequencyBase::Timebase) }
pub fn register_commands() {
    fn cmd_frequency(_argv: &[String]) -> u32 {
        crate::util::buffer_printf(&format!("Clock frequency: {} Hz\r\n", clock_get_frequency(FrequencyBase::Clock)));
        crate::util::buffer_printf(&format!("Memory frequency: {} Hz\r\n", clock_get_frequency(FrequencyBase::Memory)));
        crate::util::buffer_printf(&format!("Bus frequency: {} Hz\r\n", clock_get_frequency(FrequencyBase::Bus)));
        crate::util::buffer_printf(&format!("Unknown frequency: {} Hz\r\n", clock_get_frequency(FrequencyBase::Unknown)));
        crate::util::buffer_printf(&format!("Peripheral frequency: {} Hz\r\n", clock_get_frequency(FrequencyBase::Peripheral)));
        crate::util::buffer_printf(&format!("Display frequency: {} Hz\r\n", clock_get_frequency(FrequencyBase::Display)));
        crate::util::buffer_printf(&format!("Fixed frequency: {} Hz\r\n", clock_get_frequency(FrequencyBase::Fixed)));
        crate::util::buffer_printf(&format!("Timebase frequency: {} Hz\r\n", clock_get_frequency(FrequencyBase::Timebase)));
        crate::util::buffer_printf(&format!("Usbphy frequency: {} Hz\r\n", clock_get_frequency(FrequencyBase::UsbPhy)));
        0
    }
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "frequency",
        description: "display clock frequencies",
        routine: cmd_frequency,
    });
}
