//! Port of `plat-s5l8900/piezo.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;
use super::timer::{ticks_per_sec, timer_init, timer_on_off, udelay};

const NOTES: [i32; 12] = [2093, 2217, 2349, 2489, 2637, 2794, 2960, 3136, 3322, 3520, 3729, 3951];

pub fn piezo_buzz(hertz: i32, microseconds: u32) {
    if hertz > 0 {
        let mut prescaler = 1u32;
        let mut count = ticks_per_sec() / hertz as u32;
        while count > 0xFFFF {
            count >>= 1;
            prescaler <<= 1;
        }
        timer_init(piezo_timer() as i32, count >> 1, count, prescaler - 1, 0, false, false, false, false, false);
        timer_on_off(piezo_timer() as i32, crate::platforms::types::ON);
    }
    udelay(microseconds as u64);
    if hertz > 0 {
        timer_on_off(piezo_timer() as i32, crate::platforms::types::OFF);
    }
}

fn note_frequency(note: char, octave: i32, is_flat: bool, is_sharp: bool) -> i32 {
    if is_flat && is_sharp {
        return -1;
    }
    if !(0..=6).contains(&octave) {
        return -1;
    }
    let idx = match note {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return -1,
    };
    if is_flat && note == 'C' {
        return -1;
    }
    if is_sharp && note == 'B' {
        return -1;
    }
    let mut idx = idx;
    if is_flat {
        idx = (idx - 1 + 12) % 12;
    }
    if is_sharp {
        idx = (idx + 1) % 12;
    }
    NOTES[idx as usize] / (1 << (6 - octave))
}

fn tempo_to_duration(tempo: i32) -> u32 {
    60_000_000u32 / tempo.max(1) as u32
}

pub fn piezo_play(command: &str) {
    let bytes = command.as_bytes();
    let mut pos = 0usize;
    let mut octave = 3i32;
    let mut tempo = tempo_to_duration(120);
    let mut duration = tempo;
    let mut mode = 0i32;
    let peek = |pos: usize| -> u8 { bytes.get(pos).copied().unwrap_or(0) };
    let read_num = |pos: &mut usize| -> Option<i32> {
        if !(*pos < bytes.len() && bytes[*pos].is_ascii_digit()) {
            return None;
        }
        let mut a = (bytes[*pos] - b'0') as i32;
        *pos += 1;
        if *pos < bytes.len() && bytes[*pos].is_ascii_digit() {
            a = a * 10 + (bytes[*pos] - b'0') as i32;
            *pos += 1;
        }
        Some(a)
    };

    while pos < bytes.len() {
        let c = bytes[pos];
        let frequency;
        let mut cur_duration = duration;
        if c == b'O' || c == b'o' {
            pos += 1;
            octave = peek(pos) as i32 - '0' as i32;
            pos += 1;
            if !(0..=6).contains(&octave) {
                return;
            }
            continue;
        } else if c == b'<' {
            octave -= 1;
            pos += 1;
            if !(0..=6).contains(&octave) {
                return;
            }
            continue;
        } else if c == b'>' {
            octave += 1;
            pos += 1;
            if !(0..=6).contains(&octave) {
                return;
            }
            continue;
        } else if c == b'N' || c == b'n' {
            pos += 1;
            let a = match read_num(&mut pos) { Some(v) => v, None => return };
            if !(0..=84).contains(&a) {
                return;
            }
            if a == 0 {
                frequency = 0;
            } else {
                let xnote = (a - 1) % 12;
                let xoctave = (a - 1) / 12;
                frequency = NOTES[xnote as usize] / (1 << (6 - xoctave));
            }
        } else if c == b'L' || c == b'l' {
            pos += 1;
            let a = match read_num(&mut pos) { Some(v) => v, None => return };
            if !(1..=64).contains(&a) {
                return;
            }
            duration = (tempo * 4) / a as u32;
            continue;
        } else if c == b'P' || c == b'p' {
            pos += 1;
            let a = match read_num(&mut pos) { Some(v) => v, None => return };
            if !(1..=64).contains(&a) {
                return;
            }
            udelay(((tempo * 4) / a as u32) as u64);
            continue;
        } else if c == b'T' || c == b't' {
            pos += 1;
            let mut a = match read_num(&mut pos) { Some(v) => v, None => return };
            if pos < bytes.len() && bytes[pos].is_ascii_digit() {
                a = a * 10 + (bytes[pos] - b'0') as i32;
                pos += 1;
            }
            if !(32..=255).contains(&a) {
                return;
            }
            tempo = tempo_to_duration(a);
            duration = tempo;
            continue;
        } else if c.is_ascii_alphabetic() && (c as char).to_ascii_uppercase() <= 'G' {
            let mut is_flat = false;
            let mut is_sharp = false;
            let note = (c as char).to_ascii_uppercase();
            pos += 1;
            if peek(pos) == b'#' || peek(pos) == b'+' {
                is_sharp = true;
                pos += 1;
            } else if peek(pos) == b'-' {
                is_flat = true;
                pos += 1;
            }
            frequency = note_frequency(note, octave, is_flat, is_sharp);
            if frequency < 0 {
                return;
            }
        } else if c == b'M' || c == b'm' {
            pos += 1;
            match peek(pos) {
                b'N' | b'n' => mode = 0,
                b'L' | b'l' => mode = 1,
                b'S' | b's' => mode = 2,
                _ => {}
            }
            pos += 1;
            continue;
        } else {
            pos += 1;
            continue;
        }

        if peek(pos) == b'.' {
            cur_duration = (cur_duration * 3) / 2;
            pos += 1;
        }
        match mode {
            1 => piezo_buzz(frequency, cur_duration),
            0 => {
                piezo_buzz(frequency, (cur_duration * 7) / 8);
                udelay((cur_duration / 8) as u64);
            }
            _ => {
                piezo_buzz(frequency, (cur_duration * 3) / 4);
                udelay((cur_duration / 4) as u64);
            }
        }
    }
}

pub fn register_commands() {
    fn cmd_buzz(argv: &[String]) -> u32 {
        if argv.len() < 2 {
            crate::util::buffer_printf(&format!(
                "Usage: {} <frequency in hertz> [duration in milliseconds]\r\n",
                argv[0]
            ));
            return crate::error::EINVAL;
        }
        let frequency = crate::util::parse_number_u32(&argv[1]) as i32;
        let duration = if argv.len() > 2 {
            crate::util::parse_number_u32(&argv[2]) * 1000
        } else {
            1_000_000
        };
        piezo_buzz(frequency, duration);
        crate::util::buffer_printf(&format!("{} hz for {} microseconds: done.\r\n", frequency, duration));
        0
    }
    fn cmd_play(argv: &[String]) -> u32 {
        if argv.len() < 2 {
            crate::util::buffer_printf(&format!(
                "Usage: {} <frequency in hertz> [duration in milliseconds]\r\n",
                argv[0]
            ));
            return crate::error::EINVAL;
        }
        crate::util::buffer_printf(&format!("playing string \"{}\"\r\n", argv[1]));
        piezo_play(&argv[1]);
        crate::util::buffer_printf("done\r\n");
        0
    }
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "buzz",
        description: "use the piezo buzzer",
        routine: cmd_buzz,
    });
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "play",
        description: "play notes using piezo bytes",
        routine: cmd_play,
    });
}
