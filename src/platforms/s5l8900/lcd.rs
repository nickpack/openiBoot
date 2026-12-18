//! Port of `plat-s5l8900/lcd.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::{clock_gate_switch, clock_get_frequency};
use super::gpio::{gpio_custom_io, gpio_pin_output, gpio_pin_state};
use super::platform::*;
use super::pmu::pmu_write_regs;
use super::power::power_ctrl;
use super::spi::{spi_rx, spi_set_baud, spi_tx};
use super::timer::udelay;
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::{
    ColorSpace, Framebuffer, FrequencyBase, OnOff, PMURegisterData, Window, ON,
};
use core::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy)]
pub struct LCDInfo {
    pub freq_base: FrequencyBase,
    pub pixels_per_second: u32,
    pub width: u32,
    pub horizontal_back_porch: u32,
    pub horizontal_front_porch: u32,
    pub horizontal_sync_pulse_width: u32,
    pub height: u32,
    pub vertical_back_porch: u32,
    pub vertical_front_porch: u32,
    pub vertical_sync_pulse_width: u32,
    pub iv_clk: u32,
    pub ih_sync: u32,
    pub iv_sync: u32,
    pub iv_den: u32,
    pub otf_clock_divisor: u32,
}

const OPT_C: LCDInfo = LCDInfo {
    freq_base: FrequencyBase::Display,
    pixels_per_second: 10_800_000,
    width: 320,
    horizontal_back_porch: 15,
    horizontal_front_porch: 15,
    horizontal_sync_pulse_width: 16,
    height: 480,
    vertical_back_porch: 4,
    vertical_front_porch: 4,
    vertical_sync_pulse_width: 4,
    iv_clk: 1,
    ih_sync: 0,
    iv_sync: 0,
    iv_den: 0,
    otf_clock_divisor: 0,
};

static LCD_HAS_INIT: AtomicBool = AtomicBool::new(false);
static LCD_INIT_ATTEMPTED: AtomicBool = AtomicBool::new(false);
static mut CUR_TIMINGS: LCDInfo = OPT_C;

static GAMMA_TABLES: [GammaTableDescriptor; 10] = [
    GammaTableDescriptor { panel_id_match: 0x0000B300, panel_id_mask: 0x0000FF70,
        table0: GammaTable { data: [0x34328EB6, 0x34003400, 0x34003400, 0x0D000D00, 0x03400D00, 0x71DC771D, 0x00340D37, 0x000000D0, 0x1C007000, 0x01C1C070, 0xC771C707, 0xDDC7771D, 0xDC7771DD, 0xDDDDDDDD, 0x07477774, 0x70001C00, 0x00000E9C, 0x00000000] },
        table1: GammaTable { data: [0x343400F6, 0x434D0D0D, 0xD0D0D343, 0x34343434, 0x434D0D0D, 0x34000D03, 0x00007000, 0x1C070070, 0xC0700700, 0x71C1C1C1, 0xC7071C1C, 0xDC771C71, 0xC71DC71D, 0xDDDC771D, 0x0071D71D, 0xF701C01C, 0x00000000, 0x00000000] },
        table2: GammaTable { data: [0x74DDD0F6, 0xDD377777, 0x7774DDDD, 0xDDDDDD37, 0x77777774, 0x4034DDD3, 0x00D00003, 0x70070000, 0x1C070700, 0x7771C707, 0xDDDC7777, 0xDD377774, 0x434D3434, 0x03434343, 0x001D010D, 0xF701C01C, 0x00000000, 0x00000000] },
    },
    GammaTableDescriptor { panel_id_match: 0x0000D100, panel_id_mask: 0x0000FF70,
        table0: GammaTable { data: [0x34328EB6, 0x34003400, 0x34003400, 0x0D000D00, 0x03400D00, 0x71DC771D, 0x00340D37, 0x000000D0, 0x1C007000, 0x01C1C070, 0xC771C707, 0xDDC7771D, 0xDC7771DD, 0xDDDDDDDD, 0x07477774, 0x70001C00, 0x00000E9C, 0x00000000] },
        table1: GammaTable { data: [0x343400F6, 0x434D0D0D, 0xD0D0D343, 0x34343434, 0x434D0D0D, 0x34000D03, 0x00007000, 0x1C070070, 0xC0700700, 0x71C1C1C1, 0xC7071C1C, 0xDC771C71, 0xC71DC71D, 0xDDDC771D, 0x0071D71D, 0xF701C01C, 0x00000000, 0x00000000] },
        table2: GammaTable { data: [0x74DDD0F6, 0xDD377777, 0x7774DDDD, 0xDDDDDD37, 0x77777774, 0x4034DDD3, 0x00D00003, 0x70070000, 0x1C070700, 0x7771C707, 0xDDDC7777, 0xDD377774, 0x434D3434, 0x03434343, 0x001D010D, 0xF701C01C, 0x00000000, 0x00000000] },
    },
    GammaTableDescriptor { panel_id_match: 0x0000C200, panel_id_mask: 0x0000FF70,
        table0: GammaTable { data: [0x0DDD37F2, 0x1DDDD34D, 0x004D341C, 0x40D1C4D0, 0x003400D3, 0x1C000000, 0xDDDDDC1C, 0x00D34374, 0x0003400D, 0x00000000, 0x70000000, 0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x0001C034, 0x00000000, 0x00000000] },
        table1: GammaTable { data: [0x774DCA98, 0x00001C1C, 0x01C1DD34, 0x77774340, 0x70701C1C, 0xDDDC71C0, 0x03434DDD, 0x0000000D, 0x0001C000, 0xC07001C0, 0x00701C01, 0x0001C007, 0x0D00035C, 0x40D0D034, 0xD37434D3, 0xD34DD374, 0x0000000D, 0x00000000] },
        table2: GammaTable { data: [0x37774A98, 0x74DD374D, 0x34D374D3, 0x34D3434D, 0x74D34D34, 0xDD374DD3, 0xC771DDDD, 0x07071C1D, 0xD374D347, 0x34D34374, 0x0D343434, 0x34D3434D, 0xDDDD374D, 0x071C771D, 0x00007007, 0x340D00D0, 0x00000000, 0x00000000] },
    },
    GammaTableDescriptor { panel_id_match: 0x0000E510, panel_id_mask: 0x0000FF70,
        table0: GammaTable { data: [0xDDDDD0F2, 0xDDDDDDDD, 0xDDDDDDDD, 0x774DDDDD, 0x70777777, 0x00701C00, 0x74007000, 0xDDC71C70, 0x71DDD374, 0x340DD377, 0xD0D340D0, 0x034D0DD0, 0xC771DD0D, 0x34DDDC71, 0x71DC770C, 0x72945DC7, 0x00000000, 0x00000000] },
        table1: GammaTable { data: [0x771C74F2, 0xC771DC77, 0x71DC771D, 0xC771DC77, 0x01C7771D, 0x000001C0, 0x00340000, 0x00034000, 0x743401C0, 0x003434D3, 0x774D0000, 0x74DDDDD3, 0x00071D37, 0x3000D000, 0x001C0037, 0x770D0440, 0x00000003, 0x00000000] },
        table2: GammaTable { data: [0xDDDC74F2, 0xDDC7771D, 0x1DDC7771, 0x1DDC7777, 0x001DC777, 0x00000000, 0x77400000, 0xDD374C77, 0x71C774D0, 0x00034DDC, 0xDDDD340D, 0xD34D34DD, 0x707071DD, 0x0CDDC770, 0x34D34D37, 0x0045474D, 0x00000000, 0x00000000] },
    },
    GammaTableDescriptor { panel_id_match: 0x0000D110, panel_id_mask: 0x0000FF70,
        table0: GammaTable { data: [0xDDDDD0F2, 0x77777774, 0xDDDDDDD3, 0xD3777774, 0x001DDDDD, 0x1E903434, 0x07771DDC, 0x00377774, 0x74D34DD3, 0xD3407007, 0x0034374D, 0x34D34D0D, 0x1DC70D0D, 0x0DD34D0D, 0x77000000, 0x42B41D07, 0x00000004, 0x00000000] },
        table1: GammaTable { data: [0xD374D0F2, 0x74DD374D, 0xD374DDD3, 0x74DD374D, 0x40774DD3, 0x1F434DD3, 0x4071C71C, 0xDC0DDDC7, 0x1DD374DD, 0x77740000, 0x4D034377, 0x0D34DD37, 0xD01DC00D, 0x1C034D34, 0x44501C1C, 0x37770FDC, 0x00000000, 0x00000000] },
        table2: GammaTable { data: [0x4DC774F2, 0x7771DDDC, 0x1DDDDC77, 0xDDC77777, 0xCAC771DD, 0x700D34D0, 0xD007771C, 0x7DC000CA, 0x5C1C7070, 0x074D0D03, 0x0D34DDDC, 0x0003434D, 0xC7700000, 0x03707001, 0x2B400D00, 0xE8E8D528, 0x00D300DC, 0x00000000] },
    },
    GammaTableDescriptor { panel_id_match: 0x0000C210, panel_id_mask: 0x0000FF70,
        table0: GammaTable { data: [0xC1C771F2, 0x071C7071, 0x7071C1C7, 0x71C7071C, 0x075C1C70, 0x0D0D0000, 0x000000DC, 0x00000000, 0x400D0000, 0xC0000003, 0x77777701, 0x777771C7, 0x03400077, 0x4D31C1E9, 0x4D447777, 0x7404C3C3, 0x00000030, 0x00000000] },
        table1: GammaTable { data: [0x001C01F2, 0x00070007, 0xC001C007, 0x1C007001, 0x1D001C00, 0x701C001C, 0x1C01C003, 0xC1C0701C, 0x00070001, 0x1C001C00, 0x1DDDDDDC, 0xDDDDDC77, 0x4D340771, 0x71C07003, 0x71D44070, 0x0000030F, 0x00000003, 0x00000000] },
        table2: GammaTable { data: [0x1DC1C4F2, 0xC71C71C7, 0x71C71C71, 0x1C71C71C, 0x4D7071C7, 0x374DDDC7, 0xD3774DDD, 0x43434D34, 0x4DD374D3, 0xD34D34D3, 0x70070000, 0x7071C1C0, 0x74DDD000, 0x70000003, 0xC1C1C70C, 0x14284071, 0x00000037, 0x00000000] },
    },
    GammaTableDescriptor { panel_id_match: 0x0000C223, panel_id_mask: 0x0000FF77,
        table0: GammaTable { data: [0x1DC702A6, 0xC771DC77, 0xDD7471DD, 0x001C01CD, 0x77777774, 0x377000D0, 0x00000007, 0x00000000, 0x00000000, 0xC7007000, 0x1C1C7071, 0xC0707070, 0x1C707001, 0x1DD34D00, 0x401DC707, 0x001374D3, 0x00000030, 0x00000000] },
        table1: GammaTable { data: [0x34D3A4A6, 0x434D0D0D, 0x1C74D0D3, 0x001C71C7, 0x01DD3774, 0x00DC000D, 0x434000D0, 0xD0343403, 0x000340D0, 0x00000000, 0x00700000, 0x0007001C, 0x34340000, 0x4D0D00D0, 0x700D0343, 0x37774000, 0x00000300, 0x00000000] },
        table2: GammaTable { data: [0x0340C3A6, 0x400D0034, 0x035DD003, 0x1D000000, 0xDD0001C7, 0xD000DF4D, 0x34034000, 0xD0340D00, 0x1C000000, 0x1C1C0700, 0xC71DC71C, 0x1DC71C71, 0x00707777, 0xC0070000, 0x70701C01, 0x15CAC070, 0x0000031D, 0x00000000] },
    },
    GammaTableDescriptor { panel_id_match: 0x0000C220, panel_id_mask: 0x0000FF77,
        table0: GammaTable { data: [0x340D1CF6, 0xD00D0340, 0x40D00D00, 0x03403403, 0x7740D00D, 0x00DDDDDC, 0x1C0701C0, 0x071C71C7, 0x1C07001C, 0x4DD37777, 0xC1C771D3, 0xDDDDDC71, 0x07007774, 0x1C01C000, 0x34010070, 0x00000700, 0x00000003, 0x00000000] },
        table1: GammaTable { data: [0x3774D0F6, 0x4DD3774D, 0x374DD377, 0xDD3774DD, 0xD71D3774, 0x00037340, 0xC0007000, 0x00001C01, 0x71C070D0, 0x07071DC7, 0xC70701C0, 0x001DC71D, 0x00000000, 0xC7070070, 0x1D37771D, 0x034371C7, 0x00000000, 0x00000000] },
        table2: GammaTable { data: [0x137134F6, 0x77777777, 0x77777777, 0xDDDDDDDC, 0xD01DDDDD, 0x70003034, 0x1C1C0700, 0x0007071C, 0x377701C0, 0x77774DDD, 0xDDDDDDC7, 0xD34D374D, 0x070701C1, 0x701C0707, 0x001C034C, 0x000444D0, 0x00000000, 0x00000000] },
    },
    GammaTableDescriptor { panel_id_match: 0x0000D123, panel_id_mask: 0x0000FF77,
        table0: GammaTable { data: [0x1C71C4F2, 0x71C71C77, 0xDC71C71C, 0x71C71C71, 0x001C71DC, 0x340740D0, 0x1C707000, 0x40D03777, 0x4DDD3743, 0x71C1C073, 0xC1C701C0, 0xDDDDDD01, 0xDDDDDDC0, 0x0701C034, 0x4D01C707, 0xA0AD34D3, 0x00038A48, 0x00000000] },
        table1: GammaTable { data: [0x771C74F2, 0x1DC771DC, 0xDC771C77, 0x771DC771, 0xC1C771DC, 0x01D1C1C1, 0x77770700, 0xD00D3777, 0xDDDDD340, 0xC701C034, 0x1C000701, 0xC7777400, 0xC771C00D, 0xD34DDDDD, 0x000074D0, 0x0728101C, 0x00000030, 0x00000000] },
        table2: GammaTable { data: [0x1C71C4F2, 0xC71C71C7, 0x71C71C71, 0x1C71C71C, 0x071C71C7, 0x00740070, 0xDDC7070D, 0x0D0D0DDD, 0x0D3434D0, 0xC7771C00, 0x700701DD, 0x74DD0000, 0xDDDDC003, 0x000D0DDD, 0x1D000000, 0x8A5071C7, 0x000010E2, 0x00000000] },
    },
    GammaTableDescriptor { panel_id_match: 0x0000E522, panel_id_mask: 0x0000FF77,
        table0: GammaTable { data: [0x00328EB6, 0x00D00000, 0x0D000000, 0x40000000, 0x00000003, 0x771C7000, 0xC77401DC, 0x34D37771, 0x77771D34, 0x00340037, 0x4D34D340, 0x40000003, 0xC0701C13, 0x0C00340D, 0x34DD34D3, 0x135D774D, 0x000000D0, 0x00000000] },
        table1: GammaTable { data: [0x01C071F2, 0x01C07007, 0xC0701C07, 0x701C0701, 0x000701C0, 0x00000070, 0x1C707000, 0xC771DC77, 0x01C1DC71, 0x1C1C0707, 0x07071DC7, 0xD1C000D0, 0xC4000000, 0x7001C1C1, 0x0340DC00, 0x73DD1100, 0x00000003, 0x00000000] },
        table2: GammaTable { data: [0xC07071F2, 0x070701C1, 0xC070701C, 0x070701C1, 0x00701C1C, 0xC707001C, 0x00001C71, 0x1C000000, 0xD00D7000, 0x1C000000, 0x0D007070, 0x07000D00, 0x7135C070, 0x7771C71C, 0x0000C037, 0xA4A11C00, 0x00000010, 0x00000000] },
    },
];

pub static mut CURRENT_WINDOW: *mut Window = core::ptr::null_mut();
static mut NUM_WINDOWS: i32 = 0;
pub static mut NEXT_FRAMEBUFFER: u32 = 0;
pub static mut LCD_INIT_REGISTER_COUNT: i32 = 0;
pub static mut LCD_PANEL_ID: u32 = 0;

pub static mut CUR_FRAMEBUFFER: *mut u32 = core::ptr::null_mut();
pub static mut CURRENT_FRAMEBUFFER: *mut u32 = core::ptr::null_mut();

static TMD_INIT_REGISTERS: [u16; 46] = [
    0x6B2E, 0x1943, 0x1844, 0x901D, 0xC030, 0x11E, 0x1831, 0x1832, 0x633, 0x634,
    0x1137, 0x23B, 0x213C, 0x3E1F, 0x3E20, 0xE21, 0x422, 0x623D, 0x43E, 0xD140,
    0xE441, 0x942, 0x4848, 0x4A49, 0x684A, 0x204B, 0x514C, 0x264D, 0x434E, 0x484F,
    0x4A50, 0x6851, 0x2057, 0x5158, 0x2666, 0x4367, 0x869, 0x416A, 0x6D6B, 0x206C,
    0x724, 0x3A25, 0x4327, 0xE452, 0x39, 0x55,
];
static SE_INIT_REGISTERS: [u16; 67] = [
    0x139, 0x113, 0x841D, 0x3F, 0x30, 0x11E, 0x162, 0x1431, 0x1432, 0x433,
    0xC34, 0x5635, 0xC37, 0x63B, 0x413C, 0x628, 0xB29, 0x351F, 0x3520, 0x1921,
    0x2922, 0x3723, 0x1C3D, 0xF3E, 0x36, 0x38, 7, 0x108, 0xDD40, 0xEA41,
    0x942, 0x242E, 0x1443, 0x1044, 0xA47, 0xA348, 0x1849, 0xDD4A, 0xF4B, 0xC54C,
    0x744D, 0x1E4E, 0x74F, 0x1D50, 0xDD51, 0x1F57, 0xE858, 0x7466, 0x1E67, 0xC469,
    0x186A, 0xDE6B, 0x136C, 0xC624, 0x7825, 0x1E27, 0xE452, 0x42A, 0x5078, 0x79,
    0x8F7A, 0x17B, 0x287C, 0x7D, 0x177E, 0x17F, 0x55,
];
static SHARP_INIT_REGISTERS: [u16; 65] = [
    0x113, 0xD41D, 0x3F, 0xA030, 0x1954, 0x11E, 0x162, 0xA34, 0x4E35, 0x1531,
    0x1432, 0x533, 0x4237, 0x73B, 0x383C, 0x331F, 0x3320, 0xF21, 0x1722, 0x1F23,
    0x843D, 0x63E, 7, 0x108, 0xD140, 0xF441, 0x942, 0xA2E, 0x1743, 0x1944,
    0x847, 0xE248, 0xC49, 0xFC4A, 0xA4B, 0x674C, 0x704D, 0x374E, 0x274F, 0x1550,
    0xFB51, 0x1E57, 0xA958, 0x6C66, 0x3767, 0xE269, 0xC6A, 0xFD6B, 0xA6C, 0x6724,
    0x7425, 0x3727, 0xE852, 0x42A, 0x5078, 0x79, 0x8F7A, 0x17B, 0x287C, 0x7D,
    0x177E, 0x17F, 0xFF19, 0xFF1A, 0x55,
];
static SAMSUNG_INIT_REGISTERS: [u16; 45] = [
    0x452E, 0x102D, 0xF2B, 0x9646, 0x1547, 0x1143, 0x1044, 0x141D, 0x4030, 0x139,
    0x71E, 0x162, 0x1431, 0x1432, 0x733, 0xE34, 0x5635, 0x237, 0x443B, 0x213C,
    0x9A18, 0xAF48, 0x4549, 0x494A, 0x244B, 0x2C4C, 0x2A4D, 0x504E, 0x6452, 0x22A,
    0x28, 0x29, 0x7B1F, 0x7B20, 0x1421, 0x2C22, 0x7F23, 0x143D, 0x83E, 0xC36,
    0x1938, 0x7A40, 0x5041, 0x1942, 0x55,
];
static AUO_INIT_REGISTERS: [u16; 2] = [0xB90A, 0x55];

static BACKLIGHT_OFF_DATA: [PMURegisterData; 1] = [PMURegisterData { reg: 0x29, data: 0x0 }];
static BACKLIGHT_DATA: [PMURegisterData; 5] = [
    PMURegisterData { reg: 0x17, data: 0x1 },
    PMURegisterData { reg: 0x2A, data: 0x0 },
    PMURegisterData { reg: 0x28, data: 0x22 },
    PMURegisterData { reg: 0x29, data: 0x1 },
    PMURegisterData { reg: 0x2A, data: 0x6 },
];

pub fn framebuffer_dimensions() -> Option<(u32, u32)> {
    let info = unsafe { CUR_TIMINGS };
    Some((info.width, info.height))
}

pub fn lcd_setup() -> i32 {
    let mut backlight_level = 0i32;
    unsafe {
        NEXT_FRAMEBUFFER = 0x0fd0_0000;
        NUM_WINDOWS = 2;
    }
    if !LCD_HAS_INIT.load(Ordering::Relaxed) {
        if !LCD_INIT_ATTEMPTED.load(Ordering::Relaxed) {
            if init_display() == 0 {
                let env_bl = crate::nvram::nvram_getvar("backlight-level");
                if let Some(bl) = env_bl {
                    backlight_level = crate::util::parse_number_u32(&bl) as i32;
                }
                if backlight_level == 0 {
                    backlight_level = 20;
                }
                LCD_HAS_INIT.store(true, Ordering::Relaxed);
            } else {
                backlight_level = 0;
            }
            LCD_INIT_ATTEMPTED.store(true, Ordering::Relaxed);
        } else {
            backlight_level = 0;
        }
    }
    lcd_set_backlight_level(backlight_level);
    unsafe {
        let win = CURRENT_WINDOW;
        let fb = if win.is_null() { core::ptr::null_mut() } else { (*win).framebuffer.buffer };
        CUR_FRAMEBUFFER = fb;
        CURRENT_FRAMEBUFFER = fb;
        crate::platforms::set_current_framebuffer(fb);
    }
    0
}

pub fn lcd_shutdown() {
    lcd_fill(0);
    udelay(40_000);
    lcd_set_backlight_level(0);
    lcd_fill(0xFFFF_FFFF);
    udelay(40_000);
    syrah_quiesce();
}

pub fn lcd_fill(color: u32) {
    unsafe {
        let win = CURRENT_WINDOW;
        if !win.is_null() {
            let fb = &mut (*win).framebuffer as *mut Framebuffer;
            framebuffer_fill(fb, 0, 0, (*win).framebuffer.width, (*win).framebuffer.height, color);
        }
    }
}

fn init_display() -> i32 {
    unsafe { CUR_TIMINGS = OPT_C; }
    power_ctrl(POWER_LCD, ON);
    clock_gate_switch(LCD_CLOCKGATE1, ON);
    clock_gate_switch(LCD_CLOCKGATE2, ON);
    unsafe {
        if read_reg(LCD, VIDCON0) & VIDCON0_ENVID_F != 0 {
            syrah_quiesce();
        }
        write_reg(LCD, VIDCON0, read_reg(LCD, VIDCON0) & !VIDCON0_ENVID_F);
    }
    gpio_pin_output(LCD_GPIO_PIXEL_CLOCK_ENABLE as i32, 0);
    unsafe { write_reg(LCD, LCD_CON, 1) };
    init_lcd(unsafe { &CUR_TIMINGS });
    unsafe { write_reg(LCD, 0x24, 0) };
    let (w, h) = unsafe { (CUR_TIMINGS.width, CUR_TIMINGS.height) };
    let win = create_window(0, 0, w, h, ColorSpace::RGB565);
    if win.is_null() {
        return -1;
    }
    lcd_fill(0);
    if syrah_init() != 0 {
        return -1;
    }
    install_gamma_tables(unsafe { LCD_PANEL_ID });
    0
}

struct GammaTableReader<'a> {
    table: &'a [u8],
    var1: usize,
    var2: i32,
    var3: u8,
}

impl<'a> GammaTableReader<'a> {
    fn new(table: &'a [u8]) -> Self {
        GammaTableReader { table, var1: 0, var2: 0, var3: 0 }
    }

    fn next(&mut self) -> u8 {
        if self.var2 == 0 {
            self.var3 = if self.var1 < self.table.len() { self.table[self.var1] } else { 0 };
            self.var1 += 1;
        }
        let to_ret = (self.var3 >> self.var2) & 0x3;
        self.var2 += 2;
        if self.var2 == 8 {
            self.var2 = 0;
        }
        to_ret
    }
}

fn install_gamma_tables(panel_id: u32) {
    for desc in GAMMA_TABLES.iter() {
        if (desc.panel_id_mask & panel_id) == desc.panel_id_match {
            crate::util::buffer_printf(&format!(
                "Installing gamma table 0x{:08x} / 0x{:08x}\r\n",
                desc.panel_id_match, desc.panel_id_mask
            ));
            let t0 = gamma_table_bytes(&desc.table0);
            let t1 = gamma_table_bytes(&desc.table1);
            let t2 = gamma_table_bytes(&desc.table2);
            install_gamma_table(0, &t0);
            install_gamma_table(1, &t1);
            install_gamma_table(2, &t2);
            return;
        }
    }
    crate::util::buffer_printf(&format!(
        "No matching gamma table found in {} tables\r\n",
        GAMMA_TABLES.len()
    ));
}

fn gamma_table_bytes(table: &GammaTable) -> [u8; 18 * 4] {
    let mut out = [0u8; 18 * 4];
    for (i, v) in table.data.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    out
}

fn install_gamma_table(table_no: i32, table: &[u8]) {
    let base_reg = match table_no {
        0 => LCD + 0x400,
        1 => LCD + 0x800,
        2 => LCD + 0xC00,
        _ => return,
    };
    let mut reader = GammaTableReader::new(table);
    let mut r4: u8 = 0;
    let mut r6: u16 = 0;
    let mut r8: u8 = 0;
    unsafe { write_reg(0, base_reg, 0) };
    let mut cur_reg = base_reg + 4;
    for i in 1..0xFF {
        match reader.next() {
            0 => r4 = 0,
            1 => r4 = 1,
            2 => {
                let a = reader.next();
                let b = reader.next();
                r4 = a | (b << 2);
                if (r4 & (1 << 3)) != 0 {
                    r4 |= 0xF0;
                }
            }
            3 => r4 = 0xFF,
            _ => {}
        }
        if i == 1 {
            r4 = r4.wrapping_add(8);
        }
        r8 = r8.wrapping_add(r4);
        r6 = r6.wrapping_add(r8 as u16);
        unsafe { write_reg(0, cur_reg, r6 as u32) };
        cur_reg += 4;
    }
    unsafe { write_reg(0, cur_reg, 0x3ff) };
}

fn create_window(zero0: i32, zero1: i32, width: u32, height: u32, color_space: ColorSpace) -> *mut Window {
    let current_no = unsafe { NUM_WINDOWS };
    if current_no > 5 {
        return core::ptr::null_mut();
    }
    unsafe { NUM_WINDOWS += 1; }
    let mut win = Box::new(Window::default());
    win.created = 0;
    win.width = width as i32;
    win.height = height as i32;
    win.lcd_con[0] = current_no as u32;
    win.lcd_con[1] = 1 << (5 - current_no);
    let stride = calculate_stride_len(color_space, 0, width as i32);
    let line_width = (width as i32 + stride) as u32;
    let bpp = match color_space { ColorSpace::RGB565 => 2u32, ColorSpace::RGB888 => 4u32 };
    win.line_bytes = line_width * bpp;
    let current_fb = unsafe { NEXT_FRAMEBUFFER };
    let size = win.line_bytes * height;
    unsafe { NEXT_FRAMEBUFFER = current_fb.wrapping_add(size).wrapping_add(0xFFF) & 0xFFFF_F000; }
    #[cfg(not(target_arch = "arm"))]
    let host_ptr: *mut u32 = {
        let mut pixels = vec![0u32; ((win.line_bytes * height + 3) / 4) as usize];
        let ptr = pixels.as_mut_ptr();
        core::mem::forget(pixels);
        ptr
    };
    #[cfg(target_arch = "arm")]
    let host_ptr = current_fb as usize as *mut u32;
    win.framebuffer.buffer = host_ptr;
    win.framebuffer.width = width;
    win.framebuffer.height = height;
    win.framebuffer.line_width = line_width;
    win.framebuffer.color_space = color_space;
    if color_space == ColorSpace::RGB888 {
        win.framebuffer.hline = Some(hline_rgb888);
        win.framebuffer.vline = Some(vline_rgb888);
    } else {
        win.framebuffer.hline = Some(hline_rgb565);
        win.framebuffer.vline = Some(vline_rgb565);
    }
    win.lcd_con_ptr = win.lcd_con.as_mut_ptr();
    let word_setting = if color_space == ColorSpace::RGB565 { 1 } else { 0 };
    set_window(current_no, word_setting, 0, color_space, width, host_ptr as usize as u32, 0, width, 0, height);
    set_layer(current_no, zero0, zero1);
    unsafe {
        let con2 = read_reg(LCD, LCD_CON2);
        write_reg(LCD, LCD_CON2, con2 | ((win.lcd_con[1] & 0x3F) << 2));
    }
    win.created = 1;
    let ptr = Box::into_raw(win);
    unsafe { CURRENT_WINDOW = ptr; }
    ptr
}

fn set_window(window: i32, word_setting: i32, zero1: i32, color_space: ColorSpace, width1: u32, framebuffer: u32, zero2: i32, width2: u32, zero3: i32, height: u32) {
    let nibbles_per_pixel: u32 = match color_space { ColorSpace::RGB565 => 4, ColorSpace::RGB888 => 8 };
    let x = ((width2 as i32 * nibbles_per_pixel as i32) >> 3) - ((zero2 * nibbles_per_pixel as i32) >> 3);
    let stride = if (x & 0x3) != 0 { 4 - (x & 0x3) } else if (width2 as i32 * nibbles_per_pixel as i32) & 0x7 != 0 { 4 } else { 0 };
    let sfn = (((stride & 0x7) as u32) << 24)
        | (((word_setting & 0x7) as u32) << 16)
        | (((zero1 & 0x3) as u32) << 12)
        | (((color_space as u32) & 0x7) << 8)
        | (((zero2 * nibbles_per_pixel as i32) as u32) & 0x7);
    let bytes_per_line = ((width1 * nibbles_per_pixel + 7) >> 3) << 2;
    let addr = (zero3 as u32) * bytes_per_line + framebuffer + ((((zero2 * nibbles_per_pixel as i32) >> 3) as u32) << 2);
    let size = ((height.wrapping_sub(zero3 as u32)) & 0xFFFF) | ((width2.wrapping_sub(zero2 as u32)) << 16);
    let qlen = (width2 * nibbles_per_pixel + 7) >> 3;
    let window_base = match window {
        1 => LCD + 0x58,
        2 => LCD + 0x70,
        3 => LCD + 0x88,
        4 => LCD + 0xA0,
        5 => LCD + 0xB8,
        _ => return,
    };
    unsafe {
        write_reg(0, window_base + 4, sfn);
        write_reg(0, window_base + 8, addr);
        write_reg(0, window_base + 12, size);
        write_reg(0, window_base, bytes_per_line);
        write_reg(0, window_base + 16, qlen);
    }
}

pub fn lcd_window_address(window: i32, framebuffer: u32) {
    let window_base = match window {
        1 => LCD + 0x58,
        2 => LCD + 0x70,
        3 => LCD + 0x88,
        4 => LCD + 0xA0,
        5 => LCD + 0xB8,
        _ => return,
    };
    unsafe { write_reg(0, window_base + 8, framebuffer) };
}

fn set_layer(window: i32, zero0: i32, zero1: i32) {
    let data = ((zero0 as u32) << 16) | zero1 as u32;
    let off = match window {
        1 => 0x6C,
        2 => 0x84,
        3 => 0x9C,
        4 => 0xB4,
        5 => 0xCC,
        _ => return,
    };
    unsafe { write_reg(LCD, off, data) };
}

fn calculate_stride_len(color_space: ColorSpace, _extra: i32, width: i32) -> i32 {
    let nibbles_per_pixel = match color_space { ColorSpace::RGB565 => 4, ColorSpace::RGB888 => 8 };
    let dd_per_line = (nibbles_per_pixel * width) / 8;
    if dd_per_line & 0x3 != 0 {
        4 - (dd_per_line & 0x3)
    } else if (nibbles_per_pixel * width) & 0x7 != 0 {
        4
    } else {
        0
    }
}

fn init_lcd(info: &LCDInfo) {
    unsafe { write_reg(LCD, WND_CON, 1) };
    let buffer = [0u32; 0x100];
    let num_windows = unsafe { NUM_WINDOWS };
    for i in 0..num_windows {
        set_window_buffer(i, &buffer);
    }
    for i in 0..num_windows {
        config_window(i, 0, 0, 1, 0);
        unsafe { write_reg(LCD, 0xDC + (i as u32) * 8, 0) };
    }
    unsafe {
        write_reg(LCD, 0x1EC, 0);
        write_reg(LCD, 0x1F0, 0);
        write_reg(LCD, 0x1F4, 0x10);
        write_reg(LCD, 0x1F8, 0);
        write_reg(LCD, 0x1FC, 0);
        let d4 = read_reg(LCD, 0xD4);
        write_reg(LCD, 0xD4, d4 & !(0x7 << 8));
        write_reg(LCD, 0xD4, read_reg(LCD, 0xD4) & !0x7);
        let con2 = read_reg(LCD, LCD_CON2);
        write_reg(LCD, LCD_CON2, (con2 & !((1 << 0) | (1 << 29))) | (1 << 0) | (1 << 29));
    }
    config_lcd(2, 2, 2);
    unsafe { write_reg(LCD, 0xC, 0) };
    unsafe {
        let con2 = read_reg(LCD, LCD_CON2);
        let con2 = (con2 & !(1 << 15)) | (1 << 15);
        let con2 = con2 & !(0x3F << 2);
        write_reg(LCD, LCD_CON2, con2 & !(1 << 1));
    }
    configure_lcd_clock(info);
}

fn set_window_buffer(window: i32, buffer: &[u32; 0x100]) {
    let base = match window {
        0 => LCD + 0x400,
        1 => LCD + 0x800,
        2 => LCD + 0xC00,
        _ => return,
    };
    for (i, value) in buffer.iter().enumerate() {
        unsafe { write_reg(0, base + (i as u32) * 4, *value) };
    }
}

fn config_window(window: i32, option28: u32, option16: u32, option12: u32, option0: u32) {
    let options = (option28 << 28) | (option16 << 16) | ((option12 & 0xF) << 12) | option0;
    let off = match window { 0 => 0xD8, 1 => 0xE0, 2 => 0xE8, _ => return };
    unsafe { write_reg(LCD, off, options) };
}

fn config_lcd(option20: u32, option24: u32, option16: u32) {
    let remap = |x: u32| match x { 0 => Some(2), 1 => Some(1), 2 => Some(0), _ => None };
    let (a, b, c) = match (remap(option20), remap(option24), remap(option16)) {
        (Some(a), Some(b), Some(c)) => (a, b, c),
        _ => return,
    };
    unsafe {
        let v = read_reg(LCD, LCD_CON2);
        let v = (v & !((0x3 << 16) | (0x3 << 20) | (0x3 << 24)))
            | ((c & 0x3) << 16) | ((a & 0x3) << 20) | ((b & 0x3) << 24);
        write_reg(LCD, LCD_CON2, v);
    }
}

fn configure_lcd_clock(info: &LCDInfo) {
    let clock_source = if info.freq_base == FrequencyBase::Bus {
        VIDCON0_BUSCLOCK
    } else if info.freq_base == FrequencyBase::Display {
        VIDCON0_DISPLAYCLOCK
    } else { return };
    let frequency = clock_get_frequency(info.freq_base);
    if info.pixels_per_second == 0 { return; }
    unsafe { CUR_TIMINGS.otf_clock_divisor = frequency / info.pixels_per_second; }
    let divisor = (frequency / info.pixels_per_second).max(1);
    let pixels_per_frame = (info.width + info.horizontal_back_porch + info.horizontal_front_porch + info.horizontal_sync_pulse_width)
        * (info.height + info.vertical_back_porch + info.vertical_front_porch + info.vertical_sync_pulse_width);
    let frames_per_1000s = if pixels_per_frame != 0 {
        ((frequency as u64 * 1_000_000) / divisor as u64 / pixels_per_frame as u64 / 1000) as u32
    } else { 0 };
    unsafe {
        write_reg(LCD, VIDCON1,
            ((if info.iv_clk != 0 { 1 } else { 0 }) << VIDCON1_IVCLKSHIFT)
            | ((if info.ih_sync != 0 { 1 } else { 0 }) << VIDCON1_IHSYNCSHIFT)
            | ((if info.iv_sync != 0 { 1 } else { 0 }) << VIDCON1_IVSYNCSHIFT)
            | ((if info.iv_den != 0 { 1 } else { 0 }) << VIDCON1_IVDENSHIFT));
        write_reg(LCD, VIDTCON3, 1);
        write_reg(LCD, VIDTCON0,
            (((info.vertical_back_porch.wrapping_sub(1)) & VIDTCON_BACKPORCHMASK) << VIDTCON_BACKPORCHSHIFT)
            | (((info.vertical_front_porch.wrapping_sub(1)) & VIDTCON_FRONTPORCHMASK) << VIDTCON_FRONTPORCHSHIFT)
            | (((info.vertical_sync_pulse_width.wrapping_sub(1)) & VIDTCON_SYNCPULSEWIDTHMASK) << VIDTCON_SYNCPULSEWIDTHSHIFT));
        write_reg(LCD, VIDTCON1,
            (((info.horizontal_back_porch.wrapping_sub(1)) & VIDTCON_BACKPORCHMASK) << VIDTCON_BACKPORCHSHIFT)
            | (((info.horizontal_front_porch.wrapping_sub(1)) & VIDTCON_FRONTPORCHMASK) << VIDTCON_FRONTPORCHSHIFT)
            | (((info.horizontal_sync_pulse_width.wrapping_sub(1)) & VIDTCON_SYNCPULSEWIDTHMASK) << VIDTCON_SYNCPULSEWIDTHSHIFT));
    }
    configure_clock_con0(divisor as i32, clock_source as i32, 0);
    unsafe {
        write_reg(LCD, VIDTCON2,
            (((info.width.wrapping_sub(1)) & VIDTCON2_HOZVALMASK) << VIDTCON2_HOZVALSHIFT)
            | (((info.height.wrapping_sub(1)) & VIDTCON2_LINEVALMASK) << VIDTCON2_LINEVALSHIFT));
    }
    crate::util::buffer_printf(&format!("fps set to: {}.{:03}\r\n", frames_per_1000s / 1000, frames_per_1000s % 1000));
}

fn configure_clock_con0(otf_clock_divisor: i32, clock_source: i32, option4: i32) {
    crate::util::buffer_printf(&format!("otf clock divisor: {}\r\n", otf_clock_divisor));
    unsafe {
        let v = read_reg(LCD, VIDCON0);
        let mask = (VIDCON0_CLOCKMASK << VIDCON0_CLOCKSHIFT)
            | (VIDCON0_OPTION4MASK << VIDCON0_OPTION4SHIFT)
            | (VIDCON0_OTFCLOCKDIVISORMASK << VIDCON0_OTFCLOCKDIVISORSHIFT);
        let v = (v & !mask)
            | (((clock_source as u32) & VIDCON0_CLOCKMASK) << VIDCON0_CLOCKSHIFT)
            | (((option4 as u32) & VIDCON0_OPTION4MASK) << VIDCON0_OPTION4SHIFT)
            | ((((otf_clock_divisor.max(1) as u32).wrapping_sub(1)) & VIDCON0_OTFCLOCKDIVISORMASK) << VIDCON0_OTFCLOCKDIVISORSHIFT);
        write_reg(LCD, VIDCON0, v);
    }
}

fn syrah_init() -> i32 {
    crate::util::buffer_printf("syrah_init() -- Hurray for displays\r\n");
    spi_set_baud(1, 1_000_000, crate::platforms::types::SPIWordSize::SpiWordSize8, 1, 1, 1);
    spi_set_baud(0, 500_000, crate::platforms::types::SPIWordSize::SpiWordSize8, 1, 0, 0);
    set_command_mode(ON);
    if crate::platforms::device_is_iphone_3g() {
        gpio_pin_output(LCD_GPIO_IPHONE_3G_ENABLE as i32, 0);
    }
    gpio_pin_output(lcd_gpio_mpl_rx_enable() as i32, 0);
    gpio_pin_output(LCD_GPIO_POWER_ENABLE as i32, 0);
    reset_lcd();
    gpio_pin_output(LCD_GPIO_POWER_ENABLE as i32, 1);
    udelay(10_000);

    if crate::platforms::device_is_ipod_touch_1g() {
        toggle_pixel_clock(ON);
        transmit_command_on_spi1(0x6D, 0x0);
        transmit_command_on_spi1(0x36, 0x8);
        udelay(15_000);
    } else if crate::platforms::device_is_iphone_3g() {
        toggle_pixel_clock(ON);
        transmit_command_on_spi1(0x6D, 0x0);
    } else if crate::platforms::device_is_iphone_2g() {
        transmit_command_on_spi1(0x6D, 0x40);
    }

    enter_register_mode();
    udelay(1000);
    set_panel_register(0x56, 0x8F);
    udelay(40_000);
    set_panel_register(0x5F, 1);
    transmit_short_command_on_spi1(0xDF);
    udelay(10_000);
    transmit_short_command_on_spi1(0x11);
    udelay(70_000);
    gpio_pin_output(lcd_gpio_mpl_rx_enable() as i32, 1);
    transmit_command_on_spi0(0x16, 0xFF);
    transmit_command_on_spi0(0x0, 0x10);
    transmit_command_on_spi0(0xA, 0x2);
    transmit_command_on_spi0(0x8, 0x1);
    for cmd in 2..=7 {
        transmit_command_on_spi0(cmd, 0);
    }
    transmit_command_on_spi0(0x0, 0x16);

    if !crate::platforms::device_is_ipod_touch_1g() {
        toggle_pixel_clock(ON);
        udelay(40_000);
    }

    set_panel_register(0x6D, 0x0);
    transmit_command_on_spi1(0x36, 0x8);
    udelay(30_000);

    let mut panel_id = [0u8; 3];
    for (idx, cmd) in [0xDAu8, 0xDB, 0xDC].iter().enumerate() {
        let lcd_command = [*cmd];
        gpio_pin_output(lcd_panel_cs() as i32, 0);
        spi_tx(lcd_panel_spi(), &lcd_command, 1, 1, 0);
        spi_rx(lcd_panel_spi(), &mut panel_id[idx..idx + 1], 1, 1, 0);
        gpio_pin_output(lcd_panel_cs() as i32, 1);
    }
    if (panel_id[2] & 0x7) == 1 || (panel_id[2] & 0x7) == 3 {
        panel_id[2] |= 0x8;
    }
    display_panel_info(panel_id);

    if (panel_id[2] & (1 << 3)) == 0 {
        enter_register_mode();
        udelay(1000);
        set_panel_register(0x55, 0x2);
        set_panel_register(0x2E, 0xA0);
        udelay(1000);
        if panel_id[1] == 0 || panel_id[1] == 0x80 {
            panel_id[0] = get_panel_register(0x5A) as u8;
            panel_id[1] = get_panel_register(0x5B) as u8;
            panel_id[2] = get_panel_register(0x5C) as u8;
            crate::util::buffer_printf("Trying to reading panel ID again...\r\n");
            display_panel_info(panel_id);
        }
        unsafe {
            match panel_id[1] {
                0xC2 => {
                    let mut custom: Option<Vec<u16>> = None;
                    let original_vcs = get_panel_register(0x47);
                    crate::util::buffer_printf(&format!("Original value of Vcs (0x47): 0x{:02x}\r\n", original_vcs));
                    if (panel_id[2] & 0x70) == 0 && panel_id[0] == 0x71 && original_vcs == 8 {
                        crate::util::buffer_printf("Overwriting TMD register 0x47 to 0x0B from 0x08\r\n");
                        let mut my_regs = TMD_INIT_REGISTERS.to_vec();
                        my_regs.push(0x0B47);
                        custom = Some(my_regs);
                    }
                    match custom {
                        Some(v) => {
                            let len = v.len();
                            LCD_INIT_REGISTERS = Box::leak(v.into_boxed_slice()).as_ptr();
                            LCD_INIT_REGISTER_COUNT = len as i32;
                        }
                        None => {
                            LCD_INIT_REGISTERS = TMD_INIT_REGISTERS.as_ptr();
                            LCD_INIT_REGISTER_COUNT = TMD_INIT_REGISTERS.len() as i32;
                        }
                    }
                }
                0xB3 => {
                    LCD_INIT_REGISTERS = SE_INIT_REGISTERS.as_ptr();
                    LCD_INIT_REGISTER_COUNT = SE_INIT_REGISTERS.len() as i32;
                }
                0xD1 => {
                    LCD_INIT_REGISTERS = SHARP_INIT_REGISTERS.as_ptr();
                    LCD_INIT_REGISTER_COUNT = SHARP_INIT_REGISTERS.len() as i32;
                }
                0xE5 => {
                    LCD_INIT_REGISTERS = SAMSUNG_INIT_REGISTERS.as_ptr();
                    LCD_INIT_REGISTER_COUNT = SAMSUNG_INIT_REGISTERS.len() as i32;
                }
                _ => {
                    crate::util::buffer_printf("Unknown panel, we are screwed.\r\n");
                    LCD_INIT_REGISTER_COUNT = 0;
                    LCD_INIT_REGISTERS = core::ptr::null();
                }
            }
        }
    } else {
        crate::util::buffer_printf("Autoboot display...\r\n");
        if (panel_id[2] & 0x7) == 1 {
            enter_register_mode();
            set_panel_register(0x7E, 0x0);
            set_panel_register(0x5F, 0x1);
            transmit_short_command_on_spi1(0xDF);
        }
        transmit_short_command_on_spi1(0x29);
        udelay(18_000);
        enter_register_mode();
        unsafe {
            if panel_id[1] == 0xD1 && (panel_id[2] & 0x7) == 2 && panel_id[0] == 0xA1 {
                LCD_INIT_REGISTERS = AUO_INIT_REGISTERS.as_ptr();
                LCD_INIT_REGISTER_COUNT = AUO_INIT_REGISTERS.len() as i32;
            } else {
                LCD_INIT_REGISTER_COUNT = 0;
                LCD_INIT_REGISTERS = core::ptr::null();
            }
        }
    }

    unsafe {
        LCD_PANEL_ID = ((panel_id[0] as u32) << 16) | ((panel_id[1] as u32) << 8) | panel_id[2] as u32;
    }
    let count = unsafe { LCD_INIT_REGISTER_COUNT };
    if count > 0 {
        crate::util::buffer_printf("Writing LCD init registers...\r\n");
        for i in 0..count as usize {
            let value = unsafe { *LCD_INIT_REGISTERS.add(i) };
            set_panel_register((value & 0xFF) as i32, (value >> 8) as i32);
        }
    }

    match panel_id[2] & 0x7 {
        0 => {
            crate::util::buffer_printf("Do init for Merlot\r\n");
            set_panel_register(0x2E, get_panel_register(0x2E) & 0x7F);
        }
        2 => {
            crate::util::buffer_printf("turning on parity error flag\r\n");
            set_panel_register(0x53, 0x5);
            set_panel_register(0xB, 0x10);
        }
        3 => {
            crate::util::buffer_printf("changing to continuous calibration mode 3\r\n");
            set_panel_register(0x50, 0x3);
            set_panel_register(0x55, 0xB);
        }
        1 => {
            set_panel_register(0x55, 0xB);
        }
        _ => {}
    }

    set_command_mode(crate::platforms::types::OFF);
    udelay(40_000);
    crate::util::buffer_printf("syrah_init success!\r\n");
    0
}

pub static mut LCD_INIT_REGISTERS: *const u16 = core::ptr::null();

fn display_panel_info(panel_id: [u8; 3]) {
    crate::util::buffer_printf(&format!("Syrah Panel ID (0x{:02x}{:02x}{:02x}):\r\n", panel_id[0], panel_id[1], panel_id[2]));
    crate::util::buffer_printf("   Build:          ");
    match panel_id[0] & 0xF0 {
        0x10 => crate::util::buffer_printf(&format!("EVT{} ", panel_id[0] & 0x0F)),
        0x50 => crate::util::buffer_printf(&format!("DVT{} ", panel_id[0] & 0x0F)),
        0x70 => crate::util::buffer_printf(&format!("PVT{} ", panel_id[0] & 0x0F)),
        0xA0 => crate::util::buffer_printf(&format!("MP{} ", panel_id[0] & 0x0F)),
        _ => crate::util::buffer_printf("UNKNOWN "),
    }
    crate::util::buffer_printf("\r\n   Type:           ");
    match panel_id[1] {
        0xC2 => crate::util::buffer_printf("TMD "),
        0xA4 => crate::util::buffer_printf("AUO "),
        0xB3 => crate::util::buffer_printf("SE "),
        0xD1 => crate::util::buffer_printf("SHARP "),
        0xE5 => crate::util::buffer_printf("SAMSUNG "),
        _ => crate::util::buffer_printf("UNKNOWN "),
    }
    crate::util::buffer_printf("\r\n   Project/Driver: ");
    match panel_id[2] & 0x70 {
        0x00 => crate::util::buffer_printf("M68/"),
        0x10 => crate::util::buffer_printf("N45/"),
        0x20 => crate::util::buffer_printf("N82/"),
        _ => crate::util::buffer_printf("UNKNOWN/"),
    }
    match panel_id[2] & 0x7 {
        0 => crate::util::buffer_printf("NSC-Merlot "),
        1 => crate::util::buffer_printf("Novatek-5.x "),
        2 => crate::util::buffer_printf("NSC-Muscat "),
        3 => crate::util::buffer_printf("Novatek-6.x "),
        _ => crate::util::buffer_printf("UNKNOWN "),
    }
    if (panel_id[2] & (1 << 3)) != 0 {
        crate::util::buffer_printf("AutoBoot Enabled ");
    }
    crate::util::buffer_printf("\r\n");
}

fn toggle_pixel_clock(swt: OnOff) {
    if swt == ON {
        unsafe {
            write_reg(LCD, LCD_0, 1);
            write_reg(LCD, VIDCON0, read_reg(LCD, VIDCON0) | 1);
        }
        gpio_custom_io(LCD_GPIO_PIXEL_CLOCK_ENABLE as i32, 0x2);
    } else {
        unsafe {
            write_reg(LCD, VIDCON0, read_reg(LCD, VIDCON0) & !1);
        }
        gpio_pin_output(LCD_GPIO_PIXEL_CLOCK_ENABLE as i32, 0);
        unsafe { write_reg(LCD, LCD_CON, 1) };
    }
}

fn reset_lcd() {
    let alt_reset_direction = if crate::platforms::device_is_iphone_3g() {
        detect_lcd_gpio_config() < 3
    } else {
        crate::platforms::device_is_ipod_touch_1g()
    };
    if alt_reset_direction {
        gpio_pin_output(LCD_GPIO_RESET as i32, 0);
        udelay(10_000);
        gpio_pin_output(LCD_GPIO_RESET as i32, 1);
    } else {
        gpio_pin_output(LCD_GPIO_RESET as i32, 1);
        udelay(10_000);
        gpio_pin_output(LCD_GPIO_RESET as i32, 0);
    }
}

fn set_command_mode(swt: OnOff) {
    if swt == ON {
        super::pmu::pmu_write_reg(LCD_I2C_COMMAND as i32, LCD_I2C_COMMANDMODE_ON as i32, 0);
    } else {
        super::pmu::pmu_write_reg(LCD_I2C_COMMAND as i32, LCD_I2C_COMMANDMODE_OFF as i32, 0);
    }
}

fn enter_register_mode() {
    let mut tries = 0;
    let mut status;
    loop {
        transmit_short_command_on_spi1(0xDE);
        status = get_panel_register(0x15);
        tries += 1;
        if tries >= 20000 {
            crate::util::buffer_printf(&format!("enter register mode timeout {:x}\r\n", status));
            break;
        }
        if (status & 0x1) == 1 {
            break;
        }
    }
}

fn transmit_command_on_spi0(command: i32, subcommand: i32) {
    let data = [command as u8, subcommand as u8];
    gpio_custom_io(LCD_GPIO_CONTROL_ENABLE as i32, 0x2 | 1);
    gpio_pin_output(lcd_cs() as i32, 0);
    spi_tx(lcd_spi(), &data, 2, 1, 0);
    gpio_pin_output(lcd_cs() as i32, 1);
    gpio_custom_io(LCD_GPIO_CONTROL_ENABLE as i32, 0x2 | 0);
}

fn transmit_command_on_spi1(command: i32, subcommand: i32) {
    let data = [command as u8, subcommand as u8];
    gpio_pin_output(lcd_panel_cs() as i32, 0);
    spi_tx(lcd_panel_spi(), &data, 2, 1, 0);
    gpio_pin_output(lcd_panel_cs() as i32, 1);
}

fn set_panel_register(reg: i32, value: i32) {
    let data = [reg as u8, value as u8];
    gpio_pin_output(lcd_panel_cs() as i32, 0);
    spi_tx(lcd_panel_spi(), &data, 2, 1, 0);
    gpio_pin_output(lcd_panel_cs() as i32, 1);
}

fn transmit_short_command_on_spi1(command: i32) {
    let data = [command as u8];
    gpio_pin_output(lcd_panel_cs() as i32, 0);
    spi_tx(lcd_panel_spi(), &data, 1, 1, 0);
    gpio_pin_output(lcd_panel_cs() as i32, 1);
}

fn get_panel_register(reg: i32) -> i32 {
    let lcd_command = [0x80u8 | reg as u8];
    let mut buffer = [0u8; 1];
    gpio_pin_output(lcd_panel_cs() as i32, 0);
    spi_tx(lcd_panel_spi(), &lcd_command, 1, 1, 0);
    spi_rx(lcd_panel_spi(), &mut buffer, 1, 1, 0);
    gpio_pin_output(lcd_panel_cs() as i32, 1);
    buffer[0] as i32
}

fn syrah_quiesce() {
    crate::util::buffer_printf("syrah_quiesce()\r\n");
    spi_set_baud(1, 1_000_000, crate::platforms::types::SPIWordSize::SpiWordSize8, 1, 1, 1);
    spi_set_baud(0, 500_000, crate::platforms::types::SPIWordSize::SpiWordSize8, 1, 0, 0);
    enter_register_mode();
    udelay(1000);
    set_panel_register(0x55, 0x2);
    udelay(40_000);
    set_panel_register(0x7A, 0xDF);
    set_panel_register(0x7B, 0x1);
    set_panel_register(0x7B, 0x1);
    transmit_short_command_on_spi1(0x10);
    udelay(50_000);
    set_panel_register(0x7B, 0x0);
}

fn framebuffer_fill(framebuffer: *mut Framebuffer, x: i32, y: i32, mut width: u32, height: u32, fill: u32) {
    unsafe {
        let fb = &mut *framebuffer;
        if x < 0 || y < 0 || x as u32 >= fb.width || y as u32 >= fb.height {
            return;
        }
        let x = x as u32;
        let y = y as u32;
        if x + width > fb.width { width = fb.width - x; }
        let max_line = if y + height > fb.height { fb.height } else { y + height };
        for line in y..max_line {
            if let Some(h) = fb.hline {
                h(fb, x as i32, line as i32, width as i32, fill as i32);
            }
        }
    }
}

fn hline_rgb888(framebuffer: &mut Framebuffer, start: i32, line_no: i32, length: i32, fill: i32) {
    let fill = (fill as u32) & 0x00FF_FFFF;
    unsafe {
        let line = framebuffer.buffer.add((line_no as u32 * framebuffer.line_width) as usize);
        for i in start..start + length {
            core::ptr::write_volatile(line.add(i as usize), fill);
        }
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
    let fill565 = (((((fill >> 16) & 0xFF) >> 3) << 11)
        | (((((fill >> 8) & 0xFF) >> 2) << 5))
        | ((fill & 0xFF) >> 3)) as u16;
    unsafe {
        let line = (framebuffer.buffer as *mut u16).add((line_no as u32 * framebuffer.line_width) as usize);
        for i in start..start + length {
            core::ptr::write_volatile(line.add(i as usize), fill565);
        }
    }
}

fn vline_rgb565(framebuffer: &mut Framebuffer, start: i32, line_no: i32, length: i32, fill: i32) {
    let fill = fill as u32;
    let fill565 = (((((fill >> 16) & 0xFF) >> 3) << 11)
        | (((((fill >> 8) & 0xFF) >> 2) << 5))
        | ((fill & 0xFF) >> 3)) as u16;
    unsafe {
        let line = (framebuffer.buffer as *mut u16).add(line_no as usize);
        for i in start..start + length {
            core::ptr::write_volatile(line.add((i as u32 * framebuffer.line_width) as usize), fill565);
        }
    }
}

pub fn lcd_set_backlight_level(level: i32) {
    if level == 0 {
        pmu_write_regs(&BACKLIGHT_OFF_DATA, 1);
    } else {
        let mut data = BACKLIGHT_DATA;
        if level <= LCD_MAX_BACKLIGHT {
            for entry in data.iter_mut() {
                if entry.reg as u32 == LCD_BACKLIGHT_REG {
                    entry.data = (level as u32 & LCD_BACKLIGHT_REGMASK) as u8;
                }
            }
        }
        pmu_write_regs(&data, data.len() as i32);
    }
}

pub fn register_commands() {
    fn cmd_backlight(argv: &[String]) -> u32 {
        if argv.len() < 2 {
            crate::util::buffer_printf(&format!("Usage: {} <0-45>\r\n", argv[0]));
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

fn detect_lcd_gpio_config() -> i32 {
    use core::sync::atomic::{AtomicBool as DetAtomicBool, AtomicI32 as DetAtomicI32, Ordering as DetOrdering};
    static HAS_DETECTED: DetAtomicBool = DetAtomicBool::new(false);
    static DETECTED_CONFIG: DetAtomicI32 = DetAtomicI32::new(0);
    if HAS_DETECTED.load(DetOrdering::Relaxed) {
        return DETECTED_CONFIG.load(DetOrdering::Relaxed);
    }
    let config = (if gpio_pin_state(LCD_GPIO_CONFIG3 as i32) != 0 { 1 } else { 0 })
        | ((if gpio_pin_state(LCD_GPIO_CONFIG2 as i32) != 0 { 1 } else { 0 }) << 1)
        | ((if gpio_pin_state(LCD_GPIO_CONFIG1 as i32) != 0 { 1 } else { 0 }) << 2);
    DETECTED_CONFIG.store(config, DetOrdering::Relaxed);
    HAS_DETECTED.store(true, DetOrdering::Relaxed);
    config
}
