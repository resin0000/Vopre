//! Running jobs: the engine, the model and the run, with its download and progress.
//!
//! `JobModel` (vopre-core) has the logic. It sits in a `Stored`; two counters tell the views to
//! read it again: `form_changed` for the options, the source and the installed models,
//! `run_changed` for the run, whose progress comes several times a second.
//!
//! `create` (the form) and `songs` (what was made) each hold a [`JobHandle`]. This module knows
//! neither: who needs to follow the run says so with [`JobHandle::follow`].

mod actions;
mod run;
mod running;
mod status;
pub mod texts;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use nsh_core::prelude::*;
use vopre_core::closing::Work;
use vopre_core::engine::Engine;
use vopre_core::job::JobModel;
use vopre_core::settings::JobOptions;
use vopre_protocol::{JobMode, JobProgress};

pub use self::status::Phase;
use crate::activity::Activity;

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
}

/// What [`JobHandle::follow`] hears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunChange {
    /// The run, the saved song or a deletion got into a new state. Comes before the views hear of
    /// it, in the same update.
    State,
    /// A job ended, however it did, and may have written a song's files. Once per job, after its
    /// `State` and [`JobEvent::Ended`].
    Ended,
}

type Follower = Rc<dyn Fn(RunChange)>;

/// The model and the run. Lives as long as the engine. It keeps `activity.set_job_busy` and
/// `busy` true while it downloads or runs, follows `activity.models_revision()`, cancels its
/// download in a `cleanup` and plays the sounds.
#[derive(Clone, Copy)]
pub struct JobHandle {
    /// The engine's screens share this owner.
    pub scope: Owner,
    engine: Stored<Arc<Engine>>,
    pub activity: Activity,
    emit: Stored<Box<dyn Fn(JobEvent)>>,
    follower: Stored<Option<Follower>>,
    pub model: Stored<JobModel>,
    form_changed: Signal<u64>,
    run_changed: Signal<u64>,
    /// What the run is doing; `busy` follows from it.
    pub phase: Signal<Phase>,
    pub busy: Signal<bool>,
    /// A job runs or a song is being deleted: the source and the song list are off.
    pub source_locked: Signal<bool>,
    show_error_detail: Signal<bool>,
    /// The download or the run under way.
    task: Stored<Option<Spawned<()>>>,
    ticker: Stored<Option<Spawned<()>>>,
}

impl JobHandle {
    /// Call it, and `new` of `create` and `songs`, under the owner made for the engine.
    pub fn new(props: JobProps, on_event: impl Fn(JobEvent) + 'static) -> Self {
        let JobProps {
            engine,
            options,
            use_gpu,
            gpu_limit_pct,
            activity,
        } = props;
        let mut model = JobModel::new(options, use_gpu, gpu_limit_pct);
        model.refresh_models(engine.data(), &engine.catalog);
        let this = Self {
            scope: Owner::current(),
            engine: stored(engine),
            activity,
            emit: stored(Box::new(on_event)),
            follower: stored(None),
            model: stored(model),
            form_changed: signal(0),
            run_changed: signal(0),
            phase: signal(Phase::Idle),
            busy: signal(false),
            source_locked: signal(false),
            show_error_detail: signal(false),
            task: stored(None),
            ticker: stored(None),
        };
        this.follow_installed_models();
        this
    }

    /// Have `follower` hear of every change of the run. There is one follower.
    pub fn follow(self, follower: impl Fn(RunChange) + 'static) {
        let before = self.follower.replace(Some(Rc::new(follower)));
        debug_assert!(before.is_none(), "the run has a follower already");
    }

    /// Not to be called while `model` or another `Stored` is borrowed: the follower reads them.
    fn tell(self, change: RunChange) {
        // Out of the `Stored` first, which would stay borrowed during the call.
        if let Some(follower) = self.follower.get() {
            follower(change);
        }
    }

    /// Downloading models or processing. Tracked: the shell blocks the other mode's tab with it.
    pub fn is_busy(self) -> bool {
        self.busy.get()
    }

    /// What closing the app would cut short. Tracked.
    pub fn unfinished(self) -> Option<Work> {
        self.read_run(JobModel::unfinished)
    }

    /// Which of the two tabs is shown. Tracked.
    pub fn mode(self) -> JobMode {
        self.read(|model| model.mode)
    }

    /// The other tab was picked. The shell doesn't call it while a job runs.
    pub fn set_mode(self, mode: JobMode) {
        self.change(|model| {
            model.set_mode(mode);
            true
        });
    }

    /// Settings changed one of these: take it over without emitting `OptionsChanged` or
    /// `ComputeChanged`, the shell saves it.
    pub fn set_sound(self, sound: bool) {
        self.change(|model| model.edit_options(|o| o.sound = sound));
    }

    pub fn set_gpu_limit(self, pct: u32) {
        self.change(|model| model.set_compute(model.use_gpu, pct));
    }

    pub fn set_default_output_dir(self, dir: Option<PathBuf>) {
        self.change(|model| model.edit_options(|o| o.output_dir = dir));
    }

    /// The engine's `job.progress`, in order. Those of another request are ignored
    /// (`JobModel::on_progress` does that).
    pub fn on_progress(self, progress: &JobProgress) {
        let now = Instant::now();
        if self.model.with(|model| model.on_progress(progress, now)) {
            self.touch_run();
        }
    }

    /// The engine process ended by itself. The shell shows the banner; a running job failed.
    pub fn on_engine_exited(self) {
        if self.model.with(JobModel::engine_exited) {
            self.stop_ticker();
            if let Some(task) = self.task.replace(None) {
                task.cancel();
            }
            self.on_job_ended();
        }
    }

    // -- the model ----------------------------------------------------------------------

    /// Read the options, the source or the installed models. Tracked.
    pub fn read<R>(self, f: impl FnOnce(&JobModel) -> R) -> R {
        self.form_changed.get();
        self.model.with(|model| f(model))
    }

    /// Read the state of the run. Tracked.
    pub fn read_run<R>(self, f: impl FnOnce(&JobModel) -> R) -> R {
        self.run_changed.get();
        self.model.with(|model| f(model))
    }

    /// Read what depends on both. Tracked.
    pub fn read_all<R>(self, f: impl FnOnce(&JobModel) -> R) -> R {
        self.form_changed.get();
        self.read_run(f)
    }

    /// An option. Tracked.
    pub fn option<R>(self, f: impl FnOnce(&JobOptions) -> R) -> R {
        self.read(|model| f(&model.options))
    }

    /// Change what `read` shows; `f` says whether it did.
    pub fn change(self, f: impl FnOnce(&mut JobModel) -> bool) -> bool {
        let changed = self.model.with(f);
        if changed {
            self.form_changed.update(|n| *n += 1);
        }
        changed
    }

    fn touch_run(self) {
        self.run_changed.update(|n| *n += 1);
    }

    pub fn engine(self) -> Arc<Engine> {
        self.engine.get()
    }

    fn send(self, event: JobEvent) {
        self.emit.with(|emit| emit(event));
    }
}
