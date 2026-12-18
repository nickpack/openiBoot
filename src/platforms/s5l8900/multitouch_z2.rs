//! Port of `plat-s5l8900/multitouch-z2.c` (Zephyr 2 touch controller).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::gpio::{
    gpio_interrupt_enable, gpio_pin_output, gpio_register_interrupt,
};
use super::multitouch_z1::{FingerData, MTFrameHeader, MTSPISetting};
use super::platform::*;
use super::timer::udelay;
use crate::platforms::types::SPIWordSize;
use crate::util;

pub const MT_NORMAL_SPEED: MTSPISetting = MTSPISetting { speed: 83000, tx_delay: 5000, rx_delay: 10000 };
pub const MT_FAST_SPEED: MTSPISetting = MTSPISetting { speed: 4500000, tx_delay: 0, rx_delay: 10000 };

#[inline]
fn mt_power_gpio() -> u32 { mt_gpio_power() }
#[inline]
fn mt_atn_gpio() -> u32 { mt_atn_interrupt() }
#[inline]
fn mt_spi_port() -> i32 { mt_spi() }
#[inline]
fn mt_spi_cs_pin() -> u32 { mt_spi_cs() }

const PACKET_BUF_SIZE: usize = 0x400;
static mut OUTPUT_PACKET: [u8; PACKET_BUF_SIZE] = [0; PACKET_BUF_SIZE];
static mut INPUT_PACKET: [u8; PACKET_BUF_SIZE] = [0; PACKET_BUF_SIZE];
static mut GET_INFO_PACKET: [u8; PACKET_BUF_SIZE] = [0; PACKET_BUF_SIZE];
static mut GET_RESULT_PACKET: [u8; PACKET_BUF_SIZE] = [0; PACKET_BUF_SIZE];

pub static mut GOT_ATN: i32 = 0;
pub static mut MULTITOUCH_ON: i32 = 0;
static mut INTERFACE_VERSION: i32 = 0;
static mut MAX_PACKET_SIZE: i32 = 0;
static mut FAMILY_ID: i32 = 0;
static mut FLIP_NOP: i32 = 0;
static mut SENSOR_WIDTH: i32 = 0;
static mut SENSOR_HEIGHT: i32 = 0;
static mut SENSOR_COLUMNS: i32 = 0;
static mut SENSOR_ROWS: i32 = 0;
static mut BCD_VERSION: i32 = 0;
static mut ENDIANNESS: i32 = 0;
static mut SENSOR_REGION_DESCRIPTOR: Vec<u8> = Vec::new();
static mut SENSOR_REGION_DESCRIPTOR_LEN: i32 = 0;
static mut SENSOR_REGION_PARAM: Vec<u8> = Vec::new();
static mut SENSOR_REGION_PARAM_LEN: i32 = 0;
static mut CUR_NOP: i32 = 1;
static mut FINGER_DATA: *mut FingerData = core::ptr::null_mut();

unsafe fn packet_buf<'a>(ptr: *mut [u8; PACKET_BUF_SIZE]) -> &'a mut [u8] {
    core::slice::from_raw_parts_mut(ptr as *mut u8, PACKET_BUF_SIZE)
}

pub fn multitouch_on() {
    if unsafe { MULTITOUCH_ON } == 0 {
        util::buffer_printf("multitouch: powering on\r\n");
        gpio_pin_output(mt_power_gpio() as i32, 0);
        udelay(200000);
        gpio_pin_output(mt_power_gpio() as i32, 1);
        udelay(15000);
        unsafe {
            MULTITOUCH_ON = 1;
            FINGER_DATA = core::ptr::null_mut();
        }
    }
}

fn perform_hbpp_atn_ack() -> u16 {
    let start = super::timer::timer_get_system_microtime();
    let mut guard = 0;
    loop {
        crate::arch_arm::arm::enter_critical_section();
        if unsafe { GOT_ATN } > 0 {
            unsafe { GOT_ATN -= 1; }
            crate::arch_arm::arm::leave_critical_section();
            break;
        }
        crate::arch_arm::arm::leave_critical_section();
        guard += 1;
        if super::timer::has_elapsed(start, 1000) != 0 || (cfg!(not(target_arch = "arm")) && guard > 64) {
            return 0xFFFF;
        }
    }
    let tx = [0x1Au8, 0xA1];
    let mut rx = [0u8; 2];
    mt_spi_txrx(&MT_NORMAL_SPEED, &tx, &mut rx);
    ((rx[0] as u16) << 8) | rx[1] as u16
}

fn perform_hbpp_long_atn_ack() -> u32 {
    let mut guard = 0;
    while unsafe { GOT_ATN == 0 } {
        if cfg!(not(target_arch = "arm")) {
            guard += 1;
            if guard > 64 { return 0xFFFF_FFFF; }
        }
    }
    unsafe { GOT_ATN -= 1; }
    let tx = [0x1Au8, 0xA1, 0x18, 0xE1, 0x18, 0xE1, 0x18, 0xE1];
    let mut rx = [0u8; 8];
    mt_spi_txrx(&MT_NORMAL_SPEED, &tx, &mut rx);
    ((rx[2] as u32) << 8) | rx[3] as u32 | ((rx[4] as u32) << 24) | ((rx[5] as u32) << 16)
}

fn make_bootloader_data_packet(
    output: &mut [u8],
    dest: u32,
    data: &[u8],
    data_len: usize,
    cksum_out: Option<&mut i32>,
) -> i32 {
    output[0] = 0x30;
    output[1] = 0x01;
    output[2] = (((data_len >> 2) >> 10) & 0xFF) as u8;
    output[3] = ((data_len >> 2) & 0xFF) as u8;
    output[4] = ((dest >> 8) & 0xFF) as u8;
    output[5] = (dest & 0xFF) as u8;
    output[6] = ((dest >> 24) & 0xFF) as u8;
    output[7] = ((dest >> 16) & 0xFF) as u8;
    let mut checksum = 0u32;
    for b in &output[2..8] { checksum += *b as u32; }
    output[8] = ((checksum >> 8) & 0xFF) as u8;
    output[9] = (checksum & 0xFF) as u8;
    let mut i = 0usize;
    while i < data_len {
        let d = |k: usize| if i + k < data.len() && i + k < data_len { data[i + k] } else { 0 };
        output[10 + i] = d(1);
        output[11 + i] = d(0);
        output[12 + i] = d(3);
        output[13 + i] = d(2);
        i += 4;
    }
    let mut checksum = 0u32;
    for b in &output[10..10 + data_len] { checksum += *b as u32; }
    output[10 + data_len] = ((checksum >> 8) & 0xFF) as u8;
    output[11 + data_len] = (checksum & 0xFF) as u8;
    output[12 + data_len] = ((checksum >> 24) & 0xFF) as u8;
    output[13 + data_len] = ((checksum >> 16) & 0xFF) as u8;
    if let Some(c) = cksum_out { *c = checksum as i32; }
    data_len as i32
}

fn load_constructed_firmware(firmware: &[u8]) -> bool {
    for _ in 0..5 {
        util::buffer_printf("multitouch: uploading data packet\r\n");
        unsafe { GOT_ATN = 0; }
        let _ = mt_spi_tx(&MT_FAST_SPEED, firmware);
        if perform_hbpp_atn_ack() == 0x4BC1 { return true; }
    }
    false
}

fn load_cal_data(firmware: &[u8], base_address: u32, message: &str) -> bool {
    let mut address = base_address;
    let mut offset = 0usize;
    let mut rem = ((firmware.len() + 3) & !3) as i32;
    while rem > 0 {
        let to_upload = rem.min(0x3F0);
        let to_upload_len = to_upload as usize;
        let data = if offset < firmware.len() { &firmware[offset..] } else { &[] };
        unsafe {
            let packet = packet_buf(core::ptr::addr_of_mut!(OUTPUT_PACKET));
            packet[0] = 0x18;
            packet[1] = 0xE1;
            make_bootloader_data_packet(&mut packet[2..], address, data, to_upload_len, None);
            let mut ok = false;
            for _ in 0..5 {
                util::buffer_printf(message);
                GOT_ATN = 0;
                let _ = mt_spi_tx(&MT_FAST_SPEED, &packet[..to_upload_len + 0x10]);
                if perform_hbpp_atn_ack() == 0x4BC1 { ok = true; break; }
            }
            if !ok { return false; }
        }
        address = address.wrapping_add(to_upload as u32);
        offset += to_upload_len;
        rem -= to_upload;
    }
    true
}

fn load_prox_cal(firmware: &[u8]) -> bool {
    load_cal_data(firmware, 0x400180, "multitouch: uploading prox calibration data packet\r\n")
}

fn load_cal(firmware: &[u8]) -> bool {
    load_cal_data(firmware, 0x400200, "multitouch: uploading calibration data packet\r\n")
}

fn read_register(address: u32) -> u32 {
    let mut tx = [0u8; 8];
    let mut rx = [0u8; 8];
    tx[0] = 0x1C;
    tx[1] = 0x73;
    tx[2] = ((address >> 8) & 0xFF) as u8;
    tx[3] = (address & 0xFF) as u8;
    tx[4] = ((address >> 24) & 0xFF) as u8;
    tx[5] = ((address >> 16) & 0xFF) as u8;
    let mut checksum = 0u32;
    for b in &tx[2..6] { checksum += *b as u32; }
    tx[6] = ((checksum >> 8) & 0xFF) as u8;
    tx[7] = (checksum & 0xFF) as u8;
    unsafe { GOT_ATN = 0; }
    mt_spi_txrx(&MT_NORMAL_SPEED, &tx, &mut rx);
    perform_hbpp_long_atn_ack()
}

fn write_register(address: u32, value: u32, mask: u32) -> bool {
    let mut tx = [0u8; 16];
    let mut rx = [0u8; 16];
    tx[0] = 0x1E;
    tx[1] = 0x33;
    tx[2] = ((address >> 8) & 0xFF) as u8;
    tx[3] = (address & 0xFF) as u8;
    tx[4] = ((address >> 24) & 0xFF) as u8;
    tx[5] = ((address >> 16) & 0xFF) as u8;
    tx[6] = ((mask >> 8) & 0xFF) as u8;
    tx[7] = (mask & 0xFF) as u8;
    tx[8] = ((mask >> 24) & 0xFF) as u8;
    tx[9] = ((mask >> 16) & 0xFF) as u8;
    tx[10] = ((value >> 8) & 0xFF) as u8;
    tx[11] = (value & 0xFF) as u8;
    tx[12] = ((value >> 24) & 0xFF) as u8;
    tx[13] = ((value >> 16) & 0xFF) as u8;
    let mut checksum = 0u32;
    for b in &tx[2..14] { checksum += *b as u32; }
    tx[14] = ((checksum >> 8) & 0xFF) as u8;
    tx[15] = (checksum & 0xFF) as u8;
    unsafe { GOT_ATN = 0; }
    mt_spi_txrx(&MT_NORMAL_SPEED, &tx, &mut rx);
    perform_hbpp_atn_ack() == 0x4AD1
}

fn calibrate() -> bool {
    let z2_version = read_register(0x1000_8FFC);
    util::buffer_printf(&format!("multitouch: detected Zephyr2 version 0x{:0X}\r\n", z2_version));
    if z2_version != 0x5A020028 {
        if !write_register(0x1000_1C04, 0x16E4, 0x1FFF) {
            util::buffer_printf("multitouch: error writing to register 0x10001C04\r\n");
            return false;
        }
        if !write_register(0x1000_1C08, 0x840000, 0xFF0000) {
            util::buffer_printf("multitouch: error writing to register 0x10001C08\r\n");
            return false;
        }
        if !write_register(0x1000_300C, 0x05, 0x85) {
            util::buffer_printf("multitouch: error writing to register 0x1000300C\r\n");
            return false;
        }
        if !write_register(0x1000_304C, 0x20, 0xFFFF_FFFF) {
            util::buffer_printf("multitouch: error writing to register 0x1000304C\r\n");
            return false;
        }
        util::buffer_printf("multitouch: initialized registers\r\n");
    }
    let tx = [0x1Fu8, 0x01];
    let mut rx = [0u8; 2];
    util::buffer_printf("multitouch: requesting calibration...\r\n");
    unsafe { GOT_ATN = 0; }
    mt_spi_txrx(&MT_NORMAL_SPEED, &tx, &mut rx);
    udelay(65000);
    util::buffer_printf(&format!("multitouch: calibration complete with 0x{:x}\r\n", perform_hbpp_atn_ack()));
    true
}

fn send_execute_packet() {
    let mut tx = [0u8; 12];
    tx[0] = 0x1D;
    tx[1] = 0x53;
    tx[2] = 0x18;
    tx[3] = 0x00;
    tx[4] = 0x10;
    tx[5] = 0x00;
    tx[6] = 0x00;
    tx[7] = 0x01;
    tx[8] = 0x00;
    tx[9] = 0x00;
    let mut checksum = 0u32;
    for b in &tx[2..10] { checksum += *b as u32; }
    tx[10] = ((checksum >> 8) & 0xFF) as u8;
    tx[11] = (checksum & 0xFF) as u8;
    let mut rx = [0u8; 12];
    mt_spi_txrx(&MT_NORMAL_SPEED, &tx, &mut rx);
    util::buffer_printf("multitouch: execute packet sent\r\n");
}

fn determine_interface_version() -> bool {
    let mut tx = [0u8; 16];
    let mut rx = [0u8; 16];
    tx[0] = 0xE2;
    let mut checksum = 0u32;
    for b in &tx[..14] { checksum += *b as u32; }
    tx[14] = (checksum & 0xFF) as u8;
    tx[15] = ((checksum >> 8) & 0xFF) as u8;
    mt_spi_txrx(&MT_NORMAL_SPEED, &tx, &mut rx);
    for _ in 0..4 {
        mt_spi_txrx(&MT_NORMAL_SPEED, &tx, &mut rx);
        if rx[0] == 0xE2 {
            let mut sum = 0u32;
            for b in &rx[..14] { sum += *b as u32; }
            if (rx[14] as u32 | ((rx[15] as u32) << 8)) == sum {
                let interface_version = rx[2] as i32;
                let max_packet_size = ((rx[4] as i32) << 8) | rx[3] as i32;
                unsafe {
                    INTERFACE_VERSION = interface_version;
                    MAX_PACKET_SIZE = max_packet_size;
                }
                util::buffer_printf(&format!(
                    "multitouch: interface version {}, max packet size: {}\r\n",
                    interface_version, max_packet_size
                ));
                return true;
            }
        }
        unsafe {
            INTERFACE_VERSION = 0;
            MAX_PACKET_SIZE = 1000;
        }
        udelay(3000);
    }
    util::buffer_printf("multitouch: failed getting interface version!\r\n");
    false
}

fn get_report_info(id: i32, err: &mut u8, len: &mut u16) -> bool {
    for _ in 0..4 {
        let mut tx = [0u8; 16];
        let mut rx = [0u8; 16];
        tx[0] = 0xE3;
        tx[1] = id as u8;
        let mut checksum = 0u32;
        for b in &tx[..14] { checksum += *b as u32; }
        tx[14] = (checksum & 0xFF) as u8;
        tx[15] = ((checksum >> 8) & 0xFF) as u8;
        mt_spi_txrx(&MT_NORMAL_SPEED, &tx, &mut rx);
        udelay(25);
        mt_spi_txrx(&MT_NORMAL_SPEED, &tx, &mut rx);
        if rx[0] != 0xE3 { continue; }
        let mut sum = 0u32;
        for b in &rx[..14] { sum += *b as u32; }
        if (rx[14] as u32 | ((rx[15] as u32) << 8)) != sum { continue; }
        *err = rx[2];
        *len = ((rx[4] as u16) << 8) | rx[3] as u16;
        return true;
    }
    false
}

fn short_control_read(id: i32, buffer: &mut [u8], size: i32) -> bool {
    let size = size.max(0) as usize;
    if size > buffer.len() || 3 + size > PACKET_BUF_SIZE {
        return false;
    }
    let info = unsafe { packet_buf(core::ptr::addr_of_mut!(GET_INFO_PACKET)) };
    let inp = unsafe { packet_buf(core::ptr::addr_of_mut!(INPUT_PACKET)) };
    info[..0x200].fill(0);
    info[0] = 0xE6;
    info[1] = id as u8;
    info[2] = 0;
    info[3] = (size & 0xFF) as u8;
    info[4] = ((size >> 8) & 0xFF) as u8;
    let mut checksum = 0u32;
    for b in &info[..5] { checksum += *b as u32; }
    info[14] = (checksum & 0xFF) as u8;
    info[15] = ((checksum >> 8) & 0xFF) as u8;
    mt_spi_txrx(&MT_NORMAL_SPEED, &info[..16], &mut inp[..16]);
    udelay(25);
    info[2] = 1;
    mt_spi_txrx(&MT_NORMAL_SPEED, &info[..16], &mut inp[..16]);
    let mut sum = 0u32;
    for b in &inp[..14] { sum += *b as u32; }
    if (inp[14] as u32 | ((inp[15] as u32) << 8)) != sum { return false; }
    buffer[..size].copy_from_slice(&inp[3..3 + size]);
    true
}

fn long_control_read(id: i32, buffer: &mut [u8], size: i32) -> bool {
    let size = size.max(0) as usize;
    if size > buffer.len() || size + 5 > PACKET_BUF_SIZE || 3 + size + 2 > PACKET_BUF_SIZE {
        return false;
    }
    let info = unsafe { packet_buf(core::ptr::addr_of_mut!(GET_INFO_PACKET)) };
    let inp = unsafe { packet_buf(core::ptr::addr_of_mut!(INPUT_PACKET)) };
    info[..0x200].fill(0);
    info[0] = 0xE7;
    info[1] = id as u8;
    info[2] = 0;
    info[3] = (size & 0xFF) as u8;
    info[4] = ((size >> 8) & 0xFF) as u8;
    let mut checksum = 0u32;
    for b in &info[..5] { checksum += *b as u32; }
    info[14] = (checksum & 0xFF) as u8;
    info[15] = ((checksum >> 8) & 0xFF) as u8;
    mt_spi_txrx(&MT_NORMAL_SPEED, &info[..16], &mut inp[..16]);
    udelay(25);
    info[2] = 1;
    info[14] = 0;
    info[15] = 0;
    info[3 + size] = (checksum & 0xFF) as u8;
    info[3 + size + 1] = ((checksum >> 8) & 0xFF) as u8;
    mt_spi_txrx(&MT_NORMAL_SPEED, &info[..size + 5], &mut inp[..size + 5]);
    let mut sum = 0u32;
    for b in &inp[..size + 3] { sum += *b as u32; }
    if (inp[3 + size] as u32 | ((inp[3 + size + 1] as u32) << 8)) != sum { return false; }
    buffer[..size].copy_from_slice(&inp[3..3 + size]);
    true
}

fn get_report(id: i32, buffer: &mut [u8], out_len: &mut i32) -> bool {
    let mut err = 0u8;
    let mut len = 0u16;
    if !get_report_info(id, &mut err, &mut len) {
        return false;
    }
    if err != 0 {
        return false;
    }
    *out_len = len as i32;
    for _ in 0..4 {
        if len < 12 {
            if short_control_read(id, buffer, len as i32) { return true; }
        } else if long_control_read(id, buffer, len as i32) {
            return true;
        }
    }
    false
}

fn multitouch_atn(_token: u32) {
    unsafe { GOT_ATN += 1; }
}

fn new_packet(data: *const u8, len: usize) {
    if data.is_null() || len < core::mem::size_of::<MTFrameHeader>() {
        return;
    }
    unsafe {
        let header = core::ptr::read_unaligned(data as *const MTFrameHeader);
        if header.type_ != 0x44 && header.type_ != 0x43 {
            util::buffer_printf(&format!("multitouch: unknown frame type 0x{:x}\r\n", header.type_));
        }
        let header_len = header.header_len as usize;
        if header_len < 12 {
            util::buffer_printf("multitouch: no finger data in frame\r\n");
        }
        let mut finger = header_len;
        for _ in 0..header.num_fingers {
            finger = finger.wrapping_add(header.finger_data_len as usize);
        }
        let _ = finger;
        FINGER_DATA = if header_len <= len {
            data.add(header_len) as *mut FingerData
        } else {
            core::ptr::null_mut()
        };
    }
}

fn read_frame_length(len: &mut i32) -> bool {
    let mut tx = [0u8; 16];
    let mut rx = [0u8; 16];
    tx[0] = if unsafe { FLIP_NOP } != 0 { 0xEB } else { 0xEA };
    tx[1] = unsafe { CUR_NOP } as u8;
    tx[2] = 0;
    let mut checksum = 0u32;
    for b in &tx[..14] { checksum += *b as u32; }
    tx[14] = (checksum & 0xFF) as u8;
    tx[15] = ((checksum >> 8) & 0xFF) as u8;
    mt_spi_txrx(&MT_NORMAL_SPEED, &tx, &mut rx);
    let mut checksum = 0u32;
    for b in &rx[..14] { checksum += *b as u32; }
    if (rx[14] as u32 | ((rx[15] as u32) << 8)) != checksum {
        udelay(1000);
        return false;
    }
    *len = (rx[1] as i32) | ((rx[2] as i32) << 8);
    true
}

fn read_result_data(len: i32) -> bool {
    let len = len.min(0x200);
    if len < 2 {
        return false;
    }
    let n = len as usize;
    let tx = unsafe { packet_buf(core::ptr::addr_of_mut!(GET_RESULT_PACKET)) };
    let rx = unsafe { packet_buf(core::ptr::addr_of_mut!(INPUT_PACKET)) };
    tx[..0x200].fill(0);
    tx[0] = if unsafe { FLIP_NOP } != 0 { 0xEB } else { 0xEA };
    tx[1] = unsafe { CUR_NOP } as u8;
    tx[2] = 1;
    let mut checksum = 0u32;
    for b in &tx[..14] { checksum += *b as u32; }
    tx[n - 2] = (checksum & 0xFF) as u8;
    tx[n - 1] = ((checksum >> 8) & 0xFF) as u8;
    mt_spi_txrx(&MT_NORMAL_SPEED, &tx[..n], &mut rx[..n]);
    if rx[0] != 0xEA && !(unsafe { FLIP_NOP } != 0 && rx[0] == 0xEB) {
        util::buffer_printf(&format!("multitouch: frame header wrong: got 0x{:02X}\r\n", rx[0]));
        udelay(1000);
        return false;
    }
    let mut checksum = 0u32;
    for b in &rx[..5] { checksum += *b as u32; }
    if (checksum & 0xFF) != 0 {
        util::buffer_printf(&format!(
            "multitouch: LSB of first five bytes of frame not zero: got 0x{:02X}\r\n",
            checksum
        ));
        udelay(1000);
        return false;
    }
    let packet_len = (rx[2] as i32) | ((rx[3] as i32) << 8);
    if packet_len <= 2 {
        return true;
    }
    let mut checksum = 0u32;
    let end = 5usize.saturating_add(packet_len as usize).saturating_sub(2);
    let safe_end = end.min(PACKET_BUF_SIZE);
    for b in &rx[5..safe_end] { checksum += *b as u32; }
    let packet_checksum = (rx[n - 2] as u32) | ((rx[n - 1] as u32) << 8);
    if packet_checksum != checksum {
        util::buffer_printf(&format!(
            "multitouch: packet checksum wrong 0x{:02X} instead of 0x{:02X}\r\n",
            checksum, packet_checksum
        ));
        udelay(1000);
        return false;
    }
    if end <= PACKET_BUF_SIZE {
        new_packet(unsafe { rx.as_ptr().add(5) }, (packet_len - 2) as usize);
    }
    true
}

fn read_frame() -> i32 {
    let mut ret = 0i32;
    let mut len = 0i32;
    if !read_frame_length(&mut len) {
        util::buffer_printf("multitouch: error getting frame length\r\n");
        len = 0;
        ret = -1;
    }
    if len > 0 {
        if !read_result_data(len + 5) {
            util::buffer_printf("multitouch: error getting frame data\r\n");
            udelay(1000);
        }
        ret = 1;
    }
    unsafe {
        if FLIP_NOP != 0 {
            CUR_NOP = if CUR_NOP == 1 { 2 } else { 1 };
        }
    }
    ret
}

pub fn multitouch_setup(constructed_firmware: &[u8]) -> i32 {
    let prox_cal = if !crate::platforms::device_is_ipod_touch_1g() {
        match crate::syscfg::syscfg_get_entry(crate::syscfg::SCFG_PXCL) {
            Some(v) => Some(v),
            None => {
                util::buffer_printf("multitouch: could not find proximity calibration data\r\n");
                return -1;
            }
        }
    } else {
        None
    };
    let cal = match crate::syscfg::syscfg_get_entry(crate::syscfg::SCFG_MTCL) {
        Some(v) => v,
        None => {
            util::buffer_printf("multitouch: could not find calibration data\r\n");
            return -1;
        }
    };

    gpio_register_interrupt(mt_atn_gpio(), 0, 0, 0, multitouch_atn, 0);
    gpio_interrupt_enable(mt_atn_gpio());
    multitouch_on();

    let mut loaded = false;
    for _ in 0..4 {
        gpio_pin_output(0x606, 0);
        udelay(200000);
        gpio_pin_output(0x606, 1);
        udelay(15000);
        let mut guard = 0;
        while perform_hbpp_atn_ack() != 0xFFFF {
            if cfg!(not(target_arch = "arm")) {
                guard += 1;
                if guard > 64 { break; }
            }
        }
        if load_constructed_firmware(constructed_firmware) {
            loaded = true;
            break;
        }
    }
    if !loaded {
        util::buffer_printf("multitouch: could not load preconstructed firmware\r\n");
        return -1;
    }
    util::buffer_printf(&format!(
        "multitouch: loaded {} byte preconstructed firmware\r\n",
        constructed_firmware.len()
    ));

    if let Some(prox_cal) = prox_cal {
        if !load_prox_cal(&prox_cal) {
            util::buffer_printf("multitouch: could not load proximity calibration data\r\n");
            return -1;
        }
        util::buffer_printf(&format!(
            "multitouch: loaded {} byte proximity calibration data\r\n",
            prox_cal.len()
        ));
    }

    if !load_cal(&cal) {
        util::buffer_printf("multitouch: could not load calibration data\r\n");
        return -1;
    }
    util::buffer_printf(&format!(
        "multitouch: loaded {} byte calibration data\r\n",
        cal.len()
    ));

    if !calibrate() {
        return -1;
    }

    send_execute_packet();
    udelay(1000);
    util::buffer_printf("multitouch: Determining interface version...\r\n");
    if !determine_interface_version() {
        return -1;
    }

    let max_packet_size = unsafe { MAX_PACKET_SIZE.max(1) as usize };
    let mut report_buffer = vec![0u8; max_packet_size];
    let mut report_len = 0i32;

    if !get_report(MT_INFO_FAMILYID as i32, &mut report_buffer, &mut report_len) {
        util::buffer_printf("multitouch: failed getting family id!\r\n");
        return -1;
    }
    unsafe { FAMILY_ID = report_buffer[0] as i32; }

    if !get_report(MT_INFO_SENSORINFO as i32, &mut report_buffer, &mut report_len) {
        util::buffer_printf("multitouch: failed getting sensor info!\r\n");
        return -1;
    }
    unsafe {
        SENSOR_COLUMNS = report_buffer[2] as i32;
        SENSOR_ROWS = report_buffer[1] as i32;
        BCD_VERSION = ((report_buffer[3] as i32) << 8) | report_buffer[4] as i32;
        ENDIANNESS = report_buffer[0] as i32;
    }

    if !get_report(MT_INFO_SENSORREGIONDESC as i32, &mut report_buffer, &mut report_len) {
        util::buffer_printf("multitouch: failed getting sensor region descriptor!\r\n");
        return -1;
    }
    unsafe {
        SENSOR_REGION_DESCRIPTOR_LEN = report_len;
        let copy_len = (report_len.max(0) as usize).min(report_buffer.len());
        SENSOR_REGION_DESCRIPTOR = report_buffer[..copy_len].to_vec();
    }

    if !get_report(MT_INFO_SENSORREGIONPARAM as i32, &mut report_buffer, &mut report_len) {
        util::buffer_printf("multitouch: failed getting sensor region param!\r\n");
        return -1;
    }
    unsafe {
        SENSOR_REGION_PARAM_LEN = report_len;
        let copy_len = (report_len.max(0) as usize).min(report_buffer.len());
        SENSOR_REGION_PARAM = report_buffer[..copy_len].to_vec();
    }

    if !get_report(MT_INFO_SENSORDIM as i32, &mut report_buffer, &mut report_len) {
        util::buffer_printf("multitouch: failed getting sensor surface dimensions!\r\n");
        return -1;
    }
    if report_buffer.len() >= 8 {
        let w = u32::from_le_bytes(report_buffer[0..4].try_into().unwrap()) as i32;
        let h = u32::from_le_bytes(report_buffer[4..8].try_into().unwrap()) as i32;
        unsafe {
            SENSOR_WIDTH = (9000 - w) * 84 / 73;
            SENSOR_HEIGHT = (13850 - h) * 84 / 73;
        }
    }

    util::buffer_printf(&format!("Family ID                : 0x{:x}\r\n", unsafe { FAMILY_ID }));
    util::buffer_printf(&format!("Sensor rows              : 0x{:x}\r\n", unsafe { SENSOR_ROWS }));
    util::buffer_printf(&format!("Sensor columns           : 0x{:x}\r\n", unsafe { SENSOR_COLUMNS }));
    util::buffer_printf(&format!("Sensor width             : 0x{:x}\r\n", unsafe { SENSOR_WIDTH }));
    util::buffer_printf(&format!("Sensor height            : 0x{:x}\r\n", unsafe { SENSOR_HEIGHT }));
    util::buffer_printf(&format!("BCD Version              : 0x{:x}\r\n", unsafe { BCD_VERSION }));
    util::buffer_printf(&format!("Endianness               : 0x{:x}\r\n", unsafe { ENDIANNESS }));
    util::buffer_printf("Sensor region descriptor :");
    unsafe {
        for i in 0..SENSOR_REGION_DESCRIPTOR_LEN {
            util::buffer_printf(&format!(" {:02x}", SENSOR_REGION_DESCRIPTOR[i as usize]));
        }
    }
    util::buffer_printf("\r\n");
    util::buffer_printf("Sensor region param      :");
    unsafe {
        for i in 0..SENSOR_REGION_PARAM_LEN {
            util::buffer_printf(&format!(" {:02x}", SENSOR_REGION_PARAM[i as usize]));
        }
    }
    util::buffer_printf("\r\n");

    unsafe {
        FLIP_NOP = if BCD_VERSION > 0x23 { 1 } else { 0 };
        GOT_ATN = 0;
        CUR_NOP = 1;
    }
    0
}

pub fn mt_spi_tx(setting: &MTSPISetting, buffer: &[u8]) -> i32 {
    let spi_port = mt_spi_port();
    let cs_pin = mt_spi_cs_pin();
    super::spi::spi_set_baud(spi_port, setting.speed, SPIWordSize::SpiWordSize8, 1, 1, 1);
    gpio_pin_output(cs_pin as i32, 0);
    udelay(setting.tx_delay as u64);
    let ret = super::spi::spi_tx(spi_port, buffer, buffer.len() as i32, 1, 0);
    gpio_pin_output(cs_pin as i32, 1);
    ret
}

pub fn mt_spi_txrx(setting: &MTSPISetting, out_buffer: &[u8], in_buffer: &mut [u8]) -> i32 {
    let spi_port = mt_spi_port();
    let cs_pin = mt_spi_cs_pin();
    super::spi::spi_set_baud(spi_port, setting.speed, SPIWordSize::SpiWordSize8, 1, 1, 1);
    gpio_pin_output(cs_pin as i32, 0);
    udelay(setting.rx_delay as u64);
    let ret = super::spi::spi_txrx(
        spi_port,
        out_buffer,
        out_buffer.len() as i32,
        in_buffer,
        in_buffer.len() as i32,
        1,
    );
    gpio_pin_output(cs_pin as i32, 1);
    ret
}

pub fn multitouch_run() {
    while unsafe { GOT_ATN } > 0 {
        crate::arch_arm::arm::enter_critical_section();
        if unsafe { GOT_ATN } == 0 {
            crate::arch_arm::arm::leave_critical_section();
            continue;
        }
        unsafe { GOT_ATN -= 1; }
        crate::arch_arm::arm::leave_critical_section();
        let _ = read_frame();
    }
}

pub fn multitouch_ispoint_inside_region(x: u16, y: u16, w: i32, h: i32) -> i32 {
    unsafe {
        if FINGER_DATA.is_null() { return 0; }
        let sw = SENSOR_WIDTH.max(1);
        let sh = SENSOR_HEIGHT.max(1);
        let fx = ((*FINGER_DATA).x as i32 * crate::framebuffer::framebuffer_width()) / sw - 2;
        let fy = ((sh - (*FINGER_DATA).y as i32) * crate::framebuffer::framebuffer_height()) / sh - 2;
        if fx >= x as i32 && fx <= x as i32 + w && fy >= y as i32 && fy <= y as i32 + h { 1 } else { 0 }
    }
}

pub fn register_commands() {
    fn cmd_setup(argv: &[String]) -> u32 {
        if argv.len() < 3 {
            util::buffer_printf(&format!("{} <constructed fw> <constructed fw len>\r\n", argv[0]));
            return crate::error::EINVAL;
        }
        let fw_addr = util::parse_number_u32(&argv[1]) as usize;
        let fw_len = util::parse_number_u32(&argv[2]) as usize;
        let fw = unsafe { core::slice::from_raw_parts(fw_addr as *const u8, fw_len) };
        let _ = multitouch_setup(fw);
        0
    }
    fn cmd_install(argv: &[String]) -> u32 {
        if argv.len() < 3 {
            util::buffer_printf(&format!("{} <constructed fw> <constructed fw len>\r\n", argv[0]));
            return crate::error::EINVAL;
        }
        let fw_addr = util::parse_number_u32(&argv[1]) as usize;
        let fw_len = util::parse_number_u32(&argv[2]) as usize;
        let fw = unsafe { core::slice::from_raw_parts(fw_addr as *const u8, fw_len) };
        crate::images::images_install(fw, crate::fourcc(b"mtz2"), crate::fourcc(b"mtz2"));
        util::buffer_printf("Zephyr2 firmware installed.\r\n");
        0
    }
    fn cmd_uninstall(_argv: &[String]) -> u32 {
        crate::images::images_uninstall(crate::fourcc(b"mtz2"), crate::fourcc(b"mtz2"));
        0
    }
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "multitouch_setup", description: "set up the multitouch chip", routine: cmd_setup,
    });
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "multitouch_fw_install", description: "install multitouch firmware", routine: cmd_install,
    });
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "multitouch_fw_uninstall", description: "uninstall multitouch firmware", routine: cmd_uninstall,
    });
}
