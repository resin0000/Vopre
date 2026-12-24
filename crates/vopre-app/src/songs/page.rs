//! The page of the open song: the player, what is known of the song, and the ways to change it.
//! While something else needs its files, it only says so: the bottom bar has the job.

use nsh_core::prelude::*;
use vopre_core::job::{JobModel, Saved, SavedSong, SongUse, StartBlocker};
use vopre_protocol::JobMode;

use super::parts::{Facts, facts, no_audio, waiting};
use super::{Songs, SongsEvent};
use crate::job::texts;
use crate::services::open;
use crate::t;
use crate::ui::{
    BAR_ROOM, Icon, Tone, alert, button, col, group, icon_button, link_row, rem, row, scroll_from,
};

impl Songs {
    /// Open the song's folder and delete the song, for the title bar.
    pub fn song_actions(self) -> View {
        // Also while the song is read again, so that the button doesn't come and go.
        let can_delete = computed(move || {
            self.job.read_run(|model| match model.open_state() {
                Saved::Ready(song) => song.can_delete,
                _ => true,
            })
        });
        // While a job, a deletion or a cleanup is at work no song can be deleted.
        let off = computed(move || {
            self.job.read_run(|model| {
                model.work_blocker(false).is_some() || model.open_to_delete().is_none()
            })
        });
        let open_folder = move || {
            let song = self.job.model.with(|model| model.open_song().cloned());
            if let Some(song) = song {
                open::path(&song.dir);
            }
        };
        row()
            .child(
                button(|| t!("songs.open_folder"))
                    .icon(Icon::FolderOpen)
                    .on_press(open_folder),
            )
            .child(when(can_delete, move || {
                icon_button(|| Icon::Trash, || t!("job.delete.button"))
                    .standard()
                    .disabled(off)
                    .element_ref(self.delete_button)
                    .on_press(move || self.confirm_delete_song())
            }))
    }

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
            .child(button(|| t!("common.retry")).on_press(move || {
                self.reread_open();
                // The button goes.
                self.focus();
            })),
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
            .gap(rem(1.5))
            .child(if has_audio {
                view().child(self.player_card())
            } else {
                no_audio()
            })
            .children(facts(known))
            .child(change)
            .child(self.summary())
    }

    /// Another tempo, and the ways to the Redo pages.
    fn change_song(self, song: &SavedSong) -> View {
        let can_redo = song.can_redo;
        let choices = self.job.model.with(|model| model.open_tempo_choices());
        let redo = |name: fn() -> String, caption: fn() -> String, mode: JobMode| {
            link_row(name, Some(caption.into_reactive()), !can_redo, move || {
                self.send(SongsEvent::Redo(mode));
            })
        };
        let midi = redo(
            || t!("songs.redo_midi"),
            || t!("songs.redo_midi_caption"),
            JobMode::Separate,
        );
        let mmo = redo(
            || t!("songs.make_mmo"),
            || t!("songs.make_mmo_caption"),
            JobMode::Mmo,
        );
        let tempo = (!choices.is_empty()).then(|| self.tempo_row(choices));
        col()
            .child(group(
                || t!("songs.change"),
                tempo.into_iter().chain([midi, mmo]),
            ))
            .children(
                (!can_redo)
                    .then(|| alert(Tone::Info, || texts::start_blocker(StartBlocker::StemsGone))),
            )
    }
}
