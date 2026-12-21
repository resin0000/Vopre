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

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortBy {
    Name,
    Arch,
    Stems,
    Sdr,
    Size,
    Status,
}

impl SortBy {
    fn default_descending(self) -> bool {
        matches!(self, Self::Sdr)
    }
}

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
    /// The clicked column and whether it sorts descending; `None` is the default catalog order.
    sort: Option<(SortBy, bool)>,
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

mod actions;
mod view;

fn preset_label(mode: SepMode) -> String {
    match mode {
        SepMode::Quality => t!("models.preset.quality").into_owned(),
        SepMode::Balanced => t!("models.preset.balanced").into_owned(),
        _ => t!("models.preset.fast").into_owned(),
    }
}

// ---------------------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------------------

/// Column widths (rem). The name takes the rest.
const COL_CHECK: f32 = 2.0;
const COL_ARCH: f32 = 5.5;
const COL_STEMS: f32 = 12.0;
const COL_SDR: f32 = 5.5;
const COL_SIZE: f32 = 6.0;
const COL_STATUS: f32 = 8.5;
const COL_ACTION: f32 = 5.0;

impl Render for ModelsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (border, radius) = (cx.theme().border, cx.theme().radius);
        v_flex()
            .id("models-view")
            .key_context("ModelsView")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_back))
            .size_full()
            .items_center()
            .child(
                v_flex()
                    .size_full()
                    .max_w(rems(88.))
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
                    .child(self.render_footer(cx)),
            )
    }
}
