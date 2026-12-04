//! One queue for everything that writes big files: copies to a drive (a solid NSZ converted to block mode on the way)
//! and conversions on the PC into the output folder. One job at a time; Cancel stops the current one and the rest.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use switch_content::Keys;
use switch_content::convert::{self, Level, Mode, Stage};
use switch_content::ncz::NczMode;
use switch_content::scan::Format;
use tauri::{AppHandle, Emitter};

use crate::art::{self, ArtGame};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobKind {
    /// To a drive, as it is.
    Copy,
    /// To a drive, a solid NSZ in block mode.
    ToBlock,
    /// On the PC, into the output folder.
    Convert,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub kind: JobKind,
    pub source: String,
    pub target: String,
    /// What the queue shows ("RPG/Game.nsp").
    pub name: String,
    pub size: u64,
    pub mode: Option<Mode>,
    /// How hard to compress (compressing, or solid → block).
    #[serde(default)]
    pub level: Level,
}

/// The art of the games sent to a drive: downloaded if missing and written to its `usbloadernx/arts/` first, so the
/// console shows it even if the transfer is cancelled later.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtStep {
    pub drive: PathBuf,
    pub games: Vec<ArtGame>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertSource {
    pub full_path: String,
    pub size: u64,
    pub format: Format,
    pub ncz_mode: Option<NczMode>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertItem {
    source: String,
    target: String,
    name: String,
    size: u64,
    /// Why it is left out ("notSolid", "notCompressed", "alreadyCompressed", "noKeys").
    skip: Option<&'static str>,
}

/// `<output>/<name>.<new extension>`, with " (2)", " (3)"… when the name is taken (on disk or by another item).
fn unique_target(output: &Path, stem: &str, extension: &str, taken: &mut Vec<PathBuf>) -> PathBuf {
    let mut number = 1;
    loop {
        let name = if number == 1 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem} ({number}).{extension}")
        };
        let path = output.join(name);
        if !path.exists() && !taken.contains(&path) {
            taken.push(path.clone());
            return path;
        }
        number += 1;
    }
}

pub fn plan_convert(
    files: Vec<ConvertSource>,
    mode: Mode,
    output: &Path,
    has_keys: bool,
) -> Vec<ConvertItem> {
    let mut taken = Vec::new();
    files
        .into_iter()
        .map(|file| {
            let path = Path::new(&file.full_path);
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mut skip = mode.skip_reason(file.format, file.ncz_mode);
            if skip.is_none() && mode == Mode::Compress && !has_keys {
                skip = Some("noKeys");
            }
            let target = if skip.is_none() {
                unique_target(output, &stem, mode.extension(file.format), &mut taken)
                    .to_string_lossy()
                    .into_owned()
            } else {
                String::new()
            };
            ConvertItem {
                name: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                source: file.full_path,
                target,
                size: file.size,
                skip,
            }
        })
        .collect()
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    index: usize,
    count: usize,
    kind: JobKind,
    name: String,
    /// The file being read and the one being written, so the app can show the game and the formats.
    source: String,
    target: String,
    mode: Option<Mode>,
    stage: JobStage,
    /// How far this job and the whole queue are, in the same units (a conversion counts twice its size: written,
    /// then read back).
    bytes: u64,
    size: u64,
    done: u64,
    total: u64,
    /// Over the last seconds, in the same units.
    speed: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Converted {
    source: String,
    target: String,
    before: u64,
    after: u64,
    kind: JobKind,
    mode: Option<Mode>,
}

#[derive(Clone, Serialize)]
struct FileDone {
    source: String,
    ok: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Done {
    done: usize,
    /// Every job that finished (copies too), with the sizes before and after.
    converted_files: Vec<Converted>,
    failed: Vec<(String, String)>,
    cancelled: bool,
    /// When cancelled: the file being done then (its partial result is deleted), and how many never started.
    cancelled_at: Option<String>,
    not_started: usize,
    /// Whether any job wrote to a drive (the drives are read again then) or to the output folder.
    to_drive: bool,
    converted: bool,
    /// Art files written to the drive, and why they could not be (no space, the drive gone…).
    art_written: usize,
    art_error: Option<String>,
    /// How long the whole queue took, in seconds, and each kind of step.
    elapsed: u64,
    steps: StepTimes,
}

/// Seconds spent in each kind of step over the whole queue, so the end says where the time went.
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct StepTimes {
    /// Downloading the covers and writing them to the drive.
    art: f64,
    /// Converting or compressing on the PC.
    convert: f64,
    /// Reading the result back to check it.
    verify: f64,
    /// Writing to the drive (a copy, or a file prepared on the PC), the system finishing it included.
    drive: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Art,
    Convert,
    Verify,
    Drive,
}

/// Times the steps as the queue goes through them.
struct StepTimer {
    current: Option<(Step, Instant)>,
    times: StepTimes,
}

impl StepTimer {
    fn enter(&mut self, step: Option<Step>) {
        if self.current.map(|(s, _)| s) == step {
            return;
        }
        if let Some((previous, since)) = self.current.take() {
            let seconds = since.elapsed().as_secs_f64();
            match previous {
                Step::Art => self.times.art += seconds,
                Step::Convert => self.times.convert += seconds,
                Step::Verify => self.times.verify += seconds,
                Step::Drive => self.times.drive += seconds,
            }
        }
        self.current = step.map(|s| (s, Instant::now()));
    }

    /// The step a job's stage belongs to; the system finishing a write belongs to the step it ends.
    fn step_of(&self, kind: JobKind, stage: JobStage) -> Option<Step> {
        match stage {
            JobStage::Art => Some(Step::Art),
            JobStage::Verify => Some(Step::Verify),
            JobStage::Copy => Some(Step::Drive),
            JobStage::Write if kind == JobKind::Copy => Some(Step::Drive),
            JobStage::Write => Some(Step::Convert),
            JobStage::Flush => self.current.map(|(s, _)| s),
        }
    }
}

#[derive(Default)]
pub struct Jobs {
    cancel: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
}

impl Jobs {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// `temp_dir`: where conversions for a drive are made before they are copied to it.
    pub fn start(
        &self,
        app: AppHandle,
        jobs: Vec<Job>,
        keys: Option<Arc<Keys>>,
        temp_dir: PathBuf,
        art: Option<(ArtStep, PathBuf)>,
    ) -> Result<(), String> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Err("busy".into());
        }
        self.cancel.store(false, Ordering::SeqCst);
        let (cancel, running) = (self.cancel.clone(), self.running.clone());
        std::thread::spawn(move || {
            let done = run(
                &app,
                &jobs,
                keys.as_deref(),
                &temp_dir,
                &cancel,
                art.as_ref(),
            );
            running.store(false, Ordering::SeqCst);
            let _ = app.emit("job:done", done);
        });
        Ok(())
    }
}

/// What a job is doing, for the progress it reports.
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum JobStage {
    /// Reading the source and writing (copying, or converting).
    Write,
    /// Waiting for the system to put what was written on the disk.
    Flush,
    /// Reading a converted file back to check it.
    Verify,
    /// Downloading the games' art and writing it to the drive, before the games.
    Art,
    /// Copying a file converted on the PC to the drive.
    Copy,
}

impl From<Stage> for JobStage {
    fn from(stage: Stage) -> Self {
        match stage {
            Stage::Write => JobStage::Write,
            Stage::Flush => JobStage::Flush,
            Stage::Verify => JobStage::Verify,
        }
    }
}

/// How much of the queue a job is, in units of its size: a copy is written once; a conversion is written and read back;
/// a conversion for a drive is also copied to it afterwards.
fn weight(job: &Job) -> u64 {
    match job.kind {
        JobKind::Copy => job.size,
        JobKind::Convert => job.size * 2,
        JobKind::ToBlock => job.size * 3,
    }
}

/// Speed over the last seconds, so the time left follows what the drive does now (a USB drive slows down once its
/// cache is full), not the average since the start.
struct Speed {
    samples: VecDeque<(Instant, u64)>,
}

impl Speed {
    const WINDOW: Duration = Duration::from_secs(10);

    /// Measuring from `done` on.
    fn from(done: u64) -> Self {
        Self {
            samples: VecDeque::from([(Instant::now(), done)]),
        }
    }

    fn update(&mut self, done: u64) -> u64 {
        let now = Instant::now();
        self.samples.push_back((now, done));
        while self.samples.len() > 2
            && self
                .samples
                .front()
                .is_some_and(|(t, _)| now.duration_since(*t) > Self::WINDOW)
        {
            self.samples.pop_front();
        }
        let (since, from) = self.samples.front().copied().unwrap_or((now, done));
        let seconds = now.duration_since(since).as_secs_f64();
        if seconds < 0.5 {
            0
        } else {
            (done.saturating_sub(from) as f64 / seconds) as u64
        }
    }
}

fn run(
    app: &AppHandle,
    jobs: &[Job],
    keys: Option<&Keys>,
    temp_dir: &Path,
    cancel: &AtomicBool,
    art: Option<&(ArtStep, PathBuf)>,
) -> Done {
    let total: u64 = jobs.iter().map(weight).sum();
    let started = Instant::now();
    let mut result = Done {
        done: 0,
        converted_files: Vec::new(),
        failed: Vec::new(),
        cancelled: false,
        cancelled_at: None,
        not_started: 0,
        to_drive: art.is_some() || jobs.iter().any(|j| j.kind != JobKind::Convert),
        converted: jobs.iter().any(|j| j.kind == JobKind::Convert),
        art_written: 0,
        art_error: None,
        elapsed: 0,
        steps: StepTimes::default(),
    };
    let mut timer = StepTimer {
        current: None,
        times: StepTimes::default(),
    };
    if let Some((step, cache)) = art {
        timer.enter(Some(Step::Art));
        let _ = app.emit(
            "job:progress",
            Progress {
                index: 0,
                count: jobs.len(),
                kind: JobKind::Copy,
                name: String::new(),
                source: String::new(),
                target: step.drive.to_string_lossy().into_owned(),
                mode: None,
                stage: JobStage::Art,
                bytes: 0,
                size: 0,
                done: 0,
                total,
                speed: 0,
            },
        );
        art::download_now(app, cache, &step.games, cancel);
        let ids: Vec<String> = step
            .games
            .iter()
            .map(|g| g.application_id.clone())
            .collect();
        match art::write_to_drive(cache, &step.drive, &ids) {
            Ok(report) => result.art_written = report.written + report.already,
            Err(error) => result.art_error = Some(error.to_string()),
        }
    }
    let mut done = 0u64;
    let mut speed = Speed::from(0);
    let mut last_emit = Instant::now();
    let mut last_stage = None;
    for (index, job) in jobs.iter().enumerate() {
        let job_weight = weight(job);
        let mut report = |stage: JobStage, progress: u64, force: bool| {
            // A new stage shows at once and its speed is measured on its own: checking on the PC runs at hundreds of
            // MB/s, a USB drive at tens, and the time left would follow the wrong one.
            let new_stage = last_stage != Some(stage);
            timer.enter(timer.step_of(job.kind, stage));
            if new_stage {
                last_stage = Some(stage);
                speed = Speed::from(done + progress.min(job_weight));
            }
            if force || new_stage || last_emit.elapsed().as_millis() >= 250 {
                last_emit = Instant::now();
                let progress = progress.min(job_weight);
                let _ = app.emit(
                    "job:progress",
                    Progress {
                        index,
                        count: jobs.len(),
                        kind: job.kind,
                        name: job.name.clone(),
                        source: job.source.clone(),
                        target: job.target.clone(),
                        mode: job.mode,
                        stage,
                        bytes: progress,
                        size: job_weight,
                        done: done + progress,
                        total,
                        speed: speed.update(done + progress),
                    },
                );
            }
        };
        report(JobStage::Write, 0, true);
        let target = PathBuf::from(&job.target);
        let partial = PathBuf::from(format!("{}.part", job.target));
        // A conversion for a drive is made on the PC first (fast to write and to read back), then copied over in one go.
        let temp = temp_dir.join(format!(
            "{index}-{}",
            target
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        ));
        // A bug in one job fails that job (its partial files are deleted) instead of leaving the queue hanging.
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            target
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .map_err(|e| e.to_string())
                .and_then(|()| match job.kind {
                    JobKind::Copy => {
                        copy(Path::new(&job.source), &partial, cancel, |stage, bytes| {
                            report(stage, bytes, false)
                        })
                    }
                    JobKind::Convert => convert::convert(
                        Path::new(&job.source),
                        &partial,
                        job.mode.unwrap_or(Mode::ToBlock),
                        job.level,
                        keys,
                        cancel,
                        |stage, progress| report(stage.into(), progress, false),
                    )
                    .map_err(|e| e.to_string()),
                    JobKind::ToBlock => std::fs::create_dir_all(temp_dir)
                        .map_err(|e| e.to_string())
                        .and_then(|()| {
                            convert::convert(
                                Path::new(&job.source),
                                &temp,
                                job.mode.unwrap_or(Mode::ToBlock),
                                job.level,
                                keys,
                                cancel,
                                |stage, progress| report(stage.into(), progress, false),
                            )
                            .map_err(|e| e.to_string())
                        })
                        .and_then(|()| {
                            let converted = std::fs::metadata(&temp).map_or(1, |m| m.len()).max(1);
                            copy(&temp, &partial, cancel, |stage, bytes| {
                                let stage = if stage == JobStage::Write {
                                    JobStage::Copy
                                } else {
                                    stage
                                };
                                // In u128: a 12 GB file times its size passes u64.
                                let scaled = u128::from(bytes) * u128::from(job.size)
                                    / u128::from(converted);
                                report(
                                    stage,
                                    job.size * 2 + u64::try_from(scaled).unwrap_or(job.size),
                                    false,
                                );
                            })
                        }),
                })
                .and_then(|()| std::fs::rename(&partial, &target).map_err(|e| e.to_string()))
        }))
        .unwrap_or_else(|_| Err("internal error".into()));
        let _ = std::fs::remove_file(&temp);
        done += job_weight;
        // Each file as it ends, so the lists mark a game on the drive while the rest of the queue runs.
        let _ = app.emit(
            "job:file",
            FileDone {
                source: job.source.clone(),
                ok: outcome.is_ok(),
            },
        );
        match outcome {
            Ok(()) => {
                result.done += 1;
                let after = std::fs::metadata(&target).map_or(job.size, |m| m.len());
                result.converted_files.push(Converted {
                    source: job.source.clone(),
                    target: job.target.clone(),
                    before: job.size,
                    after,
                    kind: job.kind,
                    mode: job.mode,
                });
            }
            Err(error) => {
                let _ = std::fs::remove_file(&partial);
                if cancel.load(Ordering::SeqCst) {
                    result.cancelled = true;
                    result.cancelled_at = Some(job.source.clone());
                    result.not_started = jobs.len() - index - 1;
                    break;
                }
                result.failed.push((job.name.clone(), error));
            }
        }
    }
    timer.enter(None);
    result.elapsed = started.elapsed().as_secs();
    result.steps = timer.times;
    result
}

/// The whole size is reserved first, so exFAT and FAT32 give the file one run of clusters (the console reads a
/// fragmented file more slowly); then 8 MB at a time; then the system is waited on to put it on the drive.
fn copy(
    source: &Path,
    target: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(JobStage, u64),
) -> Result<(), String> {
    let mut input = File::open(source).map_err(|e| e.to_string())?;
    let size = input.metadata().map_err(|e| e.to_string())?.len();
    let mut output = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(target)
        .map_err(|e| e.to_string())?;
    progress(JobStage::Write, 0);
    output.set_len(size).map_err(|e| e.to_string())?;
    let mut buffer = vec![0u8; 8 << 20];
    let mut written = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let read = input.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        output
            .write_all(&buffer[..read])
            .map_err(|e| e.to_string())?;
        written += read as u64;
        progress(JobStage::Write, written);
    }
    if written != size {
        return Err("the file changed while it was copied".into());
    }
    progress(JobStage::Flush, written);
    output.sync_all().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_results_and_skips_what_does_not_apply() {
        let dir = std::env::temp_dir().join(format!("usbl-plan-{}", std::process::id()));
        let file = |path: &str, format, mode| ConvertSource {
            full_path: path.into(),
            size: 1,
            format,
            ncz_mode: mode,
        };
        let items = plan_convert(
            vec![
                file("/pc/Game.nsp", Format::Nsp, None),
                file("/pc/other/Game.nsp", Format::Nsp, None),
                file("/pc/Done.nsz", Format::Nsz, Some(NczMode::Block)),
            ],
            Mode::Compress,
            &dir,
            true,
        );
        assert!(items[0].target.ends_with("Game.nsz"));
        assert!(items[1].target.ends_with("Game (2).nsz"));
        assert_eq!(items[2].skip, Some("alreadyCompressed"));
        assert_eq!(
            plan_convert(
                vec![file("/pc/A.xci", Format::Xci, None)],
                Mode::Compress,
                &dir,
                false
            )[0]
            .skip,
            Some("noKeys")
        );
    }
}
