//! Text and number fields. Controlled like the other controls: `value` in, `on_change` out.

use nsh_base::{NumberInputElement, input, number_input as number_input_};
use nsh_core::PointerEvents;
use nsh_core::element::{StyleRefinement, color};
use nsh_core::prelude::*;

use super::tokens::{
    accent_text, body_size, control_color, control_radius, divider_color, secondary_color,
    subtle_color, tertiary_color, text_color,
};
use super::{Face, Icon, face, icon, rem, row};

fn field(
    name: impl IntoReactive<SharedString>,
    value: impl IntoReactive<String>,
    on_change: impl Fn(&str) + 'static,
) -> Input {
    let name = name.into_reactive();
    let field = input()
        .label(move || name.get().to_string())
        .value(value)
        .on_change(move |text: &str| on_change(text));
    body_size(field)
        .text_color(text_color)
        .placeholder_color(|| color(tertiary_color()))
        .rounded(control_radius())
        .border_1()
        .border_color(divider_color)
        .bg(control_color)
        .focus(|s| s.border_color(accent_text))
        .disabled_style(|s| s.bg(subtle_color).text_color(tertiary_color))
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
        .px(rem(0.625))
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
        .p(rem(0.5))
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
                .left(rem(0.625))
                .pointer_events(PointerEvents::None)
                .child(icon(Icon::Search, 0.875).text_color(secondary_color)),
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
    let ink = move || {
        if disabled.get() {
            tertiary_color()
        } else {
            text_color()
        }
    };
    let sign = move || {
        if disabled.get() {
            tertiary_color()
        } else {
            secondary_color()
        }
    };
    let field = number_input_()
        .value(move || value.get())
        .min(min)
        .max(max)
        .step(step)
        .disabled(disabled)
        .accessibility_label(move || Some(name.get()))
        .on_change(move |v: &Option<f64>| on_change(*v));
    let step = |s: StyleRefinement| s.w(rem(2.0)).items_center().justify_center();
    face(field, || Face::Neutral, move || disabled.get())
        .h(rem(2.0))
        .w(rem(8.0))
        .flex_row()
        .rounded(control_radius())
        .focus_within(|s| s.outline(px(1.0)).outline_color(accent_text))
        .input_style(move |s| body_size(s.flex_1().text_center()).text_color(ink))
        .decrement_button_style(step)
        .increment_button_style(step)
        .decrement_button(icon(Icon::Minus, 0.875).text_color(sign))
        .increment_button(icon(Icon::Plus, 0.875).text_color(sign))
}
