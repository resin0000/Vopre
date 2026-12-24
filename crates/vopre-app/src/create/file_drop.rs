//! Dropping an audio file anywhere in the window picks it as the source.

use std::path::PathBuf;

use nsh_base::theme;
use nsh_core::PointerEvents;
use nsh_core::prelude::*;
use vopre_core::job::{JobModel, local_paths};

use super::Create;

impl Create {
    /// Make `root`, the whole window, take dropped files, with a frame while they are over it.
    /// `show_form` runs before one is picked: a page without the form may be open.
    /// nsh doesn't look past an open dialog for a place to drop, so none gets here from there.
    pub(crate) fn accept_files(self, root: View, show_form: impl Fn() + 'static) -> View {
        // Belongs to the view: if that goes during a drag, nobody hears the drag leave.
        let over = signal(false);
        let framed = computed(move || over.get() && self.job.read_run(JobModel::takes_files));
        root.on_file_drag_enter(move |event: &FileDragEvent| {
            // Not for a link, nor for files in a network folder (`\\server\..`): nsh accepts the
            // drag but names no files, and doesn't report the drop.
            over.set(!local_paths(&event.uris).is_empty());
        })
        .on_file_drag_leave(move || over.set(false))
        .on_file_drop(move |event: &FileDropEvent| {
            over.set(false);
            let paths = local_paths(&event.uris);
            if !paths.is_empty() && self.job.model.with(|model| model.takes_files()) {
                show_form();
                self.drop_files(paths);
            }
        })
        .child(when(framed, || {
            view()
                .absolute()
                .inset_0()
                .pointer_events(PointerEvents::None)
                .border_2()
                .border_color(|| theme().primary)
        }))
    }

    fn drop_files(self, paths: Vec<PathBuf>) {
        let mut dropped = None;
        self.job.change(|model| {
            dropped = model.drop_files(paths);
            dropped.is_some()
        });
        if let Some(result) = dropped {
            // The source is a file now, which hides a saved song.
            self.job.on_run_changed();
            self.source_error.set(result.err());
        }
    }
}
