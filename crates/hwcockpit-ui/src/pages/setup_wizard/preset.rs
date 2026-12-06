// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Step 3 of the setup, how the machine should sound.
//!
//! Three presets as three cards, each saying what it does in numbers read
//! off its own curve (`presets.rs`) - of the first role in use, so the
//! numbers are ones a fan here will follow; a sentence under the cards says
//! whose curve they show where there are more roles. The temperatures the
//! curves follow are asked only while a curve follows them (ADR-0018), the
//! pump's release only where a pump is driven (ADR-0019). "Übernehmen und
//! weiter" is where the setup first writes anything (`setup.save`); a
//! refusal stands in a banner in the warning's own words (ADR-0146).
//!
//! **Not built yet:** the arrow keys moving between the cards as between
//! radio buttons, and the place a finding is about in words; a finding of a
//! refused document is said alone.

use egui::{CursorIcon, Id, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use hwcockpit_config::FanRole;

use super::{
    Did, Edge, Look, Part, STAGE_GAP, banner, banner_room, bar, bar_height, line, paint, paragraph,
    say, sentences, stage_head,
};
use crate::bridge::{Failure, FailureCode};
use crate::components::select::{self, Select};
use crate::components::tag::Tag;
use crate::components::tick;
use crate::curves::editor::issues_of;
use crate::look::{self, Palette, SPACE, mix_oklab, size};
use crate::pages::overview::figures::short;
use crate::presets::{
    FALLBACK_ROLE, Preset, RECOMMENDED, preset_fall_s, role_hysteresis, role_points, role_word,
};
use crate::setup::{Machine, Setup};
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::text::{Face, Text};
use crate::shell::{radius, snapped};
use crate::words::Words;
use crate::words::issues::{issue_line, warnings_said};
use crate::words::locale::Locale;

/// The preview, in user units (`PREVIEW_*`, `COLDEST`, `HOTTEST`).
const PREVIEW_W: f32 = 220.0;
const PREVIEW_H: f32 = 56.0;
const PREVIEW_PAD: f32 = 4.0;
const COLDEST: f32 = 20.0;
const HOTTEST: f32 = 90.0;

/// A card's padding (14 px) and the gap between its parts.
const CARD_PAD: f32 = SPACE[6];
const CARD_GAP: f32 = SPACE[3];

/// The least width of a card; the cards share what is left.
const CARD_LEAST: f32 = 220.0;

/// The facts of a preset, read off the points of the role shown, and its
/// fall (`facts`).
pub(super) fn facts(shown: FanRole, preset: Preset, words: &dyn Words) -> [String; 4] {
    let points = role_points(shown, preset);
    let low = points
        .get(1)
        .or_else(|| points.first())
        .copied()
        .unwrap_or([0.0, 0.0]);
    let full = points.last().copied().unwrap_or([0.0, 0.0])[0];
    words.preset_facts(
        [f64::from(low[0]), f64::from(low[1])],
        f64::from(full),
        f64::from(role_hysteresis(shown, preset)),
        preset_fall_s(preset).map(f64::from),
    )
}

/// Why the setup's store did not go through, as the banner says it, and
/// the findings listed under it for a document refused outright
/// (`refusal`).
pub(super) fn refusal(
    failure: &Failure,
    locale: &Locale,
    words: &dyn Words,
) -> (String, Vec<String>) {
    let issues = issues_of(failure);
    let said = words.store_refusal(&failure.said(), &warnings_said(&issues, locale));
    let listed = if failure.code == FailureCode::ValidationFailed {
        issues
            .iter()
            .map(|issue| issue_line(issue, None, locale))
            .collect()
    } else {
        Vec::new()
    };
    (said, listed)
}

/// How many cards stand in a row at `width` (`repeat(auto-fit, …)`).
fn columns(width: f32) -> usize {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a few tracks"
    )]
    let tracks = ((width + look::GAP) / (CARD_LEAST + look::GAP))
        .floor()
        .max(1.0) as usize;
    tracks.min(Preset::ALL.len())
}

/// How tall a card's content stands at `inner` width.
fn card_content(
    painter: &egui::Painter,
    preset: Preset,
    shown: FanRole,
    inner: f32,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let dot =
        Text::new(painter, "·", Face::Body, size::TEXT, 0.0, palette.ink_faint).width() + SPACE[2];
    let facts: f32 = facts(shown, preset, words)
        .iter()
        .map(|fact| {
            paragraph(
                painter,
                fact,
                Face::Body,
                size::TEXT,
                palette.ink_dim,
                inner - dot,
            )
            .1
        })
        .sum::<f32>()
        + 3.0 * 3.0;
    let character = paragraph(
        painter,
        words.preset_character(preset.id()),
        Face::Body,
        size::TEXT,
        palette.ink_dim,
        inner,
    )
    .1;
    line(size::HEAD) + CARD_GAP + PREVIEW_H + CARD_GAP + facts + CARD_GAP + character
}

/// Draws one card in `rect`; says whether it was chosen by a press.
#[expect(
    clippy::too_many_arguments,
    reason = "the card, its state and the frame's"
)]
#[expect(clippy::too_many_lines, reason = "the card's parts in their order")]
fn card(
    ui: &Ui,
    rect: Rect,
    preset: Preset,
    shown: FanRole,
    chosen: bool,
    enabled: bool,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> bool {
    let painter = ui.painter().clone();
    let id = Id::NULL.with(("setup preset", preset.id()));
    let response = ui.interact(
        rect,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let response = if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };
    // One of the presets, a radio named by what its card says.
    Told::of_content(egui::Role::RadioButton)
        .checked(chosen)
        .disabled(!enabled)
        .on(ui, &response);

    if enabled {
        state
            .focus
            .stop(ui, &response, Ring::around(rect, look::RADIUS));
    }
    // The tint a background, `Canvas` in a contrast theme
    // (`Palette::tint`).
    let ground = if chosen {
        palette.tint(
            mix_oklab(palette.accent, 0.12, palette.bg_panel),
            palette.bg_panel,
        )
    } else if response.hovered() {
        palette.bg_row_hot
    } else {
        palette.bg_panel
    };
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(look::RADIUS), ground);
    painter.rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(1.0, if chosen { palette.accent } else { palette.line }),
        StrokeKind::Inside,
    );
    let left = rect.min.x + 1.0 + CARD_PAD;
    let inner = rect.width() - 2.0 - 2.0 * CARD_PAD;
    let mut y = rect.min.y + 1.0 + CARD_PAD;
    // The radio, the name, and the recommendation at the far end.
    let row = line(size::HEAD);
    crate::components::radio::paint(
        ui,
        Rect::from_min_size(pos2(left, y + (row - 13.0) / 2.0), vec2(13.0, 13.0)),
        chosen,
        palette,
        state.dark(),
    );
    Text::new(
        &painter,
        words.preset_name(preset.id()),
        Face::Semibold,
        size::HEAD,
        0.0,
        palette.ink,
    )
    .paint_in_line(&painter, pos2(left + 13.0 + SPACE[3], y), row);
    if preset == RECOMMENDED {
        let tag = Tag::new(
            &painter,
            words.recommended_tag(),
            palette.good,
            // A border, `CanvasText` in a contrast theme.
            if palette.forced.is_some() {
                palette.line
            } else {
                mix_oklab(palette.good, 0.45, ground)
            },
        );
        let at = pos2(left + inner - tag.width(), y + (row - tag.height()) / 2.0);
        tag.paint(&painter, at);
    }
    y += row + CARD_GAP;
    // The preview: the same stretch of temperature for all three.
    let sx = inner / PREVIEW_W;
    let x_of = |celsius: f32| {
        let share = (celsius.clamp(COLDEST, HOTTEST) - COLDEST) / (HOTTEST - COLDEST);
        left + (PREVIEW_PAD + share * (PREVIEW_W - 2.0 * PREVIEW_PAD)) * sx
    };
    let y_of = |percent: f32| {
        y + PREVIEW_H - PREVIEW_PAD - percent / 100.0 * (PREVIEW_H - 2.0 * PREVIEW_PAD)
    };
    for percent in [0.0, 50.0, 100.0] {
        painter.line_segment(
            [
                pos2(left + PREVIEW_PAD * sx, y_of(percent)),
                pos2(left + (PREVIEW_W - PREVIEW_PAD) * sx, y_of(percent)),
            ],
            Stroke::new(1.0, palette.line_soft),
        );
    }
    let points = role_points(shown, preset);
    if let (Some(first), Some(last)) = (points.first(), points.last()) {
        let mut held = vec![pos2(x_of(COLDEST), y_of(first[1]))];
        held.extend(
            points
                .iter()
                .map(|[celsius, percent]| pos2(x_of(*celsius), y_of(*percent))),
        );
        held.push(pos2(x_of(HOTTEST), y_of(last[1])));
        painter.add(Shape::line(held, Stroke::new(1.8, palette.series[0])));
    }
    y += PREVIEW_H + CARD_GAP;
    let dot = Text::new(
        &painter,
        "·",
        Face::Body,
        size::TEXT,
        0.0,
        palette.ink_faint,
    );
    let dot_room = dot.width() + SPACE[2];
    for (index, fact) in facts(shown, preset, words).iter().enumerate() {
        if index > 0 {
            y += 3.0;
        }
        dot.paint_in_line(&painter, pos2(left, y), line(size::TEXT));
        y += say(
            &painter,
            fact,
            Face::Body,
            size::TEXT,
            palette.ink_dim,
            left + dot_room,
            y,
            inner - dot_room,
        );
    }
    y += CARD_GAP;
    say(
        &painter,
        words.preset_character(preset.id()),
        Face::Body,
        size::TEXT,
        palette.ink_dim,
        left,
        y,
        inner,
    );
    enabled && activated(ui, &response, false)
}

/// Draws step 3 from `top`; says how tall it stood with its bar, and what
/// was pressed.
#[expect(
    clippy::too_many_arguments,
    reason = "the step's place, what it reads and the frame's state"
)]
#[expect(clippy::too_many_lines, reason = "the step's parts in their order")]
pub(super) fn show(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    machine: &Machine<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Vec<Did>) {
    let painter = ui.painter().clone();
    let locale = *state.speech.locale();
    let ports = state
        .setup
        .ports(machine, &state.calibrations, &state.identifications);
    let roles = state.setup.roles_in_use(&ports, machine);
    let shown = roles.first().copied().unwrap_or(FALLBACK_ROLE);
    let others: Vec<&str> = roles
        .iter()
        .filter(|role| **role != shown)
        .map(|role| role_word(*role))
        .collect();
    let saving = state.setup.saving;
    let mut did = Vec::new();

    let mut y = top;
    y += stage_head(
        ui,
        left,
        y,
        width,
        words.preset_title(),
        &[words.preset_lede()],
        palette,
    );
    y += STAGE_GAP;

    // The cards, as tall as the tallest of their row.
    let count = columns(width);
    #[expect(clippy::cast_precision_loss, reason = "three cards")]
    let card_width = (width - look::GAP * (count - 1) as f32) / count as f32;
    for row in Preset::ALL.chunks(count) {
        let inner = card_width - 2.0 - 2.0 * CARD_PAD;
        let tall = row
            .iter()
            .map(|preset| card_content(&painter, *preset, shown, inner, palette, words))
            .fold(0.0, f32::max)
            + 2.0
            + 2.0 * CARD_PAD;
        for (index, preset) in row.iter().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "three cards")]
            let x = left + (card_width + look::GAP) * index as f32;
            let rect = Rect::from_min_size(pos2(x, y), vec2(card_width, tall));
            if card(
                ui,
                rect,
                *preset,
                shown,
                state.setup.preset == *preset,
                !saving,
                palette,
                words,
                state,
            ) {
                did.push(Did::Preset(*preset));
            }
        }
        y += tall + look::GAP;
    }
    y -= look::GAP;

    if !others.is_empty() {
        y += STAGE_GAP;
        y += say(
            &painter,
            &words.preset_cards_show(role_word(shown), &others),
            Face::Body,
            size::NOTE,
            palette.ink_faint,
            left,
            y,
            width,
        );
    }

    y += STAGE_GAP;
    let temperatures = machine.temperatures();
    if temperatures.is_empty() {
        y += sentences(
            ui,
            left,
            y,
            width,
            &[(words.no_temperature(), false)],
            Edge::Warn,
            true,
            palette,
        );
    } else {
        let names: Vec<String> = temperatures
            .iter()
            .map(|sensor| format!("{} · {}", sensor.name, short(&sensor.id)))
            .collect();
        let needs_leading = roles
            .iter()
            .any(|role| matches!(role, FanRole::Cpu | FanRole::Radiator | FanRole::Pump));
        let needs_case = roles.contains(&FanRole::Case);
        let has_pumps = Setup::has_pumps(&ports);
        let role_words: Vec<&str> = roles.iter().map(|role| role_word(*role)).collect();
        let leading_label = if needs_case {
            words.preset_follows_beside_case(&role_words)
        } else {
            words.preset_follows().to_owned()
        };
        let label =
            |text: &str| Text::new(&painter, text, Face::Body, size::BODY, 0.0, palette.ink_dim);
        let mut labels: Vec<Text> = Vec::new();
        if needs_leading {
            labels.push(label(&leading_label));
        }
        if needs_case {
            labels.push(label(words.case_follows()));
        }
        let label_width = labels.iter().map(Text::width).fold(0.0, f32::max);
        let second = left + label_width + SPACE[4];
        let list_width = (width - label_width - 2.0 * SPACE[4]).clamp(0.0, 520.0);
        let hint_width = width - label_width - SPACE[4];
        let select_height = select::SETTINGS_HEIGHT;
        let look_of = select::Look {
            font: size::BODY,
            behind: Some(palette.bg),
        };
        let mut rows: Vec<(Option<Text>, &str, String, bool)> = Vec::new();
        if needs_leading {
            rows.push((
                Some(label(&leading_label)),
                words.preset_follows_why(),
                state.setup.sensor(machine),
                false,
            ));
        }
        if needs_case {
            rows.push((
                Some(label(words.case_follows())),
                words.case_follows_why(),
                state.setup.case_sensor(machine),
                true,
            ));
        }
        let count_rows = rows.len();
        for (index, (text, why, chosen, case)) in rows.into_iter().enumerate() {
            if let Some(text) = text {
                text.paint_in_line(
                    &painter,
                    pos2(left, y + (select_height - line(size::BODY)) / 2.0),
                    line(size::BODY),
                );
            }
            let chosen_at = temperatures
                .iter()
                .position(|sensor| sensor.id == chosen)
                .unwrap_or(0);
            let picked = select::show_kept_as(
                ui,
                Id::NULL.with(("setup follows", case)),
                Rect::from_min_size(pos2(second, y), vec2(list_width, select_height)),
                &Select {
                    names: &names,
                    chosen: chosen_at,
                    enabled: !saving,
                    groups: &[],
                },
                palette,
                &mut state.focus,
                look_of,
            );
            if let Some(picked) = picked.and_then(|at| temperatures.get(at)) {
                did.push(if case {
                    Did::CaseSensor(picked.id.clone())
                } else {
                    Did::Sensor(picked.id.clone())
                });
            }
            y += select_height + SPACE[1];
            y += say(
                &painter,
                why,
                Face::Body,
                size::NOTE,
                palette.ink_faint,
                second,
                y,
                hint_width,
            );
            let last = index + 1 == count_rows && !has_pumps;
            if !last {
                y += SPACE[3] + SPACE[1];
            }
        }
        if has_pumps {
            let mut on = state.setup.pump_curve(&ports, machine);
            if tick::check(
                ui,
                Id::NULL.with("setup pump curve"),
                pos2(second, y),
                words.pump_curve(),
                &mut on,
                !saving,
                palette,
                state,
            ) {
                did.push(Did::PumpCurve(on));
            }
            y += line(size::BODY) + SPACE[1];
            y += say(
                &painter,
                words.pump_curve_why(),
                Face::Body,
                size::NOTE,
                palette.ink_faint,
                second,
                y,
                hint_width,
            );
        }
    }

    y += STAGE_GAP;
    y += sentences(
        ui,
        left,
        y,
        width,
        &[
            (words.preset_floor(), false),
            (words.preset_profiles(), false),
            (words.preset_fall_shared(), false),
        ],
        Edge::Plain,
        false,
        palette,
    );

    if let Some(failure) = state.setup.save_failure.clone() {
        y += STAGE_GAP;
        let (said, listed) = refusal(&failure, &locale, words);
        let room = banner_room(width, true);
        let (lines, high) = paragraph(&painter, &said, Face::Body, size::BODY, palette.ink, room);
        let listed_lines: Vec<(Vec<Text>, f32)> = listed
            .iter()
            .map(|issue| {
                paragraph(
                    &painter,
                    issue,
                    Face::Body,
                    size::NOTE,
                    palette.ink_dim,
                    room,
                )
            })
            .collect();
        let list: f32 = listed_lines.iter().map(|(_, high)| high).sum::<f32>()
            + if listed_lines.is_empty() {
                0.0
            } else {
                SPACE[1]
            };
        let (at, height) = banner(ui, left, y, width, high + list, Edge::Bad, true, palette);
        let mut text_y = at.y + paint(&painter, &lines, at, size::BODY);
        if !listed_lines.is_empty() {
            text_y += SPACE[1];
        }
        for (issue, _) in &listed_lines {
            text_y += paint(&painter, issue, pos2(at.x, text_y), size::NOTE);
        }
        y += height;
    }

    let natural = y + look::GAP;
    let sensor = state.setup.sensor(machine);
    let bar_parts = [
        Part::Button {
            id: "without",
            word: words.without_preset(),
            look: Look::Ghost,
            enabled: !saving,
            did: Did::WithoutPreset,
        },
        Part::Hint(words.without_preset_why().to_owned()),
        Part::Button {
            id: "back",
            word: words.back(),
            look: Look::Plain,
            enabled: !saving,
            did: Did::Back,
        },
        Part::Button {
            id: "apply",
            word: if saving {
                words.saving()
            } else {
                words.preset_apply()
            },
            look: Look::Primary,
            enabled: !saving && !sensor.is_empty(),
            did: Did::Save,
        },
    ];
    did.extend(bar(ui, left, natural, width, &bar_parts, palette, state));
    (
        natural + bar_height(&painter, &bar_parts, width, palette) - top,
        did,
    )
}

#[cfg(test)]
mod tests {
    //! What the step offers and what it stores.

    use hwcockpit_config::{Issue, IssueParam};
    use serde_json::json;

    use super::*;
    use crate::words::Speech;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn failure(code: FailureCode, issues: &serde_json::Value) -> Failure {
        Failure {
            data: Some(json!({ "issues": issues })),
            ..Failure::of(code)
        }
    }

    /// The button writes three profiles and makes one active: it says that it
    /// applies, not only that it moves on; and the fall is said to belong to
    /// the output.
    #[test]
    fn the_button_applies_and_the_fall_belongs_to_the_output() {
        let speech = speech();
        assert_ne!(speech.preset_apply(), speech.next());
        assert_eq!(
            speech.preset_fall_shared(),
            "Der Abfall gehört zum Ausgang und gilt in allen drei Profilen."
        );
    }

    /// A refusal for a warning is said in the warning's words, a document
    /// refused outright lists its findings, every other refusal as before.
    #[test]
    fn a_refused_store_is_said_in_the_warning_s_words() {
        let speech = speech();
        let locale = *speech.locale();
        let falls = json!([{
            "path": "curves[0].points",
            "message": "the curve falls as it gets hotter: 60 % at 30 °C, but 30 % at 60 °C",
            "level": "warn", "code": "curve_falls",
            "params": { "cooler": 60, "hotter": 30, "unit": "percent" },
        }]);
        let issue: Issue = serde_json::from_value(falls[0].clone()).expect("issue");
        let (said, listed) = refusal(
            &failure(FailureCode::NeedsConfirmation, &falls),
            &locale,
            &*speech,
        );
        assert_eq!(
            said,
            speech.store_refusal("needs_confirmation", &warnings_said(&[issue], &locale))
        );
        assert!(!said.contains("needs_confirmation"));
        assert_eq!(listed, Vec::<String>::new());

        let wrong = json!([{
            "path": "controls[lpc/nct6798d/pwm/0].params.minimum",
            "message": "must be between 0 and 100, found 140",
            "level": "deny", "code": "out_of_range",
            "params": { "min": 0, "max": 100, "found": 140, "unit": "percent" },
        }]);
        let (said, listed) = refusal(
            &failure(FailureCode::ValidationFailed, &wrong),
            &locale,
            &*speech,
        );
        assert_eq!(said, speech.store_refusal("validation_failed", ""));
        assert_eq!(listed.len(), 1);

        let (said, listed) = refusal(&Failure::of(FailureCode::Unauthorized), &locale, &*speech);
        assert_eq!(said, speech.store_refusal("unauthorized", ""));
        assert_eq!(listed, Vec::<String>::new());
        let _ = IssueParam::Number(0.0);
    }

    /// "says it without a warning where the service names none by a code":
    /// a warning without a code says no
    /// words of its own, and the banner says that the service warns.
    #[test]
    fn says_it_without_a_warning_where_the_service_names_none_by_a_code() {
        let speech = speech();
        let locale = *speech.locale();
        let codeless = json!([{
            "path": "curves[0].points",
            "message": "the curve falls as it gets hotter: 60 % at 30 °C, but 30 % at 60 °C",
            "level": "warn",
        }]);
        let issue: Issue = serde_json::from_value(codeless[0].clone()).expect("issue");
        assert_eq!(warnings_said(&[issue], &locale), "");
        let (said, listed) = refusal(
            &failure(FailureCode::NeedsConfirmation, &codeless),
            &locale,
            &*speech,
        );
        assert_eq!(
            said,
            "Der Dienst warnt vor dieser Änderung. Hier lässt sie sich nicht bestätigen."
        );
        assert_eq!(listed, Vec::<String>::new());
    }

    /// The facts are read off the curve of the role shown.
    #[test]
    fn the_facts_are_read_off_the_role_shown() {
        let speech = speech();
        let said = facts(FanRole::Cpu, Preset::Leise, &*speech);
        assert_eq!(said[0], "Bis 45 °C höchstens 25 %");
        assert_eq!(said[1], "Volle Leistung ab 88 °C");
        assert_eq!(said[3], "Abfall in 30 s von 100 auf 0 %");
        assert_eq!(
            facts(FanRole::Cpu, Preset::Leistung, &*speech)[3],
            "Abfall ohne Grenze"
        );
    }
}
