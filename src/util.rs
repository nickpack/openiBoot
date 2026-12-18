//! Assorted utility functions (port of `util.c` and `includes/util.h`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::printf;
use crate::alloc::sync::{Mutex, OnceLock};

pub type PrintfHandler = fn(&str);

struct Scrollback {
    buffer: Vec<u8>,
}

static SCROLLBACK: OnceLock<Mutex<Scrollback>> = OnceLock::new();
static PRINTF_HANDLER: OnceLock<Mutex<Option<PrintfHandler>>> = OnceLock::new();

pub const SCROLLBACK_LEN: usize = 1024 * 16;

fn scrollback() -> &'static Mutex<Scrollback> {
    SCROLLBACK.get_or_init(|| {
        Mutex::new(Scrollback {
            buffer: Vec::new(),
        })
    })
}

fn handler_slot() -> &'static Mutex<Option<PrintfHandler>> {
    PRINTF_HANDLER.get_or_init(|| Mutex::new(None))
}

#[cold]
pub fn abort() -> ! {
    buffer_print("openiboot ABORT!!\r\n");
    loop {}
}

#[cold]
pub fn panic() -> ! {
    buffer_print("openiboot PANIC!!\r\n");
    loop {}
}

pub fn system_panic(msg: &str) -> ! {
    buffer_print(msg);
    panic()
}

pub fn assert_failed(file: &str, line: i32, msg: &str) {
    buffer_printf(&format!(
        "ASSERT FAILED: {} at {}:{}\r\n",
        msg, file, line
    ));
    panic();
}

// ---------------------------------------------------------------------------
// C string / memory helpers. Safe Rust replacements are preferred internally,
// but these retain the exact signatures and semantics for callers that use
// raw buffers.
// ---------------------------------------------------------------------------

pub fn strcmp(s1: &str, s2: &str) -> i32 {
    for (a, b) in s1.bytes().zip(s2.bytes()) {
        if a != b {
            return a as i32 - b as i32;
        }
    }
    let a = s1.as_bytes().get(s2.len().min(s1.len())).copied();
    let b = s2.as_bytes().get(s1.len().min(s2.len())).copied();
    match (a, b) {
        (None, Some(b)) => -(b as i32),
        (Some(a), None) => a as i32,
        _ => 0,
    }
}

pub fn strncmp(s1: &str, s2: &str, n: usize) -> i32 {
    let a = s1.as_bytes();
    let b = s2.as_bytes();
    for i in 0..n {
        let ca = a.get(i).copied().unwrap_or(0);
        let cb = b.get(i).copied().unwrap_or(0);
        if ca != cb {
            return ca as i32 - cb as i32;
        }
        if ca == 0 {
            return 0;
        }
    }
    0
}

pub fn strchr(s1: &str, c: char) -> Option<usize> {
    s1.find(c)
}

pub fn strstr(s1: &str, s2: &str) -> Option<usize> {
    s1.find(s2)
}

pub fn tolower(c: u8) -> u8 {
    if c.is_ascii_uppercase() {
        c + (b'a' - b'A')
    } else {
        c
    }
}

pub fn putchar(c: u8) {
    let s = [c];
    let text = String::from_utf8_lossy(&s);
    buffer_print(&text);
}

pub fn puts(s: &str) -> i32 {
    buffer_print(s);
    0
}

/// Parse integer with OpeniBoot prefix rules: `0x`, `0o`, `0d`, `0b`,
/// leading `0` = octal, optional `-`.
pub fn parse_number(s: &str) -> u64 {
    parse_number_u32(s) as u64
}

pub fn parse_number_u32(s: &str) -> u32 {
    let bytes = s.as_bytes();
    let mut p = 0usize;
    let mut neg = false;
    if bytes.get(p) == Some(&b'-') {
        neg = true;
        p += 1;
    }
    let mut base = 10u32;
    if bytes.get(p) == Some(&b'0') {
        match bytes.get(p + 1) {
            Some(b'x') => {
                base = 16;
                p += 2;
            }
            Some(b'o') => {
                base = 8;
                p += 2;
            }
            Some(b'd') => {
                base = 10;
                p += 2;
            }
            Some(b'b') => {
                base = 2;
                p += 2;
            }
            Some(_) => {
                base = 8;
                p += 1;
            }
            None => {}
        }
    }
    let v = strtoul(&bytes[p..], None, base) as u32;
    if neg {
        v.wrapping_neg()
    } else {
        v
    }
}

/// Port of OpeniBoot's `strtoul`. Returns the value and optionally the end
/// index. The original scanned digits and then accumulated right-to-left.
pub fn strtoul(bytes: &[u8], endptr: Option<&mut usize>, base: u32) -> u64 {
    let mut start = 0usize;
    if base == 16 && bytes.starts_with(b"0x") {
        start = 2;
    }
    let max_digit = if base <= 10 {
        b'0' + (base as u8) - 1
    } else {
        b'a' + (base as u8) - 11
    };
    let mut end = start;
    while end < bytes.len() {
        let c = bytes[end];
        if (c >= b'0' && c <= b'9') || (tolower(c) >= b'a' && tolower(c) <= max_digit) {
            end += 1;
        } else {
            break;
        }
    }
    if let Some(ep) = endptr {
        *ep = end;
    }
    let mut result: u64 = 0;
    let mut place: u64 = 1;
    let mut idx = end;
    while idx > start {
        idx -= 1;
        let c = bytes[idx];
        let d = if c.is_ascii_digit() {
            (c - b'0') as u64
        } else if tolower(c) >= b'a' && tolower(c) <= max_digit {
            10 + (tolower(c) - b'a') as u64
        } else {
            continue;
        };
        result = result.wrapping_add(place.wrapping_mul(d));
        place = place.wrapping_mul(base as u64);
    }
    result
}

pub fn strtoul_str(s: &str, endptr: Option<&mut usize>, base: u32) -> u64 {
    strtoul(s.as_bytes(), endptr, base)
}

pub fn hex_to_bytes(hex: &str) -> Vec<u8> {
    let bytes = hex.as_bytes();
    let n = bytes.len() / 2;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let chunk = core::str::from_utf8(&bytes[i * 2..i * 2 + 2]).unwrap_or("00");
        out.push(strtoul(chunk.as_bytes(), None, 16) as u8);
    }
    out
}

pub fn bytes_to_hex(buffer: &[u8]) -> String {
    let mut s = String::with_capacity(buffer.len() * 2);
    for b in buffer {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

/// Split a command line respecting double quotes, backslash escapes, and
/// whitespace. Mirrors `tokenize()` including its realloc growth.
pub fn tokenize(commandline: &str) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    let mut in_arg = false;
    let mut force_arg = false;
    let bytes = commandline.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'"' {
            i += 1;
            if !in_quote {
                in_quote = true;
                force_arg = true;
            } else {
                in_quote = false;
                continue;
            }
        } else if c == b'\\' {
            i += 1;
            if i < bytes.len() {
                let e = bytes[i];
                match e {
                    b'n' => cur.push('\n'),
                    b'r' => cur.push('\r'),
                    b'0' => cur.push('\0'),
                    _ => cur.push(e as char),
                }
                in_arg = true;
                i += 1;
                continue;
            }
        } else if !in_quote && matches!(c, b' ' | b'\t' | b'\r' | b'\n') {
            if in_arg {
                args.push(core::mem::take(&mut cur));
                in_arg = false;
            }
            i += 1;
            continue;
        }

        if !in_arg {
            in_arg = true;
            if !force_arg {
                cur.push(c as char);
                i += 1;
            } else {
                force_arg = false;
            }
        } else if !force_arg {
            cur.push(c as char);
            i += 1;
        } else {
            force_arg = false;
        }
    }
    if in_arg {
        args.push(cur);
    }
    args
}

pub fn tokenize_into(commandline: &str) -> (Vec<String>, usize) {
    let v = tokenize(commandline);
    let n = v.len();
    (v, n)
}

// ---------------------------------------------------------------------------
// Scrollback / console output
// ---------------------------------------------------------------------------

pub fn buffer_print(text: &str) {
    let mut sb = scrollback().lock().unwrap();
    if sb.buffer.len() + text.len() > SCROLLBACK_LEN {
        let overflow = (sb.buffer.len() + text.len()) - SCROLLBACK_LEN;
        if overflow >= sb.buffer.len() {
            sb.buffer.clear();
        } else {
            sb.buffer.drain(..overflow);
        }
    }
    sb.buffer.extend_from_slice(text.as_bytes());
    drop(sb);
    let h = *handler_slot().lock().unwrap();
    if let Some(h) = h {
        h(text);
    }
}

pub fn buffer_printf(text: &str) {
    let mut sb = scrollback().lock().unwrap();
    // Ensure we never re-enter the handler while locked.
    let _ = &mut *sb;
    drop(sb);
    buffer_print(text);
}

pub fn uart_print(text: &str) {
    let bytes = text.as_bytes();
    let mut last = 0usize;
    for i in 0..bytes.len() {
        if bytes[i] == b'\n' && (i == 0 || bytes[i - 1] != b'\r') {
            uart_write(&bytes[last..i]);
            uart_write(b"\r\n");
            last = i + 1;
        }
    }
    if last < bytes.len() {
        uart_write(&bytes[last..]);
    }
}

/// Platform hook: on a host build, UART output is forwarded to the host
/// console.
pub fn uart_write(data: &[u8]) {
    let _ = data;
}

/// Host/std output route for UART; kept separate so tests can ignore it.
pub fn add_printf_handler(handler: Option<PrintfHandler>) -> Option<PrintfHandler> {
    let mut slot = handler_slot().lock().unwrap();
    let old = *slot;
    *slot = handler;
    old
}

pub fn get_scrollback() -> String {
    let sb = scrollback().lock().unwrap();
    String::from_utf8_lossy(&sb.buffer).into_owned()
}

pub fn get_scrollback_bytes() -> Vec<u8> {
    scrollback().lock().unwrap().buffer.clone()
}

pub fn get_scrollback_len() -> usize {
    scrollback().lock().unwrap().buffer.len()
}

pub fn buffer_flush(length: usize) -> Vec<u8> {
    let mut sb = scrollback().lock().unwrap();
    let n = length.min(sb.buffer.len());
    let out = sb.buffer[..n].to_vec();
    sb.buffer.drain(..n);
    out
}

/// Dump memory as 32-bit words. `read_word` is used so this works both for
/// raw addresses and for safer callers.
pub fn dump_memory_with(start: u32, length: i32, mut read: impl FnMut(u32) -> u32, mut emit: impl FnMut(&str)) {
    let mut cur = start;
    let mut x = 0;
    while (cur as i64) < start as i64 + length as i64 {
        if x == 0 {
            emit(&format!("0x{:08x}:", cur));
        }
        emit(&format!(" {:08x}", read(cur)));
        if x == 1 {
            emit(" ");
        }
        if x == 3 {
            emit("\n");
            x = 0;
        } else {
            x += 1;
        }
        cur = cur.wrapping_add(4);
    }
    emit("\n");
}

pub fn buffer_dump_memory_with(start: u32, length: i32, read: impl FnMut(u32) -> u32) {
    dump_memory_with(start, length, read, |s| buffer_printf(s));
}

pub fn buffer_dump_memory(start: u32, length: i32) {
    buffer_dump_memory_with(start, length, |a| unsafe { *(a as *const u32) });
}

pub fn buffer_dump_memory2(start: u32, length: i32, width: i32) {
    let mut cur = start;
    let mut x = 0;
    while (cur as i64) < start as i64 + length as i64 {
        if x == 0 {
            buffer_printf(&format!("0x{:08x}:", cur));
        }
        buffer_printf(&format!(" {:08x}", unsafe { *(cur as *const u32) }));
        if x == width - 1 {
            buffer_printf("\r\n");
            x = 0;
        } else {
            x += 1;
        }
        cur = cur.wrapping_add(4);
    }
    buffer_printf("\r\n");
}

pub fn hexdump(start: *const u8, length: i32) {
    let mut cur = start as usize;
    let end = cur.wrapping_add(length as usize);
    let mut x = 0;
    let mut line = [0u8; 16];
    let mut idx = 0usize;
    while cur < end {
        if x == 0 {
            buffer_printf(&format!("{:08x} ", cur));
        }
        let word = unsafe { core::ptr::read_unaligned(cur as *const u32).to_le() };
        let mem_bytes = word.to_ne_bytes();
        for &b in &mem_bytes {
            buffer_printf(&format!(" {:02x}", b));
            line[idx] = b;
            idx = (idx + 1) % 16;
        }
        if x == 1 {
            buffer_printf(" ");
        }
        if x == 3 {
            buffer_printf("  |");
            for &b in &line {
                buffer_printf(&if (32..=126).contains(&b) {
                    (b as char).to_string()
                } else {
                    ".".to_string()
                });
            }
            buffer_printf("|\r\n");
            x = 0;
        } else {
            x += 1;
        }
        cur = cur.wrapping_add(4);
    }
    buffer_printf("\r\n");
}

pub fn hexdump_bytes(start: &[u8]) {
    let addr = start.as_ptr() as usize;
    let mut off = 0usize;
    while off < start.len() {
        let line_len = (start.len() - off).min(16);
        buffer_printf(&format!("{:08x} ", addr + off));
        for i in 0..line_len {
            if i == 8 {
                buffer_printf(" ");
            }
            buffer_printf(&format!(" {:02x}", start[off + i]));
        }
        for _ in line_len..16 {
            buffer_printf("   ");
        }
        buffer_printf("  |");
        for &b in &start[off..off + line_len] {
            buffer_printf(&if (32..=126).contains(&b) {
                (b as char).to_string()
            } else {
                ".".to_string()
            });
        }
        buffer_printf("|\r\n");
        off += line_len;
    }
    buffer_printf("\r\n");
}

// ---------------------------------------------------------------------------
// CRC-32 / Adler-32
// ---------------------------------------------------------------------------

const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut j = 0;
        while j < 8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB88320;
            } else {
                crc >>= 1;
            }
            j += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
};

/// Port of zlib's `crc32` as used in `util.c`. If `checksum` is `Some`, it is
/// used as the initial value and updated.
pub fn crc32(checksum: Option<u32>, buffer: &[u8]) -> u32 {
    let mut crc = checksum.unwrap_or(0) ^ 0xFFFF_FFFF;
    for &b in buffer {
        crc = CRC_TABLE[((crc ^ b as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

pub const BASE: u64 = 65521;
pub const NMAX: usize = 5000;

pub fn adler32(buf: &[u8]) -> u32 {
    let mut s1: u64 = 1;
    let mut s2: u64 = 0;
    let mut data = buf;
    while !data.is_empty() {
        let k = data.len().min(NMAX);
        for &b in &data[..k] {
            s1 += b as u64;
            s2 += s1;
        }
        s1 %= BASE;
        s2 %= BASE;
        data = &data[k..];
    }
    (((s2 << 16) | s1) & 0xffff_ffff) as u32
}

pub fn next_power_of_two(n: u32) -> u32 {
    if n == 0 {
        return 1;
    }
    let val = 1u32 << (31 - n.leading_zeros());
    if n % val != 0 {
        val.wrapping_mul(2)
    } else {
        val
    }
}

pub fn auto_store_slice(dst: &mut [u8], val: u32) {
    match dst.len() {
        0 => {}
        1 => dst[0] = val as u8,
        2 => dst[..2].copy_from_slice(&(val as u16).to_ne_bytes()),
        4 => dst[..4].copy_from_slice(&val.to_ne_bytes()),
        _ => {}
    }
}

pub unsafe fn auto_store(ptr: *mut u8, size: usize, val: u32) {
    match size {
        0 => {}
        1 => *ptr = val as u8,
        2 => core::ptr::write_unaligned(ptr as *mut u16, val as u16),
        4 => core::ptr::write_unaligned(ptr as *mut u32, val),
        _ => {}
    }
}

pub fn ceil_divide(val: u64, amt: u64) -> u64 {
    (val + amt - 1) / amt
}

pub fn round_up(val: u64, amt: u64) -> u64 {
    ceil_divide(val, amt) * amt
}

/// Re-export of the printf module's error renderer.
pub fn strerr(err: u32) -> String {
    printf::strerr(err)
}
