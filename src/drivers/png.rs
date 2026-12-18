//! Pure-Rust replacement for the `stb_image` functionality used by OpeniBoot.
//!
//! The original bundled `stb_image.c` only ever handles small PNG images on
//! device.  This module provides a self-contained PNG decoder (zlib/DEFLATE
//! inflater, PNG scanline filters, palette/tRNS and Adam7 interlacing).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::alloc::sync::Mutex;
use crate::alloc::sync::OnceLock;

#[derive(Clone, Debug)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub components: usize,
    pub pixels: Vec<u8>,
}

fn failure() -> &'static Mutex<Option<&'static str>> {
    static F: OnceLock<Mutex<Option<&'static str>>> = OnceLock::new();
    F.get_or_init(|| Mutex::new(None))
}

fn set_failure(msg: &'static str) -> Option<Image> {
    if let Ok(mut f) = failure().lock() {
        *f = Some(msg);
    }
    None
}

/// Port of `stbi_failure_reason()`. Returns an empty string when the last
/// decode succeeded.
pub fn stbi_failure_reason() -> &'static str {
    failure()
        .lock()
        .ok()
        .and_then(|f| *f)
        .unwrap_or("")
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bitbuf: u32,
    bitcnt: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        BitReader {
            data,
            pos: 0,
            bitbuf: 0,
            bitcnt: 0,
        }
    }

    fn read_bits(&mut self, n: u32) -> Option<u32> {
        while self.bitcnt < n {
            let b = *self.data.get(self.pos)?;
            self.pos += 1;
            self.bitbuf |= (b as u32) << self.bitcnt;
            self.bitcnt += 8;
        }
        let mask = if n == 0 { 0 } else { (1u32 << n) - 1 };
        let v = self.bitbuf & mask;
        self.bitbuf >>= n;
        self.bitcnt -= n;
        Some(v)
    }

    fn read_bit(&mut self) -> Option<u32> {
        if self.bitcnt == 0 {
            let b = *self.data.get(self.pos)?;
            self.pos += 1;
            self.bitbuf = b as u32;
            self.bitcnt = 8;
        }
        let v = self.bitbuf & 1;
        self.bitbuf >>= 1;
        self.bitcnt -= 1;
        Some(v)
    }

    fn align_byte(&mut self) {
        self.bitbuf = 0;
        self.bitcnt = 0;
    }

}

struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn build(lengths: &[u8]) -> Option<Self> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            if l as usize >= 16 {
                return None;
            }
            if l != 0 {
                counts[l as usize] += 1;
            }
        }
        // Check for oversubscribed tree.
        let mut left: i32 = 1;
        for len in 1..16 {
            left <<= 1;
            left -= counts[len] as i32;
            if left < 0 {
                return None;
            }
        }
        let mut offsets = [0u16; 16];
        for len in 1..15 {
            offsets[len + 1] = offsets[len] + counts[len];
        }
        let total: usize = counts.iter().map(|&c| c as usize).sum();
        let mut symbols = vec![0u16; total];
        let mut next = offsets;
        for (sym, &l) in lengths.iter().enumerate() {
            if l != 0 {
                let idx = next[l as usize] as usize;
                if idx >= symbols.len() {
                    return None;
                }
                symbols[idx] = sym as u16;
                next[l as usize] += 1;
            }
        }
        Some(Huffman { counts, symbols })
    }

    fn decode(&self, br: &mut BitReader) -> Option<u16> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: i32 = 0;
        for len in 1..16 {
            code |= br.read_bit()? as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                let i = (index + (code - first)) as usize;
                return self.symbols.get(i).copied();
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
    131, 163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
    13, 13,
];

fn fixed_trees() -> (Huffman, Huffman) {
    let mut lit = [0u8; 288];
    for i in 0..144 {
        lit[i] = 8;
    }
    for i in 144..256 {
        lit[i] = 9;
    }
    for i in 256..280 {
        lit[i] = 7;
    }
    for i in 280..288 {
        lit[i] = 8;
    }
    let dist = [5u8; 32];
    (
        Huffman::build(&lit).unwrap(),
        Huffman::build(&dist).unwrap(),
    )
}

fn inflate_block(
    br: &mut BitReader,
    out: &mut Vec<u8>,
    lit: &Huffman,
    dist: &Huffman,
) -> Option<()> {
    loop {
        let sym = lit.decode(br)?;
        if sym < 256 {
            out.push(sym as u8);
        } else if sym == 256 {
            return Some(());
        } else if sym <= 285 {
            let li = (sym - 257) as usize;
            let len = LEN_BASE[li] as usize + br.read_bits(LEN_EXTRA[li] as u32)? as usize;
            let dsym = dist.decode(br)? as usize;
            if dsym >= 30 {
                return None;
            }
            let d = DIST_BASE[dsym] as usize + br.read_bits(DIST_EXTRA[dsym] as u32)? as usize;
            if d == 0 || d > out.len() {
                return None;
            }
            for _ in 0..len {
                let b = out[out.len() - d];
                out.push(b);
            }
        } else {
            return None;
        }
    }
}

fn inflate_dynamic(br: &mut BitReader) -> Option<(Huffman, Huffman)> {
    let hlit = br.read_bits(5)? as usize + 257;
    let hdist = br.read_bits(5)? as usize + 1;
    let hclen = br.read_bits(4)? as usize + 4;
    if hlit > 286 || hdist > 32 {
        return None;
    }
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut cl_lens = [0u8; 19];
    for i in 0..hclen {
        cl_lens[ORDER[i]] = br.read_bits(3)? as u8;
    }
    let cl = Huffman::build(&cl_lens)?;
    let total = hlit + hdist;
    let mut lens = vec![0u8; total];
    let mut i = 0;
    while i < total {
        let sym = cl.decode(br)?;
        if sym < 16 {
            lens[i] = sym as u8;
            i += 1;
        } else if sym == 16 {
            if i == 0 {
                return None;
            }
            let prev = lens[i - 1];
            let rep = br.read_bits(2)? as usize + 3;
            for _ in 0..rep {
                if i >= total {
                    return None;
                }
                lens[i] = prev;
                i += 1;
            }
        } else if sym == 17 {
            let rep = br.read_bits(3)? as usize + 3;
            for _ in 0..rep {
                if i >= total {
                    return None;
                }
                lens[i] = 0;
                i += 1;
            }
        } else if sym == 18 {
            let rep = br.read_bits(7)? as usize + 11;
            for _ in 0..rep {
                if i >= total {
                    return None;
                }
                lens[i] = 0;
                i += 1;
            }
        } else {
            return None;
        }
    }
    let lit = Huffman::build(&lens[..hlit])?;
    let dist = Huffman::build(&lens[hlit..])?;
    Some((lit, dist))
}

fn inflate_zlib(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 6 {
        return None;
    }
    let cmf = data[0];
    let flg = data[1];
    if cmf & 0x0f != 8 {
        return None;
    }
    if (((cmf as u16) << 8) | flg as u16) % 31 != 0 {
        return None;
    }
    if flg & 0x20 != 0 {
        // Preset dictionary is not supported (and never used by PNG).
        return None;
    }
    let mut br = BitReader::new(&data[2..data.len() - 4]);
    let mut out = Vec::new();
    loop {
        let last = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => {
                br.align_byte();
                let len = br.read_bits(16)? as usize;
                let nlen = br.read_bits(16)? as usize;
                if (len ^ 0xffff) != nlen {
                    return None;
                }
                for _ in 0..len {
                    out.push(br.read_bits(8)? as u8);
                }
            }
            1 => {
                let (lit, dist) = fixed_trees();
                inflate_block(&mut br, &mut out, &lit, &dist)?;
            }
            2 => {
                let (lit, dist) = inflate_dynamic(&mut br)?;
                inflate_block(&mut br, &mut out, &lit, &dist)?;
            }
            _ => return None,
        }
        if last != 0 {
            break;
        }
    }
    let expected = u32::from_be_bytes([
        data[data.len() - 4],
        data[data.len() - 3],
        data[data.len() - 2],
        data[data.len() - 1],
    ]);
    if crate::util::adler32(&out) != expected {
        return None;
    }
    Some(out)
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i32 + b as i32 - c as i32;
    let pa = (p - a as i32).abs();
    let pb = (p - b as i32).abs();
    let pc = (p - c as i32).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn unfilter_row(
    filter: u8,
    row: &mut [u8],
    prev: &[u8],
    bpp: usize,
) -> Option<()> {
    match filter {
        0 => {}
        1 => {
            for i in bpp..row.len() {
                row[i] = row[i].wrapping_add(row[i - bpp]);
            }
        }
        2 => {
            for i in 0..row.len() {
                row[i] = row[i].wrapping_add(prev[i]);
            }
        }
        3 => {
            for i in 0..row.len() {
                let a = if i >= bpp { row[i - bpp] as u16 } else { 0 };
                let b = prev[i] as u16;
                row[i] = row[i].wrapping_add(((a + b) >> 1) as u8);
            }
        }
        4 => {
            for i in 0..row.len() {
                let a = if i >= bpp { row[i - bpp] } else { 0 };
                let b = prev[i];
                let c = if i >= bpp { prev[i - bpp] } else { 0 };
                row[i] = row[i].wrapping_add(paeth(a, b, c));
            }
        }
        _ => return None,
    }
    Some(())
}

fn unpack_row(
    raw: &[u8],
    w: usize,
    channels: usize,
    bitdepth: usize,
) -> Option<Vec<u16>> {
    let mut out = Vec::with_capacity(w * channels);
    if bitdepth == 8 {
        if raw.len() < w * channels {
            return None;
        }
        out.extend(raw[..w * channels].iter().map(|&b| b as u16));
    } else if bitdepth == 16 {
        if raw.len() < w * channels * 2 {
            return None;
        }
        for i in 0..w * channels {
            out.push(u16::from_be_bytes([raw[i * 2], raw[i * 2 + 1]]));
        }
    } else {
        let mask = (1u16 << bitdepth) - 1;
        let total_bits = w * channels * bitdepth;
        let need = (total_bits + 7) / 8;
        if raw.len() < need {
            return None;
        }
        let mut bit = 0usize;
        for _ in 0..w * channels {
            let byte = bit / 8;
            let shift = 8 - bitdepth - (bit % 8);
            let v = ((raw[byte] as u16) >> shift) & mask;
            out.push(v);
            bit += bitdepth;
        }
    }
    Some(out)
}

fn scale_sample(v: u16, bitdepth: usize) -> u8 {
    match bitdepth {
        8 => v as u8,
        16 => (v >> 8) as u8,
        1 => {
            if v != 0 {
                255
            } else {
                0
            }
        }
        2 => (v * 85) as u8,
        4 => (v * 17) as u8,
        _ => v as u8,
    }
}

pub fn load_image_from_memory(data: &[u8]) -> Option<Image> {
    if let Ok(mut f) = failure().lock() {
        *f = None;
    }
    decode_png(data)
}

fn decode_png(data: &[u8]) -> Option<Image> {
    const SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    if data.len() < 8 || data[..8] != SIG {
        return set_failure("not a PNG");
    }
    let mut pos = 8usize;
    let mut width = 0usize;
    let mut height = 0usize;
    let mut bitdepth = 0usize;
    let mut colortype = 0u8;
    let mut interlace = 0u8;
    let mut palette: Vec<[u8; 4]> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    let mut idat: Vec<u8> = Vec::new();
    let mut seen_ihdr = false;
    while pos + 8 <= data.len() {
        let len = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]])
            as usize;
        let ctype = &data[pos + 4..pos + 8];
        pos += 8;
        if pos.checked_add(len)?.checked_add(4)? > data.len() {
            return set_failure("truncated PNG chunk");
        }
        let chunk = &data[pos..pos + len];
        pos += len;
        // Skip CRC validation; OpeniBoot's decoders are tolerant of CRC
        // mismatches and only the decoded pixel data is used.
        pos += 4;
        match ctype {
            b"IHDR" => {
                if len != 13 {
                    return set_failure("bad IHDR");
                }
                width = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) as usize;
                height = u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]) as usize;
                bitdepth = chunk[8] as usize;
                colortype = chunk[9];
                if chunk[10] != 0 || chunk[11] != 0 {
                    return set_failure("unsupported PNG compression/filter");
                }
                interlace = chunk[12];
                if interlace > 1 {
                    return set_failure("unsupported PNG interlace");
                }
                seen_ihdr = true;
            }
            b"PLTE" => {
                if len % 3 != 0 {
                    return set_failure("bad PLTE");
                }
                palette.clear();
                for c in chunk.chunks(3) {
                    palette.push([c[0], c[1], c[2], 255]);
                }
            }
            b"tRNS" => {
                trns = chunk.to_vec();
            }
            b"IDAT" => {
                idat.extend_from_slice(chunk);
            }
            b"IEND" => break,
            _ => {}
        }
    }
    if !seen_ihdr || width == 0 || height == 0 {
        return set_failure("missing IHDR");
    }
    let channels = match colortype {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => return set_failure("invalid PNG color type"),
    };
    let valid_depth = match colortype {
        0 => matches!(bitdepth, 1 | 2 | 4 | 8 | 16),
        2 => matches!(bitdepth, 8 | 16),
        3 => matches!(bitdepth, 1 | 2 | 4 | 8),
        4 => matches!(bitdepth, 8 | 16),
        6 => matches!(bitdepth, 8 | 16),
        _ => false,
    };
    if !valid_depth {
        return set_failure("invalid PNG bit depth");
    }
    if colortype == 3 && palette.is_empty() {
        return set_failure("missing palette");
    }
    if idat.is_empty() {
        return set_failure("missing IDAT");
    }
    let raw_stream = match inflate_zlib(&idat) {
        Some(v) => v,
        None => return set_failure("bad zlib stream"),
    };

    // Expand tRNS into palette alpha or explicit transparent color.
    let mut trns_gray: Option<u16> = None;
    let mut trns_rgb: Option<[u16; 3]> = None;
    let mut has_trns = false;
    if !trns.is_empty() {
        match colortype {
            0 if trns.len() >= 2 => {
                trns_gray = Some(u16::from_be_bytes([trns[0], trns[1]]));
                has_trns = true;
            }
            2 if trns.len() >= 6 => {
                trns_rgb = Some([
                    u16::from_be_bytes([trns[0], trns[1]]),
                    u16::from_be_bytes([trns[2], trns[3]]),
                    u16::from_be_bytes([trns[4], trns[5]]),
                ]);
                has_trns = true;
            }
            3 => {
                for (i, &a) in trns.iter().enumerate() {
                    if let Some(p) = palette.get_mut(i) {
                        p[3] = a;
                    }
                }
                has_trns = true;
            }
            _ => {}
        }
    }
    let out_channels = match colortype {
        0 => {
            if has_trns {
                2
            } else {
                1
            }
        }
        2 => {
            if has_trns {
                4
            } else {
                3
            }
        }
        3 => {
            if has_trns {
                4
            } else {
                3
            }
        }
        4 => 2,
        6 => 4,
        _ => unreachable!(),
    };
    let mut pixels = vec![0u8; width.checked_mul(height)?.checked_mul(out_channels)?];
    let bpp_bytes = ((channels * bitdepth + 7) / 8).max(1);

    let passes: &[(usize, usize, usize, usize)] = if interlace == 1 {
        &[
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ]
    } else {
        &[(0, 0, 1, 1)]
    };
    let mut off = 0usize;
    for &(x0, y0, dx, dy) in passes {
        let pw = if width > x0 {
            (width - x0 + dx - 1) / dx
        } else {
            0
        };
        let ph = if height > y0 {
            (height - y0 + dy - 1) / dy
        } else {
            0
        };
        if pw == 0 || ph == 0 {
            continue;
        }
        let stride = (pw * channels * bitdepth + 7) / 8;
        let mut prev = vec![0u8; stride];
        for py in 0..ph {
            let filter = *raw_stream.get(off)?;
            off += 1;
            if off + stride > raw_stream.len() {
                return set_failure("truncated PNG scanline data");
            }
            let mut row = raw_stream[off..off + stride].to_vec();
            off += stride;
            if unfilter_row(filter, &mut row, &prev, bpp_bytes).is_none() {
                return set_failure("invalid PNG filter");
            }
            let samples = match unpack_row(&row, pw, channels, bitdepth) {
                Some(s) => s,
                None => return set_failure("bad scanline"),
            };
            prev = row;
            let y = y0 + py * dy;
            for px in 0..pw {
                let x = x0 + px * dx;
                let base = px * channels;
                let s = &samples[base..base + channels];
                let oi = (y * width + x) * out_channels;
                match colortype {
                    0 => {
                        let v = s[0];
                        pixels[oi] = scale_sample(v, bitdepth);
                        if out_channels == 2 {
                            pixels[oi + 1] = if Some(v) == trns_gray { 0 } else { 255 };
                        }
                    }
                    2 => {
                        pixels[oi] = scale_sample(s[0], bitdepth);
                        pixels[oi + 1] = scale_sample(s[1], bitdepth);
                        pixels[oi + 2] = scale_sample(s[2], bitdepth);
                        if out_channels == 4 {
                            let transparent = trns_rgb
                                .map(|t| t[0] == s[0] && t[1] == s[1] && t[2] == s[2])
                                .unwrap_or(false);
                            pixels[oi + 3] = if transparent { 0 } else { 255 };
                        }
                    }
                    3 => {
                        let idx = s[0] as usize;
                        let p = palette.get(idx).copied().unwrap_or([0, 0, 0, 255]);
                        pixels[oi] = p[0];
                        pixels[oi + 1] = p[1];
                        pixels[oi + 2] = p[2];
                        if out_channels == 4 {
                            pixels[oi + 3] = p[3];
                        }
                    }
                    4 => {
                        pixels[oi] = scale_sample(s[0], bitdepth);
                        pixels[oi + 1] = scale_sample(s[1], bitdepth);
                    }
                    6 => {
                        pixels[oi] = scale_sample(s[0], bitdepth);
                        pixels[oi + 1] = scale_sample(s[1], bitdepth);
                        pixels[oi + 2] = scale_sample(s[2], bitdepth);
                        pixels[oi + 3] = scale_sample(s[3], bitdepth);
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
    Some(Image {
        width,
        height,
        components: out_channels,
        pixels,
    })
}

/// Port of `stbi_load_from_memory` returning the decoded pixel buffer.
/// `req_comp` of 0 keeps the image's native component count; 1..=4 converts
/// the output to that number of channels.
pub fn stbi_load_from_memory(data: &[u8], req_comp: i32) -> Option<Vec<u8>> {
    let img = load_image_from_memory(data)?;
    if req_comp <= 0 || req_comp as usize == img.components {
        return Some(img.pixels);
    }
    convert_components(&img, req_comp as usize)
}

fn convert_components(img: &Image, req: usize) -> Option<Vec<u8>> {
    if req == 0 || req > 4 {
        return None;
    }
    let n = img.components;
    let count = img.width * img.height;
    let mut out = vec![0u8; count * req];
    for i in 0..count {
        let s = &img.pixels[i * n..i * n + n];
        let (r, g, b, a) = match n {
            1 => (s[0], s[0], s[0], 255),
            2 => (s[0], s[0], s[0], s[1]),
            3 => (s[0], s[1], s[2], 255),
            4 => (s[0], s[1], s[2], s[3]),
            _ => (0, 0, 0, 255),
        };
        let o = &mut out[i * req..i * req + req];
        match req {
            1 => o[0] = r,
            2 => {
                o[0] = r;
                o[1] = a;
            }
            3 => {
                o[0] = r;
                o[1] = g;
                o[2] = b;
            }
            4 => {
                o[0] = r;
                o[1] = g;
                o[2] = b;
                o[3] = a;
            }
            _ => {}
        }
    }
    Some(out)
}

/// Port of `stbi_info_from_memory`.
pub fn stbi_info_from_memory(data: &[u8]) -> Option<(i32, i32, i32)> {
    let img = load_image_from_memory(data)?;
    Some((img.width as i32, img.height as i32, img.components as i32))
}
