//! A button with a menu of actions.

use std::rc::Rc;

use nsh_base::{MenuEvent, menu, menu_item, menu_separator, theme};
use nsh_core::overlay::Align;
use nsh_core::prelude::*;

use super::choice::count_open;
use super::tokens::{
    body_size, card_radius, control_radius, danger_color, divider_color, floating_small,
    raised_color, tertiary_color, text_color,
};
use super::{Icon, icon_button, rem};

/// One action of a [`more_menu`].
#[must_use]
pub struct MenuEntry {
    text: Reactive<SharedString>,
    disabled: Reactive<bool>,
    danger: bool,
    on_select: Rc<dyn Fn()>,
}

impl MenuEntry {
    /// `on_select` runs once the menu has given the focus back, so it may open a dialog.
    pub fn new(text: impl IntoReactive<SharedString>, on_select: impl Fn() + 'static) -> Self {
        Self {
            text: text.into_reactive(),
            disabled: Reactive::Static(false),
            danger: false,
            on_select: Rc::new(on_select),
        }
    }

    pub fn disabled(mut self, disabled: impl IntoReactive<bool>) -> Self {
        self.disabled = disabled.into_reactive();
        self
    }

    /// Deletes something: in red. Put it last.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    fn into_item(self, scope: Owner) -> impl IntoElement {
        let Self {
            text: title,
            disabled,
            danger,
            on_select,
        } = self;
        let off = computed(move || disabled.get());
        let ink = move || match (off.get(), danger) {
            (true, _) => tertiary_color(),
            (false, true) => danger_color(),
            (false, false) => text_color(),
        };
        menu_item()
            .disabled(off)
            .on_select(move || {
                let on_select = on_select.clone();
                scope.run(|| after_answer(move || on_select()));
            })
            .px(rem(0.5))
            .py(rem(0.3125))
            .rounded(control_radius())
            .focus(|s| s.bg(|| theme().accent))
            .child(body_size(text(title)).text_color(ink))
    }
}

/// A "…" button for the actions that don't need a button of their own. `groups`, made at each
/// opening, are parted by lines. `name` is for screen readers and the tooltip.
pub fn more_menu(
    name: impl IntoReactive<SharedString>,
    groups: impl Fn() -> Vec<Vec<MenuEntry>> + 'static,
) -> impl IntoElement {
    let scope = Owner::current();
    let note_open = count_open();
    let items = move || {
        let groups = groups().into_iter().enumerate().map(|(ix, group)| {
            let line = || menu_separator().h(px(1.0)).my(rem(0.25)).bg(divider_color);
            view()
                .children((ix > 0).then(line))
                .children(group.into_iter().map(move |entry| entry.into_item(scope)))
        });
        view().children(groups.collect::<Vec<_>>())
    };
    menu()
        .offset(px(4.0))
        .align(Align::End)
        .on_open_change(move |event: &MenuEvent| {
            if let MenuEvent::OpenChange(now, _) = event {
                note_open(*now);
            }
        })
        .popup_style(|s| {
            // Opaque, as a `select`'s.
            floating_small(s)
                .p(rem(0.25))
                .min_w(rem(7.5))
                .rounded(card_radius())
                .bg(raised_color)
        })
        .trigger(icon_button(|| Icon::Ellipsis, name))
        .child(dynamic(items))
}
