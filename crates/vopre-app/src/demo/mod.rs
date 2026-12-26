//! Debug builds only: show the screens without a multi-GB engine.
//!
//! - `--demo` opens the job screen with a pretend engine: this program again, which answers the
//!   sidecar protocol with made-up songs, models (a few "installed", the rest downloadable from
//!   the pretend engine itself) and jobs that run for a few seconds and write short WAV files.
//! - `--demo-update` pretends that a newer release was found.
//! - `--gallery` shows all controls of `ui/`.
//!
//! All need `--data-dir` with a new or empty folder, or one made by an earlier demo, and never
//! touch the network.

mod gallery;
mod sidecar;
mod songs;

use std::path::Path;

use vopre_core::engine::Engine;
use vopre_env::{DataDir, PythonEnv, Ready, ReleaseUpdate, SidecarSource, Variant};
use vopre_protocol::{Empty, Initialize, InitializeParams, Language, ModelsCatalog};
use vopre_sidecar::{Event, Sidecar, SidecarCommand};

pub use gallery::gallery;

const MARKER: &str = ".vopre-demo";
const SIDECAR_FLAG: &str = "--demo-sidecar";

#[derive(Debug, Clone, Default)]
pub struct Mode {
    pub engine: bool,
    pub gallery: bool,
    with_update: bool,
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
    pub fn check(&self, data_dir: Option<&Path>) {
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

    pub fn update(&self) -> Option<ReleaseUpdate> {
        self.with_update.then(|| ReleaseUpdate {
            version: "9.9.9".into(),
            url: "https://example.com/".into(),
            installer: None,
        })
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
