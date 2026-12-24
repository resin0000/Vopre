//! The form a job is made from: the source, the options, the models and Start.
//!
//! The options are in the job's model; this has what the user typed or picked besides them.

mod actions;
mod compute_card;
mod export_panel;
mod file_drop;
mod lyric_panel;
mod midi_panel;
mod mmo_panel;
mod models_panel;
mod presets;
mod sep_panel;
mod sidebar;
mod source_panel;
mod texts;

use std::rc::Rc;
use std::time::Duration;

use nsh_core::prelude::*;
use vopre_core::job::{SourceError, SourceKind};
use vopre_protocol::SepStep;

use self::presets::PresetDialog;
use crate::job::JobHandle;
use crate::services::work;

pub struct CreateProps {
    pub job: JobHandle,
    /// Takes the keyboard focus when a control that had it goes.
    pub root: ElementRef,
    /// The processed song that is picked in the list.
    pub picked_song: ReadSignal<Option<String>>,
}

/// Lives as long as the engine; its views come and go with the tabs. It also owns the dialogs of
/// the model picker and the presets.
#[derive(Clone, Copy)]
pub struct Create {
    job: JobHandle,
    root: ElementRef,
    picked_song: ReadSignal<Option<String>>,
    /// Another kind of source was chosen.
    pick_kind: Stored<Rc<dyn Fn(SourceKind)>>,

    // What the user typed or picked; the options are in the job's model.
    url: Signal<String>,
    /// The official instrumental as a YouTube link (used when no file is picked for it).
    inst_url: Signal<String>,
    lyrics: Signal<String>,
    /// `None` while the box is empty, which counts as 0.
    bpm: Signal<Option<f64>>,
    /// Shown under the source when Start was pressed without a usable one.
    source_error: Signal<Option<SourceError>>,

    show_midi: Signal<bool>,
    show_lyrics: Signal<bool>,
    show_job_models: Signal<bool>,
    /// The step the open model picker is for.
    picking: Signal<Option<SepStep>>,
    preset_dialog: Signal<Option<PresetDialog>>,

    /// The whole form, where sliders and choices use the arrow keys.
    pub options_area: ElementRef,
    url_box: ElementRef,
    inst_url_box: ElementRef,
}

impl Create {
    /// `pick_kind` hears which kind of source was chosen, and changes it in the job's model.
    pub fn new(props: CreateProps, pick_kind: impl Fn(SourceKind) + 'static) -> Self {
        let CreateProps {
            job,
            root,
            picked_song,
        } = props;
        let bpm = job.model.with(|model| model.options.bpm);
        Self {
            job,
            root,
            picked_song,
            pick_kind: stored(Rc::new(pick_kind)),
            url: signal(String::new()),
            inst_url: signal(String::new()),
            lyrics: signal(String::new()),
            bpm: signal(Some(bpm)),
            source_error: signal(None),
            show_midi: signal(false),
            show_lyrics: signal(false),
            show_job_models: signal(false),
            picking: signal(None),
            preset_dialog: signal(None),
            options_area: element_ref(),
            url_box: element_ref(),
            inst_url_box: element_ref(),
        }
    }

    /// The source was changed from outside, so what was wrong with the one before is over.
    pub fn clear_source_error(self) {
        self.source_error.set(None);
    }

    /// One of the form's dialogs is open. Tracked.
    pub fn has_dialog(self) -> bool {
        self.picking.with(Option::is_some) || self.preset_dialog.with(Option::is_some)
    }

    fn focus(self) {
        // Later: the view may only be made in this update.
        work::after(self.job.scope, Duration::ZERO, move || self.root.focus());
    }
}
