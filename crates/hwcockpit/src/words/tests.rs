// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What is the same in every language, and that every language says all of
//! it: the type makes each catalogue whole, these tests that the English is
//! English (ADR-0240).

use std::path::Path;
use std::time::Duration;

use hwcockpit_config::{Config, ExternalKind, FloorChange, LogLevel};
use hwcockpit_ipc::{
    Alarm, DriverInfo, EmergencyInfo, Frame, GraphicsInfo, GraphicsSensors, ProcessorInfo, Right,
    RpcError, SystemStatus, ValueState, WindowsInfo,
};
use hwcockpit_platform::desktop::language::Language;
use hwcockpit_platform::scm::StartType;

use super::*;

#[test]
fn a_missing_reading_is_not_a_zero() {
    // A fan standing still and a sensor that said nothing are different
    // facts, and a table that showed both as 0 would hide one of them.
    assert_eq!(reading(None, "speed"), "–");
    assert_eq!(reading(Some(0.0), "speed"), "0 rpm");
}

/// Stale as the service's log says it (ADR-0117); missing stays a dash.
#[test]
fn a_stale_value_is_marked_and_a_missing_one_is_not_a_number() {
    use hwcockpit_ipc::ValueQuality;

    let frame = Frame {
        seq: 1,
        t: 3000,
        layout: 1,
        s: vec![Some(41.0), None, None],
        c: Vec::new(),
        q: vec![
            ValueQuality {
                index: 1,
                state: ValueState::Stale,
                last: Some(47.5),
                since: Some(2000),
            },
            ValueQuality {
                index: 2,
                state: ValueState::Missing,
                last: None,
                since: Some(1000),
            },
        ],
        h: vec![],
    };
    assert_eq!(shown(&frame, 0, "temperature"), "41.0 °C");
    assert_eq!(shown(&frame, 1, "temperature"), "47.5 °C?");
    assert_eq!(shown(&frame, 2, "speed"), "–");
    assert!(any_stale(&frame));
}

#[test]
fn readings_carry_the_unit_of_their_kind() {
    assert_eq!(reading(Some(47.25), "temperature"), "47.2 °C");
    assert_eq!(reading(Some(1210.0), "speed"), "1210 rpm");
    assert_eq!(reading(Some(0.912), "voltage"), "0.912 V");
    assert_eq!(reading(Some(-53.0), "signal"), "-53 dBm");
    assert_eq!(reading(Some(0.15), "current"), "0.150 A");
    assert_eq!(reading(Some(123.4), "flow"), "123.4 l/h");
    assert_eq!(reading(Some(59.665), "energy"), "59.7 Wh");
    assert_eq!(reading(Some(79.5), "level"), "79.5 %");
}

#[test]
fn a_kind_this_build_does_not_know_still_shows_its_number() {
    // From a newer service. The number is the point; the unit is a bonus.
    assert_eq!(reading(Some(12.0), "something-new"), "12.0 ");
}

#[test]
fn a_voltage_is_shown_to_the_millivolt() {
    assert_eq!(reading(Some(0.85), "voltage"), "0.850 V");
    assert_eq!(reading(Some(12.096), "voltage"), "12.096 V");
}

#[test]
fn memory_is_shown_in_binary_units() {
    assert_eq!(reading(Some(1_382_178_816.0), "data"), "1.3 GiB");
    assert_eq!(reading(Some(52_428_800.0), "data"), "50 MiB");
    assert_eq!(
        reading(Some(5_123.0 * 3600.0), "duration"),
        "5123 h",
        "a drive counts its hours"
    );
    assert_eq!(reading(Some(900.0), "duration"), "15 min");
    assert_eq!(reading(Some(842.0), "count"), "842", "things, not tenths");
}

#[test]
fn an_identifier_is_shortened_from_the_back() {
    // The end of an identifier is what distinguishes it; the front is the
    // same for every sensor of a device.
    assert_eq!(short("lpc/nct6791d/temp/0"), "temp/0");
    assert_eq!(short("mock/board/fan/1"), "fan/1");
    assert_eq!(short("short"), "short");
}

#[test]
fn durations_are_read_at_the_scale_they_are_at() {
    assert_eq!(duration(42), "42 s");
    assert_eq!(duration(90), "1 min 30 s");
    assert_eq!(duration(7_384), "2 h 3 min");
}

/// German until somebody says otherwise, per thread, so that a test that
/// asks for English leaves the next one German.
#[test]
fn the_speech_is_german_until_told_otherwise() {
    assert_eq!(speech().unknown_command("x"), German.unknown_command("x"));
    speak(Language::English);
    assert_eq!(speech().unknown_command("x"), English.unknown_command("x"));
    let other = std::thread::spawn(|| speech().unknown_command("x"))
        .join()
        .expect("the thread ends");
    assert_eq!(other, German.unknown_command("x"));
    speak(Language::German);
    assert_eq!(speech().unknown_command("x"), German.unknown_command("x"));
}

/// Every label of the status fits the column it is padded to, in both
/// languages - a longer one would push its line out of the column.
#[test]
fn every_label_fits_the_status_s_column() {
    for words in [&German as &dyn Words, &English] {
        for label in LABELS {
            let said = words.label(label);
            assert!(said.chars().count() <= 17, "{said}");
        }
    }
    assert_eq!(labelled(Label::Service), "  Dienst           : ");
    assert_eq!(labelled(Label::CalibrateFirst), "  Erst kalibrieren : ");
}

const LABELS: [Label; 24] = [
    Label::Service,
    Label::SignedIn,
    Label::Regulation,
    Label::Configuration,
    Label::BusBusy,
    Label::Undriveable,
    Label::AllFull,
    Label::Waiting,
    Label::ProveFirst,
    Label::StandingStill,
    Label::CalibrateFirst,
    Label::Profile,
    Label::Uptime,
    Label::Cycles,
    Label::Driver,
    Label::Windows,
    Label::Chips,
    Label::Chip,
    Label::Processor,
    Label::Graphics,
    Label::Rule,
    Label::Alarms,
    Label::Alarm,
    Label::Note,
];

pub(super) fn a_status(holding: Option<&str>) -> SystemStatus {
    SystemStatus {
        regulating: false,
        holding: holding.map(str::to_owned),
        emergency: false,
        emergency_state: "armed".to_owned(),
        emergency_controls: Some(0),
        emergency_devices: Vec::new(),
        uptime_s: 0,
        cycles: 0,
        active_profile: None,
        config_sealed: None,
        config_too_new: None,
        busy: Vec::new(),
        unchecked: Vec::new(),
        uncheckable: Vec::new(),
        awaiting_consent: Vec::new(),
        unproven: Vec::new(),
        frozen: Vec::new(),
        undriveable: Vec::new(),
        all_full: false,
        alarms: Vec::new(),
        process_memory_bytes: None,
    }
}

pub(super) fn an_alarm(code: &str, state: &str, source: Option<&str>) -> Alarm {
    Alarm {
        id: 1,
        code: code.to_owned(),
        priority: "high".to_owned(),
        state: state.to_owned(),
        since: 0,
        cleared: (state == "cleared_unacknowledged").then_some(60_000),
        source: source.map(str::to_owned),
        duty: None,
        start: None,
        held_s: None,
        unreturned: false,
        unreached: false,
    }
}

pub(super) fn a_rule(basis: &str, hold_s: f32) -> EmergencyInfo {
    EmergencyInfo {
        sources: vec!["cpu/0/temp/package".to_owned()],
        enter_celsius: 92.0,
        exit_celsius: 82.0,
        hold_s,
        basis: basis.to_owned(),
        by_itself: None,
        bounds: None,
    }
}

fn a_processor() -> ProcessorInfo {
    ProcessorInfo {
        vendor: "intel".to_owned(),
        brand: "Intel(R) Core(TM) Ultra 7 155H".to_owned(),
        family: 6,
        model: 0xAA,
        sensor: "cpu/0/temp/package".to_owned(),
        reading: "package".to_owned(),
        tj_max_celsius: Some(110.0),
        tcc_offset_kelvin: Some(10.0),
        throttle_celsius: Some(100.0),
        module: hwcockpit_ipc::ModuleInfo {
            name: "IntelMSR".to_owned(),
            release: "0.2.11".to_owned(),
            file: None,
            sha256: None,
        },
        power: None,
        cores: Vec::new(),
        chiplets: Vec::new(),
        voltages: Vec::new(),
        clocks: Vec::new(),
        loads: Vec::new(),
        core_classes: Vec::new(),
        power_limits: None,
        power_info: None,
        turbo_mhz: Vec::new(),
        limited_package: None,
        limited_cores: None,
        limited_memory: None,
        powers: Vec::new(),
        voltages_requested: false,
        regulator_core: None,
        regulator_soc: None,
        smu: None,
        telemetry: None,
        npu: None,
        particulars: None,
    }
}

pub(super) fn a_refusal(message: &str, data: Option<serde_json::Value>) -> RpcError {
    RpcError {
        code: -32000,
        message: message.to_owned(),
        data,
    }
}

/// The codes of the service each text is worded from, as the German
/// catalogue knows them - the ones a newer service may add are said as they
/// came in both languages.
const HOLDING: [&str; 11] = [
    "starting",
    "no_writable_control",
    "no_control",
    "nothing_assigned",
    "emergency_unarmed",
    "unguarded",
    "data_directory_unsafe",
    "state_unreadable",
    "emergency_source_lost",
    "released",
    "something_new",
];
const WARNINGS: [&str; 11] = [
    "driver_unavailable",
    "driver_outdated",
    "driver_untrusted",
    "driver_certificate_new",
    "driver_library_outdated",
    "driver_too_new",
    "no_mainboard_chip",
    "emergency_unarmed",
    "unguarded",
    "data_directory_unsafe",
    "something_new",
];
const REASONS: [&str; 16] = [
    "curve",
    "manual",
    "blind",
    "implausible",
    "hardware",
    "emergency",
    "calibration",
    "foreign",
    "foreign_unreturned",
    "undriveable",
    "undriveable_unreached",
    "source_lost",
    "all_full",
    "stall_full",
    "proof",
    "something_new",
];
const CALIBRATION: [&str; 18] = [
    "cancelled",
    "lease_expired",
    "disconnected",
    "no_speed_reading",
    "never_turned",
    "emergency",
    "source_lost",
    "stall_full",
    "out_of_budget",
    "does_not_follow",
    "write_failed",
    "not_stored",
    "machine_woke",
    "rescanned",
    "stopping",
    "lost",
    "did_not_move",
    "something_new",
];
const PROOF: [&str; 7] = [
    "before",
    "driven",
    "handing_back",
    "returning",
    "not_as_found",
    "did_not_return",
    "something_new",
];
const UNSUPPORTED: [&str; 19] = [
    "pump",
    "pump_not_ruled_out",
    "emergency_unarmed",
    "unguarded",
    "data_directory_unsafe",
    "state_unreadable",
    "no_speed_sensor",
    "not_writable",
    "no_consent",
    "uncheckable",
    "unproven",
    "card",
    "released",
    "no_chip",
    "driven",
    "foreign",
    "pump_runs_high",
    "not_ready",
    "something_new",
];
const MESSAGES: [&str; 10] = [
    "unauthorized",
    "method_not_found",
    "protocol_mismatch",
    "invalid_params",
    "not_found",
    "unsupported",
    "busy",
    "validation_failed",
    "conflict",
    "something_new",
];
const KEPT: [&str; 11] = [
    "general.log_level",
    "general.event_log",
    "general.embedded_controller",
    "general.smu_table",
    "general.asus_firmware_fans",
    "safety",
    "security",
    "controls.role",
    "controls.pump_ruled_out",
    "controls.zero_rpm_allowed",
    "something.new",
];
const ALARMS: [&str; 10] = [
    "emergency",
    "pump_stopped",
    "fan_stopped",
    "emergency_source_lost",
    "sensor_failed",
    "foreign_writer",
    "bus_held",
    "control_undriveable",
    "state_unreadable",
    "something_new",
];
const STATES: [(&str, Option<&str>); 14] = [
    ("off", None),
    ("reading", None),
    ("no_driver", None),
    ("stopped", None),
    ("stopped", Some("bank_not_restored")),
    ("stopped", Some("failed")),
    ("stopped", Some("code_name")),
    ("stopped", Some("version_moved")),
    ("unlisted", None),
    ("no_interface", Some("no_class")),
    ("no_interface", Some("no_instance")),
    ("no_interface", Some("access_denied")),
    ("unknown_version", None),
    ("implausible", Some("memory_speed_unknown")),
];
const BASES: [&str; 7] = [
    "throttle",
    "near_limit",
    "stated",
    "assumed",
    "set",
    "simulator",
    "something_new",
];

/// Everything a catalogue says, each text under the call that says it, with
/// the same arguments for every catalogue - every method of [`Words`], and
/// each with every code it has words for.
#[expect(
    clippy::too_many_lines,
    reason = "one line a text; split, it would be one list in several places"
)]
fn everything(words: &dyn Words) -> Vec<(String, String)> {
    let mut said: Vec<(String, String)> = Vec::new();
    let mut put = |case: &str, text: String| said.push((case.to_owned(), text));
    let file = Path::new("C:/x/config.json");
    let error = "the error";
    let config = Config::default();
    let rights = [Right::Read, Right::Operate, Right::Manage, Right::Unknown];

    put("moment", words.moment(1_800_000_000));
    put("unknown_command", words.unknown_command("x"));
    put("unknown_option", words.unknown_option("-x"));
    put(
        "unknown_subcommand",
        words.unknown_subcommand("x", &["a", "b"]),
    );
    put("unknown_value", words.unknown_value("x", &["on", "off"]));
    put(
        "unknown_log_level",
        words.unknown_log_level("x", &["error"]),
    );
    put(
        "unknown_start_type",
        words.unknown_start_type("x", &["manual"]),
    );
    put("unknown_flag", words.unknown_flag("--x", &["--load"]));
    put("extra_argument", words.extra_argument("x"));
    put("usage", words.usage().join("\n"));
    put("rights", words.rights(&rights));
    put("rights()", words.rights(&[]));
    for deed in [
        Deed::Backups,
        Deed::Reload,
        Deed::FullSpeed,
        Deed::LogLevel,
        Deed::Switch(Switch::EventLog),
        Deed::Switch(Switch::EmbeddedController),
        Deed::Switch(Switch::SmuTable),
        Deed::Switch(Switch::AsusFans),
        Deed::Programs,
        Deed::Floor,
        Deed::Consent,
        Deed::OutputConsent,
        Deed::Prove,
    ] {
        put(&format!("needs_right({deed:?})"), words.needs_right(deed));
    }
    put(
        "then_as_administrator",
        words.then_as_administrator(Some("c")),
    );
    put("then_as_administrator()", words.then_as_administrator(None));
    put(
        "needs_administrator",
        words.needs_administrator().to_owned(),
    );
    put("as_administrator", words.as_administrator("c"));
    put("internal_error", words.internal_error().to_owned());
    put("unreachable", words.unreachable().to_owned());
    put("unreachable_check", words.unreachable_check().to_owned());
    put("untrusted", words.untrusted().to_owned());
    put("untrusted_other", words.untrusted_other(1, 2));
    put(
        "untrusted_unregistered",
        words.untrusted_unregistered().to_owned(),
    );
    put(
        "untrusted_nothing_sent",
        words.untrusted_nothing_sent().to_owned(),
    );
    put("timeout", words.timeout(Duration::from_secs(5)));
    put("refused_by_service", words.refused_by_service("x"));
    for reason in UNSUPPORTED {
        let refusal = a_refusal(
            "unsupported",
            Some(serde_json::json!({ "reason": reason, "control": "hid/x/control/0" })),
        );
        put(
            &format!("refusal(unsupported, {reason})"),
            words.refusal(&refusal),
        );
    }
    for message in MESSAGES {
        put(
            &format!("refusal({message})"),
            words.refusal(&a_refusal(message, None)),
        );
    }
    put(
        "refusal(busy, calibrating)",
        words.refusal(&a_refusal(
            "busy",
            Some(serde_json::json!({ "calibrating": "lpc/x/control/1" })),
        )),
    );
    put("connection_dropped", words.connection_dropped().to_owned());
    put("not_understood", words.not_understood().to_owned());
    put("changed_elsewhere", words.changed_elsewhere().to_owned());
    for label in LABELS {
        put(&format!("label({label:?})"), words.label(label).to_owned());
    }
    put("connected", words.connected("HardwareCockpit 1", 3));
    for code in HOLDING {
        put(
            &format!("regulating({code})"),
            words.regulating(&a_status(Some(code))),
        );
    }
    put("regulating(None)", words.regulating(&a_status(None)));
    put(
        "regulating(regulating)",
        words.regulating(&SystemStatus {
            regulating: true,
            ..a_status(None)
        }),
    );
    put(
        "regulating(emergency)",
        words.regulating(&SystemStatus {
            emergency: true,
            ..a_status(None)
        }),
    );
    let sealed = |code: &str, kept: Option<u64>| SystemStatus {
        config_sealed: Some(code.to_owned()),
        config_too_new: Some(hwcockpit_ipc::ConfigTooNew {
            found: 2,
            known: 1,
            kept,
            kept_format: kept.map(|_| 1),
        }),
        ..a_status(None)
    };
    for (case, status) in [
        ("unreadable", sealed("unreadable", None)),
        ("too_new, kept", sealed("too_new", Some(1_800_000_000))),
        ("too_new", sealed("too_new", None)),
    ] {
        put(
            &format!("config_sealed({case})"),
            words.config_sealed(&status).unwrap_or_default(),
        );
    }
    let controls = ["lpc/nct6687d/control/1".to_owned()];
    put("bus_busy", words.bus_busy(&["lpc/nct6798d".to_owned()]));
    put("undriveable", words.undriveable(&controls));
    put("all_full", words.all_full().to_owned());
    put("awaiting_consent", words.awaiting_consent(&controls));
    put("uncheckable", words.uncheckable(&controls));
    put("unproven", words.unproven(&controls));
    put("frozen", words.frozen(&controls));
    put("unchecked", words.unchecked(&controls));
    for (case, driver) in [
        ("present", (true, None, None)),
        ("missing", (false, None, Some("not_installed"))),
        ("missing()", (false, None, None)),
    ] {
        put(
            &format!("driver({case})"),
            words.driver(&DriverInfo {
                usable: driver.0,
                version: driver.1,
                problem: driver.2.map(str::to_owned),
                installed: None,
                minimum: None,
            }),
        );
    }
    put(
        "windows",
        words.windows(&WindowsInfo {
            name: "Windows 11 Pro".to_owned(),
            display_version: Some("24H2".to_owned()),
            version: "10.0.26100".to_owned(),
            build: 26_100,
            revision: Some(6899),
            firmware: "uefi".to_owned(),
            secure_boot: Some(true),
            memory_integrity: Some(false),
            driver_blocklist: None,
            booted: None,
        }),
    );
    put("no_chip", words.no_chip().to_owned());
    put("writable", words.writable(true).to_owned());
    put("writable()", words.writable(false).to_owned());
    put("processor", words.processor(&a_processor()));
    put(
        "processor()",
        words.processor(&ProcessorInfo {
            tj_max_celsius: None,
            ..a_processor()
        }),
    );
    put(
        "graphics",
        words.graphics(&GraphicsInfo {
            vendor: "intel".to_owned(),
            name: "Intel(R) Arc(TM) Graphics".to_owned(),
            integrated: true,
            pci: None,
            prefix: "gpu/0".to_owned(),
            sensors: GraphicsSensors {
                total: None,
                engines: vec!["3d".to_owned()],
                shared_used: None,
                shared_total: None,
                dedicated_used: None,
                dedicated_total: None,
                power: Some("p".to_owned()),
                clock: Some("c".to_owned()),
                temperature: Some("t".to_owned()),
                voltage: Some("v".to_owned()),
                fan_speed: None,
            },
            power_module: None,
            library: None,
            throttle_celsius: None,
            highest_celsius: None,
        }),
    );
    for basis in BASES {
        for hold in [0.0, 3.0] {
            put(
                &format!("rule({basis}, {hold})"),
                words.rule(&a_rule(basis, hold), &a_status(None)),
            );
        }
    }
    put(
        "rule(holds, moves nothing)",
        words.rule(
            &a_rule("throttle", 3.0),
            &SystemStatus {
                emergency_state: "active".to_owned(),
                emergency_controls: Some(0),
                ..a_status(None)
            },
        ),
    );
    put("rule_unarmed", words.rule_unarmed().to_owned());
    put("alarm_counts()", words.alarm_counts(&[]));
    put(
        "alarm_counts",
        words.alarm_counts(&[
            an_alarm("fan_stopped", "active_unacknowledged", None),
            an_alarm("fan_stopped", "active_acknowledged", None),
        ]),
    );
    for code in ALARMS {
        for source in [Some("lpc/x/control/1"), None] {
            for state in [
                "active_unacknowledged",
                "active_acknowledged",
                "cleared_unacknowledged",
            ] {
                put(
                    &format!("alarm({code}, {source:?}, {state})"),
                    words.alarm(&an_alarm(code, state, source), 120_000),
                );
            }
        }
    }
    for code in WARNINGS {
        put(&format!("warning({code})"), words.warning(code));
    }
    put("no_reading", words.no_reading().to_owned());
    put("column_id", words.column_id().to_owned());
    put("column_name", words.column_name().to_owned());
    put("column_value", words.column_value().to_owned());
    put("column_duty", words.column_duty().to_owned());
    put("output", words.output().to_owned());
    for code in REASONS {
        for duty in [None, Some(45.0)] {
            for control in ["lpc/x/control/1", "hid/x/control/0"] {
                put(
                    &format!("reason({code}, {duty:?}, {control})"),
                    words.reason(code, duty, control),
                );
            }
        }
    }
    put("stale_legend", words.stale_legend().to_owned());
    put("ctrl_c_hard", words.ctrl_c_hard().to_owned());
    put("cycle", words.cycle().to_owned());
    put("hardware_changed", words.hardware_changed().to_owned());
    put("protocol_version", words.protocol_version().to_owned());
    put("build", words.build("abc", "2026-11-12"));
    put(
        "service_version",
        words.service_version("HardwareCockpit 1", 3),
    );
    put(
        "service_unreachable_short",
        words.service_unreachable_short().to_owned(),
    );
    put("rescan_needs_operate", words.rescan_needs_operate(&rights));
    put("rescanning", words.rescanning());
    put("rescan_late", words.rescan_late(10));
    for (sensors, outputs) in [(0, 0), (1, 1), (2, 2)] {
        put(
            &format!("rescanned({sensors}, {outputs})"),
            words.rescanned(sensors, outputs),
        );
    }
    put("came", words.came().to_owned());
    put("went", words.went().to_owned());
    put("same_hardware", words.same_hardware().to_owned());
    put("which_output", words.which_output());
    put("tachometer_missing", words.tachometer_missing().to_owned());
    put("ctrl_c_cancels", words.ctrl_c_cancels().to_owned());
    put("ctrl_c_hard_fan", words.ctrl_c_hard_fan().to_owned());
    put("cancel_unconfirmed", words.cancel_unconfirmed().to_owned());
    put("calibrating", words.calibrating("a", "b"));
    put("calibration_what", words.calibration_what().to_owned());
    put("calibration_loud", words.calibration_loud().to_owned());
    put("duty_column", words.duty_column().to_owned());
    put("speed_column", words.speed_column().to_owned());
    put("candidate_named", words.candidate_named("x"));
    put("candidate_used", words.candidate_used().to_owned());
    put("which_tachometer", words.which_tachometer().to_owned());
    put("name_tachometer", words.name_tachometer().to_owned());
    put("calibration_stored", words.calibration_stored().to_owned());
    put("result_start", words.result_start().to_owned());
    put("result_stop", words.result_stop().to_owned());
    put("speed_label", words.speed_label().to_owned());
    put("rpm_range", words.rpm_range(400, 1800));
    put("points_label", words.points_label().to_owned());
    put("paired_label", words.paired_label().to_owned());
    put("done", words.done().to_owned());
    for code in CALIBRATION {
        put(
            &format!("calibration_failed({code})"),
            words.calibration_failed(Some(code)),
        );
        put(
            &format!("identify_failed({code})"),
            words.identify_failed(Some(code)),
        );
    }
    put("calibration_failed()", words.calibration_failed(None));
    put("identify_failed()", words.identify_failed(None));
    put("handed_back", words.handed_back().to_owned());
    put(
        "identify_running(1)",
        words.identify_running("a", 80.0, 30.0, 1),
    );
    put(
        "identify_running(3)",
        words.identify_running("a", 80.0, 30.0, 3),
    );
    put("identify_takes", words.identify_takes().to_owned());
    put("identify_none", words.identify_none().join("\n"));
    put("followed", words.followed("x"));
    put("followed_rpm", words.followed_rpm(1200.0, 500.0));
    put("several_followed", words.several_followed().to_owned());
    put("nothing_stored", words.nothing_stored().to_owned());
    put(
        "pair_by_calibrating",
        words.pair_by_calibrating().to_owned(),
    );
    for control in ["lpc/x/control/1", "hid/x/control/0"] {
        put(
            &format!("proof_opening({control})"),
            words.proof_opening(control, "b", 80.0).join("\n"),
        );
        for code in PROOF {
            put(
                &format!("proof_part({code}, {control})"),
                words.proof_part(code, control).unwrap_or(code).to_owned(),
            );
            put(
                &format!("proof_problem({code}, {control})"),
                words.proof_problem(code, control),
            );
        }
        put(
            &format!("proof_passed({control})"),
            words.proof_passed(800.0, 1500.0, 810.0, control),
        );
        put(
            &format!("proof_passed_why({control})"),
            words.proof_passed_why(control).to_owned(),
        );
    }
    put("proof_passed_line", words.proof_passed_line("x"));
    put("proof_failed", words.proof_failed(Some("x")));
    put("proof_failed()", words.proof_failed(None));
    put("proof_record", words.proof_record("x.log"));
    put("which_chip", words.which_chip().to_owned());
    put("consent_question", words.consent_question().to_owned());
    put("consented", words.consented("lpc/x"));
    put("consent_given_why", words.consent_given_why().to_owned());
    put(
        "output_consent_question",
        words.output_consent_question().to_owned(),
    );
    put(
        "output_consent_given_why",
        words.output_consent_given_why().to_owned(),
    );
    put(
        "file_name_missing",
        words.file_name_missing("hwcockpit config import"),
    );
    put("reload_takes_nothing", words.reload_takes_nothing("x"));
    put("backups_none", words.backups_none().to_owned());
    put("backups_heading", words.backups_heading().to_owned());
    put("backup_damaged", words.backup_damaged().to_owned());
    put("backup_holds(1, 1)", words.backup_holds(1, 1));
    put("backup_holds(2, 2)", words.backup_holds(2, 2));
    put("backup_format", words.backup_format(1));
    put("not_json_writable", words.not_json_writable().to_owned());
    put("not_written", words.not_written(file, &error));
    put("not_opened", words.not_opened(file, &error));
    put("not_read", words.not_read(file, &error));
    put("not_json", words.not_json(file, &error));
    put("too_large", words.too_large(file, 5, 3));
    put("not_a_config", words.not_a_config(file, &error));
    put("contents", words.contents(&config));
    put("exported", words.exported(file));
    put("export_revision", words.export_revision(3, "x"));
    put(
        "exported_without_accounts",
        words.exported_without_accounts().to_owned(),
    );
    put("importing", words.importing(file, "x"));
    put("imported()", words.imported(&[]));
    for path in KEPT {
        put(
            &format!("imported({path})"),
            words.imported(&[path.to_owned()]),
        );
    }
    put(
        "imported(several)",
        words.imported(&KEPT.map(str::to_owned)),
    );
    put("now_revision", words.now_revision(3));
    put(
        "log_level_kept",
        words.log_level_kept(LogLevel::Warn, &rights),
    );
    put("not_imported", words.not_imported(file));
    put("reloaded", words.reloaded(3));
    put("nothing_to_reload", words.nothing_to_reload().to_owned());
    put("reload_refused", words.reload_refused().to_owned());
    put(
        "previous_config_holds",
        words.previous_config_holds().to_owned(),
    );
    put("would_be_invalid", words.would_be_invalid(file));
    put("invalid_here", words.invalid_here(file));
    put("valid", words.valid(file, "x"));
    put("too_new", words.too_new(Some((2, 1))));
    put("too_new()", words.too_new(None));
    put("only_warnings", words.only_warnings("--accept-warnings"));
    put(
        "history_verb_missing",
        words.history_verb_missing().to_owned(),
    );
    put(
        "history_file_missing",
        words.history_file_missing().to_owned(),
    );
    put("no_sensors", words.no_sensors().to_owned());
    put("no_sensor_with", words.no_sensor_with("x"));
    put(
        "history_written",
        words.history_written(2, 3, file, Some(("a", "b"))),
    );
    put("history_written()", words.history_written(2, 0, file, None));
    put("seconds_missing", words.seconds_missing("--seconds"));
    put("detailed_only", words.detailed_only("--load"));
    put("not_a_duration", words.not_a_duration("x", 3600));
    put(
        "report_right_missing",
        words.report_right_missing().to_owned(),
    );
    put("report_busy", words.report_busy().to_owned());
    put("report_empty", words.report_empty().to_owned());
    put("report_written", words.report_written(file));
    put("report_read_first", words.report_read_first().to_owned());
    put("detailed_written", words.detailed_written(file));
    put(
        "service_program_missing",
        words.service_program_missing(file, "a.exe", "b.exe"),
    );
    for ended in [
        Ended::Written,
        Ended::Declined,
        Ended::NoFile,
        Ended::Misplaced,
        Ended::Failed(1),
        Ended::StillRunning,
        Ended::NotStarted,
    ] {
        for left in [true, false] {
            put(
                &format!("detailed_ended({ended:?}, {left})"),
                words.detailed_ended(ended, "2 min", file, left).join("\n"),
            );
        }
    }
    put("detailed_announced", words.detailed_announced("1 min"));
    put("tick_load", words.tick_load().to_owned());
    put("tick_load_risk", words.tick_load_risk().to_owned());
    put("tick_firmware", words.tick_firmware().to_owned());
    put("tick_firmware_risk", words.tick_firmware_risk().to_owned());
    put("tick_registers", words.tick_registers().to_owned());
    put(
        "tick_registers_risk",
        words.tick_registers_risk().to_owned(),
    );
    put("no_ticks", words.no_ticks().to_owned());
    put("waited_at_most", words.waited_at_most("2 min"));
    put("which_start_type", words.which_start_type().to_owned());
    put("what_of_service", words.what_of_service().to_owned());
    put("scm_failed", words.scm_failed(&error));
    put("service_stopped", words.service_stopped());
    put(
        "service_not_running",
        words.service_not_running().to_owned(),
    );
    put("service_running", words.service_running().to_owned());
    put(
        "service_already_running",
        words.service_already_running().to_owned(),
    );
    put(
        "service_not_installed",
        words.service_not_installed("HardwareCockpit"),
    );
    put("service_disabled", words.service_disabled().to_owned());
    put("service_ended", words.service_ended(1));
    put(
        "service_held_by_another_run",
        words.service_held_by_another_run().to_owned(),
    );
    put(
        "service_pending(stop)",
        words.service_pending(30, true, "HardwareCockpit"),
    );
    put(
        "service_pending(start)",
        words.service_pending(30, false, "HardwareCockpit"),
    );
    for how in [
        StartType::Automatic,
        StartType::Manual,
        StartType::Disabled,
        StartType::Other,
    ] {
        let name = words.start_type_name(how);
        put(
            &format!("start_type({how:?})"),
            format!(
                "{name} {} {}",
                words.start_type_changed(name),
                words.start_type_means(how)
            ),
        );
    }
    put("start_type_not_set", words.start_type_not_set("x"));
    put("what_of_driver", words.what_of_driver().to_owned());
    put("driver_setup_missing", words.driver_setup_missing(file));
    put("driver_setup_altered", words.driver_setup_altered(file));
    put("driver_installing", words.driver_installing().to_owned());
    put(
        "driver_setup_not_started",
        words.driver_setup_not_started(&error),
    );
    put("driver_installed", words.driver_installed().to_owned());
    put(
        "driver_needs_reboot",
        words.driver_needs_reboot().to_owned(),
    );
    put("driver_failed", words.driver_failed(1));
    put("driver_no_code", words.driver_no_code().to_owned());
    for switch in [
        Switch::EventLog,
        Switch::EmbeddedController,
        Switch::SmuTable,
        Switch::AsusFans,
    ] {
        for on in [true, false] {
            put(
                &format!("switch_line({switch:?}, {on})"),
                words.switch_line(switch, on, !on),
            );
            put(
                &format!("already({switch:?}, {on})"),
                words.already(switch, on),
            );
        }
        put(
            &format!("silent_about({switch:?})"),
            words.silent_about(switch).to_owned(),
        );
    }
    for on in [true, false] {
        put(
            &format!("changed({on})"),
            [
                words.event_log_changed(on),
                words.ec_changed(on),
                words.af_changed(on),
                words.smu_changed(on),
            ]
            .join(" "),
        );
    }
    put("event_log_where", words.event_log_where().to_owned());
    put("event_log_what", words.event_log_what().to_owned());
    put("event_log_rest", words.event_log_rest().to_owned());
    put("event_log_always", words.event_log_always().to_owned());
    put("ec_risk", words.ec_risk().to_owned());
    put("af_risk", words.af_risk().to_owned());
    put("smu_risk", words.smu_risk().to_owned());
    for (state, reason) in STATES {
        put(
            &format!("ec_state({state}, {reason:?})"),
            words.ec_state(state, reason),
        );
        put(
            &format!("smu_state({state}, {reason:?})"),
            words.smu_state(state, reason),
        );
        for listed in [true, false] {
            put(
                &format!("af_state({state}, {reason:?}, {listed})"),
                words.af_state(state, reason, listed),
            );
        }
    }
    put("af_listed", words.af_listed("X"));
    put("af_read", words.af_read("x"));
    put("smu_version", words.smu_version(0x0038_0805));
    put("smu_memory_clock", words.smu_memory_clock(1600.0, 1600.0));
    for level in [
        LogLevel::Error,
        LogLevel::Warn,
        LogLevel::Info,
        LogLevel::Debug,
    ] {
        put(
            &format!("log_level({level:?})"),
            format!(
                "{} {} {}",
                words.log_level_line(level, true),
                words.log_level_changed(level),
                words.log_level_already(level)
            ),
        );
    }
    put("log_files_line", words.log_files_line(Some("C:/logs")));
    put("log_files_line()", words.log_files_line(None));
    put(
        "log_level_overridden",
        words.log_level_overridden().to_owned(),
    );
    put("which_floor_change", words.which_floor_change());
    put("not_a_percent", words.not_a_percent("x"));
    put("unknown_output", words.unknown_output("lpc/x/control/1"));
    for change in [
        FloorChange::PumpOff,
        FloorChange::NoPump,
        FloorChange::MayStand,
        FloorChange::Minimum(20.0),
        FloorChange::Stop(Some(25.0)),
        FloorChange::Stop(None),
    ] {
        put(
            &format!("floor_changed({change:?})"),
            words.floor_changed("lpc/x/control/1", change),
        );
        put(
            &format!("floor_already({change:?})"),
            words.floor_already("lpc/x/control/1", change),
        );
    }
    put("floor_conflict", words.floor_conflict().to_owned());
    put("floor_invalid", words.floor_invalid("why"));
    put("which_program", words.which_program().to_owned());
    put("already_allowed", words.already_allowed("p"));
    put("allowed_now", words.allowed_now("p"));
    put("not_waiting", words.not_waiting("p"));
    put("denied_new", words.denied_new("p"));
    put("denied", words.denied("p"));
    put("neither", words.neither("p"));
    put("revoked", words.revoked("p"));
    put("no_programs", words.no_programs().to_owned());
    put("program_waiting", words.program_waiting("n", "i", "a", 5));
    put("allow_or_deny", words.allow_or_deny("i"));
    put("program_allowed", words.program_allowed("n", "i", "a", 5));
    for kind in [
        ExternalKind::Temperature,
        ExternalKind::Speed,
        ExternalKind::Flow,
    ] {
        put(
            &format!("external_kind({kind:?})"),
            words.external_kind(kind).to_owned(),
        );
    }
    put("full_speed_asked", words.full_speed_asked().to_owned());
    put(
        "full_speed_not_unreadable",
        words.full_speed_not_unreadable().to_owned(),
    );
    put("what_of_window", words.what_of_window().to_owned());
    put("window_opening", words.window_opening().to_owned());
    put("window_hidden", words.window_hidden().to_owned());
    put(
        "interface_not_running",
        words.interface_not_running().to_owned(),
    );
    put("interface_unreachable", words.interface_unreachable(&error));
    put(
        "interface_not_elevated",
        words.interface_not_elevated().to_owned(),
    );
    put("interface_missing", words.interface_missing().to_owned());
    put("interface_starting", words.interface_starting().to_owned());
    put("not_started", words.not_started(file, &error));
    said
}

/// The texts that are the same words in both languages, and rightly so: a
/// name, a symbol - and a code a newer service sent, which both print as it
/// came.
fn alike(case: &str, text: &str) -> bool {
    let bare_code = text
        .chars()
        .all(|letter| letter.is_ascii_lowercase() || letter == '_' || letter == '.');
    bare_code
        || matches!(
            case,
            "column_name"
                | "label(Windows)"
                | "label(Chips)"
                | "label(Chip)"
                | "label(Alarm)"
                | "export_revision"
        )
}

/// Every text has its English, and the English is not the German: no call
/// that the German catalogue words says the same in English, nor anything
/// only German writes - an umlaut, a sharp s, the German opening quote. The
/// type makes every catalogue whole; this makes the English one English
/// (ADR-0240).
#[test]
fn every_text_is_said_in_english_and_not_in_german() {
    let german = everything(&German);
    let english = everything(&English);
    assert_eq!(german.len(), english.len());
    for ((case, de), (same_case, en)) in german.iter().zip(&english) {
        assert_eq!(case, same_case);
        assert!(!en.is_empty() || de.is_empty(), "{case}: no English");
        assert!(
            !en.contains(['ä', 'ö', 'ü', 'Ä', 'Ö', 'Ü', 'ß', '„']),
            "{case}: German in the English: {en}"
        );
        if !alike(case, de) {
            assert_ne!(de, en, "{case}: the English is the German");
        }
    }
}

/// The German says writing, the command line and bringing a saved copy
/// back by the window's one word for each, since 2026-11-14
/// (`crates/hwcockpit-ui/src/words/de.rs`): "angesteuert" or "schreiben"
/// where "beschreiben" read as "describe", "Kommandozeile" and not
/// "Befehlszeile", "wiederherstellen" and not "zurücklegen".
#[test]
fn the_german_says_the_window_s_one_word_for_writing_the_command_line_and_restoring() {
    for (case, text) in everything(&German) {
        for old in [
            "beschrieb",
            "beschreib",
            "Befehlszeile",
            "zurückleg",
            "zurückgeleg",
        ] {
            assert!(!text.contains(old), "{case} says “{old}”: {text}");
        }
    }
}

/// One sensor and one moment of an export are each said in the singular,
/// in either language, as the window counts its sensors.
#[test]
fn a_count_of_one_says_its_noun_in_the_singular() {
    let file = Path::new("a.csv");
    assert_eq!(
        German.history_written(1, 1, file, None),
        "1 Sensor, 1 Zeitpunkt nach a.csv geschrieben."
    );
    assert_eq!(
        English.history_written(1, 1, file, None),
        "1 sensor, 1 moment written to a.csv."
    );
    assert_eq!(
        English.history_written(2, 0, file, None),
        "2 sensors, 0 moments written to a.csv."
    );
}

/// A code the service sends that neither catalogue knows is said as it
/// came, in either language - it is still information.
#[test]
fn a_code_neither_language_knows_is_said_as_it_came() {
    for words in [&German as &dyn Words, &English] {
        assert_eq!(
            words.regulating(&a_status(Some("something_new"))),
            "something_new"
        );
        assert_eq!(words.warning("something_new"), "something_new");
        assert_eq!(
            words.reason("something_new", None, "lpc/x/control/1"),
            "something_new"
        );
        assert_eq!(words.ec_state("something_new", None), "something_new");
        assert_eq!(words.smu_state("something_new", None), "something_new");
        assert_eq!(
            words.af_state("something_new", None, false),
            "something_new"
        );
        assert!(
            words
                .alarm(&an_alarm("something_new", "active_acknowledged", None), 0)
                .contains("something_new")
        );
    }
}

/// The usage names every command in both languages, in the same order and
/// with the same command words: what a script types is the same in every
/// language (since 2026-10-21).
#[test]
fn the_usage_names_the_same_commands_in_both_languages() {
    let commands = |lines: Vec<String>| -> Vec<String> {
        lines
            .into_iter()
            .filter(|line| line.starts_with("  ") && !line.starts_with("   "))
            .map(|line| {
                line.split_whitespace()
                    .take_while(|word| {
                        !word.starts_with(['<', '['])
                            && !word.starts_with(|letter: char| letter.is_uppercase())
                    })
                    .take(2)
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect()
    };
    let german = commands(German.usage());
    assert!(german.len() >= 30, "{german:?}");
    assert_eq!(german, commands(English.usage()));
    for words in [&German as &dyn Words, &English] {
        assert!(
            words
                .usage()
                .iter()
                .any(|line| line.contains("HWCOCKPIT_LANG")),
            "the usage names the variable"
        );
        // ADR-0286: the command line shows no notice and says where the
        // window's can be read.
        assert!(
            words
                .usage()
                .iter()
                .any(|line| line.contains("HardwareCockpit") && line.contains("Info")),
            "the usage does not say where the notice is to be read"
        );
    }
}
