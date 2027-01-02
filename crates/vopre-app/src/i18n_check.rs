//! Checks on the locale files: every entry is complete in every language, and every key the code
//! uses exists. All `.rs` files under `src/` are read, so a new file needs no entry anywhere.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_yaml::Value;
use vopre_core::stages::{self, MESSAGES_PER_STAGE};
use vopre_protocol::{Language, Stage};

use crate::shared::stage_text;

const LOCALES: [&str; 5] = ["en", "zh-TW", "zh-CN", "ja", "ko"];

/// locale → text
type Texts = BTreeMap<String, String>;

/// `key → texts` for every entry.
fn entries() -> BTreeMap<String, Texts> {
    fn walk(prefix: &str, value: &Value, out: &mut BTreeMap<String, Texts>) {
        let Value::Mapping(map) = value else {
            panic!("{prefix}: expected a mapping");
        };
        let is_entry = !map.is_empty()
            && map
                .iter()
                .all(|(k, v)| v.is_string() && LOCALES.contains(&k.as_str().unwrap_or("")));
        if is_entry {
            let text = |value: &Value| value.as_str().unwrap().to_owned();
            let texts = map.iter().map(|(k, v)| (text(k), text(v))).collect();
            out.insert(prefix.to_owned(), texts);
            return;
        }
        for (key, value) in map {
            let Value::String(key) = key else {
                panic!("{prefix}: key {key:?} must be a string (quote it)");
            };
            if prefix.is_empty() && key == "_version" {
                continue;
            }
            let path = if prefix.is_empty() {
                key.to_owned()
            } else {
                format!("{prefix}.{key}")
            };
            walk(&path, value, out);
        }
    }
    let mut out = BTreeMap::new();
    for file in [
        include_str!("../locales/app.yml"),
        include_str!("../locales/progress.yml"),
    ] {
        let value: Value = serde_yaml::from_str(file).expect("valid YAML");
        assert_eq!(value["_version"], Value::from(2), "locale file format");
        walk("", &value, &mut out);
    }
    out
}

fn placeholders(text: &str) -> BTreeSet<&str> {
    text.split("%{")
        .skip(1)
        .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
        .collect()
}

fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let text = std::fs::read_to_string(&path).unwrap();
            out.push((path.display().to_string(), text));
        }
    }
}

/// Every `t!("key"…` call: key, file, and whether it passes any arguments.
fn calls() -> BTreeSet<(String, String, bool)> {
    let mut files = Vec::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut out = BTreeSet::new();
    for (file, source) in &files {
        // Comments and the scanner's own text aren't calls.
        if file.ends_with("i18n_check.rs") {
            continue;
        }
        let code: String = source
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .flat_map(|line| [line, "\n"])
            .collect();
        let mut rest = code.as_str();
        while let Some(pos) = rest.find("t!(") {
            let after = rest[pos + 3..].trim_start();
            // `format!(` and friends also end in "t!(".
            let standalone = !rest[..pos].ends_with(|c: char| c.is_alphanumeric() || c == '_');
            if standalone
                && let Some(stripped) = after.strip_prefix('"')
                && let Some(end) = stripped.find('"')
            {
                let has_args = !stripped[end + 1..].trim_start().starts_with(')');
                out.insert((stripped[..end].to_owned(), file.clone(), has_args));
            }
            rest = &rest[pos + 3..];
        }
    }
    out
}

#[test]
fn every_entry_has_all_locales_and_matching_placeholders() {
    for (key, texts) in entries() {
        for locale in LOCALES {
            let text = texts
                .get(locale)
                .unwrap_or_else(|| panic!("{key}: missing {locale}"));
            assert!(!text.trim().is_empty(), "{key}: empty {locale}");
        }
        for locale in LOCALES {
            assert_eq!(
                placeholders(&texts[locale]),
                placeholders(&texts["en"]),
                "{key}: placeholders differ in {locale}"
            );
        }
    }
}

#[test]
fn every_stage_has_a_label_and_its_messages() {
    let entries = entries();
    for stage in stages::ALL_STAGES {
        let name = stages::key(stage);
        assert!(
            entries.contains_key(&format!("stage.{name}")),
            "stage.{name}"
        );
        let progress = stages::progress_key(stage).expect("known stage has progress messages");
        for n in 1..=MESSAGES_PER_STAGE {
            let key = format!("progress.{progress}.{n}");
            assert!(entries.contains_key(&key), "{key}");
        }
        let extra = format!("progress.{progress}.{}", MESSAGES_PER_STAGE + 1);
        assert!(!entries.contains_key(&extra), "{extra} is never shown");
    }
    assert!(entries.contains_key("stage.unknown"));
}

#[test]
fn every_key_used_here_exists_and_gets_its_arguments() {
    let entries = entries();
    let calls = calls();
    assert!(
        calls.len() > 30,
        "the key scanner found only {}",
        calls.len()
    );
    for (key, file, has_args) in calls {
        let texts = entries
            .get(&key)
            .unwrap_or_else(|| panic!("{file}: t!(\"{key}\") is not in locales/"));
        let wanted = placeholders(&texts["en"]);
        assert!(
            has_args || wanted.is_empty(),
            "{file}: t!(\"{key}\") needs {wanted:?}"
        );
    }
}

#[test]
fn the_texts_are_built_in_and_switch_with_the_language() {
    let entries = entries();
    let mut seen = BTreeSet::new();
    for language in Language::ALL {
        rust_i18n::set_locale(language.locale());
        let label = stage_text::label(Stage::Dereverb);
        assert_eq!(label, entries["stage.dereverb"][language.locale()]);
        assert!(
            seen.insert(label),
            "{} has another's text",
            language.locale()
        );
    }
    rust_i18n::set_locale("en");
    assert!(stage_text::message(Stage::Export, 50).is_some_and(|m| !m.starts_with("progress.")));
}
