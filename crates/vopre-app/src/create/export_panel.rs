//! "Files": the project files and the score that are written besides the stems, and where to.

use nsh_core::prelude::*;

use super::Create;
use super::parts::words;
use crate::t;
use crate::ui::{
    button, col, custom_row, group, label, name_with_path, option_row, rem, row, secondary, switch,
};

impl Create {
    /// Project files also work without MIDI (just the three stems). A redo saves to its song.
    pub(super) fn files_group(self, choose_folder: bool) -> View {
        let rows = self
            .export_rows()
            .into_iter()
            .chain(choose_folder.then(|| self.save_to_row()));
        col().child(group(|| t!("create.files.title"), rows)).child(
            view()
                .px(rem(1.0))
                .child(secondary(|| t!("create.files.note"))),
        )
    }

    fn export_rows(self) -> [View; 3] {
        // The score is written from the main-vocal MIDI.
        let has_score = computed(move || self.job.option(|o| o.effective_main_midi()));
        [
            option_row(
                || t!("job.export.dawproject"),
                Some((|| t!("job.export.dawproject_hosts")).into_reactive()),
                switch(
                    move || self.job.option(|o| o.dawproject),
                    "",
                    false,
                    move |on| self.job.update_options(|o| o.dawproject = on),
                )
                .accessibility_label(|| Some(t!("job.export.dawproject").into())),
            ),
            option_row(
                || t!("job.export.rpp"),
                None,
                switch(
                    move || self.job.option(|o| o.rpp),
                    "",
                    false,
                    move |on| self.job.update_options(|o| o.rpp = on),
                )
                .accessibility_label(|| Some(t!("job.export.rpp").into())),
            ),
            option_row(
                || t!("job.export.musicxml"),
                Some((|| t!("create.files.score_caption")).into_reactive()),
                switch(
                    move || has_score.get() && self.job.option(|o| o.musicxml),
                    "",
                    move || !has_score.get(),
                    move |on| self.job.update_options(|o| o.musicxml = on),
                )
                .accessibility_label(|| Some(t!("job.export.musicxml").into())),
            ),
        ]
    }

    /// The default folder, or another one until the app closes.
    pub(super) fn save_to_row(self) -> View {
        let once = computed(move || self.job.read(|model| model.output_dir_override.is_some()));
        let dir = computed(move || {
            let dir = self.job.read(|model| model.effective_output_dir());
            dir.unwrap_or_else(|| self.job.engine().info.paths.songs.clone())
                .display()
                .to_string()
        });
        let shown = move || {
            if once.get() {
                t!("job.output_dir.current_once", path = dir.get())
            } else {
                t!("job.output_dir.current_default", path = dir.get())
            }
        };
        custom_row(
            words(
                label(|| t!("create.files.save_to")),
                row().child(name_with_path(shown, move || dir.get(), secondary)),
            ),
            row()
                .child(when(once, move || {
                    button(|| t!("job.output_dir.clear_once"))
                        .ghost()
                        .on_press(move || {
                            self.set_output_dir_once(None);
                            // The button goes and would take the focus with it.
                            self.focus();
                        })
                }))
                .child(
                    button(|| t!("create.song.change")).on_press(move || self.choose_output_dir()),
                ),
        )
    }
}
