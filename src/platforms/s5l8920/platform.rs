//! S5L8920 platform constants, layouts and helper definitions.

#![allow(ambiguous_glob_reexports)]

#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
pub use super::registers::*;
pub use crate::platforms::types::*;

pub const SOC_NAME: &str = "s5l8920";
pub const I2C_BUS_COUNT: usize = 3;

#[derive(Clone, Copy, Debug, Default)]
pub struct TimerRegisters {
    pub config: u32,
    pub state: u32,
    pub count_buffer: u32,
    pub count_buffer2: u32,
    pub prescaler: u32,
    pub cur_count: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TimerInfo {
    pub option6: bool,
    pub divider: u32,
    pub unknown1: u32,
    pub handler1: Option<TimerHandler>,
    pub handler2: Option<TimerHandler>,
    pub handler3: Option<TimerHandler>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GPIORegisters {
    pub con: u32,
    pub dat: u32,
    pub pud1: u32,
    pub pud2: u32,
    pub conslp1: u32,
    pub conslp2: u32,
    pub pudslp1: u32,
    pub pudslp2: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct UARTSettings {
    pub ureg: u32,
    pub baud: u32,
    pub sample_rate: u32,
    pub flow_control: OnOff,
    pub fifo: OnOff,
    pub mode: u32,
    pub clock: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct UARTRegisters {
    pub ulcon: u32,
    pub ucon: u32,
    pub ufcon: u32,
    pub umcon: u32,
    pub utrstat: u32,
    pub uerstat: u32,
    pub ufstat: u32,
    pub umstat: u32,
    pub utxh: u32,
    pub urxh: u32,
    pub ubaud: u32,
    pub udivslot: u32,
}

pub type I2CError = u32;

/// New-style I2C controller layout used by S5L8920 and A4.
#[derive(Clone, Copy, Debug)]
pub struct I2CInfo {
    pub unkn0: u32,
    pub unkn1: u32,
    pub is_write: i32,
    pub address: u32,
    pub operation_result: i32,
    pub state: I2CState,
    pub registers: *const u8,
    pub buffer_len: i32,
    pub buffer: *mut u8,
    pub iic_scl_gpio: u32,
    pub iic_sda_gpio: u32,
    pub interrupt: u8,
    pub register_0: u32,
    pub register_8: u32,
    pub register_c: u32,
    pub register_10: u32,
    pub register_14: u32,
    pub register_18: u32,
    pub register_20: u32,
    pub register_24: u32,
    pub clockgate: u8,
}

impl Default for I2CInfo {
    fn default() -> Self {
        I2CInfo {
            unkn0: 0,
            unkn1: 0,
            is_write: 0,
            address: 0,
            operation_result: 0,
            state: I2CState::I2CDone,
            registers: core::ptr::null(),
            buffer_len: 0,
            buffer: core::ptr::null_mut(),
            iic_scl_gpio: 0,
            iic_sda_gpio: 0,
            interrupt: 0,
            register_0: 0,
            register_8: 0,
            register_c: 0,
            register_10: 0,
            register_14: 0,
            register_18: 0,
            register_20: 0,
            register_24: 0,
            clockgate: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SPIRegister {
    pub control: u32,
    pub config: u32,
    pub status: u32,
    pub pin: u32,
    pub tx_data: u32,
    pub rx_data: u32,
    pub clk_div: u32,
    pub rx_count: u32,
    pub reg20: u32,
    pub reg24: u32,
    pub reg28: u32,
    pub reg2c: u32,
    pub reg30: u32,
    pub tx_count: u32,
    pub gate: u32,
    pub irq: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PhysicalAddressMap {
    pub logical_start: u32,
    pub logical_end: u32,
    pub physical_start: u32,
    pub size: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct LCDInfo {
    pub name: &'static str,
    pub unkn1: u32,
    pub driving_clock_frequency: u32,
    pub dot_pitch: u32,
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
    pub bits_per_pixel: u32,
    pub unkn17: u32,
    pub unkn18: u32,
}

impl Default for LCDInfo {
    fn default() -> Self {
        LCDInfo {
            name: "LCD",
            unkn1: 0,
            driving_clock_frequency: 0,
            dot_pitch: 0,
            width: 320,
            horizontal_back_porch: 0,
            horizontal_front_porch: 0,
            horizontal_sync_pulse_width: 0,
            height: 480,
            vertical_back_porch: 0,
            vertical_front_porch: 0,
            vertical_sync_pulse_width: 0,
            iv_clk: 0,
            ih_sync: 0,
            iv_sync: 0,
            iv_den: 0,
            bits_per_pixel: 32,
            unkn17: 0,
            unkn18: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GammaTable {
    pub data: [u32; 18],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GammaTableDescriptor {
    pub panel_id_match: u32,
    pub panel_id_mask: u32,
    pub table0: GammaTable,
    pub table1: GammaTable,
    pub table2: GammaTable,
}

// Compatibility helpers matching the C macros.
#[inline]
pub const fn chipid_get_gpio(x: u32) -> u32 { get_bits(x, 4, 2) }
#[inline]
pub const fn chipid_get_power_epoch(x: u32) -> u32 { get_bits(x, 9, 7) }
#[inline]
pub const fn gpio_fsel_major(port: u32) -> u32 { get_bits(port, 8, 5) }
#[inline]
pub const fn gpio_fsel_minor(port: u32) -> u32 { get_bits(port, 0, 3) }

pub const VIC_MAX_INTERRUPT: usize = VIC_MaxInterrupt as usize;
pub const VIC_INTERRUPT_SEPARATOR: u32 = VIC_InterruptSeparator;
pub const PAGE_TABLE: u32 = PageTable;
pub const AMC0: u32 = AMC0Map;
pub const TIMERS_COUNT: usize = NUM_TIMERS;

pub const AES: u32 = 0x38C00000;
pub const AES_CONTROL: u32 = 0x0;
pub const AES_GO: u32 = 0x4;
pub const AES_UNKREG0: u32 = 0x8;
pub const AES_STATUS: u32 = 0xC;
pub const AES_UNKREG1: u32 = 0x10;
pub const AES_KEYLEN: u32 = 0x14;
pub const AES_INSIZE: u32 = 0x18;
pub const AES_INADDR: u32 = 0x20;
pub const AES_OUTSIZE: u32 = 0x24;
pub const AES_OUTADDR: u32 = 0x28;
pub const AES_AUXSIZE: u32 = 0x2C;
pub const AES_AUXADDR: u32 = 0x30;
pub const AES_SIZE3: u32 = 0x34;
pub const AES_KEY: u32 = 0x4C;
pub const AES_TYPE: u32 = 0x6C;
pub const AES_IV: u32 = 0x74;
pub const AES_CLOCKGATE: u32 = 0xA;
