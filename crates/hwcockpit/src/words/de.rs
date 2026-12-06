// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! German, the command line's default language (NF-012, ADR-0240): what it
//! prints, with the comments about the wording.
//!
//! Each text says where it comes from. Where it is the window's, word for
//! word, a name in brackets is the method of the window's German catalogue
//! that says it (`crates/hwcockpit-ui/src/words/de.rs`), and the tests at the
//! foot of this file hold it to what that catalogue said on 2026-11-14
//! (`WINDOW_SAID`). Everything is said through [`Words`]; the functions and
//! constants here are reached only by it and by the tests.

use std::fmt::Display;
use std::path::Path;
use std::time::Duration;

use hwcockpit_config::{Config, ExternalKind, FloorChange, LogLevel};
use hwcockpit_ipc::RpcError;
use hwcockpit_ipc::{
    Alarm, DriverInfo, EmergencyInfo, GraphicsInfo, ProcessorInfo, Right, SystemStatus, WindowsInfo,
};
use hwcockpit_platform::scm::StartType;

use super::{
    Deed, Label, Switch, Words, active, chips_of, count, duration, of_a_device, of_the_board,
    unacknowledged, utc_moment,
};
use crate::report::Ended;

/// The German catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct German;

/// Lists the rights of a session.
fn rights(rights: &[Right]) -> String {
    if rights.is_empty() {
        return "keine Rechte".to_owned();
    }
    let named: Vec<&str> = rights
        .iter()
        .map(|right| match right {
            Right::Read => "Lesen",
            Right::Operate => "Bedienen",
            Right::Manage => "Verwalten",
            // A right a newer service grants (ADR-0086).
            Right::Unknown => "unbekanntes Recht",
        })
        .collect();
    named.join(", ")
}

/// Says whether the loop is regulating, and why not when it is not.
///
/// The window's words since 2026-10-12: "regelt" (`regulating`), and for a
/// loop that does not regulate the sentence the status bar has for each code
/// (`holding` there). Every code the service sends is known here: the seven of
/// `holding` in `crates/hwcockpitd/src/control.rs` - `released`, `no_control`,
/// `no_writable_control`, `data_directory_unsafe` (ADR-0221), `unguarded`,
/// `emergency_unarmed`, `nothing_assigned` - and `starting`, which the board
/// carries before the first cycle (`crates/hwcockpitd/src/ipc/board.rs`).
/// Until that day two of them were printed as they came, "nein (no_control)"
/// and "nein (released)", and a loop held for no stated reason was "nein". A
/// code a newer service sends is still printed as it stands.
///
/// What the window does not do is say the emergency on this line; its bar
/// goes on saying "regelt" under the band that says it. Here there is no
/// band, so the line says it first, as it always did: "Notfallregel aktiv"
/// (the window's `RULE` and `RULE_ACTIVE`) and then what the rule does, in
/// the clause of the window's band (`EMERGENCY_WHY`). It says "alle
/// geregelten Lüfter" since 2026-10-12, "alle geregelten Ausgänge" until
/// then: the band took the noun the alarm's title has for the same things
/// that day, as decided, and this line follows the band. "oder
/// sind zurück bei ihrem Gerät" since 2026-10-19, as the band has it: the
/// rule hands an NVIDIA card's cooler back to the card's own automatic, and
/// that counts as an output it moved (ADR-0175).
///
/// **Only during an emergency** - while the rule holds at least one output
/// at 100 % or back with its device, which is what the status's `emergency`
/// says (ADR-0139). Where
/// the rule holds and has nothing to move, this line says what it says on
/// that machine with a cool processor - why nothing is regulated -, and the
/// line "Notfallregel" says the state ([`rule`]). For a day, 2026-10-12, it
/// read "Notfallregel aktiv - HardwareCockpit regelt keinen Ausgang, die Lüfter
/// regelt das BIOS" there (ADR-0138).
///
/// The bare "regelt" and not the bar's "regelt 3 von 5": that count is
/// taken from a frame, and the status asks for none.
fn regulating(status: &SystemStatus) -> String {
    // The rule drives what the profile regulates, nothing else (ADR-0028),
    // and it is an emergency only where it drives something (ADR-0139).
    if status.emergency {
        return "Notfallregel aktiv – alle geregelten Lüfter laufen auf 100 % oder sind zurück bei ihrem Gerät".to_owned();
    }
    if status.regulating {
        return "regelt".to_owned();
    }
    match status.holding.as_deref() {
        None => "angehalten",
        Some("starting") => "startet",
        Some("no_writable_control") => "nur Messwerte – kein Ausgang freigegeben",
        Some("no_control") => "nur Messwerte – diese Maschine meldet keinen Ausgang",
        Some("nothing_assigned") => "nur Messwerte – keinem Ausgang ist eine Kurve zugeordnet",
        Some("emergency_unarmed") => "nur Messwerte – die Notfallregel hat keine Quelle",
        Some("unguarded") => "nur Messwerte – eine Schutzfunktion des Dienstes fehlt",
        Some("data_directory_unsafe") => "nur Messwerte – der Datenordner ist nicht abgesichert",
        // The window's words for the two holds of ADR-0223.
        Some("state_unreadable") => "nur Messwerte – der gespeicherte Hardwarezustand ist unlesbar",
        Some("emergency_source_lost") => {
            "ans BIOS zurückgegeben – die Notfallregel hat keinen Messwert"
        }
        // A decision somebody made, not a shortcoming (ADR-0037).
        Some("released") => "ans BIOS übergeben",
        Some(other) => other,
    }
    .to_owned()
}

/// Said on the line "Nicht steuerbar": the outputs given up on after their
/// writes kept failing, what became of them and the way out (ADR-0223).
fn undriveable(controls: &[String]) -> String {
    format!(
        "{} - die Schreibzugriffe schlugen immer wieder fehl; ans BIOS zurückgegeben oder auf \
         voller Drehzahl, und erst wieder geregelt, wenn zurückgeholt",
        controls.join(", ")
    )
}

/// Said on the line "Alle auf 100 %": every output was run at full on
/// request, without a saved state, in a run whose state file could not be
/// read (`all_full`, ADR-0223) - the window's sentence.
const ALL_FULL: &str =
    "Alle Lüfter laufen mit 100 % – ohne gespeicherten Zustand, bis zum Neustart des Rechners.";

/// Said on the line "Konfiguration" while the service cannot write its
/// configuration (`config_sealed`, ADR-0062): the window's band in one
/// line - its name, then its sentence (`config_sealed`,
/// `config_sealed_why`; `config_too_new`, `config_too_new_why`) - with what
/// a console can do in place of the band's button. Nothing while it can,
/// which is the ordinary case.
///
/// `too_new` is a file of a newer version (ADR-0231): nothing is damaged,
/// and the way back is the copy kept before the change, which
/// `config backups` lists. Any other code reads as `unreadable`, as the
/// protocol asks of a client (`SystemStatus::config_sealed`).
fn config_sealed(status: &SystemStatus) -> Option<String> {
    let code = status.config_sealed.as_deref()?;
    if code == "too_new"
        && let Some(too_new) = &status.config_too_new
    {
        let way = too_new.kept.map_or_else(
            || {
                "Einen Stand vor der Umstellung gibt es nicht – installiere die neuere Version \
                 wieder."
                    .to_owned()
            },
            |kept| {
                format!(
                    "Der Stand vom {} vor der Umstellung liegt unter den gespeicherten Ständen \
                     (hwcockpit config backups). Was seitdem geändert wurde, ist darin nicht \
                     enthalten.",
                    moment(kept)
                )
            },
        );
        return Some(format!(
            "Konfiguration einer neueren Version – Diese Konfiguration stammt von einer neueren \
             HardwareCockpit-Version (Format {}); diese Version kennt Format {}. Beschädigt ist nichts: \
             Die Datei bleibt, wie sie ist, und geregelt wird nichts. {way}",
            too_new.found, too_new.known
        ));
    }
    Some(
        "Konfiguration nicht lesbar – Der Dienst kann config.json nicht lesen und lässt die Datei \
         unverändert liegen – nichts wird überschrieben und nichts geregelt. Gespeicherte Stände \
         nennt hwcockpit config backups; eine reparierte Datei liest hwcockpit config reload neu \
         (beides mit dem Recht „Verwalten“)."
            .to_owned(),
    )
}

/// A moment the service gave in seconds since the Unix epoch, as this
/// machine's clock reads it - the day and the time to the minute, in German
/// order. In UTC, and said so, where the clock cannot be asked.
fn moment(seconds: u64) -> String {
    let ms = seconds.saturating_mul(1000);
    hwcockpit_platform::local_moment(ms).map_or_else(
        || utc_moment(ms),
        |local| {
            format!(
                "{:02}.{:02}.{:04}, {:02}:{:02}",
                local.day, local.month, local.year, local.hour, local.minute
            )
        },
    )
}

/// Said on the line "Bus belegt": which sources another program holds, what
/// HardwareCockpit does about it - nothing forced - and the way out (ADR-0083).
///
/// The window's sentence, word for word (`bus_busy_why`), since 2026-10-12;
/// until then one line a source said "ein anderes Programm hält ihn, HardwareCockpit
/// wartet" and left out what follows from it and what to do. The label stays
/// this program's own: the window's heading for the same thing,
/// "Hardwarezugang belegt", is wider than the column the labels stand in.
fn bus_busy(prefixes: &[String]) -> String {
    format!(
        "Ein anderes Programm hält den Zugang zu {} fest. HardwareCockpit wartet, statt \
         dazwischenzugreifen: Die Messwerte dort fehlen, und die Lüfter daran steuert HardwareCockpit \
         erst wieder an, wenn der Zugang frei wird. Beende das Programm, das ihn gerade belegt.",
        prefixes.join(", ")
    )
}

/// Said on the line "Erst kalibrieren": which outputs wait for their
/// calibration, why, and the way out (ADR-0173). The window's sentence
/// (`calibrate_first_why`) and the command that ends the wait.
fn unchecked(controls: &[String]) -> String {
    format!(
        "{} - {CALIBRATE_FIRST_WHY} (hwcockpit calibrate <Ausgang>)",
        controls.join(", ")
    )
}

/// Said on the line "Wartet": which outputs wait for somebody to agree to the
/// first takeover of their chip, and the command that agrees (ADR-0173).
fn awaiting_consent(controls: &[String]) -> String {
    format!(
        "{} - {CONSENT_WAITING} (hwcockpit consent {})",
        controls.join(", "),
        chips_of(controls).join(" / ")
    )
}

/// Why such an output waits, word for word the window's. "angesteuert"
/// since 2026-11-14, as the window says it: "beschrieben" read as
/// "described" there and here.
const CONSENT_WAITING: &str = "Dieser Chip wird über seinen Embedded Controller angesteuert und \
                               ist auf keinem Gerät geprüft. Bis jemand der Übernahme zustimmt, \
                               behält das Mainboard ihn.";

/// The question of ADR-0173, word for word the window's.
const CONSENT_QUESTION: &str = "Dieser Chip wird über seinen Embedded Controller \
                                           angesteuert und ist auf keinem Gerät geprüft. \
                                           Übernehmen?";

/// What follows from agreeing, word for word the window's.
const CONSENT_GIVEN_WHY: &str = "Seine Ausgänge werden erst kalibriert und dann \
                                            geregelt; „Schreiben nachweisen“ hebt die Marke \
                                            „Chip ungeprüft“ auf diesem Rechner auf.";

/// Said on the line "Wartet" for the outputs nothing can check beforehand -
/// a pump, or one without a speed signal, on a chip no proof has passed on
/// here -, why they wait, and the command that agrees (ADR-0252). Without
/// the reason of each: the line names them all at once, and the window's
/// question says it of the one it asks about.
fn uncheckable(controls: &[String]) -> String {
    format!(
        "{} - Pumpe oder kein Drehzahlsignal an einem Chip, der auf keinem Gerät geprüft ist: \
         Vorher prüfen lässt sich das nicht. Bis jemand der Übernahme zustimmt oder „Schreiben \
         nachweisen“ an einem Lüfterausgang des Chips bestanden ist, behält das Mainboard den \
         Ausgang. (hwcockpit consent <Chip> <Ausgang>)",
        controls.join(", ")
    )
}

/// The question of ADR-0252 as the command line says it before it agrees:
/// both reasons, since it does not know which holds.
const OUTPUT_CONSENT_QUESTION: &str = "Dieser Chip ist auf keinem Gerät geprüft, und dieser \
                                       Ausgang lässt sich vorher nicht prüfen (Pumpe oder kein \
                                       Drehzahlsignal). Übernehmen?";

/// What follows from agreeing to such an output, word for word the window's.
const OUTPUT_CONSENT_GIVEN_WHY: &str = "Danach folgt der Ausgang dem Profil; „Schreiben \
                                        nachweisen“ an einem Lüfterausgang mit Drehzahlsignal \
                                        prüft den Chip auf diesem Rechner.";

/// Why an output waits for its calibration, word for word the window's.
const CALIBRATE_FIRST_WHY: &str = "Bis eine Kalibrierung gezeigt hat, dass der Lüfter dem \
                                   Ausgang folgt, behält das Mainboard ihn.";

/// Said on the line "Erst nachweisen": which outputs of a USB device wait for
/// its proof run, why, and the command that runs it (ADR-0182).
fn unproven(controls: &[String]) -> String {
    format!(
        "{} - {PROVE_FIRST_WHY} (hwcockpit prove <Ausgang>)",
        controls.join(", ")
    )
}

/// Said on the line "Steht still": which temperatures a curve follows stand
/// still, what was seen, and that the curve follows them all the same
/// (ADR-0212).
fn frozen(sources: &[String]) -> String {
    format!(
        "{} - {STILL_WHY}; die Kurve folgt dem Wert weiter",
        sources.join(", ")
    )
}

/// What was seen of such a temperature, word for word the window's mark.
const STILL_WHY: &str = "steht seit 10 min, obwohl die Last schwankte";

/// Why such an output waits, word for word the window's.
const PROVE_FIRST_WHY: &str = "Dieses Gerät wird nach den Angaben einer Vorlage angesteuert und \
                               ist auf keinem Gerät geprüft. Bis „Schreiben nachweisen“ hier \
                               bestanden ist, regelt es diesen Ausgang selbst.";

/// Why nothing but the proof writes to it before then, word for word the
/// window's.
const UNPROVEN_REFUSED: &str = "Dieses Gerät ist auf diesem Rechner noch nicht nachgewiesen. Bis \
                                „Schreiben nachweisen“ bestanden ist, schreibt HardwareCockpit nur für \
                                diesen Nachweis darauf.";

/// Why a graphics card's cooler is neither calibrated nor identified
/// (ADR-0188; `a_card_s` in
/// `crates/hwcockpitd/src/ipc/handlers/calibration.rs`), word for word the
/// window's.
const CARD_REFUSED: &str = "Den Lüfter einer Grafikkarte kalibriert und erkennt HardwareCockpit nicht: \
                            Die Karte regelt ihn selbst, hält ihn über ihrem eigenen Minimum und \
                            kann ihn nicht anhalten.";

/// Said on the line "Chips" where the service has recognised none. "keiner
/// erkannt" until 2026-10-12. Until 2026-10-17 the window's mainboard card
/// said the same; that card went with ADR-0159, and the system state that
/// took its values says nothing where there is no chip, so the sentence is
/// this program's alone now.
const NO_CHIP: &str =
    "Kein unterstützter Chip erkannt – ohne ihn bleiben die Lüfter des Mainboards beim BIOS.";

/// Describes the kernel driver.
fn driver(driver: &DriverInfo) -> String {
    if driver.usable {
        return match &driver.version {
            Some(version) => format!("PawnIO {version}"),
            None => "PawnIO vorhanden".to_owned(),
        };
    }
    match &driver.problem {
        Some(problem) => format!("nicht verfügbar ({problem})"),
        None => "nicht verfügbar".to_owned(),
    }
}

/// The Windows the service runs on (ADR-0210): its name and update, the
/// build, and then the firmware and the two settings a kernel driver depends
/// on - what Windows did not say is left out rather than called off.
fn windows(windows: &WindowsInfo) -> String {
    let update = windows
        .display_version
        .as_deref()
        .map_or_else(String::new, |update| format!(" {update}"));
    let revision = windows
        .revision
        .map_or_else(String::new, |revision| format!(".{revision}"));
    let switch = |on: bool| if on { "an" } else { "aus" };
    let mut parts = vec![format!(
        "{}{update} (Build {}{revision})",
        windows.name, windows.build
    )];
    match windows.firmware.as_str() {
        "uefi" => parts.push("UEFI".to_owned()),
        "bios" => parts.push("BIOS".to_owned()),
        _ => {}
    }
    if let Some(on) = windows.secure_boot {
        parts.push(format!("Secure Boot {}", switch(on)));
    }
    if let Some(on) = windows.memory_integrity {
        parts.push(format!("Speicherintegrität {}", switch(on)));
    }
    parts.join(", ")
}

/// Says whether a chip may be written to.
fn writable(writable: bool) -> &'static str {
    if writable {
        "Schreiben freigegeben"
    } else {
        "nur Lesen"
    }
}

/// Translates a warning code.
///
/// Each begins with the window's sentence for the code (`warning`), since
/// 2026-10-12. Two of them go on, because this program said more than the
/// window does and the more is true: that the rule's source is the
/// processor's temperature, and which safeguards are meant and where the
/// reason is written. A third, the data directory the service could not
/// secure (ADR-0221), goes on with what the window says under it: who made
/// it unsafe, who mends it, and where the entry is.
fn warning(code: &str) -> String {
    match code {
        "driver_unavailable" => {
            "Der Kerneltreiber ist nicht verfügbar – Mainboard-Sensoren fehlen.".to_owned()
        }
        "driver_outdated" => "Der Kerneltreiber ist zu alt – Mainboard-Sensoren fehlen. \
             Erneuern mit:  hwcockpit driver install"
            .to_owned(),
        // There and refused for its signature (ADR-0234): what puts PawnIO's
        // own file back is the same command.
        "driver_untrusted" => "Die Bibliothek des Kerneltreibers trägt keine gültige Signatur \
             – Mainboard-Sensoren fehlen. Neu anlegen mit:  hwcockpit driver install"
            .to_owned(),
        // PawnIO's publisher's, with a certificate this build does not know
        // yet (ADR-0269): what helps is a newer HardwareCockpit, not the command
        // that installs the older PawnIO this one carries.
        "driver_certificate_new" => "PawnIO ist mit einem Zertifikat signiert, das diese Version \
             von HardwareCockpit noch nicht kennt – Mainboard-Sensoren fehlen. Abhilfe: HardwareCockpit \
             aktualisieren."
            .to_owned(),
        // An older library than this build loads (ADR-0269): renewed as an
        // older package is.
        "driver_library_outdated" => "Die Bibliothek des Kerneltreibers ist zu alt – \
             Mainboard-Sensoren fehlen. Erneuern mit:  hwcockpit driver install"
            .to_owned(),
        // There and not loaded for a newer interface: what helps is a
        // newer HardwareCockpit, not the driver this one carries.
        "driver_too_new" => "Der Kerneltreiber ist zu neu – Mainboard-Sensoren fehlen. \
             Abhilfe: HardwareCockpit aktualisieren."
            .to_owned(),
        "no_mainboard_chip" => "Es wurde kein unterstützter Mainboard-Chip erkannt.".to_owned(),
        "emergency_unarmed" => "Die Notfallregel hat keine Quelle – HardwareCockpit übernimmt keinen \
             Lüfter. Die Temperatur des Prozessors ist nicht lesbar."
            .to_owned(),
        "unguarded" => "Eine Schutzfunktion des Dienstes ist nicht angelaufen – HardwareCockpit \
             übernimmt keinen Lüfter. Betroffen ist der Wächter oder die Standby-Meldung, beim \
             Start; der Grund steht im Protokoll des Dienstes."
            .to_owned(),
        // What to do, said here because the window's reason under the
        // warning has no place on this line (ADR-0221).
        "data_directory_unsafe" => "Der Datenordner des Dienstes ließ sich nicht absichern – \
             HardwareCockpit übernimmt keinen Lüfter. Ein anderes Konto hat %ProgramData%\\HardwareCockpit \
             angelegt oder umgelenkt; ein Administrator entfernt, was im Weg ist, und startet den \
             Dienst neu. Im Windows-Ereignisprotokoll steht ein Eintrag dazu."
            .to_owned(),
        other => other.to_owned(),
    }
}

/// Who regulates an output while HardwareCockpit does not: "BIOS" for an output of
/// the mainboard's chip or of the simulated one, "Gerät" for an output of
/// any other device.
///
/// The window's rule and its two words (`keeper_of` in
/// `crates/hwcockpit-ui/src/words/de.rs`), read off the front of the
/// identifier as there. "Hardware" for all of them until 2026-10-12.
fn keeper_of(control: &str) -> &'static str {
    if of_the_board(control) {
        "BIOS"
    } else {
        "Gerät"
    }
}

/// Translates the reason a duty was applied, given the duty it came with and
/// the output it was applied to.
///
/// The window's words (`reason`), which need both since 2026-10-12: `blind`
/// is one code for two places an output can be in (ADR-0026) - back with its
/// own control, where the duty is `None`, or at the fixed duty of its error
/// behaviour - and the output decides who "its own control" is (`keeper_of`).
/// Until then this said "Sensor ausgefallen" for both, "Hardware" for an
/// output nobody drives and "fremd beschrieben" without where the output
/// went. "fremd angesteuert" since 2026-11-14, as the window says it.
///
/// The duty is written as the table beside it writes it, without decimals.
fn reason(code: &str, duty: Option<f32>, control: &str) -> String {
    let keeper = keeper_of(control);
    match code {
        "curve" => "Kurve".to_owned(),
        "manual" => "Fester Wert".to_owned(),
        "blind" => match duty {
            None => format!("Sensor ausgefallen – {keeper} regelt selbst"),
            Some(duty) => format!("Sensor ausgefallen – fester Wert {duty:.0} %"),
        },
        "implausible" => match duty {
            None => format!("Sensor unplausibel – {keeper} regelt selbst"),
            Some(duty) => format!("Sensor unplausibel – fester Wert {duty:.0} %"),
        },
        "hardware" => format!("{keeper} regelt selbst"),
        "emergency" => "Notfall".to_owned(),
        "calibration" => "Kalibrierung".to_owned(),
        "foreign" => format!("fremd angesteuert – ans {keeper} zurückgegeben"),
        // ADR-0272: the hand-back after that write did not go through.
        "foreign_unreturned" => format!("fremd angesteuert – nicht ans {keeper} zurückgegeben"),
        // ADR-0223, in the window's words.
        "undriveable" => match duty {
            None => "nicht steuerbar".to_owned(),
            Some(_) => "nicht steuerbar – volle Drehzahl".to_owned(),
        },
        // Reached by neither the hand-back nor full speed (found on
        // 2026-11-20), in the window's words.
        "undriveable_unreached" => "nicht steuerbar – nicht erreicht".to_owned(),
        "source_lost" => match duty {
            None => format!("Notfallregel ohne Messwert – {keeper} regelt selbst"),
            Some(_) => "Notfallregel ohne Messwert – volle Drehzahl".to_owned(),
        },
        "all_full" => "auf Wunsch 100 %".to_owned(),
        // A pump or the processor's fan stands although it is driven
        // (ADR-0255), in the window's words.
        "stall_full" => match duty {
            None => format!("Pumpe oder CPU-Lüfter steht – {keeper} regelt selbst"),
            Some(_) => "Pumpe oder CPU-Lüfter steht – volle Drehzahl".to_owned(),
        },
        other => other.to_owned(),
    }
}

/// Said where the connection to the service dropped: while a measurement ran,
/// and in the middle of any other conversation (`report` in `main.rs`). The
/// window's sentence (`calibration_problem`); the second of the two said
/// "abgebrochen" until 2026-10-12, which is the window's word for a run
/// somebody stopped.
const CONNECTION_DROPPED: &str = "Die Verbindung zum Dienst ist abgerissen.";

/// Why `proof.start` refused, where the reason is the proof's own (ADR-0173),
/// at the output the service names with it. The window's words
/// (`proof_refused`): at a USB device's output the two that name the board or
/// the chip name the device; without an output, those of a chip.
fn proof_refused(reason: &str, control: Option<&str>) -> Option<&'static str> {
    if control.is_some_and(of_a_device) {
        match reason {
            "driven" => return Some(PROOF_DRIVEN_DEVICE),
            "pump_runs_high" => return Some(PROOF_PUMP_RUNS_HIGH_DEVICE),
            _ => {}
        }
    }
    match reason {
        "no_chip" => Some(PROOF_NO_CHIP),
        "driven" => Some(PROOF_DRIVEN),
        "foreign" => Some(PROOF_FOREIGN),
        "pump_runs_high" => Some(PROOF_PUMP_RUNS_HIGH),
        "not_ready" => Some(PROOF_NOT_READY),
        _ => None,
    }
}

/// Why nothing may write to an output before somebody agreed, word for word
/// the window's.
const CONSENT_REFUSED: &str = "Der Chip dieses Ausgangs wird über seinen Embedded Controller \
                               angesteuert, und seiner Übernahme hat noch niemand zugestimmt – \
                               erst  hwcockpit consent <Chip>.";

/// Why a calibration or an identification is refused for an output that
/// waits for a consent of its own (ADR-0252; decided on 2026-11-20): the
/// window's words (`UNCHECKABLE_REFUSED`), with the commands for the two
/// ways out in place of the window's button.
const UNCHECKABLE_REFUSED: &str = "Dieser Chip ist auf keinem Gerät geprüft, und dieser Ausgang \
                                   lässt sich vorher nicht prüfen (Pumpe oder kein \
                                   Drehzahlsignal) – bevor jemand seiner Übernahme zustimmt, wird \
                                   er weder kalibriert noch erkannt. Erst  hwcockpit consent \
                                   <Chip> <Ausgang>, oder  hwcockpit prove  an einem \
                                   Lüfterausgang des Chips.";

/// Why nothing is measured while everything is with the BIOS (ADR-0037).
/// The command line has no command for it; the window's buttons are named.
const RELEASED_REFUSED: &str = "Gerade ist alles beim BIOS („Alles ans BIOS“ im Fenster). Erst \
                                dort „Regelung wieder aufnehmen“, dann noch einmal.";

/// The proof's refusals, word for word the window's.
const PROOF_NO_CHIP: &str =
    "Dieser Ausgang gehört zu keinem Mainboard-Chip – nachgewiesen wird ein Chip.";
const PROOF_DRIVEN: &str = "Diesen Ausgang regelt gerade ein Profil. Der Nachweis sieht zu, wie \
                            das Mainboard ihn zurücknimmt – stelle ihn im Profil zuerst auf BIOS.";
const PROOF_FOREIGN: &str =
    "Ein anderes Programm schreibt gerade auf diesen Ausgang – so lässt sich nichts nachweisen.";
const PROOF_PUMP_RUNS_HIGH: &str = "Eine Pumpe wird nur nach oben gefahren, und diese läuft schon \
                                    hoch. Weise den Chip an einem anderen Ausgang nach.";
const PROOF_NOT_READY: &str =
    "Der Dienst hat die Messwerte noch nicht beisammen – versuche es gleich noch einmal.";

/// The two at a USB device's output, word for word the window's: the device
/// takes the output back, set to it in the profile by the mode that bears
/// its word (`keeper_of`), and it is the device that is proven elsewhere.
const PROOF_DRIVEN_DEVICE: &str = "Diesen Ausgang regelt gerade ein Profil. Der Nachweis sieht \
                                   zu, wie das Gerät ihn zurücknimmt – stelle ihn im Profil \
                                   zuerst auf „Gerät“.";
const PROOF_PUMP_RUNS_HIGH_DEVICE: &str = "Eine Pumpe wird nur nach oben gefahren, und diese \
                                           läuft schon hoch. Weise das Gerät an einem anderen \
                                           Ausgang nach.";

/// What a part of a proof run is, as it begins, at the output it runs on.
///
/// At a USB device's output (`of_a_device`) the device and not the board
/// regulates before and after, and what is handed back is what the device
/// held rather than bytes in a chip's registers; the part the two share is
/// said once - the window's words (`proof_part`).
fn proof_part(code: &str, control: &str) -> Option<&'static str> {
    if of_a_device(control) {
        match code {
            "before" => return Some("Das Gerät regelt den Ausgang – HardwareCockpit sieht zu."),
            // An Arctic channel found below half comes back at half
            // (ADR-0254; decided on 2026-11-20).
            "handing_back" => {
                return Some(
                    "Zurückgegeben – das Gerät bekommt zurück, was es vorher hielt (ein Kanal \
                     des Arctic-Lüftercontrollers, der unter 50 % stand: 50 %).",
                );
            }
            "returning" => {
                return Some("Das Gerät regelt wieder – die Drehzahl muss zurückkehren.");
            }
            _ => {}
        }
    }
    match code {
        "before" => Some("Das Mainboard regelt den Ausgang – HardwareCockpit sieht zu."),
        "driven" => Some("Übernommen und gefahren – die Drehzahl muss deutlich folgen."),
        "handing_back" => Some("Zurückgegeben – jedes gesicherte Byte wird geprüft."),
        "returning" => Some("Das Mainboard regelt wieder – die Drehzahl muss zurückkehren."),
        _ => None,
    }
}

/// What a passed proof measured, in one line: where the speed stood, where
/// the driven duty took it, and where it came back to - the window's words
/// (`proof_passed`), with this program's arrow and its figures without
/// decimals. At a USB device's output without "jedes Byte": a device holds
/// no chip's registers, and one family is handed back by sending it
/// nothing.
fn proof_passed(before: f32, driven: f32, after: f32, control: &str) -> String {
    let handed_back = if of_a_device(control) {
        "dem Gerät zurückgegeben"
    } else {
        "jedes Byte zurück"
    };
    format!("{before:.0} -> {driven:.0} U/min, {handed_back}, wieder bei {after:.0} U/min.")
}

/// What a passed proof means at the output it ran on, word for word the
/// window's (`PROOF_PASSED_WHY`, `PROOF_PASSED_WHY_DEVICE`).
fn proof_passed_why(control: &str) -> &'static str {
    if of_a_device(control) {
        PROOF_PASSED_WHY_DEVICE
    } else {
        PROOF_PASSED_WHY
    }
}

/// What a passed proof means for a chip - true for one of an unproven
/// family and for one whose family was proven already, which
/// never carried the mark (the test machine's NCT6779D, 2026-10-19).
const PROOF_PASSED_WHY: &str = "Auf diesem Rechner ist das Schreiben dieses Chips damit \
                                nachgewiesen: keine Marke „Chip ungeprüft“, und seine Ausgänge \
                                werden ohne Kalibrierung geregelt.";

/// The same for a USB device (ADR-0182): the pass holds for this
/// one device, and from then on every output of it is regulated as its
/// profile asks, with no calibration owed.
const PROOF_PASSED_WHY_DEVICE: &str = "Auf diesem Rechner ist das Schreiben an diesem Gerät damit \
                                       nachgewiesen: keine Marke „Gerät ungeprüft“, und HardwareCockpit \
                                       regelt seine Ausgänge, wie das Profil es verlangt.";

/// Why a proof run did not pass (ADR-0173), at the output it ran on;
/// the calibration's words for what the two share.
///
/// At a USB device's output it is the device that stays unchecked, what was
/// not found again is what the device held, and the device that did not
/// take the output back - the window's words (`proof_problem`).
fn proof_problem(code: &str, control: &str) -> String {
    if of_a_device(control) {
        let said = match code {
            "did_not_move" => Some(
                "Die Drehzahl ist dem Ausgang nicht deutlich gefolgt, oder in die falsche \
                 Richtung. Das Gerät bleibt ungeprüft.",
            ),
            "not_as_found" => Some(
                "Nach der Rückgabe hielt das Gerät nicht wieder, was es vorher hielt (ein Kanal \
                 des Arctic-Lüftercontrollers, der unter 50 % stand: 50 %). Das Gerät bleibt \
                 ungeprüft – das Protokoll hilft dem Projekt.",
            ),
            "did_not_return" => Some(
                "Nach der Rückgabe ist die Drehzahl nicht zurückgekehrt – das Gerät hat den \
                 Ausgang offenbar nicht wieder übernommen. Das Gerät bleibt ungeprüft.",
            ),
            _ => None,
        };
        if let Some(said) = said {
            return said.to_owned();
        }
    }
    match code {
        "did_not_move" => "Die Drehzahl ist dem Ausgang nicht deutlich gefolgt, oder in die \
                           falsche Richtung. Der Chip bleibt ungeprüft."
            .to_owned(),
        "not_as_found" => "Nach der Rückgabe stand nicht jedes gesicherte Byte wieder in seinem \
                           Register. Der Chip bleibt ungeprüft – das Protokoll hilft dem Projekt."
            .to_owned(),
        "did_not_return" => "Nach der Rückgabe ist die Drehzahl nicht zurückgekehrt – das \
                             Mainboard hat den Ausgang offenbar nicht wieder übernommen. Der Chip \
                             bleibt ungeprüft."
            .to_owned(),
        "not_stored" => {
            "Bestanden, aber der Nachweis ließ sich nicht speichern – die Marke bleibt.".to_owned()
        }
        other => calibration_problem(other),
    }
}

/// Translates why a calibration ended without a result.
///
/// The window's sentences (`calibration_problem`), word for word since
/// 2026-10-12, but for one: a lease that ran out is "das Fenster" not having
/// reported there, and here it is this program's session.
fn calibration_problem(code: &str) -> String {
    match code {
        "cancelled" => "Abgebrochen.".to_owned(),
        "lease_expired" => {
            "Die Sitzung hat sich länger als 10 s nicht beim Dienst gemeldet.".to_owned()
        }
        "disconnected" => CONNECTION_DROPPED.to_owned(),
        "no_speed_reading" => {
            "Der Drehzahlsensor liefert keinen Wert – ohne ihn lässt sich nichts messen.".to_owned()
        }
        "never_turned" => "Der Lüfter hat sich auch bei 100 % nicht gedreht. Ist der richtige \
             Drehzahlsensor gewählt?"
            .to_owned(),
        "emergency" => "Die Notfallregel hat eingegriffen – an einer Maschine an ihrer Grenze \
             wird nicht kalibriert."
            .to_owned(),
        "source_lost" => "Die Notfallregel hat seit 30 Sekunden keinen Messwert – ohne sie als \
             Schutz wird nicht gemessen."
            .to_owned(),
        "stall_full" => "Ein Ausgang mit der Rolle Pumpe oder CPU steht still, obwohl er \
             angesteuert wird – solange alle Lüfter dafür mit voller Drehzahl laufen, wird nicht \
             gemessen."
            .to_owned(),
        "out_of_budget" => "Die Messung hat zu lange gedauert.".to_owned(),
        "does_not_follow" => "Die Drehzahl ist dem Ausgang nicht gefolgt – bei 100 % kaum \
             schneller als ganz unten. Der Ausgang treibt diesen Lüfter offenbar nicht, und \
             HardwareCockpit regelt ihn nicht."
            .to_owned(),
        "write_failed" => "Auf den Ausgang ließ sich nicht schreiben.".to_owned(),
        "not_stored" => "Gemessen, aber das Ergebnis ließ sich nicht speichern.".to_owned(),
        "machine_woke" => "Der Rechner war zwischendurch im Ruhezustand.".to_owned(),
        "rescanned" => "Die Hardware wurde zwischendurch neu erkannt.".to_owned(),
        "stopping" => "Der Dienst wurde beendet.".to_owned(),
        "lost" => "Der Dienst hat die Messung aus den Augen verloren und beendet.".to_owned(),
        other => other.to_owned(),
    }
}

/// What a calibration does, said before it starts: the first sentence of
/// what the window's dialog says there, and its warning (`calibrate_what`
/// and `calibrate_loud`). Words of this program's own until 2026-10-12.
const CALIBRATION_WHAT: &str = "HardwareCockpit fährt diesen Ausgang einmal von 100 % bis zum Stillstand herunter und wieder an.";
const CALIBRATION_LOUD: &str = "Der Lüfter dreht dabei hörbar hoch und bleibt zwischendurch stehen. Das dauert einige Minuten.";

/// The two thresholds a calibration found, as the window's result labels
/// them (`RESULT_START`, `RESULT_STOP`). "Anlauf aus dem Stand ab" and
/// "Stillstand bei" until 2026-10-12.
const RESULT_START: &str = "Läuft an aus dem Stand ab";
const RESULT_STOP: &str = "Bleibt stehen bei";

/// Said after a calibration that ended without a result
/// (`CALIBRATION_HANDED_BACK`). Without its second sentence until
/// 2026-10-12.
const HANDED_BACK: &str =
    "Der Lüfter ist wieder bei seiner vorherigen Regelung. Gespeichert wurde nichts.";

/// The question a calibration ends on where nobody named the sensor and none
/// is paired - the window's two sentences for the same refusal
/// (`calibration_refusal`, `invalid_params` with `missing: tachometer`). How
/// to answer it on a console follows it in `calibrate.rs`.
const WHICH_TACHOMETER: &str =
    "Welcher Drehzahlsensor gehört zu diesem Lüfter? Ohne Angabe misst der Dienst nicht.";

/// What an identification says when nothing followed, and when several did
/// (`identified_none`, `identified_several`).
///
/// "Anschluss" in the question and not "Ausgang", as there: what a fan hangs
/// on is the header (`docs/00-project/glossary.md`).
const NONE_FOLLOWED: &str = "Kein Drehzahlsensor ist gefolgt.";
const NONE_FOLLOWED_ASK: &str = "Hängt an diesem Anschluss ein Lüfter mit Drehzahlsignal?";
const SEVERAL_FOLLOWED: &str = "Mehrere Drehzahlsensoren sind gefolgt – vermutlich ein Y-Kabel:";

/// Describes the processor whose temperature the emergency rule watches.
///
/// The three limits under the names the window's processor page gives them
/// (`tj_max`, `tcc_offset`, `throttle_point` and `not_reported`); the third
/// was "drosselt ab" until 2026-10-12.
fn processor(processor: &ProcessorInfo) -> String {
    let limit = match (
        processor.tj_max_celsius,
        processor.tcc_offset_kelvin,
        processor.throttle_celsius,
    ) {
        (Some(tj_max), Some(offset), Some(throttle)) if offset > 0.0 => {
            format!("TjMax {tj_max:.0} °C, TCC-Offset {offset:.0} K, Drosselpunkt {throttle:.0} °C")
        }
        (Some(tj_max), _, _) => format!("TjMax {tj_max:.0} °C"),
        _ => "Grenze nicht gemeldet".to_owned(),
    };
    format!("{} ({}; {limit})", processor.brand, processor.sensor)
}

/// The emergency rule's thresholds in one line, and where they come from.
///
/// The sentence at the foot of the window's temperature card
/// (`rule_handover`) since 2026-10-12 - "ab … nach …, aus unter …" until
/// then. The basis in brackets is this program's own: the window says it as
/// whole sentences in another place (`rule_basis`), one of them with a
/// number of its own.
///
/// A rule without a hold takes over "sofort", the window's word for it
/// (`hold_for`), and without the "nach" that belongs to the seconds: the
/// window read "nach sofort" there until 2026-10-12, and this line "nach
/// 0 s". No rule the service arms has such a hold today (`HOLD_S` in
/// `crates/hwcockpitd/src/emergency.rs`); the protocol has room for one.
fn emergency(rule: &EmergencyInfo) -> String {
    // Thresholds somebody set are said with where the rule would enter by
    // itself: a threshold that was moved is read beside the one it was moved
    // from (ADR-0142).
    let set = rule.by_itself.as_ref().map_or_else(
        || "eingestellt".to_owned(),
        |given| format!("eingestellt; von selbst ab {:.0} °C", given.enter_celsius),
    );
    let basis = match rule.basis.as_str() {
        "throttle" => "Drosselpunkt der CPU",
        "near_limit" => "5 °C unter der Grenze der CPU",
        "stated" => "Grenze laut AMD für dieses Modell",
        "assumed" => "angenommen, die CPU meldet keine Grenze",
        "set" => set.as_str(),
        "simulator" => "Simulator",
        other => other,
    };
    let hold = if rule.hold_s <= 0.0 {
        "sofort".to_owned()
    } else {
        format!("nach {:.0} s", rule.hold_s)
    };
    format!(
        "Übernahme ab {:.0} °C {hold}, zurück unter {:.0} °C ({basis})",
        rule.enter_celsius, rule.exit_celsius
    )
}

/// The line "Notfallregel": the rule's thresholds ([`emergency`]) - and,
/// while the rule holds with nothing to move, the state in front of them
/// (ADR-0139).
///
/// That state is no emergency: no "Notfallregel aktiv" on the line
/// "Regelung" ([`regulating`]) and no alarm. It is said here, where the
/// rule is, in the words the window's service page has for it in its row of
/// the same name (`service_rule`): that the rule is ready - "bereit",
/// `rule_armed` -, that the processor is at the rule's threshold
/// (`at_emergency_threshold`), and that there is nothing for the rule to
/// move on this machine (`rule_nothing_to_move`). The thresholds
/// follow a semicolon, because both halves carry commas.
///
/// "an der Notfallschwelle" since 2026-10-13, "am Drosselpunkt" until then:
/// the rule enters at the throttling point only where the firmware sets
/// none below the limit and nobody set a threshold (ADR-0142), so the
/// state is named after what it is - the rule's threshold, reached.
///
/// `status` is one this build has decided for
/// (`SystemStatus::with_the_emergency_decided`, called in `main.rs`), so an
/// older service's rule that moves nothing reads the same.
fn rule(rule: &EmergencyInfo, status: &SystemStatus) -> String {
    let thresholds = emergency(rule);
    if status.holds_and_moves_nothing() {
        format!("{RULE_HOLDS_NOTHING}; {thresholds}")
    } else {
        thresholds
    }
}

/// What the line "Notfallregel" leads with while the rule holds and has
/// nothing to move ([`rule`]).
const RULE_HOLDS_NOTHING: &str =
    "bereit – Prozessor an der Notfallschwelle, auf diesem Rechner nichts zu bewegen";

/// Said on the line "Notfallregel" where the service reports no rule: it has
/// no source (ADR-0020).
///
/// What the window's service page says of that state (`service_rule`,
/// `unarmed`). Until 2026-10-12 the line said "keine Quelle - kein Lüfter
/// wird übernommen"; the second half is not lost, the service sends the
/// warning `emergency_unarmed` whenever it reports no rule (`facts_about` in
/// `crates/hwcockpitd/src/startup.rs`), and `warning` says it further down the
/// same status.
const RULE_UNARMED: &str = "nicht bereit – sie hat keine Quelle";

/// The alarms of the status, counted (ADR-0105).
///
/// Two counts that do not overlap and add up to the list: the alarms nobody
/// has acknowledged - active or over -, and the ones somebody has that still
/// hold. The same split the overview's state card makes - and, since
/// 2026-10-12, in the words that card says the two counts in
/// (`overview_alarms_waiting` and `overview_alarms_open`): "2 nicht
/// quittiert, 1 quittiert und noch aktiv" until then. The window says each on
/// a line of its own; here they share one, with a semicolon between them
/// because the second has a comma in it.
///
/// "keine" for an empty list is this program's: it answers its label, where
/// the window's list says "Kein Alarm." under a heading.
fn alarm_counts(alarms: &[Alarm]) -> String {
    if alarms.is_empty() {
        return "keine".to_owned();
    }
    let waiting = alarms.iter().filter(|alarm| unacknowledged(alarm)).count();
    let open = alarms
        .iter()
        .filter(|alarm| active(alarm) && !unacknowledged(alarm))
        .count();
    let counted = |number: usize| count(number, "Alarm", "Alarme", "");
    let mut said = Vec::new();
    if waiting > 0 {
        said.push(format!("{} – noch nicht quittiert", counted(waiting)));
    }
    if open > 0 {
        let hold = if open == 1 { "besteht" } else { "bestehen" };
        said.push(format!(
            "{} offen – quittiert, {hold} aber noch",
            counted(open)
        ));
    }
    said.join("; ")
}

/// One alarm, in one line: its priority, what it is about, the output or
/// sensor, how long it has held or since when it is over, and whether
/// somebody has acknowledged it (ADR-0105).
///
/// `now` is the moment of the status in milliseconds since the Unix epoch,
/// the clock `since` and `cleared` are stamped with. A span rather than a
/// time of day: it needs no time zone, and "seit 2 min" is what somebody at
/// a console asks about a fan. A clock that disagrees with the service's
/// reads as a span of nought rather than a negative one.
///
/// The emergency's title is the window's one (`alarm_title`): "Notfall –
/// alle geregelten Lüfter auf 100 % oder zurück bei ihrem Gerät". The
/// service raises that alarm only while the rule holds at least one
/// output at 100 % or back with its device (ADR-0139, ADR-0175; `looks`
/// in `crates/hwcockpitd/src/alarms.rs`), so every such line - one that is
/// over as well - is about regulated fans at full or back with their
/// device. For a day, 2026-10-12, the title turned on whether HardwareCockpit
/// regulates any output (ADR-0138), for the alarm a machine without one was
/// shown whenever the rule held; that alarm is no longer raised, and an
/// older service's is not listed (`with_the_emergency_decided`).
///
/// The other titles are the window's too, since 2026-10-12, with the name
/// where the window has it: "Pumpe „x“ steht still", "Kurve von „x“ ohne
/// Messwert", "Ein anderes Programm steuert „x“". The name here is the
/// identifier. The status this line is worded from carries no layout, and the
/// identifier is what the window itself falls back on for a source its layout
/// does not name - and what every other command of this program calls an
/// output by. Until that day the titles stood without it, "Kurve ohne
/// Messwert" and "ein anderes Programm steuert den Ausgang", and the
/// identifier followed in brackets. It still does for a title that has no
/// place for a name - the emergency rule's lost source is a sensor, and the
/// window's title does not say which - and for a code this build does not
/// know.
///
/// An alarm that comes without a source is said as the window says it as
/// well: the window's two titles that put the name behind a word - "Kurve
/// von", "steuert" - have words of their own for that case since the same
/// day, "Kurve ohne Messwert" and "Ein anderes Programm steuert einen
/// Ausgang". The second was "… steuert den Ausgang" here until then, the
/// words left over from when an identifier in brackets said which.
///
/// The priority stays for an alarm that is over, which the window replaces
/// by "ERLEDIGT" (`alarm_rank`): that it is over is said by "beendet vor
/// …" in the same line, and how urgent it was is not said anywhere else.
fn alarm(alarm: &Alarm, now: u64) -> String {
    let priority = match alarm.priority.as_str() {
        "high" => "HOCH".to_owned(),
        "medium" => "MITTEL".to_owned(),
        other => other.to_uppercase(),
    };
    let source = alarm.source.as_deref().filter(|source| !source.is_empty());
    // The identifier in brackets, after a title that has no place for it.
    let after = |title: &str| match source {
        Some(source) => format!("{title} ({source})"),
        None => title.to_owned(),
    };
    let what = match (alarm.code.as_str(), source) {
        ("emergency", _) => {
            after("Notfall – alle geregelten Lüfter auf 100 % oder zurück bei ihrem Gerät")
        }
        ("pump_stopped", Some(output)) => format!("Pumpe „{output}“ steht still"),
        ("pump_stopped", None) => "Pumpe steht still".to_owned(),
        ("fan_stopped", Some(output)) => format!("Lüfter „{output}“ steht still"),
        ("fan_stopped", None) => "Lüfter steht still".to_owned(),
        ("emergency_source_lost", _) => after("Notfallregel ohne Messwert"),
        ("sensor_failed", Some(output)) => format!("Kurve von „{output}“ ohne Messwert"),
        // The service names the output with both of these (`looks` in
        // `crates/hwcockpitd/src/alarms.rs`); should one come without, the
        // window has a title without the name for each (`alarm_title`),
        // and these are its words.
        ("sensor_failed", None) => "Kurve ohne Messwert".to_owned(),
        ("foreign_writer", Some(output)) => format!("Ein anderes Programm steuert „{output}“"),
        ("foreign_writer", None) => "Ein anderes Programm steuert einen Ausgang".to_owned(),
        // The source is a backend's prefix (ADR-0220), which the
        // window names as it comes, as here.
        ("bus_held", Some(source)) => format!("Zugang zu „{source}“ blockiert"),
        ("bus_held", None) => "Hardwarezugang blockiert".to_owned(),
        // ADR-0223.
        ("control_undriveable", Some(output)) => format!("Ausgang „{output}“ nicht steuerbar"),
        ("control_undriveable", None) => "Ausgang nicht steuerbar".to_owned(),
        ("state_unreadable", _) => after("Gespeicherter Hardwarezustand unlesbar"),
        (other, _) => after(other),
    };
    let ago = |at: u64| duration(now.saturating_sub(at) / 1000);
    let when = match alarm.cleared {
        Some(cleared) if !active(alarm) => format!("beendet vor {}", ago(cleared)),
        _ if !active(alarm) => "beendet".to_owned(),
        _ => format!("seit {}", ago(alarm.since)),
    };
    let state = match alarm.state.as_str() {
        "active_unacknowledged" | "cleared_unacknowledged" => "nicht quittiert",
        "active_acknowledged" => "quittiert",
        other => other,
    };
    format!("{priority} – {what}, {when}, {state}")
}

/// What a configuration holds, in one line: how many profiles, curves and
/// custom sensors, and which profile is in force.
fn contents(config: &Config) -> String {
    let active = match config.active() {
        Some(profile) => format!("aktiv: {}", profile.name),
        None => "kein Profil aktiv".to_owned(),
    };
    format!(
        "{}, {}, {}, {active}",
        count(config.profiles.len(), "Profil", "Profile", "kein Profil"),
        count(config.curves.len(), "Kurve", "Kurven", "keine Kurve"),
        count(
            config.sensors.custom.len(),
            "eigener Sensor",
            "eigene Sensoren",
            "keine eigenen Sensoren"
        ),
    )
}

/// A file written by a newer build (ADR-0023), with the two versions where
/// the refusal named them.
///
/// The window's two sentences, with and without the numbers (`newer_file` in
/// `crates/hwcockpit-ui/src/words/de.rs`), since 2026-10-12. Until then this
/// said "Schema" for what the window calls "Format", and printed "Schema 0"
/// for a refusal that named no number.
fn too_new(versions: Option<(u32, u32)>) -> String {
    match versions {
        Some((found, supported)) => format!(
            "Die Datei stammt aus einer neueren HardwareCockpit-Version (Format {found}, dieser Stand \
             kennt bis {supported}). Aktualisiere HardwareCockpit, um sie zu importieren."
        ),
        None => "Die Datei stammt aus einer neueren HardwareCockpit-Version. Aktualisiere HardwareCockpit, um \
                 sie zu importieren."
            .to_owned(),
    }
}

/// Said where the configuration kept changing under a command that wanted to
/// store its own change, after the last try.
///
/// The window's sentence for the same refusal of an import (`import_refusal`,
/// `conflict`) up to what was stored; what to do next is said for a console.
/// "mehrfach von anderer Stelle" and nothing about what was stored until
/// 2026-10-12.
const CHANGED_ELSEWHERE: &str = "Die Konfiguration wurde gerade mehrmals \
     hintereinander an anderer Stelle geändert. Gespeichert wurde nichts. Bitte den Befehl \
     wiederholen.";

/// Translates a refusal from the service.
///
/// Where the service gives a reason the window has a sentence for, the
/// sentence is the window's (`calibration_refusal` and `identify_refusal`)
/// and stands without the raw data: a rule, not a gap. The reasons are those
/// `not_calibrated` and `identified` give in
/// `crates/hwcockpitd/src/ipc/handlers/calibration.rs`, and `not_driven` in
/// `handlers/controls.rs`. Until 2026-10-12 three of them had words here, and
/// `not_writable`, `pump_not_ruled_out` and `no_speed_sensor` were printed as
/// "Das kann dieser Dienst hier nicht." with the data behind.
///
/// Any other refusal is named by its code alone, in this program's own
/// words - the window has a sentence for each place a code can arise in and
/// none for the code as such - and whatever the service sent with it
/// follows as it came.
fn refusal(error: &RpcError) -> String {
    let field = |name: &str| {
        error
            .data
            .as_ref()
            .and_then(|data| data.get(name))
            .and_then(serde_json::Value::as_str)
    };
    if error.message == "unsupported" {
        let said = match field("reason") {
            Some("pump") => Some(
                "Eine Pumpe wird nicht kalibriert: Die Messung fährt bis zum Stillstand \
                 herunter, und eine Pumpe darf nicht stehen.",
            ),
            Some("pump_not_ruled_out") => Some(
                "HardwareCockpit weiß nicht, was an diesem Anschluss hängt. Die Messung fährt den \
                 Ausgang bis zum Stillstand herunter – für eine Pumpe wäre das schädlich.",
            ),
            Some("emergency_unarmed") => Some(
                "Ohne Notfallregel steuert HardwareCockpit keinen Lüfter an – die Temperatur des \
                 Prozessors ist nicht lesbar.",
            ),
            Some("unguarded") => Some(
                "Ohne Wächter und Standby-Meldung steuert HardwareCockpit keinen Lüfter an – eine der \
                 beiden ist beim Start nicht angelaufen.",
            ),
            Some("data_directory_unsafe") => Some(
                "Ohne abgesicherten Datenordner steuert HardwareCockpit keinen Lüfter an – der Zustand \
                 vor der Übernahme ließe sich nicht sicher speichern.",
            ),
            Some("state_unreadable") => Some(
                "Der gespeicherte Hardwarezustand ist unlesbar – in diesem Lauf steuert HardwareCockpit \
                 keinen Lüfter an.",
            ),
            Some("no_speed_sensor") => Some(
                "Diese Maschine meldet keinen Drehzahlsensor – es gibt nichts, was folgen könnte.",
            ),
            Some("not_writable") => {
                Some("Diesen Ausgang darf dieser Stand nur lesen, nicht ansteuern.")
            }
            Some("no_consent") => Some(CONSENT_REFUSED),
            Some("uncheckable") => Some(UNCHECKABLE_REFUSED),
            Some("unproven") => Some(UNPROVEN_REFUSED),
            Some("card") => Some(CARD_REFUSED),
            Some("released") => Some(RELEASED_REFUSED),
            Some(reason) => proof_refused(reason, field("control")),
            None => None,
        };
        if let Some(said) = said {
            return said.to_owned();
        }
    }
    // Which output the other measurement runs on, where the service says.
    if error.message == "busy"
        && let Some(running) = field("calibrating")
    {
        return format!(
            "An {running} läuft gerade eine Kalibrierung oder Erkennung. Es wird immer nur ein \
             Lüfter angesteuert."
        );
    }
    let named = match error.message.as_str() {
        "unauthorized" => "Das Recht dafür fehlt.".to_owned(),
        "method_not_found" => "Dieser Dienst kennt den Befehl nicht.".to_owned(),
        "protocol_mismatch" => {
            "Dienst und Kommandozeile sprechen verschiedene Protokollversionen.".to_owned()
        }
        "invalid_params" => "Die Angaben passen nicht.".to_owned(),
        "not_found" => "Nicht gefunden.".to_owned(),
        "unsupported" => "Das kann dieser Dienst hier nicht.".to_owned(),
        "busy" => "Es läuft bereits eine Kalibrierung oder Erkennung. Es wird immer nur ein \
                   Lüfter angesteuert."
            .to_owned(),
        "validation_failed" => "Die Konfiguration ist nicht gültig.".to_owned(),
        "conflict" => "Die Konfiguration wurde inzwischen von anderer Stelle geändert.".to_owned(),
        other => other.to_owned(),
    };

    match &error.data {
        Some(data) => format!("{named} ({data})"),
        None => named,
    }
}

/// What an import says once the service has taken the file: that it holds,
/// or what the service kept from the configuration before because the
/// session may not change it (ADR-0023).
///
/// The window's receipt (`imported` and `imported_kept`), word for word since
/// 2026-10-12. Until then this said "Importiert - die Konfiguration hat jetzt
/// Revision … und gilt ab sofort" and knew one of the two things the service
/// keeps: the log level. A file that would have switched the Windows event
/// log was imported without a word about the switch staying as it was
/// (`changes_only_manage_may` in
/// `crates/hwcockpitd/src/ipc/handlers/config.rs` names both). A path this
/// build has no words for is named as it came.
fn imported(kept: &[String]) -> String {
    let named: Vec<&str> = kept
        .iter()
        .map(|path| match path.as_str() {
            "general.log_level" => "die Protokollstufe",
            "general.event_log" => "das Windows-Ereignisprotokoll",
            "general.embedded_controller" => "das Lesen des Embedded Controllers",
            "general.smu_table" => "das Lesen der SMU-Tabelle",
            "general.asus_firmware_fans" => "das Lesen der Lüfter über die ASUS-Firmware",
            "safety" => "die Schwellen der Notfallregel",
            "security" => "die zum Bedienen freigegebenen Konten",
            "controls.role" => "die Rolle „Pumpe“",
            "controls.pump_ruled_out" => "die Angaben, dass keine Pumpe angeschlossen ist",
            "controls.zero_rpm_allowed" => "welche Ausgänge stillstehen dürfen",
            other => other,
        })
        .collect();
    let what = match named.as_slice() {
        [] => "Es gilt jetzt genau, was in der Datei steht.".to_owned(),
        [one] => format!(
            "Bis auf {one}: geblieben, wie es war – das zu ändern braucht das Recht „Verwalten“."
        ),
        several => format!(
            "Geblieben, wie es war, weil das Recht „Verwalten“ fehlt: {}.",
            several.join(", ")
        ),
    };
    format!("Konfiguration importiert. {what}")
}

/// The first line of an export's receipt: the window's two (`exported` and
/// `exported_to`). What this program adds - the revision and what the file
/// holds - follows on a line of its own in `config.rs`.
fn exported(file: &Path) -> String {
    format!(
        "Konfiguration exportiert. Gespeichert unter {}",
        file.display()
    )
}

/// What an export by a session that may only read leaves out (ADR-0225).
const EXPORTED_WITHOUT_ACCOUNTS: &str = "Ohne die freigegebenen Konten und ohne die \
    Programme anderer Konten: Die sieht nur, wer HardwareCockpit bedienen darf.";

/// Names a level of the service's log the way the interface does.
fn log_level(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Error => "Fehler",
        LogLevel::Warn => "Warnung",
        LogLevel::Info => "Info",
        LogLevel::Debug => "Ausführlich",
    }
}

/// Said wherever the level is shown while `HWCOCKPIT_LOG` decides instead: the
/// window's two sentences (`log_level_overridden`) behind this program's
/// label. One sentence of its own until 2026-10-12, with a run of blanks in
/// the middle of it that had been there since the line was written.
const LOG_LEVEL_OVERRIDDEN: &str = "Hinweis          : Für den Dienst ist die Umgebungsvariable HWCOCKPIT_LOG gesetzt. Sie entscheidet statt dieser Einstellung, bis sie entfernt ist.";

/// The receipt of a changed log level (`log_level_changed`).
/// "Protokollstufe: Warnung - gilt ab sofort." until 2026-10-12.
fn log_level_changed(level: LogLevel) -> String {
    format!("Protokollstufe „{}“ gilt ab sofort.", log_level(level))
}

/// Where the log files are and how long they stay, behind the label
/// "Protokolldateien". The window's sentence is "Protokolle liegen in … und
/// werden nach 7 Tagen gelöscht." (`log_files_in`); the label has said the
/// first half, so the second follows the folder. "(7 Tage)" until
/// 2026-10-12, which left the reader to guess what the seven days are.
fn log_files_in(directory: &str) -> String {
    format!("{directory} (werden nach 7 Tagen gelöscht)")
}

/// Said in place of the folder where the service writes no log file
/// (`log_no_file`). "keine - der Datenordner konnte nicht abgesichert
/// werden" until 2026-10-12, without the likely reason.
const LOG_NO_FILE: &str = "Der Dienst schreibt zurzeit keine Protokolldatei: Er konnte seinen Datenordner nicht absichern – etwa, weil er ohne Administratorrechte gestartet wurde.";

/// The receipt of a switched Windows event log, either way
/// (`event_log_changed`). "Windows-Ereignisprotokoll: ein - gilt ab sofort."
/// until 2026-10-12.
fn event_log_changed(on: bool) -> &'static str {
    if on {
        "Das Windows-Ereignisprotokoll bekommt jetzt die wichtigen Ereignisse."
    } else {
        "Ins Windows-Ereignisprotokoll schreibt HardwareCockpit nichts mehr."
    }
}

/// The receipt of a switched embedded controller, as the window has it
/// (`ec_changed`, ADR-0181).
fn ec_changed(on: bool) -> &'static str {
    if on {
        "Der Embedded Controller wird jetzt gelesen."
    } else {
        "HardwareCockpit spricht den Embedded Controller nicht mehr an."
    }
}

/// What reading the embedded controller costs, in the window's words
/// (`ec_risk`, ADR-0181).
const EC_RISK: &str = "Der Embedded Controller gehört der Firmware. HardwareCockpit liest ihn ohne deren Sperre, denn die ist unter Windows nicht erreichbar. Greift die Firmware im selben Moment zu, kann sie oder HardwareCockpit einen falschen Wert lesen oder schreiben. HardwareCockpit selbst liest nur. Auf dieser Platine ist das nicht geprüft.";

/// What the service does with the embedded controller now, by its `state`
/// and `reason` in `system.info` - the window's sentences (`ec_state`,
/// ADR-0181). A code this build does not know is said as it came.
fn ec_state(state: &str, reason: Option<&str>) -> String {
    match (state, reason) {
        ("off", _) => "Aus – HardwareCockpit spricht den Embedded Controller nicht an.".to_owned(),
        ("reading", _) => "Ein – die Sensoren werden gelesen.".to_owned(),
        ("no_driver", _) => "Ein, aber nicht lesbar: Der Treiber PawnIO oder sein Modul für den Embedded Controller steht nicht zur Verfügung.".to_owned(),
        ("stopped", Some("bank_not_restored")) => "Angehalten: HardwareCockpit konnte die Registerbank des Embedded Controllers nicht zurückstellen und spricht ihn nicht mehr an, bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet.".to_owned(),
        ("stopped", _) => "Angehalten: Der Embedded Controller hat mehrmals nicht geantwortet. HardwareCockpit spricht ihn nicht mehr an, bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet.".to_owned(),
        ("unlisted", _) => "Für diese Platine ist keine Belegung des Embedded Controllers bekannt – HardwareCockpit spricht ihn nie an.".to_owned(),
        (other, _) => other.to_owned(),
    }
}

/// The receipt of a switched reading of the notebook's fans, as the window
/// has it (`af_changed`, ADR-0185).
fn af_changed(on: bool) -> &'static str {
    if on {
        "Die Lüfter werden jetzt über die Firmware gelesen."
    } else {
        "HardwareCockpit fragt die Firmware nicht mehr nach den Lüftern."
    }
}

/// What reading the fans of a model not listed costs, in the window's words
/// (`af_risk`, ADR-0185).
const AF_RISK: &str = "HardwareCockpit fragt die Drehzahl bei einer Methode der Firmware ab, deren Code auf diesem Modell niemand geprüft hat. Auf dem einen geprüften Modell setzt dieselbe Methode für andere Kennungen einen Wert oder übergibt den Aufruf an den Systemverwaltungsmodus der Firmware. HardwareCockpit fragt nur feste Kennungen der Lüfter ab und setzt selbst nichts. Was diese Firmware mit ihnen tut, ist nicht geprüft.";

/// Until when a stop holds on a model not listed, as `af_state` says it.
const AF_UNTIL: &str =
    "bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet";

/// Until when a stop holds on a listed model, which has no switch, as
/// `af_state` says it.
const AF_UNTIL_LISTED: &str = "bis der Dienst neu startet";

/// What the service does with the notebook's fans now, by its `state` and
/// `reason` in `system.info` and whether the model is listed - the window's
/// sentences (`af_state`, ADR-0185). A code this build does not know is
/// said as it came.
fn af_state(state: &str, reason: Option<&str>, listed: bool) -> String {
    let until = if listed { AF_UNTIL_LISTED } else { AF_UNTIL };
    match (state, reason) {
        ("off", _) => "Aus – HardwareCockpit fragt die Firmware nicht nach den Lüftern.".to_owned(),
        ("reading", _) => "Ein – die Lüfter werden gelesen.".to_owned(),
        ("stopped", Some("failed")) => format!(
            "Angehalten: Die Firmware hat die Abfrage mehrmals abgelehnt. HardwareCockpit fragt sie nicht mehr, {until}."
        ),
        ("stopped", _) => format!(
            "Angehalten: Die Firmware hat mehrmals nicht rechtzeitig geantwortet. HardwareCockpit fragt sie nicht mehr, {until}."
        ),
        ("no_interface", Some("no_class")) => "Diese Firmware bietet keine Schnittstelle für die Lüfter an – HardwareCockpit fragt nichts.".to_owned(),
        ("no_interface", Some("no_instance")) => "Die Schnittstelle der Firmware gehört hier zu einem anderen Gerät – HardwareCockpit fragt nichts.".to_owned(),
        ("no_interface", Some("access_denied")) => "Die Schnittstelle der Firmware ließ sich nicht öffnen: Windows hat den Zugriff verweigert.".to_owned(),
        ("no_interface", _) => "Die Schnittstelle der Firmware ließ sich nicht öffnen – HardwareCockpit fragt nichts.".to_owned(),
        ("unlisted", _) => "Kein ASUS-Rechner – HardwareCockpit fragt die Firmware nie nach den Lüftern.".to_owned(),
        (other, _) => other.to_owned(),
    }
}

/// The receipt of a change of the SMU's table, in the window's words
/// (`smu_changed`, ADR-0183).
fn smu_changed(on: bool) -> &'static str {
    if on {
        "Die SMU-Tabelle wird jetzt gelesen."
    } else {
        "HardwareCockpit sendet der SMU nichts mehr."
    }
}

/// What reading the SMU's table costs, in the window's words (`smu_risk`,
/// ADR-0183).
const SMU_RISK: &str = "Um die Tabelle zu lesen, schickt HardwareCockpit der Verwaltungseinheit des Prozessors bei jeder Messung einen Befehl – über ein Postfach, das auch Tuning-Programme benutzen. HardwareCockpit nimmt dafür die gemeinsame Sperre und sendet nur die festen Befehle, die die Tabelle anfordern. Ein Programm, das die Sperre nicht nimmt, kann dazwischenkommen: Dann läuft sein Befehl mit HardwareCockpits Argumenten oder HardwareCockpits Befehl mit seinen. Welcher Wert wo in der Tabelle steht, hat AMD nicht veröffentlicht; auf diesem Prozessor ist das nicht geprüft.";

/// Until when a stop of the SMU's table holds, as `smu_state` says it.
const SMU_UNTIL: &str =
    "bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet";

/// What the service does with the SMU's table now, by its `state` and
/// `reason` in `system.info` - the window's sentences (`smu_state`,
/// ADR-0183). A code this build does not know is said as it came.
fn smu_state(state: &str, reason: Option<&str>) -> String {
    match (state, reason) {
        ("off", _) => "Aus – HardwareCockpit sendet der SMU nichts.".to_owned(),
        ("reading", _) => "Ein – die Tabelle wird gelesen.".to_owned(),
        ("unknown_version", _) => format!(
            "Ein, aber nicht gelesen: Den Aufbau dieser Version der Tabelle kennt HardwareCockpit nicht. HardwareCockpit sendet der SMU nichts mehr, {SMU_UNTIL}."
        ),
        ("implausible", Some("memory_speed_unknown")) => "Ein, aber verworfen: Die Firmware nennt keine eindeutige Geschwindigkeit der Speichermodule. Ohne sie lässt sich nicht prüfen, ob die Tabelle so aufgebaut ist, wie HardwareCockpit annimmt – angezeigt wird nichts davon.".to_owned(),
        ("implausible", _) => "Ein, aber verworfen: Der Speichertakt in der Tabelle ist nicht die Hälfte der Geschwindigkeit, die die Firmware für die Speichermodule nennt. Die Tabelle ist anders aufgebaut, als HardwareCockpit annimmt – angezeigt wird nichts davon.".to_owned(),
        ("no_driver", _) => "Ein, aber nicht lesbar: Der Treiber PawnIO oder sein Modul für die SMU steht nicht zur Verfügung.".to_owned(),
        ("stopped", Some("code_name")) => format!(
            "Angehalten: Das Modul für die SMU hält den Prozessor für einen anderen. HardwareCockpit sendet der SMU nichts, {SMU_UNTIL}."
        ),
        ("stopped", Some("version_moved")) => format!(
            "Angehalten: Die Tabelle hat während des Betriebs ihre Version gewechselt. HardwareCockpit sendet der SMU nichts mehr, {SMU_UNTIL}."
        ),
        ("stopped", _) => format!(
            "Angehalten: Die Tabelle ließ sich mehrmals nicht lesen. HardwareCockpit sendet der SMU nichts mehr, {SMU_UNTIL}."
        ),
        ("unlisted", _) => "Für diesen Prozessor ist kein Aufbau der SMU-Tabelle bekannt – HardwareCockpit fragt die SMU nie.".to_owned(),
        (other, _) => other.to_owned(),
    }
}

/// The table's version, in hex (`smu_version`).
fn smu_version(version: u32) -> String {
    format!("Version der Tabelle: 0x{version:08X}")
}

/// What goes to the Windows event log, and where everything else stays: the
/// examples and the sentence after them as the window's hint has them
/// (`event_log_hint`). Said in general, with examples, so that the next
/// event of the list does not make it untrue (decided on 2026-11-15; until
/// then a list behind "Dorthin gehen nur:" that named seven of them).
const EVENT_LOG_WHAT: &str = "Dorthin gehen nur die wenigen Ereignisse, die ein Administrator wissen muss – etwa ein Dienst, der nicht startet, eine Notfallregel, die greift und wieder endet, eine gescheiterte Rückgabe, eine unlesbare Konfiguration oder ein Absturz im Dienst.";
const EVENT_LOG_REST: &str = "Alles Übrige steht weiterhin nur in der Protokolldatei.";
/// What goes there whatever the setting says (`ALWAYS` in
/// `crates/hwcockpitd/src/eventlog.rs`), as the window's hint ends: said in
/// general, with three of them for examples, so that the next event of the
/// list does not make it untrue (decided on 2026-11-15; it named four of ten
/// until then).
const EVENT_LOG_ALWAYS: &str = "Auch ausgeschaltet steht dort, was ein Administrator wiederfinden muss – etwa der Bericht zu einem Absturz, ein blockierter Hardwarezugang, ein zweiter Lauf des Dienstes.";

/// Who has the fans once the service is stopped - what the window's service
/// page says of a stopped service (`service_bios`). "Die Lüfter regelt
/// wieder die Hardware." until 2026-10-12.
const SERVICE_BIOS: &str =
    "Das BIOS steuert alle Lüfter – HardwareCockpit regelt und überwacht nicht.";

/// The receipt of a changed start type, by Windows' own word for it
/// (`start_type_changed` and `start_type_name`). "Starttyp: automatisch."
/// until 2026-10-12, in the word the command is called with.
fn start_type_changed(name: &str) -> String {
    format!("Starttyp „{name}“ gilt ab sofort.")
}

/// What two of the start types mean, in the window's words
/// (`start_type_hint`): "Automatisch: Der Dienst startet mit Windows." and
/// "Deaktiviert: Er lässt sich nicht starten, bis der Starttyp wieder
/// geändert ist." - the second with its subject written out, since here it
/// follows no "Der Dienst". What "Manuell" means is said in `service.rs` in
/// this program's words: the window's names its own button.
const START_AUTOMATIC: &str = "Der Dienst startet mit Windows.";
const START_DISABLED: &str =
    "Der Dienst lässt sich nicht starten, bis der Starttyp wieder geändert ist";

/// Said where the service is not there, before the hint that names how to
/// look (`report` in `main.rs`): the window's sentence for the same finding
/// (`problem`, `unreachable`). "Der Dienst ist nicht erreichbar." until
/// 2026-10-12.
const UNREACHABLE: &str = "Der Dienst läuft nicht oder ist nicht erreichbar.";

/// The legend under the table of `hwcockpit sensors` while a value is marked
/// with a `?`: what the window's tooltip says of a stale value
/// (`value_stale_why`), behind the mark. "veraltet: der letzte Wert, der
/// gültig war." until 2026-10-12, which did not say what a curve on that
/// sensor does meanwhile.
const STALE_LEGEND: &str = "? – Veralteter Wert: die Quelle liefert keine gültigen Messwerte mehr. Gezeigt wird der letzte; eine Kurve auf diesem Sensor ist in ihrem Fehlerverhalten.";

/// The headings of the two tables of `hwcockpit sensors`, by the window's
/// words for the same columns: the sensors' (`sensors_column`) and the
/// reading of an output's card (`control_duty`). The third was "Wert" until
/// 2026-10-12.
const COLUMN_ID: &str = "Kennung";
const COLUMN_NAME: &str = "Name";
const COLUMN_VALUE: &str = "Aktuell";
const COLUMN_DUTY: &str = "Ansteuerung";

/// What HardwareCockpit regulates, by the one word the window has for it
/// (`docs/00-project/glossary.md`: "Ausgang", not "Regelausgang"; `port` and
/// `lane_controls`). This program said "Regelausgang" until 2026-10-12: in
/// the table of `hwcockpit sensors`, in the usage, in the count after a rescan
/// and in the question for the argument that is missing.
const OUTPUT: &str = "Ausgang";
const OUTPUTS: &str = "Ausgänge";

/// What `hwcockpit calibrate` does, in the usage: the title of the window's
/// dialog for it (`calibrate_title`). "Lüfter vermessen" until 2026-10-12,
/// a word the glossary rules out for the action somebody starts.
const CALIBRATE_TITLE: &str = "Lüfter kalibrieren";

/// The version of the protocol between this program and the service, by its
/// name: never "Protokoll" alone, which is the log
/// (`docs/00-project/glossary.md`; `info_protocol`). "Protokoll 1" until
/// 2026-10-12, in the status and in `hwcockpit version`.
const PROTOCOL_VERSION: &str = "Protokollversion";

/// Said on the line "Dienst" of the status: that there is a connection, by
/// the window's word for it (`link_up`), and to what.
fn connected(service: &str, protocol: u32) -> String {
    format!("verbunden ({service}, {PROTOCOL_VERSION} {protocol})")
}

/// The three start types by Windows' own words for them, as its list of
/// services and the window write them (`start_type_name`). The words the
/// command is called with are the same three in small letters (`parse` in
/// `service.rs`).
const START_TYPE_AUTOMATIC: &str = "Automatisch";
const START_TYPE_MANUAL: &str = "Manuell";
const START_TYPE_DISABLED: &str = "Deaktiviert";

/// Describes a graphics adapter the service reads (ADR-0024).
fn graphics(graphics: &GraphicsInfo) -> String {
    let mut read = vec![format!("{} Engines", graphics.sensors.engines.len())];
    read.push("Speicher".to_owned());
    if graphics.sensors.power.is_some() {
        read.push("Leistung".to_owned());
    }
    if graphics.sensors.clock.is_some() {
        read.push("Takt".to_owned());
    }
    if graphics.sensors.temperature.is_some() {
        read.push("Temperatur".to_owned());
    }
    if graphics.sensors.voltage.is_some() {
        read.push("Spannung".to_owned());
    }
    let pci = graphics
        .pci
        .as_deref()
        .map(|pci| format!("{pci}; "))
        .unwrap_or_default();
    format!("{} ({pci}{})", graphics.name, read.join(", "))
}

/// "Möglich ist …" for one word, "Möglich sind …, … und …" for several.
fn possible(words: &[&str]) -> String {
    match words {
        [one] => format!("Möglich ist {one}"),
        several => format!("Möglich sind {}", listed(several)),
    }
}

/// A list in words: "A", "A und B", "A, B und C".
fn listed(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} und {last}", rest.join(", ")),
    }
}

/// The lines of `hwcockpit help`: the command, then what it does, indented.
///
/// Every word a command takes is shown in English, since 2026-10-21; the
/// German words some of them took before are still read, and not shown
/// here. What the lines say about the words is German (NF-012).
///
/// The program names itself "Kommandozeile", here and wherever it speaks
/// of itself, as the window names it (`CLI_MISSING` there) since
/// 2026-11-14; "Befehlszeile" until then.
fn usage() -> Vec<String> {
    let mut lines: Vec<String> = [
        "HardwareCockpit – Kommandozeile",
        "",
        "Aufruf: hwcockpit-cli <Befehl> [Argumente]",
        "",
        "Befehle:",
        "  status     Zustand des Dienstes anzeigen",
        "  sensors    Alle Sensoren einmal auslesen",
        "  sensors refresh",
        "             Hardware neu erkennen, wie nach dem Aufwachen (Recht „Bedienen“)",
        "  watch      Messwerte fortlaufend anzeigen (Strg+C beendet)",
        "  config     Konfiguration als JSON ausgeben",
        "  config export <Datei>",
        "             Konfiguration in eine Datei schreiben",
        "  config import <Datei> [--accept-warnings]",
        "             Datei als ganze Konfiguration übernehmen (gilt sofort)",
        "  config check <Datei>",
        "             Prüfen, ob eine Datei übernommen würde, ohne zu speichern",
        "  config reload",
        "             Konfigurationsdatei des Dienstes neu laden (Recht „Verwalten“)",
        "  config backups",
        "             Gespeicherte Stände der Konfiguration auflisten (Recht „Verwalten“)",
        "  history export <Datei> [Präfix]",
        "             Aufgezeichnete Stunde als CSV schreiben, nur Sensoren mit diesem Anfang",
        "  report [<Datei>]",
        "             Hardware-Bericht des Dienstes in eine Datei schreiben (Recht „Bedienen“)",
        "  report --detailed [--load] [--firmware] [--registers] [--seconds <N>] [<Datei>]",
        "             Ausführlicher Bericht: eine Minute lang messen, zwei mit --load, auch ohne",
        "             laufenden Dienst (Administratorrechte; --load macht die Lüfter laut,",
        "             --firmware fragt die SMU des Prozessors, --registers liest den Speichercontroller)",
    ]
    .map(str::to_owned)
    .to_vec();
    lines.extend([
        format!("  calibrate <{OUTPUT}> [--tachometer <Sensor>]"),
        format!("             {CALIBRATE_TITLE} und das Ergebnis speichern (Strg+C bricht ab)"),
        format!("  identify <{OUTPUT}>"),
    ]);
    lines.extend(
        [
            "             Herausfinden, an welchem Drehzahlsensor der Lüfter hängt",
            "  consent <Chip> [<Ausgang>]",
            "             Der ersten Übernahme eines Chips hinter einem EC-Fenster zustimmen, \
             oder der eines Ausgangs, der sich vorher nicht prüfen lässt (Recht „Verwalten“)",
            "  external [list]",
            "             Programme, die eigene Sensoren liefern: zugelassene und wartende",
            "  external allow|deny|revoke <Kennung>",
            "             Ein Programm zulassen, seine Anfrage ablehnen oder es zurücknehmen",
        ]
        .map(str::to_owned),
    );
    lines.extend([
        format!(
            "  floor <{OUTPUT}> pump off|no-pump|may-stand|minimum <Prozent>|stop <Prozent|none>"
        ),
        "             Eine Grenze eines Ausgangs setzen; sie zu senken braucht das Recht \
         „Verwalten“"
            .to_owned(),
    ]);
    lines.push(format!("  prove <{OUTPUT}> [--tachometer <Sensor>]"));
    lines.extend(
        [
            "             Das Schreiben des Chips auf diesem Rechner nachweisen; ein erster Nachweis \
             braucht das Recht „Verwalten“ (Strg+C bricht ab)",
            "  full-speed",
            "             Alle Lüfter auf 100 %, wenn der gespeicherte Hardwarezustand unlesbar ist \
             (Recht „Verwalten“)",
            "  log-level [error|warn|info|debug]",
            "             Protokollstufe des Dienstes anzeigen oder ändern (ändern: erhöht)",
            "  event-log [on|off]",
            "             Wichtige Ereignisse ins Windows-Ereignisprotokoll (Standard: aus)",
            "  embedded-controller [on|off]",
            "             Sensoren des Embedded Controllers lesen, auf bekannten Platinen (Standard: aus)",
            "  smu-table [on|off]",
            "             SMU-Tabelle des Prozessors lesen, auf bekannten AMD-Prozessoren (Standard: aus)",
            "  asus-fans [on|off]",
            "             Lüfter über die ASUS-Firmware lesen, auf nicht aufgeführten Notebooks (Standard: aus)",
            "  service stop|start|restart",
            "             Dienst beenden, starten oder neu starten (Administratorrechte)",
            "  service start-type automatic|manual|disabled",
            "             Festlegen, wie der Dienst startet (Administratorrechte)",
            "  driver install",
            "             Mitgelieferten Treiber PawnIO installieren, Dienst neu starten (Administratorrechte)",
            "  window show|hide",
            "             Fenster öffnen oder in den Infobereich schließen",
            "  version [--plain]",
            "             Versionen und Bau ausgeben; --plain nur diesen Bau, für Programme",
            "",
            "Sprache: wie im Fenster eingestellt; für einen Aufruf HWCOCKPIT_LANG=de oder en",
            "",
            "Was HardwareCockpit mit der Hardware tun kann: im Fenster unter „Info“",
            "",
            "Beendigungscodes: 0 in Ordnung, 1 Fehler, 2 Aufruf, 3 Dienst nicht erreichbar, \
             4 Neustart des Rechners nötig, 5 Installationsprogramm des Treibers nicht das \
             mitgelieferte, 6 ein anderer Lauf des Dienstes steuert die Lüfter, 7 Recht fehlt, \
             8 inzwischen geändert, 9 Ausgang unbekannt, 10 Wert abgelehnt",
        ]
        .map(str::to_owned),
    );
    lines
}

/// How a detailed report run ended, a line at a time (`Ended::words` in
/// `report.rs`).
fn detailed_ended(ended: Ended, waited: &str, out: &Path, left: bool) -> Vec<String> {
    match ended {
        Ended::Written => vec![format!(
            "Ausführlicher Bericht geschrieben: {}",
            out.display()
        )],
        Ended::Declined => {
            vec!["Die Rückfrage von Windows wurde abgelehnt. Es lief nichts.".to_owned()]
        }
        Ended::NoFile => vec![
            "Das Programm des Dienstes ist ohne Fehler beendet und hat keinen Bericht \
             geschrieben."
                .to_owned(),
            "Kennt es den ausführlichen Bericht noch nicht? Es muss zur selben Version \
             gehören wie diese Kommandozeile."
                .to_owned(),
        ],
        Ended::Misplaced => vec![
            format!(
                "Kein Bericht geschrieben: Der Ordner von {} führt über eine Verknüpfung an \
                 einen anderen Ort, und mit Administratorrechten schreibt HardwareCockpit dort nicht \
                 hin.",
                out.display()
            ),
            "Gib als Datei einen Ort in einem Ordner an, der keine Verknüpfung ist.".to_owned(),
        ],
        Ended::Failed(code) => vec![
            format!("Das Programm des Dienstes ist mit dem Code {code} beendet."),
            if left {
                format!(
                    "Was er bis dahin geschrieben hat, steht in {}.",
                    out.display()
                )
            } else {
                "Einen Bericht hat er nicht geschrieben.".to_owned()
            },
        ],
        Ended::StillRunning => vec![
            format!(
                "Der Lauf ist nach {waited} noch nicht fertig. Er läuft ohne diese Kommandozeile \
                 weiter."
            ),
            format!("Ist er fertig, steht der Bericht in {}.", out.display()),
        ],
        Ended::NotStarted => {
            vec!["Windows hat das Programm des Dienstes nicht gestartet.".to_owned()]
        }
    }
}

/// The two lines an identification says where nothing followed: the window's
/// finding and its question (`identified_none`), then the three things that
/// look alike from here - this program's, which names one more than the
/// window does, a fan on another output.
fn identify_none() -> Vec<String> {
    vec![
        NONE_FOLLOWED.to_owned(),
        format!("{NONE_FOLLOWED_ASK} Ein Lüfter ohne"),
        "Tacholeitung, ein leerer Anschluss oder ein Lüfter an einem anderen Ausgang".to_owned(),
        "sieht von hier gleich aus.".to_owned(),
    ]
}

/// What is said once the service has agreed to a proof run: which output,
/// and what happens to it - watched while the board or the device has it,
/// driven and handed back.
fn proof_opening(control: &str, tachometer: &str, duty: f32) -> [String; 3] {
    let keeper = if of_a_device(control) {
        "dem Gerät"
    } else {
        "dem Mainboard"
    };
    [
        format!("{control} wird nachgewiesen, gemessen an {tachometer}."),
        format!(
            "Erst sieht HardwareCockpit {keeper} zu, dann fährt es den Ausgang auf {duty:.0} % und gibt"
        ),
        "ihn zurück. Das dauert rund eine Minute. Strg+C bricht ab und gibt den Lüfter zurück."
            .to_owned(),
    ]
}

/// The status's labels. "Bus belegt" and not the window's heading for the
/// same thing, "Hardwarezugang belegt", which is wider than the column.
fn label(label: Label) -> &'static str {
    match label {
        Label::Service => "Dienst",
        Label::SignedIn => "Angemeldet als",
        Label::Regulation => "Regelung",
        Label::Configuration => "Konfiguration",
        Label::BusBusy => "Bus belegt",
        Label::Undriveable => "Nicht steuerbar",
        Label::AllFull => "Alle auf 100 %",
        Label::Waiting => "Wartet",
        Label::ProveFirst => "Erst nachweisen",
        Label::StandingStill => "Steht still",
        Label::CalibrateFirst => "Erst kalibrieren",
        Label::Profile => "Profil",
        Label::Uptime => "Laufzeit",
        Label::Cycles => "Zyklen",
        Label::Driver => "Treiber",
        Label::Windows => "Windows",
        Label::Chips => "Chips",
        Label::Chip => "Chip",
        Label::Processor => "Prozessor",
        Label::Graphics => "Grafik",
        Label::Rule => "Notfallregel",
        Label::Alarms => "Alarme",
        Label::Alarm => "Alarm",
        Label::Note => "Hinweis",
    }
}

/// That only a session with the right may do it.
fn needs_right(deed: Deed) -> String {
    let (what, right) = match deed {
        Deed::Backups => ("Die gespeicherten Stände sehen", "Verwalten"),
        Deed::Reload => ("Die Konfigurationsdatei neu laden", "Verwalten"),
        Deed::FullSpeed => ("Alle Lüfter auf 100 % setzen", "Verwalten"),
        Deed::LogLevel => ("Die Protokollstufe ändern", "Verwalten"),
        Deed::Switch(Switch::EventLog) => ("Das Windows-Ereignisprotokoll umstellen", "Verwalten"),
        Deed::Switch(Switch::EmbeddedController) => {
            ("Das Lesen des Embedded Controllers umstellen", "Verwalten")
        }
        Deed::Switch(Switch::SmuTable) => ("Das Lesen der SMU-Tabelle umstellen", "Verwalten"),
        Deed::Switch(Switch::AsusFans) => (
            "Das Lesen der Lüfter über die ASUS-Firmware umstellen",
            "Verwalten",
        ),
        Deed::Programs => ("Über Programme entscheiden", "Bedienen"),
        Deed::Floor => (
            "Einem Ausgang die Untergrenze nehmen oder sie senken",
            "Verwalten",
        ),
        Deed::Consent => (
            "Der ersten Übernahme eines Chips hinter einem EC-Fenster zustimmen",
            "Verwalten",
        ),
        Deed::OutputConsent => (
            "Der Übernahme eines Ausgangs zustimmen, der sich vorher nicht prüfen lässt",
            "Verwalten",
        ),
        Deed::Prove => (
            "Den ersten Nachweis eines Chips, Geräts oder einer Karte auf diesem Rechner starten",
            "Verwalten",
        ),
    };
    format!("{what} darf nur eine Sitzung mit dem Recht „{right}“.")
}

/// What a switch is set to.
fn switch_line(switch: Switch, on: bool, standard: bool) -> String {
    let name = match switch {
        Switch::EventLog => "Windows-Ereignisprotokoll",
        Switch::EmbeddedController => "Embedded Controller lesen",
        Switch::SmuTable => "SMU-Tabelle lesen",
        Switch::AsusFans => "Lüfter über die ASUS-Firmware lesen",
    };
    let standard = if standard { " (Standard)" } else { "" };
    format!("{name}: {}{standard}", on_off(on))
}

/// A switch's state.
fn on_off(on: bool) -> &'static str {
    if on { "ein" } else { "aus" }
}

impl Words for German {
    fn moment(&self, seconds: u64) -> String {
        moment(seconds)
    }

    fn unknown_command(&self, word: &str) -> String {
        format!("Unbekannter Befehl: {word}")
    }

    fn unknown_option(&self, flag: &str) -> String {
        format!("Unbekannte Option: {flag}")
    }

    fn unknown_subcommand(&self, word: &str, possible_words: &[&str]) -> String {
        format!(
            "Unbekannter Unterbefehl: {word}. {}.",
            possible(possible_words)
        )
    }

    fn unknown_value(&self, word: &str, possible_words: &[&str]) -> String {
        format!("Unbekannter Wert: {word}. {}.", possible(possible_words))
    }

    fn unknown_log_level(&self, word: &str, possible_words: &[&str]) -> String {
        format!(
            "Unbekannte Protokollstufe: {word}. {}.",
            possible(possible_words)
        )
    }

    fn unknown_start_type(&self, word: &str, possible_words: &[&str]) -> String {
        format!(
            "Unbekannter Starttyp: {word}. {}.",
            possible(possible_words)
        )
    }

    fn unknown_flag(&self, word: &str, possible_words: &[&str]) -> String {
        format!("Unbekannte Angabe: {word}. {}.", possible(possible_words))
    }

    fn extra_argument(&self, extra: &str) -> String {
        format!("Überzähliges Argument: {extra}")
    }

    fn usage(&self) -> Vec<String> {
        usage()
    }

    fn rights(&self, granted: &[Right]) -> String {
        rights(granted)
    }

    fn needs_right(&self, deed: Deed) -> String {
        needs_right(deed)
    }

    fn then_as_administrator(&self, command: Option<&str>) -> String {
        match command {
            Some(command) => format!(
                "Dazu die Eingabeaufforderung mit „Als Administrator ausführen“ öffnen und den \
                 Befehl dort wiederholen:  {command}"
            ),
            None => "Dazu die Eingabeaufforderung mit „Als Administrator ausführen“ öffnen \
                     und den Befehl wiederholen."
                .to_owned(),
        }
    }

    fn needs_administrator(&self) -> &'static str {
        "Dafür sind Administratorrechte nötig."
    }

    fn as_administrator(&self, command: &str) -> String {
        format!(
            "Die Eingabeaufforderung mit „Als Administrator ausführen“ öffnen und den \
             Befehl dort wiederholen:  {command}"
        )
    }

    fn internal_error(&self) -> &'static str {
        "Interner Fehler im Programm – bitte mit den folgenden Zeilen melden."
    }

    fn unreachable(&self) -> &'static str {
        UNREACHABLE
    }

    fn unreachable_check(&self) -> &'static str {
        "Läuft er? Prüfen mit:  sc query HardwareCockpit"
    }

    fn untrusted(&self) -> &'static str {
        "Auf der Leitung des Dienstes antwortet ein fremder Prozess."
    }

    fn untrusted_other(&self, server: u32, service: u32) -> String {
        format!("Geantwortet hat Prozess {server}, der Dienst läuft als {service}.")
    }

    fn untrusted_unregistered(&self) -> &'static str {
        "Der Dienst ist nicht registriert oder läuft nicht, und dennoch\nantwortet etwas auf seinem Namen."
    }

    fn untrusted_nothing_sent(&self) -> &'static str {
        "Es wurde nichts gesendet und nichts geglaubt. Prüfen mit:  sc query HardwareCockpit"
    }

    fn timeout(&self, within: Duration) -> String {
        format!("Der Dienst hat innerhalb von {within:?} nicht geantwortet.")
    }

    fn refused_by_service(&self, why: &str) -> String {
        format!("Der Dienst hat abgelehnt: {why}")
    }

    fn refusal(&self, error: &RpcError) -> String {
        refusal(error)
    }

    fn connection_dropped(&self) -> &'static str {
        CONNECTION_DROPPED
    }

    fn not_understood(&self) -> &'static str {
        "Der Dienst hat etwas geantwortet, das diese Kommandozeile nicht versteht – \
         gehören beide zur selben Version?"
    }

    fn changed_elsewhere(&self) -> &'static str {
        CHANGED_ELSEWHERE
    }

    fn label(&self, which: Label) -> &'static str {
        label(which)
    }

    fn connected(&self, service: &str, protocol: u32) -> String {
        connected(service, protocol)
    }

    fn regulating(&self, status: &SystemStatus) -> String {
        regulating(status)
    }

    fn config_sealed(&self, status: &SystemStatus) -> Option<String> {
        config_sealed(status)
    }

    fn bus_busy(&self, prefixes: &[String]) -> String {
        bus_busy(prefixes)
    }

    fn undriveable(&self, controls: &[String]) -> String {
        undriveable(controls)
    }

    fn all_full(&self) -> &'static str {
        ALL_FULL
    }

    fn awaiting_consent(&self, controls: &[String]) -> String {
        awaiting_consent(controls)
    }

    fn uncheckable(&self, controls: &[String]) -> String {
        uncheckable(controls)
    }

    fn unproven(&self, controls: &[String]) -> String {
        unproven(controls)
    }

    fn frozen(&self, sources: &[String]) -> String {
        frozen(sources)
    }

    fn unchecked(&self, controls: &[String]) -> String {
        unchecked(controls)
    }

    fn driver(&self, info: &DriverInfo) -> String {
        driver(info)
    }

    fn windows(&self, info: &WindowsInfo) -> String {
        windows(info)
    }

    fn no_chip(&self) -> &'static str {
        NO_CHIP
    }

    fn writable(&self, may: bool) -> &'static str {
        writable(may)
    }

    fn processor(&self, info: &ProcessorInfo) -> String {
        processor(info)
    }

    fn graphics(&self, info: &GraphicsInfo) -> String {
        graphics(info)
    }

    fn rule(&self, info: &EmergencyInfo, status: &SystemStatus) -> String {
        rule(info, status)
    }

    fn rule_unarmed(&self) -> &'static str {
        RULE_UNARMED
    }

    fn alarm_counts(&self, alarms: &[Alarm]) -> String {
        alarm_counts(alarms)
    }

    fn alarm(&self, one: &Alarm, now: u64) -> String {
        alarm(one, now)
    }

    fn warning(&self, code: &str) -> String {
        warning(code)
    }

    fn no_reading(&self) -> &'static str {
        "Der Dienst hat keinen Messwert geliefert."
    }

    fn column_id(&self) -> &'static str {
        COLUMN_ID
    }

    fn column_name(&self) -> &'static str {
        COLUMN_NAME
    }

    fn column_value(&self) -> &'static str {
        COLUMN_VALUE
    }

    fn column_duty(&self) -> &'static str {
        COLUMN_DUTY
    }

    fn output(&self) -> &'static str {
        OUTPUT
    }

    fn reason(&self, code: &str, duty: Option<f32>, control: &str) -> String {
        reason(code, duty, control)
    }

    fn stale_legend(&self) -> &'static str {
        STALE_LEGEND
    }

    fn ctrl_c_hard(&self) -> &'static str {
        "Hinweis: Strg+C beendet diesen Lauf hart."
    }

    fn cycle(&self) -> &'static str {
        "Zyklus"
    }

    fn hardware_changed(&self) -> &'static str {
        "Die Hardware wurde neu erkannt – bitte erneut starten."
    }

    fn protocol_version(&self) -> &'static str {
        PROTOCOL_VERSION
    }

    fn build(&self, commit: &str, committed: &str) -> String {
        format!("Bau {commit} vom {committed}")
    }

    fn service_version(&self, server: &str, protocol: u32) -> String {
        format!("Dienst {server} ({PROTOCOL_VERSION} {protocol})")
    }

    fn service_unreachable_short(&self) -> &'static str {
        "Dienst nicht erreichbar"
    }

    fn rescan_needs_operate(&self, granted: &[Right]) -> String {
        format!(
            "Die Hardware neu erkennen darf nur eine Sitzung mit dem Recht „Bedienen“; \
             diese hat {}.",
            rights(granted)
        )
    }

    /// "ans BIOS zurück" is how the window says where outputs go that
    /// HardwareCockpit lets go of (`service_stop_what`), and a sentence about all of
    /// them at once says "BIOS" there, whatever device one of them may belong
    /// to (decision of 2026-10-09, at `FOREIGN_WRITE_WHY`). "die
    /// Regelausgänge gehen … an sie zurück", the hardware, until 2026-10-12.
    fn rescanning(&self) -> String {
        format!("Die Hardware wird neu erkannt; die {OUTPUTS} gehen dafür kurz ans BIOS zurück.")
    }

    fn rescan_late(&self, seconds: u64) -> String {
        format!(
            "Der Dienst hat die Hardware nach {seconds} s noch nicht neu erkannt. \
             Sein Protokoll sagt, warum."
        )
    }

    fn rescanned(&self, sensors: usize, outputs: usize) -> String {
        format!(
            "Neu erkannt: {}, {}.",
            count(sensors, "Sensor", "Sensoren", "kein Sensor"),
            count(outputs, OUTPUT, OUTPUTS, "kein Ausgang")
        )
    }

    fn came(&self) -> &'static str {
        "neu          "
    }

    fn went(&self) -> &'static str {
        "nicht mehr   "
    }

    fn same_hardware(&self) -> &'static str {
        "Es ist dieselbe Hardware wie vorher."
    }

    fn which_output(&self) -> String {
        format!("Welcher {OUTPUT}? Die Kennungen zeigt  hwcockpit sensors")
    }

    fn tachometer_missing(&self) -> &'static str {
        "Nach --tachometer fehlt die Kennung des Drehzahlsensors."
    }

    fn ctrl_c_cancels(&self) -> &'static str {
        "Strg+C bricht ab und gibt den Lüfter zurück."
    }

    fn ctrl_c_hard_fan(&self) -> &'static str {
        "Hinweis: Strg+C beendet diesen Lauf hart. Der Dienst gibt den Lüfter\n\
         dann nach spätestens 10 s von selbst zurück."
    }

    fn cancel_unconfirmed(&self) -> &'static str {
        "Der Dienst hat den Abbruch nicht bestätigt."
    }

    fn calibrating(&self, control: &str, tachometer: &str) -> String {
        format!("Kalibriere {control} (gemessen an {tachometer}).")
    }

    fn calibration_what(&self) -> &'static str {
        CALIBRATION_WHAT
    }

    fn calibration_loud(&self) -> &'static str {
        CALIBRATION_LOUD
    }

    fn duty_column(&self) -> &'static str {
        "Leistung"
    }

    fn speed_column(&self) -> &'static str {
        "Drehzahl"
    }

    /// "gekoppelt" is the window's word for an output and its sensor
    /// (`paired`), and this program's own in its result; "gepaart" here until
    /// 2026-10-12.
    fn candidate_named(&self, candidate: &str) -> String {
        format!("Kein Sensor angegeben und keiner gekoppelt – die Hardware nennt {candidate}.")
    }

    fn candidate_used(&self) -> &'static str {
        "Gemessen wird daran; ein anderer mit --tachometer <Sensor>."
    }

    fn which_tachometer(&self) -> &'static str {
        WHICH_TACHOMETER
    }

    fn name_tachometer(&self) -> &'static str {
        "Mit --tachometer <Sensor> angeben oder den Ausgang in der\n\
         Konfiguration mit seinem Sensor koppeln. Die Kennungen zeigt  hwcockpit sensors"
    }

    fn calibration_stored(&self) -> &'static str {
        "Fertig und in der Konfiguration gespeichert."
    }

    fn result_start(&self) -> &'static str {
        RESULT_START
    }

    fn result_stop(&self) -> &'static str {
        RESULT_STOP
    }

    fn speed_label(&self) -> &'static str {
        "Drehzahl"
    }

    fn rpm_range(&self, low: u32, high: u32) -> String {
        format!("{low} bis {high} rpm")
    }

    fn points_label(&self) -> &'static str {
        "Messpunkte"
    }

    fn paired_label(&self) -> &'static str {
        "Gekoppelt mit"
    }

    fn done(&self) -> &'static str {
        "Fertig."
    }

    /// Without a reason the line ends where it is: "unknown" stood behind
    /// the colon until 2026-10-12, an English word in a German sentence.
    fn calibration_failed(&self, problem: Option<&str>) -> String {
        match problem {
            Some(problem) => format!(
                "Kalibrierung beendet ohne Ergebnis: {}",
                calibration_problem(problem)
            ),
            None => "Kalibrierung beendet ohne Ergebnis.".to_owned(),
        }
    }

    fn handed_back(&self) -> &'static str {
        HANDED_BACK
    }

    fn identify_running(&self, control: &str, high: f32, low: f32, watching: usize) -> String {
        let watching = match watching {
            1 => "der eine Drehzahlsensor".to_owned(),
            count => format!("{count} Drehzahlsensoren"),
        };
        format!(
            "{control} läuft jetzt auf {high:.0} %, dann auf {low:.0} %; beobachtet werden {watching}."
        )
    }

    /// Sixteen, as the window says before its button is pressed
    /// (`identify_why`): each of the two duties is held for five seconds and
    /// measured over three (`Settings::default` in
    /// `crates/hwcockpit-engine/src/identify.rs`). "rund 20 Sekunden" until
    /// 2026-10-12.
    fn identify_takes(&self) -> &'static str {
        "Das dauert rund 16 Sekunden. Strg+C bricht ab und gibt den Lüfter zurück."
    }

    /// Without a reason the line ends where it is, as a calibration's does.
    fn identify_failed(&self, problem: Option<&str>) -> String {
        match problem {
            Some(problem) => format!(
                "Erkennung beendet ohne Ergebnis: {}",
                calibration_problem(problem)
            ),
            None => "Erkennung beendet ohne Ergebnis.".to_owned(),
        }
    }

    fn identify_none(&self) -> Vec<String> {
        identify_none()
    }

    fn followed(&self, sensor: &str) -> String {
        format!("Gefolgt ist: {sensor}")
    }

    fn followed_rpm(&self, high: f32, low: f32) -> String {
        format!("  {high:.0} rpm bei der hohen, {low:.0} rpm bei der niedrigen Stufe")
    }

    fn several_followed(&self) -> &'static str {
        SEVERAL_FOLLOWED
    }

    fn nothing_stored(&self) -> &'static str {
        "Gespeichert ist nichts."
    }

    /// "kalibriert", the glossary's word for what somebody starts on an
    /// output (`docs/00-project/glossary.md`); "vermessen" until 2026-10-12.
    fn pair_by_calibrating(&self) -> &'static str {
        "Gekoppelt wird der Ausgang, sobald sein Lüfter an diesem Sensor\nkalibriert ist:"
    }

    fn proof_opening(&self, control: &str, tachometer: &str, duty: f32) -> [String; 3] {
        proof_opening(control, tachometer, duty)
    }

    fn proof_part(&self, code: &str, control: &str) -> Option<&'static str> {
        proof_part(code, control)
    }

    fn proof_passed(&self, before: f32, driven: f32, after: f32, control: &str) -> String {
        proof_passed(before, driven, after, control)
    }

    fn proof_passed_why(&self, control: &str) -> &'static str {
        proof_passed_why(control)
    }

    fn proof_problem(&self, code: &str, control: &str) -> String {
        proof_problem(code, control)
    }

    fn proof_passed_line(&self, measured: &str) -> String {
        format!("Nachweis bestanden: {measured}")
    }

    fn proof_failed(&self, why: Option<&str>) -> String {
        match why {
            Some(why) => format!("Nachweis nicht bestanden: {why}"),
            None => "Nachweis nicht bestanden.".to_owned(),
        }
    }

    fn proof_record(&self, file: &str) -> String {
        format!("Protokoll: %ProgramData%\\HardwareCockpit\\logs\\{file}")
    }

    fn which_chip(&self) -> &'static str {
        "Welcher Chip? Die Kennung zeigt  hwcockpit status  (z. B. lpc/nct6687d)"
    }

    fn consent_question(&self) -> &'static str {
        CONSENT_QUESTION
    }

    fn consented(&self, chip: &str) -> String {
        format!("Zugestimmt für {chip}.")
    }

    fn consent_given_why(&self) -> &'static str {
        CONSENT_GIVEN_WHY
    }

    fn output_consent_question(&self) -> &'static str {
        OUTPUT_CONSENT_QUESTION
    }

    fn output_consent_given_why(&self) -> &'static str {
        OUTPUT_CONSENT_GIVEN_WHY
    }

    fn file_name_missing(&self, command: &str) -> String {
        format!("Der Dateiname fehlt: {command} <Datei>")
    }

    fn reload_takes_nothing(&self, extra: &str) -> String {
        format!("Überzähliges Argument: {extra}. reload liest die eigene Datei des Dienstes.")
    }

    fn backups_none(&self) -> &'static str {
        "Es gibt keine gespeicherten Stände. Kopien entstehen erst, wenn eine Konfiguration \
         gespeichert wurde."
    }

    fn backups_heading(&self) -> &'static str {
        "Gespeicherte Stände der Konfiguration, der neueste zuerst:"
    }

    fn revision(&self, revision: u64) -> String {
        format!("Revision {revision}")
    }

    /// The window's mark (`backup_damaged`): "wiederherstellbar" since
    /// 2026-11-14, the window's one word for bringing a copy back;
    /// "zurücklegbar" until then.
    fn backup_damaged(&self) -> &'static str {
        "beschädigt – nicht wiederherstellbar"
    }

    fn backup_holds(&self, curves: usize, profiles: usize) -> String {
        format!(
            "{curves} {}, {profiles} {}",
            if curves == 1 { "Kurve" } else { "Kurven" },
            if profiles == 1 { "Profil" } else { "Profile" }
        )
    }

    fn backup_format(&self, format: u32) -> String {
        format!("vor der Umstellung · Format {format}")
    }

    fn not_json_writable(&self) -> &'static str {
        "Die Konfiguration ließ sich nicht als JSON schreiben."
    }

    fn not_written(&self, file: &Path, error: &dyn Display) -> String {
        format!("{} ließ sich nicht schreiben: {error}", file.display())
    }

    fn not_opened(&self, file: &Path, error: &dyn Display) -> String {
        format!("{} ließ sich nicht öffnen: {error}", file.display())
    }

    fn not_read(&self, file: &Path, error: &dyn Display) -> String {
        format!("{} ließ sich nicht lesen: {error}", file.display())
    }

    fn not_json(&self, file: &Path, error: &dyn Display) -> String {
        format!("{} ist kein JSON: {error}", file.display())
    }

    fn too_large(&self, file: &Path, size: u64, most: u64) -> String {
        format!(
            "{} ist mit {size} Bytes zu groß für eine Konfiguration (höchstens {most}).",
            file.display()
        )
    }

    fn not_a_config(&self, file: &Path, error: &dyn Display) -> String {
        format!("{} ist keine Konfiguration: {error}", file.display())
    }

    fn contents(&self, config: &Config) -> String {
        contents(config)
    }

    fn exported(&self, file: &Path) -> String {
        exported(file)
    }

    fn export_revision(&self, revision: u64, contents: &str) -> String {
        format!("Revision {revision}: {contents}.")
    }

    fn exported_without_accounts(&self) -> &'static str {
        EXPORTED_WITHOUT_ACCOUNTS
    }

    fn importing(&self, file: &Path, contents: &str) -> String {
        format!("Importiere {}: {contents}.", file.display())
    }

    fn imported(&self, kept: &[String]) -> String {
        imported(kept)
    }

    fn now_revision(&self, revision: u64) -> String {
        format!("Die Konfiguration hat jetzt Revision {revision}.")
    }

    fn log_level_kept(&self, level: LogLevel, granted: &[Right]) -> String {
        format!(
            "Die Protokollstufe bleibt {}; diese Sitzung hat {}.",
            log_level(level),
            rights(granted)
        )
    }

    fn not_imported(&self, file: &Path) -> String {
        format!("{} wurde nicht importiert:", file.display())
    }

    fn reloaded(&self, revision: u64) -> String {
        format!(
            "Konfigurationsdatei neu geladen – sie hat jetzt Revision {revision} und gilt ab sofort."
        )
    }

    fn nothing_to_reload(&self) -> &'static str {
        "Der Dienst hat keine Konfigurationsdatei – es gibt nichts neu zu laden."
    }

    fn reload_refused(&self) -> &'static str {
        "Die Konfigurationsdatei wurde nicht übernommen:"
    }

    fn previous_config_holds(&self) -> &'static str {
        "Es gilt weiter die bisherige Konfiguration."
    }

    fn would_be_invalid(&self, file: &Path) -> String {
        format!("{} wäre nicht gültig:", file.display())
    }

    fn invalid_here(&self, file: &Path) -> String {
        format!("{} wäre auf diesem Rechner nicht gültig:", file.display())
    }

    fn valid(&self, file: &Path, contents: &str) -> String {
        format!("{} ist gültig: {contents}.", file.display())
    }

    fn too_new(&self, versions: Option<(u32, u32)>) -> String {
        too_new(versions)
    }

    fn only_warnings(&self, switch: &str) -> String {
        format!(
            "Das sind Warnungen, keine Fehler. Wer sie gelesen hat und die Datei so \
             will, wiederholt den Befehl mit {switch}."
        )
    }

    fn history_verb_missing(&self) -> &'static str {
        "Der Unterbefehl fehlt: hwcockpit history export <Datei> [Präfix]"
    }

    fn history_file_missing(&self) -> &'static str {
        "Der Dateiname fehlt: hwcockpit history export <Datei> [Präfix]"
    }

    fn no_sensors(&self) -> &'static str {
        "Der Dienst meldet keine Sensoren."
    }

    fn no_sensor_with(&self, prefix: &str) -> String {
        format!("Kein Sensor beginnt mit „{prefix}“. Die Kennungen zeigt: hwcockpit sensors")
    }

    /// One sensor and one moment in the singular, as the window counts its
    /// sensors (`sensors_shown`) since 2026-11-14; nought stays a figure.
    fn history_written(
        &self,
        sensors: usize,
        moments: usize,
        file: &Path,
        span: Option<(&str, &str)>,
    ) -> String {
        let span = span.map_or_else(String::new, |(first, last)| {
            format!(", {first} bis {last} UTC")
        });
        let sensors_noun = if sensors == 1 { "Sensor" } else { "Sensoren" };
        let moments_noun = if moments == 1 {
            "Zeitpunkt"
        } else {
            "Zeitpunkte"
        };
        format!(
            "{sensors} {sensors_noun}, {moments} {moments_noun} nach {} geschrieben{span}.",
            file.display()
        )
    }

    fn seconds_missing(&self, flag: &str) -> String {
        format!("Nach {flag} fehlt die Zahl der Sekunden.")
    }

    fn detailed_only(&self, flag: &str) -> String {
        format!("{flag} gehört zum ausführlichen Bericht: hwcockpit report --detailed {flag} …")
    }

    fn not_a_duration(&self, value: &str, most: u32) -> String {
        format!("Keine Dauer: {value}. Möglich sind ganze Sekunden von 1 bis {most}.")
    }

    fn report_right_missing(&self) -> &'static str {
        "Den Bericht darf nur eine Sitzung mit dem Recht „Bedienen“ erstellen. Der ausführliche \
         Bericht braucht den Dienst nicht: hwcockpit report --detailed"
    }

    fn report_busy(&self) -> &'static str {
        "Der Dienst erstellt gerade einen anderen Bericht. Es wird immer nur einer erstellt – \
         gleich noch einmal versuchen."
    }

    fn report_empty(&self) -> &'static str {
        "Der Dienst hat einen leeren Bericht geliefert."
    }

    fn report_written(&self, file: &Path) -> String {
        format!("Bericht geschrieben: {}", file.display())
    }

    fn report_read_first(&self) -> &'static str {
        "Bitte vor dem Weitergeben durchlesen. Der Bericht nennt den Rechner nicht, \
         Seriennummern sind darin durch Kürzel ersetzt."
    }

    fn detailed_written(&self, file: &Path) -> String {
        format!("Ausführlicher Bericht geschrieben: {}", file.display())
    }

    fn service_program_missing(&self, folder: &Path, installed: &str, built: &str) -> String {
        format!(
            "Das Programm des Dienstes fehlt: Weder {installed} noch {built} liegt in {}. Es \
             kommt mit der Installation von HardwareCockpit; die Installation zu wiederholen legt es \
             wieder hin.",
            folder.display()
        )
    }

    fn detailed_ended(&self, ended: Ended, waited: &str, out: &Path, left: bool) -> Vec<String> {
        detailed_ended(ended, waited, out, left)
    }

    fn detailed_announced(&self, length: &str) -> String {
        format!(
            "Ausführlicher Bericht: Das Programm des Dienstes misst {length} lang, mit \
             Administratorrechten – Windows fragt gleich danach."
        )
    }

    /// The ticks' names, as the window's report card has them (ADR-0187).
    fn tick_load(&self) -> &'static str {
        "Last erzeugen"
    }

    fn tick_load_risk(&self) -> &'static str {
        "Prozessor und Speicher werden für einen Teil des Laufs voll ausgelastet. Der Rechner \
         wird warm, die Lüfter werden laut."
    }

    fn tick_firmware(&self) -> &'static str {
        "Firmware-Befehle senden"
    }

    fn tick_firmware_risk(&self) -> &'static str {
        "Der Prozessor wird über seine Firmware nach der Tabelle seiner SMU gefragt, auch wenn \
         der Dienst sie nicht liest."
    }

    fn tick_registers(&self) -> &'static str {
        "Erweiterte Register lesen"
    }

    fn tick_registers_risk(&self) -> &'static str {
        "Die Register des Speichercontrollers werden gelesen, die der Dienst nicht liest."
    }

    fn no_ticks(&self) -> &'static str {
        "Ohne Last, ohne Firmware-Befehle, ohne erweiterte Register: Gelesen wird, was der \
         Dienst auch liest."
    }

    fn waited_at_most(&self, span: &str) -> String {
        format!("Gewartet wird höchstens {span}. Strg+C beendet nur das Warten, nicht den Lauf.")
    }

    fn which_start_type(&self) -> &'static str {
        "Welcher Starttyp? hwcockpit service start-type automatic|manual|disabled"
    }

    fn what_of_service(&self) -> &'static str {
        "Was soll mit dem Dienst geschehen? hwcockpit service stop|start|restart|start-type"
    }

    fn scm_failed(&self, problem: &dyn Display) -> String {
        format!("Die Dienststeuerung von Windows hat nicht mitgespielt: {problem}")
    }

    /// Who has the fans now, in the sentence the window's service page has
    /// for a stopped service.
    fn service_stopped(&self) -> String {
        format!("Der Dienst ist beendet. {SERVICE_BIOS}")
    }

    fn service_not_running(&self) -> &'static str {
        "Der Dienst läuft nicht."
    }

    fn service_running(&self) -> &'static str {
        "Der Dienst läuft."
    }

    fn service_already_running(&self) -> &'static str {
        "Der Dienst läuft bereits."
    }

    fn service_not_installed(&self, name: &str) -> String {
        format!("Der Dienst „{name}“ ist auf diesem Rechner nicht installiert.")
    }

    fn service_disabled(&self) -> &'static str {
        "Der Dienst ist deaktiviert und startet so nicht. Der Starttyp lässt sich in der \
         Diensteverwaltung (services.msc) ändern."
    }

    fn service_ended(&self, code: u32) -> String {
        format!(
            "Der Dienst hat sich gleich wieder beendet (Code {code}). Warum, steht in seinem \
             Protokoll:  hwcockpit log-level  nennt den Ordner."
        )
    }

    // Not the log: the run that ended wrote none, because the data folder is
    // the other run's (ADR-0248); the entry is in the event log, whatever
    // its setting says.
    fn service_held_by_another_run(&self) -> &'static str {
        "Der Dienst hat sich gleich wieder beendet: Ein anderer Lauf des Dienstes steuert die \
         Lüfter schon, etwa einer mit  --console  in einem Konsolenfenster. Den erst beenden, \
         dann den Dienst starten. Der Eintrag dazu steht im Windows-Ereignisprotokoll unter \
         „Anwendung“, Quelle HardwareCockpit, Ereignis 32."
    }

    fn service_pending(&self, seconds: u64, stopping: bool, name: &str) -> String {
        let what = if stopping { "beendet" } else { "gestartet" };
        format!(
            "Der Dienst ist nach {seconds} s noch nicht {what}. Wie es steht, zeigt:  sc query {name}"
        )
    }

    fn start_type_name(&self, how: StartType) -> &'static str {
        match how {
            StartType::Automatic => START_TYPE_AUTOMATIC,
            StartType::Manual => START_TYPE_MANUAL,
            StartType::Disabled => START_TYPE_DISABLED,
            // `parse` offers no word for it; Windows' list calls it so.
            StartType::Other => "Andere",
        }
    }

    fn start_type_changed(&self, name: &str) -> String {
        start_type_changed(name)
    }

    /// What "Automatisch" and "Deaktiviert" mean is said as the window's
    /// hint says it; what "Manuell" means in this program's words, because
    /// the window's names its own button.
    fn start_type_means(&self, how: StartType) -> String {
        match how {
            StartType::Automatic => START_AUTOMATIC.to_owned(),
            StartType::Manual => {
                "Der Dienst startet nicht mehr mit Windows, nur noch auf Wunsch:  hwcockpit service \
                 start"
                    .to_owned()
            }
            StartType::Disabled => {
                format!("{START_DISABLED}:  hwcockpit service start-type manual")
            }
            StartType::Other => String::new(),
        }
    }

    fn start_type_not_set(&self, what: &str) -> String {
        format!("Der Starttyp ließ sich nicht setzen ({what}).")
    }

    fn what_of_driver(&self) -> &'static str {
        "Was soll mit dem Treiber geschehen? hwcockpit driver install"
    }

    fn driver_setup_missing(&self, setup: &Path) -> String {
        format!(
            "Das Installationsprogramm des Treibers fehlt: {}. Es kommt mit der Installation \
             von HardwareCockpit; die Installation zu wiederholen legt es wieder hin.",
            setup.display()
        )
    }

    fn driver_setup_altered(&self, setup: &Path) -> String {
        format!(
            "Das Installationsprogramm des Treibers ist nicht das, das mit HardwareCockpit kam: {}. \
             Seine Prüfsumme (SHA-256) stimmt nicht, darum wird es nicht gestartet. Die \
             Installation von HardwareCockpit zu wiederholen legt das richtige wieder hin.",
            setup.display()
        )
    }

    fn driver_installing(&self) -> &'static str {
        "PawnIO wird installiert …"
    }

    fn driver_setup_not_started(&self, problem: &dyn Display) -> String {
        format!("Das Installationsprogramm des Treibers ließ sich nicht starten: {problem}")
    }

    fn driver_installed(&self) -> &'static str {
        "PawnIO ist installiert. Der Dienst startet neu, um ihn zu finden."
    }

    fn driver_needs_reboot(&self) -> &'static str {
        "PawnIO ist installiert und braucht einen Neustart des Rechners. Bis dahin liest \
         HardwareCockpit nur und steuert keine Lüfter."
    }

    fn driver_failed(&self, code: i32) -> String {
        format!("Der Treiber ließ sich nicht installieren (Code {code}).")
    }

    fn driver_no_code(&self) -> &'static str {
        "Das Installationsprogramm des Treibers wurde beendet, ohne einen Code zu nennen."
    }

    fn switch_line(&self, switch: Switch, on: bool, standard: bool) -> String {
        switch_line(switch, on, standard)
    }

    fn already(&self, switch: Switch, on: bool) -> String {
        let what = match switch {
            Switch::EventLog => "Das Windows-Ereignisprotokoll",
            Switch::EmbeddedController => "Das Lesen des Embedded Controllers",
            Switch::SmuTable => "Das Lesen der SMU-Tabelle",
            Switch::AsusFans => "Das Lesen der Lüfter über die ASUS-Firmware",
        };
        format!("{what} ist bereits {}.", on_off(on))
    }

    fn silent_about(&self, switch: Switch) -> &'static str {
        match switch {
            // `event-log` asks the configuration alone, which always has it.
            Switch::EventLog => "",
            Switch::EmbeddedController => "Der Dienst sagt nichts über den Embedded Controller.",
            Switch::SmuTable => "Der Dienst sagt nichts über eine SMU-Tabelle dieses Prozessors.",
            Switch::AsusFans => "Der Dienst sagt nichts über die Lüfter eines Notebooks.",
        }
    }

    fn event_log_changed(&self, on: bool) -> &'static str {
        event_log_changed(on)
    }

    fn event_log_where(&self) -> &'static str {
        "Die Einträge stehen in der Ereignisanzeige unter „Windows-Protokolle > Anwendung“, \
         Quelle HardwareCockpit."
    }

    fn event_log_what(&self) -> &'static str {
        EVENT_LOG_WHAT
    }

    fn event_log_rest(&self) -> &'static str {
        EVENT_LOG_REST
    }

    fn event_log_always(&self) -> &'static str {
        EVENT_LOG_ALWAYS
    }

    fn ec_changed(&self, on: bool) -> &'static str {
        ec_changed(on)
    }

    fn ec_risk(&self) -> &'static str {
        EC_RISK
    }

    fn ec_state(&self, state: &str, reason: Option<&str>) -> String {
        ec_state(state, reason)
    }

    fn af_changed(&self, on: bool) -> &'static str {
        af_changed(on)
    }

    fn af_risk(&self) -> &'static str {
        AF_RISK
    }

    fn af_state(&self, state: &str, reason: Option<&str>, listed: bool) -> String {
        af_state(state, reason, listed)
    }

    fn af_listed(&self, model: &str) -> String {
        format!(
            "Dieses Modell ({model}) ist aufgeführt: Seine Lüfter werden ohne den Schalter gelesen."
        )
    }

    fn af_read(&self, sensors: &str) -> String {
        format!("Gelesen: {sensors}")
    }

    fn smu_changed(&self, on: bool) -> &'static str {
        smu_changed(on)
    }

    fn smu_risk(&self) -> &'static str {
        SMU_RISK
    }

    fn smu_state(&self, state: &str, reason: Option<&str>) -> String {
        smu_state(state, reason)
    }

    fn smu_version(&self, version: u32) -> String {
        smu_version(version)
    }

    fn smu_memory_clock(&self, found: f32, expected: f32) -> String {
        format!("Speichertakt in der Tabelle: {found:.0} MHz, erwartet: {expected:.0} MHz")
    }

    fn log_level_line(&self, level: LogLevel, standard: bool) -> String {
        let standard = if standard { " (Standard)" } else { "" };
        format!("Protokollstufe   : {}{standard}", log_level(level))
    }

    fn log_files_line(&self, directory: Option<&str>) -> String {
        match directory {
            Some(directory) => format!("Protokolldateien : {}", log_files_in(directory)),
            None => format!("Protokolldateien : {LOG_NO_FILE}"),
        }
    }

    fn log_level_overridden(&self) -> &'static str {
        LOG_LEVEL_OVERRIDDEN
    }

    fn log_level_changed(&self, level: LogLevel) -> String {
        log_level_changed(level)
    }

    fn log_level_already(&self, level: LogLevel) -> String {
        format!("Die Protokollstufe ist bereits {}.", log_level(level))
    }

    fn which_floor_change(&self) -> String {
        "Welche Änderung? Möglich sind pump off, no-pump, may-stand, minimum <Prozent> und \
         stop <Prozent|none>."
            .to_owned()
    }

    fn not_a_percent(&self, value: &str) -> String {
        format!("„{value}“ ist kein Prozentwert von 0 bis 100. Nachkommastellen mit Punkt: 12.5")
    }

    fn unknown_output(&self, control: &str) -> String {
        format!(
            "Einen {OUTPUT} „{control}“ kennt der Dienst nicht. Die Kennungen zeigt  \
             hwcockpit sensors"
        )
    }

    fn floor_changed(&self, control: &str, change: FloorChange) -> String {
        match change {
            FloorChange::PumpOff => format!("{control}: Die Rolle „Pumpe“ ist abgenommen."),
            FloorChange::NoPump => {
                format!("{control}: Gespeichert, dass hier keine Pumpe hängt.")
            }
            FloorChange::MayStand => format!("{control}: Darf jetzt stillstehen (0 %)."),
            FloorChange::Minimum(percent) => format!("{control}: Minimum jetzt {percent} %."),
            FloorChange::Stop(Some(percent)) => format!("{control}: Stopp jetzt bei {percent} %."),
            FloorChange::Stop(None) => format!("{control}: Kein Stopp mehr."),
        }
    }

    fn floor_already(&self, control: &str, change: FloorChange) -> String {
        let said = match change {
            FloorChange::PumpOff => format!("{control} hat die Rolle „Pumpe“ nicht."),
            FloorChange::NoPump => {
                format!("Für {control} ist bereits gespeichert, dass keine Pumpe daran hängt.")
            }
            FloorChange::MayStand => format!("{control} darf bereits stillstehen."),
            FloorChange::Minimum(percent) => {
                format!("Das Minimum von {control} ist bereits {percent} %.")
            }
            FloorChange::Stop(Some(percent)) => {
                format!("Der Stopp von {control} liegt bereits bei {percent} %.")
            }
            FloorChange::Stop(None) => format!("{control} hat keinen Stopp."),
        };
        format!("{said} Geändert wurde nichts.")
    }

    fn floor_conflict(&self) -> &'static str {
        "Die Konfiguration wurde zwischen Lesen und Speichern an anderer Stelle geändert. \
         Gespeichert wurde nichts. Bitte den Befehl wiederholen."
    }

    fn floor_invalid(&self, why: &str) -> String {
        format!("Der Dienst hat den Wert abgelehnt: {why} Gespeichert wurde nichts.")
    }

    fn which_program(&self) -> &'static str {
        "Welches Programm? Die Kennung zeigt  hwcockpit external"
    }

    fn already_allowed(&self, program: &str) -> String {
        format!("{program} ist bereits zugelassen und fragt nach nichts Neuem.")
    }

    fn allowed_now(&self, program: &str) -> String {
        format!("{program} ist zugelassen und darf seine Sensoren liefern.")
    }

    fn not_waiting(&self, program: &str) -> String {
        format!("{program} wartet auf keine Entscheidung.")
    }

    fn denied_new(&self, program: &str) -> String {
        format!("Abgelehnt, was {program} neu verlangt; was es schon durfte, bleibt.")
    }

    fn denied(&self, program: &str) -> String {
        format!("{program} ist abgelehnt.")
    }

    fn neither(&self, program: &str) -> String {
        format!("{program} ist weder zugelassen, noch wartet es.")
    }

    fn revoked(&self, program: &str) -> String {
        format!("{program} ist nicht mehr zugelassen; seine Sensoren verschwinden.")
    }

    fn no_programs(&self) -> &'static str {
        "Kein Programm ist zugelassen, und keines wartet."
    }

    fn program_waiting(&self, name: &str, id: &str, account: &str, validity: u32) -> String {
        format!("Wartet: {name} ({id}), Konto {account}, Werte gelten {validity} s")
    }

    fn allow_or_deny(&self, id: &str) -> String {
        format!(
            "  Zulassen: hwcockpit external allow {id}   Ablehnen: hwcockpit external deny {id}"
        )
    }

    fn program_allowed(&self, name: &str, id: &str, account: &str, validity: u32) -> String {
        format!("Zugelassen: {name} ({id}), Konto {account}, Werte gelten {validity} s")
    }

    fn external_kind(&self, kind: ExternalKind) -> &'static str {
        match kind {
            ExternalKind::Temperature => "Temperatur",
            ExternalKind::Speed => "Drehzahl",
            ExternalKind::Flow => "Durchfluss",
        }
    }

    /// Said once the service took the request: what it will do, and where
    /// to see that it did.
    fn full_speed_asked(&self) -> &'static str {
        "Alle Lüfter gehen beim nächsten Durchlauf auf 100 % – ohne gespeicherten Zustand, bis \
         zum Neustart des Rechners. hwcockpit status sagt es, sobald es geschehen ist."
    }

    /// The window's sentence for the refusal `unsupported`, reason
    /// `not_unreadable` (`all_full_refusal`): a run whose state could be
    /// read, in which the service regulates the fans itself.
    fn full_speed_not_unreadable(&self) -> &'static str {
        "Der gespeicherte Hardwarezustand ist in diesem Lauf lesbar – HardwareCockpit regelt die Lüfter \
         selbst, und 100 % auf Wunsch gibt es nur ohne ihn."
    }

    fn what_of_window(&self) -> &'static str {
        "Was soll mit dem Fenster geschehen? hwcockpit window show|hide"
    }

    fn window_opening(&self) -> &'static str {
        "Das Fenster wird geöffnet."
    }

    fn window_hidden(&self) -> &'static str {
        "Das Fenster ist geschlossen; HardwareCockpit bleibt im Infobereich."
    }

    fn interface_not_running(&self) -> &'static str {
        "Die Oberfläche läuft nicht."
    }

    fn interface_unreachable(&self, problem: &dyn Display) -> String {
        format!("Die Oberfläche ließ sich nicht erreichen: {problem}")
    }

    fn interface_not_elevated(&self) -> &'static str {
        "Aus einer Konsole mit Administratorrechten startet die Kommandozeile sie nicht – sie \
         liefe sonst selbst erhöht. Ohne Adminrechte wiederholen oder HardwareCockpit aus dem \
         Startmenü öffnen."
    }

    fn interface_missing(&self) -> &'static str {
        "Die Oberfläche läuft nicht, und ihr Programm ist nicht zu finden."
    }

    fn interface_starting(&self) -> &'static str {
        "Die Oberfläche wird gestartet."
    }

    fn not_started(&self, program: &Path, error: &dyn Display) -> String {
        format!("{} ließ sich nicht starten: {error}", program.display())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::{ordered, reading};

    /// ADR-0210: the status names the Windows, and leaves out what Windows
    /// did not say.
    #[test]
    fn the_windows_is_said_in_a_line() {
        let windows = WindowsInfo {
            name: "Windows 11 Pro".to_owned(),
            display_version: Some("24H2".to_owned()),
            version: "10.0.26100".to_owned(),
            build: 26_100,
            revision: Some(6899),
            firmware: "uefi".to_owned(),
            secure_boot: Some(true),
            memory_integrity: Some(false),
            driver_blocklist: None,
            booted: None,
        };
        assert_eq!(
            super::windows(&windows),
            "Windows 11 Pro 24H2 (Build 26100.6899), UEFI, Secure Boot an, Speicherintegrität aus"
        );
        let bare = WindowsInfo {
            display_version: None,
            revision: None,
            firmware: "unknown".to_owned(),
            secure_boot: None,
            memory_integrity: None,
            ..windows
        };
        assert_eq!(super::windows(&bare), "Windows 11 Pro (Build 26100)");
    }

    /// Refused because it is a pump (ADR-0019): said as the rule it is.
    #[test]
    fn a_pump_refused_is_said_as_a_rule() {
        let error = RpcError::with_data(
            hwcockpit_ipc::error_code::UNSUPPORTED,
            "unsupported",
            serde_json::json!({ "control": "lpc/x/control/1", "reason": "pump" }),
        );
        let said = refusal(&error);
        assert!(said.contains("Pumpe"), "{said}");
        assert!(!said.contains("reason"), "{said}");
    }

    #[test]
    fn a_code_with_no_translation_is_printed_as_it_stands() {
        // Swallowing it would turn a service that has something to say into
        // one that appears to have nothing.
        assert_eq!(warning("brand_new_problem"), "brand_new_problem");
        assert_eq!(reason("sync", None, "lpc/x/control/1"), "sync");
    }

    fn a_processor(tcc_offset: f32) -> ProcessorInfo {
        ProcessorInfo {
            vendor: "intel".to_owned(),
            brand: "Intel(R) Core(TM) Ultra 7 155H".to_owned(),
            family: 6,
            model: 0xAA,
            sensor: "cpu/0/temp/package".to_owned(),
            reading: "package".to_owned(),
            tj_max_celsius: Some(110.0),
            tcc_offset_kelvin: Some(tcc_offset),
            throttle_celsius: Some(110.0 - tcc_offset),
            module: hwcockpit_ipc::ModuleInfo {
                name: "IntelMSR".to_owned(),
                release: "0.2.11".to_owned(),
                file: None,
                sha256: None,
            },
            power: Some("cpu/0/power/package".to_owned()),
            cores: Vec::new(),
            chiplets: Vec::new(),
            voltages: Vec::new(),
            clocks: Vec::new(),
            loads: Vec::new(),
            core_classes: Vec::new(),
            power_limits: None,
            power_info: None,
            turbo_mhz: Vec::new(),
            limited_package: None,
            limited_cores: None,
            limited_memory: None,
            powers: Vec::new(),
            voltages_requested: false,
            regulator_core: None,
            regulator_soc: None,
            smu: None,
            telemetry: None,
            npu: None,
            particulars: None,
        }
    }

    /// The offset is named where there is one, since it is where the
    /// throttle point comes from.
    #[test]
    fn a_processor_says_where_it_throttles() {
        let with = processor(&a_processor(18.0));
        assert!(with.contains("TCC-Offset 18 K"), "{with}");
        assert!(with.contains("Drosselpunkt 92 °C"), "{with}");
        let without = processor(&a_processor(0.0));
        assert!(without.ends_with("TjMax 110 °C)"), "{without}");

        let mut zen = a_processor(0.0);
        zen.tj_max_celsius = None;
        zen.throttle_celsius = None;
        assert!(processor(&zen).contains("Grenze nicht gemeldet"));
    }

    /// ADR-0172: on an AMD part whose limit AMD states, the rule says that
    /// the figure is AMD's.
    #[test]
    fn the_rule_says_when_the_limit_is_amds_figure() {
        let stated = EmergencyInfo {
            sources: vec!["cpu/0/temp/tctl".to_owned()],
            enter_celsius: 89.0,
            exit_celsius: 79.0,
            hold_s: 10.0,
            basis: "stated".to_owned(),
            by_itself: None,
            bounds: None,
        };
        assert_eq!(
            emergency(&stated),
            "Übernahme ab 89 °C nach 10 s, zurück unter 79 °C (Grenze laut AMD für dieses Modell)"
        );
    }

    /// ADR-0142: the two bases that came with it. Where the firmware
    /// throttles early the rule says how near the limit it is; where
    /// somebody set it, that - and where it would enter by itself.
    #[test]
    fn the_rule_says_when_it_is_near_the_limit_and_when_it_was_set() {
        let near = EmergencyInfo {
            sources: vec!["cpu/0/temp/package".to_owned()],
            enter_celsius: 105.0,
            exit_celsius: 95.0,
            hold_s: 10.0,
            basis: "near_limit".to_owned(),
            by_itself: None,
            bounds: None,
        };
        assert_eq!(
            emergency(&near),
            "Übernahme ab 105 °C nach 10 s, zurück unter 95 °C (5 °C unter der Grenze der CPU)"
        );

        let set = EmergencyInfo {
            enter_celsius: 98.0,
            exit_celsius: 86.0,
            hold_s: 20.0,
            basis: "set".to_owned(),
            by_itself: Some(hwcockpit_ipc::EmergencyByItself {
                enter_celsius: 105.0,
                exit_celsius: 95.0,
                hold_s: 10.0,
                basis: "near_limit".to_owned(),
            }),
            ..near.clone()
        };
        assert_eq!(
            emergency(&set),
            "Übernahme ab 98 °C nach 20 s, zurück unter 86 °C (eingestellt; von selbst ab 105 °C)"
        );
        // An answer without what the rule does by itself still says that
        // it was set.
        let bare = EmergencyInfo {
            by_itself: None,
            ..set
        };
        assert!(
            emergency(&bare).ends_with("(eingestellt)"),
            "{}",
            emergency(&bare)
        );
    }

    #[test]
    fn the_rule_says_its_thresholds_and_their_basis() {
        let rule = EmergencyInfo {
            sources: vec!["cpu/0/temp/package".to_owned()],
            enter_celsius: 92.0,
            exit_celsius: 82.0,
            hold_s: 3.0,
            basis: "throttle".to_owned(),
            by_itself: None,
            bounds: None,
        };
        assert_eq!(
            emergency(&rule),
            "Übernahme ab 92 °C nach 3 s, zurück unter 82 °C (Drosselpunkt der CPU)"
        );
    }

    /// A rule without a hold takes over "sofort", and no "nach" stands
    /// before the word: the window's sentence read "nach sofort" for such a
    /// rule until 2026-10-12, and this line "nach 0 s".
    #[test]
    fn a_rule_without_a_hold_takes_over_at_once() {
        let rule = EmergencyInfo {
            sources: vec!["cpu/0/temp/package".to_owned()],
            enter_celsius: 92.0,
            exit_celsius: 82.0,
            hold_s: 0.0,
            basis: "throttle".to_owned(),
            by_itself: None,
            bounds: None,
        };
        let said = emergency(&rule);
        assert_eq!(
            said,
            "Übernahme ab 92 °C sofort, zurück unter 82 °C (Drosselpunkt der CPU)"
        );
        assert!(!said.contains("nach"), "{said}");
    }

    #[test]
    fn contents_are_counted_in_german() {
        let mut config = Config::default();
        assert_eq!(
            contents(&config),
            "1 Profil, keine Kurve, keine eigenen Sensoren, aktiv: Standard"
        );
        config.active_profile = None;
        config.curves.push(hwcockpit_config::CurveDef::Flat {
            id: "a".to_owned(),
            name: "A".to_owned(),
            profile: "standard".to_owned(),
            percent: 40.0,
            output: hwcockpit_config::Output::Percent,
        });
        config.curves.push(hwcockpit_config::CurveDef::Flat {
            id: "b".to_owned(),
            name: "B".to_owned(),
            profile: "standard".to_owned(),
            percent: 60.0,
            output: hwcockpit_config::Output::Percent,
        });
        assert_eq!(
            contents(&config),
            "1 Profil, 2 Kurven, keine eigenen Sensoren, kein Profil aktiv"
        );
    }

    /// ADR-0269: a refused library is said by what helps, as
    /// the window says it - the command that installs PawnIO again for the
    /// replaced file and the older library, an update of HardwareCockpit and not
    /// that command for a certificate this build does not know yet.
    #[test]
    fn a_refused_library_is_said_by_what_helps() {
        for code in ["driver_untrusted", "driver_library_outdated"] {
            assert!(
                warning(code).ends_with("hwcockpit driver install"),
                "{}",
                warning(code)
            );
        }
        let renewed = warning("driver_certificate_new");
        assert!(
            renewed.ends_with("Abhilfe: HardwareCockpit aktualisieren."),
            "{renewed}"
        );
        assert!(!renewed.contains("hwcockpit driver install"), "{renewed}");
        assert!(warning("driver_library_outdated").contains("Erneuern mit:"));
    }

    #[test]
    fn known_codes_become_sentences() {
        assert!(warning("no_mainboard_chip").contains("Mainboard-Chip"));
        assert!(warning("emergency_unarmed").contains("Notfallregel"));
        assert!(warning("unguarded").contains("Wächter"));
        assert!(warning("data_directory_unsafe").contains("Administrator"));
        let output = "lpc/nct6798d/control/2";
        assert_eq!(reason("curve", Some(40.0), output), "Kurve");
        assert_eq!(reason("manual", Some(40.0), output), "Fester Wert");
        // ADR-0223, as the window says them.
        assert_eq!(reason("undriveable", None, output), "nicht steuerbar");
        assert_eq!(
            reason("undriveable", Some(100.0), output),
            "nicht steuerbar – volle Drehzahl"
        );
        // Reached by neither the hand-back nor full speed (found on
        // 2026-11-20).
        assert_eq!(
            reason("undriveable_unreached", None, "gpu/nvidia/0/cooler/0"),
            "nicht steuerbar – nicht erreicht"
        );
        assert_eq!(
            reason("source_lost", None, output),
            "Notfallregel ohne Messwert – BIOS regelt selbst"
        );
        assert_eq!(
            reason("source_lost", Some(100.0), "hid/arctic/0/control/1"),
            "Notfallregel ohne Messwert – volle Drehzahl"
        );
        assert!(undriveable(&[output.to_owned()]).starts_with("lpc/nct6798d/control/2 - "));
        assert_eq!(reason("all_full", Some(100.0), output), "auf Wunsch 100 %");
        // ADR-0255, as the window says it.
        assert_eq!(
            reason("stall_full", Some(100.0), output),
            "Pumpe oder CPU-Lüfter steht – volle Drehzahl"
        );
        assert_eq!(
            reason("stall_full", None, "hid/arctic/0/control/1"),
            "Pumpe oder CPU-Lüfter steht – Gerät regelt selbst"
        );
        assert_eq!(reason("calibration", Some(40.0), output), "Kalibrierung");
        assert!(calibration_problem("never_turned").contains("100 %"));
        assert_eq!(calibration_problem("brand_new_reason"), "brand_new_reason");
    }

    /// A status as `system.status` carries it, held for `holding`.
    fn a_status(holding: Option<&str>) -> SystemStatus {
        SystemStatus {
            regulating: false,
            holding: holding.map(str::to_owned),
            emergency: false,
            emergency_state: "armed".to_owned(),
            emergency_controls: Some(0),
            emergency_devices: Vec::new(),
            uptime_s: 0,
            cycles: 0,
            active_profile: None,
            config_sealed: None,
            config_too_new: None,
            busy: Vec::new(),
            unchecked: Vec::new(),
            uncheckable: Vec::new(),
            awaiting_consent: Vec::new(),
            unproven: Vec::new(),
            frozen: Vec::new(),
            undriveable: Vec::new(),
            all_full: false,
            alarms: Vec::new(),
            process_memory_bytes: None,
        }
    }

    #[test]
    fn a_held_loop_says_what_is_holding_it() {
        let holding = a_status(Some("no_writable_control"));
        assert!(regulating(&holding).contains("Messwerte"));

        let unassigned = a_status(Some("nothing_assigned"));
        assert!(regulating(&unassigned).contains("zugeordnet"));

        let running = SystemStatus {
            regulating: true,
            ..a_status(None)
        };
        assert_eq!(regulating(&running), "regelt");

        // The emergency rule outranks everything else that could be said.
        let emergency = SystemStatus {
            regulating: true,
            emergency: true,
            emergency_state: "active".to_owned(),
            ..running
        };
        assert!(regulating(&emergency).contains("Notfall"));
    }

    /// ADR-0062 and ADR-0231: the status says a sealed configuration in the
    /// window's words - a damaged file, a file of a newer version with and
    /// without the copy kept before the change, and a code this build does
    /// not know as damaged - and nothing where the file can be written.
    #[test]
    fn a_sealed_configuration_is_said_with_its_way_out() {
        assert_eq!(config_sealed(&a_status(None)), None);
        let damaged = SystemStatus {
            config_sealed: Some("unreadable".to_owned()),
            ..a_status(None)
        };
        let said = config_sealed(&damaged).expect("said");
        assert!(said.starts_with("Konfiguration nicht lesbar – "), "{said}");
        assert!(said.contains("hwcockpit config backups"), "{said}");
        assert!(said.contains("hwcockpit config reload"), "{said}");
        let unknown = SystemStatus {
            config_sealed: Some("something_new".to_owned()),
            ..a_status(None)
        };
        assert_eq!(config_sealed(&unknown), Some(said));

        let too_new = |kept: Option<u64>| SystemStatus {
            config_sealed: Some("too_new".to_owned()),
            config_too_new: Some(hwcockpit_ipc::ConfigTooNew {
                found: 2,
                known: 1,
                kept,
                kept_format: kept.map(|_| 1),
            }),
            ..a_status(None)
        };
        let kept = config_sealed(&too_new(Some(1_800_000_000))).expect("said");
        assert!(
            kept.starts_with("Konfiguration einer neueren Version – "),
            "{kept}"
        );
        assert!(
            kept.contains("(Format 2); diese Version kennt Format 1"),
            "{kept}"
        );
        assert!(kept.contains(&moment(1_800_000_000)), "{kept}");
        assert!(kept.contains("hwcockpit config backups"), "{kept}");
        let none = config_sealed(&too_new(None)).expect("said");
        assert!(
            none.ends_with("installiere die neuere Version wieder."),
            "{none}"
        );
    }

    /// An alarm as `system.status` carries it (ADR-0105), raised at `since`.
    fn an_alarm(id: u64, code: &str, priority: &str, state: &str, since: u64) -> Alarm {
        Alarm {
            id,
            code: code.to_owned(),
            priority: priority.to_owned(),
            state: state.to_owned(),
            since,
            cleared: None,
            source: Some("lpc/nct6798d/control/2".to_owned()),
            duty: None,
            start: None,
            held_s: None,
            unreturned: false,
            unreached: false,
        }
    }

    #[test]
    fn no_alarm_is_said_as_none() {
        // Said rather than left out: "Alarme: keine" is an answer, and a
        // status without the line would leave the question open.
        assert_eq!(alarm_counts(&[]), "keine");
    }

    #[test]
    fn the_counts_split_the_list_without_counting_one_alarm_twice() {
        let alarms = [
            an_alarm(1, "pump_stopped", "high", "active_unacknowledged", 0),
            an_alarm(2, "emergency", "high", "cleared_unacknowledged", 0),
            an_alarm(3, "fan_stopped", "medium", "active_acknowledged", 0),
        ];
        assert_eq!(
            alarm_counts(&alarms),
            "2 Alarme – noch nicht quittiert; 1 Alarm offen – quittiert, besteht aber noch"
        );
        assert_eq!(
            alarm_counts(&alarms[2..]),
            "1 Alarm offen – quittiert, besteht aber noch"
        );
        assert_eq!(alarm_counts(&alarms[..1]), "1 Alarm – noch nicht quittiert");

        let acknowledged = [
            an_alarm(4, "fan_stopped", "medium", "active_acknowledged", 0),
            an_alarm(5, "pump_stopped", "high", "active_acknowledged", 0),
        ];
        assert_eq!(
            alarm_counts(&acknowledged),
            "2 Alarme offen – quittiert, bestehen aber noch"
        );
    }

    #[test]
    fn an_alarm_says_priority_what_where_since_and_whether_it_was_seen() {
        let pump = an_alarm(4, "pump_stopped", "high", "active_unacknowledged", 1_000);
        assert_eq!(
            alarm(&pump, 126_000),
            "HOCH – Pumpe „lpc/nct6798d/control/2“ steht still, seit 2 min 5 s, nicht quittiert"
        );

        let fan = an_alarm(5, "fan_stopped", "medium", "active_acknowledged", 0);
        assert!(alarm(&fan, 45_000).ends_with("seit 45 s, quittiert"));
    }

    #[test]
    fn a_cleared_alarm_says_when_it_ended() {
        let mut over = an_alarm(6, "emergency", "high", "cleared_unacknowledged", 0);
        over.source = None;
        over.cleared = Some(20_000);
        assert_eq!(
            alarm(&over, 60_000),
            "HOCH – Notfall – alle geregelten Lüfter auf 100 % oder zurück bei ihrem Gerät, beendet vor 40 s, nicht quittiert"
        );
    }

    /// The identifier stands where the window's title has the name, and
    /// behind a title that has no place for one. A title that would need a
    /// name the service did not send keeps the words it had before.
    #[test]
    fn an_alarm_names_its_output_where_the_window_s_title_names_it() {
        let state = "active_unacknowledged";
        let said = |code: &str| alarm(&an_alarm(12, code, "medium", state, 0), 0);
        assert!(said("fan_stopped").contains("Lüfter „lpc/nct6798d/control/2“ steht still"));
        assert!(said("sensor_failed").contains("Kurve von „lpc/nct6798d/control/2“ ohne Messwert"));
        assert!(
            said("foreign_writer")
                .contains("Ein anderes Programm steuert „lpc/nct6798d/control/2“")
        );
        assert!(
            said("emergency_source_lost")
                .contains("Notfallregel ohne Messwert (lpc/nct6798d/control/2)")
        );
        assert!(said("brand_new").contains("brand_new (lpc/nct6798d/control/2)"));
        // A held bus names its source, a backend's prefix (ADR-0220).
        let mut held = an_alarm(14, "bus_held", "high", state, 0);
        held.source = Some("lpc/nct6798d".to_owned());
        assert!(alarm(&held, 0).starts_with("HOCH – Zugang zu „lpc/nct6798d“ blockiert, "));

        let unnamed = |code: &str| {
            let mut bare = an_alarm(13, code, "medium", state, 0);
            bare.source = None;
            alarm(&bare, 0)
        };
        assert!(unnamed("pump_stopped").contains("– Pumpe steht still,"));
        assert!(unnamed("fan_stopped").contains("– Lüfter steht still,"));
        assert!(unnamed("sensor_failed").contains("– Kurve ohne Messwert,"));
        assert!(
            unnamed("foreign_writer").contains("– Ein anderes Programm steuert einen Ausgang,")
        );
        assert!(unnamed("bus_held").contains("– Hardwarezugang blockiert,"));
        // ADR-0223.
        assert!(unnamed("control_undriveable").contains("– Ausgang nicht steuerbar,"));
        assert!(unnamed("state_unreadable").contains("Gespeicherter Hardwarezustand unlesbar"));
    }

    /// What this program says where the window's catalogue said the same,
    /// under what says it here - a constant by its name, a sentence by the
    /// call that words it -, as it read on 2026-11-14 (the proof run's two
    /// texts of a hand-back to a device as they read on 2026-11-20, with
    /// ADR-0254's half): whole, or - for the
    /// list of the event log, the stale mark's legend and the disabled start
    /// type, which this program leads in with words of its own - the part
    /// the window said. A text the tests write out beside what says it is
    /// not repeated here.
    const WINDOW_SAID: [(&str, &str); 101] = [
        (
            "AF_RISK",
            "HardwareCockpit fragt die Drehzahl bei einer Methode der Firmware ab, deren Code auf diesem Modell niemand geprüft hat. Auf dem einen geprüften Modell setzt dieselbe Methode für andere Kennungen einen Wert oder übergibt den Aufruf an den Systemverwaltungsmodus der Firmware. HardwareCockpit fragt nur feste Kennungen der Lüfter ab und setzt selbst nichts. Was diese Firmware mit ihnen tut, ist nicht geprüft.",
        ),
        (
            "AF_UNTIL",
            "bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet",
        ),
        ("AF_UNTIL_LISTED", "bis der Dienst neu startet"),
        (
            "CALIBRATE_FIRST_WHY",
            "Bis eine Kalibrierung gezeigt hat, dass der Lüfter dem Ausgang folgt, behält das Mainboard ihn.",
        ),
        ("CALIBRATE_TITLE", "Lüfter kalibrieren"),
        (
            "CALIBRATION_LOUD",
            "Der Lüfter dreht dabei hörbar hoch und bleibt zwischendurch stehen. Das dauert einige Minuten.",
        ),
        (
            "CALIBRATION_WHAT",
            "HardwareCockpit fährt diesen Ausgang einmal von 100 % bis zum Stillstand herunter und wieder an.",
        ),
        (
            "CARD_REFUSED",
            "Den Lüfter einer Grafikkarte kalibriert und erkennt HardwareCockpit nicht: Die Karte regelt ihn selbst, hält ihn über ihrem eigenen Minimum und kann ihn nicht anhalten.",
        ),
        ("COLUMN_DUTY", "Ansteuerung"),
        ("COLUMN_ID", "Kennung"),
        ("COLUMN_NAME", "Name"),
        ("COLUMN_VALUE", "Aktuell"),
        (
            "CONSENT_QUESTION",
            "Dieser Chip wird über seinen Embedded Controller angesteuert und ist auf keinem Gerät geprüft. Übernehmen?",
        ),
        (
            "CONSENT_WAITING",
            "Dieser Chip wird über seinen Embedded Controller angesteuert und ist auf keinem Gerät geprüft. Bis jemand der Übernahme zustimmt, behält das Mainboard ihn.",
        ),
        (
            "EC_RISK",
            "Der Embedded Controller gehört der Firmware. HardwareCockpit liest ihn ohne deren Sperre, denn die ist unter Windows nicht erreichbar. Greift die Firmware im selben Moment zu, kann sie oder HardwareCockpit einen falschen Wert lesen oder schreiben. HardwareCockpit selbst liest nur. Auf dieser Platine ist das nicht geprüft.",
        ),
        (
            "EVENT_LOG_ALWAYS",
            "Auch ausgeschaltet steht dort, was ein Administrator wiederfinden muss – etwa der Bericht zu einem Absturz, ein blockierter Hardwarezugang, ein zweiter Lauf des Dienstes.",
        ),
        (
            "EVENT_LOG_REST",
            "Alles Übrige steht weiterhin nur in der Protokolldatei.",
        ),
        (
            "EVENT_LOG_WHAT",
            "Dorthin gehen nur die wenigen Ereignisse, die ein Administrator wissen muss – etwa ein Dienst, der nicht startet, eine Notfallregel, die greift und wieder endet, eine gescheiterte Rückgabe, eine unlesbare Konfiguration oder ein Absturz im Dienst.",
        ),
        (
            "HANDED_BACK",
            "Der Lüfter ist wieder bei seiner vorherigen Regelung. Gespeichert wurde nichts.",
        ),
        (
            "LOG_NO_FILE",
            "Der Dienst schreibt zurzeit keine Protokolldatei: Er konnte seinen Datenordner nicht absichern – etwa, weil er ohne Administratorrechte gestartet wurde.",
        ),
        ("NONE_FOLLOWED", "Kein Drehzahlsensor ist gefolgt."),
        (
            "NONE_FOLLOWED_ASK",
            "Hängt an diesem Anschluss ein Lüfter mit Drehzahlsignal?",
        ),
        ("OUTPUT", "Ausgang"),
        ("OUTPUTS", "Ausgänge"),
        (
            "PROVE_FIRST_WHY",
            "Dieses Gerät wird nach den Angaben einer Vorlage angesteuert und ist auf keinem Gerät geprüft. Bis „Schreiben nachweisen“ hier bestanden ist, regelt es diesen Ausgang selbst.",
        ),
        ("RESULT_START", "Läuft an aus dem Stand ab"),
        ("RESULT_STOP", "Bleibt stehen bei"),
        ("RULE_UNARMED", "nicht bereit – sie hat keine Quelle"),
        (
            "SERVICE_BIOS",
            "Das BIOS steuert alle Lüfter – HardwareCockpit regelt und überwacht nicht.",
        ),
        (
            "SEVERAL_FOLLOWED",
            "Mehrere Drehzahlsensoren sind gefolgt – vermutlich ein Y-Kabel:",
        ),
        (
            "SMU_RISK",
            "Um die Tabelle zu lesen, schickt HardwareCockpit der Verwaltungseinheit des Prozessors bei jeder Messung einen Befehl – über ein Postfach, das auch Tuning-Programme benutzen. HardwareCockpit nimmt dafür die gemeinsame Sperre und sendet nur die festen Befehle, die die Tabelle anfordern. Ein Programm, das die Sperre nicht nimmt, kann dazwischenkommen: Dann läuft sein Befehl mit HardwareCockpits Argumenten oder HardwareCockpits Befehl mit seinen. Welcher Wert wo in der Tabelle steht, hat AMD nicht veröffentlicht; auf diesem Prozessor ist das nicht geprüft.",
        ),
        (
            "SMU_UNTIL",
            "bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet",
        ),
        (
            "STALE_LEGEND",
            "? – Veralteter Wert: die Quelle liefert keine gültigen Messwerte mehr. Gezeigt wird der letzte; eine Kurve auf diesem Sensor ist in ihrem Fehlerverhalten.",
        ),
        ("START_AUTOMATIC", "Der Dienst startet mit Windows."),
        (
            "START_DISABLED",
            "Der Dienst lässt sich nicht starten, bis der Starttyp wieder geändert ist",
        ),
        ("START_TYPE_AUTOMATIC", "Automatisch"),
        ("START_TYPE_DISABLED", "Deaktiviert"),
        ("START_TYPE_MANUAL", "Manuell"),
        ("STILL_WHY", "steht seit 10 min, obwohl die Last schwankte"),
        (
            "UNPROVEN_REFUSED",
            "Dieses Gerät ist auf diesem Rechner noch nicht nachgewiesen. Bis „Schreiben nachweisen“ bestanden ist, schreibt HardwareCockpit nur für diesen Nachweis darauf.",
        ),
        (
            "UNREACHABLE",
            "Der Dienst läuft nicht oder ist nicht erreichbar.",
        ),
        (
            "WHICH_TACHOMETER",
            "Welcher Drehzahlsensor gehört zu diesem Lüfter? Ohne Angabe misst der Dienst nicht.",
        ),
        (
            "af_changed(false)",
            "HardwareCockpit fragt die Firmware nicht mehr nach den Lüftern.",
        ),
        (
            "af_changed(true)",
            "Die Lüfter werden jetzt über die Firmware gelesen.",
        ),
        (
            "af_state(no_interface, Some(\"access_denied\"))",
            "Die Schnittstelle der Firmware ließ sich nicht öffnen: Windows hat den Zugriff verweigert.",
        ),
        (
            "af_state(no_interface, Some(\"failed\"))",
            "Die Schnittstelle der Firmware ließ sich nicht öffnen – HardwareCockpit fragt nichts.",
        ),
        (
            "af_state(no_interface, Some(\"no_class\"))",
            "Diese Firmware bietet keine Schnittstelle für die Lüfter an – HardwareCockpit fragt nichts.",
        ),
        (
            "af_state(no_interface, Some(\"no_instance\"))",
            "Die Schnittstelle der Firmware gehört hier zu einem anderen Gerät – HardwareCockpit fragt nichts.",
        ),
        (
            "af_state(off, None)",
            "Aus – HardwareCockpit fragt die Firmware nicht nach den Lüftern.",
        ),
        (
            "af_state(reading, None)",
            "Ein – die Lüfter werden gelesen.",
        ),
        (
            "af_state(stopped, failed, false)",
            "Angehalten: Die Firmware hat die Abfrage mehrmals abgelehnt. HardwareCockpit fragt sie nicht mehr, bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet.",
        ),
        (
            "af_state(stopped, failed, true)",
            "Angehalten: Die Firmware hat die Abfrage mehrmals abgelehnt. HardwareCockpit fragt sie nicht mehr, bis der Dienst neu startet.",
        ),
        (
            "af_state(stopped, no_answer, false)",
            "Angehalten: Die Firmware hat mehrmals nicht rechtzeitig geantwortet. HardwareCockpit fragt sie nicht mehr, bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet.",
        ),
        (
            "af_state(stopped, no_answer, true)",
            "Angehalten: Die Firmware hat mehrmals nicht rechtzeitig geantwortet. HardwareCockpit fragt sie nicht mehr, bis der Dienst neu startet.",
        ),
        (
            "af_state(unlisted, None)",
            "Kein ASUS-Rechner – HardwareCockpit fragt die Firmware nie nach den Lüftern.",
        ),
        (
            "ec_changed(false)",
            "HardwareCockpit spricht den Embedded Controller nicht mehr an.",
        ),
        (
            "ec_changed(true)",
            "Der Embedded Controller wird jetzt gelesen.",
        ),
        (
            "ec_state(no_driver, None)",
            "Ein, aber nicht lesbar: Der Treiber PawnIO oder sein Modul für den Embedded Controller steht nicht zur Verfügung.",
        ),
        (
            "ec_state(off, None)",
            "Aus – HardwareCockpit spricht den Embedded Controller nicht an.",
        ),
        (
            "ec_state(reading, None)",
            "Ein – die Sensoren werden gelesen.",
        ),
        (
            "ec_state(stopped, Some(\"bank_not_restored\"))",
            "Angehalten: HardwareCockpit konnte die Registerbank des Embedded Controllers nicht zurückstellen und spricht ihn nicht mehr an, bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet.",
        ),
        (
            "ec_state(stopped, Some(\"no_answer\"))",
            "Angehalten: Der Embedded Controller hat mehrmals nicht geantwortet. HardwareCockpit spricht ihn nicht mehr an, bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet.",
        ),
        (
            "ec_state(unlisted, None)",
            "Für diese Platine ist keine Belegung des Embedded Controllers bekannt – HardwareCockpit spricht ihn nie an.",
        ),
        (
            "event_log_changed(false)",
            "Ins Windows-Ereignisprotokoll schreibt HardwareCockpit nichts mehr.",
        ),
        (
            "event_log_changed(true)",
            "Das Windows-Ereignisprotokoll bekommt jetzt die wichtigen Ereignisse.",
        ),
        (
            "proof_part(before, chip)",
            "Das Mainboard regelt den Ausgang – HardwareCockpit sieht zu.",
        ),
        (
            "proof_part(before, device)",
            "Das Gerät regelt den Ausgang – HardwareCockpit sieht zu.",
        ),
        (
            "proof_part(driven, chip)",
            "Übernommen und gefahren – die Drehzahl muss deutlich folgen.",
        ),
        (
            "proof_part(handing_back, chip)",
            "Zurückgegeben – jedes gesicherte Byte wird geprüft.",
        ),
        (
            "proof_part(handing_back, device)",
            "Zurückgegeben – das Gerät bekommt zurück, was es vorher hielt (ein Kanal des Arctic-Lüftercontrollers, der unter 50 % stand: 50 %).",
        ),
        (
            "proof_part(returning, chip)",
            "Das Mainboard regelt wieder – die Drehzahl muss zurückkehren.",
        ),
        (
            "proof_part(returning, device)",
            "Das Gerät regelt wieder – die Drehzahl muss zurückkehren.",
        ),
        (
            "proof_passed_why(chip)",
            "Auf diesem Rechner ist das Schreiben dieses Chips damit nachgewiesen: keine Marke „Chip ungeprüft“, und seine Ausgänge werden ohne Kalibrierung geregelt.",
        ),
        (
            "proof_passed_why(device)",
            "Auf diesem Rechner ist das Schreiben an diesem Gerät damit nachgewiesen: keine Marke „Gerät ungeprüft“, und HardwareCockpit regelt seine Ausgänge, wie das Profil es verlangt.",
        ),
        (
            "proof_problem(did_not_move, chip)",
            "Die Drehzahl ist dem Ausgang nicht deutlich gefolgt, oder in die falsche Richtung. Der Chip bleibt ungeprüft.",
        ),
        (
            "proof_problem(did_not_move, device)",
            "Die Drehzahl ist dem Ausgang nicht deutlich gefolgt, oder in die falsche Richtung. Das Gerät bleibt ungeprüft.",
        ),
        (
            "proof_problem(did_not_return, chip)",
            "Nach der Rückgabe ist die Drehzahl nicht zurückgekehrt – das Mainboard hat den Ausgang offenbar nicht wieder übernommen. Der Chip bleibt ungeprüft.",
        ),
        (
            "proof_problem(did_not_return, device)",
            "Nach der Rückgabe ist die Drehzahl nicht zurückgekehrt – das Gerät hat den Ausgang offenbar nicht wieder übernommen. Das Gerät bleibt ungeprüft.",
        ),
        (
            "proof_problem(not_as_found, chip)",
            "Nach der Rückgabe stand nicht jedes gesicherte Byte wieder in seinem Register. Der Chip bleibt ungeprüft – das Protokoll hilft dem Projekt.",
        ),
        (
            "proof_problem(not_as_found, device)",
            "Nach der Rückgabe hielt das Gerät nicht wieder, was es vorher hielt (ein Kanal des Arctic-Lüftercontrollers, der unter 50 % stand: 50 %). Das Gerät bleibt ungeprüft – das Protokoll hilft dem Projekt.",
        ),
        (
            "proof_problem(not_stored, chip)",
            "Bestanden, aber der Nachweis ließ sich nicht speichern – die Marke bleibt.",
        ),
        (
            "proof_refused(driven, chip)",
            "Diesen Ausgang regelt gerade ein Profil. Der Nachweis sieht zu, wie das Mainboard ihn zurücknimmt – stelle ihn im Profil zuerst auf BIOS.",
        ),
        (
            "proof_refused(driven, device)",
            "Diesen Ausgang regelt gerade ein Profil. Der Nachweis sieht zu, wie das Gerät ihn zurücknimmt – stelle ihn im Profil zuerst auf „Gerät“.",
        ),
        (
            "proof_refused(foreign, chip)",
            "Ein anderes Programm schreibt gerade auf diesen Ausgang – so lässt sich nichts nachweisen.",
        ),
        (
            "proof_refused(no_chip, chip)",
            "Dieser Ausgang gehört zu keinem Mainboard-Chip – nachgewiesen wird ein Chip.",
        ),
        (
            "proof_refused(not_ready, chip)",
            "Der Dienst hat die Messwerte noch nicht beisammen – versuche es gleich noch einmal.",
        ),
        (
            "proof_refused(pump_runs_high, chip)",
            "Eine Pumpe wird nur nach oben gefahren, und diese läuft schon hoch. Weise den Chip an einem anderen Ausgang nach.",
        ),
        (
            "proof_refused(pump_runs_high, device)",
            "Eine Pumpe wird nur nach oben gefahren, und diese läuft schon hoch. Weise das Gerät an einem anderen Ausgang nach.",
        ),
        (
            "smu_changed(false)",
            "HardwareCockpit sendet der SMU nichts mehr.",
        ),
        ("smu_changed(true)", "Die SMU-Tabelle wird jetzt gelesen."),
        (
            "smu_state(implausible, Some(\"memory_clock\"))",
            "Ein, aber verworfen: Der Speichertakt in der Tabelle ist nicht die Hälfte der Geschwindigkeit, die die Firmware für die Speichermodule nennt. Die Tabelle ist anders aufgebaut, als HardwareCockpit annimmt – angezeigt wird nichts davon.",
        ),
        (
            "smu_state(implausible, Some(\"memory_speed_unknown\"))",
            "Ein, aber verworfen: Die Firmware nennt keine eindeutige Geschwindigkeit der Speichermodule. Ohne sie lässt sich nicht prüfen, ob die Tabelle so aufgebaut ist, wie HardwareCockpit annimmt – angezeigt wird nichts davon.",
        ),
        (
            "smu_state(no_driver, None)",
            "Ein, aber nicht lesbar: Der Treiber PawnIO oder sein Modul für die SMU steht nicht zur Verfügung.",
        ),
        (
            "smu_state(off, None)",
            "Aus – HardwareCockpit sendet der SMU nichts.",
        ),
        (
            "smu_state(reading, None)",
            "Ein – die Tabelle wird gelesen.",
        ),
        (
            "smu_state(stopped, Some(\"code_name\"))",
            "Angehalten: Das Modul für die SMU hält den Prozessor für einen anderen. HardwareCockpit sendet der SMU nichts, bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet.",
        ),
        (
            "smu_state(stopped, Some(\"no_table\"))",
            "Angehalten: Die Tabelle ließ sich mehrmals nicht lesen. HardwareCockpit sendet der SMU nichts mehr, bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet.",
        ),
        (
            "smu_state(stopped, Some(\"version_moved\"))",
            "Angehalten: Die Tabelle hat während des Betriebs ihre Version gewechselt. HardwareCockpit sendet der SMU nichts mehr, bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet.",
        ),
        (
            "smu_state(unknown_version, None)",
            "Ein, aber nicht gelesen: Den Aufbau dieser Version der Tabelle kennt HardwareCockpit nicht. HardwareCockpit sendet der SMU nichts mehr, bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet.",
        ),
        (
            "smu_state(unlisted, None)",
            "Für diesen Prozessor ist kein Aufbau der SMU-Tabelle bekannt – HardwareCockpit fragt die SMU nie.",
        ),
        (
            "too_new(None)",
            "Die Datei stammt aus einer neueren HardwareCockpit-Version. Aktualisiere HardwareCockpit, um sie zu importieren.",
        ),
    ];

    /// Fails unless `text` is what the window's catalogue said, as
    /// [`WINDOW_SAID`] holds it under `key`.
    #[track_caller]
    fn held(key: &str, text: &str) {
        let Some((_, said)) = WINDOW_SAID.iter().find(|(held, _)| *held == key) else {
            panic!("{key} is not in WINDOW_SAID");
        };
        assert_eq!(text, *said, "{key} no longer says what the window said");
    }

    /// Every entry of [`WINDOW_SAID`] once, in order, so that a lookup
    /// finds the one meant.
    #[test]
    fn the_window_s_words_are_held_once_each() {
        assert!(WINDOW_SAID.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }

    /// What a proof run's refusals, endings and pass say, in the window's
    /// words (ADR-0173).
    #[test]
    fn a_proof_run_is_said_in_the_window_s_words() {
        for reason in [
            "no_chip",
            "driven",
            "foreign",
            "pump_runs_high",
            "not_ready",
        ] {
            let said =
                proof_refused(reason, Some(CHIP)).expect("words for every refusal of its own");
            held(&format!("proof_refused({reason}, chip)"), said);
            assert_eq!(proof_refused(reason, None), Some(said));
        }
        for code in [
            "did_not_move",
            "not_as_found",
            "did_not_return",
            "not_stored",
        ] {
            held(
                &format!("proof_problem({code}, chip)"),
                &proof_problem(code, CHIP),
            );
        }
        for code in ["before", "driven", "handing_back", "returning"] {
            let said = proof_part(code, CHIP).expect("words for every part");
            held(&format!("proof_part({code}, chip)"), said);
        }
        held("proof_passed_why(chip)", proof_passed_why(CHIP));
        assert_eq!(
            proof_passed(1180.0, 1840.4, 1176.0, CHIP),
            "1180 -> 1840 U/min, jedes Byte zurück, wieder bei 1176 U/min."
        );
        let waiting = awaiting_consent(&["lpc/nct6687d/control/0".to_owned()]);
        assert!(
            waiting.ends_with("(hwcockpit consent lpc/nct6687d)"),
            "{waiting}"
        );
        assert_eq!(
            proof_problem("cancelled", CHIP),
            calibration_problem("cancelled")
        );
    }

    /// A chip's output and a USB device's, as the proof's sentences tell
    /// them apart (ADR-0182).
    const CHIP: &str = "lpc/nct6687d/control/0";
    const DEVICE: &str = "hid/kraken-x/0/control/0";

    /// A proof run at a USB device's output is said of the device, in the
    /// window's words (ADR-0182): where the chip's sentences name
    /// the board, the chip or its bytes, the device's name the device; the
    /// rest are the chip's.
    #[test]
    fn a_device_s_proof_run_is_said_in_the_window_s_words() {
        // The parts: three of the device's own, and the driven one shared.
        for code in ["before", "handing_back", "returning"] {
            let said = proof_part(code, DEVICE).expect("words for every part");
            assert_ne!(Some(said), proof_part(code, CHIP), "{code}");
            assert!(said.contains("Gerät"), "{said}");
            held(&format!("proof_part({code}, device)"), said);
        }
        assert_eq!(proof_part("driven", DEVICE), proof_part("driven", CHIP));
        assert_eq!(proof_part("brand_new", DEVICE), None);

        // The endings: three of the device's own, the rest the chip's.
        for code in ["did_not_move", "not_as_found", "did_not_return"] {
            let said = proof_problem(code, DEVICE);
            assert!(said.contains("Das Gerät bleibt ungeprüft"), "{said}");
            assert!(
                !said.contains("Chip") && !said.contains("Mainboard"),
                "{said}"
            );
            held(&format!("proof_problem({code}, device)"), &said);
        }
        for code in ["not_stored", "cancelled", "brand_new"] {
            assert_eq!(
                proof_problem(code, DEVICE),
                proof_problem(code, CHIP),
                "{code}"
            );
        }

        // The pass.
        held("proof_passed_why(device)", proof_passed_why(DEVICE));
        assert!(proof_passed_why(DEVICE).contains("„Gerät ungeprüft“"));
        assert_eq!(
            proof_passed(1180.0, 1840.4, 1176.0, DEVICE),
            "1180 -> 1840 U/min, dem Gerät zurückgegeben, wieder bei 1176 U/min."
        );

        // The refusals: the two that name the board or the chip, and the
        // mode the output is to be set to, which bears the device's word.
        let driven = proof_refused("driven", Some(DEVICE)).expect("words for it");
        let mode = format!("„{}“", keeper_of(DEVICE));
        assert!(driven.contains(&mode), "{driven}");
        held("proof_refused(driven, device)", driven);
        let pump = proof_refused("pump_runs_high", Some(DEVICE)).expect("words for it");
        held("proof_refused(pump_runs_high, device)", pump);
        for reason in ["no_chip", "foreign", "not_ready"] {
            assert_eq!(
                proof_refused(reason, Some(DEVICE)),
                proof_refused(reason, Some(CHIP)),
                "{reason}"
            );
        }
        // Read off the data the service sends with the refusal.
        let refused = refusal(&RpcError::with_data(
            hwcockpit_ipc::error_code::UNSUPPORTED,
            "unsupported",
            serde_json::json!({ "control": DEVICE, "reason": "pump_runs_high" }),
        ));
        assert_eq!(refused, pump);
    }

    /// The emergency's alarm says which fans are at 100 %, in the window's
    /// words and with the window's dash: the regulated ones (ADR-0028).
    ///
    /// One title since ADR-0139, because the service raises the alarm only
    /// while the rule holds outputs. For a day, 2026-10-12, a second one
    /// said the BIOS has the fans, for the alarm of a machine HardwareCockpit
    /// regulates nothing on; that alarm is gone, and its words with it.
    #[test]
    fn the_emergency_s_alarm_says_which_fans_are_at_full() {
        let mut holds = an_alarm(9, "emergency", "high", "active_unacknowledged", 0);
        holds.source = None;
        assert_eq!(
            alarm(&holds, 30_000),
            "HOCH – Notfall – alle geregelten Lüfter auf 100 % oder zurück bei ihrem Gerät, seit 30 s, nicht quittiert"
        );
    }

    /// ADR-0139, both cases as `status` prints them, for a rule that holds.
    /// With outputs at full everything is as before: the line "Regelung"
    /// says the emergency, the line "Notfallregel" the thresholds. With
    /// nothing to move the line "Regelung" says why nothing is regulated, as
    /// with a cool processor, and the line "Notfallregel" says the state.
    #[test]
    fn a_rule_that_holds_is_said_by_whether_it_moves_anything() {
        let thresholds = EmergencyInfo {
            sources: vec!["cpu/0/temp/package".to_owned()],
            enter_celsius: 92.0,
            exit_celsius: 82.0,
            hold_s: 10.0,
            basis: "throttle".to_owned(),
            by_itself: None,
            bounds: None,
        };
        let said = "Übernahme ab 92 °C nach 10 s, zurück unter 82 °C (Drosselpunkt der CPU)";

        let loud = SystemStatus {
            regulating: true,
            emergency: true,
            emergency_state: "active".to_owned(),
            emergency_controls: Some(4),
            ..a_status(None)
        };
        assert_eq!(
            regulating(&loud),
            "Notfallregel aktiv – alle geregelten Lüfter laufen auf 100 % oder sind zurück bei ihrem Gerät"
        );
        assert_eq!(rule(&thresholds, &loud), said);

        for (code, line) in [
            (
                "no_control",
                "nur Messwerte – diese Maschine meldet keinen Ausgang",
            ),
            (
                "nothing_assigned",
                "nur Messwerte – keinem Ausgang ist eine Kurve zugeordnet",
            ),
            ("released", "ans BIOS übergeben"),
        ] {
            let quiet = SystemStatus {
                emergency_state: "active".to_owned(),
                ..a_status(Some(code))
            };
            let regulation = regulating(&quiet);
            assert_eq!(regulation, line, "{code}");
            assert!(!regulation.contains("Notfall"), "{regulation}");
            assert_eq!(
                rule(&thresholds, &quiet),
                format!(
                    "bereit – Prozessor an der Notfallschwelle, auf diesem Rechner nichts zu \
                     bewegen; {said}"
                ),
                "{code}"
            );
        }

        // Armed, or without a reading: the thresholds and no more.
        assert_eq!(rule(&thresholds, &a_status(Some("no_control"))), said);
        let lost = SystemStatus {
            emergency_state: "source_lost".to_owned(),
            ..a_status(Some("no_control"))
        };
        assert_eq!(rule(&thresholds, &lost), said);
    }

    /// ADR-0139, with a service from before it, as `status` reads it
    /// (`main.rs` decides for such a status before a line is worded): the
    /// rule holds on a machine it regulates nothing on, and the older
    /// service calls that an emergency and lists its alarm. Neither is said.
    #[test]
    fn an_older_service_s_rule_that_moves_nothing_is_not_said_as_an_emergency() {
        let mut older = SystemStatus {
            emergency: true,
            emergency_state: "active".to_owned(),
            emergency_controls: None,
            ..a_status(Some("no_control"))
        };
        let mut raised = an_alarm(1, "emergency", "high", "active_unacknowledged", 0);
        raised.source = None;
        older.alarms = vec![raised];

        let read = older.with_the_emergency_decided();
        assert_eq!(
            regulating(&read),
            "nur Messwerte – diese Maschine meldet keinen Ausgang"
        );
        assert_eq!(alarm_counts(&read.alarms), "keine");
        assert!(read.holds_and_moves_nothing());
    }

    #[test]
    fn an_alarm_from_a_newer_service_is_shown_as_it_came() {
        // Codes and states are strings so that a later one reaches this
        // build as something to print (ADR-0086).
        let new = an_alarm(7, "brand_new", "urgent", "something_else", 0);
        let said = alarm(&new, 0);
        assert!(said.starts_with("URGENT – brand_new"), "{said}");
        assert!(said.ends_with("something_else"), "{said}");
    }

    #[test]
    fn a_clock_behind_the_service_reads_as_nought() {
        let ahead = an_alarm(8, "fan_stopped", "medium", "active_unacknowledged", 90_000);
        assert!(alarm(&ahead, 1_000).contains("seit 0 s"));
    }

    #[test]
    fn the_alarms_are_listed_in_the_order_of_the_window() {
        let alarms = [
            an_alarm(1, "fan_stopped", "medium", "cleared_unacknowledged", 50),
            an_alarm(2, "fan_stopped", "medium", "active_acknowledged", 40),
            an_alarm(3, "fan_stopped", "medium", "active_unacknowledged", 10),
            an_alarm(4, "pump_stopped", "high", "active_unacknowledged", 5),
            an_alarm(5, "sensor_failed", "medium", "active_unacknowledged", 30),
        ];
        let order: Vec<u64> = ordered(&alarms).iter().map(|alarm| alarm.id).collect();
        // Active before over, unseen before seen, high before medium, newest
        // first.
        assert_eq!(order, [4, 5, 3, 2, 1]);
    }

    #[test]
    fn rights_are_named_in_german() {
        assert_eq!(rights(&[Right::Read, Right::Operate]), "Lesen, Bedienen");
        assert_eq!(rights(&[]), "keine Rechte");
    }

    /* -----------------------------------------------------------------------
    The window's words (2026-10-12)

    Each test below says a text of this program as the window's catalogue
    said it on 2026-11-14: written out in the test where the test says
    it, and otherwise in [`WINDOW_SAID`], under what says it.

    A test that fails here has found what it is for: this program says
    the thing in other words than the window did, and either it follows
    the window again or the difference has to be decided.
    -------------------------------------------------------------------- */

    #[test]
    fn the_regulation_is_said_in_the_window_s_words() {
        let regulates = SystemStatus {
            regulating: true,
            ..a_status(None)
        };
        assert_eq!(regulating(&regulates), "regelt");

        for (code, said) in [
            (None, "angehalten"),
            (Some("starting"), "startet"),
            (
                Some("no_writable_control"),
                "nur Messwerte – kein Ausgang freigegeben",
            ),
            (
                Some("no_control"),
                "nur Messwerte – diese Maschine meldet keinen Ausgang",
            ),
            (
                Some("nothing_assigned"),
                "nur Messwerte – keinem Ausgang ist eine Kurve zugeordnet",
            ),
            (
                Some("emergency_unarmed"),
                "nur Messwerte – die Notfallregel hat keine Quelle",
            ),
            (
                Some("unguarded"),
                "nur Messwerte – eine Schutzfunktion des Dienstes fehlt",
            ),
            (
                Some("data_directory_unsafe"),
                "nur Messwerte – der Datenordner ist nicht abgesichert",
            ),
            (
                Some("state_unreadable"),
                "nur Messwerte – der gespeicherte Hardwarezustand ist unlesbar",
            ),
            (
                Some("emergency_source_lost"),
                "ans BIOS zurückgegeben – die Notfallregel hat keinen Messwert",
            ),
            (Some("released"), "ans BIOS übergeben"),
        ] {
            assert_eq!(regulating(&a_status(code)), said, "{code:?}");
        }
    }

    /// The service's own list of why nothing is regulated, read as text: the
    /// command line cannot call into the service, and what has to agree is
    /// the codes.
    const SERVICE_LOOP: &str = include_str!("../../../hwcockpitd/src/control.rs");

    /// The codes a function of the service's source hands out: every string
    /// in its body that is spelt like a code.
    fn codes_of(source: &'static str, function: &str) -> Vec<&'static str> {
        source
            .lines()
            .skip_while(|line| !line.contains(function))
            .take_while(|line| *line != "}")
            .flat_map(|line| line.split('"').skip(1).step_by(2))
            .filter(|word| {
                !word.is_empty()
                    && word
                        .chars()
                        .all(|letter| letter.is_ascii_lowercase() || letter == '_')
            })
            .collect()
    }

    /// No code the service sends for a loop that does not regulate is
    /// printed as it came. "nein (no_control)" was what the notebook's
    /// status said until 2026-10-12, and "nein (released)" what a machine
    /// said whose fans somebody had handed to the BIOS: both codes had been
    /// added to the service after this program's list was written. A code
    /// added there now fails here until it has words.
    #[test]
    fn every_reason_the_service_gives_for_not_regulating_has_words() {
        let mut codes = codes_of(SERVICE_LOOP, "fn holding(");
        // The function of the module, not the method of the same name
        // further up, which only calls it.
        codes.extend(codes_of(SERVICE_LOOP, "pub(crate) fn unarmed("));
        // What the board says before the first cycle
        // (`crates/hwcockpitd/src/ipc/board.rs`).
        codes.push("starting");
        // The two of ADR-0223, which the loop names by constants: a state
        // file that could not be read and every output with its board
        // for want of a source of the rule.
        for constant in ["STATE_UNREADABLE", "SOURCE_LOST"] {
            let declared = format!("pub(crate) const {constant}: &str = \"");
            let code = SERVICE_LOOP
                .lines()
                .find_map(|line| line.strip_prefix(declared.as_str()))
                .and_then(|rest| rest.split('"').next())
                .expect("the constant in the service's loop");
            codes.push(code);
        }
        for expected in [
            "state_unreadable",
            "emergency_source_lost",
            "released",
            "no_control",
            "no_writable_control",
            "nothing_assigned",
            "data_directory_unsafe",
            "unguarded",
            "emergency_unarmed",
        ] {
            assert!(codes.contains(&expected), "{expected} in {codes:?}");
        }
        for code in codes {
            let said = regulating(&a_status(Some(code)));
            assert_ne!(said, code, "the code is printed as it came");
            assert!(!said.contains(code), "{said}");
        }
    }

    /// A code from a newer service is still printed, as the code.
    #[test]
    fn a_reason_this_build_does_not_know_is_printed_as_it_stands() {
        assert_eq!(regulating(&a_status(Some("brand_new"))), "brand_new");
    }

    /// The emergency outranks the rest of the line, and says what the rule
    /// does in the clause of the window's band - "alle geregelten Lüfter"
    /// since 2026-10-12, when the band took that noun from the alarm's
    /// title; "Ausgänge" until then.
    ///
    /// One clause since ADR-0139: the second, for a machine HardwareCockpit
    /// regulates nothing on, went with the band such a machine no longer
    /// gets (`a_rule_that_holds_is_said_by_whether_it_moves_anything`
    /// above holds what the line says there now).
    #[test]
    fn the_emergency_on_the_line_of_the_regulation_is_said_as_the_band_says_it() {
        let mut status = a_status(None);
        status.regulating = true;
        status.emergency = true;
        status.emergency_state = "active".to_owned();
        status.emergency_controls = Some(3);
        let regulated = regulating(&status);
        assert_eq!(
            regulated,
            "Notfallregel aktiv – alle geregelten Lüfter laufen auf 100 % oder sind zurück bei ihrem Gerät"
        );
        assert!(!regulated.contains("Ausgänge"), "{regulated}");
    }

    #[test]
    fn the_reason_of_a_duty_is_said_in_the_window_s_words() {
        let board = "lpc/nct6798d/control/2";
        assert_eq!(reason("curve", Some(40.0), board), "Kurve");
        assert_eq!(reason("manual", Some(40.0), board), "Fester Wert");
        assert_eq!(reason("emergency", Some(100.0), board), "Notfall");
        assert_eq!(reason("calibration", Some(75.0), board), "Kalibrierung");

        assert_eq!(reason("hardware", None, board), "BIOS regelt selbst");
        assert_eq!(
            reason("blind", None, board),
            "Sensor ausgefallen – BIOS regelt selbst"
        );
        assert_eq!(
            reason("blind", Some(40.0), board),
            "Sensor ausgefallen – fester Wert 40 %"
        );
        assert_eq!(
            reason("implausible", None, board),
            "Sensor unplausibel – BIOS regelt selbst"
        );
        assert_eq!(
            reason("implausible", Some(40.0), board),
            "Sensor unplausibel – fester Wert 40 %"
        );
        assert_eq!(
            reason("foreign", None, board),
            "fremd angesteuert – ans BIOS zurückgegeben"
        );
        // ADR-0272, as the window's table of texts says it.
        assert_eq!(
            reason("foreign_unreturned", None, board),
            "fremd angesteuert – nicht ans BIOS zurückgegeben"
        );
        assert_eq!(
            reason("foreign_unreturned", None, "hid/arctic/0/control/1"),
            "fremd angesteuert – nicht ans Gerät zurückgegeben"
        );
    }

    /// Who has an output HardwareCockpit does not drive is read off its identifier,
    /// by the window's rule: the mainboard's chip and the simulated one are
    /// the BIOS's, anything else its own device's.
    #[test]
    fn the_keeper_of_an_output_is_read_off_its_identifier() {
        assert_eq!(keeper_of("lpc/nct6798d/control/2"), "BIOS");
        assert_eq!(keeper_of("mock/board/control/1"), "BIOS");
        assert_eq!(keeper_of("usb/controller/control/1"), "Gerät");
        assert_eq!(
            reason("hardware", None, "usb/controller/control/1"),
            "Gerät regelt selbst"
        );
    }

    #[test]
    fn a_warning_begins_with_the_window_s_sentence() {
        for (code, sentence) in [
            (
                "driver_unavailable",
                "Der Kerneltreiber ist nicht verfügbar – Mainboard-Sensoren fehlen.",
            ),
            (
                "driver_outdated",
                "Der Kerneltreiber ist zu alt – Mainboard-Sensoren fehlen.",
            ),
            (
                "driver_untrusted",
                "Die Bibliothek des Kerneltreibers trägt keine gültige Signatur – Mainboard-Sensoren fehlen.",
            ),
            // ADR-0269, as the window said them on 2026-11-18.
            (
                "driver_certificate_new",
                "PawnIO ist mit einem Zertifikat signiert, das diese Version von HardwareCockpit noch nicht kennt – Mainboard-Sensoren fehlen.",
            ),
            (
                "driver_library_outdated",
                "Die Bibliothek des Kerneltreibers ist zu alt – Mainboard-Sensoren fehlen.",
            ),
            (
                "driver_too_new",
                "Der Kerneltreiber ist zu neu – Mainboard-Sensoren fehlen.",
            ),
            (
                "no_mainboard_chip",
                "Es wurde kein unterstützter Mainboard-Chip erkannt.",
            ),
            (
                "emergency_unarmed",
                "Die Notfallregel hat keine Quelle – HardwareCockpit übernimmt keinen Lüfter.",
            ),
            (
                "unguarded",
                "Eine Schutzfunktion des Dienstes ist nicht angelaufen – HardwareCockpit übernimmt keinen Lüfter.",
            ),
            (
                "data_directory_unsafe",
                "Der Datenordner des Dienstes ließ sich nicht absichern – HardwareCockpit übernimmt keinen Lüfter.",
            ),
        ] {
            assert!(warning(code).starts_with(sentence), "{}", warning(code));
        }
    }

    #[test]
    fn why_a_calibration_ended_is_said_in_the_window_s_words() {
        for (code, sentence) in [
            ("cancelled", "Abgebrochen."),
            ("disconnected", "Die Verbindung zum Dienst ist abgerissen."),
            (
                "no_speed_reading",
                "Der Drehzahlsensor liefert keinen Wert – ohne ihn lässt sich nichts messen.",
            ),
            (
                "never_turned",
                "Der Lüfter hat sich auch bei 100 % nicht gedreht. Ist der richtige Drehzahlsensor gewählt?",
            ),
            (
                "emergency",
                "Die Notfallregel hat eingegriffen – an einer Maschine an ihrer Grenze wird nicht kalibriert.",
            ),
            (
                "source_lost",
                "Die Notfallregel hat seit 30 Sekunden keinen Messwert – ohne sie als Schutz wird nicht gemessen.",
            ),
            // ADR-0255, decided on 2026-11-20.
            (
                "stall_full",
                "Ein Ausgang mit der Rolle Pumpe oder CPU steht still, obwohl er angesteuert wird – solange alle Lüfter dafür mit voller Drehzahl laufen, wird nicht gemessen.",
            ),
            ("out_of_budget", "Die Messung hat zu lange gedauert."),
            (
                "does_not_follow",
                "Die Drehzahl ist dem Ausgang nicht gefolgt – bei 100 % kaum schneller als ganz unten. Der Ausgang treibt diesen Lüfter offenbar nicht, und HardwareCockpit regelt ihn nicht.",
            ),
            ("write_failed", "Auf den Ausgang ließ sich nicht schreiben."),
            (
                "not_stored",
                "Gemessen, aber das Ergebnis ließ sich nicht speichern.",
            ),
            (
                "machine_woke",
                "Der Rechner war zwischendurch im Ruhezustand.",
            ),
            ("rescanned", "Die Hardware wurde zwischendurch neu erkannt."),
            ("stopping", "Der Dienst wurde beendet."),
            (
                "lost",
                "Der Dienst hat die Messung aus den Augen verloren und beendet.",
            ),
        ] {
            assert_eq!(calibration_problem(code), sentence);
        }
        assert_eq!(CONNECTION_DROPPED, calibration_problem("disconnected"));

        // The one that differs, by its subject: the window's session is
        // "das Fenster", this program's is not.
        let rest = " hat sich länger als 10 s nicht beim Dienst gemeldet.";
        assert_eq!(
            calibration_problem("lease_expired"),
            format!("Die Sitzung{rest}")
        );
    }

    #[test]
    fn what_a_calibration_and_an_identification_say_is_the_window_s() {
        // The first sentence of the window's paragraph, which goes on.
        held("CALIBRATION_WHAT", CALIBRATION_WHAT);
        held("CALIBRATION_LOUD", CALIBRATION_LOUD);
        held("RESULT_START", RESULT_START);
        held("RESULT_STOP", RESULT_STOP);
        held("HANDED_BACK", HANDED_BACK);
        held("WHICH_TACHOMETER", WHICH_TACHOMETER);

        held("NONE_FOLLOWED", NONE_FOLLOWED);
        held("NONE_FOLLOWED_ASK", NONE_FOLLOWED_ASK);
        held("SEVERAL_FOLLOWED", SEVERAL_FOLLOWED);
        held("CALIBRATE_TITLE", CALIBRATE_TITLE);
    }

    /// A refusal as `calibration.start` and `identify.start` send it.
    fn refused(message: &str, data: serde_json::Value) -> String {
        refusal(&RpcError::with_data(
            hwcockpit_ipc::error_code::UNSUPPORTED,
            message,
            data,
        ))
    }

    #[test]
    fn a_refusal_with_a_reason_is_the_window_s_sentence_without_the_data() {
        for (reason, sentence) in [
            (
                "pump",
                "Eine Pumpe wird nicht kalibriert: Die Messung fährt bis zum Stillstand herunter, und eine Pumpe darf nicht stehen.",
            ),
            (
                "pump_not_ruled_out",
                "HardwareCockpit weiß nicht, was an diesem Anschluss hängt. Die Messung fährt den Ausgang bis zum Stillstand herunter – für eine Pumpe wäre das schädlich.",
            ),
            (
                "emergency_unarmed",
                "Ohne Notfallregel steuert HardwareCockpit keinen Lüfter an – die Temperatur des Prozessors ist nicht lesbar.",
            ),
            (
                "unguarded",
                "Ohne Wächter und Standby-Meldung steuert HardwareCockpit keinen Lüfter an – eine der beiden ist beim Start nicht angelaufen.",
            ),
            (
                "data_directory_unsafe",
                "Ohne abgesicherten Datenordner steuert HardwareCockpit keinen Lüfter an – der Zustand vor der Übernahme ließe sich nicht sicher speichern.",
            ),
            (
                "no_speed_sensor",
                "Diese Maschine meldet keinen Drehzahlsensor – es gibt nichts, was folgen könnte.",
            ),
            (
                "not_writable",
                "Diesen Ausgang darf dieser Stand nur lesen, nicht ansteuern.",
            ),
        ] {
            let said = refused(
                "unsupported",
                serde_json::json!({ "control": "lpc/x/control/1", "reason": reason }),
            );
            assert_eq!(said, sentence);
        }

        // A reason this build does not know stays visible, with the data.
        let unknown = refused(
            "unsupported",
            serde_json::json!({ "control": "lpc/x/control/1", "reason": "brand_new" }),
        );
        assert!(
            unknown.starts_with("Das kann dieser Dienst hier nicht."),
            "{unknown}"
        );
        assert!(unknown.contains("brand_new"), "{unknown}");
    }

    #[test]
    fn a_second_measurement_is_refused_in_the_window_s_words() {
        let rest = "läuft gerade eine Kalibrierung oder Erkennung. Es wird immer nur ein Lüfter angesteuert.";
        assert_eq!(
            refused(
                "busy",
                serde_json::json!({ "calibrating": "lpc/x/control/1" })
            ),
            format!("An lpc/x/control/1 {rest}")
        );

        let another = "Es läuft bereits eine Kalibrierung oder Erkennung. Es wird immer nur ein Lüfter angesteuert.";
        assert_eq!(
            refusal(&RpcError::new(hwcockpit_ipc::error_code::BUSY, "busy")),
            another
        );
        // An identification names what runs under another key
        // (`identified` in `crates/hwcockpitd/src/ipc/handlers/calibration.rs`),
        // and the window has no sentence with it: the data follows.
        let identifying = refused("busy", serde_json::json!({ "running": "lpc/x/control/1" }));
        assert!(identifying.starts_with(another), "{identifying}");
        assert!(identifying.contains("lpc/x/control/1"), "{identifying}");

        assert_eq!(
            refusal(&RpcError::new(
                hwcockpit_ipc::error_code::INVALID_PARAMS,
                "invalid_params"
            )),
            "Die Angaben passen nicht."
        );
    }

    #[test]
    fn a_file_from_a_newer_build_is_said_as_the_window_says_it() {
        assert_eq!(
            too_new(Some((9, 4))),
            "Die Datei stammt aus einer neueren HardwareCockpit-Version (Format 9, dieser Stand kennt bis 4). Aktualisiere HardwareCockpit, um sie zu importieren."
        );
        held(stringify!(too_new(None)), &too_new(None));
    }

    #[test]
    fn the_receipts_of_the_configuration_are_the_window_s() {
        assert_eq!(
            imported(&[]),
            "Konfiguration importiert. Es gilt jetzt genau, was in der Datei steht."
        );

        let level = "general.log_level".to_owned();
        let event_log = "general.event_log".to_owned();
        assert_eq!(
            imported(std::slice::from_ref(&level)),
            "Konfiguration importiert. Bis auf die Protokollstufe: geblieben, wie es war – das zu ändern braucht das Recht „Verwalten“."
        );
        assert_eq!(
            imported(&[level, event_log, "general.brand_new".to_owned()]),
            "Konfiguration importiert. Geblieben, wie es war, weil das Recht „Verwalten“ fehlt: die Protokollstufe, das Windows-Ereignisprotokoll, general.brand_new."
        );
        assert_eq!(
            imported(&["general.embedded_controller".to_owned()]),
            "Konfiguration importiert. Bis auf das Lesen des Embedded Controllers: geblieben, wie es war – das zu ändern braucht das Recht „Verwalten“."
        );

        assert_eq!(
            exported(Path::new("a.json")),
            "Konfiguration exportiert. Gespeichert unter a.json"
        );

        // Up to what was stored; what to do next is said for a console.
        let said = "Die Konfiguration wurde gerade mehrmals hintereinander an anderer Stelle geändert. Gespeichert wurde nichts";
        assert!(
            CHANGED_ELSEWHERE.starts_with(&format!("{said}. ")),
            "{CHANGED_ELSEWHERE}"
        );
    }

    #[test]
    fn the_log_and_the_event_log_are_said_in_the_window_s_words() {
        for (level, name) in [
            (LogLevel::Error, "Fehler"),
            (LogLevel::Warn, "Warnung"),
            (LogLevel::Info, "Info"),
            (LogLevel::Debug, "Ausführlich"),
        ] {
            assert_eq!(log_level(level), name);
        }
        assert_eq!(
            log_level_changed(LogLevel::Warn),
            "Protokollstufe „Warnung“ gilt ab sofort."
        );

        let overridden = "Für den Dienst ist die Umgebungsvariable HWCOCKPIT_LOG gesetzt. Sie entscheidet statt dieser Einstellung, bis sie entfernt ist.";
        assert_eq!(
            LOG_LEVEL_OVERRIDDEN,
            format!("Hinweis          : {overridden}")
        );

        assert_eq!(
            log_files_in("C:\\ProgramData\\HardwareCockpit\\logs"),
            "C:\\ProgramData\\HardwareCockpit\\logs (werden nach 7 Tagen gelöscht)"
        );
        held("LOG_NO_FILE", LOG_NO_FILE);

        held(stringify!(event_log_changed(true)), event_log_changed(true));
        held(
            stringify!(event_log_changed(false)),
            event_log_changed(false),
        );
        // The examples and the sentence after them, as one run of the
        // window's hint - examples, not a list that the next event of the
        // service makes untrue (decided on 2026-11-15).
        assert!(EVENT_LOG_WHAT.starts_with("Dorthin gehen nur die wenigen Ereignisse"));
        assert!(EVENT_LOG_WHAT.contains(" – etwa "));
        held("EVENT_LOG_WHAT", EVENT_LOG_WHAT);
        held("EVENT_LOG_REST", EVENT_LOG_REST);
        held("EVENT_LOG_ALWAYS", EVENT_LOG_ALWAYS);
    }

    /// The embedded controller's switch, its cost and each state, in the
    /// window's words (ADR-0181).
    #[test]
    fn the_embedded_controller_is_said_in_the_window_s_words() {
        held(stringify!(ec_changed(true)), ec_changed(true));
        held(stringify!(ec_changed(false)), ec_changed(false));
        held("EC_RISK", EC_RISK);
        for (state, reason) in [
            ("off", None),
            ("reading", None),
            ("no_driver", None),
            ("unlisted", None),
            ("stopped", Some("bank_not_restored")),
            ("stopped", Some("no_answer")),
        ] {
            held(
                &format!("ec_state({state}, {reason:?})"),
                &ec_state(state, reason),
            );
        }
        assert_eq!(ec_state("brand_new", None), "brand_new");
    }

    /// The notebook's fans: the switch's receipt, its cost and each state,
    /// in the window's words (ADR-0185).
    #[test]
    fn the_notebook_s_fans_are_said_in_the_window_s_words() {
        held(stringify!(af_changed(true)), af_changed(true));
        held(stringify!(af_changed(false)), af_changed(false));
        held("AF_RISK", AF_RISK);
        held("AF_UNTIL", AF_UNTIL);
        held("AF_UNTIL_LISTED", AF_UNTIL_LISTED);
        for (state, reason) in [
            ("off", None),
            ("reading", None),
            ("no_interface", Some("no_class")),
            ("no_interface", Some("no_instance")),
            ("no_interface", Some("access_denied")),
            ("no_interface", Some("failed")),
            ("unlisted", None),
        ] {
            held(
                &format!("af_state({state}, {reason:?})"),
                &af_state(state, reason, false),
            );
        }
        // The stops end in their "until", which the window writes in once,
        // and which is another on a listed model.
        for (listed, until) in [(false, AF_UNTIL), (true, AF_UNTIL_LISTED)] {
            for reason in ["failed", "no_answer"] {
                let said = af_state("stopped", Some(reason), listed);
                assert!(said.ends_with(&format!("{until}.")), "{said}");
                held(&format!("af_state(stopped, {reason}, {listed})"), &said);
            }
        }
        assert_eq!(af_state("brand_new", None, true), "brand_new");
        assert!(imported(&["general.asus_firmware_fans".to_owned()]).contains("ASUS-Firmware"));
    }

    /// The SMU's table: its switch, its cost and each state, in the window's
    /// words (ADR-0183).
    #[test]
    fn the_smu_table_is_said_in_the_window_s_words() {
        held(stringify!(smu_changed(true)), smu_changed(true));
        held(stringify!(smu_changed(false)), smu_changed(false));
        held("SMU_RISK", SMU_RISK);
        held("SMU_UNTIL", SMU_UNTIL);
        for (state, reason) in [
            ("off", None),
            ("reading", None),
            ("no_driver", None),
            ("unlisted", None),
            ("implausible", Some("memory_speed_unknown")),
            ("implausible", Some("memory_clock")),
        ] {
            held(
                &format!("smu_state({state}, {reason:?})"),
                &smu_state(state, reason),
            );
        }
        // The sentences that end in the stop's "until", which the window
        // writes in once.
        for (state, reason) in [
            ("unknown_version", None),
            ("stopped", Some("code_name")),
            ("stopped", Some("version_moved")),
            ("stopped", Some("no_table")),
        ] {
            let said = smu_state(state, reason);
            assert!(said.ends_with(&format!("{SMU_UNTIL}.")), "{said}");
            held(&format!("smu_state({state}, {reason:?})"), &said);
        }
        assert_eq!(smu_state("brand_new", None), "brand_new");
        assert_eq!(smu_version(0x0024_0903), "Version der Tabelle: 0x00240903");
        assert_eq!(
            imported(&["general.smu_table".to_owned()]),
            "Konfiguration importiert. Bis auf das Lesen der SMU-Tabelle: geblieben, wie es war – das zu ändern braucht das Recht „Verwalten“."
        );
    }

    #[test]
    fn the_service_is_said_in_the_window_s_words() {
        held("SERVICE_BIOS", SERVICE_BIOS);
        held("UNREACHABLE", UNREACHABLE);

        assert_eq!(
            start_type_changed(START_TYPE_AUTOMATIC),
            "Starttyp „Automatisch“ gilt ab sofort."
        );
        held("START_TYPE_AUTOMATIC", START_TYPE_AUTOMATIC);
        held("START_TYPE_MANUAL", START_TYPE_MANUAL);
        held("START_TYPE_DISABLED", START_TYPE_DISABLED);
        held("START_AUTOMATIC", START_AUTOMATIC);
        // The window's sentence follows "Deaktiviert:" and says "Er" where
        // this one says "Der Dienst".
        assert!(START_DISABLED.starts_with("Der Dienst"), "{START_DISABLED}");
        held("START_DISABLED", START_DISABLED);
    }

    #[test]
    fn the_status_is_said_in_the_window_s_words() {
        assert_eq!(
            connected("0.1.0", 1),
            "verbunden (0.1.0, Protokollversion 1)"
        );

        held("RULE_UNARMED", RULE_UNARMED);

        assert_eq!(
            bus_busy(&["lpc/nct6798d".to_owned(), "smbus/0".to_owned()]),
            "Ein anderes Programm hält den Zugang zu lpc/nct6798d, smbus/0 fest. HardwareCockpit wartet, statt dazwischenzugreifen: Die Messwerte dort fehlen, und die Lüfter daran steuert HardwareCockpit erst wieder an, wenn der Zugang frei wird. Beende das Programm, das ihn gerade belegt."
        );

        assert_eq!(
            rights(&[Right::Read, Right::Operate, Right::Manage]),
            "Lesen, Bedienen, Verwalten"
        );

        let waiting = unchecked(&["lpc/it8688e/control/0".to_owned()]);
        assert!(waiting.starts_with("lpc/it8688e/control/0 - "));
        assert!(waiting.contains("hwcockpit calibrate <Ausgang>"));
        held("CALIBRATE_FIRST_WHY", CALIBRATE_FIRST_WHY);

        // A USB device's outputs before its proof (ADR-0182).
        let waiting = unproven(&["hid/kraken-x/0/control/pump".to_owned()]);
        assert!(waiting.starts_with("hid/kraken-x/0/control/pump - "));
        assert!(waiting.contains("hwcockpit prove <Ausgang>"));
        held("PROVE_FIRST_WHY", PROVE_FIRST_WHY);

        // A chip behind an EC window before somebody agreed (ADR-0173): why its
        // outputs wait, the question, and the refusal - the window's reason
        // (`calibration_refusal`, `no_consent`) and then the command that
        // agrees.
        held("CONSENT_WAITING", CONSENT_WAITING);
        held("CONSENT_QUESTION", CONSENT_QUESTION);
        assert!(
            CONSENT_REFUSED.starts_with(
                "Der Chip dieses Ausgangs wird über seinen Embedded Controller angesteuert, und \
                 seiner Übernahme hat noch niemand zugestimmt – "
            ),
            "{CONSENT_REFUSED}"
        );
        // An output that waits for a consent of its own, refused a
        // calibration and an identification (ADR-0252; decided on
        // 2026-11-20): the window's sentence, then the commands for the two
        // ways out in place of its button.
        assert!(
            UNCHECKABLE_REFUSED.starts_with(
                "Dieser Chip ist auf keinem Gerät geprüft, und dieser Ausgang lässt sich vorher \
                 nicht prüfen (Pumpe oder kein Drehzahlsignal) – bevor jemand seiner Übernahme \
                 zustimmt, wird er weder kalibriert noch erkannt. "
            ),
            "{UNCHECKABLE_REFUSED}"
        );
        assert!(UNCHECKABLE_REFUSED.contains("hwcockpit consent <Chip> <Ausgang>"));
        assert_eq!(
            refusal(&RpcError::with_data(
                hwcockpit_ipc::error_code::UNSUPPORTED,
                "unsupported",
                serde_json::json!({ "reason": "uncheckable" }),
            )),
            UNCHECKABLE_REFUSED
        );

        // A curve's temperature that stands still (ADR-0212).
        let still = frozen(&["lpc/x/temp/1".to_owned()]);
        assert!(still.starts_with("lpc/x/temp/1 - steht seit 10 min"));
        assert!(still.ends_with("die Kurve folgt dem Wert weiter"));
        held("STILL_WHY", STILL_WHY);
        held("UNPROVEN_REFUSED", UNPROVEN_REFUSED);
        let refused = refusal(&RpcError::with_data(
            hwcockpit_ipc::error_code::UNSUPPORTED,
            "unsupported",
            serde_json::json!({ "control": "hid/kraken-x/0/control/0", "reason": "unproven" }),
        ));
        assert_eq!(refused, UNPROVEN_REFUSED);

        // A graphics card's cooler, which is neither calibrated nor
        // identified (ADR-0188).
        held("CARD_REFUSED", CARD_REFUSED);
        let refused = refusal(&RpcError::with_data(
            hwcockpit_ipc::error_code::UNSUPPORTED,
            "unsupported",
            serde_json::json!({ "control": "gpu/nvidia/0/cooler/0", "reason": "card" }),
        ));
        assert_eq!(refused, CARD_REFUSED);
    }

    /// The alarms' counts, titles, ranks and moments are the window's
    /// (`alarms_unacknowledged`, `alarms_open`, `alarm_title`, `alarm_rank`,
    /// `alarm_since` and `alarm_cleared`): held word for word by
    /// the tests of `alarm_counts` and `alarm` above. The rank of an alarm
    /// that is not high, which none of those shows, is here.
    #[test]
    fn the_alarms_are_said_in_the_window_s_words() {
        let medium = an_alarm(3, "fan_stopped", "medium", "active_unacknowledged", 0);
        assert!(
            alarm(&medium, 0).starts_with("MITTEL – "),
            "{}",
            alarm(&medium, 0)
        );
    }

    #[test]
    fn the_tables_of_the_sensors_are_headed_by_the_window_s_words() {
        // The window's sensor tables have no column of the identifier since
        // ADR-0194; the window still calls an identifier by this word.
        held("COLUMN_ID", COLUMN_ID);
        held("COLUMN_NAME", COLUMN_NAME);
        held("COLUMN_VALUE", COLUMN_VALUE);
        held("COLUMN_DUTY", COLUMN_DUTY);
        held("OUTPUT", OUTPUT);
        held("OUTPUTS", OUTPUTS);

        assert!(STALE_LEGEND.starts_with("? – "), "{STALE_LEGEND}");
        held("STALE_LEGEND", STALE_LEGEND);
        // A missing reading is the window's dash as well.
        assert_eq!(reading(None, "temperature"), "–");
    }
}
