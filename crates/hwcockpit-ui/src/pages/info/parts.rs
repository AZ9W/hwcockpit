// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The list of builds on the info page, its verdict and its plain text
//! (ADR-0128, ADR-0095).
//!
//! HardwareCockpit is three programs meant to be one build, a protocol both ends
//! have to agree on, and a driver whose modules are the one claim nobody can
//! check from outside. This works out what each row of the list says, from
//! what the window holds:
//!
//! - **the window's own build**, as `Control::window_build` answers it;
//! - **the service's**, from `system.info` - and only while the service is
//!   there to say it: the model keeps the last `system.info` across an
//!   outage, and a list that names builds for a bug report must not name one
//!   from before the outage as if it were running;
//! - **the command line's**, which the window asks (`service::command_line_build`);
//! - **the protocol**, agreed when the window connects (ADR-0086), a refusal
//!   for it being the connection's `problem`;
//! - **the driver and its modules** (`modules_of` in `facts.rs`);
//! - **the configuration's schema**.
//!
//! Three things are made of the rows, so that they cannot disagree: the list
//! (`table.rs`), the verdict in the head band ([`verdict_of`]) and the block
//! "Für Fehlerbericht kopieren" puts on the clipboard ([`report_of`]). What a
//! row holds in memory hangs on it (`held.rs`) and takes no part in the
//! verdict: a figure is a reading, not a finding.

use hwcockpit_ipc::SystemInfo;

use super::facts::{Provenance, modules_of, versions_of};
use super::held::{
    Memory, ServiceHeld, WindowHeld, cli_memory, driver_memory, memory_reported, service_memory,
    window_memory,
};
use crate::bridge::FailureCode;
use crate::builds::{Compared, Named, compare, day_of, dirty, unnamed};
use crate::service::ProgramBuild;
use crate::words::Words;

/// What the window holds when the list is drawn (`Known`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Known<'a> {
    /// Whether something answers this window.
    pub(crate) connected: bool,
    /// Why not - a refusal for the protocol is read here.
    pub(crate) problem: Option<FailureCode>,
    /// The last `system.info`; read only while connected.
    pub(crate) info: Option<&'a SystemInfo>,
    /// The window's own build, once it has been answered.
    pub(crate) mine: Option<&'a ProgramBuild>,
    /// The command line's build, as far as it has been answered.
    pub(crate) cli: &'a CliBuild,
    /// The schema version of the configuration the window holds.
    pub(crate) schema: Option<u32>,
    /// The last answer about what the window holds (ADR-0137).
    pub(crate) held: &'a WindowHeld,
    /// What the service's status says it holds; read only while connected.
    pub(crate) service_held: ServiceHeld,
}

/// What the command line beside the window said of its build (`cli` of
/// `Known`): nothing yet, no build - it is missing or too old to be asked
/// -, or its build.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum CliBuild {
    #[default]
    Asking,
    Unnamed,
    Named(ProgramBuild),
}

/// How a row is marked: a tick, the mark of caution, or neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Good,
    Warn,
    Plain,
}

/// What a row counts as in the verdict (`Standing`): it fits the window, it
/// is known not to, it cannot be said, or its answer is on its way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    Same,
    Apart,
    Unknown,
    Pending,
}

/// One row of the list (`Part`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Part {
    /// What tells the rows apart.
    pub(crate) key: String,
    /// What the row is about.
    pub(crate) name: String,
    /// Whether it belongs under the row before it: a module of the driver.
    pub(crate) sub: bool,
    /// A program's version, commit and that commit's day, each where known.
    pub(crate) version: Option<String>,
    pub(crate) commit: Option<String>,
    pub(crate) day: Option<String>,
    /// What stands in place of those three where the row is not a
    /// program's: a version, a release.
    pub(crate) across: Option<String>,
    /// Why the row names nothing, in this window's words - a reason and not
    /// a reading, set apart from `across` (ADR-0026).
    pub(crate) absent: Option<&'static str>,
    /// The last column: how the row stands, in a few words.
    pub(crate) note: Option<&'static str>,
    pub(crate) tone: Tone,
    /// The sentence with the reason, for the mark beside the note.
    pub(crate) why: Option<String>,
    /// What is recorded and not judged: a replacement's file and digest.
    pub(crate) records: Vec<String>,
    /// How much memory the row holds, or why it has no figure.
    pub(crate) memory: Option<Memory>,
    pub(crate) standing: Option<Standing>,
    /// Whether the window's own row already says why this one cannot be
    /// compared, so the verdict does not say it a second time.
    pub(crate) covered: bool,
}

/// The verdict in the head band: a few words, and what they are about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Verdict {
    pub(crate) tone: Tone,
    pub(crate) head: &'static str,
    /// One line per row that does not fit, or the one sentence that all do.
    pub(crate) more: Vec<String>,
}

/// How a SHA-256 digest is introduced in the plain text; a name, not a word.
const DIGEST: &str = "SHA-256";

/// A row with nothing in it but its key and name.
fn row(key: &str, name: &str) -> Part {
    Part {
        key: key.to_owned(),
        name: name.to_owned(),
        sub: false,
        version: None,
        commit: None,
        day: None,
        across: None,
        absent: None,
        note: None,
        tone: Tone::Plain,
        why: None,
        records: Vec::new(),
        memory: None,
        standing: None,
        covered: false,
    }
}

/// A commit's day in the reader's form, where it has one.
fn day_said(committed: &str, words: &dyn Words) -> Option<String> {
    day_of(committed).map(|(year, month, day)| words.calendar_date(year, month, day))
}

/// Whether a build's commit does not name it (`unnameable`).
fn unnameable(build: &ProgramBuild) -> bool {
    dirty(&build.commit) || unnamed(&build.commit)
}

/// A build by name, as the sentences of `build_compared` cite the window's.
fn named(build: &ProgramBuild, words: &dyn Words) -> String {
    words.build_named(
        &build.version,
        &build.commit,
        day_said(&build.committed, words).as_deref(),
    )
}

/// The row of a program that named its build, held against the window's
/// (`compared`): older or newer is a finding; everything that cannot be said
/// is said plainly, with the sentence that gives the reason behind it.
fn compared(
    base: Part,
    theirs: &ProgramBuild,
    mine: Option<&ProgramBuild>,
    words: &dyn Words,
) -> Part {
    let told = Part {
        version: Some(theirs.version.clone()),
        commit: Some(theirs.commit.clone()),
        day: day_said(&theirs.committed, words),
        ..base
    };
    let Some(mine) = mine else {
        return Part {
            standing: Some(Standing::Pending),
            ..told
        };
    };
    let stands = compare(
        Some(Named {
            commit: &theirs.commit,
            committed: &theirs.committed,
        }),
        Some(Named {
            commit: &mine.commit,
            committed: &mine.committed,
        }),
    );
    let unknown = matches!(stands, Compared::Unknown(_));
    Part {
        note: Some(words.info_compared(stands)),
        tone: match stands {
            Compared::Same => Tone::Good,
            Compared::Unknown(_) => Tone::Plain,
            Compared::Older | Compared::Newer => Tone::Warn,
        },
        why: (stands != Compared::Same).then(|| words.build_compared(stands, &named(mine, words))),
        standing: Some(match stands {
            Compared::Same => Standing::Same,
            Compared::Unknown(_) => Standing::Unknown,
            Compared::Older | Compared::Newer => Standing::Apart,
        }),
        covered: unknown && unnameable(mine),
        ..told
    }
}

/// The window's own row: what it holds is asked on its own and
/// stands whatever the build says.
fn window_row(mine: Option<&ProgramBuild>, held: &WindowHeld, words: &dyn Words) -> Part {
    let base = Part {
        memory: window_memory(held, words),
        ..row("window", words.info_window())
    };
    let Some(mine) = mine else {
        return Part {
            standing: Some(Standing::Pending),
            ..base
        };
    };
    let told = Part {
        version: Some(mine.version.clone()),
        commit: Some(mine.commit.clone()),
        day: day_said(&mine.committed, words),
        ..base
    };
    // An edited tree was named and cannot be reproduced; no checkout means
    // the name is missing - two different statements.
    let note = if dirty(&mine.commit) {
        Some(words.info_window_dirty())
    } else if unnamed(&mine.commit) {
        Some(words.info_window_unnamed())
    } else {
        None
    };
    Part {
        note,
        standing: Some(if note.is_some() {
            Standing::Unknown
        } else {
            Standing::Same
        }),
        ..told
    }
}

/// The service's row: its version and, where it names one, its build.
fn service_row(known: &Known<'_>, said: Option<&SystemInfo>, words: &dyn Words) -> Part {
    let gone = row("service", words.info_service());
    if !known.connected {
        // "nicht verbunden" covers the memory too: the status from before
        // the outage is not a reading of now.
        return Part {
            absent: Some(words.info_not_connected()),
            standing: Some(Standing::Unknown),
            ..gone
        };
    }
    let base = Part {
        memory: service_memory(known.service_held, words),
        ..gone
    };
    let Some(said) = said else {
        return Part {
            standing: Some(Standing::Pending),
            ..base
        };
    };
    let Some(build) = &said.build else {
        // From before it could name its build: its version is all there is,
        // and that it is older is likely and is not what it said.
        return Part {
            version: Some(said.service.clone()),
            note: Some(words.info_build_unsaid()),
            why: Some(words.service_build_unsaid().to_owned()),
            standing: Some(Standing::Unknown),
            ..base
        };
    };
    let theirs = ProgramBuild {
        version: said.service.clone(),
        commit: build.commit.clone(),
        committed: build.committed.clone(),
    };
    compared(base, &theirs, known.mine, words)
}

/// The command line's row: no running process whatever its build
/// is, which it says once behind the dash.
fn cli_row(known: &Known<'_>, words: &dyn Words) -> Part {
    let base = Part {
        memory: Some(cli_memory(words)),
        ..row("cli", words.info_cli())
    };
    match known.cli {
        CliBuild::Asking => Part {
            standing: Some(Standing::Pending),
            ..base
        },
        CliBuild::Unnamed => Part {
            note: Some(words.info_build_unsaid()),
            why: Some(words.info_cli_unsaid_why().to_owned()),
            standing: Some(Standing::Unknown),
            ..base
        },
        CliBuild::Named(cli) => compared(base, cli, known.mine, words),
    }
}

/// The protocol's row: the number both ends agreed on, only
/// while they are connected; where the service was refused for speaking
/// another version, that is said, with no number.
fn protocol_row(known: &Known<'_>, said: Option<&SystemInfo>, words: &dyn Words) -> Part {
    let base = row("protocol", words.info_protocol());
    if known.connected {
        return match said {
            None => base,
            Some(said) => Part {
                across: Some(said.protocol.to_string()),
                note: Some(words.info_protocol_same()),
                tone: Tone::Good,
                standing: Some(Standing::Same),
                ..base
            },
        };
    }
    if known.problem == Some(FailureCode::ProtocolMismatch) {
        return Part {
            note: Some(words.info_protocol_apart()),
            tone: Tone::Warn,
            why: Some(words.problem(Some("protocol_mismatch"))),
            standing: Some(Standing::Apart),
            ..base
        };
    }
    Part {
        absent: Some(words.info_not_connected()),
        ..base
    }
}

/// The driver's row and one row for each module it runs: an
/// embedded module carries the tick of its check, a replacement none - not
/// a fault - with its file and digest recorded beside it.
fn driver_rows(known: &Known<'_>, said: Option<&SystemInfo>, words: &dyn Words) -> Vec<Part> {
    let base = row("driver", words.info_driver_row());
    if !known.connected {
        return vec![Part {
            absent: Some(words.info_not_connected()),
            ..base
        }];
    }
    let Some(said) = said else {
        return vec![base];
    };
    let library = said
        .driver
        .version
        .as_ref()
        .map(|version| format!("{} {version}", words.info_library()));
    if !said.driver.usable {
        return vec![Part {
            across: library,
            note: Some(words.info_driver_unusable()),
            tone: Tone::Warn,
            ..base
        }];
    }
    // A driver the service reaches is loaded, and what is loaded is in the
    // kernel: said once here, for the driver and the modules under it.
    let mut rows = vec![Part {
        across: library,
        note: Some(words.info_driver_usable()),
        tone: Tone::Good,
        memory: Some(driver_memory(words)),
        ..base
    }];
    for module in modules_of(Some(said)) {
        let embedded = module.provenance == Provenance::Embedded;
        rows.push(Part {
            sub: true,
            across: Some(module.release.clone()),
            note: Some(if embedded {
                words.info_embedded()
            } else {
                words.info_replaced()
            }),
            tone: if embedded { Tone::Good } else { Tone::Plain },
            why: (!embedded).then(|| words.info_replaced_why().to_owned()),
            records: module
                .file
                .iter()
                .cloned()
                .chain(
                    module
                        .sha256
                        .iter()
                        .map(|digest| format!("{DIGEST} {digest}")),
                )
                .collect(),
            ..row(
                &format!("module:{}", module.name),
                &words.info_module(&module.name),
            )
        });
    }
    rows
}

/// Every row of the list, in its order: the three programs, the
/// protocol, the driver with its modules, then what else the window names.
pub(crate) fn parts_of(known: &Known<'_>, words: &dyn Words) -> Vec<Part> {
    let said = known.info.filter(|_| known.connected);
    let mut parts = vec![
        window_row(known.mine, known.held, words),
        service_row(known, said, words),
        cli_row(known, words),
        protocol_row(known, said, words),
    ];
    parts.extend(driver_rows(known, said, words));
    if let Some(schema) = known.schema.filter(|_| known.connected) {
        parts.push(Part {
            across: Some(schema.to_string()),
            ..row("schema", words.info_schema())
        });
    }
    parts
}

/// The sentences under the list, in their order: that the
/// window's commit does not name its build - one sentence or the other -,
/// that window and service are different versions, that the service cannot
/// reach the driver; then which figure the memory is, and the one statement
/// that stands whatever the machine says.
pub(crate) fn foot_of(known: &Known<'_>, words: &dyn Words) -> Vec<&'static str> {
    let said = known.info.filter(|_| known.connected);
    let mut foot = Vec::new();
    if let Some(mine) = known.mine {
        if dirty(&mine.commit) {
            foot.push(words.info_dirty());
        } else if unnamed(&mine.commit) {
            foot.push(words.info_no_commit());
        }
        if versions_of(&mine.version, said).is_some_and(|versions| !versions.matched) {
            foot.push(words.info_apart());
        }
    }
    if said.is_some_and(|said| !said.driver.usable) {
        foot.push(words.info_driver_none());
    }
    foot.push(words.info_memory_lede());
    foot.push(words.info_driver_lede());
    foot
}

/// A row's name with what it says: "Dienst: älter als das Fenster".
fn line_of(part: &Part) -> String {
    format!(
        "{}: {}",
        part.name,
        part.note.or(part.absent).unwrap_or_default()
    )
}

/// The verdict on the builds, or nothing while an answer is still on its way:
/// "Alles passt zusammen" only where every row that takes
/// part fits; one known to be apart makes it a finding; otherwise what
/// cannot be said. Either way the rows it is about are listed.
pub(crate) fn verdict_of(parts: &[Part], words: &dyn Words) -> Option<Verdict> {
    let judged: Vec<&Part> = parts
        .iter()
        .filter(|part| part.standing.is_some())
        .collect();
    if judged
        .iter()
        .any(|part| part.standing == Some(Standing::Pending))
    {
        return None;
    }
    let off: Vec<&&Part> = judged
        .iter()
        .filter(|part| part.standing != Some(Standing::Same) && !part.covered)
        .collect();
    if off.is_empty() {
        return Some(Verdict {
            tone: Tone::Good,
            head: words.info_verdict_good(),
            more: vec![words.info_verdict_good_why().to_owned()],
        });
    }
    let apart = judged
        .iter()
        .any(|part| part.standing == Some(Standing::Apart));
    Some(Verdict {
        tone: if apart { Tone::Warn } else { Tone::Plain },
        head: if apart {
            words.info_verdict_apart()
        } else {
            words.info_verdict_unknown()
        },
        more: off.iter().map(|part| line_of(part)).collect(),
    })
}

/// The list as plain text, for a bug report: the program's
/// name, then one row to a line, in the window's language and unpadded; what
/// a row holds in memory at the end of its line; a row with nothing to say
/// yet left out.
pub(crate) fn report_of(parts: &[Part], words: &dyn Words) -> String {
    let mut lines = vec!["HardwareCockpit".to_owned()];
    for part in parts {
        let value = part
            .across
            .clone()
            .or_else(|| part.absent.map(str::to_owned))
            .or_else(|| {
                part.version.as_ref().map(|version| match &part.commit {
                    None => version.clone(),
                    Some(commit) => words.build_named(version, commit, part.day.as_deref()),
                })
            });
        let told: Vec<String> = value
            .into_iter()
            .chain(part.note.map(str::to_owned))
            .collect();
        if told.is_empty() {
            // A figure alone does not make a line.
            continue;
        }
        let said: Vec<String> = std::iter::once(told.join(" – "))
            .chain(memory_reported(part.memory.as_ref(), words))
            .collect();
        let line = std::iter::once(format!("{}: {}", part.name, said.join(" – ")))
            .chain(part.records.iter().cloned())
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(line);
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests;
