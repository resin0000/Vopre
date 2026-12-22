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
                    let text = state.read(cx).value();
                    let value = text.trim().parse::<f64>().unwrap_or(0.0);
                    this.update_options(cx, |o| o.bpm = value.clamp(0.0, MAX_BPM));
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
                this.set_compute(this.use_gpu, pct, cx);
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
                if this.options.lyric_enabled && !this.options.effective_main_midi() {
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
            mode: JobMode::Separate,
            options,
            use_gpu,
            gpu_limit_pct,
            source_kind: SourceKind::Url,
            file: None,
            inst_file: None,
            output_dir_override: None,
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
            missing: HashSet::new(),
            known_sizes: BTreeMap::new(),
            preset_select,
            _picker: None,
            activity,
            models_revision,
            run: Run::Idle,
            player: None,
            _player_events: None,
            deleting: false,
            rotator: MessageRotator::default(),
            ticks: 0,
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

    /// Change the run state and tell the shell whether a job is using models now.
    pub(super) fn set_run(&mut self, run: Run, cx: &mut Context<Self>) {
        let cue = match run {
            Run::Done { .. } => Some(sound::Cue::Done),
            Run::Failed { .. } => Some(sound::Cue::Failed),
            _ => None,
        };
        if let Some(cue) = cue.filter(|_| self.options.sound) {
            sound::play(cue);
        }
        self.run = run;
        self.open_player(cx);
        let busy = self.is_busy();
        self.activity.update(cx, |a, cx| a.set_job_busy(busy, cx));
    }

    /// A player for the finished song, or none (which stops one that was playing).
    pub(super) fn open_player(&mut self, cx: &mut Context<Self>) {
        self.player = match &self.run {
            Run::Done { result, .. } => PlayerView::open(
                &result.preview,
                self.options.preview_volume,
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
            .options
            .presets
            .iter()
            .map(|p| SharedString::from(p.name.clone()))
            .collect();
        let current = self.options.preset.clone().map(SharedString::from);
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
        self.mode
    }

    pub(crate) fn set_default_output_dir(&mut self, dir: Option<PathBuf>, cx: &mut Context<Self>) {
        self.update_options(cx, |o| o.output_dir = dir);
    }

    pub(crate) fn set_mode(&mut self, mode: JobMode, cx: &mut Context<Self>) {
        if !self.is_busy() && self.mode != mode {
            self.mode = mode;
            cx.notify();
        }
    }

    pub fn set_compute(&mut self, use_gpu: bool, gpu_limit_pct: u32, cx: &mut Context<Self>) {
        let clamped = gpu_limit_pct.clamp(MIN_GPU_LIMIT_PCT, MAX_GPU_LIMIT_PCT);
        if self.use_gpu != use_gpu || self.gpu_limit_pct != clamped {
            self.use_gpu = use_gpu;
            self.gpu_limit_pct = clamped;
            cx.emit(JobEvent::ComputeChanged {
                use_gpu,
                gpu_limit_pct: clamped,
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
        self.gpu_limit_pct = clamped;
        self.gpu_limit
            .update(cx, |s, cx| s.set_value(clamped as f32, window, cx));
        cx.notify();
    }

    pub(super) fn update_options(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut JobOptions),
    ) {
        let before = self.options.clone();
        edit(&mut self.options);
        if self.options != before {
            cx.emit(JobEvent::OptionsChanged(Box::new(self.options.clone())));
            cx.notify();
        }
    }

    pub(super) fn refresh_models(&mut self) {
        let all: Vec<&str> = self
            .engine
            .catalog
            .models
            .keys()
            .map(String::as_str)
            .collect();
        self.missing = self.engine.missing(&all).into_iter().collect();
        self.known_sizes = vopre_env::known_sizes(self.engine.data(), &self.engine.catalog, &all);
    }

    /// Missing ids among `ids`, their download size in bytes, and how many have no size.
    pub(super) fn missing_among<'a>(
        &self,
        ids: impl IntoIterator<Item = &'a String>,
    ) -> (Vec<String>, u64, usize) {
        let missing: Vec<String> = ids
            .into_iter()
            .filter(|id| self.missing.contains(*id))
            .cloned()
            .collect();
        let (bytes, unknown) =
            engine::download_bytes(&self.engine.catalog, &missing, &self.known_sizes);
        (missing, bytes, unknown)
    }

    /// Why Start can't be pressed right now (shown next to the button).
    pub(super) fn start_blocker(&self, cx: &App) -> Option<SharedString> {
        if self.activity.read(cx).is_library_busy() {
            return Some(t!("job.blocked_by_library").into_owned().into());
        }
        let catalog = &self.engine.catalog;
        let sep_unset =
            self.source_kind != SourceKind::Song && self.options.sep_request(catalog).is_none();
        let derev_unset = self.mode == JobMode::Separate
            && self.options.effective_main_midi()
            && self.options.dereverb_request(catalog).is_none();
        if sep_unset || derev_unset {
            return Some(t!("job.need_model").into_owned().into());
        }
        None
    }

    /// The models the current options use, in download order (as `ModelCatalog::required_for`).
    pub(super) fn job_models(&self, cx: &App) -> Vec<(String, ModelRole)> {
        let catalog = &self.engine.catalog;
        let mut out: Vec<(String, ModelRole)> = Vec::new();
        let mut push = |id: &str, role: ModelRole| {
            if !out.iter().any(|(x, _)| x == id) {
                out.push((id.to_string(), role));
            }
        };
        if self.source_kind != SourceKind::Song {
            for step in [SepStep::Vocals, SepStep::Karaoke] {
                if let Some(id) = self.options.sep_model(catalog, step) {
                    push(id, ModelRole::Step(step));
                }
            }
        }
        let is_mmo = self.mode == JobMode::Mmo;
        let run_main = !is_mmo && self.options.effective_main_midi();
        let run_backing = !is_mmo && self.options.effective_backing_midi();
        if run_main && let Some(Some(id)) = self.options.dereverb_request(catalog) {
            push(&id, ModelRole::Step(SepStep::Dereverb));
        }
        if run_main {
            let game: GameSize = self.options.game().into();
            for id in catalog.game_sizes.get(game.as_str()).into_iter().flatten() {
                push(id, ModelRole::Transcription);
            }
        }
        if !is_mmo && self.options.lyric_enabled {
            // Without the main MIDI the lyrics are only saved as text: no alignment models,
            // just the Japanese reading model when romaji is asked for and lyrics are pasted.
            let has_text = !self.lyric_text.read(cx).value().trim().is_empty();
            let text_only_ja_romaji = !run_main
                && self.options.lyric_romanization
                && self.options.lyric_language == LyricLanguage::Ja
                && has_text;
            for id in catalog.lyric_required(self.options.lyric_language) {
                let role = match id {
                    "lyric:tifa" => ModelRole::LyricAlign,
                    "lyric:pinyin_asr" | "lyric:romaji_asr" => ModelRole::LyricAsr,
                    "lyric:kashi_g2p" => ModelRole::LyricG2p,
                    _ => ModelRole::LyricAlign,
                };
                if run_main || (text_only_ja_romaji && role == ModelRole::LyricG2p) {
                    push(id, role);
                }
            }
        }
        let any_midi = run_main || run_backing;
        for id in &catalog.shared {
            let include = match id.as_str() {
                "audio-separator:lists" => true,
                "dettato" => run_backing,
                _ => any_midi,
            };
            if !include {
                continue;
            }
            let role = match id.as_str() {
                "audio-separator:lists" => ModelRole::SepLists,
                "beat_this" => ModelRole::BeatDetection,
                "dettato" => ModelRole::HarmonyTranscription,
                _ => ModelRole::Shared,
            };
            push(id, role);
        }
        out
    }

    /// Models the current options need that aren't downloaded.
    pub(super) fn required_missing(&self, cx: &App) -> (Vec<String>, u64, usize) {
        let ids: Vec<String> = self.job_models(cx).into_iter().map(|(id, _)| id).collect();
        self.missing_among(&ids)
    }

    pub(super) fn model_state(&self, id: &str) -> ModelState {
        if !self.missing.contains(id) {
            return ModelState::Installed;
        }
        let (bytes, _) =
            engine::download_bytes(&self.engine.catalog, &[id.to_string()], &self.known_sizes);
        ModelState::Download { bytes }
    }

    /// Installed when all of `ids` are, else what downloading the missing ones costs.
    pub(super) fn models_state<'a>(&self, ids: impl IntoIterator<Item = &'a String>) -> ModelState {
        let (missing, bytes, _) = self.missing_among(ids);
        if missing.is_empty() {
            ModelState::Installed
        } else {
            ModelState::Download { bytes }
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

    pub(super) fn selected_song(&self, cx: &App) -> Option<SharedString> {
        self.song_select.read(cx).selected_value().cloned()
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
                if is_supported_audio(&path) {
                    this.file = Some(path);
                    this.source_error = None;
                } else {
                    this.source_error = Some(t!("job.source.unsupported").into_owned().into());
                }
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
                this.output_dir_override = Some(path);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn effective_output_dir(&self) -> Option<PathBuf> {
        self.output_dir_override
            .clone()
            .or_else(|| self.options.output_dir.clone())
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
                if is_supported_audio(&path) {
                    this.inst_file = Some(path);
                    this.source_error = None;
                } else {
                    this.source_error = Some(t!("job.source.unsupported").into_owned().into());
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The official instrumental's link: `None` when a file is picked or the box is empty.
    pub(super) fn inst_link(&self, cx: &App) -> Result<Option<String>, SharedString> {
        if self.inst_file.is_some() {
            return Ok(None);
        }
        let link = self.inst_url.read(cx).value().trim().to_string();
        if link.is_empty() {
            Ok(None)
        } else if is_web_link(&link) {
            Ok(Some(link))
        } else {
            Err(t!("job.source.inst_bad_url").into_owned().into())
        }
    }

    pub(super) fn source(&self, cx: &App) -> Result<Source, SharedString> {
        match self.source_kind {
            SourceKind::File => match &self.file {
                Some(path) if path.is_file() => Ok(Source::File(path.clone())),
                Some(_) => Err(t!("job.source.file_gone").into_owned().into()),
                None => Err(t!("job.source.need_file").into_owned().into()),
            },
            SourceKind::Url => {
                let url = self.url.read(cx).value().trim().to_string();
                if is_web_link(&url) {
                    Ok(Source::Url(url))
                } else if url.is_empty() {
                    Err(t!("job.source.need_url").into_owned().into())
                } else {
                    Err(t!("job.source.bad_url").into_owned().into())
                }
            }
            SourceKind::Song => self
                .selected_song(cx)
                .map(|name| Source::Song(name.to_string()))
                .ok_or_else(|| t!("job.source.need_song").into_owned().into()),
        }
    }

    // -- running ------------------------------------------------------------------------

    pub(crate) fn is_busy(&self) -> bool {
        matches!(self.run, Run::Downloading { .. } | Run::Running { .. })
    }

    pub(super) fn params(&self, source: Source, cx: &App) -> JobRunParams {
        let o = &self.options;
        // Start is blocked while a Custom step has no model, except when redoing MIDI,
        // which doesn't separate at all.
        let (sep_mode, custom_sep) = o
            .sep_request(&self.engine.catalog)
            .unwrap_or((SepMode::Fast, None));
        let (inst_file, inst_url) = match &source {
            Source::Url(_) | Source::File(_) => {
                (self.inst_file.clone(), self.inst_link(cx).ok().flatten())
            }
            Source::Song(_) => (None, None),
        };
        let output_dir = match &source {
            Source::Url(_) | Source::File(_) => self.effective_output_dir(),
            Source::Song(_) => None,
        };
        let is_mmo = self.mode == JobMode::Mmo;
        let run_main = !is_mmo && o.effective_main_midi();
        let run_backing = !is_mmo && o.effective_backing_midi();
        // Lyrics also go without MIDI (then only 08_Lyrics.txt is written).
        let lyric = (!is_mmo && o.lyric_enabled).then(|| LyricSettings {
            enabled: true,
            language: o.lyric_language,
            include_romanization: o.lyric_romanization,
            reference_lyrics: self.lyric_text.read(cx).value().to_string(),
        });
        JobRunParams {
            mode: self.mode,
            // Matching cached stems are always reused (the sidecar checks source and models).
            reuse_stem_cache: true,
            keep_video: o.keep_video && matches!(source, Source::Url(_)),
            sep_mode,
            custom_sep,
            // Start is blocked while de-reverb is on with no model.
            dereverb: if run_main {
                o.dereverb_request(&self.engine.catalog).flatten()
            } else {
                None
            },
            run_main_midi: run_main,
            run_backing_midi: run_backing,
            mmo_backing_gain_db: o.mmo_backing_gain_db,
            mmo_format: o.mmo_format,
            use_gpu: self.use_gpu,
            gpu_limit_pct: self.gpu_limit_pct,
            inst_file,
            inst_url,
            output_dir,
            lyric,
            midi: MidiSettings {
                game_model_size: o.game().into(),
                auto_backing_voices: o.auto_harmony,
                backing_voices: o.harmony_voices,
                manual_bpm: o.bpm,
                quantize_strength: o.quantize,
                quantize_mode: o.quantize_mode,
                quantize_grid: o.quantize_grid,
                export_formats: o.export_formats(),
            },
            source,
        }
    }

    pub(super) fn start(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() || self.deleting || self.start_blocker(cx).is_some() {
            return;
        }
        let checked = self.source(cx).and_then(|source| {
            if matches!(source, Source::Song(_)) {
                Ok(source)
            } else {
                self.inst_link(cx).map(|_| source)
            }
        });
        let source = match checked {
            Ok(source) => source,
            Err(message) => {
                self.source_error = Some(message);
                cx.notify();
                return;
            }
        };
        let params = self.params(source, cx);
        self.refresh_models();
        let (missing, _, _) = self.required_missing(cx);
        if missing.is_empty() {
            self.run_job(params, false, cx);
        } else {
            self.download_then_run(missing, params, cx);
        }
    }

    pub(super) fn download_then_run(
        &mut self,
        ids: Vec<String>,
        params: JobRunParams,
        cx: &mut Context<Self>,
    ) {
        let cancel = CancelToken::new();
        self.set_run(
            Run::Downloading {
                ids: ids.clone(),
                what: SharedString::default(),
                done: 0,
                total: 0,
                cancel: cancel.clone(),
            },
            cx,
        );
        let data = self.engine.data().clone();
        let catalog = self.engine.catalog.clone();
        self._job = Some(work::run_with_progress(
            cx,
            move |report| Engine::download(&data, &catalog, &ids, &cancel, report),
            |this: &mut Self, batch, cx| {
                if let Run::Downloading {
                    what, done, total, ..
                } = &mut this.run
                {
                    for p in batch {
                        if let vopre_env::Progress::Download {
                            what: w,
                            done: d,
                            total: t,
                        } = p
                        {
                            *what = w.into();
                            *done = d;
                            *total = t;
                        }
                    }
                }
                cx.notify();
            },
            move |this, result, cx| {
                this.refresh_models();
                // The library shows what is installed too.
                this.activity.update(cx, |a, cx| a.models_changed(cx));
                match result {
                    Ok(()) => this.run_job(params, true, cx),
                    Err(vopre_env::Error::Cancelled) => {
                        this.set_run(
                            Run::Cancelled {
                                after: None,
                                download: true,
                            },
                            cx,
                        );
                    }
                    Err(err) => {
                        this.set_run(
                            Run::Failed {
                                message: t!("job.download_failed").into_owned().into(),
                                detail: Some(err.to_string().into()),
                            },
                            cx,
                        );
                    }
                }
                cx.notify();
            },
        ));
        cx.notify();
    }

    pub(super) fn run_job(
        &mut self,
        params: JobRunParams,
        after_download: bool,
        cx: &mut Context<Self>,
    ) {
        let pending = match self.engine.sidecar.request::<JobRun>(&params) {
            Ok(pending) => pending,
            Err(err) => {
                self.set_run(
                    Run::Failed {
                        message: err.to_string().into(),
                        detail: None,
                    },
                    cx,
                );
                cx.notify();
                return;
            }
        };
        let steps = JobSteps::from_plan(PlanSpec {
            mode: params.mode,
            cached_song: matches!(params.source, Source::Song(_)),
            dereverb: params.dereverb.is_some(),
            run_main_midi: params.run_main_midi,
            run_backing_midi: params.run_backing_midi,
            keep_video: params.keep_video,
        });
        self.set_run(
            Run::Running {
                id: pending.id(),
                stage: None,
                fraction: 0.0,
                steps,
                started: Instant::now(),
                cancelling: false,
            },
            cx,
        );
        self.show_detail = false;
        self._job = Some(cx.spawn(async move |this, cx| {
            let result = pending.wait_async().await;
            let _ = this.update(cx, |this, cx| {
                this.on_job_done(result, params, after_download, cx)
            });
        }));
        self.ticks = 0;
        self._ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                match this.update(cx, |this, cx| this.tick(cx)) {
                    Ok(true) => {}
                    _ => break,
                }
            }
        }));
        cx.notify();
    }

    /// Once a second while running: refresh the elapsed time, rotate the message now and then.
    pub(super) fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let Run::Running { stage, .. } = &self.run else {
            return false;
        };
        self.ticks += 1;
        if self.ticks.is_multiple_of(MESSAGE_SECONDS)
            && let Some(stage) = stage
        {
            self.rotator.advance(*stage);
        }
        cx.notify();
        true
    }

    pub(super) fn on_job_done(
        &mut self,
        result: Result<JobResult, vopre_sidecar::Error>,
        params: JobRunParams,
        after_download: bool,
        cx: &mut Context<Self>,
    ) {
        let (started, last_stage) = match &self.run {
            Run::Running { started, stage, .. } => (*started, *stage),
            _ => (Instant::now(), None),
        };
        self._ticker = None;
        let run = match result {
            Ok(result) => Run::Done {
                result: Box::new(result),
                elapsed: started.elapsed(),
            },
            Err(vopre_sidecar::Error::Cancelled { .. }) => Run::Cancelled {
                after: last_stage,
                download: false,
            },
            Err(vopre_sidecar::Error::Rpc {
                code: error_code::MODELS_MISSING,
                data,
                ..
            }) if !after_download => {
                let missing = data
                    .and_then(|d| serde_json::from_value::<ModelsMissing>(d).ok())
                    .map(|m| m.missing)
                    .unwrap_or_default();
                if missing.is_empty() {
                    Run::Failed {
                        message: t!("job.models_missing").into_owned().into(),
                        detail: None,
                    }
                } else {
                    self.download_then_run(missing, params, cx);
                    return;
                }
            }
            Err(vopre_sidecar::Error::Busy) => Run::Failed {
                message: t!("job.busy").into_owned().into(),
                detail: None,
            },
            Err(vopre_sidecar::Error::Exited) => Run::Failed {
                message: t!("job.engine_exited").into_owned().into(),
                detail: None,
            },
            Err(err) => Run::Failed {
                detail: err.traceback().map(|tb| SharedString::from(tb.to_string())),
                message: err.to_string().into(),
            },
        };
        self.set_run(run, cx);
        cx.notify();
        if matches!(self.run, Run::Done { .. }) {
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
        match &mut self.run {
            Run::Running { id, cancelling, .. } if !*cancelling => {
                *cancelling = true;
                if let Err(err) = self.engine.sidecar.cancel(*id) {
                    log::warn!("cancel failed: {err}");
                }
            }
            Run::Downloading { cancel, .. } => cancel.cancel(),
            _ => return,
        }
        cx.notify();
    }

    pub fn on_progress(&mut self, progress: JobProgress, cx: &mut Context<Self>) {
        if let Run::Running {
            id,
            stage,
            fraction,
            steps,
            ..
        } = &mut self.run
            && progress.request.as_u64() == Some(id.0)
        {
            if *stage != Some(progress.stage) {
                self.rotator.for_stage(progress.stage);
            }
            *stage = Some(progress.stage);
            *fraction = progress.fraction.clamp(0.0, 1.0);
            steps.on_progress(progress.stage, progress.step_fraction, Instant::now());
            cx.notify();
        }
    }

    pub fn on_engine_exited(&mut self, cx: &mut Context<Self>) {
        if let Run::Running { .. } = self.run {
            self.set_run(
                Run::Failed {
                    message: t!("job.engine_exited").into_owned().into(),
                    detail: None,
                },
                cx,
            );
            self._job = None;
            self._ticker = None;
            cx.notify();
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
