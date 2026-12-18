//! Port of `pcf/oif.c`: render one glyph from an OpeniBoot `.oif` font to the
//! terminal.

pub const OIF_HEADER_SIZE: usize = 8;

/// Return one bit from an `.oif` glyph bitmap. Out-of-range reads return 0
/// instead of panicking on malformed files.
pub fn get_char_pixel(data: &[u8], width: u32, height: u32, ch: usize, x: u32, y: u32) -> u8 {
    let glyph_bits = (width as u64).saturating_mul(height as u64);
    let bit_index = glyph_bits
        .saturating_mul(ch as u64)
        .saturating_add((width as u64).saturating_mul(y as u64))
        .saturating_add(x as u64);
    let byte_index = (bit_index / 8) as usize;
    let absolute = match OIF_HEADER_SIZE.checked_add(byte_index) {
        Some(v) => v,
        None => return 0,
    };
    match data.get(absolute) {
        Some(b) => (b >> ((bit_index % 8) as u32)) & 1,
        None => 0,
    }
}

/// Render an `.oif` font's character as text rows (`@` for set pixels).
pub fn render_char(data: &[u8], ch: u8) -> Option<String> {
    if data.len() < OIF_HEADER_SIZE {
        return None;
    }
    let width = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    let height = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    if width > 4096 || height > 4096 {
        return None;
    }
    let mut out = String::new();
    let ch_idx = ch as usize;
    for i in 0..height {
        for j in 0..width {
            if get_char_pixel(data, width, height, ch_idx, j, i) != 0 {
                out.push('@');
            } else {
                out.push(' ');
            }
        }
        out.push('\n');
    }
    Some(out)
}

/// Command-line entry point. `args` includes `argv[0]`.
pub fn run(args: &[String]) -> i32 {
    let prog = args.first().map(|s| s.as_str()).unwrap_or("oif");
    if args.len() < 3 {
        println!("Usage: {} <fontfile.oif> <character>", prog);
        return 0;
    }
    let data = match std::fs::read(&args[1]) {
        Ok(d) => d,
        Err(_) => {
            println!("File not found");
            return 0;
        }
    };
    let ch = args[2].as_bytes().first().copied().unwrap_or(0);
    match render_char(&data, ch) {
        Some(text) => print!("{}", text),
        None => {
            println!("File not found");
        }
    }
    0
}
