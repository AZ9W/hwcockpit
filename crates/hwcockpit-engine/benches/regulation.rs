// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How long the planner and one pass of the regulator take (NF-004).
//!
//! A machine with eight fan outputs, each following a curve over a
//! temperature of its own - more than the validation machines have, so that
//! a regression shows before it matters. Run with `cargo bench -p
//! hwcockpit-engine`; the overflow checks of ADR-0088 were measured with it.

#![expect(
    clippy::expect_used,
    reason = "a benchmark's fixture: an identifier that does not parse is a broken benchmark"
)]

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use hwcockpit_config::{Config, CurveDef, Hysteresis, Mode, Output};
use hwcockpit_engine::backend::{ControlDescriptor, Inventory, SensorDescriptor};
use hwcockpit_engine::model::{ControlId, Duty, SensorId, SensorKind, SensorValue, Step};
use hwcockpit_engine::regulation::Regulator;
use hwcockpit_engine::{Readings, plan};

/// How many fan outputs, and temperatures, the machine has.
const OUTPUTS: usize = 8;

fn a_machine() -> (Config, Inventory) {
    let mut config = Config::default();
    let mut inventory = Inventory::default();
    for index in 0..OUTPUTS {
        let sensor = format!("lpc/bench/temp/{index}");
        let control = format!("lpc/bench/control/{index}");
        inventory.sensors.push(SensorDescriptor {
            wiring: None,
            id: SensorId::new(sensor.clone()).expect("a sensor id"),
            kind: SensorKind::Temperature,
            name: format!("Temperature {index}"),
        });
        inventory.controls.push(ControlDescriptor {
            id: ControlId::new(control.clone()).expect("a control id"),
            name: format!("Fan {index}"),
            min_duty: Duty::new(20.0),
            supports_zero: false,
            stopping_needs_release: false,
            automatic_of_its_own: false,
            no_firmware_automatic: false,
            calibrate_first: false,
            consent_first: false,
            prove_first: false,
            consented: false,
            writable: true,
            tachometer: None,
        });
        let curve = format!("curve-{index}");
        config.curves.push(CurveDef::Linear {
            id: curve.clone(),
            name: curve.clone(),
            profile: "standard".to_owned(),
            sensor,
            min_celsius: 30.0,
            max_celsius: 80.0,
            min_percent: 20.0,
            max_percent: 100.0,
            hysteresis: Hysteresis::default(),
            output: Output::Percent,
        });
        config.profiles[0]
            .assignments
            .insert(control, Mode::Curve { curve });
    }
    (config, inventory)
}

fn readings(inventory: &Inventory) -> Readings {
    let mut readings = Readings::new();
    for (index, sensor) in inventory.sensors.iter().enumerate() {
        #[expect(
            clippy::cast_precision_loss,
            reason = "an index below ten, exact in a float"
        )]
        let celsius = 40.0 + 3.0 * index as f64;
        readings.set(sensor.id.clone(), SensorValue::valid(celsius));
    }
    readings
}

fn the_planner(criterion: &mut Criterion) {
    let (config, inventory) = a_machine();
    criterion.bench_function("plan, eight outputs", |bench| {
        bench.iter(|| plan(black_box(&config), black_box(&inventory)));
    });
}

fn one_pass(criterion: &mut Criterion) {
    let (config, inventory) = a_machine();
    let mut regulator = Regulator::new();
    for assignment in plan(&config, &inventory).assignments {
        regulator.assign(assignment);
    }
    let readings = readings(&inventory);
    criterion.bench_function("tick, eight outputs", |bench| {
        bench.iter(|| regulator.tick(black_box(&readings), Step::of_seconds(1.0)));
    });
}

criterion_group!(regulation, the_planner, one_pass);
criterion_main!(regulation);
