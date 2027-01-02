//! Everything Vopre needs lives in one data folder the user picks. Nothing is installed
//! system-wide: no registry entries, no PATH changes, no user-level caches.
//!
//! ```text
//! <data>/
//!   tools/uv-<ver>/uv(.exe)          pinned + SHA-256 checked (per OS/arch, see `tools/`)
//!   tools/ffmpeg-<ver>/ffmpeg(.exe)  pinned + SHA-256 checked, with ffprobe
//!   python/                          Python builds uv downloads (UV_PYTHON_INSTALL_DIR)
//!   cache/uv, cache/torch, ...       every cache the Python stack would otherwise put in the user profile
//!   sidecar/<source-hash>/           sidecar source, unpacked from this binary
//!   envs/<variant>-<deps-hash>/      the Python environment (dependencies only)
//!   models/                          model files, downloaded by [`models`] from the sidecar's catalog
//!   songs/  logs/  tmp/
//! ```
//!
//! The environment is keyed by `pyproject.toml` + `uv.lock` only and the source runs from
//! `PYTHONPATH`, so an update that only changes Python code reuses the multi-GB environment.
//!
//! Everything here blocks; a GUI runs it on a background thread. All public types are `Send`,
//! progress arrives through `&mut dyn FnMut(Progress)`, and a [`CancelToken`] stops a step.

mod download;
pub mod location;
pub mod models;
mod source_hash;
mod tools;
pub mod update;
mod uvr;

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;
use std::{env, fs};

pub use location::{ConfigFile, Contents, default_data_dir, load_saved_data_dir};
pub use models::{
    SourceCheck, check_sources, delete_model, download_models, download_size_mb, known_sizes,
    missing_models, model_sizes,
};
pub use tools::UV_VERSION;
pub use update::{
    ReleaseUpdate, UpdateAsset, apply_update, check_latest_release, cleanup_after_update,
    download_update,
};
pub use vopre_sidecar::SidecarCommand;

pub mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded_sidecar.rs"));
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("download failed ({url}): {message}")]
    Http { url: String, message: String },
    #[error("{what}: checksum mismatch (expected {expected}, got {actual})")]
    Checksum {
        what: String,
        expected: String,
        actual: String,
    },
    #[error("`uv {step}` failed ({}):\n{tail}", how_it_ended(.code))]
    Uv {
        step: String,
        code: Option<i32>,
        tail: String,
    },
    #[error("{what}: wrong size (expected {expected} bytes, got {actual})")]
    Size {
        what: String,
        expected: u64,
        actual: u64,
    },
    /// The model catalog from the sidecar names an unknown model or an unsafe path or URL.
    #[error("bad model catalog: {0}")]
    Catalog(String),
    #[error("{0}")]
    Unsupported(String),
    /// Stopped by a [`CancelToken`]. Nothing half-done is left looking finished.
    #[error("cancelled")]
    Cancelled,
}

fn how_it_ended(code: &Option<i32>) -> String {
    match code {
        Some(code) => format!("exit code {code}"),
        // Only where a process can be ended by a signal.
        None => "it was stopped".to_string(),
    }
}

/// Progress of a setup step or download, for a progress bar or log view.
///
/// - `Step`: a new step started (English text, e.g. "Downloading FFmpeg 9.1").
/// - `Download`: bytes of the current file; `total` is 0 when unknown. Sent at most ~10 times
///   a second, plus once when the file completes, so a GUI can forward each one.
/// - `Log`: a line of uv's output while the Python environment is installed.
#[derive(Debug, Clone)]
pub enum Progress {
    Step(String),
    Download {
        what: String,
        done: u64,
        total: u64,
    },
    /// A line of output from uv.
    Log(String),
}

/// Asks a running step to stop. Clones share the flag, so keep one in the UI and pass
/// another to the worker thread. Downloads check it between chunks; `uv` is killed.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

// ---------------------------------------------------------------------------
// Data folder
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct DataDir {
    root: PathBuf,
}

impl DataDir {
    pub fn open(root: impl AsRef<Path>) -> io::Result<Self> {
        let root = std::path::absolute(root.as_ref())?;
        let dir = Self { root };
        for sub in [
            dir.tools(),
            dir.python(),
            dir.cache(),
            dir.envs(),
            dir.sidecar_sources(),
            dir.models(),
            dir.songs(),
            dir.logs(),
            dir.tmp(),
        ] {
            fs::create_dir_all(sub)?;
        }
        Ok(dir)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn tools(&self) -> PathBuf {
        self.root.join("tools")
    }
    pub fn python(&self) -> PathBuf {
        self.root.join("python")
    }
    pub fn cache(&self) -> PathBuf {
        self.root.join("cache")
    }
    /// Per-song caches (raw stems, de-reverbed vocal, meta.json). Always in the data folder,
    /// wherever the outputs go, so every output folder and MMO share one copy.
    pub fn song_cache(&self) -> PathBuf {
        self.cache().join("songs")
    }
    pub fn envs(&self) -> PathBuf {
        self.root.join("envs")
    }
    pub fn sidecar_sources(&self) -> PathBuf {
        self.root.join("sidecar")
    }
    pub fn models(&self) -> PathBuf {
        self.root.join("models")
    }
    pub fn songs(&self) -> PathBuf {
        self.root.join("songs")
    }
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }
    pub fn tmp(&self) -> PathBuf {
        self.root.join("tmp")
    }
}

// ---------------------------------------------------------------------------
// Pinned tools
// ---------------------------------------------------------------------------

const EXE: &str = env::consts::EXE_SUFFIX;

/// Download uv (once) and return the path to the binary.
pub fn ensure_uv(
    data: &DataDir,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
) -> Result<PathBuf, Error> {
    let pins = tools::PINS
        .ok_or_else(|| Error::Unsupported(format!("no uv build pinned for {}", tools::target())))?;
    let dir = data.install_tool(&format!("uv-{UV_VERSION}"), |scratch| {
        progress(Progress::Step(format!("Downloading uv {UV_VERSION}")));
        tools::install_pins(scratch, "uv", &[pins.uv], cancel, progress)
    })?;
    Ok(dir.join(format!("uv{EXE}")))
}

/// The FFmpeg version pinned for this target, if any.
pub fn ffmpeg_version() -> Option<&'static str> {
    tools::PINS.map(|p| p.ffmpeg_version)
}

/// Download FFmpeg (once) and return the folder that holds `ffmpeg` and `ffprobe`.
/// On a target without a pinned build, use the `ffmpeg` on PATH.
pub fn ensure_ffmpeg(
    data: &DataDir,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
) -> Result<PathBuf, Error> {
    let Some(pins) = tools::PINS else {
        return find_on_path("ffmpeg")
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .ok_or_else(|| {
                Error::Unsupported(format!(
                    "no FFmpeg build is pinned for {} and none was found on PATH",
                    tools::target()
                ))
            });
    };
    let version = pins.ffmpeg_version;
    let mut install = || {
        data.install_tool(&format!("ffmpeg-{version}"), |scratch| {
            progress(Progress::Step(format!("Downloading FFmpeg {version}")));
            tools::install_pins(scratch, "FFmpeg", pins.ffmpeg, cancel, progress)
        })
    };
    let dir = install()?;
    if ffmpeg_runs(&dir) {
        return Ok(dir);
    }
    // The folder is there but the programs are gone or broken (cloud sync, antivirus, ...).
    log::warn!(
        "FFmpeg in {} does not run, installing it again",
        dir.display()
    );
    fs::remove_dir_all(&dir)?;
    let dir = install()?;
    if ffmpeg_runs(&dir) {
        return Ok(dir);
    }
    Err(Error::Unsupported(format!(
        "FFmpeg in {} cannot run. If the data folder is in iCloud Drive or another synced \
         folder, move it to a local one.",
        dir.display()
    )))
}

/// Whether both `ffmpeg` and `ffprobe` in `dir` start.
fn ffmpeg_runs(dir: &Path) -> bool {
    ["ffmpeg", "ffprobe"].iter().all(|name| {
        let mut cmd = Command::new(dir.join(format!("{name}{EXE}")));
        cmd.arg("-version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        hide_window(&mut cmd);
        cmd.status().is_ok_and(|status| status.success())
    })
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .map(|dir| dir.join(format!("{name}{EXE}")))
        .find(|p| p.is_file())
}

// ---------------------------------------------------------------------------
// Compute variant
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    /// CPU build of torch; on Apple Silicon this build also has MPS.
    Cpu,
    /// CUDA 12.8 build (NVIDIA driver 570 or newer; required for RTX 50 series).
    Cu128,
}

impl Variant {
    /// The `pyproject.toml` extra that selects this variant.
    pub fn extra(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Cu128 => "cu128",
        }
    }

    /// Pick a variant from the hardware, with the reason in plain words.
    pub fn detect() -> (Self, String) {
        if cfg!(target_os = "macos") {
            return (
                Self::Cpu,
                "macOS uses the standard build (MPS on Apple Silicon)".into(),
            );
        }
        let mut cmd = Command::new("nvidia-smi");
        cmd.args(["--query-gpu=name,driver_version", "--format=csv,noheader"]);
        hide_window(&mut cmd);
        let Ok(out) = cmd.output() else {
            return (Self::Cpu, "no NVIDIA driver found".into());
        };
        let text = String::from_utf8_lossy(&out.stdout);
        let Some(line) = text.lines().next().filter(|_| out.status.success()) else {
            return (Self::Cpu, "nvidia-smi found no GPU".into());
        };
        let (name, driver) = line
            .split_once(',')
            .map(|(a, b)| (a.trim(), b.trim()))
            .unwrap_or((line, ""));
        let major: u32 = driver
            .split('.')
            .next()
            .and_then(|m| m.parse().ok())
            .unwrap_or(0);
        if major >= 570 {
            (Self::Cu128, format!("{name}, driver {driver}"))
        } else {
            (
                Self::Cpu,
                format!(
                    "{name} found, but driver {driver} is older than 570 (needed for CUDA 12.8)"
                ),
            )
        }
    }
}

// ---------------------------------------------------------------------------
// Sidecar source and Python environment
// ---------------------------------------------------------------------------

/// Where the sidecar's Python code comes from.
#[derive(Debug, Clone)]
pub enum SourceMode {
    /// The copy built into this binary (normal use).
    Embedded,
    /// A checkout of `sidecar/` used in place, so Python edits apply on the next start.
    Dev(PathBuf),
}

#[derive(Debug, Clone)]
pub struct SidecarSource {
    /// Holds pyproject.toml and uv.lock.
    pub project_dir: PathBuf,
    /// Goes on PYTHONPATH.
    pub src_dir: PathBuf,
    /// Names the environment: changes only when dependencies change.
    pub deps_hash: String,
    /// Shown in `initialize` as `sidecar_version`.
    pub version: String,
}

pub fn prepare_source(data: &DataDir, mode: &SourceMode) -> Result<SidecarSource, Error> {
    match mode {
        SourceMode::Dev(dir) => {
            let dir = std::path::absolute(dir)?;
            let deps_hash = source_hash::hash_deps_dir(&dir)?;
            Ok(SidecarSource {
                src_dir: dir.join("src"),
                project_dir: dir,
                deps_hash,
                version: "dev".into(),
            })
        }
        SourceMode::Embedded => {
            let dir = data.sidecar_sources().join(embedded::SOURCE_HASH);
            if !dir.join(".complete").is_file() {
                let scratch = data
                    .tmp()
                    .join(format!("sidecar-{}", embedded::SOURCE_HASH));
                let _ = fs::remove_dir_all(&scratch);
                for (rel, bytes) in embedded::FILES {
                    let path = scratch.join(rel);
                    fs::create_dir_all(path.parent().expect("a file in a folder"))?;
                    fs::write(path, bytes)?;
                }
                fs::write(scratch.join(".complete"), b"")?;
                let _ = fs::remove_dir_all(&dir);
                fs::rename(&scratch, &dir)?;
            }
            Ok(SidecarSource {
                src_dir: dir.join("src"),
                project_dir: dir,
                deps_hash: embedded::DEPS_HASH.into(),
                version: format!("{}+{}", env!("CARGO_PKG_VERSION"), embedded::SOURCE_HASH),
            })
        }
    }
}

/// A ready-to-use Python environment.
#[derive(Debug, Clone)]
pub struct PythonEnv {
    pub dir: PathBuf,
    pub python: PathBuf,
    pub variant: Variant,
}

const READY_MARKER: &str = ".vopre-ready";

/// Environment variables that keep uv entirely inside the data folder.
pub fn uv_env(data: &DataDir) -> Vec<(OsString, OsString)> {
    let pairs: [(&str, OsString); 7] = [
        ("UV_CACHE_DIR", data.cache().join("uv").into()),
        ("UV_PYTHON_INSTALL_DIR", data.python().into()),
        ("UV_PYTHON_BIN_DIR", data.python().join("bin").into()),
        ("UV_PYTHON_PREFERENCE", "only-managed".into()),
        // Don't register the Python build in the Windows registry (PEP 514)
        ("UV_PYTHON_INSTALL_REGISTRY", "0".into()),
        // Ignore the user's own uv.toml / environment
        ("UV_NO_CONFIG", "1".into()),
        ("UV_LINK_MODE", "hardlink".into()),
    ];
    pairs.into_iter().map(|(k, v)| (k.into(), v)).collect()
}

/// Create or reuse the environment for this source and variant.
pub fn ensure_python_env(
    data: &DataDir,
    uv: &Path,
    source: &SidecarSource,
    variant: Variant,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
) -> Result<PythonEnv, Error> {
    let dir = data
        .envs()
        .join(format!("{}-{}", variant.extra(), source.deps_hash));
    let python = if cfg!(windows) {
        dir.join("Scripts").join("python.exe")
    } else {
        dir.join("bin").join("python")
    };
    let env = PythonEnv {
        dir: dir.clone(),
        python,
        variant,
    };
    if dir.join(READY_MARKER).is_file() && env.python.is_file() {
        return Ok(env);
    }

    progress(Progress::Step(format!(
        "Installing the Python environment ({})",
        variant.extra()
    )));
    let mut cmd = Command::new(uv);
    cmd.arg("sync")
        .arg("--project")
        .arg(&source.project_dir)
        .args([
            "--frozen",
            "--no-install-project",
            "--no-dev",
            "--extra",
            variant.extra(),
        ])
        .envs(uv_env(data))
        .env("UV_PROJECT_ENVIRONMENT", &dir)
        .env("TMP", data.tmp())
        .env("TEMP", data.tmp());
    run_streaming(cmd, "sync", cancel, progress)?;
    fs::write(dir.join(READY_MARKER), variant.extra())?;
    Ok(env)
}

/// The step of the daily look for a newer yt-dlp. Unlike the others it comes on a normal start.
pub const UPDATE_CHECK_STEP: &str = "Checking for yt-dlp and certificate updates";

/// When the environment last looked for a newer yt-dlp (seconds since the Unix epoch).
const YT_DLP_STAMP: &str = ".vopre-updates-checked";
/// How often to look for a newer yt-dlp.
const YT_DLP_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
/// After a failed check (offline, PyPI down), how long to wait before trying again, so an
/// offline machine doesn't wait for the network timeout on every start.
const YT_DLP_RETRY_AFTER_FAILURE: Duration = Duration::from_secs(60 * 60);

/// The stamp to record after a check at `now`: a success waits the full interval, a failure is
/// backdated so the next check comes after [`YT_DLP_RETRY_AFTER_FAILURE`].
fn yt_dlp_stamp_after(now: u64, succeeded: bool) -> u64 {
    if succeeded {
        now
    } else {
        now.saturating_sub(YT_DLP_INTERVAL.as_secs() - YT_DLP_RETRY_AFTER_FAILURE.as_secs())
    }
}

/// Whether a stamp written at `stamp` (Unix seconds; `None` when missing) is old enough to check
/// again at `now`. A stamp from the future (clock changed) counts as old.
fn yt_dlp_check_due(stamp: Option<u64>, now: u64) -> bool {
    match stamp {
        Some(t) if t <= now => now - t >= YT_DLP_INTERVAL.as_secs(),
        _ => true,
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Bring yt-dlp, its YouTube challenge solver (yt-dlp-ejs) and the CA certificates (certifi) up
/// to the newest release, at most once a day. YouTube changes often and an old yt-dlp stops
/// working; an old certificate list eventually fails HTTPS. These are the only packages not held
/// at the versions in uv.lock (Deno, yt-dlp's JS runtime, moves only when a new yt-dlp needs a
/// newer one). All three are pure Python, and this runs before the engine starts, so no running
/// process has the old files loaded.
///
/// Failing (offline, PyPI down) only logs: the installed copy keeps working until it doesn't, and
/// a start an hour or more later tries again. Not being able to record the check doesn't stop the
/// engine either.
pub fn update_yt_dlp(
    data: &DataDir,
    uv: &Path,
    env: &PythonEnv,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
) -> Result<(), Error> {
    let stamp_file = env.dir.join(YT_DLP_STAMP);
    let stamp = fs::read_to_string(&stamp_file)
        .ok()
        .and_then(|s| s.trim().parse().ok());
    let now = unix_now();
    if !yt_dlp_check_due(stamp, now) {
        return Ok(());
    }
    progress(Progress::Step(UPDATE_CHECK_STEP.into()));
    let mut cmd = Command::new(uv);
    cmd.args(["pip", "install", "--python"])
        .arg(&env.python)
        .args([
            "--upgrade-package",
            "yt-dlp",
            "--upgrade-package",
            "yt-dlp-ejs",
            "--upgrade-package",
            "certifi",
            "yt-dlp[default,deno]",
            "certifi",
        ])
        .envs(uv_env(data))
        .env("UV_HTTP_TIMEOUT", "15")
        .env("TMP", data.tmp())
        .env("TEMP", data.tmp());
    let succeeded = match run_streaming(cmd, "yt-dlp update", cancel, progress) {
        Ok(()) => true,
        Err(Error::Cancelled) => return Err(Error::Cancelled),
        Err(err) => {
            progress(Progress::Log(format!(
                "yt-dlp update skipped (the installed one is used): {err}"
            )));
            false
        }
    };
    if let Err(err) = fs::write(&stamp_file, yt_dlp_stamp_after(now, succeeded).to_string()) {
        progress(Progress::Log(format!(
            "Could not record the yt-dlp update check: {err}"
        )));
    }
    Ok(())
}

/// Run a command, passing each stderr line to `progress`; keep the last lines for the error.
/// On cancel the process is killed and [`Error::Cancelled`] returned.
fn run_streaming(
    mut cmd: Command,
    step: &str,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
) -> Result<(), Error> {
    hide_window(&mut cmd);
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    // Read stderr on a thread so this one can watch the cancel flag between lines.
    let stderr = child.stderr.take().expect("piped above");
    let (tx, rx) = mpsc::channel::<io::Result<String>>();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines() {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut tail: Vec<String> = Vec::new();
    loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            // Not joined: a grandchild may still hold the pipe open; the thread ends with it.
            drop(reader);
            return Err(Error::Cancelled);
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Ok(line)) => {
                progress(Progress::Log(line.clone()));
                tail.push(line);
                if tail.len() > 20 {
                    tail.remove(0);
                }
            }
            Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    let _ = reader.join();
    let status = child.wait()?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::Uv {
            step: step.into(),
            code: status.code(),
            tail: tail.join("\n"),
        })
    }
}

/// How to start the sidecar from this data folder.
pub fn sidecar_command(
    data: &DataDir,
    env: &PythonEnv,
    source: &SidecarSource,
    ffmpeg_dir: Option<&Path>,
) -> SidecarCommand {
    let cache = data.cache();
    let mut path = Vec::new();
    path.extend(ffmpeg_dir.map(Path::to_path_buf));
    path.extend(
        env::var_os("PATH")
            .map(|p| env::split_paths(&p).collect::<Vec<_>>())
            .unwrap_or_default(),
    );

    let vars: Vec<(&str, OsString)> = vec![
        ("PYTHONPATH", source.src_dir.clone().into()),
        ("PYTHONNOUSERSITE", "1".into()),
        ("PYTHONUTF8", "1".into()),
        ("VOPRE_DATA_DIR", data.root().into()),
        ("VOPRE_MODELS_DIR", data.models().into()),
        ("VOPRE_SONGS_DIR", data.songs().into()),
        ("VOPRE_SONG_CACHE_DIR", data.song_cache().into()),
        ("VOPRE_SIDECAR_VERSION", source.version.clone().into()),
        ("TMP", data.tmp().into()),
        ("TEMP", data.tmp().into()),
        ("TMPDIR", data.tmp().into()),
        // Caches the Python libraries would otherwise create in the user profile
        ("XDG_CACHE_HOME", cache.clone().into()),
        ("TORCH_HOME", cache.join("torch").into()),
        ("HF_HOME", cache.join("huggingface").into()),
        ("NUMBA_CACHE_DIR", cache.join("numba").into()),
        ("MPLCONFIGDIR", cache.join("matplotlib").into()),
        ("PATH", env::join_paths(path).unwrap_or_default()),
    ];
    SidecarCommand {
        program: env.python.clone(),
        args: vec!["-m".into(), "vopre_sidecar".into()],
        env: vars.into_iter().map(|(k, v)| (k.into(), v)).collect(),
        env_remove: vec![
            "PYTHONHOME".into(),
            "PYTHONSTARTUP".into(),
            "VIRTUAL_ENV".into(),
        ],
        current_dir: Some(data.root().to_path_buf()),
        log_file: Some(data.logs().join("sidecar.log")),
    }
}

/// Everything needed to start the sidecar.
#[derive(Debug, Clone)]
pub struct Ready {
    pub data: DataDir,
    pub uv: PathBuf,
    pub ffmpeg_dir: Option<PathBuf>,
    pub source: SidecarSource,
    pub env: PythonEnv,
}

impl Ready {
    pub fn sidecar_command(&self) -> SidecarCommand {
        sidecar_command(
            &self.data,
            &self.env,
            &self.source,
            self.ffmpeg_dir.as_deref(),
        )
    }
}

/// Run every setup step that isn't done yet. Safe to call on each start: finished steps are skipped.
pub fn ensure_ready(
    data: &DataDir,
    mode: &SourceMode,
    variant: Variant,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
) -> Result<Ready, Error> {
    let uv = ensure_uv(data, cancel, progress)?;
    let ffmpeg_dir = Some(ensure_ffmpeg(data, cancel, progress)?);
    let source = prepare_source(data, mode)?;
    let env = ensure_python_env(data, &uv, &source, variant, cancel, progress)?;
    // A dev checkout may have other dependencies than the release build sharing this folder;
    // only the embedded (release) source cleans up, so the two don't delete each other's env.
    if matches!(mode, SourceMode::Embedded) {
        prune_stale(data, &source.deps_hash, embedded::SOURCE_HASH);
    }
    update_yt_dlp(data, &uv, &env, cancel, progress)?;
    Ok(Ready {
        data: data.clone(),
        uv,
        ffmpeg_dir,
        source,
        env,
    })
}

/// Prefix of a folder waiting to be deleted (see [`prune_stale`]).
const TRASH_PREFIX: &str = ".trash-";

/// Remove Python environments and sidecar source copies left by older versions: an environment
/// is kept when it was built for `keep_deps_hash` (any variant), a source copy when it is
/// `keep_source`. Stale folders are renamed right away and deleted on a background thread, so a
/// multi-GB environment doesn't hold up startup; a delete cut short by quitting finishes on the
/// next start. On Windows a folder still in use (another Vopre running an older version) can't
/// be renamed, so it is skipped and tried again next time.
pub fn prune_stale(data: &DataDir, keep_deps_hash: &str, keep_source: &str) {
    let env_suffix = format!("-{keep_deps_hash}");
    let mut trash = move_stale_to_trash(&data.envs(), |name| name.ends_with(&env_suffix));
    trash.extend(move_stale_to_trash(&data.sidecar_sources(), |name| {
        name == keep_source
    }));
    if trash.is_empty() {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("vopre-prune".into())
        .spawn(move || {
            for dir in trash {
                match fs::remove_dir_all(&dir) {
                    Ok(()) => log::info!("removed old {}", dir.display()),
                    Err(err) => log::warn!("could not remove {}: {err}", dir.display()),
                }
            }
        });
    if let Err(err) = spawned {
        log::warn!("could not start cleanup: {err}");
    }
}

/// Rename every sub-folder of `parent` that `keep` rejects to a trash name; returns those plus
/// any trash left from before.
fn move_stale_to_trash(parent: &Path, keep: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let mut trash = Vec::new();
    let Ok(entries) = fs::read_dir(parent) else {
        return trash;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
            continue;
        };
        if name.starts_with(TRASH_PREFIX) {
            trash.push(path);
        } else if !keep(&name) {
            let target = parent.join(format!("{TRASH_PREFIX}{name}"));
            match fs::rename(&path, &target) {
                Ok(()) => trash.push(target),
                Err(err) => log::info!("keeping {} for now: {err}", path.display()),
            }
        }
    }
    trash
}

fn hide_window(_cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        _cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn ffmpeg_does_not_run_when_its_files_are_gone_or_broken() {
        let dir = env::temp_dir().join(format!("vopre-ffmpeg-check-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert!(!ffmpeg_runs(&dir));
        for name in ["ffmpeg", "ffprobe"] {
            fs::write(dir.join(format!("{name}{EXE}")), "").unwrap();
        }
        assert!(!ffmpeg_runs(&dir));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn stale_envs_and_sources_are_moved_out_and_deleted() {
        let root = env::temp_dir().join(format!("vopre-prune-envs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let envs = root.join("envs");
        let sources = root.join("sources");
        for dir in [
            envs.join("cu128-new"),
            envs.join("cpu-new"),
            envs.join("cu128-old"),
            envs.join(".trash-leftover"),
            sources.join("new"),
            sources.join("old"),
        ] {
            fs::create_dir_all(dir.join("Lib")).unwrap();
            fs::write(dir.join("Lib").join("x.py"), b"x").unwrap();
        }

        let mut trash = move_stale_to_trash(&envs, |n| n.ends_with("-new"));
        trash.extend(move_stale_to_trash(&sources, |n| n == "new"));
        trash.sort();
        assert_eq!(
            trash,
            vec![
                envs.join(".trash-cu128-old"),
                envs.join(".trash-leftover"),
                sources.join(".trash-old"),
            ]
        );
        assert!(envs.join("cu128-new").is_dir() && envs.join("cpu-new").is_dir());
        assert!(sources.join("new").is_dir());
        assert!(!envs.join("cu128-old").exists() && !sources.join("old").exists());

        let _ = fs::remove_dir_all(root);
    }

    fn long_running() -> Command {
        if cfg!(windows) {
            let mut cmd = Command::new("ping");
            cmd.args(["-n", "30", "127.0.0.1"]);
            cmd
        } else {
            let mut cmd = Command::new("sleep");
            cmd.arg("30");
            cmd
        }
    }

    #[test]
    fn cancel_kills_a_running_command() {
        let cancel = CancelToken::new();
        let trigger = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            trigger.cancel();
        });
        let started = Instant::now();
        let result = run_streaming(long_running(), "test", &cancel, &mut |_| {});
        assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_failed_command_says_how_it_ended() {
        let failed = |code| {
            let err = Error::Uv {
                step: "sync".into(),
                code,
                tail: "no network".into(),
            };
            err.to_string()
        };
        assert_eq!(
            failed(Some(2)),
            "`uv sync` failed (exit code 2):\nno network"
        );
        assert_eq!(
            failed(None),
            "`uv sync` failed (it was stopped):\nno network"
        );
    }

    #[test]
    fn cancelled_token_stops_setup_before_it_starts() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path()).unwrap();
        let cancel = CancelToken::new();
        cancel.cancel();
        let result = ensure_uv(&data, &cancel, &mut |_| {});
        assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
        // The scratch folder is cleaned up and nothing looks installed.
        assert!(!data.tools().join(format!("uv-{UV_VERSION}")).exists());
        assert_eq!(fs::read_dir(data.tmp()).unwrap().count(), 0);
    }

    #[test]
    fn yt_dlp_is_checked_once_a_day() {
        let day = YT_DLP_INTERVAL.as_secs();
        assert!(yt_dlp_check_due(None, 1_000_000));
        assert!(!yt_dlp_check_due(Some(1_000_000), 1_000_000 + day - 1));
        assert!(yt_dlp_check_due(Some(1_000_000), 1_000_000 + day));
        // A stamp from the future (clock set back) doesn't block checks.
        assert!(yt_dlp_check_due(Some(2_000_000), 1_000_000));
    }

    #[test]
    fn failed_yt_dlp_check_is_retried_after_an_hour() {
        let now = 10_000_000;
        let hour = 60 * 60;
        let stamp = yt_dlp_stamp_after(now, false);
        assert!(!yt_dlp_check_due(Some(stamp), now + hour - 1));
        assert!(yt_dlp_check_due(Some(stamp), now + hour));
        // A success waits the full day.
        assert!(!yt_dlp_check_due(
            Some(yt_dlp_stamp_after(now, true)),
            now + hour
        ));
    }

    #[test]
    fn dev_and_embedded_deps_hash_match() {
        let tmp = tempfile::tempdir().unwrap();
        let data = DataDir::open(tmp.path()).unwrap();
        let sidecar = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../sidecar");
        let dev = prepare_source(&data, &SourceMode::Dev(sidecar)).unwrap();
        let embedded = prepare_source(&data, &SourceMode::Embedded).unwrap();
        assert_eq!(dev.deps_hash, embedded.deps_hash);
    }

    #[test]
    fn public_types_are_send() {
        fn is_send<T: Send + 'static>() {}
        is_send::<CancelToken>();
        is_send::<Error>();
        is_send::<Progress>();
        is_send::<Ready>();
        is_send::<DataDir>();
    }
}
