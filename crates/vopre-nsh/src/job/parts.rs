//! Small pieces several panels of this screen use.

use nsh_base::theme;
use nsh_core::PointerEvents;
use nsh_core::prelude::*;

use crate::ui::{muted, rem, row, tooltip};

/// The title of a small card or of a part of one.
pub(super) fn small_title(content: impl IntoReactive<SharedString>) -> Text {
    text(content).text_xs().font_weight(FontWeight::SEMIBOLD)
}

/// A name that may be cut off; hovering shows `full` (a path).
pub(super) fn name_with_path(
    name: impl IntoReactive<SharedString>,
    full: impl IntoReactive<SharedString>,
    look: impl FnOnce(Reactive<SharedString>) -> Text,
) -> View {
    view()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .tooltip(tooltip(full))
        .child(look(name.into_reactive()).number_of_lines(1_u32))
}

/// `control` (a select) with `hint` in it while `empty`.
pub(super) fn with_placeholder(
    control: impl IntoElement,
    empty: impl IntoReactive<bool>,
    hint: impl Fn() -> Text + 'static,
) -> View {
    view()
        .flex_1()
        .min_w_0()
        .child(control)
        .child(when(empty, move || {
            view()
                .absolute()
                .inset_0()
                .pl_2()
                .pr(rem(1.75))
                .justify_center()
                .pointer_events(PointerEvents::None)
                .child(hint().number_of_lines(1_u32))
        }))
}

/// A slider's row: what it sets, the slider, its value.
pub(super) fn slider_row(
    name: impl IntoElement,
    slider: impl IntoElement,
    value_width: f32,
    value: Text,
) -> View {
    row()
        .gap_3()
        .child(view().flex_none().child(name))
        .child(view().flex_1().min_w_0().child(slider))
        .child(view().flex_none().w(rem(value_width)).child(value))
}

/// The line above the next part of an opened card.
pub(super) fn ruled(part: View) -> View {
    part.pt_2().border_t_1().border_color(|| theme().border)
}

/// The value beside a slider.
pub(super) fn value_text(content: impl IntoReactive<SharedString>) -> Text {
    muted(content).text_sm().tabular_nums()
}
