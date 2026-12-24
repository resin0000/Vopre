//! The version and its updates, reporting a problem, and the license.

use nsh_core::element::desktop::quit;
use nsh_core::prelude::*;
use vopre_core::update;

use super::SettingsScreen;
use super::parts::caption;
use crate::services::{open, work};
use crate::t;
use crate::ui::{Icon, button, group, option_row, row};

const GITHUB_REPO_URL: &str = "https://github.com/resin0000/Vopre";
const GITHUB_ISSUES_URL: &str = "https://github.com/resin0000/Vopre/issues";
const LICENSE_URL: &str = "https://github.com/resin0000/Vopre/blob/main/LICENSE";

impl SettingsScreen {
    pub(super) fn about(self) -> View {
        let logs = self.engine.with(|engine| engine.data().logs());
        group(
            || t!("settings_tab.about.title"),
            [
                option_row(
                    "Vopre",
                    caption(move || self.update_text()),
                    self.update_buttons(),
                ),
                option_row(
                    || t!("settings_tab.about.contact_label"),
                    caption(|| t!("settings_tab.about.contact_hint")),
                    row()
                        .child(
                            button(|| t!("settings_tab.about.open_logs"))
                                .on_press(move || open::path(&logs)),
                        )
                        .child(
                            button(|| t!("settings_tab.about.issues"))
                                .on_press(|| open::url(GITHUB_ISSUES_URL)),
                        ),
                ),
                option_row(
                    || t!("settings_tab.about.license_label"),
                    caption(|| t!("settings_tab.about.license_hint")),
                    row()
                        .child(
                            button(|| t!("settings_tab.about.license_btn"))
                                .on_press(|| open::url(LICENSE_URL)),
                        )
                        .child(
                            button(|| t!("settings_tab.about.homepage"))
                                .on_press(|| open::url(GITHUB_REPO_URL)),
                        ),
                ),
            ],
        )
    }

    fn update_text(self) -> String {
        const VERSION: &str = env!("CARGO_PKG_VERSION");
        self.update.with(|state| {
            if let Some(pct) = state.installing {
                t!("settings_tab.about.installing", percent = pct)
            } else if state.install_failed {
                self.update_error.get()
            } else if let Some(found) = &state.available {
                t!("app.update_available", version = &found.version)
            } else if state.up_to_date {
                t!("settings_tab.about.up_to_date", version = VERSION)
            } else {
                t!("settings_tab.about.current_version", version = VERSION)
            }
        })
    }

    fn update_buttons(self) -> View {
        let can_install = computed(move || self.update.with(|state| state.can_install()));
        let only_page = computed(move || {
            self.update.with(|state| state.available.is_some()) && !can_install.get()
        });
        row()
            .flex_none()
            .child(when(can_install, move || self.install_button()))
            .child(when(only_page, move || {
                button(|| t!("settings_tab.about.download_update"))
                    .primary()
                    .icon(Icon::ArrowDown)
                    .on_press(move || {
                        let page = untracked(|| {
                            self.update.with(|state| {
                                state.available.as_ref().map(|found| found.url.clone())
                            })
                        });
                        if let Some(page) = page {
                            open::url(&page);
                        }
                    })
            }))
            .child(
                button(|| t!("settings_tab.about.check_update"))
                    .loading(move || self.update.with(|state| state.checking))
                    .on_press(move || self.check_updates()),
            )
    }

    fn install_button(self) -> impl IntoElement {
        button(|| t!("settings_tab.about.install_update"))
            .primary()
            .icon(Icon::ArrowDown)
            .loading(move || self.update.with(|state| state.installing.is_some()))
            .disabled(move || self.activity.is_job_busy())
            .tooltip(move || {
                if self.activity.is_job_busy() {
                    t!("settings_tab.about.install_busy")
                } else {
                    t!("settings_tab.about.install_hint")
                }
            })
            .on_press(move || self.install_update())
    }

    fn check_updates(self) {
        if !self.update.change(|state| state.begin_check()) {
            return;
        }
        work::run(self.scope, vopre_env::check_latest_release, move |found| {
            self.update.change(|state| state.finish_check(found));
        });
    }

    /// Download the new version, swap it in and restart. When that fails (the app folder isn't
    /// writable, say), show why and offer the release page.
    fn install_update(self) {
        let job_busy = untracked(|| self.activity.is_job_busy());
        let Some(asset) = self.update.change(|state| state.begin_install(job_busy)) else {
            return;
        };
        work::run_with_progress(
            self.scope,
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
