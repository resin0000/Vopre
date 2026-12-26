//! The song that is open on its own page, whatever the run does: what `songs.info` said about it,
//! what was typed on its Redo page, and when its files have to be closed.
//!
//! [`JobModel::open`] and [`JobModel::reread_open`] return an [`InfoRequest`] for the caller to
//! send; the answer goes to [`JobModel::finish_info`], which ignores late ones. The caller calls
//! `reread_open` when a job or a deletion ended, however it did, and has the player follow
//! [`JobModel::open_tracks`] after every transition and every `job.progress`.

use std::path::{Path, PathBuf};

use vopre_protocol::{
    JobResult, Localized, PreviewTrack, Song, SongsDeleteParams, SongsInfoParams, SongsInfoResult,
    Source,
};

use super::{InfoRequest, JobModel, Saved, SavedSong};

/// Which song: two in different folders can have the same name.
#[derive(Debug, Clone)]
pub struct OpenSong {
    pub name: String,
    pub dir: PathBuf,
}

impl PartialEq for OpenSong {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && same_dir(&self.dir, &other.dir)
    }
}

impl Eq for OpenSong {}

impl From<&Song> for OpenSong {
    fn from(song: &Song) -> Self {
        Self {
            name: song.name.clone(),
            dir: song.dir.clone(),
        }
    }
}

impl From<&JobResult> for OpenSong {
    fn from(result: &JobResult) -> Self {
        Self {
            name: result.song.clone(),
            dir: result.song_dir.clone(),
        }
    }
}

impl OpenSong {
    /// The song that a job from `source` redoes; `None` for a new song.
    pub(super) fn redone_by(source: &Source) -> Option<Self> {
        match source {
            Source::Song {
                name,
                dir: Some(dir),
            } => Some(Self {
                name: name.clone(),
                dir: dir.clone(),
            }),
            _ => None,
        }
    }
}

/// Windows doesn't tell upper from lower case in paths.
fn same_dir(a: &Path, b: &Path) -> bool {
    let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    a == b || (cfg!(windows) && lower(a) == lower(b))
}

/// What the user typed on the Redo page of the open song. It belongs to that song: the Create
/// pages have their own.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RedoForm {
    /// 0: automatic.
    pub bpm: f64,
    pub lyrics: String,
}

/// Why the files of the open song are closed now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SongUse {
    Deleting,
    /// The job at work writes it.
    Processing,
    /// The cache cleanup under way may delete some of them.
    Cleaning,
}

/// How much of the song cache is being deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cleaning {
    /// Down to the limit; the open song stays.
    Trim,
    /// All of it.
    Clear,
}

pub(super) struct Opened {
    song: OpenSong,
    state: Saved,
    /// The newest request; 0 when no answer is waited for.
    request: u64,
    redo: RedoForm,
}

/// A cache cleanup under way.
pub(super) struct CleaningNow {
    /// The song it leaves alone.
    keep: Option<String>,
}

impl JobModel {
    // -- opening ------------------------------------------------------------------------

    /// Open a song's page, also during a job. Opening the same song again keeps what was typed on
    /// its Redo page.
    pub fn open(&mut self, song: OpenSong) -> InfoRequest {
        if self.open_song() != Some(&song) {
            self.open = Some(Opened {
                state: Saved::Loading(song.name.clone()),
                song: song.clone(),
                request: 0,
                redo: RedoForm::default(),
            });
        }
        self.request_open(&song)
    }

    /// Open the song of the job that is done, and dismiss its result. `None` without one.
    pub fn open_result(&mut self) -> Option<InfoRequest> {
        let song = OpenSong::from(self.result()?);
        self.dismiss_run();
        Some(self.open(song))
    }

    /// Read the open song again: after a job, a deletion or a cache cleanup, and to retry. `None`
    /// when no song is open or it is being deleted.
    pub fn reread_open(&mut self) -> Option<InfoRequest> {
        if self.open_use() == Some(SongUse::Deleting) {
            return None;
        }
        let song = self.open_song()?.clone();
        Some(self.request_open(&song))
    }

    fn request_open(&mut self, song: &OpenSong) -> InfoRequest {
        self.last_info_id += 1;
        let id = self.last_info_id;
        if let Some(open) = &mut self.open {
            open.request = id;
            // What is known stays until the answer, so that nothing flickers.
            if !matches!(open.state, Saved::Ready(_)) {
                open.state = Saved::Loading(song.name.clone());
            }
        }
        InfoRequest {
            id,
            params: SongsInfoParams {
                name: song.name.clone(),
                dir: Some(song.dir.clone()),
            },
        }
    }

    /// Nothing is open any more; what was typed on the Redo page is gone.
    pub fn close_open(&mut self) {
        self.open = None;
    }

    /// The sidecar answered `request`, or it couldn't be sent. Returns whether what is known of the
    /// open song changed: not when the answer came too late or says what is known already.
    pub fn finish_info(
        &mut self,
        request: InfoRequest,
        result: Result<SongsInfoResult, vopre_sidecar::Error>,
    ) -> bool {
        let InfoRequest { id, params } = request;
        let Some(open) = self.open.as_mut().filter(|open| open.request == id) else {
            return false;
        };
        let name = params.name;
        let state = match result {
            Ok(info) => Saved::Ready(SavedSong::new(name, info)),
            Err(err) => Saved::Failed {
                name,
                error: err.user_text(),
            },
        };
        open.request = 0;
        let changed = open.state != state;
        open.state = state;
        changed
    }

    // -- the open song ------------------------------------------------------------------

    pub fn open_song(&self) -> Option<&OpenSong> {
        self.open.as_ref().map(|open| &open.song)
    }

    /// What is known of the open song; [`Saved::None`] without one. Without any
    /// `SavedSong::preview` there is no audio left.
    pub fn open_state(&self) -> &Saved {
        self.open.as_ref().map_or(&Saved::None, |open| &open.state)
    }

    pub fn open_use(&self) -> Option<SongUse> {
        let song = self.open_song()?;
        if self.deleting.as_ref() == Some(song) {
            Some(SongUse::Deleting)
        } else if self.is_processing(song) {
            Some(SongUse::Processing)
        } else if let Some(cleaning) = &self.cleaning
            && cleaning.keep.as_ref() != Some(&song.name)
        {
            Some(SongUse::Cleaning)
        } else {
            None
        }
    }

    /// What the player on the song's page plays. Empty while something else needs the files.
    pub fn open_tracks(&self) -> &[PreviewTrack] {
        match self.open_state() {
            Saved::Ready(song) if self.open_use().is_none() => &song.preview,
            _ => &[],
        }
    }

    /// The open song as `songs.delete` wants it; `None` when it can't be deleted now or at all.
    pub fn open_to_delete(&self) -> Option<SongsDeleteParams> {
        let open = self.open.as_ref()?;
        match &open.state {
            Saved::Ready(song) if song.can_delete && self.can_delete_now() => {
                Some(SongsDeleteParams {
                    name: open.song.name.clone(),
                    dir: open.song.dir.clone(),
                })
            }
            _ => None,
        }
    }

    /// The job at work writes this song: from Start on for a redo, else once `job.progress` has
    /// named it.
    pub fn is_processing(&self, song: &OpenSong) -> bool {
        self.is_busy() && self.job().and_then(|job| job.song.as_ref()) == Some(song)
    }

    /// A job from `source` redoes the open song, so the player has to close it before the start.
    /// Any other song plays on.
    pub fn redoes_open(&self, source: &Source) -> bool {
        OpenSong::redone_by(source).is_some_and(|song| self.open_song() == Some(&song))
    }

    // -- the Redo page ------------------------------------------------------------------

    /// What was typed on the Redo page of the open song.
    pub fn redo_form(&self) -> Option<&RedoForm> {
        self.open.as_ref().map(|open| &open.redo)
    }

    /// Returns whether anything changed.
    pub fn edit_redo(&mut self, edit: impl FnOnce(&mut RedoForm)) -> bool {
        let Some(open) = &mut self.open else {
            return false;
        };
        let before = open.redo.clone();
        edit(&mut open.redo);
        let changed = open.redo != before;
        if changed {
            self.form_changed();
        }
        changed
    }

    // -- what a job or a deletion changes -----------------------------------------------

    /// The job at work has named the song it writes: what is known of it won't be true any more.
    pub(super) fn song_touched(&mut self, song: &OpenSong) {
        self.summaries.retain(|(of, _)| of != song);
        self.drop_open_request(song);
    }

    /// The answer to the request under way for `song` won't count.
    pub(super) fn drop_open_request(&mut self, song: &OpenSong) {
        if let Some(open) = self.open.as_mut().filter(|open| open.song == *song) {
            open.request = 0;
        }
    }

    /// The job that wrote `song` ended, so its page has to be read again.
    pub(super) fn song_written(&mut self, song: &OpenSong) {
        self.drop_open_request(song);
        // Without an engine nothing can be read: keep what is known.
        if !self.engine_stopped
            && let Some(open) = self.open.as_mut().filter(|open| open.song == *song)
        {
            open.state = Saved::Loading(song.name.clone());
        }
    }

    /// The song was deleted: its page closes and its result goes, those of others stay.
    pub(super) fn song_deleted(&mut self, deleted: &OpenSong) {
        self.summaries.retain(|(of, _)| of != deleted);
        if self.open_song() == Some(deleted) {
            self.close_open();
        }
        if self.result().map(OpenSong::from).as_ref() == Some(deleted) {
            self.dismiss_run();
        } else if let Some(job) = &mut self.job
            && matches!(job.params.source, Source::Song { .. })
        {
            job.song_gone |= job.song.as_ref() == Some(deleted);
        }
    }

    /// The summary of the last job of this session that wrote `song`.
    pub fn summary(&self, song: &OpenSong) -> Option<&Localized> {
        let mut all = self.summaries.iter();
        all.find(|(of, _)| of == song).map(|(_, text)| text)
    }

    // -- cleaning the cache -------------------------------------------------------------

    /// Returns whether the song cache may be cleaned now: no job, no deletion and no other cleanup
    /// is at work. The caller then has the player follow [`Self::open_tracks`], and passes the
    /// name of [`Self::open_song`] to `storage::auto_clean` for a [`Cleaning::Trim`].
    pub fn begin_cleaning(&mut self, how: Cleaning) -> bool {
        let start = self.can_delete_now();
        if start {
            let open = self.open_song().map(|song| song.name.clone());
            self.cleaning = Some(CleaningNow {
                keep: open.filter(|_| how == Cleaning::Trim),
            });
        }
        start
    }

    /// The cleanup ended. Read the open song again.
    pub fn finish_cleaning(&mut self) -> Option<InfoRequest> {
        self.cleaning = None;
        self.reread_open()
    }

    /// Nothing uses the songs' files, so they can be deleted.
    pub(super) fn can_delete_now(&self) -> bool {
        self.is_free() && self.cleaning.is_none()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::time::Instant;

    use serde_json::json;
    use vopre_protocol::{JobMode, JobProgress, SongsDeleteResult};
    use vopre_sidecar::{Error, RequestId};

    use super::super::start::StartPage;
    use super::super::tests::{catalog, delete_params, model, result, rpc, url_form, with_midi};
    use super::super::{JobForm, JobKind, Run};
    use super::*;

    pub(in crate::job) fn song(name: &str, dir: &str) -> OpenSong {
        OpenSong {
            name: name.into(),
            dir: dir.into(),
        }
    }

    fn demo() -> OpenSong {
        song("Demo", "songs/Demo")
    }

    pub(in crate::job) fn info() -> SongsInfoResult {
        serde_json::from_value(json!({
            "dir": "songs/Demo", "bpm": "70", "can_delete": true, "can_redo": true,
            "has_midi": true, "has_main_midi": true, "has_backing_midi": false,
            "lead_in_sec": 0.5, "key": {"en": "A Minor"}, "backing_voices": 2,
            "preview": [{"kind": "original", "path": "o.wav", "lead_in_sec": 0.5}]
        }))
        .unwrap()
    }

    pub(in crate::job) fn opened(mut job: JobModel, song: OpenSong) -> JobModel {
        let request = job.open(song);
        assert!(job.finish_info(request, Ok(info())));
        job
    }

    /// A new song from a link is being separated.
    fn separate(job: &mut JobModel) {
        let page = StartPage::Create(JobMode::Separate);
        let params = job.page_params(page, &catalog(), &url_form()).unwrap();
        let _ = job.begin_job(&catalog(), &params, false).unwrap();
        job.begin_run(RequestId(7), &params, Instant::now());
    }

    fn named(job: &mut JobModel, song: &OpenSong) {
        let progress: JobProgress = serde_json::from_value(json!({
            "request": 7, "stage": "probe_source", "fraction": 0.0,
            "song": song.name, "song_dir": song.dir
        }))
        .unwrap();
        assert!(job.on_progress(&progress, Instant::now()));
    }

    fn done(job: &mut JobModel) {
        assert_eq!(job.finish_run(Ok(result()), false, Instant::now()), None);
    }

    #[test]
    fn the_folder_tells_songs_with_one_name_apart() {
        let mut job = model();
        let request = job.open(demo());
        assert_eq!(request.params.dir.as_deref(), Some(Path::new("songs/Demo")));
        assert_ne!(demo(), song("Demo", "other/Demo"));
        assert_eq!(
            demo() == song("Demo", "SONGS/demo"),
            cfg!(windows),
            "only Windows ignores the case"
        );

        // The other song of that name is opened before the answer comes.
        let other = job.open(song("Demo", "other/Demo"));
        assert!(!job.finish_info(request, Ok(info())), "too late");
        assert_eq!(job.open_state(), &Saved::Loading("Demo".into()));
        assert!(job.finish_info(other, Ok(info())));
        let Saved::Ready(ready) = job.open_state() else {
            panic!("expected the song");
        };
        assert!(ready.can_redo && ready.has_main_midi && !ready.has_backing_midi);
        assert_eq!(
            (ready.lead_in_sec, ready.backing_voices),
            (Some(0.5), Some(2))
        );
        assert_eq!(job.open_tracks().len(), 1);
    }

    #[test]
    fn late_answers_and_failures() {
        let mut job = opened(model(), demo());
        let first = job.reread_open().unwrap();
        let second = job.reread_open().unwrap();
        assert!(!job.finish_info(first, Err(Error::Timeout)));
        assert_eq!(job.open_tracks().len(), 1, "known until the answer");
        assert!(!job.finish_info(second, Ok(info())), "nothing new");
        let request = job.reread_open().unwrap();
        let mut faster = info();
        faster.bpm = "140".into();
        assert!(job.finish_info(request, Ok(faster)));
        assert!(matches!(job.open_state(), Saved::Ready(song) if song.bpm == "140"));

        let request = job.reread_open().unwrap();
        assert!(job.finish_info(request, Err(rpc(-32602, json!(null)))));
        assert!(matches!(job.open_state(), Saved::Failed { error, .. } if error == "boom"));
        assert_eq!(job.open_to_delete(), None);
        let retry = job.reread_open().unwrap();
        assert_eq!(job.open_state(), &Saved::Loading("Demo".into()));
        job.close_open();
        assert!(!job.finish_info(retry, Ok(info())), "closed meanwhile");
        assert_eq!(job.open_state(), &Saved::None);
        assert_eq!(job.reread_open(), None);
    }

    #[test]
    fn a_job_that_ends_badly_leaves_the_open_song_alone() {
        let ends: [fn(&mut JobModel); 4] = [
            |job| job.request_failed(&Error::Timeout),
            |job| {
                job.begin_download(vec!["a".into()]);
                job.download_failed(std::io::Error::other("disk full").into());
            },
            |job| {
                separate(job);
                let cancelled = Error::Cancelled { data: None };
                job.finish_run(Err(cancelled), false, Instant::now());
            },
            |job| {
                separate(job);
                assert!(job.engine_exited());
            },
        ];
        for end in ends {
            let mut job = opened(model(), demo());
            end(&mut job);
            assert_eq!(job.open_tracks().len(), 1);
            assert!(matches!(job.run(), Run::Failed(_) | Run::Cancelled { .. }));
        }
    }

    #[test]
    fn a_job_ends_while_another_song_is_open() {
        let mut job = opened(model(), song("Other", "songs/Other"));
        separate(&mut job);
        named(&mut job, &demo());
        assert_eq!(job.open_use(), None);
        assert_eq!(job.open_tracks().len(), 1, "it plays on");
        // Songs can be opened during a job.
        let request = job.open(song("Third", "songs/Third"));
        assert!(job.finish_info(request, Ok(info())));
        done(&mut job);
        assert_eq!(job.open_song().unwrap().name, "Third");
        assert!(matches!(job.open_state(), Saved::Ready(_)));
        assert!(matches!(job.run(), Run::Done { .. }), "the result is kept");

        assert!(job.open_result().is_some());
        assert_eq!(job.open_song(), Some(&demo()));
        assert!(matches!(job.run(), Run::Idle), "opening it dismisses it");
        assert!(job.open_result().is_none());
    }

    #[test]
    fn the_same_source_is_separated_while_its_song_is_open() {
        let mut job = opened(model(), demo());
        separate(&mut job);
        assert_eq!(job.open_tracks().len(), 1, "the song isn't known yet");
        let late = job.reread_open().unwrap();
        named(&mut job, &demo());
        assert_eq!(job.open_use(), Some(SongUse::Processing));
        assert!(job.open_tracks().is_empty());
        assert!(!job.finish_info(late, Ok(info())), "from before the job");

        // Read during the job: no more true once it ends.
        let late = job.reread_open().unwrap();
        done(&mut job);
        assert!(!job.finish_info(late, Ok(info())));
        assert_eq!(job.open_use(), None);
        assert_eq!(job.open_state(), &Saved::Loading("Demo".into()));
        let request = job.reread_open().unwrap();
        assert!(job.finish_info(request, Ok(info())));
        assert_eq!(job.open_tracks().len(), 1);
    }

    #[test]
    fn a_redo_closes_the_files_at_start() {
        let mut job = opened(with_midi(model()), demo());
        job.missing.insert("mbr.ckpt".into());
        let page = StartPage::Redo(JobMode::Separate);
        let params = job
            .page_params(page, &catalog(), &JobForm::default())
            .unwrap();
        let _ = job.begin_job(&catalog(), &params, false).unwrap();
        assert!(matches!(job.run(), Run::Downloading { .. }));
        assert_eq!(job.open_use(), Some(SongUse::Processing));
        job.download_failed(vopre_env::Error::Cancelled);
        assert_eq!(job.open_use(), None);
        assert!(job.reread_open().is_some());

        // The engine is gone, so the page keeps what it knows.
        let mut job = opened(with_midi(model()), demo());
        let _ = job.begin_job(&catalog(), &params, false).unwrap();
        job.begin_run(RequestId(7), &params, Instant::now());
        assert!(job.engine_exited());
        assert_eq!(job.open_tracks().len(), 1);
    }

    #[test]
    fn trying_again_closes_the_player_only_for_the_open_song() {
        let mut job = opened(with_midi(model()), demo());
        let page = StartPage::Redo(JobMode::Separate);
        let params = job
            .page_params(page, &catalog(), &JobForm::default())
            .unwrap();
        let _ = job.begin_job(&catalog(), &params, false).unwrap();
        job.begin_run(RequestId(7), &params, Instant::now());
        job.finish_run(Err(Error::Timeout), false, Instant::now());
        let again = job.try_again_params().unwrap();
        assert!(job.redoes_open(&again.source));

        // Another song is open by now, even one of the same name: it plays on through the start.
        for other in [song("Other", "songs/Other"), song("Demo", "other/Demo")] {
            let mut job = opened(model(), other);
            assert!(!job.redoes_open(&again.source));
            let _ = job.begin_job(&catalog(), &again, false).unwrap();
            job.begin_run(RequestId(8), &again, Instant::now());
            assert_eq!(job.open_tracks().len(), 1);
        }
        assert!(!model().redoes_open(&again.source), "no song is open");
        assert!(!job.redoes_open(&Source::Url("https://x".into())));
    }

    #[test]
    fn deleting_the_open_song_closes_its_page() {
        let mut job = opened(model(), demo());
        let late = job.reread_open().unwrap();
        let params = job.open_to_delete().unwrap();
        assert_eq!(params.dir, Path::new("songs/Demo"));
        assert!(job.begin_delete_song(&params));
        assert_eq!(job.open_use(), Some(SongUse::Deleting));
        assert!(job.open_tracks().is_empty());
        assert_eq!(job.open_to_delete(), None);
        assert_eq!(job.reread_open(), None);
        assert!(!job.finish_info(late, Ok(info())));

        // Refused: the page is as it was.
        assert!(job.finish_delete(Err(Error::Timeout)).is_err());
        assert_eq!(job.open_tracks().len(), 1);

        assert!(job.begin_delete_song(&params));
        assert_eq!(
            job.finish_delete(Ok(SongsDeleteResult { kept: Vec::new() })),
            Ok(0)
        );
        assert_eq!(job.open_song(), None);
    }

    #[test]
    fn deleting_leaves_the_other_song_of_that_name_alone() {
        let mut job = model();
        separate(&mut job);
        done(&mut job);
        let mut job = opened(job, song("Demo", "other/Demo"));
        let other = job.open_to_delete().unwrap();
        assert!(job.begin_delete_song(&other));
        // Another page is opened meanwhile.
        let _ = job.open(demo());
        let deleted = || Ok(SongsDeleteResult { kept: Vec::new() });
        assert_eq!(job.finish_delete(deleted()), Ok(0));
        assert_eq!(job.open_song(), Some(&demo()));
        assert!(matches!(job.run(), Run::Done { .. }));
        assert!(job.summary(&demo()).is_some());

        assert!(job.begin_delete_song(&delete_params()));
        assert_eq!(job.finish_delete(deleted()), Ok(0));
        assert_eq!(job.open_song(), None);
        assert!(matches!(job.run(), Run::Idle));
        assert!(job.summary(&demo()).is_none());
    }

    #[test]
    fn a_song_that_cannot_be_deleted_is_not_offered() {
        let mut job = opened(model(), demo());
        separate(&mut job);
        assert_eq!(job.open_to_delete(), None, "a job runs");
        done(&mut job);
        let request = job.reread_open().unwrap();
        let mut old = info();
        old.can_delete = false;
        job.finish_info(request, Ok(old));
        assert_eq!(job.open_to_delete(), None);
    }

    #[test]
    fn summaries_last_until_the_song_is_processed_again() {
        let mut job = model();
        separate(&mut job);
        done(&mut job);
        assert!(job.summary(&demo()).is_some());
        assert!(job.summary(&song("Demo", "other/Demo")).is_none());
        separate(&mut job);
        assert!(job.summary(&demo()).is_some(), "it could be another song");
        named(&mut job, &demo());
        assert!(job.summary(&demo()).is_none());
    }

    #[test]
    fn a_trim_keeps_the_open_song_and_clearing_closes_it() {
        let mut job = opened(model(), demo());
        assert!(job.begin_cleaning(Cleaning::Trim));
        assert!(!job.begin_cleaning(Cleaning::Clear), "one at a time");
        assert_eq!(job.open_tracks().len(), 1);
        assert_eq!(job.open_to_delete(), None);
        assert!(!job.begin_delete_song(&delete_params()));
        // Opened too late for the trim to know.
        let request = job.open(song("Other", "songs/Other"));
        job.finish_info(request, Ok(info()));
        assert_eq!(job.open_use(), Some(SongUse::Cleaning));
        assert!(job.finish_cleaning().is_some());
        assert_eq!(job.open_tracks().len(), 1);

        assert!(job.begin_cleaning(Cleaning::Clear));
        assert!(job.open_tracks().is_empty());
        assert!(job.finish_cleaning().is_some());

        separate(&mut job);
        assert!(!job.begin_cleaning(Cleaning::Trim), "a job runs");
    }

    #[test]
    fn the_redo_form_belongs_to_its_song() {
        let mut job = model();
        assert!(!job.edit_redo(|redo| redo.bpm = 90.0), "no song is open");
        let mut job = opened(job, demo());
        assert!(job.edit_redo(|redo| redo.bpm = 90.0));
        assert!(!job.edit_redo(|redo| redo.bpm = 90.0));
        let _ = job.open(demo());
        assert_eq!(job.redo_form().unwrap().bpm, 90.0);
        let _ = job.open(song("Demo", "other/Demo"));
        assert_eq!(job.redo_form(), Some(&RedoForm::default()));
    }

    #[test]
    fn a_job_knows_its_song_as_soon_as_it_can() {
        let mut job = model();
        separate(&mut job);
        assert_eq!(job.job().unwrap().kind(), JobKind::New);
        assert_eq!(job.job().unwrap().song, None);
        named(&mut job, &demo());
        assert_eq!(job.job().unwrap().song, Some(demo()));
    }
}
