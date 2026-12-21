//! MMO (Music Minus One) tab controls: separation tier, backing gain, output format,
//! and output directory selection. Never saves Main Vocal or MIDI.

use super::*;

impl JobView {
    pub(super) fn render_mmo_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let busy = self.is_busy();
        let o = &self.options;
        let muted = crate::theme::secondary_text(cx);
        let tier = o.tier;
        let tier_hint = match tier {
            Tier::Fast => t!("job.tier.fast_hint"),
            Tier::Balanced => t!("job.tier.balanced_hint"),
            Tier::Quality => t!("job.tier.quality_hint"),
        };
        let gain_text: SharedString = if o.mmo_backing_gain_db.abs() < 0.05 {
            "0 dB".into()
        } else {
            format!("{:+.1} dB", o.mmo_backing_gain_db).into()
        };

        v_flex()
            .gap_4()
            .when(self.source_kind != SourceKind::Song, |el| {
                el.child(
                    v_flex()
                        .gap_2()
                        .child(section_title(t!("job.mmo.tier_title")))
                        .child(
                            ButtonGroup::new("mmo-tier")
                                .small()
                                .w_full()
                                .disabled(busy)
                                .children(Tier::ALL.into_iter().map(|t| {
                                    let (id, label) = match t {
                                        Tier::Fast => ("mmo-tier-fast", t!("job.tier.fast")),
                                        Tier::Balanced => {
                                            ("mmo-tier-balanced", t!("job.tier.balanced"))
                                        }
                                        Tier::Quality => {
                                            ("mmo-tier-quality", t!("job.tier.quality"))
                                        }
                                    };
                                    segment(id, label, t == tier)
                                }))
                                .on_click(cx.listener(|this, picked: &Vec<usize>, _, cx| {
                                    if let Some(tier) =
                                        picked.first().and_then(|ix| Tier::ALL.get(*ix))
                                    {
                                        let tier = *tier;
                                        this.update_options(cx, |o| {
                                            o.method = SepMethod::Auto;
                                            o.tier = tier;
                                        });
                                    }
                                })),
                        )
                        .child(Label::new(tier_hint).text_xs().text_color(muted)),
                )
            })
            .child(
                v_flex()
                    .gap_3()
                    .p_3()
                    .rounded(theme.radius)
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.group_box)
                    .child(section_title(t!("job.mmo.rules_title")))
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(
                                Label::new(t!("job.mmo.keep_label"))
                                    .text_xs()
                                    .text_color(muted),
                            )
                            .child(
                                Label::new(t!("job.mmo.keep_value"))
                                    .text_xs()
                                    .font_semibold(),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(
                                Label::new(t!("job.mmo.discard_label"))
                                    .text_xs()
                                    .text_color(muted),
                            )
                            .child(
                                Label::new(t!("job.mmo.discard_value"))
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(theme.danger),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_1p5()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        Label::new(t!("job.mmo.gain_label")).text_xs().flex_none(),
                                    )
                                    .child(
                                        div().flex_1().min_w_0().child(
                                            Slider::new(&self.mmo_gain)
                                                .disabled(busy)
                                                .accessibility_label(
                                                    t!("job.mmo.gain_label").into_owned(),
                                                ),
                                        ),
                                    )
                                    .child(
                                        div().w(rems(3.75)).flex_none().child(
                                            Label::new(gain_text)
                                                .text_xs()
                                                .font_family(theme.mono_font_family.clone())
                                                .text_color(theme.muted_foreground),
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .p_2()
                                    .rounded(theme.radius)
                                    .bg(theme.background)
                                    .child(
                                        Label::new(t!("job.mmo.gain_hint"))
                                            .text_xs()
                                            .text_color(muted),
                                    ),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                Label::new(t!("job.mmo.format_label"))
                                    .text_xs()
                                    .text_color(muted),
                            )
                            .child(
                                ButtonGroup::new("mmo-format")
                                    .small()
                                    .w_full()
                                    .disabled(busy)
                                    .children(MmoFormat::ALL.into_iter().map(|fmt| {
                                        let (id, label) = match fmt {
                                            MmoFormat::Wav => {
                                                ("mmo-fmt-wav", t!("job.mmo.fmt_wav"))
                                            }
                                            MmoFormat::Flac => {
                                                ("mmo-fmt-flac", t!("job.mmo.fmt_flac"))
                                            }
                                            MmoFormat::Mp3 => {
                                                ("mmo-fmt-mp3", t!("job.mmo.fmt_mp3"))
                                            }
                                        };
                                        segment(id, label, fmt == o.mmo_format)
                                    }))
                                    .on_click(cx.listener(|this, picked: &Vec<usize>, _, cx| {
                                        if let Some(fmt) =
                                            picked.first().and_then(|ix| MmoFormat::ALL.get(*ix))
                                        {
                                            let fmt = *fmt;
                                            this.update_options(cx, |o| o.mmo_format = fmt);
                                        }
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }
}
