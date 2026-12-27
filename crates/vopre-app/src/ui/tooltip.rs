//! Hints shown while the pointer rests on something (or the keyboard focuses it).

use nsh_core::prelude::*;

use super::rem;
use super::tokens::{control_radius, floating_small, raised_color, text_color};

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
