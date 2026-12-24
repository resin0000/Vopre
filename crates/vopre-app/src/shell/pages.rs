//! The screens of a running engine and the pages they make. It puts `job`, `create` and `songs`
//! together, which don't know each other.

use std::time::Duration;

use nsh_core::prelude::*;
use vopre_core::closing::Work;
use vopre_protocol::JobMode;

use super::page::Page;
use crate::activity::Activity;
use crate::create::Create;
use crate::job::{JobEvent, JobHandle, JobProps};
use crate::models::{Models, ModelsProps};
use crate::services::work;
use crate::settings_view::{SettingsEvent, SettingsProps, SettingsScreen};
use crate::songs::{Songs, SongsEvent};
use crate::t;
use crate::ui::Button;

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
    /// What every page is in. It takes the keyboard focus when a control that had it goes.
    pub root: ElementRef,
    /// How far the two columns of [`Page::Stems`] and [`Page::Mmo`] are scrolled.
    pub(super) scrolled: [[Stored<Points>; 2]; 2],
}

impl Pages {
    /// `settings` makes the props of the Settings page. Call it under the engine's owner.
    pub fn new(
        props: JobProps,
        settings: impl FnOnce(JobHandle) -> SettingsProps,
        on_job: impl Fn(JobEvent) + 'static,
        on_songs: impl Fn(SongsEvent) + 'static,
        on_settings: impl Fn(SettingsEvent) + 'static,
    ) -> Self {
        let (root, activity) = (element_ref(), props.activity);
        let job = JobHandle::new(props, on_job);
        let songs = Songs::new(job, root, on_songs);
        let create = Create::new(job, root);
        let top = || stored(px(0.0));
        Self {
            job,
            create,
            songs,
            settings: SettingsScreen::new(settings(job), on_settings),
            activity,
            models: signal_with(None, SignalEquals::Never),
            root,
            scrolled: [[top(), top()], [top(), top()]],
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
        self.songs.show_player(to.player_on());
        // The search box of the library takes the focus by itself.
        if to != Page::Models {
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
            Page::Models => t!("nav.models"),
            Page::Settings => t!("nav.settings"),
        }
    }

    /// The line under the title. Tracked.
    pub fn caption(self, page: Page) -> Option<String> {
        match page {
            Page::Stems => Some(t!("tabs.intro.separate")),
            Page::Mmo => Some(t!("tabs.intro.mmo")),
            Page::Redo(_) => Some(self.songs.open_name()),
            Page::Models => Some(self.models.get()?.count_text()),
            Page::Settings => Some(t!("tabs.intro.settings")),
            Page::Songs | Page::Song => None,
        }
    }

    /// The button beside the title.
    pub fn action(self, page: Page) -> Option<Button> {
        (page == Page::Songs).then(|| self.songs.refresh_button())
    }

    pub fn view(self, page: Page) -> AnyElement {
        match page {
            Page::Stems => self.two_columns(JobMode::Separate),
            Page::Mmo => self.two_columns(JobMode::Mmo),
            Page::Songs => self.songs.list_page(page.width()),
            Page::Song => self.songs.song_page(page.width()),
            Page::Redo(mode) => {
                let scrolled = self.songs.redo_scrolled[usize::from(mode == JobMode::Mmo)];
                let start = move || self.start_redo(mode);
                self.create
                    .redo_form(mode, page.width(), scrolled, start)
                    .into_element()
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
}
