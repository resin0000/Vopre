//! The pages of the window and how they hang together.

use vopre_protocol::JobMode;

/// What the content shows while the engine runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    /// Separate stems.
    Stems,
    /// A backing track (Music Minus One).
    Mmo,
    Songs,
    /// One song, opened from [`Page::Songs`].
    Song,
    Models,
    Settings,
}

impl Page {
    /// The page the back arrow of a subpage leads to.
    pub fn parent(self) -> Option<Self> {
        match self {
            Self::Song => Some(Self::Songs),
            _ => None,
        }
    }

    /// The page that is selected in the sidebar: a subpage isn't in it.
    pub fn in_sidebar(self) -> Self {
        self.parent().map_or(self, Self::in_sidebar)
    }

    /// The job a Create page makes.
    pub fn mode(self) -> Option<JobMode> {
        match self {
            Self::Stems => Some(JobMode::Separate),
            Self::Mmo => Some(JobMode::Mmo),
            _ => None,
        }
    }

    /// It shows a song that is done, with the player.
    pub fn has_player(self) -> bool {
        self == Self::Song || self.mode().is_some()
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
    fn the_ui_scale_counts_for_narrow() {
        // The window as it first opens, and the smallest.
        assert!(!is_narrow(1280.0, 1.0));
        assert!(is_narrow(1280.0, 1.5));
        assert!(is_narrow(920.0, 1.0));
        assert!(!is_narrow(920.0, 0.8));
        assert!(!is_narrow(1008.0, 1.0));
    }
}
