// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A graphics card's own emergency rule holding (ADR-0253), as
//! `--mock-scenario=card-emergency`.
//!
//! The card's core climbed past its rule's entry in the minutes before the
//! mock began and stays there (`card_temp` in `machine.rs`); its rule took
//! hold [`HELD_BEFORE_S`] before the start, the processor cool and its own
//! rule armed. Every output the profile regulates runs at 100 % with the
//! reason `emergency`, as for the processor's rule; the status says
//! `emergency` beside `emergency_state: "armed"` and names the card's
//! temperature in `emergency_devices` (`Board::status` in
//! `crates/hwcockpitd/src/ipc/board.rs`); the high alarm `emergency` stands
//! unacknowledged with that temperature as its `source` (`looks` in
//! `crates/hwcockpitd/src/alarms.rs`); and the log holds the event
//! `device_emergency_on` with the field `sensor` (`announce_devices` in
//! `crates/hwcockpitd/src/control.rs`). `system.info` describes the card's
//! rule as it always does (`rule.rs`, `devices`), so the band over every
//! page names the card, its entry and the way to its page, and the
//! overview's tag explains the emergency by the card and its exit.

use hwcockpit_ipc::LogEntry;
use serde_json::{Value, json};

use super::machine::GPU_CORE;

/// How long before the mock began the card's rule took hold, in seconds.
pub(crate) const HELD_BEFORE_S: i64 = 50;

/// How many outputs the rule moved as it took hold: the four the profile
/// regulates, as under `--mock-scenario=emergency`.
const MOVED: usize = 4;

/// The temperature the card's rule watches: its core's.
pub(crate) fn source() -> &'static str {
    GPU_CORE
}

/// The moment the rule took hold, in milliseconds, `started` being the
/// mock's start in whole seconds.
fn held_ms(started: i64) -> u64 {
    u64::try_from((started - HELD_BEFORE_S) * 1000).unwrap_or(0)
}

/// The event the loop wrote as the card's rule took hold and moved the
/// outputs, as the processor's `emergency_on` is written.
pub(crate) fn line(started: i64) -> LogEntry {
    LogEntry {
        at: held_ms(started),
        level: "warn".to_owned(),
        target: "eventlog".to_owned(),
        message: "a device reached its own limit, and its emergency rule took hold - every \
                  regulated control runs at full or is back with its own automatic"
            .to_owned(),
        code: Some("device_emergency_on".to_owned()),
        fields: format!(r#"sensor="{}" controls={MOVED}"#, source()),
    }
}

/// Its high alarm, raised in the same pass, the card's temperature as its
/// source.
pub(crate) fn alarm(id: u64, started: i64) -> Value {
    json!({
        "id": id, "code": "emergency", "priority": "high",
        "state": "active_unacknowledged", "since": held_ms(started),
        "source": source(),
    })
}
