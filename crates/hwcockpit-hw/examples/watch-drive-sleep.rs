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
//! Watches whether a hard disk sleeps, and whether HardwareCockpit's questions wake
//! it - the measurement ADR-0166 left open.
//!
//! Reads only. Every few seconds it asks Windows whether the drive is
//! running, on a handle opened for queries alone (`storage::awake`), and
//! prints a line whenever the answer changes. With a question added it also
//! asks what the service asks, every round:
//!
//! ```text
//! watch-drive-sleep <drive number>                 only watch
//! watch-drive-sleep <drive number> temperature     and ask the temperature
//! watch-drive-sleep <drive number> letters         and ask its letters how full they are
//! watch-drive-sleep <drive number> health          and read its attributes
//! ```
//!
//! How to use it: stop the HardwareCockpit service first (`hwcockpit service stop`),
//! so that only this program asks the drive anything; set Windows' power
//! plan to turn the hard disk off after one minute; run it without a
//! question and wait until it says "asleep". Then run it with one question at
//! a time: a question that wakes the disk shows as "asleep" followed by
//! "running" within a round, again and again.

use std::time::{Duration, Instant};

use hwcockpit_hw::storage::{self, Awake};

/// How long between two rounds.
const EVERY: Duration = Duration::from_secs(5);

fn main() {
    let mut arguments = std::env::args().skip(1);
    let Some(number) = arguments.next().and_then(|text| text.parse::<u32>().ok()) else {
        eprintln!("usage: watch-drive-sleep <drive number> [temperature|letters|health]");
        std::process::exit(2);
    };
    let question = arguments.next().unwrap_or_default();

    let Some(drive) = storage::list()
        .into_iter()
        .find(|drive| drive.number == number)
    else {
        eprintln!("PhysicalDrive{number} not found");
        std::process::exit(1);
    };
    println!(
        "PhysicalDrive{number}  {}  spins {:?}  hard disk {}  question {}",
        drive.model,
        drive.spins,
        drive.hard_disk(),
        if question.is_empty() {
            "none"
        } else {
            question.as_str()
        }
    );
    println!("one line whenever the answer changes; Ctrl+C ends it");

    let started = Instant::now();
    let mut last = None;
    loop {
        let now = storage::awake(&drive);
        if last != Some(now) {
            println!("{:>7.0} s  {}", started.elapsed().as_secs_f64(), said(now));
            last = Some(now);
        }
        match question.as_str() {
            "temperature" => {
                let _ = storage::temperature(&drive);
            }
            "letters" => {
                let _ = storage::mounted(&[]);
            }
            "health" => {
                let _ = storage::health(&drive);
            }
            _ => {}
        }
        std::thread::sleep(EVERY);
    }
}

/// The state in a word.
fn said(state: Awake) -> &'static str {
    match state {
        Awake::Running => "running",
        Awake::Asleep => "asleep",
        Awake::Unknown => "Windows cannot say",
    }
}
