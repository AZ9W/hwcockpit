// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The machine's network interfaces (F-036, ADR-0036), in the
//! form of `docs/04-design/page-layout.md`.
//!
//! **One card per interface**, one under the other whatever the width: a
//! head that says which interface this is - its name, what sort of line it
//! is in the accent, its link speed with both directions behind it, whether
//! it is connected in a dot and a word, and at the far end the index Windows
//! gives it today; under the name what the adapter calls itself. Under the
//! head the two rates somebody comes for, each with what it has carried and
//! since when, "seit dem Start der Schnittstelle" (`parts.rs`;
//! `network_carried`, asked for on 2026-11-22); under those the load as a
//! surface on the left (`load.rs`) and everything the service has about the
//! interface in rows on the right
//! (`rows.rs`), one under the other below 1000 px of the page; across the
//! card behind them the hour (`hour.rs`), and a foot that says how old any
//! of it can be. The reckoning is `reckoning.rs`.
//!
//! **An interface nothing is plugged into is a quiet card and not a hole**
//! (ADR-0035): it keeps its place, reads dashes in its row of readings,
//! and says in one sentence across the card why there are no bars and no
//! hour.
//!
//! **Asked for, not handed.** The names, the adapters, the media and the
//! link speeds are no part of a frame: the interfaces are asked for when the
//! page opens and once a minute while it is drawn, on the clock the
//! overview's card reads as well (`Inventory::interfaces`). Where nobody
//! answers, what the last answer said stays on screen and dims.
//!
//! Everything here is read; nothing on this page writes.
//!
//! An adapter's name too long for its card goes on in further lines under
//! the head's row, broken anywhere (`Head::under` in
//! `pages/overview/head.rs`).
//!
//! **Not built yet:** the cards' names as landmarks for a screen reader (the
//! chart's summary is told, `charts/chart.rs`); and the colours of a window
//! in forced colours.
//!
//! Measured at 1000, 1240 and 1700 by 2000 on
//! 2026-10-31: the cards 12 px apart under the title, a head of 59.14 px
//! with the adapter's row, the readings 88.56 with the line under them, the
//! group of bars 153.61, a row of two directions 72.81, the hour 303.47 with
//! a condensed hour's caption, the foot 37.80 in one line; from 1000 px of
//! the page the bars 340 px beside the rows, a pixel's rule between them.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
mod hour;
mod load;
pub(crate) mod parts;
pub(crate) mod reckoning;
mod rows;

use egui::{Id, Painter, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::NetworkInfo;

use self::parts::{Big, HERO_BOTTOM, HERO_SIDE, HERO_TOP, hero_tracks, note_line, notes};
use self::reckoning::{Radio, Seen, radio_of, seen_of};
use crate::components::panel;
use crate::components::tag::Tag;
use crate::look::{self, Palette, SPACE, size};
use crate::model::Model;
use crate::pages::overview::figures::Lookup;
use crate::pages::overview::head::{self, Head, Inline};
use crate::polled::Turn;
use crate::shell::State;
use crate::shell::route::Page;
use crate::shell::snapped;
use crate::shell::text::{Face, line_height, wrapped};
use crate::words::Words;

/// From this width of the page the bars stand beside the rows,
/// 340 px wide at most.
const SPLIT_FROM: f32 = 1000.0;
const STAGE_WIDE: f32 = 340.0;

/// The state badge's dot and the gap after it (6 px).
const DOT: f32 = 7.0;
const DOT_GAP: f32 = SPACE[2];

/// The figure's margin over it (2 px) and the note's (3 px).
const BIG_ABOVE: f32 = SPACE[0];
const NOTE_ABOVE: f32 = 3.0;

/// The quiet card's sentence: padded 12 px above,
/// 14 px beside and below.
const WHY_TOP: f32 = SPACE[5];
const WHY_SIDE: f32 = SPACE[6];
const WHY_BOTTOM: f32 = SPACE[6];

/// One interface, worked out once a frame.
struct Card<'a> {
    link: &'a NetworkInfo,
    seen: Seen,
    air: Option<Radio>,
}

/// Draws the page in its column, from its top - under the title the frame
/// drew; says how tall it came out. Reads the interfaces, which keeps their
/// clock running while the page is drawn.
pub(crate) fn show(ui: &Ui, column: Rect, model: &Model, state: &mut State) -> f32 {
    let base = state.palette();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let heading = (size::GAUGE * 1.25 * 64.0).floor() / 64.0;
    let top = column.min.y + heading + look::GAP;
    let turn = Turn {
        now: state.now,
        connected: model.connected,
        renewed: model.layout.as_ref().map(|layout| layout.layout),
        hidden: state.hidden,
    };
    let found = state
        .inventory
        .interfaces(turn, &mut state.requests)
        .to_vec();
    if found.is_empty() {
        let said = absence(
            state.inventory.interfaces_answered(),
            model.connected,
            words,
        );
        return heading + look::GAP + panel::sentence(ui, column, top, said, &base);
    }
    // Without a connection what is on screen is what the service said last,
    // and the whole page dims.
    let palette = if model.connected {
        base
    } else {
        Palette {
            ink: base.ink_dim,
            ..base
        }
    };
    let look = Lookup::of(model);
    // A wireless card's signal drawn over the span chosen at the label
    // over the cards (ADR-0293), where a card has one.
    let kept = crate::charts::spans::kept_of(model);
    let span = state
        .spans
        .shown(crate::charts::spans::key::NETWORK_SMALL, kept);
    let hour_of = |id: &str| model.record.readings(id).spanned(span);
    let mut y = top;
    if found
        .iter()
        .any(|link| reckoning::signal_of(link, &look).is_some())
    {
        y += crate::components::span_label::small_row(
            ui,
            Id::NULL.with("network-small"),
            crate::charts::spans::key::NETWORK_SMALL,
            column.min.x,
            column.width(),
            0.0,
            y - look::GAP,
            kept,
            &palette,
            state,
            words,
        ) - look::GAP
            + SPACE[2];
    }
    for (index, link) in found.iter().enumerate() {
        if index > 0 {
            y += look::GAP;
        }
        let card = Card {
            link,
            seen: seen_of(link, &look, &hour_of),
            air: radio_of(
                link,
                &look,
                hour_of,
                words,
                crate::preferences::band_beside(
                    state.wireless_bands.as_deref(),
                    &link.adapter,
                    link.channel,
                )
                .as_deref(),
            ),
        };
        let place = Rect::from_min_size(pos2(column.min.x, y), vec2(column.width(), 0.0));
        y += card_of(
            ui,
            Id::NULL.with(("network", &link.prefix)),
            place,
            model,
            &card,
            &palette,
            words,
            state,
        );
    }
    heading + look::GAP + (y - top)
}

/// Why there is no interface to show, said first: nothing heard yet,
/// nobody to hear, or a service that reports none.
fn absence(answered: bool, connected: bool, words: &dyn Words) -> &'static str {
    if !answered {
        words.loading()
    } else if !connected {
        words.no_layout_offline()
    } else {
        words.network_none()
    }
}

/// One interface's card, its frame included; says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the card's place, what it draws and the frame's state"
)]
fn card_of(
    ui: &Ui,
    id: Id,
    place: Rect,
    model: &Model,
    card: &Card<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let ground = panel::ground(ui);
    let inner = Rect::from_min_size(place.min + vec2(1.0, 1.0), vec2(place.width() - 2.0, 0.0));
    let mut y = inner.min.y;
    y += card_head(ui, id.with("head"), inner, card.link, palette, words, state);
    y += heroes(ui, inner, y, card, palette, words);
    y += columns(ui, id, inner, y, place.width(), card, palette, words, state);
    if card.link.connected {
        y += hour::show(
            ui,
            id.with("hour"),
            model,
            inner.min.x,
            inner.width(),
            y,
            card.link,
            &card.seen,
            palette,
            words,
            state,
        );
    }
    let foot = if card.air.is_some() {
        words.network_foot_wireless()
    } else {
        words.network_foot()
    };
    y += parts::foot(ui, inner.min.x, inner.width(), y, foot, palette);
    let height = y + 1.0 - place.min.y;
    let whole = Rect::from_min_size(place.min, vec2(place.width(), height));
    panel::frame(ui, ground, whole, palette);
    // The card, a region named by the interface's heading, what is drawn in
    // it under it - in sight or scrolled out of it.
    crate::shell::access::Told::new(egui::Role::Region)
        .named(&card.link.name)
        .container()
        .keeps_texts()
        .at(ui, id.with("card"), whole);
    height
}

/// The card's head: the name; what sort of line it is in the
/// accent, the link speed with both directions behind it, and the state in
/// a dot and a word; the index at the far end with why it is no name; the
/// adapter's own name under them. Says how tall it came out, its border
/// included.
fn card_head(
    ui: &Ui,
    id: Id,
    inner: Rect,
    link: &NetworkInfo,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let link_says = words.network_link_of(link.link_in, link.link_out);
    let mut tags: Vec<(Tag, Option<&str>, bool)> = vec![(
        Tag::new(
            &painter,
            words.medium_name(&link.medium),
            palette.accent,
            palette.line,
        ),
        None,
        false,
    )];
    if let Some(tag) = words.network_link_tag(link.link_in, link.link_out) {
        // As wide as its figures tabular, as the window sets them.
        tags.push((
            Tag::plain(&painter, &tag, palette).tabular(&painter),
            link_says.as_deref(),
            false,
        ));
    }
    let (word, shade) = if link.connected {
        (words.network_on(), palette.ink_dim)
    } else {
        (words.network_off(), palette.ink_faint)
    };
    tags.push((
        Tag::new(&painter, word, shade, palette.line).with_lead(DOT + DOT_GAP),
        None,
        true,
    ));
    let aside = words.network_number(link.number);
    let placed = head::show(
        ui,
        id,
        inner,
        &Head {
            name: &link.name,
            // An interface's own card: the side bar's glyph of its page.
            glyph: Some(Page::Network.glyph()),
            aside: Some(&aside),
            why: Some(words.network_number_why()),
            // The state badge's first item, the dot, has no text: its
            // baseline is the dot's foot, centred in the badge, which sets it
            // half a pixel lower than a plain one (measured: 114.17 against
            // 113.64), as the processor's state badge stands.
            badges: tags
                .iter()
                .map(|(tag, _, dot)| {
                    let baseline = if *dot {
                        1.0 + (tag.height() - 2.0) / 2.0 + DOT / 2.0
                    } else {
                        tag.baseline()
                    };
                    Inline::of(tag.width(), tag.height(), baseline)
                })
                .collect(),
            under: Some(link.adapter.as_str()).filter(|adapter| !adapter.is_empty()),
            under_size: Some(size::NOTE),
            // The card's heading.
            heading: Some(2),
            ..Head::default()
        },
        palette,
        state,
    );
    for (index, ((tag, says, dot), at)) in tags.iter().zip(&placed.badges).enumerate() {
        let rect = tag.show(ui, id.with(("tag", index)), *at, *says, palette, state);
        if *dot {
            // In the middle of the badge's height, after its edge and padding.
            let centre = pos2(rect.min.x + 6.0 + DOT / 2.0, rect.center().y);
            let colour = if link.connected {
                palette.good
            } else {
                palette.ink_faint
            };
            painter.circle_filled(centre, DOT / 2.0, colour);
        }
    }
    placed.height
}

/// One of the two rates as the row of readings draws it (`hero`).
struct Hero<'a> {
    name: &'a str,
    slot: usize,
    value: Option<f64>,
    carried: Option<String>,
    /// Whether its swatch is drawn: only where there is a chart for it to
    /// point at.
    mark: bool,
}

fn heroes_of<'a>(card: &Card<'_>, words: &'a dyn Words) -> [Hero<'a>; 2] {
    [
        Hero {
            name: words.network_in(),
            slot: 1,
            value: card.seen.into,
            carried: words.network_carried(card.seen.data_in),
            mark: card.link.connected,
        },
        Hero {
            name: words.network_out(),
            slot: 2,
            value: card.seen.out,
            carried: words.network_carried(card.seen.data_out),
            mark: card.link.connected,
        },
    ]
}

fn big_of(painter: &Painter, hero: &Hero<'_>, palette: &Palette, words: &dyn Words) -> Big {
    Big::new(
        painter,
        &words.reading(hero.value, "throughput"),
        &words.unit("throughput", hero.value),
        hero.value.is_none(),
        palette,
    )
}

/// How tall a rate comes out at `width`, its padding included.
fn hero_height(
    painter: &Painter,
    width: f32,
    hero: &Hero<'_>,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let note = hero.carried.as_deref().map_or(0.0, |carried| {
        #[expect(clippy::cast_precision_loss, reason = "a line or two")]
        let lines = notes(painter, carried, width - 2.0 * HERO_SIDE, palette).len() as f32;
        NOTE_ABOVE + lines * note_line()
    });
    HERO_TOP
        + parts::label_height()
        + BIG_ABOVE
        + big_of(painter, hero, palette, words).height()
        + note
        + HERO_BOTTOM
}

/// The row of readings: the two rates abreast where there is
/// room, one under the other where not. Says how tall it came out, the line
/// under it included.
fn heroes(
    ui: &Ui,
    inner: Rect,
    top: f32,
    card: &Card<'_>,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let painter = ui.painter().clone();
    let heroes = heroes_of(card, words);
    let (abreast, wide) = hero_tracks(inner.width(), heroes.len());
    let rows: Vec<f32> = heroes
        .chunks(abreast)
        .map(|row| {
            row.iter()
                .map(|hero| hero_height(&painter, wide, hero, palette, words))
                .fold(0.0, f32::max)
        })
        .collect();
    let total = parts::heroes_ground(
        ui,
        inner.min.x,
        top,
        inner.width(),
        abreast,
        wide,
        heroes.len(),
        &rows,
        palette,
    );
    for (index, hero) in heroes.iter().enumerate() {
        let (row, column) = (index / abreast, index % abreast);
        #[expect(clippy::cast_precision_loss, reason = "a row or two")]
        let row_top = top + rows[..row].iter().sum::<f32>() + row as f32;
        #[expect(clippy::cast_precision_loss, reason = "a handful of tracks")]
        let x = inner.min.x + column as f32 * (wide + 1.0) + HERO_SIDE;
        let mut y = row_top + HERO_TOP;
        parts::label(
            &painter,
            x,
            y,
            hero.name,
            hero.mark.then_some(hero.slot),
            palette,
        );
        y += parts::label_height() + BIG_ABOVE;
        let big = big_of(&painter, hero, palette, words);
        big.paint(&painter, x, y);
        y += big.height();
        if let Some(carried) = &hero.carried {
            let said = notes(&painter, carried, wide - 2.0 * HERO_SIDE, palette);
            parts::paint_lines(&painter, &said, x, y + NOTE_ABOVE, note_line());
        }
    }
    total
}

/// The two columns: the bars and the rows one under the other,
/// a pixel of `line_soft` between them, or side by side from 1000 px of
/// the page; on a quiet card the sentence that says why in the bars' place,
/// always over the rows. Says how tall they came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the columns' place, what they draw and the frame's state"
)]
fn columns(
    ui: &Ui,
    id: Id,
    inner: Rect,
    top: f32,
    page: f32,
    card: &Card<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let rule = |rect: Rect| painter.rect_filled(snapped(ui, rect), 0.0, palette.line_soft);
    let (left, width) = (inner.min.x, inner.width());
    let link = card.link;
    if !link.connected {
        // One sentence for the whole card, where the bars and the hour would
        // stand (ADR-0035).
        let body = line_height(size::BODY);
        let lines = wrapped(
            &painter,
            words.network_quiet(),
            Face::Body,
            size::BODY,
            palette.ink_dim,
            width - 2.0 * WHY_SIDE,
            0.0,
        );
        let why = WHY_TOP
            + parts::paint_lines(&painter, &lines, left + WHY_SIDE, top + WHY_TOP, body)
            + WHY_BOTTOM;
        rule(Rect::from_min_size(pos2(left, top + why), vec2(width, 1.0)));
        let side = rows::show(
            ui,
            id.with("rows"),
            left,
            top + why + 1.0,
            width,
            link,
            &card.seen,
            card.air.as_ref(),
            palette,
            words,
            state,
        );
        return why + 1.0 + side;
    }
    if page >= SPLIT_FROM {
        let stage_wide = STAGE_WIDE.min(width);
        let bars = load::show(
            ui,
            id.with("load"),
            left,
            top,
            stage_wide,
            &card.seen,
            palette,
            words,
            state,
        );
        let side = rows::show(
            ui,
            id.with("rows"),
            left + stage_wide + 1.0,
            top,
            width - stage_wide - 1.0,
            link,
            &card.seen,
            card.air.as_ref(),
            palette,
            words,
            state,
        );
        let tall = bars.max(side);
        rule(Rect::from_min_size(
            pos2(left + stage_wide, top),
            vec2(1.0, tall),
        ));
        tall
    } else {
        let bars = load::show(
            ui,
            id.with("load"),
            left,
            top,
            width,
            &card.seen,
            palette,
            words,
            state,
        );
        rule(Rect::from_min_size(
            pos2(left, top + bars),
            vec2(width, 1.0),
        ));
        let side = rows::show(
            ui,
            id.with("rows"),
            left,
            top + bars + 1.0,
            width,
            link,
            &card.seen,
            card.air.as_ref(),
            palette,
            words,
            state,
        );
        bars + 1.0 + side
    }
}

#[cfg(test)]
mod tests {
    //! What the page derives and draws: which of the three empty states is said, the unit
    //! the hour's heading names, which card shows a wireless connection's
    //! rows - on interfaces of the protocol's shape and on the made-up
    //! service. The ask on its clock and the last answer kept where nobody
    //! answers are `polled.rs`'s and `inventory.rs`'s, and held there.

    use super::*;
    use crate::charts::axis_unit::axis_unit_of;
    use crate::charts::history::min_span;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    #[test]
    fn which_of_the_three_empty_states_is_said() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        // Nothing heard yet, whatever the connection: the page waits.
        assert_eq!(absence(false, true, words), words.loading());
        assert_eq!(absence(false, false, words), words.loading());
        // Nobody to hear: not that the machine has no network.
        assert_eq!(absence(true, false, words), words.no_layout_offline());
        // The service answered with none.
        assert_eq!(absence(true, true, words), words.network_none());
    }

    /// The hour's axis counts in the binary unit its reach reads in: MiB/s
    /// where the line carried mebibytes, either way; KiB/s for a quiet line,
    /// the unit of the floor under its axis, not the B/s its readings are
    /// written in.
    #[test]
    fn the_hour_s_unit_is_chosen_by_the_larger_direction_and_the_floor() {
        let speech = speech();
        let locale = speech.locale();
        let floor = min_span("throughput");
        assert_eq!(
            axis_unit_of(locale, "throughput", 2_600_000.0_f64.max(floor)).named,
            "MiB/s"
        );
        assert_eq!(
            axis_unit_of(locale, "throughput", 1_900_000.0_f64.max(floor)).named,
            "MiB/s"
        );
        assert_eq!(
            axis_unit_of(locale, "throughput", 300.0_f64.max(floor)).named,
            "KiB/s"
        );
        assert_eq!(
            crate::pages::overview::figures::said(Some(280.0), "throughput", &*speech),
            "280 B/s"
        );
    }

    /// The page against the made-up service: the wired card and the quiet
    /// wireless one, each `--mock-wifi=` word's rows, and the page drawn in
    /// the window at the widths its cards change their form at.
    #[cfg(feature = "mock")]
    mod made_up {
        use serde_json::json;

        use super::*;
        use crate::mock::address::{Address, WifiWord};

        const AT: &str = "2026-10-12T07:06:00Z";

        fn mock(wifi: WifiWord) -> (Model, Vec<NetworkInfo>) {
            let speech = speech();
            let address = Address {
                wifi,
                ..Address::PLAIN
            };
            let model = crate::mock::model_at(AT, 5, 100, address, &*speech)
                .unwrap_or_else(|| panic!("the made-up service answers"));
            let listed =
                crate::mock::answer_at(AT, 5, 100, address, &*speech, "network.list", json!({}))
                    .unwrap_or_else(|_| panic!("network.list"));
            let list: hwcockpit_ipc::NetworkList =
                serde_json::from_value(listed).unwrap_or_else(|error| panic!("{error}"));
            (model, list.interfaces)
        }

        fn card_of<'a>(link: &'a NetworkInfo, model: &Model) -> Card<'a> {
            let speech = speech();
            let look = Lookup::of(model);
            let hour_of = |id: &str| model.record.readings(id);
            Card {
                link,
                seen: seen_of(link, &look, &hour_of),
                air: radio_of(link, &look, hour_of, &*speech, None),
            }
        }

        #[test]
        fn the_made_up_machine_has_a_wired_card_and_a_quiet_wireless_one() {
            let (model, links) = mock(WifiWord::Disconnected);
            assert_eq!(links.len(), 2);
            let wired = card_of(&links[0], &model);
            assert!(wired.seen.recorded && wired.seen.into.is_some());
            assert_eq!(wired.seen.scale_in, Some(1_000_000_000));
            assert!(wired.air.is_none());
            let quiet = card_of(&links[1], &model);
            // No reading, not nought (ADR-0026), and none of the three rows.
            assert_eq!((quiet.seen.into, quiet.seen.data_in), (None, None));
            assert!(quiet.air.is_none());
        }

        #[test]
        fn each_wifi_word_brings_its_rows() {
            let speech = speech();
            let (model, links) = mock(WifiWord::Connected);
            let air = card_of(&links[1], &model)
                .air
                .unwrap_or_else(|| panic!("a connection"));
            assert!(
                air.signal
                    .is_some_and(|signal| (-60.0..=-50.0).contains(&signal))
            );
            assert_eq!(air.channel, "116");
            assert_eq!(air.standard.text, "Wi-Fi 6 oder 6E");
            assert_ne!(air.chart.runs.len(), 0);
            assert_eq!(
                speech
                    .network_link_tag(links[1].link_in, links[1].link_out)
                    .as_deref(),
                Some("574 / 480 Mbit/s")
            );
            let (model, links) = mock(WifiWord::Withheld);
            let air = card_of(&links[1], &model)
                .air
                .unwrap_or_else(|| panic!("a connection"));
            assert!(air.standard.withheld);
            assert_eq!(
                air.standard.text,
                "nicht verfügbar – Standort in Windows aus"
            );
            assert_eq!(air.channel, "116");
        }

        /// The page drawn in the window, in one column and in two, asks for
        /// the interfaces.
        #[test]
        fn the_page_is_drawn_at_its_widths_and_asks_for_the_interfaces() {
            use crate::preferences::Preferences;
            use crate::shell::Window;
            for width in [1240.0, 1700.0] {
                let (model, _) = mock(WifiWord::Connected);
                let mut state = State::from_preferences(&Preferences {
                    last_page: Some("#/hardware/network".to_owned()),
                    ..Preferences::default()
                });
                state.speech = speech();
                let ctx = crate::charts::testing::context();
                for time in [1.0, 1.1] {
                    let input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(width, 900.0),
                        )),
                        time: Some(time),
                        ..egui::RawInput::default()
                    };
                    let mut output = ctx.run_ui(input, |ui| {
                        crate::app::content(ui, &model, &mut state, Window::default());
                    });
                    output.textures_delta.clear();
                }
                let asked = state.take_requests();
                assert!(
                    asked.iter().any(|request| request.method == "network.list"),
                    "at {width}"
                );
            }
        }

        /// The page in the tests' window, the interfaces answered by the
        /// made-up service.
        mod pressed {
            use egui::accesskit::Role;

            use super::*;
            use crate::charts::history::Record;
            use crate::testing::{Opening, Window};

            fn a_network_page(wifi: WifiWord) -> Window {
                let mut window = Opening::default()
                    .address(Address {
                        wifi,
                        ..Address::PLAIN
                    })
                    .page("hardware/network")
                    .size(1240.0, 2000.0)
                    .open();
                let _ = window.answer_from_mock();
                window
            }

            /// Every text painted, one after the other: a sentence wrapped
            /// over lines is its lines with a space between.
            fn joined(window: &Window) -> String {
                window.texts().join(" ")
            }

            /// "hands the chart the unit the heading names": the wired
            /// card's hour peaks at some 11 MiB/s, the heading says MiB/s,
            /// and the ticks of the value axis count in it - none longer
            /// than "10", where in bytes they would be "10.000.000".
            #[test]
            fn hands_the_chart_the_unit_the_heading_names() {
                let window = a_network_page(WifiWord::Disconnected);
                assert!(window.try_find(Role::Label, "MiB/s").is_some());
                let plot = window.find(Role::Slider, speech().chart_read());
                let ticks: Vec<String> = window
                    .painted()
                    .into_iter()
                    .filter(|(text, rect)| {
                        rect.max.x <= plot.rect.min.x + 40.0
                            && rect.center().y > plot.rect.min.y
                            && rect.center().y < plot.rect.max.y
                            && text.chars().all(|c| c.is_ascii_digit() || c == ',')
                    })
                    .map(|(text, _)| text)
                    .collect();
                assert!(ticks.len() >= 2, "{ticks:?}");
                assert!(ticks.iter().all(|tick| tick.len() <= 3), "{ticks:?}");
            }

            /// "names no unit over an hour that holds nothing": the layout
            /// knows the sensors and no frame has filled the record - the
            /// page says there is no record yet, and draws no chart whose
            /// axis would count in anything.
            #[test]
            fn names_no_unit_over_an_hour_that_holds_nothing() {
                let speech = speech();
                let mut window = a_network_page(WifiWord::Disconnected);
                window.model.record = Record::default();
                window.run(2);
                // Both cards' headings over their hour are followed by no
                // unit (the readings beside the figures keep theirs).
                let nodes = window.under(Role::Main, "");
                let heading = speech.network_history().to_uppercase();
                let after: Vec<&str> = nodes
                    .iter()
                    .enumerate()
                    .filter(|(_, node)| node.name == heading)
                    .filter_map(|(at, _)| nodes.get(at + 1).map(|node| node.name.as_str()))
                    .collect();
                assert_ne!(after.len(), 0);
                for said in &after {
                    assert!(!said.ends_with("/s"), "{after:?}");
                }
                assert_eq!(window.find_all(Role::Slider), []);
                assert!(joined(&window).contains(speech.no_history()));
            }

            /// "says since when an amount counts" (asked for on
            /// 2026-11-22): what each rate of the wired card has carried
            /// says "seit dem Start der Schnittstelle" after "übertragen";
            /// and the page is otherwise as it was - the interface nothing
            /// is plugged into keeps its quiet card, its state badge and its
            /// sentence, whatever the overview's card makes of it.
            #[test]
            fn says_since_when_an_amount_counts_and_keeps_the_quiet_card() {
                let speech = speech();
                let window = a_network_page(WifiWord::Disconnected);
                let texts = window.texts();
                let since = format!("übertragen {}", speech.network_since());
                assert_eq!(
                    texts.iter().filter(|text| text.ends_with(&since)).count(),
                    2,
                    "{texts:?}"
                );
                assert!(joined(&window).contains(speech.network_quiet()));
                assert!(window.try_find(Role::Heading, "WLAN").is_some());
                assert!(texts.iter().any(|text| text == speech.network_off()));
                assert!(
                    !texts
                        .iter()
                        .any(|text| text.starts_with(&speech.network_off_named(&[]))),
                    "{texts:?}"
                );
            }

            /// "says the signal, the channel and the standard of a
            /// connection": the three rows after the medium, in this order,
            /// and the wireless card's own foot.
            #[test]
            fn says_the_signal_the_channel_and_the_standard_after_the_medium() {
                let speech = speech();
                let window = a_network_page(WifiWord::Connected);
                let nodes = window.under(Role::Main, "");
                let medium = speech.network_medium().to_uppercase();
                let named: Vec<String> = [
                    speech.network_medium(),
                    speech.network_signal(),
                    speech.network_channel(),
                    speech.network_standard(),
                ]
                .iter()
                .map(|said| said.to_uppercase())
                .collect();
                // The wireless card is the second; its rows' names are read
                // as one list, from the throughput to the last.
                let last = nodes
                    .iter()
                    .rposition(|node| node.name == medium)
                    .unwrap_or_else(|| panic!("the wireless card's medium"));
                let following: Vec<String> = nodes[last..last + 4]
                    .iter()
                    .map(|node| node.name.clone())
                    .collect();
                assert_eq!(following, named);
                assert!(joined(&window).contains(speech.network_foot_wireless()));
                // The wired card keeps the other foot.
                assert!(joined(&window).contains(speech.network_foot()));
            }
        }
    }
}
