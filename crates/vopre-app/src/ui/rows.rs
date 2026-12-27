//! Rows: options in a grouped card, and the small pieces panels are made of.

use nsh_core::PointerEvents;
use nsh_core::prelude::*;

use super::tokens::{
    card_fill, card_line, card_radius, secondary_color, subtle_color, tertiary_color, text_color,
};
use super::{
    Icon, card_title, col, divider, focus_ring, icon, label, muted, rem, secondary, tooltip,
};

/// Options that belong together: their title above one card, whose rows ([`option_row`],
/// [`sub_row`]) are parted by lines.
pub fn group(title: impl IntoReactive<SharedString>, rows: impl IntoIterator<Item = View>) -> View {
    titled_group(card_title(title), rows)
}

/// A [`group`] with more than a text above it.
pub fn titled_group(title: impl IntoElement, rows: impl IntoIterator<Item = View>) -> View {
    col().child(title).child(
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

/// A row that leads to another page.
pub fn link_row(
    name: impl IntoReactive<SharedString>,
    caption: Option<Reactive<SharedString>>,
    disabled: impl IntoReactive<bool>,
    on_press: impl Fn() + 'static,
) -> View {
    let button = pressed_row(
        name,
        caption,
        1.0,
        disabled,
        || Icon::ChevronRight,
        on_press,
    );
    view().child(button)
}

/// A row that opens and closes those that follow it, `indent` rems in.
pub fn expander(name: impl IntoReactive<SharedString>, open: Signal<bool>, indent: f32) -> View {
    let chevron = move || {
        if open.get() {
            Icon::ChevronUp
        } else {
            Icon::ChevronDown
        }
    };
    let button = pressed_row(name, None, indent, false, chevron, move || {
        open.update(|open| *open = !*open);
    });
    view().child(button.expanded(move || Some(open.get())))
}

fn pressed_row(
    name: impl IntoReactive<SharedString>,
    caption: Option<Reactive<SharedString>>,
    indent: f32,
    disabled: impl IntoReactive<bool>,
    glyph: impl Fn() -> Icon + 'static,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    let name = name.into_reactive();
    let spoken = name.clone();
    let glyph = computed(move || Some(glyph()));
    let disabled = disabled.into_reactive();
    let off = computed(move || disabled.get());
    let ink =
        move |on: fn() -> AdaptiveColor| move || if off.get() { tertiary_color() } else { on() };
    nsh_base::button()
        .on_press(on_press)
        .disabled(off)
        .accessibility_label(move || Some(spoken.get()))
        .flex_row()
        .items_center()
        .gap(rem(1.0))
        .min_h(rem(3.25))
        .pl(rem(indent))
        .pr(rem(1.0))
        .py(rem(0.625))
        .rounded(card_radius())
        .hover(move |s| s.style_with(move |s| if off.get() { s } else { s.bg(subtle_color()) }))
        .focus_visible(focus_ring)
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap(rem(0.125))
                .child(label(name).text_color(ink(text_color)))
                .children(
                    caption.map(|caption| secondary(caption).text_color(ink(secondary_color))),
                ),
        )
        .child(dynamic(move || {
            let glyph = glyph.get();
            glyph.map(|glyph| icon(glyph, 0.875).text_color(ink(secondary_color)))
        }))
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
