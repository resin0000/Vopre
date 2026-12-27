//! The shortcuts of the pages.

use nsh_core::element::{KeyOptions, on_key_with};
use nsh_core::keymap::{OverFocused, When};
use nsh_core::prelude::*;
use vopre_core::closing::Work;

use super::Shell;
use super::page::Page;
use super::pages::Pages;
use crate::ui::{confirming, select_open};

/// What Escape does on a page while no dialog or drop-down is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Escape {
    CloseBar,
    GoTo(Page),
    /// It asks first.
    CancelJob,
    /// At once, and the part of the file that is there is lost.
    CancelDownload,
}

impl Escape {
    /// `work` is what the job is doing: nothing when it is being cancelled already.
    fn on(page: Page, is_bar_open: bool, work: Option<Work>) -> Option<Self> {
        if is_bar_open {
            return Some(Self::CloseBar);
        }
        if let Some(parent) = page.parent() {
            return Some(Self::GoTo(parent));
        }
        match work? {
            Work::Job => Some(Self::CancelJob),
            Work::Models => Some(Self::CancelDownload),
            // Not a job's.
            Work::Setup | Work::Update => None,
        }
    }

    /// Whether it also works from a text field. Escape is how one leaves the search box, so there
    /// it must not throw a download away.
    fn when(self) -> When {
        match self {
            Self::CloseBar | Self::GoTo(_) | Self::CancelJob => When::Always,
            Self::CancelDownload => When::NotEditing,
        }
    }
}

impl Shell {
    /// They live as long as the view that calls this, that of `page`. nsh fires a window's
    /// shortcuts under an open dialog or drop-down too, so they are only bound while none is open.
    pub(super) fn bind_keys(self, pages: Pages, page: Page) {
        let Pages {
            job,
            create,
            songs,
            bar,
            ..
        } = pages;
        let free = computed(move || !create.has_dialog() && !confirming() && !select_open());
        // Also from a text box, as in the lyrics, and with a button focused.
        let anywhere = KeyOptions {
            when: When::Always,
            over_focused: OverFocused::Always,
            ..KeyOptions::default()
        };
        // Not in the effect: the progress of a job would bind the key again each time.
        let escape = computed(move || {
            if !free.get() {
                return None;
            }
            Escape::on(page, bar.is_open(), job.unfinished())
        });
        effect(move || {
            let Some(escape) = escape.get() else {
                return;
            };
            let options = KeyOptions {
                when: escape.when(),
                ..anywhere
            };
            on_key_with("escape", options, move |_| match escape {
                Escape::CloseBar => bar.close(),
                Escape::GoTo(parent) => self.go(parent),
                Escape::CancelJob | Escape::CancelDownload => job.request_cancel(),
            });
        });
        let start = move || match (page, page.mode()) {
            (Page::Redo(mode), _) => pages.start_redo(mode),
            (_, Some(mode)) => create.submit(mode),
            _ => {}
        };
        if page.start_page().is_some() {
            effect(move || {
                if free.get() {
                    on_key_with("ctrl+enter", anywhere, move |_| start());
                }
            });
        }
        if page == Page::Song {
            // A closed question gives the focus back to the delete button, which Space would press
            // again: take it from there.
            let asked = stored(false);
            effect(move || {
                if confirming() {
                    asked.replace(true);
                }
            });
            // The delete button is in the title bar, outside of the root.
            for place in [pages.root, songs.delete_button] {
                place.on_focus_in(move || {
                    if !untracked(confirming) && asked.replace(false) {
                        pages.focus();
                    }
                });
            }
            songs.bind_player_keys(free);
        }
    }
}

#[cfg(test)]
mod tests {
    use vopre_protocol::JobMode;

    use super::*;

    #[test]
    fn escape_closes_the_bar_then_goes_back_then_cancels() {
        let redo = Page::Redo(JobMode::Separate);
        let (job, models) = (Some(Work::Job), Some(Work::Models));
        for (page, is_bar_open, work, does) in [
            (Page::Songs, true, job, Some(Escape::CloseBar)),
            (Page::Song, true, job, Some(Escape::CloseBar)),
            (Page::Song, false, job, Some(Escape::GoTo(Page::Songs))),
            (redo, false, models, Some(Escape::GoTo(Page::Song))),
            (Page::Song, false, None, Some(Escape::GoTo(Page::Songs))),
            (Page::Songs, false, job, Some(Escape::CancelJob)),
            (Page::Models, false, models, Some(Escape::CancelDownload)),
            (Page::Stems, false, None, None),
        ] {
            assert_eq!(
                Escape::on(page, is_bar_open, work),
                does,
                "{page:?}, bar open: {is_bar_open}, {work:?}"
            );
        }
    }

    #[test]
    fn only_a_download_is_safe_from_escape_in_a_text_field() {
        for (escape, when) in [
            (Escape::CloseBar, When::Always),
            (Escape::GoTo(Page::Songs), When::Always),
            (Escape::CancelJob, When::Always),
            (Escape::CancelDownload, When::NotEditing),
        ] {
            assert_eq!(escape.when(), when, "{escape:?}");
        }
    }
}
