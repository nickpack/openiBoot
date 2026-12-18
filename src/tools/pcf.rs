//! Port of `pcf/pcf.c`: extract 256 bitpacked glyphs from a PCF font into the
//! OpeniBoot `.oif` bitmap font format.

use std::fmt;

pub const PCF_PROPERTIES: u32 = 1 << 0;
pub const PCF_ACCELERATORS: u32 = 1 << 1;
pub const PCF_METRICS: u32 = 1 << 2;
pub const PCF_BITMAPS: u32 = 1 << 3;
pub const PCF_INK_METRICS: u32 = 1 << 4;
pub const PCF_BDF_ENCODINGS: u32 = 1 << 5;
pub const PCF_SWIDTHS: u32 = 1 << 6;
pub const PCF_GLYPH_NAMES: u32 = 1 << 7;
pub const PCF_BDF_ACCELERATORS: u32 = 1 << 8;

pub const PCF_DEFAULT_FORMAT: u32 = 0x0000_0000;
pub const PCF_INKBOUNDS: u32 = 0x0000_0200;
pub const PCF_ACCEL_W_INKBOUNDS: u32 = 0x0000_0100;
pub const PCF_COMPRESSED_METRICS: u32 = 0x0000_0100;
pub const PCF_GLYPH_PAD_MASK: u32 = 3 << 0;
pub const PCF_BYTE_MASK: u32 = 1 << 2;
pub const PCF_BIT_MASK: u32 = 1 << 3;
pub const PCF_SCAN_UNIT_MASK: u32 = 3 << 4;

pub const PCF_SIGNATURE: u32 = 0x7063_6601;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PcfError {
    NotPcf,
    Invalid(&'static str),
}

impl fmt::Display for PcfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PcfError::NotPcf => write!(f, "Not pcf!"),
            PcfError::Invalid(msg) => write!(f, "invalid pcf: {}", msg),
        }
    }
}

impl std::error::Error for PcfError {}

#[derive(Clone, Copy, Debug)]
pub struct PcfTocEntry {
    pub kind: u32,
    pub format: u32,
    pub size: u32,
    pub offset: u32,
}

fn u16_at(data: &[u8], off: usize) -> Option<u16> {
    let b = data.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn u32_at(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn swap16(v: u16) -> u16 {
    v.swap_bytes()
}

fn swap32(v: u32) -> u32 {
    v.swap_bytes()
}

/// Parse the PCF header and its table of contents.
pub fn parse_toc(data: &[u8]) -> Result<Vec<PcfTocEntry>, PcfError> {
    if data.len() < 8 {
        return Err(PcfError::NotPcf);
    }
    let sig = u32_at(data, 0).ok_or(PcfError::Invalid("truncated header"))?;
    if sig != PCF_SIGNATURE {
        return Err(PcfError::NotPcf);
    }
    let count = u32_at(data, 4).ok_or(PcfError::Invalid("truncated header"))?;
    let count_usize = count as usize;
    let needed = 8usize
        .checked_add(count_usize.checked_mul(16).ok_or(PcfError::Invalid("table count"))?)
        .ok_or(PcfError::Invalid("table count"))?;
    if needed > data.len() {
        return Err(PcfError::Invalid("truncated table of contents"));
    }
    let mut entries = Vec::with_capacity(count_usize);
    for i in 0..count_usize {
        let base = 8 + i * 16;
        entries.push(PcfTocEntry {
            kind: u32_at(data, base).unwrap(),
            format: u32_at(data, base + 4).unwrap(),
            size: u32_at(data, base + 8).unwrap(),
            offset: u32_at(data, base + 12).unwrap(),
        });
    }
    Ok(entries)
}

/// Port of `getDimensions`. `metrics` is a slice starting at the metrics table
/// (the `PCFMetrics.format` dword is at offset 0).
pub fn get_dimensions(metrics: &[u8], index: u16) -> Option<(u32, u32)> {
    let format = u32_at(metrics, 0)?;
    let idx = index as usize;
    let (ascent, descent, width): (i32, i32, u32);
    if (format & PCF_COMPRESSED_METRICS) == PCF_COMPRESSED_METRICS {
        // PCFCompressedMetricsTable starts at metrics + 4 (after format); it
        // has a 2-byte metricscount followed by 5-byte entries.
        let entry = 4usize
            .checked_add(2)?
            .checked_add(idx.checked_mul(5)?)?;
        let e = metrics.get(entry..entry.checked_add(5)?)?;
        let w = e[2] as i32 - 0x80;
        ascent = e[3] as i32 - 0x80;
        descent = e[4] as i32 - 0x80;
        width = w as u32;
    } else {
        // PCFUncompressedMetricsTable: 4-byte metricscount at metrics+4, then
        // 12-byte entries at metrics+8.
        let entry = 8usize.checked_add(idx.checked_mul(12)?)?;
        let e = metrics.get(entry..entry.checked_add(10)?)?;
        if (format & PCF_BYTE_MASK) != 0 {
            let w = swap16(u16::from_le_bytes([e[4], e[5]]));
            let a = swap16(u16::from_le_bytes([e[6], e[7]])) as i16;
            let d = swap16(u16::from_le_bytes([e[8], e[9]])) as i16;
            ascent = a as i32;
            descent = d as i32;
            width = w as u32;
        } else {
            let w = u16::from_le_bytes([e[4], e[5]]);
            let a = i16::from_le_bytes([e[6], e[7]]);
            let d = i16::from_le_bytes([e[8], e[9]]);
            ascent = a as i32;
            descent = d as i32;
            width = w as u32;
        }
    }
    let height = ascent.wrapping_add(descent) as u32;
    Some((width, height))
}

/// Port of `getGlyph`. `encoding` starts at the encoding table.
pub fn get_glyph(encoding: &[u8], ch: u16) -> Option<u16> {
    let format = u32_at(encoding, 0)?;
    let mut min2 = u16_at(encoding, 4)?;
    let mut max2 = u16_at(encoding, 6)?;
    let mut min1 = u16_at(encoding, 8)?;
    let mut max1 = u16_at(encoding, 10)?;
    let mut ch = ch;
    if (format & PCF_BYTE_MASK) != 0 {
        min2 = swap16(min2);
        max2 = swap16(max2);
        min1 = swap16(min1);
        max1 = swap16(max1);
        ch = swap16(ch);
    }
    let _ = max1;
    // The original interprets `ch` as a two-byte little-endian buffer and
    // indexes glyphindices with rows keyed by byte[0] and columns by byte[1].
    let bytes = ch.to_le_bytes();
    let b0 = bytes[0] as i64;
    let b1 = bytes[1] as i64;
    let span = max2 as i64 - min2 as i64 + 1;
    let row = b0 - min1 as i64;
    let col = b1 - min2 as i64;
    let index = row * span + col;
    if index < 0 {
        return Some(0xffff);
    }
    let index = index as usize;
    let off = 14usize.checked_add(index.checked_mul(2)?)?;
    let raw = u16_at(encoding, off)?;
    if (format & PCF_BYTE_MASK) != 0 {
        Some(swap16(raw))
    } else {
        Some(raw)
    }
}

fn get_pixel(x: u32, y: u32, width: u32, format: u32, data: &[u8]) -> u32 {
    let bytes_per_row = (width + 7) / 8;
    let row_offset: u64 = match format & 0x3 {
        0 => bytes_per_row as u64 * y as u64,
        1 => (((bytes_per_row + 1) / 2) * 2) as u64 * y as u64,
        2 => (((bytes_per_row + 3) / 4) * 4) as u64 * y as u64,
        _ => return 0,
    };
    let byte_index = (x / 8) as u64;
    let off = match row_offset.checked_add(byte_index) {
        Some(v) => v,
        None => return 0,
    };
    if off > usize::MAX as u64 {
        return 0;
    }
    let byte = match data.get(off as usize) {
        Some(b) => *b,
        None => return 0,
    };
    let bit_index = if (format & PCF_BIT_MASK) != 0 {
        7 - (x % 8)
    } else {
        x % 8
    };
    ((byte >> bit_index) & 0x1) as u32
}

/// Port of `copyGlyph`. `bitmaps` and `metrics` are slices starting at their
/// respective tables.
pub fn copy_glyph(bitmaps: &[u8], metrics: &[u8], index: u16) -> Option<Vec<u8>> {
    let index = if index == 0xffff { 0 } else { index };
    let format = u32_at(bitmaps, 0)?;
    let byte_mask = (format & PCF_BYTE_MASK) != 0;
    let mut glyphcount = u32_at(bitmaps, 4)?;
    if byte_mask {
        glyphcount = swap32(glyphcount);
    }
    let offsets_start = 8usize;
    let index_off = offsets_start.checked_add((index as usize).checked_mul(4)?)?;
    let mut offset = u32_at(bitmaps, index_off)?;
    if byte_mask {
        offset = swap32(offset);
    }
    let bitmap_sizes_off = offsets_start
        .checked_add((glyphcount as usize).checked_mul(4)?)?;
    let pad_index = (format & 0x3) as usize;
    let size_off = bitmap_sizes_off.checked_add(pad_index.checked_mul(4)?)?;
    // The original reads the bitmap size even though it is not needed for
    // pixel extraction; read it only to exercise the same format handling.
    let _bitmap_size = {
        let mut v = u32_at(bitmaps, size_off)?;
        if byte_mask {
            v = swap32(v);
        }
        v
    };

    let (width, height) = get_dimensions(metrics, index)?;
    if width == 0 || height == 0 {
        return Some(Vec::new());
    }
    let count = (width as usize).checked_mul(height as usize)?;
    if count > 64 * 1024 * 1024 {
        return None;
    }
    let glyph_data_start = offsets_start
        .checked_add((glyphcount as usize).checked_add(4)?.checked_mul(4)?)?;
    let pixel_start = glyph_data_start.checked_add(offset as usize)?;
    let pixels = bitmaps.get(pixel_start..).unwrap_or(&[]);

    let mut glyph = vec![0u8; count];
    for y in 0..height {
        for x in 0..width {
            glyph[(y as usize) * (width as usize) + (x as usize)] =
                get_pixel(x, y, width, format, pixels) as u8;
        }
    }
    Some(glyph)
}

/// Convert PCF bytes to the `.oif` representation and emit the same table
/// messages as the original tool through `log`.
pub fn convert_pcf_to_oif_with_log<F: FnMut(&str)>(
    data: &[u8],
    mut log: F,
) -> Result<Vec<u8>, PcfError> {
    let toc = parse_toc(data)?;
    let mut encoding_off: Option<usize> = None;
    let mut bitmaps_off: Option<usize> = None;
    let mut metrics_off: Option<usize> = None;
    for entry in &toc {
        if entry.kind == PCF_BDF_ENCODINGS {
            log(&format!("encoding table at: {}", entry.offset as i32));
            encoding_off = Some(entry.offset as usize);
        }
        if entry.kind == PCF_BITMAPS {
            log(&format!("bitmaps table at: {}", entry.offset as i32));
            bitmaps_off = Some(entry.offset as usize);
        }
        if entry.kind == PCF_METRICS {
            log(&format!("metrics table at: {}", entry.offset as i32));
            metrics_off = Some(entry.offset as usize);
        }
    }
    let encoding_off = encoding_off.ok_or(PcfError::Invalid("missing encodings table"))?;
    let bitmaps_off = bitmaps_off.ok_or(PcfError::Invalid("missing bitmaps table"))?;
    let metrics_off = metrics_off.ok_or(PcfError::Invalid("missing metrics table"))?;
    if encoding_off >= data.len() || bitmaps_off >= data.len() || metrics_off >= data.len() {
        return Err(PcfError::Invalid("table offset out of range"));
    }
    let encoding = &data[encoding_off..];
    let bitmaps = &data[bitmaps_off..];
    let metrics = &data[metrics_off..];

    let (width, height) =
        get_dimensions(metrics, 0).ok_or(PcfError::Invalid("cannot read metrics"))?;
    let glyph_pixels = (width as usize)
        .checked_mul(height as usize)
        .ok_or(PcfError::Invalid("glyph dimensions overflow"))?;
    if glyph_pixels > 16 * 1024 * 1024 {
        return Err(PcfError::Invalid("glyph dimensions too large"));
    }

    let mut glyphs: Vec<Vec<u8>> = Vec::with_capacity(256);
    for i in 0..=0xffu16 {
        let idx = get_glyph(encoding, i)
            .ok_or(PcfError::Invalid("cannot read encoding"))?;
        let glyph = copy_glyph(bitmaps, metrics, idx)
            .ok_or(PcfError::Invalid("cannot read glyph"))?;
        glyphs.push(glyph);
    }

    let mut out = Vec::with_capacity(8 + 256 * glyph_pixels.div_ceil(8));
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());

    let mut bit_buffer: u8 = 0;
    let mut cur_bit: u32 = 0;
    for glyph in &glyphs {
        for j in 0..glyph_pixels {
            let bit = glyph.get(j).copied().unwrap_or(0) & 1;
            bit_buffer |= bit << cur_bit;
            cur_bit += 1;
            if cur_bit == 8 {
                out.push(bit_buffer);
                bit_buffer = 0;
                cur_bit = 0;
            }
        }
    }
    if cur_bit != 0 {
        out.push(bit_buffer);
    }
    Ok(out)
}

pub fn convert_pcf_to_oif(data: &[u8]) -> Result<Vec<u8>, PcfError> {
    convert_pcf_to_oif_with_log(data, |_| {})
}

/// Command-line entry point. `args` includes `argv[0]`.
pub fn run(args: &[String]) -> i32 {
    let prog = args.first().map(|s| s.as_str()).unwrap_or("pcf");
    if args.len() < 3 {
        println!("Usage: {} <input.pcf> <output.oif>", prog);
        return 1;
    }
    let data = match std::fs::read(&args[1]) {
        Ok(d) => d,
        Err(_) => {
            println!("Cannot open file!");
            return 1;
        }
    };
    let converted = convert_pcf_to_oif_with_log(&data, |line| {
        println!("{}", line);
    });
    let out = match converted {
        Ok(out) => out,
        Err(PcfError::NotPcf) => {
            println!("Not pcf!");
            return 1;
        }
        Err(e) => {
            eprintln!("error: {}", e);
            return 1;
        }
    };
    if std::fs::write(&args[2], out).is_err() {
        eprintln!("Cannot open output file!");
        return 1;
    }
    0
}
