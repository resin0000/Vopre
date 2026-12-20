use super::*;

impl ModelsView {
    pub fn new(
        engine: Arc<Engine>,
        activity: Entity<Activity>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let catalog = &engine.catalog;
        let mut list: Vec<_> = catalog
            .separators
            .iter()
            .map(|(id, info)| (id.as_str(), info))
            .collect();
        list.sort_by(|a, b| list_order(*a, *b));
        let rows = list
            .into_iter()
            .map(|(id, info)| Row {
                id: id.to_string().into(),
                name: info.name.clone().into(),
                arch: info.arch.clone().into(),
                stems: info.stems.join(", ").into(),
                sdr: vocals_sdr(info),
                presets: [SepMode::Fast, SepMode::Balanced, SepMode::Quality]
                    .into_iter()
                    .filter(|m| {
                        catalog
                            .sep_modes
                            .get(m.as_str())
                            .is_some_and(|ids| ids.iter().any(|x| x == id))
                            || catalog
                                .dereverb_tiers
                                .get(m.as_str())
                                .is_some_and(|tier| tier.values().any(|x| x == id))
                    })
                    .collect(),
            })
            .collect();

        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("models.search").into_owned()));
        let subscriptions = vec![
            cx.subscribe_in(&search, window, |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.filter.query = state.read(cx).value().to_string();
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

        let mut this = Self {
            engine,
            activity,
            rows,
            visible: Vec::new(),
            sort: None,
            search,
            filter: Filter::default(),
            installed: HashSet::new(),
            sizes: HashMap::new(),
            selected: BTreeSet::new(),
            failed: BTreeMap::new(),
            download: None,
            deleting: None,
            notice: None,
            models_revision,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            sizes_cancel: None,
            _sizes_task: None,
            _download_task: None,
            _delete_task: None,
            _subscriptions: subscriptions,
        };
        this.refresh_installed();
        this.load_known_sizes();
        this.apply_filter(cx);
        this
    }

    // -- showing and hiding -------------------------------------------------------------

    /// The screen is shown; `step` pre-filters the list to the models of that step.
    pub fn show(&mut self, step: Option<SepStep>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(step) = step {
            self.filter.step = StepFilter::for_step(step);
            self.filter.installed_only = false;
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

    pub(super) fn all_ids(&self) -> Vec<&str> {
        self.rows.iter().map(|r| r.id.as_ref()).collect()
    }

    pub(super) fn refresh_installed(&mut self) {
        let ids = self.all_ids();
        let missing: HashSet<&str> =
            vopre_env::missing_models(self.engine.data(), &self.engine.catalog, &ids)
                .into_iter()
                .collect();
        self.installed = ids
            .into_iter()
            .filter(|id| !missing.contains(id))
            .map(str::to_string)
            .collect();
        // Installed models can't be selected for download.
        let installed = &self.installed;
        self.selected.retain(|id| !installed.contains(id));
        if self.filter.installed_only {
            self.visible = self.filter_rows();
        }
    }

    pub(super) fn load_known_sizes(&mut self) {
        let ids = self.all_ids();
        let known = vopre_env::known_sizes(self.engine.data(), &self.engine.catalog, &ids);
        self.sizes = self
            .rows
            .iter()
            .map(|r| {
                let size = known
                    .get(r.id.as_ref())
                    .map_or(Size::Pending, |b| Size::Known(*b));
                (r.id.to_string(), size)
            })
            .collect();
    }

    /// Ask the servers for the sizes not known yet (in the background, cancelled on hide).
    pub(super) fn start_size_lookup(&mut self, cx: &mut Context<Self>) {
        if self._sizes_task.is_some() {
            return;
        }
        let ids: Vec<String> = self
            .sizes
            .iter()
            .filter(|(_, s)| **s == Size::Pending)
            .map(|(id, _)| id.clone())
            .collect();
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
                for (id, bytes) in batch {
                    this.sizes.insert(id, Size::Known(bytes));
                }
                cx.notify();
            },
            |this, (ids, result), cx| {
                this._sizes_task = None;
                this.sizes_cancel = None;
                match result {
                    Err(vopre_env::Error::Cancelled) => {}
                    other => {
                        if let Err(err) = other {
                            log::warn!("model sizes: {err}");
                        }
                        for id in ids {
                            if let Some(s @ Size::Pending) = this.sizes.get_mut(&id) {
                                *s = Size::Unknown;
                            }
                        }
                    }
                }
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

    pub(super) fn filter_rows(&self) -> Vec<usize> {
        let catalog = &self.engine.catalog;
        let mut indices: Vec<usize> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                catalog.separators.get(row.id.as_ref()).is_some_and(|info| {
                    self.filter
                        .accepts(&row.id, info, self.installed.contains(row.id.as_ref()))
                })
            })
            .map(|(ix, _)| ix)
            .collect();
        if let Some((by, descending)) = self.sort {
            indices.sort_by(|&ia, &ib| {
                let ra = &self.rows[ia];
                let rb = &self.rows[ib];
                let a = &catalog.separators[ra.id.as_ref()];
                let b = &catalog.separators[rb.id.as_ref()];
                let ord = match by {
                    SortBy::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                    SortBy::Arch => a.arch.cmp(&b.arch),
                    SortBy::Stems => a.stems.join(", ").cmp(&b.stems.join(", ")),
                    SortBy::Sdr => match (
                        crate::model_query::vocals_sdr(a),
                        crate::model_query::vocals_sdr(b),
                    ) {
                        (Some(x), Some(y)) => x.total_cmp(&y),
                        (Some(_), None) => return std::cmp::Ordering::Less,
                        (None, Some(_)) => return std::cmp::Ordering::Greater,
                        (None, None) => std::cmp::Ordering::Equal,
                    },
                    SortBy::Size => {
                        let sa = match self.sizes.get(ra.id.as_ref()) {
                            Some(Size::Known(n)) => Some(*n),
                            _ => None,
                        };
                        let sb = match self.sizes.get(rb.id.as_ref()) {
                            Some(Size::Known(n)) => Some(*n),
                            _ => None,
                        };
                        match (sa, sb) {
                            (Some(x), Some(y)) => x.cmp(&y),
                            (Some(_), None) => return std::cmp::Ordering::Less,
                            (None, Some(_)) => return std::cmp::Ordering::Greater,
                            (None, None) => std::cmp::Ordering::Equal,
                        }
                    }
                    SortBy::Status => {
                        let ia_inst = self.installed.contains(ra.id.as_ref());
                        let ib_inst = self.installed.contains(rb.id.as_ref());
                        ib_inst.cmp(&ia_inst)
                    }
                };
                if descending { ord.reverse() } else { ord }
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
        }
        indices
    }

    pub(super) fn toggle_sort(&mut self, by: SortBy, cx: &mut Context<Self>) {
        self.sort = Some(match self.sort {
            Some((current, desc)) if current == by => (by, !desc),
            _ => (by, by.default_descending()),
        });
        self.apply_filter(cx);
    }

    pub(super) fn apply_filter(&mut self, cx: &mut Context<Self>) {
        self.visible = self.filter_rows();
        cx.notify();
    }

    pub(super) fn set_step(&mut self, step: StepFilter, cx: &mut Context<Self>) {
        self.filter.step = step;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.apply_filter(cx);
    }

    pub(super) fn clear_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter = Filter::default();
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.apply_filter(cx);
    }

    pub(super) fn toggle(&mut self, id: &str, checked: bool, cx: &mut Context<Self>) {
        if checked {
            self.selected.insert(id.to_string());
        } else {
            self.selected.remove(id);
        }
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
        self.blocked_reason(cx).is_none() && self.download.is_none() && self.deleting.is_none()
    }

    pub(super) fn set_library_busy(&self, busy: bool, cx: &mut Context<Self>) {
        self.activity
            .update(cx, |a, cx| a.set_library_busy(busy, cx));
    }

    // -- download -----------------------------------------------------------------------

    pub(super) fn start_download(&mut self, cx: &mut Context<Self>) {
        if !self.can_modify(cx) || self.selected.is_empty() {
            return;
        }
        // In list order, so the progress follows what the user sees.
        let queue: Vec<String> = self
            .rows
            .iter()
            .filter(|r| self.selected.contains(r.id.as_ref()))
            .map(|r| r.id.to_string())
            .collect();
        let total = selection_total(&queue, &self.sizes);
        let cancel = CancelToken::new();
        self.download = Some(Download {
            queue: queue.clone(),
            processed: 0,
            current: None,
            tally: ByteTally::default(),
            total_bytes: (total.unknown == 0).then_some(total.bytes),
            cancel: cancel.clone(),
        });
        self.failed.clear();
        self.notice = None;
        self.set_library_busy(true, cx);
        let data = self.engine.data().clone();
        let catalog = self.engine.catalog.clone();
        self._download_task = Some(work::run_with_progress(
            cx,
            move |report: &mut dyn FnMut(DownloadEvent)| {
                for id in &queue {
                    if cancel.is_cancelled() {
                        return Err(vopre_env::Error::Cancelled);
                    }
                    report(DownloadEvent::Started(id.clone()));
                    let result =
                        vopre_env::download_models(&data, &catalog, &[id], &cancel, &mut |p| {
                            if let EnvProgress::Download { done, total, .. } = p {
                                report(DownloadEvent::Bytes { done, total });
                            }
                        });
                    match result {
                        Ok(()) => report(DownloadEvent::Installed(id.clone())),
                        Err(vopre_env::Error::Cancelled) => {
                            return Err(vopre_env::Error::Cancelled);
                        }
                        Err(err) => report(DownloadEvent::Failed(id.clone(), err.to_string())),
                    }
                }
                Ok(())
            },
            |this: &mut Self, batch, cx| this.on_download_events(batch, cx),
            |this, result, cx| this.on_download_done(result, cx),
        ));
        cx.notify();
    }

    pub(super) fn on_download_events(&mut self, batch: Vec<DownloadEvent>, cx: &mut Context<Self>) {
        let mut changed = false;
        for event in batch {
            let size = |id: &str| match self.sizes.get(id) {
                Some(Size::Known(b)) => Some(*b),
                _ => None,
            };
            let Some(download) = &mut self.download else {
                return;
            };
            match event {
                DownloadEvent::Started(id) => download.current = Some(id),
                DownloadEvent::Bytes { done, total } => {
                    download.tally.on_file_progress(done, total)
                }
                DownloadEvent::Installed(id) => {
                    download.tally.finish_model(size(&id));
                    download.processed += 1;
                    download.current = None;
                    self.selected.remove(&id);
                    self.installed.insert(id);
                    changed = true;
                }
                DownloadEvent::Failed(id, err) => {
                    download.tally.finish_model(None);
                    download.processed += 1;
                    download.current = None;
                    self.failed.insert(id, err.into());
                }
            }
        }
        if changed {
            self.activity.update(cx, |a, cx| a.models_changed(cx));
        }
        cx.notify();
    }

    pub(super) fn on_download_done(
        &mut self,
        result: Result<(), vopre_env::Error>,
        cx: &mut Context<Self>,
    ) {
        self.download = None;
        self._download_task = None;
        self.refresh_installed();
        self.notice = match result {
            Err(vopre_env::Error::Cancelled) => Some(Notice::Info(
                t!("models.download.cancelled").into_owned().into(),
            )),
            Err(err) => Some(Notice::Error {
                title: t!("models.download.failed_title").into_owned().into(),
                detail: err.to_string().into(),
            }),
            Ok(()) => self.failed.iter().next().map(|(id, err)| Notice::Error {
                title: t!(
                    "models.download.some_failed",
                    count = self.failed.len(),
                    name = self.display_name(id)
                )
                .into_owned()
                .into(),
                detail: err.clone(),
            }),
        };
        self.set_library_busy(false, cx);
        self.activity.update(cx, |a, cx| a.models_changed(cx));
        cx.notify();
    }

    pub(super) fn cancel_download(&mut self, cx: &mut Context<Self>) {
        if let Some(download) = &self.download {
            download.cancel.cancel();
            cx.notify();
        }
    }

    // -- delete -------------------------------------------------------------------------

    pub(super) fn display_name(&self, id: &str) -> SharedString {
        self.rows
            .iter()
            .find(|r| r.id.as_ref() == id)
            .map(|r| r.name.clone())
            .unwrap_or_else(|| id.to_string().into())
    }

    pub(super) fn confirm_delete(
        &mut self,
        id: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_modify(cx) {
            return;
        }
        let name = self.display_name(&id);
        let size = match self.sizes.get(id.as_ref()) {
            Some(Size::Known(b)) => units::bytes(*b),
            _ => t!("models.size.unknown").into_owned(),
        };
        let presets = self
            .rows
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.presets.clone())
            .unwrap_or_default();
        let mut description = t!("models.delete.body", size = size).into_owned();
        if let Some(preset) = presets.first() {
            description.push('\n');
            description.push_str(&t!(
                "models.delete.preset_note",
                preset = preset_label(*preset)
            ));
        }
        let title = t!("models.delete.title", name = name.as_ref()).into_owned();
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
        if !self.can_modify(cx) {
            return;
        }
        self.deleting = Some(id.clone());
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
                this.deleting = None;
                if let Err(err) = result {
                    this.notice = Some(Notice::Error {
                        title: t!(
                            "models.delete.failed",
                            name = this.display_name(&id).as_ref()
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
