// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! German, the window's default language (NF-012): the texts of the window
//! and the host, with the comments about their wording.

use hwcockpit_ipc::Right;

use super::locale::{Digits, Locale, Moment, Places, Unit};
use super::shared::{self, Safeguards};
use super::{AlarmWords, CoolersStand, EventTier, Finds, GroupShape, HandedWords, Host, Words};

/// The German catalogue, writing by its locale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct German {
    pub(super) locale: Locale,
}

/// A list in words (`listed`): "A", "A und B", "A, B und C".
fn listed(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} und {last}", rest.join(", ")),
    }
}

/// The graphics' page, and its entry in the side bar.
const GRAPHICS: &str = "Grafik";

/// What the control loop is doing, in the overview's band and in the status
/// bar (`REGULATION`, `REGULATING`).
const REGULATING: &str = "regelt";

/// Said of anything the service has not answered for yet.
const NOT_KNOWN: &str = "unbekannt";

/// Said during an emergency: while the emergency rule holds outputs at 100 %
/// (ADR-0020) or has handed them back to their device (ADR-0175), and not
/// while it holds with nothing to move (ADR-0139). The tray says the same.
const STATE_EMERGENCY: &str = "Notfall";

/// Said while regulation is handed to the mainboard (ADR-0037). "BIOS" is the
/// word the window uses for the mainboard's own control (decision 2026-10-09).
/// "Ausgänge" and not "Lüfter": what is handed over is every output HardwareCockpit
/// regulates, pumps among them (decision 2026-10-09, "Ausgang").
const STATE_RELEASED: &str = "BIOS steuert alle Ausgänge";

/// Said where something is amiss and there is no output to count.
const STATE_LIMITED: &str = "Eingeschränkt";

/// A bus another program holds while outputs on it are taken over
/// (`bus_held`, ADR-0220): the alarm's title without a name, the
/// tray's word and the notification's title - and what to do, under the
/// alarm in the list and in the notification alike.
const BUS_HELD: &str = "Hardwarezugang blockiert";
const BUS_HELD_ACTION: &str = "Ein anderes Programm hält den Zugang fest. Die übernommenen Lüfter daran bleiben bei ihrer letzten Ansteuerung, bis er frei wird – weder volle Drehzahl noch die Rückgabe erreicht sie. Beende das andere Programm.";

/// An output whose writes kept failing, given up on (`control_undriveable`,
/// ADR-0223): the frame's word "nicht steuerbar", the alarm's title
/// without a name and the tray's word - and what to do, under the alarm and
/// in the notification alike.
const UNDRIVEABLE: &str = "nicht steuerbar";
/// Of such an output, that nothing reached it: neither its hand-back is
/// confirmed nor does it run at full (`undriveable_unreached`; found on
/// 2026-11-20) - the frame's word after [`UNDRIVEABLE`], and
/// who drives it on the overview's card.
const UNREACHED: &str = "nicht erreicht";
const UNDRIVEABLE_TITLE: &str = "Ausgang nicht steuerbar";
const UNDRIVEABLE_ACTION: &str = "Die Schreibzugriffe auf den Ausgang schlugen immer wieder fehl. HardwareCockpit hat ihn ans BIOS zurückgegeben – wo das nicht ging, läuft er mit voller Drehzahl – und regelt ihn erst wieder, wenn er zurückgeholt wird. Hol ihn zurück, sobald die Ursache behoben ist.";
/// The same where the alarm carries `unreached`: nothing has reached the
/// output given up on, so no hand-back is claimed (decided on 2026-11-18) -
/// under the alarm, in the tray and in the notification alike.
const UNREACHED_ACTION: &str = "Die Schreibzugriffe auf den Ausgang schlugen immer wieder fehl. HardwareCockpit hat den Ausgang aufgegeben; seine Rückgabe ans BIOS ist nicht bestätigt, und volle Drehzahl erreicht ihn nicht – er steht bei dem, was er zuletzt bekam. HardwareCockpit regelt ihn erst wieder, wenn er zurückgeholt wird. Hol ihn zurück, sobald die Ursache behoben ist.";

/// Why a calibration or an identification is refused for an output that
/// waits for a consent of its own (`uncheckable`, ADR-0252; decided on
/// 2026-11-20): the question's first half, and the two ways out.
const UNCHECKABLE_REFUSED: &str = "Dieser Chip ist auf keinem Gerät geprüft, und dieser Ausgang lässt sich vorher nicht prüfen (Pumpe oder kein Drehzahlsignal) – bevor jemand seiner Übernahme zustimmt, wird er weder kalibriert noch erkannt. „Schreiben nachweisen“ an einem Lüfterausgang des Chips hebt das ebenfalls auf.";

/// The saved hardware state that could not be read at the start
/// (`state_unreadable`, ADR-0223): the band's name, the alarm's title and
/// the tray's word - and the sentence the ADR gives, under the band, the
/// alarm and in the notification.
const STATE_UNREADABLE: &str = "Gespeicherter Hardwarezustand unlesbar";
const STATE_UNREADABLE_WHY: &str = "Der gespeicherte Hardwarezustand ist unlesbar – HardwareCockpit regelt in diesem Lauf nichts. Ein Neustart des Rechners gibt die Lüfter der Firmware zurück.";

/// The rule's lost source, which ADR-0223 answers after thirty seconds:
/// said under the alarm and in the notification alike.
const SOURCE_LOST_ACTION: &str = "Die Notfallregel hat keinen glaubwürdigen Messwert und könnte nicht greifen. Hält das 30 Sekunden an, gibt HardwareCockpit jeden Lüfter ans BIOS zurück – einen USB-Ausgang auf volle Drehzahl –, bis der Messwert 30 Sekunden lang wieder da ist. Sieh auf der Prozessorseite nach.";

/// A stopped pump and a stopped CPU fan, said under the alarm and in the
/// notification alike: that the other fans run at full meanwhile, and why
/// (ADR-0255), and then what to do.
const PUMP_STOPPED_ACTION: &str = "Bis die Pumpe wieder dreht, laufen alle geregelten Lüfter mit 100 %, damit die übrigen so viel Wärme abführen wie möglich. Prüfe Stromversorgung und Kabel der Pumpe – ohne Pumpe wird die Wärme nicht abgeführt.";
const CPU_FAN_STOPPED_ACTION: &str = "Bis der Lüfter wieder dreht, laufen alle geregelten Lüfter mit 100 %, damit die übrigen die Wärme des Prozessors abführen. Prüfe das Kabel und identifiziere den Lüfter.";

/// What to do when the two halves no longer fit together.
///
/// Which of them is older is not known here: the window reports such an answer
/// as `protocol_error` or `invalid_params` with nothing beside the code. The
/// installer brings both, so installing again is the way out either way.
const REINSTALL: &str = "Installiere HardwareCockpit neu – der Installer bringt Dienst und Oberfläche immer in derselben Version mit.";

/// Two answers of the elevated command line that are the same whatever it was
/// asked to do: somebody said no to Windows, and the program to run is not
/// there. Said in these words by a setting that was not changed
/// (`elevated_refusal`) and by a service that was not started
/// (`service_start_refusal`).
const ELEVATION_DECLINED: &str = "Die Nachfrage von Windows wurde abgelehnt.";
const CLI_MISSING: &str = "Neben dem Programm fehlt die Kommandozeile hwcockpit-cli.exe – die Installation ist unvollständig.";

/// Why a service that was started ended again at once, where another run of
/// it holds the hardware (`service_held`, ADR-0248), and what helps - as the
/// command line says it (`service_held_by_another_run` in
/// `crates/hwcockpit/src/words/de.rs`): the run that ended wrote no log, so
/// the place named is the Windows event log. Said after a start, a restart
/// and the driver's setup (decided on 2026-11-15).
const SERVICE_HELD: &str = "Ein anderer Lauf des Dienstes steuert die Lüfter schon, etwa einer mit „--console“ in einem Konsolenfenster. Den erst beenden, dann den Dienst starten. Der Eintrag dazu steht im Windows-Ereignisprotokoll unter „Anwendung“, Quelle HardwareCockpit, Ereignis 32.";

/// What the question after a store says of waiting (`CONFIRM_WAITS`): the
/// window takes nothing back by itself (ADR-0038).
const CONFIRM_WAITS: &str = "Lass dir Zeit – HardwareCockpit wartet und nimmt nichts von selbst zurück: „Beibehalten“ lässt die Änderung stehen, „Zurücknehmen“ stellt den vorherigen Stand wieder her.";

/// How the service is started again, and who holds the two rights
/// (`START_SERVICE_HOW`, `OPERATE_HOW`).
const START_SERVICE_HOW: &str = "Starte den Dienst unter Windows-Dienste › HardwareCockpit; danach verbindet sich das Fenster von selbst wieder.";
const OPERATE_HOW: &str = "Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an.";

/// The two halves do not understand each other (`NOT_UNDERSTOOD`).
fn not_understood() -> String {
    format!(
        "Dienst und Oberfläche verstehen einander nicht – vermutlich stammen sie aus verschiedenen Versionen; welche, steht unter Info › Komponenten. {REINSTALL}"
    )
}

/// A file from a newer HardwareCockpit - the window and the service say it alike
/// (`newer_file`).
fn newer_file(data: Option<&serde_json::Value>) -> String {
    match (
        shared::number_in(data, "found"),
        shared::number_in(data, "supported"),
    ) {
        (Some(found), Some(supported)) => format!(
            "Die Datei stammt aus einer neueren HardwareCockpit-Version (Format {}, dieser Stand kennt bis {}). Aktualisiere HardwareCockpit, um sie zu importieren.",
            shared::plain(found),
            shared::plain(supported)
        ),
        _ => "Die Datei stammt aus einer neueren HardwareCockpit-Version. Aktualisiere HardwareCockpit, um sie zu importieren.".to_owned(),
    }
}

/// The counts, with what there was before beside each one that changed
/// (`counted_against`).
fn counted_against(
    now: &crate::contents::Counted,
    before: Option<&crate::contents::Counted>,
) -> String {
    let was = |mine: usize, theirs: Option<usize>| match theirs {
        Some(theirs) if theirs != mine => format!(" (vorher {theirs})"),
        _ => String::new(),
    };
    let profiles = if now.profiles == 1 {
        "1 Profil".to_owned()
    } else {
        format!("{} Profile", now.profiles)
    };
    let curves = if now.curves == 1 {
        "1 Kurve".to_owned()
    } else {
        format!("{} Kurven", now.curves)
    };
    let configured = if now.configured == 1 {
        "1 eingestellter Ausgang".to_owned()
    } else {
        format!("{} eingestellte Ausgänge", now.configured)
    };
    let custom = if now.custom == 1 {
        "1 eigener Sensor".to_owned()
    } else {
        format!("{} eigene Sensoren", now.custom)
    };
    [
        format!(
            "{profiles}{}",
            was(now.profiles, before.map(|b| b.profiles))
        ),
        format!("{curves}{}", was(now.curves, before.map(|b| b.curves))),
        format!(
            "{configured}{}",
            was(now.configured, before.map(|b| b.configured))
        ),
        format!("{custom}{}", was(now.custom, before.map(|b| b.custom))),
    ]
    .join(", ")
}

/// Which profile runs now, and which ran before where that changed
/// (`running_against`).
fn running_against(
    now: &crate::contents::Counted,
    before: Option<&crate::contents::Counted>,
) -> String {
    let running = now.active.as_ref().map_or_else(
        || "Es ist kein Profil aktiv".to_owned(),
        |active| format!("Es läuft das Profil „{active}“"),
    );
    match before {
        Some(before) if before.active != now.active => match &before.active {
            None => format!("{running} (vorher keines)."),
            Some(was) => format!("{running} (vorher „{was}“)."),
        },
        _ => format!("{running}."),
    }
}

impl Words for German {
    fn locale(&self) -> &Locale {
        &self.locale
    }

    fn host(&self) -> &'static Host {
        &HOST
    }

    /// The field in the header that opens the command palette.
    fn palette_open(&self) -> &'static str {
        "Suchen oder Befehl …"
    }

    /// The key it opens with, as the two keys are labelled on a German
    /// keyboard; an English keyboard says "Ctrl".
    fn palette_keys(&self) -> [&'static str; 2] {
        ["Strg", "K"]
    }

    /// The word the header shows for the connection, either way.
    fn link_up(&self) -> &'static str {
        "verbunden"
    }

    fn link_down(&self) -> &'static str {
        "getrennt"
    }

    /// The label of the one fact beside the connection in the header: what
    /// this session may do. The service's version, the protocol and the
    /// account went into the tip of "verbunden" (`connected_as`).
    fn fact_rights(&self) -> &'static str {
        "Rechte"
    }

    /// Names a permission. A right of a later service: `unknown_word` named
    /// the code it came with, which the protocol's type does not keep.
    fn right(&self, right: Right) -> &'static str {
        match right {
            Right::Read => "Lesen",
            Right::Operate => "Bedienen",
            Right::Manage => "Verwalten",
            Right::Unknown => NOT_KNOWN,
        }
    }

    /// The side bar's groups: first seeing, then the hardware, then
    /// regulating, then the rest.
    fn nav_monitor(&self) -> &'static str {
        "Überwachen"
    }

    fn nav_hardware(&self) -> &'static str {
        "Hardware"
    }

    fn nav_rules(&self) -> &'static str {
        "Regeln"
    }

    fn nav_system(&self) -> &'static str {
        "System"
    }

    /// Where the processor's temperature would stand, when there is none
    /// (ADR-0104).
    ///
    /// Two words in the place of a reading, and that is the whole idea: the
    /// spot that would carry the number carries why there is no number. The
    /// entry stays in the bar because a machine always has a processor - a
    /// missing page there is never "no such thing here", only "HardwareCockpit
    /// cannot read it" - and the page behind it says which of the three
    /// reasons it is (`PROCESSOR_UNREADABLE`).
    ///
    /// Not "fehlt" and not "—": the first says the processor is missing,
    /// which would be false, and the second says nothing to anyone who did
    /// not already know what belongs there.
    fn nav_unreadable(&self) -> &'static str {
        "nicht lesbar"
    }

    /// The processor's temperature beside its entry in the side bar.
    ///
    /// Whole degrees: a tenth that changes every cycle would be movement in
    /// the corner of the eye, and the sensor list has the exact reading.
    fn nav_temperature(&self, celsius: f64) -> String {
        self.locale.temperature(celsius, Places::default())
    }

    /// An adapter's load beside its entry, in whole percent like the
    /// temperature.
    fn nav_load(&self, percent: f64) -> String {
        shared::whole_load(&self.locale, percent)
    }

    /// The first page of the window.
    ///
    /// The other pages are named where their own words are: `CURVES` is the
    /// heading of the curve list and the name of the page, and `SETTINGS`
    /// likewise - the same word, because it is the same thing seen from two
    /// places.
    fn overview(&self) -> &'static str {
        "Übersicht"
    }

    /// The page, its entry in the side bar, and what it is for.
    fn sensors_page(&self) -> &'static str {
        "Sensoren"
    }

    /// The page behind it, and its two views.
    fn events(&self) -> &'static str {
        "Ereignisse"
    }

    /// The processor's page (ADR-0020).
    fn processor(&self) -> &'static str {
        "Prozessor"
    }

    fn graphics(&self) -> &'static str {
        GRAPHICS
    }

    /// The name of one adapter's page and entry.
    ///
    /// "Grafik" while there is one, which is the machine this is built on;
    /// with several they are counted in the order the service lists them, and
    /// the page names which is which.
    fn graphics_label(&self, index: usize, count: usize) -> String {
        if count > 1 {
            format!("{GRAPHICS} {}", index + 1)
        } else {
            GRAPHICS.to_owned()
        }
    }

    /// The page, and its entry in the side bar.
    fn main_memory(&self) -> &'static str {
        "Arbeitsspeicher"
    }

    /// The page, and its entry in the side bar.
    fn drives(&self) -> &'static str {
        "Datenträger"
    }

    /// The card's heading, and the page's.
    fn network(&self) -> &'static str {
        "Netzwerk"
    }

    /// The page of the wireless card and what it hears (ADR-0278): the
    /// side bar's entry, the page's title, the command palette. Chosen on
    /// 2026-11-22: "Wifi", in both catalogues. The interface itself is
    /// "WLAN" on the network page, which the palette still finds the page
    /// by, as it does by "Funk".
    fn wireless(&self) -> &'static str {
        "Wifi"
    }

    /// No wireless card the service reads from: the page is reachable by
    /// its address even then, and says so rather than standing empty.
    fn wireless_absent(&self) -> &'static str {
        "Dieser Rechner hat keine WLAN-Karte, von der der Dienst liest."
    }

    /// The ordinary state of a page just opened - not a fault, which is
    /// why it says why nothing stands there (ADR-0278).
    fn wireless_never(&self) -> &'static str {
        "Noch nicht gesucht. HardwareCockpit sucht nicht von selbst: eine Suche sendet Probe Requests und macht die Verbindung langsamer, die sie messen soll."
    }

    fn wireless_running(&self) -> &'static str {
        "Suche läuft – bis zu vier Sekunden. Die Verbindung ist so lange langsamer."
    }

    /// The one refusal with a setting behind it (measured 2026-11-22).
    fn wireless_withheld(&self) -> &'static str {
        "Suchen nicht möglich: Windows gibt die Liste der Netze nur frei, wenn Programme auf den genauen Standort zugreifen dürfen – aus den Netzen in der Nähe lässt sich der Ort bestimmen. Zu ändern unter „Datenschutz und Sicherheit → Standort“."
    }

    /// Every other refusal: no setting is named, because there is none.
    fn wireless_failed(&self) -> &'static str {
        "Die Suche ist fehlgeschlagen. Windows hat sie abgewiesen, ohne einen Grund zu nennen, den eine Einstellung ändern könnte."
    }

    fn wireless_none(&self) -> &'static str {
        "Kein Netz gefunden."
    }

    fn wireless_search(&self) -> &'static str {
        "Jetzt suchen"
    }

    fn wireless_found(&self, count: usize) -> String {
        if count == 1 {
            "1 Netz gefunden".to_owned()
        } else {
            format!("{count} Netze gefunden")
        }
    }

    /// A band and how much stands in it, for the tabs: "5 GHz · 6".
    fn wireless_band_tab(&self, band: &str, count: usize) -> String {
        let band = if band == "2.4" { "2,4" } else { band };
        format!("{band} GHz · {count}")
    }

    fn wireless_hidden(&self) -> &'static str {
        "(verborgen)"
    }

    /// The head of one column of the table, by the name the window
    /// knows the column by.
    fn wireless_column(&self, column: &str) -> &'static str {
        match column {
            "name" => "Netz",
            "signal" => "Signal",
            "quality" => "Qualität",
            "channel" => "Kanal",
            "width" => "Breite",
            "band" => "Band",
            "standard" => "Standard",
            "streams" => "Ströme",
            "rate" => "Bis zu",
            "secured" => "Sicherheit",
            "busy" => "Ausgelastet",
            _ => "Geräte",
        }
    }

    fn wireless_band(&self, band: &str) -> String {
        let band = if band == "2.4" { "2,4" } else { band };
        format!("{band} GHz")
    }

    /// Which kind of encryption is in elements that are not read, so
    /// this says only whether there is any.
    fn wireless_secured(&self, secured: bool) -> &'static str {
        if secured { "gesichert" } else { "offen" }
    }

    /// A rate in tenths of a megabit, as the locale writes a figure of
    /// one decimal place.
    fn rate_of(&self, tenths: u32) -> String {
        self.locale
            .figure(f64::from(tenths) / 10.0, Digits::most(1))
    }

    fn wireless_ours(&self) -> &'static str {
        "diese Verbindung"
    }

    fn wireless_signal_unit(&self) -> &'static str {
        "dBm"
    }

    /// Plain, without the locale's thousands mark: the figure is read
    /// against its neighbours on the axis, where a mark every three
    /// digits only makes the row restless.
    fn wireless_megahertz(&self, megahertz: u32) -> String {
        format!("{megahertz}")
    }

    /// Under the names the picture had room for, for the rest of a
    /// channel's stack.
    fn wireless_further(&self, count: usize) -> String {
        format!("+{count} weitere")
    }

    fn wireless_hour(&self, minutes: u32) -> String {
        format!("Dieses Signal · {}", self.chart_window(minutes))
    }

    /// Over the page's card: how many networks and when they were found.
    fn wireless_searched_at(&self, count: usize, clock: &str, ago: &str) -> String {
        let netze = if count == 1 { "Netz" } else { "Netze" };
        format!("{count} {netze} · gesucht {clock}, {ago}")
    }

    /// The label of one reading in the detail under the table.
    fn wireless_fact(&self, fact: &str) -> &'static str {
        match fact {
            "signal" => "Signal",
            "stands" => "Steht auf",
            "standard" => "Standard",
            "streams" => "Ströme",
            "rate" => "Bis zu",
            "negotiated" => "Verbunden mit",
            "busy" => "Ausgelastet",
            "secured" => "Sicherheit",
            _ => "Auf diesem Kanal",
        }
    }

    /// What stands under it, in the fainter ink: where the reading comes
    /// from, or what it is not.
    fn wireless_fact_under(&self, fact: &str) -> &'static str {
        match fact {
            "streams" => "aus dem MCS-Satz",
            "rate" => "gerechnet, nicht gemessen",
            "negotiated" => "was diese Karte gerade aushandelt",
            "secured" => "welche Art steht in Elementen, die nicht gelesen werden",
            _ => "",
        }
    }

    fn wireless_stands_on(&self, channel: Option<u32>, width_mhz: Option<u32>) -> String {
        match (channel, width_mhz) {
            (Some(channel), Some(width)) => format!("Kanal {channel} · {width} MHz"),
            (Some(channel), None) => format!("Kanal {channel}"),
            (None, Some(width)) => format!("{width} MHz"),
            (None, None) => "–".to_owned(),
        }
    }

    fn wireless_spans(&self, band: &str, from: u32, to: u32) -> String {
        let band = if band == "2.4" { "2,4" } else { band };
        let figure = |megahertz: u32| self.locale.figure(f64::from(megahertz), Digits::most(0));
        format!("{band} GHz, {}–{} MHz", figure(from), figure(to))
    }

    fn wireless_clients_under(&self, clients: Option<u32>) -> String {
        match clients {
            Some(1) => "1 Gerät am Zugangspunkt".to_owned(),
            Some(clients) => format!("{clients} Geräte am Zugangspunkt"),
            None => String::new(),
        }
    }

    fn wireless_on_this_channel(&self, count: usize) -> String {
        let netze = if count == 1 { "Netz" } else { "Netze" };
        format!("{count} {netze}")
    }

    fn wireless_negotiated(&self, bits: Option<u64>) -> String {
        bits.map_or_else(
            || "–".to_owned(),
            |bits| {
                #[expect(clippy::cast_precision_loss, reason = "a link rate, not millions")]
                let megabits = bits as f64 / 1_000_000.0;
                format!("{} Mbit/s", self.locale.figure(megabits, Digits::most(1)))
            },
        )
    }

    /// What stands behind a network's name: where it is, how strong it
    /// is, which generation, and whether it is encrypted at all - which
    /// kind is in the beacon's information elements and is not read.
    /// The word for the battery: the page's title, the side bar's entry, the
    /// card's heading.
    fn battery(&self) -> &'static str {
        "Akku"
    }

    /// The page, in the side bar, the palette, its title and its region.
    fn profiles_and_curves(&self) -> &'static str {
        "Profile & Kurven"
    }

    /// The page, and its entry in the side bar.
    fn control(&self) -> &'static str {
        "Ausgänge"
    }

    /// The page's name: in the side bar, as its heading and in the palette.
    fn service_page(&self) -> &'static str {
        "Dienst"
    }

    /// The page, in the side bar and over the card.
    fn logs_page(&self) -> &'static str {
        "Protokoll"
    }

    /// The page, as the side bar names it, and as its own heading says it.
    fn settings(&self) -> &'static str {
        "Einstellungen"
    }

    /// The page, in the side bar and as the name of its region.
    fn info_page(&self) -> &'static str {
        "Info"
    }

    /// Said while there is no connection, and nothing about the machine is
    /// known.
    fn state_disconnected(&self) -> &'static str {
        "Keine Verbindung"
    }

    fn state_emergency(&self) -> &'static str {
        STATE_EMERGENCY
    }

    fn state_released(&self) -> &'static str {
        STATE_RELEASED
    }

    fn state_limited(&self) -> &'static str {
        STATE_LIMITED
    }

    /// Said where the machine has no output this build may write to.
    fn state_readings_only(&self) -> &'static str {
        "Nur Messwerte"
    }

    /// Said where the lists would be, before anything is known.
    fn loading(&self) -> &'static str {
        "Wird geladen …"
    }

    /// How many of the writable outputs HardwareCockpit holds this cycle, of how
    /// many.
    fn regulated_of(&self, held: usize, of: usize) -> String {
        format!("{held} von {of} geregelt")
    }

    /// The light, while alarms nobody has acknowledged are on the list. A
    /// count, like the other words of the light.
    fn alarms_unacknowledged(&self, count: usize) -> String {
        if count == 1 {
            "1 Alarm".to_owned()
        } else {
            format!("{count} Alarme")
        }
    }

    /// The light, while alarms are acknowledged and still active.
    fn alarms_open(&self, count: usize) -> String {
        if count == 1 {
            "1 Alarm offen".to_owned()
        } else {
            format!("{count} Alarme offen")
        }
    }

    /// What the control loop is doing, in that band.
    ///
    /// The same two words the status bar under every page is set in, because
    /// it is the same fact: "regelt", or the reason it is not (`holding`).
    /// Said twice deliberately - the bar is a fact about the service, the
    /// band is where somebody reading the overview looks for it.
    fn regulation(&self) -> &'static str {
        "Regelung"
    }

    fn regulating(&self) -> &'static str {
        REGULATING
    }

    /// What the bar says while the loop regulates: the count from the
    /// header's light where a frame has given one, the bare word before.
    fn regulating_of(&self, held: usize, of: usize) -> String {
        format!("{REGULATING} {held} von {of}")
    }

    /// Translates why the control loop is not regulating.
    fn holding(&self, code: Option<&str>) -> String {
        match code {
            None => "angehalten".to_owned(),
            Some("starting") => "startet".to_owned(),
            Some("no_writable_control") => "nur Messwerte – kein Ausgang freigegeben".to_owned(),
            Some("no_control") => "nur Messwerte – diese Maschine meldet keinen Ausgang".to_owned(),
            Some("nothing_assigned") => {
                "nur Messwerte – keinem Ausgang ist eine Kurve zugeordnet".to_owned()
            }
            Some("emergency_unarmed") => {
                "nur Messwerte – die Notfallregel hat keine Quelle".to_owned()
            }
            Some("unguarded") => {
                "nur Messwerte – eine Schutzfunktion des Dienstes fehlt".to_owned()
            }
            // The data directory another account made or redirected, which
            // the service could not repair (ADR-0221).
            Some("data_directory_unsafe") => {
                "nur Messwerte – der Datenordner ist nicht abgesichert".to_owned()
            }
            // The saved hardware state could not be read (ADR-0223, C).
            Some("state_unreadable") => {
                "nur Messwerte – der gespeicherte Hardwarezustand ist unlesbar".to_owned()
            }
            // Every output with its board for want of a source of the rule
            // (ADR-0223).
            Some("emergency_source_lost") => {
                "ans BIOS zurückgegeben – die Notfallregel hat keinen Messwert".to_owned()
            }
            // A decision, not a shortcoming - so it reads like one (ADR-0037).
            Some("released") => "ans BIOS übergeben".to_owned(),
            Some(other) => self.unknown_word(other),
        }
    }

    fn not_known(&self) -> &'static str {
        NOT_KNOWN
    }

    /// The label before the profile switch, and in the status line.
    fn profile(&self) -> &'static str {
        "Profil"
    }

    /// The status line's profile without a connection: the name as it was
    /// when the connection broke - the service may have switched since, or
    /// ended.
    fn profile_last_known(&self, name: &str) -> String {
        format!("{name} (zuletzt)")
    }

    /// The bar's failsafe: whether the two safeguards that hand the
    /// fans back to the BIOS run (`safeguards_of` in `standing.rs`). "Schutz"
    /// and not "Failsafe", because the window calls them "Schutzfunktionen"
    /// wherever it speaks of them - in the warning of `unguarded` and in its
    /// reason. One word for the state, the sentence in the tip.
    fn status_safeguards(&self) -> &'static str {
        "Schutz"
    }

    fn safeguards_word(&self, state: Safeguards) -> &'static str {
        match state {
            Safeguards::Active => "aktiv",
            Safeguards::Missing => "fehlt",
            Safeguards::Unknown => NOT_KNOWN,
        }
    }

    /// The labels of the bar's running time and cycle count.
    fn status_uptime(&self) -> &'static str {
        "Laufzeit"
    }

    /// Formats a duration in words.
    fn duration(&self, seconds: u64) -> String {
        shared::duration(seconds)
    }

    fn status_cycles(&self) -> &'static str {
        "Zyklen"
    }

    /// The bar's sampling rate: how often the service reads and
    /// regulates, from the cycle the stored configuration names
    /// (`general.cycle_ms`, 100 to 10 000 ms, NF-003). The service takes
    /// that length once, at its start (`cycle_ms` in
    /// `crates/hwcockpitd/src/main.rs`), which the tip says, since a file
    /// changed meanwhile names another one.
    fn status_sampling(&self) -> &'static str {
        "Abtastung"
    }

    fn sampling_rate(&self, cycle_ms: u32) -> String {
        shared::sampling_rate(&self.locale, cycle_ms)
    }

    /// The word on the button that opens and closes the strip, and the
    /// button's name in front of the key.
    ///
    /// One word and not two that turn with the state, unlike the side bar's
    /// (`SIDEBAR_FOLD`): this button discloses one element and says whether
    /// it is open by its expanded state, so a name that said "öffnen" or
    /// "schließen" as well would be the same fact twice.
    fn log_strip_button(&self) -> &'static str {
        "Protokoll"
    }

    /// The link in the strip's head to the page that shows the same list
    /// large.
    fn log_strip_to_page(&self) -> &'static str {
        "Zur Protokollseite"
    }

    fn log_reload(&self) -> &'static str {
        "Neu laden"
    }

    fn log_follow(&self) -> &'static str {
        "Folgen"
    }

    fn close(&self) -> &'static str {
        "Schließen"
    }

    /// The level of one line, as the log writes it.
    ///
    /// Not `log_level_name`: that one is the setting, which has four levels to
    /// choose from. The buffer may hold a line from a service running at
    /// `trace` (`HWCOCKPIT_LOG`), and a level this build has no word for is
    /// shown as it came rather than as a guess.
    fn level_name(&self, level: &str) -> String {
        match level {
            "error" => "Fehler",
            "warn" => "Warnung",
            "info" => "Info",
            "debug" => "Ausführlich",
            other => other,
        }
        .to_owned()
    }

    /// A moment to the millisecond, for the log (ADR-0094).
    ///
    /// The one place in this window that counts in thousandths: two lines of
    /// one cycle are told apart by nothing else, and a reader following a
    /// cause through the log reads the order off the clock.
    fn tick(&self, unix_ms: u64) -> String {
        format!(
            "{},{:03}",
            shared::moment(&self.locale, unix_ms),
            unix_ms % 1000
        )
    }

    /// Said while the log has nothing at the chosen level.
    fn log_empty(&self) -> &'static str {
        "Keine Zeile auf dieser Stufe."
    }

    fn log_failed(&self) -> &'static str {
        "Der Dienst hat keine Zeilen geliefert."
    }

    /// In place of the lines, while there is no connection to the service:
    /// "Der Dienst hat keine Zeilen geliefert" blamed the service for an answer
    /// nobody could have given.
    fn log_offline(&self) -> &'static str {
        "Keine Verbindung zum Dienst – ohne ihn gibt es keine Zeilen zu zeigen."
    }

    /// The same place once the connection is back, after an ask that went
    /// out while it was gone. The list does not ask again by itself
    /// (ADR-0034), so it names the button that does.
    fn log_back(&self, button: &str) -> String {
        format!("Die Verbindung zum Dienst steht wieder – „{button}“ holt die Zeilen.")
    }

    /// The first thing a keyboard reaches in the window (WCAG 2.4.1).
    fn skip_to_content(&self) -> &'static str {
        "Zum Inhalt"
    }

    /// The window's title on a page (WCAG 2.4.2).
    fn page_title(&self, page: &str) -> String {
        format!("{page} – HardwareCockpit")
    }

    /// Formats one reading.
    ///
    /// A reading that is not there is a dash, never a zero: a fan standing
    /// still and a sensor that said nothing are different facts.
    fn reading(&self, value: Option<f64>, kind: &str) -> String {
        shared::reading(&self.locale, value, kind)
    }

    /// The unit a sensor kind is measured in.
    ///
    /// A temperature's is the unit chosen, and `reading` converts the
    /// number to match, so the two said side by side always agree - in the
    /// curve editor as anywhere else (ADR-0115).
    fn unit(&self, kind: &str, value: Option<f64>) -> String {
        shared::unit(&self.locale, kind, value)
    }

    /// Said for a code this window has no sentence for, where a
    /// sentence about a reason stands: a refusal, a problem, why a run
    /// ended.
    ///
    /// The code used to stand there alone - `not_calibrated` in a German
    /// sentence is a word nobody reading it can do anything with. Where it
    /// comes from is known: a service newer than the window, which may send
    /// codes this build does not know (ADR-0086). So the sentence says that,
    /// and where to compare the versions; the code itself stays at the end,
    /// as the technical detail a bug report quotes - a toast or a line under
    /// a button has no fold for it.
    fn unknown_reason(&self, code: &str) -> String {
        format!(
            "Der Grund kam als Code, den diese Version der Oberfläche nicht kennt: „{code}“. Vermutlich stammen Dienst und Oberfläche aus verschiedenen Versionen – welche, steht unter Info › Komponenten."
        )
    }

    /// The same where only a word fits - a label, a badge, a part of a line.
    /// The code in brackets, so that it can still be quoted.
    fn unknown_word(&self, code: &str) -> String {
        format!("{NOT_KNOWN} („{code}“)")
    }

    /// A control's name with the key that does the same thing, as one name.
    /// Both the tip and the spoken name get it: the one who hears the window
    /// instead of seeing it is the one a key is worth the most to.
    fn with_key(&self, name: &str, key: &str) -> String {
        shared::with_key(name, key)
    }

    /// "Protokollversion" and not "Protokoll", which is the log page.
    fn connected_as(&self, user: &str, service: &str, protocol: &str) -> String {
        format!("Als {user} verbunden. Dienst {service}, Protokollversion {protocol}.")
    }

    fn safeguards_why(&self, state: Safeguards) -> &'static str {
        match state {
            Safeguards::Active => {
                "Wächter und Standby-Meldung laufen: Bleibt die Regelung stehen, gibt der Wächter die Lüfter ans BIOS zurück, und vor dem Standby tut HardwareCockpit das selbst."
            }
            Safeguards::Missing => {
                "Wächter oder Standby-Meldung ist beim Start nicht angelaufen. Bis zum nächsten Start des Dienstes bleiben alle Lüfter beim BIOS – warum, steht im Protokoll des Dienstes."
            }
            Safeguards::Unknown => {
                "Ohne Verbindung zum Dienst ist nicht bekannt, ob seine Schutzfunktionen laufen."
            }
        }
    }

    fn sampling_why(&self, cycle_ms: u32) -> String {
        let seconds = shared::cycle_seconds(&self.locale, cycle_ms);
        format!(
            "Der Dienst liest die Sensoren einmal in {seconds} s und regelt im selben Takt – so steht es in der Konfiguration. Eine geänderte Länge gilt ab dem nächsten Start des Dienstes."
        )
    }

    /// Written as Windows writes a key, "Strg" on a German keyboard
    /// (`SIDEBAR_FOLD_KEY` says why).
    fn log_strip_key(&self) -> &'static str {
        "Strg+J"
    }

    fn log_strip_show(&self) -> &'static str {
        "Protokoll unter der Seite einblenden"
    }

    fn log_strip_hide(&self) -> &'static str {
        "Protokoll unter der Seite ausblenden"
    }

    fn palette_placeholder(&self) -> &'static str {
        "Seite, Sensor, Lüfter oder Befehl …"
    }

    fn palette_search(&self) -> &'static str {
        "Seite, Sensor, Lüfter oder Befehl suchen"
    }

    fn palette_recent(&self) -> &'static str {
        "Zuletzt"
    }

    fn palette_pages(&self) -> &'static str {
        "Seiten"
    }

    fn palette_sensors(&self) -> &'static str {
        "Sensoren"
    }

    fn palette_controls(&self) -> &'static str {
        "Regelausgänge"
    }

    fn palette_actions(&self) -> &'static str {
        "Befehle"
    }

    fn palette_empty(&self, query: &str) -> String {
        format!("Nichts gefunden für „{query}“.")
    }

    fn palette_select(&self) -> &'static str {
        "wählen"
    }

    fn palette_enter(&self) -> &'static str {
        "öffnen"
    }

    fn palette_only_actions(&self) -> &'static str {
        "nur Befehle"
    }

    fn palette_only_sensors(&self) -> &'static str {
        "nur Sensoren"
    }

    /// What the footer says of the two commands that take every fan off its
    /// curve: "Alles ans BIOS" acts at once and is taken back with one press
    /// (ADR-0244), the stop of the service asks first. Calibrating opens its
    /// dialog, as its own line says, and switching the profile and
    /// "Regelung wieder aufnehmen" ask nothing.
    fn palette_safety(&self) -> &'static str {
        "„Alles ans BIOS“ gilt sofort, „Dienst beenden“ fragt erst."
    }

    /// What is missing is said, not hidden.
    fn palette_offline(&self) -> &'static str {
        "Keine Verbindung zum Dienst – Messwerte fehlen, und Befehle, die den Dienst brauchen, sind gesperrt."
    }

    fn palette_current(&self) -> &'static str {
        "aktuelle Seite"
    }

    fn palette_target(&self, page: &str) -> String {
        format!("→ {page}")
    }

    fn key_enter(&self) -> &'static str {
        "Enter"
    }

    fn key_esc(&self) -> &'static str {
        "Esc"
    }

    /// What else each entry is found by: words somebody might type for it
    /// that are not in its name. Searched, never shown.
    #[expect(
        clippy::too_many_lines,
        reason = "one list an entry, as `PALETTE_WORDS` has them"
    )]
    fn palette_words(&self, finds: Finds) -> &'static [&'static str] {
        match finds {
            Finds::Overview => &["Dashboard", "Start", "Überblick", "Messwerte"],
            // The sensors' own page (F-050), and the way to any single
            // reading.
            Finds::Sensors => &[
                "Messwerte",
                "Liste",
                "Tabelle",
                "Explorer",
                "suchen",
                "filtern",
                "Kennung",
            ],
            Finds::Events => &["Protokoll", "Log", "Meldungen", "Warnungen", "Notfall"],
            // What the page lists per core or per chiplet (ADR-0045,
            // ADR-0046): both vendors' words.
            Finds::Processor => &[
                "CPU",
                "Temperatur",
                "TjMax",
                "TCC",
                "Notfallregel",
                "Drosselpunkt",
                "Tctl",
                "Paket",
                "Leistung",
                "Watt",
                "Hardware",
                "Kern",
                "Kerne",
                "Chiplet",
                "Chiplets",
                "CCD",
                "Tdie",
            ],
            Finds::Graphics => &[
                "GPU",
                "Grafik",
                "Grafikkarte",
                "Auslastung",
                "Last",
                "Engine",
                "Speicher",
                "Leistung",
                "Takt",
                "Hardware",
            ],
            Finds::GraphicsIntegrated => &["integriert", "iGPU", "Onboard"],
            // A sensor of a graphics unit, whose name says "GPU" and not this.
            Finds::GraphicsSensor => &["Grafik"],
            Finds::Memory => &[
                "RAM",
                "Arbeitsspeicher",
                "Speicher",
                "Belegung",
                "Zusage",
                "Zugesichert",
                "Commit",
                "Auslagerung",
                "Auslagerungsdatei",
                "Standby",
                "Verfügbar",
                "Hardware",
            ],
            Finds::Drives => &[
                "SSD",
                "Festplatte",
                "Laufwerk",
                "NVMe",
                "SATA",
                "SMART",
                "Gesundheit",
                "Lebensdauer",
                "Temperatur",
                "Speicher",
                "Hardware",
            ],
            Finds::Wireless => &[
                "Wifi", "Funk", "WLAN", "Wi-Fi", "Netze", "Umgebung", "Kanal", "Band", "Nachbarn",
                "Suchen", "Hardware",
            ],
            Finds::Network => &[
                "Netz",
                "LAN",
                "WLAN",
                "Ethernet",
                "Adapter",
                "Durchsatz",
                "Bandbreite",
                "Datenrate",
                "Hardware",
            ],
            Finds::Battery => &[
                "Batterie",
                "Ladestand",
                "Laden",
                "Restlaufzeit",
                "Kapazität",
                "Notebook",
                "Hardware",
            ],
            // Found by "Kurven", the name it had, and by what is done there
            // to a profile (ADR-0193).
            Finds::Curves => &[
                "Kurven",
                "Kurveneditor",
                "Profil anlegen",
                "Profil kopieren",
                "Profilübersicht",
                "Lüfter zuordnen",
                "Zuordnung",
                "Lüfterkurve",
                "Regelung",
                "Eigene Sensoren",
                "Zeitmittel",
                "Mix",
                "Kombination",
                "Offset",
            ],
            // Not "Kalibrieren": the pages are listed above the commands, so
            // a page carrying it would be the line Enter runs.
            Finds::Control => &[
                "Steuerung",
                "Aktor",
                "Ausgang",
                "Lüfter",
                "Erkennen",
                "Schreiben nachweisen",
                "Minimum",
                "Firmware",
                "BIOS",
                "Signalfluss",
            ],
            Finds::Custom => &["eigener Sensor", "Eigene Sensoren", "berechnet", "Custom"],
            // The language and the unit are chosen there; both names of the
            // language, for whoever looks for the way back from the other.
            // The units' symbols are the locale's (`pages` in
            // `shell/palette.rs`); not "Temperatureinheit", which "temp"
            // would find before the processor's temperatures.
            Finds::Settings => &[
                "Optionen",
                "Export",
                "Import",
                "Notfallregel",
                "Schwelle",
                "Sprache",
                "Language",
                "Einheit",
                "Celsius",
                "Fahrenheit",
            ],
            Finds::Service => &[
                "Service",
                "Windows-Dienst",
                "Starttyp",
                "Autostart",
                "Neustart",
                "Protokollstufe",
                "Ereignisprotokoll",
            ],
            Finds::Controls => &["Lüfter", "Pumpe", "Ausgang", "Drehzahl"],
            Finds::LogLevel => &["Protokoll", "Log", "Debug", "ausführlich"],
            Finds::Info => &["Version", "Lizenz", "Lizenzen", "Treiber", "Info", "Über"],
            // Both verbs, whichever way the bar happens to stand (ADR-0103).
            Finds::Sidebar => &[
                "Seitenleiste",
                "einklappen",
                "ausklappen",
                "falten",
                "Navigation",
                "Platz",
                "Spalte",
            ],
            Finds::Theme => &[
                "Thema",
                "Darstellung",
                "Design",
                "Farbschema",
                "Erscheinungsbild",
                "Modus",
            ],
            Finds::ThemeSystem => &["Windows", "automatisch"],
            Finds::ThemeLight => &["Light", "hell"],
            Finds::ThemeDark => &["Dark", "Nachtmodus"],
            Finds::Profile => &["Profil", "umschalten", "wechseln"],
            Finds::Setup => &["Assistent", "Ersteinrichtung", "Setup"],
            Finds::Calibrate => &["Kalibrierung", "messen", "Kennlinie"],
            // "Backup", "Sicherung" and "wiederherstellen" lead to the saved
            // copies, not to the export: an earlier state of this machine is
            // more often what such a word is after than a file somebody wrote.
            Finds::RestoreBackup => &[
                "Backup",
                "Sicherung",
                "wiederherstellen",
                "zurücklegen",
                "Kopie",
                "Stand",
                "früher",
                "rückgängig",
            ],
            Finds::ExportConfig => &["Export", "sichern", "Datei", "speichern"],
            Finds::ImportConfig => &["Import", "importieren", "laden", "Datei", "öffnen"],
            Finds::ResumeAll => &[
                "Firmware",
                "BIOS",
                "Regelung",
                "fortsetzen",
                "zurückholen",
                "Kurven",
            ],
            // The words somebody types when the fans have to be the board's
            // again, now.
            Finds::ReleaseAll => &[
                "Firmware",
                "BIOS",
                "Notfall",
                "sicher",
                "zurück",
                "freigeben",
                "Mainboard",
            ],
            // Not "BIOS", "Firmware" or "Mainboard": those are the words of
            // "Alles ans BIOS", which is what somebody after the fans alone
            // wants, and the question this command opens says so.
            Finds::StopService => &["stoppen", "anhalten", "ausschalten", "Service", "Stop"],
            Finds::Quit => &[
                "Programm",
                "verlassen",
                "Infobereich",
                "Tray",
                "Exit",
                "Quit",
            ],
            Finds::Zoom => &[
                "Zoom",
                "Größe",
                "Schriftgröße",
                "größer",
                "kleiner",
                "vergrößern",
                "verkleinern",
                "Skalierung",
                "Ansicht",
                "Lupe",
            ],
        }
    }

    fn kind_label<'a>(&self, kind: &'a str) -> &'a str {
        match kind {
            "temperature" => "Temperatur",
            "speed" => "Drehzahl",
            "voltage" => "Spannung",
            "load" => "Last",
            "clock" => "Takt",
            "power" => "Leistung",
            "throughput" => "Durchsatz",
            "data" => "Speicher",
            "count" => "Anzahl",
            "duration" => "Dauer",
            "signal" => "Signal",
            "current" => "Strom",
            "flow" => "Durchfluss",
            "energy" => "Energie",
            // "Füllstand" and not "Ladestand": the kind is how full anything
            // is; the battery's sensor is called so by its page.
            "level" => "Füllstand",
            other => other,
        }
    }

    fn kind_words(&self, kind: &str) -> &'static [&'static str] {
        match kind {
            "load" => &["Auslastung"],
            "data" => &["Datenmenge", "Arbeitsspeicher"],
            "power" => &["Watt"],
            "count" => &["Zähler"],
            "duration" => &["Zeit", "Stunden", "Betriebszeit"],
            "signal" => &["Signalstärke", "Empfang", "WLAN", "RSSI"],
            "current" => &["Stromstärke", "Ampere"],
            "flow" => &["Durchflussmenge", "Wasserkühlung", "Liter"],
            "energy" => &["Wattstunden", "Kapazität", "Akku"],
            "level" => &["Ladestand", "Ladezustand", "Akku"],
            _ => &[],
        }
    }

    fn reading_name<'a>(&self, reading: &'a str) -> &'a str {
        match reading {
            "package" => "Paket",
            "tctl" => "Tctl",
            other => other,
        }
    }

    fn vendor_name<'a>(&self, vendor: &'a str) -> &'a str {
        match vendor {
            "intel" => "Intel",
            "amd" => "AMD",
            "nvidia" => "NVIDIA",
            other => other,
        }
    }

    fn build_name(&self, integrated: bool) -> &'static str {
        if integrated {
            "im Prozessor"
        } else {
            "eigene Karte"
        }
    }

    /// `blind` is one reason for two places a control can be in (ADR-0026):
    /// back with its own control, at a duty nobody here knows, or at the
    /// fixed duty of its error behaviour - so it is said with both. The
    /// output decides only the word for its own control.
    fn reason(&self, code: &str, duty: Option<f64>, control: &str) -> String {
        let keeper = if control.starts_with("lpc/") || control.starts_with("mock/") {
            "BIOS"
        } else {
            "Gerät"
        };
        let fixed = |what: &str| match duty {
            None => format!("{what} – {keeper} regelt selbst"),
            Some(duty) => format!(
                "{what} – fester Wert {} %",
                shared::decimal(&self.locale, duty)
            ),
        };
        match code {
            "curve" => "Kurve".to_owned(),
            "manual" => "Fester Wert".to_owned(),
            "blind" => fixed("Sensor ausgefallen"),
            "implausible" => fixed("Sensor unplausibel"),
            "hardware" => format!("{keeper} regelt selbst"),
            "emergency" => "Notfall".to_owned(),
            "calibration" => "Kalibrierung".to_owned(),
            "proof" => "Nachweis".to_owned(),
            "foreign" => format!("fremd angesteuert – ans {keeper} zurückgegeben"),
            // The hand-back after the other program's write did not go
            // through: that program alone drives it (ADR-0272).
            "foreign_unreturned" => format!("fremd angesteuert – nicht ans {keeper} zurückgegeben"),
            // Given up on after its writes kept failing (ADR-0223): at
            // full where the hand-back was refused, else with its board.
            "undriveable" if duty.is_some() => format!("{UNDRIVEABLE} – volle Drehzahl"),
            "undriveable" => UNDRIVEABLE.to_owned(),
            // Reached by neither the hand-back nor full speed - a graphics
            // card whose hand-back is not confirmed (found on 2026-11-20).
            "undriveable_unreached" => format!("{UNDRIVEABLE} – {UNREACHED}"),
            // With its board for want of a source of the rule, or at full
            // where it has none to go back to (ADR-0223).
            "source_lost" if duty.is_some() => {
                "Notfallregel ohne Messwert – volle Drehzahl".to_owned()
            }
            "source_lost" => format!("Notfallregel ohne Messwert – {keeper} regelt selbst"),
            // Every output at full on request, in a run whose saved state
            // could not be read (ADR-0223).
            "all_full" => "auf Wunsch 100 %".to_owned(),
            // A pump or the processor's fan stands although it is driven:
            // every output at full, or back with its device's own automatic
            // as in an emergency (ADR-0255; ADR-0041).
            "stall_full" if duty.is_some() => {
                "Pumpe oder CPU-Lüfter steht – volle Drehzahl".to_owned()
            }
            "stall_full" => format!("Pumpe oder CPU-Lüfter steht – {keeper} regelt selbst"),
            _ => self.unknown_word(code),
        }
    }

    /// Two sentences and not one word, because the button is a glyph and
    /// the sentence is its whole name; which of the two is said depends on
    /// what pressing would do.
    fn sidebar_fold(&self) -> &'static str {
        "Seitenleiste einklappen"
    }

    fn sidebar_unfold(&self) -> &'static str {
        "Seitenleiste ausklappen"
    }

    /// Written the way Windows writes it: the German name of the key is
    /// "Strg".
    fn sidebar_fold_key(&self) -> &'static str {
        "Strg+B"
    }

    /// One line for both directions: the reason does not turn round with
    /// the bar (ADR-0103).
    fn sidebar_fold_why(&self) -> &'static str {
        "Mehr Platz für den Inhalt"
    }

    /// "Too narrow" and not "already folded": what one cannot see is that it
    /// is the window saying so and not a choice (ADR-0098).
    fn sidebar_fold_fixed(&self) -> &'static str {
        "Fenster zu schmal"
    }

    fn change_log_level(&self) -> &'static str {
        "Protokollstufe ändern …"
    }

    fn change_log_level_why(&self) -> &'static str {
        "Öffnet die Seite „Dienst“."
    }

    /// "HardwareCockpit" in the title, because "beenden" alone also finds the
    /// service's stop, which is another thing: this ends the window and the
    /// tray, and the service goes on regulating. The line under it does not
    /// name the service, so that "Dienst beenden" finds the stop alone.
    fn quit_app(&self) -> &'static str {
        "HardwareCockpit beenden"
    }

    fn quit_app_why(&self) -> &'static str {
        "Schließt Fenster und Symbol im Infobereich – die Regelung der Lüfter läuft weiter."
    }

    fn theme_command(&self, choice: &str) -> String {
        let name = match choice {
            "light" => "Hell",
            "dark" => "Dunkel",
            _ => "System",
        };
        format!("Thema: {name}")
    }

    fn theme_why_palette(&self) -> &'static str {
        "Ändert nur, wie dieses Fenster aussieht."
    }

    fn theme_in_force(&self) -> &'static str {
        "gewählt"
    }

    fn zoom(&self) -> &'static str {
        "Zoom"
    }

    fn zoom_percent(&self, percent: u32) -> String {
        shared::zoom_percent(&self.locale, percent)
    }

    fn zoom_change(&self) -> &'static str {
        "Zoom ändern"
    }

    fn zoom_in(&self) -> &'static str {
        "Zoom vergrößern"
    }

    fn zoom_out(&self) -> &'static str {
        "Zoom verkleinern"
    }

    fn zoom_reset(&self) -> &'static str {
        "Zoom auf 100 % zurücksetzen"
    }

    /// The keys as the keyboard labels them (`SIDEBAR_FOLD_KEY` says why
    /// "Strg").
    fn zoom_in_key(&self) -> &'static str {
        "Strg+Plus"
    }

    fn zoom_out_key(&self) -> &'static str {
        "Strg+Minus"
    }

    fn zoom_reset_key(&self) -> &'static str {
        "Strg+0"
    }

    fn zoom_step_to(&self, percent: u32) -> String {
        format!("Auf {}", self.zoom_percent(percent))
    }

    fn zoom_now(&self, percent: u32) -> String {
        format!("Derzeit {}", self.zoom_percent(percent))
    }

    /// Short, as the palette writes every such reason (`PROFILE_IN_FORCE`,
    /// `THEME_IN_FORCE`).
    fn zoom_largest(&self) -> &'static str {
        "größte Stufe"
    }

    fn zoom_smallest(&self) -> &'static str {
        "kleinste Stufe"
    }

    fn zoom_at_100(&self) -> &'static str {
        "bereits 100 %"
    }

    /// Said once a copy has been taken.
    fn log_copied(&self) -> &'static str {
        "Kopiert."
    }

    // The five steps of the start screen (ADR-0156).

    fn start_connected(&self) -> &'static str {
        "Mit dem Dienst verbinden"
    }

    fn start_described(&self) -> &'static str {
        "Rechner beschreiben"
    }

    fn start_sensors(&self) -> &'static str {
        "Sensoren"
    }

    fn start_configured(&self) -> &'static str {
        "Konfiguration"
    }

    fn start_hour(&self) -> &'static str {
        "Letzte Stunde"
    }

    /// Translates why there is no connection to the service.
    fn problem(&self, code: Option<&str>) -> String {
        match code {
            None => "Keine Verbindung zum Dienst.".to_owned(),
            // Without `START_SERVICE_HOW`: this is the head of the connection
            // panel, whose last paragraph says the same at more length - the
            // services console and the command beside it
            // (`connection_start`).
            Some("unreachable") => "Der Dienst läuft nicht oder ist nicht erreichbar.".to_owned(),
            // Not "keine Verbindung": there is one, and it leads to the
            // wrong process. Whoever holds that pipe shows any readings and
            // reads every imported configuration - so the sentence says that
            // nothing was sent.
            Some("server_untrusted") => "Auf der Leitung des Dienstes antwortet ein fremder Prozess. HardwareCockpit hat nichts gesendet und zeigt keine Werte von dort. Läuft der Dienst?".to_owned(),
            // `PROTOCOL_APART`.
            Some("protocol_mismatch") => format!(
                "Dienst und Oberfläche sprechen verschiedene Protokollversionen – eine Hälfte wurde aktualisiert, die andere nicht. {REINSTALL}"
            ),
            Some("timeout") => "Der Dienst antwortet nicht.".to_owned(),
            Some(other) => format!("Keine Verbindung zum Dienst. {}", self.unknown_reason(other)),
        }
    }

    /// Who controls the fans while the window cannot see.
    ///
    /// Both halves, because the window cannot tell them apart: a lost pipe
    /// looks the same whether the service still runs and only the window
    /// lost it, or the service has ended and handed every output back
    /// (`restore()`, hard rule 1). The third sentence says that, rather than
    /// leaving the reader to guess which of the two the window means.
    fn connection_consequence(&self) -> &'static str {
        "Läuft der Dienst noch, regelt er weiter. Ist er beendet, steuert das BIOS alle Lüfter. Welches von beiden gilt, kann dieses Fenster nicht sehen."
    }

    /// Since when, as a time of day and as how long that is.
    fn connection_lost_at(&self, at: &str, lasted: &str) -> String {
        format!("Getrennt um {at}, seit {lasted}.")
    }

    /// How long that is, coarse enough to read at a glance: seconds for the
    /// first minute, whole minutes for the first hour, then hours and
    /// minutes. Coarser than `lasted_for`, which counts an occasion to the
    /// second: this one ticks on screen, and a number that changes every
    /// second for an hour is noise.
    fn outage_lasted(&self, seconds: u64) -> String {
        shared::outage_lasted(seconds)
    }

    /// A moment, as the clock of this machine writes it.
    fn moment(&self, unix_ms: u64) -> String {
        shared::moment(&self.locale, unix_ms)
    }

    /// Said once, over the lists, while there is no connection.
    ///
    /// Without one no frame arrives, so every reading on screen is a dash.
    /// Saying that outright is the difference between a machine with no
    /// sensors and a window that has lost the service.
    fn stale(&self) -> &'static str {
        "Es kommen keine Messwerte mehr an – die Listen zeigen nur noch die zuletzt gemeldeten Namen."
    }

    /// How old what is still on screen is - the charts end there.
    fn last_readings_at(&self, at: &str) -> String {
        format!("Die letzten Messwerte sind von {at}; die Verläufe enden dort.")
    }

    /// That nobody has to press anything for the window to come back.
    fn connection_retries(&self, seconds: u64) -> String {
        format!(
            "Das Fenster versucht es alle {seconds} s von selbst wieder und verbindet sich, sobald der Dienst antwortet."
        )
    }

    /// The same after a refusal that lasts, which is tried at growing
    /// intervals.
    fn connection_retries_growing(&self) -> &'static str {
        "Das Fenster versucht es in wachsenden Abständen, mindestens einmal pro Minute, von selbst wieder."
    }

    /// What to do, where starting the service is the way and the window
    /// offers no button for it: the services console, or the command that
    /// does the same from an elevated prompt. Where it does offer the button,
    /// the line reads `connection_start_by_hand` instead.
    fn connection_start(&self, service: &str) -> String {
        format!(
            "Dienst starten: Windows-Dienste › {service}, oder in einer Eingabeaufforderung als Administrator:"
        )
    }

    /// The same two ways as `connection_start`, where they stand under the
    /// button as what works when the button cannot: a prompt declined by
    /// somebody who has no administrator at hand, a command line that is
    /// missing.
    fn connection_start_by_hand(&self, service: &str) -> String {
        format!(
            "Oder von Hand: Windows-Dienste › {service}, oder in einer Eingabeaufforderung als Administrator:"
        )
    }

    /// The button beside that command.
    fn copy_command(&self) -> &'static str {
        "Befehl kopieren"
    }

    /// The button beside a path.
    ///
    /// It names what it takes rather than only that it takes something, so
    /// that the word stands on its own where it is read out of its row -
    /// "Kopieren" beside a path is a verb looking for an object. The same
    /// word for every row: which path it is, is the row's business and not
    /// the button's.
    fn info_copy_path(&self) -> &'static str {
        "Pfad kopieren"
    }

    fn info_copy_address(&self) -> &'static str {
        "Adresse kopieren"
    }

    /// Where the service says what went wrong, when it has named its folder.
    fn connection_log(&self) -> &'static str {
        "Was der Dienst zuletzt geschrieben hat, steht in:"
    }

    /// The same before it has ever said where: the place it writes by
    /// default.
    fn connection_log_default(&self) -> &'static str {
        "Was der Dienst zuletzt geschrieben hat, steht am Standardort:"
    }

    /// The button that starts the service from the window (2026-10-10).
    ///
    /// The window has no right to start a service and gains none: it
    /// runs the command line elevated and Windows asks the person first. The
    /// verb is the one the line beside it used before there was a button.
    fn service_start(&self) -> &'static str {
        "Dienst starten"
    }

    /// Said beside the button, before the click and not by the prompt that
    /// follows it - the same promise `ELEVATION_WHY` makes on the settings
    /// page, in the few words a panel over every page has room for.
    fn service_start_asks(&self) -> &'static str {
        "Windows fragt dafür nach Administratorrechten."
    }

    /// The button once the command line has reported the service as running
    /// and the window has not connected yet - a few seconds at most
    /// (`SETTLE` in `shell/starting.rs`). While Windows is still asking, or
    /// starting, it says `WAITING_FOR_WINDOWS`.
    ///
    /// "Läuft" and not "gestartet": the command line answers the same for a
    /// service that was running already (`crates/hwcockpit/src/service.rs`,
    /// `Controlled::Already`), and then nothing was started.
    fn service_start_connecting(&self) -> &'static str {
        "Dienst läuft – verbindet …"
    }

    /// The button while Windows is asking.
    fn waiting_for_windows(&self) -> &'static str {
        "Wartet auf Windows …"
    }

    /// Said when the command line reported the service as running and the
    /// window still has no connection a few seconds later.
    ///
    /// Not a failure of the start, and not a success anybody can see: a
    /// service that ended again right after it started looks like this, so
    /// does one that takes long to open its pipe, and so does one that was
    /// running all along and cannot be reached for another reason. What is
    /// known is what Windows said, so that is what the sentence says. The
    /// window goes on trying either way, which the panel says two lines
    /// further up.
    fn service_runs_silent(&self) -> &'static str {
        "Windows meldet, dass der Dienst läuft – diesem Fenster antwortet er aber noch nicht. Das Fenster versucht es weiter."
    }

    /// Why the button did not start the service.
    ///
    /// The codes are those of every change through the elevated command line
    /// (`elevated_refusal`), and two of the sentences are the same ones. The
    /// rest are written again, because those speak of a setting that was or
    /// was not changed.
    ///
    /// `service_held` is the one end of a start the command line tells
    /// apart: the service ended again at once because another run of it holds
    /// the hardware (`ended_code` in `crates/hwcockpit/src/service.rs`,
    /// ADR-0248, decided on 2026-11-15), and the folder of the log is no help
    /// there - the run that ended wrote none.
    ///
    /// `elevated_failed` says that the window cannot tell why, because it
    /// cannot: the command line's exit code is the same for a service that is
    /// not installed, one that is disabled and one that started and ended
    /// again for any other reason (`crates/hwcockpit/src/service.rs`, `run`).
    /// It points at what can tell - the folder of the log, where the panel
    /// shows it (`log`), and
    /// Windows' own list of services. `unreachable` is among the codes
    /// for the commands that ask the service something; this one asks
    /// Windows, and should the code come all the same it means as little as
    /// the other.
    ///
    /// `timeout` does not say "not started": the command line was still
    /// running after thirty seconds, and the service may yet come.
    fn service_start_refusal(&self, code: &str, log: bool) -> String {
        match code {
            "declined" => format!("{ELEVATION_DECLINED} Gestartet wurde nichts."),
            "timeout" => "Die Kommandozeile ist nicht rechtzeitig fertig geworden. Ob der Dienst läuft, weiß dieses Fenster erst, wenn er antwortet – dann verbindet es sich von selbst.".to_owned(),
            "cli_missing" => format!("Der Dienst wurde nicht gestartet. {CLI_MISSING}"),
            "service_held" => format!("Der Dienst hat sich gleich wieder beendet: {SERVICE_HELD}"),
            "elevated_failed" | "unreachable" => format!(
                "Der Dienst ließ sich nicht starten. Warum, kann dieses Fenster nicht sehen – möglich ist, dass er nicht installiert ist, deaktiviert ist oder sich gleich wieder beendet hat. {} er installiert und aktiviert ist, zeigen die Windows-Dienste.",
                if log {
                    "Was er zuletzt geschrieben hat, steht im Ordner unten; ob"
                } else {
                    "Ob"
                }
            ),
            "internal_error" => "Der Start ist in diesem Programm selbst gescheitert, nicht am Dienst (interner Fehler). Der Weg von Hand darunter bleibt.".to_owned(),
            other => format!("Der Start ist gescheitert. {}", self.unknown_reason(other)),
        }
    }

    /// Names of the presets, as they appear on the cards and as profiles.
    fn preset_name<'a>(&self, id: &'a str) -> &'a str {
        match id {
            "leise" => "Leise",
            "ausgewogen" => "Ausgewogen",
            "leistung" => "Leistung",
            other => other,
        }
    }

    /// A role by its name - in the choice, and in the name of its curves.
    /// Names the chart of a sensor kind.
    fn history_title(&self, kind: &str) -> String {
        match kind {
            "temperature" => "Temperaturverlauf".to_owned(),
            "speed" => "Drehzahlverlauf".to_owned(),
            other => format!("Verlauf: {}", self.kind_label(other)),
        }
    }

    /// Says how much of a kind a chart draws - even where the two numbers
    /// are the same: four of four is still a choice between those four and
    /// another four, and a count that only appeared on a large machine would
    /// be a control nobody found on a small one.
    fn charted(&self, drawn: usize, total: usize) -> String {
        let sensors = if total == 1 { "Sensor" } else { "Sensoren" };
        format!("{drawn} von {total} {sensors}")
    }

    /// Why a chart stops at four lines. The limit is a measured one, not a
    /// matter of taste, and the words say so - otherwise it reads like an
    /// arbitrary cut-off.
    fn why_four(&self) -> &'static str {
        "Ein Diagramm zeichnet höchstens vier Linien: Mehr Farben lassen sich – auch bei Farbfehlsichtigkeit – nicht mehr zuverlässig unterscheiden."
    }

    /// The sheet that picks them: what is being chosen, not the count again,
    /// which stands on the button that opened it.
    fn pick_lines(&self) -> &'static str {
        "Welche Linien"
    }

    /// Where the count alone is not a verb.
    fn pick_open(&self) -> &'static str {
        "Linien wählen"
    }

    fn picked(&self, drawn: usize, most: usize) -> String {
        format!("{drawn} von {most} gewählt")
    }

    /// Said before it happens rather than after: a list that quietly drops a
    /// line somebody chose two clicks ago did something nobody asked for.
    fn pick_full(&self) -> &'static str {
        "Alle Plätze sind belegt – ein weiterer Haken nimmt den ersten wieder weg."
    }

    fn pick_all(&self) -> &'static str {
        "Mehr Sensoren dieser Art hat diese Maschine nicht."
    }

    fn range_label(&self, minutes: u32) -> String {
        shared::range_label(minutes)
    }

    fn span_entry(&self, minutes: u32) -> String {
        shared::capitalised(&self.chart_window(minutes))
    }

    fn span_of(&self, chart: &str, minutes: u32) -> String {
        format!("Zeitraum: {chart}, {}", shared::range_label(minutes))
    }

    fn span_small(&self) -> &'static str {
        "Kleine Diagramme"
    }

    fn span_small_of(&self, minutes: u32) -> String {
        format!(
            "Zeitraum der kleinen Diagramme, {}",
            shared::range_label(minutes)
        )
    }

    fn chart_window(&self, minutes: u32) -> String {
        match minutes {
            60 => "letzte Stunde".to_owned(),
            1 => "letzte Minute".to_owned(),
            hours if hours > 60 => format!("letzte {} Stunden", hours / 60),
            minutes => format!("letzte {minutes} Minuten"),
        }
    }

    /// Written under a chart that draws a band, because a band is not a
    /// reading.
    fn chart_band(&self) -> &'static str {
        "Spanne je Bildpunkt"
    }

    fn chart_band_why(&self) -> &'static str {
        "Im gezeigten Zeitraum liegen mehr Messwerte, als das Diagramm Bildpunkte breit ist. Die Fläche zeigt deshalb die Spanne je Bildpunkt – vom kleinsten zum größten Wert –, die Linie den Mittelwert."
    }

    /// Three words on the chart beside the boundary, in the ink the axis is
    /// numbered in: a remark on how the chart draws, not a reading.
    fn chart_minutes(&self) -> &'static str {
        "davor: je Minute"
    }

    fn chart_minutes_said(&self, clock: &str) -> String {
        format!(
            "Vor {clock} je Minute zusammengefasst: die Linie ist der Mittelwert, die Fläche reicht vom tiefsten zum höchsten Wert der Minute."
        )
    }

    fn chart_moment(&self, clock: &str, label: &str) -> String {
        format!("Markiert um {clock}: {label}.")
    }

    fn chart_at(&self) -> &'static str {
        "Messwerte zu diesem Zeitpunkt"
    }

    fn no_history(&self) -> &'static str {
        "Noch keine Messwerte aufgezeichnet."
    }

    fn chart_read(&self) -> &'static str {
        "Messwerte im Diagramm ablesen"
    }

    fn chart_keys(&self) -> &'static str {
        "Pfeiltasten: eine Messung weiter, mit Umschalt zehn. Pos1 und Ende: älteste und neueste Messung. Esc: Fadenkreuz ausblenden."
    }

    fn chart_read_none(&self) -> &'static str {
        "Kein Zeitpunkt gewählt"
    }

    fn chart_at_said(&self, when: &str, readings: &[(&str, Option<f64>, &str)]) -> String {
        let parts: Vec<String> = readings
            .iter()
            .map(|(name, value, kind)| match value {
                None => format!("{name} keine Messung"),
                Some(_) => format!(
                    "{name} {}",
                    shared::reading_with_unit(&self.locale, *value, kind)
                ),
            })
            .collect();
        format!("{when}: {}", parts.join(", "))
    }

    fn chart_summary(&self) -> &'static str {
        "Zusammenfassung des gezeigten Zeitraums"
    }

    fn chart_line_summary(
        &self,
        name: &str,
        summary: &crate::charts::text::Summary,
        kind: &str,
    ) -> String {
        use crate::charts::text::Trend;
        if summary.current.is_none() {
            return format!("{name}: keine Messwerte im gezeigten Zeitraum.");
        }
        let said = |value: Option<f64>| shared::reading_with_unit(&self.locale, value, kind);
        let trend = match summary.trend {
            None => "",
            Some(Trend::Rising) => ", steigend",
            Some(Trend::Falling) => ", fallend",
            Some(Trend::Steady) => ", gleichbleibend",
        };
        format!(
            "{name}: jetzt {}, niedrigster Wert {}, höchster {}, Mittel {}{trend}.",
            said(summary.current),
            said(summary.min),
            said(summary.max),
            said(summary.mean)
        )
    }

    fn with_unit(&self, title: &str, named: &str) -> String {
        shared::with_unit(title, named)
    }

    /// The right end of the time under a small hour: the newest reading.
    fn hour_now(&self) -> &'static str {
        "jetzt"
    }

    /// What is on record and not what a full window would hold: whole
    /// minutes from the first full one, seconds under it.
    fn hour_began(&self, seconds: f64) -> String {
        match shared::began(seconds) {
            shared::Began::Seconds(whole) => format!("vor {whole} s"),
            shared::Began::Minutes(minutes) => format!("vor {minutes} min"),
            shared::Began::Hours(hours) => format!("vor {hours} h"),
        }
    }

    fn hour_minute(&self) -> &'static str {
        "je Minute"
    }

    fn hour_summary(&self, name: &str, lowest: &str, highest: &str, now: &str) -> String {
        format!("{name} im Verlauf: niedrigster Wert {lowest}, höchster {highest}, jetzt {now}.")
    }

    fn memory_in_use(&self) -> &'static str {
        "In Verwendung"
    }

    fn memory_standby(&self) -> &'static str {
        "Standby"
    }

    /// The one part a reader cannot know from the word, and the one that
    /// makes "verfügbar" so much more than "frei".
    fn memory_standby_why(&self) -> &'static str {
        "Hält Windows mit alten Inhalten vor und gibt es sofort her, wenn ein Programm Speicher braucht."
    }

    fn memory_free(&self) -> &'static str {
        "Frei"
    }

    fn memory_available(&self) -> &'static str {
        "Verfügbar"
    }

    fn data_like(&self, value: f64, like: f64) -> String {
        shared::data_like(&self.locale, value, like)
    }

    fn role_name<'a>(&self, role: &'a str) -> &'a str {
        match role {
            "cpu" => "CPU",
            "case" => "Gehäuse",
            "radiator" => "Radiator",
            "pump" => "Pumpe",
            other => other,
        }
    }

    // A reading that is not valid, and the trust of a chip's readings.

    fn value_as_of(&self, at: &str) -> String {
        format!("Stand {at}")
    }

    fn value_stale(&self) -> &'static str {
        "veraltet"
    }

    fn value_stale_why(&self, at: Option<&str>) -> String {
        match at {
            None => "Veralteter Wert: die Quelle liefert keine gültigen Messwerte mehr. Gezeigt wird der letzte; eine Kurve auf diesem Sensor ist in ihrem Fehlerverhalten.".to_owned(),
            Some(at) => format!("Veralteter Wert, zuletzt gültig um {at}: die Quelle liefert seitdem keine gültigen Messwerte. Gezeigt wird der letzte; eine Kurve auf diesem Sensor ist in ihrem Fehlerverhalten."),
        }
    }

    fn value_missing(&self) -> &'static str {
        "fehlt"
    }

    fn value_missing_why(&self, at: Option<&str>) -> String {
        match at {
            None => "Kein Messwert: der Dienst meldet für diesen Sensor keinen Wert.".to_owned(),
            Some(at) => format!(
                "Kein Messwert seit {at}: der Dienst meldet für diesen Sensor keinen Wert mehr."
            ),
        }
    }

    fn value_invalid(&self) -> &'static str {
        "ungültig"
    }

    fn value_invalid_why(&self) -> &'static str {
        "Der Dienst meldet diesen Wert als ungültig, in einem Zustand, den diese Version von HardwareCockpit nicht kennt."
    }

    fn moment_with_day(&self, unix_ms: u64) -> String {
        self.locale.moment(unix_ms, Moment::DayTime)
    }

    fn trust_mark(&self, code: Option<&str>) -> &'static str {
        match code {
            Some("contradicted") => "Vermutlich falsch",
            Some("from-tables") => "Ungeprüft",
            Some("self-checked") => "Selbst geprüft",
            _ => "",
        }
    }

    fn trust_why(&self, code: Option<&str>) -> &'static str {
        match code {
            Some("contradicted") => {
                "Die Register dieses Chips widersprechen der Karte, mit der HardwareCockpit sie liest. Die Werte werden trotzdem gezeigt – wer dieses Board kennt, sieht einen falschen sofort, und nur so wird der Fehler je gefunden. Verlass dich nicht darauf."
            }
            // Since ADR-0047, for a processor too (on AMD, Tctl and the
            // chiplets): the words fit a chip's map and a processor's
            // registers alike.
            Some("from-tables") => {
                "Was diese Register bedeuten, stammt aus veröffentlichten Registerbelegungen, nicht aus einer Dokumentation des Herstellers, und wurde auf keiner Maschine überprüft – auch nicht auf dieser. Die Werte sind plausibel und unbestätigt."
            }
            Some("self-checked") => {
                "Der Chip nennt seinen Hersteller, und HardwareCockpit spricht ihn richtig an – beides in Registern mit genau einer richtigen Antwort geprüft. Belegt ist damit die Familie und der Zugriff, nicht dieses eine Modell; welches es ist, sagt die Erkennung. Bestätigt gegen echte Hardware ist es damit noch nicht."
            }
            _ => "",
        }
    }

    // The overview's grid and the pieces every card draws.

    fn no_layout(&self) -> &'static str {
        "Der Dienst hat noch keine Hardware gemeldet."
    }

    fn no_layout_offline(&self) -> &'static str {
        "Ohne Verbindung zum Dienst ist keine Hardware bekannt."
    }

    fn open_page(&self, name: &str) -> String {
        format!("Seite „{name}“ öffnen")
    }

    fn no_reading(&self) -> &'static str {
        "Gerade kein gültiger Messwert."
    }

    // The overview's band.

    fn system_state(&self) -> &'static str {
        "Systemzustand"
    }

    fn warmest_value(&self) -> &'static str {
        "Wärmster Wert"
    }

    fn emergency(&self) -> &'static str {
        "Notfall"
    }

    fn rule_active_why(&self) -> &'static str {
        "Die Notfallregel hält gerade alle geregelten Lüfter auf 100 % oder gibt sie ihrem Gerät zurück, bis der Prozessor unter die Austrittsschwelle fällt. Lüfter ohne Profil regelt weiter das BIOS."
    }

    /// ADR-0253: the device in the processor's place, with its exit where
    /// one device holds and its rule is described; several hold until each
    /// is under its own.
    fn rule_active_devices_why(&self, names: &[&str], exit: Option<&str>) -> String {
        let quoted: Vec<String> = names.iter().map(|name| format!("„{name}“")).collect();
        let quoted: Vec<&str> = quoted.iter().map(String::as_str).collect();
        let which = listed(&quoted);
        match (quoted.len(), exit) {
            (0, _) => self.rule_active_why().to_owned(),
            (1, Some(exit)) => format!(
                "Die Notfallregel hält gerade alle geregelten Lüfter auf 100 % oder gibt sie ihrem Gerät zurück, bis {which} unter die Austrittsschwelle von {exit} fällt. Lüfter ohne Profil regelt weiter das BIOS."
            ),
            (1, None) => format!(
                "Die Notfallregel hält gerade alle geregelten Lüfter auf 100 % oder gibt sie ihrem Gerät zurück, bis {which} unter die Austrittsschwelle fällt. Lüfter ohne Profil regelt weiter das BIOS."
            ),
            _ => format!(
                "Die Notfallregeln halten gerade alle geregelten Lüfter auf 100 % oder geben sie ihrem Gerät zurück, bis {which} unter ihre Austrittsschwellen fallen. Lüfter ohne Profil regelt weiter das BIOS."
            ),
        }
    }

    fn emergency_why(&self) -> &'static str {
        "Eine Temperaturgrenze ist überschritten – alle geregelten Lüfter laufen auf 100 % oder sind zurück bei ihrem Gerät."
    }

    fn emergency_action(&self) -> &'static str {
        "Prüfe, warum der Prozessor so heiß wird."
    }

    /// ADR-0253: the device is named in the title and in the row of what
    /// tripped it, so the sentence needs no name.
    fn emergency_device_action(&self) -> &'static str {
        "Prüfe, warum die Grafikkarte oder das Laufwerk so heiß wird – Luftstrom im Gehäuse, Staub, Last."
    }

    fn alarm_to_processor(&self) -> &'static str {
        "Zum Prozessor"
    }

    /// "Eintritt" as the processor's page names the threshold
    /// (`rule_enter`).
    fn emergency_entry(&self, at: &str) -> String {
        format!("Eintritt bei {at}")
    }

    /// The emergency rule is armed, but nothing is reading its sources
    /// (ADR-0059) - or what they read cannot be believed (ADR-0081). Not an
    /// alarm: what is gone is the safeguard behind the curves, and it goes
    /// quietly, which is why it has to be said out loud.
    fn emergency_source_lost(&self) -> &'static str {
        "Notfallregel ohne Messwert"
    }

    /// Since ADR-0223 the others do not regulate on for long: after
    /// thirty seconds every output goes back to its board.
    fn emergency_source_lost_why(&self) -> &'static str {
        "Die Notfallregel bekommt von keiner ihrer Quellen einen brauchbaren Messwert und kann deshalb nicht auslösen: keinen, einen unmöglichen oder einen, der sich trotz wechselnder Last zehn Minuten nicht bewegt hat. Kurven an dieser Temperatur gehen in ihr Fehlerverhalten. Hält das 30 Sekunden an, gibt HardwareCockpit jeden Lüfter ans BIOS zurück – einen USB-Ausgang auf volle Drehzahl –, bis der Messwert 30 Sekunden lang wieder da ist."
    }

    /// Another program holds a bus (ADR-0083): which source, that HardwareCockpit
    /// forces nothing, and the way out.
    fn bus_busy(&self) -> &'static str {
        "Hardwarezugang belegt"
    }

    fn bus_busy_why(&self, prefixes: &[String]) -> String {
        format!(
            "Ein anderes Programm hält den Zugang zu {} fest. HardwareCockpit wartet, statt dazwischenzugreifen: Die Messwerte dort fehlen, und die Lüfter daran steuert HardwareCockpit erst wieder an, wenn der Zugang frei wird. Beende das Programm, das ihn gerade belegt.",
            prefixes.join(", ")
        )
    }

    /// The same band while the service says `bus_held` of some of them
    /// (ADR-0220): the fans taken over there are not waiting for
    /// their next duty but stuck at their last, and neither full speed nor
    /// the handback reaches them.
    fn bus_held_why(&self, prefixes: &[String], held: &[String]) -> String {
        format!(
            "Ein anderes Programm hält den Zugang zu {} fest. HardwareCockpit wartet, statt dazwischenzugreifen: Die Messwerte dort fehlen, und die übernommenen Lüfter an {} bleiben bei ihrer letzten Ansteuerung, bis der Zugang frei wird – weder volle Drehzahl noch die Rückgabe erreicht sie. Beende das Programm, das ihn gerade belegt.",
            prefixes.join(", "),
            held.join(", ")
        )
    }

    /// Readings that stopped while the connection stands: the pipe
    /// answers, the frames do not come.
    fn readings_overdue(&self, at: &str) -> String {
        format!("Seit {at} kommen keine Messwerte an, obwohl die Verbindung steht.")
    }

    fn state_overdue(&self) -> &'static str {
        "Messwerte veraltet"
    }

    fn messages_disconnected(&self) -> &'static str {
        "Keine Verbindung zum Dienst – was er meldet, ist gerade nicht zu sehen."
    }

    fn alarms_heading(&self) -> &'static str {
        "Alarme"
    }

    fn alarms_none(&self) -> &'static str {
        "Kein Alarm."
    }

    fn alarm_acknowledge(&self) -> &'static str {
        "Quittieren"
    }

    fn alarms_acknowledge_all(&self) -> &'static str {
        "Alle quittieren"
    }

    fn alarms_acknowledge_failed(&self) -> &'static str {
        "Der Dienst hat das Quittieren nicht angenommen – bitte noch einmal versuchen."
    }

    /// Acknowledging is operating, like setting a duty (ADR-0105).
    fn alarms_locked(&self) -> &'static str {
        "Quittieren braucht das Recht „Bedienen“ – sehen kann diese Alarme jeder."
    }

    /// The word beside an entry's mark: the priority while it is active,
    /// and that it is over once it has cleared.
    fn alarm_rank(&self, priority: &str, cleared: bool) -> String {
        if cleared {
            return "ERLEDIGT".to_owned();
        }
        match priority {
            "high" => "HOCH".to_owned(),
            "medium" => "MITTEL".to_owned(),
            other => other.to_uppercase(),
        }
    }

    /// What an alarm is about, in one line; `name` is the output's or the
    /// sensor's where it has a source.
    fn alarm_title(&self, code: &str, name: Option<&str>) -> String {
        let it = name.map_or_else(String::new, |name| format!(" „{name}“"));
        match code {
            // A graphics card's or a drive's own rule names its device
            // (ADR-0253); the processor's alarm has no source.
            "emergency" if name.is_some() => {
                format!(
                    "Notfall durch{it} – alle geregelten Lüfter auf 100 % oder zurück bei ihrem Gerät"
                )
            }
            "emergency" => {
                "Notfall – alle geregelten Lüfter auf 100 % oder zurück bei ihrem Gerät".to_owned()
            }
            "pump_stopped" => format!("Pumpe{it} steht still"),
            "fan_stopped" => format!("Lüfter{it} steht still"),
            "emergency_source_lost" => "Notfallregel ohne Messwert".to_owned(),
            "sensor_failed" if name.is_none() => "Kurve ohne Messwert".to_owned(),
            "sensor_failed" => format!("Kurve von{it} ohne Messwert"),
            "foreign_writer" if name.is_none() => {
                "Ein anderes Programm steuert einen Ausgang".to_owned()
            }
            "foreign_writer" => format!("Ein anderes Programm steuert{it}"),
            // Its source is a backend's prefix, which no layout names
            // (ADR-0220).
            "bus_held" if name.is_none() => BUS_HELD.to_owned(),
            "bus_held" => format!("Zugang zu{it} blockiert"),
            // ADR-0223.
            "control_undriveable" if name.is_none() => UNDRIVEABLE_TITLE.to_owned(),
            "control_undriveable" => format!("Ausgang{it} {UNDRIVEABLE}"),
            "state_unreadable" => STATE_UNREADABLE.to_owned(),
            _ => format!("Alarm{it}: {}", self.unknown_word(code)),
        }
    }

    /// The sentence under the title: what it means and what to do
    /// (ADR-0105). `priority` tells the processor's fan from a case fan: a
    /// `fan_stopped` is high for that role alone, and only that one runs the
    /// other fans at full (ADR-0255).
    fn alarm_consequence(
        &self,
        code: &str,
        priority: &str,
        duty: Option<f32>,
        held_s: Option<f32>,
    ) -> String {
        let driven = duty.map_or_else(String::new, |duty| {
            let held = held_s.map_or_else(String::new, |held| {
                format!(" über {} s", shared::rounded(held))
            });
            format!(
                "Ansteuerung {} %, Drehzahl 0{held}. ",
                shared::rounded(duty)
            )
        });
        match code {
            // The band's words for it (`emergency_why`): the regulated fans,
            // at full or back with their device (ADR-0028, ADR-0175).
            "emergency" => format!(
                "Alle geregelten Lüfter laufen auf 100 % oder sind zurück bei ihrem Gerät. {}",
                self.emergency_action()
            ),
            "pump_stopped" => format!("{driven}{PUMP_STOPPED_ACTION}"),
            "fan_stopped" if priority == "high" => format!("{driven}{CPU_FAN_STOPPED_ACTION}"),
            "fan_stopped" => format!("{driven}Prüfe das Kabel und identifiziere den Lüfter."),
            "emergency_source_lost" => SOURCE_LOST_ACTION.to_owned(),
            "sensor_failed" => format!(
                "Die Kurve hat{} keinen Messwert; der Ausgang ist in seinem Fehlerverhalten. Öffne die Kurve.",
                held_s.map_or_else(String::new, |held| format!(" seit über {} s", shared::rounded(held)))
            ),
            "foreign_writer" => "HardwareCockpit hat den Ausgang ans BIOS zurückgegeben und regelt ihn nicht mehr – auch die Notfallregel greift dort nicht. Hol ihn zurück, sobald das andere Programm beendet ist.".to_owned(),
            "bus_held" => BUS_HELD_ACTION.to_owned(),
            "control_undriveable" => UNDRIVEABLE_ACTION.to_owned(),
            "state_unreadable" => STATE_UNREADABLE_WHY.to_owned(),
            _ => String::new(),
        }
    }

    /// ADR-0272: the hand-back after the other program's write did not go
    /// through, and nothing is written to the output any more.
    fn foreign_unreturned_action(&self) -> &'static str {
        "HardwareCockpit konnte den Ausgang nicht ans BIOS zurückgeben – das andere Programm steuert ihn allein, und auch die Notfallregel greift dort nicht. Hol ihn zurück, sobald das andere Programm beendet ist."
    }

    fn undriveable_unreached_action(&self) -> &'static str {
        UNREACHED_ACTION
    }

    fn alarm_since(&self, at: &str) -> String {
        format!("seit {at}")
    }

    fn alarm_acknowledged(&self) -> &'static str {
        "quittiert"
    }

    fn alarm_cleared(&self, at: &str) -> String {
        format!("beendet {at}")
    }

    fn alarm_to_control(&self) -> &'static str {
        "Zu den Ausgängen"
    }

    fn alarm_to_curves(&self) -> &'static str {
        "Kurve öffnen"
    }

    fn alarm_to_graphics(&self, index: usize, count: usize) -> String {
        format!("Zur {}", self.graphics_label(index, count))
    }

    fn alarm_to_drives(&self) -> &'static str {
        "Zu den Datenträgern"
    }

    fn alarm_reclaim(&self) -> &'static str {
        "Zurückholen"
    }

    fn unsaved_changes(&self) -> &'static str {
        "ungespeicherte Änderungen"
    }

    /// `names` are the curves the draft changes (`unsaved_curves` in
    /// `curves/steps.rs`): one or two by name, more as the first and a count.
    /// None where only a profile or a custom sensor changed - then the page
    /// is named, since that is where the changes are.
    fn close_unsaved(&self, names: &[String]) -> String {
        self.unsaved_asking(names, "Fenster trotzdem schließen?")
    }

    /// What closing without saving does to the draft, and what it leaves
    /// alone - only that answer loses it, now that another stores it first.
    fn close_unsaved_body(&self) -> &'static str {
        "Ohne Speichern geht der Entwurf verloren. Was gespeichert ist, gilt weiter."
    }

    /// The three answers. Each says what happens, so none needs the
    /// question to be understood: "Schließen" alone could be read as closing
    /// this dialog, and "Abbrechen" as cancelling the edit.
    fn close_discard(&self) -> &'static str {
        "Ohne Speichern schließen"
    }

    fn close_keep_editing(&self) -> &'static str {
        "Weiter bearbeiten"
    }

    /// "Übernehmen" as the editor's button says it, since it stores as that
    /// does.
    fn close_apply(&self) -> &'static str {
        "Übernehmen und schließen"
    }

    /// Where the program ends rather than the window - the tray's
    /// "Beenden", the palette's "HardwareCockpit beenden" -, "Fenster … schließen"
    /// would promise that HardwareCockpit stays in the tray, which is the opposite
    /// of what was asked for: the heading asks about ending HardwareCockpit, in
    /// the verb of the menu's entry and the palette's command, and the two
    /// answers that let go say it as well. "Weiter bearbeiten" and the
    /// body hold for both.
    fn quit_unsaved(&self, names: &[String]) -> String {
        self.unsaved_asking(names, "HardwareCockpit trotzdem beenden?")
    }

    fn quit_discard(&self) -> &'static str {
        "Ohne Speichern beenden"
    }

    fn quit_apply(&self) -> &'static str {
        "Übernehmen und beenden"
    }

    fn messages_open(&self) -> &'static str {
        "Meldungen anzeigen"
    }

    fn messages(&self) -> &'static str {
        "Meldungen"
    }

    fn window_buttons(&self) -> &'static str {
        "Fenster"
    }

    fn window_minimise(&self) -> &'static str {
        "Minimieren"
    }

    fn window_maximise(&self) -> &'static str {
        "Maximieren"
    }

    fn window_restore(&self) -> &'static str {
        "Verkleinern"
    }

    fn window_close(&self) -> &'static str {
        "Schließen"
    }

    fn navigation(&self) -> &'static str {
        "Hauptnavigation"
    }

    fn status_bar(&self) -> &'static str {
        "Zustand des Dienstes"
    }

    fn log_strip(&self) -> &'static str {
        "Protokollleiste"
    }

    fn log_strip_height(&self) -> &'static str {
        "Höhe der Protokollleiste"
    }

    fn log_strip_press(&self) -> &'static str {
        "Ziehen ändert die Höhe. Ein Klick, die Eingabe- oder die Leertaste wechselt zwischen der üblichen und der größten Höhe; die Pfeiltasten ändern sie um eine Zeile, Pos1 und Ende auf die kleinste und die größte."
    }

    fn log_strip_lines(&self) -> &'static str {
        "Protokollzeilen – eine Zeile öffnet sie auf der Protokollseite"
    }

    fn start_steps(&self) -> &'static str {
        "Fenster wird vorbereitet"
    }

    fn start_step_state(&self, state: &str) -> &'static str {
        match state {
            "running" => "läuft",
            "done" => "erledigt",
            "failed" => "fehlgeschlagen",
            _ => "wartet",
        }
    }

    fn dismiss(&self) -> &'static str {
        "Meldung schließen"
    }

    fn palette(&self) -> &'static str {
        "Befehlspalette"
    }

    fn profile_tabs(&self) -> &'static str {
        "Profile"
    }

    fn new_from_template(&self) -> &'static str {
        "Neue Kurve aus Vorlage"
    }

    fn add_curve(&self) -> &'static str {
        "Kurve hinzufügen"
    }

    fn profile_menu(&self, profile: &str) -> String {
        format!("Aktionen für Profil „{profile}“")
    }

    fn curve_menu(&self, curve: &str) -> String {
        format!("Aktionen für Kurve „{curve}“")
    }

    fn profile_name_for(&self, profile: &str) -> String {
        format!("Neuer Name für „{profile}“")
    }

    fn zoom_name(&self, percent: u32) -> String {
        format!("Zoom {}, ändern", self.zoom_percent(percent))
    }

    fn explanation_open(&self) -> &'static str {
        "Erklärung anzeigen"
    }

    fn explanation(&self) -> &'static str {
        "Erklärung"
    }

    fn explanation_of(&self, topic: &str) -> String {
        format!("Erklärung: {topic}")
    }

    fn curve_name(&self) -> &'static str {
        "Name der Kurve"
    }

    fn plot_point_label(&self, index: usize, count: usize) -> String {
        format!("Stützpunkt {} von {count}", index + 1)
    }

    fn curve_point_role(&self) -> &'static str {
        "Stützpunkt"
    }

    fn curve_point_keys(&self, rpm: bool, big_step: f64) -> String {
        let value = if rpm { "Drehzahl" } else { "Leistung" };
        format!(
            "Pfeile ←/→: Temperatur, ↑/↓: {value}, mit Umschalt in {big_step}er-Schritten; Escape setzt die Schritte zurück. Einfg fügt daneben einen Punkt ein, Entf entfernt ihn."
        )
    }

    fn now_said(
        &self,
        celsius: f64,
        target: Option<f64>,
        actual: Option<f64>,
        why: Option<&str>,
        si: &str,
    ) -> String {
        let spoken = if si == self.si_rpm() {
            "Umdrehungen pro Minute"
        } else {
            self.percent_mode()
        };
        let parts: Vec<String> = [
            target.map(|target| format!("Soll {} {spoken} (hohler Kreis)", target.round())),
            actual.map(|actual| format!("Ist {} {spoken} (gefüllter Punkt)", actual.round())),
        ]
        .into_iter()
        .flatten()
        .collect();
        let reason = why.map_or_else(String::new, |why| format!(" – {why}"));
        format!(
            "Betriebspunkt bei {}: {}{reason}.",
            self.locale.temperature(celsius, Places::default()),
            parts.join(", ")
        )
    }

    fn band_said(&self, held: f64, from: f64, to: f64, room: f64) -> String {
        let degrees = |celsius: f64| self.locale.temperature(celsius, Places::to(1));
        format!(
            "Die Kurve hält {}; ihr Hystereseband reicht von {} bis {}, noch {} bis zur Reaktion.",
            degrees(held),
            degrees(from),
            degrees(to),
            self.locale.temperature_delta(room, Places::to(1))
        )
    }

    fn plot_point_value(&self, celsius: f64, value: f64, si: &str) -> String {
        let spoken = if si == self.si_rpm() {
            "Umdrehungen pro Minute"
        } else {
            self.percent_mode()
        };
        format!(
            "{}, {} {spoken}",
            self.locale.temperature(celsius, Places::default()),
            value.round()
        )
    }

    fn board_choose(&self) -> &'static str {
        "Werte wählen"
    }

    fn board_values(&self) -> &'static str {
        "Werte des Mainboards"
    }

    fn control_duty(&self) -> &'static str {
        "Ansteuerung"
    }

    fn control_speed(&self) -> &'static str {
        "Drehzahl"
    }

    fn control_source(&self) -> &'static str {
        "Quelle"
    }

    fn control_source_many(&self) -> &'static str {
        "mehrere Fühler"
    }

    fn control_source_none(&self) -> &'static str {
        "kein Fühler"
    }

    fn follows_curve(&self) -> &'static str {
        "folgt"
    }

    fn control_follows(&self, curve: &str) -> String {
        format!("folgt {curve}")
    }

    fn control_fixed(&self, percent: f64) -> String {
        format!(
            "fest auf {} %",
            self.locale.figure(percent, Digits::most(0))
        )
    }

    /// "BIOS" for a board chip's output, "Gerät" for a device's.
    fn control_by_itself(&self, control: &str) -> String {
        let keeper = if control.starts_with("lpc/") || control.starts_with("mock/") {
            "BIOS"
        } else {
            "Gerät"
        };
        format!("das {keeper} regelt selbst")
    }

    fn curve_kind<'a>(&self, kind: &'a str) -> &'a str {
        match kind {
            "graph" => "Graph",
            "linear" => "Linear",
            "flat" => "Fest",
            // Not "Mix": that is the custom sensor that combines
            // temperatures. This kind combines the duties of other curves.
            "mix" => "Kombination",
            "trigger" => "Trigger",
            "sync" => "Sync",
            "auto" => "Zielwert",
            other => other,
        }
    }

    fn mix_operation<'a>(&self, operation: &'a str) -> &'a str {
        match operation {
            "max" => "Maximum",
            "min" => "Minimum",
            "average" => "Mittelwert",
            "sum" => "Summe",
            "subtract" => "Differenz",
            other => other,
        }
    }

    fn cycle(&self) -> &'static str {
        "Regelzyklus"
    }

    fn cycle_every(&self, seconds: f64, cycles: f64) -> Option<String> {
        if !seconds.is_finite() || !cycles.is_finite() || cycles < 1.0 {
            return None;
        }
        Some(format!(
            "{} s je Zyklus",
            self.locale.figure(seconds / cycles, Digits::exactly(1))
        ))
    }

    #[expect(clippy::cast_precision_loss, reason = "a count of cycles")]
    fn cycles_said(&self, cycles: u64) -> String {
        let count = self.locale.figure(cycles as f64, Digits::default());
        self.locale.plural(
            cycles as f64,
            format!("{count} Zyklus"),
            format!("{count} Zyklen"),
        )
    }

    fn regulation_outputs(&self) -> &'static str {
        "Ausgänge der Regelung"
    }

    fn output_opens(&self, name: &str) -> String {
        format!("„{name}“ auf der Seite „{}“ öffnen", self.control())
    }

    fn trouble_foreign(&self) -> &'static str {
        "Fremdes Programm"
    }

    fn trouble_unreached(&self) -> &'static str {
        UNREACHED
    }

    fn trouble_full(&self) -> &'static str {
        "läuft voll"
    }

    fn overview_alarms_waiting(&self, count: usize) -> String {
        format!(
            "{} – noch nicht quittiert",
            self.alarms_unacknowledged(count)
        )
    }

    fn overview_alarms_open(&self, count: usize) -> String {
        format!(
            "{} – quittiert, {} aber noch",
            self.alarms_open(count),
            if count == 1 { "besteht" } else { "bestehen" }
        )
    }

    fn overview_alarms_where(&self) -> &'static str {
        "Quittieren kannst du auf der Karte des Ausgangs oder in der Liste hinter dem Zustand in der Kopfzeile."
    }

    fn open_events(&self) -> &'static str {
        "Ereignisverlauf öffnen"
    }

    fn warning(&self, code: &str) -> String {
        match code {
            "driver_unavailable" => "Der Kerneltreiber ist nicht verfügbar – Mainboard-Sensoren fehlen.".to_owned(),
            // Installed and not used (ADR-0013): the same consequence as
            // above, and a cause of its own.
            "driver_outdated" => "Der Kerneltreiber ist zu alt – Mainboard-Sensoren fehlen.".to_owned(),
            // There and refused for its signature (ADR-0234): not PawnIO's
            // publisher's file, replaced or damaged (ADR-0269).
            "driver_untrusted" => "Die Bibliothek des Kerneltreibers trägt keine gültige Signatur – Mainboard-Sensoren fehlen.".to_owned(),
            // PawnIO's publisher's, with a certificate this build does not
            // know yet (ADR-0269): what helps is an update of HardwareCockpit.
            "driver_certificate_new" => "PawnIO ist mit einem Zertifikat signiert, das diese Version von HardwareCockpit noch nicht kennt – Mainboard-Sensoren fehlen.".to_owned(),
            // An older library than this build loads (ADR-0269), said as
            // an older package is.
            "driver_library_outdated" => "Die Bibliothek des Kerneltreibers ist zu alt – Mainboard-Sensoren fehlen.".to_owned(),
            // There and not loaded for a newer interface.
            "driver_too_new" => "Der Kerneltreiber ist zu neu – Mainboard-Sensoren fehlen.".to_owned(),
            "no_mainboard_chip" => "Es wurde kein unterstützter Mainboard-Chip erkannt.".to_owned(),
            "emergency_unarmed" => "Die Notfallregel hat keine Quelle – HardwareCockpit übernimmt keinen Lüfter.".to_owned(),
            "unguarded" => "Eine Schutzfunktion des Dienstes ist nicht angelaufen – HardwareCockpit übernimmt keinen Lüfter.".to_owned(),
            "data_directory_unsafe" => "Der Datenordner des Dienstes ließ sich nicht absichern – HardwareCockpit übernimmt keinen Lüfter.".to_owned(),
            other => format!("Der Dienst meldet etwas, das diese Version der Oberfläche nicht kennt: „{other}“."),
        }
    }

    fn warning_why(&self, code: &str) -> Option<&'static str> {
        match code {
            "driver_unavailable" => Some(
                "Ohne den Treiber erreicht HardwareCockpit den Mainboard-Chip nicht; dessen Temperaturen und Lüfter fehlen dann.",
            ),
            // Why an installed driver is not used at all rather than in part:
            // which modules an older package runs has not been measured.
            "driver_outdated" => Some(
                "Installiert ist eine ältere Version von PawnIO, als diese Version von HardwareCockpit nutzt. Welche Module eine ältere ausführt, ist nicht geprüft – HardwareCockpit nutzt sie deshalb nicht, und die Mainboard-Sensoren und -Lüfter fehlen, bis die mitgelieferte Version installiert ist.",
            ),
            // The words ADR-0234 decided, kept for a file that is not
            // PawnIO's publisher's (ADR-0269).
            "driver_untrusted" => Some(
                "HardwareCockpit lädt PawnIOLib.dll aus dem Ordner von PawnIO nur, wenn Windows ihre Signatur bestätigt und sie vom Herausgeber von PawnIO stammt. Hier ist das nicht so – die Datei wurde ersetzt oder ist beschädigt. Ohne sie erreicht HardwareCockpit den Mainboard-Chip nicht; dessen Temperaturen und Lüfter fehlen, und die Lüfter bleiben beim BIOS. PawnIO noch einmal zu installieren legt die Datei wieder an.",
            ),
            // That the file is genuine, that an update of HardwareCockpit is what
            // helps, and that installing PawnIO again does not - the
            // installation keeps the newer PawnIO (ADR-0269).
            "driver_certificate_new" => Some(
                "HardwareCockpit lädt PawnIOLib.dll aus dem Ordner von PawnIO nur mit einem Zertifikat des Herausgebers von PawnIO, das es kennt. Die Datei hier stammt vom Herausgeber, ihr Zertifikat kennt diese Version von HardwareCockpit aber noch nicht. Ein Update von HardwareCockpit nutzt PawnIO wieder; PawnIO noch einmal zu installieren ändert daran nichts. Bis dahin erreicht HardwareCockpit den Mainboard-Chip nicht; dessen Temperaturen und Lüfter fehlen, und die Lüfter bleiben beim BIOS.",
            ),
            // Worded as an older package is (ADR-0269): the file is older,
            // and the PawnIO HardwareCockpit carries puts the right one back.
            "driver_library_outdated" => Some(
                "Im Ordner von PawnIO liegt eine ältere PawnIOLib.dll, als diese Version von HardwareCockpit nutzt. HardwareCockpit lädt sie deshalb nicht: Ohne sie erreicht es den Mainboard-Chip nicht; dessen Temperaturen und Lüfter fehlen, und die Lüfter bleiben beim BIOS. Die Version von PawnIO zu installieren, die mit HardwareCockpit kam, legt die richtige Datei wieder an.",
            ),
            // Why a newer driver is not used, and that the way out is a
            // newer HardwareCockpit rather than the driver this one carries.
            "driver_too_new" => Some(
                "Installiert ist eine Version von PawnIO mit einer neueren Schnittstelle, als diese Version von HardwareCockpit kennt. Ihre Aufrufe könnten anderes erwarten als bisher – HardwareCockpit nutzt sie deshalb nicht, und die Mainboard-Sensoren und -Lüfter fehlen, bis HardwareCockpit aktualisiert ist. Die Lüfter bleiben so lange beim BIOS.",
            ),
            "no_mainboard_chip" => Some(
                "Auf diesem Mainboard sitzt kein Chip, den HardwareCockpit sicher kennt. Er wird deshalb weder gelesen noch angesteuert.",
            ),
            "emergency_unarmed" => Some(
                "Die Notfallregel bringt alle geregelten Lüfter auf 100 %, wenn der Prozessor an seine Grenze kommt. Dafür muss HardwareCockpit seine Temperatur lesen können – hier kann es das nicht, etwa weil der Prozessor zu neu oder zu alt ist oder der Treiber fehlt. Ohne diesen Schutz übernimmt HardwareCockpit keinen Lüfter; sie bleiben beim BIOS.",
            ),
            "unguarded" => Some(
                "Zwei Schutzfunktionen gehören zu jedem übernommenen Lüfter: der Wächter, der eine hängende Regelung bemerkt und den Dienst neu starten lässt, und die Meldung von Windows vor dem Standby, auf die hin HardwareCockpit die Lüfter ans BIOS zurückgibt. Eine davon ist beim Start nicht angelaufen – warum, steht im Protokoll des Dienstes. Bis zum nächsten Start bleiben alle Lüfter beim BIOS.",
            ),
            // What happened, what the run does about it and the way out
            // (ADR-0221): an administrator, and the entry the service wrote
            // to the Windows event log whatever its setting says.
            "data_directory_unsafe" => Some(
                "Im Datenordner (%ProgramData%\\HardwareCockpit) hält der Dienst die Konfiguration und den gesicherten Zustand der Lüfter. Ein anderes Konto hat ihn angelegt oder an einen anderen Ort umgelenkt, und der Dienst konnte das nicht beheben. Deshalb liest er nur: Er schreibt dort nichts und übernimmt keinen Lüfter – sie bleiben beim BIOS. Ein Administrator entfernt, was im Weg ist, und startet den Dienst neu; im Windows-Ereignisprotokoll steht ein Eintrag dazu.",
            ),
            _ => None,
        }
    }

    fn driver_versions(&self, installed: &str, minimum: &str) -> String {
        format!("Installiert ist {installed}, genutzt wird ab {minimum}.")
    }

    /// Where the service reports no driver it can load.
    fn driver_install(&self) -> &'static str {
        "Treiber installieren"
    }

    /// Where it reports one older than it uses: the package the installation
    /// carries put in its place, nothing looked up anywhere.
    fn driver_renew(&self) -> &'static str {
        "Treiber erneuern"
    }

    fn driver_installing(&self) -> &'static str {
        "Treiber wird installiert …"
    }

    fn driver_installed(&self) -> &'static str {
        "Der Treiber ist installiert, und der Dienst wurde neu gestartet."
    }

    /// Installed, and not in use before Windows is restarted: an answer,
    /// not a fault.
    fn driver_reboot(&self) -> &'static str {
        "Der Treiber ist installiert und braucht einen Neustart des Rechners. Bis dahin liest HardwareCockpit nur und steuert keine Lüfter."
    }

    fn driver_install_refusal(&self, code: &str) -> String {
        match code {
            "declined" => format!("{ELEVATION_DECLINED} Installiert wurde nichts."),
            "timeout" => "Die Kommandozeile ist nicht rechtzeitig fertig geworden. Ob der Treiber installiert ist, zeigt dieses Fenster, sobald der Dienst es meldet.".to_owned(),
            "cli_missing" => format!("Der Treiber wurde nicht installiert. {CLI_MISSING}"),
            "elevated_failed" | "unreachable" => "Der Treiber ließ sich nicht installieren, oder der Dienst startete danach nicht wieder. Warum, sagt „hwcockpit driver install“ in einer Eingabeaufforderung, die als Administrator läuft. Fehlt das Installationsprogramm des Treibers, legt eine neue Installation von HardwareCockpit es wieder hin.".to_owned(),
            // Decided on 2026-11-14: as the command line says it
            // (`driver_setup_altered` in `crates/hwcockpit/src/words/de.rs`).
            "setup_altered" => "Das Installationsprogramm des Treibers ist nicht das, das mit HardwareCockpit kam: Seine Prüfsumme (SHA-256) stimmt nicht, darum wurde es nicht gestartet, und installiert wurde nichts. Die Installation von HardwareCockpit zu wiederholen legt das richtige wieder hin.".to_owned(),
            // ADR-0248, decided on 2026-11-15: the restart after the setup
            // found another run of the service holding the hardware.
            "service_held" => format!("Der Treiber ist installiert, der Dienst hat sich nach dem Neustart aber gleich wieder beendet: {SERVICE_HELD}"),
            "internal_error" => "Die Installation ist in diesem Programm selbst gescheitert, nicht am Treiber (interner Fehler). Von Hand geht es mit „hwcockpit driver install“ in einer Eingabeaufforderung, die als Administrator läuft.".to_owned(),
            other => format!("Die Installation ist gescheitert. {}", self.unknown_reason(other)),
        }
    }

    fn release_all(&self) -> &'static str {
        "Alles ans BIOS"
    }

    fn resume_all(&self) -> &'static str {
        "Regelung wieder aufnehmen"
    }

    fn needs_operate_release(&self) -> &'static str {
        "Zum Freigeben fehlt das Recht „Bedienen“. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an."
    }

    fn needs_operate_resume(&self) -> &'static str {
        "Zum Wiederaufnehmen fehlt das Recht „Bedienen“. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an."
    }

    fn active_profile(&self) -> &'static str {
        "Aktives Profil"
    }

    fn needs_operate_profile(&self) -> &'static str {
        "Zum Umschalten fehlt das Recht „Bedienen“. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an."
    }

    fn profile_switched(&self, name: &str) -> String {
        format!("Profil „{name}“ ist aktiv.")
    }

    fn profile_switched_why(&self) -> &'static str {
        "Die Lüfter folgen ab dem nächsten Regelzyklus seinen Kurven."
    }

    fn profile_regulates_nothing(&self) -> &'static str {
        "Dieses Profil regelt keinen Lüfter – alle Ausgänge folgen jetzt dem BIOS."
    }

    fn profile_not_switched(&self) -> &'static str {
        "Profil nicht gewechselt."
    }

    fn profile_refusal(&self, code: &str) -> String {
        match code {
            "not_found" => "Dieses Profil gibt es nicht mehr – vielleicht wurde es gerade entfernt.".to_owned(),
            "unauthorized" => self.needs_operate_profile().to_owned(),
            "validation_failed" => "Der Dienst hat den Wechsel abgelehnt: Die Konfiguration wäre damit ungültig.".to_owned(),
            "unreachable" => "Der Dienst läuft nicht oder ist nicht erreichbar – umgeschaltet wurde nichts. Starte den Dienst unter Windows-Dienste › HardwareCockpit; danach verbindet sich das Fenster von selbst wieder.".to_owned(),
            "timeout" => "Der Dienst hat nicht geantwortet – ob umgeschaltet wurde, zeigt der Schalter, sobald er wieder antwortet.".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn activate_profile(&self, name: &str) -> String {
        format!("Profil „{name}“ aktivieren")
    }

    fn profile_in_force(&self) -> &'static str {
        "aktiv"
    }

    fn needs_service(&self) -> &'static str {
        "Braucht den Dienst"
    }

    fn needs_operate_right(&self) -> &'static str {
        "Braucht „Bedienen“"
    }

    fn board_name(&self, name: &str) -> String {
        match name {
            "+3V Standby" => format!(
                "{} Standby",
                shared::rail_name(&self.locale, "+3.3V").unwrap_or_else(|| name.to_owned())
            ),
            "CMOS Battery" => "CMOS-Batterie".to_owned(),
            other => shared::rail_name(&self.locale, other).unwrap_or_else(|| other.to_owned()),
        }
    }

    fn board_choice(&self) -> &'static str {
        "Werte im Systemzustand"
    }

    fn board_choice_hint(&self) -> &'static str {
        "Was angehakt ist, steht im Systemzustand. Von den Temperaturen des Mainboards zählt nur, was angehakt ist, als wärmster Wert. Ein leeres Namensfeld gibt den Namen der Hardware zurück."
    }

    fn board_first_choice(&self) -> &'static str {
        "Noch nichts gewählt – es steht die Erstauswahl: Temperaturen, die stimmen können, Lüfter, die drehen, und Spannungen, an denen etwas anliegt."
    }

    fn board_restore(&self) -> &'static str {
        "Erstauswahl wiederherstellen"
    }

    fn board_divided(&self) -> &'static str {
        "Teiler aus Board-Tabelle"
    }

    fn board_divided_why(&self) -> &'static str {
        "Die Spannung am Pin, umgerechnet mit dem Teiler, den die Board-Tabelle für dieses Board nennt – auf diesem Board nicht nachgeprüft."
    }

    fn needs_operate_board(&self) -> &'static str {
        "Zum Wählen und Umbenennen fehlt das Recht „Bedienen“. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an."
    }

    fn setting_needs_service(&self) -> &'static str {
        "Ohne Verbindung zum Dienst lässt sich nichts ändern: Er hält die Konfiguration, und nur er schreibt sie."
    }

    fn board_group<'a>(&self, kind: &'a str) -> &'a str {
        match kind {
            "temperature" => "Temperaturen",
            "speed" => "Lüfter",
            "voltage" => "Spannungen",
            other => other,
        }
    }

    fn board_show(&self, name: &str) -> String {
        format!("„{name}“ im Systemzustand zeigen")
    }

    fn board_rename(&self, hardware: &str) -> String {
        format!("Name für „{hardware}“")
    }

    fn doubt_mark<'a>(&self, doubt: &'a str) -> &'a str {
        match doubt {
            "no_sensor" => "kein Fühler?",
            "no_fan" => "kein Lüfter?",
            "stands" => "steht",
            "unused" => "unbelegt?",
            // Without a question mark: it is what the board's table says,
            // not a guess from the readings (ADR-0159).
            "unconnected" => "laut Tabelle unbelegt",
            "unread" => "kein Messwert",
            other => other,
        }
    }

    fn doubt_why(&self, doubt: &str) -> String {
        match doubt {
            "no_sensor" => format!(
                "Liest die ganze Stunde {} oder mehr oder fiel unter {} – an diesem Eingang hängt wohl kein Fühler.",
                self.locale.temperature(100.0, Places::default()),
                self.locale.temperature(10.0, Places::default())
            ),
            "no_fan" => "0 U/min, obwohl der Ausgang die ganze Zeit ansteuert – an diesem Anschluss hängt wohl kein Lüfter.".to_owned(),
            "stands" => "Steht – 0 U/min bei Ausgang 0 oder ohne gelesenen Ausgang.".to_owned(),
            "unused" => format!(
                "Bleibt unter {} V – an diesem Eingang ist wohl nichts angeschlossen.",
                self.locale.figure(0.2, Digits::default())
            ),
            "unconnected" => "Die Board-Tabelle führt diesen Eingang auf diesem Board als nicht angeschlossen.".to_owned(),
            "unread" => "Hat in der ganzen aufgezeichneten Zeit keinen Wert geliefert – der Chip hat diesen Eingang wohl abgeschaltet.".to_owned(),
            _ => String::new(),
        }
    }

    fn store_refusal(&self, code: &str, warnings: &str) -> String {
        match code {
            "needs_confirmation" if warnings.is_empty() => {
                "Der Dienst warnt vor dieser Änderung. Hier lässt sie sich nicht bestätigen."
                    .to_owned()
            }
            "needs_confirmation" => format!(
                "Der Dienst warnt vor dieser Änderung: {warnings} Hier lässt sie sich nicht bestätigen."
            ),
            other => self.save_problem(other),
        }
    }

    fn save_problem(&self, code: &str) -> String {
        match code {
            "conflict" => "Jemand anders hat inzwischen gespeichert. Lade die Konfiguration neu und übertrage deine Änderung darauf.".to_owned(),
            "validation_failed" => "Der Dienst hat die Konfiguration abgelehnt.".to_owned(),
            "needs_manage" => "Dafür fehlt das Recht „Verwalten“. Das hat HardwareCockpit nur, wenn es als Administrator läuft: Beende es über das Symbol im Infobereich (Beenden) und starte es mit Rechtsklick › „Als Administrator ausführen“ neu.".to_owned(),
            "unauthorized" => "Zum Ändern fehlt das Recht „Bedienen“. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an.".to_owned(),
            "unreachable" => "Der Dienst läuft nicht oder ist nicht erreichbar – gespeichert wurde nichts. Starte den Dienst unter Windows-Dienste › HardwareCockpit; danach verbindet sich das Fenster von selbst wieder.".to_owned(),
            "timeout" => "Der Dienst hat nicht geantwortet – ob gespeichert wurde, ist offen. Lade die Konfiguration neu.".to_owned(),
            "protocol_error" => format!("Dienst und Oberfläche verstehen einander nicht – vermutlich stammen sie aus verschiedenen Versionen; welche, steht unter Info › Komponenten. {REINSTALL}"),
            other => self.unknown_reason(other),
        }
    }

    fn setup_heading(&self) -> &'static str {
        "Einrichtung"
    }

    fn setup_offer(&self) -> &'static str {
        "Noch regelt HardwareCockpit keinen Lüfter – alle Ausgänge folgen dem BIOS."
    }

    fn setup_what(&self) -> &'static str {
        "Vier Schritte: Hardware erkennen, Lüfter kalibrieren, Voreinstellung wählen, fertig."
    }

    fn start_setup(&self) -> &'static str {
        "Einrichtung starten"
    }

    fn setup_not_now(&self) -> &'static str {
        "Später"
    }

    fn setup_hide(&self) -> &'static str {
        "Ausblenden"
    }

    fn setup_no_writable(&self) -> &'static str {
        "Einrichten lässt sich auf diesem Rechner nichts: HardwareCockpit hat keinen Ausgang gefunden, den dieser Stand ansteuern darf – das Schreiben ist für den Chip auf diesem Mainboard noch nicht geprüft, oder es gibt keinen. Die Lüfter bleiben beim BIOS; die Messwerte zeigt HardwareCockpit trotzdem."
    }

    fn setup_needs_operate(&self) -> &'static str {
        "Zum Einrichten fehlt das Recht „Bedienen“. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an."
    }

    // The overview's row of the hardware.

    fn cpu_temperature(&self) -> &'static str {
        "Temperatur"
    }

    fn cpu_cores(&self) -> &'static str {
        "Kerne"
    }

    fn cpu_peak(&self) -> &'static str {
        "Spitze"
    }

    fn cpu_power(&self) -> &'static str {
        "Leistung"
    }

    fn cpu_spread(&self) -> &'static str {
        "Spanne"
    }

    fn chiplet_peak(&self) -> &'static str {
        "Wärmstes Chiplet"
    }

    fn chiplet_spread(&self) -> &'static str {
        "Spanne der Chiplets"
    }

    fn throttle_point(&self) -> &'static str {
        "Drosselpunkt"
    }

    fn core_band(&self, low: f64, high: f64) -> String {
        format!(
            "{} – {}",
            self.locale.temperature_figure(low, Places::default()),
            self.locale.temperature(high, Places::default())
        )
    }

    fn core_band_marked(&self, low: f64, high: f64, mark: f64) -> String {
        format!(
            "{} · {} {}",
            self.core_band(low, high),
            self.throttle_point(),
            self.locale.temperature(mark, Places::default())
        )
    }

    fn spread(&self, kelvin: f64) -> String {
        self.locale.temperature_delta(kelvin, Places::default())
    }

    fn graphics_engines(&self) -> &'static str {
        "Engines"
    }

    fn engine_share(&self, shown: usize, all: usize) -> String {
        format!("{shown} von {all}")
    }

    fn graphics_load(&self) -> &'static str {
        "Auslastung"
    }

    fn dedicated_memory(&self) -> &'static str {
        "Eigener Speicher"
    }

    fn shared_memory(&self) -> &'static str {
        "Geteilter Speicher"
    }

    // A graphics unit's page.

    fn graphics_missing(&self, index: usize, count: usize) -> String {
        if count == 0 {
            "Der Dienst meldet keine Grafik. Gelesen werden die Grafik in Intel-Prozessoren sowie NVIDIA- und AMD-Karten.".to_owned()
        } else {
            let only = if count == 1 {
                "eine".to_owned()
            } else {
                count.to_string()
            };
            format!(
                "Diese Adresse nennt {GRAPHICS} {}, der Dienst meldet aber nur {only}.",
                index + 1
            )
        }
    }

    /// The graphics are read and never written; the tag beside the name
    /// says so.
    fn graphics_read_only_why(&self) -> &'static str {
        "HardwareCockpit liest die Grafik nur – an ihr wird nichts eingestellt."
    }

    fn load_total(&self) -> &'static str {
        "Gesamt"
    }

    /// Said in place of the total while the service says it has none yet:
    /// the first cycle, which has nothing to take a difference from.
    fn load_no_reading(&self) -> &'static str {
        "Noch kein Wert – die Auslastung ergibt sich erst aus zwei Messungen."
    }

    fn load_total_why(&self) -> &'static str {
        "Gesamt ist die höchste Auslastung einer Engine – so zählt auch der Task-Manager."
    }

    /// The one scale on the graphics page that needs no second reading to
    /// exist: an engine's running time over the time that passed
    /// (ADR-0024).
    fn engine_scale(&self) -> &'static str {
        "Laufzeit geteilt durch verstrichene Zeit, 0 bis 100 %"
    }

    /// A count and never a headline reading: how many rows the picture
    /// under it has, the folded ones among them.
    fn engine_count(&self, count: usize) -> String {
        if count == 1 {
            "1 Engine".to_owned()
        } else {
            format!("{count} Engines")
        }
    }

    /// "Weitere" where rows stand over the line; where every engine rested
    /// there are no others to be further than.
    fn engines_rested(&self, count: usize, others: bool) -> String {
        if others {
            format!("{count} weitere ohne Last in der letzten Stunde")
        } else if count == 1 {
            "Ohne Last in der letzten Stunde".to_owned()
        } else {
            format!("Alle {count} ohne Last in der letzten Stunde")
        }
    }

    fn graphics_history(&self) -> &'static str {
        "Verlauf"
    }

    /// What is being chosen, not what the buttons do: they carry the
    /// readings' own names.
    fn graphics_chart_choice(&self) -> &'static str {
        "Messwert im Verlauf"
    }

    fn memory(&self) -> &'static str {
        "Speicher"
    }

    fn of(&self) -> &'static str {
        "von"
    }

    fn memory_share(&self, percent: f64) -> String {
        format!("{} % belegt", self.locale.figure(percent, Digits::most(0)))
    }

    /// It names whose amount it is: a scale that is a setting of Windows
    /// and not a property of the unit is one the card has to say.
    fn memory_scale(&self, total: &str) -> String {
        format!("Geteilter Speicher: 0 bis {total}, so viel überlässt Windows der Grafik")
    }

    fn own_memory_scale(&self, total: &str) -> String {
        format!("Eigener Speicher: 0 bis {total}, so viel hat die Karte")
    }

    fn shared_memory_why(&self) -> &'static str {
        "Arbeitsspeicher des Systems, den Windows der Grafik überlässt – was sie davon belegt, fehlt den Programmen."
    }

    fn not_read(&self) -> &'static str {
        "nicht gelesen"
    }

    fn power_needs_pawnio(&self) -> &'static str {
        "Leistung: Sie kommt aus dem RAPL-Zähler der Grafik, gelesen über PawnIO. Das darf nur ein Dienst mit den Rechten für den Treiber – als Windows-Dienst hat er sie, als Konsolenprozess ohne Administratorrechte nicht."
    }

    /// The service names the library only once it gives one of them, so a
    /// library that is there and gives none looks the same as one that is
    /// missing - and the sentence says both.
    fn library_missing(&self, names: &[&str]) -> String {
        format!(
            "{}: Sie kommen aus Intels Steuerbibliothek (ControlLib.dll, mit dem Grafiktreiber installiert). Die fehlt, oder sie meldet für diesen Adapter keinen dieser Werte.",
            listed(names)
        )
    }

    /// Said once, as a name with a list behind it.
    fn graphics_unreported(&self) -> &'static str {
        "Nicht gemeldet"
    }

    /// What is missing of a card is missing because nobody asked it, not
    /// because the card is silent (ADR-0041).
    fn card_read_so_far(&self) -> &'static str {
        "Mehr liest HardwareCockpit von dieser Karte bisher nicht – was hier fehlt, meldet die Karte vielleicht, wird aber nicht abgefragt."
    }

    fn graphics_rest(&self) -> &'static str {
        "Weitere Messwerte"
    }

    fn graphics_more_sensors(&self) -> &'static str {
        "Weitere Sensoren dieser Einheit"
    }

    fn temperature_shown(&self, name: &str) -> String {
        format!(
            "Gezeigt ist der Sensor „{name}“. Die übrigen Temperaturen dieser Einheit stehen unter „Weitere Sensoren dieser Einheit“."
        )
    }

    fn pci_id(&self) -> &'static str {
        "PCI-Kennung"
    }

    /// As the processor's strip names its throttling point (ADR-0215).
    fn graphics_throttles(&self) -> &'static str {
        "Drosselt ab"
    }

    /// Who states the number, and what HardwareCockpit does with the highest
    /// temperature before damage: a curve on the card's temperature is
    /// checked ten kelvin under it (ADR-0109).
    fn graphics_throttles_why(&self, highest: Option<f64>) -> String {
        let reported =
            "Ab dieser Temperatur drosselt der Treiber die Karte – so meldet er es über Windows.";
        match highest {
            None => reported.to_owned(),
            Some(highest) => format!(
                "{reported} Bis {} bleibt sie nach seiner Angabe unbeschädigt; eine Kurve auf ihrer Temperatur prüft HardwareCockpit deshalb bei {}, {} darunter.",
                self.celsius(highest),
                self.celsius(highest - 10.0),
                self.kelvin(10.0)
            ),
        }
    }

    fn source_load_memory(&self) -> &'static str {
        "Auslastung, Speicher"
    }

    fn source_telemetry(&self) -> &'static str {
        "Takt, Temperatur, Spannung"
    }

    /// Named rather than fixed: the two libraries give different things.
    fn source_from(&self, names: &[&str]) -> String {
        listed(names)
    }

    /// The prefix and not a name of HardwareCockpit's: everything the unit
    /// publishes stands under it.
    fn graphics_ids_why(&self) -> &'static str {
        "Damit beginnt jede Sensorkennung dieser Einheit – so steht sie in der Sensorliste und in der Konfiguration."
    }

    fn d3dkmt(&self) -> &'static str {
        "D3DKMT"
    }

    fn d3dkmt_origin(&self) -> &'static str {
        "Statistik des Windows-Grafikkerns – ohne Treiber, ohne Administratorrechte"
    }

    /// Without the maker's name: the file name beside it says which one
    /// this is (ADR-0041).
    fn library_origin(&self) -> &'static str {
        "Steuerbibliothek des Herstellers, kommt mit dem Grafiktreiber"
    }

    fn not_loaded(&self) -> &'static str {
        "nicht geladen"
    }

    /// "Lüfter" and not NVAPI's "Kühler": one thing on one page has one
    /// name.
    fn fans(&self) -> &'static str {
        "Lüfter"
    }

    fn no_fan_integrated(&self) -> &'static str {
        "Die Grafik im Prozessor hat keinen eigenen Lüfter – der Prozessorkühler kühlt sie mit."
    }

    /// Not regulating and not knowing are two different states, and the
    /// foot of the card is where the first one is said.
    fn card_fans_foot(&self, coolers: usize, stand: CoolersStand) -> String {
        if coolers == 0 {
            return "Die Lüfter einer Grafikkarte regelt HardwareCockpit noch nicht – und von dieser Karte meldet der Dienst keinen.".to_owned();
        }
        match stand {
            CoolersStand::Unproven => "Die Lüfter dieser Karte regelt HardwareCockpit erst, wenn „Schreiben nachweisen“ an ihnen bestanden ist; bis dahin regelt die Karte sie selbst. Was die Karte über sie sagt, steht oben unter „Lüfter“.",
            CoolersStand::Writable => "Die Lüfter dieser Karte kann HardwareCockpit regeln – welcher Kurve sie folgen, legt jedes Profil unter „Profile & Kurven“ fest. Was die Karte über sie sagt, steht oben unter „Lüfter“.",
            CoolersStand::Read => "Die Lüfter dieser Karte regelt HardwareCockpit noch nicht. Gelesen sind sie: was die Karte über sie sagt, steht oben unter „Lüfter“.",
        }
        .to_owned()
    }

    /// In place of "nur lesend" once the proof has passed on the card's
    /// model (ADR-0188).
    fn graphics_fans_written_tag(&self) -> &'static str {
        "Lüfter regelbar"
    }

    fn graphics_fans_written_why(&self) -> &'static str {
        "Das Schreiben der Lüfter ist an diesem Kartenmodell nachgewiesen: HardwareCockpit kann sie regeln, wie das Profil es verlangt. Alles andere an der Karte liest HardwareCockpit nur."
    }

    fn cooler_tacho(&self) -> &'static str {
        "Drehzahlsensor"
    }

    fn cooler_tacho_why(&self) -> &'static str {
        "Den Sensor nennt die Karte selbst für diesen Lüfter."
    }

    /// Not "nicht gemeldet": nothing was withheld, the card has no such
    /// instrument.
    fn cooler_no_tacho(&self) -> &'static str {
        "keiner"
    }

    fn cooler_no_tacho_why(&self) -> &'static str {
        "Die Karte nennt für diesen Lüfter keinen Drehzahlsensor – ob und wie schnell sich etwas dreht, ist an ihr nicht abzulesen."
    }

    /// The level the driver reports, and whose figure it is (decided on
    /// 2026-10-19).
    fn cooler_floor_reported(&self) -> &'static str {
        "Niedrigste Lüfterstufe laut Treiber"
    }

    fn cooler_unmeasured(&self) -> &'static str {
        "Die Karte meldet keine Drehzahl – ob überhaupt ein Lüfter angebaut ist, lässt sich von hier aus nicht sagen."
    }

    /// Read from the card and not taken from a table (F-031, ADR-0041).
    fn cooler_floor_why(&self, percent: f64) -> String {
        format!(
            "Weniger als {} % nimmt diese Karte nicht an – eine Vorgabe darunter hebt sie still auf diesen Wert. HardwareCockpit liest die Grenze aus der Karte, statt sie zu schätzen.",
            shared::decimal(&self.locale, percent)
        )
    }

    /// What the card does, and that the card is the one doing it (F-031).
    fn cooler_standing(
        &self,
        supports_zero: bool,
        needs_release: bool,
        measured: bool,
    ) -> (&'static str, &'static str) {
        if !supports_zero {
            return (
                "nicht möglich",
                if measured {
                    "Der niedrigste Pegel, den diese Karte annimmt, liegt über null – im Betrieb steht dieser Lüfter nicht still."
                } else {
                    "Der niedrigste Pegel, den der Treiber für diesen Lüfter annimmt, liegt über null – auf null stellen lässt er sich nicht."
                },
            );
        }
        (
            "entscheidet die Karte",
            if needs_release {
                "Die Karte nimmt null an, verlangt dafür aber eine Freigabe. Solange HardwareCockpit diesen Lüfter nicht regelt, entscheidet ihre eigene Automatik, ob er stehen bleibt."
            } else {
                "Die Karte nimmt null an. Solange HardwareCockpit diesen Lüfter nicht regelt, entscheidet ihre eigene Automatik, ob er stehen bleibt."
            },
        )
    }

    /// A gap with its reason and never a nought (ADR-0025, ADR-0026).
    fn cooler_duty_why(&self) -> &'static str {
        "Diese Lüfter regelt die Karte selbst. Wie stark sie dabei angesteuert werden, holt HardwareCockpit nicht ab – deshalb steht dort „nicht gelesen“ und keine Null."
    }

    fn control_min(&self) -> &'static str {
        "Hardware-Minimum"
    }

    fn standing(&self) -> &'static str {
        "Stillstand"
    }

    fn vendor(&self) -> &'static str {
        "Hersteller"
    }

    /// "Chip" in the word, because the trust marking beside it can be
    /// "Ungeprüft" as well; "Gerät" at a USB device's output and at a
    /// graphics card's cooler (ADR-0182, ADR-0188).
    fn writing_mark(&self, code: Option<&str>, id: Option<&str>) -> &'static str {
        if code == Some("unassigned") {
            // ADR-0228.
            "Nicht zuzuordnen"
        } else if code == Some("unmeasured") {
            // ADR-0177, ADR-0188.
            "Nicht prüfbar"
        } else if code == Some("firmware") {
            // ADR-0288.
            "Andere Firmware"
        } else if code != Some("unproven") {
            ""
        } else if shared::of_a_device(id) {
            "Gerät ungeprüft"
        } else {
            "Chip ungeprüft"
        }
    }

    fn writing_why(&self, code: Option<&str>, id: Option<&str>) -> &'static str {
        if code == Some("unassigned") {
            "Zwei gleiche Grafikkarten – welche ist welche? HardwareCockpit kann die beiden nicht auseinanderhalten und weiß nicht, welche Karte nach einem Neustart oder einem Treiberupdate an welcher Stelle steht. Bis das zugeordnet ist, regelt HardwareCockpit ihre Lüfter nicht; die Karten regeln sie selbst."
        } else if code == Some("unmeasured") {
            "HardwareCockpit stellt den Lüfter einer Grafikkarte erst, nachdem „Schreiben nachweisen“ an seiner gemessenen Drehzahl gezeigt hat, dass er folgt. Für diesen Kühler meldet die Karte keine eigene Drehzahl, an der sich das zeigen ließe. HardwareCockpit liest ihn deshalb nur; die Karte regelt ihn selbst."
        } else if code == Some("firmware") {
            "HardwareCockpit stellt diesen Kühler nur mit der Firmware 6.2.0 – nur für sie ist bekannt, dass der Befehl wirkt. Dieser Kühler hat eine andere Version gemeldet oder keine. HardwareCockpit liest ihn deshalb nur; Pumpe und Lüfter regelt der Kühler selbst."
        } else if code != Some("unproven") {
            ""
        } else if shared::of_a_device(id) {
            "HardwareCockpit steuert dieses Gerät nach den Angaben einer Vorlage an; nachgewiesen ist das Schreiben an diesem Gerät noch nicht. Bis „Schreiben nachweisen“ hier bestanden ist, regelt das Gerät seine Ausgänge selbst."
        } else {
            "HardwareCockpit steuert diesen Chip nach der bekannten Registerbelegung seiner Familie an; nachgewiesen ist das Schreiben auf einem Rechner noch nicht. Jeder Ausgang mit Drehzahlsensor wird erst kalibriert, bevor HardwareCockpit ihn regelt."
        }
    }

    fn writing_why_firmware(&self, version: Option<&str>) -> String {
        let reported = version.map_or_else(
            || "Dieser Kühler hat keine Version gemeldet.".to_owned(),
            |version| format!("Dieser Kühler meldet die Version {version}."),
        );
        format!(
            "HardwareCockpit stellt diesen Kühler nur mit der Firmware 6.2.0 – nur für sie ist bekannt, dass der Befehl wirkt. {reported} HardwareCockpit liest ihn deshalb nur; Pumpe und Lüfter regelt der Kühler selbst."
        )
    }

    fn prove(&self) -> &'static str {
        "Schreiben nachweisen"
    }

    fn needs_operate_proof(&self) -> &'static str {
        "Zum Nachweisen fehlt das Recht „Bedienen“. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an."
    }

    fn memory_physical(&self) -> &'static str {
        "Belegung"
    }

    fn memory_used_of(&self, used: &str, whole: &str) -> String {
        format!("{used} von {whole}")
    }

    fn module_count(&self, count: usize, size: &str) -> String {
        if count == 1 {
            size.to_owned()
        } else {
            format!("{count} × {size}")
        }
    }

    fn module_maker_from_part(&self, maker: &str) -> String {
        format!("{maker} (laut Teilenummer)")
    }

    fn module_size(&self, bytes: f64) -> String {
        let named = shared::bytes_in(bytes);
        format!(
            "{} {named}",
            self.locale
                .figure(bytes / shared::bytes_per(named), Digits::most(1))
        )
    }

    fn modules_counted(&self, count: usize) -> String {
        if count == 1 {
            "1 Modul".to_owned()
        } else {
            format!("{count} Module")
        }
    }

    fn programs_head(&self) -> &'static str {
        "Programme mit dem meisten Speicher"
    }

    fn programs_head_why(&self) -> &'static str {
        "Je Programm die Summe über seine Prozesse: was sie für sich allein im Arbeitsspeicher halten – die Zahl, die der Task-Manager von Windows unter „Details“ als „Arbeitsspeicher (privater Arbeitssatz)“ zeigt. Der Dienst liest die Liste alle fünf Sekunden neu, solange sie zu sehen ist."
    }

    /// Never for one: "1 Prozess" beside nearly every row would be
    /// furniture (ADR-0153).
    fn programs_processes(&self, count: u32) -> String {
        if count == 1 {
            "1 Prozess".to_owned()
        } else {
            format!("{count} Prozesse")
        }
    }

    fn programs_share_of(&self, whole: &str) -> String {
        format!("Anteil an {whole}")
    }

    fn programs_share_why(&self, whole: &str) -> String {
        format!(
            "Jeder Balken ist der Anteil des Programms am ganzen Arbeitsspeicher, {whole}. Was es mit anderen Programmen teilt, zählt nicht mit – darum ergeben die Balken zusammen nicht die Belegung."
        )
    }

    fn programs_why(&self, code: Option<&str>) -> &'static str {
        match code {
            Some("unsupported") => {
                "Dieses Windows nennt den Arbeitsspeicher der Programme nicht. Die Zahl kam mit dem Update vom September 2023 für Windows 10 22H2 und Windows 11 22H2."
            }
            _ => "Windows hat die Liste der Programme nicht herausgegeben.",
        }
    }

    /// Where the window is connected and the question came back with no
    /// answer - a timeout, say - before any list had come.
    fn programs_no_answer(&self) -> &'static str {
        "Der Dienst hat auf die Frage nach den Programmen nicht geantwortet."
    }

    fn programs_none(&self) -> &'static str {
        "Der Dienst hat kein Programm genannt."
    }

    fn programs_offline(&self) -> &'static str {
        "Ohne Verbindung zum Dienst sind keine Programme bekannt."
    }

    fn programs_older(&self) -> &'static str {
        "Der Dienst ist älter als dieses Fenster und kennt diese Liste noch nicht – nach einer Neuinstallation erscheint sie hier."
    }

    // The overview's tiles under the hour.

    fn drive_no_medium(&self) -> &'static str {
        "kein Medium"
    }

    fn drive_no_medium_why(&self) -> &'static str {
        "Das Laufwerk meldet, dass kein Medium eingelegt ist – etwa ein Kartenleser ohne Karte. Es hat nichts zu messen und bleibt trotzdem aufgeführt."
    }

    fn drive_temperature(&self) -> &'static str {
        "Temperatur"
    }

    fn drive_verdict(&self, code: &str) -> String {
        match code {
            "healthy" => "gesund".to_owned(),
            "watch" => "beobachten".to_owned(),
            "serious" => "kritisch".to_owned(),
            other => self.unknown_word(other),
        }
    }

    fn drive_verdict_why(&self, code: &str) -> String {
        match code {
            "healthy" => "Keine unkorrigierten Fehler, Reserve über der Schwelle, Lebensdauer nicht am Ende.".to_owned(),
            "watch" => "Unter 10 % Lebensdauer. Der Datenträger arbeitet, aber der Hersteller steht nicht mehr dafür gerade.".to_owned(),
            "serious" => "Unkorrigierte Fehler, aufgebrauchte Reserve oder verbrauchte Lebensdauer. Sicherung prüfen.".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn drive_disk_verdict_why(&self, code: &str, attribute: Option<(&str, u32)>) -> String {
        let named =
            attribute.map(|(key, number)| format!("„{}“", self.drive_word(key, Some(number))));
        match (code, named) {
            ("healthy", _) => "Die Festplatte zählt keinen neu zugewiesenen, schwebenden oder nicht korrigierbaren Sektor, und kein Merkmal steht unter der Schwelle, die sie selbst dafür setzt.".to_owned(),
            ("watch", None) => "Die Festplatte zählt Sektoren, die sie ersetzen musste oder nicht lesen kann. Sie arbeitet, aber das ist ein Zeichen für Verschleiß. Sicherung prüfen.".to_owned(),
            ("watch", Some(named)) => format!("Die Festplatte zählt bei {named} mehr als null. Sie arbeitet, aber ein Sektor, den sie ersetzen musste oder nicht lesen kann, ist ein Zeichen für Verschleiß. Sicherung prüfen."),
            ("serious", None) => "Ein Merkmal ist unter die Schwelle gefallen, die die Festplatte selbst dafür setzt – nach ihrem eigenen Urteil versagt sie. Sicherung prüfen.".to_owned(),
            ("serious", Some(named)) => format!("Das Merkmal {named} ist unter die Schwelle gefallen, die die Festplatte selbst dafür setzt – nach ihrem eigenen Urteil versagt sie dort. Sicherung prüfen."),
            (other, _) => self.unknown_reason(other),
        }
    }

    fn drive_word(&self, key: &str, number: Option<u32>) -> String {
        if let Some(sensor) = key
            .strip_prefix("temperature-sensor-")
            .filter(|rest| !rest.is_empty() && rest.chars().all(|letter| letter.is_ascii_digit()))
        {
            return format!("Sensor {sensor}");
        }
        let profiled = |name: &str| {
            number.map_or_else(|| name.to_owned(), |number| format!("{name} ({number})"))
        };
        match key {
            "critical-warning" => "Kritische Warnung".to_owned(),
            "composite-temperature" => "Temperatur (gesamt)".to_owned(),
            "available-spare" => "Reserve".to_owned(),
            "available-spare-threshold" => "Reserve-Schwelle".to_owned(),
            "percentage-used" => "Lebensdauer verbraucht".to_owned(),
            "data-read" => "Gelesen".to_owned(),
            "data-written" => "Geschrieben".to_owned(),
            "host-reads" => "Lesebefehle".to_owned(),
            "host-writes" => "Schreibbefehle".to_owned(),
            "controller-busy-time" => "Controller beschäftigt".to_owned(),
            "power-cycles" => "Einschaltvorgänge".to_owned(),
            "power-on-hours" => "Betriebszeit".to_owned(),
            "unsafe-shutdowns" => profiled("Unsaubere Abschaltungen"),
            "media-errors" => "Medienfehler".to_owned(),
            "error-log-entries" => "Einträge im Fehlerprotokoll".to_owned(),
            "warning-temperature-time" => "Zeit über der Warnschwelle".to_owned(),
            "critical-temperature-time" => "Zeit über der kritischen Schwelle".to_owned(),
            "thermal-transitions-1" => "Drosselungen (Stufe 1)".to_owned(),
            "thermal-transitions-2" => "Drosselungen (Stufe 2)".to_owned(),
            "thermal-time-1" => "Gedrosselt (Stufe 1)".to_owned(),
            "thermal-time-2" => "Gedrosselt (Stufe 2)".to_owned(),
            // 190 or 194 on every SATA drive, whatever its maker
            // (`crates/hwcockpit-hw/src/storage/ata.rs`, `table`): two numbers for
            // one key, so the number stands beside the name as a profile's does.
            "temperature" => profiled("Temperatur"),
            "reallocated-sectors" => profiled("Neu zugewiesene Sektoren"),
            "unused-reserved-blocks" => profiled("Unbenutzte Reserveblöcke"),
            "program-fails" => profiled("Programmierfehler"),
            "erase-fails" => profiled("Löschfehler"),
            "wear-leveling" => profiled("Verschleißausgleich"),
            "unexpected-power-loss" => profiled("Unerwartete Stromausfälle"),
            "used-reserved-blocks" => profiled("Benutzte Reserveblöcke"),
            "runtime-bad-blocks" => profiled("Fehlerhafte Blöcke im Betrieb"),
            "error-detection" => profiled("Fehlererkennung"),
            "uncorrectable-errors" => profiled("Nicht korrigierbare Fehler"),
            "airflow-temperature" => profiled("Luftstromtemperatur"),
            "ecc-error-rate" => profiled("ECC-Fehlerrate"),
            "offline-uncorrectable" => profiled("Offline nicht korrigierbar"),
            "crc-errors" => profiled("CRC-Fehler"),
            "supercap-status" => profiled("Supercap-Zustand"),
            "ssd-mode-status" => profiled("SSD-Modus"),
            "media-wearout" => profiled("Medienverschleiß"),
            "por-recoveries" => profiled("Wiederherstellungen nach Stromausfall"),
            "host-written" => profiled("Geschriebene Daten"),
            "host-read" => profiled("Gelesene Daten"),
            // The generic table (ADR-0166; `generic` and `generic_ssd` in
            // `crates/hwcockpit-hw/src/storage/profile.rs`), in the order of its
            // numbers.
            "read-error-rate" => profiled("Lesefehlerrate"),
            "throughput-performance" => profiled("Durchsatzleistung"),
            "spin-up-time" => profiled("Anlaufzeit"),
            "start-stop-count" => profiled("Start/Stopp-Zähler"),
            "read-channel-margin" => profiled("Lesekanalreserve"),
            "seek-error-rate" => profiled("Suchfehlerrate"),
            "seek-time-performance" => profiled("Suchzeitleistung"),
            "spin-retry-count" => profiled("Anlaufwiederholungen"),
            "recalibration-retries" => profiled("Rekalibrierungswiederholungen"),
            "soft-read-error-rate" => profiled("Weiche Lesefehlerrate"),
            "helium-level" => profiled("Heliumfüllstand"),
            "helium-condition-lower" => profiled("Heliumzustand (unten)"),
            "helium-condition-upper" => profiled("Heliumzustand (oben)"),
            "mamr-health" => profiled("MAMR-Zustand"),
            "end-to-end-errors" => profiled("End-to-End-Fehler"),
            "command-timeouts" => profiled("Befehlszeitüberschreitungen"),
            "high-fly-writes" => profiled("Schreiben mit zu hohem Kopfabstand"),
            "g-sense-error-rate" => profiled("Erschütterungsfehlerrate"),
            "power-off-retracts" => profiled("Kopfparkvorgänge bei Abschaltung"),
            "load-unload-cycles" => profiled("Lade-/Entladezyklen"),
            "hardware-ecc-recovered" => profiled("Per Hardware-ECC korrigiert"),
            "reallocation-events" => profiled("Neuzuweisungsereignisse"),
            "pending-sectors" => profiled("Schwebende Sektoren"),
            "uncorrectable-sectors" => profiled("Nicht korrigierbare Sektoren"),
            "write-error-rate" => profiled("Schreibfehlerrate"),
            "data-address-mark-errors" => profiled("Datenadressmarkenfehler"),
            "run-out-cancel" => profiled("Rundlaufabbrüche"),
            "soft-ecc-corrections" => profiled("Weiche ECC-Korrekturen"),
            "thermal-asperity-rate" => profiled("Rate thermischer Unebenheiten"),
            "flying-height" => profiled("Flughöhe der Köpfe"),
            "spin-high-current" => profiled("Überstrom beim Anlauf"),
            "spin-buzz" => profiled("Brummen beim Anlauf"),
            "offline-seek-performance" => profiled("Offline-Suchleistung"),
            "vibration-during-write" => profiled("Vibration beim Schreiben"),
            "shock-during-write" => profiled("Stöße beim Schreiben"),
            "disk-shift" => profiled("Plattenversatz"),
            "loaded-hours" => profiled("Stunden mit geladenen Köpfen"),
            "load-friction" => profiled("Reibung beim Laden"),
            "load-in-time" => profiled("Ladezeit der Köpfe"),
            "torque-amplification-count" => profiled("Drehmomentverstärkungen"),
            "gmr-head-amplitude" => profiled("GMR-Kopfamplitude"),
            "head-flying-hours" => profiled("Flugstunden der Köpfe"),
            "read-error-retry-rate" => profiled("Lesewiederholungsrate"),
            "free-fall-protection" => profiled("Freifallschutz"),
            "remaining-life" => profiled("Verbleibende Lebensdauer"),
            _ => number.map_or_else(|| key.to_owned(), |number| format!("Attribut {number}")),
        }
    }

    fn drives_health_beat(&self) -> &'static str {
        "Gesundheit: je Minute"
    }

    fn drives_health_beat_why(&self) -> &'static str {
        "Die Temperatur kommt mit jedem Regelzyklus. Die Werte, auf denen das Urteil ruht – Lebensdauer, Reserveblöcke, Fehlerzähler –, liest der Dienst einmal je Minute; ein Urteil kann deshalb eine Minute und einen Zyklus alt sein. Alles zu einem Datenträger steht auf seiner Seite."
    }

    fn drives_health_beat_disk_why(&self) -> &'static str {
        "Die Temperatur kommt mit jedem Regelzyklus. Die Merkmale, auf denen das Urteil einer Festplatte ruht, liest der Dienst einmal je Minute, und dieses Fenster fragt sie einmal je Minute ab; ein Urteil kann deshalb bis zu zwei Minuten alt sein. Alles zu einem Datenträger steht auf seiner Seite."
    }

    fn drive_asleep(&self, since: u64, now: u64) -> String {
        format!(
            "schläft seit {}",
            shared::asleep_moment(&self.locale, since, now)
        )
    }

    fn drive_asleep_why(&self) -> &'static str {
        "Windows hat die Festplatte schlafen gelegt. Solange sie schläft, liest HardwareCockpit sie nicht, denn eine Abfrage könnte sie wecken. Ihre Werte stammen von der letzten Lesung, bevor sie einschlief; eine Temperatur gibt es erst wieder, wenn sie läuft."
    }

    fn drive_space(&self) -> &'static str {
        "Belegung"
    }

    fn drive_space_free(&self) -> &'static str {
        "Frei"
    }

    fn drive_space_total(&self) -> &'static str {
        "Gesamt"
    }

    fn drive_space_unlettered(&self) -> &'static str {
        "Ohne Laufwerk"
    }

    fn drive_space_unreported(&self) -> &'static str {
        "Ohne Angabe"
    }

    fn drive_space_used(&self) -> &'static str {
        "Belegt"
    }

    fn drive_space_on(&self, letter: &str) -> String {
        format!("Laufwerk {letter}:")
    }

    fn drive_life(&self) -> &'static str {
        "Lebensdauer"
    }

    fn drive_life_left(&self) -> &'static str {
        "übrig"
    }

    fn drive_spare_said(&self, spare: f64, threshold: Option<f64>) -> String {
        let spare = format!("{} {}", self.drive_spare(), self.drive_used_percent(spare));
        match threshold {
            Some(threshold) => format!(
                "{spare} · Warnschwelle {}",
                self.drive_used_percent(threshold)
            ),
            None => spare,
        }
    }

    fn drive_busy(&self) -> &'static str {
        "ausgelastet"
    }

    fn drive_warns_from(&self, celsius: f64) -> String {
        format!(
            "warnt ab {}",
            self.locale.temperature(celsius, Places::default())
        )
    }

    // The drives' page.

    fn drives_none(&self) -> &'static str {
        "Der Dienst meldet keine Datenträger."
    }

    fn drive_bus(&self, bus: &str) -> &'static str {
        match bus {
            "nvme" => "NVMe",
            "ata" => "SATA",
            "usb" => "USB",
            _ => "Anderer Anschluss",
        }
    }

    fn drive_removable(&self) -> &'static str {
        "Wechselmedium"
    }

    fn drive_serial(&self) -> &'static str {
        "Seriennummer"
    }

    fn drive_firmware(&self) -> &'static str {
        "Firmware"
    }

    fn drive_firmware_why(&self) -> &'static str {
        "Die Firmware-Version, wie der Datenträger sie selbst meldet."
    }

    fn drive_partitions(&self) -> &'static str {
        "Partitionen"
    }

    fn drive_partitions_why(&self) -> &'static str {
        "Die Partitionstabelle, wie Windows sie gelesen hat, als der Dienst den Datenträger fand, in ihrer eigenen Reihenfolge. Ein Laufwerksbuchstabe steht dort, wo einer beginnt; eine Partition ohne Buchstaben kann trotzdem in Gebrauch sein."
    }

    fn drive_partition_table(&self, style: &str, count: usize) -> String {
        if style == "raw" {
            return "ohne Partitionstabelle".to_owned();
        }
        let counted = if count == 1 {
            "1 Partition".to_owned()
        } else {
            format!("{count} Partitionen")
        };
        match style {
            "gpt" => format!("GPT · {counted}"),
            "mbr" => format!("MBR · {counted}"),
            _ => counted,
        }
    }

    fn drive_partitions_none(&self) -> &'static str {
        "Der Datenträger hat keine Partitionstabelle, die Windows kennt – er ist nicht initialisiert oder anders aufgeteilt."
    }

    fn drive_partition_kind(&self, kind: &str) -> &'static str {
        match kind {
            "data" => "Daten",
            "efi" => "EFI-Systempartition",
            "reserved" => "Microsoft-reserviert",
            "recovery" => "Wiederherstellungspartition",
            "dynamic" => "Dynamischer Datenträger",
            "extended" => "Erweiterte Partition",
            _ => "Anderer Typ",
        }
    }

    fn drive_activity(&self) -> &'static str {
        "Aktivität"
    }

    fn drive_activity_why(&self) -> &'static str {
        "Anteil der Zeit, in der der Datenträger beschäftigt war, und was er pro Sekunde liest und schreibt, wie Windows es zählt. Eine schlafende Festplatte wird dafür nicht geweckt; solange sie schläft, steht hier nichts."
    }

    fn drive_read_rate(&self) -> &'static str {
        "Lesen"
    }

    fn drive_write_rate(&self) -> &'static str {
        "Schreiben"
    }

    fn drive_spare(&self) -> &'static str {
        "Reserve"
    }

    fn drive_spare_why(&self) -> &'static str {
        "Ersatzblöcke, mit denen der Datenträger ausgefallene ersetzt. Fällt der Wert unter die Schwelle des Herstellers, wird es ernst."
    }

    fn drive_written(&self) -> &'static str {
        "Geschrieben"
    }

    fn drive_read(&self) -> &'static str {
        "Gelesen"
    }

    fn drive_power_on(&self) -> &'static str {
        "Betriebszeit"
    }

    fn drive_errors(&self) -> &'static str {
        "Medienfehler"
    }

    fn drive_errors_why(&self) -> &'static str {
        "Fehler, die der Datenträger nicht beheben konnte. Alles über null ist ein Grund, die Sicherung zu prüfen."
    }

    fn drive_thresholds(&self, warning: Option<f64>, critical: Option<f64>) -> Option<String> {
        let degrees = |value: f64| {
            format!(
                "{} {}",
                self.reading(Some(value), "temperature"),
                self.unit("temperature", None)
            )
        };
        let parts: Vec<String> = [
            warning.map(|value| format!("Warnung ab {}", degrees(value))),
            critical.map(|value| format!("kritisch ab {}", degrees(value))),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!parts.is_empty()).then(|| parts.join(", "))
    }

    fn drive_temp_no_scale(&self) -> &'static str {
        "Dieser Datenträger nennt keine Warn- und keine kritische Schwelle. Deshalb steht hier kein Balken: eine Skala bräuchte ein Ende, und jedes Ende wäre eine Grenze, die niemand gemessen hat."
    }

    fn drive_sensors(&self) -> &'static str {
        "Weitere Fühler"
    }

    fn drive_table(&self) -> &'static str {
        "Alle Werte des Datenträgers"
    }

    fn drive_table_why(&self) -> &'static str {
        "Was der Datenträger selbst meldet, unverändert. Die Werte dieser Karte sind daraus abgeleitet."
    }

    fn drive_row_count(&self, count: usize) -> String {
        if count == 1 {
            "1 Merkmal".to_owned()
        } else {
            format!("{count} Merkmale")
        }
    }

    fn drive_table_name(&self) -> &'static str {
        "Merkmal"
    }

    fn drive_table_value(&self) -> &'static str {
        "Wert"
    }

    fn drive_table_current(&self) -> &'static str {
        "Aktuell"
    }

    fn drive_table_worst(&self) -> &'static str {
        "Schlechtester"
    }

    fn drive_table_threshold(&self) -> &'static str {
        "Schwelle"
    }

    fn drive_read_at(&self, at: u64, now: u64) -> String {
        shared::read_minutes_ago(at, now).map_or_else(
            || "gerade gelesen".to_owned(),
            |minutes| format!("gelesen vor {minutes} min"),
        )
    }

    fn drive_read_at_why(&self) -> &'static str {
        "Der Dienst liest die Gesundheitsseite eines Datenträgers einmal je Minute, und dieses Fenster fragt sie einmal je Minute ab. Die Werte dieser Karte sind deshalb bis zu zwei Minuten alt. Nur die Temperatur kommt sekündlich – und auch das nur bei Datenträgern, deren Treiber sie günstig liefert."
    }

    fn drive_why(&self, code: &str) -> String {
        if code.starts_with("gone") {
            return "Der Datenträger ist nicht mehr erreichbar.".to_owned();
        }
        match code {
            "needs_service" => "Die Gesundheitswerte liest nur der Dienst – als Konsolenprozess ohne Administratorrechte kommt HardwareCockpit nicht an sie heran.".to_owned(),
            "drive_silent" => "Dieser Datenträger meldet keine Gesundheitswerte – meist ein USB-Gehäuse oder Kartenleser, der sie nicht durchreicht.".to_owned(),
            "asleep_protected" => "Windows kann nicht sagen, ob diese Festplatte läuft. HardwareCockpit liest sie deshalb nicht: Eine Abfrage könnte eine schlafende Platte wecken. Sobald Windows sagt, dass sie läuft, kommen ihre Werte.".to_owned(),
            other => format!("Der Dienst nennt einen Grund, den diese Fassung der Oberfläche nicht kennt: „{other}“. Vermutlich ist der Dienst neuer als dieses Fenster."),
        }
    }

    fn drive_profile_names(&self, code: &str) -> String {
        format!("Namen laut {}-Profil", shared::drive_maker(code))
    }

    fn drive_profile_source(&self, code: &str, numbers: &[u32]) -> String {
        let which = match numbers.split_last() {
            Some((last, rest)) if !rest.is_empty() => {
                let rest: Vec<String> = rest.iter().map(u32::to_string).collect();
                format!("Attribute {} und {last}", rest.join(", "))
            }
            _ => {
                let all: Vec<String> = numbers.iter().map(u32::to_string).collect();
                format!("Attribut {}", all.join(""))
            }
        };
        format!("laut {}-Profil · {which}", shared::drive_maker(code))
    }

    fn drive_value(&self, raw: f64, quantity: &str) -> String {
        shared::drive_value(&self.locale, raw, quantity)
    }

    fn drive_critical_warning(&self, raw: f64) -> String {
        if raw == 0.0 {
            "keine".to_owned()
        } else {
            self.drive_value(raw, "flags")
        }
    }

    fn drive_size(&self, bytes: f64) -> String {
        shared::drive_size(&self.locale, bytes)
    }

    fn drive_physical(&self, number: u32) -> String {
        format!("PhysicalDrive{number}")
    }

    fn drive_per_hour(&self, amount: &str) -> String {
        format!("Ø {amount} je Betriebsstunde")
    }

    fn drive_ratio(&self, times: f64) -> String {
        let said = |value: f64| self.locale.figure(value, Digits::most(1));
        if times >= 1.0 {
            format!("{} × so viel wie geschrieben", said(times))
        } else {
            format!("{} × so viel geschrieben wie gelesen", said(1.0 / times))
        }
    }

    fn drive_session(&self, seconds: f64) -> String {
        format!("Ø {} je Sitzung", shared::session_length(seconds))
    }

    fn drive_errors_since(&self, cycles: f64) -> String {
        let count = self.locale.figure(cycles, Digits::default());
        self.locale.plural(
            cycles,
            format!("seit {count} Sitzung"),
            format!("seit {count} Sitzungen"),
        )
    }

    fn drive_used(&self) -> &'static str {
        "Verbraucht"
    }

    fn drive_used_percent(&self, used: f64) -> String {
        format!(
            "{} {}",
            self.locale.figure(used, Digits::most(0)),
            self.unit("load", None)
        )
    }

    fn drive_used_of(&self) -> &'static str {
        "von 100 %"
    }

    fn drive_used_step(&self) -> &'static str {
        "Der Datenträger zählt den Verbrauch in ganzen Prozent. Ein Sprung dieser Zahl ist ein Prozent der Gesamtlebensdauer."
    }

    fn drive_moved(&self) -> &'static str {
        "Geschrieben / Gelesen"
    }

    fn drive_moved_why(&self) -> &'static str {
        "Verhältnis der beiden Mengen zueinander, kein Anteil einer Obergrenze: eine Schreibgrenze nennt kein Datenträger, und HardwareCockpit erfindet keine."
    }

    fn drive_bar_new(&self) -> &'static str {
        "neu"
    }

    fn drive_bar_mid(&self) -> &'static str {
        "50 %"
    }

    fn drive_bar_end(&self) -> &'static str {
        "Ende der Zusage"
    }

    fn drive_no_wear(&self) -> &'static str {
        "Dieser Datenträger meldet keinen Verbrauch."
    }

    fn drive_spare_threshold(&self, percent: f64) -> String {
        format!(
            "Ersatzblöcke. Der Datenträger meldet {} % als seine Schwelle.",
            self.locale.figure(percent, Digits::most(0))
        )
    }

    fn drive_projection(&self) -> &'static str {
        "Hochgerechnet"
    }

    /// One hour where the rounded figure is one (`roughly` rounds below a
    /// hundred to whole hours).
    fn drive_projected(&self, hours: f64) -> String {
        let figure = shared::roughly(&self.locale, hours);
        let noun = if figure == "1" {
            "Betriebsstunde"
        } else {
            "Betriebsstunden"
        };
        format!("noch rund {figure} {noun}")
    }

    fn drive_projection_why(&self, behind: f64, used: f64, coarse: bool) -> String {
        let hours = behind.round();
        let how = format!(
            "Aus {} {} für {} % verbrauchte Lebensdauer.",
            self.locale.figure(hours, Digits::default()),
            self.locale
                .plural(hours, "Betriebsstunde", "Betriebsstunden"),
            self.locale.figure(used, Digits::most(0))
        );
        if coarse {
            format!("{how} Sehr grob: Der Datenträger meldet den Verbrauch nur in ganzen Prozent.")
        } else {
            how
        }
    }

    fn network_in(&self) -> &'static str {
        "Empfangen"
    }

    fn network_out(&self) -> &'static str {
        "Gesendet"
    }

    fn network_off(&self) -> &'static str {
        "nicht verbunden"
    }

    fn battery_numbered(&self, number: usize) -> String {
        format!("{} {number}", self.battery())
    }

    fn battery_level(&self) -> &'static str {
        "Ladestand"
    }

    fn battery_remaining(&self) -> &'static str {
        "Restlaufzeit"
    }

    fn battery_state(&self, state: &str) -> &'static str {
        match state {
            "charging" => "Lädt",
            "discharging" => "Entlädt",
            "idle" => "Netzbetrieb, lädt nicht",
            _ => "Zustand unbekannt",
        }
    }

    fn battery_critical(&self) -> &'static str {
        "Kritisch"
    }

    fn battery_time_left(&self, seconds: f64) -> String {
        let (hours, minutes) = shared::hours_and_minutes(seconds);
        if hours == 0 {
            format!("noch {minutes} min")
        } else {
            format!("noch {hours} h {:02} min", minutes % 60)
        }
    }

    // The network page (ADR-0036): one card per interface, in the form
    // the drives' page has.

    // The card marks the state with a dot and this word, never with the dot
    // alone: a card that shows a mark either way must say which it is.
    fn network_on(&self) -> &'static str {
        "verbunden"
    }

    fn network_none(&self) -> &'static str {
        "Keine Netzwerkschnittstelle gefunden. HardwareCockpit zählt nur echte Hardware auf – Loopback, Tunnel und virtuelle Adapter bleiben draußen."
    }

    fn network_link(&self) -> &'static str {
        "Verbindung"
    }

    fn network_load(&self) -> &'static str {
        "Auslastung"
    }

    fn network_transferred(&self) -> &'static str {
        "Übertragen"
    }

    fn network_medium(&self) -> &'static str {
        "Medium"
    }

    fn network_throughput(&self) -> &'static str {
        "Durchsatz"
    }

    // They repeat what the surface beside them draws, which is the form and
    // not an oversight (`page-layout.md`, 5): the heading says as much.
    fn network_all(&self) -> &'static str {
        "Alle Werte"
    }

    fn network_history(&self) -> &'static str {
        "Letzte Stunde"
    }

    // Not greyed out and not hidden: the interface keeps its place so that a
    // curve which follows it keeps its source (ADR-0035).
    fn network_quiet(&self) -> &'static str {
        "Nicht verbunden. Die Schnittstelle bleibt stehen, damit Kurven und Verlauf, die ihr folgen, ihren Platz behalten."
    }

    // On Wi-Fi the speed moves with the radio, and the share is measured
    // against the speed of this moment (ADR-0035).
    fn network_load_why(&self) -> &'static str {
        "Anteil an der gemeldeten Verbindungsgeschwindigkeit. Bei WLAN wandert die mit der Funkqualität – gemessen wird gegen die Geschwindigkeit dieses Augenblicks."
    }

    // Microsoft says the index changes when an adapter is switched off and
    // on again, which is why nothing is recognised by it (ADR-0035).
    fn network_number_why(&self) -> &'static str {
        "Der Index, den Windows heute vergibt. Er wandert, wenn ein Adapter aus- und wieder eingeschaltet wird."
    }

    // A bar without a scale is not drawn (`page-layout.md`, 3).
    fn network_no_scale(&self) -> &'static str {
        "Der Treiber meldet keine Verbindungsgeschwindigkeit. Ohne Maßstab steht hier kein Balken – die Zahlen darüber stehen für sich."
    }

    fn network_no_scale_way(&self) -> &'static str {
        "Für diese Richtung meldet der Treiber keine Geschwindigkeit."
    }

    // Two ages on one card (`page-layout.md`, 8): the readings with every
    // cycle, the rest asked for once a minute. `NETWORK_SINCE` inside it.
    fn network_foot(&self) -> &'static str {
        "Die Zähler laufen seit dem Start der Schnittstelle. Name, Medium, Verbindung und Zustand fragt HardwareCockpit einmal je Minute ab; Durchsatz, Menge und Auslastung kommen mit jedem Zyklus."
    }

    // A third age: the service asks Windows for the standard when the
    // interface connects and every five minutes after (ADR-0157).
    fn network_foot_wireless(&self) -> &'static str {
        "Die Zähler laufen seit dem Start der Schnittstelle. Name, Medium, Verbindung, Zustand und Kanal fragt HardwareCockpit einmal je Minute ab, den Standard fragt der Dienst alle fünf Minuten nach; Durchsatz, Menge, Auslastung und Signal kommen mit jedem Zyklus."
    }

    fn network_signal(&self) -> &'static str {
        "Signal"
    }

    fn network_channel(&self) -> &'static str {
        "Kanal"
    }

    fn network_standard(&self) -> &'static str {
        "Standard"
    }

    // The same number stands for more than one band (ADR-0157),
    // and a band that was guessed could be wrong without the card knowing.
    /// The channel with the band a search saw it in (ADR-0280): "116 ·
    /// 5 GHz". Windows names no band of its own, so this stands only
    /// where a search named one and the channel has not moved since.
    fn network_channel_in(&self, channel: u32, band: &str) -> String {
        let band = if band == "2.4" { "2,4" } else { band };
        format!("{} · {band} GHz", self.network_channel_of(channel))
    }

    fn network_channel_why(&self) -> &'static str {
        "Die Nummer des Kanals, wie Windows sie meldet. Das Band nennt Windows nicht, und dieselbe Nummer gibt es in mehreren Bändern."
    }

    fn medium_name(&self, medium: &str) -> &'static str {
        match medium {
            "ethernet" => "Ethernet",
            "wireless" => "WLAN",
            "mobile" => "Mobilfunk",
            _ => "Sonstige",
        }
    }

    fn network_link_of(&self, into: Option<u64>, out: Option<u64>) -> Option<String> {
        let said =
            |bits| shared::megabits(&self.locale, bits).map(|figure| format!("{figure} Mbit/s"));
        let (down, up) = (said(into), said(out));
        if down.is_none() && up.is_none() {
            return None;
        }
        if down == up {
            return Some(format!("Verbindung {}", down.unwrap_or_default()));
        }
        let dash = || shared::MISSING.to_owned();
        Some(format!(
            "Verbindung {} {}, {} {}",
            down.unwrap_or_else(dash),
            self.network_in().to_lowercase(),
            up.unwrap_or_else(dash),
            self.network_out().to_lowercase()
        ))
    }

    fn network_speed(&self, bits: Option<u64>) -> String {
        shared::megabits(&self.locale, bits).map_or_else(
            || shared::MISSING.to_owned(),
            |figure| format!("{figure} Mbit/s"),
        )
    }

    // "Schnittstellenindex" is what the Windows settings call it; the short
    // form fits the corner of a card.
    fn network_number(&self, number: u32) -> String {
        format!("Schnittstelle {number}")
    }

    fn network_link_tag(&self, into: Option<u64>, out: Option<u64>) -> Option<String> {
        shared::link_tag(&self.locale, into, out)
    }

    // `InOctets` and `OutOctets` count since the interface started, not
    // since the service or the machine did (`crates/hwcockpit-hw/src/network.rs`);
    // an amount says so where it stands (asked for on 2026-11-22).
    fn network_since(&self) -> &'static str {
        "seit dem Start der Schnittstelle"
    }

    fn network_carried(&self, value: Option<f64>) -> Option<String> {
        value.map(|value| {
            format!(
                "{} {} übertragen {}",
                self.reading(Some(value), "data"),
                self.unit("data", Some(value)),
                self.network_since()
            )
        })
    }

    fn network_carried_both(&self, into: Option<f64>, out: Option<f64>) -> String {
        let amount = |value: Option<f64>| match value {
            Some(value) => format!(
                "{} {}",
                self.reading(Some(value), "data"),
                self.unit("data", Some(value))
            ),
            None => self.reading(None, "data"),
        };
        format!(
            "{} {} · {} {}, {}",
            amount(into),
            self.network_in().to_lowercase(),
            amount(out),
            self.network_out().to_lowercase(),
            self.network_since()
        )
    }

    fn network_channel_tag(&self, channel: u32) -> String {
        format!(
            "{} {}",
            self.network_channel(),
            self.network_channel_of(channel)
        )
    }

    fn network_signal_tag(&self, value: Option<f64>) -> String {
        let said = value.map_or_else(
            || self.reading(None, "signal"),
            |value| {
                format!(
                    "{} {}",
                    self.reading(Some(value), "signal"),
                    self.unit("signal", Some(value))
                )
            },
        );
        format!("{} {said}", self.network_signal())
    }

    // In the order Windows lists them; "nicht verbunden" as the page's
    // state badge says it (asked for on 2026-11-22).
    fn network_off_named(&self, names: &[&str]) -> String {
        format!("Nicht verbunden: {}", names.join(", "))
    }

    fn network_scale(&self, bits: u64) -> String {
        format!("von {}", self.network_speed(Some(bits)))
    }

    fn network_channel_of(&self, channel: u32) -> String {
        self.locale
            .figure(f64::from(channel), Digits::most(0).ungrouped())
    }

    // `wifi6` is "oder 6E": Windows reports the two as one, without the band
    // that would tell them apart (ADR-0157).
    fn wifi_standard(&self, code: &str) -> &'static str {
        match code {
            "wifi7" => "Wi-Fi 7",
            "wifi6" => "Wi-Fi 6 oder 6E",
            "wifi5" => "Wi-Fi 5",
            "wifi4" => "Wi-Fi 4",
            "older" => "älter als Wi-Fi 4",
            _ => "unbekannt",
        }
    }

    // Windows withholds the standard while location is off in its settings
    // (measured on 2026-10-16, ADR-0157); the sentence names the setting.
    fn wifi_standard_missing(&self, code: &str) -> Option<&'static str> {
        match code {
            "location" => Some("nicht verfügbar – Standort in Windows aus"),
            _ => None,
        }
    }

    // The battery's page (ADR-0186).

    fn battery_rate(&self) -> &'static str {
        "Leistung"
    }

    fn battery_voltage(&self) -> &'static str {
        "Spannung"
    }

    fn battery_temperature(&self) -> &'static str {
        "Temperatur"
    }

    fn battery_capacity(&self) -> &'static str {
        "Kapazität"
    }

    fn battery_cycles(&self) -> &'static str {
        "Ladezyklen"
    }

    fn battery_name(&self) -> &'static str {
        "Bezeichnung"
    }

    fn battery_maker(&self) -> &'static str {
        "Hersteller"
    }

    fn battery_chemistry(&self) -> &'static str {
        "Zellchemie"
    }

    fn battery_saver(&self) -> &'static str {
        "Energiesparmodus"
    }

    // By its sign as Windows gives it - positive charging, negative
    // discharging (ADR-0186) -, the figure without its sign.
    fn battery_rate_of(&self, watts: f64) -> String {
        let figure = format!("{} W", self.reading(Some(watts.abs()), "power"));
        if watts > 0.0 {
            format!("lädt mit {figure}")
        } else if watts < 0.0 {
            format!("entlädt mit {figure}")
        } else {
            "weder Laden noch Entladen".to_owned()
        }
    }

    // The share unclamped and without a verdict (ADR-0186); a
    // relative battery says the share alone.
    fn battery_capacity_of(
        &self,
        full_wh: Option<f64>,
        design_wh: Option<f64>,
        percent: Option<f64>,
    ) -> String {
        let share = percent.map(|percent| shared::battery_share(&self.locale, percent));
        if let (Some(full), Some(design)) = (full_wh, design_wh) {
            let of = format!(
                "volle Ladung {} von {} bei Auslieferung",
                shared::battery_wh(&self.locale, full),
                shared::battery_wh(&self.locale, design)
            );
            return match share {
                None => of,
                Some(share) => format!("{of} ({share})"),
            };
        }
        share.map_or_else(
            || self.battery_not_reported().to_owned(),
            |share| format!("volle Ladung {share} der Kapazität bei Auslieferung"),
        )
    }

    // No source at hand says at which share a battery counts as worn
    // (ADR-0186).
    fn battery_capacity_why(&self) -> &'static str {
        "Die volle Ladung, verglichen mit der Kapazität bei Auslieferung – so schätzt Windows den Verschleiß. Ab welchem Anteil ein Akku als verbraucht gilt, sagt keine Quelle; HardwareCockpit wertet den Anteil deshalb nicht. Über 100 % ist möglich, wenn der Akku das so meldet."
    }

    fn battery_relative(&self) -> &'static str {
        "Dieser Akku meldet Kapazität und Leistung ohne Einheit. HardwareCockpit zeigt deshalb den Ladestand und den Anteil der vollen Ladung, aber keine Wattstunden und keine Leistung."
    }

    fn battery_not_reported(&self) -> &'static str {
        "nicht gemeldet"
    }

    // Microsoft says nought means no counter (ADR-0186).
    fn battery_cycles_of(&self, cycles: Option<u32>) -> String {
        match cycles {
            None | Some(0) => self.battery_not_reported().to_owned(),
            Some(cycles) => self.locale.figure(f64::from(cycles), Digits::default()),
        }
    }

    fn battery_chemistry_of(&self, code: Option<&str>) -> Option<&'static str> {
        match code? {
            "lithium_ion" => Some("Lithium-Ionen"),
            "lead_acid" => Some("Blei-Säure"),
            "nickel_cadmium" => Some("Nickel-Cadmium"),
            "nickel_metal_hydride" => Some("Nickel-Metallhydrid"),
            "nickel_zinc" => Some("Nickel-Zink"),
            "alkaline_manganese" => Some("Alkali-Mangan, wiederaufladbar"),
            _ => None,
        }
    }

    fn battery_saver_of(&self, on: bool) -> &'static str {
        if on { "an" } else { "aus" }
    }

    fn battery_history_level(&self) -> &'static str {
        "Ladestand"
    }

    fn battery_history_rate(&self) -> &'static str {
        "Lade- und Entladeleistung"
    }

    // The level is a share of the full charge, not of the capacity as
    // delivered (`page-layout.md`, 3).
    fn battery_scale(&self) -> &'static str {
        "0 bis 100 % der vollen Ladung"
    }

    fn battery_none(&self) -> &'static str {
        "Der Dienst meldet keinen Akku."
    }

    // The service asks the battery every five seconds (`READ_EVERY` in
    // `crates/hwcockpitd/src/battery.rs`).
    fn battery_foot(&self) -> &'static str {
        "Der Dienst fragt den Akku alle fünf Sekunden; dazwischen stehen seine letzten Antworten."
    }

    // The sensors' own page (F-050, hardware-and-command-palette.md).

    fn sensors_lede(&self) -> &'static str {
        "Jeder Messwert dieser Maschine, gesucht, gefiltert und einzeln nachgeschlagen."
    }

    /// A theme and not an object: the table crosses every device of the
    /// machine, so there is no one thing whose name could head it. Worded
    /// like the events page's card ("Was passiert ist").
    fn sensors_card(&self) -> &'static str {
        "Was gemessen wird"
    }

    /// "12 von 57 Sensoren": how far the list reaches, as the quiet remark
    /// on the head of its card (`page-layout.md`, 1).
    fn sensors_shown(&self, shown: usize, total: usize) -> String {
        let sensors = if total == 1 { "Sensor" } else { "Sensoren" };
        if shown == total {
            format!("{} {sensors}", self.count(total))
        } else {
            format!("{} von {} {sensors}", self.count(shown), self.count(total))
        }
    }

    /// The search field over the table. It finds the name, the identifier,
    /// the kind and the device, every word on its own (`found`).
    fn sensors_search(&self) -> &'static str {
        "Name, Kennung oder Gerät suchen"
    }

    fn sensors_search_clear(&self) -> &'static str {
        "Suche leeren"
    }

    fn sensors_kind(&self) -> &'static str {
        "Art"
    }

    fn sensors_all_kinds(&self) -> &'static str {
        "alle Arten"
    }

    /// The question first and the answers after it, as `Choice` reads them
    /// out: "Gruppieren nach: Gerät".
    fn sensors_group(&self) -> &'static str {
        "Gruppieren nach"
    }

    /// The tree, device › kind › sensor, the first answer since ADR-0194.
    fn sensors_grouping(&self, grouping: &str) -> &'static str {
        match grouping {
            "kind" => "Art",
            "device" => "Gerät",
            "none" => "keine",
            _ => "Baum",
        }
    }

    fn sensors_favourites(&self) -> &'static str {
        "Favoriten"
    }

    fn sensors_favourite(&self) -> &'static str {
        "Favorit"
    }

    fn sensors_hiding(&self) -> &'static str {
        "Ausblenden"
    }

    fn sensors_open_all(&self) -> &'static str {
        "Alle aufklappen"
    }

    fn sensors_fold_all(&self) -> &'static str {
        "Alle zuklappen"
    }

    /// Why the two buttons wait while a search or a kind stands: the tree is
    /// open along every match then, and what is folded is not changed by a
    /// search (ADR-0194).
    fn sensors_folds_held(&self) -> &'static str {
        "Solange gesucht oder nach einer Art gefiltert wird, ist der Baum bei jedem Treffer aufgeklappt."
    }

    /// The lowest and the highest reading of the last hour (ADR-0194, point
    /// 2), as the service recorded it - of less where it holds less.
    fn sensors_column(&self, column: &str) -> &'static str {
        match column {
            "sensor" => "Sensor",
            "kind" => "Art",
            "value" => "Aktuell",
            "low" => "Min (1 h)",
            "high" => "Max (1 h)",
            _ => "Name",
        }
    }

    fn sorted_by(&self, column: &str, ascending: bool) -> String {
        let direction = if ascending {
            "aufsteigend"
        } else {
            "absteigend"
        };
        format!("Nach {column} sortiert, {direction}")
    }

    /// The count that follows a group's name, in the quiet ink
    /// (`page-layout.md`, 5).
    fn sensors_in_kind(&self, many: usize) -> String {
        if many == 1 {
            "1 Sensor".to_owned()
        } else {
            format!("{} Sensoren", self.count(many))
        }
    }

    fn sensors_none_found(&self) -> &'static str {
        "Kein Sensor passt zu Suche und Filter."
    }

    fn sensors_reset(&self) -> &'static str {
        "Filter zurücksetzen"
    }

    /// Named by what pressing it would do, with the sensor's name in it:
    /// sixty buttons all called "Favorit" could not be told apart by
    /// anything that reads them out.
    fn favourite_mark(&self, name: &str) -> String {
        format!("{name} als Favorit markieren")
    }

    fn favourite_unmark(&self, name: &str) -> String {
        format!("{name} aus den Favoriten nehmen")
    }

    /// "Aus der Liste" is not said: the button stands in the list, and a
    /// hidden sensor is hidden nowhere else.
    fn sensor_hide(&self, name: &str) -> String {
        format!("{name} ausblenden")
    }

    fn sensor_unhide(&self, name: &str) -> String {
        format!("{name} wieder einblenden")
    }

    fn sensor_hidden(&self) -> &'static str {
        "ausgeblendet"
    }

    /// Drawn only while there is at least one, so it never stands as a
    /// switch that changes nothing.
    fn sensors_hidden_too(&self, many: usize) -> String {
        format!("Ausgeblendete zeigen ({})", self.count(many))
    }

    fn sensors_hidden_why(&self) -> &'static str {
        "Ausgeblendete Sensoren fehlen nur in dieser Liste. Gemessen, aufgezeichnet und von Kurven gelesen werden sie weiter."
    }

    /// Not `sensors_none_found`: sensors do match, and "Filter
    /// zurücksetzen" would not bring them back.
    fn sensors_all_hidden(&self) -> &'static str {
        "Was zu Suche und Filter passt, ist ausgeblendet."
    }

    fn sensors_show_hidden(&self) -> &'static str {
        "Ausgeblendete zeigen"
    }

    fn sensor_detail(&self) -> &'static str {
        "Sensordetails"
    }

    fn sensor_pick(&self) -> &'static str {
        "Einen Sensor wählen, um seine Stunde zu sehen."
    }

    fn sensor_lowest(&self) -> &'static str {
        "Minimum"
    }

    fn sensor_highest(&self) -> &'static str {
        "Maximum"
    }

    fn sensor_mean(&self) -> &'static str {
        "Mittelwert"
    }

    fn sensor_over_hour(&self) -> &'static str {
        "über die letzte Stunde, wie der Dienst sie aufgezeichnet hat"
    }

    /// "Zeit" and not "Stunde", so that "sie" still has something to stand
    /// for (decided on 2026-10-24).
    fn sensor_over_since(&self, at: u64) -> String {
        format!(
            "über die Zeit seit {}, wie der Dienst sie aufgezeichnet hat",
            self.moment(at)
        )
    }

    fn sensor_hour_since(&self, at: u64) -> String {
        format!("seit {}", self.moment(at))
    }

    /// The newest reading the answer carried, stamped by the service's own
    /// clock; a moment and not an age, because nothing makes it tick.
    fn sensor_hour_end(&self, at: u64) -> String {
        format!("bis {}", self.moment(at))
    }

    fn sensor_hour_age_why(&self) -> &'static str {
        "Der Verlauf wird einmal abgerufen, sobald ein Sensor gewählt wird, und danach nicht erneut – so kostet das Blättern in der Liste keine Abfrage je Sekunde. Der große Messwert oben kommt sekündlich; Kurve, Minimum, Maximum und Mittelwert stehen so, wie sie zum genannten Zeitpunkt abgerufen wurden. Ein anderer Sensor holt sie neu."
    }

    fn sensor_hour_empty(&self) -> &'static str {
        "Für diesen Sensor hat der Dienst noch nichts aufgezeichnet."
    }

    fn sensor_hour_failed(&self) -> &'static str {
        "Der Verlauf konnte nicht geladen werden."
    }

    /// Both read off the frame and neither guessed (ADR-0026).
    fn sensor_no_frame(&self) -> &'static str {
        "Noch kein Messzyklus eingetroffen."
    }

    fn sensor_no_reading(&self) -> &'static str {
        "Der Dienst hat diesen Sensor aufgeführt, in diesem Zyklus aber keinen Wert für ihn gemeldet."
    }

    /// Where a reading comes from, read off its identifier: every class is
    /// read on one road (`components.md`). The processor's telemetry
    /// (ADR-0184) and its SMU table (ADR-0183) before the rest of the
    /// processor - other modules, and not its registers.
    fn sensor_source(&self, id: &str) -> &'static str {
        match shared::source_of(id) {
            shared::Source::Board => "Mainboard-Chip über PawnIO",
            shared::Source::Telemetry => "Telemetrie des Prozessors über PawnIO",
            shared::Source::Smu => "SMU-Tabelle des Prozessors über PawnIO",
            shared::Source::Processor => "Prozessor über PawnIO",
            shared::Source::Graphics => "Grafiktreiber",
            shared::Source::Memory => "Windows",
            shared::Source::Storage => "Datenträger über Windows",
            shared::Source::Usb => "USB-Gerät",
            shared::Source::Battery => "Akku über Windows",
            shared::Source::Controller => "Embedded Controller der Platine über PawnIO",
            shared::Source::Firmware => "Firmware des Notebooks über Windows",
            shared::Source::Custom => "berechnet aus anderen Sensoren",
            shared::Source::Placeholder => "Platzhalter ohne Hardware",
            shared::Source::Unknown => "unbekannt",
        }
    }

    fn trust_help(&self) -> &'static str {
        "Ein Bericht dieses Rechners zeigt, was der Chip wirklich meldet – unter Einstellungen › Hardware-Bericht."
    }

    /// `not_read` - HardwareCockpit has no reading for it -, or `held` - another
    /// program holds it (ADR-0015). A code this build does not know is said
    /// as not read.
    fn usb_unread(&self, name: &str, absent: &str) -> String {
        if absent == "held" {
            format!(
                "{name} – von einem anderen Programm belegt, wird von HardwareCockpit nicht gelesen"
            )
        } else {
            format!("{name} – wird von HardwareCockpit nicht gelesen")
        }
    }

    fn usb_unread_why(&self, absent: &str) -> &'static str {
        if absent == "held" {
            "Ein anderes Programm hält das Gerät für sich. HardwareCockpit lässt es in Ruhe und versucht es beim nächsten Einlesen der Hardware wieder."
        } else {
            "HardwareCockpit erkennt das Gerät an seiner Kennung, liest aber keine Werte von ihm."
        }
    }

    /// ADR-0181: "names it once where the switch is off".
    fn ec_off_note(&self) -> &'static str {
        "Der Embedded Controller dieser Platine misst weitere Werte. Das Lesen ist ausgeschaltet – einschalten lässt es sich in den Einstellungen."
    }

    /// ADR-0185: "names the switch once where it is off".
    fn af_off_note(&self) -> &'static str {
        "Die Firmware dieses ASUS-Notebooks meldet die Drehzahl seiner Lüfter. Das Lesen ist ausgeschaltet – einschalten lässt es sich in den Einstellungen."
    }

    fn custom_sensors(&self) -> &'static str {
        "Eigene Sensoren"
    }

    fn usb_device(&self) -> &'static str {
        "USB-Gerät"
    }

    fn embedded_controller(&self) -> &'static str {
        "Embedded Controller"
    }

    fn notebook_firmware(&self) -> &'static str {
        "Firmware des Notebooks"
    }

    fn external_program(&self) -> &'static str {
        "Programm"
    }

    fn simulator(&self) -> &'static str {
        "Simulator"
    }

    fn drive_title(&self, number: u32) -> String {
        format!("Datenträger {number}")
    }

    fn interface_title(&self, number: u32) -> String {
        format!("Netzwerkverbindung {number}")
    }

    // The events page.

    /// "Solange sein Puffer reicht" and not "seit er läuft": the buffer
    /// drops its oldest line when a new one arrives
    /// (`hwcockpitd/src/logbuffer.rs`, `KEPT`), so the page cannot promise
    /// the whole run of the service - and this sentence is the promise the
    /// counts on the card are read against.
    fn events_lede(&self) -> &'static str {
        "Was der Dienst gemerkt hat, solange sein Puffer reicht. Ältere Zeilen stehen in seiner Protokolldatei."
    }

    /// A name of its own and not the overview's "Systemzustand": this card
    /// lists what stands now - the emergency, the alarms, what the service
    /// misses -, the overview's band says how the machine stands.
    fn events_now(&self) -> &'static str {
        "Was gerade ansteht"
    }

    fn messages_none(&self) -> &'static str {
        "Nichts zu melden."
    }

    /// A name and not a heading of the document, as every card's is - and a
    /// name for a theme, because this card has no object: no drive, no
    /// processor, no output, only things that happened.
    fn events_card(&self) -> &'static str {
        "Was passiert ist"
    }

    /// "Im Puffer" and not "seit der Dienst läuft", for the reason
    /// `events_lede` gives: an empty list is a statement about the buffer,
    /// and a page that read it as one about the machine would be at its
    /// least honest exactly where it looks most reassuring.
    fn events_none(&self) -> &'static str {
        "Kein Ereignis im Puffer des Dienstes."
    }

    fn events_none_at_tier(&self) -> &'static str {
        "Kein Ereignis dieser Stufe im Puffer."
    }

    fn log_folder(&self, path: &str) -> String {
        format!("Ältere Zeilen stehen in {path}")
    }

    fn log_no_folder(&self) -> &'static str {
        "Der Dienst schreibt keine Protokolldatei – der Datenordner ließ sich nicht absichern."
    }

    /// Said while the service has not said where its log is: the
    /// folder it writes to unless that folder could not be secured, said as
    /// the default it is. Without `system.info` the window does not know
    /// whether the service writes a file at all.
    fn log_folder_default(&self, path: &str) -> String {
        format!("Ältere Zeilen stehen in der Protokolldatei des Dienstes, am Standardort {path}")
    }

    fn refresh(&self) -> &'static str {
        "Aktualisieren"
    }

    /// The codes the service names when something happens worth naming
    /// (ADR-0030, ADR-0034), language-neutral on the wire. The fields of the
    /// line go in because some of the sentences read them; two occasions of
    /// one code are the same thing only if they read the same, so this is
    /// also the fold of `occasions` (`events.rs`, `Said`).
    fn event_code(&self, code: &str, fields: Option<&str>) -> String {
        match code {
            "service_failed" => {
                "Der Dienst hat sich beendet, weil er nicht weiterarbeiten konnte.".to_owned()
            }
            // What the rule did depends on what was regulated, and the
            // service sends the number along for exactly that reason
            // (`announce_emergency` in `hwcockpitd/src/control.rs`). An older
            // service, or a line whose fields did not survive: the fact and
            // no more (ADR-0026). "oder ging an sein Gerät zurück" since
            // 2026-10-19 (ADR-0175).
            "emergency_on" => match shared::field_number(fields, "controls") {
                None => "Die Notfallregel hat gegriffen.".to_owned(),
                Some(controls) if shared::exactly(controls, 0.0) => "Die Notfallschwelle wurde überschritten – HardwareCockpit regelt keinen Ausgang, die Lüfter blieben beim BIOS.".to_owned(),
                Some(_) => "Die Notfallregel hat gegriffen – jeder geregelte Ausgang lief auf voll oder ging an sein Gerät zurück.".to_owned(),
            },
            "emergency_off" => "Die Notfallregel hat wieder losgelassen.".to_owned(),
            // ADR-0253: the rule of a graphics card or a drive at its own
            // limit, as the processor's is said.
            "device_emergency_on" => match shared::field_number(fields, "controls") {
                None => "Die Notfallregel eines Geräts hat gegriffen.".to_owned(),
                Some(controls) if shared::exactly(controls, 0.0) => "Ein Gerät hat seine eigene Temperaturgrenze erreicht – HardwareCockpit regelt keinen Ausgang, die Lüfter blieben beim BIOS.".to_owned(),
                Some(_) => "Ein Gerät hat seine eigene Temperaturgrenze erreicht – jeder geregelte Ausgang lief auf voll oder ging an sein Gerät zurück.".to_owned(),
            },
            "device_emergency_off" => "Die Notfallregel des Geräts hat wieder losgelassen.".to_owned(),
            "hand_back_failed" => "Ein Ausgang ließ sich nicht ans BIOS zurückgeben.".to_owned(),
            "restore_rescued" => {
                "Ein früherer Lauf hatte Ausgänge übernommen – sie sind zurückgegeben.".to_owned()
            }
            "restore_incomplete" => {
                "Nicht jeder Ausgang eines früheren Laufs ließ sich zurückgeben.".to_owned()
            }
            "configuration_unreadable" => {
                "Die Konfigurationsdatei ließ sich nicht lesen – es wird nichts geregelt.".to_owned()
            }
            // A run that only reads (ADR-0221).
            "data_directory_unsafe" => {
                "Der Datenordner ließ sich nicht absichern – der Dienst liest nur und regelt nichts.".to_owned()
            }
            // Named in full, because each of its consequences is visible on
            // its own and none of them says where it comes from.
            "not_elevated" => "Der Dienst läuft ohne Administratorrechte – keine Mainboard-Werte, keine Prozessortemperatur und damit keine Notfallregel, keine Datenträger-Gesundheit, und nur eine einzige Verbindung zur Oberfläche.".to_owned(),
            "loop_stalled" => "Die Regelschleife hat zu lange nichts von sich hören lassen.".to_owned(),
            // ADR-0256: a start that took over what a dead run left driven
            // and did not reach its loop within the watch's patience.
            "start_stalled" => "Der Start des Dienstes kam nicht rechtzeitig bis zur Regelschleife – die Ausgänge, die ein früherer Lauf übernommen hatte, gingen ans BIOS zurück, bis die Schleife lief.".to_owned(),
            "panicked" => "Der Dienst ist abgestürzt.".to_owned(),
            // ADR-0052: the report of that panic, where it was and what
            // it said - in the line itself, which the log page shows.
            "panic_report" => "Der Dienst ist abgestürzt – wo und mit welcher Meldung, steht im Protokoll des Dienstes.".to_owned(),
            // ADR-0085 and ADR-0201: a panic that ended only a request's
            // connection, or switched off only a source that reads.
            "request_panicked" => "Eine Anfrage an den Dienst ist abgestürzt – nur ihre Verbindung wurde geschlossen, der Dienst läuft weiter.".to_owned(),
            "source_panicked" => "Eine Quelle von Messwerten ist abgestürzt – sie liefert bis zum Neustart des Dienstes nichts mehr, die Regelung der Lüfter läuft weiter.".to_owned(),
            // ADR-0061: the pipe could not take a connection, said once per
            // disruption; a window that reads it has its connection back.
            "ipc_unreachable" => "Der Dienst konnte keine Verbindungen annehmen – Fenster und Kommandozeile erreichten ihn nicht.".to_owned(),
            // ADR-0082 and ADR-0256: the watchdog, the standby notification
            // or the watch over the start did not start, so the run takes
            // nothing over - said as the warning of the same name is.
            "unguarded" => "Eine Schutzfunktion des Dienstes ist beim Start nicht angelaufen – in diesem Lauf übernimmt HardwareCockpit keinen Lüfter.".to_owned(),
            // ADR-0067: the firmware set the chip while the machine slept,
            // and the original state was saved afresh.
            "state_recaptured" => "Die Firmware hat Ausgänge im Ruhezustand neu eingestellt – HardwareCockpit hat diesen Stand als ihren ursprünglichen neu gesichert.".to_owned(),
            "controls_released" => {
                "Alle Regelausgänge wurden auf Wunsch ans BIOS übergeben.".to_owned()
            }
            "controls_resumed" => "Die Kurven entscheiden wieder über die Regelausgänge.".to_owned(),
            // ADR-0223: the state file, and what was asked for about it.
            "state_unreadable" => {
                "Der gespeicherte Hardwarezustand ließ sich nicht lesen – der Dienst regelt in diesem Lauf nichts.".to_owned()
            }
            "controls_full" => {
                "Alle Lüfter laufen auf Wunsch mit voller Drehzahl – bis zum Neustart des Rechners.".to_owned()
            }
            "configuration_warned" => configuration_warned(&self.locale, fields),
            "backup_restored" => {
                "Ein gespeicherter Stand der Konfiguration wurde wiederhergestellt.".to_owned()
            }
            "emergency_thresholds_changed" => self.thresholds_changed(fields),
            "emergency_thresholds_refused" => self.thresholds_refused(fields),
            "throttle_point_changed" => self.throttle_point_moved(fields),
            "power_plan_changed" => self.power_plan_changed(fields),
            "curve_source_frozen" => self.curve_source_frozen(fields),
            "curve_source_moving" => format!("{} bewegt sich wieder.", still_which(fields)),
            "external_requested" => format!(
                "{} fragt an, ob es {} liefern darf.",
                program_which(fields),
                program_counted(fields)
            ),
            "external_granted" => format!(
                "{} darf {} liefern.",
                program_which(fields),
                program_counted(fields)
            ),
            "external_declined" => format!("{} wurde abgelehnt.", program_which(fields)),
            "external_revoked" => format!(
                "{} ist nicht mehr zugelassen – seine Sensoren sind entfernt.",
                program_which(fields)
            ),
            // The alarms' occasions are in their own block (ADR-0105).
            other => alarm_event_code(other).map_or_else(|| other.to_owned(), str::to_owned),
        }
    }

    /// In front and not inside the sentence, for every code: a count worked
    /// into the grammar would have to be worked into each sentence.
    fn event_said(&self, occasion: &crate::events::Occasion) -> String {
        let said = self.event_code(&occasion.code, occasion.fields.as_deref());
        if occasion.times > 1 {
            format!("{} Mal: {said}", occasion.times)
        } else {
            said
        }
    }

    fn lasted_for(&self, seconds: u64) -> String {
        shared::lasted_for(seconds)
    }

    /// "läuft noch" only where `system.status` confirms the rule holds right
    /// now, and "besteht noch" of an alarm the service still holds as
    /// active: a fan that stood still stands still, which "läuft noch" would
    /// say the wrong way round.
    fn event_ongoing(&self, code: &str) -> &'static str {
        if code == "emergency_on" || code == "device_emergency_on" {
            "läuft noch"
        } else {
            "besteht noch"
        }
    }

    /// `running` on an occasion means one thing only: no ending line arrived
    /// in this stretch of buffer (`events.rs`). With the level at `warn`,
    /// `emergency_off` is an `info` line and never arrives, so every rule
    /// that took hold would read "läuft noch" for ever; what is true is that
    /// no end is here, not that there is none.
    fn event_end_unknown(&self) -> &'static str {
        "kein Ende im Puffer"
    }

    /// Occasions and not lines: an emergency and its letting go are one
    /// thing that happened. One error and many are the same word.
    fn event_count(&self, level: &str, many: usize) -> String {
        match level {
            "error" => format!("{many} Fehler"),
            "warn" if many == 1 => "1 Warnung".to_owned(),
            "warn" => format!("{many} Warnungen"),
            _ if many == 1 => "1 Hinweis".to_owned(),
            _ => format!("{many} Hinweise"),
        }
    }

    /// Not "0": a nought would say that nothing of this kind happened, when
    /// what is true is that nothing of this kind is ever written down
    /// (ADR-0026).
    fn event_count_none(&self, level: &str) -> &'static str {
        match level {
            "error" => "– Fehler",
            "warn" => "– Warnungen",
            _ => "– Hinweise",
        }
    }

    /// Neither the buffer nor the file has them - both follow the one
    /// setting (`hwcockpitd/src/logging.rs`, `put_in_force`).
    fn events_below_kept(&self, kept: hwcockpit_config::LogLevel) -> String {
        format!(
            "Der Dienst merkt sich nur Zeilen ab „{}“. Was darunter liegt, steht weder im Puffer noch in der Protokolldatei – es ist nicht gezählt, sondern nie geschrieben. Die Stufe steht unter System › Dienst.",
            self.log_level_name(kept)
        )
    }

    fn log_level_name(&self, level: hwcockpit_config::LogLevel) -> &'static str {
        match level {
            hwcockpit_config::LogLevel::Error => "Fehler",
            hwcockpit_config::LogLevel::Warn => "Warnung",
            hwcockpit_config::LogLevel::Info => "Info",
            hwcockpit_config::LogLevel::Debug => "Ausführlich",
        }
    }

    fn events_kept_unknown(&self) -> &'static str {
        "Ab welcher Stufe der Dienst sich Zeilen merkt, weiß dieses Fenster gerade nicht: Die Umgebungsvariable HWCOCKPIT_LOG entscheidet statt der Einstellung, oder die Einstellungen sind noch nicht gelesen. Die Zahl zählt, was in der Liste steht – nicht, was geschehen ist."
    }

    /// The words somebody takes into a bug report when a number on this
    /// card contradicts what they saw happen (ADR-0051).
    fn events_count_why(&self) -> &'static str {
        "Gezählt ist, was in dieser Liste steht – nicht, was auf dieser Maschine geschehen ist. Der Dienst hält nur die letzten Zeilen im Arbeitsspeicher: Älteres fällt heraus, und mit einem Neustart des Dienstes fängt der Puffer von vorn an. Eine Antwort umfasst außerdem höchstens 500 Zeilen. „0 Fehler“ heißt deshalb: keiner in dieser Liste. Ob früher einer war, sagt allein die Protokolldatei."
    }

    /// The one statement about reach that can be proved: the oldest line
    /// that arrived.
    fn events_reach(&self, at: u64, cut: bool, most: usize) -> String {
        if cut {
            format!(
                "die jüngsten {most} Zeilen, ab {}",
                self.moment_with_day(at)
            )
        } else {
            format!("ab {}", self.moment_with_day(at))
        }
    }

    fn events_tier(&self) -> &'static str {
        "Mindeststufe der Ereignisse"
    }

    fn event_tier_label(&self, tier: EventTier) -> &'static str {
        match tier {
            EventTier::All => "Alle",
            EventTier::Warn => "Ab Warnung",
            EventTier::Error => "Nur Fehler",
        }
    }

    /// The names of the settings app's slider, the battery saver and the
    /// game mode as Windows itself calls them.
    fn power_mode(&self, code: &str) -> &'static str {
        match code {
            "battery_saver" => "Energiesparmodus",
            "better_battery" => "Beste Energieeffizienz",
            "balanced" => "Ausbalanciert",
            "high_performance" => "Bessere Leistung",
            "max_performance" => "Beste Leistung",
            "game_mode" => "Spielmodus",
            "mixed_reality" => "Mixed Reality",
            _ => "anderer Modus",
        }
    }

    // The processor's page.

    /// Whole degrees where the limit is one, in the unit chosen.
    fn celsius(&self, value: f64) -> String {
        self.locale.temperature(value, Places::to(1))
    }

    /// In kelvin, or in degrees Fahrenheit where those are chosen.
    fn kelvin(&self, value: f64) -> String {
        self.locale.temperature_delta(value, Places::to(1))
    }

    fn read_only_tag(&self) -> &'static str {
        "nur lesend"
    }

    /// The processor is read and never written; the tag beside its name
    /// says so.
    fn read_only_why(&self) -> &'static str {
        "HardwareCockpit liest den Prozessor nur – in seine Register wird nichts geschrieben."
    }

    /// Said in place of the number, never a nought or a dash on its own.
    fn cpu_no_reading(&self) -> &'static str {
        "Gerade kein gültiger Messwert."
    }

    fn below_the_rule(&self, kelvin: f64) -> String {
        if kelvin > 0.0 {
            format!(
                "{} unter der Notfallschwelle",
                self.locale.temperature_delta(kelvin, Places::default())
            )
        } else {
            "an der Notfallschwelle".to_owned()
        }
    }

    fn same_source(&self) -> &'static str {
        "Dieselbe Temperatur beobachtet die Notfallregel, und nach ihr richten sich die Voreinstellungen zuerst."
    }

    /// A count and never a headline reading: it has no unit, no scale and
    /// no next one coming (`page-layout.md`, 1 and 2).
    fn core_count(&self, count: usize) -> String {
        if count == 1 {
            "1 Kern".to_owned()
        } else {
            format!("{count} {}", self.cpu_cores())
        }
    }

    /// "Chiplets" and never "Kerne": a chiplet holds up to eight of them,
    /// so a 7950X would otherwise stand as two cores for sixteen (ADR-0045).
    /// The same word on the overview's card and on the page.
    fn cpu_chiplets(&self) -> &'static str {
        "Chiplets"
    }

    fn chiplet_count(&self, count: usize) -> String {
        if count == 1 {
            "1 Chiplet".to_owned()
        } else {
            format!("{count} {}", self.cpu_chiplets())
        }
    }

    /// Why the chiplets' degrees and the figure above them are not one
    /// quantity (ADR-0046): Tctl is what the firmware steers by, with an
    /// offset built into it on some models; the chiplets report Tdie.
    /// Nothing here is reckoned against the other.
    fn chiplet_tdie(&self) -> &'static str {
        "Diese Werte sind Tdie, die Sperrschichttemperatur je Chiplet; der Kennwert oben ist Tctl, die Größe, nach der die Firmware regelt. Zwei Bezugsgrößen – die Differenz ist keine Messabweichung, und HardwareCockpit rechnet sie nicht gegeneinander."
    }

    /// The rows stand in the order the processor enumerates its cores or
    /// chiplets, not by temperature - said, because a list of readings that
    /// does not sort itself by them looks unsorted until somebody is told
    /// why.
    fn cpu_parts_order(&self) -> &'static str {
        "in der Reihenfolge des Prozessors"
    }

    /// The service counts energy on Intel and AMD only, so a processor with
    /// a power is one or the other.
    fn power_source(&self, vendor: &str, module: &str) -> String {
        let register = if vendor == "amd" {
            "MSR_AMD_PKG_ENERGY_STATUS, 0xC001029B"
        } else {
            "MSR_PKG_ENERGY_STATUS, 0x611"
        };
        format!(
            "Aus dem Energiezähler des Pakets ({register}), gelesen über das PawnIO-Modul {module} wie die Temperatur."
        )
    }

    fn rule(&self) -> &'static str {
        "Notfallregel"
    }

    /// "bereit" and not "scharf": the rule watches and would take hold, and
    /// "scharf" is the word of weapons and alarm systems, not of a window
    /// that looks after fans (decided on 2026-10-09).
    fn rule_armed(&self) -> &'static str {
        "bereit"
    }

    fn rule_active(&self) -> &'static str {
        "aktiv"
    }

    fn rule_enter(&self) -> &'static str {
        "Eintritt"
    }

    fn rule_exit(&self) -> &'static str {
        "Austritt"
    }

    /// Entry, hold and exit said as one sentence, in the order the rule
    /// works in. The "nach" goes with the seconds only, since 2026-10-12: a
    /// rule without a hold read "nach sofort" until then.
    fn rule_handover(&self, enter_celsius: f64, hold_seconds: f64, exit_celsius: f64) -> String {
        let waits = if hold_seconds <= 0.0 {
            self.hold_for(hold_seconds)
        } else {
            format!("nach {}", self.hold_for(hold_seconds))
        };
        format!(
            "Übernahme ab {} {waits}, zurück unter {}",
            self.celsius(enter_celsius),
            self.celsius(exit_celsius)
        )
    }

    /// The decision behind each basis is cited here and not in the
    /// sentence (ADR-0020). `near_limit` is the five kelvin under the
    /// limit (`UNDER_THE_LIMIT` in `crates/hwcockpitd/src/emergency.rs`),
    /// said as a distance; `set` names where the rule would enter by itself
    /// where the service says it (ADR-0142); `assumed` says what to do
    /// instead since the thresholds can be set (2026-10-13); `stated` is
    /// AMD's figure for the part, "umgerechnet auf Tctl" (ADR-0172).
    fn rule_basis(&self, basis: &str, by_itself: Option<f64>) -> String {
        match basis {
            "throttle" => "Eintritt am Drosselpunkt, den der Prozessor selbst meldet.".to_owned(),
            "near_limit" => format!(
                "Eintritt {} unter der Grenze, die der Prozessor meldet – seine Firmware lässt ihn schon früher drosseln.",
                self.locale.temperature_delta(5.0, Places::default())
            ),
            "assumed" => format!(
                "Der Prozessor meldet keine Grenze; angenommen sind {} Tctl. Liegt die Grenze deines Modells niedriger, greift die Regel erst, wenn du den Eintritt unter Einstellungen › Notfallregel senkst.",
                self.locale.temperature(95.0, Places::default())
            ),
            "stated" => "Der Prozessor meldet keine Grenze; Eintritt an der höchsten Betriebstemperatur, die AMD für dieses Modell angibt, umgerechnet auf Tctl.".to_owned(),
            "set" => by_itself.map_or_else(
                || "Eintritt eingestellt, unter Einstellungen › Notfallregel.".to_owned(),
                |by_itself| {
                    format!(
                        "Eintritt eingestellt, unter Einstellungen › Notfallregel. Von selbst läge er bei {}.",
                        self.celsius(by_itself)
                    )
                },
            ),
            "simulator" => "Schwellen des Simulators – er steht für die Hardware, solange keine erkannt ist.".to_owned(),
            other => other.to_owned(),
        }
    }

    /// The state's name since ADR-0143 ("Prozessor am Drosselpunkt" until
    /// then): since ADR-0142 the rule's entry is not the throttling point,
    /// and what is true on every machine is the threshold the rule holds
    /// at. On one line, and the name as it is: the command line's catalogue
    /// is held to this one by a test (`crates/hwcockpit/src/words.rs`).
    fn at_emergency_threshold(&self) -> &'static str {
        "Prozessor an der Notfallschwelle"
    }

    /// After the word for "ready": "the rule is ready and has nothing to
    /// move on this machine" (ADR-0139).
    fn rule_nothing_to_move(&self) -> &'static str {
        "auf diesem Rechner nichts zu bewegen"
    }

    /// What is going on, why nothing happens, and that it is no emergency;
    /// the clause after the colon is `EMERGENCY_NOTHING_REGULATED`, which
    /// nothing else says alone.
    fn rule_nothing_to_move_why(&self) -> &'static str {
        "Der Prozessor steht an der Notfallschwelle. Die Notfallregel ist bereit und hat auf diesem Rechner nichts zu bewegen: HardwareCockpit regelt keinen Ausgang, die Lüfter regelt das BIOS. Ein Notfall ist das nicht."
    }

    /// The handover says "Übernahme ab …, zurück unter …" there, and
    /// nothing is taken over or given back; the threshold still says when
    /// the processor is at it (since 2026-10-23).
    fn rule_with_nothing_to_move(&self, enter_celsius: f64) -> String {
        format!(
            "Notfallschwelle {}, {}",
            self.celsius(enter_celsius),
            self.rule_nothing_to_move()
        )
    }

    fn tj_max(&self) -> &'static str {
        "TjMax"
    }

    fn tcc_offset(&self) -> &'static str {
        "TCC-Offset"
    }

    fn not_reported(&self) -> &'static str {
        "nicht gemeldet"
    }

    fn limit_why_intel(&self) -> &'static str {
        "Ab dem Drosselpunkt senkt der Prozessor selbst seinen Takt. Er liegt um den TCC-Offset unter TjMax – ohne Offset ist er TjMax."
    }

    fn limit_why_amd(&self) -> &'static str {
        "Auf Zen setzt die Firmware die Grenze; kein Register meldet sie."
    }

    /// Neither an AMD processor nor one that reports its limit.
    fn limit_why_unreported(&self) -> &'static str {
        "Dieser Prozessor meldet keine Grenze, die HardwareCockpit lesen kann."
    }

    /// Facts of the service's start, not readings: the service reads the
    /// registers once and never writes them. "Dauerleistung" and
    /// "Kurzzeitleistung", with the register's own names behind them,
    /// because PL1 and PL2 are what a reader searches for.
    fn power_limit_pl1(&self) -> &'static str {
        "Dauerleistung (PL1)"
    }

    fn power_limit_pl2(&self) -> &'static str {
        "Kurzzeitleistung (PL2)"
    }

    fn design_power(&self) -> &'static str {
        "TDP"
    }

    fn turbo_clock(&self) -> &'static str {
        "Turbo-Takt"
    }

    fn watts_figure(&self, watts: f64) -> String {
        shared::watts_figure(&self.locale, watts)
    }

    /// Milliseconds below a second: PL2's window is a few of them on the
    /// processors that state one.
    fn limit_window(&self, seconds: f64) -> String {
        shared::limit_window(&self.locale, seconds)
    }

    fn power_limit(&self, watts: f64, window_s: f64, enabled: bool) -> String {
        if enabled {
            format!(
                "{} über {}",
                self.watts_figure(watts),
                self.limit_window(window_s)
            )
        } else {
            format!("{}, nicht aktiv", self.watts_figure(watts))
        }
    }

    fn power_limits_why(&self, locked: bool) -> String {
        let said = "Was der Prozessor seinem Paket an Leistung erlaubt: im Mittel über das Zeitfenster bis PL1, kurzzeitig bis PL2. Darüber senkt er seinen Takt. Gelesen beim Start des Dienstes; HardwareCockpit ändert die Grenzen nie.";
        if locked {
            format!("{said} Die Firmware hat sie bis zum nächsten Neustart gesperrt.")
        } else {
            said.to_owned()
        }
    }

    fn turbo_up_to(&self, megahertz: f64) -> String {
        format!("bis {}", shared::gigahertz(&self.locale, megahertz))
    }

    fn turbo_steps_why(&self, megahertz: &[f64]) -> String {
        let steps = megahertz
            .iter()
            .map(|step| self.gigahertz_figure(*step))
            .collect::<Vec<_>>()
            .join(" · ");
        format!(
            "Der höchste Takt je Stufe: {steps} {}. Bis zu den hybriden Prozessoren gilt die erste Stufe mit einem aktiven Kern, die zweite mit zweien; sonst sind es Gruppen, deren Größe der Prozessor HardwareCockpit nicht lesen lässt.",
            self.si_gigahertz()
        )
    }

    fn power_limited(&self) -> &'static str {
        "Von Leistungsgrenze gebremst"
    }

    fn power_limited_why(&self) -> &'static str {
        "Der Anteil der Zeit seit der letzten Messung, in dem eine Leistungsgrenze den Prozessor gebremst hat."
    }

    fn source_sensor(&self) -> &'static str {
        "Sensor"
    }

    fn source_module(&self) -> &'static str {
        "PawnIO-Modul"
    }

    fn module_origin(&self, release: &str, file: Option<&str>) -> String {
        file.map_or_else(
            || format!("Release {release}, eingebettet, Prüfsumme geprüft"),
            |file| format!("ersetzt durch {file}"),
        )
    }

    /// Grouped by measurement and not by core, because the question in
    /// front of sixteen cores is "which one" - a comparison down one
    /// measurement, not across three.
    fn cpu_clock(&self) -> &'static str {
        "Takt"
    }

    fn cpu_load(&self) -> &'static str {
        "Auslastung"
    }

    fn cpu_voltage(&self) -> &'static str {
        "Spannung"
    }

    /// The clock a core runs at while it works, on every machine (decided
    /// on 2026-10-22, going back on the effective clock of 2026-10-21) -
    /// said, because it stays high at idle, where the load and the power
    /// show the sleeping.
    fn cpu_clock_why(&self) -> &'static str {
        "Der Takt, mit dem jeder Kern läuft, während er arbeitet. Im Leerlauf schläft ein Kern die meiste Zeit – das zeigen die Auslastung und die Leistung, nicht der Takt."
    }

    fn cpu_clock_mean_why(&self) -> &'static str {
        "Der Mittelwert über alle Kerne, jeder mit dem Takt, mit dem er läuft, während er arbeitet. Im Leerlauf schläft ein Kern die meiste Zeit – das zeigen die Auslastung und die Leistung, nicht der Takt."
    }

    /// The unit's own short name over the figure, as the layout names the
    /// sensor (ADR-0215).
    fn cpu_npu(&self) -> &'static str {
        "NPU"
    }

    fn cpu_npu_why(&self) -> &'static str {
        "Die Auslastung der NPU, der KI-Einheit im Prozessor – die ihrer am stärksten ausgelasteten Engine, wie der Grafikkern von Windows sie meldet."
    }

    /// A request, and called one: "Spannung" alone over it would read as a
    /// measurement (ADR-0183).
    fn cpu_voltage_requested(&self) -> &'static str {
        "Angeforderte Spannung"
    }

    fn cpu_voltage_requested_why(&self) -> &'static str {
        "Die Spannung, die jeder Kern beim Spannungsregler des Boards anfordert (VID) – eine Anforderung, keine Messung."
    }

    fn cpu_core_power(&self) -> &'static str {
        "Leistung"
    }

    fn cpu_core_power_why(&self) -> &'static str {
        "Aus dem Energiezähler, den der Prozessor für jeden Kern führt, über die Zeit seit der letzten Messung."
    }

    /// Named with the interface they come over, as the service names them
    /// ("CPU Core (SVI2)", "CPU SoC (SVI2)").
    fn regulator_core(&self) -> &'static str {
        "Kernspannung (SVI2)"
    }

    fn regulator_soc(&self) -> &'static str {
        "SoC-Spannung (SVI2)"
    }

    fn regulator_why(&self) -> &'static str {
        "Was der Spannungsregler des Boards dem Prozessor über seine Telemetrie (SVI2) meldet: für die Kerne zusammen und für den SoC."
    }

    /// In the same words the drives, the memory and the interfaces head
    /// their hour (`page-layout.md`, 9).
    fn cpu_history(&self) -> &'static str {
        "Letzte Stunde"
    }

    fn over_the_hour(&self) -> &'static str {
        "letzte Stunde"
    }

    fn span_lowest(&self) -> &'static str {
        "min"
    }

    fn span_highest(&self) -> &'static str {
        "max"
    }

    fn span_mean(&self) -> &'static str {
        "Ø"
    }

    /// Said once per group.
    fn span_legend(&self) -> &'static str {
        "heller Bereich: wo der Wert in der letzten Stunde lag"
    }

    /// A bar whose scale is unstated cannot be read, and the groups do not
    /// share one. The clock's and the power's scale is the highest
    /// *measured*: no register states a maximum. The temperature's ends at
    /// the limit the processor reports (ADR-0150), and is named the
    /// throttling point where it is that; elsewhere `group_scale_marked`.
    /// The voltage's runs from nought: a scale hung between the lowest and
    /// the highest core would draw a tenth of a volt as the difference
    /// between an empty bar and a full one.
    fn group_scale(&self, measurement: &str, from: f64, to: Option<f64>) -> String {
        match (measurement, to) {
            ("temperature", None) => {
                "Maßstab offen – dieser Prozessor meldet keine Grenze".to_owned()
            }
            ("temperature", Some(to)) => format!(
                "{} bis {}, dem Drosselpunkt",
                self.locale.temperature_figure(from, Places::default()),
                self.celsius(to)
            ),
            ("clock", None) => "Maßstab offen – noch kein Takt gemessen".to_owned(),
            ("clock", Some(to)) => format!(
                "0 bis {}, dem höchsten gemessenen",
                shared::gigahertz(&self.locale, to)
            ),
            ("voltage", None) => "Maßstab offen – noch keine Spannung gemessen".to_owned(),
            ("voltage", Some(to)) => format!(
                "0 bis {} V, der höchsten gemessenen",
                shared::volt_figure(&self.locale, to)
            ),
            ("power", None) => "Maßstab offen – noch keine Leistung gemessen".to_owned(),
            ("power", Some(to)) => format!(
                "0 bis {} W, der höchsten gemessenen",
                self.reading(Some(to), "power")
            ),
            _ => "0 bis 100 %".to_owned(),
        }
    }

    /// In the words of the sentence it stands in for: a part of the
    /// picture, a colon, what it is. "Grenze" is what the rule's own
    /// sentence calls TjMax.
    fn group_scale_marked(&self, from: f64, to: f64, mark: f64) -> String {
        format!(
            "{} bis {}, der Grenze des Prozessors · Marke: {} {}",
            self.locale.temperature_figure(from, Places::default()),
            self.celsius(to),
            self.throttle_point(),
            self.celsius(mark)
        )
    }

    /// Gigahertz and not the megahertz the sensor carries: the page says
    /// the same quantity in a headline, in sixteen rows and in the scale.
    fn si_gigahertz(&self) -> &'static str {
        "GHz"
    }

    fn gigahertz_figure(&self, megahertz: f64) -> String {
        shared::gigahertz_figure(&self.locale, megahertz)
    }

    fn core_label(&self, index: usize) -> String {
        shared::core_label(index)
    }

    fn group_range(&self, measurement: &str, low: f64, high: f64) -> String {
        shared::group_range(&self.locale, measurement, low, high)
    }

    /// It says what is being chosen, not what the buttons do.
    fn group_shape_choice(&self) -> &'static str {
        "Form der Messgruppen"
    }

    fn group_shape_label(&self, shape: GroupShape) -> &'static str {
        match shape {
            GroupShape::Rows => "Zeilen",
            GroupShape::Bands => "Säulen",
        }
    }

    fn group_mark(&self, measurement: &str, value: f64, step: f64) -> String {
        shared::group_mark(&self.locale, measurement, value, step)
    }

    fn processor_unreadable(&self) -> &'static str {
        "Die Temperatur des Prozessors ist nicht lesbar – der Treiber fehlt, das Recht dafür fehlt dem Dienst, oder dieser Prozessor ist nicht bekannt. Ohne sie hat die Notfallregel keine Quelle, und HardwareCockpit übernimmt keinen Lüfter."
    }

    /// Short, because it sits in a badge beside a number.
    fn core_class_fast(&self) -> &'static str {
        "schnell"
    }

    fn core_class_middle(&self) -> &'static str {
        "mittel"
    }

    /// As fast as this core goes, not how busy it is.
    fn core_class_thrifty(&self) -> &'static str {
        "sparsam"
    }

    /// No processor has more than three classes today; rather than two
    /// more adjectives, the position.
    fn core_class_rank_word(&self, rank: usize, count: usize) -> String {
        format!("Rang {} von {count}", rank + 1)
    }

    /// About the ranking and not the silicon: a low clock of the lowest
    /// rank is a ceiling rather than idleness - under load, since at idle a
    /// core sleeps most of the time (2026-10-21, kept on 2026-10-22).
    fn core_class_why(&self, rank: usize, count: usize) -> String {
        if rank == 0 {
            "Windows stuft diesen Kern als einen der leistungsfähigsten des Prozessors ein."
                .to_owned()
        } else if rank + 1 == count {
            "Windows stuft diesen Kern am niedrigsten ein. Bleibt sein Takt unter Last unter dem der anderen Kerne, ist das die Obergrenze des Kerns und kein Leerlauf.".to_owned()
        } else {
            "Windows stuft diesen Kern zwischen den schnellsten und den sparsamsten ein.".to_owned()
        }
    }

    /// „Intel nennt ihn …“ and not „das ist ein …“: the ranking is read,
    /// the name is the vendor's marketing (ADR-0044).
    fn core_class_vendor_why(&self, vendor: &str, vendor_word: &str) -> String {
        format!("{vendor} nennt ihn {vendor_word}.")
    }

    fn core_class_run(&self, from: &str, to: &str, badge: &str) -> String {
        shared::core_class_run(from, to, badge)
    }

    fn core_class_run_separator(&self) -> &'static str {
        " · "
    }

    /// "Plan" and "Modus" before each where the two say different things,
    /// so that "Ausbalanciert · Ausbalanciert" does not read like a word
    /// said twice: where they say the same, it is said once.
    fn power_plan_said(&self, plan: Option<&str>, mode: Option<&str>) -> String {
        let mode = mode
            .filter(|mode| !mode.is_empty())
            .map(|mode| self.power_mode(mode));
        shared::power_plan_said(plan, mode, ("Plan", "Modus"))
    }

    fn power_plan(&self) -> &'static str {
        "Energieplan von Windows"
    }

    /// "Rechenzeit" and not "Last": the figure is processor time over an
    /// interval - a load of the processor would be the page's own figure.
    fn busy_head(&self) -> &'static str {
        "Programme mit der meisten Rechenzeit"
    }

    fn busy_scale(&self) -> &'static str {
        "Anteil am ganzen Prozessor"
    }

    /// The share over the last five seconds, the interval between two
    /// questions (ADR-0155), as the German Task Manager names its column.
    fn busy_scale_why(&self) -> &'static str {
        "Je Programm die Summe über seine Prozesse: wie viel des ganzen Prozessors – aller logischen Prozessoren zusammen – sie in den letzten fünf Sekunden gerechnet haben, wie die Spalte „CPU“ im Task-Manager. Ein Programm, das einen von 22 logischen Prozessoren ganz auslastet, steht bei 4,5 %. Der Balken reicht von nichts bis zum ganzen Prozessor."
    }

    /// A share needs two readings, and the second comes with the next
    /// question, five seconds on (ADR-0155).
    fn busy_measuring(&self) -> &'static str {
        "Wird gemessen … Der Anteil braucht zwei Messungen im Abstand von fünf Sekunden; die Liste folgt mit der nächsten."
    }

    /// `unsupported` is a system without Windows' process times; a code
    /// this build does not know reads as the plain failure.
    fn busy_why(&self, code: Option<&str>) -> String {
        match code {
            Some("unsupported") => "Dieses System nennt die Rechenzeit der Programme nicht.",
            _ => "Windows hat die Liste der Programme nicht herausgegeben.",
        }
        .to_owned()
    }

    fn particulars(&self) -> &'static str {
        "Kenndaten"
    }

    fn particulars_open(&self) -> &'static str {
        "Kenndaten des Prozessors anzeigen"
    }

    fn particulars_processor(&self) -> &'static str {
        "Prozessor"
    }

    fn particulars_build(&self) -> &'static str {
        "Takt und Aufbau"
    }

    fn particulars_cache(&self) -> &'static str {
        "Cache"
    }

    fn particulars_code_name(&self) -> &'static str {
        "Codename"
    }

    fn particulars_socket(&self) -> &'static str {
        "Sockel"
    }

    fn particulars_family(&self) -> &'static str {
        "Familie"
    }

    fn particulars_model(&self) -> &'static str {
        "Modell"
    }

    fn particulars_stepping(&self) -> &'static str {
        "Stepping"
    }

    fn particulars_threads(&self) -> &'static str {
        "Threads"
    }

    fn particulars_instructions(&self) -> &'static str {
        "Befehlssätze"
    }

    /// A unified cache by its level alone: "L2".
    fn particulars_cache_name(&self, level: u8, kind: &str) -> String {
        match kind {
            "data" => format!("L{level} Daten"),
            "instruction" => format!("L{level} Befehle"),
            "trace" => format!("L{level} Trace"),
            _ => format!("L{level}"),
        }
    }

    fn particulars_cache_ways(&self, ways: Option<u8>, full: bool) -> Option<String> {
        if full {
            Some("voll assoziativ".to_owned())
        } else {
            ways.map(|ways| format!("{ways}-fach"))
        }
    }

    /// Each of the six values named as AMD's tools name it.
    fn smu_table(&self) -> &'static str {
        "Aus der SMU-Tabelle"
    }

    fn smu_tdc(&self) -> &'static str {
        "TDC"
    }

    fn smu_edc(&self) -> &'static str {
        "EDC"
    }

    fn smu_fabric_clock(&self) -> &'static str {
        "Fabric-Takt (FCLK)"
    }

    fn smu_uncore_clock(&self) -> &'static str {
        "Speichercontroller-Takt (UCLK)"
    }

    fn smu_memory_clock(&self) -> &'static str {
        "Speichertakt (MCLK)"
    }

    fn smu_soc_temperature(&self) -> &'static str {
        "SoC-Temperatur"
    }

    fn smu_currents_why(&self) -> &'static str {
        "TDC und EDC zeigt HardwareCockpit als Ströme, wie die Tabelle sie führt. Ob es der Strom von jetzt ist oder die Grenze, die die Firmware setzt, ist nicht belegt."
    }

    fn telemetry_heading(&self) -> &'static str {
        "Telemetrie des Prozessors"
    }

    fn telemetry_what(&self) -> &'static str {
        "Der Prozessor legt Messwerte seiner Teile in einem Bereich ab, den HardwareCockpit nur liest: Temperaturen von PCH, Systemagent, Kamera-, Anzeige-, KI- und Medieneinheit, vom Arbeitsspeicher und vom Grafik-Die, dazu Energiezähler und Datenmengen. Keiner dieser Werte steuert die Notfallregel."
    }

    /// Beside a reading that rests on Intel's description alone - Meteor
    /// Lake's throughputs, and every reading of another processor.
    fn telemetry_unproven(&self) -> &'static str {
        "Nach Intels Beschreibung gelesen und an keiner Messung geprüft – der Wert kann um einen festen Faktor falsch sein."
    }

    fn telemetry_state(&self, state: &str, reason: Option<&str>) -> String {
        match (state, reason) {
            ("reading", _) => "Wird gelesen.",
            ("unknown", _) => {
                "Nicht gelesen: Den Aufbau der Bereiche, die dieser Prozessor meldet, kennt HardwareCockpit nicht. Der Bericht zur Fehlersuche nennt ihre Kennungen."
            }
            ("not_walked", Some("no_telemetry")) => {
                "Nicht gelesen: Das Gerät meldet keine Telemetrie."
            }
            ("not_walked", Some("past_window")) => {
                "Nicht gelesen: Das Verzeichnis der Telemetrie liegt außerhalb des Bereichs, den das Modul liest."
            }
            ("not_walked", _) => {
                "Nicht gelesen: Das Verzeichnis der Telemetrie hat einen Aufbau, den HardwareCockpit nicht liest."
            }
            ("failed", Some("lock")) => {
                "Nicht gelesen: Ein anderes Programm hielt beim Start die gemeinsame Sperre des PCI-Busses."
            }
            ("failed", _) => {
                "Nicht gelesen: Das Modul für die Telemetrie hat beim Start nicht geantwortet."
            }
            (other, _) => other,
        }
        .to_owned()
    }

    fn telemetry_region(&self, reason: Option<&str>) -> String {
        match reason {
            None => "gelesen".to_owned(),
            Some("unknown_guid") => "nicht gelesen – Aufbau unbekannt".to_owned(),
            Some("past_window") => {
                "nicht gelesen – außerhalb des Bereichs, den das Modul liest".to_owned()
            }
            Some("access_type" | "other_bar") => {
                "nicht gelesen – anders angebunden, als HardwareCockpit liest".to_owned()
            }
            Some("unpaired") => "nicht gelesen – der zugehörige zweite Bereich fehlt".to_owned(),
            Some("duplicate") => "nicht gelesen – doppelt gemeldet".to_owned(),
            Some(other) => format!("nicht gelesen ({other})"),
        }
    }

    fn telemetry_guid(&self, guid: u32) -> String {
        shared::telemetry_guid(guid)
    }

    fn telemetry_label<'a>(&self, field: &'a str) -> &'a str {
        match field {
            "pch" => "PCH",
            "system_agent" => "Systemagent",
            "ipu" => "Kameraeinheit (IPU)",
            "display" => "Anzeigeeinheit",
            "vpu" => "KI-Einheit (VPU)",
            "media" => "Medieneinheit",
            "dram" => "Arbeitsspeicher (DRAM)",
            "graphics_min" => "Grafik-Die, kühlste Stelle",
            "graphics_max" => "Grafik-Die, heißeste Stelle",
            "package_power" => "Paketleistung laut Telemetrie",
            "ia_power" => "Spannungswandler der Kerne",
            "gt_power" => "Spannungswandler der Grafik",
            "memory_read" => "Speicher, gelesen",
            "memory_write" => "Speicher, geschrieben",
            "io_read" => "Ein-/Ausgabe, gelesen",
            "io_write" => "Ein-/Ausgabe, geschrieben",
            other => other,
        }
    }

    fn memory_physical_why(&self) -> &'static str {
        "Was nicht verfügbar ist – Programme und Windows selbst. Windows führt keinen Zähler dafür; der Wert ist die Differenz."
    }

    fn memory_available_why(&self) -> &'static str {
        "Was Programme sofort bekommen können."
    }

    /// Worked out, not read, and it says so: a computed number that looks
    /// like a measured one is the same untruth as a limit nobody named.
    fn memory_available_diff(&self) -> &'static str {
        "Standby und Frei zusammen – was Windows verfügbar nennt. Arbeitsspeicher gesamt minus In Verwendung; der Dienst liest diesen Wert nicht selbst."
    }

    fn memory_free_diff(&self) -> &'static str {
        "Arbeitsspeicher gesamt minus In Verwendung und Standby. Der Dienst liest diesen Wert nicht selbst."
    }

    fn memory_commit(&self) -> &'static str {
        "Zugesichert"
    }

    fn memory_commit_why(&self) -> &'static str {
        "Arbeitsspeicher plus Auslagerungsdatei. So viel darf Windows insgesamt versprechen; nähert sich der Wert der Grenze, wird der Rechner zäh."
    }

    fn memory_commit_scale_why(&self) -> &'static str {
        "Der Maßstab ist keine feste Zahl: vergrößert Windows die Auslagerungsdatei, wächst die Grenze mit."
    }

    fn memory_commit_mark_why(&self, whole: &str) -> String {
        format!(
            "Die Marke steht bei der Größe des Arbeitsspeichers ({whole}). Was darüber hinaus zugesichert ist, muss die Auslagerungsdatei decken."
        )
    }

    fn memory_breakdown(&self) -> &'static str {
        "Aufschlüsselung"
    }

    fn memory_source(&self) -> &'static str {
        "Windows selbst, ohne Treiber"
    }

    fn memory_parts(&self) -> &'static str {
        "Aufteilung"
    }

    fn memory_promise(&self) -> &'static str {
        "Zusicherung"
    }

    fn memory_limit(&self) -> &'static str {
        "Grenze"
    }

    fn memory_total(&self) -> &'static str {
        "Arbeitsspeicher gesamt"
    }

    fn memory_history(&self) -> &'static str {
        "Letzte Stunde"
    }

    fn memory_history_why(&self) -> &'static str {
        "In GiB, damit Belegung und Zusicherung auf dieselbe Achse passen. Steigt die Zusicherung über den Arbeitsspeicher, lagert der Rechner aus."
    }

    fn memory_ids_why(&self) -> &'static str {
        "So beginnen die Kennungen der Speichersensoren – unter diesem Pfad stehen sie in der Sensorliste und als Kurvenquelle."
    }

    fn memory_read_only_why(&self) -> &'static str {
        "HardwareCockpit liest den Arbeitsspeicher nur – an ihm wird nichts eingestellt."
    }

    fn memory_unreadable(&self) -> &'static str {
        "Der Dienst meldet keine Werte zum Arbeitsspeicher."
    }

    fn memory_no_reading(&self) -> &'static str {
        "Gerade kein gültiger Messwert."
    }

    fn memory_no_share(&self) -> &'static str {
        "Kein Anteil ohne Ganzes: der Dienst meldet keine Gesamtgröße."
    }

    fn modules_head(&self) -> &'static str {
        "Bestückung"
    }

    fn modules_source(&self) -> &'static str {
        "laut Firmware"
    }

    fn modules_source_why(&self) -> &'static str {
        "Was die Firmware in ihrer SMBIOS-Tabelle über den Arbeitsspeicher einträgt – je Steckplatz oder aufgelöteten Baustein einen Eintrag. Der Dienst liest sie einmal beim Start. Was die Firmware leer lässt, fehlt hier auch; gleiche Einträge stehen in einer Zeile."
    }

    fn module_size_unknown(&self) -> &'static str {
        "Größe unbekannt"
    }

    fn module_form<'a>(&self, code: &'a str) -> &'a str {
        match code {
            "dimm" => "DIMM-Modul",
            "sodimm" => "SO-DIMM-Modul",
            "row_of_chips" => "Chipreihe auf der Platine",
            "chip" => "einzelner Chip",
            "die" => "Chip-Die",
            "simm" => "SIMM-Modul",
            "sip" => "SIP-Modul",
            "dip" => "DIP-Baustein",
            "zip" => "ZIP-Baustein",
            "proprietary_card" => "herstellereigene Karte",
            "tsop" => "TSOP-Baustein",
            "rimm" => "RIMM-Modul",
            "srimm" => "SO-RIMM-Modul",
            "fb_dimm" => "FB-DIMM-Modul",
            other => other,
        }
    }

    /// Without grouping: a rate is a designation, "3200", not an amount.
    fn module_speed(&self, speed: Option<u32>, configured: Option<u32>) -> String {
        match (speed, configured) {
            (None, None) => String::new(),
            (None, Some(configured)) => format!("eingestellt {configured} MT/s"),
            (Some(speed), None) => format!("{speed} MT/s"),
            (Some(speed), Some(configured)) if configured == speed => format!("{speed} MT/s"),
            (Some(speed), Some(configured)) => format!("{speed} MT/s, eingestellt {configured}"),
        }
    }

    fn module_place(&self, place: Option<&str>, bank: Option<&str>) -> String {
        match (place, bank) {
            (None, None) => "ohne Bezeichnung".to_owned(),
            (None, Some(bank)) => bank.to_owned(),
            (Some(place), None) => place.to_owned(),
            (Some(place), Some(bank)) => format!("{place} ({bank})"),
        }
    }

    fn module_places(&self, places: &[String]) -> String {
        format!("Laut Firmware: {}", places.join(", "))
    }

    fn modules_free(&self, count: usize) -> String {
        if count == 1 {
            "1 Steckplatz frei".to_owned()
        } else {
            format!("{count} Steckplätze frei")
        }
    }

    fn module_temps_head(&self) -> &'static str {
        "Temperatur der Module"
    }

    fn module_temps_source(&self) -> &'static str {
        "über den SMBus, nur lesend"
    }

    fn module_temps_source_why(&self) -> &'static str {
        "Was die Sensoren auf den Modulen melden, gelesen über den SMBus der Hauptplatine. Der Dienst sucht beim Start einmal nach ihnen und schreibt nichts auf den Bus – ein Modul, das sich nur nach einem Schreibzugriff lesen ließe, bleibt ungelesen und sagt, warum."
    }

    fn module_temp_unreadable(&self) -> &'static str {
        "Temperatur nicht lesbar"
    }

    fn module_on_bus(&self, slot: u8) -> String {
        format!("Modul auf Platz {slot}")
    }

    fn module_on_bus_why(&self, slot: u8) -> String {
        let address = 0x50 + u16::from(slot);
        format!(
            "Platz {slot} auf dem SMBus, SPD-Adresse {address:X}h. Welcher Steckplatz das ist, lässt sich ohne Schreibzugriff nicht lesen; deshalb steht hier nicht der Name aus der Firmware."
        )
    }

    fn module_temp_reason<'a>(&self, code: &'a str) -> &'a str {
        match code {
            "no_sensor" => "Das Modul hat keinen Temperatursensor.",
            "sensor_disabled" => {
                "Der Sensor des Moduls ist abgeschaltet; ihn einzuschalten wäre ein Schreibzugriff."
            }
            "registers_hidden" => {
                "Der SPD-Hub verbirgt seine Register hinter einer anderen Seite; sie umzustellen wäre ein Schreibzugriff. Nachdem der Rechner einmal stromlos war, ist er wieder lesbar."
            }
            "two_byte_addressing" => {
                "Der SPD-Hub ist auf Zwei-Byte-Adressierung gestellt; sie zurückzustellen wäre ein Schreibzugriff."
            }
            "no_driver" => "Dafür braucht der Dienst den Treiber PawnIO.",
            "no_controller" => {
                "Auf diesem Rechner antwortet kein SMBus-Controller, über den HardwareCockpit liest."
            }
            "bus_busy" => "Ein anderes Programm hat den SMBus beim Start zu lange belegt.",
            "bus_refused" => "Ein anderes Programm sperrt HardwareCockpit vom SMBus aus.",
            "no_lock" => "Die gemeinsame Sperre des SMBus ließ sich nicht anlegen.",
            "other_port" => {
                "Der SMBus-Controller steht auf einem anderen Anschluss; HardwareCockpit stellt ihn nicht um."
            }
            other => other,
        }
    }

    // The curve editor's frame and plot.

    fn curves_heading(&self) -> &'static str {
        "Kurven"
    }

    fn no_curves(&self) -> &'static str {
        "Noch keine Kurve angelegt."
    }

    fn no_fan(&self) -> &'static str {
        "kein Lüfter"
    }

    fn card_no_shape(&self) -> &'static str {
        "kein Verlauf über der Temperatur"
    }

    fn fans_listed(&self, fans: &[&str]) -> String {
        if fans.is_empty() {
            "Kein Lüfter folgt ihr.".to_owned()
        } else {
            format!("Ihr folgen: {}.", listed(fans))
        }
    }

    fn curve_dangerous(&self) -> &'static str {
        "Gefährlich"
    }

    fn rename_curve(&self) -> &'static str {
        "Name der Kurve. Enter übernimmt, Escape verwirft."
    }

    fn undo(&self) -> &'static str {
        "Rückgängig"
    }

    fn redo(&self) -> &'static str {
        "Wiederholen"
    }

    /// The key as the keyboard labels it, as undo's tip names Strg+Z.
    fn apply_tip(&self) -> &'static str {
        "Übernehmen (Strg+S)"
    }

    fn undo_tip(&self, said: Option<&str>) -> String {
        said.map_or_else(
            || format!("{} (Strg+Z)", self.undo()),
            |said| format!("{}: {said} (Strg+Z)", self.undo()),
        )
    }

    fn redo_tip(&self, said: Option<&str>) -> String {
        said.map_or_else(
            || format!("{} (Strg+Y)", self.redo()),
            |said| format!("{}: {said} (Strg+Y)", self.redo()),
        )
    }

    fn step_said(&self, what: &str, name: Option<&str>) -> String {
        let inside = name.map_or_else(String::new, |name| format!(" in „{name}“"));
        let called = name.map_or_else(String::new, |name| format!(" „{name}“"));
        let at = name.map_or_else(String::new, |name| format!(" bei „{name}“"));
        match what {
            "point_moved" => format!("Punkt verschoben{inside}"),
            "point_added" => format!("Punkt hinzugefügt{inside}"),
            "point_removed" => format!("Punkt entfernt{inside}"),
            "renamed" => format!("Kurve umbenannt{inside}"),
            "kind" => format!("Art geändert{inside}"),
            "source" => format!("Quelle geändert{inside}"),
            "curve_changed" => format!("Einstellung geändert{inside}"),
            "curve_added" => format!("Kurve{called} angelegt"),
            "curve_removed" => format!("Kurve{called} gelöscht"),
            "output" => format!("Ausgang geändert{at}"),
            // Added, taken off or moved under "Verwendet von" (ADR-0190).
            "assigned" => format!("Zuordnung geändert{at}"),
            "sensor_added" => format!("Sensor{called} angelegt"),
            "sensor_removed" => format!("Sensor{called} gelöscht"),
            "sensor_changed" => format!("Sensor{called} geändert"),
            // A profile made, renamed or deleted (ADR-0192).
            "profile_added" => format!("Profil{called} angelegt"),
            "profile_renamed" => format!("Profil umbenannt in{called}"),
            "profile_removed" => format!("Profil{called} gelöscht"),
            "discarded" => "Verwerfen".to_owned(),
            "reloaded" => "Neu laden".to_owned(),
            _ => format!("Mehrere Änderungen{inside}"),
        }
    }

    fn apply(&self) -> &'static str {
        "Übernehmen"
    }

    fn discard(&self) -> &'static str {
        "Verwerfen"
    }

    fn changes_open(&self, count: usize) -> String {
        if count == 1 {
            "1 Änderung nicht übernommen".to_owned()
        } else {
            format!(
                "{} Änderungen nicht übernommen",
                shared::count(&self.locale, count)
            )
        }
    }

    fn plot_title(&self) -> &'static str {
        "Lüfterleistung über Temperatur"
    }

    fn plot_title_rpm(&self) -> &'static str {
        "Drehzahl über Temperatur"
    }

    fn preview_against(&self) -> &'static str {
        "Vorschau gegen"
    }

    fn preview_none(&self) -> &'static str {
        "keinen Ausgang"
    }

    fn preview_option(&self, name: &str, follows: bool, writable: bool) -> String {
        if follows {
            format!("{name} (folgt dieser Kurve)")
        } else if writable {
            name.to_owned()
        } else {
            format!("{name} (nur Lesen)")
        }
    }

    fn preview_of(&self, name: &str) -> String {
        format!("Vorschau: {name}")
    }

    fn preview_why(&self) -> &'static str {
        "Gezeichnet, als folgte dieser Ausgang der Kurve – mit seinem Minimum, Start und Stopp. Nichts davon ist geschrieben; zuordnen lässt er sich unter „Lüfter dieser Kurve“. Rampen und die Notfallregel können am Lüfter noch anders entscheiden."
    }

    fn rising(&self) -> &'static str {
        "beim Erwärmen"
    }

    fn falling(&self) -> &'static str {
        "beim Abkühlen"
    }

    fn this_curve(&self) -> &'static str {
        "Diese Kurve"
    }

    fn saved_curve(&self) -> &'static str {
        "Vorher gespeichert"
    }

    fn plot_target(&self) -> &'static str {
        "Soll: Kurve beim Messwert"
    }

    fn plot_target_held(&self) -> &'static str {
        "Soll: Kurve bei der gehaltenen Temperatur"
    }

    fn plot_actual(&self) -> &'static str {
        "Ist: Ausgang laut Dienst"
    }

    fn plot_hysteresis_band(&self) -> &'static str {
        "Hystereseband um die gehaltene Temperatur"
    }

    fn mark_computed(&self, mark: &str) -> String {
        format!("{mark} ({})", self.computed_here())
    }

    fn computed_here(&self) -> &'static str {
        "berechnet im Fenster"
    }

    fn how_to_edit(&self) -> &'static str {
        "Punkt ziehen oder mit Tabulator anspringen und mit den Pfeiltasten verschieben (Umschalt = 5er-Schritte); Escape setzt ihn dabei an den Ausgangspunkt zurück. Doppelklick auf die Fläche oder Einfg fügt einen Punkt hinzu, Entf entfernt den gewählten."
    }

    fn plot_temperature_axis(&self) -> String {
        format!("Temperatur in {}", self.locale.temperature_symbol())
    }

    fn right_now(&self, celsius: f64, value: f64, si: &str) -> String {
        format!(
            "jetzt {} → {} {si}",
            self.locale.temperature(celsius, Places::default()),
            self.locale.figure(value, Digits::most(0))
        )
    }

    fn right_now_apart(
        &self,
        celsius: f64,
        target: f64,
        actual: Option<f64>,
        why: &str,
        si: &str,
    ) -> String {
        let whole = |value: f64| self.locale.figure(value, Digits::most(0));
        let is = actual.map_or_else(
            || why.to_owned(),
            |actual| format!("{} {si} ({why})", whole(actual)),
        );
        format!(
            "jetzt {} → Soll {} {si}, Ist {is}",
            self.locale.temperature(celsius, Places::default()),
            whole(target)
        )
    }

    fn hysteresis_holds(&self, room: f64) -> String {
        format!(
            "Hysterese, noch {} bis zur Reaktion",
            self.locale.temperature_delta(room, Places::to(1))
        )
    }

    fn unreachable(&self, minimum: f64, may_stop: bool, si: &str) -> String {
        let (minimum, below) = (
            shared::as_written(minimum),
            shared::as_written(minimum - 1.0),
        );
        if may_stop {
            format!(
                "nicht erreichbar · zwischen 1 {si} und {below} {si} regelt HardwareCockpit auf {minimum} {si}; 0 {si} bedeutet Stillstand"
            )
        } else {
            format!(
                "nicht erreichbar · unter {minimum} {si} regelt HardwareCockpit auf {minimum} {si}; dieser Ausgang kann nicht stillstehen"
            )
        }
    }

    fn stops_below(&self, stop: f64, si: &str) -> String {
        format!(
            "unter {} {si} steht der Lüfter still",
            shared::as_written(stop)
        )
    }

    fn starts_with(&self, start: f64, si: &str) -> String {
        format!("Anlauf mit {} {si}", shared::as_written(start))
    }

    fn start_why(&self, start: f64, si: &str) -> String {
        format!(
            "Läuft der Lüfter aus dem Stillstand an, bekommt er zuerst kurz {} {si}, danach den wirksamen Wert.",
            shared::as_written(start)
        )
    }

    fn floor_label(&self, value: f64, si: &str) -> String {
        format!("mindestens {} {si}", shared::as_written(value))
    }

    fn ceiling_label(&self, value: f64, si: &str) -> String {
        format!("höchstens {} {si}", shared::as_written(value))
    }

    fn holds_still(&self) -> &'static str {
        "Totband – hier bleibt die Leistung stehen"
    }

    fn points_heading(&self) -> &'static str {
        "Stützpunkte"
    }

    fn temperature_column(&self) -> &'static str {
        "Temperatur"
    }

    fn output_column(&self) -> &'static str {
        "Leistung"
    }

    fn effective_column(&self) -> &'static str {
        "Wirksam"
    }

    fn effective_why(&self) -> &'static str {
        "Offset, Minimum und Stopp des Ausgangs rechnen diesen Wert um, bevor er am Lüfter ankommt. Die Kurve bleibt, wie sie eingetragen ist."
    }

    fn no_conversion(&self) -> &'static str {
        "Ohne Kalibrierung lässt sich die Drehzahl nicht in eine Ansteuerung umrechnen."
    }

    fn remove(&self) -> &'static str {
        "Entfernen"
    }

    fn add_point(&self) -> &'static str {
        "+ Punkt"
    }

    fn no_room_for_point(&self) -> &'static str {
        "Zwischen den Punkten ist kein ganzes Grad mehr frei, und an den Enden ist der Rand erreicht."
    }

    fn curve_warning_lead(&self) -> &'static str {
        "Diese Kurve kühlt nicht, wie sie sollte:"
    }

    fn curve_warning_title(&self) -> &'static str {
        "Diese Kurve trotzdem speichern?"
    }

    fn curve_warning_body(&self) -> &'static str {
        "HardwareCockpit speichert sie, wenn du es so willst – es ist dein Rechner. Die Notfallregeln greifen unabhängig davon: Erreichen Prozessor, Grafikkarte oder ein Laufwerk ihre Schwelle, gehen alle geregelten Lüfter auf 100 %."
    }

    fn curve_warning_keep(&self) -> &'static str {
        "Trotzdem speichern"
    }

    fn cancel(&self) -> &'static str {
        "Abbrechen"
    }

    // A finding this build has no German for is shown as it came, rather
    // than swallowed: an English sentence is more use than none. The third
    // finding, `curve_too_low_hot`, takes its sentence from the parameters
    // (`too_little_in_the_heat`), and a fixed one where none came. What
    // keeps a fan at nought - a duty of nought by hand, a curve "Fest" at
    // nought, an offset that takes a curve or a duty to nought - is said as
    // the window's list of findings says it (`issue_said`; decided on
    // 2026-11-21), with the curve by the name the service sends. So is a
    // file sensor a curve reads (ADR-0224): the running check finds it at
    // the curve's `sensor`, and a store brings it anew for a curve copied
    // from one that reads it. A ramp under the floor (`out_of_range` as a
    // warning) is the output's, at `controls[…]`, which the editor neither
    // files under a curve nor stores anew, so it never comes here.
    fn curve_warning(&self, issue: &hwcockpit_config::Issue) -> String {
        match issue.code.as_deref() {
            Some("curve_falls") => {
                "Sie fällt, während es wärmer wird – der Lüfter dreht langsamer, je heißer es ist."
                    .to_owned()
            }
            Some("curve_standstill") => {
                "Sie hält den Lüfter oberhalb ihres wärmsten Punktes an – und darüber gibt es nichts mehr."
                    .to_owned()
            }
            Some("curve_too_low_hot") if issue.params.is_empty() => {
                "Sie gibt bei der kritischen Temperatur ihres Sensors zu wenig – und die Notfallregeln wachen nur über Prozessor, Grafikkarte und Laufwerke."
                    .to_owned()
            }
            Some("curve_too_low_hot") => {
                super::issues::too_little_in_the_heat(issue, "Sie", &self.locale)
                    .unwrap_or_else(|| issue.message.clone())
            }
            Some(
                "manual_zero"
                | "curve_flat_zero"
                | "offset_zero_hot"
                | "offset_zero_flat"
                | "offset_zero_manual"
                | "file_sensor_gone",
            ) => super::issues::issue_said(issue, &self.locale),
            _ => issue.message.clone(),
        }
    }

    fn warns_below_minimum(&self, minimum: f64) -> String {
        format!(
            "Ein Punkt liegt unter dem Hardware-Minimum. Werte zwischen 1 % und {} % kann dieser Ausgang nicht umsetzen; HardwareCockpit regelt dort auf {} % (durchgezogene Linie).",
            shared::as_written(minimum - 1.0),
            shared::as_written(minimum)
        )
    }

    fn warns_stops_hot(&self, celsius: f64) -> String {
        format!(
            "Diese Kurve hält den Lüfter über {} an. Prüfe, ob das so gemeint ist – eine Notfallregel bleibt davon unberührt.",
            self.locale.temperature(celsius, Places::to(2))
        )
    }

    fn never_runs(&self) -> &'static str {
        "Diese Kurve lässt den Lüfter nie anlaufen: Ihre Obergrenze liegt unter dem, was der Ausgang umsetzen kann."
    }

    fn curve_kept(&self, name: &str) -> String {
        format!("Kurve „{name}“ ist aktiv – behalten?")
    }

    fn curve_not_in_force(&self, released: bool) -> String {
        if released {
            self.tuned_not_in_force(true)
        } else {
            "Gespeichert – kein Ausgang des laufenden Profils folgt dieser Änderung.".to_owned()
        }
    }

    fn confirm_title(&self) -> &'static str {
        "Änderung ist aktiv – behalten?"
    }

    fn confirm_body(&self) -> String {
        format!("Die Änderung ist sofort wirksam. {CONFIRM_WAITS}")
    }

    fn keep(&self) -> &'static str {
        "Beibehalten"
    }

    fn take_back(&self) -> &'static str {
        "Zurücknehmen"
    }

    fn no_service_edit(&self) -> &'static str {
        "Ohne Verbindung zum Dienst lässt sich nichts übernehmen."
    }

    fn actual_held_and_ramps(&self) -> &'static str {
        "Hysterese, dazu Rampe oder Anlauf"
    }

    fn actual_lags(&self) -> &'static str {
        "Hysterese, Rampe oder Anlauf"
    }

    fn actual_other_curve(&self) -> &'static str {
        "folgt einer anderen Kurve"
    }

    fn actual_unapplied(&self) -> &'static str {
        "Änderung noch nicht übernommen"
    }

    fn add_profile(&self) -> &'static str {
        "Profil"
    }

    fn profile_not_running(&self, shown: &str, running: Option<&str>) -> String {
        running.map_or_else(
            || format!("„{shown}“ läuft gerade nicht."),
            |running| format!("„{shown}“ läuft gerade nicht – es läuft „{running}“."),
        )
    }

    fn activate_named(&self, profile: &str) -> String {
        format!("„{profile}“ aktivieren")
    }

    fn changed_elsewhere(&self) -> &'static str {
        "Die Konfiguration wurde an anderer Stelle geändert. Was dort geändert wurde, steht jetzt auch in deinem Entwurf."
    }

    fn reload(&self) -> &'static str {
        "Neu laden"
    }

    fn revert_failed(&self) -> &'static str {
        "Die Rücknahme ist fehlgeschlagen. Es gilt weiterhin der neue Stand – prüfe ihn, oder hol den vorherigen unter Einstellungen › Frühere Stände wiederherstellen zurück."
    }

    fn reload_question(&self) -> &'static str {
        "Entwurf durch den gespeicherten Stand ersetzen?"
    }

    fn reload_body(&self) -> &'static str {
        "„Neu laden“ setzt den gespeicherten Stand an die Stelle deines Entwurfs. Strg+Z holt den Entwurf zurück."
    }

    fn conflict_said(&self, kind: &str, name: &str) -> String {
        let what = match kind {
            "curve" => format!("Die Kurve „{name}“"),
            "output" => format!("Der Ausgang „{name}“"),
            "sensor" => format!("Der Sensor „{name}“"),
            "profile" => format!("Das Profil „{name}“"),
            _ => format!("„{name}“"),
        };
        format!("{what} wurde hier und an anderer Stelle geändert – welche Fassung soll gelten?")
    }

    fn keep_mine(&self) -> &'static str {
        "Meine behalten"
    }

    fn take_stored(&self) -> &'static str {
        "Gespeicherte übernehmen"
    }

    fn conflicts_first(&self, names: &[&str]) -> String {
        let quoted: Vec<String> = names.iter().map(|name| format!("„{name}“")).collect();
        let quoted: Vec<&str> = quoted.iter().map(String::as_str).collect();
        format!(
            "Erst entscheiden, welche Fassung gilt – bei {}.",
            listed(&quoted)
        )
    }

    fn no_config_offline(&self) -> &'static str {
        "Ohne Verbindung zum Dienst ist keine Konfiguration bekannt."
    }

    // Not `save_problem`: those sentences say what became of a change, and
    // here nothing was changed.
    fn config_load_failed(&self, code: &str) -> String {
        let why = match code {
            "unauthorized" => "Zum Lesen fehlt das nötige Recht.".to_owned(),
            "unreachable" => {
                format!("Der Dienst läuft nicht oder ist nicht erreichbar. {START_SERVICE_HOW}")
            }
            "timeout" => "Der Dienst hat nicht geantwortet.".to_owned(),
            "protocol_error" => not_understood(),
            other => format!("Der Dienst hat mit „{other}“ geantwortet."),
        };
        format!("Die Konfiguration ließ sich nicht laden. {why}")
    }

    fn no_points(&self) -> &'static str {
        "Dieser Kurventyp hat keine Stützpunkte – er wird darunter eingestellt."
    }

    fn right_now_heading(&self) -> &'static str {
        "Jetzt"
    }

    fn profile_has_no_curve(&self, profile: &str, controllable: bool) -> String {
        if controllable {
            format!("„{profile}“ hat noch keine Kurve – alle Lüfter bleiben beim BIOS.")
        } else {
            format!(
                "„{profile}“ hat noch keine Kurve – auf diesem Rechner gibt es keinen regelbaren Lüfter."
            )
        }
    }

    fn no_curves_why(&self) -> &'static str {
        "Eine Kurve sagt, welche Leistung ein Lüfter bei welcher Temperatur fahren soll. Lege eine an und ordne sie danach einem Ausgang zu."
    }

    fn unit_heading(&self) -> &'static str {
        "Einheit"
    }

    fn percent_mode(&self) -> &'static str {
        "Prozent"
    }

    fn rpm_mode(&self) -> &'static str {
        "Drehzahl"
    }

    fn si_percent(&self) -> &'static str {
        "%"
    }

    fn si_rpm(&self) -> &'static str {
        "rpm"
    }

    fn not_calibrated(&self) -> &'static str {
        "Für die Drehzahl muss der zugeordnete Ausgang kalibriert sein – erst die Messung sagt, welche Ansteuerung welche Drehzahl erzeugt."
    }

    fn no_operating_point(&self) -> &'static str {
        "Derzeit liegt kein Messwert vor, aus dem sich ein Betriebspunkt ergäbe."
    }

    fn no_operating_point_kind(&self) -> &'static str {
        "Dieser Kurventyp hat keinen Betriebspunkt aus einer einzelnen Temperatur – was er fährt, hängt davon ab, wo er herkommt."
    }

    fn no_operating_point_control(&self) -> &'static str {
        "Der Betriebspunkt kommt bei diesem Kurventyp vom zugeordneten Ausgang. Er bleibt leer, solange keiner zugeordnet ist, kein Messwert vorliegt oder der Ausgang gerade nicht dieser Kurve folgt."
    }

    fn point_from_control(&self) -> &'static str {
        "Gemessen am Ausgang: was gerade gefahren wird, nicht was ein ungespeicherter Entwurf fordern würde."
    }

    fn min_temperature(&self) -> &'static str {
        "Temperatur von"
    }

    fn max_temperature(&self) -> &'static str {
        "Temperatur bis"
    }

    fn min_output(&self) -> &'static str {
        "Leistung von"
    }

    fn max_output(&self) -> &'static str {
        "Leistung bis"
    }

    fn idle_temperature(&self) -> &'static str {
        "Ruhetemperatur"
    }

    fn load_temperature(&self) -> &'static str {
        "Lasttemperatur"
    }

    fn idle_output(&self) -> &'static str {
        "Ruheleistung"
    }

    fn load_output(&self) -> &'static str {
        "Lastleistung"
    }

    fn hold_time(&self) -> &'static str {
        "Haltezeit"
    }

    fn hold_why(&self) -> &'static str {
        "So lange bleibt die Lastleistung noch stehen, bevor sie zurückfallen darf. Das Hochlaufen wartet nie darauf."
    }

    fn trigger_why(&self) -> &'static str {
        "Unter der Ruhetemperatur gilt die Ruheleistung, über der Lasttemperatur die Lastleistung. Dazwischen bleibt stehen, was gerade gilt – der Abstand zwischen beiden ist die Hysterese."
    }

    fn add_word(&self) -> &'static str {
        "Hinzufügen"
    }

    fn add_input(&self) -> &'static str {
        "+ Eingang"
    }

    fn mix_function(&self) -> &'static str {
        "Funktion"
    }

    fn mix_inputs(&self) -> &'static str {
        "Eingangskurven"
    }

    fn move_up(&self) -> &'static str {
        "Nach oben"
    }

    fn move_down(&self) -> &'static str {
        "Nach unten"
    }

    fn order_matters(&self) -> &'static str {
        "Bei „Differenz“ zählt die Reihenfolge: die erste Kurve minus alle übrigen."
    }

    fn too_few_inputs(&self) -> &'static str {
        "Eine Kombinationskurve braucht mindestens zwei Eingänge – mit weniger lehnt der Dienst sie beim Übernehmen ab."
    }

    fn too_many_inputs(&self) -> &'static str {
        "Mehr als acht Eingänge nimmt der Dienst nicht an."
    }

    fn target_temperature(&self) -> &'static str {
        "Zieltemperatur"
    }

    fn deadband(&self) -> &'static str {
        "Totband"
    }

    fn deadband_why(&self) -> &'static str {
        "So nah am Ziel wird nichts geändert – ohne Totband jagte die Drehzahl dem letzten Zehntelgrad hinterher."
    }

    fn step_size(&self) -> &'static str {
        "Schrittweite"
    }

    fn step_why(&self, rpm: bool) -> &'static str {
        if rpm {
            "So viele Umdrehungen je Sekunde bewegt sich die Vorgabe, wenn sie sich bewegt."
        } else {
            "So viel Prozent je Sekunde bewegt sich die Leistung, wenn sie sich bewegt."
        }
    }

    fn output_floor(&self) -> &'static str {
        "Leistung mindestens"
    }

    fn output_ceiling(&self) -> &'static str {
        "Leistung höchstens"
    }

    fn auto_why(&self) -> &'static str {
        "Diese Kurve regelt auf die Zieltemperatur: zu warm, und die Leistung steigt um die Schrittweite; zu kühl, und sie fällt. Innerhalb des Totbands bleibt sie stehen."
    }

    fn follows(&self) -> &'static str {
        "Folgt"
    }

    fn sync_offset(&self) -> &'static str {
        "Versatz"
    }

    fn sync_absolute(&self) -> &'static str {
        "Prozentpunkte"
    }

    fn sync_proportional(&self) -> &'static str {
        "Anteil"
    }

    fn sync_why(&self) -> &'static str {
        "Diese Kurve folgt dem, was der gewählte Ausgang in diesem Zyklus tatsächlich fährt – nach dessen Minimum, Schritten und Stopp."
    }

    fn sync_no_control(&self) -> &'static str {
        "Noch kein Ausgang gewählt. Ohne ihn lässt sich die Kurve nicht speichern."
    }

    fn sync_offset_why(&self, absolute: bool) -> &'static str {
        if absolute {
            "Prozentpunkte werden aufgeschlagen; negative Werte ziehen ab."
        } else {
            "Ein Anteil dessen, was der andere Ausgang fährt: 0,9 sind neun Zehntel."
        }
    }

    fn behaviour(&self) -> &'static str {
        "Verhalten"
    }

    fn hysteresis(&self) -> &'static str {
        "Hysterese"
    }

    fn hysteresis_why(&self, kelvin: f64) -> String {
        if kelvin == 0.0 {
            "Die Leistung folgt jeder Temperaturänderung sofort.".to_owned()
        } else {
            format!(
                "Erst nach {} Änderung wird neu geregelt – das verhindert Pumpen der Drehzahl.",
                self.locale.temperature_delta(kelvin, Places::to(2))
            )
        }
    }

    fn ignore_at_limits(&self) -> &'static str {
        "An den Enden ignorieren"
    }

    fn ignore_at_limits_why(&self) -> &'static str {
        "Jenseits des ersten und letzten Punktes kann sich die Leistung ohnehin nicht mehr ändern; die Hysterese würde dort nur das Erreichen von 0 % oder 100 % verzögern."
    }

    fn limits(&self) -> &'static str {
        "Grenzen"
    }

    fn minimum(&self) -> &'static str {
        "Minimum"
    }

    fn stop(&self) -> &'static str {
        "Stopp"
    }

    fn may_stand(&self) -> &'static str {
        "Darf stillstehen (0 %)"
    }

    fn standing_why(&self, capable: bool, needs_release: bool, allowed: bool) -> &'static str {
        match (capable, needs_release, allowed) {
            (false, _, _) => {
                "Dieser Ausgang kann nicht stillstehen – 0 % wird auf das Minimum angehoben."
            }
            (true, true, true) => {
                "Freigegeben – die Lüfter dieser Karte stehen still, sobald die Kurve 0 % fordert."
            }
            (true, true, false) => {
                "Zero-RPM ist eine Eigenschaft dieser Karte, die du hier freigibst. Ohne Freigabe läuft der Lüfter weiter, auch wenn die Kurve 0 % fordert."
            }
            (true, false, true) => "0 % bedeutet: Der Lüfter steht.",
            (true, false, false) => {
                "Gesperrt – der Lüfter läuft mindestens auf dem Minimum, auch wenn die Kurve 0 % fordert."
            }
        }
    }

    fn standing_processor(&self) -> &'static str {
        "Ein Prozessorlüfter steht nur still, wenn du es hier erlaubst – bis dahin läuft er auf seinem Minimum weiter, auch wenn die Kurve 0 % fordert."
    }

    /// Said under the box where the session lacks the right: ticking it is
    /// carried out at once by the command line run elevated, not kept in
    /// the draft (ADR-0263).
    fn needs_manage_standing(&self) -> &'static str {
        "Stillstehen zu erlauben braucht das Recht „Verwalten“: Windows fragt dafür einmal nach Administratorrechten, und es gilt sofort – ohne „Übernehmen“."
    }

    fn floor_refusal(&self, code: &str, warnings: &str) -> String {
        match code {
            "declined" => format!("{ELEVATION_DECLINED} Geändert wurde nichts."),
            "unauthorized" | "needs_manage" => "Auch mit Administratorrechten hat der Dienst die Änderung nicht erlaubt – geändert wurde nichts.".to_owned(),
            "conflict" => "Die Konfiguration wurde gerade an anderer Stelle geändert – geändert wurde nichts. Versuche es noch einmal.".to_owned(),
            "not_found" => "Diesen Ausgang kennt der Dienst nicht – geändert wurde nichts.".to_owned(),
            "invalid_params" | "validation_failed" => "Der Dienst hat den Wert abgelehnt – geändert wurde nichts.".to_owned(),
            "needs_confirmation" => self.store_refusal(code, warnings),
            _ => elevated_refusal(code, "hwcockpit floor", "der Wert", self.save_problem(code)),
        }
    }

    fn standing_undecided(&self) -> &'static str {
        "Noch nicht entschieden: Bei 0 % steht der Lüfter heute still. Ob er das darf, legt fest, wer das Recht „Verwalten“ hat."
    }

    fn pump_never_stands(&self, name: Option<&str>) -> String {
        let who = name.map_or_else(
            || "Eine Pumpe".to_owned(),
            |name| format!("{name} ist eine Pumpe und"),
        );
        format!("{who} steht nie still – fordert die Kurve 0 %, läuft sie auf ihrem Minimum.")
    }

    fn fallback(&self) -> &'static str {
        "Fehlerverhalten"
    }

    fn fallback_choice(&self) -> &'static str {
        "Ohne Messwert"
    }

    fn fallback_fixed(&self) -> &'static str {
        "Fester Wert"
    }

    fn fallback_when(&self) -> &'static str {
        "Greift nach 3 Zyklen ohne Messwert; nach 3 gültigen Zyklen in Folge folgt der Ausgang wieder seiner Kurve."
    }

    fn fallback_keeper(&self, control: &str) -> String {
        format!("{} regelt selbst", keeper_of(control))
    }

    fn fallback_pump(&self, control: &str) -> String {
        format!(
            "Eine Pumpe läuft ohne Messwert immer auf 100 % – sie darf nicht stehen, und was das {} mit ihr täte, weiß niemand.",
            keeper_of(control)
        )
    }

    fn fallback_why(&self, fixed: Option<f64>, floor: f64, control: &str) -> String {
        let keeper = keeper_of(control);
        if fixed.is_none() {
            format!("Der Ausgang geht ans {keeper} zurück; das {keeper} regelt ihn selbst.")
        } else {
            format!(
                "Der Ausgang läuft auf diesem Wert, mindestens auf {} % – ohne Messwert steht er nie still.",
                shared::decimal(&self.locale, floor)
            )
        }
    }

    fn fallback_full(&self) -> &'static str {
        "Volle Drehzahl"
    }

    fn fallback_unregulated(&self) -> &'static str {
        "Der Ausgang läuft auf 100 % – das Gerät hat keine eigene Regelung, an die HardwareCockpit ihn zurückgeben könnte: Zurückgegeben behielte er den Wert, den er vorher hatte (ein Kanal des Arctic-Lüftercontrollers mindestens 50 %), gleich wie warm es wird."
    }

    fn refused_here(&self, message: &str) -> String {
        format!("Vom Dienst abgelehnt: {message}")
    }

    fn control_params_elsewhere(&self) -> &'static str {
        "Offset, Minimum, Start, Stopp, Anstieg und Abfall gehören zum Ausgang, nicht zur Kurve."
    }

    fn set_at_fan(&self, name: Option<&str>) -> String {
        name.map_or_else(
            || "Eingestellt am Ausgang".to_owned(),
            |name| format!("Eingestellt am Ausgang „{name}“"),
        )
    }

    fn ramps_said(&self, rise: Option<f64>, fall: Option<f64>) -> String {
        let ramp = |seconds: Option<f64>| {
            seconds.map_or_else(
                || "aus".to_owned(),
                |seconds| format!("in {} s", shared::decimal(&self.locale, seconds)),
            )
        };
        format!("Anstieg {} · Abfall {}", ramp(rise), ramp(fall))
    }

    fn source(&self) -> &'static str {
        "Quelle"
    }

    fn sensor_label(&self) -> &'static str {
        "Sensor"
    }

    fn sensor_search(&self) -> &'static str {
        "Sensor suchen"
    }

    fn sensor_list(&self) -> &'static str {
        "Alle Sensoren zeigen"
    }

    fn sensor_none_found(&self) -> &'static str {
        "Kein Sensor passt zu dieser Suche."
    }

    fn sensor_gone_group(&self) -> &'static str {
        "Nicht mehr gemeldet"
    }

    fn device_group(&self, title: &str, detail: Option<&str>) -> String {
        shared::device_group(title, detail)
    }

    fn implausible(&self) -> &'static str {
        "unplausibel"
    }

    fn implausible_why(&self) -> String {
        format!(
            "Ein Eingang des Mainboard-Chips, der {} oder mehr meldet, ist meist nicht angeschlossen. Ein Lüfter auf dieser Quelle liefe dauernd mit voller Leistung.",
            self.locale.temperature(100.0, Places::default())
        )
    }

    fn custom_tag(&self) -> &'static str {
        "eigener Sensor"
    }

    fn pending(&self) -> &'static str {
        "noch nicht übernommen"
    }

    fn pending_source(&self) -> &'static str {
        "Dieser eigene Sensor ist noch nicht übernommen. Werte liefert er, sobald er mit übernommen ist."
    }

    fn source_still(&self) -> &'static str {
        "steht seit 10 min, obwohl die Last schwankte"
    }

    fn source_still_mark(&self) -> &'static str {
        "steht still"
    }

    fn source_gone(&self, sensor: &str) -> String {
        format!(
            "{sensor} liefert derzeit keinen Wert. Der zugeordnete Ausgang geht in sein Fehlerverhalten, nicht auf diese Kurve."
        )
    }

    fn source_stale(&self, sensor: &str) -> String {
        format!(
            "{sensor} liefert keinen gültigen Messwert mehr; der gezeigte ist der letzte und zählt nicht. Die Kurve rechnet derzeit mit keinem gültigen Wert, der zugeordnete Ausgang geht in sein Fehlerverhalten."
        )
    }

    fn mixed_into(&self) -> &'static str {
        "Kombiniert in"
    }

    fn custom_type<'a>(&self, kind: &'a str) -> &'a str {
        match kind {
            "time_average" => "Zeitmittel",
            "mix" => "Mix",
            "offset" => "Offset",
            other => other,
        }
    }

    fn custom_type_hint(&self, kind: &str) -> &'static str {
        match kind {
            "time_average" => {
                "Glättet eine Temperatur über einige Sekunden, damit kurze Spitzen den Lüfter nicht hochtreiben."
            }
            "mix" => {
                "Verbindet mehrere Temperaturen zu einer, etwa die höchste. Die Leistung mehrerer Kurven verbindet eine Kurve vom Typ Kombination."
            }
            "offset" => "Verschiebt eine Temperatur um einen festen Betrag oder Faktor.",
            _ => "",
        }
    }

    fn curve_kind_hint(&self, kind: &str) -> &'static str {
        match kind {
            "graph" => {
                "Du setzt Punkte: welche Leistung bei welcher Temperatur. Dazwischen wird gerade verbunden."
            }
            "linear" => {
                "Eine Gerade zwischen zwei Temperaturen: darunter die kleinste, darüber die größte Leistung."
            }
            "flat" => "Immer dieselbe Leistung, gleich wie warm es ist.",
            "mix" => {
                "Verbindet die Leistung mehrerer Kurven, etwa die höhere von zweien. Temperaturen verbindet ein eigener Sensor vom Typ Mix."
            }
            "trigger" => {
                "Zwei Stufen: ab einer Temperatur hoch, erst unter einer tieferen wieder herunter."
            }
            "sync" => "Folgt der Leistung eines anderen Ausgangs, auf Wunsch mit einem Abstand.",
            "auto" => "Regelt selbst nach, bis die Temperatur auf dem Zielwert steht.",
            _ => "",
        }
    }

    fn fans_of_curve(&self) -> &'static str {
        "Lüfter dieser Kurve"
    }

    fn add_fans(&self) -> &'static str {
        "Lüfter hinzufügen"
    }

    fn no_fans_yet(&self) -> &'static str {
        "Ihr folgt noch kein Lüfter. Mit „+“ kommen welche dazu."
    }

    fn no_output_to_control(&self) -> &'static str {
        "Diese Maschine meldet keinen Ausgang, den HardwareCockpit steuern kann."
    }

    fn fan_now(&self, percent: f64) -> String {
        format!("jetzt {} %", self.locale.figure(percent, Digits::most(0)))
    }

    fn fan_would(&self, percent: f64) -> String {
        format!(
            "in diesem Profil wären es jetzt {} %",
            self.locale.figure(percent, Digits::most(0))
        )
    }

    fn release_fan(&self, fan: &str, control: &str) -> String {
        format!(
            "{fan} abnehmen – geht in diesem Profil ans {} zurück",
            keeper_of(control)
        )
    }

    fn spin_mark(&self, spin: crate::fan_header::Spin, rpm: Option<f64>) -> String {
        let speed = format!(
            "{} {}",
            shared::reading(&self.locale, rpm, "speed"),
            shared::unit(&self.locale, "speed", rpm)
        );
        match spin {
            crate::fan_header::Spin::Turns => format!("dreht · {speed}"),
            crate::fan_header::Spin::Stands => format!("steht · {speed}"),
            crate::fan_header::Spin::Unread => "kein Messwert".to_owned(),
        }
    }

    fn spin_why(&self, spin: crate::fan_header::Spin) -> &'static str {
        match spin {
            crate::fan_header::Spin::Turns => {
                "Der gewählte Sensor misst gerade eine Drehzahl – an diesem Anschluss dreht ein Lüfter."
            }
            crate::fan_header::Spin::Stands => {
                "Der gewählte Sensor misst gerade 0 rpm: Der Lüfter steht, oder an diesem Anschluss hängt keiner. Erst die Messung zeigt, welches von beiden."
            }
            crate::fan_header::Spin::Unread => {
                "Der gewählte Sensor liefert keinen Wert – oft ist sein Zähler im Chip abgeschaltet. An ihm lässt sich nichts messen."
            }
        }
    }

    fn nothing_to_add(&self) -> &'static str {
        "Jeder Ausgang dieser Maschine folgt ihr in diesem Profil schon."
    }

    fn offer_read_only(&self) -> &'static str {
        "nur lesend – HardwareCockpit schreibt diesen Ausgang nicht"
    }

    fn no_controls(&self, chip: bool) -> &'static str {
        if chip {
            "Diese Maschine meldet keinen Ausgang. Der Chip auf dem Mainboard liefert nur Messwerte."
        } else {
            "Diese Maschine meldet keinen Ausgang. Ohne einen erkannten Chip gibt es nichts zuzuordnen."
        }
    }

    fn offer_moves(&self, curve: &str) -> String {
        format!("folgt „{curve}“ – wird umgehängt")
    }

    fn offer_waits(&self, wait: crate::owed::Wait) -> &'static str {
        match wait {
            crate::owed::Wait::Consent => "wartet auf Zustimmung",
            crate::owed::Wait::Proof => "wartet auf Nachweis",
            crate::owed::Wait::Calibration => "wartet auf Kalibrierung",
        }
    }

    fn mode_auto(&self, control: &str) -> String {
        keeper_of(control).to_owned()
    }

    fn create(&self) -> &'static str {
        "Anlegen"
    }

    fn sensor_type(&self) -> &'static str {
        "Sensortyp"
    }

    fn name_label(&self) -> &'static str {
        "Name"
    }

    fn name_example(&self) -> &'static str {
        "z. B. CPU, gemittelt"
    }

    fn new_sensor(&self) -> &'static str {
        "Neuer Sensor"
    }

    fn no_custom_why(&self) -> &'static str {
        "Ein eigener Sensor glättet, mischt oder verschiebt vorhandene Temperaturen – eine Kurve folgt ihm wie jedem anderen Sensor."
    }

    fn pending_why(&self) -> &'static str {
        "Diesen Sensor gibt es bisher nur hier. Der Dienst rechnet ihn erst, wenn er übernommen ist."
    }

    fn sensor_refused(&self) -> &'static str {
        "Der Dienst hat an diesem Sensor etwas abgelehnt – was, steht am Feld."
    }

    fn too_many_custom(&self) -> &'static str {
        "Mehr als 64 eigene Sensoren nimmt der Dienst nicht an."
    }

    fn id_will_be(&self, id: &str) -> String {
        format!("Kennung: {id}")
    }

    fn custom_summary(
        &self,
        sensor: &hwcockpit_config::CustomSensor,
        name_of: &dyn Fn(&str) -> Option<String>,
    ) -> String {
        match sensor {
            hwcockpit_config::CustomSensor::TimeAverage {
                sensor, window_s, ..
            } => {
                let over = format!(
                    "Mittel über {} s",
                    shared::decimal(&self.locale, f64::from(*window_s))
                );
                name_of(sensor).map_or_else(
                    || format!("{over}, noch ohne Sensor"),
                    |of| format!("{over} von {of}"),
                )
            }
            hwcockpit_config::CustomSensor::Mix {
                operation, sensors, ..
            } => {
                let count = sensors.len();
                format!(
                    "{} aus {count} {}",
                    self.mix_operation(shared::operation_word(*operation)),
                    if count == 1 { "Sensor" } else { "Sensoren" }
                )
            }
            hwcockpit_config::CustomSensor::Offset { sensor, offset, .. } => {
                let of = name_of(sensor).unwrap_or_else(|| "noch ohne Sensor".to_owned());
                format!("{of} {}", shared::shift_said(&self.locale, *offset))
            }
        }
    }

    fn custom_no_value(&self) -> &'static str {
        "Gerade kein gültiger Wert – mindestens ein Eingang liefert keinen."
    }

    fn custom_value_stored(&self) -> &'static str {
        "Der Wert gilt für den gespeicherten Stand. Die Änderung hier wirkt erst nach „Übernehmen“."
    }

    fn delete_sensor(&self) -> &'static str {
        "Sensor löschen"
    }

    fn id_label(&self) -> &'static str {
        "Kennung"
    }

    fn id_stays(&self) -> &'static str {
        "Bleibt beim Umbenennen gleich – Kurven und andere Sensoren verweisen darauf."
    }

    fn loops_left_out(&self) -> &'static str {
        "Eigene Sensoren, die selbst aus diesem berechnet werden, stehen nicht zur Wahl – sie ergäben einen Kreis."
    }

    fn mix_invalid_why(&self) -> &'static str {
        "Liefert einer der Sensoren keinen Wert, ist der ganze Mix ungültig – ein Maximum sinkt nicht still ab, weil ein Eingang schweigt."
    }

    fn name_needed(&self) -> &'static str {
        "Ohne Namen lehnt der Dienst den Sensor beim Übernehmen ab."
    }

    fn sensors_hardware(&self) -> &'static str {
        "Hardware"
    }

    fn sensor_inputs(&self) -> &'static str {
        "Eingangssensoren"
    }

    fn sensor_too_few(&self) -> &'static str {
        "Ein Mix braucht mindestens zwei Sensoren – mit weniger lehnt der Dienst ihn beim Übernehmen ab."
    }

    fn shift(&self) -> &'static str {
        "Verschiebung"
    }

    fn shift_factor(&self) -> &'static str {
        "Faktor"
    }

    fn shift_degrees(&self) -> &'static str {
        if self.locale.unit == Unit::Fahrenheit {
            "Grad Fahrenheit"
        } else {
            "Kelvin"
        }
    }

    fn subtract_order(&self) -> &'static str {
        "Bei „Differenz“ zählt die Reihenfolge: der erste Sensor minus alle übrigen."
    }

    fn unused(&self) -> &'static str {
        "Noch von keiner Kurve und keinem anderen Sensor verwendet."
    }

    fn used_by(&self) -> &'static str {
        "Verwendet von"
    }

    fn time_window(&self) -> &'static str {
        "Zeitfenster"
    }

    fn shift_why(&self, offset: hwcockpit_config::SensorOffset) -> String {
        match offset {
            hwcockpit_config::SensorOffset::Proportional { .. } => {
                "Der Messwert wird mit dem Faktor malgenommen: 1,1 sind zehn Prozent mehr. Erlaubt ist über 0 bis 10.".to_owned()
            }
            hwcockpit_config::SensorOffset::Absolute { celsius } => {
                let most = self.locale.temperature_delta(50.0, Places::to(0));
                if celsius == 0.0 {
                    format!(
                        "Mit {} folgt der Sensor seinem Eingang unverändert. Erlaubt sind bis zu {most} in jede Richtung.",
                        self.locale.temperature_delta(0.0, Places::to(0))
                    )
                } else {
                    format!(
                        "Der Wert wird aufgeschlagen, negative Werte ziehen ab. Erlaubt sind bis zu {most} in jede Richtung."
                    )
                }
            }
        }
    }

    fn still_used(&self, users: &[&str]) -> String {
        format!(
            "Wird noch verwendet von {}. Dort zuerst einen anderen Sensor wählen, dann lässt er sich löschen.",
            listed(users)
        )
    }

    fn window_why(&self, seconds: f64) -> String {
        format!(
            "Gemittelt wird über die gültigen Werte der letzten {} s, nach dem Start über das, was schon da ist. Liefert der Sensor keinen Wert, ist auch das Mittel ungültig.",
            shared::decimal(&self.locale, seconds)
        )
    }

    fn with_reading(&self, name: &str, value: f64) -> String {
        format!(
            "{name} · {} {}",
            shared::reading(&self.locale, Some(value), "temperature"),
            shared::unit(&self.locale, "temperature", Some(value))
        )
    }

    fn curve_named(&self, name: &str) -> String {
        format!("Kurve „{name}“")
    }

    fn sensor_named(&self, name: &str) -> String {
        format!("Sensor „{name}“")
    }

    fn computed_here_why(&self) -> &'static str {
        "Dieser eigene Sensor ist noch nicht übernommen. Bis dahin rechnet das Fenster ihn aus seinen Eingängen aus – als Vorschau; der Dienst rechnet ihn, sobald er mit übernommen ist."
    }

    fn computed_here_unaveraged(&self) -> &'static str {
        "Dieser eigene Sensor ist noch nicht übernommen. Bis dahin rechnet das Fenster ihn aus seinen Eingängen aus – als Vorschau. Für das gleitende Mittel hält das Fenster keinen Verlauf des Eingangs, gezeigt ist deshalb dessen aktueller Wert ohne Mittelung."
    }

    fn released_now(&self) -> &'static str {
        "Ans BIOS übergeben"
    }

    fn released_now_why(&self) -> &'static str {
        "Jeder Ausgang liegt beim BIOS. Keine Kurve wirkt, auch keine Kalibrierung. Das gilt, bis du die Regelung wieder aufnimmst – oder bis der Dienst neu startet; dann regelt HardwareCockpit von selbst wieder."
    }

    fn release_all_why(&self) -> &'static str {
        "Gibt jeden Ausgang ans BIOS zurück. HardwareCockpit misst weiter und regelt nichts, bis du die Regelung wieder aufnimmst."
    }

    fn foreign_write(&self) -> &'static str {
        "Von einem anderen Programm übernommen"
    }

    fn foreign_write_reclaim(&self) -> &'static str {
        "Wieder übernehmen"
    }

    fn foreign_write_why(&self) -> String {
        foreign_write_why("BIOS")
    }

    fn foreign_unreturned_why(&self, foreign: usize, left: usize) -> String {
        if left >= foreign {
            return foreign_unreturned_why("BIOS");
        }
        let those = if left == 1 {
            "einer davon ließ sich nicht zurückgeben, den steuert das andere Programm allein"
                .to_owned()
        } else {
            format!(
                "{left} davon ließen sich nicht zurückgeben, die steuert das andere Programm allein"
            )
        };
        format!(
            "Ein anderes Programm schreibt auf diese Ausgänge. HardwareCockpit hat sie ans BIOS zurückgegeben, wo das ging, und regelt keinen von ihnen mehr – {those}. Die Notfallregel greift für keinen von ihnen."
        )
    }

    fn needs_operate_reclaim(&self) -> &'static str {
        "Zum Übernehmen fehlt das Recht „Bedienen“. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an."
    }

    fn foreign_write_reclaim_all(&self, count: usize) -> String {
        format!("Alle {count} wieder übernehmen")
    }

    fn consent_give(&self) -> &'static str {
        "Übernehmen"
    }

    fn consent_given_why(&self) -> &'static str {
        "Seine Ausgänge werden erst kalibriert und dann geregelt; „Schreiben nachweisen“ hebt die Marke „Chip ungeprüft“ auf diesem Rechner auf."
    }

    fn consent_question(&self) -> &'static str {
        "Dieser Chip wird über seinen Embedded Controller angesteuert und ist auf keinem Gerät geprüft. Übernehmen?"
    }

    fn needs_operate_consent(&self) -> &'static str {
        "Zum Übernehmen fehlt das Recht „Bedienen“. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an."
    }

    fn consent_chip(&self, model: &str) -> String {
        format!("Chip {model}")
    }

    /// Said under the question for a session without the right to manage
    /// (ADR-0262), in the words the hints of ADR-0263 have.
    fn needs_manage_consent(&self) -> &'static str {
        "Zuzustimmen braucht das Recht „Verwalten“: Windows fragt dafür einmal nach Administratorrechten."
    }

    fn consent_elevated_refusal(&self, code: &str) -> String {
        match code {
            "declined" => format!("{ELEVATION_DECLINED} Der Chip wartet weiter auf die Zustimmung."),
            "unauthorized" => "Auch mit Administratorrechten hat der Dienst die Zustimmung nicht angenommen – der Chip wartet weiter darauf.".to_owned(),
            "elevated_failed" | "invalid_params" => "Die Zustimmung ist auch mit Administratorrechten gescheitert. Den Grund nennt „hwcockpit consent“ in einer Eingabeaufforderung, die als Administrator läuft.".to_owned(),
            "timeout" => "Die Kommandozeile ist nicht rechtzeitig fertig geworden. Ob die Zustimmung gilt, zeigt diese Seite, sobald der Dienst es meldet.".to_owned(),
            _ => elevated_refusal(code, "hwcockpit consent", "die Zustimmung", self.consent_refusal(code)),
        }
    }

    fn consent_output(&self, name: &str) -> String {
        format!("Ausgang {name}")
    }

    /// The question as decided on 2026-11-18 (ADR-0252), the
    /// bracket the reason.
    fn output_consent_question(&self, pump: bool) -> String {
        format!(
            "Dieser Chip ist auf keinem Gerät geprüft, und dieser Ausgang lässt sich vorher nicht prüfen ({}). Übernehmen?",
            if pump { "Pumpe" } else { "kein Drehzahlsignal" }
        )
    }

    fn output_consent_given_why(&self) -> &'static str {
        "Danach folgt der Ausgang dem Profil; „Schreiben nachweisen“ an einem Lüfterausgang mit Drehzahlsignal prüft den Chip auf diesem Rechner."
    }

    fn output_consent_refusal(&self, code: &str) -> String {
        match code {
            "not_found" => "Diesen Ausgang kennt der Dienst nicht (mehr), oder er wartet nicht auf eine Zustimmung.".to_owned(),
            "not_stored" => "Die Zustimmung ließ sich nicht speichern. Der Ausgang wartet weiter darauf.".to_owned(),
            other => self.consent_refusal(other),
        }
    }

    fn output_consent_elevated_refusal(&self, code: &str) -> String {
        match code {
            "declined" => format!("{ELEVATION_DECLINED} Der Ausgang wartet weiter auf die Zustimmung."),
            "unauthorized" => "Auch mit Administratorrechten hat der Dienst die Zustimmung nicht angenommen – der Ausgang wartet weiter darauf.".to_owned(),
            other => self.consent_elevated_refusal(other),
        }
    }

    fn consent_refusal(&self, code: &str) -> String {
        match code {
            "unauthorized" => self.needs_operate_consent().to_owned(),
            "needs_manage" => self.needs_manage_consent().to_owned(),
            "not_found" => "Diesen Chip kennt der Dienst nicht (mehr), oder er fragt bei ihm nicht nach einer Zustimmung.".to_owned(),
            "not_stored" => "Die Zustimmung ließ sich nicht speichern. Der Chip wartet weiter darauf.".to_owned(),
            "unreachable" => "Der Dienst läuft nicht oder ist nicht erreichbar. Starte den Dienst unter Windows-Dienste › HardwareCockpit; danach verbindet sich das Fenster von selbst wieder.".to_owned(),
            "timeout" => "Der Dienst hat nicht geantwortet.".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn flow(&self) -> &'static str {
        "Signalweg"
    }

    fn flow_lines(&self) -> &'static str {
        "Durchgezogen ist, was gerade wirkt: Der Ausgang folgt dieser Kurve jetzt. Gestrichelt ist, was gespeichert ist und gerade nicht wirkt – beim BIOS, oder weil gerade der Notfall, ein ausgefallener Sensor, ein anderes Programm oder eine Messung den Ausgang hält."
    }

    fn lane_sensors(&self) -> &'static str {
        "Sensoren"
    }

    fn lane_sensors_what(&self) -> &'static str {
        "was gemessen wird"
    }

    fn lane_curves(&self) -> &'static str {
        "Kurven"
    }

    fn lane_curves_what(&self) -> &'static str {
        "was daraus folgt"
    }

    fn lane_controls(&self) -> &'static str {
        "Ausgänge"
    }

    fn lane_controls_what(&self) -> &'static str {
        "was sich dreht"
    }

    fn curve_unused(&self) -> &'static str {
        "folgt kein Ausgang"
    }

    fn no_curves_yet(&self) -> &'static str {
        "Noch keine Kurve. Eine Kurve entsteht im Kurveneditor und kann danach hier einem Ausgang gegeben werden."
    }

    fn output_read_only(&self) -> &'static str {
        "Dieser Dienst liest den Ausgang nur; das Setzen ist in diesem Stand nicht freigegeben."
    }

    fn curves_unused(&self, count: usize) -> String {
        if count == 1 {
            "1 Kurve ohne Ausgang".to_owned()
        } else {
            format!("{count} Kurven ohne Ausgang")
        }
    }

    fn flow_now(&self, said: &str) -> String {
        format!("jetzt: {said}")
    }

    fn profile_assigned_said(&self, taken: usize, all: usize) -> String {
        format!(
            "{taken} von {all} {} zugeordnet",
            if all == 1 { "Ausgang" } else { "Ausgängen" }
        )
    }

    fn control_rows(&self) -> &'static str {
        "Ausgänge"
    }

    fn control_output(&self) -> &'static str {
        "Ausgang"
    }

    fn control_mode(&self) -> &'static str {
        "Betriebsart"
    }

    fn control_hour(&self) -> &'static str {
        "Letzte Stunde"
    }

    fn control_no_hour(&self) -> &'static str {
        "kein Verlauf"
    }

    fn control_no_hour_why(&self) -> &'static str {
        "Für diesen Ausgang zeichnet HardwareCockpit keinen Verlauf auf: Seine Ansteuerung meldet er nicht als Messwert, und ein Drehzahlsensor ist nicht gekoppelt."
    }

    fn mode_curve(&self) -> &'static str {
        "Kurve"
    }

    fn mode_manual(&self) -> &'static str {
        "Manuell"
    }

    fn calibrate_first(&self) -> &'static str {
        "Erst kalibrieren"
    }

    fn calibrate_first_why(&self) -> &'static str {
        "Bis eine Kalibrierung gezeigt hat, dass der Lüfter dem Ausgang folgt, behält das Mainboard ihn."
    }

    fn consent_waiting(&self) -> &'static str {
        "Wartet auf Zustimmung"
    }

    fn consent_waiting_why(&self) -> &'static str {
        "Dieser Chip wird über seinen Embedded Controller angesteuert und ist auf keinem Gerät geprüft. Bis jemand der Übernahme zustimmt, behält das Mainboard ihn."
    }

    fn output_consent_waiting_why(&self, pump: bool) -> String {
        format!(
            "Dieser Chip ist auf keinem Gerät geprüft, und dieser Ausgang lässt sich vorher nicht prüfen ({}). Bis jemand der Übernahme zustimmt oder „Schreiben nachweisen“ an einem Lüfterausgang des Chips bestanden ist, behält das Mainboard ihn.",
            if pump { "Pumpe" } else { "kein Drehzahlsignal" }
        )
    }

    fn prove_first(&self) -> &'static str {
        "Erst nachweisen"
    }

    fn prove_first_why(&self) -> &'static str {
        "Dieses Gerät wird nach den Angaben einer Vorlage angesteuert und ist auf keinem Gerät geprüft. Bis „Schreiben nachweisen“ hier bestanden ist, regelt es diesen Ausgang selbst."
    }

    fn mode_itself(&self, control: &str) -> String {
        format!("{} regelt selbst", keeper_of(control))
    }

    fn reason_why(&self, code: &str, duty: Option<f64>, control: &str) -> Option<String> {
        let keeper = keeper_of(control);
        Some(match code {
            "curve" => "Der Wert kommt aus der hinterlegten Kurve.".to_owned(),
            "manual" => "Das Profil hält diesen Ausgang auf einem festen Wert – er folgt keiner Kurve.".to_owned(),
            "blind" if duty.is_none() => format!("Der Sensor, aus dem die Kurve rechnet, liefert keinen Wert. Bis er wieder liefert, gibt das Fehlerverhalten den Ausgang ans {keeper} zurück; das {keeper} regelt ihn selbst."),
            // A pump, and an output without an automatic of its own where
            // no fixed duty is stored, at full (ADR-0019, ADR-0250).
            "blind" => "Der Sensor, aus dem die Kurve rechnet, liefert keinen Wert. Bis er wieder liefert, hält der Ausgang den festen Wert seines Fehlerverhaltens – eine Pumpe und ein Ausgang ohne eigene Regelung 100 %.".to_owned(),
            // A reading outside what any sensor of its kind gives (ADR-0206):
            // a temperature input with no thermistor on it, which reads
            // 127 °C.
            "implausible" if duty.is_none() => format!("Der Sensor, aus dem die Kurve rechnet, meldet einen Wert, den kein Sensor seiner Art liefern kann. Bis er wieder Glaubhaftes meldet, gibt das Fehlerverhalten den Ausgang ans {keeper} zurück; das {keeper} regelt ihn selbst."),
            "implausible" => "Der Sensor, aus dem die Kurve rechnet, meldet einen Wert, den kein Sensor seiner Art liefern kann. Bis er wieder Glaubhaftes meldet, hält der Ausgang den festen Wert seines Fehlerverhaltens – eine Pumpe und ein Ausgang ohne eigene Regelung 100 %.".to_owned(),
            "hardware" => format!("Kein Profil regelt diesen Ausgang; das {keeper} regelt ihn selbst."),
            // Without a duty where the rule handed the output back to its
            // device's own automatic instead of putting it to 100 % (ADR-0041;
            // ADR-0175): there is no value the emergency sets.
            "emergency" if duty.is_none() => format!("Eine Temperaturgrenze ist überschritten – die Notfallregel gibt diesen Ausgang ans {keeper} zurück; das {keeper} regelt ihn selbst, bis der Notfall vorbei ist."),
            "emergency" => "Eine Temperaturgrenze ist überschritten – nicht die Kurve bestimmt diesen Wert, sondern der Notfall.".to_owned(),
            "calibration" => "Der Lüfter wird gerade kalibriert. Seine Kurve übernimmt wieder, sobald die Messung endet.".to_owned(),
            // While a proof run drives the output (ADR-0173): only an
            // output its board had before is proved, so it goes back to the
            // board, and not to a curve.
            "proof" => "Ein Nachweis fährt diesen Ausgang gerade, um zu zeigen, dass sein Chip richtig angesteuert wird. Danach hat ihn wieder das Mainboard.".to_owned(),
            "foreign" => foreign_write_why(keeper),
            // ADR-0272: its first sentence is the one the trouble card shows,
            // so it says what sets it apart.
            "foreign_unreturned" => foreign_unreturned_why(keeper),
            // ADR-0223.
            "undriveable" if duty.is_some() => "Die Schreibzugriffe auf diesen Ausgang schlugen länger fehl, als der Wächter wartet, und ihn zurückzugeben ging auch nicht – er läuft deshalb mit voller Drehzahl. HardwareCockpit regelt ihn erst wieder, wenn er zurückgeholt wird.".to_owned(),
            "undriveable" => format!("Die Schreibzugriffe auf diesen Ausgang schlugen länger fehl, als der Wächter wartet. HardwareCockpit hat ihn ans {keeper} zurückgegeben und regelt ihn erst wieder, wenn er zurückgeholt wird."),
            // Found on 2026-11-20: its first sentence is the one the
            // trouble card shows, so it says what sets it apart.
            "undriveable_unreached" => format!("HardwareCockpit hat diesen Ausgang aufgegeben, und weder ist seine Rückgabe ans {keeper} bestätigt, noch läuft er mit voller Drehzahl – er steht bei dem, was er zuletzt bekam. Die Schreibzugriffe auf ihn schlugen länger fehl, als der Wächter wartet; HardwareCockpit bittet bei jedem Durchlauf erneut um die Rückgabe und regelt ihn erst wieder, wenn er zurückgeholt wird."),
            // ADR-0223.
            "source_lost" if duty.is_some() => "Die Notfallregel hat seit 30 Sekunden keinen Messwert. Dieser Ausgang hat keine eigene Regelung, an die HardwareCockpit ihn zurückgeben könnte, und läuft deshalb mit voller Drehzahl, bis der Messwert 30 Sekunden lang wieder da ist.".to_owned(),
            "source_lost" => format!("Die Notfallregel hat seit 30 Sekunden keinen Messwert. Deshalb hat HardwareCockpit diesen Ausgang ans {keeper} zurückgegeben; die Kurve übernimmt wieder, wenn der Messwert 30 Sekunden lang wieder da ist."),
            // ADR-0223.
            "all_full" => "Der gespeicherte Hardwarezustand ist unlesbar, und auf Wunsch laufen alle Lüfter mit 100 % – ohne gespeicherten Zustand, bis zum Neustart des Rechners.".to_owned(),
            // ADR-0255: until the alarm clears, five seconds of turning;
            // an output with an automatic of its own back with it, as in an
            // emergency (ADR-0041).
            "stall_full" if duty.is_none() => format!("Ein Ausgang mit der Rolle Pumpe oder CPU steht still, obwohl er angesteuert wird. Wie im Notfall gibt HardwareCockpit diesen Ausgang so lange ans {keeper} zurück; das {keeper} regelt ihn selbst, bis der stehende wieder fünf Sekunden lang dreht."),
            "stall_full" => "Ein Ausgang mit der Rolle Pumpe oder CPU steht still, obwohl er angesteuert wird. Damit die übrigen Lüfter die Wärme abführen, laufen alle geregelten Ausgänge mit voller Drehzahl, bis er wieder fünf Sekunden lang dreht – der stehende eingeschlossen.".to_owned(),
            _ => return None,
        })
    }

    fn control_identity(&self) -> &'static str {
        "Name und Rolle"
    }

    fn control_identity_save(&self) -> &'static str {
        "Speichern"
    }

    fn control_name_empty(&self) -> &'static str {
        "Leer lassen, und der Ausgang heißt wieder so, wie die Hardware ihn nennt."
    }

    fn needs_operate_identity(&self) -> &'static str {
        "Zum Umbenennen fehlt das Recht „Bedienen“. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an."
    }

    fn role_label(&self) -> &'static str {
        "Rolle"
    }

    fn role_none(&self) -> &'static str {
        "keine Rolle"
    }

    fn role_pump_in_setup(&self) -> &'static str {
        "Die Rolle „Pumpe“ vergibt die Einrichtung: Sie schaltet den Pumpenschutz ein – nie Stillstand, ohne Messwert 100 %, von Hand nie unter dem Mindestwert der Pumpe oder 60 % – und fragt dafür nach dem Mindestwert aus dem Datenblatt."
    }

    fn role_pump_kept(&self) -> &'static str {
        "Die Rolle „Pumpe“ nimmt nur die Einrichtung zurück: Ohne sie fällt der Pumpenschutz weg, und der Ausgang darf stillstehen."
    }

    /// Said under the role where the role "CPU" is taken off an output
    /// nobody allowed or forbade to stand still: it is stored as "may not",
    /// and the fan keeps turning (ADR-0271).
    fn role_cpu_keeps_turning(&self) -> &'static str {
        "Ohne die Rolle „CPU“ dreht der Lüfter weiter wie bisher – bis unter „Profile & Kurven“ „Darf stillstehen (0 %)“ für ihn angehakt ist."
    }

    fn control_no_duty_hour(&self) -> &'static str {
        "Für diesen Ausgang zeichnet HardwareCockpit keinen Verlauf der Ansteuerung auf – nur die Ausgänge des Mainboards melden sie als Messwert."
    }

    fn control_no_tacho(&self) -> &'static str {
        "Kein Drehzahlsensor gekoppelt – wie schnell dieser Lüfter dreht, misst HardwareCockpit nicht."
    }

    fn control_set(&self) -> &'static str {
        "Bedienen"
    }

    fn assign_on_curves(&self) -> &'static str {
        "Zuordnen auf „Profile & Kurven“"
    }

    fn control_all(&self) -> &'static str {
        "Alles dazu"
    }

    fn control_curve(&self) -> &'static str {
        "Kurve"
    }

    fn control_asks(&self) -> &'static str {
        "Kurve verlangt"
    }

    fn control_asks_elsewhere(&self) -> &'static str {
        "Der Dienst rechnet diesen Wert – die Oberfläche löst Kombinations- und Folgekurven nicht selbst auf."
    }

    fn control_role(&self) -> &'static str {
        "Rolle"
    }

    fn standing_allowed(&self) -> &'static str {
        "erlaubt"
    }

    fn standing_blocked(&self) -> &'static str {
        "nicht erlaubt"
    }

    fn control_floor(&self, percent: f64, measured: bool) -> String {
        let percent = shared::decimal(&self.locale, percent);
        if measured {
            format!(
                "Unter {percent} % läuft dieser Lüfter nicht an – so hat es die Kalibrierung gemessen."
            )
        } else {
            format!("Unter {percent} % regelt die Hardware dieses Ausgangs nicht.")
        }
    }

    fn follows_in_running(&self, profile: Option<&str>) -> (String, String) {
        (
            "folgt Kurve „".to_owned(),
            profile.map_or_else(
                || "“".to_owned(),
                |profile| format!("“ im laufenden Profil „{profile}“"),
            ),
        )
    }

    fn fixed_in_running(&self, percent: f64, profile: Option<&str>) -> String {
        match profile {
            None => self.control_fixed(percent),
            Some(profile) => format!(
                "{} im laufenden Profil „{profile}“",
                self.control_fixed(percent)
            ),
        }
    }

    fn board_in_running(&self, control: &str, profile: Option<&str>) -> String {
        let keeper = keeper_of(control);
        match profile {
            None => format!("{keeper} – es läuft kein Profil"),
            Some(profile) => format!(
                "{keeper} – im laufenden Profil „{profile}“ folgt dieser Ausgang keiner Kurve"
            ),
        }
    }

    fn card_port_why(&self, lowest: f64) -> String {
        format!(
            "Keine Kalibrierung nötig – die Karte regelt ihren Lüfter selbst, Untergrenze {} %.",
            shared::decimal(&self.locale, lowest)
        )
    }

    fn identify(&self) -> &'static str {
        "Erkennen"
    }

    fn identify_stop(&self) -> &'static str {
        "Erkennung abbrechen"
    }

    fn identify_why(&self) -> &'static str {
        "Fährt den Lüfter rund 16 Sekunden lang erst auf 100 %, dann ein Stück herunter, und schaut, welcher Drehzahlsensor folgt. Gespeichert wird nichts."
    }

    fn identified_none(&self) -> &'static str {
        "Kein Drehzahlsensor ist gefolgt. Hängt an diesem Anschluss ein Lüfter mit Drehzahlsignal? Einer ohne Tacholeitung sieht von hier aus wie ein leerer Anschluss."
    }

    fn needs_operate_identify(&self) -> &'static str {
        "Zum Erkennen fehlt das Recht „Bedienen“. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an."
    }

    fn calibrate(&self) -> &'static str {
        "Kalibrieren"
    }

    fn calibrated(&self) -> &'static str {
        "kalibriert"
    }

    fn calibration_running(&self) -> &'static str {
        "Kalibrierung läuft"
    }

    fn watch(&self) -> &'static str {
        "Ansehen"
    }

    fn proof_running(&self) -> &'static str {
        "Nachweis läuft"
    }

    fn needs_operate(&self) -> &'static str {
        "Zum Kalibrieren fehlt das Recht „Bedienen“. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an."
    }

    fn another_running(&self) -> &'static str {
        "Es läuft bereits eine Kalibrierung oder Erkennung. Es wird immer nur ein Lüfter angesteuert."
    }

    fn consent_first(&self) -> &'static str {
        "Erst muss jemand der Übernahme dieses Chips zustimmen – die Frage steht über den Ausgängen."
    }

    fn pump_not_measured(&self) -> &'static str {
        "Eine Pumpe wird nicht kalibriert: Die Messung fährt bis zum Stillstand herunter, und eine Pumpe darf nicht stehen."
    }

    fn proof_holds_bench(&self) -> &'static str {
        "Gerade läuft ein Nachweis. Es wird immer nur ein Lüfter angesteuert."
    }

    fn unproven_why(&self) -> &'static str {
        "Dieses Gerät ist auf diesem Rechner noch nicht nachgewiesen. Bis „Schreiben nachweisen“ bestanden ist, schreibt HardwareCockpit nur für diesen Nachweis darauf."
    }

    fn identifying_at(&self, duty: Option<f64>) -> String {
        duty.map_or_else(
            || "Erkennt …".to_owned(),
            |duty| format!("Erkennt – läuft auf {duty:.0} %"),
        )
    }

    fn identified_one(&self, sensor: &str, high: f64, low: f64) -> String {
        format!(
            "Erkannt: {sensor} ({} → {} rpm). Ist jetzt ausgewählt.",
            high.round(),
            low.round()
        )
    }

    fn identified_several(&self, sensors: &[String]) -> String {
        format!(
            "Mehrere Drehzahlsensoren sind gefolgt – vermutlich ein Y-Kabel: {}. Ausgewählt ist der deutlichste.",
            sensors.join(", ")
        )
    }

    fn identify_problem(&self, code: Option<&str>) -> String {
        match code {
            None => "Die Erkennung wurde ohne Ergebnis beendet.".to_owned(),
            Some(code) => self.calibration_problem(Some(code)),
        }
    }

    fn identify_refusal(&self, code: &str, data: Option<&serde_json::Value>) -> String {
        if code == "busy" {
            return self.another_running().to_owned();
        }
        if code == "unsupported"
            && data
                .and_then(|data| data.get("reason"))
                .and_then(serde_json::Value::as_str)
                == Some("no_speed_sensor")
        {
            return "Diese Maschine meldet keinen Drehzahlsensor – es gibt nichts, was folgen könnte.".to_owned();
        }
        self.calibration_refusal(code, data)
    }

    fn calibration_problem(&self, code: Option<&str>) -> String {
        match code {
            Some("cancelled") => "Abgebrochen.".to_owned(),
            Some("lease_expired") => "Das Fenster hat sich länger als 10 s nicht beim Dienst gemeldet.".to_owned(),
            Some("disconnected") => "Die Verbindung zum Dienst ist abgerissen.".to_owned(),
            Some("no_speed_reading") => "Der Drehzahlsensor liefert keinen Wert – ohne ihn lässt sich nichts messen.".to_owned(),
            Some("never_turned") => "Der Lüfter hat sich auch bei 100 % nicht gedreht. Ist der richtige Drehzahlsensor gewählt?".to_owned(),
            Some("emergency") => "Die Notfallregel hat eingegriffen – an einer Maschine an ihrer Grenze wird nicht kalibriert.".to_owned(),
            // The rule's sources gone for its grace time, and every output
            // handed back (ADR-0223).
            Some("source_lost") => "Die Notfallregel hat seit 30 Sekunden keinen Messwert – ohne sie als Schutz wird nicht gemessen.".to_owned(),
            // Every output at full for a standing pump or processor fan
            // (ADR-0255; decided on 2026-11-20).
            Some("stall_full") => "Ein Ausgang mit der Rolle Pumpe oder CPU steht still, obwohl er angesteuert wird – solange alle Lüfter dafür mit voller Drehzahl laufen, wird nicht gemessen.".to_owned(),
            Some("out_of_budget") => "Die Messung hat zu lange gedauert.".to_owned(),
            Some("does_not_follow") => "Die Drehzahl ist dem Ausgang nicht gefolgt – bei 100 % kaum schneller als ganz unten. Der Ausgang treibt diesen Lüfter offenbar nicht, und HardwareCockpit regelt ihn nicht.".to_owned(),
            Some("write_failed") => "Auf den Ausgang ließ sich nicht schreiben.".to_owned(),
            Some("not_stored") => "Gemessen, aber das Ergebnis ließ sich nicht speichern.".to_owned(),
            Some("machine_woke") => "Der Rechner war zwischendurch im Ruhezustand.".to_owned(),
            Some("rescanned") => "Die Hardware wurde zwischendurch neu erkannt.".to_owned(),
            Some("stopping") => "Der Dienst wurde beendet.".to_owned(),
            Some("lost") => "Der Dienst hat die Messung aus den Augen verloren und beendet.".to_owned(),
            None => "Beendet ohne Ergebnis.".to_owned(),
            Some(other) => self.unknown_reason(other),
        }
    }

    fn calibration_refusal(&self, code: &str, data: Option<&serde_json::Value>) -> String {
        let field = |name: &str| {
            data.and_then(|data| data.get(name))
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        };
        match code {
            "busy" => field("calibrating").filter(|running| !running.is_empty()).map_or_else(
                || self.another_running().to_owned(),
                |running| format!("An {running} läuft gerade eine Kalibrierung oder Erkennung. Es wird immer nur ein Lüfter angesteuert."),
            ),
            "invalid_params" if field("missing").as_deref() == Some("tachometer") => {
                "Welcher Drehzahlsensor gehört zu diesem Lüfter? Ohne Angabe misst der Dienst nicht.".to_owned()
            }
            "invalid_params" => "Die Angaben passen nicht.".to_owned(),
            "not_found" => "Diesen Ausgang oder Drehzahlsensor kennt der Dienst nicht (mehr).".to_owned(),
            "unsupported" => match field("reason").as_deref() {
                Some("pump") => self.pump_not_measured().to_owned(),
                Some("pump_not_ruled_out") => "HardwareCockpit weiß nicht, was an diesem Anschluss hängt. Die Messung fährt den Ausgang bis zum Stillstand herunter – für eine Pumpe wäre das schädlich.".to_owned(),
                Some("emergency_unarmed") => "Ohne Notfallregel steuert HardwareCockpit keinen Lüfter an – die Temperatur des Prozessors ist nicht lesbar.".to_owned(),
                Some("unguarded") => "Ohne Wächter und Standby-Meldung steuert HardwareCockpit keinen Lüfter an – eine der beiden ist beim Start nicht angelaufen.".to_owned(),
                // No safe place for the state before the takeover (ADR-0221).
                Some("data_directory_unsafe") => "Ohne abgesicherten Datenordner steuert HardwareCockpit keinen Lüfter an – der Zustand vor der Übernahme ließe sich nicht sicher speichern.".to_owned(),
                // The saved hardware state could not be read (ADR-0223, C).
                Some("state_unreadable") => "Der gespeicherte Hardwarezustand ist unlesbar – in diesem Lauf steuert HardwareCockpit keinen Lüfter an.".to_owned(),
                // A chip behind an EC window nobody has agreed to take over
                // (ADR-0173).
                Some("no_consent") => "Der Chip dieses Ausgangs wird über seinen Embedded Controller angesteuert, und seiner Übernahme hat noch niemand zugestimmt.".to_owned(),
                // An output that waits for a consent of its own (ADR-0252;
                // decided on 2026-11-20).
                Some("uncheckable") => UNCHECKABLE_REFUSED.to_owned(),
                // An output of a USB device whose proof run has not passed
                // here (ADR-0182).
                Some("unproven") => self.unproven_why().to_owned(),
                // A graphics card's cooler (ADR-0188).
                Some("card") => "Den Lüfter einer Grafikkarte kalibriert und erkennt HardwareCockpit nicht: Die Karte regelt ihn selbst, hält ihn über ihrem eigenen Minimum und kann ihn nicht anhalten.".to_owned(),
                Some("released") => format!(
                    "Gerade ist alles beim BIOS („{}“). Erst „{}“, dann noch einmal.",
                    self.release_all(),
                    self.resume_all()
                ),
                _ => "Diesen Ausgang darf dieser Stand nur lesen, nicht ansteuern.".to_owned(),
            },
            "unauthorized" => self.needs_operate().to_owned(),
            "unreachable" => "Der Dienst läuft nicht oder ist nicht erreichbar. Starte den Dienst unter Windows-Dienste › HardwareCockpit; danach verbindet sich das Fenster von selbst wieder.".to_owned(),
            "timeout" => "Der Dienst hat nicht geantwortet.".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn calibrated_why(&self, start: f64, stop: f64, rpm_min: u32, rpm_max: u32) -> String {
        format!("Läuft an ab {start:.0} %, bleibt stehen bei {stop:.0} %, {rpm_min}–{rpm_max} rpm")
    }

    fn control_behaviour(&self) -> &'static str {
        "Verhalten"
    }

    fn control_rise(&self) -> &'static str {
        "Anstieg"
    }

    fn control_fall(&self) -> &'static str {
        "Abfall"
    }

    fn control_offset(&self) -> &'static str {
        "Offset"
    }

    fn control_minimum(&self) -> &'static str {
        "Minimum"
    }

    fn control_hold(&self) -> &'static str {
        "Haltezeit"
    }

    fn control_start(&self) -> &'static str {
        "Start"
    }

    fn control_stop(&self) -> &'static str {
        "Stopp"
    }

    fn needs_operate_behaviour(&self) -> &'static str {
        "Zum Ändern des Verhaltens fehlt das Recht „Bedienen“. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an."
    }

    fn ramp_off(&self) -> &'static str {
        "Aus"
    }

    fn ramp_limited(&self) -> &'static str {
        "Begrenzt"
    }

    fn ramp_in(&self) -> &'static str {
        "in"
    }

    fn offset_why(&self) -> &'static str {
        "Wird zu dem addiert, was die Kurve verlangt – negativ macht den Lüfter leiser, positiv lauter. Das Minimum gilt danach."
    }

    fn rule_seconds(&self) -> &'static str {
        "s"
    }

    fn start_stop_why(&self) -> &'static str {
        "Start: ab diesem Wert läuft der Lüfter aus dem Stand an. Stopp: darunter bleibt ein laufender Lüfter stehen. Beide trägt die Kalibrierung ein, und eine neue Messung ersetzt sie – von Hand eingestellt werden sie auf dieser Karte nicht."
    }

    fn not_measured(&self) -> &'static str {
        "nicht kalibriert"
    }

    fn not_taken_over(&self) -> &'static str {
        "gemessen, nicht übernommen"
    }

    fn measured_take(&self) -> &'static str {
        "Messwerte übernehmen"
    }

    fn ramp_span(&self, rise: bool) -> &'static str {
        if rise {
            "s von 0 auf 100 %"
        } else {
            "s von 100 auf 0 %"
        }
    }

    fn ramp_why(&self, rise: bool, seconds: Option<f64>, low: f64, high: f64) -> String {
        if seconds.is_none() {
            return if rise {
                "Ohne Grenze: Der Lüfter folgt der Kurve sofort nach oben.".to_owned()
            } else {
                "Ohne Grenze: Der Lüfter folgt der Kurve sofort nach unten.".to_owned()
            };
        }
        let range = format!("Möglich sind {low} bis {high} s.");
        if rise {
            format!(
                "Ein kurzer Lastsprung wird abgefedert. Die Notfallregel geht daran vorbei auf 100 %. {range}"
            )
        } else {
            format!(
                "Nach einer Lastspitze dreht der Lüfter langsam herunter statt auf und ab. {range}"
            )
        }
    }

    fn minimum_why(&self, pump: bool, high: f64, cap: crate::outputs::MinimumCap) -> String {
        let own = if pump {
            "Bei einer Pumpe zugleich ihre Untergrenze von Hand. Nie 0 – eine Pumpe auf einer Kurve braucht ein Minimum."
        } else {
            "Darunter fährt HardwareCockpit diesen Lüfter nicht, solange er läuft."
        };
        let high = shared::decimal(&self.locale, high);
        match cap {
            crate::outputs::MinimumCap::Fallback => {
                format!(
                    "{own} Höchstens {high} %: so hoch steht das Fehlerverhalten ohne Messwert."
                )
            }
            crate::outputs::MinimumCap::Manual => {
                format!("{own} Höchstens {high} %: so hoch hält ein Profil die Pumpe von Hand.")
            }
            crate::outputs::MinimumCap::None => own.to_owned(),
        }
    }

    fn hold_default(&self, seconds: f64) -> String {
        format!("Vorgabe {} s", shared::decimal(&self.locale, seconds))
    }

    fn control_hold_why(&self, seconds: f64, high: f64) -> String {
        if seconds == 0.0 {
            return "Ohne Haltezeit: Der Lüfter hält an und läuft an, sobald die Kurve es verlangt – auf seiner Stoppschwelle im Sekundentakt.".to_owned();
        }
        format!(
            "So lange läuft ein angelaufener Lüfter mindestens, bevor er wieder anhält, und so lange steht ein angehaltener, bevor er wieder anläuft. Verlangt die Kurve {} % oder mehr, läuft ein angehaltener Lüfter sofort an. Die Notfallregel geht daran vorbei auf 100 %. Möglich sind 0 bis {} s.",
            shared::decimal(&self.locale, f64::from(hwcockpit_config::CLEAR_REQUEST)),
            shared::decimal(&self.locale, high)
        )
    }

    fn measured_duty(&self, percent: f64, measured: bool) -> String {
        format!(
            "{} % · {}",
            shared::decimal(&self.locale, percent),
            if measured {
                "aus der Kalibrierung"
            } else {
                "aus der Konfigurationsdatei"
            }
        )
    }

    fn measured_offer(&self, start: f64, stop: f64) -> String {
        format!(
            "Die Kalibrierung hat Start {} % und Stopp {} % gemessen. Die Regelung nutzt sie erst, wenn sie übernommen sind; ein Wert aus der Konfigurationsdatei wird dabei ersetzt.",
            shared::decimal(&self.locale, start),
            shared::decimal(&self.locale, stop)
        )
    }

    fn tuned_heading(&self, output: &str, change: &crate::outputs::Tuned) -> String {
        format!("{output}: {} – behalten?", self.tuned_what(change))
    }

    fn tuned_body(&self, change: &crate::outputs::Tuned) -> String {
        use crate::outputs::Tuned;
        let decimal = |value: f64| shared::decimal(&self.locale, value);
        let said = match *change {
            Tuned::Rise(None) => {
                "Der Lüfter folgt der Kurve ab sofort ohne Grenze nach oben.".to_owned()
            }
            Tuned::Rise(Some(seconds)) => format!(
                "Der Lüfter steigt ab sofort höchstens so schnell, dass er von 0 auf 100 % {} s braucht. Die Notfallregel geht daran vorbei.",
                decimal(seconds)
            ),
            Tuned::Fall(None) => {
                "Der Lüfter folgt der Kurve ab sofort ohne Grenze nach unten.".to_owned()
            }
            Tuned::Fall(Some(seconds)) => format!(
                "Der Lüfter fällt ab sofort höchstens so schnell, dass er von 100 auf 0 % {} s braucht.",
                decimal(seconds)
            ),
            Tuned::Offset(0.0) => "Der Lüfter folgt der Kurve ab sofort ohne Offset.".to_owned(),
            Tuned::Offset(percent) => format!(
                "Zu dem, was die Kurve verlangt, kommen ab sofort {}{} % hinzu.",
                if percent > 0.0 { "+" } else { "" },
                decimal(percent)
            ),
            Tuned::Minimum(0.0) => {
                "Der Lüfter hat ab sofort kein eigenes Minimum mehr – es gilt nur das der Hardware."
                    .to_owned()
            }
            Tuned::Minimum(percent) => format!(
                "Der Lüfter läuft ab sofort nicht unter {} %, solange er läuft.",
                decimal(percent)
            ),
            Tuned::Hold(seconds) => {
                let seconds = seconds.unwrap_or(f64::from(hwcockpit_config::CONTROL_HOLD_S));
                if seconds == 0.0 {
                    "Der Lüfter hält ab sofort an und läuft an, sobald die Kurve es verlangt."
                        .to_owned()
                } else {
                    format!(
                        "Der Lüfter läuft ab sofort mindestens {} s, bevor er wieder anhält, und steht so lange, bevor er wieder anläuft.",
                        decimal(seconds)
                    )
                }
            }
            Tuned::Measured { start, stop } => format!(
                "Ab sofort gelten die Messwerte der Kalibrierung: Aus dem Stand läuft der Lüfter mit mindestens {} % an, und wo er stehen darf, hält er unter {} % an, statt langsam weiterzulaufen.",
                decimal(start),
                decimal(stop)
            ),
        };
        format!("{said} {CONFIRM_WAITS}")
    }

    fn tuned_not_in_force(&self, released: bool) -> String {
        if released {
            "Gespeichert – wirkt, sobald die Regelung wieder aufgenommen ist.".to_owned()
        } else {
            "Gespeichert – wirkt, sobald HardwareCockpit diesen Ausgang regelt.".to_owned()
        }
    }

    fn tuned_said(&self, output: &str, change: &crate::outputs::Tuned) -> String {
        format!("{output}: {}", self.tuned_what(change))
    }

    fn resume_not_done(&self) -> &'static str {
        "Regelung nicht wieder aufgenommen."
    }

    fn resume_all_why_palette(&self) -> &'static str {
        "Ohne Rückfrage: Die Kurven des aktiven Profils wirken sofort wieder."
    }

    fn palette_busy(&self) -> &'static str {
        "belegt"
    }

    // --- The service's page -----------------------------------------------

    fn service_lede(&self) -> &'static str {
        "Ob er läuft, wie Windows ihn führt, was er regelt und was er mitschreibt."
    }

    /// Said once for the page, under its cards (ADR-0129): every control on
    /// it that changes the service is followed by Windows asking.
    fn elevation_why(&self) -> &'static str {
        "Starten, Beenden, Neustart, Starttyp, Protokollstufe und Ereignisprotokoll verlangen Administratorrechte: Windows fragt jedes Mal nach, bevor etwas geschieht."
    }

    fn service_standing(&self) -> &'static str {
        "So steht der Dienst"
    }

    fn service_runs(&self, since: Option<&str>) -> String {
        since.map_or_else(
            || "Der Dienst läuft.".to_owned(),
            |since| format!("Der Dienst läuft seit {since}."),
        )
    }

    fn service_holds(&self, code: Option<&str>) -> String {
        format!("Er regelt nicht: {}.", self.holding(code))
    }

    fn service_regulates(&self, held: usize, of: usize) -> String {
        format!(
            "Er {} {}.",
            self.regulating_of(held, of),
            if of == 1 { "Ausgang" } else { "Ausgängen" }
        )
    }

    fn service_facts_failed(&self) -> &'static str {
        "Was Windows über den Dienst weiß, ließ sich gerade nicht abfragen. Die Seite fragt weiter."
    }

    fn service_stopped(&self) -> &'static str {
        "Der Dienst läuft nicht."
    }

    fn service_bios(&self) -> &'static str {
        "Das BIOS steuert alle Lüfter – HardwareCockpit regelt und überwacht nicht."
    }

    fn service_start_disabled(&self) -> &'static str {
        "Starten lässt er sich von hier nicht: Sein Starttyp ist „Deaktiviert“, und einen deaktivierten Dienst startet Windows nicht. Stell den Starttyp unter „Betrieb“ wieder auf „Automatisch“ oder „Manuell“ – dann steht hier „Dienst starten“."
    }

    fn service_moving(&self) -> &'static str {
        "Der Dienst startet oder beendet sich gerade."
    }

    fn service_moving_why(&self) -> &'static str {
        "Was danach gilt, steht hier in wenigen Sekunden."
    }

    fn service_missing(&self) -> &'static str {
        "Unter Windows ist kein HardwareCockpit-Dienst eingerichtet, und diesem Fenster antwortet auch keiner."
    }

    fn service_console_missing(&self) -> &'static str {
        "Diesem Fenster antwortet ein HardwareCockpit-Dienst, der unter Windows nicht als Dienst eingerichtet ist."
    }

    fn service_console_stopped(&self) -> &'static str {
        "Diesem Fenster antwortet ein HardwareCockpit-Dienst – der unter Windows eingerichtete Dienst ist es nicht: Der läuft nicht."
    }

    fn service_console_why(&self) -> &'static str {
        "So ist es, wenn der Dienst von Hand in einer Konsole gestartet wurde. Messwerte und Regelung sind davon nicht berührt. Starten, Beenden und Neustart gelten dem Windows-Dienst und würden den, der hier antwortet, nicht erreichen – deshalb bietet diese Seite sie jetzt nicht an."
    }

    fn service_silent(&self) -> &'static str {
        "Der Dienst läuft, antwortet diesem Fenster aber nicht."
    }

    fn service_silent_why(&self) -> &'static str {
        "Windows meldet ihn als gestartet. Solange er läuft, regelt er weiter – dieses Fenster sieht nur nichts davon. Ein Neustart des Dienstes bringt die Verbindung meist zurück."
    }

    fn service_unseen(&self) -> &'static str {
        "Ob der Dienst läuft, kann dieses Fenster gerade nicht sehen: Er antwortet nicht, und Windows hat auf die Frage nach ihm nicht geantwortet."
    }

    fn service_asking(&self) -> &'static str {
        "Windows wird nach dem Dienst gefragt …"
    }

    fn service_restart_button(&self) -> &'static str {
        "Dienst neu starten …"
    }

    fn service_stop_button(&self) -> &'static str {
        "Dienst beenden …"
    }

    fn service_operation(&self) -> &'static str {
        "Betrieb"
    }

    fn start_type(&self) -> &'static str {
        "Starttyp"
    }

    fn start_type_hint(&self) -> &'static str {
        "Automatisch: Der Dienst startet mit Windows. Manuell: Er startet erst, wenn ihn jemand startet – etwa mit „Dienst starten“ in diesem Fenster. Deaktiviert: Er lässt sich nicht starten, bis der Starttyp wieder geändert ist."
    }

    fn start_type_fault(&self) -> &'static str {
        "Beendet sich der Dienst durch einen Fehler, startet Windows ihn von selbst neu. Beendet ihn ein Mensch, bleibt er aus – bis ihn jemand startet oder, bei „Automatisch“, bis Windows neu startet."
    }

    fn start_type_reinstall(&self) -> &'static str {
        "Eine erneute Installation von HardwareCockpit stellt den Starttyp wieder auf „Automatisch“."
    }

    fn start_type_no_service(&self) -> &'static str {
        "Unter Windows ist kein HardwareCockpit-Dienst eingerichtet – es gibt keinen Starttyp, der sich stellen ließe."
    }

    fn start_type_not_changed(&self) -> &'static str {
        "Starttyp nicht geändert."
    }

    fn start_type_name(&self, start_type: &str) -> String {
        match start_type {
            "automatic" => "Automatisch".to_owned(),
            "manual" => "Manuell".to_owned(),
            "disabled" => "Deaktiviert".to_owned(),
            "other" => "Anderer (von Windows gesetzt)".to_owned(),
            other => self.unknown_word(other),
        }
    }

    fn start_type_changed(&self, start_type: &str) -> String {
        format!(
            "Starttyp „{}“ gilt ab sofort.",
            self.start_type_name(start_type)
        )
    }

    fn start_type_refusal(&self, code: &str) -> String {
        elevated_refusal(
            code,
            "hwcockpit service start-type",
            "der Starttyp",
            self.unknown_reason(code),
        )
    }

    fn service_account(&self) -> &'static str {
        "Konto"
    }

    fn service_process(&self) -> &'static str {
        "Prozess"
    }

    fn service_pid(&self, pid: u32) -> String {
        format!("PID {pid}")
    }

    fn service_installed(&self) -> &'static str {
        "Installiert am"
    }

    fn service_installed_why(&self) -> &'static str {
        "Der Tag, an dem die Programmdatei auf diesen Rechner geschrieben wurde – bei einem installierten Programm der Tag der Installation. Wie alt der Build ist, sagt er nicht; das sagt der Commit darunter."
    }

    fn service_program(&self) -> &'static str {
        "Programm"
    }

    fn service_build(&self) -> &'static str {
        "Build"
    }

    fn service_build_unheard(&self) -> &'static str {
        "Noch unbekannt: Den Build nennt der Dienst selbst, und er hat diesem Fenster noch nicht geantwortet."
    }

    fn service_build_unsaid(&self) -> &'static str {
        "Der Dienst nennt seinen Build nicht – er stammt aus der Zeit, bevor er das konnte."
    }

    fn service_build_answers(&self) -> &'static str {
        "Der Build ist der des Dienstes, der diesem Fenster antwortet – nicht unbedingt der der Programmdatei oben."
    }

    fn build_named(&self, version: &str, commit: &str, day: Option<&str>) -> String {
        day.map_or_else(
            || format!("{version}, Commit {commit}"),
            |day| format!("{version}, Commit {commit} vom {day}"),
        )
    }

    fn build_compared(&self, compared: crate::builds::Compared, mine: &str) -> String {
        use crate::builds::{Compared, Why};
        match compared {
            Compared::Same => "Derselbe Build wie dieses Fenster.".to_owned(),
            Compared::Older => format!("Älter als dieses Fenster ({mine})."),
            Compared::Newer => format!("Neuer als dieses Fenster ({mine})."),
            Compared::Unknown(Why::Absent) => "Ob es der Build dieses Fensters ist, lässt sich nicht sagen: Einer von beiden nennt keinen.".to_owned(),
            Compared::Unknown(Why::Unnamed) => "Ob es der Build dieses Fensters ist, lässt sich nicht sagen: Einer von beiden wurde ohne Git-Arbeitsverzeichnis gebaut und kennt seinen Commit nicht.".to_owned(),
            Compared::Unknown(Why::Dirty) => format!("Ob es der Build dieses Fensters ist ({mine}), lässt sich nicht sagen: Einer von beiden wurde aus einem Arbeitsbaum mit ungesicherten Änderungen gebaut, und sein Commit benennt ihn nicht."),
            Compared::Unknown(Why::SameDay) => format!("Nicht der Build dieses Fensters ({mine}). Welcher der ältere ist, lässt sich nicht sagen: Beide Commits sind vom selben Tag."),
            Compared::Unknown(Why::Undated) => format!("Nicht der Build dieses Fensters ({mine}). Welcher der ältere ist, lässt sich nicht sagen: Einem der beiden fehlt der Tag seines Commits."),
        }
    }

    fn calendar_day(&self, unix_ms: u64) -> String {
        self.locale.moment(unix_ms, Moment::Date)
    }

    fn calendar_date(&self, year: u16, month: u16, day: u16) -> String {
        self.locale.moment_of(
            hwcockpit_platform::LocalMoment {
                year,
                month,
                day,
                hour: 0,
                minute: 0,
                second: 0,
            },
            Moment::Date,
        )
    }

    fn service_outputs(&self) -> &'static str {
        "Ausgänge"
    }

    fn service_outputs_held(&self, held: usize, of: usize) -> String {
        let rest = of.saturating_sub(held);
        if rest > 0 {
            format!("{held} von {of} geregelt, {rest} beim BIOS")
        } else {
            format!("{held} von {of} geregelt")
        }
    }

    fn service_no_outputs(&self, holding: Option<&str>) -> &'static str {
        if holding == Some("no_control") {
            "keine gemeldet"
        } else {
            "keine freigegeben"
        }
    }

    fn service_rule(&self, state: &str, handover: Option<&str>, emergency: bool) -> String {
        match state {
            "armed" => handover.map_or_else(
                || self.rule_armed().to_owned(),
                |handover| format!("{} – {handover}", self.rule_armed()),
            ),
            "active" if emergency => format!(
                "{} – alle geregelten Lüfter laufen auf 100 % oder sind zurück bei ihrem Gerät",
                self.rule_active()
            ),
            "active" => format!(
                "{} – {}, {}",
                self.rule_armed(),
                self.at_emergency_threshold(),
                self.rule_nothing_to_move()
            ),
            "source_lost" => "ohne Messwert – sie könnte gerade nicht greifen".to_owned(),
            "unarmed" => "nicht bereit – sie hat keine Quelle".to_owned(),
            "" => NOT_KNOWN.to_owned(),
            other => self.unknown_word(other),
        }
    }

    fn service_regulation_gone(&self) -> &'static str {
        "Was der Dienst regelt, sagt nur er selbst – und er antwortet diesem Fenster gerade nicht."
    }

    fn service_logging(&self) -> &'static str {
        "Logs"
    }

    fn log_level(&self) -> &'static str {
        "Protokollstufe"
    }

    fn log_level_default(&self) -> String {
        format!(
            "Standard: {}",
            self.log_level_name(hwcockpit_config::LogLevel::default())
        )
    }

    fn log_level_hint(&self) -> &'static str {
        "Je höher die Stufe, desto mehr schreibt der Dienst mit. „Ausführlich“ hält jeden Regelzyklus mit allen Messwerten fest – mehrere Zeilen je Sekunde, über 100 MB am Tag. Beide höheren Stufen sind für die Fehlersuche gedacht; danach wieder auf „Warnung“ stellen. Wer was geändert hat, steht auf jeder Stufe im Protokoll."
    }

    fn log_level_keeps_events(&self) -> &'static str {
        "Die Stufe entscheidet auch, was der Dienst für die Ereignisseite behält. Auf „Warnung“ fehlen dort die Info-Zeilen – darunter das Ende der Notfallregel und die Wiederaufnahme der Regelung. Ein Notfall, der vorbei ist, steht deshalb ohne Dauer da: „kein Ende im Puffer“. Auf „Info“ steht sie da."
    }

    fn log_level_overridden(&self) -> &'static str {
        "Für den Dienst ist die Umgebungsvariable HWCOCKPIT_LOG gesetzt. Sie entscheidet statt dieser Einstellung, bis sie entfernt ist."
    }

    fn log_level_not_changed(&self) -> &'static str {
        "Protokollstufe nicht geändert."
    }

    fn log_no_file(&self) -> &'static str {
        "Der Dienst schreibt zurzeit keine Protokolldatei: Er konnte seinen Datenordner nicht absichern – etwa, weil er ohne Administratorrechte gestartet wurde."
    }

    fn log_level_changed(&self, level: hwcockpit_config::LogLevel) -> String {
        format!(
            "Protokollstufe „{}“ gilt ab sofort.",
            self.log_level_name(level)
        )
    }

    fn log_level_refusal(&self, code: &str) -> String {
        elevated_refusal(
            code,
            "hwcockpit log-level",
            "die Stufe",
            self.unknown_reason(code),
        )
    }

    fn event_log(&self) -> &'static str {
        "Windows-Ereignisprotokoll"
    }

    fn event_log_default(&self) -> &'static str {
        "Standard: aus"
    }

    fn event_log_hint(&self) -> &'static str {
        "Schreibt die wenigen Ereignisse, die ein Administrator wissen muss, zusätzlich ins Windows-Ereignisprotokoll (Anwendung, Quelle HardwareCockpit) – etwa einen Dienst, der nicht startet, eine Notfallregel, die greift und wieder endet, eine gescheiterte Rückgabe, eine unlesbare Konfiguration oder einen Absturz im Dienst. Alles Übrige steht weiterhin nur in der Protokolldatei. Aus, solange niemand es einschaltet. Auch ausgeschaltet steht dort, was ein Administrator wiederfinden muss – etwa der Bericht zu einem Absturz, ein blockierter Hardwarezugang, ein zweiter Lauf des Dienstes."
    }

    fn event_log_not_changed(&self) -> &'static str {
        "Windows-Ereignisprotokoll nicht geändert."
    }

    fn event_log_name(&self, on: bool) -> &'static str {
        if on { "Ein" } else { "Aus" }
    }

    fn event_log_changed(&self, on: bool) -> &'static str {
        if on {
            "Das Windows-Ereignisprotokoll bekommt jetzt die wichtigen Ereignisse."
        } else {
            "Ins Windows-Ereignisprotokoll schreibt HardwareCockpit nichts mehr."
        }
    }

    fn event_log_refusal(&self, code: &str) -> String {
        elevated_refusal(
            code,
            "hwcockpit event-log",
            "die Einstellung",
            self.unknown_reason(code),
        )
    }

    fn default_suffix(&self) -> &'static str {
        " (Standard)"
    }

    fn apply_elevated(&self) -> &'static str {
        "Übernehmen"
    }

    fn setting_not_read(&self) -> &'static str {
        "Die gespeicherte Einstellung ist noch nicht gelesen. Was gilt, steht hier, sobald der Dienst geantwortet hat."
    }

    fn log_files_in(&self, directory: &str) -> String {
        format!("Protokolle liegen in {directory} und werden nach 7 Tagen gelöscht.")
    }

    fn service_recent(&self) -> &'static str {
        "Zuletzt"
    }

    fn service_recent_none(&self) -> &'static str {
        "Im Puffer des Dienstes steht nichts über ihn selbst. Auf der Protokollstufe „Warnung“ merkt er sich nur Warnungen und Fehler."
    }

    fn service_recent_offline(&self) -> &'static str {
        "Ohne Verbindung lässt sich die Liste nicht abfragen: Der Dienst hält sie im Arbeitsspeicher. Was er zuletzt geschrieben hat, steht in seiner Protokolldatei."
    }

    fn service_recent_shown(&self, shown: usize, of: usize) -> String {
        if shown < of {
            format!("die letzten {shown} von {of} im Puffer")
        } else {
            "aus dem Puffer des Dienstes".to_owned()
        }
    }

    // The log page (ADR-0094).

    fn log_buffer(&self) -> &'static str {
        "Ringpuffer"
    }

    /// Shown out of held, or simply held where the search and the filter
    /// leave everything: the honest count of what was searched.
    fn log_lines_of(&self, shown: usize, held: usize) -> String {
        let lines = if held == 1 { "Zeile" } else { "Zeilen" };
        if shown == held {
            format!("{held} {lines}")
        } else {
            format!("{shown} von {held} {lines}")
        }
    }

    /// What the service writes down at all, which decides what can ever be
    /// read.
    fn log_recording(&self) -> &'static str {
        "Aufzeichnungsstufe des Dienstes"
    }

    /// Changing it is not a view: it changes what the service writes, and
    /// the two lowest levels write a great deal.
    fn log_recording_why(&self) -> &'static str {
        "Entscheidet, was der Dienst überhaupt mitschreibt. „Debug“ und „Trace“ kosten Platte und Zeit und gehören nicht dauerhaft an."
    }

    fn log_search(&self) -> &'static str {
        "Suchen"
    }

    /// The service filters by level and by nothing else (ADR-0034), so this
    /// works on the lines already fetched; without the sentence the field
    /// would promise a history the buffer does not have.
    fn log_search_scope(&self) -> &'static str {
        "Durchsucht die geladenen Zeilen – Meldung, Felder und Ziel. Ältere Zeilen stehen nur in der Protokolldatei."
    }

    fn log_target(&self) -> &'static str {
        "Ziel"
    }

    fn log_target_all(&self) -> &'static str {
        "alle Ziele"
    }

    /// The one thing in this window that asks of its own accord, said
    /// plainly.
    fn log_follow_why(&self) -> &'static str {
        "Fragt den Dienst alle zwei Sekunden erneut, solange diese Seite offen ist. Aus, sobald sie verlassen wird."
    }

    /// The page's sentence names leaving the page; the strip's names closing
    /// it.
    fn log_strip_follow_why(&self) -> &'static str {
        "Fragt den Dienst alle zwei Sekunden erneut, solange diese Leiste offen ist. Ruht, sobald sie geschlossen wird."
    }

    fn log_copy(&self) -> &'static str {
        "Alle sichtbaren kopieren"
    }

    fn log_copy_line(&self) -> &'static str {
        "Zeile kopieren"
    }

    /// A sentence rather than an empty column: the column keeps its width
    /// before the first click as after it (ADR-0094, decision 2).
    fn log_pick(&self) -> &'static str {
        "Eine Zeile wählen, um sie ganz zu lesen."
    }

    fn log_none_match(&self) -> &'static str {
        "Keine der geladenen Zeilen passt dazu."
    }

    fn log_time(&self) -> &'static str {
        "Zeit"
    }

    fn log_level_column(&self) -> &'static str {
        "Stufe"
    }

    fn log_code(&self) -> &'static str {
        "Code"
    }

    fn log_message(&self) -> &'static str {
        "Meldung"
    }

    fn log_field_values(&self) -> &'static str {
        "Felder"
    }

    fn log_also_event(&self) -> &'static str {
        "Diese Zeile trägt einen Code – sie steht auch unter Ereignisse, dort auf Deutsch."
    }

    fn log_buffer_says(&self) -> &'static str {
        "Der Dienst hält die jüngsten Zeilen im Arbeitsspeicher; sie enden mit seinem Neustart. Was älter ist, steht in der Protokolldatei."
    }

    // The settings page.

    /// The page's cards are themes rather than devices
    /// (`docs/04-design/page-layout.md`, 1), and the sentence names them all
    /// so that nobody scrolls the page to find out which of them is here.
    fn settings_lede(&self) -> &'static str {
        "Wie das Fenster aussieht und ob HardwareCockpit mit Windows startet, was der Dienst mitschreibt, wie die Konfiguration gesichert wird, und was die Chips dieses Rechners wirklich melden."
    }

    /// Where the service's card went (ADR-0129): one quiet line where it
    /// stood, with the way there beside it.
    fn settings_service_moved(&self) -> &'static str {
        "Protokollstufe, Windows-Ereignisprotokoll und das Beenden des Dienstes stehen jetzt unter System › Dienst."
    }

    /// "Fenster" and no longer "Darstellung", which named the theme alone.
    fn appearance_section(&self) -> &'static str {
        "Fenster"
    }

    fn appearance_theme(&self) -> &'static str {
        "Thema"
    }

    /// "System" is named rather than left as an empty entry: a blank first
    /// item reads as a setting that has not been read.
    fn theme_name(&self, choice: &str) -> &'static str {
        match choice {
            "light" => "Hell",
            "dark" => "Dunkel",
            _ => "System",
        }
    }

    fn appearance_theme_why(&self) -> &'static str {
        "„System“ folgt der Einstellung von Windows und wechselt mit ihr, auch während das Fenster offen ist."
    }

    fn appearance_language(&self) -> &'static str {
        "Sprache"
    }

    /// A language by its own name, as a list of languages writes it in
    /// every language.
    fn language_name(&self, language: &str) -> String {
        match language {
            "de" => "Deutsch".to_owned(),
            "en" => "English".to_owned(),
            other => other.to_owned(),
        }
    }

    fn appearance_language_why(&self) -> &'static str {
        "Ohne eigene Wahl folgt das Fenster der Anzeigesprache von Windows. Eine Änderung gilt sofort."
    }

    fn appearance_unit(&self) -> &'static str {
        "Temperatur in"
    }

    /// The symbol, which says it in any language.
    fn temperature_unit_name(&self, unit: Unit) -> &'static str {
        unit.symbol()
    }

    fn appearance_unit_why(&self) -> &'static str {
        "Für Messwerte, Schwellen und Diagramme ebenso wie für Kurven und eigene Sensoren. Ein Wechsel ändert keine Kurve, nur wie sie angezeigt und eingegeben wird. Eine Änderung gilt sofort."
    }

    /// What else changes the zoom, and that it is kept.
    fn appearance_zoom_why(&self) -> &'static str {
        "Wie groß das Fenster alles zeichnet. Strg mit Plus, Minus oder dem Mausrad ändert es ebenso, Strg+0 setzt auf 100 % zurück. Der Zoom wird gespeichert und gilt beim nächsten Start wieder."
    }

    fn display_not_changed(&self) -> &'static str {
        "Einstellung nicht geändert."
    }

    fn display_not_changed_hint(&self) -> &'static str {
        "Sie ließ sich nicht speichern. Das Fenster bleibt, wie es ist."
    }

    /// Word for word the label of the tray menu: one setting, one name.
    fn autostart(&self) -> &'static str {
        "Mit Windows starten"
    }

    /// "an diesem Windows-Konto": the entry is the account's own; "ohne
    /// Fenster": the program registers itself with `--minimized`.
    fn autostart_hint(&self) -> &'static str {
        "Startet HardwareCockpit beim Anmelden an diesem Windows-Konto in den Infobereich, ohne Fenster. Derselbe Schalter steht im Menü des HardwareCockpit-Symbols neben der Uhr."
    }

    fn autostart_not_read(&self) -> &'static str {
        "Der Eintrag in der Windows-Registrierung ließ sich nicht lesen."
    }

    /// "Autostart-Apps": the list's name in the Task Manager and in
    /// Windows' settings, where it was switched off.
    fn autostart_switched_off(&self) -> &'static str {
        "Windows hat den Start in seinen Autostart-Apps ausgeschaltet. Setzt du das Häkchen, schaltet HardwareCockpit ihn dort wieder ein."
    }

    fn autostart_not_changed(&self) -> &'static str {
        "Start mit Windows nicht geändert."
    }

    fn autostart_problem(&self, code: &str) -> &'static str {
        match code {
            "write_failed" => {
                "Windows hat den Eintrag in der Registrierung nicht angenommen. Der Schalter zeigt, was dort jetzt steht."
            }
            _ => {
                "Der Eintrag ließ sich nicht ändern. Der Schalter zeigt, was in der Registrierung steht."
            }
        }
    }

    fn notify_section(&self) -> &'static str {
        "Benachrichtigungen"
    }

    /// Windows decides on top of these switches, and that is where somebody
    /// has to look when a notification does not show.
    fn notify_windows(&self) -> &'static str {
        "Ob Windows sie zeigt, entscheiden zusätzlich „Nicht stören“ und die Benachrichtigungen pro App in den Windows-Einstellungen."
    }

    /// Since ADR-0114 it covers the high-priority alarms as well.
    fn notify_emergency(&self) -> &'static str {
        "Bei einem Notfall oder einem dringenden Alarm"
    }

    /// "wenn die Notfallregel greift", the wording of 2026-10-12, read as
    /// the event list reads it (ADR-0139).
    fn notify_emergency_hint(&self) -> &'static str {
        "Meldet sich einmal, wenn die Notfallregel greift, mit dem auslösenden Sensor und seiner Temperatur – und einmal je dringendem Alarm, etwa wenn eine Pumpe oder der CPU-Lüfter stillsteht, mit dem Namen des Ausgangs. Auch bei geschlossenem Fenster."
    }

    fn notify_service_lost(&self) -> &'static str {
        "Wenn der Dienst nicht erreichbar ist"
    }

    /// Ten seconds, because a short restart is no occasion.
    fn notify_service_lost_hint(&self) -> &'static str {
        "Meldet sich, wenn die Verbindung zum Dienst länger als 10 Sekunden fehlt. Dann ist unbekannt, ob die Lüfter noch geregelt werden."
    }

    fn notify_not_read(&self) -> &'static str {
        "Die Einstellung ließ sich nicht lesen. Öffne die Seite erneut, um es noch einmal zu versuchen."
    }

    fn notify_not_changed(&self) -> &'static str {
        "Benachrichtigung nicht geändert."
    }

    fn notify_not_changed_hint(&self) -> &'static str {
        "Die Einstellung ließ sich nicht speichern. Die Schalter zeigen, was gespeichert ist."
    }

    /// The last sentence is the security model's (2.3): there is no switch
    /// for it.
    fn rule_what(&self) -> &'static str {
        "Die Regel bringt alle geregelten Lüfter auf 100 %, sobald der Prozessor den Eintritt die Haltezeit lang erreicht, und gibt sie unter dem Austritt zurück. Abschalten lässt sie sich nicht."
    }

    fn rule_thresholds(&self) -> &'static str {
        "Schwellen"
    }

    fn rule_automatic(&self) -> &'static str {
        "Automatisch"
    }

    fn rule_own(&self) -> &'static str {
        "Eigene Werte"
    }

    /// Said always, whether or not own values are set (ADR-0142); the hold
    /// as `rule_handover` says it.
    fn rule_by_itself(&self, enter_celsius: f64, hold_seconds: f64, exit_celsius: f64) -> String {
        let hold = if hold_seconds <= 0.0 {
            self.hold_for(hold_seconds)
        } else {
            format!("nach {}", self.hold_for(hold_seconds))
        };
        format!(
            "Von selbst übernimmt die Regel auf diesem Rechner ab {} {hold} und lässt unter {} wieder los.",
            self.celsius(enter_celsius),
            self.celsius(exit_celsius)
        )
    }

    fn rule_by_itself_in_force(&self) -> &'static str {
        "So läuft sie zurzeit."
    }

    fn rule_own_in_force(
        &self,
        enter_celsius: f64,
        hold_seconds: f64,
        exit_celsius: f64,
    ) -> String {
        format!(
            "Zurzeit gelten stattdessen eigene Werte: {}.",
            self.rule_handover(enter_celsius, hold_seconds, exit_celsius)
        )
    }

    fn rule_in_force(&self, enter_celsius: f64, hold_seconds: f64, exit_celsius: f64) -> String {
        format!(
            "Es gilt: {}.",
            self.rule_handover(enter_celsius, hold_seconds, exit_celsius)
        )
    }

    fn rule_older_service(&self) -> &'static str {
        "Einstellen lassen sich die Schwellen mit diesem Dienst nicht: Er ist älter als dieses Fenster."
    }

    fn rule_nothing_to_set(&self) -> &'static str {
        "Solange das so ist, gibt es hier nichts einzustellen."
    }

    fn rule_hold(&self) -> &'static str {
        "Haltezeit"
    }

    /// "Gibt dieser Rechner vor": on a processor that reports no limit the
    /// bound is the assumed 95 °C, and the sentence is true of both.
    fn rule_enter_hint(&self, min_celsius: f64, max_celsius: f64) -> String {
        format!(
            "Ab dieser Temperatur des Prozessors übernimmt die Regel. Erlaubt sind {} bis {} – die obere Grenze gibt dieser Rechner vor.",
            self.locale.temperature_figure(min_celsius, Places::to(1)),
            self.celsius(max_celsius)
        )
    }

    fn rule_exit_hint(&self, min_kelvin: f64, max_kelvin: f64) -> String {
        format!(
            "So weit unter dem Eintritt lässt die Regel wieder los. Erlaubt sind {} bis {}.",
            shared::decimal(&self.locale, self.locale.to_shown_delta(min_kelvin)),
            self.kelvin(max_kelvin)
        )
    }

    fn rule_hold_hint(&self, max_seconds: f64) -> String {
        format!(
            "So lange muss der Prozessor den Eintritt halten, bevor die Regel übernimmt. Erlaubt sind 0 bis {} s.",
            shared::decimal(&self.locale, max_seconds)
        )
    }

    /// Under the exit's field and not after its unit: a unit of nineteen
    /// characters put the three numbers at three places.
    fn rule_below_enter(&self) -> &'static str {
        "unter dem Eintritt"
    }

    fn rule_exits_below(&self, exit_celsius: f64) -> String {
        format!(
            "{}, also unter {}",
            self.rule_below_enter(),
            self.celsius(exit_celsius)
        )
    }

    /// "Speichern" and not "Übernehmen": on this card "übernimmt" is what
    /// the rule does to the fans.
    fn rule_save(&self) -> &'static str {
        "Speichern"
    }

    fn rule_stored(&self, own: bool) -> &'static str {
        if own {
            "Eigene Werte für die Notfallregel gespeichert."
        } else {
            "Die Notfallregel entscheidet wieder automatisch."
        }
    }

    fn rule_not_changed(&self) -> &'static str {
        "Notfallregel nicht geändert."
    }

    /// The sentence the saved copies have for the same right, and how a
    /// session gets it (`MANAGE_HOW`).
    fn needs_manage_rule(&self) -> &'static str {
        "Zum Ändern der Notfallregel fehlt das Recht „Verwalten“. Das hat HardwareCockpit nur, wenn es als Administrator läuft: Beende es über das Symbol im Infobereich (Beenden) und starte es mit Rechtsklick › „Als Administrator ausführen“ neu."
    }

    fn rule_incomplete(&self) -> &'static str {
        "Eigene Werte brauchen alle drei Angaben: Eintritt, Austritt und Haltezeit."
    }

    /// Four answers are this card's own, and a fifth: a warning the
    /// thresholds themselves bring, which this card has no question for.
    fn rule_refusal(&self, code: &str) -> String {
        match code {
            "validation_failed" => {
                "Der Dienst hat die Werte abgelehnt – was nicht passt, steht am Feld.".to_owned()
            }
            "needs_confirmation" => "Der Dienst warnt vor diesen Schwellen und speichert sie nur nach Rückfrage. Diese Karte kann nicht rückfragen – mit diesen Werten lassen sie sich hier nicht ändern.".to_owned(),
            "unauthorized" => self.needs_manage_rule().to_owned(),
            "conflict" => "Die Konfiguration wurde gerade mehrmals hintereinander an anderer Stelle geändert. Gespeichert wurde nichts; versuch es gleich noch einmal.".to_owned(),
            "config_sealed" => self.config_sealed_why().to_owned(),
            other => self.save_problem(other),
        }
    }

    /// A file written by hand: refused and not clamped, so the sentence
    /// names the bounds the entry missed.
    fn rule_set_refused(&self, min_celsius: f64, max_celsius: f64) -> String {
        format!(
            "In der Konfiguration stehen eigene Werte, denen dieser Rechner nicht folgen kann: Der Eintritt liegt nicht zwischen {} und {}. Die Regel läuft deshalb von selbst.",
            self.locale.temperature_figure(min_celsius, Places::to(1)),
            self.celsius(max_celsius)
        )
    }

    fn rule_stored_not_reported(&self) -> &'static str {
        "Gespeichert ist etwas anderes, als der Dienst diesem Fenster zuletzt als geltend gemeldet hat."
    }

    fn saving(&self) -> &'static str {
        "Wird gespeichert …"
    }

    fn config_sealed(&self) -> &'static str {
        "Konfiguration nicht lesbar"
    }

    fn config_too_new(&self) -> &'static str {
        "Konfiguration einer neueren Version"
    }

    /// The sentence ADR-0231 gives, with what is not damaged said first:
    /// the file stays, and nothing asks for a repair.
    fn config_too_new_why(&self, found: u32, known: u32, kept: Option<u64>) -> String {
        let way = kept.map_or_else(
            || "Einen Stand vor der Umstellung gibt es nicht – installiere die neuere Version wieder.".to_owned(),
            |kept| {
                format!(
                    "Den Stand vom {} vor der Umstellung wiederherstellen? Was seitdem geändert wurde, ist darin nicht enthalten.",
                    self.backup_taken(kept)
                )
            },
        );
        format!(
            "Diese Konfiguration stammt von einer neueren HardwareCockpit-Version (Format {found}); diese Version kennt Format {known}. Beschädigt ist nichts: Die Datei bleibt, wie sie ist, und geregelt wird nichts. {way}"
        )
    }

    fn backup_format(&self, format: u32) -> String {
        format!("vor der Umstellung · Format {format}")
    }

    fn backups_open(&self) -> &'static str {
        "Sicherung wiederherstellen"
    }

    fn state_unreadable(&self) -> &'static str {
        STATE_UNREADABLE
    }

    fn state_unreadable_why(&self) -> &'static str {
        STATE_UNREADABLE_WHY
    }

    /// The button's word, as ADR-0223 gives it.
    fn all_full_do(&self) -> &'static str {
        "Alle Lüfter auf 100 %"
    }

    fn all_full_done(&self) -> &'static str {
        "Alle Lüfter laufen mit 100 % – ohne gespeicherten Zustand, bis zum Neustart des Rechners."
    }

    fn needs_manage_all_full(&self) -> &'static str {
        "Um alle Lüfter auf 100 % zu setzen, fehlt das Recht „Verwalten“. Das hat HardwareCockpit nur, wenn es als Administrator läuft: Beende es über das Symbol im Infobereich (Beenden) und starte es mit Rechtsklick › „Als Administrator ausführen“ neu."
    }

    fn all_full_not_done(&self) -> &'static str {
        "Lüfter nicht auf 100 % gesetzt."
    }

    /// What the button changed is said first: nothing, or nothing known.
    fn all_full_refusal(&self, code: &str, reason: Option<&str>) -> String {
        match (code, reason) {
            ("unauthorized", _) => self.needs_manage_all_full().to_owned(),
            ("unsupported", Some("not_unreadable")) => "Der gespeicherte Hardwarezustand ist in diesem Lauf lesbar – HardwareCockpit regelt die Lüfter selbst, und 100 % auf Wunsch gibt es nur ohne ihn.".to_owned(),
            ("unreachable", _) => "Der Dienst läuft nicht oder ist nicht erreichbar – an den Lüftern hat sich nichts geändert. Ein Neustart des Rechners gibt sie der Firmware zurück.".to_owned(),
            ("timeout", _) => "Der Dienst hat nicht geantwortet – ob die Lüfter auf 100 % gehen, ist offen. Das Band sagt es, sobald es geschehen ist.".to_owned(),
            (other, _) => self.unknown_reason(other),
        }
    }

    fn config_sealed_why(&self) -> &'static str {
        "Der Dienst kann config.json nicht lesen und lässt die Datei unverändert liegen – nichts wird überschrieben und nichts geregelt. Stelle einen gespeicherten Stand wieder her. Oder repariere die Datei – %ProgramData%\\HardwareCockpit\\config.json, nur als Administrator änderbar – und lass den Dienst sie neu lesen: in einer Eingabeaufforderung als Administrator, im Programmordner von HardwareCockpit, mit „hwcockpit-cli.exe config reload“."
    }

    /// Named as the findings name the list, so the card and a finding about
    /// it use one word.
    fn operators(&self) -> &'static str {
        "Freigegebene Konten"
    }

    fn operators_what(&self) -> &'static str {
        "Mitglieder der Gruppe Administratoren dürfen HardwareCockpit immer bedienen. Die Konten und Gruppen hier dürfen es zusätzlich – Lüfter stellen, Kurven und Profile ändern, kalibrieren –, verwalten aber nie."
    }

    /// The service compares the list with a client's token when it
    /// connects.
    fn operators_when(&self) -> &'static str {
        "Eine Änderung gilt ab der nächsten Verbindung eines Fensters oder der Kommandozeile."
    }

    fn operators_none(&self) -> &'static str {
        "Keine freigegeben – bedienen dürfen nur die Administratoren."
    }

    fn operators_withheld(&self) -> &'static str {
        "Welche Konten freigegeben sind, sieht nur, wer HardwareCockpit bedienen darf."
    }

    fn operator_unknown(&self) -> &'static str {
        "Konto unbekannt – gelöscht, oder aus einer Domäne, die dieser Rechner gerade nicht erreicht."
    }

    /// No warning - such a group may be what somebody wants - but said.
    fn operator_everyone(&self) -> &'static str {
        "Das gibt jedem frei, der sich an diesem Rechner anmeldet."
    }

    fn operator_remove(&self) -> &'static str {
        "Entfernen"
    }

    fn operator_remove_named(&self, name: &str) -> String {
        format!("{name} entfernen")
    }

    fn operator_field(&self) -> &'static str {
        "Konto oder Gruppe"
    }

    fn operator_field_hint(&self) -> &'static str {
        "Der Name, wie Windows ihn kennt – ein Konto dieses Rechners oder der Domäne, oder eine Gruppe wie „Benutzer“."
    }

    fn operator_add(&self) -> &'static str {
        "Freigeben"
    }

    fn operator_looking(&self) -> &'static str {
        "Schlägt nach …"
    }

    fn operator_not_found(&self, name: &str) -> String {
        format!("Windows kennt kein Konto und keine Gruppe namens „{name}“.")
    }

    fn operator_already(&self, name: &str) -> String {
        format!("„{name}“ ist schon freigegeben.")
    }

    fn operator_lookup_failed(&self) -> &'static str {
        "Windows konnte den Namen gerade nicht nachschlagen. Versuch es gleich noch einmal."
    }

    fn operator_added(&self, name: &str) -> String {
        format!("„{name}“ freigegeben.")
    }

    fn operator_removed(&self, name: &str) -> String {
        format!("„{name}“ nicht mehr freigegeben.")
    }

    fn operators_not_changed(&self) -> &'static str {
        "Freigegebene Konten nicht geändert."
    }

    /// An operator who could change the list would hand the right on.
    fn needs_manage_operators(&self) -> &'static str {
        "Zum Ändern der freigegebenen Konten fehlt das Recht „Verwalten“. Das hat HardwareCockpit nur, wenn es als Administrator läuft: Beende es über das Symbol im Infobereich (Beenden) und starte es mit Rechtsklick › „Als Administrator ausführen“ neu."
    }

    fn operators_refusal(&self, code: &str) -> String {
        match code {
            "validation_failed" => "Der Dienst hat die Liste abgelehnt.".to_owned(),
            "unauthorized" => self.needs_manage_operators().to_owned(),
            "conflict" => "Die Konfiguration wurde gerade mehrmals hintereinander an anderer Stelle geändert. Gespeichert wurde nichts; versuch es gleich noch einmal.".to_owned(),
            "config_sealed" => self.config_sealed_why().to_owned(),
            other => self.save_problem(other),
        }
    }

    fn waiting_for_choice(&self) -> &'static str {
        "Wartet auf die Auswahl …"
    }

    /// Said rather than left to be guessed: buttons going dead because a
    /// dialog stands open elsewhere.
    fn transfer_busy(&self) -> &'static str {
        "Ein Export oder Import läuft noch. HardwareCockpit macht davon nur einen auf einmal."
    }

    fn programs(&self) -> &'static str {
        "Programme mit eigenen Sensoren"
    }

    fn programs_what(&self) -> &'static str {
        "Andere Programme können HardwareCockpit eigene Messwerte liefern – Temperaturen, Drehzahlen und Durchfluss –, sobald jemand mit dem Recht „Bedienen“ zugestimmt hat. Kurven können ihren Temperaturen folgen, die Notfallregel nie."
    }

    fn external_programs_none(&self) -> &'static str {
        "Kein Programm zugelassen, keines fragt an."
    }

    /// A state beside the program's name - nothing is wrong with a program
    /// that asks.
    fn program_waiting(&self) -> &'static str {
        "Fragt an"
    }

    fn program_account(&self, name: &str) -> String {
        format!("Konto {name}")
    }

    fn another_account(&self) -> &'static str {
        "Ein anderes Konto"
    }

    /// How long a program's value counts after it came (ADR-0214).
    fn program_validity(&self, seconds: u32) -> String {
        format!("Ein Wert gilt {seconds} s, danach zeigt der Sensor keinen.")
    }

    /// Said where an allowed program also asks for more: the request stands
    /// beside it with its own answers.
    fn program_asks_more(&self) -> &'static str {
        "Fragt nach weiteren Sensoren."
    }

    /// One sensor of a program, with what it measures: "Pumpe (Drehzahl)",
    /// the kind in the words the sensors page heads its groups with.
    fn program_sensor(&self, name: &str, kind: &str) -> String {
        format!("{name} ({})", self.kind_label(kind))
    }

    fn program_allow(&self) -> &'static str {
        "Zulassen"
    }

    fn program_decline(&self) -> &'static str {
        "Ablehnen"
    }

    fn program_revoke(&self) -> &'static str {
        "Zurücknehmen"
    }

    fn program_allow_named(&self, name: &str) -> String {
        format!("„{name}“ zulassen")
    }

    fn program_decline_named(&self, name: &str) -> String {
        format!("„{name}“ ablehnen")
    }

    fn program_revoke_named(&self, name: &str) -> String {
        format!("„{name}“ zurücknehmen")
    }

    fn program_allowed(&self, name: &str) -> String {
        format!("„{name}“ zugelassen.")
    }

    fn program_declined(&self, name: &str) -> String {
        format!("„{name}“ abgelehnt.")
    }

    fn program_revoked(&self, name: &str) -> String {
        format!("„{name}“ zurückgenommen – seine Sensoren sind entfernt.")
    }

    fn program_no_longer_asks(&self, name: &str) -> String {
        format!("„{name}“ fragt nicht mehr an – geändert wurde nichts.")
    }

    fn programs_not_changed(&self) -> &'static str {
        "Nichts geändert."
    }

    fn needs_operate_programs(&self) -> &'static str {
        "Zum Zulassen, Ablehnen und Zurücknehmen fehlt das Recht „Bedienen“. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an."
    }

    /// Why a decision did not go through (`api.consents.decide`): a request
    /// answered meanwhile elsewhere is `not_found`; an approval past the
    /// limits is refused as a configuration the service does not take.
    fn programs_refusal(&self, code: &str) -> String {
        match code {
            "unauthorized" => self.needs_operate_programs().to_owned(),
            "not_found" => "Diese Anfrage gibt es nicht mehr – sie wurde schon beantwortet, oder der Dienst wurde neu gestartet.".to_owned(),
            "validation_failed" => "Der Dienst hat die Zulassung abgelehnt: Mehr als 8 Programme oder mehr als 32 Sensoren eines Programms nimmt er nicht an.".to_owned(),
            "conflict" => "Die Konfiguration wurde gerade an anderer Stelle geändert. Geändert wurde nichts; versuch es gleich noch einmal.".to_owned(),
            "config_sealed" => self.config_sealed_why().to_owned(),
            "unreachable" => "Der Dienst läuft nicht oder ist nicht erreichbar. Starte den Dienst unter Windows-Dienste › HardwareCockpit; danach verbindet sich das Fenster von selbst wieder.".to_owned(),
            "timeout" => "Der Dienst hat nicht geantwortet.".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    /// The words of ADR-0181.
    fn ec_switch(&self) -> &'static str {
        "Sensoren des Embedded Controllers lesen"
    }

    fn ec_what(&self) -> &'static str {
        "Auf dieser Platine misst der Embedded Controller mehr als der Mainboard-Chip – je nach Platine Chipsatz, Spannungswandler, Wasser ein und aus, Durchfluss und weitere Lüfteranschlüsse. Die Werte erscheinen bei den Sensoren und stehen für Kurven zur Wahl."
    }

    /// What it costs, in plain words: beside the switch whether it is on or
    /// off - it is what the switch is about.
    fn ec_risk(&self) -> &'static str {
        "Der Embedded Controller gehört der Firmware. HardwareCockpit liest ihn ohne deren Sperre, denn die ist unter Windows nicht erreichbar. Greift die Firmware im selben Moment zu, kann sie oder HardwareCockpit einen falschen Wert lesen oder schreiben. HardwareCockpit selbst liest nur. Auf dieser Platine ist das nicht geprüft."
    }

    fn needs_manage_ec(&self) -> &'static str {
        "Zum Umschalten fehlt das Recht „Verwalten“. Das hat HardwareCockpit nur, wenn es als Administrator läuft: Beende es über das Symbol im Infobereich (Beenden) und starte es mit Rechtsklick › „Als Administrator ausführen“ neu."
    }

    /// What the service does with the EC now; a code this build does not
    /// know is said as it came.
    fn ec_state(&self, state: &str, reason: Option<&str>) -> String {
        match state {
            "off" => "Aus – HardwareCockpit spricht den Embedded Controller nicht an.".to_owned(),
            "reading" => "Ein – die Sensoren werden gelesen.".to_owned(),
            "no_driver" => "Ein, aber nicht lesbar: Der Treiber PawnIO oder sein Modul für den Embedded Controller steht nicht zur Verfügung.".to_owned(),
            "stopped" if reason == Some("bank_not_restored") => "Angehalten: HardwareCockpit konnte die Registerbank des Embedded Controllers nicht zurückstellen und spricht ihn nicht mehr an, bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet.".to_owned(),
            "stopped" => "Angehalten: Der Embedded Controller hat mehrmals nicht geantwortet. HardwareCockpit spricht ihn nicht mehr an, bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet.".to_owned(),
            "unlisted" => "Für diese Platine ist keine Belegung des Embedded Controllers bekannt – HardwareCockpit spricht ihn nie an.".to_owned(),
            other => other.to_owned(),
        }
    }

    fn ec_changed(&self, on: bool) -> &'static str {
        if on {
            "Der Embedded Controller wird jetzt gelesen."
        } else {
            "HardwareCockpit spricht den Embedded Controller nicht mehr an."
        }
    }

    fn af_heading(&self) -> &'static str {
        "Lüfter des Notebooks"
    }

    /// The words of ADR-0185.
    fn af_switch(&self) -> &'static str {
        "Lüfter über die ASUS-Firmware lesen"
    }

    fn af_what(&self) -> &'static str {
        "Die Firmware dieses ASUS-Notebooks meldet die Drehzahl seiner Lüfter. HardwareCockpit fragt sie höchstens einmal in der Sekunde ab. Die Werte erscheinen bei den Sensoren und im Verlauf und stehen für Kurven und Alarme zur Wahl. Gesteuert wird nichts – die Lüfter regelt weiter die Firmware."
    }

    fn af_risk(&self) -> &'static str {
        "HardwareCockpit fragt die Drehzahl bei einer Methode der Firmware ab, deren Code auf diesem Modell niemand geprüft hat. Auf dem einen geprüften Modell setzt dieselbe Methode für andere Kennungen einen Wert oder übergibt den Aufruf an den Systemverwaltungsmodus der Firmware. HardwareCockpit fragt nur feste Kennungen der Lüfter ab und setzt selbst nichts. Was diese Firmware mit ihnen tut, ist nicht geprüft."
    }

    fn needs_manage_af(&self) -> &'static str {
        "Zum Umschalten fehlt das Recht „Verwalten“. Das hat HardwareCockpit nur, wenn es als Administrator läuft: Beende es über das Symbol im Infobereich (Beenden) und starte es mit Rechtsklick › „Als Administrator ausführen“ neu."
    }

    /// What the service does with the notebook's fans now, and until when a
    /// stop holds - on a listed model, which has no switch, until the
    /// service restarts.
    fn af_state(&self, state: &str, reason: Option<&str>, listed: bool) -> String {
        let until = if listed {
            "bis der Dienst neu startet"
        } else {
            "bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet"
        };
        match state {
            "off" => "Aus – HardwareCockpit fragt die Firmware nicht nach den Lüftern.".to_owned(),
            "reading" => "Ein – die Lüfter werden gelesen.".to_owned(),
            "stopped" if reason == Some("failed") => format!(
                "Angehalten: Die Firmware hat die Abfrage mehrmals abgelehnt. HardwareCockpit fragt sie nicht mehr, {until}."
            ),
            "stopped" => format!(
                "Angehalten: Die Firmware hat mehrmals nicht rechtzeitig geantwortet. HardwareCockpit fragt sie nicht mehr, {until}."
            ),
            "no_interface" => match reason {
                Some("no_class") => "Diese Firmware bietet keine Schnittstelle für die Lüfter an – HardwareCockpit fragt nichts.",
                Some("no_instance") => "Die Schnittstelle der Firmware gehört hier zu einem anderen Gerät – HardwareCockpit fragt nichts.",
                Some("access_denied") => "Die Schnittstelle der Firmware ließ sich nicht öffnen: Windows hat den Zugriff verweigert.",
                _ => "Die Schnittstelle der Firmware ließ sich nicht öffnen – HardwareCockpit fragt nichts.",
            }
            .to_owned(),
            "unlisted" => "Kein ASUS-Rechner – HardwareCockpit fragt die Firmware nie nach den Lüftern.".to_owned(),
            other => other.to_owned(),
        }
    }

    fn af_changed(&self, on: bool) -> &'static str {
        if on {
            "Die Lüfter werden jetzt über die Firmware gelesen."
        } else {
            "HardwareCockpit fragt die Firmware nicht mehr nach den Lüftern."
        }
    }

    /// The second fan is "Lüfter 2" and not named after a graphics card the
    /// notebook does not have (ADR-0185).
    fn notebook_fan_name(&self, key: &str) -> Option<&'static str> {
        match key {
            "cpu" => Some("CPU-Lüfter"),
            "gpu" => Some("Lüfter 2"),
            "mid" => Some("Mittlerer Lüfter"),
            _ => None,
        }
    }

    fn smu_heading(&self) -> &'static str {
        "SMU-Tabelle"
    }

    /// The words of ADR-0183.
    fn smu_switch(&self) -> &'static str {
        "SMU-Tabelle des Prozessors lesen"
    }

    fn smu_what(&self) -> &'static str {
        "Die Verwaltungseinheit dieses AMD-Prozessors (SMU) führt eine Tabelle eigener Messwerte. HardwareCockpit liest daraus TDC und EDC, den Takt von Infinity Fabric, Speichercontroller und Arbeitsspeicher und die Temperatur des SoC, soweit die Tabelle sie hat. Die Werte erscheinen auf der Seite des Prozessors und bei den Sensoren und stehen für Kurven zur Wahl."
    }

    /// Reading is sending, through a mailbox other processes share.
    fn smu_risk(&self) -> &'static str {
        "Um die Tabelle zu lesen, schickt HardwareCockpit der Verwaltungseinheit des Prozessors bei jeder Messung einen Befehl – über ein Postfach, das auch Tuning-Programme benutzen. HardwareCockpit nimmt dafür die gemeinsame Sperre und sendet nur die festen Befehle, die die Tabelle anfordern. Ein Programm, das die Sperre nicht nimmt, kann dazwischenkommen: Dann läuft sein Befehl mit HardwareCockpits Argumenten oder HardwareCockpits Befehl mit seinen. Welcher Wert wo in der Tabelle steht, hat AMD nicht veröffentlicht; auf diesem Prozessor ist das nicht geprüft."
    }

    fn needs_manage_smu(&self) -> &'static str {
        "Zum Umschalten fehlt das Recht „Verwalten“. Das hat HardwareCockpit nur, wenn es als Administrator läuft: Beende es über das Symbol im Infobereich (Beenden) und starte es mit Rechtsklick › „Als Administrator ausführen“ neu."
    }

    /// What the service does with the table now; a code this build does
    /// not know is said as it came.
    fn smu_state(&self, state: &str, reason: Option<&str>) -> String {
        const UNTIL: &str =
            "bis der Schalter aus- und wieder eingeschaltet wird oder der Dienst neu startet";
        match state {
            "off" => "Aus – HardwareCockpit sendet der SMU nichts.".to_owned(),
            "reading" => "Ein – die Tabelle wird gelesen.".to_owned(),
            "unknown_version" => format!(
                "Ein, aber nicht gelesen: Den Aufbau dieser Version der Tabelle kennt HardwareCockpit nicht. HardwareCockpit sendet der SMU nichts mehr, {UNTIL}."
            ),
            "implausible" if reason == Some("memory_speed_unknown") => "Ein, aber verworfen: Die Firmware nennt keine eindeutige Geschwindigkeit der Speichermodule. Ohne sie lässt sich nicht prüfen, ob die Tabelle so aufgebaut ist, wie HardwareCockpit annimmt – angezeigt wird nichts davon.".to_owned(),
            "implausible" => "Ein, aber verworfen: Der Speichertakt in der Tabelle ist nicht die Hälfte der Geschwindigkeit, die die Firmware für die Speichermodule nennt. Die Tabelle ist anders aufgebaut, als HardwareCockpit annimmt – angezeigt wird nichts davon.".to_owned(),
            "no_driver" => "Ein, aber nicht lesbar: Der Treiber PawnIO oder sein Modul für die SMU steht nicht zur Verfügung.".to_owned(),
            "stopped" => match reason {
                Some("code_name") => format!(
                    "Angehalten: Das Modul für die SMU hält den Prozessor für einen anderen. HardwareCockpit sendet der SMU nichts, {UNTIL}."
                ),
                Some("version_moved") => format!(
                    "Angehalten: Die Tabelle hat während des Betriebs ihre Version gewechselt. HardwareCockpit sendet der SMU nichts mehr, {UNTIL}."
                ),
                _ => format!(
                    "Angehalten: Die Tabelle ließ sich mehrmals nicht lesen. HardwareCockpit sendet der SMU nichts mehr, {UNTIL}."
                ),
            },
            "unlisted" => "Für diesen Prozessor ist kein Aufbau der SMU-Tabelle bekannt – HardwareCockpit fragt die SMU nie.".to_owned(),
            other => other.to_owned(),
        }
    }

    fn smu_version(&self, version: u32) -> String {
        format!("Version der Tabelle: 0x{version:08X}")
    }

    fn smu_memory_clock_check(&self, found: &str, expected: &str) -> String {
        format!("Speichertakt in der Tabelle: {found}, erwartet: {expected}")
    }

    fn smu_changed(&self, on: bool) -> &'static str {
        if on {
            "Die SMU-Tabelle wird jetzt gelesen."
        } else {
            "HardwareCockpit sendet der SMU nichts mehr."
        }
    }

    fn backup_section(&self) -> &'static str {
        "Konfiguration sichern"
    }

    fn export_label(&self) -> &'static str {
        "Export"
    }

    fn export_why(&self) -> &'static str {
        "Schreibt die gespeicherte Konfiguration – Kurven, Profile, eigene Sensoren, Namen und Kalibrierungen – in eine Datei, deren Ort du auswählst."
    }

    fn export_button(&self) -> &'static str {
        "Exportieren …"
    }

    fn import_label(&self) -> &'static str {
        "Import"
    }

    fn import_why(&self) -> &'static str {
        "Ersetzt die ganze Konfiguration durch die einer solchen Datei – erst nach einer Zusammenfassung, und danach fragt HardwareCockpit, ob der Import bleiben soll."
    }

    fn import_button(&self) -> &'static str {
        "Importieren …"
    }

    /// The place the failure texts send somebody to ("Einstellungen ›
    /// Frühere Stände wiederherstellen").
    fn backups_earlier(&self) -> &'static str {
        "Frühere Stände wiederherstellen"
    }

    /// "Vor jeder Änderung", here and in the dialogue: the service copies the
    /// file there is before it writes the new one, and writes nothing where
    /// the copy fails (`Store::save` and `keep_a_copy_at` in
    /// `crates/hwcockpitd/src/settings.rs`). Restoring is "wiederherstellen"
    /// in every text about the copies - the row, the dialogue, its button,
    /// the palette and the band over an unreadable configuration.
    fn backups_earlier_why(&self) -> &'static str {
        "Holt einen der letzten zehn Stände zurück, die HardwareCockpit vor jeder Änderung selbst ablegt. Die Konfiguration, die jetzt gilt, wird dabei nicht gelöscht, sondern beiseitegelegt."
    }

    fn backups_earlier_button(&self) -> &'static str {
        "Stand wählen …"
    }

    fn backups_needs_service(&self) -> &'static str {
        "Frühere Stände braucht die Verbindung zum Dienst: Er hält die Kopien."
    }

    fn export_needs_service(&self) -> &'static str {
        "Exportieren braucht die Verbindung zum Dienst: Er hält die Konfiguration."
    }

    fn import_needs_service(&self) -> &'static str {
        "Importieren braucht die Verbindung zum Dienst: Er speichert die Konfiguration."
    }

    fn import_needs_operate(&self) -> &'static str {
        "Zum Importieren fehlt das Recht „Bedienen“. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an."
    }

    fn needs_manage_backups(&self) -> &'static str {
        "Zum Wiederherstellen eines gespeicherten Standes fehlt das Recht „Verwalten“. Das hat HardwareCockpit nur, wenn es als Administrator läuft: Beende es über das Symbol im Infobereich (Beenden) und starte es mit Rechtsklick › „Als Administrator ausführen“ neu."
    }

    /// Heading of the dialogue that lists the saved copies.
    fn backups_title(&self) -> &'static str {
        "Gespeicherte Stände"
    }

    /// What the dialogue says above the list; "vor jeder Änderung" as
    /// `backups_earlier_why` says it.
    fn backups_why(&self) -> &'static str {
        "HardwareCockpit legt vor jeder Änderung eine Kopie der Konfiguration ab. Wähle den Stand, den du zurückhaben willst – die Datei, die jetzt da ist, wird dabei nicht gelöscht, sondern unter eigenem Namen beiseitegelegt. Ist sie lesbar, fragt HardwareCockpit danach, ob der Stand bleiben soll."
    }

    /// When there is nothing to choose from.
    fn backups_none(&self) -> &'static str {
        "Es gibt keine gespeicherten Stände. Kopien entstehen erst, wenn eine Konfiguration gespeichert wurde."
    }

    /// Said at a copy this build cannot read.
    fn backup_damaged(&self) -> &'static str {
        "beschädigt – nicht wiederherstellbar"
    }

    fn backup_restore(&self) -> &'static str {
        "Diesen Stand wiederherstellen"
    }

    fn backup_holds(&self, curves: usize, profiles: usize) -> String {
        let curve_word = if curves == 1 { "Kurve" } else { "Kurven" };
        let profile_word = if profiles == 1 { "Profil" } else { "Profile" };
        format!("{curves} {curve_word}, {profiles} {profile_word}")
    }

    /// With its year: ten copies are made one per saved change, so on a
    /// machine nobody has touched for half a year the oldest of them is
    /// from last winter.
    fn backup_taken(&self, seconds: u64) -> String {
        self.locale
            .moment(seconds.saturating_mul(1000), Moment::DateTime)
    }

    /// Every sentence says what became of the file that is there, because
    /// that is the question somebody in this state actually has.
    fn restore_problem(&self, code: &str, data: Option<&serde_json::Value>) -> String {
        match code {
            "validation_failed" => "Dieser Stand ist selbst beschädigt und wurde nicht wiederhergestellt. Die bisherige Datei liegt unverändert da.".to_owned(),
            "unsupported_version" => newer_file(data),
            "not_found" => "Diesen Stand gibt es nicht mehr – vermutlich ist er inzwischen durch neuere verdrängt worden. Lade die Liste neu.".to_owned(),
            "unauthorized" => self.needs_manage_backups().to_owned(),
            "invalid_params" | "protocol_error" => not_understood(),
            "unreachable" => format!("Der Dienst läuft nicht oder ist nicht erreichbar – wiederhergestellt wurde nichts. {START_SERVICE_HOW}"),
            "timeout" => "Der Dienst hat nicht geantwortet. Ob der Stand wiederhergestellt wurde, ist offen. Lade die Liste neu und sieh nach, was gilt.".to_owned(),
            "internal_error" => "Der Dienst konnte den Stand nicht wiederherstellen. Die bisherige Datei ist unverändert an ihrem Platz; den Grund nennt sein Protokoll.".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    /// The question after a saved copy was put back.
    fn backup_kept(&self) -> &'static str {
        "Früherer Stand ist aktiv – behalten?"
    }

    fn backup_kept_body(
        &self,
        taken: u64,
        now: Option<&crate::contents::Counted>,
        before: &crate::contents::Counted,
    ) -> String {
        let waits = "Lass dir Zeit – HardwareCockpit wartet und nimmt nichts von selbst zurück: „Beibehalten“ lässt ihn stehen, „Zurücknehmen“ stellt die Konfiguration von eben wieder her.";
        let when = self.backup_taken(taken);
        match now {
            None => format!("Der Stand vom {when} gilt jetzt. {waits}"),
            Some(now) => format!(
                "Jetzt gilt der Stand vom {when}: {}. {} {waits}",
                counted_against(now, Some(before)),
                running_against(now, Some(before))
            ),
        }
    }

    /// What the receipt adds where there was no question.
    fn backup_restored_hint(
        &self,
        now: Option<&crate::contents::Counted>,
        set_aside: Option<&str>,
    ) -> Option<String> {
        let said: Vec<String> = [
            now.map(|now| {
                format!(
                    "Es gilt jetzt: {}. {}",
                    counted_against(now, None),
                    running_against(now, None)
                )
            }),
            set_aside.map(|name| self.backup_set_aside(name, true)),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!said.is_empty()).then(|| said.join(" "))
    }

    fn backup_taken_back(&self) -> &'static str {
        "Früherer Stand zurückgenommen."
    }

    fn backup_taken_back_why(&self) -> &'static str {
        "Es gilt wieder die Konfiguration von vorher."
    }

    fn backup_not_taken_back(&self) -> &'static str {
        "Früherer Stand nicht zurückgenommen."
    }

    /// The configuration from before is not among the saved copies; where
    /// it went is the name the restore answered with.
    fn backup_revert_problem(&self, code: &str, set_aside: Option<&str>) -> String {
        let place = set_aside.map_or_else(String::new, |name| {
            format!(" Die Konfiguration von vorher liegt im Datenordner von HardwareCockpit unter dem Namen {name}.")
        });
        match code {
            "conflict" => "Inzwischen hat jemand anders gespeichert, und die Rücknahme überschreibt das nicht. Es gilt, was zuletzt gespeichert wurde.".to_owned(),
            "unreachable" => format!("Der Dienst ist nicht erreichbar. Es gilt weiterhin der wiederhergestellte Stand.{place} {START_SERVICE_HOW}"),
            "unauthorized" => format!("Zum Zurücknehmen fehlt das Recht „Bedienen“. {OPERATE_HOW}"),
            "protocol_error" | "invalid_params" => not_understood(),
            _ => format!("Es gilt weiterhin der wiederhergestellte Stand.{place}"),
        }
    }

    fn backup_restored(&self) -> &'static str {
        "Stand wiederhergestellt."
    }

    fn backup_set_aside(&self, name: &str, unreadable: bool) -> String {
        if unreadable {
            format!(
                "Die Datei, die nicht lesbar war, liegt weiter im selben Ordner – unter dem Namen {name}."
            )
        } else {
            format!("Die bisherige Datei liegt weiter im selben Ordner – unter dem Namen {name}.")
        }
    }

    fn backups_earlier_palette(&self) -> String {
        format!("{} …", self.backups_earlier())
    }

    fn backups_earlier_why_palette(&self) -> &'static str {
        "Öffnet die Liste der Stände, die HardwareCockpit selbst ablegt."
    }

    fn export_config(&self) -> &'static str {
        "Konfiguration exportieren …"
    }

    fn export_config_why(&self) -> &'static str {
        "Fragt im Speichern-Dialog von Windows, wohin."
    }

    fn import_config(&self) -> &'static str {
        "Konfiguration importieren …"
    }

    fn import_config_why(&self) -> &'static str {
        "Fragt, welche Datei – ersetzt wird erst nach einer Zusammenfassung."
    }

    fn needs_manage_right(&self) -> &'static str {
        "Braucht „Verwalten“"
    }

    fn import_title(&self) -> &'static str {
        "Konfiguration importieren"
    }

    fn import_file(&self) -> &'static str {
        "Datei"
    }

    fn import_lede(&self) -> &'static str {
        "Das steht in der Datei. Gespeichert ist noch nichts."
    }

    fn import_profiles(&self) -> &'static str {
        "Profile"
    }

    fn import_active(&self) -> &'static str {
        "Aktives Profil"
    }

    fn import_controls(&self) -> &'static str {
        "Ausgänge"
    }

    /// Beside profiles, curves or sensors of which the file has none.
    fn none_of_them(&self) -> &'static str {
        "keine"
    }

    /// Beside the active profile, when the file puts none in force.
    fn no_active_profile(&self) -> &'static str {
        "keines"
    }

    fn controls_held(&self, configured: usize, calibrated: usize) -> String {
        if configured == 0 {
            return self.none_of_them().to_owned();
        }
        format!("{configured} eingestellt, davon {calibrated} kalibriert")
    }

    /// What the import does, said before it does it (ADR-0023).
    fn import_replaces(&self) -> &'static str {
        "Der Import ersetzt die ganze Konfiguration dieses Rechners, auch Kalibrierungen und Kopplungen. Danach gilt genau, was in der Datei steht."
    }

    /// Not an error (ADR-0023): they stay, as a fan that was taken out does.
    fn absent_controls(&self, count: usize) -> String {
        if count == 1 {
            "Einen Ausgang aus der Datei hat dieser Rechner nicht:".to_owned()
        } else {
            format!("{count} Ausgänge aus der Datei hat dieser Rechner nicht:")
        }
    }

    fn absent_why(&self, count: usize) -> &'static str {
        if count == 1 {
            "Er bleibt in der Konfiguration, wie ein ausgebauter Lüfter – angesteuert wird hier aber nichts."
        } else {
            "Sie bleiben in der Konfiguration, wie ausgebaute Lüfter – angesteuert wird hier aber nichts davon."
        }
    }

    /// Said before the import, so that nobody is surprised afterwards that
    /// the level they backed up did not come back.
    fn log_level_stays(
        &self,
        file: hwcockpit_config::LogLevel,
        current: hwcockpit_config::LogLevel,
    ) -> String {
        format!(
            "Die Datei setzt die Protokollstufe „{}“. Die zu ändern braucht das Recht „Verwalten“, deshalb bleibt es bei „{}“; alles andere wird übernommen.",
            self.log_level_name(file),
            self.log_level_name(current)
        )
    }

    fn import_confirm(&self) -> &'static str {
        "Importieren"
    }

    fn importing(&self) -> &'static str {
        "Wird importiert …"
    }

    fn import_unreadable(&self) -> &'static str {
        "Diese Datei lässt sich nicht importieren."
    }

    /// As the window found before anything was sent.
    fn unreadable_why(&self, code: &str, data: Option<&serde_json::Value>) -> String {
        match code {
            "read_failed" => "Die Datei ließ sich nicht lesen – vielleicht ist sie in einem anderen Programm geöffnet, oder es fehlt das Leserecht.".to_owned(),
            "file_too_large" => match (shared::number_in(data, "size"), shared::number_in(data, "largest")) {
                (Some(size), Some(largest)) => format!(
                    "Die Datei ist {} groß, angenommen werden höchstens {}. Eine Konfiguration hat selten mehr als einige Kilobyte – ist es die richtige Datei?",
                    shared::file_size(&self.locale, size),
                    shared::file_size(&self.locale, largest)
                ),
                _ => "Die Datei ist zu groß für eine Konfiguration. Ist es die richtige?".to_owned(),
            },
            // With the line and column where they came along.
            "not_json" => super::issues::not_json_said(data, &self.locale),
            "unsupported_version" => newer_file(data),
            "validation_failed" => "Die Datei ist keine gültige HardwareCockpit-Konfiguration:".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn not_imported(&self) -> &'static str {
        "Nicht importiert."
    }

    fn import_refusal(&self, code: &str, data: Option<&serde_json::Value>) -> String {
        match code {
            "validation_failed" => "Der Dienst hat die Datei abgelehnt:".to_owned(),
            "unsupported_version" => newer_file(data),
            "conflict" => "Die Konfiguration wurde gerade mehrmals hintereinander an anderer Stelle geändert. Gespeichert wurde nichts; versuch es gleich noch einmal.".to_owned(),
            "unauthorized" => self.import_needs_operate().to_owned(),
            "unreachable" => format!("Der Dienst läuft nicht oder ist nicht erreichbar – importiert wurde nichts. {START_SERVICE_HOW}"),
            "timeout" => "Der Dienst hat nicht geantwortet. Ob importiert wurde, ist offen – und falls ja, lässt er sich hier nicht zurücknehmen. Lade die Konfiguration neu und sieh nach, was gilt.".to_owned(),
            "internal_error" => "Der Dienst konnte die Konfiguration nicht speichern. Den Grund nennt sein Protokoll.".to_owned(),
            "protocol_error" => not_understood(),
            other => self.unknown_reason(other),
        }
    }

    /// The question after an import.
    fn import_kept(&self) -> &'static str {
        "Import ist aktiv – behalten?"
    }

    fn import_kept_body(
        &self,
        profiles: usize,
        curves: usize,
        custom: usize,
        active: Option<&str>,
    ) -> String {
        let parts = [
            if profiles == 1 {
                "1 Profil".to_owned()
            } else {
                format!("{profiles} Profile")
            },
            if curves == 1 {
                "1 Kurve".to_owned()
            } else {
                format!("{curves} Kurven")
            },
            if custom == 1 {
                "1 eigener Sensor".to_owned()
            } else {
                format!("{custom} eigene Sensoren")
            },
        ]
        .join(", ");
        let running = active.map_or_else(String::new, |active| {
            format!(" Es läuft das Profil „{active}“.")
        });
        format!(
            "Die Konfiguration aus der Datei gilt jetzt: {parts}.{running} Lass dir Zeit – HardwareCockpit wartet und nimmt nichts von selbst zurück: „Beibehalten“ lässt sie stehen, „Zurücknehmen“ stellt die vorherige Konfiguration wieder her."
        )
    }

    fn imported(&self) -> &'static str {
        "Konfiguration importiert."
    }

    /// What the service kept from the configuration before.
    fn imported_kept(&self, kept: &[String]) -> String {
        if kept.is_empty() {
            return "Es gilt jetzt genau, was in der Datei steht.".to_owned();
        }
        // A path a newer service keeps and this window has no words for:
        // named as it came, rather than left out.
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
                "controls.params" => {
                    "Minimum und Stopp der Pumpen und der Lüfter, die nicht stillstehen dürfen"
                }
                other => other,
            })
            .collect();
        if let [one] = named.as_slice() {
            return format!(
                "Bis auf {one}: geblieben, wie es war – das zu ändern braucht das Recht „Verwalten“."
            );
        }
        format!(
            "Geblieben, wie es war, weil das Recht „Verwalten“ fehlt: {}.",
            named.join(", ")
        )
    }

    fn import_taken_back(&self) -> &'static str {
        "Import zurückgenommen."
    }

    fn import_taken_back_why(&self) -> &'static str {
        "Es gilt wieder die Konfiguration von vorher."
    }

    fn import_not_taken_back(&self) -> &'static str {
        "Import nicht zurückgenommen."
    }

    fn import_revert_problem(&self, code: &str) -> String {
        match code {
            "conflict" => "Inzwischen hat jemand anders gespeichert, und die Rücknahme überschreibt das nicht. Es gilt, was zuletzt gespeichert wurde.".to_owned(),
            "unreachable" => format!("Der Dienst ist nicht erreichbar. Es gilt weiterhin die importierte Konfiguration. {START_SERVICE_HOW}"),
            _ => "Es gilt weiterhin die importierte Konfiguration – prüfe sie, oder hol den vorherigen Stand unter Einstellungen › Frühere Stände wiederherstellen zurück.".to_owned(),
        }
    }

    fn exported(&self) -> &'static str {
        "Konfiguration exportiert."
    }

    fn not_exported(&self) -> &'static str {
        "Konfiguration nicht exportiert."
    }

    fn export_problem(&self, code: &str) -> String {
        match code {
            "write_failed" => WRITE_FAILED.to_owned(),
            "unreachable" => format!(
                "Der Dienst läuft nicht oder ist nicht erreichbar – ohne ihn gibt es nichts zu exportieren. {START_SERVICE_HOW}"
            ),
            "timeout" => "Der Dienst hat nicht geantwortet – geschrieben wurde nichts.".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn export_reveal(&self) -> &'static str {
        "Ordner öffnen"
    }

    fn not_revealed(&self) -> &'static str {
        "Ordner nicht geöffnet."
    }

    fn reveal_problem(&self, code: &str) -> String {
        match code {
            "reveal_failed" => "Der Explorer ließ sich dort nicht öffnen – vielleicht wurde die Datei inzwischen verschoben oder gelöscht.".to_owned(),
            "not_exported" => "HardwareCockpit öffnet nur den Ordner einer Datei, die es seit dem Programmstart selbst exportiert hat. Exportiere die Konfiguration noch einmal.".to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn report_section(&self) -> &'static str {
        "Hardware-Bericht"
    }

    fn report_label(&self) -> &'static str {
        "Bericht erzeugen"
    }

    fn report_why(&self) -> &'static str {
        "Liest die Chips dieses Rechners aus und schreibt alles, was sie melden, in einen Text – Erkennung, Registerblock und die Werte, die HardwareCockpit daraus macht. Damit lässt sich nachvollziehen, ob HardwareCockpit deine Hardware richtig deutet."
    }

    fn report_button(&self) -> &'static str {
        "Bericht erzeugen …"
    }

    /// What the run does to the machine, said before it starts.
    fn report_harmless(&self) -> &'static str {
        "Es wird nur gelesen. Kein Lüfter wird angesteuert, keine Einstellung verändert."
    }

    fn report_running(&self) -> &'static str {
        "Liest die Hardware aus …"
    }

    fn report_heading(&self) -> &'static str {
        "Das steht im Bericht"
    }

    fn report_privacy(&self) -> &'static str {
        "Der Bericht nennt den Namen dieses Rechners. Lies ihn durch, bevor du ihn weitergibst – hier steht genau das, was in der Datei landet."
    }

    fn report_save(&self) -> &'static str {
        "Speichern unter …"
    }

    fn report_close(&self) -> &'static str {
        "Schließen"
    }

    fn report_saved(&self) -> &'static str {
        "Bericht gespeichert."
    }

    fn report_needs_service(&self) -> &'static str {
        "Der Bericht braucht die Verbindung zum Dienst: Nur er kommt an die Hardware."
    }

    fn report_needs_operate(&self) -> &'static str {
        "Zum Erzeugen fehlt das Recht „Bedienen“. Der Lauf liest einen ganzen Registerblock, und solange er das tut, wartet die Regelung. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an."
    }

    fn report_failed(&self) -> &'static str {
        "Der Bericht ließ sich nicht erzeugen."
    }

    /// The run reads a whole register block, so `timeout` means the service
    /// was reached and took too long.
    fn report_problem(&self, code: &str) -> String {
        match code {
            "unreachable" => "Der Dienst läuft nicht oder ist nicht erreichbar – nur er kommt an die Hardware. Starte den Dienst unter Windows-Dienste › HardwareCockpit; danach verbindet sich das Fenster von selbst wieder.".to_owned(),
            "timeout" => "Der Dienst hat nicht rechtzeitig geantwortet. Der Lauf liest einen ganzen Registerblock; auf einem langsamen Rechner kann das zu lange dauern, ohne dass etwas kaputt ist.".to_owned(),
            "forbidden" => self.report_needs_operate().to_owned(),
            "write_failed" => WRITE_FAILED.to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn exported_to(&self, path: &str) -> String {
        format!("Gespeichert unter {path}")
    }

    fn bundle_label(&self) -> &'static str {
        "Diagnosepaket erstellen"
    }

    /// What is in it, that the names are replaced, and that nothing is
    /// sent.
    fn bundle_why(&self) -> &'static str {
        "Fasst Hardware-Bericht, Systemzustand, Konfiguration und die Protokolle von Dienst und Fenster der letzten zwei Tage in einem Text zusammen – die Namen des Kontos, des Rechners und des Profilordners sind darin ersetzt, und gesendet wird nichts."
    }

    fn bundle_button(&self) -> &'static str {
        "Diagnosepaket erstellen …"
    }

    fn bundle_running(&self) -> &'static str {
        "Stellt das Paket zusammen …"
    }

    fn bundle_heading(&self) -> &'static str {
        "Das steht im Diagnosepaket"
    }

    fn bundle_privacy(&self) -> &'static str {
        "Ersetzt sind die Namen des Kontos, des Rechners und des Profilordners. Lies das Paket trotzdem durch, bevor du es weitergibst – hier steht genau das, was in der Datei landet."
    }

    fn bundle_saved(&self) -> &'static str {
        "Diagnosepaket gespeichert."
    }

    fn bundle_failed(&self) -> &'static str {
        "Das Diagnosepaket ließ sich nicht erstellen."
    }

    fn bundle_not_saved(&self) -> &'static str {
        "Diagnosepaket nicht gespeichert."
    }

    fn bundle_problem(&self, code: &str) -> String {
        match code {
            "write_failed" => WRITE_FAILED.to_owned(),
            other => self.unknown_reason(other),
        }
    }

    fn detailed_label(&self) -> &'static str {
        "Ausführlicher Bericht"
    }

    /// What it adds to the quick report, and the two things different about
    /// how it runs: no service needed, and Windows asks once.
    fn detailed_why(&self) -> &'static str {
        "Ergänzt den Bericht um eine Minute Messwerte im Sekundentakt, die rohen Antworten der Chips und Mitschnitte. Er läuft als eigenes Programm – neben dem Dienst oder ohne ihn –, und Windows fragt dafür einmal nach Administratorrechten."
    }

    fn detailed_ticks(&self) -> &'static str {
        "Zusätzlich"
    }

    fn detailed_load(&self) -> &'static str {
        "Last erzeugen"
    }

    /// "Im schlimmsten Fall" rather than a likelihood: nobody has measured
    /// one.
    fn detailed_load_risk(&self) -> &'static str {
        "Prozessor und Arbeitsspeicher werden für einen Teil des Laufs voll ausgelastet: Der Rechner wird warm, die Lüfter werden laut. Der Lauf dauert dann zwei Minuten statt einer."
    }

    fn detailed_firmware(&self) -> &'static str {
        "Firmware-Befehle senden"
    }

    fn detailed_firmware_risk(&self) -> &'static str {
        "Fragt die SMU des Prozessors nach ihrer Tabelle und ein nicht gelistetes ASUS-Notebook nach seinen Lüftern. Im schlimmsten Fall hängt der Rechner und muss neu gestartet werden."
    }

    fn detailed_registers(&self) -> &'static str {
        "Erweiterte Register lesen"
    }

    fn detailed_registers_risk(&self) -> &'static str {
        "Liest die Register des Speichercontrollers, die der Dienst nicht liest. Im schlimmsten Fall hängt der Rechner."
    }

    fn detailed_button(&self) -> &'static str {
        "Ausführlichen Bericht erzeugen …"
    }

    fn detailed_running(&self) -> &'static str {
        "Bericht läuft …"
    }

    /// The prompt first, then the length it measures.
    fn detailed_expect(&self, seconds: u32) -> &'static str {
        if seconds >= 120 {
            "Erst fragt Windows nach Administratorrechten, dann misst der Lauf etwa zwei Minuten."
        } else {
            "Erst fragt Windows nach Administratorrechten, dann misst der Lauf etwa eine Minute."
        }
    }

    /// Past its length the window still waits a minute, and the sentence
    /// says so rather than showing a full bar that does not end.
    fn detailed_progress(&self, elapsed: f64, seconds: u32) -> String {
        let clock = shared::run_clock(elapsed);
        if elapsed <= f64::from(seconds) {
            format!("{clock} von etwa {}", shared::run_clock(f64::from(seconds)))
        } else {
            format!(
                "{clock} – länger als erwartet. HardwareCockpit wartet noch bis zu einer Minute."
            )
        }
    }

    fn detailed_heading(&self) -> &'static str {
        "Das steht im ausführlichen Bericht"
    }

    fn detailed_privacy(&self) -> &'static str {
        "Ersetzt sind die Namen des Kontos, des Rechners und des Profilordners. Lies den Bericht trotzdem durch, bevor du ihn weitergibst – hier steht genau das, was in der Datei landet."
    }

    fn detailed_saved(&self) -> &'static str {
        "Ausführlicher Bericht gespeichert."
    }

    fn detailed_not_saved(&self) -> &'static str {
        "Ausführlicher Bericht nicht gespeichert."
    }

    fn detailed_failed(&self) -> &'static str {
        "Der ausführliche Bericht ließ sich nicht erzeugen."
    }

    fn detailed_ready(&self) -> &'static str {
        "Ausführlicher Bericht fertig."
    }

    fn detailed_ready_hint(&self) -> &'static str {
        "Er steht unter Einstellungen › Hardware-Bericht zum Lesen bereit."
    }

    fn detailed_show(&self) -> &'static str {
        "Anzeigen"
    }

    /// Why a detailed report did not come about (`detailed.rs`,
    /// "Failures"); `failed` in three forms.
    fn detailed_problem(&self, code: &str, exit_code: Option<i64>, no_file: bool) -> String {
        match code {
            "declined" => "Die Frage nach Administratorrechten wurde abgelehnt – es lief nichts.".to_owned(),
            "missing" => "Neben dem Fenster fehlt das Programm des Dienstes, das den Lauf macht. Eine Neuinstallation von HardwareCockpit legt es wieder dorthin.".to_owned(),
            "failed" => match exit_code {
                Some(0) if no_file => "Der Lauf endete, schrieb aber keinen Bericht: Das Programm des Dienstes ist älter als der ausführliche Bericht. Eine aktuelle Installation bringt ihn mit.".to_owned(),
                // The file would not have lain where it was asked for.
                Some(code) if code == i64::from(hwcockpit_ipc::report_exit::MISPLACED) => "Der Lauf hat keinen Bericht geschrieben: Der Ordner HardwareCockpit im Temp-Ordner deines Kontos führt über eine Verknüpfung an einen anderen Ort, und mit Administratorrechten schreibt HardwareCockpit dort nicht hin. Liegt dein Profil absichtlich hinter einer Verknüpfung, schreibt die Kommandozeile den Bericht in einen Ordner deiner Wahl: hwcockpit-cli report --detailed <Datei>.".to_owned(),
                Some(code) => format!("Der Lauf endete mit dem Code {code} und ohne Bericht."),
                None => "Windows hat das Programm des Dienstes nicht gestartet.".to_owned(),
            },
            "timeout" => "Der Lauf wurde nicht rechtzeitig fertig. Er läuft weiter und legt seinen Bericht im Temp-Ordner deines Kontos ab, unter HardwareCockpit.".to_owned(),
            "busy" => "Ein ausführlicher Bericht läuft schon. HardwareCockpit macht nur einen auf einmal.".to_owned(),
            "write_failed" => WRITE_FAILED.to_owned(),
            other => self.unknown_reason(other),
        }
    }

    /// What HardwareCockpit is, in one line under its name.
    fn info_lede(&self) -> &'static str {
        "Lüftersteuerung und Hardwareüberwachung für Windows"
    }

    /// What HardwareCockpit sends, in the head band. It says what holds and
    /// no more: the service has no network access at all (AGENTS.md, rule 7),
    /// and NF-010 allows no update check before 1.0 and leaves open whether
    /// one comes after it, so the sentence promises nothing either way.
    fn info_privacy(&self) -> &'static str {
        "HardwareCockpit sendet nichts: keine Telemetrie, keine Konten, keine Verbindung ins Internet."
    }

    /// The head band's verdict on the builds: all one, some apart, some
    /// unknown.
    fn info_verdict_good(&self) -> &'static str {
        "Alles passt zusammen"
    }

    fn info_verdict_good_why(&self) -> &'static str {
        "Fenster, Dienst und Kommandozeile sind derselbe Build."
    }

    fn info_verdict_apart(&self) -> &'static str {
        "Nicht alles passt zusammen"
    }

    fn info_verdict_unknown(&self) -> &'static str {
        "Nicht alles lässt sich vergleichen"
    }

    /// The button that takes the list as plain text, for a bug report.
    fn info_report_copy(&self) -> &'static str {
        "Für Fehlerbericht kopieren"
    }

    /// The card of how the service is reached (ADR-0110): what
    /// somebody needs who wants to reach the service from a program of their
    /// own. Called "Verbindung zum Dienst" since 2026-10-11.
    fn info_api(&self) -> &'static str {
        "Verbindung zum Dienst"
    }

    fn info_api_lede(&self) -> &'static str {
        "Fenster und Kommandozeile sprechen über diese Schnittstelle mit dem Dienst – und jedes andere Programm auf diesem Rechner kann das auch. Aus dem Netz ist sie nicht erreichbar."
    }

    fn info_api_pipe(&self) -> &'static str {
        "Named Pipe"
    }

    fn info_api_protocol(&self) -> &'static str {
        "Protokollversion"
    }

    fn info_api_docs(&self) -> &'static str {
        "Protokollbeschreibung"
    }

    /// What stands beside each of the three rights: whether this window's
    /// own session holds it, does not, or - the right to manage in a session
    /// that is not elevated - gets what needs it done by the prompt of
    /// Windows, one action at a time.
    fn info_api_held(&self) -> &'static str {
        "hat dieses Fenster"
    }

    fn info_api_not_held(&self) -> &'static str {
        "hat dieses Fenster nicht"
    }

    fn info_api_on_request(&self) -> &'static str {
        "auf Rückfrage von Windows"
    }

    /// What the mark that opens `info_api_others` stands beside.
    fn info_api_others_topic(&self) -> &'static str {
        "Andere Programme"
    }

    /// What each right allows, said as the rights are granted today
    /// (`crates/hwcockpitd/src/ipc/rights.rs`, `rights_of`).
    fn info_right_note(&self, right: Right) -> &'static str {
        match right {
            Right::Read => {
                "Messwerte, Zustand, Konfiguration und Protokoll lesen. Hat jedes Konto, das an diesem Rechner angemeldet ist."
            }
            Right::Operate => {
                "Profile wechseln, Ausgängen Kurven zuordnen, die Konfiguration speichern, kalibrieren, die Ausgänge ans BIOS abgeben. Haben Administratorkonten, auch ohne die Rückfrage von Windows."
            }
            Right::Manage => {
                "Notfallregel und Sicherheitseinstellungen ändern, die Protokollstufe setzen, gesicherte Stände zurückholen. Nur ein Administratorkonto, das die Rückfrage von Windows bestätigt hat."
            }
            Right::Unknown => NOT_KNOWN,
        }
    }

    /// What a third-party program gets: the rights of the account it runs
    /// under, and since ADR-0214 an approval for sensors of its own.
    fn info_api_others(&self) -> &'static str {
        "Ein anderes Programm bekommt die Rechte des Kontos, unter dem es läuft: Es kann lesen und unter einem Administratorkonto auch bedienen. Eigene Sensoren liefern darf es erst, wenn du es zulässt – die zugelassenen stehen in den Einstellungen unter „Programme mit eigenen Sensoren“."
    }

    fn info_window(&self) -> &'static str {
        "Fenster"
    }

    fn info_service(&self) -> &'static str {
        "Dienst"
    }

    /// "Protokollversion", because "Protokoll" alone is the log page.
    fn info_protocol(&self) -> &'static str {
        "Protokollversion"
    }

    /// Said where the window and the service are not the same version.
    fn info_apart(&self) -> &'static str {
        "Fenster und Dienst sind verschiedene Fassungen. Das muss nichts heißen – entscheidend ist die Protokollversion –, aber hier wurde eine Hälfte aktualisiert und die andere nicht."
    }

    /// The head of the list's column of commits.
    fn info_commit(&self) -> &'static str {
        "Commit"
    }

    /// Said under the list where the window's own commit ends in `-dirty`;
    /// the second sentence is ADR-0128's.
    fn info_dirty(&self) -> &'static str {
        "Gebaut aus einem Arbeitsbaum mit ungesicherten Änderungen – dieser Bau lässt sich aus dem Commit allein nicht wiederherstellen. Commit und Tag benennen ihn nicht, deshalb lässt er sich auch mit keinem anderen Build vergleichen."
    }

    /// Said where the build script found no checkout.
    fn info_no_commit(&self) -> &'static str {
        "Kein Checkout beim Bauen – welcher Stand das ist, sagt dieser Bau nicht."
    }

    /// The page's main card (ADR-0128). The few words a row says are written
    /// to stand after a name and a colon - "Dienst: älter als das Fenster" -,
    /// because they also make the verdict and the plain text.
    fn info_parts(&self) -> &'static str {
        "Komponenten"
    }

    fn info_part(&self) -> &'static str {
        "Komponente"
    }

    fn info_version(&self) -> &'static str {
        "Version"
    }

    /// The commit's day - never a build time (ADR-0128, ADR-0095).
    fn info_committed(&self) -> &'static str {
        "Stand vom"
    }

    fn info_check(&self) -> &'static str {
        "Abgleich"
    }

    fn info_cli(&self) -> &'static str {
        "Kommandozeile"
    }

    /// Said in place of everything the service would say, while it is gone.
    fn info_not_connected(&self) -> &'static str {
        "nicht verbunden"
    }

    /// How a program's build stands against the window's, in a few words.
    /// Two different commits that cannot be put in an order are still known
    /// not to be the same build, and are said as that.
    fn info_compared(&self, compared: crate::builds::Compared) -> &'static str {
        use crate::builds::{Compared, Why};
        match compared {
            Compared::Same => "derselbe Build wie das Fenster",
            Compared::Older => "älter als das Fenster",
            Compared::Newer => "neuer als das Fenster",
            Compared::Unknown(Why::SameDay | Why::Undated) => "anderer Build als das Fenster",
            Compared::Unknown(_) => "nicht vergleichbar",
        }
    }

    /// A program that answers and names no build: from before ADR-0128.
    fn info_build_unsaid(&self) -> &'static str {
        "nennt keinen Build"
    }

    /// Why the command line names none. The window cannot tell the two cases
    /// apart (`command_line_build` in `service.rs`), so the sentence names
    /// both.
    fn info_cli_unsaid_why(&self) -> &'static str {
        "Die Kommandozeile neben diesem Fenster hat ihren Build nicht genannt. So ist es, wenn sie fehlt oder aus der Zeit stammt, bevor sie das konnte."
    }

    fn info_window_dirty(&self) -> &'static str {
        "aus geändertem Arbeitsbaum gebaut"
    }

    fn info_window_unnamed(&self) -> &'static str {
        "ohne Checkout gebaut"
    }

    fn info_protocol_same(&self) -> &'static str {
        "Fenster und Dienst sprechen dieselbe"
    }

    fn info_protocol_apart(&self) -> &'static str {
        "Fenster und Dienst sprechen verschiedene"
    }

    /// The driver, which is the claim nobody can check from outside.
    fn info_driver_row(&self) -> &'static str {
        "Treiber PawnIO"
    }

    fn info_driver_usable(&self) -> &'static str {
        "nutzbar"
    }

    fn info_driver_unusable(&self) -> &'static str {
        "nicht erreichbar"
    }

    fn info_driver_lede(&self) -> &'static str {
        "HardwareCockpit bringt keinen eigenen Kerneltreiber mit. Geladen werden nur PawnIO-Module aus offiziellen Veröffentlichungen."
    }

    fn info_driver_none(&self) -> &'static str {
        "Der Dienst erreicht den Treiber nicht – welche Module liefen, sagt diese Seite dann nicht."
    }

    fn info_library(&self) -> &'static str {
        "PawnIOLib"
    }

    /// The row of one module the driver runs.
    fn info_module(&self, name: &str) -> String {
        format!("Modul {name}")
    }

    /// The schema version of the configuration the window holds.
    fn info_schema(&self) -> &'static str {
        "Konfigurationsschema"
    }

    /// What an embedded module is, and what a replaced one is not.
    fn info_embedded(&self) -> &'static str {
        "eingebettet, gegen seine im Bau hinterlegte Prüfsumme geprüft"
    }

    fn info_replaced(&self) -> &'static str {
        "durch eine Datei ersetzt"
    }

    fn info_replaced_why(&self) -> &'static str {
        "Eine Ersetzung hat keine hinterlegte Prüfsumme, gegen die sie geprüft werden könnte – das macht sie zur Ersetzung. Die Prüfsumme daneben hält fest, welche Bytes in den Treiber gingen, und ist kein Urteil darüber."
    }

    /// The head of the column of memory: the word the Windows Task Manager
    /// heads the same figure with, so that the page can be held against it.
    fn info_memory(&self) -> &'static str {
        "Arbeitsspeicher"
    }

    /// Which figure that is; the names in quotes are the Task Manager's own.
    fn info_memory_lede(&self) -> &'static str {
        "Arbeitsspeicher ist, was ein Prozess gerade für sich allein im Speicher hält – die Zahl, die der Task-Manager von Windows unter „Details“ als „Arbeitsspeicher (privater Arbeitssatz)“ zeigt."
    }

    /// Why a row that is no running process has no figure, said once behind
    /// its dash; the driver's covers its modules.
    fn info_memory_cli(&self) -> &'static str {
        "läuft nur bei Aufruf"
    }

    fn info_memory_driver(&self) -> &'static str {
        "im Kernel"
    }

    /// Why the service's row has no figure although the service answers:
    /// the window cannot tell the two reasons apart, so it gives both.
    fn info_memory_service_unsaid(&self) -> &'static str {
        "Der Dienst meldet nicht, wie viel Arbeitsspeicher er belegt. Das tut ein Dienst, der älter ist als dieses Fenster, und einer, dessen Windows die Zahl nicht nennt."
    }

    /// Why the window's figure is missing, by the answer's code. A code this
    /// build does not know, and no code at all, read as the plain failure.
    fn info_memory_why(&self, code: Option<&str>) -> &'static str {
        match code {
            Some("unsupported") => {
                "Dieses Windows nennt die Zahl nicht. Sie kam mit dem Update vom September 2023 für Windows 10 22H2 und Windows 11 22H2."
            }
            Some("refused") => "Windows hat die Frage nach dem Prozess abgelehnt.",
            Some("gone") => "Der Prozess war beendet, bevor er gefragt werden konnte.",
            _ => "Windows hat die Zahl nicht herausgegeben.",
        }
    }

    /// Where the files are, as text - this window opens no folders.
    fn info_places(&self) -> &'static str {
        "Dateien"
    }

    fn info_places_why(&self) -> &'static str {
        "Dieses Fenster hat keinen Weg zum Dateisystem. Es zeigt den Pfad und kopiert ihn."
    }

    fn info_config_file(&self) -> &'static str {
        "Konfiguration"
    }

    fn info_log_folder(&self) -> &'static str {
        "Protokolldateien"
    }

    fn info_ui_file(&self) -> &'static str {
        "Fenstereinstellungen"
    }

    fn info_docs(&self) -> &'static str {
        "Dokumentation"
    }

    fn info_docs_where(&self) -> &'static str {
        "Die Dokumentation liegt nicht in der Installation, sondern im Quellcode-Repository von HardwareCockpit. Der Pfad gilt dort."
    }

    fn info_docs_online(&self) -> &'static str {
        "Die Dokumentation liegt nicht in der Installation, sondern im Repository von HardwareCockpit auf GitHub. Ein Klick auf die Adresse öffnet sie im Browser."
    }

    /// The card of the Windows the service runs on (ADR-0210).
    fn info_windows(&self) -> &'static str {
        "Windows"
    }

    fn info_windows_version(&self) -> &'static str {
        "Version"
    }

    fn info_windows_firmware(&self) -> &'static str {
        "Firmware"
    }

    fn info_windows_secure_boot(&self) -> &'static str {
        "Secure Boot"
    }

    fn info_windows_integrity(&self) -> &'static str {
        "Speicherintegrität"
    }

    fn info_windows_blocklist(&self) -> &'static str {
        "Sperrliste anfälliger Treiber"
    }

    fn info_windows_up(&self) -> &'static str {
        "Läuft seit"
    }

    /// Named after what it takes, so that it is not a second "Für
    /// Fehlerbericht kopieren" beside the band's.
    fn info_windows_copy(&self) -> &'static str {
        "Windows-Angaben kopieren"
    }

    /// Where the service says nothing of it - one from before 2026-10-25.
    fn info_windows_none(&self) -> &'static str {
        "Der Dienst nennt kein Windows – er ist älter als diese Angabe."
    }

    /// A switch of Windows as the card says it; what Windows did not say, as
    /// such.
    fn windows_switch(&self, on: Option<bool>) -> &'static str {
        match on {
            None => "keine Angabe",
            Some(true) => "an",
            Some(false) => "aus",
        }
    }

    /// The firmware Windows was started by.
    fn windows_firmware(&self, code: &str) -> &'static str {
        match code {
            "uefi" => "UEFI",
            "bios" => "BIOS",
            _ => "unbekannt",
        }
    }

    /// How long Windows has run: "3 T 4 h", under a day as `duration` says
    /// it.
    fn windows_up(&self, seconds: u64) -> String {
        let days = seconds / 86_400;
        if days < 1 {
            return self.duration(seconds);
        }
        format!("{days} T {} h", (seconds % 86_400) / 3600)
    }

    /// The licences, which are an obligation and not a courtesy.
    fn info_licences(&self) -> &'static str {
        "Lizenzen"
    }

    /// The notice read before the setup, to be read again (ADR-0286).
    fn info_notice(&self) -> &'static str {
        "Was HardwareCockpit mit der Hardware tun kann"
    }

    fn info_own_licence(&self) -> &'static str {
        "HardwareCockpit steht unter der Mozilla Public License 2.0. Der vollständige Text liegt als LICENSE neben dem Programm."
    }

    fn info_notices_lede(&self) -> &'static str {
        "Mitgeliefert, vorausgesetzt oder teilweise übernommen – mit dem, was jedes davon ist:"
    }

    fn info_packages(&self) -> &'static str {
        "Jedes Rust-Paket, dessen Code in das Programm gelangt, steht mit vollständigem Lizenztext in third-party.md neben dem Programm. Diese Liste wird beim Bauen erzeugt."
    }

    fn info_texts_local(&self) -> &'static str {
        "Alle Lizenztexte liegen in der Installation. Ein Verweis ins Netz wäre keine Erfüllung."
    }

    /// The posts of `THIRD-PARTY-NOTICES`, in its order (ADR-0095): written
    /// out here and not read from the file, which is a licence document and
    /// not a data source. The two are held together by a test
    /// (`the_licences_are_the_posts_of_the_notices` in `pages/info/licences.rs`).
    fn info_notices(&self) -> &'static [super::Notice] {
        &NOTICES
    }

    fn watched_title(&self) -> &'static str {
        "Was die Notfallregeln überwachen"
    }

    fn watched_lede(&self) -> &'static str {
        "Erreicht eines dieser Teile die genannte Temperatur und bleibt zehn Sekunden dort, laufen alle geregelten Lüfter auf 100 %."
    }

    fn watched_entry(&self, at: &str) -> String {
        format!("Notfallregel ab {at}")
    }

    fn watched_with_processor(&self) -> &'static str {
        "über die Notfallregel des Prozessors"
    }

    fn watched_no_reading(&self) -> &'static str {
        "ohne Messwert – keine Notfallregel überwacht es"
    }

    fn watched_no_rule(&self) -> &'static str {
        "ohne Notfallregel – HardwareCockpit übernimmt deshalb keinen Lüfter"
    }

    fn watched_processor(&self) -> &'static str {
        "Prozessor"
    }

    fn watched_foot(&self) -> &'static str {
        "Keine Notfallregel überwacht Spannungswandler, Chipsatz, Arbeitsspeicher, Gehäuse und alles, was hier nicht steht. Eine Kurve an einem solchen Sensor schützt nur so weit, wie sie selbst reicht."
    }

    // The first-run setup.

    fn setup_title(&self) -> &'static str {
        "Ersteinrichtung"
    }

    fn step_done(&self) -> &'static str {
        "abgeschlossen"
    }

    fn step_current(&self) -> &'static str {
        "aktueller Schritt"
    }

    fn step_todo(&self) -> &'static str {
        "noch offen"
    }

    fn run_setup(&self) -> &'static str {
        "Einrichtung starten"
    }

    fn run_setup_why(&self) -> &'static str {
        "Die Ersteinrichtung noch einmal durchlaufen."
    }

    fn back(&self) -> &'static str {
        "Zurück"
    }

    fn next(&self) -> &'static str {
        "Weiter"
    }

    fn setup_later(&self) -> &'static str {
        "Einrichtung später fortsetzen"
    }

    fn notice_title(&self) -> &'static str {
        "Bevor du fortfährst"
    }

    fn notice_paragraphs(&self) -> [&'static str; 4] {
        [
            "HardwareCockpit liest die Hardware dieses Rechners und kann Lüfter und Pumpen steuern. Nach der Installation steuert es nichts: Jeder Lüfter bleibt beim BIOS, bis du ihm eine Kurve zuweist.",
            "HardwareCockpit ist eine frühe Entwicklungsversion. Viele Chips, Karten und Geräte sind noch nicht auf echter Hardware geprüft; das Fenster kennzeichnet sie als „ungeprüft“. Eine falsche Einstellung oder ein Fehler im Programm kann dazu führen, dass ein Lüfter oder eine Pumpe zu langsam läuft oder stehen bleibt. Bauteile können dadurch zu heiß werden und Schaden nehmen.",
            "HardwareCockpit gibt die Lüfter an das BIOS zurück, wenn es beendet wird, abstürzt oder hängt. Eine Garantie ist das nicht. Behalte die Temperaturen im Blick, solange du eine neue Einstellung ausprobierst.",
            "HardwareCockpit wird unentgeltlich und ohne Gewähr bereitgestellt (Mozilla Public License 2.0, Abschnitte 6 und 7), soweit das Gesetz das zulässt.",
        ]
    }

    fn notice_understood(&self) -> &'static str {
        "Verstanden"
    }

    fn hardware_title(&self) -> &'static str {
        "Das steckt in deinem Rechner"
    }

    fn hardware_lede(&self) -> &'static str {
        "HardwareCockpit hat einmal nachgesehen. Gefunden heißt: Der Chip ist bekannt und HardwareCockpit weiß, wie man mit ihm redet. Alles andere wird höchstens gelesen – angesteuert wird nur, was sicher erkannt ist."
    }

    fn hardware_foot(&self) -> &'static str {
        "Warum so vorsichtig? Auf einen Chip, den HardwareCockpit nicht sicher kennt, wird grundsätzlich nicht geschrieben. Ein falscher Wert in einem Register kann einen Lüfter dauerhaft abschalten – und das merkt man erst, wenn es zu spät ist."
    }

    fn setup_blocked(&self) -> &'static str {
        "Hier geht es noch nicht weiter: HardwareCockpit übernimmt auf diesem Rechner keinen Lüfter – auch nicht zum Kalibrieren."
    }

    fn found(&self) -> &'static str {
        "Gefunden und nutzbar"
    }

    fn found_read_only(&self) -> &'static str {
        "Gefunden, nur lesbar"
    }

    fn not_found(&self) -> &'static str {
        "Nicht gefunden – und warum"
    }

    fn nothing_missing(&self) -> &'static str {
        "Nichts, was HardwareCockpit kennt, fehlt."
    }

    fn driver_why(&self) -> &'static str {
        "Der geprüfte Treiber, über den HardwareCockpit den Mainboard-Chip erreicht."
    }

    fn chip_read_write(&self) -> &'static str {
        "lesen und schreiben"
    }

    fn chip_read_only(&self) -> &'static str {
        "nur lesen"
    }

    fn simulator_why(&self) -> &'static str {
        "Ein nachgebildeter Mainboard-Chip mit einem Temperaturfühler und einem Lüfter. Er steht für echte Hardware, solange keine erkannt ist – ein echter Lüfter wird damit nicht geregelt."
    }

    fn read_only_port_why(&self) -> &'static str {
        "Diesen Ausgang darf dieser Stand nur lesen: Das Schreiben ist für seinen Chip noch nicht geprüft. Er bleibt beim BIOS."
    }

    fn setup_calibrate_lede(&self) -> &'static str {
        "HardwareCockpit fährt jeden Ausgang einmal von 100 % bis zum Stillstand herunter und wieder an. Dabei lernt es, ab wie viel Prozent ein Lüfter anläuft, wann er wieder stehen bleibt und welche Drehzahl zu welcher Leistung gehört – die Kennlinie. Ohne sie müsste HardwareCockpit raten, und raten tut es nicht."
    }

    fn setup_loud(&self) -> &'static str {
        "Die Lüfter drehen dabei nacheinander hörbar hoch und bleiben zwischendurch stehen. Das dauert je Ausgang einige Minuten."
    }

    fn calibrate_safe(&self) -> &'static str {
        "Du kannst jederzeit abbrechen. Der Lüfter geht dann sofort zu seiner vorherigen Regelung zurück – nichts bleibt in einem halben Zustand stehen."
    }

    fn stop_measuring(&self) -> &'static str {
        "Messung abbrechen"
    }

    fn no_tachometer(&self) -> &'static str {
        "Der Dienst meldet keinen Drehzahlsensor. Ohne Tachosignal lässt sich nichts messen."
    }

    fn port(&self) -> &'static str {
        "Ausgang"
    }

    fn role(&self) -> &'static str {
        "Rolle"
    }

    fn measured_by(&self) -> &'static str {
        "Gemessen an"
    }

    fn starts_from(&self) -> &'static str {
        "Läuft an ab"
    }

    fn stops_from(&self) -> &'static str {
        "Bleibt stehen bei"
    }

    fn characteristic(&self) -> &'static str {
        "Kennlinie"
    }

    fn port_waiting(&self) -> &'static str {
        "wartet"
    }

    fn port_measuring(&self) -> &'static str {
        "wird kalibriert"
    }

    fn port_measured(&self) -> &'static str {
        "kalibriert"
    }

    fn port_skipped(&self) -> &'static str {
        "übersprungen"
    }

    fn port_failed(&self) -> &'static str {
        "ohne Ergebnis"
    }

    fn port_pump(&self) -> &'static str {
        "Pumpe, nicht kalibriert"
    }

    fn port_card(&self) -> &'static str {
        "bei der Karte, ohne Kalibrierung"
    }

    fn choose_tachometer(&self) -> &'static str {
        "Drehzahlsensor wählen …"
    }

    fn paired(&self) -> &'static str {
        "gekoppelt"
    }

    fn suggested(&self) -> &'static str {
        "vom Chip vorgeschlagen"
    }

    fn suggested_by_device(&self) -> &'static str {
        "vom Gerät vorgeschlagen"
    }

    fn identified(&self) -> &'static str {
        "erkannt"
    }

    fn measure_again(&self) -> &'static str {
        "Erneut messen"
    }

    fn include(&self) -> &'static str {
        "Doch kalibrieren"
    }

    fn include_pump(&self) -> &'static str {
        "Doch regeln"
    }

    fn skip(&self) -> &'static str {
        "Überspringen"
    }

    fn calibration_starting(&self) -> &'static str {
        "Wird gestartet …"
    }

    fn failed_why(&self) -> &'static str {
        "Erneut messen oder überspringen – vorher geht es nicht weiter."
    }

    fn no_tachometer_chosen(&self) -> &'static str {
        "Kein Drehzahlsensor gewählt – ohne ihn lässt sich dieser Ausgang nicht kalibrieren."
    }

    fn pump_ruled_out_why(&self) -> &'static str {
        "Die Antwort wird zu diesem Ausgang gespeichert. Hängt dort doch eine Pumpe, gib ihr die Rolle „Pumpe“ – dann wird sie nie kalibriert und läuft nie auf 0 %."
    }

    fn pump_ruled_out_confirm(&self) -> &'static str {
        "Hier hängt keine Pumpe – messen"
    }

    /// Said under "Hier hängt keine Pumpe – messen" where the session lacks the right: the
    /// command line run elevated says it, and the measuring goes on
    /// (ADR-0263).
    fn needs_manage_no_pump(&self) -> &'static str {
        "Zu sagen, dass hier keine Pumpe hängt, braucht das Recht „Verwalten“: Windows fragt dafür einmal nach Administratorrechten."
    }

    /// Said under the roles where a pump's may be taken off by a session
    /// without the right: the command line run elevated takes it off at
    /// once (ADR-0263).
    fn needs_manage_pump_role(&self) -> &'static str {
        "Die Rolle „Pumpe“ abzunehmen braucht das Recht „Verwalten“: Windows fragt dafür einmal nach Administratorrechten, und die Rolle ist sofort abgenommen."
    }

    fn role_why(&self) -> &'static str {
        "Die Rolle entscheidet, welcher Kurve ein Lüfter folgt: CPU-Kühler und Radiatoren richten sich nach dem Prozessor, Gehäuselüfter nach der Luft im Gehäuse. Vorn, hinten, oben und seitlich ist für die Regelung dasselbe – Gehäuse. Ohne Rolle folgt ein Lüfter der CPU-Kurve. Eine Pumpe wird nicht kalibriert und läuft fest auf 100 %, außer du gibst in Schritt 3 frei, dass sie der Temperatur folgt."
    }

    fn which_fan(&self) -> &'static str {
        "Welcher Lüfter dreht gerade?"
    }

    fn fan_name(&self) -> &'static str {
        "Name"
    }

    fn fan_name_suggestions(&self) -> [&'static str; 6] {
        [
            "CPU-Kühler",
            "Hecklüfter",
            "Gehäuse vorne",
            "Gehäuse oben",
            "Radiator",
            "Seitenteil",
        ]
    }

    fn names_later(&self) -> &'static str {
        "Namen lassen sich später jederzeit ändern."
    }

    fn spin_again(&self) -> &'static str {
        "Noch einmal hochdrehen"
    }

    fn spin_again_why(&self) -> &'static str {
        "Dreht diesen Lüfter noch einmal kurz hoch, damit du hörst, welcher es ist – und prüft dabei, an welchem Drehzahlsensor er hängt."
    }

    fn calibration_plot(&self) -> &'static str {
        "Drehzahl über Leistung"
    }

    fn measure_all(&self) -> &'static str {
        "Lüfter kalibrieren"
    }

    fn step2_hint(&self) -> &'static str {
        "„Weiter“ wird frei, sobald jeder Ausgang kalibriert oder übersprungen ist; eine Pumpe zählt ohne Messung. Geregelt werden die kalibrierten Ausgänge und die Pumpen."
    }

    fn skipped_why(&self) -> &'static str {
        "Übersprungene Ausgänge bleiben beim BIOS – HardwareCockpit regelt sie nicht."
    }

    fn preset_title(&self) -> &'static str {
        "Wie soll dein Rechner klingen?"
    }

    fn preset_lede(&self) -> &'static str {
        "Eine Voreinstellung ist ein fertiger Satz Kurven für alle Lüfter – also die Regel, welche Temperatur welche Leistung auslöst. Sie ist nur der Startpunkt: Jeden einzelnen Lüfter kannst du danach anders einstellen."
    }

    fn recommended_tag(&self) -> &'static str {
        "empfohlen"
    }

    fn no_temperature(&self) -> &'static str {
        "Der Dienst meldet keinen Temperaturfühler. Ohne ihn kann keine Kurve regeln."
    }

    fn preset_follows(&self) -> &'static str {
        "Richtet sich nach"
    }

    fn preset_follows_why(&self) -> &'static str {
        "Die Temperatur, nach der CPU-Kühler, Radiatoren, Lüfter ohne Rolle und eine freigegebene Pumpe regeln. Vorgeschlagen ist ein Prozessorfühler, wenn es einen gibt – ändern kannst du das hier und später je Kurve."
    }

    fn case_follows(&self) -> &'static str {
        "Gehäuselüfter richten sich nach"
    }

    fn case_follows_why(&self) -> &'static str {
        "Die Temperatur der Luft im Gehäuse. Vorgeschlagen ist der Systemfühler des Mainboards, wenn der Chip einen so nennt – sonst derselbe Fühler wie für die CPU."
    }

    fn pump_curve(&self) -> &'static str {
        "Pumpe nach Temperatur regeln"
    }

    fn pump_curve_why(&self) -> &'static str {
        "Ohne Haken läuft die Pumpe in jeder Voreinstellung fest auf 100 %. Mit Haken folgt sie der Temperatur für CPU und Radiator und läuft nie unter 60 %. Ob 60 % für deine Pumpe reichen, steht in ihrem Datenblatt – setz den Haken nur, wenn du das weißt."
    }

    fn preset_floor(&self) -> &'static str {
        "Die niedrigste Stufe jeder Voreinstellung liegt bei 20 %, und kalibrierte Lüfter bleiben über ihrem Anlaufpunkt. Stehen bleibt nur ein Lüfter, den du auf seiner Karte stillstehen lässt – unter dem Stopp, den seine Kalibrierung gemessen hat."
    }

    fn preset_profiles(&self) -> &'static str {
        "Angelegt werden alle drei als Profile; aktiv ist das gewählte. Die übrigen zwei bleiben für später."
    }

    fn preset_fall_shared(&self) -> &'static str {
        "Der Abfall gehört zum Ausgang und gilt in allen drei Profilen."
    }

    fn without_preset(&self) -> &'static str {
        "Ohne Voreinstellung beginnen"
    }

    fn without_preset_why(&self) -> &'static str {
        "Ohne Voreinstellung regelt HardwareCockpit nichts, und die Einrichtung meldet sich beim nächsten Start wieder."
    }

    fn preset_apply(&self) -> &'static str {
        "Übernehmen und weiter"
    }

    fn done_title(&self) -> &'static str {
        "Fertig – ab jetzt regelt HardwareCockpit"
    }

    fn done_title_held(&self) -> &'static str {
        "Gespeichert – geregelt wird noch nicht"
    }

    fn done_title_waiting(&self) -> &'static str {
        "Gespeichert – der Dienst übernimmt"
    }

    fn done_lede(&self) -> &'static str {
        "Deine Lüfter folgen ab sofort den Kurven, die aus der Kalibrierung und der Voreinstellung entstanden sind. Nichts davon ist endgültig."
    }

    fn done_lede_held(&self) -> &'static str {
        "Die Kurven und Profile sind gespeichert. Übernehmen darf HardwareCockpit die Lüfter erst, wenn seine Schutzfunktionen laufen – bis dahin bleiben sie beim BIOS."
    }

    fn done_lede_waiting(&self) -> &'static str {
        "Die Kurven aus der Kalibrierung und der Voreinstellung sind gespeichert. Sobald der Dienst meldet, dass er nach ihnen regelt, steht es hier. Nichts davon ist endgültig."
    }

    fn set_up(&self) -> &'static str {
        "Das ist jetzt eingerichtet"
    }

    fn card_port_kept(&self) -> &'static str {
        "Die Karte regelt diese Lüfter selbst – eine Kalibrierung brauchen sie nicht."
    }

    fn pumps_run_why(&self) -> &'static str {
        "Nicht kalibriert, und nie im Stillstand – das hält der Dienst fest, gleich was eine Kurve sagt. Anders einstellen geht je Profil in der Übersicht."
    }

    fn calibrated_fans_why(&self) -> &'static str {
        "Sie laufen nie unter ihrem Anlaufpunkt – dort, wo sie aus dem Stand sicher angehen. Ein Lüfter, den du auf seiner Karte stillstehen lässt, hält stattdessen unter seinem gemessenen Stopp an."
    }

    fn handback_title(&self) -> &'static str {
        "Die Rückgabe ans BIOS ist bereit"
    }

    fn handback_why(&self) -> &'static str {
        "Hält der Dienst an oder stürzt er ab, bekommt das BIOS die Lüfter zurück. Kein Ausgang bleibt auf einem Wert stehen, den niemand mehr regelt."
    }

    fn keep_it(&self) -> &'static str {
        "Damit es so bleibt"
    }

    fn autostart_where(&self) -> &'static str {
        "Autostart stellst du unter Einstellungen oder im Menü des HardwareCockpit-Symbols neben der Uhr ein. Das Fenster zu schließen beendet HardwareCockpit nicht – das Programm läuft im Infobereich weiter und zeigt dort die wärmste Temperatur."
    }

    fn setup_again(&self) -> &'static str {
        "Einrichtung noch einmal durchlaufen"
    }

    fn next_stop(&self) -> &'static str {
        "Nächster Halt: die Übersicht."
    }

    fn finish(&self) -> &'static str {
        "Fertig"
    }

    fn setup_step_of(&self, step: u8, total: u8) -> String {
        format!("Ersteinrichtung, Schritt {step} von {total}")
    }

    fn device_offers(&self, sensors: usize, controls: usize) -> String {
        let s = if sensors == 1 {
            "1 Sensor".to_owned()
        } else {
            format!("{sensors} Sensoren")
        };
        let c = if controls == 1 {
            "1 Ausgang".to_owned()
        } else {
            format!("{controls} Ausgänge")
        };
        format!("{s}, {c}")
    }

    fn found_totals(&self, sensors: usize, controls: usize) -> String {
        format!("Gefunden wurden {}.", self.device_offers(sensors, controls))
    }

    fn port_of(&self, index: usize, total: usize) -> String {
        format!("Ausgang {index} von {total}")
    }

    fn measuring_at(&self, duty: f64, rpm: Option<f64>) -> String {
        let speed = rpm.map_or_else(|| "–".to_owned(), |rpm| format!("{} rpm", rpm.round()));
        format!("Misst gerade bei {duty:.0} % · {speed}")
    }

    fn which_fan_why(&self, port: &str, turning: bool) -> String {
        let when = if turning {
            format!("Gerade läuft {port}.")
        } else {
            format!("Eben lief {port}.")
        };
        format!(
            "{when} Der Chip weiß nicht, wo dieser Lüfter im Gehäuse sitzt – aber du hörst es. Gib ihm einen Namen, dann heißt er später so, wie du ihn kennst."
        )
    }

    fn preset_character(&self, preset: &str) -> &'static str {
        match preset {
            "leise" => "Lüfter laufen träge an und regeln langsam ab – kein Auf und Ab.",
            "ausgewogen" => {
                "Reagiert zügig auf Lastspitzen und bleibt im Leerlauf ruhig. Guter Startpunkt, wenn du dich nicht entscheiden willst."
            }
            "leistung" => {
                "Folgt der Temperatur sofort – unter Last deutlich hörbar. Sinnvoll beim Übertakten oder bei langen Videoexporten."
            }
            _ => "",
        }
    }

    fn preset_facts(
        &self,
        low: [f64; 2],
        highest: f64,
        hysteresis: f64,
        fall: Option<f64>,
    ) -> [String; 4] {
        [
            format!(
                "Bis {} höchstens {} %",
                self.locale.temperature(low[0], Places::to(2)),
                shared::decimal(&self.locale, low[1])
            ),
            format!(
                "Volle Leistung ab {}",
                self.locale.temperature(highest, Places::to(2))
            ),
            format!(
                "Hysterese {}",
                self.locale.temperature_delta(hysteresis, Places::to(2))
            ),
            fall.map_or_else(
                || format!("{} ohne Grenze", self.control_fall()),
                |fall| {
                    format!(
                        "{} in {} s von 100 auf 0 %",
                        self.control_fall(),
                        shared::decimal(&self.locale, fall)
                    )
                },
            ),
        ]
    }

    fn preset_cards_show(&self, shown: &str, others: &[&str]) -> String {
        let rest: Vec<&str> = others.iter().map(|role| self.role_name(role)).collect();
        let verb = if rest.len() == 1 {
            "bekommt"
        } else {
            "bekommen"
        };
        format!(
            "Die Karten zeigen die Kurve für {}. {} {verb} eine eigene, nach derselben Voreinstellung.",
            self.role_name(shown),
            listed(&rest)
        )
    }

    fn preset_follows_beside_case(&self, roles: &[&str]) -> String {
        let named: Vec<&str> = roles
            .iter()
            .filter(|role| **role != "case")
            .map(|role| self.role_name(role))
            .collect();
        if let [one] = named.as_slice() {
            format!("{one} richtet sich nach")
        } else {
            format!("{} richten sich nach", listed(&named))
        }
    }

    fn done_holding(&self, said: &str) -> String {
        format!("Der Dienst meldet: {said}.")
    }

    /// The noun follows the whole, the verb the part: "1 von 1 Ausgang wird
    /// geregelt", "1 von 3 Ausgängen wird geregelt", "2 von 3 Ausgängen
    /// werden geregelt".
    fn regulated_ports(&self, regulated: usize, total: usize) -> String {
        let outputs = if total == 1 { "Ausgang" } else { "Ausgängen" };
        let verb = if regulated == 1 { "wird" } else { "werden" };
        format!("{regulated} von {total} {outputs} {verb} geregelt")
    }

    fn curves_created(&self, roles: &[&str], leading: &str, case_sensor: &str) -> String {
        if roles.len() <= 1 {
            let sensor = if roles.first() == Some(&"case") {
                case_sensor
            } else {
                leading
            };
            return format!(
                "Drei Kurven angelegt, je eine für „Leise“, „Ausgewogen“ und „Leistung“. Alle richten sich nach {sensor}."
            );
        }
        let names: Vec<&str> = roles.iter().map(|role| self.role_name(role)).collect();
        let head = format!(
            "{} Kurven angelegt, je Voreinstellung eine für {}.",
            roles.len() * 3,
            listed(&names)
        );
        let by_leading: Vec<&str> = roles
            .iter()
            .filter(|role| **role != "case")
            .map(|role| self.role_name(role))
            .collect();
        if !roles.contains(&"case") {
            return format!("{head} Alle richten sich nach {leading}.");
        }
        format!(
            "{head} Die für {} richten sich nach {leading}, die für Gehäuse nach {case_sensor}.",
            listed(&by_leading)
        )
    }

    fn pumps_run(&self, count: usize, curve: bool) -> String {
        let which = if count == 1 {
            "Die Pumpe".to_owned()
        } else {
            format!("{count} Pumpen")
        };
        if curve {
            let follow = if count == 1 { "folgt" } else { "folgen" };
            format!("{which} {follow} der Temperatur, nie unter 60 %")
        } else {
            let verb = if count == 1 { "läuft" } else { "laufen" };
            format!("{which} {verb} fest auf 100 %")
        }
    }

    fn profile_active(&self, name: &str) -> String {
        format!("Profil „{name}“ ist aktiv")
    }

    fn calibrated_fans(&self, count: usize) -> String {
        format!("{count} Lüfter kalibriert")
    }

    fn pass_down(&self) -> &'static str {
        "abwärts"
    }

    fn pass_up(&self) -> &'static str {
        "aufwärts"
    }

    fn measured_table(&self) -> &'static str {
        "Messpunkte als Tabelle"
    }

    fn output_duty(&self) -> &'static str {
        "Leistung"
    }

    fn setup_steps(&self) -> [&'static str; 4] {
        [
            "Hardware erkennen",
            "Lüfter kalibrieren",
            "Voreinstellung wählen",
            "Fertig",
        ]
    }

    fn release_all_why_palette(&self) -> &'static str {
        "Ohne Rückfrage: Das BIOS regelt sofort jeden Ausgang, bis du die Regelung wieder aufnimmst."
    }

    /// The receipt of every output handed over (ADR-0244), which carries
    /// "Regelung wieder aufnehmen": done, not asked - one press stops every
    /// curve on the machine, so the receipt says it at once. And it holds
    /// for this run of the service only - a restart regulates again, which
    /// somebody would otherwise hunt for when the fans turn differently.
    fn released_all(&self) -> &'static str {
        "Alle Ausgänge ans BIOS übergeben."
    }

    fn released_all_why(&self) -> &'static str {
        "HardwareCockpit misst weiter und regelt nichts, bis du die Regelung wieder aufnimmst – oder bis der Dienst neu startet."
    }

    /// A failure that stays until it is closed: it can be started from any
    /// page, and most of them would say nothing else about it.
    fn release_not_done(&self) -> &'static str {
        "Nicht ans BIOS übergeben."
    }

    fn service_stop_why_palette(&self) -> &'static str {
        "Fragt erst. Danach regelt das BIOS alle Lüfter, und HardwareCockpit überwacht nichts mehr, bis der Dienst wieder gestartet wird."
    }

    fn service_stop_title(&self) -> &'static str {
        "Dienst beenden?"
    }

    /// The fans first, then what goes with the service: the emergency rule,
    /// the alarms and the readings are all the service's.
    fn service_stop_what(&self) -> &'static str {
        "Alle Lüfter gehen sofort ans BIOS zurück. HardwareCockpit regelt dann nichts mehr und überwacht nichts mehr: keine Notfallregel, keine Alarme, keine Messwerte."
    }

    /// Where the machine has no output HardwareCockpit may write: the fans never
    /// left the BIOS, and what stopping takes away is the watching.
    fn service_stop_what_measuring(&self) -> &'static str {
        "HardwareCockpit überwacht dann nichts mehr: keine Notfallregel, keine Alarme, keine Messwerte. Die Lüfter regelt auf diesem Rechner ohnehin das BIOS; für sie ändert sich nichts."
    }

    /// For how long, and the way back: the button the connection panel
    /// offers once the service is gone.
    fn service_stop_until(&self) -> String {
        format!(
            "Das bleibt so, bis der Dienst wieder gestartet wird. Dieses Fenster bietet dafür dann „{}“ an.",
            self.service_start()
        )
    }

    /// The other thing somebody may have meant, by the name the window gives
    /// it.
    fn service_stop_not_release(&self) -> String {
        format!(
            "Sollen nur die Lüfter ans BIOS gehen, nimm stattdessen „{}“ auf der Seite „{}“: Dabei läuft der Dienst weiter und misst weiter.",
            self.release_all(),
            self.control()
        )
    }

    fn service_stop_do(&self) -> &'static str {
        "Dienst beenden"
    }

    /// The button once the service is reported stopped and the window is
    /// still connected.
    fn service_stop_parting(&self) -> &'static str {
        "Dienst beendet – trennt …"
    }

    /// Why the service was not stopped, said in the dialog; the codes and
    /// the shape are `service_start_refusal`'s.
    fn service_stop_refusal(&self, code: &str) -> String {
        match code {
            "declined" => format!("{ELEVATION_DECLINED} Beendet wurde nichts."),
            "timeout" => "Die Kommandozeile ist nicht rechtzeitig fertig geworden. Ob der Dienst beendet ist, zeigt dieses Fenster von selbst: Es verliert dann die Verbindung.".to_owned(),
            "cli_missing" => format!("Der Dienst wurde nicht beendet. {CLI_MISSING}"),
            "elevated_failed" | "unreachable" => "Der Dienst ließ sich nicht beenden. Warum, kann dieses Fenster nicht sehen. Solange es verbunden ist, läuft der Dienst weiter; beenden lässt er sich auch in den Windows-Diensten.".to_owned(),
            "internal_error" => "Das Beenden ist in diesem Programm selbst gescheitert, nicht am Dienst (interner Fehler). Beenden lässt er sich auch in den Windows-Diensten.".to_owned(),
            other => format!("Das Beenden ist gescheitert. {}", self.unknown_reason(other)),
        }
    }

    /// The mirror of `SERVICE_RUNS_SILENT`: Windows answers "stopped" for a
    /// service that was not running as well.
    fn service_stop_still_connected(&self) -> &'static str {
        "Windows meldet den Dienst als beendet – dieses Fenster ist aber weiter verbunden. Was ihm antwortet, läuft dann nicht als Windows-Dienst, sondern etwa in einer Konsole, und wurde nicht beendet."
    }

    fn service_restart_title(&self) -> &'static str {
        "Dienst neu starten?"
    }

    fn service_restart_what(&self) -> &'static str {
        "Der Dienst wird beendet und gleich wieder gestartet. Für den Moment dazwischen steuert das BIOS alle Lüfter, und HardwareCockpit regelt und überwacht nicht."
    }

    fn service_restart_what_measuring(&self) -> &'static str {
        "Der Dienst wird beendet und gleich wieder gestartet. Für den Moment dazwischen überwacht HardwareCockpit nichts: keine Notfallregel, keine Alarme, keine Messwerte. Die Lüfter regelt auf diesem Rechner ohnehin das BIOS."
    }

    fn service_restart_after(&self) -> &'static str {
        "Danach regelt er wieder nach dem aktiven Profil – auch wenn vorher alles ans BIOS übergeben war. Dieses Fenster verbindet sich von selbst neu."
    }

    fn service_restart_after_measuring(&self) -> &'static str {
        "Danach misst und überwacht er wieder. Dieses Fenster verbindet sich von selbst neu."
    }

    fn service_restart_do(&self) -> &'static str {
        "Dienst neu starten"
    }

    /// The codes and the shape of each sentence are `service_stop_refusal`'s;
    /// where it failed the window cannot tell which half did.
    fn service_restart_refusal(&self, code: &str) -> String {
        match code {
            "declined" => format!("{ELEVATION_DECLINED} Neu gestartet wurde nichts."),
            "timeout" => "Die Kommandozeile ist nicht rechtzeitig fertig geworden. Ob der Dienst läuft, zeigt die Seite „Dienst“: Sie fragt Windows weiter.".to_owned(),
            "cli_missing" => format!("Der Dienst wurde nicht neu gestartet. {CLI_MISSING}"),
            "service_held" => format!("Der Dienst wurde beendet, hat sich nach dem Start aber gleich wieder beendet: {SERVICE_HELD}"),
            "elevated_failed" | "unreachable" => "Der Neustart ist gescheitert. Warum, kann dieses Fenster nicht sehen – möglich ist auch, dass der Dienst beendet wurde und sich nicht wieder starten ließ. Ob er läuft, zeigt die Seite „Dienst“.".to_owned(),
            "internal_error" => "Der Neustart ist in diesem Programm selbst gescheitert, nicht am Dienst (interner Fehler). Neu starten lässt er sich auch in den Windows-Diensten.".to_owned(),
            other => format!("Der Neustart ist gescheitert. {}", self.unknown_reason(other)),
        }
    }

    fn service_disable_title(&self) -> &'static str {
        "Starttyp auf „Deaktiviert“ stellen?"
    }

    fn service_disable_what(&self) -> &'static str {
        "Ein deaktivierter Dienst startet nicht mehr – nicht mit Windows und auch nicht über „Dienst starten“ in diesem Fenster: Windows weigert sich, einen deaktivierten Dienst zu starten."
    }

    fn service_disable_runs_on(&self) -> &'static str {
        "Ein Dienst, der gerade läuft, läuft trotzdem weiter, bis er beendet wird oder Windows neu startet. Erst danach bleibt er aus."
    }

    fn service_disable_back(&self) -> &'static str {
        "Zurück geht es auf der Seite „Dienst“: den Starttyp wieder auf „Automatisch“ oder „Manuell“ stellen."
    }

    fn service_disable_do(&self) -> &'static str {
        "Deaktivieren"
    }

    fn program_asks_title(&self) -> &'static str {
        "Ein Programm möchte Sensoren liefern"
    }

    /// The question as ADR-0214 words it: the program's name, the account it
    /// runs under, and every sensor with its kind.
    fn program_asks(&self, name: &str, account: &str, sensors: &[String]) -> String {
        let count = if sensors.len() == 1 {
            "einen Sensor".to_owned()
        } else {
            format!("{} Sensoren", sensors.len())
        };
        format!(
            "Das Programm „{name}“ (Konto {account}) möchte {count} liefern: {}. Zulassen?",
            sensors.join(", ")
        )
    }

    /// What a yes does and does not do: the values feed curves, never the
    /// emergency rule, and the yes can be taken back.
    fn program_asks_what(&self) -> &'static str {
        "Kurven können seinen Werten folgen, die Notfallregel nie. Zurücknehmen lässt sich das jederzeit in den Einstellungen unter „Programme mit eigenen Sensoren“."
    }

    /// What Escape leaves: the request goes on waiting.
    fn program_asks_later(&self) -> &'static str {
        "Ohne Antwort wartet die Anfrage weiter; sie steht dann in den Einstellungen."
    }

    fn calibrate_title(&self) -> &'static str {
        "Lüfter kalibrieren"
    }

    fn calibrate_what(&self) -> &'static str {
        "HardwareCockpit fährt diesen Ausgang einmal von 100 % bis zum Stillstand herunter und wieder an. Dabei lernt es, ab wie viel Prozent der Lüfter anläuft, wann er stehen bleibt und welche Drehzahl zu welcher Leistung gehört – die Kennlinie. Erst mit ihr kann eine Kurve diesen Lüfter in Drehzahl steuern. Start und Stopp übernimmt die Regelung; ein Wert, der vorher galt, wird ersetzt."
    }

    fn calibrate_loud(&self) -> &'static str {
        "Der Lüfter dreht dabei hörbar hoch und bleibt zwischendurch stehen. Das dauert einige Minuten."
    }

    fn calibration_done(&self) -> &'static str {
        "Fertig und gespeichert."
    }

    fn calibration_done_why(&self) -> &'static str {
        "Kurven können diesen Lüfter jetzt in Drehzahl steuern. Der Sensor, an dem gemessen wurde, ist jetzt mit ihm gekoppelt, und der gemessene Start und Stopp gelten für die Regelung."
    }

    fn calibration_handed_back(&self) -> &'static str {
        "Der Lüfter ist wieder bei seiner vorherigen Regelung. Gespeichert wurde nichts."
    }

    fn calibration_lost_elsewhere(&self) -> &'static str {
        "Die Verbindung zum Dienst ist abgerissen. Ob die Messung weiterläuft, lässt sich von hier aus nicht mehr sehen."
    }

    fn calibration_lost_mine(&self) -> &'static str {
        "Die Verbindung zum Dienst ist abgerissen. Damit endet auch die Messung, und der Dienst gibt den Lüfter zurück."
    }

    fn cancel_measuring(&self) -> &'static str {
        "Abbrechen"
    }

    fn result_start(&self) -> &'static str {
        "Läuft an aus dem Stand ab"
    }

    fn result_stop(&self) -> &'static str {
        "Bleibt stehen bei"
    }

    fn result_speeds(&self) -> &'static str {
        "Drehzahl"
    }

    fn result_points(&self) -> &'static str {
        "Messpunkte"
    }

    fn running_elsewhere(&self) -> &'static str {
        "Diese Messung wurde an anderer Stelle gestartet – etwa über die Kommandozeile. Abbrechen kannst du sie trotzdem."
    }

    fn start_measuring(&self) -> &'static str {
        "Messung starten"
    }

    fn tachometer_why(&self) -> &'static str {
        "Der Sensor, der die Drehzahl genau dieses Lüfters misst. Ein falscher Sensor ergäbe die Kennlinie eines anderen Lüfters."
    }

    fn previous_calibration(&self, start: f64, stop: f64, rpm_min: u32, rpm_max: u32) -> String {
        format!(
            "Zuletzt kalibriert: läuft an ab {start:.0} %, bleibt stehen bei {stop:.0} %, {rpm_min}–{rpm_max} rpm. Eine neue Messung ersetzt das."
        )
    }

    fn measured_points(&self, count: usize) -> String {
        if count == 1 {
            "1 Messpunkt".to_owned()
        } else {
            format!("{count} Messpunkte")
        }
    }

    fn pass_head(&self) -> &'static str {
        "Richtung"
    }

    fn speed_head(&self) -> &'static str {
        "Drehzahl"
    }

    fn starts_at(&self) -> &'static str {
        "läuft an"
    }

    fn stops_at(&self) -> &'static str {
        "bleibt stehen"
    }

    fn proof_what(&self) -> &'static str {
        "HardwareCockpit übernimmt diesen Ausgang einmal, fährt den Lüfter deutlich weg von dort, wo das Mainboard ihn hat, und gibt ihn dem Mainboard zurück."
    }

    fn proof_what_device(&self) -> &'static str {
        "HardwareCockpit übernimmt diesen Ausgang einmal, fährt den Lüfter deutlich weg von dort, wo das Gerät ihn hat, und gibt ihn dem Gerät zurück."
    }

    fn proof_loud(&self) -> &'static str {
        "Der Lüfter wird für etwa eine Minute hörbar anders laufen. Die Notfallregel bleibt die ganze Zeit in Kraft."
    }

    fn proof_tachometer_why(&self) -> &'static str {
        "Der Sensor, der die Drehzahl genau dieses Lüfters misst. An ihm zeigt sich, ob der Lüfter dem Ausgang folgt."
    }

    fn start_proof(&self) -> &'static str {
        "Nachweis starten"
    }

    fn proof_elsewhere(&self) -> &'static str {
        "Dieser Nachweis wurde an anderer Stelle gestartet – etwa über die Kommandozeile. Abbrechen kannst du ihn trotzdem."
    }

    fn proof_failed(&self) -> &'static str {
        "Nachweis nicht bestanden."
    }

    fn proof_handed_back(&self) -> &'static str {
        "Der Ausgang ist dem Mainboard zurückgegeben."
    }

    fn proof_handed_back_device(&self) -> &'static str {
        "Der Ausgang ist dem Gerät zurückgegeben."
    }

    fn proof_lost_elsewhere(&self) -> &'static str {
        "Die Verbindung zum Dienst ist abgerissen. Ob der Nachweis weiterläuft, lässt sich von hier aus nicht mehr sehen."
    }

    fn proof_lost_mine(&self) -> &'static str {
        "Die Verbindung zum Dienst ist abgerissen. Damit endet auch der Nachweis, und der Dienst gibt den Ausgang dem Mainboard zurück."
    }

    fn proof_lost_mine_device(&self) -> &'static str {
        "Die Verbindung zum Dienst ist abgerissen. Damit endet auch der Nachweis, und der Dienst gibt den Ausgang dem Gerät zurück."
    }

    fn proof_passed(&self) -> &'static str {
        "Nachweis bestanden."
    }

    fn proof_passed_everybody(&self) -> &'static str {
        "Mit diesem Protokoll verliert die Familie die Marke im nächsten Release für alle."
    }

    fn proof_passed_this_device(&self) -> &'static str {
        "Der Nachweis gilt für dieses eine Gerät auf diesem Rechner – ein zweites desselben Modells wird für sich nachgewiesen."
    }

    fn proof_passed_this_model(&self) -> &'static str {
        "Der Nachweis gilt auf diesem Rechner für jede Karte dieses Modells."
    }

    fn proof_passed_why(&self) -> &'static str {
        "Auf diesem Rechner ist das Schreiben dieses Chips damit nachgewiesen: keine Marke „Chip ungeprüft“, und seine Ausgänge werden ohne Kalibrierung geregelt."
    }

    fn proof_passed_why_device(&self) -> &'static str {
        "Auf diesem Rechner ist das Schreiben an diesem Gerät damit nachgewiesen: keine Marke „Gerät ungeprüft“, und HardwareCockpit regelt seine Ausgänge, wie das Profil es verlangt."
    }

    fn proof_save(&self) -> &'static str {
        "Protokoll speichern"
    }

    fn proof_saved(&self) -> &'static str {
        "Protokoll gespeichert."
    }

    fn proof_save_failed(&self) -> &'static str {
        "Das Protokoll ließ sich nicht speichern."
    }

    fn proof_chip(&self, model: &str) -> String {
        format!("Chip {model}")
    }

    fn proof_device(&self, name: &str) -> String {
        format!("Gerät {name}")
    }

    fn proof_now(&self, duty: Option<f64>, rpm: Option<f64>) -> String {
        let speed = format!("{} rpm", self.reading(rpm, "speed"));
        match duty {
            None => format!("Drehzahl {speed}"),
            Some(duty) => format!("Bei {duty:.0} % · Drehzahl {speed}"),
        }
    }

    fn proof_part(&self, part: &str, id: Option<&str>) -> String {
        if shared::of_a_device(id) {
            match part {
                "before" => {
                    return "Das Gerät regelt den Ausgang – HardwareCockpit sieht zu.".to_owned();
                }
                // An Arctic channel found below half comes back at half
                // (ADR-0254; decided on 2026-11-20).
                "handing_back" => {
                    return "Zurückgegeben – das Gerät bekommt zurück, was es vorher hielt (ein Kanal des Arctic-Lüftercontrollers, der unter 50 % stand: 50 %).".to_owned();
                }
                "returning" => {
                    return "Das Gerät regelt wieder – die Drehzahl muss zurückkehren.".to_owned();
                }
                _ => {}
            }
        }
        match part {
            "before" => "Das Mainboard regelt den Ausgang – HardwareCockpit sieht zu.".to_owned(),
            "driven" => "Übernommen und gefahren – die Drehzahl muss deutlich folgen.".to_owned(),
            "handing_back" => "Zurückgegeben – jedes gesicherte Byte wird geprüft.".to_owned(),
            "returning" => {
                "Das Mainboard regelt wieder – die Drehzahl muss zurückkehren.".to_owned()
            }
            other => self.unknown_word(other),
        }
    }

    fn proof_passed_figures(
        &self,
        before: f64,
        driven: f64,
        after: f64,
        id: Option<&str>,
    ) -> String {
        let (before, driven, after) = (
            self.reading(Some(before), "speed"),
            self.reading(Some(driven), "speed"),
            self.reading(Some(after), "speed"),
        );
        if shared::of_a_device(id) {
            format!("{before} → {driven} U/min, dem Gerät zurückgegeben, wieder bei {after} U/min.")
        } else {
            format!("{before} → {driven} U/min, jedes Byte zurück, wieder bei {after} U/min.")
        }
    }

    fn proof_problem(&self, code: Option<&str>, id: Option<&str>) -> String {
        if shared::of_a_device(id) {
            match code {
                Some("did_not_move") => return "Die Drehzahl ist dem Ausgang nicht deutlich gefolgt, oder in die falsche Richtung. Das Gerät bleibt ungeprüft.".to_owned(),
                Some("not_as_found") => return "Nach der Rückgabe hielt das Gerät nicht wieder, was es vorher hielt (ein Kanal des Arctic-Lüftercontrollers, der unter 50 % stand: 50 %). Das Gerät bleibt ungeprüft – das Protokoll hilft dem Projekt.".to_owned(),
                Some("did_not_return") => return "Nach der Rückgabe ist die Drehzahl nicht zurückgekehrt – das Gerät hat den Ausgang offenbar nicht wieder übernommen. Das Gerät bleibt ungeprüft.".to_owned(),
                _ => {}
            }
        }
        match code {
            Some("did_not_move") => "Die Drehzahl ist dem Ausgang nicht deutlich gefolgt, oder in die falsche Richtung. Der Chip bleibt ungeprüft.".to_owned(),
            Some("not_as_found") => "Nach der Rückgabe stand nicht jedes gesicherte Byte wieder in seinem Register. Der Chip bleibt ungeprüft – das Protokoll hilft dem Projekt.".to_owned(),
            Some("did_not_return") => "Nach der Rückgabe ist die Drehzahl nicht zurückgekehrt – das Mainboard hat den Ausgang offenbar nicht wieder übernommen. Der Chip bleibt ungeprüft.".to_owned(),
            Some("not_stored") => "Bestanden, aber der Nachweis ließ sich nicht speichern – die Marke bleibt.".to_owned(),
            other => self.calibration_problem(other),
        }
    }

    fn proof_refused(
        &self,
        code: &str,
        data: Option<&serde_json::Value>,
        id: Option<&str>,
    ) -> String {
        if code == "unauthorized" {
            // The right to manage, where the service asked for it for a
            // first run (ADR-0262); the right to operate otherwise.
            let manage = data
                .and_then(|data| data.get("required"))
                .and_then(serde_json::Value::as_str)
                == Some("manage");
            return if manage {
                self.needs_manage_proof()
            } else {
                self.needs_operate_proof()
            }
            .to_owned();
        }
        let reason = if code == "unsupported" {
            data.and_then(|data| data.get("reason"))
                .and_then(serde_json::Value::as_str)
        } else {
            None
        };
        if shared::of_a_device(id) {
            match reason {
                Some("driven") => {
                    return format!(
                        "Diesen Ausgang regelt gerade ein Profil. Der Nachweis sieht zu, wie das Gerät ihn zurücknimmt – stelle ihn im Profil zuerst auf „{}“.",
                        self.mode_auto(id.unwrap_or_default())
                    );
                }
                Some("pump_runs_high") => return "Eine Pumpe wird nur nach oben gefahren, und diese läuft schon hoch. Weise das Gerät an einem anderen Ausgang nach.".to_owned(),
                _ => {}
            }
        }
        match reason {
            Some("no_chip") => "Dieser Ausgang gehört zu keinem Mainboard-Chip – nachgewiesen wird ein Chip.".to_owned(),
            Some("driven") => "Diesen Ausgang regelt gerade ein Profil. Der Nachweis sieht zu, wie das Mainboard ihn zurücknimmt – stelle ihn im Profil zuerst auf BIOS.".to_owned(),
            Some("foreign") => "Ein anderes Programm schreibt gerade auf diesen Ausgang – so lässt sich nichts nachweisen.".to_owned(),
            Some("pump_runs_high") => "Eine Pumpe wird nur nach oben gefahren, und diese läuft schon hoch. Weise den Chip an einem anderen Ausgang nach.".to_owned(),
            Some("not_ready") => "Der Dienst hat die Messwerte noch nicht beisammen – versuche es gleich noch einmal.".to_owned(),
            _ => self.identify_refusal(code, data),
        }
    }

    /// Said beside "Nachweis starten" for a session without the right to
    /// manage (ADR-0262), in the words the hints of ADR-0263
    /// have.
    fn needs_manage_proof(&self) -> &'static str {
        "Ein erster Nachweis braucht das Recht „Verwalten“: Windows fragt dafür einmal nach Administratorrechten."
    }

    fn proof_elevated_refusal(&self, code: &str, id: Option<&str>) -> String {
        match code {
            "declined" => format!("{ELEVATION_DECLINED} Gestartet wurde nichts."),
            "unauthorized" => "Auch mit Administratorrechten hat der Dienst den Nachweis nicht erlaubt – gestartet wurde nichts.".to_owned(),
            "elevated_failed" | "invalid_params" => "Der Nachweis ließ sich auch mit Administratorrechten nicht starten. Den Grund nennt „hwcockpit prove“ in einer Eingabeaufforderung, die als Administrator läuft.".to_owned(),
            "timeout" => "Die Kommandozeile ist nicht rechtzeitig fertig geworden. Ob der Nachweis läuft, zeigt dieser Dialog, sobald der Dienst davon berichtet.".to_owned(),
            _ => elevated_refusal(code, "hwcockpit prove", "der Nachweis", self.proof_refused(code, None, id)),
        }
    }

    fn calibrate_control(&self, name: &str) -> String {
        format!("{name} kalibrieren …")
    }

    fn calibrate_why_palette(&self) -> &'static str {
        "Öffnet den Kalibrierdialog – erst dort dreht sich etwas."
    }

    fn palette_pump(&self) -> &'static str {
        "Pumpe"
    }

    fn activate(&self) -> &'static str {
        "Aktivieren"
    }

    fn already_running(&self) -> &'static str {
        "läuft bereits"
    }

    fn activate_after_apply(&self) -> &'static str {
        "Erst die offenen Änderungen übernehmen oder verwerfen – das Aktivieren speichert die Konfiguration neu."
    }

    fn profile_rename(&self) -> &'static str {
        "Umbenennen"
    }

    fn profile_copy_as_new(&self) -> &'static str {
        "Kopieren als neues Profil …"
    }

    fn profile_delete_ask(&self) -> &'static str {
        "Löschen …"
    }

    fn delete_running(&self) -> &'static str {
        "läuft – erst ein anderes Profil aktivieren"
    }

    fn delete_last(&self) -> &'static str {
        "Das letzte Profil bleibt: Ohne Profil regelt der Dienst nichts."
    }

    fn profiles_full(&self) -> &'static str {
        "Mehr als 32 Profile nimmt der Dienst nicht an."
    }

    fn profile_name_refused(&self, code: &str) -> &'static str {
        match code {
            "empty" => "Bitte einen Namen eingeben.",
            "too_long" => "Höchstens 64 Zeichen.",
            _ => "Diesen Namen trägt schon ein Profil.",
        }
    }

    fn new_profile(&self) -> &'static str {
        "Neues Profil"
    }

    fn profile_starts_as(&self) -> &'static str {
        "Beginnt als"
    }

    fn profile_copy_of(&self) -> &'static str {
        "Kopie von"
    }

    fn profile_empty(&self) -> &'static str {
        "leer – alle Ausgänge beim BIOS"
    }

    fn create_profile(&self) -> &'static str {
        "Anlegen"
    }

    fn profile_offered(&self, name: &str, running: bool) -> String {
        if running {
            format!("{name} (läuft)")
        } else {
            name.to_owned()
        }
    }

    fn delete_profile_question(&self, profile: &str) -> String {
        format!("Profil „{profile}“ löschen?")
    }

    fn profile_delete_body(&self, curves: &[&str]) -> String {
        let going = match curves {
            [] => "Es hat keine eigene Kurve.".to_owned(),
            [one] => format!("Seine Kurve „{one}“ wird mitgelöscht."),
            many => {
                let quoted: Vec<String> = many.iter().map(|name| format!("„{name}“")).collect();
                let quoted: Vec<&str> = quoted.iter().map(String::as_str).collect();
                format!(
                    "Seine {} Kurven werden mitgelöscht: {}.",
                    many.len(),
                    listed(&quoted)
                )
            }
        };
        format!(
            "{going} Strg+Z oder „Verwerfen“ holen alles zurück; gespeichert wird erst mit „Übernehmen“."
        )
    }

    fn profile_delete(&self) -> &'static str {
        "Löschen"
    }

    fn new_curve(&self) -> &'static str {
        "Neue Kurve"
    }

    fn template_name<'a>(&self, template: &'a str) -> &'a str {
        if template == "empty" {
            "Leer"
        } else {
            self.preset_name(template)
        }
    }

    fn template_hint(&self, template: &str, kelvin: f64) -> String {
        let hold = format!(
            "{} Hysterese",
            self.locale.temperature_delta(kelvin, Places::to(2))
        );
        match template {
            "leise" => format!("Dreht spät und sanft hoch – {hold}."),
            "ausgewogen" => format!("Der Mittelweg zwischen Ruhe und Kühlung – {hold}."),
            "leistung" => format!("Kühlt früh und kräftig – {hold}."),
            _ => format!("Drei Punkte zum Selberformen – {hold}."),
        }
    }

    fn other_kinds(&self) -> &'static str {
        "Andere Arten"
    }

    fn copy_from_profile(&self) -> &'static str {
        "Aus anderem Profil kopieren …"
    }

    fn curve_rename(&self) -> &'static str {
        "Umbenennen"
    }

    fn duplicate_curve(&self) -> &'static str {
        "Duplizieren"
    }

    fn copy_to_profile(&self) -> &'static str {
        "In anderes Profil kopieren …"
    }

    fn curve_delete_ask(&self) -> &'static str {
        "Löschen …"
    }

    fn curve_in_mix(&self, mixes: &[&str]) -> String {
        let quoted: Vec<String> = mixes.iter().map(|name| format!("„{name}“")).collect();
        let quoted: Vec<&str> = quoted.iter().map(String::as_str).collect();
        format!("Erst aus der Kombination {} nehmen", listed(&quoted))
    }

    fn no_other_profile(&self) -> &'static str {
        "Es gibt kein anderes Profil."
    }

    fn copy_of(&self, name: &str) -> String {
        format!("Kopie von {name}")
    }

    fn delete_curve_question(&self, curve: &str) -> String {
        format!("Kurve „{curve}“ löschen?")
    }

    fn delete_curve_body(&self, fans: &[&str], keeper: &str) -> String {
        let going = match fans {
            [] => "Ihr folgt kein Lüfter.".to_owned(),
            [one] => format!("{one} folgt ihr und geht ans {keeper} zurück."),
            many => format!("{} folgen ihr und gehen ans {keeper} zurück.", listed(many)),
        };
        format!("{going} Strg+Z holt sie zurück; gespeichert wird erst mit „Übernehmen“.")
    }

    fn new_of_kind(&self, kind: &str) -> String {
        format!("{} anlegen", self.curve_kind(kind))
    }

    fn copy_curve_from_profile(&self) -> &'static str {
        "Kurve aus anderem Profil kopieren …"
    }

    fn no_other_profile_curve(&self) -> &'static str {
        "Kein anderes Profil hat eine Kurve."
    }

    fn controllable_here(&self) -> &'static str {
        "Hier regelbar"
    }

    fn no_outputs_here(&self) -> &'static str {
        "Diese Maschine meldet keinen Ausgang. Kurven lassen sich trotzdem anlegen und an einem Sensor ansehen – steuern können sie hier nichts."
    }

    fn output_left(&self, control: &str) -> String {
        format!("beim {}", keeper_of(control))
    }

    fn copy_from_title(&self) -> &'static str {
        "Kurve aus anderem Profil kopieren"
    }

    fn copy_to_title(&self, curve: &str) -> String {
        format!("„{curve}“ in anderes Profil kopieren")
    }

    fn copy_from_label(&self) -> &'static str {
        "Aus Profil"
    }

    fn copy_into_label(&self) -> &'static str {
        "In Profil"
    }

    fn curve_to_copy(&self) -> &'static str {
        "Kurve"
    }

    fn copy(&self) -> &'static str {
        "Kopieren"
    }

    fn copy_takes(&self, profile: &str) -> String {
        format!(
            "Nur die Kurve kommt nach „{profile}“, ohne ihre Lüfter – die werden dort danach gewählt. Ist der Name dort vergeben, wird „(2)“ angehängt."
        )
    }

    fn copy_brings_inputs(&self, inputs: &[&str]) -> String {
        let quoted: Vec<String> = inputs.iter().map(|name| format!("„{name}“")).collect();
        let quoted: Vec<&str> = quoted.iter().map(String::as_str).collect();
        format!(
            "Die Kurven, die sie kombiniert, kommen als Kopien mit: {}.",
            listed(&quoted)
        )
    }

    fn profile_without_curve(&self) -> &'static str {
        "Dieses Profil hat keine Kurve."
    }
}

/// The posts of `THIRD-PARTY-NOTICES` in German (`INFO_NOTICES`).
const NOTICES: [super::Notice; 7] = [
    super::Notice {
        name: "PawnIO-Module",
        kind: "mit HardwareCockpit ausgeliefert",
        licence: "LGPL-2.1",
        note: "Aus offiziellen Veröffentlichungen, Prüfsumme im Bau hinterlegt.",
    },
    super::Notice {
        name: "PawnIOLib",
        kind: "zur Laufzeit nötig, nicht ausgeliefert",
        licence: "siehe Hersteller",
        note: "Wird dynamisch geladen; fehlt sie, startet HardwareCockpit trotzdem.",
    },
    super::Notice {
        name: "PawnIO-Treiber und -Installationsprogramm",
        kind: "nicht ausgeliefert",
        licence: "siehe Hersteller",
        note: "Der Kerneltreiber kommt vom Hersteller; HardwareCockpit installiert ihn nie.",
    },
    super::Notice {
        name: "LibreHardwareMonitor",
        kind: "teilweise portiert",
        licence: "MPL-2.0",
        note: "Fachliche Vorlage der Hardwareschicht; jede portierte Datei nennt Quelle und Commit.",
    },
    super::Notice {
        name: "DiskInfoToolkit",
        kind: "teilweise portiert",
        licence: "MPL-2.0",
        note: "Für das Lesen der Gesundheit eines Datenträgers.",
    },
    super::Notice {
        name: "Intel Platform Monitoring Technology",
        kind: "Fakten übernommen",
        licence: "Apache-2.0",
        note: "Wo die Werte der Telemetrie des Prozessors liegen und worin sie zählen; keine Datei ausgeliefert.",
    },
    super::Notice {
        name: "jep106",
        kind: "Fakten übernommen",
        licence: "Apache-2.0",
        note: "Die Herstellercodes, die den Hersteller eines Speichermoduls benennen; keine Datei ausgeliefert.",
    },
];

/// A file that could not be written, said alike by the report, the bundle
/// and the detailed report.
const WRITE_FAILED: &str = "Die Datei ließ sich nicht schreiben – vielleicht fehlt im gewählten Ordner das Schreibrecht, oder die Datei ist in einem anderen Programm geöffnet.";

/// Why a change made through the elevated command line did not come about
/// (`elevated_refusal`): `command` is what to run by hand for the reason,
/// `what` what was to be changed; `unknown` the sentence for a code this
/// build has no words for.
fn elevated_refusal(code: &str, command: &str, what: &str, unknown: String) -> String {
    match code {
        "declined" => ELEVATION_DECLINED.to_owned(),
        "unreachable" => "Der Dienst läuft nicht oder ist nicht erreichbar – geändert wurde nichts. Starte den Dienst unter Windows-Dienste › HardwareCockpit; danach verbindet sich das Fenster von selbst wieder.".to_owned(),
        "timeout" => format!("Die Kommandozeile ist nicht rechtzeitig fertig geworden. Ob {what} geändert wurde, zeigt diese Seite, sobald der Dienst es meldet."),
        "cli_missing" => CLI_MISSING.to_owned(),
        "elevated_failed" => format!("Die Änderung ist auch mit Administratorrechten gescheitert. Den Grund nennt „{command}“ in einer Eingabeaufforderung, die als Administrator läuft."),
        _ => unknown,
    }
}

/// Why another program's writing hands an output back.
fn foreign_write_why(keeper: &str) -> String {
    format!(
        "Ein anderes Programm schreibt auf diesen Ausgang. HardwareCockpit hat ihn ans {keeper} zurückgegeben und regelt ihn nicht mehr – sonst hätten beide gleichzeitig gestellt, und der Zustand, den HardwareCockpit beim Beenden wiederherstellt, wäre nicht mehr der, den das andere Programm vorfindet. Die Notfallregel greift für ihn ebenfalls nicht mehr."
    )
}

/// Why an output another program wrote to is with that program alone: its
/// hand-back after the write did not go through (ADR-0272) - the frame's
/// reason at length, and the band's where every output it names is so.
fn foreign_unreturned_why(keeper: &str) -> String {
    format!(
        "HardwareCockpit konnte diesen Ausgang nicht ans {keeper} zurückgeben, nachdem ein anderes Programm auf ihn geschrieben hat. Jetzt steuert ihn das andere Programm allein – HardwareCockpit schreibt nichts mehr auf ihn, sonst hätten beide gleichzeitig gestellt. Die Notfallregel greift für ihn ebenfalls nicht mehr."
    )
}

/// Who controls an output that is handed back: the BIOS for a
/// board's header, the device for anything else.
fn keeper_of(control: &str) -> &'static str {
    if control.starts_with("lpc/") || control.starts_with("mock/") {
        "BIOS"
    } else {
        "Gerät"
    }
}

impl German {
    /// The question over an unsaved draft about the curves `names`, ending
    /// in `ask` (`close_unsaved`, `quit_unsaved`).
    fn unsaved_asking(&self, names: &[String], ask: &str) -> String {
        match names {
            [] => format!(
                "Ungespeicherte Änderungen unter „{}“ – {ask}",
                self.curves_heading()
            ),
            [first] => format!("Ungespeicherte Änderungen an „{first}“ – {ask}"),
            [first, second] => {
                format!("Ungespeicherte Änderungen an „{first}“ und „{second}“ – {ask}")
            }
            [first, rest @ ..] => format!(
                "Ungespeicherte Änderungen an „{first}“ und {} weiteren Kurven – {ask}",
                rest.len()
            ),
        }
    }

    /// What a change of an output's behaviour set, in a few words
    /// (`tuned_what`).
    fn tuned_what(&self, change: &crate::outputs::Tuned) -> String {
        use crate::outputs::Tuned;
        let decimal = |value: f64| shared::decimal(&self.locale, value);
        let ramp = |seconds: Option<f64>| {
            seconds.map_or_else(
                || "aus".to_owned(),
                |seconds| format!("in {} s", decimal(seconds)),
            )
        };
        match *change {
            Tuned::Rise(seconds) => format!("{} {}", self.control_rise(), ramp(seconds)),
            Tuned::Fall(seconds) => format!("{} {}", self.control_fall(), ramp(seconds)),
            Tuned::Offset(percent) => format!(
                "{} {}{} %",
                self.control_offset(),
                if percent > 0.0 { "+" } else { "" },
                decimal(percent)
            ),
            Tuned::Minimum(percent) => format!("{} {} %", self.control_minimum(), decimal(percent)),
            Tuned::Hold(None) => format!(
                "{} {}",
                self.control_hold(),
                self.hold_default(f64::from(hwcockpit_config::CONTROL_HOLD_S))
            ),
            Tuned::Hold(Some(seconds)) => format!("{} {} s", self.control_hold(), decimal(seconds)),
            Tuned::Measured { start, stop } => format!(
                "{} {} % · {} {} %",
                self.control_start(),
                decimal(start),
                self.control_stop(),
                decimal(stop)
            ),
        }
    }

    /// A count written as the window's language writes numbers.
    fn count(&self, many: usize) -> String {
        shared::count(&self.locale, many)
    }

    /// How long the rule waits before it takes hold. Seconds,
    /// because that is what the service sends (ADR-0060).
    fn hold_for(&self, seconds: f64) -> String {
        if seconds <= 0.0 {
            "sofort".to_owned()
        } else {
            format!("{} s", shared::decimal(&self.locale, seconds))
        }
    }

    /// The emergency rule's thresholds as a line of the log names them
    /// (`thresholds_said`; `say_thresholds` in
    /// `crates/hwcockpitd/src/ipc/handlers/config.rs`): the word `auto`, else
    /// three numbers with strokes between - entry in °C, how far below it
    /// the exit lies in kelvin, the hold in seconds.
    fn thresholds_said(&self, word: Option<&str>) -> Option<String> {
        if word == Some("auto") {
            return Some("automatisch".to_owned());
        }
        let [enter, below, hold] = shared::three_numbers(word?)?;
        Some(format!(
            "Eintritt {}, Austritt {} darunter, Haltezeit {} s",
            self.celsius(enter),
            self.kelvin(below),
            shared::decimal(&self.locale, hold)
        ))
    }

    /// Somebody changed the emergency rule's thresholds
    /// (`emergency_thresholds_changed`, ADR-0142): who, from what, to
    /// what - each only where the line still carries it.
    fn thresholds_changed(&self, fields: Option<&str>) -> String {
        let user = shared::field_name(fields, "user");
        let from = self.thresholds_said(shared::field_word(fields, "from"));
        let to = self.thresholds_said(shared::field_word(fields, "to"));
        let what = user.map_or_else(
            || "Die Schwellen der Notfallregel wurden geändert".to_owned(),
            |user| format!("{user} hat die Schwellen der Notfallregel geändert"),
        );
        match (from, to) {
            (Some(from), Some(to)) => format!("{what}: vorher {from}, jetzt {to}."),
            _ => format!("{what}."),
        }
    }

    /// Thresholds were set that this machine cannot follow, and the rule
    /// runs by itself instead (`emergency_thresholds_refused`; `announce_rule`
    /// in `crates/hwcockpitd/src/control.rs`).
    fn thresholds_refused(&self, fields: Option<&str>) -> String {
        let what = "Die eingestellten Schwellen der Notfallregel passen nicht zu diesem Rechner – sie läuft von selbst";
        match (
            shared::field_number(fields, "enter_celsius"),
            shared::field_number(fields, "exit_celsius"),
            shared::field_number(fields, "hold_s"),
        ) {
            (Some(enter), Some(exit), Some(hold)) => {
                format!("{what}: {}.", self.rule_handover(enter, hold, exit))
            }
            _ => format!("{what}."),
        }
    }

    /// The processor's throttling point moved, and the service took the new
    /// one (`throttle_point_changed`, ADR-0151; `THROTTLE_POINT_CHANGED` in
    /// `crates/hwcockpitd/src/cpu.rs`): from where, to where, and the TCC
    /// offset, as the processor's page writes them. TjMax, which the line
    /// carries as well, is left out.
    fn throttle_point_moved(&self, fields: Option<&str>) -> String {
        let follow = "die Notfallregel und die Anzeige folgen ihm.";
        let (Some(from), Some(to)) = (
            shared::field_number(fields, "from_celsius"),
            shared::field_number(fields, "to_celsius"),
        ) else {
            return format!("Der Drosselpunkt des Prozessors hat sich verschoben – {follow}");
        };
        let by = shared::field_number(fields, "offset_kelvin").map_or_else(String::new, |offset| {
            format!(" (TCC-Offset {})", self.kelvin(offset))
        });
        format!(
            "Der Drosselpunkt des Prozessors hat sich von {} auf {} verschoben{by} – {follow}",
            self.celsius(from),
            self.celsius(to)
        )
    }

    /// Windows changed its power plan or mode (`power_plan_changed`,
    /// ADR-0210; `POWER_PLAN_CHANGED` in `crates/hwcockpitd/src/power_plan.rs`):
    /// the mode it runs under now, and its plan where the line names one.
    fn power_plan_changed(&self, fields: Option<&str>) -> String {
        let now = shared::field_word(fields, "mode")
            .filter(|mode| !mode.is_empty())
            .map(|mode| self.power_mode(mode));
        let within = shared::field_quoted(fields, "plan")
            .filter(|plan| !plan.is_empty())
            .map_or_else(String::new, |plan| format!(" im Plan „{plan}“"));
        now.map_or_else(
            || format!("Windows hat seinen Energieplan gewechselt{within}."),
            |now| format!("Windows hat seinen Energiemodus gewechselt: jetzt {now}{within}."),
        )
    }

    /// A temperature a curve follows stands still, by the notice's fields
    /// (`say_frozen` in `crates/hwcockpitd/src/control.rs`, ADR-0212): the
    /// sensor's name, else its identifier, and the value it stands at.
    fn curve_source_frozen(&self, fields: Option<&str>) -> String {
        let value = shared::field_number(fields, "celsius")
            .map_or_else(String::new, |at| format!(" auf {}", self.celsius(at)));
        format!(
            "{} steht seit 10 min{value}, obwohl die Last schwankte – die Kurve folgt dem Wert weiter.",
            still_which(fields)
        )
    }
}

/// A warning of the configuration in force, which nobody was asked about
/// (`configuration_warned`; `say_unasked` in
/// `crates/hwcockpitd/src/ipc/handlers/config.rs`). `out_of_range` is a
/// warning only for a ramp below the floor, so its sentence is the ramp's
/// where the path says so.
fn configuration_warned(locale: &Locale, fields: Option<&str>) -> String {
    let path = shared::field_word(fields, "path").unwrap_or("");
    let general =
        "Die geltende Konfiguration trägt eine Warnung – HardwareCockpit folgt ihr trotzdem.";
    match shared::field_word(fields, "issue") {
        Some("curve_falls") => "Eine Kurve der geltenden Konfiguration fällt, während es wärmer wird – HardwareCockpit folgt ihr trotzdem.".to_owned(),
        Some("curve_standstill") => "Eine Kurve der geltenden Konfiguration hält einen Lüfter bis zur höchsten Temperatur an – HardwareCockpit folgt ihr trotzdem.".to_owned(),
        Some("curve_too_low_hot") => "Eine Kurve der geltenden Konfiguration gibt bei kritischer Temperatur zu wenig Leistung – HardwareCockpit folgt ihr trotzdem.".to_owned(),
        Some("out_of_range") if path.contains(".params.step_") => {
            let floor = shared::decimal(locale, shared::RAMP_FLOOR);
            format!("Ein Ausgang der geltenden Konfiguration ändert seine Leistung langsamer als {floor} % je Sekunde – HardwareCockpit fährt ihn mit {floor} % je Sekunde.")
        }
        _ => general.to_owned(),
    }
}

/// Which temperature a notice of a still source is of, as the sentence
/// begins.
fn still_which(fields: Option<&str>) -> String {
    let name = shared::field_quoted(fields, "name")
        .filter(|name| !name.is_empty())
        .or_else(|| shared::field_quoted(fields, "sensor").filter(|name| !name.is_empty()));
    name.map_or_else(
        || "Eine Temperatur, der eine Kurve folgt,".to_owned(),
        |name| format!("„{name}“"),
    )
}

/// The program a notice of ADR-0214 is about, as the sentence names it
/// (`program_which`): by the name it gave itself, else by its identifier.
fn program_which(fields: Option<&str>) -> String {
    let name = shared::field_quoted(fields, "name")
        .filter(|name| !name.is_empty())
        .or_else(|| {
            shared::field_word(fields, "program")
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
        });
    name.map_or_else(
        || "Ein Programm".to_owned(),
        |name| format!("Das Programm „{name}“"),
    )
}

/// The sensors such a notice counts, where it counts them
/// (`program_counted`).
fn program_counted(fields: Option<&str>) -> String {
    match shared::field_number(fields, "sensors") {
        None => "eigene Sensoren".to_owned(),
        Some(count) if shared::exactly(count, 1.0) => "einen Sensor".to_owned(),
        Some(count) => format!("{count} Sensoren"),
    }
}

/// The occasions of the alarms in the service's buffer (`alarm_event_code`,
/// ADR-0105); nothing for a code that is not one of them, so that
/// `event_code` can say the code itself.
fn alarm_event_code(code: &str) -> Option<&'static str> {
    Some(match code {
        "fan_stopped" => "Ein Lüfter stand still, obwohl er angesteuert wurde.",
        "fan_turns_again" => "Der Lüfter dreht wieder.",
        "pump_stopped" => "Eine Pumpe stand still, obwohl sie angesteuert wurde.",
        "pump_turns_again" => "Die Pumpe dreht wieder.",
        "emergency_source_lost" => "Die Notfallregel hat ihren Messwert verloren.",
        "emergency_source_back" => "Die Notfallregel hat wieder einen Messwert.",
        "sensor_failed" => "Eine Kurve hatte zehn Sekunden lang keinen Messwert.",
        "sensor_back" => "Die Kurve hat ihren Messwert wieder.",
        "foreign_write" => {
            "Ein anderes Programm hat auf einen Ausgang geschrieben – er ging ans BIOS zurück."
        }
        "foreign_writer_gone" => {
            "Ein Ausgang, auf den ein anderes Programm geschrieben hatte, wird wieder geregelt."
        }
        // ADR-0220: ended when the bus is free, or when nothing on
        // it is taken over any more.
        "bus_held" => {
            "Ein anderes Programm hielt einen Hardwarezugang fest – die übernommenen Lüfter daran blieben bei ihrer letzten Ansteuerung."
        }
        "bus_free" => "Der Hardwarezugang ist wieder frei, oder an ihm ist nichts mehr übernommen.",
        // ADR-0223: ended when the output is taken back.
        "control_undriveable" => {
            "Die Schreibzugriffe auf einen Ausgang schlugen immer wieder fehl – HardwareCockpit hat ihn zurückgegeben und regelt ihn nicht mehr."
        }
        "control_driven_again" => "Ein Ausgang, der nicht steuerbar war, wird wieder geregelt.",
        // ADR-0223.
        "lost_source_handback" => {
            "Die Notfallregel war 30 Sekunden ohne Messwert – alle Lüfter gingen ans BIOS zurück."
        }
        "lost_source_takeover" => {
            "Die Notfallregel hat ihren Messwert seit 30 Sekunden wieder – die Kurven regeln wieder."
        }
        _ => return None,
    })
}

/// The German words of the tray and the notifications: what the program
/// says while no window exists.
const HOST: Host = Host {
    open: "Öffnen",
    profile: "Profil",
    release: "Alles ans BIOS",
    resume: "Regelung wieder aufnehmen",
    autostart: "Mit Windows starten",
    quit: "Beenden",
    not_connected: "nicht verbunden",
    made_up: "Erfundener Dienst (--mock)",
    fan: "Lüfter",
    no_readings: "keine Messwerte",
    limited: STATE_LIMITED,
    released: STATE_RELEASED,
    emergency: STATE_EMERGENCY,
    export_title: "Konfiguration exportieren",
    import_title: "Konfiguration importieren",
    config_filter: "HardwareCockpit-Konfiguration (JSON)",
    export_stem: "hwcockpit-konfiguration",
    report_title: "Hardware-Bericht speichern",
    report_filter: "Textdatei",
    record_title: "Nachweis-Protokoll speichern",
    bundle_title: "Diagnosepaket speichern",
    // "oder zurück bei ihrem Gerät" since 2026-10-19, as the window's title
    // of the same alarm says it: such an output counts as one the rule moved
    // (ADR-0175). "geregelten" since 2026-10-12, as the window's list of
    // alarms says it; until then it said "alle Lüfter", untrue of every
    // output left to the BIOS.
    emergency_title: "Notfall: alle geregelten Lüfter auf 100 % oder zurück bei ihrem Gerät",
    emergency_no_source: "Die Notfallregel hat übernommen.",
    trigger: "Auslöser",
    lost_title: "HardwareCockpit: keine Verbindung zum Dienst",
    lost_body: "Ob die Lüfter noch geregelt werden, ist unbekannt.",
    // The window says the same alarms in its list (`alarm_title` and
    // `alarm_consequence`); the tray says them shorter, without the
    // output's name in the line, because the name stands in the
    // notification's body and the tooltip has little room.
    pump_stopped: AlarmWords {
        now: "Pumpe steht still",
        past: "Pumpe stand still",
        action: PUMP_STOPPED_ACTION,
    },
    cpu_fan_stopped: AlarmWords {
        now: "CPU-Lüfter steht still",
        past: "CPU-Lüfter stand still",
        action: CPU_FAN_STOPPED_ACTION,
    },
    source_lost: AlarmWords {
        now: "Notfallregel ohne Messwert",
        past: "Notfallregel war ohne Messwert",
        action: SOURCE_LOST_ACTION,
    },
    bus_held: AlarmWords {
        now: BUS_HELD,
        past: "Hardwarezugang war blockiert",
        action: BUS_HELD_ACTION,
    },
    undriveable: AlarmWords {
        now: UNDRIVEABLE_TITLE,
        past: "Ausgang war nicht steuerbar",
        action: UNDRIVEABLE_ACTION,
    },
    unreached: AlarmWords {
        now: UNDRIVEABLE_TITLE,
        past: "Ausgang war nicht steuerbar",
        action: UNREACHED_ACTION,
    },
    state_unreadable: AlarmWords {
        now: STATE_UNREADABLE,
        past: "Hardwarezustand war unlesbar",
        action: STATE_UNREADABLE_WHY,
    },
    urgent: AlarmWords {
        now: "Dringender Alarm",
        past: "Es gab einen dringenden Alarm",
        action: "Einzelheiten stehen in der Alarmliste von HardwareCockpit.",
    },
    emergency_past: "Es gab einen Notfall",
    // The window's setup says the same at its end ("Das Fenster zu schließen
    // beendet HardwareCockpit nicht"); this is for whoever closes the
    // window without having read it. "Neben der Uhr" as there, and the arrow
    // because Windows 11 puts a new icon behind it.
    close_hint_title: "HardwareCockpit läuft weiter",
    close_hint_body: "Ein Klick auf das Symbol neben der Uhr (oder unter ^) öffnet das Fenster wieder. Ganz beenden: Rechtsklick auf das Symbol › „Beenden“.",
    // Said once at the next start (`last_run.rs`): what happened, that the
    // fans were never the window's to drop - the service regulates them -
    // and where whoever helps finds the detail. "Interner Fehler" and not
    // "abgestürzt": a panic on the bridge's thread leaves the window open.
    panicked_title: "HardwareCockpit hatte einen internen Fehler",
    panicked_body: "Beim letzten Mal ist im Fenster ein interner Fehler aufgetreten. Die Lüftersteuerung war davon nicht betroffen. Einzelheiten stehen im Protokoll unter %LOCALAPPDATA%\\HardwareCockpit\\logs.",
    undrawn_title: "Das Fenster ließ sich nicht anzeigen",
    undrawn_body: "Beim letzten Mal konnte kein Grafiktreiber das Fenster zeichnen, auch nicht der Prozessor. Die Lüftersteuerung war davon nicht betroffen. Einzelheiten stehen im Protokoll unter %LOCALAPPDATA%\\HardwareCockpit\\logs.",
    // A press on the tray while no renderer drew the window in this run
    // (`App::open`): not tried again, and said instead.
    undrawable_title: "Das Fenster lässt sich nicht anzeigen",
    undrawable_body: "Kein Grafiktreiber kann das Fenster zeichnen. Ein neuer Versuch erst, wenn HardwareCockpit neu gestartet wird: Rechtsklick auf das Symbol › „Beenden“, dann HardwareCockpit wieder öffnen.",
    // What a hand-over from the menu came to (ADR-0244): the receipt names
    // the way back by the menu's own words, as the hint on the first close
    // names "Beenden"; a refusal says why in the window's words for the
    // same refusals (`needs_operate_release`, `save_problem`).
    handed: HandedWords {
        released: "Alle Ausgänge beim BIOS",
        released_body: "HardwareCockpit misst weiter und regelt nichts, bis du die Regelung wieder aufnimmst: Rechtsklick auf das Symbol › „Regelung wieder aufnehmen“.",
        resumed: "Regelung wieder aufgenommen",
        resumed_body: "Die Kurven des aktiven Profils wirken wieder.",
        not_released: "Nicht ans BIOS übergeben",
        not_resumed: "Regelung nicht wieder aufgenommen",
        unauthorized: "Dafür fehlt das Recht „Bedienen“. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an.",
        unreachable: "Der Dienst läuft nicht oder ist nicht erreichbar – geändert wurde nichts.",
        timeout: "Der Dienst hat nicht geantwortet. Ob es geschehen ist, sagt der Tooltip des Symbols, sobald er wieder antwortet.",
        refused: "Der Grund steht im Protokoll unter %LOCALAPPDATA%\\HardwareCockpit\\logs.",
    },
};
