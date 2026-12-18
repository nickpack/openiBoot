//! HFS+ utility functions (port of `hfs/utility.c`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::hfs::hfsplus::HFSUniStr255;

pub fn hfs_panic(msg: &str) -> ! {
    crate::util::buffer_printf(&format!("{}\n", msg));
    crate::util::panic()
}

pub fn print_unicode(s: &HFSUniStr255) {
    let mut out = String::new();
    for i in 0..(s.length as usize).min(255) {
        out.push((s.unicode[i] & 0xff) as u8 as char);
    }
    crate::util::buffer_printf(&out);
}

pub fn unicode_to_ascii(s: &HFSUniStr255) -> String {
    let mut bytes = Vec::with_capacity(s.length as usize + 1);
    for i in 0..(s.length as usize).min(255) {
        bytes.push((s.unicode[i] & 0xff) as u8);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}
