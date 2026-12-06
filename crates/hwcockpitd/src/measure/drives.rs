// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The drives' temperatures at the start of the run and at its end
//! (ADR-0187), never more often: a drive's temperature moves slowly, and
//! every question to it is a command on its bus.
//!
//! A hard disk that Windows says is spun down, or whose power state Windows
//! cannot name, is not read - as the service does not read it (ADR-0166):
//! the question is asked on a handle opened for queries alone
//! (`hwcockpit_hw::storage::awake`), and a wrong answer errs towards "not
//! read" and not "woken".
//!
//! Each drive is named by its number and its model; its serial number is not
//! written - the quick report before it carries the salted pseudonym.

use hwcockpit_hw::probe::Section;
use hwcockpit_hw::storage::{self, Awake, Drive};

/// Lists the drives, says whether one may be read now, and reads its
/// temperature: Windows, or made-up drives in a test.
pub(crate) struct Ways {
    /// Every drive of the machine.
    pub(crate) list: fn() -> Vec<Drive>,
    /// Whether one may be read without waking it.
    pub(crate) awake: fn(&Drive) -> Awake,
    /// Its temperature.
    pub(crate) temperature: fn(&Drive) -> Option<f64>,
}

/// The drives' section.
pub(crate) struct Drives {
    ways: Ways,
    drives: Vec<Drive>,
}

impl std::fmt::Debug for Drives {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Drives")
            .field("drives", &self.drives.len())
            .finish_non_exhaustive()
    }
}

impl Drives {
    /// The section, over Windows' drives.
    pub(crate) fn open() -> Self {
        Self::with(Ways {
            list: storage::list,
            awake: storage::awake,
            temperature: storage::temperature,
        })
    }

    /// The section, over `ways`.
    pub(crate) fn with(ways: Ways) -> Self {
        Self {
            ways,
            drives: Vec::new(),
        }
    }

    /// Each drive's temperature now, or why it was not read.
    fn temperatures(&self, out: &mut dyn std::fmt::Write, when: &str) {
        for drive in &self.drives {
            let said = match (self.ways.awake)(drive) {
                Awake::Running => (self.ways.temperature)(drive).map_or_else(
                    || "- (the storage stack said nothing)".to_owned(),
                    |celsius| format!("{celsius} °C"),
                ),
                Awake::Asleep => "- asleep, not read so as not to wake it (ADR-0166)".to_owned(),
                Awake::Unknown => {
                    "- Windows cannot name its power state, not read (ADR-0166)".to_owned()
                }
            };
            let _ = writeln!(out, " PhysicalDrive{} at the {when}: {said}", drive.number);
        }
    }
}

impl Section for Drives {
    fn head(&mut self, out: &mut dyn std::fmt::Write) {
        self.drives = (self.ways.list)();
        if self.drives.is_empty() {
            let _ = writeln!(out, "No drive answered.");
            return;
        }
        for drive in &self.drives {
            let _ = writeln!(
                out,
                " PhysicalDrive{}  {:?}  {}",
                drive.number, drive.bus, drive.model
            );
        }
        self.temperatures(out, "start");
    }

    fn tick(&mut self, _out: &mut dyn std::fmt::Write, _second: u64) {}

    fn tail(&mut self, out: &mut dyn std::fmt::Write) {
        self.temperatures(out, "end");
    }

    fn ticks(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hwcockpit_hw::storage::Bus;

    fn drive(number: u32, spins: Option<bool>) -> Drive {
        Drive {
            number,
            model: format!("Drive {number}"),
            serial: "SERIAL-THAT-MUST-NOT-SHOW".to_owned(),
            bus: Bus::Ata,
            bytes: None,
            firmware: String::new(),
            removable: false,
            partitions: Vec::new(),
            style: None,
            spins,
            medium: None,
        }
    }

    fn three() -> Vec<Drive> {
        vec![drive(0, Some(false)), drive(1, Some(true)), drive(2, None)]
    }

    /// Drive 1 sleeps, drive 2 cannot be asked: only drive 0 is read.
    fn awake(drive: &Drive) -> Awake {
        match drive.number {
            0 => Awake::Running,
            1 => Awake::Asleep,
            _ => Awake::Unknown,
        }
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "the signature of `Ways::temperature`, which a drive may answer with nothing"
    )]
    fn temperature(drive: &Drive) -> Option<f64> {
        assert_eq!(drive.number, 0, "a drive that may not be read was read");
        Some(41.0)
    }

    /// The start and the end, each drive by number and model, no serial,
    /// and a sleeping hard disk never read.
    #[test]
    fn a_sleeping_disk_is_not_read_at_the_start_or_at_the_end() {
        let mut section = Drives::with(Ways {
            list: three,
            awake,
            temperature,
        });
        let mut text = String::new();
        section.head(&mut text);
        assert!(!section.ticks());
        section.tail(&mut text);
        assert!(text.contains(" PhysicalDrive0  Ata  Drive 0\n"));
        assert!(text.contains(" PhysicalDrive0 at the start: 41 °C\n"));
        assert!(text.contains(" PhysicalDrive0 at the end: 41 °C\n"));
        assert!(text.contains(" PhysicalDrive1 at the end: - asleep"));
        assert!(text.contains(" PhysicalDrive2 at the start: - Windows cannot name"));
        assert!(!text.contains("SERIAL"));
    }
}
