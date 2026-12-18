//! Safe port of xpwn's `img2.c` (Apple Img2 wrapper).
//!
//! Img2 headers are stored in little-endian byte order (`flipEndianLE` is a
//! no-op on little-endian hosts). The full 0x400-byte header is preserved so
//! reserved fields round-trip untouched.

use crate::tools::abstractfile::{AbstractFile, AbstractFileType, read_exact};
use crate::util::crc32;
use std::any::Any;

pub const IMG2_SIGNATURE: u32 = 0x496D_6732;
pub const IMG2_HEADER_SIZE: usize = 0x400;

fn get_u32(header: &[u8; IMG2_HEADER_SIZE], off: usize) -> u32 {
    u32::from_le_bytes([
        header[off],
        header[off + 1],
        header[off + 2],
        header[off + 3],
    ])
}

fn set_u32(header: &mut [u8; IMG2_HEADER_SIZE], off: usize, v: u32) {
    header[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

pub struct Img2File {
    pub header: [u8; IMG2_HEADER_SIZE],
    pub data: Vec<u8>,
    pub offset: usize,
    file: Box<dyn AbstractFile>,
    dirty: bool,
}

impl Img2File {
    pub fn header_signature(&self) -> u32 {
        get_u32(&self.header, 0)
    }
    pub fn image_type(&self) -> u32 {
        get_u32(&self.header, 0x4)
    }
    pub fn data_len_padded(&self) -> u32 {
        get_u32(&self.header, 0x10)
    }
    pub fn data_len(&self) -> u32 {
        get_u32(&self.header, 0x14)
    }
    pub fn header_checksum(&self) -> u32 {
        get_u32(&self.header, 0x64)
    }
    pub fn set_data(&mut self, data: Vec<u8>) {
        self.data = data;
        let len = self.data.len() as u32;
        set_u32(&mut self.header, 0x14, len);
        self.dirty = true;
    }
}

impl AbstractFile for Img2File {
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
        let current_len = get_u32(&self.header, 0x14) as usize;
        if end > current_len || end > self.data.len() {
            set_u32(&mut self.header, 0x14, end as u32);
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
        get_u32(&self.header, 0x14) as i64
    }

    fn close(&mut self) {
        if self.dirty {
            let data_len = get_u32(&self.header, 0x14) as usize;
            if self.data.len() < data_len {
                self.data.resize(data_len, 0);
            }
            self.file.seek(IMG2_HEADER_SIZE as i64);
            self.file.write(&self.data[..data_len]);

            set_u32(&mut self.header, 0x10, data_len as u32);
            let cksum = crc32(Some(0), &self.header[..0x64]);
            set_u32(&mut self.header, 0x64, cksum);

            self.file.seek(0);
            self.file.write(&self.header);
        }
        self.file.close();
    }

    fn file_type(&self) -> AbstractFileType {
        AbstractFileType::Img2
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `createAbstractFileFromImg2`.
pub fn create_abstract_file_from_img2(
    mut file: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    if file.seek(0) != 0 {
        return None;
    }
    let total_length = file.get_length();
    if total_length < IMG2_HEADER_SIZE as i64 {
        return None;
    }
    let mut header = [0u8; IMG2_HEADER_SIZE];
    if !read_exact(&mut *file, &mut header) {
        return None;
    }
    if get_u32(&header, 0) != IMG2_SIGNATURE {
        return None;
    }
    let data_len = get_u32(&header, 0x14) as usize;
    let available = total_length.saturating_sub(IMG2_HEADER_SIZE as i64) as u64;
    if data_len as u64 > available {
        return None;
    }
    let mut data = vec![0u8; data_len];
    if data_len > 0 && !read_exact(&mut *file, &mut data) {
        return None;
    }
    Some(Box::new(Img2File {
        header,
        data,
        offset: 0,
        file,
        dirty: false,
    }))
}

/// `duplicateImg2File`: copy the header metadata, attach a fresh backing file,
/// and start with an empty payload because the template payload is being
/// regenerated.
pub fn duplicate_img2_file(
    file: &mut dyn AbstractFile,
    backing: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    let orig = file.as_any_mut().downcast_mut::<Img2File>()?;
    let mut header = orig.header;
    set_u32(&mut header, 0x14, 0);
    Some(Box::new(Img2File {
        header,
        data: Vec::new(),
        offset: 0,
        file: backing,
        dirty: true,
    }))
}

/// Alias matching the C function name.
pub fn createAbstractFileFromImg2(file: Box<dyn AbstractFile>) -> Option<Box<dyn AbstractFile>> {
    create_abstract_file_from_img2(file)
}

pub fn duplicateImg2File(
    file: &mut dyn AbstractFile,
    backing: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    duplicate_img2_file(file, backing)
}
