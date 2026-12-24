//! Dropping an audio file anywhere in the window picks it as the source, also during a job.

use std::path::PathBuf;

use nsh_core::PointerEvents;
use nsh_core::prelude::*;
use vopre_core::job::local_paths;

use super::{Create, Field};
use crate::ui::accent;

impl Create {
    /// Make `root`, the whole window, take dropped files, with a frame while they are over it.
    /// `show_form` runs before one is picked: a page without the form may be open.
    /// nsh doesn't look past an open dialog for a place to drop, so none gets here from there.
    pub(crate) fn accept_files(self, root: View, show_form: impl Fn() + 'static) -> View {
        // Belongs to the view: if that goes during a drag, nobody hears the drag leave.
        let over = signal(false);
        root.on_file_drag_enter(move |event: &FileDragEvent| {
            // Not for a link, nor for files in a network folder (`\\server\..`): nsh accepts the
            // drag but names no files, and doesn't report the drop.
            over.set(!local_paths(&event.uris).is_empty());
        })
        .on_file_drag_leave(move || over.set(false))
        .on_file_drop(move |event: &FileDropEvent| {
            over.set(false);
            let paths = local_paths(&event.uris);
            if !paths.is_empty() {
                show_form();
                self.pick_dropped(paths);
            }
        })
        .child(when(over, || {
            view()
                .absolute()
                .inset_0()
                .pointer_events(PointerEvents::None)
                .border_2()
                .border_color(accent)
        }))
    }

    fn pick_dropped(self, paths: Vec<PathBuf>) {
        let mut dropped = None;
        self.job.change(|model| {
            dropped = model.pick_dropped(paths);
            dropped.is_some()
        });
        if let Some(result) = dropped {
            let error = result.err().map(|error| (Field::Song, error));
            self.source_error.set(error);
        }
    }
}
