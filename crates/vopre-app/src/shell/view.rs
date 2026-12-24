//! What the shell draws around the screens. With a running engine: the sidebar, then the page
//! under the line with its title, which is the window's title bar, and the bar over the page.
//! Before that: a title bar with the first run or setup under it.

use nsh_core::element::desktop::title_bar;
use nsh_core::element::{ImageSrc, dark};
use nsh_core::prelude::*;

use super::page::{Page, is_narrow};
use super::pages::Pages;
use super::{Screen, Shell, sidebar};
use crate::services::open;
use crate::t;
use crate::ui::{
    self, Icon, Tone, alert, button, confirm_host, content_layer, divider_color, heading,
    icon_button, rem, row, secondary, toast_host,
};
use crate::window::{self, TITLE_BAR};

impl Shell {
    pub(super) fn view(self) -> View {
        window::root()
            .child(dynamic(move || {
                #[cfg(debug_assertions)]
                if crate::Launch::get().demo.gallery {
                    return self.plain(crate::demo::gallery());
                }
                match self.screen.get() {
                    Screen::Blank => self.plain(view().into_element()),
                    Screen::FirstRun(screen) => self.plain(screen.view()),
                    Screen::Setup(screen) => self.plain(screen.view()),
                    Screen::Job(pages) => self.with_sidebar(pages.get()),
                }
            }))
            .child(confirm_host())
            .child(toast_host(
                move || {
                    let narrow = is_narrow(nsh_core::element::window().width.0, ui::scale());
                    self.pages().map_or(px(0.0), |_| sidebar::width(narrow))
                },
                move || {
                    let pages = self.pages();
                    pages.map_or(px(0.0), |pages| pages.bar.covers())
                },
            ))
    }

    // -- with a running engine ----------------------------------------------------------

    fn with_sidebar(self, pages: Pages) -> View {
        let narrow = computed(move || is_narrow(nsh_core::element::window().width.0, ui::scale()));
        let page = view()
            .element_ref(&pages.root)
            .focusable(true)
            .flex_1()
            .min_h_0()
            .child(dynamic(move || {
                let page = self.page.get();
                self.bind_keys(pages, page);
                // nsh would make one page out of another that is built alike, and leave it scrolled as
                // that one was.
                view()
                    .key(format!("{page:?}"))
                    .flex_1()
                    .min_h_0()
                    .child(pages.view(page))
            }));
        let content = view()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(content_layer)
            .border_l_1()
            .border_color(divider_color)
            .child(self.title_line(pages, narrow))
            .child(self.caption(pages))
            .child(when(self.engine_stopped, move || self.engine_banner()))
            .child(page)
            .child(pages.bar.view(move || {
                let content = nsh_core::element::window().width - sidebar::width(narrow.get());
                content.0 / rem(1.0)().0 - 3.0
            }));
        let all = view()
            .flex_1()
            .min_h_0()
            .flex_row()
            .child(self.sidebar(pages, narrow))
            .child(content);
        pages.create.accept_files(all, move || {
            let page = self.page.get_untracked().in_sidebar();
            self.go(if page.mode().is_some() {
                page
            } else {
                Page::Stems
            });
        })
    }

    /// The way back from a subpage, the page's title and its action. Empty space drags the window.
    fn title_line(self, pages: Pages, narrow: Memo<bool>) -> View {
        row()
            .h(px(TITLE_BAR))
            .flex_none()
            .window_drag(true)
            .pl(move || {
                // The traffic lights of macOS reach over a narrow sidebar.
                let lights = title_bar().left.0 - sidebar::width(narrow.get()).0;
                px(rem(1.5)().0.max(lights))
            })
            .pr(move || title_bar().right + px(12.0))
            .child(dynamic(move || {
                self.page.get().parent().map(|parent| {
                    view().window_drag(false).ml(rem(-0.5)).child(
                        icon_button(|| Icon::ArrowLeft, || t!("nav.back"))
                            .on_press(move || self.go(parent)),
                    )
                })
            }))
            .child(
                heading(move || pages.title(self.page.get()))
                    .flex_1()
                    .min_w_0()
                    .number_of_lines(1_u32),
            )
            .child(dynamic(move || {
                let action = pages.action(self.page.get());
                action.map(|action| view().window_drag(false).child(action))
            }))
    }

    fn caption(self, pages: Pages) -> View {
        let text = computed(move || pages.caption(self.page.get()));
        view().flex_none().child(when(
            move || text.with(Option::is_some),
            move || {
                view()
                    .px(rem(1.5))
                    .pb(rem(1.0))
                    .child(secondary(move || text.get().unwrap_or_default()))
            },
        ))
    }

    fn engine_banner(self) -> View {
        view().flex_none().px(rem(1.5)).pb(rem(1.0)).child(
            alert(Tone::Warning, || t!("app.engine_stopped")).child(
                button(|| t!("app.restart_engine"))
                    .small()
                    .icon(Icon::RefreshCw)
                    .on_press(move || self.root.run(|| self.show_setup())),
            ),
        )
    }

    // -- before there is one ------------------------------------------------------------

    /// `screen` as one work area under the title bar.
    fn plain(self, screen: AnyElement) -> View {
        view()
            .flex_1()
            .min_h_0()
            .bg(content_layer)
            .child(self.title_bar())
            .child(view().flex_1().min_h_0().child(screen))
    }

    /// The app's own controls, then the system's window buttons. Logo and name are on the page.
    fn title_bar(self) -> View {
        row()
            .h(px(TITLE_BAR))
            .flex_none()
            .justify_end()
            .window_drag(true)
            .pl(move || title_bar().left)
            .pr(move || title_bar().right + px(8.0))
            .child(
                row()
                    .gap(rem(0.25))
                    .window_drag(false)
                    .child(dynamic(move || {
                        self.update.get().map(|update| {
                            let url = update.url;
                            button(move || t!("app.update_available", version = &update.version))
                                .info()
                                .xsmall()
                                .icon(Icon::ArrowDown)
                                .tooltip(|| t!("app.update_tooltip"))
                                // The one-click update is on the Settings page, which isn't there
                                // yet: open the release page.
                                .on_press(move || open::url(&url))
                        })
                    }))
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
}

/// nsh takes images by address; the logo is in the program, so it goes in as a `data:` one.
pub(super) fn logo() -> ImageSrc {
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
