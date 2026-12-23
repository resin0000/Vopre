//! Hints shown while the pointer rests on something (or the keyboard focuses it).

use nsh_base::theme;
use nsh_core::prelude::*;

use super::{Icon, icon, rem, row};

/// The bubble to give an element's `.tooltip(..)`. Long text wraps.
pub fn tooltip(content: impl IntoReactive<SharedString>) -> nsh_base::TooltipElement {
    nsh_base::tooltip()
        .max_w(rem(22.0))
        .px_3()
        .py_2()
        .rounded(|| theme().radius)
        .border_1()
        .border_color(|| theme().border)
        .bg(|| theme().popover)
        .shadow_md()
        .child(
            text(content)
                .text_xs()
                .font_family(crate::i18n::ui_font)
                .text_color(|| theme().popover_foreground),
        )
}

/// A small ⓘ that shows `content` when hovered: descriptions that would otherwise take a line of
/// their own under a control. Warnings stay visible instead of using this.
pub fn info_hint(content: impl IntoReactive<SharedString>) -> View {
    let content = content.into_reactive();
    let read = content.clone();
    view()
        .flex_none()
        .focusable(true)
        .role(AccessibilityRole::Image)
        .label(move || read.get().to_string())
        .rounded_full()
        .focus_visible(|s| s.outline(px(2.0)).outline_color(|| theme().ring))
        .tooltip(tooltip(content))
        .child(icon(Icon::Info, 0.875).text_color(|| theme().muted_foreground))
}

/// `label` followed by an [`info_hint`].
pub fn with_hint(label: impl IntoElement, hint: impl IntoReactive<SharedString>) -> View {
    row().gap(px(4.0)).child(label).child(info_hint(hint))
}

/// One line of text that may not fit (names and paths cut off at the edge): hovering shows all of
/// it. Style the text through `look`, e.g. `full_text_on_hover(path, code)`.
pub fn full_text_on_hover(
    content: impl IntoReactive<SharedString>,
    look: impl FnOnce(Reactive<SharedString>) -> Text,
) -> View {
    let content = content.into_reactive();
    view()
        .min_w_0()
        .overflow_hidden()
        .tooltip(tooltip(content.clone()))
        .child(look(content).number_of_lines(1_u32))
}
