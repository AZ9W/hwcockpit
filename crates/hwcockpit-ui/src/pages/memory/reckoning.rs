// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the memory page reckons behind the one card it draws, under
//! another name, as a module `memory` inside `memory` would say the page
//! twice.
//!
//! **What crosses the seam is numbers.** The page is handed its seven
//! readings already named ([`USED`] and the rest), so the functions here take the
//! amounts they divide and give back what the rows and the marks are;
//! [`Entry`] is the one type that crosses.
//!
//! **The amounts are worked out in one place, the shares in two.** What the
//! memory is divided into - in use, standby, free, and what is available
//! (ADR-0158) - is `split_of` (`charts/ring.rs`), which snaps every amount
//! to the step its figure moves in so that what is printed adds up; the
//! ring's arcs (`ring_of`, through [`ring_on_page`]) and the rows beside it
//! ([`parts_of`]) both print its amounts. The shares beside the rows are
//! taken to the byte, so that the share of what is in use is the load the
//! page leads with.

use egui::Color32;

use crate::charts::chart::{Mark, Tone};
use crate::charts::history::{Line, Readings, Samples};
use crate::charts::ring::{Slice, ring_of, split_of};
use crate::look::{self, Palette};
use crate::pages::overview::figures::said;
use crate::pages::overview::memory::amounts_of;
use crate::words::Words;

/// One gibibyte, in bytes: the service reports bytes and the chart counts in
/// GiB (`GIB`).
pub(super) const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// The narrowest the chart's value axis may be, in GiB (`MEMORY_SPAN_GIB`):
/// the mark at the memory's size pulls the axis well past it on every
/// machine anyway.
pub(super) const MEMORY_SPAN_GIB: f64 = 1.0;

/// The memory's seven sensors, named the same way on every machine
/// (`SENSORS` in `crates/hwcockpitd/src/memory.rs`).
pub(super) const USED: &str = "memory/0/data/used";
pub(super) const TOTAL: &str = "memory/0/data/total";
pub(super) const LOAD: &str = "memory/0/load/used";
pub(super) const COMMIT_USED: &str = "memory/0/data/commit-used";
pub(super) const COMMIT_TOTAL: &str = "memory/0/data/commit-total";
pub(super) const COMMIT_LOAD: &str = "memory/0/load/commit";
pub(super) const STANDBY: &str = "memory/0/data/standby";

/// Where the identifiers of these sensors begin, for the quiet corner of the
/// head: cut from one of them, so that the path in the head and the
/// paths the page reads by cannot drift apart.
pub(super) fn ids() -> String {
    let front: Vec<&str> = USED.split('/').take(2).collect();
    format!("{}/…", front.join("/"))
}

/// The unit the chart's axis is in, whatever this machine holds:
/// named from a gibibyte, as `unit` decides what an amount
/// of memory is called.
pub(super) fn chart_unit(words: &dyn Words) -> String {
    words.unit("data", Some(GIB))
}

/// The chart's lines: what is in use, the
/// standby list and the promise, each a sensor's column as the service
/// sends it - the standby list's only where the service has the sensor, the
/// other two keeping their colours either way.
pub(super) fn lines_of(reported: bool, words: &dyn Words) -> Vec<Line> {
    let line = |id: &str, name: &str, slot: usize| Line {
        id: id.to_owned(),
        name: name.to_owned(),
        slot,
        uncoloured: false,
    };
    let mut lines = vec![line(USED, words.memory_in_use(), 1)];
    if reported {
        lines.push(line(STANDBY, words.memory_standby(), 3));
    }
    lines.push(line(COMMIT_USED, words.memory_commit(), 2));
    lines
}

/// An amount of memory with the unit it reads in: "15,5 GiB" (`size`).
pub(super) fn size(value: Option<f64>, words: &dyn Words) -> String {
    said(value, "data", words)
}

/// What part is of the whole, in per cent, held to either end of its bar;
/// nothing where either is missing or the whole is nought (`share`).
pub(super) fn share(part: Option<f64>, whole: Option<f64>) -> Option<f64> {
    let (part, whole) = (part?, whole?);
    (whole > 0.0).then(|| (part / whole * 100.0).clamp(0.0, 100.0))
}

/// "13,0 von 15,5 GiB" - an amount against the whole it is part of, the
/// unit once where both read in it (`pair`); the overview's card says the
/// same under its figure (`amounts_of`).
pub(super) fn pair(part: f64, whole: f64, words: &dyn Words) -> String {
    amounts_of(Some(part), Some(whole), words).unwrap_or_default()
}

/// Why a number is missing, said rather than left as a dash (ADR-0026,
/// `absent`): nothing to measure against, or no value this cycle.
pub(super) fn absent(whole: Option<f64>, words: &dyn Words) -> &'static str {
    match whole {
        Some(whole) if whole > 0.0 => words.memory_no_reading(),
        _ => words.memory_no_share(),
    }
}

/// One row of the breakdown (`Entry`).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Entry {
    pub(super) key: &'static str,
    pub(super) name: &'static str,
    /// One sentence at the name, where the name is not the whole story.
    pub(super) why: Option<&'static str>,
    pub(super) value: String,
    /// Whether there is a reading at all - a dash then gets its reason.
    pub(super) missing: bool,
    /// Its share of the whole it belongs to; nothing where there is none.
    pub(super) part: Option<f64>,
    /// Whether it stands below the rule: what the rows above are read
    /// against, rather than one of them.
    pub(super) apart: bool,
}

/// The memory in rows: in use, standby and free (ADR-0158),
/// then what is available - which standby and free add up to - and the
/// whole. The amounts are the ring's, snapped and said in the unit of the
/// whole, so that the column adds up as printed; the shares to the byte.
/// `reported` is whether the service has a standby sensor at all: one from
/// before ADR-0158 has none, and the memory is two pieces there.
pub(super) fn parts_of(
    total: Option<f64>,
    used: Option<f64>,
    standby: Option<f64>,
    reported: bool,
    words: &dyn Words,
) -> Vec<Entry> {
    let split = split_of(total, used, standby, true);
    let whole = split.map(|split| split.whole).or(total);
    let exact = split_of(total, used, standby, false);
    let shared = |key: &str| match key {
        "used" => exact.map(|exact| exact.used).or(used),
        "standby" => exact.and_then(|exact| exact.standby).or(standby),
        "free" => exact.and_then(|exact| exact.free),
        "available" => exact.map(|exact| exact.available),
        _ => None,
    };
    let said_of = |amount: Option<f64>| match (amount, split, total) {
        (Some(amount), Some(_), Some(total)) => words.data_like(amount, total),
        _ => size(amount, words),
    };
    let row = |key: &'static str,
               name: &'static str,
               why: Option<&'static str>,
               amount: Option<f64>,
               apart: bool| Entry {
        key,
        name,
        why,
        value: said_of(amount),
        missing: amount.is_none(),
        part: if key == "total" {
            None
        } else {
            share(shared(key), total)
        },
        apart,
    };
    let mut rows = vec![row(
        "used",
        words.memory_in_use(),
        Some(words.memory_physical_why()),
        split.map(|split| split.used).or(used),
        false,
    )];
    if reported {
        rows.push(row(
            "standby",
            words.memory_standby(),
            Some(words.memory_standby_why()),
            split.and_then(|split| split.standby).or(standby),
            false,
        ));
        rows.push(row(
            "free",
            words.memory_free(),
            Some(words.memory_free_diff()),
            split.and_then(|split| split.free),
            false,
        ));
    }
    rows.push(row(
        "available",
        words.memory_available(),
        Some(words.memory_available_diff()),
        split.map(|split| split.available),
        reported,
    ));
    rows.push(row("total", words.memory_total(), None, whole, true));
    rows
}

/// What Windows has promised, and what it may promise altogether:
/// its own group, because it counts memory and page file
/// together.
pub(super) fn promise_of(
    commit_used: Option<f64>,
    commit_total: Option<f64>,
    words: &dyn Words,
) -> Vec<Entry> {
    vec![
        Entry {
            key: "commit",
            name: words.memory_commit(),
            why: Some(words.memory_commit_why()),
            value: size(commit_used, words),
            missing: commit_used.is_none(),
            part: share(commit_used, commit_total),
            apart: false,
        },
        Entry {
            key: "limit",
            name: words.memory_limit(),
            why: Some(words.memory_commit_scale_why()),
            value: size(commit_total, words),
            missing: commit_total.is_none(),
            part: None,
            apart: true,
        },
    ]
}

/// Where the size of the memory falls on the promise's bar:
/// the commit covers memory and page file and is never
/// smaller than the memory, so the mark stands inside the bar.
pub(super) fn commit_mark_of(total: Option<f64>, commit_total: Option<f64>) -> Option<f64> {
    share(total, commit_total)
}

/// The memory's size across the chart, a dimmed mark.
pub(super) fn marks_of(total: Option<f64>, words: &dyn Words) -> Vec<Mark> {
    total.map_or_else(Vec::new, |total| {
        vec![Mark {
            value: total / GIB,
            label: format!("{} {}", words.memory_total(), size(Some(total), words)),
            tone: Tone::Dim,
            yields: false,
        }]
    })
}

/// The chart's samples in GiB: the record's columns of
/// the lines, read in place, on its one time axis, a gap staying a gap -
/// copied once, into what the chart draws, rather than copied out of the
/// record first.
pub(super) fn chart_samples_of(lines: &[Readings<'_>]) -> Samples {
    Samples {
        t: lines
            .first()
            .map(|line| line.moments.to_vec())
            .unwrap_or_default(),
        lines: lines
            .iter()
            .map(|column| {
                column
                    .iter()
                    .map(|value| value.map(|bytes| bytes / GIB))
                    .collect()
            })
            .collect(),
    }
}

/// The colour of what is in use on this page, and of the standby list:
/// the chart's first series and its lighter step (a mix of 45 % of it with
/// the panel) - not the
/// overview card's, whose third series is the standby list's line here.
pub(super) fn ring_tone(key: &str, palette: &Palette) -> Option<Color32> {
    match key {
        "used" => Some(palette.series[0]),
        "standby" => Some(look::mix_oklab(palette.series[0], 0.45, palette.bg_panel)),
        _ => None,
    }
}

/// The memory as a ring on this page: the overview card's
/// arcs in this page's colours; empty where there is no whole to divide.
pub(super) fn ring_on_page(
    total: Option<f64>,
    used: Option<f64>,
    standby: Option<f64>,
    palette: &Palette,
    words: &dyn Words,
) -> Vec<Slice> {
    ring_of(total, used, standby, palette, words)
        .into_iter()
        .map(|slice| Slice {
            tone: ring_tone(slice.key, palette).unwrap_or(slice.tone),
            ..slice
        })
        .collect()
}

#[cfg(test)]
mod tests {
    //! What the memory page reckons.

    use super::*;
    use crate::look::DARK;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn close(a: Option<f64>, b: f64) -> bool {
        a.is_some_and(|a| (a - b).abs() < 1e-5)
    }

    #[test]
    fn a_share_of_the_whole() {
        // Is the part in per cent of it.
        assert!(close(share(Some(2.0), Some(8.0)), 25.0));
        // Is nothing where either side is missing.
        assert_eq!(share(None, Some(8.0)), None);
        assert_eq!(share(Some(2.0), None), None);
        // Is nothing where the whole is nought: no bar at `Infinity` per
        // cent.
        assert_eq!(share(Some(2.0), Some(0.0)), None);
        // Never runs past either end of its bar.
        assert_eq!(share(Some(12.0), Some(8.0)), Some(100.0));
        assert_eq!(share(Some(-2.0), Some(8.0)), Some(0.0));
    }

    #[test]
    fn what_is_said_where_a_share_cannot_be_worked_out() {
        let speech = speech();
        // Nothing read and nothing to measure against are different facts.
        assert_ne!(absent(None, &*speech), absent(Some(8.0), &*speech));
        assert_eq!(absent(Some(0.0), &*speech), absent(None, &*speech));
    }

    fn rows(entries: &[Entry]) -> Vec<(&str, &str, bool)> {
        entries
            .iter()
            .map(|row| (row.key, row.value.as_str(), row.apart))
            .collect()
    }

    #[test]
    fn the_breakdown_splits_the_memory_into_in_use_standby_and_free() {
        let speech = speech();
        let parts = parts_of(
            Some(16.0 * GIB),
            Some(6.0 * GIB),
            Some(4.0 * GIB),
            true,
            &*speech,
        );
        assert_eq!(
            rows(&parts),
            [
                ("used", "6,0 GiB", false),
                ("standby", "4,0 GiB", false),
                ("free", "6,0 GiB", false),
                ("available", "10,0 GiB", true),
                ("total", "16,0 GiB", true),
            ]
        );
        let shares: Vec<Option<f64>> = parts.iter().map(|row| row.part).collect();
        assert_eq!(
            shares,
            [Some(37.5), Some(25.0), Some(37.5), Some(62.5), None]
        );
    }

    /// A figure like "6,0 GiB" as whole tenths, for adding rows up.
    fn tenths(value: &str) -> i64 {
        let number: f64 = value
            .split(' ')
            .next()
            .unwrap_or("0")
            .replace(',', ".")
            .parse()
            .unwrap_or(0.0);
        #[expect(clippy::cast_possible_truncation, reason = "a few hundred tenths")]
        let tenths = (number * 10.0).round() as i64;
        tenths
    }

    #[test]
    fn the_breakdown_adds_up_down_the_column_as_printed() {
        let speech = speech();
        for used in 1..=150 {
            for standby in [0.03, 0.47, 1.06, 2.5] {
                let parts = parts_of(
                    Some(15.47 * GIB),
                    Some(f64::from(used) / 10.0 * GIB),
                    Some(standby * GIB),
                    true,
                    &*speech,
                );
                let said: Vec<i64> = parts.iter().map(|row| tenths(&row.value)).collect();
                let at = format!("{used} tenths used, {standby} GiB standby");
                assert_eq!(said[0] + said[1] + said[2], said[4], "{at}");
                assert_eq!(said[1] + said[2], said[3], "{at}");
            }
        }
    }

    #[test]
    fn the_share_of_what_is_in_use_is_to_the_byte() {
        // 6,55 of 15,94 GiB is 41,1 %; the snapped 6,6 of 15,9 would be 41,5.
        let speech = speech();
        let parts = parts_of(
            Some(15.94 * GIB),
            Some(6.55 * GIB),
            Some(5.04 * GIB),
            true,
            &*speech,
        );
        assert_eq!(parts[0].value, "6,6 GiB");
        assert!(close(parts[0].part, 6.55 / 15.94 * 100.0));
    }

    #[test]
    fn without_a_standby_sensor_the_memory_is_in_use_and_available() {
        let speech = speech();
        let parts = parts_of(Some(16.0 * GIB), Some(6.0 * GIB), None, false, &*speech);
        let said: Vec<(&str, &str, bool, bool)> = parts
            .iter()
            .map(|row| (row.key, row.value.as_str(), row.apart, row.missing))
            .collect();
        assert_eq!(
            said,
            [
                ("used", "6,0 GiB", false, false),
                ("available", "10,0 GiB", false, false),
                ("total", "16,0 GiB", true, false),
            ]
        );
    }

    #[test]
    fn a_cycle_without_a_standby_list_marks_standby_and_free_missing() {
        let speech = speech();
        let parts = parts_of(Some(16.0 * GIB), Some(6.0 * GIB), None, true, &*speech);
        let missing: Vec<&str> = parts
            .iter()
            .filter(|row| row.missing)
            .map(|row| row.key)
            .collect();
        assert_eq!(missing, ["standby", "free"]);
        let available = parts.iter().find(|row| row.key == "available");
        assert_eq!(available.map(|row| row.value.as_str()), Some("10,0 GiB"));
    }

    #[test]
    fn a_row_the_machine_did_not_report_is_missing() {
        let speech = speech();
        let parts = parts_of(Some(16.0 * GIB), None, Some(4.0 * GIB), true, &*speech);
        let used = parts.iter().find(|row| row.key == "used");
        assert!(used.is_some_and(|row| row.missing && row.part.is_none()));
        let missing: Vec<&str> = parts
            .iter()
            .filter(|row| row.missing)
            .map(|row| row.key)
            .collect();
        assert_eq!(missing, ["used", "free", "available"]);
    }

    #[test]
    fn no_row_has_a_share_where_the_whole_was_never_read() {
        let speech = speech();
        let parts = parts_of(None, Some(6.0 * GIB), Some(4.0 * GIB), true, &*speech);
        assert!(parts.iter().all(|row| row.part.is_none()));
    }

    #[test]
    fn what_the_machine_has_promised() {
        let speech = speech();
        // Worked out against the commit total and not the memory's.
        assert!(
            promise_of(Some(8.0), Some(32.0), &*speech)
                .iter()
                .any(|row| row.part.is_some())
        );
        // No share where the commit total was never read.
        assert!(
            promise_of(Some(8.0), None, &*speech)
                .iter()
                .all(|row| row.part.is_none())
        );
    }

    #[test]
    fn where_the_memory_s_own_size_stands_on_the_commit_bar() {
        assert!(close(commit_mark_of(Some(16.0), Some(32.0)), 50.0));
        // No mark rather than one at the end.
        assert_eq!(commit_mark_of(Some(16.0), None), None);
        assert_eq!(commit_mark_of(None, Some(32.0)), None);
    }

    #[test]
    fn the_ring_on_its_page_is_the_card_s_in_this_page_s_colours() {
        let speech = speech();
        let card = ring_of(
            Some(16.0 * GIB),
            Some(6.0 * GIB),
            Some(4.0 * GIB),
            &DARK,
            &*speech,
        );
        let page = ring_on_page(
            Some(16.0 * GIB),
            Some(6.0 * GIB),
            Some(4.0 * GIB),
            &DARK,
            &*speech,
        );
        let untoned = |slices: &[Slice]| -> Vec<Slice> {
            slices
                .iter()
                .map(|slice| Slice {
                    tone: Color32::TRANSPARENT,
                    ..slice.clone()
                })
                .collect()
        };
        assert_eq!(untoned(&page), untoned(&card));
        // The colours the chart gives the same parts.
        let tones: Vec<(&str, Color32)> =
            page.iter().map(|slice| (slice.key, slice.tone)).collect();
        assert_eq!(
            tones,
            [
                ("used", look::SERIES[0]),
                (
                    "standby",
                    look::mix_oklab(look::SERIES[0], 0.45, DARK.bg_panel)
                ),
                ("free", DARK.bg_sunken),
            ]
        );
        // In use and available where the service reports no standby list.
        let older = ring_on_page(Some(16.0 * GIB), Some(6.0 * GIB), None, &DARK, &*speech);
        let tones: Vec<(&str, Color32)> =
            older.iter().map(|slice| (slice.key, slice.tone)).collect();
        assert_eq!(
            tones,
            [("used", look::SERIES[0]), ("available", DARK.bg_sunken)]
        );
        // No ring where there is no whole to divide.
        let none = |total, used| ring_on_page(total, used, Some(2.0 * GIB), &DARK, &*speech).len();
        assert_eq!(none(None, Some(12.0 * GIB)), 0);
        assert_eq!(none(Some(16.0 * GIB), None), 0);
    }

    #[test]
    fn the_hour_draws_each_line_as_it_was_read_in_gib() {
        let speech = speech();
        let t = [1.0, 2.0];
        let record = [
            [Some(6.0 * GIB), None],
            [Some(4.0 * GIB), Some(3.0 * GIB)],
            [Some(9.0 * GIB), Some(10.0 * GIB)],
        ];
        let ids: Vec<String> = lines_of(true, &*speech)
            .into_iter()
            .map(|line| line.id)
            .collect();
        assert_eq!(ids, [USED, STANDBY, COMMIT_USED]);
        // What is in use is the reading itself, and a cycle without it is a
        // gap, not a nought.
        let lines: Vec<Readings<'_>> = record
            .iter()
            .map(|values| Readings::given(&t, values))
            .collect();
        assert_eq!(
            chart_samples_of(&lines),
            Samples {
                t: vec![1.0, 2.0],
                lines: vec![
                    vec![Some(6.0), None],
                    vec![Some(4.0), Some(3.0)],
                    vec![Some(9.0), Some(10.0)],
                ],
            }
        );
    }

    /// The hour in GiB worked out from the
    /// record read in place is, to the last bit, what it was worked out
    /// from a copy of the record, which the page took first and copied
    /// again; and it is a copy of its own, which the chart draws.
    #[test]
    fn the_hour_read_from_the_record_in_place_is_what_its_copy_gave() {
        use crate::charts::history::recorded;
        let speech = speech();
        let ids: Vec<String> = lines_of(true, &*speech)
            .into_iter()
            .map(|line| line.id)
            .collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let record = recorded(&ids, 30, &|at, second| {
            let at = u32::try_from(at).unwrap_or_default();
            ((second + at) % 4 != 0).then(|| (3.0 + f64::from(second) * 0.11 + f64::from(at)) * GIB)
        });
        let copied = record.plot(&ids);
        let before = Samples {
            t: copied.t.clone(),
            lines: copied
                .lines
                .iter()
                .map(|column| {
                    column
                        .iter()
                        .map(|value| value.map(|bytes| bytes / GIB))
                        .collect()
                })
                .collect(),
        };
        let lines: Vec<Readings<'_>> = ids.iter().map(|id| record.readings(id)).collect();
        let read = chart_samples_of(&lines);
        assert_eq!(format!("{read:?}"), format!("{before:?}"));
        assert_eq!(read.t.len(), 30);
        assert!(
            read.lines
                .iter()
                .all(|line| line.iter().any(Option::is_some))
        );
        // Its own moments, not the record's: the chart is drawn from a copy.
        assert!(!std::ptr::eq(read.t.as_slice(), lines[0].moments));
    }

    #[test]
    fn without_a_standby_sensor_the_hour_has_no_line_for_it() {
        let speech = speech();
        let lines = lines_of(false, &*speech);
        let ids: Vec<&str> = lines.iter().map(|line| line.id.as_str()).collect();
        assert_eq!(ids, [USED, COMMIT_USED]);
        // The two keep the colours they have beside the standby list.
        let slots: Vec<usize> = lines.iter().map(|line| line.slot).collect();
        assert_eq!(slots, [1, 2]);
    }

    #[test]
    fn the_head_names_where_the_identifiers_begin_and_the_axis_its_unit() {
        let speech = speech();
        assert_eq!(ids(), "memory/0/…");
        assert_eq!(chart_unit(&*speech), "GiB");
        assert_eq!(pair(13.0 * GIB, 15.5 * GIB, &*speech), "13,0 von 15,5 GiB");
        let marks = marks_of(Some(16.0 * GIB), &*speech);
        assert_eq!(marks.len(), 1);
        assert!((marks[0].value - 16.0).abs() < 1e-9);
        assert_eq!(marks[0].label, "Arbeitsspeicher gesamt 16,0 GiB");
        assert_eq!(marks[0].tone, Tone::Dim);
        assert_eq!(marks_of(None, &*speech).len(), 0);
    }
}
