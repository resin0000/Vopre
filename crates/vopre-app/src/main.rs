//! Vopre on nsh: pick a data folder, set up the Python engine there, then process songs.
//!
//! ```text
//! shell::App (one window)  ── sidebar, pages, title bar; owns settings, engine, language
//!   ├─ first_run       no saved data folder yet
//!   ├─ setup           uv / FFmpeg / Python env → start the sidecar → default models
//!   ├─ bar             the bottom bar over every page: Start, the job or download at work, its end
//!   ├─ create          the form: source, options, models
//!   ├─ job             the run: models to download → job.run → its end
//!   ├─ songs           the Songs page, the page of a song with the player
//!   ├─ settings_view   the Settings page
//!   └─ models          the Models page: search, download, delete
//! ui/        styled controls      shared/    pieces several screens show
//! services/  work, files, sounds  window.rs  the window and its material
//! ```
//!
//! Flags: `--data-dir <path>` uses a folder without saving it; `--dev` (or the
//! `VOPRE_DEV_SIDECAR` variable, optionally set to a path) runs the sidecar from the checkout.
//! The feature `demo` adds `--demo`, `--demo-update` and `--gallery`, see `demo`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

rust_i18n::i18n!("locales", fallback = "en");

mod activity;
mod bar;
mod create;
#[cfg(feature = "demo")]
mod demo;
mod first_run;
mod i18n;
#[cfg(test)]
mod i18n_check;
mod job;
mod models;
mod player;
mod services;
mod settings_view;
mod setup;
mod shared;
mod shell;
mod songs;
mod ui;
mod window;

pub(crate) use i18n::translate as t;

use std::path::PathBuf;
use std::sync::OnceLock;

use nsh_core::prelude::*;
use vopre_env::SourceMode;

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(target_os = "windows")]
use nsh_platform_windows as platform;

const APP_ID: &str = "dev.vopre.app";

/// How this run was launched.
#[derive(Debug, Clone)]
pub struct Launch {
    /// The folder of `--data-dir` (for this run only, doesn't touch the saved choice), else the
    /// saved one. `None` on the first run.
    pub data_root: Option<PathBuf>,
    pub source: SourceMode,
    #[cfg(feature = "demo")]
    pub demo: demo::Mode,
}

static LAUNCH: OnceLock<Launch> = OnceLock::new();

impl Launch {
    pub fn get() -> &'static Self {
        LAUNCH.get().expect("main sets it before the UI starts")
    }

    fn from_args() -> Self {
        let mut data_dir = None;
        let mut dev = false;
        #[cfg(feature = "demo")]
        let mut demo = demo::Mode::default();
        let mut args = std::env::args_os().skip(1);
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some("--data-dir") => data_dir = args.next().map(PathBuf::from),
                Some("--dev") => dev = true,
                #[cfg(feature = "demo")]
                Some(flag) if demo.take_flag(flag) => {}
                // Not just ignored: the real app would start, with its downloads.
                #[cfg(all(debug_assertions, not(feature = "demo")))]
                Some(flag @ ("--demo" | "--demo-update" | "--gallery")) => {
                    log::error!("{flag} needs a build with `--features demo`");
                    std::process::exit(2);
                }
                _ => log::warn!("ignoring argument {arg:?}"),
            }
        }
        #[cfg(feature = "demo")]
        demo.check(data_dir.as_deref());
        // The variable works in any build (it may name the `sidecar/` folder); `--dev` only in
        // debug builds, where the checkout is known to exist.
        let from_env = std::env::var_os("VOPRE_DEV_SIDECAR")
            .filter(|v| !v.is_empty())
            .map(|v| {
                let path = PathBuf::from(v);
                if path.is_dir() {
                    path
                } else {
                    default_dev_sidecar()
                }
            });
        let source =
            match from_env.or_else(|| (dev && cfg!(debug_assertions)).then(default_dev_sidecar)) {
                Some(path) => SourceMode::Dev(path),
                None => SourceMode::Embedded,
            };
        Self {
            data_root: data_dir.or_else(vopre_env::location::load_saved_data_dir),
            source,
            #[cfg(feature = "demo")]
            demo,
        }
    }
}

fn default_dev_sidecar() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../sidecar"))
}

/// Where nsh may keep files of its own. Vopre gives it no reason to, but its default is the
/// user's profile, and Vopre must stay portable: so the data folder, or next to the program
/// before there is one.
fn nsh_data_dir(data_root: Option<&PathBuf>) -> Option<PathBuf> {
    match data_root {
        Some(root) => Some(root.join("cache").join("nsh")),
        None => Some(std::env::current_exe().ok()?.parent()?.join("vopre-ui")),
    }
}

#[native_module("vopre/app")]
fn native(registry: &mut Registry) {
    registry.register::<shell::App>();
}

fn main() -> impl std::process::Termination {
    #[cfg(feature = "demo")]
    demo::run_sidecar_if_asked();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let launch = LAUNCH.get_or_init(Launch::from_args);
    vopre_env::cleanup_after_update();

    platform::set_ui_sets(vec![nsh_base::registry(), registry()]);
    let theme =
        nsh_base::Theme::from_json(include_str!("../theme.json")).expect("theme.json is valid");
    let options = platform::AppOptions {
        app_id: APP_ID.into(),
        title: "Vopre".into(),
        data_dir: nsh_data_dir(launch.data_root.as_ref()),
        cache: platform::CacheOptions::off(),
        ..Default::default()
    };
    platform::run_app(
        platform::AppSource::Rust(
            platform::Root::of::<shell::App>()
                .tokens(theme.into_tokens())
                .app_id(APP_ID),
        ),
        options,
    )
}
