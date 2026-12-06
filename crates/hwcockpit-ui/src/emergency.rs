// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How the emergency rule holds, read off the status (ADR-0139):
//! `hold_of`.
//!
//! An emergency is the rule moving something, and the service decides
//! which of the two it is: `emergency` of `system.status` is true only while
//! the rule holds at least one output at 100 % or back with its device, and
//! `emergency_state` goes on saying what the rule itself is doing
//! (`Board::status` in `crates/hwcockpitd/src/ipc/board.rs`). So
//! `emergency_state: "active"` beside `emergency: false` is the quiet state:
//! the processor is at the rule's threshold, the rule holds, and it has
//! nothing to move. Nothing here decides anything; it names what that pair
//! can say, for whoever tells them apart.
//!
//! `nothing_to_move`, the question before the rule holds, comes with the
//! processor's page.
//!
//! **What tripped it** ([`warmest`], [`tripped`]): the source the rule's
//! taking hold is put down to, for the emergency's notification
//! (`notify.rs`, `emergency_body`) and the band over every page
//! (`shell/alarm.rs`), which name the same one. The band says beside it the
//! rule's entry threshold and since when the emergency holds - each only
//! where the model has it, and nothing guessed in place of what it lacks.
//!
//! **A graphics card's or a drive's own rule** (ADR-0253) is an emergency
//! rule as the processor's is: while one holds and the processor's does
//! not, what tripped it is that device's temperature, with its own entry
//! ([`tripping`]), and the band's action does not name the processor
//! ([`devices_alone`]); its way leads to the device's page and its alarm's
//! too ([`device_page`], [`band_page`]; decided on 2026-11-21). The
//! overview's tag "Notfall" then explains itself by those devices and the
//! exit of one, not by the processor's ([`active_why`]).

use hwcockpit_ipc::{Layout, SystemInfo, SystemStatus};

use crate::model::Model;
use crate::shell::route::Page;
use crate::words::Words;
use crate::words::locale::Places;

/// How the rule holds, while it does (`Hold`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hold {
    /// With at least one output at 100 % or back with its device: an
    /// emergency.
    Outputs,
    /// With nothing to move: the processor is at the rule's threshold, and
    /// that is all.
    Nothing,
}

/// How the rule holds right now; nothing while it does not, and before the
/// service has answered. `emergency` is asked first and alone
/// decides the first case: a service older than the rule's state
/// (ADR-0059) says nothing in `emergency_state`, and an emergency it reports
/// is still one.
pub(crate) fn hold_of(status: Option<&SystemStatus>) -> Option<Hold> {
    let status = status?;
    if status.emergency {
        return Some(Hold::Outputs);
    }
    (status.emergency_state == "active").then_some(Hold::Nothing)
}

/// The sources of the rules the emergency is put down to, each with its
/// rule's entry where it is known: the devices' own rules that hold, or
/// stand through a gap in their reading (ADR-0253, `emergency_devices` of
/// the status and of `system.info`; decided on 2026-11-21), while the
/// processor's does not, and the processor's otherwise - while it holds,
/// and where the status names no device, as an older service's never does.
pub(crate) fn tripping<'a>(
    info: Option<&'a SystemInfo>,
    status: Option<&'a SystemStatus>,
) -> Vec<(&'a str, Option<f32>)> {
    let devices = status.map_or(&[][..], |status| status.emergency_devices.as_slice());
    let processor_holds = status.is_some_and(|status| status.emergency_state == "active");
    if !devices.is_empty() && !processor_holds {
        return devices
            .iter()
            .map(|source| {
                let entry = info
                    .into_iter()
                    .flat_map(|info| &info.emergency_devices)
                    .find(|rule| &rule.source == source)
                    .map(|rule| rule.enter_celsius);
                (source.as_str(), entry)
            })
            .collect();
    }
    info.and_then(|info| info.emergency.as_ref())
        .map(|rule| {
            rule.sources
                .iter()
                .map(|source| (source.as_str(), Some(rule.enter_celsius)))
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the emergency is a graphics card's or a drive's own alone: a
/// device's rule holds and the processor's does not (ADR-0253). The band
/// then says what to look at without naming the processor, and offers the
/// way to the device's page in place of the processor's ([`band_page`]).
pub(crate) fn devices_alone(status: Option<&SystemStatus>) -> bool {
    status.is_some_and(|status| {
        !status.emergency_devices.is_empty() && status.emergency_state != "active"
    })
}

/// What the overview's tag "Notfall" says behind its mark: the processor's
/// rule until the processor is under its exit (`rule_active_why`) - while
/// its rule holds, and where the status names no device, as an older
/// service's never does -, and while graphics cards' or drives' own rules
/// alone hold the emergency ([`devices_alone`]) those devices and, for one,
/// its exit (`rule_active_devices_why`). A device by the name `system.info`
/// gives its rule, the layout's for its temperature, or that temperature's
/// identifier, as its alarm is titled (`name_of` in `alarms.rs`); its exit
/// from `system.info`'s description of its rule, and none said where that
/// is not in hand.
pub(crate) fn active_why(model: &Model, words: &dyn Words) -> String {
    let status = model.status.as_ref();
    if !devices_alone(status) {
        return words.rule_active_why().to_owned();
    }
    let sources = status.map_or(&[][..], |status| status.emergency_devices.as_slice());
    let names: Vec<String> = sources
        .iter()
        .filter_map(|source| crate::alarms::name_of(model, Some(source)))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let exit = match sources {
        [one] => model
            .info
            .iter()
            .flat_map(|info| &info.emergency_devices)
            .find(|rule| &rule.source == one)
            .map(|rule| {
                words
                    .locale()
                    .temperature(f64::from(rule.exit_celsius), Places::default())
            }),
        _ => None,
    };
    words.rule_active_devices_why(&names, exit.as_deref())
}

/// The page of the device whose own rule watches `source` (ADR-0253;
/// decided on 2026-11-21): a graphics card's own page, "Grafik", by its place
/// among the graphics `system.info` lists - the side bar's order, one page
/// per adapter (`groups` in `shell/sidebar.rs`) -, or "Datenträger" for a
/// drive's rule. Nothing for a source `system.info` names no such device for.
pub(crate) fn device_page(info: Option<&SystemInfo>, source: &str) -> Option<Page> {
    let info = info?;
    if let Some(index) = info
        .graphics
        .iter()
        .position(|adapter| adapter.sensors.temperature.as_deref() == Some(source))
    {
        return Some(Page::Graphics(index));
    }
    info.emergency_devices
        .iter()
        .any(|rule| rule.source == source && rule.device != "graphics")
        .then_some(Page::Drives)
}

/// The page the band offers while device rules alone hold the emergency
/// ([`devices_alone`]): the first device holding that has one, in the order
/// of the status's `emergency_devices` - the cards first, as the service
/// arms them (`for_devices` in `crates/hwcockpitd/src/emergency.rs`). Nothing
/// while the processor's rule holds, where the band keeps its way to the
/// processor's page.
pub(crate) fn band_page(info: Option<&SystemInfo>, status: Option<&SystemStatus>) -> Option<Page> {
    if !devices_alone(status) {
        return None;
    }
    status?
        .emergency_devices
        .iter()
        .find_map(|source| device_page(info, source))
}

/// The source the rule's taking hold is put down to, with its reading where
/// `reading` has one for its place in the layout and its rule's entry: the
/// warmest of the sources that hold ([`tripping`]), because that is the one
/// that reached the threshold - a rule takes hold when any of its sources
/// does (ADR-0020). Named as the layout names it. The first source the
/// layout holds, then one with a reading over one without, then the warmer
/// of two readings; none where the layout holds none of them.
pub(crate) fn warmest<'a>(
    sources: &[(&str, Option<f32>)],
    layout: &'a Layout,
    reading: impl Fn(usize) -> Option<f64>,
) -> Option<(&'a str, Option<f64>, Option<f32>)> {
    let mut named: Option<(&str, Option<f64>, Option<f32>)> = None;
    for (source, entry) in sources {
        let Some((index, sensor)) = layout
            .sensors
            .iter()
            .enumerate()
            .find(|(_, sensor)| sensor.id == *source)
        else {
            continue;
        };
        let value = reading(index);
        let warmer = match (named, value) {
            (Some((_, Some(known), _)), Some(value)) => value > known,
            (Some(_), None) => false,
            (None | Some((_, None, _)), _) => true,
        };
        if warmer {
            named = Some((sensor.name.as_str(), value, *entry));
        }
    }
    named
}

/// What tripped the emergency, as the band over every page says it beside
/// its sentence: the source ([`warmest`]) with its reading, the rule's
/// entry threshold, and since when the emergency holds - "CPU-Paket 107 °C
/// ≥ 105 °C · seit 09:05:12", in the language and the unit `words` speaks.
///
/// Each part only where the model has it. The reading only from a frame
/// that is current: readings that stopped while the pipe stands are not
/// the temperature now (`Model::overdue_since`). "≥" only where the reading
/// is at or over the threshold; under it - the rule holds until every
/// source is under its exit, which lies lower - the threshold stands as a
/// part of its own (`emergency_entry`). Since when, from the emergency's
/// alarm while it is active (`since`, raised in the same pass as the
/// emergency, `looks` in `crates/hwcockpitd/src/alarms.rs`). Nothing where
/// none of them is known.
pub(crate) fn tripped(model: &Model, words: &dyn Words) -> Option<String> {
    let locale = words.locale();
    let current = model.overdue_since().is_none();
    // The processor's rule, or the devices' own that hold (ADR-0253): each
    // source with its rule's entry.
    let sources = tripping(model.info.as_ref(), model.status.as_ref());
    let warmest = model.layout.as_ref().and_then(|layout| {
        warmest(&sources, layout, |index| {
            model.now.get(index).copied().flatten().filter(|_| current)
        })
    });
    let source = warmest.map(|(name, reading, _)| (name, reading));
    let entry = match warmest {
        Some((_, _, entry)) => entry,
        // No source in the layout: the entry of the first rule named.
        None => sources.first().and_then(|(_, entry)| *entry),
    }
    .map(f64::from);
    let shown = |celsius: f64| locale.temperature(celsius, Places::default());
    let mut parts = Vec::new();
    match (source, entry) {
        (Some((name, Some(reading))), Some(entry)) if reading >= entry => {
            parts.push(format!("{name} {} ≥ {}", shown(reading), shown(entry)));
        }
        (source, entry) => {
            if let Some((name, reading)) = source {
                parts.push(reading.map_or_else(
                    || name.to_owned(),
                    |reading| format!("{name} {}", shown(reading)),
                ));
            }
            if let Some(entry) = entry {
                parts.push(words.emergency_entry(&shown(entry)));
            }
        }
    }
    let since = model
        .status
        .as_ref()
        .into_iter()
        .flat_map(|status| &status.alarms)
        .filter(|alarm| alarm.code == "emergency" && crate::alarms::active(alarm))
        .map(|alarm| alarm.since)
        .max();
    if let Some(since) = since {
        parts.push(words.alarm_since(&words.moment(since)));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A status as `a_status` writes it, with the rule's two words.
    fn a_status(emergency: bool, state: &str) -> SystemStatus {
        serde_json::from_value(serde_json::json!({
            "regulating": true, "emergency": emergency, "emergency_state": state,
            "emergency_controls": 0, "uptime_s": 0, "cycles": 0,
        }))
        .expect("a status")
    }

    #[test]
    fn the_rule_holds_with_outputs_with_nothing_or_not_at_all() {
        for state in ["armed", "unarmed", "source_lost", ""] {
            assert_eq!(hold_of(Some(&a_status(false, state))), None, "{state}");
        }
        assert_eq!(hold_of(None), None);
        assert_eq!(
            hold_of(Some(&a_status(true, "active"))),
            Some(Hold::Outputs)
        );
        assert_eq!(
            hold_of(Some(&a_status(false, "active"))),
            Some(Hold::Nothing)
        );
        // A service that names no state of the rule.
        assert_eq!(hold_of(Some(&a_status(true, ""))), Some(Hold::Outputs));
    }

    /// What tripped the emergency, as the band says it ([`tripped`]).
    mod tripped {
        use hwcockpit_ipc::{EmergencyInfo, Layout, SensorInfo, SystemInfo};

        use super::super::{devices_alone, tripped};
        use crate::model::{Clock, Model};
        use crate::words::Speech;
        use crate::words::locale::Locale;

        /// When the emergency's alarm was raised.
        const SINCE: u64 = 1_760_252_700_000;

        fn sensor(id: &str, name: &str) -> SensorInfo {
            SensorInfo {
                wiring: None,
                id: id.to_owned(),
                trust: None,
                kind: "temperature".to_owned(),
                name: name.to_owned(),
            }
        }

        /// The rule watching the package from 105 °C, the package reading
        /// `package`, the emergency's alarm active since [`SINCE`].
        fn model(package: Option<f64>) -> Model {
            let mut info: SystemInfo = serde_json::from_value(serde_json::json!({
                "service": "0.1.0", "protocol": hwcockpit_ipc::PROTOCOL_VERSION,
                "driver": { "usable": true }, "chips": [], "warnings": [],
            }))
            .expect("an info");
            info.emergency = Some(EmergencyInfo {
                sources: vec!["cpu/0/temp/package".to_owned()],
                enter_celsius: 105.0,
                exit_celsius: 95.0,
                hold_s: 10.0,
                basis: "throttle".to_owned(),
                by_itself: None,
                bounds: None,
            });
            let status = serde_json::from_value(serde_json::json!({
                "regulating": true, "emergency": true, "emergency_state": "active",
                "emergency_controls": 3, "uptime_s": 60, "cycles": 60,
                "alarms": [{
                    "id": 1, "code": "emergency", "priority": "high",
                    "state": "active_unacknowledged", "since": SINCE,
                }],
            }))
            .expect("a status");
            Model {
                connected: true,
                info: Some(info),
                status: Some(status),
                layout: Some(Layout {
                    layout: 1,
                    sensors: vec![
                        sensor("lpc/x/temp/0", "SYSTIN"),
                        sensor("cpu/0/temp/package", "CPU-Paket"),
                    ],
                    controls: vec![],
                }),
                now: vec![Some(120.0), package],
                ..Model::default()
            }
        }

        fn german() -> Speech {
            Speech::default()
        }

        /// "since 09:05:00", as `words` says the alarm's moment.
        fn since(speech: &Speech) -> String {
            speech.alarm_since(&speech.moment(SINCE))
        }

        /// "names the source, its reading at or over the threshold, and
        /// since when": the warmest of the rule's sources, not the warmest of
        /// the machine.
        #[test]
        fn names_the_source_its_reading_over_the_threshold_and_since_when() {
            let speech = german();
            assert_eq!(
                tripped(&model(Some(107.4)), &*speech),
                Some(format!("CPU-Paket 107 °C ≥ 105 °C · {}", since(&speech)))
            );
        }

        /// "puts the threshold apart where the reading is under it": the
        /// rule holds until every source is under its exit.
        #[test]
        fn puts_the_threshold_apart_where_the_reading_is_under_it() {
            let speech = german();
            assert_eq!(
                tripped(&model(Some(98.0)), &*speech),
                Some(format!(
                    "CPU-Paket 98 °C · Eintritt bei 105 °C · {}",
                    since(&speech)
                ))
            );
        }

        /// "leaves out what it does not know rather than guess": no reading,
        /// a reading from a frame that is overdue, a source the layout does
        /// not hold, no rule described, no alarm.
        #[test]
        fn leaves_out_what_it_does_not_know_rather_than_guess() {
            let speech = german();
            let entry = format!("Eintritt bei 105 °C · {}", since(&speech));
            assert_eq!(
                tripped(&model(None), &*speech),
                Some(format!("CPU-Paket · {entry}"))
            );
            let mut stale = model(Some(107.0));
            stale.heard_at = Some(0);
            stale.clock = Clock::of(|| 3_000);
            assert_eq!(
                tripped(&stale, &*speech),
                Some(format!("CPU-Paket · {entry}"))
            );
            let mut elsewhere = model(Some(107.0));
            if let Some(layout) = elsewhere.layout.as_mut() {
                layout.sensors.truncate(1);
            }
            assert_eq!(tripped(&elsewhere, &*speech), Some(entry));
            let mut undescribed = model(Some(107.0));
            undescribed.info = None;
            assert_eq!(tripped(&undescribed, &*speech), Some(since(&speech)));
            if let Some(status) = undescribed.status.as_mut() {
                status.alarms.clear();
            }
            assert_eq!(tripped(&undescribed, &*speech), None);
        }

        /// "says it in the unit and the language chosen".
        #[test]
        fn says_it_in_the_unit_and_the_language_chosen() {
            let fahrenheit = Speech::new(Locale::restore(Some("de"), Some("fahrenheit"), "de-DE"));
            assert_eq!(
                tripped(&model(Some(107.0)), &*fahrenheit),
                Some(format!(
                    "CPU-Paket 225 °F ≥ 221 °F · {}",
                    since(&fahrenheit)
                ))
            );
            let english = Speech::new(Locale::restore(Some("en"), None, "en-GB"));
            assert_eq!(
                tripped(&model(Some(98.0)), &*english),
                Some(format!(
                    "CPU-Paket 98 °C · entry at 105 °C · {}",
                    since(&english)
                ))
            );
            assert!(since(&english).starts_with("since "));
        }

        /// ADR-0253: while a graphics card's own rule holds and the
        /// processor's does not, the band names the card with its reading
        /// and its own entry - not the processor's; with the processor's
        /// rule holding beside it, the processor as before.
        #[test]
        fn names_the_card_whose_own_rule_holds() {
            const CARD: &str = "gpu/nvidia/0/temp/core";
            let speech = german();
            let mut card = model(Some(60.0));
            if let Some(info) = card.info.as_mut() {
                info.emergency_devices = vec![
                    serde_json::from_value(serde_json::json!({
                        "source": CARD, "device": "graphics", "name": "GTX 1650",
                        "enter_celsius": 83.0, "exit_celsius": 73.0, "hold_s": 10.0,
                        "basis": "throttle",
                    }))
                    .expect("a rule"),
                ];
            }
            if let Some(status) = card.status.as_mut() {
                status.emergency_state = "armed".to_owned();
                status.emergency_devices = vec![CARD.to_owned()];
            }
            if let Some(layout) = card.layout.as_mut() {
                layout.sensors.push(sensor(CARD, "GPU-Kern"));
            }
            card.now.push(Some(86.2));
            assert!(devices_alone(card.status.as_ref()));
            assert_eq!(
                tripped(&card, &*speech),
                Some(format!("GPU-Kern 86 °C ≥ 83 °C · {}", since(&speech)))
            );

            if let Some(status) = card.status.as_mut() {
                status.emergency_state = "active".to_owned();
            }
            assert!(!devices_alone(card.status.as_ref()));
            assert_eq!(
                tripped(&card, &*speech),
                Some(format!(
                    "CPU-Paket 60 °C · Eintritt bei 105 °C · {}",
                    since(&speech)
                ))
            );
        }
    }

    /// Whether the rule would have nothing to move if it took hold now
    /// (`nothing_to_move`, `processor::nothing_to_move`): yes only on the
    /// service's own word that nothing is regulated, never on silence.
    mod nothing_to_move {
        use super::*;
        use crate::processor::nothing_to_move;

        /// A status regulating or not, with the reason it gives.
        fn regulating(regulating: bool, holding: Option<&str>) -> SystemStatus {
            let mut status = serde_json::json!({
                "regulating": regulating, "emergency": false, "emergency_state": "armed",
                "uptime_s": 60, "cycles": 60,
            });
            if let Some(holding) = holding {
                status["holding"] = serde_json::json!(holding);
            }
            serde_json::from_value(status).expect("a status")
        }

        #[test]
        fn is_not_said_before_the_service_has_answered() {
            assert!(!nothing_to_move(None));
        }

        #[test]
        fn is_not_so_while_the_service_regulates() {
            assert!(!nothing_to_move(Some(&regulating(true, None))));
        }

        #[test]
        fn is_so_while_the_service_says_it_regulates_nothing_whatever_the_reason() {
            for holding in [
                Some("no_control"),
                Some("nothing_assigned"),
                Some("released"),
                None,
            ] {
                assert!(
                    nothing_to_move(Some(&regulating(false, holding))),
                    "{holding:?}"
                );
            }
        }

        #[test]
        fn goes_by_what_is_regulated_and_not_by_the_rule_which_has_its_own_answer_once_it_holds() {
            // Before the hold, on a machine that regulates nothing: yes, and
            // no hold.
            let before = regulating(false, Some("nothing_assigned"));
            assert!(nothing_to_move(Some(&before)));
            assert_eq!(hold_of(Some(&before)), None);
            // Every regulated output is with another program: the loop
            // says it regulates, so this says no; the rule holds and moves
            // nothing.
            let displaced = a_status(false, "active");
            assert!(!nothing_to_move(Some(&displaced)));
            assert_eq!(hold_of(Some(&displaced)), Some(Hold::Nothing));
        }
    }
}

/// The throttling point on the tests' window: the rule holding with nothing
/// to move (`--mock-scenario=throttling`, whose made-up service has handed
/// everything to the BIOS), with every output at 100 % (`emergency`), and on
/// an ordinary day, read on the pages that say it. "Alles ans BIOS" and
/// "Regelung wieder aufnehmen" are the made-up service switched from the one
/// scenario to the other as they leave it (`Window::readdress`). What is in
/// the colour of alarm is asked of what is painted in the boxes that say
/// alarm or notice - the band, the light, the badge - and of their edges.
#[cfg(test)]
#[cfg(feature = "mock")]
mod across_the_window {
    use egui::accesskit::Role;
    use egui::{Key, Rect};

    use crate::mock::address::{Address, OffsetWord, Scenario};
    use crate::shell::route::Page;
    use crate::testing::{Opening, Window};

    const QUIET: &str = "Prozessor an der Notfallschwelle";
    const NOTHING: &str = "auf diesem Rechner nichts zu bewegen";
    const KEPT: &str = "Die Notfallschwelle wurde überschritten – HardwareCockpit regelt keinen Ausgang, die Lüfter blieben beim BIOS.";
    const LIGHT: &str = "Meldungen anzeigen";

    fn scenario(scenario: Scenario) -> Address {
        Address {
            scenario,
            ..Address::PLAIN
        }
    }

    fn at(page: &str, address: Address) -> Window {
        let mut window = Opening::default()
            .address(address)
            .page(page)
            .size(1240.0, 1400.0)
            .open();
        window.answer_from_mock();
        window.run(2);
        window
    }

    /// Goes to a page of the window that is open, as the side bar does.
    fn go(window: &mut Window, page: Page) {
        let _ = window.state.route.go(page);
        window.run(2);
        window.answer_from_mock();
        window.run(2);
    }

    /// What is painted inside a box, one text after the other.
    fn painted_in(window: &Window, rect: Rect) -> String {
        window
            .painted()
            .into_iter()
            .filter(|(_, at)| rect.contains(at.center()))
            .map(|(text, _)| text)
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn painted(window: &Window) -> String {
        window.texts().join(" ")
    }

    /// What the header's light says.
    fn light(window: &Window) -> String {
        painted_in(window, window.find(Role::Button, LIGHT).rect)
    }

    /// The band over the page, the alert, if it stands.
    fn band(window: &Window) -> Option<String> {
        window
            .find_all(Role::Alert)
            .into_iter()
            .find(|node| node.name.to_lowercase().contains("notfall"))
            .map(|node| node.name)
    }

    /// Whether what says alarm or notice by a box - the band over the
    /// page, the header's light and the processor's badge - is painted in
    /// the colour of alarm (asked of those boxes' edges; a chart's line in
    /// `bad` is no box of alarm).
    fn red(window: &Window) -> bool {
        let bad = window.state.palette().bad;
        let mut boxes: Vec<Rect> = window
            .find_all(Role::Alert)
            .into_iter()
            .filter(|alert| !alert.name.trim().is_empty())
            .map(|alert| alert.rect)
            .collect();
        boxes.push(window.find(Role::Button, LIGHT).rect);
        boxes.extend(
            window
                .painted()
                .into_iter()
                .filter(|(text, _)| text.ends_with("Notfallschwelle"))
                .map(|(_, rect)| rect.expand(6.0)),
        );
        boxes
            .into_iter()
            .any(|rect| window.colours_in(rect).contains(&bad))
    }

    /// The overview's state: whether the tag "Notfall" stands in it.
    fn tagged(window: &Window) -> bool {
        window
            .under(Role::Main, "")
            .iter()
            .any(|node| node.role == Role::Label && node.name == "Notfall")
    }

    /// The badge in the head of the processor's card: its words' box, and
    /// the colours painted round them.
    fn badge(window: &Window, says: &str) -> Vec<egui::Color32> {
        let (_, rect) = window
            .painted()
            .into_iter()
            .find(|(text, _)| text == says)
            .unwrap_or_else(|| panic!("the badge {says:?} in {}", painted(window)));
        window.colours_in(rect.expand(6.0))
    }

    /// The service page's card "Regelung", as it is read.
    fn regulation(window: &Window) -> String {
        window
            .under(Role::Region, "Regelung")
            .iter()
            .map(|node| node.name.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// ADR-0253 across the window: while a graphics card's own rule holds
    /// the outputs and the processor's does not, the band over the page is
    /// drawn as for the processor's, says what to look at without naming
    /// the processor, offers no way to its page, and names in its row of
    /// what tripped it the card's own entry - 85 °C on the made-up card,
    /// which states no limit - and not the processor's 105. Its button leads
    /// to the card's page, "Zur Grafik" (decided on 2026-11-21).
    #[test]
    fn a_card_s_own_rule_is_said_in_the_band_by_the_card() {
        let mut window = at("overview", scenario(Scenario::Emergency));
        assert!(band(&window).is_some(), "the processor's emergency first");
        if let Some(status) = window.model.status.as_mut() {
            status.emergency_state = "armed".to_owned();
            status.emergency_devices = vec!["gpu/nvidia/0/temp/core".to_owned()];
        }
        window.run(2);
        let said = band(&window).expect("the band");
        let speech = window.state.speech;
        assert!(said.contains(speech.emergency_device_action()), "{said}");
        assert!(!said.contains(speech.emergency_action()), "{said}");
        assert_eq!(
            window.under(Role::Button, speech.alarm_to_processor()),
            [],
            "no way to the processor's page"
        );
        let painted = painted(&window);
        assert!(painted.contains("85 °C"), "{painted}");
        assert!(!painted.contains("Eintritt bei 105 °C"), "{painted}");

        window.press(Role::Button, "Zur Grafik");
        window.run(2);
        assert_eq!(window.state.route.page(), Page::Graphics(0));
    }

    /// `--mock-scenario=card-emergency` (ADR-0253), the made-up service's
    /// card over its own rule's entry and the processor cool, from the
    /// switch alone: the band over the page names what to look at without
    /// the processor, its row of what tripped it the card's reading at or
    /// over its entry of 85 °C, and its button leads to the card's page; the
    /// overview's tag explains the emergency by the card and its exit of
    /// 75 °C, not by the processor's.
    #[test]
    fn the_made_up_card_s_own_rule_holds_the_emergency() {
        let mut window = at("overview", scenario(Scenario::CardEmergency));
        let speech = window.state.speech;
        let status = window.model.status.as_ref().expect("a status");
        assert!(status.emergency);
        assert_eq!(status.emergency_state, "armed");
        let said = band(&window).expect("the band");
        assert!(said.contains(speech.emergency_device_action()), "{said}");
        assert!(!said.contains(speech.emergency_action()), "{said}");
        let painted = painted(&window);
        assert!(painted.contains("≥ 85 °C"), "{painted}");
        assert!(light(&window).contains("Notfall"), "{}", light(&window));
        assert!(tagged(&window));

        let mark = window.find(Role::Button, &speech.explanation_of(speech.emergency()));
        window.press_at(mark.rect.center());
        window.run(2);
        // Its lines one space apart, as they read.
        let sheet = window
            .in_sheet()
            .into_iter()
            .map(|node| node.name)
            .collect::<Vec<_>>()
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            sheet.contains(
                "bis „NVIDIA GeForce GTX 1660 SUPER“ unter die Austrittsschwelle von 75 °C fällt"
            ),
            "{sheet}"
        );
        assert!(!sheet.contains("bis der Prozessor"), "{sheet}");
        window.key(Key::Escape);
        window.run(2);

        window.press(Role::Button, "Zur Grafik");
        window.run(2);
        assert_eq!(window.state.route.page(), Page::Graphics(0));
    }

    /// Decided on 2026-11-21: the band of an emergency held by device rules
    /// alone leads to the page of the first device holding - the cards
    /// first, as the status lists them; a drive's to the drives' page. With
    /// the processor's rule holding beside them, the band is the
    /// processor's, with its way to the processor's page.
    #[test]
    fn the_band_of_a_device_s_emergency_leads_to_the_device_s_page() {
        let mut window = at("overview", scenario(Scenario::Emergency));
        if let Some(status) = window.model.status.as_mut() {
            status.emergency_state = "armed".to_owned();
            status.emergency_devices = vec!["storage/0/temp/composite".to_owned()];
        }
        window.run(2);
        assert_eq!(window.under(Role::Button, "Zur Grafik"), []);
        window.press(Role::Button, "Zu den Datenträgern");
        window.run(2);
        assert_eq!(window.state.route.page(), Page::Drives);

        // The card and the drive: the card's page, the first holding.
        if let Some(status) = window.model.status.as_mut() {
            status.emergency_devices = vec![
                "gpu/nvidia/0/temp/core".to_owned(),
                "storage/0/temp/composite".to_owned(),
            ];
        }
        window.run(2);
        assert_eq!(window.under(Role::Button, "Zu den Datenträgern"), []);
        window.press(Role::Button, "Zur Grafik");
        window.run(2);
        assert_eq!(window.state.route.page(), Page::Graphics(0));

        // The processor's rule beside them: the processor's band.
        if let Some(status) = window.model.status.as_mut() {
            status.emergency_state = "active".to_owned();
        }
        window.run(2);
        assert_eq!(window.under(Role::Button, "Zur Grafik"), []);
        window.press(Role::Button, "Zum Prozessor");
        window.run(2);
        assert_eq!(window.state.route.page(), Page::Processor);
    }

    /// Decided on 2026-11-21: through a gap in a card's reading in which its
    /// rule stands, the service's status keeps `emergency` - beside an
    /// `emergency_controls` of nought, the card named - while the frame
    /// says that every output follows its curve. The band stays over the
    /// page with its way to the card's page, the header's light keeps the
    /// emergency, and the outputs' page holds no output for it: the reasons
    /// are the frame's.
    #[test]
    fn the_band_stays_through_a_gap_in_the_card_s_reading() {
        const CARD: &str = "gpu/nvidia/0/temp/core";
        let gap = |window: &mut Window| {
            if let Some(status) = window.model.status.as_mut() {
                status.emergency = true;
                status.emergency_controls = Some(0);
                status.emergency_state = "armed".to_owned();
                status.emergency_devices = vec![CARD.to_owned()];
            }
            if let Some(row) = window.model.controls.as_mut() {
                for (_, why) in row.iter_mut().filter(|(_, why)| why == "emergency") {
                    *why = "curve".to_owned();
                }
            }
            window.run(2);
        };
        let held_for_it = |window: &Window| {
            window
                .under(Role::Main, "")
                .iter()
                .any(|node| node.name == "Notfall")
        };

        let mut window = at("overview", scenario(Scenario::Emergency));
        gap(&mut window);
        assert!(band(&window).is_some(), "the band stays through the gap");
        assert!(
            window.try_find(Role::Button, "Zur Grafik").is_some(),
            "its way to the card's page"
        );
        assert!(light(&window).contains("Notfall"), "{}", light(&window));

        let mut outputs = at("rules/outputs", scenario(Scenario::Emergency));
        assert!(held_for_it(&outputs), "before the gap, outputs held for it");
        gap(&mut outputs);
        assert!(
            band(&outputs).is_some(),
            "the band stays on the outputs' page"
        );
        assert!(!held_for_it(&outputs), "no output said to be held for it");
    }

    /// Decided on 2026-11-21: the alarm of a drive's own rule, in the list
    /// under the header's light, leads to the drives' page.
    #[test]
    fn the_alarm_of_a_drive_s_rule_leads_to_the_drives_page() {
        let mut window = at("overview", scenario(Scenario::Emergency));
        if let Some(status) = window.model.status.as_mut() {
            let mut alarm = crate::alarms::tests::an_alarm(
                90,
                "emergency",
                "high",
                "active_unacknowledged",
                status.alarms.first().map_or(0, |alarm| alarm.since),
            );
            alarm.source = Some("storage/0/temp/composite".to_owned());
            status.alarms.push(alarm);
        }
        window.run(2);
        window.press(Role::Button, LIGHT);
        window.run(2);
        window.press(Role::Button, "Zu den Datenträgern");
        window.run(2);
        assert_eq!(window.state.route.page(), Page::Drives);
    }

    /// "with the rule holding and nothing moved, no page has a red bar and
    /// nothing is the alarm's": on six pages the light says who has the
    /// fans, no band stands over the page, nothing is painted in the colour
    /// of alarm and nothing says "Notfall".
    #[test]
    fn with_the_rule_holding_and_nothing_moved_no_page_has_the_alarm_s_colour() {
        for page in [
            "overview",
            "hardware/cpu",
            "rules/outputs",
            "system/service",
            "events",
            "sensors",
        ] {
            let window = at(page, scenario(Scenario::Throttling));
            assert!(
                light(&window).contains("BIOS steuert alle Ausgänge"),
                "{page}: {}",
                light(&window)
            );
            assert_eq!(band(&window), None, "{page}");
            assert!(!red(&window), "{page}: in the colour of alarm");
            assert!(
                !window.texts().iter().any(|text| text == "Notfall"),
                "{page}"
            );
        }
    }

    /// The mark behind the rule's name in the strip at the processor card's
    /// foot pressed (named after the rule, `topic={RULE}`): what its sheet
    /// says, one space between its words.
    fn rule_sheet(window: &mut Window) -> String {
        let (_, name) = window
            .painted()
            .into_iter()
            .rfind(|(text, _)| text.starts_with("NOTFALLREGEL") || text == "Notfallregel")
            .unwrap_or_else(|| panic!("the rule's entry in {}", painted(window)));
        let mark = window
            .find_all(Role::Button)
            .into_iter()
            .filter(|button| button.name == "Erklärung: Notfallregel")
            .min_by(|a, b| {
                (a.rect.center() - name.right_center())
                    .length()
                    .total_cmp(&(b.rect.center() - name.right_center()).length())
            })
            .unwrap_or_else(|| panic!("the rule's mark"));
        window.press_at(mark.rect.center());
        window.run(2);
        let sheet: String = window
            .under(Role::Dialog, "Erklärung: Notfallregel")
            .iter()
            .map(|node| node.name.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let sheet = if sheet.is_empty() {
            painted(window)
        } else {
            sheet
        };
        sheet.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// "the sheet behind the active rule names the fans the band over the
    /// page names": every output at 100 %, the threshold to leave, nothing of
    /// a machine that regulates nothing, and not the band's own heading
    /// again.
    #[test]
    fn the_sheet_behind_the_active_rule_names_the_fans_the_band_names() {
        let mut window = at("hardware/cpu", scenario(Scenario::Emergency));
        let band = band(&window).unwrap_or_else(|| panic!("the band"));
        assert!(
            band.contains("alle geregelten Lüfter laufen auf 100 %"),
            "{band}"
        );
        let sheet = rule_sheet(&mut window);
        assert!(
            sheet.contains("alle geregelten Lüfter auf 100 %"),
            "{sheet}"
        );
        assert!(sheet.contains("Austrittsschwelle"), "{sheet}");
        assert!(!sheet.contains("regelt keinen Ausgang"), "{sheet}");
        assert!(!sheet.to_lowercase().starts_with("notfall "), "{sheet}");
    }

    /// "the processor's page says the quiet state in the colour of a
    /// notice, and that the rule has nothing to move": the badge in `warn`,
    /// the rule's entry ready with nothing to move, and the sheet behind its
    /// mark saying who has the fans, that this is no emergency, and the
    /// thresholds.
    #[test]
    fn the_processor_s_page_says_the_quiet_state_as_a_notice() {
        let mut window = at("hardware/cpu", scenario(Scenario::Throttling));
        let palette = window.state.palette();
        let edge = badge(&window, QUIET);
        assert!(edge.contains(&palette.warn), "{edge:?}");
        assert!(!edge.contains(&palette.bad), "{edge:?}");
        let said = painted(&window);
        assert!(said.contains(NOTHING), "{said}");
        assert!(said.contains("bereit"), "{said}");
        let sheet = rule_sheet(&mut window);
        for part in [
            "Der Prozessor steht an der Notfallschwelle.",
            "HardwareCockpit regelt keinen Ausgang, die Lüfter regelt das BIOS",
            "Ein Notfall ist das nicht.",
            "Übernahme ab",
        ] {
            assert!(sheet.contains(part), "{part} in {sheet}");
        }
        assert!(!sheet.contains("100 %"), "{sheet}");
    }

    /// "the service's page, the overview, the alarm list and the event list
    /// in the quiet state": the card "Regelung" ready with nothing to move,
    /// the overview's state with no tag, nothing on the list behind the
    /// light, and the events page's line kept, going on.
    #[test]
    fn the_service_s_page_the_overview_the_alarms_and_the_events_in_the_quiet_state() {
        let mut window = at("system/service", scenario(Scenario::Throttling));
        let said = regulation(&window);
        assert!(
            said.contains(&format!("bereit – {QUIET}, {NOTHING}")),
            "{said}"
        );
        assert!(
            !said.contains("aktiv –") && !said.contains("100 %"),
            "{said}"
        );
        go(&mut window, Page::Overview);
        assert!(painted(&window).contains("Systemzustand"));
        assert!(!tagged(&window));
        window.press(Role::Button, LIGHT);
        window.run(2);
        assert!(
            painted(&window).contains("Kein Alarm."),
            "{}",
            painted(&window)
        );
        window.key(Key::Escape);
        window.run(2);
        go(&mut window, Page::Events);
        // The line as the list tells it, or else as it is painted.
        let mut lines: Vec<String> = window
            .under(Role::Main, "")
            .into_iter()
            .filter(|node| node.role == Role::ListItem && node.name.contains(KEPT))
            .map(|node| node.name)
            .collect();
        if lines.is_empty() && painted(&window).contains(KEPT) {
            lines.push(painted(&window));
        }
        assert_eq!(lines.len(), 1, "{}", painted(&window));
        assert!(lines[0].contains("läuft noch"), "{lines:?}");
    }

    /// "with something moved everything is as before: one red bar, the
    /// light, the alarm, the tag and a hot processor".
    #[test]
    fn with_something_moved_the_emergency_is_said_everywhere() {
        let mut window = at("hardware/cpu", scenario(Scenario::Emergency));
        let said = band(&window).unwrap_or_else(|| panic!("the band"));
        assert!(
            said.contains("alle geregelten Lüfter laufen auf 100 %"),
            "{said}"
        );
        assert!(red(&window));
        assert!(light(&window).contains("Notfall"), "{}", light(&window));
        let palette = window.state.palette();
        let hot = window
            .painted()
            .into_iter()
            .find(|(text, _)| text.ends_with("Notfallschwelle") && text != QUIET)
            .map_or_else(
                || panic!("the badge in {}", painted(&window)),
                |(text, _)| text,
            );
        assert!(badge(&window, &hot).contains(&palette.bad));
        assert!(painted(&window).contains("aktiv"));
        assert!(!painted(&window).contains(NOTHING));
        go(&mut window, Page::Service);
        assert!(band(&window).is_some());
        assert!(
            regulation(&window).contains("aktiv – alle geregelten Lüfter laufen auf 100 %"),
            "{}",
            regulation(&window)
        );
        go(&mut window, Page::Overview);
        assert!(band(&window).is_some());
        assert!(tagged(&window), "{:#?}", window.spoken());
        window.press(Role::Button, LIGHT);
        window.run(2);
        assert!(
            painted(&window).contains("Notfall – alle geregelten Lüfter auf 100 %"),
            "{}",
            painted(&window)
        );
    }

    /// "the band names what tripped it, under its alert": the source with
    /// its reading and the threshold, and since when, painted in the band
    /// and read where it stands; the alert's words what they were, so that
    /// a reading that changes does not say the alert again.
    #[test]
    fn the_band_names_what_tripped_it_under_its_alert() {
        let window = at("overview", scenario(Scenario::Emergency));
        let speech = window.state.speech;
        let said = super::tripped(&window.model, &*speech)
            .unwrap_or_else(|| panic!("what tripped it, on the made-up machine"));
        assert!(said.starts_with("CPU Package "), "{said}");
        assert!(
            said.contains(" °C ≥ ") || said.contains("Eintritt bei"),
            "{said}"
        );
        assert!(said.contains(" · seit "), "{said}");
        let alert = window
            .find_all(Role::Alert)
            .into_iter()
            .find(|node| node.name.to_lowercase().contains("notfall"))
            .unwrap_or_else(|| panic!("the band"));
        let (_, line) = window
            .painted()
            .into_iter()
            .find(|(text, _)| *text == said)
            .unwrap_or_else(|| panic!("{said} painted in {}", painted(&window)));
        assert!(
            line.min.y >= alert.rect.max.y,
            "{line:?} under {:?}",
            alert.rect
        );
        assert!(!alert.name.contains(" · seit "), "{}", alert.name);
        assert!(
            alert.name.contains(speech.emergency_why()),
            "{}",
            alert.name
        );
        assert!(
            alert.name.contains(speech.emergency_action()),
            "{}",
            alert.name
        );
        assert!(
            window
                .widgets()
                .iter()
                .any(|widget| widget.role == Role::Label && widget.name == said),
            "{:#?}",
            window.spoken()
        );
    }

    /// "the control: an ordinary day has neither the alarm's colour nor the
    /// quiet state".
    #[test]
    fn an_ordinary_day_has_neither_the_alarm_s_colour_nor_the_quiet_state() {
        let mut window = at("hardware/cpu", Address::PLAIN);
        assert_eq!(band(&window), None);
        assert!(!red(&window));
        let palette = window.state.palette();
        let calm = window
            .painted()
            .into_iter()
            .find(|(text, _)| text.ends_with("unter der Notfallschwelle"))
            .map_or_else(
                || panic!("the badge in {}", painted(&window)),
                |(text, _)| text,
            );
        let edge = badge(&window, &calm);
        assert!(!edge.contains(&palette.bad) && !edge.contains(&palette.warn));
        let said = painted(&window);
        assert!(said.contains("Übernahme ab"), "{said}");
        assert!(!said.contains(NOTHING));
        go(&mut window, Page::Service);
        assert!(regulation(&window).contains("bereit – Übernahme ab"));
    }

    /// "handing everything to the BIOS ends the emergency on every page at
    /// once, and taking it back begins one": the release asked of the
    /// service, and with everything at the BIOS the band, the light's
    /// emergency and the tag gone on every page while the processor's page
    /// says the quiet state; taken back, the emergency again. The cleared
    /// alarm waiting to be seen and the events page's two stretches are
    /// the running made-up service's to keep (`MadeUp::follow_the_rule`),
    /// which this one, switched between two scenarios, has not lived
    /// through; they are held by `mock/service.rs`.
    #[test]
    fn everything_to_the_bios_ends_the_emergency_and_taking_it_back_begins_one() {
        let mut window = at("system/service", scenario(Scenario::Emergency));
        assert!(band(&window).is_some());
        assert!(regulation(&window).contains("aktiv – alle geregelten Lüfter laufen auf 100 %"));
        // At once, with no question (ADR-0244).
        window.press(Role::Button, "Alles ans BIOS");
        let asked = window.answer_from_mock();
        assert!(
            asked.iter().any(|method| method == "controls.release_all"),
            "{asked:?}"
        );
        window.readdress(scenario(Scenario::Throttling));
        window.answer_from_mock();
        window.run(2);
        assert_eq!(band(&window), None);
        assert!(regulation(&window).contains(&format!("bereit – {QUIET}, {NOTHING}")));
        assert!(!light(&window).contains("Notfall"));
        go(&mut window, Page::Processor);
        assert_eq!(band(&window), None);
        let palette = window.state.palette();
        assert!(badge(&window, QUIET).contains(&palette.warn));
        assert!(painted(&window).contains(NOTHING));
        go(&mut window, Page::Overview);
        assert_eq!(band(&window), None);
        go(&mut window, Page::Service);
        window.press(Role::Button, "Regelung wieder aufnehmen");
        let asked = window.answer_from_mock();
        assert!(
            asked.iter().any(|method| method == "controls.resume"),
            "{asked:?}"
        );
        window.readdress(scenario(Scenario::Emergency));
        window.answer_from_mock();
        window.run(2);
        assert!(band(&window).is_some());
        assert!(regulation(&window).contains("aktiv – alle geregelten Lüfter laufen auf 100 %"));
        assert!(light(&window).contains("Notfall"));
        go(&mut window, Page::Processor);
        let hot = window
            .painted()
            .into_iter()
            .find(|(text, _)| text.ends_with("Notfallschwelle"))
            .map(|(text, _)| text)
            .unwrap_or_default();
        assert_ne!(hot, QUIET);
        assert!(badge(&window, &hot).contains(&palette.bad));
    }

    /// "the processor's page follows a throttling point that moves, and the
    /// events page says so": under `--mock-offset=late` the made-up firmware
    /// gives the processor its offset a minute in, the row "Drosselpunkt"
    /// follows without a reload, and the events page words the notice.
    #[test]
    fn the_processor_s_page_follows_a_throttling_point_that_moves() {
        let mut window = Opening::default()
            .address(Address {
                offset: OffsetWord::Late,
                ..Address::PLAIN
            })
            .page("hardware/cpu")
            .size(1240.0, 2600.0)
            .open();
        window.answer_from_mock();
        // The row "Drosselpunkt" among the processor's facts: the figure on
        // its line or under it.
        let point = |window: &Window| -> String {
            let painted = window.painted();
            let Some(at) = painted
                .iter()
                .position(|(text, _)| text.eq_ignore_ascii_case("Drosselpunkt"))
            else {
                return String::new();
            };
            let row = painted[at].1;
            painted
                .iter()
                .filter(|(text, rect)| {
                    rect.center().y > row.min.y
                        && rect.min.y < row.max.y + 30.0
                        && rect.min.x >= row.min.x - 1.0
                        && text.ends_with("°C")
                })
                .min_by(|a, b| {
                    (a.1.center() - row.center())
                        .length()
                        .total_cmp(&(b.1.center() - row.center()).length())
                })
                .map(|(text, _)| text.clone())
                .unwrap_or_default()
        };
        assert_eq!(point(&window), "110 °C", "{}", painted(&window));
        window.pass_to(66.0);
        assert_eq!(point(&window), "92 °C", "{}", painted(&window));
        go(&mut window, Page::Events);
        assert!(
            painted(&window).contains(
                "Der Drosselpunkt des Prozessors hat sich von 110 °C auf 92 °C verschoben (TCC-Offset 18 K) – die Notfallregel und die Anzeige folgen ihm."
            ),
            "{}",
            painted(&window)
        );
    }
}
