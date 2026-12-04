//! NCZ, the NCAs of an NSZ or XCZ: the NCA header as it was (0x4000 bytes), a list of sections with the keys to
//! encrypt them again, then the rest of the NCA decrypted and compressed with zstd. In block mode the body is cut in
//! blocks that can be read on their own (what the console reads); in solid mode it is one stream.

use std::io::Read;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::io::{ReadAt, u64_at};

pub const HEADER_SIZE: u64 = 0x4000;
const SECTION_SIZE: u64 = 0x40;
/// nsz lists each piece of an update's patched (BKTR) section as a section of its own: an update can have hundreds.
const MAX_SECTIONS: u64 = 0x10000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NczMode {
    Block,
    Solid,
}

pub struct Layout {
    /// Size of the decompressed body: the NCA without its first 0x4000 bytes.
    pub body_size: u64,
    /// Where the block header (block mode) or the zstd stream (solid mode) starts.
    pub data_offset: u64,
    pub mode: NczMode,
}

pub fn layout(source: &dyn ReadAt) -> Result<Layout> {
    let head = source.read_vec(HEADER_SIZE, 0x10)?;
    if &head[..8] != b"NCZSECTN" {
        return Err(Error::Invalid("NCZ"));
    }
    let count = u64_at(&head, 8);
    if count == 0 || count > MAX_SECTIONS {
        return Err(Error::Invalid("NCZ"));
    }
    let sections = source.read_vec(HEADER_SIZE + 0x10, (count * SECTION_SIZE) as usize)?;
    let end = sections
        .as_chunks::<{ SECTION_SIZE as usize }>()
        .0
        .iter()
        .map(|s| u64_at(s, 0).saturating_add(u64_at(s, 8)))
        .max()
        .unwrap_or(HEADER_SIZE);
    let data_offset = HEADER_SIZE + 0x10 + count * SECTION_SIZE;
    let magic = source.read_vec(data_offset, 8)?;
    let mode = if magic == b"NCZBLOCK" {
        NczMode::Block
    } else {
        NczMode::Solid
    };
    Ok(Layout {
        body_size: end.saturating_sub(HEADER_SIZE),
        data_offset,
        mode,
    })
}

pub fn mode(source: &dyn ReadAt) -> Result<NczMode> {
    Ok(layout(source)?.mode)
}

/// The decrypted NCA body (from NCA offset 0x4000), for the small NCAs the scan opens (meta and control).
pub fn decompress(source: &dyn ReadAt, max_size: u64) -> Result<Vec<u8>> {
    let layout = layout(source)?;
    match layout.mode {
        NczMode::Block => decompress_blocks(source, layout.data_offset, max_size),
        NczMode::Solid => {
            if layout.body_size > max_size {
                return Err(Error::Unsupported("NCZ larger than the scan reads"));
            }
            let reader = SourceReader {
                source,
                position: layout.data_offset,
            };
            let mut body = Vec::with_capacity(layout.body_size as usize);
            zstd::stream::read::Decoder::new(reader)
                .map_err(|e| Error::Zstd(e.to_string()))?
                .take(layout.body_size)
                .read_to_end(&mut body)
                .map_err(|e| Error::Zstd(e.to_string()))?;
            Ok(body)
        }
    }
}

fn decompress_blocks(source: &dyn ReadAt, offset: u64, max_size: u64) -> Result<Vec<u8>> {
    let header = source.read_vec(offset, 0x18)?;
    let exponent = header[11];
    let count = u32::from_le_bytes(header[12..16].try_into().expect("4 bytes")) as u64;
    let body_size = u64_at(&header, 16);
    if !(14..=32).contains(&exponent) || body_size > max_size {
        return Err(Error::Unsupported("NCZ larger than the scan reads"));
    }
    let block_size = 1u64 << exponent;
    if count != body_size.div_ceil(block_size) {
        return Err(Error::Invalid("NCZ block table"));
    }
    let sizes = source.read_vec(offset + 0x18, (count * 4) as usize)?;
    let mut position = offset + 0x18 + count * 4;
    let mut body = Vec::with_capacity(body_size as usize);
    for (block, stored) in sizes.as_chunks::<4>().0.iter().enumerate() {
        let stored = u32::from_le_bytes(*stored) as u64;
        let length = block_size.min(body_size - block as u64 * block_size);
        let data = source.read_vec(position, stored as usize)?;
        if stored == length {
            body.extend(data);
        } else {
            body.extend(
                zstd::bulk::decompress(&data, length as usize)
                    .map_err(|e| Error::Zstd(e.to_string()))?,
            );
        }
        position += stored;
    }
    Ok(body)
}

/// A source read in order, as a zstd stream wants it.
pub struct SourceReader<'a> {
    source: &'a dyn ReadAt,
    position: u64,
}

impl<'a> SourceReader<'a> {
    pub fn new(source: &'a dyn ReadAt, position: u64) -> Self {
        Self { source, position }
    }
}

impl Read for SourceReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.source.len().saturating_sub(self.position);
        let size = (buf.len() as u64).min(left).min(1 << 20) as usize;
        if size == 0 {
            return Ok(0);
        }
        self.source
            .read_exact_at(self.position, &mut buf[..size])
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        self.position += size as u64;
        Ok(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::Memory;

    fn ncz(body: &[u8], block: bool) -> Vec<u8> {
        let mut out = vec![0u8; HEADER_SIZE as usize];
        out.extend(b"NCZSECTN");
        out.extend(1u64.to_le_bytes());
        let mut section = vec![0u8; SECTION_SIZE as usize];
        section[0..8].copy_from_slice(&HEADER_SIZE.to_le_bytes());
        section[8..16].copy_from_slice(&(body.len() as u64).to_le_bytes());
        out.extend(section);
        if block {
            let exponent = 14u8;
            let size = 1usize << exponent;
            let blocks: Vec<Vec<u8>> = body
                .chunks(size)
                .map(|c| zstd::bulk::compress(c, 3).unwrap())
                .collect();
            out.extend(b"NCZBLOCK");
            out.extend([2, 1, 0, exponent]);
            out.extend((blocks.len() as u32).to_le_bytes());
            out.extend((body.len() as u64).to_le_bytes());
            for b in &blocks {
                out.extend((b.len() as u32).to_le_bytes());
            }
            for b in blocks {
                out.extend(b);
            }
        } else {
            out.extend(zstd::stream::encode_all(body, 3).unwrap());
        }
        out
    }

    #[test]
    fn reads_both_modes() {
        let body: Vec<u8> = (0..40_000u32).map(|i| (i % 251) as u8).collect();
        for block in [true, false] {
            let source = Memory(ncz(&body, block));
            assert_eq!(
                mode(&source).unwrap(),
                if block {
                    NczMode::Block
                } else {
                    NczMode::Solid
                }
            );
            assert_eq!(decompress(&source, 1 << 20).unwrap(), body);
        }
    }
}

/// A section of the NCA an NCZ stands for, with what encrypts it again.
#[derive(Debug, Clone)]
pub struct Section {
    pub offset: u64,
    pub size: u64,
    pub crypto_type: u64,
    pub key: [u8; 16],
    pub counter: [u8; 16],
}

pub fn sections(source: &dyn ReadAt) -> Result<Vec<Section>> {
    let head = source.read_vec(HEADER_SIZE, 0x10)?;
    if &head[..8] != b"NCZSECTN" {
        return Err(Error::Invalid("NCZ"));
    }
    let count = u64_at(&head, 8);
    if count == 0 || count > MAX_SECTIONS {
        return Err(Error::Invalid("NCZ"));
    }
    let raw = source.read_vec(HEADER_SIZE + 0x10, (count * SECTION_SIZE) as usize)?;
    Ok(raw
        .as_chunks::<{ SECTION_SIZE as usize }>()
        .0
        .iter()
        .map(|s| Section {
            offset: u64_at(s, 0),
            size: u64_at(s, 8),
            crypto_type: u64_at(s, 0x10),
            key: s[0x20..0x30].try_into().expect("16 bytes"),
            counter: s[0x30..0x40].try_into().expect("16 bytes"),
        })
        .collect())
}

/// The decrypted body of an NCZ (NCA offset 0x4000 on), in order and in pieces, whatever its mode: block by block,
/// or out of the solid stream. `chunk` gets each piece with the NCA offset it starts at.
pub fn for_each_body_chunk(
    source: &dyn ReadAt,
    mut chunk: impl FnMut(u64, &mut [u8]) -> Result<()>,
) -> Result<()> {
    let layout = layout(source)?;
    match layout.mode {
        NczMode::Solid => {
            let mut decoder =
                zstd::stream::read::Decoder::new(SourceReader::new(source, layout.data_offset))
                    .map_err(|e| Error::Zstd(e.to_string()))?;
            let mut buffer = vec![0u8; 1 << 20];
            let mut at = 0u64;
            while at < layout.body_size {
                let size = buffer.len().min((layout.body_size - at) as usize);
                decoder
                    .read_exact(&mut buffer[..size])
                    .map_err(|e| Error::Zstd(e.to_string()))?;
                chunk(HEADER_SIZE + at, &mut buffer[..size])?;
                at += size as u64;
            }
            Ok(())
        }
        NczMode::Block => {
            let header = source.read_vec(layout.data_offset, 0x18)?;
            let block_size = 1u64 << header[11];
            let count = u32::from_le_bytes(header[12..16].try_into().expect("4 bytes")) as u64;
            let body_size = u64_at(&header, 16);
            let sizes = source.read_vec(layout.data_offset + 0x18, (count * 4) as usize)?;
            let mut position = layout.data_offset + 0x18 + count * 4;
            for (block, stored) in sizes.as_chunks::<4>().0.iter().enumerate() {
                let stored = u32::from_le_bytes(*stored) as u64;
                let length = block_size.min(body_size - block as u64 * block_size);
                let data = source.read_vec(position, stored as usize)?;
                let mut plain = if stored == length {
                    data
                } else {
                    zstd::bulk::decompress(&data, length as usize)
                        .map_err(|e| Error::Zstd(e.to_string()))?
                };
                chunk(HEADER_SIZE + block as u64 * block_size, &mut plain)?;
                position += stored;
            }
            Ok(())
        }
    }
}
