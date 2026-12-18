//! Safe port of xpwn's `8900.c` (Apple 8900 container).
//!
//! The header is kept as its exact on-disk 0x800-byte representation. The
//! magic field is stored big-endian ("8900"); all other numeric header fields
//! are little-endian (`FLIPENDIANLE` is a no-op on little-endian hosts).

use crate::aes::{Aes, AesKeyLen};
use crate::tools::abstractfile::{AbstractFile, AbstractFileType, read_exact};
use crate::tools::img2::{IMG2_HEADER_SIZE, IMG2_SIGNATURE};
use crate::tools::sha1::sha1;
use crate::util::crc32;
use std::any::Any;

pub const SIGNATURE_8900: u32 = 0x3839_3030;
pub const APPLE8900_HEADER_SIZE: usize = 0x800;
pub const APPLE8900_FOOTER_SIGNATURE_SIZE: usize = 0x80;

/// `key_0x837` from the original 8900 implementation.
pub const KEY_0X837: [u8; 16] = [
    0x18, 0x84, 0x58, 0xA6, 0xD1, 0x50, 0x34, 0xDF, 0xE3, 0x86, 0xF2, 0x3B, 0x61, 0xD4, 0x37, 0x74,
];

const MAX_PAYLOAD_SIZE: usize = 512 * 1024 * 1024;
const MAX_CERTIFICATE_SIZE: usize = 64 * 1024 * 1024;

fn get_le(header: &[u8; APPLE8900_HEADER_SIZE], off: usize) -> u32 {
    u32::from_le_bytes([
        header[off],
        header[off + 1],
        header[off + 2],
        header[off + 3],
    ])
}

fn set_le(header: &mut [u8; APPLE8900_HEADER_SIZE], off: usize, v: u32) {
    header[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

fn get_le_slice(data: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

fn set_le_slice(data: &mut [u8], off: usize, v: u32) {
    data[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

fn aes_key() -> Aes {
    Aes::new(&KEY_0X837, AesKeyLen::Aes128)
}

pub struct Img8900File {
    /// Exact on-disk 0x800-byte header layout.
    pub header: [u8; APPLE8900_HEADER_SIZE],
    /// Decrypted payload corresponding to `sizeOfData`.
    pub buffer: Vec<u8>,
    offset: usize,
    footer_signature: [u8; APPLE8900_FOOTER_SIGNATURE_SIZE],
    footer_certificate: Vec<u8>,
    file: Box<dyn AbstractFile>,
    dirty: bool,
    exploit: bool,
}

impl Img8900File {
    pub fn magic(&self) -> u32 {
        u32::from_be_bytes([
            self.header[0],
            self.header[1],
            self.header[2],
            self.header[3],
        ])
    }
    pub fn format(&self) -> u8 {
        self.header[7]
    }
    pub fn unknown1(&self) -> u32 {
        get_le(&self.header, 0x08)
    }
    pub fn size_of_data(&self) -> u32 {
        get_le(&self.header, 0x0c)
    }
    pub fn footer_signature_offset(&self) -> u32 {
        get_le(&self.header, 0x10)
    }
    pub fn footer_cert_offset(&self) -> u32 {
        get_le(&self.header, 0x14)
    }
    pub fn footer_cert_len(&self) -> u32 {
        get_le(&self.header, 0x18)
    }
    pub fn footer_signature(&self) -> &[u8; APPLE8900_FOOTER_SIGNATURE_SIZE] {
        &self.footer_signature
    }
    pub fn footer_certificate(&self) -> &[u8] {
        &self.footer_certificate
    }
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }
    pub fn is_exploit(&self) -> bool {
        self.exploit
    }

    fn do_replace_certificate(&mut self, certificate: &mut dyn AbstractFile) -> bool {
        let length = certificate.get_length();
        if length < 0 || length as usize > MAX_CERTIFICATE_SIZE || length > u32::MAX as i64 {
            return false;
        }
        let len = length as usize;
        if certificate.seek(0) != 0 {
            return false;
        }
        let mut cert = vec![0u8; len];
        if len > 0 && !read_exact(certificate, &mut cert) {
            return false;
        }
        set_le(&mut self.header, 0x18, len as u32);
        self.footer_certificate = cert;
        self.dirty = true;
        true
    }
}

impl AbstractFile for Img8900File {
    fn read(&mut self, data: &mut [u8]) -> usize {
        if self.offset >= self.buffer.len() {
            return 0;
        }
        let n = data.len().min(self.buffer.len() - self.offset);
        data[..n].copy_from_slice(&self.buffer[self.offset..self.offset + n]);
        self.offset += n;
        n
    }

    fn write(&mut self, data: &[u8]) -> usize {
        let end = match self.offset.checked_add(data.len()) {
            Some(v) if v <= u32::MAX as usize && v <= MAX_PAYLOAD_SIZE => v,
            _ => return 0,
        };
        if end > self.buffer.len() {
            self.buffer.resize(end, 0);
        }
        if (end as u32) > self.size_of_data() {
            set_le(&mut self.header, 0x0c, end as u32);
        }
        self.buffer[self.offset..end].copy_from_slice(data);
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
        self.size_of_data() as i64
    }

    fn close(&mut self) {
        if self.dirty {
            let format = self.format();
            if format == 3 {
                // We need to block-align our data, or AES will break.
                let orig_size = self.size_of_data() as usize;

                // Gotta break abstraction here, because Apple is mean: format
                // 3 files generally contain an Img2 image directly. The
                // original pays attention to the Img2 header's padded length
                // and refreshes its checksum before encrypting.
                if self.buffer.len() >= IMG2_HEADER_SIZE
                    && self.buffer.len() >= 0x68
                    && get_le_slice(&self.buffer, 0) == IMG2_SIGNATURE
                {
                    let mut padded = get_le_slice(&self.buffer, 0x10);
                    if padded % 16 != 0 {
                        padded = padded
                            .wrapping_div(16)
                            .wrapping_add(1)
                            .wrapping_mul(16);
                    }
                    set_le_slice(&mut self.buffer, 0x10, padded);
                    let new_size = padded.wrapping_add(IMG2_HEADER_SIZE as u32);
                    set_le(&mut self.header, 0x0c, new_size);

                    let cksum = crc32(Some(0), &self.buffer[..0x64]);
                    set_le_slice(&mut self.buffer, 0x64, cksum);
                }

                let current = self.size_of_data();
                let aligned = if current % 16 == 0 {
                    current
                } else {
                    current
                        .wrapping_div(16)
                        .wrapping_add(1)
                        .wrapping_mul(16)
                };
                set_le(&mut self.header, 0x0c, aligned);
                let aligned_usize = aligned as usize;
                if aligned_usize != orig_size {
                    if aligned_usize > MAX_PAYLOAD_SIZE {
                        // Refuse absurd growth rather than panicking/OOMing.
                        self.file.close();
                        return;
                    }
                    self.buffer.resize(aligned_usize, 0);
                }
            }

            let size_of_data = self.size_of_data();
            set_le(&mut self.header, 0x10, size_of_data);
            let cert_offset = size_of_data.wrapping_add(APPLE8900_FOOTER_SIGNATURE_SIZE as u32);
            set_le(&mut self.header, 0x14, cert_offset);

            if format == 3 {
                let key = aes_key();
                let iv = [0u8; 16];
                let len = (self.buffer.len()).min(size_of_data as usize);
                let aligned = (len / 16) * 16;
                if aligned > 0 {
                    key.encrypt_cbc(&mut self.buffer[..aligned], Some(&iv));
                }
            }

            self.file.seek(APPLE8900_HEADER_SIZE as i64);
            let size = (size_of_data as usize).min(self.buffer.len());
            self.file.write(&self.buffer[..size]);

            self.file
                .seek(APPLE8900_HEADER_SIZE as i64 + self.footer_signature_offset() as i64);
            self.file.write(&self.footer_signature);

            self.file.seek(
                APPLE8900_HEADER_SIZE as i64 + self.footer_cert_offset() as i64,
            );

            if self.exploit {
                if self.footer_certificate.len() > 0x8be {
                    self.footer_certificate[0x8be] = 0x9F;
                }
                if self.footer_certificate.len() > 0xb08 {
                    self.footer_certificate[0xb08] = 0x55;
                }
            }

            let cert_len = self.footer_cert_len() as usize;
            if cert_len <= self.footer_certificate.len() {
                self.file.write(&self.footer_certificate[..cert_len]);
            } else {
                self.file.write(&self.footer_certificate);
                let missing = cert_len - self.footer_certificate.len();
                let zeros = vec![0u8; missing.min(1024 * 64)];
                let mut left = missing;
                while left > 0 {
                    let n = left.min(zeros.len());
                    if n == 0 {
                        break;
                    }
                    self.file.write(&zeros[..n]);
                    left -= n;
                }
            }

            if self.exploit {
                set_le(&mut self.header, 0x18, 0xc5e);
                let mut exploit_data = [0u8; 0x54];
                exploit_data[0x30] = 0x01;
                exploit_data[0x50] = 0xEC;
                exploit_data[0x51] = 0x57;
                exploit_data[0x53] = 0x20;
                self.file.write(&exploit_data);
            }

            // Header serialization is already in its exact on-disk layout:
            // magic big-endian ("8900"), numeric fields little-endian.
            let md = sha1(&self.header[..0x40]);
            let mut digest = [0u8; 16];
            digest.copy_from_slice(&md[..16]);
            let key = aes_key();
            let iv = [0u8; 16];
            key.encrypt_cbc(&mut digest, Some(&iv));
            self.header[0x40..0x50].copy_from_slice(&digest);

            self.file.seek(0);
            self.file.write(&self.header);
        }
        self.file.close();
    }

    fn file_type(&self) -> AbstractFileType {
        AbstractFileType::Apples8900
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn replace_certificate(&mut self, certificate: &mut dyn AbstractFile) -> bool {
        self.do_replace_certificate(certificate)
    }

    fn exploit(&mut self) {
        self.exploit = true;
        self.dirty = true;
    }
}

/// `createAbstractFileFrom8900`.
pub fn create_abstract_file_from_8900(
    mut file: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    if file.seek(0) != 0 {
        return None;
    }
    let file_length = file.get_length();
    if file_length < APPLE8900_HEADER_SIZE as i64 {
        return None;
    }
    let mut header = [0u8; APPLE8900_HEADER_SIZE];
    if !read_exact(&mut *file, &mut header) {
        return None;
    }
    let magic = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
    if magic != SIGNATURE_8900 {
        return None;
    }

    let fits = |v: u32| -> bool { v as usize <= MAX_PAYLOAD_SIZE };
    let size_of_data_u32 = get_le(&header, 0x0c);
    if !fits(size_of_data_u32) {
        return None;
    }
    let size_of_data = size_of_data_u32 as usize;

    // C reads sizeOfData bytes immediately after the 0x800-byte header. Keep
    // that bounded by the backing file so malformed headers cannot request
    // huge allocations.
    let payload_available = (file_length as u64)
        .checked_sub(APPLE8900_HEADER_SIZE as u64)
        .unwrap_or(0);
    if size_of_data as u64 > payload_available {
        return None;
    }
    let mut buffer = vec![0u8; size_of_data];
    if size_of_data > 0 && !read_exact(&mut *file, &mut buffer) {
        return None;
    }

    if header[7] == 3 {
        let key = aes_key();
        let iv = [0u8; 16];
        let aligned = (buffer.len() / 16) * 16;
        if aligned > 0 {
            key.decrypt_cbc(&mut buffer[..aligned], Some(&iv));
        }
    }

    let sig_off = get_le(&header, 0x10);
    let cert_off = get_le(&header, 0x14);
    let cert_len_u32 = get_le(&header, 0x18);
    if cert_len_u32 as usize > MAX_CERTIFICATE_SIZE {
        return None;
    }
    let cert_len = cert_len_u32 as usize;
    if cert_len as u64 > payload_available {
        return None;
    }

    let mut footer_signature = [0u8; APPLE8900_FOOTER_SIGNATURE_SIZE];
    file.seek(APPLE8900_HEADER_SIZE as i64 + sig_off as i64);
    let _ = file.read(&mut footer_signature);

    let mut footer_certificate = vec![0u8; cert_len];
    file.seek(APPLE8900_HEADER_SIZE as i64 + cert_off as i64);
    if cert_len > 0 {
        let _ = file.read(&mut footer_certificate);
    }

    Some(Box::new(Img8900File {
        header,
        buffer,
        offset: 0,
        footer_signature,
        footer_certificate,
        file,
        dirty: false,
        exploit: false,
    }))
}

/// `duplicate8900File`.
pub fn duplicate_8900_file(
    file: &mut dyn AbstractFile,
    backing: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    let orig = file.as_any_mut().downcast_mut::<Img8900File>()?;
    let mut header = orig.header;
    set_le(&mut header, 0x0c, 0);
    Some(Box::new(Img8900File {
        header,
        buffer: Vec::new(),
        offset: 0,
        footer_signature: orig.footer_signature,
        footer_certificate: orig.footer_certificate.clone(),
        file: backing,
        dirty: true,
        exploit: orig.exploit,
    }))
}

/// `replaceCertificate8900`.
pub fn replace_certificate_8900(
    file: &mut dyn AbstractFile,
    certificate: &mut dyn AbstractFile,
) -> bool {
    match file.as_any_mut().downcast_mut::<Img8900File>() {
        Some(f) => f.do_replace_certificate(certificate),
        None => false,
    }
}

/// `exploit8900`.
pub fn exploit_8900(file: &mut dyn AbstractFile) -> bool {
    match file.as_any_mut().downcast_mut::<Img8900File>() {
        Some(f) => {
            f.exploit = true;
            f.dirty = true;
            true
        }
        None => false,
    }
}

pub fn createAbstractFileFrom8900(file: Box<dyn AbstractFile>) -> Option<Box<dyn AbstractFile>> {
    create_abstract_file_from_8900(file)
}

pub fn duplicate8900File(
    file: &mut dyn AbstractFile,
    backing: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    duplicate_8900_file(file, backing)
}

pub fn replaceCertificate8900(
    file: &mut dyn AbstractFile,
    certificate: &mut dyn AbstractFile,
) -> bool {
    replace_certificate_8900(file, certificate)
}

pub fn exploit8900(file: &mut dyn AbstractFile) -> bool {
    exploit_8900(file)
}
