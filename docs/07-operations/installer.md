Status: Draft | Updated: 2026-12-06

# Installer

An NSIS package installs per machine (ADR-0040). It puts the files in place and leaves everything else to `hwcockpit-service.exe --install` – the same program that a developer calls by hand.

The package is an NSIS script of the project's own (ADR-0219): `crates/hwcockpit-ui/windows/installer.nsi`, with its words in `crates/hwcockpit-ui/windows/lang/German.nsh` and `English.nsh` and the shortcut's name in `crates/hwcockpit-ui/windows/shortcut.nsh`. `scripts/build-installer.ps1` compiles it (see [Building](#building)). The sections below cite the script's functions by name.

## What is in the package

| File in `%ProgramFiles%\HardwareCockpit` | Where from |
|---|---|
| `hwcockpit-ui.exe` | the window, built by Cargo |
| `hwcockpit-service.exe` | the service; built by Cargo as `hwcockpitd.exe` and installed under this name (ADR-0130) |
| `hwcockpit-cli.exe` | the command line; built by Cargo as `hwcockpit.exe` (ADR-0096) |
| `PawnIO_setup.exe` | the kernel driver, unmodified from the official release (ADR-0013) |
| `LICENSE.txt` | `LICENSE`, HardwareCockpit's licence (MPL-2.0) |
| `THIRD-PARTY-NOTICES.txt` | `THIRD-PARTY-NOTICES` |
| `LICENSE-LGPL-2.1.txt` | `crates/hwcockpit-hw/modules/LICENSE-LGPL-2.1.txt`, the licence of the PawnIO modules |
| `DEPENDENCY-LICENSES.txt` | `docs/08-legal/third-party.md`, the generated list of the crates and their licences |
| `PawnIO.Modules-<release>-source.zip` | the source of the PawnIO modules built into the service, the archive of their release whole and under its own name (ADR-0291); it lies beside the modules in `crates/hwcockpit-hw/modules/`, held to its digest by `the_source_archive_is_the_modules_release_and_matches_its_digest` (`crates/hwcockpit-hw/src/modules.rs`). An update takes an earlier release's away before it copies its own, and the uninstaller removes it (`the_package_carries_the_modules_source_and_takes_it_away_again`, `crates/hwcockpit-ui/src/installer_script.rs`) |
| `uninstall.exe` | the uninstaller, written by the package |

The `File` lines of the section `-HardwareCockpit` in `installer.nsi`. Besides the files: a shortcut `HardwareCockpit` in the start menu of every account, and the entry under "Apps" (below).

## The pages

German or English (NF-012), chosen in a dialog before the first page with the language of the last installation or else the display language selected; English where the display language is neither (`.onInit`, `MUI_LANGDLL_DISPLAY`; the order of the `MUI_LANGUAGE` lines). The choice is kept under `HKCU\Software\hwcockpit\HardwareCockpit`, value `Installer Language`, where the window takes it as its own language before it speaks for the first time (`MUI_LANGDLL_REGISTRY_KEY` in `installer.nsi`; `installer_language` in `crates/hwcockpit-platform/src/desktop/language.rs`).

Then: welcome, the licence (`LICENSE`), the notice, the progress of the installation, and the finish page. There is no folder page and no choice of components.

**The notice** (ADR-0286) says, before anything is installed, what HardwareCockpit can do to the hardware: that it can drive fans and pumps and drives none until a curve is assigned, that it is an early version whose unproven hardware the window marks, that it hands the fans back when it stops and that this is no guarantee, and that it comes without warranty as far as the law allows. The text stands in a field that scrolls, four paragraphs in the language chosen, with the box "Ich habe das gelesen." ("I have read this.") under it; "Next" is greyed until the box is ticked (`NoticeShow`, `NoticeClicked`; the words `noticeOne` to `noticeFour` and `noticeBox` in `lang/German.nsh` and `lang/English.nsh`; test `the_notice_stands_after_the_licence_and_is_recorded_only_where_it_was_read` in `crates/hwcockpit-ui/src/installer_script.rs`). The text carries a number, `HWCOCKPIT_NOTICE`, raised whenever it changes. The page is not shown where an installation on this machine recorded that number or a later one as read ([below](#the-entry-under-apps)), so an update shows it again only for a changed text; an installation without its pages shows none and records nothing, so the next installation with pages shows it. Checked on 2026-11-29 with a setup of that page alone, in both languages: the text breaks its lines, and "Next" follows the box. Not checked: the page inside the whole package on a machine with an earlier installation. The finish page offers "HardwareCockpit starten" ("Start HardwareCockpit"), ticked; it starts the window through Explorer, so that it runs as the person at the desktop with their ordinary rights and not elevated like the installer (`StartWindow`). Where the installation stopped, the finish page is not shown (`FinishPre`).

The package refuses to start on a 32-bit Windows, on one older than Windows 10, and for an account without administrator rights (`.onInit`, `HWCOCKPIT_NEEDS_ADMIN`).

## The shortcut, the name for notifications and the class for a press

Windows shows a notification only under an `AppUserModelID` that a shortcut in the start menu carries (`crates/hwcockpit-platform/src/desktop/toast.rs`, "Under which name"). The window sends its notifications as `hwcockpit.ui` (ADR-0299; `APP_ID` in `crates/hwcockpit-ui/src/notify.rs`), and the package's shortcut carries exactly that as `System.AppUserModel.ID` (`MakeShortcut` in `installer.nsi`, `NameShortcut` in `shortcut.nsh`): NSIS writes the shortcut, then the shell's link object loads it, the property goes in through `IPropertyStore`, and the link is saved again, all through the System plugin that ships with NSIS. Where the name does not take, the installation goes on and its log says so: the window works, Windows just does not show its notifications.

The same shortcut names the COM class Windows creates for a press on one of HardwareCockpit's notifications in the notification centre (ADR-0245): `System.AppUserModel.ToastActivatorCLSID`, set beside the name as a `VT_CLSID` before the one commit, so the shortcut carries both or neither (`NameShortcut`; the identifier `HWCOCKPIT_TOAST_ACTIVATOR` in `shortcut.nsh`, `CLSID_TEXT` in `crates/hwcockpit-platform/src/desktop/activator.rs`). The installer registers that class per machine, in the 64-bit view, as a local server (`RegisterActivator`): `HKLM\Software\Classes\CLSID\{3D93351D-EF8C-45A1-8386-88EF776E5552}\LocalServer32` with the default value `"<folder>\hwcockpit-ui.exe" -ToastActivated` and `ServerExecutable` the program's file alone. Windows starts the window with that line and ` -Embedding` for a press, and the window takes the press from the class and opens where it leads, or tells the HardwareCockpit that runs (`receive` in `activator.rs`, `activated` and `hand_over` in `crates/hwcockpit-ui/src/window.rs`). The uninstaller removes the key with the shortcut.

Two checks hold it:

- the test `the_installer_names_the_shortcut_as_the_window_names_itself` (`crates/hwcockpit-ui/src/installer_script.rs`) holds the identifier in `shortcut.nsh` to `APP_ID`;
- the tests `the_shortcut_names_the_class_a_press_in_the_notification_centre_reaches` and `the_installer_registers_the_class_and_the_uninstaller_removes_it` (`crates/hwcockpit-ui/src/installer_script.rs`) hold the class's identifier in `shortcut.nsh` to `CLSID_TEXT`, the argument to `TOAST_ACTIVATED`, the registration after the program and the shortcut, and its removal;
- every run of `scripts/build-installer.ps1` compiles `crates/hwcockpit-ui/windows/shortcut-probe.nsi`, which writes one shortcut with the same `NameShortcut` beside itself, runs it as the building user without elevation, reads both properties back through the shell and stops where the name is not `APP_ID` or the class not `CLSID_TEXT` (the block "The name the start menu's shortcut carries for notifications"). It registers no class.

**Planned:** tried on an installed package - that a press in the notification centre starts the window through the class, with HardwareCockpit running and without it, has not been seen yet; the probe reads the shortcut's property back and nothing more.

## The entry under "Apps"

Per machine, under `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\HardwareCockpit` in the 64-bit view: `DisplayName`, `DisplayVersion` (the window's version), `DisplayIcon`, `InstallLocation`, `UninstallString`, `QuietUninstallString` (`/S`), `EstimatedSize`, `NoModify` and `NoRepair` (`WriteEntry`). No publisher and no web address: the project names neither yet. The entry is written before the service is set up, so that an installation that stops there can still be removed.

Beside them, where an installation brought PawnIO onto a machine that had none, `PawnIOInstalledByHardwareCockpit`, a DWORD 1 (`InstallDriver`, [below](#whether-hwcockpit-brought-it); ADR-0267). An update writes the values of `WriteEntry` again and deletes none, so that value outlives every update; it goes with the entry when HardwareCockpit is uninstalled.

And `NoticeRead`, a DWORD: the number of the notice's text that was read on its page (ADR-0286). Written by `WriteEntry` only in a run whose page was left with its box ticked (`NoticeLeave`, `$NoticeTicked`), kept by every update like the value above, and gone with the entry.

## PawnIO

What is shipped is the **complete, unmodified** setup file. The signed `.sys` is never extracted – the licence permits redistributing the installer, not the driver on its own.

The installer runs it **before** setting up the service, silently (`-install -silent`): the service looks for the driver at start-up, and a start without it comes up in read-only mode (F-046). One rights dialog, one visible installation.

Before that, it compares what is already there – `DisplayVersion` under `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO`, read in the 64-bit view (`InstallDriver`):

| Found | What happens |
|---|---|
| nothing | is installed |
| older than the shipped version | is updated |
| equal or newer | is left untouched |

Whoever keeps PawnIO more up to date themselves, for instance via `winget install namazso.PawnIO`, is therefore not downgraded.

**If the driver installation fails, HardwareCockpit does not abort.** It is set up and reads; the mainboard fans remain visibly locked (F-046). If the setup reports `3010` (`ERROR_SUCCESS_REBOOT_REQUIRED`) because a running version was replaced, that is said – until the restart, HardwareCockpit only reads.

The setup file stays in the program folder after the installation: the button in the window that installs the driver afterwards (F-046) then needs no network.

### Whether HardwareCockpit brought it

The installer records whether it installed PawnIO, so that the uninstaller can offer to take it along (ADR-0267). It writes `PawnIOInstalledByHardwareCockpit` = 1 under HardwareCockpit's own entry under "Apps" (`HWCOCKPIT_PAWNIO_RECORD` in `installer.nsi`) only where all three hold:

- this run ran the setup;
- the setup ended with success: `0`, or `3010` for a restart;
- no PawnIO was there before this run - neither its entry `…\Uninstall\PawnIO` with a `DisplayVersion` nor its driver registered as a service, `HKLM\SYSTEM\CurrentControlSet\Services\PawnIO`, without that entry (`HWCOCKPIT_PAWNIO_SERVICE`).

A PawnIO that was there before is never recorded, not even an older one the installer updates. Nothing deletes or rewrites the value otherwise, so an update that leaves PawnIO alone keeps it, and an update that updates it does not overwrite it. A setup that could not be started at all counts as failed: `ExecWait` leaves its number undefined then, so the number is compared as text and is `error` there (`InstallDriver`). Held by the tests `only_a_pawnio_this_installer_brought_onto_a_machine_without_one_is_recorded` and `an_update_keeps_the_record_of_the_pawnio_this_installer_brought` in `crates/hwcockpit-ui/src/installer_script.rs`.

### The minimum version

The service uses no package older than `MINIMUM_PAWNIO` in `crates/hwcockpit-hw/src/lib.rs` (ADR-0013, decided on 2026-10-18): the one the installer carries, 2.2.0.0 today. An older one - installed afterwards by other means - is there and not used; the service reports `driver_outdated` and reads without the mainboard (`DriverStatus::outdated`, test `an_older_package_is_not_used`). A package with no recorded version is used, as before there was a minimum.

There is no maximum for the package; what decides upwards is the interface its library reports. A library of interface major 2 - PawnIO 2.2.0 reports 2.0.0 - is used whatever its minor; one of another major is not loaded, and one of a newer major is reported as `driver_too_new`, with no button to install: the package the installer carries is older, and what helps is a newer HardwareCockpit (decided on 2026-11-14; `INTERFACE_MAJOR` in `crates/hwcockpit-hw/src/pawnio.rs`, tests `only_interface_2_is_spoken` and `only_a_library_of_interface_2_is_used`).

The installer never carries an older one than that: the test `the_package_the_installer_carries_is_new_enough` holds `pawnio.txt` to the minimum on every run of `scripts/test.ps1`, and `scripts/build-installer.ps1` refuses to pack an older one.

### Installing afterwards

`hwcockpit driver install` (`crates/hwcockpit/src/driver.rs`) runs the `PawnIO_setup.exe` beside it with `-install -silent`, then restarts the service. Before it starts the file it compares the file's SHA-256 with the one `pawnio.txt` pins, read in when the command line is compiled, and where the two differ it starts nothing and ends with code 5 (`exit_code::SETUP_ALTERED`), which the window says as "not the setup that came with HardwareCockpit"; from the check until the setup has ended the file is held open sharing nothing but reading, so that it can be neither written, renamed nor deleted in between (`install_with`, `hold` in `driver.rs`; tests `a_setup_that_is_not_the_pinned_one_is_not_started`, `a_held_setup_can_be_read_and_not_replaced`, `the_record_this_build_carries_pins_a_digest`). It takes administrator rights and does not elevate itself; the window's button "Treiber installieren" or "Treiber erneuern", shown beside the warning `driver_unavailable`, `driver_outdated` or - for a library refused for its signature, ADR-0234 - `driver_untrusted` (`offered_for` in `crates/hwcockpit-ui/src/components/driver_install.rs`), runs it elevated with one UAC prompt (`press` in `crates/hwcockpit-ui/src/installing.rs`, through `run_elevated` in `crates/hwcockpit-platform/src/desktop/elevate.rs`). A setup that answers `3010` ends the command with code 4 (`exit_code::REBOOT`): installed, and the machine has to be restarted before the driver is used.

Nothing is downloaded, neither here nor by the installer. ADR-0013 foresaw a download for a carried package older than the minimum; the minimum is the carried package, and ADR-0171 closed that way (decided on 2026-10-19): a newer driver arrives with a new installer.

### Taking over a newer version

Version and checksum are in **one** place, `crates/hwcockpit-ui/vendor/pawnio.txt`. `scripts/build-installer.ps1` reads the checksum from it and refuses a file that differs; the command line carries the same checksum, read in when compiled, and starts no setup that differs (`RECORD` in `crates/hwcockpit/src/driver.rs`); `installer.nsi` reads the version from it when compiling (`!searchparse`). The procedure:

1. Download `PawnIO_setup.exe` from the official release.
2. Check Authenticode – the publisher is `namazso.eu`.
3. Put the file unmodified into `crates/hwcockpit-ui/vendor/`.
4. Enter version and SHA-256 in `pawnio.txt`.
5. Enter the same version as `LOWEST_LIBRARY_VERSION` in `crates/hwcockpit-hw/src/pawnio/signature.rs`, and check that the new release's `PawnIOLib.dll` carries at least that file version and is signed with a key and by an issuer that file pins (`PAWNIO_KEYS`, `PAWNIO_ISSUER`; ADR-0266, `docs/03-hardware/pawnio.md`) – otherwise the service refuses the library the package installs.

Whoever forgets step 4 gets a failure when building, and not a package that ships something other than what it claims. Whoever forgets the version in step 5 gets a failing test (`the_lowest_library_version_is_the_carried_setup_s` in `signature.rs`); a key that is not pinned shows in the test `the_installed_library_is_its_publisher_s` on a machine with the new release installed.

## Sequence

The section `-HardwareCockpit` in `installer.nsi`, in this order:

1. **An older version.** Where the entry under "Apps" names a newer version than the package carries, the installer asks "Eine ältere Version installieren?" ("Install an older version?") with both versions and that an older version may not read settings a newer one saved (ADR-0231), **"Nein" as the default**; "Nein" stops before anything is stopped or copied. A silent installation takes the default and stops. Compared are the numbers before a `-` or `+` (`AskOlder`, `VersionCore`; ADR-0227). Without an entry - a service installed by hand - nothing is asked. The test `an_older_version_is_installed_only_on_a_yes` in `crates/hwcockpit-ui/src/installer_script.rs` holds the default and the order.
2. **The folder.** The installation is **per machine**, into `%ProgramFiles%\HardwareCockpit` and nowhere else: the service runs as LocalSystem, and its program must not lie in any folder that an ordinary user can write to – otherwise someone without rights swaps the file that starts as SYSTEM. There is no folder page; a folder given with `/D=` is answered with a message that it will not be used, and the installation goes on into `%ProgramFiles%\HardwareCockpit` or stops, as chosen (`SettleFolder`). It is exactly where `--install` would copy to.
3. **Programs still running.** A running window holds its program, and Windows replaces no running program – and the window runs in the notification area from the logon on wherever it starts with Windows (F-053). Where `hwcockpit-ui.exe` or `hwcockpit-cli.exe` cannot be opened for writing, the installer asks for HardwareCockpit to be closed through its icon in the notification area, on every account signed in, and offers to retry or to cancel; it never ends the program itself, and the window has no command that would end it from outside (`hwcockpit-cli window` shows and hides it, `crates/hwcockpit/src/window.rs`). Asked before the service is stopped, so a cancel leaves everything running (`WaitForPrograms`).
4. **The service of an earlier version** is stopped (`sc.exe stop HardwareCockpit`), which hands every fan back to the firmware (F-006); then the installer waits up to 15 seconds for its program to be free, under the name `hwcockpit-service.exe` or the `hwcockpitd.exe` of an installation from before ADR-0130. Still held, the installation stops with the advice to restart and run it again (`StopService`). A first installation skips this.
5. **The previous programs set aside.** Where `hwcockpit-service.exe` is there, the three programs are renamed to `hwcockpit-service.exe.previous`, `hwcockpit-ui.exe.previous` and `hwcockpit-cli.exe.previous`, a leftover `*.previous` deleted first (`MoveAside`, `SetAside`; ADR-0227). **Where one cannot be moved**, the update stops before anything is copied: the rest are not tried, those already moved go back (`UndoAside`), the service step 4 stopped is started again with `sc.exe start HardwareCockpit` from System32 - only where `sc.exe stop` had answered 0, a running service asked to stop (`StopService`, `StartStopped`) -, and the installer says "HardwareCockpit wurde nicht aktualisiert: hwcockpit-ui.exe ließ sich nicht beiseitelegen …" with the program named and that nothing was changed (`updateNotMoved`); where the service does not start again, a sentence beneath says that every fan follows its firmware until it runs and that it starts with the next restart (`serviceNotStartedAgain`). The test `an_update_stops_before_copying_where_a_program_cannot_be_moved_aside` in `crates/hwcockpit-ui/src/installer_script.rs` holds the order, the stop and the start. An installation from before ADR-0130, whose service is `hwcockpitd.exe`, is not set aside and has no way back.
6. **The files**, the uninstaller, the shortcut (`MakeShortcut`), the class for a press in the notification centre (`RegisterActivator`) and the entry under "Apps" (`WriteEntry`).
7. **PawnIO**, if needed, and recorded where the machine had none (see above; `InstallDriver`).
8. **The service:** `hwcockpit-service.exe --install --utf16` (`InstallService`). The program determines that it is the installed file already (`same_file`), so it copies nothing, takes away a `hwcockpitd.exe` that an installation from before ADR-0130 left there (`retire_former`), but registers the service with the trimmed list of privileges (ADR-0005, ADR-0029), registers the event source (ADR-0031) and starts it. `--utf16` makes it write its lines as UTF-16, the only form in which NSIS's log shows the umlauts right (`for_the_installer` in `crates/hwcockpitd/src/install.rs`).
9. The installer reads the exit code and says what to do. Set up (0), set up and not started (8), or set up and ended at once because another run of the service holds the hardware (13): the `*.previous` files are deleted (`DropPrevious`). For 13 it says that HardwareCockpit is installed, that another run - one with `--console`, say - already controls the fans, and to end it and then start the service, in the window or with the next restart (`serviceHeldInstalled`; `ended_code` in `crates/hwcockpitd/src/install.rs`, tests `a_service_turned_away_by_another_run_is_said_so_after_installing` there and `an_installation_beside_another_run_of_the_service_is_kept_and_says_so` in `crates/hwcockpit-ui/src/installer_script.rs`; ADR-0248, decided on 2026-11-15). Every other code stops the installation; on an update, the previous version is put back first (below).

### An update

An update is the same package run over an installation: the same folder, no uninstaller in between, nothing of HardwareCockpit's data touched. Step 1 asks where the package is older, step 3 waits for the window to be closed, step 4 stops the running service, step 5 sets the programs aside, step 6 writes the new ones, and step 8 registers the service anew and starts it. The language chosen before is offered again. An installation whose service still runs as `hwcockpitd.exe` is brought over by `--install` (`retire_former`). Not yet played through on a machine with an earlier installation.

**Where the new service cannot be set up** - `--install` ends with 5, 6, 7 or any code but 0, 8 and 13 - the installer puts the previous version back (`FailInstall`, `PutPreviousBack`, `TakeBack`; ADR-0227): each new program is replaced by its `*.previous`, the version in the entry under "Apps" is written back, and the previous `hwcockpit-service.exe --install --utf16` registers its service and starts it. Then it says "Die Aktualisierung ist fehlgeschlagen – die vorige Version läuft wieder." with the reason beneath (`updateRolledBack`); where the files could not be put back or the previous service did not start, that the previous version could not be got going again, that every fan follows its firmware until HardwareCockpit runs, and to install again (`updateRollbackFailed`). The same happens where a file of the package could not be written and "Abort" was chosen in the box NSIS shows for it (`.onInstFailed`). The uninstaller is the new one in either case; it removes the previous version as well.

Not where the new service is registered and stops at once (8): that is an installation, mostly one that could not open the hardware, and it stays (ADR-0227). The same where it stops because another run of the service holds the hardware (13). The test `an_update_is_put_back_only_where_its_service_could_not_be_set_up` in `crates/hwcockpit-ui/src/installer_script.rs` holds which codes put back and which drop the previous programs, and that they are set aside after the service stopped and before the first file is written. **Planned:** played through on a real installation, as ADR-0227 asks - an update whose `--install` fails, and one whose files cannot be written.

## Exit codes

Defined in `crates/hwcockpitd/src/exit.rs`, and repeated in `installer.nsi` under the same names (`EXIT_NOT_RUNNING` …); the test `the_installer_knows_every_code_of_install` in `exit.rs` holds the two to the same numbers and to a branch of their own. They are an interface: the installer runs without a console, the German sentence on `stderr` reaches nobody, and the number is all that a message can be built from.

| Code | Meaning | What the installer does |
|---|---|---|
| 0 | set up and started | continue |
| 1 | general failure (only `--restore-only`) | abort |
| 3 | the control loop hangs in the driver, or the service panicked (ADR-0233) | (only at service runtime) |
| 4 | **handback incomplete** | on uninstallation: **abort**, remove nothing |
| 5 | no administrator rights | abort, then say so; on an update, the previous version put back first |
| 6 | programs could not be put in place | abort, then say so; on an update, the previous version put back first |
| 7 | service control manager refused | abort, then say so; on an update, the previous version put back first |
| 8 | set up, but not started | **continue**, pointer to the log |
| 10 | the saved state could not be believed or read, in a data directory that is not the service's own (ADR-0222) | on uninstallation: **abort**, remove nothing, say that another account holds the folder and that a restart helps |
| 11 | removed, but the data directory was not the service's own (ADR-0222) | on uninstallation: **continue**, but leave `%ProgramData%\HardwareCockpit` alone even where the box is ticked, and say so |
| 12 | (only `--diagnose --measure`) the detailed report would have lain behind a junction, and was not written | not the installer's; the window and the command line say it (`hwcockpit_ipc::report_exit::MISPLACED`) |
| 13 | another run of the service held the hardware - for `--uninstall`, all through the 10 s it waits once the service is stopped, and it ended before it handed anything back or removed anything; for `--install`, which takes no lock (`patience_for` in `crates/hwcockpitd/src/main.rs`), the service it registered and started ended at once with this code (ADR-0248) | on uninstallation: **abort**, remove nothing, say that another run of the service controls the fans, such as one with `--console`, and to end it and uninstall again (`serviceHeld`). On installation: **continue**, set up as with 8, and say which run to end and how the service then starts (`serviceHeldInstalled`). Both decided on 2026-11-15. The command line says it for a service it started (`hwcockpit_ipc::service_exit::ALREADY_RUNNING`) |
| 14 | `--install` registered nothing: an account other than SYSTEM, the administrators and TrustedInstaller may change the program folder, the folder above it or the service's program (ADR-0040; `changeable` in `crates/hwcockpitd/src/install.rs`, `changeable_by_others` in `crates/hwcockpit-platform/src/folder.rs`; tests `nothing_is_registered_from_a_folder_another_account_may_change` and `only_a_folder_nobody_else_may_change_is_one_to_register_from`) | abort, then say so and that an administrator has to put the folder's rights right (`serviceFolderUnsafe`); on an update, the previous version put back first |

Any other answer – a code not in the table, or a program that could not be started at all – aborts with the code named, on an update after putting the previous version back (`InstallService`, `FailInstall`).

The difference between 7 and 8 is the most important one: with 7 there is no service, with 8 there is one that did not come up on this machine – mostly because it could not open the hardware. That is an installation nonetheless, and rolling it back would be wrong. So is 13 after `--install`: the service is in place and only waits for the other run to end.

Code 4 is the reverse of that: when being removed, the service could not hand every fan back to the firmware. It then stays registered, because it is the only thing that can still hand them back later. An uninstaller that ignores this leaves fans standing in manual mode.

A first installation that aborts after the files leaves them in place, with the entry under "Apps" to remove them; an update puts the previous version back (above).

## Uninstallation

The uninstaller asks for confirmation on one page, then shows its progress (`MUI_UNPAGE_CONFIRM`, `MUI_UNPAGE_INSTFILES`). The page carries the box for the data, and, where HardwareCockpit brought PawnIO, a second one for the driver (below). Its section `Uninstall`, in this order:

1. Programs still running: as when installing (`un.WaitForPrograms`).
2. `hwcockpit-service.exe --uninstall --utf16` **before** the files are deleted – without its program, nothing would be left that could stop the service and hand the fans back. Once the service is stopped, `--uninstall` takes the lock that keeps a second run off, waiting up to 10 s as `--restore-only` does, before it hands anything back or deregisters anything; where another run - one with `--console` - holds it all that while, it ends with 13 and nothing done, and the uninstaller stops with nothing removed and says to end that run and uninstall again (`serviceHeld`; `uninstall` and `after_the_lock` in `crates/hwcockpitd/src/install.rs`, tests `an_uninstallation_takes_the_lock_after_the_stop_and_before_anything_else`, `an_uninstallation_beside_another_run_ends_with_its_code`, and `the_uninstaller_stops_where_another_run_of_the_service_holds_the_hardware` in `crates/hwcockpit-ui/src/installer_script.rs`; ADR-0248, decided on 2026-11-15). Code 4, code 10 with its own sentence, and every other code but 0, 11 and 13, stops the uninstallation with nothing removed, and asks for a restart and another try (`un.RemoveService`). Code 11 goes on and marks the data directory as not to be deleted (ADR-0222). In a data directory that is not the service's own, a `restore.json` from an earlier boot is left where it is and stops nothing: it names nothing the firmware has not set again since the boot (`Start::LeftStale` in `crates/hwcockpitd/src/restore.rs`).

   Where `hwcockpit-service.exe` is missing, nothing is run, and the uninstaller asks the registry whether the service is still registered (`HKLM\SYSTEM\CurrentControlSet\Services\HardwareCockpit`, the name held to `SERVICE_NAME` by `the_uninstaller_asks_after_the_service_by_its_own_name` in `crates/hwcockpit-ui/src/installer_script.rs`). Not registered: nothing is left to stop or deregister, the uninstallation goes on (`serviceAlreadyGone`) and keeps the data directory, as nothing checked that it is the service's own (`dataUnchecked`).

   Still registered: the uninstaller deregisters the service itself where the machine has restarted since the service last ran (ADR-0237, which replaces that part of ADR-0040) - that is, where all of these hold:
   - the service control manager reports the service as stopped; any other state, or no answer, counts as running, since a program renamed while the service runs is missing from the folder and still driving (`un.ServiceStopped`, `QueryServiceStatus`);
   - `%ProgramData%\HardwareCockpit\state\restore.json` does not exist, or its `boot_counter` differs from the system's `BootId` under `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management\PrefetchParameters`, compared without sign (`un.StateFileBoot`). The folder is the one Windows names, as for deleting the data. A file that names no `boot_counter`, more than one, or one that is no DWORD - a damaged file, or one written where the machine had no `BootId` - is judged as the service judges a damaged file (ADR-0239): by its last write time (`GetFileAttributesExW`) against the start of this boot, the wall clock less `GetTickCount64` as in `hwcockpit_platform::boot_started`. Last written more than two seconds before the boot began, it is from an earlier boot and stops nothing; written later, or within the two seconds, it is of this boot. The margin is the service's `BEFORE_BOOT_MARGIN`, held to it by `the_uninstaller_allows_the_service_s_margin_before_the_boot` in `crates/hwcockpitd/src/restore.rs`. Where the file exists but cannot be read, the write time of a file without one cannot be read, or the machine has no `BootId` while the file names a counter, it cannot be told, and the uninstaller stops: unlike the service it does not fall back on the clock for a counter (ADR-0058).

   Then it runs `sc.exe delete HardwareCockpit` from System32 - exit code 0, or 1072 (marked for removal), goes on; anything else stops with `removeFailed` -, removes the event source `HKLM\SYSTEM\CurrentControlSet\Services\EventLog\Application\HardwareCockpit` as `--uninstall` does, keeps the data directory, box or not, and says so in a message of its own (`serviceDeregistered`). Otherwise it stops with nothing removed. Where the service is not reported stopped, or the state file is of this boot, it names both ways out: install HardwareCockpit again over the installation and remove it, or restart the computer and uninstall again (`serviceProgramMissing`). Where the state file's boot cannot be told, a restart tells it no better, and only the first way is named (`serviceProgramMissingReinstall`); a leftover state file then keeps that stop in place until the program is installed again. The test `the_uninstaller_names_a_restart_only_where_a_restart_can_help` holds which message goes with which answer, and `a_state_file_without_one_counter_is_judged_by_its_write_time` the judgement by the write time, both in `crates/hwcockpit-ui/src/installer_script.rs`.

   The uninstaller reads the boot counter with no JSON parser: the trimmed line that begins with `"boot_counter":`, which the service writes on a line of its own. Held by tests: `the_uninstaller_finds_the_boot_counter_on_a_line_of_its_own` in `crates/hwcockpitd/src/restore.rs` (the file's form, and a counter above `i32::MAX`), and in `crates/hwcockpit-ui/src/installer_script.rs` `the_uninstaller_reads_the_boot_counter_the_service_reads` (the key and value of `BOOT_COUNTER_KEY` in `crates/hwcockpit-platform/src/lib.rs`), `the_uninstaller_deregisters_only_a_stopped_service_of_an_earlier_boot` and `the_uninstaller_removes_what_it_deregisters` (the event source's key, `SOURCES` in `crates/hwcockpit-platform/src/eventlog.rs`). The script itself runs in no test (ADR-0195). **Planned:** checked by hand on a machine where the program has been removed - once in the boot of a run that left a state file (stops), once after a restart (removes), as ADR-0237 asks.
3. The files listed above and any `*.previous` an update left, the folder if it is empty, the shortcut, the class for a press in the notification centre (`HKLM\Software\Classes\CLSID\{3D93351D-EF8C-45A1-8386-88EF776E5552}`) and the entry under "Apps".
4. The data, where the box is ticked (below; `un.DeleteData`).
5. PawnIO, where its box is ticked; otherwise the message that it stays (below; `un.RemoveDriver`).
6. The language the account chose in the installer (`Installer Language`) is removed with its key where nothing else is in it.

What stays behind:

- **PawnIO, unless HardwareCockpit brought it and its box is ticked** (ADR-0267, which replaces that part of ADR-0013). It is a driver of the whole machine, not HardwareCockpit's alone; taking it along could break whatever else uses it.
  - **The box.** The uninstaller reads `PawnIOInstalledByHardwareCockpit` from HardwareCockpit's entry under "Apps" before its page is shown and before the entry goes (`un.onInit`; [Whether HardwareCockpit brought it](#whether-hwcockpit-brought-it)). Where the value is there and PawnIO's own entry still names an uninstaller, the confirm page shows a second box, "PawnIO entfernen" ("Remove PawnIO"), **not ticked**, half a line below the first and as wide, and beneath it the sentence that HardwareCockpit installed the driver and that other programs may use it as well and no longer work without it (`un.ConfirmShow`, `un.ConfirmLeave`; `driverBox`, `driverShared`). Anywhere else there is no such box.
  - **Removing.** Ticked, `un.RemoveDriver` runs PawnIO's own uninstaller after the files, the entry and the data, as PawnIO's entry under "Apps" names it - `QuietUninstallString` where the entry names one, for PawnIO 2.2.0 `"%ProgramFiles%\PawnIO\uninstall.exe" -uninstall -silent`, else `UninstallString` (`un.DriverRemover`) - and waits for it (`ExecWait`). HardwareCockpit deletes no file of the driver itself. Code 0: removed. Code 3010 (`ERROR_SUCCESS_REBOOT_REQUIRED`): removed, gone after a restart, which is said (`driverRemovedRestart`).
  - **Where removing fails** - the uninstaller cannot be started, or ends with any other code - the uninstallation goes on, and a message says that HardwareCockpit is removed all the same, that the driver stays, with the code where there is one, and that it can be removed by its own entry under "Apps" (`driverNotRemoved`, `driverRemoverNotStarted`).
  - **A silent uninstallation** never removes PawnIO, whatever the value says: it shows no box, and `un.RemoveDriver` checks for it (`${Silent}`) before anything runs.
  - **Where it is not removed** - no box, the box not ticked, or a silent uninstallation -, the uninstaller says that PawnIO stays and names the way to remove it separately, as before (`un.SayDriverStays`, `driverStays`).

  Held by the tests `the_box_to_remove_pawnio_appears_only_where_it_was_recorded_and_is_still_installed`, `pawnio_is_removed_by_its_own_uninstaller_and_waited_for`, `a_silent_uninstallation_never_removes_pawnio` and `a_failed_removal_of_pawnio_lets_the_uninstallation_go_on_and_says_so` in `crates/hwcockpit-ui/src/installer_script.rs`. **Planned:** seen on a machine - where the box sits on the page and how the sentence wraps, and what PawnIO's uninstaller answers when run from here; neither has been tried, as the script has not been compiled.
- **HardwareCockpit's data, unless the box on the confirm page is ticked** (ADR-0195). The box, "Auch Einstellungen, Kurven und Protokolle löschen", sits below the folder on that page and is not ticked, so whoever reinstalls HardwareCockpit finds their curves again (`un.ConfirmShow`, `un.ConfirmLeave`). Ticked, `un.DeleteData` deletes, after the service is gone:
  - `%ProgramData%\HardwareCockpit` – the configuration with its profiles and curves, the backups, the history and the service's logs; with everything else in it, by no list of names (`RMDir /r`), so a `sensors` folder an earlier build made for its file sensors goes too (ADR-0224). Users could add files there but no folder, so it holds no junction;
  - `%APPDATA%\HardwareCockpit` – the window's preferences (`ui.json`) – and `%LOCALAPPDATA%\HardwareCockpit` – the window's logs – of the user the uninstaller runs as. Other accounts' folders stay.

  The folder in ProgramData is the one Windows names (`$APPDATA` under `SetShellVarContext all`), not the one the environment variable `PROGRAMDATA` names: the uninstaller runs elevated, and its environment is set by whoever starts it (`the_uninstaller_takes_no_folder_from_the_environment` in `crates/hwcockpit-ui/src/installer_script.rs`).

  Where `--uninstall` ended with code 11, `%ProgramData%\HardwareCockpit` is not deleted even with the box ticked, and the uninstaller says so (`dataKept`): another account made or holds it, it may hold a junction, and `RMDir /r` deletes what a junction inside the folder points to (measured on 2026-11-11, ADR-0222). The same where the service's program was missing (`dataUnchecked`, or `serviceDeregistered` where the uninstaller deregistered the service itself). The window's two folders are deleted as before.

  Nothing is deleted on a silent uninstall, which shows no page; an update never runs the uninstaller. The box's words are HardwareCockpit's own language files, `crates/hwcockpit-ui/windows/lang/` (`deleteData`). Checked by hand, not by a test.
- **Start with Windows** (F-053): the window's own entry under the `Run` key of each account that switched it on (`crates/hwcockpit-platform/src/desktop/autostart.rs`). The package never wrote it and does not remove it.

## Building

```
.\scripts\build-installer.ps1             # for one's own machine
.\scripts\build-installer.ps1 -Release    # a package for others
```

With `-Release` (ADR-0227), the script stops before anything is built where it is given `-SkipBuild`, where `git status` shows a change or an untracked file, and while `SECURITY.md` still holds the placeholder `REPORTING-LINK-NOT-SET` or no link to the repository's private vulnerability reporting on GitHub (ADR-0273; test `a_release_waits_for_the_link_to_report_on_github`). A certificate is not required (ADR-0274, decided on 2026-11-19): without one the release is built unsigned and the end of the build says so. Where one is named, after signing it checks the three programs, the package and the uninstaller with `signtool verify /pa`, that each is signed by the certificate named, and that each carries a timestamp, before `SHA256SUMS` is written (the blocks `if ($Release)` and `if ($Release -and $Thumbprint)`, and `Assert-Signature`, in `scripts/build-installer.ps1`). The uninstaller is packed inside the package and out of reach there, so a signed release passes makensis a place (`/DUNINSTALLER_COPY`, in a folder `uninstaller` of its own beside the package, emptied first), makensis copies the uninstaller there after signing it (a second `!uninstfinalize` in `installer.nsi`), and the script checks that copy and removes the folder; a copy taken before the signing would be refused, never passed. The test `a_release_checks_the_signature_of_the_uninstaller_inside_the_package` in `crates/hwcockpit-ui/src/installer_script.rs` holds the order and that only a signed release names the place. **Planned:** compiled by makensis and played through with a certificate. Without `-Release`, a build is for one's own machine, unsigned where no certificate is named, with the same warning at the end. Whether a certificate comes at all is open; should one, its kind is left among ADR-0040's options (ADR-0227).

First asks whether the licence list the package carries as `DEPENDENCY-LICENSES.txt`, `docs/08-legal/third-party.md`, is current (`generate-notices.ps1 -Check`, which needs `cargo-about`), and stops where it is not. Then builds the three programs in the release profile with the rewritten paths (ADR-0196), checks the PawnIO installer against `pawnio.txt` and the service's minimum version, packs the programs' symbols into `target\release\bundle\symbols\HardwareCockpit_<version>_symbols.zip`, which is not shipped, and signs the programs where a certificate is named. Then it checks the shortcut's name (above), and compiles `installer.nsi` with `makensis`, warnings treated as errors, into

```
target\release\bundle\nsis\HardwareCockpit_<version>_x64-setup.exe
```

with the window's version (`crates/hwcockpit-ui/Cargo.toml`) passed in as `/DVERSION`, so the package cannot be named differently from what it carries. Where a certificate is named, the uninstaller is signed while the package is compiled (`!uninstfinalize` in `installer.nsi`) and the package afterwards. Beside it, `HardwareCockpit_<version>_sbom.cdx.json` lists what is in the programs (ADR-0227): a CycloneDX 1.5 document written by `scripts/write-sbom.ps1` from `cargo metadata --locked` for the target triple, with every crate the three programs reach through ordinary dependencies - not those only tests or build scripts use -, each with its version, its declared licence, its package URL and the SHA-256 from `Cargo.lock`; the workspace's own crates without the last two, and no path of the building machine. The same tree gives the same file. `SHA256SUMS` holds the SHA-256 of the package and of that list, in the form `sha256sum -c` reads. Evidence: `scripts/build-installer.ps1`, `Find-MakeNsis`, `Invoke-MakeNsis` and the blocks "The setup package" and "The list of what is in the programs".

`makensis` is NSIS 3.11 or newer on the build machine – where `HWCOCKPIT_MAKENSIS` names it, that one; else the one on the path; else `%ProgramFiles(x86)%\NSIS\makensis.exe` – and nothing of it is a dependency of the programs (`docs/05-development/build.md`).

Everything the window needs is in its program: it draws through wgpu on OpenGL, on wgpu's own choice where no OpenGL adapter is found, and on the processor through Direct3D 12's WARP where neither draws (`painter_for` and `Attempt` in `crates/hwcockpit-ui/src/app.rs`; only the OpenGL and Direct3D 12 backends are built in, `wgpu` in `crates/hwcockpit-ui/Cargo.toml`), and needs no runtime beside it, so a package needs no second variant for a machine without a network.

## What the target machine has to bring along

**Nothing.** The Microsoft C runtime is linked into the programs (`.cargo/config.toml`, `crt-static`), not presupposed next to them. Without this, every program imports `VCRUNTIME140.dll` from the Visual C++ Redistributable – present on every machine with build tools, missing on a fresh Windows, where the loader then aborts with `0xC0000135` before `main`.

This belongs in the release process, because it never shows up on a development machine:

```
dumpbin /DEPENDENTS target\release\hwcockpitd.exe
```

Whatever is listed there outside `%SystemRoot%` is a prerequisite – one that the installer must either bring along or get rid of. The `api-ms-win-crt-*` are not: that is the Universal CRT, and it has been part of the system since Windows 10.

## What is still missing

- **Signature.** Without a certificate the package and its programs are unsigned and therefore get SmartScreen; `-Release` refuses to build them so. ADR-0040 postponed the choice of a certificate until publication (ADR-0011), and ADR-0227 kept it there. The signing of the uninstaller inside the package, and the checks of `-Release`, have not run yet, for want of a certificate.
- **Compiled.** The changes of ADR-0227, ADR-0237, ADR-0245 and ADR-0267 to `installer.nsi` and `shortcut.nsh` have not been through makensis yet: the tests above read the script, and only `scripts/build-installer.ps1` compiles it.
- **Played through on a machine.** No package of this script has been installed, updated over an earlier installation or uninstalled yet; what this page says of a running package is what the script does, not what was watched.
