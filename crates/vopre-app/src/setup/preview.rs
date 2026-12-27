//! Only with the feature `demo`: go through setup with invented progress and the pretend engine of
//! `demo`, so that every state can be seen without the multi-GB download. No network, except the
//! pretend engine's own server on this machine.
//!
//! ```powershell
//! $env:VOPRE_PREVIEW_SETUP = 'on'    # or a list of the words below, with commas
//! cargo run -p vopre-app --locked --features demo -- --data-dir <a new folder>
//! ```
//!
//! - `fail-environment`, `fail-engine`, `fail-models`: that step fails the first time.
//! - `cpu`: the computer has no GPU.
//!
//! *Change folder* shows the first run, which doesn't save the choice in a preview.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use vopre_core::engine::Engine;
use vopre_env::{CancelToken, DataDir, Error, Progress, PythonEnv, Ready, SidecarSource, Variant};
use vopre_protocol::Language;
use vopre_sidecar::Event;

const VARIABLE: &str = "VOPRE_PREVIEW_SETUP";
/// The one `demo` leaves, so that `--demo` can use the folder too.
const MARKER: &str = ".vopre-demo";
const MB: u64 = 1024 * 1024;

pub struct Preview(String);

impl Preview {
    pub fn wanted() -> Option<Self> {
        let words = std::env::var(VARIABLE).ok()?;
        (!words.is_empty()).then_some(Self(words))
    }

    fn has(&self, word: &str) -> bool {
        self.0.split(',').any(|one| one.trim() == word)
    }

    /// Only the first time, so that Retry gets further.
    fn fails(&self, word: &str) -> bool {
        static FAILED: AtomicBool = AtomicBool::new(false);
        self.has(word) && !FAILED.swap(true, Ordering::SeqCst)
    }

    pub fn prepare_environment(
        &self,
        root: &Path,
        cancel: &CancelToken,
        report: &mut dyn FnMut(Progress),
    ) -> Result<Ready, Error> {
        claim(root)?;
        let data = DataDir::open(root)?;
        report(Progress::Log("compute build: cu128 (preview)".into()));
        report(Progress::Step("Downloading uv (preview)".into()));
        for part in 0..=20 {
            pause(cancel, 100)?;
            report(Progress::Download {
                what: "uv.zip".into(),
                done: part * MB,
                total: 20 * MB,
            });
        }
        report(Progress::Step("Downloading FFmpeg (preview)".into()));
        for part in 0..10 {
            pause(cancel, 100)?;
            report(Progress::Download {
                what: "ffmpeg.zip".into(),
                done: part * 3 * MB,
                total: 0,
            });
        }
        report(Progress::Step(
            "Installing Python packages (preview)".into(),
        ));
        for n in 0..60 {
            pause(cancel, 50)?;
            report(Progress::Log(format!(" + package-{n}==1.{n}.0")));
        }
        if self.fails("fail-environment") {
            return Err(Error::Uv {
                step: "sync".into(),
                code: Some(2),
                tail: "error: Failed to fetch `https://example.com/torch-2.8.0.whl`\n  \
                       Caused by: operation timed out"
                    .into(),
            });
        }
        Ok(Ready {
            uv: root.into(),
            ffmpeg_dir: None,
            source: SidecarSource {
                project_dir: root.into(),
                src_dir: root.into(),
                deps_hash: "preview".into(),
                version: "preview".into(),
            },
            env: PythonEnv {
                dir: root.into(),
                python: root.into(),
                variant: Variant::Cpu,
            },
            data,
        })
    }

    pub fn start_engine(
        &self,
        ready: &Ready,
        language: Language,
    ) -> Result<(Engine, flume::Receiver<Event>), vopre_sidecar::Error> {
        std::thread::sleep(Duration::from_secs(2));
        if self.fails("fail-engine") {
            return Err(vopre_sidecar::Error::Rpc {
                code: -32603,
                message: "DLL load failed while importing torch".into(),
                data: Some(serde_json::json!({
                    "traceback": "Traceback (most recent call last):\n  File \"server.py\", \
                                  line 1, in <module>\n    import torch\nImportError: DLL load \
                                  failed",
                })),
            });
        }
        let (mut engine, events) = crate::demo::start_engine(ready.data.root(), language);
        engine.info.device.use_gpu = !self.has("cpu");
        Ok((engine, events))
    }

    pub fn before_download(&self, report: &mut dyn FnMut(Progress)) -> Result<(), Error> {
        if !self.fails("fail-models") {
            return Ok(());
        }
        report(Progress::Step("Downloading a model (preview)".into()));
        std::thread::sleep(Duration::from_secs(1));
        Err(Error::Http {
            url: "https://example.com/model.onnx".into(),
            message: "connection reset".into(),
        })
    }
}

/// The pretend engine writes pretend models: never into a folder with real ones.
fn claim(root: &Path) -> Result<(), Error> {
    let marker = root.join(MARKER);
    let in_use = ["envs", "models", "songs"]
        .iter()
        .any(|sub| std::fs::read_dir(root.join(sub)).is_ok_and(|mut all| all.next().is_some()));
    if in_use && !marker.exists() {
        return Err(Error::Unsupported(format!(
            "{VARIABLE} needs a new folder, and {} is in use",
            root.display()
        )));
    }
    std::fs::create_dir_all(root)?;
    std::fs::write(marker, "")?;
    Ok(())
}

/// Stopping takes a second, as uv does, so that "Cancelling…" can be seen.
fn pause(cancel: &CancelToken, ms: u64) -> Result<(), Error> {
    std::thread::sleep(Duration::from_millis(ms));
    if cancel.is_cancelled() {
        std::thread::sleep(Duration::from_secs(1));
        return Err(Error::Cancelled);
    }
    Ok(())
}
