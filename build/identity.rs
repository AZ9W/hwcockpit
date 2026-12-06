// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Which build a program is (ADR-0095, ADR-0128).
//
// Not a crate and not a module: this file is `include!`d by the build scripts
// of the three programs - `crates/hwcockpitd/build.rs`,
// `crates/hwcockpit/build.rs` and `crates/hwcockpit-ui/build.rs` - so that the
// service, the command line and the window name their build by the same two
// strings, read the same way at the same moment. Three copies would be three
// places to change, and the page that compares the three (ADR-0128) would
// then compare what three scripts happened to say.
//
// It names what it uses by its full path, and the scripts import none of
// those names: where one of them did, `unused_qualifications` would call the
// full path here needless in that script, which the other two still need.

/// The word for what cannot be named, in both strings.
///
/// Not a guess and not an empty string: the page says the word, and a reader
/// knows the difference between "built from nothing that can be named" and
/// "nobody filled this in". German, because it is shown as it is (ADR-0095).
const UNKNOWN: &str = "unbekannt";

/// What git says to `arguments`, or nothing where there is no git, no
/// checkout, or no answer.
fn git(arguments: &[&str]) -> Option<String> {
    std::process::Command::new("git")
        .args(arguments)
        .output()
        .ok()
        .filter(|done| done.status.success())
        .map(|done| String::from_utf8_lossy(&done.stdout).trim().to_owned())
        .filter(|said| !said.is_empty())
}

/// Which checkout this was built from.
///
/// `git describe --always --dirty`: the tag where there is one, the short
/// commit otherwise, and `-dirty` where the tree was not clean. A build from a
/// tree somebody had edited is a build nobody can reproduce, and a bug report
/// out of it should say so rather than name a commit it does not match.
fn commit() -> String {
    git(&["describe", "--always", "--dirty"]).unwrap_or_else(|| UNKNOWN.to_owned())
}

/// The day of that commit, as `2026-10-11` (ADR-0128).
///
/// The committer's date of `HEAD`, short form. It belongs to the source and
/// not to the moment of building: the same commit gives the same day on every
/// machine and at every rebuild, which is what lets two programs be told
/// older from newer.
///
/// **Not the time of the build.** A build script runs when its inputs change
/// and not otherwise, so a stamp taken here would be the moment of some
/// earlier build and would stay through every one after it - a number that
/// looks like a measurement and is not (ADR-0095). In a tree that is not
/// clean this is the day of a commit the code is newer than; `commit` says
/// `-dirty` then, and whoever shows the two says what that means.
fn committed() -> String {
    git(&["log", "-1", "--format=%cs"]).unwrap_or_else(|| UNKNOWN.to_owned())
}

/// A folder git names in answer to `question` (`--git-dir`,
/// `--git-common-dir`), or nothing where there is no git.
///
/// Git answers relative to where it was asked when it can, and a build
/// script is asked from its package's own folder.
fn git_folder(question: &str) -> Option<std::path::PathBuf> {
    let said = std::path::PathBuf::from(git(&["rev-parse", question])?);
    if said.is_absolute() {
        Some(said)
    } else {
        Some(std::env::current_dir().ok()?.join(said))
    }
}

/// The files that change when another commit is built: `HEAD`, which moves
/// when something else is checked out, the ref of the branch it names, which
/// moves with every commit on that branch, and the index.
///
/// Found through git and not at `../../.git`: in a worktree `.git` is a file
/// naming the real folder, which holds that checkout's `HEAD` and index, while
/// the refs live in the folder every worktree shares - and a commit changes the
/// branch's ref, not `HEAD`.
///
/// A ref that was packed has no file of its own until the next commit on its
/// branch writes one under `refs/heads`, so the folder is watched then, and
/// `packed-refs` with it. Only what exists is named: Cargo runs a script
/// whose watched file is missing at every build. Without git - a source
/// package - nothing is watched, and the two strings say `unbekannt`.
fn watched() -> Vec<std::path::PathBuf> {
    let (Some(own), Some(shared)) = (git_folder("--git-dir"), git_folder("--git-common-dir"))
    else {
        return Vec::new();
    };
    let mut watched = vec![own.join("HEAD"), own.join("index")];
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"]) {
        let loose = shared.join(&branch);
        if loose.is_file() {
            watched.push(loose);
        } else {
            watched.push(shared.join("refs").join("heads"));
            watched.push(shared.join("packed-refs"));
        }
    }
    watched.retain(|path| path.exists());
    watched
}

/// Hands both strings to the program being built, as `HWCOCKPIT_COMMIT` and
/// `HWCOCKPIT_COMMITTED`, and asks Cargo to run the script again when `HEAD`
/// moves or something is committed (`watched`).
///
/// Nothing watches the working tree for `-dirty`, so a build from an edited
/// tree may carry the clean name until something else makes the script run -
/// which is why the page that shows it says what it says and no more.
fn identity() {
    println!("cargo:rerun-if-changed=../../build/identity.rs");
    for path in watched() {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!("cargo:rustc-env=HWCOCKPIT_COMMIT={}", commit());
    println!("cargo:rustc-env=HWCOCKPIT_COMMITTED={}", committed());
}
