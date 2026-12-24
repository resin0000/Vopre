//! Rows: options in a grouped card, and the small pieces panels are made of.

use nsh_core::PointerEvents;
use nsh_core::prelude::*;

use super::tokens::{card_fill, card_line, card_radius};
use super::{card_title, col, divider, label, muted, rem, secondary, tooltip};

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
    let words = view()
        .gap(rem(0.125))
        .child(label(name))
        .children(caption.map(secondary));
    custom_row(words, control)
}

/// An [`option_row`] with more than a name and a caption at its start.
pub fn custom_row(words: impl IntoElement, control: impl IntoElement) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(rem(1.0))
        .min_h(rem(3.25))
        .px(rem(1.0))
        .py(rem(0.625))
        .child(view().flex_1().min_w_0().child(words))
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

/// The value beside a slider.
pub fn value_text(content: impl IntoReactive<SharedString>) -> Text {
    muted(content).text_sm().tabular_nums()
}
