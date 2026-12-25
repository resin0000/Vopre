//! What tells the user how things are: messages, progress, tags.

use nsh_base::progress;
use nsh_core::element::Animation;
use nsh_core::prelude::*;

use super::tokens::{
    accent, accent_text, card_line, control_color, control_radius, danger_color, divider_color,
    groove_color, secondary_color, subtle_color, success_color, warning_color,
};
use super::{Icon, card_title, icon, label, muted, rem, row};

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
            Self::Neutral => secondary_color(),
            Self::Info => accent_text(),
            Self::Success => success_color(),
            Self::Warning => warning_color(),
            Self::Danger => danger_color(),
        }
    }

    /// The color as a fill under text.
    fn tint(self) -> AdaptiveColor {
        if self == Self::Neutral {
            return subtle_color();
        }
        let color = self.color();
        AdaptiveColor {
            light: color.light.alpha(0.10),
            dark: color.dark.alpha(0.14),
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

/// An info bar, a message that stays: tinted, with an icon. Add a button or more text with
/// `.child(..)`; they go in the same row.
pub fn alert(tone: Tone, message: impl IntoReactive<SharedString>) -> View {
    let message = message.into_reactive();
    let spoken = message.clone();
    info_bar(tone, move || spoken.get().to_string()).child(label(message).flex_1().min_w_0())
}

/// An [`alert`] with room for a longer message under its title.
pub fn titled_alert(
    tone: Tone,
    title: impl IntoReactive<SharedString>,
    message: impl IntoReactive<SharedString>,
) -> View {
    let (title, message) = (title.into_reactive(), message.into_reactive());
    let spoken = (title.clone(), message.clone());
    info_bar(tone, move || {
        format!("{}: {}", spoken.0.get(), spoken.1.get())
    })
    .items_start()
    .py(rem(0.75))
    .child(
        view()
            .flex_1()
            .min_w_0()
            .gap(rem(0.25))
            .child(card_title(title))
            .child(label(message).selectable(true)),
    )
}

fn info_bar(tone: Tone, spoken: impl Fn() -> String + 'static) -> View {
    view()
        .role(AccessibilityRole::Alert)
        .label(spoken)
        .flex_row()
        .items_center()
        .gap(rem(0.75))
        .min_h(rem(3.0))
        .px(rem(1.0))
        .py(rem(0.5))
        .rounded(control_radius())
        .border_1()
        .border_color(card_line)
        .bg(move || tone.tint())
        .child(icon(tone.icon(), 1.0).text_color(move || tone.color()))
}

/// How much of a bar without an amount moves, and how long it takes from end to end.
const MOVING: f32 = 0.4;
const MOVING_MS: f32 = 1500.0;

/// A progress bar. `fraction` is 0 to 1; `None` while the amount isn't known: a part moves along
/// it then, or, where the user asked for less motion, all of it is dimmed.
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
        let moving = !known && !reduce_motion();
        let bar = progress()
            .value(move || fraction.get().unwrap_or(0.0) * 100.0)
            .indeterminate(!known)
            .accessibility_label(move || Some(name.get()))
            .track_style(|s| {
                s.h(rem(0.25))
                    .rounded_full()
                    .overflow_hidden()
                    .bg(groove_color)
            })
            .indicator_style(move |s| {
                let share = if moving || known { 1.0 } else { 0.35 };
                let s = if moving { s.w(px(0.0)) } else { s };
                s.h_full()
                    .rounded_full()
                    .bg(move || accent().opacity(share))
            });
        view().child(bar).children(moving.then(moving_part))
    })
}

/// Runs along the bar it is laid over.
fn moving_part() -> View {
    let width = signal(px(0.0));
    view()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .rounded_full()
        .accessible(false)
        .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width))
        .child(dynamic(move || {
            let width = width.get().0;
            let at = animated_value(-MOVING * width);
            let timing = Timing::new(MOVING_MS, Easing::EaseInOut);
            let run = Animation::timing(&at, width, timing).looped(None);
            let _ = run.start();
            cleanup(move || run.stop());
            view()
                .h_full()
                .w(px(MOVING * width))
                .rounded_full()
                .bg(accent)
                .bind_translate_x(&at)
        }))
}

/// Turning while something is under way. `size` in rems.
pub fn spinner(size: f32) -> Svg {
    icon(Icon::Loader, size).animate_spin()
}

/// A small word on a tint: a state or a kind.
pub fn tag(tone: Tone, content: impl IntoReactive<SharedString>) -> View {
    view()
        .flex_none()
        .px(rem(0.5))
        .py(rem(0.125))
        .rounded(rem(0.25))
        .bg(move || tone.tint())
        .child(
            text(content)
                .text_xs()
                .number_of_lines(1_u32)
                .text_color(move || tone.color()),
        )
}

/// A key or a mouse button and what it does: "[Right-click] Paste". Screen readers hear `spoken`
/// instead of the two parts.
pub fn key_hint(
    key_icon: Icon,
    key: impl IntoReactive<SharedString>,
    action: impl IntoReactive<SharedString>,
    spoken: impl IntoReactive<SharedString>,
) -> View {
    let keycap = view()
        .flex_row()
        .items_center()
        .flex_none()
        .gap(rem(0.25))
        .px(rem(0.375))
        .py(rem(0.125))
        .rounded(rem(0.25))
        .border_1()
        .border_color(divider_color)
        .bg(control_color)
        .child(icon(key_icon, 1.0).text_color(secondary_color))
        .child(muted(key).number_of_lines(1_u32));
    row()
        .accessible(true)
        .label(spoken)
        .child(keycap)
        .child(muted(action))
}

/// A gray bar in place of a line that is still loading, `width` rems wide.
pub fn skeleton(width: f32) -> View {
    view()
        .w(rem(width))
        .h(rem(1.0))
        .rounded(rem(0.25))
        .bg(groove_color)
        .animate_pulse()
}
