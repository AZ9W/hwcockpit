// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The made-up service's log: the lines it said since it started, and the
//! answer to `log.tail` (ADR-0034).
//!
//! The lines it says at its start, as it runs and in its answer, for what
//! the switches make of them (`address.rs`): the scenarios `normal` and
//! `offline` say the same first lines - the driver usable, the Intel
//! processor, the rule armed -, `emergency`, `throttling`, `unarmed`,
//! `unsecured` and `limited` their trouble, `--mock-offset=late` the rule armed at TjMax and
//! `--mock-source=still` the notice of the still source, `--mock-cpu=amd` the
//! processor read through `AMDFamily17` and the rule on Tctl; a service
//! brought back by "Dienst starten" says that it starts and that a session
//! opened. What is said as the mock's clock runs - the late offset, the power
//! plan's switches - is `offset.rs` and `power.rs`, put in as the lines are
//! asked for (`MadeUp::said`).

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use hwcockpit_ipc::LogEntry;

use super::address::{Address, CpuWord, DriverWord, OffsetWord, Scenario, SourceWord};
use super::machine::{LPC, PACKAGE, cpu_sensor, output_id};
use super::offset::{LIMIT, TCC_OFFSET};

/// How bad a level is, worst first: `log.tail` answers "this and everything
/// worse".
const LEVELS: [&str; 5] = ["error", "warn", "info", "debug", "trace"];

/// What the rule does by itself where the processor throttles at
/// `throttle` °C: in at the higher of that and five kelvin under the limit,
/// out ten kelvin under the entry, after ten seconds (`by_itself_at`).
fn by_itself_at(throttle: f64) -> (f64, f64, u32) {
    let near = LIMIT - 5.0;
    let enter = if near > throttle { near } else { throttle };
    (enter, enter - 10.0, 10)
}

/// What preparing the data directory found under `unsecured`: a folder
/// another account made, which Windows would not let be moved aside while a
/// handle on it stood open (`prepare_at` and `move_aside` in
/// `crates/hwcockpitd/src/folders.rs`).
const UNSECURED_FINDING: &str = r"C:\ProgramData\HardwareCockpit could not be made the service's own (system call rename failed: The process cannot access the file because it is being used by another process. (os error 32)); other accounts may still change it, so nothing is written there and nothing is taken over - this run only reads";

/// A number as a line writes it: no fraction where it is whole.
fn figure(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a whole number of degrees, far inside i64"
        )]
        let whole = value as i64;
        whole.to_string()
    } else {
        value.to_string()
    }
}

/// One line, `ago` seconds before `started` (whole seconds since the epoch).
fn line(
    started: i64,
    ago: i64,
    level: &str,
    target: &str,
    message: &str,
    code: Option<&str>,
    fields: &str,
) -> LogEntry {
    LogEntry {
        at: u64::try_from((started - ago).saturating_mul(1000)).unwrap_or(0),
        level: level.to_owned(),
        target: target.to_owned(),
        message: message.to_owned(),
        code: code.map(str::to_owned),
        fields: fields.to_owned(),
    }
}

/// What the service said since it started, as it has it at the start of the
/// mock: `boot` seconds of running before that start, the
/// configuration at `revision`, the session's account and rights, and what
/// the switches of `address` add: the scenario's trouble, and a curve's
/// source that stands still. Oldest first.
pub(super) fn first_lines(
    started: i64,
    boot: i64,
    revision: u64,
    user: &str,
    rights: &str,
    address: Address,
) -> Vec<LogEntry> {
    let mut lines = starting_lines(started, boot, revision, address);
    lines.push(session_opened(started, boot - 3, user, rights));
    lines.extend(since_lines(started));
    lines.extend(trouble_lines(started, address));
    if address.source == SourceWord::Still {
        lines.push(super::still::frozen_line(started));
    }
    // Stable: lines of the same moment keep their order.
    lines.sort_by_key(|entry| entry.at);
    lines
}

/// The service's line for a library it refused for its signature, its
/// signer or its version (`report_driver` in
/// `crates/hwcockpitd/src/startup.rs`).
const REFUSED: &str = "PawnIOLib.dll was not loaded - its signature does not hold, or its signer or version is not the one pinned; continuing without mainboard sensors";

/// The service's line about its driver at the start, as `--mock-driver=` has
/// it: usable as it always read, or the warning the service writes for a
/// driver it does not use (`report_driver` in
/// `crates/hwcockpitd/src/startup.rs`).
fn driver_line(started: i64, ago: i64, driver: DriverWord) -> LogEntry {
    let (level, message, fields) = match driver {
        DriverWord::Ok => ("info", "PawnIO driver usable", "version=2.0.1".to_owned()),
        DriverWord::Missing => (
            "warn",
            "PawnIO unavailable - continuing without mainboard sensors",
            format!("problem=\"{}\"", super::machine::DRIVER_MISSING_PROBLEM),
        ),
        DriverWord::Outdated => (
            "warn",
            "PawnIO older than this build uses - continuing without mainboard sensors",
            format!(
                "installed={} minimum={}",
                super::machine::DRIVER_OLDER,
                super::machine::DRIVER_MINIMUM
            ),
        ),
        DriverWord::Untrusted => (
            "warn",
            REFUSED,
            format!(
                "problem=\"{}\" publisher=namazso.eu",
                super::machine::DRIVER_UNTRUSTED_PROBLEM
            ),
        ),
        // Whatever kind the refusal is, the service says it in the same
        // line, with the reason naming each part (ADR-0269).
        DriverWord::CertificateNew => (
            "warn",
            REFUSED,
            format!(
                "problem={:?} publisher=namazso.eu",
                super::machine::DRIVER_CERTIFICATE_NEW_PROBLEM
            ),
        ),
        DriverWord::LibraryOutdated => (
            "warn",
            REFUSED,
            format!(
                "problem={:?} publisher=namazso.eu",
                super::machine::DRIVER_LIBRARY_OUTDATED_PROBLEM
            ),
        ),
        DriverWord::TooNew => (
            "warn",
            "PawnIOLib.dll speaks a newer interface than this build and was not loaded - continuing without mainboard sensors until HardwareCockpit is updated",
            format!(
                "problem=\"{}\" installed={} spoken=2",
                super::machine::DRIVER_TOO_NEW_PROBLEM,
                super::machine::DRIVER_NEWER
            ),
        ),
    };
    line(
        started,
        ago,
        level,
        "hwcockpitd::driver",
        message,
        None,
        &fields,
    )
}

/// What the service said as it started, `boot` seconds before `started`: the
/// rule armed where the processor throttles as it then did - at TjMax before
/// a late offset has arrived (`--mock-offset=late`) -, or the rule without a
/// source (`unarmed`). The processor's temperature read through the module of
/// its maker: `AMDFamily17` on the made-up AMD, whose rule watches Tctl.
#[expect(
    clippy::too_many_lines,
    reason = "the lines in the order the service says them, one call each"
)]
fn starting_lines(started: i64, boot: i64, revision: u64, address: Address) -> Vec<LogEntry> {
    let source = cpu_sensor(address.cpu);
    let offset = if address.offset == OffsetWord::Late {
        0.0
    } else {
        TCC_OFFSET
    };
    let (enter, exit, hold) = by_itself_at(LIMIT - offset);
    let mut lines = vec![
        line(
            started,
            boot,
            "info",
            "hwcockpitd",
            "service starting",
            None,
            "version=0.1.0 protocol=1",
        ),
        driver_line(started, boot - 1, address.driver),
        line(
            started,
            boot - 1,
            "info",
            "hwcockpitd::hardware",
            "monitoring chip found",
            None,
            &format!("chip=NCT6779D prefix=\"{LPC}\" writable=true"),
        ),
        if address.cpu == CpuWord::Amd {
            line(
                started,
                boot - 1,
                "info",
                "hwcockpitd::cpu",
                "processor temperature read through AMDFamily17",
                None,
                &format!("sensor=\"{source}\""),
            )
        } else {
            line(
                started,
                boot - 1,
                "info",
                "hwcockpitd::cpu",
                "processor temperature read through IntelMSR",
                None,
                &format!("sensor=\"{PACKAGE}\" tj_max={}", figure(LIMIT)),
            )
        },
        line(
            started,
            boot - 2,
            "info",
            "hwcockpitd::nvidia",
            "NVIDIA card found",
            None,
            "cards=1 library=nvapi64.dll",
        ),
        line(
            started,
            boot - 2,
            "debug",
            "hwcockpitd::storage",
            "drive tables read",
            None,
            "drives=2 ms=184",
        ),
        line(
            started,
            boot - 2,
            "info",
            "hwcockpitd::settings",
            "configuration loaded",
            None,
            &format!("revision={revision} profiles=3 curves=13"),
        ),
    ];
    // A data directory another account made that could not be moved aside
    // (`unsecured`, ADR-0221): what preparing it found, said once the log
    // has somewhere to go, then the event that the run reads only
    // (`prepare_at` in `crates/hwcockpitd/src/folders.rs`, `secured` in
    // `crates/hwcockpitd/src/main.rs`).
    if address.scenario == Scenario::Unsecured {
        lines.insert(
            1,
            line(
                started,
                boot,
                "warn",
                "hwcockpitd",
                "data directory",
                None,
                &format!("finding=\"{UNSECURED_FINDING}\""),
            ),
        );
        lines.push(line(
            started,
            boot - 2,
            "error",
            "eventlog",
            "the data directory could not be made the service's own - this run writes nothing              there and takes nothing over; remove what is in the way and start the service again",
            Some("data_directory_unsafe"),
            "",
        ));
    }
    // A state file of this boot that could not be read (`unreadable`,
    // ADR-0223): the event of that name, written whatever the setting
    // says (`report_start` in `crates/hwcockpitd/src/startup.rs`).
    if address.scenario == Scenario::Unreadable {
        lines.push(line(
            started,
            boot - 2,
            "error",
            "eventlog",
            "the saved hardware state cannot be read - nothing will be written this run, and what an earlier run of this boot took over stays where it left it until the machine restarts or every fan is run at full on request",
            Some("state_unreadable"),
            "problem=\"C:\\\\ProgramData\\\\HardwareCockpit\\\\state\\\\restore.json cannot be read: expected value at line 1 column 3\"",
        ));
    }
    lines.push(if address.scenario == Scenario::Unarmed {
        line(
            started,
            boot - 2,
            "warn",
            "hwcockpitd::emergency",
            "the emergency rule has no source - no fan is taken over",
            None,
            "",
        )
    } else {
        line(
            started,
            boot - 2,
            "info",
            "hwcockpitd::emergency",
            "emergency rule armed",
            None,
            &format!(
                "enter={} exit={} hold_s={hold} source=\"{source}\"",
                figure(enter),
                figure(exit)
            ),
        )
    });
    lines
}

/// The trouble a scenario starts with: under `emergency` the rule took hold
/// fifty seconds before the start, with four outputs; under `throttling`
/// everything was handed to the BIOS ten minutes before and the rule took
/// hold with nothing to move, said as information (ADR-0139;
/// `announce_emergency` in `crates/hwcockpitd/src/control.rs`); under
/// `limited` the foreign writer, the stale sensor and the silent drive. The
/// rule's source is the processor's sensor.
fn trouble_lines(started: i64, address: Address) -> Vec<LogEntry> {
    let source = cpu_sensor(address.cpu);
    match address.scenario {
        Scenario::Emergency => vec![line(
            started,
            50,
            "warn",
            "hwcockpitd::emergency",
            "the emergency rule took hold",
            Some("emergency_on"),
            &format!("celsius=105 controls=4 source=\"{source}\""),
        )],
        Scenario::Throttling => vec![
            line(
                started,
                600,
                "warn",
                "hwcockpitd::control",
                "every control was handed to the firmware on request",
                Some("controls_released"),
                "controls=6 failed=0",
            ),
            line(
                started,
                50,
                "info",
                "hwcockpitd::control",
                "the emergency rule took hold - HardwareCockpit regulates no control, so the hardware keeps the fans",
                Some("emergency_on"),
                "controls=0",
            ),
        ],
        // Another program wrote to the rear case fan five minutes before
        // the start; SYSTIN stopped answering, the curve of the front case
        // fan went without a reading and got it back; the hard disk
        // answered nothing.
        Scenario::Limited => vec![
            line(
                started,
                300,
                "warn",
                "hwcockpitd::machine",
                "another program has written to this fan output - it goes back to the firmware and is not driven again until somebody says so",
                Some("foreign_write"),
                &format!("control=\"{}\" mode=0x01 duty=0x8C", output_id(2)),
            ),
            line(
                started,
                180,
                "warn",
                "hwcockpitd::hardware",
                "a sensor stopped answering",
                None,
                &format!("sensor=\"{LPC}/temp/1\""),
            ),
            line(
                started,
                170,
                "warn",
                "hwcockpitd::alarms",
                "the curve of an output has had no reading for ten seconds",
                Some("sensor_failed"),
                &format!("control=\"{}\"", output_id(1)),
            ),
            line(
                started,
                120,
                "info",
                "hwcockpitd::alarms",
                "the curve of an output has its reading back",
                Some("sensor_back"),
                &format!("control=\"{}\"", output_id(1)),
            ),
            line(
                started,
                60,
                "warn",
                "hwcockpitd::storage",
                "the drive answered nothing",
                None,
                "drive=1 bus=ata",
            ),
        ],
        // The rear case fan given up on (ADR-0223): its event, as the
        // loop wrote it, with where it stands (`given_up.rs`).
        Scenario::Undriveable => vec![super::given_up::given_up_line(started, false)],
        Scenario::Unreached => vec![super::given_up::given_up_line(started, true)],
        // The rear case fan another program wrote to, and its refused
        // hand-back (ADR-0272; `unreturned.rs`).
        Scenario::Unreturned => super::unreturned::lines(started),
        // The card's own rule taking hold (ADR-0253; `card_emergency.rs`).
        Scenario::CardEmergency => vec![super::card_emergency::line(started)],
        // The rule's lost source says its events by the clock (`lost.rs`,
        // `MadeUp::said`).
        Scenario::Normal
        | Scenario::Offline
        | Scenario::Unarmed
        | Scenario::Unsecured
        | Scenario::Unreadable
        | Scenario::SourceLost => Vec::new(),
    }
}

/// What it said in the hour before the mock started.
fn since_lines(started: i64) -> Vec<LogEntry> {
    vec![
        line(
            started,
            3120,
            "info",
            "hwcockpitd::control",
            "every fan output handed to the firmware on request",
            Some("controls_released"),
            "",
        ),
        line(
            started,
            2940,
            "info",
            "hwcockpitd::control",
            "the curves decide the fan outputs again",
            Some("controls_resumed"),
            "",
        ),
        line(
            started,
            1530,
            "debug",
            "hwcockpitd::control",
            "cycle took longer than usual",
            None,
            "ms=212",
        ),
        line(
            started,
            840,
            "warn",
            "hwcockpitd::nvidia",
            "NVAPI answered slowly",
            None,
            "ms=840",
        ),
        line(
            started,
            95,
            "debug",
            "hwcockpitd::storage",
            "drive tables read",
            None,
            "drives=2 ms=171",
        ),
    ]
}

/// The line of a session opened, `ago` seconds before `started`.
fn session_opened(started: i64, ago: i64, user: &str, rights: &str) -> LogEntry {
    line(
        started,
        ago,
        "info",
        "hwcockpitd::ipc",
        "session opened",
        None,
        &format!("user=\"{user}\" rights={rights}"),
    )
}

/// What a service brought back says at `now_ms`: that it starts, and that the
/// window's session opened.
pub(super) fn restarted_lines(now_ms: u64, user: &str, rights: &str) -> [LogEntry; 2] {
    let said = |message: &str, target: &str, fields: String| LogEntry {
        at: now_ms,
        level: "info".to_owned(),
        target: target.to_owned(),
        message: message.to_owned(),
        code: None,
        fields,
    };
    [
        said(
            "service starting",
            "hwcockpitd",
            "version=0.1.0 protocol=1".to_owned(),
        ),
        said(
            "session opened",
            "hwcockpitd::ipc",
            format!("user=\"{user}\" rights={rights}"),
        ),
    ]
}

/// What the service says as it stores a configuration at `now_ms`: the
/// revision it stored.
pub(super) fn stored_lines(now_ms: u64, revision: u64) -> [LogEntry; 1] {
    [LogEntry {
        at: now_ms,
        level: "info".to_owned(),
        target: "hwcockpitd::settings".to_owned(),
        message: "configuration stored".to_owned(),
        code: None,
        fields: format!("revision={revision}"),
    }]
}

/// The newest lines from a level down, oldest first: `info` where
/// none or an unknown one is asked for, a hundred where no number is, never
/// more than five hundred. A line of a level the list does not know is
/// always kept, as `index_of` makes it -1 there.
pub(super) fn tail(lines: &[LogEntry], level: Option<&str>, limit: Option<u32>) -> Vec<LogEntry> {
    let rank = |level: &str| LEVELS.iter().position(|known| *known == level);
    let worst = rank(level.unwrap_or("info")).unwrap_or(2);
    let kept: Vec<&LogEntry> = lines
        .iter()
        .filter(|entry| rank(&entry.level).is_none_or(|at| at <= worst))
        .collect();
    let limit = usize::try_from(limit.unwrap_or(100).min(500)).unwrap_or(500);
    kept[kept.len().saturating_sub(limit)..]
        .iter()
        .map(|entry| (*entry).clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-10-12T07:06:00Z, the pictures' instant, in whole seconds.
    const STARTED: i64 = 1_791_788_760;

    fn lines() -> Vec<LogEntry> {
        lines_of(Address::default())
    }

    fn lines_of(address: Address) -> Vec<LogEntry> {
        first_lines(
            STARTED,
            3 * 3600 + 12 * 60,
            23,
            r"WORKSTATION\demo",
            "read,operate",
            address,
        )
    }

    /// The occasions each switch adds to the first lines: what the
    /// events page lists of them.
    #[test]
    fn the_scenarios_and_the_switches_say_their_occasions() {
        let coded = |address: Address| -> Vec<(i64, String, String)> {
            lines_of(address)
                .into_iter()
                .filter_map(|entry| {
                    let ago = STARTED - i64::try_from(entry.at / 1000).unwrap_or(0);
                    Some((ago, entry.code?, entry.fields))
                })
                .collect()
        };
        let normal = coded(Address::default());
        assert_eq!(
            normal
                .iter()
                .map(|(ago, code, _)| (*ago, code.as_str()))
                .collect::<Vec<_>>(),
            [(3120, "controls_released"), (2940, "controls_resumed")]
        );
        let emergency = coded(Address {
            scenario: Scenario::Emergency,
            ..Address::default()
        });
        assert_eq!(
            emergency.last(),
            Some(&(
                50,
                "emergency_on".to_owned(),
                r#"celsius=105 controls=4 source="cpu/0/temp/package""#.to_owned()
            ))
        );
        let throttling = coded(Address {
            scenario: Scenario::Throttling,
            ..Address::default()
        });
        assert_eq!(throttling.len(), 4);
        assert_eq!(throttling[2].0, 600);
        assert_eq!(throttling[3].2, "controls=0");
        let still = coded(Address {
            source: SourceWord::Still,
            ..Address::default()
        });
        assert_eq!(
            still.last(),
            Some(&(
                240,
                "curve_source_frozen".to_owned(),
                r#"sensor="lpc/nct6779d/temp/1" name="SYSTIN" celsius=31.5"#.to_owned()
            ))
        );
        // Before a late offset the rule is armed at TjMax.
        let late = lines_of(Address {
            offset: OffsetWord::Late,
            ..Address::default()
        });
        assert!(
            late.iter()
                .any(|entry| entry.fields.starts_with("enter=110 exit=100 "))
        );
        // The made-up AMD: read through its own module, the rule on Tctl.
        let amd = lines_of(Address {
            scenario: Scenario::Emergency,
            cpu: CpuWord::Amd,
            ..Address::default()
        });
        let fields_of = |message: &str| {
            amd.iter()
                .find(|entry| entry.message == message)
                .map(|entry| entry.fields.as_str())
        };
        assert_eq!(
            fields_of("processor temperature read through AMDFamily17"),
            Some(r#"sensor="cpu/0/temp/tctl""#)
        );
        assert_eq!(
            fields_of("emergency rule armed"),
            Some(r#"enter=105 exit=95 hold_s=10 source="cpu/0/temp/tctl""#)
        );
        assert_eq!(
            fields_of("the emergency rule took hold"),
            Some(r#"celsius=105 controls=4 source="cpu/0/temp/tctl""#)
        );
        assert!(!amd.iter().any(|entry| entry.message.contains("IntelMSR")));
        let unarmed = lines_of(Address {
            scenario: Scenario::Unarmed,
            ..Address::default()
        });
        assert!(
            unarmed
                .iter()
                .any(|entry| entry.level == "warn" && entry.target == "hwcockpitd::emergency")
        );
    }

    /// The lines at `info` the strip lists at the pictures' instant, as
    /// measured on 2026-10-30: time, level, target and message.
    #[test]
    fn the_first_lines_are_as_measured() {
        let at_info = tail(&lines(), Some("info"), Some(500));
        let said: Vec<(u64, &str, &str, &str)> = at_info
            .iter()
            .map(|entry| {
                (
                    entry.at / 1000 + 11_520 - u64::try_from(STARTED).unwrap_or(0),
                    entry.level.as_str(),
                    entry.target.as_str(),
                    entry.message.as_str(),
                )
            })
            .collect();
        assert_eq!(
            said,
            vec![
                (0, "info", "hwcockpitd", "service starting"),
                (1, "info", "hwcockpitd::driver", "PawnIO driver usable"),
                (1, "info", "hwcockpitd::hardware", "monitoring chip found"),
                (
                    1,
                    "info",
                    "hwcockpitd::cpu",
                    "processor temperature read through IntelMSR"
                ),
                (2, "info", "hwcockpitd::nvidia", "NVIDIA card found"),
                (2, "info", "hwcockpitd::settings", "configuration loaded"),
                (2, "info", "hwcockpitd::emergency", "emergency rule armed"),
                (3, "info", "hwcockpitd::ipc", "session opened"),
                (
                    11_520 - 3120,
                    "info",
                    "hwcockpitd::control",
                    "every fan output handed to the firmware on request"
                ),
                (
                    11_520 - 2940,
                    "info",
                    "hwcockpitd::control",
                    "the curves decide the fan outputs again"
                ),
                (
                    11_520 - 840,
                    "warn",
                    "hwcockpitd::nvidia",
                    "NVAPI answered slowly"
                ),
            ]
        );
        let armed = &at_info[6];
        assert_eq!(
            armed.fields,
            r#"enter=105 exit=95 hold_s=10 source="cpu/0/temp/package""#
        );
        assert_eq!(
            at_info[7].fields,
            r#"user="WORKSTATION\demo" rights=read,operate"#
        );
        assert_eq!(at_info[8].code.as_deref(), Some("controls_released"));
        assert_eq!(
            at_info[3].fields,
            r#"sensor="cpu/0/temp/package" tj_max=110"#
        );
    }

    #[test]
    fn the_tail_is_a_level_and_everything_worse_newest_last() {
        let all = lines();
        assert_eq!(tail(&all, Some("debug"), Some(500)).len(), 14);
        assert_eq!(tail(&all, None, Some(500)).len(), 11);
        assert_eq!(tail(&all, Some("warn"), Some(500)).len(), 1);
        assert_eq!(tail(&all, Some("error"), Some(500)).len(), 0);
        // An unknown level is read as `info`.
        assert_eq!(tail(&all, Some("loud"), Some(500)).len(), 11);
        // The newest of them, oldest first.
        let two = tail(&all, Some("debug"), Some(2));
        assert_eq!(two[0].message, "NVAPI answered slowly");
        assert_eq!(two[1].fields, "drives=2 ms=171");
        // Never more than five hundred, a hundred where nothing is said.
        let many: Vec<LogEntry> = (0..700)
            .map(|at| line(STARTED, at, "info", "t", "m", None, ""))
            .collect();
        assert_eq!(tail(&many, None, Some(9000)).len(), 500);
        assert_eq!(tail(&many, None, None).len(), 100);
        // A line of a level nobody knows is kept at every level.
        let odd = vec![line(STARTED, 0, "loud", "t", "m", None, "")];
        assert_eq!(tail(&odd, Some("error"), None).len(), 1);
    }

    #[test]
    fn a_service_brought_back_says_so() {
        let [starting, session] = restarted_lines(5000, r"WORKSTATION\demo", "read,operate");
        assert_eq!(
            (starting.at, starting.message.as_str()),
            (5000, "service starting")
        );
        assert_eq!(session.target, "hwcockpitd::ipc");
    }
}
