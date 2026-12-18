//! SHA-1 (port of `sha1.c`, originally by Steve Reid, public domain).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
#[derive(Clone)]
pub struct Sha1Ctx {
    pub state: [u32; 5],
    pub count: [u32; 2],
    pub buffer: [u8; 64],
}

impl Default for Sha1Ctx {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha1Ctx {
    pub fn new() -> Self {
        let mut c = Sha1Ctx {
            state: [0; 5],
            count: [0; 2],
            buffer: [0; 64],
        };
        c.init();
        c
    }

    pub fn init(&mut self) {
        self.state = [
            0x67452301,
            0xEFCDAB89,
            0x98BADCFE,
            0x10325476,
            0xC3D2E1F0,
        ];
        self.count = [0, 0];
        self.buffer = [0; 64];
    }

    pub fn update(&mut self, data: &[u8]) {
        let mut j = ((self.count[0] >> 3) & 63) as usize;
        let len = data.len() as u32;
        let old = self.count[0];
        self.count[0] = self.count[0].wrapping_add(len << 3);
        if self.count[0] < (len << 3) {
            self.count[1] = self.count[1].wrapping_add(1);
        }
        self.count[1] = self.count[1].wrapping_add(len >> 29);

        let mut i = 0usize;
        if j + data.len() > 63 {
            let take = 64 - j;
            self.buffer[j..64].copy_from_slice(&data[..take]);
            transform(&mut self.state, &self.buffer);
            i = take;
            while i + 63 < data.len() {
                let mut block = [0u8; 64];
                block.copy_from_slice(&data[i..i + 64]);
                transform(&mut self.state, &block);
                i += 64;
            }
            j = 0;
        }
        let _ = j;
        let remaining = data.len() - i;
        if remaining > 0 {
            // When the first branch was taken j == 0, otherwise j is the
            // original offset. Recompute destination based on count.
            let dest = if i == 0 {
                ((old >> 3) & 63) as usize
            } else {
                0
            };
            self.buffer[dest..dest + remaining].copy_from_slice(&data[i..]);
        }
    }

    pub fn finalize(&mut self, digest: &mut [u8; 20]) {
        let mut finalcount = [0u8; 8];
        for i in 0..8 {
            let word = self.count[if i >= 4 { 0 } else { 1 }];
            finalcount[i] = ((word >> ((3 - (i & 3)) * 8)) & 255) as u8;
        }
        self.update(&[0x80]);
        while (self.count[0] & 504) != 448 {
            self.update(&[0]);
        }
        self.update(&finalcount);
        for i in 0..20 {
            digest[i] = ((self.state[i >> 2] >> ((3 - (i & 3)) * 8)) & 255) as u8;
        }
        self.buffer = [0; 64];
        self.state = [0; 5];
        self.count = [0; 2];
        let dummy = [0u8; 64];
        transform(&mut self.state, &dummy);
    }
}

pub fn sha1_transform(state: &mut [u32; 5], block: &[u8; 64]) {
    transform(state, block);
}

fn transform(state: &mut [u32; 5], buffer: &[u8; 64]) {
    let mut block = [0u32; 16];
    for i in 0..16 {
        block[i] = u32::from_be_bytes([
            buffer[i * 4],
            buffer[i * 4 + 1],
            buffer[i * 4 + 2],
            buffer[i * 4 + 3],
        ]);
    }
    let mut a = state[0];
    let mut b = state[1];
    let mut c = state[2];
    let mut d = state[3];
    let mut e = state[4];

    for i in 0..80 {
        let w = if i < 16 {
            block[i]
        } else {
            let v = block[(i + 13) & 15]
                ^ block[(i + 8) & 15]
                ^ block[(i + 2) & 15]
                ^ block[i & 15];
            block[i & 15] = v.rotate_left(1);
            block[i & 15]
        };
        let (f, k) = match i {
            0..=19 => ((b & (c ^ d)) ^ d, 0x5A827999u32),
            20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
            40..=59 => (((b | c) & d) | (b & c), 0x8F1BBCDC),
            _ => (b ^ c ^ d, 0xCA62C1D6),
        };
        let temp = a
            .rotate_left(5)
            .wrapping_add(f)
            .wrapping_add(e)
            .wrapping_add(k)
            .wrapping_add(w);
        e = d;
        d = c;
        c = b.rotate_left(30);
        b = a;
        a = temp;
    }

    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
}

/// Convenience one-shot digest.
pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut ctx = Sha1Ctx::new();
    ctx.update(data);
    let mut out = [0u8; 20];
    ctx.finalize(&mut out);
    out
}

/// C-style API wrappers retained for callers used to the original names.
pub fn sha1_init(context: &mut Sha1Ctx) {
    context.init();
}
pub fn sha1_update(context: &mut Sha1Ctx, data: &[u8]) {
    context.update(data);
}
pub fn sha1_final(digest: &mut [u8; 20], context: &mut Sha1Ctx) {
    context.finalize(digest);
}
