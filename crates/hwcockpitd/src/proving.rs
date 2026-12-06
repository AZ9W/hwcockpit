// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a proof run leaves behind (ADR-0173): its record, and - when it passed -
//! the chip proven on this machine.
//!
//! The run itself is a job on the calibration bench (`calibrating.rs`); this
//! is what it knows of the machine and what it writes at the end.
//!
//! # The record
//!
//! A text file in the shape of the first proof's record
//! (`docs/03-hardware/register-dumps/`, ADR-0100): the chip, the board's
//! names, the output, the bytes saved before the takeover, the four parts and
//! the result. Written whether the run passed or not - a failed one says at
//! which part. It names no person and no computer: no account, no machine
//! name, no serial number, only the hardware that is the evidence. It goes
//! into the service's `logs` folder, which every user may read, and travels
//! in the last `proof.progress` for the window to offer saving; the service
//! sends nothing anywhere itself (AGENTS.md, rule 7).
//!
//! # A USB device's run (ADR-0182)
//!
//! The same run proves a USB cooler or fan controller - one output, driven,
//! handed back, the fan measured by the device's own speed reading of that
//! channel. What it proves is that device, by its model and a fingerprint of
//! its serial number ([`Witness::device`]); the record names the model and
//! no serial number.

use std::fmt::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

use hwcockpit_engine::backend::OriginalState;
use hwcockpit_engine::model::{ControlId, Duty, SensorId};
use hwcockpit_engine::proof::{Abort, Outcome};
use tracing::{info, warn};

use crate::proven::{Board, DeviceProof, Entry, Proven};

/// What a proof run knows of the machine, taken when it was asked for.
#[derive(Debug, Clone)]
pub(crate) struct Witness {
    /// The chip, as detection named it.
    pub(crate) model: String,
    /// What its outputs' identifiers start with.
    pub(crate) prefix: String,
    /// What writing to it rests on, as the protocol says it.
    pub(crate) writing: String,
    /// The board its firmware names.
    pub(crate) board: Board,
    /// Where a passed proof is kept.
    pub(crate) proven: Proven,
    /// Where the record goes: the service's `logs` folder; none where there
    /// is no data directory.
    pub(crate) logs: Option<std::path::PathBuf>,
    /// For a USB device, its identity (`Identity::word` in
    /// `hwcockpit_hw::controller::writing`): what a passed run proves, in place
    /// of a chip on a board. `None` for a chip.
    pub(crate) device: Option<String>,
}

/// The service's `logs` folder, where a record goes - as preparing secured it,
/// and none where it could not (`folders.rs`, ADR-0221).
pub(crate) fn logs_folder() -> Option<std::path::PathBuf> {
    let logs = crate::folders::kept().and_then(|prepared| prepared.logs.clone());
    if logs.is_none() {
        warn!("no log folder of the service's own - a proof's record is not kept");
    }
    logs
}

/// How a run ended, for the record.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Ending {
    /// Passed.
    Passed(Outcome),
    /// Stopped by the procedure.
    Failed(Abort),
    /// Stopped from outside or by the service, by this code.
    Stopped(String),
}

/// What happened along the way, for the record.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Notes {
    /// The bytes saved before the takeover, once there were any.
    pub(crate) saved: Option<OriginalState>,
    /// Why the hand-back could not be checked, where it could not.
    pub(crate) unchecked: Option<String>,
}

/// What a record says first: the hardware, the output and when.
fn header(
    witness: &Witness,
    (control, tachometer): (&ControlId, &SensorId),
    now: SystemTime,
) -> String {
    let mut text = String::new();
    let board = if witness.board.maker.is_empty() && witness.board.product.is_empty() {
        "(the firmware names none)".to_owned()
    } else {
        format!("{} {}", witness.board.maker, witness.board.product)
            .trim()
            .to_owned()
    };
    let _ = writeln!(text, "# Proof run {} (ADR-0173)", witness.model);
    let _ = writeln!(text, "#");
    if witness.device.is_some() {
        // A USB device is its own evidence; the board it is plugged into says
        // nothing of it (ADR-0182).
        let _ = writeln!(text, "# Device:   {}, {}", witness.model, witness.prefix);
        let _ = writeln!(text, "#           written on: {}", witness.writing);
    } else {
        let _ = writeln!(text, "# Chip:     {}, {}", witness.model, witness.prefix);
        let _ = writeln!(text, "#           written on: {}", witness.writing);
        let _ = writeln!(text, "# Board:    {board}");
    }
    let _ = writeln!(text, "# Output:   {control}");
    let _ = writeln!(text, "# Measured: {tachometer}");
    let _ = writeln!(
        text,
        "# Run:      {} UTC, hwcockpitd {}",
        stamp(now),
        env!("CARGO_PKG_VERSION")
    );
    let _ = writeln!(text);
    text
}

/// The record of one run.
pub(crate) fn record(
    witness: &Witness,
    (control, tachometer, duty): (&ControlId, &SensorId, Duty),
    notes: &Notes,
    ending: &Ending,
    now: SystemTime,
) -> String {
    let mut text = header(witness, (control, tachometer), now);

    let _ = writeln!(text, "## 1 - watched while the board regulates it");
    match ending {
        Ending::Passed(outcome) => {
            let _ = writeln!(
                text,
                "speed:  {:.0} rpm, wobbling by {:.0}",
                outcome.before_rpm, outcome.wobble_rpm
            );
        }
        Ending::Failed(Abort::DidNotMove { before, .. } | Abort::DidNotReturn { before, .. }) => {
            let _ = writeln!(text, "speed:  {before:.0} rpm");
        }
        // Said rather than left blank: a run that stopped before its speeds
        // were compared keeps none, and an empty section read as a fault of
        // the record (the test machine's run of 2026-10-19).
        _ => {
            let _ = writeln!(
                text,
                "speed:  not kept - the run stopped before its speeds were compared"
            );
        }
    }
    let _ = writeln!(text);

    let _ = writeln!(text, "## 2 - taken over and driven");
    let _ = writeln!(text, "duty:   {:.0} %", duty.percent());
    match &notes.saved {
        Some(saved) => {
            let _ = writeln!(text, "kind:   {}", saved.kind);
            for (address, value) in &saved.bytes {
                let _ = writeln!(text, "saved:  0x{address:04X} = 0x{value:02X}");
            }
        }
        None => {
            let _ = writeln!(text, "saved:  nothing - the output was never taken over");
        }
    }
    match ending {
        Ending::Passed(outcome) => {
            let _ = writeln!(text, "speed:  {:.0} rpm", outcome.driven_rpm);
        }
        Ending::Failed(Abort::DidNotMove { driven, .. }) => {
            let _ = writeln!(text, "speed:  {driven:.0} rpm");
        }
        _ => {}
    }
    let _ = writeln!(text);

    let _ = writeln!(text, "## 3 - handed back");
    match (ending, &notes.unchecked) {
        (_, Some(problem)) => {
            let _ = writeln!(text, "check:  could not be read - {problem}");
        }
        (Ending::Passed(_) | Ending::Failed(Abort::DidNotReturn { .. }), None) => {
            let _ = writeln!(
                text,
                "check:  every byte the hand-back puts back is in its register again"
            );
        }
        (Ending::Failed(Abort::NotAsFound), None) => {
            let _ = writeln!(
                text,
                "check:  FAILED - a byte the hand-back puts back is not in its register"
            );
        }
        _ => {
            let _ = writeln!(text, "check:  not reached");
        }
    }
    let _ = writeln!(text);

    let _ = writeln!(text, "## 4 - the board regulates it again");
    match ending {
        Ending::Passed(outcome) => {
            let _ = writeln!(text, "speed:  {:.0} rpm", outcome.after_rpm);
        }
        Ending::Failed(Abort::DidNotReturn { after, .. }) => {
            let _ = writeln!(text, "speed:  {after:.0} rpm - not back where it stood");
        }
        _ => {
            let _ = writeln!(text, "not reached");
        }
    }
    let _ = writeln!(text);

    let result = match ending {
        Ending::Passed(_) => "PASSED".to_owned(),
        Ending::Failed(abort) => format!("FAILED - {abort}"),
        Ending::Stopped(code) => format!("STOPPED - {code}"),
    };
    let _ = writeln!(text, "result: {result}");
    text
}

/// Keeps a record in the service's `logs` folder, and says under which name.
/// A record that cannot be written is said in the log; the window still has
/// it in the message.
pub(crate) fn keep(record: &str, witness: &Witness, now: SystemTime) -> Option<String> {
    // The chip's last segment, `it8688e`; a USB device's slug and number,
    // `kraken-x-0`, whose last segment alone would be a bare number.
    let stem = if witness.device.is_some() {
        witness
            .prefix
            .strip_prefix("hid/")
            .unwrap_or(witness.prefix.as_str())
            .replace('/', "-")
    } else {
        witness
            .prefix
            .rsplit('/')
            .next()
            .unwrap_or(witness.prefix.as_str())
            .to_owned()
    };
    let name = format!("proof-{stem}-{}.txt", stamp(now).replace([' ', ':'], "-"));
    let folder = witness.logs.as_ref()?;
    match crate::folders::write_fresh(&folder.join(&name), record.as_bytes()) {
        Ok(()) => {
            info!(file = name.as_str(), "proof record written");
            Some(name)
        }
        Err(problem) => {
            warn!(problem = %problem, "the proof's record could not be written");
            None
        }
    }
}

/// Keeps a passed proof: the chip - or the USB device - is proven on this
/// machine from now on. Returns whether it was kept.
pub(crate) fn lift(witness: &Witness, control: &ControlId, now: SystemTime) -> bool {
    if let Some(identity) = &witness.device {
        let proof = DeviceProof {
            identity: identity.clone(),
            model: witness.model.clone(),
            output: control.as_str().to_owned(),
            date: stamp(now).chars().take(10).collect(),
        };
        return match witness.proven.add_device(proof) {
            Ok(()) => {
                info!(
                    device = witness.model.as_str(),
                    "proof passed - the device is proven on this machine"
                );
                true
            }
            Err(problem) => {
                warn!(problem = %problem, "proof passed, but it could not be kept");
                false
            }
        };
    }
    let entry = Entry {
        prefix: witness.prefix.clone(),
        model: witness.model.clone(),
        maker: witness.board.maker.clone(),
        product: witness.board.product.clone(),
        output: control.as_str().to_owned(),
        date: stamp(now).chars().take(10).collect(),
    };
    match witness.proven.add(entry) {
        Ok(()) => {
            info!(
                chip = witness.model.as_str(),
                "proof passed - the chip is proven on this machine"
            );
            true
        }
        Err(problem) => {
            warn!(problem = %problem, "proof passed, but it could not be kept");
            false
        }
    }
}

/// `YYYY-MM-DD HH:MM` in UTC.
pub(crate) fn stamp(now: SystemTime) -> String {
    let seconds = now
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let rest = seconds % 86_400;
    let (year, month, day) = civil(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        rest / 3600,
        rest % 3600 / 60
    )
}

/// The calendar date of a day counted from 1970-01-01, in the proleptic
/// Gregorian calendar.
fn civil(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let day_of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (
        year,
        u32::try_from(month).unwrap_or(1),
        u32::try_from(day).unwrap_or(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn witness() -> Witness {
        Witness {
            model: "ITE IT8688E".to_owned(),
            prefix: "lpc/it8688e".to_owned(),
            writing: "unproven".to_owned(),
            board: Board {
                maker: "Gigabyte".to_owned(),
                product: "Z390 UD".to_owned(),
            },
            proven: Proven::default(),
            logs: None,
            device: None,
        }
    }

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    #[test]
    fn the_stamp_is_the_utc_date_and_minute() {
        assert_eq!(stamp(at(0)), "1970-01-01 00:00");
        // 2026-10-18 14:03:27 UTC.
        assert_eq!(stamp(at(1_792_332_207)), "2026-10-18 14:03");
        // A leap day.
        assert_eq!(stamp(at(1_709_164_800)), "2024-02-29 00:00");
    }

    /// The record of a passed run names the chip, the board, the bytes and
    /// the four parts - and nothing about whose machine it is.
    #[test]
    fn a_passed_run_is_recorded_part_by_part() {
        let control = ControlId::new("lpc/it8688e/control/1").expect("id");
        let tachometer = SensorId::new("lpc/it8688e/fan/1").expect("id");
        let notes = Notes {
            saved: Some(OriginalState {
                kind: "superio-ite-v1".to_owned(),
                bytes: vec![(0x16, 0x81), (0x6B, 0x40), (0x13, 0x00)],
            }),
            unchecked: None,
        };
        let text = record(
            &witness(),
            (&control, &tachometer, Duty::new(100.0)),
            &notes,
            &Ending::Passed(Outcome {
                duty: Duty::new(100.0),
                before_rpm: 812.0,
                wobble_rpm: 14.0,
                driven_rpm: 1840.0,
                after_rpm: 805.0,
            }),
            at(1_792_332_207),
        );
        for line in [
            "# Board:    Gigabyte Z390 UD",
            "speed:  812 rpm, wobbling by 14",
            "saved:  0x0016 = 0x81",
            "speed:  1840 rpm",
            "every byte the hand-back puts back is in its register again",
            "speed:  805 rpm",
            "result: PASSED",
        ] {
            assert!(text.contains(line), "{line:?} missing from\n{text}");
        }
    }

    /// A USB device's run names the device and no board, and a pass proves
    /// that device.
    #[test]
    fn a_usb_device_s_run_names_the_device_and_proves_it() {
        let mut witness = witness();
        witness.model = "NZXT Kraken X".to_owned();
        witness.prefix = "hid/kraken-x/0".to_owned();
        witness.device = Some("1E71:170E:0123456789ABCDEF".to_owned());
        let control = ControlId::new("hid/kraken-x/0/control/0").expect("id");
        let tachometer = SensorId::new("hid/kraken-x/0/fan/0").expect("id");
        let text = record(
            &witness,
            (&control, &tachometer, Duty::new(100.0)),
            &Notes::default(),
            &Ending::Stopped("cancelled".to_owned()),
            at(0),
        );
        assert!(
            text.contains("# Device:   NZXT Kraken X, hid/kraken-x/0"),
            "{text}"
        );
        assert!(!text.contains("# Board:"), "{text}");
        assert!(
            !text.contains("0123456789ABCDEF"),
            "no fingerprint in the record"
        );
        let scratch = crate::testing::Scratch::new();
        witness.logs = Some(scratch.path().to_path_buf());
        let kept = keep(&text, &witness, at(0)).expect("written");
        assert_eq!(kept, "proof-kraken-x-0-1970-01-01-00-00.txt");

        assert!(lift(&witness, &control, at(0)));
        assert!(witness.proven.holds_device("1E71:170E:0123456789ABCDEF"));
        assert!(
            !witness.proven.holds("hid/kraken-x/0", &witness.board),
            "a device, not a chip"
        );
    }

    /// A run that left a byte behind says so at the third part.
    #[test]
    fn a_failed_hand_back_is_recorded_as_such() {
        let control = ControlId::new("lpc/it8688e/control/1").expect("id");
        let tachometer = SensorId::new("lpc/it8688e/fan/1").expect("id");
        let text = record(
            &witness(),
            (&control, &tachometer, Duty::new(100.0)),
            &Notes::default(),
            &Ending::Failed(Abort::NotAsFound),
            at(0),
        );
        assert!(text.contains("check:  FAILED"), "{text}");
        assert!(text.contains("result: FAILED"), "{text}");
    }
}
