//! The page of the open song: what is known of it, the player, and the ways to change it. While
//! something else needs its files, that shows in their place.

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::job::{JobModel, Saved, SavedSong, SongUse, StartBlocker};
use vopre_protocol::JobMode;

use super::done::{Facts, facts, summary_card};
use super::{Songs, SongsEvent};
use crate::job::{Phase, texts};
use crate::t;
use crate::ui::{
    Icon, Tone, alert, body_text, button, card_title, col, icon, label, muted, rem, row,
    scroll_from, spinner,
};

/// What the page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    /// The job at work writes the song.
    Job(Phase),
    Deleting,
    Cleaning,
    /// The song; if the last job was about it, under how that ended.
    Song(Option<Phase>),
}

impl Shown {
    fn of(model: &JobModel) -> Self {
        let phase = Phase::of(model.run());
        match model.open_use() {
            Some(SongUse::Processing) => Self::Job(phase),
            Some(SongUse::Deleting) => Self::Deleting,
            Some(SongUse::Cleaning) => Self::Cleaning,
            None => {
                let last = model.job().and_then(|job| job.song.as_ref());
                let same = last.is_some() && last == model.open_song();
                Self::Song((same && !model.is_busy()).then_some(phase))
            }
        }
    }
}

impl Songs {
    /// `width` rems wide at most.
    pub fn song_page(self, width: f32) -> AnyElement {
        let shown = computed(move || self.job.read_run(Shown::of));
        let content = dynamic(move || match shown.get() {
            Shown::Job(Phase::Downloading) => self.job.downloading(false),
            Shown::Job(_) => self.job.running(false),
            Shown::Deleting => waiting(|| t!("songs.deleting")),
            Shown::Cleaning => waiting(|| t!("job.blocked.cleaning")),
            Shown::Song(ended) => view()
                .gap_5()
                .children(match ended {
                    Some(Phase::Failed) => Some(self.job.failed()),
                    Some(Phase::Cancelled) => Some(self.job.cancelled()),
                    Some(Phase::Done) => self.done_line(),
                    _ => None,
                })
                .child(self.open_state()),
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
                    .pb(rem(1.5))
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
            .child(self.song_actions(
                song.dir,
                song.can_delete.then_some(JobModel::open_to_delete),
                song.can_redo,
            ))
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
