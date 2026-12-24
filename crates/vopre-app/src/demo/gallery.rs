//! `--gallery`: every control of `ui/` on one page, to look at and to copy from.

use nsh_core::prelude::*;
use vopre_protocol::Language;

use crate::i18n;
use crate::services::{files, work};
use crate::shared::{
    ModelRow, ModelState, download_progress, language_name, model_list, model_status,
};
use crate::t;
use crate::ui::*;

fn section(title: &'static str, content: View) -> View {
    card().child(card_title(title)).child(content)
}

fn line() -> View {
    row().flex_wrap().gap(rem(0.75))
}

pub fn gallery() -> AnyElement {
    page(
        64.0,
        col()
            .gap(rem(1.5))
            .child(buttons())
            .child(choices())
            .child(options())
            .child(inputs())
            .child(feedback())
            .child(overlays())
            .child(layers())
            .child(lists())
            .child(icons()),
    )
    .into_element()
}

/// Every look, in one state.
fn looks(set: fn(Button) -> Button) -> View {
    line()
        .child(set(button("Primary").primary()))
        .child(set(button("Standard")))
        .child(set(button("With icon…").icon(Icon::FolderOpen)))
        .child(set(button("Quiet").ghost()))
        .child(set(button("Delete").danger().icon(Icon::Trash)))
        .child(set(button("Update").info().icon(Icon::ArrowDown)))
        .child(set(icon_button(|| Icon::Trash, "Delete").standard()))
        .child(set(icon_button(|| Icon::RefreshCw, "Refresh")))
}

fn buttons() -> View {
    let busy = signal(false);
    let tab = signal(0);
    let choices = move |quiet: bool| {
        row()
            .gap(rem(0.25))
            .children(["First", "Second", "Third"].into_iter().enumerate().map(
                move |(ix, name)| {
                    let one = button(name);
                    let one = if quiet { one.ghost() } else { one };
                    one.selected(move || tab.get() == ix)
                        .on_press(move || tab.set(ix))
                },
            ))
    };
    section(
        "Buttons",
        col()
            .gap(rem(0.75))
            .child(muted("Normal"))
            .child(looks(|button| button))
            .child(muted("Disabled"))
            .child(looks(|button| {
                button.disabled(true).tooltip("Why it is off")
            }))
            .child(muted("Loading"))
            .child(looks(|button| button.loading(true)))
            .child(muted(
                "Sizes: big (the bottom bar's), normal, small, extra small",
            ))
            .child(
                line()
                    .child(button("Separate").primary().big().icon(Icon::PlayFill))
                    .child(button("Cancel").big())
                    .child(button("Normal"))
                    .child(button("Small").small())
                    .child(button("Extra small").xsmall().icon(Icon::Search)),
            )
            .child(muted("One of several, flat and quiet"))
            .child(line().child(choices(false)).child(choices(true)))
            .child(
                line()
                    .child(
                        button("Load")
                            .primary()
                            .loading(busy)
                            .on_press(move || busy.set(true)),
                    )
                    .child(button("Stop").on_press(move || busy.set(false))),
            ),
    )
}

fn choices() -> View {
    let tier = signal(1);
    let ticked = signal(true);
    let on = signal(true);
    let volume = signal(40.0);
    let tiers = || {
        [
            Choice::new(0, || t!("job.tier.fast")).tooltip(|| t!("job.tier.fast_hint")),
            Choice::new(1, || t!("job.tier.balanced")),
            Choice::new(2, || t!("job.tier.quality")),
        ]
    };
    let radios = move |name: &'static str, off: bool| {
        radio_group(
            name,
            tier,
            [
                Choice::new(0, "One"),
                Choice::new(1, "Two, with a longer text beside it"),
                Choice::new(2, "Three"),
            ],
            off,
            move |picked| tier.set(picked),
        )
    };
    let language = |off: bool| {
        view_of_width(10.0).child(select(
            || t!("app.language"),
            || Some(i18n::language()),
            || {
                Language::ALL
                    .into_iter()
                    .map(|one| (one, language_name(one).to_owned()))
                    .collect()
            },
            off,
            i18n::apply,
        ))
    };
    section(
        "Choices",
        col()
            .gap(rem(0.75))
            .child(muted(
                "Segments: normal, one of them off, all off, as wide as the card",
            ))
            .child(
                line()
                    .child(segments("Tier", tier, tiers(), false, move |v| tier.set(v)))
                    .child(segments(
                        "One off",
                        tier,
                        [
                            Choice::new(0, "WAV"),
                            Choice::new(1, "FLAC"),
                            Choice::new(2, "MP3").disabled(true),
                        ],
                        false,
                        move |v| tier.set(v),
                    ))
                    .child(segments("Off", tier, tiers(), true, |_| {})),
            )
            .child(segments("Wide", tier, tiers(), false, move |v| tier.set(v)))
            .child(
                line()
                    .child(checkbox(ticked, "Checkbox", false, move |v| ticked.set(v)))
                    .child(checkbox(
                        move || !ticked.get(),
                        "Other",
                        false,
                        move |v| {
                            ticked.set(!v);
                        },
                    ))
                    .child(checkbox(true, "Off", true, |_| {}))
                    .child(checkbox(false, "Off", true, |_| {}))
                    .child(switch(on, "Switch", false, move |v| on.set(v)))
                    .child(switch(
                        move || !on.get(),
                        "Other",
                        false,
                        move |v| on.set(!v),
                    ))
                    .child(switch(true, "Off", true, |_| {}))
                    .child(switch(false, "Off", true, |_| {})),
            )
            .child(line().child(language(false)).child(language(true)))
            .child(
                row()
                    .gap(rem(1.0))
                    .child(slider(
                        "Volume",
                        volume,
                        (0.0, 100.0, 5.0),
                        false,
                        move |v| volume.set(v),
                    ))
                    .child(value_text(move || format!("{:.0}%", volume.get())).w(rem(3.0)))
                    .child(slider("Off", volume, (0.0, 100.0, 5.0), true, |_| {})),
            )
            .child(
                row()
                    .items_start()
                    .gap(rem(2.0))
                    .child(radios("Radio", false))
                    .child(radios("Off", true)),
            ),
    )
}

fn options() -> View {
    let midi = signal(true);
    let lead = signal(true);
    let tier = signal(1);
    group(
        "Options in a grouped card",
        [
            option_row(
                "Quality",
                Some("What the option does, in one line.".into_reactive()),
                segments(
                    "Quality",
                    tier,
                    [Choice::new(0, "Efficient"), Choice::new(1, "Balanced")],
                    false,
                    move |v| tier.set(v),
                ),
            ),
            option_row(
                "Vocals to MIDI",
                None,
                switch(midi, "", false, move |v| midi.set(v))
                    .accessibility_label(|| Some("Vocals to MIDI".into())),
            ),
            sub_row(
                "Lead vocal",
                Some("Belongs to the one above.".into_reactive()),
                switch(lead, "", move || !midi.get(), move |v| lead.set(v))
                    .accessibility_label(|| Some("Lead vocal".into())),
            ),
            option_row("Save to", None, button("Change…")),
        ],
    )
}

/// The colors and corners of what has no control yet: the window's layers and the bottom bar.
fn layers() -> View {
    let layer = |name: &'static str, color: fn() -> AdaptiveColor| {
        view()
            .p(rem(1.0))
            .rounded(card_radius())
            .border_1()
            .border_color(card_line)
            .bg(color)
            .child(label(name))
    };
    section(
        "Layers",
        col()
            .gap(rem(1.0))
            .child(
                line()
                    .child(layer("Content", content_layer))
                    .child(layer("Sidebar", sidebar_layer))
                    .child(layer("Card", card_fill)),
            )
            .child(
                floating(row())
                    .rounded(bar_radius())
                    .bg(raised_color)
                    .min_h(rem(4.25))
                    .pl(rem(1.0))
                    .pr(rem(0.75))
                    .child(
                        col()
                            .gap(rem(0.125))
                            .flex_1()
                            .child(card_title("The bottom bar"))
                            .child(secondary("Its color, corners, shadow and button")),
                    )
                    .child(button("Separate").primary().big().icon(Icon::PlayFill)),
            ),
    )
}
fn inputs() -> View {
    let name = signal(String::new());
    let lyrics = signal("一行目\n二行目".to_owned());
    let bpm = signal(Some(120.0));
    section(
        "Inputs",
        col()
            .gap_3()
            .child(
                text_input("Name", name, move |text| name.set(text.to_owned()))
                    .placeholder("https://www.youtube.com/watch?v=…"),
            )
            .child(text_input("Off", "Disabled".to_owned(), |_| {}).disabled(true))
            .child(search_input(
                || t!("models.search"),
                name,
                move |text| name.set(text.to_owned()),
            ))
            .child(text_area("Lyrics", 4.0, lyrics, move |text| {
                lyrics.set(text.to_owned());
            }))
            .child(
                line()
                    .child(number_input(
                        "BPM",
                        bpm,
                        (0.0, 400.0, 1.0),
                        false,
                        move |v| bpm.set(v),
                    ))
                    .child(number_input("Off", bpm, (0.0, 400.0, 1.0), true, |_| {}))
                    .child(muted(move || format!("{:?}", bpm.get())))
                    .child(code(move || name.get())),
            ),
    )
}

fn feedback() -> View {
    let done = signal(40_u64);
    section(
        "Feedback",
        col()
            .gap_3()
            .child(alert(Tone::Neutral, "A remark."))
            .child(alert(Tone::Info, "Something to know."))
            .child(alert(Tone::Success, "It worked."))
            .child(
                alert(Tone::Warning, || t!("app.engine_stopped"))
                    .child(button(|| t!("app.restart_engine"))),
            )
            .child(alert(Tone::Danger, "It didn't work."))
            .child(
                line()
                    .child(tag(Tone::Neutral, "Tag"))
                    .child(tag(Tone::Info, "Info"))
                    .child(tag(Tone::Success, "Success"))
                    .child(tag(Tone::Warning, "Warning"))
                    .child(tag(Tone::Danger, "Danger"))
                    .child(kbd("mod+enter"))
                    .child(kbd("space"))
                    .child(spinner(1.0))
                    .child(skeleton(8.0)),
            )
            .child(progress_bar("Unknown", None::<f32>))
            .child(download_progress("Demo model", move || {
                (done.get() * 1_000_000, 100_000_000)
            }))
            .child(row().child(button("More").small().on_press(move || {
                done.update(|n| *n = (*n + 10) % 110);
            }))),
    )
}

fn overlays() -> View {
    let scope = Owner::current();
    let open = signal(false);
    section(
        "Dialogs, messages, hints",
        line()
            .child(button("Dialog").on_press(move || open.set(true)))
            .child(button("Confirm").on_press(move || {
                confirm(
                    scope,
                    Confirm {
                        title: "Delete this?".into(),
                        body: "It can't be undone.".into(),
                        action: "Delete".into(),
                        keep: None,
                        danger: true,
                    },
                    || toast(ToastKind::Success, "Confirmed"),
                );
            }))
            .child(button("Question").on_press(move || {
                confirm(
                    scope,
                    Confirm {
                        title: "Do this again?".into(),
                        body: "It takes a few minutes.".into(),
                        action: "Do it".into(),
                        keep: None,
                        danger: false,
                    },
                    || toast(ToastKind::Success, "Confirmed"),
                );
            }))
            .child(button("Info toast").on_press(|| toast(ToastKind::Info, "For your information")))
            .child(button("Error toast").on_press(|| {
                toast(
                    ToastKind::Error,
                    "Something went wrong, and this is a longer text about it.",
                );
            }))
            .child(button("Pick a file").on_press(move || {
                work::spawn_in(scope, async {
                    if let Some(path) = files::pick_audio("Pick a song".into()).await {
                        toast(ToastKind::Info, path.display().to_string());
                    }
                });
            }))
            .child(with_hint(label("With a hint"), "The hint."))
            .child(
                view()
                    .tooltip(tooltip("A tooltip. Long texts wrap: this one says why a button is off and what to do about it.").default_open(true))
                    .child(label("Tooltip open at first")),
            )
            .child(dialog(
                open,
                "A dialog",
                40.0,
                move || open.set(false),
                move || {
                    col()
                        .child(body_text("Its content, made anew at each opening."))
                        .child(
                            button("Toast over the dialog")
                                .on_press(|| toast(ToastKind::Info, "Over the dialog?")),
                        )
                        .child(
                            dialog_actions()
                                .child(button("Done").primary().on_press(move || open.set(false))),
                        )
                },
            )),
    )
}

fn lists() -> View {
    let open = signal(true);
    section(
        "Lists",
        col()
            .child(model_list(|| {
                vec![
                    ModelRow {
                        name: "Demo vocals fast".into(),
                        role: Some("Step 1".into()),
                        state: ModelState::Installed,
                    },
                    ModelRow {
                        name: "Demo karaoke fast".into(),
                        role: None,
                        state: ModelState::Download { bytes: 120_000_000 },
                    },
                ]
            }))
            .child(
                row()
                    .child(label("A virtual list of 10 000").flex_1())
                    .child(disclosure_button(open, "Show the list")),
            )
            .child(collapsible(open, || {
                view()
                    .h(rem(10.0))
                    .child(virtual_list(10_000_usize, 2.0, |at| {
                        row()
                            .h_full()
                            .child(label(move || format!("Row {}", at.index() + 1)).flex_1())
                            .child(model_status(move || {
                                if at.index() % 3 == 0 {
                                    ModelState::Installed
                                } else {
                                    ModelState::Download { bytes: 0 }
                                }
                            }))
                    }))
            })),
    )
}

fn icons() -> View {
    section(
        "Icons",
        line().children(Icon::ALL.iter().map(|one| {
            view()
                .tooltip(tooltip(format!("{one:?}")))
                .child(icon(*one, 1.25))
        })),
    )
}
