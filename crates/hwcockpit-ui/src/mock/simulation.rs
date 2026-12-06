// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the made-up machine reads and drives at a given second: every
//! output's duty decided as the frame's reasons say it is - left to the
//! board or following a curve -, each fan's tachometer following the duty
//! its output runs at, and the temperature a curve with a hysteresis holds
//! (ADR-0120), stepped once per frame.
//!
//! The made-up service with no parameter in its address has no output
//! another program wrote to, nothing on the workbench, nothing handed to the
//! BIOS, no emergency, a chip that is proven, no stale reading, and an hour
//! of readings with no minutes before it; the switches add the rest - the
//! output another program took and SYSTIN gone stale in `limited` among
//! them. A sketch and not the engine: `crates/hwcockpit-engine/src/regulation.rs`
//! is what the fans really obey.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::collections::{BTreeSet, HashMap};

use hwcockpit_config::{
    Config, CurveDef, CustomSensor, Hysteresis, MixOperation, Mode, OnError, Output, Point,
    SensorOffset, SyncOffset,
};
use serde_json::{Value, json};

use super::address::{
    Address, GAP_BACK_MIN, OutputsWord, PEAK_BACK_MIN, PEAK_K, PEAK_S, Scenario, Tiers, WritingWord,
};
use super::machine::{
    FANS, LPC, Probe, Stale, board_duty, controls, duty_for_rpm, probes, stale_of,
};
use super::signals::{clamp, float, maybe, moment, number, quantise, round};

/// A duty and the reason it was decided, as a frame carries it.
pub(crate) type Decided = (Option<f64>, &'static str);

/// How deep curves may refer to one another before the answer is "no
/// reading".
const DEPTH: u32 = 8;

/// The duty a fan runs at once another program has taken its output.
const FOREIGN_DUTY: f64 = 55.0;

/// How many seconds before its first frame the curves began holding a
/// temperature: the service was running before the window opened.
const HELD_SINCE: i64 = 180;

/// What the curve of one output holds: the curve as it was when the
/// temperature was taken, and the temperature.
#[derive(Debug, Clone)]
struct Held {
    curve: CurveDef,
    celsius: f64,
}

/// One output of the layout, as the simulation needs it.
#[derive(Debug, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "four facts of the layout that hold apart, each read where the service reads it"
)]
struct Control {
    id: String,
    writable: bool,
    /// Marked `writing: "unproven"` in the layout (ADR-0173).
    unproven: bool,
    /// Whether it has a speed sensor of its own.
    tachometer: bool,
    /// Whether nothing regulates it once handed back
    /// (`no_firmware_automatic`): without a reading it runs at full where no
    /// fixed duty is stored (ADR-0250).
    unregulated: bool,
}

/// An output held on the workbench, at this duty (`Bench`): `reason` is what
/// the frame says of it - `calibration` for a calibration and an
/// identification, which the service reports the same way, `proof` while a
/// proof run drives it (ADR-0173). `follows` is false for a write that lands
/// where the fan does not feel it - a chip's map that is wrong,
/// `--mock-proof=fails`: the frame says the duty, and the fan turns where its
/// board has it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Bench {
    pub(crate) control: String,
    pub(crate) duty: f64,
    pub(crate) reason: &'static str,
    pub(crate) follows: bool,
}

impl Bench {
    /// A calibration's or an identification's: said as `calibration`, the
    /// fan following.
    pub(crate) fn measuring(control: &str, duty: f64) -> Self {
        Self {
            control: control.to_owned(),
            duty,
            reason: "calibration",
            follows: true,
        }
    }
}

/// The made-up machine's state.
#[expect(
    clippy::struct_excessive_bools,
    reason = "switches of the made-up service that hold apart, each answering a request of \
              its own - released, every output at full (ADR-0223) and the rest"
)]
pub(crate) struct Simulation {
    /// The stored configuration the outputs are decided by.
    config: Config,
    /// The hardware's sensors, in the order of the layout.
    hardware: Vec<Probe>,
    /// The made-up AMD's SMU table (`smu.rs`, ADR-0183): in the layout only
    /// while `general.smu_table` is on, after the hardware.
    smu: Vec<Probe>,
    /// The board's embedded controller's sensors (`ec.rs`, ADR-0181): in the
    /// layout only while `general.embedded_controller` is on.
    embedded: Vec<Probe>,
    /// The notebook's fans read through its firmware (`notebook.rs`,
    /// ADR-0185): from the start on the listed notebook, on another only
    /// while `general.asus_firmware_fans` is on; after the EC's.
    notebook: Vec<Probe>,
    /// Whether the notebook is listed: its fans need no switch.
    notebook_listed: bool,
    /// The sensors of the programs allowed to deliver their own (ADR-0214):
    /// they follow `api_clients` of the configuration (`external.rs`).
    external: Vec<Probe>,
    /// Where each sensor of `hardware`, `smu`, `embedded` and `notebook`
    /// stands in the four laid end to end, by identifier.
    places: HashMap<String, usize>,
    /// The outputs, as the layout lists them.
    controls: Vec<Control>,
    /// The outputs as the layout describes them.
    described: Vec<Value>,
    /// What each output's curve holds, by the output.
    held: HashMap<String, Held>,
    /// The second `held` stands for; nothing before the first frame.
    stepped_at: Option<i64>,
    /// How the history before the hour is kept.
    tiers: Tiers,
    /// The second the made-up service started: what the gap and the peak
    /// of `--mock-history=minutes` are counted from.
    started: i64,
    /// The switches it was made with (`address.rs`): the scenario, which
    /// outputs the machine has.
    address: Address,
    /// Whether every output is handed to its board by request (ADR-0037): from
    /// the start under `--mock-scenario=throttling`, which is how that scenario
    /// has nothing for the emergency rule to move (`released`).
    pub(crate) released: bool,
    /// Whether every output was run at full on request, in a run whose saved
    /// state could not be read (`controls.full`, ADR-0223): under
    /// `--mock-scenario=unreadable` once somebody pressed the band's button.
    pub(crate) all_full: bool,
    /// Whether the board's chip waits for consent to its first takeover
    /// (ADR-0173): from the start under `--mock-writing=ec` until `consent`.
    unconsented: bool,
    /// The outputs whose takeover somebody agreed to although nothing can
    /// check them beforehand (ADR-0252; `consent_output`): none at the start.
    consented_outputs: BTreeSet<String>,
    /// The output on the workbench and the duty it is held at, while an
    /// identification, a calibration or a proof run drives it (`bench`).
    pub(crate) bench: Option<Bench>,
    /// The outputs another program is writing to (`foreign`, ADR-0065):
    /// none on the made-up machine.
    pub(crate) foreign: Vec<String>,
    /// Those of them whose hand-back after the foreign write was refused,
    /// left with the other program (`foreign_unreturned`, ADR-0272): the
    /// rear case fan under `--mock-scenario=unreturned`, until somebody takes
    /// it back.
    pub(crate) unreturned: Vec<String>,
    /// The outputs given up on after their writes kept failing (`undriveable`,
    /// ADR-0223): the rear case fan under `--mock-scenario=undriveable` and
    /// `unreached`, until somebody takes it back.
    pub(crate) undriveable: Vec<String>,
    /// The readings that are stale and not missing, by identifier
    /// (`stale_of`).
    stale: Vec<Stale>,
}

impl std::fmt::Debug for Simulation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Simulation")
            .field("sensors", &self.hardware.len())
            .field("stepped_at", &self.stepped_at)
            .finish_non_exhaustive()
    }
}

/// A linear curve's duty at a temperature: flat beyond its ends.
fn linear_at(min_celsius: f64, max_celsius: f64, min: f64, max: f64, celsius: f64) -> f64 {
    if max_celsius <= min_celsius {
        return if celsius < min_celsius { min } else { max };
    }
    let share = clamp(
        (celsius - min_celsius) / (max_celsius - min_celsius),
        0.0,
        1.0,
    );
    min + share * (max - min)
}

/// A graph curve's duty at a temperature: flat beyond its ends, straight
/// between points.
#[expect(
    clippy::float_cmp,
    reason = "two points at the same temperature are a step"
)]
fn graph_at(points: &[Point], celsius: f64) -> Option<f64> {
    let first = points.first()?;
    let last = points.last()?;
    if celsius <= f64::from(first.celsius) {
        return Some(f64::from(first.percent));
    }
    if celsius >= f64::from(last.celsius) {
        return Some(f64::from(last.percent));
    }
    for pair in points.windows(2) {
        let (x0, y0) = (f64::from(pair[0].celsius), f64::from(pair[0].percent));
        let (x1, y1) = (f64::from(pair[1].celsius), f64::from(pair[1].percent));
        if celsius <= x1 {
            return Some(if x1 == x0 {
                y1
            } else {
                y0 + ((y1 - y0) * (celsius - x0)) / (x1 - x0)
            });
        }
    }
    Some(f64::from(last.percent))
}

/// The duty of a curve that holds a temperature, at that temperature.
fn holding_at(curve: &CurveDef, celsius: f64) -> Option<f64> {
    match curve {
        CurveDef::Graph { points, .. } => graph_at(points, celsius),
        CurveDef::Linear {
            min_celsius,
            max_celsius,
            min_percent,
            max_percent,
            ..
        } => Some(linear_at(
            f64::from(*min_celsius),
            f64::from(*max_celsius),
            f64::from(*min_percent),
            f64::from(*max_percent),
            celsius,
        )),
        _ => None,
    }
}

/// The hysteresis of a curve that may hold a temperature.
fn hysteresis_of(curve: &CurveDef) -> Option<&Hysteresis> {
    match curve {
        CurveDef::Graph { hysteresis, .. } | CurveDef::Linear { hysteresis, .. } => {
            Some(hysteresis)
        }
        _ => None,
    }
}

/// What a curve holds after one more reading, by the engine's rule.
fn held_after(curve: &CurveDef, previous: Option<f64>, reading: f64) -> f64 {
    let Some(hysteresis) = hysteresis_of(curve) else {
        return reading;
    };
    if hysteresis.ignore_at_limits {
        let ends: Vec<f64> = match curve {
            CurveDef::Linear {
                min_celsius,
                max_celsius,
                ..
            } => vec![f64::from(*min_celsius), f64::from(*max_celsius)],
            CurveDef::Graph { points, .. } => points
                .iter()
                .map(|point| f64::from(point.celsius))
                .collect(),
            _ => Vec::new(),
        };
        let lowest = ends.iter().copied().fold(f64::INFINITY, f64::min);
        let highest = ends.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if !ends.is_empty() && (reading <= lowest || reading >= highest) {
            return reading;
        }
    }
    match previous {
        Some(previous) if (reading - previous).abs() < f64::from(hysteresis.celsius) => previous,
        _ => reading,
    }
}

/// Combines readings the way a mix does.
fn mixed(operation: MixOperation, values: &[f64]) -> Option<f64> {
    let (&first, rest) = values.split_first()?;
    let count = float(values.len());
    Some(match operation {
        MixOperation::Max => values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        MixOperation::Min => values.iter().copied().fold(f64::INFINITY, f64::min),
        MixOperation::Average => values.iter().fold(0.0, |sum, value| sum + value) / count,
        MixOperation::Sum => values.iter().fold(0.0, |sum, value| sum + value),
        MixOperation::Subtract => rest.iter().fold(first, |left, value| left - value),
    })
}

/// Every value, or nothing where one of them is missing (`all`).
fn all(values: Vec<Option<f64>>) -> Option<Vec<f64>> {
    values.into_iter().collect()
}

/// What a sensor of `kind` can read that a curve follows (ADR-0206).
fn plausible_for(kind: &str) -> Option<(f64, f64)> {
    match kind {
        "temperature" => Some((-40.0, 125.0)),
        "load" => Some((0.0, 100.0)),
        _ => None,
    }
}

/// The sensor a curve reads, where it reads one.
fn sensor_of(curve: &CurveDef) -> Option<&str> {
    match curve {
        CurveDef::Graph { sensor, .. }
        | CurveDef::Linear { sensor, .. }
        | CurveDef::Trigger { sensor, .. }
        | CurveDef::Auto { sensor, .. } => Some(sensor),
        _ => None,
    }
}

/// Whether a curve writes revolutions rather than per cent (F-017).
fn in_rpm(curve: &CurveDef) -> bool {
    matches!(
        curve,
        CurveDef::Graph {
            output: Output::Rpm,
            ..
        } | CurveDef::Linear {
            output: Output::Rpm,
            ..
        } | CurveDef::Flat {
            output: Output::Rpm,
            ..
        } | CurveDef::Trigger {
            output: Output::Rpm,
            ..
        } | CurveDef::Auto {
            output: Output::Rpm,
            ..
        }
    )
}

impl Simulation {
    /// The made-up machine at `started` (seconds), deciding its outputs by
    /// `config`.
    pub(crate) fn new(started: f64, config: Config, address: Address) -> Self {
        let hardware = probes(started, address);
        let smu = super::smu::probes(address.cpu);
        let embedded = super::ec::probes(address.ec);
        let notebook = super::notebook::probes(address.notebook);
        let external = super::external::probes(&config.api_clients);
        let places = hardware
            .iter()
            .chain(&smu)
            .chain(&embedded)
            .chain(&notebook)
            .enumerate()
            .map(|(place, probe)| (probe.id.clone(), place))
            .collect();
        let mut described = controls(address.outputs, address.usb, address.graphics);
        // `--mock-writing=unproven` and `ec`: every output of the board's
        // chip carries the mark, where the outputs are writable at all
        // (`with_outputs` takes it off).
        if address.writing != WritingWord::Proven && address.outputs == OutputsWord::All {
            for control in &mut described {
                if control["id"]
                    .as_str()
                    .is_some_and(|id| id.starts_with(&format!("{LPC}/")))
                {
                    control["writing"] = json!("unproven");
                }
            }
        }
        let controls = described
            .iter()
            .map(|control| Control {
                id: control["id"].as_str().unwrap_or_default().to_owned(),
                writable: control["writable"].as_bool().unwrap_or(false),
                unproven: control["writing"] == "unproven",
                tachometer: control
                    .get("tachometer")
                    .is_some_and(|value| !value.is_null()),
                unregulated: control["no_firmware_automatic"] == true,
            })
            .collect();
        Self {
            config,
            hardware,
            smu,
            embedded,
            notebook,
            notebook_listed: super::notebook::listed(address.notebook),
            external,
            places,
            controls,
            described,
            held: HashMap::new(),
            stepped_at: None,
            tiers: Tiers::Hour,
            #[expect(clippy::cast_possible_truncation, reason = "whole seconds since 1970")]
            started: started as i64,
            address,
            released: address.scenario == Scenario::Throttling,
            all_full: false,
            unconsented: address.writing == WritingWord::Ec,
            consented_outputs: BTreeSet::new(),
            bench: None,
            foreign: Vec::new(),
            unreturned: Vec::new(),
            undriveable: if super::given_up::given_up_in(address.scenario) {
                vec![super::given_up::output()]
            } else {
                Vec::new()
            },
            stale: stale_of(address.scenario, started),
        }
    }

    /// The same machine keeping its history as `tiers` says.
    pub(crate) fn with_tiers(self, tiers: Tiers) -> Self {
        Self { tiers, ..self }
    }

    /// How the history before the hour is kept.
    pub(crate) fn tiers(&self) -> Tiers {
        self.tiers
    }

    /// The stored configuration.
    pub(crate) fn config(&self) -> &Config {
        &self.config
    }

    /// Takes a configuration stored anew: the outputs follow it from the
    /// next decision.
    ///
    /// The switches of the hardware's readings and the approvals of the
    /// programs come with it: the SMU table's six sensors after the
    /// hardware's, the EC's five, the notebook's fans and the programs'
    /// sensors join the layout or leave it.
    pub(crate) fn set_config(&mut self, config: Config) {
        if config.api_clients != self.config.api_clients {
            self.external = super::external::probes(&config.api_clients);
        }
        self.config = config;
    }

    /// Whether the made-up AMD's SMU table is switched on.
    pub(crate) fn smu_on(&self) -> bool {
        self.config.general.smu_table
    }

    /// Whether the board's embedded controller is switched on.
    pub(crate) fn embedded_on(&self) -> bool {
        self.config.general.embedded_controller
    }

    /// Whether the notebook's fans are read: on the listed notebook always,
    /// on another while `general.asus_firmware_fans` is on.
    pub(crate) fn notebook_on(&self) -> bool {
        self.notebook_listed || self.config.general.asus_firmware_fans
    }

    /// The groups of the machine's sensors in the layout's order, each empty
    /// while it is switched off: the hardware, the SMU table, the EC, the
    /// notebook's fans and the programs' sensors.
    fn groups(&self) -> [&[Probe]; 5] {
        let none: &[Probe] = &[];
        [
            &self.hardware,
            if self.smu_on() { &self.smu } else { none },
            if self.embedded_on() {
                &self.embedded
            } else {
                none
            },
            if self.notebook_on() {
                &self.notebook
            } else {
                none
            },
            &self.external,
        ]
    }

    /// What makes the layout beyond the hardware (`key` in `rebuild`): the
    /// sensors switched or allowed in, and the custom sensors, by
    /// identifier and name. The layout's number moves on where it changes.
    pub(crate) fn layout_key(&self) -> Vec<(String, String)> {
        self.groups()[1..]
            .iter()
            .flat_map(|group| group.iter())
            .map(|probe| {
                (
                    probe.id.clone(),
                    probe.info["name"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .chain(
                self.customs()
                    .iter()
                    .map(|custom| (custom.id().to_owned(), custom.name().to_owned())),
            )
            .collect()
    }

    /// The custom sensors of the configuration (ADR-0022).
    fn customs(&self) -> &[CustomSensor] {
        &self.config.sensors.custom
    }

    /// The sensors of the machine in the layout, in its order (`groups`).
    fn listed(&self) -> impl Iterator<Item = &Probe> {
        self.groups().into_iter().flat_map(|group| group.iter())
    }

    /// How many of them there are.
    fn listed_count(&self) -> usize {
        self.groups().iter().map(|group| group.len()).sum()
    }

    /// The sensor of the machine at a column of the layout.
    fn listed_at(&self, column: usize) -> Option<&Probe> {
        let mut column = column;
        for group in self.groups() {
            if let Some(probe) = group.get(column) {
                return Some(probe);
            }
            column -= group.len();
        }
        None
    }

    /// A sensor of the machine by its identifier, listed or not (the probes
    /// hold the switched ones either way, and the programs' while they are
    /// allowed).
    fn probe(&self, id: &str) -> Option<&Probe> {
        let Some(&at) = self.places.get(id) else {
            return self.external.iter().find(|probe| probe.id == id);
        };
        self.hardware
            .iter()
            .chain(&self.smu)
            .chain(&self.embedded)
            .chain(&self.notebook)
            .nth(at)
    }

    /// How many sensors the layout lists: the machine's, then the custom
    /// sensors.
    fn sensor_count(&self) -> usize {
        self.listed_count() + self.customs().len()
    }

    /// The identifiers of the layout's sensors, in its order.
    fn sensor_ids(&self) -> Vec<&str> {
        self.listed()
            .map(|probe| probe.id.as_str())
            .chain(self.customs().iter().map(CustomSensor::id))
            .collect()
    }

    /// The layout as it stands: the machine's sensors, then the custom
    /// sensors, and the outputs.
    pub(crate) fn layout(&self, number: u64) -> Value {
        let sensors: Vec<Value> = self
            .listed()
            .map(|probe| probe.info.clone())
            .chain(self.customs().iter().map(
                |custom| json!({ "id": custom.id(), "kind": "temperature", "name": custom.name() }),
            ))
            .collect();
        json!({ "layout": number, "sensors": sensors, "controls": self.described })
    }

    /// The mode the profile in force gives an output; `auto` where it names
    /// none.
    fn mode_of(&self, control: &str) -> Mode {
        let config = &self.config;
        config
            .profiles
            .iter()
            .find(|profile| Some(&profile.id) == config.active_profile.as_ref())
            .and_then(|profile| profile.assignments.get(control))
            .cloned()
            .unwrap_or(Mode::Auto)
    }

    /// A curve of the configuration, by its identifier.
    fn curve(&self, id: &str) -> Option<&CurveDef> {
        self.config.curves.iter().find(|curve| curve.id() == id)
    }

    /// Whether the profile in force drives an output, by a curve or by hand.
    fn driven(&self, id: &str) -> bool {
        !matches!(self.mode_of(id), Mode::Auto)
    }

    /// Whether one output waits for consent to its chip's first takeover.
    fn awaits(&self, control: &Control) -> bool {
        self.unconsented && control.unproven && control.writable && self.driven(&control.id)
    }

    /// Whether one output waits for its calibration, as the
    /// service plans it: a mark, a speed sensor, no pump, no calibration.
    fn waits(&self, control: &Control) -> bool {
        if !control.unproven || !control.writable || control.id.starts_with("hid/") {
            return false;
        }
        let stored = self.config.controls.get(&control.id);
        let sensor =
            control.tachometer || stored.is_some_and(|stored| stored.paired_sensor.is_some());
        self.driven(&control.id)
            && sensor
            && stored.is_none_or(|stored| stored.role != Some(hwcockpit_config::FanRole::Pump))
            && stored.is_none_or(|stored| stored.calibration.is_none())
    }

    /// Whether the plan keeps one output with its board because it waits for
    /// a consent to its takeover and nothing can check it beforehand, as the
    /// service plans it (ADR-0252; `uncheckable` in
    /// `crates/hwcockpit-engine/src/plan.rs`): one the profile drives and that
    /// waits so ([`Simulation::waits_for_its_consent`]).
    fn uncheckable_output(&self, control: &Control) -> bool {
        self.driven(&control.id) && self.waits_for_its_consent(control)
    }

    /// Whether one output waits for a consent of its own, with a curve or
    /// without, as the service lists it (decided on 2026-11-21;
    /// `waiting_for_consent` in `crates/hwcockpitd/src/control.rs`): a mark of
    /// the board's chip, a pump or no speed sensor, nobody's consent -
    /// neither to it nor, behind an EC window, to the chip, which counts for
    /// it and is asked first.
    fn waits_for_its_consent(&self, control: &Control) -> bool {
        if !control.unproven
            || !control.writable
            || control.id.starts_with("hid/")
            || control.id.starts_with("gpu/")
            || self.address.writing == WritingWord::Ec
            || self.consented_outputs.contains(&control.id)
        {
            return false;
        }
        let stored = self.config.controls.get(&control.id);
        let sensor =
            control.tachometer || stored.is_some_and(|stored| stored.paired_sensor.is_some());
        let pump =
            stored.is_some_and(|stored| stored.role == Some(hwcockpit_config::FanRole::Pump));
        pump || !sensor
    }

    /// Whether the plan keeps one output with its board, waiting: for consent
    /// to its chip's takeover (ADR-0173), for its calibration (S2), for a
    /// consent of its own (ADR-0252) or for its device's proof (ADR-0182).
    fn held_back(&self, control: &Control) -> bool {
        self.awaits(control)
            || self.waits(control)
            || self.uncheckable_output(control)
            || self.unproven_usb(control)
    }

    /// Whether one output is a USB device's that waits for its proof, driven
    /// by the profile in force.
    fn unproven_usb(&self, control: &Control) -> bool {
        control.id.starts_with("hid/")
            && control.unproven
            && control.writable
            && self.driven(&control.id)
    }

    /// The outputs that wait for their calibration, for the status's
    /// `unchecked` (`unchecked`): not those that wait for consent first.
    pub(crate) fn unchecked(&self) -> Vec<String> {
        self.controls
            .iter()
            .filter(|control| !self.awaits(control) && self.waits(control))
            .map(|control| control.id.clone())
            .collect()
    }

    /// The outputs that wait for a consent of their own because nothing can
    /// check them beforehand, for the status's `uncheckable` (ADR-0252) -
    /// every one, whether the profile drives it or not, as the service lists
    /// them (decided on 2026-11-21): the made-up service's consent is given
    /// for these, as the service's is.
    pub(crate) fn uncheckable(&self) -> Vec<String> {
        self.controls
            .iter()
            .filter(|control| self.waits_for_its_consent(control))
            .map(|control| control.id.clone())
            .collect()
    }

    /// Whether the output `id` waits for a consent of its own, by the list
    /// the status names (`uncheckable`): the bench refuses to identify or
    /// calibrate it, as the service asks `Board::waits_for_consent`.
    pub(crate) fn waits_for_consent(&self, id: &str) -> bool {
        self.controls
            .iter()
            .any(|control| control.id == id && self.waits_for_its_consent(control))
    }

    /// The reason a frame gives the output `id` another program writes to
    /// (ADR-0065): `foreign_unreturned` where its hand-back after the write
    /// was refused and it is left with that program (ADR-0272;
    /// `left_with_another` in `crates/hwcockpitd/src/control.rs`), `foreign`
    /// otherwise.
    fn foreign_reason(&self, id: &str) -> &'static str {
        if self.unreturned.iter().any(|left| left == id) {
            "foreign_unreturned"
        } else {
            "foreign"
        }
    }

    /// What holds the output `id` back from the bench, in the service's
    /// order: its chip's consent, its own where `own` asks it - an
    /// identification and a calibration, not the proof run (ADR-0252) -, its
    /// device's proof.
    pub(crate) fn bench_held(&self, id: &str, own: bool) -> super::bench::Held {
        super::bench::Held::of(
            self.held_for_consent(id),
            own && self.waits_for_consent(id),
            self.held_for_proof(id),
        )
    }

    /// Somebody agreed to the takeover of one output nothing can check
    /// beforehand (`consent_output`, ADR-0252): it follows its profile from
    /// the next second.
    pub(crate) fn consent_output(&mut self, id: &str) {
        self.consented_outputs.insert(id.to_owned());
    }

    /// Whether somebody agreed to the takeover of that output (ADR-0252).
    pub(crate) fn output_consented(&self, id: &str) -> bool {
        self.consented_outputs.contains(id)
    }

    /// The outputs that wait for consent to their chip's first takeover, for
    /// the status's `awaiting_consent` (`awaiting`).
    pub(crate) fn awaiting(&self) -> Vec<String> {
        self.controls
            .iter()
            .filter(|control| self.awaits(control))
            .map(|control| control.id.clone())
            .collect()
    }

    /// The USB outputs that wait for their device's proof, for the status's
    /// `unproven` (`unproven`).
    pub(crate) fn unproven(&self) -> Vec<String> {
        self.controls
            .iter()
            .filter(|control| self.unproven_usb(control))
            .map(|control| control.id.clone())
            .collect()
    }

    /// Whether nothing may write to an output of the board's chip yet: the
    /// chip waits for consent.
    pub(crate) fn held_for_consent(&self, id: &str) -> bool {
        self.unconsented
            && !id.starts_with("gpu/")
            && self
                .controls
                .iter()
                .any(|control| control.id == id && control.unproven)
    }

    /// Whether only a proof run may write to an output: a USB device's, not
    /// proven here.
    pub(crate) fn held_for_proof(&self, id: &str) -> bool {
        self.controls.iter().any(|control| {
            control.id == id
                && control.id.starts_with("hid/")
                && control.unproven
                && control.writable
        })
    }

    /// The board's chip proven on this machine by a proof run that passed
    /// (`prove`, ADR-0173): its outputs lose `writing: "unproven"`, and with it
    /// none of them waits for its calibration any more. The layout keeps its
    /// number - nothing was enumerated again.
    pub(crate) fn prove(&mut self) {
        self.unmark(
            |id| !id.starts_with("hid/") && !id.starts_with("gpu/"),
            false,
        );
    }

    /// The card's model proven by a proof run on its cooler (`prove_card`,
    /// ADR-0188): the cooler loses its mark and becomes writable.
    pub(crate) fn prove_card(&mut self) {
        self.unmark(|id| id.starts_with("gpu/"), true);
    }

    /// The USB cooler proven by a proof run on one of its outputs (`prove_usb`,
    /// ADR-0182): both lose their mark, and follow their profile from the next
    /// second.
    pub(crate) fn prove_usb(&mut self) {
        self.unmark(|id| id.starts_with("hid/"), false);
    }

    /// Takes the mark off the marked outputs `which` picks, making them
    /// writable where `writable` (`unmarked`).
    fn unmark(&mut self, which: impl Fn(&str) -> bool, writable: bool) {
        for (control, described) in self.controls.iter_mut().zip(self.described.iter_mut()) {
            if !which(&control.id) || !control.unproven {
                continue;
            }
            control.unproven = false;
            if let Some(described) = described.as_object_mut() {
                described.remove("writing");
                if writable {
                    described.insert("writable".to_owned(), Value::Bool(true));
                }
            }
            if writable {
                control.writable = true;
            }
        }
    }

    /// Whether an output carries the mark `writing: "unproven"`.
    pub(crate) fn unproven_output(&self, id: &str) -> bool {
        self.controls
            .iter()
            .any(|control| control.id == id && control.unproven)
    }

    /// Somebody agreed to the board's chip's first takeover (`consent`).
    pub(crate) fn consent(&mut self) {
        self.unconsented = false;
    }

    /// Whether the board's chip waits for consent - for `system.info`
    /// (`unconsented`).
    pub(crate) fn unconsented(&self) -> bool {
        self.unconsented
    }

    /// Where an output stands in the layout, and whether it is writable.
    pub(crate) fn output(&self, id: &str) -> Option<(usize, bool)> {
        self.controls
            .iter()
            .position(|control| control.id == id)
            .map(|at| (at, self.controls[at].writable))
    }

    /// Whether the profile in force regulates nothing: there is none, or it
    /// leaves every output to its hardware.
    pub(crate) fn regulates_nothing(&self) -> bool {
        let config = &self.config;
        config
            .profiles
            .iter()
            .find(|profile| Some(&profile.id) == config.active_profile.as_ref())
            .is_none_or(|profile| {
                profile
                    .assignments
                    .values()
                    .all(|mode| matches!(mode, Mode::Auto))
            })
    }

    /// How many outputs the emergency rule holds at second `t` (`moved`).
    pub(crate) fn moved(&self, t: i64) -> usize {
        self.decisions_at(t)
            .iter()
            .filter(|(_, why)| *why == "emergency")
            .count()
    }

    /// One cycle's decisions: each output's duty and reason (a frame's
    /// `c`).
    pub(crate) fn decisions_at(&self, t: i64) -> Vec<Decided> {
        (0..self.controls.len())
            .map(|index| self.decide(index, t, 0))
            .collect()
    }

    /// What one sensor reads in a cycle with the decisions `c` (a frame's
    /// `s`): a fan follows the duty its output runs at, and an output left to
    /// its board runs at the board's.
    pub(crate) fn reading_at(&self, column: usize, t: i64, c: &[Decided]) -> Option<f64> {
        let second = moment(t);
        // An output whose write the fan does not feel turns where its board
        // has it, whatever the frame says it was driven to (`Bench`).
        let unfelt = self
            .bench
            .as_ref()
            .filter(|bench| !bench.follows)
            .and_then(|bench| {
                self.controls
                    .iter()
                    .position(|control| control.id == bench.control)
            });
        let duty = |output: usize| -> f64 {
            match c.get(output) {
                Some((Some(value), _)) if unfelt != Some(output) => *value,
                Some((None, "foreign" | "foreign_unreturned")) if unfelt != Some(output) => {
                    FOREIGN_DUTY
                }
                _ => board_duty(second),
            }
        };
        if let Some(probe) = self.listed_at(column) {
            return (probe.read)(second, &duty);
        }
        let custom = self.customs().get(column - self.listed_count())?;
        self.sensor_at(custom.id(), t, 0)
    }

    /// One cycle's readings: the sensors in layout order, then each
    /// output's duty and reason.
    pub(crate) fn readings_at(&self, t: i64) -> (Vec<Option<f64>>, Vec<Decided>) {
        let c = self.decisions_at(t);
        let s = (0..self.sensor_count())
            .map(|column| self.reading_at(column, t, &c))
            .collect();
        (s, c)
    }

    /// Moves what the curves hold on to second `t` (`step`): the first call
    /// works through the three minutes before it as well, a call for a second
    /// already stood for changes nothing.
    pub(crate) fn step(&mut self, t: i64) {
        let from = self
            .stepped_at
            .map_or(t - HELD_SINCE, |stepped| stepped + 1);
        for second in from..=t {
            self.hold(second);
        }
        if from <= t {
            self.stepped_at = Some(t);
        }
    }

    /// The curve an output follows in the profile in force, where it is one
    /// that holds a temperature: a graph or a linear curve with a hysteresis,
    /// followed directly.
    fn holding(&self, control: &str) -> Option<&CurveDef> {
        let Mode::Curve { curve } = self.mode_of(control) else {
            return None;
        };
        let curve = self.curve(&curve)?;
        hysteresis_of(curve)
            .filter(|hysteresis| hysteresis.celsius > 0.0)
            .map(|_| curve)
    }

    /// One reading more for every curve that holds a temperature.
    fn hold(&mut self, t: i64) {
        for index in 0..self.controls.len() {
            let id = self.controls[index].id.clone();
            let next = self.holding(&id).and_then(|curve| {
                let reading = self.sensor_at(sensor_of(curve)?, t, 0)?;
                let before = self
                    .held
                    .get(&id)
                    .filter(|held| held.curve == *curve)
                    .map(|held| held.celsius);
                Some(Held {
                    curve: curve.clone(),
                    celsius: held_after(curve, before, reading),
                })
            });
            match next {
                // No curve that holds anything, or no reading: the output is
                // blind at once and holds nothing.
                None => {
                    self.held.remove(&id);
                }
                Some(held) => {
                    self.held.insert(id, held);
                }
            }
        }
    }

    /// What the frame of second `t` says each output's curve holds
    /// (`Frame.h`); nothing where no output follows such a curve.
    pub(crate) fn held_at(&self, t: i64, c: &[Decided]) -> Option<Value> {
        if self.stepped_at != Some(t) {
            return None;
        }
        let listed: Vec<Value> = self
            .controls
            .iter()
            .enumerate()
            .filter_map(|(index, control)| {
                let held = self.held.get(&control.id)?;
                self.holding(&control.id)?;
                (c.get(index)?.1 == "curve")
                    .then(|| json!({ "index": index, "celsius": number(held.celsius) }))
            })
            .collect();
        (!listed.is_empty()).then_some(Value::Array(listed))
    }

    /// What is the matter with each value of a cycle that is not valid
    /// (`Frame.q`, ADR-0117): stale, with its last value and since when, for
    /// the readings `stale_of` names; missing for every other, as every
    /// reading this machine leaves empty has never had a value in this run.
    pub(crate) fn qualities_at(&self, s: &[Option<f64>]) -> Option<Value> {
        let ids = self.sensor_ids();
        let listed: Vec<Value> = s
            .iter()
            .enumerate()
            .filter(|(_, value)| value.is_none())
            .map(|(index, _)| {
                let stale = ids
                    .get(index)
                    .and_then(|id| self.stale.iter().find(|(stale, ..)| stale == id));
                match stale {
                    Some((_, last, since)) => json!({
                        "index": index,
                        "state": "stale",
                        "last": number(*last),
                        "since": since * 1000,
                    }),
                    None => json!({ "index": index, "state": "missing" }),
                }
            })
            .collect();
        (!listed.is_empty()).then_some(Value::Array(listed))
    }

    /// The readings from `first` to `last` (whole seconds), one a second, for
    /// the identifiers given that the layout has (`history_of`): milliseconds
    /// on the wire, `null` where nothing was read. With the setting at its
    /// hour, no minutes before them.
    pub(crate) fn history_between(&self, first: i64, last: i64, ids: &[String]) -> Value {
        let known = self.sensor_ids();
        let wanted: Vec<(&str, usize)> = ids
            .iter()
            .filter_map(|id| {
                let column = known.iter().position(|candidate| candidate == id)?;
                Some((id.as_str(), column))
            })
            .collect();
        let mut t = Vec::new();
        let mut values: Vec<Vec<Value>> = vec![Vec::new(); wanted.len()];
        for at in first..=last {
            t.push(at * 1000);
            let c = self.decisions_at(at);
            for (index, &(_, column)) in wanted.iter().enumerate() {
                values[index].push(maybe(self.reading_at(column, at, &c)));
            }
        }
        let columns: Vec<usize> = wanted.iter().map(|(_, column)| *column).collect();
        let minutes = self.minutes_of(first, last, &columns);
        let series: Vec<Value> = wanted
            .iter()
            .zip(values)
            .enumerate()
            .map(|(index, (&(id, _), values))| match &minutes {
                Some((_, coarse)) => json!({ "id": id, "values": values, "coarse": coarse[index] }),
                None => json!({ "id": id, "values": values }),
            })
            .collect();
        match minutes {
            Some((starts, _)) => json!({ "t": t, "minutes": starts, "series": series }),
            None => json!({ "t": t, "series": series }),
        }
    }

    /// The minutes before the readings that begin at `from`, as the service
    /// keeps them (ADR-0056): back to `history_minutes` before `until`, each
    /// the mean, lowest and highest of its valid readings - read every five
    /// seconds, once a minute under `day` - and three nulls where it had
    /// none. None where the setting keeps no more than the readings. Under
    /// `minutes` one minute is a gap in every series and another has a peak
    /// in every temperature.
    fn minutes_of(
        &self,
        from: i64,
        until: i64,
        columns: &[usize],
    ) -> Option<(Vec<Value>, Vec<Vec<Value>>)> {
        let reach = i64::from(self.config.general.history_minutes) * 60;
        let oldest = until - reach + 1;
        if oldest >= from {
            return None;
        }
        let last = (from - 1).div_euclid(60) * 60;
        let first = oldest.div_euclid(60) * 60;
        let thinned = self.tiers == Tiers::Minutes;
        let gap = (self.started - GAP_BACK_MIN * 60).div_euclid(60) * 60;
        let peak = (self.started - PEAK_BACK_MIN * 60).div_euclid(60) * 60;
        let kinds: Vec<&str> = columns
            .iter()
            .map(|column| {
                self.listed_at(*column)
                    .map_or("temperature", |probe| probe.kind)
            })
            .collect();
        let mut starts = Vec::new();
        let mut coarse: Vec<Vec<Value>> = vec![Vec::new(); columns.len()];
        let mut minute = first;
        while minute <= last {
            starts.push(json!(minute * 1000));
            let mut read: Vec<Vec<f64>> = vec![Vec::new(); columns.len()];
            if !(thinned && minute == gap) {
                let mut at = minute;
                while at < (minute + 60).min(from) {
                    let c = self.decisions_at(at);
                    for (index, column) in columns.iter().enumerate() {
                        if let Some(value) = self.reading_at(*column, at, &c) {
                            read[index].push(value);
                        }
                    }
                    at += self.tiers.step();
                }
            }
            for (index, values) in read.iter().enumerate() {
                if values.is_empty() {
                    coarse[index].push(json!([null, null, null]));
                    continue;
                }
                #[expect(clippy::cast_precision_loss, reason = "a dozen readings")]
                let mut mean = values.iter().sum::<f64>() / values.len() as f64;
                let mut high = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let low = values.iter().copied().fold(f64::INFINITY, f64::min);
                if thinned && minute == peak && kinds[index] == "temperature" {
                    // A few seconds of a burst: the highest is the burst's,
                    // the mean moves by its share of the minute (D4).
                    high += PEAK_K;
                    mean += (PEAK_K * PEAK_S) / 60.0;
                }
                coarse[index].push(json!([
                    number(round(mean * 10.0) / 10.0),
                    number(low),
                    number(round(high * 10.0) / 10.0)
                ]));
            }
            minute += 60;
        }
        Some((starts, coarse))
    }

    /// The identifiers of every sensor of the layout.
    pub(crate) fn all_ids(&self) -> Vec<String> {
        self.sensor_ids().into_iter().map(str::to_owned).collect()
    }

    /// Whether a curve, or a curve a mix of it takes, follows a source that
    /// reads outside its kind's range this second (ADR-0206).
    fn unbelieved(&self, id: &str, t: i64, depth: u32) -> bool {
        if depth > DEPTH {
            return false;
        }
        let Some(curve) = self.curve(id) else {
            return false;
        };
        if let CurveDef::Mix { curves, .. } = curve {
            return curves
                .iter()
                .any(|inner| self.unbelieved(inner, t, depth + 1));
        }
        let Some(sensor) = sensor_of(curve) else {
            return false;
        };
        let Some(probe) = self.probe(sensor) else {
            return false;
        };
        let Some((low, high)) = plausible_for(probe.kind) else {
            return false;
        };
        let second = moment(t);
        (probe.read)(second, &|_| board_duty(second))
            .is_some_and(|value| value < low || value > high)
    }

    /// What a curve or a custom sensor reads off a sensor at a moment: a fan
    /// as the board would drive it.
    fn sensor_at(&self, id: &str, t: i64, depth: u32) -> Option<f64> {
        if depth > DEPTH {
            return None;
        }
        if let Some(custom) = self.customs().iter().find(|custom| custom.id() == id) {
            return self
                .custom_at(custom, t, depth + 1)
                .map(|value| quantise(value, 0.1));
        }
        let probe = self.probe(id)?;
        let second = moment(t);
        (probe.read)(second, &|_| board_duty(second))
    }

    /// What a custom sensor reads.
    fn custom_at(&self, custom: &CustomSensor, t: i64, depth: u32) -> Option<f64> {
        match custom {
            CustomSensor::TimeAverage {
                sensor, window_s, ..
            } => {
                let window = f64::from(*window_s);
                let step = 1.0_f64.max((window / 10.0).floor());
                let mut read = Vec::new();
                let mut back = 0.0;
                while back < window {
                    #[expect(
                        clippy::cast_possible_truncation,
                        reason = "whole seconds back within a window of a few minutes"
                    )]
                    if let Some(value) = self.sensor_at(sensor, t - back as i64, depth) {
                        read.push(value);
                    }
                    back += step;
                }
                mixed(MixOperation::Average, &read)
            }
            CustomSensor::Mix {
                operation, sensors, ..
            } => {
                let values = all(sensors
                    .iter()
                    .map(|id| self.sensor_at(id, t, depth))
                    .collect())?;
                mixed(*operation, &values)
            }
            CustomSensor::Offset { sensor, offset, .. } => {
                let value = self.sensor_at(sensor, t, depth)?;
                Some(match offset {
                    SensorOffset::Absolute { celsius } => value + f64::from(*celsius),
                    SensorOffset::Proportional { factor } => value * f64::from(*factor),
                })
            }
        }
    }

    /// A curve's duty by its identifier.
    fn curve_at(&self, id: &str, t: i64, depth: u32) -> Option<f64> {
        let curve = self.curve(id)?;
        if depth > DEPTH {
            return None;
        }
        self.value_of(curve, t, depth + 1)
    }

    /// A curve's duty this second.
    fn value_of(&self, curve: &CurveDef, t: i64, depth: u32) -> Option<f64> {
        match curve {
            CurveDef::Graph { sensor, points, .. } => {
                graph_at(points, self.sensor_at(sensor, t, depth)?)
            }
            CurveDef::Linear {
                sensor,
                min_celsius,
                max_celsius,
                min_percent,
                max_percent,
                ..
            } => Some(linear_at(
                f64::from(*min_celsius),
                f64::from(*max_celsius),
                f64::from(*min_percent),
                f64::from(*max_percent),
                self.sensor_at(sensor, t, depth)?,
            )),
            CurveDef::Flat { percent, .. } => Some(f64::from(*percent)),
            CurveDef::Trigger {
                sensor,
                load_celsius,
                idle_percent,
                load_percent,
                hold_s,
                ..
            } => {
                let celsius = self.sensor_at(sensor, t, depth)?;
                // Held at the load duty for as long as the load reading is
                // younger than the hold time - looked back at rather than
                // remembered.
                let load = f64::from(*load_celsius);
                let mut back = 0_i64;
                while moment(back) <= f64::from(*hold_s) {
                    let then = if back == 0 {
                        Some(celsius)
                    } else {
                        self.sensor_at(sensor, t - back, depth)
                    };
                    if then.is_some_and(|then| then >= load) {
                        return Some(f64::from(*load_percent));
                    }
                    back += 5;
                }
                Some(f64::from(*idle_percent))
            }
            CurveDef::Auto {
                sensor,
                target_celsius,
                deadband,
                min_percent,
                max_percent,
                ..
            } => {
                let celsius = self.sensor_at(sensor, t, depth)?;
                let band = f64::from(*deadband).max(0.5);
                let share = clamp(
                    (celsius - (f64::from(*target_celsius) - band)) / (2.0 * band),
                    0.0,
                    1.0,
                );
                let (min, max) = (f64::from(*min_percent), f64::from(*max_percent));
                Some(min + share * (max - min))
            }
            CurveDef::Sync {
                control, offset, ..
            } => {
                let index = self
                    .controls
                    .iter()
                    .position(|candidate| candidate.id == *control)?;
                let followed = self.decide(index, t, depth).0?;
                Some(match offset {
                    SyncOffset::Absolute { percent } => followed + f64::from(*percent),
                    SyncOffset::Proportional { factor } => followed * f64::from(*factor),
                })
            }
            CurveDef::Mix {
                operation, curves, ..
            } => {
                let values = all(curves
                    .iter()
                    .map(|id| self.curve_at(id, t, depth))
                    .collect())?;
                mixed(*operation, &values)
            }
        }
    }

    /// What one output does this second, and why.
    fn decide(&self, index: usize, t: i64, depth: u32) -> Decided {
        let Some(control) = self.controls.get(index) else {
            return (None, "hardware");
        };
        let benched = self
            .bench
            .as_ref()
            .filter(|bench| bench.control == control.id);
        // An output this build does not write is with its hardware - but for
        // a card's cooler a proof run holds on the bench (ADR-0188), the one
        // writer it has before its proof passed.
        if !control.writable && benched.is_none() {
            return (None, "hardware");
        }
        if self.foreign.contains(&control.id) {
            return (None, self.foreign_reason(&control.id));
        }
        // Given up on, until taken back (ADR-0223; `marked_undriveable` in
        // `crates/hwcockpitd/src/control.rs`; `given_up.rs`).
        if self.undriveable.contains(&control.id) {
            return (None, super::given_up::reason(self.address.scenario));
        }
        // The workbench holds its output.
        if let Some(bench) = benched {
            return (Some(bench.duty), bench.reason);
        }
        // Every output at full on request in a run whose saved state could not
        // be read (ADR-0223; `at_full_on_request` in
        // `crates/hwcockpitd/src/control.rs`), else with its board as in the
        // other runs that take nothing over.
        if self.address.scenario == Scenario::Unreadable {
            return if self.all_full {
                (Some(100.0), "all_full")
            } else {
                (None, "hardware")
            };
        }
        // Without a safeguard or a data directory of its own nothing is taken
        // over (ADR-0020; ADR-0221), and a release hands everything back
        // (ADR-0037).
        if self.released
            || matches!(
                self.address.scenario,
                Scenario::Unarmed | Scenario::Unsecured
            )
        {
            return (None, "hardware");
        }
        let mode = self.mode_of(&control.id);
        if matches!(mode, Mode::Auto) {
            return (None, "hardware");
        }
        if self.held_back(control) {
            return (None, "hardware");
        }
        // The rule without its source past its grace time: every output it
        // would take over is with its board (ADR-0223; `lost.rs`).
        if self.address.scenario == Scenario::SourceLost
            && super::lost::handed_back_at(self.started, t)
        {
            return (None, "source_lost");
        }
        // Only the outputs the profile regulates (ADR-0028): the rule holds
        // them at full - the processor's, or the card's own (ADR-0253), whose
        // reason in the frame is the same.
        if self.address.scenario.rule_holds() || self.address.scenario.card_rule_holds() {
            return (Some(100.0), "emergency");
        }
        let curve_id = match mode {
            Mode::Auto => return (None, "hardware"),
            Mode::Manual { percent } => {
                return (Some(clamp(f64::from(percent), 0.0, 100.0)), "manual");
            }
            Mode::Curve { curve } => curve,
        };
        let stored = self.config.controls.get(&control.id);
        let fallback = |reason: &'static str| -> Decided {
            match stored.and_then(|stored| stored.on_error) {
                Some(OnError::Fixed(fixed)) => (Some(f64::from(fixed)), reason),
                // Nothing to hand it back to (ADR-0250; `on_error` in
                // `crates/hwcockpit-engine/src/plan.rs`).
                _ if control.unregulated => (Some(100.0), reason),
                _ => (None, reason),
            }
        };
        // A source outside what its kind can read is not followed
        // (ADR-0206).
        if self.unbelieved(&curve_id, t, depth + 1) {
            return fallback("implausible");
        }
        // In the second the curves were stepped to, a curve that holds a
        // temperature answers for that temperature and not for the reading
        // (ADR-0120).
        let holding = if self.stepped_at == Some(t) {
            self.holding(&control.id)
        } else {
            None
        };
        let held = holding.and_then(|curve| {
            self.held
                .get(&control.id)
                .filter(|held| held.curve == *curve)
                .map(|held| (curve, held.celsius))
        });
        let value = match held {
            Some((curve, celsius)) => holding_at(curve, celsius),
            None => self.curve_at(&curve_id, t, depth + 1),
        };
        let Some(mut value) = value else {
            return fallback("blind");
        };
        if let (Some(curve), Some(fan)) = (self.curve(&curve_id), FANS.get(index))
            && in_rpm(curve)
        {
            value = duty_for_rpm(*fan, value);
        }
        let (offset, minimum) = stored.map_or((0.0, 0.0), |stored| {
            (
                f64::from(stored.params.offset),
                f64::from(stored.params.minimum),
            )
        });
        value = (value + offset).max(minimum);
        (Some(quantise(clamp(value, 0.0, 100.0), 0.1)), "curve")
    }
}

#[cfg(test)]
mod tests {
    //! The cases that hold `Simulation` itself: the scenario `limited` and
    //! the temperature a curve holds, the instants a curve holds one at, the
    //! bench as the frame says it, the input with nothing on it, the minutes
    //! before the hour and what writing to the chip rests on.

    use super::*;
    use crate::mock::address::BoardWord;
    use crate::mock::config::initial_config;
    use crate::mock::machine::{NO_THERMISTOR, OUTPUTS, PACKAGE, SYSTIN, output_id};
    use crate::mock::service::MadeUp;
    use crate::words::Speech;

    /// A moment for the machine to start at, a whole second (`NOW`).
    const NOW: i64 = 1_790_000_000;

    /// The configuration the made-up machine opens with.
    fn config() -> Config {
        serde_json::from_value(initial_config(&*Speech::default()))
            .expect("the made-up configuration")
    }

    /// The machine at `NOW` with the configuration it opens with, whatever
    /// the switches.
    fn plain(address: Address) -> Simulation {
        Simulation::new(moment(NOW), config(), address)
    }

    /// The machine as the made-up service builds it at `at`, the
    /// configuration changed for its switches as the made-up service
    /// changes it (`with_tiers`).
    fn made(at: i64, address: Address) -> Simulation {
        let at = u64::try_from(at).expect("after 1970") * 1000;
        MadeUp::keeping(at, &*Speech::default(), address)
            .expect("the made-up service")
            .into_simulation()
    }

    fn limited() -> Simulation {
        plain(Address {
            scenario: Scenario::Limited,
            ..Address::default()
        })
    }

    /// The configuration of a machine, changed by `change` and given back to
    /// it.
    fn changed(simulation: &mut Simulation, change: impl FnOnce(&mut Value)) {
        let mut next = serde_json::to_value(simulation.config()).expect("a configuration");
        change(&mut next);
        simulation.set_config(serde_json::from_value(next).expect("still a configuration"));
    }

    /// Where a sensor stands in the layout.
    fn column(simulation: &Simulation, id: &str) -> usize {
        simulation
            .all_ids()
            .iter()
            .position(|known| known == id)
            .unwrap_or_else(|| panic!("{id} is not in the layout"))
    }

    #[test]
    fn shows_a_blind_curve_and_a_foreign_writer_where_the_service_is_limited() {
        let mut simulation = limited();
        simulation.foreign.push(output_id(2));
        let (_, c) = simulation.readings_at(NOW);
        // The front fan's curve follows SYSTIN, which reads nothing here;
        // the pump's would fall back to its fixed duty, but its sensor
        // answers.
        assert_eq!(c[1], (None, "blind"));
        assert_eq!(c[2], (None, "foreign"));
    }

    #[test]
    fn says_which_value_is_stale_and_which_is_missing_where_the_service_is_limited() {
        // ADR-0117: SYSTIN has gone stale and keeps its last value and the
        // moment it was last valid; the silent drive's readings are missing.
        let simulation = limited();
        let (s, _) = simulation.readings_at(NOW);
        let ids = simulation.all_ids();
        let q = simulation
            .qualities_at(&s)
            .expect("some values are not valid");
        let q = q.as_array().expect("a list");
        let of = |id: &str| {
            let index = ids.iter().position(|candidate| candidate == id);
            q.iter()
                .find(|entry| {
                    entry["index"]
                        .as_u64()
                        .and_then(|at| usize::try_from(at).ok())
                        == index
                })
                .cloned()
        };
        let systin = of(SYSTIN).expect("SYSTIN is said");
        assert_eq!(systin["state"], "stale");
        assert!(systin["last"].is_number());
        assert_eq!(systin["since"], json!((NOW - 95) * 1000));
        let composite = "storage/1/temp/composite";
        assert_eq!(
            of(composite),
            Some(json!({
                "index": ids.iter().position(|id| id == composite),
                "state": "missing",
            }))
        );
        // Every entry stands for a value that is null in `s`, and every null
        // has one.
        for entry in q {
            let at = entry["index"]
                .as_u64()
                .and_then(|at| usize::try_from(at).ok());
            assert_eq!(at.and_then(|at| s.get(at).copied()), Some(None));
        }
        assert_eq!(q.len(), s.iter().filter(|value| value.is_none()).count());
    }

    #[test]
    fn says_nothing_more_where_every_value_is_valid() {
        let config: Config = serde_json::from_value(initial_config(&*Speech::default()))
            .expect("the made-up configuration");
        let simulation = Simulation::new(moment(NOW), config, Address::default());
        assert_eq!(simulation.qualities_at(&[Some(42.0), Some(1200.0)]), None);
    }

    // The temperature a curve holds (ADR-0120).

    /// The CPU fan's place in `c`; its curve is "CPU" of "Leise", 4 K of
    /// hysteresis.
    const CPU_FAN: usize = 0;

    /// What a frame says the curve of an output holds, where it says it.
    fn held_of(h: Option<&Value>, output: usize) -> Option<f64> {
        h?.as_array()?
            .iter()
            .find(|held| held["index"].as_u64() == u64::try_from(output).ok())?["celsius"]
            .as_f64()
    }

    /// One frame's worth, as the made-up service puts it together: the
    /// curves stepped, what each output does, what the frame says is held,
    /// and the package's reading.
    fn frame_at(simulation: &mut Simulation, t: i64) -> (Vec<Decided>, Option<Value>, Option<f64>) {
        simulation.step(t);
        let (s, c) = simulation.readings_at(t);
        let h = simulation.held_at(t, &c);
        let reading = s[column(simulation, PACKAGE)];
        (c, h, reading)
    }

    #[test]
    fn names_none_before_the_curves_were_stepped_and_none_for_another_second() {
        let mut simulation = plain(Address::default());
        let (_, c) = simulation.readings_at(NOW);
        assert_eq!(simulation.held_at(NOW, &c), None);

        simulation.step(NOW);
        // The hour on record is read at other seconds, and is not stepped.
        let (_, c) = simulation.readings_at(NOW - 60);
        assert_eq!(simulation.held_at(NOW - 60, &c), None);
    }

    #[test]
    fn names_none_while_the_emergency_rule_drives_the_outputs() {
        let mut simulation = plain(Address {
            scenario: Scenario::Emergency,
            ..Address::default()
        });
        for t in NOW..NOW + 60 {
            let (_, h, _) = frame_at(&mut simulation, t);
            assert_eq!(h, None, "second {}", t - NOW);
        }
    }

    #[test]
    fn starts_a_changed_curve_afresh() {
        let mut simulation = plain(Address::default());
        frame_at(&mut simulation, NOW);
        // The same curve with another hysteresis is another curve's memory.
        let mut config = simulation.config().clone();
        for curve in &mut config.curves {
            if let CurveDef::Graph { id, hysteresis, .. } = curve
                && id == "setup-leise-cpu"
            {
                *hysteresis = Hysteresis {
                    celsius: 9.0,
                    ignore_at_limits: false,
                };
            }
        }
        simulation.set_config(config);
        // Afresh is the reading of that second, named as it is (ADR-0124).
        let (_, h, reading) = frame_at(&mut simulation, NOW + 1);
        assert_eq!(held_of(h.as_ref(), CPU_FAN), reading);
        assert!(reading.is_some());
    }

    // The instants a curve holds one temperature at: the instants, opened as
    // `--mock-at` opens the made-up machine.

    /// How long the machine is followed past an instant, in seconds
    /// (`FOLLOWED_FOR`).
    const FOLLOWED_FOR: i64 = 300;

    /// How long after its instant a test may still be looking, and the
    /// longest a frame may leave the held temperature unsaid, in seconds
    /// (`LOOKED_AT_FOR`, `BAND_WITHIN`).
    const LOOKED_AT_FOR: u32 = 45;
    const BAND_WITHIN: u32 = 10;

    /// The instants and what the curve "CPU" of "Leise" holds from each,
    /// from the coolest (`HELD_INSTANTS`).
    const HELD_INSTANTS: [(&str, f64); 8] = [
        ("2026-10-12T17:07:30Z", 62.0),
        ("2026-10-12T12:22:00Z", 68.0),
        ("2026-10-12T23:23:30Z", 69.0),
        ("2026-10-12T12:21:30Z", 70.0),
        ("2026-10-12T15:16:00Z", 71.0),
        ("2026-10-12T13:50:30Z", 71.0),
        ("2026-10-12T03:57:00Z", 72.0),
        ("2026-10-12T15:18:00Z", 73.0),
    ];

    /// `HOLDS_71` and `HOLDS_71_AGAIN`: the two instants the fault was
    /// reproduced at.
    const HOLDS_71: &str = HELD_INSTANTS[4].0;
    const HOLDS_71_AGAIN: &str = HELD_INSTANTS[5].0;

    /// What the curve of the first output did after an instant
    /// (`Followed`).
    #[derive(Debug)]
    struct Followed {
        /// What it held in the first frame, in °C.
        first: f64,
        /// For how many frames it went on holding that.
        seconds: u32,
        /// In how many of those the frame named it.
        named: u32,
        /// The longest run of those without a frame that named it.
        longest_without: u32,
    }

    /// An instant, as whole seconds, `later` seconds on.
    fn second_of(instant: &str, later: i64) -> i64 {
        let ms = crate::mock::instant_ms(instant).expect("an instant");
        i64::try_from(ms / 1000).expect("a second") + later
    }

    /// The made-up machine opened on a second, and its first output's curve
    /// followed for as long as it holds what it held in the first frame
    /// (`followed`): what a curve holds where the frame names nothing is
    /// its reading.
    fn followed(started: i64) -> Followed {
        let mut simulation = Simulation::new(moment(started), config(), Address::default());
        let reading = column(&simulation, PACKAGE);
        let (output, _) = simulation.output(&output_id(0)).expect("the CPU fan");
        let mut found = Followed {
            first: f64::NAN,
            seconds: 0,
            named: 0,
            longest_without: 0,
        };
        let mut without = 0;
        for second in started + 1..=started + FOLLOWED_FOR {
            simulation.step(second);
            let (s, c) = simulation.readings_at(second);
            let said = held_of(simulation.held_at(second, &c).as_ref(), output);
            let held = said.or(s[reading]).unwrap_or(f64::NAN);
            if found.seconds == 0 {
                found.first = held;
            } else if (held - found.first).abs() > 1e-9 {
                break;
            }
            found.seconds += 1;
            if said.is_none() {
                without += 1;
                found.longest_without = found.longest_without.max(without);
            } else {
                found.named += 1;
                without = 0;
            }
        }
        found
    }

    #[test]
    fn the_first_output_follows_the_quiet_preset_s_processor_curve_which_holds_a_temperature() {
        let config = config();
        assert_eq!(config.active_profile.as_deref(), Some("leise"));
        let simulation = plain(Address::default());
        assert_eq!(
            simulation.mode_of(&output_id(0)),
            Mode::Curve {
                curve: "setup-leise-cpu".to_owned()
            }
        );
        let Some(CurveDef::Graph {
            sensor, hysteresis, ..
        }) = simulation.curve("setup-leise-cpu")
        else {
            panic!("the curve is a graph");
        };
        // 4 K either way: a band 8 K wide.
        assert!((hysteresis.celsius - 4.0).abs() < f32::EPSILON);
        assert_eq!(sensor, PACKAGE);
    }

    #[test]
    fn each_instant_holds_its_temperature_for_as_long_as_held_instants_says() {
        let found: Vec<Followed> = HELD_INSTANTS
            .iter()
            .map(|(instant, _)| followed(second_of(instant, 0)))
            .collect();
        for ((instant, celsius), found) in HELD_INSTANTS.iter().zip(&found) {
            assert!(
                (found.first - celsius).abs() < 1e-9,
                "{instant}: the first frame holds {} °C",
                found.first
            );
            assert!(found.seconds >= LOOKED_AT_FOR, "{instant}: {found:?}");
            assert!(found.longest_without <= BAND_WITHIN, "{instant}: {found:?}");
            assert!(found.named * 2 > found.seconds, "{instant}: {found:?}");
        }
        // The figures written beside the instants, so that the comments
        // there are held as well.
        let said: Vec<String> = HELD_INSTANTS
            .iter()
            .zip(&found)
            .map(|((_, celsius), found)| format!("{celsius} °C for {} s", found.seconds))
            .collect();
        assert_eq!(
            said,
            [
                "62 °C for 112 s",
                "68 °C for 77 s",
                "69 °C for 59 s",
                "70 °C for 79 s",
                "71 °C for 116 s",
                "71 °C for 102 s",
                "72 °C for 90 s",
                "73 °C for 85 s",
            ]
        );
        // Every frame names what is held since ADR-0124.
        assert_eq!(
            found.iter().map(|found| found.longest_without).max(),
            Some(0)
        );
    }

    #[test]
    fn a_second_after_an_instant_the_fault_was_found_at_another_temperature_is_held() {
        assert!((followed(second_of(HOLDS_71_AGAIN, 0)).first - 71.0).abs() < 1e-9);
        assert!((followed(second_of(HOLDS_71_AGAIN, 1)).first - 71.0).abs() > 1e-9);
        // The other one bears two seconds and no more.
        assert!((followed(second_of(HOLDS_71, 2)).first - 71.0).abs() < 1e-9);
        assert!((followed(second_of(HOLDS_71, 3)).first - 71.0).abs() > 1e-9);
    }

    // The bench, as the frame says it.

    /// The rear case fan: with its board in "Leise" while it waits for its
    /// calibration.
    fn rear() -> String {
        output_id(2)
    }

    fn unproven() -> Simulation {
        plain(Address {
            writing: WritingWord::Unproven,
            ..Address::default()
        })
    }

    /// The rear fan's speed this second, and what the rear output does.
    fn rear_at(simulation: &Simulation) -> (Option<f64>, Decided) {
        let (s, c) = simulation.readings_at(NOW);
        (s[column(simulation, "lpc/nct6779d/fan/2")], c[2])
    }

    #[test]
    fn says_proof_for_an_output_a_proof_run_drives_and_the_fan_follows() {
        let mut made = unproven();
        let (before, _) = rear_at(&made);
        made.bench = Some(Bench {
            control: rear(),
            duty: 100.0,
            reason: "proof",
            follows: true,
        });
        let (after, decided) = rear_at(&made);
        assert_eq!(decided, (Some(100.0), "proof"));
        assert_ne!(after, before);
    }

    #[test]
    fn says_the_duty_and_leaves_the_fan_with_its_board_where_the_write_is_not_felt() {
        let mut made = unproven();
        let (before, _) = rear_at(&made);
        made.bench = Some(Bench {
            control: rear(),
            duty: 100.0,
            reason: "proof",
            follows: false,
        });
        let (after, decided) = rear_at(&made);
        assert_eq!(decided, (Some(100.0), "proof"));
        assert_eq!(after, before);
    }

    #[test]
    fn says_calibration_where_the_bench_names_no_reason() {
        let mut made = unproven();
        made.bench = Some(Bench::measuring(&rear(), 40.0));
        assert_eq!(rear_at(&made).1, (Some(40.0), "calibration"));
    }

    #[test]
    fn lifts_the_mark_once_the_chip_is_proven_and_nothing_waits_any_more() {
        let mut made = unproven();
        assert_eq!(made.unchecked(), [rear()]);
        made.prove();
        let layout = made.layout(1);
        let controls = layout["controls"].as_array().expect("the outputs");
        assert!(
            controls
                .iter()
                .all(|control| control.get("writing").is_none())
        );
        assert_eq!(made.unchecked(), Vec::<String>::new());
        assert_eq!(rear_at(&made).1, (Some(45.0), "curve"));
    }

    // The board's input with nothing on it (ADR-0206).

    /// The second the machine starts at (`STARTED`).
    const STARTED: i64 = 1_800_000_000;

    fn board(board: BoardWord) -> Simulation {
        made(
            STARTED,
            Address {
                board,
                ..Address::default()
            },
        )
    }

    /// What an output does in the first second (`decided`).
    fn decided(simulation: &Simulation, output: usize) -> Decided {
        let (at, _) = simulation.output(&output_id(output)).expect("an output");
        simulation.readings_at(STARTED).1[at]
    }

    #[test]
    fn the_input_is_followed_by_the_case_curve_of_the_profile_in_force_and_only_then() {
        let case = |simulation: &Simulation| {
            simulation
                .curve("setup-leise-case")
                .and_then(sensor_of)
                .map(str::to_owned)
        };
        assert_eq!(
            case(&board(BoardWord::Implausible)).as_deref(),
            Some(NO_THERMISTOR)
        );
        // The plain board's configuration is the one the machine opens with.
        assert_eq!(board(BoardWord::Plain).config(), &config());
    }

    #[test]
    fn the_input_reads_127_degrees_outside_what_a_curve_may_follow() {
        let simulation = board(BoardWord::Implausible);
        let (s, _) = simulation.readings_at(STARTED);
        assert_eq!(s[column(&simulation, NO_THERMISTOR)], Some(127.0));
    }

    #[test]
    fn the_front_case_fan_whose_mix_takes_that_curve_says_implausible() {
        assert_eq!(decided(&board(BoardWord::Implausible), 1).1, "implausible");
        assert_eq!(decided(&board(BoardWord::Plain), 1).1, "curve");
    }

    #[test]
    fn the_outputs_on_other_sources_are_left_as_they_were() {
        assert_eq!(decided(&board(BoardWord::Implausible), 0).1, "curve");
    }

    // The minutes before the hour (ADR-0056).

    /// The second the made-up service starts at - not on the minute.
    const TIERS_NOW: i64 = 1_790_000_017;

    fn kept(history: Tiers) -> Simulation {
        made(
            TIERS_NOW,
            Address {
                history,
                ..Address::default()
            },
        )
    }

    /// The history up to `TIERS_NOW`.
    fn history_of(simulation: &Simulation, ids: &[&str]) -> Value {
        let ids: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
        let fine = simulation.tiers().fine();
        simulation.history_between(TIERS_NOW - fine + 1, TIERS_NOW, &ids)
    }

    /// The minutes a history begins with, in milliseconds.
    fn minutes(sent: &Value) -> Vec<i64> {
        sent["minutes"]
            .as_array()
            .expect("minutes")
            .iter()
            .filter_map(Value::as_i64)
            .collect()
    }

    /// The start of the minute `back` minutes before the start, in
    /// milliseconds.
    fn minute_back(back: i64) -> i64 {
        (TIERS_NOW - back * 60).div_euclid(60) * 60 * 1000
    }

    /// A minute's mean, lowest and highest, as numbers.
    fn three(coarse: &Value) -> [Option<f64>; 3] {
        [0, 1, 2].map(|at| coarse[at].as_f64())
    }

    #[test]
    fn sends_twenty_minutes_of_readings_and_the_minutes_before_them_oldest_first() {
        let sent = history_of(&kept(Tiers::Minutes), &[PACKAGE]);
        let minutes = minutes(&sent);
        let t = sent["t"].as_array().expect("moments");
        assert_eq!(t.len(), 20 * 60);
        assert_eq!(t.last(), Some(&json!(TIERS_NOW * 1000)));
        // Back to three hours before the newest reading.
        assert!(minutes[0] <= (TIERS_NOW - 180 * 60 + 1) * 1000);
        assert!(minutes[0] > (TIERS_NOW - 180 * 60 - 60) * 1000);
        assert!(minutes.windows(2).all(|pair| pair[1] - pair[0] == 60_000));
        assert_eq!(
            sent["series"][0]["coarse"].as_array().map(Vec::len),
            Some(minutes.len())
        );
    }

    #[test]
    fn ends_the_minutes_with_the_one_the_readings_begin_in_which_overlaps_them() {
        let sent = history_of(&kept(Tiers::Minutes), &[PACKAGE]);
        let first = sent["t"][0].as_i64().expect("a moment");
        let last = *minutes(&sent).last().expect("a minute");
        assert!(last < first);
        assert!(last + 60_000 > first);
    }

    #[test]
    fn has_one_minute_without_a_valid_reading_a_gap_in_every_series() {
        let simulation = kept(Tiers::Minutes);
        let ids = simulation.all_ids();
        let ids: Vec<&str> = ids.iter().take(32).map(String::as_str).collect();
        let sent = history_of(&simulation, &ids);
        let at = minutes(&sent)
            .iter()
            .position(|minute| *minute == minute_back(GAP_BACK_MIN))
            .expect("the gap's minute");
        for series in sent["series"].as_array().expect("series") {
            assert_eq!(
                series["coarse"][at],
                json!([null, null, null]),
                "{}",
                series["id"]
            );
        }
    }

    #[test]
    fn has_one_minute_with_a_peak_in_every_temperature_high_over_its_mean() {
        let simulation = kept(Tiers::Minutes);
        let speed = simulation
            .listed()
            .find(|probe| probe.kind == "speed")
            .map(|probe| probe.id.clone())
            .expect("a fan");
        let sent = history_of(&simulation, &[PACKAGE, speed.as_str()]);
        let at = minutes(&sent)
            .iter()
            .position(|minute| *minute == minute_back(PEAK_BACK_MIN))
            .expect("the peak's minute");
        let [mean, low, high] = three(&sent["series"][0]["coarse"][at]);
        let (mean, low, high) = (
            mean.expect("a mean"),
            low.expect("a low"),
            high.expect("a high"),
        );
        // The peak is the height of the minute's band, and the mean barely
        // moves: it is a few seconds of the minute.
        assert!(high - low >= PEAK_K, "{low} to {high}");
        assert!(high - mean > PEAK_K - 2.0, "{mean} to {high}");
        // A fan has no temperature to peak in: its minute is its readings'.
        let [mean, low, high] = three(&sent["series"][1]["coarse"][at]);
        let (mean, low, high) = (
            mean.expect("a mean"),
            low.expect("a low"),
            high.expect("a high"),
        );
        assert!(low <= mean && mean <= high, "{low} {mean} {high}");
    }

    #[test]
    fn sends_the_minutes_inside_the_hour_a_chart_shows_when_the_window_opens() {
        // Both odd minutes stand before the readings and within the hour
        // back from them, which is the longest span a chart offers.
        let fine = Tiers::Minutes.fine();
        assert!(GAP_BACK_MIN * 60 > fine);
        assert!(PEAK_BACK_MIN * 60 > fine);
        const { assert!(GAP_BACK_MIN < 60) };
        const { assert!(PEAK_BACK_MIN < 60) };
    }

    #[test]
    fn sends_the_hour_of_readings_and_a_day_of_minutes_before_them() {
        let sent = history_of(&kept(Tiers::Day), &[PACKAGE]);
        let minutes = minutes(&sent);
        assert_eq!(sent["t"].as_array().map(Vec::len), Some(3600));
        // Back to a day before the newest reading, a minute at a time.
        assert!(minutes[0] <= (TIERS_NOW - 1440 * 60 + 1) * 1000);
        assert!(minutes[0] > (TIERS_NOW - 1440 * 60 - 60) * 1000);
        assert!(minutes.len() > 1440 - 61);
        let coarse = sent["series"][0]["coarse"].as_array().expect("minutes");
        assert_eq!(coarse.len(), minutes.len());
        // One reading a minute: nothing between its lowest and its highest.
        let [mean, low, high] = three(&coarse[0]);
        assert_eq!(low, high);
        assert_eq!(mean, low);
        // The gap of `minutes` is its own: no minute without a valid
        // reading under day.
        assert!(coarse.iter().all(|minute| !minute[0].is_null()));
    }

    // What writing to the chip rests on (ADR-0173).

    /// The outputs "Leise" drives: the CPU fan, the front fan, the rear fan
    /// and the pump.
    fn driven() -> Vec<String> {
        (0..4).map(output_id).collect()
    }

    #[test]
    fn the_unproven_chip_marks_each_of_its_outputs_and_not_the_card_s_cooler() {
        let simulation = unproven();
        let layout = simulation.layout(1);
        let controls = layout["controls"].as_array().expect("the outputs");
        assert_eq!(
            controls
                .iter()
                .filter(|control| control["writing"] == "unproven")
                .count(),
            OUTPUTS
        );
        let cooler = controls
            .iter()
            .find(|control| control["id"] == "gpu/nvidia/0/cooler/0")
            .expect("the card's cooler");
        assert!(cooler.get("writing").is_none());
    }

    #[test]
    fn the_output_that_waits_for_its_calibration_stays_with_its_board() {
        // The CPU and the front fan are calibrated, the fourth output is the
        // pump, and the fifth is left to the board in every profile.
        let simulation = unproven();
        assert_eq!(simulation.unchecked(), [rear()]);
        assert_eq!(rear_at(&simulation).1, (None, "hardware"));
        // The calibrated ones are regulated as before.
        assert_eq!(simulation.readings_at(NOW).1[0].1, "curve");
    }

    #[test]
    fn a_stored_calibration_takes_it_off_the_list_and_regulates_it() {
        let mut simulation = unproven();
        changed(&mut simulation, |next| {
            next["controls"][rear()]["calibration"] = json!({
                "start": 30, "stop": 20, "rpm_min": 400, "rpm_max": 1500, "table": []
            });
        });
        assert_eq!(simulation.unchecked(), Vec::<String>::new());
        assert_eq!(rear_at(&simulation).1, (Some(45.0), "curve"));
    }

    /// ADR-0252, as the service plans it: the pump of "Leise" on the
    /// unproven chip waits with its board for a consent of its own, the
    /// rear fan for its calibration; agreed to, the pump follows its profile
    /// and the list is empty. A proof that passed takes the wait off as well.
    #[test]
    fn the_pump_on_the_unproven_chip_waits_for_a_consent_of_its_own() {
        let pump = output_id(3);
        let mut simulation = unproven();
        assert_eq!(simulation.uncheckable(), [pump.as_str()]);
        assert_eq!(
            simulation.unchecked(),
            [rear()],
            "the rear fan's is another"
        );
        assert_eq!(simulation.readings_at(NOW).1[3], (None, "hardware"));

        simulation.consent_output(&pump);
        assert!(simulation.output_consented(&pump));
        assert_eq!(simulation.uncheckable(), Vec::<String>::new());
        assert_ne!(simulation.readings_at(NOW).1[3].1, "hardware");

        let mut proven = unproven();
        proven.prove();
        assert_eq!(proven.uncheckable(), Vec::<String>::new());
    }

    /// Decided on 2026-11-21, as the service lists it: the pump on the
    /// unproven chip waits for a consent of its own also where no profile
    /// gives it a curve - it stays with its board for that alone, and the
    /// consent is given for it as for one with a curve.
    #[test]
    fn the_pump_without_a_curve_on_the_unproven_chip_waits_for_its_consent_as_well() {
        let pump = output_id(3);
        let mut simulation = unproven();
        changed(&mut simulation, |next| {
            for profile in next["profiles"].as_array_mut().expect("the profiles") {
                if let Some(assignments) = profile["assignments"].as_object_mut() {
                    assignments.remove(&pump);
                }
            }
        });
        assert_eq!(simulation.readings_at(NOW).1[3], (None, "hardware"));
        assert_eq!(simulation.uncheckable(), [pump.as_str()]);
        simulation.consent_output(&pump);
        assert_eq!(simulation.uncheckable(), Vec::<String>::new());
    }

    /// ADR-0252: behind an EC window the chip's consent counts for the pump -
    /// before it, the pump waits for the chip's; after it, for nothing more.
    #[test]
    fn behind_an_ec_window_the_chip_s_consent_counts_for_the_pump() {
        let mut simulation = behind_an_ec();
        assert_eq!(simulation.uncheckable(), Vec::<String>::new());
        simulation.consent();
        assert_eq!(simulation.uncheckable(), Vec::<String>::new());
    }

    fn behind_an_ec() -> Simulation {
        plain(Address {
            writing: WritingWord::Ec,
            ..Address::default()
        })
    }

    #[test]
    fn behind_an_ec_window_every_output_the_profile_drives_waits_with_its_board() {
        let simulation = behind_an_ec();
        assert_eq!(simulation.awaiting(), driven());
        // The consent first: the rear fan does not wait for its
        // calibration yet.
        assert_eq!(simulation.unchecked(), Vec::<String>::new());
        let (_, c) = simulation.readings_at(NOW);
        assert_eq!(c[..4], [(None, "hardware"); 4]);
        // Marked as the chip of `unproven` marks them.
        assert_eq!(
            simulation.layout(1)["controls"],
            unproven().layout(1)["controls"]
        );
    }

    #[test]
    fn behind_an_ec_window_a_profile_that_drives_nothing_keeps_nothing_back() {
        let mut simulation = behind_an_ec();
        changed(&mut simulation, |next| {
            for profile in next["profiles"].as_array_mut().expect("profiles") {
                profile["assignments"] = json!({});
            }
        });
        assert!(simulation.unconsented());
        assert_eq!(simulation.awaiting(), Vec::<String>::new());
        assert_eq!(simulation.unchecked(), Vec::<String>::new());
        // Every output of the chip is held back from the bench all the same.
        assert!(driven().iter().all(|id| simulation.held_for_consent(id)));
        assert!(simulation.held_for_consent(&output_id(4)));
        assert!(!simulation.held_for_consent("gpu/nvidia/0/cooler/0"));
    }
}
