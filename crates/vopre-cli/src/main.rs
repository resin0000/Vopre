//! Proof-of-concept CLI: does what the app will do (set up the data folder, start the
//! sidecar, download models, run jobs), without a UI. Handy for testing the sidecar from a
//! terminal too.
//!
//! The data folder is `--data-dir` (or `VOPRE_DATA_DIR`), else the one the app saved
//! (`vopre.toml`, see `vopre_env::location`), else `~/.vopre`.
//!
//! Ctrl+C once cancels what is running: a setup step or model download stops right away, a
//! job after its current step. Twice stops the sidecar now.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use vopre_env::{CancelToken, DataDir, Progress, Ready, SourceMode, Variant};
use vopre_protocol::{
    Empty, ExportFormat, GameSize, Initialize, InitializeParams, JobRun, JobRunParams, Language,
    MidiSettings, ModelCatalog, ModelsCatalog, Notification, SepMode, SongsList, Source, Stage,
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
    /// Download the models a separation quality and transcription size need.
    Models {
        #[arg(long, value_enum, default_value = "fast")]
        sep: SepArg,
        #[arg(long, value_enum, default_value = "small")]
        game: GameArg,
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
        /// Also export these project formats.
        #[arg(long, value_enum, value_delimiter = ',')]
        formats: Vec<FormatArg>,
        /// Separate again even if cached stems exist.
        #[arg(long)]
        no_cache: bool,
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

#[derive(Clone, Copy, ValueEnum)]
enum VariantArg {
    Auto,
    Cpu,
    Cu128,
}
#[derive(Clone, Copy, ValueEnum)]
enum LanguageArg {
    Zhtw,
    En,
    Ja,
}
#[derive(Clone, Copy, ValueEnum)]
enum SepArg {
    Fast,
    Quality,
}
#[derive(Clone, Copy, ValueEnum)]
enum GameArg {
    Small,
    Medium,
    Large,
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
            SepArg::Quality => SepMode::Quality,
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
            LanguageArg::En => Language::En,
            LanguageArg::Ja => Language::Ja,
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
        Cmd::Models { sep, game } => {
            let catalog = sidecar.call::<ModelsCatalog>(&Empty {})?;
            // Downloads happen here, not in the sidecar: it can go.
            sidecar.shutdown(Duration::from_secs(5));
            let required = catalog.required(sep.into(), game.into());
            if ensure_models(&data, &catalog, &required, cli.verbose, &interrupt.cancel)? {
                println!("done");
            } else {
                println!(
                    "all models for {} / {} are installed",
                    SepMode::from(sep).as_str(),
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
            formats,
            no_cache,
        } => {
            let source = match (source.file, source.url, source.song) {
                (Some(f), _, _) => Source::File(std::path::absolute(f)?),
                (_, Some(u), _) => Source::Url(u),
                (_, _, Some(s)) => Source::Song(s),
                _ => bail!("give --file, --url or --song"),
            };
            // Like the app: fetch what this job needs first, so it doesn't fail halfway.
            let catalog = sidecar.call::<ModelsCatalog>(&Empty {})?;
            let required = catalog.required(sep.into(), game.into());
            ensure_models(&data, &catalog, &required, cli.verbose, &interrupt.cancel)?;

            let params = JobRunParams {
                source,
                sep_mode: sep.into(),
                reuse_stem_cache: !no_cache,
                midi: MidiSettings {
                    game_model_size: game.into(),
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
                    println!("{}", result.summary_md);
                    println!("zip: {}", result.zip.display());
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
                            "the engine is missing models: {}\n  download them with: vopre-cli models --sep {} --game {}",
                            missing.join(", "),
                            SepMode::from(sep).as_str(),
                            GameSize::from(game).as_str()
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
    println!("  shared   {}", line(&catalog.shared));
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

impl Interrupt {
    fn install() -> Result<Self> {
        let cancel = CancelToken::new();
        let target: Arc<Mutex<Target>> = Arc::default();
        let presses = AtomicU32::new(0);
        let (token, tgt) = (cancel.clone(), target.clone());
        ctrlc::set_handler(move || {
            let (sidecar, request) = tgt.lock().unwrap().clone();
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
        self.target.lock().unwrap().0 = Some(sidecar);
    }

    /// Let Ctrl+C cancel this request.
    fn track(&self, id: RequestId) {
        self.target.lock().unwrap().1 = Some(id);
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
        Stage::Dereverb => "Removing reverb (for MIDI)",
        Stage::BeatGrid => "Detecting beats",
        Stage::AnalyzeKey => "Finding the key",
        Stage::PadStems => "Aligning stems to the bar grid",
        Stage::MainMidi => "Lead vocal → MIDI",
        Stage::BackingMidi => "Harmony → MIDI",
        Stage::PackZip => "Exporting and packing",
        Stage::Unknown => "Working",
    }
}
