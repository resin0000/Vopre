//! The app shell: owns the window's state machine (first run → setup → the pages), the app settings,
//! the language and theme, and the running engine with its event stream. The screens get what
//! they need when they are made and ask for everything else with events, which end up here.

mod close_guard;
mod keys;
mod page;
mod pages;
mod sidebar;
mod update;
mod view;

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use nsh_core::desktop::QuitMode;
use nsh_core::element::desktop::{
    MenuItem, WindowRef, current_window, on_app_quit, on_quit_request, on_reopen,
    set_application_menu, set_quit_mode, window,
};
use nsh_core::element::{create_root, dark};
use nsh_core::platform::Appearance;
use nsh_core::prelude::*;
use vopre_core::config::Config;
use vopre_core::engine::Engine;
use vopre_core::settings::{MAX_UI_SCALE_PCT, MIN_UI_SCALE_PCT, Settings, ThemeChoice};
use vopre_core::update::UpdateState;
use vopre_protocol::{Language, LanguageParams, Notification, SetLanguage};
use vopre_sidecar::Event;

use self::page::Page;
use self::pages::Pages;
use crate::Launch;
use crate::activity::Activity;
use crate::bar::BarEvent;
use crate::first_run::{FirstRun, FirstRunEvent, FirstRunProps};
use crate::i18n;
use crate::job::{JobEvent, JobProps};
use crate::services::watched::Watched;
use crate::services::work;
use crate::settings_view::{SettingsEvent, SettingsProps};
use crate::setup::{Setup, SetupEvent, SetupProps};
use crate::songs::SongsEvent;
use crate::ui::{ToastKind, toast};
use crate::{t, ui, window as app_window};

#[derive(Clone, Copy)]
enum Screen {
    /// Only while the shell is being built.
    Blank,
    FirstRun(FirstRun),
    Setup(Setup),
    /// In a `Stored` because it is large to pass around.
    Job(Stored<Pages>),
}

#[derive(Clone, Copy)]
struct Shell {
    /// The app's owner. Everything here runs under it, so nothing it makes dies with the button
    /// that started it.
    root: Owner,
    screen: Signal<Screen>,
    /// The owner of the current screen and all it started.
    screen_scope: Stored<Option<Owner>>,
    /// Counts screens: an event of a screen that was replaced meanwhile is dropped.
    turn: Stored<u64>,
    settings: Signal<Settings>,
    /// Has no data folder until the user picked one (first run).
    config: Stored<Config>,
    engine: Stored<Option<Arc<Engine>>>,
    /// The engine process ended while the app was running.
    engine_stopped: Signal<bool>,
    /// Counts while the engine runs.
    page: Signal<Page>,
    /// The update of the app. It changes many times a second while one is installed, so make a
    /// memo of what a `dynamic` needs of it.
    update: Watched<UpdateState>,
    /// Why installing the update failed, in the language it failed in.
    update_error: Signal<String>,
    /// This Vopre is closing, and the new version starts then.
    restarting: Stored<bool>,
    save: work::Debounce,
    /// The settings wait for `save`.
    unsaved: Stored<bool>,
    /// The user knows that saving doesn't work.
    save_failed: Stored<bool>,
    window: Stored<Option<WindowRef>>,
    /// The last question about closing the app; it may have been answered since.
    closing: Stored<Option<ui::QuestionId>>,
}

#[component]
pub fn App() -> impl IntoElement {
    set_quit_mode(QuitMode::LastWindowClosed);
    let shell = Shell::new();
    // The menu and the quit key of macOS and Linux.
    on_quit_request(move || shell.request_quit());
    // Vopre was started again. On macOS the Dock takes care of the window.
    if cfg!(not(target_os = "macos")) {
        on_reopen(move || {
            if let Some(window) = shell.window.get() {
                window.focus();
            }
        });
    }
    // macOS has Cmd+Q in the menu it makes, and Linux handles Ctrl+Q. Windows has neither; the
    // menu isn't shown (we draw our own title bar), only its shortcut counts.
    if cfg!(target_os = "windows") {
        set_application_menu(Some(vec![MenuItem::submenu(
            "Vopre",
            [MenuItem::new("Quit")
                .shortcut("ctrl+q")
                .on_select(move || shell.request_quit())],
        )]));
    }
    window()
        .id("main")
        .title("Vopre".to_owned())
        .default_size(app_window::initial_size())
        .attributes(app_window::attributes())
        .on_close_press(move |_| shell.request_quit())
        .content(move || {
            // Only in here: outside, it is nsh's hidden host window.
            shell.window.replace(Some(current_window()));
            shell.view()
        })
}

impl Shell {
    fn new() -> Self {
        let launch = Launch::get();
        let settings = launch.settings.clone();
        i18n::apply(i18n::initial_language(
            settings.language(),
            i18n::system_locale().as_deref(),
        ));
        apply_theme(&settings);
        let shell = Self {
            root: Owner::current(),
            screen: signal_with(Screen::Blank, SignalEquals::Never),
            screen_scope: stored(None),
            turn: stored(0),
            settings: signal(settings),
            config: stored(launch.config.clone()),
            engine: stored(None),
            engine_stopped: signal(false),
            page: signal(Page::Stems),
            update: Watched::new(UpdateState::default()),
            update_error: signal(String::new()),
            restarting: stored(false),
            // Settings change in bursts (sliders); write once things settle.
            save: work::Debounce::new(Duration::from_millis(400)),
            unsaved: stored(launch.config.is_taken_over()),
            save_failed: stored(false),
            window: stored(None),
            closing: stored(None),
        };
        on_app_quit(move || {
            shell.save_now();
            let screen = shell.screen.get_untracked();
            async move {
                if let Screen::Setup(setup) = screen {
                    setup.stop_installer().await;
                }
            }
        });
        // Not right now: a message that it failed can't be made while the app is.
        shell.save.run(move || shell.save_now());
        vopre_env::cleanup_after_update();
        shell.check_updates_at_start();
        #[cfg(feature = "demo")]
        if shell.start_demo(launch) {
            return shell;
        }
        if launch.config.data_dir().is_some() {
            shell.show_setup();
        } else {
            shell.show_first_run(vopre_env::location::default_data_dir(), true);
        }
        shell
    }

    /// `--demo`: the pages with a pretend engine, no setup and no network. `--gallery`: no
    /// screen at all.
    #[cfg(feature = "demo")]
    fn start_demo(self, launch: &'static Launch) -> bool {
        let (true, Some(root)) = (launch.demo.engine, launch.config.data_dir()) else {
            return launch.demo.gallery;
        };
        let language = untracked(i18n::language);
        work::run(
            self.root,
            move || crate::demo::start_engine(root, language),
            move |(engine, events)| self.show_job(Arc::new(engine), events),
        );
        true
    }

    // -- screens ------------------------------------------------------------------------

    /// Make the next screen in a scope of its own and show it. `make` gets a function for the
    /// screen's events; it runs `on_event` under the shell's owner while the screen is current.
    fn show<E: 'static>(
        self,
        make: impl FnOnce(Box<dyn Fn(E)>) -> Screen,
        on_event: impl Fn(Self, E) + 'static,
    ) {
        self.root.run(|| {
            let turn = self.turn.with(|turn| {
                *turn += 1;
                *turn
            });
            let emit = self.emitter(turn, on_event);
            let (scope, screen) = create_root(|| make(emit));
            let old = self.screen_scope.replace(Some(scope));
            self.screen.set(screen);
            if let Some(old) = old {
                // Later: the event being handled comes from the old screen, whose view is still
                // there until this update is done.
                set_timeout(Duration::ZERO, move || old.dispose());
            }
        });
    }

    fn emitter<E: 'static>(
        self,
        turn: u64,
        on_event: impl Fn(Self, E) + 'static,
    ) -> Box<dyn Fn(E)> {
        Box::new(move |event| {
            if self.turn.get() == turn {
                self.root.run(|| on_event(self, event));
            }
        })
    }

    fn show_first_run(self, initial: PathBuf, ask_language: bool) {
        self.stop_engine();
        self.show(
            |emit| {
                Screen::FirstRun(FirstRun::new(
                    FirstRunProps {
                        initial,
                        ask_language,
                        choose: Box::new(move |root| self.choose_data_folder(root)),
                    },
                    emit,
                ))
            },
            |shell, event| match event {
                FirstRunEvent::Language(language) => shell.set_language(language),
                FirstRunEvent::Chosen => shell.show_setup(),
            },
        );
    }

    /// Only the folder: the settings stay, they are the user's.
    fn choose_data_folder(self, root: PathBuf) -> io::Result<()> {
        let mut config = self.config.get();
        let mut settings = self.settings.get_untracked();
        if config.data_dir().is_none() && settings.language.is_none() {
            // The one the user saw and went on with.
            settings.language = Some(untracked(i18n::language).locale().to_string());
        }
        config.choose_data_dir(root, &mut settings);
        write_config(&mut config, &settings)?;
        self.unsaved.replace(false);
        self.config.replace(config);
        // An older version may have left settings in the folder.
        if let Some(language) = settings.language() {
            i18n::apply(language);
        }
        apply_theme(&settings);
        self.settings.set(settings);
        Ok(())
    }

    fn data_root(self) -> Option<PathBuf> {
        self.config
            .with(|config| config.data_dir().map(PathBuf::from))
    }

    fn show_setup(self) {
        let Some(data_root) = self.data_root() else {
            return;
        };
        self.stop_engine();
        let (tier, tier_pending) = self
            .settings
            .with_untracked(|s| (s.job.tier, s.job.tier_pending));
        self.show(
            |emit| {
                Screen::Setup(Setup::new(
                    SetupProps {
                        data_root,
                        source: Launch::get().source.clone(),
                        tier,
                        tier_pending,
                    },
                    emit,
                ))
            },
            |shell, event| match event {
                SetupEvent::Ready { engine, events } => shell.show_job(engine, events),
                SetupEvent::TierChosen(tier) => shell.change_settings(|s| {
                    s.job.tier = tier;
                    s.job.tier_pending = false;
                }),
                SetupEvent::ChangeFolder => shell.change_data_folder(),
            },
        );
    }

    fn change_data_folder(self) {
        let current = self
            .data_root()
            .unwrap_or_else(vopre_env::location::default_data_dir);
        self.show_first_run(current, false);
    }

    fn show_job(self, engine: Arc<Engine>, events: flume::Receiver<Event>) {
        self.engine.replace(Some(engine.clone()));
        self.engine_stopped.set(false);
        self.page.set(Page::Stems);
        self.show(
            |emit| {
                let settings = self.settings.get_untracked();
                let activity = Activity::new();
                let pages = Pages::new(
                    JobProps {
                        engine: engine.clone(),
                        options: settings.job,
                        use_gpu: settings.use_gpu,
                        gpu_limit_pct: settings.gpu_limit_pct,
                        activity,
                    },
                    self.page.read_only(),
                    |job| SettingsProps {
                        engine,
                        activity,
                        job,
                        settings: self.settings.read_only(),
                        update: self.update,
                        update_error: self.update_error.read_only(),
                    },
                    emit,
                    self.emitter(self.turn.get(), Self::on_songs_event),
                    self.emitter(self.turn.get(), Self::on_settings_event),
                    self.emitter(self.turn.get(), Self::on_bar_event),
                );
                self.pump_events(events);
                Screen::Job(stored(pages))
            },
            Self::on_job_event,
        );
    }

    /// The pages of the running engine, if it is there. Tracked.
    fn pages(self) -> Option<Pages> {
        match self.screen.get() {
            Screen::Job(pages) => Some(pages.get()),
            _ => None,
        }
    }

    /// Show another page. Any of them can be opened at any time, but [`Page::Song`] and
    /// [`Page::Redo`] only when `Songs` asks for them: they are about the open song.
    fn go(self, page: Page) {
        self.root.run(|| {
            untracked(|| {
                let from = self.page.get();
                let Some(pages) = self.pages().filter(|_| from != page) else {
                    return;
                };
                batch(|| {
                    pages.switch(from, page);
                    self.page.set(page);
                });
            });
        });
    }

    fn on_job_event(self, event: JobEvent) {
        match event {
            JobEvent::OptionsChanged(options) => self.change_settings(|s| s.job = *options),
            JobEvent::ComputeChanged {
                use_gpu,
                gpu_limit_pct,
            } => self.change_settings(|s| {
                s.use_gpu = use_gpu;
                s.gpu_limit_pct = gpu_limit_pct;
            }),
            JobEvent::Ended => self.get_attention(),
        }
    }

    fn on_songs_event(self, event: SongsEvent) {
        let Some(pages) = self.pages() else {
            return;
        };
        match event {
            SongsEvent::Deleted => {
                pages.settings.scan_cache_size();
                // Another song may have been opened meanwhile.
                let is_open = pages.job.model.with(|model| model.open_song().is_some());
                let page = self.page.get_untracked();
                if !is_open && page.needs_open_song() {
                    self.go(Page::Songs);
                }
            }
            SongsEvent::Show => self.go(Page::Song),
            SongsEvent::Redo(mode) => self.go(Page::Redo(mode)),
            SongsEvent::Separate => self.go(Page::Stems),
        }
    }

    /// The bar is the same on every page: the page that shows says what Start means.
    fn on_bar_event(self, event: BarEvent) {
        let Some(pages) = self.pages() else {
            return;
        };
        let models = pages.models.get_untracked();
        let page = self.page.get_untracked();
        match event {
            BarEvent::Start => match (page, page.mode()) {
                (Page::Redo(mode), _) => pages.start_redo(mode),
                (_, Some(mode)) => {
                    pages.create.start(mode);
                }
                _ => {}
            },
            BarEvent::Cancel => pages.job.request_cancel(),
            BarEvent::OpenSong => pages.songs.open_result(),
            BarEvent::TryAgain => pages.try_again(),
            BarEvent::Dismiss => pages.job.dismiss(),
            BarEvent::CancelDownload => {
                if let Some(models) = models {
                    models.cancel_download();
                }
            }
            BarEvent::DismissDownload => {
                if let Some(models) = models {
                    models.dismiss_outcome();
                }
            }
            BarEvent::RestartEngine => self.leave_engine(move || self.show_setup()),
            BarEvent::ShowModels => self.go(Page::Models),
            BarEvent::ChooseModel => {
                if let Some(page) = page.start_page() {
                    pages.create.show_missing_model(page);
                }
            }
        }
    }

    /// Flash the taskbar button, or bounce the Dock icon once, while the user is in another app.
    /// The system stops it when they come back.
    fn get_attention(self) {
        if let Some(window) = self.window.get()
            && untracked(|| window.state()).is_some_and(|state| !state.focused)
        {
            window.request_attention(false);
        }
    }

    fn on_settings_event(self, event: SettingsEvent) {
        let Some(pages) = self.pages() else {
            return;
        };
        match event {
            SettingsEvent::SetLanguage(language) => self.set_language(language),
            SettingsEvent::SetTheme(theme) => self.set_theme(theme),
            SettingsEvent::SetSound(sound) => {
                pages.job.set_sound(sound);
                self.change_settings(|s| s.job.sound = sound);
            }
            SettingsEvent::SetUiScale(pct) => {
                self.change_settings(|s| s.ui_scale_pct = pct);
                apply_ui_scale(pct);
            }
            SettingsEvent::SetCacheLimit(mb) => self.change_settings(|s| s.cache_limit_mb = mb),
            SettingsEvent::SetDefaultOutputDir(dir) => {
                pages.job.set_default_output_dir(dir.clone());
                self.change_settings(|s| s.job.output_dir = dir);
            }
            SettingsEvent::ChangeDataFolder => {
                self.leave_engine(move || self.change_data_folder());
            }
            SettingsEvent::CacheCleared => pages.songs.load_songs(),
            SettingsEvent::CheckUpdates => self.check_updates(),
            SettingsEvent::InstallUpdate => self.install_update(),
            SettingsEvent::RestartToUpdate => {
                if self.can_restart() {
                    self.restart_to_update();
                }
            }
        }
    }

    /// The process goes at once; the engine's screens, with their downloads and lookups, go when
    /// the next screen shows.
    fn stop_engine(self) {
        if let Some(engine) = self.engine.replace(None) {
            engine.sidecar.kill();
        }
    }

    // -- engine events ------------------------------------------------------------------

    /// Runs in the engine's scope and ends with it.
    fn pump_events(self, events: flume::Receiver<Event>) {
        spawn(async move {
            while let Ok(first) = events.recv_async().await {
                let mut batch = vec![first];
                batch.extend(events.try_iter());
                self.root.run(|| self.on_engine_events(batch));
            }
        });
    }

    fn on_engine_events(self, batch: Vec<Event>) {
        let Some(pages) = self.pages() else {
            return;
        };
        for event in batch {
            match event {
                Event::Notification(Notification::JobProgress(progress)) => {
                    pages.job.on_progress(&progress);
                }
                Event::Exited { code } => {
                    log::warn!("sidecar exited (code {code:?})");
                    self.engine_stopped.set(true);
                    pages.job.on_engine_exited();
                }
                Event::Notification(Notification::Other { .. }) | Event::Log(_) => {}
            }
        }
    }

    // -- settings, language and theme ---------------------------------------------------

    fn change_settings(self, change: impl FnOnce(&mut Settings)) {
        self.settings.update(change);
        // The first run only saves with the folder.
        if self.data_root().is_none() {
            return;
        }
        self.unsaved.replace(true);
        self.save.run(move || self.save_now());
    }

    /// Write a change that still waits. Also on quitting.
    fn save_now(self) {
        if !self.unsaved.replace(false) {
            return;
        }
        let saved = self.config.with(|config| {
            self.settings
                .with_untracked(|settings| write_config(config, settings))
        });
        let failed_before = self.save_failed.replace(saved.is_err());
        if let Err(err) = saved {
            log::warn!("could not save the settings: {err}");
            // Tried again with the next change, and on quitting.
            self.unsaved.replace(true);
            if !failed_before {
                toast(
                    ToastKind::Error,
                    t!("app.save_failed", error = err.to_string()),
                );
            }
        }
    }

    fn set_language(self, language: Language) {
        if language == i18n::language() {
            return;
        }
        i18n::apply(language);
        if let Some(engine) = self.engine.get() {
            // The reply carries nothing; text the sidecar writes from now on uses the new
            // language.
            let _ = engine
                .sidecar
                .request::<SetLanguage>(&LanguageParams { language });
        }
        self.change_settings(|s| s.language = Some(language.locale().to_string()));
    }

    /// `None` follows the system.
    fn set_theme(self, theme: Option<ThemeChoice>) {
        self.change_settings(|s| {
            s.follow_system = theme.is_none();
            s.theme = theme.unwrap_or(s.theme);
        });
        self.settings.with_untracked(apply_theme);
    }

    /// From what shows now, which may be the system's.
    fn toggle_theme(self) {
        self.set_theme(Some(if untracked(dark) {
            ThemeChoice::Light
        } else {
            ThemeChoice::Dark
        }));
    }
}

fn write_config(config: &mut Config, settings: &Settings) -> io::Result<()> {
    #[cfg(feature = "demo")]
    if Launch::get().demo.leaves_config_alone {
        log::info!("preview: the config isn't saved");
        return Ok(());
    }
    config.save(settings)
}

fn apply_theme(settings: &Settings) {
    set_color_scheme(appearance(settings));
    apply_ui_scale(settings.ui_scale_pct);
}

fn appearance(settings: &Settings) -> Appearance {
    match settings.theme {
        _ if settings.follow_system => Appearance::System,
        ThemeChoice::Light => Appearance::Light,
        ThemeChoice::Dark => Appearance::Dark,
    }
}

fn apply_ui_scale(pct: u32) {
    ui::set_scale(pct.clamp(MIN_UI_SCALE_PCT, MAX_UI_SCALE_PCT) as f32 / 100.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_theme_counts_only_while_the_system_is_not_followed() {
        let of = |theme, follow_system| {
            appearance(&Settings {
                theme,
                follow_system,
                ..Settings::default()
            })
        };
        assert_eq!(of(ThemeChoice::Light, false), Appearance::Light);
        assert_eq!(of(ThemeChoice::Dark, false), Appearance::Dark);
        assert_eq!(of(ThemeChoice::Light, true), Appearance::System);
        assert_eq!(of(ThemeChoice::Dark, true), Appearance::System);
    }
}
