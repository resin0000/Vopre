//! Vopre's styled controls. nsh's own (`nsh_base`) have behavior but no look; screens use these
//! and only go to `nsh_base` for something that is missing here.
//!
//! Every text, `disabled`, `selected` and so on takes a value or something that is read again
//! when it changes: a signal, a memo, or a closure (`|| t!("…")`).

mod basics;
mod button;
mod choice;
mod dialog;
mod face;
mod feedback;
mod icons;
mod input;
mod list;
mod rows;
mod toast;
mod tokens;
mod tooltip;

#[allow(unused_imports, reason = "the set the screens choose from")]
pub use self::{
    basics::{
        BAR_ROOM, MONO, body_text, card, card_title, code, col, divider, heading, label, muted,
        page, rem, row, scale, scroll_from, secondary, set_scale, surface, view_of_width,
    },
    button::{Button, button, icon_button},
    choice::{
        Choice, checkbox, focus_ring, radio_group, segments, select, select_open, slider, switch,
    },
    dialog::{
        Confirm, QuestionId, confirm, confirm_host, confirm_while, confirming, dialog,
        dialog_actions, is_asking,
    },
    face::{Face, button_face, face},
    feedback::{Tone, alert, kbd, progress_bar, skeleton, spinner, tag, titled_alert},
    icons::{Icon, icon},
    input::{number_input, search_input, text_area, text_input},
    list::{collapsible, disclosure_button, virtual_list},
    rows::{
        custom_row, expander, group, link_row, name_with_path, option_row, sub_row, value_text,
        with_placeholder,
    },
    toast::{ToastKind, toast, toast_host},
    tokens::{
        accent, accent_text, bar_radius, card_fill, card_line, card_radius, content_layer,
        control_color, control_hover, control_radius, control_radius_outer, danger_color,
        divider_color, floating, floating_small, groove_color, on_accent, outline_color,
        raised_color, secondary_color, sidebar_layer, subtle_color, success_color, tertiary_color,
        text_color, warning_color,
    },
    tooltip::{full_text_on_hover, info_hint, tooltip, with_hint},
};
