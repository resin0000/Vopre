use super::*;

impl ModelsView {
    pub fn new(
        engine: Arc<Engine>,
        activity: Entity<Activity>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("models.search").into_owned()));
        let subscriptions = vec![
            cx.subscribe_in(&search, window, |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.library.filter.query = state.read(cx).value().to_string();
                    this.apply_filter(cx);
                }
            }),
            cx.observe(&activity, |this, activity, cx| {
                let revision = activity.read(cx).models_revision();
                if revision != this.models_revision {
                    this.models_revision = revision;
                    this.refresh_installed();
                }
                cx.notify();
            }),
        ];
        let models_revision = activity.read(cx).models_revision();

        let library = Library::new(engine.data(), &engine.catalog);
        cx.notify();
        Self {
            engine,
            activity,
            library,
            search,
            notice: None,
            models_revision,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            sizes_cancel: None,
            _sizes_task: None,
            _download_task: None,
            _delete_task: None,
            _subscriptions: subscriptions,
        }
    }

    // -- showing and hiding -------------------------------------------------------------

    /// The screen is shown; `step` pre-filters the list to the models of that step.
    pub fn show(&mut self, step: Option<SepStep>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(step) = step {
            self.library.filter.step = StepFilter::for_step(step);
            self.library.filter.installed_only = false;
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        self.refresh_installed();
        self.apply_filter(cx);
        self.start_size_lookup(cx);
        window.focus(&self.search.focus_handle(cx), cx);
    }

    /// The screen is hidden: stop looking up sizes (a download keeps going).
    pub fn hide(&mut self) {
        if let Some(cancel) = self.sizes_cancel.take() {
            cancel.cancel();
        }
        self._sizes_task = None;
    }

    // -- data ---------------------------------------------------------------------------

    pub(super) fn refresh_installed(&mut self) {
        self.library
            .refresh_installed(self.engine.data(), &self.engine.catalog);
    }

    /// Ask the servers for the sizes not known yet (in the background, cancelled on hide).
    pub(super) fn start_size_lookup(&mut self, cx: &mut Context<Self>) {
        if self._sizes_task.is_some() {
            return;
        }
        let ids = self.library.pending_sizes();
        if ids.is_empty() {
            return;
        }
        let cancel = CancelToken::new();
        self.sizes_cancel = Some(cancel.clone());
        let data = self.engine.data().clone();
        let catalog = self.engine.catalog.clone();
        self._sizes_task = Some(work::run_with_progress(
            cx,
            move |report| {
                let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
                let result =
                    vopre_env::model_sizes(&data, &catalog, &refs, &cancel, &mut |id, b| {
                        report((id.to_string(), b))
                    });
                (ids, result)
            },
            |this: &mut Self, batch, cx| {
                this.library.on_sizes(batch);
                cx.notify();
            },
            |this, (ids, result), cx| {
                this._sizes_task = None;
                this.sizes_cancel = None;
                this.library.finish_size_lookup(&ids, result);
                cx.notify();
            },
        ));
    }

    // -- filtering and selection --------------------------------------------------------

    pub fn refresh_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |input, cx| {
            input.set_placeholder(t!("models.search").into_owned(), window, cx);
        });
    }

    pub(super) fn toggle_sort(&mut self, by: SortBy, cx: &mut Context<Self>) {
        self.library.toggle_sort(by, &self.engine.catalog);
        cx.notify();
    }

    pub(super) fn apply_filter(&mut self, cx: &mut Context<Self>) {
        self.library.apply_filter(&self.engine.catalog);
        cx.notify();
    }

    pub(super) fn set_step(&mut self, step: StepFilter, cx: &mut Context<Self>) {
        self.library.filter.step = step;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.apply_filter(cx);
    }

    pub(super) fn clear_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.library.filter = Filter::default();
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.apply_filter(cx);
    }

    pub(super) fn toggle(&mut self, id: &str, checked: bool, cx: &mut Context<Self>) {
        self.library.select(id, checked);
        cx.notify();
    }

    /// Why downloading or deleting isn't possible right now.
    pub(super) fn blocked_reason(&self, cx: &App) -> Option<SharedString> {
        if self.activity.read(cx).is_job_busy() {
            Some(t!("models.blocked_by_job").into_owned().into())
        } else {
            None
        }
    }

    pub(super) fn can_modify(&self, cx: &App) -> bool {
        self.library
            .can_modify(self.activity.read(cx).is_job_busy())
    }

    pub(super) fn set_library_busy(&self, busy: bool, cx: &mut Context<Self>) {
        self.activity
            .update(cx, |a, cx| a.set_library_busy(busy, cx));
    }

    // -- download -----------------------------------------------------------------------

    pub(super) fn start_download(&mut self, cx: &mut Context<Self>) {
        let job_busy = self.activity.read(cx).is_job_busy();
        let Some((queue, cancel)) = self.library.begin_download(job_busy) else {
            return;
        };
        self.notice = None;
        self.set_library_busy(true, cx);
        let data = self.engine.data().clone();
        let catalog = self.engine.catalog.clone();
        self._download_task = Some(work::run_with_progress(
            cx,
            move |report: &mut dyn FnMut(DownloadEvent)| {
                library::download_queue(&data, &catalog, &queue, &cancel, report)
            },
            |this: &mut Self, batch, cx| this.on_download_events(batch, cx),
            |this, result, cx| this.on_download_done(result, cx),
        ));
        cx.notify();
    }

    pub(super) fn on_download_events(&mut self, batch: Vec<DownloadEvent>, cx: &mut Context<Self>) {
        if self.library.on_download_events(batch) {
            self.activity.update(cx, |a, cx| a.models_changed(cx));
        }
        cx.notify();
    }

    pub(super) fn on_download_done(
        &mut self,
        result: Result<(), vopre_env::Error>,
        cx: &mut Context<Self>,
    ) {
        let outcome = self.library.finish_download(result);
        self._download_task = None;
        self.refresh_installed();
        self.notice = match outcome {
            DownloadOutcome::Installed => None,
            DownloadOutcome::Cancelled => Some(Notice::Info(
                t!("models.download.cancelled").into_owned().into(),
            )),
            DownloadOutcome::Failed(detail) => Some(Notice::Error {
                title: t!("models.download.failed_title").into_owned().into(),
                detail: detail.into(),
            }),
            DownloadOutcome::SomeFailed {
                count,
                name,
                detail,
            } => Some(Notice::Error {
                title: t!("models.download.some_failed", count = count, name = name)
                    .into_owned()
                    .into(),
                detail: detail.into(),
            }),
        };
        self.set_library_busy(false, cx);
        self.activity.update(cx, |a, cx| a.models_changed(cx));
        cx.notify();
    }

    pub(super) fn cancel_download(&mut self, cx: &mut Context<Self>) {
        if let Some(download) = &self.library.download {
            download.cancel.cancel();
            cx.notify();
        }
    }

    // -- delete -------------------------------------------------------------------------

    pub(super) fn confirm_delete(
        &mut self,
        id: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_modify(cx) {
            return;
        }
        let name = self.library.display_name(&id).to_string();
        let size = match self.library.known_size(&id) {
            Some(bytes) => units::bytes(bytes),
            None => t!("models.size.unknown").into_owned(),
        };
        let preset = self
            .library
            .row(&id)
            .and_then(|r| r.presets.first().copied());
        let mut description = t!("models.delete.body", size = size).into_owned();
        if let Some(preset) = preset {
            description.push('\n');
            description.push_str(&t!(
                "models.delete.preset_note",
                preset = preset_label(preset)
            ));
        }
        let title = t!("models.delete.title", name = name).into_owned();
        let this = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let this = this.clone();
            let id = id.clone();
            alert
                .title(title.clone())
                .description(description.clone())
                .confirm()
                .ok_text(t!("models.delete.confirm").into_owned())
                .ok_variant(ButtonVariant::Danger)
                .cancel_text(t!("common.cancel").into_owned())
                .on_ok(move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.delete(id.to_string(), cx));
                    true
                })
        });
    }

    pub(super) fn delete(&mut self, id: String, cx: &mut Context<Self>) {
        let job_busy = self.activity.read(cx).is_job_busy();
        if !self.library.begin_delete(&id, job_busy) {
            return;
        }
        self.notice = None;
        self.set_library_busy(true, cx);
        let data = self.engine.data().clone();
        let catalog = self.engine.catalog.clone();
        let job = cx.background_executor().spawn({
            let id = id.clone();
            async move { vopre_env::delete_model(&data, &catalog, &id) }
        });
        self._delete_task = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.library.deleting = None;
                if let Err(err) = result {
                    this.notice = Some(Notice::Error {
                        title: t!(
                            "models.delete.failed",
                            name = this.library.display_name(&id)
                        )
                        .into_owned()
                        .into(),
                        detail: err.to_string().into(),
                    });
                }
                this.refresh_installed();
                this.set_library_busy(false, cx);
                this.activity.update(cx, |a, cx| a.models_changed(cx));
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn on_back(&mut self, _: &GoBack, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(ModelsEvent::Back);
    }
}
