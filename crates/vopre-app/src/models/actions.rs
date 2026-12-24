//! What the library does: size lookups, filtering, downloads and deletes.

use std::cell::RefCell;
use std::rc::Rc;

use nsh_core::prelude::*;
use vopre_core::closing::Work;
use vopre_core::library::{self, DownloadEvent, DownloadOutcome, Library, SortBy};
use vopre_core::model_query::{Filter, StepFilter};
use vopre_core::units;
use vopre_env::CancelToken;
use vopre_protocol::SepStep;

use super::{Models, ModelsProps, Notice, Running};
use crate::services::work;
use crate::shared::preset_label;
use crate::t;
use crate::ui::{Confirm, confirm};

impl Models {
    pub fn new(props: ModelsProps) -> Self {
        let ModelsProps { engine, activity } = props;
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
        let this = Self {
            scope: Owner::current(),
            library: stored(Rc::new(RefCell::new(Library::new(
                engine.data(),
                &engine.catalog,
            )))),
            engine: stored(engine),
            activity,
            changed: signal(0),
            notice: signal(None),
            list: element_ref(),
            scrolled: stored(px(0.0)),
            stems_fit: signal(true),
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

    /// How many models are installed, of how many. Tracked.
    pub fn count_text(self) -> String {
        let (installed, total) = self.read(|l| (l.installed.len(), l.rows.len()));
        t!("models.count", installed = installed, total = total)
    }

    /// What closing the app would cut short. Tracked.
    pub fn unfinished(self) -> Option<Work> {
        self.read(Library::unfinished)
    }

    // -- data ---------------------------------------------------------------------------

    /// Look at the library's state. Tracked.
    pub(super) fn read<R>(self, f: impl FnOnce(&Library) -> R) -> R {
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

    fn refresh_installed(self) {
        let engine = self.engine.get();
        self.change(|library| library.refresh_installed(engine.data(), &engine.catalog));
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

    // -- filtering and selection --------------------------------------------------------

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

    pub(super) fn toggle_sort(self, by: SortBy) {
        let engine = self.engine.get();
        self.change(|library| library.toggle_sort(by, &engine.catalog));
    }

    fn scroll_to_top(self) {
        self.scrolled.replace(px(0.0));
        self.list.scroll_to_offset(px(0.0), false);
    }

    /// Whether downloading and deleting are possible now. Tracked.
    pub(super) fn can_modify(self) -> bool {
        let job_busy = self.activity.is_job_busy();
        self.read(|library| library.can_modify(job_busy))
    }

    // -- download -----------------------------------------------------------------------

    pub(super) fn start_download(self) {
        let job_busy = untracked(|| self.activity.is_job_busy());
        let Some((queue, cancel)) = self.change(|library| library.begin_download(job_busy)) else {
            return;
        };
        self.notice.set(None);
        self.activity.set_library_busy(true);
        self.running
            .with(|r| r.borrow_mut().download = Some(cancel.clone()));
        let engine = self.engine.get();
        work::run_with_progress(
            self.scope,
            move |report: &mut dyn FnMut(DownloadEvent)| {
                library::download_queue(engine.data(), &engine.catalog, &queue, &cancel, report)
            },
            move |batch| {
                if self.change(|library| library.on_download_events(batch)) {
                    self.activity.models_changed();
                }
            },
            move |result| self.on_download_done(result),
        );
    }

    fn on_download_done(self, result: Result<(), vopre_env::Error>) {
        self.running.with(|r| r.borrow_mut().download = None);
        let outcome = self.change(|library| library.finish_download(result));
        self.notice.set(match outcome {
            DownloadOutcome::Installed => None,
            DownloadOutcome::Cancelled => Some(Notice::Cancelled),
            DownloadOutcome::Failed(detail) => Some(Notice::DownloadFailed(detail)),
            DownloadOutcome::SomeFailed {
                count,
                name,
                detail,
            } => Some(Notice::SomeFailed {
                count,
                name,
                detail,
            }),
        });
        self.finish_modifying();
    }

    /// The models are free again. Everyone, this screen too, checks what is installed now.
    fn finish_modifying(self) {
        self.activity.set_library_busy(false);
        self.activity.models_changed();
    }

    pub(super) fn cancel_download(self) {
        self.change(|library| {
            if let Some(download) = &library.download {
                download.cancel.cancel();
            }
        });
    }

    // -- delete -------------------------------------------------------------------------

    pub(super) fn confirm_delete(self, id: String) {
        if !untracked(|| self.can_modify()) {
            return;
        }
        let (name, size, preset) = untracked(|| {
            self.read(|library| {
                let preset = library.row(&id).and_then(|r| r.presets.first().copied());
                (
                    library.display_name(&id).to_owned(),
                    library.known_size(&id),
                    preset,
                )
            })
        });
        let size = size.map_or_else(|| t!("models.size.unknown"), units::bytes);
        let mut body = t!("models.delete.body", size = size);
        if let Some(preset) = preset {
            body.push('\n');
            body.push_str(&t!(
                "models.delete.preset_note",
                preset = preset_label(preset)
            ));
        }
        confirm(
            self.scope,
            Confirm {
                title: t!("models.delete.title", name = name),
                body,
                action: t!("models.delete.confirm"),
                keep: None,
                danger: true,
            },
            move || self.delete(id),
        );
    }

    fn delete(self, id: String) {
        let job_busy = untracked(|| self.activity.is_job_busy());
        if !self.change(|library| library.begin_delete(&id, job_busy)) {
            return;
        }
        self.notice.set(None);
        self.activity.set_library_busy(true);
        let engine = self.engine.get();
        work::run(
            self.scope,
            move || {
                let result = vopre_env::delete_model(engine.data(), &engine.catalog, &id);
                (id, result)
            },
            move |(id, result)| {
                let name = self.change(|library| {
                    library.deleting = None;
                    library.display_name(&id).to_owned()
                });
                if let Err(err) = result {
                    self.notice.set(Some(Notice::DeleteFailed {
                        name,
                        detail: err.to_string(),
                    }));
                }
                self.finish_modifying();
            },
        );
    }
}
