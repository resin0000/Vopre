//! Dedicated Settings tab: language, theme, completion sound, data folder & cache cleanup,
//! GPU duty limit, installed model deletion, updates, contact, and license information.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Selectable as _, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariant, ButtonVariants as _},
    h_flex,
    label::Label,
    scroll::ScrollableElement as _,
    select::{Select, SelectState},
    slider::{Slider, SliderEvent, SliderState},
    switch::Switch,
    tag::Tag,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use vopre_env::ReleaseUpdate;
use vopre_protocol::{Language, ModelCatalog, SepMode, SepStep};

use crate::activity::Activity;
use crate::cache_prune::{self, CACHE_LIMIT_CHOICES_MB, dir_size};
use crate::engine::Engine;
use crate::settings::{
    DEFAULT_UI_SCALE_PCT, MAX_GPU_LIMIT_PCT, MAX_UI_SCALE_PCT, MIN_GPU_LIMIT_PCT, MIN_UI_SCALE_PCT,
    ThemeChoice, UI_SCALE_STEP_PCT,
};
use crate::units;

const GITHUB_REPO_URL: &str = "https://github.com/resin0000/Vopre";
const GITHUB_ISSUES_URL: &str = "https://github.com/resin0000/Vopre/issues";
const LICENSE_URL: &str = "https://github.com/resin0000/Vopre/blob/main/LICENSE";

pub enum SettingsEvent {
    ToggleTheme,
    SetSound(bool),
    SetUiScale(u32),
    SetGpuLimit(u32),
    SetCacheLimit(u32),
    SetDefaultOutputDir(Option<PathBuf>),
    OpenModelsLibrary,
    ChangeDataFolder,
    CacheCleared,
}

#[derive(Clone)]
struct InstalledModule {
    id: String,
    name: SharedString,
    arch: SharedString,
    stage: SharedString,
    preset: Option<SharedString>,
    bytes: u64,
}

pub struct SettingsView {
    engine: Arc<Engine>,
    activity: Entity<Activity>,
    language: Language,
    language_select: Entity<SelectState<Vec<SharedString>>>,
    theme: ThemeChoice,
    sound: bool,
    ui_scale_pct: u32,
    gpu_limit_pct: u32,
    gpu_limit: Entity<SliderState>,
    default_output_dir: Option<PathBuf>,
    update: Option<ReleaseUpdate>,
    checking_update: bool,
    update_checked_none: bool,
    /// Download progress (0–100) while an update is being installed.
    installing_update: Option<u8>,
    update_error: Option<SharedString>,
    _install_task: Option<Task<()>>,
    cache_bytes: Option<u64>,
    clearing_cache: bool,
    cache_limit_mb: u32,
    /// Last seen `Activity::is_job_busy`, to clean up once a job ends.
    was_job_busy: bool,
    installed_modules: Vec<InstalledModule>,
    pending_delete_id: Option<String>,
    deleting_id: Option<String>,
    models_revision: u64,
    _cache_task: Option<Task<()>>,
    _delete_task: Option<Task<()>>,
    _update_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

pub struct SettingsInit {
    pub engine: Arc<Engine>,
    pub activity: Entity<Activity>,
    pub language: Language,
    pub language_select: Entity<SelectState<Vec<SharedString>>>,
    pub theme: ThemeChoice,
    pub sound: bool,
    pub ui_scale_pct: u32,
    pub gpu_limit_pct: u32,
    pub cache_limit_mb: u32,
    pub default_output_dir: Option<PathBuf>,
    pub update: Option<ReleaseUpdate>,
}

pub struct SettingsSync {
    pub language: Language,
    pub theme: ThemeChoice,
    pub sound: bool,
    pub ui_scale_pct: u32,
    pub gpu_limit_pct: u32,
    pub default_output_dir: Option<PathBuf>,
    pub update: Option<ReleaseUpdate>,
}

impl EventEmitter<SettingsEvent> for SettingsView {}

impl SettingsView {
    pub fn new(init: SettingsInit, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let SettingsInit {
            engine,
            activity,
            language,
            language_select,
            theme,
            sound,
            ui_scale_pct,
            gpu_limit_pct,
            cache_limit_mb,
            default_output_dir,
            update,
        } = init;
        let ui_scale_pct = ui_scale_pct.clamp(MIN_UI_SCALE_PCT, MAX_UI_SCALE_PCT);
        let gpu_limit_pct = gpu_limit_pct.clamp(MIN_GPU_LIMIT_PCT, MAX_GPU_LIMIT_PCT);
        let gpu_limit = cx.new(|_| {
            SliderState::new()
                .min(MIN_GPU_LIMIT_PCT as f32)
                .max(MAX_GPU_LIMIT_PCT as f32)
                .step(5.)
                .default_value(gpu_limit_pct as f32)
        });
        let models_revision = activity.read(cx).models_revision();
        let subscriptions = vec![
            cx.subscribe(&gpu_limit, |this, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(v) | SliderEvent::Release(v)) = event;
                let pct = (v.start().round() as u32).clamp(MIN_GPU_LIMIT_PCT, MAX_GPU_LIMIT_PCT);
                if this.gpu_limit_pct != pct {
                    this.gpu_limit_pct = pct;
                    cx.emit(SettingsEvent::SetGpuLimit(pct));
                    cx.notify();
                }
            }),
            cx.observe(&activity, |this, activity, cx| {
                let busy = activity.read(cx).is_job_busy();
                if this.was_job_busy && !busy {
                    this.auto_clean_cache(false, cx);
                }
                this.was_job_busy = busy;
                let rev = activity.read(cx).models_revision();
                if rev != this.models_revision {
                    this.models_revision = rev;
                    this.refresh_installed_modules();
                    cx.notify();
                }
            }),
        ];
        let mut this = Self {
            engine,
            activity,
            language,
            language_select,
            theme,
            sound,
            ui_scale_pct,
            gpu_limit_pct,
            gpu_limit,
            default_output_dir,
            update,
            checking_update: false,
            update_checked_none: false,
            installing_update: None,
            update_error: None,
            _install_task: None,
            cache_bytes: None,
            clearing_cache: false,
            cache_limit_mb,
            was_job_busy: false,
            installed_modules: Vec::new(),
            pending_delete_id: None,
            deleting_id: None,
            models_revision,
            _cache_task: None,
            _delete_task: None,
            _update_task: None,
            _subscriptions: subscriptions,
        };
        this.refresh_installed_modules();
        // Startup: no job is running yet, so leftovers in tmp are from an interrupted run.
        this.auto_clean_cache(true, cx);
        this
    }

    /// Clear `tmp` (on startup) and trim the song cache to the size limit, then re-measure.
    fn auto_clean_cache(&mut self, startup: bool, cx: &mut Context<Self>) {
        if self.clearing_cache || self.activity.read(cx).is_job_busy() {
            return;
        }
        self.clearing_cache = true;
        let data = self.engine.data().clone();
        let limit_mb = self.cache_limit_mb;
        self._cache_task = Some(cx.spawn(async move |this, cx| {
            let (removed, remaining) = cx
                .background_executor()
                .spawn(async move {
                    let dirs = cache_dirs(&data);
                    if startup {
                        clear_dir(&dirs.tmp);
                    }
                    let removed = if limit_mb == 0 {
                        0
                    } else {
                        cache_prune::prune_song_cache(
                            &dirs.song_cache,
                            cache_prune::limit_bytes(limit_mb),
                        )
                    };
                    (removed, measure_cache_bytes(&dirs))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.clearing_cache = false;
                this.cache_bytes = Some(remaining);
                if removed > 0 {
                    log::info!("auto-cleaned {removed} cached song(s)");
                    cx.emit(SettingsEvent::CacheCleared);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn set_cache_limit(&mut self, limit_mb: u32, cx: &mut Context<Self>) {
        if self.cache_limit_mb == limit_mb {
            return;
        }
        self.cache_limit_mb = limit_mb;
        cx.emit(SettingsEvent::SetCacheLimit(limit_mb));
        self.auto_clean_cache(false, cx);
        cx.notify();
    }

    pub fn sync_state(&mut self, sync: SettingsSync, window: &mut Window, cx: &mut Context<Self>) {
        let clamped_scale = sync.ui_scale_pct.clamp(MIN_UI_SCALE_PCT, MAX_UI_SCALE_PCT);
        let clamped = sync
            .gpu_limit_pct
            .clamp(MIN_GPU_LIMIT_PCT, MAX_GPU_LIMIT_PCT);
        let lang_changed = self.language != sync.language;
        self.language = sync.language;
        self.theme = sync.theme;
        self.sound = sync.sound;
        self.ui_scale_pct = clamped_scale;
        self.default_output_dir = sync.default_output_dir;
        if self.gpu_limit_pct != clamped {
            self.gpu_limit_pct = clamped;
            self.gpu_limit
                .update(cx, |s, cx| s.set_value(clamped as f32, window, cx));
        }
        if sync.update.is_some() {
            self.update = sync.update;
        }
        if lang_changed {
            self.refresh_installed_modules();
        }
        cx.notify();
    }

    pub fn scan_cache_size(&mut self, cx: &mut Context<Self>) {
        let data = self.engine.data().clone();
        self._cache_task = Some(cx.spawn(async move |this, cx| {
            let bytes = cx
                .background_executor()
                .spawn(async move { measure_cache_bytes(&cache_dirs(&data)) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.cache_bytes = Some(bytes);
                cx.notify();
            });
        }));
    }

    fn refresh_installed_modules(&mut self) {
        let catalog = &self.engine.catalog;
        let all: Vec<&str> = catalog.models.keys().map(String::as_str).collect();
        let missing: HashSet<String> = self.engine.missing(&all).into_iter().collect();
        let known: BTreeMap<String, u64> =
            vopre_env::known_sizes(self.engine.data(), catalog, &all);

        let mut list: Vec<InstalledModule> = catalog
            .models
            .iter()
            .filter(|(id, _)| !missing.contains(id.as_str()))
            .map(|(id, spec)| {
                let bytes = known
                    .get(id.as_str())
                    .copied()
                    .unwrap_or(u64::from(spec.size_mb) * 1024 * 1024);
                let (arch, stage, preset) = describe_module(catalog, id);
                InstalledModule {
                    id: id.clone(),
                    name: catalog.display_name(id).to_string().into(),
                    arch,
                    stage,
                    preset,
                    bytes,
                }
            })
            .collect();
        list.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
        self.installed_modules = list;
    }

    fn choose_default_output_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t!("job.output_dir.pick_default_prompt").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.default_output_dir = Some(path.clone());
                cx.emit(SettingsEvent::SetDefaultOutputDir(Some(path)));
                cx.notify();
            });
        })
        .detach();
    }

    fn confirm_clear_cache(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let size_txt = units::bytes(self.cache_bytes.unwrap_or(0));
        let this = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let this = this.clone();
            alert
                .title(t!("settings_tab.cache.confirm_title").into_owned())
                .description(t!("settings_tab.cache.confirm_body", size = size_txt).into_owned())
                .confirm()
                .ok_text(t!("settings_tab.cache.clear").into_owned())
                .ok_variant(ButtonVariant::Danger)
                .cancel_text(t!("common.cancel").into_owned())
                .on_ok(move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.clear_cache(cx));
                    true
                })
        });
    }

    fn clear_cache(&mut self, cx: &mut Context<Self>) {
        if self.clearing_cache || self.activity.read(cx).is_job_busy() {
            return;
        }
        self.clearing_cache = true;
        let data = self.engine.data().clone();
        self._cache_task = Some(cx.spawn(async move |this, cx| {
            let remaining = cx
                .background_executor()
                .spawn(async move {
                    let dirs = cache_dirs(&data);
                    remove_cache_dirs(&dirs);
                    measure_cache_bytes(&dirs)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.clearing_cache = false;
                this.cache_bytes = Some(remaining);
                cx.emit(SettingsEvent::CacheCleared);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn request_delete_module(&mut self, id: String, cx: &mut Context<Self>) {
        let activity = self.activity.read(cx);
        if activity.is_job_busy() || activity.is_library_busy() || self.deleting_id.is_some() {
            return;
        }
        self.pending_delete_id = Some(id);
        cx.notify();
        cx.refresh_windows();
    }

    fn delete_module(&mut self, id: String, cx: &mut Context<Self>) {
        self.pending_delete_id = None;
        self.deleting_id = Some(id.clone());
        self.activity
            .update(cx, |a, cx| a.set_library_busy(true, cx));
        let data = self.engine.data().clone();
        let catalog = self.engine.catalog.clone();
        self._delete_task = Some(cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { vopre_env::delete_model(&data, &catalog, &id) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.deleting_id = None;
                if let Err(err) = res {
                    log::warn!("delete model failed: {err}");
                }
                this.refresh_installed_modules();
                this.activity.update(cx, |a, cx| {
                    a.set_library_busy(false, cx);
                    a.models_changed(cx);
                });
                cx.notify();
                cx.refresh_windows();
            });
        }));
        cx.notify();
        cx.refresh_windows();
    }

    fn check_updates(&mut self, cx: &mut Context<Self>) {
        if self.checking_update {
            return;
        }
        self.checking_update = true;
        self.update_checked_none = false;
        self._update_task = Some(cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { vopre_env::check_latest_release() })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.checking_update = false;
                if res.is_some() {
                    this.update = res;
                } else {
                    this.update_checked_none = true;
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Download the new version, swap it in and restart. Falls back to showing the error (and
    /// the release page button) when anything fails, e.g. the app folder isn't writable.
    fn install_update(&mut self, cx: &mut Context<Self>) {
        let Some(asset) = self.update.as_ref().and_then(|u| u.installer.clone()) else {
            return;
        };
        if self.installing_update.is_some() || self.activity.read(cx).is_job_busy() {
            return;
        }
        self.installing_update = Some(0);
        self.update_error = None;
        self._install_task = Some(crate::work::run_with_progress(
            cx,
            move |report: &mut dyn FnMut(vopre_env::Progress)| {
                let cancel = vopre_env::CancelToken::new();
                let new_exe = vopre_env::download_update(&asset, &cancel, report)?;
                vopre_env::apply_update(&new_exe).map_err(vopre_env::Error::from)
            },
            |this: &mut Self, batch: Vec<vopre_env::Progress>, cx| {
                for p in batch {
                    if let vopre_env::Progress::Download { done, total, .. } = p
                        && total > 0
                    {
                        this.installing_update = Some((done.min(total) * 100 / total) as u8);
                    }
                }
                cx.notify();
            },
            |this: &mut Self, result, cx| {
                this.installing_update = None;
                match result.and_then(|exe| {
                    std::process::Command::new(&exe)
                        .args(std::env::args_os().skip(1))
                        .spawn()
                        .map_err(vopre_env::Error::from)
                }) {
                    Ok(_) => cx.quit(),
                    Err(err) => {
                        log::warn!("update failed: {err}");
                        this.update_error = Some(
                            t!("settings_tab.about.update_failed", error = err.to_string())
                                .into_owned()
                                .into(),
                        );
                        cx.notify();
                    }
                }
            },
        ));
        cx.notify();
    }

    fn set_ui_scale(&mut self, pct: u32, cx: &mut Context<Self>) {
        let next = pct.clamp(MIN_UI_SCALE_PCT, MAX_UI_SCALE_PCT);
        if self.ui_scale_pct == next {
            return;
        }
        self.ui_scale_pct = next;
        cx.emit(SettingsEvent::SetUiScale(next));
        cx.notify();
    }

    fn step_ui_scale(&mut self, delta: i32, cx: &mut Context<Self>) {
        let next = (self.ui_scale_pct as i32 + delta)
            .clamp(MIN_UI_SCALE_PCT as i32, MAX_UI_SCALE_PCT as i32) as u32;
        self.set_ui_scale(next, cx);
    }

    fn card(&self, title: SharedString, cx: &App) -> gpui_kit::gpui::Div {
        let theme = cx.theme();
        v_flex()
            .gap_3()
            .p_4()
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .bg(theme.group_box)
            .child(Label::new(title).text_sm().font_semibold())
    }

    fn render_appearance_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();

        self.card(t!("settings_tab.appearance.title").into_owned().into(), cx)
            .child(
                h_flex()
                    .justify_between()
                    .gap_3()
                    .child(
                        crate::theme::with_hint(
                            Label::new(t!("app.language")).text_sm(),
                            "settings-appearance-lang-hint",
                            t!("settings_tab.appearance.lang_hint"),
                            cx,
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(
                        div().w(rems(10.5)).flex_none().child(
                            Select::new(&self.language_select)
                                .small()
                                .icon(IconName::Globe)
                                .accessibility_label(t!("app.language").into_owned()),
                        ),
                    ),
            )
            .child(
                h_flex()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .justify_between()
                    .gap_3()
                    .child(
                        crate::theme::with_hint(
                            Label::new(t!("settings_tab.appearance.theme")).text_sm(),
                            "settings-appearance-theme-hint",
                            t!("settings_tab.appearance.theme_hint"),
                            cx,
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(
                        Button::new("settings-theme-toggle")
                            .small()
                            .outline()
                            .icon(if self.theme == ThemeChoice::Dark {
                                IconName::Sun
                            } else {
                                IconName::Moon
                            })
                            .label(if self.theme == ThemeChoice::Dark {
                                t!("app.light_mode")
                            } else {
                                t!("app.dark_mode")
                            })
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.emit(SettingsEvent::ToggleTheme);
                            })),
                    ),
            )
            .child(
                h_flex()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .justify_between()
                    .gap_3()
                    .child(
                        crate::theme::with_hint(
                            Label::new(t!("job.sound")).text_sm(),
                            "settings-appearance-sound-hint",
                            t!("settings_tab.appearance.sound_hint"),
                            cx,
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(Switch::new("settings-sound").checked(self.sound).on_change(
                        cx.listener(|this, v: &bool, _, cx| {
                            this.sound = *v;
                            cx.emit(SettingsEvent::SetSound(*v));
                            cx.notify();
                        }),
                    )),
            )
            .child(
                h_flex()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .justify_between()
                    .gap_3()
                    .child(
                        crate::theme::with_hint(
                            Label::new(t!("settings_tab.appearance.scale")).text_sm(),
                            "settings-appearance-scale-hint",
                            t!("settings_tab.appearance.scale_hint"),
                            cx,
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .gap_1p5()
                            .items_center()
                            .when(self.ui_scale_pct != DEFAULT_UI_SCALE_PCT, |el| {
                                el.child(
                                    Button::new("settings-scale-reset")
                                        .xsmall()
                                        .ghost()
                                        .label(t!("settings_tab.appearance.scale_reset"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_ui_scale(DEFAULT_UI_SCALE_PCT, cx);
                                        })),
                                )
                            })
                            .child(
                                h_flex()
                                    .items_center()
                                    .rounded(theme.radius)
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(theme.background)
                                    .child(
                                        Button::new("settings-scale-dec")
                                            .small()
                                            .ghost()
                                            .icon(IconName::ChevronLeft)
                                            .tooltip(t!("settings_tab.appearance.scale_decrease"))
                                            .disabled(self.ui_scale_pct <= MIN_UI_SCALE_PCT)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.step_ui_scale(-(UI_SCALE_STEP_PCT as i32), cx);
                                            })),
                                    )
                                    .child(
                                        div().w(rems(4.0)).flex().justify_center().child(
                                            Label::new(format!("{}%", self.ui_scale_pct))
                                                .id("settings-scale-value")
                                                .text_sm()
                                                .font_medium()
                                                .font_family(theme.mono_font_family.clone()),
                                        ),
                                    )
                                    .child(
                                        Button::new("settings-scale-inc")
                                            .small()
                                            .ghost()
                                            .icon(IconName::ChevronRight)
                                            .tooltip(t!("settings_tab.appearance.scale_increase"))
                                            .disabled(self.ui_scale_pct >= MAX_UI_SCALE_PCT)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.step_ui_scale(UI_SCALE_STEP_PCT as i32, cx);
                                            })),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_storage_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let muted = crate::theme::secondary_text(cx);
        let data_root = self.engine.data().root().to_path_buf();
        let data_display = data_root.display().to_string();
        let job_busy = self.activity.read(cx).is_job_busy();
        let cache_text: SharedString = match self.cache_bytes {
            Some(bytes) => t!(
                "settings_tab.storage.cache_size",
                size = units::bytes(bytes)
            )
            .into_owned()
            .into(),
            None => t!("settings_tab.storage.scanning").into_owned().into(),
        };
        let limit_text: SharedString = format!("{}%", self.gpu_limit_pct).into();
        // The duty limit only throttles CUDA work; without an NVIDIA GPU it would do nothing.
        let has_cuda = matches!(
            self.engine.info.device.status,
            vopre_protocol::DeviceStatus::Cuda
        );

        self.card(t!("settings_tab.storage.title").into_owned().into(), cx)
            .child(
                v_flex()
                    .gap_2()
                    .child(crate::theme::with_hint(
                        Label::new(t!("settings_tab.storage.folder_label")).text_sm(),
                        "settings-storage-folder-hint",
                        t!("settings_tab.storage.folder_hint"),
                        cx,
                    ))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .px_2p5()
                                    .py_1p5()
                                    .rounded(theme.radius)
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(theme.background)
                                    .overflow_hidden()
                                    .child(
                                        crate::theme::full_text_on_hover(
                                            div(),
                                            "settings-data-path",
                                            data_display.clone(),
                                        )
                                        .child(
                                            Label::new(data_display)
                                                .text_xs()
                                                .font_family(theme.mono_font_family.clone()),
                                        ),
                                    ),
                            )
                            .child(
                                Button::new("settings-open-data")
                                    .small()
                                    .outline()
                                    .icon(IconName::FolderOpen)
                                    .label(t!("settings_tab.storage.open"))
                                    .on_click(move |_, _, _| {
                                        let _ = open::that_detached(&data_root);
                                    }),
                            )
                            .child(
                                Button::new("settings-change-data")
                                    .small()
                                    .outline()
                                    .label(t!("settings_tab.storage.change"))
                                    .disabled(job_busy)
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        cx.emit(SettingsEvent::ChangeDataFolder);
                                    })),
                            ),
                    ),
            )
            .child({
                let effective_output = self
                    .default_output_dir
                    .clone()
                    .unwrap_or_else(|| self.engine.data().songs());
                let output_display = effective_output.display().to_string();
                let open_output = effective_output.clone();
                let has_custom_output = self.default_output_dir.is_some();
                v_flex()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .gap_2()
                    .child(crate::theme::with_hint(
                        Label::new(t!("settings_tab.storage.default_output_label")).text_sm(),
                        "settings-storage-default-output-hint",
                        t!("settings_tab.storage.default_output_hint"),
                        cx,
                    ))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .px_2p5()
                                    .py_1p5()
                                    .rounded(theme.radius)
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(theme.background)
                                    .overflow_hidden()
                                    .child(
                                        crate::theme::full_text_on_hover(
                                            div(),
                                            "settings-output-path",
                                            output_display.clone(),
                                        )
                                        .child(
                                            Label::new(output_display)
                                                .text_xs()
                                                .font_family(theme.mono_font_family.clone()),
                                        ),
                                    ),
                            )
                            .child(
                                Button::new("settings-open-output")
                                    .small()
                                    .outline()
                                    .icon(IconName::FolderOpen)
                                    .label(t!("settings_tab.storage.open"))
                                    .on_click(move |_, _, _| {
                                        let _ = open::that_detached(&open_output);
                                    }),
                            )
                            .child(
                                Button::new("settings-change-output")
                                    .small()
                                    .outline()
                                    .label(t!("job.output_dir.set_default"))
                                    .disabled(job_busy)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.choose_default_output_dir(window, cx);
                                    })),
                            )
                            .when(has_custom_output, |el| {
                                el.child(
                                    Button::new("settings-reset-output")
                                        .small()
                                        .ghost()
                                        .label(t!("job.output_dir.reset_default"))
                                        .disabled(job_busy)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.default_output_dir = None;
                                            cx.emit(SettingsEvent::SetDefaultOutputDir(None));
                                            cx.notify();
                                        })),
                                )
                            }),
                    )
            })
            .child(
                h_flex()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .justify_between()
                    .gap_3()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(Label::new(t!("settings_tab.storage.cache_label")).text_sm())
                            .child(Label::new(cache_text).text_xs().text_color(muted)),
                    )
                    .child(
                        Button::new("settings-clear-cache")
                            .small()
                            .danger()
                            .outline()
                            .label(t!("settings_tab.cache.clear"))
                            .loading(self.clearing_cache)
                            .disabled(job_busy || self.cache_bytes.unwrap_or(0) == 0)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.confirm_clear_cache(window, cx);
                            })),
                    ),
            )
            .child(
                v_flex()
                    .gap_1p5()
                    .child(
                        v_flex()
                            .child(Label::new(t!("settings_tab.storage.auto_clean")).text_sm())
                            .child(
                                Label::new(t!("settings_tab.storage.auto_clean_hint"))
                                    .text_xs()
                                    .text_color(muted),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .children(CACHE_LIMIT_CHOICES_MB.into_iter().map(|mb| {
                                let selected = mb == self.cache_limit_mb;
                                let label: SharedString = if mb == 0 {
                                    t!("settings_tab.storage.auto_clean_off")
                                        .into_owned()
                                        .into()
                                } else {
                                    cache_prune::limit_label(mb).into()
                                };
                                Button::new(("settings-cache-limit", mb as usize))
                                    .small()
                                    .flex_1()
                                    .label(label)
                                    .selected(selected)
                                    .when(selected, |b| b.primary())
                                    .when(!selected, |b| b.outline())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_cache_limit(mb, cx)
                                    }))
                            })),
                    ),
            )
            .when(has_cuda, |el| {
                el.child(
                    h_flex()
                        .pt_2()
                        .border_t_1()
                        .border_color(theme.border)
                        .gap_3()
                        .child(
                            crate::theme::with_hint(
                                Label::new(t!("job.compute.limit")).text_sm(),
                                "settings-storage-gpu-hint",
                                t!("settings_tab.storage.gpu_hint"),
                                cx,
                            )
                            .flex_1()
                            .min_w_0(),
                        )
                        .child(div().w(rems(9.)).child(Slider::new(&self.gpu_limit)))
                        .child(
                            div().w(rems(2.75)).flex_none().child(
                                Label::new(limit_text)
                                    .text_xs()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.muted_foreground),
                            ),
                        ),
                )
            })
            .into_any_element()
    }

    fn render_modules_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let total_bytes: u64 = self.installed_modules.iter().map(|m| m.bytes).sum();
        let count = self.installed_modules.len();
        let header_right: SharedString = t!(
            "settings_tab.modules.summary",
            count = count,
            size = units::bytes(total_bytes)
        )
        .into_owned()
        .into();

        v_flex()
            .gap_3()
            .p_4()
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .bg(theme.group_box)
            .child(
                h_flex()
                    .justify_between()
                    .gap_3()
                    .child(
                        v_flex()
                            .child(
                                Label::new(t!("settings_tab.modules.title"))
                                    .text_sm()
                                    .font_semibold(),
                            )
                            .child(
                                Label::new(header_right)
                                    .text_xs()
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .when(!self.installed_modules.is_empty(), |el| {
                                el.child(
                                    Button::new("settings-manage-modules")
                                        .small()
                                        .primary()
                                        .label(t!("settings_tab.modules.manage", count = count))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_modules_modal(window, cx);
                                        })),
                                )
                            })
                            .child(
                                Button::new("settings-open-library")
                                    .small()
                                    .outline()
                                    .icon(IconName::HardDrive)
                                    .label(t!("settings_tab.modules.open_library"))
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        cx.emit(SettingsEvent::OpenModelsLibrary);
                                    })),
                            ),
                    ),
            )
            .when(self.installed_modules.is_empty(), |el| {
                el.child(
                    Label::new(t!("settings_tab.modules.empty"))
                        .text_xs()
                        .text_color(theme.muted_foreground),
                )
            })
            .into_any_element()
    }

    fn open_modules_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_delete_id = None;
        self.refresh_installed_modules();
        let view = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, window, cx| {
            let Some(entity) = view.upgrade() else {
                return dialog;
            };
            let this = entity.read(cx);
            let count = this.installed_modules.len();
            let total_bytes: u64 = this.installed_modules.iter().map(|m| m.bytes).sum();
            let busy = this.activity.read(cx).is_job_busy()
                || this.activity.read(cx).is_library_busy()
                || this.deleting_id.is_some();
            let title: SharedString = t!("settings_tab.modules.modal_title", count = count)
                .into_owned()
                .into();
            let subtitle: SharedString = t!(
                "settings_tab.modules.modal_subtitle",
                size = units::bytes(total_bytes)
            )
            .into_owned()
            .into();
            let theme = cx.theme();
            let muted = theme.muted_foreground;
            let border = theme.border;
            let bg = theme.background;
            let mono = theme.mono_font_family.clone();

            let header = h_flex()
                .w_full()
                .items_center()
                .gap_3()
                .px_4()
                .py_2()
                .border_y_1()
                .border_color(border)
                .bg(bg)
                .child(
                    div().flex_1().min_w_0().child(
                        Label::new(t!("settings_tab.modules.col_name"))
                            .text_sm()
                            .font_semibold()
                            .text_color(muted),
                    ),
                )
                .child(
                    h_flex().w(rems(7.5)).flex_none().justify_center().child(
                        Label::new(t!("settings_tab.modules.col_arch"))
                            .text_sm()
                            .font_semibold()
                            .text_color(muted),
                    ),
                )
                .child(
                    h_flex().w(rems(10.5)).flex_none().justify_center().child(
                        Label::new(t!("settings_tab.modules.col_stage"))
                            .text_sm()
                            .font_semibold()
                            .text_color(muted),
                    ),
                )
                .child(
                    h_flex().w(rems(6.5)).flex_none().justify_center().child(
                        Label::new(t!("settings_tab.modules.col_preset"))
                            .text_sm()
                            .font_semibold()
                            .text_color(muted),
                    ),
                )
                .child(
                    h_flex().w(rems(5.5)).flex_none().justify_end().child(
                        Label::new(t!("settings_tab.modules.col_size"))
                            .text_sm()
                            .font_semibold()
                            .text_color(muted),
                    ),
                )
                .child(div().w(rems(9.0)).flex_none());

            let rows = this
                .installed_modules
                .iter()
                .enumerate()
                .map(|(ix, item)| {
                    let id = item.id.clone();
                    let name = item.name.clone();
                    let arch = item.arch.clone();
                    let stage = item.stage.clone();
                    let preset = item.preset.clone();
                    let bytes = item.bytes;
                    let deleting = this.deleting_id.as_deref() == Some(id.as_str());
                    let pending_confirm = this.pending_delete_id.as_deref() == Some(id.as_str());
                    let entity_del = entity.clone();
                    let entity_req = entity.clone();
                    let entity_cancel = entity.clone();
                    let id_del = id.clone();
                    let id_req = id.clone();

                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_3()
                        .px_4()
                        .py_2p5()
                        .border_b_1()
                        .border_color(border)
                        .child(
                            div().flex_1().min_w_0().child(
                                Label::new(name)
                                    .id(("modal-mod-name", ix))
                                    .text_sm()
                                    .font_medium(),
                            ),
                        )
                        .child(
                            h_flex()
                                .w(rems(7.5))
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .child(Tag::secondary().small().outline().flex_none().child(arch)),
                        )
                        .child(
                            h_flex()
                                .w(rems(10.5))
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .child(Tag::secondary().small().outline().flex_none().child(stage)),
                        )
                        .child(
                            h_flex()
                                .w(rems(6.5))
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .child(match preset {
                                    Some(p) => Tag::secondary()
                                        .small()
                                        .outline()
                                        .flex_none()
                                        .child(p)
                                        .into_any_element(),
                                    None => Label::new("—")
                                        .text_sm()
                                        .text_color(muted)
                                        .into_any_element(),
                                }),
                        )
                        .child(
                            h_flex().w(rems(5.5)).flex_none().justify_end().child(
                                Label::new(units::bytes(bytes))
                                    .id(("modal-mod-size", ix))
                                    .text_sm()
                                    .font_family(mono.clone())
                                    .text_color(muted),
                            ),
                        )
                        .child(
                            h_flex()
                                .w(rems(9.0))
                                .flex_none()
                                .justify_end()
                                .gap_1p5()
                                .child(if pending_confirm {
                                    h_flex()
                                        .gap_1()
                                        .child(
                                            Button::new(("modal-mod-confirm", ix))
                                                .small()
                                                .danger()
                                                .label(t!("models.delete.confirm"))
                                                .disabled(busy)
                                                .on_click(move |_, _, cx| {
                                                    let id = id_del.clone();
                                                    entity_del.update(cx, |s, cx| {
                                                        s.delete_module(id, cx);
                                                    });
                                                }),
                                        )
                                        .child(
                                            Button::new(("modal-mod-cancel", ix))
                                                .small()
                                                .ghost()
                                                .label(t!("common.cancel"))
                                                .on_click(move |_, _, cx| {
                                                    entity_cancel.update(cx, |s, cx| {
                                                        s.pending_delete_id = None;
                                                        cx.notify();
                                                        cx.refresh_windows();
                                                    });
                                                }),
                                        )
                                        .into_any_element()
                                } else {
                                    Button::new(("modal-mod-del", ix))
                                        .small()
                                        .danger()
                                        .outline()
                                        .icon(IconName::Delete)
                                        .label(t!("settings_tab.modules.delete"))
                                        .loading(deleting)
                                        .disabled(busy)
                                        .on_click(move |_, _, cx| {
                                            let id = id_req.clone();
                                            entity_req.update(cx, |s, cx| {
                                                s.request_delete_module(id, cx);
                                            });
                                        })
                                        .into_any_element()
                                }),
                        )
                })
                .collect::<Vec<_>>();

            let list_body = if this.installed_modules.is_empty() {
                div()
                    .p_5()
                    .child(
                        Label::new(t!("settings_tab.modules.empty"))
                            .text_sm()
                            .text_color(muted),
                    )
                    .into_any_element()
            } else {
                div()
                    .id("settings-modules-modal-scroll")
                    .max_h(rems(34.))
                    .overflow_y_scrollbar()
                    .child(v_flex().w_full().children(rows))
                    .into_any_element()
            };

            dialog
                .title(title)
                .centered()
                .w(rems(68.).to_pixels(window.rem_size()))
                .child(
                    v_flex()
                        .gap_3()
                        .child(Label::new(subtitle).text_sm().text_color(muted))
                        .child(header)
                        .child(list_body),
                )
                .footer(
                    h_flex().w_full().justify_end().child(
                        Button::new("settings-modules-modal-close")
                            .outline()
                            .label(t!("settings_tab.modules.close"))
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                            }),
                    ),
                )
        });
    }

    fn render_about_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let muted = crate::theme::secondary_text(cx);
        let log_path = self.engine.log_path();
        let logs_dir = log_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.engine.data().logs());
        let job_busy = self.activity.read(cx).is_job_busy();
        let update_hint: SharedString = match (&self.update_error, self.installing_update) {
            (_, Some(pct)) => t!("settings_tab.about.installing", percent = pct)
                .into_owned()
                .into(),
            (Some(err), None) => err.clone(),
            (None, None) => match &self.update {
                Some(rel) => t!("app.update_available", version = &rel.version)
                    .into_owned()
                    .into(),
                None if self.update_checked_none => t!(
                    "settings_tab.about.up_to_date",
                    version = env!("CARGO_PKG_VERSION")
                )
                .into_owned()
                .into(),
                None => t!(
                    "settings_tab.about.current_version",
                    version = env!("CARGO_PKG_VERSION")
                )
                .into_owned()
                .into(),
            },
        };
        let can_install = self.update.as_ref().is_some_and(|u| u.installer.is_some())
            && self.update_error.is_none();

        self.card(t!("settings_tab.about.title").into_owned().into(), cx)
            .child(
                h_flex()
                    .justify_between()
                    .gap_3()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(Label::new(t!("settings_tab.about.update_label")).text_sm())
                            .child(Label::new(update_hint).text_xs().text_color(muted)),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .when(can_install, |el| {
                                el.child(
                                    Button::new("settings-install-update")
                                        .small()
                                        .primary()
                                        .icon(IconName::ArrowDown)
                                        .label(t!("settings_tab.about.install_update"))
                                        .loading(self.installing_update.is_some())
                                        .disabled(job_busy || self.installing_update.is_some())
                                        .tooltip(if job_busy {
                                            t!("settings_tab.about.install_busy")
                                        } else {
                                            t!("settings_tab.about.install_hint")
                                        })
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.install_update(cx)),
                                        ),
                                )
                            })
                            .when_some(self.update.clone().filter(|_| !can_install), |el, rel| {
                                el.child(
                                    Button::new("settings-download-update")
                                        .small()
                                        .primary()
                                        .icon(IconName::ArrowDown)
                                        .label(t!("settings_tab.about.download_update"))
                                        .on_click(move |_, _, _| {
                                            let _ = open::that(&rel.url);
                                        }),
                                )
                            })
                            .child(
                                Button::new("settings-check-update")
                                    .small()
                                    .outline()
                                    .icon(IconName::RefreshCw)
                                    .label(t!("settings_tab.about.check_update"))
                                    .loading(self.checking_update)
                                    .on_click(cx.listener(|this, _, _, cx| this.check_updates(cx))),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .justify_between()
                    .gap_3()
                    .child(
                        crate::theme::with_hint(
                            Label::new(t!("settings_tab.about.contact_label")).text_sm(),
                            "settings-about-contact-hint",
                            t!("settings_tab.about.contact_hint"),
                            cx,
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("settings-github-issues")
                                    .small()
                                    .outline()
                                    .label(t!("settings_tab.about.issues"))
                                    .on_click(|_, _, _| {
                                        let _ = open::that(GITHUB_ISSUES_URL);
                                    }),
                            )
                            .child(
                                Button::new("settings-open-logs")
                                    .small()
                                    .outline()
                                    .icon(IconName::FileText)
                                    .label(t!("settings_tab.about.open_logs"))
                                    .on_click(move |_, _, _| {
                                        let _ = open::that_detached(&logs_dir);
                                    }),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .justify_between()
                    .gap_3()
                    .child(
                        crate::theme::with_hint(
                            Label::new(t!("settings_tab.about.license_label")).text_sm(),
                            "settings-about-license-hint",
                            t!("settings_tab.about.license_hint"),
                            cx,
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("settings-repo-home")
                                    .small()
                                    .outline()
                                    .label(t!("settings_tab.about.homepage"))
                                    .on_click(|_, _, _| {
                                        let _ = open::that(GITHUB_REPO_URL);
                                    }),
                            )
                            .child(
                                Button::new("settings-license")
                                    .small()
                                    .outline()
                                    .label(t!("settings_tab.about.license_btn"))
                                    .on_click(|_, _, _| {
                                        let _ = open::that(LICENSE_URL);
                                    }),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("settings-tab-scroll")
            .size_full()
            .overflow_y_scrollbar()
            .child(
                v_flex().w_full().items_center().p_6().child(
                    v_flex()
                        .w_full()
                        .max_w(rems(58.))
                        .gap_4()
                        .child(self.render_appearance_card(cx))
                        .child(self.render_storage_card(cx))
                        .child(self.render_modules_card(cx))
                        .child(self.render_about_card(cx)),
                ),
            )
    }
}

fn describe_module(
    catalog: &ModelCatalog,
    id: &str,
) -> (SharedString, SharedString, Option<SharedString>) {
    let preset_tag = |mode: SepMode| -> SharedString {
        match mode {
            SepMode::Quality => t!("models.preset.quality"),
            SepMode::Balanced => t!("models.preset.balanced"),
            _ => t!("models.preset.fast"),
        }
        .into_owned()
        .into()
    };

    if let Some(sep) = catalog.separators.get(id) {
        let arch: SharedString = if sep.arch.trim().is_empty() {
            "AI".into()
        } else {
            sep.arch.clone().into()
        };
        let stage: SharedString = match sep.steps.first() {
            Some(SepStep::Vocals) => t!("job.models.role.vocals"),
            Some(SepStep::Karaoke) => t!("job.models.role.karaoke"),
            Some(SepStep::Dereverb) => t!("job.models.role.dereverb"),
            None => t!("models.step.other"),
        }
        .into_owned()
        .into();
        let preset = [SepMode::Quality, SepMode::Balanced, SepMode::Fast]
            .into_iter()
            .find(|m| {
                catalog
                    .sep_modes
                    .get(m.as_str())
                    .is_some_and(|ids| ids.iter().any(|x| x == id))
                    || catalog
                        .dereverb_tiers
                        .get(m.as_str())
                        .is_some_and(|tier| tier.values().any(|x| x == id))
            })
            .map(preset_tag);
        return (arch, stage, preset);
    }

    if id.starts_with("game:") {
        let preset = match id {
            "game:large" => Some(preset_tag(SepMode::Quality)),
            "game:medium" => Some(preset_tag(SepMode::Balanced)),
            "game:small" => Some(preset_tag(SepMode::Fast)),
            _ => None,
        };
        return (
            "ONNX".into(),
            t!("job.models.role.transcription").into_owned().into(),
            preset,
        );
    }

    match id {
        "audio-separator:lists" => (
            "Catalog".into(),
            t!("job.models.role.lists").into_owned().into(),
            None,
        ),
        "beat_this" => (
            "PyTorch".into(),
            t!("job.models.role.beat").into_owned().into(),
            None,
        ),
        "dettato" => (
            "PyTorch".into(),
            t!("job.models.role.harmony").into_owned().into(),
            None,
        ),
        "lyric:tifa" => (
            "PyTorch / ONNX".into(),
            t!("job.models.role.lyric_align").into_owned().into(),
            None,
        ),
        "lyric:pinyin_asr" | "lyric:romaji_asr" => (
            "ONNX".into(),
            t!("job.models.role.lyric_asr").into_owned().into(),
            None,
        ),
        "lyric:kashi_g2p" => (
            "ONNX".into(),
            t!("job.models.role.lyric_g2p").into_owned().into(),
            None,
        ),
        _ => (
            "AI".into(),
            t!("job.models.role.shared").into_owned().into(),
            None,
        ),
    }
}

/// What "clear cache" covers: the per-song caches (always in the data folder), leftovers of
/// interrupted jobs, and old-layout `.cache` folders still sitting in the default song folder
/// (the sidecar moves those into the song cache when it next touches the song).
struct CacheDirs {
    song_cache: PathBuf,
    tmp: PathBuf,
    legacy_songs: PathBuf,
}

fn cache_dirs(data: &vopre_env::DataDir) -> CacheDirs {
    CacheDirs {
        song_cache: data.song_cache(),
        tmp: data.tmp(),
        legacy_songs: data.songs(),
    }
}

fn legacy_song_caches(songs_dir: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(songs_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path().join(".cache"))
        .filter(|cache| cache.is_dir())
}

fn measure_cache_bytes(dirs: &CacheDirs) -> u64 {
    legacy_song_caches(&dirs.legacy_songs)
        .map(|cache| dir_size(&cache))
        .fold(
            dir_size(&dirs.song_cache).saturating_add(dir_size(&dirs.tmp)),
            u64::saturating_add,
        )
}

/// Empty a folder but keep it (the sidecar expects it to exist).
fn clear_dir(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = entry.path();
        if p.is_dir() {
            let _ = std::fs::remove_dir_all(p);
        } else {
            let _ = std::fs::remove_file(p);
        }
    }
}

fn remove_cache_dirs(dirs: &CacheDirs) {
    clear_dir(&dirs.tmp);
    clear_dir(&dirs.song_cache);
    for cache in legacy_song_caches(&dirs.legacy_songs) {
        let _ = std::fs::remove_dir_all(cache);
    }
}

#[cfg(test)]
mod tests {
    use super::{CacheDirs, measure_cache_bytes, remove_cache_dirs};

    #[test]
    fn cache_measure_and_cleanup_preserve_song_exports() {
        let root =
            std::env::temp_dir().join(format!("vopre-settings-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dirs = CacheDirs {
            song_cache: root.join("cache").join("songs"),
            tmp: root.join("tmp"),
            legacy_songs: root.join("songs"),
        };
        let song_cache = dirs.song_cache.join("demo");
        let legacy_cache = dirs.legacy_songs.join("old").join(".cache");
        std::fs::create_dir_all(&song_cache).unwrap();
        std::fs::create_dir_all(&legacy_cache).unwrap();
        std::fs::create_dir_all(&dirs.tmp).unwrap();

        let export_file = dirs.legacy_songs.join("old").join("01_Instrumental.wav");
        std::fs::write(&export_file, vec![1u8; 10]).unwrap();
        std::fs::write(song_cache.join("stem.flac"), vec![2u8; 25]).unwrap();
        std::fs::write(legacy_cache.join("meta.json"), vec![4u8; 5]).unwrap();
        std::fs::write(dirs.tmp.join("partial.bin"), vec![3u8; 15]).unwrap();

        assert_eq!(measure_cache_bytes(&dirs), 45);
        remove_cache_dirs(&dirs);
        assert_eq!(measure_cache_bytes(&dirs), 0);
        assert!(export_file.is_file());
        assert!(!song_cache.exists());
        assert!(!legacy_cache.exists());
        assert!(dirs.song_cache.is_dir() && dirs.tmp.is_dir());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn describe_module_maps_arch_stage_and_preset() {
        let catalog: vopre_protocol::ModelCatalog = serde_json::from_value(serde_json::json!({
            "sep_modes": {"quality": ["v.ckpt", "k.ckpt"]},
            "dereverb_tiers": {"quality": {"heavy": "d.ckpt"}},
            "game_sizes": {"large": ["game:large"]},
            "shared": ["dettato", "beat_this"],
            "models": {},
            "separators": {
                "v.ckpt": {"name": "V", "arch": "MDXC", "stems": ["vocals"], "sdr": {}, "steps": ["vocals"]},
                "d.ckpt": {"name": "D", "arch": "MDXC", "stems": [], "sdr": {}, "steps": ["dereverb"]}
            }
        }))
        .unwrap();

        let (arch, _, preset) = super::describe_module(&catalog, "v.ckpt");
        assert_eq!(arch.as_ref(), "MDXC");
        assert!(preset.is_some());

        let (game_arch, _, game_preset) = super::describe_module(&catalog, "game:large");
        assert_eq!(game_arch.as_ref(), "ONNX");
        assert!(game_preset.is_some());

        let (dett_arch, _, dett_preset) = super::describe_module(&catalog, "dettato");
        assert_eq!(dett_arch.as_ref(), "PyTorch");
        assert!(dett_preset.is_none());
    }
}
