//! What the rows of the page are made of, those of the list and those of "Used by Vopre".

use std::time::Duration;

use nsh_core::prelude::*;
use vopre_core::library::Row;
use vopre_core::model_query::Size;
use vopre_core::units;
use vopre_protocol::SepMode;

use super::Models;
use super::list::text_of;
use crate::services::work;
use crate::shared::preset_label;
use crate::t;
use crate::ui::{
    Icon, Tone, button, danger_color, full_text_on_hover, icon, icon_button, label, muted, rem,
    row, secondary, secondary_color, skeleton, spinner, success_color, tag, tertiary_color,
    tooltip, view_of_width,
};

/// Column widths in rems.
const COL_SCORE: f32 = 4.0;
const COL_SIZE: f32 = 4.5;
const COL_ACTION: f32 = 10.5;

/// [`vopre_core::library::RowState`], owned.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) enum Status {
    #[default]
    NotInstalled,
    Waiting,
    Downloading,
    /// And why.
    Failed(String),
    Installed,
    Deleting,
}

/// The name, then its tags: what it is built like, and the quality tiers that use it. Those that
/// there is no room for wrap out of sight.
pub(super) fn name(
    name: impl Fn() -> String + 'static,
    arch: impl Fn() -> String + 'static,
    presets: impl Fn() -> Vec<SepMode> + 'static,
) -> View {
    row()
        .h(rem(1.375))
        .flex_wrap()
        .content_start()
        .min_w_0()
        .overflow_hidden()
        .child(full_text_on_hover(name, label).max_w(relative(1.0)))
        .child(tag(Tone::Neutral, arch))
        .child(each(
            presets,
            |preset| preset.as_str(),
            move |preset, _| tag(Tone::Neutral, move || preset_label(preset.get())),
        ))
}

/// A caption of one line, whole on hover.
pub(super) fn cut_off(content: impl Fn() -> String + 'static) -> View {
    full_text_on_hover(content, secondary)
}

/// Why a model couldn't be downloaded.
pub(super) fn problem(why: impl Fn() -> String + 'static) -> View {
    full_text_on_hover(why, |why| secondary(why).text_color(danger_color))
}

/// How good its vocals are. What the number is, the pointer tells.
pub(super) fn score(sdr: impl Fn() -> Option<f64> + 'static) -> View {
    let sdr = computed(sdr);
    view_of_width(COL_SCORE)
        .items_end()
        .tooltip(tooltip(|| t!("models.score_hint")))
        .child(
            amount(move || {
                sdr.get()
                    .map_or_else(|| "—".to_owned(), |sdr| format!("{sdr:.2} dB"))
            })
            .text_color(move || {
                if sdr.get().is_some() {
                    secondary_color()
                } else {
                    tertiary_color()
                }
            }),
        )
}

pub(super) fn size(size: impl Fn() -> Option<Size> + 'static) -> View {
    let size = computed(size);
    let pending = computed(move || matches!(size.get(), None | Some(Size::Pending)));
    view_of_width(COL_SIZE)
        .items_end()
        .child(when(pending, || skeleton(3.0)).otherwise(move || {
            amount(move || match size.get() {
                Some(Size::Known(bytes)) => units::bytes(bytes),
                _ => t!("models.size.unknown"),
            })
        }))
}

fn amount(content: impl Fn() -> String + 'static) -> Text {
    muted(content).tabular_nums().number_of_lines(1_u32)
}

/// The column at the end.
fn end() -> View {
    row()
        .w(rem(COL_ACTION))
        .flex_none()
        .justify_end()
        .gap(rem(0.375))
}

fn state(text: fn() -> String) -> Text {
    secondary(text).number_of_lines(1_u32)
}

impl Models {
    /// How things are with the row's model, and what can be done about it.
    pub(super) fn action(self, item: Memo<Option<Row>>, status: Memo<Status>) -> View {
        let id = move || untracked(|| text_of(item, |r| r.id.clone()));
        // Deleting keeps the button, which shows that it is busy.
        let kind = computed(move || match status.get() {
            Status::Deleting => std::mem::discriminant(&Status::Installed),
            status => std::mem::discriminant(&status),
        });
        let make = move |status: Status| match status {
            Status::NotInstalled => end().child(
                button(|| t!("models.download.button"))
                    .disabled(move || !self.can_enqueue())
                    .on_press(move || self.download(&id())),
            ),
            Status::Failed(_) => end()
                .child(state(|| t!("models.status.failed")).text_color(danger_color))
                .child(
                    button(|| t!("common.retry"))
                        .disabled(move || !self.can_enqueue())
                        .on_press(move || self.download(&id())),
                ),
            Status::Waiting => end().child(state(|| t!("models.status.queued"))).child(
                icon_button(|| Icon::Close, || t!("models.remove_waiting"))
                    .on_press(move || self.remove_waiting(&id())),
            ),
            Status::Downloading => end()
                .child(spinner(1.0).text_color(secondary_color))
                .child(state(|| t!("models.status.downloading"))),
            Status::Installed | Status::Deleting => {
                self.installed_cell(move || text_of(item, |r| r.id.clone()))
            }
        };
        self.keep_focus(kind).child(dynamic(move || {
            kind.get();
            make(status.get_untracked())
        }))
    }

    /// A view whose content is made anew for each `kind`. When a button in it that has the keyboard
    /// focus goes, the view takes it, so that Tab goes on from here and not from the start of the
    /// window. Only then Tab stops at it.
    fn keep_focus<T: PartialEq + 'static>(self, kind: Memo<T>) -> View {
        let (holds, inside, made) = (signal(false), stored(false), stored(false));
        let cell = element_ref();
        cell.on_focus_in(move || {
            inside.replace(true);
        });
        cell.on_focus_out(move || {
            inside.replace(false);
        });
        effect(move || {
            kind.with(|_| ());
            if made.replace(true) && inside.get() {
                // Later: the new content is made in this update, too.
                work::after(self.scope, Duration::ZERO, move || {
                    holds.set(true);
                    cell.focus();
                });
            }
        });
        view()
            .flex_none()
            .element_ref(&cell)
            .focusable(holds)
            .on_blur(move || holds.set(false))
    }

    /// "Installed", and the button that deletes `id`.
    pub(super) fn installed_cell(self, id: impl Fn() -> String + Copy + 'static) -> View {
        let deleting = move || self.read(|l| l.deleting.as_deref() == Some(id().as_str()));
        end()
            .child(icon(Icon::CircleCheck, 1.0).text_color(success_color))
            .child(state(|| t!("models.status.installed")))
            .child(
                icon_button(|| Icon::Trash, || t!("models.delete.confirm"))
                    .loading(deleting)
                    .disabled(move || !self.can_delete())
                    .tooltip(move || {
                        if self.read(|l| l.download.is_some()) {
                            t!("models.delete.after_download")
                        } else {
                            t!("models.delete.confirm")
                        }
                    })
                    .on_press(move || self.confirm_delete(untracked(id))),
            )
    }
}
