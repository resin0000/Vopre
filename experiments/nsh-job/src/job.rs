//! The job screen's state and a simulated job. Steps come from Vopre's own `job_steps.rs`; the
//! engine is replaced by a thread that reports the same stages.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use nsh_core::prelude::*;
use vopre_protocol::{JobMode, LyricLanguage, QuantizeGrid, QuantizeMode, Stage};

use crate::job_steps::{JobSteps, PlanSpec, StepState};

#[derive(Clone, Copy, PartialEq)]
pub enum SourceKind {
    File,
    Url,
    Song,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tier {
    Fast,
    Balanced,
    Quality,
}

#[derive(Clone, PartialEq)]
pub enum Run {
    Idle,
    Running {
        steps: Vec<(Stage, StepState)>,
        fraction: f64,
        started: Instant,
        cancelling: bool,
    },
    Done {
        took: Duration,
    },
    Cancelled {
        after: Option<Stage>,
    },
}

/// Every value is a signal, so the struct is `Copy` and any closure can hold it.
#[derive(Clone, Copy)]
pub struct Job {
    pub source: Signal<SourceKind>,
    pub file: Signal<Option<PathBuf>>,
    pub url: Signal<String>,
    pub tier: Signal<Tier>,
    pub bpm: Signal<Option<f64>>,
    pub midi: Signal<bool>,
    pub main_midi: Signal<bool>,
    pub backing_midi: Signal<bool>,
    pub drawer: Signal<bool>,
    pub auto_harmony: Signal<bool>,
    pub voices: Signal<f64>,
    pub quantize: Signal<f64>,
    pub quantize_mode: Signal<QuantizeMode>,
    pub grid: Signal<QuantizeGrid>,
    pub lyrics: Signal<bool>,
    pub lyric_language: Signal<LyricLanguage>,
    pub lyric_text: Signal<String>,
    pub run: Signal<Run>,
    cancel: Stored<Arc<AtomicBool>>,
}

impl Job {
    pub fn new() -> Self {
        Self {
            source: signal(SourceKind::Url),
            file: signal(None),
            url: signal(String::new()),
            tier: signal(Tier::Balanced),
            bpm: signal(Some(0.0)),
            midi: signal(true),
            main_midi: signal(true),
            backing_midi: signal(true),
            drawer: signal(true),
            auto_harmony: signal(false),
            voices: signal(2.0),
            quantize: signal(0.5),
            quantize_mode: signal(QuantizeMode::Smart),
            grid: signal(QuantizeGrid::ALL[0]),
            lyrics: signal(false),
            lyric_language: signal(LyricLanguage::Ja),
            lyric_text: signal(String::new()),
            run: signal(Run::Idle),
            cancel: stored(Arc::default()),
        }
    }

    pub fn busy(&self) -> bool {
        self.run.with(|r| matches!(r, Run::Running { .. }))
    }

    pub fn can_start(&self) -> bool {
        !self.busy()
            && match self.source.get() {
                SourceKind::File => self.file.with(Option::is_some),
                SourceKind::Url => self.url.with(|u| u.trim().starts_with("https://")),
                SourceKind::Song => false,
            }
    }

    pub fn cancel(&self) {
        if !self.busy() {
            return;
        }
        self.cancel.with(|c| c.store(true, Ordering::Relaxed));
        self.run.update(|r| {
            if let Run::Running { cancelling, .. } = r {
                *cancelling = true;
            }
        });
    }

    pub fn start(&self) {
        if !self.can_start() {
            return;
        }
        let job = *self;
        let midi = job.midi.get();
        let mut steps = JobSteps::from_plan(PlanSpec {
            mode: JobMode::Separate,
            cached_song: false,
            dereverb: true,
            run_main_midi: midi && job.main_midi.get(),
            run_backing_midi: midi && job.backing_midi.get(),
        });
        let stages: Vec<Stage> = steps.iter().map(|(s, _)| s).collect();
        let total = stages.len() as f64;
        let cancel = Arc::new(AtomicBool::new(false));
        job.cancel.replace(cancel.clone());
        let started = Instant::now();
        let snapshot = move |steps: &JobSteps, fraction, cancelling| Run::Running {
            steps: steps.iter().collect(),
            fraction,
            started,
            cancelling,
        };
        job.run.set(snapshot(&steps, 0.0, false));

        let (tx, rx) = flume::unbounded();
        let work = blocking(move || {
            let mut finished = None;
            for stage in stages {
                for tick in 0..=40_u32 {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(finished);
                    }
                    let _ = tx.send((stage, f64::from(tick) / 40.0));
                    std::thread::sleep(Duration::from_millis(20));
                }
                finished = Some(stage);
            }
            Ok(())
        });
        spawn(async move {
            while let Ok(first) = rx.recv_async().await {
                let mut last = first;
                steps.on_progress(first.0, Some(first.1), Instant::now());
                for next in rx.try_iter() {
                    steps.on_progress(next.0, Some(next.1), Instant::now());
                    last = next;
                }
                let index = steps.iter().position(|(s, _)| s == last.0).unwrap_or(0) as f64;
                let cancelling = job.run.with(|r| {
                    matches!(
                        r,
                        Run::Running {
                            cancelling: true,
                            ..
                        }
                    )
                });
                job.run
                    .set(snapshot(&steps, (index + last.1) / total, cancelling));
            }
            job.run.set(match work.await {
                Ok(Err(after)) => Run::Cancelled { after },
                _ => Run::Done {
                    took: started.elapsed(),
                },
            });
        });
    }
}
