// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a core *is*, said beside its clock (ADR-0050).
//!
//! Windows reports a number per core - its efficiency class - and never a
//! name. The rank comes out of the answer itself: the highest number is the
//! fastest class, whatever the numbers are, so a processor that reports 3
//! and 7 has two classes and not eight. Where every core is ranked alike, or
//! the topology could not be read, there is nothing to say and no badge.
//! The vendor's own word is an addition to the sentence behind the badge,
//! where it is known for the shape the processor has.

use crate::words::Words;

/// One core's class as a badge and the sentence behind it (`CoreClass`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CoreClass {
    /// The rank the answer gives: "schnell", "sparsam".
    pub(crate) badge: String,
    /// What the rank means, and the vendor's word for it where known.
    pub(crate) title: String,
}

/// The vendor's words for its classes, by how many there are
/// (`VENDOR_WORDS`): Intel's two of a hybrid processor, and the three of a
/// Core Ultra with cores in its SoC tile.
fn vendor_words(vendor: &str, count: usize) -> Option<(&'static str, &'static [&'static str])> {
    match (vendor, count) {
        ("intel", 2) => Some(("Intel", &["P-Core", "E-Core"])),
        ("intel", 3) => Some(("Intel", &["P-Core", "E-Core", "LP-E-Core"])),
        _ => None,
    }
}

/// What each core's class is called, in the order of the cores; nothing for
/// every core where there is no rank to tell.
pub(crate) fn core_classes(
    classes: &[u8],
    vendor: &str,
    words: &dyn Words,
) -> Vec<Option<CoreClass>> {
    let mut ranks: Vec<u8> = classes.to_vec();
    ranks.sort_unstable_by(|a, b| b.cmp(a));
    ranks.dedup();
    if ranks.len() < 2 {
        return vec![None; classes.len()];
    }
    let known = vendor_words(vendor, ranks.len());
    classes
        .iter()
        .map(|value| {
            let rank = ranks.iter().position(|each| each == value).unwrap_or(0);
            let badge = rank_word(rank, ranks.len(), words);
            let why = words.core_class_why(rank, ranks.len());
            let title = match known.and_then(|(name, said)| Some((name, *said.get(rank)?))) {
                Some((name, word)) => format!("{why} {}", words.core_class_vendor_why(name, word)),
                None => why,
            };
            Some(CoreClass { badge, title })
        })
        .collect()
}

/// The rank as a word: fast and thrifty of two, a middle between them of
/// three, and the position past that.
fn rank_word(rank: usize, count: usize, words: &dyn Words) -> String {
    match (count, rank) {
        (2 | 3, 0) => words.core_class_fast().to_owned(),
        (3, 1) => words.core_class_middle().to_owned(),
        (2 | 3, _) => words.core_class_thrifty().to_owned(),
        _ => words.core_class_rank_word(rank, count),
    }
}

/// The classes of a band said once per run of equally ranked cores, where a
/// lane has no room for a badge: "#1–#8 schnell · #9–#16 sparsam"
/// (`core_class_caption`). Each stretch where it is, not one range per rank;
/// empty where the badges say nothing.
pub(crate) fn core_class_caption(classes: &[Option<CoreClass>], words: &dyn Words) -> String {
    let mut runs: Vec<(usize, usize, &str)> = Vec::new();
    for (index, entry) in classes.iter().enumerate() {
        let Some(entry) = entry else {
            continue;
        };
        if let Some(last) = runs.last_mut()
            && last.2 == entry.badge
            && last.1 + 1 == index
        {
            last.1 = index;
            continue;
        }
        runs.push((index, index, &entry.badge));
    }
    runs.iter()
        .map(|(from, to, badge)| {
            words.core_class_run(&words.core_label(*from), &words.core_label(*to), badge)
        })
        .collect::<Vec<_>>()
        .join(words.core_class_run_separator())
}

#[cfg(test)]
mod tests {
    //! The processor's cores.

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn badges(classes: &[u8], vendor: &str) -> Vec<Option<String>> {
        core_classes(classes, vendor, &*speech())
            .into_iter()
            .map(|class| class.map(|class| class.badge))
            .collect()
    }

    fn some(words: &[&str]) -> Vec<Option<String>> {
        words.iter().map(|word| Some((*word).to_owned())).collect()
    }

    #[test]
    fn nothing_is_said_where_every_core_is_ranked_the_same() {
        assert_eq!(badges(&[0, 0, 0, 0], "intel"), vec![None; 4]);
        assert_eq!(badges(&[], "intel"), Vec::<Option<String>>::new());
    }

    #[test]
    fn the_ranks_are_read_from_the_answer_and_named() {
        let speech = speech();
        let two = core_classes(&[1, 1, 0, 0], "intel", &*speech);
        assert_eq!(
            badges(&[1, 1, 0, 0], "intel"),
            some(&["schnell", "schnell", "sparsam", "sparsam"])
        );
        assert!(
            two[0]
                .as_ref()
                .is_some_and(|it| it.title.contains("P-Core"))
        );
        assert!(
            two[2]
                .as_ref()
                .is_some_and(|it| it.title.contains("E-Core"))
        );
        let three = core_classes(&[2, 2, 1, 1, 0], "intel", &*speech);
        assert_eq!(
            badges(&[2, 2, 1, 1, 0], "intel"),
            some(&["schnell", "schnell", "mittel", "mittel", "sparsam"])
        );
        assert!(
            three[4]
                .as_ref()
                .is_some_and(|it| it.title.contains("LP-E-Core"))
        );
        assert_eq!(badges(&[7, 3], "intel"), some(&["schnell", "sparsam"]));
        let amd = core_classes(&[1, 0], "amd", &*speech);
        assert_eq!(badges(&[1, 0], "amd"), some(&["schnell", "sparsam"]));
        assert!(amd[0].as_ref().is_some_and(|it| !it.title.contains("Core")));
        assert!(
            amd[1]
                .as_ref()
                .is_some_and(|it| it.title.contains("Obergrenze"))
        );
        let four = core_classes(&[3, 2, 1, 0], "intel", &*speech);
        assert_eq!(
            badges(&[3, 2, 1, 0], "intel"),
            some(&[
                "Rang 1 von 4",
                "Rang 2 von 4",
                "Rang 3 von 4",
                "Rang 4 von 4"
            ])
        );
        assert!(
            four[0]
                .as_ref()
                .is_some_and(|it| !it.title.contains("Intel"))
        );
        let low = core_classes(&[1, 0], "intel", &*speech);
        assert!(
            low[1]
                .as_ref()
                .is_some_and(|it| it.title.contains("kein Leerlauf"))
        );
    }

    #[test]
    fn the_caption_names_one_run_per_stretch_of_equally_ranked_cores() {
        let speech = speech();
        let caption = |classes: &[u8]| {
            core_class_caption(&core_classes(classes, "intel", &*speech), &*speech)
        };
        assert_eq!(caption(&[0, 0, 0]), "");
        assert_eq!(core_class_caption(&[], &*speech), "");
        assert_eq!(
            caption(&[2, 2, 1, 1, 1, 0, 0]),
            "#1–#2 schnell · #3–#5 mittel · #6–#7 sparsam"
        );
        assert_eq!(caption(&[1, 0]), "#1 schnell · #2 sparsam");
        assert_eq!(
            caption(&[1, 0, 0, 1]),
            "#1 schnell · #2–#3 sparsam · #4 schnell"
        );
    }
}
