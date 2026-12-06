// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The store that decides which fan is driven down to a standstill next. The
//! proposal of a tachometer is never a guess, a pump is out of every list the
//! sequence walks, and the states come in their order.

use hwcockpit_ipc::CalibrationProgress;
use serde_json::{Value, json};

use super::*;
use crate::words::Speech;

/// The machine these tests are set on: two headers, two tachometers.
struct World {
    controls: Vec<ControlInfo>,
    sensors: Vec<SensorInfo>,
    config: Config,
    info: Option<SystemInfo>,
    status: Option<SystemStatus>,
    operate: bool,
    manage: bool,
    connected: bool,
    setup: Setup,
    calibrations: Calibrations,
    identifications: Identifications,
    requests: Requests,
}

fn control(id: &str, extra: &Value) -> ControlInfo {
    let mut value = json!({
        "id": id, "name": id, "min_duty": 0.0, "supports_zero": true,
        "stopping_needs_release": false, "writable": true,
    });
    if let (Some(base), Some(more)) = (value.as_object_mut(), extra.as_object()) {
        base.extend(more.clone());
    }
    serde_json::from_value(value).expect("a control")
}

fn sensor(id: &str, kind: &str) -> SensorInfo {
    serde_json::from_value(json!({ "id": id, "kind": kind, "name": id, "unit": "" }))
        .expect("a sensor")
}

fn config(controls: &Value) -> Config {
    document(&json!({ "controls": controls })).expect("a configuration")
}

/// A stored configuration: the default document with these parts over it.
fn document(overlay: &Value) -> Result<Config, serde_json::Error> {
    let mut base = serde_json::to_value(Config::default())?;
    if let (Some(base), Some(overlay)) = (base.as_object_mut(), overlay.as_object()) {
        base.extend(overlay.clone());
    }
    serde_json::from_value(base)
}

fn calibration() -> Value {
    json!({ "start": 30, "stop": 20, "rpm_min": 480, "rpm_max": 1700, "table": [[20, 480], [100, 1700]] })
}

impl World {
    fn new() -> Self {
        Self {
            controls: vec![
                control("pwm/0", &json!({ "tachometer": "fan/0" })),
                control("pwm/1", &json!({})),
            ],
            sensors: vec![
                sensor("lpc/nct6798d/temp/0", "temperature"),
                sensor("fan/0", "speed"),
                sensor("fan/1", "speed"),
            ],
            config: config(&json!({})),
            info: None,
            status: None,
            operate: true,
            manage: false,
            connected: true,
            setup: Setup::default(),
            calibrations: Calibrations::default(),
            identifications: Identifications::default(),
            requests: Requests::default(),
        }
    }

    fn machine(&self) -> Machine<'_> {
        Machine {
            controls: &self.controls,
            sensors: &self.sensors,
            layout: true,
            config: Some(&self.config),
            info: self.info.as_ref(),
            status: self.status.as_ref(),
            connected: self.connected,
            operate: self.operate,
            manage: self.manage,
            proving: false,
        }
    }

    /// Does something with the setup, as the page does.
    fn act(&mut self, what: impl FnOnce(&mut Setup, &Machine<'_>, &mut Desk<'_>)) {
        let machine = Machine {
            controls: &self.controls,
            sensors: &self.sensors,
            layout: true,
            config: Some(&self.config),
            info: self.info.as_ref(),
            status: self.status.as_ref(),
            connected: self.connected,
            operate: self.operate,
            manage: self.manage,
            proving: false,
        };
        let mut desk = Desk {
            calibrations: &mut self.calibrations,
            identifications: &mut self.identifications,
            requests: &mut self.requests,
        };
        what(&mut self.setup, &machine, &mut desk);
    }

    fn state_of(&self, id: &str) -> PortState {
        self.port(id, |port| port.state)
    }

    fn port<T>(&self, id: &str, read: impl Fn(&Port<'_>) -> T) -> T {
        let machine = self.machine();
        let ports = self
            .setup
            .ports(&machine, &self.calibrations, &self.identifications);
        read(
            ports
                .iter()
                .find(|port| port.control.id == id)
                .expect("a port"),
        )
    }

    /// The questions put since the last look, by method.
    fn asked(&mut self) -> Vec<crate::requests::Request> {
        self.requests.take()
    }

    /// The service answers the start it was asked for.
    fn started(&mut self) {
        self.calibrations.answered(
            Reply::CalibrationStarted,
            &Ok(json!({})),
            &mut self.requests,
        );
    }

    /// The service says how a calibration goes, and the frame hears it
    /// (`follow`).
    fn says(&mut self, word: Value) {
        let progress: CalibrationProgress = serde_json::from_value(word).expect("progress");
        self.calibrations.follow(Some(&progress), true, 0);
        self.hear();
    }

    /// The ends handed to the setup, as `follow` hands them.
    fn hear(&mut self) {
        let ended = self.calibrations.take_ended();
        let identified = self.identifications.take_ended();
        self.act(|setup, machine, desk| {
            for run in &ended {
                setup.ended(run, machine, desk);
            }
            for run in &identified {
                setup.identified(run);
            }
        });
    }
}

fn starts(asked: &[crate::requests::Request]) -> Vec<Value> {
    asked
        .iter()
        .filter(|request| request.method == "calibration.start")
        .map(|request| request.params.clone())
        .collect()
}

#[test]
fn a_fan_is_measured_by_the_pairing_the_hardware_or_nothing_never_a_guess() {
    let mut world = World::new();
    world.config = config(&json!({ "pwm/1": { "paired_sensor": "fan/1" } }));
    assert_eq!(
        world.port("pwm/1", |port| port.paired.clone()),
        Some("fan/1".to_owned())
    );
    assert_eq!(world.port("pwm/1", |port| port.tachometer.clone()), "fan/1");
    assert_eq!(
        world.port("pwm/0", |port| port.suggested.clone()),
        Some("fan/0".to_owned())
    );

    world.config = config(&json!({}));
    assert_eq!(world.port("pwm/1", |port| port.proposed.clone()), "");
    // What was stored and is not on this machine any more is nothing.
    world.config = config(&json!({ "pwm/1": { "paired_sensor": "fan/9" } }));
    assert_eq!(world.port("pwm/1", |port| port.paired.clone()), None);
    assert_eq!(world.port("pwm/1", |port| port.tachometer.clone()), "");
    // What somebody chose wins; an empty choice falls back to the proposal.
    world.setup.choose_tachometer("pwm/0", "fan/1");
    assert_eq!(world.port("pwm/0", |port| port.tachometer.clone()), "fan/1");
    world.config = config(&json!({ "pwm/1": { "paired_sensor": "fan/1" } }));
    world.setup.choose_tachometer("pwm/1", "");
    assert_eq!(world.port("pwm/1", |port| port.tachometer.clone()), "fan/1");
}

#[test]
fn the_states_come_in_their_order() {
    let mut world = World::new();
    assert_eq!(world.state_of("pwm/0"), PortState::Waiting);
    world.config = config(&json!({ "pwm/0": { "calibration": calibration() } }));
    assert_eq!(world.state_of("pwm/0"), PortState::Measured);
    world.config = config(&json!({ "pwm/0": { "role": "pump", "calibration": calibration() } }));
    assert_eq!(world.state_of("pwm/0"), PortState::Pump);
    world.setup.skip("pwm/0");
    assert_eq!(world.state_of("pwm/0"), PortState::Skipped);
    world.setup.include("pwm/0");
    assert_eq!(world.state_of("pwm/0"), PortState::Pump);
    world.controls[0] = control("pwm/0", &json!({ "writable": false }));
    assert_eq!(world.state_of("pwm/0"), PortState::ReadOnly);
    world.controls[0] = control("gpu/nvidia/0/cooler/0", &json!({ "writable": true }));
    assert_eq!(world.state_of("gpu/nvidia/0/cooler/0"), PortState::Card);
}

#[test]
fn a_failure_of_this_setup_outweighs_an_older_result() {
    let mut world = World::new();
    world.config = config(&json!({ "pwm/0": { "calibration": calibration() } }));
    world.act(|setup, machine, desk| setup.measure_one("pwm/0", machine, desk));
    world.started();
    assert_eq!(world.state_of("pwm/0"), PortState::Measuring);
    world.says(json!({ "control": "pwm/0", "state": "aborted", "problem": "no_tacho" }));
    assert_eq!(world.state_of("pwm/0"), PortState::Failed);
    assert_eq!(
        world.port("pwm/0", |port| port
            .failure
            .clone()
            .and_then(|failure| failure.problem)),
        Some("no_tacho".to_owned())
    );
}

#[test]
fn the_sequence_walks_the_ports_and_ends() {
    let mut world = World::new();
    world.config = config(&json!({ "pwm/1": { "paired_sensor": "fan/1" } }));
    world.act(Setup::measure_all);
    assert_eq!(world.setup.sequence, ["pwm/0", "pwm/1"]);
    assert!(world.setup.sequencing);
    assert_eq!(world.setup.progress(), Some((1, 2)));
    assert_eq!(
        starts(&world.asked()),
        [json!({ "control": "pwm/0", "tachometer": "fan/0" })]
    );
    world.started();
    world.says(json!({ "control": "pwm/0", "state": "done", "result": calibration() }));
    assert_eq!(
        starts(&world.asked()),
        [json!({ "control": "pwm/1", "tachometer": "fan/1" })]
    );
    world.started();
    world.says(json!({ "control": "pwm/1", "state": "done", "result": calibration() }));
    assert!(!world.setup.sequencing);
    assert_eq!(world.setup.queue, Vec::<String>::new());
}

/// A calibration ended for the emergency rule's lost source ends the sequence,
/// as one ended by the rule taking hold: the next fan's would end the same way.
#[test]
fn a_lost_source_of_the_rule_ends_the_sequence() {
    for problem in ["emergency", "source_lost"] {
        let mut world = World::new();
        world.config = config(&json!({ "pwm/1": { "paired_sensor": "fan/1" } }));
        world.act(Setup::measure_all);
        world.started();
        let _ = world.asked();
        world.says(json!({ "control": "pwm/0", "state": "aborted", "problem": problem }));
        assert_eq!(starts(&world.asked()), Vec::<Value>::new(), "{problem}");
        assert!(!world.setup.sequencing, "{problem}");
    }
}

#[test]
fn a_port_that_lost_its_tachometer_while_it_waited_is_not_started() {
    let mut world = World::new();
    world.config = config(&json!({ "pwm/1": { "paired_sensor": "fan/1" } }));
    world.act(Setup::measure_all);
    world.started();
    let _ = world.asked();
    world.config = config(&json!({}));
    world.says(json!({ "control": "pwm/0", "state": "done", "result": calibration() }));
    assert_eq!(starts(&world.asked()), Vec::<Value>::new());
    assert!(!world.setup.sequencing);
}

#[test]
fn nothing_is_started_while_something_else_holds_the_bench() {
    let mut world = World::new();
    world
        .calibrations
        .begin("pwm/1", "fan/1", &mut world.requests);
    let _ = world.asked();
    world.act(Setup::measure_all);
    assert_eq!(starts(&world.asked()), Vec::<Value>::new());
    assert!(!world.setup.sequencing);
}

/// "the bench": "is held by a proof run, as by a calibration" - the run the
/// model heard of, as `Machine::of` reads it.
#[test]
fn the_bench_is_held_by_a_proof_run_as_by_a_calibration() {
    let world = World::new();
    let mut model = Model::default();
    let free = Machine::of(&model);
    assert!(!bench_busy(
        &world.calibrations,
        &world.identifications,
        &free
    ));
    model.proof = Some(
        serde_json::from_value(json!({ "control": "lpc/nct6779d/control/2", "state": "running" }))
            .expect("progress"),
    );
    let proving = Machine::of(&model);
    assert!(bench_busy(
        &world.calibrations,
        &world.identifications,
        &proving
    ));
}

#[test]
fn a_pump_is_never_measured_and_leaves_the_queue_and_its_count() {
    let mut world = World::new();
    world.config =
        config(&json!({ "pwm/0": { "role": "pump" }, "pwm/1": { "paired_sensor": "fan/1" } }));
    {
        let machine = world.machine();
        let ports = world
            .setup
            .ports(&machine, &world.calibrations, &world.identifications);
        assert_eq!(
            Setup::pending(&ports)
                .iter()
                .map(|port| port.control.id.as_str())
                .collect::<Vec<_>>(),
            ["pwm/1"]
        );
    }
    world.act(|setup, machine, desk| setup.measure_one("pwm/0", machine, desk));
    assert!(
        starts(&world.asked())
            .iter()
            .all(|start| start["control"] != "pwm/0")
    );

    // A port becomes a pump while the fan before it turns.
    let mut world = World::new();
    world.config = config(&json!({ "pwm/1": { "paired_sensor": "fan/1" } }));
    world.act(Setup::measure_all);
    world.started();
    assert_eq!(world.setup.queue, ["pwm/1"]);
    world
        .act(|setup, machine, desk| setup.choose_role("pwm/1", Some(FanRole::Pump), machine, desk));
    assert_eq!(world.setup.queue, Vec::<String>::new());
    assert_eq!(world.setup.sequence, ["pwm/0"]);
    let _ = world.asked();
    world.says(json!({ "control": "pwm/0", "state": "done", "result": calibration() }));
    assert_eq!(starts(&world.asked()), Vec::<Value>::new());
    assert!(!world.setup.sequencing);
    assert_eq!(world.state_of("pwm/1"), PortState::Pump);
}

#[test]
fn a_fan_that_turns_out_to_be_a_pump_while_measured_is_stopped() {
    let mut world = World::new();
    world.config = config(&json!({ "pwm/1": { "paired_sensor": "fan/1" } }));
    world.act(Setup::measure_all);
    world.started();
    world.says(json!({ "control": "pwm/0", "state": "running", "duty": 40.0, "rpm": 700.0 }));
    assert_eq!(world.state_of("pwm/0"), PortState::Measuring);
    let _ = world.asked();
    world
        .act(|setup, machine, desk| setup.choose_role("pwm/0", Some(FanRole::Pump), machine, desk));
    assert_eq!(
        world
            .asked()
            .iter()
            .filter(|request| request.method == "calibration.cancel")
            .count(),
        1
    );
    world.says(json!({ "control": "pwm/0", "state": "aborted", "problem": "cancelled" }));
    assert_eq!(
        starts(&world.asked()),
        [json!({ "control": "pwm/1", "tachometer": "fan/1" })]
    );
    assert_eq!(world.state_of("pwm/0"), PortState::Pump);
    assert!(!world.setup.failed.contains_key("pwm/0"));
}

#[test]
fn going_on_waits_for_every_answer_and_hands_on_the_measured_and_the_pumps() {
    let mut world = World::new();
    let machine = world.machine();
    let ports = world
        .setup
        .ports(&machine, &world.calibrations, &world.identifications);
    assert!(!Setup::can_continue_from_step_2(&ports, false));

    world.config =
        config(&json!({ "pwm/0": { "calibration": calibration() }, "pwm/1": { "role": "pump" } }));
    let machine = world.machine();
    let ports = world
        .setup
        .ports(&machine, &world.calibrations, &world.identifications);
    assert!(Setup::can_continue_from_step_2(&ports, false));
    // Not while a fan is still turning.
    assert!(!Setup::can_continue_from_step_2(&ports, true));
    assert_eq!(Setup::regulated(&ports), ["pwm/0", "pwm/1"]);
    assert!(Setup::has_pumps(&ports));
    assert!(!world.setup.pump_curve(&ports, &machine));
}

#[test]
fn a_pump_on_a_curve_fest_is_held_and_one_on_a_graph_released() {
    let mut world = World::new();
    let pump_on = |kind: &str| -> Config {
        let curve = if kind == "flat" {
            json!({ "type": "flat", "id": "leise-pump", "name": "Pumpe", "profile": "leise", "percent": 100 })
        } else {
            json!({
                "type": "graph", "id": "leise-pump", "name": "Pumpe", "profile": "leise",
                "sensor": "cpu/package", "points": [[30, 60], [70, 100]],
                "hysteresis": { "celsius": 2, "ignore_at_limits": false },
            })
        };
        document(&json!({
            "controls": { "pwm/1": { "role": "pump" } },
            "curves": [curve],
            "profiles": [{ "id": "leise", "name": "Leise", "assignments": { "pwm/1": { "mode": "curve", "curve": "leise-pump" } } }],
            "active_profile": "leise",
        }))
        .expect("config")
    };
    world.config = pump_on("flat");
    let machine = world.machine();
    let ports = world
        .setup
        .ports(&machine, &world.calibrations, &world.identifications);
    assert!(!world.setup.pump_curve(&ports, &machine));
    world.config = pump_on("graph");
    let machine = world.machine();
    let ports = world
        .setup
        .ports(&machine, &world.calibrations, &world.identifications);
    assert!(world.setup.pump_curve(&ports, &machine));
}

#[test]
fn the_overview_offers_it_while_nothing_is_set_up_and_says_why_not() {
    let mut world = World::new();
    assert!(world.setup.offered(&world.machine()));
    assert_eq!(world.setup.withheld(&world.machine()), None);

    world.operate = false;
    assert!(!world.setup.offered(&world.machine()));
    assert_eq!(
        world.setup.withheld(&world.machine()),
        Some(Withheld::Operate)
    );
    world.controls = vec![control("pwm/0", &json!({ "writable": false }))];
    assert_eq!(
        world.setup.withheld(&world.machine()),
        Some(Withheld::Writable)
    );

    let mut world = World::new();
    world.config = document(&json!({
        "curves": [{ "type": "flat", "id": "f", "name": "F", "profile": "p1", "percent": 40 }],
        "profiles": [{ "id": "p1", "name": "Leise", "assignments": { "pwm/0": { "mode": "curve", "curve": "f" } } }],
        "active_profile": "p1",
    }))
    .expect("config");
    assert!(!world.setup.offered(&world.machine()));
    assert_eq!(world.setup.withheld(&world.machine()), None);

    let mut world = World::new();
    world.connected = false;
    world.operate = false;
    assert!(!world.setup.offered(&world.machine()));
    assert_eq!(world.setup.withheld(&world.machine()), None);

    let mut world = World::new();
    world.act(|setup, _, desk| setup.later(desk));
    assert!(world.setup.dismissed && !world.setup.open);
    assert!(!world.setup.offered(&world.machine()));
    let mut world = World::new();
    world.setup.reopen();
    assert!(world.setup.open);
    assert!(!world.setup.offered(&world.machine()));
}

#[test]
fn a_machine_whose_service_takes_no_fan_over_stops_at_the_hardware() {
    let mut world = World::new();
    let info = |warnings: &[&str]| -> SystemInfo {
        serde_json::from_value(json!({
            "service": "0.1.0", "protocol": 1, "driver": { "usable": true }, "chips": [],
            "warnings": warnings,
        }))
        .expect("info")
    };
    world.info = Some(info(&["driver_unavailable", "emergency_unarmed"]));
    assert_eq!(Setup::unarmed(&world.machine()), ["emergency_unarmed"]);
    world.info = Some(info(&["unguarded"]));
    world.status = Some(
        serde_json::from_value(json!({ "regulating": false, "holding": "unguarded", "emergency": false, "emergency_state": "armed", "uptime_s": 1, "cycles": 1 }))
            .expect("status"),
    );
    assert_eq!(Setup::unarmed(&world.machine()), ["unguarded"]);
    world.setup.reopen();
    world.act(|setup, machine, _| setup.forward(machine));
    assert_eq!(world.setup.step(), 1);
    // Still offered, so the reason can be read.
    world.setup.open = false;
    assert!(world.setup.offered(&world.machine()));

    let mut world = World::new();
    world.status = Some(
        serde_json::from_value(json!({ "regulating": false, "holding": "nothing_assigned", "emergency": false, "emergency_state": "armed", "uptime_s": 1, "cycles": 1 }))
            .expect("status"),
    );
    assert_eq!(Setup::unarmed(&world.machine()), Vec::<String>::new());
    world.setup.reopen();
    world.act(|setup, machine, _| setup.forward(machine));
    assert_eq!(world.setup.step(), 2);
}

#[test]
fn later_stops_the_sequence_hands_the_fan_back_and_leaves_others_alone() {
    let mut world = World::new();
    world.config = config(&json!({ "pwm/1": { "paired_sensor": "fan/1" } }));
    world.act(Setup::measure_all);
    let _ = world.asked();
    world.act(|setup, _, desk| setup.later(desk));
    assert!(!world.setup.sequencing && world.setup.queue.is_empty());
    // The cancel waits for the start it would otherwise overtake.
    world.started();
    assert_eq!(
        world
            .asked()
            .iter()
            .filter(|request| request.method == "calibration.cancel")
            .count(),
        1
    );

    let mut world = World::new();
    world.act(|setup, _, desk| setup.later(desk));
    assert_eq!(world.asked(), Vec::new());

    // Somebody else's run.
    let mut world = World::new();
    world.says(json!({ "control": "pwm/1", "state": "running", "duty": 80.0, "rpm": 900.0 }));
    world.act(|setup, _, desk| setup.later(desk));
    assert_eq!(world.asked(), Vec::new());
    assert!(world.calibrations.busy());
}

#[test]
fn the_steps_go_forward_and_back_and_stop_at_either_end() {
    let world = World::new();
    let mut setup = Setup::default();
    assert_eq!(setup.step(), 1);
    setup.back();
    assert_eq!(setup.step(), 1);
    for _ in 0..5 {
        setup.forward(&world.machine());
    }
    assert_eq!(setup.step(), 4);
    setup.back();
    assert_eq!(setup.step(), 3);
}

/// The store is asked once without acceptance, a refusal stays with the step,
/// and a store that goes through moves on to the summary with what was
/// written.
#[test]
fn the_preset_is_stored_on_the_revision_read_and_a_refusal_kept() {
    let speech = Speech::default();
    let mut world = World::new();
    world.config = config(&json!({ "pwm/0": { "calibration": calibration() } }));
    world.setup.skip("pwm/1");
    world.act(Setup::save);
    assert!(world.setup.saving);
    let asked = world.asked();
    assert_eq!(asked[0].method, "config.get");
    let Reply::SetupRead(number) = asked[0].reply else {
        panic!("not the setup's read");
    };
    let read =
        json!({ "revision": 4, "config": serde_json::to_value(&world.config).expect("config") });
    world.act(|setup, _, desk| {
        setup.answered(Reply::SetupRead(number), &Ok(read.clone()), desk, &*speech);
    });
    let put = world.asked();
    assert_eq!(put[0].method, "config.put");
    assert_eq!(put[0].params["base_revision"], 4);
    assert!(put[0].params.get("accept_warnings").is_none());
    assert_eq!(put[0].params["config"]["active_profile"], "leise");

    let refusal = Failure::of(FailureCode::Unauthorized);
    world.act(|setup, _, desk| {
        setup.answered(
            Reply::SetupStored(number),
            &Err(refusal.clone()),
            desk,
            &*speech,
        );
    });
    assert_eq!(
        world
            .setup
            .save_failure
            .as_ref()
            .map(|failure| failure.code),
        Some(refusal.code)
    );
    assert!(world.setup.saved.is_none() && !world.setup.saving);

    world.act(Setup::save);
    let Reply::SetupRead(again) = world.asked()[0].reply else {
        panic!("not the setup's read");
    };
    world.act(|setup, _, desk| {
        setup.answered(Reply::SetupRead(again), &Ok(read.clone()), desk, &*speech);
    });
    let _ = world.asked();
    world.act(|setup, _, desk| {
        setup.answered(
            Reply::SetupStored(again),
            &Ok(json!({ "revision": 5 })),
            desk,
            &*speech,
        );
    });
    assert_eq!(world.setup.step(), 4);
    let saved = world.setup.saved.clone().expect("saved");
    assert_eq!(saved.choice.controls, ["pwm/0"]);
    assert_eq!(saved.sensor_name, "lpc/nct6798d/temp/0");
    assert_eq!(saved.roles, [FanRole::Cpu]);
}

/// Closing without a preset writes the names given, and nothing where
/// nothing is new.
#[test]
fn closing_without_a_preset_writes_only_what_is_new() {
    let mut world = World::new();
    world.setup.reopen();
    world.act(Setup::without_preset);
    assert_eq!(world.asked(), Vec::new());
    assert!(!world.setup.open && world.setup.dismissed);

    let mut world = World::new();
    world.setup.reopen();
    world.act(|setup, machine, desk| setup.name("pwm/0", "  Front  ", machine, desk));
    world.act(Setup::without_preset);
    assert_eq!(world.asked()[0].method, "config.get");
    assert!(world.setup.open, "open until the store went through");
}

/// The answer of an identification the setup started becomes the port's
/// choice, and the fan that came to rest is the one asked about.
#[test]
fn an_identification_the_setup_started_chooses_what_it_found() {
    let mut world = World::new();
    world.setup.reopen();
    world.act(|setup, machine, desk| setup.identify("pwm/1", machine, desk));
    assert_eq!(world.asked()[0].method, "identify.start");
    world
        .identifications
        .answered(Reply::IdentifyStarted, &Ok(json!({})), &mut world.requests);
    let done: hwcockpit_ipc::IdentifyProgress = serde_json::from_value(json!({
        "control": "pwm/1", "state": "done",
        "followers": [{ "sensor": "fan/1", "rpm_high": 1600.0, "rpm_low": 1100.0 }],
    }))
    .expect("progress");
    world.identifications.follow(Some(&done), None, true);
    world.hear();
    assert_eq!(world.port("pwm/1", |port| port.tachometer.clone()), "fan/1");
    assert_eq!(
        world.port("pwm/1", |port| port.found.clone()),
        Some("fan/1".to_owned())
    );
    let machine = world.machine();
    let ports = world
        .setup
        .ports(&machine, &world.calibrations, &world.identifications);
    assert_eq!(
        world
            .setup
            .asking(&ports)
            .map(|port| port.control.id.as_str()),
        Some("pwm/1")
    );
}

/// "what it says about the profiles": "has none until something has been
/// read" - a configuration nobody has seen says nothing either way, so the
/// window does not say that HardwareCockpit regulates nothing while it is still
/// asking; read, an empty one does.
#[test]
fn nothing_is_said_to_be_regulated_before_the_configuration_is_read() {
    let unread = Machine {
        controls: &[],
        sensors: &[],
        layout: true,
        config: None,
        info: None,
        status: None,
        connected: true,
        operate: true,
        manage: false,
        proving: false,
    };
    assert!(!unread.nothing_regulated());
    let empty = crate::contents::tests::a_config(json!({}));
    let read = Machine {
        config: Some(&empty),
        ..unread
    };
    assert!(read.nothing_regulated());
}

/// "is being measured while it is on the bench, whoever put it there": a
/// calibration begun outside the setup - from the outputs page - shows the
/// port as measured, before its role, and as the one asked about.
#[test]
fn is_being_measured_while_it_is_on_the_bench_whoever_put_it_there() {
    let mut world = World::new();
    world
        .calibrations
        .begin("pwm/0", "fan/0", &mut world.requests);
    assert_eq!(world.state_of("pwm/0"), PortState::Measuring);
    let machine = world.machine();
    let ports = world
        .setup
        .ports(&machine, &world.calibrations, &world.identifications);
    assert_eq!(
        world
            .setup
            .asking(&ports)
            .map(|port| port.control.id.as_str()),
        Some("pwm/0")
    );
}

/// "is every open port that has something to measure it by": the port
/// without a tachometer is left out.
#[test]
fn is_every_open_port_that_has_something_to_measure_it_by() {
    let world = World::new();
    let machine = world.machine();
    let ports = world
        .setup
        .ports(&machine, &world.calibrations, &world.identifications);
    assert_eq!(
        Setup::pending(&ports)
            .iter()
            .map(|port| port.control.id.as_str())
            .collect::<Vec<_>>(),
        ["pwm/0"]
    );
}

/// "drops a port from the queue when it is skipped mid-run".
#[test]
fn drops_a_port_from_the_queue_when_it_is_skipped_mid_run() {
    let mut world = World::new();
    world.config = config(&json!({ "pwm/1": { "paired_sensor": "fan/1" } }));
    world.act(Setup::measure_all);
    world.started();
    world.setup.skip("pwm/1");
    assert_eq!(world.setup.queue, Vec::<String>::new());
    assert_eq!(world.setup.sequence, ["pwm/0"]);
}

/// "leaves a skipped port out of what is driven": measured, and skipped
/// after all.
#[test]
fn leaves_a_skipped_port_out_of_what_is_driven() {
    let mut world = World::new();
    world.config = config(&json!({ "pwm/0": { "calibration": calibration() } }));
    assert_eq!(world.state_of("pwm/0"), PortState::Measured);
    world.setup.skip("pwm/0");
    let machine = world.machine();
    let ports = world
        .setup
        .ports(&machine, &world.calibrations, &world.identifications);
    assert_eq!(Setup::regulated(&ports), Vec::<String>::new());
}

/// "does not on a machine with nothing writable on it": with the right to
/// operate.
#[test]
fn is_not_offered_on_a_machine_with_nothing_writable_on_it() {
    let mut world = World::new();
    assert!(world.operate);
    world.controls = vec![control("pwm/0", &json!({ "writable": false }))];
    assert!(!world.setup.offered(&world.machine()));
}

/// "says nothing before the layout has come": no controls yet, and no
/// "no writable output" for the moment before the first enumeration.
#[test]
fn says_nothing_before_the_layout_has_come() {
    let mut world = World::new();
    world.operate = false;
    world.controls = Vec::new();
    let machine = Machine {
        layout: false,
        ..world.machine()
    };
    assert_eq!(world.setup.withheld(&machine), None);
}

/// "says nothing more once somebody hid it": without the right, after
/// "Später".
#[test]
fn says_nothing_more_once_somebody_hid_it() {
    let mut world = World::new();
    world.operate = false;
    assert_eq!(
        world.setup.withheld(&world.machine()),
        Some(Withheld::Operate)
    );
    world.act(|setup, _, desk| setup.later(desk));
    assert_eq!(world.setup.withheld(&world.machine()), None);
}

/// "is known by what the loop holds for, too": the status alone, with no
/// warning in the description.
#[test]
fn is_known_by_what_the_loop_holds_for_too() {
    let mut world = World::new();
    world.info = None;
    world.status = Some(
        serde_json::from_value(json!({ "regulating": false, "holding": "unguarded", "emergency": false, "emergency_state": "armed", "uptime_s": 1, "cycles": 1 }))
            .expect("status"),
    );
    assert_eq!(Setup::unarmed(&world.machine()), ["unguarded"]);
}

/// A data directory the service could not secure takes no fan over either
/// (ADR-0221): by the warning and by the status alone, each said once.
#[test]
fn an_unsafe_data_directory_stops_the_setup_at_the_hardware_too() {
    let mut world = World::new();
    world.info = Some(
        serde_json::from_value(json!({
            "service": "0.1.0", "protocol": 1, "driver": { "usable": true }, "chips": [],
            "warnings": ["data_directory_unsafe"],
        }))
        .expect("info"),
    );
    world.status = Some(
        serde_json::from_value(json!({ "regulating": false, "holding": "data_directory_unsafe", "emergency": false, "emergency_state": "armed", "uptime_s": 1, "cycles": 1 }))
            .expect("status"),
    );
    assert_eq!(Setup::unarmed(&world.machine()), ["data_directory_unsafe"]);
    world.info = None;
    assert_eq!(Setup::unarmed(&world.machine()), ["data_directory_unsafe"]);
}
