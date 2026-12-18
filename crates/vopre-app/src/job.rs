//! The main workspace: choose a source and options on the left, follow the job and see the
//! result on the right.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, IndexPath, Sizable as _,
    alert::Alert,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    h_flex,
    input::{Input, InputEvent, InputState, NumberInput},
    kbd::Kbd,
    label::Label,
    progress::Progress,
    radio::{Radio, RadioGroup},
    scroll::ScrollableElement as _,
    select::{Select, SelectEvent, SelectItem, SelectState},
    slider::{Slider, SliderEvent, SliderState},
    spinner::Spinner,
    switch::Switch,
    tag::Tag,
    text::TextView,
    v_flex,
};
use gpui_kit::component::{Disableable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use vopre_env::CancelToken;
use vopre_protocol::{
    Empty, JobProgress, JobResult, JobRun, JobRunParams, MidiSettings, ModelsMissing, SepMode,
    SepStep, Song, SongsList, Source, Stage, error_code,
};
use vopre_sidecar::RequestId;

use crate::activity::Activity;
use crate::download_progress::DownloadProgress;
use crate::engine::{self, Engine};
use crate::settings::{
    GameChoice, JobOptions, MAX_BPM, MAX_HARMONY_VOICES, MAX_QUANTIZE, SepChoice,
};
use crate::stage_text::{self, MessageRotator};
use crate::{CancelJob, StartJob, units, work};

/// Seconds a rotating message stays before the next one.
const MESSAGE_SECONDS: u64 = 4;
const AUDIO_EXTENSIONS: [&str; 3] = ["wav", "flac", "mp3"];

pub enum JobEvent {
    OptionsChanged(JobOptions),
    /// Open the model library, pre-filtered to the models of a step.
    OpenModels(Option<SepStep>),
}

/// A model in a Custom-mode picker: shows "name · SDR", identified by its model id.
#[derive(Debug, Clone)]
pub struct ModelOption {
    id: SharedString,
    title: SharedString,
}

impl SelectItem for ModelOption {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &SharedString {
        &self.id
    }
}

/// The picker entries for a Custom step: installed models that fit it (best score first),
/// plus the current choice when it isn't installed (the job downloads it before running).
pub fn custom_options(
    catalog: &vopre_protocol::ModelCatalog,
    step: SepStep,
    is_installed: impl Fn(&str) -> bool,
    chosen: Option<&str>,
) -> Vec<ModelOption> {
    catalog
        .separators_for(step)
        .into_iter()
        .filter(|id| is_installed(id) || Some(*id) == chosen)
        .filter_map(|id| {
            let info = catalog.separators.get(id)?;
            let sdr = crate::model_query::vocals_sdr(info);
            let title = match (sdr, is_installed(id)) {
                (Some(sdr), true) => format!("{} · {sdr:.2} dB", info.name),
                (None, true) => info.name.clone(),
                (_, false) => t!("job.custom.not_downloaded", name = info.name).into_owned(),
            };
            Some(ModelOption {
                id: id.to_string().into(),
                title: title.into(),
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    File,
    Url,
    Song,
}

impl SourceKind {
    const ALL: [Self; 3] = [Self::File, Self::Url, Self::Song];
}

enum Songs {
    Loading,
    Loaded(Vec<Song>),
    Failed(SharedString),
}

enum Run {
    Idle,
    Downloading {
        ids: Vec<String>,
        what: SharedString,
        done: u64,
        total: u64,
        cancel: CancelToken,
    },
    Running {
        id: RequestId,
        stage: Option<Stage>,
        fraction: f64,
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
    Failed {
        message: SharedString,
        detail: Option<SharedString>,
    },
}

/// Is this a URL we can hand to the downloader?
pub fn is_web_link(text: &str) -> bool {
    let text = text.trim();
    (text.starts_with("https://") || text.starts_with("http://")) && text.len() > "https://".len()
}

pub fn is_supported_audio(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

pub struct JobView {
    engine: Arc<Engine>,
    options: JobOptions,
    source_kind: SourceKind,
    file: Option<PathBuf>,
    url: Entity<InputState>,
    songs: Songs,
    song_select: Entity<SelectState<Vec<SharedString>>>,
    bpm: Entity<InputState>,
    voices: Entity<SliderState>,
    quantize: Entity<SliderState>,
    /// Shown under the source when Start was pressed without a usable one.
    source_error: Option<SharedString>,
    /// Model ids not downloaded yet (checked on start and after each download).
    missing: HashSet<String>,
    /// Exact download sizes where known without the network (`vopre_env::known_sizes`).
    known_sizes: BTreeMap<String, u64>,
    vocals_select: Entity<SelectState<Vec<ModelOption>>>,
    karaoke_select: Entity<SelectState<Vec<ModelOption>>>,
    activity: Entity<Activity>,
    models_revision: u64,
    run: Run,
    rotator: MessageRotator,
    ticks: u64,
    show_detail: bool,
    focus: FocusHandle,
    window: AnyWindowHandle,
    _job: Option<Task<()>>,
    _ticker: Option<Task<()>>,
    _songs_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<JobEvent> for JobView {}

impl Drop for JobView {
    fn drop(&mut self) {
        if let Run::Downloading { cancel, .. } = &self.run {
            cancel.cancel();
        }
    }
}

impl JobView {
    pub fn new(
        engine: Arc<Engine>,
        options: JobOptions,
        activity: Entity<Activity>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let vocals_select =
            cx.new(|cx| SelectState::new(Vec::<ModelOption>::new(), None, window, cx));
        let karaoke_select =
            cx.new(|cx| SelectState::new(Vec::<ModelOption>::new(), None, window, cx));
        let url = cx
            .new(|cx| InputState::new(window, cx).placeholder("https://www.youtube.com/watch?v=…"));
        let song_select =
            cx.new(|cx| SelectState::new(Vec::<SharedString>::new(), None, window, cx));
        let bpm = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(format_bpm(options.bpm))
                .min(0.)
                .max(MAX_BPM)
                .step(1.)
        });
        let voices = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(MAX_HARMONY_VOICES as f32)
                .step(1.)
                .default_value(options.harmony_voices as f32)
        });
        let quantize = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(MAX_QUANTIZE as f32)
                .step(0.1)
                .default_value(options.quantize as f32)
        });

        let subscriptions = vec![
            cx.subscribe_in(
                &url,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        this.source_error = None;
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.start(window, cx),
                    _ => {}
                },
            ),
            cx.subscribe_in(&bpm, window, |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change | InputEvent::Blur) {
                    let text = state.read(cx).value();
                    let value = text.trim().parse::<f64>().unwrap_or(0.0);
                    this.update_options(cx, |o| o.bpm = value.clamp(0.0, MAX_BPM));
                }
            }),
            cx.subscribe(&voices, |this, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                let voices = value.start().round().max(0.0) as u32;
                this.update_options(cx, |o| o.harmony_voices = voices);
            }),
            cx.subscribe(&quantize, |this, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                let q = (f64::from(value.start()) * 10.0).round() / 10.0;
                this.update_options(cx, |o| o.quantize = q);
            }),
            cx.subscribe_in(
                &song_select,
                window,
                |this, _, event: &SelectEvent<Vec<SharedString>>, _, cx| {
                    let SelectEvent::Confirm(_) = event;
                    this.source_error = None;
                    cx.notify();
                },
            ),
            cx.subscribe_in(
                &vocals_select,
                window,
                |this, _, event: &SelectEvent<Vec<ModelOption>>, _, cx| {
                    let SelectEvent::Confirm(id) = event;
                    let id = id.as_ref().map(|s| s.to_string());
                    this.update_options(cx, |o| o.custom.vocals = id);
                },
            ),
            cx.subscribe_in(
                &karaoke_select,
                window,
                |this, _, event: &SelectEvent<Vec<ModelOption>>, _, cx| {
                    let SelectEvent::Confirm(id) = event;
                    let id = id.as_ref().map(|s| s.to_string());
                    this.update_options(cx, |o| o.custom.karaoke = id);
                },
            ),
            cx.observe_in(&activity, window, |this, activity, window, cx| {
                let revision = activity.read(cx).models_revision();
                if revision != this.models_revision {
                    this.models_revision = revision;
                    this.refresh_models();
                    this.rebuild_custom_pickers(window, cx);
                }
                cx.notify();
            }),
        ];
        let models_revision = activity.read(cx).models_revision();

        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut this = Self {
            engine,
            options,
            source_kind: SourceKind::File,
            file: None,
            url,
            songs: Songs::Loading,
            song_select,
            bpm,
            voices,
            quantize,
            source_error: None,
            missing: HashSet::new(),
            known_sizes: BTreeMap::new(),
            vocals_select,
            karaoke_select,
            activity,
            models_revision,
            run: Run::Idle,
            rotator: MessageRotator::default(),
            ticks: 0,
            show_detail: false,
            focus,
            window: window.window_handle(),
            _job: None,
            _ticker: None,
            _songs_task: None,
            _subscriptions: subscriptions,
        };
        this.refresh_models();
        this.rebuild_custom_pickers(window, cx);
        this.load_songs(window, cx);
        this
    }

    /// Change the run state and tell the shell whether a job is using models now.
    fn set_run(&mut self, run: Run, cx: &mut Context<Self>) {
        self.run = run;
        let busy = self.is_busy();
        self.activity.update(cx, |a, cx| a.set_job_busy(busy, cx));
    }

    /// Refill the Custom pickers from the installed models, keeping the saved choice.
    fn rebuild_custom_pickers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let catalog = &self.engine.catalog;
        let missing = &self.missing;
        for (step, select, chosen) in [
            (
                SepStep::Vocals,
                self.vocals_select.clone(),
                self.options.custom.vocals.clone(),
            ),
            (
                SepStep::Karaoke,
                self.karaoke_select.clone(),
                self.options.custom.karaoke.clone(),
            ),
        ] {
            let items =
                custom_options(catalog, step, |id| !missing.contains(id), chosen.as_deref());
            select.update(cx, |select, cx| {
                select.set_items(items, window, cx);
                match &chosen {
                    Some(id) => {
                        select.set_selected_value(&SharedString::from(id.clone()), window, cx)
                    }
                    None => select.set_selected_index(None, window, cx),
                }
            });
        }
    }

    /// Give the keyboard back to this screen (after the model library closes).
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    pub fn open_models(&mut self, step: Option<SepStep>, cx: &mut Context<Self>) {
        cx.emit(JobEvent::OpenModels(step));
    }

    // -- options ------------------------------------------------------------------------

    fn update_options(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut JobOptions)) {
        let before = self.options.clone();
        edit(&mut self.options);
        if self.options != before {
            cx.emit(JobEvent::OptionsChanged(self.options.clone()));
            cx.notify();
        }
    }

    fn refresh_models(&mut self) {
        let all: Vec<&str> = self
            .engine
            .catalog
            .models
            .keys()
            .map(String::as_str)
            .collect();
        self.missing = self.engine.missing(&all).into_iter().collect();
        self.known_sizes = vopre_env::known_sizes(self.engine.data(), &self.engine.catalog, &all);
    }

    /// Missing ids among `ids`, their download size in bytes, and how many have no size.
    fn missing_among<'a>(
        &self,
        ids: impl IntoIterator<Item = &'a String>,
    ) -> (Vec<String>, u64, usize) {
        let missing: Vec<String> = ids
            .into_iter()
            .filter(|id| self.missing.contains(*id))
            .cloned()
            .collect();
        let (bytes, unknown) =
            engine::download_bytes(&self.engine.catalog, &missing, &self.known_sizes);
        (missing, bytes, unknown)
    }

    /// Why Start can't be pressed right now (shown next to the button).
    fn start_blocker(&self, cx: &App) -> Option<SharedString> {
        if self.activity.read(cx).is_library_busy() {
            return Some(t!("job.blocked_by_library").into_owned().into());
        }
        if self.source_kind != SourceKind::Song
            && self.options.sep == SepChoice::Custom
            && self.options.custom.complete().is_none()
        {
            return Some(t!("job.custom.need_both").into_owned().into());
        }
        None
    }

    /// Models the current options need that aren't downloaded. Redoing MIDI keeps the stems,
    /// so it needs no separation models.
    fn required_missing(&self) -> (Vec<String>, u64, usize) {
        let catalog = &self.engine.catalog;
        let ids: Vec<String> = if self.source_kind == SourceKind::Song {
            let game: vopre_protocol::GameSize = self.options.game.into();
            catalog
                .game_sizes
                .get(game.as_str())
                .into_iter()
                .flatten()
                .chain(&catalog.shared)
                .cloned()
                .collect()
        } else {
            let custom = self.options.custom.complete();
            catalog
                .required(
                    self.options.sep.into(),
                    custom.as_ref(),
                    self.options.game.into(),
                )
                .into_iter()
                .map(str::to_string)
                .collect()
        };
        self.missing_among(&ids)
    }

    // -- songs --------------------------------------------------------------------------

    fn load_songs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.songs = Songs::Loading;
        let sidecar = self.engine.sidecar.clone();
        self._songs_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = match sidecar.request::<SongsList>(&Empty {}) {
                Ok(pending) => pending.wait_async().await,
                Err(err) => Err(err),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(list) => {
                        let previous = this.song_select.read(cx).selected_value().cloned();
                        let names: Vec<SharedString> =
                            list.songs.iter().map(|s| s.name.clone().into()).collect();
                        let selected = previous
                            .and_then(|p| names.iter().position(|n| *n == p))
                            .or((!names.is_empty()).then_some(0));
                        this.song_select.update(cx, |select, cx| {
                            select.set_items(names, window, cx);
                            select.set_selected_index(
                                selected.map(|ix| IndexPath::default().row(ix)),
                                window,
                                cx,
                            );
                        });
                        this.songs = Songs::Loaded(list.songs);
                    }
                    Err(err) => this.songs = Songs::Failed(err.to_string().into()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn selected_song(&self, cx: &App) -> Option<SharedString> {
        self.song_select.read(cx).selected_value().cloned()
    }

    // -- source -------------------------------------------------------------------------

    fn choose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t!("job.source.choose_prompt").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if is_supported_audio(&path) {
                    this.file = Some(path);
                    this.source_error = None;
                } else {
                    this.source_error = Some(t!("job.source.unsupported").into_owned().into());
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn source(&self, cx: &App) -> Result<Source, SharedString> {
        match self.source_kind {
            SourceKind::File => match &self.file {
                Some(path) if path.is_file() => Ok(Source::File(path.clone())),
                Some(_) => Err(t!("job.source.file_gone").into_owned().into()),
                None => Err(t!("job.source.need_file").into_owned().into()),
            },
            SourceKind::Url => {
                let url = self.url.read(cx).value().trim().to_string();
                if is_web_link(&url) {
                    Ok(Source::Url(url))
                } else if url.is_empty() {
                    Err(t!("job.source.need_url").into_owned().into())
                } else {
                    Err(t!("job.source.bad_url").into_owned().into())
                }
            }
            SourceKind::Song => self
                .selected_song(cx)
                .map(|name| Source::Song(name.to_string()))
                .ok_or_else(|| t!("job.source.need_song").into_owned().into()),
        }
    }

    // -- running ------------------------------------------------------------------------

    fn is_busy(&self) -> bool {
        matches!(self.run, Run::Downloading { .. } | Run::Running { .. })
    }

    fn params(&self, source: Source) -> JobRunParams {
        let o = &self.options;
        let sep_mode: SepMode = o.sep.into();
        JobRunParams {
            reuse_stem_cache: o.reuse_stems,
            sep_mode,
            custom_sep: if sep_mode == SepMode::Custom {
                o.custom.complete()
            } else {
                None
            },
            midi: MidiSettings {
                game_model_size: o.game.into(),
                auto_backing_voices: o.auto_harmony,
                backing_voices: o.harmony_voices,
                manual_bpm: o.bpm,
                quantize_strength: o.quantize,
                export_formats: o.export_formats(),
            },
            source,
        }
    }

    fn start(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() || self.start_blocker(cx).is_some() {
            return;
        }
        let source = match self.source(cx) {
            Ok(source) => source,
            Err(message) => {
                self.source_error = Some(message);
                cx.notify();
                return;
            }
        };
        let params = self.params(source);
        self.refresh_models();
        let (missing, _, _) = self.required_missing();
        if missing.is_empty() {
            self.run_job(params, false, cx);
        } else {
            self.download_then_run(missing, params, cx);
        }
    }

    fn download_then_run(
        &mut self,
        ids: Vec<String>,
        params: JobRunParams,
        cx: &mut Context<Self>,
    ) {
        let cancel = CancelToken::new();
        self.set_run(
            Run::Downloading {
                ids: ids.clone(),
                what: SharedString::default(),
                done: 0,
                total: 0,
                cancel: cancel.clone(),
            },
            cx,
        );
        let data = self.engine.data().clone();
        let catalog = self.engine.catalog.clone();
        self._job = Some(work::run_with_progress(
            cx,
            move |report| Engine::download(&data, &catalog, &ids, &cancel, report),
            |this: &mut Self, batch, cx| {
                if let Run::Downloading {
                    what, done, total, ..
                } = &mut this.run
                {
                    for p in batch {
                        if let vopre_env::Progress::Download {
                            what: w,
                            done: d,
                            total: t,
                        } = p
                        {
                            *what = w.into();
                            *done = d;
                            *total = t;
                        }
                    }
                }
                cx.notify();
            },
            move |this, result, cx| {
                this.refresh_models();
                // The library shows what is installed too.
                this.activity.update(cx, |a, cx| a.models_changed(cx));
                match result {
                    Ok(()) => this.run_job(params, true, cx),
                    Err(vopre_env::Error::Cancelled) => {
                        this.set_run(
                            Run::Cancelled {
                                after: None,
                                download: true,
                            },
                            cx,
                        );
                    }
                    Err(err) => {
                        this.set_run(
                            Run::Failed {
                                message: t!("job.download_failed").into_owned().into(),
                                detail: Some(err.to_string().into()),
                            },
                            cx,
                        );
                    }
                }
                cx.notify();
            },
        ));
        cx.notify();
    }

    fn run_job(&mut self, params: JobRunParams, after_download: bool, cx: &mut Context<Self>) {
        let pending = match self.engine.sidecar.request::<JobRun>(&params) {
            Ok(pending) => pending,
            Err(err) => {
                self.set_run(
                    Run::Failed {
                        message: err.to_string().into(),
                        detail: None,
                    },
                    cx,
                );
                cx.notify();
                return;
            }
        };
        self.set_run(
            Run::Running {
                id: pending.id(),
                stage: None,
                fraction: 0.0,
                started: Instant::now(),
                cancelling: false,
            },
            cx,
        );
        self.show_detail = false;
        self._job = Some(cx.spawn(async move |this, cx| {
            let result = pending.wait_async().await;
            let _ = this.update(cx, |this, cx| {
                this.on_job_done(result, params, after_download, cx)
            });
        }));
        self.ticks = 0;
        self._ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                match this.update(cx, |this, cx| this.tick(cx)) {
                    Ok(true) => {}
                    _ => break,
                }
            }
        }));
        cx.notify();
    }

    /// Once a second while running: refresh the elapsed time, rotate the message now and then.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let Run::Running { stage, .. } = &self.run else {
            return false;
        };
        self.ticks += 1;
        if self.ticks.is_multiple_of(MESSAGE_SECONDS)
            && let Some(stage) = stage
        {
            self.rotator.advance(*stage);
        }
        cx.notify();
        true
    }

    fn on_job_done(
        &mut self,
        result: Result<JobResult, vopre_sidecar::Error>,
        params: JobRunParams,
        after_download: bool,
        cx: &mut Context<Self>,
    ) {
        let (started, last_stage) = match &self.run {
            Run::Running { started, stage, .. } => (*started, *stage),
            _ => (Instant::now(), None),
        };
        self._ticker = None;
        let run = match result {
            Ok(result) => Run::Done {
                result: Box::new(result),
                elapsed: started.elapsed(),
            },
            Err(vopre_sidecar::Error::Cancelled { .. }) => Run::Cancelled {
                after: last_stage,
                download: false,
            },
            Err(vopre_sidecar::Error::Rpc {
                code: error_code::MODELS_MISSING,
                data,
                ..
            }) if !after_download => {
                let missing = data
                    .and_then(|d| serde_json::from_value::<ModelsMissing>(d).ok())
                    .map(|m| m.missing)
                    .unwrap_or_default();
                if missing.is_empty() {
                    Run::Failed {
                        message: t!("job.models_missing").into_owned().into(),
                        detail: None,
                    }
                } else {
                    self.download_then_run(missing, params, cx);
                    return;
                }
            }
            Err(vopre_sidecar::Error::Busy) => Run::Failed {
                message: t!("job.busy").into_owned().into(),
                detail: None,
            },
            Err(vopre_sidecar::Error::Exited) => Run::Failed {
                message: t!("job.engine_exited").into_owned().into(),
                detail: None,
            },
            Err(err) => Run::Failed {
                detail: err.traceback().map(|tb| SharedString::from(tb.to_string())),
                message: err.to_string().into(),
            },
        };
        self.set_run(run, cx);
        cx.notify();
        if matches!(self.run, Run::Done { .. }) {
            self.refresh_models();
            // A new song folder exists now; reload the list (it needs the window).
            let window = self.window;
            let this = cx.entity();
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| {
                    this.update(cx, |this, cx| this.load_songs(window, cx))
                });
            });
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        match &mut self.run {
            Run::Running { id, cancelling, .. } if !*cancelling => {
                *cancelling = true;
                if let Err(err) = self.engine.sidecar.cancel(*id) {
                    log::warn!("cancel failed: {err}");
                }
            }
            Run::Downloading { cancel, .. } => cancel.cancel(),
            _ => return,
        }
        cx.notify();
    }

    pub fn on_progress(&mut self, progress: JobProgress, cx: &mut Context<Self>) {
        if let Run::Running {
            id,
            stage,
            fraction,
            ..
        } = &mut self.run
            && progress.request.as_u64() == Some(id.0)
        {
            if *stage != Some(progress.stage) {
                self.rotator.for_stage(progress.stage);
            }
            *stage = Some(progress.stage);
            *fraction = progress.fraction.clamp(0.0, 1.0);
            cx.notify();
        }
    }

    pub fn on_engine_exited(&mut self, cx: &mut Context<Self>) {
        if let Run::Running { .. } = self.run {
            self.set_run(
                Run::Failed {
                    message: t!("job.engine_exited").into_owned().into(),
                    detail: None,
                },
                cx,
            );
            self._job = None;
            self._ticker = None;
            cx.notify();
        }
    }

    fn on_start_action(&mut self, _: &StartJob, window: &mut Window, cx: &mut Context<Self>) {
        self.start(window, cx);
    }

    fn on_cancel_action(&mut self, _: &CancelJob, _: &mut Window, cx: &mut Context<Self>) {
        self.cancel(cx);
    }
}

fn format_bpm(bpm: f64) -> String {
    if bpm.fract() == 0.0 {
        format!("{bpm:.0}")
    } else {
        format!("{bpm}")
    }
}

// ---------------------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------------------

fn section_title(text: impl Into<SharedString>) -> Label {
    Label::new(text).text_sm().font_semibold()
}

/// "Download · 1.1 GB" next to an option whose models aren't installed.
fn download_tag(bytes: u64, unknown: usize) -> Tag {
    let text = if unknown > 0 && bytes == 0 {
        t!("job.needs_download_unknown").into_owned()
    } else {
        t!("job.needs_download", size = units::bytes(bytes)).into_owned()
    };
    Tag::secondary().small().outline().child(text)
}

/// "About 1.1 GB of models will be downloaded first."
fn download_first_text(bytes: u64, unknown: usize) -> SharedString {
    if unknown > 0 {
        t!("job.download_first_unknown").into_owned().into()
    } else {
        t!("job.download_first", size = units::bytes(bytes))
            .into_owned()
            .into()
    }
}

impl JobView {
    fn render_source(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let busy = self.is_busy();
        let selected = SourceKind::ALL.iter().position(|k| *k == self.source_kind);
        let body: AnyElement = match self.source_kind {
            SourceKind::File => {
                let name: SharedString = match &self.file {
                    Some(path) => path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string())
                        .into(),
                    None => t!("job.source.no_file").into_owned().into(),
                };
                h_flex()
                    .gap_2()
                    .child(div().flex_1().min_w_0().overflow_hidden().child(
                        Label::new(name).text_sm().when(self.file.is_none(), |l| {
                            l.text_color(theme.muted_foreground)
                        }),
                    ))
                    .child(
                        Button::new("choose-file")
                            .small()
                            .icon(IconName::FolderOpen)
                            .label(t!("job.source.choose"))
                            .disabled(busy)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.choose_file(window, cx)),
                            ),
                    )
                    .into_any_element()
            }
            SourceKind::Url => Input::new(&self.url)
                .disabled(busy)
                .aria_label(t!("job.source.url"))
                .into_any_element(),
            SourceKind::Song => {
                let inner: AnyElement = match &self.songs {
                    Songs::Loading => h_flex()
                        .gap_2()
                        .child(Spinner::new().small())
                        .child(Label::new(t!("job.songs.loading")).text_sm())
                        .into_any_element(),
                    Songs::Failed(err) => {
                        Label::new(t!("job.songs.failed", error = err.to_string()))
                            .text_sm()
                            .text_color(theme.danger)
                            .into_any_element()
                    }
                    Songs::Loaded(songs) if songs.is_empty() => Label::new(t!("job.songs.empty"))
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .into_any_element(),
                    Songs::Loaded(_) => div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            Select::new(&self.song_select)
                                .disabled(busy)
                                .placeholder(t!("job.songs.choose").into_owned()),
                        )
                        .into_any_element(),
                };
                h_flex()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(inner))
                    .child(
                        Button::new("refresh-songs")
                            .ghost()
                            .small()
                            .icon(IconName::RefreshCw)
                            .tooltip(t!("job.songs.refresh"))
                            .disabled(busy)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.load_songs(window, cx)),
                            ),
                    )
                    .into_any_element()
            }
        };
        let hint = match self.source_kind {
            SourceKind::File => t!("job.source.file_hint"),
            SourceKind::Url => t!("job.source.url_hint"),
            SourceKind::Song => t!("job.source.song_hint"),
        };
        v_flex()
            .gap_2()
            .child(section_title(t!("job.source.title")))
            .child(
                RadioGroup::horizontal("source-kind")
                    .children([
                        t!("job.source.file").into_owned(),
                        t!("job.source.url").into_owned(),
                        t!("job.source.song").into_owned(),
                    ])
                    .selected_index(selected)
                    .disabled(busy)
                    .on_change(cx.listener(|this, ix: &usize, _, cx| {
                        this.source_kind = SourceKind::ALL[*ix];
                        this.source_error = None;
                        cx.notify();
                    })),
            )
            .child(body)
            .child(match &self.source_error {
                Some(err) => Label::new(err.clone()).text_xs().text_color(theme.danger),
                None => Label::new(hint)
                    .text_xs()
                    .text_color(theme.muted_foreground),
            })
    }

    fn render_quality(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let busy = self.is_busy();
        let catalog = &self.engine.catalog;
        let sep_missing = |choice: SepChoice| {
            let ids: Vec<String> = match choice {
                SepChoice::Custom => {
                    let c = &self.options.custom;
                    c.vocals.iter().chain(&c.karaoke).cloned().collect()
                }
                _ => {
                    let mode: SepMode = choice.into();
                    catalog
                        .sep_modes
                        .get(mode.as_str())
                        .cloned()
                        .unwrap_or_default()
                }
            };
            let (_, bytes, unknown) = self.missing_among(&ids);
            (bytes, unknown)
        };
        let sep_choices = [
            (
                SepChoice::Fast,
                "sep-fast",
                t!("job.sep.fast"),
                t!("job.sep.fast_hint"),
            ),
            (
                SepChoice::Quality,
                "sep-quality",
                t!("job.sep.quality"),
                t!("job.sep.quality_hint"),
            ),
            (
                SepChoice::Custom,
                "sep-custom",
                t!("job.sep.custom"),
                t!("job.sep.custom_hint"),
            ),
        ];
        let sep_index = sep_choices.iter().position(|c| c.0 == self.options.sep);
        let game_index = GameChoice::ALL.iter().position(|g| *g == self.options.game);
        let game_missing = |game: GameChoice| {
            let size: vopre_protocol::GameSize = game.into();
            catalog
                .game_sizes
                .get(size.as_str())
                .map(|ids| {
                    let (_, bytes, unknown) = self.missing_among(ids);
                    (bytes, unknown)
                })
                .unwrap_or((0, 0))
        };
        let muted = theme.muted_foreground;
        let show_custom =
            self.source_kind != SourceKind::Song && self.options.sep == SepChoice::Custom;

        v_flex()
            .gap_5()
            .when(self.source_kind != SourceKind::Song, |el| {
                el.child(
                    v_flex()
                        .gap_2()
                        .child(section_title(t!("job.sep.title")))
                        .child(
                            RadioGroup::vertical("sep-mode")
                                .disabled(busy)
                                .children(sep_choices.into_iter().map(
                                    |(choice, id, label, hint)| {
                                        let (bytes, unknown) = sep_missing(choice);
                                        let needs = bytes > 0 || unknown > 0;
                                        Radio::new(id).label(label.into_owned()).child(
                                            h_flex()
                                                .gap_2()
                                                .flex_wrap()
                                                .child(Label::new(hint).text_xs().text_color(muted))
                                                .when(needs, |el| {
                                                    el.child(download_tag(bytes, unknown))
                                                }),
                                        )
                                    },
                                ))
                                .selected_index(sep_index)
                                .on_change(cx.listener(|this, ix: &usize, _, cx| {
                                    let sep = SepChoice::ALL[*ix];
                                    this.update_options(cx, |o| o.sep = sep);
                                })),
                        )
                        .when(show_custom, |el| el.child(self.render_custom(cx))),
                )
            })
            .child(
                v_flex()
                    .gap_2()
                    .child(section_title(t!("job.game.title")))
                    .child(
                        RadioGroup::vertical("game-size")
                            .disabled(busy)
                            .children(GameChoice::ALL.into_iter().map(|game| {
                                let (id, label, hint) = match game {
                                    GameChoice::Small => (
                                        "game-small",
                                        t!("job.game.small"),
                                        t!("job.game.small_hint"),
                                    ),
                                    GameChoice::Medium => (
                                        "game-medium",
                                        t!("job.game.medium"),
                                        t!("job.game.medium_hint"),
                                    ),
                                    GameChoice::Large => (
                                        "game-large",
                                        t!("job.game.large"),
                                        t!("job.game.large_hint"),
                                    ),
                                };
                                let (bytes, unknown) = game_missing(game);
                                Radio::new(id).label(label.into_owned()).child(
                                    h_flex()
                                        .gap_2()
                                        .flex_wrap()
                                        .child(Label::new(hint).text_xs().text_color(muted))
                                        .when(bytes > 0 || unknown > 0, |el| {
                                            el.child(download_tag(bytes, unknown))
                                        }),
                                )
                            }))
                            .selected_index(game_index)
                            .on_change(cx.listener(|this, ix: &usize, _, cx| {
                                let game = GameChoice::ALL[*ix];
                                this.update_options(cx, |o| o.game = game);
                            })),
                    ),
            )
    }

    /// The two model pickers of the Custom separation.
    fn render_custom(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let busy = self.is_busy();
        let muted = theme.muted_foreground;
        let picker = |step: SepStep,
                      select: &Entity<SelectState<Vec<ModelOption>>>,
                      cx: &mut Context<Self>| {
            let (id, label) = match step {
                SepStep::Vocals => ("custom-vocals", t!("job.custom.vocals")),
                SepStep::Karaoke => ("custom-karaoke", t!("job.custom.karaoke")),
            };
            let chosen = match step {
                SepStep::Vocals => self.options.custom.vocals.as_deref(),
                SepStep::Karaoke => self.options.custom.karaoke.as_deref(),
            };
            let empty = !self
                .engine
                .catalog
                .separators_for(step)
                .into_iter()
                .any(|id| !self.missing.contains(id) || Some(id) == chosen);
            let body: AnyElement = if empty {
                h_flex()
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(
                            Label::new(t!("job.custom.none_installed"))
                                .text_xs()
                                .text_color(muted),
                        ),
                    )
                    .child(
                        Button::new(SharedString::from(format!("{id}-browse")))
                            .small()
                            .label(t!("job.custom.browse"))
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.open_models(Some(step), cx)),
                            ),
                    )
                    .into_any_element()
            } else {
                Select::new(select)
                    .small()
                    .disabled(busy)
                    .placeholder(t!("job.custom.choose").into_owned())
                    .accessibility_label(label.clone().into_owned())
                    .into_any_element()
            };
            v_flex()
                .gap_1()
                .child(Label::new(label).text_sm())
                .child(body)
        };
        v_flex()
            .gap_3()
            .pl_6()
            .child(picker(SepStep::Vocals, &self.vocals_select, cx))
            .child(picker(SepStep::Karaoke, &self.karaoke_select, cx))
            .child(
                h_flex().child(
                    Button::new("custom-manage-models")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Settings2)
                        .label(t!("job.custom.manage"))
                        .on_click(cx.listener(|this, _, _, cx| this.open_models(None, cx))),
                ),
            )
    }

    fn render_midi(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let busy = self.is_busy();
        let o = &self.options;
        let voices_text: SharedString = if o.auto_harmony {
            t!("job.harmony.auto_value").into_owned().into()
        } else {
            o.harmony_voices.to_string().into()
        };
        let quantize_text: SharedString = if o.quantize <= 0.0 {
            t!("job.quantize.off").into_owned().into()
        } else {
            format!("{:.1}", o.quantize).into()
        };
        // Monospace only for numbers, so digits don't jump while dragging.
        let value_label = |text: SharedString| {
            let numeric = text.chars().all(|c| c.is_ascii_digit() || c == '.');
            Label::new(text)
                .text_sm()
                .when(numeric, |l| l.font_family(theme.mono_font_family.clone()))
                .text_color(theme.muted_foreground)
        };

        v_flex()
            .gap_4()
            .child(section_title(t!("job.midi.title")))
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        Switch::new("auto-harmony")
                            .label(t!("job.harmony.auto").into_owned())
                            .checked(o.auto_harmony)
                            .disabled(busy)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                let checked = *checked;
                                this.update_options(cx, |o| o.auto_harmony = checked);
                            })),
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .child(Label::new(t!("job.harmony.voices")).text_sm().flex_none())
                            .child(
                                div().flex_1().min_w_0().child(
                                    Slider::new(&self.voices)
                                        .disabled(busy || o.auto_harmony)
                                        .accessibility_label(t!("job.harmony.voices").into_owned()),
                                ),
                            )
                            .child(
                                div()
                                    .w(rems(3.5))
                                    .flex_none()
                                    .child(value_label(voices_text)),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .gap_3()
                    .child(Label::new(t!("job.bpm.label")).text_sm().flex_none())
                    .child(
                        div()
                            .w(rems(9.))
                            .child(NumberInput::new(&self.bpm).small().disabled(busy)),
                    )
                    .child(
                        Label::new(t!("job.bpm.hint"))
                            .text_xs()
                            .text_color(theme.muted_foreground),
                    ),
            )
            .child(
                h_flex()
                    .gap_3()
                    .child(Label::new(t!("job.quantize.label")).text_sm().flex_none())
                    .child(
                        div().flex_1().min_w_0().child(
                            Slider::new(&self.quantize)
                                .disabled(busy)
                                .accessibility_label(t!("job.quantize.label").into_owned()),
                        ),
                    )
                    .child(
                        div()
                            .w(rems(3.5))
                            .flex_none()
                            .child(value_label(quantize_text)),
                    ),
            )
    }

    fn render_export(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let busy = self.is_busy();
        let o = &self.options;
        v_flex()
            .gap_2()
            .child(section_title(t!("job.export.title")))
            .child(
                Checkbox::new("export-dawproject")
                    .label(t!("job.export.dawproject").into_owned())
                    .checked(o.dawproject)
                    .disabled(busy)
                    .on_change(cx.listener(|this, v: &bool, _, cx| {
                        let v = *v;
                        this.update_options(cx, |o| o.dawproject = v);
                    })),
            )
            .child(
                Checkbox::new("export-rpp")
                    .label(t!("job.export.rpp").into_owned())
                    .checked(o.rpp)
                    .disabled(busy)
                    .on_change(cx.listener(|this, v: &bool, _, cx| {
                        let v = *v;
                        this.update_options(cx, |o| o.rpp = v);
                    })),
            )
            .child(
                Checkbox::new("export-musicxml")
                    .label(t!("job.export.musicxml").into_owned())
                    .checked(o.musicxml)
                    .disabled(busy)
                    .on_change(cx.listener(|this, v: &bool, _, cx| {
                        let v = *v;
                        this.update_options(cx, |o| o.musicxml = v);
                    })),
            )
            .child(
                Label::new(t!("job.export.hint"))
                    .text_xs()
                    .text_color(theme.muted_foreground),
            )
            .when(self.source_kind != SourceKind::Song, |el| {
                el.child(
                    div().pt_2().child(
                        Checkbox::new("reuse-stems")
                            .label(t!("job.reuse_stems").into_owned())
                            .checked(o.reuse_stems)
                            .disabled(busy)
                            .on_change(cx.listener(|this, v: &bool, _, cx| {
                                let v = *v;
                                this.update_options(cx, |o| o.reuse_stems = v);
                            })),
                    ),
                )
            })
    }

    fn render_start(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let busy = self.is_busy();
        let (missing, bytes, unknown) = self.required_missing();
        let blocker = if busy { None } else { self.start_blocker(cx) };
        let label = if self.source_kind == SourceKind::Song {
            t!("job.start_redo")
        } else {
            t!("job.start")
        };
        let note: Option<(SharedString, bool)> = match blocker.clone() {
            Some(reason) => Some((reason, true)),
            None if !missing.is_empty() && !busy => {
                Some((download_first_text(bytes, unknown), false))
            }
            None => None,
        };
        v_flex()
            .flex_none()
            .gap_2()
            .p_4()
            .border_t_1()
            .border_color(theme.border)
            .when_some(note, |el, (text, blocked)| {
                el.child(
                    h_flex()
                        .gap_1()
                        .when(blocked, |el| {
                            el.child(
                                Icon::new(IconName::Info)
                                    .small()
                                    .text_color(theme.muted_foreground),
                            )
                        })
                        .child(
                            Label::new(text)
                                .text_xs()
                                .text_color(theme.muted_foreground),
                        ),
                )
            })
            .child(
                Button::new("start-job")
                    .primary()
                    .large()
                    .w_full()
                    .icon(IconName::Play)
                    .label(label)
                    .loading(busy)
                    .disabled(busy || blocker.is_some())
                    .on_click(cx.listener(|this, _, window, cx| this.start(window, cx))),
            )
            .child(
                h_flex()
                    .gap_1()
                    .justify_center()
                    .child(Kbd::label("Ctrl+Enter"))
                    .child(
                        Label::new(t!("job.start_shortcut"))
                            .text_xs()
                            .text_color(theme.muted_foreground),
                    ),
            )
    }

    fn render_options(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .w(rems(27.))
            .flex_none()
            .h_full()
            .border_r_1()
            .border_color(theme.border)
            .child(
                v_flex()
                    .id("job-options")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .p_4()
                    .gap_6()
                    .child(self.render_source(cx))
                    .child(self.render_quality(cx))
                    .child(self.render_midi(cx))
                    .child(self.render_export(cx)),
            )
            .child(self.render_start(cx))
    }

    // -- right side ---------------------------------------------------------------------

    fn render_status(&mut self, cx: &mut Context<Self>) -> AnyElement {
        match &self.run {
            Run::Idle => self.render_idle(cx),
            Run::Downloading {
                ids,
                what,
                done,
                total,
                cancel,
            } => {
                let cancelling = cancel.is_cancelled();
                v_flex()
                    .gap_4()
                    .child(
                        Label::new(t!("job.downloading.title"))
                            .text_xl()
                            .font_semibold(),
                    )
                    .child(
                        Label::new({
                            let (bytes, unknown) = engine::download_bytes(
                                &self.engine.catalog,
                                ids,
                                &self.known_sizes,
                            );
                            if unknown > 0 {
                                t!("job.downloading.body_unknown", count = ids.len())
                            } else {
                                t!(
                                    "job.downloading.body",
                                    count = ids.len(),
                                    size = units::bytes(bytes)
                                )
                            }
                        })
                        .text_color(cx.theme().muted_foreground),
                    )
                    .child(DownloadProgress::new(
                        "job-download",
                        what.clone(),
                        *done,
                        *total,
                    ))
                    .child(self.render_cancel(cancelling, cx))
                    .into_any_element()
            }
            Run::Running {
                stage,
                fraction,
                started,
                cancelling,
                ..
            } => {
                let (stage, fraction, started, cancelling) =
                    (*stage, *fraction, *started, *cancelling);
                self.render_running(stage, fraction, started, cancelling, cx)
            }
            Run::Done { result, elapsed } => self.render_done(result, *elapsed, cx),
            Run::Cancelled { after, download } => {
                let body = match (after, download) {
                    (_, true) => t!("job.cancelled.download"),
                    (Some(stage), false) => {
                        t!("job.cancelled.after", step = stage_text::label(*stage))
                    }
                    (None, false) => t!("job.cancelled.before"),
                };
                v_flex()
                    .gap_3()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Icon::new(IconName::CircleX)
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(
                                Label::new(t!("job.cancelled.title"))
                                    .text_xl()
                                    .font_semibold(),
                            ),
                    )
                    .child(Label::new(body).text_color(cx.theme().muted_foreground))
                    .into_any_element()
            }
            Run::Failed { message, detail } => {
                let log = self.engine.log_path();
                let detail = detail.clone();
                v_flex()
                    .gap_3()
                    .child(
                        Alert::error("job-error", message.clone())
                            .title(t!("job.failed.title").into_owned()),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("open-sidecar-log")
                                    .icon(IconName::FileText)
                                    .label(t!("common.open_log"))
                                    .on_click(move |_, _, _| {
                                        let _ = open::that_detached(&log);
                                    }),
                            )
                            .when(detail.is_some(), |el| {
                                el.child(
                                    Button::new("toggle-error-detail")
                                        .ghost()
                                        .label(if self.show_detail {
                                            t!("job.failed.hide_detail")
                                        } else {
                                            t!("job.failed.show_detail")
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.show_detail = !this.show_detail;
                                            cx.notify();
                                        })),
                                )
                            }),
                    )
                    .when_some(detail.filter(|_| self.show_detail), |el, detail| {
                        let theme = cx.theme();
                        el.child(
                            div()
                                .id("error-detail")
                                .max_h(rems(20.))
                                .overflow_y_scrollbar()
                                .p_2()
                                .rounded(theme.radius)
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.muted)
                                .font_family(theme.mono_font_family.clone())
                                .text_xs()
                                .child(Label::new(detail)),
                        )
                    })
                    .into_any_element()
            }
        }
    }

    fn render_idle(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .child(
                Icon::new(IconName::Inbox)
                    .size(rems(2.5))
                    .text_color(theme.muted_foreground),
            )
            .child(Label::new(t!("job.idle.title")).text_lg().font_semibold())
            .child(
                Label::new(t!("job.idle.body"))
                    .text_sm()
                    .text_color(theme.muted_foreground),
            )
            .into_any_element()
    }

    fn render_cancel(&self, cancelling: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        h_flex()
            .gap_3()
            .child(
                Button::new("cancel-job")
                    .label(if cancelling {
                        t!("common.cancelling")
                    } else {
                        t!("common.cancel")
                    })
                    .disabled(cancelling)
                    .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
            )
            .child(if cancelling {
                Label::new(t!("job.cancelling_note"))
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .into_any_element()
            } else {
                Kbd::label("Esc").into_any_element()
            })
    }

    fn render_running(
        &mut self,
        stage: Option<Stage>,
        fraction: f64,
        started: Instant,
        cancelling: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = stage.map(|s| self.rotator.for_stage(s));
        let theme = cx.theme();
        let title: SharedString = match stage {
            Some(stage) => stage_text::label(stage).into(),
            None => t!("job.preparing").into_owned().into(),
        };
        let message = stage
            .zip(current)
            .and_then(|(s, n)| stage_text::message(s, n));
        let current_ix = stage.and_then(|s| stage_text::STAGES.iter().position(|x| *x == s));

        let steps = stage_text::STAGES.iter().enumerate().map(|(ix, s)| {
            let (icon, color) = match current_ix {
                Some(c) if ix < c => (IconName::CircleCheck, theme.success),
                Some(c) if ix == c => (IconName::LoaderCircle, theme.primary),
                _ => (IconName::Dash, theme.muted_foreground),
            };
            let is_current = current_ix == Some(ix);
            h_flex()
                .gap_2()
                .child(Icon::new(icon).small().text_color(color))
                .child(
                    Label::new(stage_text::label(*s))
                        .text_sm()
                        .when(is_current, |l| l.font_semibold())
                        .when(!is_current, |l| l.text_color(theme.muted_foreground)),
                )
        });

        v_flex()
            .gap_5()
            .child(
                v_flex()
                    .gap_3()
                    .child(
                        h_flex()
                            .justify_between()
                            .gap_4()
                            .child(Label::new(title).text_xl().font_semibold())
                            .child(
                                Label::new(format!("{:.0}%", fraction * 100.0))
                                    .text_xl()
                                    .font_family(theme.mono_font_family.clone()),
                            ),
                    )
                    .child(Progress::new("job-progress").value((fraction * 100.0) as f32))
                    .child(
                        h_flex()
                            .justify_between()
                            .gap_4()
                            .child(
                                div().flex_1().min_w_0().child(
                                    Label::new(message.unwrap_or_default())
                                        .text_sm()
                                        .text_color(theme.muted_foreground),
                                ),
                            )
                            .child(
                                Label::new(t!(
                                    "job.elapsed",
                                    time = units::elapsed(started.elapsed())
                                ))
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .flex_none(),
                            ),
                    ),
            )
            .child(v_flex().gap_1p5().children(steps))
            .child(self.render_cancel(cancelling, cx))
            .into_any_element()
    }

    fn render_done(
        &self,
        result: &JobResult,
        elapsed: Duration,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let song_dir = result.song_dir.clone();
        let zip = result.zip.clone();
        let fact = |label: SharedString, value: SharedString| {
            v_flex()
                .gap_0p5()
                .min_w(rems(7.))
                .child(
                    Label::new(label)
                        .text_xs()
                        .text_color(theme.muted_foreground),
                )
                .child(Label::new(value).text_lg().font_semibold())
        };
        let harmony: SharedString = if result.backing_voices == 0 {
            t!("job.done.no_harmony").into_owned().into()
        } else {
            result.backing_voices.to_string().into()
        };
        v_flex()
            .gap_5()
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Icon::new(IconName::CircleCheck).text_color(theme.success))
                            .child(
                                Label::new(t!("job.done.title"))
                                    .text_sm()
                                    .text_color(theme.muted_foreground),
                            )
                            .child(
                                Label::new(t!("job.done.took", time = units::elapsed(elapsed)))
                                    .text_sm()
                                    .text_color(theme.muted_foreground),
                            )
                            .when(result.reused_stems, |el| {
                                el.child(
                                    Tag::secondary()
                                        .small()
                                        .child(t!("job.done.reused").into_owned()),
                                )
                            }),
                    )
                    .child(Label::new(result.song.clone()).text_xl().font_semibold()),
            )
            .child(
                h_flex()
                    .gap_8()
                    .flex_wrap()
                    .child(fact(
                        t!("job.done.bpm").into_owned().into(),
                        result.bpm.clone().into(),
                    ))
                    .child(fact(
                        t!("job.done.key").into_owned().into(),
                        result.key.clone().into(),
                    ))
                    .child(fact(t!("job.done.harmony").into_owned().into(), harmony))
                    .child(fact(
                        t!("job.done.lead_in").into_owned().into(),
                        format!("{:.2} s", result.pad_sec).into(),
                    )),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        Button::new("open-song-folder")
                            .primary()
                            .icon(IconName::FolderOpen)
                            .label(t!("job.done.open_folder"))
                            .on_click(move |_, _, _| {
                                let _ = open::that_detached(&song_dir);
                            }),
                    )
                    .child(
                        Button::new("reveal-zip")
                            .icon(IconName::Folder)
                            .label(t!("job.done.show_zip"))
                            .on_click(move |_, _, cx| cx.reveal_path(&zip)),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_title(t!("job.done.summary")))
                    .child(
                        div()
                            .p_4()
                            .rounded(theme.radius)
                            .border_1()
                            .border_color(theme.border)
                            .child(TextView::markdown("job-summary", result.summary_md.clone())),
                    ),
            )
            .into_any_element()
    }
}

impl Render for JobView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.render_status(cx);
        h_flex()
            .id("job-view")
            .key_context("JobView")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_start_action))
            .on_action(cx.listener(Self::on_cancel_action))
            .size_full()
            .items_stretch()
            .child(self.render_options(cx))
            .child(
                div()
                    .id("job-status")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scrollbar()
                    .child(div().size_full().p_6().max_w(rems(52.)).child(status)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{custom_options, format_bpm, is_supported_audio, is_web_link};
    use vopre_protocol::{ModelCatalog, SepStep};

    #[test]
    fn custom_pickers_list_installed_models_and_the_current_choice() {
        let catalog: ModelCatalog = serde_json::from_value(serde_json::json!({
            "sep_modes": {}, "game_sizes": {}, "shared": [], "models": {},
            "separators": {
                "hi.ckpt": {"name": "High", "arch": "MDXC", "stems": [],
                            "sdr": {"vocals": 11.5}, "steps": ["vocals"]},
                "lo.onnx": {"name": "Low", "arch": "MDX", "stems": [],
                            "sdr": {"vocals": 8.0}, "steps": ["vocals"]},
                "gone.onnx": {"name": "Gone", "arch": "MDX", "stems": [],
                              "sdr": {}, "steps": ["vocals"]},
                "kara.onnx": {"name": "Kara", "arch": "MDX", "stems": [],
                              "sdr": {}, "steps": ["karaoke"]}
            }
        }))
        .unwrap();
        let installed = |id: &str| id != "gone.onnx";
        let titles = |chosen| -> Vec<String> {
            custom_options(&catalog, SepStep::Vocals, installed, chosen)
                .into_iter()
                .map(|o| format!("{}={}", o.id, o.title))
                .collect()
        };
        assert_eq!(
            titles(None),
            ["hi.ckpt=High · 11.50 dB", "lo.onnx=Low · 8.00 dB"]
        );
        // The "not downloaded" wording depends on the locale, which other tests switch.
        let with_choice = titles(Some("gone.onnx"));
        assert_eq!(with_choice.len(), 3);
        assert!(with_choice[2].starts_with("gone.onnx=") && with_choice[2].contains("Gone"));
        assert!(!with_choice[2].ends_with("=Gone"));
        let kara = custom_options(&catalog, SepStep::Karaoke, |_| false, None);
        assert!(kara.is_empty());
    }

    #[test]
    fn links_and_audio_files() {
        assert!(is_web_link("https://youtu.be/abc"));
        assert!(is_web_link("  http://example.com/x "));
        assert!(!is_web_link("youtube.com/watch?v=1"));
        assert!(!is_web_link("https://"));
        assert!(is_supported_audio(std::path::Path::new("C:/a/b.FLAC")));
        assert!(is_supported_audio(std::path::Path::new("song.mp3")));
        assert!(!is_supported_audio(std::path::Path::new("song.ogg")));
        assert!(!is_supported_audio(std::path::Path::new("song")));
    }

    #[test]
    fn bpm_text() {
        assert_eq!(format_bpm(0.0), "0");
        assert_eq!(format_bpm(128.0), "128");
        assert_eq!(format_bpm(127.5), "127.5");
    }
}
