// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where a fan gets its curve, as a picture: three lanes - what is measured,
//! what follows from it, what turns - and the assignment is the way from left
//! to right (ADR-0037).
//!
//! The card "Signalweg": its head with how much of the machine the running
//! profile holds and how many curves nothing follows, the line that says
//! what the two kinds of line mean; then the lanes, side by side from 900 px
//! of page (40 apart) and one under the other
//! below it, where no line is drawn. Nothing is set in it.
//!
//! **The lines are laid out before they are drawn**: every box is laid first,
//! the lines are drawn under them (`outputs::wires_of`), then the boxes over
//! them. A line is a cubic curve from the right edge of one box to the left
//! edge of the other, each at its middle, half the way across bent; dashed and
//! faint where what it stands for is stored and not in effect, solid in the
//! accent where the frame says the output follows that curve now, with a dot
//! where it arrives.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::collections::BTreeMap;

use egui::epaint::CubicBezierShape;
use egui::{Color32, Id, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2};
use hwcockpit_config::{CurveDef, Mode};
use hwcockpit_ipc::ControlInfo;

use super::pieces::{self, Piece};
use crate::components::clipped::Clipped;
use crate::components::tag::Tag;
use crate::components::trust_tag::TrustTag;
use crate::components::value_mark::ValueMark;
use crate::components::{hint, panel};
use crate::look::{self, Palette, size};
use crate::outputs::{Link, Source, curve_kind_of, curve_now, followers, wires_of};
use crate::owed::Known;
use crate::pages::overview::figures::short;
use crate::pages::overview::held::{Reading, curve_what};
use crate::quality::{figure_why, last_of};
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::shell::{radius, snapped};
use crate::words::Words;

/// From this width of the page the three lanes stand side by side, and how
/// far apart (40 px); from it, too, an empty profile on the curve editor
/// puts its outputs beside its offers (`empty_profile.rs`).
pub(crate) const ABREAST_FROM: f32 = 900.0;
const ABREAST_GAP: f32 = 40.0;

/// A box's padding (9 px above and below, 11 px beside), the gap between its name and its value
/// (10 px) and between its rows (3 px).
const NODE_Y: f32 = 9.0;
const NODE_X: f32 = 11.0;
const NODE_GAP: f32 = look::SPACE[4];
const ROW_GAP: f32 = 3.0;

/// What the picture is handed.
pub(super) struct Flow<'a> {
    pub(super) sources: &'a [Source],
    pub(super) curves: &'a [CurveDef],
    pub(super) controls: &'a [ControlInfo],
    pub(super) assignments: &'a BTreeMap<String, Mode>,
    pub(super) held: &'a str,
    pub(super) unused: usize,
    pub(super) links: &'a [Link],
    pub(super) read: &'a Reading<'a>,
    pub(super) known: &'a Known<'a>,
    /// Whether the service found a chip on the board.
    pub(super) chip: bool,
    /// The moment it is, in milliseconds since the epoch, for a stale mark.
    pub(super) now_ms: u64,
    /// The USB devices `system.info` lists, for the version a cooler
    /// reported (ADR-0288).
    pub(super) usb: &'a [hwcockpit_ipc::UsbDevice],
}

/// One box of a lane, laid out.
struct Node {
    key: String,
    /// Its figure and the unit after it, and the sentence of a dash.
    figure: (Text, Text, Option<String>),
    name: Clipped,
    sub: Vec<Piece>,
    follows: Option<Vec<Text>>,
    now: Option<Vec<Text>>,
    /// Stored and driving nothing, or left to the board: drawn dashed.
    free: bool,
    height: f32,
}

/// What a lane holds where it has no box.
struct Lane {
    name: &'static str,
    what: &'static str,
    nodes: Vec<Node>,
    none: Option<Vec<Text>>,
}

/// The line of a box's name (`size::BODY` × 1.45), of its sub line
/// (`size::SMALL`), of what it follows (`size::NOTE`).
fn body_line() -> f32 {
    line_height(size::BODY)
}

/// Lays out one box `width` wide.
#[expect(
    clippy::too_many_arguments,
    reason = "the box's parts as the lanes hand them in"
)]
fn node(
    ui: &Ui,
    key: String,
    width: f32,
    figure: (String, String, Option<String>),
    name: &str,
    sub: Vec<Piece>,
    follows: Option<(String, Color32)>,
    now: Option<String>,
    free: bool,
    palette: &Palette,
) -> Node {
    let painter = ui.painter();
    let inner = width - 2.0 * (NODE_X + 1.0);
    let number = Text::new(painter, &figure.0, Face::Mono, size::HEAD, 0.0, palette.ink);
    let unit = Text::new(
        painter,
        &figure.1,
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    let value_wide = number.width()
        + if figure.1.is_empty() {
            0.0
        } else {
            3.0 + unit.width()
        };
    let name = Clipped::new(
        painter,
        name,
        Face::Semibold,
        size::BODY,
        0.0,
        palette.ink,
        (inner - value_wide - NODE_GAP).max(0.0),
    );
    let sub_height = pieces::lay(&sub, 0.0, 0.0, inner, (look::SPACE[2], look::SPACE[0])).height;
    let follows =
        follows.map(|(said, ink)| wrapped(painter, &said, Face::Body, size::NOTE, ink, inner, 0.0));
    let now = now.map(|said| {
        wrapped(
            painter,
            &said,
            Face::Body,
            size::SMALL,
            palette.ink_faint,
            inner,
            0.0,
        )
    });
    let mut height = 2.0 * (NODE_Y + 1.0) + body_line() + ROW_GAP + sub_height;
    if let Some(lines) = &follows {
        // 3 px more on top of the row gap.
        #[expect(clippy::cast_precision_loss, reason = "a line or two")]
        let tall = line_height(size::NOTE) * lines.len() as f32;
        height += ROW_GAP + 3.0 + tall;
    }
    if let Some(lines) = &now {
        #[expect(clippy::cast_precision_loss, reason = "a line or two")]
        let tall = line_height(size::SMALL) * lines.len() as f32;
        height += ROW_GAP + tall;
    }
    Node {
        key,
        figure: (number, unit, figure.2),
        name,
        sub,
        follows,
        now,
        free,
        height,
    }
}

/// Draws a box laid out at `rect`.
fn paint_node(ui: &Ui, id: Id, rect: Rect, node: &Node, palette: &Palette, state: &mut State) {
    let painter = ui.painter();
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(look::RADIUS), palette.bg_panel);
    if node.free {
        dashed_box(painter, boxed, palette.line);
    } else {
        painter.rect_stroke(
            boxed,
            radius(look::RADIUS),
            Stroke::new(1.0, palette.line),
            egui::StrokeKind::Inside,
        );
    }
    let left = rect.min.x + 1.0 + NODE_X;
    let right = rect.max.x - 1.0 - NODE_X;
    let top = rect.min.y + 1.0 + NODE_Y;
    let line = body_line();
    // The name and the value on the first row's baseline.
    let baseline = top + node.name.text.baseline_in(line);
    node.name
        .show(ui, id.with("name"), left, baseline, line, palette, state);
    let (number, unit, why) = &node.figure;
    let unit_wide = if unit.text().is_empty() {
        0.0
    } else {
        3.0 + unit.width()
    };
    let x = right - unit_wide - number.width();
    hint::show(
        ui,
        id.with("figure"),
        number,
        x,
        baseline,
        line,
        why.as_deref(),
        palette,
        state,
    );
    if !unit.text().is_empty() {
        unit.paint_on_baseline(painter, right - unit.width(), baseline);
    }
    let mut y = top + line + ROW_GAP;
    let inner = right - left;
    let laid = pieces::lay(&node.sub, left, y, inner, (look::SPACE[2], look::SPACE[0]));
    pieces::paint(ui, id.with("sub"), &node.sub, &laid, palette, state);
    y += laid.height;
    if let Some(lines) = &node.follows {
        y += ROW_GAP + 3.0;
        let line = line_height(size::NOTE);
        for text in lines {
            text.paint_in_line(painter, pos2(left, y), line);
            y += line;
        }
    }
    if let Some(lines) = &node.now {
        y += ROW_GAP;
        let line = line_height(size::SMALL);
        for text in lines {
            text.paint_in_line(painter, pos2(left, y), line);
            y += line;
        }
    }
}

use std::f32::consts::{FRAC_PI_2, PI};

/// A box's edge drawn dashed: the dashes of
/// a one-pixel edge, three on and three off, round its corners - a lane's
/// box here, the copy from another profile among an empty profile's offers.
pub(crate) fn dashed_box(painter: &egui::Painter, rect: Rect, colour: Color32) {
    let inset = rect.shrink(0.5);
    let corner = (look::RADIUS - 0.5).min(inset.height() / 2.0).max(0.0);
    let mut path: Vec<Pos2> = Vec::new();
    let arc = |centre: Pos2, from: f32, path: &mut Vec<Pos2>| {
        for step in 0..=6 {
            #[expect(clippy::cast_precision_loss, reason = "seven steps")]
            let angle = from + FRAC_PI_2 * step as f32 / 6.0;
            path.push(centre + vec2(angle.cos(), angle.sin()) * corner);
        }
    };
    let (l, t, r, b) = (inset.min.x, inset.min.y, inset.max.x, inset.max.y);
    arc(pos2(l + corner, t + corner), PI, &mut path);
    arc(pos2(r - corner, t + corner), PI + FRAC_PI_2, &mut path);
    arc(pos2(r - corner, b - corner), 0.0, &mut path);
    arc(pos2(l + corner, b - corner), FRAC_PI_2, &mut path);
    path.push(pos2(l, t + corner));
    painter.extend(Shape::dashed_line(
        &path,
        Stroke::new(1.0, colour),
        3.0,
        3.0,
    ));
}

/// Draws the card across `column` from `top`; says how tall it came out.
#[expect(
    clippy::too_many_lines,
    reason = "the head, the three lanes and the lines in the order they are drawn"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "the picture, its place and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    column: Rect,
    top: f32,
    flow: &Flow<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let ground = panel::ground(ui);
    let inner_left = column.min.x + 1.0;
    let inner_width = column.width() - 2.0;
    // The head: the name, its badges, and the line of the two kinds of line.
    let head_top = top + 1.0;
    let pad = look::SPACE[6];
    let name_line = line_height(size::HEAD);
    let name = Text::new(
        &painter,
        words.flow(),
        Face::Semibold,
        size::HEAD,
        0.0,
        palette.ink,
    );
    let mut badges: Vec<Piece> = vec![Piece::Words(name, name_line, None)];
    if !flow.controls.is_empty() {
        badges.push(Piece::Tag(
            Tag::new(&painter, flow.held, palette.accent, palette.line),
            None,
        ));
    }
    if flow.unused > 0 {
        badges.push(Piece::Tag(
            Tag::plain(&painter, &words.curves_unused(flow.unused), palette),
            None,
        ));
    }
    let left = inner_left + pad;
    let width = inner_width - 2.0 * pad;
    let laid = pieces::lay(
        &badges,
        left,
        head_top + 9.0,
        width,
        (look::SPACE[4], look::SPACE[0]),
    );
    let note_line = (size::CAPS * 1.5 * 64.0).floor() / 64.0;
    let note = wrapped(
        &painter,
        words.flow_lines(),
        Face::Body,
        size::CAPS,
        palette.ink_faint,
        width,
        0.0,
    );
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let head_height = 9.0 + laid.height + 3.0 + note_line * note.len() as f32 + 9.0 + 1.0;
    panel::head(
        ui,
        None,
        inner_left,
        inner_width,
        head_top,
        head_top + head_height - 1.0,
        palette,
    );
    pieces::paint(ui, id.with("badges"), &badges, &laid, palette, state);
    let mut y = head_top + 9.0 + laid.height + 3.0;
    for text in &note {
        text.paint_in_line(&painter, pos2(left, y), note_line);
        y += note_line;
    }

    // The lanes.
    let lanes_top = head_top + head_height;
    let abreast = column.width() >= ABREAST_FROM;
    let lane_left = inner_left + look::SPACE[6];
    let lane_room = inner_width - 2.0 * look::SPACE[6];
    let lane_width = if abreast {
        (lane_room - 2.0 * ABREAST_GAP) / 3.0
    } else {
        lane_room
    };
    let read = flow.read;
    let lanes = [
        Lane {
            name: words.lane_sensors(),
            what: words.lane_sensors_what(),
            nodes: flow
                .sources
                .iter()
                .map(|source| {
                    let value = read.now(&source.id);
                    let quality = if value.is_none() {
                        read.quality(&source.id)
                    } else {
                        None
                    };
                    let shown = value.or_else(|| last_of(quality.as_ref()));
                    let mut sub = vec![Piece::words(
                        &painter,
                        &short(&source.id),
                        Face::Body,
                        size::SMALL,
                        palette.ink_faint,
                        None,
                    )];
                    if let Some(trust) = TrustTag::new(
                        &painter,
                        source.trust.as_deref(),
                        true,
                        None,
                        palette,
                        words,
                    ) {
                        sub.push(Piece::Trust(trust));
                    }
                    if let Some(mark) = ValueMark::new(
                        &painter,
                        value,
                        quality.as_ref(),
                        false,
                        flow.now_ms,
                        true,
                        palette,
                        words,
                    ) {
                        sub.push(Piece::Mark(mark));
                    }
                    node(
                        ui,
                        format!("s:{}", source.id),
                        lane_width,
                        (
                            words.reading(shown, &source.kind),
                            words.unit(&source.kind, shown),
                            figure_why(None, quality.as_ref(), flow.now_ms, words),
                        ),
                        &source.name,
                        sub,
                        None,
                        None,
                        false,
                        palette,
                    )
                })
                .collect(),
            none: None,
        },
        Lane {
            name: words.lane_curves(),
            what: words.lane_curves_what(),
            nodes: flow
                .curves
                .iter()
                .map(|curve| {
                    let kind = curve_kind_of(curve);
                    let value = curve_now(curve, read);
                    let alone = followers(curve.id(), flow.assignments) == 0;
                    let mut sub = vec![Piece::words(
                        &painter,
                        &curve_what(curve, flow.controls, read, flow.known, words),
                        Face::Body,
                        size::SMALL,
                        palette.ink_faint,
                        None,
                    )];
                    if alone {
                        sub.push(Piece::words(
                            &painter,
                            &format!("· {}", words.curve_unused()),
                            Face::Body,
                            size::SMALL,
                            palette.ink_faint,
                            None,
                        ));
                    }
                    node(
                        ui,
                        format!("k:{}", curve.id()),
                        lane_width,
                        (words.reading(value, kind), words.unit(kind, value), None),
                        curve.name(),
                        sub,
                        None,
                        None,
                        alone,
                        palette,
                    )
                })
                .collect(),
            none: flow.curves.is_empty().then(|| {
                wrapped(
                    &painter,
                    words.no_curves_yet(),
                    Face::Body,
                    size::BODY,
                    palette.ink_faint,
                    lane_width - 2.0 * (NODE_X + 1.0),
                    0.0,
                )
            }),
        },
        Lane {
            name: words.lane_controls(),
            what: words.lane_controls_what(),
            nodes: flow
                .controls
                .iter()
                .enumerate()
                .map(|(at, control)| {
                    let mode = crate::outputs::mode_of(control, flow.assignments);
                    let auto = matches!(mode, Mode::Auto);
                    let speed = crate::owed::tachometer_of(control, flow.known)
                        .and_then(|sensor| read.now(&sensor));
                    let mut sub = vec![Piece::words(
                        &painter,
                        &short(&control.id),
                        Face::Body,
                        size::SMALL,
                        palette.ink_faint,
                        None,
                    )];
                    if let Some(trust) = TrustTag::new(
                        &painter,
                        control.trust.as_deref(),
                        true,
                        None,
                        palette,
                        words,
                    ) {
                        sub.push(Piece::Trust(trust));
                    }
                    let writing = words.writing_mark(control.writing.as_deref(), Some(&control.id));
                    if !writing.is_empty() {
                        sub.push(Piece::Tag(
                            Tag::plain(&painter, writing, palette),
                            Some(crate::devices::writing_reason(control, flow.usb, words)),
                        ));
                    }
                    if !control.writable {
                        sub.push(Piece::Tag(
                            Tag::plain(&painter, words.read_only_tag(), palette),
                            Some(words.output_read_only().to_owned()),
                        ));
                    }
                    let doing =
                        crate::pages::overview::held::doing(&mode, flow.curves, &control.id, words);
                    node(
                        ui,
                        format!("a:{}", control.id),
                        lane_width,
                        (
                            words.reading(speed, "speed"),
                            words.unit("speed", speed),
                            None,
                        ),
                        &flow.known.display_name(control),
                        sub,
                        Some((
                            doing,
                            if auto {
                                palette.ink_faint
                            } else {
                                palette.ink_dim
                            },
                        )),
                        crate::outputs::said_of(control, at, read, words)
                            .map(|said| words.flow_now(&said)),
                        auto,
                        palette,
                    )
                })
                .collect(),
            none: flow.controls.is_empty().then(|| {
                wrapped(
                    &painter,
                    words.no_controls(flow.chip),
                    Face::Body,
                    size::BODY,
                    palette.ink_faint,
                    lane_width - 2.0 * (NODE_X + 1.0),
                    0.0,
                )
            }),
        },
    ];

    // Where every box stands.
    let head_line = line_height(size::SMALL);
    let lane_head = head_line + look::SPACE[3];
    let mut placed: Vec<Vec<Rect>> = Vec::new();
    let mut nones: Vec<Option<Rect>> = Vec::new();
    let mut lane_tops: Vec<(f32, f32)> = Vec::new();
    let mut y = lanes_top + look::SPACE[4];
    let mut deepest = y;
    for (index, lane) in lanes.iter().enumerate() {
        let (x, top) = if abreast {
            #[expect(clippy::cast_precision_loss, reason = "three lanes")]
            let x = lane_left + index as f32 * (lane_width + ABREAST_GAP);
            (x, lanes_top + look::SPACE[4])
        } else {
            (lane_left, y)
        };
        lane_tops.push((x, top));
        let mut node_y = top + lane_head;
        let mut rects = Vec::new();
        for (number, node) in lane.nodes.iter().enumerate() {
            if number > 0 {
                node_y += look::SPACE[3];
            }
            rects.push(Rect::from_min_size(
                pos2(x, node_y),
                vec2(lane_width, node.height),
            ));
            node_y += node.height;
        }
        let empty = lane.none.as_ref().map(|lines| {
            #[expect(clippy::cast_precision_loss, reason = "a few lines")]
            let tall = 2.0 * (look::SPACE[4] + 1.0) + body_line() * lines.len() as f32;
            let rect = Rect::from_min_size(pos2(x, node_y), vec2(lane_width, tall));
            node_y += tall;
            rect
        });
        placed.push(rects);
        nones.push(empty);
        deepest = deepest.max(node_y);
        if !abreast {
            y = node_y + look::GAP;
        }
    }
    let height = deepest + look::SPACE[6] - top;
    panel::frame(
        ui,
        ground,
        Rect::from_min_size(pos2(column.min.x, top), vec2(column.width(), height + 1.0)),
        palette,
    );

    // The lines, under the boxes, where the lanes stand abreast.
    if abreast {
        let at = |key: &str| -> Option<Rect> {
            lanes.iter().zip(&placed).find_map(|(lane, rects)| {
                lane.nodes
                    .iter()
                    .zip(rects)
                    .find(|(node, _)| node.key == key)
                    .map(|(_, rect)| *rect)
            })
        };
        for wire in wires_of(flow.links, &at) {
            let bend = (wire.to.x - wire.from.x) / 2.0;
            let curve = CubicBezierShape::from_points_stroke(
                [
                    wire.from,
                    pos2(wire.from.x + bend, wire.from.y),
                    pos2(wire.to.x - bend, wire.to.y),
                    wire.to,
                ],
                false,
                Color32::TRANSPARENT,
                Stroke::NONE,
            );
            if wire.live {
                painter.add(CubicBezierShape {
                    stroke: Stroke::new(2.0, palette.accent).into(),
                    ..curve
                });
                painter.circle_filled(wire.to, 3.0, palette.accent);
            } else {
                let faint = palette.ink_faint.gamma_multiply(0.7);
                let points = curve.flatten(Some(0.1));
                painter.extend(Shape::dashed_line(
                    &points,
                    Stroke::new(1.25, faint),
                    3.0,
                    4.0,
                ));
                painter.circle_filled(wire.to, 2.2, faint);
            }
        }
    }

    // The lanes' heads and their boxes.
    for (index, ((lane, rects), (x, top))) in lanes.iter().zip(&placed).zip(&lane_tops).enumerate()
    {
        let lane_name = Text::new(
            &painter,
            &lane.name.to_uppercase(),
            Face::Semibold,
            size::SMALL,
            0.06 * size::SMALL,
            palette.ink_faint,
        );
        lane_name.paint_in_line(&painter, pos2(*x, *top), head_line);
        Text::new(
            &painter,
            lane.what,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        )
        .paint_in_line(
            &painter,
            pos2(x + lane_name.width() + look::SPACE[3], *top),
            head_line,
        );
        for (node, rect) in lane.nodes.iter().zip(rects) {
            paint_node(
                ui,
                id.with(("node", &node.key)),
                *rect,
                node,
                palette,
                state,
            );
        }
        if let (Some(lines), Some(rect)) = (&lane.none, nones[index]) {
            let boxed = snapped(ui, rect);
            dashed_box(&painter, boxed, palette.line);
            let mut y = rect.min.y + 1.0 + look::SPACE[4];
            for text in lines {
                text.paint_in_line(&painter, pos2(rect.min.x + 1.0 + NODE_X, y), body_line());
                y += body_line();
            }
        }
    }
    height + 1.0
}
