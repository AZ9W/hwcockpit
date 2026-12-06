// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The settings page's cases that ask the drawn page, on the tests' window
//! against the made-up service: starting with Windows and the notifications
//! without a service, the unit, the line where the service's card stood,
//! the three switches, the language, the zoom, the rows of plain commands,
//! the emergency rule, the operators, the report and the detailed report.
//!
//! What a card is handed - the description's rule and switches,
//! the stored configuration, the session's rights and connection - is put
//! where the bridge would have delivered it; Windows' answers about names,
//! the bundle and the saves are answered by the case. A card is read as the
//! region its heading names; a sentence wrapped over lines is its lines with
//! a space between.

use egui::Key;
use egui::accesskit::{Role, Toggled};
use hwcockpit_config::Config;
use serde_json::{Value, json};

use crate::bridge::{Failure, FailureCode, Profiles};
use crate::mock::address::{Address, CpuWord, EcWord, NotebookWord, RightsWord};
use crate::requests::{Errand, Reply};
use crate::shell::route::Page;
use crate::testing::{Opening, Widget, Window};
use crate::words::Speech;
use crate::words::locale::{Locale, Unit};

fn speech() -> Speech {
    Speech::new(Locale::restore(Some("de"), None, crate::testing::DISPLAY))
}

/// With the right "Verwalten" (`--mock-rights=manage`).
const MANAGE: Address = Address {
    rights: RightsWord::Manage,
    ..Address::PLAIN
};

/// The settings page, tall enough for every card, everything it asked as
/// it opened answered by the made-up service and the made-up Windows.
fn a_settings_page(address: Address) -> Window {
    a_settings_page_at(address, 1.0)
}

/// The same at a zoom.
fn a_settings_page_at(address: Address, zoom: f64) -> Window {
    let mut window = Opening::default()
        .address(address)
        .page("settings")
        .size(1240.0, 3000.0)
        .zoom(zoom)
        .open();
    let _ = window.answer_from_mock();
    window.run(2);
    window
}

/// No connection and no right.
fn gone(window: &mut Window) {
    window.model.connected = false;
    window.model.status = None;
    if let Some(connection) = window.model.connection.as_mut() {
        connection.connected = false;
        connection.rights = Vec::new();
    }
    window.run(2);
}

/// The stored configuration changed so, read as the bridge reads it.
fn with_stored(window: &mut Window, change: impl FnOnce(&mut Config)) {
    let Some(mut stored) = window
        .model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.stored.as_ref())
        .map(|stored| (*stored.0).clone())
    else {
        panic!("a stored configuration");
    };
    change(&mut stored.config);
    window.model.profiles = Some(Profiles::of(&stored));
    window.run(2);
}

/// The stored configuration as `config.get` answers it.
fn stored(window: &Window) -> Value {
    window
        .model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.stored.as_ref())
        .map_or_else(
            || panic!("a stored configuration"),
            |stored| serde_json::to_value(&*stored.0).unwrap_or_default(),
        )
}

/// What a region holds, as it is read.
fn region(window: &Window, name: &str) -> Vec<Widget> {
    let nodes = window.under(Role::Region, name);
    assert!(!nodes.is_empty(), "no {name:?} in {:#?}", window.spoken());
    nodes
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

/// The card of this name, as it is read.
fn card(window: &Window, name: &str) -> String {
    said(&region(window, name))
}

/// The cards' names in the order they are read.
fn cards(window: &Window) -> Vec<String> {
    window
        .under(Role::Main, "")
        .into_iter()
        .filter(|node| node.role == Role::Heading && node.level == Some(2))
        .map(|node| node.name)
        .collect()
}

/// The page's own questions to the service since the last ask, answered by
/// nobody, with the stored configuration's read answered from the model;
/// says the `config.put` that followed.
fn store(window: &mut Window) -> crate::requests::Request {
    let read = window.asked();
    let get = read
        .iter()
        .find(|request| request.method == "config.get")
        .unwrap_or_else(|| panic!("a read of the configuration in {read:?}"));
    let document = stored(window);
    window.answer(get.reply, &Ok(document));
    let put = window.asked();
    assert_eq!(
        put.iter().map(|request| request.method).collect::<Vec<_>>(),
        ["config.put"],
        "{put:?}"
    );
    put.into_iter()
        .next()
        .unwrap_or_else(|| panic!("a config.put"))
}

/// The receipts' titles, oldest first.
fn receipts(window: &Window) -> Vec<String> {
    window
        .state
        .toasts
        .receipts()
        .map(|toast| toast.title.clone())
        .collect()
}

/// The failures, as title and hint, oldest first.
fn failures(window: &Window) -> Vec<(String, Option<String>)> {
    window
        .state
        .toasts
        .failures()
        .map(|toast| (toast.title.clone(), toast.hint.clone()))
        .collect()
}

// Starting with Windows, the notifications, the unit.

/// "works without a service and without any right", of starting with
/// Windows and of the notifications: both are the window's own.
#[test]
fn starting_with_windows_and_the_notifications_work_without_a_service_and_a_right() {
    let speech = speech();
    let mut window = a_settings_page(Address::PLAIN);
    gone(&mut window);
    let autostart = window.find(Role::CheckBox, speech.autostart());
    assert!(!autostart.disabled);
    assert_eq!(autostart.toggled, Some(Toggled::True));
    window.press_at(autostart.rect.center());
    assert!(
        window
            .errands()
            .iter()
            .any(|(errand, _)| *errand == Errand::SetAutostart(false))
    );
    let emergency = window.find(Role::CheckBox, speech.notify_emergency());
    assert!(!emergency.disabled);
    window.press_at(emergency.rect.center());
    assert!(!window.state.notifications.emergency);
    assert!(window.state.notifications.service_lost);
}

/// An entry Windows' list of startup apps switched off: the box unticked,
/// the line under it that says so - in German and in English -, and a
/// press on the box asks for the entry written; read as on, the line goes.
#[test]
fn an_entry_switched_off_in_windows_is_shown_off_and_said_under_the_box() {
    let bare = |text: &str| text.split_whitespace().collect::<String>();
    for english in [false, true] {
        let opening = Opening::default()
            .address(Address::PLAIN)
            .page("settings")
            .size(1240.0, 3000.0);
        let mut window = if english { opening.english() } else { opening }.open();
        let _ = window.answer_from_mock();
        window.answer(Reply::Autostart(1), &Ok(json!("switched_off_in_windows")));
        window.run(2);
        let speech = window.state.speech;
        let said = |window: &Window| {
            window
                .wrapped()
                .iter()
                .any(|wrap| bare(&wrap.lines.join(" ")) == bare(speech.autostart_switched_off()))
        };
        let autostart = window.find(Role::CheckBox, speech.autostart());
        assert_eq!(autostart.toggled, Some(Toggled::False), "{english}");
        assert!(said(&window), "{english}: {:#?}", window.wrapped());
        window.press_at(autostart.rect.center());
        assert!(
            window
                .errands()
                .iter()
                .any(|(errand, _)| *errand == Errand::SetAutostart(true)),
            "{english}"
        );
        window.answer(Reply::AutostartSet, &Ok(Value::Null));
        let _ = window.errands();
        window.answer(Reply::Autostart(2), &Ok(json!("on")));
        window.run(2);
        let autostart = window.find(Role::CheckBox, speech.autostart());
        assert_eq!(autostart.toggled, Some(Toggled::True), "{english}");
        assert!(!said(&window), "{english}");
    }
}

/// "shows the unit in force, and says what it reaches and what it does
/// not".
#[test]
fn shows_the_unit_in_force_and_says_what_it_reaches_and_what_it_does_not() {
    let speech = speech();
    let window = a_settings_page(Address::PLAIN);
    let row = window.under(Role::RadioGroup, speech.appearance_unit());
    let checked: Vec<(String, Option<Toggled>)> = row
        .iter()
        .map(|radio| (radio.name.clone(), radio.toggled))
        .collect();
    assert_eq!(
        checked,
        [
            (
                speech.temperature_unit_name(Unit::Celsius).to_owned(),
                Some(Toggled::True)
            ),
            (
                speech.temperature_unit_name(Unit::Fahrenheit).to_owned(),
                Some(Toggled::False)
            ),
        ]
    );
    assert!(card(&window, speech.appearance_section()).contains(speech.appearance_unit_why()));
    assert!(
        speech
            .appearance_unit_why()
            .contains("Kurven und eigene Sensoren")
    );
    assert!(speech.appearance_unit_why().contains("ändert keine Kurve"));
    assert!(speech.appearance_unit_why().contains("gilt sofort"));
}

// The service's settings, which left the page.

/// "draws no card of the service, and none of its three rows".
#[test]
fn draws_no_card_of_the_service_and_none_of_its_three_rows() {
    let speech = speech();
    let window = a_settings_page(Address::PLAIN);
    let names = cards(&window);
    assert!(
        !names.contains(&speech.service_page().to_owned()),
        "{names:?}"
    );
    assert_eq!(names.len(), 7, "{names:?}");
    assert!(
        window
            .try_find(Role::ComboBox, speech.log_level())
            .is_none()
    );
    assert!(
        window
            .try_find(Role::ComboBox, speech.event_log())
            .is_none()
    );
    assert!(
        window
            .try_find(Role::Button, speech.service_stop_button())
            .is_none()
    );
}

/// "says where they went, between the notifications and the backups".
#[test]
fn says_where_they_went_between_the_notifications_and_the_backups() {
    let speech = speech();
    let window = a_settings_page(Address::PLAIN);
    assert_eq!(
        speech.settings_service_moved(),
        "Protokollstufe, Windows-Ereignisprotokoll und das Beenden des Dienstes stehen jetzt unter System › Dienst."
    );
    assert_eq!(
        cards(&window),
        [
            speech.appearance_section(),
            speech.rule(),
            speech.operators(),
            speech.programs(),
            speech.notify_section(),
            speech.backup_section(),
            speech.report_section(),
        ]
    );
    let main = window.under(Role::Main, "");
    let at = |name: &str| {
        main.iter()
            .position(|node| node.name == name)
            .unwrap_or_else(|| panic!("{name:?}"))
    };
    let line = main
        .iter()
        .position(|node| speech.settings_service_moved().starts_with(&node.name))
        .unwrap_or_else(|| panic!("the line"));
    assert!(at(speech.notify_section()) < line && line < at(speech.backup_section()));
}

/// "leads to the service's page", and "stands there without a service as
/// well: the way does not need one".
#[test]
fn leads_to_the_service_s_page_with_a_service_and_without_one() {
    let speech = speech();
    let mut window = a_settings_page(Address::PLAIN);
    gone(&mut window);
    assert!(!window.find(Role::Button, speech.service_page()).disabled);
    window.press(Role::Button, speech.service_page());
    assert_eq!(window.state.route.page(), Page::Service);
}

// The three switches.

/// The box of a switch, by the name its label gives it.
fn the_box(window: &Window, label: &str) -> Widget {
    window.find(Role::CheckBox, label)
}

/// The description's word of what the service does with a switch's source.
fn doing(window: &mut Window, path: &[&str], state: &str) {
    if let Some(info) = window.model.info.as_mut() {
        let mut value = serde_json::to_value(&*info).unwrap_or_default();
        let mut at = &mut value;
        for key in path {
            at = &mut at[*key];
        }
        at["state"] = json!(state);
        if let Ok(changed) = serde_json::from_value(value) {
            *info = changed;
        }
    }
    window.run(2);
}

/// A switch of `general` as the document carries it: absent where it is
/// off.
fn flag(general: &Value, key: &str) -> bool {
    general[key].as_bool().unwrap_or(false)
}

/// A switch pressed with the right "Verwalten", stored on what is stored:
/// the `config.put`'s `general` and the receipt.
fn switched(window: &mut Window, label: &str) -> (Value, Vec<String>) {
    let at = the_box(window, label).rect.center();
    window.press_at(at);
    let put = store(window);
    let general = put.params["config"]["general"].clone();
    window.answer(put.reply, &Ok(json!({ "revision": 9 })));
    (general, receipts(window))
}

/// "stands under the approved accounts on a listed board".
#[test]
fn the_embedded_controller_stands_under_the_approved_accounts_on_a_listed_board() {
    let speech = speech();
    let window = a_settings_page(Address {
        ec: EcWord::Asus,
        ..Address::PLAIN
    });
    assert_eq!(
        cards(&window),
        [
            speech.appearance_section(),
            speech.rule(),
            speech.operators(),
            speech.programs(),
            speech.embedded_controller(),
            speech.notify_section(),
            speech.backup_section(),
            speech.report_section(),
        ]
    );
}

/// "says what it costs while it is off, and that nothing is touched", and
/// "says the same cost while it is on, and what the service does": the
/// risk printed, and what the box is described by.
#[test]
fn the_embedded_controller_says_what_it_costs_off_and_on() {
    let speech = speech();
    let address = Address {
        ec: EcWord::Asus,
        ..Address::PLAIN
    };
    let window = a_settings_page(address);
    let text = card(&window, speech.embedded_controller());
    let box_ = the_box(&window, speech.ec_switch());
    assert_eq!(box_.toggled, Some(Toggled::False));
    for sentence in [speech.ec_what(), speech.ec_risk()] {
        assert!(text.contains(sentence), "{sentence}");
    }
    assert!(text.contains(&speech.ec_state("off", None)), "{text}");
    assert!(
        box_.description
            .as_deref()
            .is_some_and(|said| said.contains(speech.ec_risk())),
        "{box_:?}"
    );
    let mut window = a_settings_page(address);
    with_stored(&mut window, |config| {
        config.general.embedded_controller = true;
    });
    doing(&mut window, &["embedded_controller"], "reading");
    let text = card(&window, speech.embedded_controller());
    assert_eq!(
        the_box(&window, speech.ec_switch()).toggled,
        Some(Toggled::True)
    );
    assert!(text.contains(speech.ec_risk()), "{text}");
    assert!(text.contains(&speech.ec_state("reading", None)), "{text}");
}

/// "writes the switch into the configuration and says what changed", and
/// "writes it off again the same way".
#[test]
fn the_embedded_controller_is_written_on_and_off_and_said() {
    let speech = speech();
    let address = Address {
        ec: EcWord::Asus,
        rights: RightsWord::Manage,
        ..Address::PLAIN
    };
    let mut window = a_settings_page(address);
    let before = stored(&window)["config"]["general"].clone();
    let (general, said) = switched(&mut window, speech.ec_switch());
    assert!(flag(&general, "embedded_controller"));
    // Nothing else of the document moved.
    let without = |general: &Value| {
        let mut rest = general.clone();
        if let Some(rest) = rest.as_object_mut() {
            rest.remove("embedded_controller");
        }
        rest
    };
    assert_eq!(without(&general), without(&before));
    assert_eq!(said, [speech.ec_changed(true)]);
    let mut window = a_settings_page(address);
    with_stored(&mut window, |config| {
        config.general.embedded_controller = true;
    });
    doing(&mut window, &["embedded_controller"], "reading");
    let (general, said) = switched(&mut window, speech.ec_switch());
    assert!(!flag(&general, "embedded_controller"));
    assert_eq!(said, [speech.ec_changed(false)]);
}

/// The Ryzen machine, whose SMU table is offered (`--mock-cpu=amd`).
const AMD: Address = Address {
    cpu: CpuWord::Amd,
    ..Address::PLAIN
};

/// "stands right below the embedded controller, and in its place where
/// there is none".
#[test]
fn the_smu_table_stands_right_below_the_embedded_controller_and_in_its_place_where_there_is_none() {
    let speech = speech();
    let window = a_settings_page(Address {
        ec: EcWord::Asus,
        ..AMD
    });
    let names = cards(&window);
    let ec = names
        .iter()
        .position(|name| name == speech.embedded_controller())
        .unwrap_or_else(|| panic!("{names:?}"));
    assert_eq!(names[ec + 1], speech.smu_heading());
    let window = a_settings_page(AMD);
    let names = cards(&window);
    let programs = names
        .iter()
        .position(|name| name == speech.programs())
        .unwrap_or_else(|| panic!("{names:?}"));
    assert_eq!(names[programs + 1], speech.smu_heading());
    assert_eq!(names[programs + 2], speech.notify_section());
}

/// "says what it costs while it is off, and that nothing is sent".
#[test]
fn the_smu_table_says_what_it_costs_while_it_is_off() {
    let speech = speech();
    let window = a_settings_page(AMD);
    let text = card(&window, speech.smu_heading());
    assert_eq!(
        the_box(&window, speech.smu_switch()).toggled,
        Some(Toggled::False)
    );
    for sentence in [speech.smu_what(), speech.smu_risk()] {
        assert!(text.contains(sentence), "{sentence}");
    }
    assert!(text.contains(&speech.smu_state("off", None)), "{text}");
}

/// "writes the switch into the configuration and says what changed", and
/// "writes it off again the same way", of the SMU table.
#[test]
fn the_smu_table_is_written_on_and_off_and_said() {
    let speech = speech();
    let address = Address {
        rights: RightsWord::Manage,
        ..AMD
    };
    let mut window = a_settings_page(address);
    let (general, said) = switched(&mut window, speech.smu_switch());
    assert!(flag(&general, "smu_table"));
    assert_eq!(said, [speech.smu_changed(true)]);
    let mut window = a_settings_page(address);
    with_stored(&mut window, |config| config.general.smu_table = true);
    let (general, said) = switched(&mut window, speech.smu_switch());
    assert!(!flag(&general, "smu_table"));
    assert_eq!(said, [speech.smu_changed(false)]);
}

/// Another ASUS notebook, not listed (`--mock-notebook=asus-unlisted`).
const UNLISTED: Address = Address {
    notebook: NotebookWord::AsusUnlisted,
    ..Address::PLAIN
};

/// "stands on a model not listed, off, read or stopped, under the approved
/// accounts", and "stands right after the embedded controller where that
/// is offered too".
#[test]
fn the_notebook_s_fans_stand_under_the_accounts_and_after_the_embedded_controller() {
    let speech = speech();
    for state in ["off", "reading", "stopped"] {
        let mut window = a_settings_page(UNLISTED);
        doing(&mut window, &["notebook_fans"], state);
        let names = cards(&window);
        let programs = names
            .iter()
            .position(|name| name == speech.programs())
            .unwrap_or_else(|| panic!("{names:?}"));
        assert_eq!(names[programs + 1], speech.af_heading(), "{state}");
        assert!(
            names
                .iter()
                .position(|name| name == speech.operators())
                .is_some_and(|operators| operators < programs)
        );
    }
    let window = a_settings_page(Address {
        ec: EcWord::Asus,
        ..UNLISTED
    });
    let names = cards(&window);
    let ec = names
        .iter()
        .position(|name| name == speech.embedded_controller())
        .unwrap_or_else(|| panic!("{names:?}"));
    assert_eq!(names[ec + 1], speech.af_heading());
}

/// "says what it costs while it is off, and that nothing is asked", "says
/// the same cost while it is on, and what the service does", and "marks a
/// reading that stopped as a setting that does not decide right now": the
/// state's line in the colour of caution then.
#[test]
fn the_notebook_s_fans_say_what_they_cost_off_on_and_stopped() {
    let speech = speech();
    let window = a_settings_page(UNLISTED);
    let text = card(&window, speech.af_heading());
    assert_eq!(
        the_box(&window, speech.af_switch()).toggled,
        Some(Toggled::False)
    );
    for sentence in [speech.af_what(), speech.af_risk()] {
        assert!(text.contains(sentence), "{sentence}");
    }
    assert!(
        text.contains(&speech.af_state("off", None, false)),
        "{text}"
    );
    for state in ["reading", "stopped"] {
        let mut window = a_settings_page(UNLISTED);
        with_stored(&mut window, |config| {
            config.general.asus_firmware_fans = true;
        });
        doing(&mut window, &["notebook_fans"], state);
        let text = card(&window, speech.af_heading());
        assert_eq!(
            the_box(&window, speech.af_switch()).toggled,
            Some(Toggled::True)
        );
        assert!(text.contains(speech.af_risk()), "{text}");
        let line = speech.af_state(state, None, false);
        assert!(text.contains(&line), "{state}: {text}");
        // The state's line, painted in the colour of caution where it does
        // not decide right now.
        let first = line.split_whitespace().next().unwrap_or_default();
        let painted = window
            .painted()
            .into_iter()
            .find(|(text, _)| text.starts_with(first))
            .map_or_else(|| panic!("the state's line"), |(_, rect)| rect);
        let warned = window
            .colours_in(painted)
            .contains(&window.state.palette().warn);
        assert_eq!(warned, state == "stopped", "{state}");
    }
}

/// "writes the switch into the configuration and says what changed", and
/// "writes it off again the same way", of the notebook's fans.
#[test]
fn the_notebook_s_fans_are_written_on_and_off_and_said() {
    let speech = speech();
    let address = Address {
        rights: RightsWord::Manage,
        ..UNLISTED
    };
    let mut window = a_settings_page(address);
    let (general, said) = switched(&mut window, speech.af_switch());
    assert!(flag(&general, "asus_firmware_fans"));
    assert_eq!(said, [speech.af_changed(true)]);
    let mut window = a_settings_page(address);
    with_stored(&mut window, |config| {
        config.general.asus_firmware_fans = true;
    });
    doing(&mut window, &["notebook_fans"], "reading");
    let (general, said) = switched(&mut window, speech.af_switch());
    assert!(!flag(&general, "asus_firmware_fans"));
    assert_eq!(said, [speech.af_changed(false)]);
}

// The language and the zoom.

/// "shows the language in force, waits for nothing and points at its
/// hint", and "is a list and no longer a group of buttons".
#[test]
fn the_language_is_a_list_showing_the_one_in_force_and_pointing_at_its_hint() {
    let speech = speech();
    let window = a_settings_page(Address::PLAIN);
    let list = window.find(Role::ComboBox, speech.appearance_language());
    assert_eq!(list.value.as_deref(), Some("Deutsch"));
    assert!(!list.disabled);
    assert_eq!(
        list.description.as_deref(),
        Some(speech.appearance_language_why())
    );
    assert!(
        window
            .try_find(Role::RadioGroup, speech.appearance_language())
            .is_none()
    );
}

/// "stands in the window's card, after the language and before the unit".
#[test]
fn the_zoom_stands_in_the_window_s_card_after_the_language_and_before_the_unit() {
    let speech = speech();
    let window = a_settings_page(Address::PLAIN);
    let nodes = region(&window, speech.appearance_section());
    let at = |role: Role, name: &str| {
        nodes
            .iter()
            .position(|node| node.role == role && node.name == name)
            .unwrap_or_else(|| panic!("{name:?} in {nodes:#?}"))
    };
    let zoom = at(Role::ComboBox, speech.zoom());
    assert!(at(Role::ComboBox, speech.appearance_language()) < zoom);
    assert!(zoom < at(Role::RadioGroup, speech.appearance_unit()));
}

/// "asks for the step picked, once, and for the step's own
/// factor": two thirds, as the steps stop there, not 0.67.
#[test]
fn the_zoom_takes_the_step_picked_at_its_own_factor() {
    let speech = speech();
    let mut window = a_settings_page_at(Address::PLAIN, 1.1);
    window.press(Role::ComboBox, speech.zoom());
    window.press(Role::ListBoxOption, &speech.zoom_percent(67));
    #[expect(clippy::cast_possible_truncation, reason = "a zoom as egui takes it")]
    let two_thirds = (2.0_f64 / 3.0) as f32;
    assert!((window.state.zoom.factor() - two_thirds).abs() < f32::EPSILON);
    assert_eq!(window.state.toasts.receipts().count(), 0);
}

/// "asks for nothing where the zoom in force is picked again".
#[test]
fn the_zoom_asks_for_nothing_where_the_one_in_force_is_picked_again() {
    let speech = speech();
    let mut window = a_settings_page_at(Address::PLAIN, 1.1);
    window.press(Role::ComboBox, speech.zoom());
    window.press(Role::ListBoxOption, &speech.zoom_percent(110));
    assert_eq!(window.state.zoom.percent(), 110);
    let later = window.time() + 60.0;
    assert_eq!(window.state.zoom.take_due(later), None);
    assert_eq!(
        window.find(Role::ComboBox, speech.zoom()).value.as_deref(),
        Some(speech.zoom_percent(110).as_str())
    );
}

// A row of plain commands, as the cards draw it.

/// "can be pressed and is described by what it does": the export, free to
/// press.
#[test]
fn a_row_can_be_pressed_and_is_described_by_what_it_does() {
    let speech = speech();
    let mut window = a_settings_page(Address::PLAIN);
    let export = window.find(Role::Button, speech.export_button());
    assert!(!export.disabled);
    assert_eq!(export.description.as_deref(), Some(speech.export_why()));
    window.press_at(export.rect.center());
    assert!(
        window
            .errands()
            .iter()
            .any(|(errand, _)| *errand == Errand::ExportConfig)
    );
}

/// "says what it waits for where it waits for something else than a
/// choice": the report while the chips are read.
#[test]
fn a_row_says_what_it_waits_for_where_it_waits_for_something_else_than_a_choice() {
    let speech = speech();
    let mut window = a_settings_page(Address::PLAIN);
    window.press(Role::Button, speech.report_button());
    let asked = window.asked();
    assert!(
        asked
            .iter()
            .any(|request| request.method == "diagnostics.report")
    );
    let section = said(&region(&window, speech.report_section()));
    assert!(section.contains(speech.report_running()), "{section}");
    assert!(!section.contains(speech.waiting_for_choice()), "{section}");
}

/// "prints a note under its sentence and is described by it, only while
/// there is one": the report has one, the export none.
#[test]
fn a_row_prints_a_note_and_is_described_by_it_only_while_there_is_one() {
    let speech = speech();
    let window = a_settings_page(Address::PLAIN);
    let report = window.find(Role::Button, speech.report_button());
    let described = report.description.unwrap_or_default();
    assert!(described.starts_with(speech.report_why()), "{described}");
    assert!(described.ends_with(speech.report_harmless()), "{described}");
    assert!(card(&window, speech.report_section()).contains(speech.report_harmless()));
    let export = window.find(Role::Button, speech.export_button());
    assert_eq!(export.description.as_deref(), Some(speech.export_why()));
}

// The emergency rule.

/// The rule as the service describes it: by itself, 105 °C for 10 s, back
/// under 95, within the bounds of a limit of 110 °C, with
/// `parts` over it.
fn a_rule(parts: &Value) -> Value {
    let mut rule = json!({
        "sources": ["cpu/0/temp/package"],
        "enter_celsius": 105, "exit_celsius": 95, "hold_s": 10, "basis": "near_limit",
        "by_itself": { "enter_celsius": 105, "exit_celsius": 95, "hold_s": 10, "basis": "near_limit" },
        "bounds": {
            "enter_min_celsius": 60, "enter_max_celsius": 110,
            "exit_below_min_kelvin": 5, "exit_below_max_kelvin": 30, "hold_max_s": 60,
        },
    });
    if let (Some(rule), Some(parts)) = (rule.as_object_mut(), parts.as_object()) {
        rule.extend(parts.clone());
    }
    rule
}

/// The rule running on own values: 98 °C for 20 s, back under 86.
fn own_rule() -> Value {
    a_rule(&json!({ "enter_celsius": 98, "exit_celsius": 86, "hold_s": 20, "basis": "set" }))
}

/// The description's rule made this, or none.
fn with_rule(window: &mut Window, rule: Option<Value>) {
    if let Some(info) = window.model.info.as_mut() {
        info.emergency = rule.and_then(|rule| serde_json::from_value(rule).ok());
    }
    window.run(2);
}

/// The settings page with "Verwalten", the rule as `a_rule` describes it,
/// nothing stored for it.
fn a_rule_page() -> Window {
    let mut window = a_settings_page(MANAGE);
    with_rule(&mut window, Some(a_rule(&json!({}))));
    with_stored(&mut window, |config| config.safety.emergency = None);
    window
}

/// The rule's card, as it is read.
fn rule_card(window: &Window) -> String {
    card(window, speech().rule())
}

/// "Eigene Werte" pressed.
fn own(window: &mut Window) {
    let speech = speech();
    window.press(Role::RadioButton, speech.rule_own());
}

/// The field of this name: its text, as it is read.
fn field(window: &Window, name: &str) -> Widget {
    window
        .widgets()
        .into_iter()
        .find(|node| matches!(node.role, Role::SpinButton | Role::TextInput) && node.name == name)
        .unwrap_or_else(|| panic!("no field {name:?} in {:#?}", window.spoken()))
}

/// What a field is set to: everything in it chosen and `text` typed over it.
fn write(window: &mut Window, name: &str, text: &str) {
    let at = field(window, name).rect.center();
    window.press_at(at);
    window.ctrl(Key::A);
    window.type_text(text);
}

/// What the three fields hold.
fn held(window: &Window) -> Vec<String> {
    let speech = speech();
    [speech.rule_enter(), speech.rule_exit(), speech.rule_hold()]
        .iter()
        .map(|name| field(window, name).value.unwrap_or_default())
        .collect()
}

/// The two choices with whether each is chosen.
fn ways(window: &Window) -> Vec<(String, Option<Toggled>)> {
    window
        .under(Role::RadioGroup, speech().rule_thresholds())
        .into_iter()
        .filter(|node| node.role == Role::RadioButton)
        .map(|node| (node.name, node.toggled))
        .collect()
}

/// "says what the rule does on this machine, where that comes from, and
/// that it runs".
#[test]
fn says_what_the_rule_does_on_this_machine_where_that_comes_from_and_that_it_runs() {
    let speech = speech();
    let celsius = speech.locale().temperature_symbol();
    let window = a_rule_page();
    let text = rule_card(&window);
    assert_eq!(
        speech.rule_by_itself(105.0, 10.0, 95.0),
        format!(
            "Von selbst übernimmt die Regel auf diesem Rechner ab 105 {celsius} nach 10 s und lässt unter 95 {celsius} wieder los."
        )
    );
    for sentence in [
        speech.rule_by_itself(105.0, 10.0, 95.0),
        speech.rule_basis("near_limit", None),
        speech.rule_by_itself_in_force().to_owned(),
    ] {
        assert!(text.contains(&sentence), "{sentence}: {text}");
    }
}

/// "names its sentences as what the choice is described by", which was
/// not built when the inventory was taken.
#[test]
fn names_its_sentences_as_what_the_choice_is_described_by() {
    let speech = speech();
    let window = a_rule_page();
    let group = window.find(Role::RadioGroup, speech.rule_thresholds());
    let described = group.description.unwrap_or_default();
    assert!(described.starts_with(speech.rule_what()), "{described}");
    assert!(
        described.contains(&speech.rule_by_itself(105.0, 10.0, 95.0)),
        "{described}"
    );
    assert!(
        described.ends_with(speech.rule_by_itself_in_force()),
        "{described}"
    );
}

/// "says the same of a processor whose entry is its throttling point".
#[test]
fn says_the_same_of_a_processor_whose_entry_is_its_throttling_point() {
    let speech = speech();
    let mut window = a_rule_page();
    with_rule(
        &mut window,
        Some(a_rule(&json!({
            "enter_celsius": 100, "exit_celsius": 90, "basis": "throttle",
            "by_itself": { "enter_celsius": 100, "exit_celsius": 90, "hold_s": 10, "basis": "throttle" },
            "bounds": {
                "enter_min_celsius": 60, "enter_max_celsius": 100,
                "exit_below_min_kelvin": 5, "exit_below_max_kelvin": 30, "hold_max_s": 60,
            },
        }))),
    );
    let text = rule_card(&window);
    assert!(
        text.contains(&speech.rule_by_itself(100.0, 10.0, 90.0)),
        "{text}"
    );
    assert!(
        text.contains(&speech.rule_basis("throttle", None)),
        "{text}"
    );
}

/// "print the bounds the service names, and the upper one of the entry is
/// the machine's".
#[test]
fn own_values_print_the_bounds_the_service_names() {
    let speech = speech();
    let celsius = speech.locale().temperature_symbol();
    let mut window = a_rule_page();
    own(&mut window);
    let text = rule_card(&window);
    for bound in [
        format!("Erlaubt sind 60 bis 110 {celsius}"),
        "Erlaubt sind 5 bis 30 K".to_owned(),
        "Erlaubt sind 0 bis 60 s".to_owned(),
    ] {
        assert!(text.contains(&bound), "{bound}: {text}");
    }
    assert_eq!(field(&window, speech.rule_enter()).range.1, Some(110.0));
    with_rule(
        &mut window,
        Some(a_rule(&json!({ "bounds": {
            "enter_min_celsius": 60, "enter_max_celsius": 100,
            "exit_below_min_kelvin": 5, "exit_below_max_kelvin": 30, "hold_max_s": 30,
        } }))),
    );
    let text = rule_card(&window);
    assert!(
        text.contains(&format!("Erlaubt sind 60 bis 100 {celsius}")),
        "{text}"
    );
    assert!(text.contains("Erlaubt sind 0 bis 30 s"), "{text}");
    assert_eq!(field(&window, speech.rule_enter()).range.1, Some(100.0));
}

/// "say what the distance comes to as a temperature, as it is typed".
#[test]
fn own_values_say_what_the_distance_comes_to_as_a_temperature_as_it_is_typed() {
    let speech = speech();
    let celsius = speech.locale().temperature_symbol();
    let mut window = a_rule_page();
    own(&mut window);
    write(&mut window, speech.rule_enter(), "98");
    write(&mut window, speech.rule_exit(), "12");
    let text = rule_card(&window);
    assert!(
        text.contains(&format!("unter dem Eintritt, also unter 86 {celsius}")),
        "{text}"
    );
}

/// The button that stores the card is described by why it cannot store,
/// where the card says so: a field emptied, the card incomplete; and
/// without the right to manage, the card locked.
#[test]
fn the_save_button_is_described_by_why_it_cannot_store() {
    let speech = speech();
    let mut window = a_rule_page();
    own(&mut window);
    let described = |window: &Window| window.find(Role::Button, speech.rule_save()).description;
    assert_eq!(described(&window), None);
    write(&mut window, speech.rule_hold(), "");
    window.key(Key::Backspace);
    window.run(2);
    assert_eq!(
        described(&window).as_deref(),
        Some(speech.rule_incomplete())
    );
    let mut window = a_settings_page(Address::PLAIN);
    with_rule(&mut window, Some(a_rule(&json!({}))));
    assert_eq!(
        described(&window).as_deref(),
        Some(speech.needs_manage_rule())
    );
}

/// "are stored by Enter in a field as well".
#[test]
fn own_values_are_stored_by_enter_in_a_field_as_well() {
    let speech = speech();
    let mut window = a_rule_page();
    own(&mut window);
    write(&mut window, speech.rule_hold(), "20");
    window.key(Key::Enter);
    let put = store(&mut window);
    assert_eq!(
        put.params["config"]["safety"]["emergency"]["hold_s"],
        json!(20.0)
    );
}

/// "do not move what the card says runs: that is the service's to say",
/// and "show what is stored once they are in force, with the automatic
/// ones beside them".
#[test]
fn own_values_move_what_runs_only_once_the_service_says_so() {
    let speech = speech();
    let celsius = speech.locale().temperature_symbol();
    let mut window = a_rule_page();
    own(&mut window);
    write(&mut window, speech.rule_enter(), "98");
    write(&mut window, speech.rule_exit(), "12");
    write(&mut window, speech.rule_hold(), "20");
    window.press(Role::Button, speech.rule_save());
    let put = store(&mut window);
    window.answer(put.reply, &Ok(json!({ "revision": 9 })));
    let text = rule_card(&window);
    assert!(text.contains(speech.rule_by_itself_in_force()), "{text}");
    assert!(
        !text.contains(&speech.rule_own_in_force(98.0, 20.0, 86.0)),
        "{text}"
    );
    // The window reads both again; only then does the card say so.
    with_stored(&mut window, |config| {
        config.safety.emergency = serde_json::from_value(
            json!({ "enter_celsius": 98.0, "exit_below_kelvin": 12.0, "hold_s": 20.0 }),
        )
        .ok();
    });
    with_rule(&mut window, Some(own_rule()));
    let text = rule_card(&window);
    assert_eq!(
        speech.rule_own_in_force(98.0, 20.0, 86.0),
        format!(
            "Zurzeit gelten stattdessen eigene Werte: Übernahme ab 98 {celsius} nach 20 s, zurück unter 86 {celsius}."
        )
    );
    assert!(
        text.contains(&speech.rule_own_in_force(98.0, 20.0, 86.0)),
        "{text}"
    );
    assert!(!text.contains(speech.rule_by_itself_in_force()), "{text}");
    assert!(
        text.contains(&speech.rule_by_itself(105.0, 10.0, 95.0)),
        "{text}"
    );
    assert!(
        text.contains(&speech.rule_basis("near_limit", None)),
        "{text}"
    );
    assert_eq!(
        ways(&window),
        [
            (speech.rule_automatic().to_owned(), Some(Toggled::False)),
            (speech.rule_own().to_owned(), Some(Toggled::True)),
        ]
    );
    assert_eq!(held(&window), ["98", "12", "20"]);
    assert!(window.find(Role::Button, speech.rule_save()).disabled);
}

/// "accepts no warning its change brings - %s - and says why", for a
/// warning about the thresholds, one at a curve and both: asked once, the
/// typing kept, nothing stored.
#[test]
fn accepts_no_warning_its_change_brings_and_says_why() {
    let speech = speech();
    let falls = json!({
        "path": "curves[0].points",
        "message": "the curve falls as it gets hotter: 60 % at 30 degrees, but 30 % at 60 degrees",
        "level": "warn", "code": "curve_falls",
        "params": { "cooler": 60, "hotter": 30, "unit": "percent" },
    });
    let about_the_rule = json!({
        "path": "safety.emergency.enter_celsius",
        "message": "an entry this close to the limit leaves the rule little room",
        "level": "warn", "code": "entry_near_limit",
    });
    for brought in [
        vec![about_the_rule.clone()],
        vec![falls.clone()],
        vec![falls.clone(), about_the_rule.clone()],
    ] {
        let mut window = a_rule_page();
        own(&mut window);
        write(&mut window, speech.rule_enter(), "98");
        write(&mut window, speech.rule_exit(), "12");
        write(&mut window, speech.rule_hold(), "20");
        window.press(Role::Button, speech.rule_save());
        let put = store(&mut window);
        assert!(put.params.get("accept_warnings").is_none());
        window.answer(
            put.reply,
            &Err(Failure {
                data: Some(json!({ "issues": brought })),
                ..Failure::of(FailureCode::NeedsConfirmation)
            }),
        );
        assert_eq!(
            failures(&window),
            [(
                speech.rule_not_changed().to_owned(),
                Some(speech.rule_refusal("needs_confirmation"))
            )]
        );
        assert_eq!(held(&window), ["98", "12", "20"]);
        assert!(!window.find(Role::Button, speech.rule_save()).disabled);
        assert_eq!(window.asked(), Vec::new());
    }
}

/// "holds the catalogue to the words of that refusal".
#[test]
fn holds_the_catalogue_to_the_words_of_that_refusal() {
    assert_eq!(
        speech().rule_refusal("needs_confirmation"),
        "Der Dienst warnt vor diesen Schwellen und speichert sie nur nach Rückfrage. Diese Karte kann nicht rückfragen – mit diesen Werten lassen sie sich hier nicht ändern."
    );
}

/// "offers nothing where there is no rule, and says why in the warning's
/// words".
#[test]
fn offers_nothing_where_there_is_no_rule_and_says_why_in_the_warning_s_words() {
    let speech = speech();
    let mut window = a_rule_page();
    if let Some(info) = window.model.info.as_mut() {
        info.warnings = vec!["emergency_unarmed".to_owned()];
    }
    with_rule(&mut window, None);
    let nodes = region(&window, speech.rule());
    let text = said(&nodes);
    assert!(
        text.contains(&speech.warning("emergency_unarmed")),
        "{text}"
    );
    assert!(
        text.contains(speech.warning_why("emergency_unarmed").unwrap_or("missing")),
        "{text}"
    );
    assert!(text.contains(speech.rule_nothing_to_set()), "{text}");
    assert!(nodes.iter().all(|node| !matches!(
        node.role,
        Role::RadioGroup | Role::SpinButton | Role::TextInput | Role::Button
    )));
}

/// "offers nothing before the service has described itself".
#[test]
fn offers_nothing_before_the_service_has_described_itself() {
    let speech = speech();
    let mut window = a_rule_page();
    window.model.info = None;
    window.run(2);
    let nodes = region(&window, speech.rule());
    assert!(said(&nodes).contains(speech.setting_not_read()));
    assert!(nodes.iter().all(|node| node.role != Role::RadioGroup));
    gone(&mut window);
    assert!(rule_card(&window).contains(speech.setting_needs_service()));
}

/// "shows what runs and says that an older service cannot have it set".
#[test]
fn shows_what_runs_and_says_that_an_older_service_cannot_have_it_set() {
    let speech = speech();
    let celsius = speech.locale().temperature_symbol();
    let mut window = a_rule_page();
    with_rule(
        &mut window,
        Some(json!({
            "sources": ["cpu/0/temp/package"],
            "enter_celsius": 92, "exit_celsius": 82, "hold_s": 10, "basis": "throttle",
        })),
    );
    let nodes = region(&window, speech.rule());
    let text = said(&nodes);
    assert_eq!(
        speech.rule_in_force(92.0, 10.0, 82.0),
        format!("Es gilt: Übernahme ab 92 {celsius} nach 10 s, zurück unter 82 {celsius}.")
    );
    assert!(
        text.contains(&speech.rule_in_force(92.0, 10.0, 82.0)),
        "{text}"
    );
    assert!(
        text.contains(&speech.rule_basis("throttle", None)),
        "{text}"
    );
    assert!(text.contains(speech.rule_older_service()), "{text}");
    assert!(nodes.iter().all(|node| !matches!(
        node.role,
        Role::RadioGroup | Role::SpinButton | Role::TextInput | Role::Button
    )));
}

// The approved accounts.

/// An approved account Windows names.
const OPERATOR: &str = "S-1-5-21-1000-2000-3000-1001";

/// An approved account that is gone.
const GONE: &str = "S-1-5-21-1000-2000-3000-1077";

/// The page with these accounts approved, Windows asked for their names
/// and answered so.
fn approved(sids: &[&str], names: &Result<Value, Failure>) -> Window {
    let mut window = a_settings_page(MANAGE);
    with_stored(&mut window, |config| {
        config.security.operators = sids.iter().map(|sid| (*sid).to_owned()).collect();
    });
    for (errand, reply) in window.errands() {
        if matches!(errand, Errand::AccountNames(_)) {
            window.answer(reply, names);
        }
    }
    window.run(2);
    window
}

/// "says what it does, and that nobody is approved": nobody to name, so
/// Windows is not asked.
#[test]
fn the_accounts_say_what_they_do_and_that_nobody_is_approved() {
    let speech = speech();
    let mut window = a_settings_page(MANAGE);
    with_stored(&mut window, |config| config.security.operators = Vec::new());
    let nodes = region(&window, speech.operators());
    assert_eq!(nodes[0].role, Role::Heading);
    assert_eq!(nodes[0].name, speech.operators());
    let text = said(&nodes);
    for sentence in [
        speech.operators_what(),
        speech.operators_when(),
        speech.operators_none(),
    ] {
        assert!(text.contains(sentence), "{sentence}: {text}");
    }
    assert!(
        !window
            .errands()
            .iter()
            .any(|(errand, _)| matches!(errand, Errand::AccountNames(_)))
    );
    assert_eq!(
        speech.operators_what(),
        "Mitglieder der Gruppe Administratoren dürfen HardwareCockpit immer bedienen. Die Konten und Gruppen hier dürfen es zusätzlich – Lüfter stellen, Kurven und Profile ändern, kalibrieren –, verwalten aber nie."
    );
}

/// ADR-0225: the list left out by the service, as it is for a window that may
/// only read, is not said to be empty but to be not this window's to see.
#[test]
fn the_accounts_left_out_are_said_as_not_shown() {
    let speech = speech();
    let mut window = a_settings_page(MANAGE);
    let Some(mut stored) = window
        .model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.stored.as_ref())
        .map(|stored| (*stored.0).clone())
    else {
        panic!("a stored configuration");
    };
    stored.config.security.operators = Vec::new();
    stored.withheld = vec!["security.operators".to_owned()];
    window.model.profiles = Some(Profiles::of(&stored));
    window.run(2);
    let text = said(&region(&window, speech.operators()));
    assert!(text.contains(speech.operators_withheld()), "{text}");
    assert!(!text.contains(speech.operators_none()), "{text}");
}

/// "shows a SID Windows has no name for as itself, and says why".
#[test]
fn the_accounts_show_a_sid_windows_has_no_name_for_as_itself_and_say_why() {
    let speech = speech();
    let window = approved(&[GONE], &Ok(json!([null])));
    let text = card(&window, speech.operators());
    assert!(text.contains(GONE), "{text}");
    assert!(text.contains(speech.operator_unknown()), "{text}");
    assert!(
        window
            .try_find(Role::Button, &speech.operator_remove_named(GONE))
            .is_some(),
        "{text}"
    );
}

/// "shows the SIDs alone where Windows could not be asked".
#[test]
fn the_accounts_show_the_sids_alone_where_windows_could_not_be_asked() {
    let speech = speech();
    let window = approved(&[OPERATOR], &Err(Failure::of(FailureCode::InternalError)));
    let text = card(&window, speech.operators());
    assert!(text.contains(OPERATOR), "{text}");
    assert!(!text.contains(speech.operator_unknown()), "{text}");
}

// The report and the bundle.

/// The bundle of these cases: no service behind it.
fn the_bundle() -> Value {
    json!({
        "text": "HardwareCockpit diagnostic bundle\n\n===== Hardware report =====\n\nnot available: unreachable\n",
        "name": "hwcockpit-report-hwcockpit-bundle-2026-10-18.txt",
    })
}

/// Where the made-up Windows says the file went.
const SAVED_TO: &str = r"C:\Daten\hwcockpit-report-hwcockpit-bundle-2026-10-18.txt";

/// The errands since the last ask that are of this kind, with their replies.
fn errands_of(window: &mut Window, kind: impl Fn(&Errand) -> bool) -> Vec<(Errand, Reply)> {
    window
        .errands()
        .into_iter()
        .filter(|(errand, _)| kind(errand))
        .collect()
}

/// The open dialog of this heading, as it is read.
fn dialog(window: &Window, heading: &str) -> Vec<Widget> {
    let nodes = window.under(Role::Dialog, heading);
    assert!(
        !nodes.is_empty(),
        "no dialog {heading:?} in {:#?}",
        window.spoken()
    );
    nodes
}

/// The bundle asked for, and answered so.
fn bundled(window: &mut Window, answer: &Result<Value, Failure>) {
    window.press(Role::Button, speech().bundle_button());
    let asked = errands_of(window, |errand| *errand == Errand::Bundle);
    assert_eq!(asked.len(), 1);
    window.answer(asked[0].1, answer);
    window.run(2);
}

/// "Speichern" pressed in the open dialog; says the save's errand.
fn saved_from(window: &mut Window) -> (Errand, Reply) {
    window.press(Role::Button, speech().report_save());
    let asked = errands_of(window, |errand| {
        matches!(
            errand,
            Errand::SaveBundle { .. } | Errand::SaveReport { .. }
        )
    });
    assert_eq!(asked.len(), 1, "{asked:?}");
    asked.into_iter().next().unwrap_or_else(|| panic!("a save"))
}

/// The last toast: its title and hint, and whether it is a failure.
fn last_toast(window: &Window) -> Option<(String, Option<String>, bool)> {
    let receipt = window.state.toasts.receipts().last().cloned();
    let failure = window.state.toasts.failures().last().cloned();
    match (receipt, failure) {
        (Some(receipt), None) => Some((receipt.title, receipt.hint, false)),
        (None, Some(failure)) => Some((failure.title, failure.hint, true)),
        (None, None) => None,
        (Some(_), Some(_)) => panic!("a receipt and a failure"),
    }
}

/// "can be built without a service and without a right".
#[test]
fn the_bundle_can_be_built_without_a_service_and_without_a_right() {
    let speech = speech();
    let mut window = a_settings_page(Address::PLAIN);
    gone(&mut window);
    assert!(!window.find(Role::Button, speech.bundle_button()).disabled);
    bundled(&mut window, &Ok(the_bundle()));
    let nodes = dialog(&window, speech.bundle_heading());
    let text = said(&nodes);
    assert!(text.contains(speech.bundle_privacy()), "{text}");
    assert!(
        nodes.iter().any(|node| node.role == Role::Document),
        "{nodes:#?}"
    );
}

/// "saves what was shown, under the name offered, and says
/// where".
#[test]
fn the_bundle_saves_what_was_shown_under_the_name_offered_and_says_where() {
    let speech = speech();
    let mut window = a_settings_page(Address::PLAIN);
    bundled(&mut window, &Ok(the_bundle()));
    let (errand, reply) = saved_from(&mut window);
    assert_eq!(
        errand,
        Errand::SaveBundle {
            text: the_bundle()["text"].as_str().unwrap_or_default().to_owned(),
            name: the_bundle()["name"].as_str().unwrap_or_default().to_owned(),
        }
    );
    window.answer(reply, &Ok(json!(SAVED_TO)));
    assert_eq!(
        last_toast(&window),
        Some((
            speech.bundle_saved().to_owned(),
            Some(speech.exported_to(SAVED_TO)),
            false
        ))
    );
}

/// "says nothing when the system's dialog was closed without a choice".
#[test]
fn the_bundle_says_nothing_when_the_system_s_dialog_was_closed_without_a_choice() {
    let mut window = a_settings_page(Address::PLAIN);
    bundled(&mut window, &Ok(the_bundle()));
    let (_, reply) = saved_from(&mut window);
    window.answer(reply, &Ok(Value::Null));
    assert_eq!(last_toast(&window), None);
}

/// "says why the file was not written".
#[test]
fn the_bundle_says_why_the_file_was_not_written() {
    let speech = speech();
    let mut window = a_settings_page(Address::PLAIN);
    bundled(&mut window, &Ok(the_bundle()));
    let (_, reply) = saved_from(&mut window);
    window.answer(reply, &Err(Failure::of(FailureCode::WriteFailed)));
    assert_eq!(
        last_toast(&window),
        Some((
            speech.bundle_not_saved().to_owned(),
            Some(speech.bundle_problem("write_failed")),
            true
        ))
    );
}

/// "says that it could not be built, and shows no dialog".
#[test]
fn the_bundle_says_that_it_could_not_be_built_and_shows_no_dialog() {
    let speech = speech();
    let mut window = a_settings_page(Address::PLAIN);
    bundled(&mut window, &Err(Failure::of(FailureCode::InternalError)));
    assert_eq!(
        last_toast(&window),
        Some((
            speech.bundle_failed().to_owned(),
            Some(speech.bundle_problem("internal_error")),
            true
        ))
    );
    assert_eq!(window.find_all(Role::Dialog), Vec::<Widget>::new());
}

/// "leaves the report its own heading and receipt".
#[test]
fn the_report_keeps_its_own_heading_and_receipt() {
    let speech = speech();
    let mut window = a_settings_page(Address::PLAIN);
    window.press(Role::Button, speech.report_button());
    let asked = window.asked();
    let report = asked
        .iter()
        .find(|request| request.method == "diagnostics.report")
        .unwrap_or_else(|| panic!("the report asked for"));
    window.answer(
        report.reply,
        &Ok(json!({ "text": "report", "report": "k7q2m9xd" })),
    );
    let _ = dialog(&window, speech.report_heading());
    let (errand, reply) = saved_from(&mut window);
    assert_eq!(
        errand,
        Errand::SaveReport {
            text: "report".to_owned(),
            report: "k7q2m9xd".to_owned(),
        }
    );
    window.answer(reply, &Ok(json!(SAVED_TO)));
    assert_eq!(
        last_toast(&window).map(|(title, _, _)| title),
        Some(speech.report_saved().to_owned())
    );
}

/// "says what it adds, and carries three ticks, all off, each with its
/// risk", and needs neither the service nor a right.
#[test]
fn the_detailed_report_says_what_it_adds_with_three_ticks_each_with_its_risk() {
    let speech = speech();
    let window = a_settings_page(Address::PLAIN);
    let text = card(&window, speech.report_section());
    assert!(text.contains(speech.detailed_label()), "{text}");
    assert!(text.contains(speech.detailed_why()), "{text}");
    for (name, risk) in [
        (speech.detailed_load(), speech.detailed_load_risk()),
        (speech.detailed_firmware(), speech.detailed_firmware_risk()),
        (
            speech.detailed_registers(),
            speech.detailed_registers_risk(),
        ),
    ] {
        let tick = window.find(Role::CheckBox, name);
        assert_eq!(tick.toggled, Some(Toggled::False), "{name}");
        assert_eq!(tick.description.as_deref(), Some(risk), "{name}");
    }
    assert!(!window.find(Role::Button, speech.detailed_button()).disabled);
    assert_eq!(
        speech.detailed_why(),
        "Ergänzt den Bericht um eine Minute Messwerte im Sekundentakt, die rohen Antworten der Chips und Mitschnitte. Er läuft als eigenes Programm – neben dem Dienst oder ohne ihn –, und Windows fragt dafür einmal nach Administratorrechten."
    );
    assert_eq!(
        speech.detailed_load_risk(),
        "Prozessor und Arbeitsspeicher werden für einen Teil des Laufs voll ausgelastet: Der Rechner wird warm, die Lüfter werden laut. Der Lauf dauert dann zwei Minuten statt einer."
    );
    assert_eq!(
        speech.detailed_firmware_risk(),
        "Fragt die SMU des Prozessors nach ihrer Tabelle und ein nicht gelistetes ASUS-Notebook nach seinen Lüftern. Im schlimmsten Fall hängt der Rechner und muss neu gestartet werden."
    );
    assert_eq!(
        speech.detailed_registers_risk(),
        "Liest die Register des Speichercontrollers, die der Dienst nicht liest. Im schlimmsten Fall hängt der Rechner."
    );
}

/// The detailed report run and answered with its text.
fn detailed(window: &mut Window) {
    window.press(Role::Button, speech().detailed_button());
    let asked = errands_of(window, |errand| matches!(errand, Errand::Detailed { .. }));
    assert_eq!(asked.len(), 1);
    window.answer(
        asked[0].1,
        &Ok(json!({ "text": "HardwareCockpit detailed report\n", "report": "d3t41l3d" })),
    );
    window.run(2);
}

/// "shows the text before anything is saved, and saves what was shown".
#[test]
fn the_detailed_report_shows_the_text_before_anything_is_saved_and_saves_what_was_shown() {
    let speech = speech();
    let mut window = a_settings_page(Address::PLAIN);
    detailed(&mut window);
    let nodes = dialog(&window, speech.detailed_heading());
    assert!(said(&nodes).contains(speech.detailed_privacy()));
    assert_eq!(window.errands(), Vec::new());
    let (errand, reply) = saved_from(&mut window);
    assert_eq!(
        errand,
        Errand::SaveReport {
            text: "HardwareCockpit detailed report\n".to_owned(),
            report: "d3t41l3d".to_owned(),
        }
    );
    window.answer(reply, &Ok(json!(SAVED_TO)));
    assert_eq!(
        last_toast(&window),
        Some((
            speech.detailed_saved().to_owned(),
            Some(speech.exported_to(SAVED_TO)),
            false
        ))
    );
}

/// "says why the file was not written", of the detailed report.
#[test]
fn the_detailed_report_says_why_the_file_was_not_written() {
    let speech = speech();
    let mut window = a_settings_page(Address::PLAIN);
    detailed(&mut window);
    let (_, reply) = saved_from(&mut window);
    window.answer(reply, &Err(Failure::of(FailureCode::WriteFailed)));
    assert_eq!(
        last_toast(&window),
        Some((
            speech.detailed_not_saved().to_owned(),
            Some(speech.detailed_problem("write_failed", None, false)),
            true
        ))
    );
}

// The rule's card stored through
// the made-up service, which checks the thresholds against the machine's
// bounds and asks only about the warnings a change brings (ADR-0146).

/// The three fields of the card typed in, as a person would: "Eigene
/// Werte" chosen, then the entry, the distance and the hold.
fn typed(window: &mut Window, enter: &str, exit: &str, hold: &str) {
    let speech = speech();
    own(window);
    write(window, speech.rule_enter(), enter);
    write(window, speech.rule_exit(), exit);
    write(window, speech.rule_hold(), hold);
}

/// Of what the made-up service answered, the questions about the
/// configuration (the page asks for its consents on its own turns).
fn configs(answered: Vec<String>) -> Vec<String> {
    answered
        .into_iter()
        .filter(|method| method.starts_with("config."))
        .collect()
}

/// "an entry over the machine's limit comes back with the finding at its
/// field": refused by the made-up service, said in the toast, the field
/// described by the finding in its words and holding the keyboard and the
/// value, nothing applied; put right, it is stored.
#[test]
fn an_entry_over_the_machine_s_limit_comes_back_with_the_finding_at_its_field() {
    let speech = speech();
    let mut window = a_rule_page();
    typed(&mut window, "120", "12", "20");
    window.press(Role::Button, speech.rule_save());
    let asked = window.answer_from_mock();
    assert_eq!(configs(asked), ["config.get", "config.put"]);
    window.run(2);
    assert!(
        window
            .state
            .toasts
            .failures()
            .any(|toast| toast.title == "Notfallregel nicht geändert."),
    );
    let celsius = speech.locale().temperature_symbol();
    let finding =
        format!("Erlaubt sind 60 {celsius} bis 110 {celsius}; eingetragen ist 120 {celsius}.");
    let entry = field(&window, speech.rule_enter());
    assert!(
        entry
            .description
            .as_deref()
            .is_some_and(|said| said.ends_with(&finding)),
        "{entry:?}"
    );
    assert!(rule_card(&window).contains(&finding));
    assert!(entry.focused, "{:?}", window.focused());
    assert_eq!(entry.value.as_deref(), Some("120"));
    let exit = field(&window, speech.rule_exit());
    assert!(
        !exit
            .description
            .as_deref()
            .unwrap_or_default()
            .contains("eingetragen ist"),
        "{exit:?}"
    );
    assert!(rule_card(&window).contains(speech.rule_by_itself_in_force()));
    write(&mut window, speech.rule_enter(), "100");
    assert!(
        !field(&window, speech.rule_enter())
            .description
            .as_deref()
            .unwrap_or_default()
            .contains("eingetragen ist")
    );
    window.press(Role::Button, speech.rule_save());
    assert_eq!(
        configs(window.answer_from_mock()),
        ["config.get", "config.put"]
    );
    window.run(2);
    assert!(
        window
            .state
            .toasts
            .receipts()
            .any(|toast| toast.title == "Eigene Werte für die Notfallregel gespeichert."),
    );
}

/// "the thresholds are stored at the first ask although a stored curve
/// carries a warning" (`--mock-curve=falling`): one store, the document with
/// the falling curve in it, sent without accepting warnings and stored by
/// the made-up service; the receipt, nothing refused and no question; and
/// back to the machine by the same road.
#[test]
fn the_thresholds_are_stored_at_the_first_ask_although_a_stored_curve_carries_a_warning() {
    let speech = speech();
    let mut window = a_settings_page(Address {
        curve: crate::mock::address::CurveWord::Falling,
        ..MANAGE
    });
    assert!(rule_card(&window).contains(speech.rule_by_itself_in_force()));
    typed(&mut window, "98", "12", "20");
    window.press(Role::Button, speech.rule_save());
    let put = store(&mut window);
    assert!(
        put.params.get("accept_warnings").is_none(),
        "{:?}",
        put.params
    );
    assert_eq!(
        put.params["config"]["safety"]["emergency"],
        json!({ "enter_celsius": 98.0, "exit_below_kelvin": 12.0, "hold_s": 20.0 })
    );
    let curves = put.params["config"]["curves"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        curves
            .iter()
            .any(|curve| curve["name"] == "Abluft · fallend"),
        "{curves:?}"
    );
    // Handed to the made-up service, which stores it at the first ask.
    window.state.requests.put_back(put);
    assert_eq!(configs(window.answer_from_mock()), ["config.put"]);
    window.run(2);
    assert!(
        window
            .state
            .toasts
            .receipts()
            .any(|toast| toast.title == "Eigene Werte für die Notfallregel gespeichert."),
    );
    assert_eq!(window.state.toasts.failures().count(), 0);
    assert_eq!(
        window.try_find(Role::Dialog, "").map(|dialog| dialog.name),
        None
    );
    assert_eq!(window.find_all(Role::AlertDialog), Vec::<Widget>::new());
    let entry = field(&window, speech.rule_enter());
    assert_eq!(entry.value.as_deref(), Some("98"));
    // Back to the machine.
    window.press(Role::RadioButton, speech.rule_automatic());
    window.press(Role::Button, speech.rule_save());
    let back = store(&mut window);
    assert!(back.params.get("accept_warnings").is_none());
    assert!(
        back.params["config"]["safety"]
            .get("emergency")
            .is_none_or(Value::is_null)
    );
    // Stored as the service stores it: the made-up service keeps nothing a
    // page stored and would take this second store for a conflict.
    window.answer(back.reply, &Ok(json!({ "revision": 9 })));
    window.run(2);
    assert!(
        window
            .state
            .toasts
            .receipts()
            .any(|toast| toast.title == "Die Notfallregel entscheidet wieder automatisch."),
    );
}

/// ADR-0270: "Zurücknehmen" on the card of programs is one
/// `api.consents.decide` with `revoke: true` - the made-up program allowed with
/// its three sensors (`--mock-external=asks`) -, and the made-up service
/// answers it with the approval gone; the receipt says so and the list is read
/// again.
#[test]
fn a_take_back_on_the_card_is_one_request_with_revoke() {
    let speech = speech();
    let mut window = Opening {
        steps: &[crate::mock::Step::Allow],
        ..Opening::default()
    }
    .address(Address {
        external: crate::mock::address::ExternalWord::Asks,
        ..Address::PLAIN
    })
    .seconds(10)
    .page("settings")
    .size(1240.0, 3000.0)
    .open();
    let _ = window.answer_from_mock();
    window.run(2);
    assert_eq!(window.state.consents.granted.len(), 1);

    window.press(Role::Button, speech.program_revoke());
    let asked = window.asked();
    let decisions: Vec<Value> = asked
        .iter()
        .filter(|request| request.method == "api.consents.decide")
        .map(|request| request.params.clone())
        .collect();
    assert_eq!(
        decisions,
        [json!({ "id": "wasser-bruecke", "allow": false, "revoke": true })]
    );
    for request in asked {
        window.state.requests.put_back(request);
    }
    let answered = window.answer_from_mock();
    window.run(2);
    assert_eq!(
        answered
            .iter()
            .filter(|method| *method == "api.consents.decide")
            .count(),
        1,
        "one call: {answered:?}"
    );
    assert!(
        window
            .state
            .toasts
            .receipts()
            .any(|toast| toast.title == speech.program_revoked("Wasser-Brücke")),
    );
}
