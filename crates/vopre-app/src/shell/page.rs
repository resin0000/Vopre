//! The pages of the window and how they hang together.

use vopre_core::job::StartPage;
use vopre_protocol::JobMode;

/// What the content shows while the engine runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    /// Separate stems.
    Stems,
    /// A backing track (Music Minus One).
    Mmo,
    Songs,
    /// The open song.
    Song,
    /// The open song again: its MIDI and lyrics, or a backing track.
    Redo(JobMode),
    /// The models for the job of a Create or Redo page.
    ChooseModels(StartPage),
    Models,
    Settings,
}

impl Page {
    /// The page the back arrow of a subpage leads to.
    pub fn parent(self) -> Option<Self> {
        match self {
            Self::Song => Some(Self::Songs),
            Self::Redo(_) => Some(Self::Song),
            Self::ChooseModels(StartPage::Create(JobMode::Separate)) => Some(Self::Stems),
            Self::ChooseModels(StartPage::Create(JobMode::Mmo)) => Some(Self::Mmo),
            Self::ChooseModels(StartPage::Redo(mode)) => Some(Self::Redo(mode)),
            _ => None,
        }
    }

    /// The page that is selected in the sidebar: a subpage isn't in it.
    pub fn in_sidebar(self) -> Self {
        self.parent().map_or(self, Self::in_sidebar)
    }

    /// It is about the open song, and makes no sense without one.
    pub fn needs_open_song(self) -> bool {
        self == Self::Song || self.parent().is_some_and(Self::needs_open_song)
    }

    /// The job a Create page makes.
    pub fn mode(self) -> Option<JobMode> {
        match self {
            Self::Stems => Some(JobMode::Separate),
            Self::Mmo => Some(JobMode::Mmo),
            _ => None,
        }
    }

    /// What Start in the bottom bar does on it, if it is there.
    pub fn start_page(self) -> Option<StartPage> {
        match self {
            Self::Redo(mode) => Some(StartPage::Redo(mode)),
            _ => self.mode().map(StartPage::Create),
        }
    }

    /// The most its content takes, in rems.
    pub fn width(self) -> f32 {
        match self {
            Self::Models => 68.75,
            _ => 55.0,
        }
    }
}

/// Whether the sidebar has room for icons only. `scale` is the UI scale, 1.0 for 100%.
pub(super) fn is_narrow(width: f32, scale: f32) -> bool {
    width / scale < 1008.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_subpage_goes_back_to_what_is_selected_in_the_sidebar() {
        assert_eq!(Page::Song.parent(), Some(Page::Songs));
        assert_eq!(Page::Song.in_sidebar(), Page::Songs);
        for mode in [JobMode::Separate, JobMode::Mmo] {
            assert_eq!(Page::Redo(mode).parent(), Some(Page::Song));
            assert_eq!(Page::Redo(mode).in_sidebar(), Page::Songs);
            assert_eq!(Page::Redo(mode).mode(), None);
            assert_eq!(Page::Redo(mode).start_page(), Some(StartPage::Redo(mode)));
        }
        for page in [
            Page::Stems,
            Page::Mmo,
            Page::Songs,
            Page::Models,
            Page::Settings,
        ] {
            assert_eq!(page.parent(), None, "{page:?}");
            assert_eq!(page.in_sidebar(), page);
        }
    }

    #[test]
    fn choosing_models_goes_back_to_the_page_it_is_for() {
        for page in [
            Page::Stems,
            Page::Mmo,
            Page::Redo(JobMode::Separate),
            Page::Redo(JobMode::Mmo),
        ] {
            let models = Page::ChooseModels(page.start_page().unwrap());
            assert_eq!(models.parent(), Some(page));
            assert_eq!(models.in_sidebar(), page.in_sidebar());
            assert_eq!(models.start_page(), None, "Start stays on the page itself");
            assert_eq!(models.needs_open_song(), page.needs_open_song());
        }
    }

    #[test]
    fn only_pages_about_the_open_song_need_it() {
        let redo = Page::Redo(JobMode::Separate);
        for (page, needs) in [
            (Page::Song, true),
            (redo, true),
            (Page::Songs, false),
            (Page::Stems, false),
            (Page::Models, false),
        ] {
            assert_eq!(page.needs_open_song(), needs, "{page:?}");
        }
    }

    #[test]
    fn start_is_on_the_pages_that_make_something() {
        let create = |mode| Some(StartPage::Create(mode));
        assert_eq!(Page::Stems.start_page(), create(JobMode::Separate));
        assert_eq!(Page::Mmo.start_page(), create(JobMode::Mmo));
        for page in [Page::Songs, Page::Song, Page::Models, Page::Settings] {
            assert_eq!(page.start_page(), None, "{page:?}");
        }
    }

    #[test]
    fn the_ui_scale_counts_for_narrow() {
        // The window as it first opens, and the smallest.
        assert!(!is_narrow(1280.0, 1.0));
        assert!(is_narrow(1280.0, 1.5));
        assert!(is_narrow(920.0, 1.0));
        assert!(!is_narrow(920.0, 0.8));
        assert!(!is_narrow(1008.0, 1.0));
    }
}
