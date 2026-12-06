// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The processor's particulars: a badge in the card's head and the sheet it
//! opens (ADR-0285).
//!
//! **The badge** stands first after the name, a word in a frame like the
//! others and the one of them that is pressed: the second ink in an edge of
//! `line`, the first ink in an edge of the accent under the pointer and
//! while its sheet stands. A stop for Tab; a press, Enter or Space opens the
//! sheet, the same closes it.
//!
//! **The sheet** is the second kind the window has, beside the
//! explanation's (`components/explain.rs`), and stands, is dismissed and is
//! told to a screen reader as that one is: under the badge, 6 px away,
//! flipped above and moved along where the window ends, on `bg_panel` with
//! `shadow_pop`; it stays until a press beside it, Escape or the badge
//! again, and holds the keyboard meanwhile. It is as wide as what it holds:
//! up to three groups side by side with a hairline between them - the
//! processor, its clock and build, its caches -, each a heading and entries
//! of a name and a value, and under them the instruction sets as marks in a
//! row that wraps. Where the window is too narrow for the groups side by
//! side they stand under each other, and where it is too low the sheet
//! scrolls. A value can be selected with a drag and copied.
//!
//! **What it holds** is what the service says the machine says (ADR-0285): an
//! entry whose particular is absent is not drawn, a group without entries
//! neither. The clock and the voltage are the page's own readings (E2), live
//! while the sheet stands: the clock of the row of readings, the voltage of the
//! strip at the foot, under its name there.

use egui::{CursorIcon, Id, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::Seen;
use crate::components::explain::{self, Align};
use crate::components::tag::Tag;
use crate::cores::core_classes;
use crate::look::{self, Palette, SPACE, size};
use crate::processor::{said, voltage_words_of};
use crate::shell::access::Told;
use crate::shell::focus::Ring;
use crate::shell::scroll::{self, Axis, Scroller};
use crate::shell::text::{Face, Text, line_height};
use crate::shell::{State, layer, radius, shadow};
use crate::words::Words;

/// How far the sheet keeps from the window's sides.
const MARGIN: f32 = 16.0;

/// Its edge, its padding above and below and beside a group.
const EDGE: f32 = 1.0;
const PAD_Y: f32 = SPACE[4];
const PAD_X: f32 = SPACE[6];

/// Under a heading, between a name and its value at the least, and between
/// the marks of the instruction sets along their row and between its lines.
const UNDER_HEADING: f32 = SPACE[1];
const PAIR: f32 = SPACE[7];
const BETWEEN_MARKS: f32 = SPACE[1];

/// A group's least width, so that a short one does not stand as a sliver.
const GROUP_LEAST: f32 = 150.0;

/// How far apart a heading's letters stand: 0.06 em at `size::SMALL`.
const HEADING_SPACING: f32 = 0.06 * size::SMALL;

/// One group of the sheet: its heading and its entries, name and value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Group {
    pub(super) heading: String,
    pub(super) entries: Vec<(String, String)>,
}

/// What the sheet holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Held {
    /// The groups that have an entry, in their order.
    pub(super) groups: Vec<Group>,
    /// The instruction sets by their names.
    pub(super) sets: Vec<String>,
}

/// A slug as a name: `meteor_lake` is "Meteor Lake".
fn named(slug: &str) -> String {
    slug.split(['_', '-'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut letters = part.chars();
            letters.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(letters).collect()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// An instruction set by the name it is known by; a code this build does
/// not know stands as it came.
fn set_name(slug: &str) -> String {
    match slug {
        "mmx" => "MMX",
        "sse" => "SSE",
        "sse2" => "SSE2",
        "sse3" => "SSE3",
        "ssse3" => "SSSE3",
        "sse4_1" => "SSE4.1",
        "sse4_2" => "SSE4.2",
        "sse4a" => "SSE4A",
        "x86_64" => "x86-64",
        "aes" => "AES",
        "avx" => "AVX",
        "avx2" => "AVX2",
        "avx512f" => "AVX-512F",
        "fma3" => "FMA3",
        "sha" => "SHA",
        other => other,
    }
    .to_owned()
}

/// A cache's size in whole units: mebibytes where it is a whole number of
/// them, else kibibytes.
fn size_of(bytes: u32) -> String {
    const KIB: u32 = 1 << 10;
    const MIB: u32 = 1 << 20;
    if bytes >= MIB && bytes.is_multiple_of(MIB) {
        format!("{} MiB", bytes / MIB)
    } else {
        format!("{} KiB", bytes / KIB)
    }
}

/// How many cores the processor has: one per core in every list the service
/// fills - the temperatures' is empty on AMD, which reads none per core, and
/// the loads', the clocks' and the ranks' are one per core there all the
/// same.
pub(super) fn cores_of(cpu: &hwcockpit_ipc::ProcessorInfo) -> usize {
    cpu.cores
        .len()
        .max(cpu.loads.len())
        .max(cpu.clocks.len())
        .max(cpu.core_classes.len())
}

/// One entry: a name and its value.
fn entry(name: &str, value: String) -> (String, String) {
    (name.to_owned(), value)
}

/// The processor's group: what it is called and where it sits.
fn processor_of(seen: &Seen, words: &dyn Words) -> Vec<(String, String)> {
    let cpu = &seen.cpu;
    let particulars = cpu.particulars.as_ref();
    let mut entries = Vec::new();
    let code_name = cpu
        .smu
        .as_ref()
        .and_then(|smu| smu.code_name.as_deref())
        .or_else(|| {
            cpu.telemetry
                .as_ref()
                .and_then(|telemetry| telemetry.family.as_deref())
        });
    if let Some(slug) = code_name {
        entries.push(entry(words.particulars_code_name(), named(slug)));
    }
    if let Some(socket) = particulars.and_then(|said| said.socket.as_deref()) {
        entries.push(entry(words.particulars_socket(), socket.to_owned()));
    }
    if let Some(watts) = cpu.power_info.and_then(|info| info.design_watts) {
        entries.push(entry(
            words.design_power(),
            said(Some(f64::from(watts)), "power", words),
        ));
    }
    entries.push(entry(
        words.particulars_family(),
        format!("{:X}h", cpu.family),
    ));
    entries.push(entry(
        words.particulars_model(),
        format!("{:X}h", cpu.model),
    ));
    if let Some(said) = particulars {
        entries.push(entry(
            words.particulars_stepping(),
            said.stepping.to_string(),
        ));
    }
    entries
}

/// Its clock and build: the page's two readings (ADR-0285), then the cores, how
/// many of each rank where they are ranked, and the threads.
fn build_of(seen: &Seen, words: &dyn Words) -> Vec<(String, String)> {
    let cpu = &seen.cpu;
    let mut entries = Vec::new();
    if let Some(key) = seen
        .drawn
        .keys
        .iter()
        .find(|key| key.key == "clock" && key.blank.is_none())
    {
        entries.push(entry(
            &key.label,
            format!("{} {}", key.figure, key.si).trim().to_owned(),
        ));
    }
    if !cpu.voltages.is_empty() {
        let (name, _) = voltage_words_of(cpu, words);
        entries.push(entry(&name, said(seen.drawn.volts, "voltage", words)));
    }
    let cores = cores_of(cpu);
    if cores > 0 {
        entries.push(entry(words.cpu_cores(), cores.to_string()));
        // In the order the ranks first stand in (ADR-0050).
        let mut ranks: Vec<(String, usize)> = Vec::new();
        for class in core_classes(&cpu.core_classes, &cpu.vendor, words)
            .into_iter()
            .flatten()
        {
            match ranks.iter_mut().find(|(badge, _)| *badge == class.badge) {
                Some((_, count)) => *count += 1,
                None => ranks.push((class.badge, 1)),
            }
        }
        for (badge, count) in ranks {
            entries.push((format!("– {badge}"), count.to_string()));
        }
    }
    if let Some(threads) = cpu.particulars.as_ref().and_then(|said| said.threads) {
        entries.push(entry(words.particulars_threads(), threads.to_string()));
    }
    entries
}

/// Its caches, one entry per level, kind and size.
fn caches_of(seen: &Seen, words: &dyn Words) -> Vec<(String, String)> {
    seen.cpu.particulars.as_ref().map_or_else(Vec::new, |said| {
        said.caches
            .iter()
            .map(|cache| {
                let mut value = format!("{} × {}", cache.count, size_of(cache.bytes));
                if let Some(ways) =
                    words.particulars_cache_ways(cache.ways, cache.fully_associative)
                {
                    value.push_str(" · ");
                    value.push_str(&ways);
                }
                (
                    words.particulars_cache_name(cache.level, &cache.kind),
                    value,
                )
            })
            .collect()
    })
}

/// What the sheet holds of `seen` (ADR-0285).
pub(super) fn held_of(seen: &Seen, words: &dyn Words) -> Held {
    let groups = [
        (words.particulars_processor(), processor_of(seen, words)),
        (words.particulars_build(), build_of(seen, words)),
        (words.particulars_cache(), caches_of(seen, words)),
    ]
    .into_iter()
    .filter(|(_, entries)| !entries.is_empty())
    .map(|(heading, entries)| Group {
        heading: heading.to_owned(),
        entries,
    })
    .collect();
    Held {
        groups,
        sets: seen.cpu.particulars.as_ref().map_or_else(Vec::new, |said| {
            said.instruction_sets
                .iter()
                .map(|slug| set_name(slug))
                .collect()
        }),
    }
}

/// The badge as the head measures it: its word in the frame it stands in
/// at rest.
pub(super) fn badge(painter: &egui::Painter, palette: &Palette, words: &dyn Words) -> Tag {
    Tag::new(painter, words.particulars(), palette.ink_dim, palette.line)
}

/// Draws the badge with its top left at `at` and, while it stands, its
/// sheet; says the badge's box.
pub(super) fn show(
    ui: &Ui,
    id: Id,
    at: Pos2,
    seen: &Seen,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> Rect {
    let quiet = badge(ui.painter(), palette, words);
    let rect = Rect::from_min_size(at, vec2(quiet.width(), quiet.height()));
    // The pointer finds it in a box as tall as the window's targets.
    let reach = ((look::TARGET - rect.height()) / 2.0).max(0.0);
    let target = rect.expand2(vec2(0.0, reach));
    let response = ui
        .interact(target, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    state.focus.stop(ui, &response, Ring::around(rect, 3.0));
    Told::button(words.particulars_open())
        .expanded(state.focus.sheet(id))
        .popup(egui::accesskit::HasPopup::Dialog)
        .on(ui, &response);
    // A picture's sheet, opened by the badge that is named so.
    if state.focus.sheet_wanted.as_deref() == Some(words.particulars_open()) {
        state.focus.sheet_wanted = None;
        state.focus.open_sheet(ui, id);
    }
    let mut open = state.focus.sheet(id);
    if crate::shell::focus::activated(ui, &response, false) {
        if open {
            state.focus.close_sheet(ui, true);
            open = false;
        } else {
            state.focus.open_sheet(ui, id);
            open = true;
        }
    }
    if response.hovered() || open {
        Tag::new(
            ui.painter(),
            words.particulars(),
            palette.ink,
            palette.accent,
        )
        .paint(ui.painter(), at);
    } else {
        quiet.paint(ui.painter(), at);
    }
    if open {
        let ringed = state.focus.visible(true);
        let held = held_of(seen, words);
        let sheet = sheet(ui, id, rect, &held, palette, words, ringed, state);
        // Dismissed by Escape, the keyboard back on the badge; by a press
        // beside it and beside the badge, which goes on to what it was on.
        let beside = ui.input(|input| {
            input.pointer.primary_pressed()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|at| !sheet.contains(at) && !target.contains(at))
        });
        if state.focus.escaped() {
            state.focus.close_sheet(ui, true);
        } else if beside {
            state.focus.close_sheet(ui, false);
        } else {
            // Nothing in it to walk to: Tab stays.
            let _ = state.focus.take_step();
        }
    }
    rect
}

/// One group laid out: its heading, its entries' names and values, how wide
/// it wants to be.
struct Laid {
    heading: Text,
    entries: Vec<(Text, Text, String)>,
    wants: f32,
}

/// The height of a heading's line and of an entry's.
fn heading_line() -> f32 {
    line_height(size::SMALL)
}

fn entry_line() -> f32 {
    line_height(size::BODY)
}

impl Laid {
    fn of(painter: &egui::Painter, group: &Group, palette: &Palette) -> Self {
        let heading = Text::new(
            painter,
            &group.heading.to_uppercase(),
            Face::Semibold,
            size::SMALL,
            HEADING_SPACING,
            palette.ink_faint,
        );
        let entries: Vec<(Text, Text, String)> = group
            .entries
            .iter()
            .map(|(name, value)| {
                (
                    Text::new(painter, name, Face::Body, size::BODY, 0.0, palette.ink_dim),
                    Text::new(painter, value, Face::Mono, size::NOTE, 0.0, palette.ink),
                    format!("{name}: {value}"),
                )
            })
            .collect();
        let wants = entries
            .iter()
            .map(|(name, value, _)| name.width() + PAIR + value.tabular_width(painter))
            .fold(heading.width(), f32::max)
            .max(GROUP_LEAST);
        Self {
            heading,
            entries,
            wants,
        }
    }

    /// How tall it is: its heading, the gap under it and its entries.
    #[expect(clippy::cast_precision_loss, reason = "a handful of entries")]
    fn height(&self) -> f32 {
        heading_line() + UNDER_HEADING + entry_line() * self.entries.len() as f32
    }
}

/// The instruction sets' marks broken into lines within `inner`: each with
/// the x it stands at.
fn mark_lines(marks: &[Tag], inner: f32) -> Vec<Vec<(usize, f32)>> {
    let mut lines: Vec<Vec<(usize, f32)>> = Vec::new();
    let mut x = 0.0;
    for (index, mark) in marks.iter().enumerate() {
        let fits = lines
            .last()
            .is_some_and(|line| !line.is_empty() && x + BETWEEN_MARKS + mark.width() <= inner);
        if fits {
            x += BETWEEN_MARKS;
            if let Some(line) = lines.last_mut() {
                line.push((index, x));
            }
        } else {
            x = 0.0;
            lines.push(vec![(index, 0.0)]);
        }
        x += mark.width();
    }
    lines
}

/// Draws the sheet over the window, ringed where the keyboard reached it,
/// and says where it stands.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the badge, what the sheet holds, how it stands and the frame's state"
)]
fn sheet(
    ui: &Ui,
    id: Id,
    badge: Rect,
    held: &Held,
    palette: &Palette,
    words: &dyn Words,
    ringed: bool,
    state: &mut State,
) -> Rect {
    let screen = ui.ctx().content_rect();
    let measure = ui.painter().clone();
    let most = screen.width() - 2.0 * MARGIN;
    let groups: Vec<Laid> = held
        .groups
        .iter()
        .map(|group| Laid::of(&measure, group, palette))
        .collect();
    let marks: Vec<Tag> = held
        .sets
        .iter()
        .map(|set| Tag::plain(&measure, set, palette))
        .collect();

    // Side by side where the window has the room, each group as wide as it
    // wants and a hairline between two; else under each other.
    #[expect(clippy::cast_precision_loss, reason = "three groups at most")]
    let count = groups.len() as f32;
    let beside_width = groups
        .iter()
        .map(|group| group.wants + 2.0 * PAD_X)
        .sum::<f32>()
        + (count - 1.0).max(0.0) * EDGE
        + 2.0 * EDGE;
    let beside = beside_width <= most;
    let width = if beside {
        beside_width
    } else {
        (groups.iter().map(|group| group.wants).fold(0.0, f32::max) + 2.0 * (PAD_X + EDGE))
            .min(most)
    }
    .max((GROUP_LEAST + 2.0 * (PAD_X + EDGE)).min(most));
    let inner = width - 2.0 * (PAD_X + EDGE);

    // The heights: the groups, then the instruction sets under a hairline.
    let groups_height = if beside {
        groups.iter().map(Laid::height).fold(0.0, f32::max)
    } else {
        let gaps = (count - 1.0).max(0.0) * PAD_Y;
        groups.iter().map(Laid::height).sum::<f32>() + gaps
    };
    let lines = mark_lines(&marks, inner);
    let mark_height = marks.first().map_or(0.0, Tag::height);
    #[expect(clippy::cast_precision_loss, reason = "a few lines of marks")]
    let sets_height = if marks.is_empty() {
        0.0
    } else {
        EDGE + PAD_Y
            + heading_line()
            + UNDER_HEADING
            + mark_height * lines.len() as f32
            + BETWEEN_MARKS * (lines.len() as f32 - 1.0).max(0.0)
            + PAD_Y
    };
    let groups_part = if groups.is_empty() {
        0.0
    } else {
        PAD_Y + groups_height + PAD_Y
    };
    let whole = 2.0 * EDGE + groups_part + sets_height;
    let height = whole.min(screen.height() - 2.0 * MARGIN);
    // Along the badge inside the window less its margin on either side.
    let within = Rect::from_min_max(
        pos2(screen.min.x + MARGIN, screen.min.y),
        pos2(screen.max.x - MARGIN, screen.max.y),
    );
    let rect = explain::placed(within, badge, vec2(width, height), Align::Start);

    let sheet = layer(ui, "particulars sheet", Order::Foreground, rect);
    // The pointer finds the sheet and nothing under it.
    let ground = sheet.interact(rect, id.with("sheet"), Sense::click());
    crate::shell::access::ground(&ground);
    Told::new(egui::Role::Dialog)
        .named(words.particulars())
        .layer(&sheet);
    let painter = sheet.painter();
    shadow(painter, rect, look::RADIUS, &palette.shadow_pop);
    painter.rect_filled(rect, radius(look::RADIUS), palette.bg_panel);
    painter.rect_stroke(
        rect,
        radius(look::RADIUS),
        Stroke::new(EDGE, palette.line),
        StrokeKind::Inside,
    );

    // What it holds scrolls inside its edge where the window is too low.
    let view = rect.shrink(EDGE);
    let scroller = Scroller::kept(
        &sheet,
        id.with("sheet scrolled"),
        view,
        whole - 2.0 * EDGE,
        Axis::Down,
        &mut state.focus,
    );
    let inside = scroll::inside(&sheet, id.with("sheet words"), view);
    let painter = inside.painter();
    let top = view.min.y - scroller.offset();

    // One group from its top left, `wide` between its paddings.
    let group_at = |group: &Laid, number: usize, left: f32, top: f32, wide: f32| {
        let small = heading_line();
        group.heading.paint_in_line(painter, pos2(left, top), small);
        let mut y = top + small + UNDER_HEADING;
        let line = entry_line();
        let note = line_height(size::NOTE);
        for (index, (name, value, told)) in group.entries.iter().enumerate() {
            name.paint_in_line(painter, pos2(left, y), line);
            // The value at the group's far side, on the name's baseline,
            // selectable.
            let value_width = value.tabular_width(painter);
            let at = pos2(
                left + wide - value_width,
                y + name.baseline_in(line) - value.baseline_in(note),
            );
            let response = inside
                .interact(
                    Rect::from_min_size(at, vec2(value_width, note)),
                    id.with(("value", number, index)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::Text);
            // Name and value read as one line of text.
            Told::new(egui::Role::Label)
                .value(told)
                .on(&inside, &response);
            value.paint_selectable(&inside, &response, at, note);
            y += line;
        }
    };

    let mut y = top;
    if !groups.is_empty() {
        y += PAD_Y;
        if beside {
            let mut x = view.min.x;
            for (number, group) in groups.iter().enumerate() {
                if number > 0 {
                    painter.rect_filled(
                        crate::shell::snapped(
                            &inside,
                            Rect::from_min_size(pos2(x, top), vec2(EDGE, groups_part)),
                        ),
                        0.0,
                        palette.line_soft,
                    );
                    x += EDGE;
                }
                group_at(group, number, x + PAD_X, y, group.wants);
                x += group.wants + 2.0 * PAD_X;
            }
            y += groups_height;
        } else {
            for (number, group) in groups.iter().enumerate() {
                if number > 0 {
                    y += PAD_Y;
                }
                group_at(group, number, view.min.x + PAD_X, y, inner);
                y += group.height();
            }
        }
        y += PAD_Y;
    }
    if !marks.is_empty() {
        if !groups.is_empty() {
            painter.rect_filled(
                crate::shell::snapped(
                    &inside,
                    Rect::from_min_size(pos2(view.min.x, y), vec2(view.width(), EDGE)),
                ),
                0.0,
                palette.line_soft,
            );
        }
        y += EDGE + PAD_Y;
        let left = view.min.x + PAD_X;
        let heading = Text::new(
            painter,
            &words.particulars_instructions().to_uppercase(),
            Face::Semibold,
            size::SMALL,
            HEADING_SPACING,
            palette.ink_faint,
        );
        heading.paint_in_line(painter, pos2(left, y), heading_line());
        y += heading_line() + UNDER_HEADING;
        for (number, line) in lines.iter().enumerate() {
            if number > 0 {
                y += BETWEEN_MARKS;
            }
            for (index, x) in line {
                if let Some(mark) = marks.get(*index) {
                    mark.paint(painter, pos2(left + x, y));
                }
            }
            y += mark_height;
        }
    }
    let _ = scroller.end(&inside, palette, &mut state.focus);
    if ringed {
        // The focus ring: 2 px of the accent, 2 px outside the edge - on
        // the sheet's layer, past the clip of its box.
        ui.ctx().layer_painter(sheet.layer_id()).rect_stroke(
            rect.expand(2.0),
            radius(look::RADIUS + 2.0),
            Stroke::new(2.0, palette.focus()),
            StrokeKind::Outside,
        );
    }
    rect
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slug_is_said_as_a_name() {
        assert_eq!(named("matisse"), "Matisse");
        assert_eq!(named("meteor_lake"), "Meteor Lake");
        assert_eq!(named(""), "");
    }

    #[test]
    fn a_cache_s_size_is_said_in_whole_units() {
        assert_eq!(size_of(32 << 10), "32 KiB");
        assert_eq!(size_of(512 << 10), "512 KiB");
        assert_eq!(size_of(16 << 20), "16 MiB");
        assert_eq!(size_of(1280 << 10), "1280 KiB", "no made-up fraction");
    }

    #[test]
    fn an_instruction_set_this_build_does_not_know_stands_as_it_came() {
        assert_eq!(set_name("sse4_1"), "SSE4.1");
        assert_eq!(set_name("x86_64"), "x86-64");
        assert_eq!(set_name("avx10"), "avx10");
    }
}
