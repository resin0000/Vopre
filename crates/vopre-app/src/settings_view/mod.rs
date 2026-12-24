//! The Settings page: appearance, compute device, storage, installed models, about and updates.

mod about;
mod appearance;
mod compute;
mod modules;
mod parts;
mod storage;
mod watched;

use std::path::PathBuf;
use std::sync::Arc;

use nsh_core::prelude::*;
use vopre_core::closing::Work;
use vopre_core::engine::Engine;
use vopre_core::installed::InstalledModels;
use vopre_core::job::Cleaning;
use vopre_core::settings::Settings;
use vopre_core::update::UpdateState;
use vopre_env::ReleaseUpdate;
use vopre_protocol::Language;

use self::watched::Watched;
use crate::activity::Activity;
use crate::job::JobHandle;
use crate::ui::{BAR_ROOM, col, rem, scroll_from};

pub struct SettingsProps {
    pub engine: Arc<Engine>,
    pub activity: Activity,
    /// Has the compute device, and knows when the song cache can be cleaned.
    pub job: JobHandle,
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
    SetCacheLimit(u32),
    SetDefaultOutputDir(Option<PathBuf>),
    /// Show the Models page.
    OpenModelsLibrary,
    /// Stops the engine and goes to choosing the data folder. Ask first if a job runs.
    ChangeDataFolder,
    /// The song cache was emptied by this screen: the job screen reads its songs again.
    CacheCleared,
}

/// Lives as long as the engine; its view comes and goes with the pages. This screen also cleans up
/// the cache when a job ends (`storage::auto_clean`, seen through `activity.is_job_busy()`),
/// calls `activity.models_changed()` after deleting a model, and follows
/// `activity.models_revision()`.
#[derive(Clone, Copy)]
pub struct SettingsScreen {
    scope: Owner,
    engine: Stored<Arc<Engine>>,
    activity: Activity,
    job: JobHandle,
    settings: ReadSignal<Settings>,
    emit: Stored<Box<dyn Fn(SettingsEvent)>>,
    /// `None` until first measured.
    cache_bytes: Signal<Option<u64>>,
    clearing_cache: Signal<bool>,
    /// The measuring under way, which a cleanup replaces.
    cache_scan: Stored<Option<Spawned<()>>>,
    installed: Watched<InstalledModels>,
    installed_scan: Stored<Option<Spawned<()>>>,
    modules_open: Signal<bool>,
    update: Watched<UpdateState>,
    /// Why installing the update failed, in the language it failed in.
    update_error: Signal<String>,
    scrolled: Stored<Points>,
}

impl SettingsScreen {
    pub fn new(props: SettingsProps, on_event: impl Fn(SettingsEvent) + 'static) -> Self {
        let SettingsProps {
            engine,
            activity,
            job,
            settings,
            update,
        } = props;
        let this = Self {
            scope: Owner::current(),
            engine: stored(engine),
            activity,
            job,
            settings,
            emit: stored(Box::new(on_event)),
            cache_bytes: signal(None),
            clearing_cache: signal(false),
            cache_scan: stored(None),
            installed: Watched::new(InstalledModels::default()),
            installed_scan: stored(None),
            modules_open: signal(false),
            update: Watched::new(UpdateState::new(update.get_untracked())),
            update_error: signal(String::new()),
            scrolled: stored(px(0.0)),
        };
        // No job is running yet, so leftovers in tmp are from an interrupted run.
        if this.begin_clearing(Cleaning::Trim) {
            this.run_auto_clean(settings.with_untracked(|s| s.cache_limit_mb), true);
        }

        let was_busy = stored(false);
        effect(move || {
            let busy = activity.is_job_busy();
            if was_busy.replace(busy) && !busy {
                untracked(|| this.auto_clean_cache(settings.with(|s| s.cache_limit_mb)));
            }
        });
        effect(move || {
            activity.models_revision();
            untracked(|| this.refresh_installed());
        });
        effect(move || {
            if let Some(found) = update.get() {
                untracked(|| this.update.change(|state| state.available = Some(found)));
            }
        });
        this
    }

    /// What closing the app would cut short. Tracked.
    pub fn unfinished(self) -> Option<Work> {
        self.update.with(UpdateState::unfinished)
    }

    fn emit(self, event: SettingsEvent) {
        self.emit.with(|emit| emit(event));
    }

    /// `width` rems wide at most.
    pub fn view(self, width: f32) -> AnyElement {
        let content = col()
            .w_full()
            .max_w(rem(width))
            .gap(rem(1.0))
            .child(self.appearance_card())
            .child(self.compute_card())
            .child(self.storage_card())
            .child(self.modules_card())
            .child(self.about_card())
            .child(self.modules_dialog());
        scroll_from(self.scrolled)
            .flex_1()
            .min_h_0()
            .child(
                view()
                    .w_full()
                    .items_center()
                    .px(rem(1.5))
                    .pb(rem(BAR_ROOM))
                    .child(content),
            )
            .into_element()
    }
}
