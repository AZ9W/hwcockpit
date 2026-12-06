// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The duty a fan is given, held against the vectors the window is held against
//! as well (ADR-0111).
//!
//! The window draws what a curve comes to on an output - `graph_at`,
//! `shaping` and `effective` in `crates/hwcockpit-ui/src/curves/` - and the
//! engine decides what the output is really written. The two are separate
//! implementations of one rule, and until this file their agreement rested
//! on a comment beside `effective`. Now both sides read the same vectors,
//! `tests/vectors/effective-duty.json`, and this side is the one whose
//! answers the vectors hold: it is what the fan gets.
//!
//! Every vector goes the whole way a configuration goes in the service: the
//! stored document is checked (`hwcockpit_config::check`), planned
//! (`hwcockpit_engine::plan`) against an inventory that reports the
//! hardware's minimum and whether it can stand still, and the assignment the
//! plan makes is driven by a [`Regulator`], one tick of one second per step.
//! Nothing between the file and the duty is stood in for, so a change to
//! the planner - the pump floor, the rules for standing still - shows up
//! here as surely as a change to `drive()` in `src/regulation.rs`.
//!
//! The window's side is the module `vectors` of
//! `crates/hwcockpit-ui/src/curves/shape.rs`. A vector it answers
//! differently carries `ui_known_difference`; this side ignores the mark
//! and holds every vector.
//!
//! # Allowances
//!
//! `clippy.toml` permits `expect` and `panic` in tests, but a file under
//! `tests/` is its own crate and the helpers below are ordinary functions,
//! as in `properties.rs`. A failing vector has to stop the test with a
//! message, and that is what both are for here.
#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "a test; see the note above"
)]

use hwcockpit_config::{Config, ControlConfig, CurveDef, Hysteresis, Level, Mode, Point};
use hwcockpit_engine::model::{ControlId, Duty, SensorId, SensorKind, SensorValue, Step};
use hwcockpit_engine::regulation::Regulator;
use hwcockpit_engine::{ControlDescriptor, Inventory, Readings, SensorDescriptor, plan};
use serde::Deserialize;

/// The file, read when the test is built so that it travels with the binary.
const VECTORS: &str = include_str!("vectors/effective-duty.json");

/// Close enough for a duty: the engine counts in `f32`, the window in `f64`.
const TOLERANCE: f32 = 0.01;

const SENSOR: &str = "lpc/nct6798d/temp/0";
const CONTROL: &str = "lpc/nct6798d/control/0";
const CURVE: &str = "vector";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[expect(dead_code, reason = "read by people, not by the test")]
    about: Vec<String>,
    vectors: Vec<Vector>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Vector {
    id: String,
    points: Vec<Point>,
    hardware: Hardware,
    control: ControlConfig,
    steps: Vec<Expectation>,
    #[serde(default)]
    check: Verdict,
    /// What the window does differently; the engine's side holds the vector
    /// regardless.
    #[serde(default)]
    #[expect(dead_code, reason = "for the window's test and for people")]
    ui_known_difference: Option<String>,
}

/// What the backend reports about the output (`ControlDescriptor`).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hardware {
    min_duty: f32,
    supports_zero: bool,
    stopping_needs_release: bool,
}

/// Whether the check of the file accepts the document.
#[derive(Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Verdict {
    #[default]
    Accepted,
    Refused,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Expectation {
    celsius: f64,
    duty: Expected,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Expected {
    Percent(f32),
    Word(Word),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Word {
    /// Nought, reached by stopping the fan.
    Stopped,
}

impl Expected {
    fn percent(&self) -> f32 {
        match self {
            Self::Percent(percent) => *percent,
            Self::Word(Word::Stopped) => 0.0,
        }
    }
}

fn vectors() -> Vec<Vector> {
    let file: File = serde_json::from_str(VECTORS).expect("the vector file is well formed");
    file.vectors
}

/// The stored document of one vector: one graph, one control on it.
fn config_of(vector: &Vector) -> Config {
    let mut config = Config::default();
    config.curves.push(CurveDef::Graph {
        id: CURVE.to_owned(),
        name: vector.id.clone(),
        profile: "standard".to_owned(),
        sensor: SENSOR.to_owned(),
        points: vector.points.clone(),
        // Off: the window has no hysteresis, and the vectors leave it out.
        hysteresis: Hysteresis {
            celsius: 0.0,
            ignore_at_limits: true,
        },
        output: hwcockpit_config::Output::Percent,
    });
    config
        .controls
        .insert(CONTROL.to_owned(), vector.control.clone());
    config.profiles[0].assignments.insert(
        CONTROL.to_owned(),
        Mode::Curve {
            curve: CURVE.to_owned(),
        },
    );
    config
}

/// The machine of one vector: the one sensor, and the output as described.
fn inventory_of(vector: &Vector) -> Inventory {
    Inventory {
        sensors: vec![SensorDescriptor {
            wiring: None,
            id: SensorId::new(SENSOR).expect("an identifier"),
            kind: SensorKind::Temperature,
            name: "Temperature".to_owned(),
        }],
        controls: vec![ControlDescriptor {
            id: ControlId::new(CONTROL).expect("an identifier"),
            name: "Fan".to_owned(),
            min_duty: Duty::new(vector.hardware.min_duty),
            supports_zero: vector.hardware.supports_zero,
            stopping_needs_release: vector.hardware.stopping_needs_release,
            automatic_of_its_own: false,
            no_firmware_automatic: false,
            calibrate_first: false,
            consent_first: false,
            prove_first: false,
            consented: false,
            writable: true,
            tachometer: None,
        }],
    }
}

fn readings_at(celsius: f64) -> Readings {
    let mut readings = Readings::new();
    readings.set(
        SensorId::new(SENSOR).expect("an identifier"),
        SensorValue::valid(celsius),
    );
    readings
}

/// Runs one vector the whole way and says where it went wrong, if it did.
fn failures_of(vector: &Vector) -> Vec<String> {
    let mut failures = Vec::new();
    let config = config_of(vector);

    let refused = hwcockpit_config::check(&config)
        .into_iter()
        .filter(|issue| issue.level == Level::Deny)
        .map(|issue| format!("{}: {}", issue.path, issue.message))
        .collect::<Vec<_>>();
    let verdict = if refused.is_empty() {
        Verdict::Accepted
    } else {
        Verdict::Refused
    };
    if verdict != vector.check {
        failures.push(format!(
            "the check says {verdict:?}, the vector {:?}: {refused:?}",
            vector.check
        ));
    }

    let mut plan = plan(&config, &inventory_of(vector));
    if !plan.complaints.is_empty() || plan.assignments.len() != 1 {
        failures.push(format!(
            "planned {} assignments with complaints {:?}",
            plan.assignments.len(),
            plan.complaints
        ));
        return failures;
    }

    let mut regulator = Regulator::new();
    regulator.assign(plan.assignments.remove(0));
    for (index, step) in vector.steps.iter().enumerate() {
        let outcome = regulator.tick(&readings_at(step.celsius), Step::of_seconds(1.0));
        let given = outcome
            .decisions
            .first()
            .and_then(|decision| decision.duty)
            .map(Duty::percent);
        let wanted = step.duty.percent();
        match given {
            Some(duty) if (duty - wanted).abs() <= TOLERANCE => {}
            _ => failures.push(format!(
                "step {index} at {} °C: expected {:?}, the engine gave {given:?}",
                step.celsius, step.duty
            )),
        }
    }
    failures
}

/// Every vector, as the service would drive it.
#[test]
fn every_vector_is_what_the_engine_drives() {
    let vectors = vectors();
    let failed: Vec<String> = vectors
        .iter()
        .flat_map(|vector| {
            failures_of(vector)
                .into_iter()
                .map(move |failure| format!("{}: {failure}", vector.id))
        })
        .collect();
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// The file is a contract, so it is held to its own shape: names that can be
/// found again, and nothing that says nothing.
#[test]
fn the_vectors_are_distinct_and_not_empty() {
    let vectors = vectors();
    assert!(!vectors.is_empty());
    let mut ids: Vec<&str> = vectors.iter().map(|vector| vector.id.as_str()).collect();
    ids.sort_unstable();
    let before = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), before, "two vectors share an id");
    for vector in &vectors {
        assert!(!vector.steps.is_empty(), "{} has no steps", vector.id);
    }
}
