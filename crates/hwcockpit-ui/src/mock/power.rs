// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How the made-up Windows' power plan and mode go (`--mock-power=`,
//! ADR-0210), as `--mock-power=switches`.
//!
//! The plan "Ausbalanciert", its mode switched to best performance twenty
//! minutes before the mock started, and every [`SWITCH_EVERY_MS`] after that
//! between best performance and balanced: each switch is a change the made-up
//! service keeps for an hour, the notice `power_plan_changed` in its log,
//! which the events page words, and a `system.changed` to every session.
//! Without it the plan is balanced and unchanged.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use hwcockpit_ipc::LogEntry;
use serde_json::{Value, json};

use super::address::PowerWord;

/// How often the mode switches under `switches`, in milliseconds.
pub(crate) const SWITCH_EVERY_MS: u64 = 60_000;

/// How long before the mock's start the first switch lies.
const FIRST_SWITCH_BEFORE_MS: u64 = 20 * 60_000;

/// The made-up plan, as Windows names "Ausbalanciert" on every machine
/// (`PLAN`).
const PLAN_NAME: &str = "Ausbalanciert";
const PLAN_ID: &str = "381B4222-F694-41F0-9685-FF5BB260DF2E";

/// How many changes the service keeps, at most (`slice(-32)`), and for how
/// long (an hour).
const KEPT: usize = 32;
const HOUR_MS: u64 = 3_600_000;

/// How many times the mode has switched by `now_ms` since the mock began.
pub(crate) fn switches_by(word: PowerWord, opened_ms: u64, now_ms: u64) -> u64 {
    if word == PowerWord::Switches {
        now_ms.saturating_sub(opened_ms) / SWITCH_EVERY_MS
    } else {
        0
    }
}

/// The mode after `switches` switches: best performance from the first
/// change on, then the other one each time (`switched`).
fn mode_after(switches: u64) -> &'static str {
    if switches.is_multiple_of(2) {
        "max_performance"
    } else {
        "balanced"
    }
}

/// `power_plan` of `system.info` at `now_ms`: the plan, the mode in force and
/// the changes of the last hour, the newest 32.
pub(crate) fn plan_at(word: PowerWord, opened_ms: u64, now_ms: u64) -> Value {
    if word == PowerWord::Steady {
        return json!({ "plan": PLAN_NAME, "plan_id": PLAN_ID, "mode": "balanced", "changes": [] });
    }
    let switched = switches_by(word, opened_ms, now_ms);
    let mut changes: Vec<(u64, &str)> = vec![(
        opened_ms.saturating_sub(FIRST_SWITCH_BEFORE_MS),
        mode_after(0),
    )];
    changes.extend((1..=switched).map(|at| (opened_ms + at * SWITCH_EVERY_MS, mode_after(at))));
    let kept = &changes[changes.len().saturating_sub(KEPT)..];
    json!({
        "plan": PLAN_NAME,
        "plan_id": PLAN_ID,
        "mode": mode_after(switched),
        "changes": kept
            .iter()
            .filter(|(at, _)| *at >= now_ms.saturating_sub(HOUR_MS))
            .map(|(at, mode)| json!({ "at": at, "plan": PLAN_NAME, "mode": mode }))
            .collect::<Vec<_>>(),
    })
}

/// What the service said of each switch by `now_ms`, as it says it
/// (`Shared::heard` in `crates/hwcockpitd/src/power_plan.rs`).
pub(crate) fn said_by(word: PowerWord, opened_ms: u64, now_ms: u64) -> Vec<LogEntry> {
    (1..=switches_by(word, opened_ms, now_ms))
        .map(|at| LogEntry {
            at: opened_ms + at * SWITCH_EVERY_MS,
            level: "info".to_owned(),
            target: "hwcockpitd::power_plan".to_owned(),
            message: "Windows changed its power plan or mode".to_owned(),
            code: Some("power_plan_changed".to_owned()),
            fields: format!("plan=\"{PLAN_NAME}\" mode=\"{}\"", mode_after(at)),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPENED: u64 = 1_791_788_760_000;

    #[test]
    fn the_mode_switches_every_minute_and_each_switch_is_said_and_kept() {
        let steady = plan_at(PowerWord::Steady, OPENED, OPENED + 600_000);
        assert_eq!(steady["mode"], "balanced");
        assert_eq!(steady["changes"], json!([]));
        assert_eq!(said_by(PowerWord::Steady, OPENED, OPENED + 600_000), []);

        let first = plan_at(PowerWord::Switches, OPENED, OPENED + 5_000);
        assert_eq!(first["mode"], "max_performance");
        assert_eq!(first["changes"][0]["at"], OPENED - 1_200_000);

        let later = plan_at(PowerWord::Switches, OPENED, OPENED + 125_000);
        assert_eq!(later["mode"], "max_performance");
        assert_eq!(later["changes"].as_array().map(Vec::len), Some(3));
        let said = said_by(PowerWord::Switches, OPENED, OPENED + 125_000);
        assert_eq!(said.len(), 2);
        assert_eq!(said[0].at, OPENED + 60_000);
        assert_eq!(said[0].fields, r#"plan="Ausbalanciert" mode="balanced""#);
        assert_eq!(
            said[1].fields,
            r#"plan="Ausbalanciert" mode="max_performance""#
        );

        // Forty minutes on: the newest 32 are kept, from the ninth switch.
        let kept = plan_at(PowerWord::Switches, OPENED, OPENED + 2_400_000);
        assert_eq!(kept["changes"].as_array().map(Vec::len), Some(32));
        assert_eq!(kept["changes"][0]["at"], OPENED + 9 * 60_000);
    }
}
