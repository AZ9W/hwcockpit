// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the editor's page works out about a curve, as far as the frame and
//! the plot read it, and the held temperatures the model takes from a frame
//! (`held_of`) and reads by place (`held_at`).
//!
//! The parameters' column reads `sources`, `calibrated`,
//! `standing` and `fallbacks` from here as well.
//!
//! The custom sensors read `hardware`, `name_of`, `users` and
//! `starting_inputs` from here; what describes one is the catalogue's
//! `custom_summary`, and what is computed here is `crate::custom`'s
//! `computed_here`.

use std::collections::BTreeMap;

use hwcockpit_config::{Config, CurveDef, FanRole, Issue, Level, OnError};
use hwcockpit_ipc::{ControlInfo, Frame, SensorInfo};

use super::math::output_at;
use super::shape::{
    Against, Shaping, fallback_floor, may_stand, nothing, shaping, shaping_against,
};
use crate::words::locale::Locale;

/// One output a curve drives, and whether it may stand still (`Standing`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the five answers `Standing` carries, each a sentence of its own"
)]
pub(crate) struct Standing {
    /// Identifier of the output.
    pub(crate) id: String,
    /// What it is called on screen.
    pub(crate) name: String,
    /// Whether it would stand still as things are.
    pub(crate) allowed: bool,
    /// A pump never stands still (ADR-0019), so it has no choice.
    pub(crate) pump: bool,
    /// Whether the hardware can stop at all.
    pub(crate) capable: bool,
    /// Whether standing still is a decision somebody has to make (F-031).
    pub(crate) needs_release: bool,
    /// Whether it is the processor's fan and nobody has decided about it: it
    /// keeps turning until somebody allows it to stand (ADR-0225).
    pub(crate) processor: bool,
    /// Whether nobody has decided about its standing still at all: no
    /// entry, or one without `zero_rpm_allowed`.
    pub(crate) undecided: bool,
}

impl Standing {
    /// Whether the box says it may stand still, for a session that may manage
    /// or may not (decided on 2026-11-12, ADR-0225): what it would do as things
    /// are, but without the right to manage an undecided standstill reads as
    /// not allowed. Shown ticked, it could be cleared - a decision "not
    /// allowed" that the same session could not take back by ticking it again.
    pub(crate) fn shown_allowed(&self, manage: bool) -> bool {
        self.allowed && (manage || !self.undecided)
    }

    /// What its standing still comes to, in a sentence: the processor's fan
    /// nobody decided about says why it turns (ADR-0225), every other output
    /// what its hardware and its decision make of nought.
    pub(crate) fn why<'a>(&self, words: &'a dyn crate::words::Words) -> &'a str {
        if self.processor && self.capable && !self.allowed {
            words.standing_processor()
        } else {
            words.standing_why(self.capable, self.needs_release, self.allowed)
        }
    }
}

/// Whether an output is the processor's fan nobody has decided about
/// (ADR-0225).
pub(crate) fn processor_undecided(
    controls: &BTreeMap<String, hwcockpit_config::ControlConfig>,
    id: &str,
) -> bool {
    controls
        .get(id)
        .is_some_and(|entry| entry.role == Some(FanRole::Cpu) && entry.zero_rpm_allowed.is_none())
}

/// One output a curve drives, and what it does without a reading
/// (`Fallback`, ADR-0025).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Fallback {
    /// Identifier of the output.
    pub(crate) id: String,
    /// What it is called on screen.
    pub(crate) name: String,
    /// A pump runs at a hundred whatever is stored, so it has no choice.
    pub(crate) pump: bool,
    /// Nothing regulates it once handed back (`no_firmware_automatic`): it
    /// runs at a hundred where no fixed duty is stored, in place of the
    /// board's own control (ADR-0250).
    pub(crate) unregulated: bool,
    /// The fixed duty in the draft, or nothing for the board's own control -
    /// for a hundred, where it is `unregulated`.
    pub(crate) fixed: Option<f64>,
    /// The least fixed duty it may have.
    pub(crate) floor: f64,
    /// What the service said about it when it last refused.
    pub(crate) refused: Vec<String>,
}

impl Fallback {
    /// The choice without a fixed duty: the board's own control, or full
    /// where nothing regulates the output once handed back (ADR-0250).
    pub(crate) fn without_fixed(&self, words: &dyn crate::words::Words) -> String {
        if self.unregulated {
            words.fallback_full().to_owned()
        } else {
            words.fallback_keeper(&self.id)
        }
    }

    /// What it does without a reading, in a sentence - as the planner
    /// decides it (`on_error` in `crates/hwcockpit-engine/src/plan.rs`).
    pub(crate) fn why(&self, words: &dyn crate::words::Words) -> String {
        if self.unregulated && self.fixed.is_none() {
            words.fallback_unregulated().to_owned()
        } else {
            words.fallback_why(self.fixed, self.floor, &self.id)
        }
    }
}

/// The sensors a curve may follow (`sources`): the hardware's, then the
/// custom sensors of the draft as temperatures under the names the draft
/// gives them, the identifier where a name is empty.
pub(crate) fn sources(hardware: &[SensorInfo], config: Option<&Config>) -> Vec<SensorInfo> {
    let custom = config.map_or(&[][..], |config| &config.sensors.custom[..]);
    hardware
        .iter()
        .cloned()
        .chain(custom.iter().map(|each| SensorInfo {
            id: each.id().to_owned(),
            kind: "temperature".to_owned(),
            name: if each.name().is_empty() {
                each.id().to_owned()
            } else {
                each.name().to_owned()
            },
            trust: None,
            wiring: None,
        }))
        .collect()
}

/// The hardware's temperatures (`hardware`): what a custom sensor may read
/// besides the other custom sensors. The layout lists the stored custom
/// sensors too, after the hardware; they come from the draft instead.
pub(crate) fn hardware(sensors: &[SensorInfo]) -> Vec<SensorInfo> {
    sensors
        .iter()
        .filter(|each| each.kind == "temperature" && !hwcockpit_config::is_custom(&each.id))
        .cloned()
        .collect()
}

/// What an input of a custom sensor is called on screen: the
/// draft's name for a custom sensor - its identifier where it has none -,
/// the layout's for the hardware, the end of the identifier for something
/// neither knows; nothing for an input not chosen yet.
pub(crate) fn name_of(
    id: &str,
    sensors: &[SensorInfo],
    custom: &[hwcockpit_config::CustomSensor],
) -> Option<String> {
    if id.is_empty() {
        return None;
    }
    if let Some(sensor) = custom.iter().find(|each| each.id() == id) {
        return Some(if sensor.name().is_empty() {
            sensor.id().to_owned()
        } else {
            sensor.name().to_owned()
        });
    }
    Some(sensors.iter().find(|each| each.id == id).map_or_else(
        || crate::pages::overview::figures::short(id),
        |each| each.name.clone(),
    ))
}

/// What reads the sensor on the workbench, named, out of the draft
/// (`users`): its curves, then its custom sensors, each by a key and the
/// words of its tag.
pub(crate) fn users(
    sensor: Option<&hwcockpit_config::CustomSensor>,
    config: Option<&Config>,
    words: &dyn crate::words::Words,
) -> Vec<(String, String)> {
    let (Some(sensor), Some(config)) = (sensor, config) else {
        return Vec::new();
    };
    let found = crate::custom::users_of(config, sensor.id());
    found
        .curves
        .iter()
        .map(|each| {
            (
                format!("curve:{}", each.id()),
                words.curve_named(each.name()),
            )
        })
        .chain(found.sensors.iter().map(|each| {
            let name = if each.name().is_empty() {
                each.id()
            } else {
                each.name()
            };
            (format!("sensor:{}", each.id()), words.sensor_named(name))
        }))
        .collect()
}

/// What a new custom sensor starts out reading, best first:
/// the temperature the presets lead with, then the rest
/// of the hardware in the order it was reported.
pub(crate) fn starting_inputs(hardware: &[SensorInfo]) -> Vec<String> {
    let lead = super::leading_sensor(hardware);
    lead.iter()
        .cloned()
        .chain(
            hardware
                .iter()
                .map(|each| each.id.clone())
                .filter(|id| Some(id) != lead.as_ref()),
        )
        .collect()
}

/// Whether every output following a curve has been measured (`calibrated`,
/// F-004): a curve nothing follows answers yes.
pub(crate) fn calibrated(
    curve: Option<&CurveDef>,
    config: Option<&Config>,
    follows: &[String],
) -> bool {
    let (Some(_), Some(config)) = (curve, config) else {
        return true;
    };
    follows.iter().all(|id| {
        config
            .controls
            .get(id)
            .is_some_and(|entry| entry.calibration.is_some())
    })
}

/// The outputs a curve drives and whether each may stand still
/// (`standing`), read from the draft; an output this machine does not
/// report is left out.
pub(crate) fn standing(
    curve: Option<&CurveDef>,
    config: Option<&Config>,
    controls: &[ControlInfo],
    follows: &[String],
    name: &dyn Fn(&ControlInfo) -> String,
) -> Vec<Standing> {
    let (Some(_), Some(config)) = (curve, config) else {
        return Vec::new();
    };
    follows
        .iter()
        .filter_map(|id| controls.iter().find(|each| &each.id == id))
        .map(|control| Standing {
            id: control.id.clone(),
            name: name(control),
            allowed: may_stand(&config.controls, control),
            pump: config
                .controls
                .get(&control.id)
                .is_some_and(|entry| entry.role == Some(FanRole::Pump)),
            capable: control.supports_zero,
            needs_release: control.stopping_needs_release,
            processor: processor_undecided(&config.controls, &control.id),
            undecided: config
                .controls
                .get(&control.id)
                .is_none_or(|entry| entry.zero_rpm_allowed.is_none()),
        })
        .collect()
}

/// The outputs a curve drives and what each does without a reading
/// (`fallbacks`), with what the service refused about each, by its
/// identifier.
pub(crate) fn fallbacks(
    curve: Option<&CurveDef>,
    config: Option<&Config>,
    controls: &[ControlInfo],
    refused: &BTreeMap<String, Vec<String>>,
    follows: &[String],
    name: &dyn Fn(&ControlInfo) -> String,
) -> Vec<Fallback> {
    let (Some(_), Some(config)) = (curve, config) else {
        return Vec::new();
    };
    follows
        .iter()
        .filter_map(|id| controls.iter().find(|each| &each.id == id))
        .map(|control| {
            let entry = config.controls.get(&control.id);
            Fallback {
                id: control.id.clone(),
                name: name(control),
                pump: entry.is_some_and(|entry| entry.role == Some(FanRole::Pump)),
                unregulated: control.no_firmware_automatic,
                fixed: match entry.and_then(|entry| entry.on_error) {
                    Some(OnError::Fixed(fixed)) => Some(f64::from(fixed)),
                    _ => None,
                },
                floor: fallback_floor(config, control),
                refused: refused.get(&control.id).cloned().unwrap_or_default(),
            }
        })
        .collect()
}

/// What the service refused about each output's error behaviour, by its
/// identifier, said in the window's language and without the path - the field
/// is the place.
pub(crate) fn refusals_said(
    issues: BTreeMap<String, Vec<Issue>>,
    locale: &Locale,
) -> BTreeMap<String, Vec<String>> {
    issues
        .into_iter()
        .map(|(control, issues)| {
            let said = issues
                .iter()
                .map(|issue| crate::words::issues::issue_said(issue, locale))
                .collect();
            (control, said)
        })
        .collect()
}

/// What a curve made for one output is called to begin with:
/// the output's name as the window writes it; nothing for
/// an output this machine does not offer, where the curve is named after its
/// kind.
pub(crate) fn output_named(
    control: Option<&str>,
    controls: &[ControlInfo],
    display_name: &dyn Fn(&ControlInfo) -> String,
) -> Option<String> {
    let control = control?;
    controls
        .iter()
        .find(|each| each.id == control)
        .map(display_name)
}

/// The code of the service's finding that a curve holds its fan still in the
/// heat (ADR-0039).
pub(crate) const CURVE_STANDSTILL: &str = "curve_standstill";

/// Whether an issue refuses the document.
pub(crate) fn denies(issue: &Issue) -> bool {
    issue.level == Level::Deny
}

/// The position a path names a curve by, and the rest of the path after it:
/// `curves[2].points` is 2 and `.points`.
fn curve_place(path: &str) -> Option<(usize, &str)> {
    let rest = path.strip_prefix("curves[")?;
    let close = rest.find(']')?;
    let at = rest.get(..close)?.parse().ok()?;
    Some((at, rest.get(close + 1..)?))
}

/// What the service warned about, by the curve it warned about
/// (ADR-0039): the position in the document that was sent
/// turned into the curve's identifier, warnings only.
pub(crate) fn curve_warnings(issues: &[Issue], sent: &[CurveDef]) -> BTreeMap<String, Vec<Issue>> {
    let mut found: BTreeMap<String, Vec<Issue>> = BTreeMap::new();
    for issue in issues {
        if denies(issue) {
            continue;
        }
        let Some(curve) = curve_place(&issue.path).and_then(|(at, _)| sent.get(at)) else {
            continue;
        };
        found
            .entry(curve.id().to_owned())
            .or_default()
            .push(issue.clone());
    }
    found
}

/// The warnings of an earlier answer that can be said of a later document as
/// they are: those about a curve the later one holds
/// unchanged, each with its path written for the later document.
pub(crate) fn carried_warnings(issues: &[Issue], from: &[CurveDef], to: &[CurveDef]) -> Vec<Issue> {
    let mut carried = Vec::new();
    for issue in issues {
        if denies(issue) {
            continue;
        }
        let Some((at, rest)) = curve_place(&issue.path) else {
            continue;
        };
        let Some(curve) = from.get(at) else {
            continue;
        };
        let Some(now) = to.iter().position(|each| each.id() == curve.id()) else {
            continue;
        };
        if to.get(now) != Some(curve) {
            continue;
        }
        carried.push(Issue {
            path: format!("curves[{now}]{rest}"),
            ..issue.clone()
        });
    }
    carried
}

/// The warnings that stand, and after them those of `brought` that are not
/// among them already.
pub(crate) fn with_brought(standing: Vec<Issue>, brought: &[Issue]) -> Vec<Issue> {
    let mut all = standing;
    for issue in brought {
        if !all.contains(issue) {
            all.push(issue.clone());
        }
    }
    all
}

/// One reading, by the identifier a curve names its sensor with:
/// none where the layout does not list the sensor, `Some(None)`
/// where it lists it and had no valid reading.
#[expect(
    clippy::option_option,
    reason = "a sensor the layout does not list and one with no reading are two answers"
)]
pub(crate) fn reading_of(
    id: &str,
    sensors: &[SensorInfo],
    now: &[Option<f64>],
) -> Option<Option<f64>> {
    let at = sensors.iter().position(|sensor| sensor.id == id)?;
    Some(now.get(at).copied().flatten())
}

/// What a curve is putting out right now, before the hardware limits it.
pub(crate) fn output_of(
    id: &str,
    stored: &[&CurveDef],
    reading: impl Fn(&str) -> Option<f64>,
) -> Option<f64> {
    let found = stored.iter().find(|each| each.id() == id)?;
    let Some(sensor) = found.sensor() else {
        return match found {
            CurveDef::Flat { percent, .. } => Some(f64::from(*percent)),
            _ => None,
        };
    };
    output_at(found, reading(sensor)?)
}

/// What the hardware makes of a percentage of this curve: the shaping of
/// the outputs that follow it (`shape`).
pub(crate) fn shape(
    curve: Option<&CurveDef>,
    config: Option<&Config>,
    controls: &[ControlInfo],
    follows: &[String],
) -> Shaping {
    match (config, curve) {
        (Some(config), Some(_)) => shaping(config, controls, follows),
        _ => nothing(),
    }
}

/// The shaping the plot and the point table draw a curve with (`against`).
pub(crate) fn against(
    curve: Option<&CurveDef>,
    config: Option<&Config>,
    controls: &[ControlInfo],
    following: &[String],
    preview: &str,
) -> Against {
    match (config, curve) {
        (Some(config), Some(_)) => shaping_against(config, controls, following, preview),
        _ => Against {
            shape: nothing(),
            preview: None,
        },
    }
}

/// What the first output following a curve is really running, where the
/// curve put it there.
pub(crate) fn driven_by(
    follows: &[String],
    controls: &[ControlInfo],
    frame: Option<&[(Option<f32>, String)]>,
) -> Option<f64> {
    let first = follows.first()?;
    let at = controls.iter().position(|control| &control.id == first)?;
    let (duty, why) = frame?.get(at)?;
    (why == "curve").then_some(duty.map(f64::from)).flatten()
}

/// Whether the service says this curve holds its fan still in the heat.
pub(crate) fn standstill_said(dangers: &[Issue]) -> bool {
    dangers
        .iter()
        .any(|said| said.code.as_deref() == Some(CURVE_STANDSTILL))
}

/// The temperatures a frame says its curves hold, by the output's place in
/// `c`, in °C (ADR-0120): none for a frame without
/// the field - nothing held, or an older service. An entry that is not a
/// finite number is left out rather than drawn: a band at NaN would be a
/// band nowhere.
pub(crate) fn held_of(frame: Option<&Frame>) -> BTreeMap<usize, f64> {
    frame.map_or_else(BTreeMap::new, |frame| {
        frame
            .h
            .iter()
            .filter(|held| held.celsius.is_finite())
            .map(|held| (held.index, f64::from(held.celsius)))
            .collect()
    })
}

/// The temperature the curve of the output at a place of the frame is
/// holding (ADR-0120).
pub(crate) fn held_at(held: &BTreeMap<usize, f64>, at: Option<usize>) -> Option<f64> {
    held.get(&at?).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warning(path: &str) -> Issue {
        serde_json::from_value(serde_json::json!({
            "path": path, "message": "falls", "level": "warn", "code": "curve_falls"
        }))
        .expect("an issue")
    }

    fn graph(id: &str, top: f32) -> CurveDef {
        serde_json::from_value(serde_json::json!({
            "type": "graph", "id": id, "name": id, "profile": "p", "sensor": "s",
            "points": [[30, 60], [60, top]]
        }))
        .expect("a graph")
    }

    /// A warning is the curve's by its identifier,
    /// read through the document it was said of.
    #[test]
    fn a_warning_belongs_to_the_curve_it_names() {
        let sent = [graph("a", 80.0), graph("b", 30.0)];
        let found = curve_warnings(&[warning("curves[1].points")], &sent);
        assert_eq!(found.keys().collect::<Vec<_>>(), ["b"]);
        let moved = [graph("b", 30.0)];
        let carried = carried_warnings(&[warning("curves[1].points")], &sent, &moved);
        assert_eq!(carried[0].path, "curves[0].points");
        let changed = [graph("b", 20.0)];
        assert_eq!(
            carried_warnings(&[warning("curves[1].points")], &sent, &changed).len(),
            0
        );
        let both = with_brought(carried.clone(), &carried);
        assert_eq!(both.len(), 1);
    }

    fn control(id: &str, zero: bool, release: bool) -> ControlInfo {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": id, "min_duty": 20.0, "supports_zero": zero,
            "stopping_needs_release": release, "writable": true
        }))
        .expect("a control")
    }

    /// `standing`, `fallbacks` and `calibrated` read the draft, and leave
    /// out an output this machine does not report; `sources` names a custom
    /// sensor by the draft's name, its identifier where it has none.
    #[test]
    fn the_outputs_of_a_curve_are_read_from_the_draft() {
        let mut config = super::super::editor::tests::config();
        config.controls.insert(
            "fan/1".to_owned(),
            hwcockpit_config::ControlConfig {
                on_error: Some(OnError::Fixed(60.0)),
                zero_rpm_allowed: Some(true),
                ..hwcockpit_config::ControlConfig::default()
            },
        );
        let curve = config.curves[0].clone();
        let controls = [control("fan/1", true, false)];
        let follows = ["fan/1".to_owned(), "fan/gone".to_owned()];
        let name = |control: &ControlInfo| format!("«{}»", control.name);
        let standing = standing(Some(&curve), Some(&config), &controls, &follows, &name);
        assert_eq!(standing.len(), 1);
        assert_eq!(standing[0].name, "«fan/1»");
        assert!(standing[0].allowed && standing[0].capable && !standing[0].pump);
        let refused = BTreeMap::from([("fan/1".to_owned(), vec!["below".to_owned()])]);
        let fallbacks = fallbacks(
            Some(&curve),
            Some(&config),
            &controls,
            &refused,
            &follows,
            &name,
        );
        assert_eq!(fallbacks[0].fixed, Some(60.0));
        assert!((fallbacks[0].floor - 20.0).abs() < 1e-9);
        assert_eq!(fallbacks[0].refused, ["below"]);
        assert!(!fallbacks[0].unregulated);
        // What the layout says of an output nothing regulates once handed
        // back (ADR-0250).
        let mut usb = control("fan/1", true, false);
        usb.no_firmware_automatic = true;
        let unregulated = super::fallbacks(
            Some(&curve),
            Some(&config),
            &[usb],
            &refused,
            &follows,
            &name,
        );
        assert!(unregulated[0].unregulated);
        assert!(!calibrated(Some(&curve), Some(&config), &follows));
        assert!(calibrated(Some(&curve), Some(&config), &[]));
        config.sensors.custom = serde_json::from_value(serde_json::json!([
            { "type": "offset", "id": "custom/a", "name": "", "sensor": "cpu/0/temp/package",
              "offset": { "kind": "absolute", "celsius": 1 } }
        ]))
        .expect("a custom sensor");
        let listed = sources(&[], Some(&config));
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "custom/a");
        assert_eq!(listed[0].kind, "temperature");
    }

    /// What the curve editor works out about a
    /// curve, case by case.
    mod editor {
        use serde_json::json;

        use super::super::*;
        use crate::curves::fixtures::{a_calibration, a_config, a_control, a_sensor, ids};

        fn ids_of(sensors: &[SensorInfo]) -> Vec<&str> {
            sensors.iter().map(|each| each.id.as_str()).collect()
        }

        /// "the sensors a curve may be given": "is the measured
        /// temperatures, and nothing else" - not a fan, not a custom sensor.
        #[test]
        fn the_hardware_is_the_measured_temperatures_alone() {
            let sensors = [
                a_sensor("cpu/0/temp/package", "temperature", "cpu/0/temp/package"),
                a_sensor("lpc/nct/fan/2", "fan", "lpc/nct/fan/2"),
                a_sensor("custom/mean", "temperature", "custom/mean"),
                a_sensor(
                    "storage/0/temp/composite",
                    "temperature",
                    "storage/0/temp/composite",
                ),
            ];
            assert_eq!(
                ids_of(&hardware(&sensors)),
                ["cpu/0/temp/package", "storage/0/temp/composite"]
            );
        }

        /// "is empty where the machine reports no temperature at all".
        #[test]
        fn the_hardware_is_empty_without_a_temperature() {
            let fan = [a_sensor("lpc/nct/fan/2", "fan", "lpc/nct/fan/2")];
            assert_eq!(hardware(&fan), Vec::<SensorInfo>::new());
        }

        fn temperature(id: &str) -> SensorInfo {
            a_sensor(id, "temperature", id)
        }

        /// "which sensor a new curve starts on": "puts the one a preset would
        /// lead with first, and keeps the rest".
        #[test]
        fn the_starting_inputs_lead_with_the_processor_and_keep_the_rest() {
            let sensors = hardware(&[
                temperature("storage/0/temp/composite"),
                temperature("cpu/0/temp/package"),
            ]);
            let order = starting_inputs(&sensors);
            assert_eq!(order.len(), 2);
            assert_eq!(order[0], "cpu/0/temp/package");
        }

        /// "names every sensor exactly once".
        #[test]
        fn the_starting_inputs_name_every_sensor_once() {
            let sensors = hardware(&[
                temperature("cpu/0/temp/package"),
                temperature("storage/0/temp/composite"),
                temperature("gpu/intel/0/temp/core"),
            ]);
            let order = starting_inputs(&sensors);
            let unique: std::collections::BTreeSet<&String> = order.iter().collect();
            assert_eq!((unique.len(), order.len()), (3, 3));
        }

        /// "is empty where there is nothing to start on".
        #[test]
        fn the_starting_inputs_are_empty_without_a_sensor() {
            assert_eq!(starting_inputs(&[]), Vec::<String>::new());
        }

        /// "how a sensor is named": "is the name the layout gives it".
        #[test]
        fn a_sensor_is_named_as_the_layout_names_it() {
            let sensors = [a_sensor("cpu/0/temp/package", "temperature", "CPU Package")];
            assert_eq!(
                name_of("cpu/0/temp/package", &sensors, &[]).as_deref(),
                Some("CPU Package")
            );
        }

        /// "is the end of the identifier where nothing names it": an
        /// imported configuration, a drive unplugged (ADR-0023).
        #[test]
        fn a_sensor_nothing_names_is_named_by_the_end_of_its_identifier() {
            let sensors = [a_sensor("cpu/0/temp/package", "temperature", "CPU Package")];
            let said = name_of("storage/9/temp/composite", &sensors, &[]).unwrap_or_default();
            assert_ne!(said, "");
            assert_ne!(said, "storage/9/temp/composite");
        }

        /// The outputs of "whether every output that follows a curve has been
        /// measured", each carrying a calibration or not.
        fn configured(measured: &[(&str, bool)]) -> Config {
            let mut config = a_config(json!({}));
            for (id, calibrated) in measured {
                config.controls.insert(
                    (*id).to_owned(),
                    hwcockpit_config::ControlConfig {
                        calibration: calibrated.then(|| a_calibration(json!({}))),
                        ..hwcockpit_config::ControlConfig::default()
                    },
                );
            }
            config
        }

        fn a_graph() -> CurveDef {
            serde_json::from_value(json!({
                "type": "graph", "id": "quiet", "name": "quiet", "profile": "p1",
                "sensor": "cpu/0/temp/package", "points": [[30, 20], [70, 60]]
            }))
            .expect("a graph")
        }

        /// "is true where all of them carry a calibration".
        #[test]
        fn a_curve_is_calibrated_where_every_follower_carries_a_calibration() {
            let config = configured(&[("pwm/0", true), ("pwm/1", true)]);
            assert!(calibrated(
                Some(&a_graph()),
                Some(&config),
                &ids(&["pwm/0", "pwm/1"])
            ));
        }

        /// "is true while there is no curve and no configuration to judge".
        #[test]
        fn a_curve_is_calibrated_while_there_is_nothing_to_judge() {
            assert!(calibrated(None, Some(&configured(&[])), &[]));
            assert!(calibrated(Some(&a_graph()), None, &[]));
        }

        /// "what a sync curve's output is called": "is the name the window
        /// shows for it".
        #[test]
        fn a_sync_curve_s_output_is_called_what_the_window_shows() {
            let controls = [a_control("pwm/0", json!({})), a_control("pwm/1", json!({}))];
            let named = |control: &ControlInfo| {
                format!("Fan {}", control.id.chars().last().unwrap_or_default())
            };
            assert_eq!(
                output_named(Some("pwm/1"), &controls, &named).as_deref(),
                Some("Fan 1")
            );
        }

        /// "is nothing where the machine has no such output": a name here
        /// would hide the sentence that says so.
        #[test]
        fn a_sync_curve_s_output_this_machine_has_not_got_is_called_nothing() {
            let controls = [a_control("pwm/0", json!({})), a_control("pwm/1", json!({}))];
            let named = |control: &ControlInfo| control.id.clone();
            assert_eq!(output_named(Some("pwm/9"), &controls, &named), None);
            assert_eq!(output_named(None, &controls, &named), None);
        }

        fn coded(code: &str) -> Issue {
            serde_json::from_value(json!({
                "path": "curves[0]", "message": "said", "level": "warn", "code": code
            }))
            .expect("an issue")
        }

        /// "whether the service has already said a curve stands still": "is
        /// true where the standstill is among what it said".
        #[test]
        fn the_standstill_is_said_where_it_is_among_what_was_said() {
            assert!(standstill_said(&[
                coded("curve_standstill"),
                coded("something_else")
            ]));
        }

        /// "is false where it said other things, or nothing".
        #[test]
        fn the_standstill_is_not_said_where_other_things_or_nothing_were() {
            assert!(!standstill_said(&[coded("something_else")]));
            assert!(!standstill_said(&[]));
        }

        fn flat(id: &str) -> CurveDef {
            serde_json::from_value(json!({
                "type": "flat", "id": id, "name": id, "profile": "p1", "percent": 40
            }))
            .expect("a fixed curve")
        }

        fn warned(path: &str, level: &str, params: serde_json::Value) -> Issue {
            let mut issue = json!({
                "path": path, "message": "falls", "level": level, "code": "curve_falls",
            });
            issue["params"] = params;
            serde_json::from_value(issue).expect("an issue")
        }

        /// "what an earlier check said, carried over to a later document":
        /// "leaves out what refuses a document, and what is about no curve".
        #[test]
        fn nothing_is_carried_that_refuses_or_is_about_no_curve() {
            let curves = [flat("a")];
            let issues = [
                warned("curves[0]", "deny", json!({})),
                warned("controls[x].params.step_up", "warn", json!({})),
                warned("curves[7].points", "warn", json!({})),
                warned("", "warn", json!({})),
            ];
            assert_eq!(carried_warnings(&issues, &curves, &curves), Vec::new());
        }

        /// "the warnings that stand, with those a store brings": "adds what is
        /// not among them, after them".
        #[test]
        fn what_a_store_brings_is_added_after_what_stands() {
            let standing = vec![warned("curves[0].points", "warn", json!({}))];
            let brought = [warned("curves[1].points", "warn", json!({}))];
            assert_eq!(
                with_brought(standing, &brought),
                [
                    warned("curves[0].points", "warn", json!({})),
                    warned("curves[1].points", "warn", json!({}))
                ]
            );
        }

        /// "takes the same place with other numbers for another finding".
        #[test]
        fn the_same_place_with_other_numbers_is_another_finding() {
            let standing = vec![warned(
                "curves[0].points",
                "warn",
                json!({ "cooler": 60, "hotter": 30 }),
            )];
            let brought = [warned(
                "curves[0].points",
                "warn",
                json!({ "cooler": 70, "hotter": 30 }),
            )];
            assert_eq!(with_brought(standing, &brought).len(), 2);
        }

        /// "what reads a custom sensor": "is empty while there is no sensor
        /// and no configuration to search" - the page waits for both.
        #[test]
        fn nothing_reads_a_sensor_while_there_is_none_to_search() {
            let speech = crate::words::Speech::new(Locale::restore(None, None, "de-DE"));
            assert_eq!(users(None, None, &*speech), Vec::new());
        }

        /// "what the service refused about an output's error behaviour": "is
        /// said in German, without the path - the field is the place".
        #[test]
        fn a_refused_fixed_duty_is_said_in_german_without_the_path() {
            let curve = a_graph();
            let config = a_config(json!({ "controls": { "pwm/0": {} } }));
            let controls = [a_control("pwm/0", json!({}))];
            let issue: Issue = serde_json::from_value(json!({
                "path": "controls[pwm/0].on_error.fixed",
                "message": "fixed duty below the control's minimum",
                "level": "deny",
                "code": "below_control_minimum",
                "params": { "minimum": 30, "found": 10 },
            }))
            .expect("an issue");
            let refused = refusals_said(
                BTreeMap::from([("pwm/0".to_owned(), vec![issue])]),
                &Locale::restore(Some("de"), None, "de-DE"),
            );
            let name = |control: &ControlInfo| control.name.clone();
            let found = fallbacks(
                Some(&curve),
                Some(&config),
                &controls,
                &refused,
                &ids(&["pwm/0"]),
                &name,
            );
            assert_eq!(
                found[0].refused,
                [
                    "Der feste Wert darf nicht unter dem Minimum des Ausgangs liegen (30 %); eingetragen sind 10 %."
                ]
            );
        }

        /// The document of "what the outputs that follow a curve make of its
        /// percentages".
        fn followed() -> (Config, [ControlInfo; 2]) {
            let config = a_config(json!({ "controls": {
                "pwm/0": { "params": { "minimum": 35 } },
                "pwm/1": { "params": { "offset": 5, "stop": 15 } },
            } }));
            let controls = [
                a_control("pwm/0", json!({})),
                a_control("pwm/1", json!({ "min_duty": 25 })),
            ];
            (config, controls)
        }

        /// "is the shaping of the outputs the store says follow this curve":
        /// the highest minimum among them, and the offset and threshold of
        /// the first that sets either. The store's answer comes as the
        /// followers themselves; that `shape` asks it for this curve alone is
        /// the caller's (`follows` in `pages/curve_editor.rs`).
        #[test]
        fn a_curve_is_shaped_by_the_outputs_that_follow_it() {
            let (config, controls) = followed();
            let follows = ids(&["pwm/0", "pwm/1"]);
            let shaped = shape(Some(&a_graph()), Some(&config), &controls, &follows);
            assert_eq!(shaped, shaping(&config, &controls, &follows));
            assert_eq!(
                (shaped.minimum, shaped.offset, shaped.stop),
                (35.0, 5.0, Some(15.0))
            );
        }

        /// "changes nothing for a curve nothing follows".
        #[test]
        fn a_curve_nothing_follows_is_shaped_by_nothing() {
            let (config, controls) = followed();
            assert_eq!(
                shape(Some(&a_graph()), Some(&config), &controls, &[]),
                nothing()
            );
        }

        /// "is nothing at all while there is no curve or no document".
        #[test]
        fn nothing_shapes_a_curve_while_there_is_no_curve_or_document() {
            let (config, controls) = followed();
            let follows = ids(&["pwm/0"]);
            assert_eq!(shape(None, Some(&config), &controls, &follows), nothing());
            assert_eq!(
                shape(Some(&a_graph()), None, &controls, &follows),
                nothing()
            );
        }

        /// The document of "what a curve is drawn against (ADR-0111)".
        fn previewed() -> (Config, [ControlInfo; 2]) {
            let config = a_config(json!({ "controls": {
                "pwm/0": { "params": { "minimum": 35 } },
                "pwm/1": { "params": { "minimum": 50 } },
            } }));
            (
                config,
                [a_control("pwm/0", json!({})), a_control("pwm/1", json!({}))],
            )
        }

        /// "is the followers' shaping, and no preview, while none is chosen".
        #[test]
        fn a_curve_is_drawn_against_its_followers_without_a_preview() {
            let (config, controls) = previewed();
            let followers = ids(&["pwm/0"]);
            let drawn = against(Some(&a_graph()), Some(&config), &controls, &followers, "");
            assert_eq!(drawn.preview, None);
            assert_eq!(drawn.shape, shaping(&config, &controls, &followers));
        }

        /// "is no preview either when the chosen output follows the curve":
        /// what a follower does is in force, not previewed.
        #[test]
        fn a_chosen_follower_is_no_preview() {
            let (config, controls) = previewed();
            let drawn = against(
                Some(&a_graph()),
                Some(&config),
                &controls,
                &ids(&["pwm/0"]),
                "pwm/0",
            );
            assert_eq!(drawn.preview, None);
            assert_eq!(drawn.shape.minimum, 35.0);
        }

        /// "is the chosen output's own shaping where it does not follow".
        #[test]
        fn a_chosen_output_that_does_not_follow_is_drawn_with_its_own_shaping() {
            let (config, controls) = previewed();
            let drawn = against(
                Some(&a_graph()),
                Some(&config),
                &controls,
                &ids(&["pwm/0"]),
                "pwm/1",
            );
            assert_eq!(drawn.preview.as_deref(), Some("pwm/1"));
            assert_eq!(drawn.shape, shaping(&config, &controls, &ids(&["pwm/1"])));
            assert_eq!(drawn.shape.minimum, 50.0);
        }

        /// "is nothing, and no preview, while there is no curve or no
        /// document".
        #[test]
        fn a_curve_is_drawn_against_nothing_while_there_is_no_curve_or_document() {
            let (config, controls) = previewed();
            let followers = ids(&["pwm/0"]);
            let empty = Against {
                shape: nothing(),
                preview: None,
            };
            assert_eq!(
                against(None, Some(&config), &controls, &followers, "pwm/1"),
                empty
            );
            assert_eq!(
                against(Some(&a_graph()), None, &controls, &followers, "pwm/1"),
                empty
            );
            assert_eq!(
                against(None, Some(&config), &controls, &followers, "").shape,
                nothing()
            );
        }
    }

    /// The temperature a curve holds, read off a frame
    /// (ADR-0120).
    mod held {
        use serde_json::json;

        use super::super::*;

        fn a_frame(parts: serde_json::Value) -> Frame {
            let mut frame = json!({ "seq": 1, "t": 0, "layout": 1, "s": [], "c": [] });
            if let (Some(base), serde_json::Value::Object(parts)) = (frame.as_object_mut(), parts) {
                base.extend(parts);
            }
            serde_json::from_value(frame).expect("a frame")
        }

        /// "has none for a frame without the field: nothing held, or an older
        /// service".
        #[test]
        fn a_frame_without_the_field_holds_nothing() {
            assert_eq!(held_of(Some(&a_frame(json!({})))).len(), 0);
            assert_eq!(held_of(Some(&a_frame(json!({ "h": [] })))).len(), 0);
            assert_eq!(held_of(None).len(), 0);
            assert_eq!(held_at(&held_of(Some(&a_frame(json!({})))), Some(0)), None);
        }

        /// "names each by its output's place in c, in °C". A place before
        /// the first has no `usize` to be.
        #[test]
        fn a_held_temperature_is_named_by_its_output_s_place() {
            let frame = a_frame(json!({
                "c": [[40, "curve"], [null, "hardware"], [55, "curve"]],
                "h": [{ "index": 0, "celsius": 52 }, { "index": 2, "celsius": 61.5 }],
            }));
            let held = held_of(Some(&frame));
            assert_eq!(held_at(&held, Some(0)), Some(52.0));
            assert_eq!(held_at(&held, Some(1)), None);
            assert_eq!(held_at(&held, Some(2)), Some(61.5));
            assert_eq!(held_at(&held, None), None);
            assert_eq!(held_at(&held_of(None), Some(0)), None);
        }

        /// "leaves out an entry that is no temperature at a place": a band at
        /// NaN would be a band nowhere. JSON brings no NaN and the place is a
        /// whole number by its type, so the frame is built here.
        #[test]
        fn an_entry_that_is_no_temperature_is_left_out() {
            let mut frame = a_frame(json!({
                "h": [{ "index": 0, "celsius": 0 }, { "index": 2, "celsius": 47 }],
            }));
            if let Some(first) = frame.h.first_mut() {
                first.celsius = f32::NAN;
            }
            assert_eq!(
                held_of(Some(&frame)).into_iter().collect::<Vec<_>>(),
                [(2, 47.0)]
            );
        }
    }
}
