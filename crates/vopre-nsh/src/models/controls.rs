//! Controls that only the library and the picker need so far.

use nsh_base::{radio, radio_group, theme};
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use crate::t;
use crate::ui::{Icon, icon, icon_button, label, rem, row, text_input};

/// A search box that takes the focus when it is made, with a button to empty it.
pub(super) fn search_box(
    name: impl IntoReactive<SharedString>,
    placeholder: impl Fn() -> String + 'static,
    value: impl Fn() -> String + 'static,
    on_change: impl Fn(&str) + 'static,
    on_submit: impl Fn() + 'static,
) -> View {
    let value = computed(value);
    let has_text = computed(move || !value.with(String::is_empty));
    let on_change = std::rc::Rc::new(on_change);
    let clear = on_change.clone();
    let field = element_ref();
    row()
        .gap_0()
        .child(
            text_input(name, value, move |text| on_change(text))
                .placeholder(placeholder)
                .auto_focus(true)
                .on_submit(move |_: &str| on_submit())
                .element_ref(&field)
                .flex_1()
                .pl(rem(2.0))
                .pr(rem(2.0)),
        )
        .child(
            view()
                .absolute()
                .left(px(10.0))
                .pointer_events(nsh_core::PointerEvents::None)
                .child(icon(Icon::Search, 0.875).text_color(|| theme().muted_foreground)),
        )
        .child(when(has_text, move || {
            let clear = clear.clone();
            view().absolute().right(px(4.0)).child(
                icon_button(|| Icon::Close, || t!("job.source.inst_clear"))
                    .xsmall()
                    .on_press(move || {
                        clear("");
                        field.focus();
                    }),
            )
        }))
}

/// `ui::radio_group` in a row that wraps.
pub(super) fn radio_row<T: Copy + PartialEq + 'static>(
    name: impl Fn() -> String + 'static,
    value: impl Fn() -> T + 'static,
    choices: impl IntoIterator<Item = (T, fn() -> String)>,
    on_change: impl Fn(T) + 'static,
) -> impl IntoElement {
    let current = computed(move || Some(value()));
    let on_change = std::rc::Rc::new(on_change);
    radio_group()
        .axis(Axis::Horizontal)
        .accessibility_label(move || Some(name().into()))
        .flex_row()
        .flex_wrap()
        .max_w_full()
        .gap_x_4()
        .gap_y_2()
        .children(choices.into_iter().map(|(value, title)| {
            let on = computed(move || current.get() == Some(value));
            let on_change = on_change.clone();
            radio()
                .checked(on)
                .accessibility_label(move || Some(title().into()))
                .on_change(move |_: &bool| on_change(value))
                .flex_row()
                .items_center()
                .gap_2()
                .rounded(px(4.0))
                .focus_visible(|s| {
                    s.outline(px(2.0))
                        .outline_color(|| theme().ring)
                        .outline_offset(px(1.0))
                })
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
                .child(label(title))
        }))
}
