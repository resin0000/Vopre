//! Proof-of-concept CLI: does what the app will do (set up the data folder, start the
//! sidecar, run jobs), without a UI. Handy for testing the sidecar from a terminal too.
//!
//! Ctrl+C once cancels the running job after its current step; twice stops the sidecar now.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use vopre_env::{DataDir, Progress, Ready, SourceMode, Variant};
use vopre_protocol::{
    Empty, ExportFormat, GameSize, Initialize, InitializeParams, JobRun, JobRunParams, Language,
    MidiSettings, ModelsDownload, ModelsDownloadParams, ModelsStatus, Notification, SepMode,
    SongsList, Source, Stage,
};
use vopre_sidecar::{Event, RequestId, Sidecar};

#[derive(Parser)]
#[command(
    version,
    about = "Vopre proof of concept: data folder + Python sidecar, no UI"
)]
struct Cli {
    /// The data folder that holds everything (uv, Python, models, songs, logs).
    #[arg(long, env = "VOPRE_DATA_DIR")]
    data_dir: PathBuf,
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
    /// Process a song.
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
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    let data = DataDir::open(&cli.data_dir).context("opening the data folder")?;
    let ready = setup(&cli, &data)?;
    if matches!(cli.command, Cmd::Setup) {
        println!("ready: {}", ready.env.dir.display());
        return Ok(());
    }

    let session = Session::start(&ready, cli.language.into(), cli.verbose)?;
    let sidecar = &session.sidecar;
    match cli.command {
        Cmd::Setup => unreachable!(),
        Cmd::Info => {
            let status = sidecar.call::<ModelsStatus>(&Empty {})?;
            for (group, items) in status.sep_modes.iter().chain(&status.game_sizes) {
                let marks: Vec<String> = items
                    .iter()
                    .map(|m| format!("{}{}", if m.installed { "✓ " } else { "✗ " }, m.id))
                    .collect();
                println!("  {group:<8} {}", marks.join(", "));
            }
            let shared: Vec<String> = status
                .shared
                .iter()
                .map(|m| format!("{}{}", if m.installed { "✓ " } else { "✗ " }, m.id))
                .collect();
            println!("  shared   {}", shared.join(", "));
        }
        Cmd::Models { sep, game } => {
            let status = sidecar.call::<ModelsStatus>(&Empty {})?;
            let items = status.missing_for(sep.into(), game.into());
            if items.is_empty() {
                println!(
                    "all models for {} / {} are installed",
                    SepMode::from(sep).as_str(),
                    GameSize::from(game).as_str()
                );
            } else {
                println!("downloading: {}", items.join(", "));
                let pending = sidecar.request::<ModelsDownload>(&ModelsDownloadParams { items })?;
                session.track(pending.id());
                pending.wait()?;
                println!("done");
            }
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
            session.track(pending.id());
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

fn setup(cli: &Cli, data: &DataDir) -> Result<Ready> {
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
    eprintln!(
        "data: {}  variant: {} ({reason})",
        data.root().display(),
        variant.extra()
    );
    let mut last_pct = None;
    let mut progress = |p: Progress| match p {
        Progress::Step(s) => eprintln!("» {s}"),
        Progress::Download { what, done, total } if total > 0 => {
            let pct = done * 100 / total;
            if last_pct != Some(pct) {
                last_pct = Some(pct);
                eprint!(
                    "\r  {what}: {pct:3}% of {:.1} MB",
                    total as f64 / 1_048_576.0
                );
                if done == total {
                    eprintln!();
                }
            }
        }
        Progress::Download { .. } => {}
        Progress::Log(line) => {
            if cli.verbose || !line.starts_with(' ') {
                eprintln!("  uv: {line}");
            }
        }
    };
    let started = Instant::now();
    let ready = vopre_env::ensure_ready(data, &mode, variant, &mut progress)?;
    log::info!("setup checked in {:?}", started.elapsed());
    Ok(ready)
}

/// A running sidecar plus the thread that prints its events.
struct Session {
    sidecar: Arc<Sidecar>,
    current: Arc<Mutex<Option<RequestId>>>,
}

impl Session {
    fn start(ready: &Ready, language: Language, verbose: bool) -> Result<Self> {
        let started = Instant::now();
        let (sidecar, events) = Sidecar::spawn(ready.sidecar_command())?;
        let sidecar = Arc::new(sidecar);
        std::thread::spawn(move || print_events(events, verbose));

        let current: Arc<Mutex<Option<RequestId>>> = Arc::default();
        let (sc, cur) = (sidecar.clone(), current.clone());
        let mut presses = 0;
        ctrlc::set_handler(move || {
            presses += 1;
            match (*cur.lock().unwrap(), presses) {
                (Some(id), 1) => {
                    eprintln!("\ncancelling after the current step… (Ctrl+C again to stop now)");
                    let _ = sc.cancel(id);
                }
                _ => {
                    eprintln!("\nstopping the sidecar");
                    sc.kill();
                    std::process::exit(130);
                }
            }
        })?;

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
        Ok(Self { sidecar, current })
    }

    /// Let Ctrl+C cancel this request.
    fn track(&self, id: RequestId) {
        *self.current.lock().unwrap() = Some(id);
    }
}

fn print_events(events: flume::Receiver<Event>, verbose: bool) {
    let mut last_stage = None;
    let mut last_item = (None, 0u64);
    for event in events {
        match event {
            Event::Notification(Notification::JobProgress(p)) => {
                if last_stage != Some(p.stage) {
                    last_stage = Some(p.stage);
                    println!("[{:3.0}%] {}", p.fraction * 100.0, stage_label(p.stage));
                }
            }
            Event::Notification(Notification::ModelsProgress(p)) if p.total > 0 => {
                let pct = p.done * 100 / p.total;
                if last_item.0 != p.item || pct >= last_item.1 + 10 || p.done == p.total {
                    last_item = (p.item.clone(), pct);
                    println!(
                        "  {}: {pct}% of {:.0} MB",
                        p.item.unwrap_or_default(),
                        p.total as f64 / 1_048_576.0
                    );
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

/// The app will localize these and rotate the playful messages from assets/i18n.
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
