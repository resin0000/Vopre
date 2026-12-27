//! The sidebar: the pages, and an update when there is one.

use nsh_core::element::desktop::title_bar;
use nsh_core::prelude::*;

use super::Shell;
use super::page::Page;
use super::pages::Pages;
use crate::shared::logo;
use crate::t;
use crate::ui::{
    Icon, accent, accent_text, control_radius, focus_ring, icon, label, muted, rem, row,
    sidebar_layer, spinner, subtle_color, text_color, tooltip,
};
use crate::window::TITLE_BAR;

/// Widths in rems; without room for the names only the icons are left.
const WIDE: f32 = 15.5;
const NARROW: f32 = 3.0;

pub(super) fn width(narrow: bool) -> Points {
    rem(if narrow { NARROW } else { WIDE })()
}

/// What a row of the sidebar shows.
struct Item {
    name: Reactive<SharedString>,
    icon: Icon,
    /// Models are being downloaded: a spinner in place of the icon.
    downloading: Reactive<bool>,
    selected: Reactive<bool>,
    /// News, in the accent color.
    news: bool,
}

impl Shell {
    pub(super) fn sidebar(self, pages: Pages, narrow: Memo<bool>) -> View {
        view()
            .w(move || width(narrow.get()))
            .flex_none()
            .min_h_0()
            .bg(sidebar_layer)
            .child(dynamic(move || self.sidebar_rows(pages, narrow.get())))
    }

    fn sidebar_rows(self, pages: Pages, narrow: bool) -> View {
        let go = move |page| {
            let (name, icon): (fn() -> String, _) = match page {
                Page::Stems => (|| t!("nav.stems"), Icon::Layers),
                Page::Mmo => (|| t!("nav.mmo"), Icon::MicOff),
                Page::Songs | Page::Song | Page::Redo(_) => (|| t!("nav.songs"), Icon::Music),
                Page::Models => (|| t!("nav.models"), Icon::HardDrive),
                Page::Settings => (|| t!("nav.settings"), Icon::Settings),
            };
            let item = Item {
                name: name.into_reactive(),
                icon,
                downloading: (move || page == Page::Models && pages.activity.is_library_busy())
                    .into_reactive(),
                selected: (move || self.page.get().in_sidebar() == page).into_reactive(),
                news: false,
            };
            nav(item, narrow, move || self.go(page))
        };
        // Without names, only the room between the groups.
        let group = move |top: f32, name: fn() -> String| {
            view()
                .pt(rem(top))
                .pb(rem(0.25))
                .px(rem(0.75))
                .children((!narrow).then(|| muted(name).font_weight(FontWeight::SEMIBOLD)))
        };
        // Without the progress of an install, which would make the row anew each time.
        let available = computed(move || self.update.with(|state| state.available.clone()));
        let update = dynamic(move || {
            available.get().map(|update| {
                let name = move || t!("app.update_available", version = &update.version);
                let item = Item {
                    name: name.into_reactive(),
                    icon: Icon::ArrowDown,
                    downloading: false.into_reactive(),
                    selected: false.into_reactive(),
                    news: true,
                };
                nav(item, narrow, move || self.go(Page::Settings))
            })
        });
        view()
            .flex_1()
            .min_h_0()
            .px(rem(if narrow { 0.25 } else { 0.5 }))
            .pb(rem(0.5))
            .gap(rem(0.125))
            .child(brand(narrow))
            .children((!narrow).then(|| group(0.0, || t!("nav.create"))))
            .child(go(Page::Stems))
            .child(go(Page::Mmo))
            .child(group(if narrow { 0.75 } else { 1.0 }, || t!("nav.library")))
            .child(go(Page::Songs))
            .child(go(Page::Models))
            .child(view().flex_1())
            .child(update)
            .child(go(Page::Settings))
    }
}

/// Logo and name, beside the traffic lights of macOS. Those leave no room for it when the sidebar
/// is narrow.
fn brand(narrow: bool) -> View {
    let taken = computed(|| title_bar().left > px(0.0));
    row()
        .h(px(TITLE_BAR))
        .flex_none()
        .window_drag(true)
        .pl(move || {
            let lights = title_bar().left;
            if lights > px(0.0) {
                lights
            } else {
                rem(0.6875)()
            }
        })
        .child(when(move || !(narrow && taken.get()), || logo(1.125)))
        .children((!narrow).then(|| label("Vopre").font_weight(FontWeight::SEMIBOLD)))
}

fn nav(item: Item, narrow: bool, on_press: impl Fn() + 'static) -> AnyElement {
    let Item {
        name,
        icon: glyph,
        downloading,
        selected,
        news,
    } = item;
    let selected = computed(move || selected.get());
    let ink = move || if news { accent_text() } else { text_color() };
    let busy = computed(move || downloading.get());
    let hint = {
        let name = name.clone();
        move || {
            if busy.get() {
                t!("models.open_busy").into()
            } else {
                name.get()
            }
        }
    };
    let spoken = name.clone();
    let row = nsh_base::button()
        .on_press(on_press)
        .selected(selected)
        .busy(busy)
        .accessibility_label(move || Some(spoken.get()))
        .flex_none()
        .flex_row()
        .items_center()
        .h(rem(2.25))
        .gap(rem(0.75))
        .rounded(control_radius())
        .bg(move || {
            if selected.get() {
                subtle_color()
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(subtle_color))
        .focus_visible(focus_ring)
        .child(when(selected, || {
            view()
                .absolute()
                .left(px(0.0))
                .top(rem(0.625))
                .w(px(3.0))
                .h(rem(1.0))
                .rounded_full()
                .bg(accent)
        }))
        .child(dynamic(move || {
            if busy.get() {
                spinner(1.0).text_color(ink)
            } else {
                icon(glyph, 1.0).text_color(ink)
            }
        }));
    if narrow {
        let row = row.justify_center().tooltip(tooltip(hint));
        return row.into_element();
    }
    row.px(rem(0.75))
        .child(
            label(name)
                .flex_1()
                .min_w_0()
                .number_of_lines(1_u32)
                .text_color(ink),
        )
        .into_element()
}
