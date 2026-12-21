//! One-line notes on separation models (`notes/model_notes.toml`), in the UI language. Models
//! without a hand-written note get one built from what the catalog says about them.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use rust_i18n::t;
use vopre_protocol::SeparatorInfo;

#[derive(Debug, serde::Deserialize)]
struct Note {
    #[serde(default)]
    recommended: bool,
    en: String,
    #[serde(rename = "zh-TW")]
    zh_tw: String,
    #[serde(rename = "zh-CN")]
    zh_cn: String,
    ja: String,
    ko: String,
}

impl Note {
    fn text(&self, locale: &str) -> &str {
        match locale {
            "zh-TW" => &self.zh_tw,
            "zh-CN" => &self.zh_cn,
            "ja" => &self.ja,
            "ko" => &self.ko,
            _ => &self.en,
        }
    }
}

/// model id → note
type Notes = BTreeMap<String, Note>;

fn notes() -> &'static Notes {
    static NOTES: OnceLock<Notes> = OnceLock::new();
    NOTES.get_or_init(|| {
        toml::from_str(include_str!("../notes/model_notes.toml"))
            .expect("notes/model_notes.toml is valid")
    })
}

/// In the picker's "Recommended" filter.
pub fn is_recommended(id: &str) -> bool {
    notes().get(id).is_some_and(|n| n.recommended)
}

/// The note for a model in the current UI language.
pub fn note(id: &str, info: Option<&SeparatorInfo>) -> String {
    if let Some(note) = notes().get(id) {
        return note.text(&rust_i18n::locale()).to_owned();
    }
    let Some(info) = info else {
        return String::new();
    };
    let name = info.name.to_lowercase();
    let arch = info.arch.to_lowercase();
    if name.contains("roformer") {
        t!("model_note.auto.roformer").into_owned()
    } else if arch == "demucs" {
        t!("model_note.auto.demucs").into_owned()
    } else if arch == "vr" {
        t!("model_note.auto.vr").into_owned()
    } else if arch == "mdxc" {
        t!("model_note.auto.mdxc").into_owned()
    } else {
        t!("model_note.auto.mdx").into_owned()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_note_has_all_five_languages() {
        let notes = super::notes();
        assert!(notes.len() > 20);
        for (id, note) in notes {
            for locale in ["en", "zh-TW", "zh-CN", "ja", "ko"] {
                assert!(!note.text(locale).trim().is_empty(), "{id}: empty {locale}");
            }
        }
        assert!(super::is_recommended("Kim_Vocal_2.onnx"));
        assert!(!super::is_recommended("UVR_MDXNET_KARA.onnx"));
    }
}
