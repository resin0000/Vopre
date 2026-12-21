//! UI language: which one to start with, and switching it at runtime.

use gpui_kit::App;
use vopre_protocol::Language;

/// Saved choice first, then the system language, then English.
pub fn initial_language(saved: Option<Language>, system: Option<&str>) -> Language {
    saved
        .or_else(|| system.and_then(Language::from_locale))
        .unwrap_or(Language::En)
}

pub fn system_locale() -> Option<String> {
    sys_locale::get_locale()
}

/// Switch the text of every window. The caller also tells the sidecar (`set_language`).
pub fn apply(language: Language, cx: &mut App) {
    gpui_kit::component::set_locale(language.locale());
    apply_font(language, cx);
    cx.refresh_windows();
}

/// Windows picks the UI font from the system language (Microsoft JhengHei UI on a zh-TW
/// system), which draws Japanese kanji with Chinese glyph shapes and the reverse. Use the
/// font made for the UI language. Call again after `Theme::change`, which may reset it.
pub fn apply_font(language: Language, cx: &mut App) {
    gpui_kit::component::Theme::global_mut(cx).font_family = ui_font(language).into();
}

#[cfg(target_os = "windows")]
fn ui_font(language: Language) -> &'static str {
    match language {
        Language::ZhTw => "Microsoft JhengHei UI",
        Language::ZhCn => "Microsoft YaHei UI",
        Language::Ja => "Yu Gothic UI",
        Language::Ko => "Malgun Gothic",
        Language::En => ".SystemUIFont",
    }
}

#[cfg(not(target_os = "windows"))]
fn ui_font(_: Language) -> &'static str {
    ".SystemUIFont"
}

/// Name shown in the language picker: always in the language itself.
pub fn native_name(language: Language) -> &'static str {
    language.native_name()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_choice_wins() {
        assert_eq!(
            initial_language(Some(Language::Ja), Some("zh-TW")),
            Language::Ja
        );
    }

    #[test]
    fn system_locale_is_used_when_nothing_is_saved() {
        assert_eq!(initial_language(None, Some("zh-Hant-TW")), Language::ZhTw);
        assert_eq!(initial_language(None, Some("zh-CN")), Language::ZhCn);
        assert_eq!(initial_language(None, Some("zh-Hans-SG")), Language::ZhCn);
        assert_eq!(initial_language(None, Some("ja-JP")), Language::Ja);
        assert_eq!(initial_language(None, Some("ko-KR")), Language::Ko);
        assert_eq!(initial_language(None, Some("en-GB")), Language::En);
    }

    #[test]
    fn unknown_or_missing_system_locale_falls_back_to_english() {
        assert_eq!(initial_language(None, Some("de-DE")), Language::En);
        assert_eq!(initial_language(None, None), Language::En);
    }
}
