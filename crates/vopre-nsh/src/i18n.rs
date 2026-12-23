//! UI language. The texts are vopre-app's `locales/*.yml` (one source for both apps), looked up
//! by rust-i18n. nsh runs a component once and then only re-runs what read a signal, so our
//! [`t!`](crate::t) also reads the language: any text given as a closure (`|| t!("…")`)
//! follows a language switch by itself.

use nsh_core::platform::Locale;
use nsh_core::prelude::*;
use vopre_protocol::Language;

/// `t!("key")` or `t!("key", name = value)` as a `String`, in the UI language. Give it to the UI
/// inside a closure so that it follows the language.
macro_rules! translate {
    ($($arg:tt)*) => {{
        $crate::i18n::track();
        ::rust_i18n::t!($($arg)*).into_owned()
    }};
}
pub(crate) use translate;

struct Current(Language);

impl Default for Current {
    /// What the texts are in already: `apply` sets that first, so at the start it needn't write
    /// the signal (nsh warns about writes while the first view is made).
    fn default() -> Self {
        Self(Language::from_locale(&rust_i18n::locale()).unwrap_or(Language::En))
    }
}

/// The UI language; reading it in a binding or an effect follows a switch.
pub fn language() -> Language {
    global::<Current>().with(|current| current.0)
}

/// Makes what runs now follow the language. Outside the UI (unit tests) it does nothing.
#[doc(hidden)]
pub fn track() {
    if let Some(current) = try_global::<Current>() {
        current.with(|_| ());
    }
}

/// Switch every text. Only the shell calls this; it also tells the engine (`set_language`).
pub fn apply(language: Language) {
    rust_i18n::set_locale(language.locale());
    // nsh's own texts (accessibility, dates).
    set_locale(Locale::parse(language.locale()));
    let current = global::<Current>();
    if current.with_untracked(|current| current.0 != language) {
        current.set(Current(language));
    }
}

/// Saved choice first, then the system language, then English.
pub fn initial_language(saved: Option<Language>, system: Option<&str>) -> Language {
    saved
        .or_else(|| system.and_then(Language::from_locale))
        .unwrap_or(Language::En)
}

pub fn system_locale() -> Option<String> {
    sys_locale::get_locale()
}

/// Windows picks the UI font from the system language (Microsoft JhengHei UI on a zh-TW
/// system), which draws Japanese kanji with Chinese glyph shapes and the reverse. Use the
/// font made for the UI language. Set on every surface root (`ui::surface`), so screens don't
/// need it.
pub fn ui_font() -> SharedString {
    font_for(language()).into()
}

#[cfg(target_os = "windows")]
fn font_for(language: Language) -> &'static str {
    match language {
        Language::ZhTw => "Microsoft JhengHei UI, system-ui",
        Language::ZhCn => "Microsoft YaHei UI, system-ui",
        Language::Ja => "Yu Gothic UI, system-ui",
        Language::Ko => "Malgun Gothic, system-ui",
        Language::En => "system-ui",
    }
}

#[cfg(not(target_os = "windows"))]
fn font_for(_: Language) -> &'static str {
    "system-ui"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_choice_wins_then_the_system_then_english() {
        assert_eq!(
            initial_language(Some(Language::Ja), Some("zh-TW")),
            Language::Ja
        );
        assert_eq!(initial_language(None, Some("zh-Hant-TW")), Language::ZhTw);
        assert_eq!(initial_language(None, Some("zh-Hans-SG")), Language::ZhCn);
        assert_eq!(initial_language(None, Some("ko-KR")), Language::Ko);
        assert_eq!(initial_language(None, Some("de-DE")), Language::En);
        assert_eq!(initial_language(None, None), Language::En);
    }
}
