//! A job without any UI: what the form holds, whether it can start, the `job.run` parameters it
//! becomes, and the state of the run. The app reads its text boxes into a [`JobForm`], does the
//! blocking work on its own threads, and reports back through the transitions here.

mod open;
mod plan;
mod saved;
mod start;
mod tempo;

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use vopre_env::{CancelToken, DataDir, Progress};
use vopre_protocol::{
    JobMode, JobProgress, JobResult, JobRunParams, Localized, ModelCatalog, SepStep,
    SongsDeleteParams, SongsDeleteResult, Source, Stage,
};
use vopre_sidecar::RequestId;

use crate::closing::Work;
use crate::engine;
use crate::job_steps::{JobSteps, PlanSpec};
use crate::settings::{JobOptions, MAX_GPU_LIMIT_PCT, MIN_GPU_LIMIT_PCT};
use crate::stages::MessageRotator;

pub use self::open::{Cleaning, OpenSong, RedoForm, SongUse};
use self::open::{CleaningNow, Opened};
pub use self::saved::{InfoRequest, Saved, SavedSong};
pub use self::start::{FirstStep, Job, JobKind, JobTitle, StartBlocker, StartPage};
pub use self::tempo::{TempoButton, TempoButtons, TempoFactor, TempoOff};

/// Seconds a rotating message stays before the next one.
const MESSAGE_SECONDS: u64 = 4;
const AUDIO_EXTENSIONS: [&str; 3] = ["wav", "flac", "mp3"];

/// What a job uses a model for, shown in "Models for this job" and "Models this uses".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelRole {
    Step(SepStep),
    Transcription,
    HarmonyTranscription,
    BeatDetection,
    SepLists,
    LyricAlign,
    LyricAsr,
    LyricG2p,
    Duet,
    Shared,
}

impl From<vopre_protocol::CatalogRole> for ModelRole {
    fn from(role: vopre_protocol::CatalogRole) -> Self {
        match role {
            vopre_protocol::CatalogRole::Vocals => Self::Step(SepStep::Vocals),
            vopre_protocol::CatalogRole::Karaoke => Self::Step(SepStep::Karaoke),
            vopre_protocol::CatalogRole::Dereverb => Self::Step(SepStep::Dereverb),
            vopre_protocol::CatalogRole::Transcription => Self::Transcription,
            vopre_protocol::CatalogRole::HarmonyTranscription => Self::HarmonyTranscription,
            vopre_protocol::CatalogRole::BeatDetection => Self::BeatDetection,
            vopre_protocol::CatalogRole::SepLists => Self::SepLists,
            vopre_protocol::CatalogRole::LyricAlign => Self::LyricAlign,
            vopre_protocol::CatalogRole::LyricAsr => Self::LyricAsr,
            vopre_protocol::CatalogRole::LyricG2p => Self::LyricG2p,
            vopre_protocol::CatalogRole::Duet => Self::Duet,
            vopre_protocol::CatalogRole::Shared => Self::Shared,
        }
    }
}

/// The text the user typed on the Create pages. (The tempo is not here: it goes to
/// [`JobOptions::bpm`] as it changes.) A link counts while no file is picked in its place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JobForm {
    pub url: String,
    /// The official instrumental as a YouTube link; empty when there is none.
    pub inst_url: String,
    pub lyrics: String,
}

/// Why the source (or the official instrumental) can't be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceError {
    /// Neither a link nor a file.
    NeedSource,
    FileGone,
    BadUrl,
    /// No song is open to redo.
    NeedSong,
    InstBadUrl,
    /// The file picked as the official instrumental is gone.
    InstFileGone,
    /// The picked file isn't audio we can read.
    Unsupported,
}

/// Why a run failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobError {
    /// Downloading the missing models failed.
    Download {
        detail: String,
    },
    /// The sidecar still misses models, and downloading them can't help.
    ModelsMissing,
    /// The sidecar is running another job.
    Busy,
    EngineExited,
    /// A failure the sidecar explains to the user, in every language.
    Explained {
        messages: Localized,
        traceback: Option<String>,
    },
    /// Anything else the sidecar reported, in its own words.
    Engine {
        message: String,
        traceback: Option<String>,
    },
}

impl JobError {
    /// The technical text behind the message, shown on request.
    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Download { detail } => Some(detail),
            Self::Explained { traceback, .. } | Self::Engine { traceback, .. } => {
                traceback.as_deref()
            }
            _ => None,
        }
    }
}

impl From<vopre_sidecar::Error> for JobError {
    fn from(err: vopre_sidecar::Error) -> Self {
        match err {
            vopre_sidecar::Error::Busy => Self::Busy,
            vopre_sidecar::Error::Exited => Self::EngineExited,
            err => {
                let traceback = err.traceback().map(str::to_string);
                match err.messages() {
                    Some(messages) => Self::Explained {
                        messages,
                        traceback,
                    },
                    None => Self::Engine {
                        message: err.user_text(),
                        traceback,
                    },
                }
            }
        }
    }
}

pub enum Run {
    Idle,
    Downloading {
        ids: Vec<String>,
        what: String,
        done: u64,
        total: u64,
        cancel: CancelToken,
    },
    Running {
        id: RequestId,
        stage: Option<Stage>,
        fraction: f64,
        steps: JobSteps,
        started: Instant,
        cancelling: bool,
    },
    Done {
        result: Box<JobResult>,
        elapsed: Duration,
    },
    Cancelled {
        after: Option<Stage>,
        /// Stopped while downloading models, before processing.
        download: bool,
    },
    Failed(JobError),
}

/// What [`JobModel::cancel`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cancel {
    /// Nothing is running, or it is being cancelled already.
    Nothing,
    Download,
    /// The caller must cancel this request.
    Request(RequestId),
}

/// Models that aren't downloaded, and what getting them costs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MissingModels {
    pub ids: Vec<String>,
    pub bytes: u64,
    /// How many of them have no known size.
    pub unknown: usize,
}

/// Is this a URL we can hand to the downloader?
pub fn is_web_link(text: &str) -> bool {
    let text = text.trim();
    (text.starts_with("https://") || text.starts_with("http://")) && text.len() > "https://".len()
}

pub fn is_supported_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// The first of the dropped `paths` that is audio we can read; `None` without any paths.
fn first_audio(paths: Vec<PathBuf>) -> Option<Result<PathBuf, SourceError>> {
    if paths.is_empty() {
        return None;
    }
    // A folder can be named like a song.
    let audio = paths
        .into_iter()
        .find(|path| is_supported_audio(path) && !path.is_dir());
    Some(audio.ok_or(SourceError::Unsupported))
}

/// The local files and folders among dropped `file:` URLs.
pub fn local_paths(uris: &[String]) -> Vec<PathBuf> {
    uris.iter()
        .filter_map(|uri| url::Url::parse(uri).ok())
        .filter(|url| url.scheme() == "file")
        .filter_map(|url| url.to_file_path().ok())
        .collect()
}

pub fn format_bpm(bpm: f64) -> String {
    if bpm.fract() == 0.0 {
        format!("{bpm:.0}")
    } else {
        format!("{bpm}")
    }
}

pub struct JobModel {
    pub options: JobOptions,
    pub use_gpu: bool,
    pub gpu_limit_pct: u32,
    /// The song as a file. Without one it comes from the link in the [`JobForm`].
    file: Option<PathBuf>,
    /// The official instrumental as a file, in place of its link. With neither, a new song is
    /// made without one.
    inst_file: Option<PathBuf>,
    /// One-off output base folder chosen for this job; overrides `options.output_dir`.
    output_dir_override: Option<PathBuf>,
    /// Model ids not downloaded yet (checked on start and after each download).
    pub missing: HashSet<String>,
    /// Exact download sizes where known without the network (`vopre_env::known_sizes`).
    pub known_sizes: BTreeMap<String, u64>,
    pub rotator: MessageRotator,
    run: Run,
    ticks: u64,
    /// The job in `run`, kept after its end until the result is dismissed.
    job: Option<Job>,
    deleting: Option<OpenSong>,
    cleaning: Option<CleaningNow>,
    /// The engine process is gone. The next one gets a new model.
    engine_stopped: bool,
    /// The song that is open on its own page.
    open: Option<Opened>,
    /// The summaries of this session's jobs, by song.
    summaries: Vec<(OpenSong, Localized)>,
    /// Counts the changes in the forms.
    form_revision: u64,
    /// `form_revision` when the last job and the last library download ended.
    run_ended_at: u64,
    download_ended_at: u64,
    /// The library download ended after the job: the two above are often equal.
    download_ended_last: bool,
    last_info_id: u64,
}

impl JobModel {
    pub fn new(options: JobOptions, use_gpu: bool, gpu_limit_pct: u32) -> Self {
        Self {
            options,
            use_gpu,
            gpu_limit_pct,
            file: None,
            inst_file: None,
            output_dir_override: None,
            missing: HashSet::new(),
            known_sizes: BTreeMap::new(),
            rotator: MessageRotator::default(),
            run: Run::Idle,
            ticks: 0,
            job: None,
            deleting: None,
            cleaning: None,
            engine_stopped: false,
            open: None,
            summaries: Vec::new(),
            form_revision: 0,
            run_ended_at: 0,
            download_ended_at: 0,
            download_ended_last: false,
            last_info_id: 0,
        }
    }

    // -- options ------------------------------------------------------------------------

    /// Apply `edit`; returns whether anything changed.
    pub fn edit_options(&mut self, edit: impl FnOnce(&mut JobOptions)) -> bool {
        let before = self.options.clone();
        edit(&mut self.options);
        if self.options.for_jobs() != before.for_jobs() {
            self.form_changed();
        }
        self.options != before
    }

    /// Something in a form that counts for the next job changed: on the pages with a Start button
    /// the last result gives way. The changes made through this model count by themselves; call
    /// it for a text edit in [`JobForm`].
    pub fn form_changed(&mut self) {
        self.form_revision += 1;
    }

    /// Nothing in the forms changed since the last job ended.
    pub(crate) fn run_result_is_fresh(&self) -> bool {
        self.run_ended_at == self.form_revision
    }

    /// A download of the model library ended, so its result is newer than the forms and than how
    /// the last job ended.
    pub fn library_download_ended(&mut self) {
        self.download_ended_at = self.form_revision;
        self.download_ended_last = true;
    }

    pub(crate) fn download_result_is_fresh(&self) -> bool {
        self.download_ended_at == self.form_revision
    }

    /// The last library download ended after the last job.
    pub(crate) fn download_ended_last(&self) -> bool {
        self.download_ended_last
    }

    /// Returns whether anything changed.
    pub fn set_compute(&mut self, use_gpu: bool, gpu_limit_pct: u32) -> bool {
        let clamped = gpu_limit_pct.clamp(MIN_GPU_LIMIT_PCT, MAX_GPU_LIMIT_PCT);
        let change = self.use_gpu != use_gpu || self.gpu_limit_pct != clamped;
        self.use_gpu = use_gpu;
        self.gpu_limit_pct = clamped;
        change
    }

    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    pub fn inst_file(&self) -> Option<&Path> {
        self.inst_file.as_deref()
    }

    pub fn output_dir_override(&self) -> Option<&Path> {
        self.output_dir_override.as_deref()
    }

    /// Override the output base folder for this run only; returns whether anything changed.
    pub fn set_output_dir_override(&mut self, dir: Option<PathBuf>) -> bool {
        if self.output_dir_override == dir {
            return false;
        }
        self.output_dir_override = dir;
        self.form_changed();
        true
    }

    pub fn effective_output_dir(&self) -> Option<PathBuf> {
        self.output_dir_override
            .clone()
            .or_else(|| self.options.output_dir.clone())
    }

    // -- models -------------------------------------------------------------------------

    /// Check which models are on disk.
    pub fn refresh_models(&mut self, data: &DataDir, catalog: &ModelCatalog) {
        let all: Vec<&str> = catalog.models.keys().map(String::as_str).collect();
        self.missing = vopre_env::missing_models(data, catalog, &all)
            .into_iter()
            .map(|id| id.to_string())
            .collect();
        self.known_sizes = vopre_env::known_sizes(data, catalog, &all);
    }

    /// The models among `ids` that aren't downloaded.
    pub fn missing_among<'a>(
        &self,
        catalog: &ModelCatalog,
        ids: impl IntoIterator<Item = &'a String>,
    ) -> MissingModels {
        let ids: Vec<String> = ids
            .into_iter()
            .filter(|id| self.missing.contains(*id))
            .cloned()
            .collect();
        let (bytes, unknown) = engine::download_bytes(catalog, &ids, &self.known_sizes);
        MissingModels {
            ids,
            bytes,
            unknown,
        }
    }

    fn form_params(
        &self,
        mode: JobMode,
        catalog: &ModelCatalog,
        form: &JobForm,
        source: Source,
    ) -> JobRunParams {
        self.params_for(catalog, mode, &self.options, &form.lyrics, source)
    }

    // -- source -------------------------------------------------------------------------

    /// Use `path` as the song in place of the link, if it is audio we can read; also during a job.
    pub fn pick_file(&mut self, path: PathBuf) -> Result<(), SourceError> {
        if !is_supported_audio(&path) {
            return Err(SourceError::Unsupported);
        }
        self.file = Some(path);
        self.form_changed();
        Ok(())
    }

    /// Back to the link. Returns whether there was a file.
    pub fn clear_file(&mut self) -> bool {
        let had = self.file.take().is_some();
        if had {
            self.form_changed();
        }
        had
    }

    /// Files were dropped on the window: use the first that is audio we can read as the song.
    /// With none, the source stays as it was. `None` when the drop doesn't count, as it has no
    /// files (a link).
    pub fn pick_dropped(&mut self, paths: Vec<PathBuf>) -> Option<Result<(), SourceError>> {
        let audio = first_audio(paths)?;
        Some(audio.and_then(|path| self.pick_file(path)))
    }

    /// Use `path` as the official instrumental, if it is audio we can read.
    pub fn pick_inst_file(&mut self, path: PathBuf) -> Result<(), SourceError> {
        if !is_supported_audio(&path) {
            return Err(SourceError::Unsupported);
        }
        self.inst_file = Some(path);
        self.form_changed();
        Ok(())
    }

    /// Back to the official instrumental's link. Returns whether there was a file.
    pub fn clear_inst_file(&mut self) -> bool {
        let had = self.inst_file.take().is_some();
        if had {
            self.form_changed();
        }
        had
    }

    /// Files were dropped on the official instrumental: as [`Self::pick_dropped`], but the song
    /// stays as it was.
    pub fn pick_inst_dropped(&mut self, paths: Vec<PathBuf>) -> Option<Result<(), SourceError>> {
        let audio = first_audio(paths)?;
        Some(audio.and_then(|path| self.pick_inst_file(path)))
    }

    /// The official instrumental as a file or as a link; neither when it isn't filled in, as a
    /// song doesn't need one.
    fn instrumental(
        &self,
        form: &JobForm,
    ) -> Result<(Option<PathBuf>, Option<String>), SourceError> {
        if let Some(path) = &self.inst_file {
            return if path.is_file() {
                Ok((Some(path.clone()), None))
            } else {
                Err(SourceError::InstFileGone)
            };
        }
        let link = form.inst_url.trim();
        if link.is_empty() {
            Ok((None, None))
        } else if is_web_link(link) {
            Ok((None, Some(link.to_string())))
        } else {
            Err(SourceError::InstBadUrl)
        }
    }

    fn source(&self, form: &JobForm) -> Result<Source, SourceError> {
        if let Some(path) = &self.file {
            return if path.is_file() {
                Ok(Source::File(path.clone()))
            } else {
                Err(SourceError::FileGone)
            };
        }
        let url = form.url.trim();
        if url.is_empty() {
            Err(SourceError::NeedSource)
        } else if is_web_link(url) {
            Ok(Source::Url(url.to_string()))
        } else {
            Err(SourceError::BadUrl)
        }
    }

    // -- starting -----------------------------------------------------------------------

    /// Check the source and build the parameters of `job.run`.
    fn new_song_params(
        &self,
        mode: JobMode,
        catalog: &ModelCatalog,
        form: &JobForm,
    ) -> Result<JobRunParams, SourceError> {
        let source = self.source(form)?;
        let (inst_file, inst_url) = self.instrumental(form)?;
        Ok(JobRunParams {
            inst_file,
            inst_url,
            output_dir: self.effective_output_dir(),
            ..self.form_params(mode, catalog, form, source)
        })
    }

    // -- running ------------------------------------------------------------------------

    pub fn run(&self) -> &Run {
        &self.run
    }

    pub fn is_busy(&self) -> bool {
        matches!(self.run, Run::Downloading { .. } | Run::Running { .. })
    }

    /// No job and no deletion is running.
    pub fn is_free(&self) -> bool {
        !self.is_busy() && !self.is_deleting()
    }

    /// The job's missing models are being downloaded; the token stops it.
    pub fn begin_download(&mut self, ids: Vec<String>) -> CancelToken {
        self.forget_ended_job();
        let cancel = CancelToken::new();
        self.run = Run::Downloading {
            ids,
            what: String::new(),
            done: 0,
            total: 0,
            cancel: cancel.clone(),
        };
        cancel
    }

    pub fn on_download_progress(&mut self, batch: Vec<Progress>) {
        let Run::Downloading {
            what, done, total, ..
        } = &mut self.run
        else {
            return;
        };
        for p in batch {
            if let Progress::Download {
                what: w,
                done: d,
                total: t,
            } = p
            {
                *what = w;
                *done = d;
                *total = t;
            }
        }
    }

    /// The download is over. Returns whether to run the job now: the models are there and it
    /// wasn't cancelled, not even after the last byte came. Otherwise it has ended.
    pub fn finish_download(&mut self, result: Result<(), vopre_env::Error>) -> bool {
        let cancelled =
            matches!(&self.run, Run::Downloading { cancel, .. } if cancel.is_cancelled());
        match result {
            Ok(()) if !cancelled => return true,
            // `download` would say that models are still missing.
            Ok(()) => self.end_run(Run::Cancelled {
                after: None,
                download: false,
            }),
            Err(_) if cancelled => self.download_failed(vopre_env::Error::Cancelled),
            Err(err) => self.download_failed(err),
        }
        false
    }

    fn download_failed(&mut self, err: vopre_env::Error) {
        self.end_run(match err {
            vopre_env::Error::Cancelled => Run::Cancelled {
                after: None,
                download: true,
            },
            err => Run::Failed(JobError::Download {
                detail: err.to_string(),
            }),
        });
    }

    /// The description of a job that ended doesn't count for the next one.
    fn forget_ended_job(&mut self) {
        if self.job.as_ref().is_some_and(|job| job.ended) {
            self.job = None;
        }
    }

    /// The sidecar accepted the job as request `id`.
    pub fn begin_run(&mut self, id: RequestId, params: &JobRunParams, now: Instant) {
        let job = Job::new(params.clone());
        if let Some(song) = &job.song {
            self.song_touched(song);
        }
        self.job = Some(job);
        self.run = Run::Running {
            id,
            stage: None,
            fraction: 0.0,
            steps: JobSteps::from_plan(PlanSpec {
                mode: params.mode,
                cached_song: matches!(params.source, Source::Song { .. }),
                dereverb: params.dereverb.is_some(),
                run_main_midi: params.run_main_midi,
                run_backing_midi: params.run_backing_midi,
                keep_video: params.keep_video,
                duet: params.duet.is_some(),
            }),
            started: now,
            cancelling: false,
        };
        self.ticks = 0;
    }

    /// The job could not even be sent.
    pub fn request_failed(&mut self, err: &vopre_sidecar::Error) {
        self.forget_ended_job();
        self.engine_stopped |= matches!(err, vopre_sidecar::Error::Exited);
        self.end_run(Run::Failed(JobError::Engine {
            message: err.user_text(),
            traceback: None,
        }));
    }

    /// The job is over, as `run` says.
    fn end_run(&mut self, run: Run) {
        // Known by now even if no progress named it.
        let made = match &run {
            Run::Done { result, .. } => Some(OpenSong::from(&**result)),
            _ => None,
        };
        let named = self.job.as_ref().and_then(|job| job.song.clone());
        if let Some(song) = made.as_ref().or(named.as_ref()) {
            self.song_written(song);
        }
        if let (Some(song), Run::Done { result, .. }) = (made, &run) {
            self.summaries.retain(|(of, _)| *of != song);
            self.summaries.push((song, result.summary_md.clone()));
        }
        if let Some(job) = &mut self.job {
            job.ended = true;
        }
        self.run_ended_at = self.form_revision;
        self.download_ended_last = false;
        self.run = run;
    }

    /// The result of the job that is done.
    fn result(&self) -> Option<&JobResult> {
        match &self.run {
            Run::Done { result, .. } => Some(result),
            _ => None,
        }
    }

    /// Put away how the last job ended. Returns whether there was anything; a job at work stays.
    pub fn dismiss_run(&mut self) -> bool {
        let ended = !self.is_busy() && !matches!(self.run, Run::Idle);
        if ended {
            self.run = Run::Idle;
            self.job = None;
        }
        ended
    }

    /// Once a second while running: rotate the message now and then. `false` when not running.
    pub fn tick(&mut self) -> bool {
        let Run::Running { stage, .. } = &self.run else {
            return false;
        };
        self.ticks += 1;
        if self.ticks.is_multiple_of(MESSAGE_SECONDS)
            && let Some(stage) = stage
        {
            self.rotator.advance(*stage);
        }
        true
    }

    /// Returns whether the message was about this run. It may name the open song: then the player
    /// has to close it (see [`Self::open_tracks`]).
    pub fn on_progress(&mut self, progress: &JobProgress, now: Instant) -> bool {
        let Run::Running {
            id,
            stage,
            fraction,
            steps,
            ..
        } = &mut self.run
        else {
            return false;
        };
        if progress.request.as_u64() != Some(id.0) {
            return false;
        }
        if *stage != Some(progress.stage) {
            self.rotator.for_stage(progress.stage);
        }
        *stage = Some(progress.stage);
        *fraction = progress.fraction.clamp(0.0, 1.0);
        steps.on_progress(progress.stage, progress.step_fraction, now);
        if let (Some(name), Some(dir)) = (&progress.song, &progress.song_dir) {
            let song = OpenSong {
                name: name.clone(),
                dir: dir.clone(),
            };
            if let Some(job) = &mut self.job
                && job.song.as_ref() != Some(&song)
            {
                job.song = Some(song.clone());
                self.song_touched(&song);
            }
        }
        true
    }

    /// The sidecar answered. Returns the models to download before running the same job again,
    /// when it found some missing, that wasn't tried yet (`after_download`) and the job isn't being
    /// cancelled; the run state stays as it is then, for [`Self::begin_download`] to replace.
    pub fn finish_run(
        &mut self,
        result: Result<JobResult, vopre_sidecar::Error>,
        after_download: bool,
        now: Instant,
    ) -> Option<Vec<String>> {
        let (started, last_stage, cancelling) = match &self.run {
            Run::Running {
                started,
                stage,
                cancelling,
                ..
            } => (*started, *stage, *cancelling),
            _ => (now, None, false),
        };
        self.engine_stopped |= matches!(result, Err(vopre_sidecar::Error::Exited));
        let run = match result {
            Ok(result) => Run::Done {
                result: Box::new(result),
                elapsed: now.saturating_duration_since(started),
            },
            Err(vopre_sidecar::Error::Cancelled { .. }) => Run::Cancelled {
                after: last_stage,
                download: false,
            },
            Err(err) if cancelling && err.models_missing().is_some() => Run::Cancelled {
                after: last_stage,
                download: false,
            },
            Err(err) => match err.models_missing().filter(|_| !after_download) {
                Some(missing) if !missing.is_empty() => return Some(missing),
                Some(_) => Run::Failed(JobError::ModelsMissing),
                None => Run::Failed(err.into()),
            },
        };
        self.end_run(run);
        None
    }

    /// The request of the job that runs, unless it is being cancelled already. Cancelling it
    /// throws work away; stopping a download doesn't, finished files are kept.
    pub fn running_request(&self) -> Option<RequestId> {
        match &self.run {
            Run::Running {
                id,
                cancelling: false,
                ..
            } => Some(*id),
            _ => None,
        }
    }

    /// What closing the app would cut short.
    pub fn unfinished(&self) -> Option<Work> {
        match &self.run {
            Run::Downloading { cancel, .. } if !cancel.is_cancelled() => Some(Work::Models),
            _ => self.running_request().map(|_| Work::Job),
        }
    }

    pub fn cancel(&mut self) -> Cancel {
        match &mut self.run {
            Run::Running { id, cancelling, .. } if !*cancelling => {
                *cancelling = true;
                Cancel::Request(*id)
            }
            Run::Downloading { cancel, .. } => {
                cancel.cancel();
                Cancel::Download
            }
            _ => Cancel::Nothing,
        }
    }

    /// The sidecar process is gone. Returns whether that ended a run.
    pub fn engine_exited(&mut self) -> bool {
        self.engine_stopped = true;
        let running = matches!(self.run, Run::Running { .. });
        if running {
            self.end_run(Run::Failed(JobError::EngineExited));
        }
        running
    }

    // -- deleting a song ----------------------------------------------------------------

    pub fn is_deleting(&self) -> bool {
        self.deleting.is_some()
    }

    /// Returns whether the deletion of `song` may go ahead: no job, no cache cleanup and no other
    /// deletion is running. The caller then closes the player before it sends `songs.delete`.
    pub fn begin_delete_song(&mut self, song: &SongsDeleteParams) -> bool {
        let start = self.can_delete_now();
        if start {
            let song = OpenSong {
                name: song.name.clone(),
                dir: song.dir.clone(),
            };
            self.drop_open_request(&song);
            self.deleting = Some(song);
        }
        start
    }

    /// The sidecar answered. Returns how many files it kept because Vopre didn't make them, or
    /// why it deleted nothing (its own words); all stays on screen then. Either way the caller
    /// reads the song list and the open song again. The page of the deleted song is closed.
    pub fn finish_delete(
        &mut self,
        result: Result<SongsDeleteResult, vopre_sidecar::Error>,
    ) -> Result<usize, String> {
        let deleted = self.deleting.take();
        match result {
            Ok(SongsDeleteResult { kept }) => {
                if let Some(deleted) = deleted {
                    self.song_deleted(&deleted);
                }
                Ok(kept.len())
            }
            Err(err) => Err(err.user_text()),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use vopre_protocol::{Language, SepMode, error_code};

    use super::*;

    const STEMS: StartPage = StartPage::Create(JobMode::Separate);

    pub(super) fn catalog() -> ModelCatalog {
        serde_json::from_value(json!({
            "sep_modes": {
                "fast": ["kim.onnx", "kara2.onnx"],
                "balanced": ["ft.onnx", "kara2.onnx"]
            },
            "dereverb_tiers": {
                "balanced": {"balanced": "mbr-light.ckpt", "heavy": "mbr.ckpt"}
            },
            "game_sizes": {"medium": ["game:medium"]},
            "shared": ["audio-separator:lists", "beat_this", "dettato"],
            "models": {}
        }))
        .unwrap()
    }

    pub(super) fn model() -> JobModel {
        JobModel::new(JobOptions::default(), true, 80)
    }

    pub(super) fn with_midi(mut job: JobModel) -> JobModel {
        job.options.midi_enabled = true;
        job.options.run_main_midi = true;
        job.options.run_backing_midi = true;
        job
    }

    pub(super) fn url_form() -> JobForm {
        JobForm {
            url: "  https://youtu.be/abc ".into(),
            ..JobForm::default()
        }
    }

    /// The source as text, to compare it.
    fn source(job: &JobModel, form: &JobForm) -> Result<String, SourceError> {
        job.source(form).map(|source| match source {
            Source::Url(text) | Source::Song { name: text, .. } => text,
            Source::File(path) => path.display().to_string(),
        })
    }

    fn new_song(job: &JobModel, form: &JobForm) -> Result<JobRunParams, SourceError> {
        job.page_params(STEMS, &catalog(), form)
    }

    /// The song of [`result`].
    pub(super) fn delete_params() -> SongsDeleteParams {
        SongsDeleteParams {
            name: "Demo".into(),
            dir: "songs/Demo".into(),
        }
    }

    pub(super) fn rpc(code: i64, data: serde_json::Value) -> vopre_sidecar::Error {
        vopre_sidecar::Error::Rpc {
            code,
            message: "boom".into(),
            data: Some(data),
        }
    }

    fn progress(id: u64, stage: &str, fraction: f64) -> JobProgress {
        serde_json::from_value(json!({
            "request": id, "stage": stage, "fraction": fraction
        }))
        .unwrap()
    }

    pub(super) fn result() -> JobResult {
        serde_json::from_value(json!({
            "song": "Demo", "song_dir": "songs/Demo", "reused_stems": false,
            "summary_md": {}, "key": {}, "stems": {}, "midi": {}
        }))
        .unwrap()
    }

    pub(super) fn running(job: &mut JobModel, now: Instant) {
        let params = new_song(job, &url_form()).unwrap();
        job.begin_run(RequestId(7), &params, now);
    }

    #[test]
    fn links_and_audio_files() {
        assert!(is_web_link("https://youtu.be/abc"));
        assert!(is_web_link("  http://example.com/x "));
        assert!(!is_web_link("youtube.com/watch?v=1"));
        assert!(!is_web_link("https://"));
        assert!(is_supported_audio(Path::new("C:/a/b.FLAC")));
        assert!(is_supported_audio(Path::new("song.mp3")));
        assert!(!is_supported_audio(Path::new("song.ogg")));
        assert!(!is_supported_audio(Path::new("song")));
    }

    #[test]
    fn bpm_text() {
        assert_eq!(format_bpm(0.0), "0");
        assert_eq!(format_bpm(128.0), "128");
        assert_eq!(format_bpm(127.5), "127.5");
    }

    #[test]
    fn a_file_goes_before_the_link_until_it_is_cleared() {
        let mut job = model();
        let mut form = JobForm::default();
        assert_eq!(source(&job, &form), Err(SourceError::NeedSource));
        form.url = "youtube.com/x".into();
        assert_eq!(source(&job, &form), Err(SourceError::BadUrl));
        assert_eq!(source(&job, &url_form()), Ok("https://youtu.be/abc".into()));

        assert_eq!(
            job.pick_file("song.ogg".into()),
            Err(SourceError::Unsupported)
        );
        assert_eq!(job.file, None, "a refused file isn't kept");
        let path =
            std::env::temp_dir().join(format!("vopre-core-source-{}.wav", std::process::id()));
        std::fs::write(&path, b"").unwrap();
        assert_eq!(job.pick_file(path.clone()), Ok(()));
        for form in [&JobForm::default(), &form, &url_form()] {
            assert_eq!(source(&job, form), Ok(path.display().to_string()));
        }
        std::fs::remove_file(&path).unwrap();
        assert_eq!(source(&job, &url_form()), Err(SourceError::FileGone));

        assert!(job.clear_file());
        assert!(!job.clear_file());
        assert_eq!(source(&job, &url_form()), Ok("https://youtu.be/abc".into()));
        assert_eq!(source(&job, &form), Err(SourceError::BadUrl));
    }

    #[test]
    fn dropped_file_urls_become_paths() {
        let paths = |uris: &[&str]| {
            let uris: Vec<String> = uris.iter().map(|uri| uri.to_string()).collect();
            local_paths(&uris)
        };
        let root = if cfg!(windows) { "C:/" } else { "/" };
        let song = Path::new(root).join("音 樂").join("歌 #1 100%.mp3");
        let url = url::Url::from_file_path(&song).unwrap();
        assert!(url.as_str().contains("%20"), "{url}");
        assert_eq!(
            paths(&["https://example.com/a.mp3", url.as_str(), "a.mp3", ""]),
            [song]
        );
        // Some systems escape less than others.
        let plain = format!("file:///{}a b/歌.mp3", root.trim_start_matches('/'));
        assert_eq!(paths(&[&plain]), [Path::new(root).join("a b/歌.mp3")]);
        #[cfg(windows)]
        assert_eq!(
            paths(&["file://nas/music/%E6%AD%8C%20one.mp3"]),
            [Path::new(r"\\nas\music\歌 one.mp3")]
        );
    }

    #[test]
    fn dropped_audio_becomes_the_source() {
        let mut job = model();
        // A link has no paths.
        assert_eq!(job.pick_dropped(Vec::new()), None);
        // Nothing usable: all stays as it was.
        let refused = Some(Err(SourceError::Unsupported));
        assert_eq!(job.pick_dropped(vec!["cover.jpg".into()]), refused);
        let folder =
            std::env::temp_dir().join(format!("vopre-core-drop-{}.mp3", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let dropped = job.pick_dropped(vec![folder.clone()]);
        let mixed = model().pick_dropped(vec![folder.clone(), "song.mp3".into()]);
        std::fs::remove_dir(&folder).unwrap();
        assert_eq!(dropped, refused, "a folder isn't a song, whatever its name");
        assert_eq!(mixed, Some(Ok(())));
        assert_eq!(job.file, None);

        // The first audio file among several.
        let several = ["cover.jpg", "one.FLAC", "two.mp3"].map(PathBuf::from);
        assert_eq!(job.pick_dropped(several.to_vec()), Some(Ok(())));
        assert_eq!(job.file, Some("one.FLAC".into()));
        assert_eq!(job.pick_dropped(vec!["notes.txt".into()]), refused);
        assert_eq!(
            job.file,
            Some("one.FLAC".into()),
            "a refused file isn't kept"
        );
    }

    #[test]
    fn official_instrumental_is_a_file_or_a_link() {
        let mut job = model();
        let mut form = url_form();
        // A song doesn't need one.
        for empty in ["", "  "] {
            form.inst_url = empty.into();
            let params = new_song(&job, &form).unwrap();
            assert_eq!((params.inst_file, params.inst_url), (None, None));
        }
        form.inst_url = "nope".into();
        assert_eq!(new_song(&job, &form).err(), Some(SourceError::InstBadUrl));
        form.inst_url = " https://youtu.be/inst ".into();
        let params = new_song(&job, &form).unwrap();
        assert_eq!(params.inst_url.as_deref(), Some("https://youtu.be/inst"));

        // A picked file wins, even over a bad link.
        let good_link = form.clone();
        form.inst_url = "nope".into();
        assert_eq!(
            job.pick_inst_file("inst.txt".into()),
            Err(SourceError::Unsupported)
        );
        let path = std::env::temp_dir().join(format!("vopre-core-inst-{}.wav", std::process::id()));
        std::fs::write(&path, b"").unwrap();
        job.pick_inst_file(path.clone()).unwrap();
        for form in [&form, &good_link] {
            let params = new_song(&job, form).unwrap();
            assert_eq!(params.inst_url, None);
            assert_eq!(params.inst_file.as_ref(), Some(&path));
        }
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            new_song(&job, &good_link).err(),
            Some(SourceError::InstFileGone)
        );

        assert!(job.clear_inst_file());
        assert!(!job.clear_inst_file());
        let params = new_song(&job, &good_link).unwrap();
        assert_eq!(params.inst_url.as_deref(), Some("https://youtu.be/inst"));
        assert_eq!(new_song(&job, &form).err(), Some(SourceError::InstBadUrl));

        // The song's own problem is reported first.
        form.url.clear();
        assert_eq!(new_song(&job, &form).err(), Some(SourceError::NeedSource));
    }

    #[test]
    fn audio_dropped_on_the_official_instrumental_leaves_the_song_alone() {
        let mut job = model();
        job.pick_file("song.wav".into()).unwrap();
        assert_eq!(job.pick_inst_dropped(Vec::new()), None);
        let refused = Some(Err(SourceError::Unsupported));
        assert_eq!(job.pick_inst_dropped(vec!["cover.jpg".into()]), refused);
        let folder =
            std::env::temp_dir().join(format!("vopre-core-inst-drop-{}.mp3", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let dropped = job.pick_inst_dropped(vec![folder.clone()]);
        let mixed = model().pick_inst_dropped(vec![folder.clone(), "inst.mp3".into()]);
        std::fs::remove_dir(&folder).unwrap();
        assert_eq!(dropped, refused, "a folder isn't a song, whatever its name");
        assert_eq!(mixed, Some(Ok(())));
        assert_eq!(job.inst_file, None);

        let several = ["cover.jpg", "one.FLAC", "two.mp3"].map(PathBuf::from);
        assert_eq!(job.pick_inst_dropped(several.to_vec()), Some(Ok(())));
        assert_eq!(job.inst_file, Some("one.FLAC".into()));
        assert_eq!(job.pick_inst_dropped(vec!["notes.txt".into()]), refused);
        assert_eq!(
            job.inst_file,
            Some("one.FLAC".into()),
            "a refused file isn't kept"
        );
        assert_eq!(job.file, Some("song.wav".into()));
    }

    #[test]
    fn params_follow_the_options_and_the_page() {
        let mut job = with_midi(model());
        job.options.lyric_enabled = true;
        job.options.output_dir = Some("default".into());
        let mut form = url_form();
        form.lyrics = "la la\n".into();
        let params = new_song(&job, &form).unwrap();
        assert_eq!(params.sep_mode, SepMode::Balanced);
        assert_eq!(params.dereverb.as_deref(), Some("mbr.ckpt"));
        assert_eq!(params.gpu_limit_pct, 80);
        assert_eq!(params.output_dir, Some("default".into()));
        assert_eq!(params.lyric.unwrap().reference_lyrics, "la la\n");
        assert!(params.reuse_stem_cache);

        assert!(job.set_output_dir_override(Some("once".into())));
        assert!(!job.set_output_dir_override(Some("once".into())));
        assert_eq!(job.output_dir_override(), Some(Path::new("once")));
        let mmo = StartPage::Create(JobMode::Mmo);
        let params = job.page_params(mmo, &catalog(), &form).unwrap();
        assert_eq!(params.output_dir, Some("once".into()));
        assert!(!params.run_main_midi && !params.run_backing_midi);
        assert_eq!((params.dereverb, params.lyric), (None, None));
        assert!(job.set_output_dir_override(None));
        assert_eq!(job.output_dir_override(), None);
    }

    #[test]
    fn only_a_link_keeps_its_video() {
        let mut job = model();
        let keeps = |job: &JobModel, mode, source: Source| {
            let params = job.form_params(mode, &catalog(), &url_form(), source);
            params.keep_video
        };
        let link = || Source::Url("https://youtu.be/abc".into());
        assert!(
            !keeps(&job, JobMode::Separate, link()),
            "off unless asked for"
        );
        job.options.keep_video = true;
        assert!(keeps(&job, JobMode::Separate, link()));
        assert!(keeps(&job, JobMode::Mmo, link()));
        let file = Source::File("song.wav".into());
        assert!(!keeps(&job, JobMode::Separate, file));
    }

    #[test]
    fn a_run_that_keeps_the_video_has_a_step_for_it() {
        let mut job = model();
        job.options.keep_video = true;
        running(&mut job, Instant::now());
        let Run::Running { steps, .. } = job.run() else {
            panic!("expected a run");
        };
        assert!(steps.iter().any(|(stage, _)| stage == Stage::Video));
    }

    #[test]
    fn job_models_follow_the_options() {
        let catalog = catalog();
        let ids = |job: &JobModel, page| -> Vec<String> {
            job.page_models(page, &catalog, &url_form())
                .into_iter()
                .map(|(id, _)| id)
                .collect()
        };
        let mut job = model();
        assert_eq!(
            ids(&job, STEMS),
            [
                "ft.onnx",
                "kara2.onnx",
                "audio-separator:lists",
                "beat_this"
            ]
        );
        job = with_midi(job);
        assert_eq!(
            ids(&job, STEMS),
            [
                "ft.onnx",
                "kara2.onnx",
                "mbr.ckpt",
                "game:medium",
                "audio-separator:lists",
                "beat_this",
                "dettato"
            ]
        );
        job.options.run_backing_midi = false;
        let redo = ids(&job, StartPage::Redo(JobMode::Separate));
        assert_eq!(
            redo,
            [
                "mbr.ckpt",
                "game:medium",
                "audio-separator:lists",
                "beat_this"
            ]
        );

        job.missing = HashSet::from(["mbr.ckpt".to_string(), "unrelated".to_string()]);
        job.known_sizes = BTreeMap::from([("mbr.ckpt".to_string(), 100)]);
        let missing = job.missing_among(&catalog, &redo);
        assert_eq!(missing.ids, ["mbr.ckpt"]);
        assert_eq!((missing.bytes, missing.unknown), (100, 0));
    }

    #[test]
    fn option_and_compute_edits_report_changes() {
        let mut job = model();
        assert!(!job.edit_options(|o| o.bpm = 0.0));
        assert!(job.edit_options(|o| o.bpm = 120.0));
        assert!(!job.set_compute(true, 80));
        assert!(job.set_compute(true, 1));
        assert_eq!(job.gpu_limit_pct, MIN_GPU_LIMIT_PCT);
    }

    #[test]
    fn download_reports_progress_and_ends() {
        let mut job = model();
        let cancel = job.begin_download(vec!["a".into()]);
        assert!(job.is_busy());
        job.on_download_progress(vec![
            Progress::Step("x".into()),
            Progress::Download {
                what: "a".into(),
                done: 5,
                total: 10,
            },
        ]);
        assert!(matches!(
            job.run(),
            Run::Downloading { what, done: 5, total: 10, .. } if what == "a"
        ));
        assert_eq!(job.cancel(), Cancel::Download);
        assert!(cancel.is_cancelled());
        job.download_failed(vopre_env::Error::Cancelled);
        assert!(matches!(
            job.run(),
            Run::Cancelled {
                after: None,
                download: true
            }
        ));

        job.begin_download(vec!["a".into()]);
        job.download_failed(std::io::Error::other("disk full").into());
        let Run::Failed(err @ JobError::Download { .. }) = job.run() else {
            panic!("expected a download failure");
        };
        assert!(err.detail().unwrap().contains("disk full"));
        assert!(!job.is_busy());
    }

    #[test]
    fn a_cancel_wins_over_how_the_download_ended() {
        let disk_full = || vopre_env::Error::from(std::io::Error::other("disk full"));
        let end = |cancel: bool, result| {
            let mut job = model();
            job.begin_download(vec!["a".into()]);
            if cancel {
                assert_eq!(job.cancel(), Cancel::Download);
            }
            let run_now = job.finish_download(result);
            assert_eq!(job.is_busy(), run_now, "it ends unless it runs now");
            (run_now, job)
        };
        let cancelled = |job: &JobModel| match job.run() {
            Run::Cancelled {
                after: None,
                download,
            } => Some(*download),
            _ => None,
        };

        let (run_now, _) = end(false, Ok(()));
        assert!(run_now);
        let (run_now, job) = end(true, Ok(()));
        assert!(!run_now, "cancelled after the last byte");
        assert_eq!(cancelled(&job), Some(false), "no models are missing");

        for (cancel, err) in [
            (true, vopre_env::Error::Cancelled),
            (true, disk_full()),
            (false, vopre_env::Error::Cancelled),
        ] {
            let (run_now, job) = end(cancel, Err(err));
            assert!(!run_now);
            assert_eq!(cancelled(&job), Some(true));
        }
        let (run_now, job) = end(false, Err(disk_full()));
        assert!(!run_now);
        assert!(matches!(
            job.run(),
            Run::Failed(JobError::Download { detail }) if detail.contains("disk full")
        ));
    }

    #[test]
    fn run_takes_its_own_progress_and_finishes() {
        let t0 = Instant::now();
        let mut job = model();
        assert!(!job.tick());
        running(&mut job, t0);
        assert!(!job.on_progress(&progress(8, "sep_vocals", 0.5), t0));
        assert!(job.on_progress(&progress(7, "sep_vocals", 1.5), t0));
        assert!(matches!(
            job.run(),
            Run::Running { stage: Some(Stage::SepVocals), fraction, .. } if *fraction == 1.0
        ));
        let line = job.rotator.for_stage(Stage::SepVocals);
        for _ in 0..3 {
            assert!(job.tick());
        }
        assert_eq!(job.rotator.for_stage(Stage::SepVocals), line);
        assert!(job.tick());
        assert_ne!(job.rotator.for_stage(Stage::SepVocals), line);

        let retry = job.finish_run(Ok(result()), false, t0 + Duration::from_secs(3));
        assert_eq!(retry, None);
        assert!(matches!(
            job.run(),
            Run::Done { elapsed, .. } if *elapsed == Duration::from_secs(3)
        ));
        assert!(!job.on_progress(&progress(7, "export", 1.0), t0));
    }

    #[test]
    fn cancelling_asks_once_and_keeps_the_last_stage() {
        let t0 = Instant::now();
        let mut job = model();
        assert_eq!(job.cancel(), Cancel::Nothing);
        job.begin_download(vec!["a".into()]);
        assert_eq!(job.running_request(), None, "only a download so far");
        running(&mut job, t0);
        job.on_progress(&progress(7, "sep_karaoke", 0.4), t0);
        assert_eq!(job.running_request(), Some(RequestId(7)));
        assert_eq!(job.cancel(), Cancel::Request(RequestId(7)));
        assert_eq!(job.running_request(), None, "being cancelled");
        assert_eq!(job.cancel(), Cancel::Nothing);
        let err = vopre_sidecar::Error::Cancelled { data: None };
        assert_eq!(job.finish_run(Err(err), false, t0), None);
        assert!(matches!(
            job.run(),
            Run::Cancelled {
                after: Some(Stage::SepKaraoke),
                download: false
            }
        ));
    }

    #[test]
    fn closing_asks_about_a_job_until_it_ends_or_is_cancelled() {
        let t0 = Instant::now();
        let mut job = model();
        assert_eq!(job.unfinished(), None);
        job.begin_download(vec!["a".into()]);
        assert_eq!(job.unfinished(), Some(Work::Models));
        job.cancel();
        assert_eq!(job.unfinished(), None);

        running(&mut job, t0);
        assert_eq!(job.unfinished(), Some(Work::Job));
        job.cancel();
        assert_eq!(job.unfinished(), None);

        running(&mut job, t0);
        job.finish_run(Ok(result()), false, t0);
        assert_eq!(job.unfinished(), None);
        assert!(job.begin_delete_song(&delete_params()));
        assert_eq!(job.unfinished(), None, "deleting the song");

        running(&mut job, t0);
        job.engine_exited();
        assert_eq!(job.unfinished(), None);
    }

    #[test]
    fn missing_models_are_downloaded_once() {
        let t0 = Instant::now();
        let missing = || rpc(error_code::MODELS_MISSING, json!({"missing": ["a", "b"]}));
        let mut job = model();
        running(&mut job, t0);
        assert_eq!(
            job.finish_run(Err(missing()), false, t0),
            Some(vec!["a".to_string(), "b".to_string()])
        );
        assert!(job.is_busy(), "busy until the download starts");

        // The second time it is an ordinary error, in the sidecar's words.
        assert_eq!(job.finish_run(Err(missing()), true, t0), None);
        assert!(matches!(
            job.run(),
            Run::Failed(JobError::Engine { message, .. }) if message.contains("boom")
        ));

        running(&mut job, t0);
        let unnamed = rpc(error_code::MODELS_MISSING, json!({}));
        assert_eq!(job.finish_run(Err(unnamed), false, t0), None);
        assert!(matches!(job.run(), Run::Failed(JobError::ModelsMissing)));
    }

    #[test]
    fn a_cancelled_job_downloads_no_missing_models() {
        let t0 = Instant::now();
        for data in [json!({"missing": ["a"]}), json!({})] {
            for after_download in [false, true] {
                let mut job = model();
                running(&mut job, t0);
                assert_eq!(job.cancel(), Cancel::Request(RequestId(7)));
                let missing = rpc(error_code::MODELS_MISSING, data.clone());
                assert_eq!(job.finish_run(Err(missing), after_download, t0), None);
                assert!(matches!(
                    job.run(),
                    Run::Cancelled {
                        after: None,
                        download: false
                    }
                ));
            }
        }

        // Another end stays what it is.
        let mut job = model();
        running(&mut job, t0);
        job.cancel();
        assert_eq!(job.finish_run(Ok(result()), false, t0), None);
        assert!(matches!(job.run(), Run::Done { .. }));
        running(&mut job, t0);
        job.cancel();
        let err = vopre_sidecar::Error::Timeout;
        assert_eq!(job.finish_run(Err(err), false, t0), None);
        assert!(matches!(job.run(), Run::Failed(JobError::Engine { .. })));
    }

    #[test]
    fn deleting_a_finished_song_dismisses_its_result() {
        let t0 = Instant::now();
        let mut job = model();
        let song = delete_params();
        running(&mut job, t0);
        assert!(!job.begin_delete_song(&song), "not while a job runs");
        assert!(!job.is_deleting());
        job.finish_run(Ok(result()), false, t0);

        assert!(job.begin_delete_song(&song));
        assert!(job.is_deleting());
        assert!(!job.begin_delete_song(&song), "only once");

        // Refused: the sidecar's words without the error code, and the result stays.
        assert_eq!(
            job.finish_delete(Err(rpc(-32603, json!(null)))),
            Err("boom".to_string())
        );
        assert!(!job.is_deleting());
        assert!(matches!(job.run(), Run::Done { .. }));

        assert!(job.begin_delete_song(&song));
        let kept = SongsDeleteResult {
            kept: vec!["take 1.wav".into(), "notes.txt".into()],
        };
        assert_eq!(job.finish_delete(Ok(kept)), Ok(2));
        assert!(matches!(job.run(), Run::Idle));
    }

    #[test]
    fn a_failure_shows_the_sidecars_words_without_the_code() {
        let shown = |job: &JobModel| match job.run() {
            Run::Failed(JobError::Engine { message, .. }) => message.clone(),
            _ => panic!("expected an engine failure"),
        };
        let t0 = Instant::now();
        let mut job = model();
        running(&mut job, t0);
        job.finish_run(Err(rpc(-32603, json!({"traceback": "File x"}))), false, t0);
        assert_eq!(shown(&job), "boom");
        job.request_failed(&rpc(-32603, json!(null)));
        assert_eq!(shown(&job), "boom");
        // The client's own errors have no message field.
        job.request_failed(&vopre_sidecar::Error::Timeout);
        assert_eq!(shown(&job), vopre_sidecar::Error::Timeout.to_string());
    }

    #[test]
    fn errors_are_mapped() {
        use vopre_sidecar::Error;
        assert_eq!(JobError::from(Error::Busy), JobError::Busy);
        assert_eq!(JobError::from(Error::Exited), JobError::EngineExited);
        let err = JobError::from(rpc(-32000, json!({"traceback": "File x"})));
        assert_eq!(err.detail(), Some("File x"));
        let err = JobError::from(rpc(
            error_code::INTERNAL_ERROR,
            json!({"traceback": "File y", "messages": {"en": "Disk full", "ja": "空き容量なし"}}),
        ));
        assert_eq!(err.detail(), Some("File y"));
        let JobError::Explained { messages, .. } = err else {
            panic!("expected an explained failure");
        };
        assert_eq!(messages.get(Language::En), "Disk full");
        assert_eq!(messages.get(Language::Ja), "空き容量なし");

        let t0 = Instant::now();
        let mut job = model();
        assert!(!job.engine_exited());
        running(&mut job, t0);
        assert!(job.engine_exited());
        assert!(matches!(job.run(), Run::Failed(JobError::EngineExited)));
        job.request_failed(&Error::Busy);
        assert!(
            matches!(
                job.run(),
                Run::Failed(JobError::Engine {
                    traceback: None,
                    ..
                })
            ),
            "a job that couldn't be sent shows the raw error"
        );
    }
}
