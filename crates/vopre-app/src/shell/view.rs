//! What the shell draws around the screens: title bar, tabs and the engine banner.

use nsh_base::theme;
use nsh_core::element::ImageSrc;
use nsh_core::element::desktop::title_bar;
use nsh_core::prelude::*;
use vopre_core::settings::ThemeChoice;

use super::{Screen, Shell, Tab};
use crate::t;
use crate::ui::{
    Icon, Tone, alert, button, confirm_host, icon_button, label, row, secondary, toast_host,
};
use crate::window::{self, TITLE_BAR, bar_color, work_area_color};

impl Shell {
    pub(super) fn view(self) -> View {
        let tabs = computed(move || self.running().is_some() && self.models_shown().is_none());
        let stopped = computed(move || self.running().is_some() && self.engine_stopped.get());
        window::root()
            .child(self.title_bar())
            .child(when(tabs, move || self.tabs()))
            .child(when(stopped, move || self.engine_banner()))
            .child(self.body())
            .child(confirm_host())
            .child(toast_host())
    }

    fn body(self) -> View {
        let settings_tab = computed(move || self.tab.get() == Tab::Settings);
        view().flex_1().min_h_0().child(dynamic(move || {
            #[cfg(debug_assertions)]
            if crate::Launch::get().demo.gallery {
                return whole(crate::demo::gallery());
            }
            match self.screen.get() {
                Screen::Blank => whole(view().into_element()),
                Screen::FirstRun(screen) => whole(screen.view()),
                Screen::Setup(screen) => whole(screen.view()),
                Screen::Job(running) => match self.models_shown() {
                    Some(models) => whole(models.view()),
                    None if settings_tab.get() => whole(running.settings.view()),
                    None => running.columns.view(),
                },
            }
        }))
    }

    /// The window's title bar (no system one): logo and name on the left, then the app's own
    /// controls, then the system's window buttons. Empty space drags the window.
    fn title_bar(self) -> View {
        let dark = move || self.settings.with(|s| s.theme == ThemeChoice::Dark);
        let library = computed(move || self.running().is_some() && self.models_shown().is_none());
        row()
            .h(px(TITLE_BAR))
            .flex_none()
            .bg(bar_color())
            .window_drag(true)
            .pl(move || title_bar().left + px(14.0))
            .pr(move || title_bar().right + px(8.0))
            .child(image(logo()).size(px(18.0)).accessible(false))
            .child(label("Vopre").font_weight(FontWeight::SEMIBOLD).flex_1())
            .child(
                row()
                    .gap_1()
                    .window_drag(false)
                    .child(dynamic(move || {
                        self.update.get().map(|update| {
                            button(move || t!("app.update_available", version = &update.version))
                                .info()
                                .xsmall()
                                .icon(Icon::ArrowDown)
                                .tooltip(|| t!("app.update_tooltip"))
                                .on_press(move || self.root.run(|| self.show_update()))
                        })
                    }))
                    .child(when(library, move || self.library_button()))
                    .child(
                        icon_button(
                            move || if dark() { Icon::Sun } else { Icon::Moon },
                            move || {
                                if dark() {
                                    t!("app.light_mode")
                                } else {
                                    t!("app.dark_mode")
                                }
                            },
                        )
                        .xsmall()
                        .on_press(move || self.root.run(|| self.toggle_theme())),
                    ),
            )
    }

    fn library_button(self) -> impl IntoElement {
        let busy =
            move || matches!(self.running(), Some(running) if running.activity.is_library_busy());
        button(|| t!("models.open"))
            .ghost()
            .xsmall()
            .icon(Icon::HardDrive)
            // Not `loading`: the user must get back to a running download to cancel it.
            .spinning(busy)
            .tooltip(move || {
                if busy() {
                    t!("models.open_busy")
                } else {
                    t!("models.open")
                }
            })
            .on_press(move || self.root.run(|| self.open_models(None)))
    }

    fn tabs(self) -> View {
        view()
            .flex_none()
            .child(
                row()
                    .gap(px(6.0))
                    .px_4()
                    .py(px(6.0))
                    .bg(bar_color())
                    .children(Tab::ALL.into_iter().map(|tab| {
                        button(move || match tab {
                            Tab::Separate => t!("tabs.separate"),
                            Tab::Mmo => t!("tabs.mmo"),
                            Tab::Settings => t!("tabs.settings"),
                        })
                        .ghost()
                        .selected(move || self.tab.get() == tab)
                        .disabled(move || self.is_tab_blocked(tab))
                        .on_press(move || self.root.run(|| self.select_tab(tab)))
                    })),
            )
            .child(
                row()
                    .px_4()
                    .py_1()
                    .bg(work_area_color())
                    .border_t_1()
                    .border_b_1()
                    .border_color(|| theme().sidebar_border.opacity(0.7))
                    .child(secondary(move || match self.tab.get() {
                        Tab::Separate => t!("tabs.intro.separate"),
                        Tab::Mmo => t!("tabs.intro.mmo"),
                        Tab::Settings => t!("tabs.intro.settings"),
                    })),
            )
    }

    fn engine_banner(self) -> View {
        view()
            .flex_none()
            .px_4()
            .py_2()
            .bg(work_area_color())
            .child(
                alert(Tone::Warning, || t!("app.engine_stopped")).child(
                    button(|| t!("app.restart_engine"))
                        .primary()
                        .small()
                        .icon(Icon::RefreshCw)
                        .on_press(move || self.root.run(|| self.show_setup())),
                ),
            )
    }
}

/// A screen that is one work area. The job screen isn't: it has its own sidebar.
fn whole(screen: AnyElement) -> AnyElement {
    view()
        .flex_1()
        .min_h_0()
        .bg(work_area_color())
        .child(screen)
        .into_element()
}

/// nsh takes images by address; the logo is in the program, so it goes in as a `data:` one.
fn logo() -> ImageSrc {
    let bytes = include_bytes!("../../../../assets/icon-36.png");
    format!("data:image/png;base64,{}", base64(bytes)).into()
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = chunk
            .iter()
            .chain([&0, &0])
            .take(3)
            .fold(0_usize, |all, byte| (all << 8) | usize::from(*byte));
        for at in 0..4 {
            out.push(if at <= chunk.len() {
                char::from(DIGITS[(group >> (18 - 6 * at)) & 63])
            } else {
                '='
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_pads_the_last_group() {
        for (plain, coded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(super::base64(plain.as_bytes()), coded);
        }
    }
}
