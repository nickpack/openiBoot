//! Syscfg partition parsing (port of `syscfg.c` / `syscfg.h`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::error::*;
use crate::mtd::{self, Mtd, MtdUsage};
use crate::util;
use crate::alloc::sync::{Arc, Mutex, OnceLock};

pub const SCFG_MAGIC: u32 = 0x53436667;
pub const CNTB_MAGIC: u32 = 0x434e5442;
pub const SCFG_LOCATION: u64 = 0x4000;
pub const SCFG_PXCL: u32 = 0x5078436C;
pub const SCFG_MTCL: u32 = 0x4D74436C;

#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct SCfgHeader {
    pub magic: u32,
    pub bytes_used: u32,
    pub bytes_total: u32,
    pub version: u32,
    pub unknown: u32,
    pub entries: u32,
}

#[derive(Clone, Debug, Default)]
pub struct OibSyscfgEntry {
    pub type_: i32,
    pub size: u32,
    pub data: Vec<u8>,
}

struct SyscfgState {
    header: SCfgHeader,
    entries: Vec<OibSyscfgEntry>,
    loaded: bool,
}

static SYSCFG: OnceLock<Mutex<SyscfgState>> = OnceLock::new();

fn state() -> &'static Mutex<SyscfgState> {
    SYSCFG.get_or_init(|| {
        Mutex::new(SyscfgState {
            header: SCfgHeader::default(),
            entries: Vec::new(),
            loaded: false,
        })
    })
}

fn syscfg_device() -> Option<Arc<Mutex<Mtd>>> {
    mtd::mtd_find_usage(MtdUsage::BootImages)
}

pub fn syscfg_setup() -> i32 {
    let Some(dev) = syscfg_device() else {
        return -1;
    };
    let mut d = dev.lock().unwrap();
    d.prepare();
    let mut hdr_bytes = [0u8; 24];
    if failed(d.read(SCFG_LOCATION, &mut hdr_bytes)) {
        d.finish();
        return -1;
    }
    let header = SCfgHeader {
        magic: u32::from_le_bytes(hdr_bytes[0..4].try_into().unwrap()),
        bytes_used: u32::from_le_bytes(hdr_bytes[4..8].try_into().unwrap()),
        bytes_total: u32::from_le_bytes(hdr_bytes[8..12].try_into().unwrap()),
        version: u32::from_le_bytes(hdr_bytes[12..16].try_into().unwrap()),
        unknown: u32::from_le_bytes(hdr_bytes[16..20].try_into().unwrap()),
        entries: u32::from_le_bytes(hdr_bytes[20..24].try_into().unwrap()),
    };
    if header.magic != SCFG_MAGIC {
        d.finish();
        util::buffer_printf("syscfg: cannot find readable syscfg partition!\r\n");
        return -1;
    }
    util::buffer_printf(&format!(
        "syscfg: found version 0x{:08x} with {} entries using {} of {} bytes\r\n",
        header.version, header.entries, header.bytes_used, header.bytes_total
    ));
    let mut entries = Vec::with_capacity(header.entries as usize);
    let mut cursor = SCFG_LOCATION + 24;
    for _ in 0..header.entries {
        let mut buf = [0u8; 20];
        if failed(d.read(cursor, &mut buf)) {
            break;
        }
        let magic = u32::from_le_bytes(buf[0..4].try_into().unwrap());
        if magic != CNTB_MAGIC {
            entries.push(OibSyscfgEntry {
                type_: magic as i32,
                size: 16,
                data: buf[4..20].to_vec(),
            });
        } else {
            let type_ = u32::from_le_bytes(buf[4..8].try_into().unwrap()) as i32;
            let size = u32::from_le_bytes(buf[8..12].try_into().unwrap());
            let offset = u32::from_le_bytes(buf[12..16].try_into().unwrap());
            let mut data = vec![0u8; size as usize];
            d.read(SCFG_LOCATION + offset as u64, &mut data);
            entries.push(OibSyscfgEntry { type_, size, data });
        }
        cursor += 20;
    }
    d.finish();
    drop(d);
    let mut st = state().lock().unwrap();
    st.header = header;
    st.entries = entries;
    st.loaded = true;
    0
}

pub fn syscfg_get_entry(type_: u32) -> Option<Vec<u8>> {
    let st = state().lock().unwrap();
    st.entries
        .iter()
        .find(|e| e.type_ as u32 == type_)
        .map(|e| e.data.clone())
}

/// C-style variant returning the length and data.
pub fn syscfg_get_entry_raw(type_: u32, size: &mut i32) -> Option<Vec<u8>> {
    let st = state().lock().unwrap();
    let e = st.entries.iter().find(|e| e.type_ as u32 == type_)?;
    *size = e.size as i32;
    Some(e.data.clone())
}

pub fn syscfg_list() {
    let st = state().lock().unwrap();
    let _ = st.header.entries;
    for e in &st.entries {
        let tp = (e.type_ as u32).to_le_bytes();
        util::buffer_printf(&format!(
            "{}{}{}{}: ",
            tp[3] as char, tp[2] as char, tp[1] as char, tp[0] as char
        ));
        for &b in &e.data {
            util::buffer_printf(&format!("{}", b as char));
        }
        util::buffer_printf("\r\n");
    }
}

fn cmd_syscfg_list(_argv: &[String]) -> u32 {
    syscfg_list();
    SUCCESS
}

pub fn register_commands() {
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "syscfg_list",
        description: "List all syscfg entries.",
        routine: cmd_syscfg_list,
    });
}
