; SPDX-License-Identifier: MPL-2.0
;
; This Source Code Form is subject to the terms of the Mozilla Public
; License, v. 2.0. If a copy of the MPL was not distributed with this
; file, You can obtain one at https://mozilla.org/MPL/2.0/.

; Writes one shortcut with the code the setup package names its own with
; (shortcut.nsh), so that scripts/build-installer.ps1 can read the name and
; the class for a press in the notification centre back from the file
; (ADR-0219, ADR-0245). Never shipped.
;
;   makensis /DOUTFILE=<folder>\shortcut-probe.exe shortcut-probe.nsi
;
; Runs as whoever builds, without elevation and without a window, and writes
; nothing but probe.lnk beside itself, pointing at itself - no class is
; registered for it. Ends with code 0 where the name and the class took, 1
; where they did not.

Unicode true
RequestExecutionLevel user
SilentInstall silent

!ifndef OUTFILE
  !error "OUTFILE is not defined: scripts/build-installer.ps1 passes it."
!endif

Name "HardwareCockpit"
OutFile "${OUTFILE}"

!include "${__FILEDIR__}\shortcut.nsh"

Section
  CreateShortcut "$EXEDIR\probe.lnk" "$EXEPATH"
  Push "$EXEDIR\probe.lnk"
  Call NameShortcut
  Pop $0
  ${If} $0 = 0
    SetErrorLevel 0
  ${Else}
    SetErrorLevel 1
  ${EndIf}
SectionEnd
