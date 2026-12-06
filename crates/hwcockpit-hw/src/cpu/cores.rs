// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which cores this processor has, and how to read a register on one.
//!
//! Model specific registers are per core: `ioctl_read_msr` answers for the
//! core the call happens to run on, and nothing else. A per core temperature
//! therefore is not a different register - it is the **same** register, read
//! from the right place. Everything in this file exists to get there and back.
//!
//! # Why it lives in this crate
//!
//! Pinning a thread is a system function without hardware, which by
//! `AGENTS.md` would put it in `hwcockpit-platform`. It stays here because it
//! has no other purpose: outside an MSR read there is no reason for HardwareCockpit
//! to bind a thread to a core, and a shared helper would invite one.
//!
//! # Where the facts come from
//!
//! - **The topology** is Windows' own: `GetLogicalProcessorInformationEx`
//!   with `RelationProcessorCore` returns one record per physical core, each
//!   with the group and mask of its threads. No CPUID topology decoding, and
//!   nothing to get wrong about hybrid processors, where the efficiency cores
//!   are simply further records.
//! - **The pinning** is `SetThreadGroupAffinity`, which handles machines with
//!   more than 64 logical processors. LibreHardwareMonitor 0.9.6 does the
//!   same, around the same ioctl: `PawnIo/IntelMsr.cs`, `ReadMsr(..., GroupAffinity)`
//!   sets the affinity, reads, and sets the previous one back.

use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
use windows::Win32::System::SystemInformation::{
    GROUP_AFFINITY, GetLogicalProcessorInformationEx, LOGICAL_PROCESSOR_RELATIONSHIP,
    RelationProcessorCore, SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadGroupAffinity};

use crate::HwError;

/// One physical core, and where to stand to ask it something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Core {
    /// Its place in the list, which is what a sensor is numbered by.
    pub(super) index: usize,
    /// The processor group its threads are in.
    group: u16,
    /// One thread of this core - the first, because any of them answers for
    /// the core and reading two would be the same value twice.
    thread: usize,
    /// Every thread of this core, as the bits of the group's mask.
    ///
    /// The temperature needs one thread to stand on; the load needs all of
    /// them, because the operating system counts per thread and a core is as
    /// busy as its threads together (ADR-0049).
    mask: u64,
    /// How Windows ranks this core: 0 is the least capable class, higher is
    /// more capable (ADR-0050).
    ///
    /// A number and not a name. It is relative and open ended - how many
    /// classes a processor has is only told by the answer - so what it means
    /// is "this core is ranked above that one" and never which
    /// microarchitecture it belongs to. Naming the ranks is the interface's
    /// job; this is the reading.
    ///
    /// The same field the Windows scheduler itself goes by, filled since
    /// Windows 10 1809. On an older build, or one that leaves it alone, every
    /// core reads 0 and the interface shows no badge - which is right, because
    /// nothing was measured.
    pub(super) efficiency_class: u8,
}

impl Core {
    /// The number of every thread of this core.
    ///
    /// Bit positions within the group. One group is assumed, as everywhere
    /// in this module: a machine with more than sixty-four threads would
    /// need the group carried through as well, and none of the hardware
    /// this project targets has one.
    pub(super) fn threads(&self) -> impl Iterator<Item = usize> + '_ {
        (0..64).filter(move |bit| self.mask & (1u64 << bit) != 0)
    }

    /// How many threads this core has (ADR-0285).
    pub(super) fn thread_count(&self) -> u32 {
        self.mask.count_ones()
    }
}

/// The physical cores of this machine, in the order Windows lists them.
///
/// An empty list where the call fails. That is not an error worth stopping
/// for: the package temperature is read without any of this, and per core
/// values are the extra rather than the point (ADR-0020).
pub(super) fn all() -> Vec<Core> {
    let Some(buffer) = topology(RelationProcessorCore) else {
        return Vec::new();
    };
    walk(&buffer)
}

/// Reads the cores out of the answer Windows gave.
///
/// Split from [`all`] so that a test can hand it a record it built itself
/// (ADR-0050). The efficiency class is one byte at a fixed place in a record
/// of variable length, and a byte taken from the wrong offset would not look
/// wrong - it would look like a core class, which is the one kind of mistake
/// nobody notices by reading the screen.
fn walk(buffer: &[u8]) -> Vec<Core> {
    let mut cores = Vec::new();
    let mut at = 0usize;
    // The answer is a run of variable length records, each saying how long it
    // is. Walking it by that length is the only way through.
    while at + size_of::<u32>() * 2 <= buffer.len() {
        let relationship = u32_at(buffer, at);
        let size = u32_at(buffer, at + 4) as usize;
        if size == 0 || at + size > buffer.len() {
            break;
        }
        if relationship == RelationProcessorCore.0 as u32 {
            // PROCESSOR_RELATIONSHIP: flags, efficiency class, reserved[20],
            // group count, then the groups. The first group is the one whose
            // threads this core has; a core never spans two.
            let class_at = at + 8 + 1;
            let groups_at = at + 8 + 1 + 1 + 20 + 2;
            // Inside this record, not merely inside the buffer: a record that
            // says it is shorter than its first group would otherwise have its
            // mask read out of the record after it.
            if groups_at + 16 <= at + size {
                let mask = u64_at(buffer, groups_at);
                let group = u16_at(buffer, groups_at + 8);
                // One byte, from the record this loop already walks (ADR-0050).
                // Read where the comment above says it is; the fixture test
                // holds that offset, because a byte taken from the wrong place
                // would not look wrong - it would look like a core class.
                let efficiency_class = buffer.get(class_at).copied().unwrap_or(0);
                if let Some(thread) = first_bit(mask) {
                    cores.push(Core {
                        index: cores.len(),
                        group,
                        mask,
                        thread,
                        efficiency_class,
                    });
                }
            }
        }
        at += size;
    }
    cores
}

/// Asks Windows for the processor topology of one relation - the cores, or
/// for `particulars.rs` the caches (ADR-0285) -: once for the size it needs,
/// once with a buffer of that size.
///
/// Not asked a third time: a topology that grew in between - a processor
/// added while the machine runs - fails the second call, and that is `None`,
/// as every other failure is.
pub(super) fn topology(relation: LOGICAL_PROCESSOR_RELATIONSHIP) -> Option<Vec<u8>> {
    let mut length = 0u32;
    // SAFETY: a null buffer with a zero length is how this call is asked for
    // the size it needs; it then fails with ERROR_INSUFFICIENT_BUFFER.
    let asked = unsafe { GetLogicalProcessorInformationEx(relation, None, &raw mut length) };
    if asked.is_ok() || length == 0 {
        // Succeeding with nothing to write into means there is nothing to
        // read, which is an answer and not a failure.
        return None;
    }
    if asked.err().map(|error| error.code()) != Some(ERROR_INSUFFICIENT_BUFFER.to_hresult()) {
        return None;
    }

    // Words rather than bytes: the structure the call writes wants eight byte
    // alignment, and a byte vector promises only one. Reading it back as bytes
    // afterwards is the safe direction.
    let words = (length as usize).div_ceil(size_of::<u64>());
    let mut buffer = vec![0u64; words];
    // SAFETY: the allocation is `words * 8` bytes, at least `length` of them,
    // correctly aligned for the structure, and stays borrowed for the call.
    let filled = unsafe {
        GetLogicalProcessorInformationEx(
            relation,
            Some(
                buffer
                    .as_mut_ptr()
                    .cast::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>(),
            ),
            &raw mut length,
        )
    };
    filled.ok()?;

    // SAFETY: the words hold at least `length` initialised bytes, and every
    // bit pattern is a valid byte.
    let bytes = unsafe {
        std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), words * size_of::<u64>())
    };
    Some(bytes.iter().take(length as usize).copied().collect())
}

/// Runs `read` on `core` and comes back to where it started.
///
/// The previous affinity is put back whichever way `read` leaves, including
/// through an error: a service thread that stayed bound to one core would
/// regulate on one core for the rest of its life.
///
/// Put back by a guard, so that a panic in `read` - with unwinding, which the
/// service builds with - does not leave the thread bound either. On the
/// ordinary way out a refusal to put it back is an error of the call: the
/// thread stays on one core, and that is worth more than this reading.
/// LibreHardwareMonitor sets the affinity and puts the previous one back after
/// the read, without a guard (`ThreadAffinity.cs:38-67`, `Amd10Cpu.cs:67-72`).
pub(super) fn on<T>(core: Core, read: impl FnOnce() -> Result<T, HwError>) -> Result<T, HwError> {
    /// The thread's previous affinity, put back when this goes.
    struct Pinned {
        thread: windows::Win32::Foundation::HANDLE,
        previous: GROUP_AFFINITY,
        back: bool,
    }

    impl Pinned {
        /// Puts it back now, and says whether that worked.
        fn put_back(&mut self) -> bool {
            self.back = true;
            // SAFETY: the pseudo handle of this thread, and the affinity the
            // call that bound it handed back; both outlive the call.
            unsafe { SetThreadGroupAffinity(self.thread, &raw const self.previous, None) }.as_bool()
        }
    }

    impl Drop for Pinned {
        fn drop(&mut self) {
            if !self.back {
                // Unwinding: nobody to tell, and nothing else to do.
                let _ = self.put_back();
            }
        }
    }

    let wanted = GROUP_AFFINITY {
        Mask: 1usize << core.thread,
        Group: core.group,
        Reserved: [0; 3],
    };
    let mut previous = GROUP_AFFINITY::default();

    // SAFETY: returns the pseudo handle for this thread, which needs no
    // closing; it takes nothing.
    let thread = unsafe { GetCurrentThread() };
    // SAFETY: both structures outlive the call.
    let pinned =
        unsafe { SetThreadGroupAffinity(thread, &raw const wanted, Some(&raw mut previous)) };
    if !pinned.as_bool() {
        return Err(HwError::Access(format!(
            "core {}: the thread could not be bound to it",
            core.index
        )));
    }
    let mut pinned = Pinned {
        thread,
        previous,
        back: false,
    };

    let outcome = read();

    if !pinned.put_back() {
        return Err(HwError::Access(format!(
            "core {}: the thread could not be returned to where it ran before",
            core.index
        )));
    }
    outcome
}

/// The lowest thread in a mask, or nothing where the mask is empty.
fn first_bit(mask: u64) -> Option<usize> {
    (mask != 0).then(|| mask.trailing_zeros() as usize)
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    bytes
        .get(at..at + 2)
        .and_then(|word| word.try_into().ok())
        .map_or(0, u16::from_le_bytes)
}

pub(super) fn u32_at(bytes: &[u8], at: usize) -> u32 {
    bytes
        .get(at..at + 4)
        .and_then(|word| word.try_into().ok())
        .map_or(0, u32::from_le_bytes)
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    bytes
        .get(at..at + 8)
        .and_then(|word| word.try_into().ok())
        .map_or(0, u64::from_le_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `PROCESSOR_RELATIONSHIP` record with one group, as Windows writes
    /// it: relationship, size, flags, efficiency class, twenty reserved bytes,
    /// the group count, then a `GROUP_AFFINITY` of mask, group and three
    /// reserved words.
    fn record(flags: u8, class: u8, mask: u64, group: u16) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&(RelationProcessorCore.0 as u32).to_le_bytes());
        bytes.extend_from_slice(&48u32.to_le_bytes());
        bytes.push(flags);
        bytes.push(class);
        bytes.extend_from_slice(&[0u8; 20]);
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&mask.to_le_bytes());
        bytes.extend_from_slice(&group.to_le_bytes());
        bytes.extend_from_slice(&[0u8; 6]);
        assert_eq!(bytes.len(), 48, "the record must say its own length");
        bytes
    }

    /// ADR-0050: the class comes from the class byte and from nowhere near it.
    ///
    /// The values are chosen to be told apart. A reader that took the flags
    /// would give 7, one that slipped into the reserved run would give 0, and
    /// both would look like a plausible core class on the screen - which is
    /// why the offset is pinned here and not left to the comment beside it.
    #[test]
    fn the_efficiency_class_is_read_from_its_own_byte() {
        let cores = walk(&record(7, 2, 0b11, 0));
        assert_eq!(cores.len(), 1, "{cores:?}");
        assert_eq!(cores[0].efficiency_class, 2, "not the flags, not a zero");
        assert_eq!(cores[0].thread, 0);
    }

    /// Two cores of different classes, as a machine with mixed cores has.
    #[test]
    fn each_core_keeps_its_own_class() {
        let mut buffer = record(0, 1, 0b0011, 0);
        buffer.extend(record(0, 0, 0b1100, 0));
        let cores = walk(&buffer);
        assert_eq!(cores.len(), 2, "{cores:?}");
        assert_eq!(cores[0].efficiency_class, 1);
        assert_eq!(cores[1].efficiency_class, 0);
        assert_eq!(cores[1].index, 1);
    }

    /// A record that says it is shorter than its group is no core, and the
    /// record after it is not read in its place.
    #[test]
    fn a_record_is_read_within_its_own_length() {
        let mut short = record(0, 1, 0b1, 0);
        short[4..8].copy_from_slice(&32u32.to_le_bytes());
        short.truncate(32);
        short.extend(record(0, 0, 0b10, 0));

        let cores = walk(&short);
        assert_eq!(cores.len(), 1, "only the whole record: {cores:?}");
        assert_eq!(cores[0].thread, 1);
    }

    /// An answer that stops in the middle is no core rather than a guess.
    #[test]
    fn a_record_cut_short_yields_nothing() {
        let whole = record(0, 3, 0b1, 0);
        assert!(
            walk(&whole[..40]).is_empty(),
            "a short record is not a core"
        );
    }

    /// The first thread of a core is the one asked, and an empty mask is no
    /// core at all rather than thread nought.
    #[test]
    fn a_core_is_asked_through_its_first_thread() {
        assert_eq!(first_bit(0b1100), Some(2));
        assert_eq!(first_bit(1), Some(0));
        assert_eq!(first_bit(0), None);
        // A core whose threads are 30 and 31, as a second group would have.
        assert_eq!(first_bit(0b11 << 30), Some(30));
    }

    /// This machine has cores, and each is listed once.
    ///
    /// Not a fixed number - that would be a test of the machine it runs on -
    /// but the shape: at least one, numbered without a gap, and no two the
    /// same thread.
    #[test]
    fn the_cores_of_this_machine_are_listed_once_each() {
        let cores = all();
        assert!(!cores.is_empty(), "a machine has at least one core");
        for (index, core) in cores.iter().enumerate() {
            assert_eq!(core.index, index, "numbered in order");
        }
        let mut seen: Vec<(u16, usize)> = cores.iter().map(|c| (c.group, c.thread)).collect();
        seen.sort_unstable();
        let count = seen.len();
        seen.dedup();
        assert_eq!(seen.len(), count, "no core is listed twice");
    }

    /// Pinning comes back to where it started.
    #[test]
    fn the_thread_is_where_it_was_afterwards() {
        let cores = all();
        let core = cores.first().copied().expect("a core");
        let before = current();
        on(core, || Ok::<(), HwError>(())).expect("pinned and back");
        assert_eq!(current(), before, "affinity restored");
    }

    /// A read that panics leaves the thread where it ran, too.
    #[test]
    fn a_read_that_panics_still_puts_the_thread_back() {
        let cores = all();
        let core = cores.first().copied().expect("a core");
        let before = current();
        let panicked = std::panic::catch_unwind(|| {
            on(core, || -> Result<(), HwError> {
                panic!("a read that falls over")
            })
        });
        assert!(panicked.is_err(), "it did panic");
        assert_eq!(current(), before, "affinity restored on the way out");
    }

    /// This thread's affinity, read and not set.
    ///
    /// It used to set the mask to every bit and read back what was there
    /// before. Windows refuses a mask with bits beyond the processors it has,
    /// so that call failed, the answer stayed zero, and every comparison of
    /// two answers was `(0, 0)` against `(0, 0)` - the tests built on it
    /// passed whatever the affinity was.
    fn current() -> (u16, usize) {
        use windows::Win32::System::Threading::GetThreadGroupAffinity;

        let mut affinity = GROUP_AFFINITY::default();
        // SAFETY: returns the pseudo handle for this thread, which needs no
        // closing; it takes nothing.
        let thread = unsafe { GetCurrentThread() };
        // SAFETY: `affinity` is a valid place for the answer.
        let read = unsafe { GetThreadGroupAffinity(thread, &raw mut affinity) };
        assert!(read.as_bool(), "the affinity can be read");
        assert_ne!(affinity.Mask, 0, "a thread runs somewhere");
        (affinity.Group, affinity.Mask)
    }
}
