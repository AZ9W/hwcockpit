// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The occupancy of one band, as the drawings have it
//! (`04-design/mockups/wireless-scanner.html`, variant A).
//!
//! Frequency across the width, signal up the side, and every network a
//! shape **as wide as its channel actually is** - which is why the width
//! is read out of the beacon's elements (`hwcockpit_platform::wireless`),
//! HT, VHT, HE and EHT Operation, and why a network whose elements name
//! none is drawn as a mark at its frequency instead of a width that was
//! guessed.
//!
//! **No colour tells anything here.** The accent is for operation and the
//! status colours are reserved (`04-design/mockups/STYLE.md`), and a
//! network is none of the five things a series colour names. This
//! machine's own connection is told from the rest by being filled and
//! drawn with a heavier line, the others by their outline alone - which
//! also holds in a contrast theme, where the fill goes and the weight
//! stays.
//!
//! The scale is the band's whole range and -30 to -95 dBm, fixed, so that
//! two searches of the same band can be held against each other.

use egui::{Rect, Shape, Stroke, Ui, pos2};
use hwcockpit_ui_core::wireless::{Band, Network, STRONGEST_DBM, Search, WEAKEST_DBM, spans};

use crate::look::{self, Palette, SPACE, size};
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

/// What this picture shows beyond the band itself: whether the legend
/// stands at its end - it stands once for the whole row - and which
/// network is picked, if any.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Showing<'a> {
    pub(crate) picked: Option<usize>,
    /// Which key each network takes, by where it stands in the search's
    /// own list (`Search::keys`, ADR-0282).
    pub(crate) keys: &'a [usize],
}

/// The room the left gutter takes for the signal's figures.
const GUTTER: f32 = 34.0;

/// The room under the picture for the channels' numbers.
const FEET: f32 = 15.0;

/// The dash and the gap of an upright grid line, in pixels.
const DASH: f32 = 2.0;
const GAP: f32 = 4.0;

/// How close two upright grid lines may stand before the grid is
/// thinned out, in pixels. Under this they read as a wash rather than
/// as channels - which 6 GHz, with fifty-nine of them, would be.
const APART: f32 = 11.0;

/// A network with no width of its own is a mark this wide, in megahertz
/// of the axis - wide enough to see, narrow enough not to read as a
/// channel.
const MARK_MHZ: u32 = 3;

/// How far each further network on one channel is drawn inside the one
/// over it, in pixels a side.
///
/// Without it they are one shape with lines across it: in a scan of
/// 2026-11-22, six networks stood on channel 1,
/// all 20 MHz wide, and nothing but their heights told them apart.
const NESTED: f32 = 3.0;

/// How faint a network's outline is drawn, by its signal: the strongest
/// at full ink, the weakest at a third of it. What is strong comes
/// forward and a crowded channel sorts itself by what matters, without
/// a colour saying anything.
fn faintness(signal_dbm: i32) -> f32 {
    let share = f32::from(i16::try_from(STRONGEST_DBM - signal_dbm).unwrap_or(0))
        / f32::from(i16::try_from(STRONGEST_DBM - WEAKEST_DBM).unwrap_or(1));
    (1.0 - share.clamp(0.0, 1.0) * 0.67).clamp(0.33, 1.0)
}

/// Where a network stands on the axis: its own span, or the mark of one
/// that names no width.
fn span_of(network: &Network) -> (u32, u32) {
    spans(network).unwrap_or((
        network.megahertz.saturating_sub(MARK_MHZ),
        network.megahertz.saturating_add(MARK_MHZ),
    ))
}

/// The caption's line over a picture of this page: the bands' and the
/// hour's alike, both framed by `framed`.
pub(crate) fn caption_line() -> f32 {
    line_height(size::CAPS) + SPACE[1]
}

/// How tall the whole picture stands: its caption, the signal's unit
/// over the scale, and under the plot the channels, their frequencies
/// and the word that says what they are (ADR-0281).
pub(crate) fn height() -> f32 {
    caption_line() + 210.0 + 3.5f32.mul_add(line_height(size::NOTE), 2.0 * SPACE[0])
}

/// Draws the band's occupancy into `place`.
pub(crate) fn show(
    ui: &Ui,
    place: Rect,
    search: &Search,
    band: Band,
    showing: Showing,
    palette: &Palette,
    words: &dyn Words,
) {
    let Showing { picked, keys } = showing;
    let painter = ui.painter();
    let place = framed(
        ui,
        place,
        &words
            .wireless_band_tab(band.code(), search.in_band(band).len())
            .to_uppercase(),
        palette,
    );

    let note = line_height(size::NOTE);
    // Over the plot the signal's unit, under it the channels, their
    // frequencies and the word for them.
    let plot = Rect::from_min_max(
        pos2(
            place.min.x + GUTTER,
            1.5f32.mul_add(note, place.min.y + SPACE[3]),
        ),
        pos2(
            place.max.x - SPACE[3],
            place.max.y - FEET - SPACE[1] - 2.0f32.mul_add(note, SPACE[0]),
        ),
    );
    if plot.width() <= 0.0 || plot.height() <= 0.0 {
        return;
    }
    let at_dbm = |dbm: i32| {
        let share = f32::from(i16::try_from(STRONGEST_DBM - dbm).unwrap_or(0))
            / f32::from(i16::try_from(STRONGEST_DBM - WEAKEST_DBM).unwrap_or(1));
        plot.min.y + share.clamp(0.0, 1.0) * plot.height()
    };
    let (from, to) = band.range();
    let at_mhz = |megahertz: u32| {
        let share = f32::from(u16::try_from(megahertz.saturating_sub(from)).unwrap_or(0))
            / f32::from(u16::try_from(to.saturating_sub(from)).unwrap_or(1));
        plot.min.x + share.clamp(0.0, 1.0) * plot.width()
    };

    rule(ui, plot, band, palette, words, &at_dbm, &at_mhz);

    let floor = at_dbm(WEAKEST_DBM);
    // The networks, weakest first, so that a strong one is not hidden
    // behind a weak one that happens to be wider.
    // Strongest first, so that what shares a channel is counted from the
    // strongest down - and drawn weakest first, so a strong one is never
    // hidden behind a weak one that happens to be wider.
    let drawn = nested(search, band);
    // Weakest first, so a strong one is never hidden behind a weak one
    // that happens to be wider - and the picked one after all of them,
    // so that its ring is never drawn over.
    let scales = Scales {
        at_dbm: &at_dbm,
        at_mhz: &at_mhz,
        floor,
    };
    let key_of = |index: usize| {
        let slot = keys.get(index).copied().unwrap_or(0);
        palette.keys.get(slot).copied().unwrap_or(palette.ink)
    };
    for &(index, network, inset) in drawn.iter().rev() {
        if Some(index) == picked {
            continue;
        }
        shape(
            painter,
            network,
            inset,
            Inked {
                key: key_of(index),
                dimmed: picked.is_some(),
            },
            palette,
            &scales,
        );
    }
    if let Some(&(index, network, inset)) =
        drawn.iter().find(|&&(index, _, _)| Some(index) == picked)
    {
        shape(
            painter,
            network,
            inset,
            Inked {
                key: key_of(index),
                dimmed: false,
            },
            palette,
            &scales,
        );
        ring(painter, network, inset, palette, &scales);
    }

    names(
        painter,
        plot,
        &drawn,
        &Naming {
            picked,
            note,
            key_of: &key_of,
        },
        palette,
        words,
        &scales,
    );
}

/// The two scales of the plot and the line everything stands on,
/// carried together so that what draws into it takes one argument
/// rather than three.
struct Scales<'a> {
    at_dbm: &'a dyn Fn(i32) -> f32,
    at_mhz: &'a dyn Fn(u32) -> f32,
    floor: f32,
}

/// The ink one shape is drawn in: its key, and whether it stands back
/// because another network is picked.
#[derive(Debug, Clone, Copy)]
struct Inked {
    key: egui::Color32,
    dimmed: bool,
}

/// One network's shape: the span of its channel, standing as tall as
/// its signal, outlined in its key (ADR-0282).
///
/// `dimmed` is set while another network is picked, so that the picked
/// one is the one the eye finds. Nothing of what a shape says is in the
/// hue or in that fading - our own is filled and heavier, the picked one
/// is ringed, and a reader who can tell neither apart still has the list
/// (ADR-0281, "nothing rests on colour alone").
fn shape(
    painter: &egui::Painter,
    network: &Network,
    inset: f32,
    inked: Inked,
    palette: &Palette,
    scales: &Scales,
) {
    let Some(corners) = outline(network, inset, scales) else {
        return;
    };
    let ours = network.connected;
    // The weaker a network, the fainter its key - so that a crowded
    // channel still sorts itself by what matters.
    let faint = faintness(network.signal_dbm) * if inked.dimmed { 0.7 } else { 1.0 };
    let edge = inked
        .key
        .gamma_multiply(if ours { faint.max(0.85) } else { faint });
    let fill = if ours {
        inked
            .key
            .gamma_multiply(if inked.dimmed { 0.10 } else { 0.18 })
    } else {
        egui::Color32::TRANSPARENT
    };
    let _ = palette;
    painter.add(Shape::convex_polygon(
        corners,
        fill,
        Stroke::new(if ours { 2.25 } else { 1.4 }, edge),
    ));
}

/// The ring round the picked network's shape: its own outline again,
/// two and a half pixels outside it and in the full ink, so that the
/// pick is a **form** and holds in a contrast theme where a hue would
/// not (ADR-0281).
fn ring(
    painter: &egui::Painter,
    network: &Network,
    inset: f32,
    palette: &Palette,
    scales: &Scales,
) {
    if let Some(corners) = outline(network, inset - 2.5, scales) {
        painter.add(Shape::convex_polygon(
            corners,
            egui::Color32::TRANSPARENT,
            Stroke::new(1.5, palette.ink),
        ));
    }
    // A dot on the apex, which finds the shape again where it is one
    // of six nested in each other.
    let (left, right) = span_of(network);
    painter.circle_filled(
        pos2(
            f32::midpoint((scales.at_mhz)(left), (scales.at_mhz)(right)),
            (scales.at_dbm)(network.signal_dbm),
        ),
        3.0,
        palette.ink,
    );
}

/// How many points a shoulder is drawn with. Eight is the fewest at
/// which the curve stops reading as a chamfer at this size.
const SHOULDER: usize = 8;

/// The outline of a network's shape, or nothing where it came out
/// narrower than a line.
///
/// **The shoulders are rounded** (decided 2026-11-22), as the drawing
/// has them: a quadratic curve from the foot up to the top, with the
/// corner it would otherwise have as its control point. It says nothing
/// a straight flank would not - a channel's edges are neither straight
/// nor curved in truth - and it is what tells this picture apart from a
/// bar chart, which is what a reader must not take it for.
fn outline(network: &Network, inset: f32, scales: &Scales) -> Option<Vec<egui::Pos2>> {
    let (left, right) = span_of(network);
    let (x0, x1) = (
        (scales.at_mhz)(left) + inset,
        (scales.at_mhz)(right) - inset,
    );
    if x1 <= x0 {
        return None;
    }
    let y = (scales.at_dbm)(network.signal_dbm);
    let floor = scales.floor;
    // How far in the top is from the foot. A mark is too narrow for a
    // shoulder and stands straight.
    let slope = ((x1 - x0) / 6.0).min(7.0);
    let mut path = Vec::with_capacity(2 * SHOULDER + 2);
    path.extend(curve(pos2(x0, floor), pos2(x0, y), pos2(x0 + slope, y)));
    path.extend(curve(pos2(x1 - slope, y), pos2(x1, y), pos2(x1, floor)));
    Some(path)
}

/// A quadratic curve from `from` to `to` about `about`, as the points
/// that draw it.
fn curve(from: egui::Pos2, about: egui::Pos2, to: egui::Pos2) -> Vec<egui::Pos2> {
    (0..=SHOULDER)
        .map(|step| {
            #[expect(clippy::cast_precision_loss, reason = "a handful of steps")]
            let at = step as f32 / SHOULDER as f32;
            let rest = 1.0 - at;
            pos2(
                rest.mul_add(rest * from.x, 2.0 * rest * at * about.x) + at * at * to.x,
                rest.mul_add(rest * from.y, 2.0 * rest * at * about.y) + at * at * to.y,
            )
        })
        .collect()
}

/// The networks of a band with how far each is drawn inside the one
/// over it: without that they are one shape with lines across it -
/// seen in a scan of 2026-11-22, where six stood on
/// channel 1, all 20 MHz wide, and nothing but their heights told them
/// apart.
fn nested(search: &Search, band: Band) -> Vec<(usize, &Network, f32)> {
    let listed = search.in_band(band);
    let mut drawn: Vec<(usize, &Network, f32)> = Vec::with_capacity(listed.len());
    let mut taken: Vec<((u32, u32), usize)> = Vec::new();
    for (index, network) in listed {
        let span = span_of(network);
        let deep = if let Some((_, deep)) = taken.iter_mut().find(|(had, _)| *had == span) {
            *deep += 1;
            *deep
        } else {
            taken.push((span, 0));
            0
        };
        #[expect(clippy::cast_precision_loss, reason = "a handful on one channel")]
        drawn.push((index, network, deep as f32 * NESTED));
    }
    drawn
}

/// The networks standing on one span of the axis, strongest first -
/// one shape's worth of the picture, which is what a name is placed
/// against.
type Stack<'a> = ((u32, u32), Vec<(usize, &'a Network)>);

/// What the names need beyond the shapes themselves.
struct Naming<'a> {
    picked: Option<usize>,
    note: f32,
    key_of: &'a dyn Fn(usize) -> egui::Color32,
}

/// How many networks of one channel are named before the rest are only counted
/// (decided on 2026-11-22).
const NAMED_PER_CHANNEL: usize = 3;

/// The names over the shapes.
///
/// **Each name stands over its own shape**, at its own apex - which is
/// how the drawing of 2026-11-22 has it, and why a channel's stack
/// reads as a stack: the shapes under the labels descend by signal, so
/// the labels do too.
///
/// **Per channel, the strongest three, and "+n weitere" under them for
/// the rest.** Six networks on one channel is six labels over one
/// another; the whole list stands under the picture anyway, so a name
/// left out here is one row down and not lost. A picked network is
/// named whatever its rank, because the point of picking it is to find
/// it in the picture.
///
/// A name that would still land on one already written is lifted a line
/// at a time until it is clear, and left out if that takes it out of
/// the plot. Nothing of what a name says is lost by that - the row is
/// under the picture - and a wall of letters would lose the picture.
fn names(
    painter: &egui::Painter,
    plot: Rect,
    drawn: &[(usize, &Network, f32)],
    naming: &Naming,
    palette: &Palette,
    words: &dyn Words,
    scales: &Scales,
) {
    let note = naming.note;
    // By channel, in the order they were drawn - which is strongest
    // first, as `Search::in_band` hands them over.
    let mut stacks: Vec<Stack> = Vec::new();
    for &(index, network, _) in drawn {
        let span = span_of(network);
        if let Some((_, had)) = stacks.iter_mut().find(|(each, _)| *each == span) {
            had.push((index, network));
        } else {
            stacks.push((span, vec![(index, network)]));
        }
    }

    let mut placed: Vec<Rect> = Vec::new();
    for (span, stack) in stacks {
        let middle = f32::midpoint((scales.at_mhz)(span.0), (scales.at_mhz)(span.1));
        let picked_here = naming
            .picked
            .filter(|index| stack.iter().any(|&(each, _)| each == *index));
        let mut said = 0;
        let mut left_out = 0;
        let mut lowest = plot.min.y;
        for &(index, network) in &stack {
            let on = Some(index) == picked_here;
            if said >= NAMED_PER_CHANNEL && !on {
                left_out += 1;
                continue;
            }
            said += 1;
            let key = (naming.key_of)(index);
            let text = Text::new(
                painter,
                &name_of(network, words),
                Face::Body,
                size::NOTE,
                0.0,
                if on || network.connected {
                    key
                } else {
                    key.gamma_multiply(0.85)
                },
            );
            let over = (scales.at_dbm)(network.signal_dbm) - note - SPACE[0];
            if let Some(at) = write(
                painter,
                plot,
                &text,
                middle,
                over,
                note,
                palette,
                &mut placed,
            ) {
                lowest = lowest.max(at);
            }
        }
        if left_out > 0 {
            let text = Text::new(
                painter,
                &words.wireless_further(left_out),
                Face::Body,
                size::NOTE,
                0.0,
                palette.ink_faint,
            );
            // Under the names it stands for, not over them.
            write(
                painter,
                plot,
                &text,
                middle,
                lowest + note,
                note,
                palette,
                &mut placed,
            );
        }
    }
}

/// A network's name, or what stands for one that hides it.
fn name_of(network: &Network, words: &dyn Words) -> String {
    if network.name.is_empty() {
        words.wireless_hidden().to_owned()
    } else {
        network.name.clone()
    }
}

/// One label, centred over `middle` and kept inside the plot, on a
/// ground of its own so that it reads over the grid and over whatever
/// shape stands behind it.
///
/// Lifted a line at a time while it would land on one already written,
/// and left out where that takes it out of the plot. Says where it
/// ended up, or nothing where it was left out.
#[expect(clippy::too_many_arguments, reason = "the plot, the text and its ink")]
fn write(
    painter: &egui::Painter,
    plot: Rect,
    text: &Text,
    middle: f32,
    y: f32,
    note: f32,
    palette: &Palette,
    placed: &mut Vec<Rect>,
) -> Option<f32> {
    let x = (middle - text.width() / 2.0)
        .clamp(plot.min.x, (plot.max.x - text.width()).max(plot.min.x));
    let room = |y: f32| {
        Rect::from_min_max(
            pos2(x - SPACE[0], y),
            pos2(x + text.width() + SPACE[0], y + note),
        )
    };
    let mut y = y.min(plot.max.y - note);
    while placed.iter().any(|had| had.intersects(room(y))) {
        y -= note;
        if y < plot.min.y {
            return None;
        }
    }
    if y < plot.min.y {
        return None;
    }
    placed.push(room(y));
    painter.rect_filled(room(y), 2.0, palette.bg_sunken);
    text.paint_in_line(painter, pos2(x, y), note);
    Some(y)
}

/// The caption over a picture of this row and the sunken box under it;
/// says where the drawing itself may go.
///
/// Shared by the spectra and by the hour beside them (ADR-0284), so
/// that the three are framed alike and their boxes line up.
///
/// **No legend stands here** (decided 2026-11-22). It named what the
/// drawing alone had to carry while the shapes were all one ink -
/// filled for our own, outlined for the rest, a narrow mark for one
/// whose width is unnamed. Those three still hold and are still drawn,
/// but beside the keys they read as a leftover, and the names in the
/// picture and the list under it say the same thing in words.
pub(crate) fn framed(ui: &Ui, place: Rect, caption: &str, palette: &Palette) -> Rect {
    let painter = ui.painter();
    let line = line_height(size::CAPS);
    Text::new(
        painter,
        caption,
        Face::Body,
        size::CAPS,
        0.08 * size::CAPS,
        palette.ink_faint,
    )
    .paint_in_line(painter, pos2(place.min.x, place.min.y), line);
    let box_of = Rect::from_min_max(pos2(place.min.x, place.min.y + line + SPACE[1]), place.max);
    painter.rect_filled(
        box_of,
        crate::shell::radius(look::RADIUS),
        palette.bg_sunken,
    );
    painter.rect_stroke(
        box_of,
        crate::shell::radius(look::RADIUS),
        Stroke::new(1.0, palette.line),
        egui::StrokeKind::Inside,
    );
    box_of
}

/// The grid, the signal's figures beside it, the floor and the
/// channels' numbers under it.
fn rule(
    ui: &Ui,
    plot: Rect,
    band: Band,
    palette: &Palette,
    words: &dyn Words,
    at_dbm: &dyn Fn(i32) -> f32,
    at_mhz: &dyn Fn(u32) -> f32,
) {
    let painter = ui.painter();
    let note = line_height(size::NOTE);
    // What the figures beside the scale are, over the topmost of them
    // and aligned with them, so that they are not bare numbers
    // (ADR-0281).
    let unit = Text::new(
        painter,
        words.wireless_signal_unit(),
        Face::Body,
        size::NOTE,
        0.0,
        palette.ink_faint,
    );
    unit.paint_in_line(
        painter,
        pos2(
            plot.min.x - SPACE[2] - unit.width(),
            1.5f32.mul_add(-note, plot.min.y),
        ),
        note,
    );
    // The grid: upright at every channel of the band, dashed, and across at
    // every figure beside the scale. The upright lines are what makes this a
    // chart rather than a picture - they show how many channels an 80 MHz
    // network really covers (decided on 2026-11-22).
    for megahertz in channels(band) {
        let x = at_mhz(megahertz);
        if x < plot.min.x || x > plot.max.x {
            continue;
        }
        let mut dash = plot.min.y;
        while dash < plot.max.y {
            let to = (dash + DASH).min(plot.max.y);
            painter.rect_filled(
                snapped(ui, Rect::from_min_max(pos2(x, dash), pos2(x + 1.0, to))),
                0.0,
                palette.line_soft,
            );
            dash += DASH + GAP;
        }
    }
    for dbm in [-30, -45, -60, -75, -90] {
        let y = at_dbm(dbm);
        painter.rect_filled(
            snapped(
                ui,
                Rect::from_min_max(pos2(plot.min.x, y), pos2(plot.max.x, y + 1.0)),
            ),
            0.0,
            palette.line_soft,
        );
        let figure = Text::new(
            painter,
            &dbm.to_string(),
            Face::Mono,
            size::NOTE,
            0.0,
            palette.ink_faint,
        );
        figure.paint_in_line(
            painter,
            pos2(plot.min.x - SPACE[2] - figure.width(), y - note / 2.0),
            note,
        );
    }
    feet(ui, plot, band, palette, words, at_dbm(WEAKEST_DBM), at_mhz);
}

/// The line the shapes stand on, the channels' numbers under it, their
/// frequencies under those, and the word that says what they are.
fn feet(
    ui: &Ui,
    plot: Rect,
    band: Band,
    palette: &Palette,
    words: &dyn Words,
    floor: f32,
    at_mhz: &dyn Fn(u32) -> f32,
) {
    let painter = ui.painter();
    let note = line_height(size::NOTE);
    painter.rect_filled(
        snapped(
            ui,
            Rect::from_min_max(pos2(plot.min.x, floor), pos2(plot.max.x, floor + 1.0)),
        ),
        0.0,
        palette.line,
    );
    for &(megahertz, channel) in ticks(band) {
        let x = at_mhz(megahertz);
        let number = Text::new(
            painter,
            &format!("{channel}"),
            Face::Mono,
            size::NOTE,
            0.0,
            palette.ink_dim,
        );
        number.paint_in_line(
            painter,
            pos2(x - number.width() / 2.0, floor + SPACE[0]),
            note,
        );
        // The frequency the channel is, under its number: the figure a
        // router's setting is read in (ADR-0281).
        let hertz = Text::new(
            painter,
            &words.wireless_megahertz(megahertz),
            Face::Mono,
            size::NOTE,
            0.0,
            palette.ink_faint,
        );
        hertz.paint_in_line(
            painter,
            pos2(x - hertz.width() / 2.0, floor + SPACE[0] + note),
            note,
        );
    }
    // What the two rows under the floor are, said once.
    let axis = Text::new(
        painter,
        words.network_channel(),
        Face::Body,
        size::NOTE,
        0.0,
        palette.ink_faint,
    );
    axis.paint_in_line(
        painter,
        pos2(
            plot.center().x - axis.width() / 2.0,
            2.0f32.mul_add(note, floor + SPACE[0]),
        ),
        note,
    );
}

/// Every channel of a band, as frequencies, for the upright grid -
/// thinned so that no two lines stand closer than [`APART`] in the
/// widest picture this window can draw.
///
/// Unlike [`ticks`] these are reckoned rather than written out, and may
/// be: a grid line carries no number, so nothing here is a claim about
/// which channel a frequency is. The steps are the bands' own - 2.4 GHz
/// counts its channels in fives, 5 and 6 GHz in twenties.
fn channels(band: Band) -> Vec<u32> {
    let (first, last, step) = match band {
        Band::TwoPointFour => (2412, 2472, 5),
        Band::Five => (5180, 5885, 20),
        Band::Six => (5955, 7115, 20),
    };
    let all: Vec<u32> = (first..=last).step_by(step).collect();
    let (from, to) = band.range();
    #[expect(clippy::cast_precision_loss, reason = "a band, not millions")]
    let share = step as f32 / (to - from) as f32;
    // No picture is drawn wider than the window, and 1600 px is more
    // than the widest of the three can take - so this errs towards more
    // lines, and a narrower picture simply has them closer.
    let every = (APART / (share * 1600.0)).ceil().max(1.0);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a small count, clamped above one"
    )]
    let every = every as usize;
    all.into_iter().step_by(every).collect()
}

/// The frequencies the axis names and the channels' numbers under them:
/// the ones somebody reads a router's setting in. Written as pairs
/// rather than reckoned, so that the picture names no channel the
/// reckoning would have had to be trusted for.
fn ticks(band: Band) -> &'static [(u32, u32)] {
    match band {
        Band::TwoPointFour => &[(2412, 1), (2437, 6), (2462, 11)],
        Band::Five => &[
            (5180, 36),
            (5260, 52),
            (5500, 100),
            (5580, 116),
            (5745, 149),
            (5825, 165),
        ],
        Band::Six => &[
            (5975, 5),
            (6175, 45),
            (6375, 85),
            (6575, 125),
            (6775, 165),
            (6975, 205),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The strongest is drawn at full ink and the weakest at a third,
    /// so that a crowded channel sorts itself by what matters.
    #[test]
    fn a_weaker_network_is_drawn_fainter() {
        assert!((faintness(STRONGEST_DBM) - 1.0).abs() < 1e-6);
        assert!((faintness(WEAKEST_DBM) - 0.33).abs() < 1e-6);
        assert!(faintness(-50) > faintness(-70));
        // Beyond the scale at either end it stops rather than running on.
        assert!((faintness(0) - 1.0).abs() < 1e-6);
        assert!((faintness(-120) - 0.33).abs() < 1e-6);
    }

    /// A network that names a width spans it; one that does not is the
    /// mark, which is narrower than the narrowest channel.
    #[test]
    fn a_network_without_a_width_is_a_mark_at_its_frequency() {
        let network = |width_mhz| Network {
            name: String::new(),
            band: Some(Band::Five),
            channel: Some(116),
            megahertz: 5580,
            signal_dbm: -53,
            standard: "wifi6",
            secured: true,
            width_mhz,
            connected: false,
            quality: 70,
            busy_percent: Some(12),
            clients: Some(2),
            streams: Some(2),
            top_rate: Some(12008),
        };
        assert_eq!(span_of(&network(Some(80))), (5540, 5620));
        assert_eq!(span_of(&network(Some(20))), (5570, 5590));
        let (left, right) = span_of(&network(None));
        assert!(
            right - left < 20,
            "{left}..{right} is narrower than a channel"
        );
        assert_eq!(
            u32::midpoint(left, right),
            5580,
            "and sits on the frequency"
        );
    }

    /// Each pair is the channel that frequency really is: counted in
    /// fives from the band's own base, 2407, 5000 and 5950 MHz.
    #[test]
    fn every_tick_names_the_channel_its_frequency_is() {
        for band in Band::all() {
            let base = match band {
                Band::TwoPointFour => 2407,
                Band::Five => 5000,
                Band::Six => 5950,
            };
            for &(megahertz, channel) in ticks(band) {
                assert_eq!(megahertz, base + 5 * channel, "{band:?} {megahertz}");
            }
        }
    }

    /// Each band's ticks lie inside its own axis, in order.
    #[test]
    fn the_ticks_lie_in_the_axis_and_climb() {
        for band in Band::all() {
            let (from, to) = band.range();
            let marks = ticks(band);
            assert!(marks.windows(2).all(|two| two[0].0 < two[1].0), "{marks:?}");
            assert!(
                marks.iter().all(|mark| (from..=to).contains(&mark.0)),
                "{marks:?} in {from}..{to}"
            );
        }
    }
}
