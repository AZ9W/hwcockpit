// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The one way the window numbers a curve's name that its profile has
//! already.
//!
//! A curve made with "Neue Kurve" or from a template (`Curves::add`,
//! `Curves::add_from`), one duplicated, one copied into another profile
//! (`with_curve_copy` in `copying.rs`) and one the setup writes (`with_setup`
//! in `crate::presets`) all go through [`free_name`], so a list reads "CPU",
//! "CPU (2)" however its curves came there.

use super::MAX_CURVE_NAME;

/// The first `room` characters of `text`, without the spaces the cut ended
/// on: all of it, as it is, where it fits (`within`). Counted by code point,
/// as the service counts (`text` in `validate.rs`).
fn within(text: &str, room: usize) -> String {
    if text.chars().count() <= room {
        return text.to_owned();
    }
    text.chars()
        .take(room)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

/// A name nothing in `taken` answers to: the name itself, else "CPU (2)",
/// "CPU (3)". Within the sixty-four characters the service
/// takes, the number included: the name is shortened, never the number.
pub(crate) fn free_name<S: AsRef<str>>(name: &str, taken: &[S]) -> String {
    free_name_within(name, taken, MAX_CURVE_NAME)
}

/// The same within `max` characters.
pub(crate) fn free_name_within<S: AsRef<str>>(name: &str, taken: &[S], max: usize) -> String {
    let is_taken = |candidate: &str| taken.iter().any(|each| each.as_ref() == candidate);
    let whole = within(name, max);
    if !is_taken(&whole) {
        return whole;
    }
    let numbered = |n: usize| {
        let suffix = format!(" ({n})");
        format!(
            "{}{suffix}",
            within(name, max.saturating_sub(suffix.chars().count()))
        )
    };
    (2..=taken.len() + 2)
        .map(numbered)
        .find(|candidate| !is_taken(candidate))
        .unwrap_or_else(|| numbered(taken.len() + 3))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name free in a profile: a free name as it
    /// is, a taken one numbered on in brackets from the first number free,
    /// compared as typed.
    #[test]
    fn a_taken_name_is_numbered_from_the_first_number_free() {
        assert_eq!(free_name::<&str>("CPU", &[]), "CPU");
        assert_eq!(free_name("CPU", &["CPU"]), "CPU (2)");
        assert_eq!(free_name("CPU", &["CPU", "CPU (2)"]), "CPU (3)");
        assert_eq!(free_name("CPU", &["CPU", "CPU (3)"]), "CPU (2)");
        assert_eq!(free_name("CPU", &["cpu"]), "CPU");
        assert_eq!(free_name("CPU", &["CPU", "CPU 2"]), "CPU (2)");
    }

    /// A name within the sixty-four characters the
    /// service takes: the name shortened, never the number, a cut never
    /// ending on a space, and characters counted as the service counts them.
    #[test]
    fn a_numbered_name_stays_within_the_limit() {
        let longest = format!("CPU Package {}", "x".repeat(MAX_CURVE_NAME - 12));
        let cut = |room: usize| longest.chars().take(room).collect::<String>();
        assert_eq!(free_name::<&str>(&longest, &[]), longest);
        let second = free_name(&longest, &[longest.as_str()]);
        assert_eq!(second, format!("{} (2)", cut(MAX_CURVE_NAME - 4)));
        let third = free_name(&longest, &[longest.as_str(), second.as_str()]);
        assert_eq!(third, format!("{} (3)", cut(MAX_CURVE_NAME - 4)));
        let mut taken = vec![longest.clone()];
        for _ in 2..=10 {
            let next = free_name(&longest, &taken);
            taken.push(next);
        }
        assert_eq!(
            taken.last(),
            Some(&format!("{} (10)", cut(MAX_CURVE_NAME - 5)))
        );
        assert!(
            taken
                .iter()
                .all(|name| name.chars().count() <= MAX_CURVE_NAME)
        );
        let copy = format!("Kopie von {longest}");
        let copy_cut: String = copy.chars().take(MAX_CURVE_NAME).collect();
        assert_eq!(free_name::<&str>(&copy, &[]), copy_cut);
        let spaced = format!("{} {}", "a".repeat(59), "b".repeat(4));
        assert_eq!(
            free_name(&spaced, &[spaced.as_str()]),
            format!("{} (2)", "a".repeat(59))
        );
        let late = format!("{} {}", "a".repeat(63), "b".repeat(4));
        assert_eq!(free_name::<&str>(&late, &[]), "a".repeat(63));
        let thermometers = "🌡".repeat(MAX_CURVE_NAME);
        assert_eq!(free_name::<&str>(&thermometers, &[]), thermometers);
        assert_eq!(
            free_name(&thermometers, &[thermometers.as_str()]),
            format!("{} (2)", "🌡".repeat(MAX_CURVE_NAME - 4))
        );
    }
}
