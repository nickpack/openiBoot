//! Port of `plat-a4/timer.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;
use crate::platforms::mmio::{read_reg, write_reg};

pub const uSecPerSec: u64 = 1_000_000;

pub const HW_TIMERS: [TimerRegisters; NUM_TIMERS] = [
    TimerRegisters { config: TIMER + TIMER_0 + TIMER_CONFIG, state: TIMER + TIMER_0 + TIMER_STATE, count_buffer: TIMER + TIMER_0 + TIMER_COUNT_BUFFER, count_buffer2: TIMER + TIMER_0 + TIMER_COUNT_BUFFER2, prescaler: TIMER + TIMER_0 + TIMER_PRESCALER, cur_count: TIMER + TIMER_0 + TIMER_UNKNOWN3 },
    TimerRegisters { config: TIMER + TIMER_1 + TIMER_CONFIG, state: TIMER + TIMER_1 + TIMER_STATE, count_buffer: TIMER + TIMER_1 + TIMER_COUNT_BUFFER, count_buffer2: TIMER + TIMER_1 + TIMER_COUNT_BUFFER2, prescaler: TIMER + TIMER_1 + TIMER_PRESCALER, cur_count: TIMER + TIMER_1 + TIMER_UNKNOWN3 },
    TimerRegisters { config: TIMER + TIMER_2 + TIMER_CONFIG, state: TIMER + TIMER_2 + TIMER_STATE, count_buffer: TIMER + TIMER_2 + TIMER_COUNT_BUFFER, count_buffer2: TIMER + TIMER_2 + TIMER_COUNT_BUFFER2, prescaler: TIMER + TIMER_2 + TIMER_PRESCALER, cur_count: TIMER + TIMER_2 + TIMER_UNKNOWN3 },
    TimerRegisters { config: TIMER + TIMER_3 + TIMER_CONFIG, state: TIMER + TIMER_3 + TIMER_STATE, count_buffer: TIMER + TIMER_3 + TIMER_COUNT_BUFFER, count_buffer2: TIMER + TIMER_3 + TIMER_COUNT_BUFFER2, prescaler: TIMER + TIMER_3 + TIMER_PRESCALER, cur_count: TIMER + TIMER_3 + TIMER_UNKNOWN3 },
    TimerRegisters { config: TIMER + TIMER_4 + TIMER_CONFIG, state: TIMER + TIMER_4 + TIMER_STATE, count_buffer: TIMER + TIMER_4 + TIMER_COUNT_BUFFER, count_buffer2: TIMER + TIMER_4 + TIMER_COUNT_BUFFER2, prescaler: TIMER + TIMER_4 + TIMER_PRESCALER, cur_count: TIMER + TIMER_4 + TIMER_UNKNOWN3 },
    TimerRegisters { config: TIMER + TIMER_5 + TIMER_CONFIG, state: TIMER + TIMER_5 + TIMER_STATE, count_buffer: TIMER + TIMER_5 + TIMER_COUNT_BUFFER, count_buffer2: TIMER + TIMER_5 + TIMER_COUNT_BUFFER2, prescaler: TIMER + TIMER_5 + TIMER_PRESCALER, cur_count: TIMER + TIMER_5 + TIMER_UNKNOWN3 },
    TimerRegisters { config: TIMER + TIMER_6 + TIMER_CONFIG, state: TIMER + TIMER_6 + TIMER_STATE, count_buffer: TIMER + TIMER_6 + TIMER_COUNT_BUFFER, count_buffer2: TIMER + TIMER_6 + TIMER_COUNT_BUFFER2, prescaler: TIMER + TIMER_6 + TIMER_PRESCALER, cur_count: TIMER + TIMER_6 + TIMER_UNKNOWN3 },
];

impl TimerInfo {
    pub const fn const_default() -> Self {
        TimerInfo {
            option6: false,
            divider: 0,
            unknown1: 0,
            handler1: None,
            handler2: None,
            handler3: None,
        }
    }
}

pub static mut TIMERS: [TimerInfo; NUM_TIMERS] = [TimerInfo::const_default(); NUM_TIMERS];

pub static mut RTC_HAS_INIT: bool = false;

pub fn timer_setup() -> i32 {
    unsafe {
        // Let's just assume this is timer setup...
        write_reg(0, 0xBF500004, read_reg(0, 0xBF500004) | 0x8000_0000);

        write_reg(0, 0xBF101218, 0x00EF_0000);
        write_reg(0, 0xBF10121C, 0xFC02_0408);
        write_reg(0, 0xBF101220, 0x027C_0011);
        write_reg(0, 0xBF101228, 0x0183_0006);
        write_reg(0, 0xBF101230, 0x012F_0006);
        write_reg(0, 0xBF101224, 0x0002_0404);
        write_reg(0, 0xBF10122C, 0x0002_0404);
        write_reg(0, 0xBF101234, 0x0002_0409);
        write_reg(0, 0xBF101200, 0);
        write_reg(0, 0xBF101000, 0x3F);
    }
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
    if timer_id >= NUM_TIMERS as i32 || timer_id < 0 {
        return -1;
    }

    /* need to turn it off, since we're messing with the settings */
    timer_on_off(timer_id, OFF);

    let mut config = if interrupts { 0x7000 } else { 0 };

    /* these two options are only supported on timers 4, 5, 6 */
    if timer_id >= TIMER_Separator as i32 {
        config |= (if option24 { 1 << 24 } else { 0 }) | (if option28 { 1 << 28 } else { 0 });
    }

    /* set the rest of the options */
    unsafe {
        let info = &TIMERS[timer_id as usize];
        config |= (info.divider << 8)
            | (z << 3)
            | (if option5 { 1 << 5 } else { 0 })
            | (if info.option6 { 1 << 6 } else { 0 })
            | (if option11 { 1 << 11 } else { 0 });

        let hw = &HW_TIMERS[timer_id as usize];
        write_reg(0, hw.config, config);
        write_reg(0, hw.count_buffer, interval);
        write_reg(0, hw.count_buffer2, interval2);
        write_reg(0, hw.prescaler, prescaler);

        // apply the settings
        write_reg(0, hw.state, TIMER_STATE_MANUALUPDATE);
    }

    0
}

pub fn timer_setup_clk(timer_id: i32, type_: i32, divider: i32, unknown1: u32) -> i32 {
    if timer_id < 0 || timer_id >= NUM_TIMERS as i32 {
        return -1;
    }
    let id = timer_id as usize;
    unsafe {
        if type_ == 2 {
            TIMERS[id].option6 = false;
            TIMERS[id].divider = 6;
        } else {
            TIMERS[id].option6 = type_ == 1;

            /* translate divider into divider code */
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
            write_reg(
                0,
                HW_TIMERS[timer_id as usize].state,
                if on_off == ON {
                    TIMER_STATE_START
                } else {
                    TIMER_STATE_STOP
                },
            );
        }
        0
    } else if timer_id == NUM_TIMERS as i32 {
        unsafe {
            let v = read_reg(TIMER, TIMER_UNKREG0);
            if on_off == ON {
                // clear bits 0, 1, 2, 3
                write_reg(TIMER, TIMER_UNKREG0, v & !0xF);
            } else {
                // set bits 1, 3
                write_reg(TIMER, TIMER_UNKREG0, v | 0xA);
            }
        }
        0
    } else {
        /* invalid timer id */
        -1
    }
}

pub fn timer_get_system_microtime() -> u64 {
    let mut ticks = 0u64;
    let mut sec_divisor = 0u64;

    timer_get_rtc_ticks(&mut ticks, &mut sec_divisor);
    if sec_divisor == 0 {
        return crate::platforms::timer_common::host_microseconds();
    }
    ticks.wrapping_mul(uSecPerSec) / sec_divisor
}

pub fn timer_get_rtc_ticks(ticks: &mut u64, sec_divisor: &mut u64) {
    #[cfg(target_arch = "arm")]
    {
        let mut ticks_high;
        let mut ticks_low;
        let mut ticks_high2;

        /* try to get a good read where the lower bits remain the same after reading the higher bits */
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
        *sec_divisor = super::clock::ticks_per_sec() as u64;
    }
    #[cfg(not(target_arch = "arm"))]
    {
        let us = crate::platforms::timer_common::host_microseconds();
        let tps = {
            let t = unsafe { super::clock::TicksPerSec };
            if t == 0 { 24_000_000u64 } else { t as u64 }
        };
        *ticks = us.wrapping_mul(tps) / 1_000_000;
        *sec_divisor = tps;
    }
}

pub fn udelay(delay: u64) {
    if !unsafe { RTC_HAS_INIT } {
        #[cfg(not(target_arch = "arm"))]
        crate::platforms::timer_common::busy_delay(
            crate::platforms::timer_common::host_microseconds(),
            delay,
        );
        return;
    }

    let start_time = timer_get_system_microtime();

    // loop while elapsed time is less than requested delay
    while timer_get_system_microtime().wrapping_sub(start_time) < delay {
        core::hint::spin_loop();
    }
}

pub fn has_elapsed(start_time: u64, elapsed_time: u64) -> i32 {
    if timer_get_system_microtime().wrapping_sub(start_time) >= elapsed_time {
        1
    } else {
        0
    }
}

pub fn register_commands() {}
