//! The preview player on the done screen: listen to the original and each stem of the song just
//! processed, switching between them at the same moment of the song.
//!
//! ```text
//! Player       state and playback; `view()` makes its card
//!   ├─ view       the card: track buttons, waveform, controls
//!   ├─ track      what can be played, from the sidecar's `preview` list
//!   ├─ output     the sound device: play a track from a position
//!   ├─ envelope   loudness over time, decoded once per track in the background
//!   └─ waveform   draws an envelope as bars with a playhead
//! ```
//!
//! All tracks share one timeline, that of the files in the song folder. A track that starts
//! later on it (the original has no lead-in silence) carries its `lead_in`.

mod envelope;
mod output;
mod track;
mod view;
mod waveform;

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::time::Duration;

use nsh_core::element::create_root;
use nsh_core::prelude::*;
use vopre_env::CancelToken;
use vopre_protocol::PreviewTrack;

use self::envelope::Envelope;
use self::output::Output;
use self::track::{Track, first_result};
use self::waveform::BARS;
use crate::services::work;

/// How often the playhead moves while playing.
const TICK: Duration = Duration::from_millis(100);
/// How far the skip keys jump.
const SKIP: Duration = Duration::from_secs(5);

/// Why nothing plays. Not a text, so that the message follows the language.
#[derive(Debug, Clone, PartialEq)]
enum Problem {
    DeviceLost,
    Failed(String),
}

/// Made by the job screen for a finished job and closed when the result goes. Playing goes on
/// while its view is away (another tab); [`Player::close`] stops it.
#[derive(Clone, Copy)]
pub struct Player {
    /// Its own, under the owner that called [`Player::open`]; everything it starts belongs here.
    scope: Owner,
    tracks: Stored<Vec<Track>>,
    /// Same order as `tracks`; `None` until decoded (or when that failed).
    envelopes: Stored<Vec<Option<Envelope>>>,
    selected: Signal<usize>,
    /// Bars of the selected track, rebuilt when it or the timeline changes.
    bars: Signal<Vec<f32>>,
    /// Length of the longest track known so far; zero until the first one is decoded.
    timeline: Signal<Duration>,
    /// Where playback was at the last tick, or where it resumes.
    position: Signal<Duration>,
    /// Present while playing.
    output: Stored<Option<Output>>,
    /// Whether `output` is present, for the view.
    playing: Signal<bool>,
    ticker: Stored<Option<Spawned<()>>>,
    volume_pct: Signal<u32>,
    muted: Signal<bool>,
    problem: Signal<Option<Problem>>,
    /// The volume slider has the keyboard focus.
    on_slider: Signal<bool>,
    on_volume: Stored<Box<dyn Fn(u32)>>,
}

impl Player {
    /// `None` when there is nothing to play. `on_volume` gets the volume (0 to 100) whenever the
    /// user moves the slider: the job screen saves it in its options. Call it under the job
    /// screen's scope (`scope.run(|| Player::open(..))`).
    pub fn open(
        tracks: &[PreviewTrack],
        volume_pct: u32,
        on_volume: impl Fn(u32) + 'static,
    ) -> Option<Self> {
        if tracks.is_empty() {
            return None;
        }
        let tracks: Vec<Track> = tracks.iter().map(Track::from).collect();
        let (scope, mut player) = create_root(|| Self {
            scope: Owner::current(),
            envelopes: stored(vec![None; tracks.len()]),
            selected: signal(first_result(&tracks)),
            tracks: stored(tracks),
            bars: signal(vec![0.0; BARS]),
            timeline: signal(Duration::ZERO),
            position: signal(Duration::ZERO),
            output: stored(None),
            playing: signal(false),
            ticker: stored(None),
            volume_pct: signal(volume_pct.min(100)),
            muted: signal(false),
            problem: signal(None),
            on_slider: signal(false),
            on_volume: stored(Box::new(on_volume)),
        });
        player.scope = scope;
        player.load_envelopes();
        // A root outlives its maker, so end it with the job screen by hand.
        cleanup(move || player.close());
        Some(player)
    }

    /// Play or pause. The job screen's Space.
    pub fn toggle(self) {
        if self.playing.get_untracked() {
            self.position.set(self.now());
            self.stop();
        } else {
            self.play();
        }
    }

    /// The previous (-1) or next (1) track, at the same moment, going round at either end.
    /// Q and E.
    pub fn step_track(self, by: isize) {
        let count = self.tracks.with(|tracks| tracks.len()) as isize;
        let selected = self.selected.get_untracked() as isize;
        self.select((selected + by).rem_euclid(count) as usize);
    }

    /// Five seconds back or forward. A / D and the arrow keys.
    pub fn skip(self, forward: bool) {
        // Without a known length, `seek` could only go back to the start.
        if self.timeline.get_untracked().is_zero() {
            return;
        }
        let now = self.now();
        self.seek(if forward {
            now + SKIP
        } else {
            now.saturating_sub(SKIP)
        });
    }

    /// Whether the volume slider has the focus and uses the arrow keys itself. Tracked.
    pub fn uses_arrows(self) -> bool {
        self.on_slider.get()
    }

    /// Stop playing and free the sound device and everything else. Take the view away first.
    pub fn close(self) {
        if self.scope.is_live() {
            self.scope.dispose();
        }
    }

    /// Decode every track in the background, the selected one first.
    fn load_envelopes(self) {
        let selected = self.selected.get_untracked();
        let mut queue: Vec<(usize, Track)> = self.tracks.get().into_iter().enumerate().collect();
        queue.sort_by_key(|(ix, _)| *ix != selected);
        let cancel = CancelToken::new();
        let cancelled = cancel.clone();
        self.scope.run(|| cleanup(move || cancel.cancel()));
        work::run_with_progress(
            self.scope,
            move |report| {
                for (ix, track) in queue {
                    match Envelope::read(&track, &cancelled) {
                        Ok(Some(envelope)) => report((ix, envelope)),
                        Ok(None) => return,
                        Err(err) => log::warn!("no waveform: {err}"),
                    }
                }
            },
            move |batch| {
                let mut timeline = self.timeline.get_untracked();
                self.envelopes.with(|envelopes| {
                    for (ix, envelope) in batch {
                        timeline = timeline.max(envelope.end);
                        envelopes[ix] = Some(envelope);
                    }
                });
                self.timeline.set(timeline);
                self.refresh_bars();
            },
            |()| {},
        );
    }

    fn refresh_bars(self) {
        let selected = self.selected.get_untracked();
        let timeline = self.timeline.get_untracked();
        let bars = self.envelopes.with(|envelopes| match &envelopes[selected] {
            Some(envelope) => envelope.bars(timeline, BARS),
            None => vec![0.0; BARS],
        });
        self.bars.set(bars);
    }

    // -- playback -----------------------------------------------------------------------

    /// Where playback is, or resumes.
    fn now(self) -> Duration {
        self.output
            .with(|output| output.as_ref().map(Output::position))
            .unwrap_or_else(|| self.position.get_untracked())
    }

    fn play(self) {
        self.problem.set(None);
        let position = self.position.get_untracked();
        match Output::start(&self.track(), position, self.level()) {
            Ok(output) => {
                self.output.replace(Some(output));
                self.playing.set(true);
                self.start_ticker();
            }
            Err(err) => self.fail(err),
        }
    }

    /// Drop the output, which closes the sound device, and end the ticker.
    fn stop(self) {
        self.output.replace(None);
        self.playing.set(false);
        if let Some(ticker) = self.ticker.replace(None) {
            ticker.cancel();
        }
    }

    fn start_ticker(self) {
        let ticker = work::spawn_in(self.scope, async move {
            loop {
                timer(TICK).await;
                if !self.tick() {
                    break;
                }
            }
        });
        if let Some(before) = self.ticker.replace(Some(ticker)) {
            before.cancel();
        }
    }

    /// Follow the output; returns whether it is still playing.
    fn tick(self) -> bool {
        let Some((position, lost, finished)) = self.output.with(|output| {
            output
                .as_ref()
                .map(|output| (output.position(), output.device_lost(), output.finished()))
        }) else {
            return false;
        };
        if lost {
            self.position.set(position);
            self.problem.set(Some(Problem::DeviceLost));
        } else if finished {
            self.position.set(Duration::ZERO);
        } else {
            self.position.set(position);
            return true;
        }
        // Not `stop`: this runs in the ticker, which ends by itself.
        self.output.replace(None);
        self.playing.set(false);
        false
    }

    fn seek(self, position: Duration) {
        self.position
            .set(position.min(self.timeline.get_untracked()));
        self.restart_output();
    }

    fn select(self, ix: usize) {
        if self.selected.get_untracked() == ix {
            return;
        }
        self.position.set(self.now());
        self.selected.set(ix);
        self.problem.set(None);
        self.refresh_bars();
        self.restart_output();
    }

    /// While playing, make the output match `selected` and `position`.
    fn restart_output(self) {
        let (track, level) = (self.track(), self.level());
        let position = self.position.get_untracked();
        let switched = self.output.with(|output| match output {
            Some(output) => output.switch(&track, position, level),
            None => Ok(()),
        });
        if let Err(err) = switched {
            self.fail(err);
        }
    }

    fn fail(self, detail: String) {
        log::warn!("preview: {detail}");
        self.stop();
        self.problem.set(Some(Problem::Failed(detail)));
    }

    fn track(self) -> Track {
        let selected = self.selected.get_untracked();
        self.tracks.with(|tracks| tracks[selected].clone())
    }

    // -- volume -------------------------------------------------------------------------

    /// The volume to play at (0–1).
    fn level(self) -> f32 {
        if self.muted.get_untracked() {
            0.0
        } else {
            self.volume_pct.get_untracked() as f32 / 100.0
        }
    }

    /// The user moved the slider. That also ends a mute.
    fn set_volume(self, pct: u32) {
        let pct = pct.min(100);
        self.volume_pct.set(pct);
        self.muted.set(false);
        self.apply_volume();
        self.on_volume.with(|on_volume| on_volume(pct));
    }

    fn toggle_mute(self) {
        self.muted.set(!self.muted.get_untracked());
        self.apply_volume();
    }

    fn apply_volume(self) {
        let level = self.level();
        self.output.with(|output| {
            if let Some(output) = output {
                output.set_volume(level);
            }
        });
    }
}

type FileDecoder = rodio::Decoder<BufReader<File>>;

fn open_audio(path: &Path) -> Result<FileDecoder, String> {
    let file = File::open(path).map_err(|err| format!("{}: {err}", path.display()))?;
    rodio::Decoder::try_from(file).map_err(|err| format!("{}: {err}", path.display()))
}

/// A stereo 44.1 kHz WAV for tests: one loudness per tenth of a second.
#[cfg(test)]
fn write_test_wav(path: &Path, tenths: &[f32]) {
    const RATE: u32 = 44_100;
    let samples: Vec<i16> = tenths
        .iter()
        .flat_map(|level| {
            let level = (level * f32::from(i16::MAX)) as i16;
            // A square wave, so its loudness is exactly `level`.
            (0..RATE / 10).flat_map(move |i| [if i % 100 < 50 { level } else { -level }; 2])
        })
        .collect();
    let data = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + data).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes()); // PCM
    wav.extend(2u16.to_le_bytes()); // stereo
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 4).to_le_bytes());
    wav.extend(4u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(data.to_le_bytes());
    wav.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    std::fs::write(path, wav).unwrap();
}
