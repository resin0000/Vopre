//! Draws the waveform: rounded bars, played ones in the main color, and the playhead.
//!
//! The bars are recorded again only when their heights, the size, the colors or the number of
//! played ones change; between those, playing only moves the playhead.

use std::ops::Range;

use nsh_base::theme;
use nsh_core::element::color;
use nsh_core::prelude::*;

use crate::ui::groove_color;

/// Bars across the card, whatever its width.
pub const BARS: usize = 140;
/// Share of a bar's slot that is filled; the rest is the gap.
const FILL: f32 = 0.64;
const MIN_HEIGHT: f32 = 3.0;
const PLAYHEAD_WIDTH: f32 = 2.0;

/// `bars` are 0–1 heights, `place` is the playhead's (0–1). Fills the view it is in, `width`
/// points wide.
pub fn waveform(bars: Signal<Vec<f32>>, place: Memo<f32>, width: Signal<f32>) -> [AnyElement; 2] {
    [
        bars_canvas(bars, place).into_element(),
        playhead(place, width).into_element(),
    ]
}

fn bars_canvas(bars: Signal<Vec<f32>>, place: Memo<f32>) -> impl IntoElement {
    let area = signal((0.0_f32, 0.0_f32));
    let played = computed(move || played_bars(place.get()));
    canvas(move || {
        let (played, area) = (played.get(), area.get());
        bars.with(|bars| {
            let painter = Painter::new().fill_color(color(theme().primary));
            let painter = add_bars(painter, bars, 0..played, area);
            let painter = painter.fill_color(color(groove_color()));
            add_bars(painter, bars, played..bars.len(), area)
        })
    })
    .absolute()
    .inset(px(0.0))
    .pointer_events(PointerEvents::None)
    .on_layout(move |frame: &Bounds<Points>| {
        area.set((frame.size.width.0, frame.size.height.0));
    })
}

/// How many bars have their middle at or before `place`.
fn played_bars(place: f32) -> usize {
    (0..BARS)
        .take_while(|ix| (*ix as f32 + 0.5) / BARS as f32 <= place)
        .count()
}

/// Fill the bars of `range` with the current color, as one path.
fn add_bars(
    painter: Painter,
    bars: &[f32],
    range: Range<usize>,
    (width, height): (f32, f32),
) -> Painter {
    if range.is_empty() || width <= 0.0 {
        return painter;
    }
    let slot = width / bars.len() as f32;
    let bar_width = slot * FILL;
    range
        .fold(painter.begin_path(), |painter, ix| {
            let bar_height = (height * bars[ix]).max(MIN_HEIGHT);
            let left = slot * ix as f32 + (slot - bar_width) / 2.0;
            let top = (height - bar_height) / 2.0;
            painter.round_rect(
                bounds(
                    point(px(left), px(top)),
                    size(px(bar_width), px(bar_height)),
                ),
                px(bar_width / 2.0),
            )
        })
        .fill()
}

fn playhead(place: Memo<f32>, width: Signal<f32>) -> View {
    // In half points: a tick that moves it less than that draws nothing.
    let x = computed(move || {
        let room = (width.get() - PLAYHEAD_WIDTH).max(0.0);
        (place.get() * room * 2.0).round() / 2.0
    });
    view()
        .absolute()
        .top(px(0.0))
        .bottom(px(0.0))
        .left(px(0.0))
        .w(px(PLAYHEAD_WIDTH))
        .translate_x(move || px(x.get()))
        .bg(|| theme().foreground)
        .pointer_events(PointerEvents::None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_is_played_once_its_middle_is() {
        let bar = 1.0 / BARS as f32;
        assert_eq!(played_bars(0.0), 0);
        assert_eq!(played_bars(bar * 0.4), 0);
        assert_eq!(played_bars(bar * 0.6), 1);
        assert_eq!(played_bars(1.0), BARS);
    }
}
