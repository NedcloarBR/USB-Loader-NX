//! PFS0 (NSP, NSZ and the inside of NCA sections) and HFS0 (the partitions of an XCI): a header, a table of entries,
//! a string table with the names, then the files.

use crate::error::{Error, Result};
use crate::io::{ReadAt, Source, u32_at, u64_at};

#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    /// From the start of the source the partition was read from.
    pub offset: u64,
    pub size: u64,
}

const MAX_ENTRIES: u32 = 0x10000;
const MAX_STRINGS: u32 = 0x100000;

pub fn read_pfs0(source: &dyn ReadAt, offset: u64) -> Result<Vec<Entry>> {
    read(source, offset, b"PFS0", 0x18)
}

pub fn read_hfs0(source: &dyn ReadAt, offset: u64) -> Result<Vec<Entry>> {
    read(source, offset, b"HFS0", 0x40)
}

fn read(
    source: &dyn ReadAt,
    offset: u64,
    magic: &[u8; 4],
    entry_size: usize,
) -> Result<Vec<Entry>> {
    let what = if magic == b"PFS0" { "PFS0" } else { "HFS0" };
    let header = source.read_vec(offset, 0x10)?;
    if &header[..4] != magic {
        return Err(Error::Invalid(what));
    }
    let count = u32_at(&header, 4);
    let strings_size = u32_at(&header, 8);
    if count > MAX_ENTRIES || strings_size > MAX_STRINGS {
        return Err(Error::Invalid(what));
    }
    let table_size = count as usize * entry_size;
    let table = source.read_vec(offset + 0x10, table_size + strings_size as usize)?;
    let (entries, strings) = table.split_at(table_size);
    let data_start = offset + 0x10 + table.len() as u64;

    entries
        .chunks_exact(entry_size)
        .map(|raw| {
            let name_offset = u32_at(raw, 0x10) as usize;
            let name = strings.get(name_offset..).ok_or(Error::Invalid(what))?;
            let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
            Ok(Entry {
                name: String::from_utf8_lossy(&name[..end]).into_owned(),
                offset: data_start
                    .checked_add(u64_at(raw, 0))
                    .ok_or(Error::Invalid(what))?,
                size: u64_at(raw, 8),
            })
        })
        .collect()
}

/// The `secure` partition of an XCI or XCZ, where the game's NCAs are.
pub fn read_xci_secure(source: &Source) -> Result<Vec<Entry>> {
    // Some dumpers put the 0x1000-byte card key area before the header.
    for header_offset in [0u64, 0x1000] {
        let Ok(header) = source.read_vec(header_offset, 0x200) else {
            continue;
        };
        if &header[0x100..0x104] != b"HEAD" {
            continue;
        }
        let root_offset = header_offset + u64_at(&header, 0x130);
        let root = read_hfs0(source.as_ref(), root_offset)?;
        let secure = root
            .iter()
            .find(|e| e.name == "secure")
            .ok_or(Error::Invalid("XCI: no secure partition"))?;
        return read_hfs0(source.as_ref(), secure.offset);
    }
    Err(Error::Invalid("XCI header"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::io::Memory;

    /// A PFS0 or HFS0 holding the given files, as the tests need them.
    pub fn build(magic: &[u8; 4], entry_size: usize, files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut strings = Vec::<u8>::new();
        let mut table = Vec::<u8>::new();
        let mut data = Vec::<u8>::new();
        for (name, content) in files {
            let mut entry = vec![0u8; entry_size];
            entry[0..8].copy_from_slice(&(data.len() as u64).to_le_bytes());
            entry[8..16].copy_from_slice(&(content.len() as u64).to_le_bytes());
            entry[16..20].copy_from_slice(&(strings.len() as u32).to_le_bytes());
            table.extend(entry);
            strings.extend(name.as_bytes());
            strings.push(0);
            data.extend(*content);
        }
        while !strings.len().is_multiple_of(0x20) {
            strings.push(0);
        }
        let mut out = magic.to_vec();
        out.extend((files.len() as u32).to_le_bytes());
        out.extend((strings.len() as u32).to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend(table);
        out.extend(strings);
        out.extend(data);
        out
    }

    #[test]
    fn lists_pfs0_files() {
        let bytes = build(b"PFS0", 0x18, &[("a.nca", b"hello"), ("b.tik", b"xy")]);
        let entries = read_pfs0(&Memory(bytes.clone()), 0).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].name, "b.tik");
        let start = entries[0].offset as usize;
        assert_eq!(&bytes[start..start + 5], b"hello");
    }

    #[test]
    fn finds_the_secure_partition_after_a_key_area() {
        let secure = build(b"HFS0", 0x40, &[("x.nca", b"game")]);
        let root = build(b"HFS0", 0x40, &[("update", b""), ("secure", &secure)]);
        let mut image = vec![0u8; 0x1000 + 0x200];
        image[0x1100..0x1104].copy_from_slice(b"HEAD");
        image[0x1130..0x1138].copy_from_slice(&0x200u64.to_le_bytes());
        image.extend(root);
        let source: Source = std::sync::Arc::new(Memory(image.clone()));
        let entries = read_xci_secure(&source).unwrap();
        assert_eq!(entries[0].name, "x.nca");
        let start = entries[0].offset as usize;
        assert_eq!(&image[start..start + 4], b"game");
    }

    #[test]
    fn rejects_a_wrong_magic() {
        assert!(read_pfs0(&Memory(vec![0; 0x20]), 0).is_err());
    }
}
