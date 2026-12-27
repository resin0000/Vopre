//! The bar that floats over the bottom of every page: Start with what it would make, the job at
//! work with its steps, how it ended, and the downloads of the model library.
//!
//! What shows is worked out in the core (`vopre_core::bar`); the shell gives it as `state` and does
//! what a [`BarEvent`] asks for. Progress comes several times a second and must only change texts
//! and lines, so the view is made from [`Shape`], which stays the same meanwhile.

mod ended;
mod start;
mod steps;
mod texts;
mod work;

use std::time::Duration;

use nsh_core::PointerEvents;
use nsh_core::prelude::*;
use vopre_core::bar::BarState;
use vopre_core::job::{Run, StartPage};
use vopre_core::library::DownloadOutcome;

use crate::job::JobHandle;
use crate::services::work::after;
use crate::t;
use crate::ui::{
    bar_radius, card_title, divider_color, floating, focus_ring, raised_color, rem, scale,
    secondary,
};

/// The most it takes, in rems, on every page.
const WIDTH: f32 = 55.0;
/// From the bottom of the window.
const MARGIN: f32 = 1.0;
/// The bar when it is closed, at its tallest: opened, all of it is at most [`OPENED`] of the window.
const CLOSED: f32 = 5.25;
const OPENED: f32 = 0.6;

pub enum BarEvent {
    /// Separate, Make track or Redo, as the page has it.
    Start,
    /// Cancel the job.
    Cancel,
    CancelDownload,
    OpenSong,
    TryAgain,
    /// Put away how the job ended.
    Dismiss,
    DismissDownload,
    RestartEngine,
    ShowModels,
    /// Go to the step without a model.
    ChooseModel,
}

/// Lives as long as the engine. Its view is there once, whatever page shows.
#[derive(Clone, Copy)]
pub struct Bar {
    job: JobHandle,
    emit: Stored<Box<dyn Fn(BarEvent)>>,
    /// The page that shows, if it has a Start button.
    page: Memo<Option<StartPage>>,
    state: Memo<BarState>,
    shape: Memo<Shape>,
    /// Stopping after the current step or model.
    cancelling: Memo<bool>,
    /// The steps or the details were opened; see [`Self::is_open`].
    open: Signal<bool>,
    height: Signal<Points>,
    region: ElementRef,
    /// Whether the keyboard focus is in the bar.
    has_focus: Stored<bool>,
    /// The Cancel button was pressed, which asks in a dialog that takes the focus.
    cancel_pressed: Stored<bool>,
}

/// What the view is made from.
#[derive(Debug, Clone, PartialEq)]
enum Shape {
    Nothing,
    Start,
    /// A job or a download at work.
    Work,
    /// How it ended, which doesn't change any more.
    Ended(BarState),
}

impl Shape {
    fn of(state: &BarState) -> Self {
        match state {
            BarState::Nothing => Self::Nothing,
            BarState::Ready(_) | BarState::NoSong | BarState::Blocked(_) => Self::Start,
            BarState::Downloading { .. }
            | BarState::Running(_)
            | BarState::Cancelling { .. }
            | BarState::LibraryDownload(_) => Self::Work,
            BarState::Done { .. }
            | BarState::Failed { .. }
            | BarState::Cancelled { .. }
            | BarState::LibraryEnded(_) => Self::Ended(state.clone()),
        }
    }

    /// There is more to say about how it ended.
    fn has_details(&self) -> bool {
        matches!(
            self,
            Self::Ended(
                BarState::Failed { .. }
                    | BarState::LibraryEnded(
                        DownloadOutcome::Failed(_) | DownloadOutcome::SomeFailed { .. }
                    )
            )
        )
    }
}

/// How much of the bar fits beside its buttons, which never give way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Room {
    /// Only what can't be left out.
    Tight,
    /// All but the elapsed time.
    Some,
    All,
}

impl Room {
    /// `width` of the bar in rems.
    fn of(width: f32) -> Self {
        match width {
            ..36.0 => Self::Tight,
            36.0..44.0 => Self::Some,
            _ => Self::All,
        }
    }
}

impl Bar {
    /// `state` and `page` are read like bindings. `root` takes the keyboard focus when the bar goes
    /// that had it.
    pub fn new(
        job: JobHandle,
        root: ElementRef,
        page: impl Fn() -> Option<StartPage> + 'static,
        state: impl Fn() -> BarState + 'static,
        on_event: impl Fn(BarEvent) + 'static,
    ) -> Self {
        let state = computed(state);
        let shape = computed(move || state.with(Shape::of));
        let cancelling = computed(move || {
            state.with(|state| match state {
                BarState::Cancelling { .. } => true,
                BarState::LibraryDownload(download) => download.cancelling,
                _ => false,
            })
        });
        let this = Self {
            job,
            emit: stored(Box::new(on_event)),
            page: computed(page),
            state,
            shape,
            cancelling,
            open: signal(false),
            height: signal(px(0.0)),
            region: element_ref(),
            has_focus: stored(false),
            cancel_pressed: stored(false),
        };
        this.keep_focus(root);
        this.announce();
        this
    }

    fn send(self, event: BarEvent) {
        self.emit.with(|emit| emit(event));
    }

    /// `width` is that of the content under it, in rems.
    pub fn view(self, width: impl Fn() -> f32 + 'static) -> View {
        let room = computed(move || Room::of(width().min(WIDTH)));
        view()
            .pointer_events(PointerEvents::BoxNone)
            .absolute()
            .left_0()
            .right_0()
            .bottom(rem(MARGIN))
            .px(rem(1.5))
            .items_center()
            .child(when(move || self.is_shown(), move || self.surface(room)))
    }

    fn surface(self, room: Memo<Room>) -> View {
        let content = dynamic(move || match self.shape.get() {
            Shape::Nothing => view(),
            Shape::Start => self.start_row(),
            Shape::Work => self.work_row(room),
            Shape::Ended(state) => self.ended_row(state, room),
        });
        floating(view())
            .element_ref(&self.region)
            // Not by itself a stop for much: it keeps the focus when a button in it goes.
            .focusable(true)
            .role(AccessibilityRole::Region)
            .label(|| t!("bar.name"))
            .focus_visible(focus_ring)
            .w_full()
            .max_w(rem(WIDTH))
            .rounded(bar_radius())
            .bg(raised_color)
            .on_layout(move |frame: &Bounds<Points>| self.height.set(frame.size.height))
            .child(when(move || self.is_open(), move || self.opened(room)))
            .child(content)
    }

    // -- the part that opens ------------------------------------------------------------

    fn can_open(self) -> bool {
        match self.shape.get() {
            Shape::Work => self
                .job
                .read_run(|model| matches!(model.run(), Run::Running { .. })),
            shape => shape.has_details(),
        }
    }

    /// The steps or the details show. Tracked.
    pub fn is_open(self) -> bool {
        self.open.get() && self.can_open()
    }

    pub fn close(self) {
        self.open.set(false);
    }

    fn toggle(self) {
        if untracked(|| self.can_open()) {
            self.open.update(|open| *open = !*open);
        }
    }

    fn opened(self, room: Memo<Room>) -> View {
        let (content, at) = match self.shape.get_untracked() {
            Shape::Ended(state) => (self.details(state), px(0.0)),
            _ => (self.steps(room), self.step_offset()),
        };
        let height = move || {
            let window = nsh_core::element::window().height.0;
            px((window * OPENED - CLOSED * 16.0 * scale()).max(0.0))
        };
        view()
            .child(
                scroll()
                    .max_h(height)
                    .content_offset(Point { x: px(0.0), y: at })
                    .child(
                        view()
                            .px(rem(1.0))
                            .pt(rem(0.75))
                            .pb(rem(0.5))
                            .child(content),
                    ),
            )
            .child(view().h(px(1.0)).mx(rem(1.0)).bg(divider_color))
    }

    /// The closed bar around `content`. A press beside its buttons opens it, if there is more.
    fn row(self) -> View {
        let opens = computed(move || self.can_open());
        view()
            .accessible(false)
            .focusable(false)
            .on_press(move || self.toggle())
            .style_with(move |s| if opens.get() { s.cursor_pointer() } else { s })
            .flex_row()
            .items_center()
            .min_h(rem(4.25))
            .gap(rem(0.875))
            .pl(rem(1.0))
            .pr(rem(0.75))
            .py(rem(0.5))
    }

    // -- around it ----------------------------------------------------------------------

    /// There is something to show. Tracked.
    fn is_shown(self) -> bool {
        self.shape.with(|shape| *shape != Shape::Nothing)
    }

    /// What it covers at the bottom of the window. Tracked.
    pub fn covers(self) -> Points {
        if self.is_shown() {
            self.height.get() + rem(MARGIN)()
        } else {
            px(0.0)
        }
    }

    /// The button that had the focus may go with a new state: the bar takes it then, so that Tab
    /// goes on from there. Not the next button, which a second Return would press.
    fn keep_focus(self, root: ElementRef) {
        self.region.on_focus_in(move || {
            self.has_focus.replace(true);
        });
        self.region.on_focus_out(move || {
            self.has_focus.replace(false);
        });
        let before = stored((Shape::Nothing, false));
        effect(move || {
            let now = (self.shape.get(), self.cancelling.get());
            let was = before.replace(now.clone());
            if was == now {
                return;
            }
            if was.0 != now.0 {
                untracked(|| self.close());
            }
            let asked = self.cancel_pressed.replace(false) && now.1;
            if self.has_focus.get() || asked {
                // Whatever had it goes or is off now, in this update.
                after(self.job.scope, Duration::ZERO, move || {
                    if untracked(|| self.is_shown()) {
                        self.region.focus();
                    } else {
                        root.focus();
                    }
                });
            }
        });
    }

    /// Have screen readers say what a job or a download does now, but no percentages.
    fn announce(self) {
        let spoken = computed(move || self.state.with(texts::spoken));
        let said = stored(None);
        effect(move || {
            // Told once, also when another page hid it for a while.
            if let Some(text) = spoken.get()
                && said.replace(Some(text.clone())).as_ref() != Some(&text)
            {
                nsh_core::element::announce_for_accessibility(text);
            }
        });
    }
}

/// The first line of the bar.
fn title(text: impl IntoReactive<SharedString>) -> Text {
    card_title(text).number_of_lines(1_u32)
}

/// The line under it.
fn caption(text: impl IntoReactive<SharedString>) -> Text {
    secondary(text).number_of_lines(1_u32)
}

/// Takes the presses of the button in it while that is off, which would open the bar.
fn takes_presses(button: impl IntoElement) -> View {
    view()
        .accessible(false)
        .focusable(false)
        .on_press(|| {})
        .child(button)
}

/// What stands between the icon and the buttons.
fn words() -> View {
    view().flex_1().min_w_0().gap(rem(0.125))
}

#[cfg(test)]
mod tests {
    use vopre_core::job::JobError;

    use super::*;

    #[test]
    fn the_elapsed_time_gives_way_first() {
        // The bar in the window as it first opens, in the smallest, and there at 150% UI scale.
        assert_eq!(Room::of(55.0), Room::All);
        assert_eq!(Room::of(51.5), Room::All);
        assert_eq!(Room::of(40.0), Room::Some);
        assert_eq!(Room::of(32.3), Room::Tight);
        assert!(Room::Tight < Room::Some && Room::Some < Room::All);
    }

    #[test]
    fn progress_does_not_change_the_shape() {
        let downloading = |done| BarState::Downloading {
            job: None,
            what: "A model".into(),
            done,
            total: 100,
        };
        assert_eq!(Shape::of(&downloading(1)), Shape::of(&downloading(2)));
        let cancelling = BarState::Cancelling {
            job: None,
            download: true,
        };
        assert_eq!(Shape::of(&downloading(1)), Shape::of(&cancelling));
        assert_eq!(Shape::of(&BarState::NoSong), Shape::Start);
    }

    #[test]
    fn only_what_failed_has_details() {
        let failed = BarState::Failed {
            job: None,
            error: JobError::EngineExited,
            can_retry: false,
        };
        let cancelled = BarState::Cancelled {
            job: None,
            after: None,
            download: true,
            can_retry: true,
        };
        assert!(Shape::of(&failed).has_details());
        assert!(!Shape::of(&cancelled).has_details());
        for (outcome, has) in [
            (DownloadOutcome::Installed, false),
            (DownloadOutcome::Cancelled, false),
            (DownloadOutcome::Failed("no network".into()), true),
        ] {
            assert_eq!(
                Shape::of(&BarState::LibraryEnded(outcome)).has_details(),
                has
            );
        }
    }
}
