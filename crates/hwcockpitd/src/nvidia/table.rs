// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>)
//          LibreHardwareMonitorLib/Hardware/Gpu/NvidiaGpu.cs
//            - SoftwareControlValueChanged, lines 1571-1585: the whole
//              control table read, the driven cooler's entry set to
//              "manual" and its level, the table written back
//            - RestoreDefaultFanBehavior, lines 1595-1609: the entry set to
//              "auto" and level nought, the table written back
//            - the controls matched to the status by the cooler's id, lines
//              252-278

//! Writing one cooler through the newer coolers' interface (ADR-0188).
//!
//! `ClientFanCoolersSetControl` takes the whole control table, every cooler
//! of the card at once. So a level for one cooler is a read of the table,
//! a change of that cooler's entry and a write of the table - as the
//! template does it - with two safeguards the template does not have
//! (ADR-0188 and the decision):
//!
//! - **Every other entry goes back as read.** The table is kept raw
//!   (`ControlTable` in `crates/hwcockpit-hw/src/gpu/nvapi.rs`) and changed
//!   in the driven entry's mode and level alone; what is written is what was
//!   read a moment before, but for those two words.
//! - **The table is read back after the write.** An entry not driven that
//!   differs from what was read before - by its mode or its level, or gone -
//!   is a driver that moved a cooler nobody asked it to; [`write_entry`]
//!   says which ([`Written::Moved`]), and the writer hands the driven cooler
//!   back and leaves it alone (`Alone::MovedAnother` in `writer.rs`).
//!
//! Which entry, which level and whether the card took it is the writer's;
//! what is here makes the calls and compares.

use hwcockpit_hw::HwError;
use hwcockpit_hw::gpu::nvapi::{Coolers, FanControl};

/// What a write of the table came to, where the card took the call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Written {
    /// Every entry not driven reads back as it was read before the write.
    Kept,
    /// These coolers, not driven, read back otherwise than before the write
    /// - by their ids.
    Moved(Vec<u32>),
}

/// Sets the entry of the cooler `id` on `card` to `mode` and `level`: reads
/// the whole control table, changes that entry and nothing else, writes the
/// table back, and reads it once more to compare every other entry with
/// what was read before.
///
/// # Errors
///
/// What the card answered where a call was refused, and
/// [`HwError::Access`] where the table names no cooler `id`: nothing is
/// written then.
pub(crate) fn write_entry(
    coolers: &dyn Coolers,
    card: usize,
    id: u32,
    (mode, level): (u32, u32),
) -> Result<Written, HwError> {
    let read = coolers.fan_control_table(card)?;
    let before = read.entries();
    let changed = read.with(id, mode, level).ok_or_else(|| {
        HwError::NotFound(format!("the card's control table names no cooler {id}"))
    })?;
    coolers.set_fan_controls(card, &changed)?;
    let after = coolers.fan_control_table(card)?.entries();
    Ok(compared(id, &before, &after))
}

/// Which entries other than the driven one differ after the write from what
/// was read before it: by their mode or their level, or missing.
fn compared(driven: u32, before: &[FanControl], after: &[FanControl]) -> Written {
    let moved: Vec<u32> = before
        .iter()
        .filter(|entry| entry.id != driven)
        .filter(|entry| {
            after
                .iter()
                .find(|now| now.id == entry.id)
                .is_none_or(|now| now.mode != entry.mode || now.level != entry.level)
        })
        .map(|entry| entry.id)
        .collect();
    if moved.is_empty() {
        Written::Kept
    } else {
        Written::Moved(moved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{CardCall, FakeCard};
    use hwcockpit_hw::gpu::nvapi::{FAN_CONTROL_AUTO, FAN_CONTROL_MANUAL};

    /// A card with two coolers, the second at "manual" 55 by another
    /// arrangement: driving the first writes the whole table, the second
    /// entry back as it was read, and the table read back says so.
    #[test]
    fn the_other_entries_go_back_as_read() {
        let card = FakeCard::gtx_1650().with_second_cooler();
        card.foreign_control(2, 55, FAN_CONTROL_MANUAL);
        let written = write_entry(&card, 0, 1, (FAN_CONTROL_MANUAL, 80)).expect("taken");
        assert_eq!(written, Written::Kept);
        assert_eq!(card.control(1), Some((80, FAN_CONTROL_MANUAL)));
        assert_eq!(card.control(2), Some((55, FAN_CONTROL_MANUAL)));
        assert_eq!(
            card.calls(),
            vec![
                CardCall::SetControl {
                    id: 1,
                    level: 80,
                    mode: FAN_CONTROL_MANUAL
                },
                CardCall::SetControl {
                    id: 2,
                    level: 55,
                    mode: FAN_CONTROL_MANUAL
                },
            ],
            "the whole table, the second entry as read"
        );
    }

    /// A driver that moves the second cooler when the first is written: the
    /// write is answered with the cooler that moved.
    #[test]
    fn a_cooler_nobody_drove_that_moved_is_named() {
        let card = FakeCard::gtx_1650().with_second_cooler();
        card.move_another_on_write(true);
        let written = write_entry(&card, 0, 1, (FAN_CONTROL_MANUAL, 80)).expect("taken");
        assert_eq!(written, Written::Moved(vec![2]));
    }

    /// A refused write is the card's answer, and changes nothing; a cooler
    /// the table does not name is not written at all.
    #[test]
    fn a_refusal_or_a_cooler_not_in_the_table_writes_nothing() {
        let card = FakeCard::gtx_1650();
        card.refuse_set_control(true);
        let refused = write_entry(&card, 0, 1, (FAN_CONTROL_MANUAL, 80));
        assert!(
            matches!(refused, Err(HwError::Refused { .. })),
            "{refused:?}"
        );
        assert_eq!(card.control(1), Some((0, FAN_CONTROL_AUTO)));

        card.refuse_set_control(false);
        let calls = card.calls().len();
        assert!(matches!(
            write_entry(&card, 0, 7, (FAN_CONTROL_MANUAL, 80)),
            Err(HwError::NotFound(_))
        ));
        assert_eq!(card.calls().len(), calls, "nothing sent");
    }

    #[test]
    fn a_cooler_missing_after_the_write_counts_as_moved() {
        let entry = |id, level, mode| FanControl { id, level, mode };
        let before = [entry(1, 0, 0), entry(2, 40, 1)];
        assert_eq!(
            compared(1, &before, &[entry(1, 80, 1), entry(2, 40, 1)]),
            Written::Kept
        );
        assert_eq!(
            compared(1, &before, &[entry(1, 80, 1)]),
            Written::Moved(vec![2])
        );
        assert_eq!(
            compared(1, &before, &[entry(1, 80, 1), entry(2, 40, 0)]),
            Written::Moved(vec![2]),
            "its mode"
        );
    }
}
