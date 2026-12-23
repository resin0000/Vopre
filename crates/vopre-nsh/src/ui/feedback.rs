//! What tells the user how things are: messages, progress, tags.

use nsh_base::{progress, theme};
use nsh_core::prelude::*;

use super::{
    Icon, basics,
    basics::{danger_color, success_color, warning_color},
    icon, label, rem,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Info,
    Success,
    Warning,
    Danger,
}

impl Tone {
    pub fn color(self) -> AdaptiveColor {
        match self {
            Self::Neutral => theme().muted_foreground,
            Self::Info => basics::info_color(),
            Self::Success => success_color(),
            Self::Warning => warning_color(),
            Self::Danger => danger_color(),
        }
    }

    pub(super) fn icon(self) -> Icon {
        match self {
            Self::Neutral | Self::Info => Icon::Info,
            Self::Success => Icon::CircleCheck,
            Self::Warning => Icon::TriangleAlert,
            Self::Danger => Icon::CircleX,
        }
    }
}

/// A message that stays: a colored frame with an icon. Add buttons or more text with
/// `.child(..)`; they go in the same row.
pub fn alert(tone: Tone, message: impl IntoReactive<SharedString>) -> View {
    let message = message.into_reactive();
    let spoken = message.clone();
    view()
        .role(AccessibilityRole::Alert)
        .label(move || spoken.get().to_string())
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded(|| theme().radius)
        .border_1()
        .border_color(move || tone.color().opacity(0.6))
        .bg(move || tone.color().opacity(0.12))
        .child(icon(tone.icon(), 1.0).text_color(move || tone.color()))
        .child(label(message).flex_1().min_w_0())
}

/// A progress bar. `fraction` is 0 to 1; `None` while the amount isn't known.
pub fn progress_bar(
    name: impl IntoReactive<SharedString>,
    fraction: impl IntoReactive<Option<f32>>,
) -> impl IntoElement {
    let name = name.into_reactive();
    let fraction = fraction.into_reactive();
    let fraction = computed(move || fraction.get());
    let known = computed(move || fraction.get().is_some());
    dynamic(move || {
        let (name, known) = (name.clone(), known.get());
        let bar = progress()
            .value(move || fraction.get().unwrap_or(0.0) * 100.0)
            .indeterminate(!known)
            .accessibility_label(move || Some(name.get()))
            .track_style(|s| {
                s.h(px(6.0))
                    .rounded_full()
                    .overflow_hidden()
                    .bg(|| theme().secondary)
            })
            .indicator_style(move |s| {
                // Without an amount: the whole bar, dimmed.
                s.h_full()
                    .rounded_full()
                    .bg(move || theme().primary.opacity(if known { 1.0 } else { 0.35 }))
            });
        if known { bar } else { bar.animate_pulse() }
    })
}

/// Turning while something is under way. `size` in rems.
pub fn spinner(size: f32) -> Svg {
    icon(Icon::Loader, size).animate_spin()
}

/// A small framed word: a state or a kind.
pub fn tag(tone: Tone, content: impl IntoReactive<SharedString>) -> View {
    view()
        .flex_none()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(move || tone.color().opacity(0.5))
        .bg(move || tone.color().opacity(0.1))
        .child(
            text(content)
                .text_xs()
                .number_of_lines(1_u32)
                .text_color(move || match tone {
                    Tone::Neutral => theme().foreground,
                    _ => tone.color(),
                }),
        )
}

/// A key or shortcut, written as the system writes it: `kbd("mod+enter")`.
pub fn kbd(keystroke: &str) -> View {
    view()
        .flex_none()
        .px(px(5.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(|| theme().border)
        .bg(|| theme().muted)
        .child(
            text(key_label(keystroke))
                .text_xs()
                .text_color(|| theme().muted_foreground),
        )
}

/// A gray bar in place of a line that is still loading, `width` rems wide.
pub fn skeleton(width: f32) -> View {
    view()
        .w(rem(width))
        .h(rem(1.0))
        .rounded(px(4.0))
        .bg(|| theme().secondary)
        .animate_pulse()
}
