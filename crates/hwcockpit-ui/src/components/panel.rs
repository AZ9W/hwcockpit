// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A card of a page whose height is known only once its content is drawn -
//! `bg_panel` inside an edge of `line` with the window's corner - and the
//! band of its head - `bg_sunken` over a line of `line_soft`.
//!
//! The ground is reserved before the content is painted ([`ground`]) and
//! set once the card's height is known ([`frame`]), so that it lies under
//! what was painted on it; the head's band likewise ([`head`]).

use egui::layers::ShapeIdx;
use egui::{Rect, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::look::{self, Palette, SPACE, size};
use crate::shell::text::{Face, line_height, wrapped};
use crate::shell::{radius, snapped};

/// Reserves the place of a ground under everything painted after it.
pub(crate) fn ground(ui: &Ui) -> ShapeIdx {
    ui.painter().add(Shape::Noop)
}

/// Sets the card's ground and draws its edge.
pub(crate) fn frame(ui: &Ui, ground: ShapeIdx, card: Rect, palette: &Palette) {
    let boxed = snapped(ui, card);
    ui.painter().set(
        ground,
        Shape::Rect(egui::epaint::RectShape::filled(
            boxed,
            radius(look::RADIUS),
            palette.bg_panel,
        )),
    );
    ui.painter().rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );
}

/// The head's band from `left` and `width` inside the card's edge, from
/// `top` down to `bottom`, and the line of `line_soft` under it: set into
/// `ground` where one was reserved, else painted now.
pub(crate) fn head(
    ui: &Ui,
    ground: Option<ShapeIdx>,
    left: f32,
    width: f32,
    top: f32,
    bottom: f32,
    palette: &Palette,
) {
    let painter = ui.painter();
    let band = snapped(
        ui,
        Rect::from_min_max(pos2(left, top), pos2(left + width, bottom)),
    );
    match ground {
        Some(ground) => painter.set(ground, Shape::rect_filled(band, 0.0, palette.bg_sunken)),
        None => {
            painter.rect_filled(band, 0.0, palette.bg_sunken);
        }
    }
    painter.rect_filled(
        snapped(
            ui,
            Rect::from_min_max(pos2(left, bottom), pos2(left + width, bottom + 1.0)),
        ),
        0.0,
        palette.line_soft,
    );
}

/// A card that says why a page has nothing to show: the
/// sentence in `ink_faint`, in the body's type, padded 12 px inside
/// the card's edge, across `column` from `top`. Says how tall it came out.
pub(crate) fn sentence(ui: &Ui, column: Rect, top: f32, said: &str, palette: &Palette) -> f32 {
    let painter = ui.painter();
    let line = line_height(size::BODY);
    let pad = SPACE[5];
    let lines = wrapped(
        painter,
        said,
        Face::Body,
        size::BODY,
        palette.ink_faint,
        column.width() - 2.0 * (pad + 1.0),
        0.0,
    );
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let height = 2.0 * (pad + 1.0) + line * lines.len() as f32;
    let ground = ground(ui);
    let card = Rect::from_min_size(pos2(column.min.x, top), vec2(column.width(), height));
    frame(ui, ground, card, palette);
    let mut y = top + 1.0 + pad;
    for text in &lines {
        text.paint_in_line(painter, pos2(column.min.x + 1.0 + pad, y), line);
        y += line;
    }
    height
}
