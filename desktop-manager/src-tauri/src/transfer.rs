//! PC → drive: the games' files go to `usbloadernx/games/<game name>/` (the app picks the folder), with a solid NSZ converted to block mode
//! on the way. Everything the console needs is checked before the first byte is written.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use switch_content::convert::Mode;

use crate::art::{self, Kind};

/// FAT32 holds files up to 4 GiB - 1 byte, and the console reads no split files.
const FAT32_MAX: u64 = (4 << 30) - 1;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceFile {
    pub full_path: String,
    /// Path under `usbloadernx/games`, with `/`.
    pub relative: String,
    pub size: u64,
    pub format: String,
    pub ncz_mode: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Copy,
    Convert,
    Skip,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedFile {
    pub source: String,
    pub target: String,
    pub relative: String,
    pub size: u64,
    /// The most it can take on the drive: a solid NSZ/XCZ made again in block mode can grow up to its NCAs' size.
    pub size_at_most: u64,
    pub action: Action,
    /// For `Convert`: block mode for a solid NSZ/XCZ, or compressing an NSP/XCI.
    pub mode: Option<Mode>,
    /// Why this file cannot go to the drive ("fat32Size", "solidXcz"); the transfer does not start while any has one.
    pub problem: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    files: Vec<PlannedFile>,
    /// Bytes to write (a converted NSZ counts with its current size).
    total: u64,
    /// The most the drive receives: a solid NSZ/XCZ counts as big as it can get in block mode; what is compressed on
    /// the way counts as it is (it only shrinks).
    total_at_most: u64,
    free: u64,
    file_system: String,
    /// Where conversions are made on the PC before they are copied, its free space, and what it needs: the biggest
    /// file converted (each temporary file is deleted once copied).
    temp_dir: String,
    temp_free: u64,
    temp_needed: u64,
    /// What stops the whole transfer: "fileSystem", "space", "tempSpace".
    problem: Option<String>,
}

/// Where conversions for the drive are made first.
pub struct Temp<'a> {
    pub dir: &'a Path,
    pub free: u64,
}

pub fn target_of(root: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .filter(|part| !part.is_empty() && *part != "..")
        .fold(root.join("usbloadernx").join("games"), |path, part| {
            path.join(part)
        })
}

/// `compress`: NSP and XCI go to the drive as NSZ and XCZ (block mode), compressed on the way.
pub fn plan(
    root: &Path,
    files: Vec<SourceFile>,
    file_system: String,
    free: u64,
    compress: bool,
    temp: Temp,
) -> Plan {
    let fs = file_system.to_ascii_lowercase();
    let fat32 = fs == "fat32" || fs == "vfat" || fs == "msdos";
    let mut total = 0;
    let mut total_at_most = 0;
    let planned: Vec<PlannedFile> = files
        .into_iter()
        .map(|file| {
            let solid = file.ncz_mode.as_deref() == Some("solid");
            let compressible = compress && (file.format == "nsp" || file.format == "xci");
            let mode = if solid {
                Some(Mode::ToBlock)
            } else if compressible {
                Some(Mode::Compress)
            } else {
                None
            };
            let relative = if compressible {
                with_compressed_extension(&file.relative)
            } else {
                file.relative.clone()
            };
            let target = target_of(root, &relative);
            // A copy as it is is skipped when the same file is there; a compressed one when its result is there.
            let exists = match mode {
                None => std::fs::metadata(&target).is_ok_and(|m| m.len() == file.size),
                Some(Mode::Compress) => target.is_file(),
                Some(_) => false,
            };
            // FAT32's limit can only be checked on what is copied as it is; a compressed file is checked as it is written.
            let problem =
                (fat32 && mode.is_none() && file.size > FAT32_MAX).then(|| "fat32Size".to_owned());
            let action = if exists {
                Action::Skip
            } else if mode.is_some() {
                Action::Convert
            } else {
                Action::Copy
            };
            let size_at_most = if mode == Some(Mode::ToBlock) {
                switch_content::convert::block_size_at_most(Path::new(&file.full_path))
                    .unwrap_or(file.size * 2)
            } else {
                file.size
            };
            if action != Action::Skip {
                total += file.size;
                total_at_most += size_at_most;
            }
            PlannedFile {
                source: file.full_path,
                target: target.to_string_lossy().into_owned(),
                relative,
                size: file.size,
                size_at_most,
                action,
                mode,
                problem,
            }
        })
        .collect();
    // A converted file is made on the PC first: as big as it can get, plus the container's headers.
    let temp_needed = planned
        .iter()
        .filter(|f| f.action == Action::Convert)
        .map(|f| f.size_at_most + f.size_at_most / 50)
        .max()
        .unwrap_or(0);
    // What surely has to fit: what goes as it is, and each solid file as big as it can get. What is compressed on the
    // way is left out (it may fit once compressed).
    let needed = planned
        .iter()
        .filter(|f| f.action != Action::Skip && f.mode != Some(Mode::Compress))
        .map(|f| f.size_at_most)
        .sum::<u64>();
    let problem = if !(fat32 || fs == "exfat") {
        Some("fileSystem".to_owned())
    } else if needed + needed / 100 > free {
        Some("space".to_owned())
    } else if temp_needed > temp.free {
        Some("tempSpace".to_owned())
    } else {
        None
    };
    Plan {
        files: planned,
        total,
        total_at_most,
        free,
        file_system,
        temp_dir: temp.dir.to_string_lossy().into_owned(),
        temp_free: temp.free,
        temp_needed,
        problem,
    }
}

/// "RPG/Game.nsp" → "RPG/Game.nsz", "Game.xci" → "Game.xcz".
fn with_compressed_extension(relative: &str) -> String {
    match relative.rsplit_once('.') {
        Some((stem, ext)) if ext.eq_ignore_ascii_case("nsp") => format!("{stem}.nsz"),
        Some((stem, ext)) if ext.eq_ignore_ascii_case("xci") => format!("{stem}.xcz"),
        _ => relative.to_owned(),
    }
}

/// Deletes these files (paths under `usbloadernx/games`) and the empty folders they leave; then the art of the games
/// that are no longer on the drive.
pub fn remove(root: &Path, relatives: &[String], gone: &[String]) -> Result<Vec<String>, String> {
    let games = root.join("usbloadernx").join("games");
    let mut removed = Vec::new();
    for relative in relatives {
        let file = target_of(root, relative);
        std::fs::remove_file(&file).map_err(|e| format!("{relative}: {e}"))?;
        removed.push(relative.clone());
        let mut folder = file.parent().map(Path::to_path_buf);
        while let Some(dir) = folder {
            if dir == games || !dir.starts_with(&games) || std::fs::remove_dir(&dir).is_err() {
                break;
            }
            folder = dir.parent().map(Path::to_path_buf);
        }
    }
    let arts = art::drive_art_dir(root);
    for id in gone {
        for kind in Kind::ALL {
            let _ = std::fs::remove_file(kind.file(&arts, id));
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_subfolder_and_refuses_what_the_console_cannot_read() {
        let root = Path::new("/drive");
        let file = |relative: &str, size: u64, format: &str, mode: Option<&str>| SourceFile {
            full_path: format!("/pc/{relative}"),
            relative: relative.into(),
            size,
            format: format.into(),
            ncz_mode: mode.map(Into::into),
        };
        let plan = plan(
            root,
            vec![
                file("RPG/Game.nsp", 10, "nsp", None),
                file("Big.xci", 5 << 30, "xci", None),
                file("Solid.xcz", 10, "xcz", Some("solid")),
                file("../Escape.nsz", 10, "nsz", Some("solid")),
            ],
            "FAT32".into(),
            100 << 30,
            false,
            Temp {
                dir: Path::new("/tmp"),
                free: 100 << 30,
            },
        );
        assert!(
            plan.files[0]
                .target
                .ends_with("usbloadernx/games/RPG/Game.nsp")
        );
        assert_eq!(plan.files[1].problem.as_deref(), Some("fat32Size"));
        assert!(plan.files[2].mode == Some(Mode::ToBlock));
        assert!(
            plan.files[3]
                .target
                .ends_with("usbloadernx/games/Escape.nsz")
        );
        assert!(plan.files[3].action == Action::Convert);
        assert!(plan.problem.is_none());
    }
}
