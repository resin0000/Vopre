//! The player card: the choice of a track, waveform and transport controls.

use std::time::Duration;

use nsh_base::theme;
use nsh_core::prelude::*;
use vopre_core::units;

use super::track::Track;
use super::waveform::waveform;
use super::{Player, Problem};
use crate::t;
use crate::ui::{
    Choice, Face, Icon, button_face, card, danger_color, focus_ring, icon, icon_button, label,
    muted, on_accent, rem, row, segments, slider, tooltip, view_of_width,
};

impl Player {
    /// The card with the tracks, the waveform and the controls.
    pub fn view(self) -> AnyElement {
        // Place in the song (0–1) being dragged to.
        let drag = signal(None::<f32>);
        card()
            .p(rem(1.25))
            .gap(rem(1.25))
            .child(self.track_choice())
            .child(self.waveform_area(drag))
            .child(self.controls(drag))
            .child(dynamic(move || {
                self.problem.get().map(|problem| {
                    muted(move || message(&problem))
                        .text_color(danger_color)
                        .text_center()
                })
            }))
            .into_element()
    }

    /// The duet stems get a row of their own: one row of nine wouldn't be readable.
    fn track_choice(self) -> View {
        let (duet, others): (Vec<_>, Vec<_>) = self
            .tracks
            .get()
            .into_iter()
            .enumerate()
            .partition(|(_, track)| track.kind.is_duet());
        let row_of = move |tracks: Vec<(usize, Track)>| {
            let choices = tracks
                .into_iter()
                .map(|(ix, track)| Choice::new(ix, move || track.label()));
            segments(
                || t!("player.title"),
                self.selected,
                choices,
                false,
                move |ix| self.select(ix),
            )
            .max_w(relative(1.0))
        };
        view()
            .items_center()
            .gap(rem(0.5))
            .child(row_of(others))
            .children((!duet.is_empty()).then(|| row_of(duet)))
    }

    /// Press or drag to seek. What is drawn in it lets the pointer through, so every position in
    /// an event is one in this view.
    fn waveform_area(self, drag: Signal<Option<f32>>) -> View {
        let width = signal(0.0_f32);
        // Place under the pointer.
        let hover = signal(None::<f32>);
        let place = move |x: Points| {
            let width = width.get_untracked();
            if width > 0.0 {
                (x.0 / width).clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let has_length = computed(move || !self.timeline.get().is_zero());
        let hovered = computed(move || has_length.get() && hover.get().is_some());
        let playhead = computed(move || drag.get().unwrap_or_else(|| self.progress()));
        view()
            .w_full()
            .h(rem(8.25))
            .cursor_pointer()
            .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width.0))
            .claim_touches(TouchClaim::on_start())
            .keep_touches(true)
            .on_responder_grant(move |event: &ResponderEvent| {
                if has_length.get_untracked() {
                    drag.set(Some(place(event.location.x)));
                }
            })
            .on_responder_move(move |event: &ResponderEvent| {
                if drag.get_untracked().is_some() {
                    drag.set(Some(place(event.location.x)));
                }
            })
            .on_responder_release(move |_: &ResponderEvent| {
                if let Some(place) = drag.get_untracked() {
                    drag.set(None);
                    self.seek(self.timeline.get_untracked().mul_f32(place));
                }
            })
            .on_responder_terminate(move |_: &ResponderEvent| drag.set(None))
            .on_mouse_move(move |event: &MouseEvent| {
                hover.set(Some(place(event.position.x)));
            })
            .on_mouse_leave(move |_: &MouseEvent| hover.set(None))
            .children(waveform(self.bars, playhead, width))
            .child(when(hovered, move || self.hover_time(hover, width)))
    }

    /// The time under the pointer, above the waveform.
    fn hover_time(self, hover: Signal<Option<f32>>, width: Signal<f32>) -> View {
        let at = move || hover.get().unwrap_or_default();
        // As wide as the time ever gets, centered on the pointer.
        view()
            .absolute()
            .pointer_events(PointerEvents::None)
            .top(rem(-1.4))
            .left(px(0.0))
            .w(rem(3.5))
            .translate_x(move || px(at() * width.get()) - rem(1.75)())
            .items_center()
            .child(
                view()
                    .px(px(6.0))
                    .rounded(|| theme().radius)
                    .bg(|| theme().primary)
                    .child(
                        muted(move || units::elapsed(self.timeline.get().mul_f32(at())))
                            .text_color(|| theme().primary_foreground),
                    ),
            )
    }

    fn controls(self, drag: Signal<Option<f32>>) -> View {
        let at_start = computed(move || self.position.get().is_zero());
        let time = computed(move || {
            units::elapsed(match drag.get() {
                Some(place) => self.timeline.get().mul_f32(place),
                None => self.position.get(),
            })
        });
        let time = label(move || {
            let whole = units::elapsed(self.timeline.get());
            format!("{} / {whole}", time.get())
        });
        let back = icon_button(|| Icon::SkipBack, || t!("player.back"))
            .disabled(at_start)
            .on_press(move || self.seek(Duration::ZERO));
        // The outer parts take the same width, and there is as much room after the big button as the
        // one before it takes: that keeps it in the middle.
        row()
            .gap(rem(1.0))
            .child(
                view()
                    .flex_1()
                    .child(time.tabular_nums().number_of_lines(1_u32)),
            )
            .child(
                row()
                    .gap(rem(0.75))
                    .child(back)
                    .child(self.play_button())
                    .child(view_of_width(2.0)),
            )
            .child(self.volume().flex_1().justify_end())
    }

    fn play_button(self) -> impl IntoElement {
        let playing = self.playing;
        let name = move || match playing.get() {
            true => t!("player.pause"),
            false => t!("player.play"),
        };
        let button = nsh_base::button()
            .on_press(move || self.toggle())
            .accessibility_label(move || Some(name().into()))
            .size(rem(2.75))
            .flex_none()
            .items_center()
            .justify_center()
            .rounded_full()
            .focus_visible(focus_ring)
            .tooltip(tooltip(move || {
                format!("{}\n{}", name(), t!("player.keys"))
            }));
        button_face(button, || Face::Accent, || false).child(dynamic(move || {
            let glyph = match playing.get() {
                true => Icon::PauseFill,
                false => Icon::PlayFill,
            };
            icon(glyph, 1.125).text_color(on_accent)
        }))
    }

    fn volume(self) -> View {
        let silent = computed(move || self.muted.get() || self.volume_pct.get() == 0);
        let slider_area = element_ref();
        slider_area.on_focus_in(move || self.on_slider.set(true));
        slider_area.on_focus_out(move || self.on_slider.set(false));
        row()
            .child(
                icon_button(
                    move || match silent.get() {
                        true => Icon::VolumeOff,
                        false => Icon::Volume,
                    },
                    move || match self.muted.get() {
                        true => t!("player.unmute"),
                        false => t!("player.mute"),
                    },
                )
                .on_press(move || self.toggle_mute()),
            )
            .child(view_of_width(7.5).element_ref(&slider_area).child(slider(
                || t!("player.volume"),
                move || f64::from(self.volume_pct.get()),
                (0.0, 100.0, 1.0),
                false,
                move |pct| self.set_volume(pct.round() as u32),
            )))
    }

    /// The playhead's place (0–1). Tracked.
    fn progress(self) -> f32 {
        let timeline = self.timeline.get();
        if timeline.is_zero() {
            0.0
        } else {
            (self.position.get().as_secs_f32() / timeline.as_secs_f32()).min(1.0)
        }
    }
}

fn message(problem: &Problem) -> String {
    match problem {
        Problem::DeviceLost => t!("player.device_lost"),
        Problem::Failed(detail) => t!("player.failed", error = detail),
    }
}
