use super::*;

impl JobView {
    pub fn new(
        engine: Arc<Engine>,
        options: JobOptions,
        use_gpu: bool,
        gpu_limit_pct: u32,
        activity: Entity<Activity>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let preset_select =
            cx.new(|cx| SelectState::new(Vec::<SharedString>::new(), None, window, cx));
        let url = cx
            .new(|cx| InputState::new(window, cx).placeholder("https://www.youtube.com/watch?v=…"));
        let inst_url = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("job.source.inst_url_placeholder").into_owned())
        });
        let song_select =
            cx.new(|cx| SelectState::new(Vec::<SharedString>::new(), None, window, cx));
        let bpm = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(format_bpm(options.bpm))
                .min(0.)
                .max(MAX_BPM)
                .step(1.)
        });
        let lyric_text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(4, 8)
                .placeholder(t!("job.lyric.placeholder").into_owned())
        });
        let voices = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(MAX_HARMONY_VOICES as f32)
                .step(1.)
                .default_value(options.harmony_voices as f32)
        });
        let quantize = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(MAX_QUANTIZE as f32)
                .step(0.1)
                .default_value(options.quantize as f32)
        });
        let mmo_gain = cx.new(|_| {
            SliderState::new()
                .min(MIN_MMO_GAIN_DB as f32)
                .max(MAX_MMO_GAIN_DB as f32)
                .step(0.5)
                .default_value(options.mmo_backing_gain_db as f32)
        });
        let gpu_limit = cx.new(|_| {
            SliderState::new()
                .min(MIN_GPU_LIMIT_PCT as f32)
                .max(MAX_GPU_LIMIT_PCT as f32)
                .step(5.)
                .default_value(gpu_limit_pct as f32)
        });

        let mut subscriptions = vec![
            cx.subscribe_in(
                &url,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        this.source_error = None;
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.start(window, cx),
                    _ => {}
                },
            ),
            cx.subscribe_in(&bpm, window, |this, state, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change | InputEvent::Blur) {
                    let bpm = parse_bpm(&state.read(cx).value());
                    this.update_options(cx, |o| o.bpm = bpm);
                }
            }),
            cx.subscribe(&voices, |this, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                let voices = value.start().round().max(0.0) as u32;
                this.update_options(cx, |o| o.harmony_voices = voices);
            }),
            cx.subscribe(&quantize, |this, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                let q = (f64::from(value.start()) * 10.0).round() / 10.0;
                this.update_options(cx, |o| o.quantize = q);
            }),
            cx.subscribe(&mmo_gain, |this, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                let db = (f64::from(value.start()) * 2.0).round() / 2.0;
                this.update_options(cx, |o| o.mmo_backing_gain_db = db);
            }),
            cx.subscribe(&gpu_limit, |this, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                let pct =
                    (value.start().round() as u32).clamp(MIN_GPU_LIMIT_PCT, MAX_GPU_LIMIT_PCT);
                this.set_compute(this.job.use_gpu, pct, cx);
            }),
            cx.subscribe_in(
                &song_select,
                window,
                |this, _, event: &SelectEvent<Vec<SharedString>>, _, cx| {
                    let SelectEvent::Confirm(_) = event;
                    this.source_error = None;
                    cx.notify();
                },
            ),
            cx.observe(&lyric_text, |this, _, cx| {
                if this.job.options.lyric_enabled && !this.job.options.effective_main_midi() {
                    cx.notify();
                }
            }),
            cx.observe_in(&activity, window, |this, activity, _, cx| {
                let revision = activity.read(cx).models_revision();
                if revision != this.models_revision {
                    this.models_revision = revision;
                    this.refresh_models();
                }
                cx.notify();
            }),
        ];
        subscriptions.push(cx.subscribe_in(
            &preset_select,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, _, cx| {
                let SelectEvent::Confirm(Some(name)) = event else {
                    return;
                };
                let name = name.to_string();
                this.update_options(cx, |o| o.load_preset(&name));
            },
        ));
        let models_revision = activity.read(cx).models_revision();

        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut this = Self {
            engine,
            job: JobModel::new(options, use_gpu, gpu_limit_pct),
            url,
            inst_url,
            songs: Songs::Loading,
            song_select,
            bpm,
            lyric_text,
            voices,
            quantize,
            mmo_gain,
            gpu_limit,
            source_error: None,
            preset_select,
            _picker: None,
            activity,
            models_revision,
            failure: SharedString::default(),
            player: None,
            _player_events: None,
            deleting: false,
            show_detail: false,
            show_midi_drawer: false,
            show_lyric_drawer: false,
            show_job_models: false,
            focus,
            window: window.window_handle(),
            _job: None,
            _ticker: None,
            _songs_task: None,
            _subscriptions: subscriptions,
        };
        this.refresh_models();
        this.sync_preset_select(window, cx);
        this.load_songs(window, cx);
        this
    }

    /// The widgets' text, for the logic in `vopre_core::job`.
    pub(super) fn form(&self, cx: &App) -> JobForm {
        JobForm {
            url: self.url.read(cx).value().to_string(),
            inst_url: self.inst_url.read(cx).value().to_string(),
            lyrics: self.lyric_text.read(cx).value().to_string(),
            song: self
                .song_select
                .read(cx)
                .selected_value()
                .map(|name| name.to_string()),
        }
    }

    /// The run got into a new state: play the cue for its end and tell the shell whether a job
    /// is using models now.
    pub(super) fn on_run_changed(&mut self, cx: &mut Context<Self>) {
        let cue = match self.job.run() {
            Run::Done { .. } => Some(sound::Cue::Done),
            Run::Failed(err) => {
                self.failure = job_error_text(err);
                Some(sound::Cue::Failed)
            }
            _ => None,
        };
        if let Some(cue) = cue.filter(|_| self.job.options.sound) {
            sound::play(cue);
        }
        self.open_player(cx);
        let busy = self.is_busy();
        self.activity.update(cx, |a, cx| a.set_job_busy(busy, cx));
        cx.notify();
    }

    /// A player for the finished song, or none (which stops one that was playing).
    pub(super) fn open_player(&mut self, cx: &mut Context<Self>) {
        self.player = match self.job.run() {
            Run::Done { result, .. } => PlayerView::open(
                &result.preview,
                self.job.options.preview_volume,
                self.focus.clone(),
                cx,
            ),
            _ => None,
        };
        self._player_events = self.player.as_ref().map(|player| {
            cx.subscribe(player, |this, _, event: &PlayerEvent, cx| {
                let PlayerEvent::VolumeChanged(pct) = *event;
                this.update_options(cx, |o| o.preview_volume = pct);
            })
        });
    }

    /// Refill the preset menu from the saved presets and select the current one.
    pub(super) fn sync_preset_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let names: Vec<SharedString> = self
            .job
            .options
            .presets
            .iter()
            .map(|p| SharedString::from(p.name.clone()))
            .collect();
        let current = self.job.options.preset.clone().map(SharedString::from);
        self.preset_select.update(cx, |select, cx| {
            select.set_items(names, window, cx);
            match &current {
                Some(name) => select.set_selected_value(name, window, cx),
                None => select.set_selected_index(None, window, cx),
            }
        });
    }

    /// Give the keyboard back to this screen (after the model library closes).
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    // -- options ------------------------------------------------------------------------

    pub fn refresh_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.inst_url.update(cx, |input, cx| {
            input.set_placeholder(
                t!("job.source.inst_url_placeholder").into_owned(),
                window,
                cx,
            );
        });
        self.lyric_text.update(cx, |input, cx| {
            input.set_placeholder(t!("job.lyric.placeholder").into_owned(), window, cx);
        });
    }

    pub fn set_sound(&mut self, sound: bool, cx: &mut Context<Self>) {
        self.update_options(cx, |o| o.sound = sound);
    }

    pub(crate) fn mode(&self) -> JobMode {
        self.job.mode
    }

    pub(crate) fn set_default_output_dir(&mut self, dir: Option<PathBuf>, cx: &mut Context<Self>) {
        self.update_options(cx, |o| o.output_dir = dir);
    }

    pub(crate) fn set_mode(&mut self, mode: JobMode, cx: &mut Context<Self>) {
        if self.job.set_mode(mode) {
            cx.notify();
        }
    }

    pub fn set_compute(&mut self, use_gpu: bool, gpu_limit_pct: u32, cx: &mut Context<Self>) {
        if self.job.set_compute(use_gpu, gpu_limit_pct) {
            cx.emit(JobEvent::ComputeChanged {
                use_gpu,
                gpu_limit_pct: self.job.gpu_limit_pct,
            });
            cx.notify();
        }
    }

    pub fn sync_gpu_limit_slider(
        &mut self,
        gpu_limit_pct: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clamped = gpu_limit_pct.clamp(MIN_GPU_LIMIT_PCT, MAX_GPU_LIMIT_PCT);
        self.job.gpu_limit_pct = clamped;
        self.gpu_limit
            .update(cx, |s, cx| s.set_value(clamped as f32, window, cx));
        cx.notify();
    }

    pub(super) fn update_options(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut JobOptions),
    ) {
        if self.job.edit_options(edit) {
            cx.emit(JobEvent::OptionsChanged(Box::new(self.job.options.clone())));
            cx.notify();
        }
    }

    pub(super) fn refresh_models(&mut self) {
        self.job
            .refresh_models(self.engine.data(), &self.engine.catalog);
    }

    /// Why Start can't be pressed right now (shown next to the button).
    pub(super) fn start_blocker(&self, cx: &App) -> Option<SharedString> {
        let library_busy = self.activity.read(cx).is_library_busy();
        let text = match self.job.start_blocker(&self.engine.catalog, library_busy)? {
            StartBlocker::LibraryBusy => t!("job.blocked_by_library"),
            StartBlocker::NeedModel => t!("job.need_model"),
        };
        Some(text.into_owned().into())
    }

    pub(super) fn model_state(&self, id: &str) -> ModelState {
        self.models_state([&id.to_string()])
    }

    /// Installed when all of `ids` are, else what downloading the missing ones costs.
    pub(super) fn models_state<'a>(&self, ids: impl IntoIterator<Item = &'a String>) -> ModelState {
        let missing = self.job.missing_among(&self.engine.catalog, ids);
        if missing.ids.is_empty() {
            ModelState::Installed
        } else {
            ModelState::Download {
                bytes: missing.bytes,
            }
        }
    }

    // -- songs --------------------------------------------------------------------------

    pub(crate) fn load_songs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.songs = Songs::Loading;
        let sidecar = self.engine.sidecar.clone();
        self._songs_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = match sidecar.request::<SongsList>(&Empty {}) {
                Ok(pending) => pending.wait_async().await,
                Err(err) => Err(err),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(list) => {
                        let previous = this.song_select.read(cx).selected_value().cloned();
                        let names: Vec<SharedString> =
                            list.songs.iter().map(|s| s.name.clone().into()).collect();
                        let selected = previous
                            .and_then(|p| names.iter().position(|n| *n == p))
                            .or((!names.is_empty()).then_some(0));
                        this.song_select.update(cx, |select, cx| {
                            select.set_items(names, window, cx);
                            select.set_selected_index(
                                selected.map(|ix| IndexPath::default().row(ix)),
                                window,
                                cx,
                            );
                        });
                        this.songs = Songs::Loaded(list.songs);
                    }
                    Err(err) => this.songs = Songs::Failed(err.to_string().into()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    // -- source -------------------------------------------------------------------------

    pub(super) fn choose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t!("job.source.choose_prompt").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.source_error = this.job.pick_file(path).err().map(source_error_text);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn choose_output_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = t!("job.output_dir.pick_once_prompt");
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(prompt.into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.job.output_dir_override = Some(path);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn choose_inst_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t!("job.source.inst_prompt").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.source_error = this.job.pick_inst_file(path).err().map(source_error_text);
                cx.notify();
            });
        })
        .detach();
    }

    // -- running ------------------------------------------------------------------------

    pub(crate) fn is_busy(&self) -> bool {
        self.job.is_busy()
    }

    pub(super) fn start(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() || self.deleting || self.start_blocker(cx).is_some() {
            return;
        }
        let form = self.form(cx);
        let params = match self.job.checked_params(&self.engine.catalog, &form) {
            Ok(params) => params,
            Err(err) => {
                self.source_error = Some(source_error_text(err));
                cx.notify();
                return;
            }
        };
        self.refresh_models();
        let missing = self.job.required_missing(&self.engine.catalog, &form).ids;
        if missing.is_empty() {
            self.run_job(params, false, cx);
        } else {
            self.download_then_run(missing, params, cx);
        }
    }

    fn download_then_run(
        &mut self,
        ids: Vec<String>,
        params: JobRunParams,
        cx: &mut Context<Self>,
    ) {
        let cancel = self.job.begin_download(ids.clone());
        self.on_run_changed(cx);
        let data = self.engine.data().clone();
        let catalog = self.engine.catalog.clone();
        self._job = Some(work::run_with_progress(
            cx,
            move |report| Engine::download(&data, &catalog, &ids, &cancel, report),
            |this: &mut Self, batch, cx| {
                this.job.on_download_progress(batch);
                cx.notify();
            },
            move |this, result, cx| {
                this.refresh_models();
                // The library shows what is installed too.
                this.activity.update(cx, |a, cx| a.models_changed(cx));
                match result {
                    Ok(()) => this.run_job(params, true, cx),
                    Err(err) => {
                        this.job.download_failed(err);
                        this.on_run_changed(cx);
                    }
                }
            },
        ));
    }

    fn run_job(&mut self, params: JobRunParams, after_download: bool, cx: &mut Context<Self>) {
        let pending = match self.engine.sidecar.request::<JobRun>(&params) {
            Ok(pending) => pending,
            Err(err) => {
                self.job.request_failed(&err);
                self.on_run_changed(cx);
                return;
            }
        };
        self.job.begin_run(pending.id(), &params, Instant::now());
        self.on_run_changed(cx);
        self.show_detail = false;
        self._job = Some(cx.spawn(async move |this, cx| {
            let result = pending.wait_async().await;
            let _ = this.update(cx, |this, cx| {
                this.on_job_done(result, params, after_download, cx)
            });
        }));
        self._ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                // Also refreshes the elapsed time.
                let running = this.update(cx, |this, cx| {
                    let running = this.job.tick();
                    if running {
                        cx.notify();
                    }
                    running
                });
                if !running.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    fn on_job_done(
        &mut self,
        result: Result<JobResult, vopre_sidecar::Error>,
        params: JobRunParams,
        after_download: bool,
        cx: &mut Context<Self>,
    ) {
        self._ticker = None;
        let missing = self.job.finish_run(result, after_download, Instant::now());
        if let Some(missing) = missing {
            self.download_then_run(missing, params, cx);
            return;
        }
        self.on_run_changed(cx);
        if matches!(self.job.run(), Run::Done { .. }) {
            self.refresh_models();
            // A new song folder exists now; reload the list (it needs the window).
            let window = self.window;
            let this = cx.entity();
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| {
                    this.update(cx, |this, cx| this.load_songs(window, cx))
                });
            });
        }
    }

    pub(super) fn cancel(&mut self, cx: &mut Context<Self>) {
        match self.job.cancel() {
            Cancel::Nothing => return,
            Cancel::Download => {}
            Cancel::Request(id) => {
                if let Err(err) = self.engine.sidecar.cancel(id) {
                    log::warn!("cancel failed: {err}");
                }
            }
        }
        cx.notify();
    }

    pub fn on_progress(&mut self, progress: JobProgress, cx: &mut Context<Self>) {
        if self.job.on_progress(&progress, Instant::now()) {
            cx.notify();
        }
    }

    pub fn on_engine_exited(&mut self, cx: &mut Context<Self>) {
        if self.job.engine_exited() {
            self.on_run_changed(cx);
            self._job = None;
            self._ticker = None;
        }
    }

    pub(super) fn on_start_action(
        &mut self,
        _: &StartJob,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start(window, cx);
    }

    /// Space plays or pauses.
    pub(super) fn on_toggle_playback(
        &mut self,
        _: &TogglePlayback,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.player_key(window, cx, PlayerView::toggle);
    }

    /// Q.
    pub(super) fn on_previous_track(
        &mut self,
        _: &PreviousTrack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.player_key(window, cx, |player, cx| player.step_track(-1, cx));
    }

    /// E.
    pub(super) fn on_next_track(
        &mut self,
        _: &NextTrack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.player_key(window, cx, |player, cx| player.step_track(1, cx));
    }

    /// A or the left arrow.
    pub(super) fn on_seek_back(
        &mut self,
        _: &SeekBack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.player_key(window, cx, |player, cx| player.skip(false, cx));
    }

    /// D or the right arrow.
    pub(super) fn on_seek_forward(
        &mut self,
        _: &SeekForward,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.player_key(window, cx, |player, cx| player.skip(true, cx));
    }

    /// Give a key to the player, unless it is meant for a text box or a focused control.
    fn player_key(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut PlayerView, &mut Context<PlayerView>),
    ) {
        match &self.player {
            Some(player) if self.focus.is_focused(window) => player.update(cx, run),
            _ => cx.propagate(),
        }
    }

    pub(super) fn on_cancel_action(
        &mut self,
        _: &CancelJob,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel(cx);
    }
}
