//! Port of `plat-a4/clock.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;
use super::timer::udelay;
use crate::error::{SUCCESS, EINVAL};
use crate::platforms::mmio::{get_bits, read_reg, write_reg};
use crate::platforms::types::{FrequencyBase, OnOff, OFF, ON};
use crate::util;

#[derive(Clone, Copy)]
struct PllRegs {
    con0: u32,
    con1: u32,
}

const PLL_REGS: [PllRegs; NUM_PLL] = [
    PllRegs { con0: CLOCK_APLL_CON0, con1: CLOCK_APLL_CON1 },
    PllRegs { con0: CLOCK_MPLL_CON0, con1: CLOCK_MPLL_CON1 },
    PllRegs { con0: CLOCK_EPLL_CON0, con1: CLOCK_EPLL_CON1 },
    PllRegs { con0: CLOCK_VPLL_CON0, con1: CLOCK_VPLL_CON1 },
];

#[derive(Clone, Copy)]
struct ClockDivider {
    mask: u32,
    shift: u32,
}

const CLOCK_DIVIDERS: [ClockDivider; 6] = [
    ClockDivider { mask: 0, shift: 0 },
    ClockDivider { mask: 0x1F, shift: 0 },
    ClockDivider { mask: 0x1F00, shift: 8 },
    ClockDivider { mask: 0x3E000, shift: 0xD },
    ClockDivider { mask: 0x7C0000, shift: 0x12 },
    ClockDivider { mask: 0xF800000, shift: 0x17 },
];

#[derive(Clone, Copy)]
struct Clock {
    reg: u32,
    divider: u32,
    sources: [u8; 4],
}

const CLOCKS: [Clock; 55] = [
    Clock { reg: 0x00000000, divider: 0, sources: [0, 0, 0, 0] },
    Clock { reg: 0x00000000, divider: 0, sources: [0, 0, 0, 0] },
    Clock { reg: 0x00000000, divider: 0, sources: [0, 0, 0, 0] },
    Clock { reg: 0x00000000, divider: 0, sources: [0, 0, 0, 0] },
    Clock { reg: 0x00000000, divider: 0, sources: [0, 0, 0, 0] },
    Clock { reg: 0xbf100040, divider: 1, sources: [1, 2, 3, 0] }, // ARMCLK
    Clock { reg: 0xbf100040, divider: 2, sources: [5, 5, 5, 5] },
    Clock { reg: 0xbf100040, divider: 3, sources: [1, 2, 3, 0] },
    Clock { reg: 0xbf100040, divider: 4, sources: [1, 2, 3, 0] },
    Clock { reg: 0xbf100040, divider: 5, sources: [1, 2, 3, 0] },
    Clock { reg: 0xbf100044, divider: 1, sources: [7, 8, 3, 0] }, // PREDIV0
    Clock { reg: 0xbf100048, divider: 1, sources: [7, 8, 3, 0] }, // PREDIV1
    Clock { reg: 0xbf10004c, divider: 1, sources: [7, 8, 3, 0] }, // PREDIV2
    Clock { reg: 0xbf100050, divider: 1, sources: [7, 8, 3, 0] }, // PREDIV3
    Clock { reg: 0xbf100054, divider: 1, sources: [7, 8, 3, 0] }, // PREDIV4
    Clock { reg: 0xbf100070, divider: 0, sources: [10, 11, 12, 13] }, // BASE0
    Clock { reg: 0xbf100070, divider: 1, sources: [15, 15, 15, 15] }, // BASE0_DIV0
    Clock { reg: 0xbf100070, divider: 2, sources: [15, 15, 15, 15] }, // BASE0_DIV1
    Clock { reg: 0xbf100074, divider: 0, sources: [10, 11, 12, 13] }, // BASE1
    Clock { reg: 0xbf100074, divider: 1, sources: [18, 18, 18, 18] }, // BASE1_DIV0
    Clock { reg: 0xbf100078, divider: 1, sources: [9, 9, 9, 9] }, // BASE2
    Clock { reg: 0xbf100068, divider: 1, sources: [7, 8, 3, 0] }, // MEDIUM0
    Clock { reg: 0xbf1000cc, divider: 1, sources: [4, 4, 4, 4] }, // MEDIUM1
    Clock { reg: 0xbf1000c4, divider: 1, sources: [0, 0, 0, 0] },
    Clock { reg: 0xbf100060, divider: 1, sources: [7, 8, 3, 0] }, // NCO_REF0
    Clock { reg: 0xbf100064, divider: 1, sources: [7, 8, 3, 0] }, // NCO_REF1
    Clock { reg: 0xbf1000a0, divider: 1, sources: [15, 16, 20, 18] }, // CDMA
    Clock { reg: 0xbf1000b4, divider: 0, sources: [19, 16, 17, 18] },
    Clock { reg: 0xbf100098, divider: 0, sources: [15, 16, 20, 18] }, // HPERF0
    Clock { reg: 0xbf100090, divider: 1, sources: [10, 11, 12, 13] }, // HPERF1
    Clock { reg: 0xbf10009c, divider: 0, sources: [15, 16, 20, 18] }, // HPERF2-CLK
    Clock { reg: 0xbf10008c, divider: 1, sources: [10, 11, 12, 13] }, // MPERF
    Clock { reg: 0xbf1000a4, divider: 0, sources: [19, 16, 17, 18] }, // LPERF0
    Clock { reg: 0xbf1000a8, divider: 0, sources: [15, 16, 20, 18] }, // LPERF1
    Clock { reg: 0xbf1000ac, divider: 0, sources: [19, 16, 17, 18] }, // LPERF2
    Clock { reg: 0xbf1000b0, divider: 0, sources: [19, 16, 17, 18] }, // LPERF3
    Clock { reg: 0xbf100094, divider: 1, sources: [10, 11, 12, 14] }, // VID0-CLK
    Clock { reg: 0xbf10005c, divider: 1, sources: [7, 8, 3, 0] }, // VID1-CLK
    Clock { reg: 0xbf100080, divider: 1, sources: [10, 11, 12, 13] },
    Clock { reg: 0xbf100084, divider: 1, sources: [10, 11, 12, 13] }, // AUDIO-CLK
    Clock { reg: 0xbf100088, divider: 1, sources: [10, 11, 12, 13] }, // MIPI-CLK
    Clock { reg: 0xbf1000b8, divider: 0, sources: [19, 16, 17, 18] }, // SDIO-CLKs
    Clock { reg: 0xbf1000fc, divider: 1, sources: [23, 23, 23, 23] },
    Clock { reg: 0xbf1000bc, divider: 0, sources: [19, 16, 17, 18] }, // CLK50-CLK
    Clock { reg: 0xbf1000c8, divider: 1, sources: [4, 4, 4, 4] },
    Clock { reg: 0xbf1000d0, divider: 0, sources: [21, 22, 0, 0] },
    Clock { reg: 0xbf1000d4, divider: 1, sources: [0, 0, 0, 0] },
    Clock { reg: 0xbf1000dc, divider: 0, sources: [21, 22, 0, 0] }, // SPI0
    Clock { reg: 0xbf1000e0, divider: 0, sources: [21, 22, 0, 0] }, // SPI1
    Clock { reg: 0xbf1000e4, divider: 0, sources: [21, 22, 0, 0] }, // SPI2
    Clock { reg: 0xbf1000e8, divider: 0, sources: [21, 22, 0, 0] }, // SPI3
    Clock { reg: 0xbf1000ec, divider: 0, sources: [21, 22, 0, 0] }, // SPI4
    Clock { reg: 0xbf1000f0, divider: 1, sources: [23, 23, 23, 23] }, // I2C0
    Clock { reg: 0xbf1000f4, divider: 1, sources: [23, 23, 23, 23] }, // I2C1
    Clock { reg: 0xbf1000f8, divider: 1, sources: [23, 23, 23, 23] }, // I2C2
];

const CLOCK_RESET_VALUES: [u32; 48] = [
    0xB0842101, 0xB0000001, 0xB0000001, 0xB0000001,
    0xB0000001, 0xB0000001, 0, 0xB0000001,
    0xB0000001, 0xB0000001, 0xB0000001, 0,
    0xB0000101, 0xB0000001, 0x80000001, 0,
    0xB0000001, 0xB0000001, 0xB0000001, 0xB0000001,
    0xB0000001, 0xB0000001, 0xB0000000, 0xB0000000,
    0xB0000000, 0xB0000000, 0xB0000000, 0xB0000000,
    0xB0000000, 0xB0000000, 0xB0000000, 0xB0000000,
    0, 0x80000001, 0x80000000, 0x8000001F,
    0xB0000000, 0xB0000001, 0, 0xB0000000,
    0xB0000000, 0xB0000000, 0xB0000000, 0xB0000000,
    0x80000001, 0x80000001, 0x80000001, 0x80000001,
];

const CLOCK_INIT_VALUES: [u32; 48] = [
    0x80802401, 0x80000004, 0xA000000A, 0xA0000001,
    0x80000005, 0xA000001F, 0, 0xA0000013,
    0xA0000003, 0x30000000, 0xA0000015, 0,
    0x80000002, 0x90000002, 0x80000004, 0,
    0, 0xA000000F, 0xA0000003, 0xA0000006,
    0xB0000001, 0xB000001F, 0x80000000, 0xA0000000,
    0x80000000, 0x90000000, 0xB0000000, 0x90000000,
    0x90000000, 0x90000000, 0x80000000, 0,
    0, 0x8000000C, 0x80000000, 0x80000001,
    0x90000000, 0x80000002, 0, 0xB0000000,
    0xB0000000, 0x80000000, 0xB0000000, 0xB0000000,
    0x80000002, 0x80000002, 0x80000002, 0,
];
const CLOCK_INIT_VALUES_IPOD_TOUCH_4G: [u32; 48] = [
    0x80802401, 0x80000004, 0xA000000A, 0xA0000001,
    0x80000005, 0xA000001F, 0, 0xA0000013,
    0xA0000003, 0x30000000, 0xA0000015, 0,
    0x80000002, 0x90000002, 0x80000004, 0,
    0, 0xA000000F, 0xA0000003, 0xA0000006,
    0xB0000001, 0xB000001F, 0x80000000, 0xA0000000,
    0x80000000, 0x90000000, 0xB0000000, 0x90000000,
    0x90000000, 0x90000000, 0x80000000, 0,
    0, 0x8000000C, 0x80000000, 0x80000001,
    0x90000000, 0x80000002, 0, 0xB0000000,
    0xB0000000, 0xB0000000, 0xB0000000, 0xB0000000,
    0x80000002, 0x80000002, 0x80000002, 0,
];

const CLOCK_CON_BASE: u32 = PMGR0_BASE + 0x40;
const CLOCK_PERF_BASE: u32 = PMGR0_BASE + 0x50C0;
const CLOCK_CPUFREQ: u32 = CLOCK_CON_BASE;

pub static mut CPU_clock_setting: u32 = 0;
pub static mut clock_freq_multiplier: u32 = 0;
pub static mut TicksPerSec: u32 = 0;
pub static mut CALCULATED_FREQUENCY_TABLE: [u32; 55] = [0; 55];
pub use self::CALCULATED_FREQUENCY_TABLE as CalculatedFrequencyTable;

/// Current tick rate (`TicksPerSec`), matching the accessor used by the other A4 modules.
pub fn ticks_per_sec() -> u32 {
    unsafe { TicksPerSec }
}

pub fn clock_gate_switch(gate: u32, on_off: OnOff) {
    if gate > CLOCK_GATE_MAX {
        return;
    }

    let reg = CLOCK_GATE_BASE + (gate << 2);

    unsafe {
        let v = read_reg(0, reg);
        write_reg(
            0,
            reg,
            if on_off == ON { v | 0xF } else { v & !0xF },
        );

        /* wait for the new state to take effect */
        let mut guard = 0u32;
        loop {
            let v = read_reg(0, reg);
            if (v & 0xF) == ((v >> 4) & 0xF) {
                break;
            }
            guard += 1;
            if cfg!(not(target_arch = "arm")) && guard > 16 {
                break;
            }
        }
    }
}

pub fn clock_gate_many(_gates: u64, _val: OnOff) {
    let mut reg = CLOCK_GATE_BASE;
    let mut gates = _gates;
    for _num in 0..CLOCK_GATE_MAX {
        if gates & 1 != 0 {
            unsafe {
                let v = read_reg(0, reg);
                write_reg(
                    0,
                    reg,
                    if _val == ON { v | 0xF } else { v & !0xF },
                );
            }
        }

        reg += core::mem::size_of::<u32>() as u32;
        gates >>= 1;
    }
}

pub fn clock_gate_reset(gate: u32) {
    let pin = gate.wrapping_sub(22);
    if pin > 19 {
        return;
    }

    if ((1u32 << pin) & 0xA4001) != 0 {
        let reg = CLOCK_GATE_BASE + (core::mem::size_of::<u32>() as u32 * gate);
        unsafe {
            let v = read_reg(0, reg);
            write_reg(0, reg, v | 0x8000_0000);
        }
        udelay(1);
        unsafe {
            let v = read_reg(0, reg);
            write_reg(0, reg, v & !0x8000_0000);
        }
    }
}

pub fn clock_get_frequency(freq_base: FrequencyBase) -> u32 {
    unsafe {
        match freq_base {
            FrequencyBase::Clock => CALCULATED_FREQUENCY_TABLE[5],
            FrequencyBase::Memory => CALCULATED_FREQUENCY_TABLE[6],
            FrequencyBase::Bus => CALCULATED_FREQUENCY_TABLE[27],
            FrequencyBase::Peripheral => CALCULATED_FREQUENCY_TABLE[32],
            FrequencyBase::Fixed => CALCULATED_FREQUENCY_TABLE[0],
            FrequencyBase::Timebase => CALCULATED_FREQUENCY_TABLE[0],
            FrequencyBase::UsbPhy => CALCULATED_FREQUENCY_TABLE[0],
            FrequencyBase::Nand => CALCULATED_FREQUENCY_TABLE[33],
            _ => 0,
        }
    }
}

fn clock_reset() {
    static DEFAULT_CLOCKS: u64 = 0x80000080300002u64;
    clock_gate_many(DEFAULT_CLOCKS, ON);
    clock_gate_many(!DEFAULT_CLOCKS, OFF);

    for i in 1..CLOCK_RESET_VALUES.len() {
        unsafe {
            write_reg(0, CLOCK_CON_BASE + (i as u32) * 4, CLOCK_RESET_VALUES[i]);
        }
    }

    unsafe {
        write_reg(0, CLOCK_CPUFREQ, CLOCK_RESET_VALUES[0]);

        // Disable all PLLs so we can mess with them. :)
        for reg in [CLOCK_APLL_CON0, CLOCK_MPLL_CON0, CLOCK_EPLL_CON0, CLOCK_VPLL_CON0] {
            let v = read_reg(0, reg);
            write_reg(0, reg, v & !PLLCON0_ENABLE);
        }

        let v = read_reg(0, CLOCK_CON0);
        write_reg(0, CLOCK_CON0, v & !0x3);
    }
}

pub fn clock_setup_pll(_pll: u32, _p: u32, _m: u32, _s: u32) -> u32 {
    if _pll >= NUM_PLL as u32 {
        return EINVAL;
    }

    let freq = if _p == 0 {
        0
    } else {
        ((_m as u64 * CLOCK_BASE_HZ as u64) / _p as u64) as u32
    };
    let freq_sel = if freq > 1_500_000_000 {
        PLLCON1_FSEL_2
    } else if freq > 1_099_999_999 {
        PLLCON1_FSEL_1
    } else {
        PLLCON1_FSEL_0
    };

    let pll = &PLL_REGS[_pll as usize];
    unsafe {
        write_reg(0, pll.con1, (freq_sel << PLLCON1_FSEL_SHIFT) | PLLCON1_ENABLE);
        write_reg(
            0,
            pll.con0,
            (_m << PLLCON0_M_SHIFT)
                | (_p << PLLCON0_P_SHIFT)
                | (_s << PLLCON0_S_SHIFT)
                | PLLCON0_ENABLE
                | PLLCON0_UPDATE,
        );

        let mut guard = 0u32;
        while (read_reg(0, pll.con0) & PLLCON0_LOCKED) == 0 {
            guard += 1;
            if cfg!(not(target_arch = "arm")) && guard > 16 {
                break;
            }
        }
    }
    SUCCESS
}

pub fn calculate_pll_frequency(_pll: u32) -> u32 {
    if _pll >= NUM_PLL as u32 {
        return 0;
    }

    let conf = unsafe { read_reg(0, PLL_REGS[_pll as usize].con0) };
    if conf & PLLCON0_ENABLE == 0 {
        return 0;
    }

    let m = get_bits(conf, PLLCON0_M_SHIFT, 10);
    let p = get_bits(conf, PLLCON0_P_SHIFT, 6);
    let s = get_bits(conf, PLLCON0_S_SHIFT, 3);
    let denom = (p as u64) << s;
    if denom == 0 {
        return 0;
    }
    let ret = (m as u64 * CLOCK_BASE_HZ as u64) / denom;
    ret as u32
}

fn clock_init_perf() -> u32 {
    for i in 0..CLOCK_NUM_PERF {
        unsafe {
            write_reg(0, CLOCK_PERF_BASE + (1 + i * 2) * 4, 0x9009); // Bus divider?
            write_reg(0, CLOCK_PERF_BASE + (i * 2) * 4, 0x8241); // CPU divider?
        }
    }

    unsafe {
        write_reg(0, CLOCK_CON1, 7);
        let mut guard = 0u32;
        while read_reg(0, CLOCK_CON1) & CLOCK_CON1_UNSTABLE != 0 {
            guard += 1;
            if cfg!(not(target_arch = "arm")) && guard > 16 {
                break;
            }
        }
    }

    SUCCESS
}

fn clock_init_clocks() -> u32 {
    let mut i = 48i32;
    while i > 0 {
        unsafe {
            let values = if crate::platforms::device_is_ipod_touch_4g() {
                &CLOCK_INIT_VALUES_IPOD_TOUCH_4G
            } else {
                &CLOCK_INIT_VALUES
            };
            if i == 48 {
                write_reg(0, CLOCK_CON_BASE, values[0]);
                i -= 1;
                continue;
            }

            write_reg(
                0,
                CLOCK_CON_BASE + (i as u32) * 4,
                values[i as usize],
            );
        }
        i -= 1;
    }

    SUCCESS
}

fn clock_con_div(conf: u32, divider_index: u32) -> u32 {
    let div = &CLOCK_DIVIDERS[divider_index as usize];
    (conf & div.mask) >> div.shift
}

fn clock_frequency(_clock: u32) -> u32 {
    if _clock >= CLOCKS.len() as u32 {
        return 0;
    }

    let clk = &CLOCKS[_clock as usize];
    if clk.reg != 0 {
        let conf = unsafe { read_reg(0, clk.reg) };
        let src = get_bits(conf, 28, 2) as usize;
        let mut freq = unsafe { CALCULATED_FREQUENCY_TABLE[clk.sources[src] as usize] };

        if clk.divider != 0 {
            let div = clock_con_div(conf, clk.divider);
            if div != 0 {
                let mul = if _clock == 5 { 4 } else { 1 };
                freq = (mul * freq) / div;
            } else {
                freq = 0;
            }
        }

        freq
    } else {
        0
    }
}

pub fn clock_get_divisor(_clock: u32) -> u32 {
    if _clock >= CLOCKS.len() as u32 {
        return 0;
    }

    let clk = &CLOCKS[_clock as usize];
    if clk.reg == 0 {
        return 0;
    }

    if clk.divider == 0 {
        return 1;
    }

    let conf = unsafe { read_reg(0, clk.reg) };
    clock_con_div(conf, clk.divider)
}

pub fn clock_set_divisor(_clock: u32, _div: u32) -> u32 {
    if _clock >= CLOCKS.len() as u32 {
        return EINVAL;
    }

    let clk = &CLOCKS[_clock as usize];
    if clk.reg == 0 {
        return EINVAL;
    }

    let div = &CLOCK_DIVIDERS[clk.divider as usize];

    let conf = unsafe {
        let old = read_reg(0, clk.reg);
        let mut conf = old & !div.mask;
        conf |= (_div << div.shift) & div.mask;
        write_reg(0, clk.reg, conf);
        conf
    };

    let freq = clock_frequency(_clock);
    unsafe {
        CALCULATED_FREQUENCY_TABLE[_clock as usize] = freq;
    }

    util::buffer_printf(&format!(
        "clocks: Reconfigured clock {} to {}. (0x{:08x})\n",
        _clock, freq, conf
    ));

    SUCCESS
}

fn clock_calculate_frequencies() {
    unsafe {
        CALCULATED_FREQUENCY_TABLE[0] = 24_000_000;
        CALCULATED_FREQUENCY_TABLE[1] = calculate_pll_frequency(0);
        CALCULATED_FREQUENCY_TABLE[2] = calculate_pll_frequency(1);
        CALCULATED_FREQUENCY_TABLE[3] = calculate_pll_frequency(2);
        CALCULATED_FREQUENCY_TABLE[4] = calculate_pll_frequency(3);

        for i in 5..55 {
            CALCULATED_FREQUENCY_TABLE[i] = clock_frequency(i as u32);
        }
    }
}

pub fn clock_setup() -> u32 {
    if false {
        clock_reset();
        let _ = clock_init_perf();

        let _ = crate::error::chain_fail(clock_setup_pll(0, 6, 200, 1));
        let _ = crate::error::chain_fail(clock_setup_pll(1, 6, 125, 1));
        let _ = crate::error::chain_fail(clock_setup_pll(2, 4, 171, 1));
        let _ = crate::error::chain_fail(clock_setup_pll(3, 2, 64, 5));
    }

    let _ = clock_init_clocks();
    clock_calculate_frequencies();

    unsafe {
        clock_freq_multiplier = get_bits(read_reg(0, CLOCK_CPUFREQ), 0, 5);
        match clock_freq_multiplier {
            2 => CPU_clock_setting = 1,
            4 => CPU_clock_setting = 2,
            _ => CPU_clock_setting = 0,
        }

        TicksPerSec = CALCULATED_FREQUENCY_TABLE[0];
    }
    SUCCESS
}

pub fn set_CPU_clockconfig(_mode: u32) {
    let mut mode = _mode;
    let setting;
    unsafe {
        match mode {
            1 => {
                // 1/2
                setting = 4;
                clock_freq_multiplier = 2;
            }
            2 => {
                // 1/4
                setting = 4;
                clock_freq_multiplier = 4;
            }
            3 => {
                // 6/10
                if CPU_clock_setting == 0 {
                    return;
                }
                setting = 1;
                clock_freq_multiplier = 4;
            }
            _ => {
                // 1
                setting = 4;
                clock_freq_multiplier = 1;
                mode = 0;
            }
        }
        CPU_clock_setting = mode;
        let v = read_reg(0, CLOCK_CPUFREQ);
        write_reg(
            0,
            CLOCK_CPUFREQ,
            (v & 0xFFFF_E0E0) | clock_freq_multiplier | (setting << 8),
        );
    }
}

pub fn register_commands() {
    fn cmd_enable_all_clocks(_argv: &[String]) -> u32 {
        for i in 0..=CLOCK_GATE_MAX {
            clock_gate_switch(i, ON);
        }
        SUCCESS
    }

    fn cmd_frequencies(_argv: &[String]) -> u32 {
        for i in 0..NUM_PLL as u32 {
            util::buffer_printf(&format!(
                "clocks: PLL{} {}.\n",
                i,
                calculate_pll_frequency(i)
            ));
        }

        unsafe {
            for i in 0..55usize {
                util::buffer_printf(&format!(
                    "clocks: clock {} {}.\n",
                    i, CALCULATED_FREQUENCY_TABLE[i]
                ));
            }
        }

        SUCCESS
    }

    crate::commands::register_command(crate::commands::OpibCommand {
        name: "enable_all_clocks",
        description: "Enable all clock-gates, for debugging.",
        routine: cmd_enable_all_clocks,
    });
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "frequencies",
        description: "Print clock frequencies.",
        routine: cmd_frequencies,
    });
}
