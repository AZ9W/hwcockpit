// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The setup's cases that ask the drawn step, on the tests' window against
//! the made-up service: the setup opened as the palette opens it, walked to its
//! step as the pictures walk it (`pictured`), and what the case changes put
//! where the bridge would have delivered it - the layout's outputs, the
//! description's warnings and chips.
//!
//! What a step says is read off what is painted, a sentence wrapped over
//! lines its lines with a space between.

use egui::accesskit::Role;
use serde_json::json;

use super::{MEASURED_NEXT, Pictured, pictured};
use crate::bridge::{Failure, FailureCode};
use crate::testing::{Opening, Window};
use crate::words::Speech;
use crate::words::locale::Locale;

fn speech() -> Speech {
    Speech::new(Locale::restore(Some("de"), None, crate::testing::DISPLAY))
}

/// The window with the setup open at `what`, tall enough for the step.
fn a_setup(what: Pictured, with: impl FnOnce(&mut Window)) -> Window {
    let mut window = Opening::default().size(1240.0, 2000.0).open();
    let _ = window.answer_from_mock();
    with(&mut window);
    let (state, model) = (&mut window.state, &window.model);
    pictured(state, model, what, &[]);
    window.run(3);
    window
}

/// The window as one run as administrator: with the right to manage.
fn managing(window: &mut Window) {
    if let Some(connection) = window.model.connection.as_mut() {
        connection.rights.push(hwcockpit_ipc::Right::Manage);
    }
}

/// The button of the answer that no pump hangs on the port.
fn no_pump_button(window: &Window, speech: &Speech) -> crate::testing::Widget {
    window
        .find_all(Role::Button)
        .into_iter()
        .find(|button| button.name == speech.pump_ruled_out_confirm())
        .expect("the answer's button")
}

/// ADR-0263: without the right to manage the answer that no pump hangs on the
/// port is offered all the same, and says beforehand that Windows asks;
/// pressed, it is the command line's `floor <port> no-pump` run elevated -
/// nothing read or stored by the window -, the button resting while Windows
/// asks, and once it is given the port is measured, unelevated.
#[test]
fn without_manage_no_pump_is_the_command_line_s_and_the_measuring_goes_on() {
    use crate::requests::{Errand, Reply};

    let speech = speech();
    let mut window = a_setup(Pictured::Measured, |_| {});
    let painted = joined(&window);
    assert!(painted.contains(speech.needs_manage_no_pump()), "{painted}");
    let confirm = no_pump_button(&window, &speech);
    assert!(!confirm.disabled, "{confirm:?}");
    let _ = (window.errands(), window.asked());
    window.press_at(confirm.rect.center());
    let errands = window.errands();
    let [(errand, reply)] = errands.as_slice() else {
        panic!("one errand: {errands:?}");
    };
    assert_eq!(
        *errand,
        Errand::Floor {
            control: MEASURED_NEXT.to_owned(),
            change: hwcockpit_config::FloorChange::NoPump,
        }
    );
    assert!(matches!(reply, Reply::RuleOutElevated(_)), "{reply:?}");
    assert!(window.asked().is_empty(), "nothing read or stored here");
    let resting = no_pump_button(&window, &speech);
    assert!(resting.disabled, "{resting:?}");

    window.answer(*reply, &Ok(serde_json::Value::Null));
    window.run(2);
    let asked = window.asked();
    let start = asked
        .iter()
        .find(|request| request.method == "calibration.start")
        .expect("measured once it is given");
    assert_eq!(start.params["control"], MEASURED_NEXT);
}

/// ADR-0263: the step offers no start as administrator any more; a declined
/// prompt for the answer about a pump is said where its failure stands, nothing
/// is measured, and the button is offered again.
#[test]
fn a_declined_answer_about_a_pump_is_said_and_offered_again() {
    let speech = speech();
    let mut window = a_setup(Pictured::Measured, |_| {});
    assert!(!joined(&window).contains("Als Administrator neu starten"));
    let confirm = no_pump_button(&window, &speech);
    window.press_at(confirm.rect.center());
    let [(_, reply)] = window.errands()[..] else {
        panic!("one errand");
    };
    let _ = window.asked();
    window.answer(reply, &Err(Failure::of(FailureCode::Declined)));
    window.run(2);
    assert!(says(&window, &speech.floor_refusal("declined", "")));
    assert!(
        window
            .asked()
            .iter()
            .all(|request| request.method != "calibration.start")
    );
    assert!(!no_pump_button(&window, &speech).disabled);
}

/// ADR-0263: a window run as administrator stores the answer about a pump
/// itself, as before - the configuration read, no errand -, and says nothing of
/// Windows asking.
#[test]
fn with_manage_the_answer_about_a_pump_is_stored_by_the_window() {
    let speech = speech();
    let mut window = a_setup(Pictured::Measured, managing);
    assert!(!joined(&window).contains(speech.needs_manage_no_pump()));
    let confirm = no_pump_button(&window, &speech);
    let _ = (window.errands(), window.asked());
    window.press_at(confirm.rect.center());
    assert_eq!(window.errands(), Vec::new());
    let asked = window.asked();
    assert_eq!(
        asked.first().map(|request| request.method),
        Some("config.get")
    );
}

/// The role list of the made-up machine's pump, "Pumpe" on `control/3`.
fn pump_roles(window: &Window, speech: &Speech) -> crate::testing::Widget {
    window
        .find_all(Role::ComboBox)
        .into_iter()
        .find(|list| list.name.starts_with(speech.role()) && list.name.contains("control/3"))
        .expect("the pump's roles")
}

/// ADR-0263: without the right to manage a pump's role is offered all the same,
/// the step saying beforehand that Windows asks; another role chosen is the
/// command line's `floor <port> pump off` run elevated, not an answer kept for
/// the store - the list resting while Windows asks -, and the role chosen is
/// kept once it is off. A declined prompt leaves the port a pump and says so.
#[test]
fn without_manage_a_pump_s_role_is_taken_off_by_the_command_line() {
    use crate::requests::{Errand, Reply};

    let speech = speech();
    let mut window = a_setup(Pictured::Calibrate, |_| {});
    assert!(says(&window, speech.needs_manage_pump_role()));
    let roles = pump_roles(&window, &speech);
    assert!(!roles.disabled, "{roles:?}");
    let _ = window.errands();
    window.press_at(roles.rect.center());
    window.press(Role::ListBoxOption, speech.role_name("case"));
    let errands = window.errands();
    let [(errand, reply)] = errands.as_slice() else {
        panic!("one errand: {errands:?}");
    };
    let pump = errand_control(errand);
    assert!(pump.ends_with("control/3"), "{pump}");
    assert_eq!(
        *errand,
        Errand::Floor {
            control: pump.clone(),
            change: hwcockpit_config::FloorChange::PumpOff,
        }
    );
    assert!(matches!(reply, Reply::PumpTakenOff(_)), "{reply:?}");
    assert!(pump_roles(&window, &speech).disabled, "resting");
    assert_eq!(
        window
            .state
            .setup
            .role_of(&pump, &crate::setup::Machine::of(&window.model)),
        Some(hwcockpit_config::FanRole::Pump),
        "not kept before it is off"
    );

    window.answer(*reply, &Err(Failure::of(FailureCode::Declined)));
    window.run(2);
    assert!(says(&window, &speech.floor_refusal("declined", "")));
    assert_eq!(
        window
            .state
            .setup
            .role_of(&pump, &crate::setup::Machine::of(&window.model)),
        Some(hwcockpit_config::FanRole::Pump)
    );

    let roles = pump_roles(&window, &speech);
    window.press_at(roles.rect.center());
    window.press(Role::ListBoxOption, speech.role_name("case"));
    let [(_, reply)] = window.errands()[..] else {
        panic!("one errand");
    };
    window.answer(reply, &Ok(serde_json::Value::Null));
    window.run(2);
    assert!(!says(&window, &speech.floor_refusal("declined", "")));
    assert_eq!(
        window
            .state
            .setup
            .role_of(&pump, &crate::setup::Machine::of(&window.model)),
        Some(hwcockpit_config::FanRole::Case),
        "kept once it is off"
    );
}

/// ADR-0263: with the right, a pump's role chosen away is an answer of the
/// setup's as before, and no errand.
#[test]
fn with_manage_a_pump_s_role_is_an_answer_of_the_setup() {
    let speech = speech();
    let mut window = a_setup(Pictured::Calibrate, managing);
    assert!(!says(&window, speech.needs_manage_pump_role()));
    let roles = pump_roles(&window, &speech);
    let _ = window.errands();
    window.press_at(roles.rect.center());
    window.press(Role::ListBoxOption, speech.role_name("case"));
    assert_eq!(window.errands(), Vec::new());
}

/// The made-up machine's processor fan, "CPU-Lüfter": the role "CPU", and
/// nobody decided whether it may stand still (`mock/config.rs`).
const PROCESSOR: &str = "lpc/nct6779d/control/0";

/// What the configuration the window holds says of one output.
fn entry_of(window: &Window, control: &str) -> hwcockpit_config::ControlConfig {
    window
        .model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.stored.as_ref())
        .and_then(|stored| stored.0.config.controls.get(control).cloned())
        .unwrap_or_else(|| panic!("an entry for {control}"))
}

/// A role chosen in the list of the port whose identifier ends so.
fn choose(window: &mut Window, port: &str, role: &str) {
    let speech = speech();
    let list = window
        .find_all(Role::ComboBox)
        .into_iter()
        .find(|list| list.name.starts_with(speech.role()) && list.name.contains(port))
        .unwrap_or_else(|| panic!("the roles of {port}"));
    window.press_at(list.rect.center());
    window.press(Role::ListBoxOption, role);
}

/// The role "CPU" taken off the made-up machine's processor fan in the
/// setup, and the setup stored as `did` stores it on the made-up service,
/// which judges a `config.put` as the service does
/// (`hwcockpit_config::takes_a_floor_away` in `mock/service.rs`): an answer
/// of the setup's, no errand; the step says under the roles that the fan
/// keeps turning, only while the role is chosen away; stored without a
/// refusal, with the new role and "may not stand still".
fn processor_role_taken_off(mut window: Window, did: super::Did) {
    let speech = speech();
    let hint = speech.role_cpu_keeps_turning();
    assert!(!says(&window, hint), "not while it is a processor fan");
    let _ = (window.errands(), window.asked());
    choose(&mut window, "control/0", speech.role_name("case"));
    assert_eq!(window.errands(), Vec::new());
    assert!(says(&window, hint));
    choose(&mut window, "control/0", speech.role_name("cpu"));
    assert!(!says(&window, hint), "gone with the role chosen back");
    choose(&mut window, "control/0", speech.role_name("case"));
    assert!(says(&window, hint));

    if matches!(did, super::Did::Save) {
        window.state.setup.stand(3, &[], &[], None, None);
        window.state.setup.skip(super::MEASURED_FIRST);
        window.state.setup.skip(MEASURED_NEXT);
    }
    let machine = crate::setup::Machine::of(&window.model);
    super::carry_out(did, &machine, &mut window.state);
    let answered = window.answer_from_mock();
    assert!(
        answered.iter().any(|each| each == "config.put"),
        "{answered:?}"
    );
    assert!(
        answered.iter().all(|each| !each.starts_with("Floor")),
        "no command line: {answered:?}"
    );
    assert!(
        window.state.setup.save_failure.is_none(),
        "{:?}",
        window.state.setup.save_failure
    );
    let entry = entry_of(&window, PROCESSOR);
    assert_eq!(entry.role, Some(hwcockpit_config::FanRole::Case));
    assert_eq!(entry.zero_rpm_allowed, Some(false));
}

/// ADR-0271: without the right to manage, the role "CPU" taken off a port
/// nobody decided about is an answer of the setup, stored with its preset and
/// no prompt or refusal - the setup writes "may not stand still" beside the new
/// role, which takes no floor away.
#[test]
fn without_manage_the_processor_s_role_is_taken_off_and_its_fan_kept_turning() {
    processor_role_taken_off(a_setup(Pictured::Calibrate, |_| {}), super::Did::Save);
}

/// ADR-0271: a window that may manage gets the same - here stored without a
/// preset, names and roles alone.
#[test]
fn with_manage_the_processor_s_role_is_taken_off_the_same() {
    let mut window = Opening::default()
        .address(crate::mock::address::Address {
            rights: crate::mock::address::RightsWord::Manage,
            ..crate::mock::address::Address::PLAIN
        })
        .size(1240.0, 2000.0)
        .open();
    let _ = window.answer_from_mock();
    pictured(&mut window.state, &window.model, Pictured::Calibrate, &[]);
    window.run(3);
    processor_role_taken_off(window, super::Did::WithoutPreset);
}

/// ADR-0271: the step says nothing of a fan that keeps turning where a role
/// other than "CPU" is changed.
#[test]
fn another_role_changed_says_nothing_of_a_fan_kept_turning() {
    let speech = speech();
    let mut window = a_setup(Pictured::Calibrate, |_| {});
    choose(&mut window, "control/1", speech.role_name("radiator"));
    assert!(!says(&window, speech.role_cpu_keeps_turning()));
}

/// The output an errand of `floor` is for.
fn errand_control(errand: &crate::requests::Errand) -> String {
    match errand {
        crate::requests::Errand::Floor { control, .. } => control.clone(),
        other => panic!("not a floor's change: {other:?}"),
    }
}

/// Whether a sentence is painted, over as many lines as it takes.
fn says(window: &Window, sentence: &str) -> bool {
    let plain = |text: &str| text.split_whitespace().collect::<String>();
    plain(&joined(window)).contains(&plain(sentence))
}

/// Every text painted, one after the other.
fn joined(window: &Window) -> String {
    window.texts().join(" ")
}

/// The buttons a screen reader is told of, by their names.
fn buttons(window: &Window) -> Vec<String> {
    window
        .find_all(Role::Button)
        .into_iter()
        .map(|button| button.name)
        .collect()
}

/// The description's warnings made these.
fn warned(window: &mut Window, warnings: &[&str]) {
    if let Some(info) = window.model.info.as_mut() {
        info.warnings = warnings.iter().map(|code| (*code).to_owned()).collect();
    }
}

/// "brings no such group where every port may be written".
#[test]
fn brings_no_read_only_group_where_every_port_may_be_written() {
    let speech = speech();
    let read_only = speech.found_read_only().to_uppercase();
    let window = a_setup(Pictured::Hardware, |_| {});
    // The made-up card's cooler is read only until its proof.
    assert!(joined(&window).contains(&read_only));
    let window = a_setup(Pictured::Hardware, |window| {
        if let Some(layout) = window.model.layout.as_mut() {
            for control in &mut layout.controls {
                control.writable = true;
            }
        }
    });
    assert!(!joined(&window).contains(&read_only), "{}", joined(&window));
}

/// "offers nothing where the driver is in use".
#[test]
fn offers_nothing_where_the_driver_is_in_use() {
    let speech = speech();
    let window = a_setup(Pictured::Hardware, |_| {});
    let said = buttons(&window);
    assert!(
        !said.iter().any(|name| name == speech.driver_install()),
        "{said:?}"
    );
    assert!(
        !said.iter().any(|name| name == speech.driver_renew()),
        "{said:?}"
    );
}

/// "keeps the way out": "Einrichtung später fortsetzen" stays while the
/// step is held where the service takes no fan over.
#[test]
fn keeps_the_way_out() {
    let speech = speech();
    let window = a_setup(Pictured::Hardware, |window| warned(window, &["unguarded"]));
    assert!(joined(&window).contains(speech.setup_blocked()));
    assert!(!window.find(Role::Button, speech.setup_later()).disabled);
    assert!(window.find(Role::Button, speech.next()).disabled);
}

/// "goes on where nothing stands in the way": nothing said of a block, and
/// "Weiter" leads to the measuring step.
#[test]
fn goes_on_where_nothing_stands_in_the_way() {
    let speech = speech();
    let mut window = a_setup(Pictured::Hardware, |_| {});
    assert!(!joined(&window).contains(speech.setup_blocked()));
    assert!(!window.find(Role::Button, speech.next()).disabled);
    window.press(Role::Button, speech.next());
    assert_eq!(window.state.setup.step(), 2);
}

/// "says nothing where the consent is %s" - given, and not said at all - of
/// a chip written before it is proven.
#[test]
fn says_nothing_where_the_consent_is_given_or_not_said() {
    let speech = speech();
    for consent in [Some("given"), None, Some("awaiting")] {
        let window = a_setup(Pictured::Hardware, |window| {
            if let Some(chip) = window
                .model
                .info
                .as_mut()
                .and_then(|info| info.chips.first_mut())
            {
                chip.writing = Some("unproven".to_owned());
                chip.consent = consent.map(str::to_owned);
            }
        });
        assert_eq!(
            joined(&window).contains(speech.consent_waiting()),
            consent == Some("awaiting"),
            "{consent:?}"
        );
    }
}

/// "says the warning the store brings, and not that the code is unknown": the
/// answer that no pump hangs on the port, refused for a warning, is said in the
/// warning's words under its button; it was asked once, without acceptance, and
/// nothing was measured on it. The answer takes the right to manage (ADR-0225),
/// which this window has.
#[test]
fn says_the_warning_the_store_brings_and_not_that_the_code_is_unknown() {
    let speech = speech();
    let mut window = a_setup(Pictured::Measured, managing);
    let _ = window.asked();
    window.press(Role::Button, speech.pump_ruled_out_confirm());
    let read = window.asked();
    assert_eq!(
        read.iter()
            .map(|request| request.method)
            .collect::<Vec<_>>(),
        ["config.get"]
    );
    let stored = window
        .model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.stored.as_ref())
        .map(|stored| serde_json::to_value(&*stored.0).expect("a document"))
        .expect("stored");
    window.answer(read[0].reply, &Ok(stored));
    let put = window.asked();
    assert_eq!(
        put.iter().map(|request| request.method).collect::<Vec<_>>(),
        ["config.put"]
    );
    assert!(put[0].params.get("accept_warnings").is_none(), "{put:?}");
    let falls = json!({
        "path": "curves[0].points",
        "message": "the curve falls as it gets hotter: 60 % at 30 degrees, but 30 % at 60 degrees",
        "level": "warn", "code": "curve_falls",
        "params": { "cooler": 60, "hotter": 30, "unit": "percent" },
    });
    let issue: hwcockpit_config::Issue = serde_json::from_value(falls.clone()).expect("an issue");
    window.answer(
        put[0].reply,
        &Err(Failure {
            data: Some(json!({ "issues": [falls] })),
            ..Failure::of(FailureCode::NeedsConfirmation)
        }),
    );
    window.run(2);
    let said = format!(
        "Der Dienst warnt vor dieser Änderung: {} Hier lässt sie sich nicht bestätigen.",
        crate::words::issues::issue_said(&issue, speech.locale())
    );
    let painted = joined(&window);
    assert!(painted.contains(&said), "{painted}");
    assert!(!painted.contains("needs_confirmation"));
    assert!(!painted.contains(&speech.save_problem("needs_confirmation")));
    // Nothing measured on an answer the service never took.
    assert!(
        window
            .asked()
            .iter()
            .all(|request| request.method != "calibration.start")
    );
    assert!(
        window
            .state
            .calibrations
            .rule_out_failures
            .contains_key(MEASURED_NEXT)
    );
}

// The setup run a second time in front of a stored curve that carries a
// warning (ADR-0148), the way somebody goes through it - the palette, the
// three steps, the button. The steps' titles are read off what is
// painted.

/// "a second setup is stored in front of a stored curve that falls, with no
/// banner": with `--mock-curve=falling`, the setup opened from the palette,
/// walked through its first two steps with every output passed over, and
/// its third step's "Übernehmen und weiter" stores at the first ask - the
/// setup stands on its fourth step, with no alert in it. Nothing is
/// measured on the way.
#[test]
fn a_second_setup_is_stored_in_front_of_a_stored_curve_that_falls() {
    let mut window = Opening::default()
        .address(crate::mock::address::Address {
            curve: crate::mock::address::CurveWord::Falling,
            ..crate::mock::address::Address::PLAIN
        })
        .size(1240.0, 2000.0)
        .open();
    let _ = window.answer_from_mock();
    window.press(Role::Button, "Suchen oder Befehl …");
    window.type_text("Einrichtung");
    let first = window
        .find_all(Role::ListBoxOption)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("a command for the setup"));
    assert!(first.name.contains("Einrichtung"), "{first:?}");
    window.key(egui::Key::Enter);
    let _ = window.answer_from_mock();
    window.run(2);
    assert!(painted(&window, "Das steckt in deinem Rechner"));
    window.press(Role::Button, "Weiter");
    let _ = window.answer_from_mock();
    assert!(painted(&window, "Lüfter kalibrieren"));
    for _ in 0..12 {
        if window.try_find(Role::Button, "Überspringen").is_none() {
            break;
        }
        window.press(Role::Button, "Überspringen");
        let _ = window.answer_from_mock();
    }
    assert!(window.try_find(Role::Button, "Überspringen").is_none());
    window.press(Role::Button, "Weiter");
    let _ = window.answer_from_mock();
    assert!(painted(&window, "Wie soll dein Rechner klingen?"));

    window.press(Role::Button, "Übernehmen und weiter");
    let answered = window.answer_from_mock();
    window.run(2);
    assert!(
        answered.iter().any(|method| method == "config.put"),
        "{answered:?}"
    );
    // The panel's heading, painted in capitals.
    assert!(
        painted(&window, "DAS IST JETZT EINGERICHTET"),
        "{}",
        joined(&window)
    );
    assert!(!painted(&window, "Wie soll dein Rechner klingen?"));
    let alerts = window.find_all(Role::Alert);
    assert!(
        alerts.iter().all(|alert| alert.name.is_empty()),
        "{alerts:#?}"
    );
}

/// NF-014 in the setup's first step: a panel names what the emergency rules
/// watch on the made-up machine and what they do not - the processor with
/// its rule's entry, the card and the drives that are read with their own -
/// and what no rule watches, before a curve is made. The card reader, whose
/// medium can be taken out, has no rule and no line (decided on
/// 2026-11-21).
#[test]
fn the_first_step_names_what_the_emergency_rules_watch_and_what_not() {
    let speech = speech();
    let window = a_setup(Pictured::Hardware, |_| {});
    let panel = window.under(Role::Region, speech.watched_title());
    let said = panel
        .iter()
        .map(|node| node.name.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    for expected in [
        crate::watched::said(crate::watched::Guard::Rule(105.0), &*speech).as_str(),
        "NVIDIA GeForce GTX 1660 SUPER",
        crate::watched::said(crate::watched::Guard::Rule(85.0), &*speech).as_str(),
        "Samsung SSD 970 EVO Plus 500GB",
        "WDC WD30EFRX-68EUZN0",
        crate::watched::said(crate::watched::Guard::Rule(55.0), &*speech).as_str(),
    ] {
        assert!(said.contains(expected), "{expected:?} in {said}");
    }
    for absent in ["Generic STORAGE DEVICE", speech.watched_no_reading()] {
        assert!(!said.contains(absent), "{absent:?} in {said}");
    }
    let joined = joined(&window);
    let foot: String = speech
        .watched_foot()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        joined
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .contains(&foot),
        "{joined}"
    );
}

/// Whether a text is painted whole, on one line.
fn painted(window: &Window, text: &str) -> bool {
    window.texts().iter().any(|each| each == text)
}

/// What a screen reader is told of the setup: the setup a region headed by
/// its heading of the second level, the step by one of the third, each
/// panel a region headed by one of the fourth; every button named once, its painted word no text
/// of its own beside it; each list of the measuring table named by its
/// column's head and its row's, not by the text read before it.
#[test]
fn tells_the_setup_s_headings_its_panels_its_buttons_once_and_its_lists_by_their_row() {
    let speech = speech();
    let window = a_setup(Pictured::Hardware, |_| {});
    let headings: Vec<(Option<usize>, String)> = window
        .find_all(Role::Heading)
        .into_iter()
        .map(|node| (node.level, node.name))
        .collect();
    assert_eq!(
        headings,
        [
            (Some(2), speech.setup_title().to_owned()),
            (Some(3), speech.hardware_title().to_owned()),
            (Some(4), speech.found().to_owned()),
            (Some(4), speech.found_read_only().to_owned()),
            (Some(4), speech.not_found().to_owned()),
            (Some(4), speech.watched_title().to_owned()),
        ]
    );
    for region in [
        speech.setup_title(),
        speech.found(),
        speech.found_read_only(),
        speech.not_found(),
        speech.watched_title(),
    ] {
        assert!(window.try_find(Role::Region, region).is_some(), "{region}");
    }
    for button in [speech.back(), speech.next()] {
        assert_eq!(window.under(Role::Button, button), [], "{button}");
    }

    let window = a_setup(Pictured::Calibrate, |_| {});
    let lists: Vec<String> = window
        .find_all(Role::ComboBox)
        .into_iter()
        .map(|list| list.name)
        .collect();
    let first = format!("CPU-Lüfter control/0 · {}", speech.port_measured());
    assert_eq!(
        lists.get(..2),
        Some(
            &[
                format!("{} {first}", speech.role()),
                format!("{} {first}", speech.measured_by()),
            ][..]
        ),
        "{lists:#?}"
    );
}

/// The window with the setup opened by an account that has not read the
/// notice (ADR-0286).
fn untold() -> Window {
    let mut window = Opening::default().untold().size(1240.0, 1000.0).open();
    let _ = window.answer_from_mock();
    let (state, model) = (&mut window.state, &window.model);
    pictured(state, model, Pictured::Notice, &[]);
    window.run(3);
    window
}

/// What of the choices to store names a notice read.
fn notices_kept(window: &mut Window) -> Vec<crate::shell::state::Keep> {
    window
        .state
        .take_kept()
        .into_iter()
        .filter(|keep| matches!(keep, crate::shell::state::Keep::Notice(_)))
        .collect()
}

/// ADR-0286: an account that has not read the notice finds it before the
/// setup's first step - its heading, its four paragraphs, no step indicator
/// and nothing of the first step - and "Verstanden" stores the text's number
/// for the account and goes on to the first step.
#[test]
fn the_notice_stands_before_the_first_step_until_it_is_understood() {
    use crate::shell::state::Keep;

    let speech = speech();
    let mut window = untold();
    assert!(says(&window, speech.notice_title()));
    for paragraph in speech.notice_paragraphs() {
        assert!(says(&window, paragraph), "{paragraph}");
    }
    assert!(
        !says(&window, speech.hardware_title()),
        "the first step is drawn with the notice"
    );
    let [first, second, ..] = speech.setup_steps();
    assert!(
        !says(&window, first) && !says(&window, second),
        "the notice is no step and stands under no step indicator"
    );
    assert_eq!(
        buttons(&window)
            .iter()
            .filter(|name| *name == speech.notice_understood() || *name == speech.setup_later())
            .count(),
        2,
        "{:?}",
        buttons(&window)
    );
    assert!(
        notices_kept(&mut window).is_empty(),
        "stored before a press"
    );

    window.press(Role::Button, speech.notice_understood());
    window.run(3);
    assert_eq!(
        notices_kept(&mut window),
        [Keep::Notice(crate::setup::NOTICE)]
    );
    assert!(window.state.setup.open, "the setup closed with the notice");
    assert!(says(&window, speech.hardware_title()));
    assert!(!says(&window, speech.notice_title()));
}

/// ADR-0286: "Einrichtung später fortsetzen" on the notice closes the setup
/// and stores nothing, so the notice stands there again the next time the
/// setup is opened.
#[test]
fn the_notice_left_for_later_is_not_read_and_stands_there_again() {
    let speech = speech();
    let mut window = untold();
    window.press(Role::Button, speech.setup_later());
    window.run(3);
    assert!(!window.state.setup.open);
    assert_eq!(notices_kept(&mut window), []);
    assert!(window.state.notice_due());

    window.state.open_setup();
    window.run(3);
    assert!(says(&window, speech.notice_title()));
    assert!(!says(&window, speech.hardware_title()));
}

/// ADR-0286: an account that read the text as it is now begins at the first
/// step; one that read an older text, or none, is shown the notice - what
/// `ui.json` of this account holds, and nothing else.
#[test]
fn the_notice_is_shown_by_what_this_account_has_read() {
    let speech = speech();
    let opened = |read: Option<u32>| {
        let mut opening = Opening::default().size(1240.0, 1000.0);
        opening.preferences.notice_read = read;
        let mut window = opening.open();
        let _ = window.answer_from_mock();
        window.state.open_setup();
        window.run(3);
        window
    };
    let read = opened(Some(crate::setup::NOTICE));
    assert!(says(&read, speech.hardware_title()));
    assert!(!says(&read, speech.notice_title()));
    for older in [None, Some(crate::setup::NOTICE - 1)] {
        let window = opened(older);
        assert!(says(&window, speech.notice_title()), "{older:?}");
        assert!(!says(&window, speech.hardware_title()), "{older:?}");
    }
}
