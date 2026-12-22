//! Vopre desktop app: pick a data folder, set up the Python engine there, then process songs.
//!
//! ```text
//! AppShell (one window)  ── title bar: device, models, language, theme, window buttons
//!   ├─ FirstRunView      no saved data folder yet
//!   ├─ SetupView         uv / FFmpeg / Python env → start the sidecar → default models
//!   ├─ JobView           source + options → job.run → result
//!   └─ ModelsView        model library: search, download, delete (opened from JobView)
//! ```
//!
//! Debug flags: `--data-dir <path>` uses a folder without saving it; `--dev` (or the
//! `VOPRE_DEV_SIDECAR` variable, optionally set to a path) runs the sidecar from the checkout.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

rust_i18n::i18n!("locales", fallback = "en");

mod activity;
mod download_progress;
mod first_run;
#[cfg(test)]
mod i18n_check;
mod icons;
mod job;
mod locale;
mod model_list;
mod model_notes;
mod model_picker;
mod models;
mod player;
mod settings_view;
mod setup;
mod shell;
mod sound;
mod stage_text;
mod theme;
mod work;

use std::path::PathBuf;

use gpui_kit::*;
// The logic lives in vopre-core; the screens reach it as `crate::settings` and so on.
use vopre_core::{cache_prune, engine, model_query, settings, units};
use vopre_env::SourceMode;

actions!(
    vopre,
    [
        Quit,
        Confirm,
        StartJob,
        CancelJob,
        TogglePlayback,
        PreviousTrack,
        NextTrack,
        SeekBack,
        SeekForward,
        GoBack
    ]
);

/// How this run was launched.
#[derive(Debug, Clone)]
pub struct Launch {
    /// Use this data folder for this run only (doesn't touch the saved choice).
    pub data_dir: Option<PathBuf>,
    pub source: SourceMode,
}

impl Launch {
    fn from_args() -> Self {
        let mut data_dir = None;
        let mut dev = false;
        let mut args = std::env::args_os().skip(1);
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some("--data-dir") => data_dir = args.next().map(PathBuf::from),
                Some("--dev") => dev = true,
                _ => log::warn!("ignoring argument {arg:?}"),
            }
        }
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
        Self { data_dir, source }
    }
}

fn default_dev_sidecar() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../sidecar"))
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let launch = Launch::from_args();
    vopre_env::cleanup_after_update();

    application().with_assets(icons::AppAssets).run(move |cx| {
        init(cx);
        theme::install(cx);
        cx.bind_keys([
            KeyBinding::new("enter", Confirm, Some("SetupView")),
            KeyBinding::new("ctrl-enter", StartJob, Some("JobView")),
            KeyBinding::new("escape", CancelJob, Some("JobView")),
            KeyBinding::new("space", TogglePlayback, Some("JobView")),
            KeyBinding::new("q", PreviousTrack, Some("JobView")),
            KeyBinding::new("a", SeekBack, Some("JobView")),
            KeyBinding::new("left", SeekBack, Some("JobView")),
            KeyBinding::new("e", NextTrack, Some("JobView")),
            KeyBinding::new("d", SeekForward, Some("JobView")),
            KeyBinding::new("right", SeekForward, Some("JobView")),
            KeyBinding::new("escape", GoBack, Some("ModelsView")),
            KeyBinding::new("ctrl-q", Quit, None),
        ]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        // No OS title bar: the shell draws its own (`component::TitleBar`), which keeps the
        // native window buttons' behavior (Snap Layouts on Windows, traffic lights on macOS).
        // 1280×900 leaves room for the whole sidebar without scrolling; on a small screen
        // (or one at a high DPI scale) it shrinks to 90% of the display, never below the minimum.
        let mut initial = size(px(1280.), px(900.));
        if let Some(display) = cx.primary_display() {
            let screen = display.bounds().size;
            initial.width = initial.width.min(screen.width * 0.9).max(px(920.));
            initial.height = initial.height.min(screen.height * 0.9).max(px(640.));
        }
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, initial, cx))),
            window_min_size: Some(size(px(920.), px(640.))),
            ..component::TitleBar::window_options()
        };
        open_window(options, cx, move |window, cx| {
            cx.new(|cx| shell::AppShell::new(launch, window, cx))
        })
        .detach_and_log_err(cx);
    });
}
