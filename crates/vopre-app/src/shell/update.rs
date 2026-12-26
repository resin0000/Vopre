//! Checking for and installing a new version of the app. Settings shows it and asks for it, but the
//! tasks run here: they go on when the engine, and Settings with it, is replaced.

use nsh_core::element::desktop::quit;
use nsh_core::prelude::*;
use vopre_core::update;

use super::Shell;
use crate::services::work;
use crate::t;

impl Shell {
    pub(super) fn check_updates(self) {
        if !self.update.change(|state| state.begin_check()) {
            return;
        }
        work::run(self.root, vopre_env::check_latest_release, move |found| {
            self.update.change(|state| state.finish_check(found));
        });
    }

    /// Download the new version, swap it in and restart. When that fails (the app folder isn't
    /// writable, say), show why and offer the release page.
    pub(super) fn install_update(self) {
        let job_busy = untracked(|| {
            self.pages()
                .is_some_and(|pages| pages.activity.is_job_busy())
        });
        let Some(asset) = self.update.change(|state| state.begin_install(job_busy)) else {
            return;
        };
        work::run_with_progress(
            self.root,
            move |report| update::download_and_apply(&asset, report),
            move |batch| self.update.change(|state| state.on_install_progress(batch)),
            move |applied| {
                let restarted = applied.and_then(|exe| {
                    std::process::Command::new(&exe)
                        .args(std::env::args_os().skip(1))
                        .spawn()
                        .map_err(vopre_env::Error::from)
                });
                match &restarted {
                    Ok(_) => quit(),
                    Err(err) => {
                        log::warn!("update failed: {err}");
                        self.update_error.set(t!(
                            "settings_tab.about.update_failed",
                            error = err.to_string()
                        ));
                    }
                }
                self.update
                    .change(|state| state.finish_install(restarted.is_ok()));
            },
        );
    }
}
