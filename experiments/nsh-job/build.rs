//! Turns Vopre's own locale files into the JSON nsh's `Translations` reads, so the experiment
//! shows the app's real text without `nsh`'s command line tool.

use std::{env, fs, path::Path};

fn main() {
    let locales =
        Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../crates/vopre-app/locales");
    println!("cargo:rerun-if-changed={}", locales.display());
    let texts = rust_i18n_support::load_locales(locales.to_str().unwrap(), |_| false);
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("translations.json");
    fs::write(out, serde_json::to_string(&texts).unwrap()).unwrap();
}
