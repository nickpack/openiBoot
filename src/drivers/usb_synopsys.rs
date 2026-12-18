//! Synopsys DesignWare USB OTG device controller driver.
//!
//! Port of `usb-synopsys/usb.c` together with the type and register
//! definitions from `includes/usb.h` and
//! `usb-synopsys/includes/hardware/usb.h`.
//!
//! Hardware accesses are routed through the [`hal`] adapter.  The default
//! backend is a host-safe register simulator; a board support port can install
//! a platform-specific implementation with [`hal::set_hal`].

#![allow(non_camel_case_types)]
#![allow(non_snake_case)]


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::util;
use crate::alloc::sync::{Mutex, MutexGuard, OnceLock};

// ---------------------------------------------------------------------------
// includes/usb.h constants
// ---------------------------------------------------------------------------

pub const VENDOR_NETCHIP: u16 = 0x525;
pub const VENDOR_APPLE: u16 = 0x5AC;
pub const PRODUCT_IPHONE: u16 = 0x1280;
pub const DEVICE_IPHONE: u16 = 0x1103;

pub const USB_MAX_PACKETSIZE: u16 = 64;
pub const USB_CONTROLEP_MAX_TRANSFER_SIZE: u32 = 64;
pub const USB_SETUP_PACKETS_AT_A_TIME: u32 = 1;
pub const CONTROL_SEND_BUFFER_LEN: usize = 0x80;
pub const CONTROL_RECV_BUFFER_LEN: usize = 0x80;
pub const TX_QUEUE_LEN: usize = 0x80;
pub const USB_MULTICOUNT: u32 = 1;

pub const OPENIBOOT_INTERFACE_CLASS: u8 = 0xFF;
pub const OPENIBOOT_INTERFACE_SUBCLASS: u8 = 0xFF;
pub const OPENIBOOT_INTERFACE_PROTOCOL: u8 = 0x51;
pub const USB_LANGID_ENGLISH_US: u16 = 0x0409;
pub const USBError: u32 = 0xEEE;

pub const USB_GET_STATUS: u8 = 0;
pub const USB_CLEAR_FEATURE: u8 = 1;
pub const USB_SET_FEATURE: u8 = 3;
pub const USB_SET_ADDRESS: u8 = 5;
pub const USB_GET_DESCRIPTOR: u8 = 6;
pub const USB_SET_DESCRIPTOR: u8 = 7;
pub const USB_GET_CONFIGURATION: u8 = 8;
pub const USB_SET_CONFIGURATION: u8 = 9;
pub const USB_GET_INTERFACE: u8 = 10;
pub const USB_SET_INTERFACE: u8 = 11;
pub const USB_SYNCH_FRAME: u8 = 12;

pub const USB_SETUP_PACKET_HOST_TO_DEVICE: u8 = 0;
pub const USB_SETUP_PACKET_DEVICE_TO_HOST: u8 = 1;
pub const USB_SETUP_PACKET_STANDARD: u8 = 0;
pub const USB_SETUP_PACKET_CLASS: u8 = 1;
pub const USB_SETUP_PACKET_VENDOR: u8 = 2;

pub const USB_DEVICE_DESCRIPTOR_TYPE: u8 = 1;
pub const USB_CONFIGURATION_DESCRIPTOR_TYPE: u8 = 2;
pub const USB_STRING_DESCRIPTOR_TYPE: u8 = 3;
pub const USB_INTERFACE_DESCRIPTOR_TYPE: u8 = 4;
pub const USB_ENDPOINT_DESCRIPTOR_TYPE: u8 = 5;
pub const USB_DEVICE_QUALIFIER_DESCRIPTOR_TYPE: u8 = 6;
pub const USB_OTHER_SPEED_CONFIGURATION_DESCRIPTOR_TYPE: u8 = 7;
pub const USB_INTERFACE_POWER_DESCRIPTOR_TYPE: u8 = 8;

pub const USB_2_0: u16 = 0x0200;
pub const USB_HIGHSPEED: u8 = 0;
pub const USB_FULLSPEED: u8 = 1;
pub const USB_LOWSPEED: u8 = 2;
pub const USB_FULLSPEED_48_MHZ: u8 = 3;
pub const USB_CONTROLEP: usize = 0;

// ---------------------------------------------------------------------------
// usb-synopsys/includes/hardware/usb.h
// ---------------------------------------------------------------------------

pub const USB_NUM_ENDPOINTS: usize = 6;
pub const USB_NUM_FIFOS: i32 = 15;

pub const USB_INTERRUPT_1G: u32 = 0x13;
pub const USB_INTERRUPT_2G: u32 = 0x13;
pub const USB_INTERRUPT_3G_S5L8920: u32 = 0xE;
pub const USB_INTERRUPT_3G_OTHER: u32 = 0xD;

pub const USB_BASE_1G_2G: u32 = 0x3840_0000;
pub const USB_BASE_3G: u32 = 0x8610_0000;
pub const USB_PHY_BASE: u32 = 0x8600_0000;

pub const USB_OTGCLOCKGATE_1G: u32 = 0x2;
pub const USB_PHYCLOCKGATE_1G: u32 = 0x23;
pub const USB_OTGCLOCKGATE_2G: u32 = 0x18;
pub const USB_PHYCLOCKGATE_2G: u32 = 0x19;
pub const USB_OTGCLOCKGATE_3GS: u32 = 8;
pub const USB_PHYCLOCKGATE_3GS: u32 = 8;
pub const USB_OTGCLOCKGATE_3G: u32 = 0x18;
pub const USB_PHYCLOCKGATE_3G: u32 = 0x1D;
pub const USB_TURNAROUND_1G: u32 = 0x5;
pub const USB_TURNAROUND_2G: u32 = 0xB;
pub const USB_TURNAROUND_3G: u32 = 0x5;
pub const EDRAM_CLOCKGATE: u32 = 0x1B;
pub const POWER_USB: u32 = 0x200;

pub const GOTGCTL: u32 = 0x0;
pub const GOTGINT: u32 = 0x4;
pub const GAHBCFG: u32 = 0x8;
pub const GUSBCFG: u32 = 0xC;
pub const GRSTCTL: u32 = 0x10;
pub const GINTSTS: u32 = 0x14;
pub const GINTMSK: u32 = 0x18;
pub const GRXFSIZ: u32 = 0x24;
pub const GNPTXFSIZ: u32 = 0x28;
pub const GNPTXFSTS: u32 = 0x2C;
pub const GHWCFG1: u32 = 0x44;
pub const GHWCFG2: u32 = 0x48;
pub const GHWCFG3: u32 = 0x4C;
pub const GHWCFG4: u32 = 0x50;
pub const DIEPTXF_BASE: u32 = 0x100;
pub const DCFG: u32 = 0x800;
pub const DCTL: u32 = 0x804;
pub const DSTS: u32 = 0x808;
pub const DIEPMSK: u32 = 0x810;
pub const DOEPMSK: u32 = 0x814;
pub const DAINT: u32 = 0x818;
pub const DAINTMSK: u32 = 0x81C;
pub const DTKNQR1: u32 = 0x820;
pub const DTKNQR2: u32 = 0x824;
pub const DTKNQR3: u32 = 0x830;
pub const DTKNQR4: u32 = 0x834;
pub const USB_INREGS: u32 = 0x900;
pub const USB_OUTREGS: u32 = 0xB00;
pub const PCGCCTL: u32 = 0xE00;

#[inline]
pub const fn dieptxf(x: u32) -> u32 {
    DIEPTXF_BASE + (4 * x)
}

pub const PCGCCTL_ONOFF_MASK: u32 = 3;
pub const PCGCCTL_ON: u32 = 0;
pub const PCGCCTL_OFF: u32 = 1;

pub const GOTGCTL_BSESSIONVALID: u32 = 1 << 19;
pub const GOTGCTL_SESSIONREQUEST: u32 = 1 << 1;

pub const GAHBCFG_DMAEN: u32 = 1 << 5;
pub const GAHBCFG_BSTLEN_SINGLE: u32 = 0 << 1;
pub const GAHBCFG_BSTLEN_INCR: u32 = 1 << 1;
pub const GAHBCFG_BSTLEN_INCR4: u32 = 3 << 1;
pub const GAHBCFG_BSTLEN_INCR8: u32 = 5 << 1;
pub const GAHBCFG_BSTLEN_INCR16: u32 = 7 << 1;
pub const GAHBCFG_MASKINT: u32 = 0x1;

pub const GUSBCFG_TURNAROUND_MASK: u32 = 0xF;
pub const GUSBCFG_TURNAROUND_SHIFT: u32 = 10;
pub const GUSBCFG_HNPENABLE: u32 = 1 << 9;
pub const GUSBCFG_SRPENABLE: u32 = 1 << 8;
pub const GUSBCFG_PHYIF16BIT: u32 = 1 << 3;

pub const GHWCFG2_TKNDEPTH_SHIFT: u32 = 26;
pub const GHWCFG2_TKNDEPTH_MASK: u32 = 0xF;
pub const GHWCFG2_NUM_ENDPOINTS_SHIFT: u32 = 10;
pub const GHWCFG2_NUM_ENDPOINTS_MASK: u32 = 0xF;
pub const GHWCFG4_DED_FIFO_EN: u32 = 1 << 25;

pub const GRSTCTL_AHBIDLE: u32 = 1 << 31;
pub const GRSTCTL_TXFFLUSH: u32 = 1 << 5;
pub const GRSTCTL_TXFFNUM_SHIFT: u32 = 6;
pub const GRSTCTL_TXFFNUM_MASK: u32 = 0x1F;
pub const GRSTCTL_CORESOFTRESET: u32 = 0x1;
pub const GRSTCTL_TKNFLUSH: u32 = 3;

pub const GINTMSK_NONE: u32 = 0x0;
pub const GINTMSK_OTG: u32 = 1 << 2;
pub const GINTMSK_SOF: u32 = 1 << 3;
pub const GINTMSK_GINNAKEFF: u32 = 1 << 6;
pub const GINTMSK_GOUTNAKEFF: u32 = 1 << 7;
pub const GINTMSK_SUSPEND: u32 = 1 << 11;
pub const GINTMSK_RESET: u32 = 1 << 12;
pub const GINTMSK_ENUMDONE: u32 = 1 << 13;
pub const GINTMSK_EPMIS: u32 = 1 << 17;
pub const GINTMSK_INEP: u32 = 1 << 18;
pub const GINTMSK_OEP: u32 = 1 << 19;
pub const GINTMSK_DISCONNECT: u32 = 1 << 29;
pub const GINTMSK_RESUME: u32 = 1 << 31;

pub const GOTGINT_SESENDDET: u32 = 1 << 2;
pub const FIFO_DEPTH_SHIFT: u32 = 16;
pub const DAINT_ALL: u32 = 0xFFFF_FFFF;
pub const DAINT_NONE: u32 = 0;
pub const DAINT_OUT_SHIFT: u32 = 16;
pub const DAINT_IN_SHIFT: u32 = 0;
pub const DAINTMSK_ALL: u32 = 0xFFFF_FFFF;
pub const DAINTMSK_NONE: u32 = 0;
pub const DAINTMSK_OUT_SHIFT: u32 = 16;
pub const DAINTMSK_IN_SHIFT: u32 = 0;

pub const DCTL_PROGRAMDONE: u32 = 1 << 11;
pub const DCTL_CGOUTNAK: u32 = 1 << 10;
pub const DCTL_SGOUTNAK: u32 = 1 << 9;
pub const DCTL_CGNPINNAK: u32 = 1 << 8;
pub const DCTL_SGNPINNAK: u32 = 1 << 7;
pub const DCTL_GOUTNAKSTS: u32 = 1 << 3;
pub const DCTL_GPINNAKSTS: u32 = 1 << 2;
pub const DCTL_SFTDISCONNECT: u32 = 1 << 1;

pub const DCFG_NZSTSOUTHSHK: u32 = 1 << 2;
pub const DCFG_EPMSCNT: u32 = 1 << 18;
pub const DCFG_HISPEED: u32 = 0x0;
pub const DCFG_FULLSPEED: u32 = 0x1;
pub const DCFG_DEVICEADDR_UNSHIFTED_MASK: u32 = 0x7F;
pub const DCFG_DEVICEADDR_SHIFT: u32 = 4;
pub const DCFG_DEVICEADDRMSK: u32 = DCFG_DEVICEADDR_UNSHIFTED_MASK << DCFG_DEVICEADDR_SHIFT;
pub const DCFG_ACTIVE_EP_COUNT_MASK: u32 = 0x1F;
pub const DCFG_ACTIVE_EP_COUNT_SHIFT: u32 = 18;

pub const DOEPTSIZ0_SUPCNT_MASK: u32 = 0x3;
pub const DOEPTSIZ0_SUPCNT_SHIFT: u32 = 29;
pub const DOEPTSIZ0_PKTCNT_MASK: u32 = 0x1;
pub const DEPTSIZ0_XFERSIZ_MASK: u32 = 0x7F;
pub const DIEPTSIZ_MC_MASK: u32 = 0x3;
pub const DIEPTSIZ_MC_SHIFT: u32 = 29;
pub const DEPTSIZ_PKTCNT_MASK: u32 = 0x3FF;
pub const DEPTSIZ_PKTCNT_SHIFT: u32 = 19;
pub const DEPTSIZ_XFERSIZ_MASK: u32 = 0x1FFFF;

pub const USB_START_DELAYUS: u64 = 10_000;
pub const USB_SFTDISCONNECT_DELAYUS: u64 = 4_000;
pub const USB_ONOFFSTART_DELAYUS: u64 = 100;
pub const USB_RESETWAITFINISH_DELAYUS: u64 = 1_000;
pub const USB_SFTCONNECT_DELAYUS: u64 = 250;
pub const USB_PROGRAMDONE_DELAYUS: u64 = 10;

pub const USB_EPCON_ENABLE: u32 = 1 << 31;
pub const USB_EPCON_DISABLE: u32 = 1 << 30;
pub const USB_EPCON_SETD0PID: u32 = 1 << 28;
pub const USB_EPCON_SETNAK: u32 = 1 << 27;
pub const USB_EPCON_CLEARNAK: u32 = 1 << 26;
pub const USB_EPCON_TXFNUM_MASK: u32 = 0xF;
pub const USB_EPCON_TXFNUM_SHIFT: u32 = 22;
pub const USB_EPCON_STALL: u32 = 1 << 21;
pub const USB_EPCON_TYPE_MASK: u32 = 0x3;
pub const USB_EPCON_TYPE_SHIFT: u32 = 18;
pub const USB_EPCON_NAKSTS: u32 = 1 << 17;
pub const USB_EPCON_ACTIVE: u32 = 1 << 15;
pub const USB_EPCON_NEXTEP_MASK: u32 = 0xF;
pub const USB_EPCON_NEXTEP_SHIFT: u32 = 11;
pub const USB_EPCON_MPS_MASK: u32 = 0x7FF;

pub const USB_EPINT_INEPNakEff: u32 = 0x40;
pub const USB_EPINT_INTknEPMis: u32 = 0x20;
pub const USB_EPINT_INTknTXFEmp: u32 = 0x10;
pub const USB_EPINT_TimeOUT: u32 = 0x8;
pub const USB_EPINT_AHBErr: u32 = 0x4;
pub const USB_EPINT_EPDisbld: u32 = 0x2;
pub const USB_EPINT_XferCompl: u32 = 0x1;
pub const USB_EPINT_Back2BackSetup: u32 = 1 << 6;
pub const USB_EPINT_OUTTknEPDis: u32 = 0x10;
pub const USB_EPINT_SetUp: u32 = 0x8;
pub const USB_EPINT_EpDisbld: u32 = 0x1;
pub const USB_EPINT_NONE: u32 = 0;
pub const USB_EPINT_ALL: u32 = 0xFFFF_FFFF;

pub const EP_BLOCK_SIZE: u32 = 0x20;
pub const EP_FIELD_CONTROL: u32 = 0x0;
pub const EP_FIELD_4: u32 = 0x4;
pub const EP_FIELD_INTERRUPT: u32 = 0x8;
pub const EP_FIELD_C: u32 = 0xC;
pub const EP_FIELD_TRANSFER_SIZE: u32 = 0x10;
pub const EP_FIELD_DMA_ADDRESS: u32 = 0x14;
pub const EP_FIELD_18: u32 = 0x18;
pub const EP_FIELD_DMA_BUFFER: u32 = 0x1C;

// ---------------------------------------------------------------------------
// Types from includes/usb.h
// ---------------------------------------------------------------------------

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum USBState {
    USBStart = 0,
    USBPowered = 1,
    USBEnumerated = 2,
    USBAddress = 3,
    USBConfigured = 4,
    USBUnknownDescriptorRequest = 0xEEE,
    USBUnknownRequest = 0xEEF,
}

impl USBState {
    pub fn is_error(self) -> bool {
        (self as u32) >= USBError
    }
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum USBFIFOMode {
    FIFOOther = 0,
    FIFOShared = 1,
    FIFODedicated = 2,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum USBDirection {
    USBOut = 0,
    USBIn = 1,
    USBBiDir = 2,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum USBTransferType {
    USBControl = 0,
    USBIsochronous = 1,
    USBBulk = 2,
    USBInterrupt = 3,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum USBSynchronisationType {
    USBNoSynchronization = 0,
    USBAsynchronous = 1,
    USBAdaptive = 2,
    USBSynchronous = 3,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum USBUsageType {
    USBDataEndpoint = 0,
    USBFeedbackEndpoint = 1,
    USBExplicitFeedbackEndpoint = 2,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum USBDescriptorType {
    USBDeviceDescriptorType = 1,
    USBConfigurationDescriptorType = 2,
    USBStringDescriptorType = 3,
    USBInterfaceDescriptorType = 4,
    USBEndpointDescriptorType = 5,
    USBDeviceQualifierDescriptorType = 6,
    USBOtherSpeedConfigurationDescriptorType = 7,
    USBInterfacePowerDescriptorType = 8,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum USBSpeed {
    USBHighSpeed = 0,
    USBFullSpeed = 1,
    USBLowSpeed = 2,
}

pub type USBEndpointHandler = fn(u32, i32);
pub type USBStartHandler = fn();
pub type USBEnumerateHandler = fn(&mut USBConfiguration);
pub type USBSetupHandler = fn(&mut USBSetupPacket) -> i32;

#[derive(Clone, Copy)]
pub struct USBEndpointHandlerInfo {
    pub handler: Option<USBEndpointHandler>,
    pub token: u32,
}

impl Default for USBEndpointHandlerInfo {
    fn default() -> Self {
        USBEndpointHandlerInfo {
            handler: None,
            token: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct USBEndpointBidirHandlerInfo {
    pub r#in: USBEndpointHandlerInfo,
    pub r#out: USBEndpointHandlerInfo,
}

impl Default for USBEndpointBidirHandlerInfo {
    fn default() -> Self {
        USBEndpointBidirHandlerInfo {
            r#in: USBEndpointHandlerInfo::default(),
            r#out: USBEndpointHandlerInfo::default(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct USBEPRegisters {
    pub control: u32,
    pub field_4: u32,
    pub interrupt: u32,
    pub field_c: u32,
    pub transfer_size: u32,
    pub dma_address: *mut u8,
    pub field_18: u32,
    pub dma_buffer: u32,
}

#[repr(C)]
pub struct USBMessageQueue {
    pub next: *mut USBMessageQueue,
    pub dir: USBDirection,
    pub data: *mut u8,
    pub data_len: usize,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Default)]
pub struct USBDeviceDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub bcd_usb: u16,
    pub b_device_class: u8,
    pub b_device_sub_class: u8,
    pub b_device_protocol: u8,
    pub b_max_packet_size: u8,
    pub id_vendor: u16,
    pub id_product: u16,
    pub bcd_device: u16,
    pub i_manufacturer: u8,
    pub i_product: u8,
    pub i_serial_number: u8,
    pub b_num_configurations: u8,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Default)]
pub struct USBConfigurationDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub w_total_length: u16,
    pub b_num_interfaces: u8,
    pub b_configuration_value: u8,
    pub i_configuration: u8,
    pub bm_attributes: u8,
    pub b_max_power: u8,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Default)]
pub struct USBInterfaceDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub b_interface_number: u8,
    pub b_alternate_setting: u8,
    pub b_num_endpoints: u8,
    pub b_interface_class: u8,
    pub b_interface_sub_class: u8,
    pub b_interface_protocol: u8,
    pub i_interface: u8,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Default)]
pub struct USBEndpointDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub b_endpoint_address: u8,
    pub bm_attributes: u8,
    pub w_max_packet_size: u16,
    pub b_interval: u8,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Default)]
pub struct USBDeviceQualifierDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub bcd_usb: u16,
    pub b_device_class: u8,
    pub b_device_sub_class: u8,
    pub b_device_protocol: u8,
    pub b_max_packet_size: u8,
    pub b_num_configurations: u8,
    pub b_reserved: u8,
}

#[derive(Clone, Debug, Default)]
pub struct USBStringDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    /// Raw UTF-16LE bytes following the two-byte header.
    pub b_string: Vec<u8>,
}

impl USBStringDescriptor {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(2 + self.b_string.len());
        out.push(self.b_length);
        out.push(self.b_descriptor_type);
        out.extend_from_slice(&self.b_string);
        out
    }
}

#[repr(C, packed)]
#[derive(Clone, Copy, Default)]
pub struct USBFirstStringDescriptor {
    pub b_length: u8,
    pub b_descriptor_type: u8,
    pub w_langid: [u16; 1],
}

#[derive(Clone, Default)]
pub struct USBInterface {
    pub descriptor: USBInterfaceDescriptor,
    pub endpoint_descriptors: Vec<USBEndpointDescriptor>,
}

#[derive(Clone, Default)]
pub struct USBConfiguration {
    pub descriptor: USBConfigurationDescriptor,
    pub interfaces: Vec<USBInterface>,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Default)]
pub struct USBSetupPacket {
    pub bm_request_type: u8,
    pub b_request: u8,
    pub w_value: u16,
    pub w_index: u16,
    pub w_length: u16,
}

impl USBSetupPacket {
    pub fn request_type_direction(&self) -> u8 {
        (self.bm_request_type >> 7) & 1
    }

    pub fn request_type_type(&self) -> u8 {
        (self.bm_request_type >> 5) & 0x3
    }

    pub fn request_type_recipient(&self) -> u8 {
        self.bm_request_type & 0x1F
    }
}

impl USBDeviceDescriptor {
    pub fn to_bytes(&self) -> [u8; 18] {
        let mut out = [0u8; 18];
        unsafe {
            core::ptr::copy_nonoverlapping(self as *const _ as *const u8, out.as_mut_ptr(), 18);
        }
        out
    }
}

impl USBDeviceQualifierDescriptor {
    pub fn to_bytes(&self) -> [u8; 10] {
        let mut out = [0u8; 10];
        unsafe {
            core::ptr::copy_nonoverlapping(self as *const _ as *const u8, out.as_mut_ptr(), 10);
        }
        out
    }
}

const _: () = {
    assert!(core::mem::size_of::<USBDeviceDescriptor>() == 18);
    assert!(core::mem::size_of::<USBConfigurationDescriptor>() == 9);
    assert!(core::mem::size_of::<USBInterfaceDescriptor>() == 9);
    assert!(core::mem::size_of::<USBEndpointDescriptor>() == 7);
    assert!(core::mem::size_of::<USBDeviceQualifierDescriptor>() == 10);
    assert!(core::mem::size_of::<USBSetupPacket>() == 8);
    assert!(core::mem::size_of::<USBFirstStringDescriptor>() == 4);
};

// ---------------------------------------------------------------------------
// Platform configuration (1G / 2G / 3G / 4G variants)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsbPhyVariant {
    OneG,
    TwoG,
    ThreeG,
    FourG,
}

#[derive(Clone, Copy, Debug)]
pub struct UsbPlatformConfig {
    pub variant: UsbPhyVariant,
    pub base: u32,
    pub otg_clock_gate: u32,
    pub phy_clock_gate: u32,
    pub interrupt: u32,
    pub turnaround: u32,
    pub rx_fifo_depth: u32,
    pub tx_fifo_depth: u32,
    pub tx_fifo_start: u32,
    pub periodic_tx_fifo_start: u32,
    pub periodic_tx_fifo_depth: u32,
    pub has_edram_clockgate: bool,
    pub use_power_usb: bool,
    pub usb_phy_suspend_check: bool,
}

impl UsbPlatformConfig {
    pub const fn one_g() -> Self {
        UsbPlatformConfig {
            variant: UsbPhyVariant::OneG,
            base: USB_BASE_1G_2G,
            otg_clock_gate: USB_OTGCLOCKGATE_1G,
            phy_clock_gate: USB_PHYCLOCKGATE_1G,
            interrupt: USB_INTERRUPT_1G,
            turnaround: USB_TURNAROUND_1G,
            rx_fifo_depth: 0x1C0,
            tx_fifo_depth: 0x1C0,
            tx_fifo_start: 0x200,
            periodic_tx_fifo_start: 0x21B,
            periodic_tx_fifo_depth: 0x100,
            has_edram_clockgate: true,
            use_power_usb: true,
            usb_phy_suspend_check: false,
        }
    }

    pub const fn two_g() -> Self {
        UsbPlatformConfig {
            variant: UsbPhyVariant::TwoG,
            base: USB_BASE_1G_2G,
            otg_clock_gate: USB_OTGCLOCKGATE_2G,
            phy_clock_gate: USB_PHYCLOCKGATE_2G,
            interrupt: USB_INTERRUPT_2G,
            turnaround: USB_TURNAROUND_2G,
            rx_fifo_depth: 0x11B,
            tx_fifo_depth: 0x100,
            tx_fifo_start: 0x11B,
            periodic_tx_fifo_start: 0x21B,
            periodic_tx_fifo_depth: 0x100,
            has_edram_clockgate: false,
            use_power_usb: false,
            usb_phy_suspend_check: false,
        }
    }

    pub const fn three_g_s5l8920() -> Self {
        UsbPlatformConfig {
            variant: UsbPhyVariant::ThreeG,
            base: USB_BASE_3G,
            otg_clock_gate: USB_OTGCLOCKGATE_3GS,
            phy_clock_gate: USB_PHYCLOCKGATE_3GS,
            interrupt: USB_INTERRUPT_3G_S5L8920,
            turnaround: USB_TURNAROUND_3G,
            rx_fifo_depth: 0x11B,
            tx_fifo_depth: 0x100,
            tx_fifo_start: 0x11B,
            periodic_tx_fifo_start: 0x21B,
            periodic_tx_fifo_depth: 0x100,
            has_edram_clockgate: false,
            use_power_usb: false,
            usb_phy_suspend_check: false,
        }
    }

    pub const fn three_g_other() -> Self {
        UsbPlatformConfig {
            variant: UsbPhyVariant::ThreeG,
            base: USB_BASE_3G,
            otg_clock_gate: USB_OTGCLOCKGATE_3G,
            phy_clock_gate: USB_PHYCLOCKGATE_3G,
            interrupt: USB_INTERRUPT_3G_OTHER,
            turnaround: USB_TURNAROUND_3G,
            rx_fifo_depth: 0x11B,
            tx_fifo_depth: 0x100,
            tx_fifo_start: 0x11B,
            periodic_tx_fifo_start: 0x21B,
            periodic_tx_fifo_depth: 0x100,
            has_edram_clockgate: false,
            use_power_usb: false,
            usb_phy_suspend_check: false,
        }
    }

    pub const fn four_g() -> Self {
        UsbPlatformConfig {
            variant: UsbPhyVariant::FourG,
            base: USB_BASE_3G,
            otg_clock_gate: USB_OTGCLOCKGATE_3G,
            phy_clock_gate: USB_PHYCLOCKGATE_3G,
            interrupt: USB_INTERRUPT_3G_OTHER,
            turnaround: USB_TURNAROUND_3G,
            rx_fifo_depth: 0x11B,
            tx_fifo_depth: 0x100,
            tx_fifo_start: 0x11B,
            periodic_tx_fifo_start: 0x21B,
            periodic_tx_fifo_depth: 0x100,
            has_edram_clockgate: false,
            use_power_usb: false,
            usb_phy_suspend_check: true,
        }
    }
}

/// Select the USB configuration for the platform this crate was built for.
pub fn active_platform_config() -> UsbPlatformConfig {
    match crate::platforms::active_platform() {
        crate::platforms::Platform::A4 => UsbPlatformConfig::four_g(),
        crate::platforms::Platform::S5l8920 => UsbPlatformConfig::three_g_s5l8920(),
        crate::platforms::Platform::S5l8720 => UsbPlatformConfig::two_g(),
        crate::platforms::Platform::S5l8900 => UsbPlatformConfig::one_g(),
    }
}

pub fn usb_base() -> u32 {
    active_platform_config().base
}

pub fn usb_is_3g_like() -> bool {
    !matches!(active_platform_config().variant, UsbPhyVariant::OneG)
}

// ---------------------------------------------------------------------------
// Hardware adapter
// ---------------------------------------------------------------------------

pub mod hal {
    //! Platform hooks for the DWC OTG controller.  The default
    //! [`SimulatedUsbHal`] models the register semantics needed by the driver
    //! so host builds terminate and can exercise the protocol code.
    #[cfg(all(feature = "bare-metal", target_os = "none"))]
    #[allow(unused_imports)]
    use crate::bare_prelude::*;

    use super::*;
    use crate::alloc::collections::HashMap;
    use crate::alloc::sync::{Mutex, OnceLock};

    pub trait UsbHal: Send {
        fn read_reg(&mut self, offset: u32) -> u32;
        fn write_reg(&mut self, offset: u32, value: u32);
        fn udelay(&mut self, us: u64);
        fn clock_gate_switch(&mut self, _gate: u32, _on: bool) {}
        fn power_ctrl(&mut self, _device: u32, _on: bool) -> i32 {
            0
        }
        fn usb_phy_init(&mut self) {}
        fn usb_phy_shutdown(&mut self) {}
        fn interrupt_install(&mut self, _interrupt: u32, _handler: fn(u32), _token: u32) {}
        fn interrupt_enable(&mut self, _interrupt: u32) {}
        fn clean_and_invalidate_cache(&mut self) {}
        fn phy_suspended(&mut self) -> bool {
            false
        }
        fn uart_printf(&mut self, text: &str) {
            crate::util::uart_print(text);
        }
    }

    /// Host-safe model of the DWC OTG register file.
    pub struct SimulatedUsbHal {
        regs: HashMap<u32, u32>,
        pub config: UsbPlatformConfig,
    }

    impl SimulatedUsbHal {
        pub fn new() -> Self {
            let mut regs = HashMap::new();
            regs.insert(GHWCFG1, 0);
            regs.insert(
                GHWCFG2,
                (6u32 << GHWCFG2_NUM_ENDPOINTS_SHIFT)
                    | (2u32 << GHWCFG2_TKNDEPTH_SHIFT),
            );
            regs.insert(GHWCFG4, 0);
            regs.insert(DSTS, 0);
            regs.insert(GNPTXFSTS, 0x10u32 << 16);
            regs.insert(DCFG, DCFG_HISPEED | DCFG_NZSTSOUTHSHK);
            SimulatedUsbHal {
                regs,
                config: active_platform_config(),
            }
        }

        fn is_ep_offset(offset: u32, base: u32) -> Option<(usize, u32)> {
            if offset >= base && offset < base + (USB_NUM_ENDPOINTS as u32) * EP_BLOCK_SIZE {
                let rel = offset - base;
                return Some(((rel / EP_BLOCK_SIZE) as usize, rel % EP_BLOCK_SIZE));
            }
            None
        }

        fn handle_ep_write(&mut self, is_in: bool, ep: usize, field: u32, value: u32) {
            let base = if is_in { USB_INREGS } else { USB_OUTREGS };
            let off = base + ep as u32 * EP_BLOCK_SIZE;
            let ctrl_key = off + EP_FIELD_CONTROL;
            let int_key = off + EP_FIELD_INTERRUPT;
            match field {
                EP_FIELD_CONTROL => {
                    let mut v = value;
                    if value & USB_EPCON_CLEARNAK != 0 {
                        v &= !USB_EPCON_NAKSTS;
                    }
                    if value & USB_EPCON_SETNAK != 0 {
                        v |= USB_EPCON_NAKSTS;
                    }
                    if value & USB_EPCON_DISABLE != 0 {
                        let old = *self.regs.get(&int_key).unwrap_or(&0);
                        self.regs.insert(int_key, old | USB_EPINT_EPDisbld);
                    }
                    self.regs.insert(ctrl_key, v);
                }
                EP_FIELD_INTERRUPT => {
                    let old = *self.regs.get(&int_key).unwrap_or(&0);
                    self.regs.insert(int_key, old & !value);
                }
                _ => {
                    self.regs.insert(off + field, value);
                }
            }
        }
    }

    impl UsbHal for SimulatedUsbHal {
        fn read_reg(&mut self, offset: u32) -> u32 {
            match offset {
                GRSTCTL => {
                    let stored = *self.regs.get(&offset).unwrap_or(&0);
                    (stored | GRSTCTL_AHBIDLE) & !(GRSTCTL_CORESOFTRESET | GRSTCTL_TXFFLUSH)
                }
                DCTL => *self.regs.get(&offset).unwrap_or(&0),
                DSTS => *self.regs.get(&offset).unwrap_or(&0),
                GNPTXFSTS => *self.regs.get(&offset).unwrap_or(&(0x10u32 << 16)),
                GHWCFG2 => *self.regs.get(&offset).unwrap_or(
                    &((6u32 << GHWCFG2_NUM_ENDPOINTS_SHIFT)
                        | (2u32 << GHWCFG2_TKNDEPTH_SHIFT)),
                ),
                _ => *self.regs.get(&offset).unwrap_or(&0),
            }
        }

        fn write_reg(&mut self, offset: u32, value: u32) {
            if let Some((ep, field)) = Self::is_ep_offset(offset, USB_INREGS) {
                self.handle_ep_write(true, ep, field, value);
                return;
            }
            if let Some((ep, field)) = Self::is_ep_offset(offset, USB_OUTREGS) {
                self.handle_ep_write(false, ep, field, value);
                return;
            }
            match offset {
                GINTSTS | GOTGINT => {
                    let old = *self.regs.get(&offset).unwrap_or(&0);
                    self.regs.insert(offset, old & !value);
                }
                DCTL => {
                    let mut v = value;
                    if value & DCTL_CGOUTNAK != 0 {
                        v &= !(DCTL_GOUTNAKSTS | DCTL_CGOUTNAK | DCTL_SGOUTNAK);
                    } else if value & DCTL_SGOUTNAK != 0 {
                        v |= DCTL_GOUTNAKSTS;
                    }
                    if value & DCTL_CGNPINNAK != 0 {
                        v &= !(DCTL_GPINNAKSTS | DCTL_CGNPINNAK | DCTL_SGNPINNAK);
                    } else if value & DCTL_SGNPINNAK != 0 {
                        v |= DCTL_GPINNAKSTS;
                    }
                    self.regs.insert(offset, v);
                }
                GRSTCTL => {
                    self.regs.insert(offset, value & !GRSTCTL_AHBIDLE);
                }
                _ => {
                    self.regs.insert(offset, value);
                }
            }
        }

        fn udelay(&mut self, _us: u64) {}

        fn clean_and_invalidate_cache(&mut self) {
            crate::arch_arm::asmhelpers::clean_and_invalidate_cpu_data_cache();
        }

        fn uart_printf(&mut self, text: &str) {
            util::uart_print(text);
        }
    }

    impl Default for SimulatedUsbHal {
        fn default() -> Self {
            SimulatedUsbHal::new()
        }
    }

    fn slot() -> &'static Mutex<Box<dyn UsbHal>> {
        static SLOT: OnceLock<Mutex<Box<dyn UsbHal>>> = OnceLock::new();
        SLOT.get_or_init(|| Mutex::new(Box::new(SimulatedUsbHal::new())))
    }

    pub fn set_hal(hal: Box<dyn UsbHal>) {
        *slot().lock().unwrap() = hal;
    }

    pub fn reset_hal() {
        *slot().lock().unwrap() = Box::new(SimulatedUsbHal::new());
    }

    pub(super) fn with<R>(f: impl FnOnce(&mut dyn UsbHal) -> R) -> R {
        let mut h = slot().lock().unwrap();
        f(h.as_mut())
    }

    pub(super) fn read_reg(offset: u32) -> u32 {
        with(|h| h.read_reg(offset))
    }

    pub(super) fn write_reg(offset: u32, value: u32) {
        with(|h| h.write_reg(offset, value))
    }
}

pub use hal::{reset_hal, set_hal};

fn ep_read(is_in: bool, ep: usize, field: u32) -> u32 {
    let base = if is_in { USB_INREGS } else { USB_OUTREGS };
    hal::with(|h| h.read_reg(base + ep as u32 * EP_BLOCK_SIZE + field))
}

fn ep_write(is_in: bool, ep: usize, field: u32, value: u32) {
    let base = if is_in { USB_INREGS } else { USB_OUTREGS };
    hal::with(|h| h.write_reg(base + ep as u32 * EP_BLOCK_SIZE + field, value));
}

fn ep_read_control(is_in: bool, ep: usize) -> u32 {
    ep_read(is_in, ep, EP_FIELD_CONTROL)
}

fn ep_write_control(is_in: bool, ep: usize, value: u32) {
    ep_write(is_in, ep, EP_FIELD_CONTROL, value);
}

fn hw_read(offset: u32) -> u32 {
    hal::read_reg(offset)
}

fn hw_write(offset: u32, value: u32) {
    hal::write_reg(offset, value);
}

#[inline]
fn get_bits(x: u32, shift: u32, width: u32) -> u32 {
    if width >= 32 {
        x >> shift
    } else {
        (x >> shift) & ((1u32 << width) - 1)
    }
}

fn get_txqs_pc_avail(x: u32) -> u32 {
    get_bits(x, 16, 8)
}

fn usb_ep_direction(ep: usize) -> USBDirection {
    let v = hw_read(GHWCFG1);
    let raw = (v >> (ep.saturating_mul(2) as u32)) & 0x3;
    match 2u32.wrapping_sub(raw) {
        0 => USBDirection::USBOut,
        1 => USBDirection::USBIn,
        _ => USBDirection::USBBiDir,
    }
}

fn uart_printf(text: &str) {
    hal::with(|h| h.uart_printf(text));
}

fn udelay(us: u64) {
    hal::with(|h| h.udelay(us));
}

fn clock_gate_switch(gate: u32, on: bool) {
    hal::with(|h| h.clock_gate_switch(gate, on));
}

fn power_ctrl(device: u32, on: bool) -> i32 {
    hal::with(|h| h.power_ctrl(device, on))
}

fn usb_phy_init() {
    hal::with(|h| h.usb_phy_init());
}

fn usb_phy_shutdown() {
    hal::with(|h| h.usb_phy_shutdown());
}

fn interrupt_install(interrupt: u32, handler: fn(u32), token: u32) {
    hal::with(|h| h.interrupt_install(interrupt, handler, token));
}

fn interrupt_enable(interrupt: u32) {
    hal::with(|h| h.interrupt_enable(interrupt));
}

fn clean_and_invalidate_cache() {
    hal::with(|h| h.clean_and_invalidate_cache());
}

// ---------------------------------------------------------------------------
// Descriptor management
// ---------------------------------------------------------------------------

struct DescriptorState {
    created: bool,
    device_descriptor: USBDeviceDescriptor,
    device_qualifier_descriptor: USBDeviceQualifierDescriptor,
    num_string_descriptors: u8,
    string_descriptors: Vec<USBStringDescriptor>,
    first_string_descriptor: USBFirstStringDescriptor,
    configurations: Vec<USBConfiguration>,
}

impl DescriptorState {
    fn new() -> Self {
        let mut first = USBFirstStringDescriptor::default();
        first.b_length = 4;
        first.b_descriptor_type = USB_STRING_DESCRIPTOR_TYPE;
        first.w_langid = [USB_LANGID_ENGLISH_US];
        DescriptorState {
            created: false,
            device_descriptor: USBDeviceDescriptor::default(),
            device_qualifier_descriptor: USBDeviceQualifierDescriptor::default(),
            num_string_descriptors: 0,
            string_descriptors: Vec::new(),
            first_string_descriptor: first,
            configurations: Vec::new(),
        }
    }
}

static DESCRIPTORS: OnceLock<Mutex<DescriptorState>> = OnceLock::new();

fn descriptors() -> &'static Mutex<DescriptorState> {
    DESCRIPTORS.get_or_init(|| Mutex::new(DescriptorState::new()))
}

fn lock_descriptors() -> MutexGuard<'static, DescriptorState> {
    descriptors().lock().unwrap()
}

/// `initializeDescriptors` from usb.c.
pub fn initialize_descriptors() {
    let mut d = lock_descriptors();
    d.created = false;
    d.configurations.clear();
    d.num_string_descriptors = 0;
    d.string_descriptors.clear();
    let mut first = USBFirstStringDescriptor::default();
    first.b_length = 4;
    first.b_descriptor_type = USB_STRING_DESCRIPTOR_TYPE;
    first.w_langid = [USB_LANGID_ENGLISH_US];
    d.first_string_descriptor = first;
}

fn release_configurations_locked(d: &mut DescriptorState) {
    d.configurations.clear();
    let mut dev = d.device_descriptor;
    dev.b_num_configurations = 0;
    d.device_descriptor = dev;
    d.created = false;
}

fn release_string_descriptors_locked(d: &mut DescriptorState) {
    d.string_descriptors.clear();
    d.num_string_descriptors = 0;
}

fn add_string_descriptor_locked(d: &mut DescriptorState, descriptor_string: &str) -> u8 {
    // The original dedupe loop never actually compares matching entries; it
    // always appends a new descriptor and returns its 1-based index.
    let bytes = descriptor_string.as_bytes();
    let s_len = bytes.len();
    let mut b_string = Vec::with_capacity(s_len * 2);
    for &b in bytes {
        b_string.push(b);
        b_string.push(0);
    }
    let b_length = (2usize.wrapping_add(s_len.wrapping_mul(2))) as u8;
    let new_index = d.num_string_descriptors;
    d.num_string_descriptors = d.num_string_descriptors.wrapping_add(1);
    d.string_descriptors.push(USBStringDescriptor {
        b_length,
        b_descriptor_type: USB_STRING_DESCRIPTOR_TYPE,
        b_string,
    });
    new_index.wrapping_add(1)
}

/// Port of `usb_add_string_descriptor`; returns a 1-based descriptor index.
pub fn usb_add_string_descriptor(descriptor_string: &str) -> u8 {
    let mut d = lock_descriptors();
    add_string_descriptor_locked(&mut d, descriptor_string)
}

fn add_configuration_locked(
    d: &mut DescriptorState,
    b_configuration_value: u8,
    i_configuration: u8,
    self_powered: u8,
    remote_wakeup: u8,
    max_power: u16,
) -> u8 {
    let new_index = d.device_descriptor.b_num_configurations;
    let mut dev = d.device_descriptor;
    dev.b_num_configurations = dev.b_num_configurations.wrapping_add(1);
    d.device_descriptor = dev;

    let mut qual = d.device_qualifier_descriptor;
    qual.b_num_configurations = qual.b_num_configurations.wrapping_add(1);
    d.device_qualifier_descriptor = qual;

    let descriptor = USBConfigurationDescriptor {
        b_length: core::mem::size_of::<USBConfigurationDescriptor>() as u8,
        b_descriptor_type: USB_CONFIGURATION_DESCRIPTOR_TYPE,
        w_total_length: 0,
        b_num_interfaces: 0,
        b_configuration_value,
        i_configuration,
        bm_attributes: (1 << 7)
            | ((self_powered & 1) << 6)
            | ((remote_wakeup & 1) << 5),
        b_max_power: (max_power / 2) as u8,
    };
    let configuration = USBConfiguration {
        descriptor,
        interfaces: Vec::new(),
    };
    let idx = new_index as usize;
    if idx < d.configurations.len() {
        d.configurations[idx] = configuration;
    } else {
        while d.configurations.len() < idx {
            d.configurations.push(USBConfiguration::default());
        }
        d.configurations.push(configuration);
    }
    new_index
}

/// Expose the static `addConfiguration` helper for tests.
pub fn usb_add_configuration(
    b_configuration_value: u8,
    i_configuration: u8,
    self_powered: u8,
    remote_wakeup: u8,
    max_power: u16,
) -> u8 {
    ensure_descriptors_created();
    let mut d = lock_descriptors();
    add_configuration_locked(
        &mut d,
        b_configuration_value,
        i_configuration,
        self_powered,
        remote_wakeup,
        max_power,
    )
}

fn create_descriptors_locked(d: &mut DescriptorState) {
    if d.created {
        return;
    }

    let i_manufacturer = add_string_descriptor_locked(d, "Apple Inc.");
    let product = if matches!(
        active_platform_config().variant,
        UsbPhyVariant::TwoG | UsbPhyVariant::ThreeG | UsbPhyVariant::FourG
    ) {
        "Apple Mobile Device (OIB)"
    } else {
        "Apple Mobile Device (OpenIBoot Mode)"
    };
    let i_product = add_string_descriptor_locked(d, product);
    let i_serial_number = add_string_descriptor_locked(d, "");

    let device = USBDeviceDescriptor {
        b_length: core::mem::size_of::<USBDeviceDescriptor>() as u8,
        b_descriptor_type: USB_DEVICE_DESCRIPTOR_TYPE,
        bcd_usb: USB_2_0,
        b_device_class: 2,
        b_device_sub_class: 0,
        b_device_protocol: 0,
        b_max_packet_size: USB_MAX_PACKETSIZE as u8,
        id_vendor: VENDOR_NETCHIP,
        id_product: PRODUCT_IPHONE,
        bcd_device: DEVICE_IPHONE,
        i_manufacturer,
        i_product,
        i_serial_number,
        b_num_configurations: 0,
    };
    d.device_descriptor = device;

    // The C code assigns USBDeviceDescriptorType to the qualifier and then
    // mistakenly writes bMaxPacketSize/bNumConfigurations back to the device
    // descriptor, so the qualifier's own fields remain zero.
    let qualifier = USBDeviceQualifierDescriptor {
        b_length: 0,
        b_descriptor_type: USB_DEVICE_DESCRIPTOR_TYPE,
        bcd_usb: USB_2_0,
        b_device_class: 2,
        b_device_sub_class: 0,
        b_device_protocol: 0,
        b_max_packet_size: 0,
        b_num_configurations: 0,
        b_reserved: 0,
    };
    d.device_qualifier_descriptor = qualifier;

    let i_configuration = add_string_descriptor_locked(d, "OpenIBoot Mode Configuration");
    add_configuration_locked(d, 1, i_configuration, 0, 0, 500);
    d.created = true;
}

fn ensure_descriptors_created() {
    let mut d = lock_descriptors();
    if !d.created {
        create_descriptors_locked(&mut d);
    }
}

/// Port of `usb_get_device_descriptor`.
pub fn usb_get_device_descriptor() -> USBDeviceDescriptor {
    ensure_descriptors_created();
    lock_descriptors().device_descriptor
}

/// Port of `usb_get_device_qualifier_descriptor`.
pub fn usb_get_device_qualifier_descriptor() -> USBDeviceQualifierDescriptor {
    ensure_descriptors_created();
    lock_descriptors().device_qualifier_descriptor
}

/// Port of `usb_get_string_descriptor`; index 0 is the language descriptor.
pub fn usb_get_string_descriptor(index: u8) -> Option<USBStringDescriptor> {
    let d = lock_descriptors();
    if index == 0 {
        let mut bytes = Vec::with_capacity(2);
        bytes.extend_from_slice(&USB_LANGID_ENGLISH_US.to_le_bytes());
        Some(USBStringDescriptor {
            b_length: d.first_string_descriptor.b_length,
            b_descriptor_type: d.first_string_descriptor.b_descriptor_type,
            b_string: bytes,
        })
    } else {
        d.string_descriptors.get(index as usize - 1).cloned()
    }
}

fn end_configuration(configuration: &mut USBConfiguration) {
    let mut desc = configuration.descriptor;
    let mut total = core::mem::size_of::<USBConfigurationDescriptor>() as u32;
    let count = (desc.b_num_interfaces as usize).min(configuration.interfaces.len());
    for i in 0..count {
        let n = configuration.interfaces[i].descriptor.b_num_endpoints as u32;
        total += core::mem::size_of::<USBInterfaceDescriptor>() as u32
            + n * core::mem::size_of::<USBEndpointDescriptor>() as u32;
    }
    desc.w_total_length = total as u16;
    configuration.descriptor = desc;
}

/// Port of `usb_add_interface`.
pub fn usb_add_interface(
    configuration: &mut USBConfiguration,
    b_interface_number: u8,
    b_alternate_setting: u8,
    b_interface_class: u8,
    b_interface_sub_class: u8,
    b_interface_protocol: u8,
    i_interface: u8,
) -> &mut USBInterface {
    let new_index = configuration.descriptor.b_num_interfaces;
    let mut cdesc = configuration.descriptor;
    cdesc.b_num_interfaces = cdesc.b_num_interfaces.wrapping_add(1);
    configuration.descriptor = cdesc;

    let interface = USBInterface {
        descriptor: USBInterfaceDescriptor {
            b_length: core::mem::size_of::<USBInterfaceDescriptor>() as u8,
            b_descriptor_type: USB_INTERFACE_DESCRIPTOR_TYPE,
            b_interface_number,
            b_alternate_setting,
            b_num_endpoints: 0,
            b_interface_class,
            b_interface_sub_class,
            b_interface_protocol,
            i_interface,
        },
        endpoint_descriptors: Vec::new(),
    };
    let idx = new_index as usize;
    if idx >= configuration.interfaces.len() {
        configuration.interfaces.resize_with(idx + 1, USBInterface::default);
    }
    configuration.interfaces[idx] = interface;
    &mut configuration.interfaces[idx]
}

fn add_endpoint_descriptor(
    interface: &mut USBInterface,
    endpoint: u8,
    direction: USBDirection,
    transfer_type: USBTransferType,
    sync_type: USBSynchronisationType,
    usage_type: USBUsageType,
    w_max_packet_size: u16,
    b_interval: u8,
) -> u8 {
    if direction as u32 > 2 {
        return 0xFF;
    }
    let new_index = interface.descriptor.b_num_endpoints;
    let mut idesc = interface.descriptor;
    idesc.b_num_endpoints = idesc.b_num_endpoints.wrapping_add(1);
    interface.descriptor = idesc;

    let descriptor = USBEndpointDescriptor {
        b_length: core::mem::size_of::<USBEndpointDescriptor>() as u8,
        b_descriptor_type: USB_ENDPOINT_DESCRIPTOR_TYPE,
        b_endpoint_address: (endpoint & 0xF) | (((direction as u8) & 0x1) << 7),
        bm_attributes: ((transfer_type as u8) & 0x3)
            | (((sync_type as u8) & 0x3) << 2)
            | (((usage_type as u8) & 0x3) << 4),
        w_max_packet_size,
        b_interval,
    };
    let idx = new_index as usize;
    if idx >= interface.endpoint_descriptors.len() {
        interface
            .endpoint_descriptors
            .resize_with(idx + 1, USBEndpointDescriptor::default);
    }
    interface.endpoint_descriptors[idx] = descriptor;
    new_index
}

/// Port of `usb_add_endpoint`.
pub fn usb_add_endpoint(
    interface: &mut USBInterface,
    endpoint: i32,
    direction: USBDirection,
    transfer_type: USBTransferType,
) {
    let speed = lock_driver().speed;
    if transfer_type == USBTransferType::USBInterrupt {
        let interval = if speed == USB_HIGHSPEED { 9 } else { 32 };
        add_endpoint_descriptor(
            interface,
            endpoint as u8,
            direction,
            transfer_type,
            USBSynchronisationType::USBNoSynchronization,
            USBUsageType::USBDataEndpoint,
            packetsize_from_speed(speed),
            interval,
        );
    } else {
        add_endpoint_descriptor(
            interface,
            endpoint as u8,
            direction,
            transfer_type,
            USBSynchronisationType::USBNoSynchronization,
            USBUsageType::USBDataEndpoint,
            packetsize_from_speed(speed),
            0,
        );
    }
}

/// Port of `usb_get_configuration_descriptor`.
///
/// The C implementation resets the interface count of configuration 0 and
/// invokes the enumerate handler in place on every request.
pub fn usb_get_configuration_descriptor(
    index: usize,
    _speed_id: u8,
) -> USBConfigurationDescriptor {
    ensure_descriptors_created();

    let handler = lock_driver().enumerate_handler;
    let mut conf = {
        let d = lock_descriptors();
        let mut c = d.configurations.first().cloned().unwrap_or_default();
        let mut desc = c.descriptor;
        desc.b_num_interfaces = 0;
        c.descriptor = desc;
        c
    };
    if let Some(h) = handler {
        h(&mut conf);
    }
    end_configuration(&mut conf);

    let mut d = lock_descriptors();
    if d.configurations.is_empty() {
        d.configurations.push(conf.clone());
    } else {
        d.configurations[0] = conf.clone();
    }
    if index < d.configurations.len() {
        d.configurations[index].descriptor
    } else {
        d.configurations[0].descriptor
    }
}

fn configuration_bytes(i: usize, speed_id: u8) -> Vec<u8> {
    let desc = usb_get_configuration_descriptor(i, speed_id);
    let mut out = Vec::new();
    let db = unsafe {
        core::slice::from_raw_parts(
            &desc as *const USBConfigurationDescriptor as *const u8,
            core::mem::size_of::<USBConfigurationDescriptor>(),
        )
    };
    out.extend_from_slice(db);

    let d = lock_descriptors();
    if let Some(config) = d.configurations.get(i) {
        let n_int = config.descriptor.b_num_interfaces as usize;
        for j in 0..n_int.min(config.interfaces.len()) {
            let iface = &config.interfaces[j];
            let ib = unsafe {
                core::slice::from_raw_parts(
                    &iface.descriptor as *const USBInterfaceDescriptor as *const u8,
                    core::mem::size_of::<USBInterfaceDescriptor>(),
                )
            };
            out.extend_from_slice(ib);
            let n_ep = iface.descriptor.b_num_endpoints as usize;
            for k in 0..n_ep.min(iface.endpoint_descriptors.len()) {
                let ep = &iface.endpoint_descriptors[k];
                let eb = unsafe {
                    core::slice::from_raw_parts(
                        ep as *const USBEndpointDescriptor as *const u8,
                        core::mem::size_of::<USBEndpointDescriptor>(),
                    )
                };
                out.extend_from_slice(eb);
            }
        }
    }
    out
}

/// Port of `getConfigurationTree`: descriptor bytes for a configuration.
pub fn usb_get_configuration_tree(i: usize, speed_id: u8) -> Vec<u8> {
    configuration_bytes(i, speed_id)
}

// ---------------------------------------------------------------------------
// Hardware/driver state
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Message {
    dir: USBDirection,
    data: *mut u8,
    data_len: usize,
}

unsafe impl Send for Message {}

struct UsbDriver {
    inited: bool,
    state: USBState,
    speed: u8,
    max_packet_size: u8,
    num_endpoints: usize,
    fifo_mode: USBFIFOMode,
    endpoint_handlers: [USBEndpointBidirHandlerInfo; USB_NUM_ENDPOINTS],
    in_interrupt_status: [u32; USB_NUM_ENDPOINTS],
    out_interrupt_status: [u32; USB_NUM_ENDPOINTS],
    message_queue: [crate::alloc::collections::VecDeque<Message>; USB_NUM_ENDPOINTS],
    ep_queue_first: i32,
    ep_queue_last: i32,
    fifos_used: u32,
    fifo_start: u32,
    global_in_nak: i32,
    global_out_nak: i32,
    control_send_buffer: Vec<u8>,
    control_recv_buffer: Vec<u8>,
    enumerate_handler: Option<USBEnumerateHandler>,
    start_handler: Option<USBStartHandler>,
    setup_handler: Option<USBSetupHandler>,
}

impl UsbDriver {
    fn new() -> Self {
        UsbDriver {
            inited: false,
            state: USBState::USBStart,
            speed: 0,
            max_packet_size: 0,
            num_endpoints: 0,
            fifo_mode: USBFIFOMode::FIFOOther,
            endpoint_handlers: [USBEndpointBidirHandlerInfo::default(); USB_NUM_ENDPOINTS],
            in_interrupt_status: [0; USB_NUM_ENDPOINTS],
            out_interrupt_status: [0; USB_NUM_ENDPOINTS],
            message_queue: [
                crate::alloc::collections::VecDeque::new(),
                crate::alloc::collections::VecDeque::new(),
                crate::alloc::collections::VecDeque::new(),
                crate::alloc::collections::VecDeque::new(),
                crate::alloc::collections::VecDeque::new(),
                crate::alloc::collections::VecDeque::new(),
            ],
            ep_queue_first: 0xFF,
            ep_queue_last: 0xFF,
            fifos_used: 0,
            fifo_start: active_platform_config().periodic_tx_fifo_start,
            global_in_nak: 0,
            global_out_nak: 0,
            control_send_buffer: Vec::new(),
            control_recv_buffer: Vec::new(),
            enumerate_handler: None,
            start_handler: None,
            setup_handler: None,
        }
    }
}

static USB_DRIVER: OnceLock<Mutex<UsbDriver>> = OnceLock::new();

fn usb_driver() -> &'static Mutex<UsbDriver> {
    USB_DRIVER.get_or_init(|| Mutex::new(UsbDriver::new()))
}

fn lock_driver() -> MutexGuard<'static, UsbDriver> {
    usb_driver().lock().unwrap()
}

/// Reset the USB driver's software state and descriptor tables (test helper).
pub fn usb_reset_state() {
    let mut d = lock_driver();
    *d = UsbDriver::new();
    drop(d);
    initialize_descriptors();
}

pub fn usb_state() -> USBState {
    lock_driver().state
}

pub fn usb_get_speed_id() -> u8 {
    lock_driver().speed
}

/// Port of `usb_get_speed` (maps the hardware speed ID to USBSpeed).
pub fn usb_get_speed() -> USBSpeed {
    match lock_driver().speed {
        USB_HIGHSPEED => USBSpeed::USBHighSpeed,
        USB_FULLSPEED | USB_FULLSPEED_48_MHZ => USBSpeed::USBFullSpeed,
        USB_LOWSPEED => USBSpeed::USBLowSpeed,
        _ => USBSpeed::USBLowSpeed,
    }
}

/// Port of `packetsizeFromSpeed`.
pub fn packetsize_from_speed(speed_id: u8) -> u16 {
    match speed_id {
        USB_HIGHSPEED => 512,
        USB_FULLSPEED | USB_FULLSPEED_48_MHZ => 64,
        USB_LOWSPEED => 32,
        _ => 0xFFFF,
    }
}

const STATE_NAMES: [&str; 5] = ["start", "powered", "enumerated", "address", "configured"];

fn state_name(state: USBState) -> &'static str {
    let idx = state as usize;
    if idx < STATE_NAMES.len() {
        STATE_NAMES[idx]
    } else {
        "unknown"
    }
}

fn change_state(new_state: USBState) {
    let old_state = {
        let mut d = lock_driver();
        let old = d.state;
        d.state = new_state;
        old
    };
    uart_printf(&format!(
        "USB: State change: {} -> {}\r\n",
        state_name(old_state),
        state_name(new_state)
    ));
}

// ---------------------------------------------------------------------------
// Endpoint state / FIFO helpers
// ---------------------------------------------------------------------------

fn usb_global_set_out_nak() {
    let inc = {
        let mut d = lock_driver();
        d.global_out_nak += 1;
        d.global_out_nak > 1
    };
    if inc {
        return;
    }
    if (hw_read(DCTL) & DCTL_GOUTNAKSTS) == 0 {
        hw_write(DCTL, hw_read(DCTL) | DCTL_SGOUTNAK);
        while (hw_read(DCTL) & DCTL_GOUTNAKSTS) == 0 {}
    }
}

fn usb_global_clear_out_nak() {
    let stop = {
        let mut d = lock_driver();
        d.global_out_nak -= 1;
        if d.global_out_nak > 0 {
            true
        } else {
            d.global_out_nak = 0;
            false
        }
    };
    if stop {
        return;
    }
    if (hw_read(DCTL) & DCTL_GOUTNAKSTS) != 0 {
        hw_write(DCTL, hw_read(DCTL) | DCTL_CGOUTNAK);
        while (hw_read(DCTL) & DCTL_GOUTNAKSTS) != 0 {}
    }
}

fn usb_global_set_in_nak() {
    let inc = {
        let mut d = lock_driver();
        d.global_in_nak += 1;
        d.global_in_nak > 1
    };
    if inc {
        return;
    }
    if (hw_read(DCTL) & DCTL_GPINNAKSTS) == 0 {
        hw_write(DCTL, hw_read(DCTL) | DCTL_SGNPINNAK);
        while (hw_read(DCTL) & DCTL_GPINNAKSTS) == 0 {}
    }
}

fn usb_global_clear_in_nak() {
    let stop = {
        let mut d = lock_driver();
        d.global_in_nak -= 1;
        if d.global_in_nak > 0 {
            true
        } else {
            d.global_in_nak = 0;
            false
        }
    };
    if stop {
        return;
    }
    if (hw_read(DCTL) & DCTL_GPINNAKSTS) != 0 {
        hw_write(DCTL, hw_read(DCTL) | DCTL_CGNPINNAK);
        while (hw_read(DCTL) & DCTL_GPINNAKSTS) != 0 {}
    }
}

fn usb_epmis() -> u32 {
    (hw_read(DCFG) >> DCFG_ACTIVE_EP_COUNT_SHIFT) & DCFG_ACTIVE_EP_COUNT_MASK
}

fn usb_set_epmis(amount: u32) {
    let v = hw_read(DCFG) & !(DCFG_ACTIVE_EP_COUNT_MASK << DCFG_ACTIVE_EP_COUNT_SHIFT);
    hw_write(
        DCFG,
        v | ((amount & DCFG_ACTIVE_EP_COUNT_MASK) << DCFG_ACTIVE_EP_COUNT_SHIFT),
    );
}

fn usb_mod_epmis(delta: i32) {
    let current = usb_epmis() as i32;
    usb_set_epmis((current + delta) as u32);
}

fn usb_flush_fifo(fifo: i32) {
    uart_printf(&format!("USB: Flushing {}.\n", fifo));
    while (hw_read(GRSTCTL) & GRSTCTL_AHBIDLE) == 0 {}
    hw_write(
        GRSTCTL,
        (((fifo as u32) & GRSTCTL_TXFFNUM_MASK) << GRSTCTL_TXFFNUM_SHIFT) | GRSTCTL_TXFFLUSH,
    );
    while (hw_read(GRSTCTL) & GRSTCTL_TXFFLUSH) != 0 {}
}

fn usb_flush_all_fifos() {
    usb_flush_fifo(0x10);
}

fn usb_modify_next_ep(ep: usize, next: u32) {
    let ctrl = ep_read_control(true, ep);
    let v = (ctrl & !(USB_EPCON_NEXTEP_MASK << USB_EPCON_NEXTEP_SHIFT))
        | ((next & USB_EPCON_NEXTEP_MASK) << USB_EPCON_NEXTEP_SHIFT);
    ep_write_control(true, ep, v);
}

fn usb_add_ep_to_queue(ep: usize) {
    let first;
    let last;
    {
        let mut d = lock_driver();
        if d.ep_queue_first == 0xFF {
            d.ep_queue_first = ep as i32;
            d.ep_queue_last = ep as i32;
            first = ep as i32;
            last = ep as i32;
            drop(d);
            usb_modify_next_ep(ep, ep as u32);
        } else {
            first = d.ep_queue_first;
            last = d.ep_queue_last;
            drop(d);
            usb_modify_next_ep(ep, last as u32);
            usb_modify_next_ep(first as usize, ep as u32);
            lock_driver().ep_queue_last = ep as i32;
        }
    }
    let _ = (first, last);
    usb_mod_epmis(1);

    let mut line = String::from("USB: loop = ");
    for i in 0..USB_NUM_ENDPOINTS {
        let n = (ep_read_control(true, i) >> USB_EPCON_NEXTEP_SHIFT) & USB_EPCON_NEXTEP_MASK;
        line.push_str(&format!("{} ", n));
    }
    line.push('\n');
    uart_printf(&line);
}

fn usb_claim_fifo(ep: usize) {
    let cfg = active_platform_config();
    for i in 1..USB_NUM_FIFOS {
        let available = {
            let d = lock_driver();
            (d.fifos_used & (1 << (i - 1))) == 0
        };
        if available {
            let fstart = {
                let mut d = lock_driver();
                d.fifos_used |= 1 << (i - 1);
                let s = d.fifo_start;
                d.fifo_start = d.fifo_start.wrapping_add(cfg.periodic_tx_fifo_depth);
                s
            };
            hw_write(
                dieptxf(i as u32),
                fstart | (cfg.periodic_tx_fifo_depth << FIFO_DEPTH_SHIFT),
            );
            let ctrl = ep_read_control(true, ep);
            let v = (ctrl & !(USB_EPCON_TXFNUM_MASK << USB_EPCON_TXFNUM_SHIFT))
                | (((i as u32) & USB_EPCON_TXFNUM_MASK) << USB_EPCON_TXFNUM_SHIFT);
            ep_write_control(true, ep, v);
            usb_flush_fifo(i);
            uart_printf(&format!(
                "USB: {} claimed FIFO {}. (0x{:08x}/0x{:08x}).\n",
                ep,
                i,
                hw_read(dieptxf(i as u32)),
                ep_read_control(true, ep)
            ));
            break;
        }
    }
}

fn usb_remove_ep_from_queue(ep: usize) {
    let mut first;
    let mut last;
    {
        let d = lock_driver();
        first = d.ep_queue_first;
        last = d.ep_queue_last;
    }
    if ep as i32 == first {
        if ep as i32 == last {
            let mut d = lock_driver();
            d.ep_queue_first = 0xFF;
            d.ep_queue_last = 0xFF;
        } else {
            let mut found = USB_NUM_ENDPOINTS;
            for i in 0..USB_NUM_ENDPOINTS {
                let tn = (ep_read_control(true, i) >> USB_EPCON_NEXTEP_SHIFT)
                    & USB_EPCON_NEXTEP_MASK;
                if tn == ep as u32 {
                    found = i;
                    break;
                }
            }
            if found < USB_NUM_ENDPOINTS {
                first = found as i32;
                lock_driver().ep_queue_first = first;
                usb_modify_next_ep(found, last as u32);
            } else {
                lock_driver().ep_queue_first = 0xFF;
            }
        }
    } else if ep as i32 == last {
        let next = (ep_read_control(true, ep) >> USB_EPCON_NEXTEP_SHIFT) & USB_EPCON_NEXTEP_MASK;
        if first != 0xFF {
            usb_modify_next_ep(first as usize, next);
        }
        last = next as i32;
        lock_driver().ep_queue_last = last;
    } else {
        let next = (ep_read_control(true, ep) >> USB_EPCON_NEXTEP_SHIFT) & USB_EPCON_NEXTEP_MASK;
        for i in 0..USB_NUM_ENDPOINTS {
            let tn = (ep_read_control(true, i) >> USB_EPCON_NEXTEP_SHIFT) & USB_EPCON_NEXTEP_MASK;
            if tn == ep as u32 {
                usb_modify_next_ep(i, next);
            }
        }
    }

    usb_mod_epmis(-1);

    let mut line = String::from("USB: loop = ");
    for i in 0..USB_NUM_ENDPOINTS {
        let n = (ep_read_control(true, i) >> USB_EPCON_NEXTEP_SHIFT) & USB_EPCON_NEXTEP_MASK;
        line.push_str(&format!("{} ", n));
    }
    line.push('\n');
    uart_printf(&line);
}

fn usb_release_fifo(ep: usize) {
    let fifo = ((ep_read_control(true, ep) >> USB_EPCON_TXFNUM_SHIFT) & USB_EPCON_TXFNUM_MASK)
        as i32;
    if fifo > 0 {
        {
            let mut d = lock_driver();
            d.fifos_used &= !(1 << (fifo - 1));
        }
        let ctrl = ep_read_control(true, ep)
            & !(USB_EPCON_TXFNUM_MASK << USB_EPCON_TXFNUM_SHIFT);
        ep_write_control(true, ep, ctrl);
        usb_flush_fifo(fifo);
    }
}

/// Port of `usb_enable_endpoint`.
pub fn usb_enable_endpoint(ep: i32, dir: USBDirection, transfer_type: USBTransferType, mps: i32) {
    if ep < 0 || ep as usize >= USB_NUM_ENDPOINTS {
        return;
    }
    let ep = ep as usize;
    let fifo_mode = lock_driver().fifo_mode;
    if ep == USB_CONTROLEP {
        ep_write_control(true, ep, USB_EPCON_ACTIVE | USB_EPCON_SETNAK);
        ep_write_control(false, ep, USB_EPCON_ACTIVE | USB_EPCON_SETNAK);
        while (ep_read_control(true, ep) & USB_EPCON_NAKSTS) == 0 {}
        while (ep_read_control(false, ep) & USB_EPCON_NAKSTS) == 0 {}
        if fifo_mode == USBFIFOMode::FIFOShared {
            usb_add_ep_to_queue(ep);
        }
        let mask = hw_read(DAINTMSK)
            | ((1 << USB_CONTROLEP) << DAINTMSK_OUT_SHIFT)
            | ((1 << USB_CONTROLEP) << DAINTMSK_IN_SHIFT);
        hw_write(DAINTMSK, mask);
    } else {
        if dir != USBDirection::USBOut {
            let mut ctrl =
                ((mps as u32) & USB_EPCON_MPS_MASK) | (((transfer_type as u32) & USB_EPCON_TYPE_MASK) << USB_EPCON_TYPE_SHIFT);
            ep_write_control(true, ep, ctrl);
            if fifo_mode == USBFIFOMode::FIFODedicated {
                usb_claim_fifo(ep);
            } else if fifo_mode == USBFIFOMode::FIFOShared {
                usb_add_ep_to_queue(ep);
            }
            ctrl = ep_read_control(true, ep);
            ep_write_control(
                true,
                ep,
                ctrl | USB_EPCON_ACTIVE | USB_EPCON_SETD0PID | USB_EPCON_SETNAK,
            );
            while (ep_read_control(true, ep) & USB_EPCON_NAKSTS) == 0 {}
            hw_write(
                DAINTMSK,
                hw_read(DAINTMSK) | (1 << (DAINTMSK_IN_SHIFT + ep as u32)),
            );
        }
        if dir != USBDirection::USBIn {
            let ctrl = ((mps as u32) & USB_EPCON_MPS_MASK)
                | (((transfer_type as u32) & USB_EPCON_TYPE_MASK) << USB_EPCON_TYPE_SHIFT)
                | USB_EPCON_ACTIVE
                | USB_EPCON_SETD0PID
                | USB_EPCON_SETNAK;
            ep_write_control(false, ep, ctrl);
            while (ep_read_control(false, ep) & USB_EPCON_NAKSTS) == 0 {}
            hw_write(
                DAINTMSK,
                hw_read(DAINTMSK) | (1 << (DAINTMSK_OUT_SHIFT + ep as u32)),
            );
        }
    }
}

fn usb_cancel_in(ep: usize) {
    uart_printf(&format!(
        "USB: Cancelling IN EP {} (0x{:08x}).\n",
        ep,
        ep_read_control(true, ep)
    ));
    usb_global_set_in_nak();
    let fnum = ((ep_read_control(true, ep) >> USB_EPCON_TXFNUM_SHIFT) & USB_EPCON_TXFNUM_MASK)
        as i32;
    let ctrl = ep_read_control(true, ep) | USB_EPCON_SETNAK;
    ep_write_control(true, ep, ctrl);
    while (ep_read_control(true, ep) & USB_EPCON_NAKSTS) == 0 {}
    let ctrl = ep_read_control(true, ep) | USB_EPCON_DISABLE;
    ep_write_control(true, ep, ctrl);
    while (ep_read(true, ep, EP_FIELD_INTERRUPT) & USB_EPINT_EPDisbld) == 0 {}
    let ints = ep_read(true, ep, EP_FIELD_INTERRUPT);
    ep_write(true, ep, EP_FIELD_INTERRUPT, ints);
    let ctrl = ep_read_control(true, ep) & !USB_EPCON_DISABLE;
    ep_write_control(true, ep, ctrl);
    usb_flush_fifo(fnum);
    usb_global_clear_in_nak();
}

fn usb_cancel_out(ep: usize) {
    uart_printf(&format!(
        "USB: Cancelling OUT EP {} (0x{:08x}).\n",
        ep,
        ep_read_control(false, ep)
    ));
    usb_global_set_out_nak();
    let ctrl = ep_read_control(false, ep) | USB_EPCON_DISABLE | USB_EPCON_SETNAK;
    ep_write_control(false, ep, ctrl);
    if ep > 0 {
        while (ep_read(false, ep, EP_FIELD_INTERRUPT) & USB_EPINT_EPDisbld) == 0 {}
        let ints = ep_read(false, ep, EP_FIELD_INTERRUPT);
        ep_write(false, ep, EP_FIELD_INTERRUPT, ints);
    }
    usb_global_clear_out_nak();
}

fn usb_cancel_endpoint(ep: usize) {
    let dir = usb_ep_direction(ep);
    if dir != USBDirection::USBOut && (ep_read_control(true, ep) & USB_EPCON_ENABLE) != 0 {
        usb_cancel_in(ep);
    }
    if dir != USBDirection::USBIn && (ep_read_control(false, ep) & USB_EPCON_ENABLE) != 0 {
        usb_cancel_out(ep);
    }
}

/// Port of `usb_disable_endpoint`.
pub fn usb_disable_endpoint(ep: i32) {
    if ep < 0 || ep as usize >= USB_NUM_ENDPOINTS {
        return;
    }
    let ep = ep as usize;
    let dir = usb_ep_direction(ep);
    let fifo_mode = lock_driver().fifo_mode;
    if dir != USBDirection::USBOut && (ep_read_control(true, ep) & USB_EPCON_ENABLE) != 0 {
        uart_printf(&format!("USB: Disabling IN EP {}.\n", ep));
        usb_global_set_in_nak();
        usb_cancel_in(ep);
        if fifo_mode == USBFIFOMode::FIFODedicated {
            usb_release_fifo(ep);
        } else if fifo_mode == USBFIFOMode::FIFOShared {
            usb_remove_ep_from_queue(ep);
        }
        usb_global_clear_in_nak();
    }
    if dir != USBDirection::USBIn && (ep_read_control(false, ep) & USB_EPCON_ENABLE) != 0 {
        uart_printf(&format!("USB: Disabling OUT EP {}.\n", ep));
        usb_global_set_out_nak();
        usb_cancel_out(ep);
        usb_global_clear_out_nak();
    }
    clear_ep_messages(ep);
}

fn usb_disable_all_endpoints() {
    for i in 0..USB_NUM_ENDPOINTS {
        usb_disable_endpoint(i as i32);
    }
}

fn usb_cancel_in_endpoints() {
    for i in 0..USB_NUM_ENDPOINTS {
        let should = {
            let d = lock_driver();
            d.message_queue[i]
                .front()
                .map(|q| q.dir == USBDirection::USBIn)
                .unwrap_or(false)
        };
        if should {
            usb_cancel_endpoint(i);
        }
    }
}

fn usb_txrx(endpoint: usize, direction: USBDirection, buffer: *mut u8, buffer_len: i32) {
    if endpoint >= USB_NUM_ENDPOINTS {
        return;
    }
    clean_and_invalidate_cache();

    let is_in = direction != USBDirection::USBOut;
    let daint = if !is_in {
        1u32 << (DAINTMSK_OUT_SHIFT + endpoint as u32)
    } else {
        1u32 << (DAINTMSK_IN_SHIFT + endpoint as u32)
    };
    if is_in && get_txqs_pc_avail(hw_read(GNPTXFSTS)) == 0 {
        uart_printf("USB: FIFO full. Can't send!\n");
        return;
    }

    hw_write(DAINTMSK, hw_read(DAINTMSK) | daint);
    ep_write(
        is_in,
        endpoint,
        EP_FIELD_DMA_ADDRESS,
        buffer as usize as u32,
    );
    let packet_length = (ep_read_control(is_in, endpoint) & USB_EPCON_MPS_MASK) as i32;
    let transfer_size;
    if endpoint == USB_CONTROLEP {
        if !is_in {
            transfer_size = ((USB_SETUP_PACKETS_AT_A_TIME & DOEPTSIZ0_SUPCNT_MASK)
                << DOEPTSIZ0_SUPCNT_SHIFT)
                | ((USB_SETUP_PACKETS_AT_A_TIME & DOEPTSIZ0_PKTCNT_MASK)
                    << DEPTSIZ_PKTCNT_SHIFT)
                | ((buffer_len as u32) & DEPTSIZ0_XFERSIZ_MASK);
        } else {
            transfer_size = (1u32 << DEPTSIZ_PKTCNT_SHIFT)
                | ((buffer_len as u32) & DEPTSIZ0_XFERSIZ_MASK)
                | ((USB_MULTICOUNT & DIEPTSIZ_MC_MASK) << DIEPTSIZ_MC_SHIFT);
        }
    } else {
        let mut packet_count = if packet_length <= 0 {
            if buffer_len > 0 {
                1
            } else {
                0
            }
        } else {
            let mut pc = buffer_len / packet_length;
            if (buffer_len % packet_length) != 0 {
                pc += 1;
            }
            pc
        };
        if packet_count < 0 {
            packet_count = 0;
        }
        let mut sz = (((packet_count as u32) & DEPTSIZ_PKTCNT_MASK) << DEPTSIZ_PKTCNT_SHIFT)
            | ((buffer_len as u32) & DEPTSIZ_XFERSIZ_MASK);
        if is_in {
            sz |= (USB_MULTICOUNT & DIEPTSIZ_MC_MASK) << DIEPTSIZ_MC_SHIFT;
        }
        transfer_size = sz;
    }
    ep_write(is_in, endpoint, EP_FIELD_TRANSFER_SIZE, transfer_size);
    ep_write(is_in, endpoint, EP_FIELD_INTERRUPT, 0xFFFF_FFFF);
    let ctrl = ep_read_control(is_in, endpoint) & !USB_EPCON_DISABLE;
    ep_write_control(is_in, endpoint, ctrl);
    let ctrl = ep_read_control(is_in, endpoint) | USB_EPCON_ENABLE | USB_EPCON_CLEARNAK;
    ep_write_control(is_in, endpoint, ctrl);
}

fn reset_usb() -> i32 {
    {
        let mut d = lock_driver();
        d.global_in_nak = 0;
        d.global_out_nak = 0;
    }
    usb_global_set_in_nak();
    usb_global_set_out_nak();

    usb_disable_all_endpoints();
    usb_cancel_endpoint(0);
    usb_flush_all_fifos();

    hw_write(DCFG, hw_read(DCFG) & !DCFG_DEVICEADDRMSK);
    hw_write(
        GINTMSK,
        GINTMSK_RESET
            | GINTMSK_ENUMDONE
            | GINTMSK_INEP
            | GINTMSK_OEP
            | GINTMSK_DISCONNECT
            | GINTMSK_EPMIS,
    );
    let cfg = active_platform_config();
    hw_write(GRXFSIZ, cfg.rx_fifo_depth);
    hw_write(
        GNPTXFSIZ,
        (cfg.tx_fifo_depth << FIFO_DEPTH_SHIFT) | cfg.tx_fifo_start,
    );

    {
        let mut d = lock_driver();
        d.fifos_used = 0;
        d.fifo_start = cfg.periodic_tx_fifo_start;
    }

    for i in 0..USB_NUM_ENDPOINTS {
        ep_write(
            true,
            i,
            EP_FIELD_INTERRUPT,
            USB_EPINT_INEPNakEff
                | USB_EPINT_INTknEPMis
                | USB_EPINT_INTknTXFEmp
                | USB_EPINT_TimeOUT
                | USB_EPINT_AHBErr
                | USB_EPINT_EPDisbld
                | USB_EPINT_XferCompl,
        );
        ep_write(
            false,
            i,
            EP_FIELD_INTERRUPT,
            USB_EPINT_OUTTknEPDis
                | USB_EPINT_SetUp
                | USB_EPINT_AHBErr
                | USB_EPINT_EPDisbld
                | USB_EPINT_XferCompl,
        );
        clear_ep_messages(i);
    }

    hw_write(
        DAINTMSK,
        (1 << DAINTMSK_IN_SHIFT) | (1 << DAINTMSK_OUT_SHIFT),
    );
    hw_write(
        DOEPMSK,
        USB_EPINT_XferCompl | USB_EPINT_SetUp | USB_EPINT_Back2BackSetup,
    );
    hw_write(
        DIEPMSK,
        USB_EPINT_XferCompl | USB_EPINT_AHBErr | USB_EPINT_TimeOUT,
    );

    usb_enable_endpoint(
        USB_CONTROLEP as i32,
        USBDirection::USBBiDir,
        USBTransferType::USBControl,
        0x80,
    );
    let recv_ptr = {
        let mut d = lock_driver();
        if d.control_recv_buffer.len() < 8 {
            d.control_recv_buffer.resize(CONTROL_RECV_BUFFER_LEN, 0);
        }
        d.control_recv_buffer.as_mut_ptr()
    };
    usb_receive_control(recv_ptr, core::mem::size_of::<USBSetupPacket>() as i32);

    usb_global_clear_in_nak();
    usb_global_clear_out_nak();

    uart_printf("USB: EP Directions\n");
    for i in 0..USB_NUM_ENDPOINTS {
        let dir = usb_ep_direction(i);
        let sdir = match dir {
            USBDirection::USBIn => "in",
            USBDirection::USBOut => "out",
            USBDirection::USBBiDir => "bidir",
        };
        uart_printf(&format!(
            "EP{}: {} (0x{:08x}/0x{:08x})\n",
            i,
            sdir,
            ep_read_control(true, i),
            ep_read_control(false, i)
        ));
    }
    0
}

// ---------------------------------------------------------------------------
// Message queues
// ---------------------------------------------------------------------------

fn continue_message_queue(ep: usize) -> i32 {
    let msg = {
        let d = lock_driver();
        d.message_queue[ep].front().copied()
    };
    if let Some(q) = msg {
        usb_txrx(ep, q.dir, q.data, q.data_len as i32);
        1
    } else {
        0
    }
}

fn clear_message(ep: usize) -> i32 {
    let had = {
        let mut d = lock_driver();
        if d.message_queue[ep].pop_front().is_some() {
            true
        } else {
            false
        }
    };
    if had {
        1
    } else {
        0
    }
}

fn clear_ep_messages(ep: usize) {
    let mut d = lock_driver();
    d.message_queue[ep].clear();
}

fn advance_message_queue(ep: usize) -> i32 {
    if clear_message(ep) != 0 {
        continue_message_queue(ep)
    } else {
        0
    }
}

fn queue_message(ep: i32, dir: USBDirection, data: *mut u8, data_len: usize) {
    if ep < 0 || ep as usize >= USB_NUM_ENDPOINTS {
        return;
    }
    let ep = ep as usize;
    let was_empty = {
        let mut d = lock_driver();
        let empty = d.message_queue[ep].is_empty();
        d.message_queue[ep].push_back(Message {
            dir,
            data,
            data_len,
        });
        empty
    };
    if was_empty {
        continue_message_queue(ep);
    }
}

fn is_setup_phase_done() -> bool {
    let status = hw_read(DAINTMSK);
    let mut is_done = false;
    if (status & (1 << (USB_CONTROLEP as u32 + DAINTMSK_OUT_SHIFT)))
        == (1 << (USB_CONTROLEP as u32 + DAINTMSK_OUT_SHIFT))
    {
        let setup_seen = {
            let d = lock_driver();
            (d.out_interrupt_status[USB_CONTROLEP] & USB_EPINT_SetUp) == USB_EPINT_SetUp
        };
        if setup_seen {
            is_done = true;
            advance_message_queue(USB_CONTROLEP);
        }
    }
    ep_write(false, USB_CONTROLEP, EP_FIELD_INTERRUPT, USB_EPINT_SetUp);
    is_done
}

fn handle_tx_interrupts(endpoint: usize) {
    let status = {
        let d = lock_driver();
        d.in_interrupt_status[endpoint]
    };
    if status == 0 {
        return;
    }

    if (status & USB_EPINT_INEPNakEff) == USB_EPINT_INEPNakEff {
        ep_write(true, endpoint, EP_FIELD_INTERRUPT, USB_EPINT_INEPNakEff);
        uart_printf(&format!(
            "in ep nak eff {} (0x{:08x})\n",
            endpoint,
            ep_read_control(true, endpoint)
        ));
    }
    if (status & USB_EPINT_INTknEPMis) == USB_EPINT_INTknEPMis {
        ep_write(true, endpoint, EP_FIELD_INTERRUPT, USB_EPINT_INTknEPMis);
        uart_printf(&format!("USB: EP Token Mismatch on {}!\n", endpoint));
        hw_write(GINTSTS, hw_read(GINTSTS) | GINTMSK_EPMIS);
    }
    if (status & USB_EPINT_INTknTXFEmp) == USB_EPINT_INTknTXFEmp {
        ep_write(true, endpoint, EP_FIELD_INTERRUPT, USB_EPINT_INTknTXFEmp);
    }
    if (status & USB_EPINT_TimeOUT) == USB_EPINT_TimeOUT {
        ep_write(true, endpoint, EP_FIELD_INTERRUPT, USB_EPINT_TimeOUT);
        uart_printf(&format!("in timeout {}\n", endpoint));
        advance_message_queue(endpoint);
    }
    if (status & USB_EPINT_AHBErr) == USB_EPINT_AHBErr {
        ep_write(true, endpoint, EP_FIELD_INTERRUPT, USB_EPINT_AHBErr);
        uart_printf("in ahberr\n");
    }
    if (status & USB_EPINT_EPDisbld) == USB_EPINT_EPDisbld {
        ep_write(true, endpoint, EP_FIELD_INTERRUPT, USB_EPINT_EPDisbld);
        uart_printf(&format!("in ep disabled {}\n", endpoint));
    }
    if (status & USB_EPINT_XferCompl) == USB_EPINT_XferCompl {
        ep_write(true, endpoint, EP_FIELD_INTERRUPT, USB_EPINT_XferCompl);
        let is_in = {
            let d = lock_driver();
            d.message_queue[endpoint]
                .front()
                .map(|q| q.dir == USBDirection::USBIn)
                .unwrap_or(false)
        };
        if is_in {
            advance_message_queue(endpoint);
        }
    }
}

fn handle_rx_interrupts(endpoint: usize) {
    let status = {
        let d = lock_driver();
        d.out_interrupt_status[endpoint]
    };
    if status == 0 {
        return;
    }

    if (status & USB_EPINT_Back2BackSetup) == USB_EPINT_Back2BackSetup {
        ep_write(false, endpoint, EP_FIELD_INTERRUPT, USB_EPINT_Back2BackSetup);
        uart_printf("out b2bsetup\n");
    }
    if (status & USB_EPINT_OUTTknEPDis) == USB_EPINT_OUTTknEPDis {
        ep_write(false, endpoint, EP_FIELD_INTERRUPT, USB_EPINT_OUTTknEPDis);
    }
    if (status & USB_EPINT_AHBErr) == USB_EPINT_AHBErr {
        ep_write(false, endpoint, EP_FIELD_INTERRUPT, USB_EPINT_AHBErr);
        uart_printf("out ahberr\n");
    }
    if (status & USB_EPINT_EPDisbld) == USB_EPINT_EPDisbld {
        ep_write(false, endpoint, EP_FIELD_INTERRUPT, USB_EPINT_EPDisbld);
        uart_printf("out ep disabled\n");
    }
    if (status & USB_EPINT_XferCompl) == USB_EPINT_XferCompl {
        ep_write(false, endpoint, EP_FIELD_INTERRUPT, USB_EPINT_XferCompl);
        let is_out = {
            let d = lock_driver();
            d.message_queue[endpoint]
                .front()
                .map(|q| q.dir == USBDirection::USBOut)
                .unwrap_or(false)
        };
        if endpoint == 0 {
            let recv_ptr = {
                let mut d = lock_driver();
                if d.control_recv_buffer.len() < 8 {
                    d.control_recv_buffer.resize(CONTROL_RECV_BUFFER_LEN, 0);
                }
                d.control_recv_buffer.as_mut_ptr()
            };
            usb_receive_control(recv_ptr, core::mem::size_of::<USBSetupPacket>() as i32);
        }
        if is_out {
            advance_message_queue(endpoint);
        }
    }
}

fn call_endpoint_handlers() {
    let status = hw_read(DAINTMSK);
    let mut in_bit = 1u32 << DAINTMSK_IN_SHIFT;
    let mut out_bit = 1u32 << DAINTMSK_OUT_SHIFT;
    for endpoint in 0..USB_NUM_ENDPOINTS {
        if (status & out_bit) != 0 {
            let out_status = lock_driver().out_interrupt_status[endpoint];
            if (out_status & USB_EPINT_XferCompl) == USB_EPINT_XferCompl {
                let handler_info = lock_driver().endpoint_handlers[endpoint].out;
                if let Some(handler) = handler_info.handler {
                    let data_len = {
                        let d = lock_driver();
                        d.message_queue[endpoint]
                            .front()
                            .map(|q| q.data_len)
                            .unwrap_or(0)
                    };
                    let left = ep_read(false, endpoint, EP_FIELD_TRANSFER_SIZE)
                        & DEPTSIZ_XFERSIZ_MASK;
                    let sent = data_len as u32;
                    if left > sent {
                        uart_printf(&format!(
                            "USB: Bad things! {} (0x{:08x}), {} (0x{:08x})!\n",
                            left, left, sent, sent
                        ));
                    }
                    let ctrl = ep_read_control(false, endpoint) | USB_EPCON_SETNAK;
                    ep_write_control(false, endpoint, ctrl);
                    while (ep_read_control(false, endpoint) & USB_EPCON_NAKSTS) == 0 {}
                    handler(handler_info.token, sent.wrapping_sub(left) as i32);
                }
            }
        }
        if (status & in_bit) != 0 {
            let in_status = lock_driver().in_interrupt_status[endpoint];
            if (in_status & USB_EPINT_XferCompl) == USB_EPINT_XferCompl {
                let handler_info = lock_driver().endpoint_handlers[endpoint].r#in;
                if let Some(handler) = handler_info.handler {
                    let data_len = {
                        let d = lock_driver();
                        d.message_queue[endpoint]
                            .front()
                            .map(|q| q.data_len)
                            .unwrap_or(0)
                    };
                    let left =
                        ep_read(true, endpoint, EP_FIELD_TRANSFER_SIZE) & DEPTSIZ_XFERSIZ_MASK;
                    let sent = data_len as u32;
                    if left > sent {
                        uart_printf(&format!(
                            "USB: Bad things! {} (0x{:08x}), {} (0x{:08x})!\n",
                            left, left, sent, sent
                        ));
                    }
                    let ctrl = ep_read_control(true, endpoint) | USB_EPCON_SETNAK;
                    ep_write_control(true, endpoint, ctrl);
                    while (ep_read_control(true, endpoint) & USB_EPCON_NAKSTS) == 0 {}
                    handler(handler_info.token, sent.wrapping_sub(left) as i32);
                }
            }
        }
        if (status & out_bit) != 0 {
            handle_rx_interrupts(endpoint);
        }
        if (status & in_bit) != 0 {
            handle_tx_interrupts(endpoint);
        }
        in_bit <<= 1;
        out_bit <<= 1;
    }
}

fn stall_control() {
    let ctrl = ep_read_control(true, USB_CONTROLEP) | USB_EPCON_STALL;
    ep_write_control(true, USB_CONTROLEP, ctrl);
}

fn set_configuration(i: usize) {
    let conf = {
        let d = lock_descriptors();
        d.configurations.get(i).cloned()
    };
    if let Some(configuration) = conf {
        for iface in &configuration.interfaces[..(configuration.descriptor.b_num_interfaces as usize)
            .min(configuration.interfaces.len())]
        {
            for ep_desc in &iface.endpoint_descriptors
                [..(iface.descriptor.b_num_endpoints as usize).min(iface.endpoint_descriptors.len())]
            {
                let addr = ep_desc.b_endpoint_address;
                let endpoint = (addr & 0x7F) as usize;
                if endpoint >= USB_NUM_ENDPOINTS {
                    continue;
                }
                if (addr & 0x80) != 0 {
                    let ctrl = ep_read_control(true, endpoint) | USB_EPCON_SETD0PID;
                    ep_write_control(true, endpoint, ctrl);
                } else {
                    let ctrl = ep_read_control(false, endpoint) | USB_EPCON_SETD0PID;
                    ep_write_control(false, endpoint, ctrl);
                }
            }
        }
    }
}

fn control_send_ptr() -> *mut u8 {
    let mut d = lock_driver();
    if d.control_send_buffer.len() < CONTROL_SEND_BUFFER_LEN {
        d.control_send_buffer.resize(CONTROL_SEND_BUFFER_LEN, 0);
    }
    d.control_send_buffer.as_mut_ptr()
}

fn write_control_send(data: &[u8]) -> *mut u8 {
    let mut d = lock_driver();
    if d.control_send_buffer.len() < CONTROL_SEND_BUFFER_LEN {
        d.control_send_buffer.resize(CONTROL_SEND_BUFFER_LEN, 0);
    }
    let n = data.len().min(d.control_send_buffer.len());
    d.control_send_buffer[..n].copy_from_slice(&data[..n]);
    d.control_send_buffer.as_mut_ptr()
}

fn copy_setup_packet() -> USBSetupPacket {
    let mut bytes = [0u8; 8];
    {
        let d = lock_driver();
        if d.control_recv_buffer.len() >= 8 {
            bytes.copy_from_slice(&d.control_recv_buffer[..8]);
        }
    }
    unsafe { core::ptr::read_unaligned(bytes.as_ptr() as *const USBSetupPacket) }
}

fn dump_bad_setup_packet(setup: &USBSetupPacket) {
    let bytes = unsafe {
        core::slice::from_raw_parts(
            setup as *const USBSetupPacket as *const u8,
            core::mem::size_of::<USBSetupPacket>(),
        )
    };
    uart_printf("Bad USB setup packet: ");
    for &b in bytes {
        uart_printf(&format!("0x{:08x} ", b));
    }
    uart_printf("\n");
}

fn handle_setup_packet(mut setup: USBSetupPacket) {
    let request_type = setup.request_type_type();
    let request = setup.b_request;
    let w_value = setup.w_value;
    let w_length = setup.w_length;
    let setup_handler = lock_driver().setup_handler;

    if request_type != USB_SETUP_PACKET_VENDOR {
        match request {
            USB_GET_DESCRIPTOR => {
                let mut length = w_length;
                let mut stall = false;
                let mut handled = false;
                match (w_value >> 8) as u8 {
                    USB_DEVICE_DESCRIPTOR_TYPE => {
                        let desc = usb_get_device_descriptor();
                        let bytes = desc.to_bytes();
                        if length as usize > bytes.len() {
                            length = bytes.len() as u16;
                        }
                        write_control_send(&bytes[..length as usize]);
                    }
                    USB_CONFIGURATION_DESCRIPTOR_TYPE => {
                        let bytes = configuration_bytes((w_value & 0xFF) as usize, usb_get_speed_id());
                        if length as usize > bytes.len() {
                            length = bytes.len() as u16;
                        }
                        let _ = write_control_send(&bytes[..length as usize]);
                    }
                    USB_STRING_DESCRIPTOR_TYPE => {
                        if let Some(desc) = usb_get_string_descriptor((w_value & 0xFF) as u8) {
                            let bytes = desc.to_bytes();
                            if length > desc.b_length as u16 {
                                length = desc.b_length as u16;
                            }
                            let n = (length as usize).min(bytes.len());
                            write_control_send(&bytes[..n]);
                        } else {
                            stall = true;
                        }
                    }
                    USB_DEVICE_QUALIFIER_DESCRIPTOR_TYPE => {
                        let desc = usb_get_device_qualifier_descriptor();
                        let bytes = desc.to_bytes();
                        if length as usize > bytes.len() {
                            length = bytes.len() as u16;
                        }
                        write_control_send(&bytes[..length as usize]);
                    }
                    _ => stall = true,
                }

                if (usb_state() as u32) < USBError {
                    if stall {
                        if let Some(h) = setup_handler {
                            if h(&mut setup) != 0 {
                                handled = true;
                            }
                        }
                        if !handled {
                            uart_printf(&format!(
                                "Unknown descriptor request: {}\r\n",
                                w_value >> 8
                            ));
                            stall_control();
                        }
                    } else {
                        usb_send_control(control_send_ptr(), length as i32);
                    }
                }
            }
            USB_SET_ADDRESS => {
                let speed = ((hw_read(DSTS) >> 1) & 3) as u8;
                {
                    let mut d = lock_driver();
                    d.speed = speed;
                    d.max_packet_size = packetsize_from_speed(speed) as u8;
                }
                hw_write(
                    DCFG,
                    (hw_read(DCFG) & !DCFG_DEVICEADDRMSK)
                        | (((w_value as u32) & DCFG_DEVICEADDR_UNSHIFTED_MASK)
                            << DCFG_DEVICEADDR_SHIFT),
                );
                usb_send_control(control_send_ptr(), 0);
                if (usb_state() as u32) < USBError {
                    change_state(USBState::USBAddress);
                }
            }
            USB_SET_INTERFACE => {
                usb_send_control(control_send_ptr(), 0);
            }
            USB_GET_STATUS => {
                write_control_send(&[0u8, 0u8]);
                usb_send_control(control_send_ptr(), 2);
            }
            USB_GET_CONFIGURATION => {}
            USB_SET_CONFIGURATION => {
                set_configuration(0);
                usb_send_control(control_send_ptr(), 0);
                if (usb_state() as u32) < USBError {
                    change_state(USBState::USBConfigured);
                    let start = lock_driver().start_handler;
                    if let Some(h) = start {
                        h();
                    }
                }
            }
            _ => {
                let mut handled = false;
                if let Some(h) = setup_handler {
                    if h(&mut setup) != 0 {
                        handled = true;
                    }
                }
                if !handled {
                    dump_bad_setup_packet(&setup);
                    stall_control();
                }
            }
        }
    } else {
        let mut handled = false;
        if let Some(h) = setup_handler {
            if h(&mut setup) != 0 {
                handled = true;
            }
        }
        if !handled {
            dump_bad_setup_packet(&setup);
            stall_control();
        }
    }
}

// ---------------------------------------------------------------------------
// Public USB API
// ---------------------------------------------------------------------------

pub fn usb_send_control(buffer: *mut u8, buffer_len: i32) {
    queue_message(USB_CONTROLEP as i32, USBDirection::USBIn, buffer, buffer_len.max(0) as usize);
}

pub fn usb_receive_control(buffer: *mut u8, buffer_len: i32) {
    queue_message(
        USB_CONTROLEP as i32,
        USBDirection::USBOut,
        buffer,
        buffer_len.max(0) as usize,
    );
}

pub fn usb_send_bulk(endpoint: u8, buffer: *mut u8, buffer_len: i32) {
    queue_message(endpoint as i32, USBDirection::USBIn, buffer, buffer_len.max(0) as usize);
}

pub fn usb_send_interrupt(endpoint: u8, buffer: *mut u8, buffer_len: i32) {
    queue_message(endpoint as i32, USBDirection::USBIn, buffer, buffer_len.max(0) as usize);
}

pub fn usb_receive_bulk(endpoint: u8, buffer: *mut u8, buffer_len: i32) {
    queue_message(endpoint as i32, USBDirection::USBOut, buffer, buffer_len.max(0) as usize);
}

pub fn usb_receive_interrupt(endpoint: u8, buffer: *mut u8, buffer_len: i32) {
    queue_message(endpoint as i32, USBDirection::USBOut, buffer, buffer_len.max(0) as usize);
}

pub trait IntoUsbEndpointHandler {
    fn into_endpoint_handler(self) -> Option<USBEndpointHandler>;
}

impl IntoUsbEndpointHandler for USBEndpointHandler {
    fn into_endpoint_handler(self) -> Option<USBEndpointHandler> {
        Some(self)
    }
}

impl IntoUsbEndpointHandler for Option<USBEndpointHandler> {
    fn into_endpoint_handler(self) -> Option<USBEndpointHandler> {
        self
    }
}

pub trait IntoUsbSetupHandler {
    fn into_setup_handler(self) -> Option<USBSetupHandler>;
}

impl IntoUsbSetupHandler for USBSetupHandler {
    fn into_setup_handler(self) -> Option<USBSetupHandler> {
        Some(self)
    }
}

impl IntoUsbSetupHandler for Option<USBSetupHandler> {
    fn into_setup_handler(self) -> Option<USBSetupHandler> {
        self
    }
}

pub fn usb_install_ep_handler<H: IntoUsbEndpointHandler>(
    endpoint: i32,
    direction: USBDirection,
    handler: H,
    token: u32,
) -> i32 {
    if endpoint < 0 || endpoint as usize >= USB_NUM_ENDPOINTS {
        return -1;
    }
    let ep = endpoint as usize;
    let handler = handler.into_endpoint_handler();
    let mut d = lock_driver();
    match direction {
        USBDirection::USBIn => {
            d.endpoint_handlers[ep].r#in.handler = handler;
            d.endpoint_handlers[ep].r#in.token = token;
        }
        USBDirection::USBOut => {
            d.endpoint_handlers[ep].out.handler = handler;
            d.endpoint_handlers[ep].out.token = token;
        }
        _ => return -1,
    }
    0
}

pub fn usb_install_setup_handler<H: IntoUsbSetupHandler>(handler: H) -> i32 {
    lock_driver().setup_handler = handler.into_setup_handler();
    0
}

fn release_configurations() {
    let mut d = lock_descriptors();
    release_configurations_locked(&mut d);
}

fn release_string_descriptors() {
    let mut d = lock_descriptors();
    release_string_descriptors_locked(&mut d);
}

/// Port of `usb_setup`.
pub fn usb_setup(h_enumerate: USBEnumerateHandler, h_start: USBStartHandler) -> i32 {
    usb_shutdown();

    {
        let mut d = lock_driver();
        d.endpoint_handlers = [USBEndpointBidirHandlerInfo::default(); USB_NUM_ENDPOINTS];
        d.start_handler = Some(h_start);
        d.enumerate_handler = Some(h_enumerate);
        d.setup_handler = None;
    }

    if lock_driver().inited {
        return 0;
    }

    {
        let mut d = lock_driver();
        if d.control_send_buffer.is_empty() {
            d.control_send_buffer = vec![0u8; CONTROL_SEND_BUFFER_LEN];
        }
        if d.control_recv_buffer.is_empty() {
            d.control_recv_buffer = vec![0u8; CONTROL_RECV_BUFFER_LEN];
        }
        for q in d.message_queue.iter_mut() {
            q.clear();
        }
    }

    change_state(USBState::USBStart);
    initialize_descriptors();

    let cfg = active_platform_config();
    if cfg.variant == UsbPhyVariant::OneG {
        power_ctrl(POWER_USB, true);
        udelay(USB_START_DELAYUS);
    } else {
        udelay(10_000);
    }

    clock_gate_switch(cfg.otg_clock_gate, true);
    clock_gate_switch(cfg.phy_clock_gate, true);
    if cfg.has_edram_clockgate {
        clock_gate_switch(EDRAM_CLOCKGATE, true);
    }

    hw_write(
        PCGCCTL,
        (hw_read(PCGCCTL) & !PCGCCTL_ONOFF_MASK) | PCGCCTL_ON,
    );
    udelay(USB_ONOFFSTART_DELAYUS);

    hw_write(DCTL, hw_read(DCTL) | DCTL_SFTDISCONNECT);
    udelay(USB_SFTDISCONNECT_DELAYUS);

    usb_phy_init();

    uart_printf(&format!(
        "USB: Hardware Configuration\n    HWCFG1 = 0x{:08x}\n    HWCFG2 = 0x{:08x}\n    HWCFG3 = 0x{:08x}\n    HWCFG4 = 0x{:08x}\n",
        hw_read(GHWCFG1),
        hw_read(GHWCFG2),
        hw_read(GHWCFG3),
        hw_read(GHWCFG4)
    ));

    lock_driver().inited = true;
    interrupt_install(cfg.interrupt, usb_irq_handler, 0);

    usb_start();
    0
}

/// Port of `usb_start`.
pub fn usb_start() -> i32 {
    lock_driver().speed = 0;
    let fifo_mode = if (hw_read(GHWCFG4) & GHWCFG4_DED_FIFO_EN) != 0 {
        USBFIFOMode::FIFODedicated
    } else {
        USBFIFOMode::FIFOShared
    };
    lock_driver().fifo_mode = fifo_mode;
    uart_printf(&format!("USB: FIFO Mode {}.\n", fifo_mode as u32));

    hw_write(GRSTCTL, GRSTCTL_CORESOFTRESET);
    while (hw_read(GRSTCTL) & GRSTCTL_CORESOFTRESET) == GRSTCTL_CORESOFTRESET {}
    while (hw_read(GRSTCTL) & GRSTCTL_AHBIDLE) != GRSTCTL_AHBIDLE {}
    udelay(USB_RESETWAITFINISH_DELAYUS);

    let hwcfg2 = hw_read(GHWCFG2);
    let mut num_eps = ((hwcfg2 >> GHWCFG2_NUM_ENDPOINTS_SHIFT) & GHWCFG2_NUM_ENDPOINTS_MASK)
        as usize;
    uart_printf(&format!("USB: {} endpoints.\n", num_eps));
    if num_eps > USB_NUM_ENDPOINTS {
        num_eps = USB_NUM_ENDPOINTS;
    }
    lock_driver().num_endpoints = num_eps;

    let cfg = active_platform_config();
    hw_write(
        GAHBCFG,
        GAHBCFG_DMAEN | GAHBCFG_BSTLEN_INCR8 | GAHBCFG_MASKINT,
    );
    hw_write(
        GUSBCFG,
        GUSBCFG_PHYIF16BIT
            | GUSBCFG_SRPENABLE
            | GUSBCFG_HNPENABLE
            | ((cfg.turnaround & GUSBCFG_TURNAROUND_MASK) << GUSBCFG_TURNAROUND_SHIFT),
    );
    hw_write(DCFG, DCFG_HISPEED | DCFG_NZSTSOUTHSHK);
    if fifo_mode == USBFIFOMode::FIFOShared {
        usb_set_epmis(1);
    }

    hw_write(GINTMSK, GINTMSK_NONE);
    hw_write(DIEPMSK, USB_EPINT_NONE);
    hw_write(DOEPMSK, USB_EPINT_NONE);
    hw_write(DAINT, DAINT_ALL);
    hw_write(DAINTMSK, DAINTMSK_NONE);

    for i in 0..USB_NUM_ENDPOINTS {
        ep_write(
            true,
            i,
            EP_FIELD_INTERRUPT,
            USB_EPINT_INEPNakEff
                | USB_EPINT_INTknEPMis
                | USB_EPINT_INTknTXFEmp
                | USB_EPINT_TimeOUT
                | USB_EPINT_AHBErr
                | USB_EPINT_EPDisbld
                | USB_EPINT_XferCompl,
        );
        ep_write(
            false,
            i,
            EP_FIELD_INTERRUPT,
            USB_EPINT_OUTTknEPDis
                | USB_EPINT_SetUp
                | USB_EPINT_AHBErr
                | USB_EPINT_EPDisbld
                | USB_EPINT_XferCompl,
        );
    }

    hw_write(DCTL, hw_read(DCTL) & !DCTL_SFTDISCONNECT);
    udelay(USB_SFTCONNECT_DELAYUS);
    hw_write(GOTGCTL, hw_read(GOTGCTL) | GOTGCTL_SESSIONREQUEST);
    hw_write(GINTMSK, GINTMSK_RESET | GINTMSK_ENUMDONE);

    change_state(USBState::USBPowered);
    interrupt_enable(cfg.interrupt);

    uart_printf("USB: EP Directions\n");
    let mut guah = hw_read(GHWCFG1);
    for i in 0..USB_NUM_ENDPOINTS {
        let dir = 2u32.wrapping_sub(guah & 0x3);
        guah >>= 2;
        match dir {
            1 => uart_printf(&format!("{}: IN\n", i)),
            0 => uart_printf(&format!("{}: OUT\n", i)),
            2 => uart_printf(&format!("{}: BI\n", i)),
            _ => {}
        }
    }
    0
}

/// Port of `usb_shutdown`.
pub fn usb_shutdown() -> i32 {
    let cfg = active_platform_config();
    if cfg.has_edram_clockgate {
        // USB_PHY_1G power sequencing.
        power_ctrl(POWER_USB, true);
    }
    clock_gate_switch(cfg.otg_clock_gate, true);
    clock_gate_switch(cfg.phy_clock_gate, true);

    hw_write(PCGCCTL, hw_read(PCGCCTL) | PCGCCTL_OFF);
    usb_phy_shutdown();
    hw_write(DCTL, hw_read(DCTL) | DCTL_SFTDISCONNECT);

    clock_gate_switch(cfg.otg_clock_gate, false);
    clock_gate_switch(cfg.phy_clock_gate, false);
    if cfg.has_edram_clockgate {
        power_ctrl(POWER_USB, false);
    }

    release_configurations();
    release_string_descriptors();
    0
}

/// The USB interrupt service routine entry point (port of `usbIRQHandler`).
pub fn usb_irq_handler(_token: u32) {
    let status = hw_read(GINTSTS) & hw_read(GINTMSK);
    if status == 0 {
        return;
    }

    if (status & GINTMSK_OTG) == GINTMSK_OTG {
        let gotg = hw_read(GOTGINT);
        if (gotg & GOTGINT_SESENDDET) != 0 {
            usb_disable_all_endpoints();
            usb_start();
        }
        hw_write(GOTGINT, gotg);
        hw_write(GINTSTS, GINTMSK_OTG);
    }

    if active_platform_config().usb_phy_suspend_check
        && (status & GINTMSK_SUSPEND) != 0
        && !hal::with(|h| h.phy_suspended())
    {
        usb_start();
    }

    if (status & GINTMSK_RESET) == GINTMSK_RESET {
        hw_write(GINTSTS, GINTMSK_RESET);
        uart_printf("USB: reset detected\r\n");
        change_state(USBState::USBPowered);
        reset_usb();
    }

    if ((status & GINTMSK_INEP) == GINTMSK_INEP) || ((status & GINTMSK_OEP) == GINTMSK_OEP) {
        {
            let mut d = lock_driver();
            for endpoint in 0..USB_NUM_ENDPOINTS {
                d.in_interrupt_status[endpoint] =
                    ep_read(true, endpoint, EP_FIELD_INTERRUPT);
                d.out_interrupt_status[endpoint] =
                    ep_read(false, endpoint, EP_FIELD_INTERRUPT);
            }
        }

        if is_setup_phase_done() {
            let setup = copy_setup_packet();
            handle_setup_packet(setup);
            let recv_ptr = {
                let mut d = lock_driver();
                if d.control_recv_buffer.len() < 8 {
                    d.control_recv_buffer.resize(CONTROL_RECV_BUFFER_LEN, 0);
                }
                d.control_recv_buffer.as_mut_ptr()
            };
            usb_receive_control(recv_ptr, core::mem::size_of::<USBSetupPacket>() as i32);
        }
        call_endpoint_handlers();
    }

    if (status & GINTMSK_ENUMDONE) != 0 {
        hw_write(GINTSTS, GINTMSK_ENUMDONE);
        change_state(USBState::USBEnumerated);
    }
    if (status & GINTMSK_SOF) == GINTMSK_SOF {
        hw_write(GINTSTS, GINTMSK_SOF);
    }
    if (status & GINTMSK_SUSPEND) == GINTMSK_SUSPEND {
        hw_write(GINTSTS, GINTMSK_SUSPEND);
    }
    if (status & GINTMSK_EPMIS) != 0 {
        hw_write(GINTSTS, GINTMSK_EPMIS);
        usb_global_set_in_nak();
        usb_cancel_in_endpoints();
        usb_global_clear_in_nak();

        let t1 = hw_read(DTKNQR1);
        let t2 = hw_read(DTKNQR2);
        let t3 = hw_read(DTKNQR3);
        let t4 = hw_read(DTKNQR4);
        let tkndepth =
            ((hw_read(GHWCFG2) >> GHWCFG2_TKNDEPTH_SHIFT) & GHWCFG2_TKNDEPTH_MASK) as i32;
        let mut numtokens = (t1 & 0xF) as i32;
        if tkndepth < numtokens {
            numtokens = tkndepth;
        }
        uart_printf(&format!("USB: Requeing {} requests.\n", numtokens));

        let mut done_eps = 0u32;
        for i in 0..numtokens {
            let ep = if i < 6 {
                get_bits(t1, 8 + (i as u32 * 4), 4) as usize
            } else if i < 14 {
                get_bits(t2, ((i - 6) as u32) * 4, 4) as usize
            } else if i < 21 {
                get_bits(t3, ((i - 14) as u32) * 4, 4) as usize
            } else if i < 30 {
                get_bits(t4, ((i - 21) as u32) * 4, 4) as usize
            } else {
                break;
            };
            if ep >= USB_NUM_ENDPOINTS {
                continue;
            }
            if (done_eps & (1 << ep)) != 0 {
                break;
            }
            uart_printf(&format!("USB: Requeing {}: 0x{:08x}.\n", ep, ep as u32));
            continue_message_queue(ep);
            done_eps |= 1 << ep;
        }

        for i in 0..USB_NUM_ENDPOINTS {
            if (done_eps & (1 << i)) != 0 {
                continue;
            }
            let is_in = {
                let d = lock_driver();
                d.message_queue[i]
                    .front()
                    .map(|q| q.dir == USBDirection::USBIn)
                    .unwrap_or(false)
            };
            if !is_in {
                continue;
            }
            uart_printf(&format!("USB: Requing unrequested ep {}\n", i));
            continue_message_queue(i);
        }
    }
}

