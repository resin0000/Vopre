//! The screens of a running engine and the pages they make. It puts `job`, `create` and `songs`
//! together, which don't know each other.

use std::rc::Rc;
use std::time::Duration;

use nsh_core::prelude::*;
use vopre_core::closing::Work;
use vopre_core::job::Saved;

use super::page::Page;
use crate::activity::Activity;
use crate::create::{Create, CreateProps};
use crate::job::{JobEvent, JobHandle, JobProps, Phase};
use crate::models::{Models, ModelsProps};
use crate::services::work;
use crate::settings_view::{SettingsEvent, SettingsProps, SettingsScreen};
use crate::songs::{FormReader, Songs, SongsEvent};
use crate::t;
use crate::ui::{Button, rem, scroll_from};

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
        let create = Create::new(
            CreateProps {
                job,
                root,
                picked_song: songs.picked(),
            },
            move |kind| songs.set_source_kind(kind),
        );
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
        match from {
            Page::Song => {
                self.songs.show_player(false);
                self.songs.close();
            }
            Page::Models => {
                if let Some(models) = self.models.get_untracked() {
                    models.hide();
                }
            }
            _ => {}
        }
        if let Some(mode) = to.mode() {
            self.job.set_mode(mode);
        }
        match to {
            Page::Models => self.library().show(None),
            Page::Settings => self.settings.scan_cache_size(),
            _ => {}
        }
        self.songs.show_player(to.has_player());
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
            Page::Song => self.songs.picked().get().unwrap_or_default(),
            Page::Models => t!("nav.models"),
            Page::Settings => t!("nav.settings"),
        }
    }

    /// The line under the title. Tracked.
    pub fn caption(self, page: Page) -> Option<String> {
        match page {
            Page::Stems => Some(t!("tabs.intro.separate")),
            Page::Mmo => Some(t!("tabs.intro.mmo")),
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
            Page::Stems | Page::Mmo => self.two_columns(page),
            Page::Songs => self.songs.list_page(page.width()),
            Page::Song => self.song_page(page.width()),
            Page::Models => self.library().view(page.width()),
            Page::Settings => self.settings.view(page.width()),
        }
    }

    /// The open song, or the job that redoes it at another tempo.
    fn song_page(self, width: f32) -> AnyElement {
        let saved = self.saved();
        let form = self.form_reader();
        let content = dynamic(move || match saved.get() {
            Saved::None => self.run(self.job.phase.get(), &form, false),
            saved => Some(self.songs.saved_song(saved, form.clone(), false)),
        });
        scroll_from(self.songs.song_scrolled)
            .flex_1()
            .min_h_0()
            .child(
                view()
                    .w_full()
                    .items_center()
                    .px(rem(1.5))
                    .pt(rem(0.5))
                    .pb(rem(1.5))
                    .child(view().w_full().max_w(rem(width)).child(content)),
            )
            .into_element()
    }

    /// The processed song in view. A memo, so that reading the same song again leaves its view
    /// alone.
    pub(super) fn saved(self) -> Memo<Saved> {
        computed(move || self.job.read_run(|model| model.saved_in_view().clone()))
    }

    pub(super) fn form_reader(self) -> FormReader {
        Rc::new(move || self.create.form())
    }

    /// The run or how it ended; `None` without one. `on_create`: on a Create page, where Escape
    /// cancels and nothing else names the song.
    pub(super) fn run(self, phase: Phase, form: &FormReader, on_create: bool) -> Option<View> {
        Some(match phase {
            Phase::Idle => return None,
            Phase::Downloading => self.job.downloading(on_create),
            Phase::Running => self.job.running(on_create),
            Phase::Done => self.songs.done(form.clone(), on_create),
            Phase::Cancelled => self.job.cancelled(),
            Phase::Failed => self.job.failed(),
        })
    }
}
