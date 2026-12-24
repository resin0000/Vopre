//! What the page reads and how it is filtered and sorted.

use std::cell::RefCell;
use std::rc::Rc;

use nsh_core::prelude::*;
use vopre_core::closing::Work;
use vopre_core::installed::InstalledModels;
use vopre_core::library::{Library, SortBy};
use vopre_core::model_query::{Filter, StepFilter};
use vopre_core::units;
use vopre_env::CancelToken;
use vopre_protocol::SepStep;

use super::{Models, ModelsProps, Running};
use crate::services::work;
use crate::t;

impl Models {
    pub fn new(props: ModelsProps) -> Self {
        let ModelsProps {
            engine,
            activity,
            on_download_end,
        } = props;
        let running = Rc::<RefCell<Running>>::default();
        cleanup({
            let running = running.clone();
            move || {
                let running = running.take();
                for cancel in [running.sizes, running.download].into_iter().flatten() {
                    cancel.cancel();
                }
            }
        });
        let mut installed = InstalledModels::default();
        installed.refresh(engine.data(), &engine.catalog);
        let this = Self {
            scope: Owner::current(),
            library: stored(Rc::new(RefCell::new(Library::new(
                engine.data(),
                &engine.catalog,
            )))),
            engine: stored(engine),
            activity,
            on_download_end: stored(on_download_end),
            changed: signal(0),
            installed: signal(installed.modules),
            installed_scan: stored(None),
            delete_failed: signal(None),
            list: element_ref(),
            scrolled: stored(px(0.0)),
            wide: signal(true),
            size_lookup: stored(None),
            running: stored(running),
        };
        let seen = stored(untracked(|| activity.models_revision()));
        effect(move || {
            let revision = activity.models_revision();
            if seen.replace(revision) != revision {
                untracked(|| this.refresh_installed());
            }
        });
        this
    }

    // -- showing and hiding -------------------------------------------------------------

    /// The page is about to show: read what is installed, look up sizes, focus the search box.
    /// `step` first filters the list to the models of that step.
    pub fn show(self, step: Option<SepStep>) {
        if let Some(step) = step {
            self.change(|library| {
                library.filter.step = StepFilter::for_step(step);
                library.filter.installed_only = false;
            });
            self.scroll_to_top();
        }
        self.refresh_installed();
        self.apply_filter();
        self.start_size_lookup();
        // The search box takes the focus as the view is made.
    }

    /// Another page shows: stop looking up sizes. A download keeps going.
    pub fn hide(self) {
        if let Some(cancel) = self.running.with(|r| r.borrow_mut().sizes.take()) {
            cancel.cancel();
        }
        if let Some(lookup) = self.size_lookup.replace(None) {
            lookup.cancel();
        }
    }

    /// How many models are installed, of how many, and what they take. Tracked.
    pub fn count_text(self) -> String {
        let total = self.engine.with(|engine| engine.catalog.models.len());
        self.installed.with(|all| {
            t!(
                "models.count",
                installed = all.len(),
                total = total,
                size = units::bytes(all.iter().map(|one| one.bytes).sum())
            )
        })
    }

    /// What closing the app would cut short. Tracked.
    pub fn unfinished(self) -> Option<Work> {
        self.read(Library::unfinished)
    }

    // -- data ---------------------------------------------------------------------------

    /// Look at the library's state. Tracked.
    pub fn read<R>(self, f: impl FnOnce(&Library) -> R) -> R {
        self.changed.get();
        let library = self.library.get();
        let library = library.borrow();
        f(&library)
    }

    /// Change the library's state. `f` must not read or change it through `self`.
    pub(super) fn change<R>(self, f: impl FnOnce(&mut Library) -> R) -> R {
        let library = self.library.get();
        let result = f(&mut library.borrow_mut());
        self.changed.update(|n| *n += 1);
        result
    }

    pub(super) fn refresh_installed(self) {
        let engine = self.engine.get();
        self.change(|library| library.refresh_installed(engine.data(), &engine.catalog));
        let scan = work::run(
            self.scope,
            move || {
                let mut found = InstalledModels::default();
                found.refresh(engine.data(), &engine.catalog);
                found.modules
            },
            move |modules| self.installed.set(modules),
        );
        // An older scan must not arrive after a newer one.
        if let Some(old) = self.installed_scan.replace(Some(scan)) {
            old.cancel();
        }
    }

    /// Ask the servers for the sizes not known yet, until [`Models::hide`].
    fn start_size_lookup(self) {
        if self.size_lookup.with(|lookup| lookup.is_some()) {
            return;
        }
        let ids = untracked(|| self.read(Library::pending_sizes));
        if ids.is_empty() {
            return;
        }
        let cancel = CancelToken::new();
        self.running
            .with(|r| r.borrow_mut().sizes = Some(cancel.clone()));
        let engine = self.engine.get();
        let lookup = work::run_with_progress(
            self.scope,
            move |report| {
                let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
                let result = vopre_env::model_sizes(
                    engine.data(),
                    &engine.catalog,
                    &refs,
                    &cancel,
                    &mut |id, bytes| report((id.to_owned(), bytes)),
                );
                (ids, result)
            },
            move |batch| self.change(|library| library.on_sizes(batch)),
            move |(ids, result)| {
                self.size_lookup.replace(None);
                self.running.with(|r| r.borrow_mut().sizes = None);
                self.change(|library| library.finish_size_lookup(&ids, result));
            },
        );
        self.size_lookup.replace(Some(lookup));
    }

    // -- filter and order ---------------------------------------------------------------

    fn apply_filter(self) {
        let engine = self.engine.get();
        self.change(|library| library.apply_filter(&engine.catalog));
    }

    fn change_filter(self, change: impl FnOnce(&mut Filter)) {
        let engine = self.engine.get();
        self.change(|library| {
            change(&mut library.filter);
            library.apply_filter(&engine.catalog);
        });
    }

    pub(super) fn set_query(self, query: &str) {
        self.change_filter(|filter| filter.query = query.to_owned());
    }

    pub(super) fn set_step(self, step: StepFilter) {
        self.scroll_to_top();
        self.change_filter(|filter| filter.step = step);
    }

    pub(super) fn set_installed_only(self, only: bool) {
        self.change_filter(|filter| filter.installed_only = only);
    }

    pub(super) fn clear_filters(self) {
        self.change_filter(|filter| *filter = Filter::default());
    }

    pub(super) fn sort_by(self, by: SortBy) {
        if untracked(|| self.read(order)).0 != by {
            let engine = self.engine.get();
            self.scroll_to_top();
            self.change(|library| library.toggle_sort(by, &engine.catalog));
        }
    }

    pub(super) fn reverse_order(self) {
        self.scroll_to_top();
        self.change(|library| {
            let (by, descending) = order(library);
            library.sort = Some((by, !descending));
        });
        self.apply_filter();
    }

    fn scroll_to_top(self) {
        self.scrolled.replace(px(0.0));
        self.list.scroll_to_offset(px(0.0), false);
    }
}

/// What the list is sorted by, and whether from the end. The order of the catalog is by score, best
/// first.
pub(super) fn order(library: &Library) -> (SortBy, bool) {
    library.sort.unwrap_or((SortBy::Sdr, true))
}
