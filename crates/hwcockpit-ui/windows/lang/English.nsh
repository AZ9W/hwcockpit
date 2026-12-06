; SPDX-License-Identifier: MPL-2.0
;
; This Source Code Form is subject to the terms of the Mozilla Public
; License, v. 2.0. If a copy of the MPL was not distributed with this
; file, You can obtain one at https://mozilla.org/MPL/2.0/.

; The setup package's own words in English, the second language (NF-012).
; German.nsh holds the same names; installer.nsi says where each is used.
; The pages themselves speak in the words of Modern UI's English language
; file, which ships with NSIS.
;
; $R0, $R2, $R5, $R9 and $0 are filled in where the sentence is said.

LangString needsWindows ${LANG_ENGLISH} "HardwareCockpit needs the 64-bit edition of Windows 10 or 11."
LangString needsAdmin ${LANG_ENGLISH} "Installing and removing HardwareCockpit needs administrator rights."
LangString folderFixed ${LANG_ENGLISH} "HardwareCockpit is always installed into $R0.$\n$\nIts service runs as SYSTEM, and that program must not sit in a folder an ordinary user may write to.$\n$\nThe chosen folder will not be used."
LangString programsHeld ${LANG_ENGLISH} "HardwareCockpit is still running: its window or its icon in the notification area holds the program open.$\n$\nClose HardwareCockpit with a right-click on the icon beside the clock › Quit - on every account that is signed in right now - and then choose Retry."
LangString olderVersion ${LANG_ENGLISH} "HardwareCockpit $R2 is installed; this package holds the older version ${VERSION}.$\n$\nAn older version may not be able to read settings a newer one has saved, and then runs on its defaults.$\n$\nInstall an older version?"
LangString serviceStopping ${LANG_ENGLISH} "Stopping the running HardwareCockpit service ..."
LangString updateNotMoved ${LANG_ENGLISH} "HardwareCockpit was not updated: $R0 could not be moved aside, and without that the installed version could not come back should setting up the new service fail. A virus scanner holding the file is the usual reason.$\n$\nNothing was changed; the installed version stays as it was.$R9$\n$\nRun the installer again later."
LangString serviceStartingAgain ${LANG_ENGLISH} "Starting the HardwareCockpit service again ..."
LangString serviceNotStartedAgain ${LANG_ENGLISH} "The service could not be started again, though. Until it runs, every fan follows its firmware; it starts again when the computer restarts."
LangString previousRestoring ${LANG_ENGLISH} "Putting the previous version back ..."
LangString updateRolledBack ${LANG_ENGLISH} "The update failed - the previous version is running again.$\n$\n$R9"
LangString updateRollbackFailed ${LANG_ENGLISH} "The update failed, and the previous version could not be got going again. Until HardwareCockpit runs again, every fan follows its firmware.$\n$\n$R9$\n$\nThe list of steps says what happened. Then install HardwareCockpit again."
LangString serviceStuck ${LANG_ENGLISH} "The running HardwareCockpit service could not be stopped, so its program cannot be replaced.$\n$\nRestart the machine and run the installer again."
LangString driverPresent ${LANG_ENGLISH} "PawnIO $R2 is installed already."
LangString driverInstalling ${LANG_ENGLISH} "Installing PawnIO ..."
LangString driverInstalled ${LANG_ENGLISH} "PawnIO ${HWCOCKPIT_PAWNIO_VERSION} installed."
LangString driverRestart ${LANG_ENGLISH} "PawnIO was installed and needs the machine restarted.$\n$\nUntil then HardwareCockpit only reads and drives no fans."
LangString driverFailed ${LANG_ENGLISH} "The PawnIO driver could not be installed (code $R5).$\n$\nHardwareCockpit is set up and reads, but drives no mainboard fans. It can be installed later from the window."
LangString serviceSetting ${LANG_ENGLISH} "Setting up the HardwareCockpit service ..."
LangString serviceRuns ${LANG_ENGLISH} "The service is running."
LangString serviceNotRunning ${LANG_ENGLISH} "HardwareCockpit is installed, but its service did not start.$\n$\nIts log under %ProgramData%\HardwareCockpit\logs says why."
LangString serviceHeldInstalled ${LANG_ENGLISH} "HardwareCockpit is installed, but its service ended again at once: another run of the HardwareCockpit service already controls the fans, such as one with --console in a console window.$\n$\nEnd the other run, then start the service – with “Start service” in the window, or with the next restart of the computer."
LangString serviceNoRights ${LANG_ENGLISH} "Setting up the service needs administrator rights."
LangString serviceNoPlace ${LANG_ENGLISH} "The programs could not be put in place. A virus scanner holding a file, or a full disk, are the usual reasons."
LangString serviceRefused ${LANG_ENGLISH} "Windows' service control manager refused the service."
LangString serviceFolderUnsafe ${LANG_ENGLISH} "HardwareCockpit's program folder can be changed by accounts other than the administrators. No service that runs with the system's rights is set up from there. An administrator has to put the folder's rights right; then run the installation again."
LangString serviceFailed ${LANG_ENGLISH} "The service could not be set up (code $0)."
LangString shortcutUnnamed ${LANG_ENGLISH} "The start menu's shortcut does not carry the name HardwareCockpit's notifications go out under (error $0), so Windows will not show them."
LangString startWindow ${LANG_ENGLISH} "Start HardwareCockpit"
LangString removingService ${LANG_ENGLISH} "Removing the HardwareCockpit service ..."
LangString restoreIncomplete ${LANG_ENGLISH} "Not every fan could be handed back to the firmware. HardwareCockpit stays installed - it is the only thing that can still hand them back.$\n$\nRestart the machine and try again."
LangString removeFailed ${LANG_ENGLISH} "The service could not be removed cleanly (code $0). HardwareCockpit stays installed: until it is certain that every fan is back with its firmware, this program is the only thing that can hand them back.$\n$\nRestart the machine and try again."
LangString dataDirectoryHeld ${LANG_ENGLISH} "The saved state of the fans could not be checked: another account made the data folder %ProgramData%\HardwareCockpit and still holds it. HardwareCockpit therefore stays installed.$\n$\nRestart the machine and try again."
LangString serviceHeld ${LANG_ENGLISH} "Another run of the HardwareCockpit service controls the fans, such as one with --console in a console window. While it runs, the uninstallation hands nothing back and removes nothing, so HardwareCockpit stays installed.$\n$\nEnd the other run and run the uninstallation again."
LangString dataKept ${LANG_ENGLISH} "The data folder %ProgramData%\HardwareCockpit was not deleted: another account made it or holds it, and it might contain a link to other files.$\n$\nAfter a restart it can be removed by hand."
LangString serviceAlreadyGone ${LANG_ENGLISH} "The HardwareCockpit service is no longer registered and its program is missing - there is nothing to stop."
LangString serviceProgramMissing ${LANG_ENGLISH} "The HardwareCockpit service is still registered, but its program hwcockpit-service.exe is missing. It is not certain that it has taken over no fan since the computer last restarted, and only its program can hand such a fan back to the firmware, so HardwareCockpit stays installed.$\n$\nEither install HardwareCockpit again over this installation - that puts the program back - and then remove it, or restart the computer and run the uninstallation again."
LangString serviceProgramMissingReinstall ${LANG_ENGLISH} "The HardwareCockpit service is still registered, but its program hwcockpit-service.exe is missing. Whether it has taken over a fan since the computer last restarted cannot be told - the state it saved cannot be read, or Windows keeps no count of its starts here -, and a restart does not change that. Only its program can hand such a fan back to the firmware, so HardwareCockpit stays installed.$\n$\nInstall HardwareCockpit again over this installation - that puts the program back - and then remove it."
LangString serviceDeregistered ${LANG_ENGLISH} "The HardwareCockpit service was still registered, but its program was missing. It has not taken over any fan since the computer last restarted; the service has been removed. The data folder %ProgramData%\HardwareCockpit is kept."
LangString dataUnchecked ${LANG_ENGLISH} "The data folder %ProgramData%\HardwareCockpit was not deleted: the service's program was missing, so nothing could check that the folder is HardwareCockpit's own and holds no link to other files.$\n$\nIt can be removed by hand."
LangString driverStays ${LANG_ENGLISH} "The PawnIO $R2 driver stays installed.$\n$\nOther programs may use it too. To be rid of it, remove its own entry under Apps."
LangString deleteData ${LANG_ENGLISH} "Also delete settings, curves and logs"
LangString driverBox ${LANG_ENGLISH} "Remove PawnIO"
LangString driverShared ${LANG_ENGLISH} "HardwareCockpit installed the PawnIO driver. Other programs may use it as well, and they no longer work without it."
LangString driverRemoving ${LANG_ENGLISH} "Removing PawnIO ..."
LangString driverRemoved ${LANG_ENGLISH} "PawnIO removed."
LangString driverRemovedRestart ${LANG_ENGLISH} "PawnIO was removed and is gone once the machine has restarted."
LangString driverNotRemoved ${LANG_ENGLISH} "PawnIO could not be removed (code $R5). HardwareCockpit is removed all the same; the PawnIO $R2 driver stays installed.$\n$\nTo be rid of it, remove its own entry under Apps."
LangString driverRemoverNotStarted ${LANG_ENGLISH} "PawnIO's own uninstaller could not be started. HardwareCockpit is removed all the same; the PawnIO $R2 driver stays installed.$\n$\nTo be rid of it, remove its own entry under Apps."
LangString noticeTitle ${LANG_ENGLISH} "Before you go on"
LangString noticeLead ${LANG_ENGLISH} "What HardwareCockpit can do to this machine's hardware."
LangString noticeOne ${LANG_ENGLISH} "HardwareCockpit reads this machine's hardware and can drive fans and pumps. After installation it drives nothing: every fan stays with the BIOS until you assign it a curve."
LangString noticeTwo ${LANG_ENGLISH} "HardwareCockpit is an early development version. Many chips, cards and devices have not been checked on real hardware yet; the window marks them $\"unchecked$\". A wrong setting or a fault in the program can make a fan or a pump run too slowly or stop. Parts can get too hot and be damaged."
LangString noticeThree ${LANG_ENGLISH} "HardwareCockpit hands the fans back to the BIOS when it stops, crashes or hangs. That is not a guarantee. Watch your temperatures while you try a new setting."
LangString noticeFour ${LANG_ENGLISH} "HardwareCockpit is provided free of charge and without warranty (Mozilla Public License 2.0, sections 6 and 7), as far as the law allows."
LangString noticeBox ${LANG_ENGLISH} "I have read this."
