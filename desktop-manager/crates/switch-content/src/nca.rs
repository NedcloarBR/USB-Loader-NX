//! NCA: a 0xC00-byte header encrypted with the header key (AES-XTS), then up to four sections, each a PFS0 or a
//! RomFS, usually encrypted with AES-CTR under a key from the header's key area or from the game's ticket.

use std::sync::Arc;

use crate::crypto;
use crate::error::{Error, Result};
use crate::io::{Memory, ReadAt, Source, u32_at, u64_at};
use crate::keys::Keys;
use crate::ncz;

pub const CONTENT_META: u8 = 1;
pub const CONTENT_CONTROL: u8 = 2;

const HEADER_SIZE: usize = 0xC00;
/// Meta and control NCAs are a few MB at most; a bigger NCZ is not decompressed by the scan.
const MAX_NCZ_BODY: u64 = 256 << 20;

/// The titlekey of a rights id, still encrypted with the titlekek (from the game's ticket).
pub trait TitleKeys {
    fn encrypted_titlekey(&self, rights_id: &[u8; 16]) -> Result<[u8; 16]>;
}

pub struct Nca {
    header: Vec<u8>,
    body: Body,
    pub content_type: u8,
    pub program_id: u64,
}

enum Body {
    /// The NCA as stored; sections decrypted while read.
    Encrypted {
        source: Source,
        key: Option<[u8; 16]>,
    },
    /// An NCZ decompressed: already decrypted, at the same offsets as in the NCA.
    Plain(Source),
}

impl Nca {
    pub fn open(source: Source, keys: &Keys, titlekeys: &dyn TitleKeys) -> Result<Self> {
        let header = decrypt_header(source.as_ref(), keys)?;
        let key = section_key(&header, keys, titlekeys);
        Ok(Self::new(header, Body::Encrypted { source, key: key? }))
    }

    pub fn open_ncz(source: Source, keys: &Keys) -> Result<Self> {
        let header = decrypt_header(source.as_ref(), keys)?;
        let mut nca = vec![0u8; ncz::HEADER_SIZE as usize];
        nca.extend(ncz::decompress(source.as_ref(), MAX_NCZ_BODY)?);
        Ok(Self::new(header, Body::Plain(Arc::new(Memory(nca)))))
    }

    fn new(header: Vec<u8>, body: Body) -> Self {
        Self {
            content_type: header[0x205],
            program_id: u64_at(&header, 0x210),
            header,
            body,
        }
    }

    /// Section 0: the PFS0 of a meta NCA, the RomFS of a control NCA.
    pub fn section(&self, index: usize) -> Result<Source> {
        let entry = &self.header[0x240 + index * 0x10..];
        let start = u32_at(entry, 0) as u64 * 0x200;
        let end = u32_at(entry, 4) as u64 * 0x200;
        if end <= start {
            return Err(Error::Invalid("NCA section"));
        }
        let fs = &self.header[0x400 + index * 0x200..0x400 + (index + 1) * 0x200];
        let (data_offset, data_size) = data_region(fs)?;
        if data_offset
            .checked_add(data_size)
            .is_none_or(|e| e > end - start)
        {
            return Err(Error::Invalid("NCA section"));
        }
        let offset = start + data_offset;
        match &self.body {
            Body::Plain(source) => crate::io::Slice::of(source.clone(), offset, data_size),
            Body::Encrypted { source, key } => {
                let encryption = fs[4];
                let key = match encryption {
                    1 => None,
                    3 => Some(key.ok_or(Error::Invalid("NCA key"))?),
                    _ => return Err(Error::Unsupported("NCA section encryption")),
                };
                let mut counter = [0u8; 8];
                for (i, byte) in counter.iter_mut().enumerate() {
                    *byte = fs[0x147 - i];
                }
                Ok(Arc::new(Section {
                    source: source.clone(),
                    offset,
                    size: data_size,
                    key,
                    counter,
                }))
            }
        }
    }
}

/// How one section of an NCA is encrypted, as an NCZ lists it: where it is in the NCA, its AES-CTR key and the high half
/// of its counter (the low half is the offset / 16).
#[derive(Debug, Clone)]
pub struct SectionCrypto {
    pub offset: u64,
    pub size: u64,
    /// 1 none, 3 AES-CTR.
    pub crypto_type: u8,
    pub key: [u8; 16],
    pub counter: [u8; 8],
}

/// The sections of an NCA when it can be compressed: plain or AES-CTR only. An update's BKTR section, AES-XTS, or a
/// sparse or compressed layer give `None`: such an NCA stays as it is, as nsz leaves it.
pub fn compressible_sections(
    source: &dyn ReadAt,
    keys: &Keys,
    titlekeys: &dyn TitleKeys,
) -> Result<Option<Vec<SectionCrypto>>> {
    let header = decrypt_header(source, keys)?;
    let mut sections = Vec::new();
    let mut key = None;
    for index in 0..4 {
        let entry = &header[0x240 + index * 0x10..];
        let start = u32_at(entry, 0) as u64 * 0x200;
        let end = u32_at(entry, 4) as u64 * 0x200;
        if end <= start {
            continue;
        }
        let fs = &header[0x400 + index * 0x200..0x400 + (index + 1) * 0x200];
        let patch = &fs[0x100..0x140];
        let sparse_and_compression = &fs[0x148..0x1A0];
        if patch.iter().any(|&b| b != 0) || sparse_and_compression.iter().any(|&b| b != 0) {
            return Ok(None);
        }
        let crypto_type = fs[4];
        let section_key = match crypto_type {
            1 => [0u8; 16],
            3 => {
                if key.is_none() {
                    key = section_key(&header, keys, titlekeys)?;
                }
                key.ok_or(Error::Invalid("NCA key"))?
            }
            _ => return Ok(None),
        };
        let mut counter = [0u8; 8];
        for (i, byte) in counter.iter_mut().enumerate() {
            *byte = fs[0x147 - i];
        }
        sections.push(SectionCrypto {
            offset: start,
            size: end - start,
            crypto_type,
            key: section_key,
            counter,
        });
    }
    Ok(Some(sections))
}

fn decrypt_header(source: &dyn ReadAt, keys: &Keys) -> Result<Vec<u8>> {
    let mut header = source.read_vec(0, HEADER_SIZE)?;
    crypto::xts_decrypt(keys.header_key()?, &mut header, 0x200, 0);
    match &header[0x200..0x204] {
        b"NCA3" => Ok(header),
        b"NCA2" | b"NCA0" => Err(Error::Unsupported("NCA2/NCA0")),
        _ => Err(Error::Invalid("NCA header (wrong header_key?)")),
    }
}

/// Master key generation of the NCA: the higher of its two fields, counted from 0.
fn generation(header: &[u8]) -> u8 {
    header[0x206].max(header[0x220]).saturating_sub(1)
}

fn section_key(header: &[u8], keys: &Keys, titlekeys: &dyn TitleKeys) -> Result<Option<[u8; 16]>> {
    let generation = generation(header);
    let rights_id: [u8; 16] = header[0x230..0x240].try_into().expect("16 bytes");
    if rights_id.iter().any(|&b| b != 0) {
        let mut key = titlekeys.encrypted_titlekey(&rights_id)?;
        crypto::ecb_decrypt(keys.titlekek(generation)?, &mut key);
        return Ok(Some(key));
    }
    if header[0x207] != 0 {
        return Err(Error::Unsupported("NCA key area of a system title"));
    }
    let mut area: [u8; 0x40] = header[0x300..0x340].try_into().expect("64 bytes");
    crypto::ecb_decrypt(keys.key_area_application(generation)?, &mut area);
    Ok(Some(area[0x20..0x30].try_into().expect("16 bytes")))
}

/// Where the PFS0 or RomFS starts in the section, past its hash tables.
fn data_region(fs: &[u8]) -> Result<(u64, u64)> {
    let hash = &fs[0x8..0x100];
    match fs[3] {
        // Hierarchical SHA-256 (PFS0): the last of its layer regions.
        2 => {
            let layers = u32_at(hash, 0x24) as usize;
            if !(1..=5).contains(&layers) {
                return Err(Error::Invalid("NCA hash layers"));
            }
            let region = 0x28 + (layers - 1) * 0x10;
            Ok((u64_at(hash, region), u64_at(hash, region + 8)))
        }
        // Hierarchical integrity (IVFC, RomFS): the level before the master hash count's last.
        3 => {
            if &hash[..4] != b"IVFC" {
                return Err(Error::Invalid("IVFC"));
            }
            let levels = u32_at(hash, 0xC) as usize;
            if !(2..=7).contains(&levels) {
                return Err(Error::Invalid("IVFC levels"));
            }
            let level = 0x10 + (levels - 2) * 0x18;
            Ok((u64_at(hash, level), u64_at(hash, level + 8)))
        }
        _ => Err(Error::Unsupported("NCA hash type")),
    }
}

/// An encrypted section read as plain bytes.
struct Section {
    source: Source,
    offset: u64,
    size: u64,
    key: Option<[u8; 16]>,
    counter: [u8; 8],
}

impl ReadAt for Section {
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        if offset
            .checked_add(buf.len() as u64)
            .is_none_or(|end| end > self.size)
        {
            return Err(Error::OutOfBounds);
        }
        let position = self.offset + offset;
        self.source.read_exact_at(position, buf)?;
        if let Some(key) = &self.key {
            crypto::ctr_apply(key, &self.counter, position, buf);
        }
        Ok(())
    }

    fn len(&self) -> u64 {
        self.size
    }
}
