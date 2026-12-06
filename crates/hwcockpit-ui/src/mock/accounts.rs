// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The accounts and groups the made-up Windows knows, for the settings
//! page's card of approved accounts (ADR-0006).
//!
//! The real window asks Windows in its session, a name for its SID and SIDs
//! for their names (`crates/hwcockpit-platform/src/account.rs`); the window
//! against the made-up service asks this instead (`standing.rs`,
//! `MadeUpControl`):
//!
//! - `PC\Bediener`, an account (`S-1-5-21-1000-2000-3000-1001`);
//! - `PC\Lüftergruppe`, a group of the machine (`…-1500`);
//! - `PC\Wasser`, the account the made-up program of `--mock-external=asks`
//!   runs under (`…-1002`);
//! - the users, `VORDEFINIERT\Benutzer` on a German Windows and
//!   `BUILTIN\Users` on an English one - the same SID, `S-1-5-32-545`.
//!
//! A name is found whatever its case, as Windows finds one; any other name
//! is unknown. The way back gives the name as this made-up Windows writes
//! it, German, and nothing for a SID it has no name for, as for an account
//! deleted since.

/// The names the made-up Windows knows, by SID, as it writes them (`NAMES`).
const NAMES: [(&str, &str); 4] = [
    ("S-1-5-21-1000-2000-3000-1001", r"PC\Bediener"),
    ("S-1-5-21-1000-2000-3000-1500", r"PC\Lüftergruppe"),
    ("S-1-5-21-1000-2000-3000-1002", r"PC\Wasser"),
    ("S-1-5-32-545", r"VORDEFINIERT\Benutzer"),
];

/// The other spellings a name is found by: the English one of the users
/// (`ALSO`).
const ALSO: [(&str, &str); 1] = [(r"BUILTIN\Users", "S-1-5-32-545")];

/// The SID of a name, whatever its case and the spaces around it; nothing
/// for a name the made-up Windows does not know.
pub(super) fn sid_of(name: &str) -> Option<String> {
    let wanted = name.trim().to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    NAMES
        .iter()
        .find(|(_, known)| known.to_lowercase() == wanted)
        .map(|(sid, _)| *sid)
        .or_else(|| {
            ALSO.iter()
                .find(|(known, _)| known.to_lowercase() == wanted)
                .map(|(_, sid)| *sid)
        })
        .map(str::to_owned)
}

/// The name of a SID, whatever its case; nothing for one it has no name
/// for.
pub(super) fn name_of(sid: &str) -> Option<String> {
    let wanted = sid.trim().to_uppercase();
    NAMES
        .iter()
        .find(|(known, _)| *known == wanted)
        .map(|(_, name)| (*name).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name whatever its case, the English spelling of the users, and the
    /// way back in the made-up Windows' own words.
    #[test]
    fn names_and_sids_are_looked_up_as_the_made_up_windows_knows_them() {
        assert_eq!(
            sid_of(r" pc\bediener ").as_deref(),
            Some("S-1-5-21-1000-2000-3000-1001")
        );
        assert_eq!(
            sid_of(r"PC\LÜFTERGRUPPE").as_deref(),
            Some("S-1-5-21-1000-2000-3000-1500")
        );
        assert_eq!(sid_of(r"BUILTIN\Users").as_deref(), Some("S-1-5-32-545"));
        assert_eq!(sid_of("nobody"), None);
        assert_eq!(sid_of("  "), None);
        assert_eq!(
            name_of("s-1-5-32-545").as_deref(),
            Some(r"VORDEFINIERT\Benutzer")
        );
        assert_eq!(name_of("S-1-5-21-9-9-9-9"), None);
    }
}
