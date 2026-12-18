//! Port of `plat-s5l8920/clcd.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::clock_gate_switch;
use super::gpio::{gpio_pin_output, gpio_switch};
use super::i2c::{i2c_rx, i2c_tx};
use super::mipi_dsim::*;
use super::platform::*;
use super::timer::udelay;
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::{ColorSpace, Framebuffer, OnOff, Window, OFF, ON};
use crate::util;

const LCD_INFO_TABLE: [LCDInfo; 1] = [LCDInfo {
    name: "n88",
    unkn1: 0xB,
    driving_clock_frequency: 0xA4CB80,
    dot_pitch: 0xA3,
    width: 0x140,
    horizontal_back_porch: 0xC,
    horizontal_front_porch: 0xC,
    horizontal_sync_pulse_width: 0x10,
    height: 0x1E0,
    vertical_back_porch: 6,
    vertical_front_porch: 6,
    vertical_sync_pulse_width: 8,
    iv_clk: 0,
    ih_sync: 0,
    iv_sync: 0,
    iv_den: 0,
    bits_per_pixel: 0x18,
    unkn17: 3,
    unkn18: 0x3157_1541,
}];

pub const PINOT_GAMMA_TABLES: [GammaTableDescriptor; 5] = [
    GammaTableDescriptor {
        panel_id_match: 0x00e50486,
        panel_id_mask: 0x00ffffff,
        table0: GammaTable { data: [
            0x004c2822, 0x1c40011d, 0x01c71d00, 0x74dc701c, 0x4ddddc73, 0x00000d03,
            0xdddc71c7, 0x403400d0, 0x37740007, 0xd00d034d, 0x1c034000, 0x00070000,
            0x07000000, 0x071c7070, 0x70000007, 0xdddddc70, 0x000000dd, 0x00000000,
        ] },
        table1: GammaTable { data: [
            0x401dd422, 0x74000107, 0x374d0000, 0xc003434d, 0x434d34dd, 0x70034003,
            0x77771c70, 0x0d0034d3, 0xd341ddd0, 0x43434d34, 0x00d00d03, 0x1c000000,
            0xd0034700, 0x00034000, 0x001c0740, 0xdddc1cc7, 0x0000000d, 0x00000000,
        ] },
        table2: GammaTable { data: [
            0x0074d422, 0x4000775d, 0x0d000007, 0xc0d00d0d, 0x4dd3771d, 0x003434d3,
            0xdc707000, 0x0d0d0ddd, 0x0d7401dd, 0x701c001c, 0x034ddc70, 0xc7070700,
            0x1c71c1c1, 0x777771c7, 0x0701c1dc, 0x4d34d000, 0x00000003, 0x00000000,
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x00d10485,
        panel_id_mask: 0x00ffffff,
        table0: GammaTable { data: [
            0x710dce62, 0x40007100, 0x71c71dd3, 0xd034dddc, 0xd034d34c, 0x00000340,
            0xdc770700, 0x001c71dd, 0x07000007, 0xc0700700, 0x771c1c01, 0xc71dd377,
            0xc7071c71, 0xc71c0701, 0x434034dd, 0xc771ddd3, 0x000000dd, 0x00000000,
        ] },
        table1: GammaTable { data: [
            0x32bd0a62, 0x0774d71d, 0x340d0007, 0x07034034, 0x000034dc, 0x000d0000,
            0x1c070000, 0x0771c71c, 0x0001c007, 0x0001c000, 0x00001c00, 0x74dc771c,
            0xc001c1dc, 0x70700701, 0x74dddc70, 0x774010d3, 0x00000c77, 0x00000000,
        ] },
        table2: GammaTable { data: [
            0x740dce62, 0x00707400, 0x77774d34, 0x0340d377, 0xdd34d34c, 0xd34ddddd,
            0x1c000000, 0xd00d0700, 0x000d00d0, 0x00000000, 0xd3770700, 0x1dc4d374,
            0xc771dc77, 0x3771c71d, 0x0d00d034, 0x40d0d034, 0x00000003, 0x00000000,
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x80c20485,
        panel_id_mask: 0x80ffffff,
        table0: GammaTable { data: [
            0x004d1022, 0x0007401d, 0xd000071d, 0x03434d34, 0x0d37070d, 0x34d34d0d,
            0x00001f40, 0xddc77707, 0x0340001d, 0x0000d000, 0x00000000, 0xd034371c,
            0x71dd3400, 0x777771dc, 0x0774d377, 0x29501c07, 0x000000d5, 0x00000000,
        ] },
        table1: GammaTable { data: [
            0x004d1022, 0x4007401d, 0x0d001c13, 0x3434d34d, 0x0d31c000, 0xd0d34d0d,
            0x00000000, 0x1dc71c1c, 0x340d0007, 0x0d000d00, 0x34000340, 0xddddc707,
            0x1c00071d, 0x701c01c0, 0x03434070, 0x0ddc01d0, 0x0000000c, 0x00000000,
        ] },
        table2: GammaTable { data: [
            0x01341022, 0x0074d71d, 0x001c7134, 0x003400d0, 0x434dc1c0, 0x000d0003,
            0x1c700000, 0x374dc71c, 0xd00774dd, 0x00003400, 0x00d0000d, 0x71c700d0,
            0x00071c77, 0xc1c00000, 0x00071c71, 0x1d50740d, 0x0000000c, 0x00000000,
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x00c20485,
        panel_id_mask: 0x00ffffff,
        table0: GammaTable { data: [
            0x40134422, 0x3401d35c, 0x34340071, 0x0d34dddd, 0x03771c0d, 0x00000000,
            0x71c1c71c, 0xd374dddc, 0x00007134, 0x701c0070, 0xc1c01c00, 0x0034ddc1,
            0x3400d000, 0x34d374dd, 0x0d0d0d0d, 0x7071c74d, 0x00000007, 0x00000000,
        ] },
        table1: GammaTable { data: [
            0x401d0422, 0x34077407, 0xd000001d, 0x00d34d34, 0x0d0c7000, 0x0700001c,
            0x1c1c7070, 0x4dd371dc, 0xc0001d37, 0x00700001, 0x70007000, 0x4dddc1c0,
            0x1c774dd3, 0x1c771c1c, 0x01c771c7, 0xc4000d00, 0x000000ca, 0x00000000,
        ] },
        table2: GammaTable { data: [
            0x00740422, 0x007741c4, 0x01c71340, 0x1c0001c0, 0x1c34dddc, 0x71c71c70,
            0x4c771c1c, 0x0d377777, 0x03400340, 0x07000071, 0xc001c000, 0x00700701,
            0x74ddddc7, 0x01c07137, 0xdddc71c0, 0x0341c71d, 0x00000000, 0x00000000,
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x008a0485,
        panel_id_mask: 0x00ffffff,
        table0: GammaTable { data: [
            0x1041d422, 0x741dd740, 0x32ba2b07, 0x771cd000, 0xc1c03703, 0x00d00d31,
            0xdc7771c0, 0xdc71dc71, 0x4d0d374d, 0x0000d343, 0x0d00000d, 0x4343434d,
            0xdddd3743, 0x71dc7774, 0x4d34dddc, 0x1dd34d37, 0x00000d34, 0x00000000,
        ] },
        table1: GammaTable { data: [
            0x04401422, 0xb1001010, 0x77432ba2, 0x1cd0dddc, 0xc70377d3, 0x0034dddd,
            0xc0700700, 0xddc71c71, 0x4d0d0d34, 0x34000d03, 0x43434000, 0x4d0d0d03,
            0x74d0d343, 0xddddd377, 0xd34dd374, 0x00d374d0, 0x00000d37, 0x00000000,
        ] },
        table2: GammaTable { data: [
            0x01074422, 0x74d71004, 0xd34d0000, 0x377000d0, 0x71c71dc0, 0x00340ddc,
            0xdddddc00, 0x1c71c71d, 0x4d37771c, 0x0034d0d3, 0x00003400, 0x4d3434d0,
            0xddddddd3, 0x7071dddd, 0xdddc71c0, 0x402b4771, 0x00000037, 0x00000000,
        ] },
    },
];

static mut LCD_TABLE: *const LCDInfo = core::ptr::null();
static mut TIME_PER_MILLION_FRAMES: u32 = 0;
static mut GAMMA_VAR1: i32 = 0;
static mut GAMMA_VAR2: i32 = 0;
static mut GAMMA_VAR3: u8 = 0;

pub static mut CURRENT_WINDOW: *mut Window = core::ptr::null_mut();
pub static mut SYNC_FRAMEBUFFER_TO_DISPLAY_ACTIVATED: OnOff = OFF;
pub static mut FRAMEBUFFER_LAST_FILL: u32 = 0;

pub fn framebuffer_dimensions() -> Option<(u32, u32)> {
    let info = unsafe { LCD_TABLE };
    if info.is_null() { Some((320, 480)) } else { unsafe { Some(((*info).width, (*info).height)) } }
}

pub fn displaytime_sleep(time: u32) {
    let t = unsafe { TIME_PER_MILLION_FRAMES };
    let delay_ms = time.wrapping_mul(t) / 1000;
    util::buffer_printf(&format!("task_sleep {}\n", delay_ms));
    crate::tasks::task_sleep(delay_ms as i32);
}

pub fn pmu_send_buffer(bus: i32, buffer: u8, response: u8, check: i32) -> i32 {
    let mut send_buffer = [buffer, response];
    let mut recv_buffer = [0u8; 1];
    i2c_tx(bus, 0xE9, send_buffer.as_mut_ptr(), 2);
    let reg = [buffer];
    if check != 0 && (i2c_rx(bus, 0xE8, reg.as_ptr(), 1, recv_buffer.as_mut_ptr(), 1) != 0 || recv_buffer[0] != response) {
        return -1;
    }
    0
}

pub fn sub_5ff08870(_arg: u8) {}

fn framebuffer_fill(framebuffer: *mut Framebuffer, x: i32, y: i32, mut width: i32, height: i32, fill: i32) {
    unsafe {
        let fb = &mut *framebuffer;
        if x >= fb.width as i32 || y >= fb.height as i32 { return; }
        if x + width > fb.width as i32 { width = fb.width as i32 - x; }
        let max_line = if y + height > fb.height as i32 { fb.height as i32 } else { y + height };
        for line in y..max_line {
            if let Some(h) = fb.hline { h(fb, x, line, width, fill); }
        }
    }
}

pub fn lcd_fill_switch(on_off: OnOff, color: u32) {
    unsafe {
        if on_off == ON {
            if color != 0 { FRAMEBUFFER_LAST_FILL = color; }
            if !CURRENT_WINDOW.is_null() {
                let win = &mut *CURRENT_WINDOW;
                framebuffer_fill(
                    &mut win.framebuffer as *mut Framebuffer,
                    0, 0, win.framebuffer.width as i32, win.framebuffer.height as i32, color as i32,
                );
            }
            write_reg(CLCD_BASE, 0, read_reg(CLCD_BASE, 0) | 1);
            write_reg(CLCD_BASE, 0x1B10, read_reg(CLCD_BASE, 0x1B10) | 1);
        } else {
            if SYNC_FRAMEBUFFER_TO_DISPLAY_ACTIVATED == OFF { return; }
            write_reg(CLCD_BASE, 0, read_reg(CLCD_BASE, 0) & !1);
            poll_until_bit_set(CLCD_BASE, 0, 2);
            write_reg(CLCD_BASE, 0x1B10, read_reg(CLCD_BASE, 0x1B10) & !1);
            poll_until_bit_set(CLCD_BASE, 0x1B10, 2);
        }
        SYNC_FRAMEBUFFER_TO_DISPLAY_ACTIVATED = on_off;
    }
}

fn poll_until_bit_set(base: u32, off: u32, mask: u32) {
    for _ in 0..1024 {
        if unsafe { read_reg(base, off) } & mask != 0 { return; }
        if cfg!(not(target_arch = "arm")) { return; }
    }
}

pub fn lcd_fill(color: u32) { lcd_fill_switch(ON, color); }

pub fn displaypipe_init() -> i32 {
    unsafe {
        if LCD_TABLE.is_null() { LCD_TABLE = &LCD_INFO_TABLE[DISPLAYID as usize]; }
        let lcd = &*LCD_TABLE;
        clock_gate_switch(CLCD_CLOCKGATE_1, ON);
        clock_gate_switch(CLCD_CLOCKGATE_2, ON);
        clock_gate_switch(CLCD_CLOCKGATE_3, ON);
        util::buffer_printf(&format!("clcd: base=0x{:08x}\r\n", read_reg(CLCD_BASE, 0)));
        udelay(1);
        write_reg(CLCD_BASE, 0, 0x20084);
        write_reg(CLCD_BASE, 0x300, 0x8000_0001);
        if lcd.bits_per_pixel <= 0x12 {
            write_reg(CLCD_BASE, 0x300, read_reg(CLCD_BASE, 0x300) | 0x111_0000);
        }
        write_reg(CLCD_BASE, 0x1B10, 0);
        write_reg(CLCD_BASE, 0x1B14,
            (lcd.iv_clk << VIDCON1_IVCLKSHIFT)
            | (lcd.ih_sync << VIDCON1_IHSYNCSHIFT)
            | (lcd.iv_sync << VIDCON1_IVSYNCSHIFT)
            | (lcd.iv_den << VIDCON1_IVDENSHIFT));
        write_reg(CLCD_BASE, 0x1B1C,
            ((lcd.vertical_back_porch.wrapping_sub(1)) << VIDTCON_BACKPORCHSHIFT)
            | ((lcd.vertical_front_porch.wrapping_sub(1)) << VIDTCON_FRONTPORCHSHIFT)
            | ((lcd.vertical_sync_pulse_width.wrapping_sub(1)) << VIDTCON_SYNCPULSEWIDTHSHIFT));
        write_reg(CLCD_BASE, 0x1B20,
            ((lcd.horizontal_back_porch.wrapping_sub(1)) << VIDTCON_BACKPORCHSHIFT)
            | ((lcd.horizontal_front_porch.wrapping_sub(1)) << VIDTCON_FRONTPORCHSHIFT)
            | ((lcd.horizontal_sync_pulse_width.wrapping_sub(1)) << VIDTCON_SYNCPULSEWIDTHSHIFT));
        write_reg(CLCD_BASE, 0x1B24,
            ((lcd.width.wrapping_sub(1)) << VIDTCON2_HOZVALSHIFT)
            | ((lcd.height.wrapping_sub(1)) << VIDTCON2_LINEVALSHIFT));
        let vtotal = (lcd.vertical_back_porch + lcd.vertical_front_porch
            + lcd.vertical_sync_pulse_width + lcd.height) as u64;
        let htotal = (lcd.horizontal_back_porch + lcd.horizontal_front_porch
            + lcd.horizontal_sync_pulse_width + lcd.width) as u64;
        TIME_PER_MILLION_FRAMES = (1_000_000u64 * vtotal * htotal
            / lcd.driving_clock_frequency.max(1) as u64) as u32;
        let win = create_window(0, 0, lcd.width as i32, lcd.height as i32, ColorSpace::RGB888);
        if win.is_null() { return -1; }
        CURRENT_WINDOW = win;
        let mut panel_id = 0u32;
        let result = pinot_init(lcd as *const LCDInfo as *mut LCDInfo, ColorSpace::RGB888, &mut panel_id, win);
        if result != 0 {
            lcd_fill_switch(OFF, 0);
            LCD_TABLE = core::ptr::null();
            return result;
        }
        if SYNC_FRAMEBUFFER_TO_DISPLAY_ACTIVATED == OFF {
            lcd_fill_switch(ON, FRAMEBUFFER_LAST_FILL);
        }
        let mut buffer1 = vec![0u32; 257];
        let mut buffer2 = vec![0u32; 257];
        let mut buffer3 = vec![0u32; 257];
        buffer1[0] = 1;
        let mut cur_buf = 0usize;
        while cur_buf != 256 {
            if (cur_buf + 1) % (256usize >> (10 - (lcd.bits_per_pixel / 3) as usize)) == 1 {
                buffer1[cur_buf] = buffer1[cur_buf].wrapping_sub(1);
            }
            buffer1[cur_buf + 1] = buffer1[cur_buf].wrapping_add(4);
            buffer2[cur_buf] = buffer1[cur_buf];
            buffer3[cur_buf] = buffer1[cur_buf];
            // The C loop increments curBuf a second time inside the body.
            cur_buf += 2;
        }
        buffer3[256] = buffer1[256];
        buffer2[256] = buffer1[256];
        install_gamma_tables(
            panel_id, 257,
            buffer1.as_mut_ptr(), buffer2.as_mut_ptr(), buffer3.as_mut_ptr(),
        );
        set_window_buffer(4, buffer1.as_ptr());
        set_window_buffer(5, buffer2.as_ptr());
        set_window_buffer(6, buffer3.as_ptr());
        write_reg(CLCD_BASE, 0x400, 1);
        write_reg(CLCD_BASE, 0x1B38, 0x80);
        crate::platforms::set_current_framebuffer((*win).framebuffer.buffer);
        crate::platforms::FRAMEBUFFER_HAS_INIT.store(true, core::sync::atomic::Ordering::Relaxed);
        crate::framebuffer::framebuffer_setup();
        crate::framebuffer::framebuffer_setdisplaytext(1);
        result
    }
}

pub fn display_module_init() { let _ = displaypipe_init(); }

static mut DOT_PITCH: u32 = 0;
static mut DWORD_5FF3AE0C: u8 = 0;

pub fn pinot_init(lcd: *mut LCDInfo, _colorspace: ColorSpace, panel_id: &mut u32, _window: *mut Window) -> i32 {
    unsafe {
        let lcd = &*lcd;
        util::buffer_printf("pinot_init()\r\n");
        DOT_PITCH = lcd.dot_pitch;
        let _ = DOT_PITCH;
        gpio_pin_output(0x500, 0);
        displaytime_sleep(10);
        mipi_dsim_init(lcd);
        gpio_pin_output(0x500, 1);
        displaytime_sleep(6);
        mipi_dsim_write_data(5, 0, 0);
        udelay(10);
        mipi_dsim_framebuffer_on_off(ON);
        displaytime_sleep(25);
        let mut pinot_panel_id = 0u32;
        let mut pinot_default_color = 0x00FF_FFFFu32;
        let mut pinot_backlight_cal = 0u32;
        let mut panel_id_info = [0u8; 6];
        let mut read_length = 15u32;
        panel_id_info[0] = 0xB1;
        if mipi_dsim_read_write(0x14, &mut panel_id_info, &mut read_length) != 0 || read_length <= 2 {
            util::buffer_printf("pinot_init(): read of pinot panel id failed\r\n");
        } else {
            pinot_panel_id = ((panel_id_info[0] as u32) << 24)
                | ((panel_id_info[1] as u32) << 16)
                | (((panel_id_info[3] & 0xF0) as u32) << 8)
                | (((panel_id_info[2] & 0xF8) as u32) << 4)
                | (((panel_id_info[3] & 0xF) as u32) << 3)
                | ((panel_id_info[2] & 0x7) as u32);
            pinot_default_color = if panel_id_info[3] & 0x8 != 0 { 0 } else { 0x00FF_FFFF };
            pinot_backlight_cal = panel_id_info[5] as u32;
            DWORD_5FF3AE0C = panel_id_info[4];
        }
        util::buffer_printf(&format!("pinot_init(): pinot_panel_id:      0x{:08x}\r\n", pinot_panel_id));
        util::buffer_printf(&format!("pinot_init(): pinot_default_color: 0x{:08x}\r\n", pinot_default_color));
        util::buffer_printf(&format!("pinot_init(): pinot_backlight_cal: 0x{:08x}\r\n", pinot_backlight_cal));
        lcd_fill_switch(ON, pinot_default_color);
        udelay(100);
        if pinot_panel_id == 0 {
            lcd_fill_switch(OFF, 0);
            mipi_dsim_quiesce();
            return -1;
        }
        mipi_dsim_write_data(5, 0x11, 0);
        displaytime_sleep(7);
        mipi_dsim_write_data(5, 0x29, 0);
        displaytime_sleep(7);
        util::buffer_printf("s\r\n");
        gpio_switch(0x1507, 0);
        *panel_id = pinot_panel_id;
        if DWORD_5FF3AE0C == 0 { return 0; }
        sub_5ff08870(DWORD_5FF3AE0C);
        0
    }
}

pub fn pinot_quiesce() {
    util::buffer_printf("pinot_quiesce()\r\n");
    mipi_dsim_write_data(5, 0x28, 0);
    mipi_dsim_write_data(5, 0x10, 0);
    displaytime_sleep(6);
    mipi_dsim_framebuffer_on_off(OFF);
    mipi_dsim_quiesce();
    gpio_pin_output(0x500, 0);
}

fn install_gamma_table_helper(table: &mut &[u8]) -> u8 {
    unsafe {
        if GAMMA_VAR2 == 0 {
            if let Some(b) = table.first() {
                GAMMA_VAR3 = *b;
                *table = &table[1..];
            }
        }
        let ret = (GAMMA_VAR3 >> GAMMA_VAR2) & 0x3;
        GAMMA_VAR2 += 2;
        if GAMMA_VAR2 == 8 { GAMMA_VAR2 = 0; }
        ret
    }
}

unsafe fn install_gamma_table(maxi: i32, buffer: *mut u32, data: &[u32; 18]) {
    let bytes = data.as_ptr() as *const u8;
    let mut table: &[u8] = core::slice::from_raw_parts(bytes, 18 * 4);
    GAMMA_VAR1 = 0;
    GAMMA_VAR2 = 0;
    GAMMA_VAR3 = 0;
    let mut r4;
    let mut r6 = 0u16;
    let mut r8 = 0u8;
    let mut cur = 0usize;
    core::ptr::write_volatile(buffer.add(cur), 0);
    cur += 1;
    let mut i = 1i32;
    while i < maxi {
        match install_gamma_table_helper(&mut table) {
            0 => r4 = 0,
            1 => r4 = 1,
            2 => {
                let a = install_gamma_table_helper(&mut table);
                let b = install_gamma_table_helper(&mut table);
                r4 = a | (b << 2);
                if r4 & (1 << 3) != 0 { r4 |= 0xF0; }
            }
            _ => r4 = 0xFF,
        }
        if i == 1 { r4 = r4.wrapping_add(8); }
        r8 = r8.wrapping_add(r4);
        r6 = r6.wrapping_add(r8 as u16);
        if cur < 257 {
            core::ptr::write_volatile(buffer.add(cur), r6 as u32);
        }
        cur += 1;
        i += 1;
    }
}

pub fn install_gamma_tables(panel_id: u32, maxi: i32, buffer1: *mut u32, buffer2: *mut u32, buffer3: *mut u32) {
    for table in PINOT_GAMMA_TABLES.iter() {
        if (table.panel_id_mask & panel_id) == table.panel_id_match {
            util::buffer_printf(&format!(
                "Found Gamma table 0x{:08x} / 0x{:08x}\r\n",
                table.panel_id_match, table.panel_id_mask
            ));
            unsafe {
                install_gamma_table(maxi, buffer1, &table.table0.data);
                install_gamma_table(maxi, buffer2, &table.table1.data);
                install_gamma_table(maxi, buffer3, &table.table2.data);
            }
            return;
        }
    }
    util::buffer_printf(&format!(
        "No Gamma table found for display_id: 0x{:08x}\r\n", panel_id
    ));
}

pub fn set_window_buffer(window: u32, buffer: *const u32) {
    let size = if window == 7 { 225 } else { 256 };
    let window_bit = window << 12;
    unsafe {
        write_reg(CLCD_BASE, 0x408, window_bit | 0x10000);
        for cur_size in 0..size {
            let mut to_set = *buffer.add(cur_size as usize);
            if window.wrapping_sub(4) <= 2 {
                to_set = (*buffer.add(cur_size as usize + 1) & 0x3FF)
                    | ((to_set << 10) & 0xFFC00);
            }
            write_reg(CLCD_BASE, 0x40C, to_set | (1 << 31));
        }
        write_reg(CLCD_BASE, 0x408, 0);
    }
}

fn hline_rgb888(framebuffer: &mut Framebuffer, start: i32, line_no: i32, length: i32, fill: i32) {
    let fill = (fill as u32) & 0x00FF_FFFF;
    unsafe {
        let line = framebuffer.buffer.add((line_no as u32 * framebuffer.line_width) as usize);
        for i in start..start + length { core::ptr::write_volatile(line.add(i as usize), fill); }
    }
}

fn vline_rgb888(framebuffer: &mut Framebuffer, start: i32, line_no: i32, length: i32, fill: i32) {
    let fill = (fill as u32) & 0x00FF_FFFF;
    unsafe {
        let line = framebuffer.buffer.add(line_no as usize);
        for i in start..start + length {
            core::ptr::write_volatile(line.add((i as u32 * framebuffer.line_width) as usize), fill);
        }
    }
}

fn hline_rgb565(framebuffer: &mut Framebuffer, start: i32, line_no: i32, length: i32, fill: i32) {
    let fill = fill as u32;
    let fill565 = ((((fill >> 16) & 0xFF) >> 3) << 11
        | (((fill >> 8) & 0xFF) >> 2) << 5
        | ((fill & 0xFF) >> 3)) as u16;
    unsafe {
        let line = (framebuffer.buffer as *mut u16).add((line_no as u32 * framebuffer.line_width) as usize);
        for i in start..start + length { core::ptr::write_volatile(line.add(i as usize), fill565); }
    }
}

fn vline_rgb565(framebuffer: &mut Framebuffer, start: i32, line_no: i32, length: i32, fill: i32) {
    let fill = fill as u32;
    let fill565 = ((((fill >> 16) & 0xFF) >> 3) << 11
        | (((fill >> 8) & 0xFF) >> 2) << 5
        | ((fill & 0xFF) >> 3)) as u16;
    unsafe {
        let line = (framebuffer.buffer as *mut u16).add(line_no as usize);
        for i in start..start + length {
            core::ptr::write_volatile(line.add((i as u32 * framebuffer.line_width) as usize), fill565);
        }
    }
}

fn create_window(zero0: i32, zero2: i32, width: i32, height: i32, color_space: ColorSpace) -> *mut Window {
    let (bits_per_pixel, reg_bit) = match color_space {
        ColorSpace::RGB565 => (16u32, 4u32),
        _ => (32u32, 7u32),
    };
    let new_window = unsafe { crate::alloc::alloc::alloc(core::alloc::Layout::new::<Window>()) as *mut Window };
    if new_window.is_null() { return core::ptr::null_mut(); }
    unsafe {
        *new_window = Window::default();
        (*new_window).created = 0;
        (*new_window).width = width;
        (*new_window).height = height;
        (*new_window).line_bytes = width as u32 * (bits_per_pixel / 8);
        // On host the backing store is a real heap allocation; keep the full
        // 64-bit pointer in the CPU-side Framebuffer while the simulated MMIO
        // register only needs the low 32 bits.
        let fb_addr = if cfg!(target_arch = "arm") {
            CLCD_FRAMEBUFFER
        } else {
            0
        };
        create_framebuffer(&mut (*new_window).framebuffer, fb_addr, width, height, width, color_space);
        #[cfg(not(target_arch = "arm"))]
        {
            let pixels = vec![0u32; (width as usize).saturating_mul(height as usize).max(1)];
            (*new_window).framebuffer.buffer = Box::leak(pixels.into_boxed_slice()).as_mut_ptr();
        }
        util::buffer_printf(&format!("clcd: buffer 0x{:08x}\r\n", (*new_window).framebuffer.buffer as usize));
        write_reg(CLCD_BASE, 0x20, (reg_bit << 8) | 0x20_0000);
        write_reg(CLCD_BASE, 0x24, (*new_window).framebuffer.buffer as u32);
        write_reg(CLCD_BASE, 0x28, width as u32);
        write_reg(CLCD_BASE, 0x2C, 0);
        write_reg(CLCD_BASE, 0x30, ((width as u32) << 16) | height as u32);
        write_reg(CLCD_BASE, 0x38, 0);
        write_reg(CLCD_BASE, 0x3C, 0);
        write_reg(CLCD_BASE, 0x34, ((zero0 as u32) << 16) | zero2 as u32);
        (*new_window).created = 1;
    }
    new_window
}

fn create_framebuffer(framebuffer: &mut Framebuffer, framebuffer_addr: u32, width: i32, height: i32, line_width: i32, color_space: ColorSpace) {
    framebuffer.buffer = framebuffer_addr as *mut u32;
    framebuffer.width = width as u32;
    framebuffer.height = height as u32;
    framebuffer.line_width = line_width as u32;
    framebuffer.color_space = color_space;
    if color_space == ColorSpace::RGB888 {
        framebuffer.hline = Some(hline_rgb888);
        framebuffer.vline = Some(vline_rgb888);
    } else {
        framebuffer.hline = Some(hline_rgb565);
        framebuffer.vline = Some(vline_rgb565);
    }
}

pub fn lcd_set_backlight_level(_level: i32) {}

pub fn register_commands() {}
