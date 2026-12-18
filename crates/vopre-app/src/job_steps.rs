//! The steps of a running job, as the job screen's stepper shows them: which ones the job will
//! go through, which one runs now (with its own progress when the sidecar measures it), how long
//! each finished one took, and which ones the sidecar skipped (cached stems or analysis).

use std::time::{Duration, Instant};

use vopre_protocol::Stage;

use crate::stage_text::STAGES;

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

impl JobSteps {
    /// The steps a job can go through. Redoing MIDI for a cached song has no source or
    /// separation steps; with de-reverb off there's no de-reverb step.
    pub fn planned(midi_only: bool, dereverb: bool) -> Self {
        let steps = STAGES
            .iter()
            .copied()
            .filter(|s| {
                !(midi_only
                    && matches!(
                        s,
                        Stage::ProbeSource
                            | Stage::PrepareAudio
                            | Stage::SepVocals
                            | Stage::SepKaraoke
                    ))
            })
            .filter(|s| dereverb || *s != Stage::Dereverb)
            .map(|s| (s, StepState::Pending))
            .collect();
        Self { steps }
    }

    pub fn iter(&self) -> impl Iterator<Item = (Stage, StepState)> + '_ {
        self.steps.iter().copied()
    }

    pub fn len(&self) -> usize {
        self.steps.len()
    }

    /// Index of the running step.
    #[cfg(test)]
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
    use super::{JobSteps, StepState};
    use std::time::{Duration, Instant};
    use vopre_protocol::Stage;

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
    fn planned_steps_follow_the_job() {
        assert_eq!(JobSteps::planned(false, true).len(), 11);
        let no_dereverb = JobSteps::planned(false, false);
        assert!(no_dereverb.iter().all(|(s, _)| s != Stage::Dereverb));
        let midi_only = JobSteps::planned(true, true);
        assert_eq!(midi_only.iter().next().unwrap().0, Stage::Dereverb);
        assert_eq!(midi_only.len(), 7);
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
