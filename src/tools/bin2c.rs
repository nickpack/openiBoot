//! Port of `pcf/bin2.c`: convert a binary file into a C byte array.

use std::fmt;
use std::io::Write;

#[derive(Debug)]
pub enum Bin2cError {
    OpenRead(String),
    OpenWrite(String),
}

impl fmt::Display for Bin2cError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Bin2cError::OpenRead(path) => write!(f, "cannot open {} for reading", path),
            Bin2cError::OpenWrite(path) => write!(f, "cannot open {} for writing", path),
        }
    }
}

impl std::error::Error for Bin2cError {}

/// Derive the C identifier name from the input path exactly like bin2.c:
/// take everything after the final `/` (or `\`), and replace every
/// non-alphanumeric byte with `_`.
pub fn symbol_name(ifname: &str) -> String {
    let bytes = ifname.as_bytes();
    let mut start = 0usize;
    if let Some(pos) = bytes.iter().rposition(|&b| b == b'/') {
        start = pos + 1;
    } else if let Some(pos) = bytes.iter().rposition(|&b| b == b'\\') {
        start = pos + 1;
    }
    let mut name = String::new();
    for &b in &bytes[start..] {
        if b.is_ascii_alphanumeric() {
            name.push(b as char);
        } else {
            name.push('_');
        }
    }
    name
}

/// Format binary data as a C source array. This is the pure formatting core
/// of `process`.
pub fn format_array(ifname: &str, data: &[u8], use_const: bool, zero_terminated: bool) -> String {
    let name = symbol_name(ifname);
    let mut out = String::new();
    out.push_str(&format!(
        "static {}unsigned char {}[] = {{\n",
        if use_const { "const " } else { "" },
        name
    ));
    let mut col = 1usize;
    let emit = |out: &mut String, col: &mut usize, byte: u8| {
        if *col >= 78 - 6 {
            out.push('\n');
            *col = 1;
        }
        out.push_str(&format!("0x{:02x}, ", byte));
        *col += 6;
    };
    for &b in data {
        emit(&mut out, &mut col, b);
    }
    if zero_terminated {
        emit(&mut out, &mut col, 0);
    }
    out.push_str("\n};\n");
    out
}

/// Port of `process(ifname, ofname)`.
pub fn process(
    ifname: &str,
    ofname: &str,
    use_const: bool,
    zero_terminated: bool,
) -> Result<(), Bin2cError> {
    let data = std::fs::read(ifname).map_err(|_| Bin2cError::OpenRead(ifname.to_string()))?;
    let mut ofile =
        std::fs::File::create(ofname).map_err(|_| Bin2cError::OpenWrite(ofname.to_string()))?;
    let text = format_array(ifname, &data, use_const, zero_terminated);
    if ofile.write_all(text.as_bytes()).is_err() {
        return Err(Bin2cError::OpenWrite(ofname.to_string()));
    }
    Ok(())
}

fn usage() -> i32 {
    eprintln!("usage: bin2c [-cz] <input_file> <output_file>");
    1
}

/// Command-line entry point. `args` includes `argv[0]`.
pub fn run(args: &[String]) -> i32 {
    let mut use_const = false;
    let mut zero_terminated = false;
    let mut argv: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let mut argc = argv.len() as i32;
    while argc > 3 {
        match argv.get(1).copied() {
            Some("-c") => {
                use_const = true;
                argc -= 1;
                argv.remove(0);
            }
            Some("-z") => {
                zero_terminated = true;
                argc -= 1;
                argv.remove(0);
            }
            _ => return usage(),
        }
    }
    if argc != 3 {
        return usage();
    }
    if argv.len() < 3 {
        return usage();
    }
    match process(argv[1], argv[2], use_const, zero_terminated) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    }
}
