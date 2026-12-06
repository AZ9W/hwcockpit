// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The service's page's cases that ask the drawn page, on the tests'
//! window against the made-up service - which is never the real one:
//! Windows' answer about the installed service (`Errand::Facts`), the
//! window's build and the service's lines are answered by the case; what
//! the snapshot hands the page - the connection, the status, the
//! description - is put where the bridge would have delivered it.
//!
//! The band and each card are read as a screen reader is told them: the
//! region they are; a
//! sentence wrapped over lines is its lines with a space between, and the
//! captions of the rows are painted in capitals and read so. A list is
//! picked from as a person picks: pressed open, an entry pressed.

use std::time::Instant;

use egui::accesskit::Role;
use hwcockpit_config::LogLevel;
use hwcockpit_ipc::Right;
use serde_json::{Value, json};

use crate::bridge::{Failure, FailureCode, Profiles};
use crate::requests::Errand;
use crate::service::ServiceStartType;
use crate::shell::route::Page;
use crate::stopping::Question;
use crate::testing::{Opening, Widget, Window};
use crate::words::Speech;
use crate::words::locale::Locale;

fn speech() -> Speech {
    Speech::new(Locale::restore(Some("de"), None, crate::testing::DISPLAY))
}

/// The made-up service's folder of the log.
const FOLDER: &str = r"C:\ProgramData\HardwareCockpit\logs";

/// What Windows answers about the installed service.
#[derive(Debug, Clone)]
enum Windows {
    /// The facts.
    Says(Value),
    /// No service of that name.
    None,
    /// The question failed.
    Unknown,
}

/// The installed service, running.
fn the_facts() -> Value {
    json!({
        "running": "running", "start_type": "automatic", "account": "LocalSystem",
        "program": r"C:\Program Files\HardwareCockpit\hwcockpit-service.exe",
        "process": 4812, "written": 1_789_200_000_u64,
    })
}

/// `parts` laid over the running service's facts.
fn facts(parts: &Value) -> Windows {
    let mut base = the_facts();
    if let (Some(base), Some(parts)) = (base.as_object_mut(), parts.as_object()) {
        base.extend(parts.clone());
    }
    Windows::Says(base)
}

/// A stopped service, as Windows describes one (`stopped`).
fn stopped(parts: &Value) -> Windows {
    let mut all = json!({ "running": "stopped", "process": null });
    if let (Some(all), Some(parts)) = (all.as_object_mut(), parts.as_object()) {
        all.extend(parts.clone());
    }
    facts(&all)
}

/// The window's build (`BUILD`).
fn the_build() -> Value {
    json!({ "version": "0.1.0", "commit": "abc1234", "committed": "2026-10-11" })
}

/// The page, connected or not, with `with` done to what the bridge
/// delivered, once Windows, the window's build and the lines have been
/// answered.
fn a_page(windows: &Windows, connected: bool, with: impl FnOnce(&mut Window)) -> Window {
    a_page_with(
        windows,
        connected,
        &the_build(),
        &Ok(json!({ "entries": [] })),
        with,
    )
}

/// The same, with this build of the window and this answer to the lines.
fn a_page_with(
    windows: &Windows,
    connected: bool,
    build: &Value,
    lines: &Result<Value, Failure>,
    with: impl FnOnce(&mut Window),
) -> Window {
    let mut window = Opening::default()
        .page("system/service")
        .size(1240.0, 1800.0)
        .open();
    if !connected {
        gone(&mut window);
    }
    with(&mut window);
    // The page as it is mounted under that connection: what it asked under
    // the made-up one is not about now.
    window.state.service.reopen();
    window.run(1);
    answer_windows(&mut window, windows, build);
    answer_lines(&mut window, lines);
    window.run(2);
    window
}

/// No connection: what the window reports while the service is gone (`GONE`),
/// and no status.
fn gone(window: &mut Window) {
    window.model.connected = false;
    window.model.status = None;
    if let Some(connection) = window.model.connection.as_mut() {
        connection.connected = false;
        connection.rights = Vec::new();
    }
}

/// Every errand to Windows answered: the facts as `windows` says, the
/// window's build as `build`.
fn answer_windows(window: &mut Window, windows: &Windows, build: &Value) {
    for (errand, reply) in window.errands() {
        match errand {
            Errand::Facts => match windows {
                Windows::Says(facts) => window.answer(reply, &Ok(facts.clone())),
                Windows::None => window.answer(reply, &Ok(Value::Null)),
                Windows::Unknown => {
                    window.answer(reply, &Err(Failure::of(FailureCode::ServiceUnknown)));
                }
            },
            Errand::WindowBuild => window.answer(reply, &Ok(build.clone())),
            _ => {}
        }
    }
}

/// The card "Zuletzt"'s ask of the service's lines answered so.
fn answer_lines(window: &mut Window, lines: &Result<Value, Failure>) {
    for request in window.asked() {
        if request.method == "log.tail" {
            window.answer(request.reply, lines);
        }
    }
}

/// The errands to Windows since the last ask, by kind.
fn errands(window: &mut Window) -> Vec<Errand> {
    window
        .errands()
        .into_iter()
        .map(|(errand, _)| errand)
        .collect()
}

/// What a region holds, as it is read.
fn region(window: &Window, name: &str) -> Vec<Widget> {
    let nodes = window.under(Role::Region, name);
    assert!(!nodes.is_empty(), "no {name:?} in {:#?}", window.spoken());
    nodes
}

/// The band at the top of the page.
fn band(window: &Window) -> Vec<Widget> {
    region(window, speech().service_standing())
}

/// Everything nodes say, one space between them.
fn said(nodes: &[Widget]) -> String {
    nodes
        .iter()
        .map(|node| node.name.as_str())
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The buttons among `nodes`, by their names.
fn buttons(nodes: &[Widget]) -> Vec<String> {
    nodes
        .iter()
        .filter(|node| node.role == Role::Button)
        .map(|node| node.name.clone())
        .collect()
}

/// The card of this name, as it is read.
fn card(window: &Window, name: &str) -> String {
    said(&region(window, name))
}

/// The start type's list.
fn start_type(window: &Window) -> Widget {
    window.find(Role::ComboBox, speech().start_type())
}

/// The names a list offers, read off it opened, and closed again.
fn offered_in(window: &mut Window, list: &str) -> Vec<String> {
    window.press(Role::ComboBox, list);
    let names = window
        .find_all(Role::ListBoxOption)
        .into_iter()
        .map(|option| option.name)
        .collect();
    window.key(egui::Key::Escape);
    window.run(1);
    names
}

/// An entry picked in a list.
fn pick(window: &mut Window, list: &str, name: &str) {
    window.press(Role::ComboBox, list);
    window.press(Role::ListBoxOption, name);
    window.run(1);
}

/// The status made this.
fn with_status(window: &mut Window, change: impl FnOnce(&mut hwcockpit_ipc::SystemStatus)) {
    if let Some(status) = window.model.status.as_mut() {
        change(status);
    }
}

/// The description's emergency rule, as a processor with its throttling
/// point describes it: 105 °C for 10 s, back under 95.
fn with_rule(window: &mut Window, enter: f64) {
    if let Some(info) = window.model.info.as_mut() {
        info.emergency = serde_json::from_value(json!({
            "sources": ["cpu/package/temperature"], "enter_celsius": enter,
            "exit_celsius": enter - 10.0, "hold_s": 10, "basis": "throttle",
        }))
        .ok();
    }
}

/// The stored configuration's general section changed so, read as the
/// bridge reads it.
fn with_general(window: &mut Window, change: impl FnOnce(&mut hwcockpit_config::General)) {
    let Some(mut stored) = window
        .model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.stored.as_ref())
        .map(|stored| (*stored.0).clone())
    else {
        panic!("a stored configuration");
    };
    change(&mut stored.config.general);
    window.model.profiles = Some(Profiles::of(&stored));
}

// The page and its band.

/// "is named, and has the band and four cards in the order of the
/// decision".
#[test]
fn is_named_and_has_the_band_and_four_cards_in_the_order_of_the_decision() {
    let speech = speech();
    let window = a_page(&Windows::Says(the_facts()), true, |_| {});
    let main = window.under(Role::Main, "");
    let title: Vec<&Widget> = main
        .iter()
        .filter(|node| node.role == Role::Heading && node.level == Some(1))
        .collect();
    assert_eq!(title.len(), 1);
    assert_eq!(title[0].name, speech.service_page());
    assert_eq!(speech.service_page(), "Dienst");
    let cards: Vec<&str> = main
        .iter()
        .filter(|node| node.role == Role::Heading && node.level == Some(2))
        .map(|node| node.name.as_str())
        .collect();
    assert_eq!(
        cards,
        [
            speech.service_operation(),
            speech.regulation(),
            speech.service_logging(),
            speech.service_recent(),
        ]
    );
    assert_eq!(cards, ["Betrieb", "Regelung", "Logs", "Zuletzt"]);
    // The band is a region of its own, before the cards.
    let first = main
        .iter()
        .find(|node| node.role == Role::Region)
        .unwrap_or_else(|| panic!("a region"));
    assert_eq!(first.name, speech.service_standing());
}

/// "says once that Windows will ask, and every elevated control names that
/// sentence": the start, the start type and the two shields of the logs.
#[test]
fn says_once_that_windows_will_ask_and_every_elevated_control_names_that_sentence() {
    let speech = speech();
    let window = a_page(&stopped(&json!({})), false, |_| {});
    let page = said(&window.under(Role::Main, ""));
    assert_eq!(page.matches(speech.elevation_why()).count(), 1, "{page}");
    let mut elevated = vec![
        window.find(Role::Button, speech.service_start()),
        start_type(&window),
    ];
    elevated.extend(
        region(&window, speech.service_logging())
            .into_iter()
            .filter(|node| node.role == Role::Button && node.name == speech.apply_elevated()),
    );
    assert_eq!(elevated.len(), 4);
    for control in elevated {
        assert!(
            control
                .description
                .as_deref()
                .is_some_and(|said| said.contains(speech.elevation_why())),
            "{control:?}"
        );
    }
}

/// "says what it regulates in the status bar's count": four writable
/// outputs, three held, one read only; the card says the same count.
#[test]
fn says_what_it_regulates_in_the_status_bar_s_count() {
    let speech = speech();
    let window = a_page(&Windows::Says(the_facts()), true, |window| {
        if let Some(layout) = window.model.layout.as_mut() {
            layout.controls.truncate(5);
            for (at, control) in layout.controls.iter_mut().enumerate() {
                control.writable = at < 4;
            }
        }
        window.model.controls = Some(vec![
            (Some(40.0), "curve".to_owned()),
            (Some(55.0), "manual".to_owned()),
            (Some(60.0), "curve".to_owned()),
            (None, "hardware".to_owned()),
            (None, "hardware".to_owned()),
        ]);
    });
    assert!(said(&band(&window)).contains("Er regelt 3 von 4 Ausgängen."));
    assert_eq!(
        speech.service_regulates(3, 4),
        "Er regelt 3 von 4 Ausgängen."
    );
    assert!(card(&window, speech.regulation()).contains(&speech.service_outputs_held(3, 4)));
    assert_eq!(
        speech.service_outputs_held(3, 4),
        "3 von 4 geregelt, 1 beim BIOS"
    );
}

/// "says why it does not regulate, where it does not".
#[test]
fn says_why_it_does_not_regulate_where_it_does_not() {
    let window = a_page(&Windows::Says(the_facts()), true, |window| {
        with_status(window, |status| {
            status.regulating = false;
            status.holding = Some("released".to_owned());
        });
    });
    let band = said(&band(&window));
    assert!(
        band.contains("Er regelt nicht: ans BIOS übergeben."),
        "{band}"
    );
}

/// "is a console's service where something answers and Windows says
/// stopped: nothing is offered".
#[test]
fn is_a_console_s_service_where_something_answers_and_windows_says_stopped() {
    let speech = speech();
    let window = a_page(&stopped(&json!({})), true, |_| {});
    let nodes = band(&window);
    let band = said(&nodes);
    assert!(band.contains(speech.service_console_stopped()), "{band}");
    assert!(band.contains(speech.service_console_why()), "{band}");
    assert_eq!(buttons(&nodes), Vec::<String>::new());
    assert!(!band.contains(speech.service_bios()), "{band}");
}

/// "is a console's service where something answers and none is installed":
/// no start type to set, and the list says why.
#[test]
fn is_a_console_s_service_where_something_answers_and_none_is_installed() {
    let speech = speech();
    let window = a_page(&Windows::None, true, |_| {});
    let nodes = band(&window);
    let band = said(&nodes);
    assert!(band.contains(speech.service_console_missing()), "{band}");
    assert_eq!(
        speech.service_console_missing(),
        "Diesem Fenster antwortet ein HardwareCockpit-Dienst, der unter Windows nicht als Dienst eingerichtet ist."
    );
    assert!(band.contains(speech.service_console_why()), "{band}");
    assert_eq!(buttons(&nodes), Vec::<String>::new());
    assert!(start_type(&window).disabled);
    assert!(card(&window, speech.service_operation()).contains(speech.start_type_no_service()));
}

/// "says a failed question as that, and never as not installed - while
/// something answers": the band and the card "Betrieb" both.
#[test]
fn says_a_failed_question_as_that_and_never_as_not_installed_while_something_answers() {
    let speech = speech();
    let window = a_page(&Windows::Unknown, true, |_| {});
    let nodes = band(&window);
    let band = said(&nodes);
    assert!(band.starts_with("Der Dienst läuft seit"), "{band}");
    assert!(band.contains(speech.service_facts_failed()), "{band}");
    let page = said(&window.under(Role::Main, ""));
    for never in [
        speech.service_console_missing(),
        speech.service_missing(),
        speech.start_type_no_service(),
    ] {
        assert!(!page.contains(never), "{never}");
    }
    assert_eq!(
        buttons(&nodes),
        [
            speech.service_restart_button(),
            speech.service_stop_button()
        ]
    );
    assert!(card(&window, speech.service_operation()).contains(speech.service_facts_failed()));
    let list = start_type(&window);
    assert!(list.disabled);
    assert_eq!(list.value.unwrap_or_default(), "");
}

// How Windows keeps it.

/// "shows the account, the process, the program to copy and the file's
/// day".
#[test]
fn shows_the_account_the_process_the_program_to_copy_and_the_file_s_day() {
    let speech = speech();
    let window = a_page(&Windows::Says(the_facts()), true, |_| {});
    let nodes = region(&window, speech.service_operation());
    let text = said(&nodes);
    assert!(text.contains("LocalSystem"), "{text}");
    assert!(text.contains("PID 4812"), "{text}");
    assert!(
        nodes
            .iter()
            .any(|node| node.name == r"C:\Program Files\HardwareCockpit\hwcockpit-service.exe"),
        "{text}"
    );
    assert!(buttons(&nodes).contains(&speech.info_copy_path().to_owned()));
    assert!(
        text.contains(&speech.service_installed().to_uppercase()),
        "{text}"
    );
    let day = speech.calendar_day(1_789_200_000_000);
    assert_eq!(day, "12.09.2026");
    assert!(text.contains(&day), "{text}");
}

/// "shows a dash for the process of a stopped service, and for a file
/// whose day cannot be read".
#[test]
fn shows_a_dash_for_the_process_of_a_stopped_service_and_for_a_file_whose_day_cannot_be_read() {
    let speech = speech();
    let window = a_page(&stopped(&json!({ "written": null })), false, |_| {});
    let nodes = region(&window, speech.service_operation());
    assert!(!said(&nodes).contains("PID"));
    let dashes = nodes
        .iter()
        .filter(|node| node.role == Role::Label && node.name == "–")
        .count();
    assert_eq!(dashes, 2, "{nodes:#?}");
}

/// "names the service's build and says that it is the window's".
#[test]
fn names_the_service_s_build_and_says_that_it_is_the_window_s() {
    let speech = speech();
    let window = a_page(&Windows::Says(the_facts()), true, |_| {});
    let text = card(&window, speech.service_operation());
    let named = speech.build_named("0.1.0", "abc1234", Some("11.10.2026"));
    assert_eq!(named, "0.1.0, Commit abc1234 vom 11.10.2026");
    assert!(text.contains(&named), "{text}");
    assert!(
        text.contains("Derselbe Build wie dieses Fenster."),
        "{text}"
    );
    assert!(!text.contains("Älter als"), "{text}");
}

/// "says that the service is older than the window, against what".
#[test]
fn says_that_the_service_is_older_than_the_window_against_what() {
    let speech = speech();
    let window = a_page(&Windows::Says(the_facts()), true, |window| {
        if let Some(info) = window.model.info.as_mut() {
            info.build =
                serde_json::from_value(json!({ "commit": "3a1c9e2", "committed": "2026-09-26" }))
                    .ok();
        }
    });
    let text = card(&window, speech.service_operation());
    assert!(
        text.contains("0.1.0, Commit 3a1c9e2 vom 26.09.2026"),
        "{text}"
    );
    assert!(
        text.contains("Älter als dieses Fenster (0.1.0, Commit abc1234 vom 11.10.2026)."),
        "{text}"
    );
}

/// "says why it cannot compare a build from an edited tree".
#[test]
fn says_why_it_cannot_compare_a_build_from_an_edited_tree() {
    let speech = speech();
    let window = a_page_with(
        &Windows::Says(the_facts()),
        true,
        &json!({ "version": "0.1.0", "commit": "abc1234-dirty", "committed": "2026-10-11" }),
        &Ok(json!({ "entries": [] })),
        |_| {},
    );
    let text = card(&window, speech.service_operation());
    let compared = speech.build_compared(
        crate::builds::Compared::Unknown(crate::builds::Why::Dirty),
        "0.1.0, Commit abc1234-dirty vom 11.10.2026",
    );
    assert!(text.contains(&compared), "{text}");
    assert!(!text.contains("Älter als"), "{text}");
}

/// "says that an older service names no build, and shows its version".
#[test]
fn says_that_an_older_service_names_no_build_and_shows_its_version() {
    let speech = speech();
    let window = a_page(&Windows::Says(the_facts()), true, |window| {
        if let Some(info) = window.model.info.as_mut() {
            info.build = None;
        }
    });
    let nodes = region(&window, speech.service_operation());
    assert!(said(&nodes).contains(speech.service_build_unsaid()));
    assert!(nodes.iter().any(|node| node.name == "0.1.0"), "{nodes:#?}");
}

/// "says that the build is not known where the service has never
/// answered".
#[test]
fn says_that_the_build_is_not_known_where_the_service_has_never_answered() {
    let speech = speech();
    let window = a_page(&stopped(&json!({})), false, |window| {
        window.model.info = None;
    });
    assert!(card(&window, speech.service_operation()).contains(speech.service_build_unheard()));
}

/// "says whose build it is where what answers is not the installed
/// service", and "does not say that of the installed service's own build".
#[test]
fn says_whose_build_it_is_where_what_answers_is_not_the_installed_service() {
    let speech = speech();
    let window = a_page(&stopped(&json!({})), true, |_| {});
    assert!(card(&window, speech.service_operation()).contains(speech.service_build_answers()));
    let window = a_page(&Windows::Says(the_facts()), true, |_| {});
    assert!(!card(&window, speech.service_operation()).contains(speech.service_build_answers()));
}

// Starting it from its page.

/// The start pressed on the band and refused by the elevated command line
/// with `code`, as the event loop answers it.
fn start_refused(window: &mut Window, code: FailureCode) {
    window.press(Role::Button, speech().service_start());
    assert!(window.state.starting.take_wanted());
    window
        .state
        .starting
        .answered(Err(code), false, Instant::now());
    window.run(2);
}

/// "says a failure with its mark, and points at the folder the page shows":
/// the folder is on the page, in the card of the log.
#[test]
fn says_a_failure_with_its_mark_and_points_at_the_folder_the_page_shows() {
    let speech = speech();
    let mut window = a_page(&stopped(&json!({})), false, |_| {});
    start_refused(&mut window, FailureCode::ElevatedFailed);
    let band = said(&band(&window));
    assert!(
        band.contains(&speech.service_start_refusal("elevated_failed", true)),
        "{band}"
    );
    assert!(card(&window, speech.service_logging()).contains(FOLDER));
}

/// "does not point at a folder where the service writes no file".
#[test]
fn does_not_point_at_a_folder_where_the_service_writes_no_file() {
    let speech = speech();
    let mut window = a_page(&stopped(&json!({})), false, |window| {
        if let Some(info) = window.model.info.as_mut() {
            info.logging.directory = None;
        }
    });
    start_refused(&mut window, FailureCode::ElevatedFailed);
    let band = said(&band(&window));
    assert!(
        band.contains(&speech.service_start_refusal("elevated_failed", false)),
        "{band}"
    );
    assert!(!band.contains(&speech.service_start_refusal("elevated_failed", true)));
}

// The start type.

/// "shows what Windows says, with what the three mean and what else
/// decides".
#[test]
fn shows_what_windows_says_with_what_the_three_mean_and_what_else_decides() {
    let speech = speech();
    let mut window = a_page(&facts(&json!({ "start_type": "manual" })), true, |_| {});
    assert_eq!(start_type(&window).value.as_deref(), Some("Manuell"));
    assert_eq!(
        offered_in(&mut window, speech.start_type()),
        ["Automatisch", "Manuell", "Deaktiviert"]
    );
    let text = card(&window, speech.service_operation());
    for sentence in [
        speech.start_type_hint(),
        speech.start_type_fault(),
        speech.start_type_reinstall(),
    ] {
        assert!(text.contains(sentence), "{sentence}");
    }
    assert!(
        speech
            .start_type_fault()
            .contains("Beendet ihn ein Mensch, bleibt er aus")
    );
    assert_eq!(
        speech.start_type_reinstall(),
        "Eine erneute Installation von HardwareCockpit stellt den Starttyp wieder auf „Automatisch“."
    );
}

/// "shows a start type that is none of the three as an entry that cannot
/// be picked": the fourth entry, and a press on it sends nothing.
#[test]
fn shows_a_start_type_that_is_none_of_the_three_as_an_entry_that_cannot_be_picked() {
    let speech = speech();
    let mut window = a_page(&facts(&json!({ "start_type": "other" })), true, |_| {});
    let other = speech.start_type_name("other");
    assert_eq!(start_type(&window).value.as_deref(), Some(other.as_str()));
    let offered = offered_in(&mut window, speech.start_type());
    assert_eq!(offered.len(), 4);
    assert_eq!(offered.last(), Some(&other));
    pick(&mut window, speech.start_type(), &other);
    assert!(
        !errands(&mut window)
            .iter()
            .any(|errand| matches!(errand, Errand::StartType(_)))
    );
}

/// "sends nothing for the start type that is in force".
#[test]
fn sends_nothing_for_the_start_type_that_is_in_force() {
    let speech = speech();
    let mut window = a_page(&facts(&json!({ "start_type": "manual" })), true, |_| {});
    pick(&mut window, speech.start_type(), "Manuell");
    assert!(
        !errands(&mut window)
            .iter()
            .any(|errand| matches!(errand, Errand::StartType(_)))
    );
    assert!(!window.state.stopping.asking);
}

/// "can be set while the service is stopped: it is Windows' to keep".
#[test]
fn can_be_set_while_the_service_is_stopped() {
    let speech = speech();
    let mut window = a_page(
        &stopped(&json!({ "start_type": "disabled" })),
        false,
        |_| {},
    );
    assert!(!start_type(&window).disabled);
    pick(&mut window, speech.start_type(), "Automatisch");
    assert!(errands(&mut window).contains(&Errand::StartType(ServiceStartType::Automatic)),);
}

/// "asks first: the pick raises the question, sends nothing, and the list
/// shows what holds" - of the start type "Deaktiviert".
#[test]
fn deaktiviert_asks_first_sends_nothing_and_the_list_shows_what_holds() {
    let speech = speech();
    let mut window = a_page(&Windows::Says(the_facts()), true, |_| {});
    pick(&mut window, speech.start_type(), "Deaktiviert");
    assert!(window.state.stopping.asking);
    assert_eq!(window.state.stopping.question, Question::Disable);
    assert!(
        !errands(&mut window)
            .iter()
            .any(|errand| matches!(errand, Errand::StartType(_)))
    );
    assert_eq!(start_type(&window).value.as_deref(), Some("Automatisch"));
    assert_eq!(window.state.toasts.receipts().count(), 0);
}

/// "stops asking when the page is left": nothing runs when the page is not
/// shown (NF-004).
#[test]
fn stops_asking_windows_when_the_page_is_left() {
    let mut window = a_page(&Windows::Says(the_facts()), true, |_| {});
    let every = crate::pages::service::standing::FACTS_EVERY;
    let start = window.time();
    window.leap_to(start + every + 0.1);
    assert_eq!(
        errands(&mut window)
            .iter()
            .filter(|errand| **errand == Errand::Facts)
            .count(),
        1
    );
    window.state.go(Page::Overview);
    window.run(1);
    for turn in 1..=10 {
        window.leap_to(start + every * f64::from(turn + 1) + 0.1);
    }
    assert!(!errands(&mut window).contains(&Errand::Facts));
}

// What it regulates.

/// "shows the profile, the cycles and what the emergency rule is doing":
/// the identifier where the stored configuration has not named it.
#[test]
fn shows_the_profile_the_cycles_and_what_the_emergency_rule_is_doing() {
    let speech = speech();
    let window = a_page(&Windows::Says(the_facts()), true, |window| {
        with_rule(window, 105.0);
        with_status(window, |status| {
            status.active_profile = Some("quiet".to_owned());
            status.cycles = 4321;
            status.emergency_state = "armed".to_owned();
        });
        window.model.profiles = None;
    });
    let text = card(&window, speech.regulation());
    assert!(text.contains("quiet"), "{text}");
    assert!(text.contains("4.321"), "{text}");
    let rule = speech.service_rule(
        "armed",
        Some(&speech.rule_handover(105.0, 10.0, 95.0)),
        true,
    );
    assert!(text.contains(&rule), "{text}");
    assert!(rule.contains("bereit – Übernahme ab"));
}

/// "says the rule's state %s in words", for each of the three.
#[test]
fn says_the_rule_s_state_in_words() {
    let speech = speech();
    for (state, emergency, words) in [
        (
            "active",
            true,
            "aktiv – alle geregelten Lüfter laufen auf 100 % oder sind zurück bei ihrem Gerät",
        ),
        (
            "source_lost",
            false,
            "ohne Messwert – sie könnte gerade nicht greifen",
        ),
        ("unarmed", false, "nicht bereit – sie hat keine Quelle"),
    ] {
        let window = a_page(&Windows::Says(the_facts()), true, |window| {
            with_status(window, |status| {
                status.emergency = emergency;
                status.emergency_state = state.to_owned();
                status.emergency_controls = Some(if emergency { 4 } else { 0 });
            });
        });
        let text = card(&window, speech.regulation());
        assert!(text.contains(words), "{state}: {text}");
    }
}

/// "offers no switch where the machine has no output to hand over (%s)",
/// and "says what is true of the outputs and the rule where there is
/// nothing to take over (%s)", for both reasons.
#[test]
fn offers_no_switch_and_says_what_is_true_where_there_is_nothing_to_take_over() {
    let speech = speech();
    for (holding, outputs) in [
        ("no_control", "keine gemeldet"),
        ("no_writable_control", "keine freigegeben"),
    ] {
        let window = a_page(&Windows::Says(the_facts()), true, |window| {
            with_rule(window, 105.0);
            with_status(window, |status| {
                status.regulating = false;
                status.holding = Some(holding.to_owned());
                status.emergency_state = "armed".to_owned();
            });
        });
        let nodes = region(&window, speech.regulation());
        let text = said(&nodes);
        assert_eq!(buttons(&nodes), Vec::<String>::new(), "{holding}");
        for never in [
            speech.release_all(),
            speech.resume_all(),
            speech.release_all_why(),
        ] {
            assert!(!text.contains(never), "{holding}: {never}");
        }
        assert!(text.contains(&speech.profile().to_uppercase()), "{text}");
        assert_eq!(speech.service_no_outputs(Some(holding)), outputs);
        assert!(text.contains(outputs), "{text}");
        assert!(!text.contains("0 von 0"), "{text}");
        let rule = speech.service_rule(
            "armed",
            Some(&speech.rule_with_nothing_to_move(105.0)),
            false,
        );
        assert_eq!(
            rule,
            format!(
                "bereit – Notfallschwelle 105 {}, auf diesem Rechner nichts zu bewegen",
                speech.locale().temperature_symbol()
            )
        );
        assert!(text.contains(&rule), "{text}");
        assert!(!text.contains("Übernahme"), "{text}");
    }
}

/// "locks the switch without the right to operate, and says why beside
/// it": the reason at a mark the keyboard reaches.
#[test]
fn locks_the_switch_without_the_right_to_operate_and_says_why_beside_it() {
    let speech = speech();
    let mut window = a_page(&Windows::Says(the_facts()), true, |window| {
        if let Some(connection) = window.model.connection.as_mut() {
            connection.rights = vec![Right::Read];
        }
    });
    let nodes = region(&window, speech.regulation());
    let switch = nodes
        .iter()
        .find(|node| node.name == speech.release_all())
        .unwrap_or_else(|| panic!("the switch"));
    assert!(switch.disabled);
    let marks: Vec<&Widget> = nodes
        .iter()
        .filter(|node| node.role == Role::Button)
        .collect();
    assert_eq!(marks.len(), 2);
    window.press_at(marks[1].rect.center());
    // Named after the switch beside it (`topic={RELEASE_ALL}`).
    assert_eq!(marks[1].name, speech.explanation_of(speech.release_all()));
    let sheet = said(&window.in_sheet());
    assert!(sheet.contains(speech.needs_operate_release()), "{sheet}");
}

/// "hands everything over at once, as from every other place" (ADR-0244):
/// the switch, without an ellipsis, sends the call with no question over
/// the page.
#[test]
fn hands_everything_over_at_once_as_from_every_other_place() {
    let speech = speech();
    let mut window = a_page(&Windows::Says(the_facts()), true, |_| {});
    let _ = window.asked();
    window.press(Role::Button, speech.release_all());
    assert!(!window.state.focus.covered(), "no question first");
    let sent: Vec<&str> = window
        .asked()
        .iter()
        .map(|request| request.method)
        .collect();
    assert!(sent.contains(&"controls.release_all"), "{sent:?}");
}

/// "says that only the service knows, while nothing answers": no rows and
/// no switch.
#[test]
fn says_that_only_the_service_knows_while_nothing_answers() {
    let speech = speech();
    let window = a_page(&stopped(&json!({})), false, |_| {});
    let nodes = region(&window, speech.regulation());
    let text = said(&nodes);
    assert!(text.contains(speech.service_regulation_gone()), "{text}");
    assert!(!text.contains(&speech.profile().to_uppercase()), "{text}");
    assert_eq!(buttons(&nodes), Vec::<String>::new());
}

// What it last did.

/// "says that the buffer holds nothing about the service, where it holds
/// nothing".
#[test]
fn says_that_the_buffer_holds_nothing_about_the_service_where_it_holds_nothing() {
    let speech = speech();
    let window = a_page(&Windows::Says(the_facts()), true, |_| {});
    assert!(card(&window, speech.service_recent()).contains(speech.service_recent_none()));
}

/// "says that the list cannot be asked for without the service, and where
/// the log file is".
#[test]
fn says_that_the_list_cannot_be_asked_for_without_the_service_and_where_the_log_file_is() {
    let speech = speech();
    let window = a_page_with(
        &stopped(&json!({})),
        false,
        &the_build(),
        &Err(Failure::of(FailureCode::Unreachable)),
        |_| {},
    );
    let nodes = region(&window, speech.service_recent());
    assert!(said(&nodes).contains(speech.service_recent_offline()));
    assert!(nodes.iter().any(|node| node.name == FOLDER), "{nodes:#?}");
}

/// "names the default folder where the service has never said where it
/// writes".
#[test]
fn names_the_default_folder_where_the_service_has_never_said_where_it_writes() {
    let speech = speech();
    let window = a_page_with(
        &stopped(&json!({})),
        false,
        &the_build(),
        &Err(Failure::of(FailureCode::Unreachable)),
        |window| window.model.info = None,
    );
    let nodes = region(&window, speech.service_recent());
    assert!(
        nodes
            .iter()
            .any(|node| node.name == crate::logs::DEFAULT_LOG_FOLDER),
        "{nodes:#?}"
    );
}

/// "says that the button fetches the list once the connection is back, and
/// does not ask by itself".
#[test]
fn says_that_the_button_fetches_the_list_once_the_connection_is_back() {
    let speech = speech();
    let mut window = a_page_with(
        &stopped(&json!({})),
        false,
        &the_build(),
        &Err(Failure::of(FailureCode::Unreachable)),
        |_| {},
    );
    // The service comes back.
    let back = Opening::default().open().model;
    window.model.connected = true;
    window.model.status = back.status;
    window.model.connection = back.connection;
    window.run(2);
    answer_windows(&mut window, &Windows::Says(the_facts()), &the_build());
    window.run(2);
    assert!(card(&window, speech.service_recent()).contains(&speech.log_back(speech.refresh())));
    assert!(
        window
            .asked()
            .iter()
            .all(|request| request.method != "log.tail")
    );
}

/// "says the service's own failure as that".
#[test]
fn says_the_service_s_own_failure_as_that() {
    let speech = speech();
    let window = a_page_with(
        &Windows::Says(the_facts()),
        true,
        &the_build(),
        &Err(Failure::of(FailureCode::InternalError)),
        |_| {},
    );
    assert!(card(&window, speech.service_recent()).contains(speech.log_failed()));
}

/// "leads to the events page, which has everything that happened".
#[test]
fn leads_to_the_events_page_which_has_everything_that_happened() {
    let speech = speech();
    let mut window = a_page(&Windows::Says(the_facts()), true, |_| {});
    window.press(Role::Button, speech.open_events());
    assert_eq!(window.state.route.page(), Page::Events);
}

// The card "Logs".

/// The level's list.
fn level(window: &Window) -> Widget {
    window.find(Role::ComboBox, speech().log_level())
}

/// The application log's list.
fn event_log(window: &Window) -> Widget {
    window.find(Role::ComboBox, speech().event_log())
}

/// The level's button: the first shield of the card.
fn apply_level(window: &Window) -> Widget {
    region(window, speech().service_logging())
        .into_iter()
        .find(|node| node.role == Role::Button && node.name == speech().apply_elevated())
        .unwrap_or_else(|| panic!("the level's button"))
}

/// "names in the receipt what went to Windows, not what the list says
/// after": the list is locked while the prompt is up, so nothing else can
/// be picked meanwhile, and the receipt names the level that went.
#[test]
fn names_in_the_receipt_what_went_to_windows_not_what_the_list_says_after() {
    let speech = speech();
    let mut window = a_page(&Windows::Says(the_facts()), true, |_| {});
    pick(
        &mut window,
        speech.log_level(),
        speech.log_level_name(LogLevel::Debug),
    );
    let at = apply_level(&window).rect.center();
    window.press_at(at);
    let errands = window.errands();
    assert_eq!(
        errands
            .iter()
            .map(|(errand, _)| errand.clone())
            .collect::<Vec<_>>(),
        [Errand::LogLevel(LogLevel::Debug)]
    );
    assert!(level(&window).disabled);
    window.press(Role::ComboBox, speech.log_level());
    assert!(
        window
            .try_find(Role::ListBoxOption, speech.log_level_name(LogLevel::Error))
            .is_none()
    );
    window.answer(errands[0].1, &Ok(Value::Null));
    let receipts: Vec<String> = window
        .state
        .toasts
        .receipts()
        .map(|toast| toast.title.clone())
        .collect();
    assert_eq!(receipts, [speech.log_level_changed(LogLevel::Debug)]);
}

/// "says it is waiting for Windows while the prompt is up", and the list
/// is locked meanwhile.
#[test]
fn says_it_is_waiting_for_windows_while_the_prompt_is_up() {
    let speech = speech();
    let mut window = a_page(&Windows::Says(the_facts()), true, |_| {});
    pick(
        &mut window,
        speech.log_level(),
        speech.log_level_name(LogLevel::Debug),
    );
    let at = apply_level(&window).rect.center();
    window.press_at(at);
    assert_eq!(window.errands().len(), 1);
    let nodes = region(&window, speech.service_logging());
    assert!(
        nodes
            .iter()
            .any(|node| node.role == Role::Button && node.name == speech.waiting_for_windows()),
        "{nodes:#?}"
    );
    assert!(level(&window).disabled);
}

/// The button that cannot be pressed keeps the keyboard, and says that it
/// refuses.
#[test]
fn refuses_and_keeps_the_keyboard() {
    let speech = speech();
    let mut window = a_page(&Windows::Says(the_facts()), false, |_| {});
    let shield = egui::Id::NULL
        .with("service")
        .with("logging")
        .with("apply level");
    window
        .ctx()
        .memory_mut(|memory| memory.request_focus(shield));
    window.run(2);
    let focused = window
        .focused()
        .unwrap_or_else(|| panic!("the keyboard somewhere"));
    assert_eq!(focused.name, speech.apply_elevated());
    assert!(focused.disabled);
    window.key(egui::Key::Enter);
    assert!(
        !window
            .errands()
            .iter()
            .any(|(errand, _)| matches!(errand, Errand::LogLevel(_)))
    );
    assert_eq!(window.ctx().memory(egui::Memory::focused), Some(shield));
}

/// "shows the stored level while nobody has picked one".
#[test]
fn shows_the_stored_level_while_nobody_has_picked_one() {
    let speech = speech();
    let window = a_page(&Windows::Says(the_facts()), true, |window| {
        with_general(window, |general| general.log_level = Some(LogLevel::Debug));
    });
    assert_eq!(
        level(&window).value.as_deref(),
        Some(speech.log_level_name(LogLevel::Debug))
    );
}

/// "shows no level at all while the stored one is unknown", and "shows no
/// setting at all while the application log's is unknown": nothing in
/// either box, both locked.
#[test]
fn shows_no_level_and_no_setting_at_all_while_the_stored_ones_are_unknown() {
    let window = a_page(&Windows::Says(the_facts()), true, |window| {
        window.model.profiles = None;
    });
    for list in [level(&window), event_log(&window)] {
        assert_eq!(list.value.clone().unwrap_or_default(), "", "{list:?}");
        assert!(list.disabled, "{list:?}");
    }
}

/// "shows the stored setting of the application log once it is known".
#[test]
fn shows_the_stored_setting_of_the_application_log_once_it_is_known() {
    let speech = speech();
    for on in [true, false] {
        let window = a_page(&Windows::Says(the_facts()), true, |window| {
            with_general(window, |general| general.event_log = on);
        });
        let shown = event_log(&window).value.unwrap_or_default();
        assert!(
            shown.starts_with(speech.event_log_name(on)),
            "{on}: {shown}"
        );
    }
}

/// "shows a pick over the stored level".
#[test]
fn shows_a_pick_over_the_stored_level() {
    let speech = speech();
    let mut window = a_page(&Windows::Says(the_facts()), true, |_| {});
    pick(
        &mut window,
        speech.log_level(),
        speech.log_level_name(LogLevel::Info),
    );
    assert_eq!(
        level(&window).value.as_deref(),
        Some(speech.log_level_name(LogLevel::Info))
    );
}

/// "is the card \"Logs\", with the two settings and nothing that stops the
/// service".
#[test]
fn is_the_card_logs_with_the_two_settings_and_nothing_that_stops_the_service() {
    let speech = speech();
    let window = a_page(&Windows::Says(the_facts()), true, |_| {});
    assert_eq!(speech.service_logging(), "Logs");
    let nodes = region(&window, speech.service_logging());
    assert_eq!(nodes[0].role, Role::Heading);
    assert_eq!(nodes[0].name, speech.service_logging());
    assert_eq!(
        nodes
            .iter()
            .filter(|node| node.role == Role::ComboBox)
            .count(),
        2
    );
    assert!(!buttons(&nodes).contains(&speech.service_stop_button().to_owned()));
}

/// "does not print under each row that Windows will ask, and names the
/// page's sentence at both buttons", and "names the page's sentence and the
/// refusal at a button that cannot be pressed".
#[test]
fn names_the_page_s_sentence_at_both_buttons_and_the_refusal_where_one_cannot_be_pressed() {
    let speech = speech();
    let window = a_page(&Windows::Says(the_facts()), true, |_| {});
    let nodes = region(&window, speech.service_logging());
    assert!(!said(&nodes).contains(speech.elevation_why()));
    let shields: Vec<&Widget> = nodes
        .iter()
        .filter(|node| node.role == Role::Button && node.name == speech.apply_elevated())
        .collect();
    assert_eq!(shields.len(), 2);
    for shield in shields {
        assert!(
            shield
                .description
                .as_deref()
                .is_some_and(|said| said.contains(speech.elevation_why())),
            "{shield:?}"
        );
    }
    let window = a_page(&Windows::Says(the_facts()), false, |_| {});
    let refused = apply_level(&window);
    let described = refused.description.unwrap_or_default();
    assert!(described.contains(speech.elevation_why()), "{described}");
    assert!(
        described.contains(speech.setting_needs_service()),
        "{described}"
    );
}

/// "says where the files are, and copies the folder".
#[test]
fn says_where_the_files_are_and_copies_the_folder() {
    let speech = speech();
    let mut window = a_page(&Windows::Says(the_facts()), true, |_| {});
    let nodes = region(&window, speech.service_logging());
    assert!(said(&nodes).contains(&speech.log_files_in(FOLDER)));
    assert_eq!(nodes.iter().filter(|node| node.name == FOLDER).count(), 1);
    let copy = nodes
        .iter()
        .find(|node| node.role == Role::Button && node.name == speech.info_copy_path())
        .unwrap_or_else(|| panic!("the copy button"))
        .rect
        .center();
    window.press_at(copy);
    assert_eq!(window.take_copied(), [FOLDER]);
    assert!(
        window
            .state
            .toasts
            .receipts()
            .any(|toast| toast.title == speech.log_copied())
    );
}

/// "offers the default folder where the service has never said".
#[test]
fn offers_the_default_folder_where_the_service_has_never_said() {
    let speech = speech();
    let window = a_page(&Windows::Says(the_facts()), true, |window| {
        window.model.info = None;
    });
    let nodes = region(&window, speech.service_logging());
    let text = said(&nodes);
    assert!(text.contains(speech.connection_log_default()), "{text}");
    assert!(text.contains(crate::logs::DEFAULT_LOG_FOLDER), "{text}");
    assert!(buttons(&nodes).contains(&speech.info_copy_path().to_owned()));
}

/// "names no folder where the service said it writes no file, and says
/// that instead".
#[test]
fn names_no_folder_where_the_service_said_it_writes_no_file() {
    let speech = speech();
    let window = a_page(&Windows::Says(the_facts()), true, |window| {
        if let Some(info) = window.model.info.as_mut() {
            info.logging.directory = None;
        }
    });
    let nodes = region(&window, speech.service_logging());
    let text = said(&nodes);
    assert!(text.contains(speech.log_no_file()), "{text}");
    assert!(!text.contains(crate::logs::DEFAULT_LOG_FOLDER), "{text}");
    assert!(!buttons(&nodes).contains(&speech.info_copy_path().to_owned()));
}

/// "leads to the log's page".
#[test]
fn leads_to_the_log_s_page() {
    let speech = speech();
    let mut window = a_page(&Windows::Says(the_facts()), true, |_| {});
    window.press(Role::Button, speech.log_strip_to_page());
    assert_eq!(window.state.route.page(), Page::Logs);
}

/// "offers no strip where the window offers none": a window too narrow for
/// the strip has the way to the page as the foot's one button.
#[test]
fn offers_no_strip_where_the_window_offers_none() {
    let speech = speech();
    let mut window = a_page(&Windows::Says(the_facts()), true, |_| {});
    assert!(window.state.strip.offered(Page::Service));
    let ways = |window: &Window| -> Vec<String> {
        buttons(&region(window, speech.service_logging()))
            .into_iter()
            .filter(|name| {
                [
                    speech.log_strip_to_page(),
                    speech.log_strip_show(),
                    speech.log_strip_hide(),
                ]
                .contains(&name.as_str())
            })
            .collect()
    };
    assert_eq!(ways(&window).len(), 2);
    window.resize(560.0, 1800.0);
    assert!(!window.state.strip.offered(Page::Service));
    assert_eq!(ways(&window), [speech.log_strip_to_page()]);
}

/// The page pressed through on the tests' window, at the size the window
/// opens in, with Windows answered by the made-up Windows (`errand_at`) and
/// not by the case. A stop, a start, a restart and a start type set at the
/// made-up Windows are the made-up service switched as they leave it
/// (`Window::readdress`): stopped is the outage of `--mock-scenario=offline`,
/// disabled `--mock-service=disabled`. Nothing reaches the real service.
mod pressed {
    use std::time::Instant;

    use egui::Key;
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    use super::{band, buttons, said, speech};
    use crate::bridge::FailureCode;
    use crate::mock::address::{Address, Scenario, ServiceWord};
    use crate::requests::Errand;
    use crate::service::ServiceStartType;
    use crate::shell::route::Page;
    use crate::testing::{Opening, Widget, Window};

    const WAITING: &str = "Wartet auf Windows …";
    const CONNECTING: &str = "Dienst läuft – verbindet …";
    const STOPPED: &str = "Der Dienst läuft nicht.";
    const BIOS: &str = "Das BIOS steuert alle Lüfter – HardwareCockpit regelt und überwacht nicht.";
    const GONE: &str = "Der Dienst läuft nicht oder ist nicht erreichbar.";
    const START_DISABLED: &str =
        "Starten lässt er sich von hier nicht: Sein Starttyp ist „Deaktiviert“";
    const STOP_ROW: &str = "Dienst beenden …";
    const RESTART_ROW: &str = "Dienst neu starten …";
    const START: &str = "Dienst starten";

    /// The page of the made-up service switched as `address` says, once the
    /// made-up Windows has answered what the page asked as it opened - in a
    /// window tall enough for its four cards under the connection panel, as
    /// the cases above have it: a card scrolled out of the window is no
    /// region a screen reader is told of here.
    fn a_page(address: Address) -> Window {
        let mut window = Opening::default()
            .address(address)
            .page("system/service")
            .size(1240.0, 1800.0)
            .open();
        window.answer_from_mock();
        window
    }

    fn stopped(service: ServiceWord) -> Address {
        Address {
            scenario: Scenario::Offline,
            service,
            ..Address::PLAIN
        }
    }

    /// What the band offers, by its buttons' names (`offered`).
    fn offered(window: &Window) -> Vec<String> {
        buttons(&band(window))
    }

    /// What the band says.
    fn band_said(window: &Window) -> String {
        said(&band(window))
    }

    /// The panel's alert over the page, if it stands.
    fn panel(window: &Window) -> bool {
        window
            .find_all(Role::Alert)
            .iter()
            .any(|alert| alert.name.contains(GONE))
    }

    /// The band's button of this name.
    fn in_band(window: &Window, name: &str) -> Option<Widget> {
        band(window)
            .into_iter()
            .find(|node| node.role == Role::Button && node.name == name)
    }

    /// The errands to Windows answered by the made-up Windows since the
    /// last ask, each as it is written.
    fn answered(window: &mut Window) -> Vec<String> {
        window.answer_from_mock()
    }

    /// The question of this heading answered yes, by its button.
    fn confirm(window: &mut Window, heading: &str, answer: &str) {
        let at = window
            .under(Role::AlertDialog, heading)
            .into_iter()
            .find(|node| node.role == Role::Button && node.name == answer)
            .unwrap_or_else(|| panic!("{answer:?} in {heading:?}: {:#?}", window.spoken()))
            .rect
            .center();
        window.press_at(at);
    }

    /// The service stopped from the band, as the made-up Windows stops it.
    fn stop_from_the_band(window: &mut Window, gone: Address) {
        window.press(Role::Button, STOP_ROW);
        window.run(2);
        confirm(window, "Dienst beenden?", "Dienst beenden");
        window.readdress(gone);
        let errands = answered(window);
        assert!(errands.iter().any(|errand| errand == "Stop"), "{errands:?}");
        window.run(3);
        window.answer_from_mock();
        window.run(2);
        assert_eq!(window.try_find(Role::AlertDialog, "Dienst beenden?"), None);
    }

    /// "the strip's button on the page opens the strip under it, and closes
    /// it again": the button says whether it is open, and the strip's region
    /// comes and goes with it.
    #[test]
    fn the_strip_s_button_on_the_page_opens_the_strip_and_closes_it_again() {
        let speech = speech();
        let mut window = a_page(Address::PLAIN);
        let show = window.find(Role::Button, speech.log_strip_show());
        assert_eq!(show.expanded, Some(false));
        window.press(Role::Button, speech.log_strip_show());
        window.answer_from_mock();
        window.run(2);
        assert!(window.try_find(Role::Region, "Protokollleiste").is_some());
        let hide = window.find(Role::Button, speech.log_strip_hide());
        assert_eq!(hide.expanded, Some(true));
        // It points at the strip it opened.
        assert_eq!(
            window.controlled(speech.log_strip_hide()),
            [(Role::Region, "Protokollleiste".to_owned())]
        );
        window.press(Role::Button, speech.log_strip_hide());
        window.run(2);
        assert_eq!(window.try_find(Role::Region, "Protokollleiste"), None);
    }

    /// "stopping from the page changes the band, and its own start button
    /// brings the service back": the band says that it does not run and
    /// who has the fans, offers the start alone, the process is gone and
    /// the panel stands over the page; the page's start pressed with Enter
    /// waits with the panel's and keeps the keyboard, says that the service
    /// runs and the window connects on its way, and the band offers the
    /// restart and the stop again - one stop and one start sent.
    #[test]
    fn stopping_from_the_page_changes_the_band_and_its_own_start_brings_it_back() {
        let mut window = a_page(Address::PLAIN);
        let regulating = band_said(&window);
        assert!(regulating.contains("Der Dienst läuft seit"), "{regulating}");
        stop_from_the_band(&mut window, stopped(ServiceWord::Ok));
        assert!(
            band_said(&window).contains(STOPPED),
            "{}",
            band_said(&window)
        );
        assert!(band_said(&window).contains(BIOS), "{}", band_said(&window));
        assert_eq!(offered(&window), [START]);
        assert!(!window.texts().iter().any(|text| text.starts_with("PID ")));
        assert!(panel(&window));
        // The page's own, of the two of that name: the one in the band.
        let own = in_band(&window, START).map_or(egui::Rect::NOTHING, |button| button.rect);
        window
            .query_all_by_role_and_label(Role::Button, START)
            .find(|node| (node.rect().center() - own.center()).length() < 1.0)
            .unwrap_or_else(|| panic!("the band's start"))
            .focus();
        window.step();
        window.key(Key::Enter);
        let waiting = in_band(&window, WAITING).unwrap_or_else(|| panic!("the page waits"));
        assert!(waiting.focused, "{:?}", window.focused());
        let both = window
            .find_all(Role::Button)
            .into_iter()
            .filter(|button| button.name == WAITING)
            .count();
        assert_eq!(both, 2);
        assert!(window.answer_start(Ok(()), Instant::now()));
        assert!(in_band(&window, CONNECTING).is_some());
        window.readdress(Address::PLAIN);
        window.answer_from_mock();
        window.run(2);
        assert!(!panel(&window));
        assert!(band_said(&window).contains("Der Dienst läuft seit"));
        assert_eq!(offered(&window), [RESTART_ROW, STOP_ROW]);
        assert!(window.texts().iter().any(|text| text.starts_with("PID ")));
        assert!(!window.state.starting.take_wanted());
    }

    /// "restarting asks first, waits for the service to answer again, and
    /// shows a new process": the safe answer has the keyboard and the
    /// question says what the moment in between means; answered no, nothing
    /// is sent and the keyboard is back on the button; answered yes, it
    /// waits for Windows, then for the window to connect, and closes once
    /// the service is back - one restart, and no stop or start of its own.
    #[test]
    fn restarting_asks_first_and_waits_for_the_service_to_answer_again() {
        let mut window = a_page(Address::PLAIN);
        window
            .get_by_role_and_label(Role::Button, RESTART_ROW)
            .focus();
        window.step();
        window.key(Key::Enter);
        window.run(2);
        assert_eq!(
            window.focused().map(|on| on.name),
            Some("Abbrechen".to_owned())
        );
        let painted = window.texts().join(" ");
        for begins in [
            "Der Dienst wird beendet und gleich wieder gestartet.",
            "Danach regelt er wieder nach dem aktiven Profil",
            "Windows fragt dafür nach Administratorrechten.",
        ] {
            assert!(painted.contains(begins), "{begins} in {painted}");
        }
        assert_eq!(answered(&mut window), Vec::<String>::new());
        window.key(Key::Escape);
        window.run(2);
        assert_eq!(
            window.try_find(Role::AlertDialog, "Dienst neu starten?"),
            None
        );
        assert_eq!(
            window.focused().map(|on| on.name),
            Some(RESTART_ROW.to_owned())
        );
        window.key(Key::Enter);
        window.run(2);
        confirm(&mut window, "Dienst neu starten?", "Dienst neu starten");
        let waits = |window: &Window, name: &str| {
            window
                .under(Role::AlertDialog, "Dienst neu starten?")
                .iter()
                .any(|node| node.role == Role::Button && node.name == name)
        };
        assert!(waits(&window, WAITING));
        window.readdress(stopped(ServiceWord::Ok));
        let errands = answered(&mut window);
        assert_eq!(
            errands.iter().filter(|errand| *errand == "Restart").count(),
            1,
            "{errands:?}"
        );
        assert!(!errands.iter().any(|errand| errand == "Stop"));
        window.run(2);
        assert!(waits(&window, CONNECTING), "{:#?}", window.spoken());
        window.readdress(Address::PLAIN);
        window.answer_from_mock();
        window.run(3);
        assert_eq!(
            window.try_find(Role::AlertDialog, "Dienst neu starten?"),
            None
        );
        assert!(!panel(&window));
        assert!(band_said(&window).contains("Der Dienst läuft seit"));
        assert!(window.texts().iter().any(|text| text.starts_with("PID ")));
        assert!(!window.state.starting.take_wanted());
    }

    /// "\"Deaktiviert\" asks first, and while it holds the page offers no
    /// start and says how to undo it": the question says what a disabled
    /// service means and nothing is set until it is answered yes; stopped
    /// then, the band says why it offers no start, and the way back - the
    /// start type set again while the service is stopped - brings the
    /// start back.
    #[test]
    fn disabled_asks_first_and_while_it_holds_the_page_offers_no_start() {
        let speech = speech();
        let mut window = a_page(Address::PLAIN);
        let list = speech.start_type();
        window.press(Role::ComboBox, list);
        window.press(Role::ListBoxOption, "Deaktiviert");
        window.run(2);
        let heading = "Starttyp auf „Deaktiviert“ stellen?";
        assert!(window.try_find(Role::AlertDialog, heading).is_some());
        let painted = window.texts().join(" ");
        assert!(
            painted.contains("Ein deaktivierter Dienst startet nicht mehr"),
            "{painted}"
        );
        assert_eq!(
            window.find(Role::ComboBox, list).value.as_deref(),
            Some("Automatisch")
        );
        confirm(&mut window, heading, "Abbrechen");
        window.run(2);
        assert_eq!(window.try_find(Role::AlertDialog, heading), None);
        assert_eq!(answered(&mut window), Vec::<String>::new());
        window.press(Role::ComboBox, list);
        window.press(Role::ListBoxOption, "Deaktiviert");
        window.run(2);
        confirm(&mut window, heading, "Deaktivieren");
        let set = window.errands();
        assert_eq!(set.len(), 1, "{set:?}");
        assert_eq!(set[0].0, Errand::StartType(ServiceStartType::Disabled));
        window.answer(set[0].1, &Ok(serde_json::Value::Null));
        window.readdress(Address {
            service: ServiceWord::Disabled,
            ..Address::PLAIN
        });
        window.answer_from_mock();
        window.run(3);
        assert_eq!(window.try_find(Role::AlertDialog, heading), None);
        assert_eq!(
            window.find(Role::ComboBox, list).value.as_deref(),
            Some("Deaktiviert")
        );
        assert_eq!(offered(&window), [RESTART_ROW, STOP_ROW]);
        stop_from_the_band(&mut window, stopped(ServiceWord::Disabled));
        assert!(band_said(&window).contains(STOPPED));
        assert!(
            band_said(&window).contains(START_DISABLED),
            "{}",
            band_said(&window)
        );
        assert_eq!(offered(&window), Vec::<String>::new());
        assert!(!window.find(Role::ComboBox, list).disabled);
        window.press(Role::ComboBox, list);
        window.press(Role::ListBoxOption, "Automatisch");
        window.run(1);
        window.readdress(stopped(ServiceWord::Ok));
        window.answer_from_mock();
        window.run(3);
        assert!(!band_said(&window).contains(START_DISABLED));
        assert_eq!(offered(&window), [START]);
    }

    /// "`--mock-service=disabled`: a start pressed in the panel fails, and the page
    /// had said why": the panel offers its start on the strength of the
    /// pipe alone, Windows refuses, the panel says it cannot tell why and
    /// the page under it says why, once, with no region of its own.
    #[test]
    fn a_disabled_service_s_start_in_the_panel_fails_and_the_page_had_said_why() {
        let speech = speech();
        let mut window = a_page(Address {
            service: ServiceWord::Disabled,
            ..Address::PLAIN
        });
        assert_eq!(
            window
                .find(Role::ComboBox, speech.start_type())
                .value
                .as_deref(),
            Some("Deaktiviert")
        );
        stop_from_the_band(&mut window, stopped(ServiceWord::Disabled));
        assert!(band_said(&window).contains(START_DISABLED));
        let start = window
            .find_all(Role::Button)
            .into_iter()
            .find(|button| button.name == START)
            .unwrap_or_else(|| panic!("the panel's start"));
        window.press_at(start.rect.center());
        window.answer_start(Err(FailureCode::ElevatedFailed), Instant::now());
        let statuses: Vec<String> = window
            .find_all(Role::Status)
            .into_iter()
            .map(|status| status.name)
            .filter(|said| !said.is_empty())
            .collect();
        assert!(
            statuses
                .iter()
                .any(|said| said.starts_with("Der Dienst ließ sich nicht starten.")),
            "{statuses:?}"
        );
        assert!(band_said(&window).contains(START_DISABLED));
        assert!(band(&window).iter().all(|node| node.role != Role::Status));
    }

    /// "the side bar lists the service first under System, and the palette
    /// finds the page": five words find its row under the group's name, and
    /// Enter leads there, the side bar marking it as the page on screen.
    #[test]
    fn the_side_bar_lists_the_service_first_and_the_palette_finds_the_page() {
        let mut window = Opening::default().open();
        let system: Vec<String> = window
            .under(Role::List, "System")
            .into_iter()
            .filter(|node| node.role == Role::Link)
            .map(|node| node.name)
            .collect();
        assert_eq!(system, ["Dienst", "Protokoll", "Einstellungen", "Info"]);
        for word in [
            "Dienst",
            "Service",
            "Starttyp",
            "Autostart",
            "Protokollstufe",
        ] {
            window.ctrl(Key::K);
            window.type_text(word);
            let rows: Vec<String> = window
                .find_all(Role::ListBoxOption)
                .into_iter()
                .map(|row| row.name)
                .collect();
            assert!(
                rows.iter()
                    .any(|row| row.contains("Dienst") && row.contains("System")),
                "{word}: {rows:?}"
            );
            window.key(Key::Escape);
            window.run(1);
            assert!(!window.state.command_palette.open);
        }
        window.ctrl(Key::K);
        window.type_text("Dienst");
        window.key(Key::Enter);
        window.run(2);
        assert_eq!(window.state.route.page(), Page::Service);
        assert!(window.find(Role::Link, "Dienst").current);
    }
}
