// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The mainboard chip over time, read the way the service reads it, and whether
//! it went on answering: the section of `examples/watch-board.rs`.
//!
//! # What it does to the machine
//!
//! Reads. It detects the chips and then calls `LpcIo::read_sensors` - the
//! path the control loop reads with - each tick. No fan register, no control
//! mode and no chip configuration is written, so no fan changes its speed
//! and there is nothing to put back.
//!
//! # What it is for
//!
//! The chip's configuration mode is entered and the ports are set up once per
//! slot, not before every read (`arm_ports` in `motherboard/superio.rs`, which
//! names the module and LibreHardwareMonitor passages this rests on). That
//! holds only if what the module sets up survives from one call to the next. If
//! it did not, the first cycle would read and the later ones would not - so the
//! tail compares every input with how it answered in the first cycle.
//!
//! # Which output a speed belongs to
//!
//! Beside each fan speed stands the output the chip pairs with that input -
//! the output of the same number, where the chip has one (`paired_output`).
//! The service offers the same output as the speed sensor's candidate
//! (`tachometer_of` in `hwcockpitd/src/hardware.rs`); the cable on the board
//! decides what really turns, so it is a candidate until an identification
//! has confirmed it (F-003). A pairing an identification stored is not read
//! here: it lives in the service's configuration, not on the chip.

use std::collections::BTreeMap;
use std::fmt::Write;

use super::Section;
use crate::ChipInfo;
use crate::motherboard::superio::LpcIo;
use crate::pawnio::Library;
use crate::sensors::{self, Sensors};

/// The board's section.
pub struct Board {
    seconds: Option<u64>,
    lpc: Option<(LpcIo<'static>, ChipInfo)>,
    first: Option<Sensors>,
    /// Per input that answered in the first cycle: in how many later ones it
    /// did not.
    quiet: BTreeMap<String, u32>,
    later: u32,
    failures: u32,
    failed: bool,
}

impl std::fmt::Debug for Board {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Board")
            .field("chip", &self.lpc.as_ref().map(|(_, chip)| &chip.model))
            .field("failures", &self.failures)
            .finish_non_exhaustive()
    }
}

impl Board {
    /// The section, for `seconds` seconds where the caller knows them.
    pub fn open(seconds: Option<u64>) -> Self {
        Self {
            seconds,
            lpc: None,
            first: None,
            quiet: BTreeMap::new(),
            later: 0,
            failures: 0,
            failed: false,
        }
    }
}

impl Section for Board {
    fn head(&mut self, out: &mut dyn Write) {
        let library = match Library::shared() {
            Ok(library) => library,
            Err(error) => {
                say!(
                    out,
                    "PawnIO could not be loaded: {error} - is this prompt elevated?"
                );
                self.failed = true;
                return;
            }
        };
        let lpc = match LpcIo::open(library) {
            Ok(lpc) => lpc,
            Err(error) => {
                say!(out, "the LPC module could not be opened: {error}");
                self.failed = true;
                return;
            }
        };
        let detected = match lpc.detect() {
            Ok(detected) => detected,
            Err(error) => {
                say!(out, "detection failed: {error}");
                self.failed = true;
                return;
            }
        };
        // The service's own choice (`hardware.rs`, `open`): the first chip
        // with a map and somewhere to read it from.
        let Some(chip) = detected
            .chips
            .into_iter()
            .find(|chip| sensors::supports(chip.layout_id) && chip.base_address.is_some())
        else {
            say!(out, "no mainboard chip this build reads");
            self.failed = true;
            return;
        };
        say!(
            out,
            "{} in slot {}, watching{}",
            chip.model,
            chip.slot,
            self.seconds
                .map_or_else(String::new, |seconds| format!(" for {seconds} s"))
        );
        say!(out);
        self.lpc = Some((lpc, chip));
    }

    fn tick(&mut self, out: &mut dyn Write, _second: u64) {
        let Some((lpc, chip)) = &self.lpc else {
            return;
        };
        match lpc.read_sensors(chip) {
            Ok(read) => {
                say!(out, "{}", line(&read));
                if let Some(first) = &self.first {
                    self.later = self.later.saturating_add(1);
                    for input in went_quiet(first, &read) {
                        let count = self.quiet.entry(input).or_default();
                        *count = count.saturating_add(1);
                    }
                } else {
                    self.first = Some(read);
                }
            }
            Err(error) => {
                self.failures = self.failures.saturating_add(1);
                say!(out, "read failed: {error}");
            }
        }
    }

    fn tail(&mut self, out: &mut dyn Write) {
        if self.lpc.is_none() {
            return;
        }
        say!(out);
        if self.first.is_none() {
            say!(out, "NOT CONFIRMED: not one cycle could be read.");
            self.failed = true;
            return;
        }
        // What a lost setup would look like: an input that answered once and
        // never again. One that drops out now and then is a noisy input - an
        // open temperature pin does that - and says nothing about the ports.
        let lost: Vec<&String> = self
            .quiet
            .iter()
            .filter(|(_, count)| **count == self.later)
            .map(|(input, _)| input)
            .collect();
        for (input, count) in &self.quiet {
            say!(
                out,
                "  {input}: no value in {count} of {} later cycles",
                self.later
            );
        }
        if self.failures == 0 && lost.is_empty() {
            say!(
                out,
                "CONFIRMED: every cycle was read, and no input that answered in the first went \
                 quiet for good."
            );
        } else {
            say!(
                out,
                "NOT CONFIRMED: {} failed reads, {} inputs quiet after the first cycle.",
                self.failures,
                lost.len()
            );
            self.failed = true;
        }
    }

    fn ticks(&self) -> bool {
        self.lpc.is_some()
    }

    fn failed(&self) -> bool {
        self.failed
    }
}

/// One cycle on one line: temperatures, then fan speeds, each speed with the
/// output the chip pairs it with, where it has one.
fn line(read: &Sensors) -> String {
    let temperatures: Vec<String> = read
        .temperatures
        .iter()
        .map(|temperature| {
            temperature
                .celsius
                .map_or_else(|| "-".to_owned(), |celsius| format!("{celsius:.1}"))
        })
        .collect();
    let fans: Vec<String> = read
        .fans
        .iter()
        .map(|fan| {
            let speed = fan
                .rpm
                .map_or_else(|| "-".to_owned(), |rpm| rpm.to_string());
            match paired_output(read, fan.index) {
                Some(output) => format!("{speed} (out {output})"),
                None => speed,
            }
        })
        .collect();
    format!("°C [{}]  rpm [{}]", temperatures.join(" "), fans.join(", "))
}

/// The output the chip pairs with fan input `fan`: the output of the same
/// number, if the chip has that output.
///
/// The chip's own pairing, not a guess. LibreHardwareMonitor numbers a
/// chip's fan inputs and outputs the same way - `readFan` and `readControl`
/// both read their index (`SuperIOHardware.cs`), and the Nuvoton family's
/// speed and duty registers are lists in the same order (`Lpc/Nct677X.cs`,
/// `_fanCountRegister` and `FAN_PWM_OUT_REG`) - and a chip that regulates an
/// output on a speed of its own counts it on the input of that number. A
/// chip with more inputs than outputs (the NCT6776F, five fans and three
/// outputs in `Nct677X.cs`) leaves the inputs beyond its outputs without one.
fn paired_output(read: &Sensors, fan: usize) -> Option<usize> {
    read.controls
        .iter()
        .any(|control| control.index == fan)
        .then_some(fan)
}

/// The inputs that had a value in the first cycle and have none in this one.
///
/// A fan that stops is not one of them: the chip reports a stopped fan as a
/// speed of nought, not as nothing (`Fan::rpm`).
fn went_quiet(first: &Sensors, now: &Sensors) -> Vec<String> {
    let mut quiet = Vec::new();
    for (before, after) in first.temperatures.iter().zip(&now.temperatures) {
        if before.celsius.is_some() && after.celsius.is_none() {
            quiet.push(format!("temperature {} ({})", before.index, before.name));
        }
    }
    for (before, after) in first.fans.iter().zip(&now.fans) {
        if before.rpm.is_some() && after.rpm.is_none() {
            quiet.push(format!("fan {}", before.index));
        }
    }
    quiet
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensors::{Control, ControlMode, Fan, Origin, Temperature};

    /// A chip with five fan inputs and three outputs, the NCT6776F's shape:
    /// outputs 0 to 2, nothing beyond.
    fn five_fans_three_outputs() -> Sensors {
        Sensors {
            voltages: Vec::new(),
            temperatures: vec![Temperature {
                index: 0,
                name: "CPU",
                origin: Origin::Input,
                celsius: Some(41.5),
            }],
            fans: vec![
                Fan::speed_only(0, Some(1100)),
                Fan::speed_only(1, Some(1600)),
                Fan::speed_only(2, Some(0)),
                Fan::speed_only(3, None),
                Fan::speed_only(4, Some(900)),
            ],
            controls: (0..3)
                .map(|index| Control {
                    index,
                    duty_percent: Some(36.5),
                    mode: ControlMode::SmartFan4,
                    dc_output: false,
                })
                .collect(),
        }
    }

    #[test]
    fn a_fan_input_is_paired_with_the_output_of_its_number_where_there_is_one() {
        let read = five_fans_three_outputs();
        let paired: Vec<Option<usize>> = (0..5).map(|fan| paired_output(&read, fan)).collect();
        assert_eq!(paired, [Some(0), Some(1), Some(2), None, None]);
    }

    #[test]
    fn a_chip_without_outputs_pairs_nothing() {
        let mut read = five_fans_three_outputs();
        read.controls.clear();
        assert!((0..5).all(|fan| paired_output(&read, fan).is_none()));
    }

    #[test]
    fn the_line_puts_the_output_beside_its_speed() {
        assert_eq!(
            line(&five_fans_three_outputs()),
            "°C [41.5]  rpm [1100 (out 0), 1600 (out 1), 0 (out 2), -, 900]"
        );
    }
}
