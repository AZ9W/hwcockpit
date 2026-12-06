// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Builds the message table the event viewer needs (ADR-0030).
//!
//! The service reports a handful of events to the Windows application log.
//! Windows looks up the text for an event identifier in the message table of
//! the file the event source names (`EventMessageFile`). Without one the
//! event viewer puts an error in front of every entry instead of the text.
//!
//! Every message here is `%1`: the text comes from the service and Windows
//! only inserts it. That keeps the table out of the way - nothing in it has
//! to be kept in step with the wording of a log line. The identifiers are
//! what an administrator filters by; `eventlog.rs` maps them to occasions.
//!
//! Built rather than checked in: a binary blob nobody can read has no place
//! in the repository. `mc.exe` is not needed - the format of a message table
//! is a few structures (`MESSAGE_RESOURCE_DATA`, `_BLOCK`, `_ENTRY` in
//! `winnt.h`) - but `rc.exe` from the Windows SDK is, and `embed-resource`
//! finds it. The SDK comes with the build tools this project needs anyway
//! (`docs/05-development/setup.md`).
#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "a build script has nobody to hand an error to: it fails loudly, or the program ships without its message table"
)]

/// Identifiers the table holds: `1` up to this, each of them `%1`.
///
/// More than `eventlog.rs` uses, so that a new occasion needs no new
/// resource - only a line in its table.
///
/// It had come to equal the last one in use (16), so the six occasions of
/// ADR-0105 (17 to 22) would have reached the event viewer without a text.
/// Thirty-two left room again until the occasion of ADR-0248 took the last
/// of it (32); sixty-four leaves room once more. `eventlog.rs` holds the
/// numbers against it in a test (`every_number_has_a_text_in_the_message_table`).
const LAST_ID: u32 = 64;

/// What every identifier says: the text the service passed, and a line end.
const MESSAGE: &str = "%1\r\n";

// Which build this is: `commit`, `committed` and `identity`, shared with the
// command line and the window (ADR-0128).
include!("../../build/identity.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    identity();
    // For the test that holds every occasion's number against the table.
    println!("cargo:rustc-env=HWCOCKPIT_EVENTLOG_LAST_ID={LAST_ID}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // Where the loader looks for the DLLs named in the import table.
    //
    // 0x800 is `LOAD_LIBRARY_SEARCH_SYSTEM32`. These are resolved before `main`
    // runs, so `restrict_dll_search` cannot reach them; only the linker can.
    // Verified with `dumpbin /dependents` on 2026-09-28: every import of this
    // binary is a System32 library - cfgmgr32, hid, iphlpapi, powrprof and the
    // api-ms-win forwarders - so narrowing the search to System32 leaves
    // nothing unfound.
    //
    // The command line has the same in its own `build.rs`: the interface starts
    // it elevated. The window too: its one import outside System32, comctl32,
    // comes out of WinSxS through its manifest, which the flag does not touch
    // (`hwcockpit-ui/build.rs`).
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");

    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let table = out.join("eventlog.bin");
    std::fs::write(&table, message_table(LAST_ID, MESSAGE)).expect("the message table");

    // The resource script points at the table beside it. Type 11 is
    // RT_MESSAGETABLE, name 1 is where Windows looks; the neutral language
    // means the text is found whatever the system is set to.
    let script = out.join("eventlog.rc");
    std::fs::write(
        &script,
        format!(
            "LANGUAGE 0x00, 0x00\n1 11 \"{}\"\n",
            table.display().to_string().replace('\\', "\\\\")
        ),
    )
    .expect("the resource script");

    match embed_resource::compile(&script, embed_resource::NONE) {
        embed_resource::CompilationResult::Ok => {}
        // No resource means the event viewer shows an error in front of every
        // entry - worth failing the build over rather than finding out on a
        // stranger's machine.
        other => panic!("the message table could not be built: {other:?}"),
    }
}

/// A message table holding `1..=last`, each of them `text`.
///
/// The layout is the one `winnt.h` describes: a count of blocks, the blocks,
/// then the entries they point at. One block is enough for a run of
/// identifiers without a gap.
fn message_table(last: u32, text: &str) -> Vec<u8> {
    /// Bytes of `MESSAGE_RESOURCE_DATA` with one block, which is where the
    /// entries start.
    const HEADER: u32 = 4 + 12;

    let entry = entry(text);
    let mut table = Vec::new();
    table.extend_from_slice(&1u32.to_le_bytes()); // NumberOfBlocks
    table.extend_from_slice(&1u32.to_le_bytes()); // LowId
    table.extend_from_slice(&last.to_le_bytes()); // HighId
    table.extend_from_slice(&HEADER.to_le_bytes()); // OffsetToEntries
    for _ in 1..=last {
        table.extend_from_slice(&entry);
    }
    table
}

/// One `MESSAGE_RESOURCE_ENTRY`: its length, the flag that says the text is
/// UTF-16, and the text with its null terminator.
fn entry(text: &str) -> Vec<u8> {
    /// `MESSAGE_RESOURCE_UNICODE`.
    const UNICODE: u16 = 1;

    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let mut bytes = Vec::with_capacity(4 + wide.len() * 2);
    bytes.extend_from_slice(&[0, 0]); // Length, filled in below
    bytes.extend_from_slice(&UNICODE.to_le_bytes());
    for unit in wide {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    // Entries sit on four-byte boundaries, as the message compiler writes
    // them; the padding counts towards the length.
    while bytes.len() % 4 != 0 {
        bytes.push(0);
    }
    let length = u16::try_from(bytes.len()).expect("a message of a few bytes");
    bytes[..2].copy_from_slice(&length.to_le_bytes());
    bytes
}
