//! AES key wrap/unwrap (RFC 3394), ported from `aes_wrap.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::aes::{decrypt_block_raw, encrypt_block_raw, AesKeyLen};

const DEFAULT_IV: [u8; 8] = [0xA6; 8];

pub fn aes_wrap_key(
    key: &[u8],
    key_len: AesKeyLen,
    iv: Option<&[u8]>,
    out: &mut [u8],
    input: &[u8],
) -> i32 {
    let in_len = input.len();
    let iv = iv.unwrap_or(&DEFAULT_IV);
    let mut a = [0u8; 16];
    a[..8].copy_from_slice(&iv[..8]);
    if out.len() < in_len + 8 {
        return 0;
    }
    out[8..8 + in_len].copy_from_slice(input);
    for j in 0..=5u32 {
        let mut xor = (in_len as u32 * j) / 8;
        for i in 1..=(in_len / 8) {
            xor = xor.wrapping_add(1);
            let r = i * 8;
            a[8..16].copy_from_slice(&out[r..r + 8]);
            encrypt_block_raw(key, key_len, &mut a);
            let t = xor.to_be_bytes();
            a[4] ^= t[0];
            a[5] ^= t[1];
            a[6] ^= t[2];
            a[7] ^= t[3];
            out[r..r + 8].copy_from_slice(&a[8..16]);
        }
    }
    out[..8].copy_from_slice(&a[..8]);
    (in_len + 8) as i32
}

pub fn aes_unwrap_key(
    key: &[u8],
    key_len: AesKeyLen,
    iv: Option<&[u8]>,
    out: &mut [u8],
    input: &[u8],
) -> i32 {
    if input.len() < 8 || input.len() % 8 != 0 {
        return 0;
    }
    let in_len = input.len() - 8;
    let mut a = [0u8; 16];
    a[..8].copy_from_slice(&input[..8]);
    out[..in_len].copy_from_slice(&input[8..8 + in_len]);
    for j in 0..=5u32 {
        let mut xor = (6 - j) * (in_len as u32 / 8);
        for i in 1..=(in_len / 8) {
            let t = xor.to_be_bytes();
            if xor > 0xff {
                a[4] ^= t[0];
                a[5] ^= t[1];
                a[6] ^= t[2];
            }
            a[7] ^= t[3];
            let r = in_len - i * 8;
            a[8..16].copy_from_slice(&out[r..r + 8]);
            decrypt_block_raw(key, key_len, &mut a);
            out[r..r + 8].copy_from_slice(&a[8..16]);
            xor = xor.wrapping_sub(1);
        }
    }
    let iv = iv.unwrap_or(&DEFAULT_IV);
    if out[..8] != iv[..8] {
        return 0;
    }
    in_len as i32
}
