// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The memory's card (F-035, ADR-0032), with the amounts under its figure
//! ([`amounts_of`]).
//!
//! The head leads to the memory's page and names the modules at its far end
//! (`memory_modules.rs`). Under it how much is in use, as a ring of the
//! three parts it is made of - in use, standby, free (ADR-0158) - with the
//! figure in its middle and the amounts under it, each part named beside
//! its colour; or the big reading it was, where the service reports no
//! total. And the programs that hold the most memory, the first five of the
//! list the window asks for every five seconds while the card is drawn
//! (ADR-0153).
//!
//! **Its width decides its form**, by the card's width inside its frame:
//! the ring over its parts and the
//! programs under both below 283 px; the ring beside its parts from 283 to
//! 350, the ring at 96 px and its figure at `size::GAUGE` under 320; and
//! from 350 the ring over its parts in a column of 172 px with the programs
//! beside it.

use egui::{CornerRadius, Id, Painter, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use hwcockpit_ipc::ValueQuality;

use crate::charts::ring::{Slice, Standing, ring_of};
use crate::charts::ring_chart;
use crate::components::clipped::Clipped;
use crate::components::hint;
use crate::components::program_list::{self, Said, Shown};
use crate::components::value_mark::ValueMark;
use crate::inventory::Programs;
use crate::look::{self, Palette, size};
use crate::memory_modules::memory_title_of;
use crate::quality::{figure_why, last_of};
use crate::shell::route::Page;
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

use super::figures::said;
use super::head::{self, Head};
use super::hero::{self, Hero};
use super::{Cx, MEMORY_LOAD, Overview, panel};

/// The memory's sensors the card reads.
const USED: &str = "memory/0/data/used";
const TOTAL: &str = "memory/0/data/total";
const STANDBY: &str = "memory/0/data/standby";

/// How many programs the card lists (`OVERVIEW_PROGRAMS`): the first five
/// of the ten the memory page asks for.
const OVERVIEW_PROGRAMS: usize = 5;

/// The widths the card changes its form at (`@container memory-card`).
const PAIRED_FROM: f32 = 283.0;
const FULL_RING_FROM: f32 = 320.0;
const BESIDE_FROM: f32 = 350.0;

/// The column the ring stands in beside the programs.
const RINGSIDE: f32 = 172.0;

/// The ring's size beside its parts on a card under 320 px.
const SMALL_RING: f32 = 96.0;

/// The widest the parts' column is beside the ring.
const PARTS_MOST: f32 = 280.0;

/// Under the memory's figure: "13,0 von 15,5 GiB" - the unit once where both
/// amounts read in it - and nothing where either is missing.
pub(crate) fn amounts_of(
    used: Option<f64>,
    total: Option<f64>,
    words: &dyn Words,
) -> Option<String> {
    let (used, total) = (used?, total?);
    let used_said = if words.unit("data", Some(used)) == words.unit("data", Some(total)) {
        words.reading(Some(used), "data")
    } else {
        said(Some(used), "data", words)
    };
    Some(words.memory_used_of(&used_said, &said(Some(total), "data", words)))
}

/// Whether the card is drawn at all: where the service reports the
/// machine's memory.
pub(crate) fn shown(cx: &Cx<'_>) -> bool {
    cx.look.place(MEMORY_LOAD).is_some()
}

/// What the card draws, worked out from the model.
struct Facts {
    title: Option<String>,
    load: Option<f64>,
    load_quality: Option<ValueQuality>,
    memory_of: Option<String>,
    ring: Vec<Slice>,
    programs: Shown,
    head: Said,
    scale: Option<Said>,
}

impl Facts {
    fn of(cx: &Cx<'_>, programs: (&Programs, bool), words: &dyn Words) -> Self {
        let look = &cx.look;
        let total = look.now(Some(TOTAL));
        let used = look.now(Some(USED));
        let modules = cx
            .model
            .info
            .as_ref()
            .map(|info| info.memory_modules.as_slice())
            .unwrap_or_default();
        Self {
            title: memory_title_of(modules, words),
            load: look.now(Some(MEMORY_LOAD)),
            load_quality: look.quality(Some(MEMORY_LOAD)).cloned(),
            memory_of: amounts_of(used, total, words),
            ring: ring_of(total, used, look.now(Some(STANDBY)), &cx.palette, words),
            programs: program_list::programs_shown(
                programs.0,
                programs.1,
                cx.model.connected,
                OVERVIEW_PROGRAMS,
                total,
                words,
            ),
            head: program_list::held_head(words),
            scale: program_list::held_scale(total, words),
        }
    }

    fn head<'a>(&'a self, words: &'a dyn Words) -> Head<'a> {
        Head {
            name: words.main_memory(),
            glyph: Some(Page::Memory.glyph()),
            page: Some(Page::Memory),
            aside: self.title.as_deref(),
            ..Head::default()
        }
    }

    fn hero<'a>(&'a self, words: &'a dyn Words) -> Hero<'a> {
        Hero {
            name: words.memory_physical(),
            value: self.load,
            kind: "load",
            note: self.memory_of.as_deref(),
            quality: self.load_quality.as_ref(),
            last: true,
        }
    }
}

/// The card's form at a width inside its frame.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Form {
    /// The programs beside the ring rather than under it.
    beside: bool,
    /// The ring beside its parts rather than over them.
    paired: bool,
    /// The ring's size and its figure's.
    ring: f32,
    figure: f32,
    /// The ring's column, and the programs' box.
    ringside: f32,
    held: f32,
}

impl Form {
    fn at(width: f32) -> Self {
        let beside = width >= BESIDE_FROM;
        let paired = (PAIRED_FROM..BESIDE_FROM).contains(&width);
        let small = (PAIRED_FROM..FULL_RING_FROM).contains(&width);
        Self {
            beside,
            paired,
            ring: if small { SMALL_RING } else { ring_chart::SIZE },
            figure: if small { size::GAUGE } else { size::BIG },
            ringside: if beside { RINGSIDE } else { width },
            held: if beside {
                width - RINGSIDE - 1.0
            } else {
                width
            },
        }
    }
}

/// The ring's side laid out: the dial and the parts, where each stands.
struct Ringside {
    height: f32,
    /// The dial's box, relative to the ring side's top left.
    dial: Rect,
    /// The parts' box (its content), relative to the same.
    parts: Rect,
}

/// The line of the dial's name, `size::CAPS` in the body's line.
fn caps_line() -> f32 {
    line_height(size::CAPS)
}

/// A part's row.
fn part_line() -> f32 {
    line_height(size::SMALL)
}

/// A part's row: one pixel more where its name carries a sentence, whose
/// dotted line stands under the words (measured on 2026-10-30: 16.938 px
/// for "Standby" between two of 15.938).
fn part_row(slice: &Slice) -> f32 {
    part_line() + if slice.why.is_some() { 1.0 } else { 0.0 }
}

fn parts_height(ring: &[Slice]) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "three parts at the most")]
    let gaps = ring.len().saturating_sub(1) as f32 * 3.0;
    ring.iter().map(part_row).sum::<f32>() + gaps
}

/// The dial and the parts, laid out as a pair.
fn ringside(painter: &Painter, facts: &Facts, form: Form, palette: &Palette) -> Ringside {
    let pad = look::SPACE[4];
    let side = look::SPACE[5];
    let note = facts.memory_of.as_ref().map_or(0.0, |note| {
        Text::new(
            painter,
            note,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        )
        .width()
    });
    let note_line = if facts.memory_of.is_some() {
        line_height(size::SMALL)
    } else {
        0.0
    };
    let gap = look::SPACE[1];
    let dial_content = caps_line() + gap + form.ring + gap + note_line;
    let parts = parts_height(&facts.ring);
    if form.paired {
        let dial_wide = 2.0 * side + form.ring.max(note);
        let dial_tall = pad + dial_content + side;
        let body_wide = (form.ringside - dial_wide).clamp(0.0, PARTS_MOST);
        let body_tall = pad + parts + side;
        let tall = dial_tall.max(body_tall);
        let dial = Rect::from_min_size(
            pos2(0.0, (tall - dial_tall) / 2.0),
            vec2(dial_wide, dial_tall),
        );
        let body_top = (tall - body_tall) / 2.0;
        let parts = Rect::from_min_size(
            pos2(dial_wide + look::SPACE[1], body_top + pad),
            vec2((body_wide - look::SPACE[1] - side).max(0.0), parts),
        );
        Ringside {
            height: tall,
            dial,
            parts,
        }
    } else {
        let dial_tall = pad + dial_content;
        let dial = Rect::from_min_size(pos2(0.0, 0.0), vec2(form.ringside, dial_tall));
        let parts = Rect::from_min_size(
            pos2(side, dial_tall + pad),
            vec2((form.ringside - 2.0 * side).max(0.0), parts),
        );
        Ringside {
            height: dial_tall + pad + parts.height() + side,
            dial,
            parts,
        }
    }
}

/// How tall the programs' box is, its padding included.
fn held_height(
    painter: &Painter,
    facts: &Facts,
    form: Form,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let side = look::SPACE[5];
    look::SPACE[4]
        + program_list::height(
            painter,
            form.held - 2.0 * side,
            &facts.programs,
            Some(&facts.head),
            facts.scale.as_ref(),
            palette,
            words,
        )
        + side
}

/// How tall everything under the head comes out.
fn body_height(
    painter: &Painter,
    inner: f32,
    facts: &Facts,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let form = Form::at(inner);
    let ring = if facts.ring.is_empty() {
        hero::height(painter, &facts.hero(words), now, palette, words)
    } else {
        ringside(painter, facts, form, palette).height
    };
    let held = held_height(painter, facts, form, palette, words);
    if form.beside {
        ring.max(held)
    } else {
        ring + 1.0 + held
    }
}

/// How tall the card comes out at `width`, its frame included.
pub(crate) fn height(ui: &Ui, width: f32, cx: &Cx<'_>, _overview: &Overview) -> f32 {
    let speech = cx.words();
    let words: &dyn Words = &*speech;
    let facts = Facts::of(cx, cx.state.inventory.programs_seen(), words);
    let painter = ui.painter();
    let inner = width - 2.0;
    2.0 + head::height(painter, inner, &facts.head(words), &cx.palette)
        + body_height(painter, inner, &facts, cx.now, &cx.palette, words)
}

/// Draws the card in `rect`, which may be taller than it needs: its row's
/// height. Reads the programs, which keeps their clock running while the
/// card is drawn.
pub(crate) fn show(ui: &Ui, rect: Rect, cx: &mut Cx<'_>, _overview: &mut Overview) {
    let speech = cx.words();
    let words: &dyn Words = &*speech;
    let turn = cx.turn();
    let state = &mut *cx.state;
    let programs = state.inventory.programs(turn, &mut state.requests);
    let programs = (programs.0.clone(), programs.1);
    let facts = Facts::of(cx, (&programs.0, programs.1), words);
    let palette = cx.palette;
    let id = Id::NULL.with("overview-memory");
    let inner = panel(ui, rect, &palette);
    let placed = head::show(ui, id, inner, &facts.head(words), &palette, cx.state);
    let top = inner.min.y + placed.height;
    let painter = ui.painter();
    let form = Form::at(inner.width());
    let ring_tall = if facts.ring.is_empty() {
        hero::show(
            ui,
            id.with("hero"),
            Rect::from_min_max(
                pos2(inner.min.x, top),
                pos2(inner.min.x + form.ringside, inner.max.y),
            ),
            &facts.hero(words),
            cx.now,
            &palette,
            words,
            cx.state,
        )
    } else {
        let laid = ringside(painter, &facts, form, &palette);
        let origin = pos2(inner.min.x, top);
        dial(
            ui,
            id,
            laid.dial.translate(origin.to_vec2()),
            &facts,
            form,
            cx,
            words,
        );
        parts(
            ui,
            id,
            laid.parts.translate(origin.to_vec2()),
            &facts.ring,
            &palette,
            cx,
        );
        laid.height
    };
    let side = look::SPACE[5];
    let held = if form.beside {
        let x = inner.min.x + form.ringside;
        let rule = Rect::from_min_max(pos2(x, top), pos2(x + 1.0, inner.max.y));
        painter.rect_filled(snapped(ui, rule), CornerRadius::ZERO, palette.line_soft);
        Rect::from_min_max(pos2(x + 1.0, top), inner.max)
    } else {
        let y = top + ring_tall;
        let rule = Rect::from_min_size(pos2(inner.min.x, y), vec2(inner.width(), 1.0));
        painter.rect_filled(snapped(ui, rule), CornerRadius::ZERO, palette.line_soft);
        Rect::from_min_max(pos2(inner.min.x, y + 1.0), inner.max)
    };
    #[cfg(test)]
    #[cfg(feature = "mock")]
    if !facts.ring.is_empty() {
        let laid = ringside(painter, &facts, form, &palette);
        let origin = pos2(inner.min.x, top).to_vec2();
        super::noted::with(|noted| {
            noted.memory = Some(super::noted::Memory {
                width: inner.width(),
                dial: laid.dial.translate(origin),
                parts: laid.parts.translate(origin),
                ringside: Rect::from_min_size(
                    pos2(inner.min.x, top),
                    vec2(form.ringside, ring_tall),
                ),
                programs: held,
                ring: form.ring,
                figure: form.figure,
            });
        });
    }
    program_list::show(
        ui,
        id.with("programs"),
        Rect::from_min_max(
            pos2(held.min.x + side, held.min.y + look::SPACE[4]),
            pos2(held.max.x - side, held.max.y),
        ),
        &facts.programs,
        Some(&facts.head),
        facts.scale.as_ref(),
        &palette,
        words,
        cx.state,
    );
}

/// The dial: its name, the ring with the figure in its middle, and the
/// amounts under it.
fn dial(
    ui: &Ui,
    id: Id,
    rect: Rect,
    facts: &Facts,
    form: Form,
    cx: &mut Cx<'_>,
    words: &dyn Words,
) {
    let painter = ui.painter();
    let palette = cx.palette;
    let side = look::SPACE[5];
    let gap = look::SPACE[1];
    let mut y = rect.min.y + look::SPACE[4];
    // At `size::CAPS`, not the small size of the other labels.
    let name = Text::new(
        painter,
        &words.memory_physical().to_uppercase(),
        Face::Semibold,
        size::CAPS,
        0.08 * size::CAPS,
        palette.ink_faint,
    );
    name.paint_in_line(painter, pos2(rect.min.x + side, y), caps_line());
    y += caps_line() + gap;
    let centre = pos2(rect.center().x, y + form.ring / 2.0);
    ring_chart::paint(painter, centre, form.ring, &facts.ring, &palette);
    // The figure in the middle: this cycle's load or the last value of a
    // stale one, the unit beside it after a blank, and a
    // stale value's mark.
    let shown = facts.load.or_else(|| last_of(facts.load_quality.as_ref()));
    let line = (form.figure * 1.05 * 64.0).floor() / 64.0;
    let figure = Text::new(
        painter,
        &words.reading(shown, "load"),
        Face::Mono,
        form.figure,
        0.0,
        palette.ink,
    );
    // The blank between the figure and its unit, in the figure's face:
    // measured on 2026-10-30 as 7.969
    // px at `size::GAUGE`, 0.46875 em.
    let blank = form.figure * 0.468_75;
    let si = Text::new(
        painter,
        &words.unit("load", shown),
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    let mark = ValueMark::new(
        painter,
        None,
        facts.load_quality.as_ref(),
        false,
        cx.now,
        true,
        &palette,
        words,
    );
    let mut wide = figure.width() + blank + look::SPACE[1] + si.width();
    if let Some(mark) = &mark {
        wide += blank + mark.width();
    }
    let left = centre.x - wide / 2.0;
    let baseline = centre.y - line / 2.0 + figure.baseline_in(line);
    let why = figure_why(None, facts.load_quality.as_ref(), cx.now, words);
    hint::show(
        ui,
        id.with("figure"),
        &figure,
        left,
        baseline,
        line,
        why.as_deref(),
        &palette,
        cx.state,
    );
    let si_x = left + figure.width() + blank + look::SPACE[1];
    si.paint_on_baseline(painter, si_x, baseline);
    if let Some(mark) = &mark {
        let x = si_x + si.width() + blank;
        mark.show(
            ui,
            id.with("mark"),
            pos2(x, baseline - mark.baseline()),
            &palette,
            cx.state,
        );
    }
    y += form.ring + gap;
    if let Some(note) = &facts.memory_of {
        let text = Text::new(
            painter,
            note,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        );
        text.paint_in_line(
            painter,
            pos2(rect.center().x - text.width() / 2.0, y),
            line_height(size::SMALL),
        );
    }
}

/// What each arc is, named beside its colour.
fn parts(ui: &Ui, id: Id, rect: Rect, ring: &[Slice], palette: &Palette, cx: &mut Cx<'_>) {
    let painter = ui.painter();
    let line = part_line();
    let mut y = rect.min.y;
    for slice in ring {
        let row = part_row(slice);
        let swatch = Rect::from_min_size(pos2(rect.min.x, y + (row - 9.0) / 2.0), vec2(9.0, 9.0));
        let swatch = snapped(ui, swatch);
        painter.rect_filled(swatch, CornerRadius::same(2), slice.swatch(palette));
        if slice.standing == Some(Standing::Empty) {
            painter.rect_stroke(
                swatch,
                CornerRadius::same(2),
                Stroke::new(1.0, crate::charts::ring::hairline(palette)),
                StrokeKind::Outside,
            );
        }
        let figure = Text::new(
            painter,
            &slice.figure,
            Face::Mono,
            size::SMALL,
            0.0,
            palette.ink,
        );
        let name_x = rect.min.x + 9.0 + 7.0;
        let room = (rect.max.x - figure.width() - 7.0 - name_x).max(0.0);
        let name = Clipped::new(
            painter,
            &slice.name,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_dim,
            room,
        );
        let baseline = y + name.text.baseline_in(line);
        if slice.why.is_some() && !name.cut {
            hint::show(
                ui,
                id.with(("part", slice.key)),
                &name.text,
                name_x,
                baseline,
                line,
                slice.why.as_deref(),
                palette,
                cx.state,
            );
        } else {
            name.show(
                ui,
                id.with(("part", slice.key)),
                name_x,
                baseline,
                line,
                palette,
                cx.state,
            );
        }
        figure.paint_in_line(
            painter,
            pos2(rect.max.x - figure.width(), y + (row - line) / 2.0),
            line,
        );
        y += row + 3.0;
    }
}

#[cfg(test)]
mod tests {
    //! The amounts under the memory's figure.

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;

    #[test]
    fn the_amounts_under_the_memory_s_figure() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        assert_eq!(
            amounts_of(Some(13.0 * GIB), Some(15.5 * GIB), &*speech).as_deref(),
            Some("13,0 von 15,5 GiB")
        );
        assert_eq!(
            amounts_of(Some(512.0 * MIB), Some(15.5 * GIB), &*speech).as_deref(),
            Some("512 MiB von 15,5 GiB")
        );
        assert_eq!(amounts_of(None, Some(15.5 * GIB), &*speech), None);
        assert_eq!(amounts_of(Some(13.0 * GIB), None, &*speech), None);
    }

    #[test]
    fn the_card_changes_its_form_with_its_width() {
        let wide = Form::at(440.5);
        assert!(wide.beside && !wide.paired);
        assert!((wide.ringside - 172.0).abs() < f32::EPSILON);
        let third = Form::at(320.67);
        assert!(third.paired && !third.beside);
        assert!((third.ring - 132.0).abs() < f32::EPSILON);
        let small = Form::at(300.0);
        assert!((small.ring - 96.0).abs() < f32::EPSILON);
        let narrow = Form::at(260.0);
        assert!(!narrow.paired && !narrow.beside);
    }
}
