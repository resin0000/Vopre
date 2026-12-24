//! Controls that pick a value. All are controlled: they show `value` and report what the user
//! asks for to `on_change`, where the screen stores it.

use nsh_base::{
    CheckboxElement, SelectEvent, SelectItem, SliderElement, SliderValue, SwitchElement,
    checkbox as checkbox_, radio, radio_group as radio_group_, select as select_,
    slider as slider_, switch as switch_, theme,
};
use nsh_core::element::StyleRefinement;
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use super::{Icon, full_text_on_hover, icon, label, rem, row, tooltip};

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

const OFF: f32 = 0.5;

/// One of a few choices, side by side; the picked one is filled. `name` is what screen readers
/// call the group. The choices share the width: give the view a width or let it grow.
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
        .gap_1()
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
                .flex_1()
                .min_w_0()
                .h(rem(1.75))
                .px_2()
                .items_center()
                .justify_center()
                .rounded(|| theme().radius)
                .border_1()
                .border_color(move || {
                    if on.get() {
                        theme().primary
                    } else {
                        theme().input
                    }
                })
                .bg(move || {
                    if on.get() {
                        theme().primary
                    } else {
                        theme().card.opacity(0.4)
                    }
                })
                .hover(move |s| {
                    s.bg(move || {
                        if on.get() {
                            theme().primary
                        } else {
                            theme().accent
                        }
                    })
                })
                .focus_visible(focus_ring)
                .opacity(move || if off.get() { OFF } else { 1.0 })
                .child(
                    text(title)
                        .text_xs()
                        .number_of_lines(1_u32)
                        .text_color(move || {
                            if on.get() {
                                theme().primary_foreground
                            } else {
                                theme().foreground
                            }
                        }),
                );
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

pub(super) fn focus_ring(s: StyleRefinement) -> StyleRefinement {
    s.outline(px(2.0))
        .outline_color(|| theme().ring)
        .outline_offset(px(1.0))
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
        .gap_2()
        .opacity(move || if disabled.get() { OFF } else { 1.0 })
        .indicator_style(move |s| {
            s.size(px(16.0))
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .border_1()
                .border_color(|| theme().input)
                .checked(|s| s.bg(|| theme().primary))
        })
        .indicator(when(value, || {
            icon(Icon::Check, 0.75).text_color(|| theme().primary_foreground)
        }))
        .rounded(px(4.0))
        .focus_visible(focus_ring)
        .child(label(title))
}

/// An on/off switch, with its text.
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
    switch_()
        .checked(value)
        .disabled(disabled)
        .accessibility_label(move || Some(spoken.get()))
        .on_change(move |v: &bool| on_change(*v))
        .flex_row()
        .items_center()
        .gap_2()
        .opacity(move || if disabled.get() { OFF } else { 1.0 })
        .track_style(|s| {
            s.w(px(36.0))
                .flex_none()
                .p(px(2.0))
                .rounded_full()
                .bg(|| theme().input)
                .checked(|s| s.bg(|| theme().primary))
        })
        .thumb_style(|s| {
            s.size(px(16.0))
                .rounded_full()
                .bg(|| theme().popover)
                .checked(|s| s.translate_x(px(16.0)))
        })
        .rounded_full()
        .focus_visible(focus_ring)
        .child(label(title))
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
        .opacity(move || if disabled.get() { OFF } else { 1.0 })
        .track_style(|s| s.h(px(6.0)).rounded_full().bg(|| theme().input))
        .indicator_style(|s| s.h_full())
        .range_style(|s| s.rounded_full().bg(|| theme().primary))
        .thumb_style(|s| {
            s.size(px(16.0))
                .rounded_full()
                .bg(|| theme().popover)
                .border_1()
                .border_color(|| theme().primary)
        })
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
            // Near-opaque: text over text is hard to read on Acrylic.
            s.p_1()
                .min_w(px(120.0))
                .max_h(px(360.0))
                .rounded(|| theme().radius)
                .border_1()
                .border_color(|| theme().border)
                .bg(|| theme().popover)
                .text_color(|| theme().popover_foreground)
                .shadow_md()
        })
        .item_class("px-2 py-1 text-sm rounded-md focus:bg-accent selected:font-medium")
        .rounded(|| theme().radius)
        .focus_visible(focus_ring)
        .trigger(
            row()
                .h(rem(1.75))
                .px_2()
                .justify_between()
                .rounded(|| theme().radius)
                .border_1()
                .border_color(|| theme().input)
                .bg(|| theme().card.opacity(0.5))
                .opacity(move || if disabled.get() { OFF } else { 1.0 })
                // A long title is cut off short of the arrow. Nothing picked, no empty bubble.
                .child(view().flex_1().min_w_0().child(when(
                    move || picked.with(Option::is_some),
                    move || full_text_on_hover(title, |title| text(title).text_xs()),
                )))
                .child(icon(Icon::ChevronDown, 0.75)),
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
        .gap_2()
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
                .gap_2()
                .rounded(px(4.0))
                .focus_visible(focus_ring)
                .opacity(move || if off.get() { OFF } else { 1.0 })
                .child(
                    view()
                        .size(px(16.0))
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .border_1()
                        .border_color(move || {
                            if on.get() {
                                theme().primary
                            } else {
                                theme().input
                            }
                        })
                        .child(when(on, || {
                            view().size(px(8.0)).rounded_full().bg(|| theme().primary)
                        })),
                )
                .child(label(title).flex_shrink(1.0));
            match hint {
                Some(hint) => option.tooltip(tooltip(hint)),
                None => option,
            }
        }))
}
