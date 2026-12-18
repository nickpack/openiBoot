//! Port of `plat-s5l8900/wm8991.c` (WM8991 codec driver).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::clock_gate_switch;
use super::dma::{dma_finish, dma_pause, dma_perform, dma_request, dma_resume, dma_srcpos};
use super::gpio::{gpio_interrupt_enable, gpio_pin_state, gpio_pin_use_as_input, gpio_register_interrupt};
use super::i2c::{i2c_rx, i2c_tx, I2CError};
use super::platform::*;
use crate::arch_arm::asmhelpers::{clean_and_invalidate_cpu_data_cache, clean_cpu_data_cache};
use crate::platforms::mmio::write_reg;
use crate::platforms::types::ON;

pub const WMCODEC_INT: i32 = 0x2c;
pub const WMCODEC_INT_GPIO: i32 = 0x1604;

const RESET: i32 = 0x0;
const PWRMGMT1: i32 = 0x1;
const PWRMGMT2: i32 = 0x2;
const PWRMGMT3: i32 = 0x3;
const AINTFACE1: i32 = 0x4;
const AINTFACE2: i32 = 0x5;
const CLOCKING1: i32 = 0x6;
const CLOCKING2: i32 = 0x7;
const AINTFACE3: i32 = 0x8;
const AINTFACE4: i32 = 0x9;
const DACCTRL: i32 = 0xA;
const LDACVOL: i32 = 0xB;
const RDACVOL: i32 = 0xC;
const SIDETONE: i32 = 0xD;
const ADCCTRL: i32 = 0xE;
const LADCVOL: i32 = 0xF;
const RADCVOL: i32 = 0x10;
const GPIOCTRL1: i32 = 0x12;
const GPIO12: i32 = 0x13;
const GPIO34: i32 = 0x14;
const GPIO56: i32 = 0x15;
const GPI78: i32 = 0x16;
const GPIOCTRL2: i32 = 0x17;
const LIN12PGAVOL: i32 = 0x18;
const LIN34PGAVOL: i32 = 0x19;
const RIN12PGAVOL: i32 = 0x1A;
const RIN34PGAVOL: i32 = 0x1B;
const LOUTVOL: i32 = 0x1C;
const ROUTVOL: i32 = 0x1D;
const LINEOUTVOL: i32 = 0x1E;
const OUT34VOL: i32 = 0x1F;
const LOPGAVOL: i32 = 0x20;
const ROPGAVOL: i32 = 0x21;
const SPKATTN: i32 = 0x22;
const SPKCLASSD1: i32 = 0x23;
const SPKCLASSD2: i32 = 0x24;
const SPKCLASSD3: i32 = 0x25;
const SPKCLASSD4: i32 = 0x26;
const INPUTMIX1: i32 = 0x27;
const INPUTMIX2: i32 = 0x28;
const INPUTMIX3: i32 = 0x29;
const INPUTMIX4: i32 = 0x2A;
const INPUTMIX5: i32 = 0x2B;
const INPUTMIX6: i32 = 0x2C;
const OUTPUTMIX1: i32 = 0x2D;
const OUTPUTMIX2: i32 = 0x2E;
const OUTPUTMIX3: i32 = 0x2F;
const OUTPUTMIX4: i32 = 0x30;
const OUTPUTMIX5: i32 = 0x31;
const OUTPUTMIX6: i32 = 0x32;
const OUT34MIX: i32 = 0x33;
const LINEOUTMIX1: i32 = 0x34;
const LINEOUTMIX2: i32 = 0x35;
const SPKMIX: i32 = 0x36;
const ADDCTRL: i32 = 0x37;
const ANTIPOP1: i32 = 0x38;
const ANTIPOP2: i32 = 0x39;
const MICBIAS: i32 = 0x3A;
const PLL1: i32 = 0x3C;
const PLL2: i32 = 0x3D;
const PLL3: i32 = 0x3E;

pub static mut PCM_BUFFER: *const u8 = core::ptr::null();
pub static mut PCM_BUFFER_SIZE: u32 = 0;
pub static mut DMA_CONTROLLER: i32 = -1;
pub static mut DMA_CHANNEL: i32 = -1;
static mut TRANSFERS_DONE: i32 = 0;
static mut STOP_TRANSFERS: i32 = 0;
static mut REGCACHE: [u16; 0x40] = [0; 0x40];

pub fn wmcodec_write(reg: i32, data: i32) {
    let mut buffer = [0u8; 3];
    buffer[0] = reg as u8;
    buffer[1] = ((data >> 8) & 0xFF) as u8;
    buffer[2] = (data & 0xFF) as u8;
    let _: I2CError = i2c_tx(wmcodec_i2c(), wmcodec_i2c_slave_addr(), buffer.as_mut_ptr(), 3);
    unsafe {
        if (reg as usize) < REGCACHE.len() {
            REGCACHE[reg as usize] = data as u16;
        }
    }
}

pub fn wmcodec_read(reg: i32) -> i32 {
    let registers = [reg as u8];
    let mut out = [0u8; 2];
    let _: I2CError = i2c_rx(wmcodec_i2c(), wmcodec_i2c_slave_addr(), registers.as_ptr(), 1, out.as_mut_ptr(), 2);
    let data = ((out[0] as u16) << 8) | out[1] as u16;
    unsafe {
        if (reg as usize) < REGCACHE.len() {
            REGCACHE[reg as usize] = data;
        }
    }
    data as i32
}

pub fn audiohw_init() {
    clock_gate_switch(I2S0_CLOCK, ON);
    clock_gate_switch(I2S1_CLOCK, ON);
    audiohw_preinit();
    unsafe { REGCACHE.fill(0); }
    let _ = SIDETONE;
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

pub fn audiohw_transfers_done() -> i32 { unsafe { TRANSFERS_DONE } }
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
    switch_hp_speakers(use_speaker);
    let (i2s_controller, dma) = (wm_i2s(), dma_wm_i2s_tx());
    unsafe { write_reg(i2s_controller, I2S_TXCON, (1 << 24) | (1 << 20) | (3 << 8) | 1); }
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

pub fn wm8991_int(_token: u32) {
    if gpio_pin_state(WMCODEC_INT_GPIO) == 1 {
        let status = wmcodec_read(GPIOCTRL1);
        if status & (1 << 4) != 0 {
            let mut polarity = wmcodec_read(GPIOCTRL2);
            if polarity & (1 << 4) != 0 {
                polarity &= !(1 << 4);
                crate::util::buffer_printf("audio: headphones removed.\r\n");
            } else {
                polarity |= 1 << 4;
                crate::util::buffer_printf("audio: headphones plugged in.\r\n");
            }
            wmcodec_write(GPIOCTRL2, polarity);
            wmcodec_write(GPIOCTRL1, status);
        }
    }
}

pub fn audiohw_preinit() {
    if wmcodec_read(RESET) != 0x8990 {
        crate::util::buffer_printf("wm8991: error, device id mismatch.\r\n");
        return;
    }
    crate::util::buffer_printf("wm8991: starting init.\r\n");
    audiohw_mute(1);
    for (reg, val) in [
        (PWRMGMT1, 0x1003), (PWRMGMT2, 0xe000), (PWRMGMT3, 0x0003),
        (AINTFACE1, 0x4010), (AINTFACE2, 0x4000), (CLOCKING1, 0x01ce),
        (CLOCKING2, 0x5000), (AINTFACE3, 0x8020), (AINTFACE4, 0x8020),
        (LDACVOL, 0xc0), (RDACVOL, 0x1c0), (ADCCTRL, 0x100),
        (LADCVOL, 0xc0), (RADCVOL, 0x1c0), (GPIO12, 0x1700),
        (GPIO34, 0x1000), (GPIO56, 0x1040), (GPI78, 0x0),
        (GPIOCTRL2, 0x0804), (LIN12PGAVOL, 0x008b), (LIN34PGAVOL, 0x008b),
        (RIN12PGAVOL, 0x008b), (RIN34PGAVOL, 0x008b), (LOUTVOL, 0x00b0),
        (ROUTVOL, 0x01b0), (LINEOUTVOL, 0x0066), (OUT34VOL, 0x0022),
        (LOPGAVOL, 0x00f9), (ROPGAVOL, 0x01f9), (SPKATTN, 0x0),
        (SPKCLASSD1, 0x103), (SPKCLASSD2, 0x57), (SPKCLASSD3, 0x0100),
        (SPKCLASSD4, 0x01f8), (INPUTMIX1, 0x0), (INPUTMIX2, 0x0),
        (INPUTMIX3, 0x0), (INPUTMIX4, 0x0), (INPUTMIX5, 0x0),
        (INPUTMIX6, 0x0), (OUTPUTMIX1, 0x0), (OUTPUTMIX2, 0x0),
        (OUTPUTMIX3, 0x0), (OUTPUTMIX4, 0x0), (OUTPUTMIX5, 0x0),
        (OUTPUTMIX6, 0x0), (OUT34MIX, 0x180), (LINEOUTMIX1, 0x0),
        (LINEOUTMIX2, 0x0), (SPKMIX, 0x3), (ADDCTRL, 0x0),
        (ANTIPOP1, 0x0), (ANTIPOP2, 0x8), (MICBIAS, 0x0),
        (PLL1, 0x0087), (PLL2, 0x0085), (PLL3, 0x00fc),
    ] {
        wmcodec_write(reg, val);
    }
    gpio_pin_use_as_input(WMCODEC_INT_GPIO);
    gpio_register_interrupt(WMCODEC_INT as u32, 1, 1, 0, wm8991_int, 0);
    gpio_interrupt_enable(WMCODEC_INT as u32);
    crate::util::buffer_printf("wm8991: init complete.\r\n");
}

pub fn audiohw_mute(mute: i32) {
    if mute != 0 { wmcodec_write(DACCTRL, 0x4); } else { wmcodec_write(DACCTRL, 0x0); }
}
pub fn audiohw_postinit() { audiohw_mute(0); }
pub fn audiohw_set_headphone_vol(vol_l: i32, vol_r: i32) {
    let vol_l = ((vol_l * 0x50) / 63) + 0x2F;
    let vol_r = ((vol_r * 0x50) / 63) + 0x2F;
    wmcodec_write(LOUTVOL, 0x080 | vol_l);
    wmcodec_write(ROUTVOL, 0x180 | vol_r);
}
pub fn audiohw_set_speaker_vol(vol: i32) {
    wmcodec_write(SPKCLASSD4, 0x180 | (((vol * 0x50) / 100) + 0x2F));
}
fn switch_hp_speakers(use_speakers: i32) {
    let on = use_speakers != 0;
    wmcodec_write(PWRMGMT1, if on { 0x1003 } else { 0x0303 });
    wmcodec_write(PWRMGMT3, if on { 0x3 } else { 0x33 });
    if on {
        wmcodec_write(LOPGAVOL, 0x00f9);
        wmcodec_write(ROPGAVOL, 0x01f9);
    } else {
        wmcodec_write(LOPGAVOL, 0x00b0);
        wmcodec_write(ROPGAVOL, 0x01b0);
    }
    wmcodec_write(SPKATTN, if on { 0x0 } else { 0x3 });
    wmcodec_write(OUTPUTMIX1, if on { 0x0 } else { 0x1 });
    wmcodec_write(OUTPUTMIX2, if on { 0x0 } else { 0x1 });
    wmcodec_write(SPKMIX, if on { 0x3 } else { 0x0 });
    wmcodec_write(ADDCTRL, if on { 0x0 } else { 0x10 });
}
pub fn audiohw_switch_normal_call(in_call: i32) {
    if in_call != 0 {
        wmcodec_write(PWRMGMT1, 0x0c23);
        wmcodec_write(PWRMGMT2, 0x6040);
        wmcodec_write(PWRMGMT3, 0x0c00);
    } else {
        wmcodec_write(PWRMGMT1, 0x1003);
        wmcodec_write(PWRMGMT2, 0xe000);
        wmcodec_write(PWRMGMT3, 0x0003);
    }
    wmcodec_write(DACCTRL, if in_call != 0 { 0x5 } else { 0x0 });
    wmcodec_write(LIN12PGAVOL, if in_call != 0 { 0x114 } else { 0x8b });
    if in_call != 0 {
        wmcodec_write(LINEOUTVOL, 0x60);
        wmcodec_write(OUT34VOL, 0x0);
    } else {
        wmcodec_write(LINEOUTVOL, 0x0066);
        wmcodec_write(OUT34VOL, 0x0022);
    }
    wmcodec_write(SPKATTN, if in_call != 0 { 0x3 } else { 0x0 });
    wmcodec_write(INPUTMIX2, if in_call != 0 { 0x0030 } else { 0x0000 });
    wmcodec_write(OUT34MIX, if in_call != 0 { 0x01b3 } else { 0x180 });
    wmcodec_write(LINEOUTMIX2, if in_call != 0 { 0x14 } else { 0x0 });
    wmcodec_write(SPKMIX, if in_call != 0 { 0x0 } else { 0x3 });
    wmcodec_write(MICBIAS, if in_call != 0 { 0x40 } else { 0x0 });
}
