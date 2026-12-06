// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The memory as arcs of one circle (ADR-0158): what is in use, the standby
//! list and what is free - or in use and available, where the service has no
//! standby sensor.
//!
//! The amounts are snapped to the step they are said in before they are
//! divided, so that the parts the card prints add up to the whole it states
//! (seen on 2026-10-04: "12,0 von 15,5 GiB" over parts of 10,0, 2,1 and 3,5).

use egui::Color32;

use crate::look::{self, Palette};
use crate::words::Words;
use crate::words::shared::data_step;

/// What a part is beside the reading, for a window whose colours Windows
/// forces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    Secondary,
    Empty,
}

/// One part of the ring (`Slice`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Slice {
    pub(crate) key: &'static str,
    pub(crate) name: String,
    /// Its colour, which the arc and the swatch beside the name both take.
    pub(crate) tone: Color32,
    /// How much it is, in words and with its unit.
    pub(crate) figure: String,
    /// How much of the whole it is, in per cent.
    pub(crate) share: f64,
    /// Where its arc begins, round the ring from the top, in per cent.
    pub(crate) from: f64,
    /// One sentence at its name, where the name is not the whole story.
    pub(crate) why: Option<String>,
    /// Drawn as a thin arc: a part that is no reading of anything.
    pub(crate) quiet: bool,
    pub(crate) standing: Option<Standing>,
}

impl Slice {
    /// The colour its swatch is filled with: its tone, and `GrayText` for a
    /// part secondary to the reading while a contrast theme forces the
    /// colours, wherever a ring's swatches stand - the memory's and the
    /// drives' on the overview and on their pages. An empty part
    /// keeps its ground, `Canvas` there, and its hairline turns `GrayText`
    /// ([`hairline`]).
    pub(crate) fn swatch(&self, palette: &Palette) -> Color32 {
        swatch_tone(self.tone, self.standing, palette)
    }
}

/// [`Slice::swatch`] for a tone and a standing.
pub(crate) fn swatch_tone(tone: Color32, standing: Option<Standing>, palette: &Palette) -> Color32 {
    if standing == Some(Standing::Secondary) {
        palette.secondary(tone)
    } else {
        tone
    }
}

/// The hairline round an empty part's swatch: `line`, and `GrayText` in a
/// contrast theme.
pub(crate) fn hairline(palette: &Palette) -> Color32 {
    palette.secondary(palette.line)
}

/// The memory's split, snapped (`Split`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Split {
    pub(crate) whole: f64,
    pub(crate) used: f64,
    pub(crate) available: f64,
    pub(crate) standby: Option<f64>,
    pub(crate) free: Option<f64>,
}

/// The split of the memory as the page prints it: nothing where
/// there is no whole to divide.
pub(crate) fn split_of(
    total: Option<f64>,
    used: Option<f64>,
    standby: Option<f64>,
    snapped: bool,
) -> Option<Split> {
    let (total, used) = (total?, used?);
    if total <= 0.0 {
        return None;
    }
    let step = data_step(total);
    let snap = |bytes: f64| {
        if snapped {
            super::band::round_half_up(bytes / step) * step
        } else {
            bytes
        }
    };
    let whole = snap(total);
    let taken = whole.min(snap(used));
    let available = whole - taken;
    let Some(standby) = standby else {
        return Some(Split {
            whole,
            used: taken,
            available,
            standby: None,
            free: None,
        });
    };
    let kept = available.min(snap(standby));
    Some(Split {
        whole,
        used: taken,
        available,
        standby: Some(kept),
        free: Some(available - kept),
    })
}

/// One part before it is placed on the ring.
struct Part {
    key: &'static str,
    name: String,
    tone: Color32,
    amount: f64,
    standing: Option<Standing>,
    why: Option<String>,
}

/// The ring of the memory: in use in the graphics' slot,
/// standby in a mix of it with the panel, free and available in the sunken
/// field. Empty where there is no whole.
pub(crate) fn ring_of(
    total: Option<f64>,
    used: Option<f64>,
    standby: Option<f64>,
    palette: &Palette,
    words: &dyn Words,
) -> Vec<Slice> {
    let (Some(split), Some(total)) = (split_of(total, used, standby, true), total) else {
        return Vec::new();
    };
    let used_tone = palette.series[2];
    let mut parts: Vec<Part> = vec![Part {
        key: "used",
        name: words.memory_in_use().to_owned(),
        tone: used_tone,
        amount: split.used,
        standing: None,
        why: None,
    }];
    match (split.standby, split.free) {
        (Some(standby), Some(free)) => {
            parts.push(Part {
                key: "standby",
                name: words.memory_standby().to_owned(),
                tone: look::mix_oklab(used_tone, 0.45, palette.bg_panel),
                amount: standby,
                standing: Some(Standing::Secondary),
                why: Some(words.memory_standby_why().to_owned()),
            });
            parts.push(Part {
                key: "free",
                name: words.memory_free().to_owned(),
                tone: palette.bg_sunken,
                amount: free,
                standing: Some(Standing::Empty),
                why: None,
            });
        }
        _ => parts.push(Part {
            key: "available",
            name: words.memory_available().to_owned(),
            tone: palette.bg_sunken,
            amount: split.available,
            standing: Some(Standing::Empty),
            why: None,
        }),
    }
    let mut at = 0.0;
    parts
        .into_iter()
        .map(|part| {
            let share = (part.amount / split.whole) * 100.0;
            let slice = Slice {
                key: part.key,
                name: part.name,
                tone: part.tone,
                figure: words.data_like(part.amount, total),
                share,
                from: at,
                why: part.why,
                quiet: false,
                standing: part.standing,
            };
            at += share;
            slice
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::DARK;
    use crate::words::{Speech, locale::Locale};

    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

    fn ring(total: Option<f64>, used: Option<f64>, standby: Option<f64>) -> Vec<Slice> {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        ring_of(total, used, standby, &DARK, &*speech)
    }

    fn tenths(part: &Slice) -> i64 {
        let number: f64 = part
            .figure
            .split(' ')
            .next()
            .unwrap_or("0")
            .replace(',', ".")
            .parse()
            .unwrap_or(0.0);
        #[expect(clippy::cast_possible_truncation, reason = "a few hundred")]
        let tenths = (number * 10.0).round() as i64;
        tenths
    }

    #[test]
    fn lays_the_three_parts_round_the_ring_without_a_gap_or_an_overlap() {
        let parts = ring(Some(16.0 * GIB), Some(6.0 * GIB), Some(4.0 * GIB));
        let keys: Vec<&str> = parts.iter().map(|part| part.key).collect();
        assert_eq!(keys, ["used", "standby", "free"]);
        for (part, (share, from)) in parts.iter().zip([(37.5, 0.0), (25.0, 37.5), (37.5, 62.5)]) {
            assert!((part.share - share).abs() < 1e-5 && (part.from - from).abs() < 1e-5);
        }
        let figures: Vec<&str> = parts.iter().map(|part| part.figure.as_str()).collect();
        assert_eq!(figures, ["6,0 GiB", "4,0 GiB", "6,0 GiB"]);
        assert_eq!(
            parts.iter().map(|part| part.standing).collect::<Vec<_>>(),
            [None, Some(Standing::Secondary), Some(Standing::Empty)]
        );
    }

    #[test]
    fn counts_the_standby_list_as_available_and_has_two_arcs_without_it() {
        let parts = ring(Some(16.0 * GIB), Some(4.1 * GIB), Some(6.8 * GIB));
        let figures: Vec<&str> = parts.iter().map(|part| part.figure.as_str()).collect();
        assert_eq!(figures, ["4,1 GiB", "6,8 GiB", "5,1 GiB"]);
        let two = ring(Some(16.0 * GIB), Some(12.0 * GIB), None);
        assert_eq!(
            two.iter().map(|part| part.key).collect::<Vec<_>>(),
            ["used", "available"]
        );
        assert_eq!(
            two.iter()
                .map(|part| part.figure.as_str())
                .collect::<Vec<_>>(),
            ["12,0 GiB", "4,0 GiB"]
        );
        assert_eq!(ring(None, Some(12.0 * GIB), Some(2.0 * GIB)).len(), 0);
        assert_eq!(ring(Some(0.0), Some(0.0), Some(0.0)).len(), 0);
    }

    #[test]
    fn never_draws_an_arc_that_runs_backwards() {
        let over = ring(Some(16.0 * GIB), Some(20.0 * GIB), Some(2.0 * GIB));
        assert!(over.iter().all(|part| part.share >= 0.0));
        assert!(over[over.len() - 1].share.abs() < f64::EPSILON);
        // A standby list larger than what is available cannot push what is
        // free below nought: it comes from another source than the rest (the
        // performance counters), and the two need not agree to the byte.
        let odd = ring(Some(16.0 * GIB), Some(12.0 * GIB), Some(9.0 * GIB));
        assert!(odd.iter().all(|part| part.share >= 0.0));
        assert!((odd[1].share - 25.0).abs() < 1e-5);
        assert!(odd[2].share.abs() < f64::EPSILON);
    }

    #[test]
    fn adds_up_to_the_whole_it_states_at_every_reading() {
        let total = 15.47 * GIB;
        for used in 1..=150 {
            for standby in [Some(0.03), Some(0.47), Some(1.06), Some(2.5), None] {
                let parts = ring(
                    Some(total),
                    Some(f64::from(used) / 10.0 * GIB),
                    standby.map(|standby| standby * GIB),
                );
                assert_eq!(
                    parts.iter().map(tenths).sum::<i64>(),
                    155,
                    "{used} {standby:?}"
                );
            }
        }
    }
}
