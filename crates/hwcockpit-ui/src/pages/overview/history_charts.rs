// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The recent past, as pictures (F-052): the overview's hour.
//!
//! One chart per kind of sensor, because degrees and revolutions do not
//! share an axis; a kind the machine has none of gets no chart at all. Each
//! chart in a panel: its head names the kind with the unit its axis counts
//! in, how far back it reaches, the label that chooses how far
//! (`components/span_label.rs`, ADR-0293) and how many of the kind it
//! draws; under the picture the legend, every line's swatch, name and
//! reading now.
//!
//! **Each chart its own span** (ADR-0293): the four of an hour and less, and
//! past the hour as far as the setting keeps (`charts/spans.rs`), chosen at
//! the label in its head and kept in `ui.json` under its kind's key
//! (`overview/temperature`, `overview/speed`); five minutes for both where
//! nobody chose.
//!
//! **A head wraps where its panel is too narrow** (`head_of`): one line
//! while the label and the count fit at its far end beside the window's
//! words; otherwise they drop to a line under them, still at the far end,
//! and the window's words go under the kind's name where they do not fit
//! beside it.
//! Every panel of a row takes the head of the row's tallest, so the charts
//! of a row begin on one line and the panels are as tall as one another;
//! the panel grows by the lines and the chart keeps its height.
//!
//! The mark beside the count opens its sheet (`why_four`, `explain.rs`).
//!
//! **The count is the way in** (ADR-0093): a press opens the sheet that
//! picks the chart's lines ([`toggled`], `sheet_show`), a popover of its own
//! with a list to tick rather than a sentence. What the charts draw is the
//! pick stored in `ui.json` (`chart_lines`) or the first four the service
//! enumerates (`charts/history.rs`, `Picks`), and a pick is stored as the
//! recorder made it, every kind at once (`History::take_remember`). The
//! record keeps every sensor of the layout, so a line taken on has its hour
//! at once, without asking the service for it.
//!
//! Where the sheet would be taller than 420 px, or 60 % of the window's
//! height, its list gives way and scrolls in itself, the head and the foot
//! standing (`scroll.rs`).

use std::collections::BTreeSet;

use egui::{CornerRadius, CursorIcon, Id, Order, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::charts::chart::Chart;
use crate::charts::history::{MAX_LINES, Picks, Track, chosen_to, min_span};
use crate::charts::slots::fixed_slots;
use crate::charts::spans::{Spans, clip, overview_key, ranges_for};
use crate::charts::swatch;
use crate::components::clipped::Clipped;
use crate::components::explain::{self, Align};
use crate::components::span_label::{self, Label};
use crate::look::{self, Palette, size};
use crate::model::Model;
use crate::shell::access::Told;
use crate::shell::focus::{Focus, Ring, activated};
use crate::shell::icons::{self, Icon};
use crate::shell::scroll::{self, Axis, Scroller};
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::shell::{layer, radius, shadow, snapped};
use crate::words::Words;

/// How wide a chart is at the least before the two go under one another
/// (or the whole width, where that is less).
const CHART_LEAST: f32 = 380.0;

/// A heading's letters 0.08 em apart, at 12 px.
const HEAD_SPACING: f32 = 0.08 * size::TEXT;

/// What the overview's hour keeps from frame to frame.
#[derive(Debug, Clone, Default)]
pub(crate) struct History {
    /// Which sensors the charts draw, in which colour (ADR-0093).
    pub(crate) picks: Picks,
    /// The kind whose sheet of lines stands, if one does.
    pub(crate) sheet: Option<&'static str>,
    /// Where that kind's count stood in this frame, for the sheet to open
    /// under.
    tag: Option<Rect>,
    /// A pick to store in `ui.json`, until the page takes it.
    remember: Option<String>,
    /// A span chosen at a chart's label this frame, by the chart's key,
    /// until the page takes it (ADR-0293).
    chosen: Option<(&'static str, u32)>,
}

impl History {
    /// The hour as the window opens, with the pick stored in `ui.json`.
    pub(crate) fn restored(stored: Option<&str>) -> Self {
        let mut history = Self::default();
        history.picks.restore(stored);
        history
    }

    /// The pick the sheet made, as `ui.json` holds it (`chart_lines`), for
    /// the page to store; once.
    pub(crate) fn take_remember(&mut self) -> Option<String> {
        self.remember.take()
    }

    /// The span chosen at a chart's label, by the chart's key, for the page
    /// to keep (`State::choose_span`); once.
    pub(crate) fn take_chosen(&mut self) -> Option<(&'static str, u32)> {
        self.chosen.take()
    }
}

/// Draws the hour from the top of `column` and says how tall it came out;
/// nothing where the record has nothing to draw. `barred` are the sensors
/// neither chart may draw or offer: the board's values the system state
/// leaves out (ADR-0159), worked out by the overview; `spans` the span each
/// chart was given (ADR-0293).
#[expect(
    clippy::too_many_arguments,
    reason = "the page's place, its state and what it draws from"
)]
pub(crate) fn show(
    ui: &Ui,
    column: Rect,
    model: &Model,
    history: &mut History,
    spans: &Spans,
    barred: &BTreeSet<String>,
    palette: &Palette,
    focus: &mut Focus,
    words: &dyn Words,
) -> f32 {
    history.picks.bar(barred.clone());
    history.picks.fixed(fixed_slots(model.info.as_ref()));
    let tracks = history.picks.tracks(&model.sensors);
    if tracks.is_empty() {
        return 0.0;
    }
    let kept = model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.history_minutes);
    let offered = ranges_for(kept);
    let id = Id::NULL.with("overview-history");

    // The charts side by side while there is room for both, under one
    // another as soon as there is not.
    let top = column.min.y;
    let width = column.width();
    let least = CHART_LEAST.min(width);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a handful of columns"
    )]
    let fits = (((width + look::GAP) / (least + look::GAP)).floor() as usize).max(1);
    let columns = fits.min(tracks.len());
    #[expect(clippy::cast_precision_loss, reason = "a handful of columns")]
    let each = (width - look::GAP * (columns - 1) as f32) / columns as f32;
    let mut y = top;
    for row in tracks.chunks(columns) {
        // Each panel's head, and the tallest of the row for every panel of
        // it.
        let shown_of = |track: &Track| spans.shown(overview_key(track.kind), kept);
        let heads: Vec<Head> = row
            .iter()
            .map(|track| {
                head_of(
                    ui,
                    track,
                    shown_of(track),
                    &offered,
                    each - 2.0,
                    palette,
                    words,
                )
            })
            .collect();
        let head_lines = heads.iter().map(|head| head.lines).max().unwrap_or(1);
        let heights: Vec<f32> = row
            .iter()
            .map(|track| {
                panel_height(
                    ui,
                    model,
                    track,
                    each,
                    shown_of(track),
                    head_lines,
                    palette,
                    words,
                )
            })
            .collect();
        let tall = heights.iter().copied().fold(0.0, f32::max);
        for (at, (track, head)) in row.iter().zip(&heads).enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "a handful of columns")]
            let x = column.min.x + at as f32 * (each + look::GAP);
            let panel = Rect::from_min_size(pos2(x, y), vec2(each, tall));
            panel_show(
                ui,
                id,
                panel,
                head,
                head_lines,
                model,
                track,
                shown_of(track),
                history,
                palette,
                focus,
                words,
            );
        }
        y += tall + look::GAP;
    }
    // The sheet of lines over the charts, under the count that opened it;
    // gone with the chart or with the count.
    let open = history.sheet.and_then(|kind| {
        tracks
            .iter()
            .find(|track| track.kind == kind && track.offered.len() > 1)
    });
    match (open, history.tag.take()) {
        (Some(track), Some(tag)) => sheet_show(
            ui,
            id.with((track.kind, "sheet")),
            tag,
            track,
            model,
            history,
            palette,
            focus,
            words,
        ),
        _ => history.sheet = None,
    }
    y - look::GAP - column.min.y
}

/// How tall a chart's panel comes out with a head of `head_lines`, without
/// drawing it.
#[expect(
    clippy::too_many_arguments,
    reason = "the panel's width, its head and what it draws"
)]
fn panel_height(
    ui: &Ui,
    model: &Model,
    track: &Track,
    width: f32,
    shown: u32,
    head_lines: usize,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let inner = width - 2.0;
    let head = head_height(head_lines);
    if model.record.recorded() == 0 {
        return 2.0 + head + line_height(size::BODY) + 2.0 * look::SPACE[5];
    }
    let ids: Vec<&str> = track.lines.iter().map(|line| line.id.as_str()).collect();
    let samples = clip(model.record.plot(&ids), shown);
    let coarse = model.record.coarse(&ids, f64::from(shown) * 60.0);
    let drawn = crate::charts::chart::drawn(
        &samples,
        crate::charts::band::round_half_up(f64::from(inner)),
        Some(&coarse),
    );
    let caption = if drawn.condensed {
        line_height(size::SMALL).max(explain::glyph(size::SMALL)) + look::SPACE[3]
    } else {
        0.0
    };
    2.0 + head
        + crate::charts::chart::PLOT_HEIGHT
        + caption
        + legend_height(ui, model, track, inner, palette, words)
}

/// One legend item's parts: its name and its reading with its unit, laid
/// out.
struct Item {
    name: Text,
    reading: Text,
    unit: Text,
}

impl Item {
    /// How wide the item is: swatch, name, reading and unit, 7 px apart.
    fn width(&self) -> f32 {
        swatch::WIDE + 7.0 + self.name.width() + 7.0 + self.reading.width() + self.unit.width()
    }
}

/// The legend's items, laid out.
fn items(ui: &Ui, model: &Model, track: &Track, palette: &Palette, words: &dyn Words) -> Vec<Item> {
    let painter = ui.painter();
    let ids: Vec<&str> = track.lines.iter().map(|line| line.id.as_str()).collect();
    let values = model.record.latest(&ids);
    track
        .lines
        .iter()
        .zip(values)
        .map(|(line, value)| Item {
            name: Text::new(
                painter,
                &line.name,
                Face::Body,
                size::BODY,
                0.0,
                palette.ink_dim,
            ),
            reading: Text::new(
                painter,
                &format!("{} ", words.reading(value, track.kind)),
                Face::Mono,
                size::BODY,
                0.0,
                palette.ink,
            ),
            unit: Text::new(
                painter,
                &words.unit(track.kind, value),
                Face::Mono,
                size::SMALL,
                0.0,
                palette.ink_faint,
            ),
        })
        .collect()
}

/// Where the legend's items stand, in rows that wrap: 2 px between rows,
/// 18 px between items.
fn rows(items: &[Item], width: f32) -> Vec<Vec<usize>> {
    let room = width - 2.0 * look::SPACE[5];
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut used = 0.0;
    for (at, item) in items.iter().enumerate() {
        let wide = item.width();
        match rows.last_mut() {
            Some(row) if used + 18.0 + wide <= room => {
                row.push(at);
                used += 18.0 + wide;
            }
            _ => {
                rows.push(vec![at]);
                used = wide;
            }
        }
    }
    rows
}

/// How tall the legend is: padded 6 px above, 12 px beside, 9 px below, its
/// rows of
/// the body's line and two between them.
fn legend_height(
    ui: &Ui,
    model: &Model,
    track: &Track,
    width: f32,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let count = rows(&items(ui, model, track, palette, words), width).len();
    #[expect(clippy::cast_precision_loss, reason = "a few rows")]
    let count = count as f32;
    look::SPACE[3] + 9.0 + count * line_height(size::BODY) + (count - 1.0).max(0.0) * look::SPACE[0]
}

/// One chart's panel: its head, laid out as `laid` and `head_lines` tall,
/// the chart, the legend.
#[expect(
    clippy::too_many_arguments,
    reason = "the panel's place and what it draws"
)]
fn panel_show(
    ui: &Ui,
    id: Id,
    panel: Rect,
    laid: &Head,
    head_lines: usize,
    model: &Model,
    track: &Track,
    shown: u32,
    history: &mut History,
    palette: &Palette,
    focus: &mut Focus,
    words: &dyn Words,
) {
    let painter = ui.painter();
    let boxed = snapped(ui, panel);
    painter.rect_filled(boxed, radius(look::RADIUS), palette.bg_panel);
    let inner = panel.shrink(1.0);
    let within = inner;
    let head = Rect::from_min_size(inner.min, vec2(inner.width(), head_height(head_lines)));
    // The head's band: sunken, with a softer line under it, inside the
    // panel's rounded corners.
    painter.with_clip_rect(within).rect_filled(
        head,
        CornerRadius {
            nw: 5,
            ne: 5,
            sw: 0,
            se: 0,
        },
        palette.bg_sunken,
    );
    painter.rect_filled(
        Rect::from_min_max(pos2(head.min.x, head.max.y - 1.0), head.max),
        0.0,
        palette.line_soft,
    );
    head_show(
        ui,
        id.with(track.kind),
        head,
        laid,
        track,
        history,
        palette,
        focus,
        words,
    );

    let top = head.max.y;
    if model.record.recorded() == 0 {
        Text::new(
            painter,
            words.no_history(),
            Face::Body,
            size::BODY,
            0.0,
            palette.ink_faint,
        )
        .paint_in_line(
            painter,
            pos2(inner.min.x + look::SPACE[5], top + look::SPACE[5]),
            line_height(size::BODY),
        );
    } else {
        let ids: Vec<&str> = track.lines.iter().map(|line| line.id.as_str()).collect();
        let samples = clip(model.record.plot(&ids), shown);
        let coarse = model.record.coarse(&ids, f64::from(shown) * 60.0);
        let chart = Chart {
            id: id.with((track.kind, "chart")),
            lines: &track.lines,
            span: min_span(track.kind),
            samples: &samples,
            coarse: Some(&coarse),
            kind: track.kind,
            marks: &[],
            moments: None,
            axis_reaches_marks: true,
            range: None,
            base: None,
            unit_size: 1.0,
            foot: (look::SPACE[5], 0.0, look::SPACE[3]),
        };
        let drawn = chart.show(
            ui,
            pos2(inner.min.x, top),
            inner.width(),
            within,
            palette,
            focus,
            words,
        );
        legend(
            ui,
            model,
            track,
            pos2(inner.min.x, top + drawn.height),
            inner.width(),
            palette,
            words,
        );
    }
    painter.rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );
}

/// How tall a chart's head is with `lines` lines: the line of
/// `size::TEXT` each, 4 px between them, 8 px above and below and the line
/// under it.
fn head_height(lines: usize) -> f32 {
    let line = line_height(size::TEXT);
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let more = lines.saturating_sub(1) as f32 * (line + look::SPACE[1]);
    line + 2.0 * look::SPACE[3] + 1.0 + more
}

/// A chart's head laid out at its width: the kind's name, the span's label
/// and the count, and which line each stands in.
struct Head {
    what: Text,
    /// The count's words, where the kind has more sensors than one; it ends
    /// at the far end, before the mark.
    count: Option<(String, Text)>,
    /// The line the span's label and the count stand in, at the far end.
    end_line: usize,
    /// The span's label: its name, the spans on offer and the one drawn
    /// (ADR-0293), and how wide it is.
    name: String,
    offered: Vec<u32>,
    shown: u32,
    label_width: f32,
    lines: usize,
}

/// The head of a chart `width` wide: the span's label and the count at the
/// far end of the kind's name's line where they fit there `look::SPACE[3]`
/// after it, at the far end of the line under it otherwise. The label says
/// how far back the chart reaches, so the head has no words of its own for
/// it (ADR-0293).
fn head_of(
    ui: &Ui,
    track: &Track,
    shown: u32,
    offered: &[u32],
    width: f32,
    palette: &Palette,
    words: &dyn Words,
) -> Head {
    let painter = ui.painter();
    let left = look::SPACE[5];
    let right = width - look::SPACE[5];
    let what_x = left + super::head::GLYPH + super::head::GLYPH_GAP;
    let named = words.with_unit(
        &words.history_title(track.kind),
        &words.unit(track.kind, None),
    );
    let what = Text::new(
        painter,
        &named.to_uppercase(),
        Face::Semibold,
        size::TEXT,
        HEAD_SPACING,
        palette.ink_dim,
    );
    let count = (track.offered.len() > 1).then(|| {
        let said = words.charted(track.lines.len(), track.offered.len());
        let tag = Text::new(
            painter,
            &said,
            Face::Semibold,
            size::TEXT,
            0.0,
            palette.ink_dim,
        );
        (said, tag)
    });
    let name = words.span_of(&words.history_title(track.kind), shown);
    let label = Label {
        name: &name,
        before: None,
        offered,
        shown,
    };
    let label_width = span_label::width(ui, &label, words);
    let end = label_width
        + count.as_ref().map_or(0.0, |(_, tag)| {
            look::SPACE[3] + tag.width() + look::SPACE[3] + explain::glyph(size::TEXT)
        });
    let after = what_x + what.width() + look::SPACE[3];
    let end_line = usize::from(after + end > right + 0.01);
    Head {
        what,
        count,
        end_line,
        name,
        offered: offered.to_vec(),
        shown,
        label_width,
        lines: 1 + end_line,
    }
}

/// The head of a chart's panel, as [`head_of`] laid it out: the kind's
/// glyph, its name with the unit in capitals, and at the far end the label
/// that says how far back it reaches and chooses how far (ADR-0293), how
/// many it
/// draws of how many - the button that opens the sheet of lines - and the
/// mark that says why four.
#[expect(
    clippy::too_many_arguments,
    reason = "the head's place and what it says"
)]
fn head_show(
    ui: &Ui,
    id: Id,
    head: Rect,
    laid: &Head,
    track: &Track,
    history: &mut History,
    palette: &Palette,
    focus: &mut Focus,
    words: &dyn Words,
) {
    let painter = ui.painter();
    let line = line_height(size::TEXT);
    // The top, the middle and the baseline of each line.
    let top = |at: usize| {
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let below = at as f32 * (line + look::SPACE[1]);
        head.min.y + look::SPACE[3] + below
    };
    let middle = |at: usize| top(at) + line / 2.0;
    let baseline = |at: usize| top(at) + baseline_in(Face::Semibold, size::TEXT, line);
    let left = head.min.x + look::SPACE[5];
    // The glyph before a card's name, as every card's head draws it.
    let x = super::head::glyph(
        ui,
        match track.kind {
            "temperature" => Icon::Temperature,
            "speed" => Icon::Speed,
            _ => Icon::Data,
        },
        left,
        middle(0),
        palette,
    );
    laid.what.paint_on_baseline(painter, x, baseline(0));
    let at = laid.end_line;
    let right = head.max.x - look::SPACE[5];
    // The span's label, before the count where there is one: on the
    // middle of its line, as high as it is drawn.
    let label_end = laid.count.as_ref().map_or(right, |(_, tag)| {
        right - explain::glyph(size::TEXT) - look::SPACE[3] - tag.width() - look::SPACE[3]
    });
    let label = Label {
        name: &laid.name,
        before: None,
        offered: &laid.offered,
        shown: laid.shown,
    };
    if let Some(minutes) = span_label::show(
        ui,
        id.with("span"),
        pos2(
            label_end - laid.label_width,
            middle(at) - span_label::height() / 2.0,
        ),
        &label,
        palette,
        focus,
        words,
    ) {
        history.chosen = Some((overview_key(track.kind), minutes));
    }
    let Some((count, tag)) = &laid.count else {
        return;
    };
    // From the right: the mark, laid as its glyph, then the count.
    let mark = explain::glyph(size::TEXT);
    explain::show_end(
        ui,
        id.with("why-four"),
        pos2(right - mark, middle(at) - mark / 2.0),
        size::TEXT,
        &explain::Says::about(words, words.why_four(), &words.history_title(track.kind)),
        palette,
        focus,
    );
    let tag_rect = Rect::from_min_size(
        pos2(right - mark - look::SPACE[3] - tag.width(), top(at)),
        vec2(tag.width(), line),
    );
    let response = ui
        .interact(tag_rect, id.with("pick"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    focus.stop(ui, &response, Ring::around(tag_rect, 0.0));
    Told::button(crate::words::current().pick_open())
        .expanded(history.sheet == Some(track.kind))
        .popup(egui::accesskit::HasPopup::Dialog)
        .on(ui, &response);

    if activated(ui, &response, false) {
        history.sheet = if history.sheet == Some(track.kind) {
            None
        } else {
            Some(track.kind)
        };
    }
    let open = history.sheet == Some(track.kind);
    if open {
        history.tag = Some(tag_rect);
    }
    // Brighter under the pointer and while its sheet stands.
    if response.hovered() || open {
        Text::new(painter, count, Face::Semibold, size::TEXT, 0.0, palette.ink).paint_on_baseline(
            painter,
            tag_rect.min.x,
            baseline(at),
        );
    } else {
        tag.paint_on_baseline(painter, tag_rect.min.x, baseline(at));
    }
}

/// The pick after a press on one row (`toggled`, ADR-0093): a sensor drawn
/// comes off; one not drawn goes on at the end, and with every place taken the
/// first one goes to make room for it.
pub(crate) fn toggled(ids: &[String], id: &str) -> Vec<String> {
    if ids.iter().any(|known| known == id) {
        return ids.iter().filter(|known| *known != id).cloned().collect();
    }
    let kept = if ids.len() < MAX_LINES {
        ids
    } else {
        ids.get(1..).unwrap_or_default()
    };
    kept.iter()
        .cloned()
        .chain(std::iter::once(id.to_owned()))
        .collect()
}

/// The sheet's widest and how far it keeps from the window's sides
/// (300 px, or the window's width less 32 px), its tallest (420 px, or 60 %
/// of the window's height), its padding (7 px) and its edge.
const SHEET_WIDTH: f32 = 300.0;
const SHEET_MARGIN: f32 = 16.0;
const SHEET_HIGHEST: f32 = 420.0;
const SHEET_PAD: f32 = 7.0;
const SHEET_EDGE: f32 = 1.0;

/// A row's padding (4 px above and below, 5 px beside), the tick's box (14 px) and the
/// gap between a row's parts (8 px).
const ROW_Y: f32 = look::SPACE[1];
const ROW_X: f32 = 5.0;
const TICK: f32 = 14.0;
const ROW_GAP: f32 = look::SPACE[3];

/// The sheet that picks a chart's lines (ADR-0093): under the count, its
/// end on the count's end, 6 px away. Its
/// head says how many places are taken; every sensor of the kind is a row
/// in the order the service enumerates them - its tick, the swatch it is
/// drawn in or the empty place of one, its name, and its reading where it
/// is drawn -; the foot says what the next tick does, or that the machine
/// has no more. A press on a row takes it on or off at once and is
/// remembered (`chart_lines`). It keeps the keyboard while it stands, the
/// first row taking it as it opens (`Focus::trap`);
/// Escape and a press beside it and beside the count close it.
#[expect(
    clippy::too_many_arguments,
    reason = "the sheet's place, what it offers and the frame's keyboard"
)]
#[expect(clippy::too_many_lines, reason = "the head, the rows and the foot")]
fn sheet_show(
    ui: &Ui,
    id: Id,
    tag: Rect,
    track: &Track,
    model: &Model,
    history: &mut History,
    palette: &Palette,
    focus: &mut Focus,
    words: &dyn Words,
) {
    let screen = ui.ctx().content_rect();
    let width = SHEET_WIDTH.min(screen.width() - 2.0 * SHEET_MARGIN);
    let inner = width - 2.0 * (SHEET_EDGE + SHEET_PAD);
    let measure = ui.painter().clone();
    let small = line_height(size::SMALL);
    let text = line_height(size::TEXT);
    let head = Text::new(
        &measure,
        words.pick_lines(),
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_dim,
    );
    let taken = Text::new(
        &measure,
        &words.picked(track.lines.len(), MAX_LINES),
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    let foot = if track.offered.len() <= MAX_LINES {
        Some(words.pick_all())
    } else if track.lines.len() == MAX_LINES {
        Some(words.pick_full())
    } else {
        None
    };
    let foot_lines = foot.map(|said| {
        wrapped(
            &measure,
            said,
            Face::Body,
            size::SMALL,
            palette.ink_faint,
            inner - 2.0 * ROW_X,
            0.0,
        )
    });
    // The sheet's head: padded 2 px above, 5 px beside, 7 px below.
    let head_height = look::SPACE[0] + small + 7.0;
    let row = text.max(TICK) + 2.0 * ROW_Y;
    #[expect(clippy::cast_precision_loss, reason = "a machine's sensors")]
    let rows = row * track.offered.len() as f32;
    // The sheet's foot: 6 px above it, a line, padded 6 px above, 5 px
    // beside, 1 px below.
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let foot_height = foot_lines.as_ref().map_or(0.0, |lines| {
        look::SPACE[2] + 1.0 + look::SPACE[2] + small * lines.len() as f32 + 1.0
    });
    let height = 2.0 * (SHEET_EDGE + SHEET_PAD) + head_height + rows + foot_height;
    let highest = SHEET_HIGHEST.min(0.6 * screen.height());
    let rect = explain::placed(screen, tag, vec2(width, height.min(highest)), Align::End);
    let mut sheet = layer(ui, "chart lines", Order::Foreground, rect);
    sheet.set_clip_rect(rect);
    focus.trap(&sheet, id);
    // The pointer finds the sheet and nothing under it; the sheet is a
    // dialog named `pick_lines`.
    let ground = sheet.interact(rect, id.with("sheet"), Sense::click());
    crate::shell::access::ground(&ground);
    Told::new(egui::Role::Dialog)
        .named(crate::words::current().pick_lines())
        .layer(&sheet);
    let painter = sheet.painter().clone();
    shadow(&painter, rect, look::RADIUS, &palette.shadow_pop);
    painter.rect_filled(rect, radius(look::RADIUS), palette.bg_panel);
    painter.rect_stroke(
        rect,
        radius(look::RADIUS),
        Stroke::new(SHEET_EDGE, palette.line),
        StrokeKind::Inside,
    );
    let left = rect.min.x + SHEET_EDGE + SHEET_PAD;
    let mut y = rect.min.y + SHEET_EDGE + SHEET_PAD;

    // The head: what the sheet is for, and the places taken at its end.
    let baseline = y + look::SPACE[0] + baseline_in(Face::Body, size::SMALL, small);
    head.paint_on_baseline(&painter, left + ROW_X, baseline);
    taken.paint_on_baseline(&painter, left + inner - ROW_X - taken.width(), baseline);
    y += head_height;

    // The rows, every sensor of the kind in the service's order: the part
    // that gives way where the sheet is held to its tallest, scrolled in
    // itself while the head and the foot stand (`scroll.rs`).
    let view = Rect::from_min_max(
        pos2(left, y),
        pos2(
            left + inner,
            rect.max.y - SHEET_EDGE - SHEET_PAD - foot_height,
        ),
    );
    // The box reaches into the sheet's right padding, and its rows give the
    // scroll bar what those 7 px leave it short of while they scroll
    // (`scroll.rs`); they are cut at their own box.
    let row_width = inner - scroll::reserved(rows, view.height(), SHEET_PAD);
    let boxed = Rect::from_min_max(view.min, pos2(view.max.x + SHEET_PAD, view.max.y));
    let scroller = Scroller::kept(&sheet, id.with("offers"), boxed, rows, Axis::Down, focus);
    let offers = scroll::inside(&sheet, id.with("offers box"), view);
    let frame_painter = painter;
    let painter = offers.painter().clone();
    let sheet = &offers;
    y -= scroller.offset();
    let ids: Vec<&str> = track.lines.iter().map(|line| line.id.as_str()).collect();
    let values = model.record.latest(&ids);
    let mut pressed = None;
    for offer in &track.offered {
        let place = Rect::from_min_size(pos2(left, y), vec2(row_width, row));
        let response = sheet
            .interact(place, id.with(("offer", offer.id.as_str())), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        focus.stop(sheet, &response, Ring::around(place, 4.0));
        if response.hovered() {
            painter.rect_filled(place, radius(4.0), palette.bg_row_hot);
        }
        let at = track.lines.iter().position(|line| line.id == offer.id);
        // A check box named by the sensor, ticked where its line is drawn.
        Told::of_content(egui::Role::CheckBox)
            .checked(at.is_some())
            .on(sheet, &response);

        let middle = place.center().y;
        let mut x = left + ROW_X;
        // The tick, drawn here rather than borrowed from a checkbox.
        let tick = Rect::from_min_size(pos2(x, middle - TICK / 2.0), vec2(TICK, TICK));
        painter.rect_filled(tick, radius(3.0), palette.bg_sunken);
        painter.rect_stroke(
            tick,
            radius(3.0),
            Stroke::new(1.0, palette.line),
            StrokeKind::Inside,
        );
        if at.is_some() {
            let glyph = size::TEXT;
            icons::paint(
                sheet,
                Icon::Check,
                Rect::from_center_size(tick.center(), vec2(glyph, glyph)),
                palette.accent,
            );
        }
        x += TICK + ROW_GAP;
        // The swatch it is drawn in, or the empty place of one.
        let swatch_at = pos2(x, middle - swatch::HIGH / 2.0);
        match at.and_then(|index| track.lines.get(index)) {
            Some(line) => swatch::paint(&painter, swatch_at, line.slot, line.uncoloured, palette),
            None => {
                painter.rect_stroke(
                    Rect::from_min_size(swatch_at, vec2(swatch::WIDE, swatch::HIGH)),
                    radius(1.0),
                    Stroke::new(1.0, palette.line),
                    StrokeKind::Inside,
                );
            }
        }
        x += swatch::WIDE + ROW_GAP;
        // The reading where it is drawn, at the row's end; the name gives
        // way to it.
        let baseline = middle - text / 2.0 + baseline_in(Face::Body, size::TEXT, text);
        let mut end = left + row_width - ROW_X;
        if let Some(index) = at {
            let value = values.get(index).copied().flatten();
            let unit = Text::new(
                &painter,
                &words.unit(track.kind, value),
                Face::Mono,
                size::SMALL,
                0.0,
                palette.ink_faint,
            );
            let reading = Text::new(
                &painter,
                &format!("{} ", words.reading(value, track.kind)),
                Face::Mono,
                size::TEXT,
                0.0,
                palette.ink,
            );
            end -= unit.width();
            unit.paint_on_baseline(&painter, end, baseline);
            end -= reading.width();
            reading.paint_on_baseline(&painter, end, baseline);
            end -= ROW_GAP;
        }
        Clipped::new(
            &painter,
            &offer.name,
            Face::Body,
            size::TEXT,
            0.0,
            if at.is_some() {
                palette.ink
            } else {
                palette.ink_dim
            },
            (end - x).max(0.0),
        )
        .text
        .paint_on_baseline(&painter, x, baseline);
        if activated(sheet, &response, false) {
            pressed = Some(offer.id.clone());
        }
        y += row;
    }
    let _ = scroller.end(sheet, palette, focus);
    let painter = frame_painter;
    y = view.max.y;

    // The foot: what the next tick does.
    if let Some(lines) = &foot_lines {
        y += look::SPACE[2];
        painter.rect_filled(
            Rect::from_min_size(pos2(left, y), vec2(inner, 1.0)),
            0.0,
            palette.line_soft,
        );
        y += 1.0 + look::SPACE[2];
        for line in lines {
            line.paint_in_line(&painter, pos2(left + ROW_X, y), small);
            y += small;
        }
    }

    if let Some(id) = pressed {
        let ids: Vec<String> = track.lines.iter().map(|line| line.id.clone()).collect();
        history.picks.choose(track.kind, toggled(&ids, &id));
        // What the recorder made of the pick, every kind at once
        // (`remember`): a sensor this layout has not got never became a
        // line.
        history.remember = Some(chosen_to(&history.picks.tracks(&model.sensors)));
    }
    // Escape, and a press beside the sheet and the count, close it; the
    // keyboard goes back to the count (`Focus::trap`).
    let beside = ui.input(|input| {
        input.pointer.primary_pressed()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|at| !rect.contains(at) && !tag.contains(at))
    });
    if focus.escaped() || beside {
        history.sheet = None;
    }
}

/// The legend under a chart, a list: every line's swatch, its name,
/// and where it stands now, in rows that wrap.
fn legend(
    ui: &Ui,
    model: &Model,
    track: &Track,
    at: egui::Pos2,
    width: f32,
    palette: &Palette,
    words: &dyn Words,
) {
    let painter = ui.painter();
    let items = items(ui, model, track, palette, words);
    let line = line_height(size::BODY);
    let mut top = at.y + look::SPACE[3];
    for row in rows(&items, width) {
        let mut x = at.x + look::SPACE[5];
        // The row's items share their baseline: the name's, in a line of the
        // body's type.
        let baseline = top + baseline_in(Face::Body, size::BODY, line);
        for index in row {
            let (Some(item), Some(drawn)) = (items.get(index), track.lines.get(index)) else {
                continue;
            };
            swatch::paint(
                painter,
                pos2(x, top + (line - swatch::HIGH) / 2.0),
                drawn.slot,
                drawn.uncoloured,
                palette,
            );
            x += swatch::WIDE + 7.0;
            item.name.paint_on_baseline(painter, x, baseline);
            x += item.name.width() + 7.0;
            item.reading.paint_on_baseline(painter, x, baseline);
            x += item.reading.width();
            item.unit.paint_on_baseline(painter, x, baseline);
            x += item.unit.width() + 18.0;
        }
        top += line + look::SPACE[0];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `toggled` (ADR-0093): a drawn sensor comes off, another goes on at the
    /// end, and with four drawn the first makes room.
    #[test]
    fn a_press_on_a_row_takes_it_off_or_on_at_the_end() {
        let ids = |list: &[&str]| list.iter().map(|&each| each.to_owned()).collect::<Vec<_>>();
        assert_eq!(toggled(&ids(&["a", "b"]), "a"), ids(&["b"]));
        assert_eq!(toggled(&ids(&["a", "b"]), "c"), ids(&["a", "b", "c"]));
        assert_eq!(
            toggled(&ids(&["a", "b", "c", "d"]), "e"),
            ids(&["b", "c", "d", "e"])
        );
        assert_eq!(toggled(&ids(&["a"]), "a"), Vec::<String>::new());
    }
}
