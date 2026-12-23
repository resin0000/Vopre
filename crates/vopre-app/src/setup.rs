//! Setup: make the data folder ready (uv, FFmpeg, Python environment), start the engine, and
//! offer to download the models of a separation tier (the user picks one; balanced unless they
//! choose otherwise). Every step is skipped when done,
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
    tag::Tag,
    v_flex,
};
use gpui_kit::component::{Disableable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use vopre_core::setup::{self, FailedAt, Phase, SetupModel, tier_index, tier_missing, tier_needs};
use vopre_env::{DataDir, Progress as EnvProgress, Ready, SourceMode};
use vopre_protocol::Language;

use crate::settings::Tier;
use vopre_sidecar::Event;

use crate::download_progress::DownloadProgress;
use crate::engine::{self, Engine};
use crate::model_list::{ModelList, ModelRow, ModelState};
use crate::{Confirm, units, work};

pub enum SetupEvent {
    Ready {
        engine: Arc<Engine>,
        events: flume::Receiver<Event>,
    },
    ChangeFolder,
    /// The user downloaded this tier's models; the job page should start on it.
    TierChosen(Tier),
}

pub struct SetupView {
    data_root: PathBuf,
    source: SourceMode,
    language: Language,
    setup: SetupModel,
    show_log: bool,
    engine: Option<(Arc<Engine>, flume::Receiver<Event>)>,
    focus: FocusHandle,
    _task: Option<Task<()>>,
}

impl EventEmitter<SetupEvent> for SetupView {}

impl Drop for SetupView {
    fn drop(&mut self) {
        self.setup.cancel.cancel();
    }
}

impl SetupView {
    pub fn new(
        data_root: PathBuf,
        source: SourceMode,
        language: Language,
        tier: Tier,
        tier_pending: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut this = Self {
            data_root,
            source,
            language,
            setup: SetupModel::new(tier, tier_pending),
            show_log: false,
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

    fn on_env_progress(&mut self, batch: Vec<EnvProgress>, cx: &mut Context<Self>) {
        self.setup.on_progress(batch);
        cx.notify();
    }

    fn start_environment(&mut self, cx: &mut Context<Self>) {
        let cancel = self.setup.begin_environment();
        let root = self.data_root.clone();
        let source = self.source.clone();
        self._task = Some(work::run_with_progress(
            cx,
            move |report| setup::prepare_environment(&root, &source, &cancel, report),
            Self::on_env_progress,
            |this, result, cx| {
                match result {
                    Ok(ready) => this.start_engine(ready, cx),
                    Err(err) => this.setup.environment_failed(&err),
                }
                cx.notify();
            },
        ));
        cx.notify();
    }

    fn start_engine(&mut self, ready: Ready, cx: &mut Context<Self>) {
        self.setup.begin_engine();
        let language = self.language;
        self._task = Some(work::run_with_progress(
            cx,
            move |_: &mut dyn FnMut(())| Engine::start(ready, language),
            |_, _, _| {},
            |this, result, cx| {
                match result {
                    Ok((engine, events)) => {
                        let engine = Arc::new(engine);
                        if let Some(tier) = this.setup.on_device(engine.info.device.use_gpu) {
                            cx.emit(SetupEvent::TierChosen(tier));
                        }
                        if this.setup.engine_started(tier_needs(&engine)) {
                            cx.emit(SetupEvent::Ready { engine, events });
                        } else {
                            this.engine = Some((engine, events));
                        }
                    }
                    Err(err) => {
                        let mut message = err.to_string();
                        message.push_str(&format!(
                            "\n{}",
                            t!(
                                "setup.see_log",
                                path = DataDir::open(&this.data_root)
                                    .map(|d| d.logs().join("sidecar.log").display().to_string())
                                    .unwrap_or_default()
                            )
                        ));
                        this.setup.engine_failed(message, err.traceback());
                    }
                }
                cx.notify();
            },
        ));
        cx.notify();
    }

    /// Download the chosen tier's missing models (or go on when it has them all).
    fn download_tier(&mut self, cx: &mut Context<Self>) {
        let Some((engine, _)) = &self.engine else {
            return;
        };
        let ids = tier_missing(engine, self.setup.tier);
        cx.emit(SetupEvent::TierChosen(self.setup.tier));
        if ids.is_empty() {
            self.finish(cx);
        } else {
            self.download_models(ids, cx);
        }
    }

    fn download_models(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        let Some((engine, _)) = &self.engine else {
            return;
        };
        let cancel = self.setup.begin_download(ids.clone());
        let engine = engine.clone();
        let data = engine.data().clone();
        let catalog = engine.catalog.clone();
        self._task = Some(work::run_with_progress(
            cx,
            move |report| Engine::download(&data, &catalog, &ids, &cancel, report),
            Self::on_env_progress,
            move |this, result, cx| {
                match result {
                    Ok(()) => this.finish(cx),
                    Err(err) => this.setup.download_failed(&err, || tier_needs(&engine)),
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
        let Some(at) = self.setup.stopped_at() else {
            return;
        };
        match (at, &self.engine) {
            (FailedAt::Models, Some(_)) => self.download_tier(cx),
            _ => {
                self.engine = None;
                self.start_environment(cx);
            }
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.setup.cancel.cancel();
        cx.notify();
    }

    fn on_confirm(&mut self, _: &Confirm, _: &mut Window, cx: &mut Context<Self>) {
        match &self.setup.phase {
            Phase::NeedModels { .. } => self.download_tier(cx),
            Phase::Failed { .. } | Phase::Cancelled { .. } => self.retry(cx),
            _ => {}
        }
    }

    fn render_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        // Body text under each title: the secondary level, not the faint hint grey.
        let (muted, radius, border) =
            (crate::theme::secondary_text(cx), theme.radius, theme.border);
        let cancelling = self.setup.cancel.is_cancelled();
        match &self.setup.phase {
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
            Phase::NeedModels { needs } => {
                let ids = &needs[tier_index(self.setup.tier)];
                let size_mb = self.engine.as_ref().map_or(0, |(e, _)| e.size_mb(ids));
                let cards: Vec<_> = Tier::ALL
                    .iter()
                    .zip(needs)
                    .map(|(&tier, missing)| self.render_tier_card(tier, missing, cx))
                    .collect();
                v_flex()
                    .gap_3()
                    .child(
                        Label::new(t!("setup.models.title"))
                            .text_lg()
                            .font_semibold(),
                    )
                    .child(Label::new(t!("setup.models.body")).text_color(muted))
                    .child(h_flex().w_full().gap_3().items_stretch().children(cards))
                    .when(!ids.is_empty(), |el| {
                        el.child(
                            div()
                                .p_3()
                                .rounded(radius)
                                .border_1()
                                .border_color(border)
                                .child(ModelList::new(self.model_rows(ids))),
                        )
                    })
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
                                    .label(if ids.is_empty() {
                                        t!("setup.models.use")
                                    } else {
                                        t!(
                                            "setup.models.download",
                                            size = units::megabytes(size_mb)
                                        )
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| this.download_tier(cx))),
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

    /// One tier to pick: name, a hardware suggestion and what it still needs to download.
    fn render_tier_card(
        &self,
        tier: Tier,
        missing: &[String],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let selected = tier == self.setup.tier;
        let (name, hw) = match tier {
            Tier::Fast => (t!("job.tier.fast"), t!("setup.tier.fast_hw")),
            Tier::Balanced => (t!("job.tier.balanced"), t!("setup.tier.balanced_hw")),
            Tier::Quality => (t!("job.tier.quality"), t!("setup.tier.quality_hw")),
        };
        let size = if missing.is_empty() {
            t!("setup.models.installed")
        } else {
            let mb = self.engine.as_ref().map_or(0, |(e, _)| e.size_mb(missing));
            t!("setup.models.needs", size = units::megabytes(mb))
        };
        v_flex()
            .id(("setup-tier", tier_index(tier)))
            // Share the row equally and let the text wrap instead of widening the card.
            .flex_1()
            .min_w_0()
            .gap_2()
            .p_3()
            .rounded(theme.radius)
            .border_1()
            .when(selected, |el| el.border_2())
            .border_color(if selected {
                theme.primary
            } else {
                theme.border
            })
            .bg(if selected {
                theme.secondary
            } else {
                theme.background
            })
            .cursor_pointer()
            .hover(|el| el.bg(theme.secondary))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Label::new(name).font_semibold())
                    .when(tier == self.setup.recommended_tier(), |el| {
                        el.child(Tag::secondary().child(t!("setup.models.recommended")))
                    }),
            )
            .child(div().w_full().text_sm().child(hw))
            .child(
                Label::new(size)
                    .text_xs()
                    .text_color(theme.muted_foreground),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.setup.tier = tier;
                cx.notify();
            }))
            .into_any_element()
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
            .when_some(self.setup.step.clone(), |el, step| {
                el.child(Label::new(step).text_sm())
            })
            .child(match &self.setup.download {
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
                        .when(self.setup.log.is_empty(), |el| {
                            el.child(
                                Label::new(t!("setup.log_empty"))
                                    .text_color(theme.muted_foreground),
                            )
                        })
                        // A plain div per line, keyed by index: `Label`s with identical text get
                        // the same a11y node id, which panics in debug builds.
                        .children(
                            self.setup.log.iter().enumerate().map(|(i, line)| {
                                div().id(("setup-log-line", i)).child(line.clone())
                            }),
                        ),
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
