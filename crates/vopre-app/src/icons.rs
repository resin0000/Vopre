//! Icons, all SVG: the component library's defaults, the few extra Lucide icons Vopre uses, and
//! the filled variants in `icons/` that Lucide (outlines only) doesn't have.
//!
//! To use another Lucide icon, add its name to `Extra`; one that isn't listed there and isn't a
//! library default draws as nothing.

use std::borrow::Cow;

use gpui_kit::assets::{Assets, icon_assets};
use gpui_kit::component::Icon;
use gpui_kit::{AssetSource, Result, SharedString};

pub use gpui_kit::assets::IconName as Lucide;

icon_assets!(Extra, [Headphones, SkipBack, Trash, Volume2, VolumeX]);

const PLAY_FILL: &str = "icons/vopre/play-fill.svg";
const PAUSE_FILL: &str = "icons/vopre/pause-fill.svg";

const OWN: [(&str, &[u8]); 2] = [
    (PLAY_FILL, include_bytes!("../icons/play-fill.svg")),
    (PAUSE_FILL, include_bytes!("../icons/pause-fill.svg")),
];

pub fn play_fill() -> Icon {
    Icon::empty().path(PLAY_FILL)
}

pub fn pause_fill() -> Icon {
    Icon::empty().path(PAUSE_FILL)
}

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, svg)) = OWN.iter().find(|(own, _)| *own == path) {
            return Ok(Some(Cow::Borrowed(svg)));
        }
        if let Some(svg) = Extra.load(path)? {
            return Ok(Some(svg));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(Extra.list(path)?);
        paths.extend(
            OWN.iter()
                .filter(|(own, _)| own.starts_with(path))
                .map(|(own, _)| SharedString::from(*own)),
        );
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_extra_and_own_icons_all_load() {
        let library = Lucide::FolderOpen.path();
        for path in [&*library, &*Lucide::Trash.path(), PLAY_FILL, PAUSE_FILL] {
            let svg = AppAssets.load(path).unwrap();
            assert!(svg.is_some_and(|svg| svg.starts_with(b"<")), "{path}");
        }
    }
}
