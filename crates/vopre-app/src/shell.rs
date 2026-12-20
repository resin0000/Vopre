//! The app shell: owns the window's state machine (first run → setup → job), the title bar
//! (device, models, language, theme), app settings and the running engine's event stream.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme as _, IconName, IndexPath, Sizable as _, Theme, ThemeMode, TitleBar,
    alert::Alert,
    button::{Button, ButtonVariants as _},
    h_flex,
    label::Label,
    select::{Select, SelectEvent, SelectState},
    tag::Tag,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use vopre_protocol::{DeviceStatus, Language, LanguageParams, Notification, SetLanguage};
use vopre_sidecar::Event;

use crate::Launch;
use crate::activity::Activity;
use crate::engine::{self, Engine};
use crate::first_run::{FirstRunEvent, FirstRunView};
use crate::job::{JobEvent, JobView};
use crate::locale;
use crate::models::{ModelsEvent, ModelsView};
use crate::settings::{Settings, ThemeChoice};
use crate::setup::{SetupEvent, SetupView};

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
        apply_theme(settings.theme, language, window, cx);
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
            None => this.show_first_run(vopre_env::location::default_data_dir(), window, cx),
        }
        this
    }

    // -- screens ------------------------------------------------------------------------

    fn show_first_run(&mut self, initial: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_engine();
        let view = cx.new(|cx| FirstRunView::new(initial, window, cx));
        self._screen_subscription = Some(cx.subscribe_in(
            &view,
            window,
            |this, _, event: &FirstRunEvent, window, cx| match event {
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
        apply_theme(self.settings.theme, self.language, window, cx);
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
        let view = cx.new(|cx| SetupView::new(root, source, language, tier, window, cx));
        self._screen_subscription = Some(cx.subscribe_in(
            &view,
            window,
            |this, _, event: &SetupEvent, window, cx| match event {
                SetupEvent::Ready { engine, events } => {
                    this.show_job(engine.clone(), events.clone(), window, cx)
                }
                SetupEvent::TierChosen(tier) => {
                    this.settings.job.tier = *tier;
                    this.save_settings_later(cx);
                }
                SetupEvent::ChangeFolder => {
                    let current = this
                        .data_root
                        .clone()
                        .unwrap_or_else(vopre_env::location::default_data_dir);
                    this.show_first_run(current, window, cx)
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
        let view = cx.new(|cx| JobView::new(engine, options, activity, window, cx));
        self._screen_subscription = Some(cx.subscribe_in(
            &view,
            window,
            |this, _, event: &JobEvent, _, cx| match event {
                JobEvent::OptionsChanged(options) => {
                    this.settings.job = options.clone();
                    this.save_settings_later(cx);
                }
            },
        ));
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
        apply_theme(self.settings.theme, self.language, window, cx);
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

    /// The window's title bar (no OS one): app name and device on the left, then the app's
    /// own controls, then the window buttons `TitleBar` draws. Empty space drags the window.
    fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = self.settings.theme == ThemeChoice::Dark;
        let device = self.engine.as_ref().map(|engine| {
            let text = engine::device_text(&engine.info.device);
            match engine.info.device.status {
                DeviceStatus::Cuda => Tag::success().xsmall().child(text),
                DeviceStatus::NoGpu => Tag::warning().xsmall().child(text),
                _ => Tag::secondary().xsmall().child(text),
            }
        });
        TitleBar::new()
            .child(
                h_flex()
                    .gap_3()
                    .min_w_0()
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
                    .children(device),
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
                                .on_click(move |_, _, _| {
                                    let _ = open::that(&update.url);
                                }),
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
                        div().w(rems(8.5)).child(
                            Select::new(&self.language_select)
                                .xsmall()
                                .icon(IconName::Globe)
                                .accessibility_label(t!("app.language").into_owned()),
                        ),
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

fn apply_theme(choice: ThemeChoice, language: Language, window: &mut Window, cx: &mut App) {
    Theme::change(theme_mode(choice), Some(window), cx);
    locale::apply_font(language, cx);
}

fn theme_mode(choice: ThemeChoice) -> ThemeMode {
    match choice {
        ThemeChoice::Light => ThemeMode::Light,
        ThemeChoice::Dark => ThemeMode::Dark,
    }
}

impl Render for AppShell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.screen {
            Screen::Blank => div().into_any_element(),
            Screen::FirstRun(view) => view.clone().into_any_element(),
            Screen::Setup(view) => view.clone().into_any_element(),
            Screen::Job(view) => match (&self.models, self.showing_models) {
                (Some(models), true) => models.clone().into_any_element(),
                _ => view.clone().into_any_element(),
            },
        };
        let stopped = self.engine_stopped && matches!(self.screen, Screen::Job(_));
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.render_title_bar(cx))
            .when(stopped, |el| el.child(self.render_engine_stopped(cx)))
            .child(div().flex_1().min_h_0().child(body))
    }
}
