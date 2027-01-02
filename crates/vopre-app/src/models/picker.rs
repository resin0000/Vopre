//! Pick the model for one separation step, in a dialog of the job screen: every model that fits
//! the step, with search, an "installed" / "recommended" filter and a one-line note per model.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use nsh_core::element::{KeyOptions, on_key_with};
use nsh_core::keymap::{OverFocused, When};
use nsh_core::prelude::*;
use vopre_core::engine::{Engine, download_bytes};
use vopre_core::library::presets_using;
use vopre_core::model_query;
use vopre_env::CancelToken;
use vopre_protocol::{SepStep, SeparatorInfo};

use super::controls::search_box;
use crate::services::work;
use crate::shared::{ModelState, model_notes, model_status, preset_label, step_label};
use crate::t;
use crate::ui::{
    Choice, Icon, MONO, Tone, accent, button, card_line, card_radius, control_radius,
    dialog_actions, divider_color, focus_ring, icon, label, muted, rem, row, secondary,
    secondary_color, segments, subtle_color, tag, text_color, tooltip, view_of_width,
};

/// How wide the job screen makes the dialog, in rems.
pub const WIDTH: f32 = 56.0;

/// Column widths (rem). The model takes the rest.
const COL_ARCH: f32 = 4.5;
const COL_SDR: f32 = 3.5;
const COL_STATUS: f32 = 8.5;

pub struct PickerProps {
    pub engine: Arc<Engine>,
    pub step: SepStep,
    /// The model the step uses now; the highlight starts on it.
    pub current: Option<String>,
    /// Models that aren't installed.
    pub missing: HashSet<String>,
    /// Download sizes known already; the picker looks up the others of this step.
    pub known_sizes: BTreeMap<String, u64>,
}

pub enum PickerEvent {
    /// Use this model for the step. The job screen closes the dialog.
    Chosen(SepStep, String),
    /// The Cancel button. (Escape and a press outside close the dialog itself.)
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Show {
    All,
    Installed,
    Recommended,
}

impl Show {
    const ALL: [Self; 3] = [Self::All, Self::Installed, Self::Recommended];

    fn text(self) -> String {
        match self {
            Self::All => t!("picker.show.all"),
            Self::Installed => t!("picker.show.installed"),
            Self::Recommended => t!("picker.show.recommended"),
        }
    }
}

/// A column the list can be sorted by (pressing its head).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortBy {
    Name,
    Arch,
    Sdr,
    Status,
}

impl SortBy {
    /// The direction a first press sorts in: names A→Z, scores best first.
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
                (Some(_), None) => return Ordering::Less,
                (None, Some(_)) => return Ordering::Greater,
                (None, None) => Ordering::Equal,
            },
            SortBy::Name => a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()),
            SortBy::Arch => a.1.arch.cmp(&b.1.arch),
            // Unscored models stay last in both directions.
            SortBy::Sdr => match (model_query::vocals_sdr(a.1), model_query::vocals_sdr(b.1)) {
                (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
                (Some(_), None) => return Ordering::Less,
                (None, Some(_)) => return Ordering::Greater,
                (None, None) => Ordering::Equal,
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

/// Made by the job screen inside the dialog's content, so all of it, the size lookup too
/// (`cleanup`), ends when the dialog closes:
///
/// ```ignore
/// dialog(
///     move || step.get().is_some(),
///     move || step.get().map(picker::title).unwrap_or_default(),
///     picker::WIDTH,
///     move || step.set(None),
///     move || ModelPicker::new(props(), move |event| ..).view(),
/// )
/// ```
#[derive(Clone, Copy)]
pub struct ModelPicker {
    engine: Stored<Arc<Engine>>,
    step: SepStep,
    current: Stored<Option<String>>,
    missing: Stored<HashSet<String>>,
    known_sizes: Signal<BTreeMap<String, u64>>,
    /// The highlighted row.
    selected: Signal<Option<String>>,
    query: Signal<String>,
    show: Signal<Show>,
    /// The pressed column and whether it sorts descending; `None` is the catalog's order.
    sort: Signal<Option<(SortBy, bool)>>,
    emit: Stored<Box<dyn Fn(PickerEvent)>>,
}

/// The dialog's title. Reads the language, like `t!`.
pub fn title(step: SepStep) -> String {
    t!("picker.title", step = step_label(step))
}

impl ModelPicker {
    pub fn new(props: PickerProps, on_event: impl Fn(PickerEvent) + 'static) -> Self {
        let this = Self {
            engine: stored(props.engine),
            step: props.step,
            current: stored(props.current.clone()),
            missing: stored(props.missing),
            known_sizes: signal(props.known_sizes),
            selected: signal(props.current),
            query: signal(String::new()),
            show: signal(Show::All),
            sort: signal(None),
            emit: stored(Box::new(on_event)),
        };
        this.look_up_sizes();
        this
    }

    /// Ask the servers for the sizes of this step's models that aren't downloaded and whose size
    /// isn't known yet (answers are cached in the models folder, so this is quick next time).
    fn look_up_sizes(self) {
        let engine = self.engine.get();
        let ids: Vec<String> = self.known_sizes.with_untracked(|known| {
            let all = engine.catalog.separators_for(self.step).into_iter();
            all.filter(|id| self.is_missing(id) && !known.contains_key(*id))
                .map(str::to_owned)
                .collect()
        });
        if ids.is_empty() {
            return;
        }
        let cancel = CancelToken::new();
        cleanup({
            let cancel = cancel.clone();
            move || cancel.cancel()
        });
        work::run_with_progress(
            Owner::current(),
            move |report| {
                let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
                vopre_env::model_sizes(
                    engine.data(),
                    &engine.catalog,
                    &refs,
                    &cancel,
                    &mut |id, bytes| report((id.to_owned(), bytes)),
                )
            },
            move |batch| self.known_sizes.update(|known| known.extend(batch)),
            |result| match result {
                Ok(()) | Err(vopre_env::Error::Cancelled) => {}
                Err(err) => log::warn!("model sizes: {err}"),
            },
        );
    }

    fn emit(self, event: PickerEvent) {
        self.emit.with(|emit| emit(event));
    }

    fn confirm(self) {
        if let Some(id) = self.selected.get_untracked() {
            self.emit(PickerEvent::Chosen(self.step, id));
        }
    }

    fn is_missing(self, id: &str) -> bool {
        self.missing.with(|missing| missing.contains(id))
    }

    /// Tracked.
    fn state(self, id: &str) -> ModelState {
        if !self.is_missing(id) {
            return ModelState::Installed;
        }
        let engine = self.engine.get();
        let (bytes, _) = self
            .known_sizes
            .with(|known| download_bytes(&engine.catalog, &[id.to_owned()], known));
        ModelState::Download { bytes }
    }

    /// The ids to show, best score first (the catalog's order for a step). Tracked.
    fn rows(self) -> Vec<String> {
        let engine = self.engine.get();
        let catalog = &engine.catalog;
        let (query, show) = (self.query.get(), self.show.get());
        let mut rows = catalog
            .separators_for(self.step)
            .into_iter()
            .filter_map(|id| catalog.separators.get(id).map(|info| (id, info)))
            .filter(|(id, info)| model_query::matches_query(id, info, &query))
            .filter(|(id, _)| match show {
                Show::All => true,
                Show::Installed => !self.is_missing(id),
                Show::Recommended => model_notes::is_recommended(id),
            })
            .collect::<Vec<_>>();
        if let Some((by, descending)) = self.sort.get() {
            sort_rows(&mut rows, by, descending, |id| match self.state(id) {
                ModelState::Installed => Some((true, 0)),
                ModelState::Download { bytes: 0 } => None,
                ModelState::Download { bytes } => Some((false, bytes)),
            });
        }
        rows.into_iter().map(|(id, _)| id.to_owned()).collect()
    }

    /// Sort by `by`; pressing the sorted column again flips the direction.
    fn toggle_sort(self, by: SortBy) {
        self.sort.update(|sort| {
            *sort = Some(match *sort {
                Some((current, descending)) if current == by => (by, !descending),
                _ => (by, by.starts_descending()),
            });
        });
    }

    /// Everything below the title, with the buttons.
    pub fn view(self) -> AnyElement {
        // The search box takes it for Return. It starts a job on the pages and means nothing here.
        let anywhere = KeyOptions {
            when: When::Always,
            over_focused: OverFocused::Always,
            ..KeyOptions::default()
        };
        on_key_with("ctrl+enter", anywhere, |_| {});
        let engine = self.engine.get();
        let all = engine.catalog.separators_for(self.step);
        let total = all.len();
        let installed = all.into_iter().filter(|id| !self.is_missing(id)).count();
        view()
            .min_h_0()
            .flex_shrink_1()
            .gap(rem(0.75))
            .child(muted(move || {
                t!("picker.summary", total = total, installed = installed)
            }))
            .child(self.filters())
            .child(
                view()
                    .min_h_0()
                    .flex_shrink_1()
                    .border_1()
                    .border_color(card_line)
                    .rounded(card_radius())
                    .overflow_hidden()
                    .child(self.heads())
                    .child(self.list()),
            )
            .child(
                dialog_actions()
                    .flex_none()
                    .child(
                        button(|| t!("picker.cancel"))
                            .on_press(move || self.emit(PickerEvent::Cancelled)),
                    )
                    .child(
                        button(|| t!("picker.use"))
                            .primary()
                            .disabled(move || self.selected.with(Option::is_none))
                            .on_press(move || self.confirm()),
                    ),
            )
            .into_element()
    }

    fn filters(self) -> View {
        row()
            .flex_none()
            .child(
                search_box(
                    || t!("picker.search"),
                    || t!("picker.search"),
                    move || self.query.get(),
                    move |query| self.query.set(query.to_owned()),
                    move || self.confirm(),
                )
                .flex_1()
                .min_w_0(),
            )
            .child(segments(
                || t!("create.models.filter"),
                move || self.show.get(),
                Show::ALL.map(|show| Choice::new(show, move || show.text())),
                false,
                move |show| self.show.set(show),
            ))
    }

    fn heads(self) -> View {
        row()
            .flex_none()
            .gap(rem(0.75))
            .px(rem(1.0))
            .py(rem(0.375))
            .bg(subtle_color)
            .border_b_1()
            .border_color(divider_color)
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .child(self.head(SortBy::Name, || t!("picker.col.model"))),
            )
            .child(view_of_width(COL_ARCH).child(self.head(SortBy::Arch, || t!("picker.col.arch"))))
            .child(
                // What SDR means: the column head is the one place that number is named.
                view_of_width(COL_SDR).child(
                    self.head(SortBy::Sdr, || "SDR".to_owned())
                        .tooltip(tooltip(|| t!("picker.sdr_hint"))),
                ),
            )
            .child(
                view_of_width(COL_STATUS)
                    .child(self.head(SortBy::Status, || t!("picker.col.status"))),
            )
    }

    /// Sorts by its column; an arrow shows the direction of the one sorted by.
    fn head(self, by: SortBy, text: fn() -> String) -> View {
        let descending = computed(move || {
            let (current, descending) = self.sort.get()?;
            (current == by).then_some(descending)
        });
        let ink = move || {
            if descending.get().is_some() {
                text_color()
            } else {
                secondary_color()
            }
        };
        row()
            .role(AccessibilityRole::Button)
            .label(text)
            .gap(rem(0.25))
            .cursor_pointer()
            .rounded(control_radius())
            .hover(|s| s.opacity(0.75))
            .focus_visible(focus_ring)
            .on_press(move || self.toggle_sort(by))
            .child(muted(text).number_of_lines(1_u32).text_color(ink))
            .child(dynamic(move || {
                descending.get().map(|descending| {
                    let arrow = if descending {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronUp
                    };
                    icon(arrow, 0.75).text_color(ink)
                })
            }))
    }

    fn list(self) -> List {
        let rows = computed(move || self.rows());
        list(
            move || rows.with(Vec::len),
            move |at| {
                self.row(move || {
                    let ix = at.index();
                    rows.with(|rows| rows.get(ix).cloned())
                })
            },
        )
        .estimated_item_size(rem(3.5))
        .h(rem(25.0))
        .flex_shrink_1()
        .empty(
            view()
                .p(rem(1.0))
                .child(label(|| t!("picker.empty")).text_color(secondary_color)),
        )
    }

    /// The cell of a row. It shows other models as the list scrolls or changes, so all of it
    /// follows `id`.
    fn row(self, id: impl Fn() -> Option<String> + 'static) -> View {
        let id = computed(id);
        // Something of the row's model; empty while the cell has none.
        let text_of = move |f: fn(&str, &SeparatorInfo) -> String| {
            let engine = self.engine.get();
            id.with(|id| {
                let id = id.as_ref()?;
                Some(f(id, engine.catalog.separators.get(id)?))
            })
            .unwrap_or_default()
        };
        let name = move || text_of(|_, info| info.name.clone());
        let selected = computed(move || {
            id.with(|id| id.is_some() && self.selected.with(|selected| selected == id))
        });
        let current =
            computed(move || id.with(|id| id.is_some() && self.current.with(|c| *c == *id)));
        row()
            .role(AccessibilityRole::Radio)
            .label(name)
            .accessibility_state(move || AccessibilityState {
                selected: selected.get(),
                ..AccessibilityState::default()
            })
            .on_press(move |press: &PressEvent| {
                let Some(id) = id.get_untracked() else {
                    return;
                };
                self.selected.set(Some(id));
                if press.clicks >= 2 {
                    self.confirm();
                }
            })
            .cursor_pointer()
            .items_start()
            .gap(rem(0.75))
            .px(rem(1.0))
            .py(rem(0.5))
            .border_b_1()
            .border_color(divider_color)
            .bg(move || {
                if selected.get() {
                    subtle_color()
                } else {
                    AdaptiveColor::TRANSPARENT
                }
            })
            .hover(|s| s.bg(subtle_color))
            // Inside: the frame of the list cuts off what is around a row.
            .focus_visible(|s| focus_ring(s).outline_offset(px(-2.0)))
            .child(when(selected, || {
                view()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(px(3.0))
                    .bg(accent)
            }))
            .child(
                view()
                    .flex_1()
                    .min_w_0()
                    .gap(rem(0.125))
                    .child(
                        // Long names wrap, and the "in use" tag moves under them.
                        row()
                            .flex_wrap()
                            .gap_x(rem(0.5))
                            .gap_y(rem(0.125))
                            .child(
                                label(name)
                                    .flex_shrink_1()
                                    .style_when(selected, |s| s.font_weight(FontWeight::SEMIBOLD)),
                            )
                            .child(when(current, || {
                                tag(Tone::Success, || t!("picker.current"))
                            }))
                            .child(each(
                                move || {
                                    let engine = self.engine.get();
                                    id.with(|id| {
                                        id.as_deref()
                                            .map(|id| presets_using(&engine.catalog, id))
                                            .unwrap_or_default()
                                    })
                                },
                                |preset| preset.as_str(),
                                move |preset, _| {
                                    tag(Tone::Neutral, move || preset_label(preset.get()))
                                },
                            )),
                    )
                    .child(secondary(move || {
                        text_of(|id, info| model_notes::note(id, Some(info)))
                    })),
            )
            .child(
                view_of_width(COL_ARCH)
                    .items_start()
                    .child(tag(Tone::Neutral, move || {
                        text_of(|_, info| info.arch.clone())
                    })),
            )
            .child(
                view_of_width(COL_SDR).child(
                    muted(move || {
                        text_of(|_, info| {
                            model_query::vocals_sdr(info)
                                .map_or_else(|| "—".to_owned(), |sdr| format!("{sdr:.2}"))
                        })
                    })
                    .font_family(MONO)
                    .text_color(text_color),
                ),
            )
            .child(view_of_width(COL_STATUS).child(model_status(move || {
                id.get().map_or(ModelState::Installed, |id| self.state(&id))
            })))
    }
}

#[cfg(test)]
mod tests {
    use vopre_protocol::SeparatorInfo;

    use super::{SortBy, sort_rows};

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
