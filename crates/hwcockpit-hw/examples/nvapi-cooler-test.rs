// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command line tool whose whole job is printing what it saw"
)]

//! Sets an NVIDIA card's first cooler and hands it back, each way, and writes
//! down what the card reports after every step - the measurement ADR-0175
//! puts before the write path (decision C3).
//!
//! ```text
//! nvapi-cooler-test --yes [file]
//! nvapi-cooler-test --auto [file]
//! ```
//!
//! `--auto` only hands the first cooler back with "auto" (32) and reads it
//! before and after: what the measurement of 2026-10-19 found brings the
//! GT 1030 back to its own automatic, where handing back with the policy it
//! had (16) left it at "manual" (1).
//!
//! # What it does to the machine
//!
//! **It drives the card's fan.** About 35 seconds, on the first cooler of
//! the first card:
//!
//! 1. reads the cooler: level, policy, its range;
//! 2. sets it to 60 % ("manual"), waits 5 s, reads;
//! 3. hands it back with the policy it had at step 1, waits 3 s, reads;
//! 4. sets it to 60 % again, waits 5 s, reads;
//! 5. hands it back with "auto" (32), as LibreHardwareMonitor does, waits
//!    3 s, reads;
//! 6. sets it 10 points below the lowest it may be set to, waits 5 s,
//!    reads - whether the card reports the level asked or its own floor;
//! 7. hands it back with "auto" (32), waits 3 s, reads.
//!
//! Whatever happens in between - a refused call, an error - the cooler is
//! handed back with "auto" before the tool ends. Until 2026-10-19 the last
//! step and this hand-back wrote the policy of step 1, and the measurement
//! of that day showed what that does on a GT 1030: the card stays at
//! "manual", at its floor of 30 %. Ended from
//! outside (Ctrl+C, closing the window), it is not: the card then keeps the
//! last level set until the tool is run again or the driver restarts.
//! Without `--yes` it reads the cooler and changes nothing.

use std::fmt::Write as _;
use std::time::Duration;

use hwcockpit_hw::gpu::nvapi;

/// The level the fan is set to: well above the GT 1030's floor of 30 % and
/// audible, below its maximum.
const LEVEL: i32 = 60;

#[cfg(windows)]
fn main() {
    let mut arguments = std::env::args().skip(1);
    let mut writing = false;
    let mut auto = false;
    let mut file = None;
    for argument in arguments.by_ref() {
        if argument == "--yes" {
            writing = true;
        } else if argument == "--auto" {
            auto = true;
        } else {
            file = Some(argument);
        }
    }
    let mut out = String::new();
    let _ = writeln!(out, "nvapi-cooler-test {}", env!("CARGO_PKG_VERSION"));
    if auto {
        hand_back_auto(&mut out);
    } else {
        run(&mut out, writing);
    }
    print!("{out}");
    if let Some(path) = file
        && let Err(error) = std::fs::write(&path, &out)
    {
        eprintln!("could not write {path}: {error}");
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows only.");
}

/// Hands the cooler back with "auto", whatever ends the run.
struct HandBack<'a> {
    nvidia: &'a nvapi::Nvidia,
    done: bool,
}

impl Drop for HandBack<'_> {
    fn drop(&mut self) {
        if !self.done {
            let _ = self.nvidia.hand_back(0, 0, nvapi::POLICY_AUTO);
        }
    }
}

fn run(out: &mut String, writing: bool) {
    let nvidia = match nvapi::Nvidia::open() {
        Ok(Some(nvidia)) => nvidia,
        Ok(None) => {
            let _ = writeln!(out, "no NVIDIA driver on this machine");
            return;
        }
        Err(error) => {
            let _ = writeln!(out, "NVAPI did not open: {error}");
            return;
        }
    };
    let _ = writeln!(out, "interface: {}", nvidia.interface());
    let Some(card) = nvidia.card_name(0) else {
        let _ = writeln!(out, "no card");
        return;
    };
    let _ = writeln!(out, "card: {card}");

    let Some(before) = read(out, &nvidia, "1 as found") else {
        return;
    };
    if !writing {
        let _ = writeln!(
            out,
            "read only - run with --yes to set the cooler and hand it back"
        );
        return;
    }
    let Ok(policy) = u32::try_from(before.policy) else {
        let _ = writeln!(
            out,
            "the policy {} is no policy - nothing set",
            before.policy
        );
        return;
    };
    let mut guard = HandBack {
        nvidia: &nvidia,
        done: false,
    };

    let below = (before.lowest - 10).max(0);
    let steps: [(&str, Step, u64); 6] = [
        ("2 set 60 % manual", Step::Set(LEVEL), 5),
        ("3 handed back, policy as found", Step::HandBack(policy), 3),
        ("4 set 60 % manual", Step::Set(LEVEL), 5),
        (
            "5 handed back, policy auto (32)",
            Step::HandBack(nvapi::POLICY_AUTO),
            3,
        ),
        ("6 set 10 below the lowest", Step::Set(below), 5),
        (
            "7 handed back, policy auto (32)",
            Step::HandBack(nvapi::POLICY_AUTO),
            3,
        ),
    ];
    for (name, step, wait) in steps {
        let result = match step {
            Step::Set(percent) => nvidia.set_level(0, 0, percent),
            Step::HandBack(to) => nvidia.hand_back(0, 0, to),
        };
        let _ = writeln!(
            out,
            "  call: {}",
            result.map_or_else(|error| format!("refused - {error}"), |()| "ok".to_owned())
        );
        std::thread::sleep(Duration::from_secs(wait));
        let _ = read(out, &nvidia, name);
    }
    guard.done = true;

    let after = nvidia.fans(0).ok().and_then(|fans| fans.first().copied());
    let _ = writeln!(
        out,
        "end: policy {} (as found {}), level {} (as found {})",
        after.map_or_else(|| "?".to_owned(), |fan| fan.policy.to_string()),
        before.policy,
        after.map_or_else(|| "?".to_owned(), |fan| fan.level_percent.to_string()),
        before.level_percent,
    );
}

/// Hands the first cooler back with "auto" and reads it before and after.
fn hand_back_auto(out: &mut String) {
    let nvidia = match nvapi::Nvidia::open() {
        Ok(Some(nvidia)) => nvidia,
        Ok(None) => {
            let _ = writeln!(out, "no NVIDIA driver on this machine");
            return;
        }
        Err(error) => {
            let _ = writeln!(out, "NVAPI did not open: {error}");
            return;
        }
    };
    let _ = read(out, &nvidia, "before");
    let result = nvidia.hand_back(0, 0, nvapi::POLICY_AUTO);
    let _ = writeln!(
        out,
        "  call: {}",
        result.map_or_else(|error| format!("refused - {error}"), |()| "ok".to_owned())
    );
    std::thread::sleep(Duration::from_secs(3));
    let _ = read(out, &nvidia, "after, handed back with auto (32)");
}

/// One step of the run.
#[derive(Clone, Copy)]
enum Step {
    Set(i32),
    HandBack(u32),
}

/// Reads the first cooler and writes it down; `None` where there is none.
fn read(out: &mut String, nvidia: &nvapi::Nvidia, step: &str) -> Option<nvapi::Fan> {
    let _ = writeln!(out, "{step}:");
    match nvidia.fans(0) {
        Ok(fans) => {
            let Some(fan) = fans.first().copied() else {
                let _ = writeln!(out, "  no cooler");
                return None;
            };
            let _ = writeln!(
                out,
                "  level {} %, policy {}, range {}..{} % (delivered {}..{}), control {}, active {}",
                fan.level_percent,
                fan.policy,
                fan.lowest,
                fan.highest,
                fan.default_lowest,
                fan.default_highest,
                fan.control,
                fan.active
            );
            if let Ok(Some(rpm)) = nvidia.tachometer(0) {
                let _ = writeln!(out, "  speed {rpm} rpm");
            }
            Some(fan)
        }
        Err(error) => {
            let _ = writeln!(out, "  cooler not read: {error}");
            None
        }
    }
}
