// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The catalogue's cases beyond the tables of `words.rs`: what each
//! subject's sentences say, in German and in English. The kinds' order is
//! in `pages/sensors/list.rs`, the places of a finding in `issues.rs`, what
//! is a device's in `shared.rs`. At the end, the catalogue's sentences about
//! curves in °F.

use hwcockpit_config::Issue;
use serde_json::json;

use super::issues::{issue_line, issue_place, issue_said, not_json_said, technical_details};
use super::locale::Locale;
use super::shared::{self, Source};
use super::{Speech, Words};
use crate::devices::{KnownNames, Naming, class_of};

fn german() -> Speech {
    Speech::new(Locale::restore(Some("de"), None, "de-DE"))
}

fn english() -> Speech {
    Speech::new(Locale::restore(Some("en"), None, "de-DE"))
}

/// Codes as the catalogue's functions take them.
fn kept(codes: &[&str]) -> Vec<String> {
    codes.iter().map(|&code| code.to_owned()).collect()
}

/// Whether every one of `said` is a sentence of its own.
fn all_apart(said: &[String]) -> bool {
    let mut seen: Vec<&String> = said.iter().collect();
    seen.sort();
    seen.dedup();
    seen.len() == said.len()
}

/// The German that English does not write: an umlaut or ß, the German opening
/// quotation mark, or one of a few short German words standing on their own -
/// after the start, a space, a bracket or a dash, and before a space, a mark
/// or the end.
fn german_in(text: &str) -> bool {
    const WORDS: [&str; 28] = [
        "der", "die", "das", "und", "nicht", "ist", "eine", "einen", "wird", "oder", "werden",
        "sich", "auch", "noch", "wenn", "zum", "zur", "beim", "vom", "kein", "keine", "Der", "Die",
        "Das", "Eine", "Kein", "Keine", "Es",
    ];
    if text.contains(['ä', 'ö', 'ü', 'Ä', 'Ö', 'Ü', 'ß', '„']) {
        return true;
    }
    let before = |at: usize| {
        text.get(..at)
            .and_then(|head| head.chars().next_back())
            .is_none_or(|c| c.is_whitespace() || c == '(' || c == '–')
    };
    let after = |at: usize| {
        text.get(at..)
            .and_then(|tail| tail.chars().next())
            .is_none_or(|c| {
                c.is_whitespace() || matches!(c, ',' | '.' | ';' | ':' | ')' | '!' | '?' | '…')
            })
    };
    WORDS.iter().any(|word| {
        text.match_indices(word)
            .any(|(at, found)| before(at) && after(at + found.len()))
    })
}

/// The string literals of a Rust source, its comments left out, each with
/// whether it is the whole body of a function that returns a constant
/// (`-> &'static str { "…" }`) and whether it is a code a `match` compares
/// with rather than words it says (`"die" =>`).
fn literals(source: &str) -> Vec<(String, bool, bool)> {
    let chars: Vec<char> = source.chars().collect();
    let mut found: Vec<(String, bool, bool)> = Vec::new();
    let mut at = 0;
    let mut code = String::new();
    while at < chars.len() {
        let here = chars[at];
        let next = chars.get(at + 1).copied();
        let raw_hashes =
            if here == 'r' && !code.ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                let hashes = chars[at + 1..].iter().take_while(|c| **c == '#').count();
                (chars.get(at + 1 + hashes) == Some(&'"')).then_some(hashes)
            } else {
                None
            };
        if here == '/' && next == Some('/') {
            while at < chars.len() && chars[at] != '\n' {
                at += 1;
            }
        } else if here == '/' && next == Some('*') {
            while at + 1 < chars.len() && !(chars[at] == '*' && chars[at + 1] == '/') {
                at += 1;
            }
            at += 2;
        } else if let Some(hashes) = raw_hashes {
            at += 2 + hashes;
            let mut text = String::new();
            while at < chars.len() {
                if chars[at] == '"' && chars[at + 1..].iter().take(hashes).all(|c| *c == '#') {
                    at += 1 + hashes;
                    break;
                }
                text.push(chars[at]);
                at += 1;
            }
            let rest = chars.get(at..).unwrap_or_default();
            found.push((text, constant_body(&code, rest), pattern(rest)));
            code.push_str("\"\"");
        } else if here == '"' {
            at += 1;
            let mut text = String::new();
            while at < chars.len() && chars[at] != '"' {
                if chars[at] == '\\' {
                    match chars.get(at + 1) {
                        Some('\n') => {
                            at += 2;
                            while at < chars.len() && chars[at].is_whitespace() {
                                at += 1;
                            }
                            continue;
                        }
                        Some(escaped) => text.push(match escaped {
                            'n' => '\n',
                            other => *other,
                        }),
                        None => {}
                    }
                    at += 2;
                    continue;
                }
                text.push(chars[at]);
                at += 1;
            }
            at += 1;
            let rest = chars.get(at..).unwrap_or_default();
            found.push((text, constant_body(&code, rest), pattern(rest)));
            code.push_str("\"\"");
        } else if here == '\'' && next == Some('\\') {
            let end = chars[at + 2..]
                .iter()
                .position(|c| *c == '\'')
                .map_or(chars.len(), |close| at + 3 + close);
            at = end;
        } else if here == '\'' && chars.get(at + 2) == Some(&'\'') {
            at += 3;
        } else {
            code.push(here);
            at += 1;
        }
    }
    found
}

/// Whether a literal between the code before it and the source after it is
/// the whole body of a function that returns a constant.
fn constant_body(before: &str, after: &[char]) -> bool {
    let follows = after.iter().find(|c| !c.is_whitespace());
    before.trim_end().ends_with("-> &'static str {") && follows == Some(&'}')
}

/// Whether a literal followed by `after` is a pattern of a `match`.
fn pattern(after: &[char]) -> bool {
    let follows: String = after
        .iter()
        .skip_while(|c| c.is_whitespace())
        .take(2)
        .collect();
    follows == "=>" || follows.starts_with('|')
}

/// A catalogue's source, its tests left out.
fn catalogue_source(file: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("words")
        .join(file);
    let text = std::fs::read_to_string(path).expect("a catalogue");
    crate::sources::without_tests(&text)
}

/// The English catalogue's source, its tests left out.
fn english_source() -> String {
    catalogue_source("en.rs")
}

// ---------------------------------------------------------------------------
// An ASUS notebook's fans (ADR-0185)

/// "each state the service reports": "is said in a sentence of its own",
/// and "keeps a code this build does not know".
#[test]
fn the_notebook_fans_states_are_each_said_in_a_sentence_of_their_own() {
    let de = german();
    let said = [
        de.af_state("off", None, false),
        de.af_state("reading", None, false),
        de.af_state("stopped", Some("no_answer"), false),
        de.af_state("stopped", Some("failed"), false),
        de.af_state("no_interface", Some("no_class"), false),
        de.af_state("no_interface", Some("no_instance"), false),
        de.af_state("no_interface", Some("access_denied"), false),
        de.af_state("no_interface", Some("failed"), false),
        de.af_state("unlisted", None, false),
    ];
    assert!(all_apart(&said), "{said:#?}");
    assert!(de.af_state("off", None, false).starts_with("Aus – "));
    assert!(de.af_state("reading", None, false).starts_with("Ein – "));
    assert!(
        de.af_state("stopped", Some("no_answer"), false)
            .contains("nicht rechtzeitig geantwortet")
    );
    assert!(
        de.af_state("stopped", Some("failed"), false)
            .contains("abgelehnt")
    );
    assert!(
        de.af_state("no_interface", Some("access_denied"), false)
            .contains("verweigert")
    );
    assert!(de.af_state("unlisted", None, false).contains("nie"));
    assert_eq!(de.af_state("brand_new", None, false), "brand_new");
}

/// "the sensors, the names and the receipts": "names the source and the
/// device", "says once on the sensors page where reading is off", "says
/// what a change did, either way, and what an import kept".
#[test]
fn the_notebook_fans_source_device_note_and_receipts_are_said() {
    let de = german();
    assert_eq!(
        de.sensor_source("acpi/asus/fan/cpu"),
        "Firmware des Notebooks über Windows"
    );
    assert_eq!(class_of("acpi/asus", &*de), Some(de.notebook_firmware()));
    let named = Naming::new(None, KnownNames::default(), &*de).of("acpi/asus/fan/gpu");
    assert_eq!(named.prefix, "acpi/asus");
    assert_eq!(named.title, "Firmware des Notebooks");
    assert!(de.af_off_note().contains("ausgeschaltet"));
    assert!(de.af_off_note().contains("Einstellungen"));
    assert_eq!(
        de.af_changed(true),
        "Die Lüfter werden jetzt über die Firmware gelesen."
    );
    assert_eq!(
        de.af_changed(false),
        "HardwareCockpit fragt die Firmware nicht mehr nach den Lüftern."
    );
    assert!(
        de.imported_kept(&kept(&["general.asus_firmware_fans"]))
            .contains("das Lesen der Lüfter über die ASUS-Firmware")
    );
}

/// In English: each state, and the source, the fans and the receipts.
#[test]
fn the_notebook_fans_are_said_in_english() {
    let en = english();
    assert!(en.af_state("off", None, false).starts_with("Off – "));
    assert!(en.af_state("reading", None, false).starts_with("On – "));
    assert!(
        en.af_state("stopped", Some("failed"), false)
            .contains("refused")
    );
    assert!(
        en.af_state("stopped", Some("no_answer"), true)
            .ends_with("until the service restarts.")
    );
    assert!(
        en.af_state("no_interface", Some("no_class"), false)
            .contains("no interface")
    );
    assert!(en.af_state("unlisted", None, false).contains("never asks"));
    assert_eq!(
        en.sensor_source("acpi/asus/fan/cpu"),
        "The notebook’s firmware via Windows"
    );
    assert_eq!(en.notebook_firmware(), "Notebook firmware");
    assert_eq!(en.notebook_fan_name("gpu"), Some("Fan 2"));
    assert!(en.af_off_note().contains("switched off"));
    assert_eq!(
        en.af_changed(true),
        "The fans are now read through the firmware."
    );
    assert!(
        en.imported_kept(&kept(&["general.asus_firmware_fans"]))
            .contains("reading the fans through the ASUS firmware")
    );
}

// ---------------------------------------------------------------------------
// The board's embedded controller (ADR-0181)

/// "each state the service reports": "is said in a sentence of its own".
#[test]
fn the_embedded_controller_s_states_are_each_said_in_a_sentence_of_their_own() {
    let de = german();
    let said = [
        de.ec_state("off", None),
        de.ec_state("reading", None),
        de.ec_state("no_driver", None),
        de.ec_state("stopped", Some("no_answer")),
        de.ec_state("stopped", Some("bank_not_restored")),
        de.ec_state("unlisted", None),
    ];
    assert!(all_apart(&said), "{said:#?}");
    assert!(de.ec_state("off", None).starts_with("Aus – "));
    assert!(de.ec_state("reading", None).starts_with("Ein – "));
    assert!(
        de.ec_state("stopped", Some("no_answer"))
            .contains("mehrmals nicht geantwortet")
    );
    assert!(
        de.ec_state("stopped", Some("bank_not_restored"))
            .contains("Registerbank")
    );
    assert!(de.ec_state("unlisted", None).contains("nie an"));
}

/// "the sensors and the receipts": "names the source and the device",
/// "says once on the sensors page where reading is off", "says what a
/// change did, either way".
#[test]
fn the_embedded_controller_s_source_device_note_and_receipts_are_said() {
    let de = german();
    assert_eq!(
        de.sensor_source("ec/asus/temp/vrm"),
        "Embedded Controller der Platine über PawnIO"
    );
    assert_eq!(class_of("ec/asus", &*de), Some(de.embedded_controller()));
    let named = Naming::new(None, KnownNames::default(), &*de).of("ec/asus/temp/water-in");
    assert_eq!(named.prefix, "ec/asus");
    assert_eq!(named.title, "Embedded Controller");
    assert_eq!(named.detail.as_deref(), Some("ec/asus"));
    assert!(de.ec_off_note().contains("ausgeschaltet"));
    assert!(de.ec_off_note().contains("Einstellungen"));
    assert_eq!(
        de.ec_changed(true),
        "Der Embedded Controller wird jetzt gelesen."
    );
    assert_eq!(
        de.ec_changed(false),
        "HardwareCockpit spricht den Embedded Controller nicht mehr an."
    );
}

/// In English: each state, and the source, the device and the receipts.
#[test]
fn the_embedded_controller_is_said_in_english() {
    let en = english();
    assert!(en.ec_state("off", None).starts_with("Off – "));
    assert!(en.ec_state("reading", None).starts_with("On – "));
    assert!(
        en.ec_state("stopped", Some("bank_not_restored"))
            .contains("register bank")
    );
    assert!(en.ec_state("unlisted", None).contains("never addresses it"));
    assert_eq!(
        en.sensor_source("ec/asus/temp/vrm"),
        "The board’s embedded controller via PawnIO"
    );
    assert_eq!(en.embedded_controller(), "Embedded controller");
    assert!(en.ec_off_note().contains("switched off"));
    assert_eq!(en.ec_changed(true), "The embedded controller is now read.");
}

// ---------------------------------------------------------------------------
// The SMU table (ADR-0183)

/// The states of the SMU's table, each with what it says.
fn smu_states(words: &dyn Words) -> Vec<String> {
    vec![
        words.smu_state("off", None),
        words.smu_state("reading", None),
        words.smu_state("unknown_version", None),
        words.smu_state("implausible", Some("memory_clock")),
        words.smu_state("implausible", Some("memory_speed_unknown")),
        words.smu_state("no_driver", None),
        words.smu_state("stopped", Some("no_table")),
        words.smu_state("stopped", Some("code_name")),
        words.smu_state("stopped", Some("version_moved")),
        words.smu_state("unlisted", None),
    ]
}

/// "each state the service reports": "is said in a sentence of its own",
/// and "keeps a code this build does not know".
#[test]
fn the_smu_table_s_states_are_each_said_in_a_sentence_of_their_own() {
    let de = german();
    let said = smu_states(&*de);
    assert!(all_apart(&said), "{said:#?}");
    assert!(de.smu_state("off", None).starts_with("Aus – "));
    assert!(de.smu_state("reading", None).starts_with("Ein – "));
    assert!(
        de.smu_state("unknown_version", None)
            .contains("kennt HardwareCockpit nicht")
    );
    let clock = de.smu_state("implausible", Some("memory_clock"));
    assert!(clock.contains("Speichertakt"));
    assert!(clock.contains("angezeigt wird nichts"));
    assert!(
        de.smu_state("implausible", Some("memory_speed_unknown"))
            .contains("keine eindeutige Geschwindigkeit")
    );
    assert!(
        de.smu_state("stopped", Some("no_table"))
            .contains("mehrmals nicht lesen")
    );
    assert!(
        de.smu_state("stopped", Some("code_name"))
            .contains("für einen anderen")
    );
    assert!(
        de.smu_state("stopped", Some("version_moved"))
            .contains("Version gewechselt")
    );
    assert!(de.smu_state("unlisted", None).contains("fragt die SMU nie"));
    for stop in [
        de.smu_state("unknown_version", None),
        de.smu_state("stopped", Some("no_table")),
        de.smu_state("stopped", Some("code_name")),
    ] {
        assert!(
            stop.ends_with(
                "bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet."
            ),
            "{stop}"
        );
    }
    assert_eq!(de.smu_state("brand_new", None), "brand_new");
}

/// "says the table is the source of its six sensors and of no other", and
/// "says what a change did, either way, and what an import kept".
#[test]
fn the_smu_table_is_the_source_of_its_six_sensors_and_its_receipts_are_said() {
    let de = german();
    for id in [
        "cpu/0/current/tdc",
        "cpu/0/current/edc",
        "cpu/0/clock/fabric",
        "cpu/0/clock/uncore",
        "cpu/0/clock/memory",
        "cpu/0/temp/soc",
    ] {
        assert_eq!(shared::source_of(id), Source::Smu, "{id}");
        assert_eq!(
            de.sensor_source(id),
            "SMU-Tabelle des Prozessors über PawnIO"
        );
    }
    for id in [
        "cpu/0/temp/tctl",
        "cpu/0/clock/core-0",
        "cpu/0/power/package",
    ] {
        assert_ne!(shared::source_of(id), Source::Smu, "{id}");
        assert_eq!(de.sensor_source(id), "Prozessor über PawnIO");
    }
    assert_eq!(de.smu_changed(true), "Die SMU-Tabelle wird jetzt gelesen.");
    assert_eq!(
        de.smu_changed(false),
        "HardwareCockpit sendet der SMU nichts mehr."
    );
    assert!(
        de.imported_kept(&kept(&["general.smu_table"]))
            .contains("das Lesen der SMU-Tabelle")
    );
}

/// In English: each state, and the values, the source and the receipts.
#[test]
fn the_smu_table_is_said_in_english() {
    let en = english();
    let said = smu_states(&*en);
    assert!(all_apart(&said), "{said:#?}");
    assert!(en.smu_state("off", None).starts_with("Off – "));
    assert!(en.smu_state("reading", None).starts_with("On – "));
    assert!(
        en.smu_state("implausible", Some("memory_clock"))
            .contains("memory clock")
    );
    assert!(
        en.smu_state("unlisted", None)
            .contains("never asks the SMU")
    );
    assert_eq!(en.smu_state("brand_new", None), "brand_new");
    assert_eq!(en.smu_version(0x0038_0805), "Table version: 0x00380805");
    assert_eq!(
        en.smu_memory_clock_check("1,200 MHz", "1,600 MHz"),
        "Memory clock in the table: 1,200 MHz, expected: 1,600 MHz"
    );
    assert_eq!(
        en.sensor_source("cpu/0/clock/fabric"),
        "Processor’s SMU table via PawnIO"
    );
    assert_eq!(en.sensor_source("cpu/0/temp/tctl"), "Processor via PawnIO");
    assert_eq!(en.smu_changed(true), "The SMU table is now read.");
    assert_eq!(
        en.smu_changed(false),
        "HardwareCockpit no longer sends the SMU anything."
    );
    assert!(
        en.imported_kept(&kept(&["general.smu_table"]))
            .contains("reading the SMU table")
    );
}

// ---------------------------------------------------------------------------
// The processor's telemetry (ADR-0184)

/// Every sensor the service offers from the telemetry (`SENSORS`).
const TELEMETRY: [&str; 19] = [
    "cpu/0/temp/pch",
    "cpu/0/temp/system-agent",
    "cpu/0/temp/ipu",
    "cpu/0/temp/display",
    "cpu/0/temp/vpu",
    "cpu/0/temp/media",
    "cpu/0/power/package-telemetry",
    "cpu/0/power/vr-ia",
    "cpu/0/temp/graphics-min",
    "cpu/0/temp/graphics-max",
    "cpu/0/power/vr-gt",
    "memory/0/temp/dram",
    "memory/0/throughput/read",
    "memory/0/throughput/write",
    "memory/0/throughput/io-read",
    "memory/0/throughput/io-write",
    "gpu/intel/0/temp/die-min",
    "gpu/intel/0/temp/die-max",
    "gpu/intel/0/power/vr-gt",
];

/// "is the source of its sensors and of no other".
#[test]
fn the_telemetry_is_the_source_of_its_sensors_and_of_no_other() {
    let de = german();
    for id in TELEMETRY {
        assert_eq!(shared::source_of(id), Source::Telemetry, "{id}");
        assert_eq!(
            de.sensor_source(id),
            "Telemetrie des Prozessors über PawnIO",
            "{id}"
        );
    }
    for (id, source) in [
        ("cpu/0/temp/package", "Prozessor über PawnIO"),
        ("cpu/0/power/package", "Prozessor über PawnIO"),
        ("memory/0/data/used", "Windows"),
        ("gpu/intel/0/power/gt", "Grafiktreiber"),
        ("gpu/intel/0/temp/core", "Grafiktreiber"),
        ("cpu/0/temp/soc", "SMU-Tabelle des Prozessors über PawnIO"),
    ] {
        assert_ne!(shared::source_of(id), Source::Telemetry, "{id}");
        assert_eq!(de.sensor_source(id), source, "{id}");
    }
}

/// In English: the quantities and their source.
#[test]
fn the_telemetry_s_quantities_and_source_are_named_in_english() {
    let en = english();
    assert_eq!(en.telemetry_label("dram"), "Memory (DRAM)");
    assert_eq!(
        en.telemetry_label("graphics_max"),
        "Graphics silicon, hottest point"
    );
    assert_eq!(
        en.sensor_source("memory/0/temp/dram"),
        "Processor telemetry via PawnIO"
    );
    assert_eq!(en.sensor_source("memory/0/data/used"), "Windows");
}

// ---------------------------------------------------------------------------
// USB devices (ADR-0182)

/// "a current": "is read to the milliampere, in A"; "a flow": "is read to
/// the tenth, in litres an hour".
#[test]
fn a_current_and_a_flow_are_read_and_named() {
    let de = german();
    assert_eq!(de.reading(Some(0.15), "current"), "0,150");
    assert_eq!(de.unit("current", None), "A");
    assert_eq!(de.kind_label("current"), "Strom");
    assert!(de.kind_words("current").contains(&"Stromstärke"));
    assert_eq!(de.reading(Some(123.44), "flow"), "123,4");
    assert_eq!(de.unit("flow", None), "l/h");
    assert_eq!(de.kind_label("flow"), "Durchfluss");
}

/// "a USB device": "is a word of its own where nothing names it, and its
/// readings' source".
#[test]
fn a_usb_device_is_a_word_of_its_own_and_its_readings_source() {
    let de = german();
    assert_eq!(de.usb_device(), "USB-Gerät");
    assert_eq!(de.sensor_source("hid/kraken-x/0/temp/liquid"), "USB-Gerät");
}

/// In English: a current and a flow, named and read; the device a word of
/// its own and its readings' source; known and not read, or held, a line.
#[test]
fn a_usb_device_s_kinds_word_and_lines_are_english() {
    let en = english();
    assert_eq!(en.kind_label("current"), "Current");
    assert_eq!(en.kind_label("flow"), "Flow");
    assert_eq!(en.reading(Some(0.15), "current"), "0.150");
    assert_eq!(en.unit("flow", None), "l/h");
    assert_eq!(en.usb_device(), "USB device");
    assert_eq!(en.sensor_source("hid/octo/0/fan/0"), "USB device");
    assert_eq!(
        en.usb_unread("NZXT GRID+ V3", "not_read"),
        "NZXT GRID+ V3 – not read by HardwareCockpit"
    );
    assert_eq!(
        en.usb_unread("Arctic Fan Controller", "held"),
        "Arctic Fan Controller – held by another program, not read by HardwareCockpit"
    );
    assert_eq!(
        en.usb_unread_why("not_read"),
        "HardwareCockpit recognises the device by its identifier but reads no values from it."
    );
    assert!(en.usb_unread_why("held").contains("leaves it alone"));
}

// ---------------------------------------------------------------------------
// A radio signal (ADR-0157)

/// "the kind of a signal": "has a name, and words it is found by"; and the
/// seven standards of "names the standard %s as %s".
#[test]
fn a_signal_has_a_name_words_and_its_standards() {
    let de = german();
    assert_eq!(de.kind_label("signal"), "Signal");
    assert!(de.kind_words("signal").contains(&"Signalstärke"));
    for (code, said) in [
        ("wifi7", "Wi-Fi 7"),
        ("wifi6", "Wi-Fi 6 oder 6E"),
        ("wifi5", "Wi-Fi 5"),
        ("wifi4", "Wi-Fi 4"),
        ("older", "älter als Wi-Fi 4"),
        ("other", "unbekannt"),
        ("wifi8", "unbekannt"),
    ] {
        assert_eq!(de.wifi_standard(code), said, "{code}");
    }
}

/// In English: whole decibels with the minus sign, in dBm, and each
/// standard by its name.
#[test]
fn a_signal_and_its_standards_are_said_in_english() {
    let en = english();
    assert_eq!(en.reading(Some(-53.0), "signal"), "−53");
    assert_eq!(en.unit("signal", None), "dBm");
    assert_eq!(en.kind_label("signal"), "Signal");
    for (code, said) in [
        ("wifi7", "Wi-Fi 7"),
        ("wifi6", "Wi-Fi 6 or 6E"),
        ("wifi5", "Wi-Fi 5"),
        ("wifi4", "Wi-Fi 4"),
        ("older", "older than Wi-Fi 4"),
        ("other", "unknown"),
    ] {
        assert_eq!(en.wifi_standard(code), said, "{code}");
    }
}

// ---------------------------------------------------------------------------
// The power plan in English (ADR-0210)

/// "names the modes as Windows does".
#[test]
fn the_power_modes_are_named_in_english_as_windows_names_them() {
    let en = english();
    assert_eq!(en.power_mode("balanced"), "Balanced");
    assert_eq!(en.power_mode("max_performance"), "Best performance");
    assert_eq!(en.power_mode("later"), "another mode");
    assert_eq!(
        en.power_plan_said(Some("Balanced"), Some("game_mode")),
        "Plan: Balanced · Mode: Game mode"
    );
}

// ---------------------------------------------------------------------------
// The remedies

/// Who holds "Bedienen" (`OPERATE_HOW`), how the service is started again
/// (`START_SERVICE_HOW`) and what to do when the two halves do not fit
/// (`NOT_UNDERSTOOD`), in German.
const OPERATE_HOW: &str = "Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an.";
const START_SERVICE_HOW: &str = "Starte den Dienst unter Windows-Dienste › HardwareCockpit; danach verbindet sich das Fenster von selbst wieder.";
const NOT_UNDERSTOOD: &str = "Dienst und Oberfläche verstehen einander nicht – vermutlich stammen sie aus verschiedenen Versionen; welche, steht unter Info › Komponenten. Installiere HardwareCockpit neu – der Installer bringt Dienst und Oberfläche immer in derselben Version mit.";

/// "a missing right says how to get it": "names the account for Bedienen".
#[test]
fn a_missing_right_to_operate_names_the_account_that_has_it() {
    let de = german();
    for said in [
        de.needs_operate().to_owned(),
        de.needs_operate_identify().to_owned(),
        de.needs_operate_identity().to_owned(),
        de.needs_operate_profile().to_owned(),
        de.needs_operate_reclaim().to_owned(),
        de.needs_operate_release().to_owned(),
        de.needs_operate_resume().to_owned(),
        de.report_needs_operate().to_owned(),
        de.import_needs_operate().to_owned(),
        de.setup_needs_operate().to_owned(),
        de.save_problem("unauthorized"),
    ] {
        assert!(said.contains(OPERATE_HOW), "{said}");
    }
}

/// "two halves that do not fit say to install again": "wherever the
/// service answered something this window does not read". The load's
/// reason stands after its lead in one sentence here (`config_load_failed`,
/// `CONFIG_LOAD_FAILED`).
#[test]
fn an_answer_this_window_does_not_read_says_to_install_again() {
    let de = german();
    for said in [
        de.restore_problem("invalid_params", None),
        de.restore_problem("protocol_error", None),
        de.save_problem("protocol_error"),
        de.import_refusal("protocol_error", None),
    ] {
        assert_eq!(said, NOT_UNDERSTOOD);
    }
    assert_eq!(
        de.config_load_failed("protocol_error"),
        format!("Die Konfiguration ließ sich nicht laden. {NOT_UNDERSTOOD}")
    );
    assert!(NOT_UNDERSTOOD.contains("Installiere HardwareCockpit neu"));
}

/// "a service that cannot be reached says how to start it": "wherever a
/// refusal says so", "by the services console and the name the service is
/// registered under", "except at the head of the connection panel".
#[test]
fn a_service_out_of_reach_says_how_to_start_it_except_at_the_panel_s_head() {
    let de = german();
    for said in [
        de.restore_problem("unreachable", None),
        de.backup_revert_problem("unreachable", None),
        de.backup_revert_problem("unreachable", Some("config.2026-10-09.json")),
        de.save_problem("unreachable"),
        de.config_load_failed("unreachable"),
        de.calibration_refusal("unreachable", None),
        de.profile_refusal("unreachable"),
        de.log_level_refusal("unreachable"),
        de.event_log_refusal("unreachable"),
        de.report_problem("unreachable"),
        de.export_problem("unreachable"),
        de.import_refusal("unreachable", None),
        de.import_revert_problem("unreachable"),
    ] {
        assert!(said.contains(START_SERVICE_HOW), "{said}");
    }
    assert!(START_SERVICE_HOW.contains("Windows-Dienste › HardwareCockpit"));
    assert!(!de.problem(Some("unreachable")).contains(START_SERVICE_HOW));
}

/// A job ended for the emergency rule's lost source has words of its
/// own in both languages, and is not said as a code this build does not
/// know.
#[test]
fn a_job_ended_for_a_lost_source_says_so_in_both_languages() {
    let de = german().calibration_problem(Some("source_lost"));
    let en = english().calibration_problem(Some("source_lost"));
    assert_eq!(
        de,
        "Die Notfallregel hat seit 30 Sekunden keinen Messwert – ohne sie als Schutz wird nicht gemessen."
    );
    assert_eq!(
        en,
        "The emergency rule has had no reading for 30 seconds – without it as a safeguard nothing is measured."
    );
    assert!(!de.contains("source_lost") && !en.contains("source_lost"));
}

/// Decided on 2026-11-20: a calibration and an identification refused for
/// an output that waits for a consent of its own (ADR-0252) say why and the
/// way out, in both languages - not the fallback for a reason this build
/// does not know.
#[test]
fn a_refusal_for_an_output_waiting_for_its_consent_says_why_in_both_languages() {
    let data = json!({ "control": "lpc/it8688e/control/2", "reason": "uncheckable" });
    let de = german();
    let en = english();
    let german_said = "Dieser Chip ist auf keinem Gerät geprüft, und dieser Ausgang lässt sich vorher nicht prüfen (Pumpe oder kein Drehzahlsignal) – bevor jemand seiner Übernahme zustimmt, wird er weder kalibriert noch erkannt. „Schreiben nachweisen“ an einem Lüfterausgang des Chips hebt das ebenfalls auf.";
    let english_said = "This chip has not been checked on any device, and this output cannot be checked beforehand (pump or no speed signal) – until somebody agrees to its takeover, it is neither calibrated nor identified. “Prove writing” on a fan output of the chip lifts that as well.";
    assert_eq!(
        de.calibration_refusal("unsupported", Some(&data)),
        german_said
    );
    assert_eq!(de.identify_refusal("unsupported", Some(&data)), german_said);
    assert_eq!(
        en.calibration_refusal("unsupported", Some(&data)),
        english_said
    );
    assert_eq!(
        en.identify_refusal("unsupported", Some(&data)),
        english_said
    );
}

/// Found on 2026-11-20: an output given up on that nothing reached is said
/// apart from one its firmware has, in both languages - short in the row, at
/// length on the control page, and never as a hand-back to its device that
/// did not happen.
#[test]
fn an_output_given_up_on_that_nothing_reached_is_said_apart_in_both_languages() {
    let cooler = "gpu/nvidia/0/cooler/0";
    let de = german();
    let en = english();
    assert_eq!(
        de.reason("undriveable_unreached", None, cooler),
        "nicht steuerbar – nicht erreicht"
    );
    assert_eq!(
        en.reason("undriveable_unreached", None, cooler),
        "not controllable – not reached"
    );
    let german_why = de
        .reason_why("undriveable_unreached", None, cooler)
        .expect("German");
    let english_why = en
        .reason_why("undriveable_unreached", None, cooler)
        .expect("English");
    assert!(german_why.starts_with(
        "HardwareCockpit hat diesen Ausgang aufgegeben, und weder ist seine Rückgabe ans Gerät bestätigt, noch läuft er mit voller Drehzahl"
    ), "{german_why}");
    assert!(english_why.starts_with(
        "HardwareCockpit has given this output up, and neither is its hand-back to the device confirmed nor does it run at full speed"
    ), "{english_why}");
    assert!(!german_why.contains("zurückgegeben"), "{german_why}");
    assert!(!english_why.contains("has handed it back"), "{english_why}");
    assert_ne!(
        de.reason_why("undriveable", None, cooler),
        Some(german_why),
        "apart from a hand-back that went through"
    );
    assert_eq!(de.trouble_unreached(), "nicht erreicht");
    assert_eq!(en.trouble_unreached(), "not reached");
}

/// Decided on 2026-11-20: the texts that say a device gets back what it
/// held before add that an Arctic channel found below half comes back at
/// half (ADR-0254) - the proof run's hand-back and its `not_as_found`, and
/// the failure behaviour of an output without an automatic of its own -, in
/// both languages; a chip's texts are as they were.
#[test]
fn a_hand_back_to_a_device_says_that_an_arctic_channel_found_below_half_comes_back_at_half() {
    let device = Some("hid/arctic-fan-controller/0/control/3");
    for (speech, half) in [
        (german(), "ein Kanal des Arctic-Lüftercontrollers"),
        (english(), "a channel of the Arctic fan controller"),
    ] {
        for said in [
            speech.proof_part("handing_back", device),
            speech.proof_problem(Some("not_as_found"), device),
            speech.fallback_unregulated().to_owned(),
        ] {
            assert!(said.contains(half) && said.contains("50 %"), "{said}");
        }
        for said in [
            speech.proof_part("handing_back", Some("lpc/it8688e/control/1")),
            speech.proof_problem(Some("not_as_found"), Some("lpc/it8688e/control/1")),
        ] {
            assert!(!said.contains("Arctic"), "{said}");
        }
    }
}

/// Decided on 2026-11-20: a job ended while every output runs at full for a
/// standing pump or processor fan (ADR-0255) has words of its own in both
/// languages - for a calibration and an identification alike -, and is not
/// said as a code this build does not know.
#[test]
fn a_job_ended_for_a_standing_pump_says_so_in_both_languages() {
    let de = german().calibration_problem(Some("stall_full"));
    let en = english().calibration_problem(Some("stall_full"));
    assert_eq!(
        de,
        "Ein Ausgang mit der Rolle Pumpe oder CPU steht still, obwohl er angesteuert wird – solange alle Lüfter dafür mit voller Drehzahl laufen, wird nicht gemessen."
    );
    assert_eq!(
        en,
        "An output with the role pump or CPU stands still although it is being driven – while every fan runs at full speed for it, nothing is measured."
    );
    assert_eq!(german().identify_problem(Some("stall_full")), de);
    assert_eq!(english().identify_problem(Some("stall_full")), en);
    assert_eq!(german().proof_problem(Some("stall_full"), None), de);
    assert_eq!(english().proof_problem(Some("stall_full"), None), en);
    assert!(!de.contains("stall_full") && !en.contains("stall_full"));
}

/// "an unknown code is said in words, with the code kept": "for a reason,
/// with where to compare the versions".
#[test]
fn an_unknown_code_is_a_reason_with_where_to_compare_the_versions() {
    const CODE: &str = "brand_new";
    let de = german();
    for said in [
        de.restore_problem(CODE, None),
        de.problem(Some(CODE)),
        de.save_problem(CODE),
        de.calibration_problem(Some(CODE)),
        de.calibration_refusal(CODE, None),
        de.profile_refusal(CODE),
        de.log_level_refusal(CODE),
        de.event_log_refusal(CODE),
        de.report_problem(CODE),
        de.export_problem(CODE),
        de.unreadable_why(CODE, None),
        de.import_refusal(CODE, None),
        de.drive_verdict_why(CODE),
        de.drive_disk_verdict_why(CODE, Some(("pending-sectors", 197))),
    ] {
        assert_ne!(said, CODE);
        assert!(said.contains("„brand_new“"), "{said}");
        assert!(said.contains("Info › Komponenten"), "{said}");
    }
}

/// "for a notice and an alarm, as a sentence or a title", and "for a word
/// in a line, a badge or a list". A right this build does not know keeps
/// no code here: the protocol reads it as `Right::Unknown`
/// (`hwcockpit-ipc`, `#[serde(other)]`), said "unbekannt".
#[test]
fn an_unknown_code_is_a_sentence_a_title_or_a_word_with_the_code_kept() {
    const CODE: &str = "brand_new";
    let de = german();
    assert_eq!(
        de.warning(CODE),
        "Der Dienst meldet etwas, das diese Version der Oberfläche nicht kennt: „brand_new“."
    );
    assert_eq!(
        de.alarm_title(CODE, Some("Fan 1")),
        "Alarm „Fan 1“: unbekannt („brand_new“)"
    );
    assert_eq!(de.alarm_title(CODE, None), "Alarm: unbekannt („brand_new“)");
    for said in [
        de.reason(CODE, None, "lpc/nct6798d/control/0"),
        de.holding(Some(CODE)),
        de.drive_verdict(CODE),
    ] {
        assert_eq!(said, "unbekannt („brand_new“)");
    }
    assert_eq!(de.right(hwcockpit_ipc::Right::Unknown), de.not_known());
}

// ---------------------------------------------------------------------------
// Sentences of the German catalogue

/// "name the rule's thresholds among what an import keeps without the
/// right".
#[test]
fn the_rule_s_thresholds_are_named_among_what_an_import_keeps() {
    assert_eq!(
        german().imported_kept(&kept(&["safety"])),
        "Bis auf die Schwellen der Notfallregel: geblieben, wie es war – das zu ändern braucht das Recht „Verwalten“."
    );
}

/// "calls what the rule puts to 100 % fans, wherever it says so", in German
/// and in English.
#[test]
fn what_the_rule_puts_to_100_is_called_fans_wherever_it_is_said() {
    let de = german();
    assert_eq!(
        de.emergency_why(),
        "Eine Temperaturgrenze ist überschritten – alle geregelten Lüfter laufen auf 100 % oder sind zurück bei ihrem Gerät."
    );
    let en = english();
    assert_eq!(
        en.emergency_why(),
        "A temperature limit has been exceeded – all controlled fans run at 100 % or are back with their device."
    );
    for (words, fans, outputs) in [
        (&de, "alle geregelten Lüfter", "Ausgänge"),
        (&en, "all controlled fans", "outputs"),
    ] {
        for said in [
            words.emergency_why().to_owned(),
            words.alarm_title("emergency", None),
            words.service_rule("active", None, true),
            words.rule_active_why().to_owned(),
            words.curve_warning_body().to_owned(),
        ] {
            assert!(said.contains(fans), "{said}");
            assert!(!said.contains(outputs), "{said}");
        }
    }
}

/// "says of an emergency that a card's cooler may be back with its device",
/// in German and in English.
#[test]
fn an_emergency_says_that_a_card_s_cooler_may_be_back_with_its_device() {
    let de = german();
    let en = english();
    for (words, device) in [(&de, "Gerät"), (&en, "device")] {
        for said in [
            words.emergency_why().to_owned(),
            words.alarm_title("emergency", None),
            words.service_rule("active", None, true),
            words.rule_active_why().to_owned(),
            words.event_code("emergency_on", Some("controls=1")),
        ] {
            assert!(said.contains(device), "{said}");
        }
    }
    let card = "gpu/nvidia/0/cooler/0";
    assert_eq!(
        de.reason_why("emergency", None, card).as_deref(),
        Some(
            "Eine Temperaturgrenze ist überschritten – die Notfallregel gibt diesen Ausgang ans Gerät zurück; das Gerät regelt ihn selbst, bis der Notfall vorbei ist."
        )
    );
    assert_eq!(
        de.reason_why("emergency", Some(100.0), "lpc/nct6798d/pwm/0")
            .as_deref(),
        Some(
            "Eine Temperaturgrenze ist überschritten – nicht die Kurve bestimmt diesen Wert, sondern der Notfall."
        )
    );
    assert_eq!(
        en.reason_why("emergency", None, card).as_deref(),
        Some(
            "A temperature limit has been exceeded – the emergency rule hands this output back to the device; the device controls it itself until the emergency is over."
        )
    );
    assert_eq!(
        en.reason_why("emergency", Some(100.0), "lpc/nct6798d/pwm/0")
            .as_deref(),
        Some(
            "A temperature limit has been exceeded – this value is set by the emergency, not by the curve."
        )
    );
}

/// ADR-0253: what the overview's tag "Notfall" says behind its mark while
/// devices' own rules alone hold the emergency, in the pattern of
/// `rule_active_why` - the device in the processor's place, with its exit
/// where one holds and its rule is described; several until each is under
/// its own; and the processor's sentence where no device is named.
#[test]
fn a_device_s_emergency_is_explained_by_the_device_and_its_exit() {
    let (de, en) = (german(), english());
    let card = ["NVIDIA GeForce GTX 1650"];
    let both = ["NVIDIA GeForce GTX 1650", "Samsung SSD 970 EVO"];
    assert_eq!(
        de.rule_active_devices_why(&card, Some("73 °C")),
        "Die Notfallregel hält gerade alle geregelten Lüfter auf 100 % oder gibt sie ihrem Gerät zurück, bis „NVIDIA GeForce GTX 1650“ unter die Austrittsschwelle von 73 °C fällt. Lüfter ohne Profil regelt weiter das BIOS."
    );
    assert_eq!(
        de.rule_active_devices_why(&card, None),
        "Die Notfallregel hält gerade alle geregelten Lüfter auf 100 % oder gibt sie ihrem Gerät zurück, bis „NVIDIA GeForce GTX 1650“ unter die Austrittsschwelle fällt. Lüfter ohne Profil regelt weiter das BIOS."
    );
    assert_eq!(
        de.rule_active_devices_why(&both, None),
        "Die Notfallregeln halten gerade alle geregelten Lüfter auf 100 % oder geben sie ihrem Gerät zurück, bis „NVIDIA GeForce GTX 1650“ und „Samsung SSD 970 EVO“ unter ihre Austrittsschwellen fallen. Lüfter ohne Profil regelt weiter das BIOS."
    );
    assert_eq!(
        en.rule_active_devices_why(&card, Some("163 °F")),
        "The emergency rule is holding all controlled fans at 100 % or handing them back to their device until “NVIDIA GeForce GTX 1650” falls below the exit threshold of 163 °F. Fans without a profile stay controlled by the BIOS."
    );
    assert_eq!(
        en.rule_active_devices_why(&card, None),
        "The emergency rule is holding all controlled fans at 100 % or handing them back to their device until “NVIDIA GeForce GTX 1650” falls below the exit threshold. Fans without a profile stay controlled by the BIOS."
    );
    assert_eq!(
        en.rule_active_devices_why(&both, Some("73 °C")),
        "The emergency rules are holding all controlled fans at 100 % or handing them back to their device until “NVIDIA GeForce GTX 1650” and “Samsung SSD 970 EVO” fall below their exit thresholds. Fans without a profile stay controlled by the BIOS."
    );
    for words in [&de, &en] {
        assert_eq!(
            words.rule_active_devices_why(&[], Some("73 °C")),
            words.rule_active_why()
        );
    }
}

/// The codes of an alarm, for its titles.
const ALARMS: [&str; 8] = [
    "emergency",
    "pump_stopped",
    "fan_stopped",
    "emergency_source_lost",
    "sensor_failed",
    "foreign_writer",
    "bus_held",
    "brand_new",
];

/// "titles an alarm in a whole sentence, with a name and without one".
#[test]
fn an_alarm_is_titled_in_a_whole_sentence_with_a_name_and_without_one() {
    let de = german();
    let unnamed = |code: &str| de.alarm_title(code, None);
    let named = |code: &str| de.alarm_title(code, Some("CPU"));
    assert_eq!(
        unnamed("emergency"),
        "Notfall – alle geregelten Lüfter auf 100 % oder zurück bei ihrem Gerät"
    );
    assert_eq!(
        de.alarm_consequence("emergency", "high", None, None),
        "Alle geregelten Lüfter laufen auf 100 % oder sind zurück bei ihrem Gerät. Prüfe, warum der Prozessor so heiß wird."
    );
    assert_eq!(unnamed("pump_stopped"), "Pumpe steht still");
    assert_eq!(unnamed("fan_stopped"), "Lüfter steht still");
    assert_eq!(
        unnamed("emergency_source_lost"),
        "Notfallregel ohne Messwert"
    );
    assert_eq!(unnamed("sensor_failed"), "Kurve ohne Messwert");
    assert_eq!(
        unnamed("foreign_writer"),
        "Ein anderes Programm steuert einen Ausgang"
    );
    assert_eq!(unnamed("brand_new"), "Alarm: unbekannt („brand_new“)");
    assert_eq!(named("pump_stopped"), "Pumpe „CPU“ steht still");
    assert_eq!(named("fan_stopped"), "Lüfter „CPU“ steht still");
    assert_eq!(named("sensor_failed"), "Kurve von „CPU“ ohne Messwert");
    assert_eq!(
        named("foreign_writer"),
        "Ein anderes Programm steuert „CPU“"
    );
    // A backend's prefix, which no layout names (ADR-0220).
    assert_eq!(unnamed("bus_held"), "Hardwarezugang blockiert");
    assert_eq!(
        de.alarm_title("bus_held", Some("lpc/nct6798d")),
        "Zugang zu „lpc/nct6798d“ blockiert"
    );
    assert_eq!(named("brand_new"), "Alarm „CPU“: unbekannt („brand_new“)");
    // A graphics card's or a drive's own rule names its device (ADR-0253).
    assert_eq!(
        named("emergency"),
        "Notfall durch „CPU“ – alle geregelten Lüfter auf 100 % oder zurück bei ihrem Gerät"
    );
    assert_eq!(
        named("emergency_source_lost"),
        unnamed("emergency_source_lost")
    );
    for code in ALARMS {
        let said = unnamed(code);
        assert!(
            !said.contains("  ") && !said.contains(" von ohne ") && !said.ends_with("steuert"),
            "{code}: {said}"
        );
    }
}

/// In English: an alarm is titled in a whole sentence, with a name and
/// without one.
#[test]
fn an_alarm_is_titled_in_a_whole_english_sentence_with_a_name_and_without_one() {
    let en = english();
    let unnamed = |code: &str| en.alarm_title(code, None);
    let named = |code: &str| en.alarm_title(code, Some("CPU"));
    assert_eq!(
        unnamed("emergency"),
        "Emergency – all controlled fans at 100 % or back with their device"
    );
    assert_eq!(
        en.alarm_consequence("emergency", "high", None, None),
        "All controlled fans run at 100 % or are back with their device. Check why the processor is getting so hot."
    );
    assert_eq!(unnamed("pump_stopped"), "Pump at a standstill");
    assert_eq!(unnamed("fan_stopped"), "Fan at a standstill");
    assert_eq!(
        unnamed("emergency_source_lost"),
        "Emergency rule without a reading"
    );
    assert_eq!(unnamed("sensor_failed"), "Curve without a reading");
    assert_eq!(
        unnamed("foreign_writer"),
        "Another program is controlling an output"
    );
    assert_eq!(unnamed("brand_new"), "Alarm: unknown (“brand_new”)");
    assert_eq!(named("pump_stopped"), "Pump “CPU” at a standstill");
    assert_eq!(named("fan_stopped"), "Fan “CPU” at a standstill");
    assert_eq!(named("sensor_failed"), "Curve of “CPU” without a reading");
    assert_eq!(
        named("foreign_writer"),
        "Another program is controlling “CPU”"
    );
    assert_eq!(unnamed("bus_held"), "Hardware access blocked");
    assert_eq!(
        en.alarm_title("bus_held", Some("lpc/nct6798d")),
        "Access to “lpc/nct6798d” blocked"
    );
    assert_eq!(named("brand_new"), "Alarm “CPU”: unknown (“brand_new”)");
    assert_eq!(
        named("emergency"),
        "Emergency from “CPU” – all controlled fans at 100 % or back with their device"
    );
    assert_eq!(
        named("emergency_source_lost"),
        unnamed("emergency_source_lost")
    );
    for code in ALARMS {
        let said = unnamed(code);
        assert!(
            !said.contains("  ")
                && !said.contains(" of without ")
                && !said.ends_with("controlling"),
            "{code}: {said}"
        );
    }
}

/// "says of the emergency in the alarm list what its band says", in both
/// languages: the regulated fans at 100 % or back with their device, the
/// band's words after its dash and the list's first sentence one and the
/// same, but for the capital they begin with.
#[test]
fn the_alarm_list_says_of_the_emergency_what_its_band_says() {
    for speech in [german(), english()] {
        let band = speech.emergency_why();
        let (_, fans) = band
            .split_once(" – ")
            .unwrap_or_else(|| panic!("the band's sentence has its dash: {band}"));
        let listed = speech.alarm_consequence("emergency", "high", None, None);
        let mut letters = fans.chars();
        let capital: String = letters
            .next()
            .map(|first| first.to_uppercase().chain(letters).collect())
            .unwrap_or_default();
        assert!(
            listed.starts_with(&capital),
            "the list: {listed}\nthe band: {band}"
        );
        assert!(listed.ends_with(speech.emergency_action()), "{listed}");
    }
}

/// A finding about a curve, as the service sends one.
fn finding(code: Option<&str>, message: &str, path: &str, params: &serde_json::Value) -> Issue {
    serde_json::from_value(json!({
        "path": path, "message": message, "level": "warn", "code": code, "params": params,
    }))
    .expect("an issue")
}

/// The curve that falls, and one this build has no words for.
fn falls_and_odd() -> [Issue; 2] {
    [
        finding(
            Some("curve_falls"),
            "the curve falls as it gets hotter",
            "curves[0].points",
            &json!({ "cooler": 60, "hotter": 30, "unit": "percent" }),
        ),
        finding(
            Some("curve_odd"),
            "the curve is odd",
            "curves[1].points",
            &json!({}),
        ),
    ]
}

/// "says the warning a refused change brings, and that it cannot be
/// confirmed here", "says it without the middle where no warning is named,
/// with no colon before nothing", "doubles no full stop and leaves no gap
/// in that sentence, with the findings' own words".
#[test]
fn a_refused_change_says_its_warnings_once_each_and_that_it_cannot_be_confirmed_here() {
    let de = german();
    let locale = *de.locale();
    let falls = "Die Kurve fällt, während es wärmer wird: 60 % im Kühleren, aber 30 % im Wärmeren.";
    assert_eq!(
        de.store_refusal("needs_confirmation", falls),
        format!(
            "Der Dienst warnt vor dieser Änderung: {falls} Hier lässt sie sich nicht bestätigen."
        )
    );
    let still = "Die Kurve hält den Lüfter ab 87 °C an – und darüber gibt es nichts mehr.";
    assert_eq!(
        de.store_refusal("needs_confirmation", &format!("{falls} {still}")),
        format!(
            "Der Dienst warnt vor dieser Änderung: {falls} {still} Hier lässt sie sich nicht bestätigen."
        )
    );
    let bare = de.store_refusal("needs_confirmation", "");
    assert_eq!(
        bare,
        "Der Dienst warnt vor dieser Änderung. Hier lässt sie sich nicht bestätigen."
    );
    assert!(!bare.contains(':'));
    let issues = falls_and_odd();
    for list in [&issues[..], &issues[..1], &issues[1..], &[]] {
        let said = de.store_refusal(
            "needs_confirmation",
            &super::issues::warnings_said(list, &locale),
        );
        for wrong in ["..", ": Hier", ":.", "  ", " ."] {
            assert!(!said.contains(wrong), "{said}");
        }
        assert!(
            said.starts_with("Der Dienst warnt vor dieser Änderung. ")
                || said.starts_with("Der Dienst warnt vor dieser Änderung: "),
            "{said}"
        );
        assert!(
            said.ends_with(". Hier lässt sie sich nicht bestätigen."),
            "{said}"
        );
    }
    assert_eq!(
        de.store_refusal(
            "needs_confirmation",
            &super::issues::warnings_said(&issues, &locale)
        ),
        "Der Dienst warnt vor dieser Änderung: Die Kurve fällt, während es wärmer wird: 60 % im Kühleren, aber 30 % im Wärmeren. the curve is odd. Hier lässt sie sich nicht bestätigen."
    );
}

/// In English: the warning a refused change brings, and that it cannot be
/// confirmed here.
#[test]
fn a_refused_change_says_its_warnings_in_english() {
    let en = english();
    let locale = *en.locale();
    let [falls, odd] = falls_and_odd();
    let said = |list: &[Issue]| {
        en.store_refusal(
            "needs_confirmation",
            &super::issues::warnings_said(list, &locale),
        )
    };
    assert_eq!(
        said(std::slice::from_ref(&falls)),
        "The service warns about this change: The curve falls as it gets warmer: 60 % where it is cooler, but 30 % where it is warmer. It cannot be confirmed here."
    );
    assert_eq!(
        said(&[falls.clone(), odd.clone()]),
        "The service warns about this change: The curve falls as it gets warmer: 60 % where it is cooler, but 30 % where it is warmer. the curve is odd. It cannot be confirmed here."
    );
    let mut unnamed = falls.clone();
    unnamed.code = None;
    assert_eq!(
        said(&[unnamed]),
        "The service warns about this change. It cannot be confirmed here."
    );
    for list in [
        vec![falls.clone()],
        vec![falls.clone(), odd.clone()],
        vec![odd],
        vec![],
    ] {
        let said = said(&list);
        for wrong in ["..", ": It cannot", ":.", "  ", " ."] {
            assert!(!said.contains(wrong), "{said}");
        }
    }
    assert_eq!(
        en.store_refusal("unreachable", ""),
        en.save_problem("unreachable")
    );
    assert_ne!(
        en.store_refusal("needs_confirmation", ""),
        en.save_problem("needs_confirmation")
    );
}

/// The keys of a maker's profile, with their numbers and German names.
const DRIVE_WORDS: [(&str, u32, &str); 20] = [
    ("reallocated-sectors", 5, "Neu zugewiesene Sektoren (5)"),
    (
        "unused-reserved-blocks",
        180,
        "Unbenutzte Reserveblöcke (180)",
    ),
    ("program-fails", 181, "Programmierfehler (181)"),
    ("erase-fails", 182, "Löschfehler (182)"),
    ("wear-leveling", 177, "Verschleißausgleich (177)"),
    (
        "unexpected-power-loss",
        174,
        "Unerwartete Stromausfälle (174)",
    ),
    ("used-reserved-blocks", 179, "Benutzte Reserveblöcke (179)"),
    (
        "runtime-bad-blocks",
        183,
        "Fehlerhafte Blöcke im Betrieb (183)",
    ),
    ("error-detection", 184, "Fehlererkennung (184)"),
    (
        "uncorrectable-errors",
        187,
        "Nicht korrigierbare Fehler (187)",
    ),
    ("airflow-temperature", 190, "Luftstromtemperatur (190)"),
    ("ecc-error-rate", 195, "ECC-Fehlerrate (195)"),
    (
        "offline-uncorrectable",
        198,
        "Offline nicht korrigierbar (198)",
    ),
    ("crc-errors", 199, "CRC-Fehler (199)"),
    ("supercap-status", 201, "Supercap-Zustand (201)"),
    ("ssd-mode-status", 202, "SSD-Modus (202)"),
    ("media-wearout", 233, "Medienverschleiß (233)"),
    (
        "por-recoveries",
        235,
        "Wiederherstellungen nach Stromausfall (235)",
    ),
    ("host-written", 241, "Geschriebene Daten (241)"),
    ("host-read", 242, "Gelesene Daten (242)"),
];

/// "name a profile's rows with their number beside them, and the standard
/// rows as before" (ADR-0162).
#[test]
fn a_profile_s_rows_carry_their_number_and_the_standard_rows_their_name() {
    let de = german();
    for (key, number, name) in DRIVE_WORDS {
        assert_eq!(de.drive_word(key, Some(number)), name, "{key}");
    }
    assert_eq!(de.drive_word("wear-leveling", None), "Verschleißausgleich");
    assert_eq!(de.drive_word("power-on-hours", Some(9)), "Betriebszeit");
    assert_eq!(de.drive_word("power-cycles", Some(12)), "Einschaltvorgänge");
    assert_eq!(de.drive_word("", Some(177)), "Attribut 177");
    assert_eq!(de.drive_word("temperature", Some(190)), "Temperatur (190)");
    assert_eq!(de.drive_word("temperature", Some(194)), "Temperatur (194)");
    assert_eq!(de.drive_word("temperature", None), "Temperatur");
}

/// In English: a profile's rows with their number beside them, as in
/// German.
#[test]
fn a_profile_s_rows_carry_their_number_in_english() {
    let de = german();
    let en = english();
    for (key, ..) in DRIVE_WORDS {
        let said = en.drive_word(key, Some(177));
        assert!(said.ends_with(" (177)"), "{key}: {said}");
        assert!(!said.starts_with(char::is_whitespace), "{key}: {said}");
        assert_ne!(said, "Attribute 177", "{key}");
        assert_ne!(de.drive_word(key, Some(177)), "Attribut 177", "{key}");
        assert!(!german_in(&said), "{key}: {said}");
    }
    assert_eq!(
        en.drive_word("wear-leveling", Some(177)),
        "Wear levelling (177)"
    );
    assert_eq!(
        en.drive_word("host-written", Some(241)),
        "Host data written (241)"
    );
    assert_eq!(en.drive_word("power-on-hours", Some(9)), "Power-on time");
    assert_eq!(en.drive_word("", Some(177)), "Attribute 177");
    assert_eq!(en.drive_word("temperature", Some(190)), "Temperature (190)");
    assert_eq!(en.drive_word("temperature", Some(194)), "Temperature (194)");
}

// ---------------------------------------------------------------------------
// Sentences of the English catalogue

/// "says no constant in German": every constant of the English catalogue -
/// a function whose body is one literal - read off `en.rs`.
#[test]
fn the_english_catalogue_says_no_constant_in_german() {
    let found = literals(&english_source());
    let constants: Vec<&String> = found
        .iter()
        .filter(|(_, constant, _)| *constant)
        .map(|(text, ..)| text)
        .collect();
    assert!(
        constants.len() > 800,
        "the constants found: {}",
        constants.len()
    );
    let german: Vec<&&String> = constants.iter().filter(|text| german_in(text)).collect();
    assert_eq!(german, Vec::<&&String>::new());
}

/// "says nothing in German, called with sample arguments": what the English
/// catalogue's functions say is made of the literals they write and what
/// they are handed, so every literal of `en.rs` is read - each sentence a
/// function builds, each branch of its codes -, the codes a `match` compares
/// its arguments with left out.
#[test]
fn the_english_catalogue_s_functions_say_nothing_in_german() {
    let found = literals(&english_source());
    let built: Vec<&String> = found
        .iter()
        .filter(|(_, constant, pattern)| !*constant && !*pattern)
        .map(|(text, ..)| text)
        .collect();
    assert!(built.len() > 1500, "the literals found: {}", built.len());
    let german: Vec<&&String> = built.iter().filter(|text| german_in(text)).collect();
    assert_eq!(german, Vec::<&&String>::new());
}

/// "knows the heuristic finds German".
#[test]
fn the_heuristic_finds_german() {
    let counted = crate::contents::Counted {
        profiles: 2,
        curves: 3,
        custom: 1,
        configured: 4,
        active: Some("Quiet".to_owned()),
    };
    let de = german();
    assert!(german_in(&de.restore_problem("protocol_error", None)));
    assert!(german_in(&de.backup_kept_body(
        1_791_000_000_000,
        Some(&counted),
        &counted
    )));
    assert!(!german_in(
        &english().restore_problem("protocol_error", None)
    ));
    // And the parts of the pattern, one by one.
    assert!(german_in("der"));
    assert!(german_in("(die Kurve)"));
    assert!(german_in("– und."));
    assert!(!german_in("Dieser"));
    assert!(!german_in("Edie"));
}

/// "says the rule's card in English".
#[test]
fn the_rule_s_card_is_said_in_english() {
    let en = english();
    assert_eq!(
        en.rule_by_itself(105.0, 10.0, 95.0),
        "By itself the rule takes over on this computer at 105 °C after 10 s and lets go below 95 °C."
    );
    assert_eq!(
        en.rule_own_in_force(98.0, 20.0, 86.0),
        "At the moment own values apply instead: takes over at 98 °C after 20 s, hands back below 86 °C."
    );
    assert!(
        en.rule_enter_hint(60.0, 110.0)
            .contains("Allowed are 60 to 110 °C")
    );
    assert!(
        en.rule_exit_hint(5.0, 30.0)
            .contains("Allowed are 5 to 30 K")
    );
    assert!(en.rule_hold_hint(60.0).contains("Allowed are 0 to 60 s"));
    assert!(en.needs_manage_rule().contains("needs the right “Manage”"));
}

/// What the service sends with each code, for the check of every one in
/// English.
fn every_param() -> serde_json::Value {
    json!({
        "min": 1, "max": 2, "found": 3, "unit": "percent_per_second", "id": "cpu",
        "curve": "cpu", "control": "lpc/nct6798d/pwm/0", "character": "A", "slot": 1,
        "length": 64, "count": 2, "floor": 60, "minimum": 30, "cooler": 50, "hotter": 40,
        "celsius": 80, "limit": "device",
    })
}

/// "the findings in English": "say every code in English, never the
/// service's fallback".
#[test]
fn every_finding_is_said_in_english() {
    const WHATS: [&str; 21] = [
        "custom_sensors",
        "sensors",
        "names",
        "curves",
        "points",
        "controls",
        "profiles",
        "identifier",
        "name",
        "sensor",
        "control",
        "custom_sensor",
        "curve",
        "profile",
        "drive",
        "interface",
        "adapter",
        "card",
        "graphics",
        "board",
        "custom",
    ];
    let en = *english().locale();
    let mut german = Vec::new();
    for code in super::issues::SAID_CODES {
        for what in WHATS {
            let mut params = every_param();
            params["what"] = json!(what);
            let said = issue_said(
                &finding(Some(code), "the English sentence", "", &params),
                &en,
            );
            if german_in(&said) {
                german.push(format!("{code}/{what}: {said}"));
            }
        }
    }
    assert_eq!(german, Vec::<String>::new());
    assert_eq!(
        issue_said(
            &finding(
                Some("too_many"),
                "the English sentence",
                "",
                &json!({ "what": "curves", "max": 64, "found": 65 })
            ),
            &en
        ),
        "At most 64 curves are allowed; the file has 65."
    );
}

/// "the findings in English": "name the place in English".
#[test]
fn the_place_of_a_finding_is_named_in_english() {
    let en = *english().locale();
    let config = crate::contents::tests::a_config(json!({
        "profiles": [crate::contents::tests::a_profile("quiet", json!({}), "quiet")],
    }));
    assert_eq!(
        issue_place("curves[2].points[3][0]", None, &en).as_deref(),
        Some("Curve 3, Point 4, temperature")
    );
    assert_eq!(
        issue_place("controls[lpc/nct6798d/pwm/0]", None, &en).as_deref(),
        Some("Output lpc/nct6798d/pwm/0")
    );
    assert_eq!(
        issue_place("general.cycle_ms", None, &en).as_deref(),
        Some("Control cycle")
    );
    assert_eq!(
        issue_line(
            &finding(
                Some("trigger_gap"),
                "the English sentence",
                "curves[0]",
                &json!({})
            ),
            Some(&config),
            &en
        ),
        "Curve 1: The load temperature must be above the idle temperature."
    );
    assert_eq!(technical_details(&en), "Technical details");
    assert_eq!(
        not_json_said(Some(&json!({ "line": 3, "column": 7 })), &en),
        "The file is not valid JSON (line 3, column 7)."
    );
}

/// "what is said of an output that waits, in English": "names who suggests
/// a sensor, and the device a proof is about".
#[test]
fn who_suggests_a_sensor_and_the_device_a_proof_is_about_are_said_in_english() {
    let en = english();
    assert_eq!(
        en.suggested_by("lpc/nct6798d/pwm/0"),
        "suggested by the chip"
    );
    assert_eq!(
        en.suggested_by("hid/kraken-x/0/control/0"),
        "suggested by the device"
    );
    assert_eq!(en.proof_device("NZXT Kraken X"), "Device NZXT Kraken X");
}

// ---------------------------------------------------------------------------
// The locale

/// "says the curve editor's sentences in °F as well (ADR-0115)".
#[test]
fn the_curve_editor_s_sentences_are_said_in_fahrenheit_as_well() {
    let de = Speech::new(Locale::restore(Some("de"), Some("fahrenheit"), "de-DE"));
    assert!(de.warns_stops_hot(60.0).contains("über 140 °F"));
    assert!(de.hysteresis_why(5.0).contains("9 °F"));
    let shown = (130.0 - 32.0) * 5.0 / 9.0;
    assert_eq!(
        de.plot_point_value(shown, 40.0, "Prozent"),
        "130 °F, 40 Prozent"
    );
    assert!(de.right_now(60.0, 40.0, "%").contains("jetzt 140 °F"));
    let offset: hwcockpit_config::SensorOffset =
        serde_json::from_value(json!({ "kind": "absolute", "celsius": 0 })).expect("an offset");
    assert!(de.shift_why(offset).contains("bis zu 90 °F"));
    assert!(de.template_hint("leise", 3.0).contains("5,4 °F Hysterese"));
}

/// No bare K beside a field, but the unit it is entered in: no source of
/// the window writes the unit `"K"` itself - only the locale says it
/// (`delta_symbol`), and the catalogues name the key K of Ctrl+K.
#[test]
fn no_source_puts_a_bare_k_beside_a_field() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut stack = vec![root.clone()];
    let mut read = 0;
    let mut offenders = Vec::new();
    while let Some(folder) = stack.pop() {
        for entry in std::fs::read_dir(&folder).expect("a folder").flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().is_none_or(|ending| ending != "rs") {
                continue;
            }
            let named = path
                .strip_prefix(&root)
                .unwrap_or(&path)
                .display()
                .to_string();
            if ["locale.rs", "de.rs", "en.rs", "cases.rs"]
                .iter()
                .any(|own| named.ends_with(own))
            {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("a source");
            let code = crate::sources::without_tests(&text);
            read += 1;
            if literals(&code)
                .iter()
                .any(|(literal, ..)| literal.trim() == "K")
            {
                offenders.push(named);
            }
        }
    }
    assert!(read > 100, "the files read: {read}");
    assert_eq!(offenders, Vec::<String>::new());
}

// ---------------------------------------------------------------------------
// The catalogue's sentences about curves, in German and °F (ADR-0115)

fn german_in_fahrenheit() -> Speech {
    Speech::new(Locale::restore(Some("de"), Some("fahrenheit"), "de-DE"))
}

/// "say a curve's temperatures and differences in °F".
#[test]
fn a_curve_s_temperatures_and_differences_are_said_in_fahrenheit() {
    let de = german_in_fahrenheit();
    let at_130 = de.locale().from_shown(130.0);
    assert!(de.warns_stops_hot(at_130).contains("über 130 °F"));
    assert!(de.hysteresis_why(5.0).contains("9 °F"));
    assert!(de.template_hint("leise", 2.0).contains("3,6 °F Hysterese"));
    let facts = de.preset_facts([40.0, 30.0], 75.0, 2.0, None);
    assert_eq!(
        facts[..3],
        [
            "Bis 104 °F höchstens 30 %",
            "Volle Leistung ab 167 °F",
            "Hysterese 3,6 °F"
        ]
    );
    assert!(de.implausible_why().contains("212 °F"));
}

/// "say a custom sensor's offset as a difference in °F".
#[test]
fn a_custom_sensor_s_offset_is_said_as_a_difference_in_fahrenheit() {
    let offset: hwcockpit_config::CustomSensor = serde_json::from_value(json!({
        "type": "offset", "id": "custom/versatz", "name": "Versatz",
        "sensor": "cpu/0/temp/package",
        "offset": { "kind": "absolute", "celsius": -2.5 }
    }))
    .expect("a sensor");
    let named = |_: &str| Some("Prozessor".to_owned());
    assert_eq!(
        german_in_fahrenheit().custom_summary(&offset, &named),
        "Prozessor − 4,5 °F"
    );
}

/// "say on the settings page that the curves follow the unit".
#[test]
fn the_settings_page_says_the_curves_follow_the_unit() {
    let why = german_in_fahrenheit().appearance_unit_why();
    assert!(why.contains("Kurven und eigene Sensoren"));
    assert!(!why.contains("°C") && !why.contains("Kelvin"));
}

// ---------------------------------------------------------------------------
// Counts and the form of address in German

/// "say a count of one with its noun in the singular": the German
/// sentences that put a count before a noun, at one and at more, in
/// German and in English.
#[test]
fn a_count_of_one_says_its_noun_in_the_singular() {
    let (de, en) = (german(), english());
    assert_eq!(de.cycles_said(1), "1 Zyklus");
    assert_eq!(de.cycles_said(3), "3 Zyklen");
    assert_eq!(en.cycles_said(1), "1 cycle");
    assert_eq!(de.sensors_shown(1, 1), "1 Sensor");
    assert_eq!(de.sensors_shown(0, 1), "0 von 1 Sensor");
    assert_eq!(de.sensors_shown(2, 7), "2 von 7 Sensoren");
    assert_eq!(en.sensors_shown(0, 1), "0 of 1 sensor");
    assert_eq!(de.regulated_ports(1, 1), "1 von 1 Ausgang wird geregelt");
    assert_eq!(de.charted(1, 1), "1 von 1 Sensor");
    assert_eq!(de.log_lines_of(1, 1), "1 Zeile");
    assert_eq!(de.drive_errors_since(1.0), "seit 1 Sitzung");
    assert_eq!(de.drive_projected(1.2), "noch rund 1 Betriebsstunde");
    assert_eq!(
        de.drive_projection_why(1.0, 1.0, false),
        "Aus 1 Betriebsstunde für 1 % verbrauchte Lebensdauer."
    );
    assert_eq!(en.drive_projected(0.9), "about 1 power-on hour left");
    assert_eq!(
        en.drive_projection_why(1.0, 1.0, false),
        "From 1 power-on hour for 1 % of its life used."
    );
}

/// "speak to the person in every alarm's action as the window does
/// everywhere": the German actions under an alarm, in its notification
/// and under the emergency's band end in a sentence that says "du" -
/// none in the infinitive.
#[test]
fn every_alarm_action_speaks_to_the_person() {
    let de = german();
    let host = de.host();
    let said = [
        (
            host.pump_stopped.action,
            "Prüfe Stromversorgung und Kabel der Pumpe – ohne Pumpe wird die Wärme nicht abgeführt.",
        ),
        (
            host.cpu_fan_stopped.action,
            "Prüfe das Kabel und identifiziere den Lüfter.",
        ),
        (host.source_lost.action, "Sieh auf der Prozessorseite nach."),
        (host.bus_held.action, "Beende das andere Programm."),
        (
            host.undriveable.action,
            "Hol ihn zurück, sobald die Ursache behoben ist.",
        ),
        (
            host.unreached.action,
            "Hol ihn zurück, sobald die Ursache behoben ist.",
        ),
        (
            de.emergency_action(),
            "Prüfe, warum der Prozessor so heiß wird.",
        ),
    ];
    for (action, last) in said {
        assert!(action.ends_with(last), "{action}");
    }
    for (code, last) in [
        ("emergency", "Prüfe, warum der Prozessor so heiß wird."),
        (
            "pump_stopped",
            "Prüfe Stromversorgung und Kabel der Pumpe – ohne Pumpe wird die Wärme nicht abgeführt.",
        ),
        (
            "fan_stopped",
            "Prüfe das Kabel und identifiziere den Lüfter.",
        ),
        ("emergency_source_lost", "Sieh auf der Prozessorseite nach."),
        ("sensor_failed", "Öffne die Kurve."),
        (
            "foreign_writer",
            "Hol ihn zurück, sobald das andere Programm beendet ist.",
        ),
        ("bus_held", "Beende das andere Programm."),
        (
            "control_undriveable",
            "Hol ihn zurück, sobald die Ursache behoben ist.",
        ),
    ] {
        for priority in ["high", "medium"] {
            let action = de.alarm_consequence(code, priority, Some(43.0), Some(20.0));
            assert!(action.ends_with(last), "{code}, {priority}: {action}");
        }
    }
}

/// ADR-0255: a stopped pump and a stopped CPU fan say, under
/// the alarm and in the notification alike, that the other fans run at
/// full and why - before what to do, which stays the last sentence. A case
/// fan, whose stop moves nothing else, says nothing of it.
#[test]
fn a_stopped_pump_and_cpu_fan_say_that_the_other_fans_run_at_full() {
    let full = "100 %";
    for speech in [german(), english()] {
        let host = speech.host();
        let pump = speech.alarm_consequence("pump_stopped", "high", Some(70.0), Some(20.0));
        let cpu = speech.alarm_consequence("fan_stopped", "high", Some(30.0), Some(20.0));
        let case = speech.alarm_consequence("fan_stopped", "medium", Some(60.0), Some(20.0));
        assert!(pump.ends_with(host.pump_stopped.action), "{pump}");
        assert!(cpu.ends_with(host.cpu_fan_stopped.action), "{cpu}");
        for said in [host.pump_stopped.action, host.cpu_fan_stopped.action] {
            assert!(said.contains(full), "{said}");
        }
        assert!(!case.contains(full), "{case}");
    }
    assert!(
        german()
            .host()
            .pump_stopped
            .action
            .starts_with("Bis die Pumpe wieder dreht, laufen alle geregelten Lüfter mit 100 %")
    );
    assert!(
        english()
            .host()
            .cpu_fan_stopped
            .action
            .starts_with("Until the fan turns again, every controlled fan runs at 100 %")
    );
}

/// The reason a frame gives every output while a pump or the processor's
/// fan stands (`stall_full`, ADR-0255): said in both languages, at full and
/// back with its device as in an emergency - never as the bare code.
#[test]
fn the_outputs_at_full_for_a_standing_pump_say_why() {
    for speech in [german(), english()] {
        for (duty, control) in [
            (Some(100.0), "lpc/nct6798d/control/2"),
            (None, "gpu/nvidia/0/control/1"),
        ] {
            let short = speech.reason("stall_full", duty, control);
            assert!(!short.contains("stall_full"), "{short}");
            let long = speech
                .reason_why("stall_full", duty, control)
                .expect("the long reason");
            assert!(long.contains("CPU"), "{long}");
        }
    }
    assert_eq!(
        german().reason("stall_full", Some(100.0), "lpc/nct6798d/control/2"),
        "Pumpe oder CPU-Lüfter steht – volle Drehzahl"
    );
    assert_eq!(
        english().reason("stall_full", None, "gpu/nvidia/0/control/1"),
        "Pump or CPU fan at a standstill – controlled by the device"
    );
}

// ---------------------------------------------------------------------------
// The places a text sends somebody to

/// Every "Seite › Teil" the literals of a catalogue's source write: the
/// word before the mark, and everything after it to the literal's end.
#[cfg(feature = "mock")]
fn places_in(source: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for (text, ..) in literals(source) {
        for (at, mark) in text.match_indices(" › ") {
            let head = text
                .get(..at)
                .and_then(|before| before.rsplit(char::is_whitespace).next())
                .unwrap_or_default()
                .trim_start_matches(['(', '„', '“', '"']);
            let tail = text.get(at + mark.len()..).unwrap_or_default();
            found.push((head.to_owned(), tail.to_owned()));
        }
    }
    found
}

/// Whether `tail` begins with `name` as a whole: at its end or before a
/// space or a mark.
#[cfg(feature = "mock")]
fn begins_with(tail: &str, name: &str) -> bool {
    tail.strip_prefix(name).is_some_and(|rest| {
        rest.chars()
            .next()
            .is_none_or(|next| next.is_whitespace() || ".,;:)–“”\"".contains(next))
    })
}

/// "name only pages, groups and parts of a page that exist": every place
/// a text of either catalogue sends somebody to - "Info › Komponenten",
/// "Einstellungen › Notfallregel", "System › Dienst" - names, after a page
/// of the window, a heading or a row that page draws on the made-up
/// machine, and after a group of the side bar, a page of that group. What
/// stands before the mark otherwise is a place outside the window - the
/// services console, the tray's menu, Explorer's -, and only those listed
/// here.
#[cfg(feature = "mock")]
#[test]
fn every_place_a_text_sends_somebody_to_exists() {
    use crate::shell::route::Page;
    use crate::testing::{Opening, Window};
    use egui::accesskit::Role;

    const PAGES: [Page; 14] = [
        Page::Overview,
        Page::Sensors,
        Page::Events,
        Page::Processor,
        Page::Memory,
        Page::Drives,
        Page::Network,
        Page::Battery,
        Page::Curves,
        Page::Control,
        Page::Service,
        Page::Logs,
        Page::Settings,
        Page::Info,
    ];
    const OUTSIDE: [&str; 6] = [
        "Windows-Dienste",
        "Rechtsklick",
        "Symbol",
        "Services",
        "right-click",
        "icon",
    ];
    // The headings and the rows a page draws, from the top of a window tall
    // enough for the whole of it.
    let places_on = |page: Page, english: bool| -> Vec<String> {
        let opening = Opening::default()
            .page(page.hash().trim_start_matches("#/"))
            .size(1240.0, 6000.0);
        let mut window: Window = if english { opening.english() } else { opening }.open();
        window.answer_from_mock();
        window.run(3);
        let mut places: Vec<String> = window
            .widgets()
            .into_iter()
            .filter(|node| node.role == Role::Heading)
            .map(|node| node.name)
            .collect();
        places.extend(window.rows().iter().map(|row| row.label.clone()));
        places
    };
    let mut seen: std::collections::BTreeMap<(Page, bool), Vec<String>> =
        std::collections::BTreeMap::new();
    let mut checked = 0;
    for (english, file) in [(false, "de.rs"), (true, "en.rs")] {
        let speech = if english { self::english() } else { german() };
        let words: &dyn Words = &*speech;
        let groups = [
            (words.nav_monitor(), &PAGES[..3]),
            (words.nav_hardware(), &PAGES[3..8]),
            (words.nav_rules(), &PAGES[8..10]),
            (words.nav_system(), &PAGES[10..]),
        ];
        let name_of = |page: Page| page.mark(words, 0).1;
        for (head, tail) in places_in(&catalogue_source(file)) {
            if let Some((_, pages)) = groups.iter().find(|(group, _)| *group == head) {
                assert!(
                    pages.iter().any(|page| begins_with(&tail, &name_of(*page))),
                    "{file}: no page of the group in „{head} › {tail}“"
                );
            } else if let Some(page) = PAGES.iter().find(|page| name_of(**page) == head) {
                let places = seen
                    .entry((*page, english))
                    .or_insert_with(|| places_on(*page, english));
                assert!(
                    places.iter().any(|place| begins_with(&tail, place)),
                    "{file}: „{head} › {tail}“ names nothing on the page: {places:?}"
                );
            } else {
                assert!(
                    OUTSIDE.contains(&head.as_str()),
                    "{file}: „{head} › {tail}“ names no page of the window and no place outside it"
                );
                continue;
            }
            checked += 1;
        }
    }
    // The three references to the info page's card in each catalogue, and
    // those to the settings page and the group "System".
    assert!(checked >= 20, "the places checked: {checked}");
}
