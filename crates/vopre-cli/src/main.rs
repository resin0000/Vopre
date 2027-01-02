//! Proof-of-concept CLI: does what the app will do (set up the data folder, start the
//! sidecar, download models, run jobs), without a UI. Handy for testing the sidecar from a
//! terminal too.
//!
//! The data folder is `--data-dir` (or `VOPRE_DATA_DIR`), else the one the app saved
//! (`vopre.toml`, see `vopre_env::location`), else `~/.vopre`.
//!
//! Ctrl+C once cancels what is running: a setup step or model download stops right away, a
//! job after its current step. Twice stops the sidecar now.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use vopre_env::{CancelToken, DataDir, Progress, Ready, SourceMode, Variant};
use vopre_protocol::{
    CustomSep, DereverbStrength, DuetMode, Empty, ExportFormat, GameSize, Initialize,
    InitializeParams, JobMode, JobRun, JobRunParams, Language, MidiSettings, MmoFormat,
    ModelCatalog, ModelsCatalog, Notification, QuantizeGrid, QuantizeMode, SepMode, SepStep,
    SeparatorInfo, SongsList, Source, Stage,
};
use vopre_sidecar::{Event, RequestId, Sidecar};

#[derive(Parser)]
#[command(
    version,
    about = "Vopre proof of concept: data folder + Python sidecar, no UI"
)]
struct Cli {
    /// The data folder that holds everything (uv, Python, models, songs, logs).
    /// Default: the folder the app remembered, else ~/.vopre.
    #[arg(long, env = "VOPRE_DATA_DIR")]
    data_dir: Option<PathBuf>,
    /// Use the sidecar source from this repository instead of the copy built into the binary.
    #[arg(long)]
    dev: bool,
    /// Compute build to install. `auto` checks for an NVIDIA GPU and driver.
    #[arg(long, value_enum, default_value = "auto")]
    variant: VariantArg,
    /// Language for text the sidecar writes (Song Info, summaries).
    #[arg(long, value_enum, default_value = "en")]
    language: LanguageArg,
    /// Print the sidecar's log lines (they always go to <data>/logs/sidecar.log).
    #[arg(short, long)]
    verbose: bool,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Download uv and FFmpeg and create the Python environment (skips what is done).
    Setup,
    /// Start the sidecar and show the device and installed models.
    Info,
    /// Download the models a separation mode and transcription size need, or list, add and
    /// delete any separation model.
    Models {
        #[arg(long, value_enum, default_value = "fast")]
        sep: SepArg,
        #[arg(long, value_enum, default_value = "small")]
        game: GameArg,
        #[command(flatten)]
        custom: CustomArgs,
        #[command(flatten)]
        dereverb: DereverbArgs,
        /// List every separation model audio-separator offers.
        #[arg(long)]
        list: bool,
        /// List only models whose id, name, architecture or stems contain all these words.
        #[arg(long, value_name = "TEXT")]
        search: Option<String>,
        /// List only models that fit this step of Custom mode.
        #[arg(long, value_enum)]
        step: Option<StepArg>,
        /// Ask the download servers for sizes that aren't known yet (cached afterwards).
        #[arg(long)]
        sizes: bool,
        /// Download these models (any catalog id).
        #[arg(long, value_name = "ID", num_args = 1.., conflicts_with_all = ["list", "search", "step", "sizes", "delete"])]
        add: Vec<String>,
        /// Delete these models' files (files other installed models use are kept).
        #[arg(long, value_name = "ID", num_args = 1.., conflicts_with_all = ["list", "search", "step", "sizes"])]
        delete: Vec<String>,
        /// Ask every download source (URL and mirrors) of every model whether it still serves
        /// the file; nothing is downloaded. Fails when some file has no working source.
        #[arg(long, conflicts_with_all = ["list", "search", "step", "sizes", "add", "delete"])]
        check_urls: bool,
    },
    /// List processed songs (they can redo MIDI with `run --song`).
    Songs,
    /// Process a song. Models it needs that are missing are downloaded first.
    Run {
        #[command(flatten)]
        source: SourceArgs,
        #[arg(long, value_enum, default_value = "fast")]
        sep: SepArg,
        #[arg(long, value_enum, default_value = "small")]
        game: GameArg,
        #[command(flatten)]
        custom: CustomArgs,
        #[command(flatten)]
        dereverb: DereverbArgs,
        /// Also export these project formats.
        #[arg(long, value_enum, value_delimiter = ',')]
        formats: Vec<FormatArg>,
        /// Separate again even if cached stems exist.
        #[arg(long)]
        no_cache: bool,
        /// Keep the YouTube video too, muted and aligned with the stems. Ignored with --file.
        #[arg(long)]
        keep_video: bool,
        /// Also split the vocals into two singers, each into lead and harmony. These models
        /// state no license: ask their authors before commercial use.
        #[arg(long, value_enum)]
        duet: Option<DuetArg>,
        /// The song's official instrumental: aligned, kept as the instrumental stem and used to
        /// clean the vocal split. Ignored with --song.
        #[arg(long, value_name = "PATH", conflicts_with = "inst_url")]
        inst_file: Option<PathBuf>,
        /// The official instrumental as a YouTube link instead of a file.
        #[arg(long, value_name = "URL")]
        inst_url: Option<String>,
        /// How strongly notes are pulled onto the beat grid, 0 (off) to 0.8.
        #[arg(long, default_value_t = 0.5, value_parser = parse_quantize)]
        quantize: f64,
        #[arg(long, value_enum, default_value = "smart")]
        quantize_mode: QuantizeModeArg,
        /// The finest note value notes snap to.
        #[arg(long, value_enum, default_value = "16")]
        quantize_grid: QuantizeGridArg,
    },
}

#[derive(clap::Args)]
#[group(required = true, multiple = false)]
struct SourceArgs {
    /// A local WAV / FLAC / MP3 file.
    #[arg(long)]
    file: Option<PathBuf>,
    /// A YouTube link.
    #[arg(long)]
    url: Option<String>,
    /// A processed song's folder name: redo the MIDI only.
    #[arg(long)]
    song: Option<String>,
}

/// The two models of `--sep custom` (see `models --list --step vocals|karaoke`).
#[derive(clap::Args)]
struct CustomArgs {
    /// Step 1 model for `--sep custom` (song → vocals + instrumental).
    #[arg(long, value_name = "ID")]
    vocals_model: Option<String>,
    /// Step 2 model for `--sep custom` (vocals → lead + backing).
    #[arg(long, value_name = "ID")]
    karaoke_model: Option<String>,
}

impl CustomArgs {
    /// The Custom models when `sep` is Custom; checks they exist and fit their step.
    fn resolve(&self, sep: SepArg, catalog: &ModelCatalog) -> Result<Option<CustomSep>> {
        let (vocals, karaoke) = match (sep, &self.vocals_model, &self.karaoke_model) {
            (SepArg::Custom, Some(v), Some(k)) => (v.clone(), k.clone()),
            (SepArg::Custom, _, _) => {
                bail!("--sep custom needs --vocals-model and --karaoke-model")
            }
            (_, None, None) => return Ok(None),
            _ => bail!("--vocals-model and --karaoke-model only go with --sep custom"),
        };
        check_step(catalog, &vocals, SepStep::Vocals)?;
        check_step(catalog, &karaoke, SepStep::Karaoke)?;
        Ok(Some(CustomSep { vocals, karaoke }))
    }
}

/// Step 3: de-reverb the vocal copies MIDI is made from.
#[derive(clap::Args)]
struct DereverbArgs {
    /// De-reverb preset for the vocal copies MIDI is made from, or `off` to use the stems as
    /// separated.
    #[arg(long, value_enum, default_value = "fast")]
    dereverb: DereverbArg,
    /// Your own de-reverb model instead of the preset (see `models --list --step dereverb`).
    #[arg(long, value_name = "ID")]
    dereverb_model: Option<String>,
}

impl DereverbArgs {
    /// The de-reverb model id, `None` when off; checks a model of your own fits the step.
    fn resolve(&self, catalog: &ModelCatalog) -> Result<Option<String>> {
        let preset = match (self.dereverb, &self.dereverb_model) {
            (DereverbArg::Off, Some(_)) => bail!("--dereverb-model doesn't go with --dereverb off"),
            (DereverbArg::Off, None) => return Ok(None),
            (_, Some(id)) => {
                check_step(catalog, id, SepStep::Dereverb)?;
                return Ok(Some(id.clone()));
            }
            (DereverbArg::Fast, None) => SepMode::Fast,
            (DereverbArg::Quality, None) => SepMode::Quality,
        };
        // The CLI's two presets are the strongest model of the fast and quality tiers.
        match catalog.dereverb_model(preset, DereverbStrength::Heavy) {
            Some(id) => Ok(Some(id.to_owned())),
            None => bail!(
                "this engine's catalog has no {} de-reverb model (update the sidecar)",
                preset.as_str()
            ),
        }
    }

    /// The flags that pick the same model, for a "download them with" hint.
    fn hint(&self) -> String {
        match &self.dereverb_model {
            Some(id) => format!("--dereverb-model {id}"),
            None => format!(
                "--dereverb {}",
                self.dereverb
                    .to_possible_value()
                    .map(|v| v.get_name().to_owned())
                    .unwrap_or_default()
            ),
        }
    }
}

/// A model of your own must exist and fit its step.
fn check_step(catalog: &ModelCatalog, id: &str, step: SepStep) -> Result<()> {
    let Some(info) = catalog.separators.get(id) else {
        bail!("unknown separation model {id:?} (see `models --list`)");
    };
    if !info.steps.contains(&step) {
        bail!(
            "{id} doesn't fit the {} step (see `models --list --step {}`)",
            step.as_str(),
            step.as_str()
        );
    }
    Ok(())
}

#[derive(Clone, Copy, ValueEnum)]
enum DereverbArg {
    Fast,
    Quality,
    Off,
}

#[derive(Clone, Copy, ValueEnum)]
enum StepArg {
    Vocals,
    Karaoke,
    Dereverb,
}

impl From<StepArg> for SepStep {
    fn from(a: StepArg) -> Self {
        match a {
            StepArg::Vocals => SepStep::Vocals,
            StepArg::Karaoke => SepStep::Karaoke,
            StepArg::Dereverb => SepStep::Dereverb,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum VariantArg {
    Auto,
    Cpu,
    Cu128,
}
#[derive(Clone, Copy, ValueEnum)]
enum LanguageArg {
    Zhtw,
    Zhcn,
    En,
    Ja,
    Ko,
}
#[derive(Clone, Copy, ValueEnum)]
enum SepArg {
    Fast,
    Balanced,
    Quality,
    /// Your own two models: --vocals-model and --karaoke-model.
    Custom,
}
#[derive(Clone, Copy, ValueEnum)]
enum DuetArg {
    MaleFemale,
    /// Any two singers.
    Singers,
}
impl From<DuetArg> for DuetMode {
    fn from(arg: DuetArg) -> Self {
        match arg {
            DuetArg::MaleFemale => Self::MaleFemale,
            DuetArg::Singers => Self::Singers,
        }
    }
}
#[derive(Clone, Copy, ValueEnum)]
enum GameArg {
    Small,
    Medium,
    Large,
}
#[derive(Clone, Copy, ValueEnum)]
enum QuantizeModeArg {
    /// Re-notate each phrase as readable note values.
    Smart,
    /// Pull each note start part of the way toward the grid.
    Soft,
}
#[derive(Clone, Copy, ValueEnum)]
enum QuantizeGridArg {
    /// 1/16 notes.
    #[value(name = "16")]
    Sixteenth,
    /// 1/32 notes.
    #[value(name = "32")]
    ThirtySecond,
    /// 1/64 notes.
    #[value(name = "64")]
    SixtyFourth,
}

fn parse_quantize(s: &str) -> Result<f64, String> {
    let v: f64 = s.parse().map_err(|_| format!("{s:?} is not a number"))?;
    if (0.0..=0.8).contains(&v) {
        Ok(v)
    } else {
        Err("must be between 0 and 0.8".into())
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum FormatArg {
    Dawproject,
    Rpp,
    Musicxml,
}

impl From<SepArg> for SepMode {
    fn from(a: SepArg) -> Self {
        match a {
            SepArg::Fast => SepMode::Fast,
            SepArg::Balanced => SepMode::Balanced,
            SepArg::Quality => SepMode::Quality,
            SepArg::Custom => SepMode::Custom,
        }
    }
}
impl From<GameArg> for GameSize {
    fn from(a: GameArg) -> Self {
        match a {
            GameArg::Small => GameSize::Small,
            GameArg::Medium => GameSize::Medium,
            GameArg::Large => GameSize::Large,
        }
    }
}
impl From<FormatArg> for ExportFormat {
    fn from(a: FormatArg) -> Self {
        match a {
            FormatArg::Dawproject => ExportFormat::Dawproject,
            FormatArg::Rpp => ExportFormat::Rpp,
            FormatArg::Musicxml => ExportFormat::Musicxml,
        }
    }
}
impl From<LanguageArg> for Language {
    fn from(a: LanguageArg) -> Self {
        match a {
            LanguageArg::Zhtw => Language::ZhTw,
            LanguageArg::Zhcn => Language::ZhCn,
            LanguageArg::En => Language::En,
            LanguageArg::Ja => Language::Ja,
            LanguageArg::Ko => Language::Ko,
        }
    }
}

fn main() {
    env_logger::init();
    let cli = Cli::parse();
    if let Err(err) = run(cli) {
        if matches!(err.downcast_ref(), Some(vopre_env::Error::Cancelled)) {
            eprintln!("\ncancelled");
            std::process::exit(130);
        }
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    let interrupt = Interrupt::install()?;
    let (root, origin) = match &cli.data_dir {
        Some(dir) => (dir.clone(), "--data-dir"),
        None => match vopre_env::load_saved_data_dir() {
            Some(dir) => (dir, "saved in vopre.toml"),
            None => (vopre_env::default_data_dir(), "default"),
        },
    };
    let data = DataDir::open(&root)
        .with_context(|| format!("opening the data folder {}", root.display()))?;
    eprintln!("data: {} ({origin})", data.root().display());

    let ready = setup(&cli, &data, &interrupt.cancel)?;
    if matches!(cli.command, Cmd::Setup) {
        println!("ready: {}", ready.env.dir.display());
        return Ok(());
    }

    let session = Session::start(&ready, cli.language.into(), cli.verbose, &interrupt)?;
    let sidecar = &session.sidecar;
    match cli.command {
        Cmd::Setup => unreachable!(),
        Cmd::Info => {
            let catalog = sidecar.call::<ModelsCatalog>(&Empty {})?;
            print_catalog(&data, &catalog);
        }
        Cmd::Models {
            sep,
            game,
            custom,
            dereverb,
            list,
            search,
            step,
            sizes,
            add,
            delete,
            check_urls,
        } => {
            let catalog = sidecar.call::<ModelsCatalog>(&Empty {})?;
            // Downloads happen here, not in the sidecar: it can go.
            sidecar.shutdown(Duration::from_secs(5));
            if check_urls {
                return check_urls_of(&catalog, &interrupt.cancel);
            }
            if !delete.is_empty() {
                for id in &delete {
                    vopre_env::delete_model(&data, &catalog, id)?;
                    println!("deleted {id}");
                }
                return Ok(());
            }
            if !add.is_empty() {
                let ids: Vec<&str> = add.iter().map(String::as_str).collect();
                if let Some(bad) = ids.iter().find(|id| !catalog.models.contains_key(**id)) {
                    bail!("unknown model {bad:?} (see `models --list`)");
                }
                if !ensure_models(&data, &catalog, &ids, cli.verbose, &interrupt.cancel)? {
                    println!("already installed");
                }
                return Ok(());
            }
            if list || search.is_some() || step.is_some() || sizes {
                let filter = ListFilter {
                    search: search.as_deref(),
                    step: step.map(Into::into),
                };
                return list_separators(&data, &catalog, &filter, sizes, &interrupt.cancel);
            }
            let custom = custom.resolve(sep, &catalog)?;
            let dereverb_model = dereverb.resolve(&catalog)?;
            let required = catalog.required(
                sep.into(),
                custom.as_ref(),
                dereverb_model.as_deref(),
                game.into(),
            );
            if ensure_models(&data, &catalog, &required, cli.verbose, &interrupt.cancel)? {
                println!("done");
            } else {
                println!(
                    "all models for {} / {} / {} are installed",
                    SepMode::from(sep).as_str(),
                    dereverb.hint(),
                    GameSize::from(game).as_str()
                );
            }
            return Ok(());
        }
        Cmd::Songs => {
            for song in sidecar.call::<SongsList>(&Empty {})?.songs {
                println!("{}  ({})", song.name, song.dir.display());
            }
        }
        Cmd::Run {
            source,
            sep,
            game,
            custom,
            dereverb,
            formats,
            no_cache,
            keep_video,
            duet,
            inst_file,
            inst_url,
            quantize,
            quantize_mode,
            quantize_grid,
        } => {
            let inst_file = inst_file.map(std::path::absolute).transpose()?;
            let source = match (source.file, source.url, source.song) {
                (Some(f), _, _) => Source::File(std::path::absolute(f)?),
                (_, Some(u), _) => Source::Url(u),
                (_, _, Some(name)) => Source::Song { name, dir: None },
                _ => bail!("give --file, --url or --song"),
            };
            // Like the app: fetch what this job needs first, so it doesn't fail halfway.
            let catalog = sidecar.call::<ModelsCatalog>(&Empty {})?;
            let custom_sep = custom.resolve(sep, &catalog)?;
            let dereverb_model = dereverb.resolve(&catalog)?;
            let duet = duet
                .map(DuetMode::from)
                .filter(|_| !matches!(source, Source::Song { .. }));
            let mut required = catalog.required(
                sep.into(),
                custom_sep.as_ref(),
                dereverb_model.as_deref(),
                game.into(),
            );
            if let Some(mode) = duet {
                let models = catalog.duet_models.get(mode.as_str());
                required.extend(models.into_iter().flatten().map(String::as_str));
            }
            ensure_models(&data, &catalog, &required, cli.verbose, &interrupt.cancel)?;
            let mut download_hint = format!(
                "--sep {} {} --game {}",
                SepMode::from(sep).as_str(),
                dereverb.hint(),
                GameSize::from(game).as_str()
            );
            if let Some(c) = &custom_sep {
                download_hint +=
                    &format!(" --vocals-model {} --karaoke-model {}", c.vocals, c.karaoke);
            }

            let params = JobRunParams {
                source,
                sep_mode: sep.into(),
                custom_sep,
                dereverb: dereverb_model,
                inst_file,
                inst_url,
                output_dir: None,
                lyric: None,
                reuse_stem_cache: !no_cache,
                keep_video,
                duet,
                mode: JobMode::Separate,
                run_main_midi: true,
                run_backing_midi: true,
                mmo_backing_gain_db: 0.0,
                mmo_format: MmoFormat::Wav,
                use_gpu: true,
                gpu_limit_pct: 100,
                midi: MidiSettings {
                    game_model_size: game.into(),
                    quantize_strength: quantize,
                    quantize_mode: match quantize_mode {
                        QuantizeModeArg::Smart => QuantizeMode::Smart,
                        QuantizeModeArg::Soft => QuantizeMode::Soft,
                    },
                    quantize_grid: match quantize_grid {
                        QuantizeGridArg::Sixteenth => QuantizeGrid::Sixteenth,
                        QuantizeGridArg::ThirtySecond => QuantizeGrid::ThirtySecond,
                        QuantizeGridArg::SixtyFourth => QuantizeGrid::SixtyFourth,
                    },
                    export_formats: formats.into_iter().map(Into::into).collect(),
                    ..MidiSettings::default()
                },
            };
            let started = Instant::now();
            let pending = sidecar.request::<JobRun>(&params)?;
            interrupt.track(pending.id());
            match pending.wait() {
                Ok(result) => {
                    println!(
                        "\nfinished in {:.1}s: {}",
                        started.elapsed().as_secs_f64(),
                        result.song_dir.display()
                    );
                    println!("{}", result.summary_md.get(cli.language.into()));
                }
                Err(vopre_sidecar::Error::Cancelled { data }) => {
                    println!(
                        "\ncancelled ({})",
                        data.map(|d| d.to_string()).unwrap_or_default()
                    );
                }
                Err(err) => {
                    if let Some(missing) = err.models_missing() {
                        bail!(
                            "the engine is missing models: {}\n  download them with: vopre-cli models {download_hint}",
                            missing.join(", "),
                        );
                    }
                    if let Some(tb) = err.traceback() {
                        eprintln!("{tb}");
                    }
                    return Err(err.into());
                }
            }
        }
    }
    session.sidecar.shutdown(Duration::from_secs(5));
    Ok(())
}

/// `models --check-urls`: which model files lost their download source.
fn check_urls_of(catalog: &ModelCatalog, cancel: &vopre_env::CancelToken) -> Result<()> {
    let ids: Vec<&str> = catalog.models.keys().map(String::as_str).collect();
    let total: usize = catalog
        .models
        .values()
        .flat_map(|m| &m.files)
        .map(|f| f.sources().count())
        .sum();
    eprintln!("checking {total} sources of {} models…", ids.len());
    // (id, path) -> [(url, ok)] in the order answers came.
    let mut results: BTreeMap<(String, String), Vec<(String, bool)>> = BTreeMap::new();
    let mut done = 0usize;
    vopre_env::check_sources(catalog, &ids, cancel, &mut |c| {
        done += 1;
        if done.is_multiple_of(50) {
            eprintln!("  {done}/{total}");
        }
        results
            .entry((c.id, c.path))
            .or_default()
            .push((c.url, c.ok));
    })?;
    let (mut dead, mut degraded) = (0usize, 0usize);
    for ((id, path), checks) in &results {
        let files = catalog.models.get(id).map_or(&[][..], |model| &model.files);
        let file = files.iter().find(|f| &f.path == path);
        let primary_ok = file.is_some_and(|f| checks.iter().any(|(u, ok)| *ok && *u == f.url));
        let any_ok = checks.iter().any(|(_, ok)| *ok);
        if any_ok && primary_ok {
            continue;
        }
        if any_ok {
            degraded += 1;
            println!("MIRROR ONLY  {id}  {path}");
        } else {
            dead += 1;
            println!("NO SOURCE    {id}  {path}");
        }
        for (url, ok) in checks {
            println!("    {}  {url}", if *ok { "ok  " } else { "dead" });
        }
    }
    println!(
        "{} files checked: {dead} with no working source, {degraded} served only by a mirror",
        results.len()
    );
    if dead > 0 {
        bail!("{dead} model files can't be downloaded");
    }
    Ok(())
}

fn print_catalog(data: &DataDir, catalog: &ModelCatalog) {
    let line = |ids: &[String]| {
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let missing = vopre_env::missing_models(data, catalog, &refs);
        refs.iter()
            .map(|id| {
                let mark = if missing.contains(id) { "✗" } else { "✓" };
                format!("{mark} {id}")
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    for (group, ids) in catalog.sep_modes.iter().chain(&catalog.game_sizes) {
        println!("  {group:<8} {}", line(ids));
    }
    for (tier, models) in &catalog.dereverb_tiers {
        for (strength, id) in models {
            println!(
                "  {:<8} {}",
                format!("{tier} de-reverb ({strength})"),
                line(std::slice::from_ref(id))
            );
        }
    }
    println!("  shared   {}", line(&catalog.shared));
    if !catalog.separators.is_empty() {
        let ids: Vec<&str> = catalog.separators.keys().map(String::as_str).collect();
        let missing = vopre_env::missing_models(data, catalog, &ids).len();
        println!(
            "  separation models: {} ({} installed; `models --list` shows them)",
            ids.len(),
            ids.len() - missing
        );
    }
}

struct ListFilter<'a> {
    search: Option<&'a str>,
    step: Option<SepStep>,
}

impl ListFilter<'_> {
    fn matches(&self, id: &str, info: &SeparatorInfo) -> bool {
        if self.step.is_some_and(|s| !info.steps.contains(&s)) {
            return false;
        }
        let Some(search) = self.search else {
            return true;
        };
        let hay =
            format!("{id} {} {} {}", info.name, info.arch, info.stems.join(" ")).to_lowercase();
        search
            .to_lowercase()
            .split_whitespace()
            .all(|word| hay.contains(word))
    }
}

/// Print the separation models that match `filter`: with `--step`, best vocals score first;
/// otherwise by architecture and name.
fn list_separators(
    data: &DataDir,
    catalog: &ModelCatalog,
    filter: &ListFilter,
    probe: bool,
    cancel: &CancelToken,
) -> Result<()> {
    if catalog.separators.is_empty() {
        bail!("this engine's catalog has no separation model list (update the sidecar)");
    }
    let mut ids: Vec<&str> = match filter.step {
        Some(step) => catalog.separators_for(step),
        None => {
            let mut ids: Vec<&str> = catalog.separators.keys().map(String::as_str).collect();
            ids.sort_by_key(|id| {
                let info = &catalog.separators[*id];
                (info.arch.clone(), info.name.to_lowercase())
            });
            ids
        }
    };
    ids.retain(|id| filter.matches(id, &catalog.separators[*id]));
    if ids.is_empty() {
        println!("no matching models");
        return Ok(());
    }

    let mut sizes = vopre_env::known_sizes(data, catalog, &ids);
    if probe {
        let unknown = ids.iter().filter(|id| !sizes.contains_key(**id)).count();
        if unknown > 0 {
            eprintln!("» Asking the servers for {unknown} model size(s)");
            let started = Instant::now();
            let mut found = 0;
            let result = vopre_env::model_sizes(data, catalog, &ids, cancel, &mut |id, size| {
                if sizes.insert(id.to_owned(), size).is_none() {
                    found += 1;
                    eprint!("\r  {found}/{unknown}");
                }
            });
            eprintln!(
                "\r  found {found} of {unknown} in {:.1}s",
                started.elapsed().as_secs_f64()
            );
            result?;
        }
    }
    let missing = vopre_env::missing_models(data, catalog, &ids);

    let id_width = ids.iter().map(|id| id.chars().count()).max().unwrap_or(0);
    println!(
        "  {:<id_width$}  {:<6}  {:>9}  {:>6}  {:<19}  name",
        "id", "arch", "size", "vocals", "stems"
    );
    for id in &ids {
        let info = &catalog.separators[*id];
        let mark = if missing.contains(id) { " " } else { "✓" };
        let size = sizes.get(*id).map_or("?".to_owned(), |&b| format_size(b));
        let sdr = info
            .sdr
            .get("vocals")
            .map_or("-".to_owned(), |s| format!("{s:.2}"));
        let mut stems = info.stems.join(",");
        if stems.is_empty() {
            stems = "-".into();
        }
        println!(
            "{mark} {id:<id_width$}  {:<6}  {size:>9}  {sdr:>6}  {stems:<19}  {}",
            info.arch, info.name
        );
    }
    let installed = ids.len() - missing.len();
    let unknown = ids.iter().filter(|id| !sizes.contains_key(**id)).count();
    let mut footer = format!("{} model(s), {installed} installed", ids.len());
    if unknown > 0 && !probe {
        footer += &format!("; {unknown} size(s) unknown (--sizes asks the servers)");
    }
    println!("{footer}");
    Ok(())
}

fn format_size(bytes: u64) -> String {
    const MB: f64 = 1_048_576.0;
    let mb = bytes as f64 / MB;
    if mb >= 1024.0 {
        format!("{:.2} GB", mb / 1024.0)
    } else if mb >= 10.0 {
        format!("{mb:.0} MB")
    } else if mb >= 1.0 {
        format!("{mb:.1} MB")
    } else {
        format!("{} KB", bytes.div_ceil(1024))
    }
}

/// Download whichever of `ids` are missing. Returns whether anything was downloaded.
fn ensure_models(
    data: &DataDir,
    catalog: &ModelCatalog,
    ids: &[&str],
    verbose: bool,
    cancel: &CancelToken,
) -> Result<bool> {
    let missing = vopre_env::missing_models(data, catalog, ids);
    if missing.is_empty() {
        return Ok(false);
    }
    eprintln!(
        "» Downloading {} model(s), about {} MB: {}",
        missing.len(),
        vopre_env::download_size_mb(catalog, &missing),
        missing.join(", ")
    );
    vopre_env::download_models(
        data,
        catalog,
        &missing,
        cancel,
        &mut progress_printer(verbose),
    )?;
    Ok(true)
}

fn setup(cli: &Cli, data: &DataDir, cancel: &CancelToken) -> Result<Ready> {
    let (variant, reason) = match cli.variant {
        VariantArg::Auto => Variant::detect(),
        VariantArg::Cpu => (Variant::Cpu, "chosen".into()),
        VariantArg::Cu128 => (Variant::Cu128, "chosen".into()),
    };
    let mode = if cli.dev {
        SourceMode::Dev(PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../sidecar"
        )))
    } else {
        SourceMode::Embedded
    };
    eprintln!("variant: {} ({reason})", variant.extra());
    let started = Instant::now();
    let ready = vopre_env::ensure_ready(
        data,
        &mode,
        variant,
        cancel,
        &mut progress_printer(cli.verbose),
    )?;
    log::info!("setup checked in {:?}", started.elapsed());
    Ok(ready)
}

/// Prints setup and download progress on stderr.
fn progress_printer(verbose: bool) -> impl FnMut(Progress) {
    let mut last = (String::new(), None);
    move |p| match p {
        Progress::Step(s) => eprintln!("» {s}"),
        Progress::Download { what, done, total } if total > 0 => {
            let pct = done * 100 / total;
            if last != (what.clone(), Some(pct)) {
                last = (what.clone(), Some(pct));
                eprint!(
                    "\r  {what}: {pct:3}% of {:.1} MB",
                    total as f64 / 1_048_576.0
                );
                if done >= total {
                    eprintln!();
                }
            }
        }
        Progress::Download { what, done, .. } => {
            eprint!("\r  {what}: {:.1} MB", done as f64 / 1_048_576.0);
        }
        Progress::Log(line) => {
            if verbose || !line.starts_with(' ') {
                eprintln!("  uv: {line}");
            }
        }
    }
}

/// The running sidecar and the request Ctrl+C should cancel.
type Target = (Option<Arc<Sidecar>>, Option<RequestId>);

/// What Ctrl+C acts on: the cancel token of setup/downloads, and the running sidecar request.
struct Interrupt {
    cancel: CancelToken,
    target: Arc<Mutex<Target>>,
}

/// A thread that panicked while it held the lock leaves nothing half done here.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Interrupt {
    fn install() -> Result<Self> {
        let cancel = CancelToken::new();
        let target: Arc<Mutex<Target>> = Arc::default();
        let presses = AtomicU32::new(0);
        let (token, tgt) = (cancel.clone(), target.clone());
        ctrlc::set_handler(move || {
            let (sidecar, request) = lock(&tgt).clone();
            if presses.fetch_add(1, Ordering::SeqCst) == 0 {
                token.cancel();
                match (&sidecar, request) {
                    (Some(sc), Some(id)) => {
                        eprintln!(
                            "\ncancelling after the current step… (Ctrl+C again to stop now)"
                        );
                        let _ = sc.cancel(id);
                    }
                    _ => eprintln!("\ncancelling… (Ctrl+C again to quit now)"),
                }
                return;
            }
            eprintln!("\nstopping");
            if let Some(sc) = sidecar {
                sc.kill();
            }
            std::process::exit(130);
        })?;
        Ok(Self { cancel, target })
    }

    fn set_sidecar(&self, sidecar: Arc<Sidecar>) {
        lock(&self.target).0 = Some(sidecar);
    }

    /// Let Ctrl+C cancel this request.
    fn track(&self, id: RequestId) {
        lock(&self.target).1 = Some(id);
    }
}

/// A running sidecar plus the thread that prints its events.
struct Session {
    sidecar: Arc<Sidecar>,
}

impl Session {
    fn start(
        ready: &Ready,
        language: Language,
        verbose: bool,
        interrupt: &Interrupt,
    ) -> Result<Self> {
        let started = Instant::now();
        let (sidecar, events) = Sidecar::spawn(ready.sidecar_command())?;
        let sidecar = Arc::new(sidecar);
        interrupt.set_sidecar(sidecar.clone());
        std::thread::spawn(move || print_events(events, verbose));

        eprintln!("» Starting the engine (pid {})", sidecar.pid());
        let info = sidecar
            .request::<Initialize>(&InitializeParams::new(Some(language)))?
            .wait_timeout(Duration::from_secs(300))
            .context("initialize")?;
        let device = match &info.device.gpu_name {
            Some(name) => format!("{:?} ({name})", info.device.status),
            None => format!("{:?}", info.device.status),
        };
        eprintln!(
            "  engine {} · Python {} · torch {} · {device} · ready in {:.1}s (imports {:.1}s)",
            info.sidecar_version,
            info.python,
            info.torch.as_deref().unwrap_or("-"),
            started.elapsed().as_secs_f64(),
            info.load_seconds
        );
        Ok(Self { sidecar })
    }
}

fn print_events(events: flume::Receiver<Event>, verbose: bool) {
    let mut last_stage = None;
    for event in events {
        match event {
            Event::Notification(Notification::JobProgress(p)) => {
                if last_stage != Some(p.stage) {
                    last_stage = Some(p.stage);
                    println!("[{:3.0}%] {}", p.fraction * 100.0, stage_label(p.stage));
                }
            }
            Event::Notification(_) => {}
            Event::Log(line) => {
                if verbose {
                    eprintln!("  │ {line}");
                }
            }
            Event::Exited { code } => {
                if verbose {
                    eprintln!("  sidecar exited ({code:?})");
                }
            }
        }
        let _ = std::io::stdout().flush();
    }
}

/// English only; the app localizes these in `crates/vopre-app/locales/progress.yml`.
fn stage_label(stage: Stage) -> &'static str {
    match stage {
        Stage::ProbeSource => "Reading the source",
        Stage::PrepareAudio => "Preparing audio",
        Stage::SepVocals => "Separating vocals from the instrumental",
        Stage::SepKaraoke => "Splitting lead and harmony",
        Stage::Duet => "Splitting the two singers",
        Stage::Dereverb => "Removing reverb (for MIDI)",
        Stage::BeatGrid => "Detecting beats",
        Stage::AnalyzeKey => "Finding the key",
        Stage::PadStems => "Aligning stems to the bar grid",
        Stage::MainMidi => "Lead vocal → MIDI",
        Stage::BackingMidi => "Harmony → MIDI",
        Stage::MixMmo => "Mixing MMO audio",
        Stage::Video => "Preparing the video",
        Stage::Export => "Exporting files",
        Stage::Unknown => "Working",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn info(name: &str, stems: &[&str], steps: &[SepStep]) -> SeparatorInfo {
        SeparatorInfo {
            name: name.into(),
            arch: "MDX".into(),
            stems: stems.iter().map(|s| s.to_string()).collect(),
            sdr: BTreeMap::new(),
            steps: steps.to_vec(),
        }
    }

    fn catalog() -> ModelCatalog {
        ModelCatalog {
            sep_modes: BTreeMap::new(),
            dereverb_tiers: BTreeMap::from([(
                "fast".to_owned(),
                BTreeMap::from([("heavy".to_owned(), "r.pth".to_owned())]),
            )]),
            game_sizes: BTreeMap::new(),
            lyric_models: BTreeMap::new(),
            duet_models: BTreeMap::new(),
            shared: Vec::new(),
            models: BTreeMap::new(),
            separators: [
                ("v.onnx", info("Vocal Kim", &["vocals"], &[SepStep::Vocals])),
                (
                    "k.onnx",
                    info("Karaoke 2", &["vocals"], &[SepStep::Karaoke]),
                ),
                (
                    "r.pth",
                    info("DeReverb", &["no reverb"], &[SepStep::Dereverb]),
                ),
                ("d.th", info("Drums", &["drums"], &[])),
            ]
            .into_iter()
            .map(|(id, i)| (id.to_owned(), i))
            .collect(),
        }
    }

    #[test]
    fn search_matches_every_word_in_any_field() {
        let cat = catalog();
        let f = |search: Option<&'static str>, step| ListFilter { search, step };
        let hits = |filter: ListFilter| -> Vec<&str> {
            cat.separators
                .iter()
                .filter(|(id, i)| filter.matches(id, i))
                .map(|(id, _)| id.as_str())
                .collect()
        };
        assert_eq!(hits(f(None, None)).len(), 4);
        assert_eq!(hits(f(None, Some(SepStep::Dereverb))), ["r.pth"]);
        assert_eq!(hits(f(Some("KARAOKE onnx"), None)), ["k.onnx"]);
        assert_eq!(hits(f(Some("mdx drums"), None)), ["d.th"]);
        assert_eq!(hits(f(Some("vocals"), Some(SepStep::Vocals))), ["v.onnx"]);
        assert!(hits(f(Some("nothing"), None)).is_empty());
    }

    #[test]
    fn custom_models_are_checked() {
        let cat = catalog();
        let args = |v: Option<&str>, k: Option<&str>| CustomArgs {
            vocals_model: v.map(Into::into),
            karaoke_model: k.map(Into::into),
        };
        let ok = args(Some("v.onnx"), Some("k.onnx"))
            .resolve(SepArg::Custom, &cat)
            .unwrap()
            .unwrap();
        assert_eq!(
            (ok.vocals.as_str(), ok.karaoke.as_str()),
            ("v.onnx", "k.onnx")
        );
        assert!(
            args(None, None)
                .resolve(SepArg::Fast, &cat)
                .unwrap()
                .is_none()
        );
        for (v, k, sep) in [
            (Some("v.onnx"), None, SepArg::Custom),
            (None, None, SepArg::Custom),
            (Some("v.onnx"), Some("k.onnx"), SepArg::Fast),
            (Some("k.onnx"), Some("v.onnx"), SepArg::Custom),
            (Some("d.th"), Some("k.onnx"), SepArg::Custom),
            (Some("nope"), Some("k.onnx"), SepArg::Custom),
        ] {
            assert!(args(v, k).resolve(sep, &cat).is_err());
        }

        let dereverb = |preset, model: Option<&str>| DereverbArgs {
            dereverb: preset,
            dereverb_model: model.map(Into::into),
        };
        let resolve = |args: DereverbArgs| args.resolve(&cat);
        assert_eq!(
            resolve(dereverb(DereverbArg::Fast, None))
                .unwrap()
                .as_deref(),
            Some("r.pth")
        );
        assert_eq!(resolve(dereverb(DereverbArg::Off, None)).unwrap(), None);
        assert_eq!(
            resolve(dereverb(DereverbArg::Fast, Some("r.pth")))
                .unwrap()
                .as_deref(),
            Some("r.pth")
        );
        assert!(resolve(dereverb(DereverbArg::Quality, None)).is_err()); // not in this catalog
        assert!(resolve(dereverb(DereverbArg::Off, Some("r.pth"))).is_err());
        assert!(resolve(dereverb(DereverbArg::Fast, Some("v.onnx"))).is_err());
        assert_eq!(dereverb(DereverbArg::Off, None).hint(), "--dereverb off");

        assert_eq!(format_size(52_786_726), "50 MB");
        assert_eq!(format_size(2_273), "3 KB");
        assert_eq!(format_size(639_331_213 * 2), "1.19 GB");
    }
}
