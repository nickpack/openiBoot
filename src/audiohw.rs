//! Audio hardware front-end and null codec (port of `audiohw.c`,
//! `audiohw-null.c`, `includes/audiocodec.h`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::error::*;
use crate::util;

#[derive(Clone, Copy, Debug)]
pub struct SoundSettingsInfo {
    pub unit: &'static str,
    pub numdecimals: i8,
    pub steps: i8,
    pub minval: i16,
    pub maxval: i16,
    pub defaultval: i16,
}

pub const SOUND_VOLUME: usize = 0;
pub const SOUND_BASS: usize = 1;
pub const SOUND_TREBLE: usize = 2;
pub const SOUND_BALANCE: usize = 3;
pub const SOUND_CHANNELS: usize = 4;
pub const SOUND_STEREO_WIDTH: usize = 5;
pub const SOUND_BASS_CUTOFF: usize = 6;
pub const SOUND_TREBLE_CUTOFF: usize = 7;

pub static AUDIOHW_SETTINGS: [SoundSettingsInfo; 8] = [
    SoundSettingsInfo { unit: "dB", numdecimals: 0, steps: 1, minval: -57, maxval: 6, defaultval: -25 },
    SoundSettingsInfo { unit: "dB", numdecimals: 0, steps: 1, minval: -12, maxval: 12, defaultval: 0 },
    SoundSettingsInfo { unit: "dB", numdecimals: 0, steps: 1, minval: -12, maxval: 12, defaultval: 0 },
    SoundSettingsInfo { unit: "%", numdecimals: 0, steps: 1, minval: -100, maxval: 100, defaultval: 0 },
    SoundSettingsInfo { unit: "", numdecimals: 0, steps: 1, minval: 0, maxval: 5, defaultval: 0 },
    SoundSettingsInfo { unit: "%", numdecimals: 0, steps: 5, minval: 0, maxval: 250, defaultval: 100 },
    SoundSettingsInfo { unit: "", numdecimals: 0, steps: 1, minval: 1, maxval: 4, defaultval: 1 },
    SoundSettingsInfo { unit: "", numdecimals: 0, steps: 1, minval: 1, maxval: 4, defaultval: 1 },
];

/// Whether a concrete S5L8900 codec driver is active. Other SoCs use the
/// original `audiohw-null.c` stub behaviour.
fn s5l8900_codec() -> bool {
    matches!(crate::platforms::active_platform(), crate::platforms::Platform::S5l8900)
}

fn use_wm8991() -> bool {
    matches!(crate::platforms::active_device(), crate::platforms::Device::IPhone3G)
}

pub fn audiohw_init() {
    if s5l8900_codec() {
        if use_wm8991() {
            crate::platforms::s5l8900::wm8991::audiohw_init();
        } else {
            crate::platforms::s5l8900::wm8958::audiohw_init();
        }
    }
}

pub fn audiohw_postinit() {
    if s5l8900_codec() {
        if use_wm8991() {
            crate::platforms::s5l8900::wm8991::audiohw_postinit();
        } else {
            crate::platforms::s5l8900::wm8958::audiohw_postinit();
        }
    }
}

pub fn audiohw_play_pcm(addr_in: *const u8, size: u32, use_speaker: i32) {
    if s5l8900_codec() {
        if use_wm8991() {
            crate::platforms::s5l8900::wm8991::audiohw_play_pcm(addr_in, size, use_speaker);
        } else {
            crate::platforms::s5l8900::wm8958::audiohw_play_pcm(addr_in, size, use_speaker);
        }
    }
}

pub fn audiohw_set_headphone_vol(vol_l: i32, vol_r: i32) {
    if s5l8900_codec() {
        if use_wm8991() {
            crate::platforms::s5l8900::wm8991::audiohw_set_headphone_vol(vol_l, vol_r);
        } else {
            crate::platforms::s5l8900::wm8958::audiohw_set_headphone_vol(vol_l, vol_r);
        }
    }
}

pub fn audiohw_set_lineout_vol(vol_l: i32, vol_r: i32) {
    if s5l8900_codec() && !use_wm8991() {
        crate::platforms::s5l8900::wm8958::audiohw_set_lineout_vol(vol_l, vol_r);
    }
}

pub fn audiohw_set_aux_vol(vol_l: i32, vol_r: i32) {
    if s5l8900_codec() && !use_wm8991() {
        crate::platforms::s5l8900::wm8958::audiohw_set_aux_vol(vol_l, vol_r);
    }
}

pub fn audiohw_transfers_done() -> i32 {
    if s5l8900_codec() {
        if use_wm8991() {
            crate::platforms::s5l8900::wm8991::audiohw_transfers_done()
        } else {
            crate::platforms::s5l8900::wm8958::audiohw_transfers_done()
        }
    } else {
        1
    }
}

pub fn audiohw_pause() {
    if s5l8900_codec() {
        if use_wm8991() {
            crate::platforms::s5l8900::wm8991::audiohw_pause();
        } else {
            crate::platforms::s5l8900::wm8958::audiohw_pause();
        }
    }
}

pub fn audiohw_resume() {
    if s5l8900_codec() {
        if use_wm8991() {
            crate::platforms::s5l8900::wm8991::audiohw_resume();
        } else {
            crate::platforms::s5l8900::wm8958::audiohw_resume();
        }
    }
}

pub fn audiohw_get_position() -> u32 {
    if s5l8900_codec() {
        if use_wm8991() {
            crate::platforms::s5l8900::wm8991::audiohw_get_position()
        } else {
            crate::platforms::s5l8900::wm8958::audiohw_get_position()
        }
    } else {
        0
    }
}

pub fn audiohw_get_total() -> u32 {
    if s5l8900_codec() {
        if use_wm8991() {
            crate::platforms::s5l8900::wm8991::audiohw_get_total()
        } else {
            crate::platforms::s5l8900::wm8958::audiohw_get_total()
        }
    } else {
        0
    }
}

pub fn audiohw_mute(mute: i32) {
    if s5l8900_codec() {
        if use_wm8991() {
            crate::platforms::s5l8900::wm8991::audiohw_mute(mute);
        } else {
            crate::platforms::s5l8900::wm8958::audiohw_mute(mute);
        }
    }
}

pub fn audiohw_switch_normal_call(in_call: i32) {
    if s5l8900_codec() {
        if use_wm8991() {
            crate::platforms::s5l8900::wm8991::audiohw_switch_normal_call(in_call);
        } else {
            crate::platforms::s5l8900::wm8958::audiohw_switch_normal_call(in_call);
        }
    }
}

pub fn audiohw_set_speaker_vol(vol: i32) {
    if s5l8900_codec() {
        if use_wm8991() {
            crate::platforms::s5l8900::wm8991::audiohw_set_speaker_vol(vol);
        } else {
            crate::platforms::s5l8900::wm8958::audiohw_set_speaker_vol(vol);
        }
    }
}

fn cmd_audiohw_position(_argv: &[String]) -> u32 {
    util::buffer_printf(&format!(
        "playback position: {} / {}\r\n",
        audiohw_get_position(),
        audiohw_get_total()
    ));
    SUCCESS
}

fn cmd_audiohw_pause(_argv: &[String]) -> u32 {
    audiohw_pause();
    util::buffer_printf("Paused.\r\n");
    SUCCESS
}

fn cmd_audiohw_resume(_argv: &[String]) -> u32 {
    audiohw_resume();
    util::buffer_printf("Resumed.\r\n");
    SUCCESS
}

fn cmd_audiohw_transfers_done(_argv: &[String]) -> u32 {
    util::buffer_printf(&format!(
        "transfers done: {}\r\n",
        audiohw_transfers_done()
    ));
    SUCCESS
}

fn cmd_audiohw_play_pcm(argv: &[String]) -> u32 {
    if argv.len() < 3 {
        util::buffer_printf(&format!(
            "Usage: {} <address> <len> [use-headphones]\r\n",
            argv[0]
        ));
        return EINVAL;
    }
    let address = util::parse_number(&argv[1]) as u32;
    let len = util::parse_number(&argv[2]) as u32;
    let use_headphones = if argv.len() > 3 {
        util::parse_number(&argv[3]) as u32
    } else {
        0
    };
    if use_headphones != 0 {
        util::buffer_printf(&format!(
            "playing PCM 0x{:x} - 0x{:x} using headphones\r\n",
            address,
            address.wrapping_add(len)
        ));
        audiohw_play_pcm(address as *const u8, len, 0);
    } else {
        util::buffer_printf(&format!(
            "playing PCM 0x{:x} - 0x{:x} using speakers\r\n",
            address,
            address.wrapping_add(len)
        ));
        audiohw_play_pcm(address as *const u8, len, 1);
    }
    SUCCESS
}

fn cmd_audiohw_headphone_vol(argv: &[String]) -> u32 {
    if argv.len() < 2 {
        util::buffer_printf(&format!(
            "{} <left> [right] (between {} and {} dB)\r\n",
            argv[0],
            AUDIOHW_SETTINGS[SOUND_VOLUME].minval,
            AUDIOHW_SETTINGS[SOUND_VOLUME].maxval
        ));
        return EINVAL;
    }
    let left = util::parse_number(&argv[1]) as i32;
    let right = if argv.len() >= 3 {
        util::parse_number(&argv[2]) as i32
    } else {
        left
    };
    audiohw_set_headphone_vol(left, right);
    util::buffer_printf(&format!(
        "Set headphone volumes to: {} / {}\r\n",
        left, right
    ));
    SUCCESS
}

fn cmd_audiohw_speaker_vol(argv: &[String]) -> u32 {
    if argv.len() < 2 {
        util::buffer_printf(&format!(
            "{} <loudspeaker volume> (between 0 and 100)\r\n",
            argv[0]
        ));
        return EINVAL;
    }
    let vol = util::parse_number(&argv[1]) as i32;
    audiohw_set_speaker_vol(vol);
    util::buffer_printf(&format!("Set speaker volume to: {}\r\n", vol));
    SUCCESS
}

pub fn register_commands() {
    crate::commands::register_commands(&[
        crate::commands::OpibCommand {
            name: "audiohw_position",
            description: "print the playback position",
            routine: cmd_audiohw_position,
        },
        crate::commands::OpibCommand {
            name: "audiohw_pause",
            description: "pause playback",
            routine: cmd_audiohw_pause,
        },
        crate::commands::OpibCommand {
            name: "audiohw_resume",
            description: "resume playback",
            routine: cmd_audiohw_resume,
        },
        crate::commands::OpibCommand {
            name: "audiohw_transfers_done",
            description: "display how many times the audio buffer has been played",
            routine: cmd_audiohw_transfers_done,
        },
        crate::commands::OpibCommand {
            name: "audiohw_play_pcm",
            description: "queue some PCM data for playback",
            routine: cmd_audiohw_play_pcm,
        },
        crate::commands::OpibCommand {
            name: "audiohw_headphone_vol",
            description: "set the headphone volume",
            routine: cmd_audiohw_headphone_vol,
        },
        crate::commands::OpibCommand {
            name: "audiohw_speaker_vol",
            description: "set the speaker volume",
            routine: cmd_audiohw_speaker_vol,
        },
    ]);
}
