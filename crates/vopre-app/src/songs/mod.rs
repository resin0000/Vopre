//! What was made: the list of songs, the page of the open one with its player, another tempo, and
//! deleting it.

mod date;
mod delete_song;
mod follow;
mod keys;
mod lines;
mod list;
mod page;
mod parts;
mod tempo_redo;

use std::time::Duration;

use nsh_core::prelude::*;
use vopre_core::job::{InfoRequest, JobModel, OpenSong};
use vopre_core::songs::SongQuery;
use vopre_protocol::{JobMode, JobRunParams, PreviewTrack, Song};

use self::list::List;
use crate::job::{JobHandle, RunChange};
use crate::player::Player;
use crate::services::work;

pub enum SongsEvent {
    /// A song's files are gone: the shell has Settings measure the cache again, and leaves the
    /// page of that song.
    Deleted,
    /// Show the page of the open song: one was opened, or a job on it started.
    Show,
    /// Show the Redo page of the open song that makes this.
    Redo(JobMode),
    /// Show the page that separates a new song.
    Separate,
}

/// Lives as long as the engine; its views come and go with the pages. It follows the run: the
/// player closes when a job needs its files, and the list and the open song are read again when a
/// job ended.
#[derive(Clone, Copy)]
pub struct Songs {
    job: JobHandle,
    /// Takes the keyboard focus when a control that had it goes.
    root: ElementRef,
    emit: Stored<Box<dyn Fn(SongsEvent)>>,
    list: Signal<List>,
    /// The last list that was read. It stays while the songs are read again or that fails.
    songs: Signal<Vec<Song>>,
    list_task: Stored<Option<Spawned<()>>>,
    /// What the list is searched, filtered and sorted by.
    query: Signal<SongQuery>,
    /// The list, while it shows.
    list_view: ElementRef,
    /// The list has room for the tags beside the names.
    wide: Signal<bool>,
    player: Signal<Option<Player>>,
    /// What `player` was opened with; empty without one.
    player_tracks: Stored<Vec<PreviewTrack>>,
    /// The page that shows has the player.
    has_player: Stored<bool>,
    /// The summary on the page of the song is opened.
    show_summary: Signal<bool>,
    /// In the title bar, so outside of `root`.
    pub delete_button: ElementRef,
    list_scrolled: Stored<Points>,
    song_scrolled: Stored<Points>,
    /// The two Redo pages of the open song.
    pub redo_scrolled: [Stored<Points>; 2],
}

impl Songs {
    /// Starts to read the list.
    pub fn new(job: JobHandle, root: ElementRef, on_event: impl Fn(SongsEvent) + 'static) -> Self {
        let this = Self {
            job,
            root,
            emit: stored(Box::new(on_event)),
            list: signal(List::Loading),
            songs: signal(Vec::new()),
            list_task: stored(None),
            query: signal(SongQuery::default()),
            list_view: element_ref(),
            wide: signal(true),
            player: signal_with(None, SignalEquals::Never),
            player_tracks: stored(Vec::new()),
            has_player: stored(false),
            show_summary: signal(false),
            delete_button: element_ref(),
            list_scrolled: stored(px(0.0)),
            song_scrolled: stored(px(0.0)),
            redo_scrolled: [stored(px(0.0)), stored(px(0.0))],
        };
        job.follow(move |change| match change {
            RunChange::State => this.update_player(),
            RunChange::Ended => {
                this.reload_songs();
                this.reread_open();
            }
        });
        this.request_songs();
        this
    }

    // -- the open song ------------------------------------------------------------------

    /// Open `song` and show its page.
    fn open(self, song: OpenSong) {
        self.open_with(move |model| Some(model.open(song)));
    }

    /// Open the song of the job that is done, which dismisses its result.
    pub fn open_result(self) {
        self.open_with(JobModel::open_result);
    }

    fn open_with(self, open: impl FnOnce(&mut JobModel) -> Option<InfoRequest>) {
        batch(|| {
            if self.ask_for_song(open) {
                let [midi, mmo] = self.redo_scrolled;
                for scrolled in [self.song_scrolled, midi, mmo] {
                    scrolled.replace(px(0.0));
                }
                self.show_summary.set(false);
                self.send(SongsEvent::Show);
            }
        });
    }

    /// Read the open song again: its files changed, or reading it failed.
    fn reread_open(self) {
        self.ask_for_song(JobModel::reread_open);
    }

    /// `transition` changes the open song; ask the engine about it. `false` without a song.
    fn ask_for_song(self, transition: impl FnOnce(&mut JobModel) -> Option<InfoRequest>) -> bool {
        let mut request = None;
        batch(|| {
            // The Redo form belongs to the open song.
            self.job.change(|model| {
                request = transition(model);
                request.is_some()
            });
            self.job.on_run_changed();
        });
        let asks = request.is_some();
        if let Some(request) = request {
            self.job.read_song(request);
        }
        asks
    }

    /// The name of the open song. Tracked.
    pub fn open_name(self) -> String {
        self.job.read_run(|model| {
            let song = model.open_song();
            song.map(|song| song.name.clone()).unwrap_or_default()
        })
    }

    /// Start a job on the open song, and show its page. The bottom bar has the job.
    pub fn start_redo(self, params: JobRunParams) {
        self.start_without_player(params, move || {
            self.send(SongsEvent::Show);
            // The button is off now and would take the focus with it.
            self.focus();
        });
    }

    /// Start a job on a song again, whichever page shows.
    pub fn redo_again(self, params: JobRunParams) {
        self.start_without_player(params, || {});
    }

    /// The engine writes the files of the song it redoes, so a player of that song closes first.
    /// Another song that is open meanwhile plays on.
    fn start_without_player(self, params: JobRunParams, started: impl FnOnce() + 'static) {
        let plays_it = move |params: &JobRunParams| {
            self.player.with_untracked(Option::is_some)
                && self
                    .job
                    .model
                    .with(|model| model.redoes_open(&params.source))
        };
        let player = plays_it(&params).then(|| self.take_player()).flatten();
        // After this update, when the player's view is gone.
        work::after(self.job.scope, Duration::ZERO, move || {
            if let Some(player) = player {
                player.close();
            }
            // The page can have opened it again since: then close that one too.
            if plays_it(&params) {
                self.start_without_player(params, started);
            } else if self.job.start(params) {
                started();
            } else {
                self.update_player();
            }
        });
    }

    fn send(self, event: SongsEvent) {
        self.emit.with(|emit| emit(event));
    }

    fn focus(self) {
        // Later: the view may only be made in this update.
        work::after(self.job.scope, Duration::ZERO, move || self.root.focus());
    }
}
