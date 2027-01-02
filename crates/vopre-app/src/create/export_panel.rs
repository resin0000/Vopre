//! "Files": the project files and the score that are written besides the stems, and where to.

use nsh_base::SwitchElement;
use nsh_core::prelude::*;

use super::Create;
use super::parts::words;
use crate::t;
use crate::ui::{
    Tone, button, custom_row, group, label, name_with_path, rem, row, secondary, switch, tag,
};

/// A kind of file that can be written: its name with the extension in a tag, and its switch.
fn file_row(
    name: fn() -> String,
    extension: &'static str,
    caption: Option<fn() -> String>,
    control: SwitchElement,
) -> View {
    let title = row()
        .flex_wrap()
        .child(label(name).flex_shrink(1.0))
        .child(tag(Tone::Neutral, extension));
    custom_row(
        view()
            .gap(rem(0.125))
            .child(title)
            .children(caption.map(secondary)),
        control.accessibility_label(move || Some(format!("{} {extension}", name()).into())),
    )
}

impl Create {
    /// Project files also work without MIDI (just the three stems). A redo saves to its song.
    pub(super) fn files_group(self, choose_folder: bool) -> View {
        let rows = self
            .export_rows()
            .into_iter()
            .chain(choose_folder.then(|| self.save_to_row()));
        group(|| t!("create.files.title"), rows)
    }

    fn export_rows(self) -> [View; 3] {
        // The score is written from the main-vocal MIDI.
        let has_score = computed(move || self.job.option(|o| o.effective_main_midi()));
        [
            file_row(
                || t!("job.export.dawproject"),
                ".dawproject",
                Some(|| t!("job.export.dawproject_hosts")),
                switch(
                    move || self.job.option(|o| o.dawproject),
                    "",
                    false,
                    move |on| self.job.update_options(|o| o.dawproject = on),
                ),
            ),
            file_row(
                || t!("job.export.rpp"),
                ".rpp",
                None,
                switch(
                    move || self.job.option(|o| o.rpp),
                    "",
                    false,
                    move |on| self.job.update_options(|o| o.rpp = on),
                ),
            ),
            file_row(
                || t!("job.export.musicxml"),
                ".musicxml",
                Some(|| t!("create.files.score_caption")),
                switch(
                    move || has_score.get() && self.job.option(|o| o.musicxml),
                    "",
                    move || !has_score.get(),
                    move |on| self.job.update_options(|o| o.musicxml = on),
                ),
            ),
        ]
    }

    /// The default folder, or another one until the app closes.
    pub(super) fn save_to_row(self) -> View {
        let once = computed(move || {
            self.job
                .read(|model| model.output_dir_override().is_some())
        });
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
