//! NVRAM environment variable storage (port of `nvram.c` / `nvram.h`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::error::*;
use crate::mtd::{self, Mtd, MtdUsage};
use crate::util;
use crate::alloc::sync::{Arc, Mutex, OnceLock};

pub const NVRAM_START: u64 = 0xFC000;
pub const NVRAM_SIZE: usize = 0x2000;

#[derive(Clone, Copy, Debug)]
#[repr(C, packed)]
pub struct NvRamInfo {
    pub ck_byte_seed: u8,
    pub ck_byte: u8,
    pub size: u16,
    pub type_: [u8; 12],
}

#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct NvRamData {
    pub adler: u32,
    pub epoch: u32,
}

#[derive(Clone, Debug)]
pub struct NvRamAtom {
    pub offset: usize,
    pub info: NvRamInfo,
    pub size: u32,
    pub data_start: usize,
}

#[derive(Clone, Debug)]
pub struct EnvironmentVar {
    pub name: String,
    pub value: String,
}

struct NvramState {
    bank1_data: Vec<u8>,
    bank2_data: Vec<u8>,
    newest_data: Vec<u8>,
    bank1_atoms: Option<Vec<NvRamAtom>>,
    bank2_atoms: Option<Vec<NvRamAtom>>,
    oldest_bank: u64,
    variables: Vec<EnvironmentVar>,
    loaded: bool,
    newest_is_bank2: bool,
}

impl Default for NvramState {
    fn default() -> Self {
        NvramState {
            bank1_data: Vec::new(),
            bank2_data: Vec::new(),
            newest_data: Vec::new(),
            bank1_atoms: None,
            bank2_atoms: None,
            oldest_bank: NVRAM_START,
            variables: Vec::new(),
            loaded: false,
            newest_is_bank2: false,
        }
    }
}

static NVRAM: OnceLock<Mutex<NvramState>> = OnceLock::new();

fn state() -> &'static Mutex<NvramState> {
    NVRAM.get_or_init(|| Mutex::new(NvramState::default()))
}

fn nvram_device() -> Option<Arc<Mutex<Mtd>>> {
    mtd::mtd_find_usage(MtdUsage::BootImages)
}

fn check_nvram_info(data: &[u8], info: &NvRamInfo) -> u8 {
    let mut c: u32 = info.ck_byte_seed as u32;
    for i in 0x2..0x10 {
        if i < data.len() {
            c = (c + data[i] as u32) & 0xffff;
        }
    }
    while c > 0xff {
        c = (c >> 8) + (c & 0xff);
    }
    c as u8
}

fn type_string(t: &[u8; 12]) -> String {
    let end = t.iter().position(|&c| c == 0).unwrap_or(t.len());
    String::from_utf8_lossy(&t[..end]).into_owned()
}

fn read_atoms(bank_data: &[u8]) -> Option<Vec<NvRamAtom>> {
    let mut atoms = Vec::new();
    let mut pos = 0usize;
    while pos < NVRAM_SIZE && pos + 16 <= bank_data.len() {
        let b = &bank_data[pos..pos + 16];
        let info = NvRamInfo {
            ck_byte_seed: b[0],
            ck_byte: b[1],
            size: u16::from_le_bytes([b[2], b[3]]),
            type_: b[4..16].try_into().ok()?,
        };
        let size = (info.size as u32) << 4;
        if size < 16 || pos + size as usize > bank_data.len() {
            return None;
        }
        if check_nvram_info(b, &info) != info.ck_byte {
            return None;
        }
        atoms.push(NvRamAtom {
            offset: pos,
            info,
            size,
            data_start: pos + 16,
        });
        pos += size as usize;
    }
    if pos != NVRAM_SIZE {
        // The C loop requires the bank to be filled exactly to NVRAM_SIZE.
        if pos < bank_data.len() {
            return None;
        }
    }
    let ck = atoms.iter().find(|a| type_string(&a.info.type_) == "nvram")?;
    let dstart = ck.data_start;
    if dstart + 8 > bank_data.len() {
        return None;
    }
    let adler = u32::from_le_bytes(bank_data[dstart..dstart + 4].try_into().ok()?);
    if adler != util::adler32(&bank_data[0x14..NVRAM_SIZE]) {
        return None;
    }
    Some(atoms)
}

fn find_atom<'a>(atoms: &'a [NvRamAtom], ty: &str) -> Option<&'a NvRamAtom> {
    atoms.iter().find(|a| type_string(&a.info.type_) == ty)
}

fn load_environment(atoms: &[NvRamAtom], bank_data: &[u8]) -> Vec<EnvironmentVar> {
    let mut vars = Vec::new();
    let Some(common) = find_atom(atoms, "common") else {
        return vars;
    };
    let start = common.data_start;
    let end = (common.offset + common.size as usize).min(bank_data.len());
    if start >= end {
        return vars;
    }
    let data = &bank_data[start..end];
    let mut pos = 0usize;
    while pos < data.len() {
        let entry_start = pos;
        while pos < data.len() && data[pos] != 0 {
            pos += 1;
        }
        let entry = &data[entry_start..pos];
        if entry.is_empty() {
            if pos >= data.len() {
                break;
            }
            pos += 1;
            continue;
        }
        let (name, value) = match entry.iter().position(|&c| c == b'=') {
            Some(eq) => (
                String::from_utf8_lossy(&entry[..eq]).into_owned(),
                String::from_utf8_lossy(&entry[eq + 1..]).into_owned(),
            ),
            None => (String::from_utf8_lossy(entry).into_owned(), String::new()),
        };
        vars.push(EnvironmentVar { name, value });
        if pos >= data.len() {
            break;
        }
        pos += 1;
    }
    vars
}

pub fn nvram_setup() -> u32 {
    let Some(dev) = nvram_device() else {
        return ENOENT;
    };
    {
        let mut d = dev.lock().unwrap();
        d.prepare();
        let mut bank1 = vec![0u8; NVRAM_SIZE];
        let mut bank2 = vec![0u8; NVRAM_SIZE];
        d.read(NVRAM_START, &mut bank1);
        d.read(NVRAM_START + NVRAM_SIZE as u64, &mut bank2);
        d.finish();

        let bank1_atoms = read_atoms(&bank1);
        let bank2_atoms = read_atoms(&bank2);
        if bank1_atoms.is_some() {
            util::buffer_printf("Successfully loaded bank1 nvram\r\n");
        }
        if bank2_atoms.is_some() {
            util::buffer_printf("Successfully loaded bank2 nvram\r\n");
        }
        if bank1_atoms.is_none() && bank2_atoms.is_none() {
            util::buffer_printf("Could not load either bank1 nor bank2 nvram!\r\n");
            return EIO;
        }

        let ck1 = bank1_atoms
            .as_ref()
            .and_then(|a| find_atom(a, "nvram"))
            .map(|a| {
                u32::from_le_bytes(
                    bank1[a.data_start + 4..a.data_start + 8]
                        .try_into()
                        .unwrap(),
                )
            });
        let ck2 = bank2_atoms
            .as_ref()
            .and_then(|a| find_atom(a, "nvram"))
            .map(|a| {
                u32::from_le_bytes(
                    bank2[a.data_start + 4..a.data_start + 8]
                        .try_into()
                        .unwrap(),
                )
            });

        let mut st = state().lock().unwrap();
        let (oldest, newest_data, newest_atoms, newest_is_bank2) =
            match (bank1_atoms.as_ref(), bank2_atoms.as_ref(), ck1, ck2) {
                (Some(_), Some(_), None, Some(_)) => (
                    NVRAM_START + NVRAM_SIZE as u64,
                    bank2.clone(),
                    bank2_atoms.clone(),
                    true,
                ),
                (Some(_), Some(_), Some(_), None) => (
                    NVRAM_START,
                    bank1.clone(),
                    bank1_atoms.clone(),
                    false,
                ),
                (Some(_), Some(_), Some(e1), Some(e2)) => {
                    if e1 < e2 {
                        (NVRAM_START, bank2.clone(), bank2_atoms.clone(), true)
                    } else {
                        (
                            NVRAM_START + NVRAM_SIZE as u64,
                            bank1.clone(),
                            bank1_atoms.clone(),
                            false,
                        )
                    }
                }
                (None, Some(_), _, _) => (
                    NVRAM_START + NVRAM_SIZE as u64,
                    bank2.clone(),
                    bank2_atoms.clone(),
                    true,
                ),
                (Some(_), None, _, _) => (
                    NVRAM_START,
                    bank1.clone(),
                    bank1_atoms.clone(),
                    false,
                ),
                (Some(_), Some(_), _, _) => {
                    // Both banks have no usable epoch field; keep bank1.
                    (
                        NVRAM_START + NVRAM_SIZE as u64,
                        bank1.clone(),
                        bank1_atoms.clone(),
                        false,
                    )
                }
                (None, None, _, _) => return EIO,
            };
        st.bank1_data = bank1;
        st.bank2_data = bank2;
        st.newest_data = newest_data.clone();
        st.bank1_atoms = bank1_atoms;
        st.bank2_atoms = bank2_atoms;
        st.oldest_bank = oldest;
        st.variables = newest_atoms
            .as_ref()
            .map(|a| load_environment(a, &newest_data))
            .unwrap_or_default();
        st.loaded = true;
        st.newest_is_bank2 = newest_is_bank2;
    }
    SUCCESS
}

pub fn nvram_save() {
    let Some(dev) = nvram_device() else {
        return;
    };
    {
        let mut st = state().lock().unwrap();
        if !st.loaded {
            return;
        }
        let atoms = if st.newest_is_bank2 {
            st.bank2_atoms.clone()
        } else {
            st.bank1_atoms.clone()
        };
        let Some(atoms) = atoms else {
            return;
        };
        // Update the "common" atom payload.
        if let Some(common) = find_atom(&atoms, "common") {
            let payload_start = common.data_start;
            let payload_len = common.size as usize - 16;
            let payload_end = payload_start + payload_len;
            let mut payload = vec![0u8; payload_len];
            let mut pos = 0usize;
            for var in &st.variables {
                if var.name.is_empty() {
                    break;
                }
                let entry = format!("{}={}\0", var.name, var.value);
                let bytes = entry.as_bytes();
                if pos + bytes.len() > payload.len() {
                    break;
                }
                payload[pos..pos + bytes.len()].copy_from_slice(bytes);
                pos += bytes.len();
            }
            // Keep an extra terminating NUL, matching C's empty-entry sentinel.
            st.newest_data[payload_start..payload_end].copy_from_slice(&payload);
        }
        // Increment epoch and refresh adler.
        if let Some(ck) = find_atom(&atoms, "nvram") {
            let dstart = ck.data_start;
            if dstart + 8 <= st.newest_data.len() {
                let epoch = u32::from_le_bytes(
                    st.newest_data[dstart + 4..dstart + 8].try_into().unwrap(),
                );
                st.newest_data[dstart + 4..dstart + 8]
                    .copy_from_slice(&epoch.wrapping_add(1).to_le_bytes());
                let adler = util::adler32(&st.newest_data[0x14..NVRAM_SIZE]);
                st.newest_data[dstart..dstart + 4].copy_from_slice(&adler.to_le_bytes());
            }
        }
        let mut offset = st.oldest_bank;
        let data = st.newest_data.clone();
        // Verify checksums for atoms after mutation and write.
        for atom in &atoms {
            let info_bytes = &data[atom.offset..atom.offset + 16];
            let mut info = atom.info;
            // Recompute check byte from modified payload.
            let mut c: u32 = info.ck_byte_seed as u32;
            for i in 2..0x10 {
                c = (c + info_bytes[i] as u32) & 0xffff;
            }
            while c > 0xff {
                c = (c >> 8) + (c & 0xff);
            }
            info.ck_byte = c as u8;
            let mut d = dev.lock().unwrap();
            d.prepare();
            let mut hdr = info_bytes.to_vec();
            hdr[1] = info.ck_byte;
            d.write(offset, &hdr);
            offset += 16;
            let payload = &data[atom.offset + 16..atom.offset + atom.size as usize];
            d.write(offset, payload);
            offset += payload.len() as u64;
            d.finish();
        }
        let extra = packed_info(&st.newest_data, &atoms, &dev);
        let _ = extra;
        drop(st);
    }
    // Reload after save so the two banks swap roles just like the original.
    let mut s = state().lock().unwrap();
    s.bank1_atoms = None;
    s.bank2_atoms = None;
    s.loaded = false;
    drop(s);
    nvram_setup();
}

fn packed_info(_data: &[u8], _atoms: &[NvRamAtom], _dev: &Arc<Mutex<Mtd>>) {}

pub fn nvram_getvar(name: &str) -> Option<String> {
    let st = state().lock().unwrap();
    st.variables
        .iter()
        .find(|v| v.name == name)
        .map(|v| v.value.clone())
}

pub fn nvram_setvar(name: &str, value: &str) {
    let mut st = state().lock().unwrap();
    if let Some(v) = st.variables.iter_mut().find(|v| v.name == name) {
        v.value = value.to_string();
        return;
    }
    // The C implementation prepends newly-created variables to its linked
    // list, so match that ordering for `printenv` and save output.
    st.variables.insert(
        0,
        EnvironmentVar {
            name: name.to_string(),
            value: value.to_string(),
        },
    );
}

pub fn nvram_listvars() {
    let st = state().lock().unwrap();
    for v in &st.variables {
        util::buffer_printf(&format!("{} = {}\r\n", v.name, v.value));
    }
}

fn cmd_printenv(_argv: &[String]) -> u32 {
    nvram_listvars();
    SUCCESS
}

fn cmd_setenv(argv: &[String]) -> u32 {
    if argv.len() < 3 {
        util::buffer_printf(&format!("Usage: {} <name> <value>\r\n", argv[0]));
        return EINVAL;
    }
    nvram_setvar(&argv[1], &argv[2]);
    util::buffer_printf(&format!("Set {} = {}\r\n", argv[1], argv[2]));
    SUCCESS
}

fn cmd_saveenv(_argv: &[String]) -> u32 {
    util::buffer_printf("Saving environment, this may take awhile...\r\n");
    nvram_save();
    util::buffer_printf("Environment saved\r\n");
    SUCCESS
}

pub fn register_commands() {
    crate::commands::register_commands(&[
        crate::commands::OpibCommand {
            name: "printenv",
            description: "list the environment variables in nvram",
            routine: cmd_printenv,
        },
        crate::commands::OpibCommand {
            name: "setenv",
            description: "sets an environment variable",
            routine: cmd_setenv,
        },
        crate::commands::OpibCommand {
            name: "saveenv",
            description: "saves the environment variables in nvram",
            routine: cmd_saveenv,
        },
    ]);
}
