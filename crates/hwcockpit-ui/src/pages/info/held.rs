// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How much memory each program holds, as the info page says it
//! (ADR-0137).
//!
//! For the rows of the list that are running processes the page says what
//! each holds now - the figure the Windows Task Manager shows for a process
//! (`hwcockpit_platform::process_memory` says which). This turns what the
//! window holds into what a row's cell says:
//!
//! - **the window**, from its own process (`memory.rs`, asked through
//!   `control::Control`), a figure or the code of a reason;
//! - **the service**, from its status (`process_memory_bytes`): one that
//!   names no figure - an older one - is a reading that is missing;
//! - **the command line** and **the driver** are no processes, and say so
//!   once, in a word behind their dash;
//! - **the protocol** and **the schema** are no programs, and have no cell.

use crate::memory::Held;
use crate::processor::figure_room_of;
use crate::words::Words;
use crate::words::locale::Digits;

/// How often the page asks what the window holds while it is looked at, in
/// seconds (ADR-0137): slower than the Task Manager's own second, as the
/// question makes Windows list every process of the machine.
pub(crate) const HELD_EVERY: f64 = 5.0;

/// The answer to `Control::memory_held`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MemoryHeld {
    /// This window's own process.
    pub(crate) window: Held,
}

/// The last answer to `Control::memory_held`: nothing until one came, and
/// `Some(None)` where the question itself failed.
pub(crate) type WindowHeld = Option<Option<MemoryHeld>>;

/// What the service's status says it holds, in bytes (`ServiceHeld`):
/// nothing until a status has come, `Some(None)` where it names no figure.
pub(crate) type ServiceHeld = Option<Option<u64>>;

/// What a row's cell for the memory says (`Memory`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Memory {
    /// A reading: "7,4 MiB".
    Figure { text: String },
    /// A reading that is missing: the dash, and the sentence that says why.
    Missing { why: &'static str },
    /// No process to read: the dash, and in a word behind it why not.
    NoProcess { because: &'static str },
}

/// A megabyte as the Task Manager counts one.
const MIB: f64 = 1024.0 * 1024.0;

/// The unit's name: a name and no word, so the same in every language.
const MIB_NAME: &str = "MiB";

/// An amount of memory a process holds, always in the one unit and to one
/// place: "7,4 MiB", the thousands grouped as the language
/// groups them.
pub(crate) fn held_said(bytes: f64, words: &dyn Words) -> String {
    format!(
        "{} {MIB_NAME}",
        words.locale().figure(bytes / MIB, Digits::exactly(1))
    )
}

/// One process's figure as a cell.
#[expect(clippy::cast_precision_loss, reason = "a process's bytes")]
fn of_process(held: &Held, words: &dyn Words) -> Memory {
    match held.bytes {
        None => Memory::Missing {
            why: words.info_memory_why(held.missing.as_deref()),
        },
        Some(bytes) => Memory::Figure {
            text: held_said(bytes as f64, words),
        },
    }
}

/// The window's cell: nothing while the answer is on its way, a
/// missing reading where the question failed.
pub(crate) fn window_memory(asked: &WindowHeld, words: &dyn Words) -> Option<Memory> {
    match asked {
        None => None,
        Some(None) => Some(Memory::Missing {
            why: words.info_memory_why(None),
        }),
        Some(Some(held)) => Some(of_process(&held.window, words)),
    }
}

/// The service's cell, while the service answers this window: nothing until
/// its status has come, its figure, or the missing reading of a service
/// whose status names none.
#[expect(clippy::cast_precision_loss, reason = "a process's bytes")]
pub(crate) fn service_memory(reported: ServiceHeld, words: &dyn Words) -> Option<Memory> {
    reported.map(|reported| match reported {
        None => Memory::Missing {
            why: words.info_memory_service_unsaid(),
        },
        Some(bytes) => Memory::Figure {
            text: held_said(bytes as f64, words),
        },
    })
}

/// The command line's cell: it runs for the moment of a call.
pub(crate) fn cli_memory(words: &dyn Words) -> Memory {
    Memory::NoProcess {
        because: words.info_memory_cli(),
    }
}

/// The driver's cell, for itself and its modules: they are in the kernel.
pub(crate) fn driver_memory(words: &dyn Words) -> Memory {
    Memory::NoProcess {
        because: words.info_memory_driver(),
    }
}

/// The longest figure the column is held ready for: just under a thousand
/// megabytes (`ROOM_FOR`).
const ROOM_FOR: f64 = 999.9 * MIB;

/// How many characters the figures of the column are given, so that it does
/// not move when a figure gains or loses a digit: the
/// longest it is held ready for, or a longer one that stands in it - the
/// unit counted, as figure and unit are one run of text in the digits' face.
pub(crate) fn memory_room_of(cells: &[Option<&Memory>], words: &dyn Words) -> usize {
    let figures: Vec<String> = cells
        .iter()
        .filter_map(|cell| match cell {
            Some(Memory::Figure { text }) => Some(text.clone()),
            _ => None,
        })
        .collect();
    figure_room_of(&[held_said(ROOM_FOR, words)], &figures)
}

/// What a row's memory adds to its line of the plain text for a bug report:
/// the figure under the column's name, or that it is
/// missing and why; nothing for a row that is no process.
pub(crate) fn memory_reported(memory: Option<&Memory>, words: &dyn Words) -> Option<String> {
    match memory? {
        Memory::Figure { text } => Some(format!("{} {text}", words.info_memory())),
        Memory::Missing { why } => Some(format!(
            "{} {}: {why}",
            words.info_memory(),
            words.value_missing()
        )),
        Memory::NoProcess { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    //! What a row's cell says of the memory held.

    use super::*;
    use crate::words::Speech;

    fn figure_of(bytes: f64, words: &dyn Words) -> Memory {
        Memory::Figure {
            text: held_said(bytes, words),
        }
    }

    #[test]
    fn an_amount_is_written_in_megabytes_of_1024_kilobytes_to_one_place() {
        let de = Speech::default();
        assert_eq!(held_said(7_704_576.0, &*de), "7,3 MiB");
        assert_eq!(held_said(12_083_200.0, &*de), "11,5 MiB");
        assert_eq!(held_said(307_535_872.0, &*de), "293,3 MiB");
        assert_eq!(held_said(8.0 * MIB, &*de), "8,0 MiB");
        assert_eq!(held_said(0.0, &*de), "0,0 MiB");
        // One unit for every row of the column, past a thousand of them.
        assert_eq!(held_said(1536.0 * MIB, &*de), "1.536,0 MiB");
    }

    #[test]
    fn the_column_is_held_to_the_longest_figure_it_is_ready_for() {
        let de = Speech::default();
        assert_eq!(memory_room_of(&[], &*de), 9);
        let (a, b) = (figure_of(7_704_576.0, &*de), figure_of(12_083_200.0, &*de));
        assert_eq!(memory_room_of(&[Some(&a), Some(&b)], &*de), 9);
        // It does not move when a figure gains or loses a digit.
        assert_eq!(held_said(9.9 * MIB, &*de).chars().count(), 7);
        assert_eq!(held_said(10.1 * MIB, &*de).chars().count(), 8);
        let big = figure_of(293.0 * MIB, &*de);
        let below = memory_room_of(&[Some(&figure_of(9.9 * MIB, &*de)), Some(&big)], &*de);
        let above = memory_room_of(&[Some(&figure_of(10.1 * MIB, &*de)), Some(&big)], &*de);
        assert_eq!(above, below);
        // It grows for a longer figure rather than cutting it off.
        assert_eq!(
            memory_room_of(&[Some(&figure_of(1536.0 * MIB, &*de))], &*de),
            "1.536,0 MiB".chars().count()
        );
        // Figures only: a dash and its words are not set in the box.
        let missing = Memory::Missing {
            why: "a sentence far longer than any figure",
        };
        let none = Memory::NoProcess {
            because: "läuft nur bei Aufruf",
        };
        assert_eq!(
            memory_room_of(&[None, Some(&missing), Some(&none)], &*de),
            9
        );
    }

    #[test]
    fn the_service_s_cell() {
        let de = Speech::default();
        assert_eq!(service_memory(None, &*de), None);
        assert_eq!(
            service_memory(Some(Some(12_083_200)), &*de),
            Some(Memory::Figure {
                text: "11,5 MiB".to_owned(),
            })
        );
        assert!(matches!(
            service_memory(Some(None), &*de),
            Some(Memory::Missing { .. })
        ));
        // Nought is a figure, and not the same as none.
        assert_eq!(
            service_memory(Some(Some(0)), &*de),
            Some(Memory::Figure {
                text: "0,0 MiB".to_owned(),
            })
        );
    }

    #[test]
    fn what_a_row_s_memory_adds_to_the_plain_text() {
        let de = Speech::default();
        assert_eq!(
            memory_reported(Some(&figure_of(7_704_576.0, &*de)), &*de).as_deref(),
            Some("Arbeitsspeicher 7,3 MiB")
        );
        assert_eq!(
            memory_reported(
                Some(&Memory::Missing {
                    why: "Windows hat die Zahl nicht herausgegeben."
                }),
                &*de
            )
            .as_deref(),
            Some("Arbeitsspeicher fehlt: Windows hat die Zahl nicht herausgegeben.")
        );
        assert_eq!(
            memory_reported(
                Some(&Memory::NoProcess {
                    because: "im Kernel"
                }),
                &*de
            ),
            None
        );
        assert_eq!(memory_reported(None, &*de), None);
    }

    #[test]
    fn the_page_asks_every_five_seconds() {
        assert!((HELD_EVERY - 5.0).abs() < f64::EPSILON);
    }
}
