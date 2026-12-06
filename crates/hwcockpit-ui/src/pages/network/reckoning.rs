// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What one card of the network page is drawn from, under another name, as
//! a module `network` inside `network` would say the page twice.
//!
//! [`seen_of`] reads what one interface says this cycle - the six readings,
//! the two scales, whether the hour holds anything and the largest rate it
//! holds - and [`radio_of`] what a connected wireless interface says of its
//! own connection (ADR-0157): the signal with its hour, the channel and the
//! standard, and nothing for any other interface. The lookup of a reading
//! is the overview's (`Lookup` in `pages/overview/figures.rs`):
//! a reading, and whether the layout knows a sensor at all.
//!
//! A window drawn anew every frame keeps no chart between frames:
//! [`lines_of`] makes an interface's two lines where the hour is drawn.
//!
//! The overview's network card reads an interface with the same
//! [`seen_of`] and asks [`signal_of`] whether it says anything of a wireless
//! connection (`pages/overview/network.rs`, asked for on 2026-11-22).

use hwcockpit_ipc::NetworkInfo;

use crate::charts::axis_unit::peak_of;
use crate::charts::history::{Line, Readings, min_span};
use crate::charts::hourchart::{HourChart, hour_chart_of};
use crate::pages::overview::figures::{Lookup, said};
use crate::processor::SPARK;
use crate::words::Words;

/// The identifiers of an interface's sensors (ADR-0035).
pub(crate) struct NetworkSensors {
    pub(crate) into: String,
    pub(crate) out: String,
    pub(crate) data_in: String,
    pub(crate) data_out: String,
    pub(crate) load_in: String,
    pub(crate) load_out: String,
    pub(crate) signal: String,
}

/// The sensors of the interface at `prefix`, `network/0`.
pub(crate) fn network_sensors(prefix: &str) -> NetworkSensors {
    NetworkSensors {
        into: format!("{prefix}/throughput/in"),
        out: format!("{prefix}/throughput/out"),
        data_in: format!("{prefix}/data/in"),
        data_out: format!("{prefix}/data/out"),
        load_in: format!("{prefix}/load/in"),
        load_out: format!("{prefix}/load/out"),
        signal: format!("{prefix}/signal"),
    }
}

/// Whether a column holds a single reading, rather than an hour of gaps
/// (`held`).
pub(crate) fn held(column: Readings<'_>) -> bool {
    column.iter().any(|value| value.is_some())
}

/// A share of something, kept inside the bar that draws it (`bounded`).
pub(crate) fn bounded(value: f64) -> f64 {
    value.clamp(0.0, 100.0)
}

/// The link speed of one direction, where the driver reports one: nought
/// and nothing are the same answer, no scale.
pub(crate) fn scale_of(bits: Option<u64>) -> Option<u64> {
    bits.filter(|bits| *bits > 0)
}

/// Everything one card says, read out of the frame and the record once
/// (`Seen`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Seen {
    /// What goes over the line right now, each way.
    pub(crate) into: Option<f64>,
    pub(crate) out: Option<f64>,
    /// What it has carried since it came up, each way.
    pub(crate) data_in: Option<f64>,
    pub(crate) data_out: Option<f64>,
    /// What share of the link that takes, each way (ADR-0035).
    pub(crate) load_in: Option<f64>,
    pub(crate) load_out: Option<f64>,
    /// What that share is a share of, where the driver names it.
    pub(crate) scale_in: Option<u64>,
    pub(crate) scale_out: Option<u64>,
    /// Whether the hour holds a single reading of this interface yet.
    pub(crate) recorded: bool,
    /// The largest rate the hour holds, either way, in bytes a second;
    /// nought for an hour without a reading - what the unit of the hour's
    /// value axis is chosen by, both directions on one axis.
    pub(crate) peak: f64,
}

/// What one interface reads in this cycle: `look` for the
/// readings, `column` for a sensor's hour - this interface's own, both
/// directions, read in place rather than copied for every card each frame.
pub(crate) fn seen_of<'a>(
    link: &NetworkInfo,
    look: &Lookup<'_>,
    column: &dyn Fn(&str) -> Readings<'a>,
) -> Seen {
    let ids = network_sensors(&link.prefix);
    let into = column(&ids.into);
    let out = column(&ids.out);
    Seen {
        into: look.now(Some(&ids.into)),
        out: look.now(Some(&ids.out)),
        data_in: look.now(Some(&ids.data_in)),
        data_out: look.now(Some(&ids.data_out)),
        load_in: look.now(Some(&ids.load_in)),
        load_out: look.now(Some(&ids.load_out)),
        scale_in: scale_of(link.link_in),
        scale_out: scale_of(link.link_out),
        recorded: held(into) || held(out),
        peak: peak_of(into.iter().chain(out.iter())),
    }
}

/// The two lines an interface's chart draws: received in the
/// first of the window's series colours, sent in the second - the colour
/// names the direction and never a value (`page-layout.md`, 4).
pub(crate) fn lines_of(prefix: &str, words: &dyn Words) -> Vec<Line> {
    let ids = network_sensors(prefix);
    vec![
        Line {
            id: ids.into,
            name: words.network_in().to_owned(),
            slot: 1,
            uncoloured: false,
        },
        Line {
            id: ids.out,
            name: words.network_out().to_owned(),
            slot: 2,
            uncoloured: false,
        },
    ]
}

/// The standard of a wireless connection, as its row says it (`Standard`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Standard {
    /// What the row says.
    pub(crate) text: String,
    /// Whether that is a reason rather than a standard - set apart from a
    /// value, as the window sets every absence apart (ADR-0026).
    pub(crate) withheld: bool,
}

/// What a connected wireless interface says of its own connection
/// (`Radio`, ADR-0157).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Radio {
    /// The signal's strength now, in dBm; nothing where it is not valid.
    pub(crate) signal: Option<f64>,
    /// The signal's hour, as a small chart.
    pub(crate) chart: HourChart,
    /// The channel's number, or a dash where Windows gave none.
    pub(crate) channel: String,
    /// The standard, or why there is none.
    pub(crate) standard: Standard,
}

/// The standard's row: a standard where there is one; the
/// sentence for the reason where the service says why there is none and
/// this build knows the reason; a dash otherwise.
pub(crate) fn standard_of(link: &NetworkInfo, words: &dyn Words) -> Standard {
    if let Some(code) = &link.standard {
        return Standard {
            text: words.wifi_standard(code).to_owned(),
            withheld: false,
        };
    }
    match link
        .standard_missing
        .as_deref()
        .and_then(|code| words.wifi_standard_missing(code))
    {
        Some(reason) => Standard {
            text: reason.to_owned(),
            withheld: true,
        },
        None => Standard {
            text: words.reading(None, "signal"),
            withheld: false,
        },
    }
}

/// The sensor of a wireless connection's signal, where an interface says
/// anything of its connection at all: nothing for a wired interface, for a
/// wireless one that is not connected, and for every interface of a service
/// whose layout has no signal (decided on 2026-10-16, option B). The page's
/// card and the overview's ask the same (`signal_of`).
pub(crate) fn signal_of(link: &NetworkInfo, look: &Lookup<'_>) -> Option<String> {
    let id = network_sensors(&link.prefix).signal;
    (link.medium == "wireless" && link.connected && look.place(&id).is_some()).then_some(id)
}

/// What a wireless interface's card says of its connection, or nothing
/// where [`signal_of`] has no signal. The hour is the signal's own,
/// hung round its own readings - a signal has no nought to stand on -, over
/// at least `min_span("signal")`. `column` reads a sensor's hour in place;
/// the chart draws a copy of its readings, its moments in place.
pub(crate) fn radio_of<'a>(
    link: &NetworkInfo,
    look: &Lookup<'_>,
    column: impl Fn(&str) -> Readings<'a>,
    words: &dyn Words,
    band: Option<&str>,
) -> Option<Radio> {
    let id = signal_of(link, look)?;
    let hour = column(&id);
    let values = hour.values();
    Some(Radio {
        signal: look.now(Some(&id)),
        chart: hour_chart_of(
            words.network_signal(),
            hour.hour(&values),
            min_span("signal"),
            SPARK,
            None,
            &|value| said(Some(value), "signal", words),
            &|value| words.reading(Some(value), "signal"),
            words,
        ),
        // The band beside the number, where a search saw this
        // connection on this channel and Windows still reports it
        // (ADR-0280). Windows itself names no band (ADR-0157, 3.1).
        channel: link.channel.map_or_else(
            || words.reading(None, "signal"),
            |channel| match band {
                Some(band) => words.network_channel_in(channel, band),
                None => words.network_channel_of(channel),
            },
        ),
        standard: standard_of(link, words),
    })
}

#[cfg(test)]
mod tests {
    //! Where "nothing" and "nought" are easiest to
    //! confuse - an interface that is not connected reads nothing, and one
    //! that is connected and quiet reads nought.

    use hwcockpit_ipc::SensorInfo;
    use serde_json::json;

    use super::*;
    use crate::model::Model;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// A layout of these sensors and a frame of these readings.
    fn readings(values: &[(&str, &str, Option<f64>)]) -> Model {
        let info = |id: &str, kind: &str| -> SensorInfo {
            serde_json::from_value(json!({ "id": id, "kind": kind, "name": id }))
                .unwrap_or_else(|error| panic!("{error}"))
        };
        Model {
            sensors: values.iter().map(|(id, kind, _)| info(id, kind)).collect(),
            now: values.iter().map(|(_, _, value)| *value).collect(),
            ..Model::default()
        }
    }

    /// An interface as the service names one.
    fn ethernet() -> NetworkInfo {
        NetworkInfo {
            prefix: "network/0".to_owned(),
            number: 0,
            name: "Ethernet".to_owned(),
            adapter: "Intel I225-V".to_owned(),
            medium: "ethernet".to_owned(),
            connected: true,
            ..NetworkInfo::default()
        }
    }

    /// A connected wireless interface, as a service of ADR-0157 describes
    /// one.
    fn radio() -> NetworkInfo {
        NetworkInfo {
            prefix: "network/1".to_owned(),
            number: 1,
            name: "WLAN".to_owned(),
            adapter: "Intel(R) Wi-Fi 6E AX211 160MHz".to_owned(),
            medium: "wireless".to_owned(),
            connected: true,
            channel: Some(116),
            standard: Some("wifi6".to_owned()),
            ..NetworkInfo::default()
        }
    }

    static MOMENTS: [f64; 3] = [1.0, 2.0, 3.0];
    static SIGNAL: [Option<f64>; 3] = [Some(-55.0), Some(-53.0), Some(-57.0)];

    fn hour() -> Readings<'static> {
        Readings::given(&MOMENTS, &SIGNAL)
    }

    #[test]
    fn a_reading_is_the_number_where_one_was_taken_and_nothing_elsewhere() {
        let model = readings(&[
            ("network/0/throughput/in", "throughput", Some(1500.0)),
            ("network/1/throughput/in", "throughput", None),
        ]);
        let look = Lookup::of(&model);
        assert_eq!(look.now(Some("network/0/throughput/in")), Some(1500.0));
        assert_eq!(look.now(Some("network/1/throughput/in")), None);
        assert_eq!(look.now(Some("network/9/throughput/in")), None);
        let twice = readings(&[
            ("a", "", Some(10.0)),
            ("b", "", Some(20.0)),
            ("a", "", Some(30.0)),
        ]);
        assert_eq!(Lookup::of(&twice).now(Some("a")), Some(10.0));
    }

    #[test]
    fn an_hour_holds_something_as_soon_as_one_reading_is_in_it_a_nought_too() {
        let held = |values: &[Option<f64>]| held(Readings::given(&[], values));
        assert!(!held(&[None, None, None]));
        assert!(!held(&[]));
        assert!(held(&[None, Some(0.0), None]));
        assert!(held(&[Some(0.0)]));
    }

    #[test]
    fn a_reading_carries_its_unit_and_no_unit_beside_a_dash() {
        let speech = speech();
        assert_eq!(said(Some(42.0), "load", &*speech), "42,0 %");
        assert!(!said(None, "load", &*speech).contains('%'));
        assert!(!said(None, "throughput", &*speech).contains("/s"));
        assert_eq!(
            said(None, "load", &*speech),
            said(None, "throughput", &*speech)
        );
    }

    #[test]
    fn a_share_never_runs_past_either_end_of_its_bar() {
        assert!((bounded(42.0) - 42.0).abs() < f64::EPSILON);
        assert!((bounded(140.0) - 100.0).abs() < f64::EPSILON);
        assert!(bounded(-5.0).abs() < f64::EPSILON);
    }

    #[test]
    fn the_scale_is_the_speed_reported_and_nothing_for_none_or_nought() {
        assert_eq!(scale_of(Some(1_000_000_000)), Some(1_000_000_000));
        assert_eq!(scale_of(None), None);
        assert_eq!(scale_of(Some(0)), None);
    }

    #[test]
    fn the_largest_rate_of_an_hour_is_the_larger_direction_and_nought_for_none() {
        let model = Model::default();
        let look = Lookup::of(&model);
        let moments = [1.0, 2.0, 3.0];
        let into = [Some(400_000.0), None, Some(2_600_000.0)];
        let out = [Some(38_000.0), Some(41_000.0), None];
        let hour = |id: &str| {
            let values: &[Option<f64>] = if id.ends_with("/in") { &into } else { &out };
            Readings::given(&moments, values)
        };
        assert!((seen_of(&ethernet(), &look, &hour).peak - 2_600_000.0).abs() < f64::EPSILON);
        let gaps = [None, None];
        let empty = |_: &str| Readings::given(&moments[..2], &gaps);
        let seen = seen_of(&ethernet(), &look, &empty);
        assert!(seen.peak.abs() < f64::EPSILON);
        assert!(!seen.recorded);
    }

    /// An interface's card and its signal's hour worked out from the record's
    /// hour read in place say what they say worked out from a copy of the hour,
    /// as the page took one for both directions and the signal of every card
    /// each frame - and a copy with one reading changed says something else, so
    /// the hour was read.
    #[test]
    fn a_card_read_from_the_record_in_place_says_what_its_copy_says() {
        use crate::charts::history::{Copied, recorded};
        /// The card's figures and its signal's hour, from one way of
        /// reading the hour.
        fn said<'a>(
            look: &Lookup<'_>,
            column: &dyn Fn(&str) -> Readings<'a>,
            words: &dyn Words,
        ) -> (Seen, Option<Radio>) {
            (
                seen_of(&radio(), look, column),
                radio_of(&radio(), look, column, words, None),
            )
        }
        let speech = speech();
        let ids = [
            "network/1/throughput/in",
            "network/1/throughput/out",
            "network/1/signal",
        ];
        let record = recorded(&ids, 30, &|at, second| {
            let second = f64::from(second);
            match at {
                0 => Some(1_200.0 + second * 3_100.0),
                1 => (second > 3.0).then_some(800.0 + second * 70.0),
                _ => Some(-60.0 + second % 7.0),
            }
        });
        let model = readings(&[
            (ids[0], "throughput", Some(9_000.0)),
            (ids[2], "signal", Some(-53.0)),
        ]);
        let look = Lookup::of(&model);
        let copied = Copied::of(&record, &ids);
        let read = said(&look, &|id: &str| record.readings(id), &*speech);
        assert_eq!(read, said(&look, &|id: &str| copied.readings(id), &*speech));
        assert!(read.0.recorded && read.0.peak > 0.0);
        assert!(
            read.1
                .as_ref()
                .is_some_and(|air| !air.chart.runs.is_empty())
        );
        for (id, at) in [(ids[0], 29), (ids[2], 5)] {
            let changed = copied.clone().with(id, at, Some(9_000_000.0));
            let other = said(&look, &|id: &str| changed.readings(id), &*speech);
            assert_ne!(read, other, "{id}");
        }
    }

    #[test]
    fn a_wireless_connection_is_the_signal_its_hour_the_channel_and_the_standard() {
        let speech = speech();
        let model = readings(&[("network/1/signal", "signal", Some(-53.0))]);
        let look = Lookup::of(&model);
        let air = radio_of(&radio(), &look, |_| hour(), &*speech, None)
            .unwrap_or_else(|| panic!("a connection"));
        assert_eq!(air.signal, Some(-53.0));
        assert_eq!(air.channel, "116");
        assert_eq!(
            air.standard,
            Standard {
                text: "Wi-Fi 6 oder 6E".to_owned(),
                withheld: false
            }
        );
        assert_ne!(air.chart.runs.len(), 0);
        // The record is asked for the signal's own hour.
        let asked = std::cell::RefCell::new(Vec::new());
        let _ = radio_of(
            &radio(),
            &look,
            |id| {
                asked.borrow_mut().push(id.to_owned());
                hour()
            },
            &*speech,
            None,
        );
        assert_eq!(asked.into_inner(), ["network/1/signal"]);
    }

    #[test]
    fn there_is_no_connection_to_say_for_an_older_service_a_wired_or_a_quiet_interface() {
        let speech = speech();
        let older = Model::default();
        assert_eq!(
            radio_of(&radio(), &Lookup::of(&older), |_| hour(), &*speech, None),
            None
        );
        let model = readings(&[("network/1/signal", "signal", Some(-53.0))]);
        let look = Lookup::of(&model);
        let wired = NetworkInfo {
            medium: "ethernet".to_owned(),
            ..radio()
        };
        assert_eq!(radio_of(&wired, &look, |_| hour(), &*speech, None), None);
        let quiet = NetworkInfo {
            connected: false,
            ..radio()
        };
        assert_eq!(radio_of(&quiet, &look, |_| hour(), &*speech, None), None);
    }

    #[test]
    fn a_missing_signal_and_channel_keep_their_rows_with_dashes() {
        let speech = speech();
        let model = readings(&[("network/1/signal", "signal", None)]);
        let air = radio_of(
            &NetworkInfo {
                channel: None,
                ..radio()
            },
            &Lookup::of(&model),
            |_| hour(),
            &*speech,
            None,
        )
        .unwrap_or_else(|| panic!("a connection"));
        assert_eq!(air.signal, None);
        assert_eq!(air.channel, "–");
    }

    #[test]
    fn says_why_there_is_no_standard_or_a_dash_where_the_reason_is_unknown() {
        let speech = speech();
        let missing = |code: Option<&str>| NetworkInfo {
            standard: None,
            standard_missing: code.map(str::to_owned),
            ..radio()
        };
        assert_eq!(
            standard_of(&missing(Some("location")), &*speech),
            Standard {
                text: "nicht verfügbar – Standort in Windows aus".to_owned(),
                withheld: true
            }
        );
        assert_eq!(
            standard_of(&missing(Some("airplane")), &*speech),
            Standard {
                text: "–".to_owned(),
                withheld: false
            }
        );
        assert_eq!(
            standard_of(&missing(None), &*speech),
            Standard {
                text: "–".to_owned(),
                withheld: false
            }
        );
    }
}
