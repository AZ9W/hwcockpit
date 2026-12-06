// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The made-up service: what it answers and the frames it sends, at a
//! moment the caller names.
//!
//! The answers of the service's methods and the frame of its clock, in the
//! scenario `normal` and the others the switches choose. Nothing here reads
//! a clock: every moment is handed in, so the test of `parity.rs` can ask
//! at the moments `golden.json` was written at, and `mock.rs` asks at the
//! wall clock's.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use hwcockpit_config::Config;
use hwcockpit_ipc::{LogEntry, PROTOCOL_VERSION, RpcError, error_code};
use serde_json::{Value, json};

use super::address::{
    Address, BUS_PATIENCE_MS, BUS_STUCK_AFTER_MS, BoardWord, BusWord, CurveWord,
    FRAMES_STOP_AFTER_S, FramesWord, OutputsWord, RightsWord, RuleWord, Scenario, SourceWord,
    WritingWord,
};
use super::config::{REVISION, initial_config};
use super::log::{first_lines, restarted_lines, stored_lines, tail};
use super::machine::system_info;
use super::machine::{NO_THERMISTOR, output_id};
use super::signals::{maybe, moment, number, round};
use super::simulation::Simulation;
use crate::words::Words;

/// The account the made-up service sees: a session of an ordinary user.
pub(crate) const USER: &str = r"WORKSTATION\demo";

/// The rights of its session, as the log writes them (`rights_of`).
fn rights_said(rights: RightsWord) -> String {
    rights.rights().join(",")
}

/// How long the service has been running when the mock starts, in seconds.
const UPTIME_AT_START: i64 = 3 * 3600 + 12 * 60;

/// Why a store of a run that reads only fails, in the words the service
/// has for it (`StoreError::Unsecured` in `crates/hwcockpitd/src/settings.rs`,
/// `without_path`).
const UNSECURED_STORE: &str =
    "the data directory could not be made the service's own, so nothing is written there";

/// The number of the first layout: listed once, and never again in the
/// scenario `normal` until a stored configuration changes the custom
/// sensors.
const LAYOUT: u64 = 1;

/// The made-up service.
#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each a fact of the made-up service a switch or a press changed, kept apart"
)]
pub(crate) struct MadeUp {
    /// When it started to be looked at, in whole seconds since the epoch.
    started: i64,
    /// Since when it has been running, in whole seconds since the epoch.
    up_since: i64,
    /// The switches it was opened with (`address.rs`).
    address: Address,
    /// How its kernel driver stands: what `--mock-driver=` said, until the
    /// button installed it.
    driver: super::address::DriverWord,
    /// Whether its configuration file is sealed: what `--mock-config=`
    /// said, until a saved copy is put back.
    sealed: bool,
    /// Whether the seal is a file of a newer version (`--mock-config=too_new`,
    /// ADR-0231), until a saved copy is put back.
    too_new: bool,
    /// The machine.
    simulation: Simulation,
    /// The stored configuration as `config.get` hands it out.
    stored: Value,
    /// Its revision, counted up with every change stored.
    revision: u64,
    /// The number of its layout, moved on where a stored configuration
    /// changed the custom sensors: the window notices it on the
    /// next frame and lists the sensors again.
    layout: u64,
    /// The number of the last frame.
    seq: u64,
    /// The second of the last frame, and the frame.
    latest: Option<(i64, Value)>,
    /// What it said since it started, oldest first; what it says as its clock
    /// runs is put in as the lines are asked for ([`MadeUp::said`]).
    log: Vec<LogEntry>,
    /// When it was opened, in milliseconds since the epoch: the clock the
    /// late offset and the power plan's switches run by.
    opened_ms: u64,
    /// When it last read the processor times for `processor.programs`, in
    /// milliseconds since the epoch, as the real one keeps its last reading
    /// (ADR-0155).
    busy_read_at: Option<u64>,
    /// The identification on the workbench, and the step of it
    /// last told.
    identification: Option<super::bench::Identification>,
    told_step: Option<usize>,
    /// What it told every session of the workbench, oldest first: the
    /// `identify.progress` events.
    progress: Vec<(&'static str, Value)>,
    /// The calibration on the workbench, and the step it last told.
    calibration: Option<super::bench::Calibration>,
    measured_step: Option<usize>,
    /// The proof run on the workbench, the step it last told, whether a run
    /// passed on the board's chip - which `system.info` says from then on, as
    /// the service lifts the mark - and how often the outputs were listed
    /// anew since it opened.
    proof: Option<super::bench::Proof>,
    proved_step: Option<usize>,
    chip_proven: bool,
    /// A proof run asked for at a moment still to come, for a picture: begun
    /// by the first look at or after it, with the readings of that moment
    /// (`mock::Step::Prove`).
    #[cfg(test)]
    asked_proof: Option<(&'static str, u64)>,
    relisted: u64,
    /// Whether somebody agreed to the chip's first takeover
    /// (`--mock-writing=ec`): a change of what `system.info` says.
    consented: bool,
    /// Whether the made-up program's request was answered, allowed or refused
    /// (`--mock-external=asks`): until then it waits from its moment on
    /// (`external.rs`).
    program_answered: bool,
    /// The alarms it holds (ADR-0105), kept by the service's rules:
    /// acknowledging an active one keeps it, acknowledging a cleared one
    /// removes it.
    alarms: Vec<Value>,
    /// The number the next alarm gets; the service never gives one twice.
    next_alarm: u64,
    /// How many outputs the emergency rule moved at the last look
    /// ([`MadeUp::follow_the_rule`]).
    moved: usize,
}

impl MadeUp {
    /// The made-up service as it is at `now_ms`, milliseconds since the
    /// epoch.
    ///
    /// `None` only where the made-up configuration is not one the
    /// configuration's own types read - a port that no longer fits them,
    /// which the tests find first.
    #[cfg(test)]
    pub(crate) fn new(now_ms: u64, words: &dyn Words) -> Option<Self> {
        Self::keeping(now_ms, words, Address::default())
    }

    /// The same, switched as `address` says: keeping its history before the
    /// hour as `--mock-history=` says, the setting `history_minutes`
    /// stored accordingly.
    pub(crate) fn keeping(now_ms: u64, words: &dyn Words, address: Address) -> Option<Self> {
        // A service older than the window is one from before the decision
        // on writing (ADR-0173): it writes its chip as it always did, marks
        // nothing and lets nothing wait.
        let address = if address.service == super::address::ServiceWord::Older {
            Address {
                writing: WritingWord::Proven,
                ..address
            }
        } else {
            address
        };
        let tiers = address.history;
        let started = whole_seconds(now_ms);
        let mut stored = initial_config(words);
        if let Some(kept) = tiers.kept_minutes() {
            stored["general"]["history_minutes"] = json!(kept);
        }
        // Under `--mock-board=implausible` the case curve of "Leise" follows
        // the input with no thermistor on it.
        if address.board == BoardWord::Implausible
            && let Some(curves) = stored["curves"].as_array_mut()
        {
            for curve in curves {
                if curve["id"] == "setup-leise-case" && curve.get("sensor").is_some() {
                    curve["sensor"] = json!(NO_THERMISTOR);
                }
            }
        }
        // A machine with no output has nothing stored for one, and its
        // profiles assign nothing.
        if address.outputs == OutputsWord::None {
            stored["controls"] = json!({});
            if let Some(profiles) = stored["profiles"].as_array_mut() {
                for profile in profiles {
                    profile["assignments"] = json!({});
                }
            }
        }
        // Under `--mock-cpu=amd` every curve and custom sensor that followed
        // the package follows Tctl, first of all, applied to the
        // configuration it starts from.
        super::config::with_cpu(&mut stored, address.cpu);
        // Under `--mock-source=still` the rear case fan of "Leise" follows
        // the curve on SYSTIN.
        if address.source == SourceWord::Still {
            super::still::with_still(&mut stored);
        }
        // Under `--mock-curve=falling` one stored curve falls as it gets
        // warmer.
        super::curve::with_curve(&mut stored, address.curve == CurveWord::Falling);
        let config: Config = match serde_json::from_value(stored.clone()) {
            Ok(config) => config,
            Err(error) => {
                tracing::error!(%error, "the made-up configuration does not read");
                return None;
            }
        };
        Some(Self {
            started,
            address,
            driver: address.driver,
            sealed: address.config != super::address::ConfigWord::Readable,
            too_new: address.config == super::address::ConfigWord::TooNew,
            up_since: started - UPTIME_AT_START,
            simulation: {
                let mut simulation =
                    Simulation::new(moment(started), config, address).with_tiers(tiers);
                written_by_another(&mut simulation, address.scenario);
                simulation
            },
            stored,
            revision: REVISION,
            layout: LAYOUT,
            seq: 0,
            latest: None,
            log: first_lines(
                started,
                UPTIME_AT_START,
                REVISION,
                USER,
                &rights_said(address.rights),
                address,
            ),
            opened_ms: now_ms,
            busy_read_at: None,
            identification: None,
            told_step: None,
            progress: Vec::new(),
            calibration: None,
            measured_step: None,
            proof: None,
            proved_step: None,
            chip_proven: false,
            #[cfg(test)]
            asked_proof: None,
            relisted: 0,
            consented: false,
            program_answered: false,
            alarms: first_alarms(address, started),
            next_alarm: 0,
            moved: 0,
        })
        .map(|mut made| {
            made.next_alarm = made.alarms.len() as u64 + 1;
            // What the first alarms and the first lines already say: in
            // `emergency` the rule holds what the profile regulates, in
            // `throttling` nothing.
            made.moved = if address.scenario.rule_holds() {
                made.simulation.moved(started)
            } else {
                0
            };
            made
        })
    }

    /// The machine these switches built, its configuration changed for
    /// them: for the tests of the machine itself.
    #[cfg(test)]
    pub(crate) fn into_simulation(self) -> Simulation {
        self.simulation
    }

    /// When the made-up program asks, in milliseconds since the epoch; never
    /// without `--mock-external=asks`.
    fn program_asks_at(&self) -> Option<u64> {
        (self.address.external == super::address::ExternalWord::Asks).then(|| {
            self.opened_ms
                .saturating_add(super::external::ASKS_AFTER_MS)
        })
    }

    /// How many requests a program had made by `now_ms`: each an
    /// `api.consent_requested` to every connection.
    pub(crate) fn consents_asked(&self, now_ms: u64) -> u64 {
        u64::from(self.program_asks_at().is_some_and(|at| at <= now_ms))
    }

    /// The request the made-up program sent, once it asked.
    pub(crate) fn consent_request() -> Value {
        serde_json::to_value(super::external::request()).unwrap_or_default()
    }

    /// The requests waiting at `now_ms`: the made-up program's
    /// from its moment until it is answered.
    fn waiting(&self, now_ms: u64) -> Vec<hwcockpit_ipc::ConsentRequest> {
        if self.consents_asked(now_ms) > 0 && !self.program_answered {
            vec![super::external::request()]
        } else {
            Vec::new()
        }
    }

    /// `api.consents.list`: the programs allowed, as the configuration holds
    /// them, and those waiting.
    pub(crate) fn consents(&self, now_ms: u64) -> Value {
        json!({
            "granted": self.simulation.config().api_clients,
            "pending": self.waiting(now_ms),
        })
    }

    /// `api.consents.decide` (`decided` in the service's handler), by the
    /// same rules (ADR-0270): a request allowed goes into the approvals; one
    /// refused is dropped and keeps an approval the program has, and
    /// `allow: false` with nothing waiting is `not_found` and changes
    /// nothing; `revoke` takes the approval back - its sensors leave the
    /// layout with the stored change - and refuses a request still waiting
    /// with it, refuses the request alone of a program not allowed, and is
    /// `invalid_params` beside `allow: true`. No right is asked for: the
    /// made-up session always holds "Bedienen".
    pub(crate) fn decide(
        &mut self,
        id: &str,
        allow: bool,
        revoke: bool,
        now_ms: u64,
    ) -> Result<Value, RpcError> {
        if allow && revoke {
            return Err(RpcError::with_data(
                error_code::INVALID_PARAMS,
                "invalid_params",
                json!({ "problem": "revoke: only with allow false" }),
            ));
        }
        let allowed = self
            .simulation
            .config()
            .api_clients
            .iter()
            .any(|client| client.id == id);
        let request = self
            .waiting(now_ms)
            .into_iter()
            .find(|request| request.id == id);
        match (allow, revoke, request) {
            (true, _, Some(request)) => {
                let approval = super::external::approval_of(&request);
                let revision = self.approvals_changed(now_ms, |clients| {
                    if let Some(at) = clients.iter().position(|client| client.id == approval.id) {
                        clients[at] = approval;
                    } else {
                        clients.push(approval);
                    }
                })?;
                self.program_answered = true;
                self.log.push(consent_line(
                    now_ms,
                    "external_granted",
                    "a program may deliver sensors of its own (ADR-0214)",
                    format!(
                        r#"program="{}" name="{}" sensors={}"#,
                        request.id,
                        request.name,
                        request.sensors.len()
                    ),
                ));
                Ok(json!({ "id": id, "granted": true, "revision": revision }))
            }
            (true, _, None) if allowed => {
                Ok(json!({ "id": id, "granted": true, "revision": self.revision }))
            }
            (false, false, Some(request)) => {
                self.decline(&request, now_ms);
                Ok(json!({ "id": id, "granted": allowed, "revision": self.revision }))
            }
            (false, true, request) if allowed => {
                let revision = self.approvals_changed(now_ms, |clients| {
                    clients.retain(|client| client.id != id);
                })?;
                if let Some(request) = request {
                    self.decline(&request, now_ms);
                }
                self.log.push(consent_line(
                    now_ms,
                    "external_revoked",
                    "a program's approval was taken back - its sensors leave (ADR-0214)",
                    format!(r#"program="{id}""#),
                ));
                Ok(json!({ "id": id, "granted": false, "revision": revision }))
            }
            (false, true, Some(request)) => {
                self.decline(&request, now_ms);
                Ok(json!({ "id": id, "granted": false, "revision": self.revision }))
            }
            _ => Err(RpcError::with_data(
                error_code::NOT_FOUND,
                "not_found",
                json!({ "id": id }),
            )),
        }
    }

    /// The made-up program's request refused at `now_ms`: answered, and the
    /// notice `external_declined` written.
    fn decline(&mut self, request: &hwcockpit_ipc::ConsentRequest, now_ms: u64) {
        self.program_answered = true;
        self.log.push(consent_line(
            now_ms,
            "external_declined",
            "a program was refused what it asked for (ADR-0214)",
            format!(r#"program="{}" name="{}""#, request.id, request.name),
        ));
    }

    /// The approvals of the stored configuration changed by `change` and
    /// stored at `now_ms` - none left, the key goes -; says the revision.
    fn approvals_changed(
        &mut self,
        now_ms: u64,
        change: impl FnOnce(&mut Vec<hwcockpit_config::ApiClient>),
    ) -> Result<u64, RpcError> {
        let mut next = self.stored.clone();
        let mut clients: Vec<hwcockpit_config::ApiClient> =
            serde_json::from_value(next["api_clients"].clone()).unwrap_or_default();
        change(&mut clients);
        if let Some(object) = next.as_object_mut() {
            if clients.is_empty() {
                object.remove("api_clients");
            } else {
                object.insert(
                    "api_clients".to_owned(),
                    serde_json::to_value(clients).unwrap_or_default(),
                );
            }
        }
        self.store(next, now_ms)
    }

    /// `diagnostics.report` at `now_ms`: the description, every sensor of the
    /// layout with the reading of the second, and the register block left
    /// out.
    pub(crate) fn report(&self, now_ms: u64) -> Value {
        const TOKEN: &str = "k7q2m9xd";
        let info = self.own_info(now_ms);
        let layout = self.simulation.layout(self.layout);
        let second = self.until(now_ms);
        let (s, _) = self.simulation.readings_at(second);
        let mut lines = vec![
            format!("HardwareCockpit hardware report {TOKEN}"),
            format!(
                "service {}, protocol {}, driver PawnIO {}",
                info["service"].as_str().unwrap_or("?"),
                info["protocol"],
                info["driver"]["version"].as_str().unwrap_or("?")
            ),
            String::new(),
            "chips:".to_owned(),
        ];
        for chip in info["chips"].as_array().into_iter().flatten() {
            lines.push(format!(
                "  {} at {} (writable: {}, {})",
                chip["model"].as_str().unwrap_or_default(),
                chip["prefix"].as_str().unwrap_or_default(),
                chip["writable"],
                chip["trust"].as_str().unwrap_or_default()
            ));
        }
        lines.push(format!(
            "processor: {}",
            info["processor"]["brand"].as_str().unwrap_or("none")
        ));
        for adapter in info["graphics"].as_array().into_iter().flatten() {
            lines.push(format!(
                "graphics: {} ({})",
                adapter["name"].as_str().unwrap_or_default(),
                adapter["library"].as_str().unwrap_or("-")
            ));
        }
        lines.push(String::new());
        lines.push("sensors:".to_owned());
        for (at, sensor) in layout["sensors"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            lines.push(format!(
                "  {:<34} {:<11} {}",
                sensor["id"].as_str().unwrap_or_default(),
                sensor["kind"].as_str().unwrap_or_default(),
                s.get(at)
                    .copied()
                    .flatten()
                    .map_or_else(|| "-".to_owned(), |value| value.to_string())
            ));
        }
        lines.push(String::new());
        lines.push("register block of the chip omitted in the mock".to_owned());
        json!({ "text": lines.join("\n"), "report": format!("hwcockpit-report-{TOKEN}") })
    }

    /// Switches one of the three switches of the hardware's readings as the
    /// settings page stores it: `config.put` of what is stored with the
    /// switch changed, refused without "Verwalten".
    #[cfg(test)]
    pub(crate) fn switch(&mut self, key: &str, on: bool, now_ms: u64) -> Result<Value, RpcError> {
        let mut next = self.stored.clone();
        next["general"][key] = json!(on);
        self.put(self.revision, next, false, now_ms)
    }

    /// The answer to `session.hello`: the rights an ordinary window has,
    /// `read` and `operate`, or with `manage` besides where
    /// `--mock-rights=manage` says so (`rights_of`).
    pub(crate) fn hello(&self) -> Value {
        json!({
            "protocol": PROTOCOL_VERSION,
            "server": "0.1.0",
            "user": USER,
            "rights": self.address.rights.rights(),
        })
    }

    /// The answer to `system.info` at `now_ms`, as the machine
    /// `--mock-machine=` names describes itself (`another.rs`).
    pub(crate) fn info(&self, now_ms: u64) -> Value {
        let mut info = self.own_info(now_ms);
        super::another::described(&mut info, self.address.machine);
        info
    }

    /// What the made-up machine says of itself at `now_ms`: the hardware
    /// report reads it as well.
    fn own_info(&self, now_ms: u64) -> Value {
        // The processor and the rule as the offset stands: before a late
        // offset has arrived (`--mock-offset=late`, `offset.rs`) throttling at
        // TjMax, and the rule entering there.
        let offset = super::offset::offset_at(self.address.offset, self.opened_ms, now_ms);
        #[expect(clippy::cast_possible_truncation, reason = "nought or eighteen kelvin")]
        let offset = offset as i64;
        // The driver as it stands now, which the button may have installed.
        let address = Address {
            driver: self.driver,
            ..self.address
        };
        let mut info = system_info(now_ms, address, offset, self.simulation.smu_on());
        // A service older than the window says nothing of what follows
        // (`--mock-service=older`): none of it was in its answer.
        if self.older() {
            return info;
        }
        // The rule with what is stored, where this machine can follow it
        // (`rule::with_set` with the stored `safety.emergency`).
        if let Some(rule) = info.get_mut("emergency") {
            super::rule::with_set(rule, self.stored["safety"].get("emergency"));
        }
        // The graphics cards' and the drives' own rules, from the graphics
        // it describes and the drives `storage.list` answers with at this
        // moment (ADR-0253; `rule::devices`).
        let drives = super::inventory::drives(now_ms, self.started(), self.drive(), self.limited());
        let devices = super::rule::devices(&info["graphics"], &drives);
        if devices.as_array().is_some_and(|rules| !rules.is_empty()) {
            info["emergency_devices"] = devices;
        }
        // The battery `--mock-battery=` names (ADR-0186); a desktop
        // has none and says nothing of one.
        if let Some(batteries) = super::inventory::battery_info(self.address.battery) {
            info["batteries"] = batteries;
        }
        // The USB devices `--mock-usb=` names, and what declares its trust
        // (ADR-0182).
        if let Some(devices) = super::usb::devices(self.address.usb) {
            info["usb"] = devices;
        }
        // What declares its trust, the GTX 1650's fan before the USB
        // cooler's.
        let mut sources = super::graphics::sources(self.address.graphics);
        if let Some(Value::Array(usb)) = super::usb::sources(self.address.usb) {
            sources.extend(usb);
        }
        // The board the firmware names: the notebook's, the listed ROG board
        // under `--mock-ec=asus`, or the test machine's; its
        // embedded controller and the notebook's fans as their switches
        // stand (`ec.rs`, `notebook.rs`), and an unlisted notebook's fans
        // read behind the switch declared "from tables".
        if let Some(board) = super::notebook::board(self.address.notebook) {
            info["board"] = board;
        } else if self.address.ec == super::address::EcWord::Asus {
            let (maker, product) = super::ec::LISTED_BOARD;
            info["board"] = json!({ "maker": maker, "product": product });
        }
        info["embedded_controller"] =
            super::ec::info(self.address.ec, self.simulation.embedded_on());
        info["notebook_fans"] = super::notebook::info(
            self.address.notebook,
            self.simulation.config().general.asus_firmware_fans,
        );
        sources.extend(super::notebook::sources(
            self.address.notebook,
            self.simulation.config().general.asus_firmware_fans,
        ));
        if !sources.is_empty() {
            info["sources"] = Value::Array(sources);
        }
        // The plan and the mode as the service follows them (`--mock-power=`,
        // `power.rs`).
        info["power_plan"] = super::power::plan_at(self.address.power, self.opened_ms, now_ms);
        // What writing to the board's chip rests on (`--mock-writing=`):
        // `unproven` for both words, and behind an EC window
        // whether somebody agreed yet.
        if self.address.writing != WritingWord::Proven
            && !self.chip_proven
            && self.address.outputs == OutputsWord::All
            && let Some(chip) = info["chips"].get_mut(0)
        {
            chip["writing"] = json!("unproven");
            if self.address.writing == WritingWord::Ec {
                chip["consent"] = json!(if self.simulation.unconsented() {
                    "awaiting"
                } else {
                    "given"
                });
            }
        }
        info
    }

    /// How often what `system.info` says has changed by `now_ms` without the
    /// configuration changing: the offset that arrived, each switch of the
    /// power plan - each a `system.changed` to every session.
    pub(crate) fn described(&self, now_ms: u64) -> u64 {
        let arrived = super::offset::arrives_at(self.address.offset, self.opened_ms)
            .is_some_and(|at| at <= now_ms);
        u64::from(arrived)
            + super::power::switches_by(self.address.power, self.opened_ms, now_ms)
            + u64::from(self.consented)
            + u64::from(self.chip_proven)
    }

    /// What it has said by `now_ms`, oldest first: the lines it keeps, and
    /// those its clock brought - the late offset's notice and the power
    /// plan's switches.
    pub(crate) fn said(&self, now_ms: u64) -> Vec<LogEntry> {
        let mut lines = self.log.clone();
        lines.extend(super::offset::said_by(
            self.address.offset,
            self.opened_ms,
            now_ms,
        ));
        lines.extend(super::power::said_by(
            self.address.power,
            self.opened_ms,
            now_ms,
        ));
        // The rule's source lost and back, at their moments (`lost.rs`).
        if self.address.scenario == Scenario::SourceLost {
            lines.extend(super::lost::lines(
                super::machine::cpu_sensor(self.address.cpu),
                self.started,
                now_ms,
            ));
        }
        // The made-up program's request, at its moment.
        if let Some(at) = self.program_asks_at().filter(|at| *at <= now_ms) {
            let request = super::external::request();
            lines.push(LogEntry {
                at,
                level: "info".to_owned(),
                target: "hwcockpitd::external".to_owned(),
                message: "a program asks to deliver sensors of its own (ADR-0214)".to_owned(),
                code: Some("external_requested".to_owned()),
                fields: format!(
                    r#"program="{}" name="{}" sensors={}"#,
                    request.id,
                    request.name,
                    request.sensors.len()
                ),
            });
        }
        // Stable: lines of one moment keep the order they were said in.
        lines.sort_by_key(|entry| entry.at);
        lines
    }

    /// The answer to `processor.programs` at `now_ms` for `limit` programs
    /// (ADR-0155): the first question, and one after a minute without, is
    /// answered `measuring`, as the real service has no earlier reading to
    /// compare with then; otherwise the busiest programs (`programs.rs`).
    pub(crate) fn busy_programs(&mut self, now_ms: u64, limit: u32) -> Value {
        let last = self.busy_read_at.replace(now_ms);
        match last {
            Some(last) if now_ms.saturating_sub(last) <= 60_000 => {
                super::programs::busiest_at(now_ms, limit)
            }
            _ => json!({ "programs": [], "measuring": true }),
        }
    }

    /// Switches the made-up AMD's SMU table (`smu.rs`) by storing it, past
    /// the right the settings page's switch takes (`switch` asks for it).
    #[cfg(test)]
    pub(crate) fn switch_smu(&mut self, on: bool) {
        let mut next = self.stored.clone();
        next["general"]["smu_table"] = json!(on);
        let now = self.opened_ms;
        if let Err(refused) = self.store(next, now) {
            tracing::warn!(
                ?refused,
                "the made-up service refused the SMU table's switch"
            );
        }
    }

    /// When it started to be looked at, in whole seconds since the epoch.
    pub(crate) fn started(&self) -> i64 {
        self.started
    }

    /// The answer to `sensors.list` and `sensors.subscribe`, without the
    /// sensors the machine `--mock-machine=` names does not have.
    pub(crate) fn layout(&self) -> Value {
        let mut layout = self.simulation.layout(self.layout);
        super::another::laid_out(&mut layout, self.address.machine);
        layout
    }

    /// The answer to `config.get`, with the profiles the machine
    /// `--mock-machine=` keeps (`another.rs`).
    pub(crate) fn config(&self) -> Value {
        let mut answer = json!({ "revision": self.revision, "config": self.stored });
        super::another::configured(&mut answer, self.address.machine);
        answer
    }

    /// The revision of the stored configuration: the connections tell the
    /// window of every change with `config.changed`.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// Stores a configuration in place of the one stored: the revision moves
    /// on, the machine follows it, and what it said is in the log. Refused
    /// where the configuration's own types do not read it, as the service
    /// refuses a document it cannot read.
    fn store(&mut self, next: Value, now_ms: u64) -> Result<u64, RpcError> {
        let config: Config = serde_json::from_value(next.clone()).map_err(|error| {
            RpcError::with_data(
                error_code::INVALID_PARAMS,
                "validation_failed",
                json!({ "issues": [], "reason": error.to_string() }),
            )
        })?;
        // A run whose data directory is not its own writes nothing there
        // (ADR-0221): the store refuses as a disk that refused would, the
        // reason in the log and none to the client (`PutError::Store` in
        // `crates/hwcockpitd/src/ipc/handlers/config.rs`).
        if self.address.scenario == Scenario::Unsecured {
            self.log.push(LogEntry {
                at: now_ms,
                level: "error".to_owned(),
                target: "hwcockpitd::ipc::handlers::config".to_owned(),
                message: "the configuration could not be written".to_owned(),
                code: None,
                fields: format!("problem=\"{UNSECURED_STORE}\""),
            });
            return Err(RpcError::new(error_code::INTERNAL_ERROR, "internal_error"));
        }
        self.revision += 1;
        // New custom sensors, a switch of the hardware's readings and a
        // program allowed or taken back are a new layout (`rebuild`).
        let before = self.simulation.layout_key();
        self.simulation.set_config(config);
        if self.simulation.layout_key() != before {
            self.layout += 1;
        }
        self.stored = next;
        self.log.extend(stored_lines(now_ms, self.revision));
        Ok(self.revision)
    }

    /// `floor <control> <change>` as the elevated command line does it
    /// (ADR-0263): the one field of the output's entry changed against what
    /// is stored, and stored - the revision moves on, and every connection
    /// is told, the window that asked among them. Nothing where the entry
    /// holds it already, as the command line stores nothing then. Refused
    /// as the command line ends: `not_found` for an output the layout does
    /// not have, `validation_failed` for an entry the store refuses.
    pub(crate) fn change_floor(
        &mut self,
        control: &str,
        change: hwcockpit_config::FloorChange,
        now_ms: u64,
    ) -> Result<(), crate::bridge::FailureCode> {
        use crate::bridge::FailureCode;
        let known = self.layout()["controls"]
            .as_array()
            .is_some_and(|controls| controls.iter().any(|each| each["id"] == control));
        if !known {
            return Err(FailureCode::NotFound);
        }
        // Said in the log as the command line says a refusal, and answered
        // with the code its exit code becomes.
        let refused = |problem: &dyn std::fmt::Debug| {
            tracing::warn!(
                ?problem,
                control,
                "the made-up service refused a floor's change"
            );
            FailureCode::ValidationFailed
        };
        let entry = &self.stored["controls"][control];
        let entry: hwcockpit_config::ControlConfig = if entry.is_null() {
            hwcockpit_config::ControlConfig::default()
        } else {
            serde_json::from_value(entry.clone()).map_err(|error| refused(&error))?
        };
        let changed = change.applied(&entry);
        if changed == entry {
            return Ok(());
        }
        let mut next = self.stored.clone();
        next["controls"][control] =
            serde_json::to_value(changed).map_err(|error| refused(&error))?;
        self.store(next, now_ms)
            .map(|_| ())
            .map_err(|error| refused(&error))
    }

    /// Stores one setting of `general` as the elevated command line stores
    /// it: the revision moves on, and every connection is told.
    pub(crate) fn set_general(&mut self, key: &str, value: Value, now_ms: u64) {
        let mut next = self.stored.clone();
        next["general"][key] = value;
        if let Err(refused) = self.store(next, now_ms) {
            tracing::warn!(?refused, key, "the made-up service refused a setting");
        }
    }

    /// `profiles.activate`: the profile put in force and stored, or refused
    /// where there is no such profile.
    pub(crate) fn activate(&mut self, profile: &str, now_ms: u64) -> Result<Value, RpcError> {
        self.refuse_sealed()?;
        let known = self.stored["profiles"]
            .as_array()
            .is_some_and(|profiles| profiles.iter().any(|candidate| candidate["id"] == profile));
        if !known {
            return Err(RpcError::with_data(
                error_code::INVALID_PARAMS,
                "not_found",
                json!({ "profile": profile }),
            ));
        }
        let mut next = self.stored.clone();
        next["active_profile"] = json!(profile);
        let revision = self.store(next, now_ms)?;
        Ok(json!({ "profile": profile, "revision": revision }))
    }

    /// `config.put`: refused where somebody else stored in between; refused
    /// without the right "Verwalten" where the document would change the
    /// emergency rule's thresholds, the approved accounts or one of the three
    /// switches of the hardware's readings (`unauthorized` naming `manage`,
    /// `ONLY_MANAGE_MAY`); refused with the bounds where the thresholds are
    /// outside them (`validation_failed`, `rule.rs`); asked about where the
    /// document brings a warning and comes without `accept_warnings`
    /// (`needs_confirmation` with the warnings it brings, ADR-0146,
    /// `curve.rs`); stored otherwise, a change of the thresholds said in the
    /// log with who, from what and to what (`say_thresholds`).
    pub(crate) fn put(
        &mut self,
        base_revision: u64,
        config: Value,
        accepted: bool,
        now_ms: u64,
    ) -> Result<Value, RpcError> {
        self.refuse_sealed()?;
        if base_revision != self.revision {
            return Err(RpcError::with_data(
                error_code::INVALID_PARAMS,
                "conflict",
                json!({ "current_revision": self.revision }),
            ));
        }
        let before = self.stored["safety"].get("emergency").cloned();
        let after = config["safety"].get("emergency").cloned();
        let (from, to) = (
            super::rule::thresholds_word(before.as_ref()),
            super::rule::thresholds_word(after.as_ref()),
        );
        let moved = from != to;
        // Compared as values: the list as JSON, a switch as whether it is
        // on.
        let operators = |document: &Value| document["security"]["operators"].to_string();
        let switched = |document: &Value, key: &str| document["general"][key] == json!(true);
        let manage_only = moved
            || operators(&config) != operators(&self.stored)
            || ["embedded_controller", "smu_table", "asus_firmware_fans"]
                .iter()
                .any(|key| switched(&config, key) != switched(&self.stored, key))
            || takes_a_floor_away(&self.stored, &config);
        if manage_only && self.address.rights != RightsWord::Manage {
            return Err(RpcError::with_data(
                error_code::UNAUTHORIZED,
                "unauthorized",
                json!({ "required": "manage" }),
            ));
        }
        let issues = after
            .as_ref()
            .map(super::rule::threshold_issues)
            .unwrap_or_default();
        if !issues.is_empty() {
            return Err(RpcError::with_data(
                error_code::VALIDATION_FAILED,
                "validation_failed",
                json!({ "issues": issues }),
            ));
        }
        if !accepted {
            let brought = super::curve::brought_warnings(&config, &self.stored);
            if !brought.is_empty() {
                return Err(RpcError::with_data(
                    error_code::VALIDATION_FAILED,
                    "needs_confirmation",
                    json!({ "issues": brought }),
                ));
            }
        }
        let revision = self.store(config, now_ms)?;
        if moved {
            // The account as Rust's `Debug` writes a string: in quotes, with
            // its backslash doubled (`Said::record_debug`).
            self.log.push(LogEntry {
                at: now_ms,
                level: "warn".to_owned(),
                target: "hwcockpitd::ipc".to_owned(),
                message: "the emergency rule's thresholds were changed".to_owned(),
                code: Some("emergency_thresholds_changed".to_owned()),
                fields: format!(
                    r#"user="{}" from="{from}" to="{to}""#,
                    USER.replace('\\', r"\\")
                ),
            });
        }
        Ok(json!({ "revision": revision }))
    }

    /// `config.backups`: one copy per change, the newest forty minutes before
    /// the start, each a day and some minutes before the next, the last two
    /// with a curve fewer - and the oldest, nine days back, damaged.
    pub(crate) fn backups(&self) -> Value {
        let config = self.simulation.config();
        let at = self.started - 40 * 60;
        let mut copies: Vec<Value> = (0..5_i64)
            .map(|index| {
                json!({
                    "taken": at - index * 26 * 3600 - index * 731,
                    "revision": self.revision.saturating_sub(1).saturating_sub(index.unsigned_abs()),
                    "curves": config.curves.len().saturating_sub(usize::from(index > 2)),
                    "profiles": config.profiles.len(),
                })
            })
            .collect();
        copies.push(json!({ "taken": at - 9 * 24 * 3600 }));
        // The copy kept before the newer version moved the format on
        // (ADR-0231), under `--mock-config=too_new`.
        if self.too_new {
            copies.insert(
                0,
                json!({
                    "taken": self.kept_before_the_change(),
                    "revision": self.revision.saturating_sub(1),
                    "curves": config.curves.len(),
                    "profiles": config.profiles.len(),
                    "format": 1,
                }),
            );
        }
        json!({ "backups": copies })
    }

    /// When the made-up copy of format 1 was kept: twenty minutes before the
    /// start, after the newest of the other copies (`--mock-config=too_new`).
    fn kept_before_the_change(&self) -> i64 {
        self.started - 20 * 60
    }

    /// Refuses a change while the file is sealed, as the service refuses one
    /// before anything else (`config_sealed` in
    /// `crates/hwcockpitd/src/ipc/handlers/config.rs`).
    fn refuse_sealed(&self) -> Result<(), RpcError> {
        if self.too_new {
            return Err(RpcError::with_data(
                error_code::CONFIG_SEALED,
                "config_sealed",
                json!({
                    "reason": "the file cannot be used: configuration has version 2, at most 1 is supported",
                    "code": "too_new",
                }),
            ));
        }
        if self.sealed {
            return Err(RpcError::with_data(
                error_code::CONFIG_SEALED,
                "config_sealed",
                json!({ "reason": super::machine::SEALED_WHY, "code": "unreadable" }),
            ));
        }
        Ok(())
    }

    /// The kernel driver installed by the button: in use from then on.
    pub(crate) fn driver_installed(&mut self) {
        self.driver = super::address::DriverWord::Ok;
    }

    /// `config.restore_backup`: refused for a copy it does not
    /// list and for the damaged one; otherwise the revision moves on with
    /// the content as it is - the mock keeps no older documents, only their
    /// dates - and the file that was there set aside under a name of the
    /// second.
    pub(crate) fn restore(&mut self, taken: u64, now_ms: u64) -> Result<Value, RpcError> {
        let listed = self.backups();
        let copy = listed["backups"]
            .as_array()
            .and_then(|copies| {
                copies
                    .iter()
                    .find(|copy| copy["taken"].as_u64() == Some(taken))
            })
            .cloned()
            .ok_or_else(|| RpcError::new(error_code::INVALID_PARAMS, "not_found"))?;
        if copy.get("revision").is_none() {
            return Err(RpcError::with_data(
                error_code::VALIDATION_FAILED,
                "validation_failed",
                json!({ "issues": [] }),
            ));
        }
        // A sealed file is set aside with the seal (`--mock-config=sealed`,
        // `too_new`).
        self.sealed = false;
        self.too_new = false;
        let revision = self.store(self.stored.clone(), now_ms)?;
        Ok(json!({
            "revision": revision,
            "set_aside": format!("config.json.broken-{}", now_ms / 1000),
        }))
    }

    /// `config.import`: refused where somebody else stored in
    /// between and where the document is no object; stored as it came
    /// otherwise - the document `config_open` handed out, which is a
    /// configuration this mock wrote itself, where the service would migrate
    /// and check it first.
    pub(crate) fn import(
        &mut self,
        base_revision: u64,
        document: Value,
        now_ms: u64,
    ) -> Result<Value, RpcError> {
        self.refuse_sealed()?;
        if base_revision != self.revision {
            return Err(RpcError::with_data(
                error_code::INVALID_PARAMS,
                "conflict",
                json!({ "current_revision": self.revision }),
            ));
        }
        if !document.is_object() {
            return Err(RpcError::with_data(
                error_code::VALIDATION_FAILED,
                "validation_failed",
                json!({ "issues": [{
                    "path": "", "message": "not a configuration",
                    "level": "deny", "code": "malformed",
                }] }),
            ));
        }
        let revision = self.store(document, now_ms)?;
        Ok(json!({ "revision": revision }))
    }

    /// `controls.release_all` and `controls.resume` (ADR-0037): every output
    /// handed to its board, or taken back. What that does to an emergency is
    /// said at the next look the made-up service takes
    /// ([`MadeUp::follow_the_rule`]), as the service says it at its next pass.
    /// Answered as the service answers (`Released`,
    /// `crates/hwcockpitd/src/ipc/handlers/controls.rs`): the tray's menu reads
    /// it by that type (`tray::call_handover`).
    pub(crate) fn release(&mut self, on: bool) -> Value {
        self.simulation.released = on;
        json!({ "released": on })
    }

    /// `controls.full` at `now_ms` (ADR-0223): every output at full without a saved state, in a
    /// run whose state file could not be read - refused as `unsupported`, reason
    /// `not_unreadable`, in every other, as the service refuses it, and the notice
    /// `controls_full` in the log as the loop says it.
    pub(crate) fn all_full(&mut self, now_ms: u64) -> Result<Value, RpcError> {
        if self.address.scenario != Scenario::Unreadable {
            return Err(RpcError::with_data(
                error_code::UNSUPPORTED,
                "unsupported",
                json!({ "reason": "not_unreadable" }),
            ));
        }
        self.simulation.all_full = true;
        self.log.push(LogEntry {
            at: now_ms,
            level: "warn".to_owned(),
            target: "hwcockpitd::control".to_owned(),
            message: "every control was run at full on request, without a saved state - they stay at full until the machine restarts".to_owned(),
            code: Some("controls_full".to_owned()),
            fields: "controls=5 failed=0".to_owned(),
        });
        Ok(json!({ "asked": true }))
    }

    /// Looks at what the emergency rule moves at `now_ms`, and on a change
    /// does what the service does on one (ADR-0139): raises or clears the
    /// emergency's alarm, and says the two lines of the log that end one
    /// stretch and begin the other (`announce_emergency` in
    /// `crates/hwcockpitd/src/control.rs`).
    ///
    /// The last output handed to the BIOS while the rule holds - "Alles ans
    /// BIOS" under `--mock-scenario=emergency` - ends the emergency for every
    /// page at once: the alarm clears, `emergency_off` ends it, and the
    /// notice that the rule holds on with nothing to move begins the quiet
    /// stretch. An output regulated again while it holds - "Regelung wieder
    /// aufnehmen" under `throttling` - is an emergency from that second.
    /// Looked at before a frame and before a status; nothing where the rule
    /// does not hold, so the scenario `normal` is untouched.
    pub(crate) fn follow_the_rule(&mut self, now_ms: u64) {
        if !self.address.scenario.rule_holds() {
            return;
        }
        let moved = self.simulation.moved(self.until(now_ms));
        let was = self.moved;
        self.moved = moved;
        if (moved > 0) == (was > 0) {
            return;
        }
        let line =
            |level: &str, target: &str, message: &str, code: &str, fields: String| LogEntry {
                at: now_ms,
                level: level.to_owned(),
                target: target.to_owned(),
                message: message.to_owned(),
                code: Some(code.to_owned()),
                fields,
            };
        if moved > 0 {
            self.log.push(line(
                "info",
                "hwcockpitd::control",
                "a control is regulated again while the emergency rule holds",
                "emergency_off",
                String::new(),
            ));
            self.log.push(line(
                "warn",
                "eventlog",
                "the emergency rule holds - every regulated control runs at full or is back with its own automatic",
                "emergency_on",
                format!("controls={moved}"),
            ));
            // The same alarm where it cleared and nobody acknowledged it,
            // active again under its number; a new one otherwise
            // (ADR-0105).
            let known = self.alarms.iter().any(|alarm| alarm["code"] == "emergency");
            if known {
                for alarm in &mut self.alarms {
                    if alarm["code"] == "emergency" {
                        *alarm = json!({
                            "id": alarm["id"], "code": alarm["code"], "priority": alarm["priority"],
                            "state": "active_unacknowledged", "since": now_ms,
                        });
                    }
                }
            } else {
                self.alarms.push(json!({
                    "id": self.next_alarm, "code": "emergency", "priority": "high",
                    "state": "active_unacknowledged", "since": now_ms,
                }));
                self.next_alarm += 1;
            }
        } else {
            self.log.push(line(
                "info",
                "eventlog",
                "the emergency is over - no control is regulated any more, and the rule holds on",
                "emergency_off",
                String::new(),
            ));
            self.log.push(line(
                "info",
                "hwcockpitd::control",
                "the emergency rule holds with no control to move - the hardware keeps the fans",
                "emergency_on",
                "controls=0".to_owned(),
            ));
            self.alarms.retain_mut(|alarm| {
                if alarm["code"] != "emergency" || alarm["state"] == "cleared_unacknowledged" {
                    return true;
                }
                if alarm["state"] == "active_acknowledged" {
                    return false;
                }
                alarm["state"] = json!("cleared_unacknowledged");
                alarm["cleared"] = json!(now_ms);
                true
            });
        }
    }

    /// Whether another program holds the board chip's bus at `now_ms`:
    /// throughout under `--mock-bus=held`, from [`BUS_STUCK_AFTER_MS`] after
    /// the start under `stuck`.
    fn bus_held(&self, now_ms: u64) -> bool {
        match self.address.bus {
            BusWord::Free => false,
            BusWord::Held => true,
            BusWord::Stuck => now_ms >= self.opened_ms.saturating_add(BUS_STUCK_AFTER_MS),
        }
    }

    /// Looks at the held bus at `now_ms` under `--mock-bus=stuck`, and once it
    /// has been held for the watchdog's patience while the board's outputs are
    /// taken over does what the service does (ADR-0220): raises the high alarm
    /// `bus_held` for the board chip's prefix, and writes the event of that
    /// name, which goes to the event log whatever the setting says (`say` in
    /// `crates/hwcockpitd/src/alarms.rs`). Once: the bus is never let go.
    /// Nothing where nothing is taken over - a run that reads only, or every
    /// output handed to the board.
    pub(crate) fn follow_the_bus(&mut self, now_ms: u64) {
        if self.address.bus != BusWord::Stuck
            || self.alarms.iter().any(|alarm| alarm["code"] == "bus_held")
            || self.simulation.released
            || matches!(
                self.address.scenario,
                Scenario::Unarmed | Scenario::Unsecured | Scenario::Unreadable
            )
        {
            return;
        }
        let due = self
            .opened_ms
            .saturating_add(BUS_STUCK_AFTER_MS)
            .saturating_add(BUS_PATIENCE_MS);
        if now_ms < due {
            return;
        }
        self.log.push(LogEntry {
            at: now_ms,
            level: "error".to_owned(),
            target: "eventlog".to_owned(),
            message: "another program holds the bus of a source with outputs taken over - they \
                      stay at their last duty until it is free, and neither full speed nor the \
                      handback reaches them"
                .to_owned(),
            code: Some("bus_held".to_owned()),
            fields: format!("backend=\"{}\"", super::machine::LPC),
        });
        self.alarms.push(json!({
            "id": self.next_alarm, "code": "bus_held", "priority": "high",
            "state": "active_unacknowledged", "since": now_ms,
            "source": super::machine::LPC, "held_s": BUS_PATIENCE_MS / 1000,
        }));
        self.next_alarm += 1;
    }

    /// `controls.reclaim` (ADR-0065): the outputs asked for that another
    /// program had, taken back.
    pub(crate) fn reclaim(&mut self, asked: &[String], now_ms: u64) -> Value {
        let reclaimed: Vec<String> = asked
            .iter()
            .filter(|id| self.simulation.foreign.contains(id))
            .cloned()
            .collect();
        self.simulation.foreign.retain(|id| !reclaimed.contains(id));
        self.simulation
            .unreturned
            .retain(|id| !reclaimed.contains(id));
        // Its foreign writer's alarm is over: gone where it was seen, kept
        // as cleared where it was not.
        for id in &reclaimed {
            self.clear_alarm("foreign_writer", id, now_ms);
        }
        // An output given up on is taken back the same way (ADR-0223): its
        // alarm clears, and the event that ends the one before is said
        // (`given_up.rs`).
        let given_up: Vec<String> = asked
            .iter()
            .filter(|id| self.simulation.undriveable.contains(id))
            .cloned()
            .collect();
        self.simulation
            .undriveable
            .retain(|id| !given_up.contains(id));
        for id in &given_up {
            self.clear_alarm("control_undriveable", id, now_ms);
            self.log.push(super::given_up::driven_again_line(now_ms));
        }
        let mut reclaimed = reclaimed;
        reclaimed.extend(given_up);
        json!({ "reclaimed": reclaimed })
    }

    /// Looks at the rule's source at `now_ms` under
    /// `--mock-scenario=source-lost`, and once it is back does what the service
    /// does (ADR-0223): the alarm `emergency_source_lost` clears - gone where
    /// it was seen, kept as cleared where it was not. Its events come by the
    /// clock (`lost::lines`).
    pub(crate) fn follow_the_source(&mut self, now_ms: u64) {
        if self.address.scenario != Scenario::SourceLost
            || now_ms < super::lost::back_ms(self.started)
        {
            return;
        }
        let source = super::machine::cpu_sensor(self.address.cpu);
        self.clear_alarm(
            "emergency_source_lost",
            source,
            super::lost::back_ms(self.started),
        );
    }

    /// `alarms.acknowledge`, by the service's rules: an active alarm stays,
    /// acknowledged; a cleared one is gone. What was acknowledged already is
    /// not said again.
    pub(crate) fn acknowledge(&mut self, ids: &[u64], all: bool) -> Value {
        let mut acknowledged = Vec::new();
        self.alarms.retain_mut(|alarm| {
            let id = alarm["id"].as_u64().unwrap_or_default();
            if !(all || ids.contains(&id)) || alarm["state"] == "active_acknowledged" {
                return true;
            }
            acknowledged.push(id);
            if alarm["state"] == "active_unacknowledged" {
                alarm["state"] = json!("active_acknowledged");
                true
            } else {
                false
            }
        });
        json!({ "acknowledged": acknowledged })
    }

    /// An alarm's condition is over: gone if it was seen, kept as cleared if
    /// not.
    fn clear_alarm(&mut self, code: &str, source: &str, now_ms: u64) {
        self.alarms.retain_mut(|alarm| {
            if alarm["code"] != code
                || alarm["source"] != source
                || alarm["state"] == "cleared_unacknowledged"
            {
                return true;
            }
            if alarm["state"] == "active_acknowledged" {
                return false;
            }
            alarm["state"] = json!("cleared_unacknowledged");
            alarm["cleared"] = json!(now_ms);
            true
        });
    }

    /// `controls.consent` (ADR-0173): the first takeover of the board's chip
    /// agreed to, the hardware listed again - a new layout - and `system.info`
    /// saying `given`; refused with `not_found` for a chip that asks nothing. A
    /// new consent takes the right to manage (ADR-0262): refused without it -
    /// `manage` is the session's, or the elevated command line's
    /// (`MadeUpControl::consent`) - as `unauthorized` naming `manage`; one
    /// given before is answered as given.
    pub(crate) fn consent(&mut self, chip: &str, manage: bool) -> Result<Value, RpcError> {
        if self.address.writing != WritingWord::Ec || chip != super::machine::LPC {
            return Err(RpcError::with_data(
                error_code::INVALID_PARAMS,
                "not_found",
                json!({ "chip": chip }),
            ));
        }
        if self.simulation.unconsented() {
            if !manage {
                return Err(wants_manage());
            }
            self.simulation.consent();
            self.layout += 1;
            self.consented = true;
        }
        Ok(json!({ "chip": chip }))
    }

    /// `controls.consent` with `control` (ADR-0252): the takeover of one output
    /// nothing can check beforehand agreed to - the pump of "Leise" under
    /// `--mock-writing=unproven` -, the hardware listed again and the output
    /// following its profile from then on. Refused with `not_found` for an
    /// output of another chip, or one that does not wait for it, as the service
    /// refuses it; a new consent takes the right to manage as a chip's does,
    /// one given before is answered as given.
    pub(crate) fn consent_output(
        &mut self,
        chip: &str,
        control: &str,
        manage: bool,
    ) -> Result<Value, RpcError> {
        let given = json!({ "chip": chip, "control": control });
        if chip == super::machine::LPC && self.simulation.output_consented(control) {
            return Ok(given);
        }
        if chip != super::machine::LPC
            || !self
                .simulation
                .uncheckable()
                .iter()
                .any(|waiting| waiting == control)
        {
            return Err(RpcError::with_data(
                error_code::NOT_FOUND,
                "not_found",
                json!({ "chip": chip, "control": control }),
            ));
        }
        if !manage {
            return Err(wants_manage());
        }
        self.simulation.consent_output(control);
        self.layout += 1;
        Ok(given)
    }

    /// Whether the session may manage (`--mock-rights=`).
    pub(crate) fn manages(&self) -> bool {
        self.address.rights == RightsWord::Manage
    }

    /// `identify.start` at `now_ms`: the run put on the workbench, or refused
    /// as the service refuses it.
    pub(crate) fn identify(&mut self, control: &str, now_ms: u64) -> Result<Value, RpcError> {
        let config = self.simulation.config();
        let stored = config.controls.get(control);
        let floor = stored.map_or(0.0, |stored| {
            f64::from(stored.params.minimum).max(
                stored
                    .calibration
                    .as_ref()
                    .map_or(0.0, |measured| f64::from(measured.start)),
            )
        });
        let sensors: Vec<String> = self.simulation.layout(self.layout)["sensors"]
            .as_array()
            .map(|sensors| {
                sensors
                    .iter()
                    .filter(|sensor| sensor["kind"] == "speed")
                    .filter_map(|sensor| sensor["id"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let output = super::bench::Output {
            id: control,
            place: self.simulation.output(control),
            held: self.simulation.bench_held(control, true),
            unproven: self.simulation.unproven_output(control),
            floor,
        };
        let busy = self
            .identification
            .as_ref()
            .map(|run| run.control.clone())
            .or_else(|| self.calibration.as_ref().map(|run| run.control.clone()))
            .or_else(|| self.proof.as_ref().map(|run| run.control.clone()));
        let (run, answer) = super::bench::identify(
            &output,
            self.address.scenario,
            busy.as_deref(),
            now_ms,
            &sensors,
        )?;
        self.identification = Some(run);
        self.told_step = None;
        Ok(answer)
    }

    /// `identify.cancel`: the run stopped, whoever started it, its end told.
    pub(crate) fn identify_cancel(&mut self) -> Value {
        let Some(run) = self.identification.take() else {
            return json!({ "cancelled": false });
        };
        self.simulation.bench = None;
        self.progress.push((
            "identify.progress",
            json!({ "control": run.control, "state": "aborted", "problem": "cancelled" }),
        ));
        json!({ "cancelled": true })
    }

    /// Moves the workbench on to `now_ms`: the duty of the step the run is
    /// at, its word told once a step, its end. The emergency rule ends it
    /// (`ipc.md`).
    pub(crate) fn advance(&mut self, now_ms: u64) {
        self.advance_calibration(now_ms);
        #[cfg(test)]
        if let Some((control, at)) = self.asked_proof.filter(|(_, at)| *at <= now_ms) {
            self.asked_proof = None;
            // Begun as the pictures press it, whoever may press it: the
            // window that may only operate starts it through the command
            // line run elevated, the same run (ADR-0262).
            if let Err(refused) = self.prove(control, None, at, true) {
                tracing::warn!(?refused, control, "a proof before a picture was refused");
            }
        }
        self.advance_proof(now_ms);
        let Some(run) = self.identification.clone() else {
            return;
        };
        match run.at(now_ms) {
            super::bench::Stand::Starting => {}
            super::bench::Stand::Running(..) if self.address.scenario.rule_holds() => {
                self.identification = None;
                self.simulation.bench = None;
                self.progress.push((
                    "identify.progress",
                    json!({ "control": run.control, "state": "aborted", "problem": "emergency" }),
                ));
            }
            super::bench::Stand::Running(step, duty) => {
                self.simulation.bench =
                    Some(super::simulation::Bench::measuring(&run.control, duty));
                if self.told_step != Some(step) {
                    self.told_step = Some(step);
                    self.progress.push((
                        "identify.progress",
                        json!({ "control": run.control, "state": "running", "duty": duty }),
                    ));
                }
            }
            super::bench::Stand::Done(done) => {
                self.identification = None;
                self.simulation.bench = None;
                self.progress.push(("identify.progress", done));
            }
        }
    }

    /// `calibration.start` at `now_ms`: the run put on the workbench, or
    /// refused as the service refuses it.
    pub(crate) fn calibrate(
        &mut self,
        control: &str,
        tachometer: Option<&str>,
        now_ms: u64,
    ) -> Result<Value, RpcError> {
        let config = self.simulation.config();
        let stored = config.controls.get(control).cloned();
        let output = super::bench::Output {
            id: control,
            place: self.simulation.output(control),
            held: self.simulation.bench_held(control, true),
            unproven: self.simulation.unproven_output(control),
            floor: 0.0,
        };
        let busy = self
            .calibration
            .as_ref()
            .map(|run| (run.control.clone(), true))
            .or_else(|| {
                self.identification
                    .as_ref()
                    .map(|run| (run.control.clone(), false))
            })
            .or_else(|| self.proof.as_ref().map(|run| (run.control.clone(), false)));
        let before = output.place.and_then(|(place, _)| {
            let (_, decided) = self.simulation.readings_at(self.until(now_ms));
            decided.get(place).and_then(|(duty, _)| *duty)
        });
        let (run, answer) = super::bench::calibrate(
            &output,
            stored.as_ref(),
            tachometer,
            self.address.scenario,
            busy.as_ref()
                .map(|(control, calibrating)| (control.as_str(), *calibrating)),
            before,
            now_ms,
        )?;
        self.calibration = Some(run);
        self.measured_step = None;
        Ok(answer)
    }

    /// `calibration.cancel`: the run stopped, whoever started it, its end
    /// told; nothing stored.
    pub(crate) fn calibration_cancel(&mut self) -> Value {
        let Some(run) = self.calibration.take() else {
            return json!({ "cancelled": false });
        };
        self.simulation.bench = None;
        self.progress.push((
            "calibration.progress",
            json!({ "control": run.control, "state": "aborted", "problem": "cancelled" }),
        ));
        json!({ "cancelled": true })
    }

    /// Moves a calibration on to `now_ms`: the duty of its step on the bench,
    /// its word told once a step, and at the end what it measured stored with
    /// the sensor it was measured by. The emergency rule ends it (`ipc.md`).
    fn advance_calibration(&mut self, now_ms: u64) {
        let Some(run) = self.calibration.clone() else {
            return;
        };
        match run.at(now_ms) {
            super::bench::Measuring::Starting => {}
            super::bench::Measuring::Running(..) if self.address.scenario.rule_holds() => {
                self.calibration = None;
                self.simulation.bench = None;
                self.progress.push((
                    "calibration.progress",
                    json!({ "control": run.control, "state": "aborted", "problem": "emergency" }),
                ));
            }
            super::bench::Measuring::Running(step, duty, rpm) => {
                self.simulation.bench =
                    Some(super::simulation::Bench::measuring(&run.control, duty));
                if self.measured_step != Some(step) {
                    self.measured_step = Some(step);
                    self.progress.push((
                        "calibration.progress",
                        json!({ "control": run.control, "state": "running", "duty": duty, "rpm": rpm }),
                    ));
                }
            }
            super::bench::Measuring::Done => {
                self.calibration = None;
                self.simulation.bench = None;
                let mut next = self.stored.clone();
                if !next["controls"].is_object() {
                    next["controls"] = json!({});
                }
                let entry = &mut next["controls"][run.control.as_str()];
                if !entry.is_object() {
                    *entry = json!({});
                }
                entry["calibration"] = run.result.clone();
                entry["paired_sensor"] = json!(run.tachometer);
                if let Err(refused) = self.store(next, now_ms) {
                    tracing::warn!(?refused, "the made-up service refused its own calibration");
                }
                self.progress.push((
                    "calibration.progress",
                    json!({ "control": run.control, "state": "done", "result": run.result }),
                ));
            }
        }
    }

    /// `proof.start` at `now_ms` (ADR-0173): the run put on the workbench, or
    /// refused as the service refuses it. The first run of what it proves - an
    /// output still marked - takes the right to manage (ADR-0262): refused
    /// without it, before anything else, as `unauthorized` naming `manage`;
    /// `manage` is the session's, or the elevated command line's
    /// (`MadeUpControl::prove`).
    pub(crate) fn prove(
        &mut self,
        control: &str,
        tachometer: Option<&str>,
        now_ms: u64,
        manage: bool,
    ) -> Result<Value, RpcError> {
        if !manage && self.simulation.unproven_output(control) {
            return Err(wants_manage());
        }
        let config = self.simulation.config();
        let stored = config.controls.get(control).cloned();
        let floor = stored.as_ref().map_or(0.0, |stored| {
            f64::from(stored.params.minimum).max(
                stored
                    .calibration
                    .as_ref()
                    .map_or(0.0, |measured| f64::from(measured.start)),
            )
        });
        let output = super::bench::Output {
            id: control,
            place: self.simulation.output(control),
            // A consent of the output's own is not asked by the proof run,
            // which is the way out (ADR-0252).
            held: self.simulation.bench_held(control, false),
            unproven: self.simulation.unproven_output(control),
            floor,
        };
        let busy = self
            .calibration
            .as_ref()
            .map(|run| (run.control.clone(), true))
            .or_else(|| {
                self.identification
                    .as_ref()
                    .map(|run| (run.control.clone(), false))
            })
            .or_else(|| self.proof.as_ref().map(|run| (run.control.clone(), false)));
        let until = self.until(now_ms);
        let (driving, why) = output
            .place
            .and_then(|(place, _)| {
                let (_, decided) = self.simulation.readings_at(until);
                decided.get(place).copied()
            })
            .unwrap_or((None, "hardware"));
        let own = self.simulation.layout(self.layout)["controls"]
            .as_array()
            .and_then(|controls| {
                controls
                    .iter()
                    .find(|each| each["id"] == control)
                    .and_then(|each| each["tachometer"].as_str().map(str::to_owned))
            });
        let (run, answer) = super::bench::prove(
            &output,
            &super::bench::Standing {
                stored: stored.as_ref(),
                tachometer: own.as_deref(),
                driving,
                why,
                second: moment(until),
            },
            tachometer,
            self.address.scenario,
            busy.as_ref()
                .map(|(control, calibrating)| (control.as_str(), *calibrating)),
            self.address.proof == super::address::ProofWord::Passes,
            now_ms,
        )?;
        self.proof = Some(run);
        self.proved_step = None;
        Ok(answer)
    }

    /// `proof.cancel` at `now_ms`: the run stopped, whoever started it, its
    /// end told with a record, as the service writes one for every run.
    pub(crate) fn proof_cancel(&mut self, now_ms: u64) -> Value {
        let Some(run) = self.proof.take() else {
            return json!({ "cancelled": false });
        };
        self.simulation.bench = None;
        self.progress
            .push(("proof.progress", run.ended(Some("cancelled"), now_ms)));
        json!({ "cancelled": true })
    }

    /// How the proof run ended, as the command line that follows it reads
    /// its last word (`prove.rs`): nothing while one is under way, else
    /// whether the last word of a run said it passed.
    pub(crate) fn proof_outcome(&self) -> Option<bool> {
        if self.proof.is_some() {
            return None;
        }
        Some(
            self.progress
                .iter()
                .rev()
                .find(|(method, word)| *method == "proof.progress" && word["state"] != "running")
                .is_some_and(|(_, word)| word["state"] == "done"),
        )
    }

    /// Asks for a proof run of `control` at `at_ms`, a moment still to
    /// come: begun by the first look at or after it, with the frame of that
    /// moment told already, as "Nachweis starten" pressed then begins it.
    #[cfg(test)]
    pub(crate) fn ask_proof(&mut self, control: &'static str, at_ms: u64) {
        self.asked_proof = Some((control, at_ms));
    }

    /// How often the outputs were listed anew since it opened: a proof that
    /// passed takes their marks.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the pictures read it; a connection is told instead"
        )
    )]
    pub(crate) fn relisted(&self) -> u64 {
        self.relisted
    }

    /// Moves a proof run on to `now_ms`: the output on the bench while it is
    /// driven and not before or after, its word told once a step, and at the
    /// end the mark lifted where it passed - the chip's, the card's model's
    /// or the USB device's - and the outputs listed anew. The emergency rule
    /// ends it.
    fn advance_proof(&mut self, now_ms: u64) {
        let Some(run) = self.proof.clone() else {
            return;
        };
        match run.at(now_ms) {
            super::bench::Proving::Starting => {}
            super::bench::Proving::Running(..) if self.address.scenario.rule_holds() => {
                self.proof = None;
                self.simulation.bench = None;
                self.progress
                    .push(("proof.progress", run.ended(Some("emergency"), now_ms)));
            }
            super::bench::Proving::Running(step, part, duty, rpm) => {
                self.simulation.bench = duty.map(|duty| super::simulation::Bench {
                    control: run.control.clone(),
                    duty,
                    reason: "proof",
                    follows: run.follows,
                });
                if self.proved_step != Some(step) {
                    self.proved_step = Some(step);
                    let mut word = json!({
                        "control": run.control,
                        "state": "running",
                        "part": part,
                        "rpm": number(round(rpm)),
                    });
                    if let Some(duty) = duty {
                        word["duty"] = number(duty);
                    }
                    self.progress.push(("proof.progress", word));
                }
            }
            super::bench::Proving::Done(word) => {
                self.proof = None;
                self.simulation.bench = None;
                if word["state"] == "done" {
                    if run.control.starts_with("hid/") {
                        self.simulation.prove_usb();
                    } else if run.control.starts_with("gpu/") {
                        self.simulation.prove_card();
                    } else {
                        self.simulation.prove();
                        self.chip_proven = true;
                    }
                    self.relisted += 1;
                    self.progress
                        .push(("sensors.layout_changed", json!({ "layout": self.layout })));
                }
                self.progress.push(("proof.progress", word));
            }
        }
    }

    /// What it told of the workbench after the first `heard` words.
    pub(crate) fn progress_since(&self, heard: usize) -> &[(&'static str, Value)] {
        self.progress.get(heard..).unwrap_or_default()
    }

    /// How many words of the workbench it has told.
    pub(crate) fn progress_told(&self) -> usize {
        self.progress.len()
    }

    /// The answer to `system.status` at `now_ms`: regulating, the emergency
    /// rule armed and moving nothing, and what the service's own process
    /// holds.
    pub(crate) fn status(&self, now_ms: u64) -> Value {
        let mut status = self.own_status(now_ms);
        super::another::status(&mut status, self.address.machine, now_ms);
        status
    }

    /// The status of the made-up machine itself at `now_ms`.
    fn own_status(&self, now_ms: u64) -> Value {
        let uptime = (whole_seconds(now_ms) - self.up_since).max(0);
        let scenario = self.address.scenario;
        // In the service's order (`holding` in
        // `crates/hwcockpitd/src/control.rs`): a release first, then a
        // machine with no output or none writable (`--mock-outputs=`), then
        // the rule without a source.
        let holding = if self.simulation.released {
            Some("released")
        } else {
            match self.address.outputs {
                OutputsWord::None => Some("no_control"),
                OutputsWord::ReadOnly => Some("no_writable_control"),
                // The data directory before the rule (`unarmed` in
                // `crates/hwcockpitd/src/control.rs`).
                OutputsWord::All if scenario == Scenario::Unsecured => {
                    Some("data_directory_unsafe")
                }
                // Then a state file that could not be read (ADR-0223, C;
                // `or_unreadable` there).
                OutputsWord::All if scenario == Scenario::Unreadable => Some("state_unreadable"),
                OutputsWord::All if scenario == Scenario::Unarmed => Some("emergency_unarmed"),
                // The rule without its source past its grace time (ADR-0223;
                // `lost.rs`).
                OutputsWord::All
                    if scenario == Scenario::SourceLost
                        && super::lost::handed_back_at(self.started, whole_seconds(now_ms)) =>
                {
                    Some("emergency_source_lost")
                }
                OutputsWord::All if self.simulation.regulates_nothing() => Some("nothing_assigned"),
                OutputsWord::All => None,
            }
        };
        // An emergency is the rule moving something (ADR-0139); the rule's
        // own state says `active` in both scenarios in which the processor
        // stands at its threshold, whatever is moved. The card's own rule
        // (ADR-0253) moves the same outputs, its own state named in
        // `emergency_devices` and the processor's left `armed`.
        let moved = if scenario.rule_holds() || scenario.card_rule_holds() {
            self.simulation.moved(self.until(now_ms))
        } else {
            0
        };
        let mut status = json!({
            "regulating": holding.is_none(),
            "emergency": moved > 0,
            "emergency_state": if scenario == Scenario::Unarmed {
                "unarmed"
            } else if scenario.rule_holds() {
                "active"
            } else if self.address.rule == RuleWord::Lost
                || (scenario == Scenario::SourceLost
                    && super::lost::without_source_at(self.started, whole_seconds(now_ms)))
            {
                // Its source lost, where the rule does not hold
                // (`--mock-rule=lost`, and for a minute round the start
                // under `--mock-scenario=source-lost`): a rule that has
                // taken hold is reading its sources.
                "source_lost"
            } else {
                "armed"
            },
            "emergency_controls": moved,
            "uptime_s": uptime,
            "cycles": uptime,
        });
        if let Some(holding) = holding {
            status["holding"] = json!(holding);
        }
        // The devices whose own rules hold, left out while none does
        // (`--mock-scenario=card-emergency`, `card_emergency.rs`).
        if scenario.card_rule_holds() {
            status["emergency_devices"] = json!([super::card_emergency::source()]);
        }
        // Every output at full on request (ADR-0223), said once it is done and
        // left out before.
        if self.simulation.all_full {
            status["all_full"] = json!(true);
        }
        // The alarms it holds, left out while there is none.
        if !self.alarms.is_empty() {
            status["alarms"] = json!(self.alarms);
        }
        if let Some(active) = &self.simulation.config().active_profile {
            status["active_profile"] = json!(active);
        }
        // The outputs that wait, each list left out while it is empty: for
        // their calibration and, the pump, for a consent of its own
        // (`--mock-writing=unproven`, ADR-0252), for consent to their chip's
        // takeover (`--mock-writing=ec`), for their device's proof. And the
        // outputs given up on after their writes kept failing
        // (`--mock-scenario=undriveable`, ADR-0223).
        for (key, list) in [
            ("unchecked", self.simulation.unchecked()),
            ("uncheckable", self.simulation.uncheckable()),
            ("awaiting_consent", self.simulation.awaiting()),
            ("unproven", self.simulation.unproven()),
            ("undriveable", self.simulation.undriveable.clone()),
        ] {
            if !list.is_empty() {
                status[key] = json!(list);
            }
        }
        // The curves' temperatures that stand still (ADR-0212), named under
        // `--mock-source=still` from the start.
        if self.address.source == SourceWord::Still {
            status["frozen"] = json!([super::machine::SYSTIN]);
        }
        // The file the service could not read (ADR-0062), named while it is
        // sealed (`--mock-config=sealed`).
        if self.too_new {
            // A file of a newer version (ADR-0231), with the way back.
            status["config_sealed"] = json!("too_new");
            status["config_too_new"] = json!({
                "found": 2,
                "known": 1,
                "kept": self.kept_before_the_change(),
                "kept_format": 1,
            });
        } else if self.sealed {
            // The code, as the service says it (`Sealed::code` in
            // `crates/hwcockpitd/src/settings.rs`); the reason's words go
            // with a refusal only.
            status["config_sealed"] = json!("unreadable");
        }
        // The board chip's bus held by another program (ADR-0083), under
        // `--mock-bus=held` from the start, under `stuck` from its moment.
        if self.bus_held(now_ms) {
            status["busy"] = json!([super::machine::LPC]);
        }
        // What the service's own process holds (ADR-0137); a service older
        // than the window is one from before it reported the figure, and
        // its status has no such field (`--mock-service=older`).
        if !self.older() {
            let since =
                moment(i64::try_from(now_ms).unwrap_or(i64::MAX)) / 1000.0 - moment(self.started);
            status["process_memory_bytes"] = number(service_held_at(since));
        }
        status
    }

    /// Which drive is on the SATA port (`--mock-drive=`, `drive.rs`).
    pub(crate) fn drive(&self) -> super::address::DriveWord {
        self.address.drive
    }

    /// How the wireless interface stands (`--mock-wifi=`).
    pub(crate) fn wifi(&self) -> super::address::WifiWord {
        self.address.wifi
    }

    /// Whether the scenario is `limited`, in which the SATA port's drive
    /// answered nothing (`drive_silent`).
    pub(crate) fn limited(&self) -> bool {
        self.address.scenario == Scenario::Limited
    }

    /// Whether it is a service older than the window
    /// (`--mock-service=older`).
    pub(crate) fn older(&self) -> bool {
        self.address.service == super::address::ServiceWord::Older
    }

    /// The service started anew at `now_ms`, after "Dienst starten" brought
    /// it back: it counts its running time from then, and says that it
    /// starts and that the session opened.
    pub(crate) fn restarted(&mut self, now_ms: u64) {
        self.up_since = whole_seconds(now_ms);
        self.log.extend(restarted_lines(
            now_ms,
            USER,
            &rights_said(self.address.rights),
        ));
    }

    /// The answer to `log.tail` at `now_ms`: the newest lines from `level`
    /// down, at most `limit`, oldest first.
    pub(crate) fn log_tail(&self, now_ms: u64, level: Option<&str>, limit: Option<u32>) -> Value {
        json!({ "entries": tail(&self.said(now_ms), level, limit) })
    }

    /// How many sensors the layout has, each with an hour on record.
    pub(crate) fn sensor_count(&self) -> usize {
        self.simulation.all_ids().len()
    }

    /// The last second there is a reading for.
    fn until(&self, now_ms: u64) -> i64 {
        self.latest
            .as_ref()
            .map_or(whole_seconds(now_ms) - 1, |(second, _)| *second)
    }

    /// The frame of the second `now_ms` falls in, if that second has none
    /// yet: the first is the second after the start, as the made-up service's
    /// clock first ticks on the next whole second. Steps the curves first, so
    /// the duties are the curves' at what they hold (ADR-0120).
    pub(crate) fn tick(&mut self, now_ms: u64) -> Option<(i64, &Value)> {
        let second = whole_seconds(now_ms);
        let last = self
            .latest
            .as_ref()
            .map_or(self.started, |(second, _)| *second);
        // Under `--mock-frames=stop` no frame from the stop's second on, the
        // connection standing.
        let stopped =
            self.address.frames == FramesWord::Stop && second >= self.started + FRAMES_STOP_AFTER_S;
        if second > last && !stopped {
            self.follow_the_rule(now_ms);
            self.follow_the_bus(now_ms);
            self.follow_the_source(now_ms);
            self.frame_of(second);
        }
        self.latest.as_ref().map(|(second, frame)| (*second, frame))
    }

    /// The frame of the second `now_ms` falls in at once, should there be
    /// none yet - the start's own second too: the frame a slow start's
    /// session brings with it, for the second it is in. Then as
    /// [`MadeUp::tick`].
    pub(crate) fn tick_at_once(&mut self, now_ms: u64) -> Option<(i64, &Value)> {
        if self.latest.is_none() {
            self.frame_of(whole_seconds(now_ms));
        }
        self.tick(now_ms)
    }

    /// Makes the frame of a second, the curves stepped first.
    fn frame_of(&mut self, second: i64) {
        self.seq += 1;
        self.simulation.step(second);
        let (s, c) = self.simulation.readings_at(second);
        let mut frame = json!({
            "seq": self.seq,
            "t": second * 1000,
            "layout": self.layout,
            "s": s.iter().copied().map(maybe).collect::<Vec<_>>(),
            "c": c
                .iter()
                .map(|(duty, reason)| json!([maybe(*duty), reason]))
                .collect::<Vec<_>>(),
        });
        if let Some(q) = self.simulation.qualities_at(&s) {
            frame["q"] = q;
        }
        if let Some(h) = self.simulation.held_at(second, &c) {
            frame["h"] = h;
        }
        // The places the machine `--mock-machine=` does not have taken out,
        // as its layout lost them (`another.rs`).
        super::another::framed(&mut frame, &self.simulation.all_ids(), self.address.machine);
        self.latest = Some((second, frame));
    }

    /// The answer to `sensors.history` at `now_ms` (`history_of` in
    /// `simulation.rs`): the hour up to the last frame, for the first 32
    /// identifiers - the service's own limit - and, where the request names
    /// them, only the moments from `from` to `to` (milliseconds), which the
    /// bridge pins its later batches to.
    pub(crate) fn history(
        &self,
        now_ms: u64,
        ids: &[String],
        from: Option<u64>,
        to: Option<u64>,
    ) -> Value {
        // What one request may name (`MAX_HISTORY_IDS` in `hwcockpitd`).
        const AT_MOST: usize = 32;
        let until = self.until(now_ms);
        let last = until.min(to.map_or(i64::MAX, whole_seconds));
        // Never more than the readings kept - an hour, or twenty minutes
        // under `--mock-history=minutes` - wherever `from` lies.
        let fine = self.simulation.tiers().fine();
        let first = from
            .map_or(until - fine + 1, |from| {
                i64::try_from(from.div_ceil(1000)).unwrap_or(i64::MAX)
            })
            .max(last - fine + 1);
        let ids = &ids[..ids.len().min(AT_MOST)];
        let mut history = self.simulation.history_between(first, last, ids);
        super::another::recorded(&mut history, self.address.machine);
        history
    }

    /// The whole hour of every sensor, as the made-up service sends it once
    /// the window has its snapshot.
    #[cfg(test)]
    pub(crate) fn hour(&self, now_ms: u64) -> Value {
        let until = self.until(now_ms);
        let fine = self.simulation.tiers().fine();
        let mut history =
            self.simulation
                .history_between(until - fine + 1, until, &self.simulation.all_ids());
        super::another::recorded(&mut history, self.address.machine);
        history
    }
}

/// The outputs a process outside HardwareCockpit wrote to as the scenario starts
/// (ADR-0065): the rear case fan in `limited`, and in `unreturned` the same
/// with its hand-back after the write refused, so that it is left with that
/// process (ADR-0272, `unreturned.rs`).
fn written_by_another(simulation: &mut Simulation, scenario: Scenario) {
    if matches!(scenario, Scenario::Limited | Scenario::Unreturned) {
        simulation.foreign.push(output_id(2));
    }
    if scenario == Scenario::Unreturned {
        simulation.unreturned.push(super::unreturned::output());
    }
}

/// Milliseconds as whole seconds since the epoch.
fn whole_seconds(ms: u64) -> i64 {
    i64::try_from(ms / 1000).unwrap_or(i64::MAX)
}

/// The alarms a scenario starts with (ADR-0105): under `emergency` the
/// rule's, unacknowledged since fifty seconds before the start; under
/// `limited` the foreign writer of the rear case fan, and a sensor that
/// failed three minutes before and has come back since - cleared, and still
/// waiting for somebody to have seen it; and the alarm of each scenario of
/// one trouble at its moment.
fn first_alarms(address: Address, started: i64) -> Vec<Value> {
    let scenario = address.scenario;
    let now = started * 1000;
    match scenario {
        Scenario::Emergency => vec![json!({
            "id": 1, "code": "emergency", "priority": "high",
            "state": "active_unacknowledged", "since": now - 50_000,
        })],
        Scenario::Limited => vec![
            json!({
                "id": 1, "code": "sensor_failed", "priority": "medium",
                "state": "cleared_unacknowledged", "since": now - 180_000,
                "cleared": now - 120_000, "source": output_id(1), "held_s": 10,
            }),
            json!({
                "id": 2, "code": "foreign_writer", "priority": "medium",
                "state": "active_unacknowledged", "since": now - 300_000,
                "source": output_id(2),
            }),
        ],
        // The state file that could not be read, from the first pass and for
        // the run (ADR-0223; `looks` in `crates/hwcockpitd/src/alarms.rs`).
        Scenario::Unreadable => vec![json!({
            "id": 1, "code": "state_unreadable", "priority": "high",
            "state": "active_unacknowledged", "since": now - 60_000,
        })],
        // The output given up on (ADR-0223) - carrying `unreached` where
        // nothing confirmed its hand-back -, and the rule's lost source (B2),
        // each from its moment.
        Scenario::Undriveable => vec![super::given_up::alarm(1, started, false)],
        Scenario::Unreached => vec![super::given_up::alarm(1, started, true)],
        Scenario::SourceLost => vec![super::lost::alarm(
            1,
            super::machine::cpu_sensor(address.cpu),
            started,
        )],
        // The output left with another program (ADR-0272), and the card's
        // own rule (ADR-0253), each from its moment.
        Scenario::Unreturned => vec![super::unreturned::alarm(1, started)],
        Scenario::CardEmergency => vec![super::card_emergency::alarm(1, started)],
        Scenario::Normal
        | Scenario::Offline
        | Scenario::Throttling
        | Scenario::Unarmed
        | Scenario::Unsecured => Vec::new(),
    }
}

/// A figure that wanders: `around` megabytes, `by` to either side, once round
/// every `period` seconds, in whole pages.
fn wandering(around: f64, by: f64, period: f64, seconds: f64) -> f64 {
    // A mebibyte, and a page.
    const MIB: f64 = 1_048_576.0;
    const PAGE: f64 = 4096.0;
    let megabytes = around + by * ((2.0 * std::f64::consts::PI * seconds) / period).sin();
    round((megabytes * MIB) / PAGE) * PAGE
}

/// What the service's own process holds, `seconds` into the mock
/// (`service_held_at`): round 11.6 MiB, wandering by 0.4 over 53 s.
fn service_held_at(seconds: f64) -> f64 {
    wandering(11.6, 0.4, 53.0, seconds)
}

/// What the made-up window's process holds, `seconds` into the mock - the
/// made-up answer to `Control::memory_held` (`standing.rs`): from 9.6 MiB,
/// wandering by 0.9 over 40 s, so that its figure gains and loses a digit
/// while the info page is looked at. The engine's figure is not made: the
/// egui window draws itself in its own process.
pub(crate) fn window_held_at(seconds: f64) -> f64 {
    wandering(9.6, 0.9, 40.0, seconds)
}

/// A notice about a program's approval at `now_ms`, as the service writes
/// it (`crates/hwcockpitd/src/ipc/handlers/external.rs`).
fn consent_line(now_ms: u64, code: &str, message: &str, fields: String) -> LogEntry {
    LogEntry {
        at: now_ms,
        level: "info".to_owned(),
        target: "hwcockpitd::external".to_owned(),
        message: message.to_owned(),
        code: Some(code.to_owned()),
        fields,
    }
}

/// The refusal for want of the right to manage, as the service sends it
/// for a new consent or a first proof run (`unauthorized` in
/// `crates/hwcockpitd/src/ipc/rights.rs`, ADR-0262).
fn wants_manage() -> RpcError {
    RpcError::with_data(
        error_code::UNAUTHORIZED,
        "unauthorized",
        json!({ "required": "manage" }),
    )
}

/// Whether a document takes a floor away from an output that `stored` holds, as
/// the service judges it (`ManageOnly::lowered` in
/// `crates/hwcockpitd/src/ipc/handlers/config.rs`, ADR-0225, ADR-0251): the
/// role "pump" gone, `pump_ruled_out` said, standing still allowed where it was
/// not, or the floor itself lowered - judged per output by the one judgement
/// the service and the window read too, `hwcockpit_config::takes_a_floor_away`.
fn takes_a_floor_away(stored: &Value, asked: &Value) -> bool {
    use hwcockpit_config::ControlConfig;
    use std::collections::BTreeMap;
    let entries = |document: &Value| {
        serde_json::from_value::<BTreeMap<String, ControlConfig>>(document["controls"].clone())
            .unwrap_or_default()
    };
    let (now, then) = (entries(stored), entries(asked));
    now.keys()
        .chain(then.keys())
        .any(|id| hwcockpit_config::takes_a_floor_away(now.get(id), then.get(id)))
}

#[cfg(test)]
mod tests {
    //! What the made-up service stores and what its scenarios say.

    use super::*;
    use crate::mock::address::{OutputsWord, Scenario};
    use crate::words::Speech;

    const AT: u64 = 1_791_788_760_000;

    fn made_up(address: Address) -> MadeUp {
        MadeUp::keeping(AT, &*Speech::default(), address).expect("the made-up service")
    }

    /// The saved copies and putting one back: one copy per change and the
    /// oldest damaged; a copy put back moves the revision on and names the
    /// file set aside; the damaged one and one not listed are refused.
    #[test]
    fn the_saved_copies_are_listed_and_put_back() {
        let mut service = made_up(Address::default());
        let listed = service.backups();
        let copies = listed["backups"].as_array().expect("a list");
        assert_eq!(copies.len(), 6);
        let started = u64::try_from(service.started()).expect("after 1970");
        assert_eq!(copies[0]["taken"], started - 40 * 60);
        assert_eq!(copies[0]["revision"], service.revision() - 1);
        assert_eq!(copies[1]["taken"], started - 40 * 60 - 26 * 3600 - 731);
        assert!(copies[5].get("revision").is_none());
        let newest = copies[0]["taken"].as_u64().expect("a second");
        let damaged = copies[5]["taken"].as_u64().expect("a second");
        let before = service.revision();
        let restored = service.restore(newest, AT).expect("put back");
        assert_eq!(restored["revision"], before + 1);
        assert_eq!(
            restored["set_aside"],
            format!("config.json.broken-{}", AT / 1000)
        );
        let refused = service.restore(damaged, AT).expect_err("damaged");
        assert_eq!(refused.message, "validation_failed");
        let refused = service.restore(1, AT).expect_err("not listed");
        assert_eq!(refused.message, "not_found");
    }

    /// The import: on the revision it was read at, an object stored as it
    /// came, anything else refused.
    #[test]
    fn a_file_is_imported_on_the_revision_it_was_read_at() {
        let mut service = made_up(Address::default());
        let stored = service.config();
        let revision = service.revision();
        let mut document = stored["config"].clone();
        document["active_profile"] = json!("leistung");
        let refused = service
            .import(revision - 1, document.clone(), AT)
            .expect_err("somebody stored first");
        assert_eq!(refused.message, "conflict");
        let refused = service
            .import(revision, json!("no configuration"), AT)
            .expect_err("not an object");
        assert_eq!(refused.message, "validation_failed");
        let imported = service.import(revision, document, AT).expect("imported");
        assert_eq!(imported["revision"], revision + 1);
        assert_eq!(service.config()["config"]["active_profile"], "leistung");
    }

    #[test]
    fn a_profile_put_in_force_is_stored_with_a_revision_of_its_own() {
        let mut service = made_up(Address::default());
        let before = service.revision();
        let answer = service.activate("ausgewogen", AT).expect("activated");
        assert_eq!(answer["profile"], "ausgewogen");
        assert_eq!(answer["revision"], before + 1);
        assert_eq!(service.config()["config"]["active_profile"], "ausgewogen");
        let refused = service
            .activate("nirgends", AT)
            .expect_err("no such profile");
        assert_eq!(refused.message, "not_found");
    }

    #[test]
    fn a_configuration_is_stored_on_the_revision_it_was_read_at() {
        let mut service = made_up(Address::default());
        let read = service.config();
        let base = read["revision"].as_u64().expect("a revision");
        let mut config = read["config"].clone();
        config["sensors"]["overview"] = serde_json::json!(["lpc/nct6779d/temp/1"]);
        let stored = service
            .put(base, config.clone(), false, AT)
            .expect("stored");
        assert_eq!(stored["revision"], base + 1);
        assert_eq!(
            service.config()["config"]["sensors"]["overview"],
            serde_json::json!(["lpc/nct6779d/temp/1"])
        );
        let late = service
            .put(base, config, false, AT)
            .expect_err("somebody stored in between");
        assert_eq!(late.message, "conflict");
    }

    /// ADR-0225 and ADR-0251, as the service judges them: allowing the
    /// processor's fan to stand still, saying no pump hangs on a port, or
    /// lowering the pump's minimum is refused without "Verwalten" and stored
    /// with it; forbidding standing still again and raising the minimum are not
    /// refused.
    #[test]
    fn taking_a_floor_away_takes_the_right_to_manage() {
        let changes: [fn(&mut Value); 3] = [
            |config| config["controls"][output_id(0)]["zero_rpm_allowed"] = json!(true),
            |config| config["controls"][output_id(4)]["pump_ruled_out"] = json!(true),
            |config| config["controls"][output_id(3)]["params"]["minimum"] = json!(40),
        ];
        for change in changes {
            let mut service = made_up(Address::default());
            let base = service.revision();
            let mut config = service.config()["config"].clone();
            change(&mut config);
            let refused = service
                .put(base, config.clone(), false, AT)
                .expect_err("without the right");
            assert_eq!(refused.message, "unauthorized");
            assert_eq!(refused.data.expect("data")["required"], "manage");

            let mut service = made_up(Address {
                rights: RightsWord::Manage,
                ..Address::default()
            });
            service.put(base, config, false, AT).expect("stored");
        }

        let mut service = made_up(Address::default());
        let base = service.revision();
        let mut config = service.config()["config"].clone();
        config["controls"][output_id(1)]["zero_rpm_allowed"] = json!(false);
        config["controls"][output_id(3)]["params"]["minimum"] = json!(70);
        service
            .put(base, config, false, AT)
            .expect("forbidding and raising are operating");
    }

    /// ADR-0263: a change of the command line's `floor`, run elevated, is
    /// stored as the command line stores it whatever the window's rights -
    /// the one field of the output's entry, the rest of it as it stood, the
    /// revision moved on -; a change the entry holds already stores
    /// nothing, and an output the layout does not have is refused.
    #[test]
    fn a_floor_s_change_is_stored_as_the_command_line_stores_it() {
        use hwcockpit_config::FloorChange;

        let mut service = made_up(Address::default());
        let base = service.revision();
        let before = service.config()["config"]["controls"][output_id(3)].clone();
        service
            .change_floor(&output_id(3), FloorChange::PumpOff, AT)
            .expect("stored");
        assert_eq!(service.revision(), base + 1);
        let entry = |value: Value| -> hwcockpit_config::ControlConfig {
            serde_json::from_value(value).expect("an entry")
        };
        let mut expected = entry(before);
        expected.role = None;
        assert_eq!(
            entry(service.config()["config"]["controls"][output_id(3)].clone()),
            expected
        );

        service
            .change_floor(&output_id(0), FloorChange::MayStand, AT)
            .expect("stored");
        assert_eq!(service.revision(), base + 2);
        assert_eq!(
            service.config()["config"]["controls"][output_id(0)]["zero_rpm_allowed"],
            true
        );
        service
            .change_floor(&output_id(0), FloorChange::MayStand, AT)
            .expect("held already");
        assert_eq!(service.revision(), base + 2, "nothing stored");

        assert_eq!(
            service.change_floor("lpc/none/control/9", FloorChange::NoPump, AT),
            Err(crate::bridge::FailureCode::NotFound)
        );
        assert_eq!(service.revision(), base + 2);
    }

    /// `config.put` for the settings page: what only "Verwalten" may
    /// change is refused without it, thresholds outside their bounds are
    /// refused with them, and thresholds that fit are stored, said in the log
    /// and described as the rule that runs.
    #[test]
    fn the_thresholds_and_the_accounts_take_the_right_to_manage() {
        let mut service = made_up(Address::default());
        let base = service.revision();
        let mut config = service.config()["config"].clone();
        config["safety"] = serde_json::json!({
            "emergency": { "enter_celsius": 98, "exit_below_kelvin": 12, "hold_s": 20 }
        });
        let refused = service
            .put(base, config.clone(), false, AT)
            .expect_err("without the right");
        assert_eq!(refused.message, "unauthorized");
        let mut accounts = service.config()["config"].clone();
        accounts["security"] = serde_json::json!({ "operators": ["S-1-5-32-545"] });
        let refused = service
            .put(base, accounts.clone(), false, AT)
            .expect_err("without the right");
        assert_eq!(refused.message, "unauthorized");

        let mut service = made_up(Address {
            rights: RightsWord::Manage,
            ..Address::default()
        });
        assert_eq!(
            service.hello()["rights"],
            serde_json::json!(["read", "operate", "manage"])
        );
        let mut wrong = config.clone();
        wrong["safety"]["emergency"]["enter_celsius"] = serde_json::json!(130);
        let refused = service
            .put(base, wrong, false, AT)
            .expect_err("outside the bounds");
        assert_eq!(refused.message, "validation_failed");
        service.put(base, config, false, AT).expect("stored");
        let rule = &service.info(AT)["emergency"];
        assert_eq!(rule["basis"], "set");
        assert_eq!(rule["exit_celsius"], 86.0);
        let said = service.log_tail(AT, Some("warn"), None);
        assert!(
            said.to_string()
                .contains(r#"from=\"auto\" to=\"98/12/20\""#),
            "{said}"
        );
        service
            .put(service.revision(), accounts, false, AT)
            .expect("stored");
    }

    /// A stored configuration with a new custom sensor is a new layout, which
    /// lists it after the machine's sensors and which the next frame names; a
    /// changed curve leaves the layout as it was.
    #[test]
    fn a_new_custom_sensor_is_a_new_layout() {
        let mut service = made_up(Address::default());
        let read = service.config();
        let base = read["revision"].as_u64().expect("a revision");
        let mut config = read["config"].clone();
        config["curves"][0]["name"] = serde_json::json!("Anders");
        service.put(base, config.clone(), true, AT).expect("stored");
        assert_eq!(service.layout()["layout"], LAYOUT);
        config["sensors"]["custom"]
            .as_array_mut()
            .expect("the custom sensors")
            .push(serde_json::json!({
                "type": "time_average", "id": "custom/zeitmittel", "name": "Zeitmittel",
                "sensor": "cpu/0/temp/package", "window_s": 10
            }));
        service.put(base + 1, config, true, AT).expect("stored");
        let layout = service.layout();
        assert_eq!(layout["layout"], LAYOUT + 1);
        let sensors = layout["sensors"].as_array().expect("sensors");
        assert_eq!(
            sensors.last().map(|sensor| sensor["id"].clone()),
            Some(serde_json::json!("custom/zeitmittel"))
        );
        let (_, frame) = service.tick(AT + 2_000).expect("a frame");
        assert_eq!(frame["layout"], LAYOUT + 1);
        assert_eq!(frame["s"].as_array().map(Vec::len), Some(sensors.len()));
    }
    /// The rule's lost source where the rule does not hold, the bus held, and
    /// the frames stopped after the first second; and acknowledging: an
    /// active alarm acknowledged stays, said once.
    #[test]
    fn the_bands_switches_and_the_acknowledgement_are_the_mock_s() {
        let at = AT + 5_000;
        let lost = made_up(Address {
            rule: RuleWord::Lost,
            ..Address::default()
        });
        assert_eq!(lost.status(at)["emergency_state"], "source_lost");
        let holds = made_up(Address {
            rule: RuleWord::Lost,
            scenario: Scenario::Emergency,
            ..Address::default()
        });
        assert_eq!(holds.status(at)["emergency_state"], "active");
        let held = made_up(Address {
            bus: BusWord::Held,
            ..Address::default()
        });
        assert_eq!(
            held.status(at)["busy"],
            serde_json::json!([super::super::machine::LPC])
        );
        assert_eq!(made_up(Address::default()).status(at).get("busy"), None);

        let mut stopped = made_up(Address {
            frames: FramesWord::Stop,
            ..Address::default()
        });
        let first = stopped.tick(AT + 1_000).map(|(second, _)| second);
        assert!(first.is_some());
        for later in 2..8 {
            assert_eq!(
                stopped.tick(AT + later * 1_000).map(|(second, _)| second),
                first
            );
        }

        let mut emergency = made_up(Address {
            scenario: Scenario::Emergency,
            ..Address::default()
        });
        assert_eq!(
            emergency.acknowledge(&[1], false),
            serde_json::json!({ "acknowledged": [1] })
        );
        assert_eq!(
            emergency.status(at)["alarms"][0]["state"],
            "active_acknowledged"
        );
        assert_eq!(
            emergency.acknowledge(&[], true),
            serde_json::json!({ "acknowledged": [] })
        );
    }

    /// What asking, allowing, refusing and taking back do to the made-up
    /// service (ADR-0214): nothing asked without
    /// `--mock-external=asks`; asked a few seconds in and listed as waiting;
    /// allowed, its three sensors join the layout; taken back, they leave;
    /// refused, it is gone and brings none; and a decision about a program
    /// it does not know is refused.
    #[test]
    fn a_program_asks_is_allowed_taken_back_or_refused() {
        use super::super::external::{ASKS_AFTER_MS, PROGRAM_ID};
        let sensors = |made: &MadeUp| {
            made.layout()["sensors"].as_array().map_or(0, |sensors| {
                sensors
                    .iter()
                    .filter(|sensor| {
                        sensor["id"]
                            .as_str()
                            .is_some_and(|id| id.starts_with("ext/wasser-bruecke/"))
                    })
                    .count()
            })
        };
        let plain = made_up(Address::default());
        assert_eq!(plain.consents_asked(AT + 60_000), 0);
        assert_eq!(
            plain.consents(AT + 60_000)["pending"],
            serde_json::json!([])
        );

        let asking = Address {
            external: super::super::address::ExternalWord::Asks,
            ..Address::default()
        };
        let mut allowed = made_up(asking);
        assert_eq!(allowed.consents_asked(AT + ASKS_AFTER_MS - 1), 0);
        let asked = AT + ASKS_AFTER_MS;
        assert_eq!(allowed.consents_asked(asked), 1);
        assert_eq!(allowed.consents(asked)["pending"][0]["id"], PROGRAM_ID);
        let answer = allowed
            .decide(PROGRAM_ID, true, false, asked)
            .expect("allowed");
        assert_eq!(answer["granted"], true);
        assert_eq!(allowed.consents(asked)["pending"], serde_json::json!([]));
        assert_eq!(allowed.consents(asked)["granted"][0]["id"], PROGRAM_ID);
        assert_eq!(sensors(&allowed), 3);
        // Taken back on the settings page: its sensors leave.
        let answer = allowed
            .decide(PROGRAM_ID, false, true, asked + 1000)
            .expect("taken back");
        assert_eq!(answer["granted"], false);
        assert_eq!(sensors(&allowed), 0);
        assert_eq!(allowed.consents(asked)["granted"], serde_json::json!([]));

        let mut refused = made_up(asking);
        refused
            .decide(PROGRAM_ID, false, false, asked)
            .expect("refused");
        assert_eq!(refused.consents(asked)["pending"], serde_json::json!([]));
        assert_eq!(sensors(&refused), 0);
        assert!(refused.decide("somebody-else", true, false, asked).is_err());
    }

    /// ADR-0270, by the service's rules: "Ablehnen" with nothing waiting -
    /// the request left while the question stood - is `not_found` and takes
    /// nothing back, the approval and its sensors stay; "Zulassen" then is
    /// answered as allowed; `revoke` takes the approval back and a request
    /// still waiting with it in one call; a program only waiting has its
    /// request refused by `revoke`; and `allow` beside `revoke` is refused.
    #[test]
    fn a_decision_on_a_request_that_left_changes_nothing_and_revoke_takes_back() {
        use super::super::external::{ASKS_AFTER_MS, PROGRAM_ID};
        let asking = Address {
            external: super::super::address::ExternalWord::Asks,
            ..Address::default()
        };
        let asked = AT + ASKS_AFTER_MS;
        let notices = |made: &MadeUp| {
            made.log
                .iter()
                .filter_map(|line| line.code.clone())
                .filter(|code| code.starts_with("external_"))
                .collect::<Vec<_>>()
        };

        let mut allowed = made_up(asking);
        allowed
            .decide(PROGRAM_ID, true, false, asked)
            .expect("allowed");
        let revision = allowed.revision;
        let lines = notices(&allowed);
        let refused = allowed
            .decide(PROGRAM_ID, false, false, asked + 1000)
            .expect_err("nothing waits");
        assert_eq!(
            (refused.code, refused.message.as_str()),
            (error_code::NOT_FOUND, "not_found")
        );
        assert_eq!(allowed.revision, revision, "nothing stored");
        assert_eq!(allowed.consents(asked)["granted"][0]["id"], PROGRAM_ID);
        assert_eq!(
            allowed.layout()["sensors"]
                .as_array()
                .map_or(0, |sensors| sensors
                    .iter()
                    .filter(|sensor| sensor["id"]
                        .as_str()
                        .is_some_and(|id| id.starts_with("ext/wasser-bruecke/")))
                    .count()),
            3,
            "the sensors stay"
        );
        assert_eq!(notices(&allowed), lines, "no notice");
        let answer = allowed
            .decide(PROGRAM_ID, true, false, asked + 1000)
            .expect("as allowed");
        assert_eq!(
            answer,
            serde_json::json!({ "id": PROGRAM_ID, "granted": true, "revision": revision })
        );
        assert!(
            allowed
                .decide(PROGRAM_ID, true, true, asked + 1000)
                .is_err_and(|refused| refused.message == "invalid_params")
        );
        assert_eq!(allowed.revision, revision);

        // A program only waiting: `revoke` refuses its request and stores
        // nothing; then it is neither allowed nor waiting.
        let mut waiting = made_up(asking);
        let revision = waiting.revision;
        let answer = waiting
            .decide(PROGRAM_ID, false, true, asked)
            .expect("refused");
        assert_eq!(
            answer,
            serde_json::json!({ "id": PROGRAM_ID, "granted": false, "revision": revision })
        );
        assert_eq!(waiting.consents(asked)["pending"], serde_json::json!([]));
        assert_eq!(
            notices(&waiting).last().map(String::as_str),
            Some("external_declined")
        );
        assert!(
            waiting
                .decide(PROGRAM_ID, false, true, asked)
                .is_err_and(|refused| refused.code == error_code::NOT_FOUND)
        );
    }

    /// Handing everything to the BIOS: the emergency's alarm clears,
    /// `emergency_off` ends it and the rule's notice with nothing to move
    /// begins the quiet stretch; and an output regulated again while the rule
    /// holds is an emergency from that second, its alarm active again under
    /// its number.
    #[test]
    fn handing_everything_to_the_bios_ends_the_emergency_and_taking_it_back_begins_one() {
        let mut emergency = made_up(Address {
            scenario: Scenario::Emergency,
            ..Address::default()
        });
        let _ = emergency.tick(AT + 5_000);
        let lines = emergency.log.len();
        emergency.release(true);
        let _ = emergency.tick(AT + 6_000);
        let _ = emergency.tick(AT + 7_000);
        let status = emergency.status(AT + 7_000);
        assert_eq!(status["emergency"], false);
        assert_eq!(status["alarms"][0]["state"], "cleared_unacknowledged");
        assert_eq!(status["alarms"][0]["id"], 1);
        let said: Vec<(&str, &str)> = emergency.log[lines..]
            .iter()
            .map(|line| (line.code.as_deref().unwrap_or(""), line.fields.as_str()))
            .collect();
        assert_eq!(
            said,
            [("emergency_off", ""), ("emergency_on", "controls=0")]
        );
        // Looked at again with nothing changed: nothing more is said.
        emergency.follow_the_rule(AT + 7_500);
        assert_eq!(emergency.log.len(), lines + 2);
        // Regulated again: the same alarm active again.
        emergency.release(false);
        let _ = emergency.tick(AT + 8_000);
        let _ = emergency.tick(AT + 9_000);
        let status = emergency.status(AT + 9_000);
        assert_eq!(status["emergency"], true);
        assert_eq!(status["alarms"][0]["id"], 1);
        assert_eq!(status["alarms"][0]["state"], "active_unacknowledged");
        assert_eq!(
            emergency.log[lines + 2..]
                .iter()
                .map(|line| line.code.as_deref().unwrap_or(""))
                .collect::<Vec<_>>(),
            ["emergency_off", "emergency_on"]
        );

        // Under `throttling` nothing is moved and there is no alarm, until
        // the outputs are taken back: a new alarm, under the next number.
        let mut throttling = made_up(Address {
            scenario: Scenario::Throttling,
            ..Address::default()
        });
        let _ = throttling.tick(AT + 5_000);
        assert_eq!(throttling.status(AT + 5_000).get("alarms"), None);
        throttling.release(false);
        let _ = throttling.tick(AT + 6_000);
        let _ = throttling.tick(AT + 7_000);
        let status = throttling.status(AT + 7_000);
        assert_eq!(status["alarms"][0]["id"], 1);
        assert_eq!(status["alarms"][0]["code"], "emergency");

        // And the scenario `normal` says nothing of the rule at all.
        let mut normal = made_up(Address::default());
        let lines = normal.log.len();
        normal.release(true);
        let _ = normal.tick(AT + 5_000);
        normal.follow_the_rule(AT + 6_000);
        assert_eq!(normal.log.len(), lines);
        assert_eq!(normal.status(AT + 6_000).get("alarms"), None);
    }

    /// The hand-over is answered as the service answers it, so that the
    /// tray's menu, which reads the answer by its type, hears it done
    /// (`tray::call_handover`, ADR-0244).
    #[test]
    fn the_hand_over_is_answered_as_the_service_answers_it() {
        use hwcockpit_ipc::methods::{ControlsReleaseAll, ControlsResume};
        let mut service = made_up(Address::default());
        let released = crate::requests::answer_of::<ControlsReleaseAll>(&Ok(service.release(true)))
            .expect("read as the protocol's answer");
        assert!(released.released);
        let resumed = crate::requests::answer_of::<ControlsResume>(&Ok(service.release(false)))
            .expect("read as the protocol's answer");
        assert!(!resumed.released);
    }

    /// No emergency in `limited`, where the rule does not hold, and a proof
    /// refused for an output another program writes to - with the alarms,
    /// the lines and the drives `limited` starts with.
    #[test]
    fn the_limited_scenario_starts_with_its_trouble_and_no_emergency() {
        let at = AT + 5_000;
        let mut limited = made_up(Address {
            scenario: Scenario::Limited,
            ..Address::default()
        });
        let _ = limited.tick(at);
        let status = limited.status(at);
        assert_eq!(status["emergency"], false);
        assert_eq!(status["emergency_controls"], 0);
        assert_ne!(status["emergency_state"], "active");
        // The failed sensor that came back, and the foreign writer.
        let alarms: Vec<(Value, Value, Value)> = status["alarms"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|alarm| {
                (
                    alarm["code"].clone(),
                    alarm["state"].clone(),
                    alarm["source"].clone(),
                )
            })
            .collect();
        assert_eq!(
            alarms,
            [
                (
                    json!("sensor_failed"),
                    json!("cleared_unacknowledged"),
                    json!(output_id(1))
                ),
                (
                    json!("foreign_writer"),
                    json!("active_unacknowledged"),
                    json!(output_id(2))
                ),
            ]
        );
        // The frame: the front case fan blind, the rear one taken.
        let (_, frame) = limited.tick(at).expect("a frame");
        assert_eq!(frame["c"][1], json!([null, "blind"]));
        assert_eq!(frame["c"][2], json!([null, "foreign"]));
        assert!(
            frame["q"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|entry| entry["state"] == "stale")
        );
        // What it said of it, oldest first.
        let codes: Vec<String> = limited.log_tail(at, Some("info"), Some(500))["entries"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| entry["code"].as_str().map(str::to_owned))
            .collect();
        let foreign = codes.iter().position(|code| code == "foreign_write");
        let failed = codes.iter().position(|code| code == "sensor_failed");
        let back = codes.iter().position(|code| code == "sensor_back");
        assert!(foreign.is_some() && foreign < failed && failed < back);
        // A proof run on the output another program writes to is refused.
        let refused = limited
            .prove(&output_id(2), None, at, true)
            .expect_err("refused");
        assert_eq!(refused.message, "unsupported");
        assert_eq!(
            refused.data,
            Some(json!({ "control": output_id(2), "reason": "foreign" }))
        );
        // Taken back, its alarm is over and the output follows its profile.
        let _ = limited.reclaim(&[output_id(2)], at);
        assert_eq!(limited.simulation.foreign, Vec::<String>::new());
        // The normal scenario says nothing of it.
        let normal = made_up(Address::default());
        assert!(normal.status(at).get("alarms").is_none());
        assert_eq!(normal.simulation.foreign, Vec::<String>::new());
    }

    #[test]
    fn the_scenarios_say_what_the_rule_and_the_loop_are_doing() {
        let at = AT + 5_000;
        let mut emergency = made_up(Address {
            scenario: Scenario::Emergency,
            ..Address::default()
        });
        let _ = emergency.tick(at);
        let status = emergency.status(at);
        assert_eq!(status["emergency"], true);
        assert_eq!(status["emergency_state"], "active");
        assert_eq!(status["emergency_controls"], 4);
        assert_eq!(status["alarms"][0]["code"], "emergency");

        let throttling = made_up(Address {
            scenario: Scenario::Throttling,
            ..Address::default()
        });
        let status = throttling.status(at);
        assert_eq!(status["holding"], "released");
        assert_eq!(status["emergency"], false);
        assert_eq!(status["emergency_state"], "active");

        let unarmed = made_up(Address {
            scenario: Scenario::Unarmed,
            ..Address::default()
        });
        assert_eq!(unarmed.status(at)["holding"], "emergency_unarmed");
        assert_eq!(
            unarmed.info(at)["warnings"],
            serde_json::json!(["emergency_unarmed"])
        );

        let none = made_up(Address {
            outputs: OutputsWord::None,
            ..Address::default()
        });
        assert_eq!(none.status(at)["holding"], "no_control");
        assert_eq!(none.layout()["controls"], serde_json::json!([]));
        let readonly = made_up(Address {
            outputs: OutputsWord::ReadOnly,
            ..Address::default()
        });
        assert_eq!(readonly.status(at)["holding"], "no_writable_control");
        assert_eq!(readonly.info(at)["chips"][0]["writable"], false);
    }

    /// `--mock-offset=late`, `--mock-power=switches` and
    /// `--mock-source=still`: what the description, the status and the log
    /// say, and when.
    #[test]
    fn the_switches_of_the_events_page_say_what_they_are_written_to() {
        use crate::mock::address::{OffsetWord, PowerWord};

        let late = made_up(Address {
            offset: OffsetWord::Late,
            ..Address::default()
        });
        let early = late.info(AT + 59_000);
        assert_eq!(early["processor"]["throttle_celsius"], 110);
        assert_eq!(early["processor"]["tcc_offset_kelvin"], 0);
        assert_eq!(early["emergency"]["enter_celsius"], 110);
        assert_eq!(early["emergency"]["basis"], "throttle");
        assert_eq!(late.described(AT + 59_000), 0);
        let after = late.info(AT + 60_000);
        assert_eq!(after["processor"]["throttle_celsius"], 92);
        assert_eq!(after["emergency"]["enter_celsius"], 105);
        assert_eq!(late.described(AT + 60_000), 1);
        let said = late.log_tail(AT + 61_000, Some("info"), Some(500));
        let codes: Vec<&str> = said["entries"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|entry| entry["code"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            codes,
            [
                "controls_released",
                "controls_resumed",
                "throttle_point_changed"
            ]
        );

        let switching = made_up(Address {
            power: PowerWord::Switches,
            ..Address::default()
        });
        assert_eq!(switching.info(AT)["power_plan"]["mode"], "max_performance");
        assert_eq!(switching.described(AT + 185_000), 3);
        let said = switching.log_tail(AT + 185_000, Some("info"), Some(500));
        assert_eq!(
            said["entries"].as_array().map(|entries| entries
                .iter()
                .filter(|entry| entry["code"] == "power_plan_changed")
                .count()),
            Some(3)
        );

        let still = made_up(Address {
            source: SourceWord::Still,
            ..Address::default()
        });
        assert_eq!(
            still.status(AT)["frozen"],
            serde_json::json!(["lpc/nct6779d/temp/1"])
        );
        assert_eq!(
            still.config()["config"]["profiles"][0]["assignments"]["lpc/nct6779d/control/2"]["curve"],
            "setup-leise-case"
        );
        // The normal scenario names nothing frozen and describes no change.
        let normal = made_up(Address::default());
        assert!(normal.status(AT).get("frozen").is_none());
        assert_eq!(normal.described(AT + 600_000), 0);
    }

    /// `--mock-service=older` as the made-up service answers it.
    #[test]
    fn an_older_service_says_what_a_service_from_before_says() {
        use crate::mock::address::ServiceWord;

        let older = made_up(Address {
            service: ServiceWord::Older,
            ..Address::default()
        });
        // Its memory's seventh sensor is the system cache, and it reads no
        // module (`probes`).
        let layout = older.layout();
        let ids: Vec<&str> = layout["sensors"]
            .as_array()
            .map(|sensors| {
                sensors
                    .iter()
                    .filter_map(|sensor| sensor["id"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert!(ids.contains(&"memory/0/data/cache"));
        assert!(!ids.contains(&"memory/0/data/standby"));
        assert!(!ids.iter().any(|id| id.starts_with("memory/dimm-")));
        // No modules, no temperatures, no power plan; the rule it had; an
        // older build.
        let info = older.info(AT);
        for key in [
            "memory_modules",
            "module_temperatures",
            "board",
            "windows",
            "power_plan",
            "embedded_controller",
            "notebook_fans",
        ] {
            assert!(info.get(key).is_none(), "{key}");
        }
        assert_eq!(
            info["emergency"],
            serde_json::json!({
                "sources": ["cpu/0/temp/package"],
                "enter_celsius": 92,
                "exit_celsius": 82,
                "hold_s": 10,
                "basis": "throttle",
            })
        );
        assert_eq!(info["build"]["commit"], "3a1c9e2");
        // Nothing in its status of the memory its process holds.
        assert!(older.status(AT).get("process_memory_bytes").is_none());
        // The window's own build says all of it.
        let normal = made_up(Address::default());
        assert!(normal.info(AT).get("memory_modules").is_some());
        assert!(normal.status(AT).get("process_memory_bytes").is_some());
    }

    /// The lines of the log about the emergency: their level, their code, and
    /// whether they are events.
    fn emergency_lines(made: &MadeUp, now: u64) -> Vec<(String, String, bool)> {
        made.log_tail(now, Some("info"), Some(500))["entries"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|line| {
                line["code"]
                    .as_str()
                    .is_some_and(|code| code.starts_with("emergency_"))
            })
            .map(|line| {
                (
                    line["level"].as_str().unwrap_or_default().to_owned(),
                    line["code"].as_str().unwrap_or_default().to_owned(),
                    line["target"] == "eventlog",
                )
            })
            .collect()
    }

    /// The status as `system.status` answers it: the rule looked at first.
    fn status_now(made: &mut MadeUp, now: u64) -> Value {
        made.follow_the_rule(now);
        made.status(now)
    }

    /// "ends the emergency when everything is handed to the BIOS, and begins
    /// it when taken back", the rest of what it holds beside the alarm
    /// (`handing_everything_to_the_bios_...`): the rule's own state stays
    /// `active`, the outputs it moves go from four to none and back, and
    /// every stretch has its beginning and its end in the log, each in its
    /// own kind - the emergency as an event, the quiet stretch as a notice.
    #[test]
    fn every_stretch_of_the_emergency_is_said_in_its_own_kind() {
        let mut emergency = made_up(Address {
            scenario: Scenario::Emergency,
            ..Address::default()
        });
        let said =
            |level: &str, code: &str, event: bool| (level.to_owned(), code.to_owned(), event);
        assert_eq!(status_now(&mut emergency, AT)["emergency_controls"], 4);
        emergency.release(true);
        let quiet = status_now(&mut emergency, AT);
        assert_eq!(quiet["emergency"], false);
        assert_eq!(quiet["emergency_state"], "active");
        assert_eq!(quiet["emergency_controls"], 0);
        emergency.release(false);
        let again = status_now(&mut emergency, AT);
        assert_eq!(again["emergency"], true);
        assert_eq!(again["emergency_controls"], 4);
        assert_eq!(
            emergency_lines(&emergency, AT),
            [
                said("warn", "emergency_on", false),
                said("info", "emergency_off", true),
                said("info", "emergency_on", false),
                said("info", "emergency_off", false),
                said("warn", "emergency_on", true),
            ]
        );
    }

    /// "takes nothing over where the emergency rule has no source": under
    /// `unarmed` every output stays with its board.
    #[test]
    fn nothing_is_taken_over_where_the_rule_has_no_source() {
        let mut unarmed = made_up(Address {
            scenario: Scenario::Unarmed,
            ..Address::default()
        });
        let (_, frame) = unarmed.tick(AT + 5_000).expect("a frame");
        let outputs = frame["c"].as_array().expect("the outputs");
        assert_ne!(outputs.as_slice(), &[] as &[Value]);
        assert!(
            outputs
                .iter()
                .all(|output| *output == json!([null, "hardware"])),
            "{frame}"
        );
    }

    /// "says which value is stale and which is missing where the service is
    /// limited" (ADR-0117): SYSTIN gone stale with its last value and the
    /// moment it was last valid, the silent drive's readings missing, and an
    /// entry for every value the frame has none for and for no other.
    #[test]
    fn the_limited_scenario_says_which_value_is_stale_and_which_is_missing() {
        let mut limited = made_up(Address {
            scenario: Scenario::Limited,
            ..Address::default()
        });
        let ids: Vec<String> = limited.layout()["sensors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|sensor| sensor["id"].as_str().map(str::to_owned))
            .collect();
        let index = |id: &str| ids.iter().position(|known| known == id).expect("listed");
        let started = limited.started();
        let (_, frame) = limited.tick(AT + 1_000).expect("a frame");
        let s = frame["s"].as_array().expect("the readings").clone();
        let q = frame["q"].as_array().expect("the qualities").clone();
        let of = |id: &str| {
            q.iter()
                .find(|entry| entry["index"] == index(id))
                .cloned()
                .expect("an entry")
        };
        let systin = of(super::super::machine::SYSTIN);
        assert_eq!(systin["state"], "stale");
        assert!(systin["last"].is_number(), "{systin}");
        assert_eq!(systin["since"], (started - 95) * 1000);
        assert_eq!(
            of("storage/1/temp/composite"),
            json!({ "index": index("storage/1/temp/composite"), "state": "missing" })
        );
        assert!(
            q.iter().all(|entry| entry["index"]
                .as_u64()
                .and_then(|at| s.get(usize::try_from(at).ok()?))
                .is_some_and(Value::is_null)),
            "{frame}"
        );
        assert_eq!(q.len(), s.iter().filter(|value| value.is_null()).count());
    }

    /// The codes of the made-up program's notices in the log (ADR-0214).
    fn external_notices(made: &MadeUp, now: u64) -> Vec<String> {
        made.log_tail(now, Some("info"), Some(500))["entries"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|line| line["code"].as_str())
            .filter(|code| code.starts_with("external_"))
            .map(str::to_owned)
            .collect()
    }

    /// The sensors of the programs in the layout, by identifier.
    fn external_sensors(made: &MadeUp) -> Vec<String> {
        made.layout()["sensors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|sensor| sensor["id"].as_str())
            .filter(|id| id.starts_with("ext/"))
            .map(str::to_owned)
            .collect()
    }

    /// What `a_program_asks_is_allowed_taken_back_or_refused` leaves out: the
    /// lists whole, the notices in the log, the layout's three sensors in
    /// their order and their readings in the next frame, the approval in the
    /// configuration and gone from it again, and a decision refused about a
    /// program nobody knows, either way.
    #[test]
    fn a_program_s_request_is_listed_noticed_and_laid_out() {
        use super::super::external::{ASKS_AFTER_MS, PROGRAM_ID};
        let nothing = json!({ "granted": [], "pending": [] });

        let plain = made_up(Address::default());
        assert_eq!(plain.consents(AT + 2 * ASKS_AFTER_MS), nothing);
        assert_eq!(external_sensors(&plain), Vec::<String>::new());
        assert_eq!(
            external_notices(&plain, AT + 2 * ASKS_AFTER_MS),
            Vec::<String>::new()
        );

        let asking = Address {
            external: super::super::address::ExternalWord::Asks,
            ..Address::default()
        };
        let asked = AT + ASKS_AFTER_MS + 100;
        let mut allowed = made_up(asking);
        assert_eq!(allowed.consents_asked(AT + ASKS_AFTER_MS - 100), 0);
        assert_eq!(
            allowed.consents(asked),
            json!({ "granted": [], "pending": [MadeUp::consent_request()] })
        );
        assert_eq!(external_notices(&allowed, asked), ["external_requested"]);
        assert_eq!(external_sensors(&allowed), Vec::<String>::new());

        let answer = allowed
            .decide(PROGRAM_ID, true, false, asked)
            .expect("allowed");
        assert_eq!(
            (&answer["id"], &answer["granted"]),
            (&json!(PROGRAM_ID), &json!(true))
        );
        assert_eq!(
            external_sensors(&allowed),
            [
                "ext/wasser-bruecke/wasser-ein",
                "ext/wasser-bruecke/pumpe",
                "ext/wasser-bruecke/durchfluss",
            ]
        );
        let layout = allowed.layout();
        let sensors = layout["sensors"].as_array().expect("sensors").clone();
        assert!(sensors.contains(&json!({
            "id": "ext/wasser-bruecke/pumpe",
            "kind": "speed",
            "name": "Pumpe (Wasser-Brücke)",
        })));
        assert_eq!(
            allowed.config()["config"]["api_clients"]
                .as_array()
                .map(|clients| clients.iter().map(|client| client["id"].clone()).collect()),
            Some(vec![json!(PROGRAM_ID)])
        );
        assert_eq!(allowed.consents(asked)["pending"], json!([]));
        assert_eq!(
            external_notices(&allowed, asked),
            ["external_requested", "external_granted"]
        );
        // The next frame reads them where they wander.
        let (_, frame) = allowed.tick(asked + 1_000).expect("a frame");
        assert_eq!(frame["layout"], layout["layout"]);
        let reading = |id: &str| {
            sensors
                .iter()
                .position(|sensor| sensor["id"] == id)
                .and_then(|at| frame["s"][at].as_f64())
                .expect("a reading")
        };
        assert!((27.0..35.0).contains(&reading("ext/wasser-bruecke/wasser-ein")));
        assert!((2300.0..2500.0).contains(&reading("ext/wasser-bruecke/pumpe")));
        assert!((85.0..95.0).contains(&reading("ext/wasser-bruecke/durchfluss")));

        // Taken back: its sensors leave, and its approval with them.
        let answer = allowed
            .decide(PROGRAM_ID, false, true, asked + 2_000)
            .expect("taken back");
        assert_eq!(
            (&answer["id"], &answer["granted"]),
            (&json!(PROGRAM_ID), &json!(false))
        );
        assert_eq!(external_sensors(&allowed), Vec::<String>::new());
        assert_eq!(allowed.consents(asked + 2_000), nothing);
        assert_eq!(allowed.config()["config"].get("api_clients"), None);
        assert_eq!(
            external_notices(&allowed, asked + 2_000),
            ["external_requested", "external_granted", "external_revoked"]
        );

        // Refused: gone, and no sensor.
        let mut refused = made_up(asking);
        let answer = refused
            .decide(PROGRAM_ID, false, false, asked)
            .expect("refused");
        assert_eq!(
            (&answer["id"], &answer["granted"]),
            (&json!(PROGRAM_ID), &json!(false))
        );
        assert_eq!(refused.consents(asked), nothing);
        assert_eq!(external_sensors(&refused), Vec::<String>::new());
        assert_eq!(
            external_notices(&refused, asked),
            ["external_requested", "external_declined"]
        );

        // A program nobody knows.
        let mut unknown = made_up(asking);
        assert!(unknown.decide("niemand", false, false, asked).is_err());
        assert!(unknown.decide("niemand", true, false, asked).is_err());
    }

    /// The board's chip unproven (`--mock-writing=unproven`), and its rear case
    /// fan, which waits with its board for a calibration and so may be
    /// proven.
    fn unproven() -> (MadeUp, String) {
        let made = made_up(Address {
            writing: WritingWord::Unproven,
            ..Address::default()
        });
        (made, output_id(2))
    }

    /// "refuses a second run while one is under way".
    #[test]
    fn a_second_proof_is_refused_while_one_is_under_way() {
        let (mut made, rear) = unproven();
        made.prove(&rear, None, AT, true).expect("begun");
        let refused = made.prove(&rear, None, AT, true).expect_err("busy");
        assert_eq!(refused.message, "busy");
    }

    /// "lifts the chip's mark: the layout, the status and the description say
    /// it is proven".
    #[test]
    fn a_proof_that_passes_lifts_the_chip_s_mark() {
        let (mut made, rear) = unproven();
        assert_eq!(made.status(AT)["unchecked"], json!([rear]));
        made.prove(&rear, None, AT, true).expect("begun");
        made.advance(AT + 20_000);
        assert_eq!(made.relisted(), 1);
        assert!(
            made.progress_since(0)
                .iter()
                .any(|(kind, _)| *kind == "sensors.layout_changed")
        );
        let layout = made.layout();
        let controls = layout["controls"].as_array().expect("the outputs");
        assert_ne!(controls.as_slice(), &[] as &[Value]);
        assert!(
            controls
                .iter()
                .all(|control| control.get("writing").is_none()),
            "{layout}"
        );
        assert_eq!(made.status(AT + 20_000).get("unchecked"), None);
        assert_eq!(made.info(AT + 20_000)["chips"][0]["writing"], "proven");
    }

    /// "ends aborted with cancelled, and with a record"; a second cancel
    /// finds nothing to cancel.
    #[test]
    fn a_cancelled_proof_ends_aborted_with_a_record() {
        let (mut made, rear) = unproven();
        made.prove(&rear, None, AT, true).expect("begun");
        made.advance(AT + 3 * 700);
        assert_eq!(
            made.proof_cancel(AT + 3 * 700),
            json!({ "cancelled": true })
        );
        let (kind, end) = made.progress_since(0).last().expect("its end").clone();
        assert_eq!(kind, "proof.progress");
        assert_eq!(end["state"], "aborted");
        assert_eq!(end["problem"], "cancelled");
        assert!(
            end["record"]
                .as_str()
                .is_some_and(|record| record.contains("FAILED - cancelled")),
            "{end}"
        );
        assert_eq!(
            made.proof_cancel(AT + 3 * 700 + 10),
            json!({ "cancelled": false })
        );
    }

    /// The thresholds set and given back - the rule the machine's own again,
    /// both changes said in the log - and a change that leaves them as they
    /// are says nothing of them.
    #[test]
    fn the_thresholds_are_given_back_and_a_change_beside_them_says_nothing() {
        let own = json!({ "enter_celsius": 98, "exit_below_kelvin": 12, "hold_s": 20 });
        let said = |made: &MadeUp| -> Vec<(String, String)> {
            made.log_tail(AT, Some("info"), Some(500))["entries"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|line| line["code"] == "emergency_thresholds_changed")
                .map(|line| {
                    (
                        line["level"].as_str().unwrap_or_default().to_owned(),
                        line["fields"].as_str().unwrap_or_default().to_owned(),
                    )
                })
                .collect()
        };
        let managing = Address {
            rights: RightsWord::Manage,
            ..Address::default()
        };
        let putting = |made: &mut MadeUp, change: &dyn Fn(&mut Value)| {
            let mut next = made.config()["config"].clone();
            change(&mut next);
            made.put(made.revision(), next, false, AT).expect("stored");
        };

        let mut back = made_up(managing);
        putting(&mut back, &|next: &mut Value| {
            next["safety"] = json!({ "emergency": own });
        });
        putting(&mut back, &|next: &mut Value| {
            if let Some(object) = next.as_object_mut() {
                object.remove("safety");
            }
        });
        assert_eq!(back.config()["config"].get("safety"), None);
        let rule = &back.info(AT)["emergency"];
        assert_eq!(rule["basis"], "near_limit");
        assert_eq!(rule["enter_celsius"], 105);
        assert_eq!(
            said(&back),
            [
                (
                    "warn".to_owned(),
                    r#"user="WORKSTATION\\demo" from="auto" to="98/12/20""#.to_owned()
                ),
                (
                    "warn".to_owned(),
                    r#"user="WORKSTATION\\demo" from="98/12/20" to="auto""#.to_owned()
                ),
            ]
        );

        let mut beside = made_up(managing);
        putting(&mut beside, &|next: &mut Value| {
            next["safety"] = json!({ "emergency": own });
        });
        putting(&mut beside, &|next: &mut Value| {
            next["active_profile"] = json!("leistung");
        });
        assert_eq!(said(&beside).len(), 1);
        assert_eq!(
            beside.config()["config"]["safety"],
            json!({ "emergency": own })
        );
    }

    /// "the figures the mock makes up": of the size the real ones have, in
    /// whole pages, for ten minutes; moving a little and not in step; and the
    /// window's across ten megabytes between the page's first two readings,
    /// and back under them later in the round.
    #[test]
    fn the_made_up_memory_figures_are_the_size_of_the_real_ones() {
        const MIB: f64 = 1_048_576.0;
        for seconds in 0..=600 {
            let seconds = f64::from(seconds);
            let window = window_held_at(seconds);
            let service = service_held_at(seconds);
            assert!(window / MIB > 8.0 && window / MIB < 11.0, "{seconds}");
            assert!(service / MIB > 11.0 && service / MIB < 12.5, "{seconds}");
            for bytes in [window, service] {
                assert!((bytes % 4096.0).abs() < f64::EPSILON, "{seconds}");
            }
        }
        let first = [window_held_at(0.0), service_held_at(0.0)];
        let later = [window_held_at(5.0), service_held_at(5.0)];
        let shares: Vec<String> = first
            .iter()
            .zip(later)
            .map(|(first, later)| {
                assert!((later - first).abs() > 0.0);
                format!("{:.4}", (later - first) / first)
            })
            .collect();
        assert_ne!(shares[0], shares[1]);
        for opens in [0.0, 0.5, 1.0, 2.0] {
            assert!(window_held_at(opens) / MIB < 9.95, "opened at {opens} s");
            assert!(
                window_held_at(opens + 5.0) / MIB > 10.05,
                "read at {opens} s + 5"
            );
        }
        assert!(window_held_at(30.0) / MIB < 9.95);
    }

    /// A refusal's code - its message - and reason, as the window reads
    /// them.
    fn refusal_of(refused: Result<Value, RpcError>) -> (String, Option<Value>) {
        let refused = refused.expect_err("refused");
        let reason = refused
            .data
            .as_ref()
            .and_then(|data| data.get("reason"))
            .cloned();
        (refused.message, reason)
    }

    /// The rear case fan: held by hand in "Leise", never calibrated, no
    /// pump.
    fn rear() -> String {
        output_id(2)
    }

    fn writing(writing: WritingWord) -> MadeUp {
        made_up(Address {
            writing,
            ..Address::default()
        })
    }

    /// "says the chip waits for consent, written unproven, and marks its
    /// outputs" and "keeps every output the profile drives with its board, in
    /// one list and not the other", as the description and the status say it.
    #[test]
    fn behind_an_ec_window_the_chip_waits_for_consent_and_its_outputs_with_it() {
        let ec = writing(WritingWord::Ec);
        let chip = &ec.info(AT)["chips"][0];
        assert_eq!(
            (&chip["writing"], &chip["consent"]),
            (&json!("unproven"), &json!("awaiting"))
        );
        // The chip of `unproven` is written so as well (S3), and says
        // nothing of a consent, as the service leaves it out.
        let unproven = &writing(WritingWord::Unproven).info(AT)["chips"][0];
        assert_eq!(unproven["writing"], "unproven");
        assert_eq!(unproven.get("consent"), None);
        let status = ec.status(AT);
        let driven: Vec<String> = (0..4).map(output_id).collect();
        assert_eq!(status["awaiting_consent"], json!(driven));
        // The consent first: the rear fan does not wait for its calibration
        // yet.
        assert_eq!(status.get("unchecked"), None);
    }

    /// "refuses the bench with no_consent for every output of the chip,
    /// driven or not".
    #[test]
    fn behind_an_ec_window_the_bench_is_refused_for_every_output_of_the_chip() {
        let mut ec = writing(WritingWord::Ec);
        let no_consent = ("unsupported".to_owned(), Some(json!("no_consent")));
        assert_eq!(refusal_of(ec.calibrate(&rear(), None, AT)), no_consent);
        assert_eq!(refusal_of(ec.identify(&output_id(4), AT)), no_consent);
        assert_eq!(refusal_of(ec.prove(&rear(), None, AT, true)), no_consent);
    }

    /// ADR-0262, as the service judges it: a new consent and a first proof
    /// run take the right to manage - refused to a session that may only
    /// operate as `unauthorized` naming `manage`, before anything else -, a
    /// consent given before is answered as given without it, and a run of
    /// a chip proven already stays with `operate`.
    #[test]
    fn a_new_consent_and_a_first_proof_run_take_the_right_to_manage() {
        let lpc = super::super::machine::LPC;
        let wants_manage = |refused: RpcError| {
            refused.message == "unauthorized"
                && refused
                    .data
                    .is_some_and(|data| data["required"] == "manage")
        };
        let mut ec = writing(WritingWord::Ec);
        assert!(wants_manage(ec.consent(lpc, false).expect_err("a new one")));
        assert!(ec.consent(lpc, true).is_ok());
        assert!(ec.consent(lpc, false).is_ok(), "given before");
        assert!(wants_manage(
            ec.prove(&rear(), None, AT, false)
                .expect_err("the chip's first run")
        ));
        assert!(ec.prove(&rear(), None, AT, true).is_ok());

        // Proven here by a run that passed: proved again with `operate` -
        // refused, if at all, for something else than the right.
        let (mut made, rear) = unproven();
        made.prove(&rear, None, AT, true).expect("begun");
        made.advance(AT + 20_000);
        assert_eq!(made.proof_outcome(), Some(true), "passed");
        assert!(
            made.prove(&rear, None, AT + 21_000, false)
                .map_or_else(|refused| !wants_manage(refused), |_| true)
        );
    }

    /// "refuses a consent for a chip it does not ask about".
    #[test]
    fn a_consent_for_a_chip_that_asks_nothing_is_refused() {
        let not_found = ("not_found".to_owned(), None);
        assert_eq!(
            refusal_of(writing(WritingWord::Ec).consent("lpc/nct6687d", true)),
            not_found
        );
        assert_eq!(
            refusal_of(writing(WritingWord::Unproven).consent(super::super::machine::LPC, true)),
            not_found
        );
    }

    /// "takes the chip over once agreed to: listed again, given, and written
    /// unproven".
    #[test]
    fn the_chip_is_taken_over_once_agreed_to() {
        let mut ec = writing(WritingWord::Ec);
        let before = ec.layout()["layout"].as_u64().expect("a number");
        let lpc = super::super::machine::LPC;
        assert_eq!(
            ec.consent(lpc, true).expect("given"),
            json!({ "chip": lpc })
        );
        assert_eq!(ec.layout()["layout"], before + 1);
        assert_eq!(ec.described(AT), 1);
        let chip = &ec.info(AT)["chips"][0];
        assert_eq!(
            (&chip["writing"], &chip["consent"]),
            (&json!("unproven"), &json!("given"))
        );
        let status = ec.status(AT);
        assert_eq!(status.get("awaiting_consent"), None);
        assert_eq!(status["unchecked"], json!([rear()]));
        // And the bench is open again: the rear fan, with its board, can be
        // proved.
        assert_eq!(
            ec.prove(&rear(), None, AT, true).expect("begun")["control"],
            rear()
        );
    }

    /// "is not said by a service from before the decision", for both words:
    /// nothing waits, no output is marked, and the chip says neither how it
    /// is written nor whether somebody agreed.
    #[test]
    fn a_service_from_before_the_decision_says_nothing_of_it() {
        for word in [WritingWord::Unproven, WritingWord::Ec] {
            let older = made_up(Address {
                writing: word,
                service: super::super::address::ServiceWord::Older,
                ..Address::default()
            });
            let status = older.status(AT);
            assert_eq!(status.get("unchecked"), None, "{word:?}");
            assert_eq!(status.get("awaiting_consent"), None, "{word:?}");
            let layout = older.layout();
            assert!(
                layout["controls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .all(|control| control.get("writing").is_none()),
                "{word:?}: {layout}"
            );
            let chip = &older.info(AT)["chips"][0];
            assert_eq!(chip.get("writing"), None, "{word:?}");
            assert_eq!(chip.get("consent"), None, "{word:?}");
        }
    }

    fn outputs(outputs: OutputsWord, scenario: Scenario) -> MadeUp {
        made_up(Address {
            scenario,
            outputs,
            ..Address::default()
        })
    }

    /// "carry no duty in the frame: none under `none`, the hardware's under
    /// `readonly`".
    #[test]
    fn outputs_nobody_writes_carry_no_duty_in_the_frame() {
        let second = whole_seconds(AT);
        let none = outputs(OutputsWord::None, Scenario::Normal).into_simulation();
        assert_eq!(none.readings_at(second).1, []);
        let readonly = outputs(OutputsWord::ReadOnly, Scenario::Normal);
        let listed = readonly.layout()["controls"].as_array().map_or(0, Vec::len);
        let (_, c) = readonly.into_simulation().readings_at(second);
        assert_eq!(c.len(), listed);
        assert!(c.iter().all(|decided| *decided == (None, "hardware")));
    }

    /// "are said before the rule without a source, and after a release, as
    /// the service says them".
    #[test]
    fn outputs_nobody_writes_are_said_before_the_rule_and_after_a_release() {
        let holding = |word, scenario| outputs(word, scenario).status(AT)["holding"].clone();
        assert_eq!(holding(OutputsWord::None, Scenario::Unarmed), "no_control");
        assert_eq!(
            holding(OutputsWord::ReadOnly, Scenario::Unarmed),
            "no_writable_control"
        );
        assert_eq!(holding(OutputsWord::None, Scenario::Throttling), "released");
    }

    /// "leave the notebook's fans read beside them".
    #[test]
    fn a_notebook_without_outputs_still_reads_its_fans() {
        let notebook = made_up(Address {
            outputs: OutputsWord::None,
            notebook: super::super::address::NotebookWord::Asus,
            ..Address::default()
        });
        let layout = notebook.layout();
        let sensors: Vec<&str> = layout["sensors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|sensor| sensor["id"].as_str())
            .collect();
        assert!(sensors.contains(&"acpi/asus/fan/cpu"), "{sensors:?}");
        assert!(sensors.contains(&"acpi/asus/fan/gpu"), "{sensors:?}");
        assert_eq!(notebook.info(AT)["board"]["product"], "S5606MA");
        assert_eq!(layout["controls"], json!([]));
        assert_eq!(notebook.status(AT)["holding"], "no_control");
    }

    /// "says the output is driven while the fan stays where its board has
    /// it": under `--mock-proof=fails` the run reaches its driven part, and
    /// the fan reads what it read before it.
    #[test]
    fn a_proof_that_fails_drives_the_output_and_the_fan_stays_with_its_board() {
        let mut made = made_up(Address {
            writing: WritingWord::Unproven,
            proof: super::super::address::ProofWord::Fails,
            ..Address::default()
        });
        made.prove(&rear(), None, AT, true).expect("begun");
        for ms in (0..=8 * 700).step_by(50) {
            made.advance(AT + ms);
        }
        let rpm = |part: &str| -> Vec<f64> {
            made.progress_since(0)
                .iter()
                .filter(|(_, word)| word["part"] == part)
                .filter_map(|(_, word)| word["rpm"].as_f64())
                .collect()
        };
        let driven = rpm("driven");
        let before = rpm("before");
        assert!(driven.len() > 1, "{driven:?}");
        let (driven, before) = (driven[driven.len() - 1], before[before.len() - 1]);
        assert!((driven - before).abs() < 150.0, "{before} -> {driven}");
    }

    /// "is a morning" (`QUIET_HOUR`, the instant the pictures are taken at)
    /// and `AFTER_MIDNIGHT`: when the service started, on the window's clock
    /// in the zone the pictures are pinned to, two hours ahead of UTC.
    #[test]
    fn the_service_started_the_same_morning_or_the_day_before() {
        let in_pinned_zone = |local: &str| {
            crate::mock::instant_ms(&format!("{local}Z")).expect("an instant") - 7_200_000
        };
        let since = |now: u64| {
            let made = made_up_at(now);
            u64::try_from(made.up_since).expect("after 1970") * 1000
        };
        // QUIET_HOUR: 09:06, the service started at 05:54 the same day,
        // 354 minutes after the last instant it would have been the day's
        // before.
        assert_eq!(AT, in_pinned_zone("2026-10-12T09:06:00"));
        assert_eq!(since(AT), in_pinned_zone("2026-10-12T05:54:00"));
        assert_eq!(
            (since(AT) - in_pinned_zone("2026-10-12T00:00:00")) / 60_000,
            354
        );
        // AFTER_MIDNIGHT: half past midnight, the service started the day
        // before - and any instant until it has been up since midnight is
        // such a one, 162 minutes on.
        let after_midnight = crate::mock::instant_ms("2026-10-12T22:30:00Z").expect("an instant");
        assert_eq!(after_midnight, in_pinned_zone("2026-10-13T00:30:00"));
        assert_eq!(since(after_midnight), in_pinned_zone("2026-10-12T21:18:00"));
        let since_midnight = (after_midnight - in_pinned_zone("2026-10-13T00:00:00")) / 60_000;
        assert_eq!(since_midnight, 30);
        let until_same_day = UPTIME_AT_START / 60 - i64::try_from(since_midnight).expect("minutes");
        assert_eq!(until_same_day, 162);
        assert!(until_same_day >= 5);
    }

    fn made_up_at(now_ms: u64) -> MadeUp {
        MadeUp::keeping(now_ms, &*Speech::default(), Address::default())
            .expect("the made-up service")
    }

    /// "lists the driver's warning first, before the rule's", and "names the
    /// driver's state in the service's first lines".
    #[test]
    fn the_driver_s_warning_comes_first_and_is_said_as_the_service_starts() {
        use super::super::address::DriverWord;
        let both = made_up(Address {
            scenario: Scenario::Unarmed,
            driver: DriverWord::Outdated,
            ..Address::default()
        });
        assert_eq!(
            both.info(AT)["warnings"],
            json!(["driver_outdated", "emergency_unarmed"])
        );
        let outdated = made_up(Address {
            driver: DriverWord::Outdated,
            ..Address::default()
        });
        let said = outdated.log_tail(AT, Some("info"), Some(500));
        assert!(
            said["entries"].as_array().into_iter().flatten().any(|line| {
                line["message"]
                    == "PawnIO older than this build uses - continuing without mainboard sensors"
            }),
            "{said}"
        );
    }

    /// `unreadable` (ADR-0223): the status holds with `state_unreadable` beside
    /// its high alarm, every output stays with its board and the bench is
    /// refused for it, until `controls.full` runs every output at 100 % - which
    /// a run that can save the original state refuses.
    #[test]
    fn a_saved_state_that_cannot_be_read_holds_the_run_until_every_output_is_asked_to_full() {
        let mut unreadable = made_up(Address {
            scenario: Scenario::Unreadable,
            ..Address::default()
        });
        let at = AT + 5_000;
        let status = unreadable.status(at);
        assert_eq!(status["holding"], "state_unreadable");
        assert_eq!(status["regulating"], false);
        assert!(status.get("all_full").is_none(), "{status}");
        assert_eq!(status["alarms"][0]["code"], "state_unreadable");
        assert_eq!(status["alarms"][0]["priority"], "high");
        let (_, frame) = unreadable.tick(at).expect("a frame");
        let outputs = frame["c"].as_array().expect("the outputs");
        assert!(
            outputs
                .iter()
                .all(|output| *output == json!([null, "hardware"])),
            "{frame}"
        );
        assert_eq!(
            refusal_of(unreadable.calibrate(&rear(), None, at)),
            ("unsupported".to_owned(), Some(json!("state_unreadable")))
        );
        let codes = |service: &MadeUp| -> Vec<String> {
            service
                .said(at + 1_000)
                .iter()
                .filter_map(|line| line.code.clone())
                .collect()
        };
        assert!(codes(&unreadable).contains(&"state_unreadable".to_owned()));

        assert_eq!(
            unreadable.all_full(at).expect("asked"),
            json!({ "asked": true })
        );
        assert_eq!(unreadable.status(at)["all_full"], true);
        let (_, frame) = unreadable.tick(at + 1_000).expect("a frame");
        let outputs = frame["c"].as_array().expect("the outputs");
        assert!(outputs.contains(&json!([100, "all_full"])), "{frame}");
        assert!(codes(&unreadable).contains(&"controls_full".to_owned()));

        // Refused in a run that can save the original state.
        let mut normal = made_up(Address::default());
        let refused = normal.all_full(at).expect_err("refused");
        assert_eq!(refused.message, "unsupported");
        assert_eq!(refused.data.expect("a reason")["reason"], "not_unreadable");
    }

    /// The row of `output` in a frame, by its place in the layout.
    fn row_of(service: &mut MadeUp, at: u64, output: &str) -> Value {
        let place = service.layout()["controls"]
            .as_array()
            .and_then(|controls| controls.iter().position(|control| control["id"] == output))
            .expect("the output in the layout");
        let (_, frame) = service.tick(at).expect("a frame");
        frame["c"][place].clone()
    }

    /// The codes the log holds at `at`.
    fn codes_at(service: &MadeUp, at: u64) -> Vec<String> {
        service
            .said(at)
            .iter()
            .filter_map(|line| line.code.clone())
            .collect()
    }

    /// `undriveable` (ADR-0223): the rear case fan given up on - in the status,
    /// its row, its high alarm and its event - until `controls.reclaim` takes
    /// it back, which clears the alarm, says the event that ends it and has its
    /// curve drive it again.
    #[test]
    fn an_output_given_up_on_stands_so_until_it_is_taken_back() {
        let mut given_up = made_up(Address {
            scenario: Scenario::Undriveable,
            ..Address::default()
        });
        let at = AT + 5_000;
        let status = given_up.status(at);
        assert_eq!(status["undriveable"], json!([rear()]));
        assert_eq!(status["alarms"][0]["code"], "control_undriveable");
        assert_eq!(status["alarms"][0]["source"], json!(rear()));
        assert_eq!(
            row_of(&mut given_up, at, &rear()),
            json!([null, "undriveable"])
        );
        assert!(codes_at(&given_up, at).contains(&"control_undriveable".to_owned()));

        let reclaimed = given_up.reclaim(&[rear()], at);
        assert_eq!(reclaimed["reclaimed"], json!([rear()]));
        let status = given_up.status(at);
        assert!(status.get("undriveable").is_none(), "{status}");
        assert_eq!(status["alarms"][0]["state"], "cleared_unacknowledged");
        assert_ne!(
            row_of(&mut given_up, at + 1_000, &rear())[1],
            json!("undriveable")
        );
        assert!(codes_at(&given_up, at).contains(&"control_driven_again".to_owned()));
    }

    /// `unreached` (decided on 2026-11-18): the rear case fan given up on
    /// with its hand-back confirmed by nothing - `undriveable` in the
    /// status as well, its row `undriveable_unreached`, its alarm carrying
    /// `unreached` and its event `stands="unreached"` - until
    /// `controls.reclaim` takes it back, the cleared alarm keeping what it
    /// said. Without the word the alarm carries nothing of it.
    #[test]
    fn an_output_given_up_on_that_nothing_reached_stands_so_until_it_is_taken_back() {
        let mut unreached = made_up(Address {
            scenario: Scenario::Unreached,
            ..Address::default()
        });
        let at = AT + 5_000;
        let status = unreached.status(at);
        assert_eq!(status["undriveable"], json!([rear()]));
        assert_eq!(status["alarms"][0]["code"], "control_undriveable");
        assert_eq!(status["alarms"][0]["unreached"], true);
        assert_eq!(
            row_of(&mut unreached, at, &rear()),
            json!([null, "undriveable_unreached"])
        );
        let event = unreached
            .said(at)
            .into_iter()
            .find(|line| line.code.as_deref() == Some("control_undriveable"))
            .expect("the event");
        assert!(event.fields.contains(r#"stands="unreached""#), "{event:?}");

        unreached.reclaim(&[rear()], at);
        let status = unreached.status(at);
        assert!(status.get("undriveable").is_none(), "{status}");
        assert_eq!(status["alarms"][0]["state"], "cleared_unacknowledged");
        assert_eq!(status["alarms"][0]["unreached"], true);
        assert_eq!(
            row_of(&mut unreached, at + 1_000, &rear())[1],
            json!("curve")
        );

        let handed_back = made_up(Address {
            scenario: Scenario::Undriveable,
            ..Address::default()
        });
        assert!(
            handed_back.status(at)["alarms"][0]
                .get("unreached")
                .is_none()
        );
    }

    /// `unreturned` (ADR-0272): another program wrote to the rear case fan
    /// and its hand-back was refused - its row `foreign_unreturned`, its fan
    /// at that program's duty, the alarm `foreign_writer` carrying
    /// `unreturned`, the events `foreign_write` and `hand_back_failed` -
    /// until `controls.reclaim` takes it back and its curve drives it.
    #[test]
    fn an_output_left_with_another_program_stands_so_until_it_is_taken_back() {
        let mut unreturned = made_up(Address {
            scenario: Scenario::Unreturned,
            ..Address::default()
        });
        let at = AT + 5_000;
        assert_eq!(
            row_of(&mut unreturned, at, &rear()),
            json!([null, "foreign_unreturned"])
        );
        let status = unreturned.status(at);
        assert_eq!(status["alarms"][0]["code"], "foreign_writer");
        assert_eq!(status["alarms"][0]["source"], json!(rear()));
        assert_eq!(status["alarms"][0]["unreturned"], true);
        let codes = codes_at(&unreturned, at);
        let written = codes.iter().position(|code| code == "foreign_write");
        let refused = codes.iter().position(|code| code == "hand_back_failed");
        assert!(written.is_some() && written < refused, "{codes:?}");

        let reclaimed = unreturned.reclaim(&[rear()], at);
        assert_eq!(reclaimed["reclaimed"], json!([rear()]));
        assert_eq!(unreturned.simulation.unreturned, Vec::<String>::new());
        let status = unreturned.status(at);
        assert_eq!(status["alarms"][0]["state"], "cleared_unacknowledged");
        assert_eq!(status["alarms"][0]["unreturned"], true);
        assert_eq!(
            row_of(&mut unreturned, at + 1_000, &rear())[1],
            json!("curve")
        );
    }

    /// `card-emergency` (ADR-0253): the card's own rule holds - every
    /// regulated output at full for `emergency`, the status's `emergency`
    /// beside the processor's rule `armed` and the card's temperature in
    /// `emergency_devices`, the high alarm `emergency` with that
    /// temperature as its source, the event `device_emergency_on` naming
    /// it, the card over its rule's entry. Without the word no device is
    /// named.
    #[test]
    fn a_card_s_own_rule_holds_every_regulated_output_at_full() {
        use crate::mock::machine::GPU_CORE;
        let mut card = made_up(Address {
            scenario: Scenario::CardEmergency,
            ..Address::default()
        });
        let at = AT + 5_000;
        let status = card.status(at);
        assert_eq!(status["emergency"], true);
        assert_eq!(status["emergency_state"], "armed");
        assert_eq!(status["emergency_devices"], json!([GPU_CORE]));
        assert!(status["emergency_controls"].as_u64() > Some(0), "{status}");
        assert_eq!(status["alarms"][0]["code"], "emergency");
        assert_eq!(status["alarms"][0]["source"], GPU_CORE);
        assert_eq!(row_of(&mut card, at, &rear()), json!([100, "emergency"]));
        let event = card
            .said(at)
            .into_iter()
            .find(|line| line.code.as_deref() == Some("device_emergency_on"))
            .expect("the event");
        assert!(
            event.fields.contains(&format!(r#"sensor="{GPU_CORE}""#)),
            "{event:?}"
        );
        let entry = card.info(at)["emergency_devices"]
            .as_array()
            .and_then(|rules| rules.iter().find(|rule| rule["source"] == GPU_CORE))
            .and_then(|rule| rule["enter_celsius"].as_f64())
            .expect("the card's rule");
        let place = card.layout()["sensors"]
            .as_array()
            .and_then(|sensors| sensors.iter().position(|sensor| sensor["id"] == GPU_CORE))
            .expect("the card's temperature");
        let (_, frame) = card.tick(at).expect("a frame");
        let celsius = frame["s"][place].as_f64().expect("a reading");
        assert!(celsius >= entry, "{celsius} under {entry}");

        let normal = made_up(Address::default());
        assert!(normal.status(at).get("emergency_devices").is_none());
    }

    /// `source-lost` (ADR-0223): the rule without its source at the start - its
    /// state, its alarm, every output with its board and the two events so far
    /// -, and after the source is back for the grace time the curves again, the
    /// alarm cleared and all four events.
    #[test]
    fn a_lost_source_hands_every_output_back_until_it_is_back_for_the_grace_time() {
        let mut lost = made_up(Address {
            scenario: Scenario::SourceLost,
            ..Address::default()
        });
        let at = AT + 5_000;
        let status = lost.status(at);
        assert_eq!(status["emergency_state"], "source_lost");
        assert_eq!(status["holding"], "emergency_source_lost");
        assert_eq!(status["regulating"], false);
        assert_eq!(status["alarms"][0]["code"], "emergency_source_lost");
        assert_eq!(row_of(&mut lost, at, &rear()), json!([null, "source_lost"]));
        assert_eq!(
            codes_at(&lost, at)
                .into_iter()
                .filter(|code| code.contains("source"))
                .collect::<Vec<_>>(),
            ["emergency_source_lost", "lost_source_handback"]
        );

        let later = AT + 61_000;
        lost.follow_the_source(later);
        let status = lost.status(later);
        assert_eq!(status["emergency_state"], "armed");
        assert!(status.get("holding").is_none(), "{status}");
        assert_eq!(status["alarms"][0]["state"], "cleared_unacknowledged");
        assert_ne!(row_of(&mut lost, later, &rear())[1], json!("source_lost"));
        assert_eq!(
            codes_at(&lost, later)
                .into_iter()
                .filter(|code| code.contains("source"))
                .count(),
            4
        );
    }

    /// `unsecured` (ADR-0221): a run that reads only - the status says why,
    /// `system.info` warns, every output stays with its board, the bench is
    /// refused for the data directory, and a configuration is not stored:
    /// `internal_error`, the reason in the log and the revision where it
    /// was. The event that says it stands in the log from the start.
    #[test]
    fn a_data_directory_not_its_own_leaves_a_run_that_reads_only() {
        let mut unsecured = made_up(Address {
            scenario: Scenario::Unsecured,
            ..Address::default()
        });
        let at = AT + 5_000;
        let status = unsecured.status(at);
        assert_eq!(status["holding"], "data_directory_unsafe");
        assert_eq!(status["regulating"], false);
        assert_eq!(status["emergency_state"], "armed");
        assert_eq!(
            unsecured.info(at)["warnings"],
            json!(["data_directory_unsafe"])
        );

        let (_, frame) = unsecured.tick(at).expect("a frame");
        let outputs = frame["c"].as_array().expect("the outputs");
        assert_ne!(outputs.as_slice(), &[] as &[Value]);
        assert!(
            outputs
                .iter()
                .all(|output| *output == json!([null, "hardware"])),
            "{frame}"
        );

        let unsafe_reason = (
            "unsupported".to_owned(),
            Some(json!("data_directory_unsafe")),
        );
        assert_eq!(
            refusal_of(unsecured.calibrate(&rear(), None, at)),
            unsafe_reason
        );
        assert_eq!(refusal_of(unsecured.identify(&rear(), at)), unsafe_reason);
        assert_eq!(
            refusal_of(unsecured.prove(&rear(), None, at, true)),
            unsafe_reason
        );

        let read = unsecured.config();
        let base = read["revision"].as_u64().expect("a revision");
        let refused = unsecured
            .put(base, read["config"].clone(), false, at)
            .expect_err("nothing is written");
        assert_eq!(refused.code, error_code::INTERNAL_ERROR);
        assert_eq!(refused.message, "internal_error");
        assert_eq!(refused.data, None);
        assert_eq!(unsecured.revision(), base);

        let said = unsecured.said(at);
        let codes: Vec<&str> = said
            .iter()
            .filter_map(|line| line.code.as_deref())
            .collect();
        assert!(codes.contains(&"data_directory_unsafe"), "{codes:?}");
        assert!(
            said.iter().any(|line| line.level == "error"
                && line.message == "the configuration could not be written"),
            "{said:?}"
        );
    }

    /// `--mock-bus=stuck` (ADR-0220): free at first, `busy` from four seconds
    /// on, and once the patience has passed with the board's outputs taken over
    /// one high alarm `bus_held` for the board chip and the event in the log -
    /// not again at the next look, and never where nothing is taken over.
    #[test]
    fn a_bus_held_while_outputs_are_taken_over_is_an_alarm_after_the_patience() {
        let mut stuck = made_up(Address {
            bus: BusWord::Stuck,
            ..Address::default()
        });
        let lpc = super::super::machine::LPC;
        stuck.follow_the_bus(AT + 3_000);
        assert_eq!(stuck.status(AT + 3_000).get("busy"), None);
        let held_from = AT + BUS_STUCK_AFTER_MS;
        assert_eq!(stuck.status(held_from)["busy"], json!([lpc]));
        stuck.follow_the_bus(held_from + BUS_PATIENCE_MS - 1);
        assert_eq!(stuck.status(held_from).get("alarms"), None);

        let due = held_from + BUS_PATIENCE_MS;
        stuck.follow_the_bus(due);
        stuck.follow_the_bus(due + 1_000);
        let status = stuck.status(due + 1_000);
        let alarms = status["alarms"].as_array().expect("the alarms");
        assert_eq!(alarms.len(), 1, "{status}");
        assert_eq!(alarms[0]["code"], "bus_held");
        assert_eq!(alarms[0]["priority"], "high");
        assert_eq!(alarms[0]["source"], lpc);
        assert_eq!(alarms[0]["state"], "active_unacknowledged");
        let events = stuck
            .said(due + 1_000)
            .into_iter()
            .filter(|line| line.code.as_deref() == Some("bus_held"))
            .count();
        assert_eq!(events, 1);

        for scenario in [Scenario::Unsecured, Scenario::Unarmed] {
            let mut reading = made_up(Address {
                bus: BusWord::Stuck,
                scenario,
                ..Address::default()
            });
            reading.follow_the_bus(due + 1_000);
            assert_eq!(reading.status(due + 1_000)["busy"], json!([lpc]));
            assert_eq!(reading.status(due + 1_000).get("alarms"), None);
        }
    }
}
