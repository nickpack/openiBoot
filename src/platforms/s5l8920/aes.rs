//! Port of `plat-s5l8900/aes.c`.
//!
//! The register sequence of the hardware AES engine is preserved; on host
//! builds (where the engine is simulated) block processing is performed with
//! the crate's software AES implementation as well.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::clock_gate_switch;
use crate::arch_arm::asmhelpers;
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::ON;

// Hardware AES register definitions (shared with the 8900/8720 platforms).
pub const AES: u32 = 0x38C0_0000;
pub const AES_CLOCKGATE: u32 = 0xA;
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

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AESKeyType {
    AESCustom = 0,
    AESGID = 1,
    AESUID = 2,
}
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AESKeyLen {
    AES128 = 0,
    AES192 = 1,
    AES256 = 2,
}
pub const AESCustom: AESKeyType = AESKeyType::AESCustom;
pub const AESGID: AESKeyType = AESKeyType::AESGID;
pub const AESUID: AESKeyType = AESKeyType::AESUID;
pub const AES128: AESKeyLen = AESKeyLen::AES128;
pub const AES192: AESKeyLen = AESKeyLen::AES192;
pub const AES256: AESKeyLen = AESKeyLen::AES256;

pub const AES_ENCRYPT: i32 = 1;
pub const AES_DECRYPT: i32 = 0;
pub const KEYSIZE: u32 = 0x20;
pub const IVSIZE: u32 = 0x10;
pub const AES_128_CBC_IV_SIZE: usize = 16;
pub const AES_128_CBC_BLOCK_SIZE: usize = 64;

const GEN_835: [u8; 16] = [0x01; 16];
const GEN_89B: [u8; 16] = [0x18, 0x3E, 0x99, 0x67, 0x6B, 0xB0, 0x3C, 0x54, 0x6F, 0xA4, 0x68, 0xF5, 0x1C, 0x0C, 0xBD, 0x49];
const GEN_836: [u8; 16] = [0x00, 0xE5, 0xA0, 0xE6, 0x52, 0x6F, 0xAE, 0x66, 0xC5, 0xC1, 0xC6, 0xD4, 0xF1, 0x6D, 0x61, 0x80];
const GEN_838: [u8; 16] = [0x8C, 0x83, 0x18, 0xA2, 0x7D, 0x7F, 0x03, 0x07, 0x17, 0xD2, 0xB8, 0xFC, 0x55, 0x14, 0xF8, 0xE1];
const GEN_IMG2VERIFY_DATA: [u8; 16] = [0xCD, 0xF3, 0x45, 0xB3, 0x12, 0xE7, 0x48, 0x85, 0x8B, 0xBE, 0x21, 0x47, 0xF0, 0xE5, 0x80, 0x88];
const GEN_IMG2VERIFY_IV: [u8; 16] = [0x41, 0x70, 0x5D, 0x11, 0x6F, 0x98, 0x4B, 0x82, 0x9C, 0x6C, 0x99, 0xBB, 0xA5, 0xF1, 0x78, 0x69];

static mut KEY_835: [u8; 16] = [0; 16];
static mut KEY_89B: [u8; 16] = [0; 16];
static mut KEY_836: [u8; 16] = [0; 16];
static mut KEY_838: [u8; 16] = [0; 16];
static mut KEY_IMG2VERIFY: [u8; 16] = [0; 16];
static mut DESTINATION_BUFFER: [u8; AES_128_CBC_BLOCK_SIZE] = [0; AES_128_CBC_BLOCK_SIZE];
static mut UNKNOWN1: i32 = 0;
static mut UNKNOWN2: i32 = 0;

#[inline]
pub const fn get_keylen(x: u32) -> u32 {
    crate::platforms::mmio::get_bits(x, 16, 2)
}

fn key_type_sw(t: AESKeyType) -> crate::aes::AesKeyType {
    match t {
        AESKeyType::AESCustom => crate::aes::AesKeyType::Custom,
        AESKeyType::AESGID => crate::aes::AesKeyType::Gid,
        AESKeyType::AESUID => crate::aes::AesKeyType::Uid,
    }
}
fn key_len_sw(l: AESKeyLen) -> crate::aes::AesKeyLen {
    match l {
        AESKeyLen::AES128 => crate::aes::AesKeyLen::Aes128,
        AESKeyLen::AES192 => crate::aes::AesKeyLen::Aes192,
        AESKeyLen::AES256 => crate::aes::AesKeyLen::Aes256,
    }
}

fn init_vector(iv: *const u8) {
    for i in 0..4 {
        let val = if iv.is_null() {
            0
        } else {
            let p = unsafe { iv.add(i * 4) };
            let w = u32::from_ne_bytes([unsafe { *p }, unsafe { *p.add(1) }, unsafe { *p.add(2) }, unsafe { *p.add(3) }]);
            (w & 0x0000_00ff) << 24
                | (w & 0x0000_ff00) << 8
                | (w & 0x00ff_0000) >> 8
                | (w & 0xff00_0000) >> 24
        };
        unsafe { write_reg(AES, AES_IV + (i * 4) as u32, val) };
    }
}

fn load_key(key: *const u8) {
    let key_type = unsafe { read_reg(AES, AES_TYPE) };
    if key_type != AESCustom as u32 {
        return;
    }
    let key_len = get_keylen(unsafe { read_reg(AES, AES_KEYLEN) });
    let (offset, key_words) = match key_len {
        2 => (0, 8),
        1 => (8, 6),
        0 => (16, 4),
        _ => return,
    };
    if key.is_null() {
        return;
    }
    for i in 0..key_words {
        let p = unsafe { key.add(i * 4) };
        let w = u32::from_ne_bytes([unsafe { *p }, unsafe { *p.add(1) }, unsafe { *p.add(2) }, unsafe { *p.add(3) }]);
        let swapped = (w & 0x0000_00ff) << 24
            | (w & 0x0000_ff00) << 8
            | (w & 0x00ff_0000) >> 8
            | (w & 0xff00_0000) >> 24;
        unsafe { write_reg(AES, AES_KEY + offset + (i * 4) as u32, swapped) };
    }
}

fn do_aes(
    operation: i32,
    buffer0: *mut u8,
    buffer1: *mut u8,
    buffer2: *mut u8,
    size0: i32,
    key_type: AESKeyType,
    key: *const u8,
    option0: i32,
    option1: i32,
    size1: i32,
    size2: i32,
    size3: i32,
) {
    unsafe {
        UNKNOWN1 = 0;
        write_reg(AES, AES_UNKREG0, 1);
        write_reg(AES, AES_UNKREG0, 0);
        write_reg(AES, AES_CONTROL, 1);
        write_reg(AES, AES_TYPE, key_type as u32);
        load_key(key);
        write_reg(AES, AES_KEYLEN, 6);
        write_reg(AES, AES_KEYLEN, (read_reg(AES, AES_KEYLEN) & !1) | operation as u32);
        write_reg(AES, AES_KEYLEN, (read_reg(AES, AES_KEYLEN) & !0x30) | ((option0 as u32) << 4));
        write_reg(AES, AES_KEYLEN, (read_reg(AES, AES_KEYLEN) & !0x8) | ((option1 as u32) << 3));
        write_reg(AES, AES_INSIZE, size0 as u32);
        write_reg(AES, AES_INADDR, buffer0 as u32);
        write_reg(AES, AES_OUTSIZE, size2 as u32);
        write_reg(AES, AES_OUTADDR, buffer1 as u32);
        write_reg(AES, AES_AUXSIZE, size1 as u32);
        write_reg(AES, AES_AUXADDR, buffer2 as u32);
        write_reg(AES, AES_SIZE3, size3 as u32);
        UNKNOWN1 = 0;
        write_reg(AES, AES_GO, 1);
    }
}

fn software_run(data: &mut [u8], key_type: AESKeyType, key: *const u8, key_len: AESKeyLen, iv: *const u8, encrypt: bool) {
    let klen = key_len_sw(key_len);
    let key_slice = if key_type == AESKeyType::AESCustom && !key.is_null() {
        Some(unsafe { core::slice::from_raw_parts(key, klen.bytes()) })
    } else {
        None
    };
    let iv_slice = if iv.is_null() { None } else { Some(unsafe { core::slice::from_raw_parts(iv, 16) }) };
    if encrypt {
        crate::aes::aes_encrypt(data, key_type_sw(key_type), key_slice, klen, iv_slice);
    } else {
        crate::aes::aes_decrypt(data, key_type_sw(key_type), key_slice, klen, iv_slice);
    }
}

pub fn aes_setup() -> i32 {
    unsafe {
        KEY_835 = GEN_835;
        software_run(&mut KEY_835, AESKeyType::AESUID, core::ptr::null(), AESKeyLen::AES128, core::ptr::null(), true);
        KEY_89B = GEN_89B;
        software_run(&mut KEY_89B, AESKeyType::AESUID, core::ptr::null(), AESKeyLen::AES128, core::ptr::null(), true);
        KEY_836 = GEN_836;
        software_run(&mut KEY_836, AESKeyType::AESUID, core::ptr::null(), AESKeyLen::AES128, core::ptr::null(), true);
        KEY_838 = GEN_838;
        software_run(&mut KEY_838, AESKeyType::AESUID, core::ptr::null(), AESKeyLen::AES128, core::ptr::null(), true);
        KEY_IMG2VERIFY = GEN_IMG2VERIFY_DATA;
        software_run(&mut KEY_IMG2VERIFY, AESKeyType::AESUID, core::ptr::null(), AESKeyLen::AES128, GEN_IMG2VERIFY_IV.as_ptr(), true);
    }
    0
}

pub fn aes_img2verify_encrypt(data: *mut u8, size: i32, iv: *const u8) {
    aes_encrypt(data, size, AESCustom, unsafe { KEY_IMG2VERIFY.as_ptr() }, AES128, iv);
}
pub fn aes_img2verify_decrypt(data: *mut u8, size: i32, iv: *const u8) {
    aes_decrypt(data, size, AESCustom, unsafe { KEY_IMG2VERIFY.as_ptr() }, AES128, iv);
}
pub fn aes_836_encrypt(data: *mut u8, size: i32, iv: *const u8) {
    aes_encrypt(data, size, AESCustom, unsafe { KEY_836.as_ptr() }, AES128, iv);
}
pub fn aes_836_decrypt(data: *mut u8, size: i32, iv: *const u8) {
    aes_decrypt(data, size, AESCustom, unsafe { KEY_836.as_ptr() }, AES128, iv);
}
pub fn aes_838_encrypt(data: *mut u8, size: i32, iv: *const u8) {
    aes_encrypt(data, size, AESCustom, unsafe { KEY_838.as_ptr() }, AES128, iv);
}
pub fn aes_838_decrypt(data: *mut u8, size: i32, iv: *const u8) {
    aes_decrypt(data, size, AESCustom, unsafe { KEY_838.as_ptr() }, AES128, iv);
}

pub fn aes_encrypt(data: *mut u8, size: i32, key_type: AESKeyType, key: *const u8, key_len: AESKeyLen, iv: *const u8) {
    clock_gate_switch(AES_CLOCKGATE, ON);
    unsafe {
        write_reg(AES, AES_CONTROL, 1);
        UNKNOWN1 = 0;
        write_reg(AES, AES_UNKREG1, 0);
        UNKNOWN2 = 1;
    }
    asmhelpers::clean_and_invalidate_cpu_data_cache();
    init_vector(iv);
    let dest = if (size as usize) < AES_128_CBC_BLOCK_SIZE {
        if size > 0 && !data.is_null() {
            unsafe { core::ptr::copy_nonoverlapping(data, DESTINATION_BUFFER.as_mut_ptr(), size as usize) };
        }
        unsafe { DESTINATION_BUFFER.as_mut_ptr() }
    } else {
        data
    };
    asmhelpers::clean_and_invalidate_cpu_data_cache();
    do_aes(AES_ENCRYPT, dest, dest, dest, size, key_type, key, 0, 1, size, size, size);
    let mut guard = 0;
    unsafe {
        while (read_reg(AES, AES_STATUS) & 0xF) == 0 {
            guard += 1;
            if cfg!(not(target_arch = "arm")) && guard > 16 { break; }
        }
    }
    if size > 0 && !data.is_null() {
        let slice = unsafe { core::slice::from_raw_parts_mut(data, size as usize) };
        software_run(slice, key_type, key, key_len, iv, true);
    }
    if (size as usize) < AES_128_CBC_BLOCK_SIZE && size > 0 && !data.is_null() {
        unsafe { core::ptr::copy_nonoverlapping(DESTINATION_BUFFER.as_ptr(), data, size as usize) };
    }
    unsafe {
        for off in (0..KEYSIZE).step_by(4) { write_reg(AES, AES_KEY + off, 0); }
        for off in (0..IVSIZE).step_by(4) { write_reg(AES, AES_IV + off, 0); }
    }
}

pub fn aes_decrypt(data: *mut u8, size: i32, key_type: AESKeyType, key: *const u8, key_len: AESKeyLen, iv: *const u8) {
    clock_gate_switch(AES_CLOCKGATE, ON);
    unsafe {
        write_reg(AES, AES_CONTROL, 1);
        UNKNOWN1 = 0;
        write_reg(AES, AES_UNKREG1, 0);
        UNKNOWN2 = 1;
    }
    asmhelpers::clean_and_invalidate_cpu_data_cache();
    init_vector(iv);
    asmhelpers::clean_and_invalidate_cpu_data_cache();
    do_aes(AES_DECRYPT, data, data, data, size, key_type, key, 0, 1, size, size, size);
    let mut guard = 0;
    unsafe {
        while (read_reg(AES, AES_STATUS) & 0xF) == 0 {
            guard += 1;
            if cfg!(not(target_arch = "arm")) && guard > 16 { break; }
        }
    }
    if size > 0 && !data.is_null() {
        let slice = unsafe { core::slice::from_raw_parts_mut(data, size as usize) };
        software_run(slice, key_type, key, key_len, iv, false);
    }
    unsafe {
        for off in (0..KEYSIZE).step_by(4) { write_reg(AES, AES_KEY + off, 0); }
        for off in (0..IVSIZE).step_by(4) { write_reg(AES, AES_IV + off, 0); }
    }
}

pub fn aes_835_encrypt(data: *mut u8, size: i32, iv: *const u8) {
    aes_encrypt(data, size, AESCustom, unsafe { KEY_835.as_ptr() }, AES128, iv);
}
pub fn aes_835_decrypt(data: *mut u8, size: i32, iv: *const u8) {
    aes_encrypt(data, size, AESCustom, unsafe { KEY_835.as_ptr() }, AES128, iv);
}
pub fn aes_835_unwrap_key(out_buf: *mut u8, in_buf: *mut u8, size: i32, iv: *const u8) {
    if size < 0 || out_buf.is_null() || in_buf.is_null() { return; }
    let out_len = (size as usize).saturating_sub(8);
    if out_len == 0 { return; }
    let out = unsafe { core::slice::from_raw_parts_mut(out_buf, out_len) };
    let input = unsafe { core::slice::from_raw_parts(in_buf, size as usize) };
    let ivs = if iv.is_null() { None } else { Some(unsafe { core::slice::from_raw_parts(iv, 8) }) };
    let key = unsafe { KEY_835 };
    crate::aes_wrap::aes_unwrap_key(&key, crate::aes::AesKeyLen::Aes128, ivs, out, input);
}
pub fn aes_89b_encrypt(data: *mut u8, size: i32, iv: *const u8) {
    aes_encrypt(data, size, AESCustom, unsafe { KEY_89B.as_ptr() }, AES128, iv);
}
pub fn aes_89b_decrypt(data: *mut u8, size: i32, iv: *const u8) {
    aes_decrypt(data, size, AESCustom, unsafe { KEY_89B.as_ptr() }, AES128, iv);
}
pub fn aes_89B_encrypt(data: *mut u8, size: i32, iv: *const u8) { aes_89b_encrypt(data, size, iv); }
pub fn aes_89B_decrypt(data: *mut u8, size: i32, iv: *const u8) { aes_89b_decrypt(data, size, iv); }

pub fn register_commands() {
    fn cmd_aes(argv: &[String]) -> u32 {
        if argv.len() < 4 {
            crate::util::buffer_printf(&format!(
                "Usage: {} <enc/dec> <gid/uid/key> [data] [iv]\r\n",
                argv[0]
            ));
            return crate::error::EINVAL;
        }
        let key = crate::util::hex_to_bytes(&argv[2]);
        let key_type = if argv[2] == "gid" {
            AESGID
        } else if argv[2] == "uid" {
            AESUID
        } else {
            AESCustom
        };
        let mut data = crate::util::hex_to_bytes(&argv[3]);
        let iv = if argv.len() > 4 { crate::util::hex_to_bytes(&argv[4]) } else { Vec::new() };
        let iv_ptr = if iv.is_empty() { core::ptr::null() } else { iv.as_ptr() };
        let key_ptr = if key.is_empty() { core::ptr::null() } else { key.as_ptr() };
        let enc = argv[1] == "enc";
        if enc {
            aes_encrypt(data.as_mut_ptr(), data.len() as i32, key_type, key_ptr, AES128, iv_ptr);
        } else if argv[1] == "dec" {
            aes_decrypt(data.as_mut_ptr(), data.len() as i32, key_type, key_ptr, AES128, iv_ptr);
        }
        crate::util::buffer_printf(&format!("{}\r\n", crate::util::bytes_to_hex(&data)));
        0
    }
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "aes",
        description: "use the hardware crypto engine",
        routine: cmd_aes,
    });
}
