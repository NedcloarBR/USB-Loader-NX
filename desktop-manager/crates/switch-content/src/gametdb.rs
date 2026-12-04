//! GameTDB: which entry a game is, and its data. GameTDB has no title ids, so games are matched by name, through the
//! index the console Manager embeds (manager/romfs/gametdb/index.bin, made by tools/gametdb/build_index.py). Names are
//! normalized exactly as there and in gametdb.cpp.

use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

use serde::Serialize;

const INDEX: &[u8] = include_bytes!("../../../../manager/romfs/gametdb/index.bin");
const INDEX_VERSION: u32 = 2;
/// id, regions, developer, publisher, year, genres, players, modes, ratings, then the titles.
const TITLES_FIELD: usize = 9;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub regions: Vec<String>,
    pub developer: String,
    pub publisher: String,
    pub year: String,
    /// GameTDB's English names ("action", "role-playing"); the app translates them.
    pub genres: Vec<String>,
    pub players: String,
    pub tv: bool,
    pub handheld: bool,
    pub tabletop: bool,
    pub ratings: Vec<(String, String)>,
}

struct Index {
    entries: Vec<Entry>,
    by_name: HashMap<String, Vec<usize>>,
}

fn index() -> &'static Index {
    static INDEX_CELL: OnceLock<Index> = OnceLock::new();
    INDEX_CELL.get_or_init(|| {
        parse(INDEX).unwrap_or(Index {
            entries: Vec::new(),
            by_name: HashMap::new(),
        })
    })
}

fn split(text: &str) -> Vec<String> {
    text.split(',')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn parse(file: &[u8]) -> Option<Index> {
    if file.len() < 12 || &file[..4] != b"UTDB" {
        return None;
    }
    let version = u32::from_le_bytes(file[4..8].try_into().ok()?);
    let size = u32::from_le_bytes(file[8..12].try_into().ok()?) as usize;
    if version != INDEX_VERSION || size > 16 << 20 {
        return None;
    }
    let mut text = String::with_capacity(size);
    flate2::read::ZlibDecoder::new(&file[12..])
        .read_to_string(&mut text)
        .ok()?;

    let mut index = Index {
        entries: Vec::new(),
        by_name: HashMap::new(),
    };
    for line in text.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() <= TITLES_FIELD {
            continue;
        }
        let modes = fields[7];
        index.entries.push(Entry {
            id: fields[0].to_owned(),
            regions: split(fields[1]),
            developer: fields[2].to_owned(),
            publisher: fields[3].to_owned(),
            year: fields[4].to_owned(),
            genres: split(fields[5]),
            players: fields[6].to_owned(),
            tv: modes.contains('t'),
            handheld: modes.contains('h'),
            tabletop: modes.contains('m'),
            ratings: split(fields[8])
                .into_iter()
                .filter_map(|r| r.split_once('=').map(|(a, b)| (a.to_owned(), b.to_owned())))
                .collect(),
        });
        let at = index.entries.len() - 1;
        for title in fields[TITLES_FIELD..].iter().filter(|t| !t.is_empty()) {
            index
                .by_name
                .entry((*title).to_owned())
                .or_default()
                .push(at);
        }
    }
    Some(index)
}

/// Latin letters with marks and what they fold to; the same table as build_index.py and gametdb.cpp.
const FOLD: [(&str, char); 19] = [
    ("àáâãäåāăąÀÁÂÃÄÅĀĂĄ", 'a'),
    ("çćĉċčÇĆĈĊČ", 'c'),
    ("ďđĎĐ", 'd'),
    ("èéêëēĕėęěÈÉÊËĒĔĖĘĚ", 'e'),
    ("ĝğġģĜĞĠĢ", 'g'),
    ("ĥħĤĦ", 'h'),
    ("ìíîïĩīĭįıÌÍÎÏĨĪĬĮ", 'i'),
    ("ĵĴ", 'j'),
    ("ķĶ", 'k'),
    ("ĺļľŀłĹĻĽĿŁ", 'l'),
    ("ñńņňŉÑŃŅŇ", 'n'),
    ("òóôõöøōŏőÒÓÔÕÖØŌŎŐ", 'o'),
    ("ŕŗřŔŖŘ", 'r'),
    ("śŝşšßŚŜŞŠ", 's'),
    ("ţťŧŢŤŦ", 't'),
    ("ùúûüũūŭůűųÙÚÛÜŨŪŬŮŰŲ", 'u'),
    ("ŵŴ", 'w'),
    ("ýÿŷÝŸŶ", 'y'),
    ("źżžŹŻŽ", 'z'),
];

/// Punctuation and symbols outside ASCII, read as spaces; the same ranges as build_index.py and gametdb.cpp.
const SPACE_RANGES: [(u32, u32); 12] = [
    (0x00A0, 0x00BF),
    (0x00D7, 0x00D7),
    (0x00F7, 0x00F7),
    (0x2000, 0x206F),
    (0x2100, 0x214F),
    (0x2190, 0x2BFF),
    (0x3000, 0x303F),
    (0x30FB, 0x30FB),
    (0xFF01, 0xFF0F),
    (0xFF1A, 0xFF20),
    (0xFF3B, 0xFF40),
    (0xFF5B, 0xFF65),
];

/// Lowercase ASCII letters and digits, marks folded, punctuation a single space; other scripts kept.
pub fn normalize(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut pending_space = false;
    let put = |out: &mut String, c: char, pending: &mut bool| {
        if *pending && !out.is_empty() {
            out.push(' ');
        }
        *pending = false;
        out.push(c);
    };
    for c in name.chars() {
        let c = FOLD
            .iter()
            .find(|(marked, _)| marked.contains(c))
            .map_or(c, |&(_, plain)| plain);
        if c.is_ascii() {
            if c.is_ascii_alphanumeric() {
                put(&mut out, c.to_ascii_lowercase(), &mut pending_space);
            } else {
                pending_space = true;
            }
        } else if SPACE_RANGES
            .iter()
            .any(|&(low, high)| (low..=high).contains(&(c as u32)))
        {
            pending_space = true;
        } else {
            put(&mut out, c, &mut pending_space);
        }
    }
    out
}

fn score(entry: &Entry, region: &str) -> i32 {
    let has = |r: &str| entry.regions.iter().any(|x| x == r);
    if has(region) {
        3
    } else if has("ALL") {
        2
    } else {
        i32::from(has("USA"))
    }
}

/// The entry of the first name that matches, the release of `region` ("USA", "EUR", "JPN"…) preferred.
pub fn find(names: &[&str], region: &str) -> Option<&'static Entry> {
    let index = index();
    names.iter().find_map(|name| {
        let found = index.by_name.get(&normalize(name))?;
        found
            .iter()
            .map(|&i| &index.entries[i])
            .max_by_key(|e| score(e, region))
    })
}

/// Art regions to try, in order: a Japanese or Korean exclusive first, then the user's, then US and EN.
pub fn art_regions(entry: &Entry, region: &str) -> Vec<&'static str> {
    let has = |r: &str| entry.regions.iter().any(|x| x == r);
    let mut regions = Vec::new();
    let mut add = |r: &'static str| {
        if !regions.contains(&r) {
            regions.push(r);
        }
    };
    if has("JPN") && !has("USA") && !has("EUR") && !has("ALL") {
        add("JA");
    }
    if has("KOR") && !has("USA") && !has("ALL") {
        add("KO");
    }
    match region {
        "EUR" => add("EN"),
        "JPN" => add("JA"),
        _ => {}
    }
    add("US");
    add("EN");
    regions
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Outputs of build_index.py's normalize for the same names.
    #[test]
    fn normalizes_like_the_index_builder() {
        for (name, expected) in [
            ("Pokémon™ Legends: Arceus", "pokemon legends arceus"),
            (
                "Castlevania: Belmont's Curse",
                "castlevania belmont s curse",
            ),
            ("1-2-Switch", "1 2 switch"),
            (
                "ゼルダの伝説\u{3000}ブレス オブ ザ ワイルド",
                "ゼルダの伝説 ブレス オブ ザ ワイルド",
            ),
            ("Straße × Ñandú", "strase nandu"),
            ("  Super   Mario—Odyssey®  ", "super mario odyssey"),
        ] {
            assert_eq!(normalize(name), expected, "{name}");
        }
    }

    #[test]
    fn finds_the_test_games() {
        for (name, id) in [
            ("1-2-Switch", "AACCA"),
            ("Bayonetta 2", "AE98A"),
            ("Castlevania: Belmont's Curse", "BUBLA"),
            ("DOOM 64", "AUMUA"),
        ] {
            assert_eq!(
                find(&[name], "USA").map(|e| e.id.as_str()),
                Some(id),
                "{name}"
            );
        }
        assert!(find(&["not a game at all"], "USA").is_none());
    }
}
