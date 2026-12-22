//! Paints the waveform: rounded bars, played ones in the main color, and the playhead.

use gpui_kit::*;

/// Bars across the card, whatever its width.
pub const BARS: usize = 140;
/// Share of a bar's slot that is filled; the rest is the gap.
const FILL: f32 = 0.64;
const MIN_HEIGHT: Pixels = px(3.);
const PLAYHEAD_WIDTH: Pixels = px(2.);

pub struct Colors {
    pub played: Hsla,
    pub rest: Hsla,
    pub playhead: Hsla,
}

/// `bars` are 0–1 heights, `progress` is the playhead's place (0–1). `on_bounds` gets the area
/// as laid out, to turn a pointer position into a place in the song.
pub fn waveform(
    bars: Vec<f32>,
    progress: f32,
    colors: Colors,
    on_bounds: impl FnOnce(Bounds<Pixels>) + 'static,
) -> impl IntoElement {
    canvas(
        move |bounds, _, _| on_bounds(bounds),
        move |bounds, _, window, _| {
            let slot = bounds.size.width / bars.len().max(1) as f32;
            let width = slot * FILL;
            for (ix, bar) in bars.iter().enumerate() {
                let height = (bounds.size.height * *bar).max(MIN_HEIGHT);
                let origin = point(
                    bounds.left() + slot * ix as f32 + (slot - width) / 2.,
                    bounds.center().y - height / 2.,
                );
                let played = (ix as f32 + 0.5) / bars.len() as f32 <= progress;
                window.paint_quad(
                    fill(
                        Bounds::new(origin, size(width, height)),
                        if played { colors.played } else { colors.rest },
                    )
                    .corner_radii(width / 2.),
                );
            }
            let x = bounds.left() + (bounds.size.width - PLAYHEAD_WIDTH) * progress;
            window.paint_quad(fill(
                Bounds::new(
                    point(x, bounds.top()),
                    size(PLAYHEAD_WIDTH, bounds.size.height),
                ),
                colors.playhead,
            ));
        },
    )
    .size_full()
}
