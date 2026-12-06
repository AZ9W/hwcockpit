// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What no frame carries and the pages ask the service for on a clock: the
//! drives and the network interfaces (F-034, F-036) and the programs that
//! hold the most memory (F-035, ADR-0153), each a [`Polled`] source the pages
//! read.
//!
//! One clock per source for the whole window, whichever page draws it: the
//! drives' page and the overview read the same drives, the memory page and
//! the overview the same programs. A page reads a source with
//! [`Inventory::drives`] and the like while it draws; the questions go out
//! through the frame's [`Requests`], and the answers come back to
//! [`Inventory::answered`].

use hwcockpit_ipc::methods::{self, Nothing};
use hwcockpit_ipc::{DriveInfo, DriveList, NetworkInfo, NetworkList, ProgramsBusy, ProgramsHeld};

use crate::bridge::FailureCode;
use crate::polled::{Polled, Turn};
use crate::requests::{Answer, Reply, Requests};

/// How often the drives and the interfaces are asked for, in seconds
/// (`ASK_INTERVAL_MS`): the health values are read once a minute (ADR-0033),
/// and what an interface is moves no faster (ADR-0035).
pub(crate) const ASK_INTERVAL: f64 = 60.0;

/// How often the programs are asked for, in seconds (`PROGRAMS_EVERY_MS`,
/// ADR-0153).
pub(crate) const PROGRAMS_EVERY: f64 = 5.0;

/// How many programs are asked for: the memory page's ten; the overview
/// draws the first five of the same answer (`PROGRAMS_ASKED`).
pub(crate) const PROGRAMS_ASKED: u32 = 10;

/// The service's last word on the programs (`ProgramsAnswer`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum Programs {
    /// Nothing came yet.
    #[default]
    Unanswered,
    /// A service older than the question (`null`): an answer,
    /// not a failure.
    NotKnown,
    /// The list.
    Held(ProgramsHeld),
}

/// The service's last word on the programs that use the processor most
/// (`BusyAnswer`, ADR-0155).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum Busy {
    /// Nothing came yet.
    #[default]
    Unanswered,
    /// A service older than the question.
    NotKnown,
    /// The list, or that it is being measured.
    Listed(ProgramsBusy),
}

/// The window's sources that are asked for on a clock.
#[derive(Debug, Clone)]
pub(crate) struct Inventory {
    drives: Polled<Vec<DriveInfo>>,
    interfaces: Polled<Vec<NetworkInfo>>,
    programs: Polled<Programs>,
    busy: Polled<Busy>,
}

impl Default for Inventory {
    fn default() -> Self {
        Self {
            drives: Polled::new(ASK_INTERVAL, Vec::new()),
            interfaces: Polled::new(ASK_INTERVAL, Vec::new()),
            programs: Polled::new(PROGRAMS_EVERY, Programs::Unanswered),
            busy: Polled::new(PROGRAMS_EVERY, Busy::Unanswered),
        }
    }
}

impl Inventory {
    /// The drives as the service last described them, read in this frame.
    pub(crate) fn drives(&mut self, turn: Turn, requests: &mut Requests) -> &[DriveInfo] {
        if let Some(round) = self.drives.read(turn) {
            requests.ask::<methods::StorageList>(&Nothing {}, Reply::Drives(round));
        }
        self.drives.value()
    }

    /// Whether the drives' question was answered since its clock started,
    /// whatever the answer said (`drives.answered`).
    pub(crate) fn drives_answered(&self) -> bool {
        self.drives.answered()
    }

    /// The network interfaces as the service last described them, read in
    /// this frame.
    pub(crate) fn interfaces(&mut self, turn: Turn, requests: &mut Requests) -> &[NetworkInfo] {
        if let Some(round) = self.interfaces.read(turn) {
            requests.ask::<methods::NetworkListGet>(&Nothing {}, Reply::Interfaces(round));
        }
        self.interfaces.value()
    }

    /// Whether the interfaces' question was answered since its clock
    /// started, whatever the answer said (`interfaces.answered`).
    pub(crate) fn interfaces_answered(&self) -> bool {
        self.interfaces.answered()
    }

    /// The programs that hold the most memory, read in this frame, and
    /// whether anything came back since the clock started. Asked again when
    /// the connection comes back, not with a new layout (`programs`).
    pub(crate) fn programs(&mut self, turn: Turn, requests: &mut Requests) -> (&Programs, bool) {
        let turn = Turn {
            renewed: None,
            ..turn
        };
        if let Some(round) = self.programs.read(turn) {
            requests.ask::<methods::MemoryPrograms>(
                &hwcockpit_ipc::ProgramsAsked {
                    limit: PROGRAMS_ASKED,
                },
                Reply::Programs(round),
            );
        }
        (self.programs.value(), self.programs.answered())
    }

    /// The programs that use the processor most, read in this frame, and
    /// whether anything came back since the clock started (`busy`): asked
    /// every five seconds while the processor's page is drawn, by the same
    /// rules as the memory's.
    pub(crate) fn busy(&mut self, turn: Turn, requests: &mut Requests) -> (&Busy, bool) {
        let turn = Turn {
            renewed: None,
            ..turn
        };
        if let Some(round) = self.busy.read(turn) {
            requests.ask::<methods::ProcessorPrograms>(
                &hwcockpit_ipc::ProgramsAsked {
                    limit: crate::pages::processor::BUSY_ASKED,
                },
                Reply::Busy(round),
            );
        }
        (self.busy.value(), self.busy.answered())
    }

    /// The programs as they stand, without reading them: for laying out a
    /// card before it is drawn in the same frame, which reads them.
    pub(crate) fn programs_seen(&self) -> (&Programs, bool) {
        (self.programs.value(), self.programs.answered())
    }

    /// An answer to one of the inventory's questions; whether it was one.
    #[expect(
        clippy::too_many_lines,
        reason = "every reply the inventory does not take, named one by one"
    )]
    pub(crate) fn answered(&mut self, reply: Reply, answer: &Answer) -> bool {
        match reply {
            Reply::Drives(round) => {
                let drives = answer
                    .as_ref()
                    .ok()
                    .and_then(|value| serde_json::from_value::<DriveList>(value.clone()).ok())
                    .map(|list| list.drives);
                self.drives.landed(round, drives);
            }
            Reply::Interfaces(round) => {
                let interfaces = answer
                    .as_ref()
                    .ok()
                    .and_then(|value| serde_json::from_value::<NetworkList>(value.clone()).ok())
                    .map(|list| list.interfaces);
                self.interfaces.landed(round, interfaces);
            }
            Reply::Programs(round) => {
                let programs = match answer {
                    Ok(value) => serde_json::from_value::<ProgramsHeld>(value.clone())
                        .ok()
                        .map(Programs::Held),
                    Err(failure) if failure.code == FailureCode::MethodNotFound => {
                        Some(Programs::NotKnown)
                    }
                    Err(_) => None,
                };
                self.programs.landed(round, programs);
            }
            Reply::Busy(round) => {
                let busy = match answer {
                    Ok(value) => serde_json::from_value::<ProgramsBusy>(value.clone())
                        .ok()
                        .map(Busy::Listed),
                    Err(failure) if failure.code == FailureCode::MethodNotFound => {
                        Some(Busy::NotKnown)
                    }
                    Err(_) => None,
                };
                self.busy.landed(round, busy);
            }
            Reply::Activated
            | Reply::ActivatedRead
            | Reply::BoardStored
            | Reply::SensorHour(_)
            | Reply::Extremes(_)
            | Reply::EventLines(_)
            | Reply::CurvesStored
            | Reply::CurvesReverted
            | Reply::CurvesReloaded
            | Reply::CurvesChecked(_)
            | Reply::ControlRead(_)
            | Reply::ControlStored(_)
            | Reply::Reclaimed
            | Reply::AlarmsAcknowledged
            | Reply::AlarmReclaimed
            | Reply::ConsentGiven
            | Reply::ConsentElevated
            | Reply::OutputConsentGiven
            | Reply::OutputConsentElevated
            | Reply::Handed(_)
            | Reply::AllFull
            | Reply::Stopping(_)
            | Reply::DriverInstalled(_)
            | Reply::StandingAllowed(_)
            | Reply::FloorTuned(_)
            | Reply::PumpTakenOff(_)
            | Reply::IdentifyStarted
            | Reply::IdentifyCancelled
            | Reply::CalibrationStarted
            | Reply::CalibrationCancelled
            | Reply::ProofStarted
            | Reply::ProofCancelled
            | Reply::ProofElevated
            | Reply::RuleOutRead(_)
            | Reply::RuleOutStored(_)
            | Reply::RuleOutElevated(_)
            | Reply::SetupRead(_)
            | Reply::SetupStored(_)
            | Reply::RecentLines(_)
            | Reply::Facts(_)
            | Reply::WindowBuild
            | Reply::StartTypeSet(_)
            | Reply::LogLevelSet(_)
            | Reply::EventLogSet(_)
            | Reply::RecordingSet(_)
            | Reply::SettingsRead(_)
            | Reply::SettingsStored(_)
            | Reply::Autostart(_)
            | Reply::AutostartSet
            | Reply::AccountSid(_)
            | Reply::AccountNames(_)
            | Reply::Consents(_)
            | Reply::ConsentDecided(_)
            | Reply::ConsentNames(_)
            | Reply::Report(_)
            | Reply::Detailed(_)
            | Reply::InfoBuild
            | Reply::CliBuild
            | Reply::MemoryHeld(_)
            | Reply::Backups(_)
            | Reply::BackupBefore
            | Reply::BackupRestored
            | Reply::BackupReadBack
            | Reply::BackupReverted
            | Reply::Opened
            | Reply::Exported
            | Reply::ImportBase(_)
            | Reply::Imported
            | Reply::ImportReverted
            | Reply::ImportRead
            | Reply::Revealed
            | Reply::Bundled(_)
            | Reply::TextSaved(_)
            | Reply::RecordSaved => {
                return false;
            }
        }
        true
    }

    /// After a frame: a source nobody read stops asking.
    pub(crate) fn settle(&mut self) {
        self.drives.settle();
        self.interfaces.settle();
        self.programs.settle();
        self.busy.settle();
    }

    /// When the next question of a running clock is due, in egui's seconds.
    pub(crate) fn next_due(&self) -> Option<f64> {
        [
            self.drives.next_due(),
            self.interfaces.next_due(),
            self.programs.next_due(),
            self.busy.next_due(),
        ]
        .into_iter()
        .flatten()
        .reduce(f64::min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::Failure;
    use serde_json::json;

    fn turn() -> Turn {
        Turn {
            now: 0.0,
            connected: true,
            renewed: Some(1),
            hidden: false,
        }
    }

    #[test]
    fn a_service_that_does_not_know_the_question_has_answered() {
        let mut inventory = Inventory::default();
        let mut requests = Requests::default();
        let _ = inventory.programs(turn(), &mut requests);
        let asked = requests.take();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].method, "memory.programs");
        assert!(inventory.answered(
            asked[0].reply,
            &Err(Failure::of(FailureCode::MethodNotFound))
        ));
        let (programs, answered) = inventory.programs(turn(), &mut requests);
        assert_eq!(programs, &Programs::NotKnown);
        assert!(answered);
    }

    #[test]
    fn the_drives_come_from_the_list() {
        let mut inventory = Inventory::default();
        let mut requests = Requests::default();
        assert_eq!(inventory.drives(turn(), &mut requests), &[]);
        let asked = requests.take();
        assert_eq!(asked[0].method, "storage.list");
        let drive = DriveInfo {
            prefix: "storage/0".to_owned(),
            ..DriveInfo::default()
        };
        let answer = serde_json::to_value(DriveList {
            drives: vec![drive],
        })
        .expect("a list");
        inventory.answered(asked[0].reply, &Ok(answer));
        let drives = inventory.drives(turn(), &mut requests);
        assert_eq!(drives.len(), 1);
        assert_eq!(drives[0].prefix, "storage/0");
    }

    /// The interfaces answered with one, as `network.list` answers.
    fn one_interface() -> serde_json::Value {
        serde_json::to_value(NetworkList {
            interfaces: vec![NetworkInfo {
                prefix: "network/0".to_owned(),
                ..NetworkInfo::default()
            }],
        })
        .expect("a list")
    }

    /// "asks for the interfaces apart from the drives, once for two readers":
    /// two pages read them in one frame, one question goes out, and nobody
    /// asks for the drives.
    #[test]
    fn the_interfaces_are_asked_for_once_for_two_readers_and_apart_from_the_drives() {
        let mut inventory = Inventory::default();
        let mut requests = Requests::default();
        let _ = inventory.interfaces(turn(), &mut requests);
        let _ = inventory.interfaces(turn(), &mut requests);
        let asked = requests.take();
        let methods: Vec<&str> = asked.iter().map(|request| request.method).collect();
        assert_eq!(methods, ["network.list"]);
        assert!(inventory.answered(asked[0].reply, &Ok(one_interface())));
        assert_eq!(inventory.interfaces(turn(), &mut requests).len(), 1);
        assert!(inventory.interfaces_answered());
        assert_eq!(requests.take(), Vec::new());
    }

    /// "asks nothing more for a layout with the number it already has":
    /// the same layout sent again, as after a reconnect, is no new
    /// enumeration.
    #[test]
    fn a_layout_with_the_number_held_asks_nothing_more() {
        let mut inventory = Inventory::default();
        let mut requests = Requests::default();
        let _ = inventory.drives(turn(), &mut requests);
        let _ = inventory.interfaces(turn(), &mut requests);
        for request in requests.take() {
            inventory.answered(
                request.reply,
                &Ok(json!({ "drives": [], "interfaces": [] })),
            );
        }
        let again = Turn { now: 1.0, ..turn() };
        let _ = inventory.drives(again, &mut requests);
        let _ = inventory.interfaces(again, &mut requests);
        assert_eq!(requests.take(), Vec::new());
    }

    /// "asks for the interfaces once more when the layout's number
    /// changes", and for nothing else.
    #[test]
    fn a_new_layout_number_asks_for_the_interfaces_once_more() {
        let mut inventory = Inventory::default();
        let mut requests = Requests::default();
        let _ = inventory.interfaces(turn(), &mut requests);
        let asked = requests.take();
        inventory.answered(asked[0].reply, &Ok(one_interface()));
        let renewed = Turn {
            now: 1.0,
            renewed: Some(2),
            ..turn()
        };
        let _ = inventory.interfaces(renewed, &mut requests);
        let methods: Vec<&str> = requests
            .take()
            .iter()
            .map(|request| request.method)
            .collect();
        assert_eq!(methods, ["network.list"]);
        let _ = inventory.interfaces(
            Turn {
                now: 2.0,
                ..renewed
            },
            &mut requests,
        );
        assert_eq!(requests.take(), Vec::new());
    }

    /// A turn of the clock at `now`, the window shown and connected.
    fn at(now: f64) -> Turn {
        Turn { now, ..turn() }
    }

    /// The asks of a frame, by their method.
    fn methods(requests: &mut Requests) -> Vec<&'static str> {
        requests
            .take()
            .iter()
            .map(|request| request.method)
            .collect()
    }

    /// The memory's list: one program.
    fn a_list() -> serde_json::Value {
        json!({ "programs": [{ "name": "editor.exe", "processes": 12, "bytes": 1_717_986_918_u64 }], "unread": 0 })
    }

    /// "asks every five seconds while read, and not at all once nobody
    /// reads": the answer goes with the last reader, so a page opened later
    /// says it is loading.
    #[test]
    fn the_programs_are_asked_for_every_five_seconds_while_read_and_not_once_nobody_reads() {
        assert!((PROGRAMS_EVERY - 5.0).abs() < f64::EPSILON);
        let mut inventory = Inventory::default();
        let mut requests = Requests::default();
        let mut asked = 0;
        for second in 0..=15 {
            let _ = inventory.programs(at(f64::from(second)), &mut requests);
            for request in requests.take() {
                assert_eq!(request.method, "memory.programs");
                asked += 1;
                inventory.answered(request.reply, &Ok(a_list()));
            }
            inventory.settle();
        }
        assert_eq!(asked, 4);
        // Nobody reads: the clock stops, and its answer with it.
        inventory.settle();
        for _ in 16..=65 {
            assert_eq!(inventory.next_due(), None);
            inventory.settle();
        }
        assert_eq!(requests.take(), Vec::new());
        assert_eq!(inventory.programs_seen(), (&Programs::Unanswered, false));
    }

    /// "has heard but holds nothing where the first ask fails".
    #[test]
    fn a_first_ask_that_fails_is_heard_and_holds_nothing() {
        let mut inventory = Inventory::default();
        let mut requests = Requests::default();
        let _ = inventory.programs(turn(), &mut requests);
        let asked = requests.take();
        inventory.answered(asked[0].reply, &Err(Failure::of(FailureCode::Timeout)));
        let (programs, answered) = inventory.programs(turn(), &mut requests);
        assert_eq!(programs, &Programs::Unanswered);
        assert!(answered);
    }

    /// "asks with the page's ten, every five seconds, and keeps the
    /// measuring answer until the list comes".
    #[test]
    fn the_processor_s_programs_are_asked_with_ten_and_the_measuring_answer_kept() {
        assert_eq!(crate::pages::processor::BUSY_ASKED, 10);
        let mut inventory = Inventory::default();
        let mut requests = Requests::default();
        let measuring = json!({ "programs": [], "measuring": true });
        let list = json!({ "programs": [{ "name": "dwm.exe", "processes": 1, "share": 2.1 }], "measuring": false });
        let _ = inventory.busy(at(0.0), &mut requests);
        let asked = requests.take();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].method, "processor.programs");
        assert_eq!(asked[0].params, json!({ "limit": 10 }));
        inventory.answered(asked[0].reply, &Ok(measuring.clone()));
        let (busy, _) = inventory.busy(at(1.0), &mut requests);
        assert_eq!(
            busy,
            &Busy::Listed(serde_json::from_value(measuring).expect("an answer"))
        );
        assert_eq!(requests.take(), Vec::new());
        let _ = inventory.busy(at(5.0), &mut requests);
        let asked = requests.take();
        assert_eq!(asked.len(), 1);
        inventory.answered(asked[0].reply, &Ok(list.clone()));
        let (busy, _) = inventory.busy(at(5.1), &mut requests);
        assert_eq!(
            busy,
            &Busy::Listed(serde_json::from_value(list).expect("an answer"))
        );
    }

    /// "asks nothing of the processor while only the memory's list is read,
    /// and the other way round".
    #[test]
    fn each_list_is_asked_for_only_while_it_is_read() {
        let mut inventory = Inventory::default();
        let mut requests = Requests::default();
        let _ = inventory.programs(at(0.0), &mut requests);
        assert_eq!(methods(&mut requests), ["memory.programs"]);
        inventory.settle();
        inventory.settle();
        let _ = inventory.busy(at(1.0), &mut requests);
        assert_eq!(methods(&mut requests), ["processor.programs"]);
    }

    /// "hears a service that does not know the question as an answer", of
    /// the processor's list.
    #[test]
    fn a_service_that_does_not_know_the_processor_s_question_has_answered() {
        let mut inventory = Inventory::default();
        let mut requests = Requests::default();
        let _ = inventory.busy(turn(), &mut requests);
        let asked = requests.take();
        assert!(inventory.answered(
            asked[0].reply,
            &Err(Failure::of(FailureCode::MethodNotFound))
        ));
        let (busy, answered) = inventory.busy(turn(), &mut requests);
        assert_eq!(busy, &Busy::NotKnown);
        assert!(answered);
    }
}
