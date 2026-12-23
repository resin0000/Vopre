//! The Settings tab: appearance, storage, installed models, about and updates.
//!
//! STUB: the contract below is final, the content isn't there yet. See CONTRACT.md.
#![allow(dead_code, reason = "stub: remove when the screen is ported")]

use std::path::PathBuf;
use std::sync::Arc;

use nsh_core::prelude::*;
use vopre_core::engine::Engine;
use vopre_core::settings::{Settings, ThemeChoice};
use vopre_env::ReleaseUpdate;
use vopre_protocol::Language;

use crate::activity::Activity;
use crate::i18n;
use crate::shared::language_name;
use crate::t;
use crate::ui::{body_text, button, card, card_title, page, row, select, switch, view_of_width};

pub struct SettingsProps {
    pub engine: Arc<Engine>,
    pub activity: Activity,
    /// The app's settings as they are now, whoever changed them. Read-only: ask for a change with
    /// an event, and the new value comes back here.
    pub settings: ReadSignal<Settings>,
    /// The newer release the shell found at start, if any (`UpdateState::new` takes it).
    pub update: ReadSignal<Option<ReleaseUpdate>>,
}

pub enum SettingsEvent {
    SetLanguage(Language),
    ToggleTheme,
    SetSound(bool),
    /// Applied at once: send it at the end of a drag, or the slider moves under the pointer.
    SetUiScale(u32),
    SetGpuLimit(u32),
    SetCacheLimit(u32),
    SetDefaultOutputDir(Option<PathBuf>),
    OpenModelsLibrary,
    /// Stops the engine and goes to choosing the data folder. Ask first if a job runs.
    ChangeDataFolder,
    /// The song cache was emptied by this screen: the job screen reads its songs again.
    CacheCleared,
}

/// Lives as long as the engine; its view comes and goes with the tabs. This screen also cleans up
/// the cache when a job ends (`storage::auto_clean`, seen through `activity.is_job_busy()`),
/// calls `activity.models_changed()` after deleting a model, and follows
/// `activity.models_revision()`.
#[derive(Clone, Copy)]
pub struct SettingsScreen {
    scope: Owner,
    settings: ReadSignal<Settings>,
    emit: Stored<Box<dyn Fn(SettingsEvent)>>,
}

impl SettingsScreen {
    pub fn new(props: SettingsProps, on_event: impl Fn(SettingsEvent) + 'static) -> Self {
        Self {
            scope: Owner::current(),
            settings: props.settings,
            emit: stored(Box::new(on_event)),
        }
    }

    /// Measure the song cache again. The shell calls it when the tab opens and after a song was
    /// deleted.
    pub fn scan_cache_size(self) {}

    fn emit(self, event: SettingsEvent) {
        self.emit.with(|emit| emit(event));
    }

    pub fn view(self) -> AnyElement {
        let settings = self.settings;
        page(
            52.0,
            card()
                .child(card_title(|| t!("tabs.settings")))
                .child(body_text("Stub: settings_view/"))
                .child(row().child(view_of_width(12.0).child(select(
                    || t!("app.language"),
                    || Some(i18n::language()),
                    || {
                        Language::ALL
                            .into_iter()
                            .map(|one| (one, language_name(one).to_owned()))
                            .collect()
                    },
                    false,
                    move |language| self.emit(SettingsEvent::SetLanguage(language)),
                ))))
                .child(row().child(switch(
                    move || settings.with(|s| s.theme == ThemeChoice::Dark),
                    || t!("app.dark_mode"),
                    false,
                    move |_| self.emit(SettingsEvent::ToggleTheme),
                )))
                .child(row().children([80, 100, 125, 150].map(|pct| {
                    button(format!("{pct}%"))
                        .small()
                        .selected(move || settings.with(|s| s.ui_scale_pct == pct))
                        .on_press(move || self.emit(SettingsEvent::SetUiScale(pct)))
                }))),
        )
        .into_element()
    }
}
