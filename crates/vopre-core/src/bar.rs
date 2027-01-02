//! What the bar at the bottom of the window shows, worked out from the job, the model library, the
//! page and the form. Nothing is stored here.

use std::time::{Duration, Instant};

use vopre_protocol::{ExportFormat, JobMode, JobRunParams, ModelCatalog, SepMode, Source, Stage};

use crate::job::{
    JobError, JobForm, JobKind, JobModel, JobTitle, MissingModels, OpenSong, Run, StartBlocker,
    StartPage,
};
use crate::library::{DownloadOutcome, DownloadProgress, Library};

/// Everything the bar depends on.
#[derive(Clone, Copy)]
pub struct BarInput<'a> {
    pub job: &'a JobModel,
    /// `None` until the Models page was opened.
    pub library: Option<&'a Library>,
    /// The models are being changed, by the library or by Settings.
    pub library_busy: bool,
    pub catalog: &'a ModelCatalog,
    /// The page that shows, if it has a Start button.
    pub page: Option<StartPage>,
    /// The page of the open song shows.
    pub on_song_page: bool,
    /// The Create form.
    pub form: &'a JobForm,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BarState {
    /// No bar.
    Nothing,
    /// Start can be pressed. A link or file that is no good is told then.
    Ready(Ready),
    /// A Create page without a song.
    NoSong,
    Blocked(StartBlocker),
    /// The models a job needs.
    Downloading {
        job: Option<BarJob>,
        /// The current one.
        what: String,
        done: u64,
        /// 0: not known.
        total: u64,
    },
    Running(Running),
    Cancelling {
        job: Option<BarJob>,
        /// It was still downloading models; else the current step finishes first.
        download: bool,
    },
    Done {
        job: Option<BarJob>,
        /// "Open song" is offered: not on the page of that very song.
        can_open: bool,
        took: Duration,
        reused_stems: bool,
    },
    Failed {
        job: Option<BarJob>,
        error: JobError,
        /// "Try again" is offered.
        can_retry: bool,
    },
    Cancelled {
        job: Option<BarJob>,
        /// The step it got to.
        after: Option<Stage>,
        /// It was still downloading models.
        download: bool,
        can_retry: bool,
    },
    LibraryDownload(DownloadProgress),
    LibraryEnded(DownloadOutcome),
}

/// Which job the bar is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarJob {
    pub kind: JobKind,
    pub mode: JobMode,
    /// The title from the result once there is one.
    pub title: JobTitle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Running {
    pub job: Option<BarJob>,
    pub stage: Option<Stage>,
    /// Which step it is on, counted from 1, and how many there are.
    pub step: Option<(usize, usize)>,
    /// Of the whole job, 0 to 1.
    pub fraction: f64,
    pub started: Instant,
}

/// What Start would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    pub title: JobTitle,
    pub makes: Vec<Output>,
    /// `None` for a redo, which separates nothing.
    pub quality: Option<SepMode>,
    /// What has to be downloaded first.
    pub missing: MissingModels,
}

/// Something a job makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    Stems,
    Duet,
    BackingTrack,
    Midi,
    Lyrics,
    /// A project for a DAW.
    Project,
    Score,
    Video,
}

/// The most pressing of: the job at work, the library's download, how the job or the download
/// ended (the newer first; the other shows once that was dismissed), and Start.
pub fn bar_state(input: BarInput<'_>) -> BarState {
    let BarInput { job, library, .. } = input;
    if let Some(at_work) = at_work(job) {
        return at_work;
    }
    if let Some(progress) = library.and_then(Library::download_progress) {
        return BarState::LibraryDownload(progress);
    }
    // On the pages with Start a result gives way once the form changes.
    let (shows_run, shows_download) = match input.page {
        None => (true, true),
        Some(StartPage::Create(_)) => (job.run_result_is_fresh(), job.download_result_is_fresh()),
        Some(StartPage::Redo(mode)) => (
            job.run_result_is_fresh() && job.last_was_redo_of_open(mode),
            false,
        ),
    };
    let run = shows_run.then(|| ended(job, input.on_song_page)).flatten();
    let download = library
        .and_then(Library::outcome)
        .filter(|_| shows_download)
        .map(|outcome| BarState::LibraryEnded(outcome.clone()));
    let newest = if job.download_ended_last() {
        download.or(run)
    } else {
        run.or(download)
    };
    if let Some(ended) = newest {
        return ended;
    }
    match input.page {
        Some(page) => start(input, page),
        None => BarState::Nothing,
    }
}

fn at_work(job: &JobModel) -> Option<BarState> {
    let about = bar_job(job);
    Some(match job.run() {
        Run::Downloading { cancel, .. } if cancel.is_cancelled() => BarState::Cancelling {
            job: about,
            download: true,
        },
        Run::Downloading {
            what, done, total, ..
        } => BarState::Downloading {
            job: about,
            what: what.clone(),
            done: *done,
            total: *total,
        },
        Run::Running {
            cancelling: true, ..
        } => BarState::Cancelling {
            job: about,
            download: false,
        },
        Run::Running {
            stage,
            fraction,
            steps,
            started,
            ..
        } => BarState::Running(Running {
            job: about,
            stage: *stage,
            step: steps.current_ix().map(|ix| (ix + 1, steps.len())),
            fraction: *fraction,
            started: *started,
        }),
        _ => return None,
    })
}

fn ended(job: &JobModel, on_song_page: bool) -> Option<BarState> {
    let about = bar_job(job);
    let can_retry = job.try_again_params().is_some();
    Some(match job.run() {
        Run::Done { result, elapsed } => BarState::Done {
            job: about.map(|about| BarJob {
                title: JobTitle::Name(result.song.clone()),
                ..about
            }),
            can_open: !on_song_page || job.open_song() != Some(&OpenSong::from(&**result)),
            took: *elapsed,
            reused_stems: result.reused_stems,
        },
        Run::Failed(error) => BarState::Failed {
            job: about,
            error: error.clone(),
            can_retry,
        },
        Run::Cancelled { after, download } => BarState::Cancelled {
            job: about,
            after: *after,
            download: *download,
            can_retry,
        },
        _ => return None,
    })
}

fn bar_job(job: &JobModel) -> Option<BarJob> {
    job.job().map(|job| BarJob {
        kind: job.kind(),
        mode: job.params.mode,
        title: job.title(),
    })
}

fn start(input: BarInput<'_>, page: StartPage) -> BarState {
    let BarInput { job, catalog, .. } = input;
    if let Some(blocker) = job.page_blocker(page, catalog, input.library_busy) {
        return BarState::Blocked(blocker);
    }
    let Some(params) = job.draft_params(page, catalog, input.form) else {
        return BarState::NoSong;
    };
    let redo = matches!(params.source, Source::Song { .. });
    BarState::Ready(Ready {
        title: (&params.source).into(),
        makes: outputs(&params),
        quality: (!redo).then_some(params.sep_mode),
        missing: job.missing_for(catalog, &params),
    })
}

/// What a job with `params` makes. The stems of a redo aren't new, so they don't count.
fn outputs(params: &JobRunParams) -> Vec<Output> {
    let formats = &params.midi.export_formats;
    let project = [ExportFormat::Dawproject, ExportFormat::Rpp];
    let separate = params.mode == JobMode::Separate;
    let redo = matches!(params.source, Source::Song { .. });
    [
        (separate && !redo, Output::Stems),
        (params.duet.is_some(), Output::Duet),
        (!separate, Output::BackingTrack),
        (
            params.run_main_midi || params.run_backing_midi,
            Output::Midi,
        ),
        (params.lyric.is_some(), Output::Lyrics),
        (
            separate && formats.iter().any(|f| project.contains(f)),
            Output::Project,
        ),
        (
            separate && formats.contains(&ExportFormat::Musicxml),
            Output::Score,
        ),
        (params.keep_video, Output::Video),
    ]
    .into_iter()
    .filter_map(|(made, output)| made.then_some(output))
    .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use vopre_env::Progress;
    use vopre_protocol::{JobProgress, JobResult};
    use vopre_sidecar::{Error, RequestId};

    use super::*;
    use crate::job::Cleaning;
    use crate::library::Enqueued;
    use crate::settings::{JobOptions, SepMethod};

    const STEMS: Option<StartPage> = Some(StartPage::Create(JobMode::Separate));
    const MMO: Option<StartPage> = Some(StartPage::Create(JobMode::Mmo));
    const REDO: Option<StartPage> = Some(StartPage::Redo(JobMode::Separate));
    const REDO_MMO: Option<StartPage> = Some(StartPage::Redo(JobMode::Mmo));

    fn catalog() -> ModelCatalog {
        serde_json::from_value(json!({
            "sep_modes": {"balanced": ["a", "b"]},
            "dereverb_tiers": {"balanced": {"balanced": "d", "heavy": "d"}},
            "game_sizes": {}, "shared": ["audio-separator:lists"], "models": {},
            "separators": {
                "a": {"name": "Alpha", "arch": "MDX", "stems": [], "sdr": {}, "steps": ["vocals"]},
                "b": {"name": "Beta", "arch": "MDX", "stems": [], "sdr": {}, "steps": ["karaoke"]}
            }
        }))
        .unwrap()
    }

    /// The app in small: what [`bar_state`] looks at.
    struct App {
        job: JobModel,
        library: Library,
        form: JobForm,
        catalog: ModelCatalog,
    }

    impl App {
        fn new() -> Self {
            let catalog = catalog();
            Self {
                job: JobModel::new(JobOptions::default(), true, 100),
                library: Library::from_catalog(&catalog),
                form: JobForm::default(),
                catalog,
            }
        }

        fn with_link() -> Self {
            let mut app = Self::new();
            app.form.url = "https://youtu.be/abc".into();
            app
        }

        fn bar(&self, page: Option<StartPage>) -> BarState {
            bar_state(BarInput {
                job: &self.job,
                library: Some(&self.library),
                library_busy: self.library.download.is_some() || self.library.deleting.is_some(),
                catalog: &self.catalog,
                page,
                on_song_page: false,
                form: &self.form,
            })
        }

        fn bar_on_song_page(&self) -> BarState {
            bar_state(BarInput {
                job: &self.job,
                library: None,
                library_busy: false,
                catalog: &self.catalog,
                page: None,
                on_song_page: true,
                form: &self.form,
            })
        }

        fn open(&mut self, name: &str) {
            let request = self.job.open(song(name));
            let info = serde_json::from_value(json!({
                "dir": format!("songs/{name}"), "bpm": "70", "can_delete": true,
                "can_redo": true, "has_midi": true, "has_main_midi": true, "preview": []
            }));
            assert!(self.job.finish_info(request, Ok(info.unwrap())));
        }

        fn start(&mut self, page: Option<StartPage>) {
            let params = self
                .job
                .page_params(page.unwrap(), &self.catalog, &self.form)
                .unwrap();
            self.send(&params);
        }

        fn send(&mut self, params: &JobRunParams) {
            let first = self.job.begin_job(&self.catalog, params, false).unwrap();
            if matches!(first, crate::job::FirstStep::Run) {
                self.job.begin_run(RequestId(7), params, Instant::now());
            }
        }

        fn finish(&mut self, result: Result<JobResult, Error>) {
            assert_eq!(self.job.finish_run(result, false, Instant::now()), None);
        }

        /// A download of the library ends well. The job model hears of it first.
        fn end_download(&mut self) {
            self.job.library_download_ended();
            self.library.finish_download(Ok(()));
        }
    }

    fn song(name: &str) -> OpenSong {
        OpenSong {
            name: name.into(),
            dir: format!("songs/{name}").into(),
        }
    }

    fn result() -> JobResult {
        serde_json::from_value(json!({
            "song": "Demo", "song_dir": "songs/Demo", "reused_stems": true,
            "summary_md": {}, "key": {}, "stems": {}, "midi": {}
        }))
        .unwrap()
    }

    fn is_ready(state: &BarState) -> bool {
        matches!(state, BarState::Ready(_))
    }

    #[test]
    fn nothing_chosen_and_ready() {
        let mut app = App::new();
        assert_eq!(app.bar(None), BarState::Nothing);
        assert_eq!(app.bar(STEMS), BarState::NoSong);
        assert_eq!(app.bar(MMO), BarState::NoSong);
        // Whether the file is there is looked at when Start is pressed.
        app.job.pick_file("gone/My song.wav".into()).unwrap();
        app.job.missing.insert("a".into());
        app.job.known_sizes.insert("a".into(), 24);
        let ready = Ready {
            title: JobTitle::Name("My song".into()),
            makes: vec![Output::Stems],
            quality: Some(SepMode::Balanced),
            missing: MissingModels {
                ids: vec!["a".into()],
                bytes: 24,
                unknown: 0,
            },
        };
        assert_eq!(app.bar(STEMS), BarState::Ready(ready.clone()));
        let makes = vec![Output::BackingTrack];
        assert_eq!(app.bar(MMO), BarState::Ready(Ready { makes, ..ready }));
        assert_eq!(app.bar(None), BarState::Nothing);

        assert!(app.job.clear_file());
        assert_eq!(app.bar(STEMS), BarState::NoSong);
        app.form.url = "not a link".into();
        assert!(is_ready(&app.bar(STEMS)), "told when Start is pressed");
        app.form.inst_url = "not a link".into();
        assert!(is_ready(&app.bar(STEMS)), "so is a bad instrumental");
    }

    #[test]
    fn ready_says_what_will_be_made() {
        let mut app = App::with_link();
        app.job.edit_options(|o| {
            o.method = SepMethod::Manual;
            o.midi_enabled = true;
            o.run_main_midi = true;
            o.lyric_enabled = true;
            o.rpp = true;
            o.musicxml = true;
            o.keep_video = true;
        });
        app.open("Demo");
        let ready = |page| match app.bar(page) {
            BarState::Ready(ready) => ready,
            other => panic!("expected Ready, not {other:?}"),
        };
        use Output::{Lyrics, Midi, Project, Score, Stems, Video};
        let all = [Stems, Midi, Lyrics, Project, Score, Video];
        assert_eq!(ready(STEMS).makes, all);
        assert_eq!(ready(STEMS).quality, Some(SepMode::Custom));
        assert_eq!(ready(STEMS).title, JobTitle::Link);
        assert_eq!(ready(MMO).makes, [Output::BackingTrack, Video]);
        assert_eq!(ready(REDO).makes, [Midi, Lyrics, Project, Score]);
        assert_eq!(ready(REDO).quality, None);
        assert_eq!(ready(REDO).title, JobTitle::Name("Demo".into()));
    }

    #[test]
    fn blocked_comes_before_no_song() {
        let mut app = App::new();
        assert!(app.job.begin_cleaning(Cleaning::Trim));
        let blocked = BarState::Blocked(StartBlocker::CleaningCache);
        assert_eq!(app.bar(STEMS), blocked);
        assert_eq!(app.bar(None), BarState::Nothing);
        let _ = app.job.finish_cleaning();
        // Settings deletes a model: no download to show.
        app.library.deleting = Some("a".into());
        let blocked = BarState::Blocked(StartBlocker::LibraryBusy);
        assert_eq!(app.bar(STEMS), blocked);
        let blocked = BarState::Blocked(StartBlocker::SongNotRead);
        app.library.deleting = None;
        assert_eq!(app.bar(REDO), blocked);
    }

    #[test]
    fn a_job_shows_on_every_page_from_start_to_end() {
        let mut app = App::with_link();
        app.job.missing.insert("a".into());
        app.start(STEMS);
        let about = Some(BarJob {
            kind: JobKind::New,
            mode: JobMode::Separate,
            title: JobTitle::Link,
        });
        app.job.on_download_progress(vec![Progress::Download {
            what: "Alpha".into(),
            done: 5,
            total: 10,
        }]);
        let downloading = BarState::Downloading {
            job: about.clone(),
            what: "Alpha".into(),
            done: 5,
            total: 10,
        };
        for page in [None, STEMS, MMO, REDO] {
            assert_eq!(app.bar(page), downloading);
        }
        app.job.cancel();
        let cancelling = |download| BarState::Cancelling {
            job: about.clone(),
            download,
        };
        assert_eq!(app.bar(None), cancelling(true));
        let stopped = Err(vopre_env::Error::Cancelled);
        assert!(!app.job.finish_download(stopped));
        let cancelled = |after, download| BarState::Cancelled {
            job: about.clone(),
            after,
            download,
            can_retry: true,
        };
        assert_eq!(app.bar(None), cancelled(None, true));

        app.job.missing.clear();
        app.start(STEMS);
        let progress: JobProgress = serde_json::from_value(json!({
            "request": 7, "stage": "sep_vocals", "fraction": 0.25
        }))
        .unwrap();
        app.job.on_progress(&progress, Instant::now());
        for page in [None, STEMS, MMO, REDO] {
            let BarState::Running(running) = app.bar(page) else {
                panic!("expected a running job");
            };
            assert_eq!(running.job, about);
            assert_eq!(running.stage, Some(Stage::SepVocals));
            assert_eq!(running.step, Some((3, 8)));
            assert_eq!(running.fraction, 0.25);
        }
        app.job.cancel();
        assert_eq!(app.bar(None), cancelling(false));
        app.finish(Err(Error::Cancelled { data: None }));
        assert_eq!(app.bar(None), cancelled(Some(Stage::SepVocals), false));

        app.start(STEMS);
        app.finish(Err(Error::Busy));
        assert_eq!(
            app.bar(None),
            BarState::Failed {
                job: about.clone(),
                error: JobError::Busy,
                can_retry: true
            }
        );

        app.start(STEMS);
        app.finish(Ok(result()));
        let BarState::Done {
            job,
            can_open,
            reused_stems,
            ..
        } = app.bar(None)
        else {
            panic!("expected a result");
        };
        assert_eq!(job.unwrap().title, JobTitle::Name("Demo".into()));
        assert!(can_open && reused_stems);
        assert!(app.job.dismiss_run());
        assert_eq!(app.bar(None), BarState::Nothing);
        assert!(is_ready(&app.bar(STEMS)));
    }

    #[test]
    fn a_result_gives_way_to_a_change_in_the_form() {
        let done = |state: &BarState| matches!(state, BarState::Done { .. });
        let mut app = App::with_link();
        app.start(STEMS);
        // Set up for the next song meanwhile: the result still shows first.
        app.job.edit_options(|o| o.rpp = true);
        app.finish(Ok(result()));
        assert!(done(&app.bar(STEMS)) && done(&app.bar(MMO)));
        // No job depends on these.
        app.job.edit_options(|o| o.preview_volume = 10);
        app.job.set_compute(false, 50);
        assert!(done(&app.bar(STEMS)));

        app.job.edit_options(|o| o.rpp = false);
        assert!(is_ready(&app.bar(STEMS)));
        assert!(done(&app.bar(None)), "still there on the other pages");

        app.start(STEMS);
        app.finish(Ok(result()));
        assert!(done(&app.bar(STEMS)));
        app.job.form_changed();
        assert!(is_ready(&app.bar(STEMS)), "another link was typed");
        app.start(STEMS);
        app.finish(Ok(result()));
        assert!(app.job.pick_file("next.wav".into()).is_ok());
        assert!(is_ready(&app.bar(STEMS)));
    }

    #[test]
    fn redo_shows_only_its_own_result() {
        let done = |state: &BarState| matches!(state, BarState::Done { .. });
        let mut app = App::with_link();
        app.job.edit_options(|o| {
            o.midi_enabled = true;
            o.run_main_midi = true;
        });
        app.open("Demo");
        app.start(STEMS);
        app.finish(Ok(result()));
        app.open("Demo");
        assert!(is_ready(&app.bar(REDO)), "that was a new song");
        assert!(done(&app.bar(STEMS)));

        app.start(REDO);
        app.finish(Ok(result()));
        app.open("Demo");
        assert!(done(&app.bar(REDO)));
        assert!(is_ready(&app.bar(REDO_MMO)));
        app.open("Other");
        assert!(is_ready(&app.bar(REDO)), "another song");
        app.open("Demo");
        assert!(done(&app.bar(REDO)));
        app.job.edit_redo(|redo| redo.bpm = 90.0);
        assert!(is_ready(&app.bar(REDO)));

        let params = app.job.open_tempo_params(&app.catalog, 140.0).unwrap();
        app.send(&params);
        app.finish(Ok(result()));
        app.open("Demo");
        assert!(is_ready(&app.bar(REDO)), "that was a tempo button");
        assert!(done(&app.bar(None)));
    }

    #[test]
    fn a_song_is_not_offered_on_its_own_page() {
        let can_open = |state| match state {
            BarState::Done { can_open, .. } => can_open,
            other => panic!("expected a result, not {other:?}"),
        };
        let mut app = App::with_link();
        app.start(STEMS);
        app.finish(Ok(result()));
        app.open("Other");
        assert!(can_open(app.bar_on_song_page()), "another song");
        app.open("Demo");
        assert!(!can_open(app.bar_on_song_page()));
        assert!(can_open(app.bar(None)), "from the other pages");
    }

    #[test]
    fn the_order_when_several_apply() {
        let mut app = App::with_link();
        app.start(STEMS);
        app.finish(Err(Error::Busy));
        // The library's download goes before how the job ended, on every page.
        let Enqueued::Start(..) = app.library.enqueue("a", false) else {
            panic!("expected a download");
        };
        for page in [None, STEMS, REDO] {
            let BarState::LibraryDownload(progress) = app.bar(page) else {
                panic!("expected the download");
            };
            assert_eq!((progress.number, progress.total), (1, 1));
        }
        app.end_download();
        // Then how the download ended, as that is newer, then how the job did, then Start.
        let ended = BarState::LibraryEnded(DownloadOutcome::Installed);
        assert_eq!(app.bar(None), ended);
        assert_eq!(app.bar(STEMS), ended);
        assert_ne!(app.bar(REDO), ended);
        app.job.form_changed();
        assert!(is_ready(&app.bar(STEMS)));
        app.library.dismiss_outcome();
        assert!(matches!(app.bar(None), BarState::Failed { .. }));
        assert!(app.job.dismiss_run());
        assert_eq!(app.bar(None), BarState::Nothing);

        // A job at work goes before all of them.
        app.library.finish_download(Ok(()));
        app.start(STEMS);
        assert!(matches!(app.bar(None), BarState::Running(_)));
        let _ = app.library.enqueue("b", false);
        assert!(matches!(app.bar(None), BarState::Running(_)));
    }

    #[test]
    fn the_newer_of_two_results_shows_first() {
        let failed = |state: &BarState| matches!(state, BarState::Failed { .. });
        let downloaded = BarState::LibraryEnded(DownloadOutcome::Installed);
        let mut app = App::with_link();
        app.job.edit_options(|o| {
            o.midi_enabled = true;
            o.run_main_midi = true;
        });
        app.open("Demo");
        // The form isn't changed in between.
        app.start(REDO);
        app.finish(Err(Error::Busy));
        app.open("Demo");
        app.end_download();
        for page in [None, STEMS, MMO] {
            assert_eq!(app.bar(page), downloaded);
        }
        assert!(failed(&app.bar(REDO)), "no downloads there");
        app.library.dismiss_outcome();
        for page in [None, STEMS, REDO] {
            assert!(failed(&app.bar(page)), "the older one is still there");
        }

        // The other way round.
        app.end_download();
        app.start(STEMS);
        app.finish(Err(Error::Busy));
        assert!(failed(&app.bar(None)) && failed(&app.bar(STEMS)));
        assert!(app.job.dismiss_run());
        assert_eq!(app.bar(None), downloaded);
        assert_eq!(app.bar(STEMS), downloaded);

        // A change in the form is newer than both.
        app.start(STEMS);
        app.finish(Err(Error::Busy));
        app.end_download();
        app.job.form_changed();
        assert!(is_ready(&app.bar(STEMS)));
        assert_eq!(app.bar(None), downloaded);
    }

    #[test]
    fn a_retry_waits_for_the_cleanup_after_the_job() {
        let mut app = App::with_link();
        app.start(STEMS);
        app.finish(Err(Error::Busy));
        let failed = app.bar(None);
        assert!(app.job.begin_cleaning(Cleaning::Trim));
        let params = app.job.try_again_params().expect("still offered");
        let cleaning = Some(StartBlocker::CleaningCache);
        assert_eq!(app.job.work_blocker(false), cleaning);
        assert!(app.job.begin_job(&app.catalog, &params, false).is_err());
        assert_eq!(app.bar(None), failed, "the bar isn't made anew");

        let _ = app.job.finish_cleaning();
        assert_eq!(app.bar(None), failed);
        assert_eq!(app.job.work_blocker(false), None);
        assert!(app.job.begin_job(&app.catalog, &params, false).is_ok());
    }

    #[test]
    fn no_retry_without_an_engine() {
        let mut app = App::with_link();
        app.start(STEMS);
        app.job.engine_exited();
        let failed = |state| match state {
            BarState::Failed { can_retry, .. } => !can_retry,
            _ => false,
        };
        assert!(failed(app.bar(STEMS)));
        app.job.dismiss_run();
        let blocked = BarState::Blocked(StartBlocker::EngineStopped);
        assert_eq!(app.bar(STEMS), blocked);
    }
}
