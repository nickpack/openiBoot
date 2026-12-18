//! S5L8900 platform constants, shared types and memory layout.

#![allow(ambiguous_glob_reexports)]

#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
pub use super::registers::*;
pub use crate::platforms::types::*;

pub const SOC_NAME: &str = "s5l8720";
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
    pub unk_reg4: u32,
    pub unk_reg5: u32,
    pub unk_reg6: u32,
    pub unk_reg7: u32,
    pub tx_buffer_len: u32,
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

// S5L8720 chip-id/epoch helpers.
#[inline]
pub const fn chipid_security_epoch(x: u32) -> u32 { get_bits(x, 0, 1) }
#[inline]
pub const fn chipid_power_epoch(x: u32) -> u32 { if get_bits(x, 4, 7) > 3 { 3 } else { 4 } }

pub const CLOCK_SECURITY_EPOCH_1_FREQUENCY: u32 = 24_000_000;
pub const CLOCK_SECURITY_EPOCH_0_FREQUENCY: u32 = 12_000_000;
pub const CLOCK_STATIC_INFREQ: u32 = 27_000_000;
pub const EventTimer: usize = 4;
pub const EVENT_TIMER: usize = 4;

pub const fn clock_clockpll(x: u32) -> u32 { get_bits(x, 12, 2).wrapping_sub(1) }
pub const fn clock_clockhasdivider(x: u32) -> u32 { get_bits(x, 30, 1) }
pub const fn clock_clockdivider(x: u32) -> u32 { (get_bits(x, 25, 5) + 1) << 1 }
pub const fn clock_buspll(x: u32) -> u32 { get_bits(x, 12, 2).wrapping_sub(1) }
pub const fn clock_bushasdivider(x: u32) -> u32 { get_bits(x, 22, 1) }
pub const fn clock_busdivider(x: u32) -> u32 { (get_bits(x, 17, 5) + 1) << 1 }
pub const fn clock_peripheralpll(x: u32) -> u32 { get_bits(x, 12, 2).wrapping_sub(1) }
pub const fn clock_peripheralhasdivider(x: u32) -> u32 { get_bits(x, 14, 1) }
pub const fn clock_peripheraldivider(x: u32) -> u32 { (get_bits(x, 9, 5) + 1) << 1 }
pub const fn clock_memorypll(x: u32) -> u32 { get_bits(x, 12, 2).wrapping_sub(1) }
pub const fn clock_memoryhasdivider(x: u32) -> u32 { get_bits(x, 6, 1) }
pub const fn clock_memorydivider(x: u32) -> u32 { (get_bits(x, 1, 5) + 1) << 1 }
pub const fn clock_unknownpll(x: u32) -> u32 { get_bits(x, 28, 2).wrapping_sub(1) }
pub const fn clock_unknowndivider(x: u32) -> u32 { get_bits(x, 16, 4) + 1 }
pub const fn clock_displaypll(x: u32) -> u32 { get_bits(x, 12, 2).wrapping_sub(1) }
pub const fn clock_displaydivider(x: u32) -> u32 { (get_bits(x, 4, 4) + 1) * (get_bits(x, 0, 4) + 1) }
pub const fn clock_pllmode_onoff(x: u32, y: u32) -> bool { ((x >> y) & 1) != 0 }
pub const fn clock_pllmode_use_security_epoch_infreq(x: u32, y: u32) -> bool { ((x >> (y + 4)) & 1) == 0 }

// Compatibility aliases used by the Rust ports of the S5L8720 drivers.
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

pub const VIC_MAX_INTERRUPT: usize = 0x40;
pub const VIC_INTERRUPT_SEPARATOR: u32 = 0x20;
pub const VIC0: u32 = 0x38E00000;
pub const VIC1: u32 = 0x38E01000;
pub const EDGEIC: u32 = 0x38E02000;
pub const EDGEICCONFIG0: u32 = 0;
pub const EDGEICCONFIG1: u32 = 4;
pub const EDGEIC_CONFIG0RESET: u32 = 0;
pub const EDGEIC_CONFIG1RESET: u32 = 0;

pub const PAGE_TABLE: u32 = RAMEnd - 0x4000;
pub const FREQUENCY_BASE: u32 = 12_000_000;

pub const fn get_spiclocktype(x: u32) -> u32 { get_bits(x, 24, 4) }
pub const fn power_id_epoch(x: u32) -> u32 { x >> 24 }
pub const fn clock_mdiv(x: u32) -> u32 { (x >> 8) & 0xFF }
pub const fn clock_pdiv(x: u32) -> u32 { (x >> 24) & 0x3F }
pub const fn clock_sdiv(x: u32) -> u32 { x & 0x7 }

pub const DMAC_INT_TC_STATUS: u32 = 0x4;
pub const DMAC_INT_TC_CLEAR: u32 = 0x8;
pub const DMAC_CONFIGURATION: u32 = 0x30;
pub const DMAC_CONFIGURATION_ENABLE: u32 = 0x1;
pub const DMA_CHANNEL_REG_SIZE: u32 = 0x20;
pub const DMAC0_CONTROL0: u32 = 0x10C;
pub const DMAC0_SRC_ADDRESS: u32 = 0x100;
pub const DMAC0_DEST_ADDRESS: u32 = 0x104;
pub const DMAC0_LLI: u32 = 0x108;
pub const DMAC0_CONFIGURATION: u32 = 0x110;
pub const DMAC0_CONTROL0_SWIDTHSHIFT: u32 = 0x12;
pub const DMAC0_CONTROL0_DWIDTHSHIFT: u32 = 0x15;
pub const DMAC0_CONTROL0_SBSIZESHIFT: u32 = 0xC;
pub const DMAC0_CONTROL0_DBSIZESHIFT: u32 = 0xF;
pub const DMAC0_CONTROL0_SIZEMASK: u32 = 0xFFF;
pub const DMAC0_CONTROL0_TERMINALCOUNTINTERRUPTENABLE: u32 = 31;
pub const DMAC0_CONTROL0_SOURCEAHBMASTERSELECT: u32 = 24;
pub const DMAC0_CONTROL0_DESTINATIONINCREMENT: u32 = 27;
pub const DMAC0_CONTROL0_SOURCEINCREMENT: u32 = 26;
pub const DMAC0_CONTROL0_WIDTHBYTE: u32 = 0;
pub const DMAC0_CONTROL0_WIDTHHALFWORD: u32 = 1;
pub const DMAC0_CONTROL0_WIDTHWORD: u32 = 2;
pub const DMAC0_CONFIGURATION_CHANNELENABLED: u32 = 1;
pub const DMAC0_CONFIGURATION_TERMINALCOUNTINTERRUPTMASK: u32 = 1 << 15;
pub const DMAC0_CONFIGURATION_FLOWCNTRLSHIFT: u32 = 11;
pub const DMAC0_CONFIGURATION_DESTPERIPHERALSHIFT: u32 = 6;
pub const DMAC0_CONFIGURATION_SRCPERIPHERALSHIFT: u32 = 1;
pub const DMAC0_CONFIGURATION_FLOWCNTRL_M2M: u32 = 0;
pub const DMAC0_CONFIGURATION_FLOWCNTRL_M2P: u32 = 1;
pub const DMAC0_CONFIGURATION_FLOWCNTRL_P2M: u32 = 2;
pub const DMAC0_CONFIGURATION_FLOWCNTRL_P2P: u32 = 3;

pub const RADIO_GPIO_BB_ON: u32 = 0x1807;
pub const PMU_IBOOTSTATE: u8 = 0xF;
pub const PMU_IBOOTDEBUG: u8 = 0x0;
pub const PMU_IBOOTSTAGE: u8 = 0x1;
pub const PMU_IBOOTERRORCOUNT: u8 = 0x2;
pub const PMU_IBOOTERRORSTAGE: u8 = 0x3;
