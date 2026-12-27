//! Only with the feature `demo`: show the screens without a multi-GB engine.
//!
//! - `--demo` opens the job screen with a pretend engine: this program again, which answers the
//!   sidecar protocol with made-up songs, models (a few "installed", the rest downloadable from
//!   the pretend engine itself) and jobs that run for a few seconds and write short WAV files.
//! - `--demo-update` pretends that a newer release is found. Installing it takes about 5 seconds and
//!   changes nothing: this program is what starts again. Also without `--demo`, for first run and
//!   setup.
//! - `--gallery` shows all controls of `ui/`.
//!
//! `--demo` and `--gallery` need `--data-dir` with a new or empty folder, or one made by an earlier
//! demo, and never touch the network: without `--demo-update` they find no newer release.

mod gallery;
mod sidecar;
mod songs;

use std::path::{Path, PathBuf};
use std::time::Duration;

use vopre_core::engine::Engine;
use vopre_core::update;
use vopre_env::{
    DataDir, Progress, PythonEnv, Ready, ReleaseUpdate, SidecarSource, UpdateAsset, Variant,
};
use vopre_protocol::{Empty, Initialize, InitializeParams, Language, ModelsCatalog};
use vopre_sidecar::{Event, Sidecar, SidecarCommand};

pub use gallery::gallery;

const MARKER: &str = ".vopre-demo";
const SIDECAR_FLAG: &str = "--demo-sidecar";
const UPDATE_SIZE: u64 = 40 * 1024 * 1024;

#[derive(Debug, Clone, Default)]
pub struct Mode {
    pub engine: bool,
    pub gallery: bool,
    with_update: bool,
    /// A preview of the first run or setup without `--data-dir`: the config is the user's.
    pub leaves_config_alone: bool,
}

impl Mode {
    pub fn take_flag(&mut self, flag: &str) -> bool {
        match flag {
            "--demo" => self.engine = true,
            "--demo-update" => self.with_update = true,
            "--gallery" => self.gallery = true,
            _ => return false,
        }
        true
    }

    /// Refuse to put pretend models and songs into a real data folder.
    pub fn check(&mut self, data_dir: Option<&Path>) {
        let is_preview = ["VOPRE_PREVIEW_LANGUAGE_STEP", "VOPRE_PREVIEW_SETUP"]
            .iter()
            .any(|name| std::env::var_os(name).is_some());
        self.leaves_config_alone = is_preview && data_dir.is_none();
        if !(self.engine || self.gallery) {
            return;
        }
        let refuse = |why: &str| -> ! {
            log::error!("--demo and --gallery {why}");
            std::process::exit(2);
        };
        let Some(dir) = data_dir else {
            refuse("need --data-dir <a new folder>");
        };
        let is_empty = !dir.exists() || dir.read_dir().is_ok_and(|mut all| all.next().is_none());
        if !is_empty && !dir.join(MARKER).exists() {
            refuse("don't run in a folder that has files from something else");
        }
        std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::write(dir.join(MARKER), ""))
            .expect("the demo folder can be written");
    }

    /// Blocking: what every check for a newer release finds. Asks GitHub only when nothing is
    /// pretended.
    pub fn check_latest_release(&self) -> Option<ReleaseUpdate> {
        if self.with_update {
            Some(ReleaseUpdate {
                version: "9.9.9".into(),
                url: "https://example.com/".into(),
                installer: Some(UpdateAsset {
                    url: "https://example.com/vopre".into(),
                    size: UPDATE_SIZE,
                    sha256_url: "https://example.com/vopre.sha256".into(),
                }),
            })
        } else if self.engine || self.gallery {
            None
        } else {
            vopre_env::check_latest_release()
        }
    }

    /// Blocking: install what [`Self::check_latest_release`] found. The invented one is neither
    /// downloaded nor put in place of this program.
    pub fn install_update(
        &self,
        asset: &UpdateAsset,
        report: &mut dyn FnMut(Progress),
    ) -> Result<PathBuf, vopre_env::Error> {
        if !self.with_update {
            return update::download_and_apply(asset, report);
        }
        for part in 0..=50 {
            report(Progress::Download {
                what: "Vopre".into(),
                done: UPDATE_SIZE * part / 50,
                total: UPDATE_SIZE,
            });
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(std::env::current_exe()?)
    }
}

/// Blocking: start the pretend engine.
pub fn start_engine(root: &Path, language: Language) -> (Engine, flume::Receiver<Event>) {
    let data = DataDir::open(root).expect("the demo folder can be opened");
    let program = std::env::current_exe().expect("this program has a path");
    let (process, events) = Sidecar::spawn(SidecarCommand {
        program: program.clone(),
        args: vec![SIDECAR_FLAG.into(), root.into()],
        env: Vec::new(),
        env_remove: Vec::new(),
        current_dir: None,
        log_file: Some(data.logs().join("sidecar.log")),
    })
    .expect("the pretend engine starts");
    let info = process
        .call::<Initialize>(&InitializeParams::new(Some(language)))
        .expect("the pretend engine answers");
    let catalog = process
        .call::<ModelsCatalog>(&Empty {})
        .expect("the pretend engine has models");
    let ready = Ready {
        uv: program.clone(),
        ffmpeg_dir: None,
        source: SidecarSource {
            project_dir: root.into(),
            src_dir: root.into(),
            deps_hash: "demo".into(),
            version: "demo".into(),
        },
        env: PythonEnv {
            dir: root.into(),
            python: program,
            variant: Variant::Cpu,
        },
        data,
    };
    let engine = Engine {
        sidecar: std::sync::Arc::new(process),
        info,
        catalog,
        ready,
    };
    (engine, events)
}

/// In the process that plays the engine, this doesn't return.
pub fn run_sidecar_if_asked() {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|flag| flag == SIDECAR_FLAG) {
        let root = args.next().expect("the demo folder");
        sidecar::run(Path::new(&root));
        std::process::exit(0);
    }
}
