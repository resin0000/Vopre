//! The list of models: column heads that sort, a row per model, and what shows when there is none.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::library::{Library, Row, SortBy};
use vopre_core::model_query::Size;
use vopre_core::units;

use super::Models;
use crate::shared::preset_label;
use crate::t;
use crate::ui::{
    Icon, MONO, Tone, button, card_title, checkbox, col, danger_color, full_text_on_hover, icon,
    label, muted, rem, row, skeleton, spinner, success_color, tag, tooltip, view_of_width,
    virtual_list,
};

/// Column widths (rem). The name takes the rest.
const COL_CHECK: f32 = 2.0;
const COL_ARCH: f32 = 5.5;
const COL_STEMS: f32 = 12.0;
const COL_SDR: f32 = 5.5;
const COL_SIZE: f32 = 6.0;
const COL_STATUS: f32 = 8.5;
const COL_ACTION: f32 = 5.0;
const ROW_HEIGHT: f32 = 2.75;
/// What is left of a name in a narrow window, where other columns shrink instead.
const NAME_MIN: f32 = 8.0;
/// In a table narrower than this, less than one stem would be left of that column.
const STEMS_FROM: f32 = 49.0;
/// More don't fit; the rest is in the tooltip.
const STEMS_SHOWN: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Status {
    #[default]
    NotInstalled,
    Installed,
    Downloading,
    Failed,
    Queued,
}

impl Status {
    fn of(library: &Library, id: &str) -> Self {
        let download = library.download.as_ref();
        if library.installed.contains(id) {
            Self::Installed
        } else if download.is_some_and(|d| d.current.as_deref() == Some(id)) {
            Self::Downloading
        } else if library.failed.contains_key(id) {
            Self::Failed
        } else if download.is_some_and(|d| d.queue.iter().any(|queued| queued == id)) {
            Self::Queued
        } else {
            Self::NotInstalled
        }
    }

    fn text(self) -> String {
        match self {
            Self::NotInstalled => t!("models.status.not_installed"),
            Self::Installed => t!("models.status.installed"),
            Self::Downloading => t!("models.status.downloading"),
            Self::Failed => t!("models.status.failed"),
            Self::Queued => t!("models.status.queued"),
        }
    }
}

impl Models {
    pub(super) fn table(self) -> AnyElement {
        let any = computed(move || self.read(|l| !l.visible.is_empty()));
        view()
            .flex_1()
            .min_h_0()
            .on_layout(move |frame: &Bounds<Points>| {
                self.stems_fit.set(frame.size.width >= rem(STEMS_FROM)());
            })
            .child(self.heads())
            .child(when(any, move || self.list()).otherwise(move || self.no_models()))
            .into_element()
    }

    fn heads(self) -> View {
        let head = move |width: f32, by, text: fn() -> String| {
            view_of_width(width).flex_row().child(self.head(by, text))
        };
        row()
            .flex_none()
            .h(rem(2.25))
            .px_2()
            .border_b_1()
            .border_color(|| theme().border)
            .child(view_of_width(COL_CHECK))
            .child(
                row()
                    .flex_1()
                    .min_w(rem(NAME_MIN))
                    .child(self.head(SortBy::Name, || t!("models.col.name"))),
            )
            .child(
                gives_way(head(COL_ARCH, SortBy::Arch, || t!("models.col.arch")), 1.0)
                    .justify_center(),
            )
            .child(when(self.stems_fit, move || {
                gives_way(
                    head(COL_STEMS, SortBy::Stems, || t!("models.col.stems")),
                    FIRST,
                )
            }))
            .child(gives_way(
                head(COL_SDR, SortBy::Sdr, || t!("models.col.sdr")),
                1.0,
            ))
            .child(head(COL_SIZE, SortBy::Size, || t!("models.col.size")))
            .child(head(COL_STATUS, SortBy::Status, || t!("models.col.status")))
            .child(view_of_width(COL_ACTION))
    }

    /// Sorts by its column; an arrow shows the direction of the one sorted by.
    fn head(self, by: SortBy, text: fn() -> String) -> View {
        let descending = computed(move || {
            self.read(|l| l.sort)
                .and_then(|(current, descending)| (current == by).then_some(descending))
        });
        let title = move || match descending.get() {
            Some(true) => format!("{} ↓", text()),
            Some(false) => format!("{} ↑", text()),
            None => text(),
        };
        view()
            .role(AccessibilityRole::Button)
            .label(title)
            .cursor_pointer()
            .rounded(px(4.0))
            .focus_visible(|s| s.outline(px(2.0)).outline_color(|| theme().ring))
            .on_press(move || self.toggle_sort(by))
            .child(
                muted(title)
                    .font_weight(FontWeight::SEMIBOLD)
                    .number_of_lines(1_u32)
                    .text_color(move || {
                        if descending.get().is_some() {
                            theme().foreground
                        } else {
                            theme().muted_foreground
                        }
                    }),
            )
    }

    fn list(self) -> List {
        let count = move || self.read(|l| l.visible.len());
        virtual_list(count, ROW_HEIGHT, move |at| self.row(at))
            .element_ref(&self.list)
            .content_offset(Point {
                x: px(0.0),
                y: self.scrolled.get(),
            })
            .on_scroll(move |event: &ScrollEvent| {
                self.scrolled.replace(event.offset.y);
            })
    }

    /// The cell of a row. It shows other models as the list scrolls or changes, so all of it
    /// follows `item`.
    fn row(self, at: Position) -> View {
        let item = computed(move || {
            let ix = at.index();
            self.read(|l| l.visible.get(ix).map(|ix| l.rows[*ix].clone()))
        });
        let id = move || item.with_untracked(|r| r.as_ref().map(|r| r.id.clone()));
        let status = computed(move || {
            item.with(|r| {
                let r = r.as_ref()?;
                Some(self.read(|l| Status::of(l, &r.id)))
            })
            .unwrap_or_default()
        });
        let installed = computed(move || status.get() == Status::Installed);
        let selected = computed(move || {
            item.with(|r| {
                r.as_ref()
                    .is_some_and(|r| self.read(|l| l.selected.contains(&r.id)))
            })
        });
        let downloading = computed(move || self.read(|l| l.download.is_some()));
        row()
            .h_full()
            .px_2()
            .border_b_1()
            .border_color(|| theme().border)
            .bg(move || {
                theme()
                    .accent
                    .opacity(if selected.get() { 1.0 } else { 0.0 })
            })
            .child(
                view_of_width(COL_CHECK).child(
                    checkbox(
                        move || selected.get() || installed.get(),
                        "",
                        move || installed.get() || downloading.get(),
                        move |on| {
                            if let Some(id) = id() {
                                self.change(|l| l.select(&id, on));
                            }
                        },
                    )
                    .accessibility_label(move || Some(text_of(item, |r| r.name.clone()).into())),
                ),
            )
            .child(name_cell(item))
            .child(
                gives_way(view_of_width(COL_ARCH), 1.0)
                    .items_center()
                    .child(tag(Tone::Neutral, move || {
                        text_of(item, |r| r.arch.clone())
                    })),
            )
            .child(when(self.stems_fit, move || stems_cell(item)))
            .child(gives_way(view_of_width(COL_SDR), 1.0).child(sdr_text(item)))
            .child(view_of_width(COL_SIZE).child(self.size_cell(item)))
            .child(status_cell(status))
            .child(
                view_of_width(COL_ACTION).child(when(installed, move || self.delete_button(item))),
            )
    }

    fn size_cell(self, item: Memo<Option<Row>>) -> impl IntoElement {
        let size = computed(move || {
            item.with(|r| {
                let r = r.as_ref()?;
                self.read(|l| l.sizes.get(&r.id).copied())
            })
        });
        let pending = computed(move || matches!(size.get(), None | Some(Size::Pending)));
        when(pending, || skeleton(3.5)).otherwise(move || {
            let known = move || matches!(size.get(), Some(Size::Known(_)));
            label(move || match size.get() {
                Some(Size::Known(bytes)) => units::bytes(bytes),
                _ => t!("models.size.unknown"),
            })
            .number_of_lines(1_u32)
            .font_family(move || {
                if known() {
                    MONO.into()
                } else {
                    crate::i18n::ui_font()
                }
            })
            .text_color(value_color(known))
        })
    }

    fn delete_button(self, item: Memo<Option<Row>>) -> AnyElement {
        let deleting = computed(move || {
            item.with(|r| {
                r.as_ref()
                    .is_some_and(|r| self.read(|l| l.deleting.as_ref() == Some(&r.id)))
            })
        });
        let make = move || {
            button(|| t!("models.delete.button"))
                .ghost()
                .xsmall()
                .loading(deleting)
                .disabled(move || !self.can_modify())
                .on_press(move || {
                    if let Some(id) = item.with_untracked(|r| r.as_ref().map(|r| r.id.clone())) {
                        self.confirm_delete(id);
                    }
                })
        };
        let blocked = computed(move || self.activity.is_job_busy());
        when(blocked, move || {
            make().tooltip(|| t!("models.blocked_by_job"))
        })
        .otherwise(make)
        .into_element()
    }

    /// In place of the list while it has no rows.
    fn no_models(self) -> View {
        let none = computed(move || self.read(|l| l.rows.is_empty()));
        let filtered = computed(move || self.read(|l| !l.filter.is_default()));
        col()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .child(icon(Icon::HardDrive, 2.5).text_color(|| theme().muted_foreground))
            .child(
                card_title(move || {
                    if none.get() {
                        t!("models.empty.title")
                    } else {
                        t!("models.no_match.title")
                    }
                })
                .text_lg(),
            )
            .child(
                label(move || {
                    if none.get() {
                        t!("models.empty.body")
                    } else {
                        t!("models.no_match.body")
                    }
                })
                .text_color(|| theme().muted_foreground),
            )
            .child(when(filtered, move || {
                button(|| t!("models.clear_filters"))
                    .small()
                    .on_press(move || self.clear_filters())
            }))
    }
}

/// The share of what shrinks away before anything else in its row does.
const FIRST: f32 = 1000.0;

/// `part` shrinks, and is cut off, when the window is too narrow for the whole row.
fn gives_way(part: View, share: f32) -> View {
    part.flex_shrink(share).min_w_0().overflow_hidden()
}

/// Something of the row's model; empty while the cell has none.
fn text_of(item: Memo<Option<Row>>, f: impl FnOnce(&Row) -> String) -> String {
    item.with(|row| row.as_ref().map(f).unwrap_or_default())
}

/// Muted when the value isn't there.
fn value_color(known: impl Fn() -> bool + 'static) -> impl Fn() -> AdaptiveColor + 'static {
    move || {
        if known() {
            theme().foreground
        } else {
            theme().muted_foreground
        }
    }
}

fn name_cell(item: Memo<Option<Row>>) -> View {
    row()
        .flex_1()
        .min_w(rem(NAME_MIN))
        .overflow_hidden()
        .child(full_text_on_hover(move || text_of(item, |r| r.name.clone()), label).flex_shrink_1())
        .child(each(
            move || item.with(|r| r.as_ref().map(|r| r.presets.clone()).unwrap_or_default()),
            |preset| preset.as_str(),
            |preset, _| {
                gives_way(view(), FIRST)
                    .child(tag(Tone::Neutral, move || preset_label(preset.get())))
            },
        ))
}

fn sdr_text(item: Memo<Option<Row>>) -> Text {
    let sdr = computed(move || item.with(|r| r.as_ref().and_then(|r| r.sdr)));
    label(move || {
        sdr.get()
            .map_or_else(|| "—".to_owned(), |sdr| format!("{sdr:.2} dB"))
    })
    .number_of_lines(1_u32)
    .font_family(MONO)
    .text_color(value_color(move || sdr.get().is_some()))
}

fn stems_cell(item: Memo<Option<Row>>) -> impl IntoElement {
    let stems = computed(move || {
        item.with(|r| {
            let stems = r.as_ref().map_or("", |r| r.stems.as_str());
            stems
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
    });
    let more = computed(move || stems.with(|s| s.len().saturating_sub(STEMS_SHOWN)));
    let cell = move || {
        gives_way(view_of_width(COL_STEMS), FIRST)
            .flex_row()
            .items_center()
            .gap_1()
            .child(each(
                move || {
                    stems.with(|s| {
                        let shown = s.iter().take(STEMS_SHOWN).cloned();
                        shown.enumerate().collect::<Vec<_>>()
                    })
                },
                |(ix, _)| *ix,
                |stem, _| tag(Tone::Neutral, move || stem.get().1),
            ))
    };
    when(
        move || more.get() > 0,
        move || {
            cell()
                .tooltip(tooltip(move || stems.with(|s| s.join(", "))))
                .child(tag(Tone::Neutral, move || format!("+{}", more.get())))
        },
    )
    .otherwise(cell)
}

fn status_cell(status: Memo<Status>) -> View {
    view_of_width(COL_STATUS)
        .flex_row()
        .items_center()
        .gap_1()
        .child(dynamic(move || match status.get() {
            Status::Installed => Some(icon(Icon::CircleCheck, 0.875).text_color(success_color)),
            Status::Downloading => Some(spinner(0.875)),
            Status::Failed => Some(icon(Icon::CircleX, 0.875).text_color(danger_color)),
            Status::NotInstalled | Status::Queued => None,
        }))
        .child(
            label(move || status.get().text())
                .number_of_lines(1_u32)
                .text_color(move || match status.get() {
                    Status::Installed | Status::Downloading => theme().foreground,
                    Status::Failed => danger_color(),
                    Status::NotInstalled | Status::Queued => theme().muted_foreground,
                }),
        )
}
