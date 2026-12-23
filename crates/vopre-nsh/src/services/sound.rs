//! Short cues when a job ends: one for done, a different one for failed. The sounds are built
//! into the executable and played asynchronously by Windows; elsewhere this does nothing.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    Done,
    Failed,
}

impl Cue {
    fn wav(self) -> &'static [u8] {
        match self {
            Self::Done => include_bytes!("../../../vopre-app/sounds/done.wav"),
            Self::Failed => include_bytes!("../../../vopre-app/sounds/failed.wav"),
        }
    }
}

/// Start playing `cue` (stops any cue still playing) and return at once.
#[cfg(windows)]
pub fn play(cue: Cue) {
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    // SAFETY: with SND_MEMORY the first argument points at a whole WAV file in memory; the data
    // is 'static, so it outlives the asynchronous playback.
    let ok = unsafe {
        PlaySoundW(
            cue.wav().as_ptr().cast(),
            std::ptr::null_mut(),
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        )
    };
    if ok == 0 {
        log::warn!("could not play the {cue:?} sound");
    }
}

#[cfg(not(windows))]
pub fn play(cue: Cue) {
    let _ = cue.wav();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cues_are_distinct_wav_files() {
        for cue in [Cue::Done, Cue::Failed] {
            let wav = cue.wav();
            assert_eq!(&wav[..4], b"RIFF");
            assert_eq!(&wav[8..12], b"WAVE");
        }
        assert_ne!(Cue::Done.wav(), Cue::Failed.wav());
    }
}
