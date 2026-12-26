//! The data and output folders, and the song cache.

use nsh_core::prelude::*;
use vopre_core::cache_prune::{CACHE_LIMIT_CHOICES_MB, limit_label};
use vopre_core::job::Cleaning;
use vopre_core::{storage, units};

use super::parts::{caption, folder_row};
use super::{SettingsEvent, SettingsScreen};
use crate::services::{files, open, work};
use crate::t;
use crate::ui::{Button, Confirm, button, confirm, group, option_row, row, select, view_of_width};

impl SettingsScreen {
    pub(super) fn storage(self) -> View {
        group(
            || t!("settings_tab.storage.title"),
            [
                self.data_folder(),
                self.output_folder(),
                self.cache_limit(),
                self.cache_clearing(),
            ],
        )
    }

    fn data_folder(self) -> View {
        let root = self
            .engine
            .with(|engine| engine.data().root().to_path_buf());
        let off = move || {
            if self.activity.is_job_busy() {
                Some(t!("settings_tab.after_job"))
            } else {
                // No job, so a song is being deleted.
                let deleting = self.job.source_locked.get();
                deleting.then(|| t!("settings_tab.after_deletion"))
            }
        };
        folder_row(
            || t!("settings_tab.storage.folder_label"),
            root.display().to_string(),
            row()
                .child(
                    button(|| t!("settings_tab.storage.open")).on_press(move || open::path(&root)),
                )
                .child(
                    self.change_button(off, || t!("settings_tab.storage.folder_hint"))
                        .on_press(move || self.emit(SettingsEvent::ChangeDataFolder)),
                ),
        )
    }

    fn output_folder(self) -> View {
        let songs = stored(self.engine.with(|engine| engine.data().songs()));
        let folder = computed(move || {
            self.settings
                .with(|s| s.job.output_dir.clone())
                .unwrap_or_else(|| songs.get())
        });
        let custom = computed(move || self.settings.with(|s| s.job.output_dir.is_some()));
        let off = move || {
            let busy = self.activity.is_job_busy();
            busy.then(|| t!("settings_tab.after_job"))
        };
        folder_row(
            || t!("settings_tab.storage.default_output_label"),
            move || folder.with(|dir| dir.display().to_string()),
            row()
                .child(when(custom, move || {
                    button(|| t!("job.output_dir.reset_default"))
                        .ghost()
                        .disabled(move || self.activity.is_job_busy())
                        .on_press(move || self.emit(SettingsEvent::SetDefaultOutputDir(None)))
                }))
                .child(
                    button(|| t!("settings_tab.storage.open"))
                        .on_press(move || open::path(folder.get_untracked())),
                )
                .child(
                    self.change_button(off, || t!("settings_tab.storage.default_output_hint"))
                        .on_press(move || self.choose_output_folder()),
                ),
        )
    }

    /// Off while `off` gives a reason, which it says in place of `hint`.
    fn change_button(
        self,
        off: impl Fn() -> Option<String> + Copy + 'static,
        hint: fn() -> String,
    ) -> Button {
        button(|| t!("settings_tab.storage.change"))
            .disabled(move || off().is_some())
            .tooltip(move || off().unwrap_or_else(hint))
    }

    fn choose_output_folder(self) {
        work::spawn_in(self.scope, async move {
            let prompt = t!("job.output_dir.pick_default_prompt");
            if let Some(dir) = files::pick_folder(prompt, None).await {
                self.emit(SettingsEvent::SetDefaultOutputDir(Some(dir)));
            }
        });
    }

    fn cache_limit(self) -> View {
        option_row(
            || t!("settings_tab.storage.auto_clean"),
            caption(|| t!("settings_tab.storage.auto_clean_hint")),
            view_of_width(7.5).child(select(
                || t!("settings_tab.storage.auto_clean"),
                move || Some(self.settings.with(|s| s.cache_limit_mb)),
                || {
                    let text = |mb| match mb {
                        0 => t!("settings_tab.storage.auto_clean_off"),
                        _ => limit_label(mb),
                    };
                    CACHE_LIMIT_CHOICES_MB.map(|mb| (mb, text(mb))).into()
                },
                false,
                move |mb| {
                    self.emit(SettingsEvent::SetCacheLimit(mb));
                    self.auto_clean_cache(mb);
                },
            )),
        )
    }

    fn cache_clearing(self) -> View {
        let state = move || match self.cache_bytes.get() {
            _ if self.activity.is_job_busy() => t!("settings_tab.after_job"),
            Some(bytes) => t!(
                "settings_tab.storage.cache_size",
                size = units::bytes(bytes)
            ),
            None => t!("settings_tab.storage.scanning"),
        };
        option_row(
            || t!("settings_tab.cache.clear_now"),
            caption(state),
            button(|| t!("settings_tab.cache.clear"))
                .loading(self.clearing_cache)
                .disabled(move || {
                    // Off while a song is being deleted, too.
                    self.job.source_locked.get() || self.cache_bytes.get().unwrap_or(0) == 0
                })
                .on_press(move || self.confirm_clear_cache()),
        )
    }

    /// Measure the song cache again. The shell calls it when the page opens and after a song was
    /// deleted.
    pub fn scan_cache_size(self) {
        // A cleanup measures when it is done.
        if self.clearing_cache.get_untracked() {
            return;
        }
        let data = self.engine.with(|engine| engine.data().clone());
        let scan = work::run(
            self.scope,
            move || storage::cache_bytes(&data),
            move |bytes| self.cache_bytes.set(Some(bytes)),
        );
        self.replace_cache_scan(Some(scan));
    }

    /// An older measurement must not arrive after a newer one.
    fn replace_cache_scan(self, scan: Option<Spawned<()>>) {
        if let Some(old) = self.cache_scan.replace(scan) {
            old.cancel();
        }
    }

    /// Trim the song cache to the size limit, then measure it.
    pub(super) fn auto_clean_cache(self, limit_mb: u32) {
        if self.begin_clearing(Cleaning::Trim) {
            self.run_auto_clean(limit_mb, false);
        }
    }

    /// After [`Self::begin_clearing`], in the same step.
    pub(super) fn run_auto_clean(self, limit_mb: u32, clear_tmp: bool) {
        let data = self.engine.with(|engine| engine.data().clone());
        // The model counts on this song's files being left alone.
        let keep = self
            .job
            .model
            .with(|model| model.open_song().map(|song| song.name.clone()));
        work::run(
            self.scope,
            move || storage::auto_clean(&data, limit_mb, clear_tmp, keep.as_deref()),
            move |(removed, remaining)| {
                self.end_clearing();
                self.cache_bytes.set(Some(remaining));
                if removed > 0 {
                    log::info!("auto-cleaned {removed} cached song(s)");
                    self.emit(SettingsEvent::CacheCleared);
                }
            },
        );
    }

    fn confirm_clear_cache(self) {
        let size = units::bytes(self.cache_bytes.get_untracked().unwrap_or(0));
        confirm(
            self.scope,
            Confirm {
                title: t!("settings_tab.cache.confirm_title"),
                body: t!("settings_tab.cache.confirm_body", size = size),
                action: t!("settings_tab.cache.clear"),
                keep: None,
                danger: true,
            },
            move || self.clear_cache(),
        );
    }

    fn clear_cache(self) {
        // The player of a song closed when its page was left, and none opens until the end.
        if !self.begin_clearing(Cleaning::Clear) {
            return;
        }
        let data = self.engine.with(|engine| engine.data().clone());
        work::run(
            self.scope,
            move || storage::clear_cache(&data),
            move |remaining| {
                self.end_clearing();
                self.cache_bytes.set(Some(remaining));
                self.emit(SettingsEvent::CacheCleared);
            },
        );
    }

    /// `false` while the cache is being cleaned, a job uses it or a song is being deleted.
    pub(super) fn begin_clearing(self, how: Cleaning) -> bool {
        if !self.job.begin_cleaning(how) {
            return false;
        }
        self.replace_cache_scan(None);
        self.clearing_cache.set(true);
        true
    }

    fn end_clearing(self) {
        self.clearing_cache.set(false);
        self.job.finish_cleaning();
    }
}
