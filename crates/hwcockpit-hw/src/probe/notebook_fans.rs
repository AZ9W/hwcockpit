// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An ASUS notebook's fans through the ATK device's status query (ADR-0185),
//! every raw answer, what it decodes to and how long the call took: the
//! section of `examples/probe-asus-fan.rs`.
//!
//! # What it does to the machine
//!
//! Reads the firmware's SMBIOS table for the board's maker and product and
//! the firmware's version, and looks the model up in the table of models
//! whose firmware tables were read (`acpi::asus::MODELS`). On another
//! maker's machine it stops there. On an ASUS model not in the table it
//! stops there as well, unless it is opened with `unlisted`: on such a
//! firmware nobody has read what the status query does.
//!
//! Then connects to `ROOT\WMI`, describes the class `AsusAtkWmi_WMNB` and
//! lists its instances' names, and calls the status query `DSTS` - the one
//! method this crate can call (`acpi::asus`) - for the fixed device IDs the
//! service would ask (`acpi::asus::asked`), once each tick: on a listed
//! model its row's, with `unlisted` on another ASUS model the closed set of
//! three fans. On the notebook's firmware `S5606MA.318` each of its row's
//! branches reads bytes the EC keeps in a memory window and returns them;
//! the firmware stores the ID asked into its field `MBDC`, as for every
//! caller. Nothing is set: no other method of the class is called, and the
//! fans run as the firmware drives them.
//!
//! A call that has not answered within two seconds is left to finish; no
//! second is sent behind it. After three failed calls in a row the section
//! stops asking.
//!
//! # What it says
//!
//! Its plan; the maker, product and firmware version and whether the model
//! is listed; the instance; then one line a tick, with each ID's raw
//! answer, its decoding and the call's duration; and a summary per ID: the
//! calls, the failures, the durations, the lowest and highest speed, whether
//! bit 19 was ever set, whether the second fan ever turned, the mode words
//! seen. It ends with "nothing was set".

use std::fmt::Write;
use std::time::{Duration, Instant};

use super::Section;
use crate::acpi::asus::{self, Atk, AtkError, Device, Fan, Gate, Mode};
use crate::memory::firmware;

/// How long a call is waited for.
const TIMEOUT: Duration = Duration::from_secs(2);

/// Failed calls in a row after which the section stops asking.
const FAILURES_BEFORE_STOP: u32 = 3;

/// What was seen of one ID.
#[derive(Debug, Default)]
struct Seen {
    durations: Vec<Duration>,
    failures: u32,
    timeouts: u32,
    lowest: Option<u32>,
    highest: Option<u32>,
    flag_19: bool,
    unexpected: Vec<u32>,
    words: Vec<u32>,
}

/// The notebook's fans' section.
pub struct NotebookFans {
    seconds: Option<u64>,
    unlisted: bool,
    /// What lets an unlisted model be asked, as the text names it.
    choice: &'static str,
    atk: Option<Atk>,
    seen: Vec<(Device, Seen)>,
    failed_in_a_row: u32,
    stopped: bool,
    started: Option<Instant>,
    failed: bool,
}

impl std::fmt::Debug for NotebookFans {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NotebookFans")
            .field("unlisted", &self.unlisted)
            .field("opened", &self.atk.is_some())
            .field("stopped", &self.stopped)
            .finish_non_exhaustive()
    }
}

impl NotebookFans {
    /// The section, for `seconds` seconds where the caller knows them; with
    /// `unlisted` an ASUS model not in the table is asked the closed set of
    /// three fans, at its owner's choice.
    pub fn open(seconds: Option<u64>, unlisted: bool) -> Self {
        Self {
            seconds,
            unlisted,
            choice: "--unlisted",
            atk: None,
            seen: Vec::new(),
            failed_in_a_row: 0,
            stopped: false,
            started: None,
            failed: false,
        }
    }

    /// The same, the owner's choice named as `choice` - the detailed
    /// report's tick and switch rather than the probe's `--unlisted`.
    #[must_use]
    pub fn chosen_by(mut self, choice: &'static str) -> Self {
        self.choice = choice;
        self
    }
}

impl Section for NotebookFans {
    fn head(&mut self, out: &mut dyn Write) {
        let Some(devices) = admitted(out, self.unlisted, self.choice) else {
            say!(out, "nothing was asked, nothing was set");
            self.failed = true;
            return;
        };
        say!(
            out,
            "plan:      the status query {} of {} in {} for fixed IDs, once a second each{}:",
            asus::METHOD,
            asus::CLASS,
            asus::NAMESPACE,
            self.seconds
                .map_or_else(String::new, |seconds| format!(", for {seconds} s"))
        );
        for device in &devices {
            say!(out, "             {:#010x}  {}", device.id(), device.key());
        }
        say!(
            out,
            "           nothing is set, the fans run as the firmware drives them."
        );

        let atk = match Atk::open(TIMEOUT) {
            Ok(atk) => atk,
            Err(AtkError::NoClass) => {
                say!(
                    out,
                    "this machine has no class {} in {} - nothing to ask",
                    asus::CLASS,
                    asus::NAMESPACE
                );
                say!(out, "nothing was asked, nothing was set");
                self.failed = true;
                return;
            }
            Err(error) => {
                say!(out, "the interface could not be opened: {error}");
                say!(out, "nothing was asked, nothing was set");
                self.failed = true;
                return;
            }
        };
        say!(out, "instance:  {}", atk.instance());
        say!(out);
        self.seen = devices
            .iter()
            .map(|device| (*device, Seen::default()))
            .collect();
        self.atk = Some(atk);
        self.started = Some(Instant::now());
    }

    fn tick(&mut self, out: &mut dyn Write, _second: u64) {
        if self.stopped {
            return;
        }
        let Some(atk) = self.atk.as_mut() else {
            return;
        };
        let mut line = String::new();
        for (device, seen) in &mut self.seen {
            let began = Instant::now();
            let answer = atk.status(*device, TIMEOUT);
            let took = began.elapsed();
            match answer {
                Ok(raw) => {
                    self.failed_in_a_row = 0;
                    seen.durations.push(took);
                    let shown = decoded(*device, raw, seen);
                    let _ = write!(
                        line,
                        " | {} {raw:#010x} {shown} {:>7.2} ms",
                        device.key(),
                        took.as_secs_f64() * 1000.0
                    );
                }
                Err(error) => {
                    self.failed_in_a_row = self.failed_in_a_row.saturating_add(1);
                    seen.failures = seen.failures.saturating_add(1);
                    if matches!(error, AtkError::TimedOut { .. }) {
                        seen.timeouts = seen.timeouts.saturating_add(1);
                    }
                    let _ = write!(line, " | {} failed: {error}", device.key());
                    if self.failed_in_a_row >= FAILURES_BEFORE_STOP {
                        say!(out, "{line}");
                        say!(
                            out,
                            "{FAILURES_BEFORE_STOP} failed calls in a row - the probe stops asking"
                        );
                        self.stopped = true;
                        return;
                    }
                }
            }
        }
        say!(out, "{line}");
    }

    fn tail(&mut self, out: &mut dyn Write) {
        let Some(started) = self.started else {
            return;
        };
        say!(out);
        say!(
            out,
            "summary after {:.0} s",
            started.elapsed().as_secs_f64()
        );
        for (device, seen) in &self.seen {
            summary(out, *device, seen);
        }
        say!(out);
        say!(out, "nothing was set");
    }

    fn ticks(&self) -> bool {
        self.atk.is_some() && !self.stopped
    }

    fn failed(&self) -> bool {
        self.failed
    }
}

/// The machine's maker, product and firmware, said, and what may be asked:
/// a listed model its row, an unlisted ASUS model with `unlisted` the
/// closed set of three fans (`acpi::asus::asked`).
fn admitted(out: &mut dyn Write, unlisted: bool, choice: &str) -> Option<Vec<Device>> {
    let raw = match firmware::raw_table() {
        Ok(raw) => raw,
        Err(error) => {
            say!(out, "the SMBIOS table could not be read: {error}");
            return None;
        }
    };
    let board = firmware::board(&raw).unwrap_or_default();
    let version = firmware::firmware_version(&raw);
    say!(
        out,
        "board:     {} / {}",
        board.maker.as_deref().unwrap_or("(no maker)"),
        board.product.as_deref().unwrap_or("(no product)")
    );
    say!(
        out,
        "firmware:  {}",
        version.as_deref().unwrap_or("(no version)")
    );
    let gate = asus::gate(
        board.maker.as_deref(),
        board.product.as_deref(),
        version.as_deref(),
    );
    let asked = asus::asked(&gate, unlisted);
    let devices = || asked.fans.iter().copied().chain(asked.mode).collect();
    match gate {
        Gate::Listed {
            model,
            same_firmware,
        } => {
            say!(
                out,
                "model:     {} is listed - its tables were read on {}, {}",
                model.product,
                model.firmware_read,
                if same_firmware {
                    "the firmware running"
                } else {
                    "not the firmware running: a branch may have changed unseen"
                }
            );
            Some(devices())
        }
        Gate::Unlisted if unlisted => {
            say!(
                out,
                "model:     not listed - asked at the owner's choice ({choice}): nobody has read"
            );
            say!(
                out,
                "           what this firmware's status query does for these IDs"
            );
            Some(devices())
        }
        Gate::Unlisted => {
            say!(
                out,
                "model:     not listed - this firmware's status query was read by nobody;"
            );
            say!(
                out,
                "           {choice} asks three fan IDs at the owner's choice"
            );
            None
        }
        Gate::Other => {
            say!(out, "model:     not an ASUS machine - nothing to ask");
            None
        }
    }
}

/// An answer decoded for the line, noted in what was seen.
fn decoded(device: Device, raw: u32, seen: &mut Seen) -> String {
    if device.is_fan() {
        match asus::fan(raw) {
            Fan::Present {
                hundreds,
                rpm,
                flag_19,
            } => {
                seen.flag_19 |= flag_19;
                if let Some(rpm) = rpm {
                    seen.lowest = Some(seen.lowest.map_or(rpm, |lowest| lowest.min(rpm)));
                    seen.highest = Some(seen.highest.map_or(rpm, |highest| highest.max(rpm)));
                }
                let speed = rpm.map_or_else(
                    || format!("{hundreds} hundreds, out of bounds"),
                    |rpm| format!("{rpm} rpm"),
                );
                format!("{speed:>7}{}", if flag_19 { " bit19" } else { "      " })
            }
            Fan::Absent => "absent        ".to_owned(),
            Fan::Unsupported => "unsupported   ".to_owned(),
            Fan::Unexpected => {
                seen.unexpected.push(raw);
                "unexpected    ".to_owned()
            }
        }
    } else {
        if !seen.words.contains(&raw) {
            seen.words.push(raw);
        }
        match asus::mode(raw) {
            Mode::Word { value, as_read, .. } => format!(
                "value {value}{}",
                if as_read { "" } else { ", flags not as read" }
            ),
            Mode::Unsupported => "unsupported".to_owned(),
        }
    }
}

/// The summary of one ID.
fn summary(out: &mut dyn Write, device: Device, seen: &Seen) {
    let mut durations = seen.durations.clone();
    durations.sort_unstable();
    let ms = |duration: Option<&Duration>| {
        duration.map_or_else(
            || "-".to_owned(),
            |duration| format!("{:.2} ms", duration.as_secs_f64() * 1000.0),
        )
    };
    say!(
        out,
        "  {:#010x} {:<4}  {} answered, {} failed ({} timed out); took {} lowest, {} median, {} highest",
        device.id(),
        device.key(),
        durations.len(),
        seen.failures,
        seen.timeouts,
        ms(durations.first()),
        ms(durations.get(durations.len() / 2)),
        ms(durations.last()),
    );
    if device.is_fan() {
        let rpm =
            |value: Option<u32>| value.map_or_else(|| "-".to_owned(), |rpm| format!("{rpm} rpm"));
        say!(
            out,
            "                  speed {} lowest, {} highest; bit 19 {}; {} unexpected answers{}",
            rpm(seen.lowest),
            rpm(seen.highest),
            if seen.flag_19 {
                "seen set"
            } else {
                "never set"
            },
            seen.unexpected.len(),
            if device == Device::SecondFan {
                if seen.highest.is_some_and(|highest| highest > 0) {
                    "; the second fan turned"
                } else {
                    "; the second fan never turned"
                }
            } else {
                ""
            }
        );
    } else {
        let words: Vec<String> = seen
            .words
            .iter()
            .map(|word| format!("{word:#010x}"))
            .collect();
        say!(out, "                  words seen: {}", words.join(", "));
    }
}
