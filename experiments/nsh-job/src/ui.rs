//! The styled controls the job screen needs. nsh's own are unstyled, so this is a first piece of
//! the layer gpui-component gives Vopre today.

use nsh_base::{
    ButtonElement, SelectItem, SliderValue, button, checkbox, select, slider, switch, theme,
};
use nsh_core::GlassEffect;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

pub fn icon(markup: &'static str, size: f32) -> Svg {
    svg(ImageSrc::svg_markup(markup)).size(px(size))
}

pub fn success() -> AdaptiveColor {
    theme().color("success").unwrap_or(theme().primary)
}

pub fn label(content: impl IntoReactive<SharedString>) -> Text {
    text(content).text_sm()
}

pub fn muted(content: impl IntoReactive<SharedString>) -> Text {
    text(content)
        .text_xs()
        .text_color(move || theme().muted_foreground)
}

pub fn row() -> View {
    view().flex_row().items_center().gap_2()
}

/// A panel on the sidebar. Translucent, so the window's material shows through a little; not
/// glass itself, because it sits on the window's glass.
pub fn card() -> View {
    view()
        .p_3()
        .gap_3()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().border.opacity(0.7))
        .bg(move || {
            theme()
                .card
                .opacity(if crate::glass() == GlassEffect::None {
                    0.6
                } else {
                    0.35
                })
        })
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Outline,
}

pub fn push(
    kind: Kind,
    glyph: Option<&'static str>,
    title: impl Fn() -> String + Copy + 'static,
    disabled: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    let ink = move || match kind {
        Kind::Primary => theme().primary_foreground,
        Kind::Outline => theme().foreground,
    };
    button()
        .on_press(on_press)
        .disabled(disabled)
        .accessibility_label(move || Some(SharedString::from(title())))
        .h_8()
        .px_3()
        .gap_2()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || match kind {
            Kind::Primary => theme().primary,
            Kind::Outline => theme().input,
        })
        .bg(move || match kind {
            Kind::Primary => theme().primary,
            Kind::Outline => theme().card.opacity(0.5),
        })
        .opacity(move || if disabled() { 0.5_f32 } else { 1.0 })
        .active(|s| s.opacity(0.8))
        .children(glyph.map(|g| icon(g, 16.0).text_color(ink)))
        .child(text(title).text_sm().text_color(ink))
}

/// One of a few choices, side by side; the picked one is filled.
pub fn segments<T: Copy + PartialEq + 'static>(
    value: Signal<T>,
    options: Vec<(T, &'static str)>,
    disabled: impl Fn() -> bool + Copy + 'static,
) -> View {
    row().gap_1().children(options.into_iter().map(|(v, key)| {
        let on = move || value.get() == v;
        button()
            .on_press(move || value.set(v))
            .disabled(disabled)
            .accessibility_label(move || Some(SharedString::from(caption(key))))
            .flex_1()
            .h_7()
            .px_2()
            .items_center()
            .justify_center()
            .rounded(move || theme().radius)
            .border_1()
            .border_color(move || if on() { theme().primary } else { theme().input })
            .bg(move || {
                if on() {
                    theme().primary
                } else {
                    theme().card.opacity(0.4)
                }
            })
            .opacity(move || if disabled() { 0.5_f32 } else { 1.0 })
            .child(text(move || caption(key)).text_xs().text_color(move || {
                if on() {
                    theme().primary_foreground
                } else {
                    theme().foreground
                }
            }))
    }))
}

/// A locale key, or literal text when it starts with `=`.
fn caption(key: &str) -> String {
    key.strip_prefix('=')
        .map_or_else(|| t!(key), ToOwned::to_owned)
}

pub fn check(
    value: Signal<bool>,
    key: &'static str,
    disabled: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    checkbox()
        .checked(value)
        .disabled(disabled)
        .on_change(move |v: &bool| value.set(*v))
        .flex_row()
        .items_center()
        .gap_2()
        .opacity(move || if disabled() { 0.5_f32 } else { 1.0 })
        .indicator_style(|s| {
            s.size(px(16.0))
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .border_1()
                .border_color(move || theme().input)
                .checked(|s| s.bg(move || theme().primary))
        })
        .indicator(when(value, || {
            icon(include_str!("../icons/check.svg"), 12.0)
                .text_color(move || theme().primary_foreground)
        }))
        .child(label(move || t!(key)))
}

pub fn toggle(
    value: Signal<bool>,
    key: &'static str,
    disabled: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    switch()
        .checked(value)
        .disabled(disabled)
        .on_change(move |v: &bool| value.set(*v))
        .flex_row()
        .items_center()
        .gap_2()
        .opacity(move || if disabled() { 0.5_f32 } else { 1.0 })
        .track_style(|s| {
            s.w(px(36.0))
                .p(px(2.0))
                .rounded_full()
                .bg(move || theme().input)
                .checked(|s| s.bg(move || theme().primary))
        })
        .thumb_style(|s| {
            s.size(px(16.0))
                .rounded_full()
                .bg(move || theme().popover)
                .checked(|s| s.translate_x(px(16.0)))
        })
        .child(label(move || t!(key)))
}

pub fn range(
    value: Signal<f64>,
    (min, max, step): (f64, f64, f64),
    key: &'static str,
    disabled: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    slider()
        .value(move || SliderValue::Single(value.get()))
        .min(min)
        .max(max)
        .step(step)
        .disabled(disabled)
        .accessibility_label(move || Some(SharedString::from(t!(key))))
        .on_change(move |v: &SliderValue| value.set(v.end()))
        .flex_1()
        .opacity(move || if disabled() { 0.5_f32 } else { 1.0 })
        .track_style(|s| s.h(px(6.0)).rounded_full().bg(move || theme().input))
        .indicator_style(|s| s.h_full())
        .range_style(|s| s.rounded_full().bg(move || theme().primary))
        .thumb_style(|s| {
            s.size(px(16.0))
                .rounded_full()
                .bg(move || theme().popover)
                .border_1()
                .border_color(move || theme().primary)
        })
}

/// A drop-down. Its popup is near-opaque: text over text is hard to read on Acrylic.
pub fn pick(
    value: Signal<Option<SharedString>>,
    options: Vec<(&'static str, &'static str)>,
    name: &'static str,
    on_change: impl Fn(&str) + 'static,
) -> impl IntoElement {
    let titles = options.clone();
    select()
        .items(
            options
                .iter()
                .map(|(v, t)| SelectItem::new(*v, *t))
                .collect::<Vec<_>>(),
        )
        .value(move || value.get())
        .on_change(move |v: &Option<SharedString>| {
            value.set(v.clone());
            if let Some(v) = v {
                on_change(v);
            }
        })
        .accessibility_label(name)
        .offset(px(4.0))
        .popup_style(|s| {
            s.p_1()
                .min_w(px(120.0))
                .rounded(move || theme().radius)
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().popover)
                .text_color(move || theme().popover_foreground)
                .shadow_md()
        })
        .item_class("px-2 py-1 text-sm rounded-md focus:bg-accent selected:font-medium")
        .trigger(
            row()
                .h_7()
                .px_2()
                .rounded(move || theme().radius)
                .border_1()
                .border_color(move || theme().input)
                .bg(move || theme().card.opacity(0.5))
                .child(
                    text(move || {
                        let v = value.get();
                        titles
                            .iter()
                            .find(|(id, _)| Some(*id) == v.as_deref())
                            .map_or("", |(_, t)| *t)
                    })
                    .text_xs(),
                )
                .child(icon(include_str!("../icons/chevron-down.svg"), 12.0)),
        )
}
