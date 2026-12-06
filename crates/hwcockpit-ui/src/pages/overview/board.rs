// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The board's values in the system state (ADR-0159), with what a fan
//! header's hour says ([`readings_of`], [`fan_doubt`]) and the warmest
//! temperature ([`warmest_of`]), whose candidates are this file's.
//!
//! Which of the board chip's temperatures, fans and voltages stand in the
//! system state is the user's choice, stored in `sensors.overview`; until
//! somebody has chosen, the window's first choice stands - worked out afresh
//! every cycle and never stored (the decision of 2026-10-17): the values
//! that can be right by the hour on record ([`doubt_of`]). A value that cannot
//! be right is marked, not hidden; it can still be chosen.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use hwcockpit_config::Config;
use hwcockpit_ipc::{ChipInfo, SensorInfo};

use crate::charts::history::Readings;
use crate::model::Model;
use crate::pages::overview::figures::{is_custom, valid};
use crate::words::Words;

/// The kinds of the board's values, in the order the list and the grid
/// put them (`BOARD_KINDS`).
pub(crate) const BOARD_KINDS: [&str; 3] = ["temperature", "speed", "voltage"];

/// Why a value cannot be right: its words are `doubt_mark` and
/// `doubt_why`, by this code.
pub(crate) type Doubt = &'static str;

/// A temperature at or above this the whole hour has no thermistor on it
/// (`NO_SENSOR_ABOVE`; 112 to 121 °C on the test machine's open inputs).
pub(crate) const NO_SENSOR_ABOVE: f64 = 100.0;

/// A temperature that fell below this has none either (`NO_SENSOR_BELOW`).
pub(crate) const NO_SENSOR_BELOW: f64 = 10.0;

/// A voltage input that stays below this has nothing on it
/// (`UNUSED_BELOW`).
pub(crate) const UNUSED_BELOW: f64 = 0.2;

/// Whether an identifier is the board chip's (`BOARD`, `^lpc\/[^/]+\/`).
fn on_board(id: &str) -> bool {
    id.strip_prefix("lpc/")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(chip, rest)| !chip.is_empty() && !rest.is_empty())
}

/// A notebook's fan read through its firmware (`NOTEBOOK_FAN`,
/// `^acpi\/asus\/fan\/[^/]+$`, ADR-0185).
fn notebook_fan(id: &str) -> bool {
    id.strip_prefix("acpi/asus/fan/")
        .is_some_and(|rest| !rest.is_empty() && !rest.contains('/'))
}

/// A fan's copy of a temperature input (an identifier ending in
/// `/temp/fan` and a number).
fn fan_source(id: &str) -> bool {
    id.rsplit_once("/temp/fan").is_some_and(|(_, number)| {
        !number.is_empty() && number.chars().all(|letter| letter.is_ascii_digit())
    })
}

/// Whether a sensor is one of the board's values.
fn is_board_value(sensor: &SensorInfo) -> bool {
    if sensor.kind == "speed" && notebook_fan(&sensor.id) {
        return true;
    }
    on_board(&sensor.id) && BOARD_KINDS.contains(&sensor.kind.as_str())
}

/// The board's values of a layout, by kind in the order of [`BOARD_KINDS`]
/// and in the layout's order within a kind.
pub(crate) fn board_sensors_of(sensors: &[SensorInfo]) -> Vec<&SensorInfo> {
    let all: Vec<&SensorInfo> = sensors
        .iter()
        .filter(|sensor| is_board_value(sensor))
        .collect();
    BOARD_KINDS
        .iter()
        .flat_map(|kind| {
            all.iter()
                .copied()
                .filter(move |sensor| sensor.kind == *kind)
        })
        .collect()
}

/// The output of a fan header's own number: `lpc/x/fan/3` is
/// driven by `lpc/x/pwm/3`.
pub(crate) fn output_of(fan: &str) -> Option<String> {
    let rest = fan.strip_prefix("lpc/")?;
    let (chip, rest) = rest.split_once('/')?;
    let number = rest.strip_prefix("fan/")?;
    if chip.is_empty() || number.is_empty() || !number.chars().all(|letter| letter.is_ascii_digit())
    {
        return None;
    }
    Some(format!("lpc/{chip}/pwm/{number}"))
}

/// The readings of an hour, and this cycle's after them. The hour is handed
/// over a reading at a time, as an hour read in place hands it.
pub(crate) fn readings_of(
    hour: impl IntoIterator<Item = Option<f64>>,
    now: Option<f64>,
) -> Vec<f64> {
    hour.into_iter()
        .filter_map(|value| value.filter(|value| value.is_finite()))
        .chain(now)
        .collect()
}

/// Whether a fan header's speed says no fan, or a fan that stands.
pub(crate) fn fan_doubt(speeds: &[f64], duties: &[f64]) -> Option<Doubt> {
    if speeds.is_empty() || !speeds.iter().all(|value| *value == 0.0) {
        return None;
    }
    Some(
        if !duties.is_empty() && duties.iter().all(|duty| *duty > 0.0) {
            "no_fan"
        } else {
            "stands"
        },
    )
}

/// Why a value cannot be right, judged by its hour on record, read in
/// place, and this cycle; none where it can.
pub(crate) fn doubt_of<'a>(
    sensor: &SensorInfo,
    hour_of: &dyn Fn(&str) -> Readings<'a>,
    now_of: &dyn Fn(&str) -> Option<f64>,
) -> Option<Doubt> {
    if sensor
        .wiring
        .as_ref()
        .is_some_and(|wiring| wiring.unconnected)
    {
        return Some("unconnected");
    }
    let hour = hour_of(&sensor.id);
    let values = readings_of(hour.iter(), now_of(&sensor.id));
    if values.is_empty() {
        return (!hour.is_empty()).then_some("unread");
    }
    match sensor.kind.as_str() {
        "temperature" => (values.iter().all(|value| *value >= NO_SENSOR_ABOVE)
            || values.iter().any(|value| *value < NO_SENSOR_BELOW))
        .then_some("no_sensor"),
        "speed" => {
            // The rule is `fan_doubt`'s, which the control page asks as well;
            // what is paired with the fan here is the output of the header's
            // own number.
            let driven = output_of(&sensor.id)
                .map(|output| readings_of(hour_of(&output).iter(), now_of(&output)))
                .unwrap_or_default();
            fan_doubt(&values, &driven)
        }
        "voltage" => values
            .iter()
            .all(|value| *value < UNUSED_BELOW)
            .then_some("unused"),
        _ => None,
    }
}

/// The window's first choice: what can be right, without the fans' copies
/// of an input.
pub(crate) fn first_choice_of(
    sensors: &[&SensorInfo],
    doubts: &HashMap<String, Option<Doubt>>,
) -> Vec<String> {
    sensors
        .iter()
        .filter(|sensor| doubts.get(&sensor.id).copied().flatten().is_none())
        .filter(|sensor| !fan_source(&sensor.id))
        .map(|sensor| sensor.id.clone())
        .collect()
}

/// What stands: the stored choice in its order without what this machine
/// does not report, or the first choice where nothing is stored.
pub(crate) fn chosen_of(
    stored: Option<&[String]>,
    first: &[String],
    sensors: &[&SensorInfo],
) -> Vec<String> {
    let Some(stored) = stored else {
        return first.to_vec();
    };
    let present: BTreeSet<&str> = sensors.iter().map(|sensor| sensor.id.as_str()).collect();
    stored
        .iter()
        .filter(|id| present.contains(id.as_str()))
        .cloned()
        .collect()
}

/// A sensor's name: the one given to it, the layout's otherwise.
pub(crate) fn name_of(sensor: &SensorInfo, names: &BTreeMap<String, String>) -> String {
    match names.get(&sensor.id).map(|given| given.trim()) {
        Some(given) if !given.is_empty() => given.to_owned(),
        _ => sensor.name.clone(),
    }
}

/// Whether a temperature may be the warmest reading: anything not the
/// board's, and of the board's what is chosen.
pub(crate) fn warmest_candidate(id: &str, chosen: &BTreeSet<String>) -> bool {
    !on_board(id) || chosen.contains(id)
}

/// One of the board's values as the system state and its list are handed
/// it (`BoardValue`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BoardValue {
    pub(crate) id: String,
    pub(crate) kind: &'static str,
    /// The name it is shown by.
    pub(crate) name: String,
    /// The layout's name.
    pub(crate) hardware: String,
    /// The name given to it, trimmed; empty for none.
    pub(crate) given: String,
    /// The chip's own name for the input, where the board's table names it.
    pub(crate) pin: Option<String>,
    /// The value is the pin's through the table's divider.
    pub(crate) divided: bool,
    pub(crate) value: Option<f64>,
    pub(crate) doubt: Option<Doubt>,
    pub(crate) chosen: bool,
}

/// Every value of the board, as the list of choices shows it.
pub(crate) fn board_values_of(
    sensors: &[&SensorInfo],
    chosen: &[String],
    names: &BTreeMap<String, String>,
    doubts: &HashMap<String, Option<Doubt>>,
    now_of: &dyn Fn(&str) -> Option<f64>,
) -> Vec<BoardValue> {
    let standing: BTreeSet<&str> = chosen.iter().map(String::as_str).collect();
    sensors
        .iter()
        .filter_map(|sensor| {
            let kind = *BOARD_KINDS.iter().find(|kind| **kind == sensor.kind)?;
            Some(BoardValue {
                id: sensor.id.clone(),
                kind,
                name: name_of(sensor, names),
                hardware: sensor.name.clone(),
                given: names
                    .get(&sensor.id)
                    .map(|given| given.trim().to_owned())
                    .unwrap_or_default(),
                pin: sensor.wiring.as_ref().map(|wiring| wiring.pin.clone()),
                divided: sensor.wiring.as_ref().is_some_and(|wiring| wiring.divided),
                value: now_of(&sensor.id),
                doubt: doubts.get(&sensor.id).copied().flatten(),
                chosen: standing.contains(sensor.id.as_str()),
            })
        })
        .collect()
}

/// The grid's tiles: the chosen values in the order of the choice.
pub(crate) fn tiles_of<'a>(values: &'a [BoardValue], chosen: &[String]) -> Vec<&'a BoardValue> {
    chosen
        .iter()
        .filter_map(|id| values.iter().find(|value| &value.id == id))
        .collect()
}

/// The choice after one box was ticked or cleared: the values in the order
/// of the list, and what the stored choice names that this machine does not
/// report kept behind them.
pub(crate) fn toggled_choice(
    chosen: &[String],
    id: &str,
    on: bool,
    sensors: &[&BoardValue],
    stored: Option<&[String]>,
) -> Vec<String> {
    let mut next: BTreeSet<&str> = chosen.iter().map(String::as_str).collect();
    if on {
        next.insert(id);
    } else {
        next.remove(id);
    }
    let present: BTreeSet<&str> = sensors.iter().map(|sensor| sensor.id.as_str()).collect();
    sensors
        .iter()
        .filter(|sensor| next.contains(sensor.id.as_str()))
        .map(|sensor| sensor.id.clone())
        .chain(
            stored
                .unwrap_or_default()
                .iter()
                .filter(|each| !present.contains(each.as_str()))
                .cloned(),
        )
        .collect()
}

/// The configuration with the choice stored, or taken away so that the
/// first choice stands. On the configuration itself, not on its written
/// form.
pub(crate) fn with_board_choice(config: &mut Config, chosen: Option<&[String]>) {
    config.sensors.overview = chosen.map(<[String]>::to_vec);
}

/// The configuration with a name given to a sensor, trimmed, or taken away
/// where it is blank.
pub(crate) fn with_sensor_name(config: &mut Config, id: &str, name: &str) {
    let given = name.trim();
    if given.is_empty() {
        config.sensors.names.remove(id);
    } else {
        config.sensors.names.insert(id.to_owned(), given.to_owned());
    }
}

/// The name in the system state's head: the board as its firmware names
/// it, then the chip.
pub(crate) fn board_title_of(
    maker: Option<&str>,
    product: Option<&str>,
    chip: Option<&ChipInfo>,
) -> Option<String> {
    let named = [maker, product]
        .iter()
        .map(|part| part.map_or("", str::trim))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let parts: Vec<&str> = [named.as_str(), chip.map_or("", |chip| chip.model.as_str())]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// The warmest reading of the whole layout and the sensor it belongs to
/// (`Warmest`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Warmest {
    pub(crate) name: String,
    pub(crate) value: f64,
}

/// The warmest measured temperature of the layout: a custom sensor is no
/// place; of the board's
/// temperatures only the chosen ones count where there is a choice to go
/// by (ADR-0159); a sensor goes by the name given to it.
pub(crate) fn warmest_of(
    sensors: &[SensorInfo],
    now: &[Option<f64>],
    chosen: Option<&BTreeSet<String>>,
    names: &BTreeMap<String, String>,
) -> Option<Warmest> {
    let mut warmest: Option<Warmest> = None;
    for (at, sensor) in sensors.iter().enumerate() {
        if sensor.kind != "temperature" || is_custom(&sensor.id) {
            continue;
        }
        if chosen.is_some_and(|chosen| !warmest_candidate(&sensor.id, chosen)) {
            continue;
        }
        let Some(value) = valid(now.get(at).copied().flatten()) else {
            continue;
        };
        if warmest.as_ref().is_none_or(|highest| value > highest.value) {
            warmest = Some(Warmest {
                name: name_of(sensor, names),
                value,
            });
        }
    }
    warmest
}

/// The board as the band draws it this cycle: every value with its mark,
/// the choice in force, and whether one is stored.
#[derive(Debug, Clone, Default)]
pub(crate) struct Board {
    pub(crate) values: Vec<BoardValue>,
    pub(crate) chosen: Vec<String>,
    /// Whether a choice is stored, rather than the window's first one.
    pub(crate) kept: bool,
    /// The stored choice, as stored.
    pub(crate) stored: Option<Vec<String>>,
}

impl Board {
    /// The board of the model's layout and hour: its sensors, their doubts,
    /// the choice and the values chosen.
    ///
    /// The inputs the board's table describes go by their names in the
    /// window's language.
    pub(crate) fn of(model: &Model, words: &dyn Words) -> Self {
        let renamed: Vec<SensorInfo> = model
            .sensors
            .iter()
            .map(|sensor| {
                if sensor.wiring.is_some() {
                    SensorInfo {
                        name: words.board_name(&sensor.name),
                        ..sensor.clone()
                    }
                } else {
                    sensor.clone()
                }
            })
            .collect();
        let sensors = board_sensors_of(&renamed);
        let place = |id: &str| model.sensors.iter().position(|sensor| sensor.id == id);
        let now_of =
            |id: &str| place(id).and_then(|at| valid(model.now.get(at).copied().flatten()));
        let hour_of = |id: &str| model.record.readings(id);
        let doubts: HashMap<String, Option<Doubt>> = sensors
            .iter()
            .map(|sensor| (sensor.id.clone(), doubt_of(sensor, &hour_of, &now_of)))
            .collect();
        let kept_choice = model
            .profiles
            .as_ref()
            .and_then(|profiles| profiles.chosen.overview.clone());
        let names = model
            .profiles
            .as_ref()
            .map(|profiles| profiles.chosen.names.clone())
            .unwrap_or_default();
        let first = first_choice_of(&sensors, &doubts);
        let chosen = chosen_of(kept_choice.as_deref(), &first, &sensors);
        let values = board_values_of(&sensors, &chosen, &names, &doubts, &now_of);
        Self {
            values,
            chosen,
            kept: kept_choice.is_some(),
            stored: kept_choice,
        }
    }

    /// The values the system state leaves out, which the hour's charts
    /// leave out as well (`barred`).
    pub(crate) fn barred(&self) -> BTreeSet<String> {
        self.values
            .iter()
            .filter(|value| !value.chosen)
            .map(|value| value.id.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    //! The board's values, and the warmest temperature.

    use super::*;

    const C: &str = "lpc/nct6779d";

    /// The readings a header is judged by, and what a
    /// fan's hour says about its header.
    #[test]
    fn a_fan_s_hour_says_no_fan_or_a_fan_that_stands() {
        assert_eq!(
            readings_of([Some(0.0), None, Some(f64::NAN), Some(0.0)], Some(5.0)),
            [0.0, 0.0, 5.0]
        );
        assert_eq!(readings_of([Some(0.0), None], None), [0.0]);
        assert_eq!(fan_doubt(&[0.0, 0.0, 640.0], &[100.0, 100.0, 100.0]), None);
        assert_eq!(
            fan_doubt(&[0.0, 0.0, 0.0], &[40.0, 55.0, 100.0]),
            Some("no_fan")
        );
        assert_eq!(fan_doubt(&[0.0, 0.0], &[40.0, 0.0]), Some("stands"));
        assert_eq!(fan_doubt(&[0.0, 0.0], &[]), Some("stands"));
        assert_eq!(fan_doubt(&[], &[100.0]), None);
    }

    fn sensor(id: &str, kind: &str) -> SensorInfo {
        named(id, kind, id)
    }

    fn named(id: &str, kind: &str, name: &str) -> SensorInfo {
        serde_json::from_value(serde_json::json!({ "id": id, "kind": kind, "name": name }))
            .expect("a sensor")
    }

    fn wired(mut sensor: SensorInfo, pin: &str, unconnected: bool, divided: bool) -> SensorInfo {
        sensor.wiring = Some(
            serde_json::from_value(
                serde_json::json!({ "pin": pin, "unconnected": unconnected, "divided": divided }),
            )
            .expect("a wiring"),
        );
        sensor
    }

    fn steady(value: f64) -> Vec<Option<f64>> {
        vec![Some(value); 60]
    }

    /// What a value's hour says of it, read
    /// from the record in place, is what it said read from a copy of the
    /// hour, as the board took one for every value each frame - and a copy
    /// with the one reading changed that makes the difference says
    /// something else.
    #[test]
    fn a_doubt_read_from_the_record_in_place_is_what_its_copy_says() {
        use crate::charts::history::{Copied, recorded};
        /// What the board says of each value, from one way of reading the
        /// hour.
        fn doubts<'a>(
            sensors: &[SensorInfo],
            hour_of: &dyn Fn(&str) -> Readings<'a>,
        ) -> Vec<Option<Doubt>> {
            sensors
                .iter()
                .map(|sensor| doubt_of(sensor, hour_of, &|_| None))
                .collect()
        }
        let ids = [
            format!("{C}/temp/0"),
            format!("{C}/temp/1"),
            format!("{C}/fan/1"),
            format!("{C}/fan/2"),
            format!("{C}/volt/3"),
            format!("{C}/temp/2"),
            format!("{C}/temp/3"),
            format!("{C}/pwm/1"),
        ];
        let kinds = [
            "temperature",
            "temperature",
            "speed",
            "speed",
            "voltage",
            "temperature",
            "temperature",
        ];
        let sensors: Vec<SensorInfo> = ids
            .iter()
            .zip(kinds)
            .map(|(id, kind)| sensor(id, kind))
            .collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        // An open input, a warm one, a fan that stands while it is driven,
        // one that turns, an unused input, one never read, one whose first
        // reading alone says a thermistor is on it, and the output of the
        // fan that stands.
        let record = recorded(&ids, 20, &|at, second| {
            let first = second == 0;
            let second = f64::from(second);
            match at {
                0 => Some(115.0 + second % 3.0),
                1 => Some(40.0 + second * 0.2),
                2 => Some(0.0),
                3 => Some(900.0 + second),
                4 => Some(0.05),
                5 => None,
                6 => Some(if first { 50.0 } else { 115.0 }),
                _ => Some(45.0),
            }
        });
        let copied = Copied::of(&record, &ids);
        let read = doubts(&sensors, &|id: &str| record.readings(id));
        assert_eq!(read, doubts(&sensors, &|id: &str| copied.readings(id)));
        assert_eq!(
            read,
            [
                Some("no_sensor"),
                None,
                Some("no_fan"),
                None,
                Some("unused"),
                Some("unread"),
                None,
            ]
        );
        let turned = copied.clone().with(ids[2], 7, Some(640.0));
        assert_eq!(doubts(&sensors, &|id: &str| turned.readings(id))[2], None);
    }

    fn doubt(
        sensor: &SensorInfo,
        hours: &[(&str, Vec<Option<f64>>)],
        now: Option<f64>,
    ) -> Option<Doubt> {
        let hour_of = |id: &str| {
            hours.iter().find(|(of, _)| *of == id).map_or_else(
                || Readings::given(&[], &[]),
                |(_, hour)| Readings::given(&[], hour),
            )
        };
        let id = sensor.id.clone();
        let now_of = move |of: &str| if of == id { now } else { None };
        doubt_of(sensor, &hour_of, &now_of)
    }

    fn some(values: &[f64]) -> Vec<Option<f64>> {
        values.iter().copied().map(Some).collect()
    }

    #[test]
    fn the_board_s_sensors_are_its_temperatures_fans_and_voltages_in_that_order() {
        let sensors = [
            sensor(&format!("{C}/volt/0"), "voltage"),
            sensor(&format!("{C}/fan/0"), "speed"),
            sensor(&format!("{C}/temp/1"), "temperature"),
            sensor(&format!("{C}/pwm/0"), "load"),
            sensor("cpu/0/temp/package", "temperature"),
            sensor("acpi/asus/fan/cpu", "speed"),
            sensor("acpi/asus/mode", "load"),
        ];
        let ids: Vec<&str> = board_sensors_of(&sensors)
            .iter()
            .map(|sensor| sensor.id.as_str())
            .collect();
        assert_eq!(
            ids,
            [
                format!("{C}/temp/1"),
                format!("{C}/fan/0"),
                "acpi/asus/fan/cpu".to_owned(),
                format!("{C}/volt/0"),
            ]
        );
        assert_eq!(output_of(&format!("{C}/fan/3")), Some(format!("{C}/pwm/3")));
        assert_eq!(output_of("gpu/nvidia/0/fan/0"), None);
        assert_eq!(output_of("acpi/asus/fan/cpu"), None);
    }

    #[test]
    fn what_cannot_be_right_as_the_test_machine_s_hour_showed_it() {
        let systin = sensor(&format!("{C}/temp/0"), "temperature");
        let cputin = sensor(&format!("{C}/temp/1"), "temperature");
        assert_eq!(
            doubt(
                &systin,
                &[(&systin.id, some(&[121.0, 117.0, 113.0, 110.0, 112.0]))],
                None
            ),
            Some("no_sensor")
        );
        assert_eq!(
            doubt(
                &systin,
                &[(&systin.id, some(&[36.0, 19.0, 7.0, 2.0, 10.0]))],
                None
            ),
            Some("no_sensor")
        );
        assert_eq!(
            doubt(
                &cputin,
                &[(&cputin.id, some(&[30.5, 38.0, 44.0, 52.5, 44.0]))],
                None
            ),
            None
        );
        assert_eq!(
            doubt(&cputin, &[(&cputin.id, some(&[85.0, 101.0, 99.0]))], None),
            None
        );
        // By this cycle alone where no hour is kept.
        assert_eq!(doubt(&systin, &[], Some(114.0)), Some("no_sensor"));
        assert_eq!(doubt(&systin, &[], None), None);

        let fan = sensor(&format!("{C}/fan/2"), "speed");
        let pwm = format!("{C}/pwm/2");
        assert_eq!(
            doubt(&fan, &[(&fan.id, steady(0.0)), (&pwm, steady(100.0))], None),
            Some("no_fan")
        );
        assert_eq!(
            doubt(&fan, &[(&fan.id, steady(0.0)), (&pwm, steady(0.0))], None),
            Some("stands")
        );
        assert_eq!(doubt(&fan, &[(&fan.id, steady(0.0))], None), Some("stands"));
        assert_eq!(
            doubt(&fan, &[(&fan.id, some(&[912.0, 1400.0]))], None),
            None
        );

        let fan4 = sensor(&format!("{C}/fan/3"), "speed");
        assert_eq!(
            doubt(&fan4, &[(&fan4.id, vec![None, None, None])], None),
            Some("unread")
        );
        assert_eq!(doubt(&fan4, &[], None), None);
        assert_eq!(
            doubt(&fan4, &[(&fan4.id, vec![None, None])], Some(877.0)),
            None
        );

        let pin = sensor(&format!("{C}/volt/12"), "voltage");
        assert_eq!(
            doubt(&pin, &[(&pin.id, some(&[0.112, 0.144, 0.136]))], None),
            Some("unused")
        );
    }

    #[test]
    fn what_the_board_s_table_has_unconnected_is_marked_whatever_it_reads() {
        let vin1 = wired(
            named(&format!("{C}/volt/1"), "voltage", "VIN1"),
            "VIN1",
            true,
            false,
        );
        assert_eq!(
            doubt(&vin1, &[(&vin1.id, some(&[1.016, 1.02]))], None),
            Some("unconnected")
        );
        assert_eq!(doubt(&vin1, &[], None), Some("unconnected"));
        let vcore = wired(
            named(&format!("{C}/volt/0"), "voltage", "Vcore"),
            "CPUVC",
            false,
            false,
        );
        let twelve = wired(
            named(&format!("{C}/volt/4"), "voltage", "+12V"),
            "VIN0",
            false,
            true,
        );
        let sensors = [&vcore, &vin1, &twelve];
        let doubts: HashMap<String, Option<Doubt>> = sensors
            .iter()
            .map(|sensor| {
                (
                    sensor.id.clone(),
                    doubt(sensor, &[(&sensor.id, some(&[1.05]))], None),
                )
            })
            .collect();
        let first = first_choice_of(&sensors, &doubts);
        assert_eq!(first, [vcore.id.clone(), twelve.id.clone()]);
        assert_eq!(
            chosen_of(Some(std::slice::from_ref(&vin1.id)), &first, &sensors).as_slice(),
            std::slice::from_ref(&vin1.id)
        );
    }

    #[test]
    fn the_choice_is_the_first_or_the_stored_one() {
        let sensors = [
            sensor(&format!("{C}/temp/0"), "temperature"),
            sensor(&format!("{C}/temp/1"), "temperature"),
            sensor(&format!("{C}/temp/fan0"), "temperature"),
            sensor(&format!("{C}/fan/0"), "speed"),
            sensor(&format!("{C}/volt/0"), "voltage"),
        ];
        let all: Vec<&SensorInfo> = sensors.iter().collect();
        let doubts = HashMap::from([(format!("{C}/temp/0"), Some("no_sensor"))]);
        assert_eq!(
            first_choice_of(&all, &doubts),
            [
                format!("{C}/temp/1"),
                format!("{C}/fan/0"),
                format!("{C}/volt/0")
            ]
        );
        let first = vec![format!("{C}/temp/1")];
        assert_eq!(chosen_of(None, &first, &all), first);
        assert_eq!(chosen_of(Some(&[]), &first, &all), Vec::<String>::new());
        assert_eq!(
            chosen_of(
                Some(&[
                    format!("{C}/volt/0"),
                    format!("{C}/temp/9"),
                    format!("{C}/temp/0")
                ]),
                &first,
                &all
            ),
            [format!("{C}/volt/0"), format!("{C}/temp/0")]
        );
        let cputin = named(&format!("{C}/temp/1"), "temperature", "CPUTIN");
        let mut names = BTreeMap::from([(cputin.id.clone(), "CPU-Sockel".to_owned())]);
        assert_eq!(name_of(&cputin, &names), "CPU-Sockel");
        names.insert(cputin.id.clone(), "  ".to_owned());
        assert_eq!(name_of(&cputin, &names), "CPUTIN");
        let chosen = BTreeSet::from([format!("{C}/temp/1")]);
        assert!(warmest_candidate(&format!("{C}/temp/1"), &chosen));
        assert!(!warmest_candidate(&format!("{C}/temp/0"), &chosen));
        assert!(warmest_candidate("cpu/0/temp/package", &chosen));
    }

    #[test]
    fn a_change_of_the_choice_puts_a_value_among_its_kind_and_keeps_what_is_not_here() {
        let value = |id: &str| BoardValue {
            id: id.to_owned(),
            kind: "temperature",
            name: id.to_owned(),
            hardware: id.to_owned(),
            given: String::new(),
            pin: None,
            divided: false,
            value: None,
            doubt: None,
            chosen: false,
        };
        let values = [value("a"), value("b"), value("c")];
        let list: Vec<&BoardValue> = values.iter().collect();
        let chosen = vec!["c".to_owned()];
        assert_eq!(toggled_choice(&chosen, "a", true, &list, None), ["a", "c"]);
        assert_eq!(
            toggled_choice(&chosen, "c", false, &list, None),
            Vec::<String>::new()
        );
        let stored = ["c".to_owned(), "gone".to_owned()];
        assert_eq!(
            toggled_choice(&chosen, "b", true, &list, Some(&stored)),
            ["b", "c", "gone"]
        );

        let mut config = Config::default();
        with_board_choice(&mut config, Some(&["a".to_owned()]));
        assert_eq!(config.sensors.overview, Some(vec!["a".to_owned()]));
        with_board_choice(&mut config, None);
        assert_eq!(config.sensors.overview, None);
        with_sensor_name(&mut config, "a", "  Sockel ");
        assert_eq!(
            config.sensors.names.get("a").map(String::as_str),
            Some("Sockel")
        );
        with_sensor_name(&mut config, "a", " ");
        assert!(config.sensors.names.is_empty());
        // Left out of the document, as before.
        let written = serde_json::to_value(&config).expect("written");
        assert!(written.get("sensors").is_none(), "{written}");
    }

    #[test]
    fn the_head_names_the_board_then_the_chip() {
        let chip: ChipInfo = serde_json::from_value(serde_json::json!({
            "model": "NCT6779D", "prefix": "lpc/nct6779d", "writable": true, "trust": "read-verified"
        }))
        .expect("a chip");
        assert_eq!(
            board_title_of(
                Some("ASUSTeK COMPUTER INC."),
                Some("P8Z77-I DELUXE"),
                Some(&chip)
            )
            .as_deref(),
            Some("ASUSTeK COMPUTER INC. P8Z77-I DELUXE · NCT6779D")
        );
        assert_eq!(
            board_title_of(Some(" "), None, Some(&chip)).as_deref(),
            Some("NCT6779D")
        );
        assert_eq!(board_title_of(None, None, None), None);
    }

    #[test]
    fn the_warmest_is_a_measured_temperature_and_a_chosen_board_one() {
        let sensors = [
            sensor(&format!("{C}/temp/0"), "temperature"),
            sensor("cpu/0/temp/package", "temperature"),
            sensor("custom/avg", "temperature"),
            sensor("fan", "speed"),
        ];
        let now = [Some(121.0), Some(71.0), Some(99.0), Some(2400.0)];
        let names = BTreeMap::new();
        assert_eq!(
            warmest_of(&sensors, &now, None, &names).map(|warm| warm.value),
            Some(121.0)
        );
        let chosen = BTreeSet::new();
        assert_eq!(
            warmest_of(&sensors, &now, Some(&chosen), &names).map(|warm| warm.value),
            Some(71.0)
        );
        assert_eq!(warmest_of(&sensors, &[None; 4], None, &names), None);
        assert_eq!(warmest_of(&[], &[], None, &names), None);
    }
}

#[cfg(test)]
mod cases {
    //! The cases the tests above do not hold.

    use super::*;

    const C: &str = "lpc/nct6779d";

    fn named(id: &str, kind: &str, name: &str) -> SensorInfo {
        serde_json::from_value(serde_json::json!({ "id": id, "kind": kind, "name": name }))
            .expect("a sensor")
    }

    fn wired(sensor: SensorInfo, wiring: serde_json::Value) -> SensorInfo {
        SensorInfo {
            wiring: Some(serde_json::from_value(wiring).expect("a wiring")),
            ..sensor
        }
    }

    fn some(values: &[f64]) -> Vec<Option<f64>> {
        values.iter().copied().map(Some).collect()
    }

    /// `doubt_of` over an hour of the sensor's own and nothing this cycle.
    fn doubt(sensor: &SensorInfo, hour: &[Option<f64>]) -> Option<Doubt> {
        let id = sensor.id.clone();
        let hour_of = move |of: &str| {
            if of == id {
                Readings::given(&[], hour)
            } else {
                Readings::given(&[], &[])
            }
        };
        doubt_of(sensor, &hour_of, &|_| None)
    }

    /// The sensors of "what the system state and its list are handed".
    fn handed() -> Vec<SensorInfo> {
        vec![
            named(&format!("{C}/temp/0"), "temperature", "SYSTIN"),
            named(&format!("{C}/temp/1"), "temperature", "CPUTIN"),
            named(&format!("{C}/fan/0"), "speed", "Fan 1"),
            named(&format!("{C}/volt/0"), "voltage", "Voltage 0"),
        ]
    }

    /// Their readings this cycle: two of the four read.
    fn handed_now(id: &str) -> Option<f64> {
        if id == format!("{C}/temp/1") {
            Some(41.5)
        } else if id == format!("{C}/fan/0") {
            Some(912.0)
        } else {
            None
        }
    }

    /// "are a notebook's fans alone on a machine without a board chip".
    #[test]
    fn are_a_notebook_s_fans_alone_on_a_machine_without_a_board_chip() {
        let sensors = [
            named("cpu/0/temp/package", "temperature", "CPU Package"),
            named("acpi/asus/fan/cpu", "speed", "CPU Fan"),
        ];
        let ids: Vec<&str> = board_sensors_of(&sensors)
            .iter()
            .map(|sensor| sensor.id.as_str())
            .collect();
        assert_eq!(ids, ["acpi/asus/fan/cpu"]);
    }

    /// "pair a notebook's fan with no output: it stands at nought, it is
    /// never empty".
    #[test]
    fn pair_a_notebook_s_fan_with_no_output_it_stands_at_nought_it_is_never_empty() {
        let fan = named("acpi/asus/fan/cpu", "speed", "CPU Fan");
        assert_eq!(output_of(&fan.id), None);
        assert_eq!(doubt(&fan, &[Some(0.0); 60]), Some("stands"));
        assert_eq!(doubt(&fan, &some(&[3500.0, 3600.0, 3600.0])), None);
    }

    /// "marks an input that gave no value in the whole hour, not one with
    /// no hour yet": and the first choice leaves it out.
    #[test]
    fn marks_an_input_that_gave_no_value_in_the_whole_hour_not_one_with_no_hour_yet() {
        let fan4 = named(&format!("{C}/fan/3"), "speed", "Fan 4");
        let switched_off = [None, None, None];
        assert_eq!(doubt(&fan4, &switched_off), Some("unread"));
        assert_eq!(doubt(&fan4, &[]), None);
        let doubts = HashMap::from([(fan4.id.clone(), doubt(&fan4, &switched_off))]);
        assert_eq!(first_choice_of(&[&fan4], &doubts), Vec::<String>::new());
    }

    /// "takes precedence over the doubts the readings give".
    #[test]
    fn takes_precedence_over_the_doubts_the_readings_give() {
        let vin1 = wired(
            named(&format!("{C}/volt/1"), "voltage", "VIN1"),
            serde_json::json!({ "pin": "VIN1", "unconnected": true }),
        );
        assert_eq!(
            doubt(&vin1, &some(&[0.112, 0.144, 0.136])),
            Some("unconnected")
        );
        let auxtin = wired(
            named(&format!("{C}/temp/4"), "temperature", "AUXTIN1"),
            serde_json::json!({ "pin": "AUXTIN1", "unconnected": true }),
        );
        assert_eq!(
            doubt(&auxtin, &some(&[121.0, 117.0, 113.0])),
            Some("unconnected")
        );
    }

    /// "leaves an input the table names and connects to the readings".
    #[test]
    fn leaves_an_input_the_table_names_and_connects_to_the_readings() {
        let vcore = wired(
            named(&format!("{C}/volt/0"), "voltage", "Vcore"),
            serde_json::json!({ "pin": "CPUVC" }),
        );
        assert_eq!(doubt(&vcore, &some(&[0.96, 1.18])), None);
        assert_eq!(doubt(&vcore, &some(&[0.112, 0.144])), Some("unused"));
        let explicit = wired(
            vcore,
            serde_json::json!({ "pin": "CPUVC", "unconnected": false, "divided": true }),
        );
        assert_eq!(doubt(&explicit, &some(&[0.96, 1.18])), None);
    }

    /// "list every value with its name, its reading, its mark and whether
    /// it is chosen".
    #[test]
    fn list_every_value_with_its_name_its_reading_its_mark_and_whether_it_is_chosen() {
        let sensors = handed();
        let all: Vec<&SensorInfo> = sensors.iter().collect();
        let doubts = HashMap::from([(format!("{C}/temp/0"), Some("no_sensor"))]);
        let names = BTreeMap::from([(format!("{C}/temp/1"), " CPU-Sockel ".to_owned())]);
        let values = board_values_of(
            &all,
            &[format!("{C}/fan/0"), format!("{C}/temp/1")],
            &names,
            &doubts,
            &handed_now,
        );
        let ids = [
            format!("{C}/temp/0"),
            format!("{C}/temp/1"),
            format!("{C}/fan/0"),
            format!("{C}/volt/0"),
        ];
        assert_eq!(
            values
                .iter()
                .map(|value| (
                    value.id.as_str(),
                    value.name.as_str(),
                    value.given.as_str(),
                    value.chosen
                ))
                .collect::<Vec<_>>(),
            [
                (ids[0].as_str(), "SYSTIN", "", false),
                (ids[1].as_str(), "CPU-Sockel", "CPU-Sockel", true),
                (ids[2].as_str(), "Fan 1", "", true),
                (ids[3].as_str(), "Voltage 0", "", false),
            ]
        );
        assert_eq!(values[0].doubt, Some("no_sensor"));
        assert_eq!(values[1].hardware, "CPUTIN");
        assert_eq!(values[1].value, Some(41.5));
        assert_eq!(values[3].value, None);
        // Nothing of a board table where the service sent none.
        assert!(
            values
                .iter()
                .all(|value| value.pin.is_none() && !value.divided)
        );
    }

    /// "hand on the pin and the divider the board's table names".
    #[test]
    fn hand_on_the_pin_and_the_divider_the_board_s_table_names() {
        let table = [
            wired(
                named(&format!("{C}/volt/0"), "voltage", "Vcore"),
                serde_json::json!({ "pin": "CPUVC" }),
            ),
            wired(
                named(&format!("{C}/volt/4"), "voltage", "+12 V"),
                serde_json::json!({ "pin": "VIN0", "divided": true }),
            ),
        ];
        let all: Vec<&SensorInfo> = table.iter().collect();
        let values = board_values_of(&all, &[], &BTreeMap::new(), &HashMap::new(), &|_| None);
        assert_eq!(
            values
                .iter()
                .map(|value| (value.hardware.as_str(), value.pin.as_deref(), value.divided))
                .collect::<Vec<_>>(),
            [
                ("Vcore", Some("CPUVC"), false),
                ("+12 V", Some("VIN0"), true)
            ]
        );
    }

    /// "put the tiles in the order of the choice, without what has no
    /// value behind it".
    #[test]
    fn put_the_tiles_in_the_order_of_the_choice_without_what_has_no_value_behind_it() {
        let sensors = handed();
        let all: Vec<&SensorInfo> = sensors.iter().collect();
        let doubts = HashMap::from([(format!("{C}/temp/0"), Some("no_sensor"))]);
        let values = board_values_of(&all, &[], &BTreeMap::new(), &doubts, &handed_now);
        let order = [
            format!("{C}/fan/0"),
            format!("{C}/temp/9"),
            format!("{C}/temp/1"),
        ];
        assert_eq!(
            tiles_of(&values, &order)
                .iter()
                .map(|value| value.id.as_str())
                .collect::<Vec<_>>(),
            [format!("{C}/fan/0"), format!("{C}/temp/1")]
        );
    }

    /// "is stored in the configuration and nothing else, and taken away
    /// again": the custom sensors kept beside it, the rest of the document
    /// untouched, and an empty choice stored as an empty list, which is
    /// not the same as none.
    #[test]
    fn is_stored_in_the_configuration_and_nothing_else_and_taken_away_again() {
        let custom = serde_json::json!({
            "type": "time_average", "id": "avg", "name": "Mittel",
            "sensor": format!("{C}/temp/1"), "window_s": 30,
        });
        let mut config = Config::default();
        config.general.cycle_ms = 1000;
        config
            .sensors
            .custom
            .push(serde_json::from_value(custom).expect("a custom sensor"));
        let without_sensors = |document: &Config| {
            let mut rest = document.clone();
            rest.sensors = hwcockpit_config::Sensors::default();
            rest
        };
        let mut chosen = config.clone();
        with_board_choice(&mut chosen, Some(&[format!("{C}/temp/1")]));
        let written = serde_json::to_value(&chosen).expect("written");
        assert_eq!(
            written["sensors"]["overview"],
            serde_json::json!([format!("{C}/temp/1")])
        );
        assert_eq!(chosen.sensors.custom, config.sensors.custom);
        assert_eq!(without_sensors(&chosen), without_sensors(&config));

        let mut empty = config.clone();
        with_board_choice(&mut empty, Some(&[]));
        let written = serde_json::to_value(&empty).expect("written");
        assert_eq!(written["sensors"]["overview"], serde_json::json!([]));

        with_board_choice(&mut chosen, None);
        let written = serde_json::to_value(&chosen).expect("written");
        assert!(written["sensors"].get("overview").is_none());
        assert_eq!(chosen.sensors.custom, config.sensors.custom);
    }
}
