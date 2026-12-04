//! Conversions between NSP/XCI and NSZ/XCZ, and solid NSZ/XCZ to block mode (the mode the console reads).
//!
//! An NCZ is the NCA it was made from with its first 0x4000 bytes as they were, the list of its sections with the keys
//! that encrypt them, and the rest decrypted and compressed. So:
//! - solid → block only recompresses (no keys);
//! - NCZ → NCA decompresses and encrypts again with the keys the NCZ carries (no keys);
//! - NCA → NCZ decrypts with the console's keys and compresses (prod.keys and the dump's tickets).
//!
//! Containers keep their entries, names and order; `.nca` and `.ncz` have the same length, so every header has the same
//! size and is written again once the sizes are known. Each NCA or NCZ written is read back and checked against the
//! bytes it was made from.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::crypto;
use crate::error::{Error, Result};
use crate::io::{FileSource, ReadAt, Slice, Source, hex, u32_at, u64_at};
use crate::keys::Keys;
use crate::meta::{self, Ticket};
use crate::nca::{self, TitleKeys};
use crate::ncz::{self, NczMode};
use crate::partition;
use crate::scan::Format;

/// nsz's block size: 1 MiB.
const BLOCK_EXPONENT: u8 = 20;
const BLOCK_SIZE: usize = 1 << BLOCK_EXPONENT;

/// Smaller NCAs (meta, control) stay as they are when compressing, as nsz leaves them.
const MIN_COMPRESS: u64 = 1 << 20;
/// Entries of an HFS0 (the partitions of an XCI) start on a media unit.
const ALIGN: u64 = 0x200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    /// Solid NSZ/XCZ → block NSZ/XCZ.
    ToBlock,
    /// NSZ → NSP, XCZ → XCI.
    Decompress,
    /// NSP → NSZ, XCI → XCZ, in block mode.
    Compress,
}

impl Mode {
    /// The extension of the result.
    pub fn extension(self, format: Format) -> &'static str {
        match (self, format) {
            (Mode::ToBlock | Mode::Compress, Format::Nsp | Format::Nsz) => "nsz",
            (Mode::ToBlock | Mode::Compress, Format::Xci | Format::Xcz) => "xcz",
            (Mode::Decompress, Format::Nsp | Format::Nsz) => "nsp",
            (Mode::Decompress, Format::Xci | Format::Xcz) => "xci",
        }
    }

    /// Why this file is left out, or `None` when the conversion applies.
    pub fn skip_reason(self, format: Format, ncz_mode: Option<NczMode>) -> Option<&'static str> {
        let compressed = matches!(format, Format::Nsz | Format::Xcz);
        match self {
            Mode::ToBlock if ncz_mode != Some(NczMode::Solid) => Some("notSolid"),
            Mode::Decompress if !compressed => Some("notCompressed"),
            Mode::Compress if compressed => Some("alreadyCompressed"),
            _ => None,
        }
    }
}

/// How hard zstd works when compressing. The console reads both at the same speed: only the size and the time to
/// compress differ.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    /// Level 6: several times faster, a few percent bigger.
    #[default]
    Fast,
    /// Level 18, nsz's default.
    Max,
}

impl Level {
    fn zstd(self) -> i32 {
        match self {
            Level::Fast => 6,
            Level::Max => 18,
        }
    }
}

/// What a conversion is doing, for the progress it reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    /// Reading the source and writing the result.
    Write,
    /// Waiting for the system to put the result on the disk (long on a USB drive).
    Flush,
    /// Reading the result back to check it.
    Verify,
}

pub fn cancelled() -> Error {
    Error::Unsupported("cancelled")
}

/// Whether the NSZ has an NCZ in solid mode (what a transfer converts on the way).
pub fn needs_conversion(path: &Path) -> Result<bool> {
    let source = FileSource::open(path)?;
    for entry in partition::read_pfs0(source.as_ref(), 0)? {
        if entry.name.ends_with(".ncz") {
            let ncz = Slice::of(source.clone(), entry.offset, entry.size)?;
            if ncz::mode(ncz.as_ref())? == NczMode::Solid {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// How big an NSZ or XCZ gets at most when its NCZs are written again in block mode: a block that does not shrink is
/// stored as it is, so each NCZ is at most the NCA it stands for (plus its block table). A solid NCZ can be much smaller
/// than that, as its stream finds repeats far apart that 1 MiB blocks do not.
pub fn block_size_at_most(path: &Path) -> Result<u64> {
    let source = FileSource::open(path)?;
    let entries = match partition::read_pfs0(source.as_ref(), 0) {
        Ok(entries) => entries,
        Err(_) => partition::read_xci_secure(&source)?,
    };
    let mut size = std::fs::metadata(path)?.len();
    for entry in entries.iter().filter(|e| e.name.ends_with(".ncz")) {
        let ncz = Slice::of(source.clone(), entry.offset, entry.size)?;
        let layout = ncz::layout(ncz.as_ref())?;
        let blocks = layout.body_size.div_ceil(BLOCK_SIZE as u64);
        let at_most = layout.data_offset + 0x18 + blocks * 4 + layout.body_size;
        size = size.saturating_sub(entry.size) + at_most.max(entry.size);
    }
    Ok(size)
}

/// Writes `src` converted to `dst`. `keys` is needed to compress. `progress` goes from 0 to twice the size of `src`:
/// writing, then reading the result back to check it.
pub fn convert(
    src: &Path,
    dst: &Path,
    mode: Mode,
    level: Level,
    keys: Option<&Keys>,
    cancel: &AtomicBool,
    progress: impl FnMut(Stage, u64),
) -> Result<()> {
    let format = Format::from_path(src).ok_or(Error::Invalid("dump extension"))?;
    let source = FileSource::open(src)?;
    let mut job = Job {
        mode,
        level: level.zstd(),
        keys,
        cancel,
        progress,
        done: 0,
        checks: Vec::new(),
        tickets: HashMap::new(),
    };
    let mut out = BufWriter::with_capacity(8 << 20, File::create(dst)?);
    match format {
        Format::Nsp | Format::Nsz => job.pfs0(&source, &mut out)?,
        Format::Xci | Format::Xcz => job.xci(&source, &mut out)?,
    }
    let file = out.into_inner().map_err(|e| Error::Io(e.into_error()))?;
    (job.progress)(Stage::Flush, job.done);
    file.sync_all()?;
    drop(file);
    job.verify(dst)
}

enum Transform {
    Copy,
    ToBlock,
    Decompress,
    Compress(Vec<ncz::Section>),
}

/// What an entry written must give when read back: the SHA-256 of the decrypted NCA body (from offset 0x4000).
struct Check {
    offset: u64,
    size: u64,
    /// `None`: an NCZ (its blocks are read); `Some`: an NCA, decrypted with these sections.
    sections: Option<Vec<ncz::Section>>,
    digest: [u8; 32],
}

struct Job<'a, P: FnMut(Stage, u64)> {
    mode: Mode,
    /// zstd level.
    level: i32,
    keys: Option<&'a Keys>,
    cancel: &'a AtomicBool,
    progress: P,
    done: u64,
    checks: Vec<Check>,
    tickets: HashMap<[u8; 16], Ticket>,
}

impl<P: FnMut(Stage, u64)> TitleKeys for Job<'_, P> {
    fn encrypted_titlekey(&self, rights_id: &[u8; 16]) -> Result<[u8; 16]> {
        let ticket = self
            .tickets
            .get(rights_id)
            .ok_or_else(|| Error::MissingTicket(hex(rights_id)))?;
        if ticket.personalized {
            return Err(Error::PersonalizedTicket(hex(rights_id)));
        }
        Ok(ticket.encrypted_titlekey)
    }
}

impl<P: FnMut(Stage, u64)> Job<'_, P> {
    fn check_cancel(&self) -> Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(cancelled())
        } else {
            Ok(())
        }
    }

    fn load_tickets(&mut self, source: &Source, entries: &[partition::Entry]) {
        for entry in entries
            .iter()
            .filter(|e| e.name.ends_with(".tik") && e.size <= 0x1000)
        {
            if let Ok(ticket) = source
                .read_vec(entry.offset, entry.size as usize)
                .and_then(|t| meta::parse_ticket(&t))
            {
                self.tickets.insert(ticket.rights_id, ticket);
            }
        }
    }

    /// What to do with an entry, and its name in the result.
    fn plan(&self, entry: &partition::Entry, part: &dyn ReadAt) -> Result<(Transform, String)> {
        let rename =
            |from: &str, to: &str| format!("{}{to}", &entry.name[..entry.name.len() - from.len()]);
        let is_ncz = entry.name.ends_with(".ncz");
        Ok(match self.mode {
            Mode::ToBlock if is_ncz && ncz::mode(part)? == NczMode::Solid => {
                (Transform::ToBlock, entry.name.clone())
            }
            Mode::Decompress if is_ncz => (Transform::Decompress, rename(".ncz", ".nca")),
            Mode::Compress
                if entry.name.ends_with(".nca")
                    && !entry.name.ends_with(".cnmt.nca")
                    && entry.size >= MIN_COMPRESS =>
            {
                let keys = self
                    .keys
                    .ok_or_else(|| Error::MissingKey("prod.keys".into()))?;
                match nca::compressible_sections(part, keys, self)? {
                    Some(sections) => (
                        Transform::Compress(
                            sections
                                .into_iter()
                                .map(|s| {
                                    let mut counter = [0u8; 16];
                                    counter[..8].copy_from_slice(&s.counter);
                                    ncz::Section {
                                        offset: s.offset,
                                        size: s.size,
                                        crypto_type: u64::from(s.crypto_type),
                                        key: s.key,
                                        counter,
                                    }
                                })
                                .collect(),
                        ),
                        rename(".nca", ".ncz"),
                    ),
                    None => (Transform::Copy, entry.name.clone()),
                }
            }
            _ => (Transform::Copy, entry.name.clone()),
        })
    }

    /// Writes one entry where `out` is; returns its size.
    fn entry(
        &mut self,
        part: &dyn ReadAt,
        transform: Transform,
        out: &mut (impl Write + Seek),
    ) -> Result<u64> {
        let start = out.stream_position()?;
        let base = self.done;
        let check = match transform {
            Transform::Copy => {
                copy(part, 0, part.len(), out, self.cancel, |n| {
                    (self.progress)(Stage::Write, base + n)
                })?;
                None
            }
            Transform::ToBlock => {
                let layout = ncz::layout(part)?;
                copy(part, 0, layout.data_offset, out, self.cancel, |_| {})?;
                let total = part.len();
                let digest = write_blocks(
                    layout.body_size,
                    out,
                    self.level,
                    self.cancel,
                    &|_, _| {},
                    |sink| {
                        ncz::for_each_body_chunk(part, |at, chunk| {
                            (self.progress)(
                                Stage::Write,
                                base + scale(at, total, layout.body_size + ncz::HEADER_SIZE),
                            );
                            sink(chunk)
                        })
                    },
                )?;
                Some((None, digest))
            }
            Transform::Decompress => {
                let sections = ncz::sections(part)?;
                copy(part, 0, ncz::HEADER_SIZE, out, self.cancel, |_| {})?;
                let mut hasher = Sha256::new();
                let total = part.len();
                let layout = ncz::layout(part)?;
                ncz::for_each_body_chunk(part, |at, chunk| {
                    self.check_cancel()?;
                    hasher.update(&*chunk);
                    apply_sections(&sections, at, chunk);
                    out.write_all(chunk)?;
                    (self.progress)(
                        Stage::Write,
                        base + scale(at, total, layout.body_size + ncz::HEADER_SIZE),
                    );
                    Ok(())
                })?;
                Some((Some(sections), hasher.finalize().into()))
            }
            Transform::Compress(sections) => {
                copy(part, 0, ncz::HEADER_SIZE, out, self.cancel, |_| {})?;
                out.write_all(b"NCZSECTN")?;
                out.write_all(&(sections.len() as u64).to_le_bytes())?;
                for s in &sections {
                    out.write_all(&s.offset.to_le_bytes())?;
                    out.write_all(&s.size.to_le_bytes())?;
                    out.write_all(&s.crypto_type.to_le_bytes())?;
                    out.write_all(&0u64.to_le_bytes())?;
                    out.write_all(&s.key)?;
                    out.write_all(&s.counter)?;
                }
                let body_size = part.len().saturating_sub(ncz::HEADER_SIZE);
                // Read in order here; decrypted (and compressed) on every core inside write_blocks.
                let decrypt =
                    |offset: u64, block: &mut [u8]| apply_sections(&sections, offset, block);
                let digest =
                    write_blocks(body_size, out, self.level, self.cancel, &decrypt, |sink| {
                        let mut buffer = vec![0u8; 8 << 20];
                        let mut at = ncz::HEADER_SIZE;
                        while at < part.len() {
                            let size = buffer.len().min((part.len() - at) as usize);
                            part.read_exact_at(at, &mut buffer[..size])?;
                            sink(&buffer[..size])?;
                            at += size as u64;
                            (self.progress)(Stage::Write, base + at);
                        }
                        Ok(())
                    })?;
                Some((None, digest))
            }
        };
        let size = out.stream_position()? - start;
        if let Some((sections, digest)) = check {
            self.checks.push(Check {
                offset: start,
                size,
                sections,
                digest,
            });
        }
        self.done = base + part.len();
        Ok(size)
    }

    fn pfs0(&mut self, source: &Source, out: &mut (impl Write + Seek)) -> Result<()> {
        let head = source.read_vec(0, 0x10)?;
        if &head[..4] != b"PFS0" {
            return Err(Error::Invalid("PFS0"));
        }
        let count = u32_at(&head, 4) as usize;
        let header_size = 0x10 + count * 0x18 + u32_at(&head, 8) as usize;
        let mut header = source.read_vec(0, header_size)?;
        let entries = partition::read_pfs0(source.as_ref(), 0)?;
        self.load_tickets(source, &entries);

        out.write_all(&header)?;
        let data_start = header_size as u64;
        for (index, entry) in entries.iter().enumerate() {
            self.check_cancel()?;
            let part = Slice::of(source.clone(), entry.offset, entry.size)?;
            let (transform, name) = self.plan(entry, part.as_ref())?;
            let offset = out.stream_position()? - data_start;
            let size = self.entry(part.as_ref(), transform, out)?;
            let at = 0x10 + index * 0x18;
            header[at..at + 8].copy_from_slice(&offset.to_le_bytes());
            header[at + 8..at + 16].copy_from_slice(&size.to_le_bytes());
            let name_at = 0x10 + count * 0x18 + u32_at(&header, at + 16) as usize;
            rename_in_table(&mut header, name_at, &name);
        }
        out.seek(SeekFrom::Start(0))?;
        out.write_all(&header)?;
        out.seek(SeekFrom::End(0))?;
        Ok(())
    }

    /// An HFS0 at `offset` of `source`, written where `out` is; `convert` says whether its entries are converted (the
    /// secure partition) or copied. Returns the new header (whose hash the root partition keeps) and the total size.
    fn hfs0(
        &mut self,
        source: &Source,
        offset: u64,
        convert: bool,
        out: &mut (impl Write + Seek),
    ) -> Result<(Vec<u8>, u64)> {
        let head = source.read_vec(offset, 0x10)?;
        let count = u32_at(&head, 4) as usize;
        let header_size = 0x10 + count * 0x40 + u32_at(&head, 8) as usize;
        let mut header = source.read_vec(offset, header_size)?;
        let entries = partition::read_hfs0(source.as_ref(), offset)?;
        if convert {
            self.load_tickets(source, &entries);
        }

        let start = out.stream_position()?;
        out.write_all(&header)?;
        let data_start = start + header_size as u64;
        for (index, entry) in entries.iter().enumerate() {
            self.check_cancel()?;
            pad(out, data_start)?;
            let part = Slice::of(source.clone(), entry.offset, entry.size)?;
            let (transform, name) = if convert {
                self.plan(entry, part.as_ref())?
            } else {
                (Transform::Copy, entry.name.clone())
            };
            let entry_offset = out.stream_position()? - data_start;
            let size = self.entry(part.as_ref(), transform, out)?;
            let at = 0x10 + index * 0x40;
            // The hashed region is the start of the entry, which an NCA and its NCZ share (their first 0x4000 bytes):
            // the hash is taken from the original, and given when an XCZ left it empty.
            let hashed = match u32_at(&header, at + 0x14) as u64 {
                0 => ALIGN.min(entry.size).min(size),
                n => n.min(size),
            };
            let digest: [u8; 32] = Sha256::digest(part.read_vec(0, hashed as usize)?).into();
            header[at..at + 8].copy_from_slice(&entry_offset.to_le_bytes());
            header[at + 8..at + 16].copy_from_slice(&size.to_le_bytes());
            header[at + 0x14..at + 0x18].copy_from_slice(&(hashed as u32).to_le_bytes());
            header[at + 0x20..at + 0x40].copy_from_slice(&digest);
            let name_at = 0x10 + count * 0x40 + u32_at(&header, at + 0x10) as usize;
            rename_in_table(&mut header, name_at, &name);
        }
        let end = out.stream_position()?;
        out.seek(SeekFrom::Start(start))?;
        out.write_all(&header)?;
        out.seek(SeekFrom::Start(end))?;
        Ok((header, end - start))
    }

    fn xci(&mut self, source: &Source, out: &mut (impl Write + Seek)) -> Result<()> {
        let header_offset = [0u64, 0x1000]
            .into_iter()
            .find(|&o| source.read_vec(o + 0x100, 4).is_ok_and(|m| m == b"HEAD"))
            .ok_or(Error::Invalid("XCI header"))?;
        let mut xci_header = source.read_vec(header_offset, 0x200)?;
        let root_offset = header_offset + u64_at(&xci_header, 0x130);

        // Everything before the root partition (header, key area) as it is.
        copy(source.as_ref(), 0, root_offset, out, self.cancel, |_| {})?;
        let head = source.read_vec(root_offset, 0x10)?;
        if &head[..4] != b"HFS0" {
            return Err(Error::Invalid("XCI root partition"));
        }
        let count = u32_at(&head, 4) as usize;
        let root_size = 0x10 + count * 0x40 + u32_at(&head, 8) as usize;
        let mut root = source.read_vec(root_offset, root_size)?;
        let entries = partition::read_hfs0(source.as_ref(), root_offset)?;
        out.write_all(&root)?;
        let data_start = root_offset + root_size as u64;
        for (index, entry) in entries.iter().enumerate() {
            pad(out, data_start)?;
            let offset = out.stream_position()? - data_start;
            let (partition_header, size) =
                self.hfs0(source, entry.offset, entry.name == "secure", out)?;
            let at = 0x10 + index * 0x40;
            root[at..at + 8].copy_from_slice(&offset.to_le_bytes());
            root[at + 8..at + 16].copy_from_slice(&size.to_le_bytes());
            root[at + 0x14..at + 0x18]
                .copy_from_slice(&(partition_header.len() as u32).to_le_bytes());
            let digest: [u8; 32] = Sha256::digest(&partition_header).into();
            root[at + 0x20..at + 0x40].copy_from_slice(&digest);
        }
        pad(out, data_start)?;
        let end = out.stream_position()?;

        // The header points at the root partition by its hash, and says where the data ends (in media units).
        let root_digest: [u8; 32] = Sha256::digest(&root).into();
        xci_header[0x140..0x160].copy_from_slice(&root_digest);
        let last_page = ((end - header_offset) / ALIGN).saturating_sub(1) as u32;
        xci_header[0x118..0x11C].copy_from_slice(&last_page.to_le_bytes());
        out.seek(SeekFrom::Start(header_offset))?;
        out.write_all(&xci_header)?;
        out.seek(SeekFrom::Start(root_offset))?;
        out.write_all(&root)?;
        out.seek(SeekFrom::Start(end))?;
        Ok(())
    }

    /// Reads every converted NCA and NCZ back from `dst` and compares it with what it was made from. Reported as a
    /// second pass over the source: `progress` goes from the source's size to twice it.
    fn verify(&mut self, dst: &Path) -> Result<()> {
        let written = FileSource::open(dst)?;
        let base = self.done;
        let total: u64 = self.checks.iter().map(|c| c.size).sum::<u64>().max(1);
        let mut verified = 0u64;
        for index in 0..self.checks.len() {
            self.check_cancel()?;
            let (offset, size, sections, expected) = {
                let check = &self.checks[index];
                (
                    check.offset,
                    check.size,
                    check.sections.clone(),
                    check.digest,
                )
            };
            let part = Slice::of(written.clone(), offset, size)?;
            let progress = &mut self.progress;
            let cancel = self.cancel;
            let mut report = |fraction: f64| {
                if cancel.load(Ordering::Relaxed) {
                    return Err(cancelled());
                }
                let read = verified as f64 + fraction.clamp(0.0, 1.0) * size as f64;
                progress(
                    Stage::Verify,
                    base + (read / total as f64 * base as f64) as u64,
                );
                Ok(())
            };
            let digest = match &sections {
                None => block_digest(part.as_ref(), &mut report)?,
                Some(sections) => nca_digest(part.as_ref(), sections, &mut report)?,
            };
            if digest != expected {
                return Err(Error::Invalid(
                    "converted file (read back, it does not give the same bytes)",
                ));
            }
            verified += size;
        }
        (self.progress)(Stage::Verify, base * 2);
        Ok(())
    }
}

/// Swaps an entry's name in the string table; `.nca` and `.ncz` have the same length.
fn rename_in_table(header: &mut [u8], at: usize, name: &str) {
    let bytes = name.as_bytes();
    if header.get(at + bytes.len()) == Some(&0) {
        header[at..at + bytes.len()].copy_from_slice(bytes);
    }
}

/// Zeros up to the next media unit from `start`.
fn pad(out: &mut (impl Write + Seek), start: u64) -> Result<()> {
    let position = out.stream_position()?;
    let padding = (ALIGN - (position - start) % ALIGN) % ALIGN;
    out.write_all(&vec![0u8; padding as usize])?;
    Ok(())
}

/// `value * total / of` without overflow: two 12 GB sizes multiplied pass u64.
fn scale(value: u64, total: u64, of: u64) -> u64 {
    u64::try_from(u128::from(value) * u128::from(total) / u128::from(of.max(1))).unwrap_or(total)
}

/// AES-CTR over the parts of `data` (at NCA offset `at`) that belong to an encrypted section; the same both ways.
fn apply_sections(sections: &[ncz::Section], at: u64, data: &mut [u8]) {
    let end = at + data.len() as u64;
    for section in sections
        .iter()
        .filter(|s| s.crypto_type == 3 || s.crypto_type == 4)
    {
        let from = at.max(section.offset);
        let to = end.min(section.offset + section.size);
        if from >= to {
            continue;
        }
        let high: [u8; 8] = section.counter[..8].try_into().expect("8 bytes");
        crypto::ctr_apply(
            &section.key,
            &high,
            from,
            &mut data[(from - at) as usize..(to - at) as usize],
        );
    }
}

fn copy(
    source: &dyn ReadAt,
    start: u64,
    len: u64,
    out: &mut impl Write,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> Result<()> {
    let mut buffer = vec![0u8; 8 << 20];
    let mut at = 0u64;
    while at < len {
        if cancel.load(Ordering::Relaxed) {
            return Err(cancelled());
        }
        let size = buffer.len().min((len - at) as usize);
        source.read_exact_at(start + at, &mut buffer[..size])?;
        out.write_all(&buffer[..size])?;
        at += size as u64;
        progress(at);
    }
    Ok(())
}

/// The block part of an NCZ: `NCZBLOCK`, the size table, then the blocks. `feed` hands the body over in pieces of any
/// size, in order; each 1 MiB block is then `prepare`d (decrypted, when compressing an NCA) and compressed on every core
/// at once. Returns the SHA-256 of the prepared body, taken in order.
fn write_blocks(
    body_size: u64,
    out: &mut (impl Write + Seek),
    level: i32,
    cancel: &AtomicBool,
    prepare: &(dyn Fn(u64, &mut [u8]) + Sync),
    feed: impl FnOnce(&mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()>,
) -> Result<[u8; 32]> {
    let count = body_size.div_ceil(BLOCK_SIZE as u64);
    out.write_all(b"NCZBLOCK")?;
    out.write_all(&[2, 1, 0, BLOCK_EXPONENT])?;
    out.write_all(&(count as u32).to_le_bytes())?;
    out.write_all(&body_size.to_le_bytes())?;
    let table_at = out.stream_position()?;
    out.write_all(&vec![0u8; count as usize * 4])?;

    // Blocks done together, in order: twice the cores, to keep them busy, so a batch takes seconds and Cancel is not
    // long in coming. While a batch is compressed on the cores, the next one is read: reading and compressing overlap.
    let batch = rayon::current_num_threads().max(1) * 2;
    let mut sizes: Vec<u32> = Vec::with_capacity(count as usize);
    let mut hasher = Sha256::new();
    std::thread::scope(|scope| -> Result<()> {
        type Done = (Vec<(u64, Vec<u8>)>, Vec<Vec<u8>>);
        let compress = |mut blocks: Vec<(u64, Vec<u8>)>| -> Done {
            let packed = blocks
                .par_iter_mut()
                .map(|(offset, block)| {
                    // Cancelled meanwhile: the blocks not started yet are left alone (the result is thrown away).
                    if cancel.load(Ordering::Relaxed) {
                        return Vec::new();
                    }
                    prepare(*offset, block);
                    let compressed = zstd::bulk::compress(block, level).unwrap_or_default();
                    // A block that does not shrink is stored as it is, as nsz does.
                    if compressed.is_empty() || compressed.len() >= block.len() {
                        block.clone()
                    } else {
                        compressed
                    }
                })
                .collect();
            (blocks, packed)
        };
        let mut running: Option<std::thread::ScopedJoinHandle<'_, Done>> = None;
        let mut write =
            |handle: std::thread::ScopedJoinHandle<'_, Done>, out: &mut dyn Write| -> Result<()> {
                let (plain, packed) = handle
                    .join()
                    .map_err(|_| Error::Invalid("compression thread"))?;
                if cancel.load(Ordering::Relaxed) {
                    return Err(cancelled());
                }
                for ((_, block), compressed) in plain.iter().zip(&packed) {
                    hasher.update(block);
                    out.write_all(compressed)?;
                    sizes.push(compressed.len() as u32);
                }
                Ok(())
            };

        // Each block with the NCA offset it starts at (the body starts at 0x4000).
        let mut pending: Vec<(u64, Vec<u8>)> = Vec::with_capacity(batch);
        let mut current: Vec<u8> = Vec::with_capacity(BLOCK_SIZE);
        let mut next_offset = ncz::HEADER_SIZE;
        feed(&mut |mut chunk: &[u8]| {
            while !chunk.is_empty() {
                let take = (BLOCK_SIZE - current.len()).min(chunk.len());
                current.extend_from_slice(&chunk[..take]);
                chunk = &chunk[take..];
                if current.len() == BLOCK_SIZE {
                    pending.push((
                        next_offset,
                        std::mem::replace(&mut current, Vec::with_capacity(BLOCK_SIZE)),
                    ));
                    next_offset += BLOCK_SIZE as u64;
                    if pending.len() == batch {
                        if let Some(handle) = running.take() {
                            write(handle, out)?;
                        }
                        let blocks = std::mem::replace(&mut pending, Vec::with_capacity(batch));
                        running = Some(scope.spawn(move || compress(blocks)));
                    }
                }
            }
            Ok(())
        })?;
        if !current.is_empty() {
            pending.push((next_offset, current));
        }
        if let Some(handle) = running.take() {
            write(handle, out)?;
        }
        if !pending.is_empty() {
            let blocks = pending;
            write(scope.spawn(move || compress(blocks)), out)?;
        }
        Ok(())
    })?;
    if sizes.len() as u64 != count {
        return Err(Error::Invalid("NCZ body (shorter than its sections say)"));
    }

    let end = out.stream_position()?;
    out.seek(SeekFrom::Start(table_at))?;
    for size in &sizes {
        out.write_all(&size.to_le_bytes())?;
    }
    out.seek(SeekFrom::Start(end))?;
    Ok(hasher.finalize().into())
}

/// SHA-256 of an NCZ's body, block by block; `progress` gets how far it is (0 to 1).
fn block_digest(
    source: &dyn ReadAt,
    progress: &mut dyn FnMut(f64) -> Result<()>,
) -> Result<[u8; 32]> {
    let mut hasher = Sha256::new();
    let body = ncz::layout(source)?.body_size.max(1) as f64;
    ncz::for_each_body_chunk(source, |at, chunk| {
        hasher.update(&*chunk);
        progress((at - ncz::HEADER_SIZE + chunk.len() as u64) as f64 / body)
    })?;
    Ok(hasher.finalize().into())
}

/// SHA-256 of an NCA's body (from 0x4000) decrypted with these sections.
fn nca_digest(
    source: &dyn ReadAt,
    sections: &[ncz::Section],
    progress: &mut dyn FnMut(f64) -> Result<()>,
) -> Result<[u8; 32]> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 8 << 20];
    let mut at = ncz::HEADER_SIZE;
    while at < source.len() {
        let size = buffer.len().min((source.len() - at) as usize);
        source.read_exact_at(at, &mut buffer[..size])?;
        apply_sections(sections, at, &mut buffer[..size]);
        hasher.update(&buffer[..size]);
        at += size as u64;
        progress(at as f64 / source.len().max(1) as f64)?;
    }
    Ok(hasher.finalize().into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::partition::tests::build;

    const KEY: [u8; 16] = [9; 16];

    fn section(body_len: usize) -> ncz::Section {
        let mut counter = [0u8; 16];
        counter[..8].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        ncz::Section {
            offset: ncz::HEADER_SIZE,
            size: body_len as u64,
            crypto_type: 3,
            key: KEY,
            counter,
        }
    }

    fn body(len: usize) -> Vec<u8> {
        (0..len)
            .map(|i| (i % 251) as u8 ^ (i / 4096) as u8)
            .collect()
    }

    fn ncz_of(body: &[u8], solid: bool) -> Vec<u8> {
        let s = section(body.len());
        let mut out = vec![7u8; ncz::HEADER_SIZE as usize];
        out.extend(b"NCZSECTN");
        out.extend(1u64.to_le_bytes());
        out.extend(s.offset.to_le_bytes());
        out.extend(s.size.to_le_bytes());
        out.extend(s.crypto_type.to_le_bytes());
        out.extend(0u64.to_le_bytes());
        out.extend(s.key);
        out.extend(s.counter);
        if solid {
            out.extend(zstd::stream::encode_all(body, 3).unwrap());
        } else {
            let mut cursor = std::io::Cursor::new(Vec::new());
            let data = body.to_vec();
            write_blocks(
                body.len() as u64,
                &mut cursor,
                Level::Fast.zstd(),
                &AtomicBool::new(false),
                &|_, _| {},
                |sink| sink(&data),
            )
            .unwrap();
            out.extend(cursor.into_inner());
        }
        out
    }

    /// The NCA the NCZ stands for: the header, then the body encrypted.
    fn nca_of(body: &[u8]) -> Vec<u8> {
        let mut out = vec![7u8; ncz::HEADER_SIZE as usize];
        let mut encrypted = body.to_vec();
        apply_sections(&[section(body.len())], ncz::HEADER_SIZE, &mut encrypted);
        out.extend(encrypted);
        out
    }

    fn run(
        files: &[(&str, Vec<u8>)],
        ext: &str,
        mode: Mode,
    ) -> (Source, Vec<partition::Entry>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "usbl-convert-{}-{ext}-{mode:?}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let named: Vec<(&str, &[u8])> = files.iter().map(|(n, d)| (*n, d.as_slice())).collect();
        let src = dir.join(format!("in.{ext}"));
        std::fs::write(&src, build(b"PFS0", 0x18, &named)).unwrap();
        let dst = dir.join(format!("out.{ext}"));
        convert(
            &src,
            &dst,
            mode,
            Level::Fast,
            None,
            &AtomicBool::new(false),
            |_, _| {},
        )
        .unwrap();
        let out = FileSource::open(&dst).unwrap();
        let entries = partition::read_pfs0(out.as_ref(), 0).unwrap();
        (out, entries, dir)
    }

    #[test]
    fn solid_to_block() {
        let data = body(3 * BLOCK_SIZE + 12345);
        let (out, entries, dir) = run(
            &[
                ("a.tik", b"ticket".to_vec()),
                ("b.ncz", ncz_of(&data, true)),
            ],
            "nsz",
            Mode::ToBlock,
        );
        assert_eq!(out.read_vec(entries[0].offset, 6).unwrap(), b"ticket");
        let part = Slice::of(out.clone(), entries[1].offset, entries[1].size).unwrap();
        assert_eq!(ncz::mode(part.as_ref()).unwrap(), NczMode::Block);
        assert_eq!(ncz::decompress(part.as_ref(), 1 << 30).unwrap(), data);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ncz_to_nca() {
        let data = body(2 * BLOCK_SIZE + 99);
        let (out, entries, dir) = run(&[("b.ncz", ncz_of(&data, false))], "nsz", Mode::Decompress);
        assert_eq!(entries[0].name, "b.nca");
        assert_eq!(
            out.read_vec(entries[0].offset, entries[0].size as usize)
                .unwrap(),
            nca_of(&data)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn modes_say_what_they_skip() {
        assert_eq!(
            Mode::Compress.skip_reason(Format::Nsz, Some(NczMode::Block)),
            Some("alreadyCompressed")
        );
        assert_eq!(
            Mode::Decompress.skip_reason(Format::Xci, None),
            Some("notCompressed")
        );
        assert_eq!(
            Mode::ToBlock.skip_reason(Format::Nsz, Some(NczMode::Block)),
            Some("notSolid")
        );
        assert_eq!(Mode::Compress.extension(Format::Xci), "xcz");
    }
}

#[cfg(test)]
mod real {
    use super::*;

    /// Real dumps, never in the repository:
    /// `USBL_TEST_NSP=<file.nsp> cargo test --release -- --ignored round_trip --nocapture` (an NSP → NSZ → NSP must
    /// give the original back, byte for byte), `USBL_TEST_XCI=<file.xci>` likewise for XCI → XCZ → XCI (same NCAs).
    #[test]
    #[ignore]
    fn round_trip() {
        let keys = Keys::load(&Keys::default_path().expect("home")).expect("prod.keys");
        let dir = std::env::temp_dir();
        if let Ok(nsp) = std::env::var("USBL_TEST_NSP") {
            let (nsz, back) = (dir.join("usbl-rt.nsz"), dir.join("usbl-rt.nsp"));
            let started = std::time::Instant::now();
            convert(
                Path::new(&nsp),
                &nsz,
                Mode::Compress,
                Level::Max,
                Some(&keys),
                &AtomicBool::new(false),
                |_, _| {},
            )
            .unwrap();
            println!(
                "NSP → NSZ: {} bytes in {:?}",
                std::fs::metadata(&nsz).unwrap().len(),
                started.elapsed()
            );
            convert(
                &nsz,
                &back,
                Mode::Decompress,
                Level::Max,
                None,
                &AtomicBool::new(false),
                |_, _| {},
            )
            .unwrap();
            assert!(
                std::fs::read(&nsp).unwrap() == std::fs::read(&back).unwrap(),
                "NSP → NSZ → NSP differs"
            );
            std::fs::remove_file(nsz).unwrap();
            std::fs::remove_file(back).unwrap();
        }
        if let Ok(xci) = std::env::var("USBL_TEST_XCI") {
            let (xcz, back) = (dir.join("usbl-rt.xcz"), dir.join("usbl-rt.xci"));
            let started = std::time::Instant::now();
            convert(
                Path::new(&xci),
                &xcz,
                Mode::Compress,
                Level::Max,
                Some(&keys),
                &AtomicBool::new(false),
                |_, _| {},
            )
            .unwrap();
            println!(
                "XCI → XCZ: {} bytes in {:?}",
                std::fs::metadata(&xcz).unwrap().len(),
                started.elapsed()
            );
            convert(
                &xcz,
                &back,
                Mode::Decompress,
                Level::Max,
                None,
                &AtomicBool::new(false),
                |_, _| {},
            )
            .unwrap();
            let secure = |path: &Path| {
                let source = FileSource::open(path).unwrap();
                partition::read_xci_secure(&source)
                    .unwrap()
                    .into_iter()
                    .map(|e| {
                        (
                            e.name.clone(),
                            source.read_vec(e.offset, e.size as usize).unwrap(),
                        )
                    })
                    .collect::<Vec<_>>()
            };
            assert!(
                secure(Path::new(&xci)) == secure(&back),
                "XCI → XCZ → XCI: the NCAs differ"
            );
            std::fs::remove_file(xcz).unwrap();
            std::fs::remove_file(back).unwrap();
        }
    }
}
