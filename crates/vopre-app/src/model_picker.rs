//! The manual mode's model picker: a dialog listing every model that fits one separation
//! step, with search, an "installed" / "recommended" filter and a one-line note per model.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use gpui_kit::component::{
    ActiveTheme as _, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    label::Label,
    scroll::ScrollableElement as _,
    tag::Tag,
    v_flex,
};
use gpui_kit::component::{Disableable as _, Selectable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use vopre_protocol::{SepStep, SeparatorInfo};

use crate::engine::{self, Engine};
use crate::model_list::{ModelState, ModelStatus};
use crate::{model_notes, model_query, work};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Show {
    All,
    Installed,
    Recommended,
}

impl Show {
    const ALL: [Self; 3] = [Self::All, Self::Installed, Self::Recommended];
}

/// A column the list can be sorted by (clicking its header).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortBy {
    Name,
    Arch,
    Sdr,
    Status,
}

impl SortBy {
    /// The direction a first click sorts in: names A→Z, scores best first.
    fn starts_descending(self) -> bool {
        self == Self::Sdr
    }
}

/// How a row sorts by status: installed first, then by download size (bytes); `None` when the
/// size isn't known yet, which sorts last.
type StatusKey = Option<(bool, u64)>;

/// Order rows by `by`; ties fall back to the catalog's order (best score first, then name).
/// `status` gives each id's [`StatusKey`].
fn sort_rows(
    rows: &mut [(&str, &SeparatorInfo)],
    by: SortBy,
    descending: bool,
    status: impl Fn(&str) -> StatusKey,
) {
    rows.sort_by(|a, b| {
        let primary = match by {
            // Unknown sizes stay last in both directions.
            SortBy::Status => match (status(a.0), status(b.0)) {
                (Some(x), Some(y)) => (!x.0, x.1).cmp(&(!y.0, y.1)),
                (Some(_), None) => return std::cmp::Ordering::Less,
                (None, Some(_)) => return std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            },
            SortBy::Name => a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()),
            SortBy::Arch => a.1.arch.cmp(&b.1.arch),
            // Unscored models stay last in both directions.
            SortBy::Sdr => match (model_query::vocals_sdr(a.1), model_query::vocals_sdr(b.1)) {
                (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
                (Some(_), None) => return std::cmp::Ordering::Less,
                (None, Some(_)) => return std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            },
        };
        let primary = if descending {
            primary.reverse()
        } else {
            primary
        };
        primary.then_with(|| model_query::list_order(*a, *b))
    });
}

pub enum PickerEvent {
    /// Use this model for the step.
    Chosen(SepStep, String),
    Cancelled,
}

pub struct ModelPicker {
    engine: Arc<Engine>,
    step: SepStep,
    missing: HashSet<String>,
    known_sizes: BTreeMap<String, u64>,
    /// The model the step uses now.
    current: Option<String>,
    /// The highlighted row; starts on the current model.
    selected: Option<String>,
    show: Show,
    /// The clicked column and whether it sorts descending; `None` is the catalog's order.
    sort: Option<(SortBy, bool)>,
    search: Entity<InputState>,
    /// Stops the size lookup when the dialog closes.
    sizes_cancel: vopre_env::CancelToken,
    _sizes_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PickerEvent> for ModelPicker {}

impl Drop for ModelPicker {
    fn drop(&mut self) {
        self.sizes_cancel.cancel();
    }
}

impl ModelPicker {
    pub fn new(
        engine: Arc<Engine>,
        step: SepStep,
        current: Option<String>,
        missing: HashSet<String>,
        known_sizes: BTreeMap<String, u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("picker.search").into_owned()));
        let subscriptions = vec![cx.subscribe_in(
            &search,
            window,
            |this, _, event: &InputEvent, _, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.confirm(cx),
                _ => {}
            },
        )];
        let mut this = Self {
            engine,
            step,
            missing,
            known_sizes,
            selected: current.clone(),
            current,
            show: Show::All,
            sort: None,
            search,
            sizes_cancel: vopre_env::CancelToken::new(),
            _sizes_task: None,
            _subscriptions: subscriptions,
        };
        this.look_up_sizes(cx);
        this
    }

    /// Ask the servers for the sizes of this step's models that aren't downloaded and whose size
    /// isn't known yet (answers are cached in the models folder, so this is quick next time).
    fn look_up_sizes(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .engine
            .catalog
            .separators_for(self.step)
            .into_iter()
            .filter(|id| self.missing.contains(*id) && !self.known_sizes.contains_key(*id))
            .map(str::to_string)
            .collect();
        if ids.is_empty() {
            return;
        }
        let data = self.engine.data().clone();
        let catalog = self.engine.catalog.clone();
        let cancel = self.sizes_cancel.clone();
        self._sizes_task = Some(work::run_with_progress(
            cx,
            move |report| {
                let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
                vopre_env::model_sizes(&data, &catalog, &refs, &cancel, &mut |id, bytes| {
                    report((id.to_string(), bytes))
                })
            },
            |this: &mut Self, batch, cx| {
                this.known_sizes.extend(batch);
                cx.notify();
            },
            |_, result, _| {
                if let Err(err) = result
                    && !matches!(err, vopre_env::Error::Cancelled)
                {
                    log::warn!("model sizes: {err}");
                }
            },
        ));
    }

    pub fn search(&self) -> &Entity<InputState> {
        &self.search
    }

    pub fn title(step: SepStep) -> SharedString {
        let step = match step {
            SepStep::Vocals => t!("models.step.vocals"),
            SepStep::Karaoke => t!("models.step.karaoke"),
            SepStep::Dereverb => t!("models.step.dereverb"),
        };
        t!("picker.title", step = step).into_owned().into()
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.selected.clone() {
            cx.emit(PickerEvent::Chosen(self.step, id));
        }
    }

    fn state(&self, id: &str) -> ModelState {
        if !self.missing.contains(id) {
            return ModelState::Installed;
        }
        let (bytes, _) =
            engine::download_bytes(&self.engine.catalog, &[id.to_string()], &self.known_sizes);
        ModelState::Download { bytes }
    }

    /// The rows to show, best score first (the catalog's order for a step).
    fn rows(&self, cx: &App) -> Vec<(&str, &SeparatorInfo)> {
        let query = self.search.read(cx).value();
        let catalog = &self.engine.catalog;
        let mut rows = catalog
            .separators_for(self.step)
            .into_iter()
            .filter_map(|id| catalog.separators.get(id).map(|info| (id, info)))
            .filter(|(id, info)| model_query::matches_query(id, info, &query))
            .filter(|(id, _)| match self.show {
                Show::All => true,
                Show::Installed => !self.missing.contains(*id),
                Show::Recommended => model_notes::is_recommended(id),
            })
            .collect::<Vec<_>>();
        if let Some((by, descending)) = self.sort {
            sort_rows(&mut rows, by, descending, |id| match self.state(id) {
                ModelState::Installed => Some((true, 0)),
                ModelState::Download { bytes: 0 } => None,
                ModelState::Download { bytes } => Some((false, bytes)),
            });
        }
        rows
    }

    /// Sort by `by`; clicking the sorted column again flips the direction.
    fn toggle_sort(&mut self, by: SortBy, cx: &mut Context<Self>) {
        self.sort = Some(match self.sort {
            Some((current, descending)) if current == by => (by, !descending),
            _ => (by, by.starts_descending()),
        });
        cx.notify();
    }

    /// A clickable column header, with an arrow when the list is sorted by it.
    fn render_head(
        &self,
        id: &'static str,
        label: SharedString,
        by: SortBy,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let arrow = match self.sort {
            Some((current, descending)) if current == by => Some(if descending {
                IconName::ChevronDown
            } else {
                IconName::ChevronUp
            }),
            _ => None,
        };
        h_flex()
            .id(id)
            .gap_1()
            .cursor_pointer()
            .hover(|el| el.text_color(theme.foreground))
            .when(arrow.is_some(), |el| el.text_color(theme.foreground))
            .child(label)
            .when_some(arrow, |el, icon| {
                el.child(gpui_kit::component::Icon::new(icon).xsmall())
            })
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_sort(by, cx)))
    }

    fn render_row(
        &self,
        ix: usize,
        id: &str,
        info: &SeparatorInfo,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let selected = self.selected.as_deref() == Some(id);
        let current = self.current.as_deref() == Some(id);
        let sdr = model_query::vocals_sdr(info);
        let owned = id.to_string();
        h_flex()
            .id(("picker-row", ix))
            .w_full()
            .gap_3()
            .px_3()
            .py_2()
            .items_start()
            .border_b_1()
            .border_color(theme.border)
            .cursor_pointer()
            .when(selected, |el| {
                el.bg(theme.list_active)
                    .border_l_2()
                    .border_color(theme.primary)
            })
            .when(!selected, |el| el.hover(|s| s.bg(theme.list_hover)))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.selected = Some(owned.clone());
                if event.click_count() >= 2 {
                    this.confirm(cx);
                }
                cx.notify();
            }))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        // Long names wrap, and the "in use" tag moves under them, instead of
                        // running into the architecture column.
                        h_flex()
                            .min_w_0()
                            .flex_wrap()
                            .gap_x_2()
                            .gap_y_0p5()
                            .child(
                                Label::new(info.name.clone())
                                    .id(SharedString::from(format!("picker-name:{id}")))
                                    .text_sm()
                                    .when(selected, |l| l.font_semibold()),
                            )
                            .when(current, |el| {
                                el.child(Tag::success().small().child(t!("picker.current")))
                            }),
                    )
                    .child(
                        Label::new(model_notes::note(id, Some(info)))
                            .id(SharedString::from(format!("picker-note:{id}")))
                            .text_xs()
                            .text_color(crate::theme::secondary_text(cx)),
                    ),
            )
            .child(
                // h_flex, not div: in a block the tag stretches to the column's full width.
                h_flex()
                    .w(rems(4.5))
                    .flex_none()
                    .child(Tag::secondary().small().outline().child(info.arch.clone())),
            )
            .child(
                div()
                    .w(rems(3.5))
                    .flex_none()
                    .text_xs()
                    .font_family(theme.mono_font_family.clone())
                    .child(sdr.map_or("—".to_string(), |s| format!("{s:.2}"))),
            )
            .child(
                div()
                    .w(rems(7.5))
                    .flex_none()
                    .child(ModelStatus(self.state(id))),
            )
            .into_any_element()
    }
}

impl Render for ModelPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let total = self.engine.catalog.separators_for(self.step).len();
        let installed = self
            .engine
            .catalog
            .separators_for(self.step)
            .into_iter()
            .filter(|id| !self.missing.contains(*id))
            .count();
        let rows: Vec<(String, SeparatorInfo)> = self
            .rows(cx)
            .into_iter()
            .map(|(id, info)| (id.to_string(), info.clone()))
            .collect();
        let row_elements: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .map(|(ix, (id, info))| self.render_row(ix, id, info, cx))
            .collect();
        let empty = row_elements.is_empty();
        let head_name = self.render_head(
            "picker-sort-name",
            t!("picker.col.model").into_owned().into(),
            SortBy::Name,
            cx,
        );
        let head_arch = self.render_head(
            "picker-sort-arch",
            t!("picker.col.arch").into_owned().into(),
            SortBy::Arch,
            cx,
        );
        let head_sdr = self.render_head("picker-sort-sdr", "SDR".into(), SortBy::Sdr, cx);
        let head_status = self.render_head(
            "picker-sort-status",
            t!("picker.col.status").into_owned().into(),
            SortBy::Status,
            cx,
        );
        let theme = cx.theme();
        let filters = h_flex().gap_1().children(Show::ALL.into_iter().map(|show| {
            let (id, label) = match show {
                Show::All => ("picker-all", t!("picker.show.all")),
                Show::Installed => ("picker-installed", t!("picker.show.installed")),
                Show::Recommended => ("picker-recommended", t!("picker.show.recommended")),
            };
            Button::new(id)
                .xsmall()
                .label(label)
                .map(|b| {
                    if show == self.show {
                        b.primary()
                    } else {
                        b.outline()
                    }
                })
                .selected(show == self.show)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.show = show;
                    cx.notify();
                }))
        }));
        let can_use = self.selected.is_some();
        v_flex()
            .gap_3()
            .child(
                Label::new(t!("picker.summary", total = total, installed = installed))
                    .text_xs()
                    .text_color(theme.muted_foreground),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div().flex_1().child(
                            Input::new(&self.search)
                                .small()
                                .prefix(gpui_kit::component::Icon::new(IconName::Search).small())
                                .cleanable(true),
                        ),
                    )
                    .child(filters),
            )
            .child(
                v_flex()
                    .border_1()
                    .border_color(theme.border)
                    .rounded(theme.radius)
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .gap_3()
                            .px_3()
                            .py_1()
                            .bg(theme.table_head)
                            .border_b_1()
                            .border_color(theme.border)
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(div().flex_1().child(head_name))
                            .child(div().w(rems(4.5)).child(head_arch))
                            .child(
                                // What SDR means, on hover: the column head is the one
                                // place that number is named.
                                div()
                                    .id("picker-sdr-head")
                                    .w(rems(3.5))
                                    .tooltip(|window, cx| {
                                        crate::theme::hint_tooltip(
                                            t!("picker.sdr_hint").into_owned().into(),
                                            window,
                                            cx,
                                        )
                                    })
                                    .child(head_sdr),
                            )
                            .child(div().w(rems(7.5)).child(head_status)),
                    )
                    .child(
                        v_flex()
                            .id("picker-list")
                            .h(rems(25.))
                            .overflow_y_scrollbar()
                            .children(row_elements)
                            .when(empty, |el| {
                                el.child(
                                    div()
                                        .p_4()
                                        .text_sm()
                                        .text_color(theme.muted_foreground)
                                        .child(t!("picker.empty").into_owned()),
                                )
                            }),
                    ),
            )
            .child(
                h_flex().justify_end().child(
                    h_flex()
                        .flex_none()
                        .gap_2()
                        .child(
                            Button::new("picker-cancel")
                                .outline()
                                .label(t!("picker.cancel"))
                                .on_click(
                                    cx.listener(|_, _, _, cx| cx.emit(PickerEvent::Cancelled)),
                                ),
                        )
                        .child(
                            Button::new("picker-use")
                                .primary()
                                .label(t!("picker.use"))
                                .disabled(!can_use)
                                .on_click(cx.listener(|this, _, _, cx| this.confirm(cx))),
                        ),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that brings gpui's own `test` attribute in.
    use super::{SortBy, sort_rows};
    use vopre_protocol::SeparatorInfo;

    fn info(name: &str, arch: &str, sdr: Option<f64>) -> SeparatorInfo {
        serde_json::from_value(serde_json::json!({
            "name": name, "arch": arch, "stems": ["vocals"],
            "sdr": sdr.map_or(serde_json::json!({}), |v| serde_json::json!({"vocals": v})),
            "steps": ["vocals"],
        }))
        .unwrap()
    }

    #[test]
    fn sorts_by_each_column_with_unscored_last() {
        let (a, b, c) = (
            info("beta", "MDX", Some(10.0)),
            info("Alpha", "VR", None),
            info("gamma", "MDXC", Some(12.0)),
        );
        let mut rows = vec![("a", &a), ("b", &b), ("c", &c)];
        let ids = |rows: &[(&str, &SeparatorInfo)]| rows.iter().map(|r| r.0).collect::<String>();

        sort_rows(&mut rows, SortBy::Name, false, |_| None);
        assert_eq!(ids(&rows), "bac");
        sort_rows(&mut rows, SortBy::Name, true, |_| None);
        assert_eq!(ids(&rows), "cab");
        sort_rows(&mut rows, SortBy::Arch, false, |_| None);
        assert_eq!(ids(&rows), "acb");
        sort_rows(&mut rows, SortBy::Sdr, true, |_| None);
        assert_eq!(ids(&rows), "cab");
        sort_rows(&mut rows, SortBy::Sdr, false, |_| None);
        assert_eq!(ids(&rows), "acb");

        // Installed first, then smaller downloads; unknown sizes last either way.
        let status = |id: &str| match id {
            "a" => Some((false, 500)),
            "b" => Some((true, 0)),
            _ => None,
        };
        sort_rows(&mut rows, SortBy::Status, false, status);
        assert_eq!(ids(&rows), "bac");
        sort_rows(&mut rows, SortBy::Status, true, status);
        assert_eq!(ids(&rows), "abc");
    }
}
