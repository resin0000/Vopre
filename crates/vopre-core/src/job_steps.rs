//! The steps of a running job, as the job screen's stepper shows them: which ones the job will
//! go through, which one runs now (with its own progress when the sidecar measures it), how long
//! each finished one took, and which ones the sidecar skipped (cached stems or analysis).

use std::time::{Duration, Instant};

use vopre_protocol::{JobMode, Stage};

use crate::stages::STAGES;

const MMO_STAGES: [Stage; 6] = [
    Stage::ProbeSource,
    Stage::PrepareAudio,
    Stage::SepVocals,
    Stage::SepKaraoke,
    Stage::MixMmo,
    Stage::Export,
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StepState {
    Pending,
    Running {
        started: Instant,
        /// Progress inside the step, 0 to 1; `None` when the sidecar can't measure it.
        fraction: Option<f64>,
    },
    Done {
        took: Duration,
    },
    /// The sidecar went past this step without running it.
    Skipped,
}

#[derive(Debug, Clone)]
pub struct JobSteps {
    steps: Vec<(Stage, StepState)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanSpec {
    pub mode: JobMode,
    pub cached_song: bool,
    pub dereverb: bool,
    pub run_main_midi: bool,
    pub run_backing_midi: bool,
    pub keep_video: bool,
    pub duet: bool,
}

impl JobSteps {
    /// The steps a job can go through. Redoing MIDI for a cached song has no source or
    /// separation steps; with de-reverb off there's no de-reverb step.
    #[cfg(test)]
    pub fn planned(midi_only: bool, dereverb: bool) -> Self {
        Self::from_plan(PlanSpec {
            mode: JobMode::Separate,
            cached_song: midi_only,
            dereverb,
            run_main_midi: true,
            run_backing_midi: true,
            keep_video: false,
            duet: false,
        })
    }

    pub fn from_plan(spec: PlanSpec) -> Self {
        let base: &[Stage] = match spec.mode {
            JobMode::Mmo => &MMO_STAGES,
            JobMode::Separate => &STAGES,
        };
        let any_midi =
            spec.mode == JobMode::Separate && (spec.run_main_midi || spec.run_backing_midi);
        let mut steps: Vec<_> = base
            .iter()
            .copied()
            .filter(|s| {
                !(spec.cached_song
                    && matches!(
                        s,
                        Stage::ProbeSource
                            | Stage::PrepareAudio
                            | Stage::SepVocals
                            | Stage::SepKaraoke
                    ))
            })
            .filter(|s| match s {
                Stage::Dereverb => any_midi && spec.run_main_midi && spec.dereverb,
                Stage::BeatGrid | Stage::AnalyzeKey => spec.mode == JobMode::Separate,
                Stage::MainMidi => spec.mode == JobMode::Separate && spec.run_main_midi,
                Stage::BackingMidi => spec.mode == JobMode::Separate && spec.run_backing_midi,
                _ => true,
            })
            .map(|s| (s, StepState::Pending))
            .collect();
        // Right after the three stems, which it is made from.
        if spec.duet {
            let after = steps.iter().position(|(s, _)| *s == Stage::SepKaraoke);
            let at = after.map_or(0, |ix| ix + 1);
            steps.insert(at, (Stage::Duet, StepState::Pending));
        }
        // The video is made right before the exports, which may put it in the project file.
        if spec.keep_video {
            let export = steps.iter().position(|(s, _)| *s == Stage::Export);
            steps.insert(
                export.unwrap_or(steps.len()),
                (Stage::Video, StepState::Pending),
            );
        }
        Self { steps }
    }

    pub fn iter(&self) -> impl Iterator<Item = (Stage, StepState)> + '_ {
        self.steps.iter().copied()
    }

    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// Index of the running step.
    pub fn current_ix(&self) -> Option<usize> {
        self.steps
            .iter()
            .position(|(_, state)| matches!(state, StepState::Running { .. }))
    }

    /// A `job.progress` message arrived. A new stage finishes the running step and marks the
    /// pending steps before it as skipped; the same stage only moves its progress forward.
    /// Stages this list doesn't have (a newer sidecar's) are ignored.
    pub fn on_progress(&mut self, stage: Stage, fraction: Option<f64>, now: Instant) {
        let Some(ix) = self.steps.iter().position(|(s, _)| *s == stage) else {
            return;
        };
        let fraction = fraction.map(|f| f.clamp(0.0, 1.0));
        if let (_, StepState::Running { fraction: old, .. }) = &mut self.steps[ix] {
            if let Some(f) = fraction {
                *old = Some(old.map_or(f, |o| o.max(f)));
            }
            return;
        }
        for (_, state) in &mut self.steps[..ix] {
            *state = match *state {
                StepState::Running { started, .. } => StepState::Done {
                    took: now.saturating_duration_since(started),
                },
                StepState::Pending => StepState::Skipped,
                other => other,
            };
        }
        self.steps[ix].1 = StepState::Running {
            started: now,
            fraction,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::{JobSteps, PlanSpec, StepState};
    use std::time::{Duration, Instant};
    use vopre_protocol::{JobMode, Stage};

    fn states(steps: &JobSteps) -> Vec<(Stage, &'static str)> {
        steps
            .iter()
            .map(|(s, st)| {
                let name = match st {
                    StepState::Pending => "pending",
                    StepState::Running { .. } => "running",
                    StepState::Done { .. } => "done",
                    StepState::Skipped => "skipped",
                };
                (s, name)
            })
            .collect()
    }

    #[test]
    fn duet_comes_right_after_the_three_stems() {
        let steps: Vec<Stage> = JobSteps::from_plan(PlanSpec {
            mode: JobMode::Separate,
            cached_song: false,
            dereverb: false,
            run_main_midi: false,
            run_backing_midi: false,
            keep_video: false,
            duet: true,
        })
        .iter()
        .map(|(s, _)| s)
        .collect();
        let at = steps.iter().position(|s| *s == Stage::SepKaraoke).unwrap();
        assert_eq!(steps[at + 1], Stage::Duet);
    }

    #[test]
    fn planned_steps_follow_the_job() {
        assert_eq!(JobSteps::planned(false, true).len(), 11);
        let no_dereverb = JobSteps::planned(false, false);
        assert!(no_dereverb.iter().all(|(s, _)| s != Stage::Dereverb));
        let midi_only = JobSteps::planned(true, true);
        assert_eq!(midi_only.iter().next().unwrap().0, Stage::Dereverb);
        assert_eq!(midi_only.len(), 7);
    }

    #[test]
    fn plan_spec_handles_mmo_and_selective_midi() {
        let mmo: Vec<Stage> = JobSteps::from_plan(PlanSpec {
            mode: JobMode::Mmo,
            cached_song: false,
            dereverb: true,
            run_main_midi: true,
            run_backing_midi: true,
            keep_video: false,
            duet: false,
        })
        .iter()
        .map(|(s, _)| s)
        .collect();
        assert_eq!(
            mmo,
            vec![
                Stage::ProbeSource,
                Stage::PrepareAudio,
                Stage::SepVocals,
                Stage::SepKaraoke,
                Stage::MixMmo,
                Stage::Export,
            ]
        );

        let stems_only: Vec<Stage> = JobSteps::from_plan(PlanSpec {
            mode: JobMode::Separate,
            cached_song: false,
            dereverb: true,
            run_main_midi: false,
            run_backing_midi: false,
            keep_video: false,
            duet: false,
        })
        .iter()
        .map(|(s, _)| s)
        .collect();
        assert_eq!(
            stems_only,
            vec![
                Stage::ProbeSource,
                Stage::PrepareAudio,
                Stage::SepVocals,
                Stage::SepKaraoke,
                Stage::BeatGrid,
                Stage::AnalyzeKey,
                Stage::PadStems,
                Stage::Export,
            ]
        );

        let backing_only: Vec<Stage> = JobSteps::from_plan(PlanSpec {
            mode: JobMode::Separate,
            cached_song: false,
            dereverb: true,
            run_main_midi: false,
            run_backing_midi: true,
            keep_video: false,
            duet: false,
        })
        .iter()
        .map(|(s, _)| s)
        .collect();
        assert!(!backing_only.contains(&Stage::Dereverb));
        assert!(!backing_only.contains(&Stage::MainMidi));
        assert!(backing_only.contains(&Stage::BackingMidi));
        assert!(backing_only.contains(&Stage::BeatGrid));
    }

    #[test]
    fn keeping_the_video_adds_a_step_before_the_export() {
        let mut spec = PlanSpec {
            mode: JobMode::Mmo,
            cached_song: false,
            dereverb: false,
            run_main_midi: false,
            run_backing_midi: false,
            keep_video: true,
            duet: false,
        };
        for mode in [JobMode::Mmo, JobMode::Separate] {
            spec.mode = mode;
            let steps: Vec<Stage> = JobSteps::from_plan(spec).iter().map(|(s, _)| s).collect();
            assert_eq!(steps[steps.len() - 2..], [Stage::Video, Stage::Export]);
        }
    }

    #[test]
    fn steps_run_finish_and_skip() {
        let t0 = Instant::now();
        let mut steps = JobSteps::planned(false, false);
        assert_eq!(steps.current_ix(), None);

        steps.on_progress(Stage::ProbeSource, None, t0);
        assert_eq!(steps.current_ix(), Some(0));
        // Cached stems: straight from probing to the beat grid.
        steps.on_progress(Stage::BeatGrid, None, t0 + Duration::from_secs(2));
        let s = states(&steps);
        assert_eq!(s[0], (Stage::ProbeSource, "done"));
        assert_eq!(s[1], (Stage::PrepareAudio, "skipped"));
        assert_eq!(s[3], (Stage::SepKaraoke, "skipped"));
        assert_eq!(s[4], (Stage::BeatGrid, "running"));
        assert_eq!(s[5], (Stage::AnalyzeKey, "pending"));
        assert!(matches!(
            steps.iter().next().unwrap().1,
            StepState::Done { took } if took == Duration::from_secs(2)
        ));
    }

    #[test]
    fn progress_inside_a_step_only_moves_forward() {
        let t0 = Instant::now();
        let mut steps = JobSteps::planned(false, true);
        steps.on_progress(Stage::SepVocals, Some(0.0), t0);
        steps.on_progress(Stage::SepVocals, Some(0.6), t0);
        steps.on_progress(Stage::SepVocals, Some(0.4), t0);
        steps.on_progress(Stage::SepVocals, None, t0);
        steps.on_progress(Stage::Unknown, Some(0.9), t0);
        let ix = steps.current_ix().unwrap();
        assert!(matches!(
            steps.iter().nth(ix).unwrap().1,
            StepState::Running { fraction: Some(f), .. } if f == 0.6
        ));
    }
}
