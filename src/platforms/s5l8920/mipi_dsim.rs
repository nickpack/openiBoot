//! Port of `plat-s5l8920/mipi_dsim.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::clock_gate_switch;
use super::platform::*;
use super::timer::udelay;
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::{OnOff, OFF, ON};
use crate::util;

fn dresol_hresol(x: u32) -> u32 { (x & 0x7FF) << 0 }
fn dresol_vresol(x: u32) -> u32 { (x & 0x7FF) << 16 }
fn mvporch_vbp(x: u32) -> u32 { (x & 0x7FF) << 0 }
fn mvporch_vfp(x: u32) -> u32 { (x & 0x7FF) << 16 }
fn mvporch_cmd_allow(x: u32) -> u32 { (x & 0xF) << 28 }
fn mhporch_hbp(x: u32) -> u32 { (x & 0xFFFF) << 0 }
fn mhporch_hfp(x: u32) -> u32 { (x & 0xFFFF) << 16 }
#[allow(dead_code)]
fn msync_hspw(x: u32) -> u32 { (x & 0xFFFF) << 0 }
fn msync_vspw(x: u32) -> u32 { (x & 0x3FF) << 22 }
fn pkthdr_data_id(x: u32) -> u32 { (x & 0xFF) << 0 }
fn pkthdr_data0(x: u32) -> u32 { (x & 0xFF) << 8 }
fn pkthdr_data1(x: u32) -> u32 { (x & 0xFF) << 16 }
fn clkctrl_esc_prescaler(x: u32) -> u32 { (x & 0xF) << 0 }
fn clkctrl_esc_en_data(x: u32) -> u32 { (x & 0xF) << 20 }
fn config_en_data(x: u32) -> u32 { (x & 0xF) << 1 }
fn config_num_data(x: u32) -> u32 { ((x.wrapping_sub(1)) & 0x3) << 5 }
fn config_main_pxl_fmt(x: u32) -> u32 { (x & 0xF) << 12 }
fn status_data_stop(x: u32) -> u32 { (x & 0xF) << 0 }
fn status_data_ulps(x: u32) -> u32 { (x & 0xF) << 4 }

static mut MIPI_DSIM_HAS_INIT: i32 = 0;

fn wait_while(mut cond: impl FnMut() -> bool) {
    for _ in 0..1024 {
        if !cond() { return; }
        if cfg!(not(target_arch = "arm")) { return; }
    }
}

pub fn mipi_dsim_framebuffer_on_off(on_off: OnOff) {
    unsafe {
        if on_off == ON {
            write_reg(MIPI_DSIM, CLKCTRL, read_reg(MIPI_DSIM, CLKCTRL) | (1 << 31));
            wait_while(|| read_reg(MIPI_DSIM, STATUS) & STATUS_HS_READY == 0);
        } else {
            write_reg(MIPI_DSIM, CLKCTRL, read_reg(MIPI_DSIM, CLKCTRL) & !(1 << 31));
            wait_while(|| read_reg(MIPI_DSIM, STATUS) & STATUS_HS_READY != 0);
        }
    }
}

pub fn mipi_dsim_write_data(data_id: u8, data0: u8, data1: u8) -> i32 {
    unsafe {
        write_reg(MIPI_DSIM, PKTHDR,
            pkthdr_data_id(data_id as u32) | pkthdr_data0(data0 as u32) | pkthdr_data1(data1 as u32));
        wait_while(|| read_reg(MIPI_DSIM, FIFOCTRL) & FIFOCTRL_UNKN_1 != FIFOCTRL_UNKN_1);
    }
    0
}

pub fn mipi_dsim_read_write(a1: i32, buffer: &mut [u8], read: &mut u32) -> i32 {
    let to_read = *read;
    unsafe {
        write_reg(MIPI_DSIM, INTSRC, 0xFFFF_FFFF);
        mipi_dsim_write_data(a1 as u8, buffer[0], buffer[1]);
        for i in 0..5 {
            let intsrc = read_reg(MIPI_DSIM, INTSRC);
            if intsrc & 0x10000 != 0 || intsrc & 0x20_0000 != 0 { return -1; }
            if intsrc & 0x40000 != 0 { break; }
            if i == 4 {
                util::buffer_printf("mipi: timing out\r\n");
                return -1;
            }
            udelay(50000);
        }
        wait_while(|| read_reg(MIPI_DSIM, FIFOCTRL) & 0x100_0000 != 0);
        let mut read_buffer = read_reg(MIPI_DSIM, RXFIFO);
        if read_buffer & 0x3F != 26 && read_buffer & 0x3F != 28 {
            util::buffer_printf(&format!("mipi: weird response {:08x}\r\n", read_buffer));
            return -1;
        }
        let readable_size = (read_buffer >> 8) & 0xFFFF;
        if to_read > readable_size { *read = readable_size; }
        for i in 0..readable_size {
            if i % 4 == 0 {
                wait_while(|| read_reg(MIPI_DSIM, FIFOCTRL) & 0x100_0000 != 0);
                read_buffer = read_reg(MIPI_DSIM, RXFIFO);
            }
            if i < to_read && (i as usize) < buffer.len() { buffer[i as usize] = read_buffer as u8; }
            read_buffer >>= 8;
        }
        util::buffer_printf(&format!("mipi: read {} bytes.\n", *read));
    }
    0
}

pub fn mipi_dsim_init(lcd: &LCDInfo) -> i32 {
    util::buffer_printf("mipi_dsim_init()\r\n");
    let x = lcd.unkn18;
    let num_data_lanes = x & 0xF;
    let data_lanes_enabled = (1u32 << (num_data_lanes + 1)) - 1;
    let some_value = (((x >> 16) & 0x3FF) << 4) | ((x >> 26) << 14) | ((x >> 11) & 0xE);
    let colour_mode = if lcd.bits_per_pixel > 18 { 7 } else { 5 };
    clock_gate_switch(MIPI_DSIM_CLOCKGATE, ON);
    unsafe {
        if some_value != 0 {
            write_reg(MIPI_DSIM, CLKCTRL, clkctrl_esc_prescaler(x >> 4) | CLKCTRL_ESC_CLKEN);
            write_reg(MIPI_DSIM, PLLCTRL, (x << 16) & 0x0F00_0000);
            write_reg(MIPI_DSIM, PLLTMR, 300000);
            write_reg(MIPI_DSIM, PLLCTRL, read_reg(MIPI_DSIM, PLLCTRL) | some_value);
            write_reg(MIPI_DSIM, PLLCTRL, read_reg(MIPI_DSIM, PLLCTRL) | 0x80_0000);
            wait_while(|| read_reg(MIPI_DSIM, STATUS) & STATUS_PLL_STABLE != STATUS_PLL_STABLE);
        } else {
            write_reg(MIPI_DSIM, CLKCTRL,
                clkctrl_esc_prescaler(x >> 4) | CLKCTRL_ESC_CLKEN | CLKCTRL_PLL_BYPASS | CLKCTRL_BYTE_CLK_SRC);
            write_reg(MIPI_DSIM, PLLCTRL, (x << 16) & 0x0F00_0000);
        }
        write_reg(MIPI_DSIM, SWRST, SWRST_RESET);
        wait_while(|| read_reg(MIPI_DSIM, STATUS) & STATUS_SWRST != STATUS_SWRST);
        write_reg(MIPI_DSIM, MDRESOL,
            dresol_vresol(lcd.height) | dresol_hresol(lcd.width) | DRESOL_STAND_BY);
        write_reg(MIPI_DSIM, MVPORCH,
            mvporch_vfp(lcd.vertical_front_porch) | mvporch_vbp(lcd.vertical_back_porch) | mvporch_cmd_allow(0xD));
        write_reg(MIPI_DSIM, MSYNC, msync_vspw(lcd.vertical_sync_pulse_width));
        write_reg(MIPI_DSIM, MHPORCH, mhporch_hfp(0xF) | mhporch_hbp(0xE));
        write_reg(MIPI_DSIM, MSYNC, read_reg(MIPI_DSIM, MSYNC) | 1);
        write_reg(MIPI_DSIM, SDRESOL, dresol_vresol(0) | dresol_hresol(10));
        write_reg(MIPI_DSIM, CONFIG,
            config_en_data(data_lanes_enabled) | config_num_data(num_data_lanes)
            | config_main_pxl_fmt(colour_mode) | CONFIG_HSE_MODE | CONFIG_AUTO_MODE
            | CONFIG_VIDEO_MODE | CONFIG_BURST_MODE | CONFIG_EN_CLK);
        write_reg(MIPI_DSIM, CLKCTRL, read_reg(MIPI_DSIM, CLKCTRL)
            | CLKCTRL_BYTE_CLKEN | CLKCTRL_ESC_EN_CLK | clkctrl_esc_en_data(data_lanes_enabled));
        write_reg(MIPI_DSIM, FIFOCTRL, FIFOCTRL_MAIN_DISP_FIFO | FIFOCTRL_SUB_DISP_FIFO
            | FIFOCTRL_I80_FIFO | FIFOCTRL_TX_SFR_FIFO | FIFOCTRL_RX_FIFO);
        write_reg(MIPI_DSIM, FIFOTHLD, 0x1ff);
        write_reg(MIPI_DSIM, ESCMODE, ESCMODE_FORCE_STOP | ESCMODE_CMD_LP);
        udelay(1000);
        write_reg(MIPI_DSIM, ESCMODE, read_reg(MIPI_DSIM, ESCMODE) & !ESCMODE_FORCE_STOP);
        wait_while(|| {
            let s = read_reg(MIPI_DSIM, STATUS) & (STATUS_STOP | status_data_stop(data_lanes_enabled));
            s != (STATUS_STOP | status_data_stop(data_lanes_enabled))
        });
        write_reg(MIPI_DSIM, ESCMODE, ESCMODE_CMD_LP | ESCMODE_TX_UIPS_DAT | ESCMODE_TX_UIPS_CLK);
        wait_while(|| {
            let s = read_reg(MIPI_DSIM, STATUS) & (STATUS_ULPS | status_data_ulps(data_lanes_enabled));
            s != (STATUS_ULPS | status_data_ulps(data_lanes_enabled))
        });
        write_reg(MIPI_DSIM, CONFIG, read_reg(MIPI_DSIM, CONFIG)
            & !((CONFIG_EN_DATA_MASK << CONFIG_EN_DATA_SHIFT) | (CONFIG_NUM_DATA_MASK << CONFIG_NUM_DATA_SHIFT)));
        write_reg(MIPI_DSIM, CONFIG, read_reg(MIPI_DSIM, CONFIG)
            | config_en_data(data_lanes_enabled) | config_num_data(num_data_lanes));
        write_reg(MIPI_DSIM, CLKCTRL, read_reg(MIPI_DSIM, CLKCTRL)
            & !(CLKCTRL_ESC_EN_DATA_MASK << CLKCTRL_ESC_EN_DATA_SHIFT));
        write_reg(MIPI_DSIM, CLKCTRL, read_reg(MIPI_DSIM, CLKCTRL)
            | clkctrl_esc_en_data(data_lanes_enabled));
        write_reg(MIPI_DSIM, ESCMODE, read_reg(MIPI_DSIM, ESCMODE)
            | ESCMODE_TX_UIPS_EXIT | ESCMODE_TX_UIPS_CLK_EXIT);
        wait_while(|| read_reg(MIPI_DSIM, STATUS) & (STATUS_ULPS | status_data_ulps(data_lanes_enabled)) != 0);
        write_reg(MIPI_DSIM, ESCMODE, read_reg(MIPI_DSIM, ESCMODE) & !0x5);
        udelay(1000);
        write_reg(MIPI_DSIM, ESCMODE, read_reg(MIPI_DSIM, ESCMODE) & !0xA);
        wait_while(|| {
            let s = read_reg(MIPI_DSIM, STATUS) & (STATUS_STOP | status_data_stop(data_lanes_enabled));
            s != (STATUS_STOP | status_data_stop(data_lanes_enabled))
        });
        MIPI_DSIM_HAS_INIT = 1;
    }
    0
}

pub fn mipi_dsim_quiesce() {
    util::buffer_printf("mipi_dsim_quiesce()\r\n");
    if unsafe { MIPI_DSIM_HAS_INIT == 0 } { return; }
    unsafe {
        write_reg(MIPI_DSIM, SWRST, SWRST_RESET);
        wait_while(|| read_reg(MIPI_DSIM, STATUS) & STATUS_SWRST != STATUS_SWRST);
        write_reg(MIPI_DSIM, CONFIG, read_reg(MIPI_DSIM, CONFIG)
            & !((CONFIG_EN_DATA_MASK << CONFIG_EN_DATA_SHIFT) | (CONFIG_NUM_DATA_MASK << CONFIG_NUM_DATA_SHIFT)));
        write_reg(MIPI_DSIM, CONFIG, read_reg(MIPI_DSIM, CONFIG)
            | config_en_data(DATA_LANES_ENABLED) | config_num_data(NUM_DATA_LANES) | 1);
        write_reg(MIPI_DSIM, CLKCTRL, read_reg(MIPI_DSIM, CLKCTRL)
            & !(CLKCTRL_TX_REQ_HSCLK | (CLKCTRL_ESC_EN_DATA_MASK << CLKCTRL_ESC_EN_DATA_SHIFT)));
        write_reg(MIPI_DSIM, CLKCTRL, read_reg(MIPI_DSIM, CLKCTRL)
            | clkctrl_esc_en_data(DATA_LANES_ENABLED));
        write_reg(MIPI_DSIM, ESCMODE, ESCMODE_FORCE_STOP | ESCMODE_CMD_LP);
        udelay(1000);
        write_reg(MIPI_DSIM, ESCMODE, read_reg(MIPI_DSIM, ESCMODE) & !ESCMODE_FORCE_STOP);
        wait_while(|| {
            let s = read_reg(MIPI_DSIM, STATUS) & (STATUS_STOP | status_data_stop(DATA_LANES_ENABLED));
            s != (STATUS_STOP | status_data_stop(DATA_LANES_ENABLED))
        });
        write_reg(MIPI_DSIM, ESCMODE, ESCMODE_CMD_LP | ESCMODE_TX_UIPS_DAT | ESCMODE_TX_UIPS_CLK);
        wait_while(|| {
            let s = read_reg(MIPI_DSIM, STATUS) & (STATUS_ULPS | status_data_ulps(DATA_LANES_ENABLED));
            s != (STATUS_ULPS | status_data_ulps(DATA_LANES_ENABLED))
        });
        write_reg(MIPI_DSIM, CLKCTRL, CLKCTRL_NONE);
        write_reg(MIPI_DSIM, CONFIG, CONFIG_VIDEO_MODE);
        write_reg(MIPI_DSIM, ESCMODE, ESCMODE_NONE);
        write_reg(MIPI_DSIM, PLLCTRL, 0);
        clock_gate_switch(MIPI_DSIM_CLOCKGATE, OFF);
        MIPI_DSIM_HAS_INIT = 0;
    }
}
