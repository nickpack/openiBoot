//! Port of `plat-a4/aes.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::cdma::aes_crypto_cmd;
use crate::error::{EINVAL, SUCCESS};
use crate::platforms::mmio::get_bits;
use crate::util;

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

const GEN_835: [u8; 16] = [
    0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01,
];
const GEN_89B: [u8; 16] = [
    0x18, 0x3E, 0x99, 0x67, 0x6B, 0xB0, 0x3C, 0x54, 0x6F, 0xA4, 0x68, 0xF5, 0x1C, 0x0C, 0xBD, 0x49,
];
const GEN_836: [u8; 16] = [
    0x00, 0xE5, 0xA0, 0xE6, 0x52, 0x6F, 0xAE, 0x66, 0xC5, 0xC1, 0xC6, 0xD4, 0xF1, 0x6D, 0x61, 0x80,
];
const GEN_838: [u8; 16] = [
    0x8C, 0x83, 0x18, 0xA2, 0x7D, 0x7F, 0x03, 0x07, 0x17, 0xD2, 0xB8, 0xFC, 0x55, 0x14, 0xF8, 0xE1,
];

static mut KEY_835: [u8; 16] = [0; 16];
static mut KEY_89B: [u8; 16] = [0; 16];
static mut KEY_836: [u8; 16] = [0; 16];
static mut KEY_838: [u8; 16] = [0; 16];

fn software_fallback(
    data: &mut [u8],
    enc: u32,
    key_type: u32,
    key: *const u8,
    iv: *const u8,
) {
    let low = key_type & 0xFFF;
    let top = get_bits(key_type, 28, 4);
    let (sw_type, sw_len) = if low == 512 {
        (crate::aes::AesKeyType::Gid, crate::aes::AesKeyLen::Aes128)
    } else if low == 513 {
        (crate::aes::AesKeyType::Uid, crate::aes::AesKeyLen::Aes128)
    } else {
        let len = match top {
            1 => crate::aes::AesKeyLen::Aes192,
            2 => crate::aes::AesKeyLen::Aes256,
            _ => crate::aes::AesKeyLen::Aes128,
        };
        (crate::aes::AesKeyType::Custom, len)
    };
    let key_slice = if sw_type == crate::aes::AesKeyType::Custom && !key.is_null() {
        Some(unsafe { core::slice::from_raw_parts(key, sw_len.bytes()) })
    } else {
        None
    };
    let iv_slice = if !iv.is_null() {
        Some(unsafe { core::slice::from_raw_parts(iv, 16) })
    } else {
        None
    };
    if enc == 0x10 {
        crate::aes::aes_encrypt(data, sw_type, key_slice, sw_len, iv_slice);
    } else if enc == 0x11 {
        crate::aes::aes_decrypt(data, sw_type, key_slice, sw_len, iv_slice);
    }
}

pub fn aes_setup() -> i32 {
    unsafe {
        KEY_835 = GEN_835;
        aes_encrypt(
            KEY_835.as_mut_ptr(),
            16,
            AESUID,
            core::ptr::null(),
            AES128,
            core::ptr::null(),
        );

        KEY_89B = GEN_89B;
        aes_encrypt(
            KEY_89B.as_mut_ptr(),
            16,
            AESUID,
            core::ptr::null(),
            AES128,
            core::ptr::null(),
        );

        KEY_836 = GEN_836;
        aes_encrypt(
            KEY_836.as_mut_ptr(),
            16,
            AESUID,
            core::ptr::null(),
            AES128,
            core::ptr::null(),
        );

        KEY_838 = GEN_838;
        aes_encrypt(
            KEY_838.as_mut_ptr(),
            16,
            AESUID,
            core::ptr::null(),
            AES128,
            core::ptr::null(),
        );
    }
    0
}

pub fn aes_img2verify_encrypt(_data: *mut u8, _size: i32, _iv: *const u8) {}

pub fn aes_img2verify_decrypt(_data: *mut u8, _size: i32, _iv: *const u8) {}

pub fn aes_835_encrypt(data: *mut u8, size: i32, iv: *const u8) {
    unsafe {
        aes_encrypt(
            data,
            size,
            AESCustom,
            KEY_835.as_ptr(),
            AES128,
            iv,
        );
    }
}

pub fn aes_835_decrypt(data: *mut u8, size: i32, iv: *const u8) {
    // C bug preserved: aes_835_decrypt calls aes_encrypt.
    unsafe {
        aes_encrypt(
            data,
            size,
            AESCustom,
            KEY_835.as_ptr(),
            AES128,
            iv,
        );
    }
}

pub fn aes_835_unwrap_key(out_buf: *mut u8, in_buf: *mut u8, size: i32, iv: *const u8) {
    if size < 8 || out_buf.is_null() || in_buf.is_null() {
        return;
    }
    let in_len = size as usize;
    let out_len = in_len - 8;
    if out_len == 0 {
        return;
    }
    let key = unsafe { KEY_835 };
    let input = unsafe { core::slice::from_raw_parts(in_buf, in_len) };
    let output = unsafe { core::slice::from_raw_parts_mut(out_buf, out_len) };
    let iv_slice = if iv.is_null() {
        None
    } else {
        Some(unsafe { core::slice::from_raw_parts(iv, 8) })
    };
    crate::aes_wrap::aes_unwrap_key(&key, crate::aes::AesKeyLen::Aes128, iv_slice, output, input);
}

pub fn aes_89B_encrypt(data: *mut u8, size: i32, iv: *const u8) {
    unsafe {
        aes_encrypt(
            data,
            size,
            AESCustom,
            KEY_89B.as_ptr(),
            AES128,
            iv,
        );
    }
}

pub fn aes_89B_decrypt(data: *mut u8, size: i32, iv: *const u8) {
    unsafe {
        aes_decrypt(
            data,
            size,
            AESCustom,
            KEY_89B.as_ptr(),
            AES128,
            iv,
        );
    }
}

pub fn aes_89b_encrypt(data: *mut u8, size: i32, iv: *const u8) {
    aes_89B_encrypt(data, size, iv);
}

pub fn aes_89b_decrypt(data: *mut u8, size: i32, iv: *const u8) {
    aes_89B_decrypt(data, size, iv);
}

pub fn aes_836_encrypt(data: *mut u8, size: i32, iv: *const u8) {
    unsafe {
        aes_encrypt(
            data,
            size,
            AESCustom,
            KEY_836.as_ptr(),
            AES128,
            iv,
        );
    }
}

pub fn aes_836_decrypt(data: *mut u8, size: i32, iv: *const u8) {
    unsafe {
        aes_decrypt(
            data,
            size,
            AESCustom,
            KEY_836.as_ptr(),
            AES128,
            iv,
        );
    }
}

pub fn aes_838_encrypt(data: *mut u8, size: i32, iv: *const u8) {
    unsafe {
        aes_encrypt(
            data,
            size,
            AESCustom,
            KEY_838.as_ptr(),
            AES128,
            iv,
        );
    }
}

pub fn aes_838_decrypt(data: *mut u8, size: i32, iv: *const u8) {
    unsafe {
        aes_decrypt(
            data,
            size,
            AESCustom,
            KEY_838.as_ptr(),
            AES128,
            iv,
        );
    }
}

pub fn aes_encrypt(
    data: *mut u8,
    size: i32,
    key_type: AESKeyType,
    key: *const u8,
    key_len: AESKeyLen,
    iv: *const u8,
) {
    doAES(0x10, data, size, key_type, key, key_len, iv);
}

pub fn aes_decrypt(
    data: *mut u8,
    size: i32,
    key_type: AESKeyType,
    key: *const u8,
    key_len: AESKeyLen,
    iv: *const u8,
) {
    doAES(0x11, data, size, key_type, key, key_len, iv);
}

pub fn doAES(
    enc: i32,
    data: *mut u8,
    size: i32,
    key_type_in: AESKeyType,
    key: *const u8,
    key_len: AESKeyLen,
    iv: *const u8,
) {
    let key_type: u32 = match key_type_in {
        AESCustom => match key_len {
            AES128 => 0 << 28,
            AES192 => 1 << 28,
            AES256 => 2 << 28,
        },
        AESGID => 512 | (2 << 28),
        AESUID => 513 | (2 << 28),
    };

    if size < 0 {
        return;
    }
    let size_usize = size as usize;
    let mut buff: Vec<u8> = Vec::new();
    if buff.try_reserve_exact(size_usize).is_err() {
        util::buffer_printf("out of memory.\r\n");
        return;
    }
    buff.resize(size_usize, 0);

    if !data.is_null() && size_usize > 0 {
        unsafe {
            core::ptr::copy_nonoverlapping(data, buff.as_mut_ptr(), size_usize);
        }
    }

    let ret = aes_crypto_cmd(
        enc as u32,
        buff.as_mut_ptr(),
        buff.as_mut_ptr(),
        size as u32,
        key_type,
        key as *mut u8,
        iv as *mut u8,
    );

    if ret == 0 && cfg!(not(target_arch = "arm")) {
        software_fallback(&mut buff, enc as u32, key_type, key, iv);
    }

    if !data.is_null() && size_usize > 0 {
        unsafe {
            core::ptr::copy_nonoverlapping(buff.as_ptr(), data, size_usize);
        }
    }
}

fn cmd_aes(argv: &[String]) -> u32 {
    let prog = argv.first().map(|s| s.as_str()).unwrap_or("");
    if argv.len() < 4 {
        util::buffer_printf(&format!(
            "Usage: {} <enc/dec> <gid/uid/key> [data] [iv]\r\n",
            prog
        ));
        return EINVAL;
    }

    let mut key: Vec<u8> = Vec::new();
    let key_type: u32;

    if argv[2] == "gid" {
        key_type = 512;
    } else if argv[2] == "uid" {
        key_type = 513;
    } else {
        key = util::hex_to_bytes(&argv[2]);
        match key.len() * 8 {
            128 => key_type = 0 << 28,
            192 => key_type = 1 << 28,
            256 => key_type = 2 << 28,
            _ => {
                util::buffer_printf(&format!(
                    "Usage: {} <enc/dec> <gid/uid/key> [data] [iv]\r\n",
                    prog
                ));
                return SUCCESS;
            }
        }
    }

    let data = util::hex_to_bytes(&argv[3]);
    let data_length = data.len();
    let mut buff = Vec::<u8>::new();
    if buff.try_reserve_exact(data_length).is_err() {
        util::buffer_printf("out of memory.\r\n");
        return SUCCESS;
    }
    buff.resize(data_length, 0);
    buff.copy_from_slice(&data);

    let iv = if argv.len() > 4 {
        util::hex_to_bytes(&argv[4])
    } else {
        Vec::new()
    };

    let key_ptr = if key.is_empty() {
        core::ptr::null_mut()
    } else {
        key.as_ptr() as *mut u8
    };
    let iv_ptr = if iv.is_empty() {
        core::ptr::null_mut()
    } else {
        iv.as_ptr() as *mut u8
    };

    let enc: u32;
    if argv[1] == "enc" {
        enc = 0x10;
        let ret = aes_crypto_cmd(
            enc,
            buff.as_mut_ptr(),
            buff.as_mut_ptr(),
            data_length as u32,
            key_type,
            key_ptr,
            iv_ptr,
        );
        if ret == 0 && cfg!(not(target_arch = "arm")) {
            software_fallback(&mut buff, enc, key_type, key_ptr, iv_ptr);
        }
    } else if argv[1] == "dec" {
        enc = 0x11;
        let ret = aes_crypto_cmd(
            enc,
            buff.as_mut_ptr(),
            buff.as_mut_ptr(),
            data_length as u32,
            key_type,
            key_ptr,
            iv_ptr,
        );
        if ret == 0 && cfg!(not(target_arch = "arm")) {
            software_fallback(&mut buff, enc, key_type, key_ptr, iv_ptr);
        }
    } else {
        util::buffer_printf(&format!(
            "Usage: {} <enc/dec> <gid/uid/key> [data] [iv]\r\n",
            prog
        ));
        return SUCCESS;
    }

    util::buffer_printf(&format!("{}\r\n", util::bytes_to_hex(&buff)));
    SUCCESS
}

pub fn register_commands() {
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "aes",
        description: "use the hardware crypto engine",
        routine: cmd_aes,
    });
}
