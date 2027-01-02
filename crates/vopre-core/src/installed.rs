//! The installed models, whatever they are for.

use std::collections::HashSet;

use vopre_env::DataDir;
use vopre_protocol::{ModelCatalog, SepMode};

use crate::job::ModelRole;
use crate::library::presets_using;
use crate::settings::Tier;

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

/// Check which models are on disk. Largest first.
pub fn installed_models(data: &DataDir, catalog: &ModelCatalog) -> Vec<InstalledModule> {
    let all: Vec<&str> = catalog.models.keys().map(String::as_str).collect();
    let missing: HashSet<&str> = vopre_env::missing_models(data, catalog, &all)
        .into_iter()
        .collect();
    let known = vopre_env::known_sizes(data, catalog, &all);
    let mut modules: Vec<InstalledModule> = catalog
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
    modules.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    modules
}

/// Architecture, role and best preset of a model, derived from `models.catalog`.
fn describe(catalog: &ModelCatalog, id: &str) -> (String, Option<ModelRole>, Option<SepMode>) {
    let arch = catalog.model_arch(id).to_string();
    let role = catalog.model_role(id).map(ModelRole::from);
    let preset = if catalog.separators.contains_key(id) {
        presets_using(catalog, id).last().copied()
    } else {
        Tier::ALL
            .into_iter()
            .rev()
            .find(|tier| {
                catalog
                    .game_sizes
                    .get(tier.game().as_str())
                    .is_some_and(|ids| ids.iter().any(|x| x == id))
            })
            .map(SepMode::from)
    };
    (arch, role, preset)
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
            "duet_models": {"singers": ["duet.ckpt"]},
            "shared": ["dettato", "beat_this"],
            "models": {
                "custom_harmony": {
                    "name": "Custom Harmony",
                    "arch": "ONNX",
                    "role": "harmony_transcription",
                    "size_mb": 10,
                    "files": []
                }
            },
            "separators": {
                "v.ckpt": {"name": "V", "arch": "MDXC", "stems": ["vocals"], "sdr": {}, "steps": ["vocals"]},
                "d.ckpt": {"name": "D", "arch": " ", "stems": [], "sdr": {}, "steps": ["dereverb"]},
                "duet.ckpt": {"name": "Duet", "arch": "MDXC", "stems": ["singer_1", "singer_2"], "sdr": {}, "steps": []},
                "drums": {"name": "Drums", "arch": "Demucs", "stems": [], "sdr": {}, "steps": []}
            }
        }))
        .unwrap();
        let d = |id: &str| describe(&catalog, id);
        let step = |s| Some(ModelRole::Step(s));
        let quality = Some(SepMode::Quality);

        assert_eq!(d("v.ckpt"), ("MDXC".into(), step(SepStep::Vocals), quality));
        assert_eq!(d("d.ckpt"), ("AI".into(), step(SepStep::Dereverb), quality));
        assert_eq!(d("duet.ckpt"), ("MDXC".into(), Some(ModelRole::Duet), None));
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
        assert_eq!(
            d("custom_harmony"),
            ("ONNX".into(), Some(ModelRole::HarmonyTranscription), None)
        );
    }
}
