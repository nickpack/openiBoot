//! Port of `plat-s5l8900/vibrator-3G.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;
use super::timer::{ticks_per_sec, timer_init, timer_on_off, udelay};

pub fn vibrator_loop(frequency: i32, period: i32, time: i32) {
    if frequency > 0 {
        let mut prescaler = 1u32;
        let mut count = ticks_per_sec() / frequency as u32;
        while count > 0xFFFF {
            count >>= 1;
            prescaler <<= 1;
        }
        let count_on = (count * (100 - period) as u32) / 100;
        timer_init(vibrator_timer() as i32, count_on, count, prescaler - 1, 0, false, false, false, false, false);
        timer_on_off(vibrator_timer() as i32, ON);
    }
    udelay(time as u64);
    if frequency > 0 {
        vibrator_off();
    }
}

pub fn vibrator_once(time: i32) {
    if time == 0 {
        return;
    }
    let ticks = ticks_per_sec();
    let mut count = time as u32 * (ticks / 1_000_000);
    loop {
        let mut count_run = count;
        if count > ticks {
            count_run = ticks;
        }
        let mut prescaler = 1u32;
        while count_run > 0xFFFF {
            count_run >>= 1;
            prescaler <<= 1;
        }
        timer_init(vibrator_timer() as i32, 0, count_run, prescaler - 1, 0, false, false, false, true, false);
        timer_on_off(vibrator_timer() as i32, ON);
        if ticks > count {
            return;
        }
        count -= ticks;
        udelay(1_000_000);
    }
}

pub fn vibrator_off() {
    timer_init(vibrator_timer() as i32, 0, 1, 0, 0, false, false, true, false, false);
    timer_on_off(vibrator_timer() as i32, ON);
    timer_init(vibrator_timer() as i32, 0, 1, 0, 0, false, false, false, false, false);
}

pub fn register_commands() {
    fn cmd_loop(argv: &[String]) -> u32 {
        if argv.len() < 3 {
            crate::util::buffer_printf(&format!(
                "Usage: {} <frequency 1-12000000> <duty time in percent> <time vibrator on in ms>\r\n",
                argv[0]
            ));
            return crate::error::EINVAL;
        }
        let frequency = crate::util::parse_number_u32(&argv[1]) as i32;
        let period = crate::util::parse_number_u32(&argv[2]) as i32;
        let time = crate::util::parse_number_u32(&argv[3]) as i32 * 1000;
        crate::util::buffer_printf(&format!(
            "Turning on vibrator at frequency {} with {} percent duty time for {} microseconds.\r\n",
            frequency, period, time
        ));
        vibrator_loop(frequency, period, time);
        0
    }
    fn cmd_once(argv: &[String]) -> u32 {
        if argv.len() < 2 {
            crate::util::buffer_printf(&format!("Usage: {} <duration in ms>\r\n", argv[0]));
            return crate::error::EINVAL;
        }
        let time = crate::util::parse_number_u32(&argv[1]) as i32 * 1000;
        crate::util::buffer_printf(&format!("Turning on vibrator for {} microseconds.\r\n", time));
        vibrator_once(time);
        0
    }
    fn cmd_off(_argv: &[String]) -> u32 {
        crate::util::buffer_printf("Turning off vibrator.\r\n");
        vibrator_off();
        0
    }
    for (name, desc, routine) in [
        ("vibrator_loop", "turn the vibrator on in a loop", cmd_loop as crate::commands::CommandRoutine),
        ("vibrator_once", "vibrate once", cmd_once),
        ("vibrator_off", "turn the vibrator off", cmd_off),
    ] {
        crate::commands::register_command(crate::commands::OpibCommand { name, description: desc, routine });
    }
}
