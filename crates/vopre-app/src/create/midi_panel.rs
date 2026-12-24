//! The "Vocal to MIDI" card (what to transcribe, and a part that opens with de-reverb, harmony
//! and quantize) and the BPM card, which project files without MIDI use too.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::settings::{DereverbLevel, MAX_BPM, MAX_HARMONY_VOICES, MAX_QUANTIZE};
use vopre_protocol::{QuantizeGrid, QuantizeMode};

use super::Create;
use crate::t;
use crate::ui::{
    Choice, card, checkbox, col, collapsible, disclosure_button, label, muted, number_input, rem,
    row, ruled, secondary, segments, slider, slider_row, small_title, switch, value_text,
    with_hint,
};

impl Create {
    pub(super) fn midi_card(self) -> View {
        let off = move || self.job.busy.get() || !self.job.option(|o| o.midi_enabled);
        card()
            .child(
                row()
                    .child(checkbox(
                        move || self.job.option(|o| o.midi_enabled),
                        || t!("job.midi.master"),
                        self.job.busy,
                        move |on| {
                            self.job.update_options(|o| {
                                o.midi_enabled = on;
                                if on && !o.run_main_midi && !o.run_backing_midi {
                                    o.run_main_midi = true;
                                    o.run_backing_midi = true;
                                }
                            });
                        },
                    ))
                    .child(view().flex_1())
                    .child(disclosure_button(self.show_midi, || {
                        t!("job.midi.drawer_tooltip")
                    })),
            )
            .child(
                col()
                    .ml_2()
                    .pl_3()
                    .border_l_1()
                    .border_color(|| theme().border)
                    .child(with_hint(
                        checkbox(
                            move || self.job.option(|o| o.run_main_midi),
                            || t!("job.midi.main_sub"),
                            off,
                            move |on| self.job.update_options(|o| o.run_main_midi = on),
                        ),
                        || t!("job.midi.main_sub_hint"),
                    ))
                    .child(row().child(checkbox(
                        move || self.job.option(|o| o.run_backing_midi),
                        || t!("job.midi.backing_sub"),
                        off,
                        move |on| self.job.update_options(|o| o.run_backing_midi = on),
                    ))),
            )
            .child(collapsible(self.show_midi, move || self.midi_details()))
    }

    fn midi_details(self) -> View {
        // By hand, de-reverb is one of the steps.
        let dereverb = computed(move || {
            self.job
                .option(|o| !o.is_manual() && o.effective_main_midi())
        });
        let harmony = computed(move || self.job.option(|o| o.effective_backing_midi()));
        let any = computed(move || self.job.option(|o| o.any_midi()));
        ruled(view().gap_3())
            // Quantize always follows these two.
            .child(when(dereverb, move || underlined(self.dereverb_level())))
            .child(when(harmony, move || underlined(self.harmony())))
            .child(
                when(any, move || self.quantize())
                    .otherwise(|| muted(|| t!("job.midi.disabled_hint"))),
            )
    }

    fn dereverb_level(self) -> View {
        col()
            .gap(px(6.0))
            .child(
                row()
                    .gap_1()
                    .child(small_title(|| t!("job.dereverb.title")))
                    .child(secondary(|| t!("job.dereverb.only_midi"))),
            )
            .child(segments(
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
                self.job.busy,
                move |level| self.job.update_options(|o| o.dereverb_level = level),
            ))
    }

    fn harmony(self) -> View {
        let auto = computed(move || self.job.option(|o| o.auto_harmony));
        col()
            .child(row().child(switch(
                auto,
                || t!("job.harmony.auto"),
                self.job.busy,
                move |on| self.job.update_options(|o| o.auto_harmony = on),
            )))
            .child(slider_row(
                label(|| t!("job.harmony.voices")),
                slider(
                    || t!("job.harmony.voices"),
                    move || self.job.option(|o| f64::from(o.harmony_voices)),
                    (0.0, f64::from(MAX_HARMONY_VOICES), 1.0),
                    move || self.job.busy.get() || auto.get(),
                    move |v| {
                        self.job
                            .update_options(|o| o.harmony_voices = v.round().max(0.0) as u32)
                    },
                ),
                3.5,
                value_text(move || {
                    if auto.get() {
                        t!("job.harmony.auto_value")
                    } else {
                        self.job.option(|o| o.harmony_voices.to_string())
                    }
                }),
            ))
    }

    fn quantize(self) -> View {
        let strength = move || self.job.option(|o| o.quantize);
        let off = computed(move || self.job.busy.get() || strength() <= 0.0);
        // The choices are off while quantizing is, so each is described next to the strength.
        let hint = || {
            format!(
                "{}\n\n{}: {}\n{}: {}",
                t!("job.quantize.default_hint"),
                t!("job.quantize.smart"),
                t!("job.quantize.smart_hint"),
                t!("job.quantize.soft"),
                t!("job.quantize.soft_hint"),
            )
        };
        let choice = |name: fn() -> String| {
            row()
                .gap_3()
                .child(view().w(rem(4.5)).flex_none().child(label(name)))
        };
        col()
            .gap_3()
            .child(slider_row(
                with_hint(label(|| t!("job.quantize.label")), hint),
                slider(
                    || t!("job.quantize.label"),
                    strength,
                    (0.0, MAX_QUANTIZE, 0.1),
                    self.job.busy,
                    move |v| {
                        self.job
                            .update_options(|o| o.quantize = (v * 10.0).round() / 10.0)
                    },
                ),
                3.5,
                value_text(move || {
                    if strength() <= 0.0 {
                        t!("job.quantize.off")
                    } else {
                        format!("{:.1}", strength())
                    }
                }),
            ))
            .child(
                choice(|| t!("job.quantize.mode")).child(view().flex_1().min_w_0().child(
                    segments(
                        || t!("job.quantize.mode"),
                        move || self.job.option(|o| o.quantize_mode),
                        QuantizeMode::ALL.map(|mode| {
                            Choice::new(mode, move || match mode {
                                QuantizeMode::Smart => t!("job.quantize.smart"),
                                QuantizeMode::Soft => t!("job.quantize.soft"),
                            })
                        }),
                        off,
                        move |mode| self.job.update_options(|o| o.quantize_mode = mode),
                    ),
                )),
            )
            .child(
                choice(|| t!("job.quantize.grid")).child(
                    view().flex_1().min_w_0().child(segments(
                        || t!("job.quantize.grid"),
                        move || self.job.option(|o| o.quantize_grid),
                        QuantizeGrid::ALL
                            .map(|grid| Choice::new(grid, format!("1/{}", grid.per_beat() * 4))),
                        off,
                        move |grid| self.job.update_options(|o| o.quantize_grid = grid),
                    )),
                ),
            )
    }

    pub(super) fn bpm_card(self) -> View {
        card().child(
            row()
                .child(with_hint(label(|| t!("job.bpm.label")), || {
                    t!("job.bpm.tooltip")
                }))
                .child(number_input(
                    || t!("job.bpm.label"),
                    self.bpm,
                    (0.0, MAX_BPM, 1.0),
                    self.job.busy,
                    move |bpm| {
                        self.bpm.set(bpm);
                        self.job
                            .update_options(|o| o.bpm = bpm.unwrap_or(0.0).clamp(0.0, MAX_BPM));
                    },
                ))
                .child(secondary(|| t!("job.bpm.hint")).flex_1()),
        )
    }
}

fn underlined(part: View) -> View {
    part.pb_3().border_b_1().border_color(|| theme().border)
}
