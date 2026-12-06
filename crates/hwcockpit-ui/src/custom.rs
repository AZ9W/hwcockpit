// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Custom sensors (ADR-0022), as logic rather than as drawing.
//!
//! A custom sensor is a temperature worked out from other temperatures: a
//! time average (F-021), a mix (F-022) or an offset (F-024). The service
//! computes them every cycle and lists them in the layout after the
//! hardware's own sensors. What is left for the window is editing them, in
//! the curve editor's draft (`curves/editor.rs`), and these are the rules the
//! draft is edited by, written once so that the list, the form and a curve's
//! source picker cannot come to disagree.
//!
//! **The section of the document** is the configuration's own `Sensors`,
//! which the configuration writes without an empty list
//! (`skip_serializing_if`), so a draft with an empty list compares equal to
//! the stored one; setting the list is `Curves::with_custom`.
//!
//! An issue the service raised is said in the window's language (`issue_said`),
//! in the service's English where this build has no sentence for it.

use std::collections::{BTreeMap, BTreeSet};

use hwcockpit_config::{Config, CurveDef, CustomSensor, Issue, MixOperation, SensorOffset};

use crate::words::issues::issue_said;
use crate::words::locale::Locale;

/// Most custom sensors one configuration may hold (`MAX_CUSTOM_SENSORS`).
pub(crate) const MAX_CUSTOM_SENSORS: usize = hwcockpit_config::MAX_CUSTOM_SENSORS;

/// Most sensors one mix may combine (`MAX_SENSOR_INPUTS`, the bound of a
/// mix curve).
pub(crate) const MAX_SENSOR_INPUTS: usize = crate::curves::MAX_MIX_INPUTS;

/// Fewest sensors a mix needs to be a mix.
pub(crate) const MIN_SENSOR_INPUTS: usize = 2;

/// Shortest and longest window of a time average, in seconds.
pub(crate) const MIN_WINDOW_S: f64 = 1.0;
pub(crate) const MAX_WINDOW_S: f64 = 3600.0;

/// Largest shift an offset sensor may apply, in kelvin either way.
pub(crate) const MAX_OFFSET_CELSIUS: f64 = 50.0;

/// Largest factor an offset sensor may apply; it must be above nought too.
pub(crate) const MAX_SENSOR_FACTOR: f64 = 10.0;

/// Longest name, in characters (`MAX_NAME`).
pub(crate) const MAX_SENSOR_NAME: usize = 64;

/// The window a new time average starts with: ten seconds take the edge off
/// a processor that jumps with every burst of load without making a fan
/// answer a real rise a minute late.
pub(crate) const DEFAULT_WINDOW_S: f32 = 10.0;

/// The three kinds, in the order the design names them (`CUSTOM_TYPES`).
pub(crate) const CUSTOM_TYPES: [&str; 3] = ["time_average", "mix", "offset"];

/// The kind of a sensor, as the document writes it.
pub(crate) fn kind_of(sensor: &CustomSensor) -> &'static str {
    match sensor {
        CustomSensor::TimeAverage { .. } => "time_average",
        CustomSensor::Mix { .. } => "mix",
        CustomSensor::Offset { .. } => "offset",
    }
}

/// Whether `from` is computed from `target`, directly or through others
/// (`feeds_on`). Walked through the custom sensors only - hardware is
/// computed from nothing -, and every sensor once, so that a document that
/// already has a loop in it does not send this round it for ever.
pub(crate) fn feeds_on(all: &[CustomSensor], from: &str, target: &str) -> bool {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut waiting = vec![from];
    while let Some(next) = waiting.pop() {
        if !seen.insert(next) {
            continue;
        }
        let Some(sensor) = all.iter().find(|each| each.id() == next) else {
            continue;
        };
        for input in sensor.inputs() {
            if input == target {
                return true;
            }
            waiting.push(input);
        }
    }
    false
}

/// Whether taking `candidate` in as an input of `sensor` would close a loop
/// (`closes_loop`): itself, or anything already computed from it. The service
/// refuses a loop outright (ADR-0022), so it is never offered.
pub(crate) fn closes_loop(all: &[CustomSensor], sensor: &str, candidate: &str) -> bool {
    candidate == sensor || feeds_on(all, candidate, sensor)
}

/// What reads a custom sensor (`Users`): the curves that follow it and the
/// other custom sensors computed from it.
#[derive(Debug, Default)]
pub(crate) struct Users<'a> {
    pub(crate) curves: Vec<&'a CurveDef>,
    pub(crate) sensors: Vec<&'a CustomSensor>,
}

/// Everything in a document that reads that sensor - the reason
/// it cannot simply be taken out: a curve following one that is gone is a
/// document the service refuses.
pub(crate) fn users_of<'a>(config: &'a Config, id: &str) -> Users<'a> {
    Users {
        curves: config
            .curves
            .iter()
            .filter(|curve| curve.sensor() == Some(id))
            .collect(),
        sensors: config
            .sensors
            .custom
            .iter()
            .filter(|sensor| sensor.id() != id && sensor.inputs().contains(&id))
            .collect(),
    }
}

/// The offset that claims nothing: nought kelvin.
fn no_shift() -> SensorOffset {
    SensorOffset::Absolute { celsius: 0.0 }
}

/// A custom sensor of that kind with values somebody can work from
/// (`blank_sensor`): `temperatures` are what it may start out reading, best
/// first; with none the input is left empty, for the service to name. A mix
/// starts with two, the fewest it can be stored with.
pub(crate) fn blank_sensor(
    kind: &str,
    id: &str,
    name: &str,
    temperatures: &[String],
) -> CustomSensor {
    let first = temperatures.first().cloned().unwrap_or_default();
    let (id, name) = (id.to_owned(), name.to_owned());
    match kind {
        "mix" => CustomSensor::Mix {
            id,
            name,
            operation: MixOperation::Max,
            sensors: temperatures
                .iter()
                .take(MIN_SENSOR_INPUTS)
                .cloned()
                .collect(),
        },
        "offset" => CustomSensor::Offset {
            id,
            name,
            sensor: first,
            offset: no_shift(),
        },
        _ => CustomSensor::TimeAverage {
            id,
            name,
            sensor: first,
            window_s: DEFAULT_WINDOW_S,
        },
    }
}

/// The same sensor read as another kind: identifier and name stay, what it
/// reads carries across - the one input of an average or an offset becomes a
/// mix's first, a mix's first the one of the others - and the numbers start
/// on the kind's own defaults. Nothing for the kind it already is.
pub(crate) fn retyped_sensor(
    from: &CustomSensor,
    into: &str,
    fallback: Option<&str>,
) -> Option<CustomSensor> {
    if kind_of(from) == into {
        return None;
    }
    let (id, name) = (from.id().to_owned(), from.name().to_owned());
    let inputs: Vec<String> = from
        .inputs()
        .into_iter()
        .filter(|input| !input.is_empty())
        .map(str::to_owned)
        .collect();
    let first = inputs
        .first()
        .cloned()
        .or_else(|| fallback.map(str::to_owned))
        .unwrap_or_default();
    Some(match into {
        // One input, where there was one: which second one is the question
        // the kind was changed to answer.
        "mix" => CustomSensor::Mix {
            id,
            name,
            operation: MixOperation::Max,
            sensors: if !inputs.is_empty() {
                inputs
            } else if first.is_empty() {
                Vec::new()
            } else {
                vec![first]
            },
        },
        "offset" => CustomSensor::Offset {
            id,
            name,
            sensor: first,
            offset: no_shift(),
        },
        _ => CustomSensor::TimeAverage {
            id,
            name,
            sensor: first,
            window_s: DEFAULT_WINDOW_S,
        },
    })
}

/// A window the service accepts, as near to the one typed as there is
/// (`bounded_window`).
pub(crate) fn bounded_window(seconds: f64) -> f64 {
    seconds.clamp(MIN_WINDOW_S, MAX_WINDOW_S)
}

/// An offset the service accepts, or nothing for one it never could
/// (`bounded_offset`): a shift past fifty kelvin is brought back to fifty, a
/// factor past ten to ten, and a factor of nought or below - every
/// temperature nought - is refused.
pub(crate) fn bounded_offset(offset: SensorOffset) -> Option<SensorOffset> {
    match offset {
        SensorOffset::Absolute { celsius } => {
            let limit = stored(MAX_OFFSET_CELSIUS);
            Some(SensorOffset::Absolute {
                celsius: celsius.clamp(-limit, limit),
            })
        }
        SensorOffset::Proportional { factor } => {
            let most = stored(MAX_SENSOR_FACTOR);
            (factor > 0.0).then(|| SensorOffset::Proportional {
                factor: factor.min(most),
            })
        }
    }
}

/// A bound as the configuration stores its numbers.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a bound of a few dozen, stored as the configuration's f32"
)]
pub(crate) fn stored(value: f64) -> f32 {
    value as f32
}
/// One thing the service said about one custom sensor (`SensorIssue`):
/// where in it, as the service wrote it after the index - `name`,
/// `window_s`, `sensors[1]`, empty for the sensor as a whole -, and what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SensorIssue {
    pub(crate) at: String,
    pub(crate) message: String,
}

/// The issues of a refused document by the custom sensor they are about
/// (`sensor_issues`): the service names a sensor by its position in what
/// was sent, which is turned into its identifier at once, through `sent`;
/// what it said, in `locale`'s language.
pub(crate) fn sensor_issues(
    issues: &[Issue],
    sent: &[CustomSensor],
    locale: &Locale,
) -> BTreeMap<String, Vec<SensorIssue>> {
    let mut found: BTreeMap<String, Vec<SensorIssue>> = BTreeMap::new();
    for issue in issues {
        let Some(rest) = issue.path.strip_prefix("sensors.custom[") else {
            continue;
        };
        let Some((index, after)) = rest.split_once(']') else {
            continue;
        };
        let Some(sensor) = index
            .parse::<usize>()
            .ok()
            .filter(|_| index.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|index| sent.get(index))
        else {
            continue;
        };
        let at = after.strip_prefix('.').unwrap_or(after);
        found
            .entry(sensor.id().to_owned())
            .or_default()
            .push(SensorIssue {
                at: at.to_owned(),
                message: issue_said(issue, locale),
            });
    }
    found
}

/// What the service said about the list rather than one sensor in it
/// (`list_issues`), by the path and not the words, in `locale`'s language.
pub(crate) fn list_issues(issues: &[Issue], locale: &Locale) -> Vec<String> {
    issues
        .iter()
        .filter(|issue| issue.path == "sensors.custom" || issue.path == "sensors")
        .map(|issue| issue_said(issue, locale))
        .collect()
}

/// A custom sensor's value as the window works it out (`ComputedHere`,
/// ADR-0111): the temperature in °C, and whether a time average in the
/// chain had no record of its input and took the current reading instead.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ComputedHere {
    pub(crate) value: f64,
    pub(crate) unaveraged: bool,
}

/// What a custom sensor would read now, worked out in the window from its
/// inputs (`computed_here`, ADR-0111), for one the service does not compute
/// yet - one only the draft holds. The engine's arithmetic, rule for rule
/// (`crates/hwcockpit-engine/src/custom.rs`): a mix all or nothing, then the
/// highest, the lowest, the mean, the sum or the first less the others; an
/// offset added or multiplied; a time average the mean of the readings the
/// window holds of its input in the window, or its current reading where it
/// holds none, said by `unaveraged`. An input is read through `read` first,
/// and worked out here in turn where that has nothing for a custom sensor;
/// a loop has no value.
pub(crate) fn computed_here(
    id: &str,
    all: &[CustomSensor],
    read: &dyn Fn(&str) -> Option<f64>,
    recent: &dyn Fn(&str, f64) -> Vec<f64>,
) -> Option<ComputedHere> {
    computed_inside(id, all, read, recent, &BTreeSet::new())
}

fn computed_inside(
    id: &str,
    all: &[CustomSensor],
    read: &dyn Fn(&str) -> Option<f64>,
    recent: &dyn Fn(&str, f64) -> Vec<f64>,
    seen: &BTreeSet<String>,
) -> Option<ComputedHere> {
    let sensor = all.iter().find(|each| each.id() == id)?;
    if seen.contains(id) {
        return None;
    }
    let mut inside = seen.clone();
    inside.insert(id.to_owned());
    let input = |of: &str| -> Option<ComputedHere> {
        match read(of).filter(|value| value.is_finite()) {
            Some(value) => Some(ComputedHere {
                value,
                unaveraged: false,
            }),
            None if hwcockpit_config::is_custom(of) => {
                computed_inside(of, all, read, recent, &inside)
            }
            None => None,
        }
    };
    match sensor {
        CustomSensor::Offset { sensor, offset, .. } => {
            let from = input(sensor)?;
            let value = match offset {
                SensorOffset::Absolute { celsius } => from.value + f64::from(*celsius),
                SensorOffset::Proportional { factor } => from.value * f64::from(*factor),
            };
            Some(ComputedHere {
                value,
                unaveraged: from.unaveraged,
            })
        }
        CustomSensor::Mix {
            operation, sensors, ..
        } => {
            let values: Vec<ComputedHere> = sensors
                .iter()
                .map(|each| input(each))
                .collect::<Option<Vec<_>>>()?;
            let (first, rest) = values.split_first()?;
            let others: Vec<f64> = rest.iter().map(|each| each.value).collect();
            let every: Vec<f64> = values.iter().map(|each| each.value).collect();
            Some(ComputedHere {
                value: combined(*operation, first.value, &others, &every),
                unaveraged: values.iter().any(|each| each.unaveraged),
            })
        }
        CustomSensor::TimeAverage {
            sensor, window_s, ..
        } => {
            let now = input(sensor)?;
            // Only a measured input has a record; one worked out here has none.
            let kept = if read(sensor).is_some() {
                recent(sensor, f64::from(*window_s))
            } else {
                Vec::new()
            };
            if kept.is_empty() {
                return Some(ComputedHere {
                    value: now.value,
                    unaveraged: true,
                });
            }
            #[expect(clippy::cast_precision_loss, reason = "a window's readings")]
            let count = kept.len() as f64;
            Some(ComputedHere {
                value: kept.iter().sum::<f64>() / count,
                unaveraged: now.unaveraged,
            })
        }
    }
}

/// The five ways a mix combines, as `mix` in `custom.rs` of the engine
/// writes them (`combined`).
fn combined(operation: MixOperation, first: f64, rest: &[f64], every: &[f64]) -> f64 {
    #[expect(clippy::cast_precision_loss, reason = "a few inputs")]
    let count = every.len() as f64;
    match operation {
        MixOperation::Max => rest.iter().copied().fold(first, f64::max),
        MixOperation::Min => rest.iter().copied().fold(first, f64::min),
        MixOperation::Average => every.iter().sum::<f64>() / count,
        MixOperation::Sum => every.iter().sum(),
        MixOperation::Subtract => rest.iter().fold(first, |left, right| left - right),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn an_average(id: &str, sensor: &str, window_s: f32) -> CustomSensor {
        CustomSensor::TimeAverage {
            id: id.to_owned(),
            name: id.to_owned(),
            sensor: sensor.to_owned(),
            window_s,
        }
    }

    fn a_mix(id: &str, sensors: &[&str]) -> CustomSensor {
        CustomSensor::Mix {
            id: id.to_owned(),
            name: id.to_owned(),
            operation: MixOperation::Max,
            sensors: sensors.iter().map(|each| (*each).to_owned()).collect(),
        }
    }

    fn an_offset(id: &str, sensor: &str, celsius: f32) -> CustomSensor {
        CustomSensor::Offset {
            id: id.to_owned(),
            name: id.to_owned(),
            sensor: sensor.to_owned(),
            offset: SensorOffset::Absolute { celsius },
        }
    }

    fn issue(path: &str, message: &str) -> Issue {
        serde_json::from_value(serde_json::json!({ "path": path, "message": message }))
            .expect("an issue")
    }

    /// The German locale, in which an issue without a code of this build's
    /// stays in the service's words.
    fn de() -> Locale {
        Locale::restore(Some("de"), None, "de-DE")
    }

    /// One sensor feeds on another directly, through a chain, never the other
    /// way round, never through hardware, and a document with a loop in it
    /// comes back.
    #[test]
    fn a_sensor_feeds_on_what_it_reads() {
        let chain = [
            an_average("custom/a", "lpc/temp/0", 10.0),
            an_offset("custom/b", "custom/a", 0.0),
            a_mix("custom/c", &["custom/b", "lpc/temp/1"]),
        ];
        assert!(feeds_on(&chain, "custom/b", "custom/a"));
        assert!(feeds_on(&chain, "custom/c", "custom/a"));
        assert!(!feeds_on(&chain, "custom/a", "custom/c"));
        assert!(!feeds_on(&chain, "custom/a", "lpc/temp/1"));
        assert!(!feeds_on(&chain, "lpc/temp/0", "custom/a"));
        let ring = [
            an_offset("custom/x", "custom/y", 0.0),
            an_offset("custom/y", "custom/x", 0.0),
        ];
        assert!(!feeds_on(&ring, "custom/x", "lpc/temp/0"));
        assert!(feeds_on(&ring, "custom/x", "custom/y"));
        let all = [
            an_average("custom/a", "lpc/temp/0", 10.0),
            an_offset("custom/b", "custom/a", 0.0),
        ];
        assert!(closes_loop(&all, "custom/a", "custom/a"));
        assert!(closes_loop(&all, "custom/a", "custom/b"));
        assert!(!closes_loop(&all, "custom/b", "lpc/temp/0"));
        assert!(!closes_loop(&all, "custom/a", "lpc/temp/1"));
    }

    /// The curves that follow a sensor and the sensors computed from it,
    /// never the sensor itself.
    #[test]
    fn a_sensor_s_users_are_named() {
        let mut config = Config {
            curves: serde_json::from_value(serde_json::json!([
                { "type": "graph", "id": "quiet", "name": "Leise", "profile": "p",
                  "sensor": "custom/a", "points": [[30, 20]] }
            ]))
            .expect("curves"),
            ..Config::default()
        };
        config.sensors.custom = vec![
            an_average("custom/a", "lpc/temp/0", 10.0),
            an_offset("custom/b", "custom/a", 0.0),
            an_average("custom/c", "lpc/temp/1", 10.0),
            an_offset("custom/self", "custom/self", 0.0),
        ];
        let users = users_of(&config, "custom/a");
        assert_eq!(
            users
                .curves
                .iter()
                .map(|each| each.id())
                .collect::<Vec<_>>(),
            ["quiet"]
        );
        assert_eq!(
            users
                .sensors
                .iter()
                .map(|each| each.id())
                .collect::<Vec<_>>(),
            ["custom/b"]
        );
        assert_eq!(users_of(&config, "custom/self").sensors.len(), 0);
        let nobody = users_of(&config, "custom/c");
        assert_eq!((nobody.curves.len(), nobody.sensors.len()), (0, 0));
    }

    /// A new sensor takes the first temperature, a mix two, and with none
    /// on offer its input stays empty.
    #[test]
    fn a_new_sensor_starts_on_what_is_offered() {
        let warm: Vec<String> = ["lpc/temp/0", "lpc/temp/1", "lpc/temp/2"]
            .map(str::to_owned)
            .to_vec();
        assert_eq!(
            blank_sensor("time_average", "custom/a", "A", &warm),
            an_average("custom/a", "lpc/temp/0", DEFAULT_WINDOW_S).renamed("A")
        );
        assert_eq!(
            blank_sensor("offset", "custom/a", "A", &warm),
            an_offset("custom/a", "lpc/temp/0", 0.0).renamed("A")
        );
        assert_eq!(
            blank_sensor("mix", "custom/a", "A", &warm),
            a_mix("custom/a", &["lpc/temp/0", "lpc/temp/1"]).renamed("A")
        );
        assert_eq!(
            blank_sensor("mix", "custom/a", "A", &[]),
            a_mix("custom/a", &[]).renamed("A")
        );
        assert_eq!(
            blank_sensor("time_average", "custom/a", "A", &[]).inputs(),
            [""]
        );
    }

    /// Read as another kind: nothing for the same kind, identifier and name
    /// kept, what it reads carried and not its numbers, the fallback only
    /// where nothing carries, and a mix left empty rather than with one
    /// empty input.
    #[test]
    fn a_sensor_read_as_another_kind_keeps_what_it_reads() {
        let average = an_average("custom/a", "lpc/temp/0", 600.0);
        assert_eq!(retyped_sensor(&average, "time_average", None), None);
        for into in ["mix", "offset"] {
            let next = retyped_sensor(&average, into, None).expect("retyped");
            assert_eq!(
                (next.id(), next.name(), kind_of(&next)),
                ("custom/a", "custom/a", into)
            );
        }
        assert_eq!(
            retyped_sensor(&average, "mix", None).map(|next| next.inputs().join(",")),
            Some("lpc/temp/0".to_owned())
        );
        let mix = a_mix("custom/a", &["lpc/temp/3", "lpc/temp/4"]);
        assert_eq!(
            retyped_sensor(&mix, "offset", None),
            Some(an_offset("custom/a", "lpc/temp/3", 0.0))
        );
        assert_eq!(
            retyped_sensor(&average, "offset", None),
            Some(an_offset("custom/a", "lpc/temp/0", 0.0))
        );
        let shifted = an_offset("custom/a", "lpc/temp/0", 7.0);
        assert_eq!(
            retyped_sensor(&shifted, "time_average", None),
            Some(an_average("custom/a", "lpc/temp/0", DEFAULT_WINDOW_S))
        );
        let empty = an_average("custom/a", "", 10.0);
        assert_eq!(
            retyped_sensor(&empty, "offset", Some("lpc/temp/9")),
            Some(an_offset("custom/a", "lpc/temp/9", 0.0))
        );
        assert_eq!(
            retyped_sensor(&average, "offset", Some("lpc/temp/9")),
            Some(an_offset("custom/a", "lpc/temp/0", 0.0))
        );
        assert_eq!(
            retyped_sensor(&empty, "mix", None),
            Some(a_mix("custom/a", &[]))
        );
    }

    /// The numbers the service takes: a window and a shift brought back to
    /// the nearest end, a factor to the top, none at or below nought.
    #[test]
    fn the_numbers_are_held_to_what_the_service_takes() {
        assert!((bounded_window(0.0) - MIN_WINDOW_S).abs() < f64::EPSILON);
        assert!((bounded_window(-5.0) - MIN_WINDOW_S).abs() < f64::EPSILON);
        assert!((bounded_window(99_999.0) - MAX_WINDOW_S).abs() < f64::EPSILON);
        assert!((bounded_window(10.0) - 10.0).abs() < f64::EPSILON);
        assert_eq!(
            bounded_offset(SensorOffset::Absolute { celsius: 500.0 }),
            Some(SensorOffset::Absolute { celsius: 50.0 })
        );
        assert_eq!(
            bounded_offset(SensorOffset::Absolute { celsius: -500.0 }),
            Some(SensorOffset::Absolute { celsius: -50.0 })
        );
        assert_eq!(
            bounded_offset(SensorOffset::Proportional { factor: 99.0 }),
            Some(SensorOffset::Proportional { factor: 10.0 })
        );
        for factor in [0.0, -1.0, f32::NAN] {
            assert_eq!(
                bounded_offset(SensorOffset::Proportional { factor }),
                None,
                "{factor}"
            );
        }
    }

    /// What the service said, by the sensor it is about: the position turned
    /// into the identifier, the sensor as a whole with an empty place,
    /// several in the order they came, nothing for a position never sent or
    /// for something else; and what it said about the list.
    #[test]
    fn the_service_s_issues_find_their_sensor() {
        let sent = [
            an_average("custom/a", "lpc/temp/0", 10.0),
            a_mix("custom/b", &["lpc/temp/1", ""]),
        ];
        let found = sensor_issues(
            &[issue("sensors.custom[1].sensors[1]", "empty")],
            &sent,
            &de(),
        );
        assert_eq!(found.keys().collect::<Vec<_>>(), ["custom/b"]);
        assert_eq!(
            found["custom/b"],
            [SensorIssue {
                at: "sensors[1]".to_owned(),
                message: "empty".to_owned()
            }]
        );
        let whole = sensor_issues(&[issue("sensors.custom[0]", "a loop")], &sent, &de());
        assert_eq!(whole["custom/a"][0].at, "");
        let several = sensor_issues(
            &[
                issue("sensors.custom[0].name", "too long"),
                issue("sensors.custom[0].window_s", "too big"),
            ],
            &sent,
            &de(),
        );
        assert_eq!(
            several["custom/a"]
                .iter()
                .map(|each| each.at.as_str())
                .collect::<Vec<_>>(),
            ["name", "window_s"]
        );
        assert_eq!(
            sensor_issues(&[issue("sensors.custom[9].name", "no")], &sent, &de()).len(),
            0
        );
        assert_eq!(
            sensor_issues(&[issue("curves[0].points[1]", "no")], &sent, &de()).len(),
            0
        );
        assert_eq!(
            sensor_issues(&[issue("sensors.custom", "no")], &sent, &de()).len(),
            0
        );
        assert_eq!(
            list_issues(
                &[
                    issue("sensors.custom", "more than 64"),
                    issue("sensors", "whatever"),
                    issue("sensors.custom[0].name", "about one of them"),
                ],
                &de()
            ),
            ["more than 64", "whatever"]
        );
        assert_eq!(
            list_issues(&[issue("curves[0]", "elsewhere")], &de()).len(),
            0
        );
    }

    /// Worked out in the window as the engine works it out (ADR-0111): a mix
    /// all or nothing, a shift by degrees or a factor, an average of what
    /// the window holds or the current reading, said so, a chain not applied
    /// yet, and no value round a loop.
    #[test]
    fn a_sensor_not_applied_yet_is_worked_out_here() {
        let read = |id: &str| match id {
            "lpc/temp/0" => Some(40.0),
            "lpc/temp/1" => Some(55.0),
            _ => None,
        };
        let none = |_: &str, _: f64| Vec::new();
        let of = |operation| {
            let sensor = CustomSensor::Mix {
                id: "custom/m".to_owned(),
                name: "m".to_owned(),
                operation,
                sensors: vec!["lpc/temp/0".to_owned(), "lpc/temp/1".to_owned()],
            };
            computed_here("custom/m", &[sensor], &read, &none).map(|found| found.value)
        };
        assert_eq!(of(MixOperation::Max), Some(55.0));
        assert_eq!(of(MixOperation::Min), Some(40.0));
        assert_eq!(of(MixOperation::Average), Some(47.5));
        assert_eq!(of(MixOperation::Sum), Some(95.0));
        assert_eq!(of(MixOperation::Subtract), Some(-15.0));
        let failed = a_mix("custom/f", &["lpc/temp/0", "lpc/temp/2"]);
        assert_eq!(computed_here("custom/f", &[failed], &read, &none), None);
        assert_eq!(
            computed_here(
                "custom/up",
                &[an_offset("custom/up", "lpc/temp/0", 5.0)],
                &read,
                &none
            ),
            Some(ComputedHere {
                value: 45.0,
                unaveraged: false
            })
        );
        let scaled = CustomSensor::Offset {
            id: "custom/x".to_owned(),
            name: "x".to_owned(),
            sensor: "lpc/temp/1".to_owned(),
            offset: SensorOffset::Proportional { factor: 2.0 },
        };
        assert_eq!(
            computed_here("custom/x", &[scaled], &read, &none).map(|found| found.value),
            Some(110.0)
        );
        let recent = |id: &str, seconds: f64| {
            if id == "lpc/temp/0" && (seconds - 10.0).abs() < f64::EPSILON {
                vec![38.0, 40.0, 42.0]
            } else {
                Vec::new()
            }
        };
        assert_eq!(
            computed_here(
                "custom/a",
                &[an_average("custom/a", "lpc/temp/0", 10.0)],
                &read,
                &recent
            ),
            Some(ComputedHere {
                value: 40.0,
                unaveraged: false
            })
        );
        assert_eq!(
            computed_here(
                "custom/a",
                &[an_average("custom/a", "lpc/temp/1", 10.0)],
                &read,
                &none
            ),
            Some(ComputedHere {
                value: 55.0,
                unaveraged: true
            })
        );
        assert_eq!(
            computed_here(
                "custom/b",
                &[an_average("custom/b", "lpc/temp/2", 10.0)],
                &read,
                &none
            ),
            None
        );
        let chain = [
            an_offset("custom/b", "custom/a", 2.0),
            an_average("custom/a", "lpc/temp/0", 10.0),
        ];
        assert_eq!(
            computed_here("custom/b", &chain, &read, &none),
            Some(ComputedHere {
                value: 42.0,
                unaveraged: true
            })
        );
        let looped = [
            an_offset("custom/a", "custom/b", 0.0),
            an_offset("custom/b", "custom/a", 0.0),
        ];
        assert_eq!(computed_here("custom/a", &looped, &read, &none), None);
    }

    trait Renamed {
        fn renamed(self, name: &str) -> Self;
    }

    impl Renamed for CustomSensor {
        fn renamed(mut self, to: &str) -> Self {
            match &mut self {
                Self::TimeAverage { name, .. }
                | Self::Mix { name, .. }
                | Self::Offset { name, .. } => {
                    to.clone_into(name);
                }
            }
            self
        }
    }
}
