//! The pretend engine: the sidecar's protocol (JSON-RPC, one message per line) with made-up
//! answers. The model files come from a small web server on this machine.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use vopre_core::job::format_bpm;

const CANCELLED: i64 = -32800;
/// Size of every pretend model file.
const MODEL_BYTES: u64 = 24 * 1024 * 1024;
/// Installed from the start (their files are written then).
const INSTALLED: [&str; 4] = [
    "vocals_fast.onnx",
    "karaoke_fast.onnx",
    "vocals_balanced.onnx",
    "sep_lists",
];

/// What a pretend song has to play, each with the pitch of its tone.
const TRACKS: [(&str, f32); 4] = [
    ("original", 220.0),
    ("instrumental", 330.0),
    ("main_vocal", 440.0),
    ("backing_vocal", 550.0),
];
/// Stands for the tempo in the MIDI files of a pretend song.
const TEMPO_FILE: &str = "tempo.txt";

pub fn run(root: &Path) {
    let server = serve_models();
    let songs = root.join("songs");
    // Only the first has something to play.
    for name in ["First song", "二番目の曲"] {
        std::fs::create_dir_all(songs.join(name)).expect("songs can be written");
    }
    write_song(&songs.join("First song"), "70");
    // The request a `$/cancel` was sent for.
    let cancelled = Arc::new(AtomicU64::new(0));
    for line in std::io::stdin().lock().lines() {
        let Ok(message) = line.map(|line| serde_json::from_str::<Value>(&line).unwrap_or_default())
        else {
            return;
        };
        let (id, params) = (message["id"].clone(), message["params"].clone());
        match message["method"].as_str().unwrap_or_default() {
            "initialize" => reply(
                &id,
                json!({
                    "protocol": vopre_protocol::PROTOCOL_VERSION,
                    "pid": std::process::id(),
                    "sidecar_version": "demo", "python": "3.12.0", "torch": "2.8.0",
                    "onnxruntime": "1.22.0", "cpu_threads": 8, "load_seconds": 0.1,
                    "device": { "status": "cuda", "use_gpu": true, "gpu_name": "Demo GPU" },
                    "paths": { "data": root, "models": root.join("models"), "songs": songs },
                }),
            ),
            "models.catalog" => reply(&id, catalog(root, server)),
            "songs.list" => {
                let all: Vec<Value> = songs
                    .read_dir()
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|dir| {
                        let name = dir.file_name().to_string_lossy().into_owned();
                        json!({ "name": name, "dir": dir.path(), "can_redo": true })
                    })
                    .collect();
                reply(&id, json!({ "songs": all }));
            }
            "songs.info" => {
                let dir = songs.join(params["name"].as_str().unwrap_or("-"));
                reply(
                    &id,
                    json!({
                        "bpm": std::fs::read_to_string(dir.join(TEMPO_FILE)).unwrap_or_default(),
                        "preview": preview(&dir), "can_delete": true, "dir": dir,
                    }),
                );
            }
            "songs.delete" => {
                // Only what `run_job` or the start of the demo made.
                let dir = songs.join(params["name"].as_str().unwrap_or("-"));
                if dir.parent() == Some(songs.as_path()) {
                    let _ = std::fs::remove_dir_all(dir);
                }
                reply(&id, json!({ "kept": [] }));
            }
            "job.run" => {
                let (songs, cancelled) = (songs.clone(), cancelled.clone());
                std::thread::spawn(move || run_job(&id, &params, &songs, &cancelled));
            }
            "$/cancel" => {
                cancelled.store(params["id"].as_u64().unwrap_or(0), Ordering::SeqCst);
            }
            "shutdown" => {
                reply(&id, Value::Null);
                return;
            }
            _ if !id.is_null() => reply(&id, json!({})),
            _ => {}
        }
    }
}

fn send(message: Value) {
    let mut out = std::io::stdout().lock();
    // The app is gone when this fails, and stdin ends too.
    let _ = writeln!(out, "{message}").and_then(|()| out.flush());
}

fn reply(id: &Value, result: Value) {
    send(json!({ "jsonrpc": "2.0", "id": id, "result": result }));
}

fn run_job(id: &Value, params: &Value, songs: &Path, cancelled: &AtomicU64) {
    let mut stages = vec!["probe_source", "prepare_audio", "sep_vocals", "sep_karaoke"];
    if !params["dereverb"].is_null() {
        stages.push("dereverb");
    }
    stages.extend(["beat_grid", "analyze_key", "pad_stems"]);
    for (wanted, stage) in [
        ("run_main_midi", "main_midi"),
        ("run_backing_midi", "backing_midi"),
    ] {
        if params[wanted] == true {
            stages.push(stage);
        }
    }
    stages.push(if params["mode"] == "mmo" {
        "mix_mmo"
    } else {
        "export"
    });
    for (ix, stage) in stages.iter().enumerate() {
        for step in 0..=10_u32 {
            if id.as_u64() == Some(cancelled.load(Ordering::SeqCst)) {
                send(json!({
                    "jsonrpc": "2.0", "id": id,
                    "error": { "code": CANCELLED, "message": "cancelled" },
                }));
                return;
            }
            let inside = f64::from(step) / 10.0;
            send(json!({
                "jsonrpc": "2.0", "method": "job.progress",
                "params": {
                    "request": id, "stage": stage, "step_fraction": inside,
                    "fraction": (ix as f64 + inside) / stages.len() as f64,
                },
            }));
            std::thread::sleep(Duration::from_millis(120));
        }
    }
    let picked = params["source"]["song"].as_str();
    let song = picked.unwrap_or("Demo song");
    let bpm = match params["midi"]["manual_bpm"].as_f64() {
        Some(bpm) if bpm >= 20.0 => format_bpm(bpm),
        _ => "128".into(),
    };
    let dir = songs.join(song);
    write_song(&dir, &bpm);
    reply(
        id,
        json!({
            "song": song, "song_dir": dir, "mode": params["mode"],
            "reused_stems": picked.is_some(), "bpm": bpm, "pad_sec": 0.0, "backing_voices": 2,
            "summary_md": { "en": format!("**{song}**\n\n- {bpm} BPM\n- A minor") },
            "key": { "en": "A minor" },
            "stems": {
                "instrumental": dir.join("instrumental.wav"),
                "main_vocal": dir.join("main_vocal.wav"),
                "backing_vocal": dir.join("backing_vocal.wav"),
            },
            "midi": {}, "preview": preview(&dir),
        }),
    );
}

fn write_song(dir: &Path, bpm: &str) {
    std::fs::create_dir_all(dir).expect("songs can be written");
    std::fs::write(dir.join(TEMPO_FILE), bpm).expect("songs can be written");
    for (kind, pitch) in TRACKS {
        let path = dir.join(format!("{kind}.wav"));
        std::fs::write(path, tone(pitch, 20)).expect("songs can be written");
    }
}

/// The files of a song that are there to play.
fn preview(dir: &Path) -> Vec<Value> {
    TRACKS
        .iter()
        .map(|(kind, _)| (kind, dir.join(format!("{kind}.wav"))))
        .filter(|(_, path)| path.exists())
        .map(|(kind, path)| json!({ "kind": kind, "path": path }))
        .collect()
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

/// Three presets like the real ones, and 170 more models for the library's list.
fn catalog(root: &Path, server: u16) -> Value {
    let mut models = serde_json::Map::new();
    let mut separators = serde_json::Map::new();
    let mut add = |id: &str, name: &str| {
        let file = root.join("models").join(id.replace(':', "_"));
        if INSTALLED.contains(&id) && !file.exists() {
            std::fs::write(&file, vec![0; MODEL_BYTES as usize]).expect("models can be written");
        }
        let path = id.replace(':', "_");
        models.insert(
            id.into(),
            json!({
                "name": name, "size_mb": MODEL_BYTES / 1024 / 1024,
                "files": [{
                    "url": format!("http://127.0.0.1:{server}/{path}"),
                    "path": path, "size": MODEL_BYTES, "sha256": null,
                }],
            }),
        );
    };
    let mut separator = |id: &str, name: &str, arch: &str, step: Option<&str>, sdr: f64| {
        let stems = match step {
            Some("dereverb") => ["dry", "reverb"],
            _ => ["vocals", "instrumental"],
        };
        separators.insert(
            id.into(),
            json!({
                "name": name, "arch": arch, "stems": stems, "sdr": { "vocals": sdr },
                "steps": step.into_iter().collect::<Vec<_>>(),
            }),
        );
    };
    for tier in ["fast", "balanced", "quality"] {
        for step in ["vocals", "karaoke", "dereverb"] {
            let (id, name) = (format!("{step}_{tier}.onnx"), format!("Demo {step} {tier}"));
            add(&id, &name);
            separator(&id, &name, "MDX", Some(step), 9.0);
        }
    }
    let archs = ["MDX", "MDXC", "VR", "Demucs"];
    for n in 1..=170_usize {
        let (id, name) = (format!("extra_{n}.onnx"), format!("Extra model {n}"));
        let step = [Some("vocals"), Some("karaoke"), Some("dereverb"), None][n % 4];
        add(&id, &name);
        separator(&id, &name, archs[n % 4], step, 5.0 + (n % 60) as f64 / 10.0);
    }
    for (id, name) in [
        ("game:small", "GAME small"),
        ("game:medium", "GAME medium"),
        ("game:large", "GAME large"),
        ("lyric_ja", "Lyrics (ja)"),
        ("lyric_zh", "Lyrics (zh)"),
        ("beat_this", "Beat This"),
        ("sep_lists", "Model lists"),
    ] {
        add(id, name);
    }
    let by_tier = |make: &dyn Fn(&str) -> Value| {
        json!({
            "fast": make("fast"), "balanced": make("balanced"), "quality": make("quality"),
        })
    };
    json!({
        "sep_modes": by_tier(&|tier| {
            json!([format!("vocals_{tier}.onnx"), format!("karaoke_{tier}.onnx")])
        }),
        "dereverb_tiers": by_tier(&|tier| {
            let id = format!("dereverb_{tier}.onnx");
            json!({ "balanced": id, "heavy": id })
        }),
        "game_sizes": {
            "small": ["game:small"], "medium": ["game:medium"], "large": ["game:large"],
        },
        "lyric_models": { "ja": ["lyric_ja"], "zh": ["lyric_zh"] },
        "shared": ["beat_this", "sep_lists"],
        "models": models, "separators": separators,
    })
}

/// Answers every request with [`MODEL_BYTES`] zeros in about four seconds. Returns its port.
fn serve_models() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a port on this machine");
    let port = listener.local_addr().expect("it has a port").port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || serve(stream));
        }
    });
    port
}

fn serve(mut stream: TcpStream) -> std::io::Result<()> {
    let mut request = String::new();
    let mut reader = BufReader::new(stream.try_clone()?).take(16 * 1024);
    reader.read_line(&mut request)?;
    let is_head = request.starts_with("HEAD");
    // The headers, which don't matter here, up to the empty line.
    let mut line = String::new();
    while reader.read_line(&mut line)? > 2 {
        line.clear();
    }
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Length: {MODEL_BYTES}\r\nConnection: close\r\n\r\n"
    )?;
    if !is_head {
        let chunk = vec![0; MODEL_BYTES as usize / 80];
        for _ in 0..80 {
            stream.write_all(&chunk)?;
            std::thread::sleep(Duration::from_millis(50));
        }
        stream.write_all(&vec![0; MODEL_BYTES as usize % 80])?;
    }
    stream.flush()
}
