// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit prove` - proving the chip, or the USB device, on this machine
//! (ADR-0173; ADR-0182).
//!
//! The service watches the output while its board or its device regulates
//! it, drives it well away from where it stands, hands it back, checks that
//! what the hand-back puts back is there again - every byte in its register
//! for a chip, what the device held for a device -, and watches the board or
//! the device take it over. This end asks for it, keeps the lease alive, and
//! says how each part went and where the record lies, in the words of the
//! output it runs on (`words::of_a_device`). Ctrl+C is a `proof.cancel`,
//! after which the service hands the fan back - as with `hwcockpit calibrate`.
//!
//! Unlike the window, which offers the run only on a chip of an unproven
//! family and on a USB device that waits for its proof,
//! this takes any output the service may write: a chip proven already is
//! proved again, which is how a changed write path is checked on a machine.
//!
//! The first run of what it proves on this machine's model takes the right to
//! manage; a run of what is proven here already stays with operate (ADR-0262).
//! The service judges which it is; refused for the right, this says so and ends
//! with its own exit code, [`UNAUTHORIZED`] - a window without the right runs
//! this command elevated and follows the run by the service's `proof.progress`,
//! which every session hears.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::time::{Duration, Instant};

use hwcockpit_ipc::exit_code::UNAUTHORIZED;
use hwcockpit_ipc::{Client, ClientError, Transport};
use hwcockpit_ipc::{ProofCancelled, ProofProgress, ProofStarted, ProofState};
use hwcockpit_platform::service::{Stopping, on_console_stop};
use serde_json::{Value, json};

use crate::calibrate::Asked;
use crate::connection::{ANSWER_WITHIN, Problem};
use crate::consent::wants_manage;
use crate::words::{Deed, speech};

/// How often the lease is renewed while nothing else is said.
const PING_EVERY: Duration = Duration::from_secs(3);

/// Asks for the proof run, follows it, and says how it ended.
pub(crate) fn prove<T: Transport>(client: &mut Client<T>, asked: &Asked) -> Result<(), Problem> {
    let mut params = json!({ "control": asked.control });
    if let Some(tachometer) = &asked.tachometer {
        params["tachometer"] = json!(tachometer);
    }
    let started: ProofStarted = match client.call("proof.start", params, ANSWER_WITHIN) {
        Ok(started) => started,
        Err(ClientError::Refused(error)) if wants_manage(&error) => {
            let words = speech();
            eprintln!("{}", words.needs_right(Deed::Prove));
            eprintln!("{}", words.then_as_administrator(None));
            return Err(Problem::Ending(UNAUTHORIZED));
        }
        Err(other) => return Err(other.into()),
    };
    for line in opening(&started) {
        say!("{line}");
    }

    let words = speech();
    let stopping = Stopping::new();
    if on_console_stop(&stopping).is_err() {
        eprintln!("{}", words.ctrl_c_hard_fan());
    }

    let mut last_word = Instant::now();
    let mut cancelled_at: Option<Instant> = None;
    let mut part: Option<String> = None;
    loop {
        if stopping.asked() && cancelled_at.is_none() {
            let _: ProofCancelled = client.call("proof.cancel", json!({}), ANSWER_WITHIN)?;
            cancelled_at = Some(Instant::now());
        }
        if cancelled_at.is_some_and(|at| at.elapsed() > ANSWER_WITHIN) {
            eprintln!("{}", words.cancel_unconfirmed());
            return Err(Problem::Failed);
        }
        if last_word.elapsed() >= PING_EVERY {
            let _: Value = client.call("session.ping", json!({}), ANSWER_WITHIN)?;
            last_word = Instant::now();
        }

        let Some(notification) = client.next_notification(Duration::from_millis(500))? else {
            continue;
        };
        if notification.method != "proof.progress" {
            continue;
        }
        let Ok(progress) = serde_json::from_value::<ProofProgress>(notification.params) else {
            continue;
        };
        if progress.control != started.control {
            continue;
        }
        if progress.state != ProofState::Running {
            return ended(&progress);
        }
        // Each part once, as it begins.
        if progress.part.is_some() && progress.part != part {
            part.clone_from(&progress.part);
            if let Some(said) = progress
                .part
                .as_deref()
                .and_then(|code| words.proof_part(code, &progress.control))
            {
                say!("  {said}");
            }
        }
    }
}

/// What is said once the service has agreed to the run: which output, and
/// what happens to it - watched while the board or the device has it, driven
/// and handed back.
fn opening(started: &ProofStarted) -> [String; 3] {
    speech().proof_opening(&started.control, &started.tachometer, started.duty)
}

/// A line of the end, and where it goes.
#[derive(Debug, PartialEq, Eq)]
enum Line {
    /// To the standard output.
    Said(String),
    /// To the error stream.
    Problem(String),
}

/// Says how it ended, and where the record lies.
fn ended(progress: &ProofProgress) -> Result<(), Problem> {
    for line in ending(progress) {
        match line {
            Line::Said(text) => say!("{text}"),
            Line::Problem(text) => eprintln!("{text}"),
        }
    }
    if progress.state == ProofState::Done {
        Ok(())
    } else {
        Err(Problem::Failed)
    }
}

/// The lines of the end, in order, in the words of the output it ran on.
fn ending(progress: &ProofProgress) -> Vec<Line> {
    let words = speech();
    let control = progress.control.as_str();
    let mut lines = vec![Line::Said(String::new())];
    if progress.state == ProofState::Done {
        lines.push(Line::Said(words.proof_passed_line(&words.proof_passed(
            progress.before_rpm.unwrap_or_default(),
            progress.driven_rpm.unwrap_or_default(),
            progress.after_rpm.unwrap_or_default(),
            control,
        ))));
        lines.push(Line::Said(words.proof_passed_why(control).to_owned()));
    } else {
        let why = progress
            .problem
            .as_deref()
            .map(|problem| words.proof_problem(problem, control));
        lines.push(Line::Problem(words.proof_failed(why.as_deref())));
    }
    if let Some(file) = &progress.record_file {
        lines.push(Line::Said(words.proof_record(file)));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHIP: &str = "lpc/nct6687d/control/0";
    const DEVICE: &str = "hid/kraken-x/0/control/0";

    fn started(control: &str) -> ProofStarted {
        ProofStarted {
            control: control.to_owned(),
            tachometer: control.replace("/control/", "/fan/"),
            duty: 82.4,
        }
    }

    fn passed(control: &str) -> ProofProgress {
        ProofProgress {
            control: control.to_owned(),
            state: ProofState::Done,
            before_rpm: Some(1180.0),
            driven_rpm: Some(1840.4),
            after_rpm: Some(1176.0),
            record_file: Some("proof.txt".to_owned()),
            ..ProofProgress::default()
        }
    }

    fn failed(control: &str, problem: &str) -> ProofProgress {
        ProofProgress {
            control: control.to_owned(),
            state: ProofState::Aborted,
            problem: Some(problem.to_owned()),
            ..ProofProgress::default()
        }
    }

    fn said(text: &str) -> Line {
        Line::Said(text.to_owned())
    }

    /// ADR-0262: a first run refused for want of the right to manage ends
    /// with the exit code of its own, `UNAUTHORIZED`, before anything is
    /// followed; any other refusal of the start goes to the common report,
    /// a failure as before.
    #[test]
    fn a_first_run_refused_for_the_right_to_manage_ends_with_its_own_code() {
        use crate::consent::tests::{answering, wanting_manage};
        let asked = Asked {
            control: CHIP.to_owned(),
            tachometer: None,
        };
        let mut refused = answering(Err(wanting_manage()));
        assert!(matches!(
            prove(&mut refused, &asked),
            Err(Problem::Ending(UNAUTHORIZED))
        ));
        let mut busy = answering(Err(hwcockpit_ipc::RpcError::with_data(
            hwcockpit_ipc::error_code::BUSY,
            "busy",
            json!({ "running": CHIP }),
        )));
        assert!(matches!(
            prove(&mut busy, &asked),
            Err(Problem::Conversation(ClientError::Refused(_)))
        ));
        assert!(
            speech()
                .needs_right(Deed::Prove)
                .ends_with("darf nur eine Sitzung mit dem Recht „Verwalten“.")
        );
    }

    /// The start names who has the output while it is watched: the board at a
    /// chip's output, the device at a USB device's (ADR-0182).
    #[test]
    fn the_start_names_the_board_or_the_device() {
        assert_eq!(
            opening(&started(CHIP))[1],
            "Erst sieht HardwareCockpit dem Mainboard zu, dann fährt es den Ausgang auf 82 % und gibt"
        );
        let device = opening(&started(DEVICE));
        assert_eq!(
            device[0],
            "hid/kraken-x/0/control/0 wird nachgewiesen, gemessen an hid/kraken-x/0/fan/0."
        );
        assert_eq!(
            device[1],
            "Erst sieht HardwareCockpit dem Gerät zu, dann fährt es den Ausgang auf 82 % und gibt"
        );
    }

    /// A pass at a chip's output says every byte came back and lifts the
    /// chip's mark.
    #[test]
    fn a_chip_s_pass_is_said_of_the_chip() {
        assert_eq!(
            ending(&passed(CHIP)),
            [
                said(""),
                said(
                    "Nachweis bestanden: 1180 -> 1840 U/min, jedes Byte zurück, wieder bei 1176 U/min."
                ),
                said(speech().proof_passed_why(CHIP)),
                said("Protokoll: %ProgramData%\\HardwareCockpit\\logs\\proof.txt"),
            ]
        );
        assert!(speech().proof_passed_why(CHIP).contains("„Chip ungeprüft“"));
    }

    /// A pass at a USB device's output says it went back to the device -
    /// no byte, no chip - and lifts the device's mark.
    #[test]
    fn a_device_s_pass_is_said_of_the_device() {
        let lines = ending(&passed(DEVICE));
        assert_eq!(
            lines,
            [
                said(""),
                said(
                    "Nachweis bestanden: 1180 -> 1840 U/min, dem Gerät zurückgegeben, wieder bei 1176 U/min."
                ),
                said(
                    "Auf diesem Rechner ist das Schreiben an diesem Gerät damit nachgewiesen: keine Marke „Gerät ungeprüft“, und HardwareCockpit regelt seine Ausgänge, wie das Profil es verlangt."
                ),
                said("Protokoll: %ProgramData%\\HardwareCockpit\\logs\\proof.txt"),
            ]
        );
        for line in &lines {
            let (Line::Said(text) | Line::Problem(text)) = line;
            assert!(!text.contains("Chip") && !text.contains("Byte"), "{text}");
        }
    }

    /// A failure at a USB device's output leaves the device unchecked, and
    /// goes to the error stream; one without a reason ends where it is.
    #[test]
    fn a_device_s_failure_is_said_of_the_device() {
        assert_eq!(
            ending(&failed(DEVICE, "did_not_return")),
            [
                said(""),
                Line::Problem(
                    "Nachweis nicht bestanden: Nach der Rückgabe ist die Drehzahl nicht zurückgekehrt – das Gerät hat den Ausgang offenbar nicht wieder übernommen. Das Gerät bleibt ungeprüft."
                        .to_owned()
                ),
            ]
        );
        assert_eq!(
            ending(&failed(CHIP, "did_not_move"))[1],
            Line::Problem(
                "Nachweis nicht bestanden: Die Drehzahl ist dem Ausgang nicht deutlich gefolgt, oder in die falsche Richtung. Der Chip bleibt ungeprüft."
                    .to_owned()
            )
        );
        let mut silent = failed(DEVICE, "");
        silent.problem = None;
        assert_eq!(
            ending(&silent),
            [
                said(""),
                Line::Problem("Nachweis nicht bestanden.".to_owned())
            ]
        );
    }
}
