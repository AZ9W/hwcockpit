// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A box that scrolls what it holds in itself, down or across, where it has
//! a height or a width it cannot pass: `main`, the side bar's entries, the
//! sheets, the dialogs' bodies and the wide tables.
//!
//! One box, one [`Scroller`]: opened before what it holds is drawn, it says
//! how far that is moved ([`Scroller::offset`]), takes the wheel over the box
//! (sideways the wheel with Shift, which egui hands over as a sideways
//! turn), keeps what is drawn in it inside its edges, the rings of
//! its controls with it ([`Focus::clip`]), and once what it holds is drawn
//! brings a control the keyboard went to into sight ([`Focus::arrived_in`]).
//! Every box round a control the keyboard reaches scrolls, whether a key or
//! the window moved it there; that is one mechanism here, not one per
//! place.
//!
//! Where a box keeps its offset itself - the board's list - it hands it in
//! ([`Scroller::open`]) and takes it back ([`Scroller::end`]); a box that
//! keeps nothing of its own has it kept in egui's memory under its id
//! ([`Scroller::kept`]), and starts at its top again when it was not drawn
//! in the frame before.
//!
//! # The scroll bar
//!
//! Every box whose content is longer than it shows a bar, and one whose
//! content fits shows none: [`Scroller::end`] draws it for every box opened
//! here, and the boxes that scroll by themselves draw the same bar through
//! [`bar`] - `main` (`shell.rs`), the log's list
//! (`components/log_lines.rs`), a menu (`components/menu.rs`), the report's
//! text (`pages/settings/report_dialog.rs`), the picked log line
//! (`pages/logs/line.rs`), the command palette's list
//! (`shell/command_palette.rs`) and the curve editor's list of sensors
//! (`pages/curve_editor/curve_sensor.rs`).
//!
//! - **Where**: inside its box along the far edge - the right one for a box
//!   that scrolls down, the foot for one that scrolls across -, in a strip
//!   [`ROOM`] wide ([`strip`]), its track [`INSET`] short of the box's ends.
//!   The bar never covers content: the box leaves the strip free, in its own
//!   padding where that is wide enough, and otherwise by laying its content
//!   out that much narrower (or lower) where it scrolls, decided from the
//!   content's length before anything is drawn ([`scrolls`], [`reserved`]),
//!   so that one frame lays out as the next. `main` keeps its 15 px for it
//!   on every page (`GUTTER` in `shell.rs`).
//! - **How it looks**: no arrows; a thumb with round ends [`REST`] wide,
//!   [`HOT`] wide while the pointer is over the bar or the thumb is dragged,
//!   growing over [`GROW`] and at once where the window moves nothing
//!   (`look::still`); at least [`LEAST`] long, as long as the share of the
//!   content shown and standing where the offset puts it ([`thumb`]). The
//!   track is not drawn at rest and drawn in `line_soft` under the pointer.
//!   The thumb is `line_strong` - the colour of what can be used, 3:1 on
//!   every ground - and `ink_faint` under the pointer. In a contrast theme
//!   it is `CanvasText`, `Highlight` under the pointer, and the track an
//!   edge of `GrayText` (`look::track_edge`).
//! - **What it does**: dragging the thumb scrolls by as much of the content
//!   as the thumb moved of its track; a press on the track beside the thumb
//!   pages by the box's length towards the press. The pointer over the bar
//!   finds the bar and nothing beneath; the wheel over it scrolls the box as
//!   anywhere over the box. It is no stop of Tab's and takes no key.
//! - **To a screen reader**: a scroll bar (`Role::ScrollBar`), down or
//!   across, whose value is how far the box is scrolled between nought and
//!   how far it can be, in points; it offers nothing to be done and takes
//!   no focus. What is scrolled out of sight is in the tree all the same
//!   (`access::view`), so the bar only says where the box stands.

use std::time::Duration;

use egui::accesskit::Orientation;
use egui::{CornerRadius, Id, LayerId, Rect, Sense, Stroke, StrokeKind, Ui, pos2};

use super::access::{self, Told};
use super::focus::{Focus, Region};
use crate::look::{self, Palette};

/// How wide the strip is that a bar stands in, across its box: as wide as
/// its thumb under the pointer.
pub(crate) const ROOM: f32 = 10.0;

/// How wide the thumb is at rest.
pub(crate) const REST: f32 = 6.0;

/// How wide the thumb is under the pointer or while it is dragged.
pub(crate) const HOT: f32 = 10.0;

/// How long the thumb is at the least: a pointer target's length
/// (`look::TARGET`).
pub(crate) const LEAST: f32 = look::TARGET;

/// How far the track stops short of the box's two ends.
pub(crate) const INSET: f32 = 2.0;

/// How long the thumb takes to grow under the pointer, and to shrink back.
pub(crate) const GROW: Duration = Duration::from_millis(120);

/// Which way a box scrolls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Axis {
    /// Up and down.
    Down,
    /// Sideways.
    Across,
}

/// A box that scrolls, between being opened and its content being drawn.
#[derive(Debug)]
#[must_use = "a scroller is ended once what it holds is drawn"]
pub(crate) struct Scroller {
    id: Id,
    view: Rect,
    /// The box as it is seen, cut by what holds it: where its bar is drawn
    /// and takes the pointer.
    clip: Rect,
    layer: LayerId,
    axis: Axis,
    most: f32,
    offset: f32,
    region: Region,
    /// The id it is kept under in egui's memory, where it keeps its offset
    /// there.
    kept: Option<Id>,
    /// The box, open to the screen reader's tree while what it holds is
    /// drawn: a node scrolled out of sight stays in what it is drawn in
    /// (`access::view`).
    _viewed: access::Viewed,
}

/// What egui's memory holds of a box: how far it is scrolled, and the pass
/// it was drawn in last.
#[derive(Debug, Clone, Copy, Default)]
struct Kept {
    offset: f32,
    pass: u64,
}

impl Scroller {
    /// Opens a box seen through `view` whose content is `content` long along
    /// `axis`, scrolled by `offset`: moved by the wheel over the box, held
    /// between its top and its foot, and its edges the clip of the rings
    /// drawn in it. Its bar is known by `id`, and stands in the box's strip
    /// ([`strip`]), which what the box holds leaves free.
    pub(crate) fn open(
        ui: &Ui,
        id: Id,
        view: Rect,
        content: f32,
        offset: f32,
        axis: Axis,
        focus: &mut Focus,
    ) -> Self {
        let most = most(content, length(view, axis));
        let wheel = if most > 0.0 && ui.rect_contains_pointer(view) {
            ui.input(|input| match axis {
                Axis::Down => input.smooth_scroll_delta.y,
                Axis::Across => input.smooth_scroll_delta.x,
            })
        } else {
            0.0
        };
        let offset = (offset - wheel).clamp(0.0, most);
        if wheel != 0.0 {
            ui.ctx().request_repaint();
        }
        let clip = view.intersect(ui.clip_rect());
        focus.clip(ui, clip);
        Self {
            id,
            view,
            clip,
            layer: ui.layer_id(),
            axis,
            most,
            offset,
            region: focus.region(),
            kept: None,
            _viewed: access::view(ui, view),
        }
    }

    /// The same for a box whose offset egui's memory keeps under `id`.
    pub(crate) fn kept(
        ui: &Ui,
        id: Id,
        view: Rect,
        content: f32,
        axis: Axis,
        focus: &mut Focus,
    ) -> Self {
        let pass = ui.ctx().cumulative_pass_nr();
        let kept = ui
            .data(|data| data.get_temp::<Kept>(id))
            .filter(|kept| kept.pass + 2 >= pass)
            .unwrap_or_default();
        let mut scroller = Self::open(ui, id, view, content, kept.offset, axis, focus);
        scroller.kept = Some(id);
        ui.data_mut(|data| {
            data.insert_temp(
                id,
                Kept {
                    offset: scroller.offset,
                    pass,
                },
            );
        });
        scroller
    }

    /// How far what the box holds is moved back along its axis.
    pub(crate) fn offset(&self) -> f32 {
        self.offset
    }

    /// Brings `target`, drawn this frame, into sight from the next one: by
    /// the least that shows it whole.
    pub(crate) fn reveal(&mut self, target: Rect) {
        let (start, end) = span(self.view, self.axis);
        let (from, to) = span(target, self.axis);
        self.offset = nearest(self.offset, (start, end), (from, to)).clamp(0.0, self.most);
    }

    /// After what the box holds is drawn: the control the keyboard went to
    /// brought into sight, the clip let go, and the box's bar drawn over its
    /// strip where it scrolls ([`bar`]); says how far the box is scrolled
    /// for the next frame, which is drawn at once where that moved.
    pub(crate) fn end(self, ui: &Ui, palette: &Palette, focus: &mut Focus) -> f32 {
        focus.unclip();
        let mut offset = self.offset;
        if let Some(target) = focus.arrived_in(ui, self.region) {
            let (start, end) = span(self.view, self.axis);
            let (from, to) = span(target, self.axis);
            offset = brought(offset, (start, end), (from, to)).clamp(0.0, self.most);
        }
        offset = bar(
            ui,
            &Bar {
                id: self.id.with("bar"),
                layer: self.layer,
                strip: strip(self.view, self.axis),
                clip: self.clip,
                axis: self.axis,
                length: length(self.view, self.axis),
                most: self.most,
            },
            offset,
            palette,
        );
        if (offset - self.offset).abs() > f32::EPSILON {
            ui.ctx().request_repaint();
        }
        if let Some(id) = self.kept {
            let pass = ui.ctx().cumulative_pass_nr();
            ui.data_mut(|data| data.insert_temp(id, Kept { offset, pass }));
        }
        offset
    }
}

/// A part of `ui`'s layer cut at `view`, named `id`: where a box that
/// scrolls draws what it holds.
pub(crate) fn inside(ui: &Ui, id: Id, view: Rect) -> Ui {
    let mut inside = Ui::new(
        ui.ctx().clone(),
        id,
        egui::UiBuilder::new()
            .layer_id(ui.layer_id())
            .max_rect(view),
    );
    inside.set_clip_rect(view.intersect(ui.clip_rect()));
    inside
}

/// How far a box of `length` scrolls for a content of `content`, in whole
/// pixels: the content's length less the box's.
pub(crate) fn most(content: f32, length: f32) -> f32 {
    (content.round() - length.round()).max(0.0)
}

/// Whether a box of `length` scrolls a content of `content`, and so shows
/// its bar.
pub(crate) fn scrolls(content: f32, length: f32) -> bool {
    most(content, length) > 0.0
}

/// How much narrower (or lower) a box lays out what it holds for its bar,
/// where its own padding on that side is `padding`: what the strip takes
/// beyond the padding while the box scrolls, nothing while it does not.
pub(crate) fn reserved(content: f32, length: f32, padding: f32) -> f32 {
    if scrolls(content, length) {
        (ROOM - padding).max(0.0)
    } else {
        0.0
    }
}

/// The strip along the far edge of `view`, inside it, where the bar of a
/// box that scrolls along `axis` stands: the right edge of one that
/// scrolls down, the foot of one that scrolls across; [`ROOM`] wide.
pub(crate) fn strip(view: Rect, axis: Axis) -> Rect {
    match axis {
        Axis::Down => Rect::from_min_max(pos2(view.max.x - ROOM, view.min.y), view.max),
        Axis::Across => Rect::from_min_max(pos2(view.min.x, view.max.y - ROOM), view.max),
    }
}

/// Where the thumb stands along a track from `track.0` to `track.1`, for a
/// box `length` long that scrolls by `most` and is scrolled by `offset`:
/// as long as the share of the content the box shows and no shorter than
/// [`LEAST`] (nor longer than the track), moved along the rest of the track
/// as far as the offset is along `most`.
pub(crate) fn thumb(track: (f32, f32), length: f32, most: f32, offset: f32) -> (f32, f32) {
    let (start, end) = track;
    let room = (end - start).max(0.0);
    let whole = length + most;
    let share = if whole > 0.0 { length / whole } else { 1.0 };
    let long = (room * share).max(LEAST).min(room);
    let along = if most > 0.0 {
        (offset / most).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let at = start + (room - long) * along;
    (at, at + long)
}

/// How far a drag of the thumb by `moved` along its track scrolls the box:
/// as much of `most` as `moved` is of the room the thumb travels.
pub(crate) fn dragged_by(moved: f32, track: (f32, f32), thumb: (f32, f32), most: f32) -> f32 {
    let travel = (track.1 - track.0) - (thumb.1 - thumb.0);
    if travel > 0.0 {
        moved * most / travel
    } else {
        0.0
    }
}

/// Where a press on the track at `at`, beside the thumb, scrolls a box
/// scrolled by `offset`: by the box's `length` towards the press, within
/// nought and `most`. A press on the thumb moves nothing.
pub(crate) fn paged(at: f32, thumb: (f32, f32), offset: f32, length: f32, most: f32) -> f32 {
    if at < thumb.0 {
        (offset - length).clamp(0.0, most)
    } else if at > thumb.1 {
        (offset + length).clamp(0.0, most)
    } else {
        offset
    }
}

/// One box's bar, as it is drawn this frame.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bar {
    /// What it is known by: its drag, its growth and its node.
    pub(crate) id: Id,
    /// The layer the box is drawn on.
    pub(crate) layer: LayerId,
    /// The strip it stands in ([`strip`]).
    pub(crate) strip: Rect,
    /// What the box is seen through: the bar is cut there, and takes the
    /// pointer only there.
    pub(crate) clip: Rect,
    pub(crate) axis: Axis,
    /// How long the box is along its axis.
    pub(crate) length: f32,
    /// How far the box scrolls.
    pub(crate) most: f32,
}

/// Where a drag of the thumb started: the offset then, and the pointer's
/// place along the axis.
#[derive(Debug, Clone, Copy)]
struct Grip {
    offset: f32,
    pointer: f32,
}

/// Draws the bar of a box scrolled by `offset`, where it scrolls, and does
/// what the pointer asks of it: a drag of the thumb, a press on the track.
/// Says how far the box is scrolled from then on - `offset` where the bar
/// moved nothing, or where the box does not scroll and no bar is drawn.
pub(crate) fn bar(ui: &Ui, bar: &Bar, offset: f32, palette: &Palette) -> f32 {
    let ctx = ui.ctx();
    let shown = bar.strip.intersect(bar.clip);
    if bar.most <= 0.0 || !shown.is_positive() {
        ctx.data_mut(|data| data.remove::<Grip>(bar.id));
        return offset;
    }
    let mut place = Ui::new(
        ctx.clone(),
        bar.id.with("place"),
        egui::UiBuilder::new().layer_id(bar.layer).max_rect(shown),
    );
    place.set_clip_rect(shown);
    // Drag alone, no press: it takes the press at once, and is no stop of
    // egui's focus.
    let response = place.interact(shown, bar.id, Sense::DRAG);
    let track = span(bar.strip, bar.axis);
    let track = (track.0 + INSET, track.1 - INSET);
    let along = |at: egui::Pos2| match bar.axis {
        Axis::Down => at.y,
        Axis::Across => at.x,
    };
    let mut offset = offset.clamp(0.0, bar.most);
    let was = offset;
    let before = thumb(track, bar.length, bar.most, offset);
    if response.drag_started()
        && let Some(at) = response.interact_pointer_pos()
    {
        let at = along(at);
        if at >= before.0 && at <= before.1 {
            ctx.data_mut(|data| {
                data.insert_temp(
                    bar.id,
                    Grip {
                        offset,
                        pointer: at,
                    },
                );
            });
        } else {
            offset = paged(at, before, offset, bar.length, bar.most);
        }
    } else if response.dragged()
        && let Some(at) = response.interact_pointer_pos()
        && let Some(grip) = ctx.data(|data| data.get_temp::<Grip>(bar.id))
    {
        let moved = along(at) - grip.pointer;
        offset = (grip.offset + dragged_by(moved, track, before, bar.most)).clamp(0.0, bar.most);
    }
    if !response.dragged() && !response.drag_started() {
        ctx.data_mut(|data| data.remove::<Grip>(bar.id));
    }
    let gripped = ctx.data(|data| data.get_temp::<Grip>(bar.id)).is_some();
    let hot = response.hovered() || gripped;
    let grown = ctx.animate_bool_with_time_and_easing(
        bar.id.with("grown"),
        hot,
        look::lasting(ctx, GROW).as_secs_f32(),
        look::ease_out,
    );
    if (offset - was).abs() > f32::EPSILON {
        ctx.request_repaint();
    }

    paint(ctx, bar, shown, track, offset, (hot, grown), palette);

    // A scroll bar to a screen reader, down or across, at how far the box
    // is scrolled; nothing to be done with it.
    Told::new(egui::Role::ScrollBar)
        .numeric(f64::from(offset), 0.0, f64::from(bar.most))
        .oriented(match bar.axis {
            Axis::Down => Orientation::Vertical,
            Axis::Across => Orientation::Horizontal,
        })
        .at(&place, bar.id.with("node"), shown);
    offset
}

/// Paints a bar seen through `shown`: the track under the pointer, `grown`
/// of the way from at rest to under the pointer, and the thumb at `offset`
/// in its colour, `hot` while the pointer is on the bar or the thumb is
/// dragged.
fn paint(
    ctx: &egui::Context,
    bar: &Bar,
    shown: Rect,
    track: (f32, f32),
    offset: f32,
    state: (bool, f32),
    palette: &Palette,
) {
    let painter = ctx.layer_painter(bar.layer).with_clip_rect(shown);
    let (hot, grown) = state;
    let across = |rect: Rect, wide: f32| -> Rect {
        match bar.axis {
            Axis::Down => {
                let middle = rect.center().x;
                Rect::from_min_max(
                    pos2(middle - wide / 2.0, rect.min.y),
                    pos2(middle + wide / 2.0, rect.max.y),
                )
            }
            Axis::Across => {
                let middle = rect.center().y;
                Rect::from_min_max(
                    pos2(rect.min.x, middle - wide / 2.0),
                    pos2(rect.max.x, middle + wide / 2.0),
                )
            }
        }
    };
    let laid = |from: f32, to: f32| match bar.axis {
        Axis::Down => Rect::from_min_max(pos2(bar.strip.min.x, from), pos2(bar.strip.max.x, to)),
        Axis::Across => Rect::from_min_max(pos2(from, bar.strip.min.y), pos2(to, bar.strip.max.y)),
    };
    let wide = REST + (HOT - REST) * grown;
    let corner = CornerRadius::same(round_end(wide / 2.0));
    if grown > 0.0 {
        let track_rect = across(laid(track.0, track.1), HOT);
        let round = CornerRadius::same(round_end(HOT / 2.0));
        if let Some(system) = palette.forced {
            painter.rect_stroke(
                track_rect,
                round,
                Stroke::new(1.0, system.gray_text),
                StrokeKind::Inside,
            );
        } else {
            painter.rect_filled(track_rect, round, palette.line_soft.gamma_multiply(grown));
        }
    }
    let (from, to) = thumb(track, bar.length, bar.most, offset);
    let colour = match palette.forced {
        Some(system) if hot => system.highlight,
        Some(system) => system.canvas_text,
        None if hot => palette.ink_faint,
        None => palette.line_strong,
    };
    painter.rect_filled(across(laid(from, to), wide), corner, colour);
}

/// A corner in points as egui's byte.
fn round_end(points: f32) -> u8 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to a byte"
    )]
    let byte = points.round().clamp(0.0, 255.0) as u8;
    byte
}

fn length(rect: Rect, axis: Axis) -> f32 {
    match axis {
        Axis::Down => rect.height(),
        Axis::Across => rect.width(),
    }
}

fn span(rect: Rect, axis: Axis) -> (f32, f32) {
    match axis {
        Axis::Down => (rect.min.y, rect.max.y),
        Axis::Across => (rect.min.x, rect.max.x),
    }
}

/// Where a box scrolled by `offset` moves so that a control at `target`
/// (as drawn at that offset) stands in its `view`: not at all where the
/// control is whole in sight; by the least that shows it where part of it
/// is; its middle to the view's where none of it is. In whole pixels.
/// Measured on 2026-11-02: Tab through the
/// side bar's entries in a window 400 high scrolled a cut entry by the 31 px
/// that showed it, and an entry out of sight to the middle of the list.
pub(crate) fn brought(offset: f32, view: (f32, f32), target: (f32, f32)) -> f32 {
    let (start, end) = view;
    let (from, to) = target;
    if from >= start && to <= end {
        return offset;
    }
    if to > start && from < end {
        return nearest(offset, view, target);
    }
    (offset + f32::midpoint(from, to) - f32::midpoint(start, end)).round()
}

/// The least move that shows `target` whole, or its start where it is
/// longer than the view.
fn nearest(offset: f32, view: (f32, f32), target: (f32, f32)) -> f32 {
    let (start, end) = view;
    let (from, to) = target;
    if from >= start && to <= end {
        offset
    } else if from < start || to - from > end - start {
        (offset + from - start).round()
    } else {
        (offset + to - end).round()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The side bar's entries in a window 400 high, Tab through them
    /// (measured on 2026-11-02): the list from 52.39, 278.61 high. An entry
    /// whole in sight stays; "Datenträger", cut at 330.05 to 362.35, came up
    /// by 31; "Netzwerk", out of sight at 333.34, came to the middle - 189
    /// from 31; `main` with its 72 px kept free at the foot did the same.
    #[test]
    fn a_control_the_keyboard_reaches_is_brought_in_as_measured() {
        let view = (52.39, 52.39 + 278.61);
        assert_eq!(brought(0.0, view, (124.63, 156.93)), 0.0);
        assert_eq!(brought(0.0, view, (330.05, 362.35)), 31.0);
        assert_eq!(brought(31.0, view, (333.34, 365.64)), 189.0);
        // Above the view: the nearest edge, its top.
        assert_eq!(brought(189.0, view, (40.0, 72.0)), 177.0);
        // `main` at 1240 by 500, 72 px kept for the toasts: "Speichern" out
        // of sight at 560.3 came to 209.3, its middle at the view's.
        let main = (52.39, 52.39 + 417.61 - 72.0);
        assert_eq!(brought(205.0, main, (560.3, 592.6)), 556.0);
    }

    #[test]
    fn nearest_moves_by_the_least_that_shows_the_whole() {
        let view = (0.0, 100.0);
        assert_eq!(nearest(10.0, view, (20.0, 40.0)), 10.0);
        assert_eq!(nearest(10.0, view, (90.0, 130.0)), 40.0);
        assert_eq!(nearest(10.0, view, (-15.0, 5.0)), -5.0);
        // Longer than the view: its start.
        assert_eq!(nearest(0.0, view, (50.0, 250.0)), 50.0);
    }

    #[test]
    fn a_box_scrolls_by_whole_pixels_and_not_where_it_all_fits() {
        assert_eq!(most(198.0, 84.22), 114.0);
        assert_eq!(most(80.0, 84.22), 0.0);
    }

    /// The thumb is the share of the content the box shows, and stands as
    /// far along the rest of its track as the box is scrolled.
    #[test]
    fn the_thumb_is_the_share_shown_and_stands_at_the_offset() {
        // A box 100 long over 400 of content: a quarter of a track of 200.
        assert_eq!(thumb((0.0, 200.0), 100.0, 300.0, 0.0), (0.0, 50.0));
        assert_eq!(thumb((0.0, 200.0), 100.0, 300.0, 300.0), (150.0, 200.0));
        assert_eq!(thumb((10.0, 210.0), 100.0, 300.0, 150.0), (85.0, 135.0));
        // Never shorter than a pointer's target, nor longer than its track.
        assert_eq!(thumb((0.0, 200.0), 10.0, 9990.0, 0.0), (0.0, LEAST));
        assert_eq!(thumb((0.0, 200.0), 10.0, 9990.0, 9990.0), (176.0, 200.0));
        assert_eq!(thumb((0.0, 20.0), 100.0, 300.0, 0.0), (0.0, 20.0));
    }

    /// A drag of the thumb moves the content as far as the thumb moved of
    /// the room it travels; a press beside it pages by the box's length.
    #[test]
    fn a_drag_scrolls_by_the_share_moved_and_a_press_pages() {
        // A thumb of 50 on a track of 200 travels 150 for the box's 300.
        assert!((dragged_by(15.0, (0.0, 200.0), (0.0, 50.0), 300.0) - 30.0).abs() < 1e-4);
        assert!(dragged_by(15.0, (0.0, 20.0), (0.0, 20.0), 300.0).abs() < 1e-4);
        assert!((paged(180.0, (0.0, 50.0), 0.0, 100.0, 300.0) - 100.0).abs() < 1e-4);
        assert!((paged(10.0, (50.0, 100.0), 120.0, 100.0, 300.0) - 20.0).abs() < 1e-4);
        assert!((paged(190.0, (100.0, 150.0), 250.0, 100.0, 300.0) - 300.0).abs() < 1e-4);
        assert!((paged(60.0, (50.0, 100.0), 120.0, 100.0, 300.0) - 120.0).abs() < 1e-4);
    }

    /// The strip stands inside the box at its far edge; a box gives it what
    /// its padding leaves it short of, and only while it scrolls.
    #[test]
    fn the_strip_stands_at_the_far_edge_and_takes_room_only_while_it_scrolls() {
        let view = Rect::from_min_max(pos2(10.0, 20.0), pos2(110.0, 220.0));
        assert_eq!(
            strip(view, Axis::Down),
            Rect::from_min_max(pos2(100.0, 20.0), pos2(110.0, 220.0))
        );
        assert_eq!(
            strip(view, Axis::Across),
            Rect::from_min_max(pos2(10.0, 210.0), pos2(110.0, 220.0))
        );
        assert!((reserved(300.0, 200.0, 4.0) - 6.0).abs() < 1e-4);
        assert!(reserved(300.0, 200.0, 16.0).abs() < 1e-4);
        assert!(reserved(200.2, 200.0, 4.0).abs() < 1e-4);
    }
}

/// The bars on the tests' window, against the made-up service
/// (`testing.rs`).
#[cfg(test)]
#[cfg(feature = "mock")]
mod on_the_window {
    use egui::accesskit::Role;
    use egui::{Rect, pos2};

    use super::{HOT, INSET, REST, thumb};
    use crate::look;
    use crate::mock::address::Address;
    use crate::shell::GUTTER;
    use crate::testing::{Opening, Widget, Window};

    /// The bar standing in `main`'s gutter, if one does.
    fn main_bar(window: &Window) -> Option<Widget> {
        let main = window.find(Role::Main, "").rect;
        window.find_all(Role::ScrollBar).into_iter().find(|bar| {
            bar.rect.min.x >= main.max.x - GUTTER - 0.01 && bar.rect.max.x <= main.max.x + 0.01
        })
    }

    /// The thumb drawn in a bar's box: the filled shape inside it, the last
    /// one painted there.
    fn thumb_of(window: &Window, bar: &Widget) -> Rect {
        window
            .drawn()
            .into_iter()
            .filter(|shape| {
                shape.fill.is_some()
                    && shape.text.is_none()
                    && bar.rect.expand(0.01).contains_rect(shape.rect)
            })
            .map(|shape| shape.rect)
            .next_back()
            .unwrap_or_else(|| panic!("a thumb in {:?}", bar.rect))
    }

    /// A number a node says, in points.
    fn points(number: Option<f64>) -> f32 {
        #[expect(clippy::cast_possible_truncation, reason = "points on a screen")]
        let points = number.unwrap_or_default() as f32;
        points
    }

    /// Where a bar's thumb ought to stand, from what its node says: its
    /// offset and how far it scrolls, along its box less the inset.
    fn reckoned(bar: &Widget) -> (f32, f32) {
        let (offset, most) = (points(bar.number), points(bar.range.1));
        let track = (bar.rect.min.y + INSET, bar.rect.max.y - INSET);
        thumb(track, bar.rect.height(), most, offset)
    }

    /// A page that fits shows no bar, `main` or any other; the same page
    /// in a window too low for it shows one in the gutter, its thumb where
    /// the offset puts it and as long as the share shown, and the page's
    /// column as wide as in the window where it fits.
    #[test]
    fn a_page_that_fits_has_no_bar_and_one_that_does_not_has_it_in_the_gutter() {
        let tall = Opening::default()
            .size(1240.0, 2400.0)
            .page("system/info")
            .open();
        assert!(tall.find_all(Role::ScrollBar).is_empty(), "nothing scrolls");
        let heading = tall.find(Role::Heading, "HardwareCockpit").rect;

        let mut low = Opening::default()
            .size(1240.0, 520.0)
            .page("system/info")
            .open();
        let bar = main_bar(&low).unwrap_or_else(|| panic!("a bar in the gutter"));
        let main = low.find(Role::Main, "").rect;
        assert!(
            (bar.rect.min.x - (main.max.x - GUTTER)).abs() < 0.01,
            "{bar:?}"
        );
        assert!(
            (bar.rect.height() - main.height()).abs() < 0.01,
            "{bar:?} {main:?}"
        );
        let drawn = thumb_of(&low, &bar);
        let (from, to) = reckoned(&bar);
        assert!(
            (drawn.min.y - from).abs() < 0.01 && (drawn.max.y - to).abs() < 0.01,
            "{drawn:?} {from} {to}"
        );
        assert!((drawn.width() - REST).abs() < 0.01, "at rest: {drawn:?}");
        assert!(
            (drawn.center().x - bar.rect.center().x).abs() < 0.01,
            "in the gutter's middle: {drawn:?}"
        );
        let share = main.height() / (main.height() + points(bar.range.1));
        assert!(((to - from) - (main.height() - 2.0 * INSET) * share).abs() < 0.01);
        // The column keeps its width: the heading stands where it stands
        // in the window the page fits.
        let at = low.find(Role::Heading, "HardwareCockpit").rect;
        assert!(
            (at.min.x - heading.min.x).abs() < 0.01,
            "{at:?} {heading:?}"
        );

        // Scrolled by the wheel, the thumb follows.
        low.wheel(main.center(), egui::vec2(0.0, -120.0));
        low.run(4);
        let bar = main_bar(&low).unwrap_or_else(|| panic!("a bar"));
        assert!(points(bar.number) > 0.0, "{bar:?}");
        let drawn = thumb_of(&low, &bar);
        let (from, _) = reckoned(&bar);
        assert!((drawn.min.y - from).abs() < 0.01, "{drawn:?} {from}");
    }

    /// Dragging the thumb by 60 px scrolls the page by as much of how far
    /// it can scroll as 60 px are of the room the thumb travels; the thumb
    /// is wide while the pointer is on it.
    #[test]
    fn dragging_the_thumb_scrolls_by_the_matching_amount() {
        let mut window = Opening::default()
            .size(1240.0, 520.0)
            .page("system/info")
            .open();
        let bar = main_bar(&window).unwrap_or_else(|| panic!("a bar"));
        let most = points(bar.range.1);
        let (from, to) = reckoned(&bar);
        let travel = (bar.rect.height() - 2.0 * INSET) - (to - from);
        let grip = pos2(bar.rect.center().x, f32::midpoint(from, to));
        window.hover(grip);
        window.run(30);
        let hot = thumb_of(
            &window,
            &main_bar(&window).unwrap_or_else(|| panic!("a bar")),
        );
        assert!(
            (hot.width() - HOT).abs() < 0.01,
            "under the pointer: {hot:?}"
        );
        window.drag(grip, grip + egui::vec2(0.0, 60.0));
        window.run(2);
        let bar = main_bar(&window).unwrap_or_else(|| panic!("a bar"));
        let offset = points(bar.number);
        let wanted = 60.0 * most / travel;
        assert!((offset - wanted).abs() < 0.5, "{offset} against {wanted}");
    }

    /// A press on the track under the thumb pages down by `main`'s height,
    /// and one above it back up.
    #[test]
    fn a_press_on_the_track_pages() {
        let mut window = Opening::default()
            .size(1240.0, 520.0)
            .page("system/info")
            .open();
        let bar = main_bar(&window).unwrap_or_else(|| panic!("a bar"));
        let most = points(bar.range.1);
        let main = window.find(Role::Main, "").rect;
        window.press_at(pos2(bar.rect.center().x, bar.rect.max.y - INSET - 2.0));
        window.run(2);
        let bar = main_bar(&window).unwrap_or_else(|| panic!("a bar"));
        let paged = points(bar.number);
        assert!((paged - main.height().min(most)).abs() < 0.5, "{paged}");
        window.press_at(pos2(bar.rect.center().x, bar.rect.min.y + INSET + 2.0));
        window.run(2);
        let bar = main_bar(&window).unwrap_or_else(|| panic!("a bar"));
        assert!(
            (points(bar.number) - (paged - main.height()).max(0.0)).abs() < 0.5,
            "{bar:?}"
        );
    }

    /// The report's dialog with the made-up report, longer than its box,
    /// shows a bar inside the text's box.
    #[test]
    fn the_report_dialog_shows_a_bar_for_a_long_report() {
        // Opened in a tall window, where the button is in sight, and read
        // in one of the size the window opens in.
        let mut window = Opening::default()
            .address(Address::PLAIN)
            .size(1240.0, 2400.0)
            .page("settings")
            .open();
        window.press(Role::Button, "Bericht erzeugen …");
        for _ in 0..8 {
            let _ = window.answer_from_mock();
            if window.try_find(Role::Button, "Speichern unter …").is_some() {
                break;
            }
            let later = window.time() + 1.0;
            window.run_to(later);
        }
        window.resize(1240.0, 760.0);
        window.run(2);
        let text = window
            .find_all(Role::Document)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("the report's text"))
            .rect;
        let bars: Vec<Widget> = window
            .find_all(Role::ScrollBar)
            .into_iter()
            .filter(|bar| text.expand(0.01).contains_rect(bar.rect))
            .collect();
        assert!(
            bars.iter().any(|bar| bar.rect.height() > bar.rect.width()),
            "a bar down the text: {bars:?}"
        );
        let down = bars
            .iter()
            .find(|bar| bar.rect.height() > bar.rect.width())
            .unwrap_or_else(|| panic!("a bar"));
        assert!(
            (down.rect.max.x - (text.max.x - 1.0)).abs() < 0.01,
            "inside the edge: {down:?}"
        );
    }

    /// In a contrast theme the thumb is the system's text colour, and all
    /// that is painted in the gutter is a system colour.
    #[test]
    fn in_a_contrast_theme_the_bar_is_drawn_in_system_colours() {
        for system in [look::CONTRAST_BLACK, look::CONTRAST_WHITE] {
            let window = Opening::default()
                .size(1240.0, 520.0)
                .page("system/info")
                .forced(system)
                .open();
            let bar = main_bar(&window).unwrap_or_else(|| panic!("a bar"));
            let thumb = window
                .drawn()
                .into_iter()
                .rfind(|shape| {
                    shape.fill.is_some() && bar.rect.expand(0.01).contains_rect(shape.rect)
                })
                .unwrap_or_else(|| panic!("a thumb"));
            assert_eq!(thumb.fill, Some(system.canvas_text));
            let allowed = [
                system.canvas,
                system.canvas_text,
                system.gray_text,
                system.highlight,
            ];
            for colour in window.colours_in(bar.rect.shrink(1.0)) {
                assert!(allowed.contains(&colour), "{colour:?}");
            }
        }
    }
}
