//! "The tempo came out half (or double)": redo the MIDI and project files of the song in view at
//! twice or half its tempo, from its cached stems.
//!
//! The caller offers it while [`JobModel::offers_tempo_redo`], and has them off
//! unless [`JobModel::can_redo_tempo`]. A chosen one becomes a job with [`JobModel::tempo_redo`],
//! which goes the way of any other: [`JobModel::required_missing`] first, then `job.run`.
//!
//! The page of the open song always shows both buttons, as [`SavedSong::tempo_buttons`] says with
//! [`JobModel::open_tempo_blocker`]; the job is [`JobModel::open_tempo_params`]. They don't depend
//! on the Create pages.

use vopre_protocol::{JobMode, JobRunParams, ModelCatalog, Source};

use super::plan::lacks_model;
use super::{JobForm, JobModel, OpenSong, Saved, SavedSong, StartBlocker};
use crate::settings::{JobOptions, MAX_BPM, MIN_BPM};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TempoFactor {
    Double,
    Half,
}

/// A button that redoes the open song at another tempo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoButton {
    pub factor: TempoFactor,
    /// What it gives; `None` while the song's tempo isn't known.
    pub bpm: Option<f64>,
    pub on: bool,
}

/// Why a tempo button is off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TempoOff {
    /// Only MIDI follows the tempo, and the song has none.
    NoMidi,
    /// It has MIDI, but its tempo can't be read.
    NoTempo,
    /// Twice the tempo is over [`MAX_BPM`].
    TooFast,
    /// Half the tempo is under [`MIN_BPM`].
    TooSlow,
    Blocked(StartBlocker),
}

/// Both tempo buttons of a song.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoButtons {
    pub half: TempoButton,
    pub double: TempoButton,
    /// `None` when both are on.
    pub why_off: Option<TempoOff>,
}

impl SavedSong {
    /// Which tempo buttons are on; `blocker` is [`JobModel::open_tempo_blocker`]. What the song
    /// lacks is named before what passes by itself. Stems that are gone come first: without them
    /// no MIDI can be made.
    pub fn tempo_buttons(&self, blocker: Option<StartBlocker>) -> TempoButtons {
        let bpm = known_tempo(&self.bpm);
        let off = if blocker == Some(StartBlocker::StemsGone) {
            blocker.map(TempoOff::Blocked)
        } else if !self.has_vocal_midi() {
            Some(TempoOff::NoMidi)
        } else if bpm.is_none() {
            Some(TempoOff::NoTempo)
        } else {
            blocker.map(TempoOff::Blocked)
        };
        let button = |factor| {
            let bpm = bpm.map(|bpm| at_factor(bpm, factor));
            TempoButton {
                factor,
                bpm,
                on: off.is_none() && bpm.is_some_and(is_allowed),
            }
        };
        let (half, double) = (button(TempoFactor::Half), button(TempoFactor::Double));
        TempoButtons {
            half,
            double,
            why_off: off
                .or_else(|| (!double.on).then_some(TempoOff::TooFast))
                .or_else(|| (!half.on).then_some(TempoOff::TooSlow)),
        }
    }

    fn has_vocal_midi(&self) -> bool {
        self.has_main_midi || self.has_backing_midi
    }
}

/// `bpm` as in [`SavedSong::bpm`].
fn known_tempo(bpm: &str) -> Option<f64> {
    let bpm = bpm.trim().parse::<f64>().ok()?;
    (bpm.is_finite() && bpm > 0.0).then_some(bpm)
}

fn at_factor(bpm: f64, factor: TempoFactor) -> f64 {
    let bpm = match factor {
        TempoFactor::Double => bpm * 2.0,
        TempoFactor::Half => bpm / 2.0,
    };
    // The sidecar rounds to two decimals too.
    (bpm * 100.0).round() / 100.0
}

fn is_allowed(bpm: f64) -> bool {
    (MIN_BPM..=MAX_BPM).contains(&bpm)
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

    /// The open song, when it is read and has MIDI.
    fn open_with_midi(&self) -> Option<(&OpenSong, &SavedSong)> {
        match (self.open_song(), self.open_state()) {
            (Some(song), Saved::Ready(info)) if info.has_vocal_midi() => Some((song, info)),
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

    /// Why the open song can't be redone at another tempo now, whatever tempo it has.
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

    /// Each button's result and whether it is on, half first, and why one isn't.
    type Shown = ([(Option<f64>, bool); 2], Option<TempoOff>);

    /// The buttons of a song at `bpm`.
    fn buttons(bpm: &str, midi: bool, blocker: Option<StartBlocker>) -> Shown {
        let mut info = info();
        info.bpm = bpm.into();
        info.has_main_midi = false;
        info.has_backing_midi = midi;
        let mut job = model();
        let request = job.open(song("Demo", "songs/Demo"));
        job.finish_info(request, Ok(info));
        let Saved::Ready(song) = job.open_state() else {
            panic!("expected the song");
        };
        let all = song.tempo_buttons(blocker);
        assert_eq!(
            (all.half.factor, all.double.factor),
            (TempoFactor::Half, TempoFactor::Double)
        );
        let both = [all.half, all.double].map(|button| (button.bpm, button.on));
        (both, all.why_off)
    }

    #[test]
    fn both_tempo_buttons_show_and_say_why_one_is_off() {
        use TempoOff::{Blocked, NoMidi, NoTempo, TooFast, TooSlow};
        let on = |bpm| (Some(bpm), true);
        let off = |bpm| (Some(bpm), false);
        let unknown = [(None, false); 2];
        assert_eq!(buttons("96", true, None), ([on(48.0), on(192.0)], None));
        assert_eq!(buttons("74.96", true, None).0, [on(37.48), on(149.92)]);
        assert_eq!(buttons("100.33", true, None).0, [on(50.17), on(200.66)]);
        // Only the one with a result out of the limits.
        assert_eq!(buttons("40", true, None), ([on(20.0), on(80.0)], None));
        assert_eq!(buttons("200", true, None), ([on(100.0), on(400.0)], None));
        let fast = ([on(125.0), off(500.0)], Some(TooFast));
        assert_eq!(buttons("250", true, None), fast);
        let slow = ([off(15.0), on(60.0)], Some(TooSlow));
        assert_eq!(buttons("30", true, None), slow);

        assert_eq!(buttons("", false, None), (unknown, Some(NoMidi)));
        for nonsense in ["", "fast", "0", "-70", "NaN", "inf"] {
            let expected = (unknown, Some(NoTempo));
            assert_eq!(buttons(nonsense, true, None), expected, "{nonsense}");
        }
        // No MIDI to redo, though the tempo is known.
        let expected = ([off(48.0), off(192.0)], Some(NoMidi));
        assert_eq!(buttons("96", false, None), expected);

        // What the song lacks is said during a job too, but not without stems.
        let running = StartBlocker::JobRunning;
        let expected = ([off(48.0), off(192.0)], Some(Blocked(running)));
        assert_eq!(buttons("96", true, Some(running)), expected);
        assert_eq!(buttons("", false, Some(running)), (unknown, Some(NoMidi)));
        let gone = StartBlocker::StemsGone;
        let expected = (unknown, Some(Blocked(gone)));
        assert_eq!(buttons("", false, Some(gone)), expected);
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
        assert!(job.open_tempo_params(&catalog(), 140.0).is_none());
        job = opened(job, song("Demo", "songs/Demo"));
        // Why both buttons are off, and whether a job could start.
        let mut reread = |change: fn(&mut vopre_protocol::SongsInfoResult)| {
            let mut info = info();
            change(&mut info);
            let request = job.reread_open().unwrap();
            job.finish_info(request, Ok(info));
            let blocker = job.open_tempo_blocker(&catalog(), false);
            let Saved::Ready(song) = job.open_state() else {
                panic!("expected the song");
            };
            let buttons = song.tempo_buttons(blocker);
            assert_eq!(buttons.half.on, buttons.double.on);
            let params = job.open_tempo_params(&catalog(), 140.0);
            (buttons.why_off, params.is_some())
        };
        assert_eq!(reread(|_| ()), (None, true));
        let no_midi = Some(TempoOff::NoMidi);
        assert_eq!(reread(|info| info.has_main_midi = false), (no_midi, false));
        let no_tempo = Some(TempoOff::NoTempo);
        assert_eq!(reread(|info| info.bpm.clear()), (no_tempo, true));
        let gone = Some(TempoOff::Blocked(StartBlocker::StemsGone));
        assert_eq!(reread(|info| info.can_redo = false), (gone, true));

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
