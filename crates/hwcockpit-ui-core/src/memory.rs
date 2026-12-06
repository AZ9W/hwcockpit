// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How much memory the window holds (ADR-0137).
//!
//! The info page lists what HardwareCockpit is made of and says beside the parts
//! that are running processes what each holds now - the figure the Windows
//! Task Manager shows for a process, so that anybody can hold the page
//! against it (`hwcockpit_platform::process_memory` says which figure that is
//! and how it is read). The window answers for its own process, asking
//! Windows about itself.
//!
//! The service says its own in its status: it is LocalSystem's process, and
//! Windows refuses this one the question about it.
//!
//! Kept apart from the window so that what is plain - a reading or its
//! reason turned into what the page is handed - can be tested without a
//! window.

use hwcockpit_platform::process_memory::{self, Unread};
use serde::{Deserialize, Serialize};

/// What a program holds, or why that cannot be said.
///
/// One of the two and never both: a figure that cannot be read is missing
/// with its reason, and no other figure stands in for it (ADR-0137).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    /// The private working set in bytes - the Task Manager's "Arbeitsspeicher
    /// (privater Arbeitssatz)".
    pub bytes: Option<u64>,
    /// Why there is no figure, as a language-neutral code the window
    /// translates (NF-012): `unsupported` on a Windows that does not report
    /// the figure, `refused`, `failed`, `gone`.
    pub missing: Option<String>,
}

impl Held {
    fn read(bytes: u64) -> Self {
        Self {
            bytes: Some(bytes),
            missing: None,
        }
    }

    fn missing(code: &str) -> Self {
        Self {
            bytes: None,
            missing: Some(code.to_owned()),
        }
    }
}

/// One reading, as the page is handed it.
fn held(read: Result<u64, Unread>) -> Held {
    match read {
        Ok(bytes) => Held::read(bytes),
        Err(reason) => Held::missing(reason.code()),
    }
}

/// Asks Windows what this window's own process holds now.
///
/// Never fails: the answer is a figure or its reason. What cannot be read is
/// said in the log, once per reason - the page asks every few seconds while
/// it is looked at, and the answer of a Windows that does not report the
/// figure is the same every time.
pub fn own() -> Held {
    let window = held(process_memory::own());
    say(&window, "the window");
    window
}

/// Writes to the log why a figure is missing, the first time each reason is
/// met.
fn say(read: &Held, whose: &'static str) {
    use std::sync::{Mutex, PoisonError};

    /// What has been said already: whose figure, and why it was missing.
    static SAID: Mutex<Vec<(&'static str, String)>> = Mutex::new(Vec::new());

    let Some(reason) = &read.missing else {
        return;
    };
    let mut said = SAID.lock().unwrap_or_else(PoisonError::into_inner);
    if said.iter().any(|(of, why)| *of == whose && why == reason) {
        return;
    }
    said.push((whose, reason.clone()));
    tracing::warn!(reason = %reason, whose, "the memory a program holds could not be read");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reading_is_a_figure_or_its_reason_and_never_both() {
        assert_eq!(
            held(Ok(7_704_576)),
            Held {
                bytes: Some(7_704_576),
                missing: None
            }
        );
        for reason in [
            Unread::Gone,
            Unread::Refused,
            Unread::Unsupported,
            Unread::Failed,
        ] {
            assert_eq!(
                held(Err(reason)),
                Held {
                    bytes: None,
                    missing: Some(reason.code().to_owned())
                }
            );
        }
    }

    #[test]
    #[cfg(windows)]
    fn this_program_names_what_it_holds() {
        let asked = own();
        let bytes = asked
            .bytes
            .expect("Windows 10 22H2 or 11 22H2 with the update of September 2023");
        assert!(bytes > 100 * 1024, "{bytes} bytes");
        assert_eq!(asked.missing, None);
    }

    /// The info page reads these names (`pages/info.rs`).
    #[test]
    fn the_answer_travels_as_the_page_reads_it() {
        let wire = serde_json::to_value(Held::missing("unsupported")).expect("written");
        assert_eq!(
            wire,
            serde_json::json!({ "bytes": null, "missing": "unsupported" })
        );
        let back: Held = serde_json::from_value(wire).expect("read");
        assert_eq!(back, Held::missing("unsupported"));
    }
}
