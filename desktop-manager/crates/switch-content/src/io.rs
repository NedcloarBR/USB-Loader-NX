use std::fs::File;
use std::path::Path;
use std::sync::Arc;

use crate::error::{Error, Result};

/// Positioned reads: every container below is a window into the bytes of the one above it.
pub trait ReadAt: Send + Sync {
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<()>;
    fn len(&self) -> u64;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn read_vec(&self, offset: u64, size: usize) -> Result<Vec<u8>> {
        let mut buf = vec![0; size];
        self.read_exact_at(offset, &mut buf)?;
        Ok(buf)
    }
}

pub type Source = Arc<dyn ReadAt>;

pub struct FileSource {
    file: File,
    len: u64,
}

impl FileSource {
    pub fn open(path: &Path) -> Result<Source> {
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        Ok(Arc::new(Self { file, len }))
    }
}

impl ReadAt for FileSource {
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        if offset
            .checked_add(buf.len() as u64)
            .is_none_or(|end| end > self.len)
        {
            return Err(Error::OutOfBounds);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileExt;
            self.file.read_exact_at(buf, offset)?;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileExt;
            let mut done = 0;
            while done < buf.len() {
                let read = self
                    .file
                    .seek_read(&mut buf[done..], offset + done as u64)?;
                if read == 0 {
                    return Err(Error::OutOfBounds);
                }
                done += read;
            }
        }
        Ok(())
    }

    fn len(&self) -> u64 {
        self.len
    }
}

/// A part of another source.
pub struct Slice {
    base: Source,
    offset: u64,
    len: u64,
}

impl Slice {
    pub fn of(base: Source, offset: u64, len: u64) -> Result<Source> {
        if offset.checked_add(len).is_none_or(|end| end > base.len()) {
            return Err(Error::OutOfBounds);
        }
        Ok(Arc::new(Self { base, offset, len }))
    }
}

impl ReadAt for Slice {
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        if offset
            .checked_add(buf.len() as u64)
            .is_none_or(|end| end > self.len)
        {
            return Err(Error::OutOfBounds);
        }
        self.base.read_exact_at(self.offset + offset, buf)
    }

    fn len(&self) -> u64 {
        self.len
    }
}

pub struct Memory(pub Vec<u8>);

impl ReadAt for Memory {
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        let start = usize::try_from(offset).map_err(|_| Error::OutOfBounds)?;
        let end = start.checked_add(buf.len()).ok_or(Error::OutOfBounds)?;
        buf.copy_from_slice(self.0.get(start..end).ok_or(Error::OutOfBounds)?);
        Ok(())
    }

    fn len(&self) -> u64 {
        self.0.len() as u64
    }
}

pub fn u16_at(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([data[offset], data[offset + 1]])
}

pub fn u32_at(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().expect("4 bytes"))
}

pub fn u64_at(data: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(data[offset..offset + 8].try_into().expect("8 bytes"))
}

/// A NUL-terminated string inside a fixed field.
pub fn c_str(data: &[u8]) -> String {
    let end = data.iter().position(|&b| b == 0).unwrap_or(data.len());
    String::from_utf8_lossy(&data[..end]).into_owned()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
