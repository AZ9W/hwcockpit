// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Whether the case curve's source stands still (`--mock-source=`,
//! ADR-0212), as `--mock-source=still`.
//!
//! The made-up board's SYSTIN, which the case fans' curve follows, has
//! stood at [`STILL_AT`] since [`STILL_FOR_S`] before the mock began: past
//! the service's ten minutes, so the status names it in `frozen` from the
//! start and the notice `curve_source_frozen` is in the log. The rear case
//! fan of "Leise" follows the curve "Gehäuse" on SYSTIN.
//!
//! **Made for the events page and the status**: the reading, the
//! configuration, `frozen` and the notice. The marks the page "Ausgänge"
//! and the curve editor draw from them come with those pages.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use hwcockpit_ipc::LogEntry;
use serde_json::{Value, json};

use super::machine::{SYSTIN, output_id};

/// What SYSTIN stands at under `still`, in °C.
pub(crate) const STILL_AT: f64 = 31.5;

/// How long before the mock began SYSTIN stopped moving, in seconds:
/// fourteen minutes, past the service's ten.
pub(crate) const STILL_FOR_S: i64 = 14 * 60;

/// The configuration under `still`: the rear case fan of "Leise" follows the
/// curve "Gehäuse", so that an output stands on the source that stands still.
pub(crate) fn with_still(stored: &mut Value) {
    let Some(profiles) = stored["profiles"].as_array_mut() else {
        return;
    };
    for profile in profiles {
        if profile["id"] == "leise" {
            profile["assignments"][output_id(2)] =
                json!({ "mode": "curve", "curve": super::config::curve_id("leise", "case") });
        }
    }
}

/// The notice the service said ten minutes after SYSTIN stopped moving
/// (`say_frozen` in `crates/hwcockpitd/src/control.rs`), `started` being the
/// mock's start in whole seconds.
pub(crate) fn frozen_line(started: i64) -> LogEntry {
    LogEntry {
        at: u64::try_from((started - (STILL_FOR_S - 600)) * 1000).unwrap_or(0),
        level: "warn".to_owned(),
        target: "hwcockpitd::control".to_owned(),
        message: "a curve's temperature has not moved for ten minutes while the load did - the curve still follows it".to_owned(),
        code: Some("curve_source_frozen".to_owned()),
        fields: format!("sensor=\"{SYSTIN}\" name=\"SYSTIN\" celsius={STILL_AT:.1}"),
    }
}

#[cfg(test)]
mod tests {
    //! as far as the reading goes; the status, the configuration and the
    //! notice are held in `service.rs` and `address.rs`.

    use super::*;
    use crate::mock::address::{Address, SourceWord};
    use crate::mock::machine::probes;

    /// The second the made-up service starts at (`STARTED`).
    const STARTED: i64 = 1_800_000_000;

    /// SYSTIN as the board reads it, its source standing still or not.
    fn systin(source: SourceWord) -> impl Fn(i64) -> Option<f64> {
        #[expect(clippy::cast_precision_loss, reason = "seconds since 1970")]
        let started = STARTED as f64;
        let probe = probes(
            started,
            Address {
                source,
                ..Address::default()
            },
        )
        .into_iter()
        .find(|probe| probe.id == SYSTIN)
        .expect("SYSTIN");
        #[expect(clippy::cast_precision_loss, reason = "seconds since 1970")]
        move |t| (probe.read)(t as f64, &|_| 0.0)
    }

    #[test]
    fn it_stands_at_one_value_from_fourteen_minutes_before_the_start_and_not_before() {
        let still = systin(SourceWord::Still);
        for t in [STARTED - STILL_FOR_S + 1, STARTED, STARTED + 3_600] {
            assert_eq!(still(t), Some(STILL_AT), "{t}");
        }
        const { assert!(STILL_FOR_S > 600) };
        let moving = systin(SourceWord::Moving);
        let mut readings: Vec<f64> = (0..600)
            .filter_map(|second| moving(STARTED + second * 10))
            .collect();
        readings.sort_by(f64::total_cmp);
        readings.dedup();
        assert!(readings.len() > 1, "{readings:?}");
    }
}
