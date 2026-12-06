// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! When the made-up processor's TCC offset arrives (`--mock-offset=`,
//! ADR-0151), as `--mock-offset=late`.
//!
//! The made-up processor starts with no offset: throttling point 110 °C, and
//! the rule by itself enters there. [`LATE_AFTER_MS`] into the mock's clock
//! the offset becomes 18 K, the throttling point 92 °C and the rule's entry
//! 105 °C; the made-up service writes the notice `throttle_point_changed`
//! into its log, which the events page words, and tells every session
//! `system.changed`. Once: after that it stays.

use hwcockpit_ipc::LogEntry;

use super::address::OffsetWord;

/// What the made-up processor reports as its limit, TjMax, in °C.
pub(crate) const LIMIT: f64 = 110.0;

/// How far under it its firmware has it throttle, in kelvin, once the
/// offset is there.
pub(crate) const TCC_OFFSET: f64 = 18.0;

/// How long after the mock's start the offset arrives under `late`, in
/// milliseconds (`LATE_AFTER_MS`): the minute of the notebook.
pub(crate) const LATE_AFTER_MS: u64 = 60_000;

/// The moment the offset arrives, in milliseconds since the epoch: none
/// where it was there from the start.
pub(crate) fn arrives_at(word: OffsetWord, opened_ms: u64) -> Option<u64> {
    (word == OffsetWord::Late).then(|| opened_ms.saturating_add(LATE_AFTER_MS))
}

/// The offset at `now_ms`, in kelvin: nought until it arrives.
pub(crate) fn offset_at(word: OffsetWord, opened_ms: u64, now_ms: u64) -> f64 {
    match arrives_at(word, opened_ms) {
        Some(at) if now_ms < at => 0.0,
        _ => TCC_OFFSET,
    }
}

/// What the service says once it followed the throttling point: four `f32` as
/// Rust's `Debug` writes them, with a decimal point
/// (`Cores::throttle_asked_again` in `crates/hwcockpitd/src/cpu.rs`). None
/// until it arrived.
pub(crate) fn said_by(word: OffsetWord, opened_ms: u64, now_ms: u64) -> Option<LogEntry> {
    let at = arrives_at(word, opened_ms).filter(|at| *at <= now_ms)?;
    let real = |value: f64| format!("{value:.1}");
    Some(LogEntry {
        at,
        level: "info".to_owned(),
        target: "hwcockpitd::cpu".to_owned(),
        message: "the processor's throttling point moved - the service follows it".to_owned(),
        code: Some("throttle_point_changed".to_owned()),
        fields: format!(
            "from_celsius={} to_celsius={} tj_max_celsius={} offset_kelvin={}",
            real(LIMIT),
            real(LIMIT - TCC_OFFSET),
            real(LIMIT),
            real(TCC_OFFSET)
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPENED: u64 = 1_791_788_760_000;

    #[test]
    fn the_offset_arrives_a_minute_late_once_and_is_said() {
        assert!((offset_at(OffsetWord::Early, OPENED, OPENED) - TCC_OFFSET).abs() < f64::EPSILON);
        assert!(offset_at(OffsetWord::Late, OPENED, OPENED + 59_999).abs() < f64::EPSILON);
        assert!(
            (offset_at(OffsetWord::Late, OPENED, OPENED + 60_000) - TCC_OFFSET).abs()
                < f64::EPSILON
        );
        assert_eq!(said_by(OffsetWord::Early, OPENED, OPENED + 120_000), None);
        assert_eq!(said_by(OffsetWord::Late, OPENED, OPENED + 59_000), None);
        let said = said_by(OffsetWord::Late, OPENED, OPENED + 61_000).expect("said");
        assert_eq!(said.at, OPENED + 60_000);
        assert_eq!(
            said.fields,
            "from_celsius=110.0 to_celsius=92.0 tj_max_celsius=110.0 offset_kelvin=18.0"
        );
    }
}
