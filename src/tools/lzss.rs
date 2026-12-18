//! Port of xpwn's `lzss.c`: Adler-32 variant, LZSS decompressor and the exact
//! Okumura-style LZSS encoder.

use crate::util::adler32;

const BASE: u64 = 65521;
const NMAX: usize = 5000;

const N: usize = 4096;
const F: usize = 18;
const THRESHOLD: usize = 2;
const NIL: i32 = N as i32;

/// xpwn's `lzadler32`.
pub fn lzadler32(buf: &[u8]) -> u32 {
    // util::adler32 is the same zlib-compatible Adler-32 with the same
    // NMAX chunking, but keep the explicit constants here as documentation.
    let _ = (BASE, NMAX);
    adler32(buf)
}

/// Decompress an LZSS stream into `dst`.
///
/// Returns the number of bytes the stream would produce (which is normally
/// equal to what was stored in `dst`). If the stream would overflow `dst`,
/// the excess bytes are counted but not written; callers can detect that by
/// comparing the return value with `dst.len()`.
pub fn decompress_lzss(dst: &mut [u8], src: &[u8]) -> usize {
    let mut text_buf = [0u8; N + F - 1];
    for b in &mut text_buf[..N - F] {
        *b = b' ';
    }
    let mut r: usize = N - F;
    let mut flags: u32 = 0;
    let mut src_pos: usize = 0;
    let mut written: usize = 0;
    let mut produced: usize = 0;

    loop {
        flags >>= 1;
        if (flags & 0x100) == 0 {
            if src_pos >= src.len() {
                break;
            }
            let c = src[src_pos];
            src_pos += 1;
            flags = c as u32 | 0xFF00;
        }
        if (flags & 1) != 0 {
            if src_pos >= src.len() {
                break;
            }
            let c = src[src_pos];
            src_pos += 1;
            if written < dst.len() {
                dst[written] = c;
                written += 1;
            }
            produced += 1;
            text_buf[r] = c;
            r = (r + 1) & (N - 1);
        } else {
            if src_pos >= src.len() {
                break;
            }
            let mut i = src[src_pos] as usize;
            src_pos += 1;
            if src_pos >= src.len() {
                break;
            }
            let j = src[src_pos] as usize;
            src_pos += 1;
            i |= (j & 0xF0) << 4;
            let count = (j & 0x0F) + THRESHOLD;
            for k in 0..=count {
                let c = text_buf[(i + k) & (N - 1)];
                if written < dst.len() {
                    dst[written] = c;
                    written += 1;
                }
                produced += 1;
                text_buf[r] = c;
                r = (r + 1) & (N - 1);
            }
        }
    }
    produced
}

/// Convenience wrapper returning the decompressed bytes, using `expected_len`
/// as the destination buffer size.
pub fn decompress_lzss_to_vec(src: &[u8], expected_len: usize) -> (Vec<u8>, usize) {
    let mut out = vec![0u8; expected_len];
    let n = decompress_lzss(&mut out, src);
    (out, n)
}

struct EncodeState {
    lchild: [i32; N + 257],
    rchild: [i32; N + 257],
    parent: [i32; N + 257],
    text_buf: [u8; N + F - 1],
    match_position: i32,
    match_length: i32,
}

impl EncodeState {
    fn new() -> Self {
        let mut sp = EncodeState {
            lchild: [0; N + 257],
            rchild: [0; N + 257],
            parent: [0; N + 257],
            text_buf: [0; N + F - 1],
            match_position: 0,
            match_length: 0,
        };
        for b in &mut sp.text_buf[..N - F] {
            *b = b' ';
        }
        for i in (N + 1)..=(N + 256) {
            sp.rchild[i] = NIL;
        }
        for i in 0..N {
            sp.parent[i] = NIL;
        }
        sp
    }

    fn insert_node(&mut self, r: usize) {
        let mut cmp: i32 = 1;
        let key_r = r;
        let mut p: i32 = (N + 1) as i32 + self.text_buf[key_r] as i32;
        self.rchild[r] = NIL;
        self.lchild[r] = NIL;
        self.match_length = 0;
        loop {
            if cmp >= 0 {
                let rp = self.rchild[p as usize];
                if rp != NIL {
                    p = rp;
                } else {
                    self.rchild[p as usize] = r as i32;
                    self.parent[r] = p;
                    return;
                }
            } else {
                let lp = self.lchild[p as usize];
                if lp != NIL {
                    p = lp;
                } else {
                    self.lchild[p as usize] = r as i32;
                    self.parent[r] = p;
                    return;
                }
            }
            let p_idx = p as usize;
            let mut i = 1usize;
            while i < F {
                let d = self.text_buf[key_r + i] as i32 - self.text_buf[p_idx + i] as i32;
                cmp = d;
                if d != 0 {
                    break;
                }
                i += 1;
            }
            if i as i32 > self.match_length {
                self.match_position = p;
                self.match_length = i as i32;
                if i >= F {
                    break;
                }
            }
        }
        // Replace p with r.
        let p_idx = p as usize;
        self.parent[r] = self.parent[p_idx];
        self.lchild[r] = self.lchild[p_idx];
        self.rchild[r] = self.rchild[p_idx];
        let lp = self.lchild[p_idx] as usize;
        if lp < self.parent.len() {
            self.parent[lp] = r as i32;
        }
        let rp = self.rchild[p_idx] as usize;
        if rp < self.parent.len() {
            self.parent[rp] = r as i32;
        }
        let pp = self.parent[p_idx] as usize;
        if self.rchild[pp] == p {
            self.rchild[pp] = r as i32;
        } else {
            self.lchild[pp] = r as i32;
        }
        self.parent[p_idx] = NIL;
    }

    fn delete_node(&mut self, p: i32) {
        if p < 0 || p as usize >= self.parent.len() {
            return;
        }
        let p_idx = p as usize;
        if self.parent[p_idx] == NIL {
            return;
        }
        let mut q: i32;
        if self.rchild[p_idx] == NIL {
            q = self.lchild[p_idx];
        } else if self.lchild[p_idx] == NIL {
            q = self.rchild[p_idx];
        } else {
            q = self.lchild[p_idx];
            if self.rchild[q as usize] != NIL {
                loop {
                    let next = self.rchild[q as usize];
                    if next == NIL {
                        break;
                    }
                    q = next;
                }
                let q_idx = q as usize;
                let qp = self.parent[q_idx] as usize;
                let ql = self.lchild[q_idx] as usize;
                self.rchild[qp] = self.lchild[q_idx];
                self.parent[ql] = qp as i32;
                self.lchild[q_idx] = self.lchild[p_idx];
                self.parent[self.lchild[p_idx] as usize] = q;
            }
            let q_idx = q as usize;
            self.rchild[q_idx] = self.rchild[p_idx];
            self.parent[self.rchild[p_idx] as usize] = q;
        }
        if q < 0 || q as usize >= self.parent.len() {
            self.parent[p_idx] = NIL;
            return;
        }
        let q_idx = q as usize;
        self.parent[q_idx] = self.parent[p_idx];
        let pp = self.parent[p_idx] as usize;
        if self.rchild[pp] == p {
            self.rchild[pp] = q;
        } else {
            self.lchild[pp] = q;
        }
        self.parent[p_idx] = NIL;
    }
}

/// Compress `src` into `dst`, matching the original `compress_lzss` byte for
/// byte. Returns `Some(bytes_written)` or `None` when the input is empty or
/// the destination buffer is too small.
pub fn compress_lzss(dst: &mut [u8], src: &[u8]) -> Option<usize> {
    let mut sp = EncodeState::new();

    let mut code_buf = [0u8; 17];
    code_buf[0] = 0;
    let mut code_buf_ptr: usize = 1;
    let mut mask: u8 = 1;

    let mut s: usize = 0;
    let mut r: usize = (N - F) as usize;

    let mut len: usize = 0;
    while len < F && len < src.len() {
        sp.text_buf[r + len] = src[len];
        len += 1;
    }
    if len == 0 {
        return None;
    }
    let mut src_pos = len;

    for i in 1..=F {
        sp.insert_node(r - i);
    }
    sp.insert_node(r);

    let mut dst_pos = 0usize;

    loop {
        if sp.match_length > len as i32 {
            sp.match_length = len as i32;
        }
        if sp.match_length <= THRESHOLD as i32 {
            sp.match_length = 1;
            code_buf[0] |= mask;
            code_buf[code_buf_ptr] = sp.text_buf[r];
            code_buf_ptr += 1;
        } else {
            let mp = sp.match_position;
            code_buf[code_buf_ptr] = (mp as u8) & 0xff;
            code_buf_ptr += 1;
            code_buf[code_buf_ptr] =
                (((mp >> 4) & 0xF0) as u8) | ((sp.match_length - (THRESHOLD as i32 + 1)) as u8);
            code_buf_ptr += 1;
        }

        mask = mask.wrapping_shl(1);
        if mask == 0 {
            for i in 0..code_buf_ptr {
                if dst_pos < dst.len() {
                    dst[dst_pos] = code_buf[i];
                    dst_pos += 1;
                } else {
                    return None;
                }
            }
            code_buf[0] = 0;
            code_buf_ptr = 1;
            mask = 1;
        }

        let last_match_length = sp.match_length;
        let mut i: i32 = 0;
        while i < last_match_length && src_pos < src.len() {
            sp.delete_node(s as i32);
            let c = src[src_pos];
            src_pos += 1;
            sp.text_buf[s] = c;
            if s < F - 1 {
                sp.text_buf[s + N] = c;
            }
            s = (s + 1) & (N - 1);
            r = (r + 1) & (N - 1);
            sp.insert_node(r);
            i += 1;
        }
        while i < last_match_length {
            sp.delete_node(s as i32);
            s = (s + 1) & (N - 1);
            r = (r + 1) & (N - 1);
            len = len.wrapping_sub(1);
            if len != 0 {
                sp.insert_node(r);
            }
            i += 1;
        }
        if len == 0 {
            break;
        }
    }

    if code_buf_ptr > 1 {
        for i in 0..code_buf_ptr {
            if dst_pos < dst.len() {
                dst[dst_pos] = code_buf[i];
                dst_pos += 1;
            } else {
                return None;
            }
        }
    }
    Some(dst_pos)
}

/// Compress `src` into a newly allocated buffer, using the original C code's
/// `2 * src.len()` output capacity.
pub fn compress_lzss_to_vec(src: &[u8]) -> Option<Vec<u8>> {
    let cap = src.len().checked_mul(2)?;
    let mut out = vec![0u8; cap];
    let n = compress_lzss(&mut out, src)?;
    out.truncate(n);
    Some(out)
}

pub fn compress(src: &[u8]) -> Option<Vec<u8>> {
    compress_lzss_to_vec(src)
}

pub fn decompress(src: &[u8], expected_len: usize) -> Option<Vec<u8>> {
    let mut out = vec![0u8; expected_len];
    let produced = decompress_lzss(&mut out, src);
    if produced == expected_len {
        Some(out)
    } else {
        None
    }
}

// Re-export the Comp/LZSS container helpers from this module as well, so
// `tools::lzss::create_abstract_file_from_comp` and friends are available to
// callers that group the format under `lzss`.
pub use crate::tools::lzssfile::{
    create_abstract_file_from_comp, duplicate_comp_file, CompFile, COMP_HEADER_SIZE,
    COMP_SIGNATURE, LZSS_SIGNATURE,
};
