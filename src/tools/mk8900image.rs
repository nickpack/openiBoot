//! Port of `mk8900image/mk8900image.c`.

use crate::tools::abstractfile::{AbstractFile, FileWrapper, read_exact};
use crate::tools::nor_files::{duplicate_abstract_file, duplicate_abstract_file2, open_abstract_file};

const MAX_IMAGE_SIZE: usize = 512 * 1024 * 1024;

fn le16(data: &[u8], off: usize) -> Option<u16> {
    let b = data.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn le32(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Port of `createImage`: flatten the PT_LOAD-style program header ranges of
/// an ELF32 file relative to `e_entry`.
pub fn create_image_from_elf(in_elf: &[u8]) -> Option<Vec<u8>> {
    if in_elf.len() < 4 || &in_elf[..4] != b"\x7fELF" {
        return None;
    }
    if in_elf.len() < 52 {
        return None;
    }
    let e_entry = le32(in_elf, 24)?;
    let e_phoff = le32(in_elf, 28)? as usize;
    let e_phnum = le16(in_elf, 44)? as usize;

    if e_phnum == 0 {
        return Some(Vec::new());
    }
    let table_size = e_phnum.checked_mul(32)?;
    let table_end = e_phoff.checked_add(table_size)?;
    if table_end > in_elf.len() {
        return None;
    }

    let mut maxmem: u64 = 0;
    for i in 0..e_phnum {
        let base = e_phoff + i * 32;
        let p_vaddr = le32(in_elf, base + 8)? as u64;
        let p_memsz = le32(in_elf, base + 20)? as u64;
        let end = p_vaddr.checked_add(p_memsz)?;
        let extent = end.saturating_sub(e_entry as u64);
        if extent > maxmem {
            maxmem = extent;
        }
    }
    if maxmem > MAX_IMAGE_SIZE as u64 {
        return None;
    }
    let out_len = maxmem as usize;
    let mut out = vec![0u8; out_len];

    for i in 0..e_phnum {
        let base = e_phoff + i * 32;
        let p_offset = le32(in_elf, base + 4)? as usize;
        let p_vaddr = le32(in_elf, base + 8)? as u64;
        let p_filesz = le32(in_elf, base + 16)? as usize;
        if p_filesz == 0 {
            continue;
        }
        if p_vaddr < e_entry as u64 {
            return None;
        }
        let dst_offset = (p_vaddr - e_entry as u64) as usize;
        let dst_end = dst_offset.checked_add(p_filesz)?;
        let src_end = p_offset.checked_add(p_filesz)?;
        if dst_end > out.len() || src_end > in_elf.len() {
            return None;
        }
        out[dst_offset..dst_end].copy_from_slice(&in_elf[p_offset..src_end]);
    }

    Some(out)
}

pub fn create_image(in_elf: &[u8]) -> Option<Vec<u8>> {
    create_image_from_elf(in_elf)
}

/// C-style compatibility name.
pub fn createImage(in_elf: &[u8]) -> Option<Vec<u8>> {
    create_image_from_elf(in_elf)
}

/// Command-line entry point. `args` includes `argv[0]`.
pub fn run(args: &[String]) -> i32 {
    let prog = args.first().map(|s| s.as_str()).unwrap_or("mk8900image");
    if args.len() < 3 {
        println!("usage: {} <infile> <outfile> [template] [certificate]", prog);
        return 0;
    }

    let mut template: Option<Box<dyn AbstractFile>> = None;
    if args.len() >= 4 {
        match FileWrapper::open_read(&args[3]) {
            Ok(f) => template = Some(Box::new(f)),
            Err(_) => {
                eprintln!("error: cannot open template");
                return 1;
            }
        }
    }

    let mut certificate: Option<Box<dyn AbstractFile>> = None;
    if args.len() >= 5 {
        match FileWrapper::open_read(&args[4]) {
            Ok(f) => certificate = Some(Box::new(f)),
            Err(_) => {
                eprintln!("error: cannot open certificate");
                return 5;
            }
        }
    }

    let in_file = match FileWrapper::open_read(&args[1]) {
        Ok(f) => open_abstract_file(Box::new(f)),
        Err(_) => None,
    };
    let mut in_file = match in_file {
        Some(f) => f,
        None => {
            eprintln!("error: cannot open infile");
            return 2;
        }
    };

    let out_file = match FileWrapper::create_write(&args[2]) {
        Ok(f) => Box::new(f) as Box<dyn AbstractFile>,
        Err(_) => {
            eprintln!("error: cannot open outfile");
            return 3;
        }
    };

    let mut new_file = if let Some(template) = template {
        let duplicated = if let Some(cert) = certificate {
            duplicate_abstract_file2(template, out_file, None, None, Some(cert))
        } else {
            duplicate_abstract_file(template, out_file)
        };
        match duplicated {
            Some(f) => f,
            None => {
                eprintln!("error: cannot duplicate file from provided template");
                return 4;
            }
        }
    } else {
        out_file
    };

    let in_len = in_file.get_length();
    if in_len < 0 || in_len as usize > MAX_IMAGE_SIZE {
        eprintln!("error: cannot open infile");
        return 2;
    }
    let mut in_elf = vec![0u8; in_len as usize];
    in_file.seek(0);
    if !in_elf.is_empty() && !read_exact(&mut *in_file, &mut in_elf) {
        // The original always reads getLength() bytes. For a valid file this
        // is exact; for a truncated wrapper treat it as the available bytes.
        let actual = in_file.tell().max(0) as usize;
        in_elf.truncate(actual.min(in_elf.len()));
    }
    in_file.close();

    let out_image = create_image_from_elf(&in_elf).unwrap_or(in_elf);

    new_file.write(&out_image);
    new_file.close();
    0
}
