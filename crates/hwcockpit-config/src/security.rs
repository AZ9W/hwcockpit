// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Who may operate besides the administrators (ADR-0006).
//!
//! The level "Operate" goes to the members of the administrators group and
//! to "additionally approved users or groups" (ADR-0006, levels). This
//! section names them. Changing it takes the right "Manage" (`ipc.md`,
//! `config.put`): a caller who may operate must not be able to hand the
//! right on.

use serde::{Deserialize, Serialize};

#[cfg(feature = "schema")]
use schemars::JsonSchema;

/// The most accounts and groups the section may name.
pub const MAX_OPERATORS: usize = 32;

/// The most sub-authorities a SID has (Microsoft Learn, "SID structure":
/// `SID_MAX_SUB_AUTHORITIES`).
const MAX_SUB_AUTHORITIES: usize = 15;

/// The section `security` of the configuration.
///
/// Optional, like `safety`: a file from before there was one simply does not
/// have it, and one in which nothing is set does not write it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Security {
    /// The accounts and groups that may operate besides the administrators,
    /// each by its SID as text (`S-1-5-21-…-1001`, `S-1-5-32-545`).
    ///
    /// By SID and not by name: a SID stays when an account is renamed and
    /// reads the same in every language, where `BUILTIN\Users` is
    /// `VORDEFINIERT\Benutzer` on a German Windows. The window shows the
    /// names. Compared with the client's account and with every group
    /// enabled in its token when it connects, and again against those same
    /// groups when the list is changed - a session open at the time is told
    /// its new rights (`session.rights`, ADR-0208). Only accounts the pipe admits at all -
    /// SYSTEM, the administrators and interactive users (`PIPE_SDDL` in
    /// `crates/hwcockpit-platform/src/pipe.rs`) - can be granted anything
    /// here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub operators: Vec<String>,
}

impl Security {
    /// Whether nothing is set, for `skip_serializing_if`.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.operators.is_empty()
    }

    /// Whether one of these SIDs - an account's and its groups' - is named
    /// here.
    ///
    /// Without regard to case: `s-1-5-32-545` is the same SID.
    #[must_use]
    pub fn names_any<'a>(&self, sids: impl IntoIterator<Item = &'a str>) -> bool {
        sids.into_iter().any(|sid| {
            self.operators
                .iter()
                .any(|operator| operator.trim().eq_ignore_ascii_case(sid))
        })
    }
}

/// Whether a text has the shape of a SID: `S-1-`, the identifier authority,
/// and up to fifteen sub-authorities, all of them decimal numbers.
#[must_use]
pub fn is_sid(text: &str) -> bool {
    let mut parts = text.trim().split('-');
    let starts = parts
        .next()
        .is_some_and(|first| first.eq_ignore_ascii_case("S"))
        && parts.next() == Some("1");
    let rest: Vec<&str> = parts.collect();
    starts
        && (2..=MAX_SUB_AUTHORITIES + 1).contains(&rest.len())
        && rest
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(operators: &[&str]) -> Security {
        Security {
            operators: operators.iter().map(|sid| (*sid).to_owned()).collect(),
        }
    }

    #[test]
    fn a_sid_is_found_whatever_its_case() {
        let security = named(&["S-1-5-21-1-2-3-1001", "S-1-5-32-545"]);

        assert!(security.names_any(["s-1-5-21-1-2-3-1001"]));
        assert!(security.names_any(["S-1-5-21-1-2-3-1002", "S-1-5-32-545"]));
        assert!(!security.names_any(["S-1-5-21-1-2-3-1002", "S-1-1-0"]));
        assert!(!security.names_any([]));
    }

    #[test]
    fn only_the_shape_of_a_sid_is_a_sid() {
        assert!(is_sid("S-1-5-32-545"));
        assert!(is_sid("S-1-1-0"));
        assert!(is_sid("s-1-5-21-1111111111-2222222222-3333333333-1001"));
        assert!(!is_sid("BUILTIN\\Users"));
        assert!(!is_sid("S-1-5"));
        assert!(!is_sid("S-2-5-32-545"));
        assert!(!is_sid("S-1-5--545"));
        assert!(!is_sid("S-1-5-32-54x"));
        assert!(!is_sid("S-1-5-1-2-3-4-5-6-7-8-9-10-11-12-13-14-15-16"));
    }
}
