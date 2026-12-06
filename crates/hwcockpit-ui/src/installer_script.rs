// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The setup package's script, held to the window it installs (ADR-0219).
//!
//! The script is NSIS (`windows/installer.nsi`, with `windows/shortcut.nsh`
//! and the words in `windows/lang/`), which nothing in Cargo compiles:
//! `scripts/build-installer.ps1` does, where NSIS is installed, and makensis
//! finds a word missing in one language there too. These are the checks that
//! need no NSIS, and so run with every test run of the window.
//!
//! What the script does with the service's exit codes is held in the
//! service's own crate, beside the codes (`crates/hwcockpitd/src/exit.rs`).

use std::collections::BTreeSet;
use std::path::Path;

use crate::notify::APP_ID;

/// The script.
const SCRIPT: &str = include_str!("../windows/installer.nsi");

/// What names the start menu's shortcut.
const SHORTCUT: &str = include_str!("../windows/shortcut.nsh");

/// The script's own words.
const GERMAN: &str = include_str!("../windows/lang/German.nsh");
const ENGLISH: &str = include_str!("../windows/lang/English.nsh");

/// The shortcut carries the name the window sends its notifications under.
///
/// Windows shows a notification only under an AppUserModelID a start-menu
/// shortcut carries (`hwcockpit_platform::desktop::toast`), so a script that named the
/// shortcut differently from [`APP_ID`] would install a HardwareCockpit whose
/// notifications never appear - and nothing on screen would say why. The
/// build reads the name back from a shortcut the same code wrote; this holds
/// the two files together without NSIS.
#[test]
fn the_installer_names_the_shortcut_as_the_window_names_itself() {
    let defined = format!("!define HWCOCKPIT_APP_ID \"{APP_ID}\"");
    assert!(
        SHORTCUT.lines().any(|line| line.trim() == defined),
        "shortcut.nsh does not say `{defined}`"
    );
    assert!(
        SCRIPT.contains("!include \"${__FILEDIR__}\\shortcut.nsh\""),
        "installer.nsi does not include shortcut.nsh"
    );
    assert!(
        SCRIPT
            .lines()
            .any(|line| line.trim() == "Call NameShortcut"),
        "installer.nsi never names its shortcut"
    );
}

/// The lines of `file`'s function `name`, trimmed, between `Function` and
/// `FunctionEnd`.
fn function_of(file: &'static str, name: &str) -> Vec<&'static str> {
    let opening = format!("Function {name}");
    let lines: Vec<&'static str> = file
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != opening)
        .skip(1)
        .take_while(|line| *line != "FunctionEnd")
        .collect();
    assert!(!lines.is_empty(), "no function {name}");
    lines
}

/// The shortcut names the class a press in the notification centre reaches, by
/// the identifier the window registers it under (ADR-0245).
///
/// Windows hands such a press only to the COM class the start menu's
/// shortcut names as `System.AppUserModel.ToastActivatorCLSID`
/// (`hwcockpit_platform::desktop::activator`): a shortcut that named another
/// class, or none, would leave every press there going nowhere, and nothing
/// on screen would say why. Both properties go in before the one commit, so
/// the shortcut carries both or neither.
#[test]
fn the_shortcut_names_the_class_a_press_in_the_notification_centre_reaches() {
    use hwcockpit_platform::desktop::activator::CLSID_TEXT;

    let defined = format!("!define HWCOCKPIT_TOAST_ACTIVATOR \"{CLSID_TEXT}\"");
    assert!(
        SHORTCUT.lines().any(|line| line.trim() == defined),
        "shortcut.nsh does not say `{defined}`"
    );
    for wanted in [
        "!define HWCOCKPIT_PID_TOAST_ACTIVATOR 26",
        "!define HWCOCKPIT_VT_CLSID 72",
    ] {
        assert!(
            SHORTCUT.lines().any(|line| line.trim() == wanted),
            "shortcut.nsh does not say `{wanted}`"
        );
    }
    let body = function_of(SHORTCUT, "NameShortcut");
    let key = position(
        &body,
        "System::Call \"*(g '${HWCOCKPIT_PKEY_APPUSERMODEL}', i ${HWCOCKPIT_PID_TOAST_ACTIVATOR}) p .r8\"",
    );
    let class = position(
        &body,
        "System::Call \"*(g '${HWCOCKPIT_TOAST_ACTIVATOR}') p .r9\"",
    );
    let variant = position(
        &body,
        "System::Call \"*(&i2 ${HWCOCKPIT_VT_CLSID}, &i2 0, &i2 0, &i2 0, p r9, p 0, p 0) p .R0\"",
    );
    let named = position(&body, "System::Call \"$4->6(p r5, p r6) i .r1\"");
    let set = position(&body, "System::Call \"$4->6(p r8, p R0) i .r1\"");
    let committed = position(&body, "System::Call \"$4->7() i .r1\"");
    assert!(key < set && class < set && variant < set);
    assert!(named < set && set < committed, "both before the one commit");
    // Every register it borrows is given back, and what it allocates freed.
    let code: Vec<&str> = body
        .iter()
        .map(|line| line.split(';').next().unwrap_or_default().trim())
        .collect();
    for register in ["$8", "$9", "$R0"] {
        for wanted in ["Push", "Pop", "System::Free"] {
            let line = format!("{wanted} {register}");
            assert!(code.contains(&line.as_str()), "NameShortcut lacks `{line}`");
        }
    }
}

/// The installer registers that class as the window's program, started with the
/// argument the window knows a start for a press by, and the uninstaller
/// removes it with the shortcut (ADR-0245).
#[test]
fn the_installer_registers_the_class_and_the_uninstaller_removes_it() {
    use hwcockpit_platform::desktop::activator::TOAST_ACTIVATED;

    let defined = format!("!define HWCOCKPIT_TOAST_ACTIVATED \"{TOAST_ACTIVATED}\"");
    assert!(
        SCRIPT.lines().any(|line| line.trim() == defined),
        "installer.nsi does not say `{defined}`"
    );
    assert!(
        SCRIPT
            .lines()
            .any(|line| line.trim() == "!define HWCOCKPIT_CLASSES \"Software\\Classes\\CLSID\""),
        "installer.nsi does not name where COM looks for a class"
    );
    let key = "HKLM \"${HWCOCKPIT_CLASSES}\\${HWCOCKPIT_TOAST_ACTIVATOR}\\LocalServer32\"";
    let body = function("RegisterActivator");
    position(
        &body,
        &format!(
            "WriteRegStr {key} \"\" '\"$INSTDIR\\hwcockpit-ui.exe\" ${{HWCOCKPIT_TOAST_ACTIVATED}}'"
        ),
    );
    position(
        &body,
        &format!("WriteRegStr {key} \"ServerExecutable\" \"$INSTDIR\\hwcockpit-ui.exe\""),
    );

    // Written once the program and the shortcut are in place.
    let section: Vec<&str> = SCRIPT
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "Section \"-HardwareCockpit\"")
        .take_while(|line| *line != "SectionEnd")
        .collect();
    let copied = position(&section, "File \"/oname=hwcockpit-ui.exe\"");
    let shortcut = position(&section, "Call MakeShortcut");
    let registered = position(&section, "Call RegisterActivator");
    assert!(copied < registered && shortcut < registered);

    // And taken away with the shortcut.
    let uninstall: Vec<&str> = SCRIPT
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "Section \"Uninstall\"")
        .take_while(|line| *line != "SectionEnd")
        .collect();
    let link = position(&uninstall, "Delete \"$SMPROGRAMS\\HardwareCockpit.lnk\"");
    let removed = position(
        &uninstall,
        "DeleteRegKey HKLM \"${HWCOCKPIT_CLASSES}\\${HWCOCKPIT_TOAST_ACTIVATOR}\"",
    );
    assert!(link < removed);
}

/// The names a language file gives words to, each checked to be for that
/// language.
fn words_of(file: &str, language: &str) -> BTreeSet<String> {
    file.lines()
        .filter_map(|line| line.trim().strip_prefix("LangString "))
        .map(|rest| {
            let mut parts = rest.split_whitespace();
            let name = parts.next().unwrap_or_default().to_owned();
            assert_eq!(
                parts.next(),
                Some(language),
                "{name} is not given for {language}"
            );
            name
        })
        .collect()
}

/// The words of its own the script says, as `$(name)`: Modern UI's words
/// (`MUI_…`) and NSIS's (`^…`) come with NSIS.
fn words_said() -> BTreeSet<String> {
    SCRIPT
        .split("$(")
        .skip(1)
        .filter_map(|rest| rest.split_once(')').map(|(name, _)| name))
        .filter(|name| !name.starts_with("MUI_") && !name.starts_with('^'))
        .map(str::to_owned)
        .collect()
}

/// Every word the script says is there in German and in English, and neither
/// language has a word the other lacks or the script never says (NF-012).
///
/// makensis warns about a word missing in one language - but only where NSIS
/// is installed, and a package built without that warning seen would say
/// nothing at all in that place.
#[test]
fn every_word_of_the_installer_is_there_in_both_languages() {
    let said = words_said();
    let german = words_of(GERMAN, "${LANG_GERMAN}");
    let english = words_of(ENGLISH, "${LANG_ENGLISH}");
    assert!(!said.is_empty(), "the script says no word of its own");
    assert_eq!(german, english, "German.nsh and English.nsh differ");
    assert_eq!(said, german, "the script and its words differ");
}

/// Nothing under `windows/` waits for a placeholder to be filled in: the
/// script is compiled as it stands, and a `{{…}}` would reach the screen as
/// it is.
#[test]
fn nothing_in_the_installer_waits_to_be_filled_in() {
    fn look(folder: &Path, checked: &mut usize) {
        let entries = std::fs::read_dir(folder).expect("the folder can be read");
        for entry in entries {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                look(&path, checked);
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("the file is text");
            assert!(
                !text.contains("{{"),
                "{} holds a placeholder",
                path.display()
            );
            *checked += 1;
        }
    }
    let mut checked = 0;
    look(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("windows"),
        &mut checked,
    );
    assert!(checked >= 5, "only {checked} files under windows/");
}

/// The uninstaller asks the service control manager after the service by the
/// name it is registered under: a script that asked after another name would
/// find no service where one is still registered, and go on to remove the files
/// of a service that can then never be deregistered.
#[test]
fn the_uninstaller_asks_after_the_service_by_its_own_name() {
    let defined = format!(
        "!define HWCOCKPIT_SERVICE \"{}\"",
        hwcockpit_platform::registration::SERVICE_NAME
    );
    assert!(
        SCRIPT.lines().any(|line| line.trim() == defined),
        "installer.nsi does not say `{defined}`"
    );
    assert!(
        SCRIPT.contains("SYSTEM\\CurrentControlSet\\Services\\${HWCOCKPIT_SERVICE}"),
        "installer.nsi does not look for the service under its name"
    );
}

/// The lines of the script's function `name`, trimmed, between `Function` and
/// `FunctionEnd`.
fn function(name: &str) -> Vec<&'static str> {
    function_of(SCRIPT, name)
}

/// Where in `lines` the first line holding `text` stands.
fn position(lines: &[&str], text: &str) -> usize {
    lines
        .iter()
        .position(|line| line.contains(text))
        .unwrap_or_else(|| panic!("no line holds `{text}`"))
}

/// Where the service's program is missing, the uninstaller judges by the boot
/// counter the service judges by (ADR-0237): the same value under the same
/// key, read as a DWORD. A script that read another value would compare the
/// state file's counter with a number that never matches, and deregister a
/// service within the very boot it may still have to hand back in.
#[test]
fn the_uninstaller_reads_the_boot_counter_the_service_reads() {
    let read = format!(
        "HKLM \"{}\" \"{}\"",
        hwcockpit_platform::BOOT_COUNTER_KEY,
        hwcockpit_platform::BOOT_COUNTER_VALUE
    );
    let body = function("un.StateFileBoot");
    let line = body[position(&body, &read)];
    assert!(
        line.starts_with("ReadRegDWORD "),
        "the counter is not read as a DWORD: {line}"
    );
    // And compared without sign, as both sides are DWORDs.
    assert!(body.iter().any(|line| line.starts_with("IntCmpU ")));
    // The file is the one the service writes, under the folder Windows
    // names rather than the environment (`Store::open` in restore.rs).
    position(&body, "\"$APPDATA\\HardwareCockpit\\state\\restore.json\"");
}

/// The uninstaller deregisters a service whose program is missing only where
/// ADR-0237 lets it: the service control manager reports it stopped, and no
/// state file of this boot is left - every other answer, "unknown" among
/// them, stops it before anything is removed.
#[test]
fn the_uninstaller_deregisters_only_a_stopped_service_of_an_earlier_boot() {
    let body = function("un.RemoveService");
    let deleting = position(&body, "sc.exe\" delete ${HWCOCKPIT_SERVICE}");
    let stopped = position(&body, "Call un.ServiceStopped");
    let boot = position(&body, "Call un.StateFileBoot");
    let stop = position(&body, "MessageBox MB_ICONSTOP \"$(serviceProgramMissing)\"");
    assert!(stopped < stop && boot < stop && stop < deleting);
    let condition = &body[boot..stop];
    for wanted in [
        "${If} $R1 != 1",
        "${OrIf} $R2 == \"this\"",
        "${OrIf} $R2 == \"unknown\"",
    ] {
        assert!(
            condition.contains(&wanted),
            "the stop before deregistering lacks `{wanted}`"
        );
    }
    assert_eq!(
        body[stop + 1..stop + 3],
        ["${EndIf}", "Abort"],
        "the stop does not stop"
    );

    // Stopped is SERVICE_STOPPED alone, and nothing else answers 1.
    let asked = function("un.ServiceStopped");
    assert_eq!(
        asked.iter().filter(|line| **line == "StrCpy $0 1").count(),
        1,
        "un.ServiceStopped answers 1 in more than one place"
    );
    position(&asked, "QueryServiceStatus");
}

/// The line of a language file that gives the word `name`.
fn word<'a>(file: &'a str, name: &str) -> &'a str {
    let opening = format!("LangString {name} ");
    file.lines()
        .find(|line| line.starts_with(&opening))
        .unwrap_or_else(|| panic!("no word {name}"))
}

/// Where the service's program is missing, the uninstaller names a restart
/// only where one can help. Where the state file's boot cannot be told - no
/// BootId, a file that cannot be read or judged - un.StateFileBoot answers
/// "unknown", a restart changes nothing of that, and only putting the program
/// back is named; every other stop names both ways out.
#[test]
fn the_uninstaller_names_a_restart_only_where_a_restart_can_help() {
    let body = function("un.RemoveService");
    let unknown = position(&body, "${If} $R2 == \"unknown\"");
    let reinstall = position(
        &body,
        "MessageBox MB_ICONSTOP \"$(serviceProgramMissingReinstall)\"",
    );
    let both = position(&body, "MessageBox MB_ICONSTOP \"$(serviceProgramMissing)\"");
    assert_eq!(reinstall, unknown + 1);
    assert_eq!(body[reinstall + 1], "${Else}");
    assert_eq!(both, reinstall + 2);

    for (file, restart) in [(GERMAN, "neu starten"), (ENGLISH, "restart the computer")] {
        assert!(
            word(file, "serviceProgramMissing").contains(restart),
            "serviceProgramMissing names no restart"
        );
        assert!(
            !word(file, "serviceProgramMissingReinstall").contains(restart),
            "serviceProgramMissingReinstall names a restart"
        );
    }
}

/// A state file whose counter the uninstaller cannot find - none, or more
/// than one - is judged as the service judges a damaged file (ADR-0239): by
/// its last write time against the boot's start, the wall clock less
/// GetTickCount64, with the service's margin (held to it in restore.rs). Older
/// is "other", younger "this", and a write time that cannot be read stays
/// "unknown". A counter that is there and no DWORD is a damaged file too,
/// judged the same way (decided on 2026-11-12), and no BootId is needed for
/// the write time.
#[test]
fn a_state_file_without_one_counter_is_judged_by_its_write_time() {
    let body = function("un.StateFileBoot");
    let counted = position(&body, "${If} $4 <> 1");
    assert_eq!(body[counted + 1], "Goto state_damaged");
    let boot_id = position(&body, "ReadRegDWORD ");
    let damaged = position(&body, "state_damaged:");
    let done = position(&body, "state_done:");
    assert!(counted < boot_id && boot_id < damaged && damaged < done);

    // Between the count and BootId, the number's checks: each one goes to
    // the write time. The digit loop's own jump back is no failure.
    let jumps: Vec<&&str> = body[counted + 2..boot_id]
        .iter()
        .filter(|line| line.starts_with("Goto ") && **line != "Goto state_digit")
        .collect();
    assert_eq!(jumps.len(), 5, "{jumps:?}");
    assert!(
        jumps.iter().all(|line| **line == "Goto state_damaged"),
        "{jumps:?}"
    );
    // The digit loop borrows $1, which held the path: it is set again
    // before the file's times are asked for.
    assert_eq!(
        body[damaged + 2],
        "StrCpy $1 \"$APPDATA\\HardwareCockpit\\state\\restore.json\""
    );

    let judged = &body[damaged..done];
    for wanted in [
        "System::Call \"kernel32::GetFileAttributesExW(w r1, i 0, p r2) i .r3\"",
        "System::Call \"*$2(i, i, i, i, i, i .r4, i .r5)\"",
        "System::Call \"kernel32::GetSystemTimeAsFileTime(*l .r5)\"",
        "System::Call \"kernel32::GetTickCount64() l .r6\"",
        "System::Int64Op $6 * 10000",
        "System::Int64Op $5 - $6",
        "System::Int64Op $4 + ${HWCOCKPIT_BEFORE_BOOT_MARGIN}",
        "System::Int64Op $4 < $5",
    ] {
        assert!(
            judged.contains(&wanted),
            "the write time is not judged with `{wanted}`"
        );
    }
    let asked = position(judged, "GetFileAttributesExW");
    assert_eq!(
        judged[asked + 1..asked + 4],
        ["${If} $3 = 0", "System::Free $2", "Goto state_done"],
        "a write time that cannot be read does not stay unknown"
    );
    let earlier = position(judged, "${If} $6 = 1");
    assert_eq!(
        judged[earlier + 1..earlier + 4],
        ["StrCpy $0 \"other\"", "${Else}", "StrCpy $0 \"this\""]
    );
}

/// What the uninstaller deregisters is what `--install` registered, under the
/// names the service uses: the service itself, from System32's `sc.exe`, and
/// its event source (`SOURCES` in `hwcockpit_platform::eventlog`).
#[test]
fn the_uninstaller_removes_what_it_deregisters() {
    let body = function("un.RemoveService");
    position(
        &body,
        "nsExec::ExecToLog '\"$SYSDIR\\sc.exe\" delete ${HWCOCKPIT_SERVICE}'",
    );
    // Removed, or marked for removal; anything else stops.
    position(&body, "${AndIfNot} $0 == 1072");
    let source = format!(
        "DeleteRegKey HKLM \"{}\\${{HWCOCKPIT_SERVICE}}\"",
        hwcockpit_platform::eventlog::SOURCES
    );
    position(&body, &source);
    // And the data folder is left, with the message saying so.
    let said = position(&body, "\"$(serviceDeregistered)\"");
    assert_eq!(body[said + 1], "StrCpy $DataUnsafe 3");
}

/// Where `--uninstall` ends with 13 - another run of the service, one with
/// `--console`, say, held the hardware all the while, and nothing was handed
/// back or removed (ADR-0248, decided on 2026-11-15) - the uninstaller stops
/// with a message of its own before anything is removed: what helps is to end
/// that run, not the restart the general message names.
#[test]
fn the_uninstaller_stops_where_another_run_of_the_service_holds_the_hardware() {
    let body = function("un.RemoveService");
    let ran = position(
        &body,
        "nsExec::ExecToLog '\"$INSTDIR\\hwcockpit-service.exe\" --uninstall --utf16'",
    );
    let held = position(&body, "${ElseIf} $0 == ${EXIT_ALREADY_RUNNING}");
    let general = position(&body, "${ElseIf} $0 != ${EXIT_OK}");
    assert!(
        ran < held && held < general,
        "13 falls to the general branch"
    );
    let code: Vec<&str> = body[held + 1..general]
        .iter()
        .copied()
        .filter(|line| !line.starts_with(';'))
        .collect();
    assert_eq!(
        code,
        [
            "MessageBox MB_ICONSTOP \"$(serviceHeld)\" /SD IDOK",
            "Abort"
        ],
        "the branch does not stop with its own message"
    );
    for (file, other, again) in [
        (GERMAN, "Ein anderer Lauf", "Deinstallation wiederholen"),
        (ENGLISH, "Another run", "run the uninstallation again"),
    ] {
        let said = word(file, "serviceHeld");
        assert!(
            said.contains(other) && said.contains("--console") && said.contains(again),
            "{said}"
        );
        assert!(!said.contains("$0"), "the code is no help here: {said}");
    }
}

/// Where `--install` ends with 13 - the service it registered ended at once
/// because another run of it holds the hardware (ADR-0248, decided on
/// 2026-11-15) - the installation is kept and says so in a message of its
/// own: installed, which run to end, and how the service then starts - not
/// the pointer to a log the run that ended never wrote.
#[test]
fn an_installation_beside_another_run_of_the_service_is_kept_and_says_so() {
    let body = function("InstallService");
    let ran = position(
        &body,
        "nsExec::ExecToLog '\"$INSTDIR\\hwcockpit-service.exe\" --install --utf16'",
    );
    let held = position(&body, "${ElseIf} $0 == ${EXIT_ALREADY_RUNNING}");
    let next = held
        + 1
        + body[held + 1..]
            .iter()
            .position(|line| line.starts_with("${ElseIf}") || *line == "${Else}")
            .expect("a branch after it");
    assert!(ran < held);
    let code: Vec<&str> = body[held + 1..next]
        .iter()
        .copied()
        .filter(|line| !line.starts_with(';'))
        .collect();
    assert_eq!(
        code,
        [
            "Call DropPrevious",
            "MessageBox MB_ICONEXCLAMATION \"$(serviceHeldInstalled)\" /SD IDOK"
        ],
        "the branch does not keep the installation with its own message"
    );
    for (file, installed, start) in [
        (
            GERMAN,
            "HardwareCockpit ist eingerichtet",
            "„Dienst starten“",
        ),
        (ENGLISH, "HardwareCockpit is installed", "“Start service”"),
    ] {
        let said = word(file, "serviceHeldInstalled");
        assert!(
            said.contains(installed) && said.contains("--console") && said.contains(start),
            "{said}"
        );
        assert!(!said.contains("logs"), "the log is no help here: {said}");
    }
}

/// An update puts the previous version back where the new service cannot be set
/// up, and only there (ADR-0227): not where it is set up, not where it is
/// registered and stops at once, which is an installation and not a broken one,
/// and not where it stops because another run of the service holds the hardware
/// (ADR-0248, decided on 2026-11-15) - an installation as well.
#[test]
fn an_update_is_put_back_only_where_its_service_could_not_be_set_up() {
    let body = function("InstallService");
    let mut branches: Vec<(String, Vec<&str>)> = Vec::new();
    for line in body {
        if line.starts_with("${If} $0 ==")
            || line.starts_with("${ElseIf} $0 ==")
            || line == "${Else}"
        {
            branches.push((line.to_owned(), Vec::new()));
        } else if let Some((_, lines)) = branches.last_mut() {
            lines.push(line);
        }
    }
    // With the program folder others may change (ADR-0040), which puts back
    // like every failure to set up.
    assert_eq!(branches.len(), 8, "{branches:?}");
    for (branch, lines) in &branches {
        let installed = branch.contains("${EXIT_OK}")
            || branch.contains("${EXIT_NOT_RUNNING}")
            || branch.contains("${EXIT_ALREADY_RUNNING}");
        assert_eq!(
            lines.contains(&"Call FailInstall"),
            !installed,
            "`{branch}` puts back where it should not, or does not where it should"
        );
        assert_eq!(
            lines.contains(&"Call DropPrevious"),
            installed,
            "`{branch}` keeps or drops the previous version wrongly"
        );
    }

    // Set aside after the service has stopped and before the first program
    // is copied over the old one.
    let section: Vec<&str> = SCRIPT
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "Section \"-HardwareCockpit\"")
        .take_while(|line| *line != "SectionEnd")
        .collect();
    let stopping = position(&section, "Call StopService");
    let aside = position(&section, "Call MoveAside");
    let copying = position(&section, "File ");
    assert!(stopping < aside && aside < copying);

    // What could not be deleted afterwards goes with the uninstaller.
    for program in [
        "hwcockpit-ui.exe",
        "hwcockpit-service.exe",
        "hwcockpit-cli.exe",
    ] {
        let deleted = format!("Delete \"$INSTDIR\\{program}.previous\"");
        assert!(
            SCRIPT.lines().filter(|line| line.trim() == deleted).count() == 2,
            "`{deleted}` is not there twice - after an update and when uninstalling"
        );
    }
}

/// Where one of the three programs cannot be moved aside, an update stops
/// before anything is copied (ADR-0227): the ones moved go back, the service
/// stopped for the update is started again, and the message names the program
/// and says that nothing was changed. Going on would leave an update without a
/// way back.
#[test]
fn an_update_stops_before_copying_where_a_program_cannot_be_moved_aside() {
    let body = function("MoveAside");
    // Each program is named in $R0 and tried only while the ones before it
    // moved; $R0 then names the one that failed.
    let tried: Vec<usize> = body
        .iter()
        .enumerate()
        .filter(|(_, line)| **line == "Call SetAside")
        .map(|(at, _)| at)
        .collect();
    assert_eq!(tried.len(), 3, "{body:?}");
    for (number, at) in tried.iter().enumerate() {
        assert!(body[at - 2].starts_with("StrCpy $R0 \"hwcockpit-"));
        assert_eq!(body[at - 1], "Push $R0");
        if number > 0 {
            assert_eq!(body[at - 3], "${If} $R8 = 1", "tried after a failure");
        }
    }

    let kept = position(&body, "StrCpy $Previous 1");
    let undone = position(&body, "Call UndoAside");
    let started = position(&body, "Call StartStopped");
    let said = position(&body, "MessageBox MB_ICONSTOP \"$(updateNotMoved)\"");
    assert!(kept < undone && undone < started && started < said);
    assert_eq!(body[kept + 1], "Return");
    assert_eq!(
        body.iter()
            .filter(|line| **line == "Call UndoAside")
            .count(),
        3
    );
    assert_eq!(body[said + 1..said + 3], ["StrCpy $Failed 1", "Abort"]);
    assert!(
        !SCRIPT.contains("previousNotKept"),
        "an update still goes on without a way back somewhere"
    );
    for (file, unchanged) in [
        (GERMAN, "Es wurde nichts verändert"),
        (ENGLISH, "Nothing was changed"),
    ] {
        let said = word(file, "updateNotMoved");
        assert!(said.contains("$R0") && said.contains(unchanged), "{said}");
    }

    // Stopped and started again from System32 - never an sc.exe beside the
    // package - and started only where StopService stopped a running one.
    let stopping = function("StopService");
    assert_eq!(stopping[0], "StrCpy $Stopped 0");
    let asked = position(
        &stopping,
        "nsExec::ExecToLog '\"$SYSDIR\\sc.exe\" stop ${HWCOCKPIT_SERVICE}'",
    );
    let marked = position(&stopping, "StrCpy $Stopped 1");
    assert_eq!(stopping[marked - 1], "${If} $R2 == 0");
    assert!(asked < marked);
    let starting = function("StartStopped");
    assert_eq!(starting[..2], ["${If} $Stopped != 1", "Return"]);
    position(
        &starting,
        "nsExec::ExecToLog '\"$SYSDIR\\sc.exe\" start ${HWCOCKPIT_SERVICE}'",
    );
}

/// The build script, which compiles the package.
const BUILD: &str = include_str!("../../../scripts/build-installer.ps1");

/// `-Release` with a certificate checks the uninstaller's signature as it
/// checks the programs' and the package's (ADR-0227). The uninstaller is out of
/// reach once it is packed, so makensis copies it after signing it, to a place
/// only a signed release names, and the script checks the copy; any other build
/// names none and copies nothing. Without a certificate a release is built
/// unsigned rather than refused (ADR-0274).
#[test]
fn a_release_checks_the_signature_of_the_uninstaller_inside_the_package() {
    let script: Vec<&str> = SCRIPT.lines().map(str::trim).collect();
    let signing = position(&script, "!uninstfinalize '\"${SIGNTOOL}\" sign ");
    let copying = position(
        &script,
        "!uninstfinalize 'copy /b /y \"%1\" \"${UNINSTALLER_COPY}\"' = 0",
    );
    assert!(signing < copying, "the copy is taken before the signing");
    assert_eq!(script[copying - 1], "!ifdef UNINSTALLER_COPY");
    assert_eq!(script[copying + 1], "!endif");

    // The script's own lines, as they stand: a block at the top level closes
    // with a `}` at the start of a line.
    let lines: Vec<&str> = BUILD.lines().collect();
    let at = |text: &str| {
        lines
            .iter()
            .position(|line| line.contains(text))
            .unwrap_or_else(|| panic!("build-installer.ps1 has no line `{text}`"))
    };
    let only_in_a_signed_release = |line: usize| {
        let opened = lines[..line]
            .iter()
            .rposition(|line| *line == "if ($Release -and $Thumbprint) {")
            .expect("a block for a signed release");
        assert!(
            !lines[opened..line].contains(&"}"),
            "`{}` is not inside `if ($Release -and $Thumbprint)`",
            lines[line].trim()
        );
    };
    let named = at("$defines += \"/DUNINSTALLER_COPY=$uninstallerCopy\"");
    let compiled = at("Invoke-MakeNsis -Path (Join-Path $windows 'installer.nsi')");
    let checked = at("Assert-Signature $uninstallerCopy");
    assert!(named < compiled && compiled < checked);
    only_in_a_signed_release(named);
    only_in_a_signed_release(checked);
    assert!(
        !BUILD.contains("throw ('Ein Release wird nur signiert gebaut"),
        "a release still refuses without a certificate"
    );
}

/// The security policy, which names the way to report (ADR-0273).
const POLICY: &str = include_str!("../../../SECURITY.md");

/// ADR-0273: a release refuses, inside `if ($Release)`, while `SECURITY.md`
/// carries the placeholder the script names or no link to the repository's
/// private reporting on GitHub. Since the move (ADR-0296) the policy carries
/// the link and not the placeholder, and no e-mail address to report to.
#[test]
fn a_release_waits_for_the_link_to_report_on_github() {
    let lines: Vec<&str> = BUILD.lines().collect();
    let at = |text: &str| {
        lines
            .iter()
            .position(|line| line.contains(text))
            .unwrap_or_else(|| panic!("build-installer.ps1 has no line `{text}`"))
    };
    let placeholder = lines[at("$reportingPlaceholder = '")]
        .trim()
        .strip_prefix("$reportingPlaceholder = '")
        .and_then(|rest| rest.strip_suffix('\''))
        .expect("the placeholder in quotes");
    assert_eq!(placeholder, "REPORTING-LINK-NOT-SET");
    assert!(
        lines[at("$reportingLink = '")].contains("/security/advisories/new"),
        "the link the script waits for is not GitHub's private reporting"
    );
    let refused = at("throw ('SECURITY.md names no link yet");
    let opened = lines[..refused]
        .iter()
        .rposition(|line| *line == "if ($Release) {")
        .expect("a block for a release");
    assert!(
        !lines[opened..refused].contains(&"}"),
        "the policy is asked outside `if ($Release)`"
    );
    let asked = lines[opened..refused].join("\n");
    assert!(
        asked.contains("-SimpleMatch $reportingPlaceholder"),
        "{asked}"
    );
    assert!(
        asked.contains("-not (Select-String -LiteralPath $policy -Pattern $reportingLink"),
        "{asked}"
    );

    assert!(
        !POLICY.contains(placeholder),
        "SECURITY.md still carries the placeholder the release waits for"
    );
    assert!(
        POLICY.contains("https://github.com/AZ9W/hwcockpit/security/advisories/new"),
        "SECURITY.md names no link to the repository's private reporting"
    );
    assert!(!POLICY.contains('@'), "an e-mail address in SECURITY.md");
}

/// The script that builds the diagnostic bundle, which waits for the
/// advisories as the package does (decided on 2026-11-18).
const DIAGNOSTIC: &str = include_str!("../../../scripts/build-diagnostic.ps1");

/// What both release scripts wait for, with their one list of exceptions.
const ADVISORIES: &str = include_str!("../../../scripts/advisories.ps1");

/// ADR-0261: a release asks `cargo deny check advisories` before it builds
/// anything, inside `if ($Release)` - the package's and, decided on
/// 2026-11-18, the diagnostic bundle's -, and writes the exceptions that held
/// beside what it built before its SHA256SUMS; every exception names its
/// RUSTSEC number, a reason, the day it was written and the last day it
/// holds, and none may hold longer than 90 days. What cargo deny says goes to
/// the host: left in the pipeline, it would be part of what the check returns
/// and be recorded as an exception that held.
#[test]
fn a_release_waits_for_the_advisories() {
    for (name, script) in [
        ("build-installer.ps1", BUILD),
        ("build-diagnostic.ps1", DIAGNOSTIC),
    ] {
        let lines: Vec<&str> = script.lines().collect();
        let at = |text: &str| {
            lines
                .iter()
                .position(|line| line.contains(text))
                .unwrap_or_else(|| panic!("{name} has no line `{text}`"))
        };
        let inside_a_release = |line: usize, what: &str| {
            let opened = lines[..line]
                .iter()
                .rposition(|each| *each == "if ($Release) {")
                .unwrap_or_else(|| panic!("{name}: no block for a release before {what}"));
            assert!(
                !lines[opened..line].contains(&"}"),
                "{name}: {what} outside `if ($Release)`"
            );
            opened
        };
        let asked = at("$heldExceptions = Assert-Advisories -Exceptions $advisoryExceptions");
        let opened = inside_a_release(asked, "the advisories are asked");
        assert!(
            asked < at("Write-Host \"Release from commit $commit\""),
            "{name}: asked after the release began"
        );
        assert!(
            at(". (Join-Path $PSScriptRoot 'advisories.ps1')") < opened,
            "{name}: defined after its call"
        );
        let recorded = at("$sums += Write-AdvisoryRecord -Held $heldExceptions");
        inside_a_release(recorded, "the exceptions are recorded");
        assert!(
            recorded < at("'SHA256SUMS'), $sums"),
            "{name}: recorded after SHA256SUMS was written"
        );
    }

    let lines: Vec<&str> = ADVISORIES.lines().collect();
    let at = |text: &str| {
        lines
            .iter()
            .position(|line| line.contains(text))
            .unwrap_or_else(|| panic!("advisories.ps1 has no line `{text}`"))
    };
    at("function Assert-Advisories {");
    at("function Write-AdvisoryRecord {");
    let checked = lines[at("& cargo deny --locked")];
    assert!(checked.contains("check advisories"));
    assert!(
        checked.trim_end().ends_with("| Out-Host"),
        "what cargo deny says would be returned as an exception that held: {checked}"
    );
    assert_eq!(
        lines[at("$advisoryExceptionDays = ")].trim(),
        "$advisoryExceptionDays = 90"
    );

    let listed = at("$advisoryExceptions = @(");
    let closed = listed
        + lines[listed..]
            .iter()
            .position(|line| *line == ")")
            .expect("the list ends");
    for line in &lines[listed + 1..closed] {
        let entry = line.trim();
        if entry.is_empty() || entry.starts_with('#') {
            continue;
        }
        for field in ["Id = 'RUSTSEC-", "Reason = '", "Written = '", "Until = '"] {
            assert!(
                entry.contains(field),
                "an exception without {field}: {entry}"
            );
        }
    }
}

/// An older package asks before it installs over a newer one, with "No" as the
/// default, and a silent installation takes the default (ADR-0227).
#[test]
fn an_older_version_is_installed_only_on_a_yes() {
    let body = function("AskOlder");
    let asked = body[position(&body, "\"$(olderVersion)\"")];
    for wanted in ["MB_YESNO", "MB_DEFBUTTON2", "/SD IDNO", "IDYES "] {
        assert!(
            asked.contains(wanted),
            "the question lacks {wanted}: {asked}"
        );
    }
    let section: Vec<&str> = SCRIPT
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "Section \"-HardwareCockpit\"")
        .collect();
    assert!(
        position(&section, "Call AskOlder") < position(&section, "Call StopService"),
        "the question comes after something was stopped"
    );
}

/// ADR-0286: the notice of what HardwareCockpit can do to the hardware stands after
/// the licence and before anything is installed, with every paragraph of its text
/// in a field that breaks its lines; "Next" is greyed until the box under it is
/// ticked. The page is skipped where an installation here recorded this text as
/// read, and the record is written only where the page was left in this run - never
/// by a silent installation, which shows no page.
#[test]
fn the_notice_stands_after_the_licence_and_is_recorded_only_where_it_was_read() {
    let lines: Vec<&str> = SCRIPT.lines().map(str::trim).collect();
    let licence = position(&lines, "!insertmacro MUI_PAGE_LICENSE");
    let notice = position(&lines, "Page custom NoticeShow NoticeLeave");
    let files = position(&lines, "!insertmacro MUI_PAGE_INSTFILES");
    assert!(
        licence < notice && notice < files,
        "the notice is not between the licence and the installation"
    );

    let show = function("NoticeShow");
    let read = position(
        &show,
        "ReadRegDWORD $0 HKLM \"${HWCOCKPIT_ENTRY}\" \"${HWCOCKPIT_NOTICE_RECORD}\"",
    );
    assert_eq!(show[read + 1], "${If} $0 >= ${HWCOCKPIT_NOTICE}");
    assert_eq!(show[read + 2], "Abort", "a text read is shown again");
    let field = position(&show, "nsDialogs::CreateControl EDIT ");
    assert!(
        show[field].contains("${ES_MULTILINE}") && !show[field].contains("__NSD_Text_STYLE"),
        "a field that scrolls sideways does not break its lines: {}",
        show[field]
    );
    let mut before = field;
    for paragraph in ["noticeOne", "noticeTwo", "noticeThree", "noticeFour"] {
        let said = position(&show, &format!("\"STR:$({paragraph})"));
        assert!(before < said, "{paragraph} out of its order");
        before = said;
    }
    let ticked = position(&show, "${NSD_CreateCheckbox}");
    assert!(show[ticked].contains("\"$(noticeBox)\""));
    assert!(position(&show, "${NSD_OnClick} $NoticeBox NoticeClicked") > ticked);
    let next = position(&show, "GetDlgItem $0 $HWNDPARENT 1");
    assert_eq!(show[next + 1], "EnableWindow $0 0", "Next is not greyed");
    assert!(next < position(&show, "nsDialogs::Show"));

    let clicked = function("NoticeClicked");
    let checked = position(&clicked, "${If} $1 == ${BST_CHECKED}");
    assert_eq!(clicked[checked + 1], "EnableWindow $0 1");
    assert_eq!(clicked[checked + 3], "EnableWindow $0 0");

    assert_eq!(function("NoticeLeave"), ["StrCpy $NoticeTicked 1"]);
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.starts_with("StrCpy $NoticeTicked"))
            .count(),
        1,
        "the page left is not the only thing that counts as read"
    );
    let entry = function("WriteEntry");
    let written = position(
        &entry,
        "WriteRegDWORD HKLM \"${HWCOCKPIT_ENTRY}\" \"${HWCOCKPIT_NOTICE_RECORD}\" ${HWCOCKPIT_NOTICE}",
    );
    assert_eq!(entry[written - 1], "${If} $NoticeTicked == 1");
    assert_eq!(entry[written + 1], "${EndIf}");
}

/// What a word of a language file says: the text between its quotes, with
/// NSIS's escaped quotation mark as the mark it stands for.
fn said(file: &'static str, name: &str) -> String {
    let line = word(file, name);
    let from = line.find('"').expect("an opening quote") + 1;
    let to = line.rfind('"').expect("a closing quote");
    line.get(from..to)
        .expect("a text between the quotes")
        .replace("$\\\"", "\"")
}

/// ADR-0286: the setup package's page and the window's notice before the
/// setup say the same - the heading, the four paragraphs word for word, in
/// both languages - under the same number, so that a text changed in one
/// place and not in the other, or changed without its number raised in
/// both, fails here.
#[test]
fn the_setup_package_says_the_notice_the_window_says() {
    use crate::preferences::Preferences;
    use crate::words::Speech;

    for (file, language) in [(GERMAN, "de"), (ENGLISH, "en")] {
        // The language as `ui.json` names it; the notice says no unit.
        let speech = Speech::of(&Preferences {
            language: Some(language.to_owned()),
            ..Preferences::default()
        });
        assert_eq!(said(file, "noticeTitle"), speech.notice_title());
        let paragraphs = ["noticeOne", "noticeTwo", "noticeThree", "noticeFour"];
        for (name, paragraph) in paragraphs.into_iter().zip(speech.notice_paragraphs()) {
            assert_eq!(said(file, name), paragraph, "{name}, {language}");
        }
    }
    let number = SCRIPT
        .lines()
        .find_map(|line| line.strip_prefix("!define HWCOCKPIT_NOTICE "))
        .expect("the notice's number");
    assert_eq!(number.trim(), crate::setup::NOTICE.to_string());
}

/// The uninstaller runs elevated and deletes the service's data folder with
/// everything in it, so it takes the folder from Windows and never from an
/// environment variable, which whoever started it may have set to anywhere.
#[test]
fn the_uninstaller_takes_no_folder_from_the_environment() {
    for line in SCRIPT.lines() {
        let code = line.split(';').next().unwrap_or_default();
        assert!(
            !code.contains("ReadEnvStr"),
            "installer.nsi reads the environment: {line}"
        );
    }
    // Once, under `SetShellVarContext all`: the service's folder in
    // ProgramData. The window's folders under `current` are deleted by
    // name, below.
    assert_eq!(
        SCRIPT
            .matches("RMDir /r \"$APPDATA\\HardwareCockpit\"")
            .count(),
        1,
        "installer.nsi no longer deletes the service's folder by the shell's name for it"
    );
}

/// The folders of the user who uninstalls lie in a profile a program of theirs
/// may change without elevation, so the elevated uninstaller deletes them by
/// name, never by `RMDir /r`, which follows a junction inside - and only once
/// it has seen that the folder is not a link itself.
#[test]
fn the_uninstaller_deletes_this_user_s_folders_without_following_a_link() {
    let body = function("un.DeleteOwnFolders");
    assert!(
        !body.iter().any(|line| line.contains("RMDir /r")),
        "a recursive delete in the user's profile: {body:?}"
    );
    assert!(
        body.iter()
            .any(|line| line.trim() == "SetShellVarContext current"),
        "{body:?}"
    );
    for folder in [
        "$APPDATA\\HardwareCockpit",
        "$LOCALAPPDATA\\HardwareCockpit\\logs",
    ] {
        let judged = position(&body, &format!("StrCpy $1 \"{folder}\""));
        let first_delete = body
            .iter()
            .position(|line| line.contains(&format!("Delete \"{folder}\\")))
            .unwrap_or_else(|| panic!("nothing deleted in {folder}"));
        assert!(
            judged < first_delete,
            "{folder} deleted in before it was looked at"
        );
        assert!(
            body[judged..first_delete]
                .iter()
                .any(|line| line.trim() == "Call un.KindOf"),
            "{folder} not looked at for a link"
        );
    }
    assert!(
        function("un.DeleteData")
            .iter()
            .any(|line| line.trim() == "Call un.DeleteOwnFolders"),
        "the box no longer deletes the user's folders"
    );
}

/// The lines of the script's section `name`, trimmed, from `Section` to
/// before `SectionEnd`.
fn section(name: &str) -> Vec<&'static str> {
    let opening = format!("Section \"{name}\"");
    let lines: Vec<&'static str> = SCRIPT
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != opening)
        .take_while(|line| *line != "SectionEnd")
        .collect();
    assert!(!lines.is_empty(), "no section {name}");
    lines
}

/// ADR-0267: the installer records that it brought PawnIO only where this run
/// ran PawnIO's setup, the setup ended with success - 0, or 3010 for a restart
/// -, and no PawnIO was there before: neither its entry under "Apps" nor its
/// driver registered with Windows without one. A PawnIO this run updated was
/// there before and is not recorded, and a setup that could not be started at
/// all is no success.
#[test]
fn only_a_pawnio_this_installer_brought_onto_a_machine_without_one_is_recorded() {
    for defined in [
        "!define HWCOCKPIT_PAWNIO_RECORD \"PawnIOInstalledByHardwareCockpit\"",
        "!define HWCOCKPIT_PAWNIO_SERVICE \"SYSTEM\\CurrentControlSet\\Services\\PawnIO\"",
    ] {
        assert!(
            SCRIPT.lines().any(|line| line.trim() == defined),
            "installer.nsi does not say `{defined}`"
        );
    }
    let body = function("InstallDriver");
    let entry = position(
        &body,
        "ReadRegStr $R2 HKLM \"${HWCOCKPIT_PAWNIO_KEY}\" \"DisplayVersion\"",
    );
    let service = position(
        &body,
        "ReadRegDWORD $R7 HKLM \"${HWCOCKPIT_PAWNIO_SERVICE}\" \"Type\"",
    );
    let ran = position(
        &body,
        "ExecWait '\"$INSTDIR\\PawnIO_setup.exe\" -install -silent' $R5",
    );
    let written = position(
        &body,
        "WriteRegDWORD HKLM \"${HWCOCKPIT_ENTRY}\" \"${HWCOCKPIT_PAWNIO_RECORD}\" 1",
    );
    assert!(entry < service && service < ran && ran < written);

    // Either sign of a PawnIO there before marks it, and nothing unmarks it.
    let before = position(&body, "StrCpy $R6 0");
    assert!(entry < before && before < service);
    let marked: Vec<usize> = body
        .iter()
        .enumerate()
        .filter(|(_, line)| **line == "StrCpy $R6 1")
        .map(|(at, _)| at)
        .collect();
    assert_eq!(marked.len(), 2, "{body:?}");
    assert_eq!(body[marked[0] - 1], "${IfNot} $R2 == \"\"");
    assert_eq!(body[service - 1], "ClearErrors");
    assert_eq!(body[service + 1], "${IfNot} ${Errors}");
    assert_eq!(marked[1], service + 2);
    assert!(marked.iter().all(|at| *at < ran));

    // Written only on a success, and only where nothing was there before.
    assert_eq!(
        body[written - 3..written],
        ["${If} $R5 == 0", "${OrIf} $R5 == 3010", "${If} $R6 = 0"],
    );
    assert_eq!(body[written + 1..written + 3], ["${EndIf}", "${EndIf}"]);
    // A setup that never ran: the error flag, and a number compared as text,
    // since an empty one compared as a number reads as 0.
    assert_eq!(body[ran - 1], "ClearErrors");
    assert_eq!(
        body[ran + 1..ran + 4],
        ["${If} ${Errors}", "StrCpy $R5 \"error\"", "${EndIf}"]
    );
    assert!(
        !body.iter().any(|line| line.contains("$R5 = ")),
        "the setup's number is compared as a number: {body:?}"
    );
}

/// ADR-0267: the record is kept across updates. Nothing writes it but
/// InstallDriver, nothing deletes it by name, the entry under "Apps" is written
/// value by value (WriteEntry) and deleted in one place only, the uninstaller's
/// section, which reads the record before (un.onInit).
#[test]
fn an_update_keeps_the_record_of_the_pawnio_this_installer_brought() {
    let code: Vec<&str> = SCRIPT
        .lines()
        .map(|line| line.split(';').next().unwrap_or_default().trim())
        .collect();
    let naming: Vec<&&str> = code
        .iter()
        .filter(|line| line.contains("${HWCOCKPIT_PAWNIO_RECORD}"))
        .collect();
    assert_eq!(
        naming
            .iter()
            .filter(|line| line.starts_with("WriteReg"))
            .count(),
        1,
        "{naming:?}"
    );
    assert!(
        naming.iter().all(|line| !line.starts_with("DeleteReg")),
        "the record is deleted by name: {naming:?}"
    );
    position(
        &function("InstallDriver"),
        "WriteRegDWORD HKLM \"${HWCOCKPIT_ENTRY}\" \"${HWCOCKPIT_PAWNIO_RECORD}\" 1",
    );

    let entry_deleted = "DeleteRegKey HKLM \"${HWCOCKPIT_ENTRY}\"";
    assert_eq!(
        code.iter().filter(|line| **line == entry_deleted).count(),
        1,
        "the entry is deleted in more than one place"
    );
    position(&section("Uninstall"), entry_deleted);
    assert!(
        !function("WriteEntry")
            .iter()
            .any(|line| line.starts_with("Delete")),
        "an update deletes something of the entry"
    );
}

/// ADR-0267: the box "PawnIO entfernen" appears on the confirm page only where
/// the record is there and PawnIO's entry under "Apps" still names an
/// uninstaller - not ticked, and with the sentence beneath it that other
/// programs may use the driver. What it says is taken only where it was shown.
#[test]
fn the_box_to_remove_pawnio_appears_only_where_it_was_recorded_and_is_still_installed() {
    position(
        &function("un.onInit"),
        "ReadRegDWORD $DriverRecorded HKLM \"${HWCOCKPIT_ENTRY}\" \"${HWCOCKPIT_PAWNIO_RECORD}\"",
    );

    let shown = function("un.ConfirmShow");
    let reset = position(&shown, "StrCpy $DriverBox 0");
    let recorded = position(&shown, "${If} $DriverRecorded == 1");
    let asked = position(&shown, "Call un.DriverRemover");
    let installed = position(&shown, "${IfNot} $1 == \"\"");
    let worded = position(&shown, "StrCpy $1 \"$(driverBox)\"");
    let sentence = position(&shown, "StrCpy $1 \"$(driverShared)\"");
    assert!(
        reset < recorded
            && recorded < asked
            && asked < installed
            && installed < worded
            && worded < sentence
    );
    assert_eq!(shown[asked + 1], "Pop $1");
    assert!(shown[worded + 1].contains("CreateWindowExW(i 0, w 'BUTTON', w r1, i r9,"));
    assert!(shown[sentence + 1].contains("CreateWindowExW(i 0, w 'STATIC', w r1, i r9,"));
    // Both made inside the two conditions, which close at the page's end.
    let closed: Vec<usize> = shown
        .iter()
        .enumerate()
        .skip(recorded)
        .filter(|(_, line)| **line == "${EndIf}")
        .map(|(at, _)| at)
        .collect();
    assert_eq!(closed, [shown.len() - 2, shown.len() - 1]);
    // Not ticked: nothing on the page ticks a box.
    assert!(!shown.iter().any(|line| line.contains("BM_SETCHECK")));

    let left = function("un.ConfirmLeave");
    let unticked = position(&left, "StrCpy $DriverTicked 0");
    let shown_only = position(&left, "${If} $DriverBox <> 0");
    let ticked = position(&left, "StrCpy $DriverTicked 1");
    assert!(unticked < shown_only && shown_only < ticked);

    // Still installed: the entry names an uninstaller, the quiet one first.
    let remover = function("un.DriverRemover");
    let quiet = position(
        &remover,
        "ReadRegStr $0 HKLM \"${HWCOCKPIT_PAWNIO_KEY}\" \"QuietUninstallString\"",
    );
    let plain = position(
        &remover,
        "ReadRegStr $0 HKLM \"${HWCOCKPIT_PAWNIO_KEY}\" \"UninstallString\"",
    );
    assert!(quiet < plain);
    assert_eq!(remover[plain - 1], "${If} $0 == \"\"");
    assert_eq!(
        [remover[0], remover[remover.len() - 1]],
        ["Push $0", "Exch $0"]
    );

    for (file, label, others) in [
        (GERMAN, "PawnIO entfernen", "Andere Programme"),
        (ENGLISH, "Remove PawnIO", "Other programs"),
    ] {
        let box_said = word(file, "driverBox");
        assert!(box_said.ends_with(&format!("\"{label}\"")), "{box_said}");
        let said = word(file, "driverShared");
        assert!(said.contains(others), "{said}");
    }
}

/// ADR-0267: PawnIO is removed by its own uninstaller, the command its entry
/// under "Apps" names, run and waited for with its exit code - and
/// HardwareCockpit deletes no file of the driver, stops none of its services
/// and removes none of its keys itself.
#[test]
fn pawnio_is_removed_by_its_own_uninstaller_and_waited_for() {
    let body = function("un.RemoveDriver");
    let asked = position(&body, "Call un.DriverRemover");
    assert_eq!(body[asked + 1], "Pop $R3");
    let run = position(&body, "ExecWait $R3 $R5");
    assert_eq!(body[run - 1], "ClearErrors");
    assert!(asked < run);
    // Nothing runs where its entry names no uninstaller.
    let none = position(&body, "${If} $R3 == \"\"");
    assert!(asked < none && none < run);
    assert!(
        body[none..run].contains(&"Return"),
        "an empty command is run"
    );
    assert!(
        !body.iter().any(|line| line.starts_with("Delete")
            || line.starts_with("RMDir")
            || line.starts_with("nsExec")
            || line.starts_with("Exec ")),
        "{body:?}"
    );

    for line in SCRIPT.lines() {
        let code = line.split(';').next().unwrap_or_default();
        let removes = ["Delete", "RMDir", "sc.exe"]
            .iter()
            .any(|removing| code.contains(removing));
        let driver = [
            "${HWCOCKPIT_PAWNIO_KEY}",
            "${HWCOCKPIT_PAWNIO_SERVICE}",
            "PawnIO.sys",
            "\\PawnIO\\",
        ]
        .iter()
        .any(|part| code.contains(part));
        assert!(
            !(removes && driver),
            "the uninstaller removes a part of PawnIO itself: {line}"
        );
    }
}

/// ADR-0267: a silent uninstallation never removes PawnIO, whatever the record
/// says. un.RemoveDriver says that PawnIO stays and returns before anything
/// runs, as where the box was not shown or not ticked; the section asks it
/// where it said PawnIO stays before.
#[test]
fn a_silent_uninstallation_never_removes_pawnio() {
    let body = function("un.RemoveDriver");
    assert_eq!(
        body[..4],
        [
            "${If} $DriverTicked != 1",
            "${OrIf} ${Silent}",
            "Call un.SayDriverStays",
            "Return"
        ]
    );
    assert!(position(&body, "ExecWait ") > 4);

    let uninstall = section("Uninstall");
    let data = position(&uninstall, "Call un.DeleteData");
    let driver = position(&uninstall, "Call un.RemoveDriver");
    assert!(data < driver);
    assert!(
        !uninstall.contains(&"Call un.SayDriverStays"),
        "the section still says PawnIO stays whatever the box says"
    );
    // After the service is gone, which no longer holds the driver open.
    assert!(position(&uninstall, "Call un.RemoveService") < driver);
}

/// ADR-0267: where PawnIO's uninstaller cannot be started or ends with anything
/// but 0 or 3010, the uninstallation goes on and says so in both languages -
/// HardwareCockpit is removed, the driver stays, and how to remove it later.
/// 3010, ERROR_SUCCESS_REBOOT_REQUIRED, is a removal that waits for a restart,
/// said as such.
#[test]
fn a_failed_removal_of_pawnio_lets_the_uninstallation_go_on_and_says_so() {
    let body = function("un.RemoveDriver");
    let run = position(&body, "ExecWait $R3 $R5");
    assert_eq!(
        body[run + 1..],
        [
            "${If} ${Errors}",
            "MessageBox MB_ICONEXCLAMATION \"$(driverRemoverNotStarted)\" /SD IDOK",
            "${ElseIf} $R5 == 0",
            "DetailPrint \"$(driverRemoved)\"",
            "${ElseIf} $R5 == 3010",
            "MessageBox MB_ICONINFORMATION \"$(driverRemovedRestart)\" /SD IDOK",
            "${Else}",
            "MessageBox MB_ICONEXCLAMATION \"$(driverNotRemoved)\" /SD IDOK",
            "${EndIf}",
        ]
    );
    assert!(!body.contains(&"Abort"), "a failed removal stops: {body:?}");
    let uninstall = section("Uninstall");
    let driver = position(&uninstall, "Call un.RemoveDriver");
    assert!(
        uninstall[driver + 1..]
            .iter()
            .any(|line| line.starts_with("DeleteRegValue HKCU")),
        "nothing of the uninstallation comes after PawnIO's removal"
    );

    for (file, stays, removed, code) in [
        (
            GERMAN,
            "bleibt installiert",
            "HardwareCockpit wird trotzdem entfernt",
            "(Code $R5)",
        ),
        (
            ENGLISH,
            "stays installed",
            "HardwareCockpit is removed all the same",
            "(code $R5)",
        ),
    ] {
        for name in ["driverNotRemoved", "driverRemoverNotStarted"] {
            let said = word(file, name);
            assert!(
                said.contains(stays) && said.contains(removed) && said.contains("Apps"),
                "{said}"
            );
        }
        let said = word(file, "driverNotRemoved");
        assert!(said.contains(code), "{said}");
        let said = word(file, "driverRemovedRestart");
        assert!(!said.contains(stays), "{said}");
    }
}

/// ADR-0291: the package installs the source of the PawnIO modules beside
/// the licence it stands under, whole and under the archive's own name,
/// takes an earlier release's away first, and removes it when uninstalling.
///
/// The name is a pattern because the release is the modules' and written
/// down with them (`MODULE_SOURCE_ARCHIVE` in `hwcockpit-hw`, whose tests
/// hold that the folder has the one archive of that release and no other).
#[test]
fn the_package_carries_the_modules_source_and_takes_it_away_again() {
    let section: Vec<&str> = SCRIPT
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "Section \"-HardwareCockpit\"")
        .take_while(|line| *line != "SectionEnd")
        .collect();
    let folder = position(&section, "SetOutPath \"$INSTDIR\"");
    let licence = position(&section, "modules\\LICENSE-LGPL-2.1.txt\"");
    let earlier = section
        .iter()
        .position(|line| *line == "Delete \"$INSTDIR\\PawnIO.Modules-*-source.zip\"")
        .expect("an earlier release's archive is not taken away");
    let copied = section
        .iter()
        .position(|line| {
            *line
                == "File \"${HWCOCKPIT_ROOT}\\crates\\hwcockpit-hw\\modules\\PawnIO.Modules-*-source.zip\""
        })
        .expect("the archive is not installed, or not under its own name");
    assert!(folder < licence && licence < earlier && earlier < copied);

    let uninstall: Vec<&str> = SCRIPT
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "Section \"Uninstall\"")
        .take_while(|line| *line != "SectionEnd")
        .collect();
    let removed = uninstall
        .iter()
        .position(|line| *line == "Delete \"$INSTDIR\\PawnIO.Modules-*-source.zip\"")
        .expect("the uninstaller leaves the archive");
    assert!(removed < position(&uninstall, "RMDir \"$INSTDIR\""));
}
