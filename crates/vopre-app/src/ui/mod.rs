//! Vopre's styled controls. nsh's own (`nsh_base`) have behavior but no look; screens use these
//! and only go to `nsh_base` for something that is missing here.
//!
//! Every text, `disabled`, `selected` and so on takes a value or something that is read again
//! when it changes: a signal, a memo, or a closure (`|| t!("…")`).

mod basics;
mod button;
mod choice;
mod dialog;
mod feedback;
mod icons;
mod input;
mod list;
mod toast;
mod tooltip;

#[allow(unused_imports, reason = "the set the screens choose from")]
pub use self::{
    basics::{
        MONO, body_text, card, card_title, code, col, danger_color, divider, field_box, heading,
        info_color, label, muted, page, rem, row, secondary, secondary_color, set_scale,
        success_color, surface, view_of_width, warning_color,
    },
    button::{Button, button, icon_button},
    choice::{Choice, checkbox, radio_group, segments, select, select_open, slider, switch},
    dialog::{
        Confirm, QuestionId, confirm, confirm_host, confirm_while, confirming, dialog,
        dialog_actions, is_asking,
    },
    feedback::{Tone, alert, kbd, progress_bar, skeleton, spinner, tag},
    icons::{Icon, icon},
    input::{number_input, search_input, text_area, text_input},
    list::{collapsible, disclosure_button, virtual_list},
    toast::{ToastKind, toast, toast_host},
    tooltip::{full_text_on_hover, info_hint, tooltip, with_hint},
};
