//! Safe port of xpwn's `img3.c` (Apple Img3 format).
//!
//! Img3 numeric fields are little-endian on disk. Element headers are 12
//! bytes (`magic`, `fullSize`, `dataSize`); the root header additionally has
//! `shshOffset` and `name` for a total of 20 bytes.

use crate::aes::{Aes, AesKeyLen};
use crate::tools::abstractfile::{AbstractFile, AbstractFileType, read_exact};
use std::any::Any;

pub const IMG3_MAGIC: u32 = 0x496D_6733;
pub const IMG3_DATA_MAGIC: u32 = 0x4441_5441;
pub const IMG3_VERS_MAGIC: u32 = 0x5645_5253;
pub const IMG3_SEPO_MAGIC: u32 = 0x5345_504F;
pub const IMG3_SCEP_MAGIC: u32 = 0x5343_4550;
pub const IMG3_BORD_MAGIC: u32 = 0x424F_5244;
pub const IMG3_BDID_MAGIC: u32 = 0x4244_4944;
pub const IMG3_SHSH_MAGIC: u32 = 0x5348_5348;
pub const IMG3_CERT_MAGIC: u32 = 0x4345_5254;
pub const IMG3_KBAG_MAGIC: u32 = 0x4B42_4147;
pub const IMG3_TYPE_MAGIC: u32 = 0x5459_5045;

pub const IMG3_SIGNATURE: u32 = IMG3_MAGIC;
pub const IMG3_HEADER_SIZE: usize = 12;
pub const IMG3_ROOT_HEADER_SIZE: usize = 20;

fn le_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn write_le_u32(out: &mut [u8], off: usize, v: u32) {
    out[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

#[derive(Clone)]
pub struct Img3Element {
    pub magic: u32,
    pub size: u32,
    pub data_size: u32,
    pub shsh_offset: u32,
    pub name: u32,
    pub data: Vec<u8>,
    pub children: Vec<Img3Element>,
}

impl Img3Element {
    pub fn is_root(&self) -> bool {
        self.magic == IMG3_MAGIC
    }

    fn kbag_key_modifier(&self) -> Option<u32> {
        if self.data.len() >= 4 {
            Some(le_u32(&self.data, 0))
        } else {
            None
        }
    }

    fn kbag_key_bits(&self) -> Option<u32> {
        if self.data.len() >= 8 {
            Some(le_u32(&self.data, 4))
        } else {
            None
        }
    }
}

fn read_img3_element(file: &mut dyn AbstractFile, depth: usize) -> Option<Img3Element> {
    if depth > 16 {
        return None;
    }
    let cur_pos = file.tell();
    if cur_pos < 0 {
        return None;
    }
    let total_length = file.get_length();
    if total_length < 0 || cur_pos > total_length {
        return None;
    }
    if total_length - cur_pos < IMG3_HEADER_SIZE as i64 {
        return None;
    }
    let mut hdr = [0u8; IMG3_HEADER_SIZE];
    if !read_exact(file, &mut hdr) {
        return None;
    }
    let magic = le_u32(&hdr, 0);
    let size = le_u32(&hdr, 4);
    let data_size = le_u32(&hdr, 8);
    if size < IMG3_HEADER_SIZE as u32 {
        return None;
    }
    if (cur_pos as i128) + (size as i128) > (total_length as i128) {
        return None;
    }

    if magic == IMG3_MAGIC {
        if size < IMG3_ROOT_HEADER_SIZE as u32 {
            return None;
        }
        let mut extra = [0u8; 8];
        if !read_exact(file, &mut extra) {
            return None;
        }
        let shsh_offset = le_u32(&extra, 0);
        let name = le_u32(&extra, 4);
        if data_size as u64 > (size - IMG3_ROOT_HEADER_SIZE as u32) as u64 {
            return None;
        }
        let mut children = Vec::new();
        let mut consumed: u64 = 0;
        while consumed < data_size as u64 {
            let child = read_img3_element(file, depth + 1)?;
            let csize = child.size as u64;
            if csize < IMG3_HEADER_SIZE as u64 || csize > (data_size as u64) - consumed {
                return None;
            }
            consumed += csize;
            children.push(child);
        }
        file.seek(cur_pos + size as i64);
        Some(Img3Element {
            magic,
            size,
            data_size,
            shsh_offset,
            name,
            data: Vec::new(),
            children,
        })
    } else {
        let body_capacity = (size - IMG3_HEADER_SIZE as u32) as u64;
        if data_size as u64 > body_capacity {
            return None;
        }
        if data_size > 512 * 1024 * 1024 {
            return None;
        }
        let remaining_file = total_length - file.tell().max(0);
        if data_size as i64 > remaining_file {
            return None;
        }
        let mut data = vec![0u8; data_size as usize];
        if data_size > 0 && !read_exact(file, &mut data) {
            return None;
        }
        file.seek(cur_pos + size as i64);
        Some(Img3Element {
            magic,
            size,
            data_size,
            shsh_offset: 0,
            name: 0,
            data,
            children: Vec::new(),
        })
    }
}

fn write_img3_element(
    file: &mut dyn AbstractFile,
    element: &mut Img3Element,
    encrypted: bool,
    exploit24k: bool,
    exploit_n8824k: bool,
) {
    if exploit24k && element.magic == IMG3_TYPE_MAGIC {
        return;
    }
    let cur_pos = file.tell();
    let mut hdr = [0u8; IMG3_HEADER_SIZE];
    write_le_u32(&mut hdr, 0, element.magic);
    write_le_u32(&mut hdr, 4, element.size);
    write_le_u32(&mut hdr, 8, element.data_size);
    file.write(&hdr);

    if element.magic == IMG3_MAGIC {
        write_img3_root(file, element, encrypted, exploit24k, exploit_n8824k);
    } else {
        let data_size = element.data_size as usize;
        if data_size > 0 {
            if element.data.len() >= data_size {
                file.write(&element.data[..data_size]);
            } else {
                file.write(&element.data);
                let missing = data_size - element.data.len();
                let zeros = vec![0u8; missing.min(1024 * 1024)];
                let mut left = missing;
                while left > 0 {
                    let n = left.min(zeros.len());
                    file.write(&zeros[..n]);
                    left -= n;
                }
            }
        }
        let padding = (element.size as i64
            - IMG3_HEADER_SIZE as i64
            - element.data_size as i64)
            .max(0) as usize;
        if padding > 0 {
            let zeros = vec![0u8; padding.min(1024 * 64)];
            let mut left = padding;
            while left > 0 {
                let n = left.min(zeros.len());
                file.write(&zeros[..n]);
                left -= n;
            }
        }
    }
    file.seek(cur_pos + element.size as i64);
}

fn write_img3_root(
    file: &mut dyn AbstractFile,
    root: &mut Img3Element,
    encrypted: bool,
    exploit24k: bool,
    exploit_n8824k: bool,
) {
    let cur_pos = file.tell() - IMG3_HEADER_SIZE as i64;
    file.seek(cur_pos + IMG3_ROOT_HEADER_SIZE as i64);

    for i in 0..root.children.len() {
        if root.children[i].magic == IMG3_SHSH_MAGIC {
            root.shsh_offset = (file.tell() - IMG3_ROOT_HEADER_SIZE as i64) as u32;
        }
        let is_kbag = root.children[i].magic == IMG3_KBAG_MAGIC;
        if !is_kbag || encrypted {
            let child = &mut root.children[i];
            write_img3_element(file, child, encrypted, exploit24k, exploit_n8824k);
        }
    }

    root.data_size = (file.tell() - (cur_pos + IMG3_ROOT_HEADER_SIZE as i64)) as u32;
    root.size = (IMG3_ROOT_HEADER_SIZE as u32).saturating_add(root.data_size);

    file.seek(cur_pos);
    let mut hdr = [0u8; IMG3_ROOT_HEADER_SIZE];
    write_le_u32(&mut hdr, 0, root.magic);
    write_le_u32(&mut hdr, 4, root.size);
    write_le_u32(&mut hdr, 8, root.data_size);
    write_le_u32(&mut hdr, 12, root.shsh_offset);
    write_le_u32(&mut hdr, 16, root.name);
    file.write(&hdr);
    file.seek(root.size as i64);
}

pub struct Img3File {
    pub root: Img3Element,
    pub data_idx: Option<usize>,
    pub cert_idx: Option<usize>,
    pub kbag_idx: Option<usize>,
    pub type_idx: Option<usize>,
    pub offset: usize,
    pub iv: [u8; 16],
    file: Box<dyn AbstractFile>,
    dirty: bool,
    encrypted: bool,
    encrypt_key: Option<Aes>,
    decrypt_key: Option<Aes>,
    exploit24k: bool,
    exploit_n8824k: bool,
}

impl Img3File {
    fn find_indices(root: &Img3Element) -> (Option<usize>, Option<usize>, Option<usize>, Option<usize>) {
        let mut data_idx = None;
        let mut cert_idx = None;
        let mut kbag_idx = None;
        let mut type_idx = None;
        for (i, child) in root.children.iter().enumerate() {
            match child.magic {
                IMG3_DATA_MAGIC => data_idx = Some(i),
                IMG3_CERT_MAGIC => cert_idx = Some(i),
                IMG3_TYPE_MAGIC => type_idx = Some(i),
                IMG3_KBAG_MAGIC => {
                    if child.kbag_key_modifier() == Some(1) {
                        kbag_idx = Some(i);
                    }
                }
                _ => {}
            }
        }
        (data_idx, cert_idx, kbag_idx, type_idx)
    }

    fn data_element(&self) -> Option<&Img3Element> {
        self.data_idx.and_then(|i| self.root.children.get(i))
    }

    fn data_element_mut(&mut self) -> Option<&mut Img3Element> {
        self.data_idx.and_then(|i| self.root.children.get_mut(i))
    }

    fn do_replace_certificate(&mut self, certificate: &mut dyn AbstractFile) -> bool {
        let idx = match self.cert_idx {
            Some(i) => i,
            None => return false,
        };
        let length = certificate.get_length();
        if length < 0 || length > 512 * 1024 * 1024 || length > u32::MAX as i64 {
            return false;
        }
        let len = length as usize;
        let mut buf = vec![0u8; len];
        if len > 0 && !read_exact(certificate, &mut buf) {
            return false;
        }
        if let Some(elem) = self.root.children.get_mut(idx) {
            elem.data_size = len as u32;
            elem.size = elem.data_size + IMG3_HEADER_SIZE as u32;
            elem.data = buf;
            self.dirty = true;
            true
        } else {
            false
        }
    }

    fn do_set_key(&mut self, key: &[u32], iv: &[u32]) -> bool {
        let kbag_idx = match self.kbag_idx {
            Some(i) => i,
            None => return false,
        };
        let key_bits = match self
            .root
            .children
            .get(kbag_idx)
            .and_then(|c| c.kbag_key_bits())
        {
            Some(b) => b,
            None => return false,
        };
        let key_len = match key_bits {
            128 => AesKeyLen::Aes128,
            192 => AesKeyLen::Aes192,
            256 => AesKeyLen::Aes256,
            _ => {
                eprintln!("error: invalid Img3 KBAG key length: {}", key_bits);
                return false;
            }
        };
        let n = key_len.bytes();
        let mut bkey = [0u8; 32];
        for i in 0..16 {
            self.iv[i] = iv.get(i).copied().unwrap_or(0) as u8;
        }
        for i in 0..n {
            bkey[i] = key.get(i).copied().unwrap_or(0) as u8;
        }
        let enc = Aes::new(&bkey[..n], key_len);
        let dec = Aes::new(&bkey[..n], key_len);
        if !self.encrypted {
            if let Some(idx) = self.data_idx {
                let ivec = self.iv;
                if let Some(elem) = self.root.children.get_mut(idx) {
                    let body = elem.size.saturating_sub(IMG3_HEADER_SIZE as u32) as usize;
                    let aligned = (body / 16) * 16;
                    let avail = aligned.min(elem.data.len());
                    let avail = (avail / 16) * 16;
                    if avail > 0 {
                        dec.decrypt_cbc(&mut elem.data[..avail], Some(&ivec));
                    }
                }
            }
        }
        self.encrypt_key = Some(enc);
        self.decrypt_key = Some(dec);
        self.encrypted = true;
        true
    }
}

impl AbstractFile for Img3File {
    fn read(&mut self, data: &mut [u8]) -> usize {
        let Some(elem) = self.data_element() else {
            return 0;
        };
        if self.offset >= elem.data.len() {
            return 0;
        }
        let n = data.len().min(elem.data.len() - self.offset);
        data[..n].copy_from_slice(&elem.data[self.offset..self.offset + n]);
        self.offset += n;
        n
    }

    fn write(&mut self, data: &[u8]) -> usize {
        let Some(idx) = self.data_idx else {
            return 0;
        };
        let end = match self.offset.checked_add(data.len()) {
            Some(v) if v <= u32::MAX as usize => v,
            _ => return 0,
        };
        let Some(elem) = self.root.children.get_mut(idx) else {
            return 0;
        };
        if end > elem.data_size as usize || end > elem.data.len() {
            elem.data_size = end as u32;
            let mut size = (end as u32).saturating_add(IMG3_HEADER_SIZE as u32);
            if size % 4 != 0 {
                size += 4 - (size % 4);
            }
            elem.size = size;
            elem.data.resize(end, 0);
        }
        elem.data[self.offset..end].copy_from_slice(data);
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
        self.data_element()
            .map(|e| e.data_size as i64)
            .unwrap_or(0)
    }

    fn close(&mut self) {
        if self.dirty {
            if self.encrypted {
                if let Some(idx) = self.data_idx {
                    if let Some(key) = self.encrypt_key.as_ref() {
                        let ivec = self.iv;
                        if let Some(elem) = self.root.children.get_mut(idx) {
                            let aligned = ((elem.data_size as usize) / 16) * 16;
                            let avail = aligned.min(elem.data.len());
                            let avail = (avail / 16) * 16;
                            if avail >= 16 {
                                key.encrypt_cbc(&mut elem.data[..avail], Some(&ivec));
                            }
                        }
                    }
                }
            }
            if self.exploit24k || self.exploit_n8824k {
                let patched = if self.exploit24k {
                    0x2202_3001u32
                } else {
                    0x8402_3001u32
                };
                if let Some(elem) = self.data_element_mut() {
                    if elem.data.len() >= 4 {
                        elem.data[0..4].copy_from_slice(&patched.to_le_bytes());
                    }
                }
            }

            self.file.seek(0);
            self.root.data_size = 0;
            self.root.size = 0;
            let file = &mut *self.file;
            let root = &mut self.root;
            write_img3_element(
                file,
                root,
                self.encrypted,
                self.exploit24k,
                self.exploit_n8824k,
            );
        }
        self.file.close();
    }

    fn file_type(&self) -> AbstractFileType {
        AbstractFileType::Img3
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn set_key(&mut self, key: &[u32], iv: &[u32]) -> bool {
        self.do_set_key(key, iv)
    }

    fn replace_certificate(&mut self, certificate: &mut dyn AbstractFile) -> bool {
        self.do_replace_certificate(certificate)
    }
}

/// `createAbstractFileFromImg3`.
pub fn create_abstract_file_from_img3(
    mut file: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    if file.seek(0) != 0 {
        return None;
    }
    let root = read_img3_element(&mut *file, 0)?;
    if !root.is_root() {
        return None;
    }
    let (data_idx, cert_idx, kbag_idx, type_idx) = Img3File::find_indices(&root);
    Some(Box::new(Img3File {
        root,
        data_idx,
        cert_idx,
        kbag_idx,
        type_idx,
        offset: 0,
        iv: [0u8; 16],
        file,
        dirty: false,
        encrypted: false,
        encrypt_key: None,
        decrypt_key: None,
        exploit24k: false,
        exploit_n8824k: false,
    }))
}

/// `duplicateImg3File`.
pub fn duplicate_img3_file(
    file: &mut dyn AbstractFile,
    backing: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    let orig = file.as_any_mut().downcast_mut::<Img3File>()?;
    let data_idx = orig.data_idx?;
    let (data_idx2, cert_idx, kbag_idx, type_idx) = Img3File::find_indices(&orig.root);
    let mut root = orig.root.clone();
    if let Some(elem) = root.children.get_mut(data_idx) {
        elem.data_size = 0;
        elem.size = IMG3_HEADER_SIZE as u32;
        elem.data.clear();
    }
    Some(Box::new(Img3File {
        root,
        data_idx: Some(data_idx2.unwrap_or(data_idx)),
        cert_idx,
        kbag_idx,
        type_idx,
        offset: 0,
        iv: [0u8; 16],
        file: backing,
        dirty: true,
        encrypted: false,
        encrypt_key: None,
        decrypt_key: None,
        exploit24k: false,
        exploit_n8824k: false,
    }))
}

/// `replaceCertificateImg3`.
pub fn replace_certificate_img3(
    file: &mut dyn AbstractFile,
    certificate: &mut dyn AbstractFile,
) -> bool {
    match file.as_any_mut().downcast_mut::<Img3File>() {
        Some(f) => f.do_replace_certificate(certificate),
        None => false,
    }
}

/// `exploit24kpwn` (exposed for API compatibility; only the local payload
/// dword patch and TYPE-tag omission are performed).
pub fn exploit_24kpwn(file: &mut dyn AbstractFile) -> bool {
    match file.as_any_mut().downcast_mut::<Img3File>() {
        Some(f) => {
            f.exploit24k = true;
            f.dirty = true;
            true
        }
        None => false,
    }
}

/// `exploitN8824kpwn`.
pub fn exploit_n8824kpwn(file: &mut dyn AbstractFile) -> bool {
    match file.as_any_mut().downcast_mut::<Img3File>() {
        Some(f) => {
            f.exploit_n8824k = true;
            f.dirty = true;
            true
        }
        None => false,
    }
}

pub fn createAbstractFileFromImg3(file: Box<dyn AbstractFile>) -> Option<Box<dyn AbstractFile>> {
    create_abstract_file_from_img3(file)
}

pub fn duplicateImg3File(
    file: &mut dyn AbstractFile,
    backing: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    duplicate_img3_file(file, backing)
}

pub fn replaceCertificateImg3(
    file: &mut dyn AbstractFile,
    certificate: &mut dyn AbstractFile,
) -> bool {
    replace_certificate_img3(file, certificate)
}

pub fn exploit24kpwn(file: &mut dyn AbstractFile) -> bool {
    exploit_24kpwn(file)
}

pub fn exploitN8824kpwn(file: &mut dyn AbstractFile) -> bool {
    exploit_n8824kpwn(file)
}
