// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The first-run setup.
//!
//! One instance for the window (`State::setup`): the setup is a shape the
//! window takes rather than a dialog one page owns, and the overview offers
//! it again from outside. What the answers become is decided in
//! `presets.rs`; this decides what is asked, in which order, and when.
//!
//! Nothing is measured here. Every run goes through the shared calibration,
//! so a fan measured by the setup looks and stops exactly like one measured
//! from its output or from the command line - the setup only decides which
//! fan comes next. The same holds for finding out which sensor a fan is on:
//! that is the shared identification's, and the setup only takes up what it
//! found.
//!
//! What the setup derives from the readings and the stored configuration
//! is reckoned on demand from a [`Machine`], the model's part the setup
//! reads; what ends while it waits it hears through [`follow`], which the
//! frame calls every frame.
//!
//! What only the right to manage may change - taking the role "Pumpe" off a
//! port, saying that no pump hangs on one (ADR-0225) - a session without that
//! right hands to the command line run elevated, one prompt each, and carries
//! on unelevated (ADR-0263): [`Setup::take_pump_off`], and the answer about a
//! pump through the shared calibration (`Calibrations::rule_out_pump`). A
//! session with the right - a window started as administrator by hand - keeps
//! the role in its answers and stores the answer about a pump itself, as
//! before.
//!
//! Taking the role "CPU" off a port whose standstill nobody decided is an
//! answer like any other, for every session: the setup stores "may not
//! stand still" beside the new role, which takes no floor away
//! (`crate::presets::give_role`, ADR-0271), and says so under the roles
//! ([`Machine::keeps_turning`]).

use hwcockpit_ipc::methods::{self, Nothing};
use std::collections::{BTreeMap, BTreeSet};

use hwcockpit_config::{Config, FanRole, Mode};
use hwcockpit_ipc::{ConfigResult, ControlInfo, Right, SensorInfo, SystemInfo, SystemStatus};

use crate::bridge::{Failure, FailureCode};
use crate::calibration::{Calibrations, Run, RunState};
use crate::identify::{self, Identification, Identifications};
use crate::model::Model;
use crate::presets::{
    FALLBACK_ROLE, Preset, SetupChoice, case_sensor, role_from_name, roles_written, with_answers,
    with_setup,
};
use crate::requests::{Answer, Reply, Requests};
use crate::words::Words;

/// The four steps: hardware, measuring, preset, done (`SetupStep`).
pub(crate) const STEPS: u8 = 4;

/// The number of the notice of what HardwareCockpit can do to the hardware, which
/// stands before the setup's first step until this account has read it
/// (ADR-0286): raised whenever its text changes (`Words::notice_paragraphs`),
/// so that whoever read an older text is shown the newer once. The setup
/// package shows the same text under the same number (`HWCOCKPIT_NOTICE` in
/// `windows/installer.nsi`, held to this by
/// `the_setup_package_says_the_notice_the_window_says` in
/// `installer_script.rs`).
pub(crate) const NOTICE: u32 = 1;

/// Where one port stands in the setup (`PortState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PortState {
    Waiting,
    Measuring,
    Measured,
    Skipped,
    Failed,
    /// A port this build may not drive (ADR-0014).
    ReadOnly,
    /// A port whose role is pump (ADR-0019), answered without a measurement.
    Pump,
    /// A graphics card's cooler (ADR-0041, ADR-0188): its card's.
    Card,
}

/// Why a measurement the setup started ended without a result
/// (`PortFailure`): a refusal, or a run that began and did not finish.
#[derive(Debug, Clone)]
pub(crate) struct PortFailure {
    pub(crate) problem: Option<String>,
    pub(crate) refusal: Option<Failure>,
}

/// One control, as the measuring step shows it (`Port`).
#[derive(Debug, Clone)]
pub(crate) struct Port<'a> {
    pub(crate) control: &'a ControlInfo,
    pub(crate) state: PortState,
    /// The speed sensor it will be measured by; empty while none is chosen.
    pub(crate) tachometer: String,
    /// The sensor it is paired with, if the machine still reports it.
    pub(crate) paired: Option<String>,
    /// The hardware's candidate (F-003), if the machine still reports it.
    pub(crate) suggested: Option<String>,
    /// The sensor offered before anybody chose.
    pub(crate) proposed: String,
    pub(crate) failure: Option<PortFailure>,
    /// Whether its fan is being identified right now, whoever started it.
    pub(crate) identifying: bool,
    /// How the last identification this setup started for it ended.
    pub(crate) identified: Option<Identification>,
    /// The sensor the latest answer for it found, whoever asked.
    pub(crate) found: Option<String>,
    /// What it does in the case (ADR-0018), as far as anybody has said.
    pub(crate) role: Option<FanRole>,
}

/// What the setup stored, for the last step to report (`Saved`).
#[derive(Debug, Clone)]
pub(crate) struct Saved {
    pub(crate) choice: SetupChoice,
    /// The temperature the processor's and the radiators' curves follow.
    pub(crate) sensor_name: String,
    /// The temperature the case curves follow.
    pub(crate) case_sensor_name: String,
    /// The roles curves were written for, in the order of `ROLES`.
    pub(crate) roles: Vec<FanRole>,
    /// How many of the controls driven are pumps (ADR-0019).
    pub(crate) pumps: usize,
}

/// Why the overview withholds the offer (`withheld`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Withheld {
    /// No output this build may write (ADR-0014).
    Writable,
    /// A session without the right "Bedienen".
    Operate,
}

/// Codes after which measuring the next fan makes no sense (`ENDS_SEQUENCE`):
/// they say something about the machine, the service or the session rather than
/// about one fan - `source_lost` that the emergency rule has had no source for
/// its grace time, which the next fan's calibration would end with as well.
const ENDS_SEQUENCE: [&str; 11] = [
    "cancelled",
    "disconnected",
    "lease_expired",
    "stopping",
    "lost",
    "emergency",
    "source_lost",
    "busy",
    "unauthorized",
    "unreachable",
    "timeout",
];

/// The codes under which the service takes no fan over and measures none
/// (`UNARMED`; `unarmed` in `crates/hwcockpitd/src/control.rs`), in the
/// service's order: the data directory first (ADR-0221).
const UNARMED: [&str; 3] = ["data_directory_unsafe", "unguarded", "emergency_unarmed"];

/// The part of the model the setup reads (`live`, `stored`).
#[derive(Debug, Clone, Copy)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one fact of the model the setup reads"
)]
pub(crate) struct Machine<'a> {
    pub(crate) controls: &'a [ControlInfo],
    /// The layout's sensors.
    pub(crate) sensors: &'a [SensorInfo],
    /// Whether the layout has come.
    pub(crate) layout: bool,
    pub(crate) config: Option<&'a Config>,
    pub(crate) info: Option<&'a SystemInfo>,
    pub(crate) status: Option<&'a SystemStatus>,
    pub(crate) connected: bool,
    /// Whether the session holds the right "Bedienen".
    pub(crate) operate: bool,
    /// Whether it holds the right "Verwalten" too, which taking a floor away
    /// takes (ADR-0225): without it, such a change goes to the command line run
    /// elevated (ADR-0263).
    pub(crate) manage: bool,
    /// Whether a proof run holds the bench (`proofs.busy`).
    pub(crate) proving: bool,
}

/// The role "Pumpe" being taken off a port by the command line run elevated
/// (`TakingOff`, ADR-0263): by the number of the errand, with the role the
/// person chose in its place, kept as an answer once it is off.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TakingOff {
    number: u64,
    control: String,
    role: Option<FanRole>,
}

impl<'a> Machine<'a> {
    /// What the model holds of it.
    pub(crate) fn of(model: &'a Model) -> Self {
        let layout = model.layout.as_ref();
        Self {
            controls: layout.map_or(&[], |layout| &layout.controls),
            sensors: layout.map_or(&[], |layout| &layout.sensors),
            layout: layout.is_some(),
            config: model
                .profiles
                .as_ref()
                .and_then(|profiles| profiles.stored.as_ref())
                .map(|stored| &stored.0.config),
            info: model.info.as_ref(),
            status: model.status.as_ref(),
            connected: model.connected,
            operate: model.connected
                && model
                    .connection
                    .as_ref()
                    .is_some_and(|connection| connection.rights.contains(&Right::Operate)),
            manage: model.connected
                && model
                    .connection
                    .as_ref()
                    .is_some_and(|connection| connection.rights.contains(&Right::Manage)),
            proving: model
                .proof
                .as_ref()
                .is_some_and(|run| run.state == hwcockpit_ipc::ProofState::Running),
        }
    }

    /// Every sensor of speed: what a fan can be measured by (`speeds`).
    pub(crate) fn speeds(&self) -> Vec<&'a SensorInfo> {
        self.sensors
            .iter()
            .filter(|sensor| sensor.kind == "speed")
            .collect()
    }

    /// Every sensor of temperature: what a preset can follow
    /// (`temperatures`).
    pub(crate) fn temperatures(&self) -> Vec<&'a SensorInfo> {
        self.sensors
            .iter()
            .filter(|sensor| sensor.kind == "temperature")
            .collect()
    }

    fn entry(&self, control: &str) -> Option<&'a hwcockpit_config::ControlConfig> {
        self.config.and_then(|config| config.controls.get(control))
    }

    /// The tachometer stored for a control (`stored.paired`).
    fn paired(&self, control: &str) -> Option<&'a str> {
        self.entry(control)
            .and_then(|entry| entry.paired_sensor.as_deref())
    }

    /// The role stored for a control (`stored.roles`).
    pub(crate) fn stored_role(&self, control: &str) -> Option<FanRole> {
        self.entry(control).and_then(|entry| entry.role)
    }

    /// Whether giving a control `role` takes away the floor its stored role
    /// holds - the role "Pumpe" taken off (ADR-0225) -, judged as the service
    /// judges it (`hwcockpit_config::FloorTaken`), and the session lacks the
    /// right to manage it: such a change is the command line's `floor <control>
    /// pump off`, run elevated (ADR-0263).
    pub(crate) fn pump_off_elevated(&self, control: &str, role: Option<FanRole>) -> bool {
        let before = self.entry(control);
        let after = hwcockpit_config::ControlConfig {
            role,
            ..before.cloned().unwrap_or_default()
        };
        !self.manage && hwcockpit_config::FloorTaken::PumpRole.by(before, Some(&after))
    }

    /// Whether giving a control `role` takes the role "CPU" off one whose
    /// standstill nobody decided (`crate::presets::cpu_taken_off`, ADR-0271):
    /// the setup stores "may not stand still" beside the new role, an answer
    /// like any other for every session, and the step says under the roles that
    /// the fan keeps turning.
    pub(crate) fn keeps_turning(&self, control: &str, role: Option<FanRole>) -> bool {
        crate::presets::cpu_taken_off(self.entry(control), role)
    }

    /// The name stored for a control, blank as none (`stored.named`).
    fn named(&self, control: &str) -> Option<&'a str> {
        self.entry(control)
            .and_then(|entry| entry.name.as_deref())
            .map(str::trim)
            .filter(|name| !name.is_empty())
    }

    /// What a control is called: the name given, else the hardware's
    /// (`display_name`).
    pub(crate) fn display_name(&self, control: &ControlInfo) -> String {
        self.named(&control.id).unwrap_or(&control.name).to_owned()
    }

    /// Whether nothing is regulated: a
    /// configuration read, and nothing in force that decides anything.
    fn nothing_regulated(&self) -> bool {
        self.config.is_some_and(crate::presets::regulates_nothing)
    }

    /// Whether this session could set anything up here at all.
    fn may_drive(&self) -> bool {
        self.operate && self.controls.iter().any(|control| control.writable)
    }

    /// A temperature by its name; the identifier for one no longer reported.
    fn temperature_name(&self, id: &str) -> String {
        self.temperatures()
            .into_iter()
            .find(|sensor| sensor.id == id)
            .map_or_else(|| id.to_owned(), |sensor| sensor.name.clone())
    }
}

/// What the setup reaches the bench and the service through: the two runs
/// that drive a fan and the desk the requests go out on.
pub(crate) struct Desk<'a> {
    pub(crate) calibrations: &'a mut Calibrations,
    pub(crate) identifications: &'a mut Identifications,
    pub(crate) requests: &'a mut Requests,
}

impl Desk<'_> {
    /// Whether anything holds the bench.
    fn busy(&self, machine: &Machine<'_>) -> bool {
        bench_busy(self.calibrations, self.identifications, machine)
    }
}

/// Whether anything holds the bench: a calibration, an identification or a
/// proof run.
pub(crate) fn bench_busy(
    calibrations: &Calibrations,
    identifications: &Identifications,
    machine: &Machine<'_>,
) -> bool {
    calibrations.busy() || identifications.busy() || machine.proving
}

/// A store on its way: read, then stored, once more on a
/// conflict; with what the summary reports once it went through.
#[derive(Debug, Clone)]
struct Storing {
    number: u64,
    change: Change,
    again: bool,
}

/// What a store writes.
#[derive(Debug, Clone)]
enum Change {
    /// The preset, and what the summary reports once it is stored (`save`).
    Setup(Box<Saved>),
    /// Names and roles alone, before the setup closes.
    Answers {
        names: BTreeMap<String, String>,
        roles: BTreeMap<String, Option<FanRole>>,
    },
}

/// The window's setup (`Setup`).
#[derive(Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one state of the setup, kept apart"
)]
pub(crate) struct Setup {
    /// Whether the setup is shown in place of the pages.
    pub(crate) open: bool,
    /// The step on screen, from one.
    pub(crate) step: u8,
    /// Whether the setup was turned down in this window's lifetime.
    pub(crate) dismissed: bool,
    /// Controls the user chose to leave with their hardware.
    pub(crate) skipped: BTreeSet<String>,
    /// Measurements this setup started that ended without a result.
    pub(crate) failed: BTreeMap<String, PortFailure>,
    /// How the identifications this setup started ended, by control.
    pub(crate) identified: BTreeMap<String, Identification>,
    /// Names given to controls while they were loud.
    pub(crate) names: BTreeMap<String, String>,
    /// The fans of the sequence under way, in order.
    pub(crate) sequence: Vec<String>,
    /// Those still to come.
    pub(crate) queue: Vec<String>,
    /// Whether the setup is walking through fans one after the other.
    pub(crate) sequencing: bool,
    pub(crate) preset: Preset,
    pub(crate) saving: bool,
    pub(crate) save_failure: Option<Failure>,
    /// What the last successful save wrote.
    pub(crate) saved: Option<Saved>,
    tachometer_choice: BTreeMap<String, String>,
    sensor_choice: Option<String>,
    case_sensor_choice: Option<String>,
    /// Roles chosen by hand: `None` for "keine Rolle", which is an answer.
    role_choice: BTreeMap<String, Option<FanRole>>,
    pump_curve_choice: Option<bool>,
    /// The control whose fan was the last to come to rest while the setup
    /// was open.
    settled: Option<String>,
    /// The control whose run this setup started and has not seen end.
    current: Option<String>,
    /// The same, for an identification.
    identifying: Option<String>,
    /// The control stopped because it turned out to be a pump.
    stopped_as_pump: Option<String>,
    storing: Option<Storing>,
    stored: u64,
    /// The role "Pumpe" being taken off by the command line run elevated,
    /// while Windows asks or the answer has not come (ADR-0263).
    taking_off: Option<TakingOff>,
    /// Why the last such change did not happen, by the port, until the next
    /// choice of a role there.
    pub(crate) pump_off_refused: Option<(String, FailureCode)>,
}

impl Setup {
    /// The step on screen, from one; a setup never opened stands at the
    /// first.
    pub(crate) fn step(&self) -> u8 {
        self.step.max(1)
    }

    /// Whether the overview should offer the setup (`offered`).
    pub(crate) fn offered(&self, machine: &Machine<'_>) -> bool {
        !self.open && !self.dismissed && machine.nothing_regulated() && machine.may_drive()
    }

    /// Why the offer is withheld where it would otherwise stand (`withheld`);
    /// only once the layout has come.
    pub(crate) fn withheld(&self, machine: &Machine<'_>) -> Option<Withheld> {
        if self.open
            || self.dismissed
            || !machine.nothing_regulated()
            || !machine.connected
            || !machine.layout
        {
            return None;
        }
        if !machine.controls.iter().any(|control| control.writable) {
            return Some(Withheld::Writable);
        }
        if !machine.operate {
            return Some(Withheld::Operate);
        }
        None
    }

    /// Why the service takes no fan over on this machine, as the codes it
    /// says it in (`unarmed`): the warnings of `system.info` and the
    /// status's `holding`, each once.
    pub(crate) fn unarmed(machine: &Machine<'_>) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        let codes = machine
            .info
            .map(|info| info.warnings.iter().map(String::as_str).collect::<Vec<_>>())
            .unwrap_or_default();
        let holding = machine.status.and_then(|status| status.holding.as_deref());
        for code in codes.into_iter().chain(holding) {
            if UNARMED.contains(&code) && !found.iter().any(|known| known == code) {
                found.push(code.to_owned());
            }
        }
        found
    }

    /// The role a port has in this setup: chosen here, else
    /// stored, else what the name in force speaks of.
    pub(crate) fn role_of(&self, control: &str, machine: &Machine<'_>) -> Option<FanRole> {
        if let Some(chosen) = self.role_choice.get(control) {
            return *chosen;
        }
        if let Some(stored) = machine.stored_role(control) {
            return Some(stored);
        }
        let given = self
            .names
            .get(control)
            .map(|name| name.trim())
            .filter(|name| !name.is_empty());
        role_from_name(given.or_else(|| machine.named(control)))
    }

    /// Where a port stands, in the order the checks matter.
    fn state_of(
        &self,
        control: &ControlInfo,
        role: Option<FanRole>,
        calibrations: &Calibrations,
        machine: &Machine<'_>,
    ) -> PortState {
        if control.id.starts_with("gpu/") {
            return PortState::Card;
        }
        if !control.writable {
            return PortState::ReadOnly;
        }
        if calibrations.busy()
            && calibrations
                .run
                .as_ref()
                .is_some_and(|run| run.control == control.id)
        {
            return PortState::Measuring;
        }
        if self.skipped.contains(&control.id) {
            return PortState::Skipped;
        }
        if role == Some(FanRole::Pump) {
            return PortState::Pump;
        }
        if self.failed.contains_key(&control.id) {
            return PortState::Failed;
        }
        if calibrations.stored(&control.id, machine.config).is_some() {
            return PortState::Measured;
        }
        PortState::Waiting
    }

    /// Every control, with where it stands and what it will be measured by
    /// (`ports`).
    pub(crate) fn ports<'a>(
        &self,
        machine: &Machine<'a>,
        calibrations: &Calibrations,
        identifications: &Identifications,
    ) -> Vec<Port<'a>> {
        let speeds = machine.speeds();
        let present = |id: Option<&str>| {
            id.filter(|id| speeds.iter().any(|sensor| sensor.id == *id))
                .map(str::to_owned)
        };
        machine
            .controls
            .iter()
            .map(|control| {
                let paired = present(machine.paired(&control.id));
                let suggested = present(control.tachometer.as_deref());
                // Never a guess beyond these two.
                let proposed = paired
                    .clone()
                    .or_else(|| suggested.clone())
                    .unwrap_or_default();
                let tachometer =
                    present(self.tachometer_choice.get(&control.id).map(String::as_str))
                        .unwrap_or_else(|| proposed.clone());
                let role = self.role_of(&control.id, machine);
                Port {
                    control,
                    state: self.state_of(control, role, calibrations, machine),
                    tachometer,
                    paired,
                    suggested,
                    proposed,
                    failure: self.failed.get(&control.id).cloned(),
                    identifying: identifications.busy()
                        && identifications
                            .run
                            .as_ref()
                            .is_some_and(|run| run.control == control.id),
                    identified: self.identified.get(&control.id).cloned(),
                    found: present(
                        identify::clearest(identifications.answered.get(&control.id))
                            .map(|follower| follower.sensor.as_str()),
                    ),
                    role,
                }
            })
            .collect()
    }

    /// The port "Welcher Lüfter dreht gerade?" is about (`asking`): the one
    /// measured, else the one identified, else the last that came to rest.
    pub(crate) fn asking<'p, 'a>(&self, ports: &'p [Port<'a>]) -> Option<&'p Port<'a>> {
        ports
            .iter()
            .find(|port| port.state == PortState::Measuring)
            .or_else(|| ports.iter().find(|port| port.identifying))
            .or_else(|| {
                ports.iter().find(|port| {
                    Some(&port.control.id) == self.settled.as_ref()
                        && !matches!(
                            port.state,
                            PortState::Skipped | PortState::ReadOnly | PortState::Card
                        )
                })
            })
    }

    /// What "Lüfter messen" would measure: open ports with a tachometer
    /// (`pending`).
    pub(crate) fn pending<'p, 'a>(ports: &'p [Port<'a>]) -> Vec<&'p Port<'a>> {
        ports
            .iter()
            .filter(|port| {
                matches!(port.state, PortState::Waiting | PortState::Failed)
                    && !port.tachometer.is_empty()
            })
            .collect()
    }

    /// Whether the measuring step is answered for every port, and nothing on
    /// the bench.
    pub(crate) fn can_continue_from_step_2(ports: &[Port<'_>], busy: bool) -> bool {
        !busy
            && ports.iter().all(|port| {
                matches!(
                    port.state,
                    PortState::Measured
                        | PortState::Pump
                        | PortState::Skipped
                        | PortState::ReadOnly
                        | PortState::Card
                )
            })
    }

    /// The controls the preset will drive: the measured ones and the pumps
    /// (`regulated`).
    pub(crate) fn regulated(ports: &[Port<'_>]) -> Vec<String> {
        ports
            .iter()
            .filter(|port| matches!(port.state, PortState::Measured | PortState::Pump))
            .map(|port| port.control.id.clone())
            .collect()
    }

    /// Whether the presets drive a pump, so step 3 asks about its curve
    /// (`has_pumps`).
    pub(crate) fn has_pumps(ports: &[Port<'_>]) -> bool {
        ports.iter().any(|port| port.state == PortState::Pump)
    }

    /// Whether the pumps follow a curve (`pump_curve`, ADR-0019): the choice
    /// made in step 3, else whether a stored preset already gives a pump
    /// here a curve that is not "Fest".
    pub(crate) fn pump_curve(&self, ports: &[Port<'_>], machine: &Machine<'_>) -> bool {
        if let Some(chosen) = self.pump_curve_choice {
            return chosen;
        }
        let Some(config) = machine.config else {
            return false;
        };
        let pumps: Vec<&str> = ports
            .iter()
            .filter(|port| port.state == PortState::Pump)
            .map(|port| port.control.id.as_str())
            .collect();
        let released = |mode: Option<&Mode>| match mode {
            Some(Mode::Curve { curve }) => config.curves.iter().any(|candidate| {
                candidate.id() == curve
                    && !matches!(candidate, hwcockpit_config::CurveDef::Flat { .. })
            }),
            _ => false,
        };
        config.profiles.iter().any(|profile| {
            Preset::ALL.iter().any(|preset| preset.id() == profile.id)
                && pumps
                    .iter()
                    .any(|pump| released(profile.assignments.get(*pump)))
        })
    }

    /// The roles the presets will write curves for.
    pub(crate) fn roles_in_use(&self, ports: &[Port<'_>], machine: &Machine<'_>) -> Vec<FanRole> {
        let regulated = Self::regulated(ports);
        roles_written(
            &regulated,
            &|control| self.role_of(control, machine).unwrap_or(FALLBACK_ROLE),
            self.pump_curve(ports, machine),
        )
    }

    /// Which fan of how many, while a sequence runs (`progress`).
    pub(crate) fn progress(&self) -> Option<(usize, usize)> {
        self.sequencing
            .then(|| (self.sequence.len() - self.queue.len(), self.sequence.len()))
    }

    /// The temperature every preset curve will follow (`sensor`): chosen by
    /// hand while the machine reports it, else the suggestion.
    pub(crate) fn sensor(&self, machine: &Machine<'_>) -> String {
        let temperatures = machine.temperatures();
        if let Some(chosen) = &self.sensor_choice
            && temperatures.iter().any(|sensor| &sensor.id == chosen)
        {
            return chosen.clone();
        }
        let owned: Vec<SensorInfo> = temperatures.into_iter().cloned().collect();
        crate::curves::leading_sensor(&owned).unwrap_or_default()
    }

    /// The temperature the case curves will follow.
    pub(crate) fn case_sensor(&self, machine: &Machine<'_>) -> String {
        let temperatures = machine.temperatures();
        if let Some(chosen) = &self.case_sensor_choice
            && temperatures.iter().any(|sensor| &sensor.id == chosen)
        {
            return chosen.clone();
        }
        let owned: Vec<SensorInfo> = temperatures.into_iter().cloned().collect();
        let leading = self.sensor(machine);
        case_sensor(&owned, (!leading.is_empty()).then_some(leading.as_str())).unwrap_or_default()
    }

    /// Opens the setup at its first step, asked for by the user (`reopen`).
    pub(crate) fn reopen(&mut self) {
        self.save_failure = None;
        self.settled = None;
        self.step = 1;
        self.open = true;
    }

    /// Turns the offer down until the next window, with nothing set up
    /// (`later`): a sequence stops, and a fan the setup measures is handed
    /// back.
    pub(crate) fn later(&mut self, desk: &mut Desk<'_>) {
        self.abandon(desk);
        self.open = false;
        self.dismissed = true;
    }

    /// Closes the setup after it has done its work (`finish`).
    pub(crate) fn finish(&mut self, desk: &mut Desk<'_>) {
        self.later(desk);
    }

    /// One step on (`forward`); not past the hardware while the service
    /// would refuse every fan.
    pub(crate) fn forward(&mut self, machine: &Machine<'_>) {
        if self.step() == 1 && !Self::unarmed(machine).is_empty() {
            return;
        }
        if self.step() < STEPS {
            self.step = self.step() + 1;
        }
    }

    /// One step back (`back`).
    pub(crate) fn back(&mut self) {
        if self.step() > 1 {
            self.step = self.step() - 1;
        }
    }

    pub(crate) fn choose_tachometer(&mut self, control: &str, sensor: &str) {
        self.tachometer_choice
            .insert(control.to_owned(), sensor.to_owned());
    }

    pub(crate) fn choose_sensor(&mut self, sensor: &str) {
        self.sensor_choice = Some(sensor.to_owned());
    }

    pub(crate) fn choose_case_sensor(&mut self, sensor: &str) {
        self.case_sensor_choice = Some(sensor.to_owned());
    }

    /// Gives a port its role by hand; `None` for none. Where that takes the
    /// role "Pumpe" off a port and the session may not, the command line
    /// run elevated takes it off first, and the role chosen is kept only
    /// once it has ([`Setup::take_pump_off`], ADR-0263).
    pub(crate) fn choose_role(
        &mut self,
        control: &str,
        role: Option<FanRole>,
        machine: &Machine<'_>,
        desk: &mut Desk<'_>,
    ) {
        if self
            .pump_off_refused
            .as_ref()
            .is_some_and(|(refused, _)| refused == control)
        {
            self.pump_off_refused = None;
        }
        if machine.pump_off_elevated(control, role) {
            self.take_pump_off(control, role, desk.requests);
            return;
        }
        self.role_choice.insert(control.to_owned(), role);
        self.held_as_pump(control, machine, desk);
    }

    /// Takes the role "Pumpe" off a port through the command line run
    /// elevated - `floor <control> pump off`, one prompt (ADR-0263) - rather
    /// than keep it in the setup's answers, which a session without the right
    /// to manage could not store. One at a time: a second choice while Windows
    /// asks would put a second prompt behind the first.
    pub(crate) fn take_pump_off(
        &mut self,
        control: &str,
        role: Option<FanRole>,
        requests: &mut Requests,
    ) {
        if self.taking_off.is_some() {
            return;
        }
        self.stored += 1;
        self.taking_off = Some(TakingOff {
            number: self.stored,
            control: control.to_owned(),
            role,
        });
        requests.run(
            crate::requests::Errand::Floor {
                control: control.to_owned(),
                change: hwcockpit_config::FloorChange::PumpOff,
            },
            Reply::PumpTakenOff(self.stored),
        );
    }

    /// Whether the role "Pumpe" is being taken off this port right now.
    pub(crate) fn taking_off(&self, control: &str) -> bool {
        self.taking_off
            .as_ref()
            .is_some_and(|taking| taking.control == control)
    }

    /// Names a port, as typed in "Welcher Lüfter dreht gerade?" (`name`):
    /// the name can make the fan a pump.
    pub(crate) fn name(
        &mut self,
        control: &str,
        name: &str,
        machine: &Machine<'_>,
        desk: &mut Desk<'_>,
    ) {
        self.names.insert(control.to_owned(), name.to_owned());
        self.held_as_pump(control, machine, desk);
    }

    /// Releases the pumps to follow a curve, or holds them fixed
    /// (`choose_pump_curve`).
    pub(crate) fn choose_pump_curve(&mut self, on: bool) {
        self.pump_curve_choice = Some(on);
    }

    /// Leaves one port with its hardware (`skip`), and out of the sequence
    /// and its count if it was still waiting.
    pub(crate) fn skip(&mut self, control: &str) {
        self.skipped.insert(control.to_owned());
        if self.settled.as_deref() == Some(control) {
            self.settled = None;
        }
        if self.queue.iter().any(|id| id == control) {
            self.queue.retain(|id| id != control);
            self.sequence.retain(|id| id != control);
        }
    }

    /// Takes a skipped port back in (`include`).
    pub(crate) fn include(&mut self, control: &str) {
        self.skipped.remove(control);
    }

    /// Measures every open port with a tachometer, one after the other
    /// (`measure_all`).
    pub(crate) fn measure_all(&mut self, machine: &Machine<'_>, desk: &mut Desk<'_>) {
        let ports = self.ports(machine, desk.calibrations, desk.identifications);
        let pending: Vec<String> = Self::pending(&ports)
            .iter()
            .map(|port| port.control.id.clone())
            .collect();
        self.walk(pending, machine, desk);
    }

    /// Measures one port again, measured or failed alike.
    pub(crate) fn measure_one(
        &mut self,
        control: &str,
        machine: &Machine<'_>,
        desk: &mut Desk<'_>,
    ) {
        if desk.busy(machine) {
            return;
        }
        let ports = self.ports(machine, desk.calibrations, desk.identifications);
        let Some(port) = ports.iter().find(|port| port.control.id == control) else {
            return;
        };
        if port.tachometer.is_empty()
            || matches!(
                port.state,
                PortState::Skipped | PortState::ReadOnly | PortState::Card | PortState::Pump
            )
        {
            return;
        }
        let tachometer = port.tachometer.clone();
        self.sequence = vec![control.to_owned()];
        self.queue.clear();
        self.sequencing = true;
        self.current = Some(control.to_owned());
        desk.calibrations.begin(control, &tachometer, desk.requests);
    }

    /// Finds out which speed sensor one port drives (`identify`, ADR-0016).
    pub(crate) fn identify(&mut self, control: &str, machine: &Machine<'_>, desk: &mut Desk<'_>) {
        if desk.busy(machine) {
            return;
        }
        let ports = self.ports(machine, desk.calibrations, desk.identifications);
        let Some(port) = ports.iter().find(|port| port.control.id == control) else {
            return;
        };
        if !port.control.writable
            || matches!(
                port.state,
                PortState::Skipped | PortState::ReadOnly | PortState::Card
            )
        {
            return;
        }
        self.identifying = Some(control.to_owned());
        desk.identifications.begin(control, false, desk.requests);
    }

    /// Turns the fan the question is about up once more.
    pub(crate) fn spin_again(&mut self, machine: &Machine<'_>, desk: &mut Desk<'_>) {
        let ports = self.ports(machine, desk.calibrations, desk.identifications);
        let asking = self.asking(&ports).map(|port| port.control.id.clone());
        if let Some(control) = asking {
            self.identify(&control, machine, desk);
        }
    }

    /// Stops whatever is measured or identified, and the sequence with it
    /// (`stop`).
    pub(crate) fn stop(&mut self, desk: &mut Desk<'_>) {
        self.end_sequence();
        desk.calibrations.cancel(desk.requests);
        desk.identifications.cancel(desk.requests);
    }

    /// Writes the preset and moves on to the summary (`save`).
    pub(crate) fn save(&mut self, machine: &Machine<'_>, desk: &mut Desk<'_>) {
        let sensor = self.sensor(machine);
        if sensor.is_empty() {
            return;
        }
        let ports = self.ports(machine, desk.calibrations, desk.identifications);
        let choice = SetupChoice {
            preset: self.preset,
            sensor,
            case_sensor: self.case_sensor(machine),
            controls: Self::regulated(&ports),
            pump_curve: self.pump_curve(&ports, machine),
            names: self.given_names(),
            roles: Self::given_roles(&ports),
        };
        // Taken together with the choice, from the same ports.
        let saved = Saved {
            sensor_name: machine.temperature_name(&choice.sensor),
            case_sensor_name: machine.temperature_name(&choice.case_sensor),
            roles: self.roles_in_use(&ports, machine),
            pumps: ports
                .iter()
                .filter(|port| port.state == PortState::Pump)
                .count(),
            choice,
        };
        self.store(Change::Setup(Box::new(saved)), desk.requests);
    }

    /// Closes the setup without a preset: names and roles given are kept, and
    /// nothing is written when there is nothing new.
    pub(crate) fn without_preset(&mut self, machine: &Machine<'_>, desk: &mut Desk<'_>) {
        let ports = self.ports(machine, desk.calibrations, desk.identifications);
        let names = self.given_names();
        let roles = Self::given_roles(&ports);
        let roles_changed = roles
            .iter()
            .any(|(control, role)| *role != machine.stored_role(control));
        if !names.is_empty() || roles_changed {
            self.store(Change::Answers { names, roles }, desk.requests);
        } else {
            self.finish(desk);
        }
    }

    /// Whether this answer is one of the setup's.
    pub(crate) fn asks(reply: Reply) -> bool {
        matches!(
            reply,
            Reply::SetupRead(_) | Reply::SetupStored(_) | Reply::PumpTakenOff(_)
        )
    }

    /// The service's answer to one of the setup's stores.
    pub(crate) fn answered(
        &mut self,
        reply: Reply,
        answer: &Answer,
        desk: &mut Desk<'_>,
        words: &dyn Words,
    ) {
        match reply {
            Reply::SetupRead(number) => self.read(number, answer, desk.requests, words),
            Reply::SetupStored(number) => self.stored_answer(number, answer, desk),
            // Off: the role chosen in its place is kept as an answer, the
            // stored role following once the configuration is read again
            // (`config.changed`). Refused: the port stays a pump, and says
            // why under the roles.
            Reply::PumpTakenOff(number) => {
                let Some(taking) = self.taking_off.take_if(|taking| taking.number == number) else {
                    return;
                };
                match answer {
                    Ok(_) => {
                        self.role_choice.insert(taking.control, taking.role);
                    }
                    Err(failure) => {
                        self.pump_off_refused = Some((taking.control, failure.code));
                    }
                }
            }
            _ => {}
        }
    }

    /// Stores one change: the configuration read first.
    fn store(&mut self, change: Change, requests: &mut Requests) {
        if self.saving {
            return;
        }
        self.saving = true;
        self.save_failure = None;
        self.stored += 1;
        self.storing = Some(Storing {
            number: self.stored,
            change,
            again: false,
        });
        requests.ask::<methods::ConfigGet>(&Nothing {}, Reply::SetupRead(self.stored));
    }

    fn read(&mut self, number: u64, answer: &Answer, requests: &mut Requests, words: &dyn Words) {
        let Some(storing) = self
            .storing
            .clone()
            .filter(|storing| storing.number == number)
        else {
            return;
        };
        let current = match answer {
            Ok(value) => serde_json::from_value::<ConfigResult>(value.clone())
                .map_err(|error| Failure::logged(FailureCode::ProtocolError, &error)),
            Err(failure) => Err(failure.clone()),
        };
        let current = match current {
            Ok(current) => current,
            Err(failure) => return self.failed_store(failure),
        };
        let next = match &storing.change {
            Change::Setup(saved) => with_setup(&current.config, &saved.choice, words),
            Change::Answers { names, roles } => with_answers(&current.config, names, roles),
        };
        requests.ask::<methods::ConfigPutStored>(
            &hwcockpit_ipc::ConfigPut {
                base_revision: current.revision,
                config: next,
                accept_warnings: false,
            },
            Reply::SetupStored(number),
        );
    }

    fn stored_answer(&mut self, number: u64, answer: &Answer, desk: &mut Desk<'_>) {
        let Some(storing) = self
            .storing
            .clone()
            .filter(|storing| storing.number == number)
        else {
            return;
        };
        match answer {
            Err(failure) if failure.code == FailureCode::Conflict && !storing.again => {
                self.storing = Some(Storing {
                    again: true,
                    ..storing
                });
                desk.requests
                    .ask::<methods::ConfigGet>(&Nothing {}, Reply::SetupRead(number));
            }
            Err(failure) => self.failed_store(failure.clone()),
            Ok(_) => {
                self.storing = None;
                self.saving = false;
                match storing.change {
                    Change::Setup(saved) => {
                        self.saved = Some(*saved);
                        self.step = 4;
                    }
                    Change::Answers { .. } => self.finish(desk),
                }
            }
        }
    }

    fn failed_store(&mut self, failure: Failure) {
        self.storing = None;
        self.saving = false;
        self.save_failure = Some(failure);
    }

    /// Starts a sequence over these controls, in this order.
    fn walk(&mut self, controls: Vec<String>, machine: &Machine<'_>, desk: &mut Desk<'_>) {
        if desk.busy(machine) || controls.is_empty() {
            return;
        }
        self.sequence.clone_from(&controls);
        self.queue = controls;
        self.sequencing = true;
        self.next(machine, desk);
    }

    /// Starts the next port of the sequence that can still be measured,
    /// passing over one skipped, without a tachometer or a pump.
    fn next(&mut self, machine: &Machine<'_>, desk: &mut Desk<'_>) {
        while self.sequencing && !self.queue.is_empty() {
            let control = self.queue.remove(0);
            let ports = self.ports(machine, desk.calibrations, desk.identifications);
            let Some(port) = ports.iter().find(|port| port.control.id == control) else {
                continue;
            };
            if matches!(port.state, PortState::Waiting | PortState::Failed)
                && !port.tachometer.is_empty()
            {
                if desk.busy(machine) {
                    // Somebody else's run got in between.
                    break;
                }
                let tachometer = port.tachometer.clone();
                self.current = Some(control.clone());
                desk.calibrations
                    .begin(&control, &tachometer, desk.requests);
                return;
            }
        }
        self.end_sequence();
    }

    fn end_sequence(&mut self) {
        self.sequencing = false;
        self.queue.clear();
        self.sequence.clear();
    }

    /// Ends the sequence and hands back a fan the setup is measuring or
    /// identifying.
    fn abandon(&mut self, desk: &mut Desk<'_>) {
        self.end_sequence();
        if desk.calibrations.busy()
            && desk
                .calibrations
                .run
                .as_ref()
                .is_some_and(|run| run.mine && Some(&run.control) == self.current.as_ref())
        {
            desk.calibrations.cancel(desk.requests);
        }
        if desk.identifications.busy()
            && desk
                .identifications
                .run
                .as_ref()
                .is_some_and(|run| run.mine && Some(&run.control) == self.identifying.as_ref())
        {
            desk.identifications.cancel(desk.requests);
        }
    }

    /// Stops the measurement of a port that has just turned out to be a
    /// pump, and takes it out of the sequence (ADR-0019).
    fn held_as_pump(&mut self, control: &str, machine: &Machine<'_>, desk: &mut Desk<'_>) {
        if self.role_of(control, machine) != Some(FanRole::Pump) {
            return;
        }
        if self.queue.iter().any(|id| id == control) {
            self.queue.retain(|id| id != control);
            self.sequence.retain(|id| id != control);
        }
        if desk.calibrations.busy()
            && desk
                .calibrations
                .run
                .as_ref()
                .is_some_and(|run| run.control == control)
        {
            self.stopped_as_pump = Some(control.to_owned());
            desk.calibrations.cancel(desk.requests);
        }
    }

    /// A calibration came to an end.
    fn ended(&mut self, run: &Run, machine: &Machine<'_>, desk: &mut Desk<'_>) {
        self.came_to_rest(&run.control, run.state == RunState::Refused);
        if run.state == RunState::Done {
            self.failed.remove(&run.control);
            self.identified.remove(&run.control);
        }
        let stopped_as_pump = self.stopped_as_pump.as_deref() == Some(run.control.as_str());
        if stopped_as_pump {
            self.stopped_as_pump = None;
        }
        if self.current.as_deref() != Some(run.control.as_str()) {
            return;
        }
        self.current = None;
        if run.state == RunState::Done || stopped_as_pump {
            self.next(machine, desk);
            return;
        }
        let failure = if run.state == RunState::Refused {
            PortFailure {
                problem: None,
                refusal: run.refusal.clone(),
            }
        } else {
            PortFailure {
                problem: if run.state == RunState::Lost {
                    Some("disconnected".to_owned())
                } else {
                    run.problem.clone()
                },
                refusal: None,
            }
        };
        let code = failure
            .refusal
            .as_ref()
            .map(|refusal| refusal.code.to_string())
            .or_else(|| failure.problem.clone());
        self.failed.insert(run.control.clone(), failure);
        match code {
            Some(code) if !ENDS_SEQUENCE.contains(&code.as_str()) => self.next(machine, desk),
            _ => self.end_sequence(),
        }
    }

    /// An identification came to an end: only the setup's own is taken up,
    /// its clearest sensor chosen here and stored nowhere.
    fn identified(&mut self, run: &Identification) {
        self.came_to_rest(&run.control, run.state == identify::State::Refused);
        if self.identifying.as_deref() != Some(run.control.as_str()) {
            return;
        }
        self.identifying = None;
        self.identified.insert(run.control.clone(), run.clone());
        if let Some(found) = identify::clearest(Some(run)) {
            let sensor = found.sensor.clone();
            self.choose_tachometer(&run.control, &sensor);
        }
    }

    /// Remembers the fan that has just stopped turning: only while the setup
    /// is open, and not after a refusal.
    fn came_to_rest(&mut self, control: &str, refused: bool) {
        if self.open && !refused {
            self.settled = Some(control.to_owned());
        }
    }

    /// The names given, trimmed, without the blank ones.
    fn given_names(&self) -> BTreeMap<String, String> {
        self.names
            .iter()
            .filter_map(|(control, name)| {
                let trimmed = name.trim();
                (!trimmed.is_empty()).then(|| (control.clone(), trimmed.to_owned()))
            })
            .collect()
    }

    /// The roles to write: one for every port this build may drive.
    fn given_roles(ports: &[Port<'_>]) -> BTreeMap<String, Option<FanRole>> {
        ports
            .iter()
            .filter(|port| !matches!(port.state, PortState::ReadOnly | PortState::Card))
            .map(|port| (port.control.id.clone(), port.role))
            .collect()
    }
}

#[cfg(test)]
#[cfg(feature = "mock")]
impl Setup {
    /// Puts the setup where a picture finds it after the presses a person
    /// makes (`pictures.rs`): the step, the sequence under way, the run
    /// it started, the failures it heard and the fan that came to rest.
    pub(crate) fn stand(
        &mut self,
        step: u8,
        sequence: &[&str],
        queue: &[&str],
        current: Option<&str>,
        settled: Option<&str>,
    ) {
        self.open = true;
        self.step = step;
        self.sequence = sequence.iter().map(|id| (*id).to_owned()).collect();
        self.queue = queue.iter().map(|id| (*id).to_owned()).collect();
        self.sequencing = !sequence.is_empty();
        self.current = current.map(str::to_owned);
        self.settled = settled.map(str::to_owned);
    }
}

/// What the setup hears every frame (`start`, which subscribed to the ends
/// of the runs): the service's words of the two runs that drive a fan taken
/// in, every end handed to the setup, and every answer about a pump that
/// was stored measured on.
pub(crate) fn follow(state: &mut crate::shell::State, model: &Model) {
    state.calibrations.follow(
        model.calibration.as_ref(),
        model.connected,
        model.config_changes,
    );
    state.identifications.follow(
        model.identify.as_ref(),
        model.calibration.as_ref(),
        model.connected,
    );
    let machine = Machine::of(model);
    let calibrated = state.calibrations.take_ended();
    let identified = state.identifications.take_ended();
    let ruled_out = state.calibrations.take_ruled_out();
    let mut desk = Desk {
        calibrations: &mut state.calibrations,
        identifications: &mut state.identifications,
        requests: &mut state.requests,
    };
    for run in &calibrated {
        state.setup.ended(run, &machine, &mut desk);
    }
    for run in &identified {
        state.setup.identified(run);
    }
    for control in &ruled_out {
        state.setup.measure_one(control, &machine, &mut desk);
    }
}

#[cfg(test)]
mod tests;
