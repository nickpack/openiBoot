//! Common platform-facing types and constants shared by all SoCs.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
pub type OnOff = u32;
pub const ON: OnOff = 1;
pub const OFF: OnOff = 0;
pub const TRUE: bool = true;
pub const FALSE: bool = false;

pub type Boolean = bool;

pub const MMU_SECTION_SIZE: u32 = 0x10_0000;
pub const MMU_SECTION_MASK: u32 = 0xFFF0_0000;
pub const MMU_SECTION: u32 = 0x2;
pub const MMU_AP_NOACCESS: u32 = 0x0;
pub const MMU_AP_PRIVILEGEDONLY: u32 = 0xA00;
pub const MMU_AP_BOTH: u32 = 0xB00;
pub const MMU_AP_BOTHWRITE: u32 = 0xC00;
pub const MMU_EXECUTENEVER: u32 = 0x10;
pub const MMU_CACHEABLE: u32 = 0x8;
pub const MMU_BUFFERABLE: u32 = 0x4;

pub const DMA_ALIGN: u32 = 0x40;
pub const DMA_I2S0_RX: usize = 19;
pub const DMA_I2S0_TX: usize = 20;
pub const DMA_I2S1_RX: usize = 14;
pub const DMA_I2S1_TX: usize = 15;
pub const DMA_MEMORY: usize = 25;
pub const DMA_NAND: usize = 8;

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockDivisorCode {
    ClockDivisorCode0 = 0,
    ClockDivisorCode1 = 1,
    ClockDivisorCode2 = 2,
    ClockDivisorCode3 = 3,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrequencyBase {
    Clock = 0,
    Memory = 1,
    Bus = 2,
    Peripheral = 3,
    Unknown = 4,
    Display = 5,
    Fixed = 6,
    Timebase = 7,
    UsbPhy = 8,
    Nand = 9,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SPIClockSource {
    Pclk = 0,
    Nclk = 1,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SPIWordSize {
    SpiWordSize8 = 8,
    SpiWordSize16 = 16,
    SpiWordSize32 = 32,
}

pub const SI_WORDSIZE_8: u32 = 8;
pub const SI_WORDSIZE_16: u32 = 16;
pub const SI_WORDSIZE_32: u32 = 32;

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GPIOPDSetting {
    GpiopdDisabled = 0,
    GpiopdUp = 1,
    GpiopdDown = 2,
}

pub const GPIOPDDisabled: GPIOPDSetting = GPIOPDSetting::GpiopdDisabled;
pub const GPIOPDUp: GPIOPDSetting = GPIOPDSetting::GpiopdUp;
pub const GPIOPDDown: GPIOPDSetting = GPIOPDSetting::GpiopdDown;

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerSupplyType {
    PowerSupplyTypeError = 0,
    PowerSupplyTypeBattery = 1,
    PowerSupplyTypeFirewire = 2,
    PowerSupplyTypeUSBHost = 3,
    PowerSupplyTypeUSBBrick500mA = 4,
    PowerSupplyTypeUSBBrick1000mA = 5,
    PowerSupplyTypeUSBBrick2000mA = 6,
}

pub const PowerSupplyTypeError: PowerSupplyType = PowerSupplyType::PowerSupplyTypeError;
pub const PowerSupplyTypeBattery: PowerSupplyType = PowerSupplyType::PowerSupplyTypeBattery;
pub const PowerSupplyTypeFirewire: PowerSupplyType = PowerSupplyType::PowerSupplyTypeFirewire;
pub const PowerSupplyTypeUSBHost: PowerSupplyType = PowerSupplyType::PowerSupplyTypeUSBHost;
pub const PowerSupplyTypeUSBBrick500mA: PowerSupplyType = PowerSupplyType::PowerSupplyTypeUSBBrick500mA;
pub const PowerSupplyTypeUSBBrick1000mA: PowerSupplyType = PowerSupplyType::PowerSupplyTypeUSBBrick1000mA;
pub const PowerSupplyTypeUSBBrick2000mA: PowerSupplyType = PowerSupplyType::PowerSupplyTypeUSBBrick2000mA;

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorSpace {
    RGB565 = 3,
    RGB888 = 6,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum I2CState {
    I2CDone = 0,
    I2CStart = 1,
    I2CSendRegister = 2,
    I2CRegistersDone = 3,
    I2CSetup = 4,
    I2CTx = 5,
    I2CRx = 6,
    I2CRxSetup = 7,
    I2CFinish = 8,
}

pub const I2CNoError: u32 = 0;

pub type InterruptServiceRoutine = fn(u32);
pub type TimerHandler = fn();
pub type DMAHandler = fn(i32, i32, i32);

/// C `InterruptHandler` entry `{ handler, token, useEdgeIC }`. The handler is
/// stored as a fixed 32-bit pointer word so the layout is exactly 12 bytes on
/// both 32-bit ARM and 64-bit hosts (see [`crate::ptrcompat`]).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct InterruptHandler {
    pub handler_addr: u32,
    pub token: u32,
    pub use_edge_ic: u32,
}

impl InterruptHandler {
    pub fn set_handler(&mut self, handler: Option<InterruptServiceRoutine>) {
        self.handler_addr = match handler {
            Some(f) => crate::ptrcompat::encode_addr(f as usize),
            None => 0,
        };
    }

    pub fn handler(&self) -> Option<InterruptServiceRoutine> {
        if self.handler_addr == 0 {
            None
        } else {
            let addr = crate::ptrcompat::decode_addr(self.handler_addr);
            if addr == 0 {
                None
            } else {
                Some(unsafe { core::mem::transmute::<usize, InterruptServiceRoutine>(addr) })
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PMURegisterData {
    pub reg: u8,
    pub data: u8,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DMASegmentInfo {
    pub ptr: u32,
    pub size: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Framebuffer {
    pub buffer: *mut u32,
    pub width: u32,
    pub height: u32,
    pub line_width: u32,
    pub color_space: ColorSpace,
    pub hline: Option<fn(&mut Framebuffer, i32, i32, i32, i32)>,
    pub vline: Option<fn(&mut Framebuffer, i32, i32, i32, i32)>,
}

impl Default for Framebuffer {
    fn default() -> Self {
        Framebuffer {
            buffer: core::ptr::null_mut(),
            width: 0,
            height: 0,
            line_width: 0,
            color_space: ColorSpace::RGB888,
            hline: None,
            vline: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub created: i32,
    pub width: i32,
    pub height: i32,
    pub line_bytes: u32,
    pub framebuffer: Framebuffer,
    pub lcd_con_ptr: *mut u32,
    pub lcd_con: [u32; 2],
}

impl Default for Window {
    fn default() -> Self {
        Window {
            created: 0,
            width: 0,
            height: 0,
            line_bytes: 0,
            framebuffer: Framebuffer::default(),
            lcd_con_ptr: core::ptr::null_mut(),
            lcd_con: [0; 2],
        }
    }
}
