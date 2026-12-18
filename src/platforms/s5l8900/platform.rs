//! S5L8900 platform constants, shared types and memory layout.

#![allow(ambiguous_glob_reexports)]

#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
pub use super::registers::*;
pub use crate::platforms::types::*;

pub const SOC_NAME: &str = "s5l8900";
pub const I2C_BUS_COUNT: usize = 2;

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
    pub handler1: Option<super::super::types::TimerHandler>,
    pub handler2: Option<super::super::types::TimerHandler>,
    pub handler3: Option<super::super::types::TimerHandler>,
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

#[derive(Clone, Copy, Debug)]
pub struct I2CInfo {
    pub field_0: u32,
    pub frequency: u32,
    pub error_code: I2CError,
    pub is_write: bool,
    pub cursor: i32,
    pub state: super::super::types::I2CState,
    pub operation_result: i32,
    pub address: u32,
    pub iiccon_settings: u32,
    pub current_iicstat: u32,
    pub num_regs: i32,
    pub registers: *const u8,
    pub buffer_len: i32,
    pub buffer: *mut u8,
    pub iic_scl_gpio: u32,
    pub iic_sda_gpio: u32,
    pub register_iiccon: u32,
    pub register_iicstat: u32,
    pub register_iicadd: u32,
    pub register_iicds: u32,
    pub register_iiclc: u32,
    pub register_14: u32,
    pub register_18: u32,
    pub register_1c: u32,
    pub register_20: u32,
}

impl Default for I2CInfo {
    fn default() -> Self {
        I2CInfo {
            field_0: 0,
            frequency: 0,
            error_code: 0,
            is_write: false,
            cursor: 0,
            state: super::super::types::I2CState::I2CDone,
            operation_result: 0,
            address: 0,
            iiccon_settings: 0,
            current_iicstat: 0,
            num_regs: 0,
            registers: core::ptr::null(),
            buffer_len: 0,
            buffer: core::ptr::null_mut(),
            iic_scl_gpio: 0,
            iic_sda_gpio: 0,
            register_iiccon: 0,
            register_iicstat: 0,
            register_iicadd: 0,
            register_iicds: 0,
            register_iiclc: 0,
            register_14: 0,
            register_18: 0,
            register_1c: 0,
            register_20: 0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SPIRegister {
    pub control: u32,
    pub setup: u32,
    pub status: u32,
    pub pin: u32,
    pub tx_data: u32,
    pub rx_data: u32,
    pub clk_divider: u32,
    pub cnt: u32,
    pub idd: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct SPIInfo {
    pub word_size: i32,
    pub is_active_low: i32,
    pub last_clock_edge_missing: i32,
    pub clock_source: super::super::types::SPIClockSource,
    pub baud: i32,
    pub is_master: i32,
    pub option5: i32,
    pub tx_buffer: *const u8,
    pub tx_current_len: i32,
    pub tx_total_len: i32,
    pub rx_buffer: *mut u8,
    pub rx_current_len: i32,
    pub rx_total_len: i32,
    pub counter: i32,
    pub setup_options: i32,
    pub tx_done: i32,
    pub rx_done: i32,
}

impl Default for SPIInfo {
    fn default() -> Self {
        SPIInfo {
            word_size: 8,
            is_active_low: 0,
            last_clock_edge_missing: 0,
            clock_source: super::super::types::SPIClockSource::Pclk,
            baud: 0,
            is_master: 0,
            option5: 0,
            tx_buffer: core::ptr::null(),
            tx_current_len: 0,
            tx_total_len: 0,
            rx_buffer: core::ptr::null_mut(),
            rx_current_len: 0,
            rx_total_len: 0,
            counter: 0,
            setup_options: 0,
            tx_done: 0,
            rx_done: 0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DMARequest {
    pub started: i32,
    pub done: i32,
    pub handler: Option<super::super::types::DMAHandler>,
}

impl Default for DMARequest {
    fn default() -> Self {
        DMARequest { started: 0, done: 0, handler: None }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DMALinkedList {
    pub source: u32,
    pub destination: u32,
    pub next: *mut DMALinkedList,
    pub control: u32,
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
    pub frequency_base: super::super::types::FrequencyBase,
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
            frequency_base: super::super::types::FrequencyBase::Display,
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
