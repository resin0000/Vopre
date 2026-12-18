//! The model library: every separation model audio-separator can load, searchable and
//! filterable, with sizes, what is installed, multi-select download with progress, and
//! delete. Reached from the header of the job screen; the shell keeps this view alive while
//! the user goes back to the job screen, so a download can keep running.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, WindowExt as _,
    alert::Alert,
    button::{Button, ButtonVariant, ButtonVariants as _},
    checkbox::Checkbox,
    h_flex,
    input::{Input, InputEvent, InputState},
    label::Label,
    progress::Progress,
    radio::RadioGroup,
    scroll::Scrollbar,
    skeleton::Skeleton,
    spinner::Spinner,
    tag::Tag,
    v_flex,
};
use gpui_kit::component::{Disableable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use vopre_env::{CancelToken, Progress as EnvProgress};
use vopre_protocol::{SepMode, SepStep};

use crate::activity::Activity;
use crate::download_progress::DownloadProgress;
use crate::engine::Engine;
use crate::model_query::{
    ByteTally, Filter, Size, StepFilter, list_order, overall_fraction, selection_total, vocals_sdr,
};
use crate::{GoBack, units, work};

pub enum ModelsEvent {
    Back,
}

/// One model as the list shows it; built once from the catalog.
struct Row {
    id: SharedString,
    name: SharedString,
    arch: SharedString,
    stems: SharedString,
    sdr: Option<f64>,
    /// Presets (Fast / Quality) that use this model.
    presets: Vec<SepMode>,
}

/// Reported by the download worker.
enum DownloadEvent {
    Started(String),
    Bytes { done: u64, total: u64 },
    Installed(String),
    Failed(String, String),
}

struct Download {
    queue: Vec<String>,
    /// Models finished or failed so far.
    processed: usize,
    current: Option<String>,
    tally: ByteTally,
    /// Sum of the queued models' sizes, when all are known.
    total_bytes: Option<u64>,
    cancel: CancelToken,
}

enum Notice {
    Error {
        title: SharedString,
        detail: SharedString,
    },
    Info(SharedString),
}

pub struct ModelsView {
    engine: Arc<Engine>,
    activity: Entity<Activity>,
    rows: Vec<Row>,
    /// Indexes into `rows` that pass the filter, in list order.
    visible: Vec<usize>,
    search: Entity<InputState>,
    filter: Filter,
    installed: HashSet<String>,
    sizes: HashMap<String, Size>,
    selected: BTreeSet<String>,
    failed: BTreeMap<String, SharedString>,
    download: Option<Download>,
    deleting: Option<String>,
    notice: Option<Notice>,
    models_revision: u64,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    sizes_cancel: Option<CancelToken>,
    _sizes_task: Option<Task<()>>,
    _download_task: Option<Task<()>>,
    _delete_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ModelsEvent> for ModelsView {}

impl Drop for ModelsView {
    fn drop(&mut self) {
        if let Some(cancel) = &self.sizes_cancel {
            cancel.cancel();
        }
        if let Some(download) = &self.download {
            download.cancel.cancel();
        }
    }
}

impl ModelsView {
    pub fn new(
        engine: Arc<Engine>,
        activity: Entity<Activity>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let catalog = &engine.catalog;
        let mut list: Vec<_> = catalog
            .separators
            .iter()
            .map(|(id, info)| (id.as_str(), info))
            .collect();
        list.sort_by(|a, b| list_order(*a, *b));
        let rows = list
            .into_iter()
            .map(|(id, info)| Row {
                id: id.to_string().into(),
                name: info.name.clone().into(),
                arch: info.arch.clone().into(),
                stems: info.stems.join(", ").into(),
                sdr: vocals_sdr(info),
                presets: [SepMode::Fast, SepMode::Quality]
                    .into_iter()
                    .filter(|m| {
                        catalog
                            .sep_modes
                            .get(m.as_str())
                            .is_some_and(|ids| ids.iter().any(|x| x == id))
                            || catalog
                                .dereverb_modes
                                .get(m.as_str())
                                .is_some_and(|x| x == id)
                    })
                    .collect(),
            })
            .collect();

        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("models.search").into_owned()));
        let subscriptions = vec![
            cx.subscribe_in(&search, window, |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.filter.query = state.read(cx).value().to_string();
                    this.apply_filter(cx);
                }
            }),
            cx.observe(&activity, |this, activity, cx| {
                let revision = activity.read(cx).models_revision();
                if revision != this.models_revision {
                    this.models_revision = revision;
                    this.refresh_installed();
                }
                cx.notify();
            }),
        ];
        let models_revision = activity.read(cx).models_revision();

        let mut this = Self {
            engine,
            activity,
            rows,
            visible: Vec::new(),
            search,
            filter: Filter::default(),
            installed: HashSet::new(),
            sizes: HashMap::new(),
            selected: BTreeSet::new(),
            failed: BTreeMap::new(),
            download: None,
            deleting: None,
            notice: None,
            models_revision,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            sizes_cancel: None,
            _sizes_task: None,
            _download_task: None,
            _delete_task: None,
            _subscriptions: subscriptions,
        };
        this.refresh_installed();
        this.load_known_sizes();
        this.apply_filter(cx);
        this
    }

    // -- showing and hiding -------------------------------------------------------------

    /// The screen is shown; `step` pre-filters the list to the models of that step.
    pub fn show(&mut self, step: Option<SepStep>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(step) = step {
            self.filter.step = StepFilter::for_step(step);
            self.filter.installed_only = false;
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        self.refresh_installed();
        self.apply_filter(cx);
        self.start_size_lookup(cx);
        window.focus(&self.search.focus_handle(cx), cx);
    }

    /// The screen is hidden: stop looking up sizes (a download keeps going).
    pub fn hide(&mut self) {
        if let Some(cancel) = self.sizes_cancel.take() {
            cancel.cancel();
        }
        self._sizes_task = None;
    }

    // -- data ---------------------------------------------------------------------------

    fn all_ids(&self) -> Vec<&str> {
        self.rows.iter().map(|r| r.id.as_ref()).collect()
    }

    fn refresh_installed(&mut self) {
        let ids = self.all_ids();
        let missing: HashSet<&str> =
            vopre_env::missing_models(self.engine.data(), &self.engine.catalog, &ids)
                .into_iter()
                .collect();
        self.installed = ids
            .into_iter()
            .filter(|id| !missing.contains(id))
            .map(str::to_string)
            .collect();
        // Installed models can't be selected for download.
        let installed = &self.installed;
        self.selected.retain(|id| !installed.contains(id));
        if self.filter.installed_only {
            self.visible = self.filter_rows();
        }
    }

    fn load_known_sizes(&mut self) {
        let ids = self.all_ids();
        let known = vopre_env::known_sizes(self.engine.data(), &self.engine.catalog, &ids);
        self.sizes = self
            .rows
            .iter()
            .map(|r| {
                let size = known
                    .get(r.id.as_ref())
                    .map_or(Size::Pending, |b| Size::Known(*b));
                (r.id.to_string(), size)
            })
            .collect();
    }

    /// Ask the servers for the sizes not known yet (in the background, cancelled on hide).
    fn start_size_lookup(&mut self, cx: &mut Context<Self>) {
        if self._sizes_task.is_some() {
            return;
        }
        let ids: Vec<String> = self
            .sizes
            .iter()
            .filter(|(_, s)| **s == Size::Pending)
            .map(|(id, _)| id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        let cancel = CancelToken::new();
        self.sizes_cancel = Some(cancel.clone());
        let data = self.engine.data().clone();
        let catalog = self.engine.catalog.clone();
        self._sizes_task = Some(work::run_with_progress(
            cx,
            move |report| {
                let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
                let result =
                    vopre_env::model_sizes(&data, &catalog, &refs, &cancel, &mut |id, b| {
                        report((id.to_string(), b))
                    });
                (ids, result)
            },
            |this: &mut Self, batch, cx| {
                for (id, bytes) in batch {
                    this.sizes.insert(id, Size::Known(bytes));
                }
                cx.notify();
            },
            |this, (ids, result), cx| {
                this._sizes_task = None;
                this.sizes_cancel = None;
                match result {
                    Err(vopre_env::Error::Cancelled) => {}
                    other => {
                        if let Err(err) = other {
                            log::warn!("model sizes: {err}");
                        }
                        for id in ids {
                            if let Some(s @ Size::Pending) = this.sizes.get_mut(&id) {
                                *s = Size::Unknown;
                            }
                        }
                    }
                }
                cx.notify();
            },
        ));
    }

    // -- filtering and selection --------------------------------------------------------

    fn filter_rows(&self) -> Vec<usize> {
        let catalog = &self.engine.catalog;
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                catalog.separators.get(row.id.as_ref()).is_some_and(|info| {
                    self.filter
                        .accepts(&row.id, info, self.installed.contains(row.id.as_ref()))
                })
            })
            .map(|(ix, _)| ix)
            .collect()
    }

    fn apply_filter(&mut self, cx: &mut Context<Self>) {
        self.visible = self.filter_rows();
        cx.notify();
    }

    fn set_step(&mut self, step: StepFilter, cx: &mut Context<Self>) {
        self.filter.step = step;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.apply_filter(cx);
    }

    fn clear_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter = Filter::default();
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.apply_filter(cx);
    }

    fn toggle(&mut self, id: &str, checked: bool, cx: &mut Context<Self>) {
        if checked {
            self.selected.insert(id.to_string());
        } else {
            self.selected.remove(id);
        }
        cx.notify();
    }

    /// Why downloading or deleting isn't possible right now.
    fn blocked_reason(&self, cx: &App) -> Option<SharedString> {
        if self.activity.read(cx).is_job_busy() {
            Some(t!("models.blocked_by_job").into_owned().into())
        } else {
            None
        }
    }

    fn can_modify(&self, cx: &App) -> bool {
        self.blocked_reason(cx).is_none() && self.download.is_none() && self.deleting.is_none()
    }

    fn set_library_busy(&self, busy: bool, cx: &mut Context<Self>) {
        self.activity
            .update(cx, |a, cx| a.set_library_busy(busy, cx));
    }

    // -- download -----------------------------------------------------------------------

    fn start_download(&mut self, cx: &mut Context<Self>) {
        if !self.can_modify(cx) || self.selected.is_empty() {
            return;
        }
        // In list order, so the progress follows what the user sees.
        let queue: Vec<String> = self
            .rows
            .iter()
            .filter(|r| self.selected.contains(r.id.as_ref()))
            .map(|r| r.id.to_string())
            .collect();
        let total = selection_total(&queue, &self.sizes);
        let cancel = CancelToken::new();
        self.download = Some(Download {
            queue: queue.clone(),
            processed: 0,
            current: None,
            tally: ByteTally::default(),
            total_bytes: (total.unknown == 0).then_some(total.bytes),
            cancel: cancel.clone(),
        });
        self.failed.clear();
        self.notice = None;
        self.set_library_busy(true, cx);
        let data = self.engine.data().clone();
        let catalog = self.engine.catalog.clone();
        self._download_task = Some(work::run_with_progress(
            cx,
            move |report: &mut dyn FnMut(DownloadEvent)| {
                for id in &queue {
                    if cancel.is_cancelled() {
                        return Err(vopre_env::Error::Cancelled);
                    }
                    report(DownloadEvent::Started(id.clone()));
                    let result =
                        vopre_env::download_models(&data, &catalog, &[id], &cancel, &mut |p| {
                            if let EnvProgress::Download { done, total, .. } = p {
                                report(DownloadEvent::Bytes { done, total });
                            }
                        });
                    match result {
                        Ok(()) => report(DownloadEvent::Installed(id.clone())),
                        Err(vopre_env::Error::Cancelled) => {
                            return Err(vopre_env::Error::Cancelled);
                        }
                        Err(err) => report(DownloadEvent::Failed(id.clone(), err.to_string())),
                    }
                }
                Ok(())
            },
            |this: &mut Self, batch, cx| this.on_download_events(batch, cx),
            |this, result, cx| this.on_download_done(result, cx),
        ));
        cx.notify();
    }

    fn on_download_events(&mut self, batch: Vec<DownloadEvent>, cx: &mut Context<Self>) {
        let mut changed = false;
        for event in batch {
            let size = |id: &str| match self.sizes.get(id) {
                Some(Size::Known(b)) => Some(*b),
                _ => None,
            };
            let Some(download) = &mut self.download else {
                return;
            };
            match event {
                DownloadEvent::Started(id) => download.current = Some(id),
                DownloadEvent::Bytes { done, total } => {
                    download.tally.on_file_progress(done, total)
                }
                DownloadEvent::Installed(id) => {
                    download.tally.finish_model(size(&id));
                    download.processed += 1;
                    download.current = None;
                    self.selected.remove(&id);
                    self.installed.insert(id);
                    changed = true;
                }
                DownloadEvent::Failed(id, err) => {
                    download.tally.finish_model(None);
                    download.processed += 1;
                    download.current = None;
                    self.failed.insert(id, err.into());
                }
            }
        }
        if changed {
            self.activity.update(cx, |a, cx| a.models_changed(cx));
        }
        cx.notify();
    }

    fn on_download_done(&mut self, result: Result<(), vopre_env::Error>, cx: &mut Context<Self>) {
        self.download = None;
        self._download_task = None;
        self.refresh_installed();
        self.notice = match result {
            Err(vopre_env::Error::Cancelled) => Some(Notice::Info(
                t!("models.download.cancelled").into_owned().into(),
            )),
            Err(err) => Some(Notice::Error {
                title: t!("models.download.failed_title").into_owned().into(),
                detail: err.to_string().into(),
            }),
            Ok(()) => self.failed.iter().next().map(|(id, err)| Notice::Error {
                title: t!(
                    "models.download.some_failed",
                    count = self.failed.len(),
                    name = self.display_name(id)
                )
                .into_owned()
                .into(),
                detail: err.clone(),
            }),
        };
        self.set_library_busy(false, cx);
        self.activity.update(cx, |a, cx| a.models_changed(cx));
        cx.notify();
    }

    fn cancel_download(&mut self, cx: &mut Context<Self>) {
        if let Some(download) = &self.download {
            download.cancel.cancel();
            cx.notify();
        }
    }

    // -- delete -------------------------------------------------------------------------

    fn display_name(&self, id: &str) -> SharedString {
        self.rows
            .iter()
            .find(|r| r.id.as_ref() == id)
            .map(|r| r.name.clone())
            .unwrap_or_else(|| id.to_string().into())
    }

    fn confirm_delete(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_modify(cx) {
            return;
        }
        let name = self.display_name(&id);
        let size = match self.sizes.get(id.as_ref()) {
            Some(Size::Known(b)) => units::bytes(*b),
            _ => t!("models.size.unknown").into_owned(),
        };
        let presets = self
            .rows
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.presets.clone())
            .unwrap_or_default();
        let mut description = t!("models.delete.body", size = size).into_owned();
        if let Some(preset) = presets.first() {
            description.push('\n');
            description.push_str(&t!(
                "models.delete.preset_note",
                preset = preset_label(*preset)
            ));
        }
        let title = t!("models.delete.title", name = name.as_ref()).into_owned();
        let this = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let this = this.clone();
            let id = id.clone();
            alert
                .title(title.clone())
                .description(description.clone())
                .confirm()
                .ok_text(t!("models.delete.confirm").into_owned())
                .ok_variant(ButtonVariant::Danger)
                .cancel_text(t!("common.cancel").into_owned())
                .on_ok(move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.delete(id.to_string(), cx));
                    true
                })
        });
    }

    fn delete(&mut self, id: String, cx: &mut Context<Self>) {
        if !self.can_modify(cx) {
            return;
        }
        self.deleting = Some(id.clone());
        self.notice = None;
        self.set_library_busy(true, cx);
        let data = self.engine.data().clone();
        let catalog = self.engine.catalog.clone();
        let job = cx.background_executor().spawn({
            let id = id.clone();
            async move { vopre_env::delete_model(&data, &catalog, &id) }
        });
        self._delete_task = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.deleting = None;
                if let Err(err) = result {
                    this.notice = Some(Notice::Error {
                        title: t!(
                            "models.delete.failed",
                            name = this.display_name(&id).as_ref()
                        )
                        .into_owned()
                        .into(),
                        detail: err.to_string().into(),
                    });
                }
                this.refresh_installed();
                this.set_library_busy(false, cx);
                this.activity.update(cx, |a, cx| a.models_changed(cx));
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn on_back(&mut self, _: &GoBack, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(ModelsEvent::Back);
    }
}

fn preset_label(mode: SepMode) -> String {
    match mode {
        SepMode::Quality => t!("models.preset.quality").into_owned(),
        _ => t!("models.preset.fast").into_owned(),
    }
}

// ---------------------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------------------

/// Column widths (rem). The name takes the rest.
const COL_CHECK: f32 = 2.0;
const COL_ARCH: f32 = 5.0;
const COL_STEMS: f32 = 10.0;
const COL_SDR: f32 = 5.5;
const COL_SIZE: f32 = 6.0;
const COL_STATUS: f32 = 8.5;
const COL_ACTION: f32 = 5.0;

impl ModelsView {
    fn render_top(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let installed = self.installed.len();
        h_flex()
            .flex_none()
            .gap_3()
            .child(
                Button::new("models-back")
                    .ghost()
                    .small()
                    .icon(IconName::ArrowLeft)
                    .label(t!("models.back"))
                    .tooltip("Esc")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ModelsEvent::Back))),
            )
            .child(Label::new(t!("models.title")).text_lg().font_semibold())
            .child(
                Label::new(t!(
                    "models.count",
                    installed = installed,
                    total = self.rows.len()
                ))
                .text_sm()
                .text_color(theme.muted_foreground),
            )
    }

    fn render_filters(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let step_ix = StepFilter::ALL.iter().position(|s| *s == self.filter.step);
        h_flex()
            .flex_none()
            .flex_wrap()
            .gap_4()
            .child(
                div().w(rems(20.)).child(
                    Input::new(&self.search)
                        .small()
                        .prefix(Icon::new(IconName::Search).small())
                        .cleanable(true)
                        .aria_label(t!("models.search_label")),
                ),
            )
            .child(
                RadioGroup::horizontal("models-step")
                    .children([
                        t!("models.step.all").into_owned(),
                        t!("models.step.vocals").into_owned(),
                        t!("models.step.karaoke").into_owned(),
                        t!("models.step.dereverb").into_owned(),
                        t!("models.step.other").into_owned(),
                    ])
                    .selected_index(step_ix)
                    .on_change(cx.listener(|this, ix: &usize, _, cx| {
                        this.set_step(StepFilter::ALL[*ix], cx);
                    })),
            )
            .child(
                Checkbox::new("models-installed-only")
                    .label(t!("models.installed_only").into_owned())
                    .checked(self.filter.installed_only)
                    .on_change(cx.listener(|this, v: &bool, _, cx| {
                        this.filter.installed_only = *v;
                        this.apply_filter(cx);
                    })),
            )
    }

    fn render_header_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let head = |key: &'static str, text: SharedString| {
            Label::new(text)
                .id(SharedString::from(format!("models-head:{key}")))
                .text_xs()
                .font_semibold()
                .text_color(theme.muted_foreground)
        };
        h_flex()
            .flex_none()
            .h(rems(2.25))
            .px_2()
            .gap_2()
            .border_b_1()
            .border_color(theme.border)
            .child(div().w(rems(COL_CHECK)).flex_none())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(head("name", t!("models.col.name").into_owned().into())),
            )
            .child(
                div()
                    .w(rems(COL_ARCH))
                    .flex_none()
                    .child(head("arch", t!("models.col.arch").into_owned().into())),
            )
            .child(
                div()
                    .w(rems(COL_STEMS))
                    .flex_none()
                    .child(head("stems", t!("models.col.stems").into_owned().into())),
            )
            .child(
                div()
                    .w(rems(COL_SDR))
                    .flex_none()
                    .child(head("sdr", t!("models.col.sdr").into_owned().into())),
            )
            .child(
                div()
                    .w(rems(COL_SIZE))
                    .flex_none()
                    .child(head("size", t!("models.col.size").into_owned().into())),
            )
            .child(
                div()
                    .w(rems(COL_STATUS))
                    .flex_none()
                    .child(head("status", t!("models.col.status").into_owned().into())),
            )
            .child(div().w(rems(COL_ACTION)).flex_none())
    }

    fn render_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        range
            .filter_map(|ix| self.visible.get(ix).copied())
            .map(|row_ix| self.render_row(row_ix, cx))
            .collect()
    }

    fn render_row(&self, row_ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let row = &self.rows[row_ix];
        let id = row.id.clone();
        let installed = self.installed.contains(id.as_ref());
        let selected = self.selected.contains(id.as_ref());
        let downloading = self.download.as_ref();
        let is_current = downloading.is_some_and(|d| d.current.as_deref() == Some(id.as_ref()));
        let is_queued = downloading.is_some_and(|d| d.queue.iter().any(|q| q == id.as_ref()));
        let can_modify = self.can_modify(cx);
        // Labels take their a11y id from the call site, and every row shares these, so key them.
        let lid = |col: &str| SharedString::from(format!("model-{col}:{id}"));

        let size: AnyElement = match self.sizes.get(id.as_ref()) {
            Some(Size::Known(b)) => Label::new(units::bytes(*b))
                .id(lid("size"))
                .text_sm()
                .font_family(theme.mono_font_family.clone())
                .into_any_element(),
            Some(Size::Unknown) => Label::new(t!("models.size.unknown"))
                .id(lid("size"))
                .text_sm()
                .text_color(muted)
                .into_any_element(),
            _ => Skeleton::new()
                .w(rems(3.5))
                .h(rems(0.75))
                .into_any_element(),
        };
        let sdr: AnyElement = match row.sdr {
            Some(v) => Label::new(format!("{v:.2} dB"))
                .id(lid("sdr"))
                .text_sm()
                .font_family(theme.mono_font_family.clone())
                .into_any_element(),
            None => Label::new("—")
                .id(lid("sdr"))
                .text_sm()
                .text_color(muted)
                .into_any_element(),
        };
        let status: AnyElement = if installed {
            h_flex()
                .gap_1()
                .child(
                    Icon::new(IconName::CircleCheck)
                        .small()
                        .text_color(theme.success),
                )
                .child(Label::new(t!("models.status.installed")).id(lid("status")).text_sm())
                .into_any_element()
        } else if is_current {
            h_flex()
                .gap_1()
                .child(Spinner::new().small())
                .child(Label::new(t!("models.status.downloading")).id(lid("status")).text_sm())
                .into_any_element()
        } else if self.failed.contains_key(id.as_ref()) {
            h_flex()
                .gap_1()
                .child(
                    Icon::new(IconName::CircleX)
                        .small()
                        .text_color(theme.danger),
                )
                .child(
                    Label::new(t!("models.status.failed"))
                        .id(lid("status"))
                        .text_sm()
                        .text_color(theme.danger),
                )
                .into_any_element()
        } else if is_queued {
            Label::new(t!("models.status.queued"))
                .id(lid("status"))
                .text_sm()
                .text_color(muted)
                .into_any_element()
        } else {
            Label::new(t!("models.status.not_installed"))
                .id(lid("status"))
                .text_sm()
                .text_color(muted)
                .into_any_element()
        };
        let action: AnyElement = if installed {
            let deleting = self.deleting.as_deref() == Some(id.as_ref());
            Button::new(SharedString::from(format!("delete-model:{id}")))
                .ghost()
                .xsmall()
                .label(t!("models.delete.button"))
                .when_some(self.blocked_reason(cx), |b, reason| b.tooltip(reason))
                .loading(deleting)
                .disabled(!can_modify)
                .on_click(cx.listener({
                    let id = id.clone();
                    move |this, _, window, cx| this.confirm_delete(id.clone(), window, cx)
                }))
                .into_any_element()
        } else {
            div().into_any_element()
        };

        h_flex()
            .id(SharedString::from(format!("model-row:{id}")))
            .w_full()
            .h(rems(2.75))
            .px_2()
            .gap_2()
            .border_b_1()
            .border_color(theme.border)
            .when(selected, |el| el.bg(theme.accent))
            .child(
                div().w(rems(COL_CHECK)).flex_none().child(
                    Checkbox::new(SharedString::from(format!("select-model:{id}")))
                        .accessibility_label(row.name.clone())
                        .checked(selected || installed)
                        .disabled(installed || downloading.is_some())
                        .on_change(cx.listener({
                            let id = id.clone();
                            move |this, v: &bool, _, cx| this.toggle(&id, *v, cx)
                        })),
                ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .child(Label::new(row.name.clone())
                                    .id(lid("name"))
                                    .text_sm()
                                    .truncate()),
                    )
                    .children(row.presets.iter().map(|p| {
                        Tag::secondary()
                            .small()
                            .outline()
                            .flex_none()
                            .child(preset_label(*p))
                    })),
            )
            .child(
                div()
                    .w(rems(COL_ARCH))
                    .flex_none()
                    .child(Label::new(row.arch.clone())
                            .id(lid("arch"))
                            .text_sm()
                            .text_color(muted)),
            )
            .child(
                div()
                    .w(rems(COL_STEMS))
                    .flex_none()
                    .overflow_hidden()
                    .child(
                        Label::new(row.stems.clone())
                            .id(lid("stems"))
                            .text_sm()
                            .text_color(muted)
                            .truncate(),
                    ),
            )
            .child(div().w(rems(COL_SDR)).flex_none().child(sdr))
            .child(div().w(rems(COL_SIZE)).flex_none().child(size))
            .child(div().w(rems(COL_STATUS)).flex_none().child(status))
            .child(div().w(rems(COL_ACTION)).flex_none().child(action))
            .into_any_element()
    }

    fn render_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        if self.rows.is_empty() || self.visible.is_empty() {
            let (title, body) = if self.rows.is_empty() {
                (t!("models.empty.title"), t!("models.empty.body"))
            } else {
                (t!("models.no_match.title"), t!("models.no_match.body"))
            };
            return v_flex()
                .flex_1()
                .min_h_0()
                .items_center()
                .justify_center()
                .gap_2()
                .child(
                    Icon::new(IconName::HardDrive)
                        .size(rems(2.5))
                        .text_color(theme.muted_foreground),
                )
                .child(Label::new(title).text_lg().font_semibold())
                .child(
                    Label::new(body)
                        .text_sm()
                        .text_color(theme.muted_foreground),
                )
                .when(!self.filter.is_default(), |el| {
                    el.child(
                        Button::new("models-clear-filters")
                            .small()
                            .label(t!("models.clear_filters"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.clear_filters(window, cx)),
                            ),
                    )
                })
                .into_any_element();
        }
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                uniform_list(
                    "models-list",
                    self.visible.len(),
                    cx.processor(|this, range: Range<usize>, _, cx| this.render_rows(range, cx)),
                )
                .track_scroll(&self.scroll)
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .bottom_0()
                    .w(Scrollbar::width())
                    .child(Scrollbar::vertical(&self.scroll).viewport_from_layout()),
            )
            .into_any_element()
    }

    fn render_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let notice = self.notice.as_ref().map(|n| match n {
            Notice::Error { title, detail } => Alert::error("models-notice", detail.clone())
                .title(title.clone())
                .into_any_element(),
            Notice::Info(text) => Alert::info("models-notice", text.clone()).into_any_element(),
        });

        let body: AnyElement = if let Some(d) = &self.download {
            let cancelling = d.cancel.is_cancelled();
            let total = d.queue.len();
            let amount = match d.total_bytes {
                Some(bytes) => t!(
                    "models.download.progress_bytes",
                    done = d.processed.min(total),
                    total = total,
                    received = units::bytes(d.tally.done().min(bytes)),
                    size = units::bytes(bytes)
                ),
                None => t!(
                    "models.download.progress",
                    done = d.processed.min(total),
                    total = total
                ),
            };
            let fraction = overall_fraction(&d.tally, d.total_bytes, d.processed, total);
            let (file_done, file_total) = d.tally.file();
            let current = d
                .current
                .as_deref()
                .map(|id| self.display_name(id))
                .unwrap_or_default();
            h_flex()
                .gap_4()
                .items_end()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_3()
                        .child(
                            v_flex()
                                .gap_2()
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .gap_3()
                                        .child(
                                            Label::new(t!("models.download.title"))
                                                .text_sm()
                                                .font_semibold(),
                                        )
                                        .child(Label::new(amount).text_sm().text_color(muted)),
                                )
                                .child(
                                    Progress::new("models-overall")
                                        .value((fraction * 100.0) as f32),
                                ),
                        )
                        .when(d.current.is_some(), |el| {
                            el.child(DownloadProgress::new(
                                "models-file",
                                current,
                                file_done,
                                file_total,
                            ))
                        }),
                )
                .child(
                    Button::new("models-cancel-download")
                        .label(if cancelling {
                            t!("common.cancelling")
                        } else {
                            t!("common.cancel")
                        })
                        .disabled(cancelling)
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_download(cx))),
                )
                .into_any_element()
        } else {
            let total = selection_total(&self.selected, &self.sizes);
            let summary: SharedString = if total.count == 0 {
                t!("models.selection.none").into_owned().into()
            } else if total.unknown == 0 {
                t!(
                    "models.selection.summary",
                    count = total.count,
                    size = units::bytes(total.bytes)
                )
                .into_owned()
                .into()
            } else if total.unknown == total.count {
                t!("models.selection.summary_unknown", count = total.count)
                    .into_owned()
                    .into()
            } else {
                t!(
                    "models.selection.summary_partial",
                    count = total.count,
                    size = units::bytes(total.bytes),
                    unknown = total.unknown
                )
                .into_owned()
                .into()
            };
            let reason = self.blocked_reason(cx);
            let can = self.can_modify(cx) && total.count > 0;
            h_flex()
                .gap_3()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            Label::new(summary)
                                .text_sm()
                                .when(total.count == 0, |l| l.text_color(muted)),
                        )
                        .when_some(reason, |el, reason| {
                            el.child(
                                h_flex()
                                    .gap_1()
                                    .child(Icon::new(IconName::Info).small().text_color(muted))
                                    .child(Label::new(reason).text_xs().text_color(muted)),
                            )
                        }),
                )
                .when(total.count > 0, |el| {
                    el.child(
                        Button::new("models-clear-selection")
                            .ghost()
                            .label(t!("models.selection.clear"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.selected.clear();
                                cx.notify();
                            })),
                    )
                })
                .child(
                    Button::new("models-download")
                        .primary()
                        .icon(IconName::ArrowDown)
                        .label(t!("models.download.button"))
                        .disabled(!can)
                        .on_click(cx.listener(|this, _, _, cx| this.start_download(cx))),
                )
                .into_any_element()
        };

        v_flex()
            .flex_none()
            .gap_3()
            .px_6()
            .py_4()
            .border_t_1()
            .border_color(theme.border)
            .children(notice)
            .child(body)
    }
}

impl Render for ModelsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (border, radius) = (cx.theme().border, cx.theme().radius);
        v_flex()
            .id("models-view")
            .key_context("ModelsView")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_back))
            .size_full()
            .child(
                v_flex()
                    .flex_none()
                    .gap_4()
                    .px_6()
                    .pt_4()
                    .pb_3()
                    .child(self.render_top(cx))
                    .child(self.render_filters(cx)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .mx_6()
                    .mb_4()
                    .border_1()
                    .border_color(border)
                    .rounded(radius)
                    .overflow_hidden()
                    .child(self.render_header_row(cx))
                    .child(self.render_list(cx)),
            )
            .child(self.render_footer(cx))
    }
}
