//! Port of `plat-s5l8900/clock.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;
use crate::platforms::mmio::{read_reg, write_reg};
pub use crate::platforms::types::ClockDivisorCode;
use crate::platforms::types::{ FrequencyBase, OnOff, ON};
use crate::util;
use core::sync::atomic::{AtomicU32, Ordering};

pub static CLOCK_SDIV: AtomicU32 = AtomicU32::new(0);
pub static mut CLOCK_PLL: u32 = 0;
pub static mut PLL_FREQUENCIES: [u32; NUM_PLL] = [0; NUM_PLL];
pub static mut CALCULATED_FREQUENCY_TABLE: [u32; 55] = [0; 55];
pub static mut CLOCK_FREQUENCY: u32 = 0;
pub static mut MEMORY_FREQUENCY: u32 = 0;
pub static mut BUS_FREQUENCY: u32 = 0;
pub static mut PERIPHERAL_FREQUENCY: u32 = 0;
pub static mut UNKNOWN_FREQUENCY: u32 = 0;
pub static mut DISPLAY_FREQUENCY: u32 = 0;
pub static mut FIXED_FREQUENCY: u32 = 0;
pub static mut TIMEBASE_FREQUENCY: u32 = 0;

pub fn clock_setup() -> u32 {
    let mut config = unsafe { read_reg(CLOCK1, CLOCK1_CONFIG0) };
    let clock_pll = clock1_clock_pll(config);
    let clock_divisor = if clock1_clock_has_divider(config) != 0 { clock1_clock_divider(config) } else { 1 };
    util::buffer_printf(&format!("PLL {}: off.\n", clock_pll));
    let memory_pll = clock1_memory_pll(config);
    let memory_divisor = if clock1_memory_has_divider(config) != 0 { clock1_memory_divider(config) } else { 1 };

    config = unsafe { read_reg(CLOCK1, CLOCK1_CONFIG1) };
    let bus_pll = clock1_bus_pll(config);
    let bus_divisor = if clock1_bus_has_divider(config) != 0 { clock1_bus_divider(config) } else { 1 };
    let unknown_pll = clock1_unknown_pll(config);
    let unknown_divisor = if clock1_unknown_has_divider(config) != 0 { clock1_unknown_divider(config) } else { 1 };
    let peripheral_factor = clock1_peripheral_divider(config);

    config = unsafe { read_reg(CLOCK1, CLOCK1_CONFIG2) };
    let display_pll = clock1_display_pll(config);
    let display_divisor = if clock1_display_divider(config) != 0 {
        clock1_display_has_divider(config) + 1
    } else { 1 };

    unsafe { CLOCK_PLL = clock_pll; }

    for pll in 0..NUM_PLL {
        let pll_states = unsafe { read_reg(CLOCK1, CLOCK1_PLLMODE) };
        if clock1_pllmode_onoff(pll_states, pll as u32) {
            let mut divider_mode = clock1_pllmode_divider_mode(pll_states, pll as u32);
            let divider_mode_input = divider_mode;
            let (mut input_frequency, pll_con_reg, input_frequency_mult) = match pll {
                0 => (PLL0_INFREQ_DIV * 2, CLOCK1 + CLOCK1_PLL0CON, PLL0_INFREQ_MULT * 2),
                1 => (PLL1_INFREQ_DIV * 2, CLOCK1 + CLOCK1_PLL1CON, PLL1_INFREQ_MULT * 2),
                2 => (PLL2_INFREQ_DIV * 2, CLOCK1 + CLOCK1_PLL2CON, PLL2_INFREQ_MULT * 2),
                3 => {
                    divider_mode = CLOCK1_PLLMODE_DIVIDE;
                    (PLL3_INFREQ_DIV * 2, CLOCK1 + CLOCK1_PLL3CON, PLL3_INFREQ_MULT * 2)
                }
                _ => {
                    unsafe { PLL_FREQUENCIES[pll] = 0; }
                    continue;
                }
            };
            if divider_mode_input == CLOCK1_PLLMODE_MULTIPLY {
                input_frequency = input_frequency_mult;
            }
            let pll_con = unsafe { read_reg(0, pll_con_reg) };
            let after_mdiv = (input_frequency as u64) * (clock1_mdiv(pll_con) as u64);
            let after_pdiv = if divider_mode == CLOCK1_PLLMODE_DIVIDE {
                after_mdiv / clock1_pdiv(pll_con) as u64
            } else {
                after_mdiv * clock1_pdiv(pll_con) as u64
            };
            let after_sdiv = if pll as u32 != clock_pll {
                after_pdiv / (1u64 << clock1_sdiv(pll_con))
            } else {
                CLOCK_SDIV.store(clock1_sdiv(pll_con), Ordering::Relaxed);
                after_pdiv
            };
            unsafe {
                PLL_FREQUENCIES[pll] = after_sdiv as u32;
                util::buffer_printf(&format!("PLL {}: {}\n", pll, PLL_FREQUENCIES[pll]));
            }
        } else {
            unsafe { PLL_FREQUENCIES[pll] = 0; }
            util::buffer_printf(&format!("PLL {}: off.\n", pll));
        }
    }

    unsafe {
        CLOCK_FREQUENCY = PLL_FREQUENCIES[clock_pll as usize] / clock_divisor;
        MEMORY_FREQUENCY = PLL_FREQUENCIES[memory_pll as usize] / memory_divisor;
        BUS_FREQUENCY = PLL_FREQUENCIES[bus_pll as usize] / bus_divisor;
        UNKNOWN_FREQUENCY = PLL_FREQUENCIES[unknown_pll as usize] / unknown_divisor;
        PERIPHERAL_FREQUENCY = BUS_FREQUENCY / (1 << peripheral_factor);
        DISPLAY_FREQUENCY = PLL_FREQUENCIES[display_pll as usize] / display_divisor;
        FIXED_FREQUENCY = FREQUENCY_BASE * 2;
        TIMEBASE_FREQUENCY = FREQUENCY_BASE / 2;
    }
    crate::util::buffer_printf("");
    0
}

pub fn clock_gate_switch(gate: u32, on_off: OnOff) {
    let (gate_register, gate_flag) = if gate < CLOCK1_Separator {
        (CLOCK1 + CLOCK1_CL2_GATES, gate)
    } else {
        (CLOCK1 + CLOCK1_CL3_GATES, gate - CLOCK1_Separator)
    };
    unsafe {
        let mut gates = read_reg(0, gate_register);
        if on_off == ON {
            gates &= !(1 << gate_flag);
        } else {
            gates |= 1 << gate_flag;
        }
        write_reg(0, gate_register, gates);
    }
}

pub fn clock_gate_reset(gate: u32) {
    clock_gate_switch(gate, crate::platforms::types::OFF);
}

pub fn clock_set_base_divisor(code: ClockDivisorCode) -> i32 {
    let base_divisor = match code {
        ClockDivisorCode::ClockDivisorCode0 => CLOCK_BASE_DIVISOR_0,
        ClockDivisorCode::ClockDivisorCode1 => CLOCK_BASE_DIVISOR_1,
        ClockDivisorCode::ClockDivisorCode2 => CLOCK_BASE_DIVISOR_2,
        ClockDivisorCode::ClockDivisorCode3 => CLOCK_BASE_DIVISOR_3,
    };
    unsafe {
        let cfg = read_reg(CLOCK0, CLOCK0_CONFIG);
        write_reg(CLOCK0, CLOCK0_CONFIG, (cfg & !CLOCK_BASE_DIVISOR_MASK) | base_divisor);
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
        FrequencyBase::UsbPhy | FrequencyBase::Nand => 0,
    }
}

pub fn clock_get_base_frequency() -> u32 {
    unsafe { FIXED_FREQUENCY }
}

pub fn clock_calculate_frequency(pdiv: u32, mdiv: u32, freq_base: FrequencyBase) -> u32 {
    let y = clock_get_frequency(freq_base) / (1 << CLOCK_SDIV.load(Ordering::Relaxed));
    if y == 0 { return 0; }
    let z = ((pdiv as u64) * 1_000_000_000) / (y as u64);
    if z == 0 { return 0; }
    let div_result = (1_000_000u64 * mdiv as u64) / z;
    div_result.saturating_sub(1) as u32
}

pub fn clock_set_divisor(_clock: u32, _div: u32) -> u32 { 0 }
pub fn clock_get_divisor(_clock: u32) -> u32 { 1 }
pub fn set_cpu_clockconfig(_mode: u32) {}

fn clock0_reset_frequency() {
    unsafe {
        let adj1 = read_reg(CLOCK0, CLOCK0_ADJ1);
        write_reg(CLOCK0, CLOCK0_ADJ1, (adj1 & CLOCK0_ADJ_MASK) | clock_calculate_frequency(0x200C, 0x40, FrequencyBase::Memory));
        let adj2 = read_reg(CLOCK0, CLOCK0_ADJ2);
        write_reg(CLOCK0, CLOCK0_ADJ2, (adj2 & CLOCK0_ADJ_MASK) | clock_calculate_frequency(0x1018, 0x4, FrequencyBase::Bus));
    }
}

pub fn clock_set_sdiv(sdiv: i32) {
    let old = CLOCK_SDIV.load(Ordering::Relaxed) as i32;
    let sdiv = if sdiv < 1 { 0 } else { sdiv };
    if sdiv <= 2 {
        CLOCK_SDIV.store(sdiv as u32, Ordering::Relaxed);
    }
    if old < CLOCK_SDIV.load(Ordering::Relaxed) as i32 {
        clock0_reset_frequency();
    }
    let clock_con = match unsafe { CLOCK_PLL } {
        0 => Some(CLOCK1 + CLOCK1_PLL0CON),
        1 => Some(CLOCK1 + CLOCK1_PLL1CON),
        2 => Some(CLOCK1 + CLOCK1_PLL2CON),
        3 => Some(CLOCK1 + CLOCK1_PLL3CON),
        _ => None,
    };
    if let Some(reg) = clock_con {
        unsafe {
            let v = read_reg(0, reg);
            write_reg(0, reg, (v & !0x7) | (CLOCK_SDIV.load(Ordering::Relaxed) & 0x7));
        }
    }
    if old >= CLOCK_SDIV.load(Ordering::Relaxed) as i32 {
        clock0_reset_frequency();
    }
}

pub fn tick_frequency() -> u32 {
    FREQUENCY_BASE
}

pub fn register_commands() {
    fn cmd_frequency(_argv: &[String]) -> u32 {
        util::buffer_printf(&format!("Clock frequency: {} Hz\r\n", clock_get_frequency(FrequencyBase::Clock)));
        util::buffer_printf(&format!("Memory frequency: {} Hz\r\n", clock_get_frequency(FrequencyBase::Memory)));
        util::buffer_printf(&format!("Bus frequency: {} Hz\r\n", clock_get_frequency(FrequencyBase::Bus)));
        util::buffer_printf(&format!("Unknown frequency: {} Hz\r\n", clock_get_frequency(FrequencyBase::Unknown)));
        util::buffer_printf(&format!("Peripheral frequency: {} Hz\r\n", clock_get_frequency(FrequencyBase::Peripheral)));
        util::buffer_printf(&format!("Display frequency: {} Hz\r\n", clock_get_frequency(FrequencyBase::Display)));
        util::buffer_printf(&format!("Fixed frequency: {} Hz\r\n", clock_get_frequency(FrequencyBase::Fixed)));
        util::buffer_printf(&format!("Timebase frequency: {} Hz\r\n", clock_get_frequency(FrequencyBase::Timebase)));
        0
    }
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "frequency",
        description: "display clock frequencies",
        routine: cmd_frequency,
    });
}
