//! Software AES-128/192/256 in CBC mode plus the legacy platform API from
//! `plat-*/aes.c` and `includes/aes.h`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
pub const AES_128_CBC_IV_SIZE: usize = 16;
pub const AES_128_CBC_BLOCK_SIZE: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AesKeyType {
    Custom = 0,
    Gid = 1,
    Uid = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AesKeyLen {
    Aes128 = 0,
    Aes192 = 1,
    Aes256 = 2,
}

impl AesKeyLen {
    pub fn bytes(self) -> usize {
        match self {
            AesKeyLen::Aes128 => 16,
            AesKeyLen::Aes192 => 24,
            AesKeyLen::Aes256 => 32,
        }
    }
    pub fn rounds(self) -> usize {
        match self {
            AesKeyLen::Aes128 => 10,
            AesKeyLen::Aes192 => 12,
            AesKeyLen::Aes256 => 14,
        }
    }
}

const SBOX: [u8; 256] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
];

const INV_SBOX: [u8; 256] = {
    let mut s = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        s[SBOX[i] as usize] = i as u8;
        i += 1;
    }
    s
};

const RCON: [u8; 11] = [0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36];

pub struct Aes {
    round_keys: [[u8; 16]; 15],
    rounds: usize,
}

impl Aes {
    pub fn new(key: &[u8], key_len: AesKeyLen) -> Self {
        assert!(key.len() >= key_len.bytes());
        let nk = key_len.bytes() / 4;
        let nr = key_len.rounds();
        let mut w = [[0u8; 4]; 60];
        for i in 0..nk {
            w[i].copy_from_slice(&key[i * 4..i * 4 + 4]);
        }
        for i in nk..4 * (nr + 1) {
            let mut temp = w[i - 1];
            if i % nk == 0 {
                temp = [
                    SBOX[temp[1] as usize] ^ RCON[i / nk],
                    SBOX[temp[2] as usize],
                    SBOX[temp[3] as usize],
                    SBOX[temp[0] as usize],
                ];
            } else if nk > 6 && i % nk == 4 {
                temp = [
                    SBOX[temp[0] as usize],
                    SBOX[temp[1] as usize],
                    SBOX[temp[2] as usize],
                    SBOX[temp[3] as usize],
                ];
            }
            for j in 0..4 {
                w[i][j] = w[i - nk][j] ^ temp[j];
            }
        }
        let mut round_keys = [[0u8; 16]; 15];
        for r in 0..=nr {
            for c in 0..4 {
                round_keys[r][c * 4..c * 4 + 4].copy_from_slice(&w[r * 4 + c]);
            }
        }
        Aes { round_keys, rounds: nr }
    }

    fn add_round_key(&self, state: &mut [u8; 16], round: usize) {
        for i in 0..16 {
            state[i] ^= self.round_keys[round][i];
        }
    }

    fn sub_bytes(state: &mut [u8; 16]) {
        for b in state.iter_mut() {
            *b = SBOX[*b as usize];
        }
    }
    fn inv_sub_bytes(state: &mut [u8; 16]) {
        for b in state.iter_mut() {
            *b = INV_SBOX[*b as usize];
        }
    }
    fn shift_rows(state: &mut [u8; 16]) {
        // state is column-major
        let s = *state;
        for r in 1..4 {
            for c in 0..4 {
                state[r + c * 4] = s[r + ((c + r) % 4) * 4];
            }
        }
    }
    fn inv_shift_rows(state: &mut [u8; 16]) {
        let s = *state;
        for r in 1..4 {
            for c in 0..4 {
                state[r + c * 4] = s[r + ((c + 4 - r) % 4) * 4];
            }
        }
    }
    fn mix_columns(state: &mut [u8; 16]) {
        for c in 0..4 {
            let i = c * 4;
            let a = state[i];
            let b = state[i + 1];
            let c2 = state[i + 2];
            let d = state[i + 3];
            let mul = |x: u8, n: u8| -> u8 {
                let mut r = 0u8;
                let mut a = x;
                let mut n = n;
                while n != 0 {
                    if n & 1 != 0 {
                        r ^= a;
                    }
                    let hi = a & 0x80;
                    a <<= 1;
                    if hi != 0 {
                        a ^= 0x1b;
                    }
                    n >>= 1;
                }
                r
            };
            state[i] = mul(a, 2) ^ mul(b, 3) ^ c2 ^ d;
            state[i + 1] = a ^ mul(b, 2) ^ mul(c2, 3) ^ d;
            state[i + 2] = a ^ b ^ mul(c2, 2) ^ mul(d, 3);
            state[i + 3] = mul(a, 3) ^ b ^ c2 ^ mul(d, 2);
        }
    }
    fn inv_mix_columns(state: &mut [u8; 16]) {
        for c in 0..4 {
            let i = c * 4;
            let a = state[i];
            let b = state[i + 1];
            let c2 = state[i + 2];
            let d = state[i + 3];
            let mul = |x: u8, n: u8| -> u8 {
                let mut r = 0u8;
                let mut a = x;
                let mut n = n;
                while n != 0 {
                    if n & 1 != 0 {
                        r ^= a;
                    }
                    let hi = a & 0x80;
                    a <<= 1;
                    if hi != 0 {
                        a ^= 0x1b;
                    }
                    n >>= 1;
                }
                r
            };
            state[i] = mul(a, 14) ^ mul(b, 11) ^ mul(c2, 13) ^ mul(d, 9);
            state[i + 1] = mul(a, 9) ^ mul(b, 14) ^ mul(c2, 11) ^ mul(d, 13);
            state[i + 2] = mul(a, 13) ^ mul(b, 9) ^ mul(c2, 14) ^ mul(d, 11);
            state[i + 3] = mul(a, 11) ^ mul(b, 13) ^ mul(c2, 9) ^ mul(d, 14);
        }
    }

    pub fn encrypt_block(&self, block: &mut [u8; 16]) {
        self.add_round_key(block, 0);
        for round in 1..self.rounds {
            Self::sub_bytes(block);
            Self::shift_rows(block);
            Self::mix_columns(block);
            self.add_round_key(block, round);
        }
        Self::sub_bytes(block);
        Self::shift_rows(block);
        self.add_round_key(block, self.rounds);
    }

    pub fn decrypt_block(&self, block: &mut [u8; 16]) {
        self.add_round_key(block, self.rounds);
        for round in (1..self.rounds).rev() {
            Self::inv_shift_rows(block);
            Self::inv_sub_bytes(block);
            self.add_round_key(block, round);
            Self::inv_mix_columns(block);
        }
        Self::inv_shift_rows(block);
        Self::inv_sub_bytes(block);
        self.add_round_key(block, 0);
    }

    pub fn encrypt_cbc(&self, data: &mut [u8], iv: Option<&[u8]>) {
        let mut prev = [0u8; 16];
        if let Some(iv) = iv {
            prev.copy_from_slice(&iv[..16]);
        }
        let mut off = 0;
        while off + 16 <= data.len() {
            for i in 0..16 {
                data[off + i] ^= prev[i];
            }
            let mut block = [0u8; 16];
            block.copy_from_slice(&data[off..off + 16]);
            self.encrypt_block(&mut block);
            data[off..off + 16].copy_from_slice(&block);
            prev = block;
            off += 16;
        }
    }

    pub fn decrypt_cbc(&self, data: &mut [u8], iv: Option<&[u8]>) {
        let mut prev = [0u8; 16];
        if let Some(iv) = iv {
            prev.copy_from_slice(&iv[..16]);
        }
        let mut off = 0;
        while off + 16 <= data.len() {
            let mut cur = [0u8; 16];
            cur.copy_from_slice(&data[off..off + 16]);
            let mut block = cur;
            self.decrypt_block(&mut block);
            for i in 0..16 {
                data[off + i] = block[i] ^ prev[i];
            }
            prev = cur;
            off += 16;
        }
    }
}

pub fn encrypt_block_raw(key: &[u8], key_len: AesKeyLen, block: &mut [u8; 16]) {
    Aes::new(key, key_len).encrypt_block(block);
}
pub fn decrypt_block_raw(key: &[u8], key_len: AesKeyLen, block: &mut [u8; 16]) {
    Aes::new(key, key_len).decrypt_block(block);
}

/// Port of the hardware-facing `aes_*` helpers. Without the SoC crypto
/// engine these use the software implementation; UID/GID keys are represented
/// by a fixed device-independent placeholder for host builds.
static mut KEY_835: [u8; 16] = [0x01; 16];
static mut KEY_89B: [u8; 16] = [
    0x18, 0x3E, 0x99, 0x67, 0x6B, 0xB0, 0x3C, 0x54, 0x6F, 0xA4, 0x68, 0xF5, 0x1C, 0x0C, 0xBD, 0x49,
];
static mut KEY_836: [u8; 16] = [
    0x00, 0xE5, 0xA0, 0xE6, 0x52, 0x6F, 0xAE, 0x66, 0xC5, 0xC1, 0xC6, 0xD4, 0xF1, 0x6D, 0x61, 0x80,
];
static mut KEY_838: [u8; 16] = [
    0x8C, 0x83, 0x18, 0xA2, 0x7D, 0x7F, 0x03, 0x07, 0x17, 0xD2, 0xB8, 0xFC, 0x55, 0x14, 0xF8, 0xE1,
];
static mut KEY_IMG2_VERIFY: [u8; 16] = [
    0xCD, 0xF3, 0x45, 0xB3, 0x12, 0xE7, 0x48, 0x85, 0x8B, 0xBE, 0x21, 0x47, 0xF0, 0xE5, 0x80, 0x88,
];
const IMG2_VERIFY_IV: [u8; 16] = [
    0x41, 0x70, 0x5D, 0x11, 0x6F, 0x98, 0x4B, 0x82, 0x9C, 0x6C, 0x99, 0xBB, 0xA5, 0xF1, 0x78, 0x69,
];

const UID_KEY: [u8; 16] = [
    0x80, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff,
];
const GID_KEY: [u8; 16] = [
    0x10, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76, 0x87, 0x98, 0xa9, 0xba, 0xcb, 0xdc, 0xed, 0xfe, 0x0f,
];

pub fn aes_setup() -> i32 {
    unsafe {
        // The original encrypts each generator with the UID key. Mirror this
        // with the software engine.
        for k in [&mut KEY_835, &mut KEY_89B, &mut KEY_836, &mut KEY_838] {
            let mut block = [0u8; 16];
            block.copy_from_slice(&*k);
            Aes::new(&UID_KEY, AesKeyLen::Aes128).encrypt_block(&mut block);
            k.copy_from_slice(&block);
        }
        let mut block = [0u8; 16];
        block.copy_from_slice(&KEY_IMG2_VERIFY);
        Aes::new(&UID_KEY, AesKeyLen::Aes128).encrypt_cbc(&mut block, Some(&IMG2_VERIFY_IV));
        KEY_IMG2_VERIFY = block;
    }
    0
}

fn resolve_key(key_type: AesKeyType, key: Option<&[u8]>, key_len: AesKeyLen) -> Option<([u8; 32], AesKeyLen)> {
    let mut buf = [0u8; 32];
    match key_type {
        AesKeyType::Custom => {
            let k = key?;
            let n = key_len.bytes();
            if k.len() < n {
                return None;
            }
            buf[..n].copy_from_slice(&k[..n]);
            Some((buf, key_len))
        }
        AesKeyType::Gid => {
            buf[..16].copy_from_slice(&GID_KEY);
            Some((buf, AesKeyLen::Aes128))
        }
        AesKeyType::Uid => {
            buf[..16].copy_from_slice(&UID_KEY);
            Some((buf, AesKeyLen::Aes128))
        }
    }
}

pub fn aes_encrypt(
    data: &mut [u8],
    key_type: AesKeyType,
    key: Option<&[u8]>,
    key_len: AesKeyLen,
    iv: Option<&[u8]>,
) {
    if let Some((k, kl)) = resolve_key(key_type, key, key_len) {
        Aes::new(&k[..kl.bytes()], kl).encrypt_cbc(data, iv);
    }
}

pub fn aes_decrypt(
    data: &mut [u8],
    key_type: AesKeyType,
    key: Option<&[u8]>,
    key_len: AesKeyLen,
    iv: Option<&[u8]>,
) {
    if let Some((k, kl)) = resolve_key(key_type, key, key_len) {
        Aes::new(&k[..kl.bytes()], kl).decrypt_cbc(data, iv);
    }
}

macro_rules! gen_key_fn {
    ($enc:ident, $dec:ident, $key:ident) => {
        pub fn $enc(data: &mut [u8], iv: Option<&[u8]>) {
            let k = unsafe { $key };
            aes_encrypt(data, AesKeyType::Custom, Some(&k), AesKeyLen::Aes128, iv);
        }
        pub fn $dec(data: &mut [u8], iv: Option<&[u8]>) {
            let k = unsafe { $key };
            aes_decrypt(data, AesKeyType::Custom, Some(&k), AesKeyLen::Aes128, iv);
        }
    };
}

gen_key_fn!(aes_835_encrypt, aes_835_decrypt, KEY_835);
gen_key_fn!(aes_89b_encrypt, aes_89b_decrypt, KEY_89B);
gen_key_fn!(aes_836_encrypt, aes_836_decrypt, KEY_836);
gen_key_fn!(aes_838_encrypt, aes_838_decrypt, KEY_838);

// C spellings retained for callers ported from the hardware AES drivers.
pub fn aes_89B_encrypt(data: &mut [u8], iv: Option<&[u8]>) {
    aes_89b_encrypt(data, iv);
}
pub fn aes_89B_decrypt(data: &mut [u8], iv: Option<&[u8]>) {
    aes_89b_decrypt(data, iv);
}

pub fn aes_835_unwrap_key(out_buf: &mut [u8], in_buf: &[u8], iv: Option<&[u8]>) -> i32 {
    let k = unsafe { KEY_835 };
    crate::aes_wrap::aes_unwrap_key(&k, AesKeyLen::Aes128, iv, out_buf, in_buf)
}

pub fn aes_img2verify_encrypt(data: &mut [u8], iv: Option<&[u8]>) {
    let k = unsafe { KEY_IMG2_VERIFY };
    aes_encrypt(data, AesKeyType::Custom, Some(&k), AesKeyLen::Aes128, iv);
}
pub fn aes_img2verify_decrypt(data: &mut [u8], iv: Option<&[u8]>) {
    let k = unsafe { KEY_IMG2_VERIFY };
    aes_decrypt(data, AesKeyType::Custom, Some(&k), AesKeyLen::Aes128, iv);
}
