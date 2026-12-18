//! Port of `plat-a4/mipi_dsim.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::{clock_gate_switch, TicksPerSec};
use super::platform::*;
use super::timer::udelay;
use crate::platforms::mmio::{get_bits, read_reg, write_reg};
use crate::platforms::types::{OnOff, OFF, ON};
use crate::util;

fn dresol_hresol(x: u32) -> u32 { (x & 0x7FF) << 0 }
fn dresol_vresol(x: u32) -> u32 { (x & 0x7FF) << 16 }
fn mvporch_vbp(x: u32) -> u32 { (x & 0x7FF) >> 0 }
fn mvporch_vfp(x: u32) -> u32 { (x & 0x7FF) << 16 }
fn mvporch_cmd_allow(x: u32) -> u32 { (x & 0xF) << 28 }
fn mhporch_hbp(x: u32) -> u32 { (x & 0xFFFF) << 0 }
fn mhporch_hfp(x: u32) -> u32 { (x & 0xFFFF) << 16 }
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
        if !cond() {
            return;
        }
        if cfg!(not(target_arch = "arm")) {
            return;
        }
    }
}

pub fn mipi_dsim_on_off(on_off: OnOff) {
    unsafe {
        if on_off == ON {
            write_reg(MIPI_DSIM, MDRESOL, read_reg(MIPI_DSIM, MDRESOL) | (1 << 31));
        } else {
            // Preserve the C expression verbatim: `| (~(1 << 31))`.
            write_reg(MIPI_DSIM, MDRESOL, read_reg(MIPI_DSIM, MDRESOL) | (!(1u32 << 31)));
        }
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
        write_reg(
            MIPI_DSIM,
            PKTHDR,
            pkthdr_data_id(data_id as u32)
                | pkthdr_data0(data0 as u32)
                | pkthdr_data1(data1 as u32),
        );
        wait_while(|| read_reg(MIPI_DSIM, FIFOCTRL) & FIFOCTRL_UNKN_1 != FIFOCTRL_UNKN_1);
    }
    0
}

pub fn mipi_dsim_read_write(a1: i32, buffer: &mut [u8], read: &mut u32) -> i32 {
    let to_read = *read;
    unsafe {
        write_reg(MIPI_DSIM, INTSRC, 0xFFFF_FFFF);
        let b0 = buffer.first().copied().unwrap_or(0);
        let b1 = buffer.get(1).copied().unwrap_or(0);
        mipi_dsim_write_data(a1 as u8, b0, b1);

        for i in 0..5 {
            let intsrc = read_reg(MIPI_DSIM, INTSRC);
            if (intsrc & 0x10000) != 0 || (intsrc & 0x20_0000) != 0 {
                return -1;
            }
            if (intsrc & 0x40000) != 0 {
                break;
            }
            if i == 4 {
                util::buffer_printf("mipi: timing out\r\n");
                return -1;
            }
            if cfg!(target_arch = "arm") {
                udelay(50000);
            }
        }
        wait_while(|| read_reg(MIPI_DSIM, FIFOCTRL) & 0x100_0000 != 0);

        let mut read_buffer = read_reg(MIPI_DSIM, RXFIFO);

        if (read_buffer & 0x3F) != 26 && (read_buffer & 0x3F) != 28 {
            util::buffer_printf(&format!(
                "mipi: weird response {:08x}\r\n",
                read_reg(MIPI_DSIM, RXFIFO)
            ));
            return -1;
        }

        let readable_size = (read_buffer >> 8) & 0xFFFF;

        if to_read > readable_size {
            *read = readable_size;
        }

        let mut i: u32 = 0;
        while i != readable_size {
            if i % 4 == 0 {
                wait_while(|| read_reg(MIPI_DSIM, FIFOCTRL) & 0x100_0000 != 0);
                read_buffer = read_reg(MIPI_DSIM, RXFIFO);
            }

            if i < to_read && (i as usize) < buffer.len() {
                buffer[i as usize] = (read_buffer & 0xFF) as u8;
            }

            read_buffer >>= 8;
            i += 1;
        }
    }
    0
}

pub fn mipi_dsim_init(lcd: &LCDInfo) -> i32 {
    util::buffer_printf("mipi_dsim_init()\r\n");

    let x = lcd.unkn18;
    let num_data_lanes = x & 0xF;
    let data_lanes_enabled = (1u32 << num_data_lanes) - 1;

    clock_gate_switch(MIPI_DSIM_CLOCKGATE, ON);

    // PLLCFG = p << 13 | m << 4 | s << 1
    let mash_fest = (get_bits(x, 26, 6) << 13)
        | (get_bits(x, 16, 9) << 4)
        | (get_bits(x, 12, 3) << 1);
    util::buffer_printf(&format!(
        "clcd: p={}, m={}, s={}\n",
        get_bits(x, 26, 6),
        get_bits(x, 16, 9),
        get_bits(x, 12, 3)
    ));

    let mut value: u32 = 0;
    let lower_than_6: bool;

    unsafe {
        if mash_fest != 0 {
            write_reg(
                MIPI_DSIM,
                CLKCTRL,
                clkctrl_esc_prescaler(x >> 4) | CLKCTRL_ESC_CLKEN,
            );
            write_reg(MIPI_DSIM, PLLCTRL, (x << 16) & 0x0F00_0000);
            let denom = 1_000_000u32.wrapping_mul(x >> 26);
            let frequency = if denom == 0 {
                0
            } else {
                (TicksPerSec / denom).wrapping_sub(6)
            };
            if frequency > 6 {
                value = 0;
                lower_than_6 = false;
            } else {
                match frequency {
                    0 => value = 1,
                    1 => value = 0,
                    2 => value = 3,
                    3 => value = 2,
                    4 => value = 5,
                    5 | 6 => value = 4,
                    _ => {}
                }
                lower_than_6 = true;
                write_reg(MIPI_DSIM, PHYACCHR, (value << 5) | AFC_ENABLE);
            }
            write_reg(MIPI_DSIM, PLLTMR, 300000);
            write_reg(
                MIPI_DSIM,
                PLLCTRL,
                read_reg(MIPI_DSIM, PLLCTRL) | mash_fest,
            );
            write_reg(
                MIPI_DSIM,
                PLLCTRL,
                read_reg(MIPI_DSIM, PLLCTRL) | 0x80_0000,
            );
            wait_while(|| get_bits(read_reg(MIPI_DSIM, STATUS), 31, 1) == 0);
            write_reg(MIPI_DSIM, SWRST, SWRST_RESET);
            if lower_than_6 {
                write_reg(
                    MIPI_DSIM,
                    PLLCTRL,
                    read_reg(MIPI_DSIM, PLLCTRL) & !(1 << 23),
                );
                write_reg(MIPI_DSIM, PHYACCHR, (value << 5) | AFC_ENABLE);
                write_reg(
                    MIPI_DSIM,
                    PLLCTRL,
                    read_reg(MIPI_DSIM, PLLCTRL) | (1 << 23),
                );
            }
        } else {
            write_reg(
                MIPI_DSIM,
                CLKCTRL,
                clkctrl_esc_prescaler(x >> 4)
                    | CLKCTRL_ESC_CLKEN
                    | CLKCTRL_PLL_BYPASS
                    | CLKCTRL_BYTE_CLK_SRC,
            );
            write_reg(MIPI_DSIM, PLLCTRL, (x << 16) & 0x0F00_0000);
            write_reg(MIPI_DSIM, SWRST, SWRST_RESET);
        }
        wait_while(|| {
            (read_reg(MIPI_DSIM, STATUS) & STATUS_SWRST) != STATUS_SWRST
        });

        if crate::platforms::device_is_ipad_1g() {
            write_reg(
                MIPI_DSIM,
                MDRESOL,
                dresol_vresol(lcd.height) | dresol_hresol(lcd.width),
            );
        } else {
            write_reg(
                MIPI_DSIM,
                PHYACCHR,
                read_reg(MIPI_DSIM, PHYACCHR) | AFC_ENABLE,
            );
            write_reg(
                MIPI_DSIM,
                MDRESOL,
                dresol_vresol(lcd.height)
                    | dresol_hresol(lcd.width)
                    | DRESOL_STAND_BY,
            );
        }

        write_reg(
            MIPI_DSIM,
            MVPORCH,
            mvporch_vfp(lcd.vertical_front_porch)
                | mvporch_vbp(lcd.vertical_back_porch)
                | mvporch_cmd_allow(0xD),
        );
        write_reg(
            MIPI_DSIM,
            MSYNC,
            msync_vspw(lcd.vertical_sync_pulse_width),
        );
        write_reg(MIPI_DSIM, MHPORCH, mhporch_hfp(0xF) | mhporch_hbp(0xE));
        write_reg(
            MIPI_DSIM,
            MSYNC,
            read_reg(MIPI_DSIM, MSYNC) | msync_hspw(1),
        );
        write_reg(MIPI_DSIM, SDRESOL, dresol_vresol(0) | dresol_hresol(10));
        write_reg(
            MIPI_DSIM,
            CONFIG,
            config_num_data(NUM_DATA_LANES)
                | config_en_data(DATA_LANES_ENABLED)
                | config_main_pxl_fmt(if lcd.bits_per_pixel <= 18 { 5 } else { 7 })
                | CONFIG_HSE_MODE
                | CONFIG_AUTO_MODE
                | CONFIG_VIDEO_MODE
                | CONFIG_BURST_MODE
                | 1,
        );
        write_reg(
            MIPI_DSIM,
            CLKCTRL,
            read_reg(MIPI_DSIM, CLKCTRL)
                | CLKCTRL_BYTE_CLKEN
                | CLKCTRL_ESC_EN_CLK
                | clkctrl_esc_en_data(DATA_LANES_ENABLED),
        );
        write_reg(
            MIPI_DSIM,
            FIFOCTRL,
            FIFOCTRL_MAIN_DISP_FIFO
                | FIFOCTRL_SUB_DISP_FIFO
                | FIFOCTRL_I80_FIFO
                | FIFOCTRL_TX_SFR_FIFO
                | FIFOCTRL_RX_FIFO,
        );
        write_reg(MIPI_DSIM, FIFOTHLD, 0x1ff);

        write_reg(
            MIPI_DSIM,
            ESCMODE,
            ESCMODE_FORCE_STOP | ESCMODE_CMD_LP,
        );
        udelay(1000);
        write_reg(
            MIPI_DSIM,
            ESCMODE,
            read_reg(MIPI_DSIM, ESCMODE) & !ESCMODE_FORCE_STOP,
        );

        wait_while(|| {
            let s = read_reg(MIPI_DSIM, STATUS)
                & (STATUS_STOP | status_data_stop(DATA_LANES_ENABLED));
            s != (STATUS_STOP | status_data_stop(DATA_LANES_ENABLED))
        });
        write_reg(
            MIPI_DSIM,
            ESCMODE,
            ESCMODE_CMD_LP | ESCMODE_TX_UIPS_DAT | ESCMODE_TX_UIPS_CLK,
        );
        wait_while(|| {
            let s = read_reg(MIPI_DSIM, STATUS)
                & (STATUS_ULPS | status_data_ulps(DATA_LANES_ENABLED));
            s != (STATUS_ULPS | status_data_ulps(DATA_LANES_ENABLED))
        });

        write_reg(
            MIPI_DSIM,
            CONFIG,
            read_reg(MIPI_DSIM, CONFIG)
                & !((CONFIG_EN_DATA_MASK << CONFIG_EN_DATA_SHIFT)
                    | (CONFIG_NUM_DATA_MASK << CONFIG_NUM_DATA_SHIFT)),
        );
        write_reg(
            MIPI_DSIM,
            CONFIG,
            read_reg(MIPI_DSIM, CONFIG)
                | config_en_data(data_lanes_enabled)
                | config_num_data(num_data_lanes),
        );

        write_reg(
            MIPI_DSIM,
            CLKCTRL,
            read_reg(MIPI_DSIM, CLKCTRL)
                & !(CLKCTRL_ESC_EN_DATA_MASK << CLKCTRL_ESC_EN_DATA_SHIFT),
        );
        write_reg(
            MIPI_DSIM,
            CLKCTRL,
            read_reg(MIPI_DSIM, CLKCTRL)
                | clkctrl_esc_en_data(data_lanes_enabled),
        );

        write_reg(
            MIPI_DSIM,
            ESCMODE,
            read_reg(MIPI_DSIM, ESCMODE) | ESCMODE_TX_UIPS_EXIT | ESCMODE_TX_UIPS_CLK_EXIT,
        );

        wait_while(|| {
            read_reg(MIPI_DSIM, STATUS)
                & (STATUS_ULPS | status_data_ulps(data_lanes_enabled))
                != 0
        });
        write_reg(
            MIPI_DSIM,
            ESCMODE,
            read_reg(MIPI_DSIM, ESCMODE) & !0x5,
        );
        udelay(1000);
        write_reg(
            MIPI_DSIM,
            ESCMODE,
            read_reg(MIPI_DSIM, ESCMODE) & !0xA,
        );
        wait_while(|| {
            let s = read_reg(MIPI_DSIM, STATUS)
                & (STATUS_STOP | status_data_stop(data_lanes_enabled));
            s != (STATUS_STOP | status_data_stop(data_lanes_enabled))
        });

        MIPI_DSIM_HAS_INIT = 1;
    }

    0
}

pub fn mipi_dsim_quiesce() {
    util::buffer_printf("mipi_dsim_quiesce()\r\n");
    if unsafe { MIPI_DSIM_HAS_INIT == 0 } {
        return;
    }
    unsafe {
        write_reg(MIPI_DSIM, SWRST, SWRST_RESET);
        wait_while(|| {
            (read_reg(MIPI_DSIM, STATUS) & STATUS_SWRST) != STATUS_SWRST
        });

        write_reg(
            MIPI_DSIM,
            CONFIG,
            read_reg(MIPI_DSIM, CONFIG)
                & !((CONFIG_EN_DATA_MASK << CONFIG_EN_DATA_SHIFT)
                    | (CONFIG_NUM_DATA_MASK << CONFIG_NUM_DATA_SHIFT)),
        );
        write_reg(
            MIPI_DSIM,
            CONFIG,
            read_reg(MIPI_DSIM, CONFIG)
                | config_en_data(DATA_LANES_ENABLED)
                | config_num_data(NUM_DATA_LANES)
                | 1,
        );
        write_reg(
            MIPI_DSIM,
            CLKCTRL,
            read_reg(MIPI_DSIM, CLKCTRL)
                & !(CLKCTRL_TX_REQ_HSCLK
                    | (CLKCTRL_ESC_EN_DATA_MASK << CLKCTRL_ESC_EN_DATA_SHIFT)),
        );
        write_reg(
            MIPI_DSIM,
            CLKCTRL,
            read_reg(MIPI_DSIM, CLKCTRL)
                | clkctrl_esc_en_data(DATA_LANES_ENABLED),
        );

        write_reg(
            MIPI_DSIM,
            ESCMODE,
            ESCMODE_FORCE_STOP | ESCMODE_CMD_LP,
        );
        udelay(1000);
        write_reg(
            MIPI_DSIM,
            ESCMODE,
            read_reg(MIPI_DSIM, ESCMODE) & !ESCMODE_FORCE_STOP,
        );

        wait_while(|| {
            let s = read_reg(MIPI_DSIM, STATUS)
                & (STATUS_STOP | status_data_stop(DATA_LANES_ENABLED));
            s != (STATUS_STOP | status_data_stop(DATA_LANES_ENABLED))
        });
        write_reg(
            MIPI_DSIM,
            ESCMODE,
            ESCMODE_CMD_LP | ESCMODE_TX_UIPS_DAT | ESCMODE_TX_UIPS_CLK,
        );
        wait_while(|| {
            let s = read_reg(MIPI_DSIM, STATUS)
                & (STATUS_ULPS | status_data_ulps(DATA_LANES_ENABLED));
            s != (STATUS_ULPS | status_data_ulps(DATA_LANES_ENABLED))
        });

        write_reg(MIPI_DSIM, CLKCTRL, CLKCTRL_NONE);
        write_reg(MIPI_DSIM, CONFIG, CONFIG_VIDEO_MODE);
        write_reg(MIPI_DSIM, ESCMODE, ESCMODE_NONE);
        write_reg(MIPI_DSIM, PLLCTRL, PLLCTRL_NONE);

        clock_gate_switch(MIPI_DSIM_CLOCKGATE, OFF);
        MIPI_DSIM_HAS_INIT = 0;
    }
}
