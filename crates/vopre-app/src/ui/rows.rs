//! Rows: options in a grouped card, and the small pieces panels are made of.

use nsh_core::PointerEvents;
use nsh_core::prelude::*;

use super::tokens::{card_fill, card_line, card_radius, divider_color};
use super::{card_title, col, divider, label, muted, rem, row, secondary, tooltip};

/// Options that belong together: their title above one card, whose rows ([`option_row`],
/// [`sub_row`]) are parted by lines.
pub fn group(title: impl IntoReactive<SharedString>, rows: impl IntoIterator<Item = View>) -> View {
    col().child(card_title(title)).child(
        view()
            .rounded(card_radius())
            .border_1()
            .border_color(card_line)
            .bg(card_fill)
            .children(rows.into_iter().enumerate().map(|(ix, row)| {
                view()
                    .children((ix > 0).then(|| divider().mx(rem(1.0))))
                    .child(row)
            })),
    )
}

/// One option: its name, an optional caption below it, and its control at the end.
pub fn option_row(
    name: impl IntoReactive<SharedString>,
    caption: Option<Reactive<SharedString>>,
    control: impl IntoElement,
) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(rem(1.0))
        .min_h(rem(3.25))
        .px(rem(1.0))
        .py(rem(0.625))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap(rem(0.125))
                .child(label(name))
                .children(caption.map(secondary)),
        )
        .child(view().flex_none().child(control))
}

/// An [`option_row`] that belongs to the one above it: indented.
pub fn sub_row(
    name: impl IntoReactive<SharedString>,
    caption: Option<Reactive<SharedString>>,
    control: impl IntoElement,
) -> View {
    option_row(name, caption, control).pl(rem(2.5))
}

/// A name that may be cut off; hovering shows `full` (a path).
pub fn name_with_path(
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
pub fn with_placeholder(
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
                .pl(rem(0.75))
                .pr(rem(2.0))
                .justify_center()
                .pointer_events(PointerEvents::None)
                .child(hint().number_of_lines(1_u32))
        }))
}

/// A slider's row: what it sets, the slider, its value.
pub fn slider_row(
    name: impl IntoElement,
    slider: impl IntoElement,
    value_width: f32,
    value: Text,
) -> View {
    row()
        .gap(rem(0.75))
        .child(view().flex_none().child(name))
        .child(view().flex_1().min_w_0().child(slider))
        .child(view().flex_none().w(rem(value_width)).child(value))
}

/// The line above the next part of an opened card.
pub fn ruled(part: View) -> View {
    part.pt(rem(0.5)).border_t_1().border_color(divider_color)
}

/// The value beside a slider.
pub fn value_text(content: impl IntoReactive<SharedString>) -> Text {
    muted(content).text_sm().tabular_nums()
}
