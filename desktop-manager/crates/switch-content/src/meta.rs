//! What the scan reads besides the NCAs: tickets (.tik), content meta (.cnmt), the RomFS of the control NCA and the
//! control.nacp inside it.

use serde::Serialize;

use crate::error::{Error, Result};
use crate::io::{ReadAt, c_str, u16_at, u32_at, u64_at};

pub struct Ticket {
    pub rights_id: [u8; 16],
    pub encrypted_titlekey: [u8; 16],
    pub personalized: bool,
}

pub fn parse_ticket(data: &[u8]) -> Result<Ticket> {
    if data.len() < 4 {
        return Err(Error::Invalid("ticket"));
    }
    // The body follows the signature, whose size depends on its type; each is padded to 0x40.
    let body = match u32_at(data, 0) {
        0x10000 | 0x10003 => 0x240,
        0x10001 | 0x10004 => 0x140,
        0x10002 | 0x10005 => 0x80,
        _ => return Err(Error::Invalid("ticket signature")),
    };
    let ticket = data
        .get(body..body + 0x180)
        .ok_or(Error::Invalid("ticket"))?;
    Ok(Ticket {
        encrypted_titlekey: ticket[0x40..0x50].try_into().expect("16 bytes"),
        personalized: ticket[0x141] != 0,
        rights_id: ticket[0x160..0x170].try_into().expect("16 bytes"),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TitleKind {
    Application,
    Patch,
    AddOn,
    Other,
}

pub struct ContentInfo {
    pub id: [u8; 16],
    pub kind: u8,
}

pub const CONTENT_CONTROL: u8 = 3;

pub struct ContentMeta {
    pub title_id: u64,
    pub version: u32,
    pub kind: TitleKind,
    /// The game a patch or add-on belongs to; the title itself for a game.
    pub application_id: u64,
    pub contents: Vec<ContentInfo>,
}

pub fn parse_cnmt(data: &[u8]) -> Result<ContentMeta> {
    if data.len() < 0x20 {
        return Err(Error::Invalid("cnmt"));
    }
    let title_id = u64_at(data, 0);
    let kind = match data[0xC] {
        0x80 => TitleKind::Application,
        0x81 => TitleKind::Patch,
        0x82 => TitleKind::AddOn,
        _ => TitleKind::Other,
    };
    let extended_size = u16_at(data, 0xE) as usize;
    let count = u16_at(data, 0x10) as usize;
    let application_id = match kind {
        TitleKind::Patch | TitleKind::AddOn if extended_size >= 8 => u64_at(data, 0x20),
        _ => title_id,
    };
    let start = 0x20 + extended_size;
    let table = data
        .get(start..start + count * 0x38)
        .ok_or(Error::Invalid("cnmt contents"))?;
    let contents = table
        .as_chunks::<0x38>()
        .0
        .iter()
        .map(|c| ContentInfo {
            id: c[0x20..0x30].try_into().expect("16 bytes"),
            kind: c[0x36],
        })
        .collect();
    Ok(ContentMeta {
        title_id,
        version: u32_at(data, 8),
        kind,
        application_id,
        contents,
    })
}

/// The files at the root of a RomFS (control.nacp and the icons live there).
pub fn romfs_root_files(romfs: &dyn ReadAt) -> Result<Vec<(String, u64, u64)>> {
    let header = romfs.read_vec(0, 0x50)?;
    let dir_meta = (u64_at(&header, 0x18), u64_at(&header, 0x20));
    let file_meta = (u64_at(&header, 0x38), u64_at(&header, 0x40));
    let data_offset = u64_at(&header, 0x48);
    if dir_meta.1 > 16 << 20 || file_meta.1 > 16 << 20 {
        return Err(Error::Invalid("RomFS"));
    }
    let dirs = romfs.read_vec(dir_meta.0, dir_meta.1 as usize)?;
    let files = romfs.read_vec(file_meta.0, file_meta.1 as usize)?;
    if dirs.len() < 0x18 {
        return Err(Error::Invalid("RomFS"));
    }

    let mut out = Vec::new();
    let mut next = u32_at(&dirs, 0xC);
    while next != u32::MAX && out.len() < 4096 {
        let at = next as usize;
        let entry = files
            .get(at..at + 0x20)
            .ok_or(Error::Invalid("RomFS file"))?;
        let name_size = u32_at(entry, 0x1C) as usize;
        let name = files
            .get(at + 0x20..at + 0x20 + name_size)
            .ok_or(Error::Invalid("RomFS file"))?;
        out.push((
            String::from_utf8_lossy(name).into_owned(),
            data_offset + u64_at(entry, 8),
            u64_at(entry, 0x10),
        ));
        next = u32_at(entry, 4);
    }
    Ok(out)
}

/// The NACP's languages, in its order; the icons are named after them (icon_AmericanEnglish.dat).
pub const LANGUAGES: [&str; 16] = [
    "AmericanEnglish",
    "BritishEnglish",
    "Japanese",
    "French",
    "German",
    "LatinAmericanSpanish",
    "Spanish",
    "Italian",
    "Dutch",
    "CanadianFrench",
    "Portuguese",
    "Russian",
    "Korean",
    "TraditionalChinese",
    "SimplifiedChinese",
    "BrazilianPortuguese",
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Title {
    pub language: &'static str,
    pub name: String,
    pub publisher: String,
}

pub struct Nacp {
    pub titles: Vec<Title>,
    pub display_version: String,
}

pub fn parse_nacp(data: &[u8]) -> Result<Nacp> {
    if data.len() < 0x3070 {
        return Err(Error::Invalid("control.nacp"));
    }
    // Newer games keep the names compressed elsewhere; the plain table is then empty and the caller falls back to
    // the file name.
    let titles = LANGUAGES
        .iter()
        .enumerate()
        .filter_map(|(i, &language)| {
            let entry = &data[i * 0x300..(i + 1) * 0x300];
            let name = c_str(&entry[..0x200]);
            (!name.is_empty()).then(|| Title {
                language,
                name,
                publisher: c_str(&entry[0x200..]),
            })
        })
        .collect();
    Ok(Nacp {
        titles,
        display_version: c_str(&data[0x3060..0x3070]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_patch_cnmt() {
        let mut data = vec![0u8; 0x20 + 0x10 + 0x38 * 2];
        data[0..8].copy_from_slice(&0x0100_0000_0000_0800u64.to_le_bytes());
        data[8..12].copy_from_slice(&65536u32.to_le_bytes());
        data[0xC] = 0x81;
        data[0xE] = 0x10;
        data[0x10] = 2;
        data[0x20..0x28].copy_from_slice(&0x0100_0000_0000_0000u64.to_le_bytes());
        data[0x30 + 0x38 + 0x36] = CONTENT_CONTROL;
        data[0x30 + 0x38 + 0x20] = 0xAB;
        let meta = parse_cnmt(&data).unwrap();
        assert_eq!(meta.kind, TitleKind::Patch);
        assert_eq!(meta.application_id, 0x0100_0000_0000_0000);
        assert_eq!(meta.version, 65536);
        assert_eq!(meta.contents[1].kind, CONTENT_CONTROL);
        assert_eq!(meta.contents[1].id[0], 0xAB);
    }

    #[test]
    fn reads_nacp_names() {
        let mut data = vec![0u8; 0x4000];
        data[15 * 0x300..15 * 0x300 + 4].copy_from_slice(b"Jogo");
        data[15 * 0x300 + 0x200..15 * 0x300 + 0x204].copy_from_slice(b"Casa");
        data[0x3060..0x3065].copy_from_slice(b"1.2.3");
        let nacp = parse_nacp(&data).unwrap();
        assert_eq!(nacp.titles.len(), 1);
        assert_eq!(nacp.titles[0].language, "BrazilianPortuguese");
        assert_eq!(nacp.titles[0].publisher, "Casa");
        assert_eq!(nacp.display_version, "1.2.3");
    }

    #[test]
    fn reads_a_common_ticket() {
        let mut data = vec![0u8; 0x2C0];
        data[0..4].copy_from_slice(&0x10004u32.to_le_bytes());
        data[0x180] = 0x11;
        data[0x2A0] = 0x22;
        let ticket = parse_ticket(&data).unwrap();
        assert_eq!(ticket.encrypted_titlekey[0], 0x11);
        assert_eq!(ticket.rights_id[0], 0x22);
        assert!(!ticket.personalized);
    }
}
