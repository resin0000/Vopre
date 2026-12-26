//! Dropping an audio file anywhere in the window picks it as the song, also during a job; on the
//! rows of the official instrumental it is that.

use std::path::PathBuf;

use nsh_core::PointerEvents;
use nsh_core::prelude::*;
use vopre_core::job::{JobModel, local_paths};

use super::{Create, Field};
use crate::ui::{accent, card_radius};

impl Create {
    /// Make `root`, the whole window, take dropped files, with a frame while they are over it.
    /// `show_form` runs before one is picked: a page without the form may be open.
    /// nsh doesn't look past an open dialog for a place to drop, so none gets here from there.
    pub(crate) fn accept_files(self, root: View, show_form: impl Fn() + 'static) -> View {
        self.accept(root, Field::Song, show_form)
            .child(when(self.is_over(Field::Song), || {
                over_all().border_2().border_color(accent)
            }))
    }

    /// Make `rows` take files for the official instrumental, tinted while they are over them.
    pub(super) fn accept_instrumental(self, rows: View) -> View {
        self.accept(rows, Field::Instrumental, || {}).child(when(
            self.is_over(Field::Instrumental),
            || {
                over_all()
                    .rounded(card_radius())
                    .border_1()
                    .border_color(accent)
                    .bg(|| accent().opacity(0.10))
            },
        ))
    }

    /// Files that `field` would take are over the window.
    pub(super) fn is_over(self, field: Field) -> Memo<bool> {
        computed(move || self.dragged.get() == Some(field))
    }

    /// Between a view that takes files and one inside it, nsh tells the one that the drag left and
    /// the other that it entered, so only one of them has it.
    fn accept(self, target: View, field: Field, before_pick: impl Fn() + 'static) -> View {
        // If the view goes during a drag, nobody hears the drag leave.
        cleanup(move || self.drag_left(field));
        target
            .on_file_drag_enter(move |event: &FileDragEvent| {
                // Not for a link, nor for files in a network folder (`\\server\..`): nsh accepts the
                // drag but names no files, and doesn't report the drop.
                let files = !local_paths(&event.uris).is_empty();
                self.dragged.set(files.then_some(field));
            })
            .on_file_drag_leave(move || self.drag_left(field))
            .on_file_drop(move |event: &FileDropEvent| {
                self.drag_left(field);
                let paths = local_paths(&event.uris);
                if !paths.is_empty() {
                    before_pick();
                    self.pick_dropped(field, paths);
                }
            })
    }

    /// Another view may have the drag already. The form may be gone when this runs as a cleanup.
    fn drag_left(self, field: Field) {
        if untracked(|| self.dragged.try_get()) == Some(Some(field)) {
            self.dragged.try_set(None);
        }
    }

    fn pick_dropped(self, field: Field, paths: Vec<PathBuf>) {
        self.take_file(field, |model| match field {
            Field::Song => JobModel::pick_dropped(model, paths),
            Field::Instrumental => JobModel::pick_inst_dropped(model, paths),
        });
    }
}

/// Lies over all of a view and lets the pointer through.
fn over_all() -> View {
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::None)
}
