//! The data and output folders, the song cache, and the GPU limit.

use nsh_core::prelude::*;
use vopre_core::cache_prune::{CACHE_LIMIT_CHOICES_MB, limit_label};
use vopre_core::settings::{MAX_GPU_LIMIT_PCT, MIN_GPU_LIMIT_PCT};
use vopre_core::{storage, units};
use vopre_protocol::DeviceStatus;

use super::parts::{name_with_hint, name_with_state, path_box, setting};
use super::{SettingsEvent, SettingsScreen};
use crate::services::{files, open, work};
use crate::t;
use crate::ui::{
    Choice, Confirm, Icon, button, card, card_title, code, col, confirm, divider, rem, row,
    segments, slider,
};

impl SettingsScreen {
    pub(super) fn storage_card(self) -> View {
        // The limit only throttles CUDA work; without an NVIDIA GPU it would do nothing.
        let has_cuda = self
            .engine
            .with(|engine| matches!(engine.info.device.status, DeviceStatus::Cuda));
        card()
            .child(card_title(|| t!("settings_tab.storage.title")))
            .child(self.data_folder())
            .child(divider())
            .child(self.output_folder())
            .child(divider())
            .child(self.cache_size())
            .child(self.cache_limit())
            .children(has_cuda.then(divider))
            .children(has_cuda.then(|| self.gpu_limit()))
    }

    fn data_folder(self) -> View {
        let root = self
            .engine
            .with(|engine| engine.data().root().to_path_buf());
        col()
            .child(name_with_hint(
                || t!("settings_tab.storage.folder_label"),
                || t!("settings_tab.storage.folder_hint"),
            ))
            .child(
                row()
                    .child(path_box(root.display().to_string()))
                    .child(
                        button(|| t!("settings_tab.storage.open"))
                            .small()
                            .icon(Icon::FolderOpen)
                            .on_press(move || open::path(&root)),
                    )
                    .child(
                        button(|| t!("settings_tab.storage.change"))
                            .small()
                            .disabled(move || self.activity.is_job_busy())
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
        let busy = move || self.activity.is_job_busy();
        col()
            .child(name_with_hint(
                || t!("settings_tab.storage.default_output_label"),
                || t!("settings_tab.storage.default_output_hint"),
            ))
            .child(
                row()
                    .child(path_box(move || {
                        folder.with(|dir| dir.display().to_string())
                    }))
                    .child(
                        button(|| t!("settings_tab.storage.open"))
                            .small()
                            .icon(Icon::FolderOpen)
                            .on_press(move || open::path(folder.get_untracked())),
                    )
                    .child(
                        button(|| t!("job.output_dir.set_default"))
                            .small()
                            .disabled(busy)
                            .on_press(move || self.choose_output_folder()),
                    )
                    .child(when(custom, move || {
                        button(|| t!("job.output_dir.reset_default"))
                            .small()
                            .ghost()
                            .disabled(busy)
                            .on_press(move || self.emit(SettingsEvent::SetDefaultOutputDir(None)))
                    })),
            )
    }

    fn choose_output_folder(self) {
        work::spawn_in(self.scope, async move {
            let prompt = t!("job.output_dir.pick_default_prompt");
            if let Some(dir) = files::pick_folder(prompt, None).await {
                self.emit(SettingsEvent::SetDefaultOutputDir(Some(dir)));
            }
        });
    }

    fn cache_size(self) -> View {
        setting(
            name_with_state(
                || t!("settings_tab.storage.cache_label"),
                move || match self.cache_bytes.get() {
                    Some(bytes) => {
                        t!(
                            "settings_tab.storage.cache_size",
                            size = units::bytes(bytes)
                        )
                    }
                    None => t!("settings_tab.storage.scanning"),
                },
            ),
            button(|| t!("settings_tab.cache.clear"))
                .small()
                .danger_outline()
                .loading(self.clearing_cache)
                .disabled(move || {
                    self.activity.is_job_busy() || self.cache_bytes.get().unwrap_or(0) == 0
                })
                .on_press(move || self.confirm_clear_cache()),
        )
    }

    fn cache_limit(self) -> View {
        col()
            .gap(px(6.0))
            .child(name_with_state(
                || t!("settings_tab.storage.auto_clean"),
                || t!("settings_tab.storage.auto_clean_hint"),
            ))
            .child(segments(
                || t!("settings_tab.storage.auto_clean"),
                move || self.settings.with(|s| s.cache_limit_mb),
                CACHE_LIMIT_CHOICES_MB.map(|mb| {
                    Choice::new(mb, move || {
                        if mb == 0 {
                            t!("settings_tab.storage.auto_clean_off")
                        } else {
                            limit_label(mb)
                        }
                    })
                }),
                false,
                move |mb| {
                    self.emit(SettingsEvent::SetCacheLimit(mb));
                    self.auto_clean_cache(mb);
                },
            ))
    }

    fn gpu_limit(self) -> View {
        let pct = computed(move || {
            self.settings
                .with(|s| s.gpu_limit_pct.clamp(MIN_GPU_LIMIT_PCT, MAX_GPU_LIMIT_PCT))
        });
        setting(
            name_with_hint(
                || t!("job.compute.limit"),
                || t!("settings_tab.storage.gpu_hint"),
            ),
            row()
                .flex_none()
                .gap_3()
                .child(row().w(rem(9.0)).child(slider(
                    || t!("job.compute.limit"),
                    move || f64::from(pct.get()),
                    (
                        f64::from(MIN_GPU_LIMIT_PCT),
                        f64::from(MAX_GPU_LIMIT_PCT),
                        5.0,
                    ),
                    false,
                    move |value| {
                        let next =
                            (value.round() as u32).clamp(MIN_GPU_LIMIT_PCT, MAX_GPU_LIMIT_PCT);
                        if next != pct.get_untracked() {
                            self.emit(SettingsEvent::SetGpuLimit(next));
                        }
                    },
                )))
                .child(
                    code(move || format!("{}%", pct.get()))
                        .w(rem(2.75))
                        .text_color(|| nsh_base::theme().muted_foreground),
                ),
        )
    }

    /// Measure the song cache again. The shell calls it when the tab opens and after a song was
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
        if self.begin_clearing() {
            self.run_auto_clean(limit_mb, false);
        }
    }

    /// `clearing_cache` is set already.
    pub(super) fn run_auto_clean(self, limit_mb: u32, clear_tmp: bool) {
        let data = self.engine.with(|engine| engine.data().clone());
        work::run(
            self.scope,
            move || storage::auto_clean(&data, limit_mb, clear_tmp, None),
            move |(removed, remaining)| {
                self.clearing_cache.set(false);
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
        if !self.begin_clearing() {
            return;
        }
        let data = self.engine.with(|engine| engine.data().clone());
        work::run(
            self.scope,
            move || storage::clear_cache(&data),
            move |remaining| {
                self.clearing_cache.set(false);
                self.cache_bytes.set(Some(remaining));
                self.emit(SettingsEvent::CacheCleared);
            },
        );
    }

    /// `false` while the cache is being cleaned or a job uses it.
    fn begin_clearing(self) -> bool {
        if untracked(|| self.clearing_cache.get() || self.activity.is_job_busy()) {
            return false;
        }
        self.replace_cache_scan(None);
        self.clearing_cache.set(true);
        true
    }
}
