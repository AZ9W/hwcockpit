// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A reading that is not valid, and how the window says so (ADR-0117).
//!
//! A frame carries `null` for a value it has no valid reading of, and says
//! why in `q`: stale, with the last value the source gave, or missing. The
//! window draws the last value of a stale one with "Stand 09:06" beside it,
//! and a dash for a missing one, which carries the sentence that says why.
//! The frame's list is kept by the model by the values' places
//! (`Model::qualities`).

use hwcockpit_ipc::{ValueQuality, ValueState};

use crate::words::Words;

/// The last value of a stale reading, where it is a number.
pub(crate) fn last_of(quality: Option<&ValueQuality>) -> Option<f64> {
    let quality = quality?;
    if quality.state != ValueState::Stale {
        return None;
    }
    quality.last.filter(|last| last.is_finite())
}

/// What a reading that is not valid is marked with (`Mark`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    /// Its last value, valid until `since`.
    Stale(Option<u64>),
    /// No value, since `since`.
    Missing(Option<u64>),
    /// A state this window does not know.
    Invalid,
}

/// The mark of a reading, or none for a valid one. `overdue` is
/// whether the frames themselves are late, which outranks a stale value's
/// own mark.
pub(crate) fn mark_of(
    value: Option<f64>,
    quality: Option<&ValueQuality>,
    overdue: bool,
) -> Option<Mark> {
    let quality = quality?;
    if value.is_some_and(f64::is_finite) {
        return None;
    }
    let since = quality.since;
    match quality.state {
        ValueState::Stale => {
            // A stale value without a last one has nothing to show its age
            // on: it is drawn as the dash it would be, and said as missing.
            if last_of(Some(quality)).is_none() {
                Some(Mark::Missing(since))
            } else if overdue {
                None
            } else {
                Some(Mark::Stale(since))
            }
        }
        ValueState::Missing => Some(Mark::Missing(since)),
        ValueState::Unknown => Some(Mark::Invalid),
    }
}

/// A moment as the time of day, with its day where it was not today
/// (`moment_of`).
pub(crate) fn moment_of(at: u64, now: u64, words: &dyn Words) -> String {
    let day = |unix_ms: u64| {
        crate::words::locale::local_moment(unix_ms)
            .map(|moment| (moment.year, moment.month, moment.day))
    };
    if day(at) == day(now) {
        words.moment(at)
    } else {
        words.moment_with_day(at)
    }
}

/// The word a mark is drawn with.
pub(crate) fn mark_text(mark: Mark, now: u64, words: &dyn Words) -> String {
    match mark {
        Mark::Stale(None) => words.value_stale().to_owned(),
        Mark::Stale(Some(since)) => words.value_as_of(&moment_of(since, now, words)),
        Mark::Missing(_) => words.value_missing().to_owned(),
        Mark::Invalid => words.value_invalid().to_owned(),
    }
}

/// The sentence behind a mark.
pub(crate) fn mark_why(mark: Mark, now: u64, words: &dyn Words) -> String {
    let at = |since: Option<u64>| since.map(|since| moment_of(since, now, words));
    match mark {
        Mark::Stale(since) => words.value_stale_why(at(since).as_deref()),
        Mark::Missing(since) => words.value_missing_why(at(since).as_deref()),
        Mark::Invalid => words.value_invalid_why().to_owned(),
    }
}

/// The sentence a figure's dash carries, where the figure is a dash
/// (`figure_why`): nothing for a valid value, nor for a stale one, whose
/// sentence hangs off its "Stand" tag.
pub(crate) fn figure_why(
    value: Option<f64>,
    quality: Option<&ValueQuality>,
    now: u64,
    words: &dyn Words,
) -> Option<String> {
    match mark_of(value, quality, false)? {
        Mark::Stale(_) => None,
        mark => Some(mark_why(mark, now, words)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quality(state: ValueState, last: Option<f64>, since: Option<u64>) -> ValueQuality {
        ValueQuality {
            index: 0,
            state,
            last,
            since,
        }
    }

    #[test]
    fn a_stale_reading_shows_its_last_value() {
        let stale = quality(ValueState::Stale, Some(41.5), Some(1_000));
        assert_eq!(last_of(Some(&stale)), Some(41.5));
        assert_eq!(
            mark_of(None, Some(&stale), false),
            Some(Mark::Stale(Some(1_000)))
        );
        // Late frames outrank it.
        assert_eq!(mark_of(None, Some(&stale), true), None);
    }

    #[test]
    fn a_stale_reading_without_a_last_value_is_missing() {
        let stale = quality(ValueState::Stale, None, None);
        assert_eq!(
            mark_of(None, Some(&stale), false),
            Some(Mark::Missing(None))
        );
        let missing = quality(ValueState::Missing, None, Some(5));
        assert_eq!(
            mark_of(None, Some(&missing), false),
            Some(Mark::Missing(Some(5)))
        );
    }

    #[test]
    fn a_valid_value_has_no_mark_and_no_sentence() {
        let missing = quality(ValueState::Missing, None, None);
        assert_eq!(mark_of(Some(3.0), Some(&missing), false), None);
        assert_eq!(mark_of(None, None, false), None);
        let speech = crate::words::Speech::new(crate::words::locale::Locale::restore(
            Some("de"),
            None,
            "de-DE",
        ));
        assert!(figure_why(Some(3.0), Some(&missing), 0, &*speech).is_none());
        assert_eq!(
            figure_why(None, Some(&missing), 0, &*speech).as_deref(),
            Some("Kein Messwert: der Dienst meldet für diesen Sensor keinen Wert.")
        );
        let stale = quality(ValueState::Stale, Some(1.0), None);
        assert!(figure_why(None, Some(&stale), 0, &*speech).is_none());
    }

    // The sign beside a reading, at 14:02:10 on 9 October 2026 on this
    // machine's clock, five seconds before now.

    fn speech() -> crate::words::Speech {
        crate::words::Speech::new(crate::words::locale::Locale::restore(
            Some("de"),
            None,
            "de-DE",
        ))
    }

    /// 14:02:10 on 9 October 2026 on this machine's clock, as `new
    /// Date(2026, 9, 9, 14, 2, 10)` is: the same moment in UTC moved by the
    /// zone's offset then.
    fn at() -> u64 {
        const UTC: u64 = 1_791_554_530_000;
        let local = hwcockpit_platform::local_moment(UTC).unwrap_or_else(|| panic!("a local time"));
        let minutes = |day: u16, hour: u16, minute: u16| {
            i64::from(day) * 1440 + i64::from(hour) * 60 + i64::from(minute)
        };
        let offset = minutes(local.day, local.hour, local.minute) - minutes(9, 14, 2);
        let moved = i64::try_from(UTC).unwrap_or_default() - offset * 60_000;
        u64::try_from(moved).unwrap_or_default()
    }

    #[test]
    fn says_since_when_a_stale_value_was_valid() {
        let speech = speech();
        let at = at();
        let stale = quality(ValueState::Stale, Some(47.5), Some(at));
        let mark = mark_of(None, Some(&stale), false).expect("a mark");
        assert_eq!(mark, Mark::Stale(Some(at)));
        assert_eq!(mark_text(mark, at + 5000, &*speech), "Stand 14:02:10");
        assert_eq!(
            mark_why(mark, at + 5000, &*speech),
            "Veralteter Wert, zuletzt gültig um 14:02:10: die Quelle liefert seitdem keine gültigen Messwerte. Gezeigt wird der letzte; eine Kurve auf diesem Sensor ist in ihrem Fehlerverhalten."
        );
    }

    #[test]
    fn names_the_day_where_the_moment_is_not_today() {
        let speech = speech();
        let at = at();
        let stale = quality(ValueState::Stale, Some(47.5), Some(at));
        let mark = mark_of(None, Some(&stale), false).expect("a mark");
        assert_eq!(
            mark_text(mark, at + 24 * 3600 * 1000, &*speech),
            "Stand 09.10., 14:02:10"
        );
    }

    #[test]
    fn says_only_that_it_is_stale_where_the_service_does_not_say_since_when() {
        let speech = speech();
        let stale = quality(ValueState::Stale, Some(47.5), None);
        let mark = mark_of(None, Some(&stale), false).expect("a mark");
        assert_eq!(mark_text(mark, 0, &*speech), "veraltet");
    }

    #[test]
    fn says_since_when_a_missing_value_was_last_valid_where_it_ever_was() {
        let speech = speech();
        let at = at();
        let missing = quality(ValueState::Missing, None, Some(at));
        let mark = mark_of(None, Some(&missing), false).expect("a mark");
        assert_eq!(
            mark_why(mark, at + 5000, &*speech),
            "Kein Messwert seit 14:02:10: der Dienst meldet für diesen Sensor keinen Wert mehr."
        );
    }

    #[test]
    fn reads_a_state_it_does_not_know_as_invalid() {
        let speech = speech();
        let unknown = quality(ValueState::Unknown, None, None);
        let mark = mark_of(None, Some(&unknown), false).expect("a mark");
        assert_eq!(mark, Mark::Invalid);
        assert_eq!(mark_text(mark, 0, &*speech), "ungültig");
    }

    /// "holds back the sentence of a stale value with its tag while frames are
    /// overdue": the tooltip follows the tag, and a figure without "Stand"
    /// beside it explains its age in no sentence either.
    #[test]
    fn holds_back_the_sentence_of_a_stale_value_with_its_tag_while_frames_are_overdue() {
        let speech = speech();
        let at = at();
        let stale = quality(ValueState::Stale, Some(47.5), Some(at));
        let said = mark_of(None, Some(&stale), false)
            .map(|mark| mark_why(mark, at + 5000, &*speech))
            .unwrap_or_default();
        assert!(said.starts_with("Veralteter Wert"), "{said}");
        assert_eq!(mark_of(None, Some(&stale), true), None);
        let sinceless = quality(ValueState::Stale, Some(47.5), None);
        assert_eq!(mark_of(None, Some(&sinceless), true), None);
        // And the figure carries none of it: the sentence is the tag's.
        assert_eq!(figure_why(None, Some(&stale), at, &*speech), None);
    }
}
