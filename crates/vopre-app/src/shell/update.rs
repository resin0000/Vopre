//! Checking for and installing a new version of the app. Settings shows it and asks for it, but the
//! tasks run here: they go on when the engine, and Settings with it, is replaced.

use std::path::PathBuf;

use nsh_core::element::desktop::quit;
use nsh_core::prelude::*;
use vopre_env::{Progress, ReleaseUpdate, UpdateAsset};

use super::Shell;
use crate::services::work;
use crate::t;
use crate::ui::{ToastKind, toast};

impl Shell {
    /// Look for a newer release without being asked.
    pub(super) fn check_updates_at_start(self) {
        work::run(self.root, check_latest_release, move |found| {
            self.update.change(|state| state.found_at_start(found));
        });
    }

    pub(super) fn check_updates(self) {
        if !self.update.change(|state| state.begin_check()) {
            return;
        }
        work::run(self.root, check_latest_release, move |found| {
            self.update.change(|state| state.finish_check(found));
        });
    }

    /// Download the new version and swap it in, then restart if nothing is at work. When installing
    /// fails (the app folder isn't writable, say), show why and offer the release page.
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
            move |report| download_and_apply(&asset, report),
            move |batch| self.update.change(|state| state.on_install_progress(batch)),
            move |applied| match applied {
                Ok(exe) => self.on_update_installed(exe),
                Err(err) => {
                    log::warn!("update failed: {err}");
                    self.update_error.set(t!(
                        "settings_tab.about.update_failed",
                        error = err.to_string()
                    ));
                    self.update.change(|state| state.finish_install(None));
                }
            },
        );
    }

    fn on_update_installed(self, exe: PathBuf) {
        // Before the update counts as installed: a question about closing the app goes then, and who
        // was about to close it doesn't want it to start again.
        let can_restart = self.can_restart();
        self.update.change(|state| state.finish_install(Some(exe)));
        if can_restart {
            self.restart_to_update();
        } else {
            toast(ToastKind::Success, t!("app.update_installed"));
        }
    }

    /// Whether a restart now interrupts nothing: not a choice of the data folder and not setup
    /// either.
    pub(super) fn can_restart(self) -> bool {
        let is_free = untracked(|| self.pages().is_some_and(|pages| !pages.job.is_at_work()));
        is_free && !self.is_asking_to_close() && !self.restarting.get()
    }

    /// Start the installed version in place of this one.
    pub(super) fn restart_to_update(self) {
        let installed = untracked(|| self.update.with(|state| state.installed.clone()));
        let Some(exe) = installed else {
            return;
        };
        // The new process reads the settings while this one is still closing.
        self.save_now();
        let started = std::process::Command::new(&exe)
            .args(std::env::args_os().skip(1))
            .spawn();
        match started {
            Ok(_) => {
                self.restarting.replace(true);
                quit();
            }
            Err(err) => {
                log::warn!("couldn't start {}: {err}", exe.display());
                toast(
                    ToastKind::Error,
                    t!("settings_tab.about.restart_failed", error = err.to_string()),
                );
            }
        }
    }
}

/// Blocking. The demo has an answer of its own.
fn check_latest_release() -> Option<ReleaseUpdate> {
    #[cfg(debug_assertions)]
    return crate::Launch::get().demo.check_latest_release();
    #[cfg(not(debug_assertions))]
    vopre_env::check_latest_release()
}

/// Blocking. The demo only pretends.
fn download_and_apply(
    asset: &UpdateAsset,
    report: &mut dyn FnMut(Progress),
) -> Result<PathBuf, vopre_env::Error> {
    #[cfg(debug_assertions)]
    return crate::Launch::get().demo.install_update(asset, report);
    #[cfg(not(debug_assertions))]
    vopre_core::update::download_and_apply(asset, report)
}
