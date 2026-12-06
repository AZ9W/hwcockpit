// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The proof run the window is looking at (ADR-0173): an unproven chip, proven
//! on this machine with one of its outputs.
//!
//! Built like the calibration and the identification, and for the same
//! reasons. There is at most one run on the whole machine - and none while a
//! calibration or an identification runs, because all three drive a fan - and
//! it announces itself to every window whoever started it. So there is one
//! instance here too (`State::proofs`), fed by the service's word rather than
//! by the button that may or may not have started it: the model keeps the
//! last word (`Model::proof`), and [`Proofs::follow`] takes each new one. The
//! output's row and the dialog both look at the same run.
//!
//! The first run of what it proves on this machine's model takes the right to
//! manage (ADR-0262). A window without it starts that run through the command
//! line run elevated ([`Proofs::begin_elevated`]), and follows it as it follows
//! any run: by the service's word, which the service sends every session that
//! has greeted (`push_what_changed` in
//! `crates/hwcockpitd/src/ipc/transport.rs`) - the command line's exit code
//! says the end only where no word of the run came. Where the service refuses a
//! start the window sent itself for that right - an output the window did not
//! take for a first run -, the next press on it goes the command line's way too
//! ([`Proofs::asks_manage`]).
//!
//! What a run that passes changes is not written here. The service lifts
//! the mark on this machine itself, and says so where it says the mark: the
//! layout's outputs lose `writing: "unproven"`, the status's `unchecked`
//! lets them go, and `system.info` calls the chip `proven`. The window
//! follows those as it follows them anyway; this module only keeps the run
//! and its record until the dialog lets go of them.
//!
//! The record is saved where somebody puts it (`save`):
//! Windows' save dialog in the real window (`Errand::SaveRecord`), the
//! demo's documents under `--mock`; where it went, or why it did not, the
//! dialog says.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::collections::{BTreeMap, BTreeSet};

use hwcockpit_ipc::methods::{self, Nothing};
use hwcockpit_ipc::{
    ChipInfo, ControlInfo, GraphicsInfo, ProofProgress, ProofStart, ProofState, UsbDevice,
};

use crate::bridge::Failure;
use crate::requests::{Answer, Errand, Reply, Requests};

/// The four parts of a run, in the order the service goes through them
/// (`PARTS`; `crates/hwcockpit-engine/src/proof.rs`): watched while the board
/// has the output, driven, handed back, watched again.
pub const PARTS: [&str; 4] = ["before", "driven", "handing_back", "returning"];

/// The part a code names, where it is one this build knows.
pub fn known_part(code: Option<&str>) -> Option<&'static str> {
    code.and_then(|code| PARTS.iter().find(|each| **each == code).copied())
}

/// Where a run stands, as far as this window can tell (`ProofRunState`):
/// the states of a calibration, for the same reasons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Starting,
    Running,
    Done,
    Aborted,
    Lost,
    Refused,
}

/// One proof run, from the press or the first word to its end
/// (`ProofRun`).
#[derive(Debug, Clone)]
pub struct Run {
    pub control: String,
    pub tachometer: Option<String>,
    /// Started from this window, which decides what a lost connection means.
    pub mine: bool,
    /// Started from this window through the command line run elevated
    /// (`begin_elevated`, ADR-0262): its lease is the command line's, so a
    /// connection this window lost does not end it, and a refusal is the
    /// command line's end, said as such.
    pub elevated: bool,
    pub state: RunState,
    /// The latest part this build knows: a part a newer service adds leaves
    /// the one before it standing.
    pub part: Option<&'static str>,
    /// The duty applied in the latest cycle, while the output is driven.
    pub duty: Option<f64>,
    /// The speed read in the latest cycle.
    pub rpm: Option<f64>,
    /// At the end: the speed while the board had it, how far it wobbled,
    /// the speed driven, and - where it passed - once the board had it
    /// again.
    pub before: Option<f64>,
    /// How far it wobbled: kept as the store keeps it; the dialog does not
    /// say it.
    pub wobble: Option<f64>,
    pub driven: Option<f64>,
    pub after: Option<f64>,
    pub problem: Option<String>,
    pub refusal: Option<Failure>,
    /// At the end, passed or not: the record, and the name of the copy the
    /// service keeps in its `logs` folder.
    pub record: Option<String>,
    pub record_file: Option<String>,
}

impl Run {
    /// Whether it is still under way.
    pub fn under_way(&self) -> bool {
        matches!(self.state, RunState::Starting | RunState::Running)
    }

    /// A run this window hears about without having started it
    /// (`overheard`).
    fn overheard(control: &str) -> Self {
        Self {
            control: control.to_owned(),
            tachometer: None,
            mine: false,
            elevated: false,
            state: RunState::Running,
            part: None,
            duty: None,
            rpm: None,
            before: None,
            wobble: None,
            driven: None,
            after: None,
            problem: None,
            refusal: None,
            record: None,
            record_file: None,
        }
    }
}

/// How far a part of the checklist has got (`Stand`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stand {
    Done,
    Current,
    Pending,
}

/// The checklist of a run under way (`checklist`): every part in order, the
/// ones before the current part done and the ones after it pending; all
/// four pending before the first word.
pub fn checklist(part: Option<&str>) -> [(&'static str, Stand); 4] {
    let at = part.and_then(|part| PARTS.iter().position(|each| *each == part));
    let mut list = [("", Stand::Pending); 4];
    for (index, each) in PARTS.iter().enumerate() {
        let stand = match at {
            Some(at) if index < at => Stand::Done,
            Some(at) if index == at => Stand::Current,
            _ => Stand::Pending,
        };
        list[index] = (each, stand);
    }
    list
}

/// The chip an output belongs to: the one whose prefix its identifier starts
/// with (`chip_of`; `trial_of` in
/// `crates/hwcockpitd/src/ipc/handlers/calibration.rs`).
pub fn chip_of<'a>(chips: &'a [ChipInfo], control: &str) -> Option<&'a ChipInfo> {
    chips
        .iter()
        .find(|chip| control.starts_with(&format!("{}/", chip.prefix)))
}

/// The USB device an output belongs to, by name (`device_of`, ADR-0182): the
/// device whose prefix the identifier starts with, else the output's own name;
/// nothing for an output not under `hid/`.
pub fn device_of(usb: &[UsbDevice], control: &ControlInfo) -> Option<String> {
    if !control.id.starts_with("hid/") {
        return None;
    }
    let device = usb.iter().find(|each| {
        each.prefix
            .as_deref()
            .is_some_and(|prefix| control.id.starts_with(&format!("{prefix}/")))
    });
    Some(device.map_or_else(|| control.name.clone(), |device| device.name.clone()))
}

/// The graphics card a cooler belongs to, by the driver's name (`card_of`,
/// ADR-0188), else the output's own name; nothing for an output not under
/// `gpu/`.
pub fn card_of(graphics: &[GraphicsInfo], control: &ControlInfo) -> Option<String> {
    if !control.id.starts_with("gpu/") {
        return None;
    }
    let card = graphics
        .iter()
        .find(|each| control.id.starts_with(&format!("{}/", each.prefix)));
    Some(card.map_or_else(|| control.name.clone(), |card| card.name.clone()))
}

/// The window's proof runs (`Proofs`).
#[derive(Debug, Default)]
pub struct Proofs {
    /// The run in view: under way, or over and not dismissed.
    pub run: Option<Run>,
    /// The output whose dialog is open.
    pub open: Option<String>,
    /// Why the last attempt to cancel did not get through.
    pub cancel_failure: Option<Failure>,
    /// Whether Windows' save dialog is up, waiting for a place for the
    /// record; where it was saved; why not.
    pub saving: bool,
    pub saved: Option<String>,
    pub save_failure: Option<Failure>,
    /// The service's last word taken in, so that each is taken once.
    seen: Option<ProofProgress>,
    /// A start not answered yet; a cancel waits for it.
    pending: bool,
    /// A cancel asked while the start was not answered yet.
    cancel_after: bool,
    /// The speed sensor picked by hand in an output's dialog, by output, with
    /// what it was picked over - the stored pairing or the suggested
    /// tachometer, as the dialog works it out (`dialogs/proof.rs`). Held here
    /// rather than in egui's memory, and through a window closed to the tray,
    /// which draws a window opened from the tray in a new egui context
    /// (ADR-0226).
    picks: BTreeMap<String, (String, String)>,
    /// The outputs whose run the service refused this window for the right
    /// to manage ([`Proofs::asks_manage`]): kept for the window's life, so
    /// that a dialog closed and opened again still knows.
    manage_asked: BTreeSet<String>,
}

impl Proofs {
    /// Whether the service refused this window's own start of a run on
    /// `control` for the right to manage (ADR-0262): a first run the window did
    /// not take for one, on an output marked otherwise than `unproven` -
    /// `unassigned` among them (ADR-0228). The next press then goes through the
    /// command line elevated, as for a marked output; asking the service again
    /// would only be refused again (decided on 2026-11-16).
    pub fn asks_manage(&self, control: &str) -> bool {
        self.manage_asked.contains(control)
    }

    /// What a window opened anew from the tray starts with: nothing of the
    /// last one's runs and questions (`shell::State::reopen`), but the
    /// speed sensors picked by hand (ADR-0226).
    #[must_use]
    pub fn reopened(&mut self) -> Self {
        Self {
            picks: std::mem::take(&mut self.picks),
            ..Self::default()
        }
    }

    /// The speed sensor picked by hand in `control`'s dialog, while what it
    /// was picked over is still `basis`; nothing once that has changed.
    pub fn picked(&self, control: &str, basis: &str) -> Option<&str> {
        self.picks
            .get(control)
            .filter(|(over, _)| over == basis)
            .map(|(_, sensor)| sensor.as_str())
    }

    /// Keeps `sensor`, picked by hand in `control`'s dialog over `basis`.
    pub fn pick(&mut self, control: &str, basis: String, sensor: String) {
        self.picks.insert(control.to_owned(), (basis, sensor));
    }

    /// Whether any proof run is under way on this machine, as far as is
    /// known (`busy`).
    pub fn busy(&self) -> bool {
        self.run.as_ref().is_some_and(Run::under_way)
    }

    /// Whether a proof run of some other output stands in the way
    /// (`busy_elsewhere`).
    pub fn busy_elsewhere(&self, control: &str) -> bool {
        self.busy() && self.run.as_ref().is_some_and(|run| run.control != control)
    }

    /// Opens the dialog of one output (`show`): an ended run of another
    /// output has nothing to say in it.
    pub fn show(&mut self, control: &str) {
        if self
            .run
            .as_ref()
            .is_some_and(|run| !run.under_way() && run.control != control)
        {
            self.dismiss();
        }
        self.cancel_failure = None;
        self.open = Some(control.to_owned());
    }

    /// Closes the dialog (`close`): a run under way carries on without it,
    /// one that has ended has been seen and goes with its record.
    pub fn close(&mut self) {
        self.open = None;
        self.cancel_failure = None;
        self.dismiss();
    }

    /// Lets go of a run that has ended, and of what became of its record
    /// (`dismiss`).
    pub fn dismiss(&mut self) {
        if self.run.as_ref().is_some_and(|run| !run.under_way()) {
            self.run = None;
        }
        if !self.busy() {
            self.saved = None;
            self.save_failure = None;
        }
    }

    /// Takes in what the model has heard since the last frame: the service's
    /// word of a run, and a connection that went.
    pub fn follow(&mut self, progress: Option<&ProofProgress>, connected: bool) {
        if let Some(progress) = progress
            && self.seen.as_ref() != Some(progress)
        {
            self.seen = Some(progress.clone());
            self.progress(progress);
        }
        if !connected && let Some(run) = self.run.as_mut().filter(|run| run.under_way()) {
            run.state = RunState::Lost;
        }
    }

    /// Asks the service to prove the chip of one output, measured by one
    /// tachometer (`begin`): shown as starting before the answer, not while
    /// a run is under way already.
    pub fn begin(&mut self, control: &str, tachometer: Option<&str>, requests: &mut Requests) {
        if self.busy() {
            return;
        }
        self.cancel_failure = None;
        self.saved = None;
        self.save_failure = None;
        self.run = Some(Run {
            tachometer: tachometer.map(str::to_owned),
            mine: true,
            state: RunState::Starting,
            ..Run::overheard(control)
        });
        self.pending = true;
        requests.ask::<methods::ProofStartRun>(
            &ProofStart {
                control: control.to_owned(),
                tachometer: tachometer.map(str::to_owned),
            },
            Reply::ProofStarted,
        );
    }

    /// Starts the run through the command line run elevated (`begin_elevated`,
    /// ADR-0262): the first run of what it proves on this machine's model, from
    /// a window without the right to manage -
    /// `hwcockpit-cli prove <output> [--tachometer <sensor>]`, one prompt.
    /// Shown as starting, as a start asked of the service is; from there the
    /// service's `proof.progress`, which every session that has greeted hears,
    /// carries it on, and the command line's end is taken only where no word of
    /// the run came (`Reply::ProofElevated`). Nothing waits for that end: a
    /// cancel goes out at once, as for a run somebody else started.
    pub fn begin_elevated(
        &mut self,
        control: &str,
        tachometer: Option<&str>,
        requests: &mut Requests,
    ) {
        if self.busy() {
            return;
        }
        self.cancel_failure = None;
        self.saved = None;
        self.save_failure = None;
        self.run = Some(Run {
            tachometer: tachometer.map(str::to_owned),
            mine: true,
            elevated: true,
            state: RunState::Starting,
            ..Run::overheard(control)
        });
        requests.run(
            Errand::Prove {
                control: control.to_owned(),
                tachometer: tachometer.map(str::to_owned),
            },
            Reply::ProofElevated,
        );
    }

    /// Stops the run under way, whoever started it (`cancel`): after an
    /// unanswered start has been answered.
    pub fn cancel(&mut self, requests: &mut Requests) {
        self.cancel_failure = None;
        if self.pending {
            self.cancel_after = true;
            return;
        }
        if self.busy() {
            requests.ask::<methods::ProofCancel>(&Nothing {}, Reply::ProofCancelled);
        }
    }

    /// Whether this answer is one of the store's.
    pub fn asks(reply: Reply) -> bool {
        matches!(
            reply,
            Reply::ProofStarted | Reply::ProofCancelled | Reply::ProofElevated | Reply::RecordSaved
        )
    }

    /// Writes the record of the run in view to a file somebody picks
    /// (`save`): the text that came with the run's last event, under the
    /// name the service kept its own copy under, so the two can be matched.
    pub fn save(&mut self, requests: &mut Requests) {
        let Some(run) = &self.run else { return };
        let Some(record) = &run.record else { return };
        if self.saving {
            return;
        }
        self.saving = true;
        self.save_failure = None;
        requests.run(
            Errand::SaveRecord {
                text: record.clone(),
                name: run.record_file.clone().unwrap_or_default(),
            },
            Reply::RecordSaved,
        );
    }

    /// The service's answer to a start or a cancel.
    pub fn answered(&mut self, reply: Reply, answer: &Answer, requests: &mut Requests) {
        match reply {
            Reply::ProofStarted => {
                self.pending = false;
                match answer {
                    Ok(started) => {
                        // The sensor the service measures by, which is the
                        // one asked for or, where none was, the one it took.
                        if let Some(run) =
                            self.run.as_mut().filter(|run| run.mine && run.under_way())
                            && let Some(tachometer) = started
                                .get("tachometer")
                                .and_then(serde_json::Value::as_str)
                        {
                            run.tachometer = Some(tachometer.to_owned());
                        }
                    }
                    Err(failure) => {
                        if let Some(run) = self.run.as_mut().filter(|run| run.mine) {
                            if run.state == RunState::Starting {
                                if failure.said() == "needs_manage" {
                                    self.manage_asked.insert(run.control.clone());
                                }
                                run.state = RunState::Refused;
                                run.refusal = Some(failure.clone());
                            } else if run.state == RunState::Running {
                                // The words already under way belong to a run
                                // somebody else started first.
                                run.mine = false;
                            }
                        }
                    }
                }
                if std::mem::take(&mut self.cancel_after) && self.busy() {
                    requests.ask::<methods::ProofCancel>(&Nothing {}, Reply::ProofCancelled);
                }
            }
            // The command line's end, where it was run elevated (ADR-0262).
            // Once a word of the run came, the service's words say its end,
            // whatever order the two arrive in - and a command line still
            // running at the end of its patience is no failure: the run goes
            // on, and so does following it. Where no word came, the end is the
            // command line's: passed for its code 0, and for every other end
            // not started, said by why.
            Reply::ProofElevated => {
                if let Some(run) = self
                    .run
                    .as_mut()
                    .filter(|run| run.mine && run.elevated && run.state == RunState::Starting)
                {
                    match answer {
                        Ok(_) => run.state = RunState::Done,
                        Err(failure) => {
                            run.state = RunState::Refused;
                            run.refusal = Some(failure.clone());
                        }
                    }
                }
            }
            Reply::ProofCancelled => match answer {
                Ok(_) => {
                    // A request the service's loop had not picked up yet is
                    // dropped without a word: the end is written down here.
                    if let Some(run) = self
                        .run
                        .as_mut()
                        .filter(|run| run.state == RunState::Starting)
                    {
                        run.state = RunState::Aborted;
                        run.problem = Some("cancelled".to_owned());
                    }
                }
                Err(failure) => self.cancel_failure = Some(failure.clone()),
            },
            // A dialog closed without a choice is a change of mind and says
            // nothing, as for a report.
            Reply::RecordSaved => {
                self.saving = false;
                match answer {
                    Ok(serde_json::Value::String(path)) => self.saved = Some(path.clone()),
                    Ok(_) => {}
                    Err(failure) => self.save_failure = Some(failure.clone()),
                }
            }
            _ => {}
        }
    }

    fn progress(&mut self, progress: &ProofProgress) {
        let current = self.run.clone();
        // A final word that names no output can only be about the run under
        // way.
        if progress.control.is_empty() {
            if let Some(current) = current.filter(Run::under_way)
                && progress.state != ProofState::Running
            {
                self.ended(current, progress);
            }
            return;
        }
        // This window's own request is on its way: news of another output is
        // the end of a run that is over, or one that got there first.
        if current
            .as_ref()
            .is_some_and(|run| run.state == RunState::Starting && run.control != progress.control)
        {
            return;
        }
        // A word for a run that has ended is the beginning of the next one.
        let run = current
            .filter(|run| run.control == progress.control && run.under_way())
            .unwrap_or_else(|| Run::overheard(&progress.control));
        if progress.state == ProofState::Running {
            let part = known_part(progress.part.as_deref());
            self.run = Some(Run {
                state: RunState::Running,
                part: part.or(run.part),
                // Only while driven: the other parts apply no duty.
                duty: progress.duty.map(f64::from),
                rpm: progress.rpm.map(f64::from).or(run.rpm),
                ..run
            });
        } else {
            self.ended(run, progress);
        }
    }

    /// The end of a run, as the service reports it.
    fn ended(&mut self, run: Run, progress: &ProofProgress) {
        let done = progress.state == ProofState::Done;
        self.run = Some(Run {
            state: if done {
                RunState::Done
            } else {
                RunState::Aborted
            },
            duty: None,
            before: progress.before_rpm.map(f64::from),
            wobble: progress.wobble_rpm.map(f64::from),
            driven: progress.driven_rpm.map(f64::from),
            after: progress.after_rpm.map(f64::from),
            problem: if done { None } else { progress.problem.clone() },
            record: progress.record.clone(),
            record_file: progress.record_file.clone(),
            ..run
        });
    }
}

#[cfg(test)]
mod tests {
    //! as far as the store goes without the file dialog.

    use super::*;
    use crate::bridge::FailureCode;
    use serde_json::{Value, json};

    fn progress(value: Value) -> ProofProgress {
        serde_json::from_value(value).expect("progress")
    }

    fn started() -> (Proofs, Requests) {
        let mut proofs = Proofs::default();
        let mut requests = Requests::default();
        proofs.begin(
            "lpc/nct6798d/pwm/1",
            Some("lpc/nct6798d/fan/1"),
            &mut requests,
        );
        (proofs, requests)
    }

    #[test]
    fn the_checklist_ticks_off_what_came_before_the_current_part_and_nothing_after_it() {
        assert_eq!(PARTS, ["before", "driven", "handing_back", "returning"]);
        assert!(
            checklist(None)
                .iter()
                .all(|(_, stand)| *stand == Stand::Pending)
        );
        assert_eq!(
            checklist(Some("handing_back")).map(|(_, stand)| stand),
            [Stand::Done, Stand::Done, Stand::Current, Stand::Pending]
        );
        assert_eq!(known_part(Some("driven")), Some("driven"));
        assert_eq!(known_part(Some("cooling_down")), None);
        assert_eq!(known_part(None), None);
    }

    #[test]
    fn the_chip_is_the_one_whose_prefix_the_output_starts_with() {
        let chips: Vec<ChipInfo> = serde_json::from_value(json!([
            { "prefix": "lpc/nct6798d", "model": "NCT6798D", "writable": true, "trust": "measured" },
            { "prefix": "lpc/nct6798", "model": "Lookalike", "writable": true, "trust": "measured" },
        ]))
        .expect("chips");
        assert_eq!(
            chip_of(&chips, "lpc/nct6798d/pwm/1").map(|chip| chip.model.as_str()),
            Some("NCT6798D")
        );
        assert!(chip_of(&chips, "gpu/nvidia/0/cooler/0").is_none());
    }

    #[test]
    fn a_device_and_a_card_are_found_by_their_prefix_or_named_by_the_output() {
        let control = |id: &str, name: &str| -> ControlInfo {
            serde_json::from_value(json!({ "id": id, "name": name, "min_duty": 0, "supports_zero": true, "stopping_needs_release": false, "writable": true }))
                .expect("a control")
        };
        let usb: Vec<UsbDevice> = serde_json::from_value(json!([
            { "name": "NZXT Kraken X", "prefix": "hid/kraken-x/0", "vendor_id": 7793, "product_id": 5902 },
            { "name": "NZXT GRID+ V3", "absent": "not_read", "vendor_id": 7793, "product_id": 5905 },
        ]))
        .expect("devices");
        let kraken = control("hid/kraken-x/0/control/0", "NZXT Kraken X Fans");
        assert_eq!(device_of(&usb, &kraken).as_deref(), Some("NZXT Kraken X"));
        assert_eq!(
            device_of(&[], &kraken).as_deref(),
            Some("NZXT Kraken X Fans")
        );
        let lookalike = control("hid/kraken-x/01/control/0", "Other Fans");
        assert_eq!(device_of(&usb, &lookalike).as_deref(), Some("Other Fans"));
        assert_eq!(device_of(&usb, &control("lpc/x/pwm/0", "x")), None);
        let card = control("gpu/nvidia/0/cooler/0", "GPU Cooler");
        assert_eq!(card_of(&[], &card).as_deref(), Some("GPU Cooler"));
        assert_eq!(card_of(&[], &kraken), None);
    }

    #[test]
    fn it_asks_for_the_output_and_the_sensor_chosen_and_takes_the_one_measured_by() {
        let (mut proofs, mut requests) = started();
        let asked = requests.take();
        assert_eq!(asked[0].method, "proof.start");
        assert_eq!(
            asked[0].params,
            json!({ "control": "lpc/nct6798d/pwm/1", "tachometer": "lpc/nct6798d/fan/1" })
        );
        proofs.answered(
            Reply::ProofStarted,
            &Ok(json!({ "control": "lpc/nct6798d/pwm/1", "tachometer": "lpc/nct6798d/fan/2", "duty": 100 })),
            &mut requests,
        );
        assert_eq!(
            proofs.run.as_ref().and_then(|run| run.tachometer.clone()),
            Some("lpc/nct6798d/fan/2".to_owned())
        );
        // Nothing more while one is under way.
        proofs.begin("lpc/nct6798d/pwm/2", None, &mut requests);
        assert_eq!(requests.take(), Vec::new());
    }

    #[test]
    fn it_follows_the_parts_the_speed_and_the_duty_while_driven() {
        let (mut proofs, mut requests) = started();
        proofs.answered(Reply::ProofStarted, &Ok(json!({})), &mut requests);
        proofs.follow(
            Some(&progress(json!({ "control": "lpc/nct6798d/pwm/1", "state": "running", "part": "before", "rpm": 900 }))),
            true,
        );
        let run = proofs.run.clone().expect("a run");
        assert_eq!(
            (run.state, run.part, run.duty, run.rpm),
            (RunState::Running, Some("before"), None, Some(900.0))
        );
        proofs.follow(
            Some(&progress(json!({ "control": "lpc/nct6798d/pwm/1", "state": "running", "part": "driven", "duty": 100, "rpm": 1500 }))),
            true,
        );
        let run = proofs.run.clone().expect("a run");
        assert_eq!(
            (run.part, run.duty, run.rpm),
            (Some("driven"), Some(100.0), Some(1500.0))
        );
        // A part a newer service names leaves the last one known standing.
        proofs.follow(
            Some(&progress(json!({ "control": "lpc/nct6798d/pwm/1", "state": "running", "part": "cooling_down" }))),
            true,
        );
        let run = proofs.run.clone().expect("a run");
        assert_eq!((run.part, run.rpm), (Some("driven"), Some(1500.0)));
    }

    #[test]
    fn it_ends_with_the_figures_and_the_record_passed_or_not() {
        let (mut proofs, mut requests) = started();
        proofs.answered(Reply::ProofStarted, &Ok(json!({})), &mut requests);
        proofs.follow(
            Some(&progress(json!({
                "control": "lpc/nct6798d/pwm/1", "state": "done",
                "before_rpm": 900, "wobble_rpm": 12, "driven_rpm": 1500, "after_rpm": 905,
                "record": "# HardwareCockpit proof run", "record_file": "proof-nct6798d-2026-10-18-14-03.txt"
            }))),
            true,
        );
        let run = proofs.run.clone().expect("a run");
        assert_eq!(run.state, RunState::Done);
        assert_eq!(
            (run.before, run.driven, run.after),
            (Some(900.0), Some(1500.0), Some(905.0))
        );
        assert_eq!(run.record.as_deref(), Some("# HardwareCockpit proof run"));
        assert!(!proofs.busy());

        let (mut proofs, mut requests) = started();
        proofs.answered(Reply::ProofStarted, &Ok(json!({})), &mut requests);
        proofs.follow(
            Some(&progress(json!({
                "control": "lpc/nct6798d/pwm/1", "state": "aborted", "problem": "did_not_move",
                "before_rpm": 900, "driven_rpm": 905, "record": "x"
            }))),
            true,
        );
        let run = proofs.run.clone().expect("a run");
        assert_eq!(run.state, RunState::Aborted);
        assert_eq!(run.problem.as_deref(), Some("did_not_move"));
        assert_eq!(run.record.as_deref(), Some("x"));
    }

    /// The record a run ended with is saved under the service's name for
    /// it; nothing is said when the file dialog was closed, and why when the
    /// file was not written.
    #[test]
    fn the_record_is_saved_under_the_service_s_name_for_it() {
        let (mut proofs, mut requests) = started();
        // Nothing to save before the run has ended with a record.
        proofs.save(&mut requests);
        assert_eq!(requests.take_errands(), []);
        proofs.answered(Reply::ProofStarted, &Ok(json!({})), &mut requests);
        proofs.follow(
            Some(&progress(json!({
                "control": "lpc/nct6798d/pwm/1", "state": "done",
                "record": "# HardwareCockpit proof run", "record_file": "proof-nct6798d-2026-10-18-14-03.txt"
            }))),
            true,
        );
        proofs.save(&mut requests);
        proofs.save(&mut requests);
        assert_eq!(
            requests.take_errands(),
            [(
                Errand::SaveRecord {
                    text: "# HardwareCockpit proof run".to_owned(),
                    name: "proof-nct6798d-2026-10-18-14-03.txt".to_owned(),
                },
                Reply::RecordSaved
            )]
        );
        assert!(proofs.saving);
        let path = r"C:\Users\demo\Documents\proof-nct6798d-2026-10-18-14-03.txt";
        proofs.answered(Reply::RecordSaved, &Ok(json!(path)), &mut requests);
        assert_eq!(proofs.saved.as_deref(), Some(path));
        assert!(!proofs.saving);

        // Closed without a choice: nothing said.
        proofs.saved = None;
        proofs.save(&mut requests);
        proofs.answered(Reply::RecordSaved, &Ok(Value::Null), &mut requests);
        assert_eq!(proofs.saved, None);
        assert!(proofs.save_failure.is_none());
        // Not written: why.
        proofs.save(&mut requests);
        proofs.answered(
            Reply::RecordSaved,
            &Err(Failure::of(FailureCode::WriteFailed)),
            &mut requests,
        );
        assert_eq!(
            proofs.save_failure.as_ref().map(|failure| failure.code),
            Some(FailureCode::WriteFailed)
        );
    }

    #[test]
    fn a_refusal_a_run_of_somebody_else_and_a_lost_connection_are_said() {
        let (mut proofs, mut requests) = started();
        proofs.answered(
            Reply::ProofStarted,
            &Err(Failure {
                data: Some(json!({ "reason": "driven" })),
                ..Failure::of(FailureCode::Unsupported)
            }),
            &mut requests,
        );
        let run = proofs.run.clone().expect("a run");
        assert_eq!(run.state, RunState::Refused);
        assert_eq!(
            run.refusal.map(|failure| failure.code),
            Some(FailureCode::Unsupported)
        );

        let mut proofs = Proofs::default();
        proofs.follow(
            Some(&progress(
                json!({ "control": "lpc/nct6798d/pwm/0", "state": "running", "part": "before" }),
            )),
            true,
        );
        let run = proofs.run.clone().expect("a run");
        assert!(!run.mine);
        assert!(proofs.busy_elsewhere("lpc/nct6798d/pwm/1"));
        assert!(!proofs.busy_elsewhere("lpc/nct6798d/pwm/0"));
        proofs.follow(None, false);
        assert_eq!(proofs.run.map(|run| run.state), Some(RunState::Lost));
    }

    #[test]
    fn a_cancel_waits_for_its_start_and_writes_down_a_run_the_loop_had_not_picked_up() {
        let (mut proofs, mut requests) = started();
        proofs.cancel(&mut requests);
        assert_eq!(
            requests.take().len(),
            1,
            "the start alone: the cancel waits"
        );
        proofs.answered(Reply::ProofStarted, &Ok(json!({})), &mut requests);
        assert_eq!(requests.take()[0].method, "proof.cancel");
        proofs.answered(
            Reply::ProofCancelled,
            &Ok(json!({ "cancelled": true })),
            &mut requests,
        );
        let run = proofs.run.clone().expect("a run");
        assert_eq!(
            (run.state, run.problem.as_deref()),
            (RunState::Aborted, Some("cancelled"))
        );

        let (mut proofs, mut requests) = started();
        proofs.answered(Reply::ProofStarted, &Ok(json!({})), &mut requests);
        let _ = requests.take();
        proofs.follow(
            Some(&progress(
                json!({ "control": "lpc/nct6798d/pwm/1", "state": "running", "part": "before" }),
            )),
            true,
        );
        proofs.cancel(&mut requests);
        proofs.answered(
            Reply::ProofCancelled,
            &Err(Failure::of(FailureCode::Timeout)),
            &mut requests,
        );
        assert_eq!(
            proofs.cancel_failure.map(|failure| failure.code),
            Some(FailureCode::Timeout)
        );
    }

    /// "cancels a run under way": once the driven part has come, a cancel
    /// goes out, once.
    #[test]
    fn cancels_a_run_under_way() {
        let (mut proofs, mut requests) = started();
        proofs.answered(Reply::ProofStarted, &Ok(json!({})), &mut requests);
        let _ = requests.take();
        proofs.follow(
            Some(&progress(json!({
                "control": "lpc/nct6798d/pwm/1", "state": "running", "part": "driven",
                "rpm": 1400, "duty": 100
            }))),
            true,
        );
        proofs.cancel(&mut requests);
        assert_eq!(
            requests
                .take()
                .iter()
                .map(|request| request.method)
                .collect::<Vec<_>>(),
            ["proof.cancel"]
        );
    }

    /// ADR-0262, decided on 2026-11-16: a start the service refuses for the
    /// right to manage - an output not marked `unproven`, here one marked
    /// `unassigned` - is remembered for that output, through a dialog closed
    /// and opened again; a refusal for the right to operate, one of another
    /// output, and the command line's own refusal are not.
    #[test]
    fn a_start_refused_for_manage_sends_the_next_press_through_the_command_line() {
        const OUTPUT: &str = "lpc/nct6798d/pwm/2";
        let manage = Failure::with(FailureCode::Unauthorized, json!({ "required": "manage" }));
        let mut proofs = Proofs::default();
        let mut requests = Requests::default();
        assert!(!proofs.asks_manage(OUTPUT));

        // Refused for the right to operate: no reason to go elevated.
        proofs.begin(OUTPUT, None, &mut requests);
        proofs.answered(
            Reply::ProofStarted,
            &Err(Failure::of(FailureCode::Unauthorized)),
            &mut requests,
        );
        assert!(!proofs.asks_manage(OUTPUT));
        proofs.close();

        proofs.show(OUTPUT);
        proofs.begin(OUTPUT, None, &mut requests);
        proofs.answered(Reply::ProofStarted, &Err(manage.clone()), &mut requests);
        assert!(proofs.asks_manage(OUTPUT));
        assert!(!proofs.asks_manage("lpc/nct6798d/pwm/1"));
        proofs.close();
        proofs.show(OUTPUT);
        assert!(proofs.asks_manage(OUTPUT));

        // The command line's own end is not the service refusing this
        // window: it leaves the set as it was.
        let (mut elevated, mut requests) = started_elevated();
        elevated.answered(Reply::ProofElevated, &Err(manage), &mut requests);
        assert!(!elevated.asks_manage("lpc/nct6798d/pwm/1"));
    }

    /// ADR-0262: a first run from a window without the right to manage is the
    /// command line's - one errand, `prove` with the output and the sensor
    /// chosen, and nothing asked of the service.
    fn started_elevated() -> (Proofs, Requests) {
        let mut proofs = Proofs::default();
        let mut requests = Requests::default();
        proofs.begin_elevated(
            "lpc/nct6798d/pwm/1",
            Some("lpc/nct6798d/fan/1"),
            &mut requests,
        );
        (proofs, requests)
    }

    /// ADR-0262: the elevated start is one errand and no request; the run is
    /// followed by the service's words as any run - the command line's end,
    /// arriving while the run is under way, changes nothing, nor does a command
    /// line still running at the end of its patience; the service's last word
    /// ends it with its figures and its record, and an end of the command line
    /// after that leaves it so.
    #[test]
    fn without_manage_a_first_run_is_the_command_line_s_and_followed_by_the_service_s_word() {
        let (mut proofs, mut requests) = started_elevated();
        assert_eq!(requests.take(), Vec::new());
        assert_eq!(
            requests.take_errands(),
            [(
                Errand::Prove {
                    control: "lpc/nct6798d/pwm/1".to_owned(),
                    tachometer: Some("lpc/nct6798d/fan/1".to_owned()),
                },
                Reply::ProofElevated
            )]
        );
        let run = proofs.run.clone().expect("a run");
        assert_eq!(
            (run.state, run.mine, run.elevated),
            (RunState::Starting, true, true)
        );
        assert!(Proofs::asks(Reply::ProofElevated));

        proofs.follow(
            Some(&progress(json!({ "control": "lpc/nct6798d/pwm/1", "state": "running", "part": "driven", "duty": 100, "rpm": 1500 }))),
            true,
        );
        let run = proofs.run.clone().expect("a run");
        assert_eq!((run.state, run.mine), (RunState::Running, true));
        proofs.answered(
            Reply::ProofElevated,
            &Err(Failure::of(FailureCode::Timeout)),
            &mut requests,
        );
        proofs.answered(
            Reply::ProofElevated,
            &Err(Failure::of(FailureCode::ElevatedFailed)),
            &mut requests,
        );
        assert_eq!(
            proofs.run.as_ref().map(|run| run.state),
            Some(RunState::Running)
        );

        proofs.follow(
            Some(&progress(json!({
                "control": "lpc/nct6798d/pwm/1", "state": "done",
                "before_rpm": 900, "driven_rpm": 1500, "after_rpm": 905, "record": "x"
            }))),
            true,
        );
        proofs.answered(Reply::ProofElevated, &Ok(Value::Null), &mut requests);
        let run = proofs.run.clone().expect("a run");
        assert_eq!(run.state, RunState::Done);
        assert_eq!(
            (run.before, run.driven, run.record.as_deref()),
            (Some(900.0), Some(1500.0), Some("x"))
        );
        assert_eq!(requests.take(), Vec::new(), "nothing asked of the service");
    }

    /// ADR-0262: where no word of the run came, the command line's end says it -
    /// a declined prompt or any other end not started, with why; code 0
    /// passed.
    #[test]
    fn where_no_word_came_the_command_line_s_end_says_it() {
        let (mut proofs, mut requests) = started_elevated();
        proofs.answered(
            Reply::ProofElevated,
            &Err(Failure::of(FailureCode::Declined)),
            &mut requests,
        );
        let run = proofs.run.clone().expect("a run");
        assert_eq!(run.state, RunState::Refused);
        assert_eq!(
            run.refusal.map(|failure| failure.code),
            Some(FailureCode::Declined)
        );
        assert!(run.elevated);

        let (mut proofs, mut requests) = started_elevated();
        proofs.answered(Reply::ProofElevated, &Ok(Value::Null), &mut requests);
        assert_eq!(proofs.run.map(|run| run.state), Some(RunState::Done));
    }

    /// ADR-0262: a run started elevated is cancelled at once, with the right to
    /// operate - nothing waits for the command line.
    #[test]
    fn a_run_started_elevated_is_cancelled_at_once() {
        let (mut proofs, mut requests) = started_elevated();
        let _ = requests.take_errands();
        proofs.follow(
            Some(&progress(
                json!({ "control": "lpc/nct6798d/pwm/1", "state": "running", "part": "before" }),
            )),
            true,
        );
        proofs.cancel(&mut requests);
        assert_eq!(
            requests
                .take()
                .iter()
                .map(|request| request.method)
                .collect::<Vec<_>>(),
            ["proof.cancel"]
        );
    }

    #[test]
    fn closing_lets_go_of_a_run_that_ended_and_its_receipt_and_keeps_one_under_way() {
        let (mut proofs, mut requests) = started();
        proofs.show("lpc/nct6798d/pwm/1");
        proofs.close();
        assert!(proofs.busy(), "a run under way carries on");
        proofs.answered(Reply::ProofStarted, &Ok(json!({})), &mut requests);
        proofs.follow(
            Some(&progress(
                json!({ "control": "lpc/nct6798d/pwm/1", "state": "done", "record": "x" }),
            )),
            true,
        );
        proofs.saved = Some("C:\\x.txt".to_owned());
        proofs.show("lpc/nct6798d/pwm/1");
        assert!(proofs.run.is_some(), "its own end stays in its dialog");
        proofs.close();
        assert!(proofs.run.is_none());
        assert_eq!((proofs.saved.clone(), proofs.open.clone()), (None, None));
        // An ended run of another output goes as the dialog opens.
        let (mut proofs, mut requests) = started();
        proofs.answered(
            Reply::ProofStarted,
            &Err(Failure::of(FailureCode::Busy)),
            &mut requests,
        );
        proofs.show("lpc/nct6798d/pwm/2");
        assert!(proofs.run.is_none());
    }
}
