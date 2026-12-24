//! The page of the open song: what is known of it, the player, and the ways to change it. While
//! something else needs its files, it only says so: the bottom bar has the job.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::job::{JobModel, Saved, SavedSong, SongUse, StartBlocker};
use vopre_protocol::JobMode;

use super::parts::{Facts, facts, summary_card};
use super::{Songs, SongsEvent};
use crate::job::texts;
use crate::t;
use crate::ui::{
    BAR_ROOM, Icon, Tone, alert, body_text, button, card_title, col, icon, label, muted, rem, row,
    scroll_from, spinner,
};

impl Songs {
    /// `width` rems wide at most.
    pub fn song_page(self, width: f32) -> AnyElement {
        let in_use = computed(move || self.job.read_run(JobModel::open_use));
        let content = dynamic(move || match in_use.get() {
            Some(SongUse::Processing) => waiting(|| t!("songs.processing")).into_element(),
            Some(SongUse::Deleting) => waiting(|| t!("songs.deleting")).into_element(),
            Some(SongUse::Cleaning) => waiting(|| t!("job.blocked.cleaning")).into_element(),
            None => self.open_state(),
        });
        scroll_from(self.song_scrolled)
            .flex_1()
            .min_h_0()
            .child(
                view()
                    .w_full()
                    .items_center()
                    .px(rem(1.5))
                    .pt(rem(0.5))
                    .pb(rem(BAR_ROOM))
                    .child(view().w_full().max_w(rem(width)).child(content)),
            )
            .into_element()
    }

    fn open_state(self) -> AnyElement {
        // A memo, so that reading the same song again leaves its view alone.
        let state = computed(move || self.job.read_run(|model| model.open_state().clone()));
        dynamic(move || match state.get() {
            Saved::None => view(),
            Saved::Loading(_) => waiting(|| t!("job.saved.loading")),
            Saved::Ready(song) => self.ready_song(song),
            Saved::Failed { error, .. } => alert(Tone::Danger, move || {
                t!("job.saved.failed", error = error.as_str())
            })
            .child(button(|| t!("common.retry")).on_press(move || self.reread_open())),
        })
    }

    fn ready_song(self, song: SavedSong) -> View {
        let has_audio = !song.preview.is_empty();
        let change = self.change_song(&song);
        let known = Facts {
            bpm: song.bpm,
            key: song.key,
            voices: song.backing_voices,
            lead_in_sec: song.lead_in_sec,
        };
        view()
            .gap_5()
            .children(facts(known))
            .child(self.song_actions(song.dir, song.can_delete, song.can_redo))
            .child(self.player_card())
            .children((!has_audio).then(|| body_text(|| t!("job.saved.no_audio"))))
            .child(change)
            .child(dynamic(move || {
                let summary = self.job.read_run(|model| {
                    let song = model.open_song()?;
                    model.summary(song).cloned()
                });
                summary.map(summary_card)
            }))
    }

    /// Another tempo, and the ways to the Redo pages.
    fn change_song(self, song: &SavedSong) -> View {
        let can_redo = song.can_redo;
        let choices = self.job.model.with(|model| model.open_tempo_choices());
        let has_tempo = !choices.is_empty();
        let blocker = computed(move || {
            if can_redo {
                self.tempo_blocker().filter(|_| has_tempo)
            } else {
                Some(StartBlocker::StemsGone)
            }
        });
        let redo = |name: fn() -> String, mode: JobMode| {
            button(name)
                .disabled(!can_redo)
                .on_press(move || self.send(SongsEvent::Redo(mode)))
        };
        col()
            .gap(rem(0.75))
            .child(card_title(|| t!("songs.change")))
            .children(has_tempo.then(|| self.tempo_redo(choices)))
            .child(
                row()
                    .flex_wrap()
                    .child(redo(|| t!("songs.redo_midi"), JobMode::Separate))
                    .child(redo(|| t!("songs.make_mmo"), JobMode::Mmo)),
            )
            .child(when(
                move || blocker.with(Option::is_some),
                move || {
                    row()
                        .gap_1()
                        .child(icon(Icon::Info, 0.875).text_color(|| theme().muted_foreground))
                        .child(
                            muted(move || {
                                blocker.get().map(texts::start_blocker).unwrap_or_default()
                            })
                            .flex_1(),
                        )
                },
            ))
    }
}

fn waiting(what: fn() -> String) -> View {
    view().child(row().child(spinner(0.875)).child(label(what)))
}
