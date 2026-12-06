// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The overview's mounted cases, the page pressed through: the band of the
//! system state - its warnings, alarms, parts, emergency, board, outputs,
//! profile switch and switch to the BIOS -, the grid and what it draws at
//! all, the list of the board's values, a small reading, the setup's offer,
//! the processor's card, a drive's card and the charts.
//!
//! Each case runs on the tests' window (`testing.rs`) against the made-up
//! service, with what the fixtures build put where the bridge would have
//! delivered it: the status, the
//! description's warnings, driver and chips, the session's rights, the
//! stored configuration (`a_config`, read as the bridge reads it,
//! `Profiles::of`), the layout's sensors and outputs and the frame's
//! readings. Where the band is handed a record worked out by the view - a
//! card's held output, the board's value - the case puts in place what the
//! view works it out from, and the band works it out as the window does.
//!
//! The band is read as a screen reader is told it: every node from its
//! name to the first card of the hardware's row; a sentence wrapped over
//! several lines is the lines read one after the other. The sentence behind
//! a mark is read out of the sheet the mark opens. Which parts the band
//! lays out is asked of the band's layout (`state::parts_of`).

use egui::accesskit::Role;
use hwcockpit_ipc::{ConfigResult, Right, SystemStatus};
use serde_json::{Value, json};

use super::state::parts_of;
use crate::bridge::Profiles;
use crate::contents::tests::{a_config, a_profile};
use crate::shell::route::Page;
use crate::testing::{Opening, Widget, Window, is_mark};
use crate::words::Speech;
use crate::words::locale::Locale;

/// The width the band's parts are laid out at in these cases: the page's
/// column in a window of 1240 with the side bar open.
const BAND_WIDTH: f32 = 1000.0;

fn speech() -> Speech {
    Speech::new(Locale::restore(Some("de"), None, crate::testing::DISPLAY))
}

/// The overview, tall enough for the band, the hardware's row and the
/// hour to stand in the window; the questions it asks as it opens left
/// unanswered.
fn an_overview(opening: Opening) -> Window {
    let mut window = opening.size(1240.0, 2000.0).open();
    let _ = window.asked();
    window
}

/// `parts` laid over `base`, as the fixtures' `...parts` does.
fn over(mut base: Value, parts: Value) -> Value {
    if let (Some(base), Value::Object(parts)) = (base.as_object_mut(), parts) {
        base.extend(parts);
    }
    base
}

/// Regulating, no emergency, a minute of sixty cycles.
fn a_status(parts: Value) -> SystemStatus {
    let status = over(
        json!({
            "regulating": true, "emergency": false, "emergency_state": "armed",
            "uptime_s": 60, "cycles": 60,
        }),
        parts,
    );
    serde_json::from_value(status).expect("a status")
}

/// A case fan that stopped, nobody has acknowledged it.
fn an_alarm(parts: Value) -> Value {
    over(
        json!({
            "id": 1, "code": "fan_stopped", "priority": "medium",
            "state": "active_unacknowledged", "since": 1_760_252_700_000_u64,
            "source": "mock/control/1", "duty": 60, "start": 40, "held_s": 20,
        }),
        parts,
    )
}

/// The status made this one, or none.
fn with_status(window: &mut Window, status: Option<SystemStatus>) {
    window.model.status = status;
    window.run(2);
}

/// The description's warnings made these.
fn with_warnings(window: &mut Window, codes: &[&str]) {
    if let Some(info) = window.model.info.as_mut() {
        info.warnings = codes.iter().map(|code| (*code).to_owned()).collect();
    }
    window.run(2);
}

/// The session's rights made these.
fn with_rights(window: &mut Window, rights: &[Right]) {
    if let Some(connection) = window.model.connection.as_mut() {
        connection.rights = rights.to_vec();
    }
    window.run(2);
}

/// The stored configuration made `parts` over `a_config`, read as the bridge
/// reads it.
fn with_config(window: &mut Window, parts: Value) {
    let config = a_config(parts);
    let read = ConfigResult {
        revision: config.revision,
        config,
        withheld: Vec::new(),
        board: None,
    };
    window.model.profiles = Some(Profiles::of(&read));
    window.run(2);
}

/// Two profiles, "Leise" in force.
fn two_profiles() -> Value {
    json!({
        "profiles": [
            a_profile("quiet", json!({}), "Leise"),
            a_profile("fast", json!({}), "Leistung"),
        ],
        "active_profile": "quiet",
    })
}

/// One profile, "Leise", in force.
fn one_profile() -> Value {
    json!({
        "profiles": [a_profile("quiet", json!({}), "Leise")],
        "active_profile": "quiet",
    })
}

/// No frame of the layout yet: no output held to draw a card of.
fn no_frame(window: &mut Window) {
    window.model.controls = None;
    window.run(2);
}

/// No temperature read: no warmest reading.
fn no_temperature(window: &mut Window) {
    let model = &mut window.model;
    for (sensor, now) in model.sensors.iter().zip(model.now.iter_mut()) {
        if sensor.kind == "temperature" {
            *now = None;
        }
    }
    window.run(2);
}

/// A text with its runs of white space made one space each.
fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a screen reader is told of the band, in its order: from the band's
/// name to the first card of the hardware's row, or to the hour where there
/// is none.
fn band(window: &Window) -> Vec<Widget> {
    let speech = speech();
    let opens = speech.open_page("\u{0}");
    let opens = opens.split('\u{0}').next().unwrap_or_default().to_owned();
    let all = window.widgets();
    let start = all
        .iter()
        .position(|each| each.role == Role::Label && each.name == speech.system_state())
        .unwrap_or_else(|| panic!("the band in {:#?}", window.spoken()));
    let rest = &all[start..];
    let end = rest
        .iter()
        .position(|each| {
            (each.role == Role::Link && each.name.starts_with(&opens))
                || each.role == Role::RadioGroup
                || each.role == Role::ContentInfo
        })
        .unwrap_or(rest.len());
    rest[..end].to_vec()
}

/// Everything the band says, one space between its nodes.
fn said(window: &Window) -> String {
    plain(
        &band(window)
            .iter()
            .map(|each| each.name.as_str())
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// The nodes as role and name, for a failure to print.
fn shown(nodes: &[Widget]) -> Vec<(Role, &str)> {
    nodes
        .iter()
        .map(|each| (each.role, each.name.as_str()))
        .collect()
}

/// Where a sentence stands among `nodes`: the first and the last of the
/// lines it is read in, one after the other.
fn said_at(nodes: &[Widget], sentence: &str) -> Option<(usize, usize)> {
    let want = plain(sentence);
    for first in 0..nodes.len() {
        let mut joined = String::new();
        for (last, node) in nodes.iter().enumerate().skip(first) {
            if node.role != Role::Label {
                break;
            }
            // A line that ends on a hyphen goes on without a space.
            if !joined.ends_with('-') {
                joined.push(' ');
            }
            joined.push_str(&node.name);
            let got = plain(&joined);
            if got == want {
                return Some((first, last));
            }
            if !want.starts_with(&got) {
                break;
            }
        }
    }
    None
}

/// Where the first node of this role and name stands among `nodes`.
fn at(nodes: &[Widget], role: Role, name: &str) -> Option<usize> {
    nodes
        .iter()
        .position(|each| each.role == role && each.name == name)
}

/// Where the first label that says `word` in any case stands among
/// `nodes`: the band's names are painted in capitals.
fn word_at(nodes: &[Widget], word: &str) -> Option<usize> {
    nodes.iter().position(|each| {
        each.role == Role::Label && each.name.to_lowercase() == word.to_lowercase()
    })
}

/// The marks among `nodes` that open an explanation, by where they stand.
fn marks(nodes: &[Widget]) -> Vec<usize> {
    let speech = speech();
    nodes
        .iter()
        .enumerate()
        .filter(|(_, each)| each.role == Role::Button && is_mark(&*speech, &each.name))
        .map(|(index, _)| index)
        .collect()
}

/// What the open sheet of a mark says, its lines joined.
fn sheet(window: &Window) -> String {
    plain(
        &window
            .in_sheet()
            .iter()
            .map(|each| each.name.as_str())
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// The band's node at `index`, pressed where it stands.
fn press_in_band(window: &mut Window, index: usize) {
    let at = band(window)[index].rect.center();
    window.press_at(at);
}

/// The questions put since the last ask that change what the service
/// does, by their method: those about the outputs and the profiles, and
/// not what a page reads on its own clock.
fn methods(window: &mut Window) -> Vec<&'static str> {
    window
        .asked()
        .into_iter()
        .map(|request| request.method)
        .filter(|method| {
            method.starts_with("controls.")
                || method.starts_with("profiles.")
                || *method == "config.put"
        })
        .collect()
}

/// "a warning in the overview's state".
mod warnings {
    use super::*;

    /// "carries its reason behind a mark, where there is one": the second
    /// code has no reason, and no mark that would open on nothing.
    #[test]
    fn carries_its_reason_behind_a_mark_where_there_is_one() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_warnings(&mut window, &["emergency_unarmed", "something_new"]);

        let nodes = band(&window);
        let (_, first) = said_at(&nodes, &speech.warning("emergency_unarmed"))
            .unwrap_or_else(|| panic!("the first warning in {:?}", shown(&nodes)));
        let (second, last) = said_at(&nodes, &speech.warning("something_new"))
            .unwrap_or_else(|| panic!("the second warning in {:?}", shown(&nodes)));
        let end = word_at(&nodes, speech.profile()).unwrap_or(nodes.len());
        let marks = marks(&nodes);
        assert_eq!(
            marks
                .iter()
                .filter(|mark| **mark > first && **mark < second)
                .count(),
            1,
            "{:?}",
            shown(&nodes)
        );
        assert!(
            marks.iter().all(|mark| *mark < last || *mark > end),
            "{:?}",
            shown(&nodes)
        );
    }

    /// "opens on the whole of the reason".
    #[test]
    fn opens_on_the_whole_of_the_reason() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_warnings(&mut window, &["unguarded"]);
        let nodes = band(&window);
        let (_, last) = said_at(&nodes, &speech.warning("unguarded")).expect("the warning");
        let mark = marks(&nodes)
            .into_iter()
            .find(|mark| *mark > last)
            .expect("its mark");

        press_in_band(&mut window, mark);

        let why = speech.warning_why("unguarded").expect("a reason");
        assert!(sheet(&window).contains(&plain(why)), "{}", sheet(&window));
    }

    /// "puts the button that installs the driver in the row of the
    /// driver's warning, and in no other" (ADR-0013, F-046).
    #[test]
    fn puts_the_button_that_installs_the_driver_in_the_row_of_the_driver_s_warning_and_in_no_other()
    {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_warnings(&mut window, &["driver_unavailable", "emergency_unarmed"]);

        let nodes = band(&window);
        let (first, _) = said_at(&nodes, &speech.warning("driver_unavailable")).expect("one");
        let (second, _) = said_at(&nodes, &speech.warning("emergency_unarmed")).expect("two");
        let installs: Vec<usize> = nodes
            .iter()
            .enumerate()
            .filter(|(_, each)| each.role == Role::Button && each.name == speech.driver_install())
            .map(|(index, _)| index)
            .collect();
        assert_eq!(installs.len(), 1, "{:?}", shown(&nodes));
        assert!(
            installs[0] > first && installs[0] < second,
            "{:?}",
            shown(&nodes)
        );
    }

    /// "renews a driver that is too old, with the two versions under the
    /// warning".
    #[test]
    fn renews_a_driver_that_is_too_old_with_the_two_versions_under_the_warning() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        if let Some(info) = window.model.info.as_mut() {
            info.driver.installed = Some("2.1.0.0".to_owned());
            info.driver.minimum = Some("2.2.0.0".to_owned());
        }
        with_warnings(&mut window, &["driver_outdated"]);

        let nodes = band(&window);
        let (_, last) = said_at(&nodes, &speech.warning("driver_outdated"))
            .unwrap_or_else(|| panic!("the warning in {:?}", shown(&nodes)));
        let versions = at(
            &nodes,
            Role::Label,
            &speech.driver_versions("2.1.0.0", "2.2.0.0"),
        )
        .unwrap_or_else(|| panic!("the versions in {:?}", shown(&nodes)));
        let renew = at(&nodes, Role::Button, speech.driver_renew())
            .unwrap_or_else(|| panic!("the button in {:?}", shown(&nodes)));
        assert!(last < versions && versions < renew, "{:?}", shown(&nodes));
    }

    /// "says no versions where the service names only one of them".
    #[test]
    fn says_no_versions_where_the_service_names_only_one_of_them() {
        let mut window = an_overview(Opening::default());
        if let Some(info) = window.model.info.as_mut() {
            info.driver.installed = Some("2.1.0.0".to_owned());
            info.driver.minimum = None;
        }
        with_warnings(&mut window, &["driver_outdated"]);

        assert!(!said(&window).contains("2.1.0.0"), "{}", said(&window));
    }
}

/// "the alarms in the overview's state" (ADR-0105).
mod alarms {
    use super::*;

    /// "counts what nobody has acknowledged apart from what still holds".
    #[test]
    fn counts_what_nobody_has_acknowledged_apart_from_what_still_holds() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_status(
            &mut window,
            Some(a_status(json!({ "alarms": [
                an_alarm(json!({ "id": 1, "code": "pump_stopped", "priority": "high" })),
                an_alarm(json!({ "id": 2, "code": "emergency", "state": "cleared_unacknowledged" })),
                an_alarm(json!({ "id": 3, "state": "active_acknowledged" })),
            ] }))),
        );

        let nodes = band(&window);
        let waiting = at(&nodes, Role::Label, &speech.overview_alarms_waiting(2))
            .unwrap_or_else(|| panic!("two waiting in {:?}", shown(&nodes)));
        let open = at(&nodes, Role::Label, &speech.overview_alarms_open(1))
            .unwrap_or_else(|| panic!("one open in {:?}", shown(&nodes)));
        assert!(waiting < open);
    }

    /// "says it in words and not in the colour of the mark alone".
    #[test]
    fn says_it_in_words_and_not_in_the_colour_of_the_mark_alone() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_status(
            &mut window,
            Some(a_status(json!({ "alarms": [an_alarm(json!({}))] }))),
        );

        let waiting = speech.overview_alarms_waiting(1);
        assert!(waiting.contains("1 Alarm"), "{waiting}");
        assert!(waiting.contains("quittiert"), "{waiting}");
        let said = said(&window);
        assert!(said.contains(&waiting), "{said}");
        assert!(!said.contains(&speech.overview_alarms_open(1)), "{said}");
    }

    /// "rings what waits in the light's colour" (ADR-0105, "the highest
    /// open priority"): in the colour of alarm where a high alarm waits, in
    /// amber where only medium ones do - the ring painted before the count's
    /// words, on their line.
    #[test]
    fn rings_what_waits_in_the_light_s_colour() {
        let speech = speech();
        let ring = |alarms: Value| {
            let mut window = an_overview(Opening::default());
            with_status(&mut window, Some(a_status(json!({ "alarms": alarms }))));
            let count = alarms_count(&window, &speech);
            let words = window
                .painted()
                .into_iter()
                .find(|(text, _)| *text == count)
                .map_or_else(|| panic!("the count {count:?}"), |(_, rect)| rect);
            let palette = window.state.palette();
            let inks: Vec<_> = window
                .drawn()
                .into_iter()
                .filter(|drawn| {
                    drawn.text.is_none()
                        && drawn.rect.max.x <= words.min.x
                        && drawn.rect.max.x > words.min.x - 20.0
                        && drawn.rect.center().y > words.min.y
                        && drawn.rect.center().y < words.max.y
                })
                .filter_map(|drawn| drawn.ink)
                .collect();
            (inks.contains(&palette.bad), inks.contains(&palette.warn))
        };
        assert_eq!(ring(json!([an_alarm(json!({}))])), (false, true));
        assert_eq!(
            ring(json!([
                an_alarm(json!({})),
                an_alarm(json!({ "id": 2, "code": "pump_stopped", "priority": "high" })),
            ])),
            (true, false)
        );
    }

    /// The count of the alarms that wait, as the overview's part says it.
    fn alarms_count(window: &Window, speech: &Speech) -> String {
        let waiting = window.model.status.as_ref().map_or(0, |status| {
            status
                .alarms
                .iter()
                .filter(|alarm| alarm.state.ends_with("_unacknowledged"))
                .count()
        });
        speech.overview_alarms_waiting(waiting)
    }

    /// "leads to the history of the events".
    #[test]
    fn leads_to_the_history_of_the_events() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_status(
            &mut window,
            Some(a_status(
                json!({ "alarms": [an_alarm(json!({ "state": "active_acknowledged" }))] }),
            )),
        );

        let nodes = band(&window);
        let button = at(&nodes, Role::Button, speech.open_events()).expect("the way there");
        press_in_band(&mut window, button);

        assert_eq!(window.state.route.page(), Page::Events);
    }

    /// "says nothing where the service holds no alarm": an older service
    /// sends no list at all, and that reads as none (ADR-0086).
    #[test]
    fn says_nothing_where_the_service_holds_no_alarm() {
        let speech = speech();
        for status in [
            Some(a_status(json!({}))),
            Some(a_status(json!({ "alarms": [] }))),
            None,
        ] {
            let mut window = an_overview(Opening::default());
            with_status(&mut window, status);
            let nodes = band(&window);
            assert!(at(&nodes, Role::Button, speech.open_events()).is_none());
            assert!(!parts_of(&mut window, BAND_WIDTH).contains(&"alarms"));
        }
    }
}

/// "the parts of the overview's state" (ADR-0132).
mod parts {
    use super::*;

    /// `full`: everything the band can say, all four parts and the
    /// emergency; no frame yet, so that the loop says its line.
    fn full() -> Window {
        let mut window = an_overview(Opening::default());
        with_config(&mut window, two_profiles());
        with_status(
            &mut window,
            Some(a_status(
                json!({ "emergency": true, "alarms": [an_alarm(json!({}))] }),
            )),
        );
        with_warnings(&mut window, &["unguarded"]);
        no_frame(&mut window);
        window
    }

    /// "stand in the order of the decision, and the emergency is none of
    /// them".
    #[test]
    fn stand_in_the_order_of_the_decision_and_the_emergency_is_none_of_them() {
        let speech = speech();
        let mut window = full();

        assert_eq!(
            parts_of(&mut window, BAND_WIDTH),
            ["warmest", "alarms", "loop", "running"]
        );
        let nodes = band(&window);
        let order = [
            word_at(&nodes, speech.system_state()),
            word_at(&nodes, speech.emergency()),
            word_at(&nodes, speech.warmest_value()),
            at(&nodes, Role::Label, &speech.overview_alarms_waiting(1)),
            at(&nodes, Role::Button, speech.open_events()),
            word_at(&nodes, speech.regulation()),
            said_at(&nodes, &speech.warning("unguarded")).map(|(first, _)| first),
            word_at(&nodes, speech.profile()),
            word_at(&nodes, speech.cycle()),
        ];
        assert!(
            order.iter().all(Option::is_some),
            "{order:?} in {:?}",
            shown(&nodes)
        );
        assert!(order.is_sorted(), "{order:?} in {:?}", shown(&nodes));
    }

    /// "draw no part for what there is nothing to say of": no temperature,
    /// no alarm, no status - the loop's line and the profile's name.
    #[test]
    fn draw_no_part_for_what_there_is_nothing_to_say_of() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_status(&mut window, None);
        no_temperature(&mut window);

        assert_eq!(parts_of(&mut window, BAND_WIDTH), ["loop", "running"]);
        let nodes = band(&window);
        assert!(word_at(&nodes, speech.regulation()).is_some());
        assert!(word_at(&nodes, speech.profile()).is_some());
        assert!(word_at(&nodes, speech.warmest_value()).is_none());
        assert!(word_at(&nodes, speech.emergency()).is_none());
        // No status, no cycle - and no empty field for one either.
        assert!(word_at(&nodes, speech.cycle()).is_none());
    }

    /// "draw the alarms' part only while there is an alarm".
    #[test]
    fn draw_the_alarms_part_only_while_there_is_an_alarm() {
        let mut window = an_overview(Opening::default());
        with_status(
            &mut window,
            Some(a_status(json!({ "alarms": [an_alarm(json!({}))] }))),
        );
        assert_eq!(parts_of(&mut window, BAND_WIDTH).len(), 4);

        // Acknowledged and over: the service drops it, and the part goes.
        with_status(&mut window, Some(a_status(json!({}))));

        assert_eq!(
            parts_of(&mut window, BAND_WIDTH),
            ["warmest", "loop", "running"]
        );
    }

    /// "offer the switch where there is a profile to choose, and name the
    /// profile where there is not".
    #[test]
    fn offer_the_switch_where_there_is_a_profile_to_choose_and_name_the_profile_where_there_is_not()
    {
        let speech = speech();
        let mut one = an_overview(Opening::default());
        with_config(&mut one, one_profile());
        with_status(&mut one, Some(a_status(json!({}))));
        let nodes = band(&one);
        assert!(at(&nodes, Role::ComboBox, speech.active_profile()).is_none());
        let profile = word_at(&nodes, speech.profile()).expect("the profile's name");
        assert!(
            at(&nodes, Role::Label, "Leise").is_some_and(|name| name > profile),
            "{:?}",
            shown(&nodes)
        );

        let several = full();
        let nodes = band(&several);
        let switch = at(&nodes, Role::ComboBox, speech.active_profile())
            .unwrap_or_else(|| panic!("the switch in {:?}", shown(&nodes)));
        // The switch and the cycle are one part, the switch first.
        let profile = word_at(&nodes, speech.profile()).expect("its name");
        let cycle = word_at(&nodes, speech.cycle()).expect("the cycle");
        assert!(profile < switch && switch < cycle, "{:?}", shown(&nodes));
    }
}

/// "the emergency in the overview's state" (ADR-0136).
mod emergency {
    use super::*;

    /// `urgent`: the rule holds outputs at 100 %.
    fn urgent() -> Window {
        let mut window = an_overview(Opening::default());
        with_status(
            &mut window,
            Some(a_status(json!({
                "regulating": true, "emergency": true, "emergency_state": "active",
                "emergency_controls": 4,
                "alarms": [an_alarm(json!({ "code": "emergency", "priority": "high" }))],
            }))),
        );
        window
    }

    /// `throttling`: the rule holds and has nothing to move (ADR-0139).
    fn throttling(holding: &str) -> SystemStatus {
        a_status(json!({
            "regulating": false, "holding": holding, "emergency": false,
            "emergency_state": "active", "emergency_controls": 0,
        }))
    }

    /// "is a tag beside the band's name, with the mark that explains it
    /// directly behind": in the order they are read, the name, the tag,
    /// the mark, and the parts after them.
    #[test]
    fn is_a_tag_beside_the_band_s_name_with_the_mark_that_explains_it_directly_behind() {
        let speech = speech();
        let window = urgent();

        let nodes = band(&window);
        let name = at(&nodes, Role::Label, speech.system_state()).expect("the name");
        let tag = at(&nodes, Role::Label, speech.emergency())
            .unwrap_or_else(|| panic!("the tag in {:?}", shown(&nodes)));
        let warmest = word_at(&nodes, speech.warmest_value()).expect("the first part");
        assert!(name < tag && tag < warmest, "{:?}", shown(&nodes));
        assert_eq!(
            marks(&nodes).first(),
            Some(&(tag + 1)),
            "{:?}",
            shown(&nodes)
        );
    }

    /// "is no live region, the band over the page being the alert".
    #[test]
    fn is_no_live_region_the_band_over_the_page_being_the_alert() {
        let window = urgent();

        let live: Vec<Widget> = band(&window)
            .into_iter()
            .filter(|each| each.live.is_some())
            .collect();
        assert_eq!(live, []);
    }

    /// "says behind its mark what the rule holds".
    #[test]
    fn says_behind_its_mark_what_the_rule_holds() {
        let speech = speech();
        let mut window = urgent();
        let nodes = band(&window);
        let tag = at(&nodes, Role::Label, speech.emergency()).expect("the tag");

        press_in_band(&mut window, tag + 1);

        assert!(
            sheet(&window).contains(&plain(speech.rule_active_why())),
            "{}",
            sheet(&window)
        );
    }

    /// "says behind its mark the device whose own rule holds, and its exit"
    /// (ADR-0253): while the card's own rule holds the emergency and the
    /// processor's does not, the sheet names the card as `system.info`
    /// names it, with its rule's exit - 75 °C on the made-up card, ten
    /// under its 85 -, and not the processor's exit; with a drive's rule
    /// beside it, both, and no exit.
    #[test]
    fn says_behind_its_mark_the_device_whose_own_rule_holds_and_its_exit() {
        let speech = speech();
        let mut window = urgent();
        let card = |window: &mut Window, devices: &[&str]| {
            if let Some(status) = window.model.status.as_mut() {
                status.emergency_state = "armed".to_owned();
                status.emergency_devices = devices.iter().map(|each| (*each).to_owned()).collect();
            }
            window.run(2);
        };
        card(&mut window, &["gpu/nvidia/0/temp/core"]);
        let nodes = band(&window);
        let tag = at(&nodes, Role::Label, speech.emergency()).expect("the tag");
        press_in_band(&mut window, tag + 1);

        let said = sheet(&window);
        // The sentence as the catalogue words it (held word for word in
        // `words/cases.rs`), with the made-up card's exit in its unit.
        let exit = speech
            .locale()
            .temperature(75.0, crate::words::locale::Places::default());
        let explained =
            speech.rule_active_devices_why(&["NVIDIA GeForce GTX 1660 SUPER"], Some(&exit));
        assert!(said.contains(&plain(&explained)), "{said}");
        assert!(explained.contains("„NVIDIA GeForce GTX 1660 SUPER“"));
        assert!(!said.contains(&plain(speech.rule_active_why())), "{said}");

        let mut window = urgent();
        card(
            &mut window,
            &["gpu/nvidia/0/temp/core", "storage/0/temp/composite"],
        );
        let nodes = band(&window);
        let tag = at(&nodes, Role::Label, speech.emergency()).expect("the tag");
        press_in_band(&mut window, tag + 1);
        let said = sheet(&window);
        assert!(
            said.contains("Die Notfallregeln halten gerade")
                && said.contains("„NVIDIA GeForce GTX 1660 SUPER“ und „")
                && said.contains("unter ihre Austrittsschwellen fallen."),
            "{said}"
        );
    }

    /// "shows no tag where the rule holds and moves nothing (%s)", and no
    /// alarm is counted: the service raises none for it.
    #[test]
    fn shows_no_tag_where_the_rule_holds_and_moves_nothing() {
        let speech = speech();
        for holding in ["no_control", "nothing_assigned", "released"] {
            let mut window = an_overview(Opening::default());
            with_status(&mut window, Some(throttling(holding)));

            assert!(
                at(&band(&window), Role::Label, speech.emergency()).is_none(),
                "{holding}"
            );
            assert!(
                !parts_of(&mut window, BAND_WIDTH).contains(&"alarms"),
                "{holding}"
            );
        }
    }

    /// "comes with the emergency and goes with it, while the rule holds
    /// on" (ADR-0139).
    #[test]
    fn comes_with_the_emergency_and_goes_with_it_while_the_rule_holds_on() {
        let speech = speech();
        let tagged = |window: &Window| at(&band(window), Role::Label, speech.emergency());
        let mut window = an_overview(Opening::default());
        with_status(&mut window, Some(a_status(json!({}))));
        assert!(tagged(&window).is_none());

        with_status(
            &mut window,
            Some(a_status(json!({
                "emergency": true, "emergency_state": "active", "emergency_controls": 4,
            }))),
        );
        let tag = tagged(&window).expect("the tag");
        assert_eq!(marks(&band(&window)).first(), Some(&(tag + 1)));

        with_status(&mut window, Some(throttling("released")));
        assert!(tagged(&window).is_none());

        with_status(
            &mut window,
            Some(a_status(json!({
                "emergency": true, "emergency_state": "active", "emergency_controls": 1,
            }))),
        );
        assert!(tagged(&window).is_some());

        with_status(&mut window, Some(a_status(json!({}))));
        assert!(tagged(&window).is_none());
    }
}

/// "the profile switch in the overview's state" (decided with ADR-0193).
mod profile_switch {
    use super::*;

    /// Three profiles, "Ausgewogen" in force.
    fn a_switch() -> Window {
        let mut window = an_overview(Opening::default());
        with_config(
            &mut window,
            json!({
                "profiles": [
                    a_profile("quiet", json!({}), "Leise"),
                    a_profile("balanced", json!({}), "Ausgewogen"),
                    a_profile("night", json!({}), "Nacht"),
                ],
                "active_profile": "balanced",
            }),
        );
        with_status(&mut window, Some(a_status(json!({}))));
        window
    }

    /// The switch opened: its options, as a screen reader is told them.
    fn opened(window: &mut Window) -> Vec<Widget> {
        let speech = speech();
        window.press(Role::ComboBox, speech.active_profile());
        window
            .widgets()
            .into_iter()
            .filter(|each| each.role == Role::ListBoxOption)
            .collect()
    }

    /// "is one box listing every profile, in the order stored, on the one
    /// in force", named "Profil" in the band.
    #[test]
    fn is_one_box_listing_every_profile_in_the_order_stored_on_the_one_in_force() {
        let speech = speech();
        let mut window = a_switch();
        let nodes = band(&window);
        let switch = at(&nodes, Role::ComboBox, speech.active_profile()).expect("the box");
        assert_eq!(nodes[switch].value.as_deref(), Some("Ausgewogen"));
        assert_eq!(word_at(&nodes, speech.profile()), Some(switch - 1));
        assert!(nodes.iter().all(|each| each.role != Role::RadioButton));

        let options = opened(&mut window);
        assert_eq!(
            options
                .iter()
                .map(|option| option.name.as_str())
                .collect::<Vec<_>>(),
            ["Leise", "Ausgewogen", "Nacht"]
        );
        assert_eq!(
            options
                .iter()
                .filter(|option| option.selected == Some(true))
                .map(|option| option.name.as_str())
                .collect::<Vec<_>>(),
            ["Ausgewogen"]
        );
    }

    /// "sends nothing for the profile already in force".
    #[test]
    fn sends_nothing_for_the_profile_already_in_force() {
        let mut window = a_switch();
        let options = opened(&mut window);
        let balanced = options
            .iter()
            .find(|option| option.name == "Ausgewogen")
            .expect("the one in force");

        window.press_at(balanced.rect.center());

        assert!(!methods(&mut window).contains(&"profiles.activate"));
    }
}

/// "the switch to the BIOS in the overview's state" (decided on
/// 2026-10-17).
mod handing_over {
    use super::*;

    /// Two profiles, "Leise" in force, regulating.
    fn a_profile_part() -> Window {
        let mut window = an_overview(Opening::default());
        with_config(&mut window, two_profiles());
        with_status(&mut window, Some(a_status(json!({}))));
        window
    }

    /// A single profile in this status.
    fn a_single_profile(status: SystemStatus) -> Window {
        let mut window = an_overview(Opening::default());
        with_config(&mut window, one_profile());
        with_status(&mut window, Some(status));
        window
    }

    /// The button of that name in the band.
    fn button(window: &Window, name: &str) -> Option<Widget> {
        band(window)
            .into_iter()
            .find(|each| each.role == Role::Button && each.name == name)
    }

    /// The mark directly after the button of that name, where there is one.
    fn mark_after(window: &Window, name: &str) -> Option<Widget> {
        let speech = speech();
        let nodes = band(window);
        let at = at(&nodes, Role::Button, name)?;
        nodes
            .get(at + 1)
            .filter(|each| each.role == Role::Button && each.name == speech.explanation_of(name))
            .cloned()
    }

    /// "offers everything to the BIOS under the profile switch, hands it
    /// over at once and says so with the way back" (ADR-0037;
    /// ADR-0244): no question, the call sent; the receipt says every output
    /// is with the BIOS and carries "Regelung wieder aufnehmen", which takes
    /// them back.
    #[test]
    fn offers_everything_to_the_bios_under_the_profile_switch_hands_it_over_at_once_and_says_so_with_the_way_back()
     {
        let speech = speech();
        let mut window = a_profile_part();

        // Under the switch, in the same column, the switch first.
        let nodes = band(&window);
        let switch = at(&nodes, Role::ComboBox, speech.active_profile()).expect("the switch");
        let release = at(&nodes, Role::Button, speech.release_all()).expect("the button");
        assert!(switch < release);
        assert!(nodes[release].rect.min.y > nodes[switch].rect.max.y);
        assert!(!nodes[release].disabled);
        // Nothing explains a button that can be pressed.
        assert!(mark_after(&window, speech.release_all()).is_none());

        window.press(Role::Button, speech.release_all());
        // Sent at once, and no question over the window.
        assert!(!window.state.focus.covered(), "no question first");
        let asked: Vec<_> = window
            .asked()
            .into_iter()
            .filter(|request| request.method.starts_with("controls."))
            .collect();
        assert_eq!(
            asked
                .iter()
                .map(|request| request.method)
                .collect::<Vec<_>>(),
            ["controls.release_all"]
        );
        // And the button waits while the call is on its way.
        assert!(
            button(&window, speech.release_all())
                .expect("the button")
                .disabled
        );

        window.answer(asked[0].reply, &Ok(json!({ "released": true })));
        assert!(
            window
                .texts()
                .iter()
                .any(|text| text.contains(speech.released_all())),
            "{:?}",
            window.texts()
        );
        window.press(Role::Button, speech.resume_all());
        assert_eq!(methods(&mut window), ["controls.resume"]);
        assert_eq!(window.state.toasts.receipts().count(), 0, "taken away");
    }

    /// "offers it under the single profile's name as well".
    #[test]
    fn offers_it_under_the_single_profile_s_name_as_well() {
        let speech = speech();
        let window = a_single_profile(a_status(json!({})));

        let nodes = band(&window);
        assert!(at(&nodes, Role::ComboBox, speech.active_profile()).is_none());
        let name = at(&nodes, Role::Label, "Leise").expect("the profile's name");
        let release = at(&nodes, Role::Button, speech.release_all()).expect("the button");
        assert!(name < release);
        assert!(!nodes[release].disabled);
    }

    /// "offers to resume while everything is with the BIOS, with no tag
    /// beside the name, and resumes without asking".
    #[test]
    fn offers_to_resume_while_everything_is_with_the_bios_with_no_tag_beside_the_name_and_resumes_without_asking()
     {
        let speech = speech();
        let mut window = a_profile_part();
        with_status(
            &mut window,
            Some(a_status(
                json!({ "regulating": false, "holding": "released" }),
            )),
        );

        // One button at a time: the way back, and not the way there.
        assert!(button(&window, speech.release_all()).is_none());
        let resume = button(&window, speech.resume_all()).expect("the way back");
        assert!(!resume.disabled);

        window.press_at(resume.rect.center());
        assert_eq!(methods(&mut window), ["controls.resume"]);
        assert!(!window.state.focus.covered(), "no question first");
    }

    /// "offers neither way where the machine reports no output HardwareCockpit
    /// may write (%s)": the profile still stands.
    #[test]
    fn offers_neither_way_where_the_machine_reports_no_output_hwcockpit_may_write() {
        let speech = speech();
        for holding in ["no_control", "no_writable_control"] {
            let window =
                a_single_profile(a_status(json!({ "regulating": false, "holding": holding })));

            assert!(button(&window, speech.release_all()).is_none(), "{holding}");
            assert!(button(&window, speech.resume_all()).is_none(), "{holding}");
            assert!(
                at(&band(&window), Role::Label, "Leise").is_some(),
                "{holding}"
            );
        }
    }

    /// "is switched off without the right to operate, with the reason at a
    /// mark beside it".
    #[test]
    fn is_switched_off_without_the_right_to_operate_with_the_reason_at_a_mark_beside_it() {
        let speech = speech();
        let mut window = a_profile_part();
        with_rights(&mut window, &[Right::Read]);

        assert!(
            button(&window, speech.release_all())
                .expect("the button")
                .disabled
        );
        let mark = mark_after(&window, speech.release_all()).expect("its mark");
        window.press_at(mark.rect.center());
        assert!(
            sheet(&window).contains(&plain(speech.needs_operate_release())),
            "{}",
            sheet(&window)
        );
        window.key(egui::Key::Escape);

        with_status(
            &mut window,
            Some(a_status(
                json!({ "regulating": false, "holding": "released" }),
            )),
        );
        assert!(
            button(&window, speech.resume_all())
                .expect("the way back")
                .disabled
        );
        let mark = mark_after(&window, speech.resume_all()).expect("its mark");
        window.press_at(mark.rect.center());
        assert!(
            sheet(&window).contains(&plain(speech.needs_operate_resume())),
            "{}",
            sheet(&window)
        );
    }

    /// "is switched off without a service, and says nothing of a right
    /// then".
    #[test]
    fn is_switched_off_without_a_service_and_says_nothing_of_a_right_then() {
        let speech = speech();
        let mut window = a_profile_part();
        window.model.connected = false;
        if let Some(connection) = window.model.connection.as_mut() {
            connection.connected = false;
            connection.rights.clear();
        }
        window.run(2);

        assert!(
            button(&window, speech.release_all())
                .expect("the button")
                .disabled
        );
        assert!(mark_after(&window, speech.release_all()).is_none());
    }

    /// "waits while a call to the BIOS or back is on its way".
    #[test]
    fn waits_while_a_call_to_the_bios_or_back_is_on_its_way() {
        let speech = speech();
        let mut window = a_profile_part();

        window.state.handover.busy = true;
        window.run(2);
        assert!(
            button(&window, speech.release_all())
                .expect("the button")
                .disabled
        );

        window.state.handover.busy = false;
        window.run(2);
        assert!(
            !button(&window, speech.release_all())
                .expect("the button")
                .disabled
        );
    }
}

/// The chip of these cases' boards, not the made-up board's own: the
/// made-up record keeps no hour of its inputs, so that a value is judged
/// by this cycle alone.
const C: &str = "lpc/nct6798d";

/// One of the board's inputs: its identifier, kind, name, the board
/// table's wiring where it names one, and this cycle's reading.
struct Input {
    id: String,
    kind: &'static str,
    name: &'static str,
    wiring: Option<Value>,
    value: Option<f64>,
}

fn input(slot: &str, kind: &'static str, name: &'static str, value: Option<f64>) -> Input {
    Input {
        id: format!("{C}/{slot}"),
        kind,
        name,
        wiring: None,
        value,
    }
}

/// The board's inputs made these, the made-up board's own taken out, and
/// its chip the test machine's; the board itself named by its firmware or
/// not.
fn with_board(window: &mut Window, inputs: &[Input], board: Option<Value>) {
    let model = &mut window.model;
    let mut sensors = Vec::new();
    let mut now = Vec::new();
    for (sensor, value) in model.sensors.iter().zip(model.now.iter()) {
        if !sensor.id.starts_with("lpc/") {
            sensors.push(sensor.clone());
            now.push(*value);
        }
    }
    for each in inputs {
        let mut sensor = json!({ "id": each.id, "kind": each.kind, "name": each.name });
        if let Some(wiring) = &each.wiring {
            sensor["wiring"] = wiring.clone();
        }
        sensors.push(serde_json::from_value(sensor).expect("a sensor"));
        now.push(each.value);
    }
    model.qualities.clear();
    if let Some(layout) = model.layout.as_mut() {
        layout.sensors.clone_from(&sensors);
    }
    model.sensors = sensors;
    model.now = now;
    if let Some(info) = model.info.as_mut() {
        info.chips = if inputs.is_empty() {
            Vec::new()
        } else {
            vec![
                serde_json::from_value(json!({
                    "model": "Nuvoton NCT6779D", "prefix": C, "writable": true,
                    "trust": "read-verified",
                }))
                .expect("a chip"),
            ]
        };
        info.board = board.map(|board| serde_json::from_value(board).expect("a board"));
    }
    window.run(2);
}

/// The test machine in small (`BOARD`): an input with no sensor reading
/// 114 degrees, the processor's socket, a fan.
fn the_board() -> Vec<Input> {
    vec![
        input("temp/0", "temperature", "SYSTIN", Some(114.0)),
        input("temp/1", "temperature", "CPUTIN", Some(41.0)),
        input("fan/0", "speed", "Fan 1", Some(912.0)),
    ]
}

/// The tiles under the band's parts, as a screen reader is told them: the
/// words in each item of the list, a tile, the items themselves left out.
fn tiles(window: &Window) -> Vec<String> {
    let speech = speech();
    window
        .under(Role::List, speech.board_values())
        .into_iter()
        .filter(|each| each.role != Role::ListItem)
        .map(|each| each.name)
        .collect()
}

/// "the board's values in the overview's state" (ADR-0159).
mod board {
    use super::*;

    /// The choice stored with the fan first, the socket named.
    fn a_board() -> Window {
        let mut window = an_overview(Opening::default());
        with_board(&mut window, &the_board(), None);
        with_config(
            &mut window,
            json!({
                "profiles": [a_profile("quiet", json!({}), "Leise")],
                "active_profile": "quiet",
                "sensors": {
                    "overview": [format!("{C}/fan/0"), format!("{C}/temp/1")],
                    "names": { format!("{C}/temp/1"): "CPU-Sockel" },
                },
            }),
        );
        with_status(&mut window, Some(a_status(json!({}))));
        window
    }

    /// "stand as tiles under the parts, in the order of the choice, by the
    /// names given": not the hardware's name where one is given, nothing
    /// not chosen, and the names in the band's capitals.
    #[test]
    fn stand_as_tiles_under_the_parts_in_the_order_of_the_choice_by_the_names_given() {
        let speech = speech();
        let window = a_board();

        assert_eq!(
            tiles(&window),
            [
                "FAN 1".to_owned(),
                super::super::figures::said(Some(912.0), "speed", &*speech),
                "CPU-SOCKEL".to_owned(),
                super::super::figures::said(Some(41.0), "temperature", &*speech),
            ]
        );
        let nodes = band(&window);
        let grid = at(&nodes, Role::List, speech.board_values()).expect("the grid");
        let profile = word_at(&nodes, speech.profile()).expect("the last part");
        // Under the parts, not among them.
        assert!(nodes[grid].rect.min.y > nodes[profile].rect.max.y);
    }

    /// "carry the board table's name alone, with neither the pin nor the
    /// divider's note" (ADR-0159).
    #[test]
    fn carry_the_board_table_s_name_alone_with_neither_the_pin_nor_the_divider_s_note() {
        let speech = speech();
        let mut window = a_board();
        let mut inputs = the_board();
        inputs.push(Input {
            wiring: Some(json!({ "pin": "VIN0", "divided": true })),
            ..input("volt/4", "voltage", "+12 V", Some(12.1))
        });
        with_board(&mut window, &inputs, None);
        with_config(
            &mut window,
            json!({ "sensors": { "overview": [format!("{C}/volt/4")] } }),
        );

        let tiles = tiles(&window);
        assert_eq!(
            tiles.first().map(String::as_str),
            Some("+12 V"),
            "{tiles:?}"
        );
        assert!(
            tiles
                .iter()
                .all(|tile| !tile.contains("VIN0") && !tile.contains(speech.board_divided())),
            "{tiles:?}"
        );
    }

    /// "name the chip in the head and offer the list there".
    #[test]
    fn name_the_chip_in_the_head_and_offer_the_list_there() {
        let speech = speech();
        let window = a_board();

        let nodes = band(&window);
        let name = at(&nodes, Role::Label, speech.system_state()).expect("the name");
        assert_eq!(
            nodes[name + 1].name,
            "Nuvoton NCT6779D",
            "{:?}",
            shown(&nodes)
        );
        let choose = at(&nodes, Role::Button, speech.board_choose()).expect("the button");
        let warmest = word_at(&nodes, speech.warmest_value()).expect("the first part");
        assert!(choose < warmest, "{:?}", shown(&nodes));
    }

    /// "name the board before the chip, where the service reports one",
    /// and no board without its chip's values.
    #[test]
    fn name_the_board_before_the_chip_where_the_service_reports_one() {
        let speech = speech();
        let mut window = a_board();
        let board = json!({ "maker": "ASUSTeK COMPUTER INC.", "product": "P8Z77-I DELUXE" });
        with_board(&mut window, &the_board(), Some(board.clone()));

        let named = "ASUSTeK COMPUTER INC. P8Z77-I DELUXE · Nuvoton NCT6779D";
        assert!(at(&band(&window), Role::Label, named).is_some());

        with_board(&mut window, &[], Some(board));
        let nodes = band(&window);
        let name = at(&nodes, Role::Label, speech.system_state()).expect("the name");
        assert!(at(&nodes, Role::Label, named).is_none());
        // Nothing beside the name: no title of a board at all.
        assert!(
            nodes
                .get(name + 1)
                .is_some_and(|next| next.rect.min.y > nodes[name].rect.max.y),
            "{:?}",
            shown(&nodes)
        );
    }

    /// "draw no grid and no button on a machine without a board chip": the
    /// parts as they always were.
    #[test]
    fn draw_no_grid_and_no_button_on_a_machine_without_a_board_chip() {
        let speech = speech();
        let mut window = a_board();
        with_board(&mut window, &[], None);
        no_temperature(&mut window);

        let nodes = band(&window);
        assert!(at(&nodes, Role::List, speech.board_values()).is_none());
        assert!(at(&nodes, Role::Button, speech.board_choose()).is_none());
        assert_eq!(parts_of(&mut window, BAND_WIDTH), ["loop", "running"]);
    }

    /// "show the list without the right to operate, and say why it cannot
    /// be changed".
    #[test]
    fn show_the_list_without_the_right_to_operate_and_say_why_it_cannot_be_changed() {
        let speech = speech();
        let mut window = a_board();
        with_rights(&mut window, &[Right::Read]);

        window.press(Role::Button, speech.board_choose());
        let dialog = window.under(Role::Dialog, speech.board_choice());
        assert!(
            said_at(&dialog, speech.needs_operate_board()).is_some(),
            "{:?}",
            shown(&dialog)
        );
        let tick = window.find(Role::CheckBox, &speech.board_show("SYSTIN"));
        assert!(tick.disabled);
        window.press_at(tick.rect.center());
        assert_eq!(methods(&mut window), Vec::<&str>::new());
    }
}

/// The output of the made-up board in that place of its layout.
fn output(slot: usize) -> String {
    format!("lpc/nct6779d/control/{slot}")
}

/// What the frame says each output gets, by its place in the layout, the
/// rest left to their board.
fn with_frame(window: &mut Window, held: &[(usize, Option<f32>, &str)]) {
    let count = window
        .model
        .layout
        .as_ref()
        .map_or(0, |layout| layout.controls.len());
    let mut frame = vec![(None, "hardware".to_owned()); count];
    for (slot, duty, why) in held {
        if let Some(place) = frame.get_mut(*slot) {
            *place = (*duty, (*why).to_owned());
        }
    }
    window.model.controls = Some(frame);
    window.run(2);
}

/// A sensor's reading this cycle made this one.
fn reading(window: &mut Window, id: &str, value: Option<f64>) {
    let model = &mut window.model;
    let at = model
        .sensors
        .iter()
        .position(|sensor| sensor.id == id)
        .unwrap_or_else(|| panic!("no sensor {id}"));
    if let Some(now) = model.now.get_mut(at) {
        *now = value;
    }
    window.run(2);
}

/// A profile "Leise" in force that assigns these, the outputs named and
/// given roles as `controls` says, over these curves.
fn with_outputs(window: &mut Window, assignments: Value, controls: Value, curves: Value) {
    let mut config = json!({
        "profiles": [a_profile("quiet", assignments, "Leise")],
        "active_profile": "quiet",
    });
    config["curves"] = curves;
    config["controls"] = controls;
    with_config(window, config);
}

/// The curve that reads the processor's package, named "CPU", and the
/// combination of it with itself.
fn cpu_curves() -> Value {
    json!([
        { "id": "cpu", "name": "CPU", "type": "graph", "sensor": "cpu/0/temp/package",
          "points": [[30, 20], [80, 100]] },
        { "id": "both", "name": "Beide", "type": "mix", "operation": "max",
          "curves": ["cpu", "cpu"] },
    ])
}

/// The name the layout gives the made-up board's output in that place.
fn layout_name(window: &Window, slot: usize) -> String {
    window
        .model
        .layout
        .as_ref()
        .and_then(|layout| layout.controls.get(slot))
        .map(|control| control.name.clone())
        .unwrap_or_default()
}

/// The card of the output named so, as a screen reader is told it: its
/// button, and what stands inside it.
fn card(window: &Window, name: &str) -> (Widget, Vec<Widget>) {
    let speech = speech();
    let button = window.find(Role::Button, &speech.output_opens(name));
    // The card's item of the outputs' list: the button with the name,
    // and beside it the role, what the output is doing and the figures.
    let mut items: Vec<Vec<Widget>> = Vec::new();
    for node in window.under(Role::List, speech.regulation_outputs()) {
        if node.role == Role::ListItem {
            items.push(Vec::new());
        } else if let Some(item) = items.last_mut() {
            item.push(node);
        }
    }
    let nodes = items
        .into_iter()
        .find(|item| item.contains(&button))
        .unwrap_or_default();
    (button, nodes)
}

/// The names of `nodes`, in their order.
fn names(nodes: &[Widget]) -> Vec<String> {
    nodes.iter().map(|each| each.name.clone()).collect()
}

/// Whether `run` stands among `names`, one after the other.
fn runs(names: &[String], run: &[&str]) -> bool {
    names
        .windows(run.len())
        .any(|window| window.iter().zip(run).all(|(name, want)| name == want))
}

/// "the outputs in the overview's state" (ADR-0165).
mod outputs {
    use super::*;

    /// "draws one card per output it holds, in their order, and no line
    /// over them": the role where one is said, and none where not.
    #[test]
    fn draws_one_card_per_output_it_holds_in_their_order_and_no_line_over_them() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_outputs(
            &mut window,
            json!({}),
            json!({ output(1): { "name": "Heck", "role": "case" } }),
            json!([]),
        );
        with_frame(
            &mut window,
            &[(1, Some(42.5), "curve"), (3, Some(60.0), "curve")],
        );

        let third = layout_name(&window, 3);
        let cards: Vec<String> = window
            .under(Role::List, speech.regulation_outputs())
            .into_iter()
            .filter(|each| each.role == Role::Button)
            .map(|each| each.name)
            .collect();
        assert_eq!(
            cards,
            [speech.output_opens("Heck"), speech.output_opens(&third)]
        );
        let (_, heck) = card(&window, "Heck");
        assert!(names(&heck).contains(&speech.role_name("case").to_owned()));
        let (_, other) = card(&window, &third);
        for role in ["cpu", "case", "radiator", "pump"] {
            assert!(!names(&other).contains(&speech.role_name(role).to_owned()));
        }
        // The line went with the cards.
        let nodes = band(&window);
        assert!(word_at(&nodes, speech.regulation()).is_none());
        assert!(at(&nodes, Role::Label, speech.regulating()).is_none());
    }

    /// "says on the head line what the output is doing, after the role,
    /// behind a dot nobody hears": the curve by its name alone (ADR-0193).
    #[test]
    fn says_on_the_head_line_what_the_output_is_doing_after_the_role_behind_a_dot_nobody_hears() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_outputs(
            &mut window,
            json!({
                output(1): { "mode": "curve", "curve": "cpu" },
                output(2): { "mode": "manual", "percent": 45 },
            }),
            json!({
                output(1): { "name": "CPU-Kühler", "role": "cpu" },
                output(2): { "name": "Heck" },
            }),
            cpu_curves(),
        );
        with_frame(
            &mut window,
            &[(1, Some(43.0), "curve"), (2, Some(45.0), "manual")],
        );

        let (_, cooler) = card(&window, "CPU-Kühler");
        let cooler = names(&cooler);
        assert!(
            cooler.starts_with(&[
                speech.output_opens("CPU-Kühler"),
                speech.role_name("cpu").to_owned(),
                speech.follows_curve().to_owned(),
                "CPU".to_owned(),
            ]),
            "{cooler:?}"
        );
        let (_, heck) = card(&window, "Heck");
        let heck = names(&heck);
        assert!(
            heck.starts_with(&[speech.output_opens("Heck"), "fest auf 45 %".to_owned()]),
            "{heck:?}"
        );
        // The dot parts it from the tag for the eye alone.
        let nodes = band(&window);
        assert!(
            nodes.iter().all(|each| each.name.trim() != "·"),
            "{:?}",
            shown(&nodes)
        );
    }

    /// "says nothing after the role where nothing is known of what the
    /// output is doing": before the profile names it (`UNSAID`).
    #[test]
    fn says_nothing_after_the_role_where_nothing_is_known_of_what_the_output_is_doing() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_outputs(
            &mut window,
            json!({}),
            json!({ output(1): { "name": "Heck", "role": "case" } }),
            json!([]),
        );
        with_frame(&mut window, &[(1, Some(40.0), "curve")]);

        let (_, heck) = card(&window, "Heck");
        let heck = names(&heck);
        assert!(
            heck.starts_with(&[
                speech.output_opens("Heck"),
                speech.role_name("case").to_owned(),
                speech.control_duty().to_owned(),
            ]),
            "{heck:?}"
        );
    }

    /// "writes the duty in its arc, and the arc is drawn to it in the duty
    /// bar's colour": the colour mixed by the share.
    #[test]
    fn writes_the_duty_in_its_arc_and_the_arc_is_drawn_to_it_in_the_duty_bar_s_colour() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_outputs(
            &mut window,
            json!({}),
            json!({ output(1): { "name": "Heck" } }),
            json!([]),
        );
        with_frame(&mut window, &[(1, Some(43.1), "curve")]);

        assert_eq!(speech.reading(Some(43.1), "load"), "43,1");
        let (button, heck) = card(&window, "Heck");
        let unit = speech.unit("load", Some(43.1));
        assert!(
            runs(&names(&heck), &[speech.control_duty(), "43,1", &unit]),
            "{:?}",
            names(&heck)
        );
        let palette = window.state.palette();
        let tint = crate::look::mix_oklab(palette.warn, 0.431, palette.accent);
        assert!(window.colours_in(button.rect).contains(&tint));
    }

    /// "draws an open bow and a dash, with no unit, where the frame carries
    /// no duty".
    #[test]
    fn draws_an_open_bow_and_a_dash_with_no_unit_where_the_frame_carries_no_duty() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_outputs(
            &mut window,
            json!({}),
            json!({ output(1): { "name": "Heck" } }),
            json!([]),
        );
        with_frame(&mut window, &[(1, None, "curve")]);

        let (button, heck) = card(&window, "Heck");
        let heck = names(&heck);
        let duty = heck
            .iter()
            .position(|name| name == speech.control_duty())
            .unwrap_or_else(|| panic!("the duty in {heck:?}"));
        assert_eq!(
            heck.get(duty + 1).map(String::as_str),
            Some("–"),
            "{heck:?}"
        );
        assert_ne!(
            heck.get(duty + 2).map(String::as_str),
            Some(speech.unit("load", None).as_str())
        );
        // Thin and dashed, with no share on it: no colour of a duty bar in
        // the card (the bow itself, `charts/arc.rs`).
        let palette = window.state.palette();
        let colours = window.colours_in(button.rect);
        assert!(
            (1..=100_u8).all(|share| {
                let tint =
                    crate::look::mix_oklab(palette.warn, f32::from(share) / 100.0, palette.accent);
                !colours.contains(&tint)
            }),
            "{colours:?}"
        );
    }

    /// "says the speed and the source's temperature with its name, and
    /// dashes where there are none": no unit beside a dash.
    #[test]
    fn says_the_speed_and_the_source_s_temperature_with_its_name_and_dashes_where_there_are_none() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_outputs(
            &mut window,
            json!({
                output(1): { "mode": "curve", "curve": "cpu" },
                output(2): { "mode": "curve", "curve": "both" },
            }),
            json!({ output(1): { "name": "Eins" }, output(2): { "name": "Zwei" } }),
            cpu_curves(),
        );
        if let Some(layout) = window.model.layout.as_mut()
            && let Some(two) = layout.controls.get_mut(2)
        {
            two.tachometer = None;
        }
        reading(&mut window, "lpc/nct6779d/fan/1", Some(1285.0));
        reading(&mut window, "cpu/0/temp/package", Some(61.5));
        with_frame(
            &mut window,
            &[(1, Some(43.1), "curve"), (2, Some(30.0), "curve")],
        );

        assert_eq!(speech.reading(Some(1285.0), "speed"), "1.285");
        let (_, one) = card(&window, "Eins");
        let (rpm, celsius) = (
            speech.unit("speed", Some(1285.0)),
            speech.unit("temperature", Some(61.5)),
        );
        assert!(
            runs(
                &names(&one),
                &[
                    speech.control_speed(),
                    "1.285",
                    &rpm,
                    speech.control_source(),
                    "61,5",
                    &celsius,
                    "CPU Package",
                ]
            ),
            "{:?}",
            names(&one)
        );
        let (_, two) = card(&window, "Zwei");
        assert!(
            runs(
                &names(&two),
                &[
                    speech.control_speed(),
                    "–",
                    speech.control_source(),
                    "–",
                    "Kombination · Maximum · mehrere Fühler",
                ]
            ),
            "{:?}",
            names(&two)
        );
    }

    /// The time under a card's hour, as it is read: when it began and
    /// "jetzt", the last two things the card says.
    fn times(window: &Window, name: &str) -> Vec<String> {
        let (_, nodes) = card(window, name);
        let names = names(&nodes);
        names[names.len().saturating_sub(2)..].to_vec()
    }

    /// The keys of a card's bands, top to bottom: the units painted before
    /// where the time begins and over it, which no screen reader is told.
    fn keys(window: &Window, name: &str) -> Vec<String> {
        let speech = speech();
        let (button, nodes) = card(window, name);
        let Some(began) = nodes.iter().rev().find(|each| {
            (0..=3600).any(|seconds| speech.hour_began(f64::from(seconds)) == each.name)
        }) else {
            return Vec::new();
        };
        let mut keys: Vec<(String, egui::Rect)> = window
            .painted()
            .into_iter()
            .filter(|(_, rect)| {
                button.rect.contains(rect.center())
                    && rect.max.x <= began.rect.min.x
                    && rect.min.x > began.rect.min.x - 48.0
                    && rect.max.y <= began.rect.min.y
            })
            .collect();
        keys.sort_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y));
        keys.into_iter().map(|(text, _)| text).collect()
    }

    /// "draws its last hour beside the figures in two bands, the duty above
    /// the speed, each with its unit and its lines": the picture hidden
    /// from a screen reader, units and all, the time under it read once.
    #[test]
    fn draws_its_last_hour_beside_the_figures_in_two_bands_the_duty_above_the_speed_each_with_its_unit_and_its_lines()
     {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_outputs(
            &mut window,
            json!({}),
            json!({ output(1): { "name": "Heck" } }),
            json!([]),
        );
        with_frame(&mut window, &[(1, Some(45.0), "curve")]);

        assert_eq!(
            keys(&window, "Heck"),
            [speech.unit("load", None), speech.unit("speed", None)]
        );
        let times = times(&window, "Heck");
        assert_eq!(times[1], speech.hour_now(), "{times:?}");
        let (_, heck) = card(&window, "Heck");
        let heck = names(&heck);
        assert_eq!(
            heck.iter()
                .filter(|name| name.as_str() == speech.hour_now())
                .count(),
            1,
            "{heck:?}"
        );
        // The keys are the picture's, not the card's words.
        assert!(
            !heck.contains(&speech.unit("load", None)) || runs(&heck, &[speech.control_duty()]),
            "{heck:?}"
        );
    }

    /// "draws the speed band alone of an output with no duty sensor, and no
    /// empty band for a duty": the graphics card's cooler.
    #[test]
    fn draws_the_speed_band_alone_of_an_output_with_no_duty_sensor_and_no_empty_band_for_a_duty() {
        let speech = speech();
        let cooler = "gpu/nvidia/0/cooler/0";
        let mut window = an_overview(Opening::default());
        with_outputs(
            &mut window,
            json!({}),
            json!({ cooler: { "name": "Grafik" } }),
            json!([]),
        );
        if let Some(layout) = window.model.layout.as_mut() {
            for control in &mut layout.controls {
                control.writable = control.id == cooler;
            }
        }
        let slot = window
            .model
            .layout
            .as_ref()
            .and_then(|layout| layout.controls.iter().position(|each| each.id == cooler))
            .expect("the cooler");
        with_frame(&mut window, &[(slot, Some(40.0), "curve")]);

        assert_eq!(keys(&window, "Grafik"), [speech.unit("speed", None)]);
        assert_eq!(times(&window, "Grafik")[1], speech.hour_now());
    }

    /// "names each card's way to the control page after the output, and
    /// keeps a name for the group".
    #[test]
    fn names_each_card_s_way_to_the_control_page_after_the_output_and_keeps_a_name_for_the_group() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_outputs(
            &mut window,
            json!({}),
            json!({ output(1): { "name": "Heck" } }),
            json!([]),
        );
        with_frame(&mut window, &[(1, Some(40.0), "curve")]);

        assert_eq!(
            speech.output_opens("Heck"),
            "„Heck“ auf der Seite „Ausgänge“ öffnen"
        );
        assert!(
            window
                .try_find(Role::Button, &speech.output_opens("Heck"))
                .is_some()
        );
        assert!(
            window
                .try_find(Role::List, speech.regulation_outputs())
                .is_some()
        );
    }

    /// "leads to the control page with that output's row opened".
    #[test]
    fn leads_to_the_control_page_with_that_output_s_row_opened() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_outputs(
            &mut window,
            json!({}),
            json!({ output(1): { "name": "Heck" }, output(3): { "name": "Front" } }),
            json!([]),
        );
        with_frame(
            &mut window,
            &[(1, Some(40.0), "curve"), (3, Some(55.0), "curve")],
        );

        window.press(Role::Button, &speech.output_opens("Front"));

        assert_eq!(window.state.route.page(), Page::Control);
        assert_eq!(
            window.state.route.param(Page::Control, "open"),
            Some(output(3))
        );
    }

    /// "draws no card and says its sentence where the loop is not
    /// regulating".
    #[test]
    fn draws_no_card_and_says_its_sentence_where_the_loop_is_not_regulating() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_frame(&mut window, &[(1, Some(40.0), "curve")]);
        with_status(
            &mut window,
            Some(a_status(
                json!({ "regulating": false, "holding": "nothing_assigned" }),
            )),
        );

        let nodes = band(&window);
        assert!(word_at(&nodes, speech.regulation()).is_some());
        assert!(said_at(&nodes, &speech.holding(Some("nothing_assigned"))).is_some());
        assert!(at(&nodes, Role::List, speech.regulation_outputs()).is_none());
    }

    /// "draws no card before there is a status or a frame, or where nothing
    /// is held".
    #[test]
    fn draws_no_card_before_there_is_a_status_or_a_frame_or_where_nothing_is_held() {
        let speech = speech();
        let mut no_status = an_overview(Opening::default());
        with_status(&mut no_status, None);
        let mut nothing_yet = an_overview(Opening::default());
        no_frame(&mut nothing_yet);
        let mut none_held = an_overview(Opening::default());
        with_frame(&mut none_held, &[]);
        for window in [&no_status, &nothing_yet, &none_held] {
            let nodes = band(window);
            assert!(at(&nodes, Role::List, speech.regulation_outputs()).is_none());
            assert!(word_at(&nodes, speech.regulation()).is_some());
        }
    }
}

/// "the outputs in trouble in the overview's state" (ADR-0241): a card of
/// its own for each, before the held ones, and the alarms that name an
/// output on its card.
mod trouble {
    use super::*;
    use crate::pages::overview::trouble::short_of;
    use crate::requests::Reply;

    /// The names the made-up board's five outputs are given here, by place.
    const NAMES: [&str; 5] = ["Null", "Eins", "Zwei", "Drei", "Vier"];

    /// The made-up board's five outputs named, the third given a role, in a
    /// profile that assigns none of them.
    fn named(window: &mut Window) {
        let mut controls = serde_json::Map::new();
        for (slot, name) in NAMES.iter().enumerate() {
            controls.insert(output(slot), json!({ "name": name }));
        }
        controls.insert(output(2), json!({ "name": "Zwei", "role": "case" }));
        with_outputs(window, json!({}), Value::Object(controls), json!([]));
    }

    /// The outputs' cards in their order, by the name of the button each
    /// leads on with.
    fn cards(window: &Window) -> Vec<&'static str> {
        let speech = speech();
        window
            .under(Role::List, speech.regulation_outputs())
            .into_iter()
            .filter(|each| each.role == Role::Button)
            .filter_map(|each| {
                NAMES
                    .into_iter()
                    .find(|name| speech.output_opens(name) == each.name)
            })
            .collect()
    }

    /// An alarm that names this output, with `parts` laid over it.
    fn naming(slot: usize, parts: Value) -> Value {
        an_alarm(over(json!({ "source": output(slot) }), parts))
    }

    /// The status, regulating, with these alarms.
    fn alarmed(window: &mut Window, alarms: &[Value]) {
        with_status(window, Some(a_status(json!({ "alarms": alarms }))));
    }

    /// "draws a card for each output in trouble, and none for one left to
    /// its board by choice": each reason of the decision, with who drives
    /// the output now in the window's words.
    #[test]
    fn draws_a_card_for_each_output_in_trouble_and_none_for_one_left_to_its_board_by_choice() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        named(&mut window);
        with_frame(
            &mut window,
            &[
                (0, None, "blind"),
                (1, None, "implausible"),
                (2, None, "foreign"),
                (3, None, "undriveable"),
                (4, None, "hardware"),
            ],
        );
        assert_eq!(cards(&window), ["Null", "Eins", "Zwei", "Drei"]);
        for (name, who) in [
            ("Null", "BIOS regelt selbst"),
            ("Eins", "BIOS regelt selbst"),
            ("Zwei", speech.trouble_foreign()),
            ("Drei", "BIOS regelt selbst"),
        ] {
            let (_, nodes) = card(&window, name);
            assert!(names(&nodes).contains(&who.to_owned()), "{name}: {nodes:?}");
        }

        with_frame(
            &mut window,
            &[
                (0, None, "source_lost"),
                (1, Some(100.0), "all_full"),
                (2, None, "hardware"),
                (3, Some(100.0), "undriveable"),
                (4, Some(100.0), "source_lost"),
            ],
        );
        assert_eq!(cards(&window), ["Null", "Eins", "Drei", "Vier"]);
        for (name, who) in [
            ("Null", "BIOS regelt selbst"),
            ("Eins", speech.trouble_full()),
            ("Drei", speech.trouble_full()),
            ("Vier", speech.trouble_full()),
        ] {
            let (_, nodes) = card(&window, name);
            assert!(names(&nodes).contains(&who.to_owned()), "{name}: {nodes:?}");
        }
        // The reason's first sentence, read in the card.
        let (_, null) = card(&window, "Null");
        let why = speech
            .reason_why("source_lost", None, &output(0))
            .unwrap_or_default();
        assert!(
            said_at(&null, short_of(&why)).is_some(),
            "{:?}",
            shown(&null)
        );
    }

    /// "stands before the held ones": an output in trouble later in the
    /// layout than a held one.
    #[test]
    fn stands_before_the_held_ones() {
        let mut window = an_overview(Opening::default());
        named(&mut window);
        with_frame(
            &mut window,
            &[
                (1, Some(40.0), "curve"),
                (3, None, "foreign"),
                (4, Some(55.0), "manual"),
            ],
        );
        assert_eq!(cards(&window), ["Drei", "Eins", "Vier"]);
    }

    /// "stands under the loop's sentence where nothing is regulated": the
    /// sentence with its reason, and the outputs the rule handed back.
    #[test]
    fn stands_under_the_loop_s_sentence_where_nothing_is_regulated() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        named(&mut window);
        with_frame(
            &mut window,
            &[(1, None, "source_lost"), (2, None, "source_lost")],
        );
        with_status(
            &mut window,
            Some(a_status(json!({
                "regulating": false, "holding": "emergency_source_lost",
                "emergency_state": "source_lost",
            }))),
        );
        assert_eq!(cards(&window), ["Eins", "Zwei"]);
        let nodes = band(&window);
        let sentence = said_at(&nodes, &speech.holding(Some("emergency_source_lost")))
            .unwrap_or_else(|| panic!("the sentence in {:?}", shown(&nodes)));
        let list = at(&nodes, Role::List, speech.regulation_outputs())
            .unwrap_or_else(|| panic!("the cards in {:?}", shown(&nodes)));
        assert!(sentence.1 < list, "{:?}", shown(&nodes));
    }

    /// "is told with its role, its name and the reason, and reached by the
    /// keyboard as a held card is".
    #[test]
    fn is_told_with_its_role_its_name_and_the_reason_and_reached_by_the_keyboard() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        named(&mut window);
        with_frame(&mut window, &[(2, None, "foreign")]);

        let why = speech
            .reason_why("foreign", None, &output(2))
            .unwrap_or_default();
        let reason = short_of(&why);
        let (button, nodes) = card(&window, "Zwei");
        assert_eq!(button.description.as_deref(), Some(reason));
        let said = names(&nodes);
        assert!(
            said.starts_with(&[
                speech.output_opens("Zwei"),
                speech.role_name("case").to_owned(),
                speech.trouble_foreign().to_owned(),
            ]),
            "{said:?}"
        );
        assert!(said_at(&nodes, reason).is_some(), "{said:?}");
        // The whole reason behind the mark at the sentence's end.
        assert!(
            nodes
                .iter()
                .any(|each| each.role == Role::Button && is_mark(&*speech, &each.name)),
            "{said:?}"
        );
        let reached = tab_to(&mut window, |each| {
            each.role == Role::Button && each.name == speech.output_opens("Zwei")
        });
        assert_eq!(reached.rect, button.rect);
    }

    /// "leads to the control page with that output's row opened".
    #[test]
    fn leads_to_the_control_page_with_that_output_s_row_opened() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        named(&mut window);
        with_frame(
            &mut window,
            &[(1, Some(40.0), "curve"), (3, None, "undriveable")],
        );

        window.press(Role::Button, &speech.output_opens("Drei"));

        assert_eq!(window.state.route.page(), Page::Control);
        assert_eq!(
            window.state.route.param(Page::Control, "open"),
            Some(output(3))
        );
    }

    /// "acknowledges that alarm with 'Quittieren' on the card, and the card
    /// then says so": the number alone, never `all`.
    #[test]
    fn acknowledges_that_alarm_with_quittieren_on_the_card() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        named(&mut window);
        with_frame(&mut window, &[(2, None, "foreign")]);
        alarmed(
            &mut window,
            &[
                naming(2, json!({ "id": 7, "code": "foreign_writer" })),
                naming(4, json!({ "id": 8, "code": "fan_stopped" })),
            ],
        );
        let (_, nodes) = card(&window, "Zwei");
        assert!(
            said_at(&nodes, &speech.alarm_title("foreign_writer", None)).is_some(),
            "{:?}",
            shown(&nodes)
        );
        let acknowledge = nodes
            .iter()
            .find(|each| each.role == Role::Button && each.name == speech.alarm_acknowledge())
            .unwrap_or_else(|| panic!("Quittieren in {:?}", shown(&nodes)));
        let _ = window.asked();

        window.press_at(acknowledge.rect.center());

        let asked: Vec<_> = window
            .asked()
            .into_iter()
            .filter(|request| request.method == "alarms.acknowledge")
            .collect();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].params, json!({ "alarms": [7], "all": false }));
        window.answer(
            Reply::AlarmsAcknowledged,
            &Ok(json!({ "acknowledged": [7] })),
        );
        window.run(2);
        let (_, nodes) = card(&window, "Zwei");
        assert!(
            !nodes
                .iter()
                .any(|each| each.role == Role::Button && each.name == speech.alarm_acknowledge()),
            "{:?}",
            shown(&nodes)
        );
    }

    /// "marks a held card whose output has an alarm in the alarm's form
    /// and colour": its rank in words, what it is about, "Quittieren", and
    /// the card edged in amber for a medium alarm and red for a high one.
    #[test]
    fn marks_a_held_card_whose_output_has_an_alarm_in_the_alarm_s_form_and_colour() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        named(&mut window);
        with_frame(&mut window, &[(1, Some(60.0), "curve")]);
        let palette = window.state.palette();
        let (button, nodes) = card(&window, "Eins");
        assert!(!window.colours_in(button.rect).contains(&palette.warn));
        assert!(!names(&nodes).contains(&speech.alarm_rank("medium", false)));

        alarmed(&mut window, &[naming(1, json!({}))]);
        let (button, nodes) = card(&window, "Eins");
        let said = names(&nodes);
        let title = speech.alarm_title("fan_stopped", None);
        let (_, last) = said_at(&nodes, &title).unwrap_or_else(|| panic!("{said:?}"));
        // What it means behind the mark after it, then its rank.
        assert_eq!(
            said.get(last + 1..last + 3),
            Some(
                &[
                    speech.explanation_of(&title),
                    speech.alarm_rank("medium", false)
                ][..]
            ),
            "{said:?}"
        );
        assert!(
            said.contains(&speech.alarm_acknowledge().to_owned()),
            "{said:?}"
        );
        // The mark is for the eye; its rank says it.
        assert!(said.iter().all(|name| name != "○"), "{said:?}");
        assert!(window.colours_in(button.rect).contains(&palette.warn));

        alarmed(&mut window, &[naming(1, json!({ "priority": "high" }))]);
        let (button, nodes) = card(&window, "Eins");
        assert!(names(&nodes).contains(&speech.alarm_rank("high", false)));
        assert!(window.colours_in(button.rect).contains(&palette.bad));
    }

    /// "puts on no card an alarm that names no output": the emergency's
    /// and the rule's lost source.
    #[test]
    fn puts_on_no_card_an_alarm_that_names_no_output() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        named(&mut window);
        with_frame(
            &mut window,
            &[(1, Some(60.0), "curve"), (2, None, "source_lost")],
        );
        alarmed(
            &mut window,
            &[
                an_alarm(
                    json!({ "id": 3, "code": "emergency_source_lost", "priority": "high",
                    "source": "cpu/0/temp/package" }),
                ),
                an_alarm(json!({ "id": 4, "code": "emergency", "priority": "high",
                    "source": null })),
            ],
        );
        for name in ["Eins", "Zwei"] {
            let (_, nodes) = card(&window, name);
            assert!(
                !names(&nodes).contains(&speech.alarm_acknowledge().to_owned()),
                "{name}: {:?}",
                shown(&nodes)
            );
        }
    }
}

/// Whether the window paints this sentence anywhere, its lines one after
/// the other (`page.text()`).
fn says(window: &Window, sentence: &str) -> bool {
    crate::pages::curve_editor::on_the_page::says(window, sentence)
}

/// The links the cards' heads lead to their pages by, in their order.
fn card_links(window: &Window) -> Vec<Widget> {
    let speech = speech();
    let opens = speech.open_page("\u{0}");
    let opens = opens.split('\u{0}').next().unwrap_or_default().to_owned();
    window
        .find_all(Role::Link)
        .into_iter()
        .filter(|each| each.name.starts_with(&opens))
        .collect()
}

/// The memory's load taken out of the layout: the service reports no
/// memory.
fn no_memory(window: &mut Window) {
    let model = &mut window.model;
    if let Some(at) = model
        .sensors
        .iter()
        .position(|sensor| sensor.id == super::MEMORY_LOAD)
    {
        model.sensors.remove(at);
        if at < model.now.len() {
            model.now.remove(at);
        }
        model.qualities.clear();
    }
    window.run(2);
}

/// No processor and no graphics described: the fixture's machine, whose
/// one card of the hardware is the memory's.
fn no_processor_nor_graphics(window: &mut Window) {
    if let Some(info) = window.model.info.as_mut() {
        info.processor = None;
        info.graphics.clear();
    }
    window.run(2);
}

/// The overview: the grid and what it draws at all.
mod view {
    use super::*;

    /// No layout yet, the connection as `connection` says: none at all,
    /// one standing, or one lost.
    fn nothing_reported(connection: Option<bool>) -> Window {
        let mut window = an_overview(Opening::default());
        window.model.layout = None;
        match connection {
            None => window.model.connection = None,
            Some(connected) => {
                window.model.connected = connected;
                if let Some(standing) = window.model.connection.as_mut() {
                    standing.connected = connected;
                }
            }
        }
        window.run(2);
        window
    }

    /// "says it is loading until the window has heard anything".
    #[test]
    fn says_it_is_loading_until_the_window_has_heard_anything() {
        let speech = speech();
        let window = nothing_reported(None);

        assert!(says(&window, speech.loading()));
        assert!(!says(&window, speech.no_layout()));
        assert!(!says(&window, speech.no_layout_offline()));
    }

    /// "says the service reported no hardware where it is connected".
    #[test]
    fn says_the_service_reported_no_hardware_where_it_is_connected() {
        let speech = speech();
        let window = nothing_reported(Some(true));

        assert!(says(&window, speech.no_layout()));
        assert!(!says(&window, speech.no_layout_offline()));
    }

    /// "says nobody reported at all where there is no service".
    #[test]
    fn says_nobody_reported_at_all_where_there_is_no_service() {
        let speech = speech();
        let window = nothing_reported(Some(false));

        assert!(says(&window, speech.no_layout_offline()));
        assert!(!says(&window, speech.no_layout()));
    }

    /// "draws no memory card where no memory was reported": a ring drawn
    /// here would read "nought bytes in use".
    #[test]
    fn draws_no_memory_card_where_no_memory_was_reported() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        no_memory(&mut window);

        let memory = speech.open_page(speech.main_memory());
        assert!(card_links(&window).iter().all(|link| link.name != memory));
    }

    /// "draws the memory card where memory was reported".
    #[test]
    fn draws_the_memory_card_where_memory_was_reported() {
        let speech = speech();
        let window = an_overview(Opening::default());

        let memory = speech.open_page(speech.main_memory());
        assert!(card_links(&window).iter().any(|link| link.name == memory));
    }

    /// "draws the five programs that hold the most memory on the memory
    /// card (ADR-0153)": asked with the memory page's ten, the first five
    /// of the answer listed under their heading.
    #[test]
    fn draws_the_five_programs_that_hold_the_most_memory_on_the_memory_card() {
        let speech = speech();
        let opening = Opening::default().size(1240.0, 2000.0);
        let (instant, seconds, address) = (opening.instant, opening.seconds, opening.address);
        let mut window = opening.open();
        let asked = window.asked();
        let programs = asked
            .iter()
            .find(|request| request.method == "memory.programs")
            .expect("the programs asked for");
        assert_eq!(programs.params, json!({ "limit": 10 }));
        let answer = crate::mock::answer_after(
            instant,
            seconds,
            0,
            address,
            &*speech,
            &[],
            "memory.programs",
            programs.params.clone(),
        );
        let named: Vec<String> = answer
            .as_ref()
            .ok()
            .and_then(|answer| answer["programs"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|program| program["name"].as_str().map(str::to_owned))
            .collect();
        assert!(named.len() > 5, "{named:?}");
        window.answer(
            programs.reply,
            &answer.map_err(crate::bridge::Failure::refused),
        );
        window.run(2);

        let all = window.widgets();
        let head = all
            .iter()
            .position(|each| each.name.to_lowercase() == speech.programs_head().to_lowercase())
            .unwrap_or_else(|| panic!("the programs' heading in {:?}", shown(&all)));
        let listed: Vec<String> = all[head..]
            .iter()
            .filter(|each| each.role == Role::Label && named.contains(&each.name))
            .map(|each| each.name.clone())
            .collect();
        assert_eq!(listed, named[..5]);
    }

    /// "asks for no programs where there is no memory card": the page
    /// read afresh without it.
    #[test]
    fn asks_for_no_programs_where_there_is_no_memory_card() {
        let mut window = an_overview(Opening::default());
        no_memory(&mut window);
        window.state.inventory = crate::inventory::Inventory::default();
        window.run(4);

        let asked: Vec<&str> = window
            .asked()
            .into_iter()
            .map(|request| request.method)
            .collect();
        assert!(asked.contains(&"storage.list"), "{asked:?}");
        assert!(!asked.contains(&"memory.programs"), "{asked:?}");
    }

    /// "draws no hour where nothing has been recorded": a layout with
    /// nothing to chart in it.
    #[test]
    fn draws_no_hour_where_nothing_has_been_recorded() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        window.model.sensors.clear();
        window.model.now.clear();
        window.model.qualities.clear();
        window.run(2);

        assert_eq!(window.state.overview.hour_at, None);
        assert!(
            window
                .try_find(
                    Role::Button,
                    &speech.span_of(&speech.history_title("temperature"), 5)
                )
                .is_none()
        );
    }

    /// "opens with the state across the grid and puts the hardware's
    /// cards in a row of their own": the band first, the memory's card
    /// under it, alone in its row (`abreast_of`).
    #[test]
    fn opens_with_the_state_across_the_grid_and_puts_the_hardware_s_cards_in_a_row_of_their_own() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        no_processor_nor_graphics(&mut window);

        let links = card_links(&window);
        assert_eq!(
            links
                .iter()
                .map(|link| link.name.as_str())
                .collect::<Vec<_>>(),
            [speech.open_page(speech.main_memory())]
        );
        let name = window.find(Role::Label, speech.system_state());
        let profile = word_at(&band(&window), speech.profile()).expect("the band's last part");
        let profile = band(&window)[profile].rect;
        assert!(links[0].rect.min.y > profile.max.y);
        // Where the band begins: one card, the row's whole width.
        assert!((links[0].rect.min.x - name.rect.min.x).abs() < 1.0);
    }

    /// "draws no row for the hardware where none of its cards is drawn".
    #[test]
    fn draws_no_row_for_the_hardware_where_none_of_its_cards_is_drawn() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        no_processor_nor_graphics(&mut window);
        no_memory(&mut window);

        assert!(
            window
                .try_find(Role::Label, speech.system_state())
                .is_some()
        );
        assert_eq!(card_links(&window), []);
    }

    /// "dims the page where the readings have stopped": the band's words in
    /// the second ink.
    #[test]
    fn dims_the_page_where_the_readings_have_stopped() {
        let speech = speech();
        let flowing = an_overview(Opening::default());
        let stopped = an_overview(Opening::default().address(crate::mock::address::Address {
            frames: crate::mock::address::FramesWord::Stop,
            ..crate::mock::address::Address::PLAIN
        }));

        assert!(flowing.model.overdue_since().is_none());
        assert!(stopped.model.overdue_since().is_some());
        let ground = stopped.state.ground_palette();
        let ink = |window: &Window| {
            let nodes = band(window);
            let name = word_at(&nodes, speech.warmest_value()).expect("the warmest");
            window.colours_in(nodes[name + 1].rect)
        };
        assert!(ink(&flowing).contains(&ground.ink));
        assert!(ink(&stopped).contains(&ground.ink_dim));
        assert!(!ink(&stopped).contains(&ground.ink));
    }

    /// "restricts nothing on a machine without a board chip": no grid, no
    /// button, and the processor the warmest.
    #[test]
    fn restricts_nothing_on_a_machine_without_a_board_chip() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_board(&mut window, &[], None);
        no_temperature(&mut window);
        reading(&mut window, "cpu/0/temp/package", Some(38.0));

        let nodes = band(&window);
        assert!(at(&nodes, Role::List, speech.board_values()).is_none());
        assert!(at(&nodes, Role::Button, speech.board_choose()).is_none());
        let warmest = word_at(&nodes, speech.warmest_value()).expect("the warmest");
        assert!(
            nodes[warmest..]
                .iter()
                .any(|each| each.name == "CPU Package"),
            "{:?}",
            shown(&nodes)
        );
    }

    /// "stand as fans with their speed on the notebook, which has no board
    /// chip": a tile with the name and the speed, no card in the loop's
    /// part, and a temperature the warmest (ADR-0185).
    #[test]
    fn stand_as_fans_with_their_speed_on_the_notebook_which_has_no_board_chip() {
        let speech = speech();
        let mut window = an_overview(Opening::default().address(crate::mock::address::Address {
            notebook: crate::mock::address::NotebookWord::Asus,
            outputs: crate::mock::address::OutputsWord::None,
            ..crate::mock::address::Address::PLAIN
        }));
        with_board(&mut window, &[], None);
        window.model.controls = Some(Vec::new());
        no_temperature(&mut window);
        reading(&mut window, "cpu/0/temp/package", Some(52.0));
        reading(&mut window, "acpi/asus/fan/cpu", Some(3600.0));
        reading(&mut window, "acpi/asus/fan/gpu", Some(3500.0));

        let name = |key: &str| {
            speech
                .notebook_fan_name(key)
                .unwrap_or_default()
                .to_uppercase()
        };
        assert_eq!(
            tiles(&window),
            [
                name("cpu"),
                super::super::figures::said(Some(3600.0), "speed", &*speech),
                name("gpu"),
                super::super::figures::said(Some(3500.0), "speed", &*speech),
            ]
        );
        let nodes = band(&window);
        assert!(at(&nodes, Role::Button, speech.board_choose()).is_some());
        assert!(at(&nodes, Role::List, speech.regulation_outputs()).is_none());
        assert!(at(&nodes, Role::Label, speech.control_duty()).is_none());
        let warmest = word_at(&nodes, speech.warmest_value()).expect("the warmest");
        assert!(
            nodes[warmest..]
                .iter()
                .any(|each| each.name == "CPU Package"),
            "{:?}",
            shown(&nodes)
        );
    }
}

/// The keyboard walked on with Tab until it stands on a control `found`
/// says yes to; that control.
fn tab_to(window: &mut Window, found: impl Fn(&Widget) -> bool) -> Widget {
    for _ in 0..120 {
        if let Some(focused) = window.focused()
            && found(&focused)
        {
            return focused;
        }
        window.key(egui::Key::Tab);
    }
    panic!("Tab never reached it in {:?}", shown(&window.widgets()))
}

/// A field focused, what it holds selected and typed over, and Enter
/// pressed (`page.commit`).
fn commit(window: &mut Window, field: &Widget, text: &str) {
    window.press_at(field.rect.center());
    window.key_with(crate::testing::CTRL, egui::Key::A);
    window.key(egui::Key::Backspace);
    if !text.is_empty() {
        window.type_text(text);
    }
    window.key(egui::Key::Enter);
}

/// The test machine's board in small for the list of choices (`VALUES`):
/// an input with no sensor, the socket, a fan named by somebody, a header
/// with no fan on an output that drives it, an unused voltage input.
fn the_values() -> Vec<Input> {
    vec![
        input("temp/0", "temperature", "SYSTIN", Some(114.0)),
        input("temp/1", "temperature", "CPUTIN", Some(41.0)),
        input("fan/0", "speed", "Fan 1", Some(912.0)),
        input("fan/4", "speed", "Fan 5", Some(0.0)),
        input("pwm/4", "load", "Fan 5 output", Some(100.0)),
        input("volt/12", "voltage", "Voltage 12", Some(0.14)),
    ]
}

/// A board's input that its table names, with its pin.
fn wired(slot: &str, name: &'static str, wiring: Value, value: f64) -> Input {
    Input {
        wiring: Some(wiring),
        ..input(slot, "voltage", name, Some(value))
    }
}

/// The list of the board's values opened over these inputs, the fan named
/// "Heck", the choice stored where `kept` says so.
fn the_list(inputs: &[Input], kept: bool) -> Window {
    let speech = speech();
    let mut window = an_overview(Opening::default());
    with_board(&mut window, inputs, None);
    let mut sensors = json!({ "names": { format!("{C}/fan/0"): "Heck" } });
    if kept {
        sensors["overview"] = json!([format!("{C}/temp/1"), format!("{C}/fan/0")]);
    }
    with_config(&mut window, json!({ "sensors": sensors }));
    window.press(Role::Button, speech.board_choose());
    window
}

/// What the list says, as a screen reader is told it.
fn list(window: &Window) -> Vec<Widget> {
    window.under(Role::Dialog, speech().board_choice())
}

/// The configuration the last `config.put` hands the service, and how to
/// answer it.
fn stored_with(window: &mut Window) -> Option<(Value, crate::requests::Reply)> {
    window
        .asked()
        .into_iter()
        .rev()
        .find(|request| request.method == "config.put")
        .map(|request| (request.params["config"].clone(), request.reply))
}

/// "the list of the board's values".
mod board_choice {
    use super::*;

    /// "groups the values by kind, in the order temperatures, fans,
    /// voltages": nothing stored, the first choice stands, and the list
    /// says so.
    #[test]
    fn groups_the_values_by_kind_in_the_order_temperatures_fans_voltages() {
        let speech = speech();
        let window = the_list(&the_values(), false);

        let list = list(&window);
        let groups: Vec<usize> = ["temperature", "speed", "voltage"]
            .iter()
            .map(|kind| {
                word_at(&list, speech.board_group(kind))
                    .unwrap_or_else(|| panic!("{kind} in {:?}", shown(&list)))
            })
            .collect();
        assert!(groups.is_sorted(), "{groups:?}");
        assert_eq!(
            list.iter()
                .filter(|each| each.role == Role::CheckBox)
                .count(),
            5
        );
        assert!(said_at(&list, speech.board_first_choice()).is_some());
        assert!(at(&list, Role::Button, speech.board_restore()).is_none());
    }

    /// "marks what cannot be right, with what the mark rests on behind it":
    /// a tip that opens on the keyboard's focus as on the pointer.
    #[test]
    fn marks_what_cannot_be_right_with_what_the_mark_rests_on_behind_it() {
        let speech = speech();
        let mut window = the_list(&the_values(), false);

        assert_eq!(speech.doubt_mark("no_sensor"), "kein Fühler?");
        assert_eq!(speech.doubt_mark("no_fan"), "kein Lüfter?");
        assert_eq!(speech.doubt_mark("stands"), "steht");
        assert_eq!(speech.doubt_mark("unused"), "unbelegt?");
        let list = list(&window);
        for doubt in ["no_sensor", "no_fan", "unused"] {
            assert!(
                at(&list, Role::Button, speech.doubt_mark(doubt)).is_some(),
                "{doubt} in {:?}",
                shown(&list)
            );
        }
        let mark = tab_to(&mut window, |each| {
            each.name == speech.doubt_mark("no_sensor")
        });
        assert_eq!(
            mark.description.as_deref(),
            Some(speech.doubt_why("no_sensor").as_str())
        );
        assert!(says(&window, &speech.doubt_why("no_sensor")));
        assert!(speech.doubt_why("no_sensor").contains("kein Fühler"));
    }

    /// "shows the chip's name small after the board table's, and none where
    /// the table has nothing": nor where the name is the pin's, and back
    /// where a name is given.
    #[test]
    fn shows_the_chip_s_name_small_after_the_board_table_s_and_none_where_the_table_has_nothing() {
        let speech = speech();
        let inputs = [
            wired("volt/0", "Vcore", json!({ "pin": "CPUVC" }), 1.05),
            input("volt/1", "voltage", "VIN1", Some(1.02)),
            wired("volt/4", "VIN0", json!({ "pin": "VIN0" }), 1.68),
            wired("volt/5", "VIN8", json!({ "pin": "VIN8" }), 1.2),
        ];
        let mut window = an_overview(Opening::default());
        with_board(&mut window, &inputs, None);
        with_config(
            &mut window,
            json!({ "sensors": { "names": { format!("{C}/volt/5"): "Lüfter-Rail" } } }),
        );
        window.press(Role::Button, speech.board_choose());

        let list = list(&window);
        let after = |hardware: &str| {
            let field = at(&list, Role::TextInput, &speech.board_rename(hardware))
                .unwrap_or_else(|| panic!("{hardware}'s field in {:?}", shown(&list)));
            // What follows the field, past egui's own run of its text.
            list[field + 1..]
                .iter()
                .find(|next| next.role != Role::TextRun)
                .map(|next| next.name.clone())
                .filter(|next| next.starts_with('·'))
        };
        assert_eq!(
            after("Vcore").as_deref(),
            Some("· CPUVC"),
            "{:?}",
            shown(&list)
        );
        assert_eq!(after("VIN1"), None);
        assert_eq!(after("VIN0"), None);
        assert_eq!(after("VIN8").as_deref(), Some("· VIN8"));
    }

    /// "marks an input the board's table has unconnected, and it can be
    /// chosen all the same".
    #[test]
    fn marks_an_input_the_board_s_table_has_unconnected_and_it_can_be_chosen_all_the_same() {
        let speech = speech();
        let inputs = [
            wired("volt/0", "Vcore", json!({ "pin": "CPUVC" }), 1.05),
            wired(
                "volt/1",
                "VIN1",
                json!({ "pin": "VIN1", "unconnected": true }),
                1.02,
            ),
        ];
        let mut window = the_list(&inputs, false);

        assert_eq!(speech.doubt_mark("unconnected"), "laut Tabelle unbelegt");
        let mark = tab_to(&mut window, |each| {
            each.name == speech.doubt_mark("unconnected")
        });
        assert_eq!(
            mark.description.as_deref(),
            Some(speech.doubt_why("unconnected").as_str())
        );
        assert!(says(&window, &speech.doubt_why("unconnected")));
        assert!(speech.doubt_why("unconnected").contains("Board-Tabelle"));

        // A mark does not decide, the table's no more than a measured one.
        let tick = window.find(Role::CheckBox, &speech.board_show("VIN1"));
        window.press_at(tick.rect.center());
        let (config, _) = stored_with(&mut window).expect("a change stored");
        assert_eq!(
            config["sensors"]["overview"],
            json!([format!("{C}/volt/0"), format!("{C}/volt/1")])
        );
    }

    /// "notes a divider of the board's table, with what it rests on behind
    /// it, and marks nothing".
    #[test]
    fn notes_a_divider_of_the_board_s_table_with_what_it_rests_on_behind_it_and_marks_nothing() {
        let speech = speech();
        let inputs = [
            wired(
                "volt/4",
                "+12 V",
                json!({ "pin": "VIN0", "divided": true }),
                12.1,
            ),
            wired("volt/0", "Vcore", json!({ "pin": "CPUVC" }), 1.05),
        ];
        let mut window = the_list(&inputs, false);

        assert_eq!(speech.board_divided(), "Teiler aus Board-Tabelle");
        let list = list(&window);
        let notes: Vec<usize> = list
            .iter()
            .enumerate()
            .filter(|(_, each)| each.role == Role::Button && each.name == speech.board_divided())
            .map(|(index, _)| index)
            .collect();
        // Once, in the divided input's row - before the second row's field.
        let vcore = at(&list, Role::TextInput, &speech.board_rename("Vcore")).expect("Vcore");
        assert_eq!(notes.len(), 1, "{:?}", shown(&list));
        assert!(notes[0] < vcore, "{:?}", shown(&list));
        // A note, not a doubt: no mark of what cannot be right.
        for doubt in [
            "no_sensor",
            "no_fan",
            "stands",
            "unused",
            "unread",
            "unconnected",
        ] {
            assert!(at(&list, Role::Button, speech.doubt_mark(doubt)).is_none());
        }
        let note = tab_to(&mut window, |each| each.name == speech.board_divided());
        assert_eq!(
            note.description.as_deref(),
            Some(speech.board_divided_why())
        );
        assert!(says(&window, speech.board_divided_why()));
    }

    /// "stores a name once it is finished, and a blank one takes it away":
    /// the name already given is no change, spaces or not.
    #[test]
    fn stores_a_name_once_it_is_finished_and_a_blank_one_takes_it_away() {
        let speech = speech();
        let mut window = the_list(&the_values(), false);

        let socket = window.find(Role::TextInput, &speech.board_rename("CPUTIN"));
        commit(&mut window, &socket, "  CPU-Sockel ");
        let (config, reply) = stored_with(&mut window).expect("the name stored");
        assert_eq!(
            config["sensors"]["names"],
            json!({ format!("{C}/temp/1"): "CPU-Sockel", format!("{C}/fan/0"): "Heck" })
        );
        window.answer(reply, &Ok(json!({ "revision": 2 })));

        let fan = window.find(Role::TextInput, &speech.board_rename("Fan 1"));
        commit(&mut window, &fan, " Heck ");
        assert_eq!(stored_with(&mut window), None);

        let fan = window.find(Role::TextInput, &speech.board_rename("Fan 1"));
        commit(&mut window, &fan, "");
        let (config, _) = stored_with(&mut window).expect("the name taken away");
        assert!(
            config["sensors"]
                .get("names")
                .is_none_or(|names| names.get(format!("{C}/fan/0")).is_none()),
            "{config}"
        );
    }

    /// "can be looked at and not changed without the right to operate":
    /// every box and field switched off, the marks still read.
    #[test]
    fn can_be_looked_at_and_not_changed_without_the_right_to_operate() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        with_board(&mut window, &the_values(), None);
        with_config(
            &mut window,
            json!({ "sensors": {
                "names": { format!("{C}/fan/0"): "Heck" },
                "overview": [format!("{C}/temp/1"), format!("{C}/fan/0")],
            } }),
        );
        with_rights(&mut window, &[Right::Read]);
        window.press(Role::Button, speech.board_choose());

        let list = list(&window);
        assert!(said_at(&list, speech.needs_operate_board()).is_some());
        let fields: Vec<&Widget> = list
            .iter()
            .filter(|each| matches!(each.role, Role::CheckBox | Role::TextInput))
            .collect();
        assert_eq!(fields.len(), 10, "{:?}", shown(&list));
        assert!(fields.iter().all(|field| field.disabled));
        let restore = window.find(Role::Button, speech.board_restore());
        assert!(restore.disabled);

        let tick = window.find(Role::CheckBox, &speech.board_show("SYSTIN"));
        window.press_at(tick.rect.center());
        window.press_at(restore.rect.center());
        assert_eq!(methods(&mut window), Vec::<&str>::new());
        // Looking is what is left.
        assert!(at(&list, Role::Button, speech.doubt_mark("no_sensor")).is_some());
    }
}

/// The processor's card in the window: what a screen reader is told of it,
/// from the link of its head to the next card's.
fn processor_card(window: &Window) -> Vec<Widget> {
    let speech = speech();
    let all = window.widgets();
    let start = all
        .iter()
        .position(|each| {
            each.role == Role::Link && each.name == speech.open_page(speech.processor())
        })
        .unwrap_or_else(|| panic!("the processor's card in {:?}", shown(&all)));
    let links = card_links(window);
    let rest = &all[start + 1..];
    let end = rest
        .iter()
        .position(|each| each.role == Role::Link && links.iter().any(|link| link.name == each.name))
        .unwrap_or(rest.len());
    rest[..end].to_vec()
}

/// "a small reading of the overview".
mod metric {
    use super::*;

    /// "says the sentence of a missing value to the keyboard, on the dash":
    /// the processor's power, which the frame says it has no value of.
    #[test]
    fn says_the_sentence_of_a_missing_value_to_the_keyboard_on_the_dash() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        let power = "cpu/0/power/package";
        let at = window
            .model
            .sensors
            .iter()
            .position(|sensor| sensor.id == power)
            .expect("the power");
        window.model.now[at] = None;
        window.model.qualities.insert(
            at,
            hwcockpit_ipc::ValueQuality {
                index: at,
                state: hwcockpit_ipc::ValueState::Missing,
                last: None,
                since: None,
            },
        );
        window.run(2);

        let sentence = "Kein Messwert: der Dienst meldet für diesen Sensor keinen Wert.";
        let dash = tab_to(&mut window, |each| {
            each.name == "–" && each.description.as_deref() == Some(sentence)
        });
        assert_eq!(dash.role, Role::Button);
        assert!(says(&window, sentence));
        // The word for a screen reader stays beside it.
        let card = processor_card(&window);
        assert!(at_word(&card, speech.value_missing()), "{:?}", shown(&card));
    }

    /// Whether a node says exactly this.
    fn at_word(nodes: &[Widget], word: &str) -> bool {
        nodes.iter().any(|each| each.name == word)
    }
}

/// "the band of the cores on the overview".
mod processor {
    use super::*;

    /// "names the line where it is pointed at, and no other line of the
    /// rule": a reading of a mark, under the pointer, no stop of Tab.
    #[test]
    fn names_the_line_where_it_is_pointed_at_and_no_other_line_of_the_rule() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        let card = processor_card(&window);
        let mark = |value: &str| {
            card.iter()
                .find(|each| each.role == Role::Label && each.name == value)
                .unwrap_or_else(|| panic!("{value} in {:?}", shown(&card)))
                .rect
        };
        let said = format!("{} {}", speech.throttle_point(), speech.celsius(92.0));

        let throttle = mark("92");
        window.hover(throttle.left_center() - egui::vec2(40.0, 0.0));
        window.run(2);
        assert!(window.texts().contains(&said), "{:?}", window.texts());

        let sixty = mark("60");
        window.hover(sixty.left_center() - egui::vec2(40.0, 0.0));
        window.run(2);
        assert!(!window.texts().contains(&said));
        let line = format!("{} {}", speech.throttle_point(), speech.celsius(60.0));
        assert!(!window.texts().contains(&line));
        // And no stop of the keyboard: nothing is told of the line.
        assert!(window.widgets().iter().all(|each| each.name != said));
    }

    /// "keeps the power and the chiplets, and names none of the page's
    /// voltages" (ADR-0183): the made-up Ryzen, no band without a
    /// temperature per core.
    #[test]
    fn keeps_the_power_and_the_chiplets_and_names_none_of_the_page_s_voltages() {
        let speech = speech();
        let window = an_overview(Opening::default().address(crate::mock::address::Address {
            cpu: crate::mock::address::CpuWord::Amd,
            ..crate::mock::address::Address::PLAIN
        }));

        let card = processor_card(&window);
        let has = |word: &str| {
            card.iter()
                .any(|each| each.name.to_lowercase() == word.to_lowercase())
        };
        assert!(has(speech.cpu_power()), "{:?}", shown(&card));
        assert!(has(speech.chiplet_peak()), "{:?}", shown(&card));
        assert!(!has(speech.cpu_cores()), "{:?}", shown(&card));
        for word in [
            speech.cpu_voltage(),
            speech.cpu_voltage_requested(),
            speech.cpu_core_power_why(),
            speech.regulator_core(),
            speech.regulator_soc(),
        ] {
            assert!(
                card.iter().all(|each| !each.name.contains(word)),
                "{word} in {:?}",
                shown(&card)
            );
        }
    }
}

/// The setup's card.
mod offer {
    use super::*;

    /// The overview with nothing set up: no profile, nothing regulated.
    fn nothing_set_up() -> Window {
        let mut window = an_overview(Opening::default());
        with_config(&mut window, json!({}));
        window
    }

    /// The setup's card's buttons, by their names.
    fn buttons(window: &Window) -> Vec<String> {
        let speech = speech();
        window
            .find_all(Role::Button)
            .into_iter()
            .map(|each| each.name)
            .filter(|name| {
                [
                    speech.start_setup(),
                    speech.setup_not_now(),
                    speech.setup_hide(),
                ]
                .contains(&name.as_str())
            })
            .collect()
    }

    /// "offers the way in where this session can follow it".
    #[test]
    fn offers_the_way_in_where_this_session_can_follow_it() {
        let speech = speech();
        let window = nothing_set_up();

        assert_eq!(
            buttons(&window),
            [speech.start_setup(), speech.setup_not_now()]
        );
        assert!(says(&window, speech.setup_offer()));
        assert!(!says(&window, speech.setup_needs_operate()));
    }

    /// The glyphs before the cards' names (asked for on 2026-11-21) leave
    /// this one out: the setup is about no device and no kind of reading,
    /// and "none rather than a wrong one".
    #[test]
    fn names_itself_with_no_glyph_before_its_name() {
        let speech = speech();
        let window = nothing_set_up();

        let main = window.find(Role::Main, "").rect;
        let found = window.glyph_before(speech.setup_heading(), main);
        assert!(found.is_none(), "{found:?}");
    }

    /// "says that the right is missing and how to get it, and offers no
    /// way in".
    #[test]
    fn says_that_the_right_is_missing_and_how_to_get_it_and_offers_no_way_in() {
        let speech = speech();
        let mut window = nothing_set_up();
        with_rights(&mut window, &[Right::Read]);

        assert!(says(&window, speech.setup_needs_operate()));
        assert!(speech.setup_needs_operate().contains("Administratoren"));
        assert_eq!(buttons(&window), [speech.setup_hide()]);
    }

    /// "says that nothing may be written, where no right would help": said
    /// once, the sentence saying where the outputs stay.
    #[test]
    fn says_that_nothing_may_be_written_where_no_right_would_help() {
        let speech = speech();
        let mut window = nothing_set_up();
        if let Some(layout) = window.model.layout.as_mut() {
            for control in &mut layout.controls {
                control.writable = false;
            }
        }
        window.run(2);

        assert!(says(&window, speech.setup_no_writable()));
        assert!(!buttons(&window).contains(&speech.start_setup().to_owned()));
        assert!(!says(&window, speech.setup_offer()));
    }

    /// "says no output follows the BIOS where the machine reports none":
    /// the notebook without a Super I/O chip.
    #[test]
    fn says_no_output_follows_the_bios_where_the_machine_reports_none() {
        let speech = speech();
        let mut window = nothing_set_up();
        if let Some(layout) = window.model.layout.as_mut() {
            layout.controls.clear();
        }
        window.model.controls = Some(Vec::new());
        window.run(2);

        assert!(says(&window, speech.setup_no_writable()));
        assert!(!says(&window, speech.setup_offer()));
        assert!(!says(&window, "alle Ausgänge folgen dem BIOS"));
    }
}

/// "the spans the overview's charts offer".
mod history_charts {
    use egui::Rect;

    use super::*;

    /// The made-up service keeping a day (`--mock-history=day`).
    fn a_day() -> Window {
        an_overview(Opening::default().address(crate::mock::address::Address {
            history: crate::mock::address::Tiers::Day,
            ..crate::mock::address::Address::PLAIN
        }))
    }

    /// The label of the chart of `kind`, as a screen reader is told of it
    /// while it draws `minutes` (ADR-0293).
    fn label(kind: &str, minutes: u32) -> String {
        let speech = speech();
        speech.span_of(&speech.history_title(kind), minutes)
    }

    /// The spans the open list offers, in their order, and the one ticked.
    fn entries(window: &Window) -> (Vec<String>, String) {
        let items: Vec<_> = window.find_all(Role::MenuItemRadio).into_iter().collect();
        let ticked = items
            .iter()
            .find(|each| each.toggled == Some(egui::accesskit::Toggled::True))
            .map(|each| each.name.clone())
            .unwrap_or_default();
        (items.into_iter().map(|each| each.name).collect(), ticked)
    }

    /// The span of the chart of `kind` chosen at its label: the label
    /// pressed, then the span's entry in its list.
    fn choose(window: &mut Window, kind: &str, from: u32, to: u32) {
        window.press(Role::Button, &label(kind, from));
        window.press(Role::MenuItemRadio, &speech().span_entry(to));
        window.run(2);
    }

    /// "offers the hour and less while the setting keeps an hour, and opens
    /// on five minutes", each chart at a label of its own.
    #[test]
    fn offers_the_hour_and_less_while_the_setting_keeps_an_hour_and_opens_on_five_minutes() {
        let mut window = an_overview(Opening::default());
        assert!(window.try_find(Role::Button, &label("speed", 5)).is_some());

        window.press(Role::Button, &label("temperature", 5));

        assert_eq!(
            entries(&window),
            (
                vec![
                    "Letzte Minute".to_owned(),
                    "Letzte 5 Minuten".to_owned(),
                    "Letzte 15 Minuten".to_owned(),
                    "Letzte Stunde".to_owned(),
                ],
                "Letzte 5 Minuten".to_owned()
            )
        );
    }

    /// "each chart keeps a span of its own, and the choice is kept for the
    /// next start" (ADR-0293): the temperature turned to a quarter of an
    /// hour, the speed left on five minutes, and the choice - the minutes
    /// under the chart's key, nothing else - handed on for `ui.json`.
    #[test]
    fn each_chart_keeps_a_span_of_its_own_and_the_choice_is_kept_for_the_next_start() {
        let mut window = an_overview(Opening::default());
        let _ = window.state.take_kept();

        choose(&mut window, "temperature", 5, 15);

        assert!(
            window
                .try_find(Role::Button, &label("temperature", 15))
                .is_some()
        );
        assert!(window.try_find(Role::Button, &label("speed", 5)).is_some());
        assert!(
            window.find_all(Role::MenuItemRadio).is_empty(),
            "the list closes"
        );
        let kept = window.state.take_kept();
        assert_eq!(
            kept,
            [crate::shell::state::Keep::ChartSpans(
                std::collections::BTreeMap::from([("overview/temperature".to_owned(), 15)])
            )]
        );
    }

    /// "opens on the span kept": a window started with a span in `ui.json`
    /// draws it at once.
    #[test]
    fn opens_on_the_span_kept() {
        let mut window = an_overview(Opening::default());
        window.state.choose_span("overview/speed", 60);
        window.run(2);

        assert!(window.try_find(Role::Button, &label("speed", 60)).is_some());
        assert!(
            window
                .try_find(Role::Button, &label("temperature", 5))
                .is_some()
        );
    }

    /// "asks for the minutes of the whole span drawn": the minutes before
    /// the readings reach the chart only where the span reaches past them.
    #[test]
    fn asks_for_the_minutes_of_the_whole_span_drawn() {
        let speech = speech();
        let mut window = a_day();
        let coarse = speech.chart_minutes();
        assert!(!window.texts().iter().any(|text| text == coarse));

        choose(&mut window, "temperature", 5, 1440);

        assert!(
            window
                .try_find(Role::Button, &label("temperature", 1440))
                .is_some()
        );
        assert!(
            window.texts().iter().any(|text| text == coarse),
            "{:?}",
            window.texts()
        );
    }

    /// "falls back to the longest span left where the setting is lowered
    /// under the one chosen", and back where it was once the setting keeps
    /// the day again: the choice was not forgotten, only not drawable.
    #[test]
    fn falls_back_to_the_longest_span_left_where_the_setting_is_lowered_under_the_one_chosen() {
        let mut window = a_day();
        choose(&mut window, "temperature", 5, 1440);
        let kept = |window: &mut Window, minutes: u32| {
            if let Some(profiles) = window.model.profiles.as_mut() {
                profiles.history_minutes = Some(minutes);
            }
            window.run(2);
        };

        kept(&mut window, 360);
        assert!(
            window
                .try_find(Role::Button, &label("temperature", 360))
                .is_some()
        );
        window.press(Role::Button, &label("temperature", 360));
        assert_eq!(
            entries(&window).0.last().map(String::as_str),
            Some("Letzte 6 Stunden")
        );
        window.key(egui::Key::Escape);

        kept(&mut window, 1440);
        assert!(
            window
                .try_find(Role::Button, &label("temperature", 1440))
                .is_some()
        );
    }

    /// The panel of the chart whose head names `title`, and its head's
    /// band: the smallest ground of the panel's colour round the title, and
    /// the sunken one inside it at its top.
    fn panel_and_head(window: &Window, title: &str) -> (Rect, Rect) {
        let palette = window.state.palette();
        let drawn = window.drawn();
        let named = drawn
            .iter()
            .find(|each| each.text.as_deref() == Some(title))
            .map_or_else(
                || panic!("{title} in {:?}", window.texts()),
                |each| each.rect,
            );
        let smallest = |fill: egui::Color32| {
            drawn
                .iter()
                .filter(|each| each.fill == Some(fill) && each.rect.contains_rect(named))
                .map(|each| each.rect)
                .min_by(|a, b| a.area().total_cmp(&b.area()))
                .unwrap_or_else(|| panic!("a ground round {title}"))
        };
        (smallest(palette.bg_panel), smallest(palette.bg_sunken))
    }

    /// "a chart's head wraps in a narrow panel and stays inside it": in a
    /// panel 310 wide, every text and picture of the head and the button of
    /// its count inside the panel and under one another where they would
    /// meet, the head taller than one line and the chart under it; in a
    /// window of 1240 the head keeps its one line.
    #[test]
    fn a_chart_s_head_wraps_in_a_narrow_panel_and_stays_inside_it() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        let title = speech
            .with_unit(
                &speech.history_title("temperature"),
                &speech.unit("temperature", None),
            )
            .to_uppercase();
        let one = crate::shell::text::line_height(crate::look::size::TEXT)
            + 2.0 * crate::look::SPACE[3]
            + 1.0;
        let (_, head) = panel_and_head(&window, &title);
        assert!((head.height() - one).abs() < 0.01, "{head:?}");

        // The column of a window 413 wide, the side bar folded: 310.
        window.resize(413.0, 3000.0);
        let (panel, head) = panel_and_head(&window, &title);
        assert!((panel.width() - 310.0).abs() < 0.01, "{panel:?}");
        assert!(head.height() > one + 1.0, "{head:?}");
        let inside = panel.shrink(1.0);
        let parts: Vec<(String, Rect)> = window
            .drawn()
            .into_iter()
            .filter(|each| {
                (each.text.is_some() || each.picture) && head.contains(each.rect.center())
            })
            .map(|each| (each.text.unwrap_or_default(), each.rect))
            .collect();
        assert!(parts.len() >= 4, "{parts:#?}");
        for (what, rect) in &parts {
            assert!(
                inside.contains_rect(*rect),
                "{what:?} {rect:?} out of {panel:?}"
            );
        }
        for (at, (what, rect)) in parts.iter().enumerate() {
            for (other, against) in &parts[at + 1..] {
                let both = rect.intersect(*against);
                assert!(
                    both.width() <= 0.0 || both.height() <= 0.0,
                    "{what:?} {rect:?} over {other:?} {against:?}"
                );
            }
        }
        let count = window
            .find_all(Role::Button)
            .into_iter()
            .filter(|each| each.name == speech.pick_open() && head.contains(each.rect.center()))
            .map(|each| each.rect)
            .next()
            .unwrap_or_else(|| panic!("the count in {head:?}"));
        assert!(inside.contains_rect(count), "{count:?}");
        // The chart's first line under the head.
        let lines: Vec<Rect> = window
            .drawn()
            .into_iter()
            .filter(|each| panel.contains_rect(each.rect) && each.rect.min.y >= head.max.y)
            .map(|each| each.rect)
            .collect();
        assert!(!lines.is_empty(), "{panel:?}");
    }
}

/// The drives as `storage.list` describes them, answered as the service
/// would: the page's sources asked afresh, the interfaces none.
fn with_drives(window: &mut Window, drives: Value) {
    window.state.inventory = crate::inventory::Inventory::default();
    window.run(1);
    let mut list = json!({});
    list["drives"] = drives;
    for request in window.asked() {
        match request.method {
            "storage.list" => window.answer(request.reply, &Ok(list.clone())),
            "network.list" => window.answer(request.reply, &Ok(json!({ "interfaces": [] }))),
            _ => {}
        }
    }
    window.run(2);
}

/// A drive as the service describes one: 500 GiB unless
/// `bytes` says otherwise, with these letters.
fn a_drive(prefix: &str, model: &str, gib: Option<u64>, volumes: Option<Value>) -> Value {
    let mut drive = json!({
        "prefix": prefix, "number": 9, "model": model, "bus": "nvme", "removable": false,
    });
    if let Some(gib) = gib {
        drive["bytes"] = json!(gib * 1024 * 1024 * 1024);
    }
    if let Some(volumes) = volumes {
        drive["volumes"] = volumes;
    }
    drive
}

/// A letter of `total` GiB with `free` of it free.
fn letter(name: &str, total: u64, free: u64) -> Value {
    let gib = 1024 * 1024 * 1024;
    json!({ "letter": name, "total": total * gib, "free": free * gib })
}

/// What a screen reader is told of the card of the drive of that model:
/// from its head, named by the model and leading to the drive's page, to
/// the next card's.
fn drive_card(window: &Window, model: &str) -> Vec<Widget> {
    let head = speech().open_page(model);
    let all = window.widgets();
    let start = all
        .iter()
        .position(|each| each.role == Role::Link && each.name == head)
        .unwrap_or_else(|| panic!("the card of {model} in {:?}", shown(&all)));
    let links = card_links(window);
    let rest = &all[start + 1..];
    let end = rest
        .iter()
        .position(|each| {
            each.role == Role::Link && links.iter().any(|link| link.name == each.name)
                || each.role == Role::ContentInfo
        })
        .unwrap_or(rest.len());
    rest[..end].to_vec()
}

/// A drive's temperature this cycle, a sensor of its own added to the
/// layout.
fn drive_reads(window: &mut Window, prefix: &str, celsius: f64) {
    drive_reading(window, prefix, Some(celsius));
}

/// A drive's temperature sensor added to the layout, with this reading in
/// the frame - none for a sensor that has no reading now.
fn drive_reading(window: &mut Window, prefix: &str, celsius: Option<f64>) {
    window.model.sensors.push(
        serde_json::from_value(json!({
            "id": format!("{prefix}/temp/composite"), "kind": "temperature",
            "name": "Composite",
        }))
        .expect("a sensor"),
    );
    window.model.now.push(celsius);
    window.run(2);
}

/// "a drive's card": what stands under
/// its head.
mod drives {
    use super::*;

    const SAMSUNG: &str = "Samsung SSD 970 EVO Plus 500GB";
    const READER: &str = "Generic Mass-Storage";

    /// "keeps the temperature, as small as it was": beside the rows of a
    /// drive with letters.
    #[test]
    fn keeps_the_temperature_as_small_as_it_was() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        drive_reads(&mut window, "storage/9", 38.0);
        with_drives(
            &mut window,
            json!([a_drive(
                "storage/9",
                SAMSUNG,
                Some(500),
                Some(json!([letter("C", 250, 50), letter("D", 200, 150)]))
            )]),
        );

        let card = names(&drive_card(&window, SAMSUNG));
        let warm = super::super::figures::said(Some(38.0), "temperature", &*speech);
        assert!(
            runs(&card, &[speech.drive_temperature(), &warm]),
            "{card:?}"
        );
        assert!(card.contains(&"C:".to_owned()), "{card:?}");
    }

    /// "is the card it was: the temperature, and nothing about space": for
    /// letters absent and for none.
    #[test]
    fn is_the_card_it_was_the_temperature_and_nothing_about_space() {
        let speech = speech();
        for volumes in [None, Some(json!([]))] {
            let mut window = an_overview(Opening::default());
            drive_reads(&mut window, "storage/9", 38.0);
            with_drives(
                &mut window,
                json!([a_drive("storage/9", SAMSUNG, Some(500), volumes.clone())]),
            );

            let card = names(&drive_card(&window, SAMSUNG));
            let warm = super::super::figures::said(Some(38.0), "temperature", &*speech);
            assert!(
                runs(&card, &[speech.drive_temperature(), &warm]),
                "{card:?}"
            );
            assert!(
                card.iter()
                    .all(|name| !name.ends_with(':') && name != "Belegung"),
                "{card:?}"
            );
        }
    }

    /// "still says a dash for a temperature the drive did not report": its
    /// sensor in the layout and no reading in the frame; and no line of a
    /// temperature at all for a drive the layout places no sensor for - a
    /// USB stick - (ADR-0026, asked for on 2026-11-21).
    #[test]
    fn still_says_a_dash_for_a_temperature_the_drive_did_not_report() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        drive_reading(&mut window, "storage/9", None);
        with_drives(
            &mut window,
            json!([a_drive("storage/9", SAMSUNG, None, None)]),
        );

        let card = names(&drive_card(&window, SAMSUNG));
        assert!(runs(&card, &[speech.drive_temperature(), "–"]), "{card:?}");

        let mut window = an_overview(Opening::default());
        with_drives(
            &mut window,
            json!([a_drive("storage/9", SAMSUNG, None, None)]),
        );
        let card = names(&drive_card(&window, SAMSUNG));
        assert!(
            card.iter()
                .all(|name| name != speech.drive_temperature() && name != "–"),
            "{card:?}"
        );
    }

    /// The card reader on `page`, with these letters, with no card in it or
    /// with one.
    fn the_reader(page: &str, volumes: Option<Value>, medium: bool) -> Window {
        let mut window = Opening::default().page(page).size(1240.0, 2000.0).open();
        let _ = window.asked();
        let mut reader = a_drive("storage/9", READER, None, volumes);
        reader["bus"] = json!("usb");
        reader["removable"] = json!(true);
        reader["medium"] = json!(medium);
        with_drives(&mut window, json!([reader]));
        window
    }

    /// "A drive without a medium has no card on the overview" (asked for on
    /// 2026-11-21): the empty reader has none - a letter left on it changes
    /// nothing -, and nothing says "kein Medium"; the same reader with a card
    /// in it has its card like any other drive's, its letter's ring and
    /// rows, and no "kein Medium".
    #[test]
    fn an_empty_reader_has_no_card_on_the_overview_and_one_with_a_card_has() {
        let speech = speech();
        for volumes in [None, Some(json!([{ "letter": "F" }]))] {
            let window = the_reader("overview", volumes, false);
            assert!(
                window
                    .try_find(Role::Link, &speech.open_page(READER))
                    .is_none(),
                "{:?}",
                shown(&window.widgets())
            );
            assert!(
                window
                    .widgets()
                    .iter()
                    .all(|each| each.name != speech.drive_no_medium()),
                "{:?}",
                shown(&window.widgets())
            );
        }
        let window = the_reader("overview", Some(json!([letter("F", 64, 40)])), true);
        let card = names(&drive_card(&window, READER));
        for name in ["F:", "Frei"] {
            assert!(card.contains(&name.to_owned()), "{name}: {card:?}");
        }
        assert!(
            !card.contains(&speech.drive_no_medium().to_owned()),
            "{card:?}"
        );
    }

    /// The drives' page keeps the empty reader: its card, named by the
    /// reader, with "kein Medium" in place of its readings and the sentence
    /// behind it.
    #[test]
    fn the_drives_page_keeps_the_empty_reader_with_kein_medium_and_why() {
        let speech = speech();
        let window = the_reader("hardware/drives", None, false);

        assert_eq!(speech.drive_no_medium(), "kein Medium");
        assert!(
            window.try_find(Role::Heading, READER).is_some(),
            "{:?}",
            shown(&window.widgets())
        );
        let widgets = window.widgets();
        let mark = widgets
            .iter()
            .find(|each| each.name == speech.drive_no_medium())
            .unwrap_or_else(|| panic!("the words in {:?}", shown(&widgets)));
        assert_eq!(mark.role, Role::Button);
        assert_eq!(
            mark.description.as_deref(),
            Some(speech.drive_no_medium_why())
        );
        assert!(
            speech
                .drive_no_medium_why()
                .contains("bleibt trotzdem aufgeführt")
        );
    }
}

/// "the overview's network card": the interfaces nothing is plugged into
/// in one line at its foot, as the service's list changes (decided on
/// 2026-11-22).
mod network {
    use super::*;

    /// An interface as `network.list` describes one.
    fn an_interface(prefix: &str, name: &str, connected: bool) -> Value {
        json!({
            "prefix": prefix, "number": 0, "name": name, "adapter": name,
            "medium": "ethernet", "connected": connected,
        })
    }

    /// The interfaces as `network.list` describes them, answered as the
    /// service would: the page's sources asked afresh, the drives none.
    fn with_interfaces(window: &mut Window, interfaces: &Value) {
        window.state.inventory = crate::inventory::Inventory::default();
        window.run(1);
        let mut list = json!({});
        list["interfaces"] = interfaces.clone();
        for request in window.asked() {
            match request.method {
                "storage.list" => window.answer(request.reply, &Ok(json!({ "drives": [] }))),
                "network.list" => window.answer(request.reply, &Ok(list.clone())),
                _ => {}
            }
        }
        window.run(2);
    }

    /// What the network card says, from its name's link on.
    fn card(window: &Window) -> Vec<Widget> {
        drive_card(window, speech().network())
    }

    /// "An interface that connects moves up into a row of its own with its
    /// rates and hour; one that disconnects goes into the foot line": the
    /// wired interface connected and the wireless not, then the other way
    /// round, then neither - the card stays and holds the line alone. The
    /// line is read as a label, no link.
    #[test]
    fn an_interface_moves_between_its_own_line_and_the_foot_line_as_it_connects() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        for (wired, wireless, quiet, lined) in [
            (true, false, "Nicht verbunden: WLAN", Some("Ethernet")),
            (false, true, "Nicht verbunden: Ethernet", Some("WLAN")),
            (false, false, "Nicht verbunden: Ethernet, WLAN", None),
        ] {
            with_interfaces(
                &mut window,
                &json!([
                    an_interface("network/0", "Ethernet", wired),
                    an_interface("network/1", "WLAN", wireless),
                ]),
            );
            let nodes = card(&window);
            let said = names(&nodes);
            assert!(said.contains(&quiet.to_owned()), "{quiet}: {said:?}");
            let foot = nodes
                .iter()
                .find(|each| each.name == quiet)
                .unwrap_or_else(|| panic!("{quiet}"));
            assert_eq!(foot.role, Role::Label);
            assert_eq!(said.last().map(String::as_str), Some(quiet), "{said:?}");
            let rates = said
                .iter()
                .filter(|each| *each == speech.network_in())
                .count();
            match lined {
                Some(name) => {
                    assert_eq!(rates, 1, "{said:?}");
                    assert!(said.contains(&name.to_owned()), "{name}: {said:?}");
                }
                None => assert_eq!(rates, 0, "{said:?}"),
            }
        }
    }
}

/// "the small hours of the overview's cards" (ADR-0293).
mod small_hours {
    use super::*;

    /// "every card's small hour takes the span chosen at the one label
    /// over the cards, and the choice is kept": an hour where nobody chose,
    /// five minutes once chosen - on the processor's card as on the
    /// others - and the minutes under `overview/small` for `ui.json`.
    #[test]
    fn every_card_s_small_hour_takes_the_span_chosen_at_the_one_label_and_it_is_kept() {
        let speech = speech();
        let mut window = an_overview(Opening::default());
        let _ = window.state.take_kept();
        let ago = |window: &Window, minutes: u32| {
            window
                .texts()
                .iter()
                .filter(|text| **text == format!("vor {minutes} min"))
                .count()
        };
        assert!(ago(&window, 60) > 0, "{:?}", window.texts());
        let labels: Vec<_> = window
            .find_all(Role::Button)
            .into_iter()
            .filter(|each| each.name == speech.span_small_of(60))
            .collect();
        assert_eq!(labels.len(), 1, "one label for every card");

        window.press(Role::Button, &speech.span_small_of(60));
        window.press(Role::MenuItemRadio, &speech.span_entry(5));
        window.run(2);

        assert!(
            window
                .try_find(Role::Button, &speech.span_small_of(5))
                .is_some()
        );
        assert_eq!(ago(&window, 60), 0, "{:?}", window.texts());
        assert!(ago(&window, 5) > 0, "{:?}", window.texts());
        assert_eq!(
            window.state.take_kept(),
            [crate::shell::state::Keep::ChartSpans(
                std::collections::BTreeMap::from([("overview/small".to_owned(), 5)])
            )]
        );
    }
}
