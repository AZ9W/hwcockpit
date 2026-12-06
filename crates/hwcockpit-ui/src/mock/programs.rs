// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The programs that hold the most memory on the made-up machine
//! (`memory.programs`, ADR-0153): `programs_at`.
//!
//! A dozen programs, each round an amount of its own that swings slowly on
//! a period of its own, read as Windows reads a private working set - in
//! whole pages -, the largest first, no more than were asked for and twenty
//! at the most; and three processes that could not be read.
//!
//! And the programs that use the processor most (`processor.programs`,
//! F-033, ADR-0155): `busiest_at` of the same file, the same programs each a
//! share of the whole processor round a centre of its own.

use serde_json::{Value, json};

const MIB: f64 = 1024.0 * 1024.0;

/// A page of memory, which a working set is counted in.
const PAGE: f64 = 4096.0;

/// How many processes the made-up Windows would not hand out (`UNREAD`).
const UNREAD: u32 = 3;

/// One made-up program: its name, how many processes it runs as, the
/// amount it holds round, how far it swings and over how many seconds
/// (`MADE`).
struct Made {
    name: &'static str,
    processes: u32,
    centre: f64,
    swing: f64,
    period: f64,
}

const MADE: [Made; 12] = [
    Made {
        name: "MsMpEng.exe",
        processes: 1,
        centre: 431.0 * MIB,
        swing: 12.0 * MIB,
        period: 410.0,
    },
    Made {
        name: "svchost.exe",
        processes: 88,
        centre: 402.0 * MIB,
        swing: 9.0 * MIB,
        period: 530.0,
    },
    Made {
        name: "dwm.exe",
        processes: 1,
        centre: 294.0 * MIB,
        swing: 30.0 * MIB,
        period: 170.0,
    },
    Made {
        name: "msedgewebview2.exe",
        processes: 6,
        centre: 293.0 * MIB,
        swing: 6.0 * MIB,
        period: 240.0,
    },
    Made {
        name: "explorer.exe",
        processes: 1,
        centre: 139.0 * MIB,
        swing: 4.0 * MIB,
        period: 610.0,
    },
    Made {
        name: "SearchHost.exe",
        processes: 1,
        centre: 121.0 * MIB,
        swing: 3.0 * MIB,
        period: 700.0,
    },
    Made {
        name: "Widgets.exe",
        processes: 1,
        centre: 76.0 * MIB,
        swing: 2.0 * MIB,
        period: 380.0,
    },
    Made {
        name: "RuntimeBroker.exe",
        processes: 9,
        centre: 61.0 * MIB,
        swing: 2.0 * MIB,
        period: 450.0,
    },
    Made {
        name: "audiodg.exe",
        processes: 1,
        centre: 24.0 * MIB,
        swing: 1.0 * MIB,
        period: 90.0,
    },
    Made {
        name: "spoolsv.exe",
        processes: 1,
        centre: 12.0 * MIB,
        swing: 0.2 * MIB,
        period: 800.0,
    },
    Made {
        name: "hwcockpit-service.exe",
        processes: 1,
        centre: 11.5 * MIB,
        swing: 0.3 * MIB,
        period: 300.0,
    },
    Made {
        name: "hwcockpit-ui.exe",
        processes: 1,
        centre: 9.0 * MIB,
        swing: 0.5 * MIB,
        period: 260.0,
    },
];

/// One made-up program's share of the processor: its name, how many
/// processes it runs as, the share in per cent it has round, how far it
/// swings and over how many seconds (`BUSY`). Together well under a tenth
/// of the processor, as an idle desktop is.
const BUSY: [Made; 12] = [
    Made {
        name: "dwm.exe",
        processes: 1,
        centre: 2.1,
        swing: 0.9,
        period: 37.0,
    },
    Made {
        name: "msedgewebview2.exe",
        processes: 6,
        centre: 1.8,
        swing: 1.2,
        period: 53.0,
    },
    Made {
        name: "svchost.exe",
        processes: 88,
        centre: 1.4,
        swing: 0.5,
        period: 71.0,
    },
    Made {
        name: "MsMpEng.exe",
        processes: 1,
        centre: 0.9,
        swing: 0.8,
        period: 97.0,
    },
    Made {
        name: "hwcockpit-ui.exe",
        processes: 1,
        centre: 0.6,
        swing: 0.2,
        period: 29.0,
    },
    Made {
        name: "explorer.exe",
        processes: 1,
        centre: 0.4,
        swing: 0.2,
        period: 61.0,
    },
    Made {
        name: "hwcockpit-service.exe",
        processes: 1,
        centre: 0.3,
        swing: 0.05,
        period: 43.0,
    },
    Made {
        name: "audiodg.exe",
        processes: 1,
        centre: 0.2,
        swing: 0.15,
        period: 23.0,
    },
    Made {
        name: "SearchHost.exe",
        processes: 1,
        centre: 0.1,
        swing: 0.08,
        period: 83.0,
    },
    Made {
        name: "Widgets.exe",
        processes: 1,
        centre: 0.08,
        swing: 0.05,
        period: 67.0,
    },
    Made {
        name: "RuntimeBroker.exe",
        processes: 9,
        centre: 0.05,
        swing: 0.03,
        period: 59.0,
    },
    Made {
        name: "spoolsv.exe",
        processes: 1,
        centre: 0.01,
        swing: 0.01,
        period: 101.0,
    },
];

/// The made-up shares at `ms`, milliseconds since the epoch, the busiest
/// first and no more than `limit`, twenty at the most: what
/// `processor.programs` answers once it has a reading to compare with.
pub(crate) fn busiest_at(ms: u64, limit: u32) -> Value {
    #[expect(clippy::cast_precision_loss, reason = "milliseconds since 1970")]
    let t = ms as f64 / 1000.0;
    let mut programs: Vec<(&'static str, u32, f64)> = BUSY
        .iter()
        .map(|made| {
            let share = made.centre + made.swing * (std::f64::consts::TAU * t / made.period).sin();
            (made.name, made.processes, share.max(0.0))
        })
        .collect();
    programs.sort_by(|a, b| {
        b.2.total_cmp(&a.2)
            .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    });
    let shown = usize::try_from(limit.min(20)).unwrap_or(20);
    let programs: Vec<Value> = programs
        .into_iter()
        .take(shown)
        .map(|(name, processes, share)| {
            json!({ "name": name, "processes": processes, "share": share })
        })
        .collect();
    json!({ "programs": programs, "measuring": false })
}

/// What `memory.programs` answers at `ms`, milliseconds since the epoch,
/// for `limit` programs.
pub(crate) fn programs_at(ms: u64, limit: u32) -> Value {
    #[expect(clippy::cast_precision_loss, reason = "milliseconds since 1970")]
    let t = ms as f64 / 1000.0;
    let mut programs: Vec<(&'static str, u32, f64)> = MADE
        .iter()
        .map(|made| {
            let bytes = made.centre + made.swing * (std::f64::consts::TAU * t / made.period).sin();
            (made.name, made.processes, (bytes / PAGE).round() * PAGE)
        })
        .collect();
    programs.sort_by(|a, b| {
        b.2.total_cmp(&a.2)
            .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    });
    let shown = usize::try_from(limit.min(20)).unwrap_or(20);
    let programs: Vec<Value> = programs
        .into_iter()
        .take(shown)
        .map(|(name, processes, bytes)| {
            // Whole bytes, as the protocol counts them.
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a few hundred mebibytes in whole pages"
            )]
            let bytes = bytes as u64;
            json!({ "name": name, "processes": processes, "bytes": bytes })
        })
        .collect();
    json!({ "programs": programs, "unread": UNREAD })
}

#[cfg(test)]
mod tests {
    use hwcockpit_ipc::{ProgramsBusy, ProgramsHeld};

    use super::*;

    #[test]
    fn the_largest_come_first_and_no_more_than_were_asked_for() {
        let held: ProgramsHeld =
            serde_json::from_value(programs_at(1_791_788_765_000, 10)).expect("a list");
        assert_eq!(held.programs.len(), 10);
        assert_eq!(held.unread, 3);
        assert!(
            held.programs
                .windows(2)
                .all(|pair| pair[0].bytes >= pair[1].bytes)
        );
        assert!(
            held.programs
                .iter()
                .all(|program| program.bytes % 4096 == 0)
        );
        let all: ProgramsHeld = serde_json::from_value(programs_at(0, 99)).expect("a list");
        assert_eq!(all.programs.len(), 12);
    }

    /// `busiest_at`, as the processor page takes it: the busiest first, no
    /// more than were asked for, every share a share.
    #[test]
    fn the_busiest_come_first_and_no_more_than_were_asked_for() {
        let busy: ProgramsBusy =
            serde_json::from_value(busiest_at(1_791_788_765_000, 10)).expect("a list");
        assert!(!busy.measuring);
        assert_eq!(busy.programs.len(), 10);
        assert!(
            busy.programs
                .windows(2)
                .all(|pair| pair[0].share >= pair[1].share)
        );
        assert!(
            busy.programs
                .iter()
                .all(|program| (0.0..=100.0).contains(&program.share))
        );
        let all: ProgramsBusy = serde_json::from_value(busiest_at(0, 99)).expect("a list");
        assert_eq!(all.programs.len(), 12);
        let none: ProgramsBusy = serde_json::from_value(busiest_at(0, 0)).expect("a list");
        assert_eq!(none.programs, []);
    }
}
