// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The networks a search found, as a table (ADR-0278, the second look of
//! 2026-11-22).
//!
//! **A table and not a paragraph**, because that is what the rest of this
//! window is and because a picture of many overlapping shapes wants a
//! list beside it: it is also the only part of the page a screen reader
//! can be given whole, where the picture can be described at best.
//!
//! Twelve columns, every one of them read and none reckoned except the
//! top rate, which says so. The head of each sorts by it, through the
//! sensors' table's own head (`pages/sensors/sort_head.rs`), so the two
//! tables of this window sort the same way and say it the same way to a
//! screen reader.
//!
//! **Narrow pages drop columns** rather than squeeze them: the ones that
//! go are the ones a reader can do without, from the right of the list
//! in `ROOM`.

use egui::{Id, Rect, Ui, pos2};
use hwcockpit_ui_core::wireless::Network;

use crate::look::{Palette, SPACE, size};
use crate::pages::sensors::sort_head::{self, Head};
use crate::pages::wireless::Marked;
use crate::pages::wireless::detail::SWATCH;
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

/// What a row is sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Column {
    Name,
    #[default]
    Signal,
    Quality,
    Channel,
    Width,
    Band,
    Standard,
    Streams,
    Rate,
    Secured,
    Busy,
    Clients,
}

/// Every column, in the order they stand, with the room each wants and
/// whether it is a number. A page too narrow for them all drops from the
/// end of this list backwards - the name and the signal are never
/// dropped, which is why they stand first.
const ROOM: [(Column, f32, bool); 12] = [
    (Column::Name, 186.0, false),
    (Column::Signal, 146.0, false),
    (Column::Channel, 54.0, true),
    (Column::Width, 68.0, true),
    (Column::Band, 62.0, false),
    (Column::Standard, 96.0, false),
    (Column::Busy, 80.0, true),
    (Column::Clients, 70.0, true),
    (Column::Rate, 116.0, true),
    (Column::Streams, 60.0, true),
    (Column::Quality, 62.0, true),
    (Column::Secured, 80.0, false),
];

/// How tall one row stands.
fn row_height() -> f32 {
    line_height(size::TEXT) + 2.0 * SPACE[1]
}

/// How tall the whole table comes out, head and rows.
pub(crate) fn height(rows: usize) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "a list of networks")]
    let rows = rows as f32;
    sort_head::height() + rows * row_height()
}

/// The columns that fit in `width`, in their order. The name and the
/// signal always, whatever is left after them while there is room.
fn fitting(width: f32) -> Vec<(Column, f32, bool)> {
    let mut taken: Vec<(Column, f32, bool)> = Vec::new();
    let mut left = width;
    for &(column, room, numeric) in &ROOM {
        if left < room && taken.len() >= 2 {
            break;
        }
        taken.push((column, room, numeric));
        left -= room;
    }
    // Whatever is over goes to the name, which is the one that can use
    // it: a network's name is as long as somebody made it.
    if let Some(first) = taken.first_mut()
        && left > 0.0
    {
        first.1 += left;
    }
    taken
}

/// The networks in the order the table shows them, each still carrying
/// where it stands in the search's own list - which is what a pick is
/// held by, so that sorting by another column does not move it.
pub(crate) fn sorted<'a>(
    networks: &[(usize, &'a Network)],
    by: Column,
    down: bool,
) -> Vec<(usize, &'a Network)> {
    let mut rows: Vec<(usize, &Network)> = networks.to_vec();
    rows.sort_by(|&(_, left), &(_, right)| {
        let said = |network: &Network| network.name.to_lowercase();
        let ordering = match by {
            Column::Name => said(left).cmp(&said(right)),
            Column::Signal => left.signal_dbm.cmp(&right.signal_dbm),
            Column::Quality => left.quality.cmp(&right.quality),
            Column::Channel => left.channel.cmp(&right.channel),
            Column::Width => left.width_mhz.cmp(&right.width_mhz),
            Column::Band => left.band.cmp(&right.band),
            Column::Standard => left.standard.cmp(right.standard),
            Column::Streams => left.streams.cmp(&right.streams),
            Column::Rate => left.top_rate.cmp(&right.top_rate),
            Column::Secured => left.secured.cmp(&right.secured),
            Column::Busy => left.busy_percent.cmp(&right.busy_percent),
            Column::Clients => left.clients.cmp(&right.clients),
        };
        // A settled order where two are equal, so the table does not
        // shuffle itself between two searches.
        let ordering = if down { ordering.reverse() } else { ordering };
        ordering.then_with(|| said(left).cmp(&said(right)))
    });
    rows
}

/// What one cell says.
pub(crate) fn cell(network: &Network, column: Column, words: &dyn Words) -> String {
    let missing = || "–".to_owned();
    match column {
        // Our own is named as such and not only drawn brighter: a row
        // that differs by ink alone says nothing to a screen reader
        // (`STYLE.md`, "status never through colour alone").
        Column::Name => {
            let name = if network.name.is_empty() {
                words.wireless_hidden().to_owned()
            } else {
                network.name.clone()
            };
            if network.connected {
                format!("{name} · {}", words.wireless_ours())
            } else {
                name
            }
        }
        Column::Signal => format!("{} dBm", network.signal_dbm),
        Column::Quality => format!("{} %", network.quality),
        Column::Channel => network
            .channel
            .map_or_else(missing, |channel| channel.to_string()),
        Column::Width => network
            .width_mhz
            .map_or_else(missing, |width| format!("{width} MHz")),
        Column::Band => network
            .band
            .map_or_else(missing, |band| words.wireless_band(band.code())),
        Column::Standard => words.wifi_standard(network.standard).to_owned(),
        Column::Streams => network
            .streams
            .map_or_else(missing, |streams| format!("{streams}×{streams}")),
        Column::Rate => network
            .top_rate
            .map_or_else(missing, |rate| format!("{} Mbit/s", words.rate_of(rate))),
        Column::Secured => words.wireless_secured(network.secured).to_owned(),
        Column::Busy => network
            .busy_percent
            .map_or_else(missing, |busy| format!("{busy} %")),
        Column::Clients => network
            .clients
            .map_or_else(missing, |clients| clients.to_string()),
    }
}

/// What a frame of the table did: which head was pressed, and which
/// network is picked now.
pub(crate) struct Touched {
    pub(crate) sort_by: Option<Column>,
    /// Where the picked network stands in the search's own list, or
    /// nothing where the pick was taken back.
    pub(crate) picked: Option<usize>,
}

/// Draws the table from `top` across `place`.
///
/// A row is a button that picks its network: the detail under the table
/// then speaks of it, and the picture rings its shape. Pressing the
/// picked row again takes the pick back.
pub(crate) fn show(
    ui: &Ui,
    place: Rect,
    rows: &[(usize, &Network)],
    by: (Column, bool),
    marked: &Marked,
    palette: &Palette,
    state: &mut State,
) -> Touched {
    let picked = marked.picked;
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let columns = fitting(place.width());
    let mut pressed = None;
    let mut picked = picked;

    // The heads, each the button that sorts by it.
    let mut x = place.min.x;
    for &(column, room, numeric) in &columns {
        let head = Head {
            label: words.wireless_column(name_of(column)),
            numeric,
            sorted: (by.0 == column).then_some(!by.1),
        };
        let (response, _) = sort_head::show(
            ui,
            Id::NULL.with(("wireless-column", name_of(column))),
            &head,
            x,
            x + room,
            place.min.y,
            false,
            palette,
            state,
        );
        if response.clicked() {
            pressed = Some(column);
        }
        x += room;
    }

    // Every row a stop of its own, so that the pick can be made from the
    // keyboard as well as the pointer.
    let top = place.min.y + sort_head::height();
    let row_of = |at: usize| {
        Rect::from_min_size(
            pos2(
                place.min.x,
                f32::from(u16::try_from(at).unwrap_or(0)).mul_add(row_height(), top),
            ),
            egui::vec2(place.width(), row_height()),
        )
    };
    let responses: Vec<egui::Response> = rows
        .iter()
        .enumerate()
        .map(|(at, &(index, _))| {
            ui.interact(
                row_of(at),
                Id::NULL.with(("wireless-row", index)),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
        })
        .collect();
    for (&(index, network), response) in rows.iter().zip(&responses) {
        // One button saying the whole row: a reader meets a row as one
        // thing, not as twelve cells it would have to walk.
        Told::button(&row_speech(network, words))
            .checked(Some(index) == picked)
            .on(ui, response);
    }
    for (&(index, _), response) in rows.iter().zip(&responses) {
        if crate::shell::focus::activated(ui, response, false) {
            // The picked row again takes the pick back, so that the
            // detail can be closed without hunting for a cross.
            picked = (picked != Some(index)).then_some(index);
        }
    }

    paint_rows(
        ui, place, rows, &responses, marked, &columns, palette, state,
    );
    Touched {
        sort_by: pressed,
        picked,
    }
}

/// The rows themselves: the ground of the picked one, its mark, and
/// every cell clipped to its own column.
#[expect(
    clippy::too_many_arguments,
    reason = "the table, its ink and its words"
)]
fn paint_rows(
    ui: &Ui,
    place: Rect,
    rows: &[(usize, &Network)],
    responses: &[egui::Response],
    marked: &Marked,
    columns: &[(Column, f32, bool)],
    palette: &Palette,
    state: &mut State,
) {
    let Marked { picked, keys } = *marked;
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let line = line_height(size::TEXT);
    for (&(index, network), response) in rows.iter().zip(responses) {
        let on = Some(index) == picked;
        let row = response.rect;
        let y = row.min.y;
        if on {
            painter.rect_filled(row, crate::shell::radius(4.0), palette.bg_row_hot);
        } else if response.hovered() {
            painter.rect_filled(row, crate::shell::radius(4.0), palette.bg_row);
        }
        if on {
            // The pick is a mark and not a ground alone: a row that
            // differs by ink says nothing in a contrast theme
            // (`STYLE.md`, "status never through colour alone").
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(row.min.x, row.min.y + SPACE[0]),
                    pos2(row.min.x + 2.0, row.max.y - SPACE[0]),
                ),
                1.0,
                palette.ink,
            );
        }
        state
            .focus
            .stop(ui, response, crate::shell::focus::Ring::around(row, 4.0));
        let key = palette
            .keys
            .get(keys.get(index).copied().unwrap_or(0))
            .copied()
            .unwrap_or(palette.ink);
        let mut x = place.min.x;
        for &(column, room, numeric) in columns {
            let ink = if network.connected || on {
                palette.ink
            } else {
                palette.ink_dim
            };
            let said = cell(network, column, words);
            let face = if numeric || column == Column::Signal {
                Face::Mono
            } else {
                Face::Body
            };
            let text = Text::new(painter, &said, face, size::TEXT, 0.0, ink);
            // A number stands on the column's right edge, a word on its
            // left - as the sensors' table sets them.
            let at = if numeric {
                x + room - SPACE[3] - text.width()
            } else if column == Column::Signal {
                x + SPACE[3] + BAR + SPACE[2]
            } else if column == Column::Name {
                // The key's swatch, which is the same hue as the shape
                // in the picture - that is the whole point of it.
                x + SPACE[3] + SWATCH + SPACE[2]
            } else {
                x + SPACE[3]
            };
            // Clipped to its own column: a cell too long for its room
            // is cut rather than drawn into its neighbour.
            let cell = Rect::from_min_max(pos2(x, y), pos2(x + room - SPACE[2], y + row_height()));
            text.paint_in_line(&painter.with_clip_rect(cell), pos2(at, y + SPACE[1]), line);
            if column == Column::Signal {
                bar(ui, pos2(x + SPACE[3], y), network, key, palette);
            }
            if column == Column::Name {
                painter.rect_filled(
                    Rect::from_min_size(
                        pos2(x + SPACE[3], y + (row_height() - SWATCH) / 2.0),
                        egui::vec2(SWATCH, SWATCH),
                    ),
                    crate::shell::radius(3.0),
                    key,
                );
            }
            x += room;
        }
    }
}

/// What a row says to a screen reader: the whole row in one sentence,
/// because a reader meets it as one button and not as twelve cells.
fn row_speech(network: &Network, words: &dyn Words) -> String {
    ROOM.iter()
        .map(|&(column, _, _)| {
            format!(
                "{}: {}",
                words.wireless_column(name_of(column)),
                cell(network, column, words)
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// How wide the signal's bar is.
const BAR: f32 = 64.0;

/// The signal as a bar beside its figure: full at -30 dBm, empty at -95,
/// which is the picture's scale as well.
fn bar(ui: &Ui, at: egui::Pos2, network: &Network, key: egui::Color32, palette: &Palette) {
    use hwcockpit_ui_core::wireless::{STRONGEST_DBM, WEAKEST_DBM};

    let tall = 7.0;
    let top = at.y + (row_height() - tall) / 2.0;
    let whole = Rect::from_min_size(pos2(at.x, top), egui::vec2(BAR, tall));
    let painter = ui.painter();
    painter.rect_filled(whole, 2.0, palette.bg_sunken);
    let share = f32::from(i16::try_from(network.signal_dbm - WEAKEST_DBM).unwrap_or(0))
        / f32::from(i16::try_from(STRONGEST_DBM - WEAKEST_DBM).unwrap_or(1));
    let share = share.clamp(0.0, 1.0);
    if share > 0.0 {
        // In the network's own key, so that the eye can go from a row
        // to its shape by the colour as well as by the name.
        let ink = if network.connected {
            key
        } else {
            key.gamma_multiply(0.8)
        };
        painter.rect_filled(
            Rect::from_min_size(pos2(at.x, top), egui::vec2(BAR * share, tall)),
            2.0,
            ink,
        );
    }
}

/// The word a column is known by, in the catalogue and as the part of
/// its identifier that does not change with the language.
pub(crate) fn name_of(column: Column) -> &'static str {
    match column {
        Column::Name => "name",
        Column::Signal => "signal",
        Column::Quality => "quality",
        Column::Channel => "channel",
        Column::Width => "width",
        Column::Band => "band",
        Column::Standard => "standard",
        Column::Streams => "streams",
        Column::Rate => "rate",
        Column::Secured => "secured",
        Column::Busy => "busy",
        Column::Clients => "clients",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hwcockpit_ui_core::wireless::Band;

    fn network(name: &str, signal_dbm: i32, channel: u32) -> Network {
        Network {
            name: name.to_owned(),
            band: Some(Band::Five),
            channel: Some(channel),
            megahertz: 5180,
            signal_dbm,
            standard: "wifi6",
            secured: true,
            width_mhz: Some(80),
            connected: false,
            quality: 70,
            busy_percent: Some(12),
            clients: Some(2),
            streams: Some(2),
            top_rate: Some(12008),
        }
    }

    /// Sorting runs both ways, and two that are equal keep a settled
    /// order by their names rather than shuffling between searches.
    #[test]
    fn the_table_sorts_both_ways_and_settles_a_tie_by_name() {
        let (one, two, three) = (
            network("Zweite", -60, 36),
            network("Erste", -60, 40),
            network("Dritte", -50, 44),
        );
        let all = vec![(0, &one), (1, &two), (2, &three)];
        let named = |rows: Vec<(usize, &Network)>| {
            rows.into_iter()
                .map(|(_, network)| network.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            named(sorted(&all, Column::Signal, true)),
            ["Dritte", "Erste", "Zweite"],
            "strongest first, the tie by name"
        );
        assert_eq!(
            named(sorted(&all, Column::Signal, false)),
            ["Erste", "Zweite", "Dritte"]
        );
        assert_eq!(
            named(sorted(&all, Column::Name, false)),
            ["Dritte", "Erste", "Zweite"]
        );
    }

    /// A page too narrow for every column drops from the end, and never
    /// the name or the signal.
    #[test]
    fn a_narrow_page_drops_columns_from_the_end() {
        let kinds = |width| {
            fitting(width)
                .into_iter()
                .map(|(column, _, _)| column)
                .collect::<Vec<_>>()
        };
        let wide = kinds(2000.0);
        assert_eq!(wide.len(), ROOM.len(), "all of them fit");
        let narrow = kinds(400.0);
        assert_eq!(narrow.first(), Some(&Column::Name));
        assert!(narrow.len() < wide.len(), "{narrow:?}");
        // The two that are never dropped, even where nothing fits.
        let least = kinds(10.0);
        assert_eq!(least, vec![Column::Name, Column::Signal]);
    }

    /// What a column has nothing to say is a dash, not an empty cell and
    /// not a nought (ADR-0026).
    #[test]
    fn a_column_without_a_reading_is_a_dash() {
        let speech = crate::words::Speech::new(crate::words::locale::Locale::restore(
            Some("de"),
            None,
            "de-DE",
        ));
        let words: &dyn Words = &*speech;
        let mut quiet = network("Heimnetz", -60, 36);
        quiet.width_mhz = None;
        quiet.busy_percent = None;
        quiet.clients = None;
        quiet.streams = None;
        quiet.top_rate = None;
        quiet.channel = None;
        for column in [
            Column::Width,
            Column::Busy,
            Column::Clients,
            Column::Streams,
            Column::Rate,
            Column::Channel,
        ] {
            assert_eq!(cell(&quiet, column, words), "–", "{column:?}");
        }
        // And one that hides its name says so rather than standing empty.
        let mut hidden = network("", -60, 36);
        hidden.name = String::new();
        assert_eq!(cell(&hidden, Column::Name, words), "(verborgen)");
    }
}
