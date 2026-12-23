//! Text and number fields. Controlled like the other controls: `value` in, `on_change` out.

use nsh_base::{NumberInputElement, input, number_input as number_input_, theme};
use nsh_core::PointerEvents;
use nsh_core::element::color;
use nsh_core::prelude::*;

use super::{Icon, icon, rem, row};

fn field(
    name: impl IntoReactive<SharedString>,
    value: impl IntoReactive<String>,
    on_change: impl Fn(&str) + 'static,
) -> Input {
    let name = name.into_reactive();
    input()
        .label(move || name.get().to_string())
        .value(value)
        .on_change(move |text: &str| on_change(text))
        .text_sm()
        .placeholder_color(|| color(theme().muted_foreground.opacity(0.8)))
        .rounded(|| theme().radius)
        .border_1()
        .border_color(|| theme().input)
        .bg(|| theme().card.opacity(0.6))
        .focus(|s| s.border_color(|| theme().ring))
        .disabled_style(|s| s.opacity(0.5))
}

/// One line of text. Chain `.placeholder(..)`, `.disabled(..)`, `.on_submit(|t: &str| ..)` or
/// `.auto_focus(true)` as needed.
pub fn text_input(
    name: impl IntoReactive<SharedString>,
    value: impl IntoReactive<String>,
    on_change: impl Fn(&str) + 'static,
) -> Input {
    field(name, value, on_change)
        // Enter keeps the focus here; nsh's default takes it away.
        .submit_behavior(SubmitBehavior::Submit)
        .h(rem(2.0))
        .px_2()
}

/// Several lines (lyrics): `rows` lines high, then it scrolls.
pub fn text_area(
    name: impl IntoReactive<SharedString>,
    rows: f32,
    value: impl IntoReactive<String>,
    on_change: impl Fn(&str) + 'static,
) -> Input {
    field(name, value, on_change)
        .multiline(true)
        .h(rem(rows * 1.25 + 1.0))
        .p_2()
}

/// A [`text_input`] with a magnifier in front.
pub fn search_input(
    name: impl IntoReactive<SharedString>,
    value: impl IntoReactive<String>,
    on_change: impl Fn(&str) + 'static,
) -> View {
    let name = name.into_reactive();
    row()
        .gap_0()
        .child(
            text_input(name.clone(), value, on_change)
                .placeholder(move || name.get().to_string())
                .flex_1()
                .pl(rem(2.0)),
        )
        .child(
            view()
                .absolute()
                .left(px(10.0))
                .pointer_events(PointerEvents::None)
                .child(icon(Icon::Search, 0.875).text_color(|| theme().muted_foreground)),
        )
}

/// A number with − and + buttons. `None` is an empty field. While the user types, `on_change` may
/// report a number outside `min` and `max`; leaving the field corrects it and reports again.
pub fn number_input(
    name: impl IntoReactive<SharedString>,
    value: impl IntoReactive<Option<f64>>,
    (min, max, step): (f64, f64, f64),
    disabled: impl IntoReactive<bool>,
    on_change: impl Fn(Option<f64>) + 'static,
) -> NumberInputElement {
    let name = name.into_reactive();
    let value = value.into_reactive();
    let disabled = disabled.into_reactive();
    let disabled = computed(move || disabled.get());
    number_input_()
        .value(move || value.get())
        .min(min)
        .max(max)
        .step(step)
        .disabled(disabled)
        .accessibility_label(move || Some(name.get()))
        .on_change(move |v: &Option<f64>| on_change(*v))
        .opacity(move || if disabled.get() { 0.5_f32 } else { 1.0 })
        .h(rem(1.75))
        .w(rem(8.0))
        .flex_row()
        .rounded(|| theme().radius)
        .border_1()
        .border_color(|| theme().input)
        .bg(|| theme().card.opacity(0.6))
        .input_style(|s| s.flex_1().text_center().text_sm())
        .decrement_button_style(|s| s.w(rem(1.75)).items_center().justify_center())
        .increment_button_style(|s| s.w(rem(1.75)).items_center().justify_center())
        .decrement_button(icon(Icon::Minus, 0.75))
        .increment_button(icon(Icon::Plus, 0.75))
}
