//! Checks on the locale files: every key the code uses exists in every language, the
//! progress lines are complete, and placeholders match across languages.

use std::collections::{BTreeMap, BTreeSet};

use serde_yaml::Value;

use crate::stage_text::{self, MESSAGES_PER_STAGE};

const LOCALES: [&str; 5] = ["en", "zh-TW", "zh-CN", "ja", "ko"];

const SOURCES: [(&str, &str); 32] = [
    ("model_list.rs", include_str!("model_list.rs")),
    ("main.rs", include_str!("main.rs")),
    ("shell.rs", include_str!("shell.rs")),
    ("first_run.rs", include_str!("first_run.rs")),
    ("setup.rs", include_str!("setup.rs")),
    ("settings_view.rs", include_str!("settings_view.rs")),
    ("job/mod.rs", include_str!("job/mod.rs")),
    ("job/actions.rs", include_str!("job/actions.rs")),
    ("job/sidebar.rs", include_str!("job/sidebar.rs")),
    ("job/source_panel.rs", include_str!("job/source_panel.rs")),
    ("job/sep_panel.rs", include_str!("job/sep_panel.rs")),
    ("job/midi_panel.rs", include_str!("job/midi_panel.rs")),
    ("job/mmo_panel.rs", include_str!("job/mmo_panel.rs")),
    ("job/models_panel.rs", include_str!("job/models_panel.rs")),
    ("job/compute_card.rs", include_str!("job/compute_card.rs")),
    ("job/status.rs", include_str!("job/status.rs")),
    ("job/delete_song.rs", include_str!("job/delete_song.rs")),
    ("player/view.rs", include_str!("player/view.rs")),
    ("player/track.rs", include_str!("player/track.rs")),
    ("engine.rs", include_str!("engine.rs")),
    ("download_progress.rs", include_str!("download_progress.rs")),
    ("stage_text.rs", include_str!("stage_text.rs")),
    ("locale.rs", include_str!("locale.rs")),
    ("settings.rs", include_str!("settings.rs")),
    ("units.rs", include_str!("units.rs")),
    ("models/mod.rs", include_str!("models/mod.rs")),
    ("models/actions.rs", include_str!("models/actions.rs")),
    ("models/view.rs", include_str!("models/view.rs")),
    ("model_query.rs", include_str!("model_query.rs")),
    ("activity.rs", include_str!("activity.rs")),
    ("model_picker.rs", include_str!("model_picker.rs")),
    ("model_notes.rs", include_str!("model_notes.rs")),
];

/// `key → (locale → text)` for one locale file.
fn flatten(file: &str) -> BTreeMap<String, BTreeMap<String, String>> {
    fn walk(prefix: &str, value: &Value, out: &mut BTreeMap<String, BTreeMap<String, String>>) {
        let Value::Mapping(map) = value else {
            panic!("{prefix}: expected a mapping");
        };
        let is_leaf = map
            .iter()
            .all(|(k, v)| v.is_string() && LOCALES.contains(&k.as_str().unwrap_or("")));
        if is_leaf && !map.is_empty() {
            let texts = map
                .iter()
                .map(|(k, v)| {
                    (
                        k.as_str().unwrap().to_string(),
                        v.as_str().unwrap().to_string(),
                    )
                })
                .collect();
            out.insert(prefix.to_string(), texts);
            return;
        }
        for (k, v) in map {
            let key = match k {
                Value::String(s) => s.clone(),
                other => panic!("{prefix}: key {other:?} must be a string (quote it)"),
            };
            if prefix.is_empty() && key == "_version" {
                continue;
            }
            let path = if prefix.is_empty() {
                key
            } else {
                format!("{prefix}.{key}")
            };
            walk(&path, v, out);
        }
    }
    let value: Value = serde_yaml::from_str(file).expect("valid YAML");
    assert_eq!(
        value["_version"],
        Value::from(2),
        "locale files use format version 2"
    );
    let mut out = BTreeMap::new();
    walk("", &value, &mut out);
    out
}

fn all_keys() -> BTreeMap<String, BTreeMap<String, String>> {
    let mut keys = flatten(include_str!("../locales/app.yml"));
    keys.extend(flatten(include_str!("../locales/progress.yml")));
    keys
}

fn placeholders(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = text;
    while let Some(start) = rest.find("%{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else { break };
        out.insert(after[..end].to_string());
        rest = &after[end + 1..];
    }
    out
}

/// Literal keys in `t!("…")` calls (the format!-built stage keys are checked separately).
fn used_keys() -> BTreeSet<(String, &'static str)> {
    calls()
        .into_iter()
        .map(|(key, file, _)| (key, file))
        .collect()
}

/// Every `t!("key"…)` call: key, file, and whether it passes any arguments.
fn calls() -> BTreeSet<(String, &'static str, bool)> {
    let mut out = BTreeSet::new();
    for (file, source) in SOURCES {
        let mut rest = source;
        while let Some(pos) = rest.find("t!(") {
            let after = rest[pos + 3..].trim_start();
            // `format!(` and friends also end in "t!(".
            let standalone = rest[..pos]
                .chars()
                .next_back()
                .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
            if standalone
                && let Some(stripped) = after.strip_prefix('"')
                && let Some(end) = stripped.find('"')
            {
                let has_args = !stripped[end + 1..].trim_start().starts_with(')');
                out.insert((stripped[..end].to_string(), file, has_args));
            }
            rest = &rest[pos + 3..];
        }
    }
    out
}

#[test]
fn every_entry_has_all_locales_and_matching_placeholders() {
    for (key, texts) in all_keys() {
        for locale in LOCALES {
            let text = texts
                .get(locale)
                .unwrap_or_else(|| panic!("{key}: missing {locale}"));
            assert!(!text.trim().is_empty(), "{key}: empty {locale}");
        }
        let en = placeholders(&texts["en"]);
        for locale in LOCALES {
            assert_eq!(
                placeholders(&texts[locale]),
                en,
                "{key}: placeholders differ in {locale}"
            );
        }
    }
}

#[test]
fn every_key_used_in_the_code_exists() {
    let keys = all_keys();
    let used = used_keys();
    assert!(used.len() > 50, "the key scanner found too few keys");
    for (key, file) in used {
        assert!(
            keys.contains_key(&key),
            "{file}: t!(\"{key}\") is not in locales/"
        );
    }
}

#[test]
fn texts_with_placeholders_get_arguments() {
    let keys = all_keys();
    for (key, file, has_args) in calls() {
        if let Some(texts) = keys.get(&key) {
            let wanted = placeholders(&texts["en"]);
            assert!(
                has_args || wanted.is_empty(),
                "{file}: t!(\"{key}\") needs {wanted:?}"
            );
        }
    }
}

#[test]
fn every_stage_has_a_label_and_fifty_messages() {
    let keys = all_keys();
    for stage in stage_text::STAGES {
        let name = stage_text::key(stage);
        assert!(keys.contains_key(&format!("stage.{name}")), "stage.{name}");
        for n in 1..=MESSAGES_PER_STAGE {
            assert!(
                keys.contains_key(&format!("progress.{name}.{n}")),
                "progress.{name}.{n}"
            );
        }
        assert!(
            !keys.contains_key(&format!("progress.{name}.{}", MESSAGES_PER_STAGE + 1)),
            "progress.{name} has more than {MESSAGES_PER_STAGE} lines"
        );
    }
    assert!(keys.contains_key("stage.unknown"));
}

#[test]
fn runtime_lookup_switches_language() {
    use vopre_protocol::Stage;
    rust_i18n::set_locale("ja");
    let ja = stage_text::label(Stage::Dereverb);
    rust_i18n::set_locale("zh-TW");
    let zh = stage_text::label(Stage::Dereverb);
    rust_i18n::set_locale("zh-CN");
    let zh_cn = stage_text::label(Stage::Dereverb);
    rust_i18n::set_locale("ko");
    let ko = stage_text::label(Stage::Dereverb);
    assert_ne!(ja, zh);
    assert_ne!(ja, zh_cn);
    assert_ne!(zh, ko);
    rust_i18n::set_locale("en");
    let en = stage_text::label(Stage::Dereverb);
    assert_eq!(en, "Removing reverb");
    assert_eq!(zh, "人聲去混響");
    assert_eq!(zh_cn, "人声去混响");
    assert_eq!(ja, "リバーブ除去");
    assert_eq!(ko, "잔향 제거");
    assert!(stage_text::message(Stage::Export, 50).is_some_and(|m| !m.starts_with("progress.")));
}
