//! "The tempo came out half (or double)": redo the MIDI and project files of the song in view at
//! twice or half its tempo, from its cached stems.
//!
//! The caller shows [`tempo_choices`] while [`JobModel::offers_tempo_redo`], and has them off
//! unless [`JobModel::can_redo_tempo`]. A chosen one becomes a job with [`JobModel::tempo_redo`],
//! which goes the way of any other: [`JobModel::required_missing`] first, then `job.run`.
//!
//! On the page of the open song the same three are [`JobModel::open_tempo_choices`],
//! [`JobModel::open_tempo_blocker`] and [`JobModel::open_tempo_params`]. They don't depend on the
//! Create pages.

use vopre_protocol::{JobMode, JobRunParams, ModelCatalog, Source};

use super::plan::lacks_model;
use super::{JobForm, JobModel, OpenSong, Saved, SavedSong, StartBlocker};
use crate::settings::{JobOptions, MAX_BPM, MIN_BPM};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TempoFactor {
    Double,
    Half,
}

/// Another tempo to redo a song at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoChoice {
    pub factor: TempoFactor,
    pub bpm: f64,
}

/// Twice and half of `bpm` (as in `JobResult::bpm` and `SavedSong::bpm`), as far as the sidecar
/// takes them. None for a song without a tempo.
pub fn tempo_choices(bpm: &str) -> Vec<TempoChoice> {
    let Ok(bpm) = bpm.trim().parse::<f64>() else {
        return Vec::new();
    };
    [
        (TempoFactor::Double, bpm * 2.0),
        (TempoFactor::Half, bpm / 2.0),
    ]
    .into_iter()
    .map(|(factor, bpm)| TempoChoice {
        factor,
        // The sidecar rounds to two decimals too.
        bpm: (bpm * 100.0).round() / 100.0,
    })
    .filter(|choice| (MIN_BPM..=MAX_BPM).contains(&choice.bpm))
    .collect()
}

impl JobModel {
    /// Whether another tempo would change anything: only MIDI follows it.
    pub fn offers_tempo_redo(&self) -> bool {
        self.mode == JobMode::Separate && self.options.any_midi()
    }

    /// Whether a tempo redo can start now. `listed`: the song is in the last song list that was
    /// read (while it is being read again, the one before), else its stems are gone.
    pub fn can_redo_tempo(&self, catalog: &ModelCatalog, library_busy: bool, listed: bool) -> bool {
        listed && self.is_free() && self.options_blocker(catalog, true, library_busy).is_none()
    }

    /// The parameters of the `job.run` that redoes `song` at `bpm` and has the sidecar remember
    /// it. The chosen source and the BPM option stay as they are and aren't used.
    pub fn tempo_redo(
        &self,
        catalog: &ModelCatalog,
        form: &JobForm,
        song: &str,
        bpm: f64,
    ) -> JobRunParams {
        let source = Source::Song {
            name: song.to_string(),
            dir: None,
        };
        at_tempo(self.form_params(self.mode, catalog, form, source), bpm)
    }

    // -- the open song ------------------------------------------------------------------

    /// The other tempos for the open song. None when it has no MIDI or no tempo.
    pub fn open_tempo_choices(&self) -> Vec<TempoChoice> {
        match self.open_with_midi() {
            Some((_, info)) => tempo_choices(&info.bpm),
            None => Vec::new(),
        }
    }

    /// The open song, when it is read and has MIDI.
    fn open_with_midi(&self) -> Option<(&OpenSong, &SavedSong)> {
        match (self.open_song(), self.open_state()) {
            (Some(song), Saved::Ready(info)) if info.has_main_midi || info.has_backing_midi => {
                Some((song, info))
            }
            _ => None,
        }
    }

    /// The options as they are set, but for the MIDI parts the song has. Lyrics are made again
    /// only from the text typed on the song's Redo page: without one its lyrics file stays.
    fn open_tempo_options(&self, info: &SavedSong) -> JobOptions {
        let has_lyrics = self
            .redo_form()
            .is_some_and(|redo| !redo.lyrics.trim().is_empty());
        JobOptions {
            midi_enabled: true,
            run_main_midi: info.has_main_midi,
            run_backing_midi: info.has_backing_midi,
            lyric_enabled: self.options.lyric_enabled && has_lyrics,
            ..self.options.clone()
        }
    }

    /// Why the tempo buttons of the open song are off.
    pub fn open_tempo_blocker(
        &self,
        catalog: &ModelCatalog,
        library_busy: bool,
    ) -> Option<StartBlocker> {
        let blocker = self.work_blocker(library_busy);
        blocker.or_else(|| self.open_song_blocker()).or_else(|| {
            let (_, info) = self.open_with_midi()?;
            let options = self.open_tempo_options(info);
            lacks_model(catalog, JobMode::Separate, &options, true)
                .then_some(StartBlocker::NeedModel)
        })
    }

    /// The parameters of the `job.run` that redoes the MIDI of the open song at `bpm` and has the
    /// sidecar remember it. `None` when the song has no MIDI, or isn't read yet.
    pub fn open_tempo_params(&self, catalog: &ModelCatalog, bpm: f64) -> Option<JobRunParams> {
        let (song, info) = self.open_with_midi()?;
        let source = Source::Song {
            name: song.name.clone(),
            dir: Some(song.dir.clone()),
        };
        let lyrics = &self.redo_form()?.lyrics;
        let options = self.open_tempo_options(info);
        let params = self.params_for(catalog, JobMode::Separate, &options, lyrics, source);
        Some(at_tempo(params, bpm))
    }
}

fn at_tempo(mut params: JobRunParams, bpm: f64) -> JobRunParams {
    params.midi.manual_bpm = bpm;
    params.midi.remember_bpm = true;
    params
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::time::Instant;

    use super::super::open::tests::{info, opened, song};
    use super::super::tests::{catalog, model, running, url_form, with_midi};
    use super::super::{JobKind, SourceKind};
    use super::*;
    use crate::settings::{SepMethod, Tier};

    fn choices(bpm: &str) -> Vec<(TempoFactor, f64)> {
        let choices = tempo_choices(bpm).into_iter();
        choices.map(|choice| (choice.factor, choice.bpm)).collect()
    }

    #[test]
    fn double_and_half_within_the_limits() {
        use TempoFactor::{Double, Half};
        assert_eq!(choices("70"), [(Double, 140.0), (Half, 35.0)]);
        assert_eq!(choices("74.96"), [(Double, 149.92), (Half, 37.48)]);
        assert_eq!(choices("100.33"), [(Double, 200.66), (Half, 50.17)]);
        assert_eq!(choices("30"), [(Double, 60.0)]);
        assert_eq!(choices("250"), [(Half, 125.0)]);
        assert_eq!(choices("40"), [(Double, 80.0), (Half, 20.0)]);
        assert_eq!(choices("200"), [(Double, 400.0), (Half, 100.0)]);
        for nonsense in ["", "fast", "0", "-70", "NaN", "inf"] {
            assert_eq!(choices(nonsense), [], "{nonsense}");
        }
    }

    #[test]
    fn offered_only_where_midi_is_made() {
        let mut job = model();
        assert!(!job.offers_tempo_redo());
        job = with_midi(job);
        assert!(job.offers_tempo_redo());
        job.options.run_main_midi = false;
        assert!(job.offers_tempo_redo(), "backing MIDI alone");
        job.set_mode(JobMode::Mmo);
        assert!(!job.offers_tempo_redo());
    }

    #[test]
    fn a_redo_is_a_song_job_whatever_the_source() {
        let mut job = with_midi(model());
        job.options.bpm = 99.0;
        job.options.keep_video = true;
        job.output_dir_override = Some("out".into());
        let mut form = url_form();
        form.song = Some("Another".into());
        let normal = job.checked_params(&catalog(), &form).unwrap();
        assert!(!normal.midi.remember_bpm);

        // Gone, which would stop any other job.
        job.inst_file = Some("inst.wav".into());
        let params = job.tempo_redo(&catalog(), &form, "Demo", 140.0);
        assert!(matches!(&params.source, Source::Song { name, .. } if name == "Demo"));
        assert_eq!(params.midi.manual_bpm, 140.0);
        assert!(params.midi.remember_bpm);
        assert!(params.run_main_midi && params.run_backing_midi);
        assert!(!params.keep_video);
        assert_eq!((params.inst_file, params.output_dir), (None, None));
        assert_eq!(job.source_kind, SourceKind::Url);
        assert_eq!(job.options.bpm, 99.0);

        // It needs no separation models, though a link would.
        job.missing = HashSet::from(["ft.onnx".to_string(), "mbr.ckpt".to_string()]);
        let missing = job.required_missing(&catalog(), &form, &params.source);
        assert_eq!(missing.ids, ["mbr.ckpt"]);
        let missing = job.required_missing(&catalog(), &form, &normal.source);
        assert_eq!(missing.ids, ["ft.onnx", "mbr.ckpt"]);
    }

    #[test]
    fn the_open_song_is_redone_whatever_the_create_pages_say() {
        let mut job = opened(model(), song("Demo", "songs/Demo"));
        // After a visit to Backing track, with MIDI off, a tempo and lyrics on.
        job.set_mode(JobMode::Mmo);
        job.options.bpm = 99.0;
        job.options.lyric_enabled = true;
        assert_eq!(job.open_tempo_choices().len(), 2);
        assert_eq!(job.open_tempo_blocker(&catalog(), false), None);
        let params = job.open_tempo_params(&catalog(), 140.0).unwrap();
        assert_eq!(params.mode, JobMode::Separate);
        assert!(
            params.run_main_midi && !params.run_backing_midi,
            "as it has"
        );
        assert_eq!(params.midi.manual_bpm, 140.0);
        assert!(params.midi.remember_bpm);
        assert!(params.lyric.is_none(), "the lyrics file stays");
        assert!(matches!(&params.source, Source::Song { dir: Some(_), .. }));

        job.edit_redo(|redo| {
            redo.bpm = 90.0;
            redo.lyrics = "la la".into();
        });
        let params = job.open_tempo_params(&catalog(), 140.0).unwrap();
        assert_eq!(params.midi.manual_bpm, 140.0);
        assert_eq!(params.lyric.unwrap().reference_lyrics, "la la");
        assert!(!job.options.midi_enabled, "the form stays");
    }

    #[test]
    fn a_tempo_job_is_tried_again_with_the_current_device() {
        let mut job = opened(model(), song("Demo", "songs/Demo"));
        let params = job.open_tempo_params(&catalog(), 140.0).unwrap();
        assert!(job.begin_job(&catalog(), &params, false).is_ok());
        job.request_failed(&vopre_sidecar::Error::Timeout);
        assert_eq!(job.job().unwrap().kind(), JobKind::Tempo);
        job.set_compute(false, 50);
        job.edit_options(|o| o.bpm = 99.0);
        let again = job.try_again_params().unwrap();
        assert_eq!((again.use_gpu, again.gpu_limit_pct), (false, 50));
        assert_eq!(again.midi.manual_bpm, 140.0);
        assert!(again.midi.remember_bpm && again.run_main_midi);
    }

    #[test]
    fn the_open_song_needs_midi_a_tempo_and_its_stems() {
        let mut job = model();
        assert!(job.open_tempo_choices().is_empty());
        assert!(job.open_tempo_params(&catalog(), 140.0).is_none());
        job = opened(job, song("Demo", "songs/Demo"));
        let mut reread = |change: fn(&mut vopre_protocol::SongsInfoResult)| {
            let mut info = info();
            change(&mut info);
            let request = job.reread_open().unwrap();
            job.finish_info(request, Ok(info));
            let blocker = job.open_tempo_blocker(&catalog(), false);
            (job.open_tempo_choices().len(), blocker)
        };
        assert_eq!(reread(|info| info.has_main_midi = false), (0, None));
        assert_eq!(reread(|info| info.bpm.clear()), (0, None));
        let gone = Some(StartBlocker::StemsGone);
        assert_eq!(reread(|info| info.can_redo = false), (2, gone));

        let mut job = opened(model(), song("Demo", "songs/Demo"));
        let busy = Some(StartBlocker::LibraryBusy);
        assert_eq!(job.open_tempo_blocker(&catalog(), true), busy);
        job.options.method = SepMethod::Manual;
        job.options.tier = Tier::Quality;
        let need = Some(StartBlocker::NeedModel);
        assert_eq!(job.open_tempo_blocker(&catalog(), false), need);
    }

    #[test]
    fn each_reason_a_redo_is_not_available() {
        let catalog = catalog();
        let can = |job: &JobModel| job.can_redo_tempo(&catalog, false, true);
        let mut job = with_midi(model());
        assert!(can(&job));
        assert!(!job.can_redo_tempo(&catalog, true, true), "library busy");
        assert!(!job.can_redo_tempo(&catalog, false, false), "stems gone");

        assert!(job.begin_delete("Demo"));
        assert!(!can(&job), "deleting");
        assert!(
            job.finish_delete(Err(vopre_sidecar::Error::Timeout))
                .is_err()
        );
        assert!(can(&job));

        // This catalog has no Quality tier: no model for any step.
        job.options.method = SepMethod::Manual;
        job.options.tier = Tier::Quality;
        assert!(!can(&job), "no de-reverb model");
        job.options.manual.dereverb = false;
        assert!(can(&job), "separation isn't needed, whatever the source");
        assert!(job.start_blocker(&catalog, false).is_some());

        job.begin_download(vec!["a".into()]);
        assert!(!can(&job), "downloading");
        job = with_midi(model());
        running(&mut job, Instant::now());
        assert!(!can(&job), "a job runs");
    }
}
