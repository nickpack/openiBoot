//! High-level HFS+ filesystem helpers and commands (port of `hfs/fs.c`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use core::sync::atomic::{AtomicI32, Ordering};

use crate::commands::{register_command, OpibCommand};
use crate::error::{EINVAL, EIO, ENOENT, SUCCESS};
use crate::hfs::bdev::{bdevfs_close, bdevfs_open};
use crate::hfs::catalog::{
    get_folder_contents, get_record_from_path, new_file, remove_file,
};
use crate::hfs::common::*;
use crate::hfs::hfscompress::decmpfs_from_bytes;
use crate::hfs::hfsplus::*;
use crate::hfs::rawfile::{allocate, open_raw_file_for_file};
use crate::hfs::utility::print_unicode;
use crate::hfs::volume::{update_volume, Volume};
use crate::hfs::xattr::{get_all_extended_attributes, get_attribute};
use crate::util;

#[allow(non_upper_case_globals)]
pub static mut HasFSInit: i32 = FALSE;

static SILENCE: AtomicI32 = AtomicI32::new(0);

pub fn hfs_setsilence(s: i32) {
    SILENCE.store(s, Ordering::SeqCst);
}

pub fn hfs_silence() -> i32 {
    SILENCE.load(Ordering::SeqCst)
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct ExtentListItem {
    pub start_block: u32,
    pub block_count: u32,
}

#[derive(Clone, Default, Debug)]
pub struct ExtentList {
    pub num_extents: u32,
    pub extents: Vec<ExtentListItem>,
}

pub fn fs_setup() -> u32 {
    SUCCESS
}

pub fn write_to_hfs_file(
    file: &mut HFSPlusCatalogFile,
    buffer: &[u8],
    volume: &mut Volume,
) -> bool {
    if (file.permissions.owner_flags & UF_COMPRESSED) != 0 {
        // Original code panics on compressed files (openHFSPlusCompressed is
        // commented out and `io` stays NULL).
        crate::hfs::utility::hfs_panic("file is compressed");
    }

    let Some(mut io) = open_raw_file_for_file(file, volume) else {
        crate::hfs::utility::hfs_panic("error opening file");
    };
    {
        let Some(raw) = io.as_raw_file() else {
            crate::hfs::utility::hfs_panic("error opening file");
        };
        if !allocate(raw, buffer.len() as u64) {
            crate::hfs::utility::hfs_panic("error allocating file");
        }
    }
    if !io.write(0, buffer) {
        crate::hfs::utility::hfs_panic("error writing");
    }
    io.close();
    true
}

/// Alias matching the original C spelling.
pub fn writeToHFSFile(file: &mut HFSPlusCatalogFile, buffer: &[u8], volume: &mut Volume) -> bool {
    write_to_hfs_file(file, buffer, volume)
}

pub fn add_hfs(volume: &mut Volume, buffer: &[u8], out_file_name: &str) -> bool {
    let existing = get_record_from_path(out_file_name, volume, None, None);
    if let Some(record) = existing {
        match record {
            HFSPlusCatalogRecord::File(mut file) => {
                write_to_hfs_file(&mut file, buffer, volume)
            }
            _ => false,
        }
    } else {
        if new_file(out_file_name, volume) == 0 {
            return false;
        }
        let Some(HFSPlusCatalogRecord::File(mut file)) =
            get_record_from_path(out_file_name, volume, None, None)
        else {
            return false;
        };
        write_to_hfs_file(&mut file, buffer, volume)
    }
}

pub fn add_hfs_with_size(
    volume: &mut Volume,
    buffer: &[u8],
    size: usize,
    out_file_name: &str,
) -> bool {
    let n = size.min(buffer.len());
    add_hfs(volume, &buffer[..n], out_file_name)
}

pub fn grow_hfs(volume: &mut Volume, new_size: u64) -> bool {
    let block_size = unsafe { (*volume.volume_header).block_size };
    if block_size == 0 {
        return false;
    }
    let new_blocks_u64 = new_size / block_size as u64;
    if new_blocks_u64 > u32::MAX as u64 {
        return false;
    }
    let new_blocks = new_blocks_u64 as u32;
    let total_blocks = unsafe { (*volume.volume_header).total_blocks };
    if new_blocks <= total_blocks {
        util::buffer_printf("Cannot shrink volume\r\n");
        return false;
    }

    let blocks_to_grow = new_blocks - total_blocks;
    let new_map_size = new_blocks as u64 / 8;

    let alloc_logical = unsafe { (*volume.volume_header).allocation_file.logical_size };
    if alloc_logical < new_map_size {
        let needed_map_blocks = (new_map_size - alloc_logical) / block_size as u64;
        let free_blocks = unsafe { (*volume.volume_header).free_blocks };
        if (free_blocks as u64) < needed_map_blocks {
            util::buffer_printf("Not enough room to allocate new allocation map blocks\r\n");
            return false;
        }
        let ok = match volume.allocation_file.as_mut() {
            Some(io) => match io.as_raw_file() {
                Some(raw) => allocate(raw, new_map_size),
                None => false,
            },
            None => false,
        };
        hfs_assert(ok, "allocate");
    }

    // Unreserve last block.
    let last_old = unsafe { (*volume.volume_header).total_blocks }.wrapping_sub(1);
    crate::hfs::rawfile::set_block_used(volume, last_old, false);

    // Clear allocation map bytes for the newly added blocks.
    let zero = [0u8; 1];
    let mut i = (total_blocks as u64 / 8) + 1;
    while i < new_map_size {
        let ok = match volume.allocation_file.as_mut() {
            Some(io) => io.write(i, &zero),
            None => false,
        };
        hfs_assert(ok, "WRITE");
        i += 1;
    }

    // Extend backing store size.
    if new_size > 0 {
        let ok = volume.image.write(new_size - 1, &zero);
        hfs_assert(ok, "WRITE");
    }

    unsafe {
        (*volume.volume_header).total_blocks = new_blocks;
        (*volume.volume_header).free_blocks = (*volume.volume_header)
            .free_blocks
            .wrapping_add(blocks_to_grow);
    }

    // Reserve the new last block for the alternate volume header.
    let last_new = unsafe { (*volume.volume_header).total_blocks }.wrapping_sub(1);
    crate::hfs::rawfile::set_block_used(volume, last_new, true);

    update_volume(volume);
    true
}

pub fn remove_all_in_folder(folder_id: HFSCatalogNodeID, volume: &mut Volume, parent_name: &str) {
    let list = match get_folder_contents(folder_id, volume) {
        Some(l) => l,
        None => return,
    };
    let mut parent = parent_name.to_string();
    if parent.is_empty() {
        parent = "/".to_string();
    }
    for item in list {
        let name = crate::hfs::utility::unicode_to_ascii(&item.name);
        if parent == "/" && (name.is_empty() || name.starts_with(".HFS+ Private Directory Data")) {
            continue;
        }
        let full_name = if parent == "/" {
            format!("/{}", name)
        } else if parent.ends_with('/') {
            format!("{}{}", parent, name)
        } else {
            format!("{}/{}", parent, name)
        };
        match item.record {
            Some(HFSPlusCatalogRecord::Folder(folder)) => {
                remove_all_in_folder(folder.folder_id, volume, &full_name);
            }
            Some(_) => {
                util::buffer_printf(&format!("{}\r\n", full_name));
                remove_file(&full_name, volume);
            }
            None => {}
        }
    }
    if parent != "/" {
        util::buffer_printf(&format!("{}\r\n", parent));
        remove_file(&parent, volume);
    }
}

/// Alias matching the original C spelling.
pub fn removeAllInFolder(folder_id: HFSCatalogNodeID, volume: &mut Volume, parent_name: &str) {
    remove_all_in_folder(folder_id, volume, parent_name);
}

pub fn display_folder(folder_id: HFSCatalogNodeID, volume: &mut Volume) {
    let list = match get_folder_contents(folder_id, volume) {
        Some(l) => l,
        None => return,
    };
    for item in list {
        if let Some(record) = item.record {
            match record {
                HFSPlusCatalogRecord::Folder(folder) => {
                    util::buffer_printf(&format!(
                        "{:06o} {:3} {:3} {:12} ",
                        folder.permissions.file_mode,
                        folder.permissions.owner_id,
                        folder.permissions.group_id,
                        folder.valence
                    ));
                }
                HFSPlusCatalogRecord::File(file) => {
                    util::buffer_printf(&format!(
                        "{:06o} {:3} {:3} ",
                        file.permissions.file_mode,
                        file.permissions.owner_id,
                        file.permissions.group_id
                    ));
                    if (file.permissions.owner_flags & UF_COMPRESSED) != 0 {
                        if let Some(attr) =
                            get_attribute(volume, file.file_id, "com.apple.decmpfs")
                        {
                            let size = decmpfs_from_bytes(&attr)
                                .map(|d| d.size)
                                .unwrap_or(file.data_fork.logical_size);
                            util::buffer_printf(&format!("{:12} ", size));
                        } else {
                            util::buffer_printf(&format!("{:12} ", file.data_fork.logical_size));
                        }
                    } else {
                        util::buffer_printf(&format!("{:12} ", file.data_fork.logical_size));
                    }
                }
                _ => {}
            }
        }
        util::buffer_printf("                 ");
        print_unicode(&item.name);
        util::buffer_printf("\r\n");
    }
}

/// Alias matching the original C spelling.
pub fn displayFolder(folder_id: HFSCatalogNodeID, volume: &mut Volume) {
    display_folder(folder_id, volume);
}

pub fn display_file_ls_line(volume: &mut Volume, file: &HFSPlusCatalogFile, name: &str) {
    util::buffer_printf(&format!(
        "{:06o} {:3} {:3} ",
        file.permissions.file_mode, file.permissions.owner_id, file.permissions.group_id
    ));
    if (file.permissions.owner_flags & UF_COMPRESSED) != 0 {
        if let Some(attr) = get_attribute(volume, file.file_id, "com.apple.decmpfs") {
            let size = decmpfs_from_bytes(&attr)
                .map(|d| d.size)
                .unwrap_or(file.data_fork.logical_size);
            util::buffer_printf(&format!("{:12} ", size));
        } else {
            util::buffer_printf(&format!("{:12} ", file.data_fork.logical_size));
        }
    } else {
        util::buffer_printf(&format!("{:12} ", file.data_fork.logical_size));
    }
    util::buffer_printf("                 ");
    util::buffer_printf(&format!("{}\r\n", name));

    let attrs = get_all_extended_attributes(file.file_id, volume);
    if !attrs.is_empty() {
        util::buffer_printf("Extended attributes\r\n");
        for attr_name in attrs {
            util::buffer_printf(&format!("\t{}\r\n", attr_name));
            if attr_name == "com.apple.system.cprotect" {
                if let Some(data) = get_attribute(volume, file.file_id, &attr_name) {
                    util::buffer_printf("\t\twrapped_key: ");
                    let version = if data.len() >= 2 { le_u16(&data[0..2]) } else { 0 };
                    if version == 2 || version == 4 {
                        // Both packed structs place wrapped_length at offset 12;
                        // V2 wrapped_key starts at 16 and V4 at 36.
                        let wrapped_len = if data.len() >= 16 {
                            le_u32(&data[12..16]) as usize
                        } else {
                            0
                        };
                        let key_offset = if version == 2 { 16 } else { 36 };
                        if key_offset <= data.len() {
                            let end = key_offset.saturating_add(wrapped_len).min(data.len());
                            util::buffer_printf(&util::bytes_to_hex(&data[key_offset..end]));
                        }
                    } else {
                        crate::hfs::utility::hfs_panic("cprotect version unknown");
                    }
                    util::buffer_printf("\r\n");
                }
            }
        }
    }
}

/// Alias matching the original C spelling.
pub fn displayFileLSLine(volume: &mut Volume, file: &HFSPlusCatalogFile, name: &str) {
    display_file_ls_line(volume, file, name);
}

pub fn cprotect_get(file: &HFSPlusCatalogFile, volume: &mut Volume) -> Option<Vec<u8>> {
    let attrs = get_all_extended_attributes(file.file_id, volume);
    for attr_name in attrs {
        util::buffer_printf(&format!("\t{}\r\n", attr_name));
        if attr_name == "com.apple.system.cprotect" {
            return get_attribute(volume, file.file_id, &attr_name);
        }
    }
    None
}

pub fn read_hfs_file(file: &HFSPlusCatalogFile, volume: &mut Volume) -> Option<Vec<u8>> {
    if (file.permissions.owner_flags & UF_COMPRESSED) != 0 {
        crate::hfs::utility::hfs_panic("It's compressed!");
    }

    let mut file_copy = *file;
    let size = file_copy.data_fork.logical_size;
    if size > usize::MAX as u64 {
        return None;
    }
    let mut io = match open_raw_file_for_file(&mut file_copy, volume) {
        Some(io) => io,
        None => crate::hfs::utility::hfs_panic("error opening file"),
    };
    let mut buffer = vec![0u8; size as usize];

    let platform = crate::platforms::active_platform();
    let use_cprotect = platform == crate::platforms::Platform::A4
        || platform == crate::platforms::Platform::S5l8920;
    let mut cprotect_active = false;
    let mut cprotect_key = [0u8; 32];
    if use_cprotect {
        if let Some(cp) = cprotect_get(file, volume) {
            let version = if cp.len() >= 2 { le_u16(&cp[0..2]) } else { 0 };
            let (key_offset, sha) = if version == 2 {
                (16usize, 0u32)
            } else if version == 4 {
                (36usize, 1u32)
            } else {
                crate::hfs::utility::hfs_panic("cprotect version unknown")
            };
            let wrapped_len = if cp.len() >= 16 {
                le_u32(&cp[12..16]) as usize
            } else {
                0
            };
            if key_offset <= cp.len() {
                let end = key_offset.saturating_add(wrapped_len).min(cp.len());
                let wrapped = &cp[key_offset..end];
                match platform {
                    crate::platforms::Platform::A4 => {
                        let dkey = unsafe { crate::platforms::a4::h2fmi::DKey };
                        crate::aes_wrap::aes_unwrap_key(
                            &dkey,
                            crate::aes::AesKeyLen::Aes256,
                            None,
                            &mut cprotect_key,
                            wrapped,
                        );
                        unsafe {
                            crate::platforms::a4::h2fmi::h2fmi_set_key(
                                1,
                                cprotect_key.as_mut_ptr(),
                                crate::aes::AesKeyLen::Aes256,
                                sha,
                                0,
                            );
                        }
                    }
                    crate::platforms::Platform::S5l8920 => {
                        let dkey = unsafe { crate::platforms::s5l8920::h2fmi::DKey };
                        crate::aes_wrap::aes_unwrap_key(
                            &dkey,
                            crate::aes::AesKeyLen::Aes256,
                            None,
                            &mut cprotect_key,
                            wrapped,
                        );
                        crate::platforms::s5l8920::h2fmi::h2fmi_set_key(
                            1,
                            cprotect_key.as_mut_ptr(),
                            crate::aes::AesKeyLen::Aes256 as u32,
                            sha,
                            0,
                        );
                    }
                    _ => {}
                }
                cprotect_active = true;
            }
        }
    }

    let ok = size == 0 || io.read(0, &mut buffer);
    let _keep_cprotect_key_alive = &cprotect_key;
    if cprotect_active {
        match platform {
            crate::platforms::Platform::A4 => unsafe {
                crate::platforms::a4::h2fmi::h2fmi_set_key(
                    0,
                    core::ptr::null_mut(),
                    crate::aes::AesKeyLen::Aes128,
                    0,
                    0,
                );
            },
            crate::platforms::Platform::S5l8920 => {
                crate::platforms::s5l8920::h2fmi::h2fmi_set_key(
                    0,
                    core::ptr::null_mut(),
                    0,
                    0,
                    0,
                );
            }
            _ => {}
        }
    }
    io.close();
    if !ok {
        crate::hfs::utility::hfs_panic("error reading");
    }
    Some(buffer)
}

/// Alias matching the original C spelling/behavior, returning the file bytes.
pub fn readHFSFile(file: &HFSPlusCatalogFile, volume: &mut Volume) -> Option<Vec<u8>> {
    read_hfs_file(file, volume)
}

pub fn read_file_from_path(volume: &mut Volume, path: &str) -> Option<Vec<u8>> {
    match get_record_from_path(path, volume, None, None)? {
        HFSPlusCatalogRecord::File(file) => read_hfs_file(&file, volume),
        _ => None,
    }
}

pub fn hfs_ls(volume: &mut Volume, path: &str) {
    let mut name = String::new();
    let record = get_record_from_path(path, volume, Some(&mut name), None);
    let display_name = if name.is_empty() {
        path.to_string()
    } else {
        name
    };
    util::buffer_printf(&format!("{}: \r\n", display_name));
    if let Some(record) = record {
        match record {
            HFSPlusCatalogRecord::Folder(folder) => {
                display_folder(folder.folder_id, volume);
            }
            HFSPlusCatalogRecord::File(file) => {
                display_file_ls_line(volume, &file, &display_name);
            }
            _ => {
                util::buffer_printf("No such file or directory\r\n");
            }
        }
    } else {
        util::buffer_printf("No such file or directory\r\n");
    }

    let (total, free, block_size) = unsafe {
        let h = &*volume.volume_header;
        (h.total_blocks, h.free_blocks, h.block_size)
    };
    util::buffer_printf(&format!(
        "Total filesystem size: {}, free: {}\r\n",
        total.wrapping_sub(free).wrapping_mul(block_size),
        free.wrapping_mul(block_size)
    ));
}

fn cmd_fs_ls(argv: &[String]) -> u32 {
    if argv.len() < 3 {
        util::buffer_printf(&format!(
            "usage: {} <device> <partition> [<directory>]\r\n",
            argv[0]
        ));
        return EINVAL;
    }
    let dev_idx = util::parse_number_u32(&argv[1]) as i32;
    let part_idx = util::parse_number_u32(&argv[2]) as i32;
    let Some(dev) = bdevfs_open(dev_idx, part_idx) else {
        util::buffer_printf("fs: Failed to open partition.\r\n");
        return EIO;
    };
    let mut volume = dev.volume;
    if argv.len() > 3 {
        hfs_ls(&mut volume, &argv[3]);
    } else {
        hfs_ls(&mut volume, "/");
    }
    bdevfs_close(dev);
    SUCCESS
}

fn cmd_fs_cat(argv: &[String]) -> u32 {
    if argv.len() < 4 {
        util::buffer_printf(&format!(
            "usage: {} <device> <partition> <file>\r\n",
            argv[0]
        ));
        return EINVAL;
    }
    let dev_idx = util::parse_number_u32(&argv[1]) as i32;
    let part_idx = util::parse_number_u32(&argv[2]) as i32;
    let Some(dev) = bdevfs_open(dev_idx, part_idx) else {
        util::buffer_printf("fs: Failed to open partition.\r\n");
        return EIO;
    };
    let mut volume = dev.volume;
    let record = get_record_from_path(&argv[3], &mut volume, None, None);
    let mut ret = SUCCESS;
    if let Some(record) = record {
        match record {
            HFSPlusCatalogRecord::File(file) => {
                if let Some(buffer) = read_hfs_file(&file, &mut volume) {
                    for chunk in buffer.chunks(16) {
                        let end = chunk.iter().position(|&b| b == 0).unwrap_or(chunk.len());
                        util::buffer_printf(&String::from_utf8_lossy(&chunk[..end]));
                    }
                    util::buffer_printf("\r\n");
                } else {
                    util::buffer_printf("hfs: error reading file\r\n");
                    ret = EIO;
                }
            }
            other => {
                util::buffer_printf(&format!(
                    "Not a file, record type: {:x}\r\n",
                    other.record_type()
                ));
                ret = EINVAL;
            }
        }
    } else {
        util::buffer_printf("No such file or directory\r\n");
        ret = ENOENT;
    }
    bdevfs_close(dev);
    ret
}

pub fn fs_extract_to_vec(device: i32, partition: i32, file: &str) -> Option<(Vec<u8>, u32)> {
    let dev = bdevfs_open(device, partition)?;
    let mut volume = dev.volume;
    let record = get_record_from_path(file, &mut volume, None, None);
    let result = match record {
        Some(HFSPlusCatalogRecord::File(f)) => read_hfs_file(&f, &mut volume).map(|v| (v, SUCCESS)),
        Some(_) => Some((Vec::new(), EINVAL)),
        None => Some((Vec::new(), ENOENT)),
    };
    bdevfs_close(dev);
    result
}

pub fn fs_extract(device: i32, partition: i32, file: &str, location: *mut u8) -> u32 {
    let dev = match bdevfs_open(device, partition) {
        Some(d) => d,
        None => {
            util::buffer_printf(&format!(
                "fs: Cannot open partition hd{},{}.\r\n",
                device, partition
            ));
            return EINVAL;
        }
    };
    let mut volume = dev.volume;
    let record = get_record_from_path(file, &mut volume, None, None);
    let ret = match record {
        Some(HFSPlusCatalogRecord::File(f)) => match read_hfs_file(&f, &mut volume) {
            Some(buffer) => {
                let size = buffer.len() as u32;
                if !location.is_null() && !buffer.is_empty() {
                    unsafe {
                        core::ptr::copy_nonoverlapping(buffer.as_ptr(), location, buffer.len());
                    }
                }
                size
            }
            None => EIO,
        },
        Some(_) => EINVAL,
        None => ENOENT,
    };
    bdevfs_close(dev);
    ret
}

fn cmd_fs_extract(argv: &[String]) -> u32 {
    if argv.len() < 5 {
        util::buffer_printf(&format!(
            "usage: {} <device> <partition> <file> <location>\r\n",
            argv[0]
        ));
        return EINVAL;
    }
    let dev_idx = util::parse_number_u32(&argv[1]) as i32;
    let part_idx = util::parse_number_u32(&argv[2]) as i32;
    let location = util::parse_number_u32(&argv[4]) as usize as *mut u8;
    fs_extract(dev_idx, part_idx, &argv[3], location)
}

fn cmd_fs_add(argv: &[String]) -> u32 {
    if argv.len() < 6 {
        util::buffer_printf(&format!(
            "usage: {} <device> <partition> <file> <location> <size>\r\n",
            argv[0]
        ));
        return EINVAL;
    }
    let dev_idx = util::parse_number_u32(&argv[1]) as i32;
    let part_idx = util::parse_number_u32(&argv[2]) as i32;
    let Some(dev) = bdevfs_open(dev_idx, part_idx) else {
        util::buffer_printf("fs: Failed to open partition.\r\n");
        return EIO;
    };
    let mut volume = dev.volume;
    let address = util::parse_number_u32(&argv[4]) as usize;
    let size = util::parse_number_u32(&argv[5]) as usize;
    let slice = unsafe { core::slice::from_raw_parts(address as *const u8, size) };
    let ret = if add_hfs(&mut volume, slice, &argv[3]) {
        util::buffer_printf(&format!(
            "{} bytes of 0x{:x} stored in {}\r\n",
            size, address, argv[3]
        ));
        SUCCESS
    } else {
        util::buffer_printf(&format!("add_hfs failed for {}!\r\n", argv[3]));
        EIO
    };
    if crate::bdev::block_device_sync(dev.handle) < 0 {
        util::buffer_printf("FS sync error!\r\n");
    }
    bdevfs_close(dev);
    ret
}

pub fn register_commands() {
    register_command(OpibCommand {
        name: "fs_ls",
        description: "list files and folders",
        routine: cmd_fs_ls,
    });
    register_command(OpibCommand {
        name: "fs_cat",
        description: "display a file",
        routine: cmd_fs_cat,
    });
    register_command(OpibCommand {
        name: "fs_extract",
        description: "extract a file into memory",
        routine: cmd_fs_extract,
    });
    register_command(OpibCommand {
        name: "fs_add",
        description: "store a file from memory",
        routine: cmd_fs_add,
    });
}

pub fn fs_get_extents(device: i32, partition: i32, file_name: &str) -> Option<ExtentList> {
    let dev = bdevfs_open(device, partition)?;
    let mut volume = dev.volume;
    let record = get_record_from_path(file_name, &mut volume, None, None);
    let list = match record {
        Some(HFSPlusCatalogRecord::File(mut file)) => {
            let allocation_block_size = unsafe { (*volume.volume_header).block_size } as u64;
            let mut phys_block_size = 512u64;
            if device >= 0 {
                let bs = crate::bdev::block_device_block_size(device as usize);
                if bs > 0 {
                    phys_block_size = bs as u64;
                }
            }
            let mut partition_start = 0u32;
            if device >= 0 && partition >= 0 {
                if let Some(d) = crate::bdev::block_device_at(device as usize) {
                    let start = d.lock().unwrap().partition_start(partition as usize);
                    partition_start = start as u32;
                }
            }
            let factor = if phys_block_size == 0 {
                1
            } else {
                allocation_block_size / phys_block_size
            };
            match open_raw_file_for_file(&mut file, &mut volume) {
                Some(mut io) => {
                    let extents = io
                        .as_raw_file()
                        .map(|raw| raw.extents.clone())
                        .unwrap_or_default();
                    let items: Vec<ExtentListItem> = extents
                        .iter()
                        .map(|e| ExtentListItem {
                            start_block: partition_start.wrapping_add(
                                e.start_block.wrapping_mul(factor as u32),
                            ),
                            block_count: e.block_count.wrapping_mul(factor as u32),
                        })
                        .collect();
                    Some(ExtentList {
                        num_extents: items.len() as u32,
                        extents: items,
                    })
                }
                None => None,
            }
        }
        _ => None,
    };
    bdevfs_close(dev);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extent_list_defaults() {
        let l = ExtentList::default();
        assert_eq!(l.num_extents, 0);
        assert!(l.extents.is_empty());
    }
}
