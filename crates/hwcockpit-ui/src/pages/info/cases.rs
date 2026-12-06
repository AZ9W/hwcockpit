// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The info page's cases that ask the drawn page, on the tests' window
//! against the made-up
//! service: the seven cards under the band, the band without a service, the
//! list's heads and rows, the files, the Windows and the licences cards, and
//! the card about the connection to the service with what stands behind its
//! marks.
//!
//! A card is read as a screen reader is told it, the region its heading
//! names; a sentence wrapped over lines is its
//! lines with a space between. The caps of a field's label are painted in
//! capitals and read so. The sentence behind a mark is read out of the sheet
//! the mark opens.

use egui::Key;
use egui::accesskit::Role;

use super::link::RIGHTS;
use super::places;
use crate::testing::{Opening, Widget, Window, is_mark};
use crate::words::Speech;
use crate::words::locale::Locale;

fn speech() -> Speech {
    Speech::new(Locale::restore(Some("de"), None, crate::testing::DISPLAY))
}

/// The pipe as the card names it.
const PIPE: &str = r"\\.\pipe\hwcockpit";

/// The info page, tall enough for every card, the window's questions
/// answered by the made-up host.
fn an_info_page() -> Window {
    let mut window = Opening::default()
        .page("system/info")
        .size(1240.0, 2000.0)
        .open();
    let _ = window.answer_from_mock();
    window
}

/// The page without a service: nothing answers, and what the service said
/// before the outage is still held where `info` is kept.
fn gone(window: &mut Window, info_kept: bool) {
    window.model.connected = false;
    if !info_kept {
        window.model.info = None;
    }
    window.run(2);
}

/// What a card holds, as it is read.
fn card(window: &Window, name: &str) -> Vec<Widget> {
    let nodes = window.under(Role::Region, name);
    assert!(
        !nodes.is_empty(),
        "no card {name:?} in {:#?}",
        window.spoken()
    );
    nodes
}

/// Everything a card's nodes say, one space between them.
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
        .filter(|node| matches!(node.role, Role::Button | Role::Link))
        .map(|node| node.name.clone())
        .collect()
}

/// Whether `names` stand among `nodes` in this order, each a label.
fn in_order(nodes: &[Widget], names: &[String]) -> bool {
    let mut from = 0;
    for name in names {
        match nodes[from..]
            .iter()
            .position(|node| node.role == Role::Label && node.name == *name)
        {
            Some(at) => from += at + 1,
            None => return false,
        }
    }
    true
}

/// What the open sheet of a mark says, its lines joined.
fn sheet(window: &Window) -> String {
    said(&window.in_sheet())
}

/// The mark that stands next after the label `name` on the card, named
/// after it whether the label is painted in
/// capitals or not, pressed; says what its sheet says, and closes it again.
fn explained(window: &mut Window, card_name: &str, name: &str) -> String {
    let speech = speech();
    let nodes = card(window, card_name);
    let after = nodes
        .iter()
        .position(|node| node.name == name)
        .unwrap_or_else(|| panic!("no {name:?} on {card_name:?}: {nodes:#?}"));
    let mark = nodes[after..]
        .iter()
        .find(|node| {
            node.role == Role::Button
                && node.name.to_lowercase() == speech.explanation_of(name).to_lowercase()
        })
        .unwrap_or_else(|| panic!("no mark after {name:?}"))
        .rect
        .center();
    window.press_at(mark);
    let says = sheet(window);
    window.key(Key::Escape);
    window.run(2);
    says
}

/// "shows everything at once: seven cards under the band, and no tab to hide
/// one behind": the cards' headings in their order - what the emergency
/// rules watch (NF-014), then the notice of what HardwareCockpit can do to the
/// hardware, to be read again (ADR-0286), before the licences -, each of the
/// second level, and no tab.
#[test]
fn shows_everything_at_once_seven_cards_under_the_band_and_no_tab_to_hide_one_behind() {
    let speech = speech();
    let window = an_info_page();
    let main = window.under(Role::Main, "");
    let headings: Vec<(String, Option<usize>)> = main
        .iter()
        .filter(|node| node.role == Role::Heading && node.level == Some(2))
        .map(|node| (node.name.clone(), node.level))
        .collect();
    assert_eq!(
        headings,
        [
            speech.info_parts(),
            speech.info_api(),
            speech.info_places(),
            speech.info_windows(),
            speech.watched_title(),
            speech.info_notice(),
            speech.info_licences(),
        ]
        .map(|name| (name.to_owned(), Some(2)))
    );
    assert!(
        main.iter()
            .all(|node| !matches!(node.role, Role::Tab | Role::TabList | Role::TabPanel)),
        "{main:#?}"
    );
}

/// "says what HardwareCockpit is and that it sends nothing, with no service behind
/// it": the band, a region named by its top heading, says both without a service.
#[test]
fn says_what_hwcockpit_is_and_that_it_sends_nothing_with_no_service_behind_it() {
    let speech = speech();
    let mut window = an_info_page();
    gone(&mut window, false);
    let band = said(&card(&window, "HardwareCockpit"));
    assert!(band.contains("HardwareCockpit"), "{band}");
    assert!(band.contains(speech.info_lede()), "{band}");
    assert!(band.contains(speech.info_privacy()), "{band}");
    // Nothing about an update check: NF-010 allows none before 1.0 and
    // leaves open whether one comes after it.
    assert!(!speech.info_privacy().contains("Update"));
}

/// "names the window's version and commit in the head band": the made-up
/// build of the window.
#[test]
fn names_the_window_s_version_and_commit_in_the_head_band() {
    let window = an_info_page();
    let band = said(&card(&window, "HardwareCockpit"));
    assert!(band.contains("0.1.0, Commit abc1234"), "{band}");
}

/// "is a table of six columns, each row named by its component": the six
/// heads in their order, painted in capitals, and the rows by their
/// component - with the configuration's schema after them, which the
/// made-up window holds. The heads are read inside the table's column
/// heads, named by their words.
#[test]
fn is_a_table_of_six_columns_each_row_named_by_its_component() {
    let speech = speech();
    let window = an_info_page();
    let list = card(&window, speech.info_parts());
    let heads: Vec<String> = [
        speech.info_part(),
        speech.info_version(),
        speech.info_commit(),
        speech.info_committed(),
        speech.info_memory(),
        speech.info_check(),
    ]
    .iter()
    .map(|head| head.to_uppercase())
    .collect();
    let caps: Vec<String> = list
        .iter()
        .filter(|node| {
            node.role == Role::Label
                && node.name.chars().any(char::is_alphabetic)
                && node.name == node.name.to_uppercase()
        })
        .map(|node| node.name.clone())
        .collect();
    assert_eq!(caps, heads, "{list:#?}");
    let rows: Vec<String> = [
        speech.info_window().to_owned(),
        speech.info_service().to_owned(),
        speech.info_cli().to_owned(),
        speech.info_protocol().to_owned(),
        speech.info_driver_row().to_owned(),
        speech.info_module("IntelMSR"),
        speech.info_schema().to_owned(),
    ]
    .to_vec();
    assert!(in_order(&list, &rows), "{list:#?}");
    // The table to a screen reader: named by the
    // card's heading, its six heads named by their words, each row headed
    // by its component.
    let table = window.under(Role::Table, speech.info_parts());
    let of = |role: Role| -> Vec<String> {
        table
            .iter()
            .filter(|node| node.role == role)
            .map(|node| node.name.clone())
            .collect()
    };
    assert_eq!(
        of(Role::ColumnHeader),
        [
            speech.info_part(),
            speech.info_version(),
            speech.info_commit(),
            speech.info_committed(),
            speech.info_memory(),
            speech.info_check(),
        ],
        "{table:#?}"
    );
    assert_eq!(of(Role::RowHeader), rows, "{table:#?}");
    assert_eq!(of(Role::Row).len(), rows.len() + 1, "{table:#?}");
}

/// "names every path as text, with the sentence about why there is no
/// button that opens one": the three rows of this machine with their copy
/// buttons, and the documentation's address as a link with a button that
/// copies it (ADR-0297), the card's only controls.
#[test]
fn names_every_path_as_text_with_the_sentence_about_why_there_is_no_button_that_opens_one() {
    let speech = speech();
    let window = an_info_page();
    let places = card(&window, speech.info_places());
    for (label, path) in [
        (
            speech.info_config_file(),
            r"%ProgramData%\HardwareCockpit\config.json",
        ),
        (
            speech.info_log_folder(),
            r"C:\ProgramData\HardwareCockpit\logs",
        ),
        (speech.info_ui_file(), r"%AppData%\HardwareCockpit\ui.json"),
    ] {
        assert!(
            places.iter().any(|node| node.name == label.to_uppercase()),
            "{label}"
        );
        assert!(places.iter().any(|node| node.name == path), "{path}");
    }
    let docs = speech.info_docs().to_uppercase();
    assert!(places.iter().any(|node| node.name == docs), "{docs}");
    let text = said(&places);
    assert!(text.contains(speech.info_places_why()), "{text}");
    assert!(text.contains(speech.info_docs_online()), "{text}");
    let copy = speech.info_copy_path().to_owned();
    assert_eq!(
        buttons(&places),
        [
            copy.clone(),
            copy.clone(),
            copy,
            places::DOCS_SHOWN.to_owned(),
            speech.info_copy_address().to_owned()
        ]
    );
}

/// "opens the documentation in the browser on a press of its address, and
/// copies the whole address from its button" (ADR-0297).
#[test]
fn opens_the_documentation_in_the_browser_and_copies_its_address() {
    let speech = speech();
    let mut window = an_info_page();
    window.press(Role::Link, places::DOCS_SHOWN);
    assert_eq!(window.take_opened(), [places::DOCS_ADDRESS]);
    window.press(Role::Button, speech.info_copy_address());
    assert_eq!(window.take_copied(), [places::DOCS_ADDRESS]);
}

/// "offers the log folder only once there is one".
#[test]
fn offers_the_log_folder_only_once_there_is_one() {
    let speech = speech();
    let mut window = an_info_page();
    let folder = |window: &mut Window, directory: Option<&str>| {
        if let Some(info) = window.model.info.as_mut() {
            info.logging.directory = directory.map(str::to_owned);
        }
        window.run(2);
        said(&card(window, speech.info_places()))
    };
    let label = speech.info_log_folder().to_uppercase();
    assert!(!folder(&mut window, None).contains(&label));
    assert!(folder(&mut window, Some("C:/ProgramData/HardwareCockpit/logs")).contains(&label));
}

/// NF-014 on the info page: a card names what the emergency rules watch on
/// the made-up machine - each part with the temperature its rule takes hold
/// at -, what a rule does and what no rule watches; and while the service is
/// gone, only that it is not connected. The card reader, whose medium can
/// be taken out, has no rule and no line (decided on 2026-11-21).
#[test]
fn names_what_the_emergency_rules_watch_and_what_not() {
    let speech = speech();
    let mut window = an_info_page();
    let watched = said(&card(&window, speech.watched_title()));
    for expected in [
        speech.watched_lede(),
        crate::watched::said(crate::watched::Guard::Rule(105.0), &*speech).as_str(),
        "NVIDIA GEFORCE GTX 1660 SUPER",
        crate::watched::said(crate::watched::Guard::Rule(85.0), &*speech).as_str(),
        "WDC WD30EFRX-68EUZN0",
        crate::watched::said(crate::watched::Guard::Rule(55.0), &*speech).as_str(),
        speech.watched_foot(),
    ] {
        assert!(watched.contains(expected), "{expected:?} in {watched}");
    }
    for absent in ["GENERIC STORAGE DEVICE", speech.watched_no_reading()] {
        assert!(!watched.contains(absent), "{absent:?} in {watched}");
    }

    gone(&mut window, true);
    let watched = said(&card(&window, speech.watched_title()));
    assert!(watched.contains(speech.info_not_connected()), "{watched}");
    assert!(!watched.contains("Notfallregel ab"), "{watched}");
}

/// "says that the service names no Windows where it names none, with no
/// rows and no button".
#[test]
fn says_that_the_service_names_no_windows_where_it_names_none_with_no_rows_and_no_button() {
    let speech = speech();
    let mut window = an_info_page();
    if let Some(info) = window.model.info.as_mut() {
        info.windows = None;
    }
    window.run(2);
    let windows = card(&window, speech.info_windows());
    assert!(said(&windows).contains(speech.info_windows_none()));
    assert!(
        !said(&windows).contains(&speech.info_windows_version().to_uppercase()),
        "{windows:#?}"
    );
    assert_eq!(buttons(&windows), Vec::<String>::new());
}

/// "says only that it is not connected while the service is gone - not the
/// Windows from before".
#[test]
fn says_only_that_it_is_not_connected_while_the_service_is_gone_not_the_windows_from_before() {
    let speech = speech();
    let mut window = an_info_page();
    gone(&mut window, true);
    let windows = said(&card(&window, speech.info_windows()));
    assert!(windows.contains(speech.info_not_connected()), "{windows}");
    assert!(!windows.contains("Windows 11 Pro"), "{windows}");
    assert!(!windows.contains(speech.info_windows_none()), "{windows}");
    assert!(
        !windows.contains(&speech.info_windows_version().to_uppercase()),
        "{windows}"
    );
    assert_eq!(
        buttons(&card(&window, speech.info_windows())),
        Vec::<String>::new()
    );
}

/// "lists every post with its licence, what it is and its sentence, with no
/// service behind it".
#[test]
fn lists_every_post_with_its_licence_what_it_is_and_its_sentence_with_no_service_behind_it() {
    let speech = speech();
    let mut window = an_info_page();
    gone(&mut window, false);
    let licences = said(&card(&window, speech.info_licences()));
    let notices = speech.info_notices();
    assert_ne!(notices.len(), 0);
    for notice in notices {
        for part in [notice.name, notice.licence, notice.kind, notice.note] {
            assert!(licences.contains(part), "{}: {part}", notice.name);
        }
    }
}

/// "says HardwareCockpit's own licence, refers to the generated list, and says the
/// texts lie in the installation", with no link and no button.
#[test]
fn says_hwcockpit_s_own_licence_refers_to_the_generated_list_and_says_the_texts_lie_in_the_installation()
 {
    let speech = speech();
    let mut window = an_info_page();
    gone(&mut window, false);
    let nodes = card(&window, speech.info_licences());
    let licences = said(&nodes);
    for sentence in [
        speech.info_own_licence(),
        speech.info_notices_lede(),
        speech.info_packages(),
        speech.info_texts_local(),
    ] {
        assert!(licences.contains(sentence), "{sentence}");
    }
    assert!(speech.info_packages().contains("third-party.md"));
    assert_eq!(buttons(&nodes), Vec::<String>::new());
}

/// "keeps what each right allows behind its mark, word for word": not on
/// the card, and whole in the sheet of the mark beside the right.
#[test]
fn keeps_what_each_right_allows_behind_its_mark_word_for_word() {
    let speech = speech();
    let mut window = an_info_page();
    for right in RIGHTS {
        let note = speech.info_right_note(right);
        assert!(!said(&card(&window, speech.info_api())).contains(note));
        let behind = explained(&mut window, speech.info_api(), speech.right(right));
        assert!(behind.contains(note), "{right:?}: {behind}");
    }
}

/// "keeps what another program gets behind a mark of its own".
#[test]
fn keeps_what_another_program_gets_behind_a_mark_of_its_own() {
    let speech = speech();
    let mut window = an_info_page();
    assert!(said(&card(&window, speech.info_api())).contains(speech.info_api_others_topic()));
    let behind = explained(
        &mut window,
        speech.info_api(),
        speech.info_api_others_topic(),
    );
    assert!(behind.contains(speech.info_api_others()), "{behind}");
}

/// "says behind the mark of the protocol's description where that path
/// holds", with no service behind it.
#[test]
fn says_behind_the_mark_of_the_protocol_s_description_where_that_path_holds() {
    let speech = speech();
    let mut window = an_info_page();
    gone(&mut window, false);
    let behind = explained(
        &mut window,
        speech.info_api(),
        &speech.info_api_docs().to_uppercase(),
    );
    assert!(behind.contains(speech.info_docs_where()), "{behind}");
}

/// "still names the pipe and the description without a service, and gives
/// no right a state": no protocol row, not connected said once, the three
/// rights by their names alone, their marks still there.
#[test]
fn still_names_the_pipe_and_the_description_without_a_service_and_gives_no_right_a_state() {
    let speech = speech();
    let mut window = an_info_page();
    gone(&mut window, true);
    let nodes = card(&window, speech.info_api());
    let text = said(&nodes);
    assert!(nodes.iter().any(|node| node.name == PIPE), "{text}");
    assert!(
        nodes
            .iter()
            .any(|node| node.name == super::link::PROTOCOL_DOCS),
        "{text}"
    );
    assert!(
        !text.contains(&speech.info_api_protocol().to_uppercase()),
        "{text}"
    );
    assert_eq!(
        text.matches(speech.info_not_connected()).count(),
        1,
        "{text}"
    );
    for stand in [
        speech.info_api_held(),
        speech.info_api_on_request(),
        speech.info_api_not_held(),
    ] {
        assert!(!text.contains(stand), "{stand}: {text}");
    }
    for right in RIGHTS {
        let at = nodes
            .iter()
            .position(|node| node.name == speech.right(right))
            .unwrap_or_else(|| panic!("{right:?}"));
        assert_eq!(nodes[at + 1].role, Role::Button, "{right:?}");
        assert_eq!(
            nodes[at + 1].name,
            speech.explanation_of(speech.right(right))
        );
    }
}

// The page pressed, the clipboard read back, the sheets behind the marks and
// the tips, against the made-up service switched as each case asks.

/// The page against the made-up service switched as `address` says.
fn an_info_page_of(address: crate::mock::address::Address) -> Window {
    let mut window = Opening::default()
        .address(address)
        .page("system/info")
        .size(1240.0, 2000.0)
        .open();
    let _ = window.answer_from_mock();
    window
}

/// The made-up service older than the window (`--mock-service=older`).
fn older() -> crate::mock::address::Address {
    crate::mock::address::Address {
        service: crate::mock::address::ServiceWord::Older,
        ..crate::mock::address::Address::PLAIN
    }
}

/// The text the band's button put on the clipboard, by its lines, and
/// whether the receipt was shown.
fn copied_list(window: &mut Window) -> Vec<String> {
    let _ = window.take_copied();
    window.press(Role::Button, "Für Fehlerbericht kopieren");
    assert!(
        window
            .state
            .toasts
            .receipts()
            .any(|toast| toast.title == "Kopiert."),
    );
    let copied = window.take_copied();
    assert_eq!(copied.len(), 1, "{copied:?}");
    copied[0].lines().map(str::to_owned).collect()
}

/// What each program holds, as the plain text ends its line, taken off.
fn without_memory(line: &str) -> String {
    line.split(" – Arbeitsspeicher ")
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// "the button copies the list of builds as plain text": with the receipt,
/// every row a line, what the window and the service hold at the end of
/// theirs, and word for word otherwise.
#[test]
fn the_button_copies_the_list_of_builds_as_plain_text() {
    let mut window = an_info_page();
    let copied = copied_list(&mut window);
    let held: Vec<&str> = copied
        .iter()
        .filter(|line| line.contains(" – Arbeitsspeicher "))
        .map(|line| line.split(':').next().unwrap_or_default())
        .collect();
    assert_eq!(held, ["Fenster", "Dienst"]);
    let lines: Vec<String> = copied.iter().map(|line| without_memory(line)).collect();
    assert_eq!(
        lines,
        [
            "HardwareCockpit",
            "Fenster: 0.1.0, Commit abc1234 vom 11.10.2026",
            "Dienst: 0.1.0, Commit abc1234 vom 11.10.2026 – derselbe Build wie das Fenster",
            "Kommandozeile: 0.1.0, Commit abc1234 vom 11.10.2026 – derselbe Build wie das Fenster",
            "Protokollversion: 1 – Fenster und Dienst sprechen dieselbe",
            "Treiber PawnIO: PawnIOLib 2.0.1 – nutzbar",
            "Modul IntelMSR: PawnIO.Modules 0.2.3 – eingebettet, gegen seine im Bau hinterlegte Prüfsumme geprüft",
            "Konfigurationsschema: 1",
        ]
    );
}

/// "`--mock-service=older`: the band and the row say that the service is older
/// than the window": against which build behind the row's mark, in a sheet
/// that stays open while the pointer goes elsewhere and closes at Escape.
#[test]
fn an_older_service_is_said_in_the_band_and_its_row_with_the_build_behind_the_mark() {
    let speech = speech();
    let mut window = an_info_page_of(older());
    let all = said(&window.widgets());
    assert!(all.contains("Nicht alles passt zusammen"), "{all}");
    assert!(all.contains("Dienst: älter als das Fenster"), "{all}");
    assert!(!all.contains("Alles passt zusammen."), "{all}");
    assert!(
        all.contains("3a1c9e2") && all.contains("26.09.2026"),
        "{all}"
    );
    // The mark after the row's sentence of the service.
    let nodes = window.widgets();
    let row = nodes
        .iter()
        .position(|node| node.name.contains("älter als das Fenster") && node.role == Role::Label)
        .unwrap_or_else(|| panic!("the row's sentence"));
    let mark = nodes[row..]
        .iter()
        .find(|node| node.role == Role::Button && is_mark(&*speech, &node.name))
        .unwrap_or_else(|| panic!("the row's mark"))
        .rect
        .center();
    window.press_at(mark);
    window.run(2);
    let behind = sheet(&window);
    assert_eq!(
        behind,
        "Älter als dieses Fenster (0.1.0, Commit abc1234 vom 11.10.2026)."
    );
    window.hover(egui::pos2(5.0, 5.0));
    window.run(10);
    assert_eq!(sheet(&window), behind);
    window.key(Key::Escape);
    window.run(2);
    assert_eq!(sheet(&window), "");
}

/// "`--mock-service=older`: a service that reports no figure gets the dash of a
/// missing reading, with its reason": no nought, the sentence on the dash
/// for the pointer and the keyboard, and in the text for a bug report.
#[test]
fn a_service_that_reports_no_figure_gets_the_dash_with_its_reason() {
    const UNSAID: &str = "Der Dienst meldet nicht, wie viel Arbeitsspeicher er belegt. Das tut ein Dienst, der älter ist als dieses Fenster, und einer, dessen Windows die Zahl nicht nennt.";
    let mut window = an_info_page_of(older());
    let nodes = window.widgets();
    let row = nodes
        .iter()
        .position(|node| node.name.contains("älter als das Fenster") && node.role == Role::Label)
        .unwrap_or_else(|| panic!("the service's row"));
    let dash = nodes[row..]
        .iter()
        .find(|node| node.role == Role::Button && node.name == "–")
        .cloned()
        .unwrap_or_else(|| panic!("the dash in {nodes:#?}"));
    assert_eq!(dash.description.as_deref(), Some(UNSAID));
    let painted = |window: &Window| {
        window
            .texts()
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    window.hover(dash.rect.center());
    window.run(8);
    assert!(painted(&window).contains(UNSAID), "{}", painted(&window));
    window.hover(egui::pos2(5.0, 5.0));
    window.run(10);
    assert!(!painted(&window).contains(UNSAID));
    let copied = copied_list(&mut window);
    assert_eq!(
        copied.iter().find(|line| line.starts_with("Dienst: ")).map(String::as_str),
        Some(
            format!(
                "Dienst: 0.1.0, Commit 3a1c9e2 vom 26.09.2026 – älter als das Fenster – Arbeitsspeicher fehlt: {UNSAID}"
            )
            .as_str()
        )
    );
}

/// "`--mock-cli=missing`: the command line names no build, and the page says what
/// that can mean": nothing guessed, and the sentence behind its mark.
#[test]
fn a_command_line_that_names_no_build_is_said_with_what_that_can_mean() {
    let speech = speech();
    let mut window = an_info_page_of(crate::mock::address::Address {
        cli: crate::mock::address::CliWord::Missing,
        ..crate::mock::address::Address::PLAIN
    });
    let all = said(&window.widgets());
    assert!(all.contains("Nicht alles lässt sich vergleichen"), "{all}");
    assert!(all.contains("Kommandozeile: nennt keinen Build"), "{all}");
    let nodes = window.widgets();
    let row = nodes
        .iter()
        .rposition(|node| node.name == "nennt keinen Build")
        .unwrap_or_else(|| panic!("the row's sentence in {nodes:#?}"));
    let mark = nodes[row..]
        .iter()
        .find(|node| node.role == Role::Button && is_mark(&*speech, &node.name))
        .unwrap_or_else(|| panic!("the row's mark"))
        .rect
        .center();
    window.press_at(mark);
    window.run(2);
    assert_eq!(
        sheet(&window),
        "Die Kommandozeile neben diesem Fenster hat ihren Build nicht genannt. So ist es, wenn sie fehlt oder aus der Zeit stammt, bevor sie das konnte."
    );
}

/// "every path is text with a button that copies it, and nothing opens a
/// folder": three paths with three buttons, the documentation's address
/// with its own, the address the page's one link (ADR-0297), and the first
/// path copied with its receipt.
#[test]
fn every_path_is_text_with_a_button_that_copies_it() {
    let speech = speech();
    let mut window = an_info_page();
    let places = card(&window, speech.info_places());
    let text = said(&places);
    for path in [
        r"%ProgramData%\HardwareCockpit\config.json",
        r"C:\ProgramData\HardwareCockpit\logs",
        r"%AppData%\HardwareCockpit\ui.json",
        places::DOCS_SHOWN,
    ] {
        assert!(text.contains(path), "{path}: {text}");
    }
    let copies: Vec<&Widget> = places
        .iter()
        .filter(|node| node.role == Role::Button)
        .collect();
    let names: Vec<&str> = copies.iter().map(|button| button.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Pfad kopieren",
            "Pfad kopieren",
            "Pfad kopieren",
            "Adresse kopieren"
        ]
    );
    // The documentation's address is the page's one link (ADR-0297); the
    // window's skip link, drawn last over the header and told inside
    // `main`, is the frame's.
    let links: Vec<String> = window
        .under(Role::Main, "")
        .into_iter()
        .filter(|node| node.role == Role::Link && node.name != "Zum Inhalt")
        .map(|node| node.name)
        .collect();
    assert_eq!(links, [places::DOCS_SHOWN]);
    let at = copies[0].rect.center();
    let _ = window.take_copied();
    window.press_at(at);
    assert_eq!(
        window.take_copied(),
        [r"%ProgramData%\HardwareCockpit\config.json"]
    );
    assert!(
        window
            .state
            .toasts
            .receipts()
            .any(|toast| toast.title == "Kopiert.")
    );
}
