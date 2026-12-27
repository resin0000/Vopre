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
//! Flags: `--data-dir <path>` uses a folder for this run, with a config file of its own in it.
//! Debug builds also have `--dev` (or
//! the `VOPRE_DEV_SIDECAR` variable, optionally set to a path), which runs the sidecar from the
//! checkout.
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
use vopre_core::config::Config;
use vopre_core::settings::Settings;
use vopre_env::SourceMode;

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(target_os = "windows")]
use nsh_platform_windows as platform;

/// Debug builds have their own, or starting one would only show the Vopre that runs already.
const APP_ID: &str = if cfg!(debug_assertions) {
    "dev.vopre.app.debug"
} else {
    "dev.vopre.app"
};

/// How this run was launched.
#[derive(Debug, Clone)]
pub struct Launch {
    /// With `--data-dir` the one of that folder, and the user's is left alone.
    pub config: Config,
    pub settings: Settings,
    /// Only show the Vopre that runs already, if there is one: both would write the same config, and
    /// the second would empty the folder for temporary files while the first works there. Not with
    /// `--data-dir`.
    pub only_once: bool,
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
        #[cfg(debug_assertions)]
        let mut dev = false;
        #[cfg(feature = "demo")]
        let mut demo = demo::Mode::default();
        let mut args = std::env::args_os().skip(1);
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some("--data-dir") => data_dir = args.next().map(PathBuf::from),
                #[cfg(debug_assertions)]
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
        #[cfg(debug_assertions)]
        let source = dev_sidecar(dev).map_or(SourceMode::Embedded, SourceMode::Dev);
        #[cfg(not(debug_assertions))]
        let source = SourceMode::Embedded;
        let (config, settings) = Config::load(data_dir.as_deref());
        Self {
            config,
            settings,
            only_once: data_dir.is_none(),
            source,
            #[cfg(feature = "demo")]
            demo,
        }
    }
}

/// The sidecar folder to run from instead of the embedded copy, if `--dev` or the variable asks for
/// it. Not in release builds: they would contain the path of the checkout.
#[cfg(debug_assertions)]
fn dev_sidecar(flag: bool) -> Option<PathBuf> {
    let checkout = || PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../sidecar"));
    match std::env::var_os("VOPRE_DEV_SIDECAR").filter(|value| !value.is_empty()) {
        Some(value) => Some(PathBuf::from(value))
            .filter(|path| path.is_dir())
            .or_else(|| Some(checkout())),
        None => flag.then(checkout),
    }
}

/// Where nsh may keep files of its own. Vopre gives it no reason to, but its default is another
/// folder in the user's profile: so the data folder, or that of the config before there is one.
fn nsh_data_dir(config: &Config) -> PathBuf {
    match config.data_dir() {
        Some(root) => root.join("cache").join("nsh"),
        None => vopre_env::location::user_config_dir().join("nsh"),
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
    // Nothing here may change files: this can be a second Vopre, which ends in `run_app`.
    let launch = LAUNCH.get_or_init(Launch::from_args);

    platform::set_ui_sets(vec![nsh_base::registry(), registry()]);
    let theme =
        nsh_base::Theme::from_json(include_str!("../theme.json")).expect("theme.json is valid");
    let options = platform::AppOptions {
        app_id: APP_ID.into(),
        title: "Vopre".into(),
        data_dir: Some(nsh_data_dir(&launch.config)),
        cache: platform::CacheOptions::off(),
        // macOS starts an app only once anyway.
        #[cfg(not(target_os = "macos"))]
        single_instance: launch.only_once,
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
