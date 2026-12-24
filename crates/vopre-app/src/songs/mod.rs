//! What was made: the list of processed songs, a finished or saved song with its player, another
//! tempo, and deleting it.

mod delete_song;
mod done;
mod follow;
mod keys;
mod list;
mod page;
mod saved_song;
mod tempo_redo;

use std::rc::Rc;
use std::time::Duration;

use nsh_core::prelude::*;
use vopre_core::job::JobForm;
use vopre_protocol::PreviewTrack;

use self::list::List;
use self::page::Before;
use crate::job::{JobHandle, RunChange};
use crate::player::Player;
use crate::services::work;

pub enum SongsEvent {
    /// A song's files are gone: the shell has Settings measure the cache again.
    Deleted,
    /// A song was picked on the Songs page: call [`Songs::open`] and show its page.
    Open(String),
    /// The open song isn't in the list any more: leave its page.
    Gone,
}

/// Reads what the user typed, tracked: another tempo takes the lyrics from there.
pub type FormReader = Rc<dyn Fn() -> JobForm>;

/// Lives as long as the engine; its views come and go with the pages. It follows the run: the
/// player has the song in view, and the list is read again when a job ended.
#[derive(Clone, Copy)]
pub struct Songs {
    job: JobHandle,
    /// Takes the keyboard focus when a control that had it goes.
    root: ElementRef,
    emit: Stored<Box<dyn Fn(SongsEvent)>>,
    /// The one picked in the list.
    song: Signal<Option<String>>,
    songs: Signal<List>,
    /// The last list that was read. It stays while the songs are read again or that fails.
    song_names: Signal<Vec<String>>,
    songs_task: Stored<Option<Spawned<()>>>,
    /// Plays the song in view, finished or saved.
    player: Signal<Option<Player>>,
    /// What `player` was opened with; empty without one.
    player_tracks: Stored<Vec<PreviewTrack>>,
    /// The page that shows has the player on it.
    player_shown: Stored<bool>,
    /// The page of one song shows.
    is_open: Stored<bool>,
    before: Stored<Option<Before>>,
    list_scrolled: Stored<Points>,
    pub song_scrolled: Stored<Points>,
}

impl Songs {
    /// Starts to read the list.
    pub fn new(job: JobHandle, root: ElementRef, on_event: impl Fn(SongsEvent) + 'static) -> Self {
        let this = Self {
            job,
            root,
            emit: stored(Box::new(on_event)),
            song: signal(None),
            songs: signal(List::Loading),
            song_names: signal(Vec::new()),
            songs_task: stored(None),
            player: signal_with(None, SignalEquals::Never),
            player_tracks: stored(Vec::new()),
            player_shown: stored(true),
            is_open: stored(false),
            before: stored(None),
            list_scrolled: stored(px(0.0)),
            song_scrolled: stored(px(0.0)),
        };
        job.follow(move |change| match change {
            RunChange::State => this.update_player(),
            RunChange::Ended => {
                this.restore_form();
                this.reload_songs();
            }
        });
        this.request_songs();
        this
    }

    /// The song picked in the list.
    pub fn picked(self) -> ReadSignal<Option<String>> {
        self.song.read_only()
    }

    fn send(self, event: SongsEvent) {
        self.emit.with(|emit| emit(event));
    }

    fn focus(self) {
        // Later: the view may only be made in this update.
        work::after(self.job.scope, Duration::ZERO, move || self.root.focus());
    }
}
