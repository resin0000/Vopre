//! Checks on the texts this crate uses. The locale files are vopre-app's, whose own checks cover
//! that every entry is complete in every language; these cover the keys used here. All `.rs` files
//! under `src/` are read, so a new file needs no entry anywhere.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_yaml::Value;
use vopre_protocol::{Language, Stage};

use crate::shared::stage_text;

const LOCALES: [&str; 5] = ["en", "zh-TW", "zh-CN", "ja", "ko"];

/// `key → English text` for every entry that has all five languages.
fn keys() -> BTreeMap<String, String> {
    fn walk(prefix: &str, value: &Value, out: &mut BTreeMap<String, String>) {
        let Value::Mapping(map) = value else { return };
        if LOCALES.iter().all(|locale| value[*locale].is_string()) {
            out.insert(prefix.to_owned(), value["en"].as_str().unwrap().to_owned());
            return;
        }
        for (key, value) in map {
            let Some(key) = key.as_str() else { continue };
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
        include_str!("../../vopre-app/locales/app.yml"),
        include_str!("../../vopre-app/locales/progress.yml"),
    ] {
        walk("", &serde_yaml::from_str(file).unwrap(), &mut out);
    }
    out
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
fn every_key_used_here_exists_and_gets_its_arguments() {
    let keys = keys();
    let calls = calls();
    assert!(
        calls.len() > 30,
        "the key scanner found only {}",
        calls.len()
    );
    for (key, file, has_args) in calls {
        let text = keys
            .get(&key)
            .unwrap_or_else(|| panic!("{file}: t!(\"{key}\") is not in vopre-app/locales"));
        assert!(
            has_args || !text.contains("%{"),
            "{file}: t!(\"{key}\") needs the arguments of {text:?}"
        );
    }
}

/// The path given to `rust_i18n::i18n!` is another crate's: make sure the texts really are in this
/// one.
#[test]
fn the_texts_are_built_in_and_switch_with_the_language() {
    let keys = keys();
    let mut seen = BTreeSet::new();
    for language in Language::ALL {
        rust_i18n::set_locale(language.locale());
        let label = stage_text::label(Stage::Dereverb);
        assert!(!label.starts_with("stage."), "{label}");
        assert!(
            seen.insert(label),
            "{} has another's text",
            language.locale()
        );
    }
    rust_i18n::set_locale("en");
    assert_eq!(stage_text::label(Stage::Dereverb), keys["stage.dereverb"]);
    assert!(stage_text::message(Stage::Export, 50).is_some_and(|m| !m.starts_with("progress.")));
}
