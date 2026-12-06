// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What is known about the network picked in the table, under it
//! (asked for on 2026-11-22; ADR-0281, ADR-0282).
//!
//! **Three lines to a reading**: its name, the reading, and under it in
//! the fainter ink what the reading is worth - where it comes from, what
//! it is not, or what else it implies. That third line is the point of
//! the box. The row above already says `2×2` and `1.200,8 Mbit/s`; what
//! it cannot say is that the one is read out of the MCS set and the
//! other is reckoned from it and never measured.
//!
//! **Two of the readings are not the row's.** "Verbunden mit" is the
//! rate this card has negotiated - a reading of the connection, not of
//! the neighbourhood, so it stands only on our own. "Auf diesem Kanal"
//! counts the rest of the search standing where the picked network
//! stands, which is the question the picture raises and the row cannot
//! answer.
//!
//! **Not here, and deliberately:** the access point's address and its
//! vendor (ADR-0133; the vendor table was set aside on 2026-11-22).

use egui::{Rect, Ui, pos2};
use hwcockpit_ui_core::wireless::{Network, Search, spans};

use crate::look::{self, Palette, SPACE, size};
use crate::pages::wireless::table::{self, Column};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// How wide one reading stands, name over reading over note.
const FACT: f32 = 168.0;

/// The padding inside the box.
const PAD: f32 = SPACE[5];

/// The key's swatch beside the heading, and in the table.
pub(crate) const SWATCH: f32 = 11.0;

/// One reading of the picked network, as the box draws it.
struct Fact {
    /// The name the window knows it by, which is also its label's key.
    name: &'static str,
    said: String,
    under: String,
}

/// How many lines a note may take before it is cut. Two, because one
/// of them - what kind of encryption is not read - does not fit in one
/// and saying half of it is worse than saying it in two.
const NOTE_LINES: usize = 2;

/// How tall one reading is: its label, its reading, and the note.
fn fact_height() -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "two lines")]
    let notes = NOTE_LINES as f32;
    notes.mul_add(
        line_height(size::CAPS),
        line_height(size::CAPS) + line_height(size::TEXT),
    )
}

/// How many readings stand beside each other in `width`, at least one.
fn per_row(width: f32, facts: usize) -> usize {
    #[expect(clippy::cast_sign_loss, reason = "a width, clamped above zero")]
    #[expect(clippy::cast_possible_truncation, reason = "a handful of readings")]
    let fits = ((width - 2.0 * PAD) / FACT).floor().max(1.0) as usize;
    fits.min(facts.max(1))
}

/// How tall the box comes out at that width, for `facts` readings.
pub(crate) fn height(width: f32, facts: usize) -> f32 {
    let rows = facts.max(1).div_ceil(per_row(width, facts));
    #[expect(clippy::cast_precision_loss, reason = "two or three rows")]
    let rows = rows as f32;
    2.0f32.mul_add(PAD, line_height(size::BODY) + SPACE[4])
        + rows.mul_add(fact_height(), (rows - 1.0) * SPACE[4])
}

/// How many readings the picked network has: our own carries the rate
/// it negotiated, the rest do not.
pub(crate) fn facts_of(network: &Network) -> usize {
    if network.connected { 9 } else { 8 }
}

/// What the box needs beyond the network itself.
pub(crate) struct Known<'a> {
    /// The whole search, for what else stands on this channel.
    pub(crate) search: &'a Search,
    /// Where the picked network stands in that search's own list, so
    /// that counting what else is on its channel does not count it.
    pub(crate) picked: usize,
    /// The rate this card has negotiated, where the interface says and
    /// the picked network is the one it is connected to.
    pub(crate) negotiated: Option<u64>,
    /// The picked network's key.
    pub(crate) key: egui::Color32,
}

/// Every reading, in the order the box reads them.
fn facts(network: &Network, known: &Known, words: &dyn Words) -> Vec<Fact> {
    let under = |name: &'static str| words.wireless_fact_under(name).to_owned();
    let mut facts = vec![
        Fact {
            name: "signal",
            said: table::cell(network, Column::Signal, words),
            under: format!(
                "{} {}",
                words.wireless_column("quality"),
                table::cell(network, Column::Quality, words)
            ),
        },
        Fact {
            name: "stands",
            said: words.wireless_stands_on(network.channel, network.width_mhz),
            under: network.band.map_or_else(String::new, |band| {
                let (from, to) = spans(network).unwrap_or((network.megahertz, network.megahertz));
                words.wireless_spans(band.code(), from, to)
            }),
        },
        Fact {
            name: "standard",
            said: table::cell(network, Column::Standard, words),
            under: String::new(),
        },
        Fact {
            name: "streams",
            said: table::cell(network, Column::Streams, words),
            under: under("streams"),
        },
        Fact {
            name: "rate",
            said: table::cell(network, Column::Rate, words),
            under: under("rate"),
        },
    ];
    if network.connected {
        facts.push(Fact {
            name: "negotiated",
            said: words.wireless_negotiated(known.negotiated),
            under: under("negotiated"),
        });
    }
    facts.push(Fact {
        name: "busy",
        said: table::cell(network, Column::Busy, words),
        under: words.wireless_clients_under(network.clients),
    });
    facts.push(Fact {
        name: "secured",
        said: table::cell(network, Column::Secured, words),
        under: under("secured"),
    });
    let beside = neighbours(network, known.picked, known.search);
    facts.push(Fact {
        name: "channel",
        said: words.wireless_on_this_channel(beside.len() + 1),
        under: beside.join(", "),
    });
    facts
}

/// The other networks standing where this one stands: the same band and
/// the same channel, named so that the count can be read.
fn neighbours(network: &Network, picked: usize, search: &Search) -> Vec<String> {
    let Some(band) = network.band else {
        return Vec::new();
    };
    search
        .in_band(band)
        .into_iter()
        .filter(|&(index, each)| {
            index != picked && each.channel == network.channel && !each.name.is_empty()
        })
        .map(|(_, each)| each.name.clone())
        .collect()
}

/// Draws the picked network's readings into `place`.
pub(crate) fn show(
    ui: &Ui,
    place: Rect,
    network: &Network,
    known: &Known,
    palette: &Palette,
    words: &dyn Words,
) {
    let painter = ui.painter();
    painter.rect_filled(place, crate::shell::radius(look::RADIUS), palette.bg_sunken);
    painter.rect_stroke(
        place,
        crate::shell::radius(look::RADIUS),
        egui::Stroke::new(1.0, palette.line),
        egui::StrokeKind::Inside,
    );

    let left = place.min.x + PAD;
    let top = place.min.y + PAD;
    let body = line_height(size::BODY);
    // The key's swatch, so that the box and the shape in the picture are
    // plainly the same network.
    painter.rect_filled(
        Rect::from_min_size(
            pos2(left, top + (body - SWATCH) / 2.0),
            egui::vec2(SWATCH, SWATCH),
        ),
        crate::shell::radius(3.0),
        known.key,
    );
    let heading = Text::new(
        painter,
        &table::cell(network, Column::Name, words),
        Face::Body,
        size::BODY,
        0.0,
        palette.ink,
    );
    let name_at = left + SWATCH + SPACE[2];
    heading.paint_in_line(
        &painter.with_clip_rect(Rect::from_min_max(
            pos2(name_at, top),
            pos2(place.max.x - PAD, top + body),
        )),
        pos2(name_at, top),
        body,
    );

    let facts = facts(network, known, words);
    let across = per_row(place.width(), facts.len());
    let mut y = top + body + SPACE[4];
    for row in facts.chunks(across) {
        let mut x = left;
        for fact in row {
            draw(painter, place, pos2(x, y), fact, palette, words);
            x += FACT;
        }
        y += fact_height() + SPACE[4];
    }
}

/// One reading: its name, the reading, and the note under it.
fn draw(
    painter: &egui::Painter,
    place: Rect,
    at: egui::Pos2,
    fact: &Fact,
    palette: &Palette,
    words: &dyn Words,
) {
    let caps = line_height(size::CAPS);
    let clip = painter.with_clip_rect(Rect::from_min_max(
        at,
        pos2(
            (at.x + FACT - SPACE[2]).min(place.max.x - PAD),
            at.y + fact_height(),
        ),
    ));
    Text::new(
        painter,
        &words.wireless_fact(fact.name).to_uppercase(),
        Face::Body,
        size::CAPS,
        0.08 * size::CAPS,
        palette.ink_faint,
    )
    .paint_in_line(&clip, at, caps);
    Text::new(
        painter,
        &fact.said,
        // The readings line up as figures, as they do in the table; the
        // two that are words do not.
        if matches!(fact.name, "standard" | "secured") {
            Face::Body
        } else {
            Face::Mono
        },
        size::TEXT,
        0.0,
        palette.ink,
    )
    .paint_in_line(&clip, pos2(at.x, at.y + caps), line_height(size::TEXT));
    // The note wraps rather than being cut: it is the one line of the
    // three that is a sentence.
    let mut y = at.y + caps + line_height(size::TEXT);
    for line in wrapped(
        painter,
        &fact.under,
        Face::Body,
        size::CAPS,
        palette.ink_faint,
        FACT - SPACE[3],
        0.0,
    )
    .into_iter()
    .take(NOTE_LINES)
    {
        line.paint_in_line(&clip, pos2(at.x, y), caps);
        y += caps;
    }
}

/// What the box says to a screen reader, as one sentence: the name and
/// then every reading with its note, in the order they are drawn.
pub(crate) fn speech(network: &Network, known: &Known, words: &dyn Words) -> String {
    let readings = facts(network, known, words)
        .into_iter()
        .map(|fact| {
            let label = words.wireless_fact(fact.name);
            if fact.under.is_empty() {
                format!("{label}: {}", fact.said)
            } else {
                format!("{label}: {} ({})", fact.said, fact.under)
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("{}. {readings}", table::cell(network, Column::Name, words))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hwcockpit_ui_core::wireless::Band;

    fn network(connected: bool) -> Network {
        Network {
            name: "Heimnetz".to_owned(),
            band: Some(Band::Five),
            channel: Some(116),
            megahertz: 5580,
            signal_dbm: -47,
            standard: "wifi6",
            secured: true,
            width_mhz: Some(80),
            connected,
            quality: 86,
            busy_percent: Some(9),
            clients: Some(3),
            streams: Some(2),
            top_rate: Some(12008),
        }
    }

    fn speech_of(connected: bool, search: &Search) -> String {
        speech_at(connected, 0, search)
    }

    fn speech_at(connected: bool, picked: usize, search: &Search) -> String {
        let speech = crate::words::Speech::new(crate::words::locale::Locale::restore(
            Some("de"),
            None,
            "de-DE",
        ));
        let words: &dyn Words = &*speech;
        super::speech(
            &network(connected),
            &Known {
                search,
                picked,
                negotiated: Some(574_000_000),
                key: egui::Color32::RED,
            },
            words,
        )
    }

    /// Every reading of the row stands in the box, and each one that has
    /// a note carries it: the note is what the row cannot say.
    #[test]
    fn the_box_says_where_each_reading_comes_from() {
        let said = speech_of(false, &Search::Never);
        assert!(said.starts_with("Heimnetz"), "{said}");
        for expected in [
            "Signal: -47 dBm (Qualität 86 %)",
            "Steht auf: Kanal 116 · 80 MHz (5 GHz, 5.540–5.620 MHz)",
            "Ströme: 2×2 (aus dem MCS-Satz)",
            "Bis zu: 1.200,8 Mbit/s (gerechnet, nicht gemessen)",
            "Ausgelastet: 9 % (3 Geräte am Zugangspunkt)",
        ] {
            assert!(said.contains(expected), "{expected} missing from {said}");
        }
    }

    /// The rate this card negotiated is a reading of the connection and
    /// stands on our own alone.
    #[test]
    fn only_our_own_connection_says_what_it_negotiated() {
        let ours = speech_of(true, &Search::Never);
        assert!(
            ours.contains("Verbunden mit: 574 Mbit/s (was diese Karte gerade aushandelt)"),
            "{ours}"
        );
        assert_eq!(facts_of(&network(true)), 9);
        let theirs = speech_of(false, &Search::Never);
        assert!(!theirs.contains("Verbunden mit"), "{theirs}");
        assert_eq!(facts_of(&network(false)), 8);
    }

    /// What else stands on the channel is counted with the picked one
    /// and the others are named - which is what the picture raises and
    /// the row cannot answer.
    #[test]
    fn the_box_counts_what_else_stands_on_the_channel() {
        let mut beside = network(false);
        beside.name = "Heimnetz IoT".to_owned();
        beside.signal_dbm = -58;
        let mut elsewhere = network(false);
        elsewhere.name = "Werkstatt".to_owned();
        elsewhere.channel = Some(36);
        elsewhere.megahertz = 5180;
        let search = Search::Found(vec![network(false), beside, elsewhere]);
        let said = speech_at(false, 0, &search);
        assert!(
            said.contains("Auf diesem Kanal: 2 Netze (Heimnetz IoT)"),
            "{said}"
        );
    }

    /// A narrow box stacks the readings rather than squeezing them.
    #[test]
    fn the_readings_wrap_and_never_outrun_their_number() {
        assert_eq!(per_row(2.0 * PAD + FACT * 0.5, 9), 1, "narrower than one");
        assert_eq!(per_row(2.0 * PAD + FACT * 3.4, 9), 3);
        assert_eq!(per_row(4000.0, 9), 9, "never more than there are");
        assert!(height(400.0, 9) > height(4000.0, 9));
    }
}
