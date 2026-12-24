//! Finished pieces that more than one screen shows. Screens use them as they are.

mod download_progress;
mod labels;
mod model_list;
pub mod model_notes;
pub mod stage_text;
mod start_page;

#[allow(unused_imports, reason = "for the screens")]
pub use self::{
    download_progress::download_progress,
    labels::{language_name, preset_label, role_label, step_label, tier_label},
    model_list::{ModelRow, ModelState, model_list, model_status},
    start_page::{on_enter, on_enter_in, start_actions, start_card, start_page},
};
