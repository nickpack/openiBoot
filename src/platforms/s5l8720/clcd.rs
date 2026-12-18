//! Port of `plat-s5l8720/clcd.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::clock_gate_switch;
use super::gpio::{gpio_pin_output, gpio_pulldown_configure};
use super::mipi_dsim::*;
use super::platform::*;
use super::pmu::pmu_write_regs;
use super::timer::udelay;
use crate::platforms::mmio::{get_bits, read_reg, write_reg};
use crate::platforms::types::{ColorSpace, Framebuffer, GPIOPDSetting, OnOff, PMURegisterData, Window, ON};

const LCD_INFO_TABLE: [LCDInfo; 1] = [LCDInfo {
    name: "n72",
    frequency_base: FrequencyBase::Display,
    driving_clock_frequency: 0xA4CB80,
    dot_pitch: 0xA3,
    width: 320,
    horizontal_back_porch: 0xC,
    horizontal_front_porch: 0xC,
    horizontal_sync_pulse_width: 0x10,
    height: 480,
    vertical_back_porch: 6,
    vertical_front_porch: 6,
    vertical_sync_pulse_width: 8,
    iv_clk: 0,
    ih_sync: 0,
    iv_sync: 0,
    iv_den: 0,
    bits_per_pixel: 24,
    unkn17: 3,
    unkn18: 0x222,
}];

static BACKLIGHT_OFF_DATA: [PMURegisterData; 1] = [PMURegisterData { reg: 0x31, data: 0x0 }];
static BACKLIGHT_DATA: [PMURegisterData; 2] = [
    PMURegisterData { reg: 0x30, data: 0x30 },
    PMURegisterData { reg: 0x31, data: 0x5 },
];

pub const PINOT_GAMMA_TABLES: [GammaTableDescriptor; 8] = [
    GammaTableDescriptor {
        panel_id_match: 0x00970387,
        panel_id_mask: 0x00ffffff,
        table0: GammaTable { data: [
            0x4041d422, 0x4001dd07, 0x0dddc003, 0x000001c0, 0xdddddc00, 0x00007774,
            0xdc701c00, 0x74ddc771, 0x704d34d3, 0x00007000, 0x00000000, 0x1c000000,
            0x1ddc7777, 0x0d000d00, 0x034d371d, 0x8a5d034d, 0x0000eb42, 0x00000000,
        ] },
        table1: GammaTable { data: [
            0x07474422, 0x1c774074, 0x34d31c1c, 0x000001c0, 0xdc770070, 0x4001dddd,
            0xc0000d03, 0xc1c70001, 0x0071c71d, 0x00d00000, 0x40d00034, 0x00d00d03,
            0xc74d0700, 0x771dc771, 0x00003777, 0xe904ad1c, 0x0000cfac, 0x00000000,
        ] },
        table2: GammaTable { data: [
            0x0101d422, 0x01c7741d, 0x34c70000, 0x00034000, 0xdddc7000, 0x40001ddd,
            0xc0700003, 0x37777071, 0x01dd34dd, 0x1c070707, 0x1c1c1c70, 0x71c70707,
            0x74ddd377, 0x00003470, 0x377774d0, 0x92804d0d, 0x0000e843, 0x00000000,
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x00e50387,
        panel_id_mask: 0x00ffffff,
        table0: GammaTable { data: [
            0x40441122, 0x0d0d1c40, 0xc34cdc7d, 0x4dc71c71, 0x40d00d03, 0x0d34d347,
            0x0000000d, 0xc71c71c0, 0x340d0d01, 0x40340340, 0xc0003403, 0x374dd371,
            0x701c071d, 0x000000dc, 0xdc410000, 0xc0041ddd, 0x000000e8, 0x00000000,
        ] },
        table1: GammaTable { data: [
            0x1cad1122, 0x435c72b1, 0x37dc0037, 0xdc71dc00, 0x343434dd, 0x00000074,
            0xc001c00d, 0xdc71c701, 0xc71d001d, 0xc71dc771, 0x9377771d, 0xd0000dde,
            0xddd34000, 0x0071dddd, 0x01d00007, 0xa771c000, 0x007a7037, 0x00000000,
        ] },
        table2: GammaTable { data: [
            0x40441122, 0x34340740, 0x00dc3700, 0x4dc71c77, 0x00d00003, 0x34d34d1d,
            0x0000000d, 0x71c71c70, 0xdddddd00, 0xdddddddd, 0x70d374dd, 0x1ddddddc,
            0x1c01c007, 0x40d03437, 0x00d00003, 0x80157400, 0x00000e9e, 0x00000000,
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x00c20385,
        panel_id_mask: 0x00ffffff,
        table0: GammaTable { data: [
            0xb4044122, 0xdddd0772, 0xc3700371, 0x00000071, 0x001c0000, 0x34000007,
            0x70001c00, 0x00007000, 0x00000000, 0x00070000, 0xd0000000, 0x07000000,
            0x000001c0, 0x40343400, 0x1c707003, 0xdc4d0007, 0x00000e9c, 0x00000000,
        ] },
        table1: GammaTable { data: [
            0x74044122, 0x771d001d, 0xc0030037, 0x0007001d, 0x007001c0, 0x00000000,
            0xc70701c0, 0x00001c01, 0x00001c00, 0x01c001c0, 0xc01c01c0, 0x00001c01,
            0x01c00700, 0x0007001c, 0xc0007007, 0x7d011001, 0x0000003a, 0x00000000,
        ] },
        table2: GammaTable { data: [
            0x1d744122, 0xdc74d1c4, 0x000c00dd, 0x00000007, 0x1c0001c0, 0x00000000,
            0x0701c000, 0x7001c007, 0x00000000, 0x00700007, 0x070001c0, 0x70701c00,
            0x00070070, 0x0701c007, 0x071c1c1c, 0xcc4411c7, 0x0000000c, 0x00000000,
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x00d10384,
        panel_id_mask: 0x00ffffff,
        table0: GammaTable { data: [
            0xb4110522, 0x03434772, 0xd374c030, 0x73777771, 0x001c771c, 0x4d343434,
            0x0d34dd37, 0x07a40000, 0x00070000, 0x701c0070, 0xddc71c70, 0x4343434d,
            0xddc77477, 0x71c707a4, 0x0d0d371c, 0x00071d34, 0x0000cdf4, 0x00000000,
        ] },
        table1: GammaTable { data: [
            0xb4110522, 0xc0d00132, 0x01c00c0d, 0xd34d0d34, 0x400d0000, 0x4d3434d3,
            0x403434d3, 0x00000003, 0x0001c000, 0x01c00000, 0x77070700, 0x1374d377,
            0x00d00d07, 0xd3771ddc, 0x771c71dd, 0x0d000137, 0x000000f7, 0x00000000,
        ] },
        table2: GammaTable { data: [
            0x01110522, 0x371c7401, 0x10035f70, 0xd0d37003, 0x771c74d0, 0xdddddddc,
            0x000d0034, 0x00700000, 0xc1c07070, 0x71c71dc1, 0xdddddddc, 0x003471dd,
            0x0d0d3000, 0x000d0d0d, 0x40000340, 0xc0d00d03, 0x00000000, 0x00000000,
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x00970787,
        panel_id_mask: 0x00ffffff,
        table0: GammaTable { data: [
            0x40135022, 0x1d001d00, 0x071d3400, 0x71c07007, 0x771c0d37, 0x0034d0d3,
            0x71c00000, 0xd01dc71c, 0xc774d374, 0x71dddddd, 0x0d0cd377, 0xc1ddd34d,
            0xdc701c01, 0x37774ddd, 0x34d0d34d, 0x4040340d, 0x00000003, 0x00000000,
        ] },
        table1: GammaTable { data: [
            0xd1dd1022, 0x7401dd71, 0x74d00007, 0xd34dddd3, 0x00dddc00, 0x4d34d340,
            0x00034003, 0x001c0070, 0x40d00000, 0x0d034343, 0x7343434d, 0x071dc770,
            0xd0343400, 0x7000001c, 0x1c01c000, 0x0cc70000, 0x00000000, 0x00000000,
        ] },
        table2: GammaTable { data: [
            0x01d01022, 0x01d34710, 0x01c74d00, 0x701c0007, 0x7a40d31c, 0x00001c00,
            0x070d0034, 0xdc7001c0, 0x1c7771dd, 0x00000000, 0x00000000, 0xc0000d00,
            0x77771ddd, 0x034340d0, 0x00000340, 0xa174d0d0, 0x00000c44, 0x00000000,
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x00d10784,
        panel_id_mask: 0x00ffffff,
        table0: GammaTable { data: [
            0x2b1d1022, 0x00074013, 0x4d035c1d, 0x0374ddd3, 0x00ddc70d, 0x0d03401c,
            0xd374dd0d, 0x0000340d, 0x00000000, 0x001c001c, 0x00700070, 0x001c0007,
            0xd00032b0, 0xddddc700, 0x1c713774, 0x1dd071c7, 0x00000dc7, 0x00000000,
        ] },
        table1: GammaTable { data: [
            0x40135022, 0x74d71d07, 0xd34d0007, 0x00d34ddd, 0xdc00ddc0, 0x00000001,
            0x34d34d0d, 0x000d000d, 0x70000000, 0x00000000, 0x00000000, 0x034000d0,
            0x034dd374, 0x1c71dc70, 0x1dc771c7, 0x70707007, 0x0000000c, 0x00000000,
        ] },
        table2: GammaTable { data: [
            0x00741022, 0x001d35c4, 0xd0701c4d, 0x00034000, 0xc00d31c7, 0xd3740001,
            0x77771374, 0x0340d377, 0x0000000d, 0x00000734, 0x07000000, 0x00000000,
            0x40d0d000, 0xdc771c73, 0x70000071, 0x0d0340d0, 0x00000000, 0x00000000,
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x00c20785,
        panel_id_mask: 0x00ffffff,
        table0: GammaTable { data: [
            0x74740422, 0x01d00740, 0xc01c7740, 0xdc700001, 0x34dc734d, 0xc0000000,
            0x7771c1c1, 0x774dd377, 0x71c71c1c, 0x1c71c71c, 0xc71c71c7, 0x0701c071,
            0x000d0007, 0x07070000, 0x71c1c707, 0x0070401c, 0x0000000c, 0x00000000,
        ] },
        table1: GammaTable { data: [
            0x74740422, 0x074004d7, 0x1c777400, 0x371c7070, 0x034c700d, 0xc0000700,
            0xc71c71c1, 0xdd3774dd, 0xc0701c1d, 0x1c0701c1, 0x70070070, 0x1c1c0700,
            0x0d00d070, 0x1c000000, 0x07070700, 0x00704007, 0x0000000c, 0x00000000,
        ] },
        table2: GammaTable { data: [
            0x40135022, 0xdd01dd07, 0x774d0001, 0x34dddc77, 0x00377000, 0x00003400,
            0xc0701c00, 0x77777771, 0x0001c077, 0x7001c007, 0x07001c00, 0xc01c0070,
            0xd0340001, 0x00000340, 0xc07001c0, 0x01c1d001, 0x0000000c, 0x00000000,
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x00c20784,
        panel_id_mask: 0x00ffffff,
        table0: GammaTable { data: [
            0x01d01022, 0x001d0074, 0x341c1dd0, 0xd34d34d0, 0x70000034, 0x7070701c,
            0x377771dc, 0x3400d00d, 0x0070001c, 0xdc71c1c7, 0x7771dc71, 0x77771ddc,
            0x0d034007, 0x71c71c00, 0x1dc771c7, 0x0701d077, 0x0000000c, 0x00000000,
        ] },
        table1: GammaTable { data: [
            0x01d01022, 0x1c740010, 0xb0071d34, 0x00d00032, 0x771c0000, 0x77774dd3,
            0xd3777777, 0x00d0034d, 0x001c0000, 0x701c0070, 0x1c0701c0, 0x1c1c1c1c,
            0xdc74001c, 0x01c000dd, 0x7771c707, 0x007171dc, 0x00000000, 0x00000000,
        ] },
        table2: GammaTable { data: [
            0x07401022, 0x074d0774, 0x1c1ddd00, 0xd000d000, 0x71c1c000, 0x71c71dc7,
            0x7777771c, 0x3400d037, 0x07000000, 0x070701c0, 0xc7070707, 0xc71c1c71,
            0x4dd34071, 0xc0700003, 0xc1c1c1c1, 0x001c75c1, 0x0000000c, 0x00000000,
        ] },
    },
];

static mut LCD_TABLE: *const LCDInfo = core::ptr::null();
static mut TIME_PER_MILLION_FRAMES: u32 = 0;
static mut GAMMA_VAR1: i32 = 0;
static mut GAMMA_VAR2: i32 = 0;
static mut GAMMA_VAR3: u8 = 0;

pub static mut CURRENT_WINDOW: *mut Window = core::ptr::null_mut();
pub static mut SYNC_FRAMEBUFFER_TO_DISPLAY_ACTIVATED: OnOff = 0;
pub static mut FRAMEBUFFER_LAST_FILL: u32 = 0;

pub fn framebuffer_dimensions() -> Option<(u32, u32)> {
    let info = unsafe { LCD_TABLE };
    if info.is_null() {
        Some((320, 480))
    } else {
        unsafe { Some(((*info).width, (*info).height)) }
    }
}

pub fn displaytime_sleep(time: u32) {
    let t = unsafe { TIME_PER_MILLION_FRAMES };
    let delay = time.wrapping_mul(t) / 1000;
    crate::tasks::task_sleep(delay as i32);
}

pub fn sub_5ff08870(arg: u8) {
    let v1 = ((1049i32 - 50 * arg as i32) / 50) as u8;
    let _ = super::pmu::pmu_write_reg(0x6B, v1 as i32, 1);
    crate::tasks::task_sleep(10);
    let _ = super::pmu::pmu_write_reg(0x6C, v1 as i32 + 4, 1);
}

/// Poll a CLCD status bit. On hardware this spins until the controller
/// acknowledges the change; on the host simulator the status bit is not
/// modelled, so return immediately to avoid hanging.
fn poll_until_bit_set(base: u32, off: u32, mask: u32) {
    #[cfg(target_arch = "arm")]
    unsafe {
        while read_reg(base, off) & mask == 0 {
            core::hint::spin_loop();
        }
    }
    #[cfg(not(target_arch = "arm"))]
    {
        let _ = (base, off, mask);
    }
}

pub fn lcd_fill(color: u32) {
    lcd_fill_switch(ON, color);
}

pub fn lcd_fill_switch(on_off: OnOff, color: u32) {
    unsafe {
        if on_off == ON {
            if color != 0 { FRAMEBUFFER_LAST_FILL = color; }
            let win = CURRENT_WINDOW;
            if !win.is_null() {
                let fb = &mut (*win).framebuffer as *mut Framebuffer;
                framebuffer_fill(fb, 0, 0, (*win).framebuffer.width, (*win).framebuffer.height, color);
            }
            let v = read_reg(CLCD, 0);
            write_reg(CLCD, 0, v | 1);
            let v = read_reg(CLCD, 0x1b10);
            write_reg(CLCD, 0x1b10, v | 1);
        } else {
            let v = read_reg(CLCD, 0);
            write_reg(CLCD, 0, v & !1);
            poll_until_bit_set(CLCD, 0, 2);
            let v = read_reg(CLCD, 0x1b10);
            write_reg(CLCD, 0x1b10, v & !1);
            poll_until_bit_set(CLCD, 0x1b10, 2);
        }
        SYNC_FRAMEBUFFER_TO_DISPLAY_ACTIVATED = on_off;
    }
}

pub fn lcd_shutdown() {
    unsafe {
        if !LCD_TABLE.is_null() && !CURRENT_WINDOW.is_null() {
            let win = CURRENT_WINDOW;
            let fb = &mut (*win).framebuffer as *mut Framebuffer;
            framebuffer_fill(fb, 0, 0, (*win).framebuffer.width, (*win).framebuffer.height, FRAMEBUFFER_LAST_FILL);
            crate::tasks::task_sleep(TIME_PER_MILLION_FRAMES.wrapping_mul(2) as i32);
            lcd_fill_switch(crate::platforms::types::OFF, 0);
        }
    }
}

pub fn displaypipe_init() -> i32 {
    unsafe {
        #[cfg(target_arch = "arm")]
        let fb_base = CLCD_FRAMEBUFFER as usize as *mut u8;
        #[cfg(not(target_arch = "arm"))]
        let fb_base = host_framebuffer() as *mut u8;
        core::ptr::write_bytes(fb_base, 0, 0x300000);
        crate::util::buffer_printf(&format!("displaypipe_init: framebuffer address: 0x{:08x}\n", CLCD_FRAMEBUFFER));
        if LCD_TABLE.is_null() {
            LCD_TABLE = &LCD_INFO_TABLE[DISPLAYID as usize];
        }
        let lcd = &*LCD_TABLE;
        clock_gate_switch(0x2, ON);
        write_reg(CLCD, 0, 0x100);
        #[cfg(target_arch = "arm")]
        while read_reg(CLCD, 0) & 0x100 != 0 {
            core::hint::spin_loop();
        }
        udelay(1);
        write_reg(CLCD, 0, 0x20084);
        write_reg(CLCD, 0x300, 0x80000001);
        if lcd.bits_per_pixel <= 18 {
            let v = read_reg(CLCD, 0x300);
            write_reg(CLCD, 0x300, v | 0x1110000);
        }
        write_reg(CLCD, 0x1B10, 0);
        write_reg(CLCD, 0x1B14, (lcd.iv_clk << VIDCON1_IVCLKSHIFT)
            | (lcd.ih_sync << VIDCON1_IHSYNCSHIFT) | (lcd.iv_sync << VIDCON1_IVSYNCSHIFT)
            | (lcd.iv_den << VIDCON1_IVDENSHIFT));
        write_reg(CLCD, 0x1B1C, ((lcd.vertical_back_porch.wrapping_sub(1)) << VIDTCON_BACKPORCHSHIFT)
            | ((lcd.vertical_front_porch.wrapping_sub(1)) << VIDTCON_FRONTPORCHSHIFT)
            | ((lcd.vertical_sync_pulse_width.wrapping_sub(1)) << VIDTCON_SYNCPULSEWIDTHSHIFT));
        write_reg(CLCD, 0x1B20, ((lcd.horizontal_back_porch.wrapping_sub(1)) << VIDTCON_BACKPORCHSHIFT)
            | ((lcd.horizontal_front_porch.wrapping_sub(1)) << VIDTCON_FRONTPORCHSHIFT)
            | ((lcd.horizontal_sync_pulse_width.wrapping_sub(1)) << VIDTCON_SYNCPULSEWIDTHSHIFT));
        write_reg(CLCD, 0x1B24, ((lcd.width.wrapping_sub(1)) << VIDTCON2_HOZVALSHIFT)
            | ((lcd.height.wrapping_sub(1)) << VIDTCON2_LINEVALSHIFT));
        let vertical = lcd.vertical_back_porch + lcd.vertical_front_porch
            + lcd.vertical_sync_pulse_width + lcd.height;
        let horizontal = lcd.horizontal_back_porch + lcd.horizontal_front_porch
            + lcd.horizontal_sync_pulse_width + lcd.width;
        TIME_PER_MILLION_FRAMES = 1_000_000u32
            .wrapping_mul(vertical)
            .wrapping_mul(horizontal)
            / lcd.driving_clock_frequency.max(1);
        let win = create_window(0, 0, lcd.width as i32, lcd.height as i32, ColorSpace::RGB888);
        if win.is_null() { return -1; }
        CURRENT_WINDOW = win;
        let mut panel_id = 0u32;
        let result = if lcd.unkn17 == 3 {
            let r = pinot_init(LCD_TABLE as *mut LCDInfo, ColorSpace::RGB888, &mut panel_id, win);
            if r != 0 {
                lcd_fill_switch(crate::platforms::types::OFF, 0);
                LCD_TABLE = core::ptr::null();
                return r;
            }
            r
        } else {
            panel_id = 0;
            0
        };
        if SYNC_FRAMEBUFFER_TO_DISPLAY_ACTIVATED == crate::platforms::types::OFF {
            lcd_fill_switch(ON, FRAMEBUFFER_LAST_FILL);
        }
        let mut buffer1 = vec![0u32; 257];
        let mut buffer2 = vec![0u32; 257];
        let mut buffer3 = vec![0u32; 257];
        buffer1[0] = 0;
        buffer2[0] = 0;
        buffer3[0] = 0;
        let mut cur_buf = 1usize;
        while cur_buf != 256 {
            buffer1[cur_buf] = 4 * (cur_buf as u32 - 1);
            buffer2[cur_buf] = 4 * (cur_buf as u32 - 1);
            buffer3[cur_buf] = 4 * (cur_buf as u32 - 1);
            cur_buf += 1;
        }
        install_gamma_tables(panel_id, 257, buffer1.as_mut_ptr(), buffer2.as_mut_ptr(), buffer3.as_mut_ptr());
        set_window_buffer(4, buffer1.as_ptr());
        set_window_buffer(5, buffer2.as_ptr());
        set_window_buffer(6, buffer3.as_ptr());
        write_reg(CLCD, 0x400, 1);
        write_reg(CLCD, 0x1B38, 128);
        crate::platforms::set_current_framebuffer((*win).framebuffer.buffer);
        crate::platforms::FRAMEBUFFER_HAS_INIT.store(true, core::sync::atomic::Ordering::Relaxed);
        result
    }
}

static mut PANEL_ID_INFO: *mut u8 = core::ptr::null_mut();
static mut DWORD_5FF3AE0C: u8 = 0;

pub fn pinot_init(lcd: *mut LCDInfo, _colorspace: ColorSpace, panel_id: &mut u32, _window: *mut Window) -> i32 {
    unsafe {
        let lcd = &*lcd;
        crate::util::buffer_printf("pinot_init()\r\n");
        gpio_pin_output(0x107, 0);
        crate::tasks::task_sleep(10);
        mipi_dsim_init(lcd);
        gpio_pin_output(0x107, 1);
        crate::tasks::task_sleep(6);
        mipi_dsim_write_data(5, 0, 0);
        udelay(10);
        mipi_dsim_framebuffer_on_off(ON);
        crate::tasks::task_sleep(25);
        let mut pinot_panel_id = 0u32;
        let mut pinot_default_color = 0u32;
        let mut pinot_backlight_cal = 0u32;
        let _ = pinot_backlight_cal;
        let mut read_length = 15u32;
        PANEL_ID_INFO = crate::alloc::alloc::alloc(core::alloc::Layout::from_size_align(16, 1).unwrap());
        if !PANEL_ID_INFO.is_null() {
            for i in 0..16 { *PANEL_ID_INFO.add(i) = 0; }
            *PANEL_ID_INFO = 0xB1;
            if mipi_dsim_read_write(0x14, core::slice::from_raw_parts_mut(PANEL_ID_INFO, 16), &mut read_length) != 0 || read_length <= 2 {
                crate::util::buffer_printf("pinot_init(): read of pinot panel id failed\r\n");
            } else {
                let p = core::slice::from_raw_parts(PANEL_ID_INFO, 16);
                pinot_panel_id = ((p[0] as u32) << 24) | ((p[1] as u32) << 16)
                    | (((p[3] & 0xF0) as u32) << 8) | (((p[2] & 0xF8) as u32) << 4)
                    | (((p[3] & 0xF) as u32) << 3) | ((p[2] & 0x7) as u32);
                pinot_default_color = if p[3] & 0x8 != 0 { 0 } else { 0xFFFFFF };
                pinot_backlight_cal = p[5] as u32;
                DWORD_5FF3AE0C = p[4];
            }
        }
        crate::util::buffer_printf(&format!(
            "pinot_init(): pinot_panel_id:      0x{:08x}\r\n", pinot_panel_id));
        crate::util::buffer_printf(&format!(
            "pinot_init(): pinot_default_color: 0x{:08x}\r\n", pinot_default_color));
        crate::util::buffer_printf(&format!(
            "pinot_init(): pinot_backlight_cal: 0x{:08x}\r\n", pinot_backlight_cal));
        let mut on_off = 0u32;
        let b = get_bits(pinot_panel_id, 8, 8);
        if b.wrapping_sub(3) <= 1 || b == 7 || b == 8 { mipi_dsim_on_off(ON); on_off = 1; }
        lcd_fill_switch(ON, pinot_default_color);
        udelay(100);
        if pinot_panel_id == 0 {
            lcd_fill_switch(crate::platforms::types::OFF, 0);
            mipi_dsim_quiesce();
            return -1;
        }
        mipi_dsim_write_data(5, 0x11, 0);
        displaytime_sleep(7);
        mipi_dsim_write_data(5, 0x29, 0);
        displaytime_sleep(4);
        if on_off == 0 { mipi_dsim_on_off(ON); }
        gpio_pulldown_configure(0x106, GPIOPDSetting::GpiopdDisabled);
        *panel_id = pinot_panel_id;
        let _ = lcd;
        0
    }
}

pub fn pinot_quiesce() {
    crate::util::buffer_printf("pinot_quiesce()\r\n");
    mipi_dsim_write_data(5, 0x28, 0);
    mipi_dsim_write_data(5, 0x10, 0);
    displaytime_sleep(6);
    mipi_dsim_framebuffer_on_off(crate::platforms::types::OFF);
    mipi_dsim_quiesce();
    gpio_pin_output(0x107, 0);
}

fn install_gamma_table_helper(table: &mut &[u8]) -> u8 {
    unsafe {
        if GAMMA_VAR2 == 0 {
            if let Some(b) = table.first() { GAMMA_VAR3 = *b; *table = &table[1..]; }
        }
        let ret = (GAMMA_VAR3 >> GAMMA_VAR2) & 0x3;
        GAMMA_VAR2 += 2;
        if GAMMA_VAR2 == 8 { GAMMA_VAR2 = 0; }
        ret
    }
}

unsafe fn install_gamma_table(maxi: i32, buffer: *mut u32, data: &[u32; 18]) {
    let bytes = data.as_ptr() as *const u8;
    let len = 18 * 4;
    let mut table: &[u8] = core::slice::from_raw_parts(bytes, len);
    GAMMA_VAR1 = 0;
    GAMMA_VAR2 = 0;
    GAMMA_VAR3 = 0;
    let mut r4: u8;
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
                if r4 & (1 << 3) != 0 {
                    r4 |= 0xF0;
                }
            }
            _ => r4 = 0xFF,
        }
        if i == 1 {
            r4 = r4.wrapping_add(8);
        }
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
            crate::util::buffer_printf(&format!(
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
    crate::util::buffer_printf(&format!(
        "No Gamma table found for display_id: 0x{:08x}\r\n",
        panel_id
    ));
}

pub fn set_window_buffer(window: u32, buffer: *const u32) {
    let size = if window == 7 { 225 } else { 256 };
    let window_bit = window << 12;
    unsafe {
        write_reg(CLCD, 0x408, window_bit | 0x10000);
        for cur_size in 0..size {
            let mut to_set = *buffer.add(cur_size as usize);
            if window.wrapping_sub(4) <= 2 {
                to_set = (*buffer.add(cur_size as usize + 1) & 0x3FF)
                    | ((to_set << 10) & 0xFFC00);
            }
            write_reg(CLCD, 0x40C, to_set | (1 << 31));
        }
        write_reg(CLCD, 0x408, 0);
    }
}

fn framebuffer_fill(framebuffer: *mut Framebuffer, x: i32, y: i32, mut width: u32, height: u32, fill: u32) {
    unsafe {
        let fb = &mut *framebuffer;
        if x < 0 || y < 0 || x as u32 >= fb.width || y as u32 >= fb.height { return; }
        let x = x as u32;
        let y = y as u32;
        if x + width > fb.width { width = fb.width - x; }
        let max_line = if y + height > fb.height { fb.height } else { y + height };
        for line in y..max_line {
            if let Some(h) = fb.hline { h(fb, x as i32, line as i32, width as i32, fill as i32); }
        }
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
        for i in start..start + length { core::ptr::write_volatile(line.add((i as u32 * framebuffer.line_width) as usize), fill); }
    }
}
fn hline_rgb565(framebuffer: &mut Framebuffer, start: i32, line_no: i32, length: i32, fill: i32) {
    let fill = fill as u32;
    let fill565 = ((((fill >> 16) & 0xFF) >> 3) << 11 | (((fill >> 8) & 0xFF) >> 2) << 5 | ((fill & 0xFF) >> 3)) as u16;
    unsafe {
        let line = (framebuffer.buffer as *mut u16).add((line_no as u32 * framebuffer.line_width) as usize);
        for i in start..start + length { core::ptr::write_volatile(line.add(i as usize), fill565); }
    }
}
fn vline_rgb565(framebuffer: &mut Framebuffer, start: i32, line_no: i32, length: i32, fill: i32) {
    let fill = fill as u32;
    let fill565 = ((((fill >> 16) & 0xFF) >> 3) << 11 | (((fill >> 8) & 0xFF) >> 2) << 5 | ((fill & 0xFF) >> 3)) as u16;
    unsafe {
        let line = (framebuffer.buffer as *mut u16).add(line_no as usize);
        for i in start..start + length { core::ptr::write_volatile(line.add((i as u32 * framebuffer.line_width) as usize), fill565); }
    }
}

#[cfg(not(target_arch = "arm"))]
fn host_framebuffer() -> *mut u32 {
    static mut HOST_FRAMEBUFFER: *mut u32 = core::ptr::null_mut();
    unsafe {
        if HOST_FRAMEBUFFER.is_null() {
            let layout = core::alloc::Layout::from_size_align(0x300000, 4).unwrap();
            HOST_FRAMEBUFFER = crate::alloc::alloc::alloc_zeroed(layout) as *mut u32;
        }
        HOST_FRAMEBUFFER
    }
}

fn create_window(zero0: i32, zero2: i32, width: i32, height: i32, color_space: ColorSpace) -> *mut Window {
    let (bits_per_pixel, reg_bit) = match color_space { ColorSpace::RGB565 => (16u32, 4u32), _ => (32u32, 7u32) };
    let new_window = unsafe { crate::alloc::alloc::alloc(core::alloc::Layout::new::<Window>()) as *mut Window };
    if new_window.is_null() { return core::ptr::null_mut(); }
    unsafe {
        *new_window = Window::default();
        (*new_window).width = width;
        (*new_window).height = height;
        (*new_window).line_bytes = width as u32 * (bits_per_pixel / 8);
        #[cfg(target_arch = "arm")]
        let fb_ptr = CLCD_FRAMEBUFFER as usize as *mut u32;
        #[cfg(not(target_arch = "arm"))]
        let fb_ptr = host_framebuffer();
        create_framebuffer(&mut (*new_window).framebuffer, fb_ptr, width, height, width, color_space);
        write_reg(CLCD, 0x20, (reg_bit << 8) | 0x200000);
        write_reg(CLCD, 0x24, (*new_window).framebuffer.buffer as u32);
        write_reg(CLCD, 0x28, width as u32);
        write_reg(CLCD, 0x2C, 0);
        write_reg(CLCD, 0x30, ((width as u32) << 16) | height as u32);
        write_reg(CLCD, 0x38, 0);
        write_reg(CLCD, 0x3C, 0);
        write_reg(CLCD, 0x34, ((zero0 as u32) << 16) | zero2 as u32);
        let v = read_reg(CLCD, 0x4);
        write_reg(CLCD, 0x4, v | 0x10);
        let v = read_reg(CLCD, 0x10);
        write_reg(CLCD, 0x10, v | 0x80);
        (*new_window).created = 1;
    }
    new_window
}

fn create_framebuffer(framebuffer: &mut Framebuffer, framebuffer_addr: *mut u32, width: i32, height: i32, line_width: i32, color_space: ColorSpace) {
    framebuffer.buffer = framebuffer_addr;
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

pub fn lcd_set_backlight_level(level: i32) {
    if level == 0 {
        let _ = pmu_write_regs(&BACKLIGHT_OFF_DATA, 1);
    } else {
        let mut data = BACKLIGHT_DATA;
        let level = level.min(LCD_MAX_BACKLIGHT as i32) as u32;
        for item in data.iter_mut() {
            if item.reg as u32 == LCD_BACKLIGHT_REG { item.data = (level & LCD_BACKLIGHT_REGMASK) as u8; }
        }
        let _ = pmu_write_regs(&data, data.len() as i32);
    }
}

pub fn register_commands() {
    fn cmd_backlight(argv: &[String]) -> u32 {
        if argv.len() < 2 {
            crate::util::buffer_printf(&format!("Usage: {} <0-{}>\r\n", argv[0], LCD_MAX_BACKLIGHT));
            return crate::error::EINVAL;
        }
        let level = crate::util::parse_number_u32(&argv[1]) as i32;
        lcd_set_backlight_level(level);
        crate::util::buffer_printf(&format!("backlight set to {}\r\n", level));
        0
    }
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "backlight",
        description: "set the backlight level",
        routine: cmd_backlight,
    });
}
