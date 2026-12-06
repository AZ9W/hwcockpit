// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Sensors computed from other sensors (ADR-0022).
//!
//! A time average (F-021), a mix (F-022) and an offset (F-024), worked out
//! once per cycle after the hardware has been read and before any curve looks
//! at a temperature. They are appended to the inventory like the sensors of a
//! backend, so the layout, the frame, the history and the curves take them
//! without knowing they are any different.
//!
//! # Why this is not a `Backend`
//!
//! A backend reads its own hardware and nothing else. A custom sensor needs
//! what the other backends read in the same cycle, so it has to come after
//! them - which is a step of the loop, not one more thing the loop reads.
//!
//! # Temperatures only, and invalid with any input
//!
//! A custom sensor is a temperature, and so are its inputs (ADR-0022).
//! One over an input the hardware reports as anything else never reads a
//! value. And an input that has no valid reading leaves the custom sensor
//! without one (`data-model.md`, section 5): a failed sensor must not quietly
//! lower a maximum, and a curve that follows the result then does what its
//! control does when it has no reading. The time average is the one exception
//! to "any": it averages the valid readings of its window, and has none only
//! while its input has none (ADR-0022).
//!
//! # Never refused as a whole
//!
//! Like the plan, a set of custom sensors that cannot all be worked out still
//! works out the rest. The ones that cannot are listed ([`Unreadable`]) and
//! stay in the inventory, unavailable - a curve that follows one is told so
//! the way it is told about a sensor that failed.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

use hwcockpit_config::{Config, CustomSensor, MixOperation, SensorOffset, is_custom};

use crate::backend::{Inventory, Readings, SensorDescriptor};
use crate::model::{SensorId, SensorKind, SensorValue, Step};

/// The readings of an averaging window, newest last.
///
/// Each carries how long it stands for, because the window is a length of time
/// and not a number of passes.
type Window = VecDeque<(Option<f64>, f32)>;

/// Why a custom sensor will not read anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unreadable {
    /// An input the hardware reports, and not as a temperature (ADR-0022).
    NotATemperature {
        /// The input.
        input: String,
    },
    /// An input that is a custom sensor the configuration does not define.
    NoSuchCustom {
        /// The input.
        input: String,
    },
    /// An input that is not a sensor identifier at all.
    BadInput {
        /// The input.
        input: String,
    },
    /// Computed from itself, directly or through others.
    Loop,
    /// Computed from a custom sensor that cannot be computed.
    Upstream {
        /// The input that cannot.
        input: String,
    },
}

impl fmt::Display for Unreadable {
    /// One line for the log, in English like every other message the service
    /// writes.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotATemperature { input } => {
                write!(formatter, "{input} is not a temperature")
            }
            Self::NoSuchCustom { input } => {
                write!(formatter, "there is no custom sensor called {input}")
            }
            Self::BadInput { input } => write!(formatter, "{input} is not a sensor identifier"),
            Self::Loop => write!(formatter, "it is computed from itself"),
            Self::Upstream { input } => write!(formatter, "{input} cannot be computed"),
        }
    }
}

/// How one custom sensor is worked out.
#[derive(Debug, Clone)]
enum How {
    /// The mean of the valid readings of the last `window_s` seconds.
    Average {
        input: SensorId,
        window_s: f32,
        /// The readings of the window, newest last, each with how long it
        /// stands for; `None` for a pass without a valid one.
        ///
        /// Seconds and not a count of passes: the loop's period is
        /// configurable and does not even hold exactly, so a window of "the
        /// last thirty samples" was thirty seconds on one machine and fifteen
        /// on another (ADR-0060).
        kept: Window,
    },
    Mix {
        operation: MixOperation,
        inputs: Vec<SensorId>,
    },
    Offset {
        input: SensorId,
        offset: SensorOffset,
    },
    /// Never reads anything; [`CustomSensors::unreadable`] says why.
    Dead,
}

#[derive(Debug, Clone)]
struct Entry {
    id: SensorId,
    name: String,
    how: How,
}

/// The custom sensors of one configuration over one machine.
///
/// Built again whenever either changes; [`CustomSensors::carry_from`] keeps
/// what the averages have gathered across that.
#[derive(Debug, Clone, Default)]
pub struct CustomSensors {
    /// In the order they are worked out: every one after its inputs.
    entries: Vec<Entry>,
    unreadable: Vec<(SensorId, Unreadable)>,
}

impl CustomSensors {
    /// The custom sensors `config` defines, over the sensors of `hardware`.
    ///
    /// `hardware` is what the backends enumerated, without custom sensors:
    /// it is where the kind of an input is looked up.
    pub fn build(config: &Config, hardware: &Inventory) -> Self {
        let kinds: BTreeMap<&str, SensorKind> = hardware
            .sensors
            .iter()
            .map(|sensor| (sensor.id.as_str(), sensor.kind))
            .collect();
        let defined: BTreeMap<&str, &CustomSensor> = config
            .sensors
            .custom
            .iter()
            .map(|sensor| (sensor.id(), sensor))
            .collect();

        let mut built = Self::default();
        // Depth first, so that every sensor lands after its inputs; a sensor
        // met again while its own inputs are being placed is on a loop.
        let mut placed: BTreeSet<&str> = BTreeSet::new();
        let mut visiting: Vec<&str> = Vec::new();
        for sensor in &config.sensors.custom {
            built.place(sensor, &defined, &kinds, &mut placed, &mut visiting);
        }
        built
    }

    /// Places one custom sensor, after its inputs.
    fn place<'a>(
        &mut self,
        sensor: &'a CustomSensor,
        defined: &BTreeMap<&'a str, &'a CustomSensor>,
        kinds: &BTreeMap<&str, SensorKind>,
        placed: &mut BTreeSet<&'a str>,
        visiting: &mut Vec<&'a str>,
    ) {
        let Ok(id) = SensorId::new(sensor.id()) else {
            // Not even an identifier: nothing could name it, so it is left
            // out rather than listed. The check of the file refuses this
            // before it is ever stored.
            return;
        };
        if placed.contains(sensor.id()) {
            return;
        }
        if visiting.contains(&sensor.id()) {
            // Met again on its own way down: a loop. Whoever is at the top of
            // it is marked when the walk comes back up.
            return;
        }

        visiting.push(sensor.id());
        let mut why: Option<Unreadable> = None;
        for input in sensor.inputs() {
            if SensorId::new(input).is_err() {
                why.get_or_insert(Unreadable::BadInput {
                    input: input.to_owned(),
                });
            } else if is_custom(input) {
                match defined.get(input) {
                    None => {
                        why.get_or_insert(Unreadable::NoSuchCustom {
                            input: input.to_owned(),
                        });
                    }
                    Some(_) if visiting.contains(&input) => {
                        why.get_or_insert(Unreadable::Loop);
                    }
                    Some(upstream) => {
                        self.place(upstream, defined, kinds, placed, visiting);
                        if self.is_dead(input) {
                            why.get_or_insert(Unreadable::Upstream {
                                input: input.to_owned(),
                            });
                        }
                    }
                }
            } else if kinds
                .get(input)
                .is_some_and(|kind| *kind != SensorKind::Temperature)
            {
                why.get_or_insert(Unreadable::NotATemperature {
                    input: input.to_owned(),
                });
            }
        }
        visiting.pop();

        // Placed once, even if a loop brought it here twice.
        if !placed.insert(sensor.id()) {
            return;
        }
        let how = match why {
            Some(why) => {
                self.unreadable.push((id.clone(), why));
                How::Dead
            }
            None => how_of(sensor),
        };
        self.entries.push(Entry {
            id,
            name: sensor.name().to_owned(),
            how,
        });
    }

    /// Whether the custom sensor of that identifier is placed and dead.
    fn is_dead(&self, id: &str) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.id.as_str() == id && matches!(entry.how, How::Dead))
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The ones that will not read anything, and why.
    pub fn unreadable(&self) -> &[(SensorId, Unreadable)] {
        &self.unreadable
    }

    /// The hardware's inventory with the custom sensors after its own.
    ///
    /// After, not among them: the positions of the hardware's sensors in a
    /// frame stay where they were, whatever is defined on top of them.
    pub fn extend(&self, hardware: &Inventory) -> Inventory {
        let mut inventory = hardware.clone();
        inventory
            .sensors
            .extend(self.entries.iter().map(|entry| SensorDescriptor {
                wiring: None,
                id: entry.id.clone(),
                kind: SensorKind::Temperature,
                name: entry.name.clone(),
            }));
        inventory
    }

    /// Keeps what the averages before these had gathered.
    ///
    /// A configuration is saved for many reasons - a curve moved, a fan
    /// renamed - and an average that started again at every one of them
    /// would not be an average of anything. So an average keeps its readings
    /// as long as it averages the same input; a shorter window keeps the
    /// newest of them.
    pub fn carry_from(&mut self, previous: Self) {
        let mut before: BTreeMap<SensorId, (SensorId, Window)> = previous
            .entries
            .into_iter()
            .filter_map(|entry| match entry.how {
                How::Average { input, kept, .. } => Some((entry.id, (input, kept))),
                _ => None,
            })
            .collect();
        for entry in &mut self.entries {
            if let How::Average {
                input,
                window_s,
                kept,
            } = &mut entry.how
                && let Some((was, readings)) = before.remove(&entry.id)
                && was == *input
            {
                *kept = readings;
                trim(kept, *window_s);
            }
        }
    }

    /// Works out every custom sensor for this cycle and adds it to `readings`.
    ///
    /// In order, so that one computed from another finds that one's value of
    /// this cycle already there.
    pub fn compute(&mut self, readings: &mut Readings, elapsed: Step) {
        for entry in &mut self.entries {
            let value = match &mut entry.how {
                How::Average {
                    input,
                    window_s,
                    kept,
                } => average(readings, input, *window_s, elapsed, kept),
                How::Mix { operation, inputs } => mix(readings, *operation, inputs),
                How::Offset { input, offset } => shift(readings, input, *offset),
                How::Dead => None,
            };
            readings.set(
                entry.id.clone(),
                value.map_or_else(SensorValue::unavailable, SensorValue::valid),
            );
        }
    }
}

/// How a custom sensor whose inputs are all usable is worked out.
fn how_of(sensor: &CustomSensor) -> How {
    // The inputs were each turned into an identifier on the way here; one
    // that fails now would be a contradiction, and a dead sensor is what a
    // contradiction gets rather than a panic.
    let ids: Option<Vec<SensorId>> = sensor
        .inputs()
        .into_iter()
        .map(|input| SensorId::new(input).ok())
        .collect();
    let Some(mut ids) = ids else {
        return How::Dead;
    };
    match sensor {
        CustomSensor::TimeAverage { window_s, .. } => {
            let Some(input) = ids.pop() else {
                return How::Dead;
            };
            // However short the window, the newest reading is always in it:
            // an average of nothing would be no reading at all.
            let window_s = if window_s.is_nan() { 0.0 } else { *window_s };
            How::Average {
                input,
                window_s,
                kept: VecDeque::new(),
            }
        }
        CustomSensor::Mix { operation, .. } => How::Mix {
            operation: *operation,
            inputs: ids,
        },
        CustomSensor::Offset { offset, .. } => {
            let Some(input) = ids.pop() else {
                return How::Dead;
            };
            How::Offset {
                input,
                offset: *offset,
            }
        }
    }
}

/// The valid reading of a sensor in this cycle, if it has one.
fn valid(readings: &Readings, id: &SensorId) -> Option<f64> {
    readings.get(id).and_then(SensorValue::as_valid)
}

/// The mean of the valid readings in the window, while the input has one.
fn average(
    readings: &Readings,
    input: &SensorId,
    window_s: f32,
    elapsed: Step,
    kept: &mut Window,
) -> Option<f64> {
    let now = valid(readings, input);
    kept.push_back((now, elapsed.seconds()));
    trim(kept, window_s);
    // Invalid with its input, and only then (ADR-0022): a gap in the
    // window is left out of the mean rather than holding every fan that
    // follows this in its error behaviour for the length of the window.
    now?;
    let (sum, count) = kept
        .iter()
        .filter_map(|(value, _)| *value)
        .fold((0.0, 0_u32), |(sum, count), value| (sum + value, count + 1));
    (count > 0).then(|| sum / f64::from(count))
}

/// Drops readings from the front until the window is no longer than asked.
///
/// The newest one always stays, whatever the window says. A window shorter
/// than one pass is not a reason to have no reading at all - it is a reason to
/// average one reading, which is that reading.
fn trim(kept: &mut Window, window_s: f32) {
    let mut held: f32 = kept.iter().map(|(_, seconds)| *seconds).sum();
    while kept.len() > 1 {
        let Some((_, oldest)) = kept.front().copied() else {
            break;
        };
        if held - oldest < window_s {
            break;
        }
        held -= oldest;
        kept.pop_front();
    }
}

/// The inputs combined, when every one of them has a valid reading.
fn mix(readings: &Readings, operation: MixOperation, inputs: &[SensorId]) -> Option<f64> {
    // All or nothing: a maximum over the inputs that happen to answer is a
    // maximum that drops when the hottest sensor fails.
    let values: Option<Vec<f64>> = inputs.iter().map(|input| valid(readings, input)).collect();
    let values = values?;
    let (first, rest) = values.split_first()?;
    Some(match operation {
        MixOperation::Max => rest.iter().copied().fold(*first, f64::max),
        MixOperation::Min => rest.iter().copied().fold(*first, f64::min),
        MixOperation::Average => {
            #[expect(clippy::cast_precision_loss, reason = "a mix has at most eight inputs")]
            let count = values.len() as f64;
            values.iter().sum::<f64>() / count
        }
        MixOperation::Sum => values.iter().sum(),
        MixOperation::Subtract => rest.iter().fold(*first, |left, right| left - right),
    })
}

/// The input shifted, when it has a valid reading.
fn shift(readings: &Readings, input: &SensorId, offset: SensorOffset) -> Option<f64> {
    let value = valid(readings, input)?;
    Some(match offset {
        SensorOffset::Absolute { celsius } => value + f64::from(celsius),
        SensorOffset::Proportional { factor } => value * f64::from(factor),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(text: &str) -> SensorId {
        SensorId::new(text).expect("id")
    }

    fn machine() -> Inventory {
        let sensor = |text: &str, kind| SensorDescriptor {
            wiring: None,
            id: id(text),
            kind,
            name: text.to_owned(),
        };
        Inventory {
            sensors: vec![
                sensor("cpu/0/temp/package", SensorKind::Temperature),
                sensor("lpc/x/temp/1", SensorKind::Temperature),
                sensor("lpc/x/fan/1", SensorKind::Speed),
            ],
            controls: Vec::new(),
        }
    }

    fn average_of(name: &str, sensor: &str, window_s: f32) -> CustomSensor {
        CustomSensor::TimeAverage {
            id: format!("custom/{name}"),
            name: name.to_owned(),
            sensor: sensor.to_owned(),
            window_s,
        }
    }

    fn mix_of(name: &str, operation: MixOperation, sensors: &[&str]) -> CustomSensor {
        CustomSensor::Mix {
            id: format!("custom/{name}"),
            name: name.to_owned(),
            operation,
            sensors: sensors.iter().map(|&sensor| sensor.to_owned()).collect(),
        }
    }

    fn with(sensors: Vec<CustomSensor>) -> Config {
        let mut config = Config::default();
        config.sensors.custom = sensors;
        config
    }

    /// One cycle's readings of the two temperatures; `None` for a failed one.
    fn cycle(cpu: Option<f64>, board: Option<f64>) -> Readings {
        let mut readings = Readings::new();
        let value = |reading: Option<f64>| {
            reading.map_or_else(SensorValue::unavailable, SensorValue::valid)
        };
        readings.set(id("cpu/0/temp/package"), value(cpu));
        readings.set(id("lpc/x/temp/1"), value(board));
        readings
    }

    fn read(readings: &Readings, sensor: &str) -> Option<f64> {
        valid(readings, &id(sensor))
    }

    #[test]
    fn every_mix_operation_combines_as_a_mix_curve_does() {
        let config = with(vec![
            mix_of(
                "max",
                MixOperation::Max,
                &["cpu/0/temp/package", "lpc/x/temp/1"],
            ),
            mix_of(
                "min",
                MixOperation::Min,
                &["cpu/0/temp/package", "lpc/x/temp/1"],
            ),
            mix_of(
                "avg",
                MixOperation::Average,
                &["cpu/0/temp/package", "lpc/x/temp/1"],
            ),
            mix_of(
                "sum",
                MixOperation::Sum,
                &["cpu/0/temp/package", "lpc/x/temp/1"],
            ),
            mix_of(
                "sub",
                MixOperation::Subtract,
                &["cpu/0/temp/package", "lpc/x/temp/1"],
            ),
        ]);
        let mut custom = CustomSensors::build(&config, &machine());
        let mut readings = cycle(Some(70.0), Some(40.0));
        custom.compute(&mut readings, Step::of_seconds(1.0));
        assert_eq!(read(&readings, "custom/max"), Some(70.0));
        assert_eq!(read(&readings, "custom/min"), Some(40.0));
        assert_eq!(read(&readings, "custom/avg"), Some(55.0));
        assert_eq!(read(&readings, "custom/sum"), Some(110.0));
        assert_eq!(read(&readings, "custom/sub"), Some(30.0));
    }

    /// A failed sensor must not quietly lower a maximum (`data-model.md`,
    /// section 5).
    #[test]
    fn a_mix_with_a_failed_input_has_no_value() {
        let config = with(vec![mix_of(
            "max",
            MixOperation::Max,
            &["cpu/0/temp/package", "lpc/x/temp/1"],
        )]);
        let mut custom = CustomSensors::build(&config, &machine());
        let mut readings = cycle(None, Some(40.0));
        custom.compute(&mut readings, Step::of_seconds(1.0));
        assert_eq!(
            readings.get(&id("custom/max")).map(|value| value.status),
            Some(crate::SensorStatus::Unavailable)
        );
    }

    #[test]
    fn an_offset_shifts_or_scales() {
        let config = with(vec![
            CustomSensor::Offset {
                id: "custom/plus".to_owned(),
                name: "Plus".to_owned(),
                sensor: "lpc/x/temp/1".to_owned(),
                offset: SensorOffset::Absolute { celsius: -2.5 },
            },
            CustomSensor::Offset {
                id: "custom/times".to_owned(),
                name: "Mal".to_owned(),
                sensor: "lpc/x/temp/1".to_owned(),
                offset: SensorOffset::Proportional { factor: 1.5 },
            },
        ]);
        let mut custom = CustomSensors::build(&config, &machine());
        let mut readings = cycle(Some(70.0), Some(40.0));
        custom.compute(&mut readings, Step::of_seconds(1.0));
        assert_eq!(read(&readings, "custom/plus"), Some(37.5));
        assert_eq!(read(&readings, "custom/times"), Some(60.0));
    }

    /// Three seconds at one second a cycle: the mean of the last three
    /// readings, from the first reading on (ADR-0022).
    #[test]
    fn an_average_spans_its_window_from_the_first_reading() {
        let config = with(vec![average_of("avg", "cpu/0/temp/package", 3.0)]);
        let mut custom = CustomSensors::build(&config, &machine());
        let mut seen = Vec::new();
        for cpu in [40.0, 50.0, 60.0, 70.0] {
            let mut readings = cycle(Some(cpu), None);
            custom.compute(&mut readings, Step::of_seconds(1.0));
            seen.push(read(&readings, "custom/avg"));
        }
        assert_eq!(seen, vec![Some(40.0), Some(45.0), Some(50.0), Some(60.0)]);
    }

    /// A gap is invalid while it lasts and then left out of the mean - not a
    /// window's length of fans in their error behaviour (ADR-0022).
    #[test]
    fn an_average_is_invalid_only_with_its_input() {
        let config = with(vec![average_of("avg", "cpu/0/temp/package", 3.0)]);
        let mut custom = CustomSensors::build(&config, &machine());
        let mut seen = Vec::new();
        for cpu in [Some(40.0), None, Some(60.0)] {
            let mut readings = cycle(cpu, None);
            custom.compute(&mut readings, Step::of_seconds(1.0));
            seen.push(read(&readings, "custom/avg"));
        }
        assert_eq!(seen, vec![Some(40.0), None, Some(50.0)]);
    }

    /// Written with the average first and the mix it averages after: worked
    /// out the other way round, so the average sees this cycle's mix
    /// (ADR-0022).
    #[test]
    fn a_chain_is_worked_out_in_order() {
        let config = with(vec![
            average_of("smooth", "custom/hottest", 1.0),
            mix_of(
                "hottest",
                MixOperation::Max,
                &["cpu/0/temp/package", "lpc/x/temp/1"],
            ),
        ]);
        let mut custom = CustomSensors::build(&config, &machine());
        let mut readings = cycle(Some(70.0), Some(40.0));
        custom.compute(&mut readings, Step::of_seconds(1.0));
        assert_eq!(read(&readings, "custom/smooth"), Some(70.0));

        let inventory = custom.extend(&machine());
        let ids: Vec<&str> = inventory
            .sensors
            .iter()
            .map(|sensor| sensor.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec![
                "cpu/0/temp/package",
                "lpc/x/temp/1",
                "lpc/x/fan/1",
                "custom/hottest",
                "custom/smooth"
            ]
        );
        assert!(
            inventory.sensors[3..]
                .iter()
                .all(|sensor| sensor.kind == SensorKind::Temperature)
        );
    }

    /// Temperatures only (ADR-0022): a fan speed averaged is refused,
    /// and so is everything computed from that.
    #[test]
    fn a_speed_is_no_input_and_what_follows_it_says_why() {
        let config = with(vec![
            average_of("fan", "lpc/x/fan/1", 3.0),
            CustomSensor::Offset {
                id: "custom/later".to_owned(),
                name: "Später".to_owned(),
                sensor: "custom/fan".to_owned(),
                offset: SensorOffset::Absolute { celsius: 1.0 },
            },
        ]);
        let mut custom = CustomSensors::build(&config, &machine());
        assert_eq!(
            custom.unreadable(),
            &[
                (
                    id("custom/fan"),
                    Unreadable::NotATemperature {
                        input: "lpc/x/fan/1".to_owned()
                    }
                ),
                (
                    id("custom/later"),
                    Unreadable::Upstream {
                        input: "custom/fan".to_owned()
                    }
                ),
            ]
        );
        let mut readings = cycle(Some(70.0), Some(40.0));
        readings.set(id("lpc/x/fan/1"), SensorValue::valid(1200.0));
        custom.compute(&mut readings, Step::of_seconds(1.0));
        assert_eq!(read(&readings, "custom/fan"), None);
        assert_eq!(read(&readings, "custom/later"), None);
        // Still in the inventory, so a curve that follows one hears it failed.
        assert_eq!(custom.extend(&machine()).sensors.len(), 5);
    }

    /// Hardware that is not there today reads nothing today, and nothing is
    /// refused over it: it may be back tomorrow.
    #[test]
    fn missing_hardware_is_no_reason_to_refuse() {
        let config = with(vec![average_of("gpu", "gpu/nvidia/0/temp/core", 3.0)]);
        let mut custom = CustomSensors::build(&config, &machine());
        assert_eq!(custom.unreadable(), []);
        let mut readings = cycle(Some(70.0), Some(40.0));
        custom.compute(&mut readings, Step::of_seconds(1.0));
        assert_eq!(read(&readings, "custom/gpu"), None);
    }

    /// A loop reads nothing, and neither does whatever it feeds - without
    /// the walk that finds it going round for ever.
    #[test]
    fn a_loop_reads_nothing() {
        let config = with(vec![
            average_of("a", "custom/b", 3.0),
            average_of("b", "custom/a", 3.0),
            average_of("c", "custom/a", 3.0),
        ]);
        let mut custom = CustomSensors::build(&config, &machine());
        let dead: Vec<&str> = custom
            .unreadable()
            .iter()
            .map(|(sensor, _)| sensor.as_str())
            .collect();
        assert_eq!(dead.len(), 3, "{:?}", custom.unreadable());
        let mut readings = cycle(Some(70.0), Some(40.0));
        custom.compute(&mut readings, Step::of_seconds(1.0));
        for sensor in ["custom/a", "custom/b", "custom/c"] {
            assert_eq!(read(&readings, sensor), None, "{sensor}");
        }
    }

    /// Saving a curve builds the custom sensors again, and the average goes on
    /// where it was rather than starting over.
    #[test]
    fn an_average_survives_being_built_again() {
        let config = with(vec![average_of("avg", "cpu/0/temp/package", 3.0)]);
        let mut custom = CustomSensors::build(&config, &machine());
        for cpu in [40.0, 50.0] {
            custom.compute(&mut cycle(Some(cpu), None), Step::of_seconds(1.0));
        }

        let mut again = CustomSensors::build(&config, &machine());
        again.carry_from(custom);
        let mut readings = cycle(Some(60.0), None);
        again.compute(&mut readings, Step::of_seconds(1.0));
        assert_eq!(read(&readings, "custom/avg"), Some(50.0));

        // Another input is another average, and starts afresh.
        let other = with(vec![average_of("avg", "lpc/x/temp/1", 3.0)]);
        let mut moved = CustomSensors::build(&other, &machine());
        moved.carry_from(again);
        let mut readings = cycle(Some(60.0), Some(20.0));
        moved.compute(&mut readings, Step::of_seconds(1.0));
        assert_eq!(read(&readings, "custom/avg"), Some(20.0));
    }
}
