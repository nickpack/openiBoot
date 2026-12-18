//! Safe port of the `iBootIm` container handling from xpwn's `ibootim.c`.

use crate::tools::abstractfile::{AbstractFile, AbstractFileType, read_exact};
use crate::tools::lzss::{compress_lzss, decompress_lzss};
use std::any::Any;

pub const IBOOTIM_SIGNATURE: &[u8] = b"iBootIm";
pub const IBOOTIM_SIG_UINT: u32 = 0x6942_6F6F;
pub const IBOOTIM_LZSS_TYPE: u32 = 0x6C7A_7373;
pub const IBOOTIM_ARGB: u32 = 0x6172_6762;
pub const IBOOTIM_GREY: u32 = 0x6772_6579;
pub const IBOOTIM_HEADER_SIZE: usize = 0x40;

fn get_le(header: &[u8; IBOOTIM_HEADER_SIZE], off: usize) -> u32 {
    u32::from_le_bytes([
        header[off],
        header[off + 1],
        header[off + 2],
        header[off + 3],
    ])
}

fn get_le16(header: &[u8; IBOOTIM_HEADER_SIZE], off: usize) -> u16 {
    u16::from_le_bytes([header[off], header[off + 1]])
}

pub struct IBootIMFile {
    pub header: [u8; IBOOTIM_HEADER_SIZE],
    pub length: usize,
    pub comp_length: usize,
    pub offset: usize,
    pub data: Vec<u8>,
    file: Box<dyn AbstractFile>,
    dirty: bool,
}

impl IBootIMFile {
    pub fn width(&self) -> u16 {
        get_le16(&self.header, 20)
    }
    pub fn height(&self) -> u16 {
        get_le16(&self.header, 22)
    }
    pub fn format(&self) -> u32 {
        get_le(&self.header, 16)
    }
}

impl AbstractFile for IBootIMFile {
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
        if end > self.length || end > self.data.len() {
            self.length = end;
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
        self.length as i64
    }

    fn close(&mut self) {
        if self.dirty {
            let len = self.length;
            if self.data.len() < len {
                self.data.resize(len, 0);
            }
            let mut compressed = vec![0u8; len.saturating_mul(2)];
            let compressed_len = if len == 0 {
                0
            } else if let Some(n) = compress_lzss(&mut compressed, &self.data[..len]) {
                compressed.truncate(n);
                n
            } else {
                compressed.clear();
                0
            };
            self.comp_length = compressed_len;

            self.file.seek(0);
            self.file.write(&self.header);
            self.file.seek(IBOOTIM_HEADER_SIZE as i64);
            self.file.write(&compressed);
        }
        self.file.close();
    }

    fn file_type(&self) -> AbstractFileType {
        AbstractFileType::IBootIM
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `createAbstractFileFromIBootIM`.
pub fn create_abstract_file_from_ibootim(
    mut file: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    if file.seek(0) != 0 {
        return None;
    }
    let total_length = file.get_length();
    if total_length < IBOOTIM_HEADER_SIZE as i64 {
        return None;
    }
    let mut header = [0u8; IBOOTIM_HEADER_SIZE];
    if !read_exact(&mut *file, &mut header) {
        return None;
    }
    if &header[..7] != IBOOTIM_SIGNATURE || header[7] != 0 {
        return None;
    }
    let format = get_le(&header, 16);
    let width = get_le16(&header, 20) as u64;
    let height = get_le16(&header, 22) as u64;
    let depth = if format == IBOOTIM_ARGB {
        4u64
    } else if format == IBOOTIM_GREY {
        2u64
    } else {
        return None;
    };
    let length_u64 = depth.checked_mul(width)?.checked_mul(height)?;
    if length_u64 > 512 * 1024 * 1024 {
        return None;
    }
    let length = length_u64 as usize;
    let comp_length = (total_length - IBOOTIM_HEADER_SIZE as i64) as usize;
    if comp_length > 512 * 1024 * 1024 {
        return None;
    }
    let mut compressed = vec![0u8; comp_length];
    if comp_length > 0 && !read_exact(&mut *file, &mut compressed) {
        return None;
    }
    let mut data = vec![0u8; length];
    let real = decompress_lzss(&mut data, &compressed);
    let real_length = if real > length {
        return None;
    } else {
        real
    };
    data.truncate(real_length);

    Some(Box::new(IBootIMFile {
        header,
        length: real_length,
        comp_length,
        offset: 0,
        data,
        file,
        dirty: false,
    }))
}

/// `duplicateIBootIMFile`.
pub fn duplicate_ibootim_file(
    file: &mut dyn AbstractFile,
    backing: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    let orig = file.as_any_mut().downcast_mut::<IBootIMFile>()?;
    Some(Box::new(IBootIMFile {
        header: orig.header,
        length: 0,
        comp_length: orig.comp_length,
        offset: 0,
        data: Vec::new(),
        file: backing,
        dirty: true,
    }))
}

pub fn createAbstractFileFromIBootIM(
    file: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    create_abstract_file_from_ibootim(file)
}

pub fn duplicateIBootIMFile(
    file: &mut dyn AbstractFile,
    backing: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    duplicate_ibootim_file(file, backing)
}
