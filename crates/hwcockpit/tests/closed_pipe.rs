// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The command line and an output it cannot write.
//!
//! `hwcockpit config | more`, then `q`: the pager closes its end, and the next
//! line has nowhere to go. That is the reader having had enough, and the
//! program ends quietly with [`OK`]. It used to panic on `println!`.
//!
//! Anything else that stops a line from being written is not that, and ends
//! with [`FAILED`]: a redirection to a full disk has not delivered the output,
//! and saying 0 there would claim it had.
//!
//! # What these two tests can and cannot promise
//!
//! The second one can be forced and is: a handle this process may not write
//! fails on every attempt, on every machine, every time.
//!
//! The first one cannot. Closing the read end races the child's first write,
//! and `hwcockpit help` is short enough to fit in a pipe's buffer whole - so on
//! a run where the child got there first, nothing failed and the test proved
//! nothing while passing. That is a test that is silent about its own reach,
//! which is why it is not the only one here. The decision it is about -
//! which failures are a reader leaving and which are not - is checked without
//! any of this timing in `main.rs` (`a_departed_reader_reads_as_a_broken_pipe`).
//!
//! It is kept all the same, because it is the only one that runs the whole
//! thing: a process, a real pipe, and whatever the standard library does
//! between `writeln!` and the handle.

use std::process::{Command, Stdio};

use hwcockpit_ipc::exit_code::{FAILED, OK};

/// Which file was run, named and kept, for a failure to work from.
///
/// **It is a different binary, and that is measured** (2026-10-04). Both of
/// these failed inside a full `cargo test --workspace` and passed alone a
/// minute later - the second one too, although nothing in it waits for
/// anything. The child's stderr said it had panicked printing to stdout, which
/// the command line cannot do: it writes through `line`, and
/// `clippy::print_stdout` is denied for the crate.
///
/// Then this function was added and the next failure said what it had run:
/// 2 133 504 bytes, where `cargo build -p hwcockpit` makes 3 163 136 and
/// `cargo test --workspace --no-run` makes 3 245 568. That binary was caught
/// before it was overwritten and put to the test on its own: twenty runs out
/// of twenty panicked. It printed the usage, so it was the command line and
/// not some harness - the same program, a different build, and only one of
/// them is wrong.
///
/// **What writes it there is still unknown.** The obvious guess was a build
/// without `+crt-static`, since a `RUSTFLAGS` displaces what
/// `.cargo/config.toml` sets and that would explain a smaller file; it was
/// tried and it does not - that build is larger and behaves. By then the
/// evidence had been overwritten twice.
///
/// So the copy. A failure now leaves the binary beside the temporary files
/// under a name of its own, and the next one can be taken apart instead of
/// remembered. Only on a failure: this is called from the assertions, and an
/// assertion formats its message only when it fails.
fn ran() -> String {
    let path = env!("CARGO_BIN_EXE_hwcockpit");
    let about = match std::fs::metadata(path) {
        Ok(about) => format!(
            "{} Bytes, geändert {:?}",
            about.len(),
            about.modified().ok()
        ),
        Err(error) => return format!("{path} (nicht lesbar: {error})"),
    };
    let kept = std::env::temp_dir().join(format!(
        "hwcockpit-beweis-{}-{:?}.exe",
        std::process::id(),
        std::thread::current().id()
    ));
    match std::fs::copy(path, &kept) {
        Ok(_) => format!("{path} ({about}), kopiert nach {}", kept.display()),
        Err(error) => format!("{path} ({about}), nicht zu kopieren: {error}"),
    }
}

#[test]
fn a_reader_that_leaves_ends_the_program_quietly() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_hwcockpit"))
        .arg("help")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the command line starts");
    // Closed before it has written anything, as often as not; when it has
    // already written all of it into the pipe, there is nothing to fail and
    // the answer is the same. See the note at the head of this file.
    drop(child.stdout.take());

    let ended = child.wait_with_output().expect("it ends");
    let said = String::from_utf8_lossy(&ended.stderr);
    assert!(!said.contains("panicked"), "{}\n{said}", ran());
    assert_eq!(ended.status.code(), Some(OK), "{}\n{said}", ran());
}

#[test]
fn an_output_it_may_not_write_ends_with_a_code_and_not_a_panic() {
    // A handle opened for reading is one every write fails on, which is what
    // makes this the half of the decision that can be put to the test: there
    // is no race to lose and no buffer to fit into.
    let file = std::env::temp_dir().join(format!(
        "hwcockpit-unwritable-{}-{:?}.txt",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::write(&file, b"").expect("a file to point the output at");
    let unwritable = std::fs::File::open(&file).expect("it opens for reading");

    let ended = Command::new(env!("CARGO_BIN_EXE_hwcockpit"))
        .arg("help")
        .stdout(Stdio::from(unwritable))
        .stderr(Stdio::piped())
        .output()
        .expect("it ends");
    let _ = std::fs::remove_file(&file);

    let said = String::from_utf8_lossy(&ended.stderr);
    assert!(!said.contains("panicked"), "{}\n{said}", ran());
    assert_eq!(
        ended.status.code(),
        Some(FAILED),
        "an output that cannot be written is not a reader with enough: {}\n{said}",
        ran()
    );
}
