// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The service's alarms, read as the window reads them (ADR-0105): for the
//! light and its list in the header (`shell/light.rs`, `shell/messages.rs`),
//! the outputs' cards in the overview's system state (ADR-0241,
//! `pages/overview/state/trouble_card.rs`) and the events page.
//!
//! The service raises, clears and remembers them, and every window reads
//! the same list with `system.status`. What is decided here is only how the
//! window orders them, which of them still want somebody to look, how each
//! is marked and dated, and which ways out each one offers.

use std::collections::BTreeSet;

use egui::Color32;
use hwcockpit_ipc::{Alarm, SystemInfo};

use crate::look::Palette;
use crate::model::Model;
use crate::shell::route::Page;
use crate::words::Words;

/// Whether nobody has acknowledged it yet, active or over
/// (`unacknowledged`).
pub(crate) fn unacknowledged(alarm: &Alarm) -> bool {
    alarm.state == "active_unacknowledged" || alarm.state == "cleared_unacknowledged"
}

/// Whether it still holds: every alarm on the list but one that cleared
/// while nobody acknowledged it (`active`).
pub(crate) fn active(alarm: &Alarm) -> bool {
    alarm.state != "cleared_unacknowledged"
}

/// The list with what this window has acknowledged already applied
/// (`seen`): the service has it at once, the window hears of it with the
/// next status. A number acknowledged here never becomes unacknowledged
/// again - an acknowledged alarm that clears is gone, and one that comes
/// back is a new number - so the set is safe to keep.
pub(crate) fn seen(alarms: &[Alarm], acknowledged: &BTreeSet<u64>) -> Vec<Alarm> {
    alarms
        .iter()
        .filter_map(|alarm| {
            if !acknowledged.contains(&alarm.id) || !unacknowledged(alarm) {
                return Some(alarm.clone());
            }
            active(alarm).then(|| Alarm {
                state: "active_acknowledged".to_owned(),
                ..alarm.clone()
            })
        })
        .collect()
}

/// How urgent a priority is, most urgent first; one this build does not
/// know last (`rank`).
fn rank(priority: &str) -> u8 {
    match priority {
        "high" => 0,
        "medium" => 1,
        _ => 2,
    }
}

/// The order the list shows (`ordered`): what is active before what is
/// over, then what nobody has seen, then the most urgent, then the newest.
pub(crate) fn ordered(mut alarms: Vec<Alarm>) -> Vec<Alarm> {
    alarms.sort_by(|left, right| {
        (!active(left))
            .cmp(&!active(right))
            .then((!unacknowledged(left)).cmp(&!unacknowledged(right)))
            .then(rank(&left.priority).cmp(&rank(&right.priority)))
            .then(right.since.cmp(&left.since))
    });
    alarms
}

/// The alarms in the order the list shows them, with what this window
/// acknowledged applied; none without a connection. The header's list and
/// the system state's cards read the same.
pub(crate) fn listed(model: &Model, acknowledged: &BTreeSet<u64>) -> Vec<Alarm> {
    if !model.connected {
        return Vec::new();
    }
    let alarms = model
        .status
        .as_ref()
        .map_or(&[][..], |status| status.alarms.as_slice());
    ordered(seen(alarms, acknowledged))
}

/// The output an alarm is about, or the sensor, by the name the layout
/// gives it; its identifier where the layout has none. The header's list
/// and the events page's card name it so.
pub(crate) fn name_of(model: &Model, source: Option<&str>) -> Option<String> {
    let source = source?;
    // The temperature of a graphics card's or a drive's own rule is named
    // by its device, as `system.info` describes the rule (ADR-0253): the
    // card or the drive, not the sensor of it.
    if let Some(rule) = model
        .info
        .iter()
        .flat_map(|info| &info.emergency_devices)
        .find(|rule| rule.source == source && !rule.name.is_empty())
    {
        return Some(rule.name.clone());
    }
    let layout = model.layout.as_ref();
    Some(
        layout
            .and_then(|layout| {
                layout
                    .controls
                    .iter()
                    .find(|control| control.id == source)
                    .map(|control| control.name.clone())
                    .or_else(|| {
                        layout
                            .sensors
                            .iter()
                            .find(|sensor| sensor.id == source)
                            .map(|sensor| sensor.name.clone())
                    })
            })
            .unwrap_or_else(|| source.to_owned()),
    )
}

/// The mark of an entry: its priority by shape, and a check once
/// it is over.
pub(crate) fn mark_of(alarm: &Alarm) -> &'static str {
    if !active(alarm) {
        "✓"
    } else if alarm.priority == "high" {
        "●"
    } else {
        "○"
    }
}

/// The mark's colour: the colour of alarm for a high one, amber for a
/// medium one, the good colour once it is over.
pub(crate) fn ink_of(alarm: &Alarm, palette: &Palette) -> Color32 {
    if active(alarm) {
        match alarm.priority.as_str() {
            "high" => palette.bad,
            "medium" => palette.warn,
            _ => palette.ink,
        }
    } else {
        palette.good
    }
}

/// When, as an entry says it: since when it holds, and that it was
/// acknowledged; when it cleared, once it is over.
pub(crate) fn when_of(alarm: &Alarm, words: &dyn Words) -> String {
    if !active(alarm) {
        return words.alarm_cleared(&words.moment(alarm.cleared.unwrap_or(alarm.since)));
    }
    let since = words.alarm_since(&words.moment(alarm.since));
    if alarm.state == "active_acknowledged" {
        format!("{since}, {}", words.alarm_acknowledged())
    } else {
        since
    }
}

/// The sentence under an alarm's title: what it means and what to do
/// (`alarm_consequence`). For another program's output whose hand-back did
/// not go through - the alarm carries `unreturned` - that HardwareCockpit could not
/// give it to the BIOS and the other program alone drives it, rather than
/// that HardwareCockpit gave it back (ADR-0272). For an output given up on that
/// nothing reached - the alarm carries `unreached` - that its hand-back is
/// not confirmed and full speed does not reach it (decided on 2026-11-18).
///
/// The one way the header's list and the overview's cards word it, so that
/// neither can say the hand-back happened where it did not. The tray and the
/// notification choose the same by `Urgent::of` (`standing.rs`).
pub(crate) fn consequence_of(alarm: &Alarm, words: &dyn Words) -> String {
    // A graphics card's or a drive's own rule (ADR-0253): what the rule does,
    // and what to look at without the processor - its title names the device.
    if alarm.code == "emergency" && alarm.source.is_some() {
        return format!(
            "{} {}",
            words.emergency_why(),
            words.emergency_device_action()
        );
    }
    if alarm.code == "foreign_writer" && alarm.unreturned {
        return words.foreign_unreturned_action().to_owned();
    }
    if alarm.code == "control_undriveable" && alarm.unreached {
        return words.undriveable_unreached_action().to_owned();
    }
    words.alarm_consequence(&alarm.code, &alarm.priority, alarm.duty, alarm.held_s)
}

/// A way out an entry offers (`AlarmAction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    /// The page "Ausgänge".
    Control,
    /// The curve editor.
    Curves,
    /// The processor's page.
    Processor,
    /// A graphics card's page, by its place among the graphics `system.info`
    /// lists (`Page::Graphics`).
    Graphics(usize),
    /// The page "Datenträger".
    Drives,
    /// The output taken back from a foreign writer (`controls.reclaim`).
    Reclaim,
}

/// The ways out an entry offers: at most three (ADR-0105), and only what
/// helps with that alarm - the processor page for the emergency and its lost
/// source, the outputs for a fan or a pump, the curve for a failed sensor,
/// and taking the output back for a foreign writer while that still holds. A
/// cleared alarm keeps its way to the page it is about and loses the ones
/// that would act.
///
/// The emergency of a graphics card's or a drive's own rule (ADR-0253) leads
/// to that device's page - the card's own, or the drives' - and not to the
/// processor's (decided on 2026-11-21; `device_page` in `emergency.rs`, read
/// off `info`, the service's `system.info`). Where `info` names no device for
/// the alarm's source, it leads to the outputs it holds at full, as it did
/// before.
///
/// A held bus (ADR-0220) offers the outputs, where the ones held at their last
/// duty show: nothing in the window frees the bus - ending the other program
/// does -, and taking an output back or handing it over waits for the same
/// lock.
///
/// An output given up on after its writes kept failing (ADR-0223) is taken back
/// as one another program wrote to is, while that holds. A state file the
/// service could not read has its way out in its band over every page, the
/// button behind the right to manage; nothing here.
pub(crate) fn actions_of(alarm: &Alarm, info: Option<&SystemInfo>) -> Vec<Action> {
    match alarm.code.as_str() {
        // A graphics card's or a drive's own rule (ADR-0253): its device's
        // page, not the processor's.
        "emergency" if alarm.source.is_some() => {
            let page = alarm
                .source
                .as_deref()
                .and_then(|source| crate::emergency::device_page(info, source));
            vec![match page {
                Some(Page::Graphics(index)) => Action::Graphics(index),
                Some(Page::Drives) => Action::Drives,
                _ => Action::Control,
            }]
        }
        "emergency" | "emergency_source_lost" => vec![Action::Processor],
        "sensor_failed" => vec![Action::Curves, Action::Control],
        "foreign_writer" | "control_undriveable" if active(alarm) => {
            vec![Action::Reclaim, Action::Control]
        }
        "pump_stopped" | "fan_stopped" | "foreign_writer" | "bus_held" | "control_undriveable" => {
            vec![Action::Control]
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An alarm as `an_alarm` makes one: a pump that stopped, high, nobody
    /// has acknowledged it.
    pub(crate) fn an_alarm(id: u64, code: &str, priority: &str, state: &str, since: u64) -> Alarm {
        serde_json::from_value(serde_json::json!({
            "id": id, "code": code, "priority": priority, "state": state, "since": since,
        }))
        .expect("an alarm")
    }

    fn of(id: u64, state: &str, priority: &str, since: u64) -> Alarm {
        an_alarm(id, "pump_stopped", priority, state, since)
    }

    #[test]
    fn counts_the_active_and_the_cleared_ones_nobody_acknowledged() {
        assert!(unacknowledged(&of(1, "active_unacknowledged", "high", 0)));
        assert!(unacknowledged(&of(1, "cleared_unacknowledged", "high", 0)));
        assert!(!unacknowledged(&of(1, "active_acknowledged", "high", 0)));
    }

    #[test]
    fn puts_what_holds_before_what_is_over_then_the_unseen_the_urgent_the_newest() {
        let list = ordered(vec![
            of(1, "cleared_unacknowledged", "high", 9),
            of(2, "active_acknowledged", "high", 8),
            of(3, "active_unacknowledged", "medium", 7),
            of(4, "active_unacknowledged", "high", 1),
            of(5, "active_unacknowledged", "high", 5),
        ]);
        let ids: Vec<u64> = list.iter().map(|alarm| alarm.id).collect();
        assert_eq!(ids, [5, 4, 3, 2, 1]);
    }

    #[test]
    fn applies_what_this_window_acknowledged_before_the_service_says_so() {
        let list = seen(
            &[
                of(1, "active_unacknowledged", "high", 0),
                of(2, "cleared_unacknowledged", "high", 0),
                of(3, "active_unacknowledged", "high", 0),
            ],
            &BTreeSet::from([1, 2]),
        );
        // The active one is acknowledged and stays; the cleared one is gone,
        // as it is on the service's list.
        let said: Vec<(u64, &str)> = list
            .iter()
            .map(|alarm| (alarm.id, alarm.state.as_str()))
            .collect();
        assert_eq!(
            said,
            [(1, "active_acknowledged"), (3, "active_unacknowledged")]
        );
    }

    /// ADR-0253: the emergency of a graphics card's own rule is named by the
    /// card in its title, as `system.info` names the rule's device; its
    /// sentence says what to look at without the processor. The processor's
    /// alarm, which has no source, stays as it was.
    #[test]
    fn a_device_s_emergency_names_the_device_and_not_the_processor() {
        use crate::words::Speech;
        use crate::words::locale::Locale;

        const CARD: &str = "gpu/nvidia/0/temp/core";
        let mut card = an_alarm(7, "emergency", "high", "active_unacknowledged", 0);
        card.source = Some(CARD.to_owned());
        let processor = an_alarm(8, "emergency", "high", "active_unacknowledged", 0);
        assert_eq!(actions_of(&processor, None), [Action::Processor]);

        let mut model = Model::default();
        let mut info: SystemInfo = serde_json::from_value(serde_json::json!({
            "service": "0.1.0", "protocol": hwcockpit_ipc::PROTOCOL_VERSION,
            "driver": { "usable": true }, "chips": [], "warnings": [],
        }))
        .expect("an info");
        info.emergency_devices = vec![
            serde_json::from_value(serde_json::json!({
                "source": CARD, "device": "graphics", "name": "NVIDIA GeForce GTX 1650",
                "enter_celsius": 83.0, "exit_celsius": 73.0, "hold_s": 10.0,
                "basis": "throttle",
            }))
            .expect("a rule"),
        ];
        model.info = Some(info);
        let name = name_of(&model, card.source.as_deref());
        assert_eq!(name.as_deref(), Some("NVIDIA GeForce GTX 1650"));

        let de = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let en = Speech::new(Locale::restore(Some("en"), None, "en-GB"));
        assert_eq!(
            de.alarm_title("emergency", name.as_deref()),
            "Notfall durch „NVIDIA GeForce GTX 1650“ – alle geregelten Lüfter auf 100 % oder zurück bei ihrem Gerät"
        );
        assert_eq!(
            en.alarm_title("emergency", name.as_deref()),
            "Emergency from “NVIDIA GeForce GTX 1650” – all controlled fans at 100 % or back with their device"
        );
        let said = consequence_of(&card, &*de);
        assert!(said.contains(de.emergency_device_action()), "{said}");
        assert!(!said.contains("Prozessor"), "{said}");
        assert!(consequence_of(&processor, &*de).contains(de.emergency_action()));
    }

    /// A machine with the graphics in its processor and a card of its own,
    /// the card's rule and a drive's, as `system.info` describes them.
    fn two_adapters_and_a_drive() -> SystemInfo {
        serde_json::from_value(serde_json::json!({
            "service": "0.1.0", "protocol": hwcockpit_ipc::PROTOCOL_VERSION,
            "driver": { "usable": true }, "chips": [], "warnings": [],
            "graphics": [
                { "vendor": "intel", "name": "Intel UHD Graphics 770", "integrated": true,
                  "prefix": "gpu/intel/0", "sensors": { "engines": [] } },
                { "vendor": "nvidia", "name": "NVIDIA GeForce GTX 1650", "integrated": false,
                  "prefix": "gpu/nvidia/0",
                  "sensors": { "engines": [], "temperature": "gpu/nvidia/0/temp/core" } }
            ],
            "emergency_devices": [
                { "source": "gpu/nvidia/0/temp/core", "device": "graphics",
                  "name": "NVIDIA GeForce GTX 1650", "enter_celsius": 83.0,
                  "exit_celsius": 73.0, "hold_s": 10.0, "basis": "throttle" },
                { "source": "storage/1/temp/composite", "device": "hard_disk",
                  "name": "WDC WD30EFRX", "enter_celsius": 55.0,
                  "exit_celsius": 45.0, "hold_s": 10.0, "basis": "assumed" }
            ]
        }))
        .expect("an info")
    }

    /// Decided on 2026-11-21: the alarm of a device's own rule leads to its
    /// own device's page - the card's to its page, the second graphics
    /// adapter here, the drive's to the drives' -, cleared or not; one whose
    /// device the service has not described leads to the outputs as before.
    /// The buttons say so in the pattern of "Zum Prozessor".
    #[test]
    fn a_device_s_emergency_leads_to_the_device_s_page() {
        use crate::words::Speech;
        use crate::words::locale::Locale;

        let info = two_adapters_and_a_drive();
        let of = |source: &str, state: &str| {
            let mut alarm = an_alarm(7, "emergency", "high", state, 0);
            alarm.source = Some(source.to_owned());
            alarm
        };
        for state in ["active_unacknowledged", "cleared_unacknowledged"] {
            assert_eq!(
                actions_of(&of("gpu/nvidia/0/temp/core", state), Some(&info)),
                [Action::Graphics(1)],
                "{state}"
            );
            assert_eq!(
                actions_of(&of("storage/1/temp/composite", state), Some(&info)),
                [Action::Drives],
                "{state}"
            );
        }
        assert_eq!(
            actions_of(&of("gpu/nvidia/0/temp/core", "active_unacknowledged"), None),
            [Action::Control],
            "nothing described yet"
        );
        assert_eq!(
            actions_of(
                &of("storage/7/temp/composite", "active_unacknowledged"),
                Some(&info)
            ),
            [Action::Control],
            "a device the service does not describe"
        );

        let de = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let en = Speech::new(Locale::restore(Some("en"), None, "en-GB"));
        assert_eq!(de.alarm_to_graphics(1, 2), "Zur Grafik 2");
        assert_eq!(en.alarm_to_graphics(0, 1), "Go to Graphics");
        assert_eq!(de.alarm_to_drives(), "Zu den Datenträgern");
        assert_eq!(en.alarm_to_drives(), "Go to Drives");
    }

    #[test]
    fn offers_at_most_three_ways_out_and_only_the_ones_that_help() {
        let alarm = |code: &str, state: &str| an_alarm(1, code, "high", state, 0);
        for code in [
            "emergency",
            "pump_stopped",
            "fan_stopped",
            "emergency_source_lost",
            "sensor_failed",
            "foreign_writer",
            "bus_held",
            "something_new",
        ] {
            assert!(actions_of(&alarm(code, "active_unacknowledged"), None).len() <= 3);
        }
        assert_eq!(
            actions_of(&alarm("emergency", "active_unacknowledged"), None),
            [Action::Processor]
        );
        assert_eq!(
            actions_of(&alarm("sensor_failed", "active_unacknowledged"), None),
            [Action::Curves, Action::Control]
        );
        assert_eq!(
            actions_of(&alarm("foreign_writer", "active_unacknowledged"), None),
            [Action::Reclaim, Action::Control]
        );
        // Taking back what is no longer foreign would ask for nothing.
        assert_eq!(
            actions_of(&alarm("foreign_writer", "cleared_unacknowledged"), None),
            [Action::Control]
        );
        // Nothing acts on a held bus from here; the outputs show what it
        // keeps where it was, while it lasts and after.
        for state in ["active_unacknowledged", "cleared_unacknowledged"] {
            assert_eq!(
                actions_of(&alarm("bus_held", state), None),
                [Action::Control]
            );
        }
        // An output given up on is taken back as a foreign writer's is
        // (ADR-0223); the unreadable state file has its band.
        assert_eq!(
            actions_of(&alarm("control_undriveable", "active_unacknowledged"), None),
            [Action::Reclaim, Action::Control]
        );
        assert_eq!(
            actions_of(
                &alarm("control_undriveable", "cleared_unacknowledged"),
                None
            ),
            [Action::Control]
        );
        assert_eq!(
            actions_of(&alarm("state_unreadable", "active_unacknowledged"), None),
            []
        );
        assert_eq!(
            actions_of(&alarm("something_new", "active_unacknowledged"), None),
            []
        );
    }
}
