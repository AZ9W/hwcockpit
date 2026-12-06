// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The strip at the foot of the processor's card.
//!
//! Everything the service has about the processor that is looked up rather than
//! watched (ADR-0092), as entries read along a wrapping line: the emergency
//! rule's state with its dot (`rule_of`), the chip's own limit (`limits_of`),
//! the power facts and the time held by power, the cores' voltage - a request
//! on AMD - and the regulator's two (ADR-0183), the sensor and the module the
//! temperature is read through, and why the telemetry is not read where it is
//! not. Under it, while the service reads them, the SMU's table (ADR-0183) and
//! the processor's telemetry (ADR-0184), each a strip of its own with its
//! heading.
//!
//! Measured on 2026-10-31: the entries 16 px
//! apart along the line and 2 between the lines, a name and its value on
//! one baseline 6 px apart; a line 20.30 px where it holds the rule's words,
//! 16.67 where it holds figures alone, 17.67 with the module's tip.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{CornerRadius, Id, Painter, Rect, Ui, pos2, vec2};

use super::Seen;
use crate::components::trust_tag::TrustTag;
use crate::components::{explain, hint};
use crate::look::{self, Palette, SPACE, size};
use crate::processor::{
    PowerRow, RuleTone, limit_why_of, limits_of, power_facts_of, rule_of, said, voltage_words_of,
};
use crate::shell::State;
use crate::shell::text::{Face, Text, baseline_in, line_height};
use crate::telemetry::telemetry_regions_of;
use crate::words::Words;

/// How far apart the letters stand: 0.08 em in an entry's name, at
/// `size::CAPS`, and 0.06 em in a heading, at `size::SMALL`.
const NAME_SPACING: f32 = 0.08 * size::CAPS;
const SUB_SPACING: f32 = 0.06 * size::SMALL;

/// The foot's padding: 8 px above and below, 14 px beside.
const PAD_Y: f32 = SPACE[3];
const SIDE: f32 = SPACE[6];

/// Between the entries along the line and between the lines (16 px and
/// 2 px), between a name and its value (6 px), and between the parts of a
/// name or a value (7 px).
const ALONG: f32 = SPACE[7];
const BETWEEN: f32 = SPACE[0];
const PAIR: f32 = SPACE[2];
const PARTS: f32 = 7.0;

/// The rule's dot.
const DOT: f32 = 7.0;

/// What an entry's value is.
enum Value {
    /// The rule's state: its dot, its word and its thresholds.
    Rule {
        tone: RuleTone,
        word: Option<String>,
        says: String,
    },
    /// A figure in the mono face, with a tip behind it where it has one.
    Figure(String, Option<String>),
    /// Words in the body face, in the second ink.
    Said(String),
    /// A figure with the mark of a reading that rests on tables.
    Unproven(String),
    /// A region's verdict, in the type of a note.
    Verdict(String),
}

/// One entry: its name, the sheet beside the name, and its value.
struct Entry {
    name: String,
    why: Option<String>,
    value: Value,
    /// Whether the name is a GUID, set as a figure.
    guid: bool,
    /// Whether it takes a line of its own.
    sentence: bool,
}

impl Entry {
    fn of(name: &str, why: Option<String>, value: Value) -> Self {
        Self {
            name: name.to_owned(),
            why,
            value,
            guid: false,
            sentence: false,
        }
    }
}

fn row_entry(row: &PowerRow) -> Entry {
    Entry::of(
        &row.name,
        row.why.clone(),
        Value::Figure(row.value.clone(), None),
    )
}

/// The entries of the strip, in the order they stand.
fn entries(seen: &Seen, words: &dyn Words) -> Vec<Entry> {
    let cpu = &seen.cpu;
    let mut all = Vec::new();
    let rule = rule_of(seen.emergency.as_ref(), seen.hold, seen.controllable, words);
    all.push(Entry::of(
        words.rule(),
        rule.why.clone(),
        Value::Rule {
            tone: rule.tone,
            word: rule.word,
            says: rule.says,
        },
    ));
    let limit_why = limit_why_of(Some(cpu), words);
    for (index, limit) in limits_of(Some(cpu), words).into_iter().enumerate() {
        all.push(Entry::of(
            &limit.name,
            if index == 0 { limit_why.clone() } else { None },
            if limit.unreported {
                Value::Said(limit.value)
            } else {
                Value::Figure(limit.value, None)
            },
        ));
    }
    for row in power_facts_of(Some(cpu), words)
        .iter()
        .chain(seen.drawn.limited.as_ref())
    {
        all.push(row_entry(row));
    }
    if !cpu.voltages.is_empty() {
        let (name, why) = voltage_words_of(cpu, words);
        all.push(Entry::of(
            &name,
            why,
            Value::Figure(said(seen.drawn.volts, "voltage", words), None),
        ));
    }
    for row in &seen.drawn.regulators {
        all.push(row_entry(row));
    }
    all.push(Entry::of(
        words.source_sensor(),
        None,
        Value::Figure(cpu.sensor.clone(), None),
    ));
    all.push(Entry::of(
        words.source_module(),
        None,
        Value::Figure(
            cpu.module.name.clone(),
            Some(words.module_origin(&cpu.module.release, cpu.module.file.as_deref())),
        ),
    ));
    if let Some(telemetry) = cpu
        .telemetry
        .as_ref()
        .filter(|telemetry| telemetry.state != "reading")
    {
        let mut unread = Entry::of(
            words.telemetry_heading(),
            None,
            Value::Said(words.telemetry_state(&telemetry.state, telemetry.reason.as_deref())),
        );
        unread.sentence = true;
        all.push(unread);
    }
    all
}

/// An entry laid out: its name's and its value's texts, how far it reaches
/// over and under its baseline, and how wide it is.
struct Laid {
    name: Text,
    value: Vec<Text>,
    mark: Option<TrustTag>,
    above: f32,
    below: f32,
    width: f32,
}

/// How far a face at a size reaches over and under its baseline in its line.
fn reach(face: Face, size: f32, extra: f32) -> (f32, f32) {
    let line = line_height(size);
    let above = baseline_in(face, size, line);
    (above, line - above + extra)
}

#[expect(clippy::too_many_lines, reason = "each kind of value laid out in turn")]
fn lay(painter: &Painter, entry: &Entry, palette: &Palette, words: &dyn Words) -> Laid {
    let name = if entry.guid {
        Text::new(
            painter,
            &entry.name,
            Face::Mono,
            size::NOTE,
            0.0,
            palette.ink_dim,
        )
    } else {
        Text::new(
            painter,
            &entry.name.to_uppercase(),
            Face::Semibold,
            size::CAPS,
            NAME_SPACING,
            palette.ink_faint,
        )
    };
    let name_reach = if entry.guid {
        reach(Face::Mono, size::NOTE, 0.0)
    } else {
        reach(Face::Semibold, size::CAPS, 0.0)
    };
    // Widths with tabular figures (`tabular_width`).
    let mut name_width = name.tabular_width(painter);
    if entry.why.is_some() {
        name_width += PARTS + explain::glyph(size::CAPS);
    }
    let body = |text: &str| Text::new(painter, text, Face::Body, size::BODY, 0.0, palette.ink_dim);
    let mono = |text: &str| Text::new(painter, text, Face::Mono, size::NOTE, 0.0, palette.ink);
    let (value, value_reach, mark) = match &entry.value {
        Value::Rule { word, says, .. } => {
            let mut texts = Vec::new();
            if let Some(word) = word {
                texts.push(body(word));
                texts.push(Text::new(
                    painter,
                    "·",
                    Face::Body,
                    size::BODY,
                    0.0,
                    palette.line,
                ));
            }
            texts.push(body(says));
            (texts, reach(Face::Body, size::BODY, 0.0), None)
        }
        Value::Figure(figure, why) => (
            vec![mono(figure)],
            reach(
                Face::Mono,
                size::NOTE,
                if why.is_some() { 1.0 } else { 0.0 },
            ),
            None,
        ),
        Value::Said(words_said) => (
            vec![body(words_said)],
            reach(Face::Body, size::BODY, 0.0),
            None,
        ),
        Value::Verdict(verdict) => (
            vec![Text::new(
                painter,
                verdict,
                Face::Body,
                size::NOTE,
                0.0,
                palette.ink_dim,
            )],
            reach(Face::Body, size::NOTE, 0.0),
            None,
        ),
        Value::Unproven(figure) => {
            let mark = TrustTag::new(
                painter,
                Some("from-tables"),
                true,
                Some(words.telemetry_unproven()),
                palette,
                words,
            );
            let (above, below) = reach(Face::Mono, size::NOTE, 0.0);
            let (above, below) = mark.as_ref().map_or((above, below), |mark| {
                (
                    above.max(mark.baseline()),
                    below.max(mark.height() - mark.baseline()),
                )
            });
            (vec![mono(figure)], (above, below), mark)
        }
    };
    let value_width = match &entry.value {
        Value::Rule { word, .. } => {
            let words_width: f32 = value.iter().map(|text| text.tabular_width(painter)).sum();
            DOT + PARTS + words_width + if word.is_some() { PARTS + 5.0 } else { 0.0 }
        }
        _ => {
            value
                .iter()
                .map(|text| text.tabular_width(painter))
                .sum::<f32>()
                + mark.as_ref().map_or(0.0, |mark| PARTS + mark.width())
        }
    };
    Laid {
        above: name_reach.0.max(value_reach.0),
        below: name_reach.1.max(value_reach.1),
        width: name_width + PAIR + value_width,
        name,
        value,
        mark,
    }
}

/// The entries broken into lines where the next does not fit, each with the
/// x it stands at.
fn lines(laid: &[Laid], entries: &[Entry], inner: f32) -> Vec<Vec<(usize, f32)>> {
    let mut lines: Vec<Vec<(usize, f32)>> = Vec::new();
    let mut x = 0.0;
    for (index, (one, entry)) in laid.iter().zip(entries).enumerate() {
        let fits = lines.last().is_some_and(|line| {
            !line.is_empty()
                && !entry.sentence
                && !line.last().is_some_and(|(last, _)| entries[*last].sentence)
                && x + ALONG + one.width <= inner + 0.01
        });
        if fits {
            x += ALONG;
            if let Some(line) = lines.last_mut() {
                line.push((index, x));
            }
        } else {
            x = 0.0;
            lines.push(vec![(index, 0.0)]);
        }
        x += one.width;
    }
    lines
}

/// Draws a list of entries from `top`; says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the list's place, its entries and the frame's state"
)]
fn list(
    ui: &Ui,
    id: Id,
    left: f32,
    inner: f32,
    top: f32,
    entries: &[Entry],
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let laid: Vec<Laid> = entries
        .iter()
        .map(|entry| lay(painter, entry, palette, words))
        .collect();
    let mut y = top;
    for (number, line) in lines(&laid, entries, inner).iter().enumerate() {
        if number > 0 {
            y += BETWEEN;
        }
        let mut tallest: f32 = 0.0;
        for (index, x) in line {
            let one = &laid[*index];
            let entry = &entries[*index];
            let baseline = y + one.above;
            tallest = tallest.max(one.above + one.below);
            let mut at = left + x;
            one.name.paint_on_baseline(painter, at, baseline);
            at += one.name.tabular_width(painter);
            if let Some(says) = entry.why.as_deref() {
                at += PARTS;
                let glyph = explain::glyph(size::CAPS);
                let caps = line_height(size::CAPS);
                let middle = baseline - baseline_in(Face::Semibold, size::CAPS, caps) + caps / 2.0;
                explain::show(
                    ui,
                    id.with(("why", *index)),
                    pos2(at, middle - glyph / 2.0),
                    size::CAPS,
                    &explain::Says::about(words, says, &entry.name),
                    palette,
                    &mut state.focus,
                );
                at += glyph;
            }
            at += PAIR;
            match &entry.value {
                Value::Rule { tone, word, .. } => {
                    let line = line_height(size::BODY);
                    let middle = baseline - baseline_in(Face::Body, size::BODY, line) + line / 2.0;
                    let colour = match tone {
                        RuleTone::Good => palette.good,
                        RuleTone::Warn => palette.warn,
                        RuleTone::Bad => palette.bad,
                    };
                    painter.circle_filled(pos2(at + DOT / 2.0, middle), DOT / 2.0, colour);
                    at += DOT + PARTS;
                    let mut texts = one.value.iter();
                    if word.is_some() {
                        if let Some(word) = texts.next() {
                            word.paint_on_baseline(painter, at, baseline);
                            at += word.tabular_width(painter) + PARTS;
                        }
                        if let Some(dot) = texts.next() {
                            dot.paint_on_baseline(painter, at, baseline);
                            at += dot.tabular_width(painter) + 5.0;
                        }
                    }
                    for text in texts {
                        text.paint_on_baseline(painter, at, baseline);
                    }
                }
                Value::Figure(_, Some(why)) => {
                    if let Some(text) = one.value.first() {
                        let line = line_height(size::NOTE);
                        hint::show(
                            ui,
                            id.with(("figure", *index)),
                            text,
                            at,
                            baseline,
                            line,
                            Some(why),
                            palette,
                            state,
                        );
                    }
                }
                Value::Unproven(_) => {
                    if let Some(text) = one.value.first() {
                        text.paint_on_baseline(painter, at, baseline);
                        at += text.tabular_width(painter) + PARTS;
                    }
                    if let Some(mark) = &one.mark {
                        mark.show(
                            ui,
                            id.with(("mark", *index)),
                            pos2(at, baseline - mark.baseline()),
                            palette,
                            state,
                        );
                    }
                }
                _ => {
                    for text in &one.value {
                        text.paint_on_baseline(painter, at, baseline);
                        at += text.tabular_width(painter);
                    }
                }
            }
        }
        y += tallest;
    }
    y - top
}

/// One strip: its ground and hairline, its heading where it has one, and
/// its entries. Says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the strip's place, what it holds and the frame's state"
)]
fn strip(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    heading: Option<(&str, Option<&str>)>,
    blocks: &[(Vec<Entry>, f32)],
    last: bool,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let ground = painter.add(egui::Shape::Noop);
    let inner = width - 2.0 * SIDE;
    let mut y = top + 1.0 + PAD_Y;
    if let Some((said, why)) = heading {
        // The heading, its parts on one baseline: a mark beside the words
        // stands on their baseline and reaches 0.64 px over them, which
        // makes the line that much taller (measured: 16.58 against 15.94).
        let small = line_height(size::SMALL);
        let text = Text::new(
            painter,
            &said.to_uppercase(),
            Face::Semibold,
            size::SMALL,
            SUB_SPACING,
            palette.ink_faint,
        );
        let ascent = text.baseline_in(small);
        let glyph = explain::glyph(size::SMALL);
        let above = if why.is_some() {
            ascent.max(glyph)
        } else {
            ascent
        };
        let baseline = y + above;
        text.paint_on_baseline(painter, left + SIDE, baseline);
        if let Some(says) = why {
            explain::show(
                ui,
                id.with("heading-why"),
                pos2(left + SIDE + text.width() + SPACE[3], baseline - glyph),
                size::SMALL,
                &explain::Says::about(words, says, said),
                palette,
                &mut state.focus,
            );
        }
        // 4 px under the heading.
        y += above + (small - ascent) + SPACE[1];
    }
    for (index, (entries, margin)) in blocks.iter().enumerate() {
        y += margin;
        y += list(
            ui,
            id.with(index),
            left + SIDE,
            inner,
            y,
            entries,
            palette,
            words,
            state,
        );
    }
    let bottom = y + PAD_Y;
    // Inside the card's frame, whose corner clips it at the foot.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the window's corner is a few points"
    )]
    let corner = if last {
        (look::RADIUS - 1.0).max(0.0) as u8
    } else {
        0
    };
    let band = crate::shell::snapped(
        ui,
        Rect::from_min_max(pos2(left, top), pos2(left + width, bottom)),
    );
    painter.set(
        ground,
        egui::Shape::rect_filled(
            band,
            CornerRadius {
                nw: 0,
                ne: 0,
                sw: corner,
                se: corner,
            },
            palette.bg_sunken,
        ),
    );
    painter.rect_filled(
        crate::shell::snapped(ui, Rect::from_min_size(pos2(left, top), vec2(width, 1.0))),
        0.0,
        palette.line_soft,
    );
    bottom - top
}

/// One entry of a plain strip: its name, the sentence behind the mark
/// beside the name, its value, and whether that is words - in the body
/// face - rather than an identifier in the mono face.
pub(crate) struct Plain<'a> {
    pub(crate) name: &'a str,
    pub(crate) why: Option<&'a str>,
    pub(crate) value: &'a str,
    pub(crate) words: bool,
}

/// A strip of looked-up facts of another card in the form of this one
/// (ADR-0092): a graphics unit's, not the last part of its card. Says
/// how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the strip's place, what it holds and the frame's state"
)]
pub(crate) fn plain(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    entries: &[Plain<'_>],
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let entries: Vec<Entry> = entries
        .iter()
        .map(|entry| {
            Entry::of(
                entry.name,
                entry.why.map(str::to_owned),
                if entry.words {
                    Value::Said(entry.value.to_owned())
                } else {
                    Value::Figure(entry.value.to_owned(), None)
                },
            )
        })
        .collect();
    strip(
        ui,
        id,
        left,
        width,
        top,
        None,
        &[(entries, 0.0)],
        false,
        palette,
        words,
        state,
    )
}

/// Draws the strip at the foot and the two under it from `top`; says how
/// tall they came out together.
#[expect(
    clippy::too_many_arguments,
    reason = "the strips' place, what they hold and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    seen: &Seen,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let smu: Vec<Entry> = seen.drawn.smu.iter().map(row_entry).collect();
    let telemetry: Vec<Entry> = seen
        .telemetry
        .iter()
        .map(|shown| {
            Entry::of(
                &shown.row.name,
                None,
                if shown.row.unproven {
                    Value::Unproven(shown.value.clone())
                } else {
                    Value::Figure(shown.value.clone(), None)
                },
            )
        })
        .collect();
    let regions: Vec<Entry> = telemetry_regions_of(seen.cpu.telemetry.as_ref(), words)
        .into_iter()
        .map(|region| {
            let mut entry = Entry::of(&region.guid, None, Value::Verdict(region.verdict));
            entry.guid = true;
            entry
        })
        .collect();
    let has_smu = !smu.is_empty();
    let has_telemetry = !telemetry.is_empty() || !regions.is_empty();
    let mut y = top;
    y += strip(
        ui,
        id.with("all"),
        left,
        width,
        y,
        None,
        &[(entries(seen, words), 0.0)],
        !has_smu && !has_telemetry,
        palette,
        words,
        state,
    );
    if has_smu {
        y += strip(
            ui,
            id.with("smu"),
            left,
            width,
            y,
            Some((words.smu_table(), None)),
            &[(smu, 0.0)],
            !has_telemetry,
            palette,
            words,
            state,
        );
    }
    if has_telemetry {
        let mut blocks = Vec::new();
        let first = telemetry.is_empty();
        if !telemetry.is_empty() {
            blocks.push((telemetry, 0.0));
        }
        if !regions.is_empty() {
            blocks.push((regions, if first { 0.0 } else { SPACE[1] }));
        }
        y += strip(
            ui,
            id.with("telemetry"),
            left,
            width,
            y,
            Some((words.telemetry_heading(), Some(words.telemetry_what()))),
            &blocks,
            true,
            palette,
            words,
            state,
        );
    }
    y - top
}
