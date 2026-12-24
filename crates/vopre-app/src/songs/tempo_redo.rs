//! "The tempo came out half (or double)": the buttons on the page of the open song, and the
//! question before the job that redoes it at the other tempo.

use nsh_core::prelude::*;
use vopre_core::job::{
    OpenSong, SavedSong, StartBlocker, TempoButton, TempoFactor, TempoOff, format_bpm,
};
use vopre_core::settings::{MAX_BPM, MIN_BPM};
use vopre_core::units;

use super::Songs;
use crate::job::texts;
use crate::t;
use crate::ui::{
    Confirm, Face, button_face, confirm_while, control_radius, divider_color, focus_ring, label,
    option_row, rem, row, secondary_color, tertiary_color, text_color, tooltip,
};

/// The name the engine gives a song's video.
const VIDEO_FILE: &str = "00_Video.mp4";

impl Songs {
    /// Half and double the tempo of the open song. The caption says why one is off.
    pub(super) fn tempo_row(self, song: SavedSong) -> View {
        let known = song.tempo_buttons(None);
        let buttons = computed(move || song.tempo_buttons(self.tempo_blocker()));
        let caption = move || match buttons.get().why_off {
            // The page says that for all of its ways to change the song.
            None | Some(TempoOff::Blocked(StartBlocker::StemsGone)) => {
                t!("songs.tempo_wrong.caption")
            }
            Some(TempoOff::Blocked(blocker)) => texts::start_blocker(blocker),
            Some(TempoOff::NoMidi) => t!("songs.tempo_wrong.no_midi"),
            Some(TempoOff::NoTempo) => t!("songs.tempo_wrong.no_tempo"),
            Some(TempoOff::TooFast) => t!("songs.tempo_wrong.too_fast", max = MAX_BPM),
            Some(TempoOff::TooSlow) => t!("songs.tempo_wrong.too_slow", min = MIN_BPM),
        };
        let half_off = computed(move || !buttons.get().half.on);
        let double_off = computed(move || !buttons.get().double.on);
        option_row(
            || t!("songs.tempo_wrong.title"),
            Some(caption.into_reactive()),
            row()
                .child(self.tempo_button(known.half, half_off))
                .child(self.tempo_button(known.double, double_off)),
        )
    }

    /// What it does and, if that is known, what it gives: "÷2 | 48 BPM".
    fn tempo_button(self, button: TempoButton, off: Memo<bool>) -> impl IntoElement {
        let factor = match button.factor {
            TempoFactor::Double => "×2",
            TempoFactor::Half => "÷2",
        };
        let result = button.bpm.map(|bpm| format!("{} BPM", format_bpm(bpm)));
        let name = match &result {
            Some(result) => format!("{factor}, {result}"),
            None => factor.to_owned(),
        };
        let ink = move |on: fn() -> AdaptiveColor| {
            move || if off.get() { tertiary_color() } else { on() }
        };
        let face = nsh_base::button()
            .on_press(move || {
                if let Some(bpm) = button.bpm {
                    self.ask_tempo_redo(bpm);
                }
            })
            .disabled(off)
            .accessibility_label(move || Some(name.clone().into()))
            .flex_none()
            .flex_row()
            .items_center()
            .gap(rem(0.5))
            .h(rem(2.0))
            .px(rem(0.75))
            .rounded(control_radius())
            .focus_visible(focus_ring)
            .tooltip(tooltip(|| t!("job.tempo_redo.hint")));
        let face = button_face(face, || Face::Neutral, move || off.get())
            .child(label(factor).text_color(ink(secondary_color)));
        match result {
            Some(result) => face
                .child(view().w(px(1.0)).h(rem(0.875)).bg(divider_color))
                .child(label(result).text_color(ink(text_color))),
            None => face,
        }
    }

    /// Why the open song can't be redone at another tempo now. Tracked.
    pub(super) fn tempo_blocker(self) -> Option<StartBlocker> {
        let engine = self.job.engine();
        let library_busy = self.job.activity.is_library_busy();
        // Both the options and the run count.
        self.job
            .read_all(|model| model.open_tempo_blocker(&engine.catalog, library_busy))
    }

    fn ask_tempo_redo(self, bpm: f64) {
        let Some(song) = self.job.model.with(|model| model.open_song().cloned()) else {
            return;
        };
        self.job.refresh_models();
        // Looked up here, as the question is read many times.
        let has_video = song.dir.join(VIDEO_FILE).exists();
        let question = move || self.tempo_question(&song, bpm, has_video);
        confirm_while(self.job.scope, question, move || {
            let engine = self.job.engine();
            let params = self
                .job
                .model
                .with(|model| model.open_tempo_params(&engine.catalog, bpm));
            if let Some(params) = params {
                self.start_redo(params);
            }
        });
    }

    /// `None` once the song can't be redone or another is open. Tracked.
    fn tempo_question(self, song: &OpenSong, bpm: f64, has_video: bool) -> Option<Confirm> {
        if self.tempo_blocker().is_some() {
            return None;
        }
        let engine = self.job.engine();
        let missing = self.job.read_all(|model| {
            model.open_song().filter(|open| *open == song)?;
            let params = model.open_tempo_params(&engine.catalog, bpm)?;
            Some(model.missing_for(&engine.catalog, &params))
        })?;
        let mut body = vec![
            t!("job.tempo_redo.files"),
            t!("job.tempo_redo.lead_in"),
            t!("job.tempo_redo.settings"),
        ];
        if has_video {
            body.push(t!("job.tempo_redo.video"));
        }
        if missing.unknown > 0 {
            body.push(t!("job.tempo_redo.download_unknown"));
        } else if !missing.ids.is_empty() {
            let size = units::bytes(missing.bytes);
            body.push(t!("job.tempo_redo.download", size = size));
        }
        Some(Confirm {
            title: t!(
                "job.tempo_redo.title",
                name = song.name,
                bpm = format_bpm(bpm)
            ),
            body: body.join("\n\n"),
            action: t!("job.tempo_redo.action"),
            keep: None,
            danger: false,
        })
    }
}
