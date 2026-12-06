// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What each curve is previewed against (ADR-0111).
//!
//! Kept with the window and not in the configuration, per curve by its
//! identifier, for as long as the window runs: a choice changes what is
//! drawn and writes nothing.

use std::collections::BTreeMap;

use hwcockpit_ipc::ControlInfo;

/// What was chosen per curve: an output's identifier, or empty for "no
/// output", which is a choice as well.
#[derive(Debug, Default)]
pub(crate) struct Previews {
    chosen: BTreeMap<String, String>,
}

impl Previews {
    /// The output a curve is previewed against: what
    /// was chosen while the machine still offers it, else the first output
    /// that follows, else none.
    pub(crate) fn against(
        &self,
        curve: &str,
        following: &[String],
        controls: &[ControlInfo],
    ) -> String {
        if let Some(picked) = self.chosen.get(curve)
            && (picked.is_empty() || controls.iter().any(|control| &control.id == picked))
        {
            return picked.clone();
        }
        following
            .iter()
            .find(|id| controls.iter().any(|control| &control.id == *id))
            .cloned()
            .unwrap_or_default()
    }

    /// Remembers the output a curve is previewed against; empty for none.
    pub(crate) fn choose(&mut self, curve: &str, control: &str) {
        self.chosen.insert(curve.to_owned(), control.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controls() -> Vec<ControlInfo> {
        serde_json::from_value(serde_json::json!([
            { "id": "fan/1", "name": "A", "min_duty": 0, "supports_zero": true,
              "stopping_needs_release": false, "writable": true },
            { "id": "fan/2", "name": "B", "min_duty": 0, "supports_zero": true,
              "stopping_needs_release": false, "writable": true }
        ]))
        .expect("controls")
    }

    /// The first follower until somebody chooses,
    /// a choice per curve, none as a choice, and an output gone dropped.
    #[test]
    fn the_preview_is_the_first_follower_until_somebody_chooses() {
        let mut previews = Previews::default();
        let controls = controls();
        assert_eq!(
            previews.against("cpu", &["fan/2".to_owned()], &controls),
            "fan/2"
        );
        assert_eq!(previews.against("cpu", &[], &controls), "");
        previews.choose("cpu", "fan/1");
        assert_eq!(
            previews.against("cpu", &["fan/2".to_owned()], &controls),
            "fan/1"
        );
        assert_eq!(
            previews.against("case", &["fan/2".to_owned()], &controls),
            "fan/2"
        );
        previews.choose("cpu", "");
        assert_eq!(
            previews.against("cpu", &["fan/2".to_owned()], &controls),
            ""
        );
        previews.choose("cpu", "fan/9");
        assert_eq!(
            previews.against("cpu", &["fan/2".to_owned()], &controls),
            "fan/2"
        );
    }
}
