// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An output left with another program after a hand-back that was refused
//! (ADR-0272), as `--mock-scenario=unreturned`.
//!
//! Another program wrote to the rear case fan [`WRITTEN_BEFORE_S`] before
//! the mock began; the service saw it and asked for the output's hand-back
//! to the BIOS, which the chip refused, so the other program alone drives
//! it (`hand_back_the_displaced` in `crates/hwcockpitd/src/machine.rs`): its
//! frame's row says `[null, "foreign_unreturned"]` (`left_with_another` in
//! `crates/hwcockpitd/src/control.rs`) and its fan turns at that program's
//! duty, the medium alarm `foreign_writer` stands for it unacknowledged
//! with `unreturned` (`Alarm::unreturned`), and the log holds the events
//! `foreign_write` and `hand_back_failed` with the occasion "after a
//! foreign write". The outputs' page's band says that the other program
//! alone controls it (`foreign_why` in
//! `crates/hwcockpit-ui/src/pages/control/bands.rs`). `controls.reclaim`
//! takes it back - the row follows its curve again and the alarm clears,
//! keeping `unreturned` (`MadeUp::reclaim` in `service.rs`).

use hwcockpit_ipc::LogEntry;
use serde_json::{Value, json};

use super::machine::output_id;

/// How long before the mock began the other program wrote to the output,
/// in seconds.
pub(crate) const WRITTEN_BEFORE_S: i64 = 5 * 60;

/// The output left with the other program: the rear case fan.
pub(crate) fn output() -> String {
    output_id(2)
}

/// The moment the other program's write was seen, in milliseconds,
/// `started` being the mock's start in whole seconds.
fn written_ms(started: i64) -> u64 {
    u64::try_from((started - WRITTEN_BEFORE_S) * 1000).unwrap_or(0)
}

/// The two events of that moment, oldest first: the foreign write
/// (`foreign_write` in `crates/hwcockpitd/src/hardware.rs`), and the
/// hand-back after it that the chip refused (`hand_back_failed`, written in
/// `hand_back_the_displaced`).
pub(crate) fn lines(started: i64) -> Vec<LogEntry> {
    let at = written_ms(started);
    vec![
        LogEntry {
            at,
            level: "warn".to_owned(),
            target: "eventlog".to_owned(),
            message: "another program has written to this fan output - it goes back to the \
                      firmware and is not driven again until somebody says so"
                .to_owned(),
            code: Some("foreign_write".to_owned()),
            fields: format!(r#"control="{}" mode=0x01 duty=0x8C"#, output()),
        },
        LogEntry {
            at,
            level: "error".to_owned(),
            target: "eventlog".to_owned(),
            message: "could not hand back".to_owned(),
            code: Some("hand_back_failed".to_owned()),
            fields: format!(
                r#"control="{}" occasion="after a foreign write" problem=the chip did not take the write"#,
                output()
            ),
        },
    ]
}

/// Its medium alarm, raised from the frame's row as the other program
/// wrote, carrying `unreturned` while the row says `foreign_unreturned`
/// (`Look::unreturned` in `crates/hwcockpitd/src/alarms.rs`).
pub(crate) fn alarm(id: u64, started: i64) -> Value {
    json!({
        "id": id, "code": "foreign_writer", "priority": "medium",
        "state": "active_unacknowledged", "since": written_ms(started),
        "source": output(), "unreturned": true,
    })
}
