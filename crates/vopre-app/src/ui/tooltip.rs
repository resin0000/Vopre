//! Hints shown while the pointer rests on something (or the keyboard focuses it).

use nsh_core::prelude::*;

use super::choice::focus_ring;
use super::tokens::{control_radius, floating_small, raised_color, secondary_color, text_color};
use super::{Icon, icon, rem, row};

/// The bubble to give an element's `.tooltip(..)`. Long text wraps.
pub fn tooltip(content: impl IntoReactive<SharedString>) -> nsh_base::TooltipElement {
    floating_small(nsh_base::tooltip())
        .max_w(rem(22.0))
        .px(rem(0.625))
        .py(rem(0.375))
        .rounded(control_radius())
        .bg(raised_color)
        .child(
            text(content)
                .text_xs()
                .font_family(crate::i18n::ui_font)
                .text_color(text_color),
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
        .focus_visible(focus_ring)
        .tooltip(tooltip(content))
        .child(icon(Icon::Info, 0.875).text_color(secondary_color))
}

/// `label` followed by an [`info_hint`].
pub fn with_hint(label: impl IntoElement, hint: impl IntoReactive<SharedString>) -> View {
    row().gap(rem(0.25)).child(label).child(info_hint(hint))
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
