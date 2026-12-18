//! Safe port of xpwn's `lzssfile.c` (`comp`/`lzss` container).
//!
//! Unlike Img2/Img3, CompHeader's numeric fields are stored big-endian on
//! disk, because the original uses `FLIPENDIAN` rather than `FLIPENDIANLE`.

use crate::tools::abstractfile::{AbstractFile, AbstractFileType, read_exact};
use crate::tools::lzss::{compress_lzss, decompress_lzss, lzadler32};
use std::any::Any;

pub const COMP_SIGNATURE: u32 = 0x636F_6D70;
pub const LZSS_SIGNATURE: u32 = 0x6C7A_7373;
pub const COMP_HEADER_SIZE: usize = 0x180;

fn get_be(header: &[u8; COMP_HEADER_SIZE], off: usize) -> u32 {
    u32::from_be_bytes([
        header[off],
        header[off + 1],
        header[off + 2],
        header[off + 3],
    ])
}

fn set_be(header: &mut [u8; COMP_HEADER_SIZE], off: usize, v: u32) {
    header[off..off + 4].copy_from_slice(&v.to_be_bytes());
}

pub struct CompFile {
    pub header: [u8; COMP_HEADER_SIZE],
    pub data: Vec<u8>,
    pub offset: usize,
    file: Box<dyn AbstractFile>,
    dirty: bool,
}

impl CompFile {
    pub fn checksum(&self) -> u32 {
        get_be(&self.header, 0x8)
    }
    pub fn length_uncompressed(&self) -> u32 {
        get_be(&self.header, 0xC)
    }
    pub fn length_compressed(&self) -> u32 {
        get_be(&self.header, 0x10)
    }
}

impl AbstractFile for CompFile {
    fn read(&mut self, data: &mut [u8]) -> usize {
        if self.offset >= self.data.len() {
            return 0;
        }
        let n = data.len().min(self.data.len() - self.offset);
        data[..n].copy_from_slice(&self.data[self.offset..self.offset + n]);
        self.offset += n;
        n
    }

    fn write(&mut self, data: &[u8]) -> usize {
        let end = match self.offset.checked_add(data.len()) {
            Some(v) if v <= u32::MAX as usize => v,
            _ => return 0,
        };
        let current_len = get_be(&self.header, 0xC) as usize;
        if end > current_len || end > self.data.len() {
            set_be(&mut self.header, 0xC, end as u32);
            self.data.resize(end, 0);
        }
        self.data[self.offset..end].copy_from_slice(data);
        self.offset = end;
        self.dirty = true;
        data.len()
    }

    fn seek(&mut self, offset: i64) -> i32 {
        if offset < 0 {
            return -1;
        }
        self.offset = offset as usize;
        0
    }

    fn tell(&mut self) -> i64 {
        self.offset as i64
    }

    fn get_length(&mut self) -> i64 {
        get_be(&self.header, 0xC) as i64
    }

    fn close(&mut self) {
        if self.dirty {
            let len = get_be(&self.header, 0xC) as usize;
            if self.data.len() < len {
                self.data.resize(len, 0);
            }
            let checksum = lzadler32(&self.data[..len]);
            set_be(&mut self.header, 0x8, checksum);

            let capacity = len.saturating_mul(2);
            let mut compressed = vec![0u8; capacity];
            let compressed_len = if len == 0 {
                0
            } else if let Some(n) = compress_lzss(&mut compressed, &self.data[..len]) {
                compressed.truncate(n);
                n
            } else {
                compressed.clear();
                0
            };
            set_be(&mut self.header, 0x10, compressed_len as u32);

            self.file.seek(COMP_HEADER_SIZE as i64);
            self.file.write(&compressed);

            self.file.seek(0);
            self.file.write(&self.header);
        }
        self.file.close();
    }

    fn file_type(&self) -> AbstractFileType {
        AbstractFileType::Lzss
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `createAbstractFileFromComp`.
pub fn create_abstract_file_from_comp(
    mut file: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    if file.seek(0) != 0 {
        return None;
    }
    let total_length = file.get_length();
    if total_length < COMP_HEADER_SIZE as i64 {
        return None;
    }
    let mut header = [0u8; COMP_HEADER_SIZE];
    if !read_exact(&mut *file, &mut header) {
        return None;
    }
    if get_be(&header, 0) != COMP_SIGNATURE {
        return None;
    }
    if get_be(&header, 4) != LZSS_SIGNATURE {
        return None;
    }
    let len_uncompressed = get_be(&header, 0xC) as usize;
    let len_compressed = get_be(&header, 0x10) as usize;
    if len_uncompressed > 512 * 1024 * 1024 {
        return None;
    }
    let available = total_length.saturating_sub(COMP_HEADER_SIZE as i64) as u64;
    if len_compressed as u64 > available {
        return None;
    }
    let mut compressed = vec![0u8; len_compressed];
    if len_compressed > 0 && !read_exact(&mut *file, &mut compressed) {
        return None;
    }
    let mut data = vec![0u8; len_uncompressed];
    let real_uncompressed = decompress_lzss(&mut data, &compressed);
    if real_uncompressed != len_uncompressed {
        return None;
    }
    Some(Box::new(CompFile {
        header,
        data,
        offset: 0,
        file,
        dirty: false,
    }))
}

/// `duplicateCompFile`.
pub fn duplicate_comp_file(
    file: &mut dyn AbstractFile,
    backing: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    let orig = file.as_any_mut().downcast_mut::<CompFile>()?;
    let mut header = orig.header;
    set_be(&mut header, 0xC, 0);
    Some(Box::new(CompFile {
        header,
        data: Vec::new(),
        offset: 0,
        file: backing,
        dirty: true,
    }))
}

pub fn createAbstractFileFromComp(file: Box<dyn AbstractFile>) -> Option<Box<dyn AbstractFile>> {
    create_abstract_file_from_comp(file)
}

pub fn duplicateCompFile(
    file: &mut dyn AbstractFile,
    backing: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    duplicate_comp_file(file, backing)
}
