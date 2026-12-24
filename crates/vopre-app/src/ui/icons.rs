//! Icons, all SVG: Lucide (`icons/`, licence in `icons/LICENSE-LUCIDE`), and two filled ones
//! of our own, which Lucide (outlines only) doesn't have. They draw in the text color.

use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use super::rem;

macro_rules! icons {
    ($($name:ident => $file:literal),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Icon { $($name),* }

        impl Icon {
            #[cfg(any(test, debug_assertions))]
            pub const ALL: &'static [Self] = &[$(Self::$name),*];

            pub(super) fn markup(self) -> &'static str {
                match self { $(Self::$name => include_str!(concat!("../../", $file))),* }
            }
        }
    };
}

icons! {
    ArrowDown => "icons/arrow-down.svg",
    ArrowLeft => "icons/arrow-left.svg",
    ArrowUp => "icons/arrow-up.svg",
    Check => "icons/check.svg",
    ChevronDown => "icons/chevron-down.svg",
    ChevronLeft => "icons/chevron-left.svg",
    ChevronRight => "icons/chevron-right.svg",
    ChevronUp => "icons/chevron-up.svg",
    CircleCheck => "icons/circle-check.svg",
    CircleX => "icons/circle-x.svg",
    Close => "icons/x.svg",
    Copy => "icons/copy.svg",
    Dash => "icons/dash.svg",
    Delete => "icons/delete.svg",
    ExternalLink => "icons/external-link.svg",
    FileText => "icons/file-text.svg",
    FolderOpen => "icons/folder-open.svg",
    Globe => "icons/globe.svg",
    HardDrive => "icons/hard-drive.svg",
    Headphones => "icons/headphones.svg",
    Inbox => "icons/inbox.svg",
    Info => "icons/info.svg",
    Layers => "icons/layers.svg",
    Loader => "icons/loader-circle.svg",
    MicOff => "icons/mic-off.svg",
    Minus => "icons/minus.svg",
    Moon => "icons/moon.svg",
    Music => "icons/music.svg",
    PauseFill => "icons/pause-fill.svg",
    Pencil => "icons/pencil.svg",
    Play => "icons/play.svg",
    PlayFill => "icons/play-fill.svg",
    Plus => "icons/plus.svg",
    RefreshCw => "icons/refresh-cw.svg",
    Search => "icons/search.svg",
    Settings => "icons/sliders-horizontal.svg",
    SkipBack => "icons/skip-back.svg",
    Sun => "icons/sun.svg",
    Trash => "icons/trash.svg",
    TriangleAlert => "icons/triangle-alert.svg",
    Volume => "icons/volume-2.svg",
    VolumeOff => "icons/volume-x.svg",
}

/// An icon `size` rems wide (1.0 = 16 px at 100% UI scale). Color it with `.text_color(..)`.
pub fn icon(icon: Icon, size: f32) -> Svg {
    svg(ImageSrc::svg_markup(icon.markup()))
        .size(rem(size))
        .flex_none()
}

#[cfg(test)]
mod tests {
    use super::Icon;

    #[test]
    fn every_icon_is_svg_in_the_text_color() {
        for icon in Icon::ALL {
            let markup = icon.markup();
            assert!(markup.contains("<svg"), "{icon:?}");
            assert!(markup.contains("currentColor"), "{icon:?}");
        }
    }
}
