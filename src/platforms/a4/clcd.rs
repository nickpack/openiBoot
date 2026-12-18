//! Port of `plat-a4/clcd.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::{clock_gate_switch, clock_set_divisor, CalculatedFrequencyTable, TicksPerSec};
use super::gpio::{gpio_pin_output, gpio_pulldown_configure};
use super::mipi_dsim::*;
use super::platform::*;
use super::pmu::{pmu_write_reg, pmu_write_regs};
use super::timer::udelay;
use crate::error::{EINVAL, SUCCESS};
use crate::platforms::mmio::{get_bits, read_reg, write_reg};
use crate::platforms::types::{
    ColorSpace, Framebuffer, OnOff, PMURegisterData, Window, OFF, ON,
};
use crate::util;

pub const PINOT_GAMMA_TABLES: [GammaTableDescriptor; 9] = [
    GammaTableDescriptor {
        panel_id_match: 0x00970548, panel_id_mask: 0x00FFFF7F,
        table0: GammaTable { data: [
            0x0074CA62, 0x00001DD0, 0x4D374D0D, 0x40D000D3, 0x03434003, 0x0000D00D, 0x00000000, 0x07000070, 
            0x0D0001C0, 0xD3743400, 0xD0D34D34, 0xC01C0034, 0x34D0D701, 0x1C00000D, 0x4D0D0000, 0xC0700003, 
            0x000000C1, 0x00000000, 
        ] },
        table1: GammaTable { data: [
            0x401DCA62, 0xDD000077, 0xDC771DDD, 0x40D0D0DD, 0x34343403, 0x00D000D0, 0x70000000, 0x07007000, 
            0x03400070, 0xD0D34D00, 0x34343434, 0x71C1C000, 0x40034070, 0x1C71C1C3, 0x340D01C7, 0xC01C0000, 
            0x000000C1, 0x00000000, 
        ] },
        table2: GammaTable { data: [
            0x001DCA62, 0x34000074, 0x4DDDDDDD, 0x00000037, 0x0D000000, 0x70000000, 0x70007000, 0x701C0700, 
            0x000001C0, 0x4DD00D00, 0xD0D34DD3, 0x70700034, 0xD34D1C1C, 0x001C3434, 0xD34D001C, 0x00003434, 
            0x00000000, 0x00000000, 
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x00C20548, panel_id_mask: 0x00FFFF7F,
        table0: GammaTable { data: [
            0xD071CA62, 0xDD34071D, 0xC71C771D, 0x0340D34D, 0x000000D0, 0x71DC1C00, 0x7771DDC7, 0x7771D377, 
            0x0071DDDC, 0xD0D07000, 0xD374D34D, 0xD0D34DDD, 0xD374D0D0, 0x01C0034D, 0x34001C07, 0x4DD34000, 
            0x00000037, 0x00000000, 
        ] },
        table1: GammaTable { data: [
            0x4001CA62, 0xC74D001C, 0x71C07071, 0xC00D0377, 0xD0003401, 0xDC71C1C0, 0xDDC77771, 0xDDC774DD, 
            0x00077771, 0x34000007, 0x4D34D34D, 0x000D0D37, 0x77743400, 0x00000377, 0x40000007, 0x43434003, 
            0x00000003, 0x00000000, 
        ] },
        table2: GammaTable { data: [
            0x0CAC0A62, 0xC1D3401D, 0x01C00001, 0x000D371C, 0x00000070, 0x71DC7070, 0xDDDC7777, 0x71DDDDDD, 
            0x0071DDC7, 0xD3407000, 0x374DD34D, 0x003434DD, 0x374D0000, 0x0700034D, 0x0D00701C, 0x00000000, 
            0x00000000, 0x00000000, 
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x00B30689, panel_id_mask: 0x00FFFFBF,
        table0: GammaTable { data: [
            0x4CAC0A62, 0x71DDD000, 0x70034377, 0x701C0700, 0x1DC71C70, 0xDDDC7777, 0x77777771, 0xC77771DC, 
            0xC71DC71D, 0x1C070071, 0x000001C0, 0x00000070, 0x00000000, 0x1C01C1D0, 0xC71C1C1C, 0xD001C771, 
            0x00000374, 0x00000000, 
        ] },
        table1: GammaTable { data: [
            0x4CAC0A62, 0xC7137400, 0x070034DD, 0x701C1C70, 0xC771C71C, 0xDDDDDDDD, 0x77777771, 0x77771DC7, 
            0xC71DC71C, 0x1C070071, 0x000001C0, 0x00000000, 0x00000000, 0x00700774, 0x70701C07, 0x0D0771C7, 
            0x000000DD, 0x00000000, 
        ] },
        table2: GammaTable { data: [
            0x1341CA62, 0x77777400, 0x00003437, 0xC001C000, 0x71C1C701, 0x1C71DDC7, 0xC71DC777, 0x71C71C71, 
            0x01C71C70, 0x007001C0, 0x40000000, 0x40000003, 0xC4000003, 0xC7070701, 0x4D3771C1, 0xDC7774D3, 
            0x000000DD, 0x00000000, 
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x00970689, panel_id_mask: 0x00FFFFBF,
        table0: GammaTable { data: [
            0x004DCE22, 0x1C01C740, 0xC034D000, 0x1C0771C1, 0x001C0700, 0x00D00000, 0x34D0340D, 0xD34D0D34, 
            0x71C03434, 0x1C71DDC7, 0x1C1C71C7, 0x00700700, 0x10007007, 0x1C1C0000, 0x0D37771C, 0x0707740D, 
            0x000000C7, 0x00000000, 
        ] },
        table1: GammaTable { data: [
            0xB04DCE22, 0x1C1C7432, 0x000D1C00, 0x1DC771C7, 0x1C70701C, 0x00000000, 0xD0034034, 0xD0D0D0D0, 
            0x1CD34374, 0x771C771C, 0x71C71C1C, 0x1C001C00, 0x0001C000, 0x0734001D, 0xDDDC1C1C, 0x01C74D34, 
            0x00000C1C, 0x00000000, 
        ] },
        table2: GammaTable { data: [
            0x1D0DCE22, 0x01C774D0, 0x00DC7400, 0x00070000, 0x40000000, 0x4340D003, 0x377434D3, 0xDDD374DD, 
            0x071C0D34, 0x1C1C1C77, 0x1C01C71C, 0x70007000, 0x00747000, 0x77770070, 0x00034377, 0x00000000, 
            0x00000000, 0x00000000, 
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x00E50689, panel_id_mask: 0x00FFFFBF,
        table0: GammaTable { data: [
            0xD01DCA62, 0xD340001D, 0x00003434, 0xD0D00000, 0x74DD3400, 0x34D34D37, 0x0340D034, 0x00000D00, 
            0x0000000D, 0x1C71C000, 0x1C7071C7, 0x4D34DC77, 0x701D34D3, 0xD0D1C000, 0xDDD34D34, 0x701C7774, 
            0x000000C0, 0x00000000, 
        ] },
        table1: GammaTable { data: [
            0x741DCA62, 0x4D340007, 0x000034D3, 0x034001C0, 0x4DD0D000, 0xD0D0D0D3, 0x00000D00, 0x7A400000, 
            0x00D00000, 0xDC701C00, 0x71C71C71, 0xD37771C7, 0x07434D34, 0x4000001C, 0x713774D3, 0x0001C71C, 
            0x00000000, 0x00000000, 
        ] },
        table2: GammaTable { data: [
            0x001DCA62, 0xD3400071, 0xD0D03434, 0x4DD340D0, 0x71DC74D3, 0xD3777777, 0x40D3434D, 0x00D00D03, 
            0x00034034, 0x71C1C1C0, 0xC71C1C70, 0x4D34D371, 0x1C01C4D3, 0x40D001C0, 0x40340D03, 0x03403403, 
            0x00000000, 0x00000000, 
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x00D10B08, panel_id_mask: 0x00FFFF7F,
        table0: GammaTable { data: [
            0x71DDD122, 0x01001D00, 0x370C0D05, 0x74DD34D0, 0x70034D37, 0x374D0000, 0xDDD374DD, 0xD00D0374, 
            0x00000000, 0x70701C00, 0x0001C070, 0x71C74000, 0x1C1C1C70, 0x01C007D3, 0x07000007, 0x00007000, 
            0x0000000C, 0x00000000, 
        ] },
        table1: GammaTable { data: [
            0x35E82822, 0x1D001DDD, 0x4DD14747, 0xD374DF7A, 0x377771DD, 0x000D000D, 0x434D3434, 0x40D0D0D3, 
            0x00340003, 0x00000000, 0x1C007000, 0x74000000, 0x1C71DC77, 0x00D31C1C, 0x0D00001C, 0x00000D00, 
            0x0000C000, 0x00000000, 
        ] },
        table2: GammaTable { data: [
            0x4D00D422, 0x10D07077, 0x0DD045D7, 0xDDD37773, 0xD0DDDDDD, 0xDD000000, 0x071C771D, 0xD37771C7, 
            0xD00D0D34, 0x00000000, 0x000001C0, 0x70713400, 0xC71DC71C, 0xC1C07034, 0x000001C1, 0x0000D007, 
            0x00000000, 0x00000000, 
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x00C20B08, panel_id_mask: 0x00FFFF7F,
        table0: GammaTable { data: [
            0xD0004022, 0x1C77401D, 0x0071DD34, 0xC77774D0, 0x001C01C1, 0x0771DC1C, 0xC070701C, 0x3771C1C1, 
            0xD034D34D, 0x40000340, 0x00000003, 0xD0000000, 0xDC713400, 0x001C34DD, 0x0D000D00, 0x774D0000, 
            0x00000003, 0x00000000, 
        ] },
        table1: GammaTable { data: [
            0x341C4022, 0x0774001D, 0x01C4D0D7, 0x4DD0032B, 0x701C71DC, 0x777771C0, 0x71DC7713, 0xDDC771C7, 
            0xD0D3434D, 0x00340340, 0x0340000D, 0x34340034, 0x71DD0D34, 0x0D3771C0, 0x1C71D034, 0x1CD31C77, 
            0x000000C0, 0x00000000, 
        ] },
        table2: GammaTable { data: [
            0xD0004022, 0x01C4D071, 0x01C71340, 0xDD34D0D0, 0x71DC7771, 0x4DD37777, 0xDDD37777, 0x0D374DDD, 
            0x00034000, 0x0700001C, 0x0701C070, 0x001C0070, 0x74D0D34D, 0x37707070, 0xC7743434, 0x007741C1, 
            0x0000000C, 0x00000000, 
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x00A40B08, panel_id_mask: 0x00FFFF7F,
        table0: GammaTable { data: [
            0x4071CA62, 0x74D07077, 0x07070777, 0xD3771C1C, 0x71DDC000, 0x00000077, 0x000D0000, 0x01C00000, 
            0xDC771C1C, 0xDDDDDDDD, 0x1C777774, 0x1D001C1C, 0x000001C0, 0xC0003700, 0x1C070001, 0x77740070, 
            0x00000037, 0x00000000, 
        ] },
        table1: GammaTable { data: [
            0x01DDCA62, 0xD001C774, 0x771DDD34, 0xD34DDDDC, 0x1DC71C00, 0x00071C77, 0x0001C000, 0x701C0000, 
            0x1C71C070, 0x71C771C7, 0xC071C71C, 0x1D000001, 0x00000000, 0x00D0C1C0, 0xD0340340, 0x40003740, 
            0x000000C3, 0x00000000, 
        ] },
        table2: GammaTable { data: [
            0x001DCA62, 0xD0000774, 0xC71C7774, 0x03777771, 0x777707A4, 0x01C77777, 0x00070070, 0x71C07007, 
            0x7771C71C, 0x777774DC, 0x74DDDD37, 0x001C01C7, 0x34DD3410, 0x31E9034D, 0x0D034034, 0x77434034, 
            0x0000DDDC, 0x00000000, 
        ] },
    },
    GammaTableDescriptor {
        panel_id_match: 0x008A0B08, panel_id_mask: 0x00FFFF7F,
        table0: GammaTable { data: [
            0xC4040422, 0x00740075, 0x1C71DDD0, 0x07D0DDC7, 0x340340D3, 0x77777771, 0x00D37777, 0x01C00000, 
            0xDDC70707, 0xDDDDDDDD, 0xDDDDDDDD, 0x0001C001, 0x0D00D000, 0xDDDDDDC7, 0xC007071D, 0x74000701, 
            0x00000003, 0x00000000, 
        ] },
        table1: GammaTable { data: [
            0x72B10422, 0xC100132B, 0x0071D0CA, 0x77007000, 0x0D377003, 0x777774DD, 0x34374DD3, 0x1C0001C0, 
            0x1DC7071C, 0x37777777, 0xD374DDDD, 0xDDD3774D, 0x032B1D34, 0xC0700340, 0x341C1C71, 0x0D000000, 
            0x00037700, 0x00000000, 
        ] },
        table2: GammaTable { data: [
            0x74040422, 0x071001D0, 0x71DDD340, 0x71C34D37, 0x00000003, 0x00D03400, 0x00340D0D, 0xC701C1C0, 
            0x37777771, 0x434D34DD, 0x4D34D0D3, 0xDDDD34D3, 0xD01DDDDD, 0x00034D34, 0x3401C01C, 0x04504034, 
            0x0000000C, 0x00000000, 
        ] },
    },
];
pub const ATV_VALUES: [u32; 256] = [
    0x10044, 0x11048, 0x1204C, 0x13050, 0x14050, 0x14054, 0x15058, 0x1605C,
    0x17060, 0x18064, 0x19068, 0x1A06C, 0x1B06C, 0x1B070, 0x1C074, 0x1D078,
    0x1E07C, 0x1F080, 0x20084, 0x21088, 0x22088, 0x2208C, 0x23090, 0x24094,
    0x25098, 0x2609C, 0x270A0, 0x280A4, 0x290A4, 0x290A8, 0x2A0AC, 0x2B0B0,
    0x2C0B4, 0x2D0B8, 0x2E0BC, 0x2F0C0, 0x300C4, 0x310C4, 0x310C8, 0x320CC,
    0x330D0, 0x340D4, 0x350D8, 0x360DC, 0x370E0, 0x380E0, 0x380E4, 0x390E8,
    0x3A0EC, 0x3B0F0, 0x3C0F4, 0x3D0F8, 0x3E0FC, 0x3F0FC, 0x3F100, 0x40104,
    0x41108, 0x4210C, 0x43110, 0x44114, 0x45118, 0x46118, 0x4611C, 0x47120,
    0x48124, 0x49128, 0x4A12C, 0x4B130, 0x4C134, 0x4D134, 0x4D138, 0x4E13C,
    0x4F140, 0x50144, 0x51148, 0x5214C, 0x53150, 0x54154, 0x55154, 0x55158,
    0x5615C, 0x57160, 0x58164, 0x59168, 0x5A16C, 0x5B170, 0x5C170, 0x5C174,
    0x5D178, 0x5E17C, 0x5F180, 0x60184, 0x61188, 0x6218C, 0x6318C, 0x63190,
    0x64194, 0x65198, 0x6619C, 0x671A0, 0x681A4, 0x691A8, 0x6A1A8, 0x6A1AC,
    0x6B1B0, 0x6C1B4, 0x6D1B8, 0x6E1BC, 0x6F1C0, 0x701C4, 0x711C8, 0x721C8,
    0x721CC, 0x731D0, 0x741D4, 0x751D8, 0x761DC, 0x771E0, 0x781E4, 0x791E4,
    0x791E8, 0x7A1EC, 0x7B1F0, 0x7C1F4, 0x7D1F8, 0x7E1FC, 0x7F200, 0x80200,
    0x80204, 0x81208, 0x8220C, 0x83210, 0x84214, 0x85218, 0x8621C, 0x8721C,
    0x87220, 0x88224, 0x89228, 0x8A22C, 0x8B230, 0x8C234, 0x8D238, 0x8E238,
    0x8E23C, 0x8F240, 0x90244, 0x91248, 0x9224C, 0x93250, 0x94254, 0x95258,
    0x96258, 0x9625C, 0x97260, 0x98264, 0x99268, 0x9A26C, 0x9B270, 0x9C274,
    0x9D274, 0x9D278, 0x9E27C, 0x9F280, 0xA0284, 0xA1288, 0xA228C, 0xA3290,
    0xA4290, 0xA4294, 0xA5298, 0xA629C, 0xA72A0, 0xA82A4, 0xA92A8, 0xAA2AC,
    0xAB2AC, 0xAB2B0, 0xAC2B4, 0xAD2B8, 0xAE2BC, 0xAF2C0, 0xB02C4, 0xB12C8,
    0xB22CC, 0xB32CC, 0xB32D0, 0xB42D4, 0xB52D8, 0xB62DC, 0xB72E0, 0xB82E4,
    0xB92E8, 0xBA2E8, 0xBA2EC, 0xBB2F0, 0xBC2F4, 0xBD2F8, 0xBE2FC, 0xBF300,
    0xC0304, 0xC1304, 0xC1308, 0xC230C, 0xC3310, 0xC4314, 0xC5318, 0xC631C,
    0xC7320, 0xC8320, 0xC8324, 0xC9328, 0xCA32C, 0xCB330, 0xCC334, 0xCD338,
    0xCE33C, 0xCF33C, 0xCF340, 0xD0344, 0xD1348, 0xD234C, 0xD3350, 0xD4354,
    0xD5358, 0xD635C, 0xD735C, 0xD7360, 0xD8364, 0xD9368, 0xDA36C, 0xDB370,
    0xDC374, 0xDD378, 0xDE378, 0xDE37C, 0xDF380, 0xE0384, 0xE1388, 0xE238C,
    0xE3390, 0xE4394, 0xE5394, 0xE5398, 0xE639C, 0xE73A0, 0xE83A4, 0xE93A8,
    0xEA3AC, 0xEB3B0, 0xEC3B0, 0xEC3B4, 0xED3B8, 0xEE3BC, 0xEF3C0, 0xEF3C0,
];

static LCD_INFO_TABLE: [LCDInfo; 4] = [
    // iPhone 4
    LCDInfo {
        name: "n90",
        unkn1: 0xA,
        driving_clock_frequency: 0x30EC6A0,
        dot_pitch: 0x146,
        width: 640,
        horizontal_back_porch: 0x47,
        horizontal_front_porch: 0x47,
        horizontal_sync_pulse_width: 0x49,
        height: 960,
        vertical_back_porch: 0xC,
        vertical_front_porch: 0xC,
        vertical_sync_pulse_width: 0x10,
        iv_clk: 0,
        ih_sync: 0,
        iv_sync: 0,
        iv_den: 0,
        bits_per_pixel: 24,
        unkn17: 3,
        unkn18: 0x8391643,
    },
    // iPad
    LCDInfo {
        name: "k48",
        unkn1: 0xA,
        driving_clock_frequency: 0x413B380,
        dot_pitch: 0x84,
        width: 1024,
        horizontal_back_porch: 0x85,
        horizontal_front_porch: 0x85,
        horizontal_sync_pulse_width: 0x87,
        height: 768,
        vertical_back_porch: 0xA,
        vertical_front_porch: 0xA,
        vertical_sync_pulse_width: 0xC,
        iv_clk: 0,
        ih_sync: 0,
        iv_sync: 0,
        iv_den: 0,
        bits_per_pixel: 18,
        unkn17: 3,
        unkn18: 0x644,
    },
    // iPod Touch 4G
    LCDInfo {
        name: "n81",
        unkn1: 0xA,
        driving_clock_frequency: 0x30EC6A0,
        dot_pitch: 0x146,
        width: 640,
        horizontal_back_porch: 0x47,
        horizontal_front_porch: 0x47,
        horizontal_sync_pulse_width: 0x49,
        height: 960,
        vertical_back_porch: 0xC,
        vertical_front_porch: 0xC,
        vertical_sync_pulse_width: 0x10,
        iv_clk: 0,
        ih_sync: 0,
        iv_sync: 0,
        iv_den: 0,
        bits_per_pixel: 24,
        unkn17: 3,
        unkn18: 0x8391643,
    },
    // aTV 2G
    LCDInfo {
        name: "720p",
        unkn1: 0xB,
        driving_clock_frequency: 0,
        dot_pitch: 0xF3,
        width: 1280,
        horizontal_back_porch: 0xDC,
        horizontal_front_porch: 0x6E,
        horizontal_sync_pulse_width: 0x28,
        height: 720,
        vertical_back_porch: 0x14,
        vertical_front_porch: 5,
        vertical_sync_pulse_width: 5,
        iv_clk: 0,
        ih_sync: 0,
        iv_sync: 0,
        iv_den: 0,
        bits_per_pixel: 24,
        unkn17: 5,
        unkn18: 0,
    },
];

static BACKLIGHT_OFF_DATA: PMURegisterData = PMURegisterData { reg: 0x68, data: 0x0 };
static BACKLIGHT_DATA: [PMURegisterData; 3] = [
    PMURegisterData { reg: 0x66, data: 0xD4 },
    PMURegisterData { reg: 0x67, data: 0x0 },
    PMURegisterData { reg: 0x68, data: 0x15 },
];

pub static mut CUR_FRAMEBUFFER: *mut u32 = core::ptr::null_mut();

pub static mut LCD_TABLE: *const LCDInfo = core::ptr::null();
pub static mut TIME_PER_MILLION_FRAMES: u32 = 0;
pub static mut CLCD_CLOCK_FREQUENCY: u32 = 0;

static mut GAMMA_VAR1: i32 = 0;
static mut GAMMA_VAR2: i32 = 0;
static mut GAMMA_VAR3: u8 = 0;

pub static mut CURRENT_WINDOW: *mut Window = core::ptr::null_mut();
pub static mut DISPLAYPIPE_USES_CLCD: i32 = 0;
pub static mut DISPLAYPIPE_USES_RGBOUT: i32 = 0;

pub static mut SYNC_FRAMEBUFFER_TO_DISPLAY_ACTIVATED: OnOff = OFF;
pub static mut FRAMEBUFFER_LAST_FILL: u32 = 0;

pub static mut PANEL_ID_INFO: *mut u8 = core::ptr::null_mut();
pub static mut DOT_PITCH: u32 = 0;
pub static mut DWORD_5FF3AE0C: u8 = 0;

#[inline]
pub const fn make_underrun_colour(r: u16, g: u16, b: u16) -> u32 {
    0x8000_0000 | (((r & 0x3FF) as u32) << 20) | (((g & 0x3FF) as u32) << 10) | ((b & 0x3FF) as u32)
}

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
    let _ = pmu_write_reg(0x6B, v1 as i32, 1);
    crate::tasks::task_sleep(10);
    let _ = pmu_write_reg(0x6C, v1 as i32 + 4, 1);
}

pub fn sub_5FF08870(arg: u8) {
    sub_5ff08870(arg);
}

fn poll_while(mut cond: impl FnMut() -> bool) {
    for _ in 0..1024 {
        if !cond() {
            return;
        }
        if cfg!(not(target_arch = "arm")) {
            return;
        }
    }
}

pub fn lcd_fill_switch(on_off: OnOff, color: u32) {
    unsafe {
        if on_off == ON {
            if color != 0 {
                FRAMEBUFFER_LAST_FILL = color;
            }
            if !CURRENT_WINDOW.is_null() {
                let win = &mut *CURRENT_WINDOW;
                framebuffer_fill(
                    &mut win.framebuffer as *mut Framebuffer,
                    0,
                    0,
                    win.framebuffer.width as i32,
                    win.framebuffer.height as i32,
                    color as i32,
                );
            }
            if DISPLAYPIPE_USES_CLCD != 0 {
                write_reg(CLCD, 0x50, read_reg(CLCD, 0x50) | 1);
            }
            if DISPLAYPIPE_USES_RGBOUT != 0 {
                write_reg(RGBOUT, 0x00, 9);
            }
        } else {
            if SYNC_FRAMEBUFFER_TO_DISPLAY_ACTIVATED == OFF {
                return;
            }
            if DISPLAYPIPE_USES_CLCD != 0 {
                write_reg(CLCD, 0x50, read_reg(CLCD, 0x50) & !1);
                poll_while(|| (read_reg(CLCD, 0x50) & 2) == 0);
            }
            if DISPLAYPIPE_USES_RGBOUT != 0 {
                write_reg(RGBOUT, 0x08, 1);
                poll_while(|| (read_reg(RGBOUT, 0x08) & 1) != 0);
            }
        }
        SYNC_FRAMEBUFFER_TO_DISPLAY_ACTIVATED = on_off;
    }
}

pub fn lcd_fill(color: u32) {
    lcd_fill_switch(ON, color);
}

pub fn lcd_shutdown() {
    unsafe {
        if !LCD_TABLE.is_null() {
            if !CURRENT_WINDOW.is_null() {
                let win = &mut *CURRENT_WINDOW;
                framebuffer_fill(
                    &mut win.framebuffer as *mut Framebuffer,
                    0,
                    0,
                    win.framebuffer.width as i32,
                    win.framebuffer.height as i32,
                    FRAMEBUFFER_LAST_FILL as i32,
                );
            }
            crate::tasks::task_sleep(TIME_PER_MILLION_FRAMES.wrapping_mul(2) as i32);

            // Removed because it halts for some reason. -Oranav
            // if ((*LCD_TABLE).unkn17 == 3) { pinot_quiesce(); }

            lcd_fill_switch(OFF, 0);
        }
    }
}

pub fn configure_clcd_clock(
    type_: u32,
    _zero0: i32,
    _zero1: i32,
    _zero2: i32,
    _zero3: i32,
    freq: u32,
) {
    if type_ == 0xA {
        if freq == 0 {
            return;
        }
        let base = unsafe { CalculatedFrequencyTable[3] };
        let div = base / freq;

        let mut div1: i32 = 31;
        while div1 >= 1 {
            if (div % div1 as u32) == 0 {
                break;
            }
            div1 -= 1;
        }

        if div1 == 0 {
            util::buffer_printf("clcd: Failed to find appropriate divisor for DISPLAY_PIPE!\n");
            return;
        }

        let div2 = div / div1 as u32;

        let _ = clock_set_divisor(14, div1 as u32);
        let _ = clock_set_divisor(36, div2);

        let clk = if div2 == 0 { 0 } else { (base / div1 as u32) / div2 };
        unsafe { CLCD_CLOCK_FREQUENCY = clk };
        util::buffer_printf(&format!("clcd: Clock configured at {}.\n", clk));
    }
}

pub fn configureLCDClock(
    type_: u32,
    zero0: i32,
    zero1: i32,
    zero2: i32,
    zero3: i32,
    freq: u32,
) {
    configure_clcd_clock(type_, zero0, zero1, zero2, zero3, freq);
}

pub fn displaypipe_init() -> i32 {
    let mut result = 0;
    unsafe {
        clock_gate_switch(0xB, ON); // HPERF2

        if LCD_TABLE.is_null() {
            LCD_TABLE = &LCD_INFO_TABLE[display_id() as usize];
        }

        if (*LCD_TABLE).unkn1 == 0xA {
            clock_gate_switch(0x12, ON); // DISPLAY_PIPE
            clock_gate_switch(0xF, ON);
            DISPLAYPIPE_USES_CLCD = 1;
        } else if (*LCD_TABLE).unkn1 == 0xB {
            // Hack
            return -1;
            // clock_gate_switch(0x13, ON); // RGBOUT
            // clock_gate_switch(0xD, ON);
            // DISPLAYPIPE_USES_RGBOUT = 1;
        }

        let lcd = &*LCD_TABLE;

        write_reg(
            display_pipe(),
            0x104C,
            read_reg(display_pipe(), 0x104C) | 0x10,
        );
        write_reg(
            display_pipe(),
            0x104C,
            (read_reg(display_pipe(), 0x104C) & 0xFFFFF8FF) | 0x100,
        );
        write_reg(
            display_pipe(),
            0x104C,
            (read_reg(display_pipe(), 0x104C) & 0xF800FFFF) | 0x4000000,
        );
        write_reg(
            display_pipe(),
            0x1030,
            (lcd.width << 16) | lcd.height,
        );
        let clcd_reg: u32 = if display_pipe() == 0x89000000 {
            0x180
        } else if display_pipe() == 0x89100000 {
            0x1C0
        } else {
            util::system_panic(&format!(
                "displaypipe_init: unsupported displaypipe_base_addr: 0x{:08x}\r\n",
                display_pipe()
            ))
        };
        write_reg(display_pipe(), 0x205C, (clcd_reg << 16) | 0x1F0);
        write_reg(display_pipe(), 0x2060, 0x90);
        write_reg(display_pipe(), 0x105C, 0x13880801);
        write_reg(display_pipe(), 0x2064, make_underrun_colour(0, 0, 0x3FF));

        if DISPLAYPIPE_USES_CLCD != 0 {
            write_reg(CLCD, 0x00, 0x100);
            poll_while(|| (read_reg(CLCD, 0x00) & 0x100) != 0);
            udelay(1);
            write_reg(CLCD, 0x00, 4);
            write_reg(CLCD, 0x04, 3);
            write_reg(CLCD, 0x14, 0x80000001);
            write_reg(CLCD, 0x18, 0x20408);
            if lcd.bits_per_pixel <= 18 {
                write_reg(CLCD, 0x14, read_reg(CLCD, 0x14) | 0x1110000);
            }
            write_reg(CLCD, 0x50, 0);
            write_reg(
                CLCD,
                0x54,
                (lcd.iv_clk << VIDCON1_IVCLKSHIFT)
                    | (lcd.ih_sync << VIDCON1_IHSYNCSHIFT)
                    | (lcd.iv_sync << VIDCON1_IVSYNCSHIFT)
                    | (lcd.iv_den << VIDCON1_IVDENSHIFT),
            );
            write_reg(
                CLCD,
                0x58,
                ((lcd.vertical_back_porch.wrapping_sub(1)) << VIDTCON_BACKPORCHSHIFT)
                    | ((lcd.vertical_front_porch.wrapping_sub(1)) << VIDTCON_FRONTPORCHSHIFT)
                    | ((lcd.vertical_sync_pulse_width.wrapping_sub(1))
                        << VIDTCON_SYNCPULSEWIDTHSHIFT),
            );
            write_reg(
                CLCD,
                0x5C,
                ((lcd.horizontal_back_porch.wrapping_sub(1)) << VIDTCON_BACKPORCHSHIFT)
                    | ((lcd.horizontal_front_porch.wrapping_sub(1)) << VIDTCON_FRONTPORCHSHIFT)
                    | ((lcd.horizontal_sync_pulse_width.wrapping_sub(1))
                        << VIDTCON_SYNCPULSEWIDTHSHIFT),
            );
            write_reg(
                CLCD,
                0x60,
                ((lcd.width.wrapping_sub(1)) << VIDTCON2_HOZVALSHIFT)
                    | ((lcd.height.wrapping_sub(1)) << VIDTCON2_LINEVALSHIFT),
            );
            let vtotal = (lcd.vertical_back_porch
                + lcd.vertical_front_porch
                + lcd.vertical_sync_pulse_width
                + lcd.height) as u64;
            let htotal = (lcd.horizontal_back_porch
                + lcd.horizontal_front_porch
                + lcd.horizontal_sync_pulse_width
                + lcd.width) as u64;
            let freq = if lcd.driving_clock_frequency == 0 {
                1
            } else {
                lcd.driving_clock_frequency as u64
            };
            TIME_PER_MILLION_FRAMES = ((1_000_000u64 * vtotal * htotal) / freq) as u32;
        }

        if DISPLAYPIPE_USES_RGBOUT != 0 {
            write_reg(RGBOUT, 0x08, 1);
            poll_while(|| (read_reg(RGBOUT, 0x08) & 1) != 0);
            write_reg(RGBOUT, 0x1C, 0);
            write_reg(RGBOUT, 0x24, 0);
            write_reg(RGBOUT, 0x50, lcd.width - 1);
            write_reg(RGBOUT, 0x44, lcd.height - 1);
            write_reg(RGBOUT, 0x04, 0x23);
            let some_value = read_reg(RGBOUT, 0x54);
            write_reg(RGBOUT, 0x54, some_value & 0xFFFE0F00);
            for loop_idx in 0..3u32 {
                let mut i: u32 = 0;
                while i <= 0x100 {
                    write_reg(RGBOUT, 0x54, i | some_value | ((0x14 + loop_idx) << 12));
                    let v = ATV_VALUES
                        .get(i as usize)
                        .copied()
                        .unwrap_or(ATV_VALUES[255]);
                    write_reg(RGBOUT, 0x58, v & 0xFFFFF);
                    i += 1;
                }
            }
            write_reg(RGBOUT, 0x4C, 9);
        }

        let color_space = ColorSpace::RGB888;

        let current_window = create_window(0, 0, lcd.width as i32, lcd.height as i32, color_space);
        if current_window.is_null() {
            return -1;
        }
        CURRENT_WINDOW = current_window;

        configure_clcd_clock(
            lcd.unkn1,
            0,
            0,
            0,
            0,
            lcd.driving_clock_frequency,
        );

        let mut panel_id: u32 = 0;
        if lcd.unkn17 == 3 {
            result = pinot_init(
                LCD_TABLE as *mut LCDInfo,
                color_space,
                &mut panel_id,
                current_window,
            );
            if result != 0 {
                lcd_fill_switch(OFF, 0);
                LCD_TABLE = core::ptr::null();
                return result;
            }
        } else {
            panel_id = 0;
        }

        if SYNC_FRAMEBUFFER_TO_DISPLAY_ACTIVATED == OFF {
            lcd_fill_switch(ON, FRAMEBUFFER_LAST_FILL);
        }

        let mut buffer1 = vec![0u32; 257];
        let mut buffer2 = vec![0u32; 257];
        let mut buffer3 = vec![0u32; 257];
        buffer1[0] = 1;
        let exp = 10i32 - (lcd.bits_per_pixel / 3) as i32;
        let divisor = if exp >= 0 && exp < 32 {
            256u32 >> exp
        } else {
            1
        };
        let mut cur_buf: usize = 0;
        while cur_buf != 256 {
            if divisor != 0 && ((cur_buf as u32 + 1) % divisor) == 1 {
                buffer1[cur_buf] = buffer1[cur_buf].wrapping_sub(1);
            }
            buffer1[cur_buf + 1] = buffer1[cur_buf].wrapping_add(4);
            buffer2[cur_buf] = buffer1[cur_buf];
            buffer3[cur_buf] = buffer1[cur_buf];
            cur_buf += 1;
        }
        buffer3[256] = buffer1[256];
        buffer2[256] = buffer1[256];

        if DISPLAYPIPE_USES_CLCD != 0 {
            install_gamma_tables(
                panel_id,
                257,
                buffer1.as_mut_ptr(),
                buffer2.as_mut_ptr(),
                buffer3.as_mut_ptr(),
            );
            set_window_buffer(4, buffer1.as_ptr());
            set_window_buffer(5, buffer2.as_ptr());
            set_window_buffer(6, buffer3.as_ptr());
            // SET_REG(CLCD + 0x2C, 1);
        }

        CUR_FRAMEBUFFER = (*current_window).framebuffer.buffer;
        crate::platforms::set_current_framebuffer((*current_window).framebuffer.buffer);
        crate::platforms::FRAMEBUFFER_HAS_INIT
            .store(true, core::sync::atomic::Ordering::Relaxed);

        result
    }
}

pub fn display_module_init() {
    let _ = displaypipe_init();
}

pub fn pinot_init(
    lcd: *mut LCDInfo,
    _colorspace: ColorSpace,
    panel_id: &mut u32,
    _current_window: *mut Window,
) -> i32 {
    unsafe {
        let lcd = &*lcd;
        let mut pinot_default_color: u32 = 0;
        let mut pinot_backlight_cal: u32 = 0;
        let mut pinot_panel_id: u32 = 0;

        util::buffer_printf("pinot_init()\r\n");
        DOT_PITCH = lcd.dot_pitch;
        if crate::platforms::device_is_ipad_1g() {
            gpio_pin_output(0x1404, 0);
        } else {
            gpio_pin_output(0x206, 0);
        }
        crate::tasks::task_sleep(10);
        mipi_dsim_init(lcd);
        if crate::platforms::device_is_ipad_1g() {
            gpio_pin_output(0x1404, 1);
        } else {
            gpio_pin_output(0x206, 1);
        }
        crate::tasks::task_sleep(6);
        mipi_dsim_write_data(5, 0, 0);
        udelay(10);
        mipi_dsim_framebuffer_on_off(ON);
        crate::tasks::task_sleep(25);

        if pinot_panel_id == 0 {
            let mut read_length: u32 = 15;
            let panel_id_info = Box::leak(Box::new([0u8; 16]));
            PANEL_ID_INFO = panel_id_info.as_mut_ptr();
            panel_id_info[0] = 0xB1; // -79
            if mipi_dsim_read_write(0x14, panel_id_info, &mut read_length) != 0
                || read_length <= 2
            {
                util::buffer_printf("pinot_init(): read of pinot panel id failed\r\n");
            } else {
                pinot_panel_id = ((panel_id_info[0] as u32) << 24)
                    | ((panel_id_info[1] as u32) << 16)
                    | (((panel_id_info[3] & 0xF0) as u32) << 8)
                    | (((panel_id_info[2] & 0xF8) as u32) << 4)
                    | (((panel_id_info[3] & 0xF) as u32) << 3)
                    | ((panel_id_info[2] & 0x7) as u32);
                pinot_default_color = if (panel_id_info[3] & 0x8) != 0 {
                    0x0
                } else {
                    0xFFFFFF
                };
                pinot_backlight_cal = panel_id_info[5] as u32;
                DWORD_5FF3AE0C = panel_id_info[4];
            }
        }
        util::buffer_printf(&format!(
            "pinot_init(): pinot_panel_id:      0x{:08x}\r\n",
            pinot_panel_id
        ));
        util::buffer_printf(&format!(
            "pinot_init(): pinot_default_color: 0x{:08x}\r\n",
            pinot_default_color
        ));
        util::buffer_printf(&format!(
            "pinot_init(): pinot_backlight_cal: 0x{:08x}\r\n",
            pinot_backlight_cal
        ));

        let mut on_off: u32 = 0;
        let bits = get_bits(pinot_panel_id, 8, 8);
        if bits.wrapping_sub(3) <= 1 || bits == 7 || bits == 8 {
            mipi_dsim_on_off(ON);
            on_off = 1;
        }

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

        if on_off == 0 {
            mipi_dsim_on_off(ON);
        }

        if crate::platforms::device_is_iphone4() {
            gpio_pulldown_configure(0x207, GPIOPDDisabled);
        }

        *panel_id = pinot_panel_id;

        if !crate::platforms::device_is_ipad_1g() {
            if DWORD_5FF3AE0C == 0 {
                return DWORD_5FF3AE0C as i32;
            }
            sub_5ff08870(DWORD_5FF3AE0C);
        }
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

    if crate::platforms::device_is_ipad_1g() {
        gpio_pin_output(0x1404, 0);
    } else {
        gpio_pin_output(0x206, 0);
    }
}

fn cmd_clcd_dump(_argv: &[String]) -> u32 {
    util::buffer_printf("DisplayPipe dump:\n");

    util::buffer_printf("Control regs:\n");
    util::buffer_dump_memory_with(display_pipe() + 0x1000, 24 * 4, |a| unsafe {
        read_reg(0, a)
    });

    util::buffer_printf("Blend regs:\n");
    util::buffer_dump_memory_with(display_pipe() + 0x2000, 26 * 4, |a| unsafe {
        read_reg(0, a)
    });

    util::buffer_printf("UI0 regs:\n");
    util::buffer_dump_memory_with(display_pipe() + 0x4000, 31 * 4, |a| unsafe {
        read_reg(0, a)
    });

    util::buffer_printf("UI1 regs:\n");
    util::buffer_dump_memory_with(display_pipe() + 0x5000, 31 * 4, |a| unsafe {
        read_reg(0, a)
    });

    util::buffer_printf("CLCD dump:\n");
    util::buffer_dump_memory_with(CLCD, 0x64, |a| unsafe { read_reg(0, a) });

    util::buffer_printf("MIPI DSIM dump:\n");
    util::buffer_dump_memory_with(MIPI_DSIM, 0x60, |a| unsafe { read_reg(0, a) });

    SUCCESS
}

fn install_gamma_table_helper(table: &mut &[u8]) -> u8 {
    unsafe {
        if GAMMA_VAR2 == 0 {
            let idx = GAMMA_VAR1.max(0) as usize;
            GAMMA_VAR3 = table.get(idx).copied().unwrap_or(0);
            GAMMA_VAR1 = GAMMA_VAR1.wrapping_add(1);
        }
        let ret = (GAMMA_VAR3 >> (GAMMA_VAR2 & 7)) & 0x3;
        GAMMA_VAR2 += 2;
        if GAMMA_VAR2 == 8 {
            GAMMA_VAR2 = 0;
        }
        ret
    }
}

unsafe fn install_gamma_table(maxi: i32, buffer: *mut u32, data: &[u32; 18]) {
    let bytes = data.as_ptr() as *const u8;
    let mut table: &[u8] = core::slice::from_raw_parts(bytes, 18 * 4);
    GAMMA_VAR1 = 0;
    GAMMA_VAR2 = 0;
    GAMMA_VAR3 = 0;

    let mut r4: u8 = 0;
    let mut r6: u16 = 0;
    let mut r8: u8 = 0;

    core::ptr::write_volatile(buffer, 0);
    let mut cur = 1usize;

    let mut i = 1i32;
    while i < maxi {
        match install_gamma_table_helper(&mut table) {
            0 => r4 = 0,
            1 => r4 = 1,
            2 => {
                let a = install_gamma_table_helper(&mut table);
                let b = install_gamma_table_helper(&mut table);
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

        core::ptr::write_volatile(buffer.add(cur), r6 as u32);
        cur += 1;
        i += 1;
    }
}

pub fn install_gamma_tables(
    panel_id: u32,
    maxi: i32,
    buffer1: *mut u32,
    buffer2: *mut u32,
    buffer3: *mut u32,
) {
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
        "No Gamma table found for display_id: 0x{:08x}\r\n",
        panel_id
    ));
}

pub fn set_window_buffer(window: u32, buffer: *const u32) {
    let size: u32 = if window == 7 { 225 } else { 256 };
    let window_bit = window << 12;
    unsafe {
        write_reg(CLCD, 0x34, window_bit | 0x10000);
        for cur_size in 0..size {
            let idx = cur_size as usize;
            let mut to_set = *buffer.add(idx);
            if window.wrapping_sub(4) <= 2 {
                to_set = (*buffer.add(idx + 1) & 0x3FF) | ((to_set << 10) & 0xFFC00);
            }
            write_reg(CLCD, 0x38, to_set | (1 << 31));
        }
        write_reg(CLCD, 0x34, 0);
    }
}

pub fn framebuffer_fill(
    framebuffer: *mut Framebuffer,
    x: i32,
    y: i32,
    mut width: i32,
    height: i32,
    fill: i32,
) {
    unsafe {
        let fb = &*framebuffer;
        if x >= fb.width as i32 {
            return;
        }
        if y >= fb.height as i32 {
            return;
        }
        if x + width > fb.width as i32 {
            width = fb.width as i32 - x;
        }
        let max_line = if y + height > fb.height as i32 {
            fb.height as i32
        } else {
            y + height
        };
        for line in y..max_line {
            if let Some(h) = fb.hline {
                h(&mut *framebuffer, x, line, width, fill);
            }
        }
    }
}

fn hline_rgb888(framebuffer: &mut Framebuffer, start: i32, line_no: i32, length: i32, fill: i32) {
    let fill = (fill as u32) & 0xFFFFFF;
    unsafe {
        let line = framebuffer
            .buffer
            .add((line_no as u32 * framebuffer.line_width) as usize);
        let stop = start + length;
        let mut i = start;
        while i < stop {
            core::ptr::write_volatile(line.add(i as usize), fill);
            i += 1;
        }
    }
}

fn vline_rgb888(framebuffer: &mut Framebuffer, start: i32, line_no: i32, length: i32, fill: i32) {
    let fill = (fill as u32) & 0xFFFFFF;
    unsafe {
        let line = framebuffer.buffer.add(line_no as usize);
        let stop = start + length;
        let mut i = start;
        while i < stop {
            core::ptr::write_volatile(
                line.add((i as u32 * framebuffer.line_width) as usize),
                fill,
            );
            i += 1;
        }
    }
}

fn hline_rgb565(framebuffer: &mut Framebuffer, start: i32, line_no: i32, length: i32, fill: i32) {
    let fill = fill as u32;
    let fill565 = ((((fill >> 16) & 0xFF) >> 3) << 11
        | (((fill >> 8) & 0xFF) >> 2) << 5
        | ((fill & 0xFF) >> 3)) as u16;
    unsafe {
        let line = (framebuffer.buffer as *mut u16)
            .add((line_no as u32 * framebuffer.line_width) as usize);
        let stop = start + length;
        let mut i = start;
        while i < stop {
            core::ptr::write_volatile(line.add(i as usize), fill565);
            i += 1;
        }
    }
}

fn vline_rgb565(framebuffer: &mut Framebuffer, start: i32, line_no: i32, length: i32, fill: i32) {
    let fill = fill as u32;
    let fill565 = ((((fill >> 16) & 0xFF) >> 3) << 11
        | (((fill >> 8) & 0xFF) >> 2) << 5
        | ((fill & 0xFF) >> 3)) as u16;
    unsafe {
        let line = (framebuffer.buffer as *mut u16).add(line_no as usize);
        let stop = start + length;
        let mut i = start;
        while i < stop {
            core::ptr::write_volatile(
                line.add((i as u32 * framebuffer.line_width) as usize),
                fill565,
            );
            i += 1;
        }
    }
}

fn create_framebuffer(
    framebuffer: &mut Framebuffer,
    framebuffer_addr: u32,
    width: i32,
    height: i32,
    line_width: i32,
    color_space: ColorSpace,
) {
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

fn create_window(
    _zero0: i32,
    _zero2: i32,
    width: i32,
    height: i32,
    color_space: ColorSpace,
) -> *mut Window {
    let (bits_per_pixel, reg_bit) = match color_space {
        ColorSpace::RGB565 => (16u32, 4u32),
        // default / RGB888
        _ => (32u32, 0u32),
    };

    let new_window = Box::leak(Box::new(Window::default())) as *mut Window;

    let line_bytes = width as u32 * (bits_per_pixel / 8);
    let byte_len = line_bytes as usize * height as usize;
    let words = ((byte_len + 3) / 4).max(1);
    let fb_vec = vec![0u32; words];
    let fb_full_ptr = Box::leak(fb_vec.into_boxed_slice()).as_mut_ptr();
    let fb_ptr = fb_full_ptr as u32;

    unsafe {
        (*new_window).created = 0;
        (*new_window).width = width;
        (*new_window).height = height;
        (*new_window).line_bytes = line_bytes;

        create_framebuffer(
            &mut (*new_window).framebuffer,
            fb_ptr,
            width,
            height,
            width,
            color_space,
        );
        // On host the heap address does not fit in the 32-bit field used by
        // the original code, so keep the real pointer for CPU-side drawing.
        if cfg!(not(target_arch = "arm")) {
            (*new_window).framebuffer.buffer = fb_full_ptr;
        }

        write_reg(display_pipe(), 0x4040, (reg_bit << 8) | 1);
        write_reg(display_pipe(), 0x4044, fb_ptr);
        write_reg(
            display_pipe(),
            0x4048,
            ((*new_window).line_bytes & 0xFFFFFFC0) | 2,
        );
        write_reg(display_pipe(), 0x4050, 0);
        write_reg(display_pipe(), 0x4060, ((width as u32) << 16) | height as u32);
        write_reg(display_pipe(), 0x2040, 0xFFFF0202);
        write_reg(display_pipe(), 0x404C, 1);
        write_reg(display_pipe(), 0x4074, 0x200060);
        write_reg(display_pipe(), 0x4078, 32);

        write_reg(
            display_pipe(),
            0x1038,
            read_reg(display_pipe(), 0x1038) | 0x100,
        );
        (*new_window).created = 1;
    }

    new_window
}

pub fn lcd_set_backlight_level(level: i32) {
    if crate::platforms::device_is_ipad_1g() {
        let _arg: u32 = 0x1000;
        clock_gate_switch(0x3E, ON);
        unsafe {
            let ticks = TicksPerSec as u64;
            let t = ticks
                .wrapping_add(1_999_999)
                .wrapping_mul(0x431BDE83u64);
            let v = ((((((t >> 32) >> 19).wrapping_sub(1)) & 0xFF) << 8) | 0x3) as u32;
            write_reg(0, 0xBF600000, v);
            let lvl = level as u32;
            write_reg(
                0,
                0xBF600018,
                ((_arg | 0x80) | (lvl & 0x7F)) | ((lvl & 0x780) << 1),
            );
            write_reg(0, 0xBF600014, 3);
            poll_while(|| (read_reg(0, 0xBF600014) & 1) == 0);
        }
        if level != 0 {
            gpio_pin_output(0x1403, 1);
        } else {
            gpio_pin_output(0x1403, 0);
        }
    } else {
        if level == 0 {
            pmu_write_regs(&[BACKLIGHT_OFF_DATA], 1);
        } else {
            let mut my_backlight_data = BACKLIGHT_DATA;
            if level <= LCD_MAX_BACKLIGHT as i32 {
                for entry in my_backlight_data.iter_mut() {
                    if entry.reg as u32 == LCD_BACKLIGHT_HIGH_REG {
                        entry.data = (level >> LCD_BACKLIGHT_HIGH_SHIFT) as u8;
                    } else if entry.reg as u32 == LCD_BACKLIGHT_LOW_REG {
                        entry.data = (level & LCD_BACKLIGHT_LOW_MASK as i32) as u8;
                    }
                }
            }
            pmu_write_regs(&my_backlight_data, my_backlight_data.len() as i32);
        }
    }
}

fn cmd_backlight(argv: &[String]) -> u32 {
    if argv.len() < 2 {
        let prog = argv.first().map(|s| s.as_str()).unwrap_or("");
        util::buffer_printf(&format!(
            "Usage: {} <0-{}>\r\n",
            prog, LCD_MAX_BACKLIGHT
        ));
        return EINVAL;
    }

    let level = util::parse_number_u32(&argv[1]);
    lcd_set_backlight_level(level as i32);
    util::buffer_printf(&format!("backlight set to {}\r\n", level));
    SUCCESS
}

pub fn register_commands() {
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "clcd_dump",
        description: "Dump the CLCD registers to the screen.",
        routine: cmd_clcd_dump,
    });
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "backlight",
        description: "set the backlight level",
        routine: cmd_backlight,
    });
}
