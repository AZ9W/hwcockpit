// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the window makes of a search for the networks in range (ADR-0278).
//!
//! The page *Wifi* searches when somebody presses, never on a timer and never
//! when it is opened (ADR-0278 of the decision). What comes back is held here:
//! the state of the search, the networks ordered as the page draws them, and
//! the band of this machine's own connection, which outlives the page
//! (ADR-0280).
//!
//! **Nothing of the neighbourhood is stored.** The networks live in
//! [`Search`] while the page is open and are dropped with it. What outlives
//! it is [`Remembered`], one pair of channel and band for this machine's
//! own connection - no name, no address, no count of anybody (ADR-0133).
//!
//! The search itself is `hwcockpit_platform::wireless`; this module names
//! none of it but the two facts it carries, the band and the frequency, so
//! that it can be tested without a radio.

use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A band, as the window speaks of it. The same three
/// `hwcockpit_platform::wireless::Band` names, by their protocol codes, so
/// that this module tests without Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Band {
    TwoPointFour,
    Five,
    Six,
}

impl Band {
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::TwoPointFour => "2.4",
            Self::Five => "5",
            Self::Six => "6",
        }
    }

    #[must_use]
    pub fn of_code(code: &str) -> Option<Self> {
        match code {
            "2.4" => Some(Self::TwoPointFour),
            "5" => Some(Self::Five),
            "6" => Some(Self::Six),
            _ => None,
        }
    }

    /// Every band, in the order the tabs stand in.
    #[must_use]
    pub fn all() -> [Self; 3] {
        [Self::TwoPointFour, Self::Five, Self::Six]
    }

    /// What the picture's frequency axis spans for this band, in
    /// megahertz: the whole band, so that two searches of the same band
    /// draw on the same scale and the eye can compare them.
    #[must_use]
    pub fn range(self) -> (u32, u32) {
        match self {
            Self::TwoPointFour => (2400, 2500),
            Self::Five => (5150, 5895),
            Self::Six => (5925, 7125),
        }
    }
}

/// One network a search found, as the page draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Network {
    /// Its name, or empty where it hides one. The page says "(verborgen)"
    /// for the empty one rather than leaving the row out (decided
    /// 2026-11-22, the edge cases).
    pub name: String,
    /// The band, where the frequency lies in one this build knows.
    pub band: Option<Band>,
    /// The channel's number, where the frequency sits on a step of it.
    pub channel: Option<u32>,
    /// The centre frequency in megahertz, which the two above come from.
    pub megahertz: u32,
    /// The signal's strength in dBm - always negative in practice, and
    /// the higher the better.
    pub signal_dbm: i32,
    /// The protocol's code for the generation, as the connection's own
    /// reading carries it: `wifi7`, `wifi6`, `wifi5`, `wifi4`, `older`,
    /// `other`.
    pub standard: &'static str,
    /// Whether the network is encrypted at all.
    pub secured: bool,
    /// How wide its channel is in megahertz, where the beacon said.
    /// Nothing where it did not - its elements named none at all - and
    /// the picture draws such a one as a mark at its frequency rather
    /// than as a width it would have had to guess.
    pub width_mhz: Option<u32>,
    /// Whether this is the BSS this machine is connected to.
    pub connected: bool,
    /// What Windows makes of the signal, 0 to 100.
    pub quality: u32,
    /// How busy the channel is in per cent, where the beacon said
    /// (BSS Load) - the one number that tells a channel that is full
    /// from one that is working.
    pub busy_percent: Option<u32>,
    /// How many stations are on this access point, where it said.
    pub clients: Option<u32>,
    /// How many spatial streams it says it can send.
    pub streams: Option<u32>,
    /// The highest rate those streams reach at this width, in tenths
    /// of a megabit a second - reckoned from the standard's tables and
    /// not read, so it is what such an access point can do at its
    /// best, not what this machine would get.
    pub top_rate: Option<u32>,
}

/// The strongest signal the picture's scale is ruled to, in dBm. A
/// network stronger than this is drawn at the top rather than above it;
/// -30 dBm is a radio in the same room.
pub const STRONGEST_DBM: i32 = -30;

/// The weakest, which is the picture's floor: below this nothing is
/// usable, and a network there is drawn as a sliver.
pub const WEAKEST_DBM: i32 = -95;

/// Where a network stands on the frequency axis: the two megahertz its
/// shape spans, from its centre and its width.
///
/// **Nothing where the beacon did not say how wide it is** - the picture
/// then draws a mark at its centre, which is what is known, instead of a
/// width that was guessed (ADR-0157's rule for the band, kept here).
#[must_use]
pub fn spans(network: &Network) -> Option<(u32, u32)> {
    let width = network.width_mhz?;
    let half = width / 2;
    Some((
        network.megahertz.saturating_sub(half),
        network.megahertz.saturating_add(half),
    ))
}

/// The generation a PHY type stands for, by the protocol's codes.
///
/// **There are two of these tables,** and nothing holds them together.
/// The service's is `hwcockpit_hw::network::wireless::Standard`, which
/// reads the connection the window never touches; the window may not
/// depend on the hardware layer (ADR-0279), so it names the generations
/// itself. Both write the codes the protocol fixes, and each is held to
/// those codes by a test of its own - but no crate sees both, so no test
/// compares them, and a generation added to one would have to be added to
/// the other by hand.
#[must_use]
pub fn standard_of_phy(phy: i32) -> &'static str {
    match phy {
        11 => "wifi7",
        10 => "wifi6",
        8 => "wifi5",
        7 => "wifi4",
        // DSSS, OFDM, HR/DSSS, ERP: 802.11 itself, a, b and g.
        2 | 4..=6 => "older",
        _ => "other",
    }
}

/// Where a search stands. The page opens on [`Search::Never`] and goes
/// back to it when it is left: the list is the page's and nothing else's.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Search {
    /// Nobody has pressed yet. The page says so and offers the button -
    /// this is the ordinary state of a page just opened, not a fault.
    #[default]
    Never,
    /// Started, and waiting for the driver.
    Running,
    /// Windows refused because the user has not consented to precise
    /// location. The page names the setting and the way to it.
    Withheld,
    /// Windows refused for another reason, or the call failed. No setting
    /// is offered for this one - there is none behind it.
    Failed,
    /// What the last search found, in the order the page draws it.
    Found(Vec<Network>),
}

impl Search {
    /// The networks of one band, strongest first - the order of the table
    /// and of the labels in the picture.
    ///
    /// Each comes with **where it stands in the search's own list**, which
    /// is what the page holds a picked network by: it survives sorting the
    /// table by another column, it is the same number in the picture and
    /// in the list, and it dies with the search, as a pick should. The
    /// alternative would have been the network's name and frequency, and
    /// two access points of one mesh share both.
    #[must_use]
    pub fn in_band(&self, band: Band) -> Vec<(usize, &Network)> {
        let Self::Found(networks) = self else {
            return Vec::new();
        };
        let mut chosen: Vec<(usize, &Network)> = networks
            .iter()
            .enumerate()
            .filter(|(_, network)| network.band == Some(band))
            .collect();
        chosen.sort_by(|(_, left), (_, right)| {
            right
                .signal_dbm
                .cmp(&left.signal_dbm)
                .then_with(|| left.name.cmp(&right.name))
        });
        chosen
    }

    /// Which key each network takes, by where it stands in the search's
    /// own list: `keys()[index]` is a slot in the window's key palette.
    ///
    /// **Counted per band, strongest first** (ADR-0282). The networks
    /// that share a channel are what the key is for, and they are always
    /// among the strongest few of their band, so counting this way keeps
    /// a stack of six in six different hues while there are six. Counting
    /// by the place in the search's own list - the order the radio
    /// happened to answer in - would let two on one channel fall on one
    /// hue for no reason.
    ///
    /// Networks whose frequency lies in no band this build knows take the
    /// first slot; they are not drawn in any picture.
    #[must_use]
    pub fn keys(&self, how_many: usize) -> Vec<usize> {
        let Self::Found(networks) = self else {
            return Vec::new();
        };
        let mut keys = vec![0; networks.len()];
        if how_many == 0 {
            return keys;
        }
        for band in Band::all() {
            for (rank, (index, _)) in self.in_band(band).into_iter().enumerate() {
                if let Some(slot) = keys.get_mut(index) {
                    *slot = rank % how_many;
                }
            }
        }
        keys
    }

    /// The network at a place in the search's own list, where it is still
    /// there - how a pick taken from [`Search::in_band`] is read back.
    #[must_use]
    pub fn at(&self, index: usize) -> Option<&Network> {
        let Self::Found(networks) = self else {
            return None;
        };
        networks.get(index)
    }

    /// How many networks stand in each band, for the tabs. A band with
    /// none is still named: that it is empty is the interesting thing
    /// about it.
    #[must_use]
    pub fn per_band(&self) -> Vec<(Band, usize)> {
        Band::all()
            .into_iter()
            .map(|band| (band, self.in_band(band).len()))
            .collect()
    }

    /// The band the page opens on: **the one this machine's own
    /// connection is in**, which is what somebody came to look at, and
    /// the busiest where the search found no own connection.
    ///
    /// It was the busiest alone until 2026-11-22, when the made-up search
    /// showed what that does in a crowded band: most networks crowd 2.4
    /// GHz, the own connection stands on 5, and the page opened on a band
    /// the own network was not in.
    #[must_use]
    pub fn opens_on(&self) -> Band {
        self.ours()
            .and_then(|ours| ours.band)
            .unwrap_or_else(|| self.busiest())
    }

    /// The band with the most networks. Where nothing was found, or where
    /// two bands hold the same number, the lower band wins.
    #[must_use]
    pub fn busiest(&self) -> Band {
        self.per_band()
            .into_iter()
            .max_by_key(|&(band, count)| (count, std::cmp::Reverse(band)))
            .map_or(Band::TwoPointFour, |(band, _)| band)
    }

    /// This machine's own connection among what was found, where the
    /// search saw it.
    #[must_use]
    pub fn ours(&self) -> Option<&Network> {
        let Self::Found(networks) = self else {
            return None;
        };
        networks.iter().find(|network| network.connected)
    }
}

/// How long a search may take before it is given up on: the four seconds a
/// driver has to finish by Microsoft's logo requirements, and a second for
/// the reading after it.
pub const SEARCH_PATIENCE: Duration = Duration::from_secs(5);

/// The one thing out of a search that outlives the page (ADR-0280): the
/// channel this machine's own connection was seen on, and the band it was
/// seen in.
///
/// It is stored per card, against the card's description as the service
/// reports it (ADR-0295), and read back on the next start of the window.
/// It names no network and no place - it is a fact about this machine's own
/// radio, of the same kind as the channel the card already shows every cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Remembered {
    /// The channel's number the search saw the connection on.
    pub channel: u32,
    /// The band it was seen in.
    pub band: Band,
}

impl Remembered {
    /// What a search found about this machine's own connection, where it
    /// found it at all and the frequency named both.
    #[must_use]
    pub fn of(search: &Search) -> Option<Self> {
        let ours = search.ours()?;
        Some(Self {
            channel: ours.channel?,
            band: ours.band?,
        })
    }

    /// The band to put beside the channel the service reports now, or
    /// nothing.
    ///
    /// **The rule of ADR-0280:** while Windows reports the channel the
    /// search saw the connection on, the band holds. As soon as it reports
    /// another, the band falls away until the next search - the row says
    /// "Kanal 6" and not a band that was true somewhere else. Nothing is
    /// guessed, and nothing expires by a clock.
    #[must_use]
    pub fn band_for(self, channel_now: Option<u32>) -> Option<Band> {
        (channel_now? == self.channel).then_some(self.band)
    }
}

/// A search of its own thread, so that the window goes on drawing while
/// the driver takes its four seconds.
///
/// One at a time: a press while one runs is ignored rather than queued -
/// the second search would flush the first's list anyway, and two of them
/// transmit twice.
#[derive(Debug, Clone, Default)]
pub struct Searcher {
    standing: Arc<Mutex<Search>>,
}

impl Searcher {
    /// Where the search stands, for the page to draw.
    ///
    /// A lock another thread died holding would leave the page with
    /// nothing to draw; the state it last held is taken in that case,
    /// because a page that says "never searched" is better than one that
    /// panics (AGENTS.md, rule 5).
    #[must_use]
    pub fn standing(&self) -> Search {
        self.standing
            .lock()
            .map_or_else(|held| held.into_inner().clone(), |state| state.clone())
    }

    /// Holds a state without a thread having run: how a picture and a
    /// test put the page in front of a search that is already done
    /// (`pictures.rs`). A window in front of a machine never calls it.
    pub fn hold(&self, search: Search) {
        self.put(search);
    }

    /// Forgets what was found - called when the page is left. The
    /// neighbourhood is the page's and nothing else's (ADR-0280).
    pub fn forget(&self) {
        self.put(Search::Never);
    }

    /// Puts a state, through a lock a dead thread cannot keep shut.
    fn put(&self, state: Search) {
        match self.standing.lock() {
            Ok(mut standing) => *standing = state,
            Err(held) => *held.into_inner() = state,
        }
    }

    /// Whether a search is running, so that the page can grey its button
    /// and ignore a second press.
    #[must_use]
    pub fn running(&self) -> bool {
        matches!(self.standing(), Search::Running)
    }

    /// Starts a search, unless one is running. **This transmits**: the
    /// driver may send probe requests, and the connection it measures is
    /// slower while it runs (ADR-0278). It happens on a press and never
    /// otherwise.
    ///
    /// Where the answer comes from is the caller's: [`from_the_radio`]
    /// for a window in front of a machine, a made-up one for the tests
    /// and the pictures. The window is woken when there is something new
    /// to draw: once at the start and once at the end.
    pub fn start(&self, source: &Source, wake: &crate::wake::Wake) {
        if self.running() {
            return;
        }
        self.put(Search::Running);
        wake();
        let standing = Self {
            standing: Arc::clone(&self.standing),
        };
        let source = Arc::clone(source);
        let woken = Arc::clone(wake);
        std::thread::spawn(move || {
            standing.put(source());
            woken();
        });
    }
}

/// Where a search's answer comes from. The radio for a window in front of
/// a machine ([`from_the_radio`]), something made up in the tests - which
/// is how the page is drawn without a card and without transmitting.
pub type Source = Arc<dyn Fn() -> Search + Send + Sync>;

/// The radio itself: the source a window uses, searching with the card
/// of that description - the page's tab, where a machine has two
/// (decided 2026-11-22). Nothing, or a description no card answers to,
/// searches with the first card Windows lists.
#[must_use]
pub fn from_the_radio(card: Option<String>) -> Source {
    Arc::new(move || searched(card.as_deref()))
}

/// One search, from opening the service to the list - the whole of what
/// the thread does, kept out of it so that it reads as what it is.
///
/// Searches with the card of that description, or with the first one
/// Windows lists where none is asked for or none answers to the name.
#[cfg(windows)]
fn searched(card: Option<&str>) -> Search {
    use hwcockpit_platform::wireless::{ACCESS_DENIED, SEARCH_SECONDS, Wlan, channel_of};

    let Some(wlan) = Wlan::open() else {
        return Search::Failed;
    };
    let interfaces = wlan.interfaces();
    let Some(first) = card
        .and_then(|card| {
            interfaces
                .iter()
                .find(|found| found.description == card)
                .cloned()
        })
        .or_else(|| interfaces.into_iter().next())
    else {
        return Search::Failed;
    };
    let refused = |code| {
        if code == ACCESS_DENIED {
            Search::Withheld
        } else {
            Search::Failed
        }
    };
    if let Err(code) = wlan.search(&first.guid) {
        return refused(code);
    }
    std::thread::sleep(Duration::from_secs(SEARCH_SECONDS));
    match wlan.seen(&first.guid) {
        Err(code) => refused(code),
        Ok(seen) => Search::Found(
            seen.into_iter()
                .map(|one| {
                    let where_it_stands = channel_of(one.megahertz);
                    Network {
                        name: one.name,
                        band: where_it_stands.and_then(|(band, _)| Band::of_code(band.code())),
                        channel: where_it_stands.map(|(_, channel)| channel),
                        megahertz: one.megahertz,
                        signal_dbm: one.signal_dbm,
                        standard: standard_of_phy(one.phy),
                        secured: one.secured,
                        width_mhz: one.width_mhz,
                        connected: one.connected,
                        quality: one.quality,
                        busy_percent: one.busy_percent,
                        clients: one.clients,
                        streams: one.streams,
                        top_rate: one.top_rate,
                    }
                })
                .collect(),
        ),
    }
}

/// Where there is no Windows there is no WLAN service to ask (ADR-0002).
#[cfg(not(windows))]
fn searched(_card: Option<&str>) -> Search {
    Search::Failed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(name: &str, band: Band, channel: u32, signal_dbm: i32) -> Network {
        Network {
            name: name.to_owned(),
            band: Some(band),
            channel: Some(channel),
            megahertz: 0,
            signal_dbm,
            standard: "wifi6",
            secured: true,
            width_mhz: Some(80),
            connected: false,
            quality: 80,
            busy_percent: Some(15),
            clients: Some(3),
            streams: Some(2),
            top_rate: Some(12008),
        }
    }

    fn found() -> Search {
        Search::Found(vec![
            network("Weit weg", Band::TwoPointFour, 11, -81),
            network("Nebenan", Band::Five, 36, -71),
            network("Hier", Band::Five, 116, -53),
            network("Nebenan auch", Band::Five, 36, -76),
            network("Unten", Band::TwoPointFour, 1, -67),
        ])
    }

    /// The codes are the protocol's, and the service's own table writes
    /// the same ones (`hwcockpit_hw::network::wireless::Standard::code`).
    #[test]
    fn a_phy_type_names_its_generation_by_the_protocols_code() {
        assert_eq!(standard_of_phy(11), "wifi7");
        assert_eq!(standard_of_phy(10), "wifi6");
        assert_eq!(standard_of_phy(8), "wifi5");
        assert_eq!(standard_of_phy(7), "wifi4");
        for older in [2, 4, 5, 6] {
            assert_eq!(standard_of_phy(older), "older", "{older}");
        }
        for other in [0, 9, i32::MIN] {
            assert_eq!(standard_of_phy(other), "other", "{other}");
        }
    }

    #[test]
    fn a_band_holds_its_own_networks_strongest_first() {
        let search = found();
        let names: Vec<&str> = search
            .in_band(Band::Five)
            .into_iter()
            .map(|(_, network)| network.name.as_str())
            .collect();
        assert_eq!(names, ["Hier", "Nebenan", "Nebenan auch"]);
    }

    /// Two networks of the same strength keep a settled order rather than
    /// swapping from one search to the next.
    #[test]
    fn two_of_the_same_strength_stand_by_their_names() {
        let search = Search::Found(vec![
            network("Zweite", Band::Five, 36, -70),
            network("Erste", Band::Five, 40, -70),
        ]);
        let names: Vec<&str> = search
            .in_band(Band::Five)
            .into_iter()
            .map(|(_, network)| network.name.as_str())
            .collect();
        assert_eq!(names, ["Erste", "Zweite"]);
    }

    #[test]
    fn every_band_is_counted_and_an_empty_one_is_still_named() {
        assert_eq!(
            found().per_band(),
            vec![(Band::TwoPointFour, 2), (Band::Five, 3), (Band::Six, 0)]
        );
    }

    /// The page opens on the band our own connection is in, whatever
    /// stands in the others - that is what somebody came to look at.
    #[test]
    fn the_page_opens_on_the_band_our_own_connection_is_in() {
        let mut ours = network("Hier", Band::Five, 116, -53);
        ours.connected = true;
        let search = Search::Found(vec![
            network("Voll", Band::TwoPointFour, 1, -60),
            network("Voll auch", Band::TwoPointFour, 6, -62),
            ours,
        ]);
        assert_eq!(search.busiest(), Band::TwoPointFour, "the busiest is 2.4");
        assert_eq!(search.opens_on(), Band::Five, "ours is on 5");
    }

    /// Without an own connection it is the busiest, and without anything
    /// the lowest band, so the page opens somewhere.
    #[test]
    fn the_page_opens_on_the_band_with_the_most_in_it() {
        assert_eq!(found().busiest(), Band::Five);
        assert_eq!(found().opens_on(), Band::Five, "none of them is ours");
        // Nothing found: the lowest band, so the page opens somewhere.
        assert_eq!(Search::Never.busiest(), Band::TwoPointFour);
        assert_eq!(
            Search::Found(Vec::new()).busiest(),
            Band::TwoPointFour,
            "an empty search is not a band of its own"
        );
    }

    /// Where two bands hold the same number the lower one wins, so the
    /// page does not jump between them as a neighbour comes and goes.
    #[test]
    fn a_tie_between_bands_goes_to_the_lower_one() {
        let search = Search::Found(vec![
            network("Oben", Band::Five, 36, -70),
            network("Unten", Band::TwoPointFour, 1, -70),
        ]);
        assert_eq!(search.busiest(), Band::TwoPointFour);
    }

    #[test]
    fn a_search_that_found_nothing_has_no_networks_and_no_own_one() {
        for search in [
            Search::Never,
            Search::Running,
            Search::Withheld,
            Search::Failed,
        ] {
            assert!(search.in_band(Band::Five).is_empty(), "{search:?}");
            assert_eq!(search.ours(), None, "{search:?}");
            assert_eq!(Remembered::of(&search), None, "{search:?}");
        }
    }

    #[test]
    fn what_is_remembered_is_the_own_connections_channel_and_band() {
        let mut ours = network("Hier", Band::Five, 116, -53);
        ours.connected = true;
        let search = Search::Found(vec![network("Nebenan", Band::Five, 36, -71), ours]);
        assert_eq!(
            Remembered::of(&search),
            Some(Remembered {
                channel: 116,
                band: Band::Five
            })
        );
    }

    /// The rule of ADR-0280: the band holds while the channel holds, and
    /// falls away the moment Windows reports another - not after a time.
    #[test]
    fn the_band_holds_while_the_channel_holds() {
        let remembered = Remembered {
            channel: 116,
            band: Band::Five,
        };
        assert_eq!(remembered.band_for(Some(116)), Some(Band::Five));
        assert_eq!(
            remembered.band_for(Some(6)),
            None,
            "another channel: the band is not carried over"
        );
        assert_eq!(
            remembered.band_for(None),
            None,
            "no channel reported: nothing to hold the band against"
        );
    }

    #[test]
    fn a_band_survives_being_stored_and_read_back() {
        for band in Band::all() {
            assert_eq!(Band::of_code(band.code()), Some(band), "{band:?}");
        }
        assert_eq!(Band::of_code("2,4"), None);
    }

    /// A searcher that has never been started says so, and forgetting
    /// takes it back there - which is what leaving the page does.
    #[test]
    fn a_searcher_begins_and_ends_at_never() {
        let searcher = Searcher::default();
        assert_eq!(searcher.standing(), Search::Never);
        assert!(!searcher.running());
        searcher.put(found());
        assert!(matches!(searcher.standing(), Search::Found(_)));
        searcher.forget();
        assert_eq!(searcher.standing(), Search::Never);
    }

    /// A press while one runs is ignored: the window is not woken a second
    /// time, and the state stays as it was.
    #[test]
    fn a_second_press_while_one_runs_does_nothing() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let searcher = Searcher::default();
        searcher.put(Search::Running);
        let woken = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&woken);
        let wake: crate::wake::Wake = Arc::new(move || {
            counted.fetch_add(1, Ordering::Relaxed);
        });
        searcher.start(&from_the_radio(None), &wake);
        assert_eq!(woken.load(Ordering::Relaxed), 0, "nothing was started");
        assert_eq!(searcher.standing(), Search::Running);
    }

    /// The state outlives a thread that died holding the lock, so that the
    /// page draws something rather than panicking (AGENTS.md, rule 5).
    #[test]
    fn a_poisoned_lock_still_answers() {
        let searcher = Searcher::default();
        searcher.put(found());
        let other = searcher.clone();
        let _ = std::thread::spawn(move || {
            let _held = other.standing.lock();
            panic!("a thread dies holding the lock");
        })
        .join();
        assert!(matches!(searcher.standing(), Search::Found(_)));
        searcher.forget();
        assert_eq!(searcher.standing(), Search::Never);
    }
}
