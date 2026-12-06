// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The network interfaces' card (F-036, ADR-0035), with [`links_of`],
//! [`rate_room_of`] and [`rates_at_their_longest`].
//!
//! **One line per connected interface**, in the order the service lists
//! them, each a column of its own and, where its hour holds a line, a second
//! column with that hour (asked for on 2026-11-22):
//!
//! - its name - cut short with its whole behind it where the column is too
//!   narrow -, and beside it what sort of line it is in the accent, as the
//!   network page's head says it ("Ethernet", "WLAN"), and its link speed as
//!   the page writes it - both directions where they differ, the sentence
//!   of the page's tag behind it -, left out where the driver names none.
//!   A connected wireless interface has, beside its medium, the standard
//!   Windows named ("Wi-Fi 6 oder 6E"), the channel's number with the
//!   page's sentence behind it ("Kanal 116") and the signal ("Signal −53
//!   dBm"), from the readings the page's rows have (ADR-0157); the standard
//!   is left out where Windows withholds it, the channel where Windows gave
//!   none, and a signal missing now is a dash (ADR-0026). The tags go on in
//!   further lines under the name where the column is too narrow for them
//!   beside it, as a card's head sets its badges (`head.rs`).
//! - under it what came in and what went out this cycle, each rate given
//!   the room of the longest a rate is written in, so that "Gesendet"
//!   begins at one place in every line and at every reading; before each
//!   the swatch of its line in the hour, where the hour is drawn.
//! - under the rates what the interface has carried, both ways in one
//!   line, and since when: "3,6 GiB empfangen · 591 MiB gesendet, seit dem
//!   Start der Schnittstelle" - the counters run since the interface
//!   started, not since the service or the machine did
//!   (`crates/hwcockpit-hw/src/network.rs`); a direction without a reading
//!   is a dash.
//! - the last hour of both directions in a small chart (`network/column.rs`),
//!   beside the name, the rates and the amounts from `SECOND_FROM` inside
//!   the card - the width a drive's card puts its second column beside its
//!   rows from, so that the tiles under the hour change their form together
//!   -, 24 px after the rates' line, and under them, 14 px down, in a
//!   narrower card.
//!
//! **The interfaces nothing is plugged into** are gathered in one line at the
//! card's foot, in the faint ink, after the connected ones and under a line of
//! their own: "Nicht verbunden: WLAN, Ethernet 3", in the order the service
//! lists them; where none is connected that line is all the card holds, and the
//! card stays (decided on 2026-11-22). An interface that connects moves up into
//! a line of its own, one that loses its connection goes into the foot line -
//! the card is laid out afresh every frame from the service's list. The foot
//! line is no link; the card's name leads to the network page, where such an
//! interface keeps its quiet card. Each one is still enumerated and still
//! named, as ADR-0035 has it: it keeps its place in the service's list and
//! reports no readings - only its line of dashes on this card has given way to
//! its name in the foot line.

mod column;

use egui::{CornerRadius, Id, Painter, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::NetworkInfo;

use self::column::{Column, Hours, INTO, OUT, hours_of};
use super::drives::{Half, Pair, SECOND_FROM, SECOND_GAP, SECOND_LEAST, mono_ch};
use super::figures::{Lookup, said};
use super::head::{self, Head};
use super::{Cx, Overview, panel};
use crate::charts::history::Readings;
use crate::components::clipped::Clipped;
use crate::components::tag::Tag;
use crate::look::{self, Palette, size};
use crate::pages::network::reckoning::{seen_of, signal_of};
use crate::shell::State;
use crate::shell::route::Page;
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;
use crate::words::shared::bytes_per;

/// The body's padding: 10 px above, 12 px beside and below.
const BODY_TOP: f32 = look::SPACE[4];
const BODY_SIDE: f32 = look::SPACE[5];
const BODY_BOTTOM: f32 = look::SPACE[5];

/// Between two lines: 10 px of margin, a line of `line_soft`,
/// 10 px of padding.
const BETWEEN: f32 = look::SPACE[4];

/// The gap between the name's row and the rates', and between the rates
/// and the amounts (2 px).
const ROW_GAP: f32 = look::SPACE[0];

/// The gap between the name and its first tag and between two tags
/// (10 px), and between the lines they wrap into (2 px), as a card's head
/// sets its badges (`head.rs`).
const TAG_GAP: f32 = look::SPACE[4];
const TAG_ROW_GAP: f32 = look::SPACE[0];

/// What a connected wireless interface says of its connection (`Air`,
/// ADR-0157).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Air {
    /// The standard by the service's code, where Windows named one.
    pub(crate) standard: Option<String>,
    /// The channel's number, where Windows gave one.
    pub(crate) channel: Option<u32>,
    /// The signal now, in dBm, where it has a reading.
    pub(crate) signal: Option<f64>,
}

/// One interface of the card (`Link`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Link {
    /// Its prefix, which the list is keyed by.
    pub(crate) key: String,
    /// What it is called.
    pub(crate) name: String,
    /// Whether anything is plugged into it.
    pub(crate) connected: bool,
    /// The service's word for what sort of line it is: `ethernet`,
    /// `wireless`.
    pub(crate) medium: String,
    /// Its link speed each way, in bits a second, where the driver names
    /// one.
    pub(crate) speed_in: Option<u64>,
    pub(crate) speed_out: Option<u64>,
    /// What came in this cycle, where it reported anything.
    pub(crate) into: Option<f64>,
    /// And what went out.
    pub(crate) out: Option<f64>,
    /// What it has carried each way since it started.
    pub(crate) data_in: Option<f64>,
    pub(crate) data_out: Option<f64>,
    /// What it says of its connection, where it is a connected wireless
    /// interface whose signal the layout has.
    pub(crate) air: Option<Air>,
    /// The hour of both directions, where it is connected and its hour
    /// holds a line.
    pub(crate) hours: Option<Hours>,
}

/// One line per interface: the names, the media, the link speeds and what
/// Windows says of a wireless connection from the answer to
/// `network.list`, the readings from the frame - read as the network page
/// reads them (`seen_of`, `signal_of`) - and the hour from `column`, a
/// sensor's hour read in place.
pub(crate) fn links_of<'a>(
    lines: &[NetworkInfo],
    lookup: &Lookup<'_>,
    column: &dyn Fn(&str) -> Readings<'a>,
    words: &dyn Words,
) -> Vec<Link> {
    lines
        .iter()
        .map(|line| {
            let seen = seen_of(line, lookup, column);
            Link {
                key: line.prefix.clone(),
                name: line.name.clone(),
                connected: line.connected,
                medium: line.medium.clone(),
                speed_in: line.link_in,
                speed_out: line.link_out,
                into: seen.into,
                out: seen.out,
                data_in: seen.data_in,
                data_out: seen.data_out,
                air: signal_of(line, lookup).map(|id| Air {
                    standard: line.standard.clone(),
                    channel: line.channel,
                    signal: lookup.now(Some(&id)),
                }),
                hours: line
                    .connected
                    .then(|| hours_of(&line.prefix, column, words))
                    .flatten(),
            }
        })
        .collect()
}

/// The longest a rate is written in, in each unit before the next begins:
/// a byte a second under the gibibyte, the
/// mebibyte and the kibibyte.
fn rates_at_their_longest(words: &dyn Words) -> Vec<String> {
    ["GiB", "MiB", "KiB"]
        .into_iter()
        .map(|named| said(Some(bytes_per(named) - 1.0), "throughput", words))
        .collect()
}

/// How many characters each rate is given room for: the longest a rate is
/// written in, and
/// no fewer than the longest on the card now.
pub(crate) fn rate_room_of(links: &[Link], words: &dyn Words) -> usize {
    rates_at_their_longest(words)
        .into_iter()
        .chain(links.iter().flat_map(|link| {
            [
                said(link.into, "throughput", words),
                said(link.out, "throughput", words),
            ]
        }))
        .map(|figure| figure.chars().count())
        .max()
        .unwrap_or(0)
}

/// Whether the card is drawn: where the service enumerated an interface,
/// connected or not.
pub(crate) fn shown(cx: &Cx<'_>) -> bool {
    !cx.interfaces.is_empty()
}

/// The tags beside an interface's name, each with the sentence behind it:
/// its medium in the accent; on a connected wireless interface the
/// standard, the channel and the signal, each where there is one to say;
/// its link speed, where the driver names one.
fn tags_of(
    painter: &Painter,
    link: &Link,
    palette: &Palette,
    words: &dyn Words,
) -> Vec<(Tag, Option<String>)> {
    let mut tags = vec![(
        Tag::new(
            painter,
            words.medium_name(&link.medium),
            palette.accent,
            palette.line,
        ),
        None,
    )];
    if let Some(air) = &link.air {
        if let Some(code) = &air.standard {
            tags.push((
                Tag::plain(painter, words.wifi_standard(code), palette),
                None,
            ));
        }
        if let Some(channel) = air.channel {
            tags.push((
                Tag::plain(painter, &words.network_channel_tag(channel), palette),
                Some(words.network_channel_why().to_owned()),
            ));
        }
        // As wide as its figures tabular, so that the tags after it keep
        // their place from reading to reading.
        tags.push((
            Tag::plain(painter, &words.network_signal_tag(air.signal), palette).tabular(painter),
            None,
        ));
    }
    if let Some(speed) = words.network_link_tag(link.speed_in, link.speed_out) {
        tags.push((
            Tag::plain(painter, &speed, palette).tabular(painter),
            words.network_link_of(link.speed_in, link.speed_out),
        ));
    }
    tags
}

/// How far a line reaches over its baseline and under it.
#[derive(Debug, Clone, Copy, Default)]
struct Reach {
    above: f32,
    below: f32,
}

/// The name and its tags, laid out in a column `width` wide (`Names`).
struct Names {
    name: Clipped,
    tags: Vec<(Tag, Option<String>)>,
    /// Where each tag stands: the line it is on, and how far in.
    placed: Vec<(usize, f32)>,
    /// The lines, the name's first.
    lines: Vec<Reach>,
}

impl Names {
    fn new(
        painter: &Painter,
        link: &Link,
        width: f32,
        palette: &Palette,
        words: &dyn Words,
    ) -> Self {
        let name = Clipped::new(
            painter,
            &link.name,
            Face::Body,
            size::BODY,
            0.0,
            palette.ink,
            width,
        );
        let body = line_height(size::BODY);
        let above = name.text.baseline_in(body);
        let mut lines = vec![Reach {
            above,
            below: body - above,
        }];
        let tags = tags_of(painter, link, palette, words);
        let mut placed = Vec::new();
        let mut end = name.width();
        for (tag, _) in &tags {
            let mut at = end + TAG_GAP;
            if at + tag.width() > width + 0.01 {
                lines.push(Reach::default());
                at = 0.0;
            }
            if let Some(line) = lines.last_mut() {
                line.above = line.above.max(tag.baseline());
                line.below = line.below.max(tag.height() - tag.baseline());
            }
            placed.push((lines.len() - 1, at));
            end = at + tag.width();
        }
        Self {
            name,
            tags,
            placed,
            lines,
        }
    }

    fn height(&self) -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "a line or two")]
        let gaps = self.lines.len().saturating_sub(1) as f32 * TAG_ROW_GAP;
        self.lines
            .iter()
            .map(|line| line.above + line.below)
            .sum::<f32>()
            + gaps
    }

    /// Draws them from `x` and `top`.
    fn show(&self, ui: &Ui, id: Id, x: f32, top: f32, palette: &Palette, state: &mut State) {
        let mut baselines = Vec::new();
        let mut y = top;
        for (index, line) in self.lines.iter().enumerate() {
            if index > 0 {
                y += TAG_ROW_GAP;
            }
            baselines.push(y + line.above);
            y += line.above + line.below;
        }
        let first = baselines.first().copied().unwrap_or(top);
        self.name.show(
            ui,
            id.with("name"),
            x,
            first,
            line_height(size::BODY),
            palette,
            state,
        );
        for (index, ((tag, says), (line, at))) in self.tags.iter().zip(&self.placed).enumerate() {
            let baseline = baselines.get(*line).copied().unwrap_or(first);
            tag.show(
                ui,
                id.with(("tag", index)),
                pos2(x + at, baseline - tag.baseline()),
                says.as_deref(),
                palette,
                state,
            );
        }
    }
}

/// The first column of a connected interface's line, laid out: the name
/// with its tags, the rates, and what it has carried.
struct First {
    names: Names,
    rates: Pair,
    carried: Vec<Text>,
    /// How wide it is laid out.
    width: f32,
}

impl First {
    fn height(&self) -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "a line or two")]
        let carried = self.carried.len() as f32 * line_height(size::SMALL);
        self.names.height() + ROW_GAP + self.rates.height(self.width) + ROW_GAP + carried
    }

    /// Draws it from `x` and `top`.
    fn show(&self, ui: &Ui, id: Id, x: f32, top: f32, palette: &Palette, state: &mut State) {
        let mut y = top;
        self.names.show(ui, id, x, y, palette, state);
        y += self.names.height() + ROW_GAP;
        y += self
            .rates
            .show(ui, id.with("rates"), pos2(x, y), self.width, palette, state);
        y += ROW_GAP;
        let line = line_height(size::SMALL);
        for text in &self.carried {
            text.paint_in_line(ui.painter(), pos2(x, y), line);
            y += line;
        }
    }
}

/// The two rates, each given `room`, with the swatch of its line before it
/// where the interface's hour is drawn.
fn rates_of(
    painter: &Painter,
    link: &Link,
    room: f32,
    palette: &Palette,
    words: &dyn Words,
) -> Pair {
    let charted = link.hours.is_some();
    let half = |term: &str, value: Option<f64>, slot: usize| {
        let mut half = Half::new(painter, term, &said(value, "throughput", words), palette);
        half.room = room;
        half.swatch = charted.then_some(slot);
        half
    };
    Pair {
        halves: vec![
            half(words.network_in(), link.into, INTO),
            half(words.network_out(), link.out, OUT),
        ],
    }
}

/// A connected interface's line, laid out (`Row`).
struct Row<'a> {
    link: &'a Link,
    first: First,
    second: Option<Column<'a>>,
    /// Where the second column's content begins from the card's frame,
    /// where it stands beside the first; nothing where it stands under it.
    beside: Option<f32>,
}

impl Row<'_> {
    fn height(&self) -> f32 {
        let first = self.first.height();
        match (&self.second, self.beside) {
            (Some(second), Some(_)) => first.max(second.height()),
            (Some(second), None) => first + SECOND_GAP + second.height(),
            (None, _) => first,
        }
    }
}

/// The card's body laid out inside a frame `inner` wide: the connected
/// interfaces' lines and the foot line of the others (`Laid`).
struct Laid<'a> {
    rows: Vec<Row<'a>>,
    /// "Nicht verbunden: …" broken into the lines of the card; none where
    /// every interface is connected.
    off: Vec<Text>,
}

fn lay<'a>(
    painter: &Painter,
    inner: f32,
    links: &'a [Link],
    palette: &Palette,
    words: &dyn Words,
) -> Laid<'a> {
    let body = inner - 2.0 * BODY_SIDE;
    #[expect(clippy::cast_precision_loss, reason = "a dozen characters")]
    let room = rate_room_of(links, words) as f32 * mono_ch(size::TEXT);
    let rows = links
        .iter()
        .filter(|link| link.connected)
        .map(|link| {
            let rates = rates_of(painter, link, room, palette, words);
            let second = link
                .hours
                .as_ref()
                .map(|hours| Column::new(painter, hours, palette, words));
            // Beside: 24 px after the rates' line, as wide as the rest, where
            // the card is as wide as a drive's that has its second column
            // beside and leaves the hour its least.
            let wide = rates.width().min(body);
            let left = BODY_SIDE + wide + 2.0 * BODY_SIDE;
            let beside = second
                .as_ref()
                .map(|_| left)
                .filter(|left| inner >= SECOND_FROM && inner - left - BODY_SIDE >= SECOND_LEAST);
            let width = if beside.is_some() { wide } else { body };
            let carried = wrapped(
                painter,
                &words.network_carried_both(link.data_in, link.data_out),
                Face::Body,
                size::SMALL,
                palette.ink_dim,
                width,
                0.0,
            );
            Row {
                link,
                first: First {
                    names: Names::new(painter, link, width, palette, words),
                    rates,
                    carried,
                    width,
                },
                second,
                beside,
            }
        })
        .collect();
    let quiet: Vec<&str> = links
        .iter()
        .filter(|link| !link.connected)
        .map(|link| link.name.as_str())
        .collect();
    let off = if quiet.is_empty() {
        Vec::new()
    } else {
        wrapped(
            painter,
            &words.network_off_named(&quiet),
            Face::Body,
            size::SMALL,
            palette.ink_faint,
            body,
            0.0,
        )
    };
    Laid { rows, off }
}

impl Laid<'_> {
    /// How many lines the body holds, the foot line counted.
    fn count(&self) -> usize {
        self.rows.len() + usize::from(!self.off.is_empty())
    }

    /// How tall the body comes out, its padding included.
    fn height(&self) -> f32 {
        let rows: f32 = self.rows.iter().map(Row::height).sum();
        #[expect(clippy::cast_precision_loss, reason = "a few interfaces")]
        let between = self.count().saturating_sub(1) as f32 * (2.0 * BETWEEN + 1.0);
        #[expect(clippy::cast_precision_loss, reason = "a line or two")]
        let off = self.off.len() as f32 * line_height(size::SMALL);
        BODY_TOP + rows + between + off + BODY_BOTTOM
    }

    /// Draws it from `top` inside the card's frame `inner`; says where each
    /// interface's hour stands, with whether it stands beside its line.
    #[expect(
        clippy::too_many_arguments,
        reason = "the body, its place and the frame's state"
    )]
    fn show(
        &self,
        ui: &Ui,
        id: Id,
        inner: Rect,
        top: f32,
        palette: &Palette,
        state: &mut State,
        words: &dyn Words,
    ) -> Vec<(String, Rect, bool)> {
        let painter = ui.painter().clone();
        let body = inner.width() - 2.0 * BODY_SIDE;
        let left = inner.min.x + BODY_SIDE;
        let mut hours = Vec::new();
        let mut y = top + BODY_TOP;
        let rule = |y: f32| {
            let rule = Rect::from_min_size(pos2(left, y), vec2(body, 1.0));
            painter.rect_filled(snapped(ui, rule), CornerRadius::ZERO, palette.line_soft);
        };
        for (index, row) in self.rows.iter().enumerate() {
            if index > 0 {
                y += BETWEEN;
                rule(y);
                y += 1.0 + BETWEEN;
            }
            let key = &row.link.key;
            row.first.show(ui, id.with(key), left, y, palette, state);
            if let Some(second) = &row.second {
                let (x, at, width) = match row.beside {
                    Some(from) => (inner.min.x + from, y, inner.width() - from - BODY_SIDE),
                    None => (left, y + row.first.height() + SECOND_GAP, body),
                };
                second.show(
                    ui,
                    id.with((key, "hour")),
                    x,
                    at,
                    width,
                    palette,
                    state,
                    words,
                );
                hours.push((
                    key.clone(),
                    Rect::from_min_size(pos2(x, at), vec2(width, second.height())),
                    row.beside.is_some(),
                ));
            }
            y += row.height();
        }
        if !self.off.is_empty() {
            if !self.rows.is_empty() {
                y += BETWEEN;
                rule(y);
                y += 1.0 + BETWEEN;
            }
            let line = line_height(size::SMALL);
            for text in &self.off {
                text.paint_in_line(&painter, pos2(left, y), line);
                y += line;
            }
        }
        hours
    }
}

/// How tall the card comes out at `width`, its frame included.
pub(crate) fn height(ui: &Ui, width: f32, cx: &Cx<'_>, _overview: &Overview) -> f32 {
    let speech = cx.state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let inner = width - 2.0;
    let span = cx.small_span();
    let links = links_of(
        &cx.interfaces,
        &cx.look,
        &|id: &str| cx.model.record.readings(id).spanned(span),
        words,
    );
    let laid = lay(painter, inner, &links, &cx.palette, words);
    let head = head::height(painter, inner, &head_of(words), &cx.palette);
    2.0 + head + laid.height()
}

fn head_of(words: &dyn Words) -> Head<'static> {
    Head {
        name: words.network(),
        glyph: Some(Page::Network.glyph()),
        page: Some(Page::Network),
        ..Head::default()
    }
}

/// Draws the card in `rect`.
pub(crate) fn show(ui: &Ui, rect: Rect, cx: &mut Cx<'_>, _overview: &mut Overview) {
    let speech = cx.state.speech;
    let words: &dyn Words = &*speech;
    let palette = cx.palette;
    let painter = ui.painter().clone();
    let model = cx.model;
    let span = cx.small_span();
    let links = links_of(
        &cx.interfaces,
        &cx.look,
        &|id: &str| model.record.readings(id).spanned(span),
        words,
    );
    let inner = panel(ui, rect, &palette);
    let id = Id::NULL.with("overview-network");
    let placed = head::show(
        ui,
        id.with("head"),
        inner,
        &head_of(words),
        &palette,
        cx.state,
    );
    let laid = lay(&painter, inner.width(), &links, &palette, words);
    let hours = laid.show(
        ui,
        id,
        inner,
        inner.min.y + placed.height,
        &palette,
        cx.state,
        words,
    );
    #[cfg(test)]
    #[cfg(feature = "mock")]
    super::noted::with(|noted| {
        noted.hours.extend(
            hours
                .into_iter()
                .map(|(interface, rect, beside)| super::noted::Hour {
                    interface,
                    rect,
                    beside,
                }),
        );
    });
    #[cfg(not(all(test, feature = "mock")))]
    let _ = hours;
}

#[cfg(test)]
mod tests {
    //! The room a rate is given on the interfaces' card, and the card's body
    //! as it is laid out and painted - the medium and the link speed beside
    //! the name, a wireless connection's tags, the amounts with since when,
    //! the hour beside the line or under it, and the foot line of the
    //! interfaces nothing is plugged into (asked for and decided on
    //! 2026-11-22).

    use egui::epaint::ClippedShape;

    use super::*;
    use crate::look::DARK;
    use crate::preferences::Preferences;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// A connected wired interface with these rates, no link speed and no
    /// hour.
    fn line(into: Option<f64>, out: Option<f64>) -> Link {
        Link {
            key: "network/0".to_owned(),
            name: "Ethernet".to_owned(),
            connected: true,
            medium: "ethernet".to_owned(),
            speed_in: None,
            speed_out: None,
            into,
            out,
            data_in: None,
            data_out: None,
            air: None,
            hours: None,
        }
    }

    #[test]
    fn is_the_thirteen_characters_of_the_longest_a_rate_is_written_in() {
        let speech = speech();
        assert_eq!(
            said(Some(GIB - 1.0), "throughput", &*speech),
            "1.024,0 MiB/s"
        );
        assert_eq!(said(Some(MIB - 1.0), "throughput", &*speech), "1.024 KiB/s");
        assert_eq!(said(Some(KIB - 1.0), "throughput", &*speech), "1.023 B/s");
        assert_eq!(rate_room_of(&[], &*speech), 13);
    }

    #[test]
    fn is_that_whatever_the_interfaces_read() {
        let speech = speech();
        for links in [
            vec![line(Some(5.0 * KIB), Some(3.0 * KIB))],
            vec![line(Some(105.0 * KIB), Some(812.0))],
            vec![line(Some(117.3 * MIB), Some(2.4 * MIB))],
            vec![line(Some(GIB - 1.0), Some(1.2 * GIB))],
            vec![line(None, None)],
            vec![line(Some(5.0 * KIB), Some(3.0 * KIB)), line(None, None)],
        ] {
            assert_eq!(rate_room_of(&links, &*speech), 13);
        }
    }

    #[test]
    fn is_longer_than_every_rate_short_of_ten_thousand_gibibytes_a_second() {
        let speech = speech();
        let room = rate_room_of(&[], &*speech);
        let mut rates = vec![0.0, 0.4, 999.0, 999.5, 1000.0];
        for step in [KIB, MIB, GIB] {
            rates.extend([
                step - 1.0,
                step - 0.5,
                step,
                step + 1.0,
                999.95 * step,
                1000.0 * step,
            ]);
        }
        let mut rate = 1.0;
        while rate < 10_000.0 * GIB {
            rates.extend([rate, rate.round()]);
            rate *= 1.03;
        }
        rates.push(9_999.94 * GIB);
        let longer: Vec<String> = rates
            .iter()
            .map(|rate| said(Some(*rate), "throughput", &*speech))
            .filter(|figure| figure.chars().count() > room)
            .collect();
        assert!(longer.is_empty(), "{longer:?}");
        let longest = rates
            .iter()
            .map(|rate| said(Some(*rate), "throughput", &*speech).chars().count())
            .max();
        assert_eq!(longest, Some(room));
    }

    #[test]
    fn gives_way_to_a_rate_that_is_longer_still_in_either_direction() {
        let speech = speech();
        assert_eq!(
            said(Some(10_000.0 * GIB), "throughput", &*speech),
            "10.000,0 GiB/s"
        );
        assert_eq!(
            rate_room_of(&[line(Some(10_000.0 * GIB), Some(3.0 * KIB))], &*speech),
            14
        );
        assert_eq!(
            rate_room_of(
                &[
                    line(Some(3.0 * KIB), None),
                    line(None, Some(10_000.0 * GIB))
                ],
                &*speech
            ),
            14
        );
    }

    /// An interface as the service describes one.
    fn interface(prefix: &str, name: &str, medium: &str, connected: bool) -> NetworkInfo {
        serde_json::from_value(serde_json::json!({
            "prefix": prefix, "number": 0, "name": name, "adapter": name,
            "medium": medium, "connected": connected,
        }))
        .expect("an interface")
    }

    /// "is one count for the card: every interface the service enumerated,
    /// in and out" (`links_of` over two interfaces, then `rate_room_of`).
    #[test]
    fn is_one_count_for_the_card_every_interface_the_service_enumerated_in_and_out() {
        let speech = speech();
        let wired = interface("network/0", "Ethernet", "ethernet", true);
        let wireless = interface("network/1", "WLAN", "ethernet", false);
        let model = crate::pages::overview::cores::tests::machine(
            &[
                ("network/0/throughput/in", Some(5.0 * KIB)),
                ("network/0/throughput/out", Some(3.0 * KIB)),
                ("network/1/throughput/in", None),
                ("network/1/throughput/out", Some(10_000.0 * GIB)),
            ],
            "throughput",
        );
        let links = links_of(
            &[wired, wireless],
            &Lookup::of(&model),
            &|id: &str| model.record.readings(id),
            &*speech,
        );
        assert_eq!(
            links
                .iter()
                .map(|link| (link.into, link.out))
                .collect::<Vec<_>>(),
            [
                (Some(5.0 * KIB), Some(3.0 * KIB)),
                (None, Some(10_000.0 * GIB))
            ]
        );
        // The second line's sent rate is the longest on the card, and the
        // first line is given its room as well: the lines stand in one line.
        assert_eq!(rate_room_of(&links, &*speech), 14);
        assert_eq!(rate_room_of(&links[..1], &*speech), 13);
    }

    /// A tile of the overview at 1240 by 760: two to a row on a page of 977.
    const TILE: f32 = 482.5;

    /// A tile of a window 1780 wide, whose drives' cards have their second
    /// column beside: 752.5 px.
    const WIDE: f32 = 752.5;

    const MOMENTS: [f64; 6] = [
        1_700_000_000.0,
        1_700_000_001.0,
        1_700_000_002.0,
        1_700_000_003.0,
        1_700_000_004.0,
        1_700_000_005.0,
    ];
    const INTO_HOUR: [Option<f64>; 6] = [
        Some(40_000.0),
        Some(2_600_000.0),
        Some(900_000.0),
        Some(12_000.0),
        Some(30_000.0),
        Some(15_000.0),
    ];
    const OUT_HOUR: [Option<f64>; 6] = [
        Some(3_000.0),
        Some(41_000.0),
        Some(20_000.0),
        Some(4_000.0),
        Some(5_000.0),
        Some(3_000.0),
    ];

    /// The hour of both directions of `prefix`, as the card works it out.
    fn an_hour(prefix: &str) -> Option<Hours> {
        let speech = speech();
        hours_of(
            prefix,
            &|id: &str| {
                let values: &'static [Option<f64>] = if id.ends_with("/in") {
                    &INTO_HOUR
                } else {
                    &OUT_HOUR
                };
                Readings::given(&MOMENTS, values)
            },
            &*speech,
        )
    }

    /// The made-up machine's wired interface: a gigabit both ways, its
    /// rates, its amounts and its hour.
    fn wired() -> Link {
        Link {
            speed_in: Some(1_000_000_000),
            speed_out: Some(1_000_000_000),
            data_in: Some(3.6 * GIB),
            data_out: Some(591.0 * MIB),
            hours: an_hour("network/0"),
            ..line(Some(14.0 * KIB), Some(4.0 * KIB))
        }
    }

    /// A connected wireless interface as `--mock-wifi=connected` has it: the
    /// standard named, channel 116, a signal of −55 dBm, two link speeds.
    fn wireless() -> Link {
        Link {
            key: "network/1".to_owned(),
            name: "WLAN".to_owned(),
            medium: "wireless".to_owned(),
            speed_in: Some(573_500_000),
            speed_out: Some(480_400_000),
            air: Some(Air {
                standard: Some("wifi6".to_owned()),
                channel: Some(116),
                signal: Some(-55.0),
            }),
            hours: an_hour("network/1"),
            ..wired()
        }
    }

    /// An interface nothing is plugged into, named `name`.
    fn quiet(prefix: &str, name: &str) -> Link {
        Link {
            key: prefix.to_owned(),
            name: name.to_owned(),
            connected: false,
            ..line(None, None)
        }
    }

    /// The body of the card painted in a card `width` wide: the shapes, and
    /// each interface's hour with whether it stands beside its line.
    fn painted(links: &[Link], width: f32) -> (Vec<ClippedShape>, Vec<(String, Rect, bool)>) {
        let speech = speech();
        let ctx = crate::charts::testing::context();
        let mut state = State::from_preferences(&Preferences::default());
        let mut hours = Vec::new();
        let shapes = crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            let inner = width - 2.0;
            let laid = lay(ui.painter(), inner, links, &DARK, &*speech);
            let frame = Rect::from_min_size(pos2(1.0, 1.0), vec2(inner, laid.height()));
            hours = laid.show(
                ui,
                Id::NULL.with("network"),
                frame,
                1.0,
                &DARK,
                &mut state,
                &*speech,
            );
        });
        (shapes, hours)
    }

    /// The texts painted, each with its box.
    fn texts_of(links: &[Link], width: f32) -> Vec<(String, Rect)> {
        crate::charts::testing::texts(&painted(links, width).0)
    }

    /// The texts painted, in their order.
    fn said_at(links: &[Link], width: f32) -> Vec<String> {
        texts_of(links, width)
            .into_iter()
            .map(|(text, _)| text)
            .collect()
    }

    /// Where `text` was painted.
    fn place(links: &[Link], width: f32, text: &str) -> Rect {
        texts_of(links, width)
            .into_iter()
            .find(|(said, _)| said == text)
            .map_or_else(|| panic!("{text} at {width}"), |(_, rect)| rect)
    }

    fn has(said: &[String], text: &str) -> bool {
        said.iter().any(|each| each == text)
    }

    /// "Medium and link speed beside the name": the medium as the page's
    /// head says it, the link speed as the page writes it - one figure
    /// where both directions agree, both where they differ -, on the name's
    /// line where they fit; the speed left out where the driver names none,
    /// and no tag in its place.
    #[test]
    fn the_medium_and_the_link_speed_stand_beside_the_name_and_a_speed_not_named_is_left_out() {
        let said = said_at(&[wired()], TILE);
        for text in ["Ethernet", "1.000 Mbit/s"] {
            assert!(has(&said, text), "{text}: {said:?}");
        }
        // The name and its medium, both "Ethernet", on one line.
        let ethernet: Vec<Rect> = texts_of(&[wired()], TILE)
            .into_iter()
            .filter(|(text, _)| text == "Ethernet")
            .map(|(_, rect)| rect)
            .collect();
        assert_eq!(ethernet.len(), 2, "{ethernet:?}");
        let speed = place(&[wired()], TILE, "1.000 Mbit/s");
        assert!((speed.center().y - ethernet[1].center().y).abs() < 2.0);
        assert!(speed.min.x > ethernet[1].max.x && ethernet[1].min.x > ethernet[0].max.x);
        let differing = Link {
            speed_out: Some(480_400_000),
            speed_in: Some(573_500_000),
            ..wired()
        };
        assert!(has(&said_at(&[differing], TILE), "574 / 480 Mbit/s"));
        let unnamed = Link {
            speed_in: None,
            speed_out: None,
            ..wired()
        };
        let said = said_at(&[unnamed], TILE);
        assert!(!said.iter().any(|text| text.ends_with("bit/s")), "{said:?}");
        let english = Speech::new(Locale::restore(Some("en"), None, "en-GB"));
        assert_eq!(english.medium_name("wireless"), "Wi-Fi");
    }

    /// "The last hour of both directions": a small chart of two lines, the
    /// received with its fills and the sent dashed over it, on one axis -
    /// "vor 60 min" and "jetzt" under it, the heading's unit at its far end
    /// -, beside the line from `SECOND_FROM` inside the card and under it in
    /// the tile of a window of 1240; the swatches before the rates.
    #[test]
    fn the_hour_stands_beside_the_line_in_a_wide_card_and_under_it_in_a_narrow_one() {
        let (_, hours) = painted(&[wired()], WIDE);
        assert_eq!(hours.len(), 1);
        assert!(hours[0].2, "beside at {WIDE}: {hours:?}");
        let (_, hours) = painted(&[wired()], TILE);
        assert!(!hours[0].2, "under at {TILE}: {hours:?}");
        assert!(painted(&[wired()], SECOND_FROM + 2.0).1[0].2);
        assert!(!painted(&[wired()], SECOND_FROM + 1.5).1[0].2);
        for width in [WIDE, TILE] {
            let said = said_at(&[wired()], width);
            // The hour of the tests is six seconds long: "vor 5 s".
            for text in ["LETZTE STUNDE", "MiB/s", "2,5", "0", "vor 5 s", "jetzt"] {
                assert!(has(&said, text), "{text} at {width}: {said:?}");
            }
        }
        // Beside: the heading 24 px after the rates' line, level with the
        // name; under: at the line's left edge, under the amounts.
        let sent = place(&[wired()], WIDE, "4 KiB/s");
        let heading = place(&[wired()], WIDE, "LETZTE STUNDE");
        let name = place(&[wired()], WIDE, "Ethernet");
        assert!(
            heading.min.x > sent.max.x + 2.0 * BODY_SIDE - 1.0,
            "{heading:?} {sent:?}"
        );
        assert!(
            (heading.min.y - name.min.y).abs() < 6.0,
            "{heading:?} {name:?}"
        );
        let heading = place(&[wired()], TILE, "LETZTE STUNDE");
        let name = place(&[wired()], TILE, "Ethernet");
        let since = texts_of(&[wired()], TILE)
            .into_iter()
            .filter(|(text, _)| text.contains("empfangen") || text.contains("Schnittstelle"))
            .map(|(_, rect)| rect.max.y)
            .fold(0.0, f32::max);
        assert!(
            (heading.min.x - name.min.x).abs() < 0.5,
            "{heading:?} {name:?}"
        );
        assert!(
            heading.min.y > since + SECOND_GAP - 1.0,
            "{heading:?} {since}"
        );
        // Two lines drawn: the sent one dashed, in the second colour.
        let hours = an_hour("network/0").unwrap_or_else(|| panic!("an hour"));
        assert!(!hours.into.runs.is_empty() && !hours.out.runs.is_empty());
        assert_eq!(hours.into.axis, hours.out.axis, "one axis for both");
        assert_eq!(hours.unit, "MiB/s");
        // No line yet: no hour, no swatches, the line across the card.
        let bare = Link {
            hours: None,
            ..wired()
        };
        assert_eq!(painted(&[bare], WIDE).1, Vec::new());
    }

    /// "What it has carried, saying since when": one line, both directions
    /// with the page's words and "seit dem Start der Schnittstelle"; a
    /// direction without a reading a dash, and the line kept.
    #[test]
    fn the_amounts_stand_in_one_line_and_say_since_when() {
        let speech = speech();
        let joined = said_at(&[wired()], TILE).join(" ");
        assert!(
            joined
                .contains("3,6 GiB empfangen · 591 MiB gesendet, seit dem Start der Schnittstelle"),
            "{joined}"
        );
        let missing = Link {
            data_in: None,
            ..wired()
        };
        let joined = said_at(&[missing], TILE).join(" ");
        assert!(
            joined.contains("– empfangen · 591 MiB gesendet"),
            "{joined}"
        );
        assert!(joined.contains(speech.network_since()), "{joined}");
    }

    /// "A connected wireless interface shows, beside its medium, its
    /// standard, its channel and its signal": "WLAN", "Wi-Fi 6 oder 6E",
    /// "Kanal 116", "Signal −55 dBm" in this order; the standard left out
    /// where Windows withholds it, never invented; the channel left out
    /// where Windows gave none; a missing signal a dash.
    #[test]
    fn a_wireless_connection_shows_its_standard_channel_and_signal_and_leaves_out_what_is_withheld()
    {
        let said = said_at(&[wireless()], TILE);
        let order: Vec<&String> = said
            .iter()
            .filter(|text| {
                [
                    "WLAN",
                    "Wi-Fi 6 oder 6E",
                    "Kanal 116",
                    "Signal −55 dBm",
                    "574 / 480 Mbit/s",
                ]
                .contains(&text.as_str())
            })
            .collect();
        assert_eq!(
            order,
            [
                "WLAN",
                "WLAN",
                "Wi-Fi 6 oder 6E",
                "Kanal 116",
                "Signal −55 dBm",
                "574 / 480 Mbit/s"
            ],
            "{said:?}"
        );
        let withheld = Link {
            air: Some(Air {
                standard: None,
                channel: None,
                signal: None,
            }),
            ..wireless()
        };
        let said = said_at(&[withheld], TILE);
        assert!(
            !said.iter().any(|text| text.starts_with("Wi-Fi")),
            "{said:?}"
        );
        assert!(
            !said.iter().any(|text| text.contains("Standort")),
            "{said:?}"
        );
        assert!(
            !said.iter().any(|text| text.starts_with("Kanal")),
            "{said:?}"
        );
        assert!(has(&said, "Signal –"), "{said:?}");
        // A wired interface has none of the three.
        let said = said_at(&[wired()], TILE);
        assert!(
            !said.iter().any(|text| text.starts_with("Signal")),
            "{said:?}"
        );
    }

    /// "a missing rate still a dash": a connected interface without a
    /// reading now says "–" for it, never "0".
    #[test]
    fn a_missing_rate_is_still_a_dash() {
        let link = Link {
            into: None,
            ..wired()
        };
        let texts = texts_of(&[link], TILE);
        let term = texts
            .iter()
            .find(|(text, _)| text == "Empfangen")
            .map_or_else(|| panic!("{texts:?}"), |(_, rect)| *rect);
        let figure = texts
            .iter()
            .filter(|(_, rect)| {
                (rect.center().y - term.center().y).abs() < 4.0 && rect.min.x > term.max.x
            })
            .min_by(|a, b| a.1.min.x.total_cmp(&b.1.min.x))
            .map(|(text, _)| text.clone());
        assert_eq!(figure.as_deref(), Some("–"));
    }

    /// "Interfaces nothing is plugged into are gathered in one line at the
    /// foot" (decided on 2026-11-22): one connected and one not - the foot
    /// line names it, and it has no line of dashes; several not - in the
    /// service's order, comma-separated; none connected - the line alone,
    /// and the card stays.
    #[test]
    fn the_interfaces_nothing_is_plugged_into_are_named_in_one_line_at_the_foot() {
        let one = [wired(), quiet("network/1", "WLAN")];
        let said = said_at(&one, TILE);
        assert!(has(&said, "Nicht verbunden: WLAN"), "{said:?}");
        // "WLAN" nowhere else, and one pair of rates only.
        assert_eq!(said.iter().filter(|text| text.contains("WLAN")).count(), 1);
        assert_eq!(said.iter().filter(|text| *text == "Empfangen").count(), 1);
        let foot = place(&one, TILE, "Nicht verbunden: WLAN");
        let last = texts_of(&one, TILE)
            .into_iter()
            .map(|(_, rect)| rect.max.y)
            .fold(0.0, f32::max);
        assert!((foot.max.y - last).abs() < 0.5, "the last line: {foot:?}");
        let several = [
            quiet("network/2", "WLAN"),
            wired(),
            quiet("network/3", "Ethernet 3"),
        ];
        assert!(has(
            &said_at(&several, TILE),
            "Nicht verbunden: WLAN, Ethernet 3"
        ));
        let none = [quiet("network/0", "Ethernet"), quiet("network/1", "WLAN")];
        let said = said_at(&none, TILE);
        assert_eq!(said, ["Nicht verbunden: Ethernet, WLAN"]);
        let speech = speech();
        let ctx = crate::charts::testing::context();
        crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            let laid = lay(ui.painter(), TILE - 2.0, &none, &DARK, &*speech);
            assert!(laid.rows.is_empty() && laid.off.len() == 1);
            assert!(laid.height() > BODY_TOP + BODY_BOTTOM);
        });
        // Every one connected: no foot line.
        assert!(
            !said_at(&[wired(), wireless()], TILE)
                .iter()
                .any(|text| text.starts_with("Nicht verbunden"))
        );
    }

    /// The foot line in the faint ink.
    #[test]
    fn the_foot_line_is_in_the_faint_ink() {
        let shapes = painted(&[wired(), quiet("network/1", "WLAN")], TILE).0;
        let faint = shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(text) => {
                text.galley.text() == "Nicht verbunden: WLAN"
                    && text
                        .galley
                        .job
                        .sections
                        .iter()
                        .all(|section| section.format.color == DARK.ink_faint)
            }
            _ => false,
        });
        assert!(faint);
    }
}
