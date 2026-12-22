//! The installed models as Settings lists them, whatever they are for, and deleting one.

use std::collections::HashSet;

use vopre_env::DataDir;
use vopre_protocol::{ModelCatalog, SepMode};

use crate::job::ModelRole;
use crate::library::presets_using;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledModule {
    pub id: String,
    pub name: String,
    pub arch: String,
    /// What it is for; `None` for a separation model that fits no step.
    pub role: Option<ModelRole>,
    /// The best preset that uses it.
    pub preset: Option<SepMode>,
    pub bytes: u64,
}

#[derive(Debug, Default)]
pub struct InstalledModels {
    /// Largest first.
    pub modules: Vec<InstalledModule>,
    /// Waiting for the user to confirm deleting this one.
    pub pending_delete: Option<String>,
    pub deleting: Option<String>,
}

impl InstalledModels {
    /// Check which models are on disk.
    pub fn refresh(&mut self, data: &DataDir, catalog: &ModelCatalog) {
        let all: Vec<&str> = catalog.models.keys().map(String::as_str).collect();
        let missing: HashSet<&str> = vopre_env::missing_models(data, catalog, &all)
            .into_iter()
            .collect();
        let known = vopre_env::known_sizes(data, catalog, &all);
        self.modules = catalog
            .models
            .iter()
            .filter(|(id, _)| !missing.contains(id.as_str()))
            .map(|(id, spec)| {
                let (arch, role, preset) = describe(catalog, id);
                InstalledModule {
                    id: id.clone(),
                    name: catalog.display_name(id).to_string(),
                    arch,
                    role,
                    preset,
                    bytes: known
                        .get(id)
                        .copied()
                        .unwrap_or(u64::from(spec.size_mb) * 1024 * 1024),
                }
            })
            .collect();
        self.modules
            .sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    }

    pub fn total_bytes(&self) -> u64 {
        self.modules.iter().map(|m| m.bytes).sum()
    }

    /// Ask for a confirmation before deleting `id`. `busy`: a job or the library is using the
    /// models. Returns whether it was accepted.
    pub fn request_delete(&mut self, id: String, busy: bool) -> bool {
        let can = !busy && self.deleting.is_none();
        if can {
            self.pending_delete = Some(id);
        }
        can
    }

    /// The user confirmed; clear `deleting` when it has ended.
    pub fn begin_delete(&mut self, id: String) {
        self.pending_delete = None;
        self.deleting = Some(id);
    }
}

/// Architecture, role and best preset of a model.
fn describe(catalog: &ModelCatalog, id: &str) -> (String, Option<ModelRole>, Option<SepMode>) {
    if let Some(sep) = catalog.separators.get(id) {
        let arch = if sep.arch.trim().is_empty() {
            "AI"
        } else {
            &sep.arch
        };
        return (
            arch.to_string(),
            sep.steps.first().map(|step| ModelRole::Step(*step)),
            presets_using(catalog, id).last().copied(),
        );
    }

    let (arch, role, preset) = match id {
        "game:large" => ("ONNX", ModelRole::Transcription, Some(SepMode::Quality)),
        "game:medium" => ("ONNX", ModelRole::Transcription, Some(SepMode::Balanced)),
        "game:small" => ("ONNX", ModelRole::Transcription, Some(SepMode::Fast)),
        _ if id.starts_with("game:") => ("ONNX", ModelRole::Transcription, None),
        "audio-separator:lists" => ("Catalog", ModelRole::SepLists, None),
        "beat_this" => ("PyTorch", ModelRole::BeatDetection, None),
        "dettato" => ("PyTorch", ModelRole::HarmonyTranscription, None),
        "lyric:tifa" => ("PyTorch / ONNX", ModelRole::LyricAlign, None),
        "lyric:pinyin_asr" | "lyric:romaji_asr" => ("ONNX", ModelRole::LyricAsr, None),
        "lyric:kashi_g2p" => ("ONNX", ModelRole::LyricG2p, None),
        _ => ("AI", ModelRole::Shared, None),
    };
    (arch.to_string(), Some(role), preset)
}

#[cfg(test)]
mod tests {
    use vopre_protocol::SepStep;

    use super::*;

    #[test]
    fn describe_maps_arch_role_and_preset() {
        let catalog: ModelCatalog = serde_json::from_value(serde_json::json!({
            "sep_modes": {"fast": ["v.ckpt"], "quality": ["v.ckpt", "k.ckpt"]},
            "dereverb_tiers": {"quality": {"heavy": "d.ckpt"}},
            "game_sizes": {"large": ["game:large"]},
            "shared": ["dettato", "beat_this"],
            "models": {},
            "separators": {
                "v.ckpt": {"name": "V", "arch": "MDXC", "stems": ["vocals"], "sdr": {}, "steps": ["vocals"]},
                "d.ckpt": {"name": "D", "arch": " ", "stems": [], "sdr": {}, "steps": ["dereverb"]},
                "drums": {"name": "Drums", "arch": "Demucs", "stems": [], "sdr": {}, "steps": []}
            }
        }))
        .unwrap();
        let d = |id: &str| describe(&catalog, id);
        let step = |s| Some(ModelRole::Step(s));
        let quality = Some(SepMode::Quality);

        assert_eq!(d("v.ckpt"), ("MDXC".into(), step(SepStep::Vocals), quality));
        assert_eq!(d("d.ckpt"), ("AI".into(), step(SepStep::Dereverb), quality));
        assert_eq!(d("drums"), ("Demucs".into(), None, None));
        assert_eq!(
            d("game:large"),
            ("ONNX".into(), Some(ModelRole::Transcription), quality)
        );
        assert_eq!(
            d("game:huge"),
            ("ONNX".into(), Some(ModelRole::Transcription), None)
        );
        assert_eq!(
            d("dettato"),
            (
                "PyTorch".into(),
                Some(ModelRole::HarmonyTranscription),
                None
            )
        );
        assert_eq!(d("new"), ("AI".into(), Some(ModelRole::Shared), None));
    }

    #[test]
    fn deleting_needs_a_confirmation_and_goes_one_at_a_time() {
        let mut models = InstalledModels::default();
        assert!(!models.request_delete("a".into(), true));
        assert!(models.request_delete("a".into(), false));
        assert_eq!(models.pending_delete.as_deref(), Some("a"));
        models.begin_delete("a".into());
        assert_eq!(models.pending_delete, None);
        assert!(!models.request_delete("b".into(), false));
    }
}
