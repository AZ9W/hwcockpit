// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Every page in English with no German left on it (NF-012), on the window
//! against the made-up service (`testing.rs`).
//!
//! The catalogue's test (`words.rs`, `the_english_catalogue_is_english`)
//! holds every text that goes through the catalogue; what this holds is
//! that no page writes German past it - a word drawn inline, a sentence of
//! the service's shown as it came, a name the made-up machine gives in one
//! language only. Each page is opened in English on a made-up machine that
//! shows what the page can show, and every text it paints and every name a
//! screen reader is told is read for German; and the lines each page must
//! say are looked for.

use crate::mock::address::{
    Address, CpuWord, EcWord, GraphicsWord, NotebookWord, OutputsWord, ServiceWord, TelemetryWord,
    UsbWord, WritingWord,
};
use crate::testing::Opening;
use crate::words::Speech;

/// The words that are German and never English: after a space, a bracket or a dash, before a space,
/// a stop or the end.
const GERMAN_WORDS: [&str; 28] = [
    "der", "die", "das", "und", "nicht", "ist", "eine", "einen", "wird", "oder", "werden", "sich",
    "auch", "noch", "wenn", "zum", "zur", "beim", "vom", "kein", "keine", "Der", "Die", "Das",
    "Eine", "Kein", "Keine", "Es",
];

/// The German in a text, as the words round each find, or nothing.
fn german_in(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    if text.contains(['ä', 'ö', 'ü', 'Ä', 'Ö', 'Ü', 'ß', '„']) {
        found.push(text.to_owned());
        return found;
    }
    for word in text.split(|c: char| c.is_whitespace() || c == '(' || c == '–') {
        let bare = word.trim_end_matches([',', '.', ';', ':', ')', '!', '?', '…']);
        if GERMAN_WORDS.contains(&bare) {
            found.push(text.to_owned());
            break;
        }
    }
    found
}

/// One page in English, as a person reads it and a screen reader is told
/// it: everything painted and every name told, a line each.
struct Read {
    said: String,
}

fn opened(page: &str, address: Address) -> Read {
    // Tall enough that the whole page is drawn and read, not only what a
    // window of 760 shows.
    let mut window = Opening::default()
        .address(address)
        .page(page)
        .size(1240.0, 4000.0)
        .english()
        .open();
    window.answer_from_mock();
    window.run(3);
    window.answer_from_mock();
    window.run(2);
    let mut said = window.texts();
    said.extend(window.spoken().into_iter().map(|(_, _, name)| name));
    Read {
        said: said.join("\n"),
    }
}

/// The names the made-up configuration gives what it holds - its curves,
/// outputs, custom sensors and profiles: what a person typed, in whatever
/// language they typed it, and no word of the window's.
fn typed_names() -> Vec<String> {
    fn walk(value: &serde_json::Value, into: &mut Vec<String>) {
        match value {
            serde_json::Value::Object(fields) => {
                for (key, field) in fields {
                    match field {
                        serde_json::Value::String(name) if key == "name" => {
                            into.push(name.clone());
                        }
                        _ => walk(field, into),
                    }
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    walk(item, into);
                }
            }
            _ => {}
        }
    }
    let stored = crate::mock::answer_after(
        crate::testing::INSTANT,
        5,
        0,
        PLAIN,
        &*english(),
        &[],
        "config.get",
        serde_json::Value::Null,
    )
    .unwrap_or_default();
    let mut names = Vec::new();
    walk(&stored, &mut names);
    // The longest first, so that a name inside another goes with it.
    names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    names
}

/// What the drawing code takes from the process's catalogue
/// (`words::current`) rather than the window's: the same choice in the
/// window, which adopts its language for both at once (`App::settle_frame`),
/// but German in the tests' window, which leaves the process's alone
/// (`testing.rs`, "What it leaves out"). A typed name in them stands as
/// `‹name›`.
fn from_the_process_s_catalogue() -> Vec<String> {
    let de = Speech::default();
    vec![
        de.pick_open().to_owned(),
        de.pick_lines().to_owned(),
        de.temperature_column().to_owned(),
        de.output_column().to_owned(),
    ]
}

/// A line with every typed name in it - whole, or cut short with an
/// ellipsis where its room ends - put as `‹name›`.
fn without_typed_names(line: &str, typed: &[String]) -> String {
    if let Some(cut) = line.strip_suffix('…')
        && !cut.is_empty()
        && typed.iter().any(|name| name.starts_with(cut))
    {
        return "‹name›".to_owned();
    }
    typed.iter().fold(line.to_owned(), |line, name| {
        line.replace(name.as_str(), "‹name›")
    })
}

/// The page in English: no German on it, and each of `lines` on it.
#[track_caller]
fn in_english(page: &str, address: Address, lines: &[&str]) -> Read {
    let read = opened(page, address);
    let typed = typed_names();
    let process = from_the_process_s_catalogue();
    let german: Vec<String> = read
        .said
        .lines()
        .map(|line| without_typed_names(line, &typed))
        .filter(|line| !process.contains(line))
        .flat_map(|line| german_in(&line))
        .collect();
    assert_eq!(german, Vec::<String>::new(), "{page} on {address:?}");
    // A caption drawn in capitals, as `text-transform` drew it, says its
    // words all the same.
    let capitals = read.said.to_uppercase();
    for line in lines {
        assert!(
            read.said.contains(line) || capitals.contains(&line.to_uppercase()),
            "{page} on {address:?} does not say: {line}\n{}",
            read.said
        );
    }
    read
}

/// English, on the Windows the tests' window opens on.
fn english() -> Speech {
    Speech::new(crate::words::locale::Locale::restore(
        Some("en"),
        None,
        crate::testing::DISPLAY,
    ))
}

const PLAIN: Address = Address::PLAIN;

#[test]
fn the_overview_is_drawn_in_english() {
    let en = english();
    in_english("overview", PLAIN, &[en.overview(), en.processor()]);
}

#[test]
fn the_sensors_page_is_drawn_in_english_with_what_it_does_not_read() {
    let en = english();
    in_english("sensors", PLAIN, &[en.sensors_page()]);
    in_english(
        "sensors",
        Address {
            usb: UsbWord::Cooler,
            ..PLAIN
        },
        &["NZXT GRID+ V3 – not read by HardwareCockpit"],
    );
    // The notebook whose fans are read only once switched on: the line
    // that says so stands on the sensors page.
    in_english(
        "sensors",
        Address {
            notebook: NotebookWord::AsusUnlisted,
            ..PLAIN
        },
        &[],
    );
}

#[test]
fn the_processor_page_is_drawn_in_english_with_its_power() {
    let en = english();
    in_english(
        "hardware/cpu",
        PLAIN,
        &[en.power_limit_pl1(), en.turbo_clock()],
    );
}

#[test]
fn the_processor_page_of_an_amd_machine_is_drawn_in_english() {
    let en = english();
    in_english(
        "hardware/cpu",
        Address {
            cpu: CpuWord::Amd,
            ..PLAIN
        },
        &[
            en.cpu_core_power(),
            en.cpu_voltage_requested(),
            en.regulator_core(),
            en.regulator_soc(),
        ],
    );
}

#[test]
fn the_processor_page_of_a_core_ultra_is_drawn_in_english_with_its_telemetry() {
    let en = english();
    let read = in_english(
        "hardware/cpu",
        Address {
            telemetry: TelemetryWord::Mtl,
            ..PLAIN
        },
        &[en.telemetry_heading()],
    );
    assert!(!read.said.contains("Unverified"), "{}", read.said);
}

#[test]
fn the_memory_page_is_drawn_in_english_with_and_without_the_telemetry() {
    let en = english();
    in_english("hardware/memory", PLAIN, &[en.main_memory()]);
    in_english(
        "hardware/memory",
        Address {
            telemetry: TelemetryWord::Mtl,
            ..PLAIN
        },
        &[en.main_memory()],
    );
}

#[test]
fn the_graphics_pages_are_drawn_in_english() {
    for address in [
        PLAIN,
        Address {
            graphics: GraphicsWord::Gtx1650,
            ..PLAIN
        },
        Address {
            graphics: GraphicsWord::Integrated,
            telemetry: TelemetryWord::Mtl,
            ..PLAIN
        },
    ] {
        in_english("hardware/gpu/0", address, &[]);
    }
}

#[test]
fn the_events_page_is_drawn_in_english_with_its_notices_worded() {
    let en = english();
    let read = in_english(
        "events",
        PLAIN,
        &[en.events_now(), en.messages_none(), en.events_card()],
    );
    for code in ["configuration_warned", "backup_restored"] {
        assert!(!read.said.contains(code), "{code}");
    }
    // In an emergency: what is open now, its alarm ranked and titled in
    // English, and the band's line of what tripped it.
    in_english(
        "events",
        Address {
            scenario: crate::mock::address::Scenario::Emergency,
            ..PLAIN
        },
        &[
            en.events_now(),
            &en.alarm_rank("high", false),
            &en.alarm_title("emergency", None),
            "since ",
        ],
    );
}

#[test]
fn the_log_page_is_drawn_in_english() {
    let en = english();
    in_english("system/logs", PLAIN, &[en.logs_page()]);
}

#[test]
fn the_info_and_settings_pages_are_drawn_in_english() {
    let en = english();
    in_english("system/info", PLAIN, &[en.info_parts()]);
    in_english("settings", PLAIN, &[en.settings()]);
}

/// The cards of the embedded controller, the notebook's fans and the SMU's
/// table, each off as the service ships it.
#[test]
fn the_settings_page_s_firmware_cards_are_drawn_in_english() {
    let en = english();
    in_english(
        "settings",
        Address {
            ec: EcWord::Asus,
            ..PLAIN
        },
        &[
            "Off – HardwareCockpit does not address the embedded controller.",
            "Switching it needs the right “Manage”.",
        ],
    );
    in_english(
        "settings",
        Address {
            notebook: NotebookWord::AsusUnlisted,
            ..PLAIN
        },
        &[
            en.af_heading(),
            "Off – HardwareCockpit does not ask the firmware for the fans.",
        ],
    );
    in_english(
        "settings",
        Address {
            cpu: CpuWord::Amd,
            ..PLAIN
        },
        &["SMU table", "Off – HardwareCockpit sends the SMU nothing."],
    );
}

#[test]
fn the_overview_of_the_notebook_is_drawn_in_english() {
    in_english(
        "overview",
        Address {
            notebook: NotebookWord::Asus,
            ..PLAIN
        },
        &[],
    );
}

#[test]
fn the_service_page_is_drawn_in_english_in_every_state() {
    for service in [
        ServiceWord::Ok,
        ServiceWord::Missing,
        ServiceWord::Console,
        ServiceWord::Manual,
        ServiceWord::Disabled,
        ServiceWord::Unknown,
        ServiceWord::Older,
    ] {
        in_english("system/service", Address { service, ..PLAIN }, &[]);
    }
}

#[test]
fn the_page_of_profiles_and_curves_is_drawn_in_english() {
    in_english("rules/profiles-and-curves", PLAIN, &[]);
}

/// The outputs' page as it stands, with outputs it may not write, with a
/// USB device's and a card's cooler before their proof, and with an output
/// that waits for its calibration.
#[test]
fn the_outputs_page_is_drawn_in_english_in_every_state() {
    let en = english();
    in_english("rules/outputs", PLAIN, &[en.control()]);
    let read = in_english(
        "rules/outputs",
        Address {
            outputs: OutputsWord::ReadOnly,
            ..PLAIN
        },
        &[],
    );
    assert!(!read.said.contains("nur Lesen"));
    for address in [
        Address {
            usb: UsbWord::Cooler,
            ..PLAIN
        },
        Address {
            graphics: GraphicsWord::Gtx1650,
            ..PLAIN
        },
    ] {
        in_english("rules/outputs", address, &["Device unchecked"]);
    }
    in_english(
        "rules/outputs",
        Address {
            writing: WritingWord::Unproven,
            ..PLAIN
        },
        &[],
    );
}

#[test]
fn german_is_found_where_there_is_some() {
    assert_eq!(german_in("Lüfter").len(), 1);
    assert_eq!(german_in("Kurve ist aus").len(), 1);
    assert_eq!(german_in("The curve is off – nothing to do.").len(), 0);
    assert_eq!(german_in("(die Kurve)").len(), 1);
}
