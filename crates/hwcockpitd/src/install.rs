// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpitd --install` and `--uninstall` (ADR-0029).
//!
//! How the service becomes one: by hand during development, and called by
//! the installer, which puts the programs down first (ADR-0040).
//!
//! - **`--install`** copies the programs to `%ProgramFiles%\HardwareCockpit\` - the
//!   one place only administrators write to, which matters for a program that
//!   runs as SYSTEM (`security-model.md`, 3.3) -, checks that nobody else may
//!   change it there (`changeable`, ADR-0040), registers the copy and
//!   starts it. Run again after a build, it stops the service first, copies
//!   again, brings the registration up to date and starts it.
//! - **`--uninstall`** stops the service, which hands the fans back, then
//!   hands back whatever a crashed run may have left, as `--restore-only`
//!   does - and removes the registration only if that worked. With fans still
//!   in manual mode, removing the one program that can undo it would be the
//!   worst thing to do (`exit::RESTORE_INCOMPLETE`). Between the stop and the
//!   hand-back it takes the lock that keeps a second run off, as
//!   `--restore-only` does; another run that holds it all the while - one
//!   with `--console` - ends it with nothing handed back or removed
//!   (`exit::ALREADY_RUNNING`; ADR-0248, decided on 2026-11-15).
//!
//! Neither elevates itself: without administrator rights both say so and end
//! (ADR-0029, as ADR-0027). What they print is for the person at the
//! console, and therefore German, as in the command line (NF-012).
#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "talks to the person who ran it at the console; not the service path"
)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use hwcockpit_platform::PlatformError;
use hwcockpit_platform::eventlog;
use hwcockpit_platform::registration::{self, Registered, Registration, Unregistered};
use hwcockpit_platform::run_lock::{self, Before, RunLock, Taken};
use hwcockpit_platform::scm::{self, Controlled};
use tracing::{info, warn};

use crate::eventlog::{Event, report};
use crate::{SERVICE_NAME, exit};

/// The folder under `%ProgramFiles%`.
const FOLDER: &str = "HardwareCockpit";

/// The service's program as it is installed, which is what gets registered
/// (ADR-0130).
///
/// Not the name Cargo gives the built program, which stays `hwcockpitd.exe`.
/// The two were one name until 2026-10-11, and the staged copy the window's
/// build puts into the target directory under the installed name then lay
/// on top of Cargo's own build: a `hwcockpitd.exe` run from there by its path
/// could be a week older than the checkout, and `--install` would have
/// installed it. So the installed file has a name of its own, and
/// [`install`] copies the program that is running rather than a neighbour
/// called like the service.
const SERVICE_PROGRAM: &str = "hwcockpit-service.exe";

/// What the installed program was called until ADR-0130.
///
/// An installation from before has this file and a registration that points
/// at it. [`install`] registers the new one and then takes this away
/// ([`retire_former`]); nothing else reads the name.
const FORMER_PROGRAM: &str = "hwcockpitd.exe";

/// The programs that belong beside it, copied when they are there: the
/// command line and the interface look for each other in the same folder.
///
/// `hwcockpit-cli.exe` and not `hwcockpit.exe` (ADR-0096): the command line
/// is installed under that name, and `hwcockpit` is also the name Cargo
/// gives the built binary - a copy staged under it once replaced the freshly
/// built command line in the target directory with a week-old one, and the
/// test that runs it failed for a reason nobody could see.
const COMPANIONS: [&str; 2] = ["hwcockpit-cli.exe", "hwcockpit-ui.exe"];

/// The line the service manager shows under the name (ADR-0029).
const DESCRIPTION: &str = "Regelt die Lüfter nach den Kurven von HardwareCockpit und gibt sie beim Beenden an die Hardware zurück.";

/// How long a stop or a start is waited for.
const WITHIN: Duration = Duration::from_secs(30);

/// How long a program that is still held open is waited for.
///
/// The service control manager says "stopped" when the service reports that
/// state, which is a moment before the process is gone - and until it is,
/// Windows will not let its program be overwritten. Anti-virus software
/// takes its look at the file around then too.
const RELEASED_WITHIN: Duration = Duration::from_secs(10);

/// How often the copy is tried again meanwhile.
const RETRY: Duration = Duration::from_millis(100);

/// The privileges the service keeps; the service control manager takes
/// every other one out of its token (ADR-0005, ADR-0029).
///
/// As few as the tests allow, each one proven by a path that fails without
/// it (`security-model.md`, 3.3). `SeChangeNotifyPrivilege` Windows keeps
/// anyway; it is named so the list is never empty, which the service
/// control manager could read as "not set" and leave everything in.
const PRIVILEGES: &[&str] = &["SeChangeNotifyPrivilege"];

/// Copies, registers and starts the service. Returns the exit code.
/// Whether what this prints is read by the installer rather than a person
/// at a console (`--utf16`, set by `crates/hwcockpit-ui/windows/installer.nsi`).
///
/// The installer shows it through `nsExec::ExecToLog`, which reads a
/// program's output as text in the machine's ANSI code page unless it looks
/// like UTF-16. Rust writes UTF-8 into a pipe, so every "ä" and every German
/// quotation mark came out as two or three wrong characters. Measured on
/// 2026-10-17 with the NSIS that builds the installer: UTF-8 garbled, UTF-16
/// little-endian shown right, with a byte order mark shown right but with
/// that mark as a character in front. So UTF-16 without one, and only for
/// the installer: at a console Rust already writes the right characters,
/// and a file someone redirects the output into is better left UTF-8.
static FOR_THE_INSTALLER: AtomicBool = AtomicBool::new(false);

/// Prints the rest of the run for the installer (`FOR_THE_INSTALLER`).
pub(crate) fn for_the_installer() {
    FOR_THE_INSTALLER.store(true, Ordering::Relaxed);
}

/// One line to the person at the console, or to the installer's log.
fn write_line(to_errors: bool, line: &str) {
    if FOR_THE_INSTALLER.load(Ordering::Relaxed) {
        let bytes = utf16_line(line);
        // Flushed at once: standard output writes up to its last newline
        // byte and keeps the rest, and in UTF-16 the 0x00 after 0x0A is that
        // rest. A line to the errors in between, which go out unbuffered,
        // then landed one byte off and read as nonsense (measured
        // 2026-10-17). Nothing to be done where the installer stopped
        // listening.
        let _ = if to_errors {
            let mut errors = std::io::stderr();
            errors.write_all(&bytes).and_then(|()| errors.flush())
        } else {
            let mut out = std::io::stdout();
            out.write_all(&bytes).and_then(|()| out.flush())
        };
    } else if to_errors {
        eprintln!("{line}");
    } else {
        println!("{line}");
    }
}

/// A line as the installer reads it: UTF-16 little-endian, no byte order
/// mark, ended as Windows ends one.
fn utf16_line(line: &str) -> Vec<u8> {
    line.encode_utf16()
        .chain("\r\n".encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// `println!` through [`write_line`].
macro_rules! say {
    () => {
        write_line(false, "")
    };
    ($($text:tt)*) => {
        write_line(false, &format!($($text)*))
    };
}

/// `eprintln!` through [`write_line`].
macro_rules! complain {
    () => {
        write_line(true, "")
    };
    ($($text:tt)*) => {
        write_line(true, &format!($($text)*))
    };
}

pub(crate) fn install() -> i32 {
    // This program is what gets installed as the service - itself, by its
    // own path, whatever it is called here - and its folder is where the
    // companions are looked for (ADR-0130).
    let Some((own, source)) = own_program() else {
        complain!("Der Ordner dieses Programms ist nicht zu bestimmen.");
        return exit::NO_PLACE;
    };

    // Before the rights are even checked, let alone anything copied.
    //
    // Whoever runs this without administrator rights is told to open an
    // elevated prompt and come back. If the build they are about to install
    // is four hours old, they want to know that now - before the second
    // prompt, not after the service is running the wrong code.
    say_what_is_being_installed(&own, &source);

    if !elevated("--install") {
        return exit::NOT_ELEVATED;
    }
    let target = match registration::program_files() {
        Ok(folder) => folder.join(FOLDER),
        Err(problem) => {
            complain!("Der Ordner für Programme ist nicht zu finden: {problem}");
            return exit::NO_PLACE;
        }
    };

    // First: a running service holds its program open, and the copy over it
    // would fail. Stopping hands its fans back (F-006).
    match scm::stop(SERVICE_NAME, WITHIN) {
        Ok(Controlled::Done) => say!("Der laufende Dienst ist beendet."),
        Ok(Controlled::Already | Controlled::NotInstalled) => {}
        Ok(other) => {
            complain!("Der laufende Dienst ließ sich nicht beenden ({other:?}).");
            return exit::SERVICE_REFUSED;
        }
        Err(problem) => {
            complain!("Die Dienststeuerung von Windows hat nicht mitgespielt: {problem}");
            return exit::SERVICE_REFUSED;
        }
    }

    let program = target.join(SERVICE_PROGRAM);
    let mut skipped: Vec<&str> = Vec::new();
    // Nothing to copy where this program already is the installed one: the
    // installer has put the files down and calls it in place.
    if !same_file(&own, &program) {
        // The companions come from this program's folder - unless that is
        // the target folder already, where they would be copied onto
        // themselves.
        let companions = (!same_folder(&source, &target)).then_some(source.as_path());
        match copy_programs(&own, companions, &target) {
            Ok(left) => {
                say!("Programme nach {} kopiert.", target.display());
                skipped = left;
            }
            Err(problem) => {
                complain!("{problem}");
                return exit::NO_PLACE;
            }
        }
    }
    // Nothing is registered from a place another account may change
    // (ADR-0040): whoever may write there may put another program in the
    // service's, and it would start as LocalSystem. Asked after the copy, so
    // that the program asked about is the one that will run.
    if let Some(problem) = changeable(&target, &program) {
        complain!(
            "{problem} – ein Dienst, der als SYSTEM läuft, wird von dort nicht registriert. \
             Ein Administrator muss die Rechte des Ordners richten, wie %ProgramFiles% sie \
             vererbt; dann die Installation wiederholen."
        );
        return exit::PROGRAM_FOLDER_UNSAFE;
    }
    match registration::register(&Registration {
        name: SERVICE_NAME,
        display_name: SERVICE_NAME,
        description: DESCRIPTION,
        program: &program,
        last_resort: "--restore-only",
        privileges: PRIVILEGES,
    }) {
        Ok(Registered::Created) => say!("Dienst „{SERVICE_NAME}“ registriert."),
        Ok(Registered::Updated) => say!("Registrierung von „{SERVICE_NAME}“ aktualisiert."),
        Ok(Registered::Denied) => {
            complain!(
                "Windows hat das Registrieren abgelehnt: Dafür sind Administratorrechte nötig."
            );
            return exit::NOT_ELEVATED;
        }
        Err(problem) => {
            complain!("Der Dienst ließ sich nicht registrieren: {problem}");
            return exit::SERVICE_REFUSED;
        }
    }

    // Only now, with the registration pointing at the new file: before it,
    // the former one was the program Windows would have started.
    retire_former(&target, &own);

    // Registered whether or not the setting is on (ADR-0031): it is one
    // registry key, and without it the event viewer would show "description
    // not found" the moment somebody switches the setting on.
    match eventlog::register_source(SERVICE_NAME, &program) {
        Ok(()) => say!(
            "Ereignisquelle „{SERVICE_NAME}“ registriert. Geschrieben wird erst mit der Einstellung general.event_log."
        ),
        Err(problem) => complain!(
            "Die Ereignisquelle ließ sich nicht registrieren: {problem}. Der Dienst läuft; das Windows-Ereignisprotokoll bliebe ohne Texte."
        ),
    }

    match scm::start(SERVICE_NAME, WITHIN) {
        Ok(Controlled::Done | Controlled::Already) => {
            say!("Der Dienst läuft. Beenden und Starten: hwcockpit service stop|start");
            say_what_was_skipped(&skipped);
            exit::OK
        }
        Ok(Controlled::Ended(code)) => {
            complain!("{}", ended_said(code));
            ended_code(code)
        }
        Ok(other) => {
            complain!("Der Dienst ist registriert, aber nicht gestartet ({other:?}).");
            exit::NOT_RUNNING
        }
        Err(problem) => {
            complain!("Der Dienst ist registriert, ließ sich aber nicht starten: {problem}");
            exit::NOT_RUNNING
        }
    }
}

/// What `--install` says of the service it started that ended again at once
/// with `code`.
///
/// Another run of the service holding the hardware ([`exit::ALREADY_RUNNING`],
/// ADR-0248) has a sentence of its own, the command line's
/// (`service_held_by_another_run` in `crates/hwcockpit/src/words/de.rs`;
/// decided on 2026-11-15): what helps is to end that run, and the run that
/// ended wrote no log - where it is said is the Windows event log, whose
/// source was registered just before. Every other code points at the log.
fn ended_said(code: u32) -> String {
    if code == exit::ALREADY_RUNNING.unsigned_abs() {
        "Der Dienst hat sich gleich wieder beendet: Ein anderer Lauf des Dienstes steuert die \
         Lüfter schon, etwa einer mit --console in einem Konsolenfenster. Den erst beenden, dann \
         den Dienst starten: hwcockpit service start. Der Eintrag dazu steht im \
         Windows-Ereignisprotokoll unter „Anwendung“, Quelle HardwareCockpit, Ereignis 32."
            .to_owned()
    } else {
        format!(
            "Der Dienst hat sich gleich wieder beendet (Code {code}). Warum, steht in seinem \
             Protokoll unter %ProgramData%\\HardwareCockpit\\logs."
        )
    }
}

/// How `--install` ends where the service it started ended again at once
/// with `code`: installed either way, and the installer keeps it.
///
/// [`exit::ALREADY_RUNNING`] where another run of the service holds the
/// hardware, so that the installer can say that in a sentence of its own -
/// what helps is to end that run, not a look at a log the run never wrote
/// (ADR-0248, decided on 2026-11-15); [`exit::NOT_RUNNING`] for every other
/// code.
fn ended_code(code: u32) -> i32 {
    if code == exit::ALREADY_RUNNING.unsigned_abs() {
        exit::ALREADY_RUNNING
    } else {
        exit::NOT_RUNNING
    }
}

/// Stops the service, hands everything back and removes the registration.
/// Returns the exit code.
pub(crate) fn uninstall(logging: &crate::logging::Logging) -> i32 {
    if !elevated("--uninstall") {
        return exit::NOT_ELEVATED;
    }

    let installed = match scm::stop(SERVICE_NAME, WITHIN) {
        Ok(Controlled::NotInstalled) => false,
        Ok(Controlled::Done) => {
            say!("Der Dienst ist beendet und hat dabei die Lüfter zurückgegeben.");
            true
        }
        Ok(Controlled::Already) => true,
        Ok(other) => {
            complain!("Der Dienst ließ sich nicht beenden ({other:?}). Nichts entfernt.");
            return exit::SERVICE_REFUSED;
        }
        Err(problem) => {
            complain!("Die Dienststeuerung von Windows hat nicht mitgespielt: {problem}");
            return exit::SERVICE_REFUSED;
        }
    };

    // One run at a time (ADR-0248; decided on 2026-11-15): the lock, taken
    // as `--restore-only` takes it and waited for as long. Only now: before
    // the stop, the service this removes would be holding it itself, and
    // after it a run on its way out still may for a moment. Another run that
    // holds it all the while - a `--console`, say - regulates and writes the
    // state file; the hand-back below would take its outputs from under it,
    // and with no service installed the installer could go on to delete the
    // data directory it writes to. Held to the end of this function, on the
    // thread that took it.
    let patience = crate::RECOVERY_PATIENCE;
    let _run = match after_the_lock(run_lock::take(run_lock::SERVICE, patience), patience) {
        Ok(lock) => lock,
        Err(code) => return code,
    };

    if !installed {
        say!("Der Dienst „{SERVICE_NAME}“ ist nicht installiert.");
        return removed();
    }

    // What a clean stop leaves is nothing. What a crash left is still in the
    // state file, and this is the last program that can hand it back.
    let code = crate::restore_only(logging);
    if code == exit::DATA_DIRECTORY_UNSAFE {
        complain!(
            "Der gesicherte Zustand der Lüfter ließ sich nicht prüfen: Den Datenordner \
             %ProgramData%\\HardwareCockpit hält ein anderes Konto. Der Dienst bleibt deshalb \
             registriert. Nach einem Neustart lässt sich die Deinstallation wiederholen."
        );
        return code;
    }
    if code == exit::RESTORE_INCOMPLETE {
        complain!(
            "Nicht jeder Lüfter ließ sich zurückgeben (siehe oben). Der Dienst bleibt deshalb \
             registriert: Er ist das Einzige, was sie später noch zurückgeben kann."
        );
        return code;
    }
    if code != exit::OK {
        complain!("Die Rückgabe ist fehlgeschlagen (Code {code}). Der Dienst bleibt registriert.");
        return code;
    }

    if let Err(problem) = eventlog::unregister_source(SERVICE_NAME) {
        complain!("Die Ereignisquelle ließ sich nicht entfernen: {problem}");
    }

    match registration::unregister(SERVICE_NAME) {
        Ok(Unregistered::Removed) => {
            say!("Dienst „{SERVICE_NAME}“ entfernt.");
            say!(
                "Die Programme unter %ProgramFiles%\\{FOLDER} und die Daten unter \
                 %ProgramData%\\HardwareCockpit bleiben."
            );
            removed()
        }
        Ok(Unregistered::NotInstalled) => {
            say!("Der Dienst „{SERVICE_NAME}“ ist nicht installiert.");
            removed()
        }
        Ok(Unregistered::Denied) => {
            complain!("Windows hat das Entfernen abgelehnt: Dafür sind Administratorrechte nötig.");
            exit::NOT_ELEVATED
        }
        Err(problem) => {
            complain!("Der Dienst ließ sich nicht entfernen: {problem}");
            exit::SERVICE_REFUSED
        }
    }
}

/// What `--uninstall` goes on with, from what taking the lock that keeps a
/// second run off came to after waiting up to `waited` (ADR-0248, decided
/// on 2026-11-15).
///
/// - The lock: held for the rest of the run.
/// - Nothing, where the lock could not be had at all, or an object no run of
///   the service made has its name - the run goes on without it, said in
///   the log, as `main` goes on for every other run.
/// - [`exit::ALREADY_RUNNING`], where another run of the service held it all
///   the while: nothing has been handed back or removed, and it is said to
///   the person at the console, in the log and as `already_running` in the
///   Windows event log, which writes that event whatever its setting says.
fn after_the_lock(
    taken: Result<Taken, PlatformError>,
    waited: Duration,
) -> Result<Option<RunLock>, i32> {
    match taken {
        Ok(Taken::Ours(lock, before)) => {
            if before == Before::Abandoned {
                info!(
                    "the run before this one ended without letting go of its lock - it crashed, or ended on an exit code"
                );
            }
            Ok(Some(lock))
        }
        Ok(Taken::Held) => {
            report!(
                Event::AlreadyRunning,
                waited_s = waited.as_secs(),
                "uninstall: another run of the service still holds the hardware - nothing was handed back and nothing removed; stop that run first"
            );
            complain!(
                "Ein anderer Lauf des Dienstes steuert die Lüfter, etwa einer mit --console in einem \
                 Konsolenfenster. Die Deinstallation hat nichts zurückgegeben und nichts entfernt. \
                 Den anderen Lauf erst beenden, dann die Deinstallation wiederholen."
            );
            Err(exit::ALREADY_RUNNING)
        }
        Ok(Taken::Foreign(owner)) => {
            warn!(
                name = run_lock::SERVICE,
                owner = owner.as_deref().unwrap_or("unknown"),
                "the run lock's name is taken by an object HardwareCockpit did not make - the uninstallation goes on without it"
            );
            Ok(None)
        }
        Err(problem) => {
            warn!(
                problem = %problem,
                "the lock that keeps a second run of the service off could not be taken - the uninstallation goes on without it"
            );
            Ok(None)
        }
    }
}

/// How an uninstallation that removed the service, or found none, ends:
/// [`exit::OK`], or [`exit::REMOVED_DATA_UNSAFE`] where the data directory is
/// not the service's own, so that the installer leaves it alone (ADR-0222).
fn removed() -> i32 {
    removed_with(crate::folders::own().is_some())
}

/// [`removed`], with whether the data directory is the service's own given.
fn removed_with(own: bool) -> i32 {
    if own {
        return exit::OK;
    }
    say!(
        "Den Datenordner %ProgramData%\\HardwareCockpit hat ein anderes Konto angelegt oder hält ihn. \
         Er wird deshalb nicht gelöscht; nach einem Neustart lässt er sich von Hand entfernen."
    );
    exit::REMOVED_DATA_UNSAFE
}

/// Whether this process may do it; says how to if not.
fn elevated(switch: &str) -> bool {
    if hwcockpit_platform::is_elevated().unwrap_or(false) {
        return true;
    }
    complain!("Dafür sind Administratorrechte nötig.");
    // By the name it was started under: `hwcockpitd` out of a build,
    // `hwcockpit-service` where it is installed (ADR-0130).
    let name = std::env::current_exe()
        .ok()
        .and_then(|own| {
            own.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "hwcockpitd".to_owned());
    complain!(
        "Die Eingabeaufforderung mit „Als Administrator ausführen“ öffnen und den Befehl dort \
         wiederholen:  {name} {switch}"
    );
    false
}

/// Takes away the program an installation from before ADR-0130 left behind.
///
/// Called once the registration points at [`SERVICE_PROGRAM`], so nothing
/// starts the former file any more; left lying it would be a second service
/// program in the folder that looks as if it were the one. Said either way:
/// a file that could not be removed is harmless and is named, so nobody
/// wonders later which of the two runs.
///
/// Not where the former file is this very program - somebody copied a built
/// `hwcockpitd.exe` into the folder and ran it there. Windows does not delete
/// a running program, and the next install from elsewhere takes it away.
fn retire_former(target: &Path, own: &Path) {
    let former = target.join(FORMER_PROGRAM);
    if !former.is_file() || same_file(own, &former) {
        return;
    }
    match std::fs::remove_file(&former) {
        Ok(()) => say!(
            "Die frühere Programmdatei {FORMER_PROGRAM} ist entfernt; der Dienst liegt jetzt in {SERVICE_PROGRAM}."
        ),
        Err(problem) => complain!(
            "Die frühere Programmdatei {FORMER_PROGRAM} ließ sich nicht entfernen ({problem}). Sie wird nicht mehr gestartet und kann gelöscht werden."
        ),
    }
}

/// Copies `from` over `to`, waiting for a program that is still held open.
///
/// Only that one error is waited out: anything else - a missing file, a
/// folder that cannot be written - will not get better by trying again.
fn copy_when_free(from: &Path, to: &Path, within: Duration) -> std::io::Result<()> {
    /// `ERROR_SHARING_VIOLATION`: somebody else has the file open.
    const IN_USE: i32 = 32;

    let deadline = std::time::Instant::now() + within;
    loop {
        match std::fs::copy(from, to) {
            Ok(_) => return Ok(()),
            Err(error)
                if error.raw_os_error() == Some(IN_USE) && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(RETRY);
            }
            Err(error) => return Err(error),
        }
    }
}

/// This program's own file, and the folder it was started from.
fn own_program() -> Option<(PathBuf, PathBuf)> {
    let own = std::env::current_exe().ok()?;
    let folder = own.parent()?.to_path_buf();
    Some((own, folder))
}

/// What lets an account other than SYSTEM, the administrators and
/// TrustedInstaller change the service's program, in words with the place it
/// is about, or `None` (ADR-0040): the folder above the program folder -
/// which may delete the program folder and put another in its place -, the
/// program folder itself, and the program. One that cannot be judged is
/// such a place as well: nothing is registered on a guess.
fn changeable(folder: &Path, program: &Path) -> Option<String> {
    let places = folder.parent().into_iter().chain([folder, program]);
    for place in places {
        match hwcockpit_platform::folder::changeable_by_others(place) {
            Ok(None) => {}
            Ok(Some(why)) => return Some(format!("{}: {why}", place.display())),
            Err(problem) => {
                return Some(format!(
                    "{}: its rights could not be read ({problem})",
                    place.display()
                ));
            }
        }
    }
    None
}

/// Whether two paths name the same folder - the install run from the copy.
fn same_folder(one: &Path, other: &Path) -> bool {
    match (std::fs::canonicalize(one), std::fs::canonicalize(other)) {
        (Ok(one), Ok(other)) => one == other,
        _ => false,
    }
}

/// Whether two paths name the same file. A path that does not exist names
/// nothing, and so is the same as nothing.
fn same_file(one: &Path, other: &Path) -> bool {
    same_folder(one, other)
}

/// Copies the service's program and the companions that are there.
///
/// The service's own program has to arrive; a companion that cannot be
/// copied - an interface still running from there, say - is said and
/// skipped, because the service does not need it to run.
///
/// Answers with what could not be copied because it was running, for the
/// closing word. Skipping a locked companion is right - the service itself is what an
/// install is about, and a window somebody left open must not stop it. But
/// it leaves a folder in two versions, and the window then talks to a
/// service that knows methods it does not. That is worth more than a line
/// in the middle of the output: it is the last thing the run says.
///
/// The service's program is `own` - the file of the program doing the
/// installing, whatever it is called where it stands - and arrives under
/// the installed name (ADR-0130). The companions are looked for by their
/// names in `companions`, or not at all where that is `None`.
///
/// The folder is not judged here: [`changeable`] does that after the copy,
/// before anything is registered.
fn copy_programs<'a>(
    own: &Path,
    companions: Option<&Path>,
    target: &Path,
) -> Result<Vec<&'a str>, String> {
    std::fs::create_dir_all(target)
        .map_err(|error| format!("{} ließ sich nicht anlegen: {error}", target.display()))?;
    copy_when_free(own, &target.join(SERVICE_PROGRAM), RELEASED_WITHIN).map_err(|error| {
        format!(
            "{SERVICE_PROGRAM} ließ sich nicht nach {} kopieren: {error}",
            target.display()
        )
    })?;
    let mut skipped: Vec<&str> = Vec::new();
    let Some(source) = companions else {
        return Ok(skipped);
    };
    for companion in COMPANIONS {
        let from = source.join(companion);
        if !from.is_file() {
            continue;
        }
        if let Err(error) = copy_when_free(&from, &target.join(companion), RELEASED_WITHIN) {
            complain!("{companion} ließ sich nicht kopieren ({error}).");
            skipped.push(companion);
        }
    }
    Ok(skipped)
}

/// The last word of an install that left something behind.
///
/// Said at the end and nowhere else: between the success lines it is a line
/// like any other, and what it means is that the folder now holds two
/// versions - a new service and an old window, which is how a window comes
/// to call methods the service does not have.
fn say_what_was_skipped(skipped: &[&str]) {
    if skipped.is_empty() {
        return;
    }
    complain!();
    complain!("ACHTUNG: {} wurde NICHT ersetzt.", skipped.join(", "));
    complain!("Das Programm lief noch, und Windows überschreibt keine laufende Datei. Der Dienst");
    complain!("ist jetzt neu, die Oberfläche alt - beenden und noch einmal installieren, sonst");
    complain!("ruft ein altes Fenster Methoden auf, die es nicht mehr gibt.");
}

/// Says which programs are about to be installed, and how old they are.
///
/// # Why an installer talks about file dates
///
/// `--install` copies whatever is in this folder. Whether that is the code
/// somebody just wrote, it cannot know - and on 2026-09-26 it was not: the
/// program here was a release build from two hours before the commit it was
/// meant to carry, so the service came up without the clock, load and voltage
/// sensors that had just been written. Nothing said so. It was found by
/// searching the installed binary for sensor identifiers, after two hardware
/// reports had been taken from a service that could not produce them.
///
/// The report has carried a `Build:` line for exactly this case and caught it
/// that same day (`diagnose.rs`, `write_header`) - but only after the wrong
/// service had been installed and run. The same facts belong here, where they
/// are read before anything is copied.
///
/// # The age rather than the time of day
///
/// The question this answers is "is this older than the last build?", and
/// an age answers it without the reader working out any arithmetic. It also
/// needs no crate to format a local date, which for one line of output would
/// be a dependency bought dearly.
fn say_what_is_being_installed(own: &Path, source: &Path) {
    say!("Was installiert wird");
    say!("--------------------");
    say!("Quelle:       {}", source.display());
    say!("Version:      {}", env!("CARGO_PKG_VERSION"));
    say!("Bau:          {}", profile());
    // Which checkout this program was built from, and the day of that
    // commit (ADR-0128): the one line here that names the code rather than
    // the file.
    say!(
        "Stand:        {} vom {}",
        env!("HWCOCKPIT_COMMIT"),
        env!("HWCOCKPIT_COMMITTED")
    );
    // The service is this program, under the name it is installed as; the
    // companions are the files of those names beside it (ADR-0130).
    if let Some(name) = own.file_name().and_then(|name| name.to_str())
        && name != SERVICE_PROGRAM
    {
        say!("Dienst:       {name}, installiert als {SERVICE_PROGRAM}");
    }

    for program in std::iter::once(SERVICE_PROGRAM).chain(COMPANIONS) {
        let path = if program == SERVICE_PROGRAM {
            own.to_path_buf()
        } else {
            source.join(program)
        };
        match description_of(&path) {
            Some((bytes, old)) => {
                say!("  {program:<18} {:>14} Bytes   {old}", grouped(bytes));
            }
            // A companion that is not here is not installed either, and
            // `copy_programs` says so in its own words. The service's own
            // program missing is a failure that follows on its own.
            None => say!("  {program:<18} {:>14}", "nicht da"),
        }
    }

    if let Some(note) = folder_disagrees(source) {
        say!();
        say!("ACHTUNG: {note}");
    }
    say!();
}

/// Which build this program is, in the words the report uses.
fn profile() -> &'static str {
    if cfg!(debug_assertions) {
        "debug (Überlaufprüfungen an)"
    } else {
        "release"
    }
}

/// A file's size and how long ago it was written, or `None` where it is not
/// there or will not say.
///
/// A file whose time is in the future - a clock that was put back, a copy
/// from another machine - reads as "gerade eben" rather than as a negative
/// age. It is not worth a message of its own and must not become one that
/// says nothing.
fn description_of(path: &Path) -> Option<(u64, String)> {
    let facts = std::fs::metadata(path).ok()?;
    let written = facts.modified().ok()?;
    let old = std::time::SystemTime::now()
        .duration_since(written)
        .map_or_else(
            |_| "gerade eben geändert".to_owned(),
            |since| format!("vor {} geändert", age(since)),
        );
    Some((facts.len(), old))
}

/// Whether the folder this was run from contradicts what this program is.
///
/// A folder named "debug" holding a release build, or one named "release"
/// holding a debug build, is not a matter of taste: one of the two is not
/// what whoever runs this believes. It is the shape the 2026-09-26 fault had,
/// and the one inconsistency here that can be checked rather than guessed at.
///
/// Anywhere else - an installer's folder, `Program Files`, a folder somebody
/// named themselves - says nothing about the build, and nothing is claimed.
fn folder_disagrees(source: &Path) -> Option<&'static str> {
    let name = source.file_name()?.to_str()?;
    match (name, cfg!(debug_assertions)) {
        ("debug", false) => Some(
            "Der Ordner heißt „debug“, dieses Programm ist aber ein release-Bau. Hier liegt vermutlich eine Datei, die nicht aus diesem Ordner stammt.",
        ),
        ("release", true) => Some(
            "Der Ordner heißt „release“, dieses Programm ist aber ein debug-Bau. Hier liegt vermutlich eine Datei, die nicht aus diesem Ordner stammt.",
        ),
        _ => None,
    }
}

/// A duration in German words, to two units: "4 Stunden 46 Minuten".
///
/// Two and not three, because the third never decides anything here: what is
/// being asked is whether this file is from before or after some piece of
/// work, and minutes settle that wherever hours do not.
fn age(since: Duration) -> String {
    let seconds = since.as_secs();
    let minutes = seconds / 60;
    let hours = minutes / 60;
    let days = hours / 24;

    if days > 0 {
        return join(days, "Tag", "Tagen", hours % 24, "Stunde", "Stunden");
    }
    if hours > 0 {
        return join(
            hours,
            "Stunde",
            "Stunden",
            minutes % 60,
            "Minute",
            "Minuten",
        );
    }
    if minutes > 0 {
        return one(minutes, "Minute", "Minuten");
    }
    // Not the seconds. How old a build is decides whether it is from before
    // or after some piece of work, and nothing below a minute decides that -
    // while "vor 0 Sekunden" is not something anybody says.
    "weniger als einer Minute".to_owned()
}

/// One count with its word, singular where it is one.
fn one(count: u64, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("1 {singular}")
    } else {
        format!("{count} {plural}")
    }
}

/// Two counts, the smaller left out where it is nought.
fn join(
    big: u64,
    big_one: &str,
    big_many: &str,
    small: u64,
    small_one: &str,
    small_many: &str,
) -> String {
    let leading = one(big, big_one, big_many);
    if small == 0 {
        leading
    } else {
        format!("{leading} {}", one(small, small_one, small_many))
    }
}

/// A number with thousands separated by full stops, as German writes them.
///
/// Sizes are compared by eye here - a program that grew by five megabytes
/// between two builds is a different program - and eight unbroken digits are
/// not compared by eye.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push('.');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// ADR-0040: a program in Windows' own folder, which nobody but SYSTEM,
    /// the administrators and TrustedInstaller may change, is one to register
    /// from; one in a folder an ordinary account made is not, and the answer
    /// names the folder; one that is not there cannot be judged and is not
    /// either.
    #[test]
    fn nothing_is_registered_from_a_folder_another_account_may_change() {
        let system =
            PathBuf::from(std::env::var_os("SystemRoot").expect("Windows")).join("System32");
        assert_eq!(changeable(&system, &system.join("kernel32.dll")), None);

        let scratch = crate::testing::Scratch::new();
        let folder = scratch.path().join("HardwareCockpit");
        std::fs::create_dir(&folder).expect("made the ordinary way");
        let program = folder.join(SERVICE_PROGRAM);
        std::fs::write(&program, b"not a program").expect("a file");
        let said = changeable(&folder, &program).expect("another account's");
        // Elevated, what this test makes belongs to the administrators, and
        // there is no other account here to make it.
        if !hwcockpit_platform::is_elevated().unwrap_or(false) {
            assert!(said.contains("belongs to"), "{said}");
        }

        let missing = changeable(&system, &system.join("no-such-program.exe"));
        assert!(
            missing
                .as_deref()
                .is_some_and(|said| said.contains("could not be read")),
            "{missing:?}"
        );
    }

    /// What the installer's log showed right on 2026-10-17: UTF-16
    /// little-endian with no byte order mark, so "ä" is one character and
    /// not the two of its UTF-8 bytes.
    #[test]
    fn the_installer_reads_a_line_as_utf16_without_a_mark() {
        assert_eq!(utf16_line("ä"), vec![0xE4, 0x00, 0x0D, 0x00, 0x0A, 0x00]);
        assert_eq!(&utf16_line("„A“")[..2], &[0x1E, 0x20], "no mark in front");
    }

    /// The words of an age, and the cases that decide something.
    ///
    /// The one this exists for is the middle one: a build from earlier the
    /// same day must not read as "gerade eben" beside one from a minute ago.
    #[test]
    fn an_age_is_said_in_words() {
        let age = |seconds| age(Duration::from_secs(seconds));

        assert_eq!(age(0), "weniger als einer Minute");
        assert_eq!(age(59), "weniger als einer Minute");
        assert_eq!(age(60), "1 Minute");
        assert_eq!(age(12 * 60), "12 Minuten");
        // Two hours and a half: the shape the 2026-09-26 fault had.
        assert_eq!(age(2 * 3600 + 30 * 60), "2 Stunden 30 Minuten");
        assert_eq!(age(4 * 3600 + 46 * 60 + 12), "4 Stunden 46 Minuten");
        assert_eq!(age(25 * 3600), "1 Tag 1 Stunde");
        assert_eq!(age(3 * 86400), "3 Tagen");
    }

    /// A whole unit does not drag an empty one behind it.
    #[test]
    fn a_round_age_names_one_unit() {
        assert_eq!(age(Duration::from_hours(1)), "1 Stunde");
        assert_eq!(age(Duration::from_hours(2)), "2 Stunden");
        assert_eq!(age(Duration::from_hours(24)), "1 Tag");
    }

    /// Eight unbroken digits are not compared by eye.
    #[test]
    fn a_size_is_grouped_the_way_german_writes_it() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_000), "1.000");
        // The two builds that were confused for one another.
        assert_eq!(grouped(2_942_976), "2.942.976");
        assert_eq!(grouped(8_270_336), "8.270.336");
        assert_eq!(grouped(17_386_496), "17.386.496");
    }

    /// The folder and the build disagreeing is the fault this caught.
    ///
    /// Only that one pair, in whichever direction. Every other folder says
    /// nothing about the build, and a warning there would be noise that
    /// teaches people to skip the block this sits in.
    #[test]
    fn only_a_build_folder_of_the_other_name_is_remarked_on() {
        let debug = cfg!(debug_assertions);

        // The folder that matches this build is quiet.
        let matching = if debug { "debug" } else { "release" };
        assert_eq!(
            folder_disagrees(Path::new(&format!("C:/x/target/{matching}"))),
            None
        );

        // The other one is not.
        let other = if debug { "release" } else { "debug" };
        let said = folder_disagrees(Path::new(&format!("C:/x/target/{other}")))
            .expect("the folder contradicts the build");
        assert!(said.contains(other), "{said}");

        // Anywhere else claims nothing.
        for quiet in ["C:/Program Files/HardwareCockpit", "C:/x/bin", "C:/"] {
            assert_eq!(folder_disagrees(Path::new(quiet)), None, "{quiet}");
        }
    }

    /// A file that is not there is said, not guessed at.
    #[test]
    fn a_program_that_is_not_there_has_no_description() {
        let scratch = crate::testing::Scratch::new();
        assert_eq!(description_of(&scratch.path().join("nothing.exe")), None);

        let here = scratch.path().join("something.exe");
        std::fs::write(&here, b"0123456789").expect("write");
        let (bytes, old) = description_of(&here).expect("it is there");
        assert_eq!(bytes, 10);
        assert!(old.contains("geändert"), "{old}");
    }

    #[test]
    fn the_program_and_whatever_companions_are_there_are_copied() {
        let scratch = crate::testing::Scratch::new();
        let source = scratch.path().join("build");
        let target = scratch.path().join("Program Files").join(FOLDER);
        std::fs::create_dir_all(&source).expect("source");
        // As Cargo leaves it: the built service under the crate's name.
        let own = source.join("hwcockpitd.exe");
        std::fs::write(&own, b"service").expect("service");
        std::fs::write(source.join("hwcockpit-cli.exe"), b"cli").expect("cli");

        let skipped = copy_programs(&own, Some(&source), &target).expect("copied");
        assert!(skipped.is_empty(), "nothing was in the way: {skipped:?}");
        // Installed under the service's name, and not under the built one
        // as well (ADR-0130).
        assert!(!target.join("hwcockpitd.exe").exists());

        assert_eq!(
            std::fs::read(target.join(SERVICE_PROGRAM)).expect("read"),
            b"service"
        );
        assert_eq!(
            std::fs::read(target.join("hwcockpit-cli.exe")).expect("read"),
            b"cli"
        );
        assert!(
            !target.join("hwcockpit-ui.exe").exists(),
            "not there, not copied"
        );
    }

    /// A companion that cannot be replaced is named, not swallowed.
    ///
    /// The case that bit twice in one day: the window was running, Windows
    /// refused to overwrite it, and the install went on to report success -
    /// leaving a new service beside an old window. Here the folder itself
    /// stands in for the lock, because a directory cannot be overwritten by
    /// a file either.
    #[test]
    fn a_companion_that_cannot_be_replaced_is_named() {
        let scratch = crate::testing::Scratch::new();
        let source = scratch.path().join("build");
        let target = scratch.path().join("Program Files").join(FOLDER);
        std::fs::create_dir_all(&source).expect("source");
        let own = source.join("hwcockpitd.exe");
        std::fs::write(&own, b"service").expect("service");
        std::fs::write(source.join("hwcockpit-ui.exe"), b"window").expect("window");
        // Where the window should land there is a directory, which no copy
        // can replace - the same refusal a running program gives.
        std::fs::create_dir_all(target.join("hwcockpit-ui.exe")).expect("in the way");

        let skipped =
            copy_programs(&own, Some(&source), &target).expect("the service itself is copied");

        assert_eq!(skipped, vec!["hwcockpit-ui.exe"]);
        assert_eq!(
            std::fs::read(target.join(SERVICE_PROGRAM)).expect("read"),
            b"service",
            "and the one that matters is there"
        );
    }

    #[test]
    fn without_the_service_program_nothing_counts_as_copied() {
        let scratch = crate::testing::Scratch::new();
        let source = scratch.path().join("empty");
        std::fs::create_dir_all(&source).expect("source");

        let problem = copy_programs(
            &source.join("hwcockpitd.exe"),
            Some(&source),
            &scratch.path().join("target"),
        )
        .expect_err("the service program is missing");
        assert!(problem.contains(SERVICE_PROGRAM), "{problem}");
    }

    /// The trap ADR-0130 closes: beside the program that runs lies a file
    /// called like the installed service - the staged copy the window's
    /// build puts there - and it is older. What is installed is the program
    /// that runs.
    #[test]
    fn the_program_that_runs_is_installed_not_a_neighbour_of_the_service_s_name() {
        let scratch = crate::testing::Scratch::new();
        let source = scratch.path().join("debug");
        let target = scratch.path().join("Program Files").join(FOLDER);
        std::fs::create_dir_all(&source).expect("source");
        let own = source.join("hwcockpitd.exe");
        std::fs::write(&own, b"built today").expect("own");
        std::fs::write(source.join(SERVICE_PROGRAM), b"staged last week").expect("staged");

        copy_programs(&own, Some(&source), &target).expect("copied");

        assert_eq!(
            std::fs::read(target.join(SERVICE_PROGRAM)).expect("read"),
            b"built today"
        );
    }

    /// Without a folder to look in, the service alone is copied - the case
    /// of a built program run from inside the target folder.
    #[test]
    fn no_companions_are_copied_where_none_are_looked_for() {
        let scratch = crate::testing::Scratch::new();
        let target = scratch.path().join(FOLDER);
        std::fs::create_dir_all(&target).expect("target");
        let own = target.join("hwcockpitd.exe");
        std::fs::write(&own, b"service").expect("own");
        std::fs::write(target.join("hwcockpit-cli.exe"), b"cli as it was").expect("cli");

        let skipped = copy_programs(&own, None, &target).expect("copied");

        assert_eq!(skipped, [] as [&str; 0]);
        assert_eq!(
            std::fs::read(target.join(SERVICE_PROGRAM)).expect("read"),
            b"service"
        );
        assert_eq!(
            std::fs::read(target.join("hwcockpit-cli.exe")).expect("read"),
            b"cli as it was"
        );
    }

    /// An installation from before ADR-0130 has the former file; it goes
    /// once the new one is registered.
    #[test]
    fn the_former_program_is_taken_away() {
        let scratch = crate::testing::Scratch::new();
        let target = scratch.path().join(FOLDER);
        std::fs::create_dir_all(&target).expect("target");
        std::fs::write(target.join(FORMER_PROGRAM), b"old").expect("former");
        std::fs::write(target.join(SERVICE_PROGRAM), b"new").expect("new");
        let own = scratch.path().join("elsewhere.exe");
        std::fs::write(&own, b"installer").expect("own");

        retire_former(&target, &own);

        assert!(!target.join(FORMER_PROGRAM).exists());
        assert!(target.join(SERVICE_PROGRAM).exists(), "and nothing else");
        // A second run finds nothing to take away, and says nothing.
        retire_former(&target, &own);
    }

    /// Where the former file is the program doing the installing, it stays:
    /// Windows deletes no running program, and trying would only print an
    /// error about a file that is in use for the best of reasons.
    #[test]
    fn the_former_program_stays_where_it_is_the_one_running() {
        let scratch = crate::testing::Scratch::new();
        let target = scratch.path().join(FOLDER);
        std::fs::create_dir_all(&target).expect("target");
        let own = target.join(FORMER_PROGRAM);
        std::fs::write(&own, b"this one").expect("own");

        retire_former(&target, &own);

        assert!(own.exists());
    }

    /// Waiting is for the one error that passes: a program still held open.
    /// Anything else is answered at once, not after the deadline.
    #[test]
    fn a_copy_that_cannot_work_does_not_wait() {
        let scratch = crate::testing::Scratch::new();
        let began = std::time::Instant::now();

        let problem = copy_when_free(
            &scratch.path().join("not-there.exe"),
            &scratch.path().join("copy.exe"),
            Duration::from_secs(30),
        )
        .expect_err("there is nothing to copy");

        assert_eq!(problem.kind(), std::io::ErrorKind::NotFound);
        assert!(began.elapsed() < Duration::from_secs(5), "it waited");
    }

    #[test]
    fn a_run_from_the_copy_copies_nothing() {
        let scratch = crate::testing::Scratch::new();
        assert!(same_folder(scratch.path(), scratch.path()));
        assert!(!same_folder(
            scratch.path(),
            &scratch.path().join("missing")
        ));

        // And the installed program run in place is the installed program:
        // `install` copies nothing over it.
        let installed = scratch.path().join(SERVICE_PROGRAM);
        std::fs::write(&installed, b"service").expect("installed");
        assert!(same_file(&installed, &scratch.path().join(SERVICE_PROGRAM)));
        // A built program beside it is another file, and one that is not
        // there is no file at all.
        let built = scratch.path().join("hwcockpitd.exe");
        std::fs::write(&built, b"service").expect("built");
        assert!(!same_file(&built, &installed));
        assert!(!same_file(&scratch.path().join("missing.exe"), &installed));
    }

    /// A removal ends with the plain success only where the data directory
    /// is the service's own; otherwise with the code that keeps the
    /// installer's hands off it (ADR-0222).
    #[test]
    fn a_removal_beside_a_data_directory_not_its_own_says_so_by_its_code() {
        assert_eq!(removed_with(true), exit::OK);
        assert_eq!(removed_with(false), exit::REMOVED_DATA_UNSAFE);
    }

    /// ADR-0248, decided on 2026-11-15: `--uninstall` ends with code 13
    /// where another run held the lock all the while; it goes on without a
    /// lock where none could be had or an object no run made has its name,
    /// as `main` goes on for every other run; and a lock of its own it keeps
    /// for the rest of the run rather than dropping it on the way.
    #[test]
    fn an_uninstallation_beside_another_run_ends_with_its_code() {
        let waited = crate::RECOVERY_PATIENCE;
        assert_eq!(exit::ALREADY_RUNNING, 13);
        assert_eq!(
            after_the_lock(Ok(Taken::Held), waited).err(),
            Some(exit::ALREADY_RUNNING)
        );
        for owner in [Some("S-1-5-21-1-2-3-1001".to_owned()), None] {
            assert!(matches!(
                after_the_lock(Ok(Taken::Foreign(owner)), waited),
                Ok(None)
            ));
        }
        let failed = PlatformError::Call {
            call: "CreateMutexW",
            source: std::io::Error::from(std::io::ErrorKind::Unsupported),
        };
        assert!(matches!(after_the_lock(Err(failed), waited), Ok(None)));

        // A name of the test's own, never the service's: a service that runs
        // on this machine must neither be met nor kept from starting.
        let name = format!(r"Local\hwcockpit-test-uninstall-{}", std::process::id());
        let taken = run_lock::take(&name, Duration::ZERO);
        assert!(
            matches!(after_the_lock(taken, waited), Ok(Some(_))),
            "a lock of its own is kept"
        );
    }

    /// ADR-0248, decided on 2026-11-15: `--uninstall` takes the lock once it
    /// has stopped the service - which would otherwise hold it itself -,
    /// waits for it as long as `--restore-only` does, and takes it before
    /// anything is handed back, deregistered or reported as removed, the
    /// service not installed among them. Read from this file, as the order
    /// of the calls in `uninstall`; the compiler holds none of it.
    #[test]
    fn an_uninstallation_takes_the_lock_after_the_stop_and_before_anything_else() {
        let source = include_str!("install.rs");
        let body = source
            .split("pub(crate) fn uninstall(")
            .nth(1)
            .and_then(|rest| rest.split("\n}").next())
            .expect("uninstall is in this file");
        let at = |call: &str| {
            body.find(call)
                .unwrap_or_else(|| panic!("uninstall calls {call}"))
        };
        let stopped = at("scm::stop(");
        let taken = at("after_the_lock(run_lock::take(run_lock::SERVICE, patience), patience)");
        assert!(stopped < taken, "the lock is taken before the stop");
        assert!(at("let patience = crate::RECOVERY_PATIENCE;") < taken);
        for later in [
            "removed()",
            "crate::restore_only(",
            "eventlog::unregister_source(",
            "registration::unregister(",
        ] {
            assert!(taken < at(later), "{later} comes before the lock");
        }
    }

    /// ADR-0248, decided on 2026-11-15: a service `--install` started that
    /// ended at once because another run holds the hardware is said as the
    /// command line says it - what to end, and where the entry is -, not by
    /// its number with a pointer to a log that run never wrote; any other
    /// code as before.
    #[test]
    fn a_service_turned_away_by_another_run_is_said_so_after_installing() {
        let held = ended_said(exit::ALREADY_RUNNING.unsigned_abs());
        assert!(
            held.starts_with(
                "Der Dienst hat sich gleich wieder beendet: Ein anderer Lauf des Dienstes steuert \
                 die Lüfter schon, etwa einer mit --console in einem Konsolenfenster."
            ),
            "{held}"
        );
        assert!(held.contains("Ereignis 32"), "{held}");
        assert!(!held.contains("Protokoll unter"), "{held}");
        let other = ended_said(9);
        assert!(other.contains("(Code 9)"), "{other}");
        assert!(
            other.contains("%ProgramData%\\HardwareCockpit\\logs"),
            "{other}"
        );
        assert!(!other.contains("--console"), "{other}");

        // And ends with the service's own code for it, which the installer
        // says in a sentence of its own; any other code with "registered,
        // not running".
        assert_eq!(
            ended_code(exit::ALREADY_RUNNING.unsigned_abs()),
            exit::ALREADY_RUNNING
        );
        for code in [9, 3, 1] {
            assert_eq!(ended_code(code), exit::NOT_RUNNING, "{code}");
        }
    }
}
