//! The rows the cards are made of.

use nsh_core::prelude::*;

use crate::ui::{code, col, field_box, full_text_on_hover, label, row, secondary, with_hint};

/// A setting's name with its description behind an ⓘ.
pub(super) fn name_with_hint(
    name: impl IntoReactive<SharedString>,
    hint: impl IntoReactive<SharedString>,
) -> View {
    with_hint(label(name), hint)
}

/// What a row is about on the left, its controls on the right.
pub(super) fn setting(about: View, controls: impl IntoElement) -> View {
    row()
        .justify_between()
        .gap_3()
        .child(about.flex_1().min_w_0())
        .child(controls)
}

/// A name over a line that says how things are.
pub(super) fn name_with_state(
    name: impl IntoReactive<SharedString>,
    state: impl IntoReactive<SharedString>,
) -> View {
    col()
        .gap(px(2.0))
        .child(label(name))
        .child(secondary(state))
}

/// A folder, cut off at the edge, with the whole path on hover.
pub(super) fn path_box(path: impl IntoReactive<SharedString>) -> View {
    field_box()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .child(full_text_on_hover(path, code))
}
