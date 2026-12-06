// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A made-up search for the networks in range (ADR-0278), so that the page
//! *Wifi* can be drawn, tested and shot without a wireless card and
//! without transmitting.
//!
//! **What it answers follows `--mock-wifi=`**, the word that already says
//! what the made-up wireless card is doing (`mock/address.rs`):
//!
//! - `connected` - fifteen networks, this machine's own among them on
//!   channel 116 of 5 GHz at -47 dBm;
//! - `disconnected` - the same neighbourhood without an own connection;
//! - `withheld` - the refusal Windows gives where the user has not
//!   consented to precise location, which is the state the page has to
//!   draw a way out of.
//!
//! **The made-up networks are shaped after a scan of 2026-11-22**
//! (`docs/03-hardware/storage-memory-network.md`, "The search for networks
//! in range") in their channels, bands and signals, so that what the page
//! is shot against has a real shape: several BSS on the own channel, some
//! that hide their names, 2.4 GHz crowded on 1 and 11. The names are made
//! up - no name of anybody's network is in this tree.

use hwcockpit_ui_core::wireless::{Band, Network, Search, Source, standard_of_phy};
use std::sync::Arc;

use super::address::WifiWord;

/// One made-up network, as a row of the table below: what it is called,
/// where it stands, how strong it is and how wide its channel is.
struct Row {
    name: &'static str,
    band: Band,
    channel: u32,
    megahertz: u32,
    signal_dbm: i32,
    width_mhz: Option<u32>,
}

/// The made-up neighbourhood, in the order the WLAN service listed the
/// scan it is shaped after. The eleventh is ours where the card is
/// associated.
const ROWS: &[Row] = &[
    row("Nachbarn oben", Band::TwoPointFour, 1, 2412, -71, Some(20)),
    row(
        "Nachbarn oben Gast",
        Band::TwoPointFour,
        1,
        2412,
        -73,
        Some(20),
    ),
    row("Werkstatt", Band::Five, 36, 5180, -73, Some(80)),
    row("Hinterhaus", Band::TwoPointFour, 11, 2462, -75, Some(40)),
    row("Werkstatt Gast", Band::Five, 36, 5180, -73, Some(80)),
    row("", Band::Five, 36, 5180, -73, None),
    row("Hinterhaus 5", Band::TwoPointFour, 11, 2462, -78, Some(20)),
    row("Laden", Band::TwoPointFour, 11, 2462, -75, Some(20)),
    row("", Band::TwoPointFour, 1, 2412, -72, Some(20)),
    row("Heimnetz Gast", Band::Five, 116, 5580, -50, Some(80)),
    row("Heimnetz", Band::Five, 116, 5580, -47, Some(80)),
    row("Heimnetz IoT", Band::Five, 116, 5580, -58, Some(20)),
    row("Drucker direkt", Band::TwoPointFour, 1, 2412, -60, Some(20)),
    row("Nachbarn unten", Band::TwoPointFour, 1, 2412, -57, Some(40)),
    row(
        "Nachbarn unten 5",
        Band::TwoPointFour,
        1,
        2412,
        -57,
        Some(20),
    ),
];

/// Which of them is this machine's own, where the card is associated.
const OURS: usize = 10;

/// A row, so that the table above reads as one.
const fn row(
    name: &'static str,
    band: Band,
    channel: u32,
    megahertz: u32,
    signal_dbm: i32,
    width_mhz: Option<u32>,
) -> Row {
    Row {
        name,
        band,
        channel,
        megahertz,
        signal_dbm,
        width_mhz,
    }
}

/// How busy a channel is and how many stations are on it, as the
/// crowded 2.4 GHz channels of a flat are and the 5 GHz ones are not.
/// Nothing for a network whose beacon carries no BSS Load.
fn load(megahertz: u32, name: &str) -> (Option<u32>, Option<u32>) {
    if name.is_empty() {
        // The two that hide their names hide this as well, so that the
        // page has a dash to draw somewhere.
        return (None, None);
    }
    match megahertz {
        2412 => (Some(16), Some(2)),
        2462 => (Some(23), Some(5)),
        5180 => (Some(4), Some(3)),
        _ => (Some(2), Some(2)),
    }
}

/// The made-up neighbourhood as the page sees it.
fn neighbourhood(ours: bool) -> Vec<Network> {
    ROWS.iter()
        .enumerate()
        .map(|(place, row)| {
            let (busy_percent, clients) = load(row.megahertz, row.name);
            Network {
                name: row.name.to_owned(),
                band: Some(row.band),
                channel: Some(row.channel),
                megahertz: row.megahertz,
                signal_dbm: row.signal_dbm,
                standard: standard_of_phy(10),
                secured: true,
                width_mhz: row.width_mhz,
                connected: ours && place == OURS,
                // Windows' own mapping of the signal onto a share, near
                // enough to what it answers for these strengths.
                quality: u32::try_from(2 * (row.signal_dbm + 100))
                    .unwrap_or(0)
                    .min(100),
                busy_percent,
                clients,
                // Two streams everywhere, as the flat's access points
                // have; the rate is what the standard gives them at
                // this width.
                streams: Some(2),
                top_rate: row.width_mhz.map(|width| {
                    2 * match width {
                        20 => 1434,
                        40 => 2868,
                        80 => 6004,
                        _ => 12010,
                    }
                }),
            }
        })
        .collect()
}

/// What a press on "Jetzt suchen" answers in the made-up machine.
pub(crate) fn searched(wifi: WifiWord) -> Search {
    match wifi {
        WifiWord::Withheld => Search::Withheld,
        WifiWord::Connected => Search::Found(neighbourhood(true)),
        WifiWord::Disconnected => Search::Found(neighbourhood(false)),
    }
}

/// The made-up source, for a window the tests and the pictures open.
pub(crate) fn source(wifi: WifiWord) -> Source {
    Arc::new(move || searched(wifi))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The neighbourhood has the shape the measured one had, which is what
    /// makes a shot of the page worth looking at: three BSS on the own
    /// channel, two that hide their names, and an empty 6 GHz.
    #[test]
    fn the_made_up_neighbourhood_has_the_shape_of_the_measured_one() {
        let search = searched(WifiWord::Connected);
        assert_eq!(
            search.per_band(),
            vec![(Band::TwoPointFour, 9), (Band::Five, 6), (Band::Six, 0)]
        );
        let ours = search.ours().unwrap_or_else(|| panic!("our own"));
        assert_eq!((ours.channel, ours.signal_dbm), (Some(116), -47));
        let on_ours = search
            .in_band(Band::Five)
            .into_iter()
            .filter(|(_, network)| network.channel == Some(116))
            .count();
        assert_eq!(on_ours, 3, "three stand on the own channel");
        let hidden = search
            .in_band(Band::TwoPointFour)
            .into_iter()
            .chain(search.in_band(Band::Five))
            .filter(|(_, network)| network.name.is_empty())
            .count();
        assert_eq!(hidden, 2);
    }

    /// Disconnected, the same neighbourhood stands and none of it is ours.
    #[test]
    fn nothing_is_ours_while_the_card_is_associated_with_nothing() {
        let search = searched(WifiWord::Disconnected);
        assert_eq!(search.ours(), None);
        assert_eq!(search.per_band(), searched(WifiWord::Connected).per_band());
    }

    /// Location off: the refusal, not an empty list - the page has a way
    /// out to draw for this one and none for a failure.
    #[test]
    fn location_off_is_the_refusal_and_not_an_empty_search() {
        assert_eq!(searched(WifiWord::Withheld), Search::Withheld);
    }
}
