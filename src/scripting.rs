//! Boot script handling (port of `scripting.c`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::commands;
use crate::hfs::{bdev as hfs_bdev, fs as hfs_fs};
use crate::util;

/// Load a file from an HFS volume. Returns `None` if the path cannot be
/// opened or resolves to a directory.
pub fn script_load_hfs_file(disk: i32, part: i32, path: &str) -> Option<Vec<u8>> {
    let dev = match hfs_bdev::bdevfs_open(disk, part) {
        Some(dev) => dev,
        None => {
            util::buffer_printf(&format!(
                "fs: Cannot open partition hd{},{}.\n",
                disk, part
            ));
            return None;
        }
    };
    let mut volume = dev.volume;
    let data = hfs_fs::read_file_from_path(&mut volume, path);
    hfs_bdev::bdevfs_close(dev);
    if data.is_none() {
        util::buffer_printf(&format!(
            "scripting: No such file or directory {}.\n",
            path
        ));
    }
    data
}

/// Resolve an OpeniBoot URI:
/// * `(hdX,Y)/path` — HFS path
/// * `/path` — path on system partition (hd0,0)
/// * `address+size` — raw memory range
pub fn script_load_file(id: &str) -> Option<Vec<u8>> {
    if let Some(rest) = id.strip_prefix('(') {
        let mut ptr = rest;
        if ptr.starts_with("hd") {
            ptr = &ptr[2..];
        }
        if let Some(end_paren) = ptr.find(')') {
            let inside = &ptr[..end_paren];
            let after = &ptr[end_paren + 1..];
            let (num, part) = match inside.split_once(',') {
                Some((d, p)) => (d, util::parse_number_u32(p) as i32),
                None => (inside, 0),
            };
            let device = util::parse_number_u32(num) as i32;
            return script_load_hfs_file(device, part, after);
        }
    } else if id.starts_with('/') {
        return script_load_hfs_file(0, 0, id);
    } else if id.as_bytes().first().is_some_and(|c| c.is_ascii_digit()) {
        if let Some((addr, sz)) = id.split_once('+') {
            let size = util::parse_number_u32(sz) as usize;
            let address = util::parse_number_u32(addr) as usize;
            let slice = unsafe { core::slice::from_raw_parts(address as *const u8, size) };
            return Some(slice.to_vec());
        } else {
            util::buffer_printf(
                "scripting: Invalid memory location, must be in the format location+size.\n",
            );
            return None;
        }
    }
    util::buffer_printf(&format!("scripting: Badly formatted URI, {}\n", id));
    None
}

/// Split a script into lines, replacing `\n` with NUL terminators as the C
/// implementation did in-place.
pub fn script_split_file(data: &mut [u8]) -> Vec<Vec<u8>> {
    for b in data.iter_mut() {
        if *b == b'\n' {
            *b = 0;
        }
    }
    let mut ret: Vec<Vec<u8>> = Vec::new();
    let mut start = 0usize;
    for i in 0..data.len() {
        if data[i] == 0 {
            ret.push(data[start..i].to_vec());
            start = i + 1;
        }
    }
    if start < data.len() {
        ret.push(data[start..].to_vec());
    }
    ret
}

pub fn script_run_command(command: &str) -> u32 {
    let argv = commands::command_parse(command);
    commands::command_run(&argv)
}

pub fn script_run_commands(cmds: &[Vec<u8>]) -> i32 {
    for c in cmds {
        let s = String::from_utf8_lossy(c);
        util::buffer_printf(&format!("scripting: {}\n", s));
        let ret = script_run_command(&s);
        if ret != 0 {
            util::buffer_printf(&format!("scripting: Failed to run command '{}'.\n", s));
            return ret as i32;
        }
    }
    0
}

pub fn script_run_file(path: &str) -> i32 {
    let mut data = match script_load_file(path) {
        Some(d) => d,
        None => {
            util::buffer_printf(&format!("scripting: Failed to load file '{}'.\n", path));
            return -1;
        }
    };
    let cmds = script_split_file(&mut data);
    script_run_commands(&cmds)
}
