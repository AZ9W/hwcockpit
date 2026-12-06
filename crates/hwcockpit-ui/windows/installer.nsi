; SPDX-License-Identifier: MPL-2.0
;
; This Source Code Form is subject to the terms of the Mozilla Public
; License, v. 2.0. If a copy of the MPL was not distributed with this
; file, You can obtain one at https://mozilla.org/MPL/2.0/.

; HardwareCockpit's setup package (ADR-0040, ADR-0219).
;
;   makensis /INPUTCHARSET UTF8 /DVERSION=<version> /DVERSION_FILE=<a.b.c.d>
;            /DPROGRAMS=<target\release> /DOUTFILE=<setup.exe> installer.nsi
;
; scripts/build-installer.ps1 compiles it that way once it has built, checked
; and signed what goes in; it is not meant to be compiled by hand.
;
; What the package does, in this order (docs/07-operations/installer.md):
;
; - refuses a 32-bit Windows, one older than Windows 10, and an account
;   without administrator rights (.onInit);
; - installs into %ProgramFiles%\HardwareCockpit and nowhere else (SettleFolder,
;   ADR-0040);
; - asks before it puts an older version over a newer one (AskOlder, ADR-0227);
; - asks for HardwareCockpit to be closed where it is running, and stops the service
;   of an earlier version (WaitForPrograms, StopService);
; - moves that version's three programs aside, to be put back where the new
;   service cannot be set up (MoveAside, PutPreviousBack, ADR-0227), and stops
;   with nothing changed where one of them cannot be moved;
; - puts the three programs, the PawnIO installer and the licence texts in
;   place, with the uninstaller, the start menu's shortcut carrying the
;   window's AppUserModelID and the class a press in the notification centre
;   reaches (MakeShortcut, shortcut.nsh), that class registered as the
;   window's program (RegisterActivator, ADR-0245) and the entry under
;   "Apps" (WriteEntry);
; - installs PawnIO where the machine has none or an older one (InstallDriver,
;   ADR-0013), and records it in the entry under "Apps" where the machine had
;   none (ADR-0267);
; - asks the service's own program to install itself, and reads the number it
;   ends with (InstallService, ADR-0040).
;
; Nothing here knows what a trimmed privilege list is, which folder the
; service belongs in, or how long to wait for a program somebody still holds
; open - that lives in crates/hwcockpitd/src/install.rs, where it is tested and
; where it is the same code a developer runs by hand. So the service's part of
; this file is a call and a reading of the number that comes back. The numbers
; are crates/hwcockpitd/src/exit.rs, repeated below under the same names, and
; every one of them asks for a different sentence, which is why they exist. A
; test holds the two files together (`the_installer_knows_every_code_of_install`
; in exit.rs).
;
; The uninstaller does it backwards: the service removes itself first, then
; the files go, and the data only where the box on its first page is ticked
; (ADR-0195). PawnIO goes only where this installer recorded that it brought
; it and the second box on that page, shown only then, is ticked
; (un.RemoveDriver, ADR-0267). Where the service's program is missing, the
; uninstaller deregisters the service itself, but only once the machine has
; restarted since the service last ran (un.RemoveService, ADR-0237).
;
; German and English (NF-012): the package's own words are lang\German.nsh and
; lang\English.nsh, the pages' words Modern UI's own language files.

Unicode true
ManifestDPIAware true
RequestExecutionLevel admin
; zlib, NSIS's own default: then everything of NSIS the package carries - the
; setup's program, the plug-ins, the decompressor - is under the zlib/libpng
; licence, which asks nothing of a package (docs/05-development/build.md).
; LZMA would make it about a quarter smaller, under a licence of its own.
SetCompressor zlib

!ifndef VERSION
  !error "VERSION is not defined: scripts/build-installer.ps1 passes the window's version."
!endif
!ifndef VERSION_FILE
  !error "VERSION_FILE is not defined: scripts/build-installer.ps1 passes it as four numbers."
!endif
!ifndef PROGRAMS
  !error "PROGRAMS is not defined: scripts/build-installer.ps1 passes target\release."
!endif
!ifndef OUTFILE
  !error "OUTFILE is not defined: scripts/build-installer.ps1 passes where the package goes."
!endif

; The window's crate, and the repository around it.
!define HWCOCKPIT_UI "${__FILEDIR__}\.."
!define HWCOCKPIT_ROOT "${__FILEDIR__}\..\..\.."

; The folder under %ProgramFiles% - the one `--install` copies to (`FOLDER` in
; crates/hwcockpitd/src/install.rs).
!define HWCOCKPIT_FOLDER "HardwareCockpit"

; The entry under "Apps", and the uninstaller it starts.
!define HWCOCKPIT_ENTRY "Software\Microsoft\Windows\CurrentVersion\Uninstall\HardwareCockpit"
!define HWCOCKPIT_UNINSTALLER "uninstall.exe"

; Where COM looks for a class per machine, and the argument the window's
; program knows a start for a press in the notification centre by
; (`TOAST_ACTIVATED` in crates/hwcockpit-platform/src/desktop/activator.rs).
; The class's identifier is shortcut.nsh's HWCOCKPIT_TOAST_ACTIVATOR.
!define HWCOCKPIT_CLASSES "Software\Classes\CLSID"
!define HWCOCKPIT_TOAST_ACTIVATED "-ToastActivated"

; The version of the PawnIO installer packed beside this one, read at compile
; time from the one file that also carries its digest (vendor\pawnio.txt). A
; machine with this version or newer is left alone; anything older or absent
; gets it installed (ADR-0013).
!searchparse /file "${HWCOCKPIT_UI}\vendor\pawnio.txt" "version=" HWCOCKPIT_PAWNIO_VERSION

; The service's name with the service control manager (`SERVICE_NAME` in
; crates/hwcockpit-platform/src/registration.rs).
!define HWCOCKPIT_SERVICE "HardwareCockpit"

; Where PawnIO's own installer records itself.
!define HWCOCKPIT_PAWNIO_KEY "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO"

; Where Windows registers PawnIO's driver as a service: there on a machine
; whose PawnIO came without the entry above, too.
!define HWCOCKPIT_PAWNIO_SERVICE "SYSTEM\CurrentControlSet\Services\PawnIO"

; The value under HardwareCockpit's entry under "Apps" that records that this
; installer brought PawnIO onto a machine that had none: a DWORD 1, written by
; InstallDriver, kept by every update, and gone with the entry when
; HardwareCockpit is uninstalled (ADR-0267).
!define HWCOCKPIT_PAWNIO_RECORD "PawnIOInstalledByHardwareCockpit"

; The notice of what HardwareCockpit can do to the hardware (ADR-0286): the number
; its text carries, raised whenever the text changes, and the value under
; HardwareCockpit's entry under "Apps" that records the number of the text read on
; the notice's page - a DWORD, written by WriteEntry where the page was left
; with its box ticked, kept by every update, and gone with the entry when
; HardwareCockpit is uninstalled. The page is shown where the record is missing or
; older than the text (NoticeShow).
!define HWCOCKPIT_NOTICE 1
!define HWCOCKPIT_NOTICE_RECORD "NoticeRead"

; How far before the boot's start a state file the uninstaller cannot read
; must have been written last to count as written before the boot: two
; seconds, in FILETIME's hundreds of nanoseconds (`BEFORE_BOOT_MARGIN` in
; crates/hwcockpitd/src/restore.rs, held to it by
; `the_uninstaller_allows_the_service_s_margin_before_the_boot` there).
!define HWCOCKPIT_BEFORE_BOOT_MARGIN 20000000

; How `--install` and `--uninstall` end (crates/hwcockpitd/src/exit.rs).
!define EXIT_OK 0
!define EXIT_RESTORE_INCOMPLETE 4
!define EXIT_NOT_ELEVATED 5
!define EXIT_NO_PLACE 6
!define EXIT_SERVICE_REFUSED 7
!define EXIT_NOT_RUNNING 8
!define EXIT_DATA_DIRECTORY_UNSAFE 10
!define EXIT_REMOVED_DATA_UNSAFE 11
!define EXIT_ALREADY_RUNNING 13
!define EXIT_PROGRAM_FOLDER_UNSAFE 14

Name "HardwareCockpit"
OutFile "${OUTFILE}"
InstallDir "$PROGRAMFILES64\${HWCOCKPIT_FOLDER}"
BrandingText "HardwareCockpit ${VERSION}"
ShowInstDetails show
ShowUninstDetails show

; The uninstaller is written while compiling and carried inside the package;
; where the build signs, it is signed here, before it is packed, because nothing
; can reach it afterwards.
!ifdef SIGNTOOL
  !uninstfinalize '"${SIGNTOOL}" sign /fd SHA256 /sha1 ${THUMBPRINT} /tr ${TIMESTAMP} /td SHA256 /q "%1"' = 0
!endif
; A release checks every signature it ships (ADR-0227), and the uninstaller's is
; out of reach once it is packed. So the build that checks -
; scripts/build-installer.ps1 -Release - names a place, and the uninstaller is
; copied there after it was signed, byte for byte what is packed, for the script
; to check as it checks the programs and the package (Assert-Signature). Below
; the signing, since the copy has to be of the signed file; were it ever taken
; before the signing, the copy would be unsigned and the check would refuse it,
; so the order can stop a release but never pass an unsigned uninstaller. A
; build without -Release names no place and copies nothing.
!ifdef UNINSTALLER_COPY
  !uninstfinalize 'copy /b /y "%1" "${UNINSTALLER_COPY}"' = 0
!endif

!include MUI2.nsh
!include LogicLib.nsh
!include x64.nsh
!include WinVer.nsh
!include FileFunc.nsh
!include WordFunc.nsh
!include nsDialogs.nsh

; Set when the installation stopped on purpose, so that the finish page does
; not offer to start a HardwareCockpit that is not there.
Var Failed
; The box on the uninstaller's first page (ADR-0195), and what it said when
; the page was left. Never shown on a silent uninstall, so nought there.
Var DeleteBox
Var DeleteData
; Whether HardwareCockpit's entry under "Apps" records that this installer brought
; PawnIO (ADR-0267): 1 for that, read in un.onInit, before the section
; deletes the entry the value lives under. The box beside it on the confirm
; page, 0 where it is not shown, and 1 in DriverTicked where it was ticked
; when the page was left - never on a silent uninstall, which shows no page.
Var DriverRecorded
Var DriverBox
Var DriverTicked
; Set where --uninstall removed the service beside a data directory that was not
; its own (ADR-0222): that folder is not deleted, box or not. 1 for that, 2
; where --uninstall could not run at all and nothing checked the folder, 3 where
; the uninstaller deregistered the service itself for the same want of its
; program and has said already that the folder stays (un.RemoveService,
; ADR-0237).
Var DataUnsafe
; The version the entry under "Apps" named before this installation wrote its
; own, empty on a first installation (AskOlder). Written back where the
; previous version is put back (PutPreviousBack).
Var Installed
; Whether the programs of the installation that was there are set aside as
; *.previous (ADR-0227): 0 not, 1 set aside, 2 already put back or tried.
Var Previous
; 1 where StopService stopped a running service, so that an update which
; stops before anything is copied starts it again (MoveAside).
Var Stopped
; The notice's page (ADR-0286): its text and its box, and 1 in NoticeTicked
; once the page was left with the box ticked - never on a silent
; installation, which shows no page, nor on an update whose text was read.
Var NoticeText
Var NoticeBox
Var NoticeTicked

;--------------------------------
; Pages

!define MUI_ICON "${HWCOCKPIT_UI}\icons\icon.ico"
!define MUI_UNICON "${HWCOCKPIT_UI}\icons\icon.ico"
!define MUI_ABORTWARNING
!define MUI_UNABORTWARNING

; The language chosen here is kept where the window looks for it before it
; speaks for the first time (`installer_language` in
; crates/hwcockpit-platform/src/language.rs): Modern UI writes it once the
; files are in place. The dialog is always shown, with the language of the
; last installation or else the display language chosen, and always with both
; languages, whatever the machine's code page.
!define MUI_LANGDLL_REGISTRY_ROOT HKCU
!define MUI_LANGDLL_REGISTRY_KEY "Software\hwcockpit\HardwareCockpit"
!define MUI_LANGDLL_REGISTRY_VALUENAME "Installer Language"
!define MUI_LANGDLL_ALWAYSSHOW
!define MUI_LANGDLL_ALLLANGUAGES
!define MUI_LANGDLL_WINDOWTITLE "HardwareCockpit"
!define MUI_LANGDLL_INFO "Sprache der Installation / Language of the setup"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${HWCOCKPIT_ROOT}\LICENSE"
; What HardwareCockpit can do to the hardware, before anything is installed
; (ADR-0286).
Page custom NoticeShow NoticeLeave
; No folder page: the folder is not a choice (ADR-0040).
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE FinishPre
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "$(startWindow)"
!define MUI_FINISHPAGE_RUN_FUNCTION StartWindow
!insertmacro MUI_PAGE_FINISH

!define MUI_PAGE_CUSTOMFUNCTION_SHOW un.ConfirmShow
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE un.ConfirmLeave
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

; English first: where the display language is neither, the package speaks
; English, as the window does (ADR-0107).
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "German"
!include "${__FILEDIR__}\lang\English.nsh"
!include "${__FILEDIR__}\lang\German.nsh"

!include "${__FILEDIR__}\shortcut.nsh"

; The package's version resource, with what the window's carries
; (`resource_script` in crates/hwcockpit-ui/build.rs). That names no copyright
; holder and no company, and neither does this - which NSIS would otherwise
; warn about, once per missing key.
!pragma warning disable 9100
VIProductVersion "${VERSION_FILE}"
VIFileVersion "${VERSION_FILE}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "ProductName" "HardwareCockpit"
VIAddVersionKey /LANG=${LANG_ENGLISH} "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_ENGLISH} "FileDescription" "HardwareCockpit Setup"

;--------------------------------
; Before anything is shown

; Administrator rights, asked for by the manifest; where Windows gave none -
; user account control switched off, an ordinary account - nothing below could
; be written, and saying so now beats a list of files that failed.
!macro HWCOCKPIT_NEEDS_ADMIN
  UserInfo::GetAccountType
  Pop $0
  ${If} $0 != "Admin"
    MessageBox MB_ICONSTOP "$(needsAdmin)" /SD IDOK
    Abort
  ${EndIf}
!macroend

Function .onInit
  ; The programs are 64-bit and HardwareCockpit is for Windows 10 and 11.
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_ICONSTOP "$(needsWindows)" /SD IDOK
    Abort
  ${EndIf}
  !insertmacro HWCOCKPIT_NEEDS_ADMIN

  ; The programs are 64-bit, and so are the keys they and PawnIO read: the
  ; entry under "Apps", PawnIO's own. This installer is a 32-bit program
  ; and would otherwise be looking at the 32-bit view.
  SetRegView 64

  !insertmacro MUI_LANGDLL_DISPLAY
FunctionEnd

Function un.onInit
  !insertmacro HWCOCKPIT_NEEDS_ADMIN
  SetRegView 64
  ; Before the confirm page, which shows the box for it, and before the
  ; section, which deletes the entry (ADR-0267). Empty where there is none.
  ReadRegDWORD $DriverRecorded HKLM "${HWCOCKPIT_ENTRY}" "${HWCOCKPIT_PAWNIO_RECORD}"
  !insertmacro MUI_UNGETLANGUAGE
FunctionEnd

;--------------------------------
; Installing

Section "-HardwareCockpit"
  SetShellVarContext all
  SetRegView 64

  Call SettleFolder
  Call AskOlder
  Call WaitForPrograms
  Call StopService
  Call MoveAside

  SetOutPath "$INSTDIR"
  ; Under the names they are installed with (ADR-0096, ADR-0130).
  File "/oname=hwcockpit-ui.exe" "${PROGRAMS}\hwcockpit-ui.exe"
  File "/oname=hwcockpit-service.exe" "${PROGRAMS}\hwcockpitd.exe"
  File "/oname=hwcockpit-cli.exe" "${PROGRAMS}\hwcockpit.exe"
  ; Unchanged, and kept after the installation: the window's button that
  ; installs the driver later runs it from here, without a download (F-046).
  File "${HWCOCKPIT_UI}\vendor\PawnIO_setup.exe"
  ; The licence texts THIRD-PARTY-NOTICES names, beside it and the programs.
  File "/oname=LICENSE.txt" "${HWCOCKPIT_ROOT}\LICENSE"
  File "/oname=THIRD-PARTY-NOTICES.txt" "${HWCOCKPIT_ROOT}\THIRD-PARTY-NOTICES"
  File "${HWCOCKPIT_ROOT}\crates\hwcockpit-hw\modules\LICENSE-LGPL-2.1.txt"
  File "/oname=DEPENDENCY-LICENSES.txt" "${HWCOCKPIT_ROOT}\docs\08-legal\third-party.md"
  ; The source of the PawnIO modules built into the service, the archive of
  ; their release whole and under its own name, beside the licence it stands
  ; under (ADR-0291). The repository keeps one such archive, the one of the
  ; modules' release (crates\hwcockpit-hw\src\modules.rs). An earlier
  ; release's goes first: an update leaves the source of the modules it
  ; brings and no other.
  Delete "$INSTDIR\PawnIO.Modules-*-source.zip"
  File "${HWCOCKPIT_ROOT}\crates\hwcockpit-hw\modules\PawnIO.Modules-*-source.zip"

  WriteUninstaller "$INSTDIR\${HWCOCKPIT_UNINSTALLER}"
  Call MakeShortcut
  Call RegisterActivator
  ; Before the service: where setting it up fails, the entry is there, and
  ; with it the way to take the files back off.
  Call WriteEntry

  Call InstallDriver
  Call InstallService
SectionEnd

; The service runs as LocalSystem, so its program must sit where no ordinary
; user may write - otherwise somebody without rights swaps the file that
; starts as SYSTEM. %ProgramFiles% guarantees that; a folder somebody typed
; does not. And --install would copy the service there anyway, so a chosen
; folder would leave a second set of files that no uninstall removes.
;
; There is no folder page, but /D= on the command line still sets one. Said
; rather than silently corrected, and before any file is copied, so nothing
; has to be taken back.
Function SettleFolder
  StrCpy $R0 "$PROGRAMFILES64\${HWCOCKPIT_FOLDER}"
  ${IfNot} $INSTDIR == $R0
    MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "$(folderFixed)" /SD IDOK IDOK folder_settled
    StrCpy $Failed 1
    Abort
    folder_settled:
    StrCpy $INSTDIR $R0
  ${EndIf}
FunctionEnd

; The version on the stack without what follows a `-` or a `+`: the numbers
; ${VersionCompare} can compare. Two builds of the same numbers count as the
; same version.
Function VersionCore
  Exch $0
  Push $1
  Push $2
  StrCpy $1 0
  core_next:
    StrCpy $2 $0 1 $1
    ${If} $2 == ""
      Goto core_done
    ${EndIf}
    ${If} $2 == "-"
    ${OrIf} $2 == "+"
      StrCpy $0 $0 $1
      Goto core_done
    ${EndIf}
    IntOp $1 $1 + 1
    Goto core_next
  core_done:
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; A package older than the installed version asks first (ADR-0227), with "No" as
; the default, and on a silent installation, which cannot ask, the default is
; the answer. An older service refuses a configuration of a newer format and
; runs on its defaults (ADR-0231): installing one is a decision, not an
; accident. Asked before anything is stopped or copied, so that "No" leaves
; everything running as it was.
;
; The installed version is the one the entry under "Apps" names (WriteEntry);
; without an entry - a service installed by hand - nothing is asked.
Function AskOlder
  ReadRegStr $Installed HKLM "${HWCOCKPIT_ENTRY}" "DisplayVersion"
  ${If} $Installed == ""
    Return
  ${EndIf}
  Push "${VERSION}"
  Call VersionCore
  Pop $R1
  Push $Installed
  Call VersionCore
  Pop $R2
  ; 2 means the installed one is the newer of the two.
  ${VersionCompare} $R1 $R2 $R3
  ${If} $R3 = 2
    StrCpy $R2 $Installed
    MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "$(olderVersion)" /SD IDNO IDYES older_chosen
    StrCpy $Failed 1
    Abort
    older_chosen:
  ${EndIf}
FunctionEnd

; Whether the file whose path is on the stack is held open by a running
; program: 1 or 0 on the stack. Being able to open it for writing is exactly
; the condition replacing or deleting it needs; opened for appending and
; closed again, nothing in it changes.
!macro HWCOCKPIT_HELD un
Function ${un}Held
  Exch $0
  Push $1
  ${If} ${FileExists} "$0"
    ClearErrors
    FileOpen $1 "$0" a
    ${If} ${Errors}
      StrCpy $0 1
    ${Else}
      FileClose $1
      StrCpy $0 0
    ${EndIf}
  ${Else}
    StrCpy $0 0
  ${EndIf}
  Pop $1
  Exch $0
FunctionEnd
!macroend
!insertmacro HWCOCKPIT_HELD ""
!insertmacro HWCOCKPIT_HELD "un."

; A running window holds its program, and Windows lets nobody replace or
; delete a running program. It runs more often than it seems: in the
; notification area, from the logon on, wherever it starts with Windows
; (F-053) - on every account that switched that on. The command line holds
; its own while a command runs.
;
; Asked to close rather than closed. The window has no command that ends it
; from outside (`hwcockpit-cli window` shows and hides it, crates/hwcockpit/src/window.rs),
; and ending a program somebody is looking at is not the installer's to do.
; Asked before the service is stopped, so that whoever cancels here finds
; everything running as before.
!macro HWCOCKPIT_WAIT_FOR_PROGRAMS un
Function ${un}WaitForPrograms
  programs_check:
  StrCpy $R1 0
  Push "$INSTDIR\hwcockpit-ui.exe"
  Call ${un}Held
  Pop $R2
  IntOp $R1 $R1 | $R2
  Push "$INSTDIR\hwcockpit-cli.exe"
  Call ${un}Held
  Pop $R2
  IntOp $R1 $R1 | $R2
  ${If} $R1 = 1
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(programsHeld)" /SD IDCANCEL IDRETRY programs_check
    StrCpy $Failed 1
    Abort
  ${EndIf}
FunctionEnd
!macroend
!insertmacro HWCOCKPIT_WAIT_FOR_PROGRAMS ""
!insertmacro HWCOCKPIT_WAIT_FOR_PROGRAMS "un."

; An update finds the service running out of the folder about to be written
; to, and Windows does not let a running program be overwritten. Stopping it
; after the files would be too late: the installer would report success, the
; window would be new and the service would still be yesterday's. Nothing
; says so - a copy that was refused looks exactly like one that was not
; needed.
;
; Stopping it here also hands every fan back to the firmware, which is where
; they belong while an installer is running (F-006).
;
; A first install has no service and skips all of this.
;
; The service's program is hwcockpit-service.exe since ADR-0130; an
; installation from before has it as hwcockpitd.exe. Whichever is there is the
; file a running service holds open - the new name first, because where both
; lie the registration points at it.
Function StopService
  StrCpy $Stopped 0
  StrCpy $R6 ""
  ${If} ${FileExists} "$INSTDIR\hwcockpit-service.exe"
    StrCpy $R6 "$INSTDIR\hwcockpit-service.exe"
  ${ElseIf} ${FileExists} "$INSTDIR\hwcockpitd.exe"
    StrCpy $R6 "$INSTDIR\hwcockpitd.exe"
  ${EndIf}
  ${If} $R6 == ""
    Return
  ${EndIf}

  DetailPrint "$(serviceStopping)"
  ; By its full path: a bare name is looked for beside the setup package
  ; first, where an sc.exe of anybody's would run with the package's rights.
  nsExec::ExecToLog '"$SYSDIR\sc.exe" stop ${HWCOCKPIT_SERVICE}'
  Pop $R2
  ; sc.exe ends with the service control manager's answer: 0 where a running
  ; service was asked to stop, 1062 (ERROR_SERVICE_NOT_ACTIVE) where it was
  ; not running, which then is not started by StartStopped either.
  ${If} $R2 == 0
    StrCpy $Stopped 1
  ${EndIf}

  ; `sc stop` returns once the request is accepted; the process ends a moment
  ; later, and until it does its program stays locked. So wait for the file
  ; rather than for the service manager - fifteen seconds, in quarters.
  StrCpy $R3 0
  service_wait:
    Push $R6
    Call Held
    Pop $R4
    ${If} $R4 = 0
      Return
    ${EndIf}
    Sleep 250
    IntOp $R3 $R3 + 1
    ${If} $R3 < 60
      Goto service_wait
    ${EndIf}

  ; Still held. Said rather than letting the copy be refused in silence.
  MessageBox MB_ICONEXCLAMATION "$(serviceStuck)" /SD IDOK
  StrCpy $Failed 1
  Abort
FunctionEnd

; The programs of an update are three files the copy overwrites, and only
; afterwards does the new service's --install say whether it can be set up.
; Where it cannot, the old files would be gone and no service would run: the
; fans with their firmware, safe, but nothing regulating them until somebody
; installs again. So the three are moved aside first, as *.previous, and put
; back where it fails (PutPreviousBack, ADR-0227).
;
; Only an installation whose service is hwcockpit-service.exe: one from before
; ADR-0130 runs hwcockpitd.exe, which the copy does not overwrite, and is
; brought over by --install (`retire_former`) without a way back. A first
; installation has nothing to set aside.
;
; Where one of the three cannot be moved - a virus scanner holding it, say - the
; update stops before anything is copied (ADR-0227): an update without a way
; back is one whose failing service leaves no version running. The ones already
; moved go back, the service StopService stopped is started again, and the
; message names the program and says that nothing was changed. The rest are not
; tried once one has failed: there is nothing to gain by moving them, only more
; to put back.
Function MoveAside
  StrCpy $Previous 0
  ${IfNot} ${FileExists} "$INSTDIR\hwcockpit-service.exe"
    Return
  ${EndIf}
  ; $R0 names the program being moved, and the one that failed for the
  ; message (updateNotMoved).
  StrCpy $R0 "hwcockpit-service.exe"
  Push $R0
  Call SetAside
  Pop $R8
  ${If} $R8 = 1
    StrCpy $R0 "hwcockpit-ui.exe"
    Push $R0
    Call SetAside
    Pop $R8
  ${EndIf}
  ${If} $R8 = 1
    StrCpy $R0 "hwcockpit-cli.exe"
    Push $R0
    Call SetAside
    Pop $R8
  ${EndIf}
  ${If} $R8 = 1
    StrCpy $Previous 1
    Return
  ${EndIf}
  ; Back where they were: only the files that are missing now, so that one
  ; whose move failed is never replaced by an older *.previous left beside it.
  Push "hwcockpit-service.exe"
  Call UndoAside
  Push "hwcockpit-ui.exe"
  Call UndoAside
  Push "hwcockpit-cli.exe"
  Call UndoAside
  StrCpy $R9 ""
  Call StartStopped
  MessageBox MB_ICONSTOP "$(updateNotMoved)" /SD IDOK
  StrCpy $Failed 1
  Abort
FunctionEnd

; Starts the service again that StopService stopped, where an update stops
; before anything was copied (MoveAside): its registration and its program
; are as they were, so starting it is all it takes. From System32, as
; un.RemoveService runs sc.exe. Where it does not start, $R9 holds the
; sentence that says so, for the message beneath; otherwise it is left as it
; was.
Function StartStopped
  ${If} $Stopped != 1
    Return
  ${EndIf}
  DetailPrint "$(serviceStartingAgain)"
  nsExec::ExecToLog '"$SYSDIR\sc.exe" start ${HWCOCKPIT_SERVICE}'
  Pop $R2
  ${IfNot} $R2 == 0
    StrCpy $R9 "$\n$\n$(serviceNotStartedAgain)"
  ${EndIf}
FunctionEnd

; Moves the program named on the stack aside as <name>.previous: 1 on the
; stack where that worked or there was nothing to move, 0 where it did not.
; A *.previous of an earlier run goes first; where it will not go, nothing is
; moved, so that it can never be taken for this installation's file.
Function SetAside
  Exch $0
  ${IfNot} ${FileExists} "$INSTDIR\$0"
    StrCpy $0 1
    Exch $0
    Return
  ${EndIf}
  Delete "$INSTDIR\$0.previous"
  ${If} ${FileExists} "$INSTDIR\$0.previous"
    StrCpy $0 0
    Exch $0
    Return
  ${EndIf}
  ClearErrors
  Rename "$INSTDIR\$0" "$INSTDIR\$0.previous"
  ${If} ${Errors}
    StrCpy $0 0
  ${Else}
    StrCpy $0 1
  ${EndIf}
  Exch $0
FunctionEnd

; Puts the program named on the stack back from <name>.previous where it is
; missing - before anything was copied.
Function UndoAside
  Exch $0
  ${IfNot} ${FileExists} "$INSTDIR\$0"
  ${AndIf} ${FileExists} "$INSTDIR\$0.previous"
    Rename "$INSTDIR\$0.previous" "$INSTDIR\$0"
  ${EndIf}
  Pop $0
FunctionEnd

; Replaces the program named on the stack by its <name>.previous: 1 on the
; stack where that worked or there was no previous one - then the new file
; stays, as it is better than none -, 0 where it did not.
Function TakeBack
  Exch $0
  ${IfNot} ${FileExists} "$INSTDIR\$0.previous"
    StrCpy $0 1
    Exch $0
    Return
  ${EndIf}
  Delete "$INSTDIR\$0"
  ClearErrors
  Rename "$INSTDIR\$0.previous" "$INSTDIR\$0"
  ${If} ${Errors}
    StrCpy $0 0
  ${Else}
    StrCpy $0 1
  ${EndIf}
  Exch $0
FunctionEnd

; Puts the previous version back where the new one's service could not be set up
; (ADR-0227): the three programs, the version in the entry under "Apps", and its
; service, registered and started by its own --install, as the update had found
; it. On the stack: "none" where nothing was set aside, "back" where the
; previous service runs again, "failed" where it does not - then $R7 holds what
; its --install ended with, or nothing where the files could not be put back.
;
; Not where the new service registers and then stops at once (EXIT_NOT_RUNNING):
; the usual reason is hardware it could not open, and the installation is not
; broken (ADR-0227). Nor where it stops because another run of the service holds
; the hardware (EXIT_ALREADY_RUNNING, ADR-0248): that is no broken installation
; either.
Function PutPreviousBack
  ${If} $Previous != 1
    Push "none"
    Return
  ${EndIf}
  StrCpy $Previous 2
  DetailPrint "$(previousRestoring)"
  StrCpy $R7 ""
  StrCpy $R6 1
  Push "hwcockpit-service.exe"
  Call TakeBack
  Pop $R5
  IntOp $R6 $R6 & $R5
  Push "hwcockpit-ui.exe"
  Call TakeBack
  Pop $R5
  IntOp $R6 $R6 & $R5
  Push "hwcockpit-cli.exe"
  Call TakeBack
  Pop $R5
  IntOp $R6 $R6 & $R5
  ${If} $R6 != 1
    Push "failed"
    Return
  ${EndIf}
  ${IfNot} $Installed == ""
    WriteRegStr HKLM "${HWCOCKPIT_ENTRY}" "DisplayVersion" $Installed
  ${EndIf}
  nsExec::ExecToLog '"$INSTDIR\hwcockpit-service.exe" --install --utf16'
  Pop $R7
  ${If} $R7 == ${EXIT_OK}
    Push "back"
  ${Else}
    Push "failed"
  ${EndIf}
FunctionEnd

; Once the new service is set up, the previous programs are not needed. Left
; where a file will not go; the uninstaller takes them along.
Function DropPrevious
  Delete "$INSTDIR\hwcockpit-service.exe.previous"
  Delete "$INSTDIR\hwcockpit-ui.exe.previous"
  Delete "$INSTDIR\hwcockpit-cli.exe.previous"
  StrCpy $Previous 0
FunctionEnd

; An installation that stops at its service, with the reason in $R9: where
; the previous version was set aside, it is put back, and what is said is
; whether it runs again, with the reason beneath.
Function FailInstall
  Call PutPreviousBack
  Pop $R8
  ${If} $R8 == "back"
    MessageBox MB_ICONEXCLAMATION "$(updateRolledBack)" /SD IDOK
  ${ElseIf} $R8 == "failed"
    MessageBox MB_ICONSTOP "$(updateRollbackFailed)" /SD IDOK
  ${Else}
    MessageBox MB_ICONSTOP "$R9" /SD IDOK
  ${EndIf}
  StrCpy $Failed 1
  Abort
FunctionEnd

; The installation failed between moving the programs aside and setting up
; the service - a file that could not be written, and "Abort" chosen in the
; box NSIS shows for it: the previous version is put back the same way. Every
; other stop either comes before the move or has put it back already.
Function .onInstFailed
  ${If} $Previous == 1
    StrCpy $R9 "$(serviceNoPlace)"
    Call PutPreviousBack
    Pop $R8
    ${If} $R8 == "back"
      MessageBox MB_ICONEXCLAMATION "$(updateRolledBack)" /SD IDOK
    ${Else}
      MessageBox MB_ICONSTOP "$(updateRollbackFailed)" /SD IDOK
    ${EndIf}
  ${EndIf}
FunctionEnd

; The shortcut in the start menu of every account, to the window, under the
; window's AppUserModelID and naming the class a press in the notification
; centre reaches: Windows shows HardwareCockpit's notifications only through it
; (shortcut.nsh). Where the two do not take, the installation goes on - the
; window works without notifications - and the log says so.
Function MakeShortcut
  CreateShortcut "$SMPROGRAMS\HardwareCockpit.lnk" "$INSTDIR\hwcockpit-ui.exe" "" "$INSTDIR\hwcockpit-ui.exe" 0
  Push "$SMPROGRAMS\HardwareCockpit.lnk"
  Call NameShortcut
  Pop $0
  ${If} $0 != 0
    IntFmt $0 "0x%08X" $0
    DetailPrint "$(shortcutUnnamed)"
  ${EndIf}
FunctionEnd

; The class Windows creates for a press on one of HardwareCockpit's notifications in
; the notification centre (ADR-0245): a local server, the window's program with the
; argument it knows such a start by - COM appends " -Embedding" to it -, and the
; program's file alone, unquoted, as ServerExecutable, so that COM does not have to
; read the path out of the command line (Microsoft, "LocalServer32"). Per machine,
; in the 64-bit view (.onInit), as the shortcut that names it is every account's.
; Written again by an update, removed by the uninstaller.
Function RegisterActivator
  WriteRegStr HKLM "${HWCOCKPIT_CLASSES}\${HWCOCKPIT_TOAST_ACTIVATOR}" "" "HardwareCockpit"
  WriteRegStr HKLM "${HWCOCKPIT_CLASSES}\${HWCOCKPIT_TOAST_ACTIVATOR}\LocalServer32" "" '"$INSTDIR\hwcockpit-ui.exe" ${HWCOCKPIT_TOAST_ACTIVATED}'
  WriteRegStr HKLM "${HWCOCKPIT_CLASSES}\${HWCOCKPIT_TOAST_ACTIVATOR}\LocalServer32" "ServerExecutable" "$INSTDIR\hwcockpit-ui.exe"
FunctionEnd

; The entry under "Apps", per machine. No publisher and no web address: the
; project names neither yet.
Function WriteEntry
  WriteRegStr HKLM "${HWCOCKPIT_ENTRY}" "DisplayName" "HardwareCockpit"
  WriteRegStr HKLM "${HWCOCKPIT_ENTRY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "${HWCOCKPIT_ENTRY}" "DisplayIcon" "$INSTDIR\hwcockpit-ui.exe,0"
  WriteRegStr HKLM "${HWCOCKPIT_ENTRY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${HWCOCKPIT_ENTRY}" "UninstallString" '"$INSTDIR\${HWCOCKPIT_UNINSTALLER}"'
  WriteRegStr HKLM "${HWCOCKPIT_ENTRY}" "QuietUninstallString" '"$INSTDIR\${HWCOCKPIT_UNINSTALLER}" /S'
  WriteRegDWORD HKLM "${HWCOCKPIT_ENTRY}" "NoModify" 1
  WriteRegDWORD HKLM "${HWCOCKPIT_ENTRY}" "NoRepair" 1
  ; In KiB, which is what "Apps" reads it as.
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKLM "${HWCOCKPIT_ENTRY}" "EstimatedSize" $0
  ; The notice read in this run (ADR-0286). Where its page was not shown -
  ; a silent installation, an update whose text was read - nothing is
  ; written, and what an earlier installation recorded stays.
  ${If} $NoticeTicked == 1
    WriteRegDWORD HKLM "${HWCOCKPIT_ENTRY}" "${HWCOCKPIT_NOTICE_RECORD}" ${HWCOCKPIT_NOTICE}
  ${EndIf}
FunctionEnd

; PawnIO first: the service looks for the driver when it starts, and a start
; that finds none comes up read-only (F-046). Shipped unchanged and run
; silently, so the person sees one installation and one rights dialog
; (ADR-0013).
;
; PawnIO is 64-bit and writes its key in the native view, which is the view
; this installer reads in (.onInit).
;
; Where this run brings PawnIO onto a machine that had none, the entry under
; "Apps" records it, so that the uninstaller can offer to take it along
; (ADR-0267).
Function InstallDriver
  ReadRegStr $R2 HKLM "${HWCOCKPIT_PAWNIO_KEY}" "DisplayVersion"

  ; Whether any PawnIO was there before this run - its entry under "Apps",
  ; or its driver registered with Windows without one: 1 for that. A PawnIO
  ; that was there is never recorded as HardwareCockpit's, not even an older one
  ; this run updates.
  StrCpy $R6 0
  ${IfNot} $R2 == ""
    StrCpy $R6 1
  ${EndIf}
  ClearErrors
  ReadRegDWORD $R7 HKLM "${HWCOCKPIT_PAWNIO_SERVICE}" "Type"
  ${IfNot} ${Errors}
    StrCpy $R6 1
  ${EndIf}

  ${If} $R2 == ""
    StrCpy $R3 "install"
  ${Else}
    ; 1 means the one this installer carries is the newer of the two.
    ${VersionCompare} "${HWCOCKPIT_PAWNIO_VERSION}" "$R2" $R4
    ${If} $R4 = 1
      StrCpy $R3 "install"
    ${Else}
      StrCpy $R3 "keep"
    ${EndIf}
  ${EndIf}

  ${If} $R3 == "keep"
    DetailPrint "$(driverPresent)"
    Return
  ${EndIf}

  DetailPrint "$(driverInstalling)"
  ; Where the setup cannot be started at all, ExecWait sets the error flag
  ; and leaves the number undefined - and an empty one, compared as a
  ; number, reads as 0. So the number is compared as text, and a setup that
  ; never ran is "error".
  ClearErrors
  ExecWait '"$INSTDIR\PawnIO_setup.exe" -install -silent' $R5
  ${If} ${Errors}
    StrCpy $R5 "error"
  ${EndIf}
  ; Installed, at once or with the next restart: recorded where nothing of
  ; PawnIO was there before. No installer deletes or rewrites the value
  ; otherwise, so an update that leaves PawnIO alone keeps it.
  ${If} $R5 == 0
  ${OrIf} $R5 == 3010
    ${If} $R6 = 0
      WriteRegDWORD HKLM "${HWCOCKPIT_ENTRY}" "${HWCOCKPIT_PAWNIO_RECORD}" 1
    ${EndIf}
  ${EndIf}
  ${If} $R5 == 0
    DetailPrint "$(driverInstalled)"
  ${ElseIf} $R5 == 3010
    ; ERROR_SUCCESS_REBOOT_REQUIRED - a running instance was replaced.
    MessageBox MB_ICONINFORMATION "$(driverRestart)" /SD IDOK
  ${Else}
    ; Not fatal. Without the driver HardwareCockpit still reads what Windows and the
    ; vendor libraries offer; the mainboard fans are visibly locked, with a
    ; button that installs it later (F-046).
    MessageBox MB_ICONEXCLAMATION "$(driverFailed)" /SD IDOK
  ${EndIf}
FunctionEnd

; The files have just landed in $INSTDIR, which is %ProgramFiles%\HardwareCockpit -
; the folder --install would copy them to. It notices that it is already
; there and only registers - and takes away the hwcockpitd.exe an installation
; from before ADR-0130 left beside it.
;
; --utf16: nsExec shows a program's output as ANSI unless it is UTF-16, and
; every umlaut of a UTF-8 line came out garbled (`for_the_installer` in
; crates/hwcockpitd/src/install.rs).
Function InstallService
  DetailPrint "$(serviceSetting)"
  nsExec::ExecToLog '"$INSTDIR\hwcockpit-service.exe" --install --utf16'
  Pop $0

  ; Each failure stops the installation; where it is an update, FailInstall puts
  ; the previous version back first (ADR-0227).
  ${If} $0 == ${EXIT_OK}
    DetailPrint "$(serviceRuns)"
    Call DropPrevious
  ${ElseIf} $0 == ${EXIT_NOT_RUNNING}
    ; Registered and in place, but it did not stay up. The installation is
    ; done and must not be undone: the usual reason is hardware it could not
    ; open on this machine, and that is not a broken install.
    Call DropPrevious
    MessageBox MB_ICONEXCLAMATION "$(serviceNotRunning)" /SD IDOK
  ${ElseIf} $0 == ${EXIT_ALREADY_RUNNING}
    ; Registered and in place, and the service ended at once because another
    ; run of it holds the hardware - one started with --console, say
    ; (ADR-0248, decided on 2026-11-15). An installation as with 8, kept as
    ; it; what helps is to end that run, and its log is no help, since the
    ; run that ended wrote none.
    Call DropPrevious
    MessageBox MB_ICONEXCLAMATION "$(serviceHeldInstalled)" /SD IDOK
  ${ElseIf} $0 == ${EXIT_NOT_ELEVATED}
    StrCpy $R9 "$(serviceNoRights)"
    Call FailInstall
  ${ElseIf} $0 == ${EXIT_NO_PLACE}
    StrCpy $R9 "$(serviceNoPlace)"
    Call FailInstall
  ${ElseIf} $0 == ${EXIT_SERVICE_REFUSED}
    StrCpy $R9 "$(serviceRefused)"
    Call FailInstall
  ${ElseIf} $0 == ${EXIT_PROGRAM_FOLDER_UNSAFE}
    ; Another account may change the program folder: nothing is registered
    ; from there (ADR-0040).
    StrCpy $R9 "$(serviceFolderUnsafe)"
    Call FailInstall
  ${Else}
    StrCpy $R9 "$(serviceFailed)"
    Call FailInstall
  ${EndIf}
FunctionEnd

; The notice's page (ADR-0286), after the licence: what HardwareCockpit can do to
; fans and pumps, that it is an early version, and that it comes without warranty
; - in a field that scrolls, with a box under it, and "Next" greyed until the box
; is ticked. Skipped where an installation here recorded this text as read; a
; silent installation shows no page at all. The text is ADR-0286's, paragraph for
; paragraph (lang\German.nsh and lang\English.nsh, noticeOne to noticeFour).
Function NoticeShow
  ReadRegDWORD $0 HKLM "${HWCOCKPIT_ENTRY}" "${HWCOCKPIT_NOTICE_RECORD}"
  ${If} $0 >= ${HWCOCKPIT_NOTICE}
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "$(noticeTitle)" "$(noticeLead)"
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  ; Filled a paragraph at a time, a string of the setup's holding no more
  ; than 1024 characters, and made read-only once it is full. Not nsDialogs'
  ; own style for a text field, which scrolls sideways: a line then runs out
  ; of the field instead of breaking (seen on 2026-11-29).
  nsDialogs::CreateControl EDIT ${DEFAULT_STYLES}|${WS_TABSTOP}|${ES_MULTILINE}|${ES_AUTOVSCROLL}|${WS_VSCROLL} ${WS_EX_WINDOWEDGE}|${WS_EX_CLIENTEDGE} 0 0 100% 118u ""
  Pop $NoticeText
  SendMessage $NoticeText ${EM_REPLACESEL} 0 "STR:$(noticeOne)$\r$\n$\r$\n"
  SendMessage $NoticeText ${EM_REPLACESEL} 0 "STR:$(noticeTwo)$\r$\n$\r$\n"
  SendMessage $NoticeText ${EM_REPLACESEL} 0 "STR:$(noticeThree)$\r$\n$\r$\n"
  SendMessage $NoticeText ${EM_REPLACESEL} 0 "STR:$(noticeFour)"
  SendMessage $NoticeText ${EM_SETREADONLY} 1 0
  SendMessage $NoticeText ${EM_SETSEL} 0 0
  SendMessage $NoticeText ${EM_SCROLLCARET} 0 0
  ${NSD_CreateCheckbox} 0 124u 100% 12u "$(noticeBox)"
  Pop $NoticeBox
  ${NSD_OnClick} $NoticeBox NoticeClicked
  GetDlgItem $0 $HWNDPARENT 1
  EnableWindow $0 0
  nsDialogs::Show
FunctionEnd

; "Next" follows the box.
Function NoticeClicked
  Pop $0
  ${NSD_GetState} $NoticeBox $1
  GetDlgItem $0 $HWNDPARENT 1
  ${If} $1 == ${BST_CHECKED}
    EnableWindow $0 1
  ${Else}
    EnableWindow $0 0
  ${EndIf}
FunctionEnd

; Left only by "Next", which the box alone enables.
Function NoticeLeave
  StrCpy $NoticeTicked 1
FunctionEnd

; Where the installation stopped, there is nothing to start.
Function FinishPre
  ${If} $Failed == 1
    Abort
  ${EndIf}
FunctionEnd

; "Start HardwareCockpit" on the finish page: the window as the person at the
; desktop, not as this installer. The installer runs elevated, and a program
; it starts itself runs elevated with it, which the window never does
; (ADR-0006). Explorer is that person's own process, with their ordinary
; rights; handed a program, the running Explorer starts it in their session.
Function StartWindow
  Exec '"$WINDIR\explorer.exe" "$INSTDIR\hwcockpit-ui.exe"'
FunctionEnd

;--------------------------------
; Uninstalling

; The box under the folder on the confirm page (ADR-0195), not ticked: whoever
; reinstalls HardwareCockpit finds the curves again. Placed one line below the
; folder's field and as wide, measured from that field so that it scales with
; the page.
Function un.ConfirmShow
  System::Call "*(i, i, i, i) p .r1"
  System::Call "user32::GetWindowRect(p $mui.UnConfirmPage.Directory, p r1)"
  System::Call "user32::MapWindowPoints(p 0, p $mui.UnConfirmPage, p r1, i 2)"
  System::Call "*$1(i .r2, i .r3, i .r4, i .r5)"
  System::Free $1
  IntOp $6 $5 - $3
  IntOp $7 $5 + $6
  IntOp $8 $4 - $2
  IntOp $9 ${WS_CHILD} | ${WS_VISIBLE}
  IntOp $9 $9 | ${WS_TABSTOP}
  IntOp $9 $9 | ${BS_AUTOCHECKBOX}
  StrCpy $0 "$(deleteData)"
  System::Call "user32::CreateWindowExW(i 0, w 'BUTTON', w r0, i r9, i r2, i r7, i r8, i r6, p $mui.UnConfirmPage, p 0, p 0, p 0) p .r1"
  StrCpy $DeleteBox $1
  SendMessage $mui.UnConfirmPage ${WM_GETFONT} 0 0 $0
  SendMessage $DeleteBox ${WM_SETFONT} $0 1

  ; The box that removes PawnIO (ADR-0267), not ticked, and only where this
  ; installer recorded that it brought PawnIO and PawnIO's entry under "Apps"
  ; still names its uninstaller. Half a line below the first box and as wide;
  ; beneath it, as wide and two and a half lines high, the sentence that other
  ; programs may use the driver, which ticking the box takes from them as well.
  StrCpy $DriverBox 0
  ${If} $DriverRecorded == 1
    Call un.DriverRemover
    Pop $1
    ${IfNot} $1 == ""
      IntOp $3 $6 / 2
      IntOp $7 $7 + $6
      IntOp $7 $7 + $3
      StrCpy $1 "$(driverBox)"
      System::Call "user32::CreateWindowExW(i 0, w 'BUTTON', w r1, i r9, i r2, i r7, i r8, i r6, p $mui.UnConfirmPage, p 0, p 0, p 0) p .r1"
      StrCpy $DriverBox $1
      SendMessage $DriverBox ${WM_SETFONT} $0 1
      IntOp $7 $7 + $6
      IntOp $5 $6 * 5
      IntOp $5 $5 / 2
      IntOp $9 ${WS_CHILD} | ${WS_VISIBLE}
      StrCpy $1 "$(driverShared)"
      System::Call "user32::CreateWindowExW(i 0, w 'STATIC', w r1, i r9, i r2, i r7, i r8, i r5, p $mui.UnConfirmPage, p 0, p 0, p 0) p .r1"
      SendMessage $1 ${WM_SETFONT} $0 1
    ${EndIf}
  ${EndIf}
FunctionEnd

Function un.ConfirmLeave
  SendMessage $DeleteBox ${BM_GETCHECK} 0 0 $0
  ${If} $0 = ${BST_CHECKED}
    StrCpy $DeleteData 1
  ${Else}
    StrCpy $DeleteData 0
  ${EndIf}
  ; Ticked only where the box was shown (ADR-0267).
  StrCpy $DriverTicked 0
  ${If} $DriverBox <> 0
    SendMessage $DriverBox ${BM_GETCHECK} 0 0 $0
    ${If} $0 = ${BST_CHECKED}
      StrCpy $DriverTicked 1
    ${EndIf}
  ${EndIf}
FunctionEnd

Section "Uninstall"
  SetShellVarContext all
  SetRegView 64

  Call un.WaitForPrograms
  Call un.RemoveService

  Delete "$INSTDIR\hwcockpit-ui.exe"
  Delete "$INSTDIR\hwcockpit-service.exe"
  Delete "$INSTDIR\hwcockpit-cli.exe"
  ; The service's former name (ADR-0130), where --install never ran to take
  ; it away.
  Delete "$INSTDIR\hwcockpitd.exe"
  ; What an update set aside and could not delete afterwards (MoveAside,
  ; DropPrevious; ADR-0227).
  Delete "$INSTDIR\hwcockpit-ui.exe.previous"
  Delete "$INSTDIR\hwcockpit-service.exe.previous"
  Delete "$INSTDIR\hwcockpit-cli.exe.previous"
  Delete "$INSTDIR\PawnIO_setup.exe"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD-PARTY-NOTICES.txt"
  Delete "$INSTDIR\LICENSE-LGPL-2.1.txt"
  Delete "$INSTDIR\DEPENDENCY-LICENSES.txt"
  Delete "$INSTDIR\PawnIO.Modules-*-source.zip"
  Delete "$INSTDIR\${HWCOCKPIT_UNINSTALLER}"
  ; Only if empty: whatever else somebody put there is theirs.
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\HardwareCockpit.lnk"
  ; The class the shortcut named (RegisterActivator), with it.
  DeleteRegKey HKLM "${HWCOCKPIT_CLASSES}\${HWCOCKPIT_TOAST_ACTIVATOR}"
  DeleteRegKey HKLM "${HWCOCKPIT_ENTRY}"

  Call un.DeleteData
  ; After the service is gone, which no longer holds the driver open.
  Call un.RemoveDriver

  ; The language this account chose in the installer, which is the
  ; installer's own (MUI_LANGDLL_REGISTRY_KEY above).
  DeleteRegValue HKCU "Software\hwcockpit\HardwareCockpit" "Installer Language"
  DeleteRegKey /ifempty HKCU "Software\hwcockpit\HardwareCockpit"
  DeleteRegKey /ifempty HKCU "Software\hwcockpit"
SectionEnd

; The string on the stack without the spaces, tabs and line ends around it.
Function un.Trim
  Exch $0
  Push $1
  trim_front:
    StrCpy $1 $0 1
    ${If} $1 == " "
    ${OrIf} $1 == "$\t"
    ${OrIf} $1 == "$\r"
    ${OrIf} $1 == "$\n"
      StrCpy $0 $0 "" 1
      Goto trim_front
    ${EndIf}
  trim_back:
    StrCpy $1 $0 1 -1
    ${If} $1 == " "
    ${OrIf} $1 == "$\t"
    ${OrIf} $1 == "$\r"
    ${OrIf} $1 == "$\n"
      StrCpy $0 $0 -1
      Goto trim_back
    ${EndIf}
  Pop $1
  Exch $0
FunctionEnd

; Whether the service control manager reports the service as stopped: 1 or 0
; on the stack (ADR-0237, condition 2). Every other state counts as running,
; and so does an answer that could not be had - a service that cannot be
; asked is not known to be stopped.
Function un.ServiceStopped
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  StrCpy $0 0
  ; SC_MANAGER_CONNECT, and SERVICE_QUERY_STATUS: asking, nothing more.
  System::Call "advapi32::OpenSCManagerW(p 0, p 0, i 1) p .r1"
  ${If} $1 <> 0
    System::Call "advapi32::OpenServiceW(p r1, w '${HWCOCKPIT_SERVICE}', i 4) p .r2"
    ${If} $2 <> 0
      ; SERVICE_STATUS: seven DWORDs, the current state the second.
      System::Call "*(i, i, i, i, i, i, i) p .r3"
      System::Call "advapi32::QueryServiceStatus(p r2, p r3) i .r4"
      ${If} $4 <> 0
        System::Call "*$3(i, i .r4)"
        ; SERVICE_STOPPED
        ${If} $4 = 1
          StrCpy $0 1
        ${EndIf}
      ${EndIf}
      System::Free $3
      System::Call "advapi32::CloseServiceHandle(p r2)"
    ${EndIf}
    System::Call "advapi32::CloseServiceHandle(p r1)"
  ${EndIf}
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; What %ProgramData%\HardwareCockpit\state\restore.json says of the boot it was
; written in, against this boot (ADR-0237, condition 3), on the stack:
;
; - "none" where there is no such file: the service's clean stop removes it,
;   so nothing it took over was left driven;
; - "other" where its boot_counter differs from the system's BootId: the
;   machine has restarted since, and the firmware has set its registers again
;   (ADR-0058, `Driver::start` in crates/hwcockpitd/src/restore.rs);
; - "this" where the two are the same;
; - "unknown" where it cannot be told: the file is there but cannot be read,
;   its one boot_counter is no DWORD, or the machine has no BootId. The
;   service falls back on the clock there; this does not, since the clock's
;   tolerance can split one boot in two (ADR-0058), and a mistake here strands
;   a fan rather than keeping a file. A restart changes none of these, which
;   is why un.RemoveService then names no restart.
;
; A file with no boot_counter, or with more than one, names no boot this can
; read - a damaged file, or one of a machine that had no BootId when it was
; written. It is judged as the service judges a damaged file (ADR-0239): by
; its last write time against the start of this boot, the wall clock less
; the time since the boot (`before_boot` in crates/hwcockpitd/src/restore.rs,
; `hwcockpit_platform::boot_started`). Last written more than
; HWCOCKPIT_BEFORE_BOOT_MARGIN before the boot began, no run of this boot
; wrote it, and the restart took back whatever it names: "other". Written
; later, or within the margin: "this", the side the doubt falls on in the
; service as well. Where the write time cannot be read: "unknown".
;
; The service reads both numbers the same way: BootId as a DWORD under the key
; `BOOT_COUNTER_KEY` in crates/hwcockpit-platform/src/lib.rs, and boot_counter
; from the indented JSON `Store::save` writes, where it stands on a line of
; its own (both held by tests: the one in installer_script.rs and
; `the_uninstaller_finds_the_boot_counter_on_a_line_of_its_own` in
; restore.rs). The folder is the one Windows names, as in un.DeleteData.
Function un.StateFileBoot
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  Push $8

  StrCpy $0 "unknown"
  ${If} $APPDATA == ""
    Goto state_done
  ${EndIf}
  StrCpy $1 "$APPDATA\HardwareCockpit\state\restore.json"

  ; Absent, told apart from cannot be looked at: only a file that is not
  ; there (2, ERROR_FILE_NOT_FOUND) or a folder that is not there (3,
  ; ERROR_PATH_NOT_FOUND) is "none". A folder that refuses to be listed is
  ; not a folder without a file.
  System::Call "kernel32::GetFileAttributesW(w r1) i .r2 ?e"
  Pop $3
  ${If} $2 = -1
    ${If} $3 = 2
    ${OrIf} $3 = 3
      StrCpy $0 "none"
    ${EndIf}
    Goto state_done
  ${EndIf}

  ClearErrors
  FileOpen $2 $1 r
  ${If} ${Errors}
    Goto state_done
  ${EndIf}
  ; How many lines name the counter, and what follows the name on the last.
  StrCpy $4 0
  StrCpy $5 ""
  state_line:
    ClearErrors
    FileRead $2 $3
    ${If} ${Errors}
      Goto state_read
    ${EndIf}
    Push $3
    Call un.Trim
    Pop $3
    ; The name with its quotes and colon, fifteen characters, as written.
    StrCpy $6 $3 15
    StrCmpS $6 '"boot_counter":' 0 state_line
    IntOp $4 $4 + 1
    StrCpy $5 $3 "" 15
    Goto state_line
  state_read:
  FileClose $2
  ${If} $4 <> 1
    Goto state_damaged
  ${EndIf}

  ; The number, without the comma that follows it.
  Push $5
  Call un.Trim
  Pop $5
  StrCpy $6 $5 1 -1
  ${If} $6 == ","
    StrCpy $5 $5 -1
    Push $5
    Call un.Trim
    Pop $5
  ${EndIf}
  ; Digits only, no leading nought - NSIS would read one as octal -, and
  ; within a DWORD, built digit by digit so that nothing above 4294967295
  ; can wrap round into a number that matches. A counter that is no such
  ; number is a damaged file, judged by its write time as the service
  ; judges it (ADR-0239, decided on 2026-11-12).
  StrLen $7 $5
  ${If} $7 = 0
  ${OrIf} $7 > 10
    Goto state_damaged
  ${EndIf}
  StrCpy $6 $5 1
  ${If} $6 == "0"
  ${AndIf} $7 > 1
    Goto state_damaged
  ${EndIf}
  StrCpy $3 0
  StrCpy $8 0
  state_digit:
    ${If} $8 < $7
      StrCpy $6 $5 1 $8
      ; A digit reads back as itself; anything else reads as 0.
      IntOp $1 $6 + 0
      ${IfNot} $1 S== $6
        Goto state_damaged
      ${EndIf}
      ${If} $3 U> 429496729
        Goto state_damaged
      ${EndIf}
      ${If} $3 = 429496729
      ${AndIf} $1 > 5
        Goto state_damaged
      ${EndIf}
      IntOp $3 $3 * 10
      IntOp $3 $3 + $1
      IntOp $8 $8 + 1
      Goto state_digit
    ${EndIf}

  ClearErrors
  ReadRegDWORD $6 HKLM "SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management\PrefetchParameters" "BootId"
  ${If} ${Errors}
    Goto state_done
  ${EndIf}
  ; Without sign: both are DWORDs, which NSIS holds as signed numbers.
  IntCmpU $3 $6 state_same state_other state_other
  state_same:
    StrCpy $0 "this"
    Goto state_done
  state_other:
    StrCpy $0 "other"
    Goto state_done

  ; No counter, more than one, or one that is no number: judged by the last
  ; write time (ADR-0239).
  ; WIN32_FILE_ATTRIBUTE_DATA as nine DWORDs - the attributes, the three
  ; times as low and high halves, the size -, the last write time the sixth
  ; and seventh. Read as DWORDs, so that nothing hangs on how a 64-bit member
  ; would be aligned. 0 is GetFileExInfoStandard.
  state_damaged:
  ; The path again: the digits above borrow $1.
  StrCpy $1 "$APPDATA\HardwareCockpit\state\restore.json"
  System::Call "*(i, i, i, i, i, i, i, i, i) p .r2"
  System::Call "kernel32::GetFileAttributesExW(w r1, i 0, p r2) i .r3"
  ${If} $3 = 0
    System::Free $2
    Goto state_done
  ${EndIf}
  System::Call "*$2(i, i, i, i, i, i .r4, i .r5)"
  System::Free $2
  ; The two halves as one number, in FILETIME's hundreds of nanoseconds since
  ; 1601: the low half without sign, which NSIS holds as a signed number.
  ${If} $4 < 0
    System::Int64Op $4 + 4294967296
    Pop $4
  ${EndIf}
  System::Int64Op $5 << 32
  Pop $5
  System::Int64Op $5 + $4
  Pop $4
  ; The start of this boot in the same units: now, less the milliseconds
  ; since the boot - as the service reckons it, the wall clock less
  ; GetTickCount64 (`system_uptime` in crates/hwcockpit-platform/src/lib.rs).
  System::Call "kernel32::GetSystemTimeAsFileTime(*l .r5)"
  System::Call "kernel32::GetTickCount64() l .r6"
  System::Int64Op $6 * 10000
  Pop $6
  System::Int64Op $5 - $6
  Pop $5
  ; Before the boot by more than the margin, or else of this boot.
  System::Int64Op $4 + ${HWCOCKPIT_BEFORE_BOOT_MARGIN}
  Pop $4
  System::Int64Op $4 < $5
  Pop $6
  ${If} $6 = 1
    StrCpy $0 "other"
  ${Else}
    StrCpy $0 "this"
  ${EndIf}

  state_done:
  Pop $8
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Before the files go, not after: --uninstall stops the service, which hands
; every fan back to the firmware, and then deregisters it. Without its own
; program there is nothing left that could do either - except deregistering,
; where the machine has restarted since (ADR-0237, which replaces that part of
; ADR-0040).
Function un.RemoveService
  ; Without its program, nsExec answers "error" rather than a number, and that
  ; used to stop every uninstallation, restart or not.
  ${IfNot} ${FileExists} "$INSTDIR\hwcockpit-service.exe"
    ; Whether the service control manager still knows the service: its key
    ; under Services is what registering it writes, and what deregistering
    ; it removes.
    ClearErrors
    ReadRegDWORD $R0 HKLM "SYSTEM\CurrentControlSet\Services\${HWCOCKPIT_SERVICE}" "Type"
    ${If} ${Errors}
      ; Neither the program nor the service: nothing runs that could be
      ; driving a fan, and nothing is left to stop or to deregister. The
      ; files and the entry go. The data folder does not, box or not: what
      ; would have checked that it is the service's own (ADR-0222) is the
      ; program that is missing.
      DetailPrint "$(serviceAlreadyGone)"
      StrCpy $DataUnsafe 2
      Return
    ${EndIf}
    ; Registered, but its program is gone. Nothing is left that could hand
    ; back what the service left driven, or deregister it as --uninstall
    ; does - so it is deregistered here, but only where nothing it took over
    ; can still be driven (ADR-0237): the service control manager says it is
    ; stopped - a program renamed while the service runs is missing from this
    ; folder and still driving - and no state file of this boot is left.
    ; Once the machine has restarted, the firmware has set its registers
    ; again, and the registration drives nothing. Within the boot the service
    ; last ran in, only its program can hand back what the file names, and
    ; the uninstaller stops, naming both ways out. Where the state file's boot
    ; cannot be told - no BootId, a file that cannot be read or judged - a
    ; restart tells it no better, and only putting the program back is named.
    Call un.ServiceStopped
    Pop $R1
    Call un.StateFileBoot
    Pop $R2
    ${If} $R1 != 1
    ${OrIf} $R2 == "this"
    ${OrIf} $R2 == "unknown"
      ${If} $R2 == "unknown"
        MessageBox MB_ICONSTOP "$(serviceProgramMissingReinstall)" /SD IDOK
      ${Else}
        MessageBox MB_ICONSTOP "$(serviceProgramMissing)" /SD IDOK
      ${EndIf}
      Abort
    ${EndIf}

    ; From System32, not from wherever the path leads. A 32-bit process is
    ; handed SysWOW64's sc.exe there, which talks to the same service control
    ; manager. 1072, ERROR_SERVICE_MARKED_FOR_DELETE: Windows removes it once
    ; the last handle closes, which is removal enough. Anything else stops as
    ; a refused --uninstall does.
    DetailPrint "$(removingService)"
    nsExec::ExecToLog '"$SYSDIR\sc.exe" delete ${HWCOCKPIT_SERVICE}'
    Pop $0
    ${IfNot} $0 == 0
    ${AndIfNot} $0 == 1072
      MessageBox MB_ICONSTOP "$(removeFailed)" /SD IDOK
      Abort
    ${EndIf}
    ; The event source --install registered, as --uninstall removes it
    ; (`unregister_source` in crates/hwcockpit-platform/src/eventlog.rs).
    DeleteRegKey HKLM "SYSTEM\CurrentControlSet\Services\EventLog\Application\${HWCOCKPIT_SERVICE}"
    ; The data folder stays, box or not, as for a service already gone: what
    ; would have checked that it is the service's own is the missing program.
    ; The message says so, so un.DeleteData says nothing more.
    MessageBox MB_ICONINFORMATION "$(serviceDeregistered)" /SD IDOK
    StrCpy $DataUnsafe 3
    Return
  ${EndIf}

  DetailPrint "$(removingService)"
  nsExec::ExecToLog '"$INSTDIR\hwcockpit-service.exe" --uninstall --utf16'
  Pop $0

  ${If} $0 == ${EXIT_REMOVED_DATA_UNSAFE}
    ; Removed, every fan with its firmware, but the data directory belongs
    ; to another account or is held by one. It may hold a junction, and
    ; RMDir /r follows a junction (measured, ADR-0222): un.DeleteData leaves
    ; it alone.
    StrCpy $DataUnsafe 1
  ${ElseIf} $0 == ${EXIT_DATA_DIRECTORY_UNSAFE}
    ; The saved state could not be checked, in a folder another account
    ; holds: nothing was handed back, and whether anything is driven is not
    ; known. The service stays, as with code 4 - but the reason is the
    ; folder, and a restart clears the handle that holds it.
    MessageBox MB_ICONSTOP "$(dataDirectoryHeld)" /SD IDOK
    Abort
  ${ElseIf} $0 == ${EXIT_RESTORE_INCOMPLETE}
    ; Some fan is still being driven at whatever the service left it at, and
    ; this service is the only thing that can undo that. Removing it now
    ; would strand the fan in manual mode.
    MessageBox MB_ICONSTOP "$(restoreIncomplete)" /SD IDOK
    Abort
  ${ElseIf} $0 == ${EXIT_ALREADY_RUNNING}
    ; Another run of the service holds the hardware - one started with
    ; --console, say - and --uninstall waited for it in vain: it handed
    ; nothing back and removed nothing, and that run still drives the fans
    ; and writes the data folder (ADR-0248, decided on 2026-11-15). What
    ; helps is to end that run, which a restart would only do by the way.
    MessageBox MB_ICONSTOP "$(serviceHeld)" /SD IDOK
    Abort
  ${ElseIf} $0 != ${EXIT_OK}
    ; Every other code, not just 4: among them 1 (the state store was
    ; unreachable, or the backends would not come together) and 7 (the service
    ; control manager refused to stop it, so it may still be regulating) -
    ; exactly the ones where a takeover can still be standing.
    ;
    ; Stopping costs nobody their uninstall. A restart puts the registers back
    ; under the firmware by itself, so "restart and try again" always works,
    ; and this needs no way to force it through.
    MessageBox MB_ICONSTOP "$(removeFailed)" /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

; HardwareCockpit's data, where the box was ticked (ADR-0195): the service's
; configuration, curves, history and logs, and the window's preferences and
; logs of the user this runs as. Other accounts' folders stay.
;
; Here and not before: the files are gone, so --uninstall has run, handed
; every fan back and deregistered the service, and nothing holds a file in
; these folders open. Where --uninstall could not hand everything back, the
; uninstall stopped before this point and nothing is deleted. An update never
; runs the uninstaller, so it never comes here.
Function un.DeleteData
  ${If} $DeleteData != 1
    Return
  ${EndIf}
  ${If} $DataUnsafe == 1
    ; Not the service's own (ADR-0222): left as it is, and said.
    MessageBox MB_ICONINFORMATION "$(dataKept)" /SD IDOK
  ${ElseIf} $DataUnsafe == 2
    ; Not checked by anything, the service's program being gone: left as it
    ; is for the same reason, and said with that reason.
    MessageBox MB_ICONINFORMATION "$(dataUnchecked)" /SD IDOK
  ${ElseIf} $DataUnsafe == 3
    ; Left for the same reason, where the uninstaller deregistered the
    ; service itself - and already said, in serviceDeregistered (ADR-0237).
  ${Else}
    ; The folder as Windows names it, not as the environment does: this runs
    ; elevated, and the environment is whoever started the uninstaller's to set -
    ; a PROGRAMDATA of their choosing would aim the recursive delete anywhere.
    ; Under SetShellVarContext all, which the section set, $APPDATA is the common
    ; application data folder, asked of the shell (NSIS help, 4.2.3: "depends on
    ; the SetShellVarContext setting"); it came out as C:\ProgramData with
    ; PROGRAMDATA set to another folder (tried on 2026-11-11). Empty where the
    ; shell would not say, and then nothing is deleted rather than
    ; \HardwareCockpit on the drive.
    ;
    ; With everything in it, by no list of names: a `sensors` folder an
    ; earlier build made for its file sensors (ADR-0224) goes as well. Users
    ; could add files there but no folder, so it holds no junction; and the
    ; administrators' full access to the folder takes in deleting what
    ; another account put in it (`Readers::Writers` in
    ; crates/hwcockpit-platform/src/folder.rs, removed with ADR-0224).
    ${IfNot} $APPDATA == ""
      RMDir /r "$APPDATA\HardwareCockpit"
    ${EndIf}
  ${EndIf}
  Call un.DeleteOwnFolders
FunctionEnd

; What a path is, without following it: "none", "link" (a junction or a
; symbolic link, FILE_ATTRIBUTE_REPARSE_POINT), "folder" or "other". The
; path in $1, the answer in $2; $3 is used.
Function un.KindOf
  System::Call "kernel32::GetFileAttributesW(w r1) i .r2"
  ${If} $2 = -1
    StrCpy $2 "none"
    Return
  ${EndIf}
  IntOp $3 $2 & 0x400
  ${If} $3 <> 0
    StrCpy $2 "link"
    Return
  ${EndIf}
  IntOp $3 $2 & 0x10
  ${If} $3 <> 0
    StrCpy $2 "folder"
  ${Else}
    StrCpy $2 "other"
  ${EndIf}
FunctionEnd

; The window's preferences and the logs of the user who uninstalls (ADR-0195),
; deleted by name and never by `RMDir /r`. The folders lie in that user's
; profile, which a program of theirs may change without elevation, and `RMDir
; /r` follows a junction inside - measured on 2026-11-11 - with the
; uninstaller's administrator rights. So a folder that is a link is left alone,
; only the files the window and the command line write are deleted - `Delete`
; takes a file, or a link as the link it is -, and a folder goes only once it is
; empty. What else somebody put there stays, and with it the folder.
Function un.DeleteOwnFolders
  Push $1
  Push $2
  Push $3
  SetShellVarContext current
  StrCpy $1 "$APPDATA\HardwareCockpit"
  Call un.KindOf
  ${If} $2 == "folder"
    Delete "$APPDATA\HardwareCockpit\ui.json"
    Delete "$APPDATA\HardwareCockpit\ui.json.new"
    Delete "$APPDATA\HardwareCockpit\ui.json.broken-*"
    RMDir "$APPDATA\HardwareCockpit"
  ${EndIf}
  StrCpy $1 "$LOCALAPPDATA\HardwareCockpit"
  Call un.KindOf
  ${If} $2 == "folder"
    StrCpy $1 "$LOCALAPPDATA\HardwareCockpit\logs"
    Call un.KindOf
    ${If} $2 == "folder"
      Delete "$LOCALAPPDATA\HardwareCockpit\logs\*.log"
      Delete "$LOCALAPPDATA\HardwareCockpit\logs\ui.panicked"
      Delete "$LOCALAPPDATA\HardwareCockpit\logs\ui.undrawn"
      RMDir "$LOCALAPPDATA\HardwareCockpit\logs"
    ${EndIf}
    RMDir "$LOCALAPPDATA\HardwareCockpit"
  ${EndIf}
  SetShellVarContext all
  Pop $3
  Pop $2
  Pop $1
FunctionEnd

; The command PawnIO's entry under "Apps" names for removing it, on the stack:
; QuietUninstallString where the entry names one - the person chose on the
; confirm page already -, else UninstallString, else nothing, and then there is
; no PawnIO to remove from here (ADR-0267). As PawnIO wrote it: a quoted path
; with its arguments, for PawnIO 2.2.0 `"%ProgramFiles%\PawnIO\uninstall.exe"
; -uninstall -silent` (read on 2026-11-16).
Function un.DriverRemover
  Push $0
  ReadRegStr $0 HKLM "${HWCOCKPIT_PAWNIO_KEY}" "QuietUninstallString"
  ${If} $0 == ""
    ReadRegStr $0 HKLM "${HWCOCKPIT_PAWNIO_KEY}" "UninstallString"
  ${EndIf}
  Exch $0
FunctionEnd

; PawnIO, removed where the box on the confirm page was ticked (ADR-0267): by its
; own uninstaller, run as its entry under "Apps" names it and waited for -
; HardwareCockpit deletes no file of the driver itself. Never on a silent
; uninstallation, which shows no box; there, and where the box was not shown or not
; ticked, PawnIO stays, and that is said.
;
; Where its uninstaller cannot be started or ends with anything but 0 or 3010,
; the uninstallation goes on and says so, and the driver stays as it would have
; without the box. 3010, ERROR_SUCCESS_REBOOT_REQUIRED, is no failure: removed,
; and gone once the machine has restarted. The number is compared as text, as in
; InstallDriver.
Function un.RemoveDriver
  ${If} $DriverTicked != 1
  ${OrIf} ${Silent}
    Call un.SayDriverStays
    Return
  ${EndIf}
  Call un.DriverRemover
  Pop $R3
  ${If} $R3 == ""
    ; Its entry no longer names an uninstaller: nothing to run, and said as
    ; where the box was never shown.
    Call un.SayDriverStays
    Return
  ${EndIf}
  ; For the messages.
  ReadRegStr $R2 HKLM "${HWCOCKPIT_PAWNIO_KEY}" "DisplayVersion"
  DetailPrint "$(driverRemoving)"
  ClearErrors
  ExecWait $R3 $R5
  ${If} ${Errors}
    MessageBox MB_ICONEXCLAMATION "$(driverRemoverNotStarted)" /SD IDOK
  ${ElseIf} $R5 == 0
    DetailPrint "$(driverRemoved)"
  ${ElseIf} $R5 == 3010
    MessageBox MB_ICONINFORMATION "$(driverRemovedRestart)" /SD IDOK
  ${Else}
    MessageBox MB_ICONEXCLAMATION "$(driverNotRemoved)" /SD IDOK
  ${EndIf}
FunctionEnd

; PawnIO stays, and that is said rather than left to be discovered. Other
; programs may use the same driver, and taking it along would break software
; HardwareCockpit never installed (ADR-0013). A kernel driver left behind in silence
; is the kind of surprise this program must not hand anybody. Said wherever
; un.RemoveDriver does not remove it: the box not shown - a PawnIO this
; installer did not bring -, shown and not ticked, or a silent
; uninstallation (ADR-0267).
Function un.SayDriverStays
  ReadRegStr $R2 HKLM "${HWCOCKPIT_PAWNIO_KEY}" "DisplayVersion"
  ${IfNot} $R2 == ""
    MessageBox MB_ICONINFORMATION "$(driverStays)" /SD IDOK
  ${EndIf}
FunctionEnd
