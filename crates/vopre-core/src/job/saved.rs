//! The song picked under "Processed songs": what `songs.info` said about it, and whether the
//! right side shows it or the last run.
//!
//! The transitions that load a song return an [`InfoRequest`]. The caller sends it at once and
//! gives the answer to [`JobModel::finish_info`], which knows the newest request from older ones,
//! so late answers need no care. Nothing is loaded during a job or a deletion: when one ends,
//! however it ended, the caller reads the song list again and calls [`JobModel::songs_read`].

use std::path::PathBuf;

use vopre_protocol::{Localized, PreviewTrack, SongsInfoParams, SongsInfoResult, Source};

use super::{Deleting, JobModel, OpenSong, Run, SourceKind, engine_message};

#[derive(Debug, Clone, PartialEq)]
pub struct SavedSong {
    pub name: String,
    pub dir: PathBuf,
    /// The tempo of its MIDI files, as text; empty when there is none.
    pub bpm: String,
    /// Whether `songs.delete` would take it.
    pub can_delete: bool,
    /// Whether its separated tracks are still there for another job.
    pub can_redo: bool,
    /// Lead or backing vocal MIDI.
    pub has_midi: bool,
    pub has_main_midi: bool,
    pub has_backing_midi: bool,
    /// `None` in these three: not known.
    pub lead_in_sec: Option<f64>,
    pub key: Option<Localized>,
    pub backing_voices: Option<u32>,
    pub preview: Vec<PreviewTrack>,
}

impl SavedSong {
    fn new(name: String, info: SongsInfoResult) -> Self {
        Self {
            name,
            dir: info.dir,
            bpm: info.bpm,
            can_delete: info.can_delete,
            can_redo: info.can_redo,
            has_midi: info.has_midi,
            has_main_midi: info.has_main_midi,
            has_backing_midi: info.has_backing_midi,
            lead_in_sec: info.lead_in_sec,
            key: info.key,
            backing_voices: info.backing_voices,
            preview: info.preview,
        }
    }
}

/// The picked song, or the open one. Other than with `None`, its name is always that one's.
#[derive(Debug, Clone, PartialEq)]
pub enum Saved {
    None,
    Loading(String),
    Ready(SavedSong),
    Failed { name: String, error: String },
}

impl Saved {
    fn name(&self) -> Option<&str> {
        match self {
            Self::None => None,
            Self::Loading(name) | Self::Failed { name, .. } => Some(name),
            Self::Ready(song) => Some(&song.name),
        }
    }
}

/// A `songs.info` for the caller to send.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use = "the song stays on Loading until its answer comes"]
pub struct InfoRequest {
    pub(super) id: u64,
    pub params: SongsInfoParams,
}

impl JobModel {
    // -- what the right side shows ------------------------------------------------------

    /// The saved song the right side shows; with [`Saved::None`] it shows [`Self::run`].
    pub fn saved_in_view(&self) -> &Saved {
        let over_run = matches!(self.run, Run::Idle) || (self.saved_first && !self.is_busy());
        if self.source_kind == SourceKind::Song && over_run {
            &self.saved
        } else {
            &Saved::None
        }
    }

    /// The song on the right side, saved or finished. `None` while a saved one loads.
    pub fn song_in_view(&self) -> Option<&str> {
        match (self.saved_in_view(), &self.run) {
            (Saved::Ready(song), _) => Some(&song.name),
            (Saved::None, Run::Done { result, .. }) => Some(&result.song),
            _ => None,
        }
    }

    /// What the player plays: the tracks of the song in view. Empty while a song is being
    /// deleted, as its files must be closed. Read it after every transition, and open the player
    /// again only when it changed.
    pub fn tracks_in_view(&self) -> &[PreviewTrack] {
        match (self.saved_in_view(), &self.run) {
            _ if self.is_deleting() => &[],
            (Saved::Ready(song), _) => &song.preview,
            (Saved::None, Run::Done { result, .. }) => &result.preview,
            _ => &[],
        }
    }

    // -- the picked song ----------------------------------------------------------------

    /// Another kind of source was chosen; `picked` is the song picked in the list. Leaving
    /// "Processed songs" hides the saved song, going there shows it. Ignored during a job or a
    /// deletion.
    pub fn set_source_kind(
        &mut self,
        kind: SourceKind,
        picked: Option<&str>,
    ) -> Option<InfoRequest> {
        if !self.is_free() || self.source_kind == kind {
            return None;
        }
        self.source_kind = kind;
        self.form_changed();
        if kind == SourceKind::Song {
            self.show_saved(picked)
        } else {
            None
        }
    }

    /// A song was picked in the list, or refresh was pressed by it: the song takes the place of
    /// the last run. Ignored during a job or a deletion.
    pub fn show_saved(&mut self, picked: Option<&str>) -> Option<InfoRequest> {
        self.saved_first |= self.is_free();
        self.songs_read(picked)
    }

    /// The song list was read again, for whatever reason; `picked` is the song picked now, `None`
    /// when there are no songs. Not to be called when reading the list failed. Ignored during a
    /// job or a deletion.
    pub fn songs_read(&mut self, picked: Option<&str>) -> Option<InfoRequest> {
        if !self.is_free() {
            return None;
        }
        self.drop_info_request();
        let Some(name) = picked else {
            self.saved = Saved::None;
            return None;
        };
        // What is known of the song stays until the answer, so that nothing flickers.
        if !matches!(&self.saved, Saved::Ready(song) if song.name == name) {
            self.saved = Saved::Loading(name.to_string());
        }
        self.saved_request = self.new_info_id();
        Some(InfoRequest {
            id: self.saved_request,
            params: SongsInfoParams {
                name: name.to_string(),
                dir: None,
            },
        })
    }

    /// The sidecar answered `request`, or it couldn't be sent. Returns whether the saved or the
    /// open song changed, whichever it was for: not when the answer came too late or says what is
    /// known already.
    pub fn finish_info(
        &mut self,
        request: InfoRequest,
        result: Result<SongsInfoResult, vopre_sidecar::Error>,
    ) -> bool {
        let InfoRequest { id, params } = request;
        let name = params.name;
        let saved = match result {
            Ok(info) => Saved::Ready(SavedSong::new(name, info)),
            Err(err) => Saved::Failed {
                name,
                error: engine_message(&err),
            },
        };
        if id != self.saved_request {
            return self.finish_open_info(id, saved).unwrap_or(false);
        }
        let changed = self.saved != saved;
        self.saved = saved;
        changed
    }

    /// The answer to the request under way won't count.
    pub(super) fn drop_info_request(&mut self) {
        self.saved_request = 0;
    }

    pub(super) fn new_info_id(&mut self) -> u64 {
        self.last_info_id += 1;
        self.last_info_id
    }

    /// A job starts: the files of the saved song may be about to change.
    pub(super) fn forget_saved(&mut self) {
        self.saved_first = false;
        self.saved = Saved::None;
        self.drop_info_request();
    }

    /// The song was deleted. The result of another song stays and shows again.
    pub(super) fn song_deleted(&mut self, deleted: &Deleting) {
        self.saved_first = false;
        if self.saved.name() == Some(&deleted.name) {
            self.saved = Saved::None;
        }
        self.summaries.retain(|(of, _)| !deleted.is(of));
        if self.open_song().is_some_and(|open| deleted.is(open)) {
            self.close_open();
        }
        let done = self.result().map(OpenSong::from);
        let dismiss = match done {
            Some(song) => deleted.is(&song),
            // The screen that deletes by name shows the saved song in the place of a failure,
            // which must not come back.
            None => deleted.dir.is_none(),
        };
        if dismiss {
            self.dismiss_run();
        } else if let Some(job) = &mut self.job
            && matches!(job.params.source, Source::Song { .. })
        {
            job.song_gone |= job.song.as_ref().is_some_and(|song| deleted.is(song));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Instant;

    use serde_json::json;
    use vopre_protocol::{JobMode, SongsDeleteResult};
    use vopre_sidecar::Error;

    use super::super::tests::{model, result, rpc, running};
    use super::*;

    fn info(name: &str) -> SongsInfoResult {
        serde_json::from_value(json!({
            "dir": format!("songs/{name}"), "bpm": "70", "can_delete": true,
            "preview": [{"kind": "original", "path": format!("{name}.wav"), "lead_in_sec": 0.5}]
        }))
        .unwrap()
    }

    fn deleted() -> Result<SongsDeleteResult, Error> {
        Ok(SongsDeleteResult { kept: Vec::new() })
    }

    /// The source is "Processed songs" and `name` is loaded.
    fn with_saved(name: &str) -> JobModel {
        let mut job = model();
        let request = job.set_source_kind(SourceKind::Song, Some(name)).unwrap();
        assert!(job.finish_info(request, Ok(info(name))));
        job
    }

    /// The job of the song "Demo" is done.
    fn finish(job: &mut JobModel) {
        running(job, Instant::now());
        job.finish_run(Ok(result()), false, Instant::now());
    }

    fn cancelled(job: &mut JobModel) {
        running(job, Instant::now());
        let err = Error::Cancelled { data: None };
        job.finish_run(Err(err), false, Instant::now());
    }

    fn is_loading(job: &JobModel, name: &str) -> bool {
        matches!(job.saved_in_view(), Saved::Loading(loading) if loading == name)
    }

    #[test]
    fn a_picked_song_takes_the_place_of_the_result() {
        let mut job = model();
        finish(&mut job);
        // Switching to the list shows the song picked there.
        let request = job.set_source_kind(SourceKind::Song, Some("A")).unwrap();
        assert_eq!(request.params.name, "A");
        assert!(is_loading(&job, "A"));
        assert_eq!(job.song_in_view(), None);
        assert!(job.tracks_in_view().is_empty());
        assert!(job.finish_info(request, Ok(info("A"))));
        let Saved::Ready(song) = job.saved_in_view() else {
            panic!("expected the song");
        };
        assert_eq!(song.dir, Path::new("songs/A"));
        assert_eq!((song.bpm.as_str(), song.can_delete), ("70", true));
        assert_eq!(job.song_in_view(), Some("A"));
        assert_eq!(job.tracks_in_view(), info("A").preview);

        // So does picking one after another job.
        finish(&mut job);
        assert_eq!(job.song_in_view(), Some("Demo"));
        assert!(job.show_saved(Some("B")).is_some());
        assert!(is_loading(&job, "B"));
    }

    #[test]
    fn another_source_hides_the_saved_song() {
        let mut job = model();
        finish(&mut job);
        let request = job.set_source_kind(SourceKind::Song, Some("A")).unwrap();
        job.finish_info(request, Ok(info("A")));
        assert_eq!(job.set_source_kind(SourceKind::Url, Some("A")), None);
        assert_eq!(job.saved_in_view(), &Saved::None);
        assert_eq!(job.song_in_view(), Some("Demo"), "the result shows again");

        // Coming back shows it at once and asks again; choosing the same source does nothing.
        assert!(job.set_source_kind(SourceKind::Song, Some("A")).is_some());
        assert_eq!(job.song_in_view(), Some("A"));
        assert_eq!(job.set_source_kind(SourceKind::Song, Some("A")), None);

        assert_eq!(job.drop_files(vec!["song.mp3".into()]), Some(Ok(())));
        assert_eq!(job.song_in_view(), Some("Demo"));
    }

    #[test]
    fn the_tab_changes_nothing() {
        let mut job = with_saved("A");
        job.set_mode(JobMode::Mmo);
        assert_eq!(job.song_in_view(), Some("A"));
    }

    #[test]
    fn reading_the_list_again_loads_the_picked_song() {
        let mut job = with_saved("A");
        let request = job.songs_read(Some("A")).unwrap();
        assert_eq!(job.song_in_view(), Some("A"), "known until the answer");
        assert!(!job.finish_info(request, Ok(info("A"))), "nothing new");
        let request = job.songs_read(Some("A")).unwrap();
        let mut faster = info("A");
        faster.bpm = "140".into();
        assert!(job.finish_info(request, Ok(faster)));
        assert!(matches!(job.saved_in_view(), Saved::Ready(song) if song.bpm == "140"));

        // The song is gone from the list, then all are.
        assert!(job.songs_read(Some("B")).is_some());
        assert!(is_loading(&job, "B"));
        assert_eq!(job.songs_read(None), None);
        assert_eq!(job.saved_in_view(), &Saved::None);

        // It doesn't cover a result that is showing.
        finish(&mut job);
        let request = job.songs_read(Some("A")).unwrap();
        job.finish_info(request, Ok(info("A")));
        assert_eq!(job.song_in_view(), Some("Demo"));
        // Nor does it uncover one.
        let _ = job.show_saved(Some("A"));
        assert!(job.songs_read(Some("A")).is_some());
        assert_eq!(job.song_in_view(), Some("A"));
    }

    #[test]
    fn only_the_newest_answer_counts() {
        let mut job = with_saved("A");
        let first = job.show_saved(Some("B")).unwrap();
        let second = job.show_saved(Some("A")).unwrap();
        let third = job.show_saved(Some("B")).unwrap();
        assert!(!job.finish_info(first, Ok(info("B"))));
        assert!(!job.finish_info(second, Err(Error::Timeout)));
        assert!(is_loading(&job, "B"));
        assert!(job.finish_info(third, Ok(info("B"))));

        let last = job.songs_read(Some("B")).unwrap();
        assert_eq!(job.songs_read(None), None);
        assert!(!job.finish_info(last, Ok(info("B"))), "no songs any more");
        assert_eq!(job.saved_in_view(), &Saved::None);
    }

    #[test]
    fn a_song_that_cannot_be_read_says_why() {
        let mut job = with_saved("A");
        let request = job.songs_read(Some("A")).unwrap();
        assert!(job.finish_info(request, Err(rpc(-32602, json!(null)))));
        assert_eq!(
            job.saved_in_view(),
            &Saved::Failed {
                name: "A".into(),
                error: "boom".into()
            }
        );
        assert!(job.song_to_delete().is_none());
        assert!(job.show_saved(Some("A")).is_some());
        assert!(is_loading(&job, "A"), "trying again");
    }

    #[test]
    fn a_job_drops_the_saved_song_and_its_end_shows() {
        let start_download = |job: &mut JobModel| {
            job.begin_download(vec!["a".into()]);
        };
        let start_run = |job: &mut JobModel| running(job, Instant::now());
        for start in [start_download as fn(&mut JobModel), start_run] {
            let mut job = with_saved("A");
            let late = job.songs_read(Some("A")).unwrap();
            start(&mut job);
            assert_eq!(job.saved_in_view(), &Saved::None);
            assert!(!job.finish_info(late, Ok(info("A"))));
            // Nothing is asked for while it works.
            assert_eq!(job.show_saved(Some("A")), None);
            assert_eq!(job.songs_read(Some("A")), None);
            assert_eq!(job.set_source_kind(SourceKind::Url, None), None);
            assert_eq!(job.source_kind, SourceKind::Song);

            cancelled(&mut job);
            assert_eq!(job.saved_in_view(), &Saved::None);
            let request = job.songs_read(Some("A")).unwrap();
            job.finish_info(request, Ok(info("A")));
            assert_eq!(job.saved_in_view(), &Saved::None, "still \"cancelled\"");
            // Refresh is the way back.
            assert!(job.show_saved(Some("A")).is_some());
            assert_eq!(job.song_in_view(), Some("A"));
        }
    }

    #[test]
    fn failures_show_over_the_saved_song() {
        // Not even sent, so it never started.
        let mut job = with_saved("A");
        job.request_failed(&Error::Timeout);
        assert_eq!(job.saved_in_view(), &Saved::None);

        let mut job = with_saved("A");
        job.begin_download(vec!["a".into()]);
        job.download_failed(std::io::Error::other("disk full").into());
        assert_eq!(job.saved_in_view(), &Saved::None);

        let mut job = with_saved("A");
        running(&mut job, Instant::now());
        job.engine_exited();
        assert_eq!(job.saved_in_view(), &Saved::None);
    }

    #[test]
    fn a_deletion_drops_the_request_and_closes_the_player() {
        let mut job = with_saved("A");
        let late = job.songs_read(Some("A")).unwrap();
        assert!(job.begin_delete("A"));
        assert!(!job.finish_info(late, Err(Error::Timeout)));
        assert_eq!(job.song_in_view(), Some("A"));
        assert!(job.tracks_in_view().is_empty());
        assert!(job.song_to_delete().is_none());
        assert_eq!(job.show_saved(Some("B")), None);
        assert_eq!(job.songs_read(None), None);
        assert_eq!(job.set_source_kind(SourceKind::File, None), None);
        assert_eq!(job.song_in_view(), Some("A"));

        // Refused: all stays, and the player can open again.
        assert!(job.finish_delete(Err(rpc(-32603, json!(null)))).is_err());
        assert_eq!(job.song_in_view(), Some("A"));
        assert_eq!(job.tracks_in_view(), info("A").preview);
    }

    #[test]
    fn a_failed_deletion_keeps_the_saved_song_over_the_result() {
        let mut job = with_saved("A");
        finish(&mut job);
        let request = job.show_saved(Some("A")).unwrap();
        job.finish_info(request, Ok(info("A")));
        assert!(job.begin_delete("A"));
        assert!(job.finish_delete(Err(Error::Timeout)).is_err());
        assert_eq!(job.song_in_view(), Some("A"));
        let _ = job.set_source_kind(SourceKind::Url, None);
        assert_eq!(job.song_in_view(), Some("Demo"));
    }

    #[test]
    fn deleting_a_saved_song_keeps_the_result_of_another() {
        let mut job = with_saved("A");
        finish(&mut job);
        let request = job.show_saved(Some("A")).unwrap();
        job.finish_info(request, Ok(info("A")));
        let song = job.song_to_delete().unwrap();
        assert_eq!(
            (song.name.as_str(), song.dir.as_path()),
            ("A", Path::new("songs/A"))
        );
        assert!(job.begin_delete(&song.name));
        assert_eq!(job.finish_delete(deleted()), Ok(0));
        assert_eq!(job.song_in_view(), Some("Demo"));
        assert!(job.songs_read(Some("B")).is_some());
        assert_eq!(job.song_in_view(), Some("Demo"), "the next song waits");

        // The same song, saved and finished: both go.
        let request = job.show_saved(Some("Demo")).unwrap();
        job.finish_info(request, Ok(info("Demo")));
        assert!(job.begin_delete("Demo"));
        assert_eq!(job.finish_delete(deleted()), Ok(0));
        assert_eq!(job.saved_in_view(), &Saved::None);
        assert!(matches!(job.run(), Run::Idle));
    }

    #[test]
    fn deleting_a_result_keeps_another_saved_song() {
        let mut job = with_saved("A");
        finish(&mut job);
        let request = job.songs_read(Some("A")).unwrap();
        job.finish_info(request, Ok(info("A")));
        assert_eq!(job.song_to_delete().unwrap().name, "Demo");
        assert!(job.begin_delete("Demo"));
        assert_eq!(job.finish_delete(deleted()), Ok(0));
        assert_eq!(job.song_in_view(), Some("A"));
    }

    #[test]
    fn deleting_a_saved_song_leaves_no_old_failure() {
        let failed: fn(&mut JobModel) = |job| job.request_failed(&Error::Timeout);
        for end in [cancelled, failed] {
            let mut job = with_saved("A");
            end(&mut job);
            let request = job.show_saved(Some("A")).unwrap();
            job.finish_info(request, Ok(info("A")));
            assert!(job.begin_delete("A"));
            assert_eq!(job.finish_delete(deleted()), Ok(0));
            assert!(matches!(job.run(), Run::Idle));
            assert!(job.songs_read(Some("B")).is_some());
            assert!(is_loading(&job, "B"), "the next song shows");
        }
    }

    #[test]
    fn a_song_the_sidecar_would_refuse_is_not_offered_for_deletion() {
        let mut job = with_saved("A");
        let request = job.songs_read(Some("A")).unwrap();
        let mut old = info("A");
        old.can_delete = false;
        assert!(job.finish_info(request, Ok(old)));
        assert_eq!(job.song_in_view(), Some("A"));
        assert!(job.song_to_delete().is_none());
    }
}
