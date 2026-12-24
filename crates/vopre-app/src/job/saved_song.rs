//! A song processed earlier, picked under "Processed songs": its tempo, folder and player, without
//! running anything.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::job::{Saved, SavedSong};

use super::Screen;
use super::done::fact;
use crate::t;
use crate::ui::{Tone, alert, body_text, col, heading, label, rem, row, spinner};

/// About what a song with a tempo and a player takes, so that the card below stays in place while
/// one loads.
const SONG_HEIGHT: f32 = 22.0;

impl Screen {
    pub(super) fn saved_song(self, saved: Saved) -> View {
        let (name, content) = match saved {
            Saved::None => return view(),
            Saved::Loading(name) => (name, loading()),
            Saved::Ready(song) => (song.name.clone(), self.ready_song(song)),
            Saved::Failed { name, error } => {
                let why = move || t!("job.saved.failed", error = error.as_str());
                (name, view().child(alert(Tone::Danger, why)))
            }
        };
        view()
            .gap_5()
            .child(
                col()
                    .gap_1()
                    .child(label(|| t!("job.source.song")).text_color(|| theme().muted_foreground))
                    .child(heading(name)),
            )
            .child(content)
            .child(self.compute_card())
    }

    fn ready_song(self, song: SavedSong) -> View {
        let has_audio = !song.preview.is_empty();
        view()
            .gap_5()
            .children((!song.bpm.is_empty()).then(|| fact(|| t!("job.done.bpm"), text(song.bpm))))
            .child(self.song_actions(song.dir, song.can_delete))
            .child(self.player_card())
            .children((!has_audio).then(|| body_text(|| t!("job.saved.no_audio"))))
    }
}

fn loading() -> View {
    view().min_h(rem(SONG_HEIGHT)).child(
        row()
            .child(spinner(0.875))
            .child(label(|| t!("job.saved.loading"))),
    )
}
