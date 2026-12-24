//! The card of a backing track (Music Minus One): what the file holds, the backing level and the
//! format. The main vocal and MIDI are never saved.

use nsh_core::prelude::*;
use vopre_core::settings::{MAX_MMO_GAIN_DB, MIN_MMO_GAIN_DB};
use vopre_protocol::MmoFormat;

use super::Create;
use crate::t;
use crate::ui::{
    Choice, MONO, card, card_title, col, danger_color, muted, secondary, segments, slider,
    slider_row, small_title, with_hint,
};

impl Create {
    pub(super) fn mmo_panel(self) -> View {
        let gain = move || self.job.option(|o| o.mmo_backing_gain_db);
        let fact = |name: fn() -> String, value: Text| {
            col().gap(px(2.0)).child(secondary(name)).child(value)
        };
        card()
            .child(card_title(|| t!("job.mmo.rules_title")))
            .child(fact(
                || t!("job.mmo.keep_label"),
                small_title(|| t!("job.mmo.keep_value")),
            ))
            .child(fact(
                || t!("job.mmo.discard_label"),
                small_title(|| t!("job.mmo.discard_value")).text_color(danger_color),
            ))
            .child(slider_row(
                with_hint(text(|| t!("job.mmo.gain_label")).text_xs(), || {
                    t!("job.mmo.gain_hint")
                }),
                slider(
                    || t!("job.mmo.gain_label"),
                    gain,
                    (MIN_MMO_GAIN_DB, MAX_MMO_GAIN_DB, 0.5),
                    self.job.busy,
                    move |v| {
                        self.job
                            .update_options(|o| o.mmo_backing_gain_db = (v * 2.0).round() / 2.0);
                    },
                ),
                3.75,
                muted(move || {
                    if gain().abs() < 0.05 {
                        "0 dB".to_owned()
                    } else {
                        format!("{:+.1} dB", gain())
                    }
                })
                .font_family(MONO),
            ))
            .child(
                col()
                    .gap_1()
                    .child(secondary(|| t!("job.mmo.format_label")))
                    .child(segments(
                        || t!("job.mmo.format_label"),
                        move || self.job.option(|o| o.mmo_format),
                        MmoFormat::ALL.map(|format| {
                            Choice::new(format, move || match format {
                                MmoFormat::Wav => t!("job.mmo.fmt_wav"),
                                MmoFormat::Flac => t!("job.mmo.fmt_flac"),
                                MmoFormat::Mp3 => t!("job.mmo.fmt_mp3"),
                            })
                        }),
                        self.job.busy,
                        move |format| self.job.update_options(|o| o.mmo_format = format),
                    )),
            )
    }
}
