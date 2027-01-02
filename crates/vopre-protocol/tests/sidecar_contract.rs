//! Cross-language contract tests between `vopre-protocol` (Rust) and `vopre_sidecar` (Python).
//!
//! Runs completely offline against `sidecar/tests/data/download_checks.json` using the checkout's
//! `sidecar/.venv` Python. Catches wire-format drift (`PROTOCOL_VERSION`, `Stage`, `Language`,
//! `ModelCatalog`, `JobRunParams`, and `required_for` vs `models.required`) as soon as either
//! side changes.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::{Value, json};
use vopre_protocol::{
    CustomSep, DereverbStrength, DuetMode, ExportFormat, GameSize, JobMode, JobRunParams, Language,
    LyricLanguage, LyricSettings, MidiModelPlan, MidiSettings, MmoFormat, ModelCatalog,
    PROTOCOL_VERSION, QuantizeGrid, QuantizeMode, SepMode, SepStep, Source, Stage,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}_{}_{}", std::process::id(), nanos));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sidecar_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../sidecar")
}

fn venv_python(sidecar: &Path) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("VOPRE_SIDECAR_PYTHON") {
        let candidate = PathBuf::from(p);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let rel = if cfg!(windows) {
        Path::new(".venv/Scripts/python.exe")
    } else {
        Path::new(".venv/bin/python")
    };
    let candidate = sidecar.join(rel);
    candidate.is_file().then_some(candidate)
}

#[derive(Deserialize)]
struct SidecarReport {
    protocol: u32,
    stages: Vec<String>,
    languages: Vec<String>,
    catalog: Value,
    cases: BTreeMap<String, Vec<String>>,
}

const PROBE_SCRIPT: &str = r#"
import json, sys
from pathlib import Path
from vopre_sidecar import api, i18n, models, progress

in_path, out_path = Path(sys.argv[1]), Path(sys.argv[2])
payload = json.loads(in_path.read_text(encoding="utf-8"))

catalog = models.catalog(allow_network=False)
checked = {}
for name, params in payload["cases"].items():
    source = api._source(params.get("source"))
    mode = str(params.get("mode", "separate")).strip().lower()
    assert mode in ("separate", "mmo"), f"{name}: bad mode {mode!r}"
    options = api._job_options(params, source, mode)
    needed = models.required(
        options.sep_mode,
        options.midi.game_model_size,
        options.custom_sep,
        options.dereverb,
        mode=mode,
        run_main_midi=options.run_main_midi,
        run_backing_midi=options.run_backing_midi,
        duet=options.duet,
    )
    lyric = params.get("lyric")
    if mode == "separate" and isinstance(lyric, dict) and lyric.get("enabled"):
        options.midi.lyric_options = api._lyric_options(lyric)
        needed.extend(api._lyric_models(options))
    checked[name] = list(dict.fromkeys(needed))

report = {
    "protocol": api.PROTOCOL_VERSION,
    "stages": list(progress.STAGES),
    "languages": sorted(i18n.LANGUAGES),
    "catalog": catalog,
    "cases": checked,
}
out_path.write_text(json.dumps(report, ensure_ascii=False), encoding="utf-8")
"#;

fn base_job(source: Source) -> JobRunParams {
    JobRunParams {
        source,
        mode: JobMode::Separate,
        sep_mode: SepMode::Fast,
        custom_sep: None,
        dereverb: None,
        run_main_midi: true,
        run_backing_midi: true,
        mmo_backing_gain_db: 0.0,
        mmo_format: MmoFormat::Wav,
        use_gpu: true,
        gpu_limit_pct: 100,
        inst_file: None,
        inst_url: None,
        output_dir: None,
        lyric: None,
        reuse_stem_cache: true,
        keep_video: false,
        duet: None,
        midi: MidiSettings::default(),
    }
}

#[test]
fn rust_protocol_matches_python_sidecar() {
    let sidecar = sidecar_root();
    let Some(python) = venv_python(&sidecar) else {
        if std::env::var_os("VOPRE_REQUIRE_SIDECAR_CONTRACT").is_some() {
            panic!("sidecar/.venv python not found under {}", sidecar.display());
        }
        eprintln!(
            "sidecar/.venv not found under {}; skipping cross-language contract test",
            sidecar.display()
        );
        return;
    };

    let tmp = TempDir::new("vopre_contract");
    let models_dir = tmp.path().join("models");
    fs::create_dir_all(&models_dir).unwrap();
    fs::copy(
        sidecar.join("tests/data/download_checks.json"),
        models_dir.join("download_checks.json"),
    )
    .unwrap();

    // Representative JobRunParams exercising every mode, enum, optional field and source shape.
    let mut cases: BTreeMap<&str, JobRunParams> = BTreeMap::new();
    cases.insert("separate_default", base_job(Source::File("song.flac".into())));
    cases.insert(
        "separate_full_options",
        JobRunParams {
            source: Source::Url("https://www.youtube.com/watch?v=dQw4w9WgXcQ".into()),
            sep_mode: SepMode::Quality,
            dereverb: Some("UVR-DeEcho-DeReverb.pth".into()),
            inst_url: Some("https://www.youtube.com/watch?v=inst1234567".into()),
            output_dir: Some("out".into()),
            keep_video: true,
            use_gpu: false,
            gpu_limit_pct: 60,
            lyric: Some(LyricSettings {
                enabled: true,
                language: LyricLanguage::Ja,
                include_romanization: true,
                reference_lyrics: "きっとね".into(),
            }),
            midi: MidiSettings {
                game_model_size: GameSize::Large,
                auto_backing_voices: false,
                backing_voices: 3,
                manual_bpm: 128.5,
                remember_bpm: true,
                quantize_strength: 0.6,
                quantize_mode: QuantizeMode::Soft,
                quantize_grid: QuantizeGrid::ThirtySecond,
                export_formats: vec![
                    ExportFormat::Dawproject,
                    ExportFormat::Rpp,
                    ExportFormat::Musicxml,
                ],
            },
            ..base_job(Source::File("unused".into()))
        },
    );
    cases.insert(
        "separate_custom_stems_only",
        JobRunParams {
            sep_mode: SepMode::Custom,
            custom_sep: Some(CustomSep {
                vocals: "Kim_Vocal_2.onnx".into(),
                karaoke: "UVR_MDXNET_KARA_2.onnx".into(),
            }),
            run_main_midi: false,
            run_backing_midi: false,
            midi: MidiSettings {
                quantize_grid: QuantizeGrid::SixtyFourth,
                ..MidiSettings::default()
            },
            ..base_job(Source::File("song.wav".into()))
        },
    );
    cases.insert(
        "separate_redo_main_only_zh_lyrics",
        JobRunParams {
            source: Source::Song {
                name: "Demo".into(),
                dir: Some("songs/Demo".into()),
            },
            run_main_midi: true,
            run_backing_midi: false,
            dereverb: Some("UVR-De-Reverb-aufr33-jarredou.pth".into()),
            lyric: Some(LyricSettings {
                enabled: true,
                language: LyricLanguage::Zh,
                include_romanization: false,
                reference_lyrics: "我們".into(),
            }),
            ..base_job(Source::File("unused".into()))
        },
    );
    cases.insert(
        "separate_backing_only",
        JobRunParams {
            sep_mode: SepMode::Balanced,
            run_main_midi: false,
            run_backing_midi: true,
            ..base_job(Source::File("song.mp3".into()))
        },
    );
    cases.insert(
        "mmo_mp3",
        JobRunParams {
            mode: JobMode::Mmo,
            sep_mode: SepMode::Balanced,
            mmo_backing_gain_db: -3.5,
            mmo_format: MmoFormat::Mp3,
            ..base_job(Source::File("song.flac".into()))
        },
    );
    cases.insert(
        "mmo_flac_saved_song",
        JobRunParams {
            source: Source::Song {
                name: "Demo".into(),
                dir: None,
            },
            mode: JobMode::Mmo,
            mmo_format: MmoFormat::Flac,
            ..base_job(Source::File("unused".into()))
        },
    );
    cases.insert(
        "separate_duet_male_female",
        JobRunParams {
            duet: Some(DuetMode::MaleFemale),
            ..base_job(Source::File("song.flac".into()))
        },
    );
    cases.insert(
        "separate_duet_singers",
        JobRunParams {
            duet: Some(DuetMode::Singers),
            run_main_midi: false,
            run_backing_midi: false,
            ..base_job(Source::File("song.flac".into()))
        },
    );
    cases.insert(
        "mmo_duet_ignored",
        JobRunParams {
            mode: JobMode::Mmo,
            duet: Some(DuetMode::MaleFemale),
            ..base_job(Source::File("song.flac".into()))
        },
    );

    let in_path = tmp.path().join("in.json");
    let out_path = tmp.path().join("out.json");
    fs::write(&in_path, serde_json::to_vec(&json!({ "cases": cases })).unwrap()).unwrap();

    let output = Command::new(&python)
        .args(["-c", PROBE_SCRIPT])
        .arg(&in_path)
        .arg(&out_path)
        .env("PYTHONPATH", sidecar.join("src"))
        .env("VOPRE_DATA_DIR", tmp.path())
        .env("VOPRE_MODELS_DIR", &models_dir)
        .env("VOPRE_SONGS_DIR", tmp.path().join("songs"))
        .env("VOPRE_SONG_CACHE_DIR", tmp.path().join("cache/songs"))
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "sidecar contract probe failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let report: SidecarReport =
        serde_json::from_slice(&fs::read(&out_path).unwrap()).unwrap();

    // 1. Protocol version
    assert_eq!(report.protocol, PROTOCOL_VERSION);

    // 2. Every Python stage must map to a known Rust Stage variant
    for stage_name in &report.stages {
        let parsed: Stage = serde_json::from_value(json!(stage_name)).unwrap();
        assert_ne!(
            parsed,
            Stage::Unknown,
            "Python stage {stage_name:?} is missing from vopre_protocol::Stage"
        );
    }

    // 3. Every wire language code must match Language::ALL
    let mut rust_langs: Vec<String> = Language::ALL
        .iter()
        .map(|l| serde_json::to_value(l).unwrap().as_str().unwrap().to_owned())
        .collect();
    rust_langs.sort();
    assert_eq!(report.languages, rust_langs);

    // 4. Real offline models.catalog() must deserialize cleanly into ModelCatalog
    let catalog: ModelCatalog = serde_json::from_value(report.catalog).unwrap();
    for tier in [SepMode::Fast, SepMode::Balanced, SepMode::Quality] {
        for step in [SepStep::Vocals, SepStep::Karaoke] {
            let id = catalog
                .preset_model(tier, step)
                .unwrap_or_else(|| panic!("missing preset for {tier:?}/{step:?}"));
            assert!(catalog.models.contains_key(id), "missing model spec {id}");
        }
        for strength in [DereverbStrength::Balanced, DereverbStrength::Heavy] {
            let id = catalog
                .dereverb_model(tier, strength)
                .unwrap_or_else(|| panic!("missing dereverb for {tier:?}/{strength:?}"));
            assert!(catalog.models.contains_key(id), "missing model spec {id}");
        }
    }

    // 5. ModelCatalog::required_for_job must agree with Python on EVERY case (incl. lyrics & redo)
    for (name, params) in &cases {
        let rust_needed: Vec<&str> = catalog
            .required_for_job(params)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(
            rust_needed, report.cases[*name],
            "required_for_job diverged from Python for case {name}"
        );
    }

    // 6. Legacy ModelCatalog::required_for must also agree on non-lyric new-song jobs
    for name in [
        "separate_default",
        "separate_custom_stems_only",
        "separate_backing_only",
        "mmo_mp3",
    ] {
        let params = &cases[name];
        let rust_needed = catalog.required_for(
            params.mode,
            params.sep_mode,
            params.custom_sep.as_ref(),
            Some(MidiModelPlan {
                run_main: params.run_main_midi,
                run_backing: params.run_backing_midi,
                dereverb: params.dereverb.as_deref(),
                game_size: params.midi.game_model_size,
            }),
        );
        assert_eq!(
            rust_needed, report.cases[name],
            "required_for diverged for case {name}"
        );
    }
}
