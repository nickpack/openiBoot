//! Host-side tools ported from the original C utilities.

pub mod abstractfile;
pub mod bin2c;
pub mod ibootim;
pub mod img2;
pub mod img3;
pub mod img8900;
pub mod lzss;
pub mod lzssfile;
pub mod mk8900image;
pub mod nor_files;
pub mod oif;
pub mod pcf;
pub mod sha1;

pub use abstractfile::{
    AbstractFile, AbstractFileType, DummyFile, FileWrapper, MemoryFile, read_at, read_exact,
    write_at,
};
pub use mk8900image::{createImage, create_image, create_image_from_elf};
pub use nor_files::{
    duplicateAbstractFile, duplicateAbstractFile2, duplicate_abstract_file,
    duplicate_abstract_file2, openAbstractFile, openAbstractFile2, openAbstractFile3,
    open_abstract_file, open_abstract_file2, open_abstract_file3,
    replaceCertificateAbstractFile, replace_certificate_abstract_file,
};
