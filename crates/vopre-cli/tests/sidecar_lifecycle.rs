//! End-to-end lifecycle tests against a real data folder. They need a set-up folder
//! (`vopre-cli --data-dir D setup` and `models`) and a test song, so they are ignored by default:
//!
//!   $env:VOPRE_TEST_DATA_DIR = ".data"; cargo test -p vopre-cli -- --ignored --test-threads 1
//!
//! The song is `<data>/test/Synthetic_Test.wav` (any song works).

// Clippy only knows `#[test]` functions as tests, not their helpers.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use vopre_env::{DataDir, SourceMode, Variant};
use vopre_protocol::{
    Initialize, InitializeParams, JobMode, JobRun, JobRunParams, MidiSettings, MmoFormat,
    Notification, Ping, SepMode, Source,
};
use vopre_sidecar::{Error, Event, Sidecar};

fn start() -> Option<(Sidecar, flume::Receiver<Event>, u32, PathBuf)> {
    let Some(dir) = std::env::var_os("VOPRE_TEST_DATA_DIR") else {
        eprintln!("VOPRE_TEST_DATA_DIR not set; skipping");
        return None;
    };
    let data = DataDir::open(dir).unwrap();
    let song = data.root().join("test").join("Synthetic_Test.wav");
    assert!(song.is_file(), "missing test song {}", song.display());
    let ready = vopre_env::ensure_ready(
        &data,
        &SourceMode::Embedded,
        Variant::detect().0,
        &vopre_env::CancelToken::new(),
        &mut |_| {},
    )
    .unwrap();
    let (sidecar, events) = Sidecar::spawn(ready.sidecar_command()).unwrap();
    let info = sidecar
        .request::<Initialize>(&InitializeParams::new(None))
        .unwrap()
        .wait_timeout(Duration::from_secs(300))
        .unwrap();
    Some((sidecar, events, info.pid, song))
}

fn job(song: PathBuf) -> JobRunParams {
    JobRunParams {
        source: Source::File(song),
        sep_mode: SepMode::Fast,
        custom_sep: None,
        dereverb: None,
        reuse_stem_cache: false,
        keep_video: false,
        simplify_title: true,
        midi: MidiSettings::default(),
        inst_file: None,
        inst_url: None,
        output_dir: None,
        lyric: None,
        mode: JobMode::Separate,
        run_main_midi: true,
        run_backing_midi: true,
        mmo_backing_gain_db: 0.0,
        mmo_format: MmoFormat::Wav,
        use_gpu: true,
        gpu_limit_pct: 100,
    }
}

fn wait_for_stage(events: &flume::Receiver<Event>) {
    loop {
        match events
            .recv_timeout(Duration::from_secs(120))
            .expect("no progress")
        {
            Event::Notification(Notification::JobProgress(_)) => return,
            _ => continue,
        }
    }
}

#[test]
#[ignore = "needs VOPRE_TEST_DATA_DIR"]
fn cancel_stops_job_and_sidecar_stays_usable() {
    let Some((sidecar, events, _, song)) = start() else {
        return;
    };
    let pending = sidecar.request::<JobRun>(&job(song.clone())).unwrap();
    wait_for_stage(&events);

    // A second exclusive job is refused right away
    let second = sidecar.request::<JobRun>(&job(song)).unwrap();
    assert!(matches!(second.wait(), Err(Error::Busy)));

    sidecar.cancel(pending.id()).unwrap();
    match pending.wait_timeout(Duration::from_secs(120)) {
        Err(Error::Cancelled { data }) => eprintln!("cancelled: {data:?}"),
        other => panic!("expected Cancelled, got {other:?}"),
    }
    assert_eq!(sidecar.call::<Ping>(&Default::default()).unwrap(), "pong");
}

#[test]
#[ignore = "needs VOPRE_TEST_DATA_DIR"]
fn dropping_the_client_kills_the_whole_tree_mid_job() {
    let Some((sidecar, events, interpreter_pid, song)) = start() else {
        return;
    };
    let launcher_pid = sidecar.pid();
    let _pending = sidecar.request::<JobRun>(&job(song)).unwrap();
    wait_for_stage(&events);
    assert!(is_running(interpreter_pid));

    drop(sidecar);
    let deadline = Instant::now() + Duration::from_secs(10);
    while (is_running(interpreter_pid) || is_running(launcher_pid)) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(
        !is_running(interpreter_pid),
        "interpreter {interpreter_pid} survived"
    );
    assert!(
        !is_running(launcher_pid),
        "launcher {launcher_pid} survived"
    );
}

fn is_running(pid: u32) -> bool {
    if cfg!(windows) {
        let out = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).contains(&pid.to_string())
    } else {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .is_ok_and(|s| s.success())
    }
}
