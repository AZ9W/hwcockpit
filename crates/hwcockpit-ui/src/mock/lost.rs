// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The emergency rule's source lost while running (ADR-0223), as
//! `--mock-scenario=source-lost`.
//!
//! The processor's temperature the rule follows (`cpu_sensor`) reads nothing
//! from [`LOST_BEFORE_S`] before the mock began, and comes back
//! [`BACK_AFTER_S`] after it; the rule's grace time, [`GRACE_S`], lies after
//! each, as the service's (`SOURCE_LOST_GRACE_S` in
//! `crates/hwcockpit-engine/src/regulation.rs`):
//!
//! - lost: the rule says `source_lost`, the high alarm
//!   `emergency_source_lost` stands for the sensor, and its event is in the
//!   log (`say` in `crates/hwcockpitd/src/alarms.rs`);
//! - its grace time later, ten seconds before the mock began: every output
//!   taken over goes back to its board - `[null, "source_lost"]` in the
//!   frame, `holding: "emergency_source_lost"` - and the event
//!   `lost_source_handback` says so (`announce_yield` in
//!   `crates/hwcockpitd/src/control.rs`);
//! - back, twenty seconds in: the reading again, the alarm cleared and the
//!   event `emergency_source_back`;
//! - its grace time after that, fifty seconds in: the curves take over
//!   again, and the event `lost_source_takeover` ends the hand-back.
//!
//! So a minute shows all of it, and the events page pairs the two
//! beginnings with their ends as they come (`PAIRS` in `events.rs`).

use hwcockpit_ipc::LogEntry;
use serde_json::{Value, json};

/// How long before the mock began the source was lost, in seconds.
pub(crate) const LOST_BEFORE_S: i64 = 40;

/// The rule's grace time, in seconds: after it without a source every
/// output goes back to its board, and after it with the source back the
/// curves take over again.
pub(crate) const GRACE_S: i64 = 30;

/// How long after the mock began the source reads again, in seconds.
pub(crate) const BACK_AFTER_S: i64 = 20;

/// Whether the source reads nothing at second `t`, `started` being the
/// mock's start (both in seconds).
pub(crate) fn lost_at(started: f64, t: f64) -> bool {
    #[expect(clippy::cast_precision_loss, reason = "a few seconds")]
    let (lost, back) = (LOST_BEFORE_S as f64, BACK_AFTER_S as f64);
    t >= started - lost && t < started + back
}

/// Whether every output taken over is with its board at second `t` for want
/// of a source: from the grace time after the loss to the grace time after
/// the source came back.
pub(crate) fn handed_back_at(started: i64, t: i64) -> bool {
    t >= started - LOST_BEFORE_S + GRACE_S && t < started + BACK_AFTER_S + GRACE_S
}

/// Whether the rule is without its source at second `t`.
pub(crate) fn without_source_at(started: i64, t: i64) -> bool {
    t >= started - LOST_BEFORE_S && t < started + BACK_AFTER_S
}

/// A moment `seconds` after the start (before it where negative), in
/// milliseconds.
fn at(started: i64, seconds: i64) -> u64 {
    u64::try_from((started + seconds) * 1000).unwrap_or(0)
}

/// When the source came back, in milliseconds.
pub(crate) fn back_ms(started: i64) -> u64 {
    at(started, BACK_AFTER_S)
}

/// The four events, as far as `now_ms` has come: each written to the
/// Windows event log, the two beginnings whatever the setting says.
pub(crate) fn lines(sensor: &str, started: i64, now_ms: u64) -> Vec<LogEntry> {
    let line = |seconds: i64, level: &str, code: &str, message: &str| LogEntry {
        at: at(started, seconds),
        level: level.to_owned(),
        target: "eventlog".to_owned(),
        message: message.to_owned(),
        code: Some(code.to_owned()),
        fields: format!(r#"sensor="{sensor}""#),
    };
    [
        line(
            -LOST_BEFORE_S,
            "error",
            "emergency_source_lost",
            "the emergency rule has lost its source - it could not take hold now",
        ),
        line(
            GRACE_S - LOST_BEFORE_S,
            "error",
            "lost_source_handback",
            "the emergency rule has had no source for its grace time - every fan goes back to \
             its firmware, a USB device's to full, until the source has delivered for as long \
             again",
        ),
        line(
            BACK_AFTER_S,
            "info",
            "emergency_source_back",
            "the emergency rule has its source back",
        ),
        line(
            BACK_AFTER_S + GRACE_S,
            "info",
            "lost_source_takeover",
            "the emergency rule's source has delivered for its grace time again - the curves \
             decide again",
        ),
    ]
    .into_iter()
    .filter(|line| line.at <= now_ms)
    .collect()
}

/// The rule's high alarm for its source, raised as it was lost.
pub(crate) fn alarm(id: u64, sensor: &str, started: i64) -> Value {
    json!({
        "id": id, "code": "emergency_source_lost", "priority": "high",
        "state": "active_unacknowledged", "since": at(started, -LOST_BEFORE_S),
        "source": sensor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const STARTED: i64 = 1_800_000_000;

    /// The source is gone for a minute around the start, every output with
    /// its board from the grace time after the loss to the grace time after
    /// its return, and the events come at those moments and no sooner.
    #[test]
    fn the_source_goes_and_comes_back_with_the_grace_time_after_each() {
        #[expect(clippy::cast_precision_loss, reason = "seconds since 1970")]
        let started = STARTED as f64;
        assert!(!lost_at(started, started - 41.0));
        assert!(lost_at(started, started));
        assert!(!lost_at(started, started + 20.0));
        assert!(!handed_back_at(STARTED, STARTED - 11));
        assert!(handed_back_at(STARTED, STARTED - 10));
        assert!(handed_back_at(STARTED, STARTED + 49));
        assert!(!handed_back_at(STARTED, STARTED + 50));
        assert!(without_source_at(STARTED, STARTED + 19));
        assert!(!without_source_at(STARTED, STARTED + 20));

        let codes = |now_ms: u64| -> Vec<String> {
            lines("cpu/0/temp/package", STARTED, now_ms)
                .into_iter()
                .filter_map(|line| line.code)
                .collect()
        };
        let start_ms = at(STARTED, 0);
        assert_eq!(
            codes(start_ms),
            ["emergency_source_lost", "lost_source_handback"]
        );
        assert_eq!(codes(start_ms + 50_000).len(), 4);
        assert_eq!(back_ms(STARTED), start_ms + 20_000);
    }
}
