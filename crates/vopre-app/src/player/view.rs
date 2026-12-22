//! The player card: track buttons, waveform and transport controls.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _,
    button::{Button, ButtonGroup, ButtonVariants as _},
    h_flex,
    label::Label,
    slider::{Slider, SliderEvent, SliderState},
    v_flex,
};
use gpui_kit::component::{Disableable as _, Selectable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use vopre_protocol::PreviewTrack;

use super::envelope::Envelope;
use super::output::Output;
use super::track::{Track, first_result};
use super::waveform::{BARS, Colors, waveform};
use crate::icons::{self, Lucide};
use crate::{units, work};

/// How often the playhead moves while playing.
const TICK: Duration = Duration::from_millis(100);
/// How far the skip keys jump.
const SKIP: Duration = Duration::from_secs(5);

pub enum PlayerEvent {
    /// The user moved the volume slider (0–100).
    VolumeChanged(u32),
}

pub struct PlayerView {
    tracks: Vec<Track>,
    /// Same order as `tracks`; `None` until decoded (or when that failed).
    envelopes: Vec<Option<Envelope>>,
    selected: usize,
    /// Bars of the selected track, rebuilt when it or the timeline changes.
    bars: Vec<f32>,
    /// Length of the longest track known so far; zero until the first one is decoded.
    timeline: Duration,
    /// Where playback is, or resumes.
    position: Duration,
    /// Present while playing.
    output: Option<Output>,
    volume: Entity<SliderState>,
    volume_pct: u32,
    muted: bool,
    /// Place (0–1) under the pointer, and the one being dragged to.
    hover: Option<f32>,
    drag: Option<f32>,
    wave_bounds: Rc<Cell<Bounds<Pixels>>>,
    error: Option<SharedString>,
    /// Focused after using a control, so Space keeps toggling playback.
    owner_focus: FocusHandle,
    _ticker: Option<Task<()>>,
    _loader: Task<()>,
    _volume_changes: Subscription,
}

impl EventEmitter<PlayerEvent> for PlayerView {}

impl PlayerView {
    /// `None` when there is nothing to play.
    pub fn open(
        tracks: &[PreviewTrack],
        volume_pct: u32,
        owner_focus: FocusHandle,
        cx: &mut App,
    ) -> Option<Entity<Self>> {
        let tracks: Vec<Track> = tracks.iter().map(Track::from).collect();
        (!tracks.is_empty()).then(|| cx.new(|cx| Self::new(tracks, volume_pct, owner_focus, cx)))
    }

    fn new(
        tracks: Vec<Track>,
        volume_pct: u32,
        owner_focus: FocusHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let selected = first_result(&tracks);
        let volume = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value(volume_pct as f32)
        });
        let volume_changes = cx.subscribe(&volume, |this, _, event: &SliderEvent, cx| {
            let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
            this.set_volume(value.start().round() as u32, cx);
        });
        Self {
            envelopes: vec![None; tracks.len()],
            selected,
            bars: vec![0.0; BARS],
            timeline: Duration::ZERO,
            position: Duration::ZERO,
            output: None,
            volume,
            volume_pct,
            muted: false,
            hover: None,
            drag: None,
            wave_bounds: Rc::default(),
            error: None,
            owner_focus,
            _ticker: None,
            _loader: Self::load_envelopes(&tracks, selected, cx),
            _volume_changes: volume_changes,
            tracks,
        }
    }

    /// Decode every track in the background, the selected one first.
    fn load_envelopes(tracks: &[Track], selected: usize, cx: &mut Context<Self>) -> Task<()> {
        let mut queue: Vec<(usize, Track)> = tracks.iter().cloned().enumerate().collect();
        queue.sort_by_key(|(ix, _)| *ix != selected);
        work::run_with_progress(
            cx,
            move |report| {
                for (ix, track) in queue {
                    match Envelope::read(&track) {
                        Ok(envelope) => report((ix, envelope)),
                        Err(err) => log::warn!("no waveform: {err}"),
                    }
                }
            },
            |this: &mut Self, batch, cx| {
                for (ix, envelope) in batch {
                    this.timeline = this.timeline.max(envelope.end);
                    this.envelopes[ix] = Some(envelope);
                }
                this.refresh_bars();
                cx.notify();
            },
            |_, (), _| {},
        )
    }

    fn refresh_bars(&mut self) {
        self.bars = match &self.envelopes[self.selected] {
            Some(envelope) => envelope.bars(self.timeline, BARS),
            None => vec![0.0; BARS],
        };
    }

    // -- playback -----------------------------------------------------------------------

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.output.is_some() {
            self.pause();
        } else {
            self.play(cx);
        }
        cx.notify();
    }

    fn play(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        match Output::start(&self.tracks[self.selected], self.position, self.level()) {
            Ok(output) => {
                self.output = Some(output);
                self._ticker = Some(cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(TICK).await;
                        match this.update(cx, |this, cx| this.tick(cx)) {
                            Ok(true) => {}
                            _ => break,
                        }
                    }
                }));
            }
            Err(err) => self.fail(&err),
        }
    }

    fn pause(&mut self) {
        if let Some(output) = self.output.take() {
            self.position = output.position();
        }
        self._ticker = None;
    }

    /// Follow the output; returns whether it is still playing.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(output) = &self.output else {
            return false;
        };
        self.position = output.position();
        if output.device_lost() {
            self.output = None;
            self.error = Some(t!("player.device_lost").into_owned().into());
        } else if output.finished() {
            self.output = None;
            self.position = Duration::ZERO;
        }
        cx.notify();
        self.output.is_some()
    }

    fn seek(&mut self, position: Duration, cx: &mut Context<Self>) {
        self.position = position.min(self.timeline);
        self.restart_output();
        cx.notify();
    }

    /// Jump [`SKIP`] forward or back from where playback is now.
    pub fn skip(&mut self, forward: bool, cx: &mut Context<Self>) {
        let now = match &self.output {
            Some(output) => output.position(),
            None => self.position,
        };
        let to = if forward {
            now + SKIP
        } else {
            now.saturating_sub(SKIP)
        };
        self.seek(to, cx);
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.selected == ix {
            return;
        }
        if let Some(output) = &self.output {
            self.position = output.position();
        }
        self.selected = ix;
        self.error = None;
        self.refresh_bars();
        self.restart_output();
        cx.notify();
    }

    /// Move `by` tracks along the row, going round at either end.
    pub fn step_track(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = self.tracks.len() as isize;
        self.select((self.selected as isize + by).rem_euclid(count) as usize, cx);
    }

    /// While playing, make the output match `selected` and `position`.
    fn restart_output(&mut self) {
        let volume = self.level();
        if let Some(output) = &mut self.output
            && let Err(err) = output.switch(&self.tracks[self.selected], self.position, volume)
        {
            self.fail(&err);
        }
    }

    fn fail(&mut self, detail: &str) {
        log::warn!("preview: {detail}");
        self.output = None;
        self.error = Some(t!("player.failed", error = detail).into_owned().into());
    }

    // -- volume -------------------------------------------------------------------------

    fn level(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            self.volume_pct as f32 / 100.0
        }
    }

    fn set_volume(&mut self, pct: u32, cx: &mut Context<Self>) {
        self.volume_pct = pct;
        self.muted = false;
        self.apply_volume();
        cx.emit(PlayerEvent::VolumeChanged(pct));
        cx.notify();
    }

    fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        self.muted = !self.muted;
        self.apply_volume();
        cx.notify();
    }

    fn apply_volume(&self) {
        if let Some(output) = &self.output {
            output.set_volume(self.level());
        }
    }

    // -- pointer on the waveform --------------------------------------------------------

    /// Place in the song (0–1) at a window position.
    fn place_at(&self, position: Point<Pixels>) -> f32 {
        let bounds = self.wave_bounds.get();
        if bounds.size.width <= px(0.) {
            return 0.0;
        }
        ((position.x - bounds.left()) / bounds.size.width).clamp(0.0, 1.0)
    }

    fn on_drag_end(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(place) = self.drag.take() {
            self.seek(self.timeline.mul_f32(place), cx);
        }
    }

    // -- rendering ----------------------------------------------------------------------

    fn progress(&self) -> f32 {
        if self.timeline.is_zero() {
            0.0
        } else {
            (self.position.as_secs_f32() / self.timeline.as_secs_f32()).min(1.0)
        }
    }

    fn render_tracks(&self, cx: &mut Context<Self>) -> impl IntoElement {
        ButtonGroup::new("player-tracks").children(self.tracks.iter().enumerate().map(
            |(ix, track)| {
                let selected = ix == self.selected;
                Button::new(("player-track", ix))
                    .small()
                    .px_4()
                    .label(track.label())
                    .selected(selected)
                    .when(selected, |b| b.primary())
                    .when(!selected, |b| b.outline())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.focus(&this.owner_focus, cx);
                        this.select(ix, cx);
                    }))
            },
        ))
    }

    fn render_waveform(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let colors = Colors {
            played: theme.primary,
            rest: theme.border,
            playhead: theme.foreground,
        };
        let bounds = self.wave_bounds.clone();
        let progress = self.drag.unwrap_or_else(|| self.progress());
        let hover = self.hover.filter(|_| !self.timeline.is_zero());
        div()
            .id("player-waveform")
            .relative()
            .w_full()
            .h(rems(4.25))
            .cursor_pointer()
            .child(waveform(self.bars.clone(), progress, colors, move |b| {
                bounds.set(b)
            }))
            .when_some(hover, |el, place| {
                el.child(
                    // As wide as the time ever gets, centered on the pointer.
                    h_flex()
                        .absolute()
                        .top(rems(-1.4))
                        .left(relative(place))
                        .w(rems(3.5))
                        .ml(rems(-1.75))
                        .justify_center()
                        .child(
                            div()
                                .px_1p5()
                                .rounded(theme.radius)
                                .bg(theme.primary)
                                .text_color(theme.primary_foreground)
                                .text_xs()
                                .child(units::elapsed(self.timeline.mul_f32(place))),
                        ),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    if !this.timeline.is_zero() {
                        this.drag = Some(this.place_at(event.position));
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let place = this.place_at(event.position);
                this.hover = Some(place);
                if this.drag.is_some() {
                    this.drag = Some(place);
                }
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_drag_end))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_drag_end))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !hovered {
                    this.hover = None;
                    cx.notify();
                }
            }))
    }

    fn render_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let playing = self.output.is_some();
        let position = match self.drag {
            Some(place) => self.timeline.mul_f32(place),
            None => self.position,
        };
        let play_size = rems(2.5);
        h_flex()
            .gap_2()
            .items_center()
            .child(
                Button::new("player-back")
                    .ghost()
                    .icon(Icon::new(Lucide::SkipBack))
                    .tooltip(t!("player.back"))
                    .disabled(self.position.is_zero())
                    .on_click(cx.listener(|this, _, window, cx| {
                        window.focus(&this.owner_focus, cx);
                        this.seek(Duration::ZERO, cx);
                    })),
            )
            .child(
                Button::new("player-toggle")
                    .primary()
                    .size(play_size)
                    .rounded(px(999.))
                    .icon(if playing {
                        icons::pause_fill()
                    } else {
                        icons::play_fill()
                    })
                    .tooltip(if playing {
                        t!("player.pause")
                    } else {
                        t!("player.play")
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        window.focus(&this.owner_focus, cx);
                        this.toggle(cx);
                    })),
            )
            .child(
                h_flex()
                    .gap_1()
                    .text_sm()
                    .child(Label::new(units::elapsed(position)).font_semibold())
                    .child(
                        Label::new(format!("/ {}", units::elapsed(self.timeline)))
                            .text_color(theme.muted_foreground),
                    ),
            )
            .child(div().flex_1())
            .child(
                Button::new("player-mute")
                    .ghost()
                    .icon(Icon::new(if self.level() == 0.0 {
                        Lucide::VolumeX
                    } else {
                        Lucide::Volume2
                    }))
                    .tooltip(if self.muted {
                        t!("player.unmute")
                    } else {
                        t!("player.mute")
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        window.focus(&this.owner_focus, cx);
                        this.toggle_mute(cx);
                    })),
            )
            .child(div().w(rems(6.5)).child(
                Slider::new(&self.volume).accessibility_label(t!("player.volume").into_owned()),
            ))
    }
}

impl Render for PlayerView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tracks = self.render_tracks(cx).into_any_element();
        let waveform = self.render_waveform(cx).into_any_element();
        let controls = self.render_controls(cx).into_any_element();
        let theme = cx.theme();
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .gap_1p5()
                    .child(
                        Icon::new(Lucide::Headphones)
                            .small()
                            .text_color(theme.muted_foreground),
                    )
                    .child(Label::new(t!("player.title")).text_sm().font_semibold()),
            )
            .child(
                v_flex()
                    .gap_3()
                    .p_4()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.group_box)
                    .child(h_flex().child(tracks))
                    .child(waveform)
                    .child(controls)
                    .when_some(self.error.clone(), |el, error| {
                        el.child(Label::new(error).text_xs().text_color(theme.danger))
                    })
                    .child(
                        Label::new(t!("player.hint"))
                            .text_xs()
                            .text_color(theme.muted_foreground),
                    ),
            )
    }
}
