// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The outputs, as rows of one card (ADR-0163): each row its line and the
//! states under it; what opens under it is `output_card.rs`.
//!
//! **The columns are said once** (`WIDE`): the name, the mode, the duty as
//! a bar with its figure, the speed, the source's temperature and the small
//! hour, the name taking the most of what is left and the bar the next most;
//! below 900 px of page the hour drops out. The heads over them reckon their
//! em in their own type - the heads are set at `size::CAPS` - so their
//! columns stand a little apart from the rows'.
//!
//! A press anywhere on a line opens its row and closes the other; a mark on
//! the line takes its own press, the price of the pattern.

use egui::{Color32, CursorIcon, Id, Rect, Sense, Ui, pos2, vec2};
use hwcockpit_ipc::ControlInfo;

use super::calibrate::{Bench, calibrate, prove};
use super::flow::{ABREAST_FROM, dashed_box};
use super::hour::Tone;
use super::output_card::{self, Asked, Opened};
use super::pieces::{self, Piece};
use crate::charts::output::{ROW_BOX, Spark, paint_spark};
use crate::components::tag::Tag;
use crate::components::value_mark::ValueMark;
use crate::components::{hint, panel};
use crate::look::{self, Palette, mix_oklab, size};
use crate::outputs::OutputState;
use crate::owed::Known;
use crate::pages::control::naming::Draft;
use crate::presets::role_word;
use crate::quality::last_of;
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The tracks of the columns, as `(least in em, share)` for the three that
/// share what is left, then the fixed ones in em and the hour's 140 px.
const WIDE: [(f32, f32); 3] = [(10.0, 1.6), (7.0, 1.0), (9.0, 1.3)];
const WIDE_FIXED: [f32; 2] = [6.5, 6.5];
const NARROW: [(f32, f32); 3] = [(9.0, 1.6), (6.5, 1.0), (8.0, 1.3)];
const NARROW_FIXED: [f32; 2] = [6.0, 6.0];

/// The gap between the columns (12 px) and between a row's lines
/// (4 px); a row's padding (8 px above and below, 14 px beside).
const COLUMN_GAP: f32 = look::SPACE[5];
const LINE_GAP: f32 = look::SPACE[1];
const ROW_Y: f32 = look::SPACE[3];
const ROW_X: f32 = look::SPACE[6];

/// The columns across `inner`: each one's left edge and width, with `em` the
/// type they are reckoned in: the shared tracks, each with its least in em
/// and its share of what is left, and the fixed ones.
pub(super) fn columns(inner: f32, em: f32, wide: bool) -> Vec<(f32, f32)> {
    let (shared, fixed): (&[(f32, f32)], &[f32]) = if wide {
        (&WIDE, &WIDE_FIXED)
    } else {
        (&NARROW, &NARROW_FIXED)
    };
    #[expect(clippy::cast_possible_truncation, reason = "the box is 140 wide")]
    let hour = if wide { ROW_BOX.width as f32 } else { 0.0 };
    let tracks = shared.len() + fixed.len() + usize::from(wide);
    #[expect(clippy::cast_precision_loss, reason = "six tracks")]
    let gaps = COLUMN_GAP * (tracks - 1) as f32;
    let set: f32 = fixed.iter().map(|each| each * em).sum::<f32>() + hour;
    let mut free = inner - set - gaps;
    // The shares, a track that would fall under its least held there and
    // the rest shared again.
    let mut widths = vec![None; shared.len()];
    loop {
        let share: f32 = shared
            .iter()
            .zip(&widths)
            .filter(|(_, width)| width.is_none())
            .map(|((_, fr), _)| fr)
            .sum();
        let unit = if share > 0.0 { free / share } else { 0.0 };
        let mut held = false;
        for ((least, fr), width) in shared.iter().zip(widths.iter_mut()) {
            if width.is_none() && fr * unit < least * em {
                *width = Some(least * em);
                free -= least * em;
                held = true;
            }
        }
        if !held {
            for ((_, fr), width) in shared.iter().zip(widths.iter_mut()) {
                if width.is_none() {
                    *width = Some(fr * unit);
                }
            }
            break;
        }
    }
    let mut all: Vec<f32> = widths.into_iter().flatten().collect();
    all.extend(fixed.iter().map(|each| each * em));
    if wide {
        all.push(hour);
    }
    let mut x = 0.0;
    all.into_iter()
        .map(|width| {
            let at = (x, width);
            x += width + COLUMN_GAP;
            at
        })
        .collect()
}

/// One row, worked out.
pub(super) struct Row<'a> {
    pub(super) control: &'a ControlInfo,
    pub(super) output: OutputState,
    pub(super) quiet: bool,
    pub(super) open: bool,
    pub(super) spark: Spark,
}

/// What the cards are handed besides the rows.
pub(super) struct Cards<'a> {
    pub(super) bench: &'a Bench<'a>,
    pub(super) known: &'a Known<'a>,
    pub(super) sensor_name: &'a dyn Fn(&str) -> String,
    /// The opened row's large hour, where a row is open.
    pub(super) hours: Option<&'a super::hour::Hours>,
    /// The output whose row the palette asked to bring into view.
    pub(super) seek: Option<&'a str>,
    /// The moment it is, in milliseconds since the epoch, for a stale mark.
    pub(super) now_ms: u64,
    /// The USB devices `system.info` lists, for the version a cooler
    /// reported (ADR-0288).
    pub(super) usb: &'a [hwcockpit_ipc::UsbDevice],
}

/// What somebody did on the card.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Did {
    /// A line pressed: its row opens, or closes.
    Toggle(String),
    /// Something asked in the opened row.
    Opened(String, Asked),
}

/// The reason the service gives for a row's duty, in a line and at length,
/// and the tone it is said in.
pub(super) fn duty_said(
    control: &ControlInfo,
    output: &OutputState,
    words: &dyn Words,
) -> (String, Option<String>, Option<Tone>) {
    let hardware = output.why.as_deref() == Some("hardware");
    let Some(why) = output.why.as_deref() else {
        return (words.loading().to_owned(), None, None);
    };
    let duty = output.duty.flatten();
    let (note, says) = if output.consent && hardware {
        (
            words.consent_waiting().to_owned(),
            Some(words.consent_waiting_why().to_owned()),
        )
    } else if output.uncheckable && hardware {
        (
            words.consent_waiting().to_owned(),
            Some(words.output_consent_waiting_why(output.is_pump())),
        )
    } else if output.unproven && hardware {
        (
            words.prove_first().to_owned(),
            Some(words.prove_first_why().to_owned()),
        )
    } else if output.waiting && hardware {
        (
            words.calibrate_first().to_owned(),
            Some(words.calibrate_first_why().to_owned()),
        )
    } else {
        (
            words.reason(why, duty, &control.id),
            words.reason_why(why, duty, &control.id),
        )
    };
    // The rule's full speed and a standing pump's alike (ADR-0255).
    let tone = if matches!(why, "emergency" | "stall_full") {
        Some(Tone::Alarm)
    } else if crate::shell::light::UNHELD.contains(&why) {
        Some(Tone::Unheld)
    } else {
        None
    };
    (note, says, tone)
}

/// Draws the card across `column` from `top`; says how tall it came out and
/// what was done on it. Nothing at all for a machine with no output.
#[expect(
    clippy::too_many_lines,
    reason = "the head, the column heads and the rows in the order they stand"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "the card, its rows and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    column: Rect,
    top: f32,
    rows: &[Row<'_>],
    cards: &Cards<'_>,
    draft: &mut Option<Draft>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Vec<Did>) {
    let mut did = Vec::new();
    if rows.is_empty() {
        return (0.0, did);
    }
    let painter = ui.painter().clone();
    let ground = panel::ground(ui);
    let left = column.min.x + 1.0;
    let width = column.width() - 2.0;
    // The head, the card's name alone.
    let head_line = line_height(size::HEAD);
    let head_height = 9.0 + head_line + 9.0 + 1.0;
    panel::head(ui, None, left, width, top + 1.0, top + head_height, palette);
    Text::new(
        &painter,
        words.control_rows(),
        Face::Semibold,
        size::HEAD,
        0.0,
        palette.ink,
    )
    .paint_in_line(
        &painter,
        pos2(left + look::SPACE[6], top + 1.0 + 9.0),
        head_line,
    );
    let mut y = top + 1.0 + head_height;
    // The column heads, reckoned in their own type.
    let wide = column.width() >= ABREAST_FROM;
    let inner = width - 2.0 * ROW_X;
    let caps_line = line_height(size::CAPS);
    let heads = columns(inner, size::CAPS, wide);
    let titles = [
        words.control_output(),
        words.control_mode(),
        words.control_duty(),
        words.control_speed(),
        words.control_source(),
        words.control_hour(),
    ];
    for (index, ((x, wide), title)) in heads.iter().zip(titles).enumerate() {
        let x = left + ROW_X + x;
        let text = Text::new(
            &painter,
            &title.to_uppercase(),
            Face::Semibold,
            size::CAPS,
            0.06 * size::CAPS,
            palette.ink_faint,
        );
        // The name's column begins after the chevron in the rows.
        let indent = if index == 0 {
            2.0 * look::SPACE[2]
        } else {
            0.0
        };
        let room = wide - indent;
        let clipped = crate::components::clipped::Clipped::new(
            &painter,
            &title.to_uppercase(),
            Face::Semibold,
            size::CAPS,
            0.06 * size::CAPS,
            palette.ink_faint,
            room,
        );
        let at = if index >= 3 {
            x + wide - clipped.width()
        } else {
            x + indent
        };
        let _ = text;
        clipped
            .text
            .paint_in_line(&painter, pos2(at, y + look::SPACE[2]), caps_line);
    }
    y += 2.0 * look::SPACE[2] + caps_line;
    painter.rect_filled(
        Rect::from_min_size(pos2(left, y), vec2(width, 1.0)),
        0.0,
        palette.line_soft,
    );
    y += 1.0;
    // The rows.
    let tracks = columns(inner, size::BODY, wide);
    for (index, row) in rows.iter().enumerate() {
        if index > 0 {
            painter.rect_filled(
                Rect::from_min_size(pos2(left, y), vec2(width, 1.0)),
                0.0,
                palette.line_soft,
            );
            y += 1.0;
        }
        let row_id = id.with(("row", &row.control.id));
        let (height, pressed) = line(
            ui,
            row_id,
            pos2(left, y),
            width,
            &tracks,
            row,
            cards,
            palette,
            words,
            state,
        );
        if cards.seek == Some(row.control.id.as_str()) {
            state.reveal = Some(Rect::from_min_size(pos2(left, y), vec2(width, height)));
        }
        if pressed {
            did.push(Did::Toggle(row.control.id.clone()));
        }
        y += height;
        if row.open
            && let Some(hours) = cards.hours
        {
            let (note, says, tone) = duty_said(row.control, &row.output, words);
            let (height, asked) = output_card::show(
                ui,
                row_id.with("opened"),
                pos2(left, y),
                width,
                &Opened {
                    control: row.control,
                    output: &row.output,
                    hours,
                    duty_note: &note,
                    duty_why: says.as_deref(),
                    tone,
                    bench: cards.bench,
                    known: cards.known,
                    sensor_name: cards.sensor_name,
                    page: column.width(),
                },
                draft,
                palette,
                words,
                state,
            );
            did.extend(
                asked
                    .into_iter()
                    .map(|asked| Did::Opened(row.control.id.clone(), asked)),
            );
            // What opened, a region named by the output's name, its texts
            // read in it.
            Told::new(egui::Role::Region)
                .named(&row.output.name)
                .container()
                .keeps_texts()
                .at(
                    ui,
                    body_id(row_id),
                    Rect::from_min_size(pos2(left, y), vec2(width, height)),
                );
            y += height;
        }
    }
    let height = y + 1.0 - top;
    panel::frame(
        ui,
        ground,
        Rect::from_min_size(pos2(column.min.x, top), vec2(column.width(), height)),
        palette,
    );
    (height, did)
}

/// What an output's row opened, for its button to point at.
fn body_id(row: Id) -> Id {
    row.with("body")
}

/// One output's line and the states under it, laid out and drawn from `at`
/// across `width`; says how tall it came out and whether it was pressed.
#[expect(
    clippy::too_many_lines,
    reason = "the line's cells in the order they stand"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "the line, its columns and the frame's state"
)]
fn line(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    width: f32,
    tracks: &[(f32, f32)],
    row: &Row<'_>,
    cards: &Cards<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, bool) {
    let painter = ui.painter().clone();
    let control = row.control;
    let output = &row.output;
    let left = at.x + ROW_X;
    let cell = |index: usize| {
        tracks
            .get(index)
            .map_or((0.0, 0.0), |(x, wide)| (left + x, *wide))
    };
    let quiet_ink = |ink: Color32| if row.quiet { palette.ink_dim } else { ink };
    // The name with its chevron, the role and the writing's mark.
    let text_line = line_height(size::TEXT);
    let name = Text::new(
        &painter,
        &output.name,
        Face::Semibold,
        size::TEXT,
        0.0,
        quiet_ink(palette.ink),
    );
    let chevron = 2.0 * look::SPACE[2];
    // The name in its button, the chevron before it, the button as tall as
    // a target with the name at its top.
    let above = name.baseline_in(text_line);
    let mut who: Vec<Piece> = vec![Piece::Lead {
        text: name,
        lead: chevron,
        above,
        below: look::TARGET - above,
    }];
    if let Some(role) = output.role {
        who.push(Piece::Tag(
            Tag::new(
                &painter,
                words.role_name(role_word(role)),
                palette.accent,
                palette.line,
            ),
            None,
        ));
    }
    let writing = words.writing_mark(control.writing.as_deref(), Some(&control.id));
    if !writing.is_empty() {
        // Raised over the line's surface, in a line of the body's type.
        let body = line_height(size::BODY);
        let strut = crate::shell::text::baseline_in(Face::Body, size::BODY, body);
        who.push(Piece::Raised(
            Tag::plain(&painter, writing, palette),
            Some(crate::devices::writing_reason(control, cards.usb, words)),
            strut,
            body - strut,
        ));
    }
    let (who_x, who_width) = cell(0);
    // The toggle is as tall as a target, its name at its top.
    let who_height = pieces::lay(
        &who,
        who_x,
        0.0,
        who_width,
        (look::SPACE[2], look::SPACE[1]),
    )
    .height;
    // The mode.
    let mode_said = if control.writable {
        match output.mode {
            hwcockpit_config::Mode::Curve { .. } => words.mode_curve().to_owned(),
            hwcockpit_config::Mode::Manual { .. } => words.mode_manual().to_owned(),
            hwcockpit_config::Mode::Auto => words.mode_auto(&control.id),
        }
    } else {
        words.mode_itself(&control.id)
    };
    let (mode_x, mode_width) = cell(1);
    let mode_lines = wrapped(
        &painter,
        &mode_said,
        Face::Body,
        size::TEXT,
        quiet_ink(palette.ink_dim),
        mode_width,
        0.0,
    );
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let mode_height = text_line * mode_lines.len() as f32;
    // The source: its reading and the marks after it.
    let celsius = output
        .celsius
        .or_else(|| last_of(output.source_quality.as_ref()));
    let mark = output.source_note.as_ref().and_then(|_| {
        ValueMark::new(
            &painter,
            output.celsius,
            output.source_quality.as_ref(),
            false,
            cards.now_ms,
            true,
            palette,
            words,
        )
    });
    let still = (output.source_note.is_some() && output.source_still)
        .then(|| Tag::plain(&painter, words.source_still_mark(), palette).with_line(1.5));
    let source_height = if still.is_some() {
        text_line + look::SPACE[0] + still.as_ref().map_or(0.0, |tag| tag.height() + 1.0)
    } else {
        text_line
    };
    #[expect(clippy::cast_possible_truncation, reason = "the box is 28 high")]
    let hour_height = if tracks.len() > 5 {
        ROW_BOX.height as f32
    } else {
        0.0
    };
    let content = who_height
        .max(mode_height)
        .max(text_line)
        .max(source_height)
        .max(hour_height);
    // The states under the line.
    let (note, says, tone) = duty_said(control, output, words);
    let waiting_line = output.consent || output.uncheckable || output.unproven || output.waiting;
    let tone_line = usize::from(tone.is_some());
    let state_line = (size::CAPS * 1.5 * 64.0).floor() / 64.0 + 1.0;
    let state_height = |button: bool| {
        if button {
            crate::components::minor::Minor::height()
        } else {
            state_line
        }
    };
    let with_button =
        (output.unproven && control.writable && control.writing.as_deref() == Some("unproven"))
            || (output.waiting && !output.consent && !output.unproven && control.writable);
    let mut height = 2.0 * ROW_Y + content;
    if tone_line > 0 {
        height += LINE_GAP + state_line;
    }
    if waiting_line {
        height += LINE_GAP + state_height(with_button);
    }
    let rect = Rect::from_min_size(at, vec2(width, height));
    // The line's surface: a press anywhere on it opens the row.
    let response = ui
        .interact(rect, id.with("line"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let focused = state.focus.stop(ui, &response, Ring::inside(rect));
    // The row's button, named by what it shows, its expanded state, and
    // what it opened while that stands.
    let mut told = Told::of_content(egui::Role::Button).expanded(row.open);
    if row.open && cards.hours.is_some() {
        told = told.controls(body_id(id));
    }
    told.on(ui, &response);

    if row.open {
        painter.rect_filled(rect, 0.0, palette.bg_row);
    } else if response.hovered() {
        painter.rect_filled(rect, 0.0, palette.bg_row_hot);
    }
    let _ = focused;
    let pressed = activated(ui, &response, false);
    let top = at.y + ROW_Y;
    let middle = |tall: f32| top + (content - tall) / 2.0;
    // The chevron: to the right while closed, down while open.
    let who_top = middle(who_height);
    let laid_who = pieces::lay(
        &who,
        who_x,
        who_top,
        who_width,
        (look::SPACE[2], look::SPACE[1]),
    );
    let first_baseline = laid_who
        .places
        .first()
        .map_or(who_top, |(_, baseline)| *baseline);
    // In the middle of the button.
    let tip = pos2(who_x, first_baseline - above + look::TARGET / 2.0);
    // Turned over `DUR` with `EASE_OUT`,
    // at once where Windows asks for no animation.
    let open = [
        pos2(tip.x, tip.y - 2.0),
        pos2(tip.x + 8.0, tip.y - 2.0),
        pos2(tip.x + 4.0, tip.y + 4.0),
    ];
    let closed = [
        pos2(tip.x, tip.y - 4.0),
        pos2(tip.x + 6.0, tip.y),
        pos2(tip.x, tip.y + 4.0),
    ];
    let share = look::turned(
        ui.ctx(),
        id.with("chevron"),
        row.open,
        look::DUR,
        look::ease_out,
    );
    let points = look::turning(&closed, &open, pos2(tip.x + 3.0, tip.y), share);
    painter.add(egui::Shape::convex_polygon(
        points,
        palette.ink_faint,
        egui::Stroke::NONE,
    ));
    pieces::paint(ui, id.with("who"), &who, &laid_who, palette, state);
    // The mode.
    let mut y = middle(mode_height);
    for text in &mode_lines {
        text.paint_in_line(&painter, pos2(mode_x, y), text_line);
        y += text_line;
    }
    // The duty: the bar, and the figure at the column's end.
    let (duty_x, duty_width) = cell(2);
    let duty = output.duty.flatten();
    let duty_figure = figure(
        &painter,
        &words.reading(duty, "load"),
        &words.unit("load", duty),
        duty.is_none(),
        row.quiet,
        palette,
    );
    let figure_width = duty_figure.width().max(4.5 * size::TEXT);
    let track = Rect::from_min_size(
        pos2(duty_x, middle(text_line) + (text_line - 6.0) / 2.0),
        vec2(
            (duty_width - look::SPACE[3] - figure_width).max(2.0 * size::BODY),
            6.0,
        ),
    );
    bar(&painter, track, duty, output, row.quiet, palette);
    duty_figure.paint(&painter, duty_x + duty_width, middle(text_line), text_line);
    // The speed.
    let (speed_x, speed_width) = cell(3);
    let speed = figure_of(&painter, words, output.speed, "speed", row.quiet, palette);
    speed.paint(
        &painter,
        speed_x + speed_width,
        middle(text_line),
        text_line,
    );
    // The source, where the output follows a curve.
    let (source_x, source_width) = cell(4);
    if output.source_note.is_some() {
        let source_top = middle(source_height);
        let shown = Figure {
            gap: look::SPACE[0] + look::SPACE[1],
            ..figure(
                &painter,
                &words.reading(celsius, "temperature"),
                &words.unit("temperature", celsius),
                celsius.is_none(),
                row.quiet,
                palette,
            )
        };
        let mark_width = mark
            .as_ref()
            .map_or(0.0, |mark| mark.width() + look::SPACE[1]);
        let right = source_x + source_width;
        shown.paint(&painter, right - mark_width, source_top, text_line);
        if let Some(mark) = &mark {
            let baseline = source_top
                + Text::new(&painter, "0", Face::Mono, size::TEXT, 0.0, palette.ink)
                    .baseline_in(text_line);
            mark.show(
                ui,
                id.with("stale"),
                pos2(right - mark.width(), baseline - mark.baseline()),
                palette,
                state,
            );
        }
        if let Some(tag) = &still {
            tag.show(
                ui,
                id.with("still"),
                pos2(right - tag.width(), source_top + text_line + look::SPACE[0]),
                Some(words.source_still()),
                palette,
                state,
            );
        }
    }
    // The small hour.
    if tracks.len() > 5 {
        let (hour_x, hour_width) = cell(5);
        let right = hour_x + hour_width;
        let small = line_height(size::SMALL);
        let mut said = |word: &str, says: String, key: &str| {
            let text = Text::new(
                &painter,
                word,
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink_faint,
            );
            let y = middle(small);
            hint::show(
                ui,
                id.with(key),
                &text,
                right - text.width(),
                y + text.baseline_in(small),
                small,
                Some(&says),
                palette,
                state,
            );
        };
        if row.quiet {
            said(
                words.doubt_mark("no_fan"),
                words.doubt_why("no_fan"),
                "doubt",
            );
        } else if row.spark.duty.is_none() && row.spark.speed.is_none() {
            said(
                words.control_no_hour(),
                words.control_no_hour_why().to_owned(),
                "no hour",
            );
        } else {
            #[expect(clippy::cast_possible_truncation, reason = "the box is 140 by 28")]
            let size = vec2(ROW_BOX.width as f32, ROW_BOX.height as f32);
            paint_spark(
                &painter,
                Rect::from_min_size(pos2(right - size.x, middle(size.y)), size),
                &row.spark,
                palette,
            );
        }
    }
    // The states somebody has to notice, and what the output waits for.
    let mut y = top + content;
    let caps_line = state_line - 1.0;
    if let Some(tone) = tone {
        y += LINE_GAP;
        let ink = if tone == Tone::Alarm {
            palette.bad
        } else {
            palette.warn
        };
        let text = Text::new(&painter, &note, Face::Body, size::CAPS, 0.0, ink);
        let baseline = y + text.baseline_in(caps_line);
        let glyph = size::CAPS;
        icons::paint(
            ui,
            if tone == Tone::Alarm {
                Icon::Emergency
            } else {
                Icon::Warning
            },
            Rect::from_min_size(
                pos2(left, baseline - glyph + 0.14 * glyph),
                vec2(glyph, glyph),
            ),
            ink,
        );
        hint::show(
            ui,
            id.with("tone"),
            &text,
            left + glyph + look::SPACE[1],
            baseline,
            caps_line,
            says.as_deref(),
            palette,
            state,
        );
        y += state_line;
    }
    if waiting_line {
        y += LINE_GAP;
        // The question of a consent to the output is the band's over the
        // cards (ADR-0252); the row says that it waits, and why.
        let (word, why) = if output.consent {
            (
                words.consent_waiting(),
                words.consent_waiting_why().to_owned(),
            )
        } else if output.uncheckable {
            (
                words.consent_waiting(),
                words.output_consent_waiting_why(output.is_pump()),
            )
        } else if output.unproven {
            (words.prove_first(), words.prove_first_why().to_owned())
        } else {
            (
                words.calibrate_first(),
                words.calibrate_first_why().to_owned(),
            )
        };
        let row_height = state_height(with_button);
        let text = Text::new(&painter, word, Face::Body, size::CAPS, 0.0, palette.ink_dim);
        let text_top = y + (row_height - caps_line - 1.0) / 2.0;
        hint::show(
            ui,
            id.with("waits"),
            &text,
            left,
            text_top + text.baseline_in(caps_line),
            caps_line,
            Some(why.as_str()),
            palette,
            state,
        );
        let x = left + text.width() + look::SPACE[4];
        if output.consent || output.uncheckable {
        } else if output.unproven {
            if control.writable && control.writing.as_deref() == Some("unproven") {
                prove(
                    ui,
                    id.with("prove"),
                    pos2(x, y),
                    control,
                    cards.bench,
                    output.chip_waits,
                    palette,
                    words,
                    state,
                );
            }
        } else if control.writable {
            calibrate(
                ui,
                id.with("calibrate"),
                pos2(x, y),
                control,
                cards.bench,
                (output.chip_waits, output.device_waits),
                cards.known,
                palette,
                words,
                state,
            );
        }
    }
    (height, pressed)
}

/// A figure at the end of a column: the reading in the mono face and its
/// unit after it, a dash quietly where there is none.
struct Figure {
    number: Text,
    unit: Text,
    /// The room before the unit: its margin (2 px), and the source's
    /// gap of the row besides (4 px).
    gap: f32,
}

impl Figure {
    fn width(&self) -> f32 {
        self.number.width()
            + if self.unit.text().is_empty() {
                0.0
            } else {
                self.gap + self.unit.width()
            }
    }

    /// Draws it with its right edge at `right`, in a line `line` tall from
    /// `top`, on one baseline.
    fn paint(&self, painter: &egui::Painter, right: f32, top: f32, line: f32) {
        let baseline = top + self.number.baseline_in(line);
        let unit_x = right - self.unit.width();
        if !self.unit.text().is_empty() {
            self.unit.paint_on_baseline(painter, unit_x, baseline);
        }
        self.number
            .paint_on_baseline(painter, right - self.width(), baseline);
    }
}

fn figure(
    painter: &egui::Painter,
    number: &str,
    unit: &str,
    none: bool,
    quiet: bool,
    palette: &Palette,
) -> Figure {
    let ink = if none {
        palette.ink_faint
    } else if quiet {
        palette.ink_dim
    } else {
        palette.ink
    };
    Figure {
        number: Text::new(painter, number, Face::Mono, size::TEXT, 0.0, ink),
        unit: Text::new(
            painter,
            unit,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        ),
        gap: look::SPACE[0],
    }
}

fn figure_of(
    painter: &egui::Painter,
    words: &dyn Words,
    value: Option<f64>,
    kind: &str,
    quiet: bool,
    palette: &Palette,
) -> Figure {
    figure(
        painter,
        &words.reading(value, kind),
        &words.unit(kind, value),
        value.is_none(),
        quiet,
        palette,
    )
}

/// The duty against its one scale: a track, the hatched piece in which the
/// fan does not turn, and the fill in the duty's mix of the warning and the
/// accent; an open track where the duty is not known.
fn bar(
    painter: &egui::Painter,
    track: Rect,
    duty: Option<f64>,
    output: &OutputState,
    quiet: bool,
    palette: &Palette,
) {
    let round = egui::CornerRadius::same(3);
    if duty.is_some() {
        // In a contrast theme the track's ground is `Canvas`, and its edge
        // says the scale's length while the row is closed.
        if palette.forced.is_some() {
            painter.rect_filled(track, round, palette.bg);
            look::track_edge(painter, track, 3.0, palette);
        } else {
            painter.rect_filled(track, round, palette.line);
        }
    } else {
        dashed_box(painter, track, palette.ink_faint);
    }
    #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
    let share = |percent: f64| (percent / 100.0).clamp(0.0, 1.0) as f32;
    if let Some(floor) = output.floor {
        let inside = if duty.is_some() {
            track
        } else {
            track.shrink(1.0)
        };
        let piece = Rect::from_min_size(
            inside.min,
            vec2(inside.width() * share(floor.percent), inside.height()),
        );
        let painter = painter.with_clip_rect(piece.intersect(painter.clip_rect()));
        // The floor: `GrayText` at full strength in a contrast theme.
        let ink = if palette.forced.is_some() {
            palette.secondary(palette.ink_faint)
        } else {
            palette.ink_faint.gamma_multiply(0.6)
        };
        let mut x = piece.min.x - piece.height();
        while x < piece.max.x {
            painter.line_segment(
                [pos2(x, piece.max.y), pos2(x + piece.height(), piece.min.y)],
                egui::Stroke::new(1.0, ink),
            );
            x += 4.0;
        }
    }
    if let Some(duty) = duty {
        let fill = if quiet {
            palette.ink_faint
        } else {
            #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
            let tint = (duty / 100.0).clamp(0.0, 1.0) as f32;
            mix_oklab(palette.warn, tint, palette.accent)
        };
        painter.rect_filled(
            Rect::from_min_size(track.min, vec2(track.width() * share(duty), track.height())),
            round,
            fill,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The measures at 1240 px: the rows' columns
    /// 231.78, 144.88, 188.34, 91, 91 and 140 wide, 12 apart; the heads',
    /// reckoned at 10.5 px, 250.45, 156.55 and 203.5, then 68.25 twice.
    #[test]
    fn the_columns_are_shared_as_the_grid_shares_them() {
        let rows = columns(947.0, size::BODY, true);
        let widths: Vec<f32> = rows.iter().map(|(_, width)| *width).collect();
        for (got, want) in widths
            .iter()
            .zip([231.78, 144.88, 188.34, 91.0, 91.0, 140.0])
        {
            assert!((got - want).abs() < 0.02, "{widths:?}");
        }
        assert!((rows[1].0 - 243.78).abs() < 0.02);
        let heads = columns(947.0, size::CAPS, true);
        for (got, want) in heads
            .iter()
            .map(|(_, width)| *width)
            .zip([250.45, 156.55, 203.5, 68.25, 68.25, 140.0])
        {
            assert!((got - want).abs() < 0.02, "{heads:?}");
        }
        // Narrow: five columns, each at least its least.
        let narrow = columns(400.0, size::BODY, false);
        assert_eq!(narrow.len(), 5);
        assert!((narrow[0].1 - 126.0).abs() < 0.02);
    }
}

#[cfg(test)]
mod writing_tag {
    //! The mark of what writing to an output rests on, a plain tag on the
    //! output's row with its sentence behind it (ADR-0173; ADR-0182; ADR-0188).
    //! The row draws the tag with the words of `writing_mark` and
    //! `writing_why`, so the words are read off the catalogue, and the sentence
    //! behind the word off the outputs' page against the made-up service, where
    //! the tag's button is described by it as its tip says it (`hint.rs`).

    use crate::words::Speech;
    use crate::words::locale::Locale;

    const CHIP: &str = "lpc/nct6798d/control/1";
    const KRAKEN: &str = "hid/kraken-x/0/control/0";
    const COOLER: &str = "gpu/nvidia/0/cooler/0";
    const UNPROVEN: Option<&str> = Some("unproven");

    fn german() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn english() -> Speech {
        Speech::new(Locale::restore(Some("en"), None, "de-DE"))
    }

    /// "tells a chip's output of its chip and the calibration".
    #[test]
    fn tells_a_chip_s_output_of_its_chip_and_the_calibration() {
        let de = german();
        let tip = de.writing_why(UNPROVEN, Some(CHIP));
        assert!(tip.contains("diesen Chip"), "{tip}");
        assert!(tip.contains("kalibriert"), "{tip}");
        assert_eq!(de.writing_mark(UNPROVEN, Some(CHIP)), "Chip ungeprüft");
    }

    /// "tells a USB device's output of the device and its proof run, and
    /// nothing of a chip".
    #[test]
    fn tells_a_usb_device_s_output_of_the_device_and_its_proof_run() {
        let de = german();
        let tip = de.writing_why(UNPROVEN, Some(KRAKEN));
        assert_eq!(
            tip,
            "HardwareCockpit steuert dieses Gerät nach den Angaben einer Vorlage an; nachgewiesen ist das Schreiben an diesem Gerät noch nicht. Bis „Schreiben nachweisen“ hier bestanden ist, regelt das Gerät seine Ausgänge selbst."
        );
        // The button it names is the one on the row.
        assert!(tip.contains(&format!("„{}“", de.prove())), "{tip}");
        assert!(!tip.contains("Chip"), "{tip}");
        assert!(!tip.contains("kalibr"), "{tip}");
    }

    /// "names the device in the word at a USB device's output, and the chip
    /// at a chip's".
    #[test]
    fn names_the_device_at_a_usb_device_s_output_and_the_chip_at_a_chip_s() {
        let de = german();
        for id in [KRAKEN, "hid/kraken-x/0", "hid/arctic/0/control/3"] {
            assert_eq!(
                de.writing_mark(UNPROVEN, Some(id)),
                "Gerät ungeprüft",
                "{id}"
            );
        }
        assert_eq!(
            de.writing_mark(UNPROVEN, Some("lpc/nct6798d")),
            "Chip ungeprüft"
        );
        assert_eq!(de.writing_mark(UNPROVEN, None), "Chip ungeprüft");
        assert_eq!(de.writing_mark(Some("proven"), Some(KRAKEN)), "");
    }

    /// "tells a graphics card's cooler of the device and its proof run, as
    /// the command line says it (ADR-0188)".
    #[test]
    fn tells_a_graphics_card_s_cooler_of_the_device_and_its_proof_run() {
        let de = german();
        let tip = de.writing_why(UNPROVEN, Some(COOLER));
        assert_eq!(tip, de.writing_why(UNPROVEN, Some(KRAKEN)));
        assert!(tip.contains(&format!("„{}“", de.prove())), "{tip}");
        assert!(!tip.contains("Chip"), "{tip}");
        assert_eq!(de.writing_mark(UNPROVEN, Some(COOLER)), "Gerät ungeprüft");
        assert_eq!(de.writing_mark(Some("proven"), Some(COOLER)), "");
    }

    /// "keeps the chip's sentence where nobody says what the mark stands
    /// at".
    #[test]
    fn keeps_the_chip_s_sentence_where_nobody_says_what_the_mark_stands_at() {
        let de = german();
        assert_eq!(
            de.writing_why(UNPROVEN, None),
            de.writing_why(UNPROVEN, Some("lpc/nct6798d"))
        );
    }

    /// In English: "tells a chip's output of its chip
    /// and the calibration".
    #[test]
    fn tells_a_chip_s_output_of_its_chip_and_the_calibration_in_english() {
        let en = english();
        assert_eq!(en.writing_mark(UNPROVEN, None), "Chip unchecked");
        assert_eq!(en.writing_mark(UNPROVEN, Some(CHIP)), "Chip unchecked");
        assert_eq!(
            en.writing_why(UNPROVEN, Some(CHIP)),
            "HardwareCockpit writes this chip by the known register map of its family; writing to it has not yet been proven on a machine. Every output with a speed sensor is calibrated before HardwareCockpit regulates it."
        );
    }

    /// In English: "tells a USB device's output of the
    /// device and its proof run".
    #[test]
    fn tells_a_usb_device_s_output_of_the_device_and_its_proof_run_in_english() {
        let en = english();
        assert_eq!(en.writing_mark(UNPROVEN, Some(KRAKEN)), "Device unchecked");
        let tip = en.writing_why(UNPROVEN, Some(KRAKEN));
        assert_eq!(
            tip,
            "HardwareCockpit writes this device as a template describes it; writing to this device has not been proven yet. Until “Prove writing” has passed here, the device regulates its outputs itself."
        );
        assert!(tip.contains(&format!("“{}”", en.prove())), "{tip}");
        assert!(!tip.contains("chip"), "{tip}");
        assert!(!tip.contains("calibrat"), "{tip}");
    }

    /// The tag on the outputs' rows, as the window draws it against the
    /// made-up service: the unproven chip's output (`--mock-writing=unproven`),
    /// the Kraken's (`--mock-usb=cooler`) and the GTX 1650's cooler
    /// (`--mock-graphics=gtx1650`), each a button named by its word and described
    /// by its sentence, in German and in English.
    #[cfg(feature = "mock")]
    mod in_the_window {
        use egui::accesskit::Role;

        use super::*;
        use crate::mock::address::{Address, GraphicsWord, UsbWord, WritingWord};
        use crate::testing::Opening;

        /// What the tag of `id` is described by on the outputs' page.
        fn said(opening: Opening, id: &str, speech: &Speech) -> Option<String> {
            let window = opening.page("rules/outputs").size(1240.0, 2600.0).open();
            window
                .find(Role::Button, speech.writing_mark(UNPROVEN, Some(id)))
                .description
        }

        #[test]
        fn the_row_s_tag_is_described_by_the_sentence_of_its_chip_or_device() {
            let chip = Address {
                writing: WritingWord::Unproven,
                ..Address::PLAIN
            };
            let kraken = Address {
                usb: UsbWord::Cooler,
                ..Address::PLAIN
            };
            let card = Address {
                graphics: GraphicsWord::Gtx1650,
                ..Address::PLAIN
            };
            for (address, id) in [
                (chip, "lpc/nct6779d/control/0"),
                (kraken, KRAKEN),
                (card, COOLER),
            ] {
                let de = german();
                assert_eq!(
                    said(Opening::default().address(address), id, &de).as_deref(),
                    Some(de.writing_why(UNPROVEN, Some(id))),
                    "{id}"
                );
                let en = english();
                assert_eq!(
                    said(Opening::default().address(address).english(), id, &en).as_deref(),
                    Some(en.writing_why(UNPROVEN, Some(id))),
                    "{id}"
                );
            }
        }

        /// ADR-0288: the Kraken X of another firmware (`--mock-usb=firmware`)
        /// carries "Andere Firmware" on both rows, described by the
        /// sentence that names the version it reported.
        #[test]
        fn a_cooler_of_another_firmware_names_its_version_on_its_rows() {
            let address = Address {
                usb: UsbWord::Firmware,
                ..Address::PLAIN
            };
            for (opening, speech) in [
                (Opening::default().address(address), german()),
                (Opening::default().address(address).english(), english()),
            ] {
                let window = opening.page("rules/outputs").size(1240.0, 2600.0).open();
                let mark = speech.writing_mark(Some("firmware"), Some(KRAKEN));
                assert_eq!(
                    window.find(Role::Button, mark).description.as_deref(),
                    Some(speech.writing_why_firmware(Some("4.0.2")).as_str())
                );
            }
        }
    }
}
