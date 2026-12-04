use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use switch_content::Keys;
use switch_content::convert::Mode;
use switch_content::gametdb::{self, Entry};
use switch_content::scan::{self, Game, Library};
use tauri::{App, AppHandle, Emitter, Manager, State};

use crate::art::{self, ArtGame, Downloader, Kind};
use crate::drives::{self, Drive};
use crate::jobs::{self, ArtStep, ConvertItem, ConvertSource, Job, Jobs};
use crate::settings::Settings;
use crate::transfer::{self, Plan, SourceFile};

pub struct AppState {
    settings_path: PathBuf,
    icons_dir: PathBuf,
    /// Conversions for a drive are made here first, then copied to it.
    temp_dir: PathBuf,
    art: Downloader,
    jobs: Jobs,
    inner: Mutex<Inner>,
}

struct Inner {
    settings: Settings,
    keys: Option<Arc<Keys>>,
    keys_error: Option<String>,
}

type CommandResult<T> = Result<T, String>;

/// The Windows build runs from any folder with no install: its files being prepared go next to the program, in a
/// folder of its own (emptied on start), so a portable copy keeps them on its own drive. `None` where that folder
/// cannot be made (a read-only place), and on the other systems.
fn portable_temp() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let dir = std::env::current_exe()
        .ok()?
        .parent()?
        .join("usbloadernx-temp");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

pub fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let settings_path = app.path().app_config_dir()?.join("settings.json");
    let icons_dir = app.path().app_cache_dir()?.join("icons");
    let temp_dir = portable_temp().unwrap_or(app.path().app_cache_dir()?.join("transfer"));
    // Whatever a closed app left behind.
    let _ = std::fs::remove_dir_all(&temp_dir);
    let art = Downloader::new(app.path().app_cache_dir()?.join("art"));
    let settings = Settings::load(&settings_path);
    let mut inner = Inner {
        settings,
        keys: None,
        keys_error: None,
    };
    inner.load_keys();
    app.manage(AppState {
        settings_path,
        icons_dir,
        temp_dir,
        art,
        jobs: Jobs::default(),
        inner: Mutex::new(inner),
    });
    Ok(())
}

impl Inner {
    /// The one chosen in the app; else a `prod.keys` next to the program (a portable copy carries its own); else the
    /// usual `~/.switch/prod.keys`.
    fn keys_path(&self) -> Option<PathBuf> {
        self.settings.keys_path.clone().or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|dir| dir.join("prod.keys")))
                .filter(|path| path.is_file())
                .or_else(Keys::default_path)
        })
    }

    fn load_keys(&mut self) {
        self.keys = None;
        self.keys_error = None;
        let Some(path) = self.keys_path() else { return };
        if !path.is_file() {
            return;
        }
        match Keys::load(&path) {
            Ok(keys) if keys.has_header_key() => self.keys = Some(Arc::new(keys)),
            Ok(_) => self.keys_error = Some("noHeaderKey".into()),
            Err(e) => self.keys_error = Some(e.to_string()),
        }
    }

    fn status(&self) -> KeysStatus {
        KeysStatus {
            path: self.keys_path().map(|p| p.to_string_lossy().into_owned()),
            loaded: self.keys.is_some(),
            error: self.keys_error.clone(),
        }
    }
}

#[tauri::command]
pub async fn list_drives() -> CommandResult<Vec<Drive>> {
    tauri::async_runtime::spawn_blocking(drives::external_drives)
        .await
        .map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeysStatus {
    path: Option<String>,
    loaded: bool,
    error: Option<String>,
}

#[tauri::command]
pub fn keys_status(state: State<AppState>) -> KeysStatus {
    state.inner.lock().expect("state").status()
}

#[tauri::command]
pub fn set_keys_path(state: State<AppState>, path: String) -> CommandResult<KeysStatus> {
    let mut inner = state.inner.lock().expect("state");
    inner.settings.keys_path = Some(PathBuf::from(path));
    inner
        .settings
        .save(&state.settings_path)
        .map_err(|e| e.to_string())?;
    inner.load_keys();
    Ok(inner.status())
}

#[tauri::command]
pub fn get_language(state: State<AppState>) -> Option<String> {
    state.inner.lock().expect("state").settings.language.clone()
}

#[tauri::command]
pub fn set_language(state: State<AppState>, language: String) -> CommandResult<()> {
    let mut inner = state.inner.lock().expect("state");
    inner.settings.language = Some(language);
    inner
        .settings
        .save(&state.settings_path)
        .map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    library: Library,
    /// Application id → icon file in the cache folder.
    icons: HashMap<String, String>,
    /// Application id → its GameTDB entry, from the index in the app (no network).
    gametdb: HashMap<String, Entry>,
    /// Application id → the art there is, on the drive or in the cache.
    art: HashMap<String, HashMap<Kind, String>>,
    /// The folder read is a drive's (it has `usbloadernx/`), so art can be written to it.
    is_drive_root: bool,
}

/// `usbloadernx/arts` of the folder read, when the folder is a drive's root.
fn drive_art(path: &Path) -> Option<PathBuf> {
    path.join("usbloadernx")
        .is_dir()
        .then(|| art::drive_art_dir(path))
}

fn art_games(games: &[Game]) -> Vec<ArtGame> {
    games
        .iter()
        .map(|g| ArtGame {
            application_id: g.application_id.clone(),
            names: g.titles.iter().map(|t| t.name.clone()).collect(),
        })
        .collect()
}

fn allow_art_folder(app: &AppHandle, dir: &Path) {
    if dir.is_dir() {
        let _ = app.asset_protocol_scope().allow_directory(dir, true);
    }
}

/// Icons to the cache, GameTDB entries from the index in the app, and the art there already is.
fn finish(
    app: &AppHandle,
    library: Library,
    icons_dir: &Path,
    cache: &Path,
    drive: Option<&Path>,
) -> Result<ScanResult, String> {
    std::fs::create_dir_all(icons_dir).map_err(|e| e.to_string())?;
    let mut icons = HashMap::new();
    let mut entries = HashMap::new();
    for game in &library.games {
        let names: Vec<&str> = game.titles.iter().map(|t| t.name.as_str()).collect();
        if let Some(entry) = gametdb::find(&names, art::REGION) {
            entries.insert(game.application_id.clone(), entry.clone());
        }
        let Some(icon) = &game.icon else { continue };
        let file = icons_dir.join(format!("{}.jpg", game.application_id));
        if std::fs::write(&file, icon).is_ok() {
            icons.insert(
                game.application_id.clone(),
                file.to_string_lossy().into_owned(),
            );
        }
    }
    if let Some(dir) = drive {
        allow_art_folder(app, dir);
    }
    let ids: Vec<String> = library
        .games
        .iter()
        .map(|g| g.application_id.clone())
        .collect();
    let art = art::existing(&ids, drive, cache);
    Ok(ScanResult {
        library,
        icons,
        gametdb: entries,
        art,
        is_drive_root: drive.is_some(),
    })
}

/// `languages`: NACP language names, in the order the icon is picked.
#[tauri::command]
pub async fn scan(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    languages: Vec<String>,
) -> CommandResult<ScanResult> {
    let keys = state
        .inner
        .lock()
        .expect("state")
        .keys
        .clone()
        .ok_or("noKeys")?;
    let (icons_dir, cache) = (state.icons_dir.clone(), state.art.cache().to_path_buf());
    let worker = app.clone();
    let (result, drive) = tauri::async_runtime::spawn_blocking(move || {
        let languages: Vec<&str> = languages.iter().map(String::as_str).collect();
        let root = PathBuf::from(&path);
        let library = scan::scan(&root, &keys, &languages, |progress| {
            let _ = worker.emit("scan:progress", progress);
        });
        let drive = drive_art(&root);
        finish(&worker, library, &icons_dir, &cache, drive.as_deref()).map(|result| (result, drive))
    })
    .await
    .map_err(|e| e.to_string())??;
    // GameTDB art is part of the app: what is neither on the drive nor in the cache is downloaded after each read.
    state
        .art
        .fetch(app, art_games(&result.library.games), drive);
    Ok(result)
}

/// The Files tab: the files and folders the user added, kept in settings.json.
#[tauri::command]
pub async fn scan_sources(
    app: AppHandle,
    state: State<'_, AppState>,
    languages: Vec<String>,
) -> CommandResult<ScanResult> {
    let (keys, sources) = {
        let inner = state.inner.lock().expect("state");
        (
            inner.keys.clone().ok_or("noKeys")?,
            inner.settings.sources.clone(),
        )
    };
    let (icons_dir, cache) = (state.icons_dir.clone(), state.art.cache().to_path_buf());
    let worker = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let languages: Vec<&str> = languages.iter().map(String::as_str).collect();
        let library = scan::scan_paths(&sources, &keys, &languages, |progress| {
            let _ = worker.emit("sources:progress", progress);
        });
        finish(&worker, library, &icons_dir, &cache, None)
    })
    .await
    .map_err(|e| e.to_string())??;
    state.art.fetch(app, art_games(&result.library.games), None);
    Ok(result)
}

#[tauri::command]
pub fn get_sources(state: State<AppState>) -> Vec<String> {
    state
        .inner
        .lock()
        .expect("state")
        .settings
        .sources
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

/// Adds (`add`) or takes out paths of the Files tab; returns the list as it is now.
#[tauri::command]
pub fn set_sources(
    state: State<AppState>,
    add: Vec<String>,
    remove: Vec<String>,
) -> CommandResult<Vec<String>> {
    let mut inner = state.inner.lock().expect("state");
    let sources = &mut inner.settings.sources;
    sources.retain(|p| !remove.iter().any(|r| Path::new(r) == p));
    for path in add {
        let path = PathBuf::from(path);
        if !sources.contains(&path) {
            sources.push(path);
        }
    }
    let list = sources
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    inner
        .settings
        .save(&state.settings_path)
        .map_err(|e| e.to_string())?;
    Ok(list)
}

#[tauri::command]
pub async fn plan_transfer(
    state: State<'_, AppState>,
    path: String,
    files: Vec<SourceFile>,
    compress: bool,
) -> CommandResult<Plan> {
    let temp_dir = state.temp_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let root = PathBuf::from(&path);
        let file_system = drives::file_system_of(&root).unwrap_or_default();
        let free = drives::free_space(&root).unwrap_or(0);
        let _ = std::fs::create_dir_all(&temp_dir);
        let temp_free = drives::free_space_any(&temp_dir).unwrap_or(0);
        transfer::plan(
            &root,
            files,
            file_system,
            free,
            compress,
            transfer::Temp {
                dir: &temp_dir,
                free: temp_free,
            },
        )
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn plan_convert(
    state: State<AppState>,
    files: Vec<ConvertSource>,
    mode: Mode,
) -> CommandResult<Vec<ConvertItem>> {
    let inner = state.inner.lock().expect("state");
    let output = inner.settings.output_dir.clone().ok_or("noOutputDir")?;
    Ok(jobs::plan_convert(
        files,
        mode,
        &output,
        inner.keys.is_some(),
    ))
}

#[tauri::command]
/// `art`: for a transfer, the games whose art goes to the drive first.
pub fn start_jobs(
    app: AppHandle,
    state: State<AppState>,
    jobs: Vec<Job>,
    art: Option<ArtStep>,
) -> CommandResult<()> {
    let keys = state.inner.lock().expect("state").keys.clone();
    let art = art.map(|step| (step, state.art.cache().to_path_buf()));
    state
        .jobs
        .start(app, jobs, keys, state.temp_dir.clone(), art)
}

#[tauri::command]
pub fn cancel_jobs(state: State<AppState>) {
    state.jobs.cancel();
}

#[tauri::command]
pub fn get_output_dir(state: State<AppState>) -> Option<String> {
    state
        .inner
        .lock()
        .expect("state")
        .settings
        .output_dir
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
}

/// The folder conversions go to; it joins the PC library, so what is converted shows up there.
#[tauri::command]
pub fn set_output_dir(state: State<AppState>, path: String) -> CommandResult<Vec<String>> {
    let mut inner = state.inner.lock().expect("state");
    let dir = PathBuf::from(path);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    inner.settings.output_dir = Some(dir.clone());
    if !inner.settings.sources.contains(&dir) {
        inner.settings.sources.push(dir);
    }
    inner
        .settings
        .save(&state.settings_path)
        .map_err(|e| e.to_string())?;
    Ok(inner
        .settings
        .sources
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect())
}

/// `files`: paths under `usbloadernx/games`; `gone`: games no longer on the drive after it, whose art goes too.
#[tauri::command]
pub async fn remove_games(
    path: String,
    files: Vec<String>,
    gone: Vec<String>,
) -> CommandResult<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || transfer::remove(Path::new(&path), &files, &gone))
        .await
        .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtWritten {
    art: HashMap<String, HashMap<Kind, String>>,
    /// Images written now, and the ones the drive already had.
    written: usize,
    already: usize,
}

/// Downloads the art these games lack, then writes all of it to the drive; says how many images were new.
#[tauri::command]
pub async fn write_art_to_drive(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    games: Vec<ArtGame>,
) -> CommandResult<ArtWritten> {
    let cache = state.art.cache().to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        let root = PathBuf::from(&path);
        let dir = drive_art(&root).ok_or("notDrive")?;
        art::download_now(&app, &cache, &games, &AtomicBool::new(false));
        let ids: Vec<String> = games.iter().map(|g| g.application_id.clone()).collect();
        let needed = art::cached_size(&cache, &ids);
        let free = drives::free_space(&root).unwrap_or(u64::MAX);
        if needed > free {
            return Err("noSpace".to_owned());
        }
        let report = art::write_to_drive(&cache, &root, &ids).map_err(|e| e.to_string())?;
        allow_art_folder(&app, &dir);
        Ok(ArtWritten {
            art: art::existing(&ids, Some(&dir), &cache),
            written: report.written,
            already: report.already,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
