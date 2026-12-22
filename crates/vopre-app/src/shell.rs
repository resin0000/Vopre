//! The app shell: owns the window's state machine (first run → setup → job), the title bar
//! (device, models, language, theme), app settings and the running engine's event stream.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, IndexPath, Sizable as _, Theme, ThemeMode,
    TitleBar,
    alert::Alert,
    button::{Button, ButtonVariants as _},
    h_flex,
    label::Label,
    select::{SelectEvent, SelectState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use vopre_protocol::{JobMode, Language, LanguageParams, Notification, SetLanguage};
use vopre_sidecar::Event;

use crate::Launch;
use crate::activity::Activity;
use crate::engine::Engine;
use crate::first_run::{FirstRunEvent, FirstRunView};
use crate::job::{JobEvent, JobView};
use crate::locale;
use crate::models::{ModelsEvent, ModelsView};
use crate::settings::{Settings, ThemeChoice};
use crate::settings_view::{SettingsEvent, SettingsView};
use crate::setup::{SetupEvent, SetupView};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum AppTab {
    #[default]
    Separate,
    Mmo,
    Settings,
}

impl AppTab {
    const ALL: [Self; 3] = [Self::Separate, Self::Mmo, Self::Settings];
}

enum Screen {
    /// Only while the shell is being built.
    Blank,
    FirstRun(Entity<FirstRunView>),
    Setup(Entity<SetupView>),
    Job(Entity<JobView>),
}

pub struct AppShell {
    launch: Launch,
    screen: Screen,
    language: Language,
    settings: Settings,
    /// `None` until the user picked a folder (first run).
    data_root: Option<PathBuf>,
    engine: Option<Arc<Engine>>,
    /// The engine process ended while the app was running.
    engine_stopped: bool,
    /// What the job screen and the model library are doing (one per running engine).
    activity: Option<Entity<Activity>>,
    /// The model library, kept while the engine runs so its download survives going back.
    models: Option<Entity<ModelsView>>,
    settings_view: Option<Entity<SettingsView>>,
    active_tab: AppTab,
    showing_models: bool,
    language_select: Entity<SelectState<Vec<SharedString>>>,
    update: Option<vopre_env::ReleaseUpdate>,
    _screen_subscription: Option<Subscription>,
    _engine_subscriptions: Vec<Subscription>,
    _subscriptions: Vec<Subscription>,
    _event_pump: Option<Task<()>>,
    _save: Option<Task<()>>,
    _update_task: Option<Task<()>>,
}

impl AppShell {
    pub fn new(launch: Launch, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let data_root = launch
            .data_dir
            .clone()
            .or_else(vopre_env::location::load_saved_data_dir);
        let settings = data_root.as_deref().map(Settings::load).unwrap_or_default();
        let language =
            locale::initial_language(settings.language(), locale::system_locale().as_deref());
        gpui_kit::component::set_locale(language.locale());
        apply_theme(settings.theme, language, settings.ui_scale_pct, window, cx);
        // The custom title bar shows no title; the taskbar and Alt+Tab still need one.
        window.set_window_title("Vopre");

        let names: Vec<SharedString> = Language::ALL
            .iter()
            .map(|l| SharedString::from(locale::native_name(*l)))
            .collect();
        let selected = Language::ALL.iter().position(|l| *l == language);
        let language_select = cx.new(|cx| {
            SelectState::new(
                names,
                selected.map(|ix| IndexPath::default().row(ix)),
                window,
                cx,
            )
        });
        let sub = cx.subscribe_in(
            &language_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if let SelectEvent::Confirm(Some(name)) = event
                    && let Some(lang) = Language::ALL
                        .into_iter()
                        .find(|l| locale::native_name(*l) == name.as_ref())
                {
                    this.set_language(lang, window, cx);
                }
            },
        );

        let mut this = Self {
            launch,
            screen: Screen::Blank,
            language,
            settings,
            data_root: None,
            engine: None,
            engine_stopped: false,
            activity: None,
            models: None,
            settings_view: None,
            active_tab: AppTab::Separate,
            showing_models: false,
            language_select,
            update: None,
            _screen_subscription: None,
            _engine_subscriptions: Vec::new(),
            _subscriptions: vec![sub],
            _event_pump: None,
            _save: None,
            _update_task: None,
        };
        this._update_task = Some(crate::work::run_with_progress(
            cx,
            |_: &mut dyn FnMut(())| vopre_env::check_latest_release(),
            |_, _, _| {},
            |this: &mut Self, result, cx| {
                this._update_task = None;
                if let Some(release) = result {
                    this.update = Some(release);
                    cx.notify();
                }
            },
        ));
        match data_root {
            Some(root) => {
                this.data_root = Some(root);
                this.show_setup(window, cx);
            }
            None => this.show_first_run(vopre_env::location::default_data_dir(), true, window, cx),
        }
        this
    }

    // -- screens ------------------------------------------------------------------------

    fn show_first_run(
        &mut self,
        initial: PathBuf,
        ask_language: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_engine();
        let language = self.language;
        let view = cx.new(|cx| FirstRunView::new(initial, language, ask_language, window, cx));
        self._screen_subscription = Some(cx.subscribe_in(
            &view,
            window,
            |this, _, event: &FirstRunEvent, window, cx| match event {
                FirstRunEvent::Language(lang) => this.set_language(*lang, window, cx),
                FirstRunEvent::Chosen(path) => this.use_data_folder(path.clone(), window, cx),
            },
        ));
        self.screen = Screen::FirstRun(view);
        cx.notify();
    }

    fn use_data_folder(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        // Keep what the user already chose in this session (language, theme) for a new folder.
        let mut settings = Settings::load(&root);
        if settings.language.is_none() {
            settings.language = Some(self.language.locale().to_string());
            settings.theme = self.settings.theme;
        }
        self.settings = settings;
        if let Some(lang) = self.settings.language() {
            self.apply_language(lang, window, cx);
        }
        apply_theme(
            self.settings.theme,
            self.language,
            self.settings.ui_scale_pct,
            window,
            cx,
        );
        if let Err(err) = self.settings.save(&root) {
            log::warn!("could not save settings: {err}");
        }
        self.data_root = Some(root);
        self.show_setup(window, cx);
    }

    fn show_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.data_root.clone() else {
            return;
        };
        self.stop_engine();
        let source = self.launch.source.clone();
        let language = self.language;
        let tier = self.settings.job.tier;
        let pending = self.settings.job.tier_pending;
        let view = cx.new(|cx| SetupView::new(root, source, language, tier, pending, window, cx));
        self._screen_subscription = Some(cx.subscribe_in(
            &view,
            window,
            |this, _, event: &SetupEvent, window, cx| match event {
                SetupEvent::Ready { engine, events } => {
                    this.show_job(engine.clone(), events.clone(), window, cx)
                }
                SetupEvent::TierChosen(tier) => {
                    this.settings.job.tier = *tier;
                    this.settings.job.tier_pending = false;
                    this.save_settings_later(cx);
                }
                SetupEvent::ChangeFolder => {
                    let current = this
                        .data_root
                        .clone()
                        .unwrap_or_else(vopre_env::location::default_data_dir);
                    this.show_first_run(current, false, window, cx)
                }
            },
        ));
        self.screen = Screen::Setup(view);
        cx.notify();
    }

    fn show_job(
        &mut self,
        engine: Arc<Engine>,
        events: flume::Receiver<Event>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.engine = Some(engine.clone());
        self.engine_stopped = false;
        self.start_event_pump(events, cx);
        let activity = cx.new(|_| Activity::default());
        self._engine_subscriptions = vec![cx.observe(&activity, |_, _, cx| cx.notify())];
        self.activity = Some(activity.clone());
        let options = self.settings.job.clone();
        let view = cx.new(|cx| {
            JobView::new(
                engine.clone(),
                options.clone(),
                self.settings.use_gpu,
                self.settings.gpu_limit_pct,
                activity.clone(),
                window,
                cx,
            )
        });
        let settings_view = cx.new(|cx| {
            crate::settings_view::SettingsView::new(
                crate::settings_view::SettingsInit {
                    engine,
                    activity,
                    language: self.language,
                    language_select: self.language_select.clone(),
                    theme: self.settings.theme,
                    sound: options.sound,
                    ui_scale_pct: self.settings.ui_scale_pct,
                    gpu_limit_pct: self.settings.gpu_limit_pct,
                    cache_limit_mb: self.settings.cache_limit_mb,
                    default_output_dir: options.output_dir.clone(),
                    update: self.update.clone(),
                },
                window,
                cx,
            )
        });
        self._engine_subscriptions.push(cx.subscribe_in(
            &settings_view,
            window,
            |this, _, event: &SettingsEvent, window, cx| match event {
                SettingsEvent::ToggleTheme => this.toggle_theme(window, cx),
                SettingsEvent::SetSound(sound) => {
                    this.settings.job.sound = *sound;
                    if let Screen::Job(job) = &this.screen {
                        job.update(cx, |job, cx| job.set_sound(*sound, cx));
                    }
                    this.save_settings_later(cx);
                }
                SettingsEvent::SetUiScale(pct) => {
                    this.settings.ui_scale_pct = *pct;
                    apply_ui_scale(*pct, window, cx);
                    this.save_settings_later(cx);
                    cx.refresh_windows();
                }
                SettingsEvent::SetGpuLimit(pct) => {
                    this.settings.gpu_limit_pct = *pct;
                    if let Screen::Job(job) = &this.screen {
                        job.update(cx, |job, cx| job.sync_gpu_limit_slider(*pct, window, cx));
                    }
                    this.save_settings_later(cx);
                }
                SettingsEvent::SetCacheLimit(mb) => {
                    this.settings.cache_limit_mb = *mb;
                    this.save_settings_later(cx);
                }
                SettingsEvent::SetDefaultOutputDir(dir) => {
                    this.settings.job.output_dir = dir.clone();
                    if let Screen::Job(job) = &this.screen {
                        job.update(cx, |job, cx| job.set_default_output_dir(dir.clone(), cx));
                    }
                    this.save_settings_later(cx);
                }
                SettingsEvent::OpenModelsLibrary => this.open_models(None, window, cx),
                SettingsEvent::ChangeDataFolder => {
                    let current = this
                        .data_root
                        .clone()
                        .unwrap_or_else(vopre_env::location::default_data_dir);
                    this.show_first_run(current, false, window, cx);
                }
                SettingsEvent::CacheCleared => {
                    if let Screen::Job(job) = &this.screen {
                        job.update(cx, |job, cx| job.load_songs(window, cx));
                    }
                }
            },
        ));
        self._screen_subscription = Some(cx.subscribe_in(
            &view,
            window,
            |this, _, event: &JobEvent, window, cx| match event {
                JobEvent::OptionsChanged(options) => {
                    this.settings.job = (**options).clone();
                    this.sync_settings_view(window, cx);
                    this.save_settings_later(cx);
                }
                JobEvent::ComputeChanged {
                    use_gpu,
                    gpu_limit_pct,
                } => {
                    this.settings.use_gpu = *use_gpu;
                    this.settings.gpu_limit_pct = *gpu_limit_pct;
                    this.sync_settings_view(window, cx);
                    this.save_settings_later(cx);
                }
                JobEvent::SongDeleted => {
                    if let Some(settings) = &this.settings_view {
                        settings.update(cx, |settings, cx| settings.scan_cache_size(cx));
                    }
                }
            },
        ));
        self.settings_view = Some(settings_view);
        self.active_tab = AppTab::Separate;
        self.screen = Screen::Job(view);
        cx.notify();
    }

    /// Show the model library (created on first use), optionally filtered to a step.
    fn open_models(
        &mut self,
        step: Option<vopre_protocol::SepStep>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(engine), Some(activity)) = (self.engine.clone(), self.activity.clone()) else {
            return;
        };
        if !matches!(self.screen, Screen::Job(_)) {
            return;
        }
        let models = match &self.models {
            Some(models) => models.clone(),
            None => {
                let models = cx.new(|cx| ModelsView::new(engine, activity, window, cx));
                self._engine_subscriptions.push(cx.subscribe_in(
                    &models,
                    window,
                    |this, _, event: &ModelsEvent, window, cx| match event {
                        ModelsEvent::Back => this.close_models(window, cx),
                    },
                ));
                self.models = Some(models.clone());
                models
            }
        };
        models.update(cx, |m, cx| m.show(step, window, cx));
        self.showing_models = true;
        cx.notify();
    }

    fn close_models(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(models) = &self.models {
            models.update(cx, |m, _| m.hide());
        }
        self.showing_models = false;
        if let Screen::Job(job) = &self.screen {
            job.update(cx, |job, cx| job.focus(window, cx));
        }
        cx.notify();
    }

    fn stop_engine(&mut self) {
        // Dropping the library cancels its download and size lookups.
        self.models = None;
        self.settings_view = None;
        self.showing_models = false;
        self.activity = None;
        self._engine_subscriptions.clear();
        self._event_pump = None;
        if let Some(engine) = self.engine.take() {
            engine.sidecar.kill();
        }
    }

    // -- engine events ------------------------------------------------------------------

    fn start_event_pump(&mut self, events: flume::Receiver<Event>, cx: &mut Context<Self>) {
        self._event_pump = Some(cx.spawn(async move |this, cx| {
            while let Ok(first) = events.recv_async().await {
                let mut batch = vec![first];
                batch.extend(events.try_iter());
                if this
                    .update(cx, |this, cx| this.on_engine_events(batch, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    fn on_engine_events(&mut self, batch: Vec<Event>, cx: &mut Context<Self>) {
        for event in batch {
            match event {
                Event::Notification(Notification::JobProgress(progress)) => {
                    if let Screen::Job(job) = &self.screen {
                        job.update(cx, |job, cx| job.on_progress(progress, cx));
                    }
                }
                Event::Exited { code } => {
                    log::warn!("sidecar exited (code {code:?})");
                    self.engine_stopped = true;
                    if let Screen::Job(job) = &self.screen {
                        job.update(cx, |job, cx| job.on_engine_exited(cx));
                    }
                    cx.notify();
                }
                Event::Notification(Notification::Other { .. }) | Event::Log(_) => {}
            }
        }
    }

    // -- language and theme -------------------------------------------------------------

    fn apply_language(&mut self, language: Language, window: &mut Window, cx: &mut Context<Self>) {
        self.language = language;
        locale::apply(language, cx);
        if let Some(ix) = Language::ALL.iter().position(|l| *l == language) {
            self.language_select.update(cx, |select, cx| {
                select.set_selected_index(Some(IndexPath::default().row(ix)), window, cx)
            });
        }
        if let Some(engine) = &self.engine {
            // The reply carries nothing; text the sidecar writes from now on uses the new language.
            let _ = engine
                .sidecar
                .request::<SetLanguage>(&LanguageParams { language });
        }
        if let Screen::Setup(setup) = &self.screen {
            setup.update(cx, |setup, _| setup.set_language(language));
        }
        if let Screen::Job(job) = &self.screen {
            job.update(cx, |job, cx| job.refresh_language(window, cx));
        }
        if let Some(models) = &self.models {
            models.update(cx, |models, cx| models.refresh_language(window, cx));
        }
        self.sync_settings_view(window, cx);
    }

    fn sync_settings_view(&self, window: &mut Window, cx: &mut App) {
        let Some(sv) = &self.settings_view else {
            return;
        };
        sv.update(cx, |sv, cx| {
            sv.sync_state(
                crate::settings_view::SettingsSync {
                    language: self.language,
                    theme: self.settings.theme,
                    sound: self.settings.job.sound,
                    ui_scale_pct: self.settings.ui_scale_pct,
                    gpu_limit_pct: self.settings.gpu_limit_pct,
                    default_output_dir: self.settings.job.output_dir.clone(),
                    update: self.update.clone(),
                },
                window,
                cx,
            );
        });
    }

    fn set_language(&mut self, language: Language, window: &mut Window, cx: &mut Context<Self>) {
        if language == self.language {
            return;
        }
        self.apply_language(language, window, cx);
        self.settings.language = Some(language.locale().to_string());
        self.save_settings_later(cx);
        cx.notify();
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.theme = match self.settings.theme {
            ThemeChoice::Light => ThemeChoice::Dark,
            ThemeChoice::Dark => ThemeChoice::Light,
        };
        apply_theme(
            self.settings.theme,
            self.language,
            self.settings.ui_scale_pct,
            window,
            cx,
        );
        self.sync_settings_view(window, cx);
        self.save_settings_later(cx);
        cx.refresh_windows();
    }

    /// Settings change in bursts (sliders); write once things settle.
    fn save_settings_later(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.data_root.clone() else {
            return;
        };
        self._save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let _ = this.update(cx, |this, _| {
                if let Err(err) = this.settings.save(&root) {
                    log::warn!("could not save settings: {err}");
                }
            });
        }));
    }

    // -- rendering ----------------------------------------------------------------------

    /// The window's title bar (no OS one): clean app logo + title on the left, then the app's
    /// own controls, then window buttons. Empty space drags the window.
    fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = self.settings.theme == ThemeChoice::Dark;
        TitleBar::new()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        gpui_kit::gpui::img(std::sync::Arc::new(
                            gpui_kit::gpui::Image::from_bytes(
                                gpui_kit::gpui::ImageFormat::Png,
                                include_bytes!("../../../assets/icon-36.png").to_vec(),
                            ),
                        ))
                        .w(px(18.0))
                        .h(px(18.0)),
                    )
                    .child(Label::new("Vopre").text_sm().font_semibold()),
            )
            .child(
                // `occlude`: the whole bar is a drag (caption) area, and on Windows the
                // hit test answers "caption" wherever that area is under the mouse, which
                // swallows clicks. Blocking it here makes these controls client area.
                h_flex()
                    .id("title-bar-controls")
                    .occlude()
                    .gap_1()
                    .mr_2()
                    .flex_none()
                    .when_some(self.update.clone(), |el, update| {
                        el.child(
                            Button::new("app-update")
                                .info()
                                .xsmall()
                                .icon(IconName::ArrowDown)
                                .label(t!("app.update_available", version = &update.version))
                                .tooltip(t!("app.update_tooltip"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    // The Settings tab has the one-click update; before the
                                    // job screen exists, open the release page instead.
                                    if matches!(this.screen, Screen::Job(_)) {
                                        this.showing_models = false;
                                        this.select_tab(AppTab::Settings, cx);
                                    } else {
                                        let _ = open::that(&update.url);
                                    }
                                })),
                        )
                    })
                    .when(
                        matches!(self.screen, Screen::Job(_)) && !self.showing_models,
                        |el| {
                            let busy = self
                                .activity
                                .as_ref()
                                .is_some_and(|a| a.read(cx).is_library_busy());
                            el.child(
                                Button::new("open-models")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::HardDrive)
                                    .label(t!("models.open"))
                                    .loading(busy)
                                    .when(busy, |b| b.tooltip(t!("models.open_busy")))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_models(None, window, cx)
                                    })),
                            )
                        },
                    )
                    .child(
                        Button::new("toggle-theme")
                            .ghost()
                            .xsmall()
                            .icon(if dark { IconName::Sun } else { IconName::Moon })
                            .tooltip(if dark {
                                t!("app.light_mode")
                            } else {
                                t!("app.dark_mode")
                            })
                            .on_click(
                                cx.listener(|this, _, window, cx| this.toggle_theme(window, cx)),
                            ),
                    ),
            )
    }

    fn is_job_busy(&self, cx: &App) -> bool {
        matches!(&self.screen, Screen::Job(job) if job.read(cx).is_busy())
    }

    fn select_tab(&mut self, tab: AppTab, cx: &mut Context<Self>) {
        let busy = self.is_job_busy(cx);
        if busy && matches!(tab, AppTab::Separate | AppTab::Mmo) {
            let active_mode = match &self.screen {
                Screen::Job(job) => job.read(cx).mode(),
                _ => JobMode::Separate,
            };
            let target_mode = if tab == AppTab::Mmo {
                JobMode::Mmo
            } else {
                JobMode::Separate
            };
            if target_mode != active_mode {
                return;
            }
        }
        self.active_tab = tab;
        match tab {
            AppTab::Separate => {
                if let Screen::Job(job) = &self.screen {
                    job.update(cx, |job, cx| job.set_mode(JobMode::Separate, cx));
                }
            }
            AppTab::Mmo => {
                if let Screen::Job(job) = &self.screen {
                    job.update(cx, |job, cx| job.set_mode(JobMode::Mmo, cx));
                }
            }
            AppTab::Settings => {
                if let Some(sv) = &self.settings_view {
                    sv.update(cx, |sv, cx| sv.scan_cache_size(cx));
                }
            }
        }
        cx.notify();
    }

    fn render_tabs_and_intro(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let busy = self.is_job_busy(cx);
        let running_mode = match &self.screen {
            Screen::Job(job) if busy => Some(job.read(cx).mode()),
            _ => None,
        };
        let intro = match self.active_tab {
            AppTab::Separate => t!("tabs.intro.separate"),
            AppTab::Mmo => t!("tabs.intro.mmo"),
            AppTab::Settings => t!("tabs.intro.settings"),
        };
        v_flex()
            .flex_none()
            .child(
                h_flex()
                    .px_4()
                    .py_1p5()
                    .gap_1p5()
                    .bg(theme.tab_bar)
                    .border_b_1()
                    .border_color(theme.border)
                    .children(AppTab::ALL.into_iter().map(|tab| {
                        let active = tab == self.active_tab;
                        let blocked = matches!(
                            (running_mode, tab),
                            (Some(JobMode::Separate), AppTab::Mmo)
                                | (Some(JobMode::Mmo), AppTab::Separate)
                        );
                        let (id, label) = match tab {
                            AppTab::Separate => ("app-tab-sep", t!("tabs.separate")),
                            AppTab::Mmo => ("app-tab-mmo", t!("tabs.mmo")),
                            AppTab::Settings => ("app-tab-settings", t!("tabs.settings")),
                        };
                        Button::new(id)
                            .px_4()
                            .label(label)
                            .disabled(blocked)
                            .when(active, |b| b.primary())
                            .when(!active, |b| b.ghost())
                            .on_click(cx.listener(move |this, _, _, cx| this.select_tab(tab, cx)))
                    })),
            )
            .child(
                h_flex()
                    .px_4()
                    .py_1()
                    .bg(theme.group_box)
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        Label::new(intro)
                            .text_xs()
                            .text_color(crate::theme::secondary_text(cx)),
                    ),
            )
    }

    fn render_engine_stopped(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .flex_none()
            .px_4()
            .py_2()
            .gap_3()
            .child(div().flex_1().min_w_0().child(
                Alert::warning("engine-stopped", t!("app.engine_stopped").into_owned()).banner(),
            ))
            .child(
                Button::new("restart-engine")
                    .primary()
                    .small()
                    .icon(IconName::RefreshCw)
                    .label(t!("app.restart_engine"))
                    .on_click(cx.listener(|this, _, window, cx| this.show_setup(window, cx))),
            )
    }
}

fn apply_theme(
    choice: ThemeChoice,
    language: Language,
    ui_scale_pct: u32,
    window: &mut Window,
    cx: &mut App,
) {
    Theme::change(theme_mode(choice), Some(window), cx);
    locale::apply_font(language, cx);
    apply_ui_scale(ui_scale_pct, window, cx);
}

fn apply_ui_scale(ui_scale_pct: u32, window: &mut Window, cx: &mut App) {
    let scale = ui_scale_pct.clamp(
        crate::settings::MIN_UI_SCALE_PCT,
        crate::settings::MAX_UI_SCALE_PCT,
    ) as f32
        / 100.0;
    // 15 px at 100%: a little tighter than the usual 16 px, so the separation tab fits a
    // 1280×900 window without scrolling when its sections are collapsed.
    let rem = px(15.0 * scale);
    let theme = Theme::global_mut(cx);
    theme.font_size = rem;
    theme.mono_font_size = px(12.0 * scale);
    window.set_rem_size(rem);
}

fn theme_mode(choice: ThemeChoice) -> ThemeMode {
    match choice {
        ThemeChoice::Light => ThemeMode::Light,
        ThemeChoice::Dark => ThemeMode::Dark,
    }
}

impl Render for AppShell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let show_tabs = matches!(self.screen, Screen::Job(_)) && !self.showing_models;
        let body = match &self.screen {
            Screen::Blank => div().into_any_element(),
            Screen::FirstRun(view) => view.clone().into_any_element(),
            Screen::Setup(view) => view.clone().into_any_element(),
            Screen::Job(view) => match (&self.models, self.showing_models) {
                (Some(models), true) => models.clone().into_any_element(),
                _ if self.active_tab == AppTab::Settings => self
                    .settings_view
                    .as_ref()
                    .map(|sv| sv.clone().into_any_element())
                    .unwrap_or_else(|| view.clone().into_any_element()),
                _ => view.clone().into_any_element(),
            },
        };
        let stopped = self.engine_stopped && matches!(self.screen, Screen::Job(_));
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.render_title_bar(cx))
            .when(show_tabs, |el| el.child(self.render_tabs_and_intro(cx)))
            .when(stopped, |el| el.child(self.render_engine_stopped(cx)))
            .child(div().flex_1().min_h_0().child(body))
    }
}
