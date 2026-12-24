//! "The tempo came out half (or double)": the buttons on the page of the open song, and the
//! question before the job that redoes it at the other tempo.

use nsh_core::prelude::*;
use vopre_core::job::{OpenSong, StartBlocker, TempoChoice, TempoFactor, format_bpm};
use vopre_core::units;

use super::Songs;
use crate::t;
use crate::ui::{Confirm, button, confirm_while, row};

/// The name the engine gives a song's video.
const VIDEO_FILE: &str = "00_Video.mp4";

impl Songs {
    pub(super) fn tempo_redo(self, choices: Vec<TempoChoice>) -> View {
        let off = computed(move || self.tempo_blocker().is_some());
        let buttons = choices.into_iter().map(|choice| {
            let factor = match choice.factor {
                TempoFactor::Double => "×2",
                TempoFactor::Half => "÷2",
            };
            button(format!("BPM {factor} → {}", format_bpm(choice.bpm)))
                .small()
                .tooltip(|| t!("job.tempo_redo.hint"))
                .disabled(off)
                .on_press(move || self.ask_tempo_redo(choice.bpm))
        });
        row().flex_wrap().children(buttons)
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
