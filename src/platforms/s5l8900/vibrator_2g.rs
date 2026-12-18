//! Port of `plat-s5l8900/vibrator-2G.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::drivers::radio_pmb8876::radio::{radio_read, radio_write};

fn radio_write_str(s: &str) -> i32 {
    radio_write(s)
}

fn radio_read_buf(buf: &mut [u8]) -> i32 {
    radio_read(buf, buf.len() as i32)
}

pub fn vibrator_loop(frequency: i32, period: i32, time_on: i32) {
    let buf = format!("at+xdrv=4,0,2,{},{},{}\r\n", frequency, period, time_on);
    radio_write_str(&buf);
    let mut response = [0u8; 100];
    radio_read_buf(&mut response);
}

pub fn vibrator_once(frequency: i32, time: i32) {
    let buf = format!("at+xdrv=4,0,1,{},{},{}\r\n", frequency, time + 1, time);
    radio_write_str(&buf);
    let mut response = [0u8; 100];
    radio_read_buf(&mut response);
}

pub fn vibrator_off() {
    radio_write_str("at+xdrv=4,0,0,0,0,0\r\n");
    let mut response = [0u8; 100];
    radio_read_buf(&mut response);
}

pub fn register_commands() {
    fn cmd_loop(argv: &[String]) -> u32 {
        if argv.len() < 4 {
            crate::util::buffer_printf(&format!(
                "Usage: {} <frequency 1-12> <period in ms> <time vibrator on during cycle in ms>\r\n",
                argv[0]
            ));
            return crate::error::EINVAL;
        }
        let frequency = crate::util::parse_number_u32(&argv[1]) as i32;
        let period = crate::util::parse_number_u32(&argv[2]) as i32;
        let time_on = crate::util::parse_number_u32(&argv[3]) as i32;
        crate::util::buffer_printf(&format!(
            "Turning on vibrator at frequency {} in a {} ms cycle with {} duty time.\r\n",
            frequency, period, time_on
        ));
        vibrator_loop(frequency, period, time_on);
        0
    }
    fn cmd_once(argv: &[String]) -> u32 {
        if argv.len() < 3 {
            crate::util::buffer_printf(&format!("Usage: {} <frequency 1-12> <duration in ms>\r\n", argv[0]));
            return crate::error::EINVAL;
        }
        let frequency = crate::util::parse_number_u32(&argv[1]) as i32;
        let time = crate::util::parse_number_u32(&argv[2]) as i32;
        crate::util::buffer_printf(&format!(
            "Turning on vibrator at frequency {} for {} ms.\r\n",
            frequency, time
        ));
        vibrator_once(frequency, time);
        0
    }
    fn cmd_off(_argv: &[String]) -> u32 {
        crate::util::buffer_printf("Turning off vibrator.\r\n");
        vibrator_off();
        crate::error::EINVAL
    }
    for (name, desc, routine) in [
        ("vibrator_loop", "turn the vibrator on in a loop", cmd_loop as crate::commands::CommandRoutine),
        ("vibrator_once", "vibrate once", cmd_once),
        ("vibrator_off", "turn the vibrator off", cmd_off),
    ] {
        crate::commands::register_command(crate::commands::OpibCommand { name, description: desc, routine });
    }
}
