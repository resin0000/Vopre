//! The boxes above Start: extra export formats, and where the output goes.

use nsh_core::prelude::*;

use super::Screen;
use super::parts::{name_with_path, small_title};
use crate::t;
use crate::ui::{Icon, Tone, button, card, checkbox, col, row, secondary, tag, with_hint};

impl Screen {
    pub(super) fn export_box(self) -> View {
        // The score is written from the main-vocal MIDI.
        let has_score = computed(move || self.option(|o| o.effective_main_midi()));
        card()
            .gap(px(6.0))
            .child(
                row()
                    .child(with_hint(small_title(|| t!("job.export.title")), || {
                        t!("job.export.hint")
                    }))
                    .child(view().flex_1())
                    .child(tag(Tone::Neutral, || t!("job.export.optional_tag"))),
            )
            .child(with_hint(
                checkbox(
                    move || self.option(|o| o.dawproject),
                    || t!("job.export.dawproject"),
                    self.busy,
                    move |on| self.update_options(|o| o.dawproject = on),
                ),
                || t!("job.export.dawproject_hosts"),
            ))
            .child(row().child(checkbox(
                move || self.option(|o| o.rpp),
                || t!("job.export.rpp"),
                self.busy,
                move |on| self.update_options(|o| o.rpp = on),
            )))
            .child(row().child(checkbox(
                move || has_score.get() && self.option(|o| o.musicxml),
                || t!("job.export.musicxml"),
                move || self.busy.get() || !has_score.get(),
                move |on| self.update_options(|o| o.musicxml = on),
            )))
    }

    pub(super) fn output_box(self) -> View {
        let once = computed(move || self.read(|model| model.output_dir_override.is_some()));
        let dir = computed(move || {
            let dir = self.read(|model| model.effective_output_dir());
            dir.unwrap_or_else(|| self.engine().info.paths.songs.clone())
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
        card().py_2().child(
            row()
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.0))
                        .child(small_title(|| t!("job.output_dir.title")))
                        .child(row().child(name_with_path(shown, move || dir.get(), secondary))),
                )
                .child(when(once, move || {
                    button(|| t!("job.output_dir.clear_once"))
                        .ghost()
                        .xsmall()
                        .disabled(self.busy)
                        .on_press(move || self.set_output_dir_once(None))
                }))
                .child(
                    button(|| t!("job.output_dir.choose_once"))
                        .xsmall()
                        .icon(Icon::FolderOpen)
                        .disabled(self.busy)
                        .on_press(move || self.choose_output_dir()),
                ),
        )
    }
}
