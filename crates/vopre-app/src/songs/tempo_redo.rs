//! "The tempo came out half (or double)": the buttons under a song's tempo, finished or saved, and
//! the question before the job that redoes the song at the other one.

use std::path::Path;

use nsh_core::prelude::*;
use vopre_core::job::{TempoFactor, format_bpm, tempo_choices};
use vopre_core::units;
use vopre_protocol::Source;

use super::{FormReader, Songs};
use crate::t;
use crate::ui::{Confirm, button, confirm_while, row};

/// The name the engine gives a song's video.
const VIDEO_FILE: &str = "00_Video.mp4";

impl Songs {
    /// Twice and half the tempo `bpm` of `song`, whose files are in `dir`. Nothing where MIDI is
    /// off or there is no tempo.
    pub(super) fn tempo_redo(
        self,
        song: &str,
        dir: &Path,
        bpm: &str,
        form: FormReader,
    ) -> AnyElement {
        let choices = tempo_choices(bpm);
        let (song, dir) = (stored(song.to_owned()), stored(dir.to_owned()));
        let any = !choices.is_empty();
        let offered = computed(move || any && self.offers_tempo_redo());
        let can = computed(move || song.with(|song| self.can_redo_tempo(song)));
        when(offered, move || {
            let buttons = choices.clone().into_iter().map(|choice| {
                let form = form.clone();
                let factor = match choice.factor {
                    TempoFactor::Double => "×2",
                    TempoFactor::Half => "÷2",
                };
                button(format!("BPM {factor} → {}", format_bpm(choice.bpm)))
                    .small()
                    .tooltip(|| t!("job.tempo_redo.hint"))
                    .disabled(move || !can.get())
                    .on_press(move || {
                        self.ask_tempo_redo(song.get(), &dir.get(), choice.bpm, &form)
                    })
            });
            row().flex_wrap().children(buttons)
        })
        .into_element()
    }

    /// Tracked.
    pub(super) fn offers_tempo_redo(self) -> bool {
        self.job.read(|model| model.offers_tempo_redo())
    }

    /// Tracked.
    fn can_redo_tempo(self, song: &str) -> bool {
        let engine = self.job.engine();
        let library_busy = self.job.activity.is_library_busy();
        let listed = self
            .song_names
            .with(|names| names.iter().any(|name| name == song));
        // Both the options and the run count.
        self.job
            .read_all(|model| model.can_redo_tempo(&engine.catalog, library_busy, listed))
    }

    fn ask_tempo_redo(self, song: String, dir: &Path, bpm: f64, form: &FormReader) {
        self.job.refresh_models();
        // Looked up here, as the question is read many times.
        let has_video = dir.join(VIDEO_FILE).exists();
        let name = song.clone();
        let (asked, form) = (form.clone(), form.clone());
        let question = move || self.tempo_question(&name, bpm, has_video, &asked);
        confirm_while(self.job.scope, question, move || {
            self.redo_at(&song, bpm, &form)
        });
    }

    /// `None` once the song can't be redone or is no longer in view. Tracked.
    fn tempo_question(
        self,
        song: &str,
        bpm: f64,
        has_video: bool,
        form: &FormReader,
    ) -> Option<Confirm> {
        let in_view = self
            .job
            .read_run(|model| model.song_in_view() == Some(song));
        if !in_view || !self.can_redo_tempo(song) {
            return None;
        }
        let (engine, form) = (self.job.engine(), form());
        let source = Source::Song {
            name: song.to_owned(),
            dir: None,
        };
        let missing = self
            .job
            .read(|model| model.required_missing(&engine.catalog, &form, &source));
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
            title: t!("job.tempo_redo.title", name = song, bpm = format_bpm(bpm)),
            body: body.join("\n\n"),
            action: t!("job.tempo_redo.action"),
            keep: None,
            danger: false,
        })
    }

    fn redo_at(self, song: &str, bpm: f64, form: &FormReader) {
        untracked(|| {
            let (engine, form) = (self.job.engine(), form());
            let params = self
                .job
                .model
                .with(|model| model.tempo_redo(&engine.catalog, &form, song, bpm));
            self.job.run_with_models(params);
            // The button is off now and would take the focus with it.
            self.focus();
        });
    }
}
