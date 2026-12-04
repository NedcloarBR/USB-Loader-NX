use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};

/// The keys read from the user's prod.keys. They never leave this struct: no logging, no serialization.
#[derive(Default)]
pub struct Keys {
    header_key: Option<[u8; 32]>,
    key_area_application: HashMap<u8, [u8; 16]>,
    titlekek: HashMap<u8, [u8; 16]>,
}

impl Keys {
    pub fn load(path: &Path) -> Result<Self> {
        Ok(Self::parse(&std::fs::read_to_string(path)?))
    }

    /// `name = hex` lines, as Lockpick_RCM writes them; anything else is skipped.
    pub fn parse(text: &str) -> Self {
        let mut keys = Self::default();
        for line in text.lines() {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            let name = name.trim().to_ascii_lowercase();
            let Some(bytes) = parse_hex(value.trim()) else {
                continue;
            };
            if name == "header_key" {
                keys.header_key = bytes.try_into().ok();
            } else if let Some(index) = indexed(&name, "key_area_key_application_")
                && let Ok(key) = <[u8; 16]>::try_from(bytes.as_slice())
            {
                keys.key_area_application.insert(index, key);
            } else if let Some(index) = indexed(&name, "titlekek_")
                && let Ok(key) = <[u8; 16]>::try_from(bytes.as_slice())
            {
                keys.titlekek.insert(index, key);
            }
        }
        keys
    }

    /// Where nsz, hactool and the other tools look for it.
    pub fn default_path() -> Option<PathBuf> {
        let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
        Some(PathBuf::from(home).join(".switch").join("prod.keys"))
    }

    pub fn has_header_key(&self) -> bool {
        self.header_key.is_some()
    }

    pub fn header_key(&self) -> Result<&[u8; 32]> {
        self.header_key
            .as_ref()
            .ok_or_else(|| Error::MissingKey("header_key".into()))
    }

    pub fn key_area_application(&self, generation: u8) -> Result<&[u8; 16]> {
        self.key_area_application
            .get(&generation)
            .ok_or_else(|| Error::MissingKey(format!("key_area_key_application_{generation:02x}")))
    }

    pub fn titlekek(&self, generation: u8) -> Result<&[u8; 16]> {
        self.titlekek
            .get(&generation)
            .ok_or_else(|| Error::MissingKey(format!("titlekek_{generation:02x}")))
    }
}

fn indexed(name: &str, prefix: &str) -> Option<u8> {
    u8::from_str_radix(name.strip_prefix(prefix)?, 16).ok()
}

fn parse_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_keys_it_needs() {
        let keys = Keys::parse(
            "header_key = 000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f\n\
             key_area_key_application_0a = ffeeddccbbaa99887766554433221100\n\
             titlekek_00 = 00112233445566778899aabbccddeeff\n\
             junk line\nbad_key = zz",
        );
        assert_eq!(keys.header_key().unwrap()[31], 0x1f);
        assert_eq!(keys.key_area_application(0x0a).unwrap()[0], 0xff);
        assert_eq!(keys.titlekek(0).unwrap()[15], 0xff);
        assert!(matches!(keys.titlekek(1), Err(Error::MissingKey(name)) if name == "titlekek_01"));
    }
}
