//! Port of `plat-s5l8900/timer.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;
use super::clock::clock_gate_switch;
use super::interrupt::interrupt_install;
use super::interrupt::interrupt_enable;
use crate::platforms::mmio::{read_reg, write_reg};
use core::sync::atomic::{AtomicU32, Ordering};

pub const TIMER_SEPARATOR: usize = 4;
pub const USEC_PER_SEC: u64 = 1_000_000;

pub static HW_TIMERS: [TimerRegisters; NUM_TIMERS] = [
    TimerRegisters { config: TIMER + TIMER_0 + TIMER_CONFIG, state: TIMER + TIMER_0 + TIMER_STATE, count_buffer: TIMER + TIMER_0 + TIMER_COUNT_BUFFER, count_buffer2: TIMER + TIMER_0 + TIMER_COUNT_BUFFER2, prescaler: TIMER + TIMER_0 + TIMER_PRESCALER, cur_count: TIMER + TIMER_0 + TIMER_UNKNOWN3 },
    TimerRegisters { config: TIMER + TIMER_1 + TIMER_CONFIG, state: TIMER + TIMER_1 + TIMER_STATE, count_buffer: TIMER + TIMER_1 + TIMER_COUNT_BUFFER, count_buffer2: TIMER + TIMER_1 + TIMER_COUNT_BUFFER2, prescaler: TIMER + TIMER_1 + TIMER_PRESCALER, cur_count: TIMER + TIMER_1 + TIMER_UNKNOWN3 },
    TimerRegisters { config: TIMER + TIMER_2 + TIMER_CONFIG, state: TIMER + TIMER_2 + TIMER_STATE, count_buffer: TIMER + TIMER_2 + TIMER_COUNT_BUFFER, count_buffer2: TIMER + TIMER_2 + TIMER_COUNT_BUFFER2, prescaler: TIMER + TIMER_2 + TIMER_PRESCALER, cur_count: TIMER + TIMER_2 + TIMER_UNKNOWN3 },
    TimerRegisters { config: TIMER + TIMER_3 + TIMER_CONFIG, state: TIMER + TIMER_3 + TIMER_STATE, count_buffer: TIMER + TIMER_3 + TIMER_COUNT_BUFFER, count_buffer2: TIMER + TIMER_3 + TIMER_COUNT_BUFFER2, prescaler: TIMER + TIMER_3 + TIMER_PRESCALER, cur_count: TIMER + TIMER_3 + TIMER_UNKNOWN3 },
    TimerRegisters { config: TIMER + TIMER_4 + TIMER_CONFIG, state: TIMER + TIMER_4 + TIMER_STATE, count_buffer: TIMER + TIMER_4 + TIMER_COUNT_BUFFER, count_buffer2: TIMER + TIMER_4 + TIMER_COUNT_BUFFER2, prescaler: TIMER + TIMER_4 + TIMER_PRESCALER, cur_count: TIMER + TIMER_4 + TIMER_UNKNOWN3 },
    TimerRegisters { config: TIMER + TIMER_5 + TIMER_CONFIG, state: TIMER + TIMER_5 + TIMER_STATE, count_buffer: TIMER + TIMER_5 + TIMER_COUNT_BUFFER, count_buffer2: TIMER + TIMER_5 + TIMER_COUNT_BUFFER2, prescaler: TIMER + TIMER_5 + TIMER_PRESCALER, cur_count: TIMER + TIMER_5 + TIMER_UNKNOWN3 },
    TimerRegisters { config: TIMER + TIMER_6 + TIMER_CONFIG, state: TIMER + TIMER_6 + TIMER_STATE, count_buffer: TIMER + TIMER_6 + TIMER_COUNT_BUFFER, count_buffer2: TIMER + TIMER_6 + TIMER_COUNT_BUFFER2, prescaler: TIMER + TIMER_6 + TIMER_PRESCALER, cur_count: TIMER + TIMER_6 + TIMER_UNKNOWN3 },
    TimerRegisters { config: TIMER + TIMER_7 + TIMER_CONFIG, state: TIMER + TIMER_7 + TIMER_STATE, count_buffer: TIMER + TIMER_7 + TIMER_COUNT_BUFFER, count_buffer2: TIMER + TIMER_7 + TIMER_COUNT_BUFFER2, prescaler: TIMER + TIMER_7 + TIMER_PRESCALER, cur_count: TIMER + TIMER_7 + TIMER_UNKNOWN3 },
];

pub static mut TIMERS: [TimerInfo; NUM_TIMERS] = [
    TimerInfo { option6: false, divider: 0, unknown1: 0, handler1: None, handler2: None, handler3: None },
    TimerInfo { option6: false, divider: 0, unknown1: 0, handler1: None, handler2: None, handler3: None },
    TimerInfo { option6: false, divider: 0, unknown1: 0, handler1: None, handler2: None, handler3: None },
    TimerInfo { option6: false, divider: 0, unknown1: 0, handler1: None, handler2: None, handler3: None },
    TimerInfo { option6: false, divider: 0, unknown1: 0, handler1: None, handler2: None, handler3: None },
    TimerInfo { option6: false, divider: 0, unknown1: 0, handler1: None, handler2: None, handler3: None },
    TimerInfo { option6: false, divider: 0, unknown1: 0, handler1: None, handler2: None, handler3: None },
    TimerInfo { option6: false, divider: 0, unknown1: 0, handler1: None, handler2: None, handler3: None },
];

pub static TICKS_PER_SEC: AtomicU32 = AtomicU32::new(13_500_000);
pub fn ticks_per_sec() -> u32 { TICKS_PER_SEC.load(Ordering::Relaxed) }

pub static RTC_HAS_INIT: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
pub static mut RTC_HAS_INIT_C: i32 = 0;

fn timer_init_rtc() {
    unsafe {
        write_reg(TIMER, TIMER_UNKREG0, TIMER_UNKREG0_RESET1);
        write_reg(TIMER, TIMER_UNKREG2, TIMER_UNKREG2_RESET);
        write_reg(TIMER, TIMER_UNKREG1, TIMER_UNKREG1_RESET);
        write_reg(TIMER, TIMER_UNKREG4, TIMER_UNKREG4_RESET);
        write_reg(TIMER, TIMER_UNKREG3, TIMER_UNKREG3_RESET);
        write_reg(TIMER, TIMER_UNKREG0, TIMER_UNKREG0_RESET2);
    }
    RTC_HAS_INIT.store(true, Ordering::Relaxed);
    unsafe { RTC_HAS_INIT_C = 1; }
}

pub fn timer_setup() -> i32 {
    clock_gate_switch(TIMER_CLOCKGATE, ON);
    timer_stop_all();
    timer_init_rtc();
    for i in 0..NUM_TIMERS {
        timer_setup_clk(i as i32, 1, 2, 0);
    }
    interrupt_install(TIMER_IRQ as i32, timer_irq_handler, 1);
    interrupt_enable(TIMER_IRQ as i32);
    0
}

pub fn timer_init(
    timer_id: i32,
    interval: u32,
    interval2: u32,
    prescaler: u32,
    z: u32,
    option24: Boolean,
    option28: Boolean,
    option11: Boolean,
    option5: Boolean,
    interrupts: Boolean,
) -> i32 {
    if timer_id < 0 || timer_id as usize >= NUM_TIMERS {
        return -1;
    }
    let id = timer_id as usize;
    timer_on_off(timer_id, OFF);
    let mut config: u32 = if interrupts { 0x7000 } else { 0 };
    if id >= TIMER_SEPARATOR {
        config |= if option24 { 1 << 24 } else { 0 } | if option28 { 1 << 28 } else { 0 };
    }
    unsafe {
        config |= (TIMERS[id].divider << 8)
            | (z << 3)
            | if option5 { 1 << 5 } else { 0 }
            | if TIMERS[id].option6 { 1 << 6 } else { 0 }
            | if option11 { 1 << 11 } else { 0 };
        write_reg(0, HW_TIMERS[id].config, config);
        write_reg(0, HW_TIMERS[id].count_buffer, interval);
        write_reg(0, HW_TIMERS[id].count_buffer2, interval2);
        write_reg(0, HW_TIMERS[id].prescaler, prescaler);
        write_reg(0, HW_TIMERS[id].state, TIMER_STATE_MANUALUPDATE);
    }
    0
}

pub fn timer_setup_clk(timer_id: i32, type_: i32, divider: i32, unknown1: u32) -> i32 {
    if timer_id < 0 || timer_id as usize >= NUM_TIMERS {
        return -1;
    }
    let id = timer_id as usize;
    unsafe {
        if type_ == 2 {
            TIMERS[id].option6 = false;
            TIMERS[id].divider = 6;
        } else {
            TIMERS[id].option6 = type_ == 1;
            TIMERS[id].divider = match divider {
                1 => TIMER_DIVIDER1,
                2 => TIMER_DIVIDER2,
                4 => TIMER_DIVIDER4,
                16 => TIMER_DIVIDER16,
                64 => TIMER_DIVIDER64,
                _ => return -1,
            };
        }
        TIMERS[id].unknown1 = unknown1;
    }
    0
}

pub fn timer_stop_all() -> i32 {
    for i in 0..NUM_TIMERS {
        timer_on_off(i as i32, OFF);
    }
    timer_on_off(NUM_TIMERS as i32, OFF);
    0
}

pub fn timer_on_off(timer_id: i32, on_off: OnOff) -> i32 {
    if timer_id >= 0 && (timer_id as usize) < NUM_TIMERS {
        unsafe {
            let state = if on_off == ON { TIMER_STATE_START } else { TIMER_STATE_STOP };
            write_reg(0, HW_TIMERS[timer_id as usize].state, state);
        }
        0
    } else if timer_id == NUM_TIMERS as i32 {
        unsafe {
            if on_off == ON {
                let v = read_reg(TIMER, TIMER_UNKREG0);
                write_reg(TIMER, TIMER_UNKREG0, v & !0xF);
            } else {
                let v = read_reg(TIMER, TIMER_UNKREG0);
                write_reg(TIMER, TIMER_UNKREG0, v | 0xA);
            }
        }
        0
    } else {
        -1
    }
}

fn call_timer_handler(timer_id: usize, flags: u32) {
    unsafe {
        if flags & (1 << 2) != 0 {
            if let Some(h) = TIMERS[timer_id].handler1 {
                h();
            }
        }
        if flags & (1 << 1) != 0 {
            if let Some(h) = TIMERS[timer_id].handler3 {
                h();
            }
        }
        if flags & (1 << 0) != 0 {
            if let Some(h) = TIMERS[timer_id].handler2 {
                h();
            }
        }
    }
}

fn timer_irq_handler(_token: u32) {
    unsafe {
        let stat = read_reg(TIMER, TIMER_IRQSTAT);
        let _discard = read_reg(TIMER, TIMER_IRQLATCH);
        if stat & TIMER_SPECIALTIMER_BIT0 != 0 {
            let v = read_reg(TIMER, TIMER_UNKREG0);
            write_reg(TIMER, TIMER_UNKREG0, v | TIMER_SPECIALTIMER_BIT0);
        }
        if stat & TIMER_SPECIALTIMER_BIT1 != 0 {
            let v = read_reg(TIMER, TIMER_UNKREG0);
            write_reg(TIMER, TIMER_UNKREG0, v | TIMER_SPECIALTIMER_BIT1);
        }
        for i in TIMER_SEPARATOR..NUM_TIMERS {
            call_timer_handler(i, stat >> (8 * (NUM_TIMERS - i - 1)));
        }
        write_reg(TIMER, TIMER_IRQLATCH, stat);
    }
}

pub fn timer_get_system_microtime() -> u64 {
    let mut ticks = 0u64;
    let mut sec_divisor = 0u64;
    timer_get_rtc_ticks(&mut ticks, &mut sec_divisor);
    if sec_divisor == 0 {
        return crate::platforms::timer_common::host_microseconds();
    }
    (ticks.wrapping_mul(USEC_PER_SEC)) / sec_divisor
}

pub fn timer_get_rtc_ticks(ticks: &mut u64, sec_divisor: &mut u64) {
    #[cfg(target_arch = "arm")]
    {
        let mut ticks_high;
        let mut ticks_low;
        let mut ticks_high2;
        loop {
            unsafe {
                ticks_high = read_reg(TIMER, TIMER_TICKSHIGH);
                ticks_low = read_reg(TIMER, TIMER_TICKSLOW);
                ticks_high2 = read_reg(TIMER, TIMER_TICKSHIGH);
            }
            if ticks_high == ticks_high2 {
                break;
            }
        }
        *ticks = ((ticks_high as u64) << 32) | ticks_low as u64;
        *sec_divisor = TICKS_PER_SEC.load(Ordering::Relaxed) as u64;
    }
    #[cfg(not(target_arch = "arm"))]
    {
        // Simulated timer on host: use monotonic microsecond clock scaled to
        // the 13.5 MHz timebase.
        let us = crate::platforms::timer_common::host_microseconds();
        *ticks = us.wrapping_mul(13_500_000 as u64) / 1_000_000;
        *sec_divisor = 13_500_000 as u64;
    }
}

pub fn udelay(delay: u64) {
    if !RTC_HAS_INIT.load(Ordering::Relaxed) {
        #[cfg(not(target_arch = "arm"))]
        crate::platforms::timer_common::busy_delay(crate::platforms::timer_common::host_microseconds(), delay);
        return;
    }
    let start = timer_get_system_microtime();
    while timer_get_system_microtime().wrapping_sub(start) < delay {
        core::hint::spin_loop();
    }
}

pub fn has_elapsed(start_time: u64, elapsed_time: u64) -> i32 {
    if timer_get_system_microtime().wrapping_sub(start_time) >= elapsed_time { 1 } else { 0 }
}
