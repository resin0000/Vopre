//! The main window and the material behind it: Acrylic on Windows, one layer of Liquid Glass
//! (macOS 26) or the system's blur (older) on macOS, plain colors on Linux.

use nsh_base::theme;
use nsh_core::GlassEffect;
use nsh_core::desktop::{TitleBarOptions, TitleBarStyle, WindowAttributes};
use nsh_core::element::desktop::displays;
use nsh_core::geometry::{Size, size};
use nsh_core::prelude::*;

/// Height of our own title bar.
pub const TITLE_BAR: f32 = 40.0;

const MIN: (f32, f32) = (920.0, 640.0);

/// What is behind the window's colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code, reason = "each system has its own")]
pub enum Material {
    /// macOS 26+: one glass layer under the whole window. The window is transparent without a
    /// backdrop: over one, glass only samples the blurred material and looks like plain blur.
    Glass,
    /// macOS before 26: the material of a window's background, which lets the desktop through.
    Blur,
    /// Windows 11 (22H2+); older ones show the plain colors.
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
            Self::Acrylic
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            Self::Solid
        }
    }

    /// How much of the title bar's color covers the material.
    fn bar(self) -> f32 {
        match self {
            Self::Glass => 0.25,
            Self::Blur => 0.75,
            Self::Acrylic => 0.35,
            Self::Solid => 1.0,
        }
    }

    fn sidebar(self) -> f32 {
        match self {
            Self::Glass => 0.25,
            Self::Blur => 0.8,
            Self::Acrylic => 0.55,
            Self::Solid => 1.0,
        }
    }

    /// The work area stays (close to) opaque, so results are easy to read.
    fn work_area(self) -> f32 {
        match self {
            Self::Glass | Self::Solid => 1.0,
            Self::Blur | Self::Acrylic => 0.88,
        }
    }
}

/// The background of the title bar and the tab row.
pub fn bar_color() -> impl Fn() -> AdaptiveColor + Copy + 'static {
    let cover = Material::current().bar();
    move || theme().sidebar.opacity(cover)
}

/// The background of a column of options beside the work area.
pub fn sidebar_color() -> impl Fn() -> AdaptiveColor + Copy + 'static {
    let cover = Material::current().sidebar();
    move || theme().sidebar.opacity(cover)
}

/// The background of everything else; the shell puts it behind whole-window screens.
pub fn work_area_color() -> impl Fn() -> AdaptiveColor + Copy + 'static {
    let cover = Material::current().work_area();
    move || theme().background.opacity(cover)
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

/// 1280×900 leaves room for the whole sidebar without scrolling; on a small screen (or one at
/// a high DPI scale) it shrinks to 90% of the display, never below the minimum.
pub fn initial_size() -> Size<Points> {
    let (mut width, mut height) = (1280.0_f32, 900.0_f32);
    if let Some(display) = displays().into_iter().find(|display| display.primary) {
        let screen = display.bounds.size;
        width = width.min(screen.width.0 * 0.9).max(MIN.0);
        height = height.min(screen.height.0 * 0.9).max(MIN.1);
    }
    size(px(width), px(height))
}
