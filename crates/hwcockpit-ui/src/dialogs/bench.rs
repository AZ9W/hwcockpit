// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the bench's two dialogs share - the calibration's
//! (`calibration.rs`) and the proof's (`proof.rs`): both of the same build,
//! one view per state of their run, each view laid out top to bottom in the
//! body's type.
//!
//! Here: the heading with the output's name beside it, a paragraph of runs
//! of text in more than one face (a bold run before a sentence), the
//! window's banners with their glyph beside the words, the labelled field
//! with its choice of speed sensor, and the foot with the reason its start
//! button is held at its left.
//!
//! A dialog is drawn in the height its content took the frame before
//! ([`content`], [`settled`]): every change of state swaps one view for
//! another, and the frame stands at the new height from the next frame on.

use egui::{Color32, CornerRadius, Id, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use hwcockpit_config::Config;
use hwcockpit_ipc::{ControlInfo, SensorInfo};

use super::shell::{self, Action, Dialog, FOOT_GAP};
use crate::components::select::{self, Select};
use crate::look::{self, Palette, SPACE, size};
use crate::model::Model;
use crate::pages::overview::figures::short;
use crate::shell::focus::Focus;
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::shell::{radius, snapped};

/// The configuration the window last read, if it has.
pub(super) fn stored(model: &Model) -> Option<&Config> {
    model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.stored.as_ref())
        .map(|stored| &stored.0.config)
}

/// Whether this session may drive a fan at all (the right "operate").
pub(super) fn can_operate(model: &Model) -> bool {
    model.connected
        && model
            .connection
            .as_ref()
            .is_some_and(|connection| connection.rights.contains(&hwcockpit_ipc::Right::Operate))
}

/// Whether this session may manage: a first proof run is its own request
/// then, and the command line's run elevated otherwise (ADR-0262).
pub(super) fn can_manage(model: &Model) -> bool {
    model.connected
        && model
            .connection
            .as_ref()
            .is_some_and(|connection| connection.rights.contains(&hwcockpit_ipc::Right::Manage))
}

/// The output whose dialog is open, if the layout still has it.
pub(super) fn control_of<'a>(model: &'a Model, open: Option<&str>) -> Option<&'a ControlInfo> {
    let open = open?;
    model
        .layout
        .as_ref()
        .and_then(|layout| layout.controls.iter().find(|control| control.id == open))
}

/// The speed sensors of the layout: a tachometer is a sensor of speed, and
/// nothing else can measure a fan (`speeds`).
pub(super) fn speeds(model: &Model) -> Vec<&SensorInfo> {
    model
        .sensors
        .iter()
        .filter(|sensor| sensor.kind == "speed")
        .collect()
}

/// A speed sensor by its name and the end of its identifier.
pub(super) fn sensor_label(sensor: &SensorInfo) -> String {
    format!("{} · {}", sensor.name, short(&sensor.id))
}

/// The content's height this dialog took the frame before, else a guess.
pub(super) fn content(ui: &Ui, id: Id) -> f32 {
    ui.data(|data| data.get_temp::<f32>(id.with("content")))
        .unwrap_or(400.0)
}

/// The content's height this frame, kept for the next; one more frame
/// where it changed.
pub(super) fn settled(ui: &Ui, id: Id, height: f32) {
    let before = content(ui, id);
    if (before - height).abs() > 0.01 {
        ui.data_mut(|data| data.insert_temp(id.with("content"), height));
        ui.ctx().request_repaint();
    }
}

/// The heading: the dialog's words, then " · " and the output's name in the
/// body's weight and the dimmer ink; says where what follows
/// begins, `under` lower.
pub(super) fn heading(
    dialog: &Dialog,
    words: &str,
    name: &str,
    under: f32,
    palette: &Palette,
) -> f32 {
    let line = line_height(size::HEAD);
    let painter = &dialog.painter;
    // The heading names the dialog, the output's name with it.
    dialog.name(&format!("{words} · {name}"));
    let head = Text::new(painter, words, Face::Semibold, size::HEAD, 0.0, palette.ink);
    head.paint_in_line(painter, dialog.inner.min, line);
    let space = Text::new(painter, " ", Face::Semibold, size::HEAD, 0.0, palette.ink).width();
    Text::new(
        painter,
        &format!("· {name}"),
        Face::Body,
        size::HEAD,
        0.0,
        palette.ink_dim,
    )
    .paint_in_line(
        painter,
        pos2(
            dialog.inner.min.x + head.width() + space,
            dialog.inner.min.y,
        ),
        line,
    );
    dialog.inner.min.y + line + under
}

/// A paragraph laid out in lines, each a row of pieces with where they
/// begin.
pub(super) struct Para {
    lines: Vec<Vec<(f32, Text)>>,
    line: f32,
}

impl Para {
    /// Runs of text one after the other, each in its face and colour, a
    /// space between them, broken into lines `width` wide.
    pub(super) fn runs(
        painter: &Painter,
        runs: &[(&str, Face, Color32)],
        font: f32,
        width: f32,
    ) -> Self {
        let mut lines: Vec<Vec<(f32, Text)>> = Vec::new();
        let mut x = 0.0;
        for (text, face, colour) in runs.iter().filter(|(text, _, _)| !text.is_empty()) {
            let space = Text::new(painter, " ", Face::Body, font, 0.0, *colour).width();
            let first = if lines.is_empty() { 0.0 } else { x + space };
            let mut laid = wrapped(painter, text, *face, font, *colour, width, first);
            // A first piece that does not fit beside what stands begins a
            // line of its own.
            if first > 0.0
                && laid
                    .first()
                    .is_some_and(|text| text.width() > width - first + 0.01)
            {
                laid = wrapped(painter, text, *face, font, *colour, width, 0.0);
                for (index, text) in laid.into_iter().enumerate() {
                    x = text.width();
                    let _ = index;
                    lines.push(vec![(0.0, text)]);
                }
                continue;
            }
            for (index, text) in laid.into_iter().enumerate() {
                if index == 0 && first > 0.0 {
                    x = first + text.width();
                    if let Some(last) = lines.last_mut() {
                        last.push((first, text));
                    }
                } else {
                    x = text.width();
                    lines.push(vec![(0.0, text)]);
                }
            }
        }
        Self {
            lines,
            line: line_height(font),
        }
    }

    /// One run alone.
    pub(super) fn plain(
        painter: &Painter,
        text: &str,
        face: Face,
        font: f32,
        colour: Color32,
        width: f32,
    ) -> Self {
        Self::runs(painter, &[(text, face, colour)], font, width)
    }

    /// How tall it stands.
    pub(super) fn height(&self) -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let lines = self.lines.len() as f32;
        lines * self.line
    }

    /// Paints it from `at`; says how tall it stood.
    pub(super) fn paint(&self, painter: &Painter, at: Pos2) -> f32 {
        let mut y = at.y;
        for line in &self.lines {
            for (x, text) in line {
                text.paint_in_line(painter, pos2(at.x + x, y), self.line);
            }
            y += self.line;
        }
        self.height()
    }
}

/// Which edge a banner has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Edge {
    Warn,
    Bad,
}

/// The room a banner leaves its words beside its glyph: its edges, its
/// padding (8 px above and below, 12 px beside), the glyph and its gap
/// (8 px).
pub(super) fn banner_room(width: f32) -> f32 {
    width - 3.0 - 1.0 - 2.0 * SPACE[5] - size::BODY - SPACE[3]
}

/// A banner of paragraphs beside a glyph, 4 px apart, from `top`, `width`
/// wide; says how tall it stood.
#[expect(clippy::too_many_arguments, reason = "its place, its words, its kind")]
pub(super) fn banner(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    paragraphs: &[Para],
    edge: Edge,
    glyph: Icon,
    palette: &Palette,
) -> f32 {
    let painter = ui.painter();
    let inner: f32 = paragraphs.iter().map(Para::height).sum::<f32>()
        + crate::shell::gaps(paragraphs.len(), SPACE[1]);
    let height = inner + 2.0 * SPACE[3] + 2.0;
    let rect = Rect::from_min_size(pos2(left, top), vec2(width, height));
    // A bad one says what went wrong as it appears, as an alert.
    if matches!(edge, Edge::Bad) {
        crate::shell::access::live(ui, rect, crate::shell::access::Tone::Alert);
    }
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(look::RADIUS), palette.bg_panel);
    painter.rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );
    let colour = match edge {
        Edge::Warn => palette.warn,
        Edge::Bad => palette.bad,
    };
    painter.rect_filled(
        snapped(ui, Rect::from_min_size(rect.min, vec2(3.0, height))),
        CornerRadius {
            nw: 6,
            sw: 6,
            ne: 0,
            se: 0,
        },
        colour,
    );
    let x = left + 3.0 + SPACE[5];
    let mut y = top + 1.0 + SPACE[3];
    // The glyph a fifth of an em down, in the edge's colour.
    icons::paint(
        ui,
        glyph,
        Rect::from_min_size(pos2(x, y + 0.2 * size::BODY), vec2(size::BODY, size::BODY)),
        colour,
    );
    let words = x + size::BODY + SPACE[3];
    for (index, paragraph) in paragraphs.iter().enumerate() {
        if index > 0 {
            y += SPACE[1];
        }
        y += paragraph.paint(painter, pos2(words, y));
    }
    height
}

/// The choice of speed sensor: its names, which is chosen, and the value
/// each stands for.
pub(super) struct Choice {
    pub(super) names: Vec<String>,
    pub(super) values: Vec<String>,
    pub(super) chosen: usize,
}

impl Choice {
    /// The speeds as the choice lists them, with an empty "choose" first
    /// where nothing is offered first (`CHOOSE_TACHOMETER`).
    pub(super) fn of(
        speeds: &[&SensorInfo],
        empty: Option<&str>,
        label: &dyn Fn(&SensorInfo) -> String,
        chosen: &str,
    ) -> Self {
        let mut names = Vec::new();
        let mut values = Vec::new();
        if let Some(empty) = empty {
            names.push(empty.to_owned());
            values.push(String::new());
        }
        for sensor in speeds {
            names.push(label(sensor));
            values.push(sensor.id.clone());
        }
        let chosen = values.iter().position(|value| value == chosen).unwrap_or(0);
        Self {
            names,
            values,
            chosen,
        }
    }
}

/// A choice in a dialog at the body's size (4 px above and below, 6 px
/// beside); says the value picked this frame.
pub(super) fn choose(
    ui: &Ui,
    id: Id,
    rect: Rect,
    choice: &Choice,
    enabled: bool,
    palette: &Palette,
    focus: &mut Focus,
) -> Option<String> {
    let picked = select::show_kept_quiet(
        ui,
        id,
        rect,
        &Select {
            names: &choice.names,
            chosen: choice.chosen,
            enabled,
            groups: &[],
        },
        palette,
        focus,
        select::Look {
            font: size::BODY,
            behind: Some(palette.bg_panel),
        },
    )
    .and_then(|picked| choice.values.get(picked).cloned());
    // Ringed whenever it has the keyboard, as a choice is.
    focus.ring_focused(ui, id, crate::shell::focus::Ring::around(rect, 4.0));
    picked
}

/// A choice's height at the body's size.
pub(super) const CHOICE_HEIGHT: f32 = select::SETTINGS_HEIGHT;

/// The gaps of a labelled field: 4 px between its rows, 10 px between its
/// columns.
pub(super) const FIELD_ROW_GAP: f32 = SPACE[1];
pub(super) const FIELD_COLUMN_GAP: f32 = SPACE[4];

/// The foot's room above it.
pub(super) const FOOT_ABOVE: f32 = SPACE[7];

/// Draws the foot from `top`: the buttons at its right end, and the reason
/// the start is held at its left where there is one (at least 16 em wide,
/// its own line where that does not fit beside them); says which
/// button was set off and how tall the foot stood.
pub(super) fn foot(
    dialog: &Dialog,
    top: f32,
    hint: Option<&str>,
    actions: &[(Id, Action<'_>)],
    palette: &Palette,
    focus: &mut Focus,
) -> (Option<usize>, f32) {
    let painter = &dialog.painter;
    let width = dialog.inner.width();
    let buttons = actions
        .iter()
        .map(|(_, action)| dialog.action_width(action))
        .sum::<f32>()
        + crate::shell::gaps(actions.len(), FOOT_GAP);
    let basis = 16.0 * size::NOTE;
    let row = shell::action_height();
    let (hint_lines, beside) = hint.map_or((None, true), |hint| {
        let beside = basis + FOOT_GAP + buttons <= width + 0.01;
        let room = if beside {
            width - buttons - FOOT_GAP
        } else {
            width
        };
        (
            Some(Para::plain(
                painter,
                hint,
                Face::Body,
                size::NOTE,
                palette.ink_faint,
                room,
            )),
            beside,
        )
    });
    let (buttons_top, height) = match &hint_lines {
        Some(lines) if beside => {
            let tall = lines.height().max(row);
            lines.paint(
                painter,
                pos2(dialog.inner.min.x, top + (tall - lines.height()) / 2.0),
            );
            (top + (tall - row) / 2.0, tall)
        }
        Some(lines) => {
            lines.paint(painter, pos2(dialog.inner.min.x, top));
            let below = top + lines.height() + FOOT_GAP;
            (below, lines.height() + FOOT_GAP + row)
        }
        None => (top, row),
    };
    (dialog.foot(buttons_top, actions, palette, focus), height)
}

/// Where the next part of a dialog begins, with the margins of the parts
/// collapsed as adjoining margins of blocks collapse: the larger
/// of the margin under the last part and the margin over the next, never
/// both. An empty part - the outcome with nothing to say - lets them meet.
#[derive(Debug, Clone, Copy)]
pub(super) struct Flow {
    pub(super) y: f32,
    margin: f32,
}

impl Flow {
    /// The flow from `y`, the margin under what stands there still open.
    pub(super) const fn at(y: f32, margin: f32) -> Self {
        Self { y, margin }
    }

    /// The top of a part with `margin` over it.
    pub(super) fn top(&mut self, margin: f32) -> f32 {
        self.y += self.margin.max(margin);
        self.margin = 0.0;
        self.y
    }

    /// Where the top of a part with `margin` over it would stand, the flow
    /// not moved.
    pub(super) fn peek(self, margin: f32) -> f32 {
        self.y + self.margin.max(margin)
    }

    /// The part placed was `height` tall, `margin` under it.
    pub(super) fn past(&mut self, height: f32, margin: f32) {
        self.y += height;
        self.margin = margin;
    }
}

/// The keyboard as the view of a dialog changes under it (`settle`): where
/// the view is another than the frame before and the focus went with the
/// old one, the new view's starting point `landing` takes it.
pub(super) fn settle(ui: &Ui, id: Id, view: u8, landing: Option<Id>, focus: &mut Focus) {
    let key = id.with("view");
    let before = ui.data(|data| data.get_temp::<u8>(key));
    if before.is_some_and(|before| before != view)
        && let Some(landing) = landing
    {
        focus.trap_settle(ui, landing);
    }
    ui.data_mut(|data| data.insert_temp(key, view));
}
