//! The main window and the material behind it: Acrylic on Windows 11, one layer of Liquid Glass
//! (macOS 26) or the system's blur (older) on macOS, plain colors on Linux and older Windows.

use nsh_core::GlassEffect;
use nsh_core::desktop::{TitleBarOptions, TitleBarStyle, WindowAttributes};
use nsh_core::element::desktop::displays;
use nsh_core::geometry::{Size, size};
use nsh_core::prelude::*;

/// Height of our own title bar, which has the page's title in it. The system centers its window
/// buttons on it, so it doesn't follow the UI scale.
pub const TITLE_BAR: f32 = 52.0;

const MIN: (f32, f32) = (920.0, 640.0);

/// What is behind the window's colors. `ui::sidebar_layer`, `ui::content_layer` and
/// `ui::card_fill` go by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code, reason = "each system has its own")]
pub enum Material {
    /// macOS 26+: one glass layer under the whole window. The window is transparent without a
    /// backdrop: over one, glass only samples the blurred material and looks like plain blur.
    Glass,
    /// macOS before 26: the material of a window's background, which lets the desktop through.
    Blur,
    /// Windows 11 22H2 and later.
    Acrylic,
    Solid,
}

impl Material {
    pub fn current() -> Self {
        #[cfg(target_os = "macos")]
        {
            if nsh_core::element::os_version().0 >= 26 {
                Self::Glass
            } else {
                Self::Blur
            }
        }
        #[cfg(target_os = "windows")]
        {
            static MATERIAL: std::sync::LazyLock<Material> =
                std::sync::LazyLock::new(|| Material::on_windows(windows_build()));
            *MATERIAL
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            Self::Solid
        }
    }

    /// The first build with a system backdrop is Windows 11 22H2. nsh asks for none before it, so
    /// translucent colors would lie on nothing there.
    #[cfg(any(target_os = "windows", test))]
    fn on_windows(build: u32) -> Self {
        if build >= 22621 {
            Self::Acrylic
        } else {
            Self::Solid
        }
    }

    /// How much of the sidebar's color covers the material. (Acrylic has a color of its own in
    /// the theme.)
    pub fn sidebar_cover(self) -> f32 {
        match self {
            Self::Glass => 0.25,
            Self::Acrylic => 0.35,
            Self::Blur => 0.8,
            Self::Solid => 1.0,
        }
    }
}

/// The build number of Windows; 0 if it can't be read. `os_version()` of nsh leaves it out, and
/// it is all that tells Windows 11 from 10.
#[cfg(target_os = "windows")]
fn windows_build() -> u32 {
    // `VOPRE_PREVIEW_BUILD=19045`: look at the window as that build shows it.
    #[cfg(debug_assertions)]
    if let Some(build) = std::env::var("VOPRE_PREVIEW_BUILD")
        .ok()
        .and_then(|build| build.parse().ok())
    {
        return build;
    }

    /// `OSVERSIONINFOW`.
    #[repr(C)]
    struct VersionInfo {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        service_pack: [u16; 128],
    }
    #[link(name = "ntdll", kind = "raw-dylib")]
    unsafe extern "system" {
        // Unlike `GetVersionExW`, it says which Windows it is whatever the app's manifest says.
        fn RtlGetVersion(info: *mut VersionInfo) -> i32;
    }
    let mut info = VersionInfo {
        size: size_of::<VersionInfo>() as u32,
        major: 0,
        minor: 0,
        build: 0,
        platform: 0,
        service_pack: [0; 128],
    };
    // SAFETY: `info` is a whole `OSVERSIONINFOW` with its size filled in, and outlives the call.
    let status = unsafe { RtlGetVersion(&raw mut info) };
    if status == 0 { info.build } else { 0 }
}

/// The view everything in the window goes into, with the material under it.
pub fn root() -> View {
    let root = crate::ui::surface().flex_1();
    match Material::current() {
        Material::Glass => root.glass_effect(GlassEffect::Regular),
        #[cfg(target_os = "macos")]
        Material::Blur => {
            use nsh_core::{
                MacOsBackdrop, MacOsBackdropBlending, MacOsBackdropMaterial, MacOsBackdropState,
            };
            let mut backdrop = MacOsBackdrop::default();
            backdrop.material = MacOsBackdropMaterial::UnderWindowBackground;
            backdrop.blending = MacOsBackdropBlending::BehindWindow;
            backdrop.state = MacOsBackdropState::Active;
            root.macos_backdrop(Some(backdrop))
        }
        _ => root,
    }
}

/// No system title bar: the shell draws its own, which keeps the native window buttons'
/// behavior (Snap Layouts on Windows, traffic lights on macOS).
pub fn attributes() -> WindowAttributes {
    let mut title = TitleBarOptions::default();
    title.style = TitleBarStyle::Hidden;
    title.height = Some(px(TITLE_BAR));
    let mut attributes = WindowAttributes::default();
    attributes.title_bar = Some(title);
    attributes.min_size = Some(Some(size(px(MIN.0), px(MIN.1))));
    // The shell closes the app: it may have to ask first.
    attributes.close_on_press = Some(false);
    match Material::current() {
        Material::Glass | Material::Blur => attributes.transparent = Some(true),
        Material::Acrylic => {
            attributes.backdrop = Some(nsh_core::desktop::Backdrop::Popover);
        }
        Material::Solid => {}
    }
    attributes
}

/// 1280×900 leaves room for the sidebar and the widest page; on a small screen (or one at a high
/// DPI scale) it shrinks to 90% of the display, never below the minimum.
pub fn initial_size() -> Size<Points> {
    let (mut width, mut height) = (1280.0_f32, 900.0_f32);
    if let Some(display) = displays().into_iter().find(|display| display.primary) {
        let screen = display.bounds.size;
        width = width.min(screen.width.0 * 0.9).max(MIN.0);
        height = height.min(screen.height.0 * 0.9).max(MIN.1);
    }
    size(px(width), px(height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_has_acrylic_from_11_22h2_on() {
        for (build, material) in [
            // 10 22H2, 11 21H2, the build before 11 22H2, 11 22H2, 11 23H2; and not known.
            (19045, Material::Solid),
            (22000, Material::Solid),
            (22620, Material::Solid),
            (22621, Material::Acrylic),
            (22631, Material::Acrylic),
            (0, Material::Solid),
        ] {
            assert_eq!(Material::on_windows(build), material, "{build}");
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn the_build_of_this_windows_can_be_read() {
        // The first Windows 10. nsh needs one.
        assert!(windows_build() >= 10240);
    }
}
