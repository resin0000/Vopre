//! The Settings page: appearance, processing, storage, about and updates.

mod about;
mod appearance;
mod compute;
mod parts;
mod storage;

use std::path::PathBuf;
use std::sync::Arc;

use nsh_core::prelude::*;
use vopre_core::engine::Engine;
use vopre_core::job::Cleaning;
use vopre_core::settings::{Settings, ThemeChoice};
use vopre_core::update::UpdateState;
use vopre_protocol::Language;

use crate::activity::Activity;
use crate::job::JobHandle;
use crate::services::watched::Watched;
use crate::ui::{BAR_ROOM, col, rem, scroll_from};

pub struct SettingsProps {
    pub engine: Arc<Engine>,
    pub activity: Activity,
    /// Has the compute device, and knows when the song cache can be cleaned.
    pub job: JobHandle,
    /// The app's settings as they are now, whoever changed them. Read-only: ask for a change with
    /// an event, and the new value comes back here.
    pub settings: ReadSignal<Settings>,
    /// The update of the app, which the shell looks for and installs. Only to be read here.
    pub update: Watched<UpdateState>,
    /// Why installing it failed.
    pub update_error: ReadSignal<String>,
}

pub enum SettingsEvent {
    SetLanguage(Language),
    /// `None` follows the system.
    SetTheme(Option<ThemeChoice>),
    SetSound(bool),
    /// Applied at once: send it at the end of a drag, or the slider moves under the pointer.
    SetUiScale(u32),
    SetCacheLimit(u32),
    SetDefaultOutputDir(Option<PathBuf>),
    /// Stop the engine and go to choosing the data folder. The shell asks first while models
    /// download. Not sent during a job or a deletion.
    ChangeDataFolder,
    /// The song cache was emptied by this screen: the job screen reads its songs again.
    CacheCleared,
    CheckUpdates,
    /// Install the release that was found, and restart unless something is at work then.
    InstallUpdate,
    /// Start the installed version. Ignored while something is at work.
    RestartToUpdate,
}

/// Lives as long as the engine; its view comes and goes with the pages. This screen also cleans up
/// the cache when a job ends (`storage::auto_clean`, seen through `activity.is_job_busy()`).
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
    update: Watched<UpdateState>,
    update_error: ReadSignal<String>,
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
            update_error,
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
            update,
            update_error,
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
        this
    }

    fn emit(self, event: SettingsEvent) {
        self.emit.with(|emit| emit(event));
    }

    /// `width` rems wide at most.
    pub fn view(self, width: f32) -> AnyElement {
        let content = col()
            .w_full()
            .max_w(rem(width))
            .gap(rem(1.5))
            .child(self.appearance())
            .child(self.processing())
            .child(self.storage())
            .child(self.about());
        scroll_from(self.scrolled)
            .flex_1()
            .min_h_0()
            .child(
                view()
                    .w_full()
                    .items_center()
                    .px(rem(1.5))
                    .pt(rem(0.5))
                    .pb(rem(BAR_ROOM))
                    .child(content),
            )
            .into_element()
    }
}
