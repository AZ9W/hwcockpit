// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The accounts and groups that may operate besides the administrators
//! (ADR-0006): what the settings page's card reckons, apart from the
//! card.
//!
//! The configuration names them by SID, as text, in `security.operators`;
//! the card shows their names, which Windows gives the window
//! (`account_names`, `control.rs`). Plain functions on plain values, as
//! `thresholds.rs` is for the emergency rule's card.

use hwcockpit_config::Config;

/// The approved SIDs a configuration holds, in its order.
pub(super) fn operators_of(config: &Config) -> Vec<String> {
    config.security.operators.clone()
}

/// Whether two SIDs are the same one: without regard to case, and without the
/// spaces around them, as the service compares them (`names_any` in
/// `crates/hwcockpit-config/src/security.rs`).
pub(super) fn same_sid(a: &str, b: &str) -> bool {
    a.trim().to_uppercase() == b.trim().to_uppercase()
}

/// The groups that hold everybody who can sign in at this machine: the users
/// (`S-1-5-32-545`), everyone (`S-1-1-0`), the interactive logons (`S-1-5-4`)
/// and the authenticated users (`S-1-5-11`) - well-known SIDs (Microsoft Learn,
/// "Well-known SIDs"). The pipe admits interactive users at all, so approving
/// one of these is approving every one of them (`EVERYBODY`).
const EVERYBODY: [&str; 4] = ["S-1-5-32-545", "S-1-1-0", "S-1-5-4", "S-1-5-11"];

/// Whether a SID approves everybody who signs in at this machine.
pub(super) fn approves_everybody(sid: &str) -> bool {
    EVERYBODY.iter().any(|broad| same_sid(broad, sid))
}

/// A configuration with these SIDs approved. An empty
/// list writes no section: a configuration in which nothing is set does not
/// write it (`Security::is_empty`). Everything else in the document is
/// handed on as it came.
pub(super) fn with_operators(config: &Config, operators: &[String]) -> Config {
    let mut next = config.clone();
    next.security.operators = operators.to_vec();
    next
}

/// A configuration with one more SID approved, at the end of the list:
/// applied to the configuration as it is stored at that
/// moment, not to the list the card showed. A SID already there is not
/// added twice.
pub(super) fn with_approved(config: &Config, sid: &str) -> Config {
    let mut listed = operators_of(config);
    if listed.iter().any(|each| same_sid(each, sid)) {
        return config.clone();
    }
    listed.push(sid.to_owned());
    with_operators(config, &listed)
}

/// A configuration without this SID among the approved, the rest as stored.
pub(super) fn with_withdrawn(config: &Config, sid: &str) -> Config {
    let listed: Vec<String> = operators_of(config)
        .into_iter()
        .filter(|each| !same_sid(each, sid))
        .collect();
    with_operators(config, &listed)
}

#[cfg(test)]
mod tests {
    //! Which accounts the card names, and how.

    use super::*;

    const OPERATOR: &str = "S-1-5-21-1000-2000-3000-1001";
    const GROUP: &str = "S-1-5-21-1000-2000-3000-1500";

    #[test]
    fn sids_are_compared_without_regard_to_case_or_spaces() {
        assert!(same_sid(" s-1-5-32-545", "S-1-5-32-545"));
        assert!(!same_sid("S-1-5-32-545", "S-1-5-32-544"));
    }

    #[test]
    fn the_four_groups_that_hold_everybody_are_known() {
        for sid in ["S-1-5-32-545", "s-1-1-0", "S-1-5-4", "S-1-5-11"] {
            assert!(approves_everybody(sid), "{sid}");
        }
        assert!(!approves_everybody("S-1-5-32-544"));
        assert!(!approves_everybody(OPERATOR));
    }

    #[test]
    fn a_sid_is_added_at_the_end_once_and_taken_off_alone() {
        let config = with_approved(&Config::default(), OPERATOR);
        assert_eq!(operators_of(&config), [OPERATOR]);
        assert_eq!(
            operators_of(&with_approved(&config, GROUP)),
            [OPERATOR, GROUP]
        );
        assert_eq!(with_approved(&config, &OPERATOR.to_lowercase()), config);
        let both = with_operators(&Config::default(), &[OPERATOR.into(), GROUP.into()]);
        assert_eq!(operators_of(&with_withdrawn(&both, OPERATOR)), [GROUP]);
        let none = with_withdrawn(&with_withdrawn(&both, OPERATOR), GROUP);
        let written = serde_json::to_value(&none).expect("written");
        assert!(written.get("security").is_none(), "{written}");
        // Nothing it was handed is edited.
        let kept = both.clone();
        let _ = with_approved(&both, GROUP);
        let _ = with_withdrawn(&both, OPERATOR);
        assert_eq!(both, kept);
    }
}
