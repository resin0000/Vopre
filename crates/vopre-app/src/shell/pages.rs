//! The screens of a running engine and the pages they make, with the bar over them. It puts `job`,
//! `create`, `songs` and `models` together, which don't know each other.

use std::time::Duration;

use nsh_core::prelude::*;
use vopre_core::bar::{BarInput, BarState, bar_state};
use vopre_core::closing::Work;
use vopre_core::job::{JobModel, StartPage};
use vopre_core::library::Library;
use vopre_protocol::{JobMode, Source};

use super::page::Page;
use crate::activity::Activity;
use crate::bar::{Bar, BarEvent};
use crate::create::{Create, CreateEvent};
use crate::job::{JobEvent, JobHandle, JobProps};
use crate::models::{Models, ModelsProps};
use crate::services::work;
use crate::settings_view::{SettingsEvent, SettingsProps, SettingsScreen};
use crate::songs::{Songs, SongsEvent};
use crate::t;

/// Lives as long as the engine; the views of the pages come and go.
#[derive(Clone, Copy)]
pub(super) struct Pages {
    pub job: JobHandle,
    pub create: Create,
    pub songs: Songs,
    pub settings: SettingsScreen,
    pub activity: Activity,
    /// The model library, made when its page is first opened.
    pub models: Signal<Option<Models>>,
    pub bar: Bar,
    /// What every page is in. It takes the keyboard focus when a control that had it goes.
    pub root: ElementRef,
    /// How far [`Page::Stems`] and [`Page::Mmo`] are scrolled.
    scrolled: [Stored<Points>; 2],
}

impl Pages {
    /// `page` is the one that shows, `settings` makes the props of the Settings page. Call it under
    /// the engine's owner.
    #[expect(
        clippy::too_many_arguments,
        reason = "what to do on the events of each screen"
    )]
    pub fn new(
        props: JobProps,
        page: ReadSignal<Page>,
        settings: impl FnOnce(JobHandle) -> SettingsProps,
        on_job: impl Fn(JobEvent) + 'static,
        on_create: impl Fn(CreateEvent) + 'static,
        on_songs: impl Fn(SongsEvent) + 'static,
        on_settings: impl Fn(SettingsEvent) + 'static,
        on_bar: impl Fn(BarEvent) + 'static,
    ) -> Self {
        let (root, activity) = (element_ref(), props.activity);
        let job = JobHandle::new(props, on_job);
        let songs = Songs::new(job, root, on_songs);
        let create = Create::new(job, root, on_create);
        let models = signal_with(None, SignalEquals::Never);
        let start_page = move || page.get().start_page();
        let state = move || bar_of(job, create, models, activity, page.get());
        Self {
            job,
            create,
            songs,
            settings: SettingsScreen::new(settings(job), on_settings),
            activity,
            models,
            bar: Bar::new(job, root, start_page, state, on_bar),
            root,
            scrolled: [stored(px(0.0)), stored(px(0.0))],
        }
    }

    /// What closing the app would cut short. Tracked.
    pub fn unfinished(self) -> Option<Work> {
        self.job
            .unfinished()
            .or_else(|| self.settings.unfinished())
            .or_else(|| self.models.get()?.unfinished())
    }

    /// `to` is about to show in the place of `from`.
    pub fn switch(self, from: Page, to: Page) {
        if from == Page::Models
            && let Some(models) = self.models.get_untracked()
        {
            models.hide();
        }
        match to {
            Page::Models => self.library().show(None),
            Page::Settings => self.settings.scan_cache_size(),
            _ => {}
        }
        self.songs.show_player(to == Page::Song);
        // The search boxes of these take the focus by themselves.
        if !matches!(to, Page::Songs | Page::Models) {
            self.focus();
        }
    }

    fn library(self) -> Models {
        if let Some(models) = self.models.get_untracked() {
            return models;
        }
        let props = ModelsProps {
            engine: self.job.engine(),
            activity: self.activity,
            on_download_end: Box::new(move || {
                self.job.model.with(JobModel::library_download_ended);
            }),
        };
        // Under the engine's scope: it outlives the button that opened it.
        let models = self.job.scope.run(|| Models::new(props));
        self.models.set(Some(models));
        models
    }

    /// So that the page's keys work, and don't press what was pressed last.
    pub fn focus(self) {
        // Later: the view may only be made in this update.
        work::after(self.job.scope, Duration::ZERO, move || self.root.focus());
    }

    // -- what the window shows of a page ------------------------------------------------

    /// Tracked.
    pub fn title(self, page: Page) -> String {
        match page {
            Page::Stems => t!("nav.stems"),
            Page::Mmo => t!("nav.mmo"),
            Page::Songs => t!("nav.songs"),
            Page::Song => self.songs.open_name(),
            Page::Redo(JobMode::Separate) => t!("songs.redo_midi"),
            Page::Redo(JobMode::Mmo) => t!("songs.make_mmo"),
            Page::ChooseModels(_) => t!("create.models.title"),
            Page::Models => t!("nav.models"),
            Page::Settings => t!("nav.settings"),
        }
    }

    /// The line under the title. Tracked.
    pub fn caption(self, page: Page) -> Option<String> {
        match page {
            Page::Stems => Some(t!("tabs.intro.separate")),
            Page::Mmo => Some(t!("tabs.intro.mmo")),
            Page::Redo(_) | Page::ChooseModels(StartPage::Redo(_)) => Some(self.songs.open_name()),
            Page::Models => Some(self.models.get()?.count_text()),
            Page::Songs
            | Page::Song
            | Page::ChooseModels(StartPage::Create(_))
            | Page::Settings => None,
        }
    }

    /// The buttons and the search box beside the title.
    pub fn action(self, page: Page) -> Option<AnyElement> {
        match page {
            Page::Songs => Some(self.songs.list_actions().into_element()),
            Page::Song => Some(self.songs.song_actions().into_element()),
            Page::Models => Some(self.library().search().into_element()),
            _ => None,
        }
    }

    pub fn view(self, page: Page) -> AnyElement {
        match page {
            Page::Stems | Page::Mmo => {
                let mmo = page == Page::Mmo;
                let mode = if mmo { JobMode::Mmo } else { JobMode::Separate };
                let scrolled = self.scrolled[usize::from(mmo)];
                let form = self.create.create_form(mode, page.width(), scrolled);
                form.into_element()
            }
            Page::Songs => self.songs.list_page(page.width()),
            Page::Song => self.songs.song_page(page.width()),
            Page::Redo(mode) => {
                let scrolled = self.songs.redo_scrolled[usize::from(mode == JobMode::Mmo)];
                let form = self.create.redo_form(mode, page.width(), scrolled);
                form.into_element()
            }
            Page::ChooseModels(start) => {
                let form = self.create.models_page(start, page.width());
                form.into_element()
            }
            Page::Models => self.library().view(page.width()),
            Page::Settings => self.settings.view(page.width()),
        }
    }

    /// Start the job of [`Page::Redo`].
    pub fn start_redo(self, mode: JobMode) {
        if let Some(params) = self.create.redo_params(mode) {
            self.songs.start_redo(params);
        }
    }

    /// Run the job that failed or was cancelled again, with the compute device as it is now.
    pub fn try_again(self) {
        let Some(params) = self.job.model.with(|model| model.try_again_params()) else {
            return;
        };
        if matches!(params.source, Source::Song { .. }) {
            self.songs.redo_again(params);
        } else {
            self.job.start(params);
        }
    }
}

/// What the bar shows on `page`. Tracked.
fn bar_of(
    job: JobHandle,
    create: Create,
    models: Signal<Option<Models>>,
    activity: Activity,
    page: Page,
) -> BarState {
    let (engine, form) = (job.engine(), create.form());
    let library_busy = activity.is_library_busy();
    let state = |library: Option<&Library>| {
        job.read_all(|job| {
            bar_state(BarInput {
                job,
                library,
                library_busy,
                catalog: &engine.catalog,
                page: page.start_page(),
                on_song_page: page == Page::Song,
                form: &form,
            })
        })
    };
    match models.get() {
        Some(models) => models.read(|library| state(Some(library))),
        None => state(None),
    }
}
