//! Safe host-side implementation of xpwn's `AbstractFile` abstraction.
//!
//! The original C code uses a vtable-like struct with function pointers and
//! nested file objects (for example an Img2 inside a Comp inside an 8900).
//! This module keeps the same layering with a trait and boxed trait objects,
//! while making all reads and writes bounds checked.

use std::any::Any;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbstractFileType {
    File,
    Apples8900,
    Img2,
    Img3,
    Lzss,
    IBootIM,
    Mem,
    MemFile,
    Dummy,
}

/// Common interface implemented by all wrapped/memory/file types.
pub trait AbstractFile {
    fn read(&mut self, data: &mut [u8]) -> usize;
    fn write(&mut self, data: &[u8]) -> usize;
    /// Seek to an absolute offset. Returns 0 on success, -1 on error.
    fn seek(&mut self, offset: i64) -> i32;
    fn tell(&mut self) -> i64;
    fn get_length(&mut self) -> i64;
    fn close(&mut self);
    fn file_type(&self) -> AbstractFileType;

    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;

    /// `AbstractFile2::setKey` equivalent (only Img3 implements this).
    fn set_key(&mut self, _key: &[u32], _iv: &[u32]) -> bool {
        false
    }

    /// Replace an embedded certificate (8900 / Img3).
    fn replace_certificate(&mut self, _certificate: &mut dyn AbstractFile) -> bool {
        false
    }

    /// Enable the 8900 exploit footer variant.
    fn exploit(&mut self) {}
}

/// A plain file-backed AbstractFile (`createAbstractFileFromFile`).
pub struct FileWrapper {
    file: File,
}

impl FileWrapper {
    pub fn open_read(path: &str) -> std::io::Result<Self> {
        Ok(FileWrapper {
            file: File::open(path)?,
        })
    }

    pub fn create_write(path: &str) -> std::io::Result<Self> {
        Ok(FileWrapper {
            file: File::create(path)?,
        })
    }

    pub fn from_file(file: File) -> Self {
        FileWrapper { file }
    }
}

impl AbstractFile for FileWrapper {
    fn read(&mut self, data: &mut [u8]) -> usize {
        let mut total = 0usize;
        while total < data.len() {
            match self.file.read(&mut data[total..]) {
                Ok(0) => break,
                Ok(n) => total += n,
                Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        total
    }

    fn write(&mut self, data: &[u8]) -> usize {
        match self.file.write_all(data) {
            Ok(()) => data.len(),
            Err(_) => 0,
        }
    }

    fn seek(&mut self, offset: i64) -> i32 {
        if offset < 0 {
            return -1;
        }
        match self.file.seek(SeekFrom::Start(offset as u64)) {
            Ok(_) => 0,
            Err(_) => -1,
        }
    }

    fn tell(&mut self) -> i64 {
        match self.file.stream_position() {
            Ok(p) => p as i64,
            Err(_) => 0,
        }
    }

    fn get_length(&mut self) -> i64 {
        match self.file.metadata() {
            Ok(m) => m.len() as i64,
            Err(_) => 0,
        }
    }

    fn close(&mut self) {
        let _ = self.file.flush();
    }

    fn file_type(&self) -> AbstractFileType {
        AbstractFileType::File
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// In-memory file (`createAbstractFileFromMemoryFile` semantics, with a
/// straightforward owned Vec). Reads clamp to the available bytes and writes
/// past the end zero-fill and grow the buffer.
pub struct MemoryFile {
    data: Vec<u8>,
    offset: usize,
}

impl MemoryFile {
    pub fn new(data: Vec<u8>) -> Self {
        MemoryFile { data, offset: 0 }
    }

    pub fn empty() -> Self {
        MemoryFile {
            data: Vec::new(),
            offset: 0,
        }
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn into_data(self) -> Vec<u8> {
        self.data
    }
}

impl AbstractFile for MemoryFile {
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
            Some(v) => v,
            None => return 0,
        };
        if end > self.data.len() {
            self.data.resize(end, 0);
        }
        self.data[self.offset..end].copy_from_slice(data);
        self.offset = end;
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
        self.data.len() as i64
    }

    fn close(&mut self) {}

    fn file_type(&self) -> AbstractFileType {
        AbstractFileType::MemFile
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// A dummy file that discards writes and reads nothing.
pub struct DummyFile {
    offset: i64,
}

impl DummyFile {
    pub fn new() -> Self {
        DummyFile { offset: 0 }
    }
}

impl AbstractFile for DummyFile {
    fn read(&mut self, _data: &mut [u8]) -> usize {
        0
    }
    fn write(&mut self, data: &[u8]) -> usize {
        self.offset = self.offset.saturating_add(data.len() as i64);
        data.len()
    }
    fn seek(&mut self, offset: i64) -> i32 {
        self.offset = offset;
        0
    }
    fn tell(&mut self) -> i64 {
        self.offset
    }
    fn get_length(&mut self) -> i64 {
        self.offset
    }
    fn close(&mut self) {}
    fn file_type(&self) -> AbstractFileType {
        AbstractFileType::Dummy
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Attempt to read exactly `buf.len()` bytes. The stream position is left
/// wherever the reads ended up.
pub fn read_exact(file: &mut dyn AbstractFile, buf: &mut [u8]) -> bool {
    file.read(buf) == buf.len()
}

/// Read exactly `len` bytes at `offset` without requiring any particular
/// previous position.
pub fn read_at(file: &mut dyn AbstractFile, offset: i64, len: usize) -> Option<Vec<u8>> {
    if file.seek(offset) != 0 {
        return None;
    }
    let mut out = vec![0u8; len];
    if !read_exact(file, &mut out) {
        return None;
    }
    Some(out)
}

/// Write bytes at `offset`.
pub fn write_at(file: &mut dyn AbstractFile, offset: i64, data: &[u8]) -> bool {
    if file.seek(offset) != 0 {
        return false;
    }
    file.write(data) == data.len()
}
