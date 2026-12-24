//! A job without any UI: what the form holds, whether it can start, the `job.run` parameters it
//! becomes, and the state of the run. The job screen reads its widgets into a [`JobForm`], does
//! the blocking work on its own threads, and reports back through the transitions here.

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
use crate::settings::{JobOptions, MAX_BPM, MAX_GPU_LIMIT_PCT, MIN_GPU_LIMIT_PCT};
use crate::stages::MessageRotator;

use self::open::{CleaningNow, Opened};
use self::plan::lacks_model;

pub use self::open::{Cleaning, OpenSong, RedoForm, SongUse};
pub use self::plan::models_of;
pub use self::saved::{InfoRequest, Saved, SavedSong};
pub use self::start::{FirstStep, Job, JobKind, JobTitle, StartBlocker, StartPage};
pub use self::tempo::{TempoButton, TempoButtons, TempoFactor, TempoOff};

/// Seconds a rotating message stays before the next one.
const MESSAGE_SECONDS: u64 = 4;
const AUDIO_EXTENSIONS: [&str; 3] = ["wav", "flac", "mp3"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    File,
    Url,
    Song,
}

impl SourceKind {
    pub const ALL: [Self; 3] = [Self::File, Self::Url, Self::Song];
}

impl From<&Source> for SourceKind {
    fn from(source: &Source) -> Self {
        match source {
            Source::File(_) => Self::File,
            Source::Url(_) => Self::Url,
            Source::Song { .. } => Self::Song,
        }
    }
}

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
    Shared,
}

/// The text the user typed or picked in the job screen's widgets. (The BPM box is not here: it
/// writes to [`JobOptions::bpm`] as it changes, see [`parse_bpm`].)
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JobForm {
    pub url: String,
    /// The official instrumental as a YouTube link (used when no file is picked for it).
    pub inst_url: String,
    pub lyrics: String,
    /// The processed song picked for redoing MIDI.
    pub song: Option<String>,
}

/// Why the source (or the official instrumental) can't be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceError {
    NeedFile,
    FileGone,
    NeedUrl,
    BadUrl,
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
                        message: engine_message(&err),
                        traceback,
                    },
                }
            }
        }
    }
}

/// The sidecar writes its messages for the user; `Display` would add the error code.
fn engine_message(err: &vopre_sidecar::Error) -> String {
    match err {
        vopre_sidecar::Error::Rpc { message, .. } => message.clone(),
        err => err.to_string(),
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

/// The song being deleted.
struct Deleting {
    name: String,
    /// `None`: whichever song has the name.
    dir: Option<PathBuf>,
}

impl Deleting {
    fn is(&self, song: &OpenSong) -> bool {
        let dir = self.dir.as_ref().unwrap_or(&song.dir);
        *song
            == OpenSong {
                name: self.name.clone(),
                dir: dir.clone(),
            }
    }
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

/// The local files and folders among dropped `file:` URLs.
pub fn local_paths(uris: &[String]) -> Vec<PathBuf> {
    uris.iter()
        .filter_map(|uri| url::Url::parse(uri).ok())
        .filter(|url| url.scheme() == "file")
        .filter_map(|url| url.to_file_path().ok())
        .collect()
}

/// The BPM box's text as an option value; 0 (detect it) for anything that isn't a number.
pub fn parse_bpm(text: &str) -> f64 {
    text.trim()
        .parse::<f64>()
        .unwrap_or(0.0)
        .clamp(0.0, MAX_BPM)
}

pub fn format_bpm(bpm: f64) -> String {
    if bpm.fract() == 0.0 {
        format!("{bpm:.0}")
    } else {
        format!("{bpm}")
    }
}

pub struct JobModel {
    pub mode: JobMode,
    pub options: JobOptions,
    pub use_gpu: bool,
    pub gpu_limit_pct: u32,
    source_kind: SourceKind,
    pub file: Option<PathBuf>,
    pub inst_file: Option<PathBuf>,
    /// One-off output base folder chosen for this job; overrides `options.output_dir`.
    pub output_dir_override: Option<PathBuf>,
    /// Model ids not downloaded yet (checked on start and after each download).
    pub missing: HashSet<String>,
    /// Exact download sizes where known without the network (`vopre_env::known_sizes`).
    pub known_sizes: BTreeMap<String, u64>,
    pub rotator: MessageRotator,
    run: Run,
    ticks: u64,
    /// The job in `run`, kept after its end until the result is dismissed.
    job: Option<Job>,
    deleting: Option<Deleting>,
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
    /// The song picked under "Processed songs", whether or not it is in view.
    saved: Saved,
    /// It was picked after the last run ended, so it shows instead of how that ended.
    saved_first: bool,
    /// The newest [`InfoRequest`] for `saved`, 0 for none; answers to others don't count.
    saved_request: u64,
    last_info_id: u64,
}

impl JobModel {
    pub fn new(options: JobOptions, use_gpu: bool, gpu_limit_pct: u32) -> Self {
        Self {
            mode: JobMode::Separate,
            options,
            use_gpu,
            gpu_limit_pct,
            source_kind: SourceKind::Url,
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
            saved: Saved::None,
            saved_first: false,
            saved_request: 0,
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
    /// it for a text in [`JobForm`] and after setting a field directly.
    pub fn form_changed(&mut self) {
        self.form_revision += 1;
    }

    /// Nothing in the forms changed since the last job ended.
    pub(crate) fn run_result_is_fresh(&self) -> bool {
        self.run_ended_at == self.form_revision
    }

    /// A download of the model library ended, so its result is newer than the forms.
    pub fn library_download_ended(&mut self) {
        self.download_ended_at = self.form_revision;
    }

    pub(crate) fn download_result_is_fresh(&self) -> bool {
        self.download_ended_at == self.form_revision
    }

    /// Switch the tab. A running job keeps its own mode. Returns whether it changed.
    pub fn set_mode(&mut self, mode: JobMode) -> bool {
        let change = self.mode != mode;
        self.mode = mode;
        change
    }

    /// Returns whether anything changed.
    pub fn set_compute(&mut self, use_gpu: bool, gpu_limit_pct: u32) -> bool {
        let clamped = gpu_limit_pct.clamp(MIN_GPU_LIMIT_PCT, MAX_GPU_LIMIT_PCT);
        let change = self.use_gpu != use_gpu || self.gpu_limit_pct != clamped;
        self.use_gpu = use_gpu;
        self.gpu_limit_pct = clamped;
        change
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

    /// The models the current options use, in download order (as `ModelCatalog::required_for`).
    pub fn job_models(&self, catalog: &ModelCatalog, form: &JobForm) -> Vec<(String, ModelRole)> {
        // Only the kind of source matters here.
        let source = match self.source_kind {
            SourceKind::Song => Source::Song {
                name: String::new(),
                dir: None,
            },
            _ => Source::Url(String::new()),
        };
        models_of(catalog, &self.form_params(self.mode, catalog, form, source))
    }

    /// Models a job with the current options and this source needs that aren't downloaded.
    pub fn required_missing(
        &self,
        catalog: &ModelCatalog,
        form: &JobForm,
        source: &Source,
    ) -> MissingModels {
        let params = self.form_params(self.mode, catalog, form, source.clone());
        self.missing_for(catalog, &params)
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

    /// Changed with [`Self::choose_source`], [`Self::set_source_kind`] and by dropping a file.
    pub fn source_kind(&self) -> SourceKind {
        self.source_kind
    }

    /// A new song comes from a file or a link now; also during a job. Returns whether it changed.
    /// ([`SourceKind::Song`] only goes through [`Self::set_source_kind`].)
    pub fn choose_source(&mut self, kind: SourceKind) -> bool {
        let change = kind != SourceKind::Song && self.source_kind != kind;
        if change {
            self.source_kind = kind;
            self.form_changed();
        }
        change
    }

    /// Use `path` as the song, if it is audio we can read.
    pub fn pick_file(&mut self, path: PathBuf) -> Result<(), SourceError> {
        if !is_supported_audio(&path) {
            return Err(SourceError::Unsupported);
        }
        self.file = Some(path);
        self.form_changed();
        Ok(())
    }

    /// Whether dropped files are taken: not while a job runs or a song is being deleted.
    pub fn takes_files(&self) -> bool {
        self.is_free()
    }

    /// [`Self::pick_dropped`], unless a job or a deletion is at work.
    pub fn drop_files(&mut self, paths: Vec<PathBuf>) -> Option<Result<(), SourceError>> {
        if !self.takes_files() {
            return None;
        }
        self.pick_dropped(paths)
    }

    /// Files were dropped on the screen: use the first that is audio we can read as the song,
    /// whatever kind of source was chosen before. With none, the source stays as it was. `None`
    /// when the drop doesn't count, as it has no files (a link).
    pub fn pick_dropped(&mut self, paths: Vec<PathBuf>) -> Option<Result<(), SourceError>> {
        if paths.is_empty() {
            return None;
        }
        // A folder can be named like a song.
        let audio = paths
            .into_iter()
            .find(|path| is_supported_audio(path) && !path.is_dir());
        let Some(path) = audio else {
            return Some(Err(SourceError::Unsupported));
        };
        self.source_kind = SourceKind::File;
        Some(self.pick_file(path))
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

    /// The official instrumental's link: `None` when a file is picked or the box is empty.
    pub fn inst_link(&self, form: &JobForm) -> Result<Option<String>, SourceError> {
        if self.inst_file.is_some() {
            return Ok(None);
        }
        let link = form.inst_url.trim();
        if link.is_empty() {
            Ok(None)
        } else if is_web_link(link) {
            Ok(Some(link.to_string()))
        } else {
            Err(SourceError::InstBadUrl)
        }
    }

    pub fn source(&self, form: &JobForm) -> Result<Source, SourceError> {
        match self.source_kind {
            SourceKind::File => match &self.file {
                Some(path) if path.is_file() => Ok(Source::File(path.clone())),
                Some(_) => Err(SourceError::FileGone),
                None => Err(SourceError::NeedFile),
            },
            SourceKind::Url => {
                let url = form.url.trim();
                if is_web_link(url) {
                    Ok(Source::Url(url.to_string()))
                } else if url.is_empty() {
                    Err(SourceError::NeedUrl)
                } else {
                    Err(SourceError::BadUrl)
                }
            }
            SourceKind::Song => form
                .song
                .clone()
                .map(|name| Source::Song { name, dir: None })
                .ok_or(SourceError::NeedSong),
        }
    }

    // -- starting -----------------------------------------------------------------------

    /// Only what the screen with Start in its sidebar asks for; [`Self::page_blocker`] has every
    /// reason.
    pub fn start_blocker(
        &self,
        catalog: &ModelCatalog,
        library_busy: bool,
    ) -> Option<StartBlocker> {
        let from_song = self.source_kind == SourceKind::Song;
        self.options_blocker(catalog, from_song, library_busy)
    }

    fn options_blocker(
        &self,
        catalog: &ModelCatalog,
        from_song: bool,
        library_busy: bool,
    ) -> Option<StartBlocker> {
        if library_busy {
            return Some(StartBlocker::LibraryBusy);
        }
        lacks_model(catalog, self.mode, &self.options, from_song).then_some(StartBlocker::NeedModel)
    }

    /// Check the source and build the parameters of `job.run`.
    pub fn checked_params(
        &self,
        catalog: &ModelCatalog,
        form: &JobForm,
    ) -> Result<JobRunParams, SourceError> {
        self.new_song_params(self.mode, catalog, form)
    }

    fn new_song_params(
        &self,
        mode: JobMode,
        catalog: &ModelCatalog,
        form: &JobForm,
    ) -> Result<JobRunParams, SourceError> {
        let mut params = self.form_params(mode, catalog, form, self.source(form)?);
        // Redoing MIDI doesn't use the official instrumental, whatever its box holds.
        if !matches!(params.source, Source::Song { .. }) {
            if self.inst_file.as_ref().is_some_and(|path| !path.is_file()) {
                return Err(SourceError::InstFileGone);
            }
            params.inst_file = self.inst_file.clone();
            params.inst_url = self.inst_link(form)?;
            params.output_dir = self.effective_output_dir();
        }
        Ok(params)
    }

    // -- running ------------------------------------------------------------------------

    pub fn run(&self) -> &Run {
        &self.run
    }

    pub fn is_busy(&self) -> bool {
        matches!(self.run, Run::Downloading { .. } | Run::Running { .. })
    }

    /// No job and no deletion is running. Else the source and the song list are off.
    pub fn is_free(&self) -> bool {
        !self.is_busy() && !self.is_deleting()
    }

    /// The job's missing models are being downloaded; the token stops it.
    pub fn begin_download(&mut self, ids: Vec<String>) -> CancelToken {
        self.forget_saved();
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

    pub fn download_failed(&mut self, err: vopre_env::Error) {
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
        self.forget_saved();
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
            }),
            started: now,
            cancelling: false,
        };
        self.ticks = 0;
    }

    /// The job could not even be sent.
    pub fn request_failed(&mut self, err: &vopre_sidecar::Error) {
        self.forget_saved();
        self.forget_ended_job();
        self.engine_stopped |= matches!(err, vopre_sidecar::Error::Exited);
        self.end_run(Run::Failed(JobError::Engine {
            message: engine_message(err),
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
    /// when it found some missing and that wasn't tried yet (`after_download`); the run state
    /// stays as it is then, for [`Self::begin_download`] to replace.
    pub fn finish_run(
        &mut self,
        result: Result<JobResult, vopre_sidecar::Error>,
        after_download: bool,
        now: Instant,
    ) -> Option<Vec<String>> {
        let (started, last_stage) = match &self.run {
            Run::Running { started, stage, .. } => (*started, *stage),
            _ => (now, None),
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

    // -- deleting the song in view ------------------------------------------------------

    pub fn is_deleting(&self) -> bool {
        self.deleting.is_some()
    }

    /// The song in view, saved or finished, as `songs.delete` wants it; `None` when there is none,
    /// the sidecar would refuse it, or a song is being deleted already.
    pub fn song_to_delete(&self) -> Option<SongsDeleteParams> {
        if self.is_deleting() {
            return None;
        }
        let (name, dir) = match (self.saved_in_view(), &self.run) {
            (Saved::Ready(song), _) if song.can_delete => (&song.name, &song.dir),
            (Saved::None, Run::Done { result, .. }) => (&result.song, &result.song_dir),
            _ => return None,
        };
        Some(SongsDeleteParams {
            name: name.clone(),
            dir: dir.clone(),
        })
    }

    /// As [`Self::begin_delete_song`], for whichever song has the name `name`.
    pub fn begin_delete(&mut self, name: &str) -> bool {
        self.begin_deletion(name, None)
    }

    /// Returns whether the deletion of `song` may go ahead: no job, no cache cleanup and no other
    /// deletion is running. The caller then closes the player before it sends `songs.delete`.
    pub fn begin_delete_song(&mut self, song: &SongsDeleteParams) -> bool {
        self.begin_deletion(&song.name, Some(&song.dir))
    }

    fn begin_deletion(&mut self, name: &str, dir: Option<&Path>) -> bool {
        let start = self.can_delete_now();
        if start {
            let deleting = Deleting {
                name: name.to_string(),
                dir: dir.map(Path::to_path_buf),
            };
            if let Some(open) = self.open_song().filter(|open| deleting.is(open)).cloned() {
                self.drop_open_request(&open);
            }
            self.deleting = Some(deleting);
            self.drop_info_request();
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
            Err(vopre_sidecar::Error::Rpc { message, .. }) => Err(message),
            Err(err) => Err(err.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use vopre_protocol::{Language, SepMode, error_code};

    use super::*;
    use crate::settings::{SepMethod, Tier};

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
        // Whichever of the two sources is chosen.
        let form = JobForm {
            song: Some("Demo".into()),
            ..url_form()
        };
        let params = job.checked_params(&catalog(), &form).unwrap();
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
        assert_eq!(parse_bpm(" 127.5 "), 127.5);
        assert_eq!(parse_bpm("9999"), MAX_BPM);
        assert_eq!(parse_bpm("-3"), 0.0);
        assert_eq!(parse_bpm("fast"), 0.0);
        assert_eq!(parse_bpm(""), 0.0);
    }

    #[test]
    fn source_checks_each_kind() {
        let mut job = model();
        let mut form = JobForm::default();
        assert_eq!(source(&job, &form), Err(SourceError::NeedUrl));
        form.url = "youtube.com/x".into();
        assert_eq!(source(&job, &form), Err(SourceError::BadUrl));
        assert_eq!(source(&job, &url_form()), Ok("https://youtu.be/abc".into()));

        job.source_kind = SourceKind::Song;
        assert_eq!(source(&job, &form), Err(SourceError::NeedSong));
        form.song = Some("Demo".into());
        assert_eq!(source(&job, &form), Ok("Demo".into()));

        job.source_kind = SourceKind::File;
        assert_eq!(source(&job, &form), Err(SourceError::NeedFile));
        assert_eq!(
            job.pick_file("song.ogg".into()),
            Err(SourceError::Unsupported)
        );
        assert_eq!(job.file, None, "a refused file isn't kept");
        let path =
            std::env::temp_dir().join(format!("vopre-core-source-{}.wav", std::process::id()));
        std::fs::write(&path, b"").unwrap();
        assert_eq!(job.pick_file(path.clone()), Ok(()));
        assert_eq!(source(&job, &form), Ok(path.display().to_string()));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(source(&job, &form), Err(SourceError::FileGone));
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
        job.set_mode(JobMode::Mmo);
        job.source_kind = SourceKind::Song;
        // A link has no paths.
        assert_eq!(job.drop_files(Vec::new()), None);
        // Nothing usable: all stays as it was.
        let refused = Some(Err(SourceError::Unsupported));
        assert_eq!(job.drop_files(vec!["cover.jpg".into()]), refused);
        let folder =
            std::env::temp_dir().join(format!("vopre-core-drop-{}.mp3", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let dropped = job.drop_files(vec![folder.clone()]);
        let mixed = model().drop_files(vec![folder.clone(), "song.mp3".into()]);
        std::fs::remove_dir(&folder).unwrap();
        assert_eq!(dropped, refused, "a folder isn't a song, whatever its name");
        assert_eq!(mixed, Some(Ok(())));
        assert_eq!((job.source_kind, &job.file), (SourceKind::Song, &None));

        // The first audio file among several.
        let several = ["cover.jpg", "one.FLAC", "two.mp3"].map(PathBuf::from);
        assert_eq!(job.drop_files(several.to_vec()), Some(Ok(())));
        assert_eq!(job.source_kind, SourceKind::File);
        assert_eq!(job.file, Some("one.FLAC".into()));
        assert_eq!(job.mode, JobMode::Mmo, "the tab stays");
        assert_eq!(job.drop_files(vec!["notes.txt".into()]), refused);
        assert_eq!(
            job.file,
            Some("one.FLAC".into()),
            "a refused file isn't kept"
        );
    }

    #[test]
    fn dropped_files_are_ignored_while_busy() {
        let ignores = |job: &mut JobModel| {
            let dropped = job.drop_files(vec!["song.mp3".into()]);
            !job.takes_files() && dropped.is_none() && job.file.is_none()
        };
        let mut job = model();
        job.begin_download(vec!["a".into()]);
        assert!(ignores(&mut job));
        running(&mut job, Instant::now());
        assert!(ignores(&mut job));
        job.finish_run(Ok(result()), false, Instant::now());
        assert!(job.begin_delete("Demo"));
        assert!(ignores(&mut job));
        job.finish_delete(Ok(SongsDeleteResult { kept: Vec::new() }))
            .unwrap();
        assert_eq!(job.drop_files(vec!["song.mp3".into()]), Some(Ok(())));
    }

    #[test]
    fn official_instrumental_is_a_file_or_a_link() {
        let mut job = model();
        let mut form = url_form();
        assert_eq!(job.inst_link(&form), Ok(None));
        form.inst_url = "nope".into();
        assert_eq!(
            job.checked_params(&catalog(), &form).err(),
            Some(SourceError::InstBadUrl)
        );
        form.inst_url = " https://youtu.be/inst ".into();
        let params = job.checked_params(&catalog(), &form).unwrap();
        assert_eq!(params.inst_url.as_deref(), Some("https://youtu.be/inst"));

        // A picked file wins, even over a bad link.
        form.inst_url = "nope".into();
        assert_eq!(
            job.pick_inst_file("inst.txt".into()),
            Err(SourceError::Unsupported)
        );
        let path = std::env::temp_dir().join(format!("vopre-core-inst-{}.wav", std::process::id()));
        std::fs::write(&path, b"").unwrap();
        job.pick_inst_file(path.clone()).unwrap();
        let params = job.checked_params(&catalog(), &form).unwrap();
        assert_eq!(params.inst_url, None);
        assert_eq!(params.inst_file.as_ref(), Some(&path));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            job.checked_params(&catalog(), &form).err(),
            Some(SourceError::InstFileGone)
        );

        // The song's own problem is reported first.
        job.inst_file = None;
        form.url.clear();
        assert_eq!(
            job.checked_params(&catalog(), &form).err(),
            Some(SourceError::NeedUrl)
        );
    }

    #[test]
    fn redoing_midi_ignores_the_source_extras() {
        let mut job = with_midi(model());
        job.source_kind = SourceKind::Song;
        job.inst_file = Some("inst.wav".into());
        job.output_dir_override = Some("out".into());
        let form = JobForm {
            inst_url: "nope".into(),
            song: Some("Demo".into()),
            ..JobForm::default()
        };
        let params = job.checked_params(&catalog(), &form).unwrap();
        assert!(matches!(params.source, Source::Song { name, .. } if name == "Demo"));
        assert_eq!(
            (params.inst_file, params.inst_url, params.output_dir),
            (None, None, None)
        );
        assert!(params.run_main_midi && params.run_backing_midi);
    }

    #[test]
    fn params_follow_the_options_and_the_tab() {
        let mut job = with_midi(model());
        job.options.lyric_enabled = true;
        job.options.output_dir = Some("default".into());
        let mut form = url_form();
        form.lyrics = "la la\n".into();
        let params = job.checked_params(&catalog(), &form).unwrap();
        assert_eq!(params.sep_mode, SepMode::Balanced);
        assert_eq!(params.dereverb.as_deref(), Some("mbr.ckpt"));
        assert_eq!(params.gpu_limit_pct, 80);
        assert_eq!(params.output_dir, Some("default".into()));
        assert_eq!(params.lyric.unwrap().reference_lyrics, "la la\n");
        assert!(params.reuse_stem_cache);

        job.output_dir_override = Some("once".into());
        assert!(job.set_mode(JobMode::Mmo));
        assert!(!job.set_mode(JobMode::Mmo));
        let params = job.checked_params(&catalog(), &form).unwrap();
        assert_eq!(params.output_dir, Some("once".into()));
        assert!(!params.run_main_midi && !params.run_backing_midi);
        assert_eq!((params.dereverb, params.lyric), (None, None));
    }

    #[test]
    fn only_a_link_keeps_its_video() {
        let mut job = model();
        let mut form = url_form();
        form.song = Some("Demo".into());
        let keeps = |job: &JobModel| job.checked_params(&catalog(), &form).unwrap().keep_video;
        assert!(!keeps(&job), "off unless asked for");
        job.options.keep_video = true;
        assert!(keeps(&job));
        job.set_mode(JobMode::Mmo);
        assert!(keeps(&job));
        job.source_kind = SourceKind::Song;
        assert!(!keeps(&job));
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
        let form = url_form();
        let ids = |job: &JobModel| -> Vec<String> {
            job.job_models(&catalog, &form)
                .into_iter()
                .map(|(id, _)| id)
                .collect()
        };
        let mut job = model();
        assert_eq!(
            ids(&job),
            ["ft.onnx", "kara2.onnx", "audio-separator:lists"]
        );
        job = with_midi(job);
        assert_eq!(
            ids(&job),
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
        job.source_kind = SourceKind::Song;
        job.options.run_backing_midi = false;
        assert_eq!(
            ids(&job),
            [
                "mbr.ckpt",
                "game:medium",
                "audio-separator:lists",
                "beat_this"
            ]
        );

        job.missing = HashSet::from(["mbr.ckpt".to_string(), "unrelated".to_string()]);
        job.known_sizes = BTreeMap::from([("mbr.ckpt".to_string(), 100)]);
        let missing = job.required_missing(
            &catalog,
            &form,
            &Source::Song {
                name: "Demo".into(),
                dir: None,
            },
        );
        assert_eq!(missing.ids, ["mbr.ckpt"]);
        assert_eq!((missing.bytes, missing.unknown), (100, 0));
    }

    #[test]
    fn start_is_blocked_by_the_library_and_by_steps_without_a_model() {
        let catalog = catalog();
        let mut job = model();
        assert_eq!(job.start_blocker(&catalog, false), None);
        assert_eq!(
            job.start_blocker(&catalog, true),
            Some(StartBlocker::LibraryBusy)
        );
        // This catalog has no Quality tier, so manual mode has nothing to fall back on.
        job.options.method = SepMethod::Manual;
        job.options.tier = Tier::Quality;
        assert_eq!(
            job.start_blocker(&catalog, false),
            Some(StartBlocker::NeedModel)
        );
        // Redoing MIDI doesn't separate, but its de-reverb step needs a model.
        job.source_kind = SourceKind::Song;
        assert_eq!(job.start_blocker(&catalog, false), None);
        job = with_midi(job);
        assert_eq!(
            job.start_blocker(&catalog, false),
            Some(StartBlocker::NeedModel)
        );
        job.options.manual.dereverb = false;
        assert_eq!(job.start_blocker(&catalog, false), None);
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
    fn run_takes_its_own_progress_and_finishes() {
        let t0 = Instant::now();
        let mut job = model();
        assert!(!job.tick());
        running(&mut job, t0);
        assert!(job.set_mode(JobMode::Mmo), "for the next job");
        assert_eq!(job.job().unwrap().params.mode, JobMode::Separate);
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
        assert!(job.begin_delete("Demo"));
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
    fn a_finished_song_can_be_deleted() {
        let t0 = Instant::now();
        let mut job = model();
        assert!(job.song_to_delete().is_none());
        running(&mut job, t0);
        assert!(job.song_to_delete().is_none());
        assert!(!job.begin_delete("Demo"), "not while a job runs");
        assert!(!job.is_deleting());
        job.finish_run(Ok(result()), false, t0);

        let song = job.song_to_delete().unwrap();
        assert_eq!(song.name, "Demo");
        assert_eq!(song.dir, Path::new("songs/Demo"));
        assert!(job.begin_delete(&song.name));
        assert!(job.is_deleting());
        assert!(!job.begin_delete("Another"), "only once");
        assert!(job.song_to_delete().is_none());

        // Refused: the sidecar's words without the error code, and the result stays.
        assert_eq!(
            job.finish_delete(Err(rpc(-32603, json!(null)))),
            Err("boom".to_string())
        );
        assert!(!job.is_deleting());
        assert!(matches!(job.run(), Run::Done { .. }));

        assert!(job.begin_delete("Demo"));
        let kept = SongsDeleteResult {
            kept: vec!["take 1.wav".into(), "notes.txt".into()],
        };
        assert_eq!(job.finish_delete(Ok(kept)), Ok(2));
        assert!(matches!(job.run(), Run::Idle));
        assert!(job.song_to_delete().is_none());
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
