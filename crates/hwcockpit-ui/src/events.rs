// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The occasions the service named, paired into things that happened.
//!
//! The service says `emergency_on` when the rule takes hold and
//! `emergency_off` when it lets go (ADR-0030) - as events at `warn` where the
//! rule holds outputs at 100 %, and since ADR-0139 as notices at `info` where
//! it holds with nothing to move (`announce_emergency` in
//! `crates/hwcockpitd/src/control.rs`). As two lines in a list that reads
//! "took hold, took hold" and never says how long any of them lasted. So the
//! two are put back together here: one entry with a beginning, an end and
//! the span between them. What has no end yet says so; an ending whose
//! beginning has fallen out of the buffer stands on its own, because it is
//! still true that it happened.
//!
//! A band the reading flutters across is one thing that happened, not
//! twenty-two, so a second folding puts a run of them into one entry that
//! says how many (ADR-0075).
//!
//! The alarms of ADR-0105 have the same shape and are paired the same way,
//! by the output they are about ([`PAIRS`]).
//!
//! Plain arithmetic on plain lists. What the entries read like is the
//! catalogue's (`event_code`), which is also what decides whether two of
//! them are the same thing - the reason [`Said`] is a parameter here.

use std::collections::BTreeSet;

use hwcockpit_ipc::{Alarm, LogEntry};

use crate::words::shared::field_word;

/// An occasion that begins something, with the one that ends it (`PAIRS`):
/// the beginning's code, the ending's code, the field of both lines that
/// names what it is about - the output (`control`), for the rule's lost
/// source the sensor, for a held bus the source (`backend`); nothing for the
/// emergency, which is about the whole machine - and the alarm of `system.status` that is still active while it
/// has not ended (ADR-0105).
struct Pair {
    begin: &'static str,
    end: &'static str,
    by: Option<&'static str>,
    alarm: &'static str,
}

/// The pairs, `emergency_on` the first (ADR-0030), the other six with the
/// alarms; `foreign_write` is ended by a notice of the alarm's,
/// `foreign_writer_gone`, and `bus_held` by `bus_free`, whose alarm is
/// `bus_held` again (ADR-0220), and `control_undriveable` by
/// `control_driven_again`, the output taken back (ADR-0223; the codes:
/// `say` in `hwcockpitd/src/alarms.rs`, `Event` in
/// `hwcockpitd/src/eventlog.rs`). And `lost_source_handback` by
/// `lost_source_takeover` (ADR-0223; `announce_yield` in
/// `hwcockpitd/src/control.rs`): every output with its firmware for want of
/// the rule's source, about the whole machine - so it stays on the
/// service's card - and still going on while the rule's alarm for its
/// source stands.
const PAIRS: [Pair; 10] = [
    Pair {
        begin: "emergency_on",
        end: "emergency_off",
        by: None,
        alarm: "emergency",
    },
    // A graphics card's or a drive's own rule (ADR-0253), by the device's
    // temperature, which its alarm `emergency` names as its source.
    Pair {
        begin: "device_emergency_on",
        end: "device_emergency_off",
        by: Some("sensor"),
        alarm: "emergency",
    },
    Pair {
        begin: "fan_stopped",
        end: "fan_turns_again",
        by: Some("control"),
        alarm: "fan_stopped",
    },
    Pair {
        begin: "pump_stopped",
        end: "pump_turns_again",
        by: Some("control"),
        alarm: "pump_stopped",
    },
    Pair {
        begin: "emergency_source_lost",
        end: "emergency_source_back",
        by: Some("sensor"),
        alarm: "emergency_source_lost",
    },
    Pair {
        begin: "sensor_failed",
        end: "sensor_back",
        by: Some("control"),
        alarm: "sensor_failed",
    },
    Pair {
        begin: "foreign_write",
        end: "foreign_writer_gone",
        by: Some("control"),
        alarm: "foreign_writer",
    },
    Pair {
        begin: "bus_held",
        end: "bus_free",
        by: Some("backend"),
        alarm: "bus_held",
    },
    Pair {
        begin: "control_undriveable",
        end: "control_driven_again",
        by: Some("control"),
        alarm: "control_undriveable",
    },
    Pair {
        begin: "lost_source_handback",
        end: "lost_source_takeover",
        by: None,
        alarm: "emergency_source_lost",
    },
];

/// The pair a code begins.
fn begun_by(code: &str) -> Option<&'static Pair> {
    PAIRS.iter().find(|pair| pair.begin == code)
}

/// The pair a code ends (`ENDS`).
fn ended_by(code: &str) -> Option<&'static Pair> {
    PAIRS.iter().find(|pair| pair.end == code)
}

/// What a beginning or an ending is about, as the key that pairs them: the
/// beginning's code and the value of its field.
fn key_of(begin: &str, by: Option<&str>, fields: Option<&str>) -> String {
    let about = by.and_then(|by| field_word(fields, by)).unwrap_or("");
    format!("{begin}|{about}")
}

/// The value of the field that names what an occasion is about, if any
/// (`about_of`).
fn about_of(by: Option<&str>, fields: Option<&str>) -> Option<String> {
    by.and_then(|by| field_word(fields, by)).map(str::to_owned)
}

/// One thing that happened, as a list shows it (`Occasion`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Occasion {
    /// The code and when it began.
    pub(crate) key: String,
    /// The language-neutral code, for `event_code`.
    pub(crate) code: String,
    /// When it began, in milliseconds since the Unix epoch - the newest of
    /// them where the entry stands for several.
    pub(crate) at: u64,
    /// When it ended, for the ones that have an end; again the newest.
    pub(crate) until: Option<u64>,
    /// Whether it began and no end arrived in this stretch of buffer. Not
    /// the same as "still going on": see [`ongoing`].
    pub(crate) running: bool,
    /// What it is about, for an occasion of the pairs that names it.
    pub(crate) about: Option<String>,
    /// The level of the line it came from.
    pub(crate) level: String,
    /// The fields of that line, for the ones that carry any.
    pub(crate) fields: Option<String>,
    /// How many of them this entry stands for: one, unless it was folded.
    pub(crate) times: u32,
    /// How long they lasted all told, in milliseconds - the sum over the
    /// ones that ended, and nothing where none of them did. Summed before
    /// [`lasted`] rounds, because 22 holds of 2,6 seconds are 57 and not 66.
    pub(crate) duration: Option<i64>,
}

/// What one occasion reads like, which decides whether two of them are the
/// same thing (`Said`): `event_code` of the catalogue.
pub(crate) type Said<'a> = &'a dyn Fn(&str, Option<&str>) -> String;

/// The occasions in a stretch of log, newest first (`occasions`): the
/// entries as the service sends them, oldest first, made into what a person
/// would call events.
pub(crate) fn occasions(entries: &[LogEntry], said: Said<'_>) -> Vec<Occasion> {
    let mut found: Vec<Occasion> = Vec::new();
    // Where each beginning that has not ended yet sits in `found`, by what
    // it is about. A second beginning of the same key takes the place of the
    // first, which then stays without an end: the rule cannot take hold twice
    // without letting go in between (ADR-0020), nor an alarm be raised twice
    // without clearing.
    let mut open: Vec<(String, usize)> = Vec::new();
    for entry in entries {
        let Some(code) = entry.code.as_deref().filter(|code| !code.is_empty()) else {
            continue;
        };
        let fields = Some(entry.fields.as_str()).filter(|fields| !fields.is_empty());
        if let Some(pair) = ended_by(code) {
            let key = key_of(pair.begin, pair.by, fields);
            if let Some(slot) = open.iter().position(|(open, _)| *open == key) {
                let (_, at) = open.remove(slot);
                if let Some(begun) = found.get_mut(at) {
                    begun.until = Some(entry.at);
                    begun.duration = Some(signed(entry.at) - signed(begun.at));
                    begun.running = false;
                }
                continue;
            }
            // Its beginning has fallen out of the buffer. It still happened.
            found.push(Occasion {
                key: format!("{code}:{}", entry.at),
                code: code.to_owned(),
                at: entry.at,
                until: None,
                running: false,
                about: about_of(pair.by, fields),
                level: entry.level.clone(),
                fields: fields.map(str::to_owned),
                times: 1,
                duration: None,
            });
            continue;
        }
        let pair = begun_by(code);
        found.push(Occasion {
            key: format!("{code}:{}", entry.at),
            code: code.to_owned(),
            at: entry.at,
            until: None,
            running: pair.is_some(),
            about: about_of(pair.and_then(|pair| pair.by), fields),
            level: entry.level.clone(),
            fields: fields.map(str::to_owned),
            times: 1,
            duration: None,
        });
        if let Some(pair) = pair {
            let key = key_of(code, pair.by, fields);
            open.retain(|(open, _)| *open != key);
            open.push((key, found.len() - 1));
        }
    }
    let mut folded = fold(found, said);
    folded.reverse();
    folded
}

/// Milliseconds as a signed number, for a span that may come out negative
/// where two lines arrived out of order.
fn signed(ms: u64) -> i64 {
    i64::try_from(ms).unwrap_or(i64::MAX)
}

/// What `system.status` says about now, the second witness for an occasion
/// that has no end in the buffer (`Now`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Now<'a> {
    /// Whether the emergency rule holds right now, whatever it moves
    /// (`hold_of` in `emergency.rs`): the only witness where it holds with
    /// nothing to move, which raises no alarm (ADR-0139).
    pub(crate) holds: bool,
    /// The service's alarm list (ADR-0105); empty where there is none.
    pub(crate) alarms: &'a [Alarm],
}

/// The places in `found` (newest first) of the entries that may say they
/// are still going on (`ongoing`): the rule holds right now, or the alarm
/// the pair belongs to is active on the service's list for the same output
/// or sensor. Where it is, the one still going on is the newest unended
/// entry of that key; every older one without an end is one whose end is
/// simply not here.
pub(crate) fn ongoing(found: &[Occasion], now: Now<'_>) -> BTreeSet<usize> {
    let mut still = BTreeSet::new();
    let mut asked: BTreeSet<String> = BTreeSet::new();
    for (at, one) in found.iter().enumerate() {
        let Some(pair) = begun_by(&one.code) else {
            continue;
        };
        if !one.running {
            continue;
        }
        let about = one.about.as_deref().unwrap_or("");
        if !asked.insert(format!("{}|{about}", one.code)) {
            continue;
        }
        // A pair about the whole machine is witnessed by its alarm whatever
        // that alarm is about: the hand-back for a lost source by the
        // rule's alarm for that source.
        let raised = now.alarms.iter().any(|alarm| {
            alarm.code == pair.alarm
                && (pair.by.is_none() || alarm.source.as_deref().unwrap_or("") == about)
                && crate::alarms::active(alarm)
        });
        if raised || (one.code == "emergency_on" && now.holds) {
            still.insert(at);
        }
    }
    still
}

/// A run of the same thing, as one entry (`fold`, ADR-0075): what carries
/// the same code, the same level, is about the same and reads the same -
/// and only a run, never two that something else stands between. Takes
/// them oldest first and gives them back that way.
fn fold(found: Vec<Occasion>, said: Said<'_>) -> Vec<Occasion> {
    let mut folded: Vec<Occasion> = Vec::new();
    for one in found {
        if let Some(before) = folded.last_mut()
            && before.code == one.code
            && before.level == one.level
            && before.about == one.about
            && said(&before.code, before.fields.as_deref())
                == said(&one.code, one.fields.as_deref())
        {
            // `one` is the newer of the two, so the entry takes its moment,
            // its end and its state.
            before.times += 1;
            before.key = one.key;
            before.at = one.at;
            before.until = one.until;
            before.running = one.running;
            before.fields = one.fields;
            if let Some(duration) = one.duration {
                before.duration = Some(before.duration.unwrap_or(0) + duration);
            }
            continue;
        }
        folded.push(one);
    }
    folded
}

/// Whether an occasion is about the service as a whole, rather than about
/// one output or one sensor (`about_service`, ADR-0129): what a pair names a
/// subject for is not, decided by the code and not by whether the line
/// carried the field.
pub(crate) fn about_service(occasion: &Occasion) -> bool {
    if let Some(pair) = begun_by(&occasion.code) {
        return pair.by.is_none();
    }
    ended_by(&occasion.code).is_none_or(|pair| pair.by.is_none())
}

/// How long an occasion lasted, in whole seconds - or nothing where none of
/// what it stands for ended (`lasted`).
pub(crate) fn lasted(occasion: &Occasion) -> Option<u64> {
    occasion.duration.map(|duration| {
        // A half rounded up; never under nought.
        #[expect(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a span of milliseconds, far inside f64 and u64"
        )]
        let seconds = (duration as f64 / 1000.0 + 0.5).floor().max(0.0) as u64;
        seconds
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emergency::hold_of;
    use crate::words::Speech;

    /// A line as the window's fixture writes it: at `at`
    /// milliseconds, `warn`, with what is given.
    fn a_line(at: u64, code: Option<&str>, level: &str, fields: &str) -> LogEntry {
        LogEntry {
            at,
            level: level.to_owned(),
            target: "hwcockpitd".to_owned(),
            message: "something happened".to_owned(),
            code: code.map(str::to_owned),
            fields: fields.to_owned(),
        }
    }

    /// A line of a code alone, `warn`, at `seconds`.
    fn coded(seconds: u64, code: &str) -> LogEntry {
        a_line(seconds * 1000, Some(code), "warn", "")
    }

    /// The rule takes hold at `ms`, with the outputs it had.
    fn took_hold(ms: u64, controls: u32, level: &str) -> LogEntry {
        a_line(
            ms,
            Some("emergency_on"),
            level,
            &format!("controls={controls}"),
        )
    }

    /// And lets go, at the level the service really uses.
    fn let_go(ms: u64) -> LogEntry {
        a_line(ms, Some("emergency_off"), "info", "")
    }

    /// A sentence of the code alone, which folds every occasion of one code
    /// into its neighbour.
    fn by_code(code: &str, _: Option<&str>) -> String {
        code.to_owned()
    }

    fn german() -> Speech {
        Speech::default()
    }

    fn event_code(code: &str, fields: Option<&str>) -> String {
        german().event_code(code, fields)
    }

    fn twenty_two() -> Vec<LogEntry> {
        (0..22)
            .flat_map(|which| {
                [
                    took_hold(which * 60_000, 0, "warn"),
                    let_go(which * 60_000 + 3000),
                ]
            })
            .collect()
    }

    #[test]
    fn the_rule_s_two_lines_are_one_entry_with_the_span_between_them() {
        let found = occasions(&[took_hold(0, 0, "warn"), let_go(16_000)], &by_code);
        let held = &found[0];
        assert_eq!(held.code, "emergency_on");
        assert_eq!(
            (held.at, held.until, held.running),
            (0, Some(16_000), false)
        );
        assert_eq!(lasted(held), Some(16));

        // Still going on where no letting go arrived.
        let found = occasions(&[took_hold(0, 0, "warn")], &by_code);
        assert!(found[0].running);
        assert_eq!(lasted(&found[0]), None);

        // A letting go whose beginning fell out of the buffer is kept.
        let found = occasions(&[let_go(16_000)], &by_code);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code, "emergency_off");
        assert!(!found[0].running);
        assert_eq!(lasted(&found[0]), None);
    }

    #[test]
    fn a_line_that_names_no_occasion_is_passed_over_and_the_rest_comes_newest_first() {
        assert_eq!(
            occasions(
                &[
                    a_line(1000, None, "warn", ""),
                    a_line(3000, Some(""), "warn", ""),
                ],
                &by_code
            ),
            []
        );
        let found = occasions(&[coded(1, "panicked"), coded(2, "loop_stalled")], &by_code);
        let codes: Vec<&str> = found.iter().map(|one| one.code.as_str()).collect();
        assert_eq!(codes, ["loop_stalled", "panicked"]);
        let crashed = &occasions(&[coded(5, "panicked")], &by_code)[0];
        assert!(!crashed.running);
        assert_eq!(crashed.times, 1);
        assert_eq!(lasted(crashed), None);
    }

    #[test]
    fn a_run_of_the_same_thing_is_one_entry_at_the_newest_with_the_sum_of_their_spans() {
        let found = occasions(&twenty_two(), &by_code);
        assert_eq!(found.len(), 1);
        let run = &found[0];
        assert_eq!(run.times, 22);
        assert_eq!(run.at, 21 * 60 * 1000);
        assert_eq!(run.until, Some((21 * 60 + 3) * 1000));
        // 22 times three seconds, not the 21 minutes from the first to the
        // last: between two holds the rule was not holding.
        assert_eq!(lasted(run), Some(66));

        // Added before it is rounded: three times 2,6 seconds are 8, not 9.
        let run = &occasions(
            &[
                took_hold(0, 0, "warn"),
                let_go(2600),
                took_hold(10_000, 0, "warn"),
                let_go(12_600),
                took_hold(20_000, 0, "warn"),
                let_go(22_600),
            ],
            &by_code,
        )[0];
        assert_eq!(lasted(run), Some(8));

        // The state of the newest of them, and the ended ones still counted.
        let mut lines = twenty_two();
        lines.push(took_hold(22 * 60_000, 0, "warn"));
        let run = &occasions(&lines, &by_code)[0];
        assert_eq!(run.times, 23);
        assert!(run.running);
        assert_eq!(lasted(run), Some(66));

        let one = &occasions(&[took_hold(0, 0, "warn"), let_go(3000)], &by_code)[0];
        assert_eq!((one.times, lasted(one)), (1, Some(3)));
    }

    #[test]
    fn nothing_is_folded_across_something_else_another_level_or_another_sentence() {
        let found = occasions(
            &[
                took_hold(0, 0, "warn"),
                let_go(3000),
                a_line(120_000, Some("panicked"), "error", ""),
                took_hold(240_000, 0, "warn"),
                let_go(243_000),
            ],
            &by_code,
        );
        let seen: Vec<(&str, u32)> = found
            .iter()
            .map(|one| (one.code.as_str(), one.times))
            .collect();
        assert_eq!(
            seen,
            [("emergency_on", 1), ("panicked", 1), ("emergency_on", 1)]
        );

        let found = occasions(
            &[
                a_line(1000, Some("hand_back_failed"), "warn", ""),
                a_line(2000, Some("hand_back_failed"), "error", ""),
            ],
            &by_code,
        );
        let seen: Vec<(&str, u32)> = found
            .iter()
            .map(|one| (one.level.as_str(), one.times))
            .collect();
        assert_eq!(seen, [("error", 1), ("warn", 1)]);

        let by_field =
            |code: &str, fields: Option<&str>| format!("{code} {}", fields.unwrap_or(""));
        let found = occasions(
            &[
                took_hold(0, 0, "warn"),
                let_go(3000),
                took_hold(10_000, 2, "warn"),
                let_go(13_000),
            ],
            &by_field,
        );
        assert_eq!(
            found.iter().map(|one| one.times).collect::<Vec<_>>(),
            [1, 1]
        );

        // Every code folds, not only the emergency.
        let found = occasions(
            &[
                coded(1, "hand_back_failed"),
                coded(2, "hand_back_failed"),
                coded(3, "hand_back_failed"),
            ],
            &by_code,
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].times, 3);
    }

    #[test]
    fn an_entry_says_what_the_rule_did_and_how_often() {
        let said = event_code("emergency_on", Some("controls=0"));
        assert!(said.contains("Notfallschwelle") && said.contains("keinen Ausgang"));
        let said = event_code("emergency_on", Some("controls=3"));
        assert!(said.contains("hat gegriffen") && said.contains("auf voll"));
        for fields in [None, Some("revision=21"), Some("controls=none")] {
            assert_eq!(
                event_code("emergency_on", fields),
                "Die Notfallregel hat gegriffen."
            );
        }
        assert_eq!(
            event_code("emergency_on", Some("revision=21 controls=0 drives=1")),
            event_code("emergency_on", Some("controls=0"))
        );
        assert_eq!(event_code("something_new", None), "something_new");

        let entry = Occasion {
            key: "emergency_on:0".to_owned(),
            code: "emergency_on".to_owned(),
            at: 0,
            until: None,
            running: false,
            about: None,
            level: "warn".to_owned(),
            fields: Some("controls=2".to_owned()),
            times: 22,
            duration: None,
        };
        let words = german();
        assert_eq!(
            words.event_said(&entry),
            format!("22 Mal: {}", event_code("emergency_on", Some("controls=2")))
        );
        let single = Occasion { times: 1, ..entry };
        assert_eq!(
            words.event_said(&single),
            event_code("emergency_on", Some("controls=2"))
        );
    }

    #[test]
    fn the_words_decide_the_fold() {
        let words = german();
        let said = |code: &str, fields: Option<&str>| words.event_code(code, fields);
        // Three outputs and five read the same sentence.
        let found = occasions(
            &[
                took_hold(0, 3, "warn"),
                let_go(3000),
                took_hold(10_000, 5, "warn"),
                let_go(13_000),
            ],
            &said,
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].times, 2);
        assert!(words.event_said(&found[0]).contains("2 Mal"));
        // "No output at all" and "every output at full" stay two.
        let found = occasions(
            &[
                took_hold(0, 0, "warn"),
                let_go(3000),
                took_hold(10_000, 2, "warn"),
                let_go(13_000),
            ],
            &said,
        );
        assert_eq!(found.len(), 2);
        assert!(words.event_said(&found[0]).contains("auf voll"));
        assert!(words.event_said(&found[1]).contains("keinen Ausgang"));
    }

    /// A line the service says for an alarm, about `about`, as `say` writes
    /// it.
    fn alarm_line(seconds: u64, code: &str, about: &str, field: &str, level: &str) -> LogEntry {
        a_line(
            seconds * 1000,
            Some(code),
            level,
            &format!("{field}=\"{about}\""),
        )
    }

    #[test]
    fn the_alarms_are_paired_per_output() {
        let found = occasions(
            &[
                alarm_line(0, "fan_stopped", "lpc/x/control/1", "control", "warn"),
                alarm_line(25, "fan_turns_again", "lpc/x/control/1", "control", "info"),
            ],
            &by_code,
        );
        let stood = &found[0];
        assert_eq!(stood.code, "fan_stopped");
        assert_eq!(stood.about.as_deref(), Some("lpc/x/control/1"));
        assert!(!stood.running);
        assert_eq!(lasted(stood), Some(25));

        for (begin, end, field) in [
            ("fan_stopped", "fan_turns_again", "control"),
            ("pump_stopped", "pump_turns_again", "control"),
            ("emergency_source_lost", "emergency_source_back", "sensor"),
            ("sensor_failed", "sensor_back", "control"),
            ("foreign_write", "foreign_writer_gone", "control"),
            ("bus_held", "bus_free", "backend"),
            ("control_undriveable", "control_driven_again", "control"),
        ] {
            let found = occasions(
                &[
                    alarm_line(0, begin, "a/b/1", field, "warn"),
                    alarm_line(7, end, "a/b/1", field, "info"),
                ],
                &by_code,
            );
            assert_eq!(found.len(), 1, "{begin}");
            assert_eq!(lasted(&found[0]), Some(7), "{begin}");
        }

        // One output's end does not close another's beginning.
        let found = occasions(
            &[
                alarm_line(0, "fan_stopped", "lpc/x/control/1", "control", "warn"),
                alarm_line(5, "fan_stopped", "lpc/x/control/2", "control", "warn"),
                alarm_line(30, "fan_turns_again", "lpc/x/control/2", "control", "info"),
            ],
            &by_code,
        );
        let seen: Vec<(Option<&str>, bool, Option<u64>)> = found
            .iter()
            .map(|one| (one.about.as_deref(), one.running, lasted(one)))
            .collect();
        assert_eq!(
            seen,
            [
                (Some("lpc/x/control/2"), false, Some(25)),
                (Some("lpc/x/control/1"), true, None),
            ]
        );

        // Nor the emergency's end an alarm, nor the other way round.
        let found = occasions(
            &[
                took_hold(0, 0, "warn"),
                alarm_line(1, "pump_stopped", "lpc/x/control/3", "control", "error"),
                let_go(10_000),
            ],
            &by_code,
        );
        let pump = found.iter().find(|one| one.code == "pump_stopped");
        let rule = found.iter().find(|one| one.code == "emergency_on");
        assert!(pump.is_some_and(|pump| pump.running));
        assert!(rule.is_some_and(|rule| !rule.running && lasted(rule) == Some(10)));

        // An end whose beginning fell out, with what it was about.
        let found = occasions(
            &[alarm_line(
                9,
                "fan_turns_again",
                "lpc/x/control/1",
                "control",
                "info",
            )],
            &by_code,
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code, "fan_turns_again");
        assert_eq!(found[0].about.as_deref(), Some("lpc/x/control/1"));
    }

    /// ADR-0223, decided on 2026-11-12: the hand-back for a lost source
    /// and the take-over after it are one entry with its length, beside
    /// the rule's own pair of lost and back; it is about the whole machine,
    /// and still going on while the rule's alarm for its source stands.
    #[test]
    fn the_hand_back_for_a_lost_source_is_paired_with_the_take_over() {
        let sensor = "cpu/0/temp/package";
        let found = occasions(
            &[
                alarm_line(0, "emergency_source_lost", sensor, "sensor", "error"),
                alarm_line(30, "lost_source_handback", sensor, "sensor", "error"),
                alarm_line(60, "emergency_source_back", sensor, "sensor", "info"),
                alarm_line(90, "lost_source_takeover", sensor, "sensor", "info"),
            ],
            &by_code,
        );
        let seen: Vec<(&str, bool, Option<u64>)> = found
            .iter()
            .map(|one| (one.code.as_str(), one.running, lasted(one)))
            .collect();
        assert_eq!(
            seen,
            [
                ("lost_source_handback", false, Some(60)),
                ("emergency_source_lost", false, Some(60)),
            ]
        );
        assert!(about_service(&found[0]));
        assert!(!about_service(&found[1]));

        let running = occasions(
            &[alarm_line(
                30,
                "lost_source_handback",
                sensor,
                "sensor",
                "error",
            )],
            &by_code,
        );
        let alarms = [an_alarm(
            1,
            "emergency_source_lost",
            sensor,
            "active_unacknowledged",
        )];
        let witnessed = |alarms: &[Alarm]| {
            ongoing(
                &running,
                Now {
                    holds: false,
                    alarms,
                },
            )
        };
        assert_eq!(witnessed(&alarms), BTreeSet::from([0]));
        assert!(witnessed(&[]).is_empty());
    }

    #[test]
    fn a_run_of_the_same_fan_folds_and_two_fans_never_do() {
        let said = |code: &str, fields: Option<&str>| event_code(code, fields);
        let run = occasions(
            &[
                alarm_line(0, "fan_stopped", "lpc/x/control/1", "control", "warn"),
                alarm_line(25, "fan_turns_again", "lpc/x/control/1", "control", "info"),
                alarm_line(60, "fan_stopped", "lpc/x/control/1", "control", "warn"),
                alarm_line(80, "fan_turns_again", "lpc/x/control/1", "control", "info"),
            ],
            &said,
        );
        assert_eq!(run.len(), 1);
        assert_eq!(run[0].times, 2);
        assert_eq!(lasted(&run[0]), Some(45));
        let two = occasions(
            &[
                alarm_line(0, "fan_stopped", "lpc/x/control/1", "control", "warn"),
                alarm_line(25, "fan_turns_again", "lpc/x/control/1", "control", "info"),
                alarm_line(60, "fan_stopped", "lpc/x/control/2", "control", "warn"),
                alarm_line(80, "fan_turns_again", "lpc/x/control/2", "control", "info"),
            ],
            &said,
        );
        assert_eq!(two.iter().map(|one| one.times).collect::<Vec<_>>(), [1, 1]);
    }

    /// An alarm as the window's fixture writes it.
    fn an_alarm(id: u64, code: &str, source: &str, state: &str) -> Alarm {
        serde_json::from_value(serde_json::json!({
            "id": id, "code": code, "priority": "medium", "state": state,
            "since": 0, "source": source,
        }))
        .expect("an alarm")
    }

    /// A status of the rule's state, as `a_status` writes it.
    fn a_status(emergency: bool, state: &str) -> hwcockpit_ipc::SystemStatus {
        serde_json::from_value(serde_json::json!({
            "regulating": true, "emergency": emergency, "emergency_state": state,
            "emergency_controls": 0, "uptime_s": 0, "cycles": 0,
        }))
        .expect("a status")
    }

    #[test]
    fn only_what_the_status_witnesses_may_say_it_still_goes_on() {
        let found = occasions(
            &[
                alarm_line(0, "fan_stopped", "lpc/x/control/1", "control", "warn"),
                alarm_line(5, "fan_stopped", "lpc/x/control/2", "control", "warn"),
            ],
            &by_code,
        );
        let alarms = [
            an_alarm(1, "fan_stopped", "lpc/x/control/2", "active_unacknowledged"),
            // Cleared: still on the list, and over.
            an_alarm(
                2,
                "fan_stopped",
                "lpc/x/control/1",
                "cleared_unacknowledged",
            ),
        ];
        let still = ongoing(
            &found,
            Now {
                holds: false,
                alarms: &alarms,
            },
        );
        let about: Vec<Option<&str>> = still.iter().map(|at| found[*at].about.as_deref()).collect();
        assert_eq!(about, [Some("lpc/x/control/2")]);

        // By the alarm's own code, which for a foreign write is another.
        let found = occasions(
            &[alarm_line(
                0,
                "foreign_write",
                "lpc/x/control/1",
                "control",
                "warn",
            )],
            &by_code,
        );
        let alarms = [an_alarm(
            1,
            "foreign_writer",
            "lpc/x/control/1",
            "active_unacknowledged",
        )];
        assert_eq!(
            ongoing(
                &found,
                Now {
                    holds: false,
                    alarms: &alarms
                }
            )
            .len(),
            1
        );

        // A held bus by its source, which the event names `backend` and the
        // alarm `source` (ADR-0220): still going on only while the
        // alarm of that source is.
        let found = occasions(
            &[
                alarm_line(0, "bus_held", "lpc/nct6798d", "backend", "error"),
                alarm_line(3, "bus_held", "lpc/it8688e", "backend", "error"),
            ],
            &by_code,
        );
        let alarms = [an_alarm(
            1,
            "bus_held",
            "lpc/nct6798d",
            "active_unacknowledged",
        )];
        let still = ongoing(
            &found,
            Now {
                holds: false,
                alarms: &alarms,
            },
        );
        let about: Vec<Option<&str>> = still.iter().map(|at| found[*at].about.as_deref()).collect();
        assert_eq!(about, [Some("lpc/nct6798d")]);
    }

    /// Only the newest unended one of an output, and of the rule the newest
    /// hold while the status says it holds.
    #[test]
    fn only_the_newest_unended_one_may_say_it_still_goes_on() {
        let found = occasions(
            &[
                alarm_line(0, "fan_stopped", "lpc/x/control/1", "control", "warn"),
                coded(30, "panicked"),
                alarm_line(60, "fan_stopped", "lpc/x/control/1", "control", "warn"),
            ],
            &by_code,
        );
        assert_eq!(found.len(), 3);
        let alarms = [an_alarm(
            1,
            "fan_stopped",
            "lpc/x/control/1",
            "active_unacknowledged",
        )];
        let still = ongoing(
            &found,
            Now {
                holds: false,
                alarms: &alarms,
            },
        );
        assert_eq!(
            still.iter().map(|at| found[*at].at).collect::<Vec<_>>(),
            [60_000]
        );

        // The newest hold of the rule while the status says it holds.
        let found = occasions(
            &[
                took_hold(0, 0, "warn"),
                coded(10, "panicked"),
                took_hold(30_000, 0, "warn"),
            ],
            &by_code,
        );
        let held = ongoing(
            &found,
            Now {
                holds: true,
                alarms: &[],
            },
        );
        assert_eq!(
            held.iter().map(|at| found[*at].at).collect::<Vec<_>>(),
            [30_000]
        );
        assert!(
            ongoing(
                &found,
                Now {
                    holds: false,
                    alarms: &[]
                }
            )
            .is_empty()
        );
    }

    /// ADR-0139: a rule that holds with nothing to move raises no alarm and
    /// is no emergency, and the list keeps its line all the same.
    #[test]
    fn the_rule_holding_with_nothing_to_move_is_witnessed_by_its_own_state() {
        let said = |code: &str, fields: Option<&str>| event_code(code, fields);
        let found = occasions(&[took_hold(0, 0, "info")], &said);
        assert_eq!(found.len(), 1);
        assert!(found[0].running);
        let quiet = a_status(false, "active");
        assert!(hold_of(Some(&quiet)).is_some());
        let now = Now {
            holds: hold_of(Some(&quiet)).is_some(),
            alarms: &[],
        };
        assert_eq!(ongoing(&found, now).len(), 1);
        let armed = a_status(false, "armed");
        assert!(hold_of(Some(&armed)).is_none());
        let now = Now {
            holds: false,
            alarms: &[],
        };
        assert!(ongoing(&found, now).is_empty());

        // Seventy-three of them in a day are one line.
        let lines: Vec<LogEntry> = (0..73)
            .flat_map(|at| {
                [
                    took_hold(at * 100_000, 0, "info"),
                    let_go(at * 100_000 + 12_000),
                ]
            })
            .collect();
        let found = occasions(&lines, &said);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].times, found[0].level.as_str()), (73, "info"));
        assert_eq!(lasted(&found[0]), Some(73 * 12));
        assert_eq!(
            german().event_said(&found[0]),
            "73 Mal: Die Notfallschwelle wurde überschritten – HardwareCockpit regelt keinen Ausgang, die Lüfter blieben beim BIOS."
        );

        // An emergency that begins while the rule holds is a line of its own.
        let found = occasions(
            &[
                took_hold(0, 0, "info"),
                let_go(20_000),
                took_hold(20_000, 3, "warn"),
                let_go(50_000),
            ],
            &said,
        );
        let seen: Vec<(&str, u32, Option<u64>)> = found
            .iter()
            .map(|one| (one.level.as_str(), one.times, lasted(one)))
            .collect();
        assert_eq!(seen, [("warn", 1, Some(30)), ("info", 1, Some(20))]);
        assert!(
            german()
                .event_said(&found[0])
                .contains("jeder geregelte Ausgang lief auf voll")
        );

        assert_eq!(german().event_ongoing("emergency_on"), "läuft noch");
        assert_eq!(german().event_ongoing("fan_stopped"), "besteht noch");
    }

    /// Which occasions are about the service itself (ADR-0129).
    #[test]
    fn the_service_s_own_occasions_are_told_by_their_code() {
        let kept = |lines: &[(&str, &str)]| -> Vec<String> {
            let entries: Vec<LogEntry> = lines
                .iter()
                .enumerate()
                .map(|(at, (code, fields))| {
                    a_line(
                        u64::try_from(at).unwrap_or(0) * 10_000,
                        Some(code),
                        "warn",
                        fields,
                    )
                })
                .collect();
            occasions(&entries, &by_code)
                .into_iter()
                .filter(about_service)
                .map(|one| one.code)
                .collect()
        };
        for code in [
            "service_failed",
            "panicked",
            "restore_rescued",
            "restore_incomplete",
            "hand_back_failed",
            "configuration_unreadable",
            "configuration_warned",
            "not_elevated",
            "loop_stalled",
            "start_stalled",
            "panic_report",
            "request_panicked",
            "source_panicked",
            "ipc_unreachable",
            "unguarded",
            "state_recaptured",
            "controls_released",
            "controls_resumed",
            "backup_restored",
            "emergency_thresholds_changed",
            "emergency_thresholds_refused",
            "emergency_off",
            "data_directory_unsafe",
            "state_unreadable",
            "controls_full",
            "lost_source_handback",
            "lost_source_takeover",
            "something_new",
        ] {
            assert_eq!(kept(&[(code, "")]), [code], "{code}");
        }
        let found: Vec<Occasion> = occasions(
            &[
                coded(0, "emergency_on"),
                a_line(16_000, Some("emergency_off"), "info", ""),
            ],
            &by_code,
        )
        .into_iter()
        .filter(about_service)
        .collect();
        assert_eq!(found.len(), 1);
        assert_eq!(lasted(&found[0]), Some(16));
        for (code, fields) in [
            ("fan_stopped", r#"control="lpc/x/control/1""#),
            ("fan_turns_again", r#"control="lpc/x/control/1""#),
            ("pump_stopped", r#"control="lpc/x/control/2""#),
            ("pump_turns_again", r#"control="lpc/x/control/2""#),
            ("sensor_failed", r#"control="lpc/x/control/1""#),
            ("sensor_back", r#"control="lpc/x/control/1""#),
            ("foreign_write", r#"control="lpc/x/control/3""#),
            ("foreign_writer_gone", r#"control="lpc/x/control/3""#),
            (
                "emergency_source_lost",
                r#"sensor="cpu/package/temperature""#,
            ),
            (
                "emergency_source_back",
                r#"sensor="cpu/package/temperature""#,
            ),
            ("bus_held", r#"backend="lpc/nct6798d""#),
            ("bus_free", r#"backend="lpc/nct6798d""#),
            ("control_undriveable", r#"control="lpc/x/control/1""#),
            ("control_driven_again", r#"control="lpc/x/control/1""#),
        ] {
            assert!(kept(&[(code, fields)]).is_empty(), "{code}");
        }
        assert_eq!(
            kept(&[("fan_stopped", ""), ("fan_turns_again", "")]),
            Vec::<String>::new()
        );
    }
}
