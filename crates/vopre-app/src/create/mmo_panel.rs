//! What only a backing track (Music Minus One) has: the level of the backing vocals and the format
//! of the file.

use nsh_core::prelude::*;
use vopre_core::settings::{MAX_MMO_GAIN_DB, MIN_MMO_GAIN_DB};
use vopre_protocol::MmoFormat;

use super::Create;
use super::midi_panel::with_value;
use crate::t;
use crate::ui::{Choice, option_row, segments, slider, value_text};

impl Create {
    pub(super) fn level_row(self) -> View {
        let gain = move || self.job.option(|o| o.mmo_backing_gain_db);
        let slider = slider(
            || t!("job.mmo.gain_label"),
            gain,
            (MIN_MMO_GAIN_DB, MAX_MMO_GAIN_DB, 0.5),
            false,
            move |v| {
                self.job
                    .update_options(|o| o.mmo_backing_gain_db = (v * 2.0).round() / 2.0);
            },
        );
        let value = value_text(move || {
            if gain().abs() < 0.05 {
                "0 dB".to_owned()
            } else {
                format!("{:+.1} dB", gain())
            }
        });
        option_row(
            || t!("job.mmo.gain_label"),
            Some((|| t!("create.mix.level_caption")).into_reactive()),
            with_value(slider, value, 3.5),
        )
    }

    pub(super) fn format_row(self) -> View {
        option_row(
            || t!("create.file.format"),
            None,
            segments(
                || t!("create.file.format"),
                move || self.job.option(|o| o.mmo_format),
                MmoFormat::ALL.map(|format| {
                    Choice::new(format, move || match format {
                        MmoFormat::Wav => t!("job.mmo.fmt_wav"),
                        MmoFormat::Flac => t!("job.mmo.fmt_flac"),
                        MmoFormat::Mp3 => t!("job.mmo.fmt_mp3"),
                    })
                }),
                false,
                move |format| self.job.update_options(|o| o.mmo_format = format),
            ),
        )
    }
}
