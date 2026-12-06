// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The writable outputs in trouble this cycle, as the system state's cards
//! draw them before the held ones (ADR-0241): an output whose reason is one
//! of [`TROUBLE`] - its curve's sensor gives nothing, or nothing a sensor of
//! its kind can give; another program writes to it; its writes kept failing
//! and HardwareCockpit gave it up; the emergency rule has no reading; or every
//! output runs at full on request. One left to its board by choice
//! (`hardware`: no profile regulates it) is none of them and stays off the
//! band, as ADR-0165 decided; so does a reason this build does not know.
//!
//! What such a card says ([`Troubled`]): the output's name and role as the
//! held cards and the control page name them, who drives it now in the
//! window's words ([`who_of`]), the first sentence of the reason the control
//! page gives at length (`reason_why`, [`short_of`]) with the whole of it
//! behind a mark, and since when where the frame says it - the moment the
//! curve's one sensor last read, for `blind` and `implausible` (ADR-0117).
//!
//! The alarms that name an output ([`alarms_of`]) stand on its card, on a
//! held one's as well. An alarm names its output by `source`
//! (`hwcockpit_ipc::Alarm`): every alarm but three - the emergency itself
//! names nothing, the rule's lost source names the sensor and the held bus
//! names the source by its prefix -, and those three name no card and stay
//! in the header's list and the band's count.

use std::collections::BTreeMap;

use hwcockpit_config::{CurveDef, Mode};
use hwcockpit_ipc::{Alarm, ControlInfo};

use super::held::{Driven, Known, Naming, Reading, curve_of, sole_sensor};
use crate::words::Words;

/// Why a frame says an output is in trouble (ADR-0241): its curve's sensor
/// failed or reads nothing credible (ADR-0025, ADR-0206), another program wrote
/// to it (ADR-0065) - and the hand-back after that failed (ADR-0272) -, it was
/// given up after its writes kept failing - and nothing reached it since (found
/// on 2026-11-20) -, the emergency rule lost its reading (ADR-0223), or every
/// output runs at full on request.
pub(crate) const TROUBLE: [&str; 8] = [
    "blind",
    "implausible",
    "foreign",
    "foreign_unreturned",
    "undriveable",
    "undriveable_unreached",
    "source_lost",
    "all_full",
];

/// An output in trouble, as its card says it (`Troubled`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Troubled {
    pub(crate) control: ControlInfo,
    pub(crate) name: String,
    /// Its role, as the configuration writes it.
    pub(crate) role: Option<String>,
    /// The frame's reason.
    pub(crate) why: String,
    /// Who drives it now, in the window's words.
    pub(crate) who: String,
    /// The reason's first sentence.
    pub(crate) reason: String,
    /// The whole reason, where it says more than its first sentence.
    pub(crate) whole: Option<String>,
    /// Since when, in milliseconds since the epoch, where the frame says.
    pub(crate) since: Option<u64>,
}

/// The cards of the outputs in trouble among those left, in the layout's
/// order.
pub(crate) fn troubled_of(
    left: &[Driven],
    assignments: &BTreeMap<String, Mode>,
    curves: &[CurveDef],
    read: &Reading<'_>,
    known: &Known,
    words: &dyn Words,
) -> Vec<Troubled> {
    left.iter()
        .filter(|driven| TROUBLE.contains(&driven.why.as_str()))
        .map(|driven| {
            let control = &driven.control;
            let said = words
                .reason_why(&driven.why, driven.duty, &control.id)
                .unwrap_or_else(|| words.reason(&driven.why, driven.duty, &control.id));
            let reason = short_of(&said).to_owned();
            let whole = (reason.len() < said.len()).then_some(said);
            Troubled {
                control: control.clone(),
                name: known.display_name(control),
                role: known.roles.get(&control.id).cloned(),
                why: driven.why.clone(),
                who: who_of(control, driven.duty, &driven.why, words),
                reason,
                whole,
                since: since_of(driven, assignments, curves, read),
            }
        })
        .collect()
}

/// Who drives an output in trouble now, in the window's words: another
/// program where one wrote to it; nothing that reached it where it was given
/// up and neither its hand-back is confirmed nor does it run at full; the
/// output at full where it was given up, lost the rule's reading or runs at
/// full on request and the frame carries a full duty; a fixed duty where its
/// failure behaviour holds one, the value that behaviour sets; its board or
/// device where the frame carries none - the words the control page's mode
/// says that in (`mode_itself`).
pub(crate) fn who_of(
    control: &ControlInfo,
    duty: Option<f64>,
    why: &str,
    words: &dyn Words,
) -> String {
    match duty {
        _ if matches!(why, "foreign" | "foreign_unreturned") => words.trouble_foreign().to_owned(),
        // Not its device's own regulation: nothing has reached the output
        // (found on 2026-11-20).
        _ if why == "undriveable_unreached" => words.trouble_unreached().to_owned(),
        Some(duty)
            if duty >= 100.0 && matches!(why, "undriveable" | "source_lost" | "all_full") =>
        {
            words.trouble_full().to_owned()
        }
        Some(duty) => words.control_fixed(duty),
        None => words.mode_itself(&control.id),
    }
}

/// A reason's first sentence: up to the first full stop a space follows,
/// the whole where there is none.
pub(crate) fn short_of(said: &str) -> &str {
    said.find(". ")
        .and_then(|at| said.get(..=at))
        .unwrap_or(said)
}

/// Since when an output is in trouble, where the frame says it: the moment
/// the one sensor its curve reads last read, for a curve without a reading
/// (`since` of its quality, ADR-0117). Nothing for the other reasons, and
/// nothing for a curve that reads several sensors or none.
fn since_of(
    driven: &Driven,
    assignments: &BTreeMap<String, Mode>,
    curves: &[CurveDef],
    read: &Reading<'_>,
) -> Option<u64> {
    if !matches!(driven.why.as_str(), "blind" | "implausible") {
        return None;
    }
    let curve = curve_of(assignments.get(&driven.control.id)?, curves)?;
    read.quality(sole_sensor(curve)?)?.since
}

/// The alarms of the list that name this output, in the list's order.
pub(crate) fn alarms_of(alarms: &[Alarm], control: &str) -> Vec<Alarm> {
    alarms
        .iter()
        .filter(|alarm| alarm.source.as_deref() == Some(control))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    //! Which outputs are in trouble, and what their cards say.

    use serde_json::json;

    use super::*;
    use crate::alarms::tests::an_alarm;
    use crate::curves::fixtures::{a_control, a_sensor};
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const C: &str = "lpc/nct6798d";
    const SYSTIN: &str = "lpc/nct6798d/temp/0";

    fn speech(language: &str) -> Speech {
        Speech::new(Locale::restore(Some(language), None, "de-DE"))
    }

    fn output(slot: usize) -> ControlInfo {
        a_control(&format!("{C}/control/{slot}"), json!({}))
    }

    fn left(slot: usize, duty: Option<f64>, why: &str) -> Driven {
        Driven {
            control: output(slot),
            duty,
            why: why.to_owned(),
        }
    }

    fn curves() -> Vec<CurveDef> {
        serde_json::from_value(json!([
            { "id": "case", "name": "Gehäuse", "type": "graph", "sensor": SYSTIN,
              "points": [[30, 20], [80, 100]] },
            { "id": "both", "name": "Beide", "type": "mix", "operation": "max",
              "curves": ["case", "case"] },
        ]))
        .expect("curves")
    }

    /// The cards of `left`, the first output following "case" and the
    /// second "both", SYSTIN stale since that moment.
    fn cards(left: &[Driven], since: Option<u64>, known: &Known) -> Vec<Troubled> {
        let sensors = [a_sensor(SYSTIN, "temperature", "SYSTIN")];
        let now = [None];
        let qualities = BTreeMap::from([(
            0,
            serde_json::from_value(json!({ "index": 0, "state": "stale", "last": 31.5,
                "since": since }))
            .expect("a quality"),
        )]);
        let read = Reading {
            sensors: &sensors,
            now: &now,
            qualities: &qualities,
            controls: None,
        };
        let assignments = BTreeMap::from([
            (
                output(1).id,
                Mode::Curve {
                    curve: "case".to_owned(),
                },
            ),
            (
                output(2).id,
                Mode::Curve {
                    curve: "both".to_owned(),
                },
            ),
        ]);
        let speech = speech("de");
        troubled_of(left, &assignments, &curves(), &read, known, &*speech)
    }

    /// "a card for every output in trouble, none for one with its board by
    /// choice": every reason of the decision, and `hardware` and a reason
    /// this build does not know left off.
    #[test]
    fn a_card_for_every_output_in_trouble_and_none_for_one_with_its_board_by_choice() {
        let mut every: Vec<Driven> = TROUBLE
            .iter()
            .enumerate()
            .map(|(slot, why)| left(slot, None, why))
            .collect();
        every.push(left(TROUBLE.len(), None, "hardware"));
        every.push(left(TROUBLE.len() + 1, None, "from_later"));
        let shown = cards(&every, None, &Known::default());
        assert_eq!(
            shown
                .iter()
                .map(|card| card.why.as_str())
                .collect::<Vec<_>>(),
            TROUBLE
        );
        assert_eq!(
            shown
                .iter()
                .map(|card| card.control.id.clone())
                .collect::<Vec<_>>(),
            (0..TROUBLE.len())
                .map(|slot| output(slot).id)
                .collect::<Vec<_>>()
        );
    }

    /// "names each by the stored name and role, as the held cards do".
    #[test]
    fn names_each_by_the_stored_name_and_role_as_the_held_cards_do() {
        let known = Known {
            names: BTreeMap::from([(output(1).id, "Gehäuse vorn".to_owned())]),
            roles: BTreeMap::from([(output(1).id, "case".to_owned())]),
            ..Known::default()
        };
        let shown = cards(
            &[left(1, None, "blind"), left(3, None, "foreign")],
            None,
            &known,
        );
        assert_eq!(shown[0].name, "Gehäuse vorn");
        assert_eq!(shown[0].role.as_deref(), Some("case"));
        assert_eq!(shown[1].name, output(3).name);
        assert_eq!(shown[1].role, None);
    }

    /// "says who drives it now in the window's words": its board or device
    /// where the frame carries no duty, another program, at full, or the
    /// fixed duty of its failure behaviour.
    #[test]
    fn says_who_drives_it_now_in_the_window_s_words() {
        let german = speech("de");
        let cooler = a_control("gpu/nvidia/0/cooler/0", json!({}));
        let who = |control: &ControlInfo, duty: Option<f64>, why: &str| {
            who_of(control, duty, why, &*german)
        };
        assert_eq!(who(&output(1), None, "blind"), "BIOS regelt selbst");
        assert_eq!(who(&cooler, None, "undriveable"), "Gerät regelt selbst");
        // Given up on, and nothing has reached it since - not its device's
        // own regulation (found on 2026-11-20).
        assert_eq!(
            who(&cooler, None, "undriveable_unreached"),
            "nicht erreicht"
        );
        assert_eq!(who(&output(1), None, "source_lost"), "BIOS regelt selbst");
        assert_eq!(who(&output(1), None, "foreign"), "Fremdes Programm");
        // Left with that program, its hand-back refused (ADR-0272).
        assert_eq!(
            who(&output(1), None, "foreign_unreturned"),
            "Fremdes Programm"
        );
        for why in ["undriveable", "source_lost", "all_full"] {
            assert_eq!(who(&output(1), Some(100.0), why), "läuft voll", "{why}");
        }
        assert_eq!(who(&output(1), Some(60.0), "blind"), "fest auf 60 %");
        assert_eq!(
            who(&output(1), Some(100.0), "implausible"),
            "fest auf 100 %"
        );
        let english = speech("en");
        assert_eq!(
            who_of(&output(1), None, "foreign", &*english),
            "Another program"
        );
        assert_eq!(
            who_of(&output(1), Some(100.0), "all_full", &*english),
            "runs at full"
        );
        assert_eq!(
            who_of(&cooler, None, "undriveable_unreached", &*english),
            "not reached"
        );
    }

    /// "says the reason's first sentence, and the whole of it where it says
    /// more": in both catalogues, for every reason with and without a duty.
    #[test]
    fn says_the_reason_s_first_sentence_and_the_whole_of_it_where_it_says_more() {
        for language in ["de", "en"] {
            let speech = speech(language);
            for why in TROUBLE {
                for duty in [None, Some(100.0)] {
                    let whole = speech
                        .reason_why(why, duty, &output(1).id)
                        .unwrap_or_else(|| panic!("{why} in {language}"));
                    let first = short_of(&whole);
                    assert!(
                        !first.is_empty() && first.ends_with('.') && whole.starts_with(first),
                        "{why} {duty:?} in {language}: {first}"
                    );
                }
            }
        }
        let shown = cards(
            &[left(3, None, "foreign"), left(4, Some(100.0), "all_full")],
            None,
            &Known::default(),
        );
        assert_eq!(
            shown[0].reason,
            "Ein anderes Programm schreibt auf diesen Ausgang."
        );
        assert!(shown[0].whole.as_deref().is_some_and(
            |whole| whole.starts_with(&shown[0].reason) && whole.len() > shown[0].reason.len()
        ));
        // One sentence and nothing more: no whole to put behind a mark.
        assert_eq!(shown[1].whole, None);
        assert_eq!(short_of("Eins. Zwei."), "Eins.");
        assert_eq!(short_of("Nur eins"), "Nur eins");
    }

    /// "says since when where the frame says it": the moment the curve's one
    /// sensor last read, and nothing for a combination or another reason.
    #[test]
    fn says_since_when_where_the_frame_says_it() {
        let at = 1_760_252_665_000;
        let shown = cards(
            &[
                left(1, None, "blind"),
                left(2, None, "blind"),
                left(3, None, "foreign"),
            ],
            Some(at),
            &Known::default(),
        );
        assert_eq!(shown[0].since, Some(at));
        assert_eq!(shown[1].since, None);
        assert_eq!(shown[2].since, None);
        let unknown = cards(&[left(1, None, "implausible")], None, &Known::default());
        assert_eq!(unknown[0].since, None);
    }

    /// "finds the alarms that name the output, and none that name a sensor
    /// or nothing".
    #[test]
    fn finds_the_alarms_that_name_the_output_and_none_that_name_a_sensor_or_nothing() {
        let named = |id: u64, code: &str, source: Option<&str>| {
            let mut alarm = an_alarm(id, code, "high", "active_unacknowledged", 0);
            alarm.source = source.map(str::to_owned);
            alarm
        };
        let front = output(1).id;
        let list = [
            named(1, "emergency", None),
            named(2, "fan_stopped", Some(&front)),
            named(3, "emergency_source_lost", Some(SYSTIN)),
            named(4, "bus_held", Some(C)),
            named(5, "sensor_failed", Some(&front)),
            named(6, "foreign_writer", Some(&output(2).id)),
        ];
        assert_eq!(
            alarms_of(&list, &front)
                .iter()
                .map(|alarm| alarm.id)
                .collect::<Vec<_>>(),
            [2, 5]
        );
        assert_eq!(alarms_of(&list, &output(3).id), Vec::<Alarm>::new());
    }
}
