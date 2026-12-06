; SPDX-License-Identifier: MPL-2.0
;
; This Source Code Form is subject to the terms of the Mozilla Public
; License, v. 2.0. If a copy of the MPL was not distributed with this
; file, You can obtain one at https://mozilla.org/MPL/2.0/.

; The name Windows shows HardwareCockpit's notifications under (ADR-0219), and the
; class it creates for a press on one in the notification centre (ADR-0245).
;
; A notification goes out under an AppUserModelID, and Windows shows it only
; where a shortcut in the start menu carries that name
; (crates/hwcockpit-platform/src/desktop/toast.rs, "Under which name"). The
; window sends its notifications as hwcockpit.ui (APP_ID in
; crates/hwcockpit-ui/src/notify.rs), so the start menu's shortcut has to
; carry exactly that - a test holds the two together
; (crates/hwcockpit-ui/src/installer_script.rs).
;
; A press on a notification in the notification centre reaches the program
; only through a COM class the same shortcut names, as
; System.AppUserModel.ToastActivatorCLSID (Microsoft, "Respond to toast
; activations"; crates/hwcockpit-platform/src/desktop/activator.rs). The
; class's identifier is CLSID_TEXT there, held to HWCOCKPIT_TOAST_ACTIVATOR
; below by the same test file; installer.nsi registers the class under it
; (RegisterActivator).
;
; NSIS's CreateShortcut writes neither property, so both are set afterwards
; through the link's own property store, the way the Windows documentation
; describes it: the shell's link object loads the file (IPersistFile::Load),
; the name goes in as text and the class as a CLSID through IPropertyStore
; (SetValue twice, Commit), and the link is saved over itself
; (IPersistFile::Save). The calls go through the System plugin, which ships
; with NSIS; nothing here needs a plug-in of anybody else's.
;
; Included by installer.nsi, and by shortcut-probe.nsi, which
; scripts/build-installer.ps1 runs on every build to read the name back from
; a link this same code wrote.

!include LogicLib.nsh

; The window's identifier (`APP_ID` in crates/hwcockpit-ui/src/notify.rs).
!define HWCOCKPIT_APP_ID "hwcockpit.ui"

; The class a press in the notification centre reaches (`CLSID_TEXT` in
; crates/hwcockpit-platform/src/desktop/activator.rs).
!define HWCOCKPIT_TOAST_ACTIVATOR "{3D93351D-EF8C-45A1-8386-88EF776E5552}"

; The identifiers of the calls below, from the Windows SDK: the shell's link
; object (CLSID_ShellLink, IID_IShellLinkW in shobjidl_core.h), the file it is
; loaded from and saved to (IID_IPersistFile, objidl.h), its properties
; (IID_IPropertyStore, propsys.h) and the two properties themselves
; (PKEY_AppUserModel_ID and PKEY_AppUserModel_ToastActivatorCLSID in
; propkey.h: this format identifier, properties 5 and 26).
!define HWCOCKPIT_CLSID_SHELLLINK "{00021401-0000-0000-C000-000000000046}"
!define HWCOCKPIT_IID_SHELLLINK "{000214F9-0000-0000-C000-000000000046}"
!define HWCOCKPIT_IID_PERSISTFILE "{0000010B-0000-0000-C000-000000000046}"
!define HWCOCKPIT_IID_PROPERTYSTORE "{886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99}"
!define HWCOCKPIT_PKEY_APPUSERMODEL "{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}"
!define HWCOCKPIT_PID_APPUSERMODEL_ID 5
!define HWCOCKPIT_PID_TOAST_ACTIVATOR 26

; CLSCTX_INPROC_SERVER, STGM_READWRITE, VT_LPWSTR - a property that is a
; pointer to wide text - and VT_CLSID - one that is a pointer to a CLSID.
!define HWCOCKPIT_CLSCTX_INPROC_SERVER 1
!define HWCOCKPIT_STGM_READWRITE 2
!define HWCOCKPIT_VT_LPWSTR 31
!define HWCOCKPIT_VT_CLSID 72

; Gives the shortcut whose path is on the stack the window's AppUserModelID
; and the class a press in the notification centre reaches - both or
; neither, as the two are committed together.
;
; Leaves 0 on the stack where they took, or the HRESULT of the call that
; failed; the shortcut itself stays as CreateShortcut wrote it either way.
;
; The methods are called by their place in the interface's table: 0 is
; QueryInterface and 2 Release (IUnknown); IPersistFile's Load is 5 and Save
; 6 (after IPersist::GetClassID, 3, and IsDirty, 4); IPropertyStore's SetValue
; is 6 and Commit 7 (after GetCount, GetAt and GetValue).
Function NameShortcut
  Exch $0 ; the link's path
  Push $1 ; the last call's HRESULT
  Push $2 ; IShellLinkW
  Push $3 ; IPersistFile
  Push $4 ; IPropertyStore
  Push $5 ; the PROPERTYKEY of the name
  Push $6 ; its PROPVARIANT
  Push $7 ; the name, as wide text
  Push $8 ; the PROPERTYKEY of the class
  Push $9 ; the class's identifier, as a CLSID
  Push $R0 ; its PROPVARIANT

  StrCpy $2 0
  StrCpy $3 0
  StrCpy $4 0

  System::Call "ole32::CoCreateInstance(g '${HWCOCKPIT_CLSID_SHELLLINK}', p 0, i ${HWCOCKPIT_CLSCTX_INPROC_SERVER}, g '${HWCOCKPIT_IID_SHELLLINK}', *p .r2) i .r1"
  ${If} $1 = 0
    System::Call "$2->0(g '${HWCOCKPIT_IID_PERSISTFILE}', *p .r3) i .r1"
  ${EndIf}
  ${If} $1 = 0
    System::Call "$3->5(w r0, i ${HWCOCKPIT_STGM_READWRITE}) i .r1"
  ${EndIf}
  ${If} $1 = 0
    System::Call "$2->0(g '${HWCOCKPIT_IID_PROPERTYSTORE}', *p .r4) i .r1"
  ${EndIf}
  ${If} $1 = 0
    ; PROPERTYKEY: the format identifier and the property's number.
    System::Call "*(g '${HWCOCKPIT_PKEY_APPUSERMODEL}', i ${HWCOCKPIT_PID_APPUSERMODEL_ID}) p .r5"
    ; The text the PROPVARIANT points at, and the PROPVARIANT: its type in
    ; the first two bytes, three reserved words, then the pointer. Sized for
    ; the larger, 64-bit layout; the rest stays nought.
    System::Call "*(&w64 '${HWCOCKPIT_APP_ID}') p .r7"
    System::Call "*(&i2 ${HWCOCKPIT_VT_LPWSTR}, &i2 0, &i2 0, &i2 0, p r7, p 0, p 0) p .r6"
    ; The class: its PROPERTYKEY, the CLSID itself, and a PROPVARIANT of
    ; type VT_CLSID whose pointer is the CLSID's address, laid out as above.
    System::Call "*(g '${HWCOCKPIT_PKEY_APPUSERMODEL}', i ${HWCOCKPIT_PID_TOAST_ACTIVATOR}) p .r8"
    System::Call "*(g '${HWCOCKPIT_TOAST_ACTIVATOR}') p .r9"
    System::Call "*(&i2 ${HWCOCKPIT_VT_CLSID}, &i2 0, &i2 0, &i2 0, p r9, p 0, p 0) p .R0"
    System::Call "$4->6(p r5, p r6) i .r1"
    ${If} $1 = 0
      System::Call "$4->6(p r8, p R0) i .r1"
    ${EndIf}
    ${If} $1 = 0
      System::Call "$4->7() i .r1"
    ${EndIf}
    ${If} $1 = 0
      ; Saved to the file it was loaded from (no name), and remembered as
      ; that file (TRUE).
      System::Call "$3->6(p 0, i 1) i .r1"
    ${EndIf}
    System::Free $R0
    System::Free $9
    System::Free $8
    System::Free $6
    System::Free $7
    System::Free $5
  ${EndIf}

  ${If} $4 != 0
    System::Call "$4->2()"
  ${EndIf}
  ${If} $3 != 0
    System::Call "$3->2()"
  ${EndIf}
  ${If} $2 != 0
    System::Call "$2->2()"
  ${EndIf}

  StrCpy $0 $1
  Pop $R0
  Pop $9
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
