//! The model library: every separation model audio-separator can load, searchable and filterable,
//! with sizes, what is installed, download of several with progress, and delete. The Models page.

mod actions;
mod controls;
mod footer;
pub mod picker;
mod table;
mod top;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::engine::Engine;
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
    delete_failed: Signal<Option<DeleteFailed>>,
    /// The list, while it shows, and how far it is scrolled, for when it shows again.
    list: ElementRef,
    scrolled: Stored<Points>,
    /// The table is wide enough for the column of stems.
    stems_fit: Signal<bool>,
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

impl Models {
    /// `width` rems wide at most, and `room` left empty below: only the list scrolls, so what is
    /// under it must stay clear of the bottom bar.
    pub fn view(self, width: f32, room: impl Fn() -> Points + 'static) -> AnyElement {
        let screen = view().flex_1().min_h_0().items_center().pb(room).child(
            view()
                .w_full()
                .max_w(rem(width))
                .flex_1()
                .min_h_0()
                .child(self.filters())
                .child(
                    view()
                        .flex_1()
                        .min_h_0()
                        .mx(rem(1.5))
                        .mb(rem(1.0))
                        .border_1()
                        .border_color(|| theme().border)
                        .rounded(|| theme().radius)
                        .overflow_hidden()
                        .child(self.table()),
                )
                .child(self.footer()),
        );
        screen.into_element()
    }
}
