//! The model library: every separation model audio-separator can load, searchable and filterable,
//! with sizes, what is installed, download of several with progress, and delete. Opened over the
//! job screen.

mod actions;
mod controls;
mod footer;
#[cfg(debug_assertions)]
mod host;
// The job screen opens it; remove this `allow` once that is there.
#[allow(dead_code)]
pub mod picker;
mod table;
mod top;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use nsh_base::theme;
use nsh_core::keymap::When;
use nsh_core::prelude::*;
use vopre_core::engine::Engine;
use vopre_core::library::Library;
use vopre_env::CancelToken;

use crate::activity::Activity;
use crate::ui::rem;

pub struct ModelsProps {
    pub engine: Arc<Engine>,
    pub activity: Activity,
}

pub enum ModelsEvent {
    /// Back to the job screen (the button or Escape).
    Back,
}

/// Made the first time it is opened and kept while the engine runs, so a download goes on after
/// going back. This screen also: keeps `activity.set_library_busy` true while it downloads or
/// deletes, calls `activity.models_changed()` after installing or deleting, follows
/// `activity.models_revision()`, and cancels its work in a `cleanup`.
#[derive(Clone, Copy)]
pub struct Models {
    scope: Owner,
    engine: Stored<Arc<Engine>>,
    activity: Activity,
    /// Read it with [`Models::read`] and change it with [`Models::change`].
    library: Stored<Rc<RefCell<Library>>>,
    /// Goes up with each change of `library`.
    changed: Signal<u64>,
    notice: Signal<Option<Notice>>,
    /// A dialog of this screen is open, and Escape is the dialog's.
    covered: Signal<bool>,
    /// The list, while it shows, and how far it is scrolled, for when it shows again.
    list: ElementRef,
    scrolled: Stored<Points>,
    size_lookup: Stored<Option<Spawned<()>>>,
    running: Stored<Rc<RefCell<Running>>>,
    emit: Stored<Box<dyn Fn(ModelsEvent)>>,
}

/// What to stop when the screen goes. Not in a `Stored` of its own: those are gone by the time
/// the scope's `cleanup` runs.
#[derive(Default)]
struct Running {
    sizes: Option<CancelToken>,
    download: Option<CancelToken>,
}

/// Goes with the answer to a question asked with `ui::confirm`, which drops it once the user
/// has said yes or no: nothing else tells of a no.
struct Covering(Models);

impl Covering {
    fn new(models: Models) -> Self {
        models.covered.set(true);
        Self(models)
    }
}

impl Drop for Covering {
    fn drop(&mut self) {
        if self.0.scope.is_live() {
            self.0.covered.set(false);
        }
    }
}

/// How the last download or delete ended, if there is something to say.
#[derive(Debug, Clone, PartialEq)]
enum Notice {
    Cancelled,
    DownloadFailed(String),
    SomeFailed {
        count: usize,
        name: String,
        detail: String,
    },
    DeleteFailed {
        name: String,
        detail: String,
    },
}

impl Models {
    pub fn view(self) -> AnyElement {
        // A key bound here is taken from a dialog over the library too, so it is bound only while
        // there is none. The search box has the focus from the start: `Always` is for that.
        effect(move || {
            if !self.covered.get() {
                let options = KeyOptions {
                    when: When::Always,
                    ..KeyOptions::default()
                };
                on_key_with("escape", options, move |_| self.emit(ModelsEvent::Back));
            }
        });
        let screen = view().flex_1().min_h_0().items_center().child(
            view()
                .w_full()
                .max_w(rem(88.0))
                .flex_1()
                .min_h_0()
                .child(self.top())
                .child(
                    view()
                        .flex_1()
                        .min_h_0()
                        .mx_6()
                        .mb_4()
                        .border_1()
                        .border_color(|| theme().border)
                        .rounded(|| theme().radius)
                        .overflow_hidden()
                        .child(self.table()),
                )
                .child(self.footer()),
        );
        #[cfg(debug_assertions)]
        let screen = screen.children(self.host_bar());
        screen.into_element()
    }
}
