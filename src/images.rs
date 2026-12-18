//! IMG2/IMG3 boot image handling for the NOR (port of `images.c` /
//! `includes/images.h`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::aes::{self, AesKeyLen, AesKeyType};
use crate::commands::{self, OpibCommand};
use crate::error::*;
use crate::mtd::{self, Mtd, MtdUsage};
use crate::sha1;
use crate::util;
use crate::alloc::sync::{Arc, Mutex, OnceLock};

pub const IMG2_SIGNATURE: u32 = 0x494D_4732;
pub const IMG3_MAGIC: u32 = 0x496d_6733;
pub const IMG3_DATA_MAGIC: u32 = 0x4441_5441;
pub const IMG3_VERS_MAGIC: u32 = 0x5645_5253;
pub const IMG3_SEPO_MAGIC: u32 = 0x5345_504f;
pub const IMG3_SCEP_MAGIC: u32 = 0x5343_4550;
pub const IMG3_BORD_MAGIC: u32 = 0x424f_5244;
pub const IMG3_BDID_MAGIC: u32 = 0x4244_4944;
pub const IMG3_SHSH_MAGIC: u32 = 0x5348_5348;
pub const IMG3_CERT_MAGIC: u32 = 0x4345_5254;
pub const IMG3_KBAG_MAGIC: u32 = 0x4B42_4147;

pub const IMG2_HEADER_SIZE: usize = 0x400;
pub const IMG3_HEADER_SIZE: usize = 12;
pub const IMG3_ROOT_HEADER_SIZE: usize = 20;
pub const NOR_END: u32 = 0xFC000;

pub const IMG2_HASH_PADDING: [u8; 44] = [
    0xAD, 0x2E, 0xE3, 0x8D, 0x2D, 0x9B, 0xE4, 0x35, 0x99, 4, 0x44, 0x33, 0x65, 0x3D, 0xF0,
    0x74, 0x98, 0xD8, 0x56, 0x3B, 0x4F, 0xF9, 0x6A, 0x55, 0x45, 0xCE, 0x82, 0xF2, 0x9A, 0x5A,
    0xC2, 0xBC, 0x47, 0x61, 0x6D, 0x65, 0x4F, 0x76, 0x65, 0x72, 0xA6, 0xA0, 0x99, 0x13,
];

#[derive(Clone, Debug)]
pub struct Image {
    pub type_: u32,
    pub offset: u32,
    pub index: u32,
    pub length: u32,
    pub padded: u32,
    pub data_hash: [u8; 0x40],
    pub hash_match: bool,
}

impl Default for Image {
    fn default() -> Self {
        Image {
            type_: 0,
            offset: 0,
            index: 0,
            length: 0,
            padded: 0,
            data_hash: [0u8; 0x40],
            hash_match: false,
        }
    }
}

#[derive(Clone, Debug)]
struct Img2Header {
    signature: u32,
    image_type: u32,
    unknown1: u16,
    security_epoch: u16,
    flags1: u32,
    data_len_padded: u32,
    data_len: u32,
    index: u32,
    flags2: u32,
    data_hash: [u8; 0x40],
    unknown_length: u32,
    header_checksum: u32,
    unknown_checksum: u32,
    unknown: [u8; 0x374],
    hash: [u8; 0x20],
}

impl Img2Header {
    fn parse(b: &[u8]) -> Self {
        let mut h = Img2Header {
            signature: le32(b, 0),
            image_type: le32(b, 4),
            unknown1: le16(b, 8),
            security_epoch: le16(b, 0xa),
            flags1: le32(b, 0xc),
            data_len_padded: le32(b, 0x10),
            data_len: le32(b, 0x14),
            index: le32(b, 0x18),
            flags2: le32(b, 0x1c),
            data_hash: [0u8; 0x40],
            unknown_length: le32(b, 0x60),
            header_checksum: le32(b, 0x64),
            unknown_checksum: le32(b, 0x68),
            unknown: [0u8; 0x374],
            hash: [0u8; 0x20],
        };
        h.data_hash.copy_from_slice(&b[0x20..0x60]);
        h.unknown.copy_from_slice(&b[0x6c..0x3e0]);
        h.hash.copy_from_slice(&b[0x3e0..0x400]);
        h
    }

    fn serialize(&self) -> [u8; IMG2_HEADER_SIZE] {
        let mut b = [0u8; IMG2_HEADER_SIZE];
        b[0..4].copy_from_slice(&self.signature.to_le_bytes());
        b[4..8].copy_from_slice(&self.image_type.to_le_bytes());
        b[8..10].copy_from_slice(&self.unknown1.to_le_bytes());
        b[0xa..0xc].copy_from_slice(&self.security_epoch.to_le_bytes());
        b[0xc..0x10].copy_from_slice(&self.flags1.to_le_bytes());
        b[0x10..0x14].copy_from_slice(&self.data_len_padded.to_le_bytes());
        b[0x14..0x18].copy_from_slice(&self.data_len.to_le_bytes());
        b[0x18..0x1c].copy_from_slice(&self.index.to_le_bytes());
        b[0x1c..0x20].copy_from_slice(&self.flags2.to_le_bytes());
        b[0x20..0x60].copy_from_slice(&self.data_hash);
        b[0x60..0x64].copy_from_slice(&self.unknown_length.to_le_bytes());
        b[0x64..0x68].copy_from_slice(&self.header_checksum.to_le_bytes());
        b[0x68..0x6c].copy_from_slice(&self.unknown_checksum.to_le_bytes());
        b[0x6c..0x3e0].copy_from_slice(&self.unknown);
        b[0x3e0..0x400].copy_from_slice(&self.hash);
        b
    }
}

fn le16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}
fn le32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}
fn put_le32(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

#[derive(Default)]
struct ImagesState {
    images: Vec<Image>,
    max_offset: u32,
    images_start: u32,
    segment_size: u32,
    is_img3: bool,
}

static IMAGES: OnceLock<Mutex<ImagesState>> = OnceLock::new();

fn state() -> &'static Mutex<ImagesState> {
    IMAGES.get_or_init(|| Mutex::new(ImagesState::default()))
}

fn images_device() -> Option<Arc<Mutex<Mtd>>> {
    mtd::mtd_find_usage(MtdUsage::BootImages)
}

fn mtd_read(dev: &Arc<Mutex<Mtd>>, off: u64, buf: &mut [u8]) -> u32 {
    dev.lock().unwrap().read(off, buf)
}

fn mtd_write(dev: &Arc<Mutex<Mtd>>, off: u64, buf: &[u8]) -> u32 {
    dev.lock().unwrap().write(off, buf)
}

pub fn calculate_hash(header_prefix: &[u8]) -> [u8; 0x20] {
    let digest = sha1::sha1(&header_prefix[..0x3e0.min(header_prefix.len())]);
    let mut hash = [0u8; 0x20];
    hash[..20].copy_from_slice(&digest);
    hash[20..32].copy_from_slice(&IMG2_HASH_PADDING[..12]);
    aes::aes_img2verify_encrypt(&mut hash, None);
    hash
}

pub fn calculate_data_hash(data: &[u8]) -> [u8; 0x40] {
    let digest = sha1::sha1(data);
    let mut hash = [0u8; 0x40];
    hash[..20].copy_from_slice(&digest);
    hash[20..64].copy_from_slice(&IMG2_HASH_PADDING[..44]);
    aes::aes_img2verify_encrypt(&mut hash, None);
    hash
}

fn img3_setup(dev: &Arc<Mutex<Mtd>>, st: &mut ImagesState) {
    let mut offset = st.images_start;
    let mut index = 0u32;
    let mut root = [0u8; IMG3_ROOT_HEADER_SIZE];
    while offset < NOR_END {
        if failed(mtd_read(dev, offset as u64, &mut root)) {
            break;
        }
        let magic = le32(&root, 0);
        if magic != IMG3_MAGIC {
            break;
        }
        let size = le32(&root, 4);
        let data_size = le32(&root, 8);
        let name = le32(&root, 0x10);
        if size == 0 {
            break;
        }
        let img = Image {
            type_: name,
            offset,
            index,
            length: data_size,
            padded: size,
            data_hash: [0u8; 0x40],
            hash_match: true,
        };
        index += 1;
        if offset.saturating_add(size) > st.max_offset {
            st.max_offset = offset.saturating_add(size);
        }
        st.images.push(img);
        offset = offset.saturating_add(size);
    }
}

pub fn images_setup() -> i32 {
    let Some(dev) = images_device() else {
        return -1;
    };
    dev.lock().unwrap().prepare();

    // Find the IMG2 header by scanning page-aligned offsets.
    let mut header = [0u8; 0x400];
    let mut img2_offset = 0u32;
    while img2_offset < NOR_END {
        if failed(mtd_read(&dev, img2_offset as u64, &mut header)) {
            break;
        }
        if le32(&header, 0) == IMG2_SIGNATURE {
            break;
        }
        img2_offset += 4096;
    }
    let segment_size = le32(&header, 4);
    let data_start = le32(&header, 8);
    let images_start = le32(&header, 0xc);
    let images_start = (images_start.wrapping_add(data_start)).wrapping_mul(segment_size);

    let mut img3_hdr = [0u8; 12];
    let _ = mtd_read(&dev, images_start as u64, &mut img3_hdr);

    let mut st = state().lock().unwrap();
    st.images.clear();
    st.max_offset = 0;
    st.segment_size = segment_size;
    st.images_start = images_start;
    st.is_img3 = false;

    if le32(&img3_hdr, 0) == IMG3_MAGIC {
        st.is_img3 = true;
        img3_setup(&dev, &mut st);
        drop(st);
        dev.lock().unwrap().finish();
        return 0;
    }

    let mut cur_offset = images_start;
    let mut cur_img2 = [0u8; IMG2_HEADER_SIZE];
    while cur_offset < NOR_END && segment_size != 0 {
        if succeeded(mtd_read(&dev, cur_offset as u64, &mut cur_img2)) {
            if le32(&cur_img2, 0) == IMG2_SIGNATURE {
                let checksum = util::crc32(Some(0), &cur_img2[..0x64]);
                if checksum != le32(&cur_img2, 0x64) {
                    util::buffer_printf(&format!("Checksum mismatch at {:x}\r\n", cur_offset));
                    cur_offset = cur_offset.wrapping_add(segment_size);
                    continue;
                }
                let h = Img2Header::parse(&cur_img2);
                let calc = calculate_hash(&cur_img2);
                let hash_match = calc[..] == h.hash[..];
                let img = Image {
                    type_: h.image_type,
                    offset: cur_offset,
                    index: h.index,
                    length: h.data_len,
                    padded: h.data_len_padded,
                    data_hash: h.data_hash,
                    hash_match,
                };
                if cur_offset.saturating_add(img.padded) > st.max_offset {
                    st.max_offset = cur_offset.saturating_add(img.padded);
                }
                st.images.push(img);
            }
        }
        cur_offset = cur_offset.wrapping_add(segment_size);
    }
    drop(st);
    dev.lock().unwrap().finish();
    0
}

pub fn images_list_vec() -> Vec<Image> {
    state().lock().unwrap().images.clone()
}

pub fn images_list() {
    let st = state().lock().unwrap();
    if st.images.is_empty() {
        util::buffer_printf("images: No boot images.\n");
        return;
    }
    for img in &st.images {
        util::buffer_printf(&format!(
            "{}({}/{}): offset: 0x{:x}, length: 0x{:x}, padded: 0x{:x}\r\n",
            crate::fourcc_display(img.type_),
            img.index,
            if img.hash_match { 1 } else { 0 },
            img.offset,
            img.length,
            img.padded
        ));
    }
}

pub fn images_get(type_: u32) -> Option<Image> {
    state()
        .lock()
        .unwrap()
        .images
        .iter()
        .find(|i| i.type_ == type_)
        .cloned()
}

pub fn images_get_last_apple_image() -> Option<Image> {
    let st = state().lock().unwrap();
    let mut last = None;
    for (i, img) in st.images.iter().enumerate() {
        last = Some(img.clone());
        if let Some(next) = st.images.get(i + 1) {
            let mtz2 = crate::fourcc(b"mtz2");
            let mtza = crate::fourcc(b"mtza");
            if next.type_ == mtz2 || next.type_ == mtza {
                return last;
            }
        }
    }
    last
}

pub fn images_release() {
    let mut st = state().lock().unwrap();
    st.images.clear();
}

pub fn images_append(data: &[u8]) {
    let Some(dev) = images_device() else {
        return;
    };
    dev.lock().unwrap().prepare();
    let max_offset = state().lock().unwrap().max_offset;
    if max_offset >= 0xfc000 || max_offset.saturating_add(data.len() as u32) >= 0xfc000 {
        util::buffer_printf(&format!(
            "**ABORTED** Writing image of size {} at {:x} would overflow NOR!\r\n",
            data.len(),
            max_offset
        ));
    } else {
        mtd_write(&dev, max_offset as u64, data);
        if max_offset + (data.len() as u32) < 0xfc000 {
            mtd_write(&dev, (max_offset + data.len() as u32) as u64, &[0u8]);
        }
        images_release();
        images_setup();
    }
    dev.lock().unwrap().finish();
}

pub fn images_rewind() {
    let mut st = state().lock().unwrap();
    st.max_offset = st.images_start;
}

pub fn images_duplicate(image: &Image, type_: u32, index: i32) {
    let Some(dev) = images_device() else {
        return;
    };
    dev.lock().unwrap().prepare();
    let (max_offset, segment_size) = {
        let st = state().lock().unwrap();
        (st.max_offset, st.segment_size)
    };
    if segment_size == 0 {
        dev.lock().unwrap().finish();
        return;
    }
    let offset = max_offset + (segment_size - (max_offset % segment_size));
    let total_len = IMG2_HEADER_SIZE + image.padded as usize;
    let mut buffer = vec![0u8; total_len];
    mtd_read(&dev, image.offset as u64, &mut buffer);
    {
        let mut header = Img2Header::parse(&buffer[..IMG2_HEADER_SIZE]);
        header.image_type = type_;
        if index >= 0 {
            header.index = index as u32;
        }
        header.data_hash = calculate_data_hash(&buffer[IMG2_HEADER_SIZE..]);
        let serialized = header.serialize();
        buffer[..IMG2_HEADER_SIZE].copy_from_slice(&serialized);
        let checksum = util::crc32(Some(0), &buffer[..0x64]);
        put_le32(&mut buffer, 0x64, checksum);
        let hash = calculate_hash(&buffer[..IMG2_HEADER_SIZE]);
        buffer[0x3e0..0x400].copy_from_slice(&hash);
    }
    mtd_write(&dev, offset as u64, &buffer);
    dev.lock().unwrap().finish();
    images_release();
    images_setup();
}

pub fn images_duplicate_at(image: &Image, type_: u32, index: i32, offset: u32) {
    let Some(dev) = images_device() else {
        return;
    };
    dev.lock().unwrap().prepare();
    let total_len = IMG2_HEADER_SIZE + image.padded as usize;
    let mut buffer = vec![0u8; total_len];
    mtd_read(&dev, image.offset as u64, &mut buffer);
    {
        let mut header = Img2Header::parse(&buffer[..IMG2_HEADER_SIZE]);
        header.image_type = type_;
        if index >= 0 {
            header.index = index as u32;
        }
        header.data_hash = calculate_data_hash(&buffer[IMG2_HEADER_SIZE..]);
        let serialized = header.serialize();
        buffer[..IMG2_HEADER_SIZE].copy_from_slice(&serialized);
        let checksum = util::crc32(Some(0), &buffer[..0x64]);
        put_le32(&mut buffer, 0x64, checksum);
        let hash = calculate_hash(&buffer[..IMG2_HEADER_SIZE]);
        buffer[0x3e0..0x400].copy_from_slice(&hash);
    }
    mtd_write(&dev, offset as u64, &buffer);
    dev.lock().unwrap().finish();
    images_release();
    images_setup();
}

pub fn images_from_template(
    image: &Image,
    type_: u32,
    index: i32,
    data: &[u8],
    encrypt: bool,
) {
    let Some(dev) = images_device() else {
        return;
    };
    dev.lock().unwrap().prepare();
    let (max_offset, segment_size) = {
        let st = state().lock().unwrap();
        (st.max_offset, st.segment_size)
    };
    if segment_size == 0 {
        dev.lock().unwrap().finish();
        return;
    }
    let offset = max_offset + (segment_size - (max_offset % segment_size));
    let len = data.len();
    let padded = if len & 0xf != 0 {
        (len & !0xf) + 0x10
    } else {
        len
    };
    let total_len = IMG2_HEADER_SIZE + padded;
    let mut buffer = vec![0u8; total_len];
    mtd_read(&dev, image.offset as u64, &mut buffer[..IMG2_HEADER_SIZE]);
    {
        let mut header = Img2Header::parse(&buffer[..IMG2_HEADER_SIZE]);
        header.image_type = type_;
        if index >= 0 {
            header.index = index as u32;
        }
        header.data_len = len as u32;
        header.data_len_padded = padded as u32;
        buffer[IMG2_HEADER_SIZE..IMG2_HEADER_SIZE + len].copy_from_slice(data);
        if encrypt {
            aes::aes_838_encrypt(&mut buffer[IMG2_HEADER_SIZE..], None);
        }
        header.data_hash = calculate_data_hash(&buffer[IMG2_HEADER_SIZE..]);
        let serialized = header.serialize();
        buffer[..IMG2_HEADER_SIZE].copy_from_slice(&serialized);
        let checksum = util::crc32(Some(0), &buffer[..0x64]);
        put_le32(&mut buffer, 0x64, checksum);
        let hash = calculate_hash(&buffer[..IMG2_HEADER_SIZE]);
        buffer[0x3e0..0x400].copy_from_slice(&hash);
    }
    mtd_write(&dev, offset as u64, &buffer);
    dev.lock().unwrap().finish();
    images_release();
    images_setup();
}

pub fn images_write(image: &Image, data: &[u8], encrypt: bool) {
    util::buffer_printf(&format!(
        "images_write({:x}, {:x}, {:x})\r\n",
        image.offset,
        data.as_ptr() as usize,
        data.len()
    ));
    let Some(dev) = images_device() else {
        return;
    };
    dev.lock().unwrap().prepare();
    let len = data.len();
    let padded = if len & 0xf != 0 {
        (len & !0xf) + 0x10
    } else {
        len
    };
    let next_offset = {
        let st = state().lock().unwrap();
        let next = st.images.iter().find(|i| i.offset > image.offset);
        next.map(|i| i.offset)
    };
    if let Some(no) = next_offset {
        if image.offset + (IMG2_HEADER_SIZE + padded) as u32 >= no {
            util::buffer_printf("**ABORTED** requested length greater than available space.\r\n");
            dev.lock().unwrap().finish();
            return;
        }
    }
    let total_len = IMG2_HEADER_SIZE + padded;
    let mut write_buf = vec![0u8; total_len];
    mtd_read(&dev, image.offset as u64, &mut write_buf[..IMG2_HEADER_SIZE]);
    write_buf[IMG2_HEADER_SIZE..IMG2_HEADER_SIZE + len].copy_from_slice(data);
    if encrypt {
        aes::aes_838_encrypt(&mut write_buf[IMG2_HEADER_SIZE..], None);
    }
    {
        let mut header = Img2Header::parse(&write_buf[..IMG2_HEADER_SIZE]);
        header.data_len = len as u32;
        header.data_len_padded = padded as u32;
        header.data_hash = calculate_data_hash(&write_buf[IMG2_HEADER_SIZE..]);
        let serialized = header.serialize();
        write_buf[..IMG2_HEADER_SIZE].copy_from_slice(&serialized);
        let checksum = util::crc32(Some(0), &write_buf[..0x64]);
        put_le32(&mut write_buf, 0x64, checksum);
        let hash = calculate_hash(&write_buf[..IMG2_HEADER_SIZE]);
        write_buf[0x3e0..0x400].copy_from_slice(&hash);
    }
    mtd_write(&dev, image.offset as u64, &write_buf);
    dev.lock().unwrap().finish();
    images_release();
    images_setup();
}

fn find_img3_chunks(data: &[u8]) -> (usize, usize, usize, usize, usize) {
    // Returns (data_offset, data_length, kbag_offset, kbag_length, content_len)
    let content_len = if data.len() >= 12 {
        le32(data, 8) as usize
    } else {
        0
    };
    let mut data_offset = 0usize;
    let mut data_length = 0usize;
    let mut kbag_offset = 0usize;
    let mut kbag_length = 0usize;
    let mut rel = IMG3_ROOT_HEADER_SIZE;
    while rel + IMG3_ROOT_HEADER_SIZE <= data.len()
        && rel - IMG3_ROOT_HEADER_SIZE < content_len
    {
        let h = &data[rel..];
        let magic = le32(h, 0);
        let size = le32(h, 4) as usize;
        let data_size = le32(h, 8) as usize;
        if magic == IMG3_DATA_MAGIC {
            data_offset = rel + IMG3_HEADER_SIZE;
            data_length = data_size;
        }
        if magic == IMG3_KBAG_MAGIC {
            kbag_offset = rel + IMG3_HEADER_SIZE;
            kbag_length = data_size;
        }
        if size == 0 {
            break;
        }
        rel += size;
    }
    (data_offset, data_length, kbag_offset, kbag_length, content_len)
}

pub fn images_read(image: &Image) -> Option<Vec<u8>> {
    let dev = images_device()?;
    dev.lock().unwrap().prepare();
    let is_img3 = state().lock().unwrap().is_img3;
    let mut buffer = vec![0u8; image.padded as usize];
    if !is_img3 {
        let _ = mtd_read(
            &dev,
            (image.offset as usize + IMG2_HEADER_SIZE) as u64,
            &mut buffer[..image.length as usize],
        );
        aes::aes_838_decrypt(&mut buffer[..image.length as usize], None);
        buffer.truncate(image.length as usize);
        dev.lock().unwrap().finish();
        return Some(buffer);
    }
    let _ = mtd_read(&dev, image.offset as u64, &mut buffer);
    let (data_offset, data_length, kbag_offset, kbag_length, _) = find_img3_chunks(&buffer);
    if kbag_length >= 8 && kbag_offset + kbag_length <= buffer.len() {
        let key_modifier = le32(&buffer, kbag_offset);
        let key_bits = le32(&buffer, kbag_offset + 4);
        if key_modifier == 1 {
            let amt = (16 + (key_bits / 8)) as usize;
            let start = kbag_offset + 8;
            if start + amt <= buffer.len() {
                aes::aes_decrypt(
                    &mut buffer[start..start + amt],
                    AesKeyType::Gid,
                    None,
                    AesKeyLen::Aes128,
                    None,
                );
            }
        }
        let key_len = match key_bits {
            128 => AesKeyLen::Aes128,
            192 => AesKeyLen::Aes192,
            256 => AesKeyLen::Aes256,
            _ => AesKeyLen::Aes128,
        };
        let key_start = kbag_offset + 8 + 16;
        let iv_start = kbag_offset + 8;
        let data_end = (data_offset + (data_length / 16) * 16).min(buffer.len());
        if key_start < buffer.len() && data_offset < data_end {
            let iv = buffer[iv_start..iv_start + 16].to_vec();
            let key = buffer[key_start..key_start + key_len.bytes().min(buffer.len() - key_start)].to_vec();
            if key.len() == key_len.bytes() {
                aes::aes_decrypt(
                    &mut buffer[data_offset..data_end],
                    AesKeyType::Custom,
                    Some(&key),
                    key_len,
                    Some(&iv),
                );
            }
        }
    }
    let new_buf = buffer
        .get(data_offset..data_offset + data_length)
        .map(|s| s.to_vec())
        .unwrap_or_default();
    dev.lock().unwrap().finish();
    Some(new_buf)
}

pub fn images_inject_img3(img3_data: &[u8], new_data: &[u8]) -> Vec<u8> {
    if img3_data.len() < IMG3_ROOT_HEADER_SIZE {
        return img3_data.to_vec();
    }
    let (_data_offset, _data_length_in_read, kbag_offset, kbag_length, content_len) =
        find_img3_chunks(img3_data);
    // The original loops through chunks and tracks header->size for the DATA
    // chunk (including its header) in `dataLength`.
    let mut data_chunk_size = 0usize;
    {
        let mut rel = IMG3_ROOT_HEADER_SIZE;
        while rel + IMG3_ROOT_HEADER_SIZE <= img3_data.len()
            && rel - IMG3_ROOT_HEADER_SIZE < content_len
        {
            let size = le32(img3_data, rel + 4) as usize;
            if le32(img3_data, rel) == IMG3_DATA_MAGIC {
                data_chunk_size = size;
            }
            if size == 0 {
                break;
            }
            rel += size;
        }
    }

    let mut ivkey = vec![0u8; 16 + 32];
    let mut has_kbag = kbag_length >= 8 && kbag_offset + kbag_length <= img3_data.len();
    let (mut key_modifier, mut key_bits) = (0u32, 0u32);
    if has_kbag {
        key_modifier = le32(img3_data, kbag_offset);
        key_bits = le32(img3_data, kbag_offset + 4);
        if key_modifier == 1 {
            let amt = (16 + key_bits / 8) as usize;
            let start = kbag_offset + 8;
            if start + amt <= img3_data.len() {
                ivkey[..amt].copy_from_slice(&img3_data[start..start + amt]);
                aes::aes_decrypt(
                    &mut ivkey[..amt],
                    AesKeyType::Gid,
                    None,
                    AesKeyLen::Aes128,
                    None,
                );
            }
        }
    }
    let _ = (&mut key_modifier, &mut key_bits, &mut has_kbag);
    let iv = ivkey[..16].to_vec();
    let key = ivkey[16..48].to_vec();

    let new_padded = ((new_data.len() + 3) / 4) * 4;
    let old_data_size = le32(img3_data, 8) as usize;
    let new_data_size = old_data_size - data_chunk_size + new_padded + IMG3_HEADER_SIZE;
    let new_size = ((new_data_size + IMG3_ROOT_HEADER_SIZE + 0x3f) / 0x40) * 0x40;

    let mut out = vec![0u8; new_size];
    out[..IMG3_ROOT_HEADER_SIZE].copy_from_slice(&img3_data[..IMG3_ROOT_HEADER_SIZE]);
    put_le32(&mut out, 8, new_data_size as u32);
    put_le32(&mut out, 4, new_size as u32);

    let mut cursor = IMG3_ROOT_HEADER_SIZE;
    let mut rel = IMG3_ROOT_HEADER_SIZE;
    while rel + IMG3_ROOT_HEADER_SIZE <= img3_data.len()
        && rel - IMG3_ROOT_HEADER_SIZE < content_len
    {
        let magic = le32(img3_data, rel);
        let size = le32(img3_data, rel + 4) as usize;
        if size == 0 || rel + size > img3_data.len() {
            break;
        }
        if magic == IMG3_DATA_MAGIC {
            out[cursor..cursor + IMG3_HEADER_SIZE]
                .copy_from_slice(&img3_data[rel..rel + IMG3_HEADER_SIZE]);
            put_le32(&mut out, cursor + 8, new_data.len() as u32);
            put_le32(&mut out, cursor + 4, (IMG3_HEADER_SIZE + new_padded) as u32);
            let payload_start = cursor + IMG3_HEADER_SIZE;
            if payload_start + new_data.len() <= out.len() {
                out[payload_start..payload_start + new_data.len()].copy_from_slice(new_data);
            }
            if has_kbag && new_data.len() >= 16 {
                let n = (new_data.len() / 16) * 16;
                if payload_start + n <= out.len() {
                    aes::aes_encrypt(
                        &mut out[payload_start..payload_start + n],
                        AesKeyType::Custom,
                        Some(&key),
                        AesKeyLen::Aes256,
                        Some(&iv),
                    );
                }
            }
            cursor += IMG3_HEADER_SIZE + new_padded;
        } else {
            if magic == IMG3_SHSH_MAGIC {
                let shsh_off = cursor - IMG3_ROOT_HEADER_SIZE;
                put_le32(&mut out, 0xc, shsh_off as u32);
            }
            if cursor + size <= out.len() {
                out[cursor..cursor + size].copy_from_slice(&img3_data[rel..rel + size]);
            }
            cursor += size;
        }
        rel += size;
    }
    out
}

pub fn images_change_type(img3_data: &mut [u8], type_: u32) {
    if img3_data.len() >= 0x14 {
        put_le32(img3_data, 0x10, type_);
    }
}

pub fn images_install(new_data: &[u8], new_fourcc: u32, replace_fourcc: u32) {
    struct Entry {
        type_: u32,
        data: Vec<u8>,
    }
    let Some(dev) = images_device() else {
        return;
    };
    dev.lock().unwrap().prepare();
    let images = images_list_vec();
    let mut list: Vec<Entry> = Vec::new();
    let mut to_replace: Option<usize> = None;
    let mut is_upgrade = false;
    let is_replace = replace_fourcc != new_fourcc;
    for cur in &images {
        util::buffer_printf(&format!(
            "Reading: {} ({} bytes)\r\n",
            crate::fourcc_display(cur.type_),
            cur.padded
        ));
        let mut data = vec![0u8; cur.padded as usize];
        mtd_read(&dev, cur.offset as u64, &mut data);
        if is_replace && cur.type_ == replace_fourcc {
            is_upgrade = true;
        } else if cur.type_ == new_fourcc {
            to_replace = Some(list.len());
        }
        list.push(Entry {
            type_: cur.type_,
            data,
        });
    }
    dev.lock().unwrap().finish();

    if !is_upgrade {
        util::buffer_printf(&format!(
            "Performing installation... ({} bytes)\r\n",
            new_data.len()
        ));
        let Some(tidx) = to_replace else {
            util::buffer_printf("images: No image to replace.\n");
            return;
        };
        let old_original = list[tidx].data.clone();
        let injected = images_inject_img3(&old_original, new_data);
        let mut ibox_data = old_original;
        images_change_type(&mut ibox_data, replace_fourcc);
        list.insert(
            tidx + 1,
            Entry {
                type_: replace_fourcc,
                data: ibox_data,
            },
        );
        list[tidx].data = injected;
    } else {
        util::buffer_printf(&format!(
            "Performing upgrade... ({} bytes)\r\n",
            new_data.len()
        ));
        let Some(tidx) = to_replace else {
            util::buffer_printf("images: No image to upgrade.\n");
            return;
        };
        list[tidx].data = images_inject_img3(&list[tidx].data, new_data);
    }

    let mut total_bytes = 0usize;
    let mut new_padded_len = 0usize;
    for e in &list {
        if e.data.len() >= 12 {
            let size = le32(&e.data, 4) as usize;
            total_bytes += size;
            if e.type_ == new_fourcc {
                new_padded_len = size;
            }
        }
    }
    util::buffer_printf(&format!("Total size to be written {}\r\n", total_bytes));
    let start = state().lock().unwrap().images_start;
    if start as usize + total_bytes >= 0xfc000 {
        util::buffer_printf(&format!(
            "**ABORTED** Writing total image size: 0x{:x}, new ibot size: 0x{:x} at 0x{:x} would overflow NOR!\r\n",
            total_bytes, new_padded_len, start
        ));
        images_rewind();
        images_release();
        images_setup();
        return;
    }
    util::buffer_printf("Flashing...\r\n");
    images_rewind();
    for e in &list {
        let size = if e.data.len() >= 12 {
            le32(&e.data, 4) as usize
        } else {
            e.data.len()
        };
        util::buffer_printf(&format!(
            "Flashing: {} ({:x}, {} bytes)\r\n",
            crate::fourcc_display(e.type_),
            e.data.as_ptr() as usize,
            size
        ));
        images_append(&e.data[..size.min(e.data.len())]);
    }
    let max_offset = state().lock().unwrap().max_offset;
    util::buffer_printf(&format!(
        "Flashing Complete, Free space after flashing {}\r\n",
        0xfc000u32.saturating_sub(max_offset)
    ));
    images_release();
    images_setup();
}

pub fn images_uninstall(uninstall_fourcc: u32, unreplace: u32) {
    struct Entry {
        type_: u32,
        data: Vec<u8>,
    }
    let Some(dev) = images_device() else {
        return;
    };
    dev.lock().unwrap().prepare();
    let images = images_list_vec();
    let mut list: Vec<Entry> = Vec::new();
    let mut old_image: Option<usize> = None;
    for cur in &images {
        if cur.type_ != uninstall_fourcc {
            util::buffer_printf(&format!(
                "Reading: {} ({} bytes)\r\n",
                crate::fourcc_display(cur.type_),
                cur.padded
            ));
            let mut data = vec![0u8; cur.padded as usize];
            mtd_read(&dev, cur.offset as u64, &mut data);
            if uninstall_fourcc != unreplace && cur.type_ == unreplace {
                old_image = Some(list.len());
            }
            list.push(Entry {
                type_: cur.type_,
                data,
            });
        } else {
            util::buffer_printf(&format!(
                "Skipping: {} ({} bytes)\r\n",
                crate::fourcc_display(cur.type_),
                cur.padded
            ));
        }
    }
    dev.lock().unwrap().finish();

    if uninstall_fourcc != unreplace && old_image.is_none() {
        util::buffer_printf("No openiBoot installation was found.\n");
        return;
    }
    if let Some(oi) = old_image {
        list[oi].type_ = uninstall_fourcc;
        images_change_type(&mut list[oi].data, uninstall_fourcc);
    }
    images_rewind();
    for e in &list {
        let size = if e.data.len() >= 12 {
            le32(&e.data, 4) as usize
        } else {
            e.data.len()
        };
        util::buffer_printf(&format!(
            "Flashing: {} ({:x}, {} bytes)\r\n",
            crate::fourcc_display(e.type_),
            e.data.as_ptr() as usize,
            size
        ));
        images_append(&e.data[..size.min(e.data.len())]);
    }
    util::buffer_printf("Images uninstalled.\r\n");
    images_release();
    images_setup();
    util::buffer_printf("Uninstall complete.\r\n");
}

pub fn images_verify(image: &Image) -> i32 {
    if !image.hash_match {
        // Continue: retVal bit 2 set, still checks data.
    }
    let Some(dev) = images_device() else {
        return 1;
    };
    let mut ret_val = 0i32;
    dev.lock().unwrap().prepare();
    if !image.hash_match {
        ret_val |= 1 << 2;
    }
    let mut data = vec![0u8; image.padded as usize];
    let _ = mtd_read(
        &dev,
        (image.offset as usize + IMG2_HEADER_SIZE) as u64,
        &mut data,
    );
    let hash = calculate_data_hash(&data);
    if hash[..] != image.data_hash[..] {
        ret_val |= 1 << 3;
    }
    dev.lock().unwrap().finish();
    ret_val
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
fn running_openiboot_image() -> Option<&'static [u8]> {
    extern "C" {
        static _start: u8;
        static OpenIBootEnd: u8;
    }
    unsafe {
        let start = core::ptr::addr_of!(_start) as usize;
        let end = core::ptr::addr_of!(OpenIBootEnd) as usize;
        if end >= start {
            Some(core::slice::from_raw_parts(
                start as *const u8,
                end - start,
            ))
        } else {
            None
        }
    }
}

#[cfg(not(all(target_arch = "arm", target_os = "none")))]
fn running_openiboot_image() -> Option<&'static [u8]> {
    None
}

fn cmd_install(argv: &[String]) -> u32 {
    if (argv.len() > 2 && argv.len() < 4) || argv.len() > 4 {
        util::buffer_printf(&format!("Usage: {} <address> <len>\n", argv[0]));
        return EINVAL;
    }
    if argv.len() == 4 {
        let offset = util::parse_number(&argv[1]) as usize;
        let len = util::parse_number(&argv[2]) as usize;
        util::buffer_printf(&format!("Installing OIB from 0x{:08x}:{}.\n", offset, len));
        let data = unsafe { core::slice::from_raw_parts(offset as *const u8, len) };
        images_install(data, crate::fourcc(b"ibot"), crate::fourcc(b"ibox"));
    } else {
        util::buffer_printf("Starting Install/Upgrade...\r\n");
        if let Some(image) = running_openiboot_image() {
            images_install(image, crate::fourcc(b"ibot"), crate::fourcc(b"ibox"));
        } else {
            // Host builds have no loaded bare-metal image range.
            util::buffer_printf("install: no image address supplied for running binary.\r\n");
        }
    }
    SUCCESS
}

fn cmd_uninstall(_argv: &[String]) -> u32 {
    images_uninstall(crate::fourcc(b"ibot"), crate::fourcc(b"ibox"));
    SUCCESS
}

fn cmd_images_list(_argv: &[String]) -> u32 {
    images_list();
    SUCCESS
}

fn cmd_images_read(argv: &[String]) -> u32 {
    if argv.len() < 3 {
        util::buffer_printf(&format!("Usage: {} <type> <address>\r\n", argv[0]));
        return EINVAL;
    }
    let Some(image) = images_get(crate::fourcc_str(&argv[1])) else {
        return ENOENT;
    };
    let Some(data) = images_read(&image) else {
        return EIO;
    };
    let address = util::parse_number(&argv[2]) as usize;
    unsafe {
        core::ptr::copy_nonoverlapping(data.as_ptr(), address as *mut u8, data.len());
    }
    util::buffer_printf(&format!(
        "Read {} of {} to 0x{:x} - 0x{:x}\r\n",
        data.len(),
        argv[1],
        address,
        address + data.len()
    ));
    SUCCESS
}

fn cmd_images_install(argv: &[String]) -> u32 {
    if argv.len() < 4 {
        util::buffer_printf(&format!("Usage: {} <tag> <address> <len>\r\n", argv[0]));
        return EINVAL;
    }
    let tag = crate::fourcc_str(&argv[1]);
    let address = util::parse_number(&argv[2]) as usize;
    let len = util::parse_number(&argv[3]) as usize;
    util::buffer_printf(&format!(
        "Installing image {} to 0x{:08x}:{}.\n",
        argv[1], address, len
    ));
    let data = unsafe { core::slice::from_raw_parts(address as *const u8, len) };
    images_install(data, tag, tag);
    util::buffer_printf("Done.\r\n");
    SUCCESS
}

fn cmd_images_uninstall(argv: &[String]) -> u32 {
    if argv.len() < 4 {
        util::buffer_printf(&format!("Usage: {} <tag>\r\n", argv[0]));
        return EINVAL;
    }
    let tag = crate::fourcc_str(&argv[1]);
    util::buffer_printf(&format!("Uninstalling image {}.\n", argv[1]));
    images_uninstall(tag, tag);
    util::buffer_printf("Done.\r\n");
    SUCCESS
}

pub fn register_commands() {
    let mut cmds = Vec::new();
    // Both commands are compiled out on CONFIG_A4.
    if crate::platforms::active_platform() != crate::platforms::Platform::A4 {
        cmds.push(OpibCommand {
            name: "install",
            description: "install openiboot onto the device",
            routine: cmd_install,
        });
        cmds.push(OpibCommand {
            name: "uninstall",
            description: "uninstall openiboot from the device",
            routine: cmd_uninstall,
        });
    }
    cmds.extend([
        OpibCommand {
            name: "images_list",
            description: "list the images available on NOR",
            routine: cmd_images_list,
        },
        OpibCommand {
            name: "images_read",
            description: "read an image on NOR",
            routine: cmd_images_read,
        },
        OpibCommand {
            name: "images_install",
            description: "install a boot image",
            routine: cmd_images_install,
        },
        OpibCommand {
            name: "images_uninstall",
            description: "uninstall a boot image",
            routine: cmd_images_uninstall,
        },
    ]);
    crate::commands::register_commands(&cmds);
    let _ = commands::command_list();
}
