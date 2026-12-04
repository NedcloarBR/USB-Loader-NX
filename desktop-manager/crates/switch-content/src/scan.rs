//! Reads every dump under a folder and groups what it finds by game: the game itself, its update and its DLC.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::io::{FileSource, Slice, Source, hex};
use crate::keys::Keys;
use crate::meta::{self, ContentMeta, Ticket, Title, TitleKind};
use crate::nca::{Nca, TitleKeys};
use crate::ncz::{self, NczMode};
use crate::partition::{self, Entry};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Nsp,
    Nsz,
    Xci,
    Xcz,
}

impl Format {
    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "nsp" => Some(Self::Nsp),
            "nsz" => Some(Self::Nsz),
            "xci" => Some(Self::Xci),
            "xcz" => Some(Self::Xcz),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileReport {
    /// Relative to the folder scanned, with `/`.
    pub path: String,
    /// Where the file is on this computer.
    pub full_path: String,
    pub size: u64,
    pub format: Format,
    /// Set for NSZ and XCZ: solid mode is not read by the console.
    pub ncz_mode: Option<NczMode>,
    /// Why the file, or part of it, could not be read.
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub title_id: String,
    pub version: u32,
    /// From the NACP (the version players see, "1.2.0"); empty for DLC.
    pub display_version: String,
    pub file: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Warning {
    /// An NSZ or XCZ in solid mode: it has to be converted to block mode.
    SolidNcz { file: usize },
    /// A file of the game could not be read whole.
    FileErrors { file: usize },
    /// An update or DLC whose game is not on the drive.
    MissingGame,
    /// Two copies of the game (two dumps of the same title).
    Duplicate { file: usize },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    pub application_id: String,
    /// Every language the game has a name in; the app picks the one to show.
    pub titles: Vec<Title>,
    pub base: Option<Release>,
    pub update: Option<Release>,
    pub dlc: Vec<Release>,
    pub files: Vec<usize>,
    pub size: u64,
    pub warnings: Vec<Warning>,
    /// Every title of the game (itself, its updates, each DLC) with the files that hold it: one file per copy, so the
    /// app can tell copies apart and pick one of each.
    pub contents: Vec<Content>,
    #[serde(skip)]
    pub icon: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Content {
    pub title_id: String,
    pub kind: TitleKind,
    pub version: u32,
    pub files: Vec<usize>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub root: String,
    pub files: Vec<FileReport>,
    pub games: Vec<Game>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub current: String,
}

/// `usbloadernx/games/` of a drive, or the folder itself when it has no such folder.
pub fn games_folder(root: &Path) -> PathBuf {
    let games = root.join("usbloadernx").join("games");
    if games.is_dir() {
        games
    } else {
        root.to_path_buf()
    }
}

pub fn find_dumps(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![folder.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || name.starts_with('$') || name == "System Volume Information"
            {
                continue;
            }
            match entry.file_type() {
                Ok(t) if t.is_dir() => pending.push(path),
                Ok(t) if t.is_file() && Format::from_path(&path).is_some() => found.push(path),
                _ => {}
            }
        }
    }
    found.sort();
    found
}

/// `languages`: the order to pick the icon in (names from `meta::LANGUAGES`).
pub fn scan(
    root: &Path,
    keys: &Keys,
    languages: &[&str],
    on_progress: impl FnMut(Progress),
) -> Library {
    let folder = games_folder(root);
    let dumps = find_dumps(&folder)
        .into_iter()
        .map(|path| (relative_to(&path, &folder), path))
        .collect();
    scan_dumps(
        folder.to_string_lossy().into_owned(),
        dumps,
        keys,
        languages,
        on_progress,
    )
}

/// The Files tab: files and folders anywhere on the computer. A folder's dumps keep their path under it
/// ("RPG/Game.nsp"), so a transfer puts them in the same subfolder of `usbloadernx/games`; a file is just its name.
pub fn scan_paths(
    sources: &[PathBuf],
    keys: &Keys,
    languages: &[&str],
    on_progress: impl FnMut(Progress),
) -> Library {
    let mut dumps: Vec<(String, PathBuf)> = Vec::new();
    for source in sources {
        if source.is_dir() {
            dumps.extend(
                find_dumps(source)
                    .into_iter()
                    .map(|path| (relative_to(&path, source), path)),
            );
        } else if source.is_file() && Format::from_path(source).is_some() {
            let name = source
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            dumps.push((name, source.clone()));
        }
    }
    dumps.sort_by(|a, b| a.1.cmp(&b.1));
    dumps.dedup_by(|a, b| a.1 == b.1);
    scan_dumps(String::new(), dumps, keys, languages, on_progress)
}

fn relative_to(path: &Path, folder: &Path) -> String {
    path.strip_prefix(folder)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn scan_dumps(
    root: String,
    dumps: Vec<(String, PathBuf)>,
    keys: &Keys,
    languages: &[&str],
    mut on_progress: impl FnMut(Progress),
) -> Library {
    let mut files = Vec::new();
    let mut titles = Vec::new();
    for (index, (relative, path)) in dumps.iter().enumerate() {
        on_progress(Progress {
            done: index,
            total: dumps.len(),
            current: relative.clone(),
        });
        let (report, found) = read_dump(path, relative.clone(), keys, languages);
        titles.extend(found.into_iter().map(|t| (index, t)));
        files.push(report);
    }
    on_progress(Progress {
        done: dumps.len(),
        total: dumps.len(),
        current: String::new(),
    });
    let games = group(&files, titles);
    Library { root, files, games }
}

/// A title found in a dump, with what its control NCA says.
pub struct FoundTitle {
    pub meta: ContentMeta,
    pub control: Option<Control>,
}

pub struct Control {
    pub titles: Vec<Title>,
    pub display_version: String,
    pub icon: Option<Vec<u8>>,
}

pub fn read_dump(
    path: &Path,
    relative: String,
    keys: &Keys,
    languages: &[&str],
) -> (FileReport, Vec<FoundTitle>) {
    let format = Format::from_path(path).expect("found by extension");
    let mut report = FileReport {
        path: relative,
        full_path: path.to_string_lossy().into_owned(),
        size: 0,
        format,
        ncz_mode: None,
        errors: Vec::new(),
    };
    let source = match FileSource::open(path) {
        Ok(source) => source,
        Err(e) => {
            report.errors.push(e.to_string());
            return (report, Vec::new());
        }
    };
    report.size = source.len();
    let entries = match format {
        Format::Nsp | Format::Nsz => partition::read_pfs0(source.as_ref(), 0),
        Format::Xci | Format::Xcz => partition::read_xci_secure(&source),
    };
    let entries = match entries {
        Ok(entries) => entries,
        Err(e) => {
            report.errors.push(e.to_string());
            return (report, Vec::new());
        }
    };
    let container = Container::new(source, entries);
    report.ncz_mode = container.ncz_mode(&mut report.errors);

    let mut found = Vec::new();
    for entry in container
        .entries
        .iter()
        .filter(|e| e.name.ends_with(".cnmt.nca") || e.name.ends_with(".cnmt.ncz"))
    {
        match container.read_title(entry, keys, languages) {
            Ok(title) => found.push(title),
            Err(e) => report.errors.push(format!("{}: {e}", entry.name)),
        }
    }
    if found.is_empty() && report.errors.is_empty() {
        report
            .errors
            .push(Error::Invalid("dump: no content meta").to_string());
    }
    (report, found)
}

struct Container {
    source: Source,
    entries: Vec<Entry>,
    tickets: HashMap<[u8; 16], Ticket>,
}

impl TitleKeys for Container {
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

impl Container {
    fn new(source: Source, entries: Vec<Entry>) -> Self {
        let tickets = entries
            .iter()
            .filter(|e| e.name.ends_with(".tik") && e.size <= 0x1000)
            .filter_map(|e| {
                meta::parse_ticket(&source.read_vec(e.offset, e.size as usize).ok()?).ok()
            })
            .map(|t| (t.rights_id, t))
            .collect();
        Self {
            source,
            entries,
            tickets,
        }
    }

    fn slice(&self, entry: &Entry) -> Result<Source> {
        Slice::of(self.source.clone(), entry.offset, entry.size)
    }

    /// Solid when any NCZ is; an NCZ whose header cannot be read is said, not passed over.
    fn ncz_mode(&self, errors: &mut Vec<String>) -> Option<NczMode> {
        let mut mode = None;
        for entry in self.entries.iter().filter(|e| e.name.ends_with(".ncz")) {
            match self.slice(entry).and_then(|s| ncz::mode(s.as_ref())) {
                Ok(NczMode::Solid) => mode = Some(NczMode::Solid),
                Ok(NczMode::Block) => mode = mode.or(Some(NczMode::Block)),
                Err(e) => errors.push(format!("{}: {e}", entry.name)),
            }
        }
        mode
    }

    fn open_nca(&self, entry: &Entry, keys: &Keys) -> Result<Nca> {
        let source = self.slice(entry)?;
        if entry.name.ends_with(".ncz") {
            Nca::open_ncz(source, keys)
        } else {
            Nca::open(source, keys, self)
        }
    }

    fn find_content(&self, id: &[u8; 16]) -> Option<&Entry> {
        let id = hex(id);
        self.entries.iter().find(|e| {
            e.name.len() >= 32
                && e.name[..32].eq_ignore_ascii_case(&id)
                && (e.name.ends_with(".nca") || e.name.ends_with(".ncz"))
        })
    }

    fn read_title(&self, entry: &Entry, keys: &Keys, languages: &[&str]) -> Result<FoundTitle> {
        let nca = self.open_nca(entry, keys)?;
        let pfs = nca.section(0)?;
        let files = partition::read_pfs0(pfs.as_ref(), 0)?;
        let cnmt = files
            .iter()
            .find(|f| f.name.ends_with(".cnmt"))
            .ok_or(Error::Invalid("meta NCA: no .cnmt"))?;
        let meta = meta::parse_cnmt(&pfs.read_vec(cnmt.offset, cnmt.size.min(1 << 20) as usize)?)?;

        let control = match meta
            .contents
            .iter()
            .find(|c| c.kind == meta::CONTENT_CONTROL)
        {
            Some(content) => {
                let entry = self
                    .find_content(&content.id)
                    .ok_or(Error::Invalid("dump: control NCA missing"))?;
                Some(self.read_control(entry, keys, languages)?)
            }
            None => None,
        };
        Ok(FoundTitle { meta, control })
    }

    fn read_control(&self, entry: &Entry, keys: &Keys, languages: &[&str]) -> Result<Control> {
        let nca = self.open_nca(entry, keys)?;
        let romfs = nca.section(0)?;
        let files = meta::romfs_root_files(romfs.as_ref())?;
        let file = |name: &str| files.iter().find(|(n, _, _)| n == name);
        let (_, offset, size) =
            file("control.nacp").ok_or(Error::Invalid("control NCA: no control.nacp"))?;
        let nacp = meta::parse_nacp(&romfs.read_vec(*offset, (*size).min(0x10000) as usize)?)?;

        let icon = languages
            .iter()
            .chain(meta::LANGUAGES.iter())
            .find_map(|language| file(&format!("icon_{language}.dat")))
            .filter(|(_, _, size)| *size <= 1 << 20)
            .map(|(_, offset, size)| romfs.read_vec(*offset, *size as usize))
            .transpose()?;
        Ok(Control {
            titles: nacp.titles,
            display_version: nacp.display_version,
            icon,
        })
    }
}

fn id(value: u64) -> String {
    format!("{value:016X}")
}

fn group(files: &[FileReport], found: Vec<(usize, FoundTitle)>) -> Vec<Game> {
    let mut games: BTreeMap<u64, Game> = BTreeMap::new();
    // Names and icon from the game's own control, else from its update's.
    let mut name_from_base: HashMap<u64, bool> = HashMap::new();

    for (file, title) in found {
        let meta = &title.meta;
        if meta.kind == TitleKind::Other {
            continue;
        }
        let game = games.entry(meta.application_id).or_insert_with(|| Game {
            application_id: id(meta.application_id),
            titles: Vec::new(),
            base: None,
            update: None,
            dlc: Vec::new(),
            files: Vec::new(),
            size: 0,
            warnings: Vec::new(),
            contents: Vec::new(),
            icon: None,
        });
        let title_id = id(meta.title_id);
        match game
            .contents
            .iter_mut()
            .find(|c| c.title_id == title_id && c.version == meta.version)
        {
            Some(content) if !content.files.contains(&file) => content.files.push(file),
            Some(_) => {}
            None => game.contents.push(Content {
                title_id,
                kind: meta.kind,
                version: meta.version,
                files: vec![file],
            }),
        }
        if !game.files.contains(&file) {
            game.files.push(file);
            game.size += files[file].size;
        }
        let release = Release {
            title_id: id(meta.title_id),
            version: meta.version,
            display_version: title
                .control
                .as_ref()
                .map(|c| c.display_version.clone())
                .unwrap_or_default(),
            file,
        };
        let is_base = meta.kind == TitleKind::Application;
        match meta.kind {
            TitleKind::Application if game.base.is_some() => {
                game.warnings.push(Warning::Duplicate { file })
            }
            TitleKind::Application => game.base = Some(release),
            TitleKind::Patch => {
                if game
                    .update
                    .as_ref()
                    .is_none_or(|u| u.version < release.version)
                {
                    game.update = Some(release);
                }
            }
            TitleKind::AddOn => {
                match game.dlc.iter_mut().find(|d| d.title_id == release.title_id) {
                    Some(dlc) if dlc.version >= release.version => {}
                    Some(dlc) => *dlc = release,
                    None => game.dlc.push(release),
                }
            }
            TitleKind::Other => {}
        }
        if let Some(control) = title.control {
            let from_base = name_from_base
                .get(&meta.application_id)
                .copied()
                .unwrap_or(false);
            if (is_base || !from_base) && (!control.titles.is_empty() || game.titles.is_empty()) {
                game.titles = control.titles;
                game.icon = control.icon.or(game.icon.take());
                name_from_base.insert(meta.application_id, is_base);
            }
        }
    }

    games
        .into_values()
        .map(|mut game| {
            game.dlc.sort_by(|a, b| a.title_id.cmp(&b.title_id));
            if game.base.is_none() {
                game.warnings.push(Warning::MissingGame);
            }
            for &file in &game.files {
                if files[file].ncz_mode == Some(NczMode::Solid) {
                    game.warnings.push(Warning::SolidNcz { file });
                }
                if !files[file].errors.is_empty() {
                    game.warnings.push(Warning::FileErrors { file });
                }
            }
            game
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real dumps, never in the repository: `USBL_TEST_DUMPS=<folder> cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn reads_real_dumps() {
        let folder = std::env::var("USBL_TEST_DUMPS").expect("USBL_TEST_DUMPS");
        let keys = Keys::load(&Keys::default_path().expect("home")).expect("prod.keys");
        let library = scan(Path::new(&folder), &keys, &["BrazilianPortuguese"], |_| {});
        for file in &library.files {
            println!(
                "{} {:?} {:?} {:?}",
                file.path, file.format, file.ncz_mode, file.errors
            );
        }
        for game in &library.games {
            println!(
                "{} {:?} base={:?} update={:?} dlc={} icon={} warnings={:?}",
                game.application_id,
                game.titles.first().map(|t| &t.name),
                game.base.as_ref().map(|r| (r.version, &r.display_version)),
                game.update
                    .as_ref()
                    .map(|r| (r.version, &r.display_version)),
                game.dlc.len(),
                game.icon.as_ref().map_or(0, Vec::len),
                game.warnings
            );
        }
        assert!(library.files.iter().all(|f| f.errors.is_empty()));
        assert!(library.games.iter().all(|g| !g.titles.is_empty()));
    }
}
