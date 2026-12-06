// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The programs that hold the most memory (F-035, ADR-0153), as a list,
//! with what stands where the rows go, the heading and the bars' scale
//! (`HELD_HEAD`).
//!
//! A heading in the small capitals with its sentence behind it and the
//! bars' scale at its far end; then one row per program - its name cut short
//! before anything else, how many processes it runs as where that is more
//! than one, its amount in the mono face, and under them a bar of its share
//! of the whole memory -, or the sentence that stands where there are no
//! rows. In a list narrower than 260 px the count goes under the amount.
//!
//! And the processor's half: the programs that use the
//! processor most, their share of the whole processor as the figure and the
//! bar, and the first answer's sentence that the share is being measured.

use egui::{CornerRadius, Id, Painter, Rect, Ui, pos2, vec2};

use crate::components::clipped::Clipped;
use crate::components::hint;
use crate::inventory::{Busy, Programs};
use crate::look::{self, Palette, size};
use crate::shell::State;
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The widest the list is.
const MAX_WIDTH: f32 = 520.0;

/// Under this the count goes under the amount.
const NARROW: f32 = 260.0;

/// A word with the sentence behind it (`Said`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Said {
    pub(crate) text: String,
    pub(crate) why: String,
}

/// One program's row (`ProgramRow`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ProgramRow {
    pub(crate) name: String,
    /// How many processes, where it is more than one.
    pub(crate) processes: Option<String>,
    pub(crate) figure: String,
    /// Its share of the scale, in per cent; none without a scale.
    pub(crate) share: Option<f64>,
}

/// What stands where the rows go (`ProgramsShown`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Shown {
    Rows(Vec<ProgramRow>),
    Loading,
    Offline,
    Unanswered,
    Older,
    Unreadable(String),
    /// The first answer, which only starts the measurement.
    Measuring,
    None,
}

/// An amount of memory with its unit (`amount`).
pub(crate) fn amount(bytes: f64, words: &dyn Words) -> String {
    format!(
        "{} {}",
        words.reading(Some(bytes), "data"),
        words.unit("data", Some(bytes))
    )
    .trim()
    .to_owned()
}

/// A program's share of the whole memory, held to nought and a hundred;
/// none without a whole.
pub(crate) fn share_of(bytes: f64, total: Option<f64>) -> Option<f64> {
    let total = total.filter(|total| *total > 0.0)?;
    Some((bytes / total * 100.0).clamp(0.0, 100.0))
}

/// The heading over the memory's list (`HELD_HEAD`).
pub(crate) fn held_head(words: &dyn Words) -> Said {
    Said {
        text: words.programs_head().to_owned(),
        why: words.programs_head_why().to_owned(),
    }
}

/// The bars' scale: the whole memory; none without it.
pub(crate) fn held_scale(total: Option<f64>, words: &dyn Words) -> Option<Said> {
    let total = total.filter(|total| *total > 0.0)?;
    let whole = amount(total, words);
    Some(Said {
        text: words.programs_share_of(&whole),
        why: words.programs_share_why(&whole),
    })
}

/// What stands where the rows go, for the service's last answer:
/// the rows, the first `count` of them, or why there are
/// none.
pub(crate) fn programs_shown(
    answer: &Programs,
    answered: bool,
    connected: bool,
    count: usize,
    total: Option<f64>,
    words: &dyn Words,
) -> Shown {
    let held = match answer {
        Programs::NotKnown => return Shown::Older,
        Programs::Unanswered if !answered => return Shown::Loading,
        Programs::Unanswered if connected => return Shown::Unanswered,
        Programs::Unanswered => return Shown::Offline,
        Programs::Held(held) => held,
    };
    if let Some(why) = &held.why {
        return Shown::Unreadable(words.programs_why(Some(why)).to_owned());
    }
    if held.programs.is_empty() {
        return Shown::None;
    }
    Shown::Rows(
        held.programs
            .iter()
            .take(count)
            .map(|program| {
                #[expect(clippy::cast_precision_loss, reason = "a program's bytes")]
                let bytes = program.bytes as f64;
                ProgramRow {
                    name: program.name.clone(),
                    processes: (program.processes > 1)
                        .then(|| words.programs_processes(program.processes)),
                    figure: amount(bytes, words),
                    share: share_of(bytes, total),
                }
            })
            .collect(),
    )
}

/// What stands where the rows go, for the service's last answer on the
/// processor: the share of the whole processor as the figure,
/// and the bar against a hundred.
pub(crate) fn busy_shown(
    answer: &Busy,
    answered: bool,
    connected: bool,
    count: usize,
    words: &dyn Words,
) -> Shown {
    let listed = match answer {
        Busy::NotKnown => return Shown::Older,
        Busy::Unanswered if !answered => return Shown::Loading,
        Busy::Unanswered if connected => return Shown::Unanswered,
        Busy::Unanswered => return Shown::Offline,
        Busy::Listed(listed) => listed,
    };
    if let Some(why) = &listed.why {
        return Shown::Unreadable(words.busy_why(Some(why)));
    }
    if listed.measuring {
        return Shown::Measuring;
    }
    if listed.programs.is_empty() {
        return Shown::None;
    }
    Shown::Rows(
        listed
            .programs
            .iter()
            .take(count)
            .map(|program| {
                let share = program.share;
                ProgramRow {
                    name: program.name.clone(),
                    processes: (program.processes > 1)
                        .then(|| words.programs_processes(program.processes)),
                    figure: crate::processor::said(Some(share), "load", words),
                    share: Some(share.clamp(0.0, 100.0)),
                }
            })
            .collect(),
    )
}

/// The sentence that stands instead of the rows, where there are none.
fn instead(shown: &Shown, words: &dyn Words) -> Option<String> {
    Some(match shown {
        Shown::Rows(_) => return None,
        Shown::Loading => words.loading().to_owned(),
        Shown::Offline => words.programs_offline().to_owned(),
        Shown::Unanswered => words.programs_no_answer().to_owned(),
        Shown::Older => words.programs_older().to_owned(),
        Shown::Unreadable(said) => said.clone(),
        Shown::Measuring => words.busy_measuring().to_owned(),
        Shown::None => words.programs_none().to_owned(),
    })
}

/// The heading's two words, laid out.
struct Heading {
    /// The label, broken into lines where it is wider than its room.
    label: Vec<Text>,
    scale: Option<Text>,
    height: f32,
    /// The label's first baseline, and the scale's.
    baselines: (f32, f32),
}

/// The label in its capitals and spacing, broken at its spaces into lines no
/// wider than `width` where it is wider: the head is a wrapping row whose
/// label shrinks to the row's width and breaks its words, as "Programme mit
/// dem meisten Speicher" does in the overview's narrow memory card. A word
/// wider than the room stands on a line of its own.
fn label_lines(painter: &Painter, text: &str, width: f32, colour: egui::Color32) -> Vec<Text> {
    let laid = |words: &str| {
        Text::new(
            painter,
            words,
            Face::Semibold,
            size::CAPS,
            0.08 * size::CAPS,
            colour,
        )
    };
    let whole = laid(text);
    if whole.width() <= width + 0.01 {
        return vec![whole];
    }
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ').filter(|word| !word.is_empty()) {
        let candidate = if line.is_empty() {
            word.to_owned()
        } else {
            format!("{line} {word}")
        };
        if line.is_empty() || laid(&candidate).width() <= width + 0.01 {
            line = candidate;
        } else {
            lines.push(laid(&line));
            word.clone_into(&mut line);
        }
    }
    if !line.is_empty() {
        lines.push(laid(&line));
    }
    lines
}

fn heading(
    painter: &Painter,
    width: f32,
    head: &Said,
    scale: Option<&Said>,
    palette: &Palette,
) -> Heading {
    let label = label_lines(painter, &head.text.to_uppercase(), width, palette.ink_faint);
    let scale = scale.map(|scale| {
        Text::new(
            painter,
            &scale.text,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        )
    });
    // Each word carries its sentence, and its dotted line one pixel under
    // its line (measured on 2026-10-30: 16.219 and 16.938 px).
    let caps = line_height(size::CAPS);
    let small = line_height(size::SMALL);
    let first = label.first().map_or(0.0, |line| line.baseline_in(caps));
    // The lines above the last, each a line box tall.
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let more = label.len().saturating_sub(1) as f32 * caps;
    let label_above = first + more;
    let label_below = caps + 1.0 - first;
    let one_line = label.len() == 1;
    let label_width = label.first().map_or(0.0, Text::width);
    match &scale {
        None => Heading {
            height: more + caps + 1.0,
            baselines: (first, first),
            label,
            scale: None,
        },
        Some(said) => {
            let above = said.baseline_in(small);
            let below = small + 1.0 - above;
            if one_line && label_width + look::SPACE[3] + said.width() <= width + 0.01 {
                let top = label_above.max(above);
                Heading {
                    height: top + label_below.max(below),
                    baselines: (top, top),
                    label,
                    scale,
                }
            } else {
                let second = more + caps + 1.0 + look::SPACE[0] + above;
                Heading {
                    height: more + caps + 1.0 + look::SPACE[0] + small + 1.0,
                    baselines: (first, second),
                    label,
                    scale,
                }
            }
        }
    }
}

/// A row's first line in type of `text`: its height and where its baseline
/// lies.
fn row_line(text: f32) -> (f32, f32) {
    let line = line_height(text);
    let body = crate::shell::text::baseline_in(Face::Body, text, line);
    let mono = crate::shell::text::baseline_in(Face::Mono, text, line);
    let above = body.max(mono);
    (above + (line - body).max(line - mono), above)
}

/// The gap between the rows (5 px), inside a row between its line and its
/// bar (3 px), and the bar's height.
const ROWS_GAP: f32 = 5.0;
const ROW_GAP: f32 = 3.0;
const BAR: f32 = 3.0;

/// How tall one row comes out.
fn row_height(row: &ProgramRow, narrow: bool, text: f32) -> f32 {
    let (line, _) = row_line(text);
    // Narrow, a count goes onto the bar's row, under the amount.
    let second = match (row.share.is_some(), narrow && row.processes.is_some()) {
        (_, true) => Some(line_height(size::SMALL)),
        (true, false) => Some(BAR),
        (false, false) => None,
    };
    line + second.map_or(0.0, |second| ROW_GAP + second)
}

/// How tall the list comes out at `width`, its rows in the cards' type of
/// `size::SMALL`.
pub(crate) fn height(
    painter: &Painter,
    width: f32,
    shown: &Shown,
    head: Option<&Said>,
    scale: Option<&Said>,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    height_in(
        painter,
        width,
        shown,
        head,
        scale,
        size::SMALL,
        palette,
        words,
    )
}

/// The list's node over `rect`, named by the heading that names it; the
/// programs' names and amounts drawn in it are read inside it.
pub(crate) fn named(ui: &Ui, id: Id, rect: Rect, name: &str) {
    crate::shell::access::Told::new(egui::Role::List)
        .named(name)
        .container()
        .keeps_texts()
        .at(ui, id.with("list"), rect);
}

/// The same, its rows' names and amounts in type of `text` - the size the
/// list inherits where it stands: `size::TEXT` on the memory page.
#[expect(
    clippy::too_many_arguments,
    reason = "what the list says, its width and its type"
)]
pub(crate) fn height_in(
    painter: &Painter,
    width: f32,
    shown: &Shown,
    head: Option<&Said>,
    scale: Option<&Said>,
    text: f32,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let width = width.min(MAX_WIDTH);
    let scale = shown_scale(shown, scale);
    let mut parts = Vec::new();
    if let Some(head) = head {
        parts.push(heading(painter, width, head, scale, palette).height);
    }
    match shown {
        Shown::Rows(rows) => {
            let narrow = width < NARROW;
            #[expect(clippy::cast_precision_loss, reason = "ten rows at the most")]
            let gaps = rows.len().saturating_sub(1) as f32 * ROWS_GAP;
            parts.push(
                rows.iter()
                    .map(|row| row_height(row, narrow, text))
                    .sum::<f32>()
                    + gaps,
            );
        }
        other => {
            let said = instead(other, words).unwrap_or_default();
            let lines = wrapped(
                painter,
                &said,
                Face::Body,
                size::NOTE,
                palette.ink_faint,
                width,
                0.0,
            );
            #[expect(clippy::cast_precision_loss, reason = "a few lines")]
            let tall = lines.len() as f32 * line_height(size::NOTE);
            parts.push(tall);
        }
    }
    #[expect(clippy::cast_precision_loss, reason = "two parts")]
    let gaps = parts.len().saturating_sub(1) as f32 * look::SPACE[1];
    parts.iter().sum::<f32>() + gaps
}

/// The scale, drawn only where bars are drawn against it.
fn shown_scale<'a>(shown: &Shown, scale: Option<&'a Said>) -> Option<&'a Said> {
    match shown {
        Shown::Rows(rows) if rows.iter().any(|row| row.share.is_some()) => scale,
        _ => None,
    }
}

/// Draws the list from the top left of `rect`, its rows in the cards' type
/// of `size::SMALL`; says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "what the list says, its place and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    shown: &Shown,
    head: Option<&Said>,
    scale: Option<&Said>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    show_in(
        ui,
        id,
        rect,
        shown,
        head,
        scale,
        size::SMALL,
        palette,
        words,
        state,
    )
}

/// The same, its rows' names and amounts in type of `text` - the size the
/// list inherits where it stands: `size::TEXT` on the memory page.
#[expect(
    clippy::too_many_arguments,
    reason = "what the list says, its place, its type and the frame's state"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the heading, the rows and their columns in the order they stand"
)]
pub(crate) fn show_in(
    ui: &Ui,
    id: Id,
    rect: Rect,
    shown: &Shown,
    head: Option<&Said>,
    scale: Option<&Said>,
    text: f32,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let width = rect.width().min(MAX_WIDTH);
    let left = rect.min.x;
    let mut y = rect.min.y;
    let scale = shown_scale(shown, scale);
    if let Some(head) = head {
        let laid = heading(painter, width, head, scale, palette);
        hint::show_lines(
            ui,
            id.with("head"),
            &laid.label,
            left,
            y + laid.baselines.0,
            line_height(size::CAPS),
            Some(&head.why),
            palette,
            state,
        );
        if let (Some(text), Some(said)) = (&laid.scale, scale) {
            hint::show(
                ui,
                id.with("scale"),
                text,
                left + width - text.width(),
                y + laid.baselines.1,
                line_height(size::SMALL),
                Some(&said.why),
                palette,
                state,
            );
        }
        y += laid.height + look::SPACE[1];
    }
    let Shown::Rows(rows) = shown else {
        let said = instead(shown, words).unwrap_or_default();
        let line = line_height(size::NOTE);
        for text in wrapped(
            painter,
            &said,
            Face::Body,
            size::NOTE,
            palette.ink_faint,
            width,
            0.0,
        ) {
            text.paint_in_line(painter, pos2(left, y), line);
            y += line;
        }
        return y - rect.min.y;
    };
    let narrow = width < NARROW;
    let (line, baseline) = row_line(text);
    let small = line_height(size::SMALL);
    let counts: Vec<Option<Text>> = rows
        .iter()
        .map(|row| {
            row.processes.as_ref().map(|processes| {
                Text::new(
                    painter,
                    processes,
                    Face::Body,
                    size::SMALL,
                    0.0,
                    palette.ink_faint,
                )
            })
        })
        .collect();
    let figures: Vec<Text> = rows
        .iter()
        .map(|row| Text::new(painter, &row.figure, Face::Mono, text, 0.0, palette.ink))
        .collect();
    let count_wide = counts.iter().flatten().map(Text::width).fold(0.0, f32::max);
    let figure_wide = figures.iter().map(Text::width).fold(0.0, f32::max);
    let gap = look::SPACE[3];
    // The columns: the name what is left; the count and the amount as wide
    // as their widest - one column of the two where the list is narrow.
    let (name_wide, count_x, figure_end) = if narrow {
        let column = count_wide.max(figure_wide);
        let name_wide = (width - gap - column).max(0.0);
        (name_wide, left + width - column, left + width)
    } else {
        let taken = if count_wide > 0.0 {
            count_wide + gap
        } else {
            0.0
        };
        let name_wide = (width - gap - taken - figure_wide).max(0.0);
        (name_wide, left + name_wide + gap, left + width)
    };
    let first_row = y;
    for (at, ((row, count), figure)) in rows.iter().zip(&counts).zip(&figures).enumerate() {
        let row_top = y;
        let name = Clipped::new(
            painter,
            &row.name,
            Face::Body,
            text,
            0.0,
            palette.ink_dim,
            name_wide,
        );
        name.show(
            ui,
            id.with(("row", at)),
            left,
            y + baseline,
            line,
            palette,
            state,
        );
        figure.paint_on_baseline(painter, figure_end - figure.width(), y + baseline);
        let mut bottom = y + line;
        if let Some(count) = count {
            if narrow {
                // Under the amount, at the column's end.
                let top = y + line + ROW_GAP;
                count.paint_in_line(painter, pos2(figure_end - count.width(), top), small);
                bottom = top + small;
            } else {
                count.paint_on_baseline(painter, count_x, y + baseline);
            }
        }
        if let Some(share) = row.share {
            let track_top = y + line + ROW_GAP;
            let track_wide = if narrow { name_wide } else { width };
            // In its row, in the middle of it where the count stands there.
            let track_top = if narrow && count.is_some() {
                track_top + (small - BAR) / 2.0
            } else {
                track_top
            };
            let track = Rect::from_min_size(pos2(left, track_top), vec2(track_wide, BAR));
            painter.rect_filled(snapped(ui, track), CornerRadius::same(2), palette.bg_sunken);
            // The track's edge in a contrast theme.
            look::track_edge(painter, snapped(ui, track), 2.0, palette);
            #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
            let filled = track_wide * (share / 100.0) as f32;
            if filled > 0.0 {
                painter.with_clip_rect(snapped(ui, track)).rect_filled(
                    snapped(ui, Rect::from_min_size(track.min, vec2(filled, BAR))),
                    CornerRadius::same(2),
                    palette.ink_faint,
                );
            }
            bottom = bottom.max(track_top + BAR);
        }
        // The row is an item of the list.
        crate::shell::access::item(
            ui,
            id.with(("item", at)),
            Rect::from_min_max(pos2(left, row_top), pos2(left + width, bottom)),
        );
        y = bottom + ROWS_GAP;
    }
    // The rows are a list named by the heading over them, the rows alone and not the heading: this
    // one's where it draws one, the card's where it stands in one that
    // names it ([`named`]).
    if let Some(head) = head {
        named(
            ui,
            id,
            Rect::from_min_max(pos2(left, first_row), pos2(left + width, y)),
            &head.text,
        );
    }
    y - ROWS_GAP - rect.min.y
}

#[cfg(test)]
mod tests {
    //! The memory's list.

    use hwcockpit_ipc::{ProgramHeld, ProgramsHeld};

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const MIB: u64 = 1024 * 1024;

    /// The heading's label breaks at its spaces where it is wider than its
    /// room - "Programme mit dem meisten Speicher" in the overview's memory
    /// card, 172 points wide with the side bar folded at 1240 -, as
    /// the head wraps it, and stands on one line where it fits.
    #[test]
    fn the_label_breaks_into_lines_where_it_is_wider_than_its_room() {
        let ctx = egui::Context::default();
        ctx.set_fonts(look::fonts());
        // Fonts are loaded at the start of a pass.
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let label = "PROGRAMME MIT DEM MEISTEN SPEICHER";
        let mut broken = Vec::new();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            for width in [291.0, 172.0] {
                let lines = label_lines(ui.painter(), label, width, egui::Color32::WHITE);
                assert!(lines.iter().all(|line| line.width() <= width), "{width}");
                broken.push(
                    lines
                        .iter()
                        .map(|line| line.text().to_owned())
                        .collect::<Vec<_>>(),
                );
            }
        })
        .textures_delta
        .clear();
        assert_eq!(
            broken,
            [
                vec![label.to_owned()],
                vec![
                    "PROGRAMME MIT DEM".to_owned(),
                    "MEISTEN SPEICHER".to_owned()
                ],
            ]
        );
    }

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn held(programs: Vec<ProgramHeld>, why: Option<&str>) -> Programs {
        Programs::Held(ProgramsHeld {
            programs,
            unread: 0,
            why: why.map(str::to_owned),
        })
    }

    fn program(name: &str, processes: u32, bytes: u64) -> ProgramHeld {
        ProgramHeld {
            name: name.to_owned(),
            processes,
            bytes,
        }
    }

    #[test]
    fn what_stands_where_the_rows_go() {
        let speech = speech();
        let gib = 1024.0 * 1024.0 * 1024.0;
        let shown = |answer: &Programs, answered, connected| {
            programs_shown(answer, answered, connected, 5, Some(gib), &*speech)
        };
        assert_eq!(shown(&Programs::Unanswered, false, true), Shown::Loading);
        assert_eq!(shown(&Programs::Unanswered, true, true), Shown::Unanswered);
        assert_eq!(shown(&Programs::Unanswered, true, false), Shown::Offline);
        assert_eq!(shown(&Programs::NotKnown, true, true), Shown::Older);
        assert_eq!(shown(&held(Vec::new(), None), true, true), Shown::None);
        assert_eq!(
            shown(&held(Vec::new(), Some("unsupported")), true, true),
            Shown::Unreadable(speech.programs_why(Some("unsupported")).to_owned())
        );
        let many: Vec<ProgramHeld> = (0..8)
            .map(|at| {
                program(
                    &format!("p{at}.exe"),
                    if at == 0 { 3 } else { 1 },
                    256 * MIB,
                )
            })
            .collect();
        let Shown::Rows(rows) = shown(&held(many, None), true, true) else {
            panic!("rows");
        };
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0].processes.as_deref(), Some("3 Prozesse"));
        assert_eq!(rows[1].processes, None);
        assert_eq!(rows[0].figure, "256 MiB");
        assert_eq!(rows[0].share, Some(25.0));
    }

    /// Twelve programs, the largest first, as the service sends them
    /// - three of them unread.
    fn twelve() -> ProgramsHeld {
        let gib = 1024 * MIB;
        let named = [
            ("editor.exe", 12, gib * 16 / 10),
            ("MsMpEng.exe", 1, 431 * MIB),
            ("svchost.exe", 88, 402 * MIB),
            ("dwm.exe", 1, 294 * MIB),
            ("msedgewebview2.exe", 6, 293 * MIB),
            ("explorer.exe", 1, 139 * MIB),
            ("SearchHost.exe", 1, 121 * MIB),
            ("Widgets.exe", 1, 76 * MIB),
            ("RuntimeBroker.exe", 9, 61 * MIB),
            ("audiodg.exe", 1, 24 * MIB),
            ("spoolsv.exe", 1, 12 * MIB),
            ("hwcockpit-service.exe", 1, 11 * MIB),
        ];
        ProgramsHeld {
            programs: named
                .iter()
                .map(|(name, processes, bytes)| program(name, *processes, *bytes))
                .collect(),
            unread: 3,
            why: None,
        }
    }

    /// Sixteen gibibytes: the machine's memory.
    const TOTAL: f64 = 16.0 * 1024.0 * 1024.0 * 1024.0;

    /// "draws as many rows as the place has room for, in the order they
    /// came": the overview's five are the first five of the page's ten.
    #[test]
    fn draws_as_many_rows_as_the_place_has_room_for_in_the_order_they_came() {
        let speech = speech();
        let all = Programs::Held(twelve());
        let Shown::Rows(five) = programs_shown(&all, true, true, 5, Some(TOTAL), &*speech) else {
            panic!("rows");
        };
        let Shown::Rows(ten) = programs_shown(&all, true, true, 10, Some(TOTAL), &*speech) else {
            panic!("rows");
        };
        assert_eq!(
            five.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(),
            twelve().programs[..5]
                .iter()
                .map(|program| program.name.as_str())
                .collect::<Vec<_>>()
        );
        assert_eq!(ten.len(), 10);
        assert_eq!(ten[..5], five[..]);
    }

    /// "draws fewer where the machine runs fewer".
    #[test]
    fn draws_fewer_where_the_machine_runs_fewer() {
        let speech = speech();
        let mut three = twelve();
        three.programs.truncate(3);
        three.unread = 0;
        let shown = programs_shown(&Programs::Held(three), true, true, 5, Some(TOTAL), &*speech);
        assert!(matches!(shown, Shown::Rows(rows) if rows.len() == 3));
    }

    /// "says nothing of the processes the service could not read"
    /// (decided on 2026-10-15): the rows are
    /// the same whatever the service counted.
    #[test]
    fn says_nothing_of_the_processes_the_service_could_not_read() {
        let speech = speech();
        let counted = programs_shown(
            &Programs::Held(twelve()),
            true,
            true,
            5,
            Some(TOTAL),
            &*speech,
        );
        let none = programs_shown(
            &Programs::Held(ProgramsHeld {
                unread: 0,
                ..twelve()
            }),
            true,
            true,
            5,
            Some(TOTAL),
            &*speech,
        );
        assert_eq!(counted, none);
    }

    /// "keeps a list it has, connection or none: the page dims it", and
    /// "says an older service even before a reconnect".
    #[test]
    fn keeps_a_list_it_has_without_a_connection_and_says_an_older_service_before_a_reconnect() {
        let speech = speech();
        assert!(matches!(
            programs_shown(
                &Programs::Held(twelve()),
                true,
                false,
                5,
                Some(TOTAL),
                &*speech
            ),
            Shown::Rows(_)
        ));
        assert_eq!(
            programs_shown(&Programs::NotKnown, true, false, 5, Some(TOTAL), &*speech),
            Shown::Older
        );
    }

    /// The processor's list.
    fn busy() -> Busy {
        let named = [
            ("dwm.exe", 1, 2.1),
            ("svchost.exe", 88, 1.4),
            ("odd.exe", 1, 140.0),
        ];
        Busy::Listed(hwcockpit_ipc::ProgramsBusy {
            programs: named
                .iter()
                .map(|(name, processes, share)| hwcockpit_ipc::ProgramBusy {
                    name: (*name).to_owned(),
                    processes: *processes,
                    share: *share,
                })
                .collect(),
            measuring: false,
            why: None,
        })
    }

    /// "writes the share as a load and draws its bar at the same share of
    /// the whole": the figure as it came, the bar held to the whole
    /// processor.
    #[test]
    fn writes_the_share_as_a_load_and_draws_its_bar_at_the_same_share_of_the_whole() {
        let speech = speech();
        let Shown::Rows(rows) = busy_shown(&busy(), true, true, 10, &*speech) else {
            panic!("rows");
        };
        assert_eq!(
            rows.iter()
                .map(|row| row.figure.clone())
                .collect::<Vec<_>>(),
            [2.1, 1.4, 140.0].map(|share| crate::processor::said(Some(share), "load", &*speech))
        );
        assert_eq!(rows[2].figure, "140,0 %");
        assert_eq!(
            rows.iter().map(|row| row.share).collect::<Vec<_>>(),
            [Some(2.1), Some(1.4), Some(100.0)]
        );
        assert_eq!(
            rows.iter()
                .map(|row| row.processes.as_deref())
                .collect::<Vec<_>>(),
            [None, Some("88 Prozesse"), None]
        );
    }

    /// "tells the other states apart as the memory's list does, with its own
    /// reason", and "says the reasons the memory's list says, in the
    /// processor's words where they differ":
    /// what stands instead of the rows.
    #[test]
    fn tells_the_processor_s_other_states_apart_in_its_own_words_where_they_differ() {
        let speech = speech();
        let shown = |answer: &Busy, answered, connected| {
            busy_shown(answer, answered, connected, 10, &*speech)
        };
        assert_eq!(shown(&Busy::Unanswered, false, true), Shown::Loading);
        assert_eq!(shown(&Busy::Unanswered, true, false), Shown::Offline);
        assert_eq!(shown(&Busy::Unanswered, true, true), Shown::Unanswered);
        assert_eq!(shown(&Busy::NotKnown, true, true), Shown::Older);
        let unread = |why: Option<&str>| {
            Busy::Listed(hwcockpit_ipc::ProgramsBusy {
                programs: Vec::new(),
                measuring: false,
                why: why.map(str::to_owned),
            })
        };
        assert_eq!(
            shown(&unread(Some("failed")), true, true),
            Shown::Unreadable(speech.busy_why(Some("failed")))
        );
        assert_eq!(shown(&unread(None), true, true), Shown::None);
        // The words that stand instead: the memory's, and the processor's
        // own reason where it differs.
        let said = |answer: &Busy, answered, connected| {
            instead(&shown(answer, answered, connected), &*speech)
        };
        assert_eq!(
            said(&Busy::NotKnown, true, true).as_deref(),
            Some(speech.programs_older())
        );
        assert_eq!(
            said(&Busy::Unanswered, true, false).as_deref(),
            Some(speech.programs_offline())
        );
        assert_eq!(
            said(&Busy::Unanswered, true, true).as_deref(),
            Some(speech.programs_no_answer())
        );
        assert_eq!(
            said(&Busy::Unanswered, false, true).as_deref(),
            Some(speech.loading())
        );
        assert_eq!(
            said(&unread(Some("unsupported")), true, true),
            Some(speech.busy_why(Some("unsupported")))
        );
        assert_ne!(
            speech.busy_why(Some("unsupported")),
            speech.programs_why(Some("unsupported"))
        );
        assert_eq!(
            said(&unread(None), true, true).as_deref(),
            Some(speech.programs_none())
        );
    }

    #[test]
    fn the_scale_is_the_whole_memory() {
        let speech = speech();
        assert_eq!(held_scale(None, &*speech), None);
        assert_eq!(held_scale(Some(0.0), &*speech), None);
        let gib = 1024.0 * 1024.0 * 1024.0;
        let scale = held_scale(Some(15.9 * gib), &*speech).expect("a scale");
        assert_eq!(scale.text, "Anteil an 15,9 GiB");
        assert_eq!(share_of(2.0, Some(1.0)), Some(100.0));
        assert_eq!(share_of(1.0, None), None);
    }
}

/// "An older service has a sentence
/// where the rows would stand, on all three pages", on the tests' window
/// against the made-up service that does not know the question
/// (`--mock-service=older`): the overview, the memory page and the
/// processor's page say so and list nothing.
#[cfg(test)]
#[cfg(feature = "mock")]
mod on_three_pages {
    use crate::mock::address::{Address, ServiceWord};
    use crate::testing::Opening;

    #[test]
    fn an_older_service_has_a_sentence_where_the_rows_would_stand() {
        for page in ["overview", "hardware/memory", "hardware/cpu"] {
            let mut window = Opening::default()
                .address(Address {
                    service: ServiceWord::Older,
                    ..Address::PLAIN
                })
                .page(page)
                .size(1240.0, 2000.0)
                .open();
            window.answer_from_mock();
            window.run(2);
            let speech = window.state.speech;
            let older = speech.programs_older();
            let painted = window.texts().join(" ");
            let first = older.split(' ').take(5).collect::<Vec<_>>().join(" ");
            assert!(painted.contains(&first), "{page}: {first} in {painted}");
            assert!(
                window
                    .find_all(egui::accesskit::Role::List)
                    .iter()
                    .all(|list| list.name != speech.programs_head()),
                "{page}"
            );
        }
    }
}
