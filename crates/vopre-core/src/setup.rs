//! Setting up without any UI: prepare the environment, start the engine, download a tier's
//! models. The setup screen runs the blocking steps and moves the [`SetupModel`] along.

use std::path::Path;

use vopre_env::{CancelToken, DataDir, Progress, Ready, SourceMode, UPDATE_CHECK_STEP, Variant};
use vopre_protocol::SepMode;

use crate::closing::Work;
use crate::engine::Engine;
use crate::settings::Tier;

const MAX_LOG_LINES: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailedAt {
    Environment,
    Engine,
    Models,
}

/// The models each tier still needs, in `Tier::ALL` order.
pub type TierNeeds = [Vec<String>; 3];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Environment,
    Starting,
    /// Pick a tier.
    NeedModels {
        needs: TierNeeds,
    },
    Downloading {
        ids: Vec<String>,
    },
    Failed {
        at: FailedAt,
        message: String,
    },
    Cancelled {
        at: FailedAt,
    },
}

/// The separation models a tier needs that aren't on disk yet.
/// MIDI and de-reverb models download on demand when the user first enables MIDI.
pub fn tier_missing(engine: &Engine, tier: Tier) -> Vec<String> {
    engine.missing_for_separation(SepMode::from(tier))
}

pub fn tier_needs(engine: &Engine) -> TierNeeds {
    Tier::ALL.map(|t| tier_missing(engine, t))
}

pub fn tier_index(tier: Tier) -> usize {
    Tier::ALL.iter().position(|&t| t == tier).unwrap_or(1)
}

/// Blocking: make the data folder ready (uv, FFmpeg, the Python environment).
pub fn prepare_environment(
    root: &Path,
    source: &SourceMode,
    cancel: &CancelToken,
    report: &mut dyn FnMut(Progress),
) -> Result<Ready, vopre_env::Error> {
    let data = DataDir::open(root)?;
    let (variant, reason) = Variant::detect();
    report(Progress::Log(format!(
        "compute build: {} ({reason})",
        variant.extra()
    )));
    vopre_env::ensure_ready(&data, source, variant, cancel, report)
}

pub struct SetupModel {
    /// The tier picked on the models step (the saved one to start with).
    pub tier: Tier,
    /// Nothing picked the tier yet: choose it by the device once the engine reports it.
    tier_pending: bool,
    cpu_only: bool,
    pub phase: Phase,
    /// The step vopre-env is on (its own words, shown as detail).
    pub step: Option<String>,
    /// What is being downloaded, bytes so far, total bytes.
    pub download: Option<(String, u64, u64)>,
    pub log: Vec<String>,
    /// Stops the running step.
    pub cancel: CancelToken,
}

impl SetupModel {
    pub fn new(tier: Tier, tier_pending: bool) -> Self {
        Self {
            tier,
            tier_pending,
            cpu_only: false,
            phase: Phase::Environment,
            step: None,
            download: None,
            log: Vec::new(),
            cancel: CancelToken::new(),
        }
    }

    fn push_log(&mut self, line: String) {
        self.log.push(line);
        if self.log.len() > MAX_LOG_LINES {
            let extra = self.log.len() - MAX_LOG_LINES;
            self.log.drain(..extra);
        }
    }

    pub fn on_progress(&mut self, batch: Vec<Progress>) {
        for p in batch {
            match p {
                Progress::Step(step) => {
                    self.push_log(format!("» {step}"));
                    self.step = Some(step);
                    self.download = None;
                }
                Progress::Download { what, done, total } => {
                    self.download = Some((what, done, total));
                }
                Progress::Log(line) => self.push_log(line),
            }
        }
    }

    /// Returns the token that stops the step.
    pub fn begin_environment(&mut self) -> CancelToken {
        self.phase = Phase::Environment;
        self.step = None;
        self.download = None;
        self.cancel = CancelToken::new();
        self.cancel.clone()
    }

    pub fn environment_failed(&mut self, err: &vopre_env::Error) {
        self.fail(FailedAt::Environment, err);
    }

    pub fn begin_engine(&mut self) {
        self.phase = Phase::Starting;
        self.download = None;
    }

    /// The engine reported what it computes on. Returns the tier to save when it was still to be
    /// picked for this computer: Fast without a GPU, else the one setup started with.
    pub fn on_device(&mut self, use_gpu: bool) -> Option<Tier> {
        self.cpu_only = !use_gpu;
        if !std::mem::take(&mut self.tier_pending) {
            return None;
        }
        if self.cpu_only {
            self.tier = Tier::Fast;
        }
        Some(self.tier)
    }

    pub fn recommended_tier(&self) -> Tier {
        if self.cpu_only {
            Tier::Fast
        } else {
            Tier::Balanced
        }
    }

    /// The engine runs. Returns whether setup is done: the chosen tier has all its models.
    /// Otherwise the user picks a tier.
    pub fn engine_started(&mut self, needs: TierNeeds) -> bool {
        let done = needs[tier_index(self.tier)].is_empty();
        if !done {
            self.phase = Phase::NeedModels { needs };
        }
        done
    }

    /// `message` is the whole text to show; the traceback goes to the log.
    pub fn engine_failed(&mut self, message: String, traceback: Option<&str>) {
        if let Some(traceback) = traceback {
            self.push_log(traceback.to_string());
        }
        self.phase = Phase::Failed {
            at: FailedAt::Engine,
            message,
        };
    }

    /// Returns the token that stops the download.
    pub fn begin_download(&mut self, ids: Vec<String>) -> CancelToken {
        self.phase = Phase::Downloading { ids };
        self.download = None;
        self.cancel = CancelToken::new();
        self.cancel.clone()
    }

    /// A cancelled download goes back to picking a tier.
    pub fn download_failed(&mut self, err: &vopre_env::Error, needs: impl FnOnce() -> TierNeeds) {
        match err {
            vopre_env::Error::Cancelled => self.phase = Phase::NeedModels { needs: needs() },
            err => self.fail(FailedAt::Models, err),
        }
    }

    fn fail(&mut self, at: FailedAt, err: &vopre_env::Error) {
        self.phase = match err {
            vopre_env::Error::Cancelled => Phase::Cancelled { at },
            err => {
                self.push_log(err.to_string());
                Phase::Failed {
                    at,
                    message: err.to_string(),
                }
            }
        };
    }

    /// What closing the app would cut short. A step is only reported when there is something to
    /// install, so a normal start has none; the daily look for a newer yt-dlp doesn't count.
    pub fn unfinished(&self) -> Option<Work> {
        let step = self.step.as_deref();
        match self.phase {
            _ if self.cancel.is_cancelled() => None,
            Phase::Environment if step.is_some_and(|step| step != UPDATE_CHECK_STEP) => {
                Some(Work::Setup)
            }
            Phase::Downloading { .. } => Some(Work::Models),
            _ => None,
        }
    }

    /// Whether a program (uv) is installing, which quitting has to stop. Our own downloads end
    /// with the app, and go on from there the next time.
    pub fn runs_installer(&self) -> bool {
        self.phase == Phase::Environment && self.step.is_some() && self.download.is_none()
    }

    /// The step Retry starts from, when setup has stopped.
    pub fn stopped_at(&self) -> Option<FailedAt> {
        match &self.phase {
            Phase::Failed { at, .. } | Phase::Cancelled { at } => Some(*at),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn io_error() -> vopre_env::Error {
        std::io::Error::other("no network").into()
    }

    fn needs(fast: &[&str], balanced: &[&str]) -> TierNeeds {
        let ids = |list: &[&str]| list.iter().map(|s| s.to_string()).collect();
        [ids(fast), ids(balanced), Vec::new()]
    }

    #[test]
    fn progress_fills_the_step_the_bar_and_a_bounded_log() {
        let mut s = SetupModel::new(Tier::Balanced, false);
        s.on_progress(vec![
            Progress::Step("uv".into()),
            Progress::Download {
                what: "uv.zip".into(),
                done: 1,
                total: 2,
            },
        ]);
        assert_eq!(s.step.as_deref(), Some("uv"));
        assert_eq!(s.download, Some(("uv.zip".into(), 1, 2)));
        assert_eq!(s.log, ["» uv"]);
        s.on_progress(vec![Progress::Step("python".into())]);
        assert_eq!(s.download, None, "a new step has no bar yet");
        s.on_progress(
            (0..MAX_LOG_LINES)
                .map(|n| Progress::Log(n.to_string()))
                .collect(),
        );
        assert_eq!(s.log.len(), MAX_LOG_LINES);
        assert_eq!(s.log[0], "0", "the oldest lines go first");
    }

    #[test]
    fn environment_can_fail_be_cancelled_and_retried() {
        let mut s = SetupModel::new(Tier::Balanced, false);
        assert_eq!(s.stopped_at(), None);
        s.environment_failed(&io_error());
        assert_eq!(s.stopped_at(), Some(FailedAt::Environment));
        assert!(
            matches!(&s.phase, Phase::Failed { message, .. } if message.contains("no network"))
        );
        assert!(s.log[0].contains("no network"));

        s.cancel.cancel();
        let cancel = s.begin_environment();
        assert!(!cancel.is_cancelled(), "a retry gets a fresh token");
        s.environment_failed(&vopre_env::Error::Cancelled);
        assert_eq!(
            s.phase,
            Phase::Cancelled {
                at: FailedAt::Environment
            }
        );
        assert_eq!(s.log.len(), 1, "cancelling isn't logged");
    }

    #[test]
    fn a_started_engine_is_enough_when_the_tier_has_its_models() {
        let mut s = SetupModel::new(Tier::Quality, false);
        s.begin_engine();
        assert_eq!(s.phase, Phase::Starting);
        assert!(s.engine_started(needs(&["a"], &["b"])));

        s.tier = Tier::Fast;
        assert!(!s.engine_started(needs(&["a"], &["b"])));
        assert_eq!(
            s.phase,
            Phase::NeedModels {
                needs: needs(&["a"], &["b"])
            }
        );

        s.engine_failed("broken\nsee log".into(), Some("Traceback"));
        assert_eq!(s.stopped_at(), Some(FailedAt::Engine));
        assert_eq!(s.log, ["Traceback"]);
    }

    #[test]
    fn a_pending_tier_follows_the_device_once() {
        let mut s = SetupModel::new(Tier::Balanced, true);
        assert_eq!(s.recommended_tier(), Tier::Balanced);
        assert_eq!(s.on_device(false), Some(Tier::Fast));
        assert_eq!((s.tier, s.recommended_tier()), (Tier::Fast, Tier::Fast));
        s.tier = Tier::Quality;
        assert_eq!(s.on_device(false), None, "the user's pick stays");
        assert_eq!(s.tier, Tier::Quality);

        let mut s = SetupModel::new(Tier::Balanced, true);
        assert_eq!(s.on_device(true), Some(Tier::Balanced));

        let mut s = SetupModel::new(Tier::Quality, false);
        assert_eq!(s.on_device(false), None, "an older install has picked");
        assert_eq!((s.tier, s.recommended_tier()), (Tier::Quality, Tier::Fast));
    }

    #[test]
    fn closing_asks_while_something_is_installed() {
        let mut s = SetupModel::new(Tier::Fast, false);
        let step = |step: &str| vec![Progress::Step(step.into())];
        assert_eq!(s.unfinished(), None, "nothing to install so far");
        assert!(!s.runs_installer());
        s.on_progress(step(UPDATE_CHECK_STEP));
        assert_eq!(s.unfinished(), None);
        assert!(s.runs_installer());
        s.on_progress(step("Installing the Python environment"));
        assert_eq!(s.unfinished(), Some(Work::Setup));
        assert!(s.runs_installer());
        s.on_progress(vec![Progress::Download {
            what: "uv.zip".into(),
            done: 1,
            total: 2,
        }]);
        assert_eq!(s.unfinished(), Some(Work::Setup));
        assert!(!s.runs_installer(), "our own download");
        s.cancel.cancel();
        assert_eq!(s.unfinished(), None);

        s.begin_environment();
        s.on_progress(step("uv"));
        s.begin_engine();
        assert_eq!(s.unfinished(), None, "starting the engine");
        s.engine_started(needs(&["a"], &[]));
        assert_eq!(s.unfinished(), None, "the user picks a tier");
        s.begin_download(vec!["a".into()]);
        assert_eq!(s.unfinished(), Some(Work::Models));
        s.download_failed(&io_error(), || unreachable!());
        assert_eq!(s.unfinished(), None);
    }

    #[test]
    fn a_cancelled_download_returns_to_the_tiers() {
        let mut s = SetupModel::new(Tier::Fast, false);
        let cancel = s.begin_download(vec!["a".into()]);
        s.cancel.cancel();
        assert!(cancel.is_cancelled());
        s.download_failed(&vopre_env::Error::Cancelled, || needs(&["a"], &[]));
        assert!(matches!(s.phase, Phase::NeedModels { .. }));

        s.begin_download(vec!["a".into()]);
        s.download_failed(&io_error(), || {
            unreachable!("only asked for when cancelled")
        });
        assert_eq!(s.stopped_at(), Some(FailedAt::Models));
    }
}
