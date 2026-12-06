// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The logic of the settings page's frame and its storing: what the
//! page sends, and what the window's controls do through egui's own input.

use serde_json::json;

use super::*;
use crate::requests::Request;

/// A stored configuration as `config.get` answers it.
fn stored(config: &Config) -> serde_json::Value {
    json!({ "revision": 7, "config": config })
}

/// Answers the page's last read with this configuration, and says what it
/// asked next.
fn answer_read(
    page: &mut Settings,
    read: &Request,
    config: &Config,
    toasts: &mut Toasts,
) -> Vec<Request> {
    let speech = Speech::default();
    let mut requests = Requests::default();
    page.answered(
        read.reply,
        &Ok(stored(config)),
        &mut requests,
        toasts,
        0.0,
        &speech,
    );
    requests.take()
}

/// The thresholds are stored on the revision read, the rest of the
/// document as it came; a conflict reads once more, a second one is said.
#[test]
fn the_thresholds_are_stored_on_the_revision_read_and_once_more_on_a_conflict() {
    let speech = Speech::default();
    let mut toasts = Toasts::default();
    let mut page = Settings::default();
    let mut requests = Requests::default();
    let set = Thresholds {
        enter_celsius: 98.0,
        exit_below_kelvin: 12.0,
        hold_s: 20.0,
    };
    page.write(Change::Thresholds(rule::Setting::Own(set)), &mut requests);
    let read = requests.take();
    assert_eq!(read[0].method, "config.get");
    let config = Config {
        active_profile: Some("leise".to_owned()),
        ..Config::default()
    };
    let put = answer_read(&mut page, &read[0], &config, &mut toasts);
    assert_eq!(put[0].method, "config.put");
    assert_eq!(put[0].params["base_revision"], 7);
    assert_eq!(
        put[0].params["config"]["safety"]["emergency"],
        json!({ "enter_celsius": 98.0, "exit_below_kelvin": 12.0, "hold_s": 20.0 })
    );
    assert_eq!(put[0].params["config"]["active_profile"], "leise");
    // A conflict: read once more.
    page.answered(
        put[0].reply,
        &Err(Failure::of(FailureCode::Conflict)),
        &mut requests,
        &mut toasts,
        0.0,
        &speech,
    );
    let again = requests.take();
    assert_eq!(again[0].method, "config.get");
    let put = answer_read(&mut page, &again[0], &config, &mut toasts);
    // A second conflict is said, in the card's words.
    page.answered(
        put[0].reply,
        &Err(Failure::of(FailureCode::Conflict)),
        &mut requests,
        &mut toasts,
        0.0,
        &speech,
    );
    assert_eq!(requests.take(), []);
    let failed: Vec<_> = toasts.failures().cloned().collect();
    assert_eq!(failed[0].title, "Notfallregel nicht geändert.");
    assert_eq!(
        failed[0].hint.as_deref(),
        Some(speech.rule_refusal("conflict").as_str())
    );
    assert_eq!(page.writings, Vec::new());
}

/// An approved account goes after the ones stored at that moment, and a
/// removal leaves the rest; each is said with when it takes hold.
#[test]
fn the_accounts_are_changed_on_what_is_stored_at_that_moment() {
    let speech = Speech::default();
    let mut toasts = Toasts::default();
    let mut page = Settings::default();
    let mut requests = Requests::default();
    page.write(
        Change::Operators(OperatorsChange::Approve {
            sid: "S-1-5-32-545".to_owned(),
            name: r"VORDEFINIERT\Benutzer".to_owned(),
        }),
        &mut requests,
    );
    let read = requests.take();
    let mut config = Config::default();
    config.security.operators = vec!["S-1-5-21-1000-2000-3000-1001".to_owned()];
    let put = answer_read(&mut page, &read[0], &config, &mut toasts);
    assert_eq!(
        put[0].params["config"]["security"]["operators"],
        json!(["S-1-5-21-1000-2000-3000-1001", "S-1-5-32-545"])
    );
    page.answered(
        put[0].reply,
        &Ok(json!({ "revision": 8 })),
        &mut requests,
        &mut toasts,
        0.0,
        &speech,
    );
    let said: Vec<_> = toasts.receipts().cloned().collect();
    assert_eq!(said[0].title, r"„VORDEFINIERT\Benutzer“ freigegeben.");
    // The last one taken off: no section is written.
    page.write(
        Change::Operators(OperatorsChange::Withdraw {
            sid: "S-1-5-21-1000-2000-3000-1001".to_owned(),
            name: r"PC\Bediener".to_owned(),
        }),
        &mut requests,
    );
    let read = requests.take();
    let put = answer_read(&mut page, &read[0], &config, &mut toasts);
    assert!(put[0].params["config"].get("security").is_none());
}

/// A refusal without the right is said in the card's own words.
#[test]
fn a_refusal_for_the_right_is_said_in_the_card_s_words() {
    let speech = Speech::default();
    let mut toasts = Toasts::default();
    let mut page = Settings::default();
    let mut requests = Requests::default();
    page.write(Change::Thresholds(rule::Setting::Auto), &mut requests);
    let read = requests.take();
    let put = answer_read(&mut page, &read[0], &Config::default(), &mut toasts);
    page.answered(
        put[0].reply,
        &Err(Failure::of(FailureCode::Unauthorized)),
        &mut requests,
        &mut toasts,
        0.0,
        &speech,
    );
    let failed: Vec<_> = toasts.failures().cloned().collect();
    assert_eq!(failed[0].hint.as_deref(), Some(speech.needs_manage_rule()));
}

/// Which of the three switches the service offers, and nothing from a
/// service that says nothing of them.
#[test]
fn the_switches_stand_only_where_the_service_offers_them() {
    let info = |extra: serde_json::Value| -> SystemInfo {
        let mut value = json!({
            "service": "0.1.0", "protocol": 1, "driver": { "usable": true },
            "chips": [], "warnings": [],
        });
        if let (Some(value), Some(extra)) = (value.as_object_mut(), extra.as_object()) {
            value.extend(extra.clone());
        }
        serde_json::from_value(value).expect("a description")
    };
    assert_eq!(offers(None), (false, false, false));
    assert_eq!(offers(Some(&info(json!({})))), (false, false, false));
    assert_eq!(
        offers(Some(&info(json!({
            "embedded_controller": { "listed": true, "state": "off" },
            "notebook_fans": { "listed": false, "state": "reading" },
        })))),
        (true, false, true)
    );
    assert_eq!(
        offers(Some(&info(json!({
            "notebook_fans": { "listed": false, "state": "no_interface" },
        })))),
        (false, false, false)
    );
}

/// The window against the made-up service on the settings page, 1240 px
/// wide and tall enough for the whole page (`testing.rs`).
#[cfg(feature = "mock")]
fn open(address: crate::mock::address::Address) -> crate::testing::Window {
    let mut page = crate::testing::Opening::default()
        .address(address)
        .page("settings")
        .size(1240.0, 2400.0)
        .open();
    // The window's list of programs is read as it opens, wherever it
    // stands (`consents.rs`): not this page's question.
    let asked = page.asked();
    assert!(
        asked
            .iter()
            .all(|request| request.method == "api.consents.list"),
        "{asked:?}"
    );
    page
}

/// The page through egui's own input, its controls where they stand at
/// 1240 px (measured 2026-11-29): the theme's "Dunkel" at 1134.84 by
/// 200.53, the unit's "°F" at 1161.61 by 417.98, the box of "Mit Windows
/// starten" at 1181 by 502.06, the first notification's at 1181 by 1287.3.
#[cfg(feature = "mock")]
#[test]
fn the_window_s_settings_are_chosen_through_the_page_and_stored() {
    use crate::requests::Errand;
    use crate::shell::state::Keep;
    use crate::shell::theme::ThemeChoice;
    use crate::words::locale::Unit;

    let mut page = open(crate::mock::address::Address::PLAIN);
    // Starting with Windows is asked of Windows as the page opens.
    let errands = page.state.take_errands();
    assert_eq!(errands.len(), 1);
    assert_eq!(errands[0].0, Errand::Autostart);
    page.state.answered(errands[0].1, &Ok(json!("on")));
    page.press_at(pos2(1160.0, 213.0));
    assert_eq!(page.state.theme, ThemeChoice::Dark);
    page.press_at(pos2(1177.0, 430.0));
    assert_eq!(page.state.speech.locale().unit, Unit::Fahrenheit);
    page.press_at(pos2(1187.0, 1293.0));
    assert!(!page.state.notifications.emergency);
    assert!(page.state.notifications.service_lost);
    let kept = page.state.take_kept();
    assert!(kept.contains(&Keep::Theme(ThemeChoice::Dark)), "{kept:?}");
    assert!(kept.contains(&Keep::Unit(Unit::Fahrenheit)), "{kept:?}");
    assert!(
        kept.contains(&Keep::Notifications(crate::preferences::Notifications {
            emergency: false,
            service_lost: true,
        })),
        "{kept:?}"
    );
    // The box of "Mit Windows starten": written, the box showing it.
    page.press_at(pos2(1187.0, 508.0));
    let errands = page.state.take_errands();
    assert_eq!(errands[0].0, Errand::SetAutostart(false));
}

/// With "Verwalten": "Eigene Werte" at 1101.8 by 638.4 shows the three
/// fields, and "Speichern" at 1107.11 by 984.5 reads the configuration to
/// store them on.
#[cfg(feature = "mock")]
#[test]
fn own_values_are_chosen_and_stored_through_the_page() {
    let address = crate::mock::address::Address {
        rights: crate::mock::address::RightsWord::Manage,
        ..crate::mock::address::Address::PLAIN
    };
    let mut page = open(address);
    let _ = page.state.take_errands();
    page.press_at(pos2(1148.0, 650.0));
    page.press_at(pos2(1150.0, 1000.0));
    let asked = page.state.take_requests();
    assert_eq!(asked[0].method, "config.get", "{asked:?}");
    let stored = page
        .model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.stored.as_ref())
        .map(|stored| serde_json::to_value(&*stored.0).expect("a document"))
        .expect("stored");
    page.state.answered(asked[0].reply, &Ok(stored));
    let put = page.state.take_requests();
    assert_eq!(put[0].method, "config.put");
    assert_eq!(
        put[0].params["config"]["safety"]["emergency"],
        json!({ "enter_celsius": 105.0, "exit_below_kelvin": 10.0, "hold_s": 10.0 })
    );
}
