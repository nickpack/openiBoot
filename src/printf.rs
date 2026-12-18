//! Stripped-down printf(), ported from `printf.c`.
//!
//! The original takes a C `va_list`; in Rust we use an explicit slice of
//! [`FormatArg`] values. The formatting behaviour (flags, width, length
//! modifiers and conversion characters) matches the C implementation.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::util;

pub const PR_LJ: u32 = 0x01; // left justify
pub const PR_CA: u32 = 0x02; // uppercase hex
pub const PR_SG: u32 = 0x04; // signed
pub const PR_32: u32 = 0x08; // long
pub const PR_16: u32 = 0x10; // short
pub const PR_WS: u32 = 0x20; // negative sign
pub const PR_LZ: u32 = 0x40; // zero pad
pub const PR_FP: u32 = 0x80; // far / long long pointer

#[derive(Clone, Copy, Debug)]
pub enum FormatArg<'a> {
    Int(i64),
    UInt(u64),
    Char(char),
    Str(&'a str),
    Ptr(usize),
}

impl<'a> FormatArg<'a> {
    fn as_u64(&self) -> u64 {
        match *self {
            FormatArg::Int(v) => v as u64,
            FormatArg::UInt(v) => v,
            FormatArg::Char(c) => c as u64,
            FormatArg::Str(_) => 0,
            FormatArg::Ptr(p) => p as u64,
        }
    }

    fn as_i64(&self) -> i64 {
        match *self {
            FormatArg::Int(v) => v,
            FormatArg::UInt(v) => v as i64,
            _ => self.as_u64() as i64,
        }
    }
}

/// Callback that writes a single byte to an output.
pub type FnPtr = fn(u8, &mut dyn FnMut(u8));

/// Port of `do_printf`. Calls `emit` for every output character and returns
/// the number of characters emitted.
pub fn do_printf(fmt: &str, args: &[FormatArg<'_>], mut emit: impl FnMut(u8)) -> usize {
    let bytes = fmt.as_bytes();
    let mut i = 0usize;
    let mut arg_idx = 0usize;
    let mut count = 0usize;

    while i < bytes.len() {
        let ch = bytes[i];
        if ch != b'%' {
            emit(ch);
            count += 1;
            i += 1;
            continue;
        }
        i += 1;
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'%' {
            emit(b'%');
            count += 1;
            i += 1;
            continue;
        }

        let mut flags: u32 = 0;
        let mut given_wd: usize = 0;

        // flags
        loop {
            if i >= bytes.len() {
                break;
            }
            match bytes[i] {
                b'-' => {
                    if flags & PR_LJ == 0 {
                        flags |= PR_LJ;
                    }
                }
                b'0' => {
                    flags |= PR_LZ;
                }
                _ => break,
            }
            i += 1;
        }

        // width
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            given_wd = given_wd * 10 + (bytes[i] - b'0') as usize;
            i += 1;
        }
        // C also handles a '.' precision marker as a width continuation; the
        // original stops at non-digits, so only consume precision gracefully.
        if i < bytes.len() && bytes[i] == b'.' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
        }

        // modifiers
        loop {
            if i >= bytes.len() {
                break;
            }
            match bytes[i] {
                b'F' | b'L' => {
                    flags |= PR_FP;
                    i += 1;
                }
                b'N' => {
                    i += 1;
                }
                b'l' => {
                    // C treats repeated l as long; ll maps to 64-bit in
                    // practice because PR_32 reads long (which is 32-bit on
                    // ARM, but our explicit args carry full values).
                    flags |= PR_32;
                    i += 1;
                }
                b'h' => {
                    flags |= PR_16;
                    i += 1;
                }
                _ => break,
            }
        }
        if i >= bytes.len() {
            break;
        }
        let conv = bytes[i];
        i += 1;

        match conv {
            b'X' | b'x' | b'p' | b'n' | b'd' | b'i' | b'u' | b'o' => {
                let radix: u64 = match conv {
                    b'X' | b'x' | b'p' | b'n' => 16,
                    b'o' => 8,
                    _ => 10,
                };
                if conv == b'X' {
                    flags |= PR_CA;
                }
                if conv == b'd' || conv == b'i' {
                    flags |= PR_SG;
                }
                let raw = args
                    .get(arg_idx)
                    .copied()
                    .unwrap_or(FormatArg::UInt(0));
                arg_idx += 1;
                let mut num: i64 = if flags & (PR_SG | PR_FP) != 0 && flags & PR_SG != 0 {
                    raw.as_i64()
                } else if flags & PR_SG != 0 {
                    raw.as_i64()
                } else {
                    raw.as_u64() as i64
                };
                if flags & PR_32 != 0 && flags & PR_FP == 0 {
                    // long is 32 bits on the target
                    if flags & PR_SG != 0 {
                        num = (raw.as_i64() as i32) as i64;
                    } else {
                        num = (raw.as_u64() as u32) as i64;
                    }
                } else if flags & PR_16 != 0 {
                    if flags & PR_SG != 0 {
                        num = (raw.as_i64() as i16) as i64;
                    } else {
                        num = (raw.as_u64() as u16) as i64;
                    }
                }
                // C prints (unsigned int) by default, (unsigned long) for l.
                if flags & PR_SG == 0 && flags & (PR_FP | PR_32 | PR_16) == 0 {
                    num = (raw.as_u64() as u32) as i64;
                }
                let negative = flags & PR_SG != 0 && num < 0;
                let mut unum: u64 = if negative {
                    flags |= PR_WS;
                    num.wrapping_neg() as u64
                } else {
                    num as u64
                };
                let mut digits: Vec<u8> = Vec::new();
                let radix = radix;
                if unum == 0 {
                    digits.push(b'0');
                }
                while unum != 0 {
                    let temp = unum % radix;
                    let c = if temp < 10 {
                        b'0' + temp as u8
                    } else if flags & PR_CA != 0 {
                        b'A' + (temp - 10) as u8
                    } else {
                        b'a' + (temp - 10) as u8
                    };
                    digits.push(c);
                    unum /= radix;
                }
                digits.reverse();
                let actual_wd = digits.len() + if flags & PR_WS != 0 { 1 } else { 0 };
                if flags & (PR_WS | PR_LZ) == (PR_WS | PR_LZ) {
                    emit(b'-');
                    count += 1;
                }
                if flags & PR_LJ == 0 {
                    let mut pad = given_wd;
                    while pad > actual_wd {
                        emit(if flags & PR_LZ != 0 { b'0' } else { b' ' });
                        count += 1;
                        pad -= 1;
                    }
                }
                if flags & (PR_WS | PR_LZ) == PR_WS {
                    emit(b'-');
                    count += 1;
                }
                for d in &digits {
                    emit(*d);
                    count += 1;
                }
                if flags & PR_LJ != 0 && given_wd > actual_wd {
                    for _ in 0..(given_wd - actual_wd) {
                        emit(b' ');
                        count += 1;
                    }
                }
            }
            b'c' => {
                flags &= !PR_LZ;
                let raw = args
                    .get(arg_idx)
                    .copied()
                    .unwrap_or(FormatArg::Char('\0'));
                arg_idx += 1;
                let c = match raw {
                    FormatArg::Char(c) => c as u8,
                    FormatArg::Int(i) => i as u8,
                    FormatArg::UInt(u) => u as u8,
                    _ => 0,
                };
                let actual_wd = 1usize;
                if flags & PR_LJ == 0 {
                    let mut pad = given_wd;
                    while pad > actual_wd {
                        emit(b' ');
                        count += 1;
                        pad -= 1;
                    }
                }
                emit(c);
                count += 1;
                if flags & PR_LJ != 0 && given_wd > actual_wd {
                    for _ in 0..(given_wd - actual_wd) {
                        emit(b' ');
                        count += 1;
                    }
                }
            }
            b's' => {
                flags &= !PR_LZ;
                let raw = args
                    .get(arg_idx)
                    .copied()
                    .unwrap_or(FormatArg::Str(""));
                arg_idx += 1;
                let s: Vec<u8> = match raw {
                    FormatArg::Str(s) => s.as_bytes().to_vec(),
                    FormatArg::Int(i) => {
                        let mut b = [0u8; 24];
                        let txt = format!("{}", i);
                        b[..txt.len()].copy_from_slice(txt.as_bytes());
                        txt.as_bytes().to_vec()
                    }
                    _ => Vec::new(),
                };
                let actual_wd = s.len();
                if flags & PR_LJ == 0 {
                    let mut pad = given_wd;
                    while pad > actual_wd {
                        emit(b' ');
                        count += 1;
                        pad -= 1;
                    }
                }
                for c in s {
                    emit(c);
                    count += 1;
                }
                if flags & PR_LJ != 0 && given_wd > actual_wd {
                    for _ in 0..(given_wd - actual_wd) {
                        emit(b' ');
                        count += 1;
                    }
                }
            }
            _ => {
                // Unknown conversion: emit literally, matching reasonable
                // printf behaviour.
                emit(b'%');
                emit(conv);
                count += 2;
            }
        }
    }
    count
}

pub fn vsprintf(fmt: &str, args: &[FormatArg<'_>]) -> String {
    let mut out = Vec::new();
    do_printf(fmt, args, |c| out.push(c));
    String::from_utf8_lossy(&out).into_owned()
}

pub fn sprintf(fmt: &str, args: &[FormatArg<'_>]) -> String {
    vsprintf(fmt, args)
}

pub fn vprintf(fmt: &str, args: &[FormatArg<'_>]) -> usize {
    let mut n = 0;
    n += do_printf(fmt, args, |c| {
        util::putchar(c);
    });
    n
}

pub fn printf(fmt: &str, args: &[FormatArg<'_>]) -> usize {
    vprintf(fmt, args)
}

pub fn puts(s: &str) -> i32 {
    util::buffer_print(s);
    0
}

/// `strerr()` port.
pub fn strerr(err: u32) -> String {
    use crate::error::*;
    if succeeded(err) {
        return "Success".to_string();
    }
    match err {
        EIO => "IO error".to_string(),
        EINVAL => "Invalid parameter".to_string(),
        ENOENT => "No such item".to_string(),
        ENOMEM => "No memory.".to_string(),
        _ => format!("Error {}", err),
    }
}
