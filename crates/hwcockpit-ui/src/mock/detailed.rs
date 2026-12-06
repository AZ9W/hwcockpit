// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The detailed report as the made-up Windows runs it, and how it ends
//! (ADR-0187).
//!
//! The real window starts the service's binary elevated, `--diagnose
//! --measure`, waits a minute - two with load - and hands back the file it
//! wrote, cleaned of the session's names (`detailed.rs` at the crate's
//! root). The made-up one has no binary to run: it answers after
//! [`DETAILED_MS`], a few seconds rather than a minute, with a short made-up
//! report whose header names its token and whose sections say what each
//! tick added. It needs no service and no right, as the real one does not.
//!
//! `--mock-detailed=<word>` makes it end otherwise, after the same wait:
//! `declined` (refused with `declined`), `failed` (refused with `failed`
//! and `data.exit_code: 1`), `timeout` (refused with `timeout`), `missing`
//! (refused with `missing` at once, as the real window refuses before any
//! prompt), `misplaced` (refused with `failed` and `data.exit_code: 12`,
//! the code of a `%TEMP%` behind a junction, `report_exit::MISPLACED`, so
//! that the window's words for it can be seen). A second run while one is
//! waited for is refused with `busy` (`MadeUpControl::detailed` in
//! `standing.rs`).

use serde_json::{Value, json};

use super::address::DetailedWord;
use crate::bridge::{Failure, FailureCode};

/// How long the made-up run takes, in milliseconds (`DETAILED_MS`): a few
/// seconds, for the card's waiting state.
pub(crate) const DETAILED_MS: u64 = 3000;

/// The made-up report's token, as the header of a real one carries it
/// (`TOKEN`).
const TOKEN: &str = "d3t41l3d";

/// The refusal each word ends with, as the real window words it; none for
/// `ok` (`DETAILED_REFUSALS`).
pub(crate) fn refusal(word: DetailedWord) -> Option<Failure> {
    match word {
        DetailedWord::Ok => None,
        DetailedWord::Declined => Some(Failure::of(FailureCode::Declined)),
        DetailedWord::Failed => Some(Failure::with(
            FailureCode::Failed,
            json!({ "exit_code": 1 }),
        )),
        DetailedWord::Timeout => Some(Failure::of(FailureCode::Timeout)),
        DetailedWord::Missing => Some(Failure::of(FailureCode::Missing)),
        DetailedWord::Misplaced => Some(Failure::with(
            FailureCode::Failed,
            json!({ "exit_code": hwcockpit_ipc::report_exit::MISPLACED }),
        )),
    }
}

/// A short made-up detailed report, in the shape the window hands back:
/// the header with its token, a few rows of the series,
/// and a section per tick that was set.
pub(crate) fn report(load: bool, firmware: bool, registers: bool) -> Value {
    let seconds = if load { 120 } else { 60 };
    let mut lines = vec![
        "HardwareCockpit hardware report".to_owned(),
        "========================".to_owned(),
        String::new(),
        "Tool:         hwcockpitd (mock)".to_owned(),
        format!("Report:       {TOKEN}"),
        format!(
            "Measured:     {seconds} s{}",
            if load { ", with load" } else { "" }
        ),
        String::new(),
        "Series (every second, three of them shown)".to_owned(),
        "------------------------------------------".to_owned(),
        "t_s  cpu/0/temp/package  lpc/mock/fan/1".to_owned(),
        "  0  48.0                812".to_owned(),
        "  1  48.5                815".to_owned(),
        "  2  49.0                818".to_owned(),
    ];
    let mut section = |set: bool, heading: &str, rule: &str, body: &str| {
        if set {
            lines.extend([
                String::new(),
                heading.to_owned(),
                rule.to_owned(),
                body.to_owned(),
            ]);
        }
    };
    section(
        load,
        "Load",
        "----",
        "Cores and memory loaded for 30 s (mock).",
    );
    section(
        firmware,
        "SMU table",
        "---------",
        "Version 0x00380805, 0x7e4 bytes read (mock).",
    );
    section(
        registers,
        "Memory controller",
        "-----------------",
        "Two channels, timings omitted in the mock.",
    );
    json!({
        "text": lines.join("\n"),
        "report": format!("detailed-{TOKEN}"),
        "seconds": seconds,
        "load": load,
        "firmware": firmware,
        "registers": registers,
    })
}

#[cfg(test)]
mod tests {
    //! as far as it is this module's; the wait, the second run refused and
    //! the run without a service are held in `standing.rs`
    //! (`the_detailed_report_waits_refuses_a_second_and_needs_no_service`).

    use super::*;

    #[test]
    fn the_report_has_a_section_for_each_tick_set() {
        let plain = report(false, false, false);
        assert_eq!(plain["seconds"], 60);
        assert_eq!(plain["report"], "detailed-d3t41l3d");
        let text = plain["text"].as_str().expect("a text");
        assert!(text.contains("Report:       d3t41l3d"));
        assert!(!text.contains("SMU table"));
        let all = report(true, true, true);
        assert_eq!(all["seconds"], 120);
        let text = all["text"].as_str().expect("a text");
        for heading in ["Load", "SMU table", "Memory controller"] {
            assert!(text.contains(heading), "{heading}");
        }
        assert!(text.contains("Measured:     120 s, with load"));
    }

    #[test]
    fn each_word_ends_with_its_code() {
        assert!(refusal(DetailedWord::Ok).is_none());
        for (word, code) in [
            (DetailedWord::Declined, FailureCode::Declined),
            (DetailedWord::Failed, FailureCode::Failed),
            (DetailedWord::Timeout, FailureCode::Timeout),
            (DetailedWord::Missing, FailureCode::Missing),
            (DetailedWord::Misplaced, FailureCode::Failed),
        ] {
            assert_eq!(refusal(word).map(|failure| failure.code), Some(code));
        }
        assert_eq!(
            refusal(DetailedWord::Failed).and_then(|failure| failure.data),
            Some(json!({ "exit_code": 1 }))
        );
        // The code of a `%TEMP%` behind a junction, which the window words
        // as its own (`detailed_problem`).
        assert_eq!(
            refusal(DetailedWord::Misplaced).and_then(|failure| failure.data),
            Some(json!({ "exit_code": 12 }))
        );
    }
}
