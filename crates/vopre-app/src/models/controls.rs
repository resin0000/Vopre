//! Controls that only the Models page and the picker need so far.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::t;
use crate::ui::{Icon, icon, icon_button, rem, row, text_input};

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
