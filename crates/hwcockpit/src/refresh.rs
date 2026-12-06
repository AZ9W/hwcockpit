// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit sensors refresh` - the hardware, recognised again (F-043,
//! ADR-0027).
//!
//! The service does what it does after a wake: every control goes back to
//! its board for a moment, the backends are asked again what they offer, and
//! the loop takes over what its plan drives. This waits for the new layout
//! and says what came and what went - a USB controller plugged in, or a
//! sensor that is no longer there.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use hwcockpit_ipc::{Client, HelloResult, Transport};
use hwcockpit_ipc::{Layout, RescanStarted, Right};
use serde_json::json;

use crate::connection::{ANSWER_WITHIN, Problem};
use crate::words::speech;

/// How long the new layout is waited for.
///
/// The rescan happens at the top of the next cycle, and enumerating asks
/// every backend - a second or two at most on any machine seen so far.
const WITHIN: Duration = Duration::from_secs(10);

/// How often the layout is looked at meanwhile.
const POLL: Duration = Duration::from_millis(250);

/// Asks for the rescan and reports what it found.
pub(crate) fn refresh<T: Transport>(
    client: &mut Client<T>,
    greeting: &HelloResult,
) -> Result<(), Problem> {
    if !greeting.rights.contains(&Right::Operate) {
        eprintln!("{}", speech().rescan_needs_operate(&greeting.rights));
        return Err(Problem::Failed);
    }

    let before: Layout = client.call("sensors.list", json!({}), ANSWER_WITHIN)?;
    let started: RescanStarted = client.call("sensors.rescan", json!({}), ANSWER_WITHIN)?;
    say!("{}", speech().rescanning());

    let deadline = Instant::now() + WITHIN;
    loop {
        std::thread::sleep(POLL);
        let after: Layout = client.call("sensors.list", json!({}), ANSWER_WITHIN)?;
        if after.layout > started.layout {
            report(&before, &after);
            return Ok(());
        }
        if Instant::now() >= deadline {
            eprintln!("{}", speech().rescan_late(WITHIN.as_secs()));
            return Err(Problem::Failed);
        }
    }
}

/// Says how many there are now, and which came and went.
fn report(before: &Layout, after: &Layout) {
    let words = speech();
    say!(
        "{}",
        words.rescanned(after.sensors.len(), after.controls.len())
    );
    let (came, went) = difference(before, after);
    for id in &came {
        say!("  {}{id}", words.came());
    }
    for id in &went {
        say!("  {}{id}", words.went());
    }
    if came.is_empty() && went.is_empty() {
        say!("{}", words.same_hardware());
    }
}

/// The ids of sensors and controls that are new, and those that are gone.
fn difference(before: &Layout, after: &Layout) -> (Vec<String>, Vec<String>) {
    let ids = |layout: &Layout| -> BTreeSet<String> {
        layout
            .sensors
            .iter()
            .map(|sensor| sensor.id.clone())
            .chain(layout.controls.iter().map(|control| control.id.clone()))
            .collect()
    };
    let (before, after) = (ids(before), ids(after));
    (
        after.difference(&before).cloned().collect(),
        before.difference(&after).cloned().collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(sensors: &[&str]) -> Layout {
        serde_json::from_value(json!({
            "layout": 1,
            "sensors": sensors
                .iter()
                .map(|id| json!({ "id": id, "name": id, "kind": "temperature" }))
                .collect::<Vec<_>>(),
            "controls": [],
        }))
        .expect("a layout")
    }

    #[test]
    fn what_came_and_what_went_is_named() {
        let before = layout(&["lpc/a/temp/1", "usb/x/temp/1"]);
        let after = layout(&["lpc/a/temp/1", "usb/y/temp/1"]);

        let (came, went) = difference(&before, &after);

        assert_eq!(came, vec!["usb/y/temp/1".to_owned()]);
        assert_eq!(went, vec!["usb/x/temp/1".to_owned()]);
    }

    #[test]
    fn the_same_hardware_is_no_difference() {
        let same = layout(&["lpc/a/temp/1"]);
        assert_eq!(difference(&same, &same), (Vec::new(), Vec::new()));
    }
}
