//! Safe port of xpwn's `nor_files.c`: format dispatch, nested opening,
//! duplication and certificate replacement helpers.

use crate::tools::abstractfile::AbstractFile;
use crate::tools::ibootim::{
    create_abstract_file_from_ibootim, duplicate_ibootim_file, IBOOTIM_SIG_UINT,
};
use crate::tools::img2::{
    create_abstract_file_from_img2, duplicate_img2_file, IMG2_SIGNATURE,
};
use crate::tools::img3::{
    create_abstract_file_from_img3, duplicate_img3_file, replace_certificate_img3, IMG3_SIGNATURE,
};
use crate::tools::img8900::{
    create_abstract_file_from_8900, duplicate_8900_file, replace_certificate_8900, SIGNATURE_8900,
};
use crate::tools::lzssfile::{
    create_abstract_file_from_comp, duplicate_comp_file, COMP_SIGNATURE,
};

fn read_signatures(file: &mut dyn AbstractFile) -> (u32, u32) {
    file.seek(0);
    let mut sig = [0u8; 4];
    let _ = file.read(&mut sig);
    file.seek(0);
    (
        u32::from_be_bytes(sig),
        u32::from_le_bytes(sig),
    )
}

/// `openAbstractFile`: recursively unwrap containers until the payload is not
/// itself another recognized container.
pub fn open_abstract_file(mut file: Box<dyn AbstractFile>) -> Option<Box<dyn AbstractFile>> {
    let (signature_be, signature_le) = read_signatures(&mut *file);
    if signature_be == SIGNATURE_8900 {
        let next = create_abstract_file_from_8900(file)?;
        open_abstract_file(next)
    } else if signature_le == IMG2_SIGNATURE {
        let next = create_abstract_file_from_img2(file)?;
        open_abstract_file(next)
    } else if signature_le == IMG3_SIGNATURE {
        let next = create_abstract_file_from_img3(file)?;
        open_abstract_file(next)
    } else if signature_be == COMP_SIGNATURE {
        let next = create_abstract_file_from_comp(file)?;
        open_abstract_file(next)
    } else if signature_be == IBOOTIM_SIG_UINT {
        let next = create_abstract_file_from_ibootim(file)?;
        open_abstract_file(next)
    } else {
        Some(file)
    }
}

/// `openAbstractFile3`.
pub fn open_abstract_file3(
    mut file: Box<dyn AbstractFile>,
    key: Option<&[u32]>,
    iv: Option<&[u32]>,
    layers: i32,
) -> Option<Box<dyn AbstractFile>> {
    let (signature_be, signature_le) = read_signatures(&mut *file);

    let mut cur_key = key;
    let mut cur_iv = iv;
    let cur: Box<dyn AbstractFile>;

    if signature_be == SIGNATURE_8900 {
        cur = create_abstract_file_from_8900(file)?;
    } else if signature_le == IMG2_SIGNATURE {
        cur = create_abstract_file_from_img2(file)?;
    } else if signature_le == IMG3_SIGNATURE {
        let mut img3 = create_abstract_file_from_img3(file)?;
        if let (Some(k), Some(v)) = (cur_key, cur_iv) {
            let _ = img3.set_key(k, v);
        }
        cur = img3;
        cur_key = None;
        cur_iv = None;
    } else if signature_be == COMP_SIGNATURE {
        cur = create_abstract_file_from_comp(file)?;
        cur_key = None;
        cur_iv = None;
    } else if signature_be == IBOOTIM_SIG_UINT {
        cur = create_abstract_file_from_ibootim(file)?;
        cur_key = None;
        cur_iv = None;
    } else {
        return Some(file);
    }

    if layers != 0 {
        open_abstract_file3(cur, cur_key, cur_iv, layers.saturating_sub(1))
    } else {
        Some(cur)
    }
}

/// `openAbstractFile2`.
pub fn open_abstract_file2(
    file: Box<dyn AbstractFile>,
    key: Option<&[u32]>,
    iv: Option<&[u32]>,
) -> Option<Box<dyn AbstractFile>> {
    open_abstract_file3(file, key, iv, -1)
}

/// `duplicateAbstractFile`: rebuild the same nested container stack around
/// `backing` and return the innermost duplicate to write into.
pub fn duplicate_abstract_file(
    mut file: Box<dyn AbstractFile>,
    backing: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    let (signature_be, signature_le) = read_signatures(&mut *file);

    if signature_be == SIGNATURE_8900 {
        let mut orig = create_abstract_file_from_8900(file)?;
        let new_file = duplicate_8900_file(&mut *orig, backing)?;
        duplicate_abstract_file(orig, new_file)
    } else if signature_le == IMG2_SIGNATURE {
        let mut orig = create_abstract_file_from_img2(file)?;
        let new_file = duplicate_img2_file(&mut *orig, backing)?;
        duplicate_abstract_file(orig, new_file)
    } else if signature_le == IMG3_SIGNATURE {
        let mut orig = create_abstract_file_from_img3(file)?;
        let new_file = duplicate_img3_file(&mut *orig, backing)?;
        duplicate_abstract_file(orig, new_file)
    } else if signature_be == COMP_SIGNATURE {
        let mut orig = create_abstract_file_from_comp(file)?;
        let new_file = duplicate_comp_file(&mut *orig, backing)?;
        duplicate_abstract_file(orig, new_file)
    } else if signature_be == IBOOTIM_SIG_UINT {
        let mut orig = create_abstract_file_from_ibootim(file)?;
        let new_file = duplicate_ibootim_file(&mut *orig, backing)?;
        duplicate_abstract_file(orig, new_file)
    } else {
        file.close();
        Some(backing)
    }
}

/// `duplicateAbstractFile2`.
pub fn duplicate_abstract_file2(
    mut file: Box<dyn AbstractFile>,
    backing: Box<dyn AbstractFile>,
    key: Option<&[u32]>,
    iv: Option<&[u32]>,
    mut certificate: Option<Box<dyn AbstractFile>>,
) -> Option<Box<dyn AbstractFile>> {
    let (signature_be, signature_le) = read_signatures(&mut *file);

    if signature_be == SIGNATURE_8900 {
        let mut orig = create_abstract_file_from_8900(file)?;
        let mut new_file = duplicate_8900_file(&mut *orig, backing)?;
        if let Some(cert) = certificate.as_mut() {
            let _ = replace_certificate_8900(&mut *new_file, &mut **cert);
        }
        duplicate_abstract_file(orig, new_file)
    } else if signature_le == IMG2_SIGNATURE {
        let mut orig = create_abstract_file_from_img2(file)?;
        let new_file = duplicate_img2_file(&mut *orig, backing)?;
        duplicate_abstract_file(orig, new_file)
    } else if signature_le == IMG3_SIGNATURE {
        let mut img3 = create_abstract_file_from_img3(file)?;
        if let Some(k) = key {
            let _ = img3.set_key(k, iv.unwrap_or(&[]));
        }

        let mut new_file = duplicate_img3_file(&mut *img3, backing)?;
        if let Some(k) = key {
            let _ = new_file.set_key(k, iv.unwrap_or(&[]));
        }

        if let Some(cert) = certificate.as_mut() {
            let _ = replace_certificate_img3(&mut *new_file, &mut **cert);
        }
        duplicate_abstract_file(img3, new_file)
    } else if signature_be == COMP_SIGNATURE {
        let mut orig = create_abstract_file_from_comp(file)?;
        let new_file = duplicate_comp_file(&mut *orig, backing)?;
        duplicate_abstract_file(orig, new_file)
    } else if signature_be == IBOOTIM_SIG_UINT {
        let mut orig = create_abstract_file_from_ibootim(file)?;
        let new_file = duplicate_ibootim_file(&mut *orig, backing)?;
        duplicate_abstract_file(orig, new_file)
    } else {
        file.close();
        Some(backing)
    }
}

/// `replaceCertificateAbstractFile`.
pub fn replace_certificate_abstract_file(
    mut file: Box<dyn AbstractFile>,
    certificate: &mut dyn AbstractFile,
) -> Option<Box<dyn AbstractFile>> {
    let (signature_be, signature_le) = read_signatures(&mut *file);
    if signature_be == SIGNATURE_8900 {
        let mut f = create_abstract_file_from_8900(file)?;
        let _ = replace_certificate_8900(&mut *f, certificate);
        f.close();
        Some(f)
    } else if signature_le == IMG3_SIGNATURE {
        let mut f = create_abstract_file_from_img3(file)?;
        let _ = replace_certificate_img3(&mut *f, certificate);
        f.close();
        Some(f)
    } else {
        Some(file)
    }
}

// C-style compatibility spellings.
pub fn openAbstractFile(file: Box<dyn AbstractFile>) -> Option<Box<dyn AbstractFile>> {
    open_abstract_file(file)
}

pub fn openAbstractFile3(
    file: Box<dyn AbstractFile>,
    key: Option<&[u32]>,
    iv: Option<&[u32]>,
    layers: i32,
) -> Option<Box<dyn AbstractFile>> {
    open_abstract_file3(file, key, iv, layers)
}

pub fn openAbstractFile2(
    file: Box<dyn AbstractFile>,
    key: Option<&[u32]>,
    iv: Option<&[u32]>,
) -> Option<Box<dyn AbstractFile>> {
    open_abstract_file2(file, key, iv)
}

pub fn duplicateAbstractFile(
    file: Box<dyn AbstractFile>,
    backing: Box<dyn AbstractFile>,
) -> Option<Box<dyn AbstractFile>> {
    duplicate_abstract_file(file, backing)
}

pub fn duplicateAbstractFile2(
    file: Box<dyn AbstractFile>,
    backing: Box<dyn AbstractFile>,
    key: Option<&[u32]>,
    iv: Option<&[u32]>,
    certificate: Option<Box<dyn AbstractFile>>,
) -> Option<Box<dyn AbstractFile>> {
    duplicate_abstract_file2(file, backing, key, iv, certificate)
}

pub fn replaceCertificateAbstractFile(
    file: Box<dyn AbstractFile>,
    certificate: &mut dyn AbstractFile,
) -> Option<Box<dyn AbstractFile>> {
    replace_certificate_abstract_file(file, certificate)
}
