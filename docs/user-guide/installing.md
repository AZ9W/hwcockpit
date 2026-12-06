Status: Draft | Updated: 2026-12-06

# Installing and removing HardwareCockpit

HardwareCockpit's packages are pre-releases, the first 0.1.0-alpha.1, under [Releases](https://github.com/AZ9W/hwcockpit/releases) on GitHub: one setup package, `HardwareCockpit_<version>_x64-setup.exe`, with `SHA256SUMS` beside it. It is built from the project's own script (`scripts/build-installer.ps1`, `crates/hwcockpit-ui/windows/installer.nsi`) and has been installed on one machine so far, the notebook without a Super I/O chip, on 2026-12-06; updating over an installation and removing have not been watched yet, and the sections [Installing](#installing) and [Removing HardwareCockpit](#removing-hwcockpit) say what the script does.

The package is not signed. Windows SmartScreen therefore warns of an unknown publisher, and you go on with **More info** › **Run anyway**. Whether the file is the one that was published shows only by its SHA-256: compare what `Get-FileHash .\HardwareCockpit_<version>_x64-setup.exe` prints in PowerShell with its line in `SHA256SUMS` on the release page.

<!-- Evidence: `scripts/build-installer.ps1` (the warning at the end of an unsigned build; SHA256SUMS); ADR-0274 in `docs/02-architecture/decisions.md` -->

## What you need

- Windows 10 or 11, 64-bit.
- An account with administrator rights for installing and removing. Using HardwareCockpit afterwards does not need them.

## Installing

Run `HardwareCockpit_<version>_x64-setup.exe`. It asks for administrator rights and for the language of the setup; that language becomes the window's language unless one has been chosen before.

<!-- Evidence: `crates/hwcockpit-ui/src/preferences.rs` adopt_installer_language; `crates/hwcockpit-platform/src/desktop/language.rs` installer_language -->

The pages are a welcome, the licence, a notice, the progress and the end; there is nothing to choose but the language.

The notice says what HardwareCockpit can do to your hardware before anything is installed: it can drive fans and pumps, it is an early version, and a wrong setting or a fault can leave a fan too slow or standing. You go on by ticking **Ich habe das gelesen.** ("I have read this."). An update shows the notice again only when its text has changed.

<!-- Evidence: `crates/hwcockpit-ui/windows/installer.nsi` NoticeShow, NoticeClicked, NoticeLeave, WriteEntry (HWCOCKPIT_NOTICE_RECORD); `crates/hwcockpit-ui/windows/lang/English.nsh` noticeOne, noticeTwo, noticeBox; test the_notice_stands_after_the_licence_and_is_recorded_only_where_it_was_read in `crates/hwcockpit-ui/src/installer_script.rs` -->

What the installer does, in this order:

1. **Asks you to close HardwareCockpit** when you install over an earlier version and the window or its icon in the notification area is still open, on any account: right-click the icon beside the clock › **Quit**, then **Retry**. The installer never closes it for you; **Cancel** leaves everything as it was.
2. **Stops a running HardwareCockpit service** when you install over an earlier version. Stopping hands every fan back to the BIOS first. If the program cannot be replaced within about 15 seconds, the installer stops and asks you to restart the machine and run it again.
3. **Copies the programs** to `C:\Program Files\HardwareCockpit`. That folder is fixed: there is no page to choose another, and a folder given on the command line is answered with a message that it will not be used. The folder holds the window, the service (`hwcockpit-service.exe`), the command line (`hwcockpit-cli.exe`), the PawnIO setup and the licence texts. A shortcut **HardwareCockpit** appears in the start menu of every account, and an entry **HardwareCockpit** under Windows Settings → Apps.
4. **Installs the PawnIO driver**, silently, but only if the machine has no PawnIO or an older version than the one HardwareCockpit carries (2.2.0). If Windows asks for a restart, HardwareCockpit reads sensors but drives no mainboard fans until you have restarted. If the driver cannot be installed, the rest of the installation still goes on; see [Without the driver](#without-the-driver). If the machine had no PawnIO at all before, the installer notes that HardwareCockpit brought it, so that removing HardwareCockpit can offer to take it along; a PawnIO that was there before, even an older one it updated, is never noted.
5. **Registers the service** `HardwareCockpit`: it runs as LocalSystem and starts automatically with Windows, whether or not anyone signs in or opens the window.

<!-- Evidence: `crates/hwcockpit-ui/windows/installer.nsi` WaitForPrograms, StopService (sc.exe stop HardwareCockpit, service_wait), SettleFolder ($PROGRAMFILES64\${HWCOCKPIT_FOLDER}), MakeShortcut, WriteEntry, InstallDriver (PawnIO_setup.exe -install -silent, DisplayVersion compared, exit 3010, HWCOCKPIT_PAWNIO_RECORD written; tests only_a_pawnio_this_installer_brought_onto_a_machine_without_one_is_recorded and an_update_keeps_the_record_of_the_pawnio_this_installer_brought in `crates/hwcockpit-ui/src/installer_script.rs`), InstallService (hwcockpit-service.exe --install); `crates/hwcockpit-ui/vendor/pawnio.txt` version; `crates/hwcockpit-hw/src/lib.rs` MINIMUM_PAWNIO; `crates/hwcockpit-platform/src/registration.rs` SERVICE_NAME, register (SERVICE_AUTO_START, LocalSystem); `crates/hwcockpitd/src/install.rs` install, FOLDER; `crates/hwcockpit-ui/src/words/en.rs` quit -->

At the end, **Start HardwareCockpit** is ticked: the window opens for you, without administrator rights, once you click **Finish**.

<!-- Evidence: `crates/hwcockpit-ui/windows/installer.nsi` StartWindow (explorer.exe), MUI_FINISHPAGE_RUN -->

Notifications from HardwareCockpit appear under its own name only for an installed HardwareCockpit: Windows takes the name from the start menu's shortcut. The installer also registers what lets a click on a notification in the notification centre open HardwareCockpit - not tried on an installed HardwareCockpit yet.

<!-- Evidence: `crates/hwcockpit-ui/windows/shortcut.nsh` NameShortcut, HWCOCKPIT_APP_ID, HWCOCKPIT_TOAST_ACTIVATOR; `crates/hwcockpit-ui/windows/installer.nsi` RegisterActivator; `crates/hwcockpit-ui/src/notify.rs` APP_ID, app_id_for -->

The installer can also run without its pages, for example from a script: `HardwareCockpit_<version>_x64-setup.exe /S`. It then takes the language of the last installation or else the display language, answers every question with its default - a HardwareCockpit still open cancels it, and so does an older version over a newer one - and never deletes data. It shows no notice either, and records none as read.

<!-- Evidence: `crates/hwcockpit-ui/windows/installer.nsi` /SD on every MessageBox; MUI_LANGDLL_DISPLAY; AskOlder (/SD IDNO); WriteEntry ($NoticeTicked) -->

## Updating

Install the newer version over the one you have; there is no need to uninstall first, and your settings stay. If the new service cannot be set up, the installer puts the version you had back and starts it again: "The update failed - the previous version is running again." If even that does not work, it says so, and every fan follows the BIOS until you install again.

Before it copies anything, the installer moves the programs of the version you have aside, so that it can put them back. If one of them cannot be moved - a virus scanner holding it, say -, it stops there and names the program: "HardwareCockpit was not updated … Nothing was changed". The version you have stays as it was, and its service is started again. Run the installer again later.

If the package is older than the version installed, the installer asks **Install an older version?** first, with **No** chosen. An older version may not be able to read the settings a newer one saved, and then runs on its defaults.

HardwareCockpit does not look for new versions itself.

<!-- Evidence: `crates/hwcockpit-ui/windows/installer.nsi` AskOlder, MoveAside, StartStopped, InstallService, FailInstall, PutPreviousBack; `crates/hwcockpit-ui/windows/lang/English.nsh` olderVersion, updateNotMoved, updateRolledBack, updateRollbackFailed; tests an_update_is_put_back_only_where_its_service_could_not_be_set_up and an_update_stops_before_copying_where_a_program_cannot_be_moved_aside in `crates/hwcockpit-ui/src/installer_script.rs`; `crates/hwcockpit-ui/src/pages/info.rs` module comment -->

If the service fails, Windows restarts it after one second, twice. From the third failure within a day it is started in a mode that hands every fan back to the BIOS and regulates nothing.

<!-- Evidence: `crates/hwcockpit-platform/src/registration.rs` ACTIONS, RESET_AFTER, test two_restarts_then_the_last_resort -->

If the installer reports that the service did not start, the reason is in the service's log (see [Files and folders](files.md#logs)).

<!-- Evidence: `crates/hwcockpitd/src/exit.rs` NOT_RUNNING; `crates/hwcockpit-ui/windows/installer.nsi` InstallService (EXIT_NOT_RUNNING) -->

## The first start

The installer does not hand any fan to HardwareCockpit. Until you set it up, every fan follows the BIOS, exactly as before.

When nothing is regulated yet, the Overview offers the **First-run setup**: "HardwareCockpit does not control any fan yet – all outputs follow the BIOS." It has four steps – **Detect hardware**, **Calibrate fans**, **Choose preset**, **Done** – and never opens by itself. **Later** puts it away for this window; **Run setup again** brings it back. The Overview offers it only to an account with the right **Operate** (see [Rights and approval](rights-and-approval.md)) and only on a machine with at least one output HardwareCockpit may write.

<!-- Evidence: `crates/hwcockpit-ui/src/setup.rs` offered, withheld, later; test the_overview_offers_it_while_nothing_is_set_up_and_says_why_not in `crates/hwcockpit-ui/src/setup/tests.rs`; `crates/hwcockpit-ui/src/words/en.rs` setup_title, setup_steps, setup_offer, setup_not_now, setup_again -->

The first time you open the setup, a notice stands before its first step: **Before you go on** – what HardwareCockpit can do to your hardware, the same text the installer showed. **Understood** takes you to the first step, and the notice does not come again for your Windows account unless its text changes. **Continue setup later** closes the setup; the notice is then there again the next time. You can read it again at any time on the **Info** page, under **What HardwareCockpit can do to the hardware**.

The notice stands before the setup only. If you never open the setup and assign curves by hand under **Profiles & curves**, the window does not show it; the installer did, unless HardwareCockpit was installed without its pages.

<!-- Evidence: `crates/hwcockpit-ui/src/pages/setup_wizard/notice.rs` show; `crates/hwcockpit-ui/src/shell/state.rs` notice_due, notice_understood; `crates/hwcockpit-ui/src/preferences.rs` notice_read; `crates/hwcockpit-ui/src/pages/info/notice.rs` body; tests the_notice_stands_before_the_first_step_until_it_is_understood, the_notice_left_for_later_is_not_read_and_stands_there_again and the_notice_is_shown_by_what_this_account_has_read in `crates/hwcockpit-ui/src/pages/setup_wizard/cases.rs`; `crates/hwcockpit-ui/src/words/en.rs` notice_title, notice_understood, info_notice -->

## Starting the window with Windows

The service starts with Windows on its own. The window does not, until you switch on **Start with Windows** on the settings page. It then starts in the notification area, without a window, for your account only.

<!-- Evidence: `crates/hwcockpit-ui/src/control.rs` set_autostart, MINIMIZED; `crates/hwcockpit-platform/src/desktop/autostart.rs` RUN_KEY, test nothing_registered_reads_as_off; `crates/hwcockpit-ui/src/words/en.rs` autostart, autostart_hint -->

## Without the driver

PawnIO is the kernel driver through which HardwareCockpit reaches the mainboard's fan chip and the processor's registers. Without it, or with a version older than 2.2.0, HardwareCockpit keeps reading what Windows itself provides – graphics, drives, memory, network – and the mainboard's fans stay with the BIOS.

The window then shows a warning with **Install driver** (or **Update driver**). Windows asks for administrator rights; the button runs the PawnIO setup that came with HardwareCockpit, downloads nothing, and restarts the service afterwards.

![The overview with the driver missing](images/driver-missing.png)

<!-- Evidence: `crates/hwcockpit-hw/src/lib.rs` MINIMUM_PAWNIO; `crates/hwcockpit/src/driver.rs` SETUP, carried, test a_missing_package_fails_and_starts_nothing; `crates/hwcockpit-ui/src/control.rs` install_driver, DRIVER_INSTALL; `crates/hwcockpit-ui/src/words/en.rs` driver_install, driver_renew; `crates/hwcockpit-ui/src/words.rs` driver_install_asks -->

## Removing HardwareCockpit

Remove HardwareCockpit under Windows Settings → Apps. As when installing, a HardwareCockpit still open has to be closed first. Before any file is deleted, the uninstaller stops the service, which hands every fan back to the BIOS, and puts back anything a crash may have left behind. Only when that has succeeded does it remove the service. If it cannot, it stops, HardwareCockpit stays installed, and it asks you to restart the machine and try again: a fan is never left in HardwareCockpit's hands without HardwareCockpit.

If another account made HardwareCockpit's data folder, `%ProgramData%\HardwareCockpit`, and still holds it, the uninstaller says so. Where it cannot check what was saved there, it stops, and a restart helps. Otherwise it removes HardwareCockpit, but it leaves that folder alone, even if you ticked the box to delete the settings: it might contain a link that leads to other files. After a restart you can delete the folder yourself.

<!-- Evidence: `crates/hwcockpitd/src/install.rs` uninstall, removed; `crates/hwcockpit-ui/windows/installer.nsi` un.WaitForPrograms, un.RemoveService, un.DeleteData; `crates/hwcockpitd/src/exit.rs` RESTORE_INCOMPLETE, DATA_DIRECTORY_UNSAFE, REMOVED_DATA_UNSAFE; `crates/hwcockpit-ui/windows/lang/English.nsh` dataDirectoryHeld, dataKept -->

If the service's program, `hwcockpit-service.exe`, has gone missing - a virus scanner removed it, say - the uninstaller can still remove HardwareCockpit once the computer has restarted since the service last ran: then no fan is in HardwareCockpit's hands any more. It says so, and keeps the data folder `%ProgramData%\HardwareCockpit` either way. Before such a restart, it stops and names the two ways out: install HardwareCockpit again over the installation and then remove it, or restart the computer and uninstall again. Where it cannot tell at all - the state the service saved cannot be read, or Windows keeps no count of its starts on this computer -, a restart would not help, and it names only the first way.

<!-- Evidence: `crates/hwcockpit-ui/windows/installer.nsi` un.RemoveService, un.ServiceStopped, un.StateFileBoot; `crates/hwcockpit-ui/windows/lang/English.nsh` serviceDeregistered, serviceProgramMissing, serviceProgramMissingReinstall; tests the_uninstaller_deregisters_only_a_stopped_service_of_an_earlier_boot and the_uninstaller_names_a_restart_only_where_a_restart_can_help in `crates/hwcockpit-ui/src/installer_script.rs` -->

**Also delete settings, curves and logs** on the uninstaller's page decides what stays:

- Unticked (the default), your configuration, its backups and the logs stay in place, ready for a later installation.
- Ticked, the uninstaller deletes `C:\ProgramData\HardwareCockpit` and, for the account that runs the uninstaller, `%APPDATA%\HardwareCockpit` and `%LOCALAPPDATA%\HardwareCockpit`. An update never deletes them: it installs over HardwareCockpit without uninstalling it.

<!-- Evidence: `crates/hwcockpit-ui/windows/installer.nsi` un.ConfirmShow, un.ConfirmLeave, un.DeleteData; `crates/hwcockpit-ui/windows/lang/English.nsh` deleteData -->

**PawnIO stays installed** unless you choose otherwise: it is a driver of the whole computer, not HardwareCockpit's alone. If HardwareCockpit installed PawnIO on a computer that had none, the uninstaller's page offers **Remove PawnIO** as well, not ticked, with the warning that other programs may use the driver and no longer work without it. Tick it only if nothing else on the computer needs PawnIO. The uninstaller then runs PawnIO's own uninstaller and waits for it. If that fails, HardwareCockpit is still removed, and a message says that PawnIO stays.

Where there is no such box - PawnIO was there before HardwareCockpit -, where it is left unticked, and always when uninstalling with `/S`, PawnIO stays, and the uninstaller says so. To remove it later, remove its own entry, PawnIO, under Apps.

<!-- Evidence: `crates/hwcockpit-ui/windows/installer.nsi` un.onInit (HWCOCKPIT_PAWNIO_RECORD), un.ConfirmShow, un.ConfirmLeave, un.DriverRemover, un.RemoveDriver (${Silent}, ExecWait), un.SayDriverStays; `crates/hwcockpit-ui/windows/lang/English.nsh` driverBox, driverShared, driverNotRemoved, driverRemoverNotStarted, driverStays; tests the_box_to_remove_pawnio_appears_only_where_it_was_recorded_and_is_still_installed, pawnio_is_removed_by_its_own_uninstaller_and_waited_for, a_silent_uninstallation_never_removes_pawnio and a_failed_removal_of_pawnio_lets_the_uninstallation_go_on_and_says_so in `crates/hwcockpit-ui/src/installer_script.rs` -->

**Start with Windows** is not switched off by the uninstaller. Switch it off before you uninstall, or Windows will try to start a window that is gone at the next sign-in.

<!-- Evidence: no removal of RUN_KEY in `crates/hwcockpit-ui/windows/installer.nsi`; `crates/hwcockpit-platform/src/desktop/autostart.rs` RUN_KEY -->
