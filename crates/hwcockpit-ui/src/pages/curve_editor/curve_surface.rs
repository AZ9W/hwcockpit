// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panel the curve is drawn on, with its preview (ADR-0111).
//!
//! A head on `bg_sunken` whose parts wrap as a row of parts does - the
//! heading, the choice of what the curve is drawn against, the legend of what
//! is on the surface (pushed to the far end), the preview's tag -, the plot
//! under it, and where its points are moved, how that is done.
//!
//! **The choice is a list of choices, drawn** as the profile switch draws
//! its own (`pages/overview/profile_switch.rs`): at most 24 characters wide,
//! the name cut where it is longer, its list under it on a press.
//!
//! A screen reader reads the legend's texts (`shell/access.rs`). **Not built
//! yet**: the legend as a list.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Id, Painter, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2};

use super::curve_plot::{self, Edit, Plot, PlotState};
use super::workbench::PreviewOption;
use crate::components::tag::Tag;
use crate::look::{self, Palette, mix_srgb, size};
use crate::shell::State;
use crate::shell::focus::Focus;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;
use crate::words::locale::Locale;

/// The head's padding and its gaps between rows and between parts
/// (8 px above and below, 12 px beside; 6 px between rows, 16 px between
/// parts).
const HEAD_Y: f32 = look::SPACE[3];
const HEAD_X: f32 = look::SPACE[5];
const ROW_GAP: f32 = look::SPACE[2];
const PART_GAP: f32 = look::SPACE[7];

/// The legend's gaps (4 px between rows, 14 px between entries) and a swatch's
/// gap to its word (5 px).
const LEGEND_ROW_GAP: f32 = look::SPACE[1];
const LEGEND_GAP: f32 = look::SPACE[6];
const SWATCH_GAP: f32 = 5.0;

/// The select (`components/select.rs`): 24 px high as measured, at most 24
/// characters of its 12 px wide.
const SELECT_HEIGHT: f32 = crate::components::select::HEIGHT;

/// The width of "0" at 12 px of Segoe UI Variable, a character of the
/// select's widest 24: 155.25 / 24, as measured.
const CH_AT_TEXT: f32 = 155.25 / 24.0;

/// The hint under the plot: padded 6 px above, 12 px beside, 10 px below.
const HINT_TOP: f32 = look::SPACE[2];
const HINT_BOTTOM: f32 = look::SPACE[4];

/// What the surface says besides the plot.
#[expect(
    clippy::struct_excessive_bools,
    reason = "one switch per mark the legend names"
)]
pub(crate) struct Surface<'a> {
    pub(crate) kind: &'a str,
    pub(crate) rpm: bool,
    pub(crate) line: bool,
    pub(crate) ghost: bool,
    pub(crate) computed: bool,
    pub(crate) target: bool,
    pub(crate) actual: bool,
    pub(crate) held: bool,
    pub(crate) editable: bool,
    pub(crate) options: &'a [PreviewOption],
    pub(crate) previewed: &'a str,
    pub(crate) preview_name: Option<&'a str>,
}

/// What the surface keeps from frame to frame: the plot's drag and keys,
/// and whether the select's list is open.
#[derive(Debug, Default)]
pub(crate) struct SurfaceState {
    pub(crate) plot: PlotState,
    open: bool,
}

/// What a frame of the surface came to.
pub(crate) struct Drawn {
    pub(crate) height: f32,
    pub(crate) edits: Vec<Edit>,
    /// The output chosen under "Vorschau gegen", empty for none.
    pub(crate) previewed: Option<String>,
}

/// One entry of the legend: its mark and its word.
enum Swatch {
    Solid,
    Thin,
    Dashed,
    Ring,
    Dot,
    Strip,
}

/// Draws the panel at `place`'s top across its width.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the panel, its plot and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    place: Rect,
    surface: &Surface<'_>,
    plot: &Plot<'_>,
    kept: &mut SurfaceState,
    palette: &Palette,
    locale: &Locale,
    words: &dyn Words,
    state: &mut State,
) -> Drawn {
    let painter = ui.painter().clone();
    let ground = crate::components::panel::ground(ui);
    let inner_left = place.min.x + 1.0;
    let inner_width = place.width() - 2.0;
    let left = inner_left + HEAD_X;
    let room = inner_width - 2.0 * HEAD_X;
    let top = place.min.y + 1.0;

    // The head's parts and their widths, laid out as a wrapping row.
    let caps = Text::new(
        &painter,
        &if surface.rpm {
            words.plot_title_rpm()
        } else {
            words.plot_title()
        }
        .to_uppercase(),
        Face::Semibold,
        size::TEXT,
        0.08 * size::TEXT,
        palette.ink_dim,
    );
    let label = Text::new(
        &painter,
        words.preview_against(),
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    let names: Vec<String> = std::iter::once(words.preview_none().to_owned())
        .chain(surface.options.iter().map(|option| option.label.clone()))
        .collect();
    let select_width = select_width(&painter, &names);
    let against_width = label.width() + look::SPACE[2] + select_width;
    let mut legend: Vec<(Swatch, String)> = Vec::new();
    if surface.kind == "trigger" {
        legend.push((Swatch::Solid, words.rising().to_owned()));
        legend.push((Swatch::Thin, words.falling().to_owned()));
    } else if surface.line {
        legend.push((Swatch::Solid, words.this_curve().to_owned()));
    }
    if surface.ghost {
        legend.push((Swatch::Dashed, words.saved_curve().to_owned()));
    }
    if surface.target {
        let said = if surface.held {
            words.plot_target_held()
        } else {
            words.plot_target()
        };
        legend.push((
            Swatch::Ring,
            if surface.computed {
                words.mark_computed(said)
            } else {
                said.to_owned()
            },
        ));
    }
    if surface.actual {
        let said = words.plot_actual();
        legend.push((
            Swatch::Dot,
            if surface.computed && !surface.target {
                words.mark_computed(said)
            } else {
                said.to_owned()
            },
        ));
    }
    if surface.held {
        legend.push((Swatch::Strip, words.plot_hysteresis_band().to_owned()));
    }
    let entries: Vec<(Swatch, Text, f32)> = legend
        .into_iter()
        .map(|(swatch, said)| {
            let text = Text::new(
                &painter,
                &said,
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink_faint,
            );
            let mark = match swatch {
                Swatch::Ring => 10.0,
                Swatch::Dot => 8.0,
                _ => 14.0,
            };
            let width = mark + SWATCH_GAP + text.width();
            (swatch, text, width)
        })
        .collect();
    #[expect(clippy::cast_precision_loss, reason = "a few entries")]
    let legend_natural: f32 = entries.iter().map(|entry| entry.2).sum::<f32>()
        + LEGEND_GAP * entries.len().saturating_sub(1) as f32;
    let tag = surface.preview_name.map(|name| {
        Tag::new(
            &painter,
            &words.preview_of(name),
            palette.accent,
            mix_srgb(palette.accent, 0.5, palette.line),
        )
    });

    // The row: each part where it fits, a new line where it does not.
    let small = line_height(size::SMALL);
    let mut parts: Vec<(f32, f32)> = vec![(caps.width(), line_height(size::TEXT))];
    if !surface.options.is_empty() {
        parts.push((against_width, SELECT_HEIGHT));
    }
    let legend_at = parts.len();
    parts.push((legend_natural.min(room), 0.0));
    if let Some(tag) = &tag {
        parts.push((tag.width(), tag.height()));
    }
    // Where each part stands, line by line.
    let mut placed: Vec<Pos2> = Vec::new();
    let (mut x, mut y, mut line_height_now) = (left, top + HEAD_Y, 0.0f32);
    let mut legend_rows: Vec<Vec<usize>> = Vec::new();
    let mut legend_height = 0.0;
    for (at, (width, height)) in parts.iter().copied().enumerate() {
        let width = if at == legend_at {
            legend_natural
        } else {
            width
        };
        if x > left && x + width > left + room + 0.01 {
            x = left;
            y += line_height_now + ROW_GAP;
            line_height_now = 0.0;
        }
        let mut height = height;
        if at == legend_at {
            // The legend wraps in itself within what is left of the line.
            let within = (left + room - x).max(0.0);
            legend_rows = rows_of(
                &entries.iter().map(|entry| entry.2).collect::<Vec<_>>(),
                within,
            );
            #[expect(clippy::cast_precision_loss, reason = "a few rows")]
            let rows = legend_rows.len().max(1) as f32;
            legend_height = rows * small + (rows - 1.0) * LEGEND_ROW_GAP;
            height = legend_height;
        }
        placed.push(pos2(x, y));
        line_height_now = line_height_now.max(height);
        x += width.min(room) + PART_GAP;
    }
    let head_bottom = y + line_height_now + HEAD_Y;
    crate::components::panel::head(ui, None, inner_left, inner_width, top, head_bottom, palette);
    let plot_top = head_bottom + 1.0;

    // Each part, on the line it fell on, middle aligned in its line.
    caps.paint_in_line(&painter, placed[0], line_height(size::TEXT));
    let mut previewed = None;
    if !surface.options.is_empty() {
        let at = placed[1];
        label.paint_in_line(
            &painter,
            pos2(at.x, at.y + (SELECT_HEIGHT - small) / 2.0),
            small,
        );
        let select = Rect::from_min_size(
            pos2(at.x + label.width() + look::SPACE[2], at.y),
            vec2(select_width, SELECT_HEIGHT),
        );
        previewed = select_show(
            ui,
            id.with("against"),
            select,
            surface,
            &names,
            kept,
            palette,
            &mut state.focus,
        );
    }
    let legend_left = placed[legend_at].x;
    let mut row_top = placed[legend_at].y;
    for row in &legend_rows {
        let mut at = legend_left;
        for index in row {
            let (swatch, text, width) = &entries[*index];
            swatch_paint(&painter, swatch, pos2(at, row_top + small / 2.0), palette);
            let mark = match swatch {
                Swatch::Ring => 10.0,
                Swatch::Dot => 8.0,
                _ => 14.0,
            };
            text.paint_in_line(&painter, pos2(at + mark + SWATCH_GAP, row_top), small);
            at += width + LEGEND_GAP;
        }
        row_top += small + LEGEND_ROW_GAP;
    }
    let _ = legend_height;
    // The preview's tag, its sentence behind its word.
    if let (Some(tag), Some(at)) = (&tag, placed.last()) {
        tag.show(
            ui,
            id.with("preview"),
            *at,
            Some(words.preview_why()),
            palette,
            state,
        );
    }

    // The plot, then the hint.
    let plot_place = Rect::from_min_size(pos2(inner_left, plot_top), vec2(inner_width, 0.0));
    let (plot_height, edits) = curve_plot::show(
        ui,
        id.with("plot"),
        plot_place,
        plot,
        &mut kept.plot,
        palette,
        locale,
        words,
        &mut state.focus,
        &mut state.tips,
    );
    let mut y = plot_top + plot_height;
    if surface.editable {
        let note = line_height(size::NOTE);
        let lines = wrapped(
            &painter,
            words.how_to_edit(),
            Face::Body,
            size::NOTE,
            palette.ink_faint,
            room,
            0.0,
        );
        y += HINT_TOP;
        for line in &lines {
            line.paint_in_line(&painter, pos2(left, y), note);
            y += note;
        }
        y += HINT_BOTTOM;
    }
    let height = y + 1.0 - place.min.y;
    crate::components::panel::frame(
        ui,
        ground,
        Rect::from_min_size(place.min, vec2(place.width(), height)),
        palette,
    );
    Drawn {
        height,
        edits,
        previewed,
    }
}

/// The entries of a wrapping row, line by line, within `width`.
fn rows_of(widths: &[f32], width: f32) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut x = 0.0;
    for (at, wide) in widths.iter().enumerate() {
        match rows.last_mut() {
            Some(row) if x + LEGEND_GAP + wide <= width + 0.01 => {
                x += LEGEND_GAP + wide;
                row.push(at);
            }
            _ => {
                rows.push(vec![at]);
                x = *wide;
            }
        }
    }
    rows
}

/// One mark of the legend, its left at `at.x`, its middle at `at.y`.
fn swatch_paint(painter: &Painter, swatch: &Swatch, at: Pos2, palette: &Palette) {
    let series = palette.series[0];
    match swatch {
        Swatch::Solid => {
            painter.rect_filled(
                Rect::from_min_size(pos2(at.x, at.y - 1.0), vec2(14.0, 2.0)),
                0.0,
                series,
            );
        }
        Swatch::Thin => {
            painter.extend(Shape::dashed_line(
                &[pos2(at.x, at.y), pos2(at.x + 14.0, at.y)],
                Stroke::new(1.0, series),
                3.0,
                3.0,
            ));
        }
        Swatch::Dashed => {
            painter.extend(Shape::dashed_line(
                &[pos2(at.x, at.y), pos2(at.x + 14.0, at.y)],
                Stroke::new(2.0, palette.ink_faint),
                6.0,
                2.0,
            ));
        }
        Swatch::Ring => {
            painter.circle_stroke(
                pos2(at.x + 5.0, at.y),
                4.0,
                // The legend's ring and dot in `Highlight` in a contrast
                // theme, the colour of their marks.
                Stroke::new(2.0, palette.mark(palette.accent)),
            );
        }
        Swatch::Dot => {
            painter.circle_filled(pos2(at.x + 4.0, at.y), 4.0, palette.mark(palette.accent));
        }
        Swatch::Strip => {
            let strip = Rect::from_min_size(pos2(at.x, at.y - 5.0), vec2(14.0, 10.0));
            painter.rect_filled(strip, 0.0, palette.accent.gamma_multiply(0.08));
            for x in [strip.min.x + 0.5, strip.max.x - 0.5] {
                painter.extend(Shape::dashed_line(
                    &[pos2(x, strip.min.y), pos2(x, strip.max.y)],
                    Stroke::new(1.0, palette.line_strong),
                    3.0,
                    3.0,
                ));
            }
        }
    }
}

/// How wide the select stands: its longest name, its padding and arrow,
/// at most 24 characters.
fn select_width(painter: &Painter, names: &[String]) -> f32 {
    crate::components::select::width(painter, names, 24.0 * CH_AT_TEXT)
}

/// The select of the output a curve is drawn against
/// (`components/select.rs`); says what was chosen in this frame.
#[expect(
    clippy::too_many_arguments,
    reason = "the box, its list and the frame's state"
)]
fn select_show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    surface: &Surface<'_>,
    names: &[String],
    kept: &mut SurfaceState,
    palette: &Palette,
    focus: &mut Focus,
) -> Option<String> {
    let at = surface
        .options
        .iter()
        .position(|option| option.id == surface.previewed)
        .map_or(0, |at| at + 1);
    let select = crate::components::select::Select {
        names,
        chosen: at,
        enabled: true,
        groups: &[],
    };
    let index =
        crate::components::select::show(ui, id, rect, &select, &mut kept.open, palette, focus)?;
    Some(if index == 0 {
        String::new()
    } else {
        surface
            .options
            .get(index - 1)
            .map_or_else(String::new, |option| option.id.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The legend wraps where its entries do not fit, 14 px apart.
    #[test]
    fn the_legend_wraps_into_rows() {
        assert_eq!(
            rows_of(&[76.0, 110.0, 218.0, 127.0, 237.0], 387.0),
            vec![vec![0, 1], vec![2, 3], vec![4]]
        );
        assert_eq!(rows_of(&[50.0], 10.0), vec![vec![0]]);
    }
}
