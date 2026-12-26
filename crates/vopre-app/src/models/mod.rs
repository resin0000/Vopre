//! The Models page: every separation model audio-separator can load, searchable and filterable, with
//! a button to download or delete each, and the installed models that Vopre itself uses.

mod actions;
mod cells;
pub mod controls;
mod install;
mod list;
pub mod picker;
mod top;
mod used;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use nsh_core::prelude::*;
use vopre_core::engine::Engine;
use vopre_core::installed::InstalledModule;
use vopre_core::library::Library;
use vopre_env::CancelToken;

use crate::activity::Activity;
use crate::ui::rem;

pub struct ModelsProps {
    pub engine: Arc<Engine>,
    pub activity: Activity,
    /// A download ended, just before the library says how.
    pub on_download_end: Box<dyn Fn()>,
}

/// Made the first time it is opened and kept while the engine runs, so a download goes on after
/// the page was left. This screen also: keeps `activity.set_library_busy` true while it downloads or
/// deletes, calls `activity.models_changed()` after installing or deleting, follows
/// `activity.models_revision()`, and cancels its work in a `cleanup`.
#[derive(Clone, Copy)]
pub struct Models {
    scope: Owner,
    engine: Stored<Arc<Engine>>,
    activity: Activity,
    on_download_end: Stored<Box<dyn Fn()>>,
    /// Read it with [`Models::read`] and change it with [`Models::change`].
    library: Stored<Rc<RefCell<Library>>>,
    /// Goes up with each change of `library`.
    changed: Signal<u64>,
    /// Every installed model, also those that aren't for separation, which `library` doesn't know.
    installed: Signal<Vec<InstalledModule>>,
    installed_scan: Stored<Option<Spawned<()>>>,
    delete_failed: Signal<Option<DeleteFailed>>,
    /// The list, while it shows, and how far it is scrolled, for when it shows again.
    list: ElementRef,
    scrolled: Stored<Points>,
    /// There is room for a column of stems.
    wide: Signal<bool>,
    size_lookup: Stored<Option<Spawned<()>>>,
    running: Stored<Rc<RefCell<Running>>>,
}

/// What to stop when the screen goes. Not in a `Stored` of its own: those are gone by the time
/// the scope's `cleanup` runs.
#[derive(Default)]
struct Running {
    sizes: Option<CancelToken>,
    download: Option<CancelToken>,
}

/// The last model couldn't be deleted.
#[derive(Debug, Clone, PartialEq)]
struct DeleteFailed {
    name: String,
    detail: String,
}

/// The least width of the list, in rems, that has room for a column of stems. A window under 1008
/// has less, whatever its sidebar takes.
const WIDE_FROM: f32 = 57.5;

impl Models {
    /// `width` rems wide at most.
    pub fn view(self, width: f32) -> AnyElement {
        view()
            .flex_1()
            .min_h_0()
            .on_layout(move |frame: &Bounds<Points>| {
                let list = frame.size.width - rem(2.0 * MARGIN)();
                self.wide.set(list >= rem(WIDE_FROM)());
            })
            .child(dynamic(move || self.list(width, self.wide.get())))
            .into_element()
    }
}

/// Beside the content of the page, in rems.
const MARGIN: f32 = 1.5;

/// `content` in the middle of the page and `width` rems wide at most. The list itself takes all of
/// the page, so that the wheel works beside its rows too.
fn centered(width: f32, content: View) -> View {
    view()
        .w_full()
        .items_center()
        .px(rem(MARGIN))
        .child(content.w_full().max_w(rem(width)))
}
