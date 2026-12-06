// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The files the command line writes on request: an exported configuration,
//! a report, a history table.
//!
//! Written whole or not at all. Until then
//! each was a `std::fs::write` straight onto the name asked for, and a write
//! cut off halfway - the disk full, the power gone, Ctrl+C - left half a file
//! under that name, over whatever was there before: an earlier export a
//! person meant to import again, say.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Writes `contents` beside `file`, flushed to the disk, and moves it into
/// its place, replacing what is there - as the window stores its preferences
/// (`replace` in `crates/hwcockpit-ui/src/preferences.rs`).
///
/// Where a step fails the file beside is removed again and `file` is as it
/// was.
///
/// # Errors
///
/// What the file system says to creating, writing, flushing or moving the
/// file beside; [`std::io::ErrorKind::InvalidInput`] for a path that names
/// no file, such as `..`.
pub(crate) fn write_whole(file: &Path, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    write_whole_with(file, |out| out.write_all(contents.as_ref()))
}

/// What [`write_whole`] does, with what goes into the file as `content`: a
/// test can cut the write off halfway.
fn write_whole_with(
    file: &Path,
    content: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let fresh = beside(file)?;
    let written = write_flushed(&fresh, content).and_then(|()| {
        hwcockpit_platform::folder::replace_through(&fresh, file).map_err(std::io::Error::other)
    });
    if written.is_err() {
        // Nothing to say if this fails as well: the error that counts is the
        // one above, and a file called `….new` is no harm.
        let _ = std::fs::remove_file(&fresh);
    }
    written
}

/// Where the new content is written first: the same folder, so that the
/// move is a rename on one volume, and the whole name with `.new` after it,
/// so that a file without an extension has one of its own.
fn beside(file: &Path) -> std::io::Result<PathBuf> {
    let Some(name) = file.file_name() else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the path names no file",
        ));
    };
    let mut fresh = name.to_os_string();
    fresh.push(".new");
    Ok(file.with_file_name(fresh))
}

/// Creates `path`, has `content` write to it and waits until the disk has
/// what it wrote: a move of a file whose bytes have not arrived can leave
/// the name over nothing after a power cut.
fn write_flushed(
    path: &Path,
    content: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let mut out = std::fs::File::create(path)?;
    content(&mut out)?;
    out.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of the test's own, removed when it ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!(
                "hwcockpit-files-test-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).expect("folder");
            Self(folder)
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(&self.0)
                .expect("listed")
                .map(|entry| {
                    entry
                        .expect("entry")
                        .file_name()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The file is there with all of the new content, replacing the old -
    /// a longer one included, so nothing of it is left at the end - and
    /// nothing is left beside it.
    #[test]
    fn a_file_is_written_whole_and_replaces_what_was_there() {
        let scratch = Scratch::new("whole");
        let file = scratch.0.join("export.json");
        std::fs::write(&file, "an earlier export that was longer").expect("written");

        write_whole(&file, "{}").expect("written");

        assert_eq!(std::fs::read_to_string(&file).expect("read"), "{}");
        assert_eq!(scratch.names(), ["export.json"]);
    }

    /// A write cut off halfway leaves the earlier file as it was - not half
    /// of the new one under its name - and nothing beside it.
    #[test]
    fn a_write_cut_off_halfway_leaves_the_earlier_file() {
        let scratch = Scratch::new("cut");
        let file = scratch.0.join("export.json");
        std::fs::write(&file, "an earlier export").expect("written");

        let cut = write_whole_with(&file, |out| {
            out.write_all(b"{\"half")?;
            Err(std::io::Error::other("cut off"))
        });

        assert!(cut.is_err());
        assert_eq!(
            std::fs::read_to_string(&file).expect("read"),
            "an earlier export"
        );
        assert_eq!(scratch.names(), ["export.json"]);
    }

    /// A move that cannot happen - the name is a folder's - leaves the
    /// folder as it was and nothing beside it.
    #[test]
    fn a_write_that_fails_leaves_what_was_there_and_nothing_beside_it() {
        let scratch = Scratch::new("failed");
        let taken = scratch.0.join("report.txt");
        std::fs::create_dir(&taken).expect("a folder under the name");

        assert!(write_whole(&taken, "report").is_err());

        assert!(taken.is_dir());
        assert_eq!(scratch.names(), ["report.txt"]);
    }

    /// A file without an extension is written beside under a name of its
    /// own, and a path that names no file is refused before anything is
    /// written.
    #[test]
    fn the_file_beside_has_the_whole_name_and_a_path_without_one_is_refused() {
        assert_eq!(
            beside(Path::new("verlauf")).expect("a name"),
            Path::new("verlauf.new")
        );
        assert_eq!(
            beside(Path::new("a.b.csv")).expect("a name"),
            Path::new("a.b.csv.new")
        );
        assert_eq!(
            beside(Path::new("..")).map_err(|error| error.kind()),
            Err(std::io::ErrorKind::InvalidInput)
        );
    }
}
