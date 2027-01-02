//! Texts of the bar. Call them inside a closure, like `t!`.

use vopre_core::bar::{BarJob, BarState, Output, Ready};
use vopre_core::job::{JobKind, JobTitle, MissingModels, StartPage};
use vopre_core::library::{DownloadOutcome, DownloadProgress};
use vopre_core::settings::Tier;
use vopre_core::units;
use vopre_protocol::{JobMode, SepMode, Stage};

use crate::job::texts::job_error;
use crate::shared::{stage_text, tier_label};
use crate::t;

/// Between two facts on one line.
const DOT: &str = " · ";

// -- the job ----------------------------------------------------------------------------

pub(super) fn song(title: &JobTitle) -> String {
    match title {
        JobTitle::Name(name) => name.clone(),
        JobTitle::Link => t!("bar.link"),
    }
}

/// "Separating stems · Evening demo".
pub(super) fn about(job: Option<&BarJob>) -> String {
    let Some(BarJob { kind, mode, title }) = job else {
        return t!("job.preparing");
    };
    let task = match (kind, mode) {
        (JobKind::Tempo, _) => t!("bar.task.tempo"),
        (_, JobMode::Mmo) => t!("bar.task.mmo"),
        (JobKind::Redo, JobMode::Separate) => t!("bar.task.redo"),
        (JobKind::New, JobMode::Separate) => t!("bar.task.separate"),
    };
    [task, song(title)].join(DOT)
}

/// `what` and the song it is about, if that is known.
fn with_song(what: String, job: Option<&BarJob>) -> String {
    match job {
        Some(job) => [what, song(&job.title)].join(DOT),
        None => what,
    }
}

/// "Step 3 of 9 · Separating vocals".
pub(super) fn step(step: Option<(usize, usize)>, stage: Option<Stage>) -> String {
    let stage = stage.map_or_else(|| t!("job.preparing"), stage_text::label);
    match step {
        Some((at, count)) => [t!("bar.step", at = at, count = count), stage].join(DOT),
        None => stage,
    }
}

/// Never more than is done: 99.9% isn't 100%.
pub(super) fn percent(fraction: f64) -> String {
    format!("{:.0}%", (fraction.clamp(0.0, 1.0) * 100.0).floor())
}

// -- downloads --------------------------------------------------------------------------

/// "Demo vocals · 12 MB of 24 MB". A `total` of 0 isn't known.
pub(super) fn download(what: &str, done: u64, total: u64) -> String {
    let amount = if total == 0 {
        units::bytes(done)
    } else {
        t!(
            "bar.amount",
            done = units::bytes(done),
            total = units::bytes(total)
        )
    };
    if what.is_empty() {
        amount
    } else {
        [what, &amount].join(DOT)
    }
}

pub(super) fn library_download(progress: &DownloadProgress) -> String {
    let what = progress.current.as_deref().unwrap_or_default();
    download(what, progress.received, progress.bytes.unwrap_or(0))
}

/// The title and the line under it.
pub(super) fn library_ended(outcome: &DownloadOutcome) -> (String, Option<String>) {
    match outcome {
        DownloadOutcome::Installed => (t!("bar.library.installed"), None),
        DownloadOutcome::Cancelled => (
            t!("bar.library.cancelled"),
            Some(t!("bar.library.cancelled_note")),
        ),
        DownloadOutcome::Failed(detail) => (t!("bar.library.failed"), Some(detail.clone())),
        DownloadOutcome::SomeFailed { count, name, .. } => (
            t!("bar.library.failed"),
            Some(t!("bar.library.some_failed", count = count, name = name)),
        ),
    }
}

// -- Start ------------------------------------------------------------------------------

pub(super) fn start(page: Option<StartPage>) -> String {
    match page {
        Some(StartPage::Redo(JobMode::Separate)) => t!("bar.redo"),
        Some(StartPage::Create(JobMode::Mmo) | StartPage::Redo(JobMode::Mmo)) => {
            t!("bar.make_track")
        }
        Some(StartPage::Create(JobMode::Separate)) | None => t!("bar.separate"),
    }
}

/// "Stems, MIDI, DAW project · Balanced · 24 MB to download first".
pub(super) fn ready(ready: &Ready) -> String {
    let outputs: Vec<String> = ready.makes.iter().copied().map(output).collect();
    let outputs = capitalized(&outputs.join(&t!("bar.makes.comma")));
    let quality = ready.quality.map(|mode| match mode {
        SepMode::Fast => tier_label(Tier::Fast),
        SepMode::Balanced => tier_label(Tier::Balanced),
        SepMode::Quality => tier_label(Tier::Quality),
        SepMode::Custom => t!("job.sep.manual"),
    });
    let parts = [Some(outputs), quality, missing(&ready.missing)];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    parts.join(DOT)
}

fn missing(missing: &MissingModels) -> Option<String> {
    if missing.ids.is_empty() {
        None
    } else if missing.unknown > 0 {
        Some(t!("job.models.to_download_unknown"))
    } else {
        let size = units::bytes(missing.bytes);
        Some(t!("job.models.to_download", size = size))
    }
}

fn output(output: Output) -> String {
    match output {
        Output::Stems => t!("bar.makes.stems"),
        Output::Duet => t!("bar.makes.duet"),
        Output::BackingTrack => t!("bar.makes.backing_track"),
        Output::Midi => t!("bar.makes.midi"),
        Output::Lyrics => t!("bar.makes.lyrics"),
        Output::Project => t!("bar.makes.project"),
        Output::Score => t!("bar.makes.score"),
        Output::Video => t!("bar.makes.video"),
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

// -- how it ended -----------------------------------------------------------------------

pub(super) fn done(job: Option<&BarJob>) -> String {
    match job {
        Some(job) => t!("bar.done", song = song(&job.title)),
        None => t!("job.done.title"),
    }
}

pub(super) fn took(took: std::time::Duration, reused_stems: bool) -> String {
    let took = t!("bar.took", time = units::elapsed(took));
    if reused_stems {
        [took, t!("bar.reused")].join(DOT)
    } else {
        took
    }
}

pub(super) fn failed(job: Option<&BarJob>) -> String {
    with_song(t!("job.failed.title"), job)
}

pub(super) fn cancelled(job: Option<&BarJob>) -> String {
    with_song(t!("job.cancelled.title"), job)
}

pub(super) fn cancelled_note(after: Option<Stage>, download: bool) -> String {
    match after {
        _ if download => t!("bar.cancelled.download"),
        Some(stage) => t!("bar.cancelled.after", step = stage_text::label(stage)),
        None => t!("bar.cancelled.before"),
    }
}

// -- for screen readers -----------------------------------------------------------------

/// What is said when it changes. `None` while Start shows, which is read with its button.
pub(super) fn spoken(state: &BarState) -> Option<String> {
    Some(match state {
        BarState::Nothing | BarState::Ready(_) | BarState::NoSong | BarState::Blocked(_) => {
            return None;
        }
        BarState::Downloading { .. } => t!("job.downloading.title"),
        BarState::LibraryDownload(progress) if progress.cancelling => t!("common.cancelling"),
        BarState::LibraryDownload(_) => t!("job.downloading.title"),
        BarState::Running(running) => about(running.job.as_ref()),
        BarState::Cancelling { .. } => t!("common.cancelling"),
        BarState::Done { job, .. } => done(job.as_ref()),
        BarState::Failed { job, error, .. } => {
            format!("{}. {}", failed(job.as_ref()), job_error(error))
        }
        BarState::Cancelled { job, .. } => cancelled(job.as_ref()),
        BarState::LibraryEnded(outcome) => match library_ended(outcome) {
            (title, Some(note)) => format!("{title}. {note}"),
            (title, None) => title,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(kind: JobKind, mode: JobMode) -> BarJob {
        BarJob {
            kind,
            mode,
            title: JobTitle::Name("Evening demo".into()),
        }
    }

    // The language is one for the whole test program, so these don't look at the words.

    #[test]
    fn a_job_is_named_with_its_song() {
        let mut seen = Vec::new();
        for (kind, mode) in [
            (JobKind::New, JobMode::Separate),
            (JobKind::New, JobMode::Mmo),
            (JobKind::Redo, JobMode::Separate),
            (JobKind::Tempo, JobMode::Separate),
        ] {
            let text = about(Some(&job(kind, mode)));
            assert!(text.ends_with(" · Evening demo"), "{text}");
            assert!(!seen.contains(&text), "{text}");
            seen.push(text);
        }
    }

    #[test]
    fn a_percentage_is_not_ahead_of_the_work() {
        assert_eq!(percent(0.0), "0%");
        assert_eq!(percent(0.706), "70%");
        assert_eq!(percent(0.999), "99%");
        assert_eq!(percent(1.0), "100%");
        assert_eq!(percent(1.2), "100%");
    }

    #[test]
    fn an_unknown_size_is_left_out() {
        let known = download("A model", 1024, 2048);
        let unknown = download("A model", 1024, 0);
        assert!(known.contains(&units::bytes(2048)), "{known}");
        assert_eq!(unknown, format!("A model · {}", units::bytes(1024)));
        assert_eq!(download("", 1024, 0), units::bytes(1024));
    }

    #[test]
    fn only_the_first_letter_is_made_a_capital() {
        assert_eq!(capitalized("lyrics, MIDI"), "Lyrics, MIDI");
        assert_eq!(capitalized("音軌"), "音軌");
        assert_eq!(capitalized(""), "");
    }

    #[test]
    fn progress_is_not_spoken_again() {
        let at = |done| BarState::Downloading {
            job: None,
            what: format!("model {done}"),
            done,
            total: 100,
        };
        assert_eq!(spoken(&at(1)), spoken(&at(50)));
        assert_eq!(spoken(&BarState::NoSong), None);
    }
}
