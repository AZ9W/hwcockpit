// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The network interfaces as a backend (F-036, ADR-0035).
//!
//! Six sensors per interface and no controls: there is nothing to set on a
//! network card, and this service would not set it if there were.
//!
//! # A throughput is a difference
//!
//! Windows counts bytes, not rates. What a person calls throughput is the
//! difference between two readings divided by the time between them, which
//! is worked out here, once per cycle - the same shape the graphics load
//! has (ADR-0024). The first cycle after an interface appears has nothing
//! to subtract from and therefore reports no throughput, not a nought.
//!
//! # What the counters do behind the service's back
//!
//! They start at nought again when the adapter is switched off and on, and
//! a machine that has slept comes back with counters that may be lower than
//! the ones it went to sleep with. A subtraction that goes backwards would
//! be a rate of thousands of gigabytes a second, so it is not made: the
//! baseline is taken afresh and that one cycle reports nothing (ADR-0026).
//! The same for a gap longer than [`LONGEST`], which is a machine that was
//! away rather than a second that was busy.
//!
//! # The load and its footnote
//!
//! The load is the throughput as a share of the link speed, each direction
//! against its own - what is received against `ReceiveLinkSpeed`, what is
//! sent against `TransmitLinkSpeed`. On Ethernet that is a fixed number.
//! **On Wi-Fi it moves with the radio**, so the percentage is measured
//! against the speed of this moment and not against anything lasting; an
//! interface that reports no speed gets no percentage at all, not a nought
//! (ADR-0035).
//!
//! # The radio of a wireless interface
//!
//! A wireless interface has a seventh sensor, the strength of its signal in
//! dBm, and its description carries the channel's number and the standard of
//! its connection (ADR-0157; `hwcockpit_hw::network::wireless`). Signal and
//! channel are asked every cycle - Windows answers them whatever the location
//! setting. The standard is behind the location consent, and is asked when
//! the interface connects and then every [`STANDARD_EVERY`]; where Windows
//! withholds it the description says so, so that the window can name the
//! setting. With no `wlanapi.dll` there are no radio readings and nothing
//! else changes.
//!
//! # What the protocol gets
//!
//! Beside the sensors every interface keeps what it says about itself -
//! name, adapter, medium, whether it is connected and how fast the link is.
//! That is not a sensor, so it is published here for `network.list` to hand
//! out rather than sent in every frame.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use hwcockpit_config::Anchor;
use hwcockpit_engine::backend::{
    BackendError, Inventory, Readings, SensorDescriptor, SensorSource,
};
use hwcockpit_engine::model::{SensorId, SensorKind, SensorValue};
#[cfg(test)]
use hwcockpit_hw::network::wireless::Standard;
use hwcockpit_hw::network::wireless::{Asked, Radio, Wireless};
use hwcockpit_hw::network::{self, Interface, Medium};
use hwcockpit_ipc::NetworkInfo;
use tracing::{debug, warn};

use crate::slots::{Anchors, Slots};

/// Where this backend's identifiers begin.
const PREFIX: &str = "network";

/// What this backend offers per interface, in frame order: the identifier's
/// last part, the kind, and what it is called. The last, the signal, only for
/// a wireless interface (ADR-0157).
const SENSORS: [(&str, SensorKind, &str); 7] = [
    ("throughput/in", SensorKind::Throughput, "Throughput In"),
    ("throughput/out", SensorKind::Throughput, "Throughput Out"),
    ("data/in", SensorKind::Data, "Data In"),
    ("data/out", SensorKind::Data, "Data Out"),
    ("load/in", SensorKind::Load, "Load In"),
    ("load/out", SensorKind::Load, "Load Out"),
    ("signal", SensorKind::Signal, "Signal"),
];

/// Which of [`SENSORS`] is which.
const THROUGHPUT_IN: usize = 0;
const THROUGHPUT_OUT: usize = 1;
const DATA_IN: usize = 2;
const DATA_OUT: usize = 3;
const LOAD_IN: usize = 4;
const LOAD_OUT: usize = 5;
const SIGNAL: usize = 6;

/// How often the standard of a connection is asked again while it stays
/// connected (ADR-0157).
///
/// It is behind the location consent, and Microsoft asks for such calls to
/// be few. A connection's standard changes only with a roam to another
/// access point, so a few minutes late is no loss; a new connection is asked
/// at once.
const STANDARD_EVERY: Duration = Duration::from_secs(300);

/// Bits in a byte: the counters are bytes, the link speed is bits.
const BITS: f64 = 8.0;

/// The shortest span two readings may be apart and still say something.
///
/// Two readings in the same moment divide by nearly nothing, and the answer
/// would be a number in the terabytes. At one cycle a second this never
/// happens; it is here because dividing by a span nobody checked is how
/// such numbers reach a screen.
const SHORTEST: Duration = Duration::from_millis(50);

/// And the longest.
///
/// Beyond this the machine was away - asleep, or a loop that stalled - and
/// an average over that span is not a throughput anybody asked about.
const LONGEST: Duration = Duration::from_secs(60);

/// What the interfaces last said about themselves, for the protocol to read.
///
/// Written by the control loop, read by whichever connection asks. Cloning
/// it is cheap: it is a handle to the one list.
#[derive(Debug, Clone, Default)]
pub(crate) struct Networks(Arc<Mutex<Vec<NetworkInfo>>>);

impl Networks {
    /// The interfaces, as the protocol describes them.
    pub(crate) fn list(&self) -> Vec<NetworkInfo> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Publishes what a reading found.
    fn publish(&self, interfaces: Vec<NetworkInfo>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = interfaces;
    }
}

/// What the service keeps about its interfaces, in one value.
#[derive(Debug, Clone, Default)]
pub(crate) struct Kept {
    /// What they last said about themselves, for `network.list`.
    pub(crate) interfaces: Networks,
    /// The places they hold, for the configuration to keep (ADR-0035).
    pub(crate) anchors: Anchors,
    /// The places a previous run wrote down, as the configuration has them.
    pub(crate) stored: Vec<Anchor>,
}

impl Kept {
    /// What a previous run wrote down about the interfaces, with the handle
    /// this one publishes its places through.
    pub(crate) fn following(kept: &crate::places::KeptPlaces, anchors: Anchors) -> Self {
        Self {
            stored: kept.places().networks,
            anchors,
            ..Self::default()
        }
    }
}

/// The network interfaces of this machine.
pub(crate) struct NetworkBackend {
    /// One per interface, in the order Windows lists them.
    interfaces: Vec<Tracked>,
    /// Which interface holds which place in the identifiers, by the digest
    /// of its GUID (ADR-0035; `crate::slots`).
    slots: Slots,
    /// Where the descriptions go for the protocol.
    published: Networks,
    /// Where the places go, for the configuration to keep.
    anchors: Anchors,
    /// The WLAN service, where `wlanapi.dll` is there to ask it (ADR-0157).
    wireless: Option<Wireless>,
}

/// One interface, and what is known about it.
struct Tracked {
    /// What it is recognised by over a restart, where it has anything.
    mark: Option<String>,
    /// The number Windows gave it at the last look.
    number: u32,
    /// The place it holds in the identifiers ([`crate::slots::Slots`]).
    slot: u32,
    /// The sensors offered for it: which of [`SENSORS`], and its identifier.
    offered: Vec<(usize, SensorId)>,
    /// The last value of each of [`SENSORS`].
    values: [Option<f64>; SENSORS.len()],
    /// The counters of the cycle before, and when they were read.
    counted: Option<Counted>,
    /// What the protocol says about this interface.
    info: NetworkInfo,
    /// Whether it is a wireless interface, which has a radio to read.
    wireless: bool,
    /// The channel's number at the last reading (ADR-0157).
    channel: Option<u32>,
    /// What came of the last question for the standard, and when it was
    /// asked; nothing while the interface is not connected.
    standard: Option<(Asked, Instant)>,
}

/// What the counters stood at, and when.
#[derive(Debug, Clone, Copy)]
struct Counted {
    /// When they were read.
    at: Instant,
    /// Bytes received by then.
    in_bytes: u64,
    /// And sent.
    out_bytes: u64,
}

impl NetworkBackend {
    /// The backend, or nothing where the machine has no interface to watch.
    ///
    /// A machine without a network card is unusual but not impossible - a
    /// virtual machine with its adapter removed, a board whose Ethernet is
    /// switched off in the firmware. Saying so is better than adding an
    /// empty backend.
    pub(crate) fn open(kept: Kept) -> Option<Self> {
        let mut backend = Self {
            interfaces: Vec::new(),
            slots: Slots::seeded(&kept.stored),
            published: kept.interfaces,
            anchors: kept.anchors,
            wireless: Wireless::open(),
        };
        backend.look();
        (!backend.interfaces.is_empty()).then_some(backend)
    }

    /// Looks at the machine again: which interfaces there are, and what
    /// each of them says about itself.
    ///
    /// What a tracked interface had counted is kept where it is still the
    /// same interface: an enumeration is not a reason to throw away the
    /// baseline and report nothing for a cycle.
    fn look(&mut self) {
        let mut taken = Vec::new();
        self.interfaces = network::list()
            .into_iter()
            .enumerate()
            .map(|(place, interface)| {
                // Its position in the enumeration, not the number Windows
                // gave it: those run 8, 9, 12 on a machine with three
                // interfaces, and they are the very numbers Microsoft says
                // not to rely on (`crate::slots`). What it is recognised by
                // is the digest; this only decides where it starts.
                let slot = self.slots.of(
                    asked_for(place),
                    interface.fingerprint.as_deref(),
                    &mut taken,
                );
                let before = self
                    .interfaces
                    .iter()
                    .find(|tracked| tracked.is(&interface));
                let counted = before.and_then(|tracked| tracked.counted);
                let standard = before.and_then(|tracked| tracked.standard);
                let mut tracked = Tracked::of(&interface, slot, counted);
                tracked.standard = standard;
                tracked
            })
            .collect();
        self.publish();
    }

    /// Hands the descriptions to the protocol and the places to the loop.
    fn publish(&self) {
        self.published.publish(
            self.interfaces
                .iter()
                .map(|tracked| tracked.info.clone())
                .collect(),
        );
        self.anchors.publish(self.slots.table());
    }
}

impl Tracked {
    /// One interface, with the place it holds and whatever a previous look
    /// had counted for it.
    fn of(interface: &Interface, slot: u32, counted: Option<Counted>) -> Self {
        let info = describe(interface, slot);
        let mut tracked = Self {
            mark: interface.fingerprint.clone(),
            number: interface.number,
            offered: Vec::new(),
            values: [None; SENSORS.len()],
            counted,
            slot,
            info,
            wireless: interface.medium == Medium::Wireless,
            channel: None,
            standard: None,
        };

        // Every interface offers all six, connected or not. That is the
        // point of enumerating the disconnected ones at all (ADR-0035):
        // a cable somebody plugs in must not change the layout, so the
        // sensors are there and say nothing until there is something to
        // say.
        // A wireless one offers the signal as well, from its first look on,
        // for the same reason.
        for (index, (name, _, _)) in SENSORS.iter().enumerate() {
            if index == SIGNAL && !tracked.wireless {
                continue;
            }
            let text = format!("{}/{name}", tracked.info.prefix);
            match SensorId::new(text.clone()) {
                Ok(id) => tracked.offered.push((index, id)),
                Err(problem) => {
                    warn!(id = %text, problem = %problem, "a network sensor was skipped");
                }
            }
        }
        tracked
    }

    /// Whether this is the same interface as that one.
    ///
    /// By the digest where there is one; by the number otherwise, which is
    /// the best there is for an interface that has nothing lasting about
    /// it.
    fn is(&self, interface: &Interface) -> bool {
        match (&self.mark, &interface.fingerprint) {
            (Some(mine), Some(theirs)) => mine == theirs,
            _ => self.number == interface.number,
        }
    }

    /// Takes one reading in and works out what it means.
    fn update(&mut self, interface: &Interface, at: Instant) {
        self.info = describe(interface, self.slot);
        self.number = interface.number;

        // A cable that has been pulled carries nothing, and nothing is what
        // it reports - not a nought (ADR-0026). The baseline goes with it:
        // an adapter that comes back may well come back counting afresh.
        if !interface.connected {
            self.values = [None; SENSORS.len()];
            self.counted = None;
            return;
        }

        self.values[DATA_IN] = Some(bytes(interface.in_bytes));
        self.values[DATA_OUT] = Some(bytes(interface.out_bytes));

        let now = Counted {
            at,
            in_bytes: interface.in_bytes,
            out_bytes: interface.out_bytes,
        };
        let Some(before) = self.counted else {
            // The first reading of this interface. There is nothing to
            // subtract from, and a first cycle that claimed a throughput
            // would be claiming the whole life of the counter happened in
            // one second.
            self.counted = Some(now);
            return;
        };

        let span = at.saturating_duration_since(before.at);
        if span < SHORTEST {
            // Two readings all but together: the baseline stands, and what
            // was worked out last cycle is still the best there is.
            return;
        }

        let moved = interface
            .in_bytes
            .checked_sub(before.in_bytes)
            .zip(interface.out_bytes.checked_sub(before.out_bytes));
        let Some((got, sent)) = moved.filter(|_| span <= LONGEST) else {
            // Counters that went backwards, or a gap the machine spent
            // asleep. Either way there is no rate to be had from it.
            debug!(
                interface = self.info.prefix,
                seconds = span.as_secs_f64(),
                "the counters of this interface start afresh"
            );
            self.counted = Some(now);
            self.forget_rates();
            return;
        };

        let seconds = span.as_secs_f64();
        let (into, out) = (bytes(got) / seconds, bytes(sent) / seconds);
        self.values[THROUGHPUT_IN] = Some(into);
        self.values[THROUGHPUT_OUT] = Some(out);
        self.values[LOAD_IN] = share(into, interface.link_in);
        self.values[LOAD_OUT] = share(out, interface.link_out);
        self.counted = Some(now);
    }

    /// Forgets what cannot be said this cycle, keeping the counters.
    fn forget_rates(&mut self) {
        self.values[THROUGHPUT_IN] = None;
        self.values[THROUGHPUT_OUT] = None;
        self.values[LOAD_IN] = None;
        self.values[LOAD_OUT] = None;
    }

    /// Takes in what the radio says this cycle, after [`update`](Self::update)
    /// (ADR-0157). `ask` asks for the standard, and is called only when it
    /// is due: when the interface has connected, and every [`STANDARD_EVERY`]
    /// after.
    fn tune(&mut self, radio: Option<&Radio>, ask: impl FnOnce() -> Asked, at: Instant) {
        if !self.wireless {
            return;
        }
        if !self.info.connected {
            // Not connected: no signal, no channel, and the next connection
            // is asked at once.
            self.values[SIGNAL] = None;
            self.channel = None;
            self.standard = None;
            return;
        }
        self.values[SIGNAL] = radio.and_then(|radio| radio.signal_dbm).map(f64::from);
        self.channel = radio.and_then(|radio| radio.channel);
        let due = self
            .standard
            .is_none_or(|(_, asked)| at.saturating_duration_since(asked) >= STANDARD_EVERY);
        if due {
            self.standard = Some((ask(), at));
        }
        self.radio_into_info();
    }

    /// Writes the channel and the standard into the description, which
    /// [`update`](Self::update) builds afresh every cycle.
    fn radio_into_info(&mut self) {
        self.info.channel = self.channel;
        let (standard, missing) = match self.standard.map(|(asked, _)| asked) {
            Some(Asked::Answered(standard)) => (Some(standard.code().to_owned()), None),
            Some(Asked::Withheld) => (None, Some("location".to_owned())),
            Some(Asked::Unanswered) | None => (None, None),
        };
        self.info.standard = standard;
        self.info.standard_missing = missing;
    }

    /// Reports an interface that was not in this look at all.
    fn missing(&mut self) {
        self.values = [None; SENSORS.len()];
        self.counted = None;
        self.info.connected = false;
        self.channel = None;
        self.standard = None;
    }

    /// Writes the readings into the frame.
    fn report(&self, out: &mut Readings) {
        for (index, id) in &self.offered {
            let reading = self
                .values
                .get(*index)
                .copied()
                .flatten()
                .filter(|number| number.is_finite())
                .map_or_else(SensorValue::unavailable, SensorValue::valid);
            out.set(id.clone(), reading);
        }
    }

    /// What this interface is called where a person reads it.
    fn label(&self) -> String {
        if self.info.name.is_empty() {
            format!("Interface {}", self.slot)
        } else {
            self.info.name.clone()
        }
    }
}

impl SensorSource for NetworkBackend {
    fn id(&self) -> &str {
        PREFIX
    }

    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        self.look();
        Ok(Inventory {
            sensors: self
                .interfaces
                .iter()
                .flat_map(|tracked| {
                    let label = tracked.label();
                    tracked
                        .offered
                        .iter()
                        // Every index offered is one of the table's.
                        .filter_map(move |(index, id)| {
                            let (_, kind, name) = SENSORS.get(*index)?;
                            Some(SensorDescriptor {
                                wiring: None,
                                id: id.clone(),
                                kind: *kind,
                                name: format!("{label} {name}"),
                            })
                        })
                })
                .collect(),
            controls: Vec::new(),
        })
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        let at = Instant::now();
        let found = network::list();
        // Asked only where there is a wireless interface to ask about.
        let radios = match &self.wireless {
            Some(wireless) if self.interfaces.iter().any(|tracked| tracked.wireless) => {
                wireless.radios()
            }
            _ => Vec::new(),
        };

        for tracked in &mut self.interfaces {
            match found.iter().find(|interface| tracked.is(interface)) {
                Some(interface) => {
                    tracked.update(interface, at);
                    let radio = radios
                        .iter()
                        .find(|radio| tracked.mark.as_deref() == Some(radio.fingerprint.as_str()));
                    let wireless = self.wireless.as_ref();
                    let mark = tracked.mark.clone();
                    tracked.tune(
                        radio,
                        || match (wireless, mark) {
                            (Some(wireless), Some(mark)) => wireless.standard(&mark),
                            _ => Asked::Unanswered,
                        },
                        at,
                    );
                }
                // An interface that was enumerated and is not here now: the
                // adapter was switched off, or removed. Its place is still
                // its own (`crate::slots`), and its sensors say nothing
                // until it comes back.
                None => tracked.missing(),
            }
            tracked.report(out);
        }
        self.publish();
        Ok(())
    }
}

/// What the protocol says about an interface.
///
/// `prefix` carries the place it holds, `number` the number Windows gave it
/// this time. The two are the same on a machine nobody rebuilds, and they
/// part where an adapter was switched off and on (see [`crate::slots`]).
fn describe(interface: &Interface, slot: u32) -> NetworkInfo {
    NetworkInfo {
        prefix: format!("{PREFIX}/{slot}"),
        number: interface.number,
        name: interface.name.clone(),
        adapter: interface.adapter.clone(),
        medium: medium_name(interface.medium).to_owned(),
        connected: interface.connected,
        link_in: interface.link_in,
        link_out: interface.link_out,
        // The radio's part is written by `Tracked::tune`.
        ..NetworkInfo::default()
    }
}

/// The place an interface asks for: where it stands in the enumeration.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a machine with four thousand million network cards is not one with fans"
)]
fn asked_for(place: usize) -> u32 {
    place as u32
}

/// A byte count as a reading.
#[expect(
    clippy::cast_precision_loss,
    reason = "a double holds every byte count a network card can reach to the exact integer"
)]
fn bytes(count: u64) -> f64 {
    count as f64
}

/// The throughput as a share of the link speed, in percent.
///
/// Nothing where the driver reports no speed: a share of an unknown is not
/// nought, it is unknown (ADR-0026). Clamped, because a link speed that
/// moved between two readings can make a share of more than the whole -
/// and a load above a hundred percent is a number nobody can read.
#[expect(
    clippy::cast_precision_loss,
    reason = "a link speed in bits a second is far inside what a double holds exactly"
)]
fn share(rate: f64, link: Option<u64>) -> Option<f64> {
    let link = link.map(|bits| bits as f64)?;
    (link > 0.0).then(|| (rate * BITS / link * 100.0).clamp(0.0, 100.0))
}

/// Name of a medium on the wire.
fn medium_name(medium: Medium) -> &'static str {
    match medium {
        Medium::Ethernet => "ethernet",
        Medium::Wireless => "wireless",
        Medium::Mobile => "mobile",
        Medium::Other => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interface(number: u32, mark: &str) -> Interface {
        Interface {
            number,
            name: "WLAN".to_owned(),
            adapter: "Intel(R) Wi-Fi 6E AX211".to_owned(),
            medium: Medium::Wireless,
            connected: true,
            link_in: Some(1_000_000_000),
            link_out: Some(1_000_000_000),
            in_bytes: 0,
            out_bytes: 0,
            fingerprint: Some(mark.to_owned()),
        }
    }

    fn tracked(mark: &str) -> Tracked {
        Tracked::of(&interface(3, mark), 0, None)
    }

    /// The reading of a cycle, at a given moment.
    fn counted(base: Instant, seconds: u64, got: u64, sent: u64) -> (Interface, Instant) {
        let mut interface = interface(3, "a1b2c3d4e5f60718");
        interface.in_bytes = got;
        interface.out_bytes = sent;
        (interface, base + Duration::from_secs(seconds))
    }

    #[test]
    fn the_places_run_from_nought_whatever_windows_calls_the_cards() {
        // What this machine reports: three interfaces numbered 9, 8 and 12.
        let mut slots = Slots::default();
        let mut taken = Vec::new();
        let found = [
            interface(9, "aaa"),
            interface(8, "bbb"),
            interface(12, "ccc"),
        ];

        let places: Vec<u32> = found
            .iter()
            .enumerate()
            .map(|(place, card)| {
                slots.of(asked_for(place), card.fingerprint.as_deref(), &mut taken)
            })
            .collect();

        assert_eq!(
            places,
            vec![0, 1, 2],
            "network/8 would be a place named after a number Microsoft says not to keep"
        );
    }

    #[test]
    fn every_interface_offers_all_six_whether_or_not_it_is_connected() {
        let mut interface = interface(3, "a1b2c3d4e5f60718");
        interface.connected = false;
        let tracked = Tracked::of(&interface, 2, None);

        // Seven on a wireless interface: the six, and its signal (ADR-0157).
        assert_eq!(tracked.offered.len(), SENSORS.len());
        assert_eq!(
            tracked.offered[THROUGHPUT_IN].1.as_str(),
            "network/2/throughput/in",
            "the place, not the number Windows gave it"
        );
        assert_eq!(tracked.offered[LOAD_OUT].1.as_str(), "network/2/load/out");
        assert_eq!(tracked.offered[SIGNAL].1.as_str(), "network/2/signal");

        // And six on a cable, which has no radio.
        interface.medium = Medium::Ethernet;
        let wired = Tracked::of(&interface, 2, None);
        assert_eq!(wired.offered.len(), 6);
        assert!(wired.offered.iter().all(|(index, _)| *index != SIGNAL));
    }

    /// What the radio of a connected wireless interface says: its signal as
    /// the seventh sensor, its channel and standard in its description
    /// (ADR-0157).
    #[test]
    fn a_wireless_interface_reads_its_signal_and_says_its_channel_and_standard() {
        let mut tracked = tracked("a1b2c3d4e5f60718");
        let base = Instant::now();
        let (interface, at) = counted(base, 0, 1_000, 500);
        tracked.update(&interface, at);
        let radio = Radio {
            fingerprint: "a1b2c3d4e5f60718".to_owned(),
            signal_dbm: Some(-53),
            channel: Some(116),
        };
        tracked.tune(Some(&radio), || Asked::Answered(Standard::Wifi6), at);

        assert_eq!(tracked.values[SIGNAL], Some(-53.0));
        assert_eq!(tracked.info.channel, Some(116));
        assert_eq!(tracked.info.standard.as_deref(), Some("wifi6"));
        assert_eq!(tracked.info.standard_missing, None);
    }

    /// The standard is behind the location consent, and asked sparingly:
    /// at once on a connection, then not before [`STANDARD_EVERY`] - while
    /// the description goes on saying the last answer every cycle.
    #[test]
    fn the_standard_is_asked_on_connecting_and_then_every_five_minutes() {
        let mut tracked = tracked("a1b2c3d4e5f60718");
        let base = Instant::now();
        let asked = std::cell::Cell::new(0);
        let mut cycle = |seconds: u64, answer: Asked| {
            let (interface, at) = counted(base, seconds, 1_000, 500);
            tracked.update(&interface, at);
            tracked.tune(
                None,
                || {
                    asked.set(asked.get() + 1);
                    answer
                },
                at,
            );
            tracked.info.clone()
        };

        assert_eq!(
            cycle(0, Asked::Withheld).standard_missing.as_deref(),
            Some("location")
        );
        assert_eq!(asked.get(), 1, "asked at once");
        let later = cycle(299, Asked::Answered(Standard::Wifi6));
        assert_eq!(asked.get(), 1, "not again within five minutes");
        assert_eq!(
            later.standard_missing.as_deref(),
            Some("location"),
            "the last answer, said every cycle"
        );
        let again = cycle(300, Asked::Answered(Standard::Wifi6));
        assert_eq!(asked.get(), 2);
        assert_eq!(again.standard.as_deref(), Some("wifi6"));
        assert_eq!(again.standard_missing, None);
    }

    /// A connection that went and came back is asked again at once, and
    /// while it is gone there is nothing to say.
    #[test]
    fn a_wireless_interface_that_disconnects_says_nothing_and_is_asked_afresh() {
        let mut tracked = tracked("a1b2c3d4e5f60718");
        let base = Instant::now();
        let radio = Radio {
            fingerprint: "a1b2c3d4e5f60718".to_owned(),
            signal_dbm: Some(-60),
            channel: Some(6),
        };
        let (on, at) = counted(base, 0, 1_000, 500);
        tracked.update(&on, at);
        tracked.tune(Some(&radio), || Asked::Answered(Standard::Wifi5), at);

        let (mut off, at) = counted(base, 1, 1_000, 500);
        off.connected = false;
        tracked.update(&off, at);
        tracked.tune(Some(&radio), || panic!("not asked while disconnected"), at);
        assert_eq!(tracked.values[SIGNAL], None);
        assert_eq!(tracked.info.channel, None);
        assert_eq!(tracked.info.standard, None);

        let (back, at) = counted(base, 2, 1_000, 500);
        tracked.update(&back, at);
        let mut asked = false;
        tracked.tune(
            Some(&radio),
            || {
                asked = true;
                Asked::Answered(Standard::Wifi6)
            },
            at,
        );
        assert!(asked, "a new connection is asked at once");
        assert_eq!(tracked.info.standard.as_deref(), Some("wifi6"));
    }

    #[test]
    fn the_first_reading_of_an_interface_is_no_throughput() {
        let mut tracked = tracked("a1b2c3d4e5f60718");
        let base = Instant::now();
        let (interface, at) = counted(base, 0, 1_000_000, 500_000);

        tracked.update(&interface, at);

        assert_eq!(tracked.values[DATA_IN], Some(1_000_000.0), "the counter");
        assert_eq!(
            tracked.values[THROUGHPUT_IN], None,
            "there is nothing to subtract from yet"
        );
        assert_eq!(tracked.values[LOAD_IN], None);
    }

    #[test]
    fn a_throughput_is_the_difference_over_the_time_between() {
        let mut tracked = tracked("a1b2c3d4e5f60718");
        let base = Instant::now();

        let (first, at) = counted(base, 0, 1_000_000, 500_000);
        tracked.update(&first, at);
        // Two seconds later, two megabytes further on.
        let (then, at) = counted(base, 2, 3_000_000, 700_000);
        tracked.update(&then, at);

        assert_eq!(tracked.values[THROUGHPUT_IN], Some(1_000_000.0));
        assert_eq!(tracked.values[THROUGHPUT_OUT], Some(100_000.0));
        // Eight megabits of a thousand: eight hundredths of a percent.
        assert_eq!(tracked.values[LOAD_IN], Some(0.8));
        assert_eq!(tracked.values[DATA_IN], Some(3_000_000.0));
    }

    #[test]
    fn counters_that_went_backwards_report_nothing_rather_than_a_spike() {
        let mut tracked = tracked("a1b2c3d4e5f60718");
        let base = Instant::now();

        let (first, at) = counted(base, 0, 4_000_000_000, 1_000_000);
        tracked.update(&first, at);
        let (then, at) = counted(base, 1, 5_000_000_000, 2_000_000);
        tracked.update(&then, at);
        assert_eq!(tracked.values[THROUGHPUT_IN], Some(1_000_000_000.0));

        // The adapter was switched off and on: the counters start again.
        let (afresh, at) = counted(base, 2, 12_000, 4_000);
        tracked.update(&afresh, at);

        assert_eq!(
            tracked.values[THROUGHPUT_IN], None,
            "four gigabytes a second is not a reading, it is a subtraction"
        );
        assert_eq!(tracked.values[LOAD_IN], None);
        assert_eq!(
            tracked.values[DATA_IN],
            Some(12_000.0),
            "the counter stands"
        );

        // And the next cycle counts from the new baseline.
        let (after, at) = counted(base, 3, 112_000, 4_000);
        tracked.update(&after, at);
        assert_eq!(tracked.values[THROUGHPUT_IN], Some(100_000.0));
    }

    #[test]
    fn a_gap_the_machine_spent_asleep_is_no_average() {
        let mut tracked = tracked("a1b2c3d4e5f60718");
        let base = Instant::now();

        let (first, at) = counted(base, 0, 1_000_000, 0);
        tracked.update(&first, at);
        let (after, at) = counted(base, LONGEST.as_secs() + 1, 9_000_000_000, 0);
        tracked.update(&after, at);

        assert_eq!(tracked.values[THROUGHPUT_IN], None);
    }

    #[test]
    fn a_cable_that_was_pulled_reports_nothing_at_all() {
        let mut tracked = tracked("a1b2c3d4e5f60718");
        let base = Instant::now();

        let (first, at) = counted(base, 0, 1_000_000, 0);
        tracked.update(&first, at);
        let (then, at) = counted(base, 1, 2_000_000, 0);
        tracked.update(&then, at);
        assert!(tracked.values[THROUGHPUT_IN].is_some());

        let (mut gone, at) = counted(base, 2, 2_000_000, 0);
        gone.connected = false;
        tracked.update(&gone, at);

        assert!(
            tracked.values.iter().all(Option::is_none),
            "{:?}: a link that carries nothing has no readings, not noughts",
            tracked.values
        );

        // And what comes back starts afresh rather than claiming everything
        // that was counted while it was away.
        let (back, at) = counted(base, 3, 2_500_000, 0);
        tracked.update(&back, at);
        assert_eq!(tracked.values[THROUGHPUT_IN], None);
        assert_eq!(tracked.values[DATA_IN], Some(2_500_000.0));
    }

    #[test]
    fn a_share_of_an_unknown_speed_is_unknown() {
        assert_eq!(share(125_000_000.0, Some(1_000_000_000)), Some(100.0));
        assert_eq!(share(12_500_000.0, Some(1_000_000_000)), Some(10.0));
        assert_eq!(share(1_000.0, None), None, "no speed, no percentage");
        assert_eq!(share(1_000.0, Some(0)), None);
        assert_eq!(
            share(1_000_000_000.0, Some(100_000_000)),
            Some(100.0),
            "a link speed that moved is not a load of eight thousand percent"
        );
    }

    #[test]
    fn an_interface_is_recognised_by_its_digest_and_not_by_its_number() {
        let tracked = tracked("a1b2c3d4e5f60718");

        assert!(
            tracked.is(&interface(9, "a1b2c3d4e5f60718")),
            "another number"
        );
        assert!(
            !tracked.is(&interface(3, "0000000000000000")),
            "another card"
        );
    }

    #[test]
    fn an_interface_reaches_the_protocol_as_it_named_itself() {
        let info = describe(&interface(3, "a1b2c3d4e5f60718"), 1);

        assert_eq!(info.prefix, "network/1");
        assert_eq!(info.number, 3, "and the number it has today beside it");
        assert_eq!(info.name, "WLAN");
        assert_eq!(info.medium, "wireless");
        assert!(info.connected);
    }

    #[test]
    fn an_interface_without_a_name_is_still_called_something() {
        let mut interface = interface(3, "a1b2c3d4e5f60718");
        interface.name = String::new();
        let tracked = Tracked::of(&interface, 4, None);

        assert_eq!(tracked.label(), "Interface 4");
    }

    #[test]
    fn nothing_is_published_before_a_reading() {
        let networks = Networks::default();
        assert_eq!(networks.list(), [] as [NetworkInfo; 0]);

        networks.publish(vec![NetworkInfo {
            prefix: "network/0".to_owned(),
            ..NetworkInfo::default()
        }]);
        assert_eq!(networks.list().len(), 1);
    }
}
