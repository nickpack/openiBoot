//! Port of `plat-s5l8900/multitouch-z1.c` (Zephyr 1 touch controller).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::gpio::{gpio_interrupt_enable, gpio_pin_output, gpio_register_interrupt};
use super::platform::*;
use super::spi::{spi_set_baud, spi_tx, spi_txrx};
use super::timer::udelay;
use crate::platforms::types::{SPIWordSize, TRUE};
use crate::util;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MTFrameHeader {
    pub type_: u8,
    pub frame_num: u8,
    pub header_len: u8,
    pub unk_3: u8,
    pub timestamp: u32,
    pub unk_8: u8,
    pub unk_9: u8,
    pub unk_a: u8,
    pub unk_b: u8,
    pub unk_c: u16,
    pub is_image: u16,
    pub num_fingers: u8,
    pub finger_data_len: u8,
    pub unk_12: u16,
    pub unk_14: u16,
    pub unk_16: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FingerData {
    pub id: u8,
    pub event: u8,
    pub unk_2: u8,
    pub unk_3: u8,
    pub x: i16,
    pub y: i16,
    pub vel_x: i16,
    pub vel_y: i16,
    pub radius2: u16,
    pub radius3: u16,
    pub angle: u16,
    pub radius1: u16,
    pub contact_density: u16,
    pub unk_16: u16,
    pub unk_18: u16,
    pub unk_1a: u16,
}

#[derive(Clone, Copy)]
pub struct MTSPISetting {
    pub speed: i32,
    pub tx_delay: i32,
    pub rx_delay: i32,
}

pub const MT_NORMAL_SPEED: MTSPISetting = MTSPISetting { speed: 83000, tx_delay: 5000, rx_delay: 10000 };
pub const MT_FAST_SPEED: MTSPISetting = MTSPISetting { speed: 4500000, tx_delay: 0, rx_delay: 10000 };

pub static mut GOT_ATN: i32 = 0;
pub static mut MULTITOUCH_ON: i32 = 0;
static mut OUTPUT_PACKET: Vec<u8> = Vec::new();
static mut INPUT_PACKET: Vec<u8> = Vec::new();
static mut GET_INFO_PACKET: Vec<u8> = Vec::new();
static mut GET_RESULT_PACKET: Vec<u8> = Vec::new();
static mut INTERFACE_VERSION: i32 = 0;
static mut MAX_PACKET_SIZE: i32 = 0;
static mut FAMILY_ID: i32 = 0;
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
static mut CUR_NOP: i32 = 0;
static mut FINGER_DATA: *mut FingerData = core::ptr::null_mut();

fn alloc_packets() {
    unsafe {
        OUTPUT_PACKET = vec![0u8; 0x400];
        INPUT_PACKET = vec![0u8; 0x400];
        GET_INFO_PACKET = vec![0x82u8; 0x400];
        GET_RESULT_PACKET = vec![0x68u8; 0x400];
    }
}

fn free_packets() {
    unsafe {
        OUTPUT_PACKET = Vec::new();
        INPUT_PACKET = Vec::new();
        GET_INFO_PACKET = Vec::new();
        GET_RESULT_PACKET = Vec::new();
    }
}

pub fn multitouch_on() {
    if unsafe { MULTITOUCH_ON } == 0 {
        util::buffer_printf("multitouch: powering on\r\n");
        gpio_pin_output(mt_gpio_power() as i32, 0);
        udelay(200000);
        gpio_pin_output(mt_gpio_power() as i32, 1);
        udelay(15000);
        unsafe {
            MULTITOUCH_ON = 1;
            FINGER_DATA = core::ptr::null_mut();
        }
    }
}

pub fn multitouch_setup(aspeed_fw: &[u8], main_fw: &[u8]) -> i32 {
    util::buffer_printf(&format!(
        "multitouch: A-Speed firmware at 0x{:08x} - 0x{:08x}, Main firmware at 0x{:08x} - 0x{:08x}\r\n",
        aspeed_fw.as_ptr() as u32,
        aspeed_fw.as_ptr().wrapping_add(aspeed_fw.len()) as u32,
        main_fw.as_ptr() as u32,
        main_fw.as_ptr().wrapping_add(main_fw.len()) as u32
    ));
    alloc_packets();
    gpio_register_interrupt(mt_atn_interrupt(), 0, 0, 0, multitouch_atn, 0);
    gpio_interrupt_enable(mt_atn_interrupt());
    multitouch_on();

    util::buffer_printf("multitouch: Sending A-Speed firmware...\r\n");
    if !load_aspeed_firmware(aspeed_fw) {
        free_packets();
        return -1;
    }
    udelay(1000);
    util::buffer_printf("multitouch: Sending main firmware...\r\n");
    if !load_main_firmware(main_fw) {
        free_packets();
        return -1;
    }
    udelay(1000);
    util::buffer_printf("multitouch: Determining interface version...\r\n");
    if !determine_interface_version() {
        free_packets();
        return -1;
    }

    let max_packet_size = unsafe { MAX_PACKET_SIZE.max(1) as usize };
    let mut report_buffer = vec![0u8; max_packet_size];
    if !get_report(MT_INFO_FAMILYID as i32, &mut report_buffer, &mut 0) {
        util::buffer_printf("multitouch: failed getting family id!\r\n");
        free_packets();
        return -1;
    }
    unsafe { FAMILY_ID = report_buffer[0] as i32; }
    if !get_report(MT_INFO_SENSORINFO as i32, &mut report_buffer, &mut 0) {
        util::buffer_printf("multitouch: failed getting sensor info!\r\n");
        free_packets();
        return -1;
    }
    unsafe {
        SENSOR_COLUMNS = report_buffer[2] as i32;
        SENSOR_ROWS = report_buffer[1] as i32;
        BCD_VERSION = ((report_buffer[3] as i32) << 8) | report_buffer[4] as i32;
        ENDIANNESS = report_buffer[0] as i32;
    }
    let mut report_len = 0i32;
    if !get_report(MT_INFO_SENSORREGIONDESC as i32, &mut report_buffer, &mut report_len) {
        util::buffer_printf("multitouch: failed getting sensor region descriptor!\r\n");
        free_packets();
        return -1;
    }
    unsafe {
        SENSOR_REGION_DESCRIPTOR_LEN = report_len;
        SENSOR_REGION_DESCRIPTOR = report_buffer[..report_len.max(0) as usize].to_vec();
    }
    if !get_report(MT_INFO_SENSORREGIONPARAM as i32, &mut report_buffer, &mut report_len) {
        util::buffer_printf("multitouch: failed getting sensor region param!\r\n");
        free_packets();
        return -1;
    }
    unsafe {
        SENSOR_REGION_PARAM_LEN = report_len;
        SENSOR_REGION_PARAM = report_buffer[..report_len.max(0) as usize].to_vec();
    }
    if !get_report(MT_INFO_SENSORDIM as i32, &mut report_buffer, &mut report_len) {
        util::buffer_printf("multitouch: failed getting sensor surface dimensions!\r\n");
        free_packets();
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
        for b in &SENSOR_REGION_DESCRIPTOR {
            util::buffer_printf(&format!(" {:02x}", b));
        }
    }
    util::buffer_printf("\r\nSensor region param      :");
    unsafe {
        for b in &SENSOR_REGION_PARAM {
            util::buffer_printf(&format!(" {:02x}", b));
        }
    }
    util::buffer_printf("\r\n");
    unsafe {
        CUR_NOP = 0x64;
        GOT_ATN = 0;
        let _ = (SENSOR_COLUMNS, SENSOR_ROWS);
    }
    0
}

fn new_packet(data: &[u8]) {
    if data.len() < core::mem::size_of::<MTFrameHeader>() { return; }
    let header = unsafe { core::ptr::read_unaligned(data.as_ptr() as *const MTFrameHeader) };
    if header.type_ != 0x44 && header.type_ != 0x43 {
        util::buffer_printf(&format!("multitouch: unknown frame type 0x{:x}\r\n", header.type_));
    }
    if header.header_len < 12 {
        util::buffer_printf("multitouch: no finger data in frame\r\n");
    }
    let mut off = header.header_len as usize;
    let stride = header.finger_data_len.max(core::mem::size_of::<FingerData>() as u8) as usize;
    for _ in 0..header.num_fingers {
        if off + core::mem::size_of::<FingerData>() > data.len() { break; }
        let finger = unsafe { core::ptr::read_unaligned(data.as_ptr().add(off) as *const FingerData) };
        let sw = unsafe { SENSOR_WIDTH.max(1) };
        let sh = unsafe { SENSOR_HEIGHT.max(1) };
        let fx = (finger.x as i32 * crate::framebuffer::framebuffer_width()) / sw - 2;
        let fy = ((sh - finger.y as i32) * crate::framebuffer::framebuffer_height()) / sh - 2;
        crate::framebuffer::framebuffer_draw_rect(0xFF0000, fx, fy, 4, 4);
        off += stride;
    }
    unsafe {
        FINGER_DATA = data.as_ptr().add(header.header_len as usize) as *mut FingerData;
    }
}

fn read_frame() -> i32 {
    for _ in 0..4 {
        let mut len = 0i32;
        if !read_frame_length(&mut len) {
            util::buffer_printf("multitouch: error getting frame length\r\n");
            udelay(1000);
            continue;
        }
        if len > 0 {
            if !read_result_data(len + 1) {
                util::buffer_printf("multitouch: error getting frame data\r\n");
                udelay(1000);
                continue;
            }
            unsafe {
                CUR_NOP = if CUR_NOP == 0x64 { 0x65 } else { 0x64 };
            }
            return 1;
        }
        return 0;
    }
    -1
}

fn read_result_data(len: i32) -> bool {
    for _ in 0..4 {
        let mut out = vec![0u8; len.max(0) as usize];
        let mut inp = vec![0u8; len.max(0) as usize];
        let get_result = unsafe { GET_RESULT_PACKET.clone() };
        mt_spi_txrx(&MT_NORMAL_SPEED, &get_result, &mut inp);
        let _ = &mut out;
        if inp.is_empty() || inp[0] != 0xAA {
            udelay(1000);
            continue;
        }
        let n = inp.len();
        let checksum = ((inp[n - 2] as i32) << 8) | inp[n - 1] as i32;
        let mut my = 0i32;
        for i in 1..n - 2 { my += inp[i] as i32; }
        my &= 0xFFFF;
        if my != checksum {
            udelay(1000);
            continue;
        }
        new_packet(&inp[1..n - 2]);
        unsafe { INPUT_PACKET = inp; }
        return true;
    }
    false
}

fn read_frame_length(len: &mut i32) -> bool {
    let mut tx = [unsafe { CUR_NOP as u8 }; 8];
    let mut rx = [0u8; 8];
    for _ in 0..4 {
        mt_spi_txrx(&MT_NORMAL_SPEED, &mut tx, &mut rx);
        if rx[0] != 0xAA { udelay(1000); continue; }
        let t_len = ((rx[4] as i32) << 8) | rx[5] as i32;
        let t_len_ck = (rx[4] as i32 + rx[5] as i32) & 0xFFFF;
        let checksum = ((rx[6] as i32) << 8) | rx[7] as i32;
        if t_len_ck != checksum { udelay(1000); continue; }
        if t_len > unsafe { MAX_PACKET_SIZE } {
            util::buffer_printf(&format!(
                "multitouch: device unexpectedly requested to transfer a {} byte packet. Max size = {}\r\n",
                t_len, unsafe { MAX_PACKET_SIZE }
            ));
            udelay(1000);
            continue;
        }
        *len = t_len;
        return true;
    }
    false
}

fn get_report(id: i32, buffer: &mut [u8], out_len: &mut i32) -> bool {
    let mut err = 0u8;
    let mut len = 0u16;
    if !get_report_info(id, &mut err, &mut len) || err != 0 { return false; }
    let n = len as usize;
    for _ in 0..4 {
        let mut tx = unsafe { GET_INFO_PACKET.clone() };
        if tx.len() > 1 { tx[1] = id as u8; }
        let mut inp = vec![0u8; n + 6];
        mt_spi_txrx(&MT_NORMAL_SPEED, &tx, &mut inp);
        if inp[0] != 0xAA { udelay(1000); continue; }
        let checksum = ((inp[n + 4] as i32) << 8) | inp[n + 5] as i32;
        let mut my = id;
        for b in &inp[4..4 + n] { my += *b as i32; }
        my &= 0xFFFF;
        if my != checksum { udelay(1000); continue; }
        *out_len = len as i32;
        buffer[..n].copy_from_slice(&inp[4..4 + n]);
        return true;
    }
    false
}

fn get_report_info(id: i32, err: &mut u8, len: &mut u16) -> bool {
    let mut tx = [0x8Fu8; 8];
    tx[1] = id as u8;
    let mut rx = [0u8; 8];
    for _ in 0..4 {
        mt_spi_txrx(&MT_NORMAL_SPEED, &mut tx, &mut rx);
        if rx[0] != 0xAA { udelay(1000); continue; }
        let checksum = ((rx[6] as i32) << 8) | rx[7] as i32;
        let my = (id + rx[4] as i32 + rx[5] as i32) & 0xFFFF;
        if checksum != my { udelay(1000); continue; }
        *err = (rx[4] >> 4) & 0xF;
        *len = (((rx[4] & 0xF) as u16) << 8) | rx[5] as u16;
        return true;
    }
    false
}

fn determine_interface_version() -> bool {
    let mut tx = [0xD0u8; 4];
    let mut rx = [0u8; 4];
    for _ in 0..4 {
        mt_spi_txrx(&MT_NORMAL_SPEED, &mut tx, &mut rx);
        if rx[0] == 0xAA {
            unsafe {
                INTERFACE_VERSION = rx[1] as i32;
                MAX_PACKET_SIZE = ((rx[2] as i32) << 8) | rx[3] as i32;
            }
            util::buffer_printf(&format!(
                "multitouch: interface version {}, max packet size: {}\r\n",
                unsafe { INTERFACE_VERSION }, unsafe { MAX_PACKET_SIZE }
            ));
            return true;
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

fn load_aspeed_firmware(firmware: &[u8]) -> bool {
    let mut address = 0x4000_0000u32;
    let mut data = firmware;
    while !data.is_empty() {
        let to_upload = data.len().min(0x3F8);
        let mut checksum = 0i32;
        let mut packet = [0u8; 0x400];
        make_bootloader_data_packet(&mut packet, address, &data[..to_upload], &mut checksum);
        let mut ok = false;
        for _ in 0..5 {
            util::buffer_printf("multitouch: uploading data packet\r\n");
            mt_spi_tx(&MT_NORMAL_SPEED, &packet);
            udelay(300);
            if verify_upload(checksum) { ok = true; break; }
        }
        if !ok { return false; }
        address = address.wrapping_add(to_upload as u32);
        data = &data[to_upload..];
    }
    send_execute_packet();
    true
}

fn load_main_firmware(firmware: &[u8]) -> bool {
    let mut checksum = 0i32;
    for &b in firmware { checksum += b as i32; }
    let mut ok = false;
    for _ in 0..5 {
        send_blank_data_packet();
        util::buffer_printf("multitouch: uploading main firmware\r\n");
        mt_spi_tx(&MT_FAST_SPEED, firmware);
        if verify_upload(checksum) { ok = true; break; }
    }
    if !ok { return false; }
    send_execute_packet();
    true
}

fn verify_upload(checksum: i32) -> bool {
    let mut tx = [5u8, 0, 0, 6];
    let mut rx = [0u8; 4];
    mt_spi_txrx(&MT_NORMAL_SPEED, &mut tx, &mut rx);
    if rx[0] != 0xD0 || rx[1] != 0x0 {
        util::buffer_printf(&format!(
            "multitouch: data verification failed type bytes, got {:02x} {:02x} {:02x} {:02x} -- {:x}\r\n",
            rx[0], rx[1], rx[2], rx[3], checksum
        ));
        return false;
    }
    if rx[2] != ((checksum >> 8) & 0xFF) as u8 {
        util::buffer_printf(&format!(
            "multitouch: data verification failed upper checksum, {:02x} != {:02x}\r\n",
            rx[2], (checksum >> 8) & 0xFF
        ));
        return false;
    }
    if rx[3] != (checksum & 0xFF) as u8 {
        util::buffer_printf(&format!(
            "multitouch: data verification failed lower checksum, {:02x} != {:02x}\r\n",
            rx[3], checksum & 0xFF
        ));
        return false;
    }
    util::buffer_printf("multitouch: data verification successful\r\n");
    true
}

fn send_execute_packet() {
    let mut tx = [0xC4u8, 0, 0, 0xC4];
    let mut rx = [0u8; 4];
    mt_spi_txrx(&MT_NORMAL_SPEED, &mut tx, &mut rx);
    util::buffer_printf("multitouch: execute packet sent\r\n");
}

fn send_blank_data_packet() {
    let mut tx = [0xC2u8, 0, 0, 0];
    let mut rx = [0u8; 4];
    mt_spi_txrx(&MT_NORMAL_SPEED, &mut tx, &mut rx);
    util::buffer_printf("multitouch: blank data packet sent\r\n");
}

fn make_bootloader_data_packet(output: &mut [u8], dest: u32, data: &[u8], cksum_out: &mut i32) {
    let len = data.len().min(0x3F8);
    output[0] = 0xC2;
    output[1] = ((dest >> 24) & 0xFF) as u8;
    output[2] = ((dest >> 16) & 0xFF) as u8;
    output[3] = ((dest >> 8) & 0xFF) as u8;
    output[4] = (dest & 0xFF) as u8;
    output[5] = 0;
    let mut checksum = 0i32;
    for i in 0..len {
        checksum += data[i] as i32;
        output[6 + i] = data[i];
    }
    for i in 0..6 { checksum += output[i] as i32; }
    if 6 + len <= 0x3F8 { output[6 + len..0x3F8].fill(0); }
    output[0x3FE] = ((checksum >> 8) & 0xFF) as u8;
    output[0x3FF] = (checksum & 0xFF) as u8;
    *cksum_out = checksum;
}

fn multitouch_atn(_token: u32) {
    unsafe { GOT_ATN += 1; }
}

pub fn mt_spi_tx(setting: &MTSPISetting, buffer: &[u8]) -> i32 {
    spi_set_baud(mt_spi(), setting.speed, SPIWordSize::SpiWordSize8, 1, 1, 1);
    gpio_pin_output(mt_spi_cs() as i32, 0);
    udelay(setting.tx_delay as u64);
    let ret = spi_tx(mt_spi(), buffer, buffer.len() as i32, TRUE as i32, 0);
    gpio_pin_output(mt_spi_cs() as i32, 1);
    ret
}

pub fn mt_spi_txrx(setting: &MTSPISetting, out_buffer: &[u8], in_buffer: &mut [u8]) -> i32 {
    spi_set_baud(mt_spi(), setting.speed, SPIWordSize::SpiWordSize8, 1, 1, 1);
    gpio_pin_output(mt_spi_cs() as i32, 0);
    udelay(setting.rx_delay as u64);
    let ret = spi_txrx(mt_spi(), out_buffer, out_buffer.len() as i32, in_buffer, in_buffer.len() as i32, TRUE as i32);
    gpio_pin_output(mt_spi_cs() as i32, 1);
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
        if argv.len() < 5 {
            util::buffer_printf(&format!("{} <a-speed fw> <a-speed fw len> <main fw> <main fw len>\r\n", argv[0]));
            return crate::error::EINVAL;
        }
        let a_addr = util::parse_number_u32(&argv[1]) as usize;
        let a_len = util::parse_number_u32(&argv[2]) as usize;
        let m_addr = util::parse_number_u32(&argv[3]) as usize;
        let m_len = util::parse_number_u32(&argv[4]) as usize;
        let aspeed = unsafe { core::slice::from_raw_parts(a_addr as *const u8, a_len) };
        let mainfw = unsafe { core::slice::from_raw_parts(m_addr as *const u8, m_len) };
        let _ = multitouch_setup(aspeed, mainfw);
        0
    }
    fn cmd_install(argv: &[String]) -> u32 {
        if argv.len() < 5 { return crate::error::EINVAL; }
        let _ = cmd_setup(argv);
        0
    }
    fn cmd_uninstall(_argv: &[String]) -> u32 {
        crate::images::images_uninstall(crate::fourcc(b"mtza"), crate::fourcc(b"mtza"));
        crate::images::images_uninstall(crate::fourcc(b"mtzm"), crate::fourcc(b"mtzm"));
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
