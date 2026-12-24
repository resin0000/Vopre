//! The job screen: source and options on the left, the job's state and result on the right.
//!
//! `JobModel` (vopre-core) has the logic. It sits in a `Stored`; two counters tell the views to
//! read it again: `form_changed` for the options, the source and the installed models,
//! `run_changed` for the run, whose progress comes several times a second.

mod actions;
mod run;
mod running;
mod status;
pub(crate) mod texts;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nsh_core::prelude::*;
use vopre_core::closing::Work;
use vopre_core::engine::Engine;
use vopre_core::job::{JobForm, JobModel, SourceError};
use vopre_core::settings::JobOptions;
use vopre_protocol::{JobMode, JobProgress, PreviewTrack, SepStep};

pub(crate) use self::actions::Songs;

use self::status::Phase;
use crate::activity::Activity;
use crate::create::PresetDialog;
use crate::player::Player;
use crate::services::work;

pub struct JobProps {
    pub engine: Arc<Engine>,
    pub options: JobOptions,
    pub use_gpu: bool,
    pub gpu_limit_pct: u32,
    pub activity: Activity,
}

pub enum JobEvent {
    /// The user changed an option: all of them, to save.
    OptionsChanged(Box<JobOptions>),
    ComputeChanged {
        use_gpu: bool,
        gpu_limit_pct: u32,
    },
    /// A job is done or has failed. Not when the user cancelled it.
    Ended,
    /// A song's files are gone: the shell has Settings measure the cache again.
    SongDeleted,
}

/// Lives as long as the engine; its view comes and goes with the tabs. `JobModel` (vopre-core)
/// has the logic. This screen also: loads the songs in `new`, keeps `activity.set_job_busy` and
/// `is_busy` true while it downloads or runs, follows `activity.models_revision()`, cancels its
/// download in a `cleanup`, plays the sounds, and owns the [`Player`](crate::player::Player) and
/// the model picker's dialog.
#[derive(Clone, Copy)]
pub struct Job(Stored<Screen>);

/// The parts of the screen. Apart from [`Job`] because it is large to pass around.
#[derive(Clone, Copy)]
pub(crate) struct Screen {
    pub(crate) scope: Owner,
    engine: Stored<Arc<Engine>>,
    pub(crate) activity: Activity,
    emit: Stored<Box<dyn Fn(JobEvent)>>,
    pub(crate) model: Stored<JobModel>,
    pub(crate) form_changed: Signal<u64>,
    run_changed: Signal<u64>,
    /// What the right side shows, unless it is a saved song; `busy` follows from it.
    phase: Signal<Phase>,
    pub(crate) busy: Signal<bool>,
    /// A job runs or a song is being deleted: the source and the song list are off.
    pub(crate) source_locked: Signal<bool>,

    // What the user typed or picked; the options are in `model`.
    pub(crate) url: Signal<String>,
    /// The official instrumental as a YouTube link (used when no file is picked for it).
    pub(crate) inst_url: Signal<String>,
    pub(crate) lyrics: Signal<String>,
    /// `None` while the box is empty, which counts as 0.
    pub(crate) bpm: Signal<Option<f64>>,
    pub(crate) song: Signal<Option<String>>,
    pub(crate) songs: Signal<Songs>,
    /// The last list that was read. It stays while the songs are read again or that fails.
    pub(crate) song_names: Signal<Vec<String>>,
    /// Shown under the source when Start was pressed without a usable one.
    pub(crate) source_error: Signal<Option<SourceError>>,

    pub(crate) show_midi: Signal<bool>,
    pub(crate) show_lyrics: Signal<bool>,
    pub(crate) show_job_models: Signal<bool>,
    show_error_detail: Signal<bool>,
    /// The step the open model picker is for.
    pub(crate) picking: Signal<Option<SepStep>>,
    pub(crate) preset_dialog: Signal<Option<PresetDialog>>,

    /// Plays the song in view, finished or saved.
    pub(crate) player: Signal<Option<Player>>,
    /// What `player` was opened with; empty without one.
    player_tracks: Stored<Vec<PreviewTrack>>,
    /// The download, the run or the deletion under way.
    pub(crate) task: Stored<Option<Spawned<()>>>,
    ticker: Stored<Option<Spawned<()>>>,
    songs_task: Stored<Option<Spawned<()>>>,

    pub(crate) root: ElementRef,
    pub(crate) options_area: ElementRef,
    pub(crate) url_box: ElementRef,
    pub(crate) inst_url_box: ElementRef,
}

impl Job {
    pub fn new(props: JobProps, on_event: impl Fn(JobEvent) + 'static) -> Self {
        Self(stored(Screen::new(props, on_event)))
    }

    /// The screen shows again after the model library was closed over it: take the keyboard focus
    /// back so the player's keys work.
    pub fn focus(self) {
        self.0.get().focus();
    }

    /// Downloading models or processing. Tracked: the shell blocks the other mode's tab with it.
    pub fn is_busy(self) -> bool {
        self.0.get().busy.get()
    }

    /// What closing the app would cut short. Tracked.
    pub fn unfinished(self) -> Option<Work> {
        self.0.get().read_run(JobModel::unfinished)
    }

    /// Which of the two tabs this screen shows. Tracked.
    pub fn mode(self) -> JobMode {
        self.0.get().mode()
    }

    /// The other tab was picked. The shell doesn't call it while a job runs. Emits
    /// `OptionsChanged` only if an option changes with it (as `JobModel::set_mode` says).
    pub fn set_mode(self, mode: JobMode) {
        self.0.get().set_mode(mode);
    }

    /// Settings changed one of these: take it over without emitting `OptionsChanged` or
    /// `ComputeChanged`, the shell saves it.
    pub fn set_sound(self, sound: bool) {
        self.0.get().set_sound(sound);
    }

    pub fn set_gpu_limit(self, pct: u32) {
        self.0.get().set_gpu_limit(pct);
    }

    pub fn set_default_output_dir(self, dir: Option<PathBuf>) {
        self.0.get().set_default_output_dir(dir);
    }

    /// Read the list of processed songs again (the cache was cleared).
    pub fn load_songs(self) {
        self.0.get().load_songs();
    }

    /// The engine's `job.progress`, in order. Ignore those of another request
    /// (`JobModel::on_progress` does).
    pub fn on_progress(self, progress: &JobProgress) {
        self.0.get().on_progress(progress);
    }

    /// The engine process ended by itself. The shell shows the banner; a running job failed.
    pub fn on_engine_exited(self) {
        self.0.get().on_engine_exited();
    }

    pub fn view(self) -> AnyElement {
        self.0.get().view()
    }
}

impl Screen {
    fn new(props: JobProps, on_event: impl Fn(JobEvent) + 'static) -> Self {
        let JobProps {
            engine,
            options,
            use_gpu,
            gpu_limit_pct,
            activity,
        } = props;
        let bpm = options.bpm;
        let mut model = JobModel::new(options, use_gpu, gpu_limit_pct);
        model.refresh_models(engine.data(), &engine.catalog);
        let this = Self {
            scope: Owner::current(),
            engine: stored(engine),
            activity,
            emit: stored(Box::new(on_event)),
            model: stored(model),
            form_changed: signal(0),
            run_changed: signal(0),
            phase: signal(Phase::Idle),
            busy: signal(false),
            source_locked: signal(false),
            url: signal(String::new()),
            inst_url: signal(String::new()),
            lyrics: signal(String::new()),
            bpm: signal(Some(bpm)),
            song: signal(None),
            songs: signal(Songs::Loading),
            song_names: signal(Vec::new()),
            source_error: signal(None),
            show_midi: signal(false),
            show_lyrics: signal(false),
            show_job_models: signal(false),
            show_error_detail: signal(false),
            picking: signal(None),
            preset_dialog: signal(None),
            player: signal_with(None, SignalEquals::Never),
            player_tracks: stored(Vec::new()),
            task: stored(None),
            ticker: stored(None),
            songs_task: stored(None),
            root: element_ref(),
            options_area: element_ref(),
            url_box: element_ref(),
            inst_url_box: element_ref(),
        };
        this.follow_installed_models();
        this.request_songs();
        this
    }

    pub(crate) fn focus(self) {
        // Later: the view may only be made in this update.
        work::after(self.scope, Duration::ZERO, move || self.root.focus());
    }

    pub(crate) fn mode(self) -> JobMode {
        self.read(|model| model.mode)
    }

    fn set_mode(self, mode: JobMode) {
        self.change(|model| {
            model.set_mode(mode);
            true
        });
    }

    fn set_sound(self, sound: bool) {
        self.change(|model| model.edit_options(|o| o.sound = sound));
    }

    fn set_gpu_limit(self, pct: u32) {
        self.change(|model| model.set_compute(model.use_gpu, pct));
    }

    fn set_default_output_dir(self, dir: Option<PathBuf>) {
        self.change(|model| model.edit_options(|o| o.output_dir = dir));
    }

    fn load_songs(self) {
        self.songs.set(Songs::Loading);
        self.request_songs();
    }

    fn on_progress(self, progress: &JobProgress) {
        let now = Instant::now();
        if self.model.with(|model| model.on_progress(progress, now)) {
            self.touch_run();
        }
    }

    fn on_engine_exited(self) {
        if self.model.with(JobModel::engine_exited) {
            self.stop_ticker();
            if let Some(task) = self.task.replace(None) {
                task.cancel();
            }
            self.on_job_ended();
        }
    }

    fn view(self) -> AnyElement {
        self.bind_keys();
        self.focus();
        let root = view()
            .element_ref(&self.root)
            .focusable(true)
            .flex_1()
            .min_h_0()
            .flex_row()
            .child(self.sidebar())
            .child(self.status())
            .child(self.picker_dialog())
            .child(self.preset_name_dialog());
        self.accept_files(root).into_element()
    }

    // -- the model ----------------------------------------------------------------------

    /// Read the options, the source or the installed models. Tracked.
    pub(crate) fn read<R>(self, f: impl FnOnce(&JobModel) -> R) -> R {
        self.form_changed.get();
        self.model.with(|model| f(model))
    }

    /// Read the state of the run. Tracked.
    pub(crate) fn read_run<R>(self, f: impl FnOnce(&JobModel) -> R) -> R {
        self.run_changed.get();
        self.model.with(|model| f(model))
    }

    /// An option. Tracked.
    pub(crate) fn option<R>(self, f: impl FnOnce(&JobOptions) -> R) -> R {
        self.read(|model| f(&model.options))
    }

    /// Change what `read` shows; `f` says whether it did.
    pub(crate) fn change(self, f: impl FnOnce(&mut JobModel) -> bool) -> bool {
        let changed = self.model.with(f);
        if changed {
            self.form_changed.update(|n| *n += 1);
        }
        changed
    }

    fn touch_run(self) {
        self.run_changed.update(|n| *n += 1);
    }

    pub(crate) fn engine(self) -> Arc<Engine> {
        self.engine.get()
    }

    pub(crate) fn send(self, event: JobEvent) {
        self.emit.with(|emit| emit(event));
    }

    /// What the user typed, for the logic in `vopre_core::job`. Tracked.
    pub(crate) fn form(self) -> JobForm {
        JobForm {
            url: self.url.get(),
            inst_url: self.inst_url.get(),
            lyrics: self.lyrics.get(),
            song: self.song.get(),
        }
    }
}
