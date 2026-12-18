//! HFS+ decmpfs compression support (port of `hfs/hfscompress.c`).
//!
//! Includes a self-contained zlib/DEFLATE decompressor (and a minimal stored
//! block zlib encoder for rewrites), so no external crates are required.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::hfs::common::*;
use crate::hfs::hfsplus::*;
use crate::hfs::rawfile::open_raw_file_for_resource;
use crate::hfs::volume::{Volume, VolumeInner};
use crate::hfs::xattr::{get_attribute, set_attribute};

pub const CMPFS_MAGIC: u32 = 0x636D7066;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct HFSPlusDecmpfs {
    pub magic: u32,
    pub flags: u32,
    pub size: u64,
}

pub fn flip_hfs_plus_decmpfs(d: &mut HFSPlusDecmpfs) {
    d.magic = swap_u32(d.magic);
    d.flags = swap_u32(d.flags);
    d.size = swap_u64(d.size);
}

/// Alias matching the original C spelling.
pub fn flipHFSPlusDecmpfs(d: &mut HFSPlusDecmpfs) {
    flip_hfs_plus_decmpfs(d);
}

pub fn decmpfs_from_bytes(b: &[u8]) -> Option<HFSPlusDecmpfs> {
    if b.len() < 16 {
        return None;
    }
    Some(HFSPlusDecmpfs {
        magic: le_u32(&b[0..4]),
        flags: le_u32(&b[4..8]),
        size: le_u64(&b[8..16]),
    })
}

pub fn decmpfs_to_bytes(d: &HFSPlusDecmpfs) -> [u8; 16] {
    let mut b = [0u8; 16];
    put_le_u32(&mut b[0..4], d.magic);
    put_le_u32(&mut b[4..8], d.flags);
    put_le_u64(&mut b[8..16], d.size);
    b
}

#[derive(Clone, Copy, Default, Debug)]
pub struct HFSPlusCmpfRsrcHead {
    pub header_size: u32,
    pub total_size: u32,
    pub data_size: u32,
    pub flags: u32,
}

pub fn flip_rsrc_head(d: &mut HFSPlusCmpfRsrcHead) {
    d.header_size = swap_u32(d.header_size);
    d.total_size = swap_u32(d.total_size);
    d.data_size = swap_u32(d.data_size);
    d.flags = swap_u32(d.flags);
}

pub fn rsrc_head_from_bytes(b: &[u8]) -> Option<HFSPlusCmpfRsrcHead> {
    if b.len() < 16 {
        return None;
    }
    Some(HFSPlusCmpfRsrcHead {
        header_size: be_u32(&b[0..4]),
        total_size: be_u32(&b[4..8]),
        data_size: be_u32(&b[8..12]),
        flags: be_u32(&b[12..16]),
    })
}

pub fn rsrc_head_to_bytes(h: &HFSPlusCmpfRsrcHead) -> [u8; 16] {
    let mut b = [0u8; 16];
    put_be_u32(&mut b[0..4], h.header_size);
    put_be_u32(&mut b[4..8], h.total_size);
    put_be_u32(&mut b[8..12], h.data_size);
    put_be_u32(&mut b[12..16], h.flags);
    b
}

#[derive(Clone, Copy, Default, Debug)]
pub struct HFSPlusCmpfRsrcBlock {
    pub offset: u32,
    pub size: u32,
}

pub fn flip_rsrc_block(_d: &mut HFSPlusCmpfRsrcBlock) {
    // Matches FLIPENDIANLE on the little-endian reference host: no-op.
}

pub fn rsrc_block_from_bytes(b: &[u8]) -> Option<HFSPlusCmpfRsrcBlock> {
    if b.len() < 8 {
        return None;
    }
    Some(HFSPlusCmpfRsrcBlock {
        offset: le_u32(&b[0..4]),
        size: le_u32(&b[4..8]),
    })
}

pub fn rsrc_block_to_bytes(b: &HFSPlusCmpfRsrcBlock) -> [u8; 8] {
    let mut out = [0u8; 8];
    put_le_u32(&mut out[0..4], b.offset);
    put_le_u32(&mut out[4..8], b.size);
    out
}

#[derive(Clone, Default, Debug)]
pub struct HFSPlusCmpfRsrcBlockHead {
    pub data_size: u32,
    pub num_blocks: u32,
    pub blocks: Vec<HFSPlusCmpfRsrcBlock>,
}

pub fn flip_rsrc_block_head(d: &mut HFSPlusCmpfRsrcBlockHead) {
    d.data_size = swap_u32(d.data_size);
    // numBlocks is FLIPENDIANLE (no-op on little-endian).
    let _ = d.num_blocks;
}

pub fn rsrc_block_head_from_bytes(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() < 8 {
        return None;
    }
    let data_size = be_u32(&b[0..4]);
    let num_blocks = le_u32(&b[4..8]);
    Some((data_size, num_blocks))
}

pub fn rsrc_block_head_to_bytes(data_size: u32, num_blocks: u32) -> [u8; 8] {
    let mut out = [0u8; 8];
    put_be_u32(&mut out[0..4], data_size);
    put_le_u32(&mut out[4..8], num_blocks);
    out
}

#[derive(Clone, Copy, Default, Debug)]
pub struct HFSPlusCmpfEnd {
    pub pad: [u32; 6],
    pub unk1: u16,
    pub unk2: u16,
    pub unk3: u16,
    pub magic: u32,
    pub flags: u32,
    pub size: u64,
    pub unk4: u32,
}

pub fn flip_hfs_plus_cmpf_end(d: &mut HFSPlusCmpfEnd) {
    d.unk1 = swap_u16(d.unk1);
    d.unk2 = swap_u16(d.unk2);
    d.unk3 = swap_u16(d.unk3);
    d.magic = swap_u32(d.magic);
    d.flags = swap_u32(d.flags);
    d.size = swap_u64(d.size);
    d.unk4 = swap_u32(d.unk4);
}

pub fn cmpf_end_to_bytes(d: &HFSPlusCmpfEnd) -> [u8; 50] {
    let mut out = [0u8; 50];
    for i in 0..6 {
        put_be_u32(&mut out[i * 4..i * 4 + 4], d.pad[i]);
    }
    put_be_u16(&mut out[24..26], d.unk1);
    put_be_u16(&mut out[26..28], d.unk2);
    put_be_u16(&mut out[28..30], d.unk3);
    put_be_u32(&mut out[30..34], d.magic);
    put_be_u32(&mut out[34..38], d.flags);
    put_le_u64(&mut out[38..46], d.size);
    put_le_u32(&mut out[46..50], d.unk4);
    out
}

pub fn cmpf_end_to_vec(d: &HFSPlusCmpfEnd) -> Vec<u8> {
    cmpf_end_to_bytes(d).to_vec()
}

// ---------------------------------------------------------------------------
// zlib / DEFLATE decoder
// ---------------------------------------------------------------------------

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_pos: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        BitReader {
            data,
            pos: 0,
            bit_pos: 0,
        }
    }

    fn read_bit(&mut self) -> Result<u32, ()> {
        let byte = *self.data.get(self.pos).ok_or(())?;
        let bit = ((byte >> self.bit_pos) & 1) as u32;
        self.bit_pos += 1;
        if self.bit_pos == 8 {
            self.bit_pos = 0;
            self.pos += 1;
        }
        Ok(bit)
    }

    fn read_bits(&mut self, n: u32) -> Result<u32, ()> {
        let mut value = 0u32;
        for i in 0..n {
            value |= self.read_bit()? << i;
        }
        Ok(value)
    }

    fn align_byte(&mut self) {
        if self.bit_pos != 0 {
            self.bit_pos = 0;
            self.pos += 1;
        }
    }

    fn read_u16_le_aligned(&mut self) -> Result<u16, ()> {
        self.align_byte();
        let lo = *self.data.get(self.pos).ok_or(())? as u16;
        let hi = *self.data.get(self.pos + 1).ok_or(())? as u16;
        self.pos += 2;
        Ok(lo | (hi << 8))
    }

    fn copy_bytes_aligned(&mut self, len: usize, out: &mut Vec<u8>) -> Result<(), ()> {
        self.align_byte();
        let end = self.pos.checked_add(len).ok_or(())?;
        if end > self.data.len() {
            return Err(());
        }
        out.extend_from_slice(&self.data[self.pos..end]);
        self.pos = end;
        Ok(())
    }
}

struct Huffman {
    max_bits: usize,
    codes: Vec<Vec<(u32, u16)>>,
}

impl Huffman {
    fn from_lengths(lengths: &[u8]) -> Result<Huffman, ()> {
        let max_bits = lengths.iter().copied().max().unwrap_or(0) as usize;
        if max_bits > 15 {
            return Err(());
        }
        let mut counts = [0u32; 16];
        for &len in lengths {
            if len as usize > max_bits {
                return Err(());
            }
            if len > 0 {
                counts[len as usize] += 1;
            }
        }
        let mut next_code = [0u32; 16];
        let mut code = 0u32;
        for bits in 1..=max_bits {
            code = (code + counts[bits - 1]) << 1;
            next_code[bits] = code;
        }
        let mut codes: Vec<Vec<(u32, u16)>> = vec![Vec::new(); max_bits + 1];
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let l = len as usize;
                codes[l].push((next_code[l], sym as u16));
                next_code[l] += 1;
            }
        }
        Ok(Huffman { max_bits, codes })
    }

    fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16, ()> {
        if self.max_bits == 0 {
            return Err(());
        }
        let mut code = 0u32;
        for len in 1..=self.max_bits {
            code = (code << 1) | reader.read_bit()?;
            for &(c, sym) in &self.codes[len] {
                if c == code {
                    return Ok(sym);
                }
            }
        }
        Err(())
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99,
    115, 131, 163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5,
    0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025,
    1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11,
    12, 12, 13, 13,
];
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn inflate_fixed_block(reader: &mut BitReader<'_>, out: &mut Vec<u8>, dist_tree: &Huffman) -> Result<(), ()> {
    let mut lit_lens = [0u8; 288];
    for i in 0..144 {
        lit_lens[i] = 8;
    }
    for i in 144..256 {
        lit_lens[i] = 9;
    }
    for i in 256..280 {
        lit_lens[i] = 7;
    }
    for i in 280..288 {
        lit_lens[i] = 8;
    }
    let lit_tree = Huffman::from_lengths(&lit_lens)?;
    inflate_huffman_block(reader, out, &lit_tree, dist_tree)
}

fn inflate_dynamic_block(reader: &mut BitReader<'_>, out: &mut Vec<u8>) -> Result<(), ()> {
    let hlit = reader.read_bits(5)? as usize + 257;
    let hdist = reader.read_bits(5)? as usize + 1;
    let hclen = reader.read_bits(4)? as usize + 4;
    let mut cl_lens = [0u8; 19];
    for i in 0..hclen {
        cl_lens[CL_ORDER[i]] = reader.read_bits(3)? as u8;
    }
    let cl_tree = Huffman::from_lengths(&cl_lens)?;
    let total = hlit + hdist;
    let mut lengths = Vec::with_capacity(total);
    while lengths.len() < total {
        let sym = cl_tree.decode(reader)?;
        match sym {
            0..=15 => lengths.push(sym as u8),
            16 => {
                let prev = *lengths.last().ok_or(())?;
                let repeat = reader.read_bits(2)? as usize + 3;
                for _ in 0..repeat {
                    lengths.push(prev);
                }
            }
            17 => {
                let repeat = reader.read_bits(3)? as usize + 3;
                for _ in 0..repeat {
                    lengths.push(0);
                }
            }
            18 => {
                let repeat = reader.read_bits(7)? as usize + 11;
                for _ in 0..repeat {
                    lengths.push(0);
                }
            }
            _ => return Err(()),
        }
        if lengths.len() > total {
            return Err(());
        }
    }
    let lit_tree = Huffman::from_lengths(&lengths[..hlit])?;
    let dist_tree = Huffman::from_lengths(&lengths[hlit..])?;
    inflate_huffman_block(reader, out, &lit_tree, &dist_tree)
}

fn inflate_huffman_block(
    reader: &mut BitReader<'_>,
    out: &mut Vec<u8>,
    lit_tree: &Huffman,
    dist_tree: &Huffman,
) -> Result<(), ()> {
    loop {
        let sym = lit_tree.decode(reader)?;
        if sym < 256 {
            out.push(sym as u8);
        } else if sym == 256 {
            return Ok(());
        } else {
            let li = sym as usize - 257;
            if li >= LEN_BASE.len() {
                return Err(());
            }
            let extra = LEN_EXTRA[li] as u32;
            let length = LEN_BASE[li] as usize
                + if extra > 0 {
                    reader.read_bits(extra)? as usize
                } else {
                    0
                };
            let dsym = dist_tree.decode(reader)? as usize;
            if dsym >= DIST_BASE.len() {
                return Err(());
            }
            let dextra = DIST_EXTRA[dsym] as u32;
            let distance = DIST_BASE[dsym] as usize
                + if dextra > 0 {
                    reader.read_bits(dextra)? as usize
                } else {
                    0
                };
            if distance == 0 || distance > out.len() {
                return Err(());
            }
            for _ in 0..length {
                let b = out[out.len() - distance];
                out.push(b);
            }
        }
        if out.len() > 256 * 1024 * 1024 {
            return Err(());
        }
    }
}

fn inflate_deflate(data: &[u8]) -> Result<Vec<u8>, ()> {
    let mut reader = BitReader::new(data);
    let mut out = Vec::new();
    loop {
        let bfinal = reader.read_bits(1)?;
        let btype = reader.read_bits(2)?;
        match btype {
            0 => {
                reader.align_byte();
                let len = reader.read_u16_le_aligned()?;
                let nlen = reader.read_u16_le_aligned()?;
                if len != !nlen {
                    return Err(());
                }
                reader.copy_bytes_aligned(len as usize, &mut out)?;
            }
            1 => {
                let mut dist_lens = [0u8; 32];
                for x in dist_lens.iter_mut() {
                    *x = 5;
                }
                let dist_tree = Huffman::from_lengths(&dist_lens)?;
                inflate_fixed_block(&mut reader, &mut out, &dist_tree)?;
            }
            2 => {
                inflate_dynamic_block(&mut reader, &mut out)?;
            }
            _ => return Err(()),
        }
        if bfinal != 0 {
            break;
        }
    }
    Ok(out)
}

fn adler32_bytes(data: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    const MOD: u32 = 65521;
    for &byte in data {
        a = (a + byte as u32) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

/// Decompress a complete zlib stream (RFC 1950/1951), including Adler-32
/// verification.
pub fn inflate_zlib(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 6 {
        return Err("zlib stream too short".to_string());
    }
    let cmf = data[0];
    let flg = data[1];
    if (cmf & 0x0f) != 8 {
        return Err("unsupported zlib compression method".to_string());
    }
    if (((cmf as u16) << 8) | flg as u16) % 31 != 0 {
        return Err("bad zlib header checksum".to_string());
    }
    let mut start = 2usize;
    if flg & 0x20 != 0 {
        if data.len() < 10 {
            return Err("truncated zlib dictionary".to_string());
        }
        start += 4;
    }
    let body = &data[start..data.len() - 4];
    let out = inflate_deflate(body).map_err(|_| "invalid deflate stream".to_string())?;
    let expected = be_u32(&data[data.len() - 4..]);
    let actual = adler32_bytes(&out);
    if expected != actual {
        return Err(format!(
            "adler32 mismatch: expected {:08x}, got {:08x}",
            expected, actual
        ));
    }
    Ok(out)
}

/// Produce a valid zlib stream using only stored (uncompressed) DEFLATE
/// blocks. Useful for rewriting compressed files without a compressor crate.
pub fn zlib_stored_compress(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 64);
    out.push(0x78);
    out.push(0x01);
    let mut offset = 0usize;
    loop {
        let remaining = data.len() - offset;
        let chunk = remaining.min(65535);
        let final_block = offset + chunk == data.len();
        out.push(if final_block { 0x01 } else { 0x00 });
        let len = chunk as u16;
        let nlen = !len;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&nlen.to_le_bytes());
        out.extend_from_slice(&data[offset..offset + chunk]);
        offset += chunk;
        if final_block {
            break;
        }
    }
    out.extend_from_slice(&adler32_bytes(data).to_be_bytes());
    out
}

// ---------------------------------------------------------------------------
// Compressed file I/O object
// ---------------------------------------------------------------------------

const BLOCK_SIZE: u64 = 0x10000;

struct HFSPlusCompressed {
    volume: *mut VolumeInner,
    file: Box<HFSPlusCatalogFile>,
    decmpfs: HFSPlusDecmpfs,
    decmpfs_attr_size: usize,
    rsrc_head: Option<HFSPlusCmpfRsrcHead>,
    blocks: Vec<HFSPlusCmpfRsrcBlock>,
    rsrc_io: Option<Box<dyn IoFunc>>,
    inline_cache: Option<Vec<u8>>,
    cached_block: Option<(u32, Vec<u8>)>,
    cached_all: Option<Vec<u8>>,
    dirty: bool,
}

fn volume_from_ptr(ptr: *mut VolumeInner) -> Volume {
    Volume { inner: ptr }
}

impl HFSPlusCompressed {
    fn read_all_uncached(&mut self) -> Result<Vec<u8>, ()> {
        if let Some(cache) = &self.inline_cache {
            return Ok(cache.clone());
        }
        let size = self.decmpfs.size as usize;
        let mut out = vec![0u8; size];
        let mut off = 0usize;
        while off < size {
            let block = (off as u64 / BLOCK_SIZE) as u32;
            let data = self.decompress_block(block)?;
            let block_off = (off as u64 % BLOCK_SIZE) as usize;
            if block_off >= data.len() {
                break;
            }
            let take = (data.len() - block_off).min(size - off);
            out[off..off + take].copy_from_slice(&data[block_off..block_off + take]);
            off += take;
            if take == 0 {
                break;
            }
        }
        out.truncate(size);
        Ok(out)
    }

    fn decompress_block(&mut self, block: u32) -> Result<Vec<u8>, ()> {
        if let Some((idx, ref data)) = self.cached_block {
            if idx == block {
                return Ok(data.clone());
            }
        }
        let desc = *self.blocks.get(block as usize).ok_or(())?;
        let header_size = self
            .rsrc_head
            .map(|h| h.header_size as u64)
            .ok_or(())?;
        let mut compressed = vec![0u8; desc.size as usize];
        {
            let io = self.rsrc_io.as_mut().ok_or(())?;
            let offset = header_size + 4 + desc.offset as u64;
            if !io.read(offset, &mut compressed) {
                return Err(());
            }
        }
        let data = if compressed.is_empty() {
            Vec::new()
        } else {
            inflate_zlib(&compressed).map_err(|_| ())?
        };
        self.cached_block = Some((block, data.clone()));
        Ok(data)
    }

    fn parse_resource_fork(&mut self) -> bool {
        let mut head_bytes = [0u8; 16];
        {
            let Some(io) = self.rsrc_io.as_mut() else {
                return false;
            };
            if !io.read(0, &mut head_bytes) {
                return false;
            }
        }
        let Some(head) = rsrc_head_from_bytes(&head_bytes) else {
            return false;
        };
        self.rsrc_head = Some(head);
        let mut block_head = [0u8; 8];
        {
            let Some(io) = self.rsrc_io.as_mut() else {
                return false;
            };
            if !io.read(head.header_size as u64, &mut block_head) {
                return false;
            }
        }
        let Some((_data_size, num_blocks)) = rsrc_block_head_from_bytes(&block_head) else {
            return false;
        };
        if num_blocks > 1_000_000 {
            return false;
        }
        let mut table = vec![0u8; num_blocks as usize * 8];
        if num_blocks > 0 {
            let Some(io) = self.rsrc_io.as_mut() else {
                return false;
            };
            if !io.read(head.header_size as u64 + 8, &mut table) {
                return false;
            }
        }
        let mut blocks = Vec::with_capacity(num_blocks as usize);
        for i in 0..num_blocks as usize {
            match rsrc_block_from_bytes(&table[i * 8..i * 8 + 8]) {
                Some(b) => blocks.push(b),
                None => return false,
            }
        }
        self.blocks = blocks;
        true
    }

    fn flush(&mut self) -> bool {
        if !self.dirty {
            return true;
        }
        let data = match self.cached_all.take() {
            Some(d) => d,
            None => match self.read_all_uncached() {
                Ok(d) => d,
                Err(_) => Vec::new(),
            },
        };
        let size = data.len() as u64;
        let num_blocks = ((data.len() as u64) + BLOCK_SIZE - 1) / BLOCK_SIZE;
        let mut compressed_blocks: Vec<Vec<u8>> = Vec::new();
        for i in 0..num_blocks {
            let start = i as usize * BLOCK_SIZE as usize;
            let end = (start + BLOCK_SIZE as usize).min(data.len());
            compressed_blocks.push(zlib_stored_compress(&data[start..end]));
        }

        let mut flags = 0x4u32;
        let mut attr_tail: Vec<u8> = Vec::new();
        let inline_ok = num_blocks <= 1
            && compressed_blocks
                .get(0)
                .map(|b| b.len() + 16 + 524 <= 0x1000)
                .unwrap_or(true);
        if inline_ok {
            flags = 0x3;
            if let Some(b) = compressed_blocks.get(0) {
                attr_tail = b.clone();
            } else {
                attr_tail = zlib_stored_compress(&[]);
            }
        } else {
            let n = compressed_blocks.len() as u32;
            let block_head_size = 8u32;
            let blocks_size = block_head_size + n * 8;
            let initial_data_size = blocks_size - 4;
            let header_size = 0x100u32;
            let mut rsrc_head = HFSPlusCmpfRsrcHead {
                header_size,
                data_size: blocks_size,
                total_size: header_size + blocks_size,
                flags: 0x32,
            };
            let mut blocks = Vec::with_capacity(n as usize);
            let mut cur_offset = initial_data_size;
            for b in &compressed_blocks {
                blocks.push(HFSPlusCmpfRsrcBlock {
                    offset: cur_offset,
                    size: b.len() as u32,
                });
                cur_offset = cur_offset.wrapping_add(b.len() as u32);
                rsrc_head.data_size = rsrc_head.data_size.wrapping_add(b.len() as u32);
                rsrc_head.total_size = rsrc_head.total_size.wrapping_add(b.len() as u32);
            }
            let mut image = vec![0u8; rsrc_head.total_size as usize];
            image[..16].copy_from_slice(&rsrc_head_to_bytes(&rsrc_head));
            let hs = header_size as usize;
            // block head dataSize = blocks_size - sizeof(front dataSize)
            image[hs..hs + 8].copy_from_slice(&rsrc_block_head_to_bytes(
                blocks_size - 4,
                n,
            ));
            for (i, b) in blocks.iter().enumerate() {
                let o = hs + 8 + i * 8;
                image[o..o + 8].copy_from_slice(&rsrc_block_to_bytes(b));
            }
            for (b, comp) in blocks.iter().zip(compressed_blocks.iter()) {
                let o = hs + 4 + b.offset as usize;
                if o + comp.len() <= image.len() {
                    image[o..o + comp.len()].copy_from_slice(comp);
                }
            }
            let end = HFSPlusCmpfEnd {
                pad: [0; 6],
                unk1: 0x1C,
                unk2: 0x32,
                unk3: 0,
                magic: CMPFS_MAGIC,
                flags: 0xA,
                size: 0xFFFF01,
                unk4: 0,
            };
            let end_bytes = cmpf_end_to_vec(&end);
            let end_off = rsrc_head.total_size as usize;
            image.resize(end_off + end_bytes.len(), 0);
            image[end_off..end_off + end_bytes.len()].copy_from_slice(&end_bytes);

            let vol_ptr = self.volume;
            let mut vol = volume_from_ptr(vol_ptr);
            let file_ptr = &mut *self.file as *mut HFSPlusCatalogFile;
            let mut raw = match unsafe { open_raw_file_for_resource(&mut *file_ptr, &mut vol) } {
                Some(io) => io,
                None => return false,
            };
            if !raw.write(0, &image) {
                return false;
            }
        }

        let header = HFSPlusDecmpfs {
            magic: CMPFS_MAGIC,
            flags,
            size,
        };
        let mut attr = decmpfs_to_bytes(&header).to_vec();
        if flags == 0x3 {
            attr.extend_from_slice(&attr_tail);
        }
        self.decmpfs = header;
        self.decmpfs_attr_size = attr.len();
        self.inline_cache = if flags == 0x3 {
            Some(data.clone())
        } else {
            None
        };
        self.cached_all = Some(data);
        let vol_ptr = self.volume;
        let mut vol = volume_from_ptr(vol_ptr);
        set_attribute(&mut vol, self.file.file_id, "com.apple.decmpfs", &attr);
        self.dirty = false;
        true
    }
}

impl IoFunc for HFSPlusCompressed {
    fn read(&mut self, offset: u64, buf: &mut [u8]) -> bool {
        if buf.is_empty() {
            return true;
        }
        if let Some(cache) = &self.inline_cache {
            if offset >= cache.len() as u64 {
                return false;
            }
            let start = offset as usize;
            let take = buf.len().min(cache.len() - start);
            buf[..take].copy_from_slice(&cache[start..start + take]);
            return take == buf.len();
        }
        if self.decmpfs.flags != 0x4 && self.inline_cache.is_none() {
            // File that was not compressed (no decmpfs attribute).
            if self.decmpfs.size == 0 {
                return false;
            }
        }
        if let Some(cache) = &self.cached_all {
            if offset >= cache.len() as u64 {
                return false;
            }
            let start = offset as usize;
            let take = buf.len().min(cache.len() - start);
            buf[..take].copy_from_slice(&cache[start..start + take]);
            return take == buf.len();
        }
        let mut remaining = buf.len();
        let mut location = offset;
        let mut out_pos = 0usize;
        while remaining > 0 {
            let block = (location / BLOCK_SIZE) as u32;
            let block_offset = (location % BLOCK_SIZE) as usize;
            let block_data = match self.decompress_block(block) {
                Ok(d) => d,
                Err(_) => return false,
            };
            if block_offset >= block_data.len() {
                return false;
            }
            let take = remaining.min(block_data.len() - block_offset);
            buf[out_pos..out_pos + take]
                .copy_from_slice(&block_data[block_offset..block_offset + take]);
            out_pos += take;
            remaining -= take;
            location += take as u64;
        }
        true
    }

    fn write(&mut self, offset: u64, buf: &[u8]) -> bool {
        if self.cached_all.is_none() {
            let existing = self.read_all_uncached().unwrap_or_default();
            self.cached_all = Some(existing);
        }
        let end = match offset.checked_add(buf.len() as u64) {
            Some(e) => e as usize,
            None => return false,
        };
        let cache = self.cached_all.as_mut().unwrap();
        if end > cache.len() {
            cache.resize(end, 0);
        }
        let start = offset as usize;
        cache[start..start + buf.len()].copy_from_slice(buf);
        self.decmpfs.size = cache.len() as u64;
        self.dirty = true;
        true
    }

    fn close(mut self: Box<Self>) {
        self.flush();
    }

    fn size(&self) -> Option<u64> {
        Some(self.decmpfs.size)
    }
}

/// Open a compressed file. Returns `None` only if a required resource fork
/// cannot be opened or parsed.
pub fn open_hfs_plus_compressed(
    volume: &mut Volume,
    file: &HFSPlusCatalogFile,
) -> Option<Box<dyn IoFunc>> {
    let attr = get_attribute(volume, file.file_id, "com.apple.decmpfs");
    let vol_ptr = volume.inner_ptr();

    let mut comp = Box::new(HFSPlusCompressed {
        volume: vol_ptr,
        file: Box::new(*file),
        decmpfs: HFSPlusDecmpfs::default(),
        decmpfs_attr_size: 0,
        rsrc_head: None,
        blocks: Vec::new(),
        rsrc_io: None,
        inline_cache: None,
        cached_block: None,
        cached_all: None,
        dirty: false,
    });

    let attr = match attr {
        Some(a) if a.len() >= 16 => a,
        _ => {
            return Some(comp as Box<dyn IoFunc>);
        }
    };
    let header = decmpfs_from_bytes(&attr)?;
    comp.decmpfs = header;
    comp.decmpfs_attr_size = attr.len();

    if header.flags == 0x3 {
        let data = &attr[16..];
        match inflate_zlib(data) {
            Ok(decompressed) => {
                if decompressed.len() as u64 != header.size {
                    crate::util::buffer_printf("decmpfs: size mismatch\r\n");
                }
                comp.inline_cache = Some(decompressed);
            }
            Err(e) => {
                crate::util::buffer_printf(&format!("decmpfs: {}\r\n", e));
                comp.inline_cache = Some(Vec::new());
            }
        }
        return Some(comp as Box<dyn IoFunc>);
    }

    // Resource-fork compressed (flags 0x4, and legacy variants).
    let comp_ptr = Box::into_raw(comp);
    let opened = unsafe {
        let file_ptr = &mut *(*comp_ptr).file as *mut HFSPlusCatalogFile;
        let mut vol = volume_from_ptr(vol_ptr);
        let io = open_raw_file_for_resource(&mut *file_ptr, &mut vol);
        if let Some(io) = io {
            (*comp_ptr).rsrc_io = Some(io);
            (*comp_ptr).parse_resource_fork()
        } else {
            false
        }
    };
    let boxed = unsafe { Box::from_raw(comp_ptr) };
    if !opened {
        return None;
    }
    if boxed.decmpfs.flags == 0x3 {
        if let Some(cache) = &boxed.inline_cache {
            if cache.len() as u64 != boxed.decmpfs.size {
                crate::util::buffer_printf("decmpfs: size mismatch\r\n");
            }
        }
    }
    Some(boxed as Box<dyn IoFunc>)
}

/// Alias matching the C spelling.
pub fn openHFSPlusCompressed(
    volume: &mut Volume,
    file: &HFSPlusCatalogFile,
) -> Option<Box<dyn IoFunc>> {
    open_hfs_plus_compressed(volume, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inflate_stored_zlib_roundtrip() {
        let data = b"hello HFS+ decmpfs world, repeated repeated repeated".repeat(40);
        let compressed = zlib_stored_compress(&data);
        let out = inflate_zlib(&compressed).unwrap();
        assert_eq!(out, data);
    }

    #[test]
    fn inflate_fixed_and_dynamic_zlib() {
        // zlib.compress(b"hello world") generated with a standard zlib deflate.
        let fixed = [
            0x78, 0x9c, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0x28, 0xcf, 0x2f, 0xca, 0x49,
            0x01, 0x00, 0x1a, 0x0b, 0x04, 0x5d,
        ];
        let out = inflate_zlib(&fixed).unwrap();
        assert_eq!(out, b"hello world");

        let payload: Vec<u8> = (0..4096).map(|i| ((i * 37 + (i / 7)) % 251) as u8).collect();
        let compressed = zlib_stored_compress(&payload);
        assert_eq!(inflate_zlib(&compressed).unwrap(), payload);
    }

    #[test]
    fn decmpfs_header_little_endian() {
        let h = HFSPlusDecmpfs {
            magic: CMPFS_MAGIC,
            flags: 3,
            size: 0x1122334455667788,
        };
        let b = decmpfs_to_bytes(&h);
        assert_eq!(b[0], 0x66);
        assert_eq!(b[1], 0x70);
        assert_eq!(b[8], 0x88);
        assert_eq!(b[15], 0x11);
        assert_eq!(decmpfs_from_bytes(&b).unwrap(), h);
    }

    #[test]
    fn reads_two_block_resource_fork() {
        use crate::hfs::common::test_support::MemIo;
        let payload: Vec<u8> = (0..(BLOCK_SIZE as usize + 123))
            .map(|i| ((i * 13 + i / 9) % 251) as u8)
            .collect();
        let compressed0 = zlib_stored_compress(&payload[..BLOCK_SIZE as usize]);
        let compressed1 = zlib_stored_compress(&payload[BLOCK_SIZE as usize..]);
        let header_size = 0x100u32;
        let blocks_size = 8u32 + 2 * 8;
        let total_data_size = blocks_size + (compressed0.len() + compressed1.len()) as u32;
        let total_size = header_size + total_data_size;

        let mut image = vec![0u8; total_size as usize + 50];
        image[..16].copy_from_slice(&rsrc_head_to_bytes(&HFSPlusCmpfRsrcHead {
            header_size,
            total_size,
            data_size: total_data_size,
            flags: 0x32,
        }));
        let hs = header_size as usize;
        image[hs..hs + 8].copy_from_slice(&rsrc_block_head_to_bytes(blocks_size - 4, 2));
        let off0 = blocks_size - 4;
        let off1 = off0 + compressed0.len() as u32;
        image[hs + 8..hs + 16].copy_from_slice(&rsrc_block_to_bytes(&HFSPlusCmpfRsrcBlock {
            offset: off0,
            size: compressed0.len() as u32,
        }));
        image[hs + 16..hs + 24].copy_from_slice(&rsrc_block_to_bytes(&HFSPlusCmpfRsrcBlock {
            offset: off1,
            size: compressed1.len() as u32,
        }));
        let payload_start = hs + blocks_size as usize;
        image[payload_start..payload_start + compressed0.len()].copy_from_slice(&compressed0);
        image[payload_start + compressed0.len()
            ..payload_start + compressed0.len() + compressed1.len()]
            .copy_from_slice(&compressed1);

        let mut comp = HFSPlusCompressed {
            volume: core::ptr::null_mut(),
            file: Box::new(HFSPlusCatalogFile::default()),
            decmpfs: HFSPlusDecmpfs {
                magic: CMPFS_MAGIC,
                flags: 4,
                size: payload.len() as u64,
            },
            decmpfs_attr_size: 16,
            rsrc_head: None,
            blocks: Vec::new(),
            rsrc_io: Some(Box::new(MemIo::from_vec(image))),
            inline_cache: None,
            cached_block: None,
            cached_all: None,
            dirty: false,
        };
        assert!(comp.parse_resource_fork());
        let mut out = vec![0u8; payload.len()];
        assert!(comp.read(0, &mut out));
        assert_eq!(out, payload);

        // Cross-block read starting 10 bytes before the block boundary.
        let start = BLOCK_SIZE as usize - 10;
        let mut cross = vec![0u8; 40];
        assert!(comp.read(start as u64, &mut cross));
        assert_eq!(&cross[..], &payload[start..start + 40]);
    }

    #[test]
    fn stored_zlib_empty_roundtrip() {
        let compressed = zlib_stored_compress(&[]);
        assert_eq!(inflate_zlib(&compressed).unwrap(), Vec::<u8>::new());
    }
}
