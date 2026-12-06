// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What opens under an output's row (ADR-0163).
//!
//! In blocks 12 px apart, padded 10 px above, 14 px beside and 12 px below
//! under a hairline: what the card's head said - the hardware's name where
//! somebody renamed the output, its trust, whether this build only reads it,
//! "Name und Rolle" and its identifier - with the form under it while it is
//! open (`naming.rs`); the hour, large (`hour.rs`); then "Bedienen" over a
//! hairline: what the output follows in the running profile with the curve's
//! name as a way there, and the bench - "Erkennen", "Kalibrieren",
//! "Schreiben nachweisen", or for a graphics card's cooler the one line
//! that says why not (ADR-0188); then "Verhalten" beside "Alles dazu", in
//! two columns from 900 px of page and one under the other below.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{CursorIcon, Id, Pos2, Rect, Sense, Ui, pos2, vec2};
use hwcockpit_config::Mode;
use hwcockpit_ipc::ControlInfo;

use super::calibrate::{Bench, calibrate, mark, prove};
use super::flow::ABREAST_FROM;
use super::hour::{self, Captions, Hours, Tone};
use super::naming::{self, Draft};
use super::pieces::{self, Piece};
use super::{behaviour, identify};
use crate::components::field;
use crate::components::minor::Minor;
use crate::components::tag::Tag;
use crate::components::trust_tag::TrustTag;
use crate::look::{self, Palette, size};
use crate::outputs::{OutputState, Tuned};
use crate::owed::Known;
use crate::pages::graphics::unit::proof_opens_writing;
use crate::pages::overview::figures::short;
use crate::presets::role_word;
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// What somebody asked in an opened row.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Asked {
    /// "Name und Rolle" pressed: the form opens, or closes.
    Naming,
    /// The form's answer.
    Named(naming::Asked),
    /// The curve the output follows, on "Profile & Kurven".
    ShowCurve(String),
    /// "Zuordnen auf „Profile & Kurven“".
    Curves,
    Tune(Tuned),
    Identify(identify::Pressed),
}

/// What the row's opened part is handed.
pub(super) struct Opened<'a> {
    pub(super) control: &'a ControlInfo,
    pub(super) output: &'a OutputState,
    pub(super) hours: &'a Hours,
    pub(super) duty_note: &'a str,
    pub(super) duty_why: Option<&'a str>,
    pub(super) tone: Option<Tone>,
    pub(super) bench: &'a Bench<'a>,
    pub(super) known: &'a Known<'a>,
    pub(super) sensor_name: &'a dyn Fn(&str) -> String,
    /// The page's width, which the two columns ask (`@container`).
    pub(super) page: f32,
}

/// Draws the opened part from `at` across `width` - the row's width inside
/// the card -, the hairline over it included; says how tall it came out and
/// what was asked.
#[expect(
    clippy::too_many_lines,
    reason = "the opened part's blocks in the order they stand"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "the opened part, its place, the form and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    at: Pos2,
    width: f32,
    opened: &Opened<'_>,
    draft: &mut Option<Draft>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Vec<Asked>) {
    let painter = ui.painter().clone();
    let control = opened.control;
    let output = opened.output;
    let mut asked = Vec::new();
    painter.rect_filled(
        Rect::from_min_size(at, vec2(width, 1.0)),
        0.0,
        palette.line_soft,
    );
    let left = at.x + look::SPACE[6];
    let inner = width - 2.0 * look::SPACE[6];
    let mut y = at.y + 1.0 + look::SPACE[4];

    // The identity: the marks at the start, the button and the identifier
    // at the end.
    let mut marks: Vec<Piece> = Vec::new();
    if output.name != control.name {
        marks.push(Piece::words(
            &painter,
            &control.name,
            Face::Body,
            size::SMALL,
            palette.ink_faint,
            None,
        ));
    }
    if let Some(trust) = TrustTag::new(
        &painter,
        control.trust.as_deref(),
        true,
        None,
        palette,
        words,
    ) {
        marks.push(Piece::Trust(trust));
    }
    if !control.writable {
        marks.push(Piece::Tag(
            Tag::plain(&painter, words.read_only_tag(), palette),
            Some(words.output_read_only().to_owned()),
        ));
    }
    let locked = (!opened.bench.can_operate).then(|| words.needs_operate_identity());
    let button = Minor::new(&painter, words.control_identity(), palette);
    let id_text = Text::new(
        &painter,
        &short(&control.id),
        Face::Mono,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    let end_width = button.width()
        + if locked.is_some() {
            look::SPACE[4] + crate::components::explain::glyph(size::BODY)
        } else {
            0.0
        }
        + look::SPACE[4]
        + id_text.width();
    let row = Minor::height();
    let marks_laid = pieces::lay(
        &marks,
        left,
        y,
        (inner - end_width - look::SPACE[4]).max(0.0),
        (look::SPACE[4], look::SPACE[2]),
    );
    let marks_top = y + (row - marks_laid.height).max(0.0) / 2.0;
    let marks_laid = pieces::lay(
        &marks,
        left,
        marks_top,
        (inner - end_width - look::SPACE[4]).max(0.0),
        (look::SPACE[4], look::SPACE[2]),
    );
    pieces::paint(ui, id.with("marks"), &marks, &marks_laid, palette, state);
    let mut x = left + inner - end_width;
    if button.show(
        ui,
        id.with("naming"),
        pos2(x, y),
        locked.is_none(),
        palette,
        state,
    ) {
        asked.push(Asked::Naming);
    }
    x += button.width();
    if let Some(locked) = locked {
        x += look::SPACE[4];
        mark(
            ui,
            id.with("naming locked"),
            pos2(x, y),
            (locked, words.control_identity()),
            palette,
            state,
        );
        x += crate::components::explain::glyph(size::BODY);
    }
    x += look::SPACE[4];
    let small = line_height(size::SMALL);
    crate::components::hint::show(
        ui,
        id.with("identifier"),
        &id_text,
        x,
        y + (row - small) / 2.0 + id_text.baseline_in(small),
        small,
        (short(&control.id) != control.id).then_some(control.id.as_str()),
        palette,
        state,
    );
    y += row.max(marks_laid.height);
    if let Some(form) = draft
        .as_mut()
        .filter(|form| form.control == control.id && locked.is_none())
    {
        let (height, said) = naming::show(
            ui,
            id.with("form"),
            pos2(left, y),
            inner,
            control,
            form,
            palette,
            words,
            state,
        );
        y += height;
        if let Some(said) = said {
            asked.push(Asked::Named(said));
        }
    }

    // The hour, large.
    y += look::SPACE[5];
    let floor = output
        .floor
        .map(|floor| words.control_floor(floor.percent, floor.measured));
    y += hour::show(
        ui,
        id.with("hour"),
        Rect::from_min_size(pos2(left, y), vec2(inner, 0.0)),
        opened.hours,
        &Captions {
            duty_note: opened.duty_note,
            duty_why: opened.duty_why,
            tone: opened.tone,
            floor,
            tachometer: output.tachometer.as_deref(),
        },
        palette,
        words,
        state,
    );

    // What is set, after a hairline and its heading.
    y += look::SPACE[5];
    painter.rect_filled(
        Rect::from_min_size(pos2(left, y), vec2(inner, 1.0)),
        0.0,
        palette.line_soft,
    );
    y += 1.0 + look::SPACE[4];
    y += hour::heading(ui, left, y, words.control_set(), palette) + look::SPACE[3];
    // What it follows in the running profile, and what it waits for.
    let note = line_height(size::NOTE);
    let quiet = matches!(output.mode, Mode::Auto);
    let ink = if quiet {
        palette.ink_faint
    } else {
        palette.ink_dim
    };
    let wait = if output.consent || output.uncheckable {
        Some(words.consent_waiting())
    } else if output.unproven {
        Some(words.prove_first())
    } else if output.waiting {
        Some(words.calibrate_first())
    } else {
        None
    };
    let mut x = left;
    let baseline = y + Text::new(&painter, "A", Face::Body, size::NOTE, 0.0, ink).baseline_in(note);
    let say = |said: &str, x: &mut f32, ink| {
        let text = Text::new(&painter, said, Face::Body, size::NOTE, 0.0, ink);
        text.paint_on_baseline(&painter, *x, baseline);
        *x += text.width();
    };
    match (&output.mode, &output.curve) {
        (Mode::Curve { .. }, Some((curve, name))) => {
            let (before, after) = words.follows_in_running(output.running.as_deref());
            say(&before, &mut x, ink);
            let curve_word = Text::new(
                &painter,
                name,
                Face::Body,
                size::NOTE,
                0.0,
                palette.link(palette.accent),
            );
            let rect = Rect::from_min_size(pos2(x, y), vec2(curve_word.width(), note));
            curve_word.paint_on_baseline(&painter, x, baseline);
            painter.hline(
                x..=x + curve_word.width(),
                (baseline + 1.5).round() + 0.5,
                egui::Stroke::new(1.0, palette.link(palette.accent)),
            );
            let response = ui
                .interact(rect, id.with("curve"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            Told::link(curve_word.text()).on(ui, &response);

            state.focus.stop(ui, &response, Ring::around(rect, 0.0));
            if activated(ui, &response, true) {
                asked.push(Asked::ShowCurve(curve.clone()));
            }
            x += curve_word.width();
            say(&after, &mut x, ink);
        }
        (Mode::Curve { .. }, None) => say(&output.doing, &mut x, ink),
        (Mode::Manual { percent }, _) => say(
            &words.fixed_in_running(f64::from(*percent), output.running.as_deref()),
            &mut x,
            ink,
        ),
        (Mode::Auto, _) => say(
            &words.board_in_running(&control.id, output.running.as_deref()),
            &mut x,
            ink,
        ),
    }
    if let Some(wait) = wait {
        say(&format!(" · {wait}"), &mut x, palette.ink_faint);
    }
    y += note;
    if !matches!(output.mode, Mode::Curve { .. }) && control.writable && output.running.is_some() {
        y += look::SPACE[3];
        let way = Text::new(
            &painter,
            words.assign_on_curves(),
            Face::Body,
            size::NOTE,
            0.0,
            palette.link(palette.accent),
        );
        let rect = Rect::from_min_size(pos2(left, y), vec2(way.width(), note));
        way.paint_in_line(&painter, rect.min, note);
        let underline = (y + way.baseline_in(note) + 1.5).round() + 0.5;
        painter.hline(
            left..=left + way.width(),
            underline,
            egui::Stroke::new(1.0, palette.link(palette.accent)),
        );
        let response = ui
            .interact(rect, id.with("assign"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        Told::link(way.text()).on(ui, &response);

        state.focus.stop(ui, &response, Ring::around(rect, 0.0));
        if activated(ui, &response, true) {
            asked.push(Asked::Curves);
        }
        y += note;
    }
    // The bench.
    let waits = (output.chip_waits, output.device_waits);
    if control.id.starts_with("gpu/") {
        y += look::SPACE[3];
        for text in wrapped(
            &painter,
            &words.card_port_why(f64::from(control.min_duty)),
            Face::Body,
            size::NOTE,
            palette.ink_dim,
            inner,
            0.0,
        ) {
            text.paint_in_line(&painter, pos2(left, y), note);
            y += note;
        }
        if proof_opens_writing(control) {
            y += look::SPACE[3];
            prove(
                ui,
                id.with("prove"),
                pos2(left, y),
                control,
                opened.bench,
                output.chip_waits,
                palette,
                words,
                state,
            );
            y += Minor::height();
        }
    } else if control.writable {
        y += look::SPACE[3];
        let (height, pressed) = identify::show(
            ui,
            id.with("identify"),
            pos2(left, y),
            inner,
            control,
            opened.bench,
            waits,
            opened.sensor_name,
            palette,
            words,
            state,
        );
        if let Some(pressed) = pressed {
            asked.push(Asked::Identify(pressed));
        }
        y += height;
        if !(output.waiting && !output.consent && !output.unproven) {
            y += look::SPACE[3];
            calibrate(
                ui,
                id.with("calibrate"),
                pos2(left, y),
                control,
                opened.bench,
                waits,
                opened.known,
                palette,
                words,
                state,
            );
            y += Minor::height();
        }
        if control.writing.as_deref() == Some("unproven") && (!output.unproven || output.consent) {
            y += look::SPACE[3];
            prove(
                ui,
                id.with("prove"),
                pos2(left, y),
                control,
                opened.bench,
                output.chip_waits,
                palette,
                words,
                state,
            );
            y += Minor::height();
        }
    }

    // "Verhalten" beside "Alles dazu".
    y += look::SPACE[5];
    painter.rect_filled(
        Rect::from_min_size(pos2(left, y), vec2(inner, 1.0)),
        0.0,
        palette.line_soft,
    );
    y += 1.0 + look::SPACE[4];
    let abreast = opened.page >= ABREAST_FROM;
    let column = if abreast {
        (inner - look::SPACE[7]) / 2.0
    } else {
        inner
    };
    let locked = if !control.writable {
        Some(words.output_read_only())
    } else if !opened.bench.can_operate {
        Some(words.needs_operate_behaviour())
    } else {
        None
    };
    let (behaviour_height, tuned) = behaviour::show(
        ui,
        id.with("behaviour"),
        pos2(left, y),
        column,
        &output.behaviour,
        output.open,
        locked,
        palette,
        words,
        state,
    );
    if let Some(tuned) = tuned {
        asked.push(Asked::Tune(tuned));
    }
    let (side_x, side_y) = if abreast {
        (left + column + look::SPACE[7], y)
    } else {
        (left, y + behaviour_height + look::SPACE[5])
    };
    let side_height = all(
        ui,
        id.with("all"),
        pos2(side_x, side_y),
        column,
        control,
        output,
        palette,
        words,
        state,
    );
    let facts = if abreast {
        behaviour_height.max(side_height)
    } else {
        side_y + side_height - y
    };
    y += facts + look::SPACE[5];
    (y - at.y, asked)
}

/// One row of "Alles dazu": its label, its value, nothing, and what stands
/// for a missing value.
type AllRow<'a> = (&'a str, Option<String>, Option<&'a str>, Option<String>);

/// "Alles dazu": everything the service and the configuration hold about
/// the output, in rows; says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the rows, their place and the frame's state"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the rows of `Alles dazu` in the order they stand"
)]
fn all(
    ui: &Ui,
    id: Id,
    at: Pos2,
    width: f32,
    control: &ControlInfo,
    output: &OutputState,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let mut y = at.y;
    y += hour::heading(ui, at.x, y, words.control_all(), palette) + look::SPACE[3];
    // Each row: its label, its value or what stands for a missing one, and
    // the sentence behind it.
    let mut rows: Vec<AllRow<'_>> =
        vec![(words.control_mode(), Some(output.doing.clone()), None, None)];
    if let Some(what) = &output.curve_what {
        rows.push((words.control_curve(), Some(what.clone()), None, None));
    }
    if let Some(note) = &output.source_note {
        let value = if output.source_still {
            format!("{note} · {}", words.source_still())
        } else {
            note.clone()
        };
        rows.push((words.control_source(), Some(value), None, None));
    }
    if output.asks.is_some() || output.asks_missing.is_some() {
        rows.push((
            words.control_asks(),
            output.asks.clone(),
            None,
            output.asks_missing.clone(),
        ));
    }
    rows.push((
        words.control_min(),
        Some(format!(
            "{} {}",
            words.reading(Some(f64::from(control.min_duty)), "load"),
            words.si_percent()
        )),
        None,
        None,
    ));
    let standing = &output.standing;
    let standing_says = if standing.pump {
        words.pump_never_stands(Some(&output.name))
    } else {
        standing.why(words).to_owned()
    };
    rows.push((
        words.standing(),
        Some(
            if standing.allowed {
                words.standing_allowed()
            } else {
                words.standing_blocked()
            }
            .to_owned(),
        ),
        None,
        None,
    ));
    rows.push((
        words.fallback(),
        Some(output.fallback.0.clone()),
        None,
        None,
    ));
    rows.push((
        words.control_role(),
        Some(output.role.map_or_else(
            || words.role_none().to_owned(),
            |role| words.role_name(role_word(role)).to_owned(),
        )),
        None,
        None,
    ));
    let says_of = |label: &str| -> Option<String> {
        if label == words.standing() {
            Some(standing_says.clone())
        } else if label == words.fallback() {
            Some(output.fallback.1.clone())
        } else {
            None
        }
    };
    let lines: Vec<Vec<Text>> = rows
        .iter()
        .map(|(_, value, _, _)| {
            value.as_ref().map_or_else(Vec::new, |value| {
                field::text_lines(&painter, value, width, palette)
            })
        })
        .collect();
    let heights: Vec<f32> = rows
        .iter()
        .zip(&lines)
        .map(|((label, value, _, missing), lines)| {
            if value.is_some() {
                field::text_height(lines, says_of(label).as_deref())
            } else if let Some(missing) = missing {
                #[expect(clippy::cast_precision_loss, reason = "a line or two")]
                let tall = line_height(size::BODY)
                    * wrapped(
                        &painter,
                        missing,
                        Face::Body,
                        size::TEXT,
                        palette.ink_faint,
                        width,
                        0.0,
                    )
                    .len() as f32;
                tall
            } else {
                0.0
            }
        })
        .collect();
    let laid = field::lay(at.x, y, width, &heights);
    let labels: Vec<&str> = rows.iter().map(|(label, ..)| *label).collect();
    field::paint(ui, &laid, &labels, palette);
    for (index, ((label, value, _, missing), lines)) in rows.iter().zip(&lines).enumerate() {
        let place = laid.values[index];
        if value.is_some() {
            field::show_text(
                ui,
                id.with(index),
                lines,
                place,
                laid.wide,
                says_of(label).as_deref(),
                palette,
                state,
            );
        } else if let Some(missing) = missing {
            let line = line_height(size::BODY);
            let mut line_y = place.y;
            for text in wrapped(
                &painter,
                missing,
                Face::Body,
                size::TEXT,
                palette.ink_faint,
                width,
                0.0,
            ) {
                text.paint_in_line(&painter, pos2(place.x, line_y), line);
                line_y += line;
            }
        }
    }
    y + laid.height - at.y
}
