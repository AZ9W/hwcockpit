// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The colours of this window, counted against the rule they are held to.
//!
//! `docs/04-design/design-system.md`, section 3: text at least 4.5:1,
//! graphical elements at least 3:1, against the card as well as the working
//! surface. This counts [`LIGHT`] and [`DARK`], which `look.rs` holds to
//! their values. It works out the worst pairing of every token against every
//! ground of its theme itself, so that a ground added later is counted too
//! - the change that broke the rule the first time.
//!
//! A tinted fill - a state's colour mixed over a ground and written on - is
//! no token: [`TINTED`] lists each with the mix this window paints it with
//! and the module it is painted in, and each entry is held against that
//! module's source first, so that a changed share fails here and asks for
//! the arithmetic again rather than passing on an old number.

use egui::Color32;

use super::{
    CONTRAST_BLACK, CONTRAST_WHITE, DARK, LIGHT, Palette, forced, luminance, mix_oklab, mix_srgb,
    oklab,
};

/// The rule, from `design-system.md`, section 3.
const FOR_TEXT: f32 = 4.5;
const FOR_MARKS: f32 = 3.0;

/// WCAG 2.2's contrast ratio of two opaque colours.
pub(crate) fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Both themes, each by the name its failures are told by.
fn themes() -> [(&'static str, Palette); 2] {
    [("light", LIGHT), ("dark", DARK)]
}

/// Every ground a token could be drawn on in a theme, by its token's name.
fn grounds(palette: &Palette) -> [(&'static str, Color32); 5] {
    [
        ("bg", palette.bg),
        ("bg_panel", palette.bg_panel),
        ("bg_sunken", palette.bg_sunken),
        ("bg_row", palette.bg_row),
        ("bg_row_hot", palette.bg_row_hot),
    ]
}

/// The ones that fall short of `floor` on the worst of `against`, named so
/// that a failure can be read.
fn under(which: &[(&str, Color32)], against: &[(&str, Color32)], floor: f32) -> Vec<String> {
    which
        .iter()
        .filter_map(|(name, colour)| {
            let (ground, ratio) = against
                .iter()
                .map(|(ground, on)| (*ground, contrast(*colour, *on)))
                .min_by(|a, b| a.1.total_cmp(&b.1))?;
            (ratio < floor).then(|| format!("{name} reaches {ratio:.2}:1 on {ground}"))
        })
        .collect()
}

/// The accent and the three states, by their tokens' names.
fn states(palette: &Palette) -> [(&'static str, Color32); 4] {
    [
        ("accent", palette.accent),
        ("good", palette.good),
        ("warn", palette.warn),
        ("bad", palette.bad),
    ]
}

/// The source of one of this crate's modules, without its whitespace, so
/// that a mix is found however it is broken over lines.
fn folded(module: &str) -> String {
    let here = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
    let source = std::fs::read_to_string(here.join(module)).unwrap_or_else(|_| panic!("{module}"));
    source.split_whitespace().collect()
}

#[test]
fn each_theme_differs_from_the_other() {
    // Both palettes are counted: one that stood for the other would pass
    // everything below twice over.
    assert_ne!(LIGHT.bg, DARK.bg);
    assert_ne!(LIGHT.ink, DARK.ink);
}

#[test]
fn every_level_of_text_is_written_at_4_5_to_1_or_better() {
    for (theme, palette) in themes() {
        let inks = [
            ("ink", palette.ink),
            ("ink_dim", palette.ink_dim),
            ("ink_faint", palette.ink_faint),
        ];
        assert_eq!(
            under(&inks, &grounds(&palette), FOR_TEXT),
            Vec::<String>::new(),
            "{theme}"
        );
    }
}

/// They are not only marks: a level word in the log, the header's light,
/// the shield button, a warning's word are all written in them
/// (WCAG 2.2, 1.4.3).
#[test]
fn the_accent_and_the_three_states_are_written_as_text_at_4_5_to_1_or_better() {
    for (theme, palette) in themes() {
        assert_eq!(
            under(&states(&palette), &grounds(&palette), FOR_TEXT),
            Vec::<String>::new(),
            "{theme}"
        );
    }
}

/// `line_strong` is the boundary of what is typed into or chosen from
/// (WCAG 2.2, 1.4.11), and a field may stand on any ground.
#[test]
fn the_edge_of_a_field_is_drawn_at_3_to_1_or_better() {
    for (theme, palette) in themes() {
        assert_eq!(
            under(
                &[("line_strong", palette.line_strong)],
                &grounds(&palette),
                FOR_MARKS
            ),
            Vec::<String>::new(),
            "{theme}"
        );
    }
}

#[test]
fn every_mark_of_its_own_is_drawn_at_3_to_1_or_better() {
    for (theme, palette) in themes() {
        assert_eq!(
            under(&states(&palette), &grounds(&palette), FOR_MARKS),
            Vec::<String>::new(),
            "{theme}"
        );
    }
}

/// How far apart two colours stand in Oklab, in hundredths - the unit
/// ADR-0282 states its floors in.
fn apart(a: Color32, b: Color32) -> f32 {
    let (a, b) = (oklab(a), oklab(b));
    100.0 * ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Every colour of a theme that already means something, which a key
/// must not be mistaken for (ADR-0282).
fn reserved(palette: &Palette) -> Vec<(&'static str, Color32)> {
    let mut all = vec![
        ("accent", palette.accent),
        ("good", palette.good),
        ("warn", palette.warn),
        ("bad", palette.bad),
    ];
    for (at, colour) in palette.series.into_iter().enumerate() {
        all.push((
            match at {
                0 => "series 1",
                1 => "series 2",
                2 => "series 3",
                _ => "series 4",
            },
            colour,
        ));
    }
    all
}

/// The floor a key keeps from every colour that means something, in
/// Oklab hundredths (ADR-0282).
const KEY_FROM_MEANING: f32 = 11.0;

/// And from each other - a key nobody can tell from the next key is no
/// key at all.
const KEY_FROM_KEY: f32 = 9.0;

/// The keys of the Wifi page are marks like any other and are drawn on
/// every ground: a line in the picture, a swatch in the table and in
/// the box under it.
#[test]
fn the_wifi_page_s_keys_are_readable_on_every_ground() {
    for (theme, palette) in themes() {
        let keys: Vec<(String, Color32)> = palette
            .keys
            .into_iter()
            .enumerate()
            .map(|(at, colour)| (format!("key {}", at + 1), colour))
            .collect();
        let keys: Vec<(&str, Color32)> = keys
            .iter()
            .map(|(name, colour)| (name.as_str(), *colour))
            .collect();
        assert_eq!(
            under(&keys, &grounds(&palette), FOR_MARKS),
            Vec::<String>::new(),
            "{theme}"
        );
    }
}

/// **A key means nothing** (ADR-0281), and that only holds while it
/// cannot be read as one of the colours that do. The floor is the one
/// ADR-0282 chose six keys in order to keep.
#[test]
fn no_key_can_be_mistaken_for_a_colour_that_means_something() {
    for (theme, palette) in themes() {
        for (at, key) in palette.keys.into_iter().enumerate() {
            for (name, meaning) in reserved(&palette) {
                let apart = apart(key, meaning);
                assert!(
                    apart >= KEY_FROM_MEANING,
                    "{theme}: key {} stands {apart:.1} from {name}, under {KEY_FROM_MEANING}",
                    at + 1
                );
            }
        }
    }
}

/// And the keys are told apart from one another, which is their whole
/// work.
#[test]
fn the_keys_are_told_apart_from_one_another() {
    for (theme, palette) in themes() {
        for (at, key) in palette.keys.into_iter().enumerate() {
            for (other, against) in palette.keys.into_iter().enumerate().skip(at + 1) {
                let apart = apart(key, against);
                assert!(
                    apart >= KEY_FROM_KEY,
                    "{theme}: keys {} and {} stand {apart:.1} apart, under {KEY_FROM_KEY}",
                    at + 1,
                    other + 1
                );
            }
        }
    }
}

/// A contrast theme keeps the forms and drops the keys: the system's
/// own ink, as everything else of that theme is (ADR-0281).
#[test]
fn a_contrast_theme_has_no_keys() {
    for (theme, system) in [
        ("high contrast white", CONTRAST_WHITE),
        ("high contrast black", CONTRAST_BLACK),
    ] {
        let palette = forced(system);
        let ink = palette.ink;
        assert!(
            palette.keys.into_iter().all(|key| key == ink),
            "{theme} still carries hues"
        );
    }
}

/// The card and not every ground: `bg_sunken` is the tooltip's box and a
/// swatch, and no line is drawn on it. The four are the same in both themes.
#[test]
fn the_chart_s_four_lines_are_readable_on_the_card_they_sit_on() {
    for (theme, palette) in themes() {
        let series: Vec<(&str, Color32)> = ["series 1", "series 2", "series 3", "series 4"]
            .into_iter()
            .zip(palette.series)
            .collect();
        assert_eq!(
            under(&series, &[("bg_panel", palette.bg_panel)], FOR_MARKS),
            Vec::<String>::new(),
            "{theme}"
        );
    }
}

/// A line in the colour of `bad` on a chart of temperatures reads as an
/// alarm that is not one. Twelve is the floor the fourth colour was
/// chosen against, in Oklab and scaled by a hundred.
#[test]
fn every_line_of_a_chart_stands_apart_from_the_colour_of_an_alarm() {
    for (theme, palette) in themes() {
        let alarm = oklab(palette.bad);
        for (index, line) in palette.series.iter().enumerate() {
            let line = oklab(*line);
            let distance = 100.0
                * ((line[0] - alarm[0]).powi(2)
                    + (line[1] - alarm[1]).powi(2)
                    + (line[2] - alarm[2]).powi(2))
                .sqrt();
            assert!(
                distance >= 12.0,
                "series {} against bad, {theme}: {distance}",
                index + 1
            );
        }
    }
}

/// A fill somebody writes on: what it is, the module that paints it and
/// what of the mix stands there, the fill itself, and the colours set as
/// text on it (4.5:1) and drawn on it as a mark (3:1).
struct Tinted {
    what: &'static str,
    module: &'static str,
    written: &'static [&'static str],
    fill: fn(&Palette) -> Color32,
    text: fn(&Palette) -> Vec<(&'static str, Color32)>,
    marks: fn(&Palette) -> Vec<(&'static str, Color32)>,
}

const TINTED: [Tinted; 13] = [
    Tinted {
        what: "the emergency band",
        module: "shell/alarm.rs",
        written: &["mix_srgb(palette.bad,0.22,palette.bg_panel"],
        fill: |p| mix_srgb(p.bad, 0.22, p.bg_panel),
        text: |p| vec![("ink", p.ink)],
        marks: |p| vec![("bad", p.bad)],
    },
    Tinted {
        // A tag beside the band's name since ADR-0136; nothing is drawn on
        // the fill but the word.
        what: "the emergency's tag on the overview",
        module: "pages/overview/state.rs",
        written: &["mix_srgb(palette.bad,0.22,palette.bg_panel"],
        fill: |p| mix_srgb(p.bad, 0.22, p.bg_panel),
        text: |p| vec![("ink", p.ink)],
        marks: |_| Vec::new(),
    },
    Tinted {
        what: "the header's light, bad",
        module: "shell/header.rs",
        written: &["mix_srgb(palette.bad,0.2,palette.bg_sunken"],
        fill: |p| mix_srgb(p.bad, 0.2, p.bg_sunken),
        text: |p| vec![("ink", p.ink)],
        marks: |p| vec![("bad", p.bad)],
    },
    Tinted {
        what: "the rule's tag, firing",
        module: "pages/processor/head.rs",
        written: &["mix_srgb(palette.bad,0.22,palette.bg_panel"],
        fill: |p| mix_srgb(p.bad, 0.22, p.bg_panel),
        text: |p| vec![("ink", p.ink)],
        marks: |_| Vec::new(),
    },
    Tinted {
        // The same tag where the rule holds and has nothing to move
        // (ADR-0139): the words in `ink`, the dot a mark in `warn`.
        what: "the processor at its throttling point",
        module: "pages/processor/head.rs",
        written: &["mix_srgb(palette.warn,0.22,palette.bg_panel"],
        fill: |p| mix_srgb(p.warn, 0.22, p.bg_panel),
        text: |p| vec![("ink", p.ink)],
        marks: |p| vec![("warn", p.warn)],
    },
    Tinted {
        what: "a receipt",
        module: "shell/toast_stack.rs",
        written: &[
            "ToastKind::Ok=>(palette.good,0.12,",
            "mix_oklab(tone,fill,palette.bg_panel)",
        ],
        fill: |p| mix_oklab(p.good, 0.12, p.bg_panel),
        text: |p| vec![("ink", p.ink), ("ink_dim", p.ink_dim)],
        marks: |p| vec![("good", p.good), ("ink_faint", p.ink_faint)],
    },
    Tinted {
        what: "a warning",
        module: "shell/toast_stack.rs",
        written: &[
            "ToastKind::Warn=>(palette.warn,0.12,",
            "mix_oklab(tone,fill,palette.bg_panel)",
        ],
        fill: |p| mix_oklab(p.warn, 0.12, p.bg_panel),
        text: |p| vec![("ink", p.ink), ("ink_dim", p.ink_dim)],
        marks: |p| vec![("warn", p.warn), ("ink_faint", p.ink_faint)],
    },
    Tinted {
        what: "a failure",
        module: "shell/toast_stack.rs",
        written: &[
            "ToastKind::Crit=>(palette.bad,0.14,",
            "mix_oklab(tone,fill,palette.bg_panel)",
        ],
        fill: |p| mix_oklab(p.bad, 0.14, p.bg_panel),
        text: |p| vec![("ink", p.ink), ("ink_dim", p.ink_dim)],
        marks: |p| vec![("bad", p.bad), ("ink_faint", p.ink_faint)],
    },
    Tinted {
        what: "the shield button",
        module: "pages/service/logging.rs",
        written: &[
            "mix_oklab(palette.warn,share,palette.bg_panel)",
            "}else{0.12};",
        ],
        fill: |p| mix_oklab(p.warn, 0.12, p.bg_panel),
        text: |p| vec![("warn", p.warn)],
        marks: |_| Vec::new(),
    },
    Tinted {
        what: "the shield button under the pointer",
        module: "pages/service/logging.rs",
        written: &[
            "mix_oklab(palette.warn,share,palette.bg_panel)",
            "response.hovered(){0.17",
        ],
        fill: |p| mix_oklab(p.warn, 0.17, p.bg_panel),
        text: |p| vec![("warn", p.warn)],
        marks: |_| Vec::new(),
    },
    Tinted {
        what: "the button that hands everything back, under the pointer",
        module: "pages/control/head.rs",
        written: &["mix_oklab(palette.warn,0.14,palette.bg_panel"],
        fill: |p| mix_oklab(p.warn, 0.14, p.bg_panel),
        text: |p| vec![("warn", p.warn)],
        marks: |_| Vec::new(),
    },
    Tinted {
        // The entry's name in `ink`, its reading in `ink_dim` - not the
        // `ink_faint` of every other entry's reading, which falls short
        // on this fill (below). The bar at the entry's edge is the accent.
        what: "the side bar's entry of the page on screen",
        module: "shell/sidebar.rs",
        written: &["mix_oklab(palette.accent,0.18,palette.bg_panel"],
        fill: |p| mix_oklab(p.accent, 0.18, p.bg_panel),
        text: |p| vec![("ink", p.ink), ("ink_dim", p.ink_dim)],
        marks: |p| vec![("accent", p.accent)],
    },
    Tinted {
        // The message and an untoned level in `ink`, the time, the target
        // and the fields in `ink_dim` - `ink_faint` falls short here as on
        // the side bar's entry -, a level of warning or failure in its tone.
        what: "the log's picked line",
        module: "components/log_lines.rs",
        written: &["mix_oklab(palette.accent,0.1,palette.bg_sunken"],
        fill: |p| mix_oklab(p.accent, 0.1, p.bg_sunken),
        text: |p| {
            vec![
                ("ink", p.ink),
                ("ink_dim", p.ink_dim),
                ("warn", p.warn),
                ("bad", p.bad),
            ]
        },
        marks: |p| vec![("accent", p.accent)],
    },
];

/// The number worked out below is only true of the fill it was worked out
/// from.
#[test]
fn every_tinted_fill_is_painted_as_it_is_listed_here() {
    for tinted in &TINTED {
        let source = folded(tinted.module);
        for written in tinted.written {
            assert!(
                source.contains(written),
                "{}: {written} in {}",
                tinted.what,
                tinted.module
            );
        }
    }
}

#[test]
fn every_tinted_fill_carries_its_text_at_4_5_to_1_and_its_marks_at_3_to_1() {
    for (theme, palette) in themes() {
        for tinted in &TINTED {
            let on = [("the tint", (tinted.fill)(&palette))];
            assert_eq!(
                under(&(tinted.text)(&palette), &on, FOR_TEXT),
                Vec::<String>::new(),
                "{}, {theme}",
                tinted.what
            );
            assert_eq!(
                under(&(tinted.marks)(&palette), &on, FOR_MARKS),
                Vec::<String>::new(),
                "{}, {theme}",
                tinted.what
            );
        }
    }
}

/// The reading beside the side bar's entry of the page on screen is set in
/// an ink that is counted on that fill - `ink_dim` - and every other
/// entry's in `ink_faint`.
#[test]
fn the_side_bar_s_reading_on_the_page_on_screen_is_set_in_an_ink_counted_on_its_fill() {
    let source = folded("shell/sidebar.rs");
    assert!(
        source.contains("palette.link(ifcurrent{palette.ink_dim}else{palette.ink_faint})"),
        "the badge's ink in shell/sidebar.rs"
    );
}

/// Why the rule above exists at all: the faint ink is under 4.5:1 on this
/// fill in both themes. Should a palette change lift it over the floor,
/// this fails and the extra rule can go.
#[test]
fn the_side_bar_s_reading_would_not_pass_in_the_ink_of_the_other_entries() {
    for (theme, palette) in themes() {
        let fill = mix_oklab(palette.accent, 0.18, palette.bg_panel);
        assert!(contrast(palette.ink_faint, fill) < FOR_TEXT, "{theme}");
    }
}

/// The emergency's tag on the overview (ADR-0136) is filled with the tint
/// counted above - `Canvas` in a contrast theme (`Palette::tint`) -,
/// written in an ink counted on it, and edged in `bad`.
#[test]
fn the_emergency_s_tag_is_filled_with_the_tint_counted_above_and_written_in_an_ink_counted_on_it() {
    let source = folded("pages/overview/state.rs");
    assert!(
        source.contains(
            "Tag::new(painter,words.emergency(),palette.ink,palette.bad).filled(palette.tint(mix_srgb(palette.bad,0.22,palette.bg_panel"
        ),
        "the emergency's tag in pages/overview/state.rs"
    );
}

/// Why the word is in the ink of the text and only the edge and the fill
/// are in the colour of alarm: 4.03:1 on the day.
#[test]
fn the_emergency_s_tag_would_not_carry_its_word_in_the_colour_of_alarm_in_the_dark_theme() {
    let fill = mix_srgb(DARK.bad, 0.22, DARK.bg_panel);
    assert!(contrast(DARK.bad, fill) < FOR_TEXT);
}

/// The window's own close button under the pointer (ADR-0127) is filled
/// with the colour of an alarm and drawn in the panel's.
#[test]
fn the_close_button_is_filled_with_the_colour_of_an_alarm_and_drawn_in_the_panel_s() {
    assert!(
        folded("shell/header.rs")
            .contains("ifclose&&response.hovered(){(palette.bad,palette.bg_panel)"),
        "the close button in shell/header.rs"
    );
}

/// A glyph is a mark and would need 3:1. It is held to the 4.5 of text all
/// the same: it is the one press that takes the window away.
#[test]
fn the_close_button_carries_its_cross_at_the_4_5_to_1_of_text() {
    for (theme, palette) in themes() {
        assert!(
            contrast(palette.bg_panel, palette.bad) >= FOR_TEXT,
            "{theme}"
        );
    }
}

/// Why the cross is not simply white, as Windows draws its own: on the
/// dark theme's lighter red white reaches 3.27:1.
#[test]
fn the_close_button_would_not_carry_a_white_cross_in_the_dark_theme() {
    assert!(contrast(Color32::WHITE, DARK.bad) < FOR_TEXT);
}

/// The hour of a reading, drawn small, is three courses in the reading's
/// own colour, each a share of it over the panel: the fill, the band over
/// the spread, and the line - the band the faintest, the line the
/// strongest, none of them nothing (`charts/hour_chart.rs`).
#[test]
fn the_picture_of_a_small_hour_is_painted_as_this_reckoning_takes_it_to_be() {
    assert!(folded("charts/hour_chart.rs").contains("Look{base:0.22,band:0.12,"));
    let shares = hour_shares();
    assert!(shares.band > 0.0);
    assert!(shares.base > shares.band);
    assert!(shares.line > shares.base);
    assert!(shares.line <= 1.0);
}

/// The shares the hour chart paints at.
fn hour_shares() -> crate::charts::sparkline::Look {
    crate::charts::sparkline::Look {
        base: 0.22,
        band: 0.12,
        ..crate::charts::sparkline::Look::plain(Color32::BLACK, true)
    }
}

/// The small words of a field and of its chart, each with the ink its
/// module sets it in and the ground it stands on: written at 4.5:1 or
/// better there.
#[test]
fn the_small_words_of_a_field_and_its_chart_are_written_at_4_5_to_1_or_better() {
    type Ink = fn(&Palette) -> (&'static str, Color32);
    let small: [(&str, &str, Ink); 7] = [
        ("the name of a field", "components/processor_key.rs", |p| {
            ("ink_faint", p.ink_faint)
        }),
        ("the unit of a field", "components/processor_key.rs", |p| {
            ("ink_faint", p.ink_faint)
        }),
        (
            "the tag of a stale reading",
            "components/value_mark.rs",
            |p| ("warn", p.warn),
        ),
        (
            "the figures of a chart's axis",
            "charts/hour_chart.rs",
            |p| ("ink_faint", p.ink_faint),
        ),
        ("the time under a chart", "charts/hour_chart.rs", |p| {
            ("ink_faint", p.ink_faint)
        }),
        (
            "the unit beside a held output's band",
            "charts/output.rs",
            |p| ("ink_dim", p.ink_dim),
        ),
        (
            "the time under a held output's bands",
            "charts/output.rs",
            |p| ("ink_faint", p.ink_faint),
        ),
    ];
    for (what, module, ink) in small {
        let (token, _) = ink(&LIGHT);
        let field = format!("palette.{token}");
        assert!(
            folded(module).contains(&field),
            "{what}: {field} in {module}"
        );
        for (theme, palette) in themes() {
            assert_eq!(
                under(
                    &[ink(&palette)],
                    &[("bg_panel", palette.bg_panel)],
                    FOR_TEXT
                ),
                Vec::<String>::new(),
                "{what}, {theme}"
            );
        }
    }
}

/// A token of a palette, by the function that takes it out.
type Token = fn(&Palette) -> Color32;

/// A field's placeholder, each module with the ground its field stands on:
/// the search field on the panel, the curve editor's text field and the
/// outputs' number field on the sunken ground.
const PLACEHOLDERS: [(&str, &str, Token); 3] = [
    ("the search field", "components/search_field.rs", |p| {
        p.bg_panel
    }),
    ("a text field", "components/text_field.rs", |p| p.bg_sunken),
    ("the hold time's field", "pages/control/behaviour.rs", |p| {
        p.bg_sunken
    }),
];

/// A placeholder is the faint ink - `GrayText` in a contrast theme - and
/// no colour of its own beside the tokens, so that it is counted here: at
/// 4.5:1 or better on the ground its field stands on, in both themes.
#[test]
fn a_field_s_placeholder_is_written_in_the_faint_ink_at_4_5_to_1_or_better() {
    for (what, module, ground) in PLACEHOLDERS {
        let source = folded(module);
        assert!(
            source.contains("palette.secondary(palette.ink_faint)"),
            "{what}: the faint ink in {module}"
        );
        assert!(
            !source.contains("PLACEHOLDER:egui::Color32"),
            "{what}: a colour of its own in {module}"
        );
        for (theme, palette) in themes() {
            assert_eq!(
                under(
                    &[("ink_faint", palette.ink_faint)],
                    &[("the field", ground(&palette))],
                    FOR_TEXT
                ),
                Vec::<String>::new(),
                "{what}, {theme}"
            );
        }
    }
}

/// Every palette a core's number is written in: both themes and both
/// contrast themes the tests take.
fn every_palette() -> [(&'static str, Palette); 4] {
    [
        ("light", LIGHT),
        ("dark", DARK),
        ("high contrast white", forced(CONTRAST_WHITE)),
        ("high contrast black", forced(CONTRAST_BLACK)),
    ]
}

/// Every colour a core's bar is filled with: on the overview the first
/// step, the warmest core's accent and a hot core's amber - `Highlight` in
/// a contrast theme (`lanes` in `pages/overview/processor.rs`) -, on the
/// processor's page each group's step or the second ink
/// (`Ink::colour` in `processor.rs`).
fn bars(palette: &Palette) -> Vec<(&'static str, Color32)> {
    vec![
        ("series 1", palette.series[0]),
        ("series 2", palette.series[1]),
        ("series 3", palette.series[2]),
        ("series 4", palette.series[3]),
        ("ink_dim", palette.ink_dim),
        ("the warmest core", palette.mark(palette.accent)),
        ("a hot core", palette.mark(palette.warn)),
    ]
}

/// A core's number stands on its bar where the bar is tall enough and on
/// the sunken field above it where not, and each part is written in the
/// ink of what it stands on (`lane_number` in
/// `pages/overview/processor.rs`, which both bands paint their numbers
/// with): `Palette::ink_on` the bar's colour, the page's ink on the field.
#[test]
fn a_text_on_a_fill_of_colour_is_written_at_4_5_to_1_or_better() {
    let source = folded("pages/overview/processor.rs");
    assert!(
        source.contains("with_override_text_color(palette.ink_on(colour))"),
        "the number on its bar in pages/overview/processor.rs"
    );
    for module in ["pages/overview/processor.rs", "pages/processor/band.rs"] {
        assert!(
            folded(module).contains("lane_number("),
            "the cores' numbers in {module}"
        );
    }
    for (theme, palette) in every_palette() {
        for (bar, fill) in bars(&palette) {
            let ratio = contrast(palette.ink_on(fill), fill);
            assert!(ratio >= FOR_TEXT, "on {bar}, {theme}: {ratio:.2}:1");
        }
        let ratio = contrast(palette.ink, palette.bg_sunken);
        assert!(ratio >= FOR_TEXT, "on the field, {theme}: {ratio:.2}:1");
    }
}

/// Why the number on its bar is not simply in the page's ink: on a hot
/// core's amber that reaches 1.75:1 in the dark theme and 3.04:1 in the
/// light, and in a contrast theme it is the bar's own colour.
#[test]
fn a_core_s_number_would_not_pass_in_the_page_s_ink_on_its_bar() {
    for (theme, palette) in every_palette() {
        let hot = palette.mark(palette.warn);
        let first = palette.series[0];
        assert!(
            contrast(palette.ink, hot) < FOR_TEXT || contrast(palette.ink, first) < FOR_TEXT,
            "{theme}"
        );
    }
}

/// The label of the chart's mark is in the page's ink, on the sunken field
/// it brings with it, because it lies over the drawing.
#[test]
fn the_label_of_the_mark_is_written_in_the_page_s_ink_on_the_ground_it_brings() {
    let source = folded("charts/hour_chart.rs");
    assert!(source.contains("rect_filled(label,CornerRadius::same(6),palette.bg_sunken)"));
    for (theme, palette) in themes() {
        assert!(
            contrast(palette.ink, palette.bg_sunken) >= FOR_TEXT,
            "{theme}"
        );
    }
}

/// The line is what is read off a chart, so it is held as a mark is,
/// against the panel, in every colour an hour is drawn in: the four steps
/// of the palette and the `ink_dim` of the processor's power.
#[test]
fn the_line_of_a_chart_is_drawn_at_3_to_1_against_the_panel_in_every_colour_of_an_hour() {
    let line = hour_shares().line;
    for (theme, palette) in themes() {
        let mut tones: Vec<(&str, Color32)> = ["series 1", "series 2", "series 3", "series 4"]
            .into_iter()
            .zip(palette.series)
            .collect();
        tones.push(("ink_dim", palette.ink_dim));
        let lines: Vec<(&str, Color32)> = tones
            .into_iter()
            .map(|(name, tone)| (name, mix_srgb(tone, line, palette.bg_panel)))
            .collect();
        assert_eq!(
            under(&lines, &[("bg_panel", palette.bg_panel)], FOR_MARKS),
            Vec::<String>::new(),
            "{theme}"
        );
    }
}

/// Two pairs from the specification, so that a fault in the arithmetic
/// fails here rather than passing everything else.
#[test]
fn the_contrast_is_counted_the_way_wcag_counts_it() {
    assert!((contrast(Color32::WHITE, Color32::BLACK) - 21.0).abs() < 1e-4);
    let grey = Color32::from_rgb(0x77, 0x77, 0x77);
    assert!((contrast(grey, Color32::WHITE) - 4.48).abs() < 0.005);
}

/// A hairline carries no reading and WCAG asks nothing of it; what was
/// asked for on 2026-10-16 is one that can be seen in the dark theme: 1.5:1
/// on the grounds a chart stands on, and fainter than the faintest ink.
#[test]
fn the_dark_theme_s_hairlines_are_drawn_at_1_5_to_1_or_better() {
    for (name, rule) in [("rule", DARK.rule), ("rule_soft", DARK.rule_soft)] {
        for (ground, on) in [("bg_panel", DARK.bg_panel), ("bg_row", DARK.bg_row)] {
            let ratio = contrast(rule, on);
            assert!(ratio >= 1.5, "{name} on {ground}: {ratio}");
            assert!(
                ratio < contrast(DARK.ink_faint, on),
                "{name} on {ground}: {ratio}"
            );
        }
    }
}

#[test]
fn the_light_theme_s_hairlines_are_left_as_they_were() {
    assert_eq!(LIGHT.rule, LIGHT.line);
    assert_eq!(LIGHT.rule_soft, LIGHT.line_soft);
}
