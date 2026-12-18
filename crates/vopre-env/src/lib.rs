//! Everything Vopre needs lives in one data folder the user picks. Nothing is installed
//! system-wide: no registry entries, no PATH changes, no user-level caches.
//!
//! ```text
//! <data>/
//!   tools/uv-<ver>/uv(.exe)          pinned + SHA-256 checked
//!   tools/ffmpeg-<ver>/ffmpeg(.exe)  pinned + SHA-256 checked (Windows; elsewhere from PATH for now)
//!   python/                          Python builds uv downloads (UV_PYTHON_INSTALL_DIR)
//!   cache/uv, cache/torch, ...       every cache the Python stack would otherwise put in the user profile
//!   sidecar/<source-hash>/           sidecar source, unpacked from this binary
//!   envs/<variant>-<deps-hash>/      the Python environment (dependencies only)
//!   models/  songs/  logs/  tmp/
//! ```
//!
//! The environment is keyed by `pyproject.toml` + `uv.lock` only and the source runs from
//! `PYTHONPATH`, so an update that only changes Python code reuses the multi-GB environment.

mod download;

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs};

use sha2::{Digest, Sha256};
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
    #[error("`uv {step}` failed (exit code {code:?}):\n{tail}")]
    Uv {
        step: String,
        code: Option<i32>,
        tail: String,
    },
    #[error("{0}")]
    Unsupported(String),
}

/// Progress of a setup step, for a progress bar or log view.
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

    /// Install something into `tools/<name>` atomically: build it in a scratch folder, then rename.
    fn install_tool(
        &self,
        name: &str,
        build: impl FnOnce(&Path) -> Result<(), Error>,
    ) -> Result<PathBuf, Error> {
        let dest = self.tools().join(name);
        if dest.is_dir() {
            return Ok(dest);
        }
        let scratch = self.tmp().join(format!("install-{name}"));
        let _ = fs::remove_dir_all(&scratch);
        fs::create_dir_all(&scratch)?;
        build(&scratch)?;
        fs::rename(&scratch, &dest)?;
        Ok(dest)
    }
}

// ---------------------------------------------------------------------------
// Pinned tools
// ---------------------------------------------------------------------------

const EXE: &str = env::consts::EXE_SUFFIX;

pub const UV_VERSION: &str = "0.13.17";

/// (archive name, SHA-256) from the official `.sha256` files of the uv release.
fn uv_archive() -> Result<(&'static str, &'static str), Error> {
    Ok(match (env::consts::OS, env::consts::ARCH) {
        ("windows", "x86_64") => (
            "uv-x86_64-pc-windows-msvc.zip",
            "36f0b1614657755db8782842a627bc56f293a6275cfc5d14fa2d62b215646a55",
        ),
        ("windows", "aarch64") => (
            "uv-aarch64-pc-windows-msvc.zip",
            "7f95115162af9e345304e9b4e3c7a24e0d0e1601220103b4fbffb7c1dd6adfe9",
        ),
        ("macos", "x86_64") => (
            "uv-x86_64-apple-darwin.tar.gz",
            "eb37547e938896bcaa35fb0d7e52b41cb5f62cf4e41f5ea5cc676216e8ef25ff",
        ),
        ("macos", "aarch64") => (
            "uv-aarch64-apple-darwin.tar.gz",
            "12d7e5283a4107716389940d8b7b9eff3e5e8152edf3cf51b26d3a7b6736b4ab",
        ),
        ("linux", "x86_64") => (
            "uv-x86_64-unknown-linux-gnu.tar.gz",
            "aed32e5d7f83da8d91dc5cd266791282eb2c4d0393ae825d26786d1cf72ac55c",
        ),
        ("linux", "aarch64") => (
            "uv-aarch64-unknown-linux-gnu.tar.gz",
            "2eefc2d3869caf3d37b709ac7c06b5edf41fedae286a0c0d98f62ee20f8980b4",
        ),
        (os, arch) => {
            return Err(Error::Unsupported(format!(
                "no uv build pinned for {os}/{arch}"
            )));
        }
    })
}

/// Download uv (once) and return the path to the binary.
pub fn ensure_uv(data: &DataDir, progress: &mut dyn FnMut(Progress)) -> Result<PathBuf, Error> {
    let dir = data.install_tool(&format!("uv-{UV_VERSION}"), |scratch| {
        progress(Progress::Step(format!("Downloading uv {UV_VERSION}")));
        let (archive, sha) = uv_archive()?;
        let url =
            format!("https://github.com/astral-sh/uv/releases/download/{UV_VERSION}/{archive}");
        let file = scratch.join(archive);
        download::fetch_verified(&url, sha, &file, "uv", progress)?;
        let unpacked = scratch.join("unpacked");
        download::extract(&file, &unpacked)?;
        let binary = download::find_file(&unpacked, &format!("uv{EXE}"))
            .ok_or_else(|| Error::Unsupported("uv archive has no uv binary".into()))?;
        fs::rename(binary, scratch.join(format!("uv{EXE}")))?;
        fs::remove_dir_all(unpacked)?;
        fs::remove_file(file)?;
        Ok(())
    })?;
    Ok(dir.join(format!("uv{EXE}")))
}

pub const FFMPEG_VERSION: &str = "9.1";

/// Download ffmpeg (once) and return the folder that holds `ffmpeg` and `ffprobe`.
/// Only Windows has a pinned build so far; elsewhere ffmpeg must be on PATH.
pub fn ensure_ffmpeg(data: &DataDir, progress: &mut dyn FnMut(Progress)) -> Result<PathBuf, Error> {
    if cfg!(not(windows)) {
        return find_on_path("ffmpeg")
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .ok_or_else(|| {
                Error::Unsupported(
                    "ffmpeg was not found on PATH (pinned downloads exist only for Windows so far)"
                        .into(),
                )
            });
    }
    data.install_tool(&format!("ffmpeg-{FFMPEG_VERSION}"), |scratch| {
        progress(Progress::Step(format!("Downloading FFmpeg {FFMPEG_VERSION}")));
        // gyan.dev's own server often answers 503; this is the author's official GitHub mirror.
        let url = "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip";
        let sha = "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd";
        let file = scratch.join("ffmpeg.zip");
        download::fetch_verified(url, sha, &file, "FFmpeg", progress)?;
        let unpacked = scratch.join("unpacked");
        download::extract(&file, &unpacked)?;
        for exe in ["ffmpeg.exe", "ffprobe.exe"] {
            let found = download::find_file(&unpacked, exe)
                .ok_or_else(|| Error::Unsupported(format!("FFmpeg archive has no {exe}")))?;
            fs::rename(found, scratch.join(exe))?;
        }
        fs::remove_dir_all(unpacked)?;
        fs::remove_file(file)?;
        Ok(())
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
            let mut hasher = Sha256::new();
            for name in ["pyproject.toml", "uv.lock"] {
                let bytes: Vec<u8> = fs::read(dir.join(name))?
                    .into_iter()
                    .filter(|&b| b != b'\r')
                    .collect();
                hasher.update(name.as_bytes());
                hasher.update([0]);
                hasher.update(&bytes);
                hasher.update([0]);
            }
            Ok(SidecarSource {
                src_dir: dir.join("src"),
                project_dir: dir,
                deps_hash: hex::encode(&hasher.finalize()[..8]),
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
                    fs::create_dir_all(path.parent().unwrap())?;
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
    run_streaming(cmd, "sync", progress)?;
    fs::write(dir.join(READY_MARKER), variant.extra())?;
    Ok(env)
}

/// Run a command, passing each stderr line to `progress`; keep the last lines for the error.
fn run_streaming(
    mut cmd: Command,
    step: &str,
    progress: &mut dyn FnMut(Progress),
) -> Result<(), Error> {
    hide_window(&mut cmd);
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut tail: Vec<String> = Vec::new();
    for line in BufReader::new(child.stderr.take().unwrap()).lines() {
        let line = line?;
        progress(Progress::Log(line.clone()));
        tail.push(line);
        if tail.len() > 20 {
            tail.remove(0);
        }
    }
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
    progress: &mut dyn FnMut(Progress),
) -> Result<Ready, Error> {
    let uv = ensure_uv(data, progress)?;
    let ffmpeg_dir = Some(ensure_ffmpeg(data, progress)?);
    let source = prepare_source(data, mode)?;
    let env = ensure_python_env(data, &uv, &source, variant, progress)?;
    Ok(Ready {
        data: data.clone(),
        uv,
        ffmpeg_dir,
        source,
        env,
    })
}

fn hide_window(_cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        _cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
}
