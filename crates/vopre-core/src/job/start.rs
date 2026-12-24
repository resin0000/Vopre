//! Starting a job from a page, from the tempo buttons or again: what stands in the way, the
//! parameters, and the description that is kept until the next one.
//!
//! The caller gets the parameters ([`JobModel::page_params`], [`JobModel::open_tempo_params`] or
//! [`JobModel::try_again_params`]), checks the models on disk with [`JobModel::refresh_models`],
//! and passes them to [`JobModel::begin_job`], which says what comes first.

use vopre_env::CancelToken;
use vopre_protocol::{JobMode, JobRunParams, ModelCatalog, SepStep, Source};

use super::plan::{lacks_model, models_of};
use super::{
    JobForm, JobModel, ModelRole, OpenSong, RedoForm, Run, Saved, SourceError, SourceKind,
};
use crate::settings::JobOptions;

/// The pages with a Start button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartPage {
    /// A new song: Separate stems or Backing track.
    Create(JobMode),
    /// The open song again: MIDI and lyrics, or a backing track.
    Redo(JobMode),
}

/// Why Start can't be pressed right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartBlocker {
    /// The engine process is gone.
    EngineStopped,
    JobRunning,
    /// A song is being deleted.
    Deleting,
    CleaningCache,
    /// The model library is downloading or deleting.
    LibraryBusy,
    /// The open song is still being read, or that failed.
    SongNotRead,
    /// The separated tracks of the open song aren't there any more.
    StemsGone,
    /// MIDI is off, but the song has some: it would no longer fit the stems, which are written
    /// again without a lead-in.
    MidiOff,
    /// MIDI and lyrics are both off.
    NothingToRedo,
    /// A step is on but has no model.
    NeedModel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    /// A new song.
    New,
    /// From the Redo page.
    Redo,
    /// From the tempo buttons.
    Tempo,
}

/// What to call the song of a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobTitle {
    Name(String),
    /// A link, whose title isn't known before the result.
    Link,
}

impl From<&Source> for JobTitle {
    fn from(source: &Source) -> Self {
        match source {
            Source::File(path) => {
                let name = path.file_stem().unwrap_or(path.as_os_str());
                Self::Name(name.to_string_lossy().into_owned())
            }
            Source::Url(_) => Self::Link,
            Source::Song { name, .. } => Self::Name(name.clone()),
        }
    }
}

/// The job at work or the last one, as it was started. Changes in the form don't reach it.
#[derive(Debug, Clone)]
pub struct Job {
    pub params: JobRunParams,
    /// The song it writes, once known: from the start for a redo.
    pub song: Option<OpenSong>,
    pub(super) ended: bool,
    /// The song it was to redo was deleted since.
    pub(super) song_gone: bool,
}

impl Job {
    pub(super) fn new(params: JobRunParams) -> Self {
        let song = match &params.source {
            Source::Song {
                name,
                dir: Some(dir),
            } => Some(OpenSong {
                name: name.clone(),
                dir: dir.clone(),
            }),
            _ => None,
        };
        Self {
            params,
            song,
            ended: false,
            song_gone: false,
        }
    }

    pub fn kind(&self) -> JobKind {
        match &self.params.source {
            Source::Song { .. } if self.params.midi.remember_bpm => JobKind::Tempo,
            Source::Song { .. } => JobKind::Redo,
            _ => JobKind::New,
        }
    }

    pub fn title(&self) -> JobTitle {
        (&self.params.source).into()
    }
}

/// What a started job does first.
#[derive(Debug, Clone)]
#[must_use = "the job waits for this step"]
pub enum FirstStep {
    /// Download these models, then send `job.run`. The run is in [`Run::Downloading`]; the token
    /// stops it.
    Download {
        ids: Vec<String>,
        cancel: CancelToken,
    },
    /// Send `job.run` now, then call [`JobModel::begin_run`] or [`JobModel::request_failed`].
    Run,
}

impl JobModel {
    // -- what stands in the way ---------------------------------------------------------

    /// What keeps any job from starting, whatever it does.
    pub fn work_blocker(&self, library_busy: bool) -> Option<StartBlocker> {
        let reasons = [
            (self.engine_stopped, StartBlocker::EngineStopped),
            (self.is_busy(), StartBlocker::JobRunning),
            (self.is_deleting(), StartBlocker::Deleting),
            (self.cleaning.is_some(), StartBlocker::CleaningCache),
            (library_busy, StartBlocker::LibraryBusy),
        ];
        let first = reasons.into_iter().find(|(applies, _)| *applies);
        first.map(|(_, blocker)| blocker)
    }

    /// What keeps the Start button of `page` off. A missing or bad source isn't in here.
    pub fn page_blocker(
        &self,
        page: StartPage,
        catalog: &ModelCatalog,
        library_busy: bool,
    ) -> Option<StartBlocker> {
        let blocker = self.work_blocker(library_busy).or_else(|| match page {
            StartPage::Create(_) => None,
            StartPage::Redo(mode) => self.redo_blocker(mode),
        });
        blocker.or_else(|| {
            let (mode, from_song) = match page {
                StartPage::Create(mode) => (mode, false),
                StartPage::Redo(mode) => (mode, true),
            };
            lacks_model(catalog, mode, &self.options, from_song).then_some(StartBlocker::NeedModel)
        })
    }

    fn redo_blocker(&self, mode: JobMode) -> Option<StartBlocker> {
        let blocker = self.open_song_blocker();
        if blocker.is_some() || mode == JobMode::Mmo || self.options.any_midi() {
            return blocker;
        }
        match self.open_state() {
            Saved::Ready(song) if song.has_midi => Some(StartBlocker::MidiOff),
            _ if !self.options.lyric_enabled => Some(StartBlocker::NothingToRedo),
            _ => None,
        }
    }

    /// Why nothing can be made from the open song.
    pub(super) fn open_song_blocker(&self) -> Option<StartBlocker> {
        match self.open_state() {
            Saved::Ready(song) if song.can_redo => None,
            Saved::Ready(_) => Some(StartBlocker::StemsGone),
            _ => Some(StartBlocker::SongNotRead),
        }
    }

    // -- the parameters -----------------------------------------------------------------

    /// Check the source of `page` and build the parameters of its job. The Redo pages take the
    /// open song and what was typed for it, and nothing from `form`.
    pub fn page_params(
        &self,
        page: StartPage,
        catalog: &ModelCatalog,
        form: &JobForm,
    ) -> Result<JobRunParams, SourceError> {
        match page {
            StartPage::Create(mode) => self.new_song_params(mode, catalog, form),
            StartPage::Redo(_) => self
                .draft_params(page, catalog, form)
                .ok_or(SourceError::NeedSong),
        }
    }

    /// The parameters of `page` as far as they can be told without looking at the source; `None`
    /// while nothing is chosen.
    pub(crate) fn draft_params(
        &self,
        page: StartPage,
        catalog: &ModelCatalog,
        form: &JobForm,
    ) -> Option<JobRunParams> {
        let source = match page {
            StartPage::Create(_) => self.chosen_source(form)?,
            StartPage::Redo(_) => {
                let song = self.open_song()?;
                Source::Song {
                    name: song.name.clone(),
                    dir: Some(song.dir.clone()),
                }
            }
        };
        Some(self.params_from(page, catalog, form, source))
    }

    fn params_from(
        &self,
        page: StartPage,
        catalog: &ModelCatalog,
        form: &JobForm,
        source: Source,
    ) -> JobRunParams {
        match page {
            StartPage::Create(mode) => self.form_params(mode, catalog, form, source),
            StartPage::Redo(mode) => {
                let RedoForm { bpm, lyrics } = self.redo_form().cloned().unwrap_or_default();
                let options = JobOptions {
                    bpm,
                    ..self.options.clone()
                };
                self.params_for(catalog, mode, &options, &lyrics, source)
            }
        }
    }

    /// The source as it stands in the form, good or not; `None` while nothing is chosen.
    fn chosen_source(&self, form: &JobForm) -> Option<Source> {
        match self.source_kind() {
            SourceKind::File => self.file.clone().map(Source::File),
            SourceKind::Url => {
                let url = form.url.trim();
                (!url.is_empty()).then(|| Source::Url(url.to_string()))
            }
        }
    }

    /// "Models for this job" on `page`, in download order, also while no song is chosen.
    pub fn page_models(
        &self,
        page: StartPage,
        catalog: &ModelCatalog,
        form: &JobForm,
    ) -> Vec<(String, ModelRole)> {
        // Only whether the song is separated already matters here.
        let source = match page {
            StartPage::Create(_) => Source::Url(String::new()),
            StartPage::Redo(_) => Source::Song {
                name: String::new(),
                dir: None,
            },
        };
        let mut models = models_of(catalog, &self.params_from(page, catalog, form, source));
        if matches!(page, StartPage::Create(_)) && self.options.sep_request(catalog).is_none() {
            // A step has no model, so nothing can start and the parameters only hold a stand-in
            // for both: show the one that is chosen.
            let steps = [SepStep::Vocals, SepStep::Karaoke];
            models.retain(|(_, role)| !steps.iter().any(|step| *role == ModelRole::Step(*step)));
            let chosen = steps.into_iter().filter_map(|step| {
                let id = self.options.sep_model(catalog, step)?;
                Some((id.to_string(), ModelRole::Step(step)))
            });
            models.splice(0..0, chosen);
        }
        models
    }

    // -- starting -----------------------------------------------------------------------

    /// Start a job, unless something came up since the button was pressed (a question may have
    /// been open in between).
    pub fn begin_job(
        &mut self,
        catalog: &ModelCatalog,
        params: &JobRunParams,
        library_busy: bool,
    ) -> Result<FirstStep, StartBlocker> {
        if let Some(blocker) = self.work_blocker(library_busy) {
            return Err(blocker);
        }
        self.run = Run::Idle;
        self.job = Some(Job::new(params.clone()));
        let ids = self.missing_for(catalog, params).ids;
        if ids.is_empty() {
            return Ok(FirstStep::Run);
        }
        let cancel = self.begin_download(ids.clone());
        Ok(FirstStep::Download { ids, cancel })
    }

    /// The job at work, else the last one, until its result is dismissed.
    pub fn job(&self) -> Option<&Job> {
        self.job.as_ref()
    }

    /// The parameters of the job that failed or was cancelled, for "Try again": the same source and
    /// options with the GPU / CPU and load limit as they are now. `None` when there is no such job,
    /// the song it was to redo was deleted, or the engine is gone.
    pub fn try_again_params(&self) -> Option<JobRunParams> {
        let job = self.job.as_ref()?;
        let ended_badly = matches!(self.run, Run::Failed(_) | Run::Cancelled { .. });
        if !ended_badly || job.song_gone || self.engine_stopped {
            return None;
        }
        Some(JobRunParams {
            use_gpu: self.use_gpu,
            gpu_limit_pct: self.gpu_limit_pct,
            ..job.params.clone()
        })
    }

    /// The last job came from the Redo page in this mode, for the song that is open.
    pub(crate) fn last_was_redo_of_open(&self, mode: JobMode) -> bool {
        self.job.as_ref().is_some_and(|job| {
            job.kind() == JobKind::Redo
                && job.params.mode == mode
                && job.song.is_some()
                && job.song.as_ref() == self.open_song()
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use serde_json::json;
    use vopre_protocol::{SongsDeleteResult, error_code};
    use vopre_sidecar::{Error, RequestId};

    use super::super::open::tests::{info, opened, song};
    use super::super::tests::{catalog, delete_params, model, result, rpc, url_form, with_midi};
    use super::super::{Cancel, Cleaning};
    use super::*;
    use crate::settings::{SepMethod, Tier};

    const STEMS: StartPage = StartPage::Create(JobMode::Separate);
    const REDO: StartPage = StartPage::Redo(JobMode::Separate);
    const REDO_MMO: StartPage = StartPage::Redo(JobMode::Mmo);

    fn demo() -> OpenSong {
        song("Demo", "songs/Demo")
    }

    /// Start `params` and have the sidecar accept it.
    fn run(job: &mut JobModel, params: &JobRunParams) {
        let first = job.begin_job(&catalog(), params, false).unwrap();
        assert!(matches!(first, FirstStep::Run));
        job.begin_run(RequestId(7), params, Instant::now());
    }

    fn redo_params(job: &JobModel) -> JobRunParams {
        job.page_params(REDO, &catalog(), &url_form()).unwrap()
    }

    fn source_of(params: &JobRunParams) -> &Source {
        &params.source
    }

    #[test]
    fn a_redo_takes_the_open_song_and_nothing_from_the_create_form() {
        let mut job = with_midi(model());
        let mut form = url_form();
        form.lyrics = "of the new song".into();
        form.inst_url = "nope".into();
        assert_eq!(
            job.page_params(REDO, &catalog(), &form).err(),
            Some(SourceError::NeedSong)
        );
        job = opened(job, demo());
        job.options.bpm = 99.0;
        job.options.lyric_enabled = true;
        job.options.keep_video = true;
        // Gone, which would stop a new song.
        job.inst_file = Some("inst.wav".into());
        job.output_dir_override = Some("out".into());
        let params = job.page_params(REDO, &catalog(), &form).unwrap();
        assert_eq!(
            source_of(&params),
            &Source::Song {
                name: "Demo".into(),
                dir: Some("songs/Demo".into())
            }
        );
        assert_eq!(params.midi.manual_bpm, 0.0);
        assert_eq!(params.lyric.unwrap().reference_lyrics, "");
        assert_eq!(
            (params.output_dir, params.inst_file, params.inst_url),
            (None, None, None)
        );
        assert!(params.run_main_midi && params.run_backing_midi);
        assert!(!params.midi.remember_bpm && !params.keep_video);

        job.edit_redo(|redo| {
            redo.bpm = 120.0;
            redo.lyrics = "of this song".into();
        });
        let params = job.page_params(REDO, &catalog(), &form).unwrap();
        assert_eq!(params.midi.manual_bpm, 120.0);
        assert_eq!(params.lyric.unwrap().reference_lyrics, "of this song");
        let params = job.page_params(REDO_MMO, &catalog(), &form).unwrap();
        assert_eq!((params.mode, params.run_main_midi), (JobMode::Mmo, false));

        // Nor does the Create form take anything from the Redo page.
        form.inst_url.clear();
        job.inst_file = None;
        let params = job.page_params(STEMS, &catalog(), &form).unwrap();
        assert_eq!(params.midi.manual_bpm, 99.0);
        assert_eq!(params.lyric.unwrap().reference_lyrics, "of the new song");
    }

    #[test]
    fn each_page_has_its_own_models() {
        let job = with_midi(model());
        let ids = |page| -> Vec<String> {
            let models = job.page_models(page, &catalog(), &JobForm::default());
            models.into_iter().map(|(id, _)| id).collect()
        };
        assert_eq!(ids(STEMS).len(), 7);
        assert_eq!(
            ids(StartPage::Create(JobMode::Mmo)),
            ["ft.onnx", "kara2.onnx", "audio-separator:lists"]
        );
        assert_eq!(ids(REDO)[0], "mbr.ckpt");
        assert_eq!(ids(REDO_MMO), ["audio-separator:lists"]);
    }

    #[test]
    fn a_step_without_a_model_shows_no_other_in_its_place() {
        let mut job = model();
        job.options.method = SepMethod::Manual;
        // This catalog has no Quality tier.
        job.options.tier = Tier::Quality;
        job.options.manual.dereverb = false;
        let models = |job: &JobModel, page| job.page_models(page, &catalog(), &url_form());
        let lists = ("audio-separator:lists".to_string(), ModelRole::SepLists);
        assert_eq!(models(&job, STEMS), std::slice::from_ref(&lists));
        job.options.manual.karaoke = Some("mine.ckpt".into());
        let mine = ("mine.ckpt".to_string(), ModelRole::Step(SepStep::Karaoke));
        assert_eq!(models(&job, STEMS), [mine, lists.clone()]);
        assert_eq!(models(&job, REDO), [lists]);
    }

    #[test]
    fn every_reason_that_blocks_any_job() {
        let blocker = |job: &JobModel| job.page_blocker(STEMS, &catalog(), false);
        let mut job = model();
        assert_eq!(blocker(&job), None);
        assert_eq!(
            job.page_blocker(STEMS, &catalog(), true),
            Some(StartBlocker::LibraryBusy)
        );

        assert!(job.begin_cleaning(Cleaning::Trim));
        assert_eq!(blocker(&job), Some(StartBlocker::CleaningCache));
        let params = job.page_params(STEMS, &catalog(), &url_form()).unwrap();
        let refused = job.begin_job(&catalog(), &params, false);
        assert!(matches!(refused, Err(StartBlocker::CleaningCache)));
        assert!(!job.is_busy() && job.job().is_none());
        let _ = job.finish_cleaning();

        assert!(job.begin_delete_song(&delete_params()));
        assert_eq!(blocker(&job), Some(StartBlocker::Deleting));
        assert!(job.finish_delete(Err(Error::Timeout)).is_err());

        run(&mut job, &params);
        assert_eq!(blocker(&job), Some(StartBlocker::JobRunning));
        let second = job.begin_job(&catalog(), &params, false);
        assert!(matches!(second, Err(StartBlocker::JobRunning)));
        job.engine_exited();
        assert_eq!(blocker(&job), Some(StartBlocker::EngineStopped));
    }

    #[test]
    fn every_reason_that_blocks_a_redo() {
        let blocker = |job: &JobModel, page| job.page_blocker(page, &catalog(), false);
        let mut job = with_midi(model());
        assert_eq!(blocker(&job, REDO), Some(StartBlocker::SongNotRead));
        let request = job.open(demo());
        assert_eq!(blocker(&job, REDO), Some(StartBlocker::SongNotRead));
        job.finish_info(request, Ok(info()));
        assert_eq!(blocker(&job, REDO), None);

        job.options.midi_enabled = false;
        assert_eq!(blocker(&job, REDO), Some(StartBlocker::MidiOff));
        job.options.lyric_enabled = true;
        assert_eq!(blocker(&job, REDO), Some(StartBlocker::MidiOff));
        assert_eq!(blocker(&job, REDO_MMO), None);

        // A song without MIDI can get just the lyrics.
        let mut plain = info();
        plain.has_midi = false;
        let request = job.reread_open().unwrap();
        job.finish_info(request, Ok(plain.clone()));
        assert_eq!(blocker(&job, REDO), None);
        job.options.lyric_enabled = false;
        assert_eq!(blocker(&job, REDO), Some(StartBlocker::NothingToRedo));

        plain.can_redo = false;
        let request = job.reread_open().unwrap();
        job.finish_info(request, Ok(plain));
        for page in [REDO, REDO_MMO] {
            assert_eq!(blocker(&job, page), Some(StartBlocker::StemsGone));
        }
        assert_eq!(blocker(&job, STEMS), None);
    }

    #[test]
    fn a_step_without_a_model_blocks() {
        // This catalog has no Quality tier, so manual mode has nothing to fall back on.
        let mut job = opened(with_midi(model()), demo());
        job.options.method = SepMethod::Manual;
        job.options.tier = Tier::Quality;
        let need = Some(StartBlocker::NeedModel);
        assert_eq!(job.page_blocker(STEMS, &catalog(), false), need);
        assert_eq!(job.page_blocker(REDO, &catalog(), false), need);
        assert_eq!(job.page_blocker(REDO_MMO, &catalog(), false), None);
        job.options.manual.dereverb = false;
        assert_eq!(job.page_blocker(REDO, &catalog(), false), None);
    }

    #[test]
    fn the_job_keeps_what_it_was_started_with() {
        let mut job = with_midi(model());
        let params = job.page_params(STEMS, &catalog(), &url_form()).unwrap();
        run(&mut job, &params);
        // The form stays usable.
        assert!(job.edit_options(|o| o.midi_enabled = false));
        assert!(job.choose_source(SourceKind::File));
        assert_eq!(job.pick_dropped(vec!["next.wav".into()]), Some(Ok(())));
        assert_eq!(job.file, Some("next.wav".into()));

        let started = job.job().unwrap();
        assert!(started.params.run_main_midi);
        assert_eq!(started.params.mode, JobMode::Separate);
        assert_eq!(started.title(), JobTitle::Link);
        job.finish_run(Err(Error::Timeout), false, Instant::now());
        let again = job.try_again_params().unwrap();
        assert!(again.run_main_midi);
        assert_eq!(source_of(&again), source_of(&params));
    }

    #[test]
    fn try_again_after_each_kind_of_end() {
        let start = |missing: bool| {
            let mut job = model();
            if missing {
                job.missing.insert("ft.onnx".into());
            }
            let params = job.page_params(STEMS, &catalog(), &url_form()).unwrap();
            let first = job.begin_job(&catalog(), &params, false).unwrap();
            assert_eq!(matches!(first, FirstStep::Download { .. }), missing);
            assert!(job.try_again_params().is_none(), "not ended yet");
            if !missing {
                job.begin_run(RequestId(7), &params, Instant::now());
            }
            job
        };
        let again = |job: &mut JobModel| {
            job.set_compute(false, 50);
            let params = job.try_again_params().expect("can be tried again");
            assert_eq!((params.use_gpu, params.gpu_limit_pct), (false, 50));
            assert!(matches!(source_of(&params), Source::Url(_)));
            assert!(job.begin_job(&catalog(), &params, false).is_ok());
        };

        let mut job = start(false);
        job.finish_run(Err(rpc(-32603, json!(null))), false, Instant::now());
        again(&mut job);

        let mut job = start(false);
        assert_eq!(job.cancel(), Cancel::Request(RequestId(7)));
        let cancelled = Error::Cancelled { data: None };
        job.finish_run(Err(cancelled), false, Instant::now());
        again(&mut job);

        let mut job = start(true);
        job.download_failed(std::io::Error::other("disk full").into());
        again(&mut job);
        assert!(job.is_busy(), "missing models are still first");

        let mut job = start(true);
        job.download_failed(vopre_env::Error::Cancelled);
        again(&mut job);

        // It couldn't even be sent.
        let mut job = model();
        let params = job.page_params(STEMS, &catalog(), &url_form()).unwrap();
        let _ = job.begin_job(&catalog(), &params, false);
        job.request_failed(&Error::Timeout);
        again(&mut job);

        let mut job = start(false);
        job.finish_run(Ok(result()), false, Instant::now());
        assert!(job.try_again_params().is_none(), "nothing went wrong");
        let mut job = start(false);
        job.engine_exited();
        assert!(job.try_again_params().is_none(), "no engine");
    }

    #[test]
    fn models_found_missing_late_are_downloaded_for_the_same_job() {
        let mut job = model();
        let params = job.page_params(STEMS, &catalog(), &url_form()).unwrap();
        run(&mut job, &params);
        let missing = rpc(error_code::MODELS_MISSING, json!({"missing": ["a"]}));
        let ids = job.finish_run(Err(missing), false, Instant::now()).unwrap();
        job.begin_download(ids);
        assert_eq!(job.job().unwrap().title(), JobTitle::Link);
        job.download_failed(vopre_env::Error::Cancelled);
        assert!(job.try_again_params().is_some());
    }

    #[test]
    fn no_trying_again_once_the_song_is_deleted() {
        let mut job = opened(with_midi(model()), demo());
        let params = redo_params(&job);
        run(&mut job, &params);
        job.finish_run(Err(Error::Timeout), false, Instant::now());
        assert!(job.try_again_params().is_some());

        let deleted = || Ok(SongsDeleteResult { kept: Vec::new() });
        let delete = |job: &mut JobModel, song: OpenSong| {
            let params = vopre_protocol::SongsDeleteParams {
                name: song.name,
                dir: song.dir,
            };
            assert!(job.begin_delete_song(&params));
            assert_eq!(job.finish_delete(deleted()), Ok(0));
        };
        delete(&mut job, song("Demo", "other/Demo"));
        assert!(job.try_again_params().is_some(), "another song");
        delete(&mut job, demo());
        assert!(job.try_again_params().is_none());
        assert!(matches!(job.run(), Run::Failed(_)), "still told");
    }

    #[test]
    fn dismissing_forgets_the_job_but_not_a_running_one() {
        let mut job = model();
        let params = job.page_params(STEMS, &catalog(), &url_form()).unwrap();
        run(&mut job, &params);
        assert!(!job.dismiss_run());
        assert!(job.is_busy());
        job.finish_run(Ok(result()), false, Instant::now());
        assert!(job.dismiss_run());
        assert!(matches!(job.run(), Run::Idle) && job.job().is_none());
        assert!(!job.dismiss_run());
    }

    #[test]
    fn a_job_that_ended_is_forgotten_with_the_next() {
        let mut job = model();
        let params = job.page_params(STEMS, &catalog(), &url_form()).unwrap();
        run(&mut job, &params);
        job.finish_run(Err(Error::Timeout), false, Instant::now());
        job.request_failed(&Error::Timeout);
        assert!(job.job().is_none() && job.try_again_params().is_none());
        run(&mut job, &params);
        job.finish_run(Err(Error::Timeout), false, Instant::now());
        job.begin_download(vec!["a".into()]);
        assert!(job.job().is_none());
    }

    #[test]
    fn titles() {
        let title = |source: Source| JobTitle::from(&source);
        let name = |text: &str| JobTitle::Name(text.into());
        assert_eq!(
            title(Source::File("a/My song.v2.flac".into())),
            name("My song.v2")
        );
        assert_eq!(title(Source::Url("https://x".into())), JobTitle::Link);
        let song = Source::Song {
            name: "Demo".into(),
            dir: None,
        };
        assert_eq!(title(song), name("Demo"));
    }
}
