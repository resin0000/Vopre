//! The songs of the pretend engine: those that are there from the start, and what it tells about any.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

/// What a pretend song has to play, each with the pitch of its tone.
const STEMS: [(&str, f32); 4] = [
    ("original", 220.0),
    ("instrumental", 330.0),
    ("main_vocal", 440.0),
    ("backing_vocal", 550.0),
];
const BACKING_TRACK: (&str, f32) = ("mmo", 275.0);
/// Stands for the tempo in the MIDI files of a pretend song. A song without it has no MIDI.
const TEMPO_FILE: &str = "tempo.txt";
const LYRICS_FILE: &str = "08_Lyrics.txt";
/// In a song's cache: the folder of the song it belongs to.
const OWNER_FILE: &str = "owner.txt";
/// The folder with new songs, and a second one, like another output folder.
const HERE: &str = "songs";
const ELSEWHERE: &str = "elsewhere";

/// Reading this one fails the first time.
pub const FAILS_ONCE: &str = "Fails to open once";
/// Reading this one takes a few seconds.
pub const SLOW: &str = "Slow to open";
/// Deleting this one fails.
pub const STAYS: &str = "Fails to be deleted";
/// The engine knows little about this one, and won't delete it.
const UNKNOWN: &str = "Little is known, not to be deleted";

/// A song that is there from the start.
struct Start {
    folder: &'static str,
    name: &'static str,
    days_ago: u64,
    bpm: Option<&'static str>,
    cached: bool,
    /// Seconds of audio.
    stems: u32,
    backing_track: u32,
    lyrics: bool,
}

const PLAIN: Start = Start {
    folder: HERE,
    name: "",
    days_ago: 0,
    bpm: Some("96"),
    cached: true,
    stems: 20,
    backing_track: 0,
    lyrics: false,
};

/// Two share a name, so only one of them has the cache.
const SONGS: [Start; 12] = [
    Start {
        name: "First song",
        bpm: Some("70"),
        lyrics: true,
        ..PLAIN
    },
    Start {
        folder: ELSEWHERE,
        name: "First song",
        days_ago: 1,
        cached: false,
        ..PLAIN
    },
    Start {
        name: "Cache cleaned up",
        days_ago: 1,
        bpm: Some("120"),
        cached: false,
        backing_track: 20,
        lyrics: true,
        ..PLAIN
    },
    Start {
        name: "No MIDI",
        days_ago: 2,
        bpm: None,
        ..PLAIN
    },
    // Twice its tempo is more than the engine takes.
    Start {
        name: "Too fast to double",
        days_ago: 3,
        bpm: Some("220"),
        ..PLAIN
    },
    // Nothing to play.
    Start {
        name: "二番目の曲",
        days_ago: 9,
        bpm: None,
        stems: 0,
        ..PLAIN
    },
    Start {
        name: "Only a backing track",
        days_ago: 12,
        bpm: None,
        stems: 0,
        backing_track: 20,
        ..PLAIN
    },
    Start {
        name: UNKNOWN,
        days_ago: 20,
        ..PLAIN
    },
    Start {
        name: FAILS_ONCE,
        days_ago: 25,
        ..PLAIN
    },
    Start {
        name: SLOW,
        days_ago: 30,
        ..PLAIN
    },
    Start {
        name: STAYS,
        days_ago: 35,
        ..PLAIN
    },
    Start {
        name: "A song with a name that is far too long for one line, however wide the window may be \
               made on this or on any other screen",
        days_ago: 40,
        backing_track: 20,
        lyrics: true,
        ..PLAIN
    },
];
/// More songs, so that the list scrolls.
const OLDER: u64 = 30;

/// Write the songs that are there from the start.
pub fn write_all(root: &Path) {
    for song in &SONGS {
        write(root, song.name, song);
    }
    for n in 1..=OLDER {
        let song = Start {
            days_ago: 40 + n * 15,
            stems: 2,
            ..PLAIN
        };
        write(root, &format!("Older song {n}"), &song);
    }
}

fn write(root: &Path, name: &str, song: &Start) {
    let dir = root.join(song.folder).join(name);
    fs::create_dir_all(&dir).expect("songs can be written");
    if song.stems > 0 {
        write_stems(&dir, song.stems);
    }
    if song.backing_track > 0 {
        write_backing_track(&dir, song.backing_track);
    }
    if let Some(bpm) = song.bpm {
        write_midi(&dir, bpm);
    }
    if song.lyrics {
        write_lyrics(&dir);
    }
    let mut folders = vec![dir.clone()];
    if song.cached {
        write_cache(root, &dir);
        folders.push(cache_of(root, &dir));
    }
    let made = SystemTime::now() - Duration::from_secs(song.days_ago * 24 * 60 * 60);
    for file in folders.iter().flat_map(|folder| files(folder)) {
        let file = fs::File::options().write(true).open(file);
        file.and_then(|file| file.set_modified(made))
            .expect("songs can be written");
    }
}

pub fn write_stems(dir: &Path, seconds: u32) {
    for (kind, pitch) in STEMS {
        write_track(dir, kind, tone(pitch, seconds));
    }
}

pub fn write_backing_track(dir: &Path, seconds: u32) {
    let (kind, pitch) = BACKING_TRACK;
    write_track(dir, kind, tone(pitch, seconds));
}

pub fn write_midi(dir: &Path, bpm: &str) {
    fs::write(dir.join(TEMPO_FILE), bpm).expect("songs can be written");
}

pub fn write_lyrics(dir: &Path) {
    fs::write(dir.join(LYRICS_FILE), "la la la").expect("songs can be written");
}

fn write_track(dir: &Path, kind: &str, wav: Vec<u8>) {
    fs::write(track(dir, kind), wav).expect("songs can be written");
}

fn track(dir: &Path, kind: &str) -> PathBuf {
    dir.join(format!("{kind}.wav"))
}

fn files(folder: &Path) -> Vec<PathBuf> {
    let all = folder.read_dir().into_iter().flatten().flatten();
    all.map(|file| file.path()).collect()
}

/// The answer to `songs.list`.
pub fn list(root: &Path) -> Value {
    let folders = [HERE, ELSEWHERE].map(|folder| files(&root.join(folder)));
    let songs = folders.iter().flatten().map(|dir| {
        let name = dir.file_name().unwrap_or_default();
        json!({
            "name": name.to_string_lossy(), "dir": dir, "modified": modified(root, dir),
            "has_stems": track(dir, "instrumental").exists(),
            "has_midi": dir.join(TEMPO_FILE).exists(),
            "has_lyrics": dir.join(LYRICS_FILE).exists(),
            "has_mmo": track(dir, BACKING_TRACK.0).exists(),
            "can_redo": has_cache(root, dir),
        })
    });
    json!({ "songs": songs.collect::<Vec<_>>() })
}

/// The answer to `songs.info`. Tempo, key and voices are found with MIDI only, and stems without
/// MIDI have no lead-in.
pub fn info(root: &Path, dir: &Path) -> Value {
    let bpm = fs::read_to_string(dir.join(TEMPO_FILE)).ok();
    let is_known = !dir.ends_with(UNKNOWN);
    let has_midi = bpm.is_some();
    let has_stems = track(dir, "instrumental").exists();
    json!({
        "can_redo": has_cache(root, dir), "can_delete": is_known,
        "has_midi": has_midi, "has_main_midi": has_midi, "has_backing_midi": has_midi,
        "bpm": bpm.unwrap_or_default(),
        "lead_in_sec": (is_known && has_stems).then_some(if has_midi { 0.35 } else { 0.0 }),
        "key": (is_known && has_midi).then(|| json!({ "en": "A minor" })),
        "backing_voices": (is_known && has_midi).then_some(2),
        "preview": preview(dir), "dir": dir,
    })
}

/// Only a folder that this engine made. The folder of a song goes with its cache.
pub fn delete(root: &Path, dir: &Path) {
    let known = [HERE, ELSEWHERE].map(|folder| root.join(folder));
    if known.iter().any(|folder| dir.parent() == Some(folder)) {
        if has_cache(root, dir) {
            let _ = fs::remove_dir_all(cache_of(root, dir));
        }
        let _ = fs::remove_dir_all(dir);
    }
}

/// When its newest file was written; without any, its cache.
fn modified(root: &Path, dir: &Path) -> u64 {
    let newest = |folder: &Path| {
        let times = files(folder).into_iter().filter_map(|file| {
            let time = file.metadata().ok()?.modified().ok()?;
            Some(time.duration_since(UNIX_EPOCH).ok()?.as_secs())
        });
        times.max()
    };
    newest(dir)
        .or_else(|| newest(&cache_of(root, dir)))
        .unwrap_or(0)
}

/// As the engine does it: the cache is found by the song's name alone.
fn cache_of(root: &Path, dir: &Path) -> PathBuf {
    let caches = root.join("cache").join("songs");
    caches.join(dir.file_name().unwrap_or_default())
}

fn has_cache(root: &Path, dir: &Path) -> bool {
    let owner = fs::read_to_string(cache_of(root, dir).join(OWNER_FILE));
    owner.is_ok_and(|owner| Path::new(&owner) == dir)
}

pub fn write_cache(root: &Path, dir: &Path) {
    let cache = cache_of(root, dir);
    fs::create_dir_all(&cache).expect("the cache can be written");
    fs::write(cache.join(OWNER_FILE), dir.to_string_lossy().as_bytes())
        .expect("the cache can be written");
}

/// The files of a song that are there to play.
pub fn preview(dir: &Path) -> Vec<Value> {
    let kinds = STEMS.iter().chain([&BACKING_TRACK]);
    let tracks = kinds.map(|(kind, _)| (kind, track(dir, kind)));
    let mut preview: Vec<Value> = tracks
        .filter(|(_, path)| path.exists())
        .map(|(kind, path)| json!({ "kind": kind, "path": path }))
        .collect();
    let duet = DUET.map(|kind| (kind, dir.join(format!("{kind}.wav"))));
    preview.extend(
        duet.into_iter()
            .filter(|(_, path)| path.exists())
            .map(|(kind, path)| json!({ "kind": kind, "path": path })),
    );
    preview
}

const DUET: [&str; 4] = ["male_lead", "male_harmony", "female_lead", "female_harmony"];

/// The four stems of a duet: copies of the main vocal.
pub fn write_duet(dir: &Path) {
    for kind in DUET {
        let _ = fs::copy(dir.join("main_vocal.wav"), dir.join(format!("{kind}.wav")));
    }
}

/// A mono 16-bit WAV of `seconds` of a tone that gets louder and quieter, so it has a waveform.
fn tone(pitch: f32, seconds: u32) -> Vec<u8> {
    const RATE: u32 = 22_050;
    let samples = RATE * seconds;
    let size = samples * 2;
    let mut wav = Vec::with_capacity(44 + size as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + size).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16_u32.to_le_bytes());
    wav.extend([1_u16, 1].iter().flat_map(|n| n.to_le_bytes()));
    wav.extend([RATE, RATE * 2].iter().flat_map(|n| n.to_le_bytes()));
    wav.extend([2_u16, 16].iter().flat_map(|n| n.to_le_bytes()));
    wav.extend(b"data");
    wav.extend(size.to_le_bytes());
    for ix in 0..samples {
        let at = ix as f32 / RATE as f32;
        let loudness = 0.02 + 0.08 * (at * 0.9).sin().abs();
        let sample = (at * pitch * std::f32::consts::TAU).sin() * loudness;
        wav.extend(((sample * f32::from(i16::MAX)) as i16).to_le_bytes());
    }
    wav
}
