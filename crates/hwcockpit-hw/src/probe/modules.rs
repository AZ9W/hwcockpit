// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The memory modules' temperatures over the SMBus (ADR-0180), with every
//! call made to find them: the section of `examples/probe-spd.rs`.
//!
//! # What it does to the machine
//!
//! The same as the service's scan (`memory::spd`): it reads the firmware's
//! SMBIOS table, and only where that names DDR3, DDR4 or DDR5 does it load
//! the controller's PawnIO module (`SmbusI801` on Intel, `SmbusPIIX4` on
//! AMD), take the shared SMBus lock, ask the controller whether the firmware
//! set the SPD write disable (Intel) or which port it has selected (AMD,
//! asked with -1, never moved), and read the identity registers of what
//! answers at 50h-57h and 18h-1Fh. Then it reads each temperature it found
//! each tick, the lock taken for each reading as the service takes it.
//! Reads only: there is no write on the bus in `memory::spd` to make, and
//! it moves no fan.
//!
//! Its text is a register dump of sorts: look it through for anything
//! identifying before it is committed.

use std::fmt::Write;

use super::Section;
use crate::cpu::Processor;
use crate::memory::firmware;
use crate::memory::spd::{
    self, Call, Controller, Generation, Logged, Slot, Smbus, Survey, Thermometer, Unscanned,
};
use crate::motherboard::bus_lock::{BusLock, DEFAULT_TIMEOUT};
use crate::pawnio::Library;

/// The memory modules' section.
#[derive(Debug, Default)]
pub struct Modules {
    smbus: Option<Smbus>,
    readable: Vec<(Slot, Thermometer)>,
    failed: bool,
}

impl Modules {
    /// The section.
    pub fn open() -> Self {
        Self::default()
    }

    /// The scan, once the controller's module is loaded: the SMBus lock,
    /// the survey with every call it made, and what answered where.
    fn scan(
        &mut self,
        out: &mut dyn Write,
        mut smbus: Smbus,
        controller: Controller,
        generations: &[Generation],
    ) {
        let lock = match BusLock::acquire_smbus_patiently() {
            Ok(lock) => lock,
            Err(error) => {
                say!(
                    out,
                    "the SMBus lock was not taken, so nothing is read: {error}"
                );
                return;
            }
        };
        say!(
            out,
            "the SMBus lock is taken{}",
            if lock.was_abandoned {
                " (its last holder died holding it)"
            } else {
                ""
            }
        );
        let Survey {
            spd_write_disabled,
            port,
            outcome,
            calls,
        } = spd::survey(&mut smbus, controller, generations);
        drop(lock);
        say!(out, "calls:");
        for logged in &calls {
            say!(out, "{}", call_line(logged));
        }
        say!(
            out,
            "SPD write disable: {spd_write_disabled:?}, port: {port:?}"
        );

        let found = match outcome {
            Ok(found) => found,
            Err((why, problem)) => {
                say!(
                    out,
                    "not scanned: {} {}",
                    why.code(),
                    problem.unwrap_or_default()
                );
                if why == Unscanned::OtherPort {
                    say!(out, "the port is not moved (ADR-0180)");
                }
                return;
            }
        };
        self.readable = report(out, &found);
        self.smbus = Some(smbus);
    }
}

impl Section for Modules {
    fn head(&mut self, out: &mut dyn Write) {
        let modules = match firmware::read() {
            Ok(modules) => modules,
            Err(error) => {
                say!(out, "the firmware's table could not be read: {error}");
                self.failed = true;
                return;
            }
        };
        let kinds: Vec<&str> = modules.iter().filter_map(|module| module.kind).collect();
        say!(out, "the firmware names: {kinds:?}");
        let generations = Generation::of_all(kinds.iter().copied());
        if generations.is_empty() {
            say!(
                out,
                "no DDR3, DDR4 or DDR5 - nothing on the bus to look for, and it is not touched"
            );
            return;
        }
        say!(out, "looking for: {generations:?}");

        let processor = Processor::this_one();
        let Some(controller) = Controller::for_vendor(processor.vendor) else {
            say!(out, "no controller for {:?}", processor.vendor);
            return;
        };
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
        let smbus = match Smbus::open(library, controller) {
            Ok(smbus) => smbus,
            Err(error) => {
                say!(
                    out,
                    "{} did not load - no such controller here, or it failed the module's checks: {error}",
                    controller.module().name
                );
                return;
            }
        };
        say!(
            out,
            "controller: {} ({}, {:?})",
            controller.code(),
            controller.module().name,
            smbus.module_source()
        );
        self.scan(out, smbus, controller, &generations);
    }

    fn tick(&mut self, out: &mut dyn Write, _second: u64) {
        let Some(smbus) = self.smbus.as_mut() else {
            return;
        };
        let row: Vec<String> = self
            .readable
            .iter()
            .map(|&(slot, thermometer)| {
                let reading = BusLock::acquire_smbus(DEFAULT_TIMEOUT)
                    .and_then(|_lock| spd::temperature(smbus, slot, thermometer));
                match reading {
                    Ok(celsius) => format!("{}: {celsius:.2} °C", slot.number()),
                    Err(error) => format!("{}: - ({error})", slot.number()),
                }
            })
            .collect();
        if !row.is_empty() {
            say!(out, "{}", row.join("   "));
        }
    }

    fn tail(&mut self, _out: &mut dyn Write) {}

    fn ticks(&self) -> bool {
        self.smbus.is_some() && !self.readable.is_empty()
    }

    fn failed(&self) -> bool {
        self.failed
    }
}

/// One call of the survey and its answer, as the probe printed it while it
/// was made.
fn call_line(logged: &Logged) -> String {
    let said = match &logged.answer {
        Ok(value) => format!("0x{value:04X}"),
        Err(_) => "no answer".to_owned(),
    };
    match logged.call {
        Call::Transfer(read) => format!(
            "  read 0x{:02X} register 0x{:02X} {:?}: {said}",
            read.device().address(),
            read.register(),
            read.width()
        ),
        other => format!("  {other:?}: {said}"),
    }
}

/// Says what answered at each place, and gives the places that are read.
fn report(out: &mut dyn Write, found: &[spd::Found]) -> Vec<(Slot, Thermometer)> {
    if found.is_empty() {
        say!(out, "no module answered");
    }
    for module in found {
        match module.temperature {
            Ok(thermometer) => say!(
                out,
                "place {}: {} - read",
                module.slot.number(),
                thermometer.code()
            ),
            Err(why) => say!(
                out,
                "place {}: not readable, {}",
                module.slot.number(),
                why.code()
            ),
        }
    }

    found
        .iter()
        .filter_map(|module| module.temperature.ok().map(|kind| (module.slot, kind)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_without_an_answer_says_so() {
        let logged = Logged {
            call: Call::WriteProtection,
            answer: Err("refused".to_owned()),
        };
        assert_eq!(call_line(&logged), "  WriteProtection: no answer");
        let logged = Logged {
            call: Call::CurrentPort,
            answer: Ok(0),
        };
        assert_eq!(call_line(&logged), "  CurrentPort: 0x0000");
    }
}
