//! The list of separation models, with the filters above it and "Used by Vopre" below, all in one
//! scroll view.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::library::{Library, Row, RowState};

use super::cells::{self, Status};
use super::{Models, centered};
use crate::shared::model_notes;
use crate::t;
use crate::ui::{
    BAR_ROOM, Icon, button, card_fill, card_line, card_radius, card_title, divider, icon, rem, row,
    secondary, view_of_width, virtual_list,
};

/// Row heights in rems: name and note; in the narrow form the stems are below them.
const ROW: f32 = 3.75;
const ROW_NARROW: f32 = 4.75;

/// Column widths in rems. The name takes the rest.
const COL_STEMS: f32 = 9.0;

impl Models {
    pub(super) fn list(self, width: f32, wide: bool) -> List {
        let count = move || self.read(|l| l.visible.len());
        let height = if wide { ROW } else { ROW_NARROW };
        virtual_list(count, height, move |at| {
            centered(width, self.row(at, wide)).h_full()
        })
        .header(centered(width, self.top()))
        .empty(centered(width, self.no_models()))
        .footer(
            view()
                .child(centered(width, self.used_by_vopre()))
                .pb(rem(BAR_ROOM)),
        )
        .element_ref(&self.list)
        .content_offset(Point {
            x: px(0.0),
            y: self.scrolled.get(),
        })
        .on_scroll(move |event: &ScrollEvent| {
            self.scrolled.replace(event.offset.y);
        })
    }

    /// The cell of a row, which draws its piece of the card that all of them make. It shows other
    /// models as the list scrolls or changes, so everything in it follows `item`.
    fn row(self, at: Position, wide: bool) -> View {
        let item = computed(move || {
            let ix = at.index();
            self.read(|l| l.visible.get(ix).map(|ix| l.rows[*ix].clone()))
        });
        let status = computed(move || {
            let status = |library: &Library, id: &str| Status::from(library.row_state(id));
            item.with(|r| r.as_ref().map(|r| self.read(|l| status(l, &r.id))))
                .unwrap_or_default()
        });
        let first = computed(move || at.index() == 0);
        let last = computed(move || self.read(|l| at.index() + 1 >= l.visible.len()));
        let line = |here: Memo<bool>| move || px(if here.get() { 1.0 } else { 0.0 });
        let corner = |here: Memo<bool>| {
            move || {
                if here.get() { card_radius()() } else { px(0.0) }
            }
        };
        view()
            .h_full()
            .bg(card_fill)
            .border_color(card_line)
            .border_l_1()
            .border_r_1()
            .border_t(line(first))
            .border_b(line(last))
            .rounded_t(corner(first))
            .rounded_b(corner(last))
            .child(when(move || !first.get(), || divider().mx(rem(1.0))))
            .child(
                row()
                    .role(AccessibilityRole::Group)
                    .label(move || text_of(item, |r| r.name.clone()))
                    .flex_1()
                    .min_h_0()
                    .gap(rem(1.0))
                    .px(rem(1.0))
                    .child(self.about(item, status, wide))
                    .children(wide.then(|| {
                        view_of_width(COL_STEMS)
                            .child(cells::cut_off(move || text_of(item, |r| r.stems.clone())))
                    }))
                    .child(cells::score(move || {
                        item.with(|r| r.as_ref().and_then(|r| r.sdr))
                    }))
                    .child(cells::size(move || {
                        item.with(|r| {
                            let r = r.as_ref()?;
                            self.read(|l| l.sizes.get(&r.id).copied())
                        })
                    }))
                    .child(self.action(item, status)),
            )
    }

    /// The name with its tags, then the note or why it couldn't be downloaded.
    fn about(self, item: Memo<Option<Row>>, status: Memo<Status>, wide: bool) -> View {
        let failed = computed(move || match status.get() {
            Status::Failed(why) => Some(why),
            _ => None,
        });
        let note = move || {
            let id = text_of(item, |r| r.id.clone());
            self.engine
                .with(|engine| model_notes::note(&id, engine.catalog.separators.get(&id)))
        };
        view()
            .flex_1()
            .min_w_0()
            .gap(rem(0.125))
            .child(cells::name(
                move || text_of(item, |r| r.name.clone()),
                move || text_of(item, |r| r.arch.clone()),
                move || item.with(|r| r.as_ref().map(|r| r.presets.clone()).unwrap_or_default()),
            ))
            .child(
                when(
                    move || failed.with(Option::is_some),
                    move || cells::problem(move || failed.get().unwrap_or_default()),
                )
                .otherwise(move || cells::cut_off(note)),
            )
            .children((!wide).then(|| cells::cut_off(move || text_of(item, |r| r.stems.clone()))))
    }

    /// In place of the rows while there are none.
    fn no_models(self) -> View {
        let none = computed(move || self.read(|l| l.rows.is_empty()));
        let filtered = computed(move || self.read(|l| !l.filter.is_default()));
        let elsewhere = computed(move || self.used().is_empty());
        // What was searched for may be below, under "Used by Vopre".
        view().child(when(elsewhere, move || {
            view()
                .items_center()
                .gap(rem(0.5))
                .py(rem(4.0))
                .child(icon(Icon::HardDrive, 2.5).text_color(|| theme().muted_foreground))
                .child(card_title(move || {
                    if none.get() {
                        t!("models.empty.title")
                    } else {
                        t!("models.no_match.title")
                    }
                }))
                .child(secondary(move || {
                    if none.get() {
                        t!("models.empty.body")
                    } else {
                        t!("models.no_match.body")
                    }
                }))
                .child(when(filtered, move || {
                    view().pt(rem(0.5)).child(
                        button(|| t!("models.clear_filters"))
                            .on_press(move || self.clear_filters()),
                    )
                }))
        }))
    }
}

impl From<RowState<'_>> for Status {
    fn from(state: RowState<'_>) -> Self {
        match state {
            RowState::NotInstalled => Self::NotInstalled,
            RowState::Waiting => Self::Waiting,
            RowState::Downloading => Self::Downloading,
            RowState::Failed(why) => Self::Failed(why.to_owned()),
            RowState::Installed => Self::Installed,
            RowState::Deleting => Self::Deleting,
        }
    }
}

/// Something of the row's model; empty while the cell has none.
pub(super) fn text_of(item: Memo<Option<Row>>, f: impl FnOnce(&Row) -> String) -> String {
    item.with(|row| row.as_ref().map(f).unwrap_or_default())
}
