//! Setup: make the data folder ready (uv, FFmpeg, Python environment), start the engine, and
//! offer to download the models the default settings need. Every step is skipped when done,
//! so on a normal start this screen shows only "Starting the engine…" for a few seconds.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::{
    ActiveTheme as _, IconName, Sizable as _,
    alert::Alert,
    button::{Button, ButtonVariants as _},
    h_flex,
    label::Label,
    progress::Progress,
    scroll::ScrollableElement as _,
    spinner::Spinner,
    v_flex,
};
use gpui_kit::component::{Disableable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use vopre_env::{CancelToken, DataDir, Progress as EnvProgress, Ready, SourceMode, Variant};
use vopre_protocol::{GameSize, Language, SepMode};
use vopre_sidecar::Event;

use crate::download_progress::DownloadProgress;
use crate::engine::{self, Engine};
use crate::model_list::{ModelList, ModelRow, ModelState};
use crate::{Confirm, units, work};

const MAX_LOG_LINES: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FailedAt {
    Environment,
    Engine,
    Models,
}

enum Phase {
    Environment,
    Starting,
    NeedModels { ids: Vec<String>, size_mb: u64 },
    Downloading { ids: Vec<String> },
    Failed { at: FailedAt, message: SharedString },
    Cancelled { at: FailedAt },
}

pub enum SetupEvent {
    Ready {
        engine: Arc<Engine>,
        events: flume::Receiver<Event>,
    },
    ChangeFolder,
}

pub struct SetupView {
    data_root: PathBuf,
    source: SourceMode,
    language: Language,
    phase: Phase,
    /// The step vopre-env is on (its own words, shown as detail).
    step: Option<SharedString>,
    download: Option<(SharedString, u64, u64)>,
    log: Vec<SharedString>,
    show_log: bool,
    cancel: CancelToken,
    engine: Option<(Arc<Engine>, flume::Receiver<Event>)>,
    focus: FocusHandle,
    _task: Option<Task<()>>,
}

impl EventEmitter<SetupEvent> for SetupView {}

impl Drop for SetupView {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl SetupView {
    pub fn new(
        data_root: PathBuf,
        source: SourceMode,
        language: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut this = Self {
            data_root,
            source,
            language,
            phase: Phase::Environment,
            step: None,
            download: None,
            log: Vec::new(),
            show_log: false,
            cancel: CancelToken::new(),
            engine: None,
            focus,
            _task: None,
        };
        this.start_environment(cx);
        this
    }

    /// The language the engine should start in (the user may switch while setup runs).
    pub fn set_language(&mut self, language: Language) {
        self.language = language;
    }

    fn push_log(&mut self, line: String) {
        self.log.push(line.into());
        if self.log.len() > MAX_LOG_LINES {
            let extra = self.log.len() - MAX_LOG_LINES;
            self.log.drain(..extra);
        }
    }

    fn on_env_progress(&mut self, batch: Vec<EnvProgress>, cx: &mut Context<Self>) {
        for p in batch {
            match p {
                EnvProgress::Step(step) => {
                    self.push_log(format!("» {step}"));
                    self.step = Some(step.into());
                    self.download = None;
                }
                EnvProgress::Download { what, done, total } => {
                    self.download = Some((what.into(), done, total));
                }
                EnvProgress::Log(line) => self.push_log(line),
            }
        }
        cx.notify();
    }

    fn start_environment(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Environment;
        self.step = None;
        self.download = None;
        self.cancel = CancelToken::new();
        let root = self.data_root.clone();
        let source = self.source.clone();
        let cancel = self.cancel.clone();
        self._task = Some(work::run_with_progress(
            cx,
            move |report| -> Result<Ready, vopre_env::Error> {
                let data = DataDir::open(&root)?;
                let (variant, reason) = Variant::detect();
                report(EnvProgress::Log(format!(
                    "compute build: {} ({reason})",
                    variant.extra()
                )));
                vopre_env::ensure_ready(&data, &source, variant, &cancel, report)
            },
            Self::on_env_progress,
            |this, result, cx| {
                match result {
                    Ok(ready) => this.start_engine(ready, cx),
                    Err(vopre_env::Error::Cancelled) => {
                        this.phase = Phase::Cancelled {
                            at: FailedAt::Environment,
                        }
                    }
                    Err(err) => {
                        this.push_log(err.to_string());
                        this.phase = Phase::Failed {
                            at: FailedAt::Environment,
                            message: err.to_string().into(),
                        };
                    }
                }
                cx.notify();
            },
        ));
        cx.notify();
    }

    fn start_engine(&mut self, ready: Ready, cx: &mut Context<Self>) {
        self.phase = Phase::Starting;
        self.download = None;
        let language = self.language;
        self._task = Some(work::run_with_progress(
            cx,
            move |_: &mut dyn FnMut(())| Engine::start(ready, language),
            |_, _, _| {},
            |this, result, cx| {
                match result {
                    Ok((engine, events)) => {
                        let engine = Arc::new(engine);
                        let ids = engine.missing_for(SepMode::Fast, GameSize::Small);
                        if ids.is_empty() {
                            cx.emit(SetupEvent::Ready { engine, events });
                        } else {
                            let size_mb = engine.size_mb(&ids);
                            this.engine = Some((engine, events));
                            this.phase = Phase::NeedModels { ids, size_mb };
                        }
                    }
                    Err(err) => {
                        let mut message = err.to_string();
                        if let Some(tb) = err.traceback() {
                            this.push_log(tb.to_string());
                        }
                        message.push_str(&format!(
                            "\n{}",
                            t!(
                                "setup.see_log",
                                path = DataDir::open(&this.data_root)
                                    .map(|d| d.logs().join("sidecar.log").display().to_string())
                                    .unwrap_or_default()
                            )
                        ));
                        this.phase = Phase::Failed {
                            at: FailedAt::Engine,
                            message: message.into(),
                        };
                    }
                }
                cx.notify();
            },
        ));
        cx.notify();
    }

    fn download_models(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        let Some((engine, _)) = &self.engine else {
            return;
        };
        self.phase = Phase::Downloading { ids: ids.clone() };
        self.download = None;
        self.cancel = CancelToken::new();
        let data = engine.data().clone();
        let catalog = engine.catalog.clone();
        let cancel = self.cancel.clone();
        let download_ids = ids.clone();
        self._task = Some(work::run_with_progress(
            cx,
            move |report| Engine::download(&data, &catalog, &download_ids, &cancel, report),
            Self::on_env_progress,
            move |this, result, cx| {
                let size_mb = this
                    .engine
                    .as_ref()
                    .map(|(e, _)| e.size_mb(&ids))
                    .unwrap_or(0);
                match result {
                    Ok(()) => this.finish(cx),
                    Err(vopre_env::Error::Cancelled) => {
                        this.phase = Phase::NeedModels { ids, size_mb };
                    }
                    Err(err) => {
                        this.push_log(err.to_string());
                        this.phase = Phase::Failed {
                            at: FailedAt::Models,
                            message: err.to_string().into(),
                        };
                    }
                }
                cx.notify();
            },
        ));
        cx.notify();
    }

    /// Hand the running engine to the shell.
    fn finish(&mut self, cx: &mut Context<Self>) {
        if let Some((engine, events)) = self.engine.take() {
            cx.emit(SetupEvent::Ready { engine, events });
        }
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        let at = match &self.phase {
            Phase::Failed { at, .. } | Phase::Cancelled { at } => *at,
            _ => return,
        };
        match (at, &self.engine) {
            (FailedAt::Models, Some((engine, _))) => {
                let ids = engine.missing_for(SepMode::Fast, GameSize::Small);
                if ids.is_empty() {
                    self.finish(cx);
                } else {
                    self.download_models(ids, cx);
                }
            }
            _ => {
                self.engine = None;
                self.start_environment(cx);
            }
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.cancel.cancel();
        cx.notify();
    }

    fn on_confirm(&mut self, _: &Confirm, _: &mut Window, cx: &mut Context<Self>) {
        match &self.phase {
            Phase::NeedModels { ids, .. } => self.download_models(ids.clone(), cx),
            Phase::Failed { .. } | Phase::Cancelled { .. } => self.retry(cx),
            _ => {}
        }
    }

    fn render_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let cancelling = self.cancel.is_cancelled();
        match &self.phase {
            Phase::Environment => v_flex()
                .gap_3()
                .child(
                    Label::new(t!("setup.environment.title"))
                        .text_lg()
                        .font_semibold(),
                )
                .child(Label::new(t!("setup.environment.body")).text_color(muted))
                .child(self.render_activity("setup-env-progress"))
                .child(
                    h_flex().justify_end().child(
                        Button::new("setup-cancel")
                            .label(if cancelling {
                                t!("common.cancelling")
                            } else {
                                t!("common.cancel")
                            })
                            .disabled(cancelling)
                            .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                    ),
                )
                .into_any_element(),
            Phase::Starting => v_flex()
                .gap_3()
                .child(
                    h_flex().gap_3().items_center().child(Spinner::new()).child(
                        Label::new(t!("setup.starting.title"))
                            .text_lg()
                            .font_semibold(),
                    ),
                )
                .child(Label::new(t!("setup.starting.body")).text_color(muted))
                .into_any_element(),
            Phase::NeedModels { ids, size_mb } => {
                let rows = self.model_rows(ids);
                let ids = ids.clone();
                v_flex()
                    .gap_3()
                    .child(
                        Label::new(t!("setup.models.title"))
                            .text_lg()
                            .font_semibold(),
                    )
                    .child(
                        Label::new(t!("setup.models.body", size = units::megabytes(*size_mb)))
                            .text_color(muted),
                    )
                    .child(
                        div()
                            .p_3()
                            .rounded(theme.radius)
                            .border_1()
                            .border_color(theme.border)
                            .child(ModelList::new(rows)),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .justify_end()
                            .child(
                                Button::new("setup-models-later")
                                    .ghost()
                                    .label(t!("setup.models.later"))
                                    .on_click(cx.listener(|this, _, _, cx| this.finish(cx))),
                            )
                            .child(
                                Button::new("setup-models-download")
                                    .primary()
                                    .icon(IconName::ArrowDown)
                                    .label(t!(
                                        "setup.models.download",
                                        size = units::megabytes(*size_mb)
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.download_models(ids.clone(), cx)
                                    })),
                            ),
                    )
                    .into_any_element()
            }
            Phase::Downloading { ids } => v_flex()
                .gap_3()
                .child(
                    Label::new(t!("setup.downloading.title"))
                        .text_lg()
                        .font_semibold(),
                )
                .child(
                    Label::new(t!("setup.downloading.body", count = ids.len())).text_color(muted),
                )
                .child(self.render_activity("setup-models-progress"))
                .child(
                    h_flex().justify_end().child(
                        Button::new("setup-cancel-download")
                            .label(if cancelling {
                                t!("common.cancelling")
                            } else {
                                t!("common.cancel")
                            })
                            .disabled(cancelling)
                            .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                    ),
                )
                .into_any_element(),
            Phase::Failed { at, message } => {
                let title = match at {
                    FailedAt::Environment => t!("setup.failed.environment"),
                    FailedAt::Engine => t!("setup.failed.engine"),
                    FailedAt::Models => t!("setup.failed.models"),
                };
                v_flex()
                    .gap_3()
                    .child(Alert::error("setup-error", message.clone()).title(title.into_owned()))
                    .child(self.render_recovery(cx))
                    .into_any_element()
            }
            Phase::Cancelled { .. } => v_flex()
                .gap_3()
                .child(
                    Label::new(t!("setup.cancelled.title"))
                        .text_lg()
                        .font_semibold(),
                )
                .child(Label::new(t!("setup.cancelled.body")).text_color(muted))
                .child(self.render_recovery(cx))
                .into_any_element(),
        }
    }

    /// The models about to be downloaded, by name, with their sizes.
    fn model_rows(&self, ids: &[String]) -> Vec<ModelRow> {
        let Some((engine, _)) = &self.engine else {
            return Vec::new();
        };
        let id_refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let known = vopre_env::known_sizes(engine.data(), &engine.catalog, &id_refs);
        ids.iter()
            .map(|id| {
                let (bytes, _) =
                    engine::download_bytes(&engine.catalog, std::slice::from_ref(id), &known);
                ModelRow {
                    name: engine.catalog.display_name(id).to_string().into(),
                    role: None,
                    state: ModelState::Download { bytes },
                }
            })
            .collect()
    }

    /// Step text plus either the download bar or an indeterminate bar.
    fn render_activity(&self, id: &'static str) -> impl IntoElement {
        v_flex()
            .gap_2()
            .when_some(self.step.clone(), |el, step| {
                el.child(Label::new(step).text_sm())
            })
            .child(match &self.download {
                Some((what, done, total)) => {
                    DownloadProgress::new(id, what.clone(), *done, *total).into_any_element()
                }
                None => Progress::new(id).loading(true).into_any_element(),
            })
    }

    fn render_recovery(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let log = DataDir::open(&self.data_root)
            .map(|d| d.logs().join("sidecar.log"))
            .ok();
        h_flex()
            .gap_2()
            .justify_end()
            .child(
                Button::new("setup-change-folder")
                    .ghost()
                    .label(t!("setup.change_folder"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SetupEvent::ChangeFolder))),
            )
            .when_some(log.filter(|p| p.is_file()), |el, log| {
                el.child(
                    Button::new("setup-open-log")
                        .label(t!("common.open_log"))
                        .on_click(move |_, _, _| {
                            let _ = open::that_detached(&log);
                        }),
                )
            })
            .child(
                Button::new("setup-retry")
                    .primary()
                    .icon(IconName::RefreshCw)
                    .label(t!("common.retry"))
                    .on_click(cx.listener(|this, _, _, cx| this.retry(cx))),
            )
    }

    fn render_log(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .gap_2()
            .child(
                h_flex().child(
                    Button::new("setup-toggle-log")
                        .ghost()
                        .small()
                        .icon(if self.show_log {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .label(if self.show_log {
                            t!("setup.hide_details")
                        } else {
                            t!("setup.show_details")
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_log = !this.show_log;
                            cx.notify();
                        })),
                ),
            )
            .when(self.show_log, |el| {
                el.child(
                    v_flex()
                        .id("setup-log")
                        .h(rems(16.))
                        .p_2()
                        .gap_0p5()
                        .rounded(theme.radius)
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.muted)
                        .font_family(theme.mono_font_family.clone())
                        .text_xs()
                        .overflow_y_scrollbar()
                        .when(self.log.is_empty(), |el| {
                            el.child(
                                Label::new(t!("setup.log_empty"))
                                    .text_color(theme.muted_foreground),
                            )
                        })
                        // A plain div per line, keyed by index: `Label`s with identical text get
                        // the same a11y node id, which panics in debug builds.
                        .children(self.log.iter().enumerate().map(|(i, line)| {
                            div().id(("setup-log-line", i)).child(line.clone())
                        })),
                )
            })
    }
}

impl Render for SetupView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("setup-view")
            .key_context("SetupView")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_confirm))
            .size_full()
            .flex()
            .justify_center()
            .overflow_y_scrollbar()
            .p_8()
            .child(
                v_flex()
                    .w_full()
                    .max_w(rems(42.))
                    .mt(rems(4.))
                    .gap_6()
                    .child(
                        Label::new(t!(
                            "setup.title",
                            folder = self.data_root.display().to_string()
                        ))
                        .text_sm()
                        .text_color(cx.theme().muted_foreground),
                    )
                    .child(self.render_body(cx))
                    .child(self.render_log(cx)),
            )
    }
}
