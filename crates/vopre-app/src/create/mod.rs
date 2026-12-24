//! The form a job is made from: the source, the options and the models. Start is in the bottom bar.
//! The Redo pages of an open song have some of the same cards; a [`StartPage`] tells a card which
//! page it is on.
//!
//! The options are in the job's model; this has what the user typed or picked besides them.
//!
//! [`StartPage`]: vopre_core::job::StartPage

mod actions;
mod export_panel;
mod file_drop;
mod form;
mod lyric_panel;
mod midi_panel;
mod mmo_panel;
mod models_panel;
mod presets;
mod redo;
mod sep_panel;
mod source_panel;
mod texts;

use std::time::Duration;

use nsh_core::prelude::*;
use vopre_core::job::SourceError;
use vopre_protocol::SepStep;

use self::presets::PresetDialog;
use crate::job::JobHandle;
use crate::services::work;

/// Lives as long as the engine; its views come and go with the pages. It also owns the dialogs of
/// the model picker and the presets.
#[derive(Clone, Copy)]
pub struct Create {
    job: JobHandle,
    /// Takes the keyboard focus when a control that had it goes.
    root: ElementRef,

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

    /// The scroll view of the form.
    form: ElementRef,
    /// What a problem with the source is about gets the focus.
    file_button: ElementRef,
    url_box: ElementRef,
    inst_url_box: ElementRef,
    /// "Change…" of every step, in the order of `SepStep::ALL`.
    step_buttons: [ElementRef; 3],
}

impl Create {
    pub fn new(job: JobHandle, root: ElementRef) -> Self {
        let bpm = job.model.with(|model| model.options.bpm);
        Self {
            job,
            root,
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
            form: element_ref(),
            file_button: element_ref(),
            url_box: element_ref(),
            inst_url_box: element_ref(),
            step_buttons: [element_ref(), element_ref(), element_ref()],
        }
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
