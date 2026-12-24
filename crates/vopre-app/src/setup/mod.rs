//! Setup: make the data folder ready (uv, FFmpeg, Python environment), start the engine, and offer
//! to download the models of a separation tier (the user picks one; balanced unless they choose
//! otherwise). Every step is skipped when done, so on a normal start this screen shows only
//! "Starting the engine…" for a few seconds.

#[cfg(debug_assertions)]
mod preview;
mod steps;
mod tiers;
mod view;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use nsh_core::prelude::*;
use vopre_core::closing::Work;
use vopre_core::engine::Engine;
use vopre_core::settings::Tier;
use vopre_core::setup::{FailedAt, Phase, SetupModel, tier_missing, tier_needs};
use vopre_env::{CancelToken, DataDir, Ready, SourceMode};
use vopre_sidecar::Event;

use crate::services::work;
use crate::{i18n, t};

pub struct SetupProps {
    pub data_root: PathBuf,
    pub source: SourceMode,
    /// The tier the settings have, and whether the user still has to choose one
    /// (`SetupModel::new` takes both).
    pub tier: Tier,
    pub tier_pending: bool,
}

pub enum SetupEvent {
    /// The engine runs and has what it needs. The shell owns it from here and replaces this
    /// screen with the job screen. The last event of this screen.
    Ready {
        engine: Arc<Engine>,
        events: flume::Receiver<Event>,
    },
    /// The user downloaded this tier's models; the job screen should start on it. Comes before
    /// `Ready`.
    TierChosen(Tier),
    /// Back to choosing the data folder.
    ChangeFolder,
}

/// Work starts in [`Setup::new`] and is cancelled when the shell drops the screen. An engine that
/// was started but not handed over with `Ready` is killed there too.
#[derive(Clone, Copy)]
pub struct Setup {
    scope: Owner,
    data_root: Stored<PathBuf>,
    source: Stored<SourceMode>,
    /// Goes through [`Setup::read`] and [`Setup::change`], so that what shows it follows.
    model: Stored<SetupModel>,
    changes: Signal<u64>,
    show_log: Signal<bool>,
    running: Stored<Rc<RefCell<Running>>>,
    emit: Stored<Rc<dyn Fn(SetupEvent)>>,
}

/// What to stop when the screen goes. Behind an `Rc` that the `cleanup` holds too, because nsh
/// drops the values of an owner before it runs its cleanups.
#[derive(Default)]
struct Running {
    /// Of the step that runs, if it can be cancelled.
    cancel: Option<CancelToken>,
    /// Started, but not handed over yet.
    engine: Option<(Arc<Engine>, flume::Receiver<Event>)>,
}

impl Running {
    fn stop(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.cancel();
        }
        if let Some((engine, _)) = self.engine.take() {
            engine.sidecar.kill();
        }
    }
}

impl Setup {
    pub fn new(props: SetupProps, on_event: impl Fn(SetupEvent) + 'static) -> Self {
        let running = Rc::new(RefCell::new(Running::default()));
        let setup = Self {
            scope: Owner::current(),
            data_root: stored(props.data_root),
            source: stored(props.source),
            model: stored(SetupModel::new(props.tier, props.tier_pending)),
            changes: signal(0),
            show_log: signal(false),
            running: stored(running.clone()),
            emit: stored(Rc::new(on_event)),
        };
        cleanup(move || running.borrow_mut().stop());
        setup.start_environment();
        setup
    }

    /// What closing the app would cut short. Tracked.
    pub fn unfinished(self) -> Option<Work> {
        self.read(SetupModel::unfinished)
    }

    /// The app quits: stop uv, which would go on without it. Ends when uv has.
    pub async fn stop_installer(self) {
        if self.model.with(|model| model.runs_installer()) {
            self.cancel();
            while self.model.with(|model| model.phase == Phase::Environment) {
                timer(Duration::from_millis(10)).await;
            }
        }
    }

    fn emit(self, event: SetupEvent) {
        let emit = self.emit.get();
        emit(event);
    }

    /// Tracked: runs again after each [`Setup::change`].
    fn read<R>(self, f: impl FnOnce(&SetupModel) -> R) -> R {
        self.changes.get();
        self.model.with(|model| f(model))
    }

    fn change<R>(self, f: impl FnOnce(&mut SetupModel) -> R) -> R {
        let result = self.model.with(f);
        self.changes.update(|n| *n += 1);
        result
    }

    fn running_engine(self) -> Option<Arc<Engine>> {
        let running = self.running.get();
        let running = running.borrow();
        running.engine.as_ref().map(|(engine, _)| engine.clone())
    }

    // -- the steps ----------------------------------------------------------------------

    fn start_environment(self) {
        let cancel = self.change(SetupModel::begin_environment);
        self.running.get().borrow_mut().cancel = Some(cancel.clone());
        let (root, source) = (self.data_root.get(), self.source.get());
        work::run_with_progress(
            self.scope,
            move |report| steps::prepare_environment(&root, &source, &cancel, report),
            move |batch| self.change(|model| model.on_progress(batch)),
            move |result| match result {
                Ok(ready) => self.start_engine(ready),
                Err(err) => self.change(|model| model.environment_failed(&err)),
            },
        );
    }

    fn start_engine(self, ready: Ready) {
        self.change(SetupModel::begin_engine);
        // The language of this moment: the user may switch while the environment is made.
        let language = untracked(i18n::language);
        work::run(
            self.scope,
            move || steps::start_engine(ready, language),
            move |result| match result {
                Ok((engine, events)) => self.engine_started(Arc::new(engine), events),
                Err(err) => {
                    let log = DataDir::open(self.data_root.get())
                        .map(|data| data.logs().join("sidecar.log").display().to_string())
                        .unwrap_or_default();
                    log::warn!("could not start the engine: {err}");
                    let see_log = t!("setup.see_log", path = log);
                    let message = format!("{}\n{see_log}", err.user_text());
                    self.change(|model| model.engine_failed(message, err.traceback()));
                }
            },
        );
    }

    fn engine_started(self, engine: Arc<Engine>, events: flume::Receiver<Event>) {
        let needs = tier_needs(&engine);
        let use_gpu = engine.info.device.use_gpu;
        self.running.get().borrow_mut().engine = Some((engine, events));
        if let Some(tier) = self.change(|model| model.on_device(use_gpu)) {
            self.emit(SetupEvent::TierChosen(tier));
        }
        if self.change(|model| model.engine_started(needs)) {
            self.finish();
        }
    }

    /// Download the chosen tier's missing models (or go on when it has them all).
    fn download_tier(self) {
        let Some(engine) = self.running_engine() else {
            return;
        };
        let tier = self.model.with(|model| model.tier);
        let ids = tier_missing(&engine, tier);
        self.emit(SetupEvent::TierChosen(tier));
        if ids.is_empty() {
            self.finish();
        } else {
            self.download_models(engine, ids);
        }
    }

    fn download_models(self, engine: Arc<Engine>, ids: Vec<String>) {
        let cancel = self.change(|model| model.begin_download(ids.clone()));
        self.running.get().borrow_mut().cancel = Some(cancel.clone());
        let data = engine.data().clone();
        let catalog = engine.catalog.clone();
        work::run_with_progress(
            self.scope,
            move |report| steps::download_models(&data, &catalog, &ids, &cancel, report),
            move |batch| self.change(|model| model.on_progress(batch)),
            move |result| match result {
                Ok(()) => self.finish(),
                Err(err) => {
                    self.change(|model| model.download_failed(&err, || tier_needs(&engine)));
                }
            },
        );
    }

    /// Hand the running engine to the shell.
    fn finish(self) {
        let handed_over = self.running.get().borrow_mut().engine.take();
        if let Some((engine, events)) = handed_over {
            self.emit(SetupEvent::Ready { engine, events });
        }
    }

    // -- what the user does -------------------------------------------------------------

    fn retry(self) {
        let Some(at) = self.model.with(|model| model.stopped_at()) else {
            return;
        };
        if at == FailedAt::Models && self.running_engine().is_some() {
            self.download_tier();
            return;
        }
        self.running.get().borrow_mut().stop();
        self.start_environment();
    }

    fn cancel(self) {
        self.change(|model| model.cancel.cancel());
    }

    /// Enter: the main button of what is shown.
    fn confirm(self) {
        enum Main {
            Download,
            Retry,
        }
        let main = self.model.with(|model| match model.phase {
            Phase::NeedModels { .. } => Some(Main::Download),
            Phase::Failed { .. } | Phase::Cancelled { .. } => Some(Main::Retry),
            _ => None,
        });
        match main {
            Some(Main::Download) => self.download_tier(),
            Some(Main::Retry) => self.retry(),
            None => {}
        }
    }
}
