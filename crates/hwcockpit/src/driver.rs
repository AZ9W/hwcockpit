// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit driver install` - installs the PawnIO package this installation
//! carries, and restarts the service so that it finds it (ADR-0013, F-046).
//!
//! The window's button "Treiber installieren" or "Treiber erneuern" runs this
//! elevated, with one UAC prompt for both halves; from a console it takes
//! administrator rights like `service`, and does not elevate itself.
//!
//! The package is the one the installer put beside this program
//! (`PawnIO_setup.exe` in the installation's folder, `installer.nsi`), started the
//! way the installer starts it: `-install -silent`. Nothing is downloaded.
//!
//! # Only the package this build was made with
//!
//! The setup runs with administrator rights, and the folder it lies in was
//! all that vouched for it. Now its SHA-256 is compared first with the one
//! `crates/hwcockpit-ui/vendor/pawnio.txt` pins - read in when this program
//! is compiled, the same line `scripts/build-installer.ps1` holds the packed
//! file to - and a file that differs is not started (AGENTS.md, rule 4); the command then ends with
//! [`SETUP_ALTERED`], which the window says in words of its own (decided on
//! 2026-11-14). From the check until the setup has ended the
//! file is held open sharing nothing but reading, so the file checked is the
//! file started, as with PawnIOLib (ADR-0234).

use std::path::{Path, PathBuf};
use std::process::Command;

use hwcockpit_ipc::exit_code::{REBOOT, SETUP_ALTERED};

use crate::service;
use crate::words::speech;
use crate::{FAILED, MISUSE};

/// The package's file name, as the installer lays it down.
const SETUP: &str = "PawnIO_setup.exe";

/// The record of the PawnIO package this build carries (ADR-0013): its
/// version, its digest and where it came from, a line each.
const RECORD: &str = include_str!("../../hwcockpit-ui/vendor/pawnio.txt");

/// `FILE_SHARE_READ`: others may read the held setup - Windows, to start
/// it - and nobody may write, rename or delete it.
const SHARE_READ: u32 = 0x1;

/// What the package's setup returns when Windows has to be restarted before
/// the driver it replaced is gone (`ERROR_SUCCESS_REBOOT_REQUIRED`); the
/// installer reads the same code (`InstallDriver` in `installer.nsi`).
const REBOOT_REQUIRED: i32 = 3010;

/// What Windows answers when a program that asks for administrator rights is
/// started from one that has none (`ERROR_ELEVATION_REQUIRED`).
const ELEVATION_REQUIRED: i32 = 740;

/// What was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Install the package carried, and restart the service.
    Install,
}

/// Reads `driver install`.
pub(crate) fn parse(arguments: &[String]) -> Result<Asked, String> {
    match arguments {
        [verb] if verb == "install" => Ok(Asked::Install),
        [other] => Err(speech().unknown_subcommand(other, &["install"])),
        [] => Err(speech().what_of_driver().to_owned()),
        [_, extra, ..] => Err(speech().extra_argument(extra)),
    }
}

/// Installs, restarts, and says how it went. Returns the exit code.
pub(crate) fn run(asked: Asked) -> i32 {
    match asked {
        Asked::Install => install(&carried()),
    }
}

/// Where the installer put the package: beside this program.
///
/// Where Windows cannot say where this program is, nowhere - not the bare
/// name, which would be looked for in the working folder and started there
/// (CWE-427). `install` then says it is
/// missing.
fn carried() -> PathBuf {
    std::env::current_exe().map_or_else(|_| PathBuf::new(), |program| program.with_file_name(SETUP))
}

fn install(setup: &Path) -> i32 {
    install_with(setup, RECORD, |setup| {
        Command::new(setup).args(["-install", "-silent"]).status()
    })
}

/// What [`install`] does, with the record the setup is held to and the way
/// it is started as parameters: a test starts nothing.
fn install_with(
    setup: &Path,
    record: &str,
    start: impl FnOnce(&Path) -> std::io::Result<std::process::ExitStatus>,
) -> i32 {
    let words = speech();
    if !setup.is_file() {
        eprintln!("{}", words.driver_setup_missing(setup));
        return FAILED;
    }
    // Held until the setup has ended: dropped at the end of this function.
    let mut held = match hold(setup) {
        Ok(held) => held,
        Err(problem) => {
            eprintln!("{}", words.driver_setup_not_started(&problem));
            return FAILED;
        }
    };
    let found = match digest_of(&mut held) {
        Ok(found) => found,
        Err(problem) => {
            eprintln!("{}", words.driver_setup_not_started(&problem));
            return FAILED;
        }
    };
    if !is_pinned(&found, record) {
        // In the log as well: a run the window started elevated has an
        // error output nobody sees.
        tracing::warn!(
            found,
            pinned = pinned(record).as_deref().unwrap_or("none"),
            "the driver's setup is not the one this build carries and was not started"
        );
        eprintln!("{}", words.driver_setup_altered(setup));
        // A code of its own, which the window says in words of its own
        // (decided on 2026-11-14).
        return SETUP_ALTERED;
    }

    say!("{}", words.driver_installing());
    let code = match start(setup) {
        Ok(status) => status.code(),
        Err(problem) if problem.raw_os_error() == Some(ELEVATION_REQUIRED) => {
            eprintln!("{}", words.needs_administrator());
            eprintln!("{}", words.as_administrator("hwcockpit driver install"));
            return FAILED;
        }
        Err(problem) => {
            eprintln!("{}", words.driver_setup_not_started(&problem));
            return FAILED;
        }
    };

    match code {
        Some(0) => {
            say!("{}", words.driver_installed());
            service::run(service::Asked::Restart)
        }
        Some(REBOOT_REQUIRED) => {
            say!("{}", words.driver_needs_reboot());
            REBOOT
        }
        Some(other) => {
            eprintln!("{}", words.driver_failed(other));
            FAILED
        }
        None => {
            eprintln!("{}", words.driver_no_code());
            FAILED
        }
    }
}

/// Opens the setup for reading, sharing nothing but reading: from here on
/// it can be neither written, renamed nor deleted while the handle is open,
/// and Windows can still read it to start it.
fn hold(setup: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt as _;

    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(SHARE_READ)
        .open(setup)
}

/// The SHA-256 `record` pins, as lower case hex; nothing where it has no
/// line `sha256=` with 64 hex digits - and then no setup is the one pinned.
fn pinned(record: &str) -> Option<String> {
    record
        .lines()
        .find_map(|line| line.trim().strip_prefix("sha256="))
        .map(|digest| digest.trim().to_ascii_lowercase())
        .filter(|digest| digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// The SHA-256 of everything `reader` holds, as lower case hex.
fn digest_of(mut reader: impl std::io::Read) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;

    let mut hasher = Sha256::new();
    std::io::copy(&mut reader, &mut hasher)?;
    Ok(hasher
        .finalize()
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        }))
}

/// Whether `found`, a digest from [`digest_of`], is the one `record` pins.
fn is_pinned(found: &str, record: &str) -> bool {
    pinned(record).is_some_and(|pinned| pinned == found)
}

/// For `main`'s dispatch: parse and run, or say what was not understood.
pub(crate) fn command(arguments: &[String]) -> i32 {
    match parse(arguments) {
        Ok(asked) => run(asked),
        Err(sentence) => {
            eprintln!("{sentence}");
            MISUSE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn only_install_is_understood() {
        assert_eq!(parse(&words(&["install"])), Ok(Asked::Install));
        assert!(parse(&words(&[])).is_err());
        assert!(parse(&words(&["remove"])).is_err());
        assert!(parse(&words(&["install", "now"])).is_err());
    }

    #[test]
    fn a_missing_package_fails_and_starts_nothing() {
        let nowhere = std::env::temp_dir()
            .join("hwcockpit-no-such-dir")
            .join(SETUP);
        assert_eq!(install(&nowhere), FAILED);
    }

    /// The SHA-256 of `abc` (FIPS 180-2, appendix B.1).
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    /// The record this build carries pins a digest: without one no setup
    /// would ever be started.
    #[test]
    fn the_record_this_build_carries_pins_a_digest() {
        assert!(pinned(RECORD).is_some(), "{RECORD}");
    }

    /// What the record pins is started, whatever the case of its hex
    /// digits; anything else is not, and neither is anything where the
    /// record pins nothing.
    #[test]
    fn only_the_pinned_setup_is_the_one_pinned() {
        let record = format!("version=2.2.0.0\nsha256={ABC}\n");
        let abc = digest_of(&b"abc"[..]).expect("read");
        let abd = digest_of(&b"abd"[..]).expect("read");
        assert_eq!(abc, ABC);
        assert!(is_pinned(&abc, &record));
        assert!(is_pinned(
            &abc,
            &record.to_ascii_uppercase().replace("SHA256=", "sha256=")
        ));
        assert!(!is_pinned(&abd, &record));
        assert!(!is_pinned(&abc, "version=2.2.0.0\n"));
        assert!(!is_pinned(&abc, "sha256=ba7816bf\n"));
    }

    /// A setup that is not the one pinned is not started and ends the
    /// command with a code of its own (decided on 2026-11-14); the one
    /// pinned is started, and its answer read - 3010, so that no service is
    /// restarted by a test.
    #[test]
    fn a_setup_that_is_not_the_pinned_one_is_not_started() {
        use std::os::windows::process::ExitStatusExt as _;

        let folder =
            std::env::temp_dir().join(format!("hwcockpit-driver-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        let setup = folder.join(SETUP);
        std::fs::write(&setup, "abd").expect("written");
        let record = format!("sha256={ABC}\n");

        let mut started = false;
        let altered = install_with(&setup, &record, |_| {
            started = true;
            Ok(std::process::ExitStatus::from_raw(0))
        });
        assert_eq!(altered, SETUP_ALTERED);
        assert_ne!(altered, FAILED);
        assert!(!started, "a setup that differs was started");

        std::fs::write(&setup, "abc").expect("written");
        let pinned = install_with(&setup, &record, |_| {
            started = true;
            Ok(std::process::ExitStatus::from_raw(3010))
        });
        let _ = std::fs::remove_dir_all(&folder);
        assert!(started, "the pinned setup was not started");
        assert_eq!(pinned, REBOOT);
    }

    /// The setup cannot be replaced while it is held - from the check until
    /// it has ended - and can still be read, which is what starting it does.
    #[test]
    fn a_held_setup_can_be_read_and_not_replaced() {
        use std::io::Read as _;

        let folder =
            std::env::temp_dir().join(format!("hwcockpit-driver-hold-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        let setup = folder.join(SETUP);
        std::fs::write(&setup, "abc").expect("written");

        let held = hold(&setup).expect("held");
        let mut read = String::new();
        let reading =
            std::fs::File::open(&setup).and_then(|mut file| file.read_to_string(&mut read));
        let writing = std::fs::write(&setup, "abd");
        let moving = std::fs::rename(&setup, folder.join("moved.exe"));
        drop(held);
        let _ = std::fs::remove_dir_all(&folder);

        assert!(reading.is_ok(), "{reading:?}");
        assert_eq!(read, "abc");
        assert!(writing.is_err(), "the held setup was written");
        assert!(moving.is_err(), "the held setup was moved");
    }
}
