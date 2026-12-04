//! GameTDB art: downloaded to the app's cache (only with the option on), and written to a drive's
//! `usbloadernx/arts/`, where the console Manager reads it. Folders, GameTDB types and extensions are the console's
//! (manager/source/art.cpp), so the same files work in both places.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use switch_content::gametdb;
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Cover,
    Box,
    Spread,
    Cart,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Cover, Kind::Box, Kind::Spread, Kind::Cart];

    fn folder(self) -> &'static str {
        match self {
            Kind::Cover => "cover",
            Kind::Box => "box",
            Kind::Spread => "spread",
            Kind::Cart => "cart",
        }
    }

    fn gametdb(self) -> &'static str {
        match self {
            Kind::Cover => "coverM",
            Kind::Box => "box",
            Kind::Spread => "coverfullM",
            Kind::Cart => "cart",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Kind::Box | Kind::Cart => "png",
            Kind::Cover | Kind::Spread => "jpg",
        }
    }

    pub fn file(self, dir: &Path, application_id: &str) -> PathBuf {
        dir.join(self.folder())
            .join(format!("{application_id}.{}", self.extension()))
    }
}

/// GameTDB release regions are named like this; pt-BR and en-US both prefer the US release, as the console does.
pub const REGION: &str = "USA";
/// A file GameTDB does not have is asked for again after a week.
const RETRY_AFTER: u64 = 7 * 24 * 60 * 60;
const WORKERS: usize = 4;
const MAX_FILE: u64 = 16 << 20;

/// The art folder of a drive: `usbloadernx/arts`, next to `games`; the console Manager reads it from the drive.
pub fn drive_art_dir(root: &Path) -> PathBuf {
    root.join("usbloadernx").join("arts")
}

/// application id → kind → file, the drive's art first, then the cache.
pub fn existing(
    app_ids: &[String],
    drive: Option<&Path>,
    cache: &Path,
) -> HashMap<String, HashMap<Kind, String>> {
    let mut found = HashMap::new();
    for id in app_ids {
        let mut kinds = HashMap::new();
        for kind in Kind::ALL {
            let file = drive
                .map(|d| kind.file(d, id))
                .filter(|f| f.is_file())
                .or_else(|| Some(kind.file(cache, id)).filter(|f| f.is_file()));
            if let Some(file) = file {
                kinds.insert(kind, file.to_string_lossy().into_owned());
            }
        }
        if !kinds.is_empty() {
            found.insert(id.clone(), kinds);
        }
    }
    found
}

#[derive(Default, Serialize, Deserialize)]
struct State {
    /// "<application id>.<kind>" → when GameTDB last had no such file.
    missing: HashMap<String, u64>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtGame {
    pub application_id: String,
    pub names: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Ready {
    application_id: String,
    kind: Kind,
    path: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ArtProgress {
    done: usize,
    total: usize,
}

struct Job {
    application_id: String,
    gametdb_id: String,
    regions: Vec<&'static str>,
    kind: Kind,
}

/// Downloads run on threads; a new request (another drive read) stops the previous one.
pub struct Downloader {
    cache: PathBuf,
    state_path: PathBuf,
    generation: Arc<AtomicU64>,
}

impl Downloader {
    pub fn new(cache: PathBuf) -> Self {
        let state_path = cache.join("art-state.json");
        Self {
            cache,
            state_path,
            generation: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn cache(&self) -> &Path {
        &self.cache
    }

    /// What is neither in the cache nor on the drive, covers first; GameTDB's 404s are not asked again for a week.
    pub fn fetch(&self, app: AppHandle, games: Vec<ArtGame>, drive: Option<PathBuf>) {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let state = load_state(&self.state_path);
        let jobs = missing(&self.cache, &games, drive.as_deref(), &state);
        if jobs.is_empty() {
            return;
        }

        let total = jobs.len();
        let shared = Arc::new(Mutex::new((jobs, 0usize, state)));
        let agent = agent();
        let workers: Vec<_> = (0..WORKERS)
            .map(|_| {
                let (shared, agent, app, cache) = (
                    shared.clone(),
                    agent.clone(),
                    app.clone(),
                    self.cache.clone(),
                );
                let current = self.generation.clone();
                std::thread::spawn(move || {
                    while current.load(Ordering::SeqCst) == generation {
                        let Some(job) = shared.lock().expect("jobs").0.pop_front() else {
                            break;
                        };
                        let result = download(&agent, &cache, &job);
                        let mut guard = shared.lock().expect("jobs");
                        guard.1 += 1;
                        match result {
                            Outcome::Saved(path) => {
                                let _ = app.emit(
                                    "art:ready",
                                    Ready {
                                        application_id: job.application_id,
                                        kind: job.kind,
                                        path,
                                    },
                                );
                            }
                            Outcome::Missing => {
                                guard.2.missing.insert(
                                    format!("{}.{}", job.application_id, job.kind.folder()),
                                    now(),
                                );
                            }
                            Outcome::Failed => {}
                        }
                        let _ = app.emit(
                            "art:progress",
                            ArtProgress {
                                done: guard.1,
                                total,
                            },
                        );
                    }
                })
            })
            .collect();
        let state_path = self.state_path.clone();
        std::thread::spawn(move || {
            for worker in workers {
                let _ = worker.join();
            }
            if let Ok(text) = serde_json::to_string(&shared.lock().expect("jobs").2) {
                let _ = std::fs::write(state_path, text);
            }
        });
    }
}

fn load_state(path: &Path) -> State {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(concat!(
            "USBLoaderNX-DesktopManager/",
            env!("CARGO_PKG_VERSION")
        ))
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into()
}

/// The art `games` lack (in the cache, or on the drive), covers first; GameTDB's 404s are not asked again for a week.
fn missing(cache: &Path, games: &[ArtGame], drive: Option<&Path>, state: &State) -> VecDeque<Job> {
    let time = now();
    let mut jobs = VecDeque::new();
    for kind in Kind::ALL {
        for game in games {
            let names: Vec<&str> = game.names.iter().map(String::as_str).collect();
            let Some(entry) = gametdb::find(&names, REGION) else {
                continue;
            };
            let id = &game.application_id;
            let have =
                kind.file(cache, id).is_file() || drive.is_some_and(|d| kind.file(d, id).is_file());
            let recent = state
                .missing
                .get(&format!("{id}.{}", kind.folder()))
                .is_some_and(|&t| time.saturating_sub(t) < RETRY_AFTER);
            if !have && !recent {
                jobs.push_back(Job {
                    application_id: id.clone(),
                    gametdb_id: entry.id.clone(),
                    regions: gametdb::art_regions(entry, REGION),
                    kind,
                });
            }
        }
    }
    jobs
}

/// Downloads now what `games` lack in the cache, a few at a time, and returns when done: a transfer then writes the
/// art to the drive with the games. Without internet it gives up quickly and the art in the cache goes.
pub fn download_now(app: &AppHandle, cache: &Path, games: &[ArtGame], cancel: &AtomicBool) {
    let state_path = cache.join("art-state.json");
    let state = load_state(&state_path);
    let jobs = Mutex::new(missing(cache, games, None, &state));
    let state = Mutex::new(state);
    let agent = agent();
    std::thread::scope(|scope| {
        for _ in 0..WORKERS {
            scope.spawn(|| {
                while !cancel.load(Ordering::Relaxed) {
                    let Some(job) = jobs.lock().expect("jobs").pop_front() else {
                        break;
                    };
                    match download(&agent, cache, &job) {
                        Outcome::Saved(path) => {
                            let _ = app.emit(
                                "art:ready",
                                Ready {
                                    application_id: job.application_id,
                                    kind: job.kind,
                                    path,
                                },
                            );
                        }
                        Outcome::Missing => {
                            state.lock().expect("state").missing.insert(
                                format!("{}.{}", job.application_id, job.kind.folder()),
                                now(),
                            );
                        }
                        Outcome::Failed => {}
                    }
                }
            });
        }
    });
    if let Ok(text) = serde_json::to_string(&*state.lock().expect("state")) {
        let _ = std::fs::write(state_path, text);
    }
}

enum Outcome {
    Saved(String),
    /// GameTDB answered 404 in every region: remembered for a week.
    Missing,
    /// No network or another error: asked again next time.
    Failed,
}

/// The file in the cache, from the first region GameTDB has it in.
fn download(agent: &ureq::Agent, cache: &Path, job: &Job) -> Outcome {
    let target = job.kind.file(cache, &job.application_id);
    if target
        .parent()
        .is_none_or(|p| std::fs::create_dir_all(p).is_err())
    {
        return Outcome::Failed;
    }
    let mut failed = false;
    for region in &job.regions {
        let url = format!(
            "https://art.gametdb.com/switch/{}/{region}/{}.{}",
            job.kind.gametdb(),
            job.gametdb_id,
            job.kind.extension()
        );
        let mut response = match agent.get(&url).call() {
            Ok(response) => response,
            Err(ureq::Error::StatusCode(404)) => continue,
            Err(_) => {
                failed = true;
                continue;
            }
        };
        let Ok(bytes) = response
            .body_mut()
            .with_config()
            .limit(MAX_FILE)
            .read_to_vec()
        else {
            failed = true;
            continue;
        };
        let partial = target.with_extension("part");
        if std::fs::write(&partial, bytes).is_ok() && std::fs::rename(&partial, &target).is_ok() {
            return Outcome::Saved(target.to_string_lossy().into_owned());
        }
        failed = true;
    }
    if failed {
        Outcome::Failed
    } else {
        Outcome::Missing
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteReport {
    pub written: usize,
    pub already: usize,
}

/// Copies the cached art of these games to the drive's art folder; what is there already stays.
pub fn write_to_drive(
    cache: &Path,
    root: &Path,
    app_ids: &[String],
) -> std::io::Result<WriteReport> {
    let target = drive_art_dir(root);
    let mut report = WriteReport {
        written: 0,
        already: 0,
    };
    for id in app_ids {
        for kind in Kind::ALL {
            let from = kind.file(cache, id);
            let to = kind.file(&target, id);
            if !from.is_file() {
                continue;
            }
            if to.is_file() {
                report.already += 1;
                continue;
            }
            std::fs::create_dir_all(to.parent().expect("art file has a folder"))?;
            let partial = to.with_extension("part");
            // Bytes only: copying permissions too (std::fs::copy) fails on exFAT under WSL and means nothing on FAT.
            std::fs::write(&partial, std::fs::read(&from)?)?;
            std::fs::rename(&partial, &to)?;
            report.written += 1;
        }
    }
    Ok(report)
}

/// The bytes the cached art of these games takes, to check the drive's free space first.
pub fn cached_size(cache: &Path, app_ids: &[String]) -> u64 {
    app_ids
        .iter()
        .flat_map(|id| Kind::ALL.map(|k| k.file(cache, id)))
        .filter_map(|f| std::fs::metadata(f).ok())
        .map(|m| m.len())
        .sum()
}
