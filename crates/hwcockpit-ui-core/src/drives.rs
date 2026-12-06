// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What to make of a drive's health (F-034, ADR-0033, ADR-0166): `verdict`
//! and `judgement_of`.
//!
//! The window's own rule for a drive whose readings it is handed - the life
//! left, the spare blocks, the error counter -, and the service's word for a
//! hard disk where it sent one, which wins and names the row of the table it
//! rests on. A drive that says too little to be judged gets no word at all
//! rather than one that reads like a fault.
//!
//! And what a person would work out from a drive's counters with a pocket
//! calculator, for the drives' page (`per_hour`, `ratio`, `session`,
//! `projection`): how much is written in an hour, how long a session lasts,
//! how long the drive lasts at this rate - each missing rather than guessed
//! where the drive keeps no such counter (ADR-0026).

use hwcockpit_ipc::{DriveAttribute, DriveJudged};

/// Seconds in an hour, which is what a drive counts its age in (`HOUR_S`).
const HOUR_S: f64 = 3600.0;

/// A number that is there and can be worked with (`real`).
fn real(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite())
}

/// How much is written or read in an hour of running, over the drive's
/// whole life; nothing where it has run less than an hour.
pub fn per_hour(bytes: Option<f64>, seconds: Option<f64>) -> Option<f64> {
    let (bytes, seconds) = (real(bytes)?, real(seconds)?);
    (seconds >= HOUR_S).then(|| bytes / (seconds / HOUR_S))
}

/// How much more was read than written, as a factor; nothing where nothing
/// was written (`ratio`).
pub fn ratio(read: Option<f64>, written: Option<f64>) -> Option<f64> {
    let (read, written) = (real(read)?, real(written)?);
    (written > 0.0).then(|| read / written)
}

/// How long the machine ran between two starts, on average, in seconds
/// (`session`).
pub fn session(seconds: Option<f64>, cycles: Option<f64>) -> Option<f64> {
    let (seconds, cycles) = (real(seconds)?, real(cycles)?);
    (cycles >= 1.0).then(|| seconds / cycles)
}

/// What a projection says, and how much it is worth (`Projection`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projection {
    /// Hours of running the drive has left at the rate it has kept so far.
    pub hours: f64,
    /// The hours it has behind it, which the rate is taken from.
    pub behind: f64,
    /// Per cent of its life used up so far.
    pub used: f64,
    /// Whether the whole thing rests on a single step of the counter, which
    /// counts in whole per cent: under five, the answer may be out by a
    /// factor of two either way.
    pub coarse: bool,
}

/// How much longer the drive lasts at the rate it has kept so far; nothing
/// where it keeps no wear counter, where nothing is used up yet, where it is
/// spent, or where it has run less than an hour (`projection`).
pub fn projection(life_left: Option<f64>, seconds: Option<f64>) -> Option<Projection> {
    let (life_left, seconds) = (real(life_left)?, real(seconds)?);
    let behind = seconds / HOUR_S;
    let used = 100.0 - life_left;
    if !(1.0..100.0).contains(&used) || behind < 1.0 {
        return None;
    }
    Some(Projection {
        hours: (behind / used) * (100.0 - used),
        behind,
        used,
        coarse: used < 5.0,
    })
}

/// Under this share of spare blocks a drive is serious (`SPARE_SERIOUS`).
const SPARE_SERIOUS: f64 = 10.0;

/// Under this share of its life left a drive is worth watching
/// (`LIFE_WATCH`).
const LIFE_WATCH: f64 = 10.0;

/// What to make of a drive, as the code the catalogue words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Healthy,
    Watch,
    Serious,
}

impl Verdict {
    /// The code it is said by (`Verdict`).
    pub fn code(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Watch => "watch",
            Self::Serious => "serious",
        }
    }

    /// The verdict of a code, where this build knows it.
    fn of(code: &str) -> Option<Self> {
        match code {
            "healthy" => Some(Self::Healthy),
            "watch" => Some(Self::Watch),
            "serious" => Some(Self::Serious),
            _ => None,
        }
    }
}

/// What a drive's readings say of its health this cycle.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Health {
    pub life_left: Option<f64>,
    pub spare: Option<f64>,
    pub errors: Option<f64>,
}

/// The window's own verdict (`verdict`): serious for an error, a spare under
/// ten per cent or a life used up, worth watching under ten per cent of
/// life, healthy otherwise - and nothing for a drive that keeps none of the
/// three.
pub fn verdict(health: Health) -> Option<Verdict> {
    let real = |value: Option<f64>| value.filter(|value| value.is_finite());
    let (life, spare, errors) = (
        real(health.life_left),
        real(health.spare),
        real(health.errors),
    );
    if life.is_none() && spare.is_none() && errors.is_none() {
        return None;
    }
    if errors.is_some_and(|errors| errors > 0.0)
        || spare.is_some_and(|spare| spare < SPARE_SERIOUS)
        || life.is_some_and(|life| life <= 0.0)
    {
        return Some(Verdict::Serious);
    }
    if life.is_some_and(|life| life < LIFE_WATCH) {
        return Some(Verdict::Watch);
    }
    Some(Verdict::Healthy)
}

/// What to make of a drive, and on what (`Judgement`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judgement {
    pub verdict: Verdict,
    /// Whether it is the service's word for a hard disk.
    pub disk: bool,
    /// The row of the table it rests on: its key - empty where the table
    /// has no row of that number - and its number.
    pub attribute: Option<(String, u32)>,
}

/// The service's word where it sent one this build knows, with the row it
/// names; the window's own verdict otherwise.
pub fn judgement_of(
    said: Option<&DriveJudged>,
    rows: &[DriveAttribute],
    health: Health,
) -> Option<Judgement> {
    if let Some(verdict) = said.and_then(|said| Verdict::of(&said.verdict)) {
        let attribute = said.and_then(|said| said.attribute).map(|number| {
            let key = rows
                .iter()
                .find(|row| row.number == Some(number))
                .map_or_else(String::new, |row| row.key.clone());
            (key, u32::from(number))
        });
        return Some(Judgement {
            verdict,
            disk: true,
            attribute,
        });
    }
    verdict(health).map(|verdict| Judgement {
        verdict,
        disk: false,
        attribute: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn health(life_left: Option<f64>, spare: Option<f64>, errors: Option<f64>) -> Health {
        Health {
            life_left,
            spare,
            errors,
        }
    }

    fn said(verdict: &str, attribute: Option<u8>) -> DriveJudged {
        DriveJudged {
            verdict: verdict.to_owned(),
            attribute,
        }
    }

    fn rows() -> Vec<DriveAttribute> {
        [
            ("reallocated-sectors", 5),
            ("power-on-hours", 9),
            ("pending-sectors", 197),
        ]
        .into_iter()
        .map(|(key, number)| DriveAttribute {
            key: key.to_owned(),
            number: Some(number),
            ..DriveAttribute::default()
        })
        .collect()
    }

    #[test]
    fn calls_nothing_a_drive_that_keeps_none_of_the_three() {
        assert_eq!(verdict(Health::default()), None);
        assert_eq!(verdict(health(None, None, Some(f64::NAN))), None);
    }

    #[test]
    fn is_serious_for_an_error_a_spare_below_ten_per_cent_or_a_life_used_up() {
        assert_eq!(
            verdict(health(None, None, Some(1.0))),
            Some(Verdict::Serious)
        );
        assert_eq!(
            verdict(health(None, Some(9.0), None)),
            Some(Verdict::Serious)
        );
        assert_eq!(
            verdict(health(Some(0.0), None, None)),
            Some(Verdict::Serious)
        );
    }

    #[test]
    fn is_worth_watching_under_ten_per_cent_of_life_and_healthy_otherwise() {
        assert_eq!(
            verdict(health(Some(9.0), Some(100.0), Some(0.0))),
            Some(Verdict::Watch)
        );
        assert_eq!(
            verdict(health(Some(97.0), Some(100.0), Some(0.0))),
            Some(Verdict::Healthy)
        );
        assert_eq!(
            verdict(health(None, None, Some(0.0))),
            Some(Verdict::Healthy)
        );
    }

    #[test]
    fn is_the_service_s_word_where_it_sent_one_with_the_row_it_rests_on() {
        assert_eq!(
            judgement_of(Some(&said("watch", Some(197))), &rows(), Health::default()),
            Some(Judgement {
                verdict: Verdict::Watch,
                disk: true,
                attribute: Some(("pending-sectors".to_owned(), 197)),
            })
        );
        assert_eq!(
            judgement_of(Some(&said("serious", Some(5))), &rows(), Health::default())
                .and_then(|judged| judged.attribute),
            Some(("reallocated-sectors".to_owned(), 5))
        );
    }

    #[test]
    fn names_no_row_for_a_healthy_disk_and_keeps_a_number_the_table_lacks() {
        assert_eq!(
            judgement_of(Some(&said("healthy", None)), &rows(), Health::default())
                .and_then(|judged| judged.attribute),
            None
        );
        assert_eq!(
            judgement_of(Some(&said("serious", Some(3))), &rows(), Health::default())
                .and_then(|judged| judged.attribute),
            Some((String::new(), 3))
        );
    }

    #[test]
    fn the_service_s_word_wins_and_the_window_s_own_stands_without_it() {
        assert_eq!(
            judgement_of(
                Some(&said("watch", Some(197))),
                &rows(),
                health(None, None, Some(0.0))
            )
            .map(|judged| judged.verdict),
            Some(Verdict::Watch)
        );
        assert_eq!(
            judgement_of(None, &[], health(Some(97.0), Some(100.0), Some(0.0))),
            Some(Judgement {
                verdict: Verdict::Healthy,
                disk: false,
                attribute: None,
            })
        );
        assert_eq!(
            judgement_of(None, &[], health(None, Some(5.0), None)).map(|judged| judged.verdict),
            Some(Verdict::Serious)
        );
        assert_eq!(judgement_of(None, &[], Health::default()), None);
    }

    #[test]
    fn the_counters_held_against_each_other_are_missing_rather_than_guessed() {
        // Fifteen terabytes in four hundred and seventy hours.
        let rate = per_hour(Some(15.0e12), Some(470.0 * 3600.0)).expect("a rate");
        assert!((rate - 15.0e12 / 470.0).abs() < 1.0, "{rate}");
        assert_eq!(per_hour(Some(1.0e9), Some(3599.0)), None);
        assert_eq!(per_hour(None, Some(7200.0)), None);
        assert_eq!(ratio(Some(41.9), Some(28.4)), Some(41.9 / 28.4));
        assert_eq!(ratio(Some(1.0), Some(0.0)), None);
        assert_eq!(ratio(Some(f64::NAN), Some(1.0)), None);
        assert_eq!(session(Some(3600.0), Some(4.0)), Some(900.0));
        assert_eq!(session(Some(3600.0), Some(0.0)), None);
    }

    #[test]
    fn a_projection_takes_the_rate_kept_so_far_and_says_when_it_is_coarse() {
        let fine = projection(Some(92.0), Some(11_374.0 * 3600.0)).expect("a projection");
        assert!(
            (fine.hours - 11_374.0 / 8.0 * 92.0).abs() < 1e-6,
            "{fine:?}"
        );
        assert!((fine.used - 8.0).abs() < 1e-9 && !fine.coarse);
        assert!(
            projection(Some(97.0), Some(9_412.0 * 3600.0))
                .expect("a projection")
                .coarse
        );
        // Nothing used yet, spent, or barely run.
        assert_eq!(projection(Some(100.0), Some(36_000.0)), None);
        assert_eq!(projection(Some(0.0), Some(36_000.0)), None);
        assert_eq!(projection(Some(50.0), Some(1800.0)), None);
        assert_eq!(projection(None, Some(36_000.0)), None);
    }

    #[test]
    fn passes_over_a_word_this_build_does_not_know() {
        assert_eq!(
            judgement_of(Some(&said("doomed", Some(5))), &rows(), Health::default()),
            None
        );
        assert_eq!(
            judgement_of(
                Some(&said("doomed", None)),
                &rows(),
                health(Some(50.0), None, None)
            ),
            Some(Judgement {
                verdict: Verdict::Healthy,
                disk: false,
                attribute: None,
            })
        );
    }
}
