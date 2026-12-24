//! Controls that pick a value. All are controlled: they show `value` and report what the user
//! asks for to `on_change`, where the screen stores it.

use nsh_base::{
    CheckboxElement, SelectEvent, SelectItem, SliderElement, SliderValue, SwitchElement,
    checkbox as checkbox_, radio, radio_group as radio_group_, select as select_,
    slider as slider_, switch as switch_,
};
use nsh_core::element::StyleRefinement;
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use super::face::hovered;
use super::tokens::{
    accent, body_size, card_radius, control_radius, control_radius_outer, floating_small,
    groove_color, knob_shadow, on_accent, outline_color, raised_color, secondary_color,
    subtle_color, tertiary_color, text_color, track_line,
};
use super::{Face, Icon, button_face, face, full_text_on_hover, icon, label, rem, row, tooltip};

/// One thing to pick, with its text.
#[must_use]
pub struct Choice<T> {
    value: T,
    text: Reactive<SharedString>,
    tooltip: Option<Reactive<SharedString>>,
    disabled: Reactive<bool>,
}

impl<T> Choice<T> {
    pub fn new(value: T, text: impl IntoReactive<SharedString>) -> Self {
        Self {
            value,
            text: text.into_reactive(),
            tooltip: None,
            disabled: Reactive::Static(false),
        }
    }

    pub fn tooltip(mut self, text: impl IntoReactive<SharedString>) -> Self {
        self.tooltip = Some(text.into_reactive());
        self
    }

    /// Only this one; the control's own `disabled` turns off all.
    pub fn disabled(mut self, disabled: impl IntoReactive<bool>) -> Self {
        self.disabled = disabled.into_reactive();
        self
    }
}

/// The color of a control's text.
fn ink(off: Memo<bool>) -> impl Fn() -> AdaptiveColor + Copy + 'static {
    move || {
        if off.get() {
            tertiary_color()
        } else {
            text_color()
        }
    }
}

/// The accent, for the part of a control that shows it is on.
fn on_color(off: Memo<bool>) -> impl Fn() -> AdaptiveColor + Copy + 'static {
    move || if off.get() { groove_color() } else { accent() }
}

/// One of a few choices, side by side in a recessed track; the picked one has a button's face.
/// `name` is what screen readers call the group. As wide as its texts, or more if it is given a
/// width: the choices share it.
pub fn segments<T: Clone + PartialEq + 'static>(
    name: impl IntoReactive<SharedString>,
    value: impl IntoReactive<T>,
    choices: impl IntoIterator<Item = Choice<T>>,
    disabled: impl IntoReactive<bool>,
    on_change: impl Fn(T) + 'static,
) -> View {
    let name = name.into_reactive();
    let value = value.into_reactive();
    let current = signal_like(move || value.get());
    let disabled = signal_like_bool(disabled);
    let on_change = std::rc::Rc::new(on_change);
    row()
        .p(rem(0.1875))
        .gap(rem(0.125))
        .rounded(control_radius_outer())
        .bg(subtle_color)
        .style_with(|s| s.shadow(track_line()))
        .role(AccessibilityRole::Radiogroup)
        .label(move || name.get().to_string())
        .children(choices.into_iter().map(|choice| {
            let Choice {
                value,
                text: title,
                tooltip: hint,
                disabled: one_off,
            } = choice;
            let own = value.clone();
            let on = computed(move || current.with(|current| current.as_ref() == Some(&own)));
            let off = computed(move || disabled.get() || one_off.get());
            let (spoken, on_change) = (title.clone(), on_change.clone());
            // Room beside the text, which goes first when there is little.
            let side = || view().w(rem(0.625)).flex_grow(1.0).flex_shrink(1000.0);
            let kind = move || {
                if on.get() {
                    Face::Picked
                } else {
                    Face::Unpicked
                }
            };
            let segment = nsh_base::button()
                .on_press(move || {
                    if !on.get_untracked() {
                        on_change(value.clone());
                    }
                })
                .disabled(off)
                .selected(on)
                .role(AccessibilityRole::Radio)
                .accessibility_label(move || Some(spoken.get()))
                .flex_grow(1.0)
                .flex_shrink(1.0)
                .min_w_0()
                .h(rem(1.625))
                .px(rem(0.25))
                .flex_row()
                .items_center()
                .rounded(control_radius())
                .group()
                .focus_visible(focus_ring);
            let segment = button_face(segment, kind, move || off.get())
                .child(side())
                .child(
                    body_size(text(title))
                        .flex_shrink(1.0)
                        .number_of_lines(1_u32)
                        .text_color(move || match (off.get(), on.get()) {
                            (true, _) => tertiary_color(),
                            (false, true) => text_color(),
                            (false, false) => secondary_color(),
                        })
                        .group_hover(move |s| s.text_color(ink(off))),
                )
                .child(side());
            match hint {
                Some(hint) => segment.tooltip(tooltip(hint)),
                None => segment,
            }
        }))
}

/// A memo of a value that may not be `Default`.
fn signal_like<T: PartialEq + 'static>(f: impl Fn() -> T + 'static) -> Memo<Option<T>> {
    computed(move || Some(f()))
}

fn signal_like_bool(value: impl IntoReactive<bool>) -> Memo<bool> {
    let value = value.into_reactive();
    computed(move || value.get())
}

/// The ring around what the keyboard is on, for `.focus_visible(..)` of a control made elsewhere.
pub fn focus_ring(s: StyleRefinement) -> StyleRefinement {
    s.outline(px(2.0))
        .outline_color(text_color)
        .outline_offset(px(1.0))
}

/// The frame of a checkbox or radio button.
fn frame(on: Memo<bool>, off: Memo<bool>) -> impl Fn() -> AdaptiveColor + Copy + 'static {
    move || match (on.get(), off.get()) {
        (true, _) => on_color(off)(),
        (false, true) => groove_color(),
        (false, false) => outline_color(),
    }
}

/// What is on the accent in a control.
fn mark(off: Memo<bool>) -> impl Fn() -> AdaptiveColor + Copy + 'static {
    move || {
        if off.get() {
            tertiary_color()
        } else {
            on_accent()
        }
    }
}

/// A box to tick, with its text.
pub fn checkbox(
    value: impl IntoReactive<bool>,
    title: impl IntoReactive<SharedString>,
    disabled: impl IntoReactive<bool>,
    on_change: impl Fn(bool) + 'static,
) -> CheckboxElement {
    let value = signal_like_bool(value);
    let disabled = signal_like_bool(disabled);
    let title = title.into_reactive();
    let spoken = title.clone();
    checkbox_()
        .checked(value)
        .disabled(disabled)
        .accessibility_label(move || Some(spoken.get()))
        .on_change(move |v: &bool| on_change(*v))
        .flex_row()
        .items_center()
        .gap(rem(0.5))
        .indicator_style(move |s| {
            s.size(rem(1.0))
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(rem(0.25))
                .border_1()
                .border_color(frame(value, disabled))
                .checked(move |s| s.bg(on_color(disabled)))
        })
        .indicator(when(value, move || {
            icon(Icon::Check, 0.75).text_color(mark(disabled))
        }))
        .rounded(rem(0.25))
        .focus_visible(focus_ring)
        .child(label(title).flex_shrink(1.0).text_color(ink(disabled)))
}

/// An on/off switch, with its text. In a row that has its name already, give it an empty text and
/// `.accessibility_label(..)`.
pub fn switch(
    value: impl IntoReactive<bool>,
    title: impl IntoReactive<SharedString>,
    disabled: impl IntoReactive<bool>,
    on_change: impl Fn(bool) + 'static,
) -> SwitchElement {
    let value = signal_like_bool(value);
    let disabled = signal_like_bool(disabled);
    let title = title.into_reactive();
    let spoken = title.clone();
    let unnamed = matches!(&title, Reactive::Static(title) if title.is_empty());
    switch_()
        .checked(value)
        .disabled(disabled)
        .accessibility_label(move || Some(spoken.get()))
        .on_change(move |v: &bool| on_change(*v))
        .flex_row()
        .items_center()
        .gap(rem(0.5))
        .track_style(move |s| {
            s.w(rem(2.5))
                .flex_none()
                .p(rem(0.125))
                .rounded_full()
                .bg(groove_color)
                .checked(move |s| s.bg(on_color(disabled)))
        })
        .thumb_style(move |s| {
            s.size(rem(1.0))
                .rounded_full()
                .style_with(knob(0.12, disabled))
                .checked(|s| s.translate_x(rem(1.25)))
        })
        .rounded_full()
        .focus_visible(focus_ring)
        .children((!unnamed).then(|| label(title).flex_shrink(1.0).text_color(ink(disabled))))
}

/// The knob of a switch or slider: white, with a hairline of this strength.
fn knob(line: f32, off: Memo<bool>) -> impl Fn(StyleRefinement) -> StyleRefinement + 'static {
    move |s| {
        if off.get() {
            // Opaque: the track runs under it.
            s.bg(AdaptiveColor::rgb(0xBDBDBD, 0x8A8A8A))
        } else {
            s.bg(rgb(0xFF_FFFF)).shadow(knob_shadow(line))
        }
    }
}

/// A slider from `min` to `max`; it takes the free width of its row. `on_change` runs all along a
/// drag; add `.on_change_end(|v: &SliderValue| ..)` for something that should wait for the end.
pub fn slider(
    name: impl IntoReactive<SharedString>,
    value: impl IntoReactive<f64>,
    (min, max, step): (f64, f64, f64),
    disabled: impl IntoReactive<bool>,
    on_change: impl Fn(f64) + 'static,
) -> SliderElement {
    let name = name.into_reactive();
    let value = value.into_reactive();
    let disabled = signal_like_bool(disabled);
    slider_()
        .value(move || SliderValue::Single(value.get()))
        .min(min)
        .max(max)
        .step(step)
        .disabled(disabled)
        .accessibility_label(move || Some(name.get()))
        .on_change(move |v: &SliderValue| on_change(v.end()))
        .flex_1()
        .track_style(|s| s.h(rem(0.25)).rounded_full().bg(groove_color))
        .indicator_style(|s| s.h_full())
        .range_style(move |s| s.rounded_full().bg(on_color(disabled)))
        .thumb_style(move |s| {
            s.size(rem(1.125))
                .rounded_full()
                .style_with(knob(0.18, disabled))
        })
        .thumb_class(
            "focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-ring",
        )
}

/// How many drop-downs are open.
#[derive(Clone, Copy, Default)]
struct OpenSelects(usize);

/// Whether a drop-down is open. Tracked. For shortcuts: the keys are the list's then.
pub fn select_open() -> bool {
    global::<OpenSelects>().with(|open| open.0 > 0)
}

/// A drop-down of `choices`, a closure so that texts and items follow what it reads. Shows
/// nothing while `value` is none of them. Give it a width with a view around it.
pub fn select<T: Clone + PartialEq + 'static>(
    name: impl IntoReactive<SharedString>,
    value: impl IntoReactive<Option<T>>,
    choices: impl Fn() -> Vec<(T, String)> + 'static,
    disabled: impl IntoReactive<bool>,
    on_change: impl Fn(T) + 'static,
) -> impl IntoElement {
    let name = name.into_reactive();
    let value = value.into_reactive();
    let disabled = signal_like_bool(disabled);
    let choices = computed(choices);
    let open = std::cell::Cell::new(false);
    let note_open = std::rc::Rc::new(move |now: bool| {
        if open.replace(now) != now {
            global::<OpenSelects>().update(|open| match now {
                true => open.0 += 1,
                false => open.0 -= 1,
            });
        }
    });
    // It can go while its list is open.
    let gone = note_open.clone();
    cleanup(move || gone(false));
    // nsh's select knows items by a string: their position.
    let picked = computed(move || {
        let value = value.get()?;
        choices.with(|all| all.iter().position(|(one, _)| *one == value))
    });
    let title = move || {
        picked
            .get()
            .and_then(|ix| choices.with(|all| all.get(ix).map(|c| c.1.clone())))
            .unwrap_or_default()
    };
    select_()
        .items(move || {
            choices.with(|all| {
                all.iter()
                    .enumerate()
                    .map(|(ix, (_, title))| SelectItem::new(ix.to_string(), title.clone()))
                    .collect::<Vec<_>>()
            })
        })
        .value(move || picked.get().map(|ix| SharedString::from(ix.to_string())))
        .on_change(move |id: &Option<SharedString>| {
            let ix = id.as_ref().and_then(|id| id.parse::<usize>().ok());
            let chosen = ix.and_then(|ix| {
                choices.with_untracked(|all| all.get(ix).map(|(one, _)| one.clone()))
            });
            if let Some(chosen) = chosen {
                on_change(chosen);
            }
        })
        .on_open_change(move |event: &SelectEvent| {
            if let SelectEvent::OpenChange(now, _) = event {
                note_open(*now);
            }
        })
        .disabled(disabled)
        .accessibility_label(move || Some(name.get()))
        .offset(px(4.0))
        .popup_style(|s| {
            // Opaque: text over text is hard to read on Acrylic.
            floating_small(s)
                .p(rem(0.25))
                .min_w(rem(7.5))
                .max_h(rem(22.5))
                .rounded(card_radius())
                .bg(raised_color)
                .text_color(text_color)
        })
        .item_class("focus:bg-accent selected:font-medium")
        .item_style(|s| {
            body_size(s)
                .px(rem(0.5))
                .py(rem(0.3125))
                .rounded(control_radius())
        })
        .rounded(control_radius())
        .focus_visible(focus_ring)
        .trigger(
            face(row(), || Face::Neutral, move || disabled.get())
                .hover(hovered(|| Face::Neutral, move || disabled.get()))
                .h(rem(2.0))
                .pl(rem(0.75))
                .pr(rem(0.625))
                .justify_between()
                .rounded(control_radius())
                // A long title is cut off short of the arrow. Nothing picked, no empty bubble.
                .child(view().flex_1().min_w_0().child(when(
                    move || picked.with(Option::is_some),
                    move || {
                        full_text_on_hover(title, |title| label(title).text_color(ink(disabled)))
                    },
                )))
                .child(icon(Icon::ChevronDown, 0.875).text_color(move || {
                    if disabled.get() {
                        tertiary_color()
                    } else {
                        secondary_color()
                    }
                })),
        )
}

/// Choices one below the other, each with room for a longer text.
pub fn radio_group<T: Clone + PartialEq + 'static>(
    name: impl IntoReactive<SharedString>,
    value: impl IntoReactive<T>,
    choices: impl IntoIterator<Item = Choice<T>>,
    disabled: impl IntoReactive<bool>,
    on_change: impl Fn(T) + 'static,
) -> impl IntoElement {
    let name = name.into_reactive();
    let value = value.into_reactive();
    let current = signal_like(move || value.get());
    let disabled = signal_like_bool(disabled);
    let on_change = std::rc::Rc::new(on_change);
    radio_group_()
        .axis(Axis::Vertical)
        .accessibility_label(move || Some(name.get()))
        .gap(rem(0.5))
        .children(choices.into_iter().map(|choice| {
            let Choice {
                value,
                text: title,
                tooltip: hint,
                disabled: one_off,
            } = choice;
            let own = value.clone();
            let on = computed(move || current.with(|current| current.as_ref() == Some(&own)));
            let off = computed(move || disabled.get() || one_off.get());
            let (spoken, on_change) = (title.clone(), on_change.clone());
            let option = radio()
                .checked(on)
                .disabled(off)
                .accessibility_label(move || Some(spoken.get()))
                .on_change(move |_: &bool| on_change(value.clone()))
                .flex_row()
                .items_center()
                .gap(rem(0.5))
                .rounded(rem(0.25))
                .focus_visible(focus_ring)
                .child(
                    view()
                        .size(rem(1.0))
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .border_1()
                        .border_color(frame(on, off))
                        .child(when(on, move || {
                            view().size(rem(0.5)).rounded_full().bg(on_color(off))
                        })),
                )
                .child(label(title).flex_shrink(1.0).text_color(ink(off)));
            match hint {
                Some(hint) => option.tooltip(tooltip(hint)),
                None => option,
            }
        }))
}
