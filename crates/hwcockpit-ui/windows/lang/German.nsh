; SPDX-License-Identifier: MPL-2.0
;
; This Source Code Form is subject to the terms of the Mozilla Public
; License, v. 2.0. If a copy of the MPL was not distributed with this
; file, You can obtain one at https://mozilla.org/MPL/2.0/.

; The setup package's own words in German, the default language (NF-012).
; English.nsh holds the same names; installer.nsi says where each is used.
; The pages themselves speak in the words of Modern UI's German language
; file, which ships with NSIS.
;
; $R0, $R2, $R5, $R9 and $0 are filled in where the sentence is said.

LangString needsWindows ${LANG_GERMAN} "HardwareCockpit braucht Windows 10 oder 11 in der 64-Bit-Fassung."
LangString needsAdmin ${LANG_GERMAN} "HardwareCockpit lässt sich nur mit Administratorrechten installieren und entfernen."
LangString folderFixed ${LANG_GERMAN} "HardwareCockpit wird immer nach $R0 installiert.$\n$\nSein Dienst läuft als SYSTEM, und dessen Programm darf in keinem Ordner liegen, den ein gewöhnlicher Benutzer beschreiben kann.$\n$\nDer gewählte Ordner wird nicht verwendet."
LangString programsHeld ${LANG_GERMAN} "HardwareCockpit läuft noch: Das Fenster oder sein Symbol im Infobereich hält die Programmdatei fest.$\n$\nHardwareCockpit mit Rechtsklick auf das Symbol neben der Uhr › „Beenden“ schließen – auf jedem Konto, das gerade angemeldet ist – und dann „Wiederholen“ wählen."
LangString olderVersion ${LANG_GERMAN} "Installiert ist HardwareCockpit $R2, dieses Paket enthält die ältere Version ${VERSION}.$\n$\nEine ältere Version kann Einstellungen, die eine neuere gespeichert hat, unter Umständen nicht lesen und läuft dann mit ihren Voreinstellungen.$\n$\nEine ältere Version installieren?"
LangString serviceStopping ${LANG_GERMAN} "Laufender HardwareCockpit-Dienst wird beendet ..."
LangString updateNotMoved ${LANG_GERMAN} "HardwareCockpit wurde nicht aktualisiert: $R0 ließ sich nicht beiseitelegen, und ohne das könnte die installierte Version nicht zurückkehren, falls das Einrichten des neuen Dienstes fehlschlägt. Ein Virenscanner, der die Datei festhält, ist der häufigste Grund.$\n$\nEs wurde nichts verändert; die installierte Version bleibt, wie sie war.$R9$\n$\nDie Installation später noch einmal starten."
LangString serviceStartingAgain ${LANG_GERMAN} "HardwareCockpit-Dienst wird wieder gestartet ..."
LangString serviceNotStartedAgain ${LANG_GERMAN} "Der Dienst ließ sich allerdings nicht wieder starten. Bis er läuft, folgen alle Lüfter ihrer Firmware; mit dem nächsten Neustart des Rechners startet er wieder."
LangString previousRestoring ${LANG_GERMAN} "Die vorige Version wird zurückgelegt ..."
LangString updateRolledBack ${LANG_GERMAN} "Die Aktualisierung ist fehlgeschlagen – die vorige Version läuft wieder.$\n$\n$R9"
LangString updateRollbackFailed ${LANG_GERMAN} "Die Aktualisierung ist fehlgeschlagen, und die vorige Version ließ sich nicht wieder in Gang setzen. Bis HardwareCockpit wieder läuft, folgen alle Lüfter ihrer Firmware.$\n$\n$R9$\n$\nWas geschah, steht in der Liste der Schritte. Danach HardwareCockpit noch einmal installieren."
LangString serviceStuck ${LANG_GERMAN} "Der laufende HardwareCockpit-Dienst ließ sich nicht beenden. Seine Programmdatei kann deshalb nicht ersetzt werden.$\n$\nDen Rechner neu starten und die Installation wiederholen."
LangString driverPresent ${LANG_GERMAN} "PawnIO $R2 ist bereits installiert."
LangString driverInstalling ${LANG_GERMAN} "PawnIO wird installiert ..."
LangString driverInstalled ${LANG_GERMAN} "PawnIO ${HWCOCKPIT_PAWNIO_VERSION} installiert."
LangString driverRestart ${LANG_GERMAN} "PawnIO wurde installiert und braucht einen Neustart des Rechners.$\n$\nBis dahin liest HardwareCockpit nur und steuert keine Lüfter."
LangString driverFailed ${LANG_GERMAN} "Der Treiber PawnIO ließ sich nicht installieren (Code $R5).$\n$\nHardwareCockpit wird eingerichtet und liest, steuert aber keine Mainboard-Lüfter. Die Installation lässt sich später im Fenster nachholen."
LangString serviceSetting ${LANG_GERMAN} "HardwareCockpit-Dienst wird eingerichtet ..."
LangString serviceRuns ${LANG_GERMAN} "Der Dienst läuft."
LangString serviceNotRunning ${LANG_GERMAN} "HardwareCockpit ist eingerichtet, der Dienst ist aber nicht gestartet.$\n$\nWarum, steht in seinem Protokoll unter %ProgramData%\HardwareCockpit\logs."
LangString serviceHeldInstalled ${LANG_GERMAN} "HardwareCockpit ist eingerichtet, der Dienst hat sich aber gleich wieder beendet: Ein anderer Lauf des HardwareCockpit-Dienstes steuert die Lüfter schon, etwa einer mit --console in einem Konsolenfenster.$\n$\nDen anderen Lauf beenden und dann den Dienst starten – im Fenster mit „Dienst starten“ oder mit dem nächsten Neustart des Rechners."
LangString serviceNoRights ${LANG_GERMAN} "Für das Einrichten des Dienstes fehlen die Administratorrechte."
LangString serviceNoPlace ${LANG_GERMAN} "Die Programme ließen sich nicht ablegen. Ein Virenscanner, der eine Datei festhält, oder ein voller Datenträger sind die häufigsten Gründe."
LangString serviceRefused ${LANG_GERMAN} "Die Dienststeuerung von Windows hat den Dienst abgelehnt."
LangString serviceFolderUnsafe ${LANG_GERMAN} "Der Programmordner von HardwareCockpit kann auch von anderen Konten als den Administratoren geändert werden. Von dort wird kein Dienst eingerichtet, der mit den Rechten des Systems läuft. Ein Administrator muss die Rechte des Ordners richten; danach die Installation wiederholen."
LangString serviceFailed ${LANG_GERMAN} "Der Dienst ließ sich nicht einrichten (Code $0)."
LangString shortcutUnnamed ${LANG_GERMAN} "Die Verknüpfung im Startmenü trägt den Namen nicht, unter dem HardwareCockpit benachrichtigt (Fehler $0). Windows zeigt seine Benachrichtigungen deshalb nicht an."
LangString startWindow ${LANG_GERMAN} "HardwareCockpit starten"
LangString removingService ${LANG_GERMAN} "HardwareCockpit-Dienst wird entfernt ..."
LangString restoreIncomplete ${LANG_GERMAN} "Nicht jeder Lüfter ließ sich an die Firmware zurückgeben. HardwareCockpit bleibt deshalb installiert - es ist das Einzige, was sie noch zurückgeben kann.$\n$\nNach einem Neustart des Rechners lässt sich die Deinstallation wiederholen."
LangString removeFailed ${LANG_GERMAN} "Der Dienst ließ sich nicht sauber entfernen (Code $0). HardwareCockpit bleibt deshalb installiert: Solange nicht feststeht, dass jeder Lüfter wieder bei seiner Firmware ist, ist dieses Programm das Einzige, was sie zurückgeben kann.$\n$\nNach einem Neustart des Rechners lässt sich die Deinstallation wiederholen."
LangString dataDirectoryHeld ${LANG_GERMAN} "Der gesicherte Zustand der Lüfter ließ sich nicht prüfen: Den Datenordner %ProgramData%\HardwareCockpit hat ein anderes Konto angelegt, und es hält ihn noch. HardwareCockpit bleibt deshalb installiert.$\n$\nNach einem Neustart des Rechners lässt sich die Deinstallation wiederholen."
LangString serviceHeld ${LANG_GERMAN} "Ein anderer Lauf des HardwareCockpit-Dienstes steuert die Lüfter, etwa einer mit --console in einem Konsolenfenster. Solange er läuft, gibt die Deinstallation nichts zurück und entfernt nichts; HardwareCockpit bleibt deshalb installiert.$\n$\nDen anderen Lauf beenden und die Deinstallation wiederholen."
LangString dataKept ${LANG_GERMAN} "Der Datenordner %ProgramData%\HardwareCockpit wurde nicht gelöscht: Ein anderes Konto hat ihn angelegt oder hält ihn, und darin könnte ein Verweis auf fremde Dateien liegen.$\n$\nNach einem Neustart lässt er sich von Hand entfernen."
LangString serviceAlreadyGone ${LANG_GERMAN} "Der HardwareCockpit-Dienst ist nicht mehr eingerichtet, und sein Programm fehlt – es gibt nichts zu beenden."
LangString serviceProgramMissing ${LANG_GERMAN} "Der HardwareCockpit-Dienst ist noch eingerichtet, aber sein Programm hwcockpit-service.exe fehlt. Dass er seit dem letzten Neustart des Rechners keinen Lüfter übernommen hat, steht nicht fest, und nur sein Programm kann einen solchen an die Firmware zurückgeben; HardwareCockpit bleibt deshalb installiert.$\n$\nEntweder HardwareCockpit noch einmal über diese Installation installieren – das legt das Programm zurück – und danach entfernen, oder den Rechner neu starten und die Deinstallation wiederholen."
LangString serviceProgramMissingReinstall ${LANG_GERMAN} "Der HardwareCockpit-Dienst ist noch eingerichtet, aber sein Programm hwcockpit-service.exe fehlt. Ob er seit dem letzten Neustart des Rechners einen Lüfter übernommen hat, lässt sich nicht feststellen – der gesicherte Zustand ist nicht lesbar, oder Windows zählt seine Starts hier nicht –, und ein Neustart ändert daran nichts. Nur sein Programm kann einen solchen Lüfter an die Firmware zurückgeben; HardwareCockpit bleibt deshalb installiert.$\n$\nHardwareCockpit noch einmal über diese Installation installieren – das legt das Programm zurück – und danach entfernen."
LangString serviceDeregistered ${LANG_GERMAN} "Der HardwareCockpit-Dienst war noch eingerichtet, aber sein Programm fehlte. Seit dem letzten Neustart des Rechners hat er keinen Lüfter übernommen; der Dienst wurde ausgetragen. Der Datenordner %ProgramData%\HardwareCockpit bleibt erhalten."
LangString dataUnchecked ${LANG_GERMAN} "Der Datenordner %ProgramData%\HardwareCockpit wurde nicht gelöscht: Das Programm des Dienstes fehlte, und so konnte nichts prüfen, dass der Ordner HardwareCockpit allein gehört und keinen Verweis auf fremde Dateien enthält.$\n$\nEr lässt sich von Hand entfernen."
LangString driverStays ${LANG_GERMAN} "Der Treiber PawnIO $R2 bleibt installiert.$\n$\nAndere Programme benutzen ihn möglicherweise ebenfalls. Wer ihn loswerden will, entfernt ihn unter „Apps“ als eigenen Eintrag."
LangString deleteData ${LANG_GERMAN} "Auch Einstellungen, Kurven und Protokolle löschen"
LangString driverBox ${LANG_GERMAN} "PawnIO entfernen"
LangString driverShared ${LANG_GERMAN} "HardwareCockpit hat den Treiber PawnIO installiert. Andere Programme benutzen ihn möglicherweise ebenfalls und funktionieren ohne ihn nicht mehr."
LangString driverRemoving ${LANG_GERMAN} "PawnIO wird entfernt ..."
LangString driverRemoved ${LANG_GERMAN} "PawnIO entfernt."
LangString driverRemovedRestart ${LANG_GERMAN} "PawnIO wurde entfernt und ist nach einem Neustart des Rechners ganz verschwunden."
LangString driverNotRemoved ${LANG_GERMAN} "PawnIO ließ sich nicht entfernen (Code $R5). HardwareCockpit wird trotzdem entfernt; der Treiber PawnIO $R2 bleibt installiert.$\n$\nWer ihn loswerden will, entfernt ihn unter „Apps“ als eigenen Eintrag."
LangString driverRemoverNotStarted ${LANG_GERMAN} "Das Deinstallationsprogramm von PawnIO ließ sich nicht starten. HardwareCockpit wird trotzdem entfernt; der Treiber PawnIO $R2 bleibt installiert.$\n$\nWer ihn loswerden will, entfernt ihn unter „Apps“ als eigenen Eintrag."
LangString noticeTitle ${LANG_GERMAN} "Bevor du fortfährst"
LangString noticeLead ${LANG_GERMAN} "Was HardwareCockpit mit der Hardware dieses Rechners tun kann."
LangString noticeOne ${LANG_GERMAN} "HardwareCockpit liest die Hardware dieses Rechners und kann Lüfter und Pumpen steuern. Nach der Installation steuert es nichts: Jeder Lüfter bleibt beim BIOS, bis du ihm eine Kurve zuweist."
LangString noticeTwo ${LANG_GERMAN} "HardwareCockpit ist eine frühe Entwicklungsversion. Viele Chips, Karten und Geräte sind noch nicht auf echter Hardware geprüft; das Fenster kennzeichnet sie als „ungeprüft“. Eine falsche Einstellung oder ein Fehler im Programm kann dazu führen, dass ein Lüfter oder eine Pumpe zu langsam läuft oder stehen bleibt. Bauteile können dadurch zu heiß werden und Schaden nehmen."
LangString noticeThree ${LANG_GERMAN} "HardwareCockpit gibt die Lüfter an das BIOS zurück, wenn es beendet wird, abstürzt oder hängt. Eine Garantie ist das nicht. Behalte die Temperaturen im Blick, solange du eine neue Einstellung ausprobierst."
LangString noticeFour ${LANG_GERMAN} "HardwareCockpit wird unentgeltlich und ohne Gewähr bereitgestellt (Mozilla Public License 2.0, Abschnitte 6 und 7), soweit das Gesetz das zulässt."
LangString noticeBox ${LANG_GERMAN} "Ich habe das gelesen."
