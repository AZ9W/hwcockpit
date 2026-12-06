// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An output given up on after its writes kept failing (ADR-0223), as
//! `--mock-scenario=undriveable`.
//!
//! The rear case fan's writes failed for longer than the watchdog's patience
//! [`GIVEN_UP_BEFORE_S`] before the mock began, and the service handed it
//! back to its board: the status names it in `undriveable`, its frame's row
//! says `[null, "undriveable"]`, the high alarm `control_undriveable` stands
//! for it unacknowledged, and the event of that name is in the log with
//! where the output stands (`give_up_on` in `crates/hwcockpitd/src/control.rs`).
//! `controls.reclaim` takes it back - the row follows its curve again, the
//! alarm clears and the event `control_driven_again` ends the one before,
//! which the events page pairs into one entry with its length
//! (`MadeUp::reclaim` in `service.rs`).
//!
//! `--mock-scenario=unreached` is the same output given up on whose
//! hand-back nothing confirmed and that full speed does not reach either
//! (decided on 2026-11-18; `Undriveable::Unreached`, `marked_undriveable`
//! in `crates/hwcockpitd/src/control.rs`): its row says
//! `[null, "undriveable_unreached"]`, its alarm carries `unreached`
//! (`Alarm::unreached`), and its event says `stands="unreached"` - taken
//! back the same way.

use hwcockpit_ipc::LogEntry;
use serde_json::{Value, json};

use super::address::Scenario;
use super::machine::output_id;

/// The reason the frame gives the output given up on under `scenario`:
/// `undriveable` for one handed back to its board, `undriveable_unreached`
/// for one whose hand-back nothing confirmed (`UNDRIVEABLE`,
/// `UNDRIVEABLE_UNREACHED` in `crates/hwcockpitd/src/control.rs`).
pub(crate) fn reason(scenario: Scenario) -> &'static str {
    if scenario == Scenario::Unreached {
        "undriveable_unreached"
    } else {
        "undriveable"
    }
}

/// Whether `scenario` starts with the rear case fan given up on.
pub(crate) fn given_up_in(scenario: Scenario) -> bool {
    matches!(scenario, Scenario::Undriveable | Scenario::Unreached)
}

/// How long before the mock began the output was given up on, in seconds.
pub(crate) const GIVEN_UP_BEFORE_S: i64 = 3 * 60;

/// The output given up on: the rear case fan.
pub(crate) fn output() -> String {
    output_id(2)
}

/// The moment it was given up on, in milliseconds, `started` being the
/// mock's start in whole seconds.
fn given_up_ms(started: i64) -> u64 {
    u64::try_from((started - GIVEN_UP_BEFORE_S) * 1000).unwrap_or(0)
}

/// The event the loop wrote as it gave up on the output, written to the
/// Windows event log whatever the setting says (`eventlog::ALWAYS`), with
/// where it stands - `handed_back`, or `unreached` where nothing confirmed
/// the hand-back (`Undriveable::code` in `crates/hwcockpitd/src/machine.rs`).
pub(crate) fn given_up_line(started: i64, unreached: bool) -> LogEntry {
    let stands = if unreached {
        "unreached"
    } else {
        "handed_back"
    };
    LogEntry {
        at: given_up_ms(started),
        level: "error".to_owned(),
        target: "eventlog".to_owned(),
        message: "the writes to an output kept failing - it is given up on and not driven until \
                  it is taken back"
            .to_owned(),
        code: Some("control_undriveable".to_owned()),
        fields: format!(
            r#"control="{}" problem="the chip did not take the write" stands="{stands}""#,
            output()
        ),
    }
}

/// The event that ends it, once somebody took the output back at `now_ms`
/// (`say` in `crates/hwcockpitd/src/alarms.rs`).
pub(crate) fn driven_again_line(now_ms: u64) -> LogEntry {
    LogEntry {
        at: now_ms,
        level: "info".to_owned(),
        target: "eventlog".to_owned(),
        message: "an output given up on is taken back - the curves decide again".to_owned(),
        code: Some("control_driven_again".to_owned()),
        fields: format!(r#"control="{}""#, output()),
    }
}

/// Its high alarm, raised from the frame's row as it was given up on;
/// carrying `unreached` where nothing confirmed the hand-back, as the
/// service's does while its row says so (`Look::unreached` in
/// `crates/hwcockpitd/src/alarms.rs`).
pub(crate) fn alarm(id: u64, started: i64, unreached: bool) -> Value {
    let mut alarm = json!({
        "id": id, "code": "control_undriveable", "priority": "high",
        "state": "active_unacknowledged", "since": given_up_ms(started),
        "source": output(),
    });
    if unreached {
        alarm["unreached"] = json!(true);
    }
    alarm
}
