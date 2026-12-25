//! "Vocals to MIDI" in the extras: what to transcribe, on the Redo page also whose models do it, and
//! "MIDI details" with de-reverb, harmony and quantize.

use nsh_core::prelude::*;
use vopre_core::job::StartPage;
use vopre_core::settings::{DereverbLevel, MAX_HARMONY_VOICES, MAX_QUANTIZE};
use vopre_protocol::{QuantizeGrid, QuantizeMode, SepStep};

use super::Create;
use super::parts::{SUB, SUB_SUB, below, more_rows, words};
use crate::t;
use crate::ui::{
    Choice, custom_row, expander, label, option_row, rem, row, secondary, segments, slider,
    sub_row, switch, value_text, view_of_width,
};

/// The width of a slider in a row, in rems.
pub(super) const SLIDER: f32 = 12.5;

impl Create {
    pub(super) fn midi_rows(self, page: StartPage) -> View {
        let on = computed(move || self.job.option(|o| o.midi_enabled));
        let any = computed(move || self.job.option(|o| o.any_midi()));
        let master = custom_row(
            words(
                label(|| t!("create.midi.title")),
                when(
                    move || on.get() && !any.get(),
                    || secondary(|| t!("create.midi.nothing")),
                ),
            ),
            switch(on, "", false, move |on| {
                self.job.update_options(|o| {
                    o.midi_enabled = on;
                    if on && !o.run_main_midi && !o.run_backing_midi {
                        o.run_main_midi = true;
                        o.run_backing_midi = true;
                    }
                });
            })
            .accessibility_label(|| Some(t!("create.midi.title").into())),
        );
        view()
            .child(master)
            .child(more_rows(on, move || {
                let redo = matches!(page, StartPage::Redo(_));
                let models = redo.then(|| self.redo_models(page));
                let lead = view().child(self.lead_row()).children(models);
                vec![lead, self.backing_row()]
            }))
            .child(when(any, move || {
                below(expander(|| t!("create.midi.details"), self.show_midi, SUB))
                    .child(when(self.show_midi, move || self.midi_details()))
            }))
    }

    fn lead_row(self) -> View {
        sub_row(
            || t!("create.midi.lead"),
            Some((|| t!("create.midi.lead_caption")).into_reactive()),
            switch(
                move || self.job.option(|o| o.run_main_midi),
                "",
                false,
                move |on| self.job.update_options(|o| o.run_main_midi = on),
            )
            .accessibility_label(|| Some(t!("create.midi.lead").into())),
        )
    }

    /// A redo has no separation to choose the models at, so those for the MIDI of the lead vocal
    /// are here. A new song has them in the preset's box.
    fn redo_models(self, page: StartPage) -> View {
        let on = computed(move || self.transcribes(page));
        let level = move || on.get();
        let custom = move || on.get() && self.job.option(|o| o.is_manual());
        let sub = |row: View| row.pl(rem(SUB_SUB));
        view()
            .child(more_rows(level, move || vec![sub(self.level_choice_row())]))
            .child(more_rows(custom, move || {
                vec![
                    sub(self.step_row(SepStep::Dereverb)),
                    sub(self.transcription_row()),
                ]
            }))
    }

    fn backing_row(self) -> View {
        sub_row(
            || t!("create.midi.backing"),
            Some((|| t!("create.midi.backing_caption")).into_reactive()),
            switch(
                move || self.job.option(|o| o.run_backing_midi),
                "",
                false,
                move |on| self.job.update_options(|o| o.run_backing_midi = on),
            )
            .accessibility_label(|| Some(t!("create.midi.backing").into())),
        )
    }

    fn midi_details(self) -> View {
        // By hand, de-reverb is one of the models.
        let dereverb = move || {
            self.job
                .option(|o| !o.is_manual() && o.effective_main_midi())
        };
        let harmony = move || self.job.option(|o| o.effective_backing_midi());
        view()
            .child(more_rows(dereverb, move || vec![self.dereverb_row()]))
            .child(more_rows(harmony, move || vec![self.harmony_rows()]))
            .child(below(self.strength_row()))
            .child(below(self.method_row()))
            .child(below(self.grid_row()))
    }

    fn dereverb_row(self) -> View {
        option_row(
            || t!("job.dereverb.title"),
            Some((|| t!("create.midi.dereverb_caption")).into_reactive()),
            segments(
                || t!("job.dereverb.title"),
                move || self.job.option(|o| o.dereverb_level),
                DereverbLevel::ALL.map(|level| {
                    Choice::new(level, move || match level {
                        DereverbLevel::Off => t!("job.dereverb.off"),
                        DereverbLevel::Balanced => t!("job.dereverb.balanced"),
                        DereverbLevel::Heavy => t!("job.dereverb.heavy"),
                    })
                    .tooltip(move || match level {
                        DereverbLevel::Off => t!("job.sep.dereverb_off_hint"),
                        DereverbLevel::Balanced => t!("job.dereverb.balanced_hint"),
                        DereverbLevel::Heavy => t!("job.dereverb.heavy_hint"),
                    })
                }),
                false,
                move |level| self.job.update_options(|o| o.dereverb_level = level),
            ),
        )
        .pl(rem(SUB_SUB))
    }

    fn harmony_rows(self) -> View {
        let auto = computed(move || self.job.option(|o| o.auto_harmony));
        let voices = move || self.job.option(|o| o.harmony_voices);
        view()
            .child(
                option_row(
                    || t!("job.harmony.auto"),
                    None,
                    switch(auto, "", false, move |on| {
                        self.job.update_options(|o| o.auto_harmony = on);
                    })
                    .accessibility_label(|| Some(t!("job.harmony.auto").into())),
                )
                .pl(rem(SUB_SUB)),
            )
            .child(more_rows(
                move || !auto.get(),
                move || {
                    let slider = slider(
                        || t!("job.harmony.voices"),
                        move || f64::from(voices()),
                        (0.0, f64::from(MAX_HARMONY_VOICES), 1.0),
                        false,
                        move |v| {
                            self.job
                                .update_options(|o| o.harmony_voices = v.round().max(0.0) as u32);
                        },
                    );
                    let value = value_text(move || voices().to_string());
                    let row = option_row(
                        || t!("job.harmony.voices"),
                        None,
                        with_value(slider, value, 2.0),
                    );
                    vec![row.pl(rem(SUB_SUB))]
                },
            ))
    }

    fn quantizes(self) -> bool {
        self.job.option(|o| o.quantize > 0.0)
    }

    fn strength_row(self) -> View {
        let strength = move || self.job.option(|o| o.quantize);
        let slider = slider(
            || t!("job.quantize.label"),
            strength,
            (0.0, MAX_QUANTIZE, 0.1),
            false,
            move |v| {
                self.job
                    .update_options(|o| o.quantize = (v * 10.0).round() / 10.0);
            },
        );
        let value = value_text(move || {
            if self.quantizes() {
                format!("{:.1}", strength())
            } else {
                t!("job.quantize.off")
            }
        });
        option_row(
            || t!("job.quantize.label"),
            Some((|| t!("create.midi.quantize_caption")).into_reactive()),
            with_value(slider, value, 2.0),
        )
        .pl(rem(SUB_SUB))
    }

    fn method_row(self) -> View {
        let mode = move || self.job.option(|o| o.quantize_mode);
        let caption = move || match mode() {
            QuantizeMode::Smart => t!("job.quantize.smart_hint"),
            QuantizeMode::Soft => t!("job.quantize.soft_hint"),
        };
        option_row(
            || t!("job.quantize.mode"),
            Some(caption.into_reactive()),
            segments(
                || t!("job.quantize.mode"),
                mode,
                QuantizeMode::ALL.map(|mode| {
                    Choice::new(mode, move || match mode {
                        QuantizeMode::Smart => t!("job.quantize.smart"),
                        QuantizeMode::Soft => t!("job.quantize.soft"),
                    })
                }),
                move || !self.quantizes(),
                move |mode| self.job.update_options(|o| o.quantize_mode = mode),
            ),
        )
        .pl(rem(SUB_SUB))
    }

    fn grid_row(self) -> View {
        option_row(
            || t!("job.quantize.grid"),
            None,
            segments(
                || t!("job.quantize.grid"),
                move || self.job.option(|o| o.quantize_grid),
                QuantizeGrid::ALL
                    .map(|grid| Choice::new(grid, format!("1/{}", grid.per_beat() * 4))),
                move || !self.quantizes(),
                move |grid| self.job.update_options(|o| o.quantize_grid = grid),
            ),
        )
        .pl(rem(SUB_SUB))
    }
}

/// A slider at the end of a row, with its value in `width` rems.
pub(super) fn with_value(slider: impl IntoElement, value: Text, width: f32) -> View {
    row()
        .gap(rem(0.75))
        .child(view_of_width(SLIDER).child(slider))
        .child(view_of_width(width).items_end().child(value))
}
