//! A song processed earlier, picked under "Processed songs": its tempo, folder and player, without
//! running anything.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::job::{Saved, SavedSong};

use super::done::fact;
use super::{FormReader, Songs};
use crate::t;
use crate::ui::{Tone, alert, body_text, col, heading, label, rem, row, spinner};

/// About what a song with a tempo and a player takes, so that the card below stays in place while
/// one loads.
const SONG_HEIGHT: f32 = 22.0;
/// The buttons for another tempo, where they are offered.
const TEMPO_REDO_HEIGHT: f32 = 2.5;

impl Songs {
    /// `titled`: with the song's name on top.
    pub fn saved_song(self, saved: Saved, form: FormReader, titled: bool) -> View {
        let (name, content) = match saved {
            Saved::None => return view(),
            Saved::Loading(name) => (name, self.loading_song()),
            Saved::Ready(song) => (song.name.clone(), self.ready_song(song, form)),
            Saved::Failed { name, error } => {
                let why = move || t!("job.saved.failed", error = error.as_str());
                (name, view().child(alert(Tone::Danger, why)))
            }
        };
        view()
            .gap_5()
            .children(titled.then(|| {
                col()
                    .gap_1()
                    .child(label(|| t!("job.source.song")).text_color(|| theme().muted_foreground))
                    .child(heading(name))
            }))
            .child(content)
    }

    fn ready_song(self, song: SavedSong, form: FormReader) -> View {
        let has_audio = !song.preview.is_empty();
        view()
            .gap_5()
            .children((!song.bpm.is_empty()).then(|| {
                let redo = self.tempo_redo(&song.name, &song.dir, &song.bpm, form);
                col()
                    .gap_3()
                    .child(fact(|| t!("job.done.bpm"), text(song.bpm)))
                    .child(redo)
            }))
            .child(self.song_actions(song.dir, song.can_delete))
            .child(self.player_card())
            .children((!has_audio).then(|| body_text(|| t!("job.saved.no_audio"))))
    }

    fn loading_song(self) -> View {
        let height = move || {
            let redo = self.offers_tempo_redo();
            rem(SONG_HEIGHT + if redo { TEMPO_REDO_HEIGHT } else { 0.0 })()
        };
        view().min_h(height).child(
            row()
                .child(spinner(0.875))
                .child(label(|| t!("job.saved.loading"))),
        )
    }
}
