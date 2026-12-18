//! Port of `plat-s5l8900/wm8958.c` (WM8985 codec driver).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::clock_gate_switch;
use super::dma::{dma_finish, dma_pause, dma_perform, dma_request, dma_resume, dma_srcpos};
use super::i2c::{i2c_tx, I2CError};
use super::platform::*;
use crate::arch_arm::asmhelpers::{clean_and_invalidate_cpu_data_cache, clean_cpu_data_cache};
use crate::platforms::mmio::write_reg;
use crate::platforms::types::ON;

pub const VOLUME_MIN: i32 = -890;

pub const RESET: i32 = 0x00;
pub const PWRMGMT1: i32 = 0x01;
pub const PWRMGMT2: i32 = 0x02;
pub const PWRMGMT3: i32 = 0x03;
pub const AINTFCE: i32 = 0x04;
pub const COMPAND: i32 = 0x05;
pub const CLKGEN: i32 = 0x06;
pub const SRATECTRL: i32 = 0x07;
pub const GPIOCTL: i32 = 0x08;
pub const JACKDETECT0: i32 = 0x09;
pub const DACCTRL: i32 = 0x0a;
pub const LDACVOL: i32 = 0x0b;
pub const RDACVOL: i32 = 0x0c;
pub const JACKDETECT1: i32 = 0x0d;
pub const ADCCTL: i32 = 0x0e;
pub const LADCVOL: i32 = 0x0f;
pub const RADCVOL: i32 = 0x10;
pub const EQ1: i32 = 0x12;
pub const EQ2: i32 = 0x13;
pub const EQ3: i32 = 0x14;
pub const EQ4: i32 = 0x15;
pub const EQ5: i32 = 0x16;
pub const EQ_GAIN_MASK: u32 = 0x001f;
pub const EQ_CUTOFF_MASK: u32 = 0x0060;
const CLASSDCTL: i32 = 0x17;
const DACLIMIT1: i32 = 0x18;
const DACLIMIT2: i32 = 0x19;
const NOTCH1: i32 = 0x1b;
const NOTCH2: i32 = 0x1c;
const NOTCH3: i32 = 0x1d;
const NOTCH4: i32 = 0x1e;
const ALCCTL1: i32 = 0x20;
const ALCCTL2: i32 = 0x21;
const ALCCTL3: i32 = 0x22;
const NOISEGATE: i32 = 0x23;
const PLLN: i32 = 0x24;
const PLLK1: i32 = 0x25;
const PLLK2: i32 = 0x26;
const PLLK3: i32 = 0x27;
const THREEDCTL: i32 = 0x29;
const OUT4ADC: i32 = 0x2a;
const BEEPCTRL: i32 = 0x2b;
const INCTRL: i32 = 0x2c;
const LINPGAGAIN: i32 = 0x2d;
const RINPGAGAIN: i32 = 0x2e;
const LADCBOOST: i32 = 0x2f;
const RADCBOOST: i32 = 0x30;
const OUTCTRL: i32 = 0x31;
const LOUTMIX: i32 = 0x32;
const ROUTMIX: i32 = 0x33;
const LOUT1VOL: i32 = 0x34;
const ROUT1VOL: i32 = 0x35;
const LOUT2VOL: i32 = 0x36;
const ROUT2VOL: i32 = 0x37;
const OUT3MIX: i32 = 0x38;
const OUT4MIX: i32 = 0x39;
const BIASCTL: i32 = 0x3d;
const WMREG_3E: i32 = 0x3e;

pub static mut PCM_BUFFER: *const u8 = core::ptr::null();
pub static mut PCM_BUFFER_SIZE: u32 = 0;
pub static mut DMA_CONTROLLER: i32 = -1;
pub static mut DMA_CHANNEL: i32 = -1;
static mut TRANSFERS_DONE: i32 = 0;
static mut STOP_TRANSFERS: i32 = 0;
pub static mut EQ1_REG: u32 = 0;
pub static mut EQ5_REG: u32 = 0;

#[inline]
pub fn eq_gain_value(x: i32) -> u32 { (-x + 12) as u32 & 0x1f }
#[inline]
pub fn eq_cutoff_value(x: i32) -> u32 { (((x - 1) as u32) & 0x03) << 5 }

pub fn wmcodec_write(reg: i32, data: i32) {
    let mut buffer = [0u8; 2];
    buffer[0] = ((reg as u8) << 1) | (((data & 0x100) >> 8) as u8);
    buffer[1] = (data & 0xff) as u8;
    let _: I2CError = i2c_tx(wmcodec_i2c(), wmcodec_i2c_slave_addr(), buffer.as_mut_ptr(), 2);
}

pub fn audiohw_init() {
    clock_gate_switch(I2S0_CLOCK, ON);
    clock_gate_switch(I2S1_CLOCK, ON);
    audiohw_preinit();
}

fn iis_transfer_done(_status: i32, controller: i32, channel: i32) {
    unsafe {
        TRANSFERS_DONE += 1;
        clean_cpu_data_cache();
        dma_finish(controller, channel, 0);
        DMA_CONTROLLER = -1;
        DMA_CHANNEL = -1;
        let _ = STOP_TRANSFERS;
    }
    crate::util::buffer_printf("audio: playback complete\r\n");
}

pub fn audiohw_transfers_done() -> i32 {
    unsafe { TRANSFERS_DONE }
}

pub fn audiohw_pause() {
    unsafe {
        if DMA_CONTROLLER == -1 { return; }
        dma_pause(DMA_CONTROLLER, DMA_CHANNEL);
    }
}

pub fn audiohw_resume() {
    unsafe {
        if DMA_CONTROLLER == -1 { return; }
        dma_resume(DMA_CONTROLLER, DMA_CHANNEL);
    }
}

pub fn audiohw_get_position() -> u32 {
    unsafe {
        if DMA_CONTROLLER == -1 { return 0; }
        dma_srcpos(DMA_CONTROLLER, DMA_CHANNEL)
    }
}

pub fn audiohw_get_total() -> u32 {
    unsafe {
        if DMA_CONTROLLER == -1 { return 0; }
        PCM_BUFFER_SIZE
    }
}

pub fn audiohw_play_pcm(addr_in: *const u8, size: u32, use_speaker: i32) {
    unsafe {
        PCM_BUFFER = addr_in;
        PCM_BUFFER_SIZE = size;
    }
    let (i2s_controller, dma) = if crate::platforms::device_is_iphone_2g() && use_speaker != 0 {
        (bb_i2s(), dma_bb_i2s_tx())
    } else {
        (wm_i2s(), dma_wm_i2s_tx())
    };
    unsafe {
        write_reg(i2s_controller, I2S_TXCON,
            (1 << 24) | (1 << 20) | (3 << 8) | 1);
    }
    let mut controller = 0i32;
    let mut channel = 0i32;
    unsafe {
        TRANSFERS_DONE = 0;
        STOP_TRANSFERS = 0;
    }
    clean_cpu_data_cache();
    dma_request(DMA_MEMORY as i32, 2, 1, dma, 2, 1, &mut controller, &mut channel, Some(iis_transfer_done));
    dma_perform(addr_in as u32, dma as u32, size as i32, 0, &mut controller, &mut channel);
    unsafe {
        DMA_CONTROLLER = controller;
        DMA_CHANNEL = channel;
        write_reg(i2s_controller, I2S_CLKCON, 1);
        write_reg(i2s_controller, I2S_TXCOM, (1 << 2) | (1 << 1));
    }
    clean_and_invalidate_cpu_data_cache();
}

pub fn tenthdb2master(db: i32) -> i32 {
    if db < VOLUME_MIN { 0x40 } else { (db / 10) + 57 }
}

pub fn audiohw_preinit() {
    wmcodec_write(RESET, 0x1ff);
    wmcodec_write(LOUT1VOL, 0xc0);
    wmcodec_write(ROUT1VOL, 0x1c0);
    wmcodec_write(LOUT2VOL, 0xb9);
    wmcodec_write(ROUT2VOL, 0x1b9);
    wmcodec_write(BIASCTL, 0x100);
    wmcodec_write(PWRMGMT1, 0x2d);
    wmcodec_write(PWRMGMT2, 0x180);
    wmcodec_write(PWRMGMT3, 0x6f);
    wmcodec_write(AINTFCE, 0x10);
    wmcodec_write(COMPAND, 0x0);
    wmcodec_write(CLKGEN, 0x14d);
    wmcodec_write(SRATECTRL, 0x0);
    wmcodec_write(GPIOCTL, 0x0);
    wmcodec_write(JACKDETECT0, 0x0);
    wmcodec_write(DACCTRL, 0x3);
    wmcodec_write(LDACVOL, 0xff);
    wmcodec_write(RDACVOL, 0x1ff);
    wmcodec_write(JACKDETECT1, 0x0);
    wmcodec_write(ADCCTL, 0x0);
    wmcodec_write(LADCVOL, 0xff);
    wmcodec_write(RADCVOL, 0xff);
    wmcodec_write(EQ1, 0x12c);
    wmcodec_write(EQ2, 0x2c);
    wmcodec_write(EQ3, 0x2c);
    wmcodec_write(EQ4, 0x2c);
    wmcodec_write(EQ5, 0x2c);
    wmcodec_write(DACLIMIT1, 0x32);
    wmcodec_write(DACLIMIT2, 0x0);
    wmcodec_write(NOTCH1, 0x0);
    wmcodec_write(NOTCH2, 0x0);
    wmcodec_write(NOTCH3, 0x0);
    wmcodec_write(NOTCH4, 0x0);
    wmcodec_write(PLLN, 0xa);
    wmcodec_write(PLLK1, 0x1);
    wmcodec_write(PLLK2, 0x1fd);
    wmcodec_write(PLLK3, 0x1e8);
    wmcodec_write(THREEDCTL, 0x0);
    wmcodec_write(OUT4ADC, 0x0);
    wmcodec_write(BEEPCTRL, 0x0);
    wmcodec_write(INCTRL, 0x0);
    wmcodec_write(LINPGAGAIN, 0x40);
    wmcodec_write(RINPGAGAIN, 0x140);
    wmcodec_write(LADCBOOST, 0x0);
    wmcodec_write(RADCBOOST, 0x0);
    wmcodec_write(OUTCTRL, 0x186);
    wmcodec_write(LOUTMIX, 0x15);
    wmcodec_write(ROUTMIX, 0x15);
    wmcodec_write(OUT3MIX, 0x40);
    wmcodec_write(OUT4MIX, 0x40);
    wmcodec_write(WMREG_3E, 0x8c90);
    let _ = (ALCCTL1, ALCCTL2, ALCCTL3, NOISEGATE, CLASSDCTL);
}

pub fn audiohw_switch_normal_call(_in_call: i32) {}

pub fn audiohw_mute(mute: i32) {
    if mute != 0 { wmcodec_write(DACCTRL, 0x43); } else { wmcodec_write(DACCTRL, 0x3); }
}

pub fn audiohw_postinit() { audiohw_mute(0); }

pub fn audiohw_set_headphone_vol(vol_l: i32, vol_r: i32) {
    wmcodec_write(LOUT1VOL, 0x080 | vol_l);
    wmcodec_write(ROUT1VOL, 0x180 | vol_r);
}

pub fn audiohw_set_lineout_vol(vol_l: i32, vol_r: i32) {
    wmcodec_write(LOUT2VOL, 0x080 | vol_l);
    wmcodec_write(ROUT2VOL, 0x180 | vol_r);
}

pub fn audiohw_set_aux_vol(vol_l: i32, vol_r: i32) {
    wmcodec_write(LOUTMIX, 0x111 | (vol_l << 5));
    wmcodec_write(ROUTMIX, 0x111 | (vol_r << 5));
}

pub fn audiohw_set_bass(value: i32) {
    unsafe {
        EQ1_REG = (EQ1_REG & !EQ_GAIN_MASK) | eq_gain_value(value);
        wmcodec_write(EQ1, 0x100 | EQ1_REG as i32);
    }
}

pub fn audiohw_set_bass_cutoff(value: i32) {
    unsafe {
        EQ1_REG = (EQ1_REG & !EQ_CUTOFF_MASK) | eq_cutoff_value(value);
        wmcodec_write(EQ1, 0x100 | EQ1_REG as i32);
    }
}

pub fn audiohw_set_treble(value: i32) {
    unsafe {
        EQ5_REG = (EQ5_REG & !EQ_GAIN_MASK) | eq_gain_value(value);
        wmcodec_write(EQ5, EQ5_REG as i32);
    }
}

pub fn audiohw_set_treble_cutoff(value: i32) {
    unsafe {
        EQ5_REG = (EQ5_REG & !EQ_CUTOFF_MASK) | eq_cutoff_value(value);
        wmcodec_write(EQ5, EQ5_REG as i32);
    }
}

pub fn audiohw_close() {
    audiohw_mute(1);
    wmcodec_write(PWRMGMT3, 0x0);
    wmcodec_write(PWRMGMT1, 0x0);
    wmcodec_write(PWRMGMT2, 0x40);
}

pub fn audiohw_set_sample_rate(_fsel: i32) {}
pub fn audiohw_enable_recording(source_mic: bool) { let _ = source_mic; }
pub fn audiohw_disable_recording() {
    audiohw_mute(1);
    wmcodec_write(PWRMGMT3, 0x0);
    wmcodec_write(PWRMGMT1, 0x0);
    wmcodec_write(PWRMGMT2, 0x40);
}
pub fn audiohw_set_recvol(_left: i32, _right: i32, _ty: i32) {}
pub fn audiohw_set_monitor(_enable: bool) {}
pub fn audiohw_set_speaker_vol(vol: i32) {
    if crate::platforms::device_is_iphone_2g() {
        crate::drivers::radio_pmb8876::radio::loudspeaker_vol(vol);
        crate::util::buffer_printf(&format!("Set loudspeaker volume to: {}\r\n", vol));
        crate::drivers::radio_pmb8876::radio::speaker_vol(vol);
        crate::util::buffer_printf(&format!("Set speaker volume to: {}\r\n", vol));
    }
}
