// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What of the window does not depend on egui (ADR-0226).
//!
//! The window (`hwcockpit-ui`) draws; this crate is what it draws from and
//! what it asks with: the pipe to the service, the pages' questions typed by
//! the protocol's methods, and the logic of a page that needs no renderer to
//! be tested. Neither egui nor anything that brings it is a dependency, so
//! the line between the two is held by the compiler and not by a test.
//!
//! **Not an interface for others** (ADR-0204): nobody but the window uses
//! this crate, and it changes with the window. What HardwareCockpit offers other
//! programs is the pipe protocol (`hwcockpit-ipc`).
//!
//! # Where a file lives
//!
//! By who uses it, as in the window (ADR-0152): what the window's pages and
//! frame share and what needs no drawing lives here; what draws stays in
//! `hwcockpit-ui`. The window names each module at its own root
//! (`use hwcockpit_ui_core::bridge;` in `window.rs`), so its files say
//! `crate::bridge::…` whichever side of the line a module is on. Moved
//! here so far: the pipe and the requests, and the logic of a few pages;
//! what is still to move is listed in the ADR's "Planned" and in
//! `docs/02-architecture/components.md`.

#![forbid(unsafe_code)]
// The items moved here were the window's own, `pub(crate)`, where the
// workspace asks no comment of a field or a variant whose name says it; made
// public only so that the window can reach them across the line, not for
// anybody else (ADR-0204). A comment says what a name does not, as before.
#![expect(
    missing_docs,
    reason = "the window's own items, public across the line only (ADR-0226)"
)]
// An index or a slice out of range is a panic that `unwrap_used` does not see:
// `get`, iterators and checked splits instead.
// Turned on as a ratchet: a file that
// indexed on that day says so at its top with `#[expect]`, to be dropped
// when the file is next worked on, and a new file is held to it from the
// start. Tests may index; `clippy.toml` allows it there.
#![warn(clippy::indexing_slicing)]

// The pipe to the service.
pub mod bridge;
// Which of two builds is older (ADR-0128).
pub mod builds;
// The calibration the window is looking at (F-004, F-055).
pub mod calibration;
// What was begun on the page of profiles and curves and not yet acted on.
pub mod curve_picks;
// What to make of a drive's health (ADR-0033, ADR-0166).
pub mod drives;
// What a record covered, and how a scale is ruled.
pub mod extent;
// The lowest and the highest reading of the hour, for every sensor
// (ADR-0194).
pub mod extremes;
// Whether the fan on a header turns, by its speed sensor.
pub mod fan_header;
// How much memory the window holds, for the info page (ADR-0137).
pub mod memory;
// The window's one proof run of an output (ADR-0173).
pub mod proof;
// The pages' questions to the service, typed by the protocol's methods
// (ADR-0226), through the bridge's desk.
pub mod requests;
// What Windows says of the installed service, and which build a program
// is (ADR-0128, ADR-0129).
pub mod service;
// What wakes the window when what it draws has changed.
pub mod wake;
// What the window makes of a search for the networks in range (ADR-0278,
// ADR-0280).
pub mod wireless;

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    /// What draws the window, by the names of their crates: none of them
    /// may be among this crate's dependencies, however far down.
    const DRAWING: [&str; 7] = [
        "egui",
        "eframe",
        "epaint",
        "egui-winit",
        "egui-wgpu",
        "winit",
        "wgpu",
    ];

    /// Every package of the workspace's lock file, by name, with the names
    /// of what it depends on - dev-dependencies included, which only makes
    /// the check stricter.
    fn locked() -> BTreeMap<String, BTreeSet<String>> {
        let lock = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"),
        )
        .expect("the workspace's lock file");
        let mut packages: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for package in lock.split("[[package]]").skip(1) {
            let Some(name) = package
                .lines()
                .find_map(|line| line.strip_prefix("name = "))
                .map(|name| name.trim_matches('"').to_owned())
            else {
                continue;
            };
            let depends = package
                .split_once("dependencies = [")
                .and_then(|(_, rest)| rest.split_once(']'))
                .map(|(list, _)| {
                    list.lines()
                        .filter_map(|line| line.trim().trim_end_matches(',').strip_prefix('"'))
                        .filter_map(|entry| entry.trim_end_matches('"').split(' ').next())
                        .map(str::to_owned)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            packages.entry(name).or_default().extend(depends);
        }
        packages
    }

    /// ADR-0226: the line between the window's logic and its drawing is the
    /// compiler's - nothing that draws is a dependency of this crate, not
    /// even one of a dependency's.
    #[test]
    fn nothing_that_draws_is_a_dependency() {
        let packages = locked();
        let mut seen = BTreeSet::new();
        let mut waiting = vec![env!("CARGO_PKG_NAME").to_owned()];
        while let Some(name) = waiting.pop() {
            if !seen.insert(name.clone()) {
                continue;
            }
            assert!(
                !DRAWING.contains(&name.as_str()),
                "{name} is among the dependencies of {}",
                env!("CARGO_PKG_NAME")
            );
            waiting.extend(packages.get(&name).into_iter().flatten().cloned());
        }
        // The walk went somewhere: the crate and what it is built on.
        assert!(seen.contains("hwcockpit-ipc"), "{seen:?}");
        assert!(seen.contains("serde_json"), "{seen:?}");
        // And the check would see a drawing crate where one is: the window.
        assert!(
            packages
                .get("hwcockpit-ui")
                .is_some_and(|depends| depends.contains("egui")),
            "the window draws with egui"
        );
    }
}
