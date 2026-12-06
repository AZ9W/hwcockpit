// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a finding of the service says, in the window's language
//! (NF-012): every code of the service's list (`IssueCode` in
//! `crates/hwcockpit-config/src/validate.rs`) in German and in English.
//!
//! A code a newer service sends that this build does not know, or a closed
//! word (`what`, `unit`) it does not know, falls back to the service's
//! English sentence: more use than none. A number is written as the window's
//! tag writes it, a temperature and a difference in the unit chosen
//! (ADR-0115), so that a bound reads in the unit the field it is about takes.

use hwcockpit_config::{Issue, IssueParam};

use super::locale::{Language, Locale, Places};
use super::shared;

/// One parameter as text: a number as the window's tag writes it, a word as
/// it came, and a question mark for one that is missing (`said`).
fn said(issue: &Issue, key: &str, locale: &Locale) -> String {
    match issue.params.get(key) {
        Some(IssueParam::Number(value)) => shared::decimal(locale, *value),
        Some(IssueParam::Text(text)) => text.clone(),
        None => "?".to_owned(),
    }
}

/// A text in the quotation marks of the window's language.
fn in_quotes(text: &str, locale: &Locale) -> String {
    match locale.language {
        Language::English => format!("“{text}”"),
        Language::German => format!("„{text}“"),
    }
}

/// A closed word of the issue (`what`), where it carries one.
fn what(issue: &Issue) -> Option<&str> {
    match issue.params.get("what") {
        Some(IssueParam::Text(word)) => Some(word),
        _ => None,
    }
}

/// A number of the issue in its unit (`amount`): a temperature and a
/// difference converted to the unit chosen first, the others with the unit
/// the service names, a unit this build does not know leaving the number
/// bare.
fn amount(issue: &Issue, key: &str, locale: &Locale) -> String {
    let unit = match issue.params.get("unit") {
        Some(IssueParam::Text(unit)) => Some(unit.as_str()),
        _ => None,
    };
    let number = match issue.params.get(key) {
        Some(IssueParam::Number(value)) => Some(*value),
        _ => None,
    };
    match (unit, number) {
        (Some("celsius"), Some(value)) => format!(
            "{} {}",
            shared::decimal(locale, locale.to_shown(value)),
            locale.temperature_symbol()
        ),
        (Some("kelvin"), Some(value)) => format!(
            "{} {}",
            shared::decimal(locale, locale.to_shown_delta(value)),
            locale.delta_symbol()
        ),
        _ => {
            let value = said(issue, key, locale);
            let english = locale.language == Language::English;
            match unit {
                Some("percent") => format!("{value} %"),
                Some("rpm") => format!("{value} rpm"),
                Some("seconds") => format!("{value} s"),
                Some("milliseconds") => format!("{value} ms"),
                Some("minutes") => format!("{value} min"),
                Some("percent_per_second") if english => format!("{value} % per second"),
                Some("percent_per_second") => format!("{value} % je Sekunde"),
                Some("rpm_per_second") if english => format!("{value} rpm per second"),
                Some("rpm_per_second") => format!("{value} rpm je Sekunde"),
                _ => value,
            }
        }
    }
}

/// Many of a kind, as `too_many` counts them (`PLURAL`, `PLURAL_EN`).
fn plural(word: &str, english: bool) -> Option<&'static str> {
    Some(match (word, english) {
        ("custom_sensors", false) => "eigene Sensoren",
        ("custom_sensors", true) => "custom sensors",
        ("sensors", false) => "Sensoren",
        ("sensors", true) => "sensors",
        ("curves", false) => "Kurven",
        ("curves", true) => "curves",
        ("points", false) => "Punkte",
        ("points", true) => "points",
        ("controls", false) => "Ausgänge",
        ("controls", true) => "outputs",
        ("profiles", false) => "Profile",
        ("profiles", true) => "profiles",
        ("names", false) => "Namen",
        ("names", true) => "names",
        ("operators", false) => "freigegebene Konten",
        ("operators", true) => "approved accounts",
        ("programs", false) => "zugelassene Programme",
        ("programs", true) => "allowed programs",
        _ => return None,
    })
}

/// What one issue brings, read in the window's language: its parameters as
/// text, numbers and closed words (`Params` and the helpers round
/// `SENTENCES`).
struct Said<'a> {
    issue: &'a Issue,
    locale: &'a Locale,
}

impl Said<'_> {
    /// One parameter as text (`said`).
    fn said(&self, key: &str) -> String {
        said(self.issue, key, self.locale)
    }

    /// One parameter as a name in quotation marks (`quoted`).
    fn quoted(&self, key: &str) -> String {
        in_quotes(&self.said(key), self.locale)
    }

    /// A number in its unit (`amount`).
    fn amount(&self, key: &str) -> String {
        amount(self.issue, key, self.locale)
    }

    /// A temperature carried in °C, in the unit chosen with its symbol; a
    /// parameter that is not a number said bare.
    fn temperature(&self, key: &str) -> String {
        match self.issue.params.get(key) {
            Some(IssueParam::Number(value)) => format!(
                "{} {}",
                shared::decimal(self.locale, self.locale.to_shown(*value)),
                self.locale.temperature_symbol()
            ),
            _ => self.said(key),
        }
    }

    /// The sentence a closed word picks (`by`): nothing for a word this
    /// build does not know, and the English is shown instead.
    fn by(&self, sentences: &[(&str, &'static str)]) -> Option<&'static str> {
        let what = what(self.issue)?;
        sentences
            .iter()
            .find(|(word, _)| *word == what)
            .map(|(_, sentence)| *sentence)
    }

    /// A text parameter, where it is one (`limit` being `"device"`).
    fn text(&self, key: &str) -> Option<&str> {
        match self.issue.params.get(key) {
            Some(IssueParam::Text(text)) => Some(text),
            _ => None,
        }
    }

    /// A number parameter, where it is one (`count` being 1).
    fn number(&self, key: &str) -> Option<f64> {
        match self.issue.params.get(key) {
            Some(IssueParam::Number(value)) => Some(*value),
            _ => None,
        }
    }
}

/// ADR-0109's finding - too little at a critical temperature, on a sensor no
/// emergency rule watches - with the subject left to whoever says it:
/// „Die Kurve“ in a list of findings, „Sie“ under the lead of the warning
/// band, so that the sentence is said in one place. Where the temperature is
/// the one the device reports (`limit` is `device`), the sentence says so.
pub(crate) fn too_little_in_the_heat(
    issue: &Issue,
    subject: &str,
    locale: &Locale,
) -> Option<String> {
    let p = Said { issue, locale };
    let device = p.text("limit") == Some("device");
    if locale.language == Language::English {
        let for_whom = p.by(&[
            ("drive", "a drive"),
            ("graphics", "a graphics card"),
            ("board", "a motherboard or case sensor"),
            ("custom", "a custom sensor"),
        ])?;
        let own = match what(issue) {
            Some("drive") if device => {
                " (the warning threshold the drive itself reports)".to_owned()
            }
            Some("graphics") if device => format!(
                " ({} below the highest temperature the card itself reports)",
                locale.temperature_delta(10.0, Places::default())
            ),
            _ => String::new(),
        };
        return Some(format!(
            "{subject} gives only {} % at {}{own} – for {for_whom}, at least {} % is intended there.",
            p.said("found"),
            p.temperature("celsius"),
            p.said("minimum")
        ));
    }
    let for_whom = p.by(&[
        ("drive", "einen Datenträger"),
        ("graphics", "eine Grafikkarte"),
        ("board", "einen Mainboard- oder Gehäusesensor"),
        ("custom", "einen eigenen Sensor"),
    ])?;
    let own = match what(issue) {
        Some("drive") if device => {
            " (die Warnschwelle, die der Datenträger selbst meldet)".to_owned()
        }
        Some("graphics") if device => format!(
            " ({} unter der Höchsttemperatur, die die Karte selbst meldet)",
            locale.temperature_delta(10.0, Places::default())
        ),
        _ => String::new(),
    };
    Some(format!(
        "{subject} gibt bei {}{own} nur {} % – für {for_whom} sind dort mindestens {} % vorgesehen.",
        p.temperature("celsius"),
        p.said("found"),
        p.said("minimum")
    ))
}

/// The beginning of a sentence about a hardware identifier that is wrong
/// (`hardware`).
fn hardware(p: &Said<'_>, why: &str) -> Option<String> {
    if p.locale.language == Language::English {
        let of = p.by(&[("sensor", "a sensor"), ("control", "an output")])?;
        return Some(format!(
            "{} is not a valid ID for {of}: {why}",
            p.quoted("id")
        ));
    }
    let of = p.by(&[("sensor", "eines Sensors"), ("control", "eines Ausgangs")])?;
    Some(format!(
        "{} ist keine gültige Kennung {of}: {why}",
        p.quoted("id")
    ))
}

/// Every code this module has a sentence for (`SAID_CODES`): the codes of
/// the service's list (`IssueCode::ALL`), each in both tables.
#[cfg(test)]
pub(crate) const SAID_CODES: [&str; 54] = [
    "out_of_range",
    "above_zero",
    "too_large",
    "below_control_minimum",
    "too_many",
    "too_few",
    "empty",
    "too_long",
    "id_malformed",
    "custom_id_malformed",
    "hardware_id_too_short",
    "hardware_id_empty_segment",
    "hardware_id_bad_character",
    "duplicate_id",
    "unknown_reference",
    "custom_sensor_cycle",
    "mix_cycle",
    "mix_too_deep",
    "sync_ring",
    "mix_input_rpm",
    "other_profile",
    "rpm_needs_calibration",
    "not_a_temperature",
    "points_share_temperature",
    "trigger_gap",
    "linear_ends",
    "auto_limits",
    "stop_above_start",
    "calibration_speed_range",
    "calibration_duties_not_rising",
    "calibration_speeds_fall",
    "slot_taken",
    "anchored_twice",
    "fingerprint_malformed",
    "pump_zero_rpm",
    "pump_ruled_out",
    "pump_needs_minimum",
    "pump_below_floor",
    "curve_falls",
    "curve_standstill",
    "curve_too_low_hot",
    "manual_zero",
    "curve_flat_zero",
    "offset_zero_hot",
    "offset_zero_flat",
    "offset_zero_manual",
    "sid_malformed",
    "external_id_malformed",
    "version_missing",
    "malformed",
    "foreign_hardware",
    "foreign_board",
    "file_unusable",
    "file_sensor_gone",
];

/// The sentence of a code, in the window's language; nothing where the
/// code is one this build does not know or its words are not known.
fn sentence(issue: &Issue, locale: &Locale) -> Option<String> {
    let p = Said { issue, locale };
    let code = issue.code.as_deref()?;
    if locale.language == Language::English {
        english(code, &p)
    } else {
        german(code, &p)
    }
}

/// One German sentence per code (`SENTENCES`).
#[expect(clippy::too_many_lines, reason = "one sentence per code")]
fn german(code: &str, p: &Said<'_>) -> Option<String> {
    let fixed = |text: &str| Some(text.to_owned());
    match code {
        "out_of_range" => Some(format!(
            "Erlaubt sind {} bis {}; eingetragen ist {}.",
            p.amount("min"),
            p.amount("max"),
            p.amount("found")
        )),
        "above_zero" => Some(format!(
            "Erlaubt ist mehr als 0 und höchstens {}; eingetragen ist {}.",
            p.amount("max"),
            p.amount("found")
        )),
        "too_large" => Some(format!(
            "Erlaubt ist höchstens {}; eingetragen ist {}.",
            p.amount("max"),
            p.amount("found")
        )),
        "below_control_minimum" => Some(format!(
            "Der feste Wert darf nicht unter dem Minimum des Ausgangs liegen ({} %); eingetragen sind {} %.",
            p.said("minimum"),
            p.said("found")
        )),
        "too_many" => {
            let things = plural(what(p.issue)?, false)?;
            Some(format!(
                "Erlaubt sind höchstens {} {things}; die Datei hat {}.",
                p.said("max"),
                p.said("found")
            ))
        }
        "too_few" => {
            let things = plural(what(p.issue)?, false)?;
            Some(format!(
                "Hier braucht es mindestens {} {things}.",
                p.said("min")
            ))
        }
        "empty" => p
            .by(&[
                ("identifier", "Die Kennung darf nicht leer sein."),
                ("name", "Der Name darf nicht leer sein."),
                ("sensor", "Hier muss ein Sensor stehen."),
                ("control", "Hier muss ein Ausgang stehen."),
                ("account", "Hier muss ein Konto oder eine Gruppe stehen."),
            ])
            .map(str::to_owned),
        "too_long" => {
            let what = p.by(&[
                ("identifier", "Die Kennung"),
                ("name", "Der Name"),
                ("sensor", "Die Kennung eines Sensors"),
                ("control", "Die Kennung eines Ausgangs"),
            ])?;
            Some(format!(
                "{what} darf höchstens {} Zeichen lang sein.",
                p.said("max")
            ))
        }
        "id_malformed" => fixed(
            "Die Kennung darf nur Kleinbuchstaben, Ziffern, Punkt, Unterstrich, Bindestrich und Schrägstrich enthalten.",
        ),
        "custom_id_malformed" => fixed(
            "Die Kennung eines eigenen Sensors beginnt mit „custom/“ und enthält sonst nur Kleinbuchstaben, Ziffern, Punkt, Unterstrich, Bindestrich und Schrägstrich.",
        ),
        "hardware_id_too_short" => hardware(
            p,
            "Sie braucht mindestens zwei Teile, etwa „lpc/nct6798d/fan/2“.",
        ),
        "hardware_id_empty_segment" => hardware(
            p,
            "Zwischen zwei Schrägstrichen oder an einem Ende fehlt ein Teil.",
        ),
        "hardware_id_bad_character" => hardware(
            p,
            &format!(
                "Das Zeichen {} ist nicht erlaubt – nur a–z, 0–9, Punkt, Unterstrich und Bindestrich.",
                p.quoted("character")
            ),
        ),
        "duplicate_id" => {
            if what(p.issue) == Some("account") {
                return Some(format!("{} ist schon freigegeben.", p.quoted("id")));
            }
            let already = p.by(&[
                ("custom_sensor", "Es gibt schon einen eigenen Sensor"),
                ("curve", "Es gibt schon eine Kurve"),
                ("profile", "Es gibt schon ein Profil"),
                ("sensor", "In der Auswahl steht schon ein Sensor"),
                ("program", "Es gibt schon ein zugelassenes Programm"),
                ("external_sensor", "Das Programm hat schon einen Sensor"),
            ])?;
            Some(format!("{already} mit der Kennung {}.", p.quoted("id")))
        }
        "unknown_reference" => {
            let none = p.by(&[
                ("custom_sensor", "Es gibt keinen eigenen Sensor"),
                ("curve", "Es gibt keine Kurve"),
                ("profile", "Es gibt kein Profil"),
            ])?;
            Some(format!("{none} mit der Kennung {}.", p.quoted("id")))
        }
        "custom_sensor_cycle" => Some(format!(
            "Der eigene Sensor {} wird aus sich selbst berechnet – direkt oder über einen anderen eigenen Sensor.",
            p.quoted("id")
        )),
        "mix_cycle" => Some(format!(
            "Die Kombination {} speist sich selbst – direkt oder über eine andere Kombination.",
            p.quoted("id")
        )),
        "mix_too_deep" => Some(format!(
            "Kombinationen dürfen höchstens {} Ebenen tief ineinanderstecken; {} steckt {} Ebenen tief.",
            p.said("max"),
            p.quoted("id"),
            p.said("found")
        )),
        "sync_ring" => Some(format!(
            "{} folgt einem Ausgang, den am Ende wieder {} steuert – direkt oder über eine andere Sync-Kurve.",
            p.quoted("id"),
            p.quoted("id")
        )),
        "mix_input_rpm" => Some(format!(
            "{} rechnet in rpm, eine Kombination verbindet aber Leistungen in Prozent.",
            p.quoted("id")
        )),
        "other_profile" => Some(format!(
            "Die Kurve {} gehört zum Profil {}; ein Profil nimmt nur seine eigenen Kurven – für seine Ausgänge wie für eine Kombination.",
            p.quoted("id"),
            p.quoted("profile")
        )),
        "rpm_needs_calibration" => Some(format!(
            "{} rechnet in rpm, und {} hat keine Kalibrierung, die eine Drehzahl in eine Leistung umrechnet.",
            p.quoted("curve"),
            p.quoted("control")
        )),
        "not_a_temperature" => Some(format!(
            "{} ist keine Temperatur – ein eigener Sensor verbindet nur Temperaturen.",
            p.quoted("id")
        )),
        "points_share_temperature" => fixed(
            "Zwei Punkte liegen auf derselben Temperatur – welche Leistung dort gilt, bliebe offen.",
        ),
        "trigger_gap" => fixed("Die Lasttemperatur muss über der Ruhetemperatur liegen."),
        "linear_ends" => fixed("Das warme Ende muss wärmer sein als das kalte."),
        "auto_limits" => fixed("Die größte Leistung darf nicht unter der kleinsten liegen."),
        "stop_above_start" => fixed(
            "Die Leistung, bei der der Lüfter stehen bleibt, darf nicht über der liegen, bei der er anläuft.",
        ),
        "calibration_speed_range" => fixed(
            "Die Drehzahl bei voller Leistung darf nicht unter der langsamsten gemessenen liegen.",
        ),
        "calibration_duties_not_rising" => {
            fixed("Die Leistungen einer Kalibrierung müssen von Punkt zu Punkt steigen.")
        }
        "calibration_speeds_fall" => fixed(
            "Die Drehzahlen einer Kalibrierung dürfen nicht fallen, während die Leistung steigt.",
        ),
        "slot_taken" => {
            let other = p.by(&[
                ("drive", "ein anderer Datenträger"),
                ("interface", "eine andere Netzwerkschnittstelle"),
                ("adapter", "ein anderer Grafikadapter"),
                ("card", "eine andere Grafikkarte"),
            ])?;
            Some(format!("Platz {} hält schon {other}.", p.said("slot")))
        }
        "anchored_twice" => {
            let same = p.by(&[
                ("drive", "Derselbe Datenträger"),
                ("interface", "Dieselbe Netzwerkschnittstelle"),
                ("adapter", "Derselbe Grafikadapter"),
                ("card", "Dieselbe Grafikkarte"),
            ])?;
            Some(format!("{same} kann nicht zwei Plätze halten."))
        }
        "fingerprint_malformed" => Some(format!(
            "Der Fingerabdruck muss aus {} Hexziffern in Kleinbuchstaben bestehen; eingetragen ist {}.",
            p.said("length"),
            p.quoted("found")
        )),
        "pump_zero_rpm" => fixed("Eine Pumpe darf nie stillstehen."),
        "pump_ruled_out" => fixed(
            "Ein Ausgang mit der Rolle „Pumpe“ kann nicht zugleich ein Anschluss sein, an dem keine Pumpe hängt.",
        ),
        "pump_needs_minimum" => {
            fixed("Eine Pumpe, die einer Kurve folgt, braucht ein Minimum aus ihrem Datenblatt.")
        }
        "pump_below_floor" => Some(format!(
            "Eine Pumpe läuft von Hand mit mindestens {} %; eingetragen sind {} %.",
            p.said("floor"),
            p.said("found")
        )),
        "curve_falls" => Some(format!(
            "Die Kurve fällt, während es wärmer wird: {} im Kühleren, aber {} im Wärmeren.",
            p.amount("cooler"),
            p.amount("hotter")
        )),
        "curve_standstill" => Some(format!(
            "Die Kurve hält den Lüfter ab {} an – und darüber gibt es nichts mehr.",
            p.temperature("celsius")
        )),
        "curve_too_low_hot" => too_little_in_the_heat(p.issue, "Die Kurve", p.locale),
        // ADR-0253: what keeps a fan at nought, said where it is stored.
        "manual_zero" => fixed(
            "Von Hand auf 0 % gesetzt: Der Lüfter steht still, wie warm es auch wird – nur eine Notfallregel nimmt ihn dann noch hoch.",
        ),
        "curve_flat_zero" => fixed(
            "Eine feste Kurve auf 0 %: Jeder Lüfter, der ihr folgt, steht still, wie warm es auch wird – nur eine Notfallregel nimmt ihn dann noch hoch.",
        ),
        "offset_zero_hot" => Some(format!(
            "Der Versatz von {} Punkten nimmt die Kurve {} bei {}{} von {} % auf 0 % – der Lüfter steht in der Hitze still.",
            p.said("offset"),
            p.quoted("curve"),
            p.temperature("celsius"),
            match p.text("limit") {
                Some("rule") => " (wo die Notfallregel des Prozessors eingreift)",
                Some("device") => " (die Grenze, die das Gerät selbst meldet)",
                _ => "",
            },
            p.said("asked")
        )),
        // Decided on 2026-11-21: an offset on a curve "Fest", the curve by
        // its name, and on a duty set by hand.
        "offset_zero_flat" => Some(format!(
            "Der Versatz von {} Punkten nimmt die feste Kurve {} auf 0 % – der Lüfter steht immer still.",
            p.said("offset"),
            p.quoted("curve")
        )),
        "offset_zero_manual" => Some(format!(
            "Der Versatz von {} Punkten nimmt den von Hand gesetzten Wert von {} % auf 0 % – der Lüfter steht immer still.",
            p.said("offset"),
            p.said("percent")
        )),
        "sid_malformed" => Some(format!(
            "{} ist keine SID – ein Konto oder eine Gruppe steht dort mit ihrer SID, etwa „S-1-5-21-…-1001“.",
            p.quoted("id")
        )),
        "external_id_malformed" => fixed(
            "Die Kennung eines Programms oder seines Sensors enthält 1 bis 32 Zeichen, nur Kleinbuchstaben, Ziffern und Bindestrich.",
        ),
        "version_missing" => fixed("Die Datei sagt nicht, zu welcher Version sie gehört."),
        "malformed" => fixed("Die Datei hat nicht die Form einer HardwareCockpit-Konfiguration."),
        "foreign_hardware"
            if p.number("count")
                .is_some_and(|count| (count - 1.0).abs() < f64::EPSILON) =>
        {
            fixed(
                "Die Datei ordnet ein Gerät dieser Art zu, und es steckt nicht in diesem Rechner – die Kurven dazu gelten anderer Hardware.",
            )
        }
        "foreign_hardware" => Some(format!(
            "Die Datei ordnet {} Geräte dieser Art zu, und keines davon steckt in diesem Rechner – die Kurven dazu gelten anderer Hardware.",
            p.said("count")
        )),
        "foreign_board" => Some(format!(
            "Die Datei wurde auf einem anderen Mainboard exportiert ({} {}) – ein Lüfteranschluss dort kann hier an etwas anderem hängen, etwa an der Pumpe.",
            p.said("maker"),
            p.said("product")
        )),
        "file_unusable" => fixed("Die Datei lässt sich als Ganzes nicht verwenden."),
        "file_sensor_gone" => Some(format!(
            "{} ist ein Datei-Sensor, und Datei-Sensoren liest HardwareCockpit nicht mehr – er hat keinen Wert. Ein Programm liefert seine Werte jetzt über den Dienst, nachdem es zugelassen wurde.",
            p.quoted("id")
        )),
        _ => None,
    }
}

/// One English sentence per code, saying what the German says, in the
/// window's words for the same things (`SENTENCES_EN`): "output", "duty",
/// and "combination" for a mix curve.
#[expect(clippy::too_many_lines, reason = "one sentence per code")]
fn english(code: &str, p: &Said<'_>) -> Option<String> {
    let fixed = |text: &str| Some(text.to_owned());
    match code {
        "out_of_range" => Some(format!(
            "Allowed: {} to {}; entered: {}.",
            p.amount("min"),
            p.amount("max"),
            p.amount("found")
        )),
        "above_zero" => Some(format!(
            "Allowed: more than 0 and at most {}; entered: {}.",
            p.amount("max"),
            p.amount("found")
        )),
        "too_large" => Some(format!(
            "Allowed: at most {}; entered: {}.",
            p.amount("max"),
            p.amount("found")
        )),
        "below_control_minimum" => Some(format!(
            "The fixed value must not be below the output's minimum ({} %); entered: {} %.",
            p.said("minimum"),
            p.said("found")
        )),
        "too_many" => {
            let things = plural(what(p.issue)?, true)?;
            Some(format!(
                "At most {} {things} are allowed; the file has {}.",
                p.said("max"),
                p.said("found")
            ))
        }
        "too_few" => {
            let things = plural(what(p.issue)?, true)?;
            Some(format!(
                "At least {} {things} are needed here.",
                p.said("min")
            ))
        }
        "empty" => p
            .by(&[
                ("identifier", "The ID must not be empty."),
                ("name", "The name must not be empty."),
                ("sensor", "A sensor is needed here."),
                ("control", "An output is needed here."),
                ("account", "An account or a group is needed here."),
            ])
            .map(str::to_owned),
        "too_long" => {
            let what = p.by(&[
                ("identifier", "The ID"),
                ("name", "The name"),
                ("sensor", "A sensor's ID"),
                ("control", "An output's ID"),
            ])?;
            Some(format!(
                "{what} may be at most {} characters long.",
                p.said("max")
            ))
        }
        "id_malformed" => fixed(
            "The ID may contain only lower-case letters, digits, full stop, underscore, hyphen and slash.",
        ),
        "custom_id_malformed" => fixed(
            "A custom sensor's ID begins with “custom/” and otherwise contains only lower-case letters, digits, full stop, underscore, hyphen and slash.",
        ),
        "hardware_id_too_short" => hardware(
            p,
            "It needs at least two parts, such as “lpc/nct6798d/fan/2”.",
        ),
        "hardware_id_empty_segment" => {
            hardware(p, "A part is missing between two slashes or at one end.")
        }
        "hardware_id_bad_character" => hardware(
            p,
            &format!(
                "The character {} is not allowed – only a–z, 0–9, full stop, underscore and hyphen.",
                p.quoted("character")
            ),
        ),
        "duplicate_id" => {
            if what(p.issue) == Some("account") {
                return Some(format!("{} is approved already.", p.quoted("id")));
            }
            let already = p.by(&[
                ("custom_sensor", "There is already a custom sensor"),
                ("curve", "There is already a curve"),
                ("profile", "There is already a profile"),
                ("sensor", "The selection already has a sensor"),
                ("program", "There is already an allowed program"),
                ("external_sensor", "The program already has a sensor"),
            ])?;
            Some(format!("{already} with the ID {}.", p.quoted("id")))
        }
        "unknown_reference" => {
            let none = p.by(&[
                ("custom_sensor", "There is no custom sensor"),
                ("curve", "There is no curve"),
                ("profile", "There is no profile"),
            ])?;
            Some(format!("{none} with the ID {}.", p.quoted("id")))
        }
        "custom_sensor_cycle" => Some(format!(
            "The custom sensor {} is computed from itself – directly or through another custom sensor.",
            p.quoted("id")
        )),
        "mix_cycle" => Some(format!(
            "The combination {} feeds itself – directly or through another combination.",
            p.quoted("id")
        )),
        "mix_too_deep" => Some(format!(
            "Combinations may be nested at most {} levels deep; {} is nested {} levels deep.",
            p.said("max"),
            p.quoted("id"),
            p.said("found")
        )),
        "sync_ring" => Some(format!(
            "{} follows an output that, in the end, {} controls again – directly or through another sync curve.",
            p.quoted("id"),
            p.quoted("id")
        )),
        "mix_input_rpm" => Some(format!(
            "{} works in rpm, but a combination joins duties in percent.",
            p.quoted("id")
        )),
        "other_profile" => Some(format!(
            "The curve {} belongs to the profile {}; a profile takes only its own curves – for its outputs as for a combination.",
            p.quoted("id"),
            p.quoted("profile")
        )),
        "rpm_needs_calibration" => Some(format!(
            "{} works in rpm, and {} has no calibration that turns a speed into a duty.",
            p.quoted("curve"),
            p.quoted("control")
        )),
        "not_a_temperature" => Some(format!(
            "{} is not a temperature – a custom sensor joins only temperatures.",
            p.quoted("id")
        )),
        "points_share_temperature" => fixed(
            "Two points lie at the same temperature – which duty applies there would be left open.",
        ),
        "trigger_gap" => fixed("The load temperature must be above the idle temperature."),
        "linear_ends" => fixed("The warm end must be warmer than the cold one."),
        "auto_limits" => fixed("The highest duty must not be below the lowest."),
        "stop_above_start" => {
            fixed("The duty at which the fan stops must not be above the one at which it starts.")
        }
        "calibration_speed_range" => {
            fixed("The speed at full duty must not be below the slowest one measured.")
        }
        "calibration_duties_not_rising" => {
            fixed("The duties of a calibration must rise from point to point.")
        }
        "calibration_speeds_fall" => {
            fixed("The speeds of a calibration must not fall while the duty rises.")
        }
        "slot_taken" => {
            let other = p.by(&[
                ("drive", "another drive"),
                ("interface", "another network interface"),
                ("adapter", "another graphics adapter"),
                ("card", "another graphics card"),
            ])?;
            Some(format!(
                "Slot {} is already held by {other}.",
                p.said("slot")
            ))
        }
        "anchored_twice" => {
            let same = p.by(&[
                ("drive", "The same drive"),
                ("interface", "The same network interface"),
                ("adapter", "The same graphics adapter"),
                ("card", "The same graphics card"),
            ])?;
            Some(format!("{same} cannot hold two slots."))
        }
        "fingerprint_malformed" => Some(format!(
            "The fingerprint must consist of {} lower-case hex digits; entered: {}.",
            p.said("length"),
            p.quoted("found")
        )),
        "pump_zero_rpm" => fixed("A pump must never stand still."),
        "pump_ruled_out" => fixed(
            "An output with the role “Pump” cannot at the same time be a header with no pump on it.",
        ),
        "pump_needs_minimum" => {
            fixed("A pump that follows a curve needs a minimum from its data sheet.")
        }
        "pump_below_floor" => Some(format!(
            "A pump set by hand runs at {} % at least; entered: {} %.",
            p.said("floor"),
            p.said("found")
        )),
        "curve_falls" => Some(format!(
            "The curve falls as it gets warmer: {} where it is cooler, but {} where it is warmer.",
            p.amount("cooler"),
            p.amount("hotter")
        )),
        "curve_standstill" => Some(format!(
            "The curve stops the fan from {} – and there is nothing above that.",
            p.temperature("celsius")
        )),
        "curve_too_low_hot" => too_little_in_the_heat(p.issue, "The curve", p.locale),
        "manual_zero" => fixed(
            "Set by hand to 0 %: the fan stands still however warm it gets – only an emergency rule takes it up then.",
        ),
        "curve_flat_zero" => fixed(
            "A fixed curve at 0 %: every fan that follows it stands still however warm it gets – only an emergency rule takes it up then.",
        ),
        "offset_zero_hot" => Some(format!(
            "The offset of {} points takes the curve {} from {} % to 0 % at {}{} – the fan stands still in the heat.",
            p.said("offset"),
            p.quoted("curve"),
            p.said("asked"),
            p.temperature("celsius"),
            match p.text("limit") {
                Some("rule") => " (where the processor’s emergency rule steps in)",
                Some("device") => " (the limit the device itself reports)",
                _ => "",
            }
        )),
        "offset_zero_flat" => Some(format!(
            "The offset of {} points takes the fixed curve {} to 0 % – the fan always stands still.",
            p.said("offset"),
            p.quoted("curve")
        )),
        "offset_zero_manual" => Some(format!(
            "The offset of {} points takes the duty of {} % set by hand to 0 % – the fan always stands still.",
            p.said("offset"),
            p.said("percent")
        )),
        "sid_malformed" => Some(format!(
            "{} is not a SID – an account or a group stands there by its SID, such as “S-1-5-21-…-1001”.",
            p.quoted("id")
        )),
        "external_id_malformed" => fixed(
            "The ID of a program or of one of its sensors has 1 to 32 characters, only lower-case letters, digits and hyphens.",
        ),
        "version_missing" => fixed("The file does not say which version it belongs to."),
        "malformed" => {
            fixed("The file does not have the shape of a HardwareCockpit configuration.")
        }
        "foreign_hardware"
            if p.number("count")
                .is_some_and(|count| (count - 1.0).abs() < f64::EPSILON) =>
        {
            fixed(
                "The file assigns a device of this kind, and it is not in this computer – the curves for it are meant for other hardware.",
            )
        }
        "foreign_hardware" => Some(format!(
            "The file assigns {} devices of this kind, and none of them is in this computer – the curves for them are meant for other hardware.",
            p.said("count")
        )),
        "foreign_board" => Some(format!(
            "The file was exported on another mainboard ({} {}) – a fan header there may be wired to something else here, the pump for instance.",
            p.said("maker"),
            p.said("product")
        )),
        "file_unusable" => fixed("The file cannot be used as a whole."),
        "file_sensor_gone" => Some(format!(
            "{} is a file sensor, and HardwareCockpit no longer reads file sensors – it has no reading. A program now delivers its readings through the service, once it has been allowed.",
            p.quoted("id")
        )),
        _ => None,
    }
}

/// What an issue says, in the window's language - or in English, as the
/// service wrote it, where this build has no sentence for it.
pub(crate) fn issue_said(issue: &Issue, locale: &Locale) -> String {
    sentence(issue, locale).unwrap_or_else(|| issue.message.clone())
}

/// An issue as one line: where it is, then what is wrong there; the file as
/// a whole has no place, and the line is what is wrong alone.
pub(crate) fn issue_line(
    issue: &Issue,
    config: Option<&hwcockpit_config::Config>,
    locale: &Locale,
) -> String {
    let what = issue_said(issue, locale);
    match issue_place(&issue.path, config, locale) {
        Some(place) => format!("{place}: {what}"),
        None => what,
    }
}

/// The warnings a refused store brings, as sentences after one another
/// (`warnings_said`): only those with a code, each once, each ending in its
/// stop.
pub(crate) fn warnings_said(issues: &[Issue], locale: &Locale) -> String {
    let mut said: Vec<String> = Vec::new();
    for issue in issues.iter().filter(|issue| issue.code.is_some()) {
        let sentence = issue_said(issue, locale).trim().to_owned();
        if sentence.is_empty() {
            continue;
        }
        let sentence = if sentence.ends_with(['.', '!', '?', '…']) {
            sentence
        } else {
            format!("{sentence}.")
        };
        if !said.contains(&sentence) {
            said.push(sentence);
        }
    }
    said.join(" ")
}

/// Where in the file a section begins, by its name in the path (`SECTIONS`,
/// `SECTIONS_EN`).
fn section(path: &str, english: bool) -> Option<&'static str> {
    Some(match (path, english) {
        ("curves", false) => "Kurven",
        ("curves", true) => "Curves",
        ("profiles", false) => "Profile",
        ("profiles", true) => "Profiles",
        ("controls", false) => "Ausgänge",
        ("controls", true) => "Outputs",
        ("sensors.custom", false) => "Eigene Sensoren",
        ("sensors.custom", true) => "Custom sensors",
        ("api_clients", false) => "Zugelassene Programme",
        ("api_clients", true) => "Allowed programs",
        ("sensors", false) => "Sensoren",
        ("sensors", true) => "Sensors",
        ("general.cycle_ms", false) => "Regelzyklus",
        ("general.cycle_ms", true) => "Control cycle",
        ("general.history_minutes", false) => "Verlauf",
        ("general.history_minutes", true) => "History",
        ("active_profile", false) => "Aktives Profil",
        ("active_profile", true) => "Active profile",
        ("schema_version", false) => "Version der Datei",
        ("schema_version", true) => "File version",
        _ => return None,
    })
}

/// A field inside one curve, sensor, control or profile, by the shape of
/// what follows it in the path - `#` for a number, `@` for a key - with the
/// numbers counted from one and the keys as they came (`FIELDS`,
/// `FIELDS_EN`).
#[expect(
    clippy::too_many_lines,
    reason = "the table of fields in both languages"
)]
fn field(shape: &str, at: &[usize], keys: &[String], english: bool) -> Option<String> {
    let first = at.first().copied().unwrap_or_default();
    let second = at.get(1).copied().unwrap_or_default();
    let key = keys.first().map_or("", String::as_str);
    let plain = |german: &str, english_word: &str| {
        Some(if english { english_word } else { german }.to_owned())
    };
    match shape {
        ".id" => plain("Kennung", "ID"),
        ".name" => plain("Name", "Name"),
        ".profile" => plain("Profil", "Profile"),
        ".sensor" => plain("Sensor", "Sensor"),
        ".sensors" => plain("Sensoren", "Sensors"),
        ".sensors[#]" => Some(format!("Sensor {first}")),
        ".sensors[#].id" => Some(if english {
            format!("Sensor {first}, ID")
        } else {
            format!("Sensor {first}, Kennung")
        }),
        ".sensors[#].name" => Some(if english {
            format!("Sensor {first}, name")
        } else {
            format!("Sensor {first}, Name")
        }),
        ".sensors[#].kind" => Some(if english {
            format!("Sensor {first}, kind")
        } else {
            format!("Sensor {first}, Art")
        }),
        ".validity_s" => plain("Gültigkeit", "Validity"),
        ".account" => plain("Konto", "Account"),
        ".window_s" => plain("Zeitfenster", "Time window"),
        ".offset.celsius" => plain("Verschiebung", "Shift"),
        ".offset.factor" => plain("Faktor", "Factor"),
        ".offset.percent" => plain("Abstand", "Offset"),
        ".points" => plain("Punkte", "Points"),
        ".points[#]" => Some(if english {
            format!("Point {first}")
        } else {
            format!("Punkt {first}")
        }),
        ".points[#][#]" => Some(match (english, second == 1) {
            (false, true) => format!("Punkt {first}, Temperatur"),
            (false, false) => format!("Punkt {first}, Leistung"),
            (true, true) => format!("Point {first}, temperature"),
            (true, false) => format!("Point {first}, duty"),
        }),
        ".hysteresis.celsius" => plain("Hysterese", "Hysteresis"),
        ".min_celsius" => plain("Untere Temperatur", "Lower temperature"),
        ".max_celsius" => plain("Obere Temperatur", "Upper temperature"),
        ".min_percent" => plain("Kleinste Leistung", "Lowest duty"),
        ".max_percent" => plain("Größte Leistung", "Highest duty"),
        ".idle_celsius" => plain("Ruhetemperatur", "Idle temperature"),
        ".load_celsius" => plain("Lasttemperatur", "Load temperature"),
        ".idle_percent" => plain("Ruheleistung", "Idle duty"),
        ".load_percent" => plain("Lastleistung", "Load duty"),
        ".hold_s" => plain("Haltezeit", "Hold time"),
        ".target_celsius" => plain("Zieltemperatur", "Target temperature"),
        ".deadband" => plain("Totband", "Deadband"),
        ".step_per_s" => plain("Schrittweite", "Step size"),
        ".control" => plain("Ausgang", "Output"),
        ".percent" => plain("Leistung", "Duty"),
        ".curves" => plain("Eingänge", "Inputs"),
        ".curves[#]" => Some(if english {
            format!("Input {first}")
        } else {
            format!("Eingang {first}")
        }),
        ".assignments" => plain("Zuordnungen", "Assignments"),
        ".assignments[@]" => Some(if english {
            format!("Assignment for {key}")
        } else {
            format!("Zuordnung für {key}")
        }),
        ".assignments[@].percent" => Some(if english {
            format!("Assignment for {key}, duty")
        } else {
            format!("Zuordnung für {key}, Leistung")
        }),
        ".assignments[@].curve" => Some(if english {
            format!("Assignment for {key}, curve")
        } else {
            format!("Zuordnung für {key}, Kurve")
        }),
        ".paired_sensor" => plain("Drehzahlsensor", "Speed sensor"),
        ".params.offset" => plain("Offset", "Offset"),
        ".params.minimum" => plain("Minimum", "Minimum"),
        ".params.step_up" => plain("Schritt aufwärts", "Step up"),
        ".params.step_down" => plain("Schritt abwärts", "Step down"),
        ".params.start" => plain("Start", "Start"),
        ".params.stop" => plain("Stopp", "Stop"),
        ".calibration.start" => plain("Kalibrierung, Start", "Calibration, start"),
        ".calibration.stop" => plain("Kalibrierung, Stopp", "Calibration, stop"),
        ".calibration.rpm_max" => plain("Kalibrierung, Höchstdrehzahl", "Calibration, top speed"),
        ".calibration.table" => plain("Kalibrierung, Messpunkte", "Calibration, measured points"),
        ".calibration.table[#][#]" => Some(match (english, second == 1) {
            (false, true) => format!("Kalibrierung, Messpunkt {first}, Leistung"),
            (false, false) => format!("Kalibrierung, Messpunkt {first}, Drehzahl"),
            (true, true) => format!("Calibration, measured point {first}, duty"),
            (true, false) => format!("Calibration, measured point {first}, speed"),
        }),
        ".on_error.fixed" => plain("Fehlerverhalten", "Failure behaviour"),
        ".zero_rpm_allowed" => plain("Stillstand erlaubt", "Standstill allowed"),
        ".pump_ruled_out" => plain("Keine Pumpe", "No pump"),
        _ => None,
    }
}

/// The rest of a path after the thing it is about, as a shape and what was
/// in it: `.points[3][0]` is `.points[#][#]` with 4 and 1.
fn shape_of(rest: &str) -> (String, Vec<usize>, Vec<String>) {
    let mut shape = String::new();
    let mut at = Vec::new();
    let mut keys = Vec::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        if c != '[' {
            shape.push(c);
            continue;
        }
        let inside: String = chars.by_ref().take_while(|c| *c != ']').collect();
        if !inside.is_empty() && inside.bytes().all(|b| b.is_ascii_digit()) {
            at.push(inside.parse::<usize>().unwrap_or_default() + 1);
            shape.push_str("[#]");
        } else {
            keys.push(inside);
            shape.push_str("[@]");
        }
    }
    (shape, at, keys)
}

/// A name from the file, or the position where it has none to give
/// (`named`).
fn named(kind: &str, name: Option<&str>, index: usize, locale: &Locale) -> String {
    match name.map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) => format!("{kind} {}", in_quotes(name, locale)),
        None => format!("{kind} {}", index + 1),
    }
}

/// The thing a path begins with - a curve, a sensor, a profile, a control -
/// in words, and what is left of the path after it.
fn thing_of<'a>(
    path: &'a str,
    config: Option<&hwcockpit_config::Config>,
    locale: &Locale,
) -> Option<(String, &'a str)> {
    let english = locale.language == Language::English;
    for section in ["curves", "profiles", "sensors.custom", "api_clients"] {
        let Some(after) = path
            .strip_prefix(section)
            .and_then(|after| after.strip_prefix('['))
        else {
            continue;
        };
        let Some((position, rest)) = after.split_once(']') else {
            continue;
        };
        let Ok(index) = position.parse::<usize>() else {
            continue;
        };
        let (kind, name) = match section {
            "curves" => (
                if english { "Curve" } else { "Kurve" },
                config.and_then(|config| {
                    config
                        .curves
                        .get(index)
                        .map(hwcockpit_config::CurveDef::name)
                }),
            ),
            "profiles" => (
                if english { "Profile" } else { "Profil" },
                config.and_then(|config| {
                    config
                        .profiles
                        .get(index)
                        .map(|profile| profile.name.as_str())
                }),
            ),
            // A program allowed to deliver sensors of its own (ADR-0214), by
            // the name it gave itself.
            "api_clients" => (
                if english { "Program" } else { "Programm" },
                config.and_then(|config| {
                    config
                        .api_clients
                        .get(index)
                        .map(|client| client.name.as_str())
                }),
            ),
            _ => (
                if english {
                    "Custom sensor"
                } else {
                    "Eigener Sensor"
                },
                config.and_then(|config| {
                    config
                        .sensors
                        .custom
                        .get(index)
                        .map(hwcockpit_config::CustomSensor::name)
                }),
            ),
        };
        return Some((named(kind, name, index, locale), rest));
    }
    let after = path.strip_prefix("controls[")?;
    let (id, rest) = after.split_once(']')?;
    let kind = if english { "Output" } else { "Ausgang" };
    let name = config
        .and_then(|config| config.controls.get(id))
        .and_then(|control| control.name.as_deref())
        .map(str::trim)
        .filter(|name| !name.is_empty());
    Some((
        match name {
            Some(name) => format!("{kind} {}", in_quotes(name, locale)),
            None => format!("{kind} {id}"),
        },
        rest,
    ))
}

/// Where an issue is, in words where they can be found: `curves[2].points[3]`
/// is „Kurve „CPU“, Punkt 4“ with the document at hand, „Kurve 3, Punkt 4“
/// without it. A path this cannot read is given back as it came, and an
/// empty one - the file as a whole - as none.
pub(crate) fn issue_place(
    path: &str,
    config: Option<&hwcockpit_config::Config>,
    locale: &Locale,
) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let english = locale.language == Language::English;
    if let Some(section) = section(path, english) {
        return Some(section.to_owned());
    }
    let Some((thing, rest)) = thing_of(path, config, locale) else {
        return Some(path.to_owned());
    };
    if rest.is_empty() {
        return Some(thing);
    }
    let (shape, at, keys) = shape_of(rest);
    Some(match field(&shape, &at, &keys, english) {
        Some(field) => format!("{thing}, {field}"),
        None => format!("{thing}, {}", rest.strip_prefix('.').unwrap_or(rest)),
    })
}

/// The heading of the folded part that keeps the service's own words
/// (`TECHNICAL_DETAILS`).
pub(crate) fn technical_details(locale: &Locale) -> &'static str {
    match locale.language {
        Language::English => "Technical details",
        Language::German => "Technische Details",
    }
}

/// Why a file that is not JSON cannot be imported, with where the reader
/// stopped where that came along.
pub(crate) fn not_json_said(data: Option<&serde_json::Value>, locale: &Locale) -> String {
    let at = shared::number_in(data, "line").zip(shared::number_in(data, "column"));
    let plain = shared::plain;
    match (locale.language, at) {
        (Language::English, None) => "The file is not valid JSON.".to_owned(),
        (Language::English, Some((line, column))) => format!(
            "The file is not valid JSON (line {}, column {}).",
            plain(line),
            plain(column)
        ),
        (Language::German, None) => "Die Datei ist kein gültiges JSON.".to_owned(),
        (Language::German, Some((line, column))) => format!(
            "Die Datei ist kein gültiges JSON (Zeile {}, Spalte {}).",
            plain(line),
            plain(column)
        ),
    }
}

#[cfg(test)]
mod tests {
    //! The codes this module says, and the places of `issue_place`.

    use serde_json::json;

    use super::*;
    use crate::words::locale::Unit;

    /// Where an issue is, in words, with the document at hand and without
    /// it, as the import's dialog says it.
    #[test]
    fn a_place_is_said_in_words_where_they_can_be_found() {
        let de = Locale::GERMAN;
        let en = Locale::restore(Some("en"), None, "en-GB");
        assert_eq!(
            issue_place("curves[2].points[3][1]", None, &de).as_deref(),
            Some("Kurve 3, Punkt 4, Leistung")
        );
        assert_eq!(
            issue_place("curves[2].points[3][0]", None, &en).as_deref(),
            Some("Curve 3, Point 4, temperature")
        );
        assert_eq!(issue_place("", None, &de), None);
        assert_eq!(issue_place("curves", None, &de).as_deref(), Some("Kurven"));
        assert_eq!(
            issue_place("controls[pwm/0].calibration.table[1][0]", None, &de).as_deref(),
            Some("Ausgang pwm/0, Kalibrierung, Messpunkt 2, Leistung")
        );
        assert_eq!(
            issue_place("profiles[0].assignments[pwm/1].curve", None, &de).as_deref(),
            Some("Profil 1, Zuordnung für pwm/1, Kurve")
        );
        assert_eq!(
            issue_place("something.else", None, &de).as_deref(),
            Some("something.else")
        );
        assert_eq!(
            issue_place("curves[0].brand_new", None, &de).as_deref(),
            Some("Kurve 1, brand_new")
        );
        let config = crate::contents::tests::a_config(json!({
            "curves": [{ "profile": "p", "type": "flat", "id": "c", "name": "CPU", "percent": 40 }],
        }));
        assert_eq!(
            issue_place("curves[0].percent", Some(&config), &de).as_deref(),
            Some("Kurve „CPU“, Leistung")
        );
        assert_eq!(
            not_json_said(Some(&json!({ "line": 3, "column": 7 })), &de),
            "Die Datei ist kein gültiges JSON (Zeile 3, Spalte 7)."
        );
        assert_eq!(not_json_said(None, &en), "The file is not valid JSON.");
        assert_eq!(technical_details(&de), "Technische Details");
    }

    fn issue(value: serde_json::Value) -> Issue {
        serde_json::from_value(value).expect("an issue")
    }

    #[test]
    fn a_bound_is_said_in_the_unit_the_field_takes() {
        let entry = issue(json!({
            "path": "safety.emergency.enter_celsius", "message": "must be between 60 and 110 - found 130",
            "code": "out_of_range", "params": { "min": 60, "max": 110, "found": 130, "unit": "celsius" },
        }));
        assert_eq!(
            issue_said(&entry, &Locale::GERMAN),
            "Erlaubt sind 60 °C bis 110 °C; eingetragen ist 130 °C."
        );
        let fahrenheit = Locale::GERMAN.in_unit(Unit::Fahrenheit);
        assert_eq!(
            issue_said(&entry, &fahrenheit),
            "Erlaubt sind 140 °F bis 230 °F; eingetragen ist 266 °F."
        );
        let below = issue(json!({
            "path": "safety.emergency.exit_below_kelvin", "message": "",
            "code": "out_of_range", "params": { "min": 5, "max": 30, "found": 2.5, "unit": "kelvin" },
        }));
        assert_eq!(
            issue_said(&below, &Locale::GERMAN),
            "Erlaubt sind 5 K bis 30 K; eingetragen ist 2,5 K."
        );
        assert_eq!(
            issue_said(&below, &fahrenheit),
            "Erlaubt sind 9 °F bis 54 °F; eingetragen ist 4,5 °F."
        );
    }

    #[test]
    fn the_findings_about_the_accounts_are_said_and_others_in_english() {
        let twice = issue(json!({
            "path": "security.operators[1]", "message": "listed twice",
            "code": "duplicate_id", "params": { "id": "S-1-5-32-545", "what": "account" },
        }));
        assert_eq!(
            issue_said(&twice, &Locale::GERMAN),
            "„S-1-5-32-545“ ist schon freigegeben."
        );
        let malformed = issue(json!({
            "path": "security.operators[0]", "message": "not a SID",
            "code": "sid_malformed", "params": { "id": "nobody" },
        }));
        assert_eq!(
            issue_said(&malformed, &Locale::restore(Some("en"), None, "en-GB")),
            "“nobody” is not a SID – an account or a group stands there by its SID, such as “S-1-5-21-…-1001”."
        );
        let other = issue(json!({
            "path": "curves[0]", "message": "Something new is wrong",
            "code": "something_new",
        }));
        assert_eq!(
            issue_said(&other, &Locale::GERMAN),
            "Something new is wrong"
        );
    }

    /// An issue as the service sends one.
    fn an_issue(code: Option<&str>, params: &serde_json::Value, path: &str) -> Issue {
        issue(json!({
            "path": path, "message": "the English sentence", "code": code, "params": params,
        }))
    }

    /// What the service sends with each code - the keys of
    /// `IssueCode::keys` in `validate.rs` (`SENT`).
    #[expect(
        clippy::too_many_lines,
        reason = "one row for each code of the service's list, and no other"
    )]
    fn sent() -> Vec<(&'static str, serde_json::Value)> {
        vec![
            (
                "out_of_range",
                json!({ "min": -50, "max": 200, "found": 300.5, "unit": "celsius" }),
            ),
            (
                "above_zero",
                json!({ "max": 100, "found": 0, "unit": "percent_per_second" }),
            ),
            (
                "too_large",
                json!({ "max": 1440, "found": 5000, "unit": "minutes" }),
            ),
            (
                "below_control_minimum",
                json!({ "minimum": 30, "found": 20 }),
            ),
            (
                "too_many",
                json!({ "what": "custom_sensors", "max": 64, "found": 65 }),
            ),
            ("too_few", json!({ "what": "points", "min": 2 })),
            ("empty", json!({ "what": "name" })),
            ("too_long", json!({ "what": "control", "max": 64 })),
            ("id_malformed", json!({})),
            ("custom_id_malformed", json!({})),
            (
                "hardware_id_too_short",
                json!({ "what": "sensor", "id": "cpu" }),
            ),
            (
                "hardware_id_empty_segment",
                json!({ "what": "control", "id": "a//b" }),
            ),
            (
                "hardware_id_bad_character",
                json!({ "what": "sensor", "id": "A/b", "character": "A" }),
            ),
            ("duplicate_id", json!({ "what": "curve", "id": "cpu" })),
            (
                "unknown_reference",
                json!({ "what": "profile", "id": "laut" }),
            ),
            ("custom_sensor_cycle", json!({ "id": "custom/a" })),
            // A curve by its name since 2026-11-21, and a profile and an
            // output as well - each by its identifier only where it has no
            // name, and where the identifier is the subject (`duplicate_id`,
            // `unknown_reference`, the malformed ones).
            ("mix_cycle", json!({ "id": "Kreis A" })),
            (
                "mix_too_deep",
                json!({ "id": "Ebene 5", "max": 4, "found": 5 }),
            ),
            ("sync_ring", json!({ "id": "Folgt Gehäuse" })),
            ("mix_input_rpm", json!({ "id": "Schnell 2" })),
            (
                "other_profile",
                json!({ "id": "CPU leise", "profile": "Leise" }),
            ),
            (
                "rpm_needs_calibration",
                json!({ "curve": "Schnell 2", "control": "Gehäuse hinten" }),
            ),
            ("not_a_temperature", json!({ "id": "lpc/nct6798d/fan/1" })),
            ("points_share_temperature", json!({})),
            ("trigger_gap", json!({})),
            ("linear_ends", json!({})),
            ("auto_limits", json!({})),
            ("stop_above_start", json!({})),
            ("calibration_speed_range", json!({})),
            ("calibration_duties_not_rising", json!({})),
            ("calibration_speeds_fall", json!({})),
            ("slot_taken", json!({ "what": "drive", "slot": 3 })),
            ("anchored_twice", json!({ "what": "card" })),
            (
                "fingerprint_malformed",
                json!({ "length": 16, "found": "abc" }),
            ),
            ("pump_zero_rpm", json!({})),
            ("pump_ruled_out", json!({})),
            ("pump_needs_minimum", json!({})),
            ("pump_below_floor", json!({ "floor": 60, "found": 10 })),
            (
                "curve_falls",
                json!({ "cooler": 62, "hotter": 43, "unit": "percent" }),
            ),
            ("curve_standstill", json!({ "celsius": 87 })),
            (
                "curve_too_low_hot",
                json!({ "celsius": 70, "found": 20, "minimum": 40, "limit": "assumed", "what": "drive" }),
            ),
            ("manual_zero", json!({})),
            ("curve_flat_zero", json!({})),
            (
                "offset_zero_hot",
                json!({ "asked": 60, "celsius": 95, "curve": "Leise", "limit": "rule", "offset": -60 }),
            ),
            (
                "offset_zero_flat",
                json!({ "curve": "Fest 20 %", "offset": -20 }),
            ),
            (
                "offset_zero_manual",
                json!({ "offset": -20, "percent": 20 }),
            ),
            ("sid_malformed", json!({ "id": "BUILTIN\\Users" })),
            ("external_id_malformed", json!({})),
            ("version_missing", json!({})),
            ("malformed", json!({})),
            ("foreign_hardware", json!({ "count": 2 })),
            (
                "foreign_board",
                json!({ "maker": "ASUSTeK COMPUTER INC.", "product": "P8Z77-I DELUXE" }),
            ),
            ("file_unusable", json!({})),
            ("file_sensor_gone", json!({ "id": "file/wasser" })),
        ]
    }

    /// The sent parameters of one code.
    fn sent_for(code: &str) -> serde_json::Value {
        sent()
            .into_iter()
            .find(|(each, _)| *each == code)
            .map(|(_, params)| params)
            .expect("a code of the table")
    }

    /// `issue_said` of an issue with these parameters, in German.
    fn german(code: &str, params: &serde_json::Value) -> String {
        issue_said(&an_issue(Some(code), params, ""), &Locale::GERMAN)
    }

    #[test]
    fn says_every_code_in_both_languages_with_what_came_with_it() {
        let en = Locale::restore(Some("en"), None, "en-GB");
        for (code, params) in sent() {
            for locale in [Locale::GERMAN, en] {
                let said = issue_said(&an_issue(Some(code), &params, ""), &locale);
                assert_ne!(said, "the English sentence", "{code}");
                assert!(
                    !said.contains("NaN") && !said.contains('?'),
                    "{code}: {said}"
                );
                // Every number and name that was sent appears in the
                // sentence, a number in the tag's notation; the closed words
                // are translated rather than repeated.
                for (key, value) in params.as_object().expect("an object") {
                    if ["what", "unit", "limit"].contains(&key.as_str()) {
                        continue;
                    }
                    let written = match value {
                        serde_json::Value::Number(number) => {
                            shared::decimal(&locale, number.as_f64().expect("a number"))
                        }
                        other => other.as_str().expect("a word").to_owned(),
                    };
                    assert!(said.contains(&written), "{code}, {key}: {said}");
                }
            }
        }
    }

    #[test]
    fn has_a_sentence_for_every_code_it_was_built_with_and_for_no_other() {
        let mut said: Vec<&str> = SAID_CODES.to_vec();
        said.sort_unstable();
        let mut built: Vec<&str> = hwcockpit_config::IssueCode::ALL
            .iter()
            .map(|code| code.as_str())
            .collect();
        built.sort_unstable();
        assert_eq!(said, built);
        let mut table: Vec<&str> = sent().into_iter().map(|(code, _)| code).collect();
        table.sort_unstable();
        assert_eq!(table, built);
    }

    /// ADR-0253's three warnings, word for word in both languages: a duty of
    /// nought by hand, a fixed curve at nought, and an offset that takes a
    /// curve to nought where the processor's emergency rule steps in.
    #[test]
    fn says_what_keeps_a_fan_at_nought() {
        assert_eq!(
            german("manual_zero", &sent_for("manual_zero")),
            "Von Hand auf 0 % gesetzt: Der Lüfter steht still, wie warm es auch wird – nur eine Notfallregel nimmt ihn dann noch hoch."
        );
        assert_eq!(
            german("curve_flat_zero", &sent_for("curve_flat_zero")),
            "Eine feste Kurve auf 0 %: Jeder Lüfter, der ihr folgt, steht still, wie warm es auch wird – nur eine Notfallregel nimmt ihn dann noch hoch."
        );
        assert_eq!(
            german("offset_zero_hot", &sent_for("offset_zero_hot")),
            "Der Versatz von -60 Punkten nimmt die Kurve „Leise“ bei 95 °C (wo die Notfallregel des Prozessors eingreift) von 60 % auf 0 % – der Lüfter steht in der Hitze still."
        );
        let english = |code: &str| {
            issue_said(
                &an_issue(Some(code), &sent_for(code), ""),
                &Locale::restore(Some("en"), None, "en-GB"),
            )
        };
        assert_eq!(
            english("manual_zero"),
            "Set by hand to 0 %: the fan stands still however warm it gets – only an emergency rule takes it up then."
        );
        assert_eq!(
            english("offset_zero_hot"),
            "The offset of -60 points takes the curve “Leise” from 60 % to 0 % at 95 °C (where the processor’s emergency rule steps in) – the fan stands still in the heat."
        );
    }

    /// Decided on 2026-11-21: an offset that takes a curve "Fest" to
    /// nought, word for word in both languages - the curve by the name the
    /// service sends.
    #[test]
    fn says_an_offset_that_takes_a_fixed_curve_to_nought() {
        assert_eq!(
            german("offset_zero_flat", &sent_for("offset_zero_flat")),
            "Der Versatz von -20 Punkten nimmt die feste Kurve „Fest 20 %“ auf 0 % – der Lüfter steht immer still."
        );
        assert_eq!(
            issue_said(
                &an_issue(Some("offset_zero_flat"), &sent_for("offset_zero_flat"), ""),
                &Locale::restore(Some("en"), None, "en-GB"),
            ),
            "The offset of -20 points takes the fixed curve “Fest 20 %” to 0 % – the fan always stands still."
        );
    }

    /// Decided on 2026-11-21: an offset that takes a duty set by hand to
    /// nought, word for word in both languages.
    #[test]
    fn says_an_offset_that_takes_a_duty_set_by_hand_to_nought() {
        assert_eq!(
            german("offset_zero_manual", &sent_for("offset_zero_manual")),
            "Der Versatz von -20 Punkten nimmt den von Hand gesetzten Wert von 20 % auf 0 % – der Lüfter steht immer still."
        );
        assert_eq!(
            issue_said(
                &an_issue(
                    Some("offset_zero_manual"),
                    &sent_for("offset_zero_manual"),
                    ""
                ),
                &Locale::restore(Some("en"), None, "en-GB"),
            ),
            "The offset of -20 points takes the duty of 20 % set by hand to 0 % – the fan always stands still."
        );
    }

    /// Decided on 2026-11-21: the service sends a profile and an output by
    /// their names, as a curve, and the window says them as they come - the
    /// profile no longer "with the ID", the output in quotation marks as
    /// before - word for word in both languages.
    #[test]
    fn says_a_profile_and_an_output_by_the_names_the_service_sends() {
        let en = Locale::restore(Some("en"), None, "en-GB");
        let english = |code: &str| issue_said(&an_issue(Some(code), &sent_for(code), ""), &en);
        assert_eq!(
            german("other_profile", &sent_for("other_profile")),
            "Die Kurve „CPU leise“ gehört zum Profil „Leise“; ein Profil nimmt nur seine eigenen Kurven – für seine Ausgänge wie für eine Kombination."
        );
        assert_eq!(
            english("other_profile"),
            "The curve “CPU leise” belongs to the profile “Leise”; a profile takes only its own curves – for its outputs as for a combination."
        );
        assert_eq!(
            german("rpm_needs_calibration", &sent_for("rpm_needs_calibration")),
            "„Schnell 2“ rechnet in rpm, und „Gehäuse hinten“ hat keine Kalibrierung, die eine Drehzahl in eine Leistung umrechnet."
        );
        assert_eq!(
            english("rpm_needs_calibration"),
            "“Schnell 2” works in rpm, and “Gehäuse hinten” has no calibration that turns a speed into a duty."
        );
    }

    #[test]
    fn writes_a_number_the_way_a_german_reader_does_in_its_unit() {
        assert_eq!(
            german("out_of_range", &sent_for("out_of_range")),
            "Erlaubt sind -50 °C bis 200 °C; eingetragen ist 300,5 °C."
        );
        assert!(german("curve_falls", &sent_for("curve_falls")).contains("62 % im Kühleren"));
    }

    #[test]
    fn shows_the_english_of_what_it_cannot_say() {
        // A code this build does not know, and an issue without a code.
        assert_eq!(
            german("something_new", &json!({ "count": 1 })),
            "the English sentence"
        );
        assert_eq!(
            issue_said(&an_issue(None, &json!({}), ""), &Locale::GERMAN),
            "the English sentence"
        );
        // A closed word it does not know.
        assert_eq!(
            german(
                "too_many",
                &json!({ "what": "gadgets", "max": 1, "found": 2 })
            ),
            "the English sentence"
        );
        // A unit it does not know leaves the number bare rather than unsaid.
        assert_eq!(
            german(
                "too_large",
                &json!({ "max": 3, "found": 4, "unit": "furlongs" })
            ),
            "Erlaubt ist höchstens 3; eingetragen ist 4."
        );
    }

    #[test]
    fn says_whose_critical_temperature_it_is_where_the_device_reported_it() {
        let mut own = sent_for("curve_too_low_hot");
        own["celsius"] = json!(75);
        own["limit"] = json!("device");
        assert_eq!(
            german("curve_too_low_hot", &own),
            "Die Kurve gibt bei 75 °C (die Warnschwelle, die der Datenträger selbst meldet) nur 20 % – für einen Datenträger sind dort mindestens 40 % vorgesehen."
        );
        assert!(
            !german("curve_too_low_hot", &sent_for("curve_too_low_hot")).contains("selbst meldet")
        );
        let card = json!({ "celsius": 77, "found": 39.4, "minimum": 50, "limit": "device", "what": "graphics" });
        assert!(german("curve_too_low_hot", &card).contains(
            "bei 77 °C (10 K unter der Höchsttemperatur, die die Karte selbst meldet) nur 39,4 %"
        ));
        let mut board = sent_for("curve_too_low_hot");
        board["what"] = json!("board");
        assert!(
            german("curve_too_low_hot", &board).contains("für einen Mainboard- oder Gehäusesensor")
        );
        board["what"] = json!("fridge");
        assert_eq!(german("curve_too_low_hot", &board), "the English sentence");
    }

    #[test]
    fn says_where_a_curve_stops_the_fan_and_gives_too_little_in_fahrenheit() {
        // The findings name their temperature in the unit chosen.
        let fahrenheit = Locale::GERMAN.in_unit(Unit::Fahrenheit);
        let standstill = an_issue(Some("curve_standstill"), &json!({ "celsius": 87 }), "");
        assert!(issue_said(&standstill, &fahrenheit).contains("ab 188,6 °F an"));
        let hot = an_issue(
            Some("curve_too_low_hot"),
            &sent_for("curve_too_low_hot"),
            "",
        );
        assert!(issue_said(&hot, &fahrenheit).contains("bei 158 °F nur 20 %"));
        // The graphics card's own limit, and the distance to it as a
        // difference in °F.
        let card = an_issue(
            Some("curve_too_low_hot"),
            &json!({ "celsius": 77, "found": 39.4, "minimum": 50, "limit": "device",
                     "what": "graphics" }),
            "",
        );
        assert!(
            issue_said(&card, &fahrenheit)
                .contains("bei 170,6 °F (18 °F unter der Höchsttemperatur")
        );
    }

    /// The same in English: English is written for its own tag under a
    /// German display language.
    #[test]
    fn says_where_a_curve_stops_the_fan_and_gives_too_little_in_fahrenheit_in_english() {
        let english = Locale::restore(Some("en"), Some("fahrenheit"), "de-DE");
        let standstill = an_issue(Some("curve_standstill"), &json!({ "celsius": 87 }), "");
        assert!(issue_said(&standstill, &english).contains("from 188.6 °F"));
        let hot = an_issue(
            Some("curve_too_low_hot"),
            &json!({ "celsius": 70, "found": 20, "minimum": 40, "limit": "assumed",
                     "what": "drive" }),
            "",
        );
        assert!(issue_said(&hot, &english).contains("at 158 °F"));
    }

    #[test]
    fn names_the_programs_allowed_to_deliver_sensors_and_their_sensors() {
        assert_eq!(
            german(
                "too_many",
                &json!({ "what": "programs", "max": 8, "found": 9 })
            ),
            "Erlaubt sind höchstens 8 zugelassene Programme; die Datei hat 9."
        );
        assert_eq!(
            german(
                "duplicate_id",
                &json!({ "what": "program", "id": "wasser-bruecke" })
            ),
            "Es gibt schon ein zugelassenes Programm mit der Kennung „wasser-bruecke“."
        );
        assert_eq!(
            german(
                "duplicate_id",
                &json!({ "what": "external_sensor", "id": "pumpe" })
            ),
            "Das Programm hat schon einen Sensor mit der Kennung „pumpe“."
        );
    }

    #[test]
    fn says_one_device_or_several() {
        assert!(german("foreign_hardware", &json!({ "count": 1 })).contains("ein Gerät"));
        assert!(german("foreign_hardware", &json!({ "count": 3 })).contains("3 Geräte"));
    }

    #[test]
    fn says_the_warnings_a_refusal_names_one_after_another() {
        let de = Locale::GERMAN;
        let falls = an_issue(
            Some("curve_falls"),
            &sent_for("curve_falls"),
            "curves[1].points",
        );
        let too_low = an_issue(
            Some("curve_too_low_hot"),
            &sent_for("curve_too_low_hot"),
            "curves[0].points",
        );
        assert_eq!(
            warnings_said(std::slice::from_ref(&falls), &de),
            "Die Kurve fällt, während es wärmer wird: 62 % im Kühleren, aber 43 % im Wärmeren."
        );
        let both = warnings_said(&[too_low.clone(), falls.clone()], &de);
        assert_eq!(
            both,
            format!("{} {}", issue_said(&too_low, &de), issue_said(&falls, &de))
        );
        assert!(!both.contains("..") && !both.contains("  "));
        let mut elsewhere = falls.clone();
        elsewhere.path = "curves[4].points".to_owned();
        assert_eq!(
            warnings_said(&[falls.clone(), elsewhere], &de),
            issue_said(&falls, &de)
        );
        let bare = an_issue(None, &json!({}), "");
        assert_eq!(warnings_said(&[], &de), "");
        assert_eq!(warnings_said(&[bare.clone(), bare.clone()], &de), "");
        assert_eq!(
            warnings_said(&[bare, falls.clone()], &de),
            issue_said(&falls, &de)
        );
        let new = an_issue(Some("something_new"), &json!({}), "");
        assert_eq!(
            warnings_said(std::slice::from_ref(&new), &de),
            "the English sentence."
        );
        let mut closed = new.clone();
        closed.message = "Already closed.".to_owned();
        assert_eq!(warnings_said(&[closed], &de), "Already closed.");
        let mut blank = new;
        blank.message = "  ".to_owned();
        assert_eq!(warnings_said(&[blank], &de), "");
    }

    /// The document of "where an issue is": three curves, a profile and an
    /// output with names of their own.
    fn named_document() -> hwcockpit_config::Config {
        crate::contents::tests::a_config(json!({
            "curves": [
                { "profile": "p1", "type": "flat", "id": "a", "name": "Erste", "percent": 10 },
                { "profile": "p1", "type": "flat", "id": "b", "name": "Zweite", "percent": 10 },
                {
                    "profile": "p1", "type": "graph", "id": "cpu", "name": "CPU", "sensor": "a/b",
                    "points": [[30, 20], [80, 100]],
                    "hysteresis": { "celsius": 2, "ignore_at_limits": true },
                },
            ],
            "profiles": [crate::contents::tests::a_profile("leise", json!({}), "Leise")],
            "controls": { "lpc/nct6798d/control/2": { "name": "Vorne" } },
        }))
    }

    /// "where an issue is": "names a curve by its name and a point by its
    /// number", "counts from one where there is no document to take a name
    /// from", "keeps what it cannot read as it came".
    #[test]
    fn names_a_curve_and_its_point_and_counts_from_one_without_a_document() {
        let de = Locale::GERMAN;
        let config = named_document();
        let place =
            |path: &str, config: Option<&hwcockpit_config::Config>| issue_place(path, config, &de);
        assert_eq!(
            place("curves[2].points[3]", Some(&config)).as_deref(),
            Some("Kurve „CPU“, Punkt 4")
        );
        assert_eq!(
            place("curves[2].points[3][1]", Some(&config)).as_deref(),
            Some("Kurve „CPU“, Punkt 4, Leistung")
        );
        assert_eq!(
            place("curves[2].points[0][0]", Some(&config)).as_deref(),
            Some("Kurve „CPU“, Punkt 1, Temperatur")
        );
        assert_eq!(
            place("curves[2].points[3]", None).as_deref(),
            Some("Kurve 3, Punkt 4")
        );
        assert_eq!(
            place("sensors.custom[0].window_s", None).as_deref(),
            Some("Eigener Sensor 1, Zeitfenster")
        );
        assert_eq!(
            place("drives[0].slot", None).as_deref(),
            Some("drives[0].slot")
        );
        assert_eq!(
            place("curves[0].something_new", Some(&config)).as_deref(),
            Some("Kurve „Erste“, something_new")
        );
    }

    /// "names a profile, its assignment and a control".
    #[test]
    fn names_a_profile_its_assignment_and_a_control() {
        let de = Locale::GERMAN;
        let config = named_document();
        assert_eq!(
            issue_place(
                "profiles[0].assignments[lpc/nct6798d/control/2].percent",
                Some(&config),
                &de
            )
            .as_deref(),
            Some("Profil „Leise“, Zuordnung für lpc/nct6798d/control/2, Leistung")
        );
        assert_eq!(
            issue_place(
                "controls[lpc/nct6798d/control/2].params.stop",
                Some(&config),
                &de
            )
            .as_deref(),
            Some("Ausgang „Vorne“, Stopp")
        );
        assert_eq!(
            issue_place("controls[lpc/nct6798d/control/9]", Some(&config), &de).as_deref(),
            Some("Ausgang lpc/nct6798d/control/9")
        );
    }

    /// "names a program allowed to deliver sensors, and its sensors
    /// (ADR-0214)".
    #[test]
    fn names_a_program_allowed_to_deliver_sensors_and_its_sensors() {
        let de = Locale::GERMAN;
        let allowing = crate::contents::tests::a_config(json!({
            "api_clients": [{
                "id": "wasser-bruecke",
                "name": "Wasser-Brücke",
                "account": "S-1-5-21-1000-2000-3000-1002",
                "sensors": [{ "id": "wasser-ein", "name": "Wasser ein", "kind": "temperature" }],
            }],
        }));
        assert_eq!(
            issue_place("api_clients[0].sensors[0].id", Some(&allowing), &de).as_deref(),
            Some("Programm „Wasser-Brücke“, Sensor 1, Kennung")
        );
        assert_eq!(
            issue_place("api_clients[0].validity_s", Some(&allowing), &de).as_deref(),
            Some("Programm „Wasser-Brücke“, Gültigkeit")
        );
        assert_eq!(
            issue_place("api_clients[1].id", None, &de).as_deref(),
            Some("Programm 2, Kennung")
        );
        assert_eq!(
            issue_place("api_clients", None, &de).as_deref(),
            Some("Zugelassene Programme")
        );
    }

    /// "names the sections and settings of the file".
    #[test]
    fn names_the_sections_and_settings_of_the_file() {
        let de = Locale::GERMAN;
        assert_eq!(
            issue_place("general.cycle_ms", None, &de).as_deref(),
            Some("Regelzyklus")
        );
        assert_eq!(
            issue_place("active_profile", None, &de).as_deref(),
            Some("Aktives Profil")
        );
    }

    #[test]
    fn puts_the_place_before_what_is_wrong_there() {
        let de = Locale::GERMAN;
        let config = crate::contents::tests::a_config(json!({
            "curves": [
                { "profile": "p1", "type": "flat", "id": "a", "name": "Erste", "percent": 10 },
                { "profile": "p1", "type": "flat", "id": "b", "name": "Zweite", "percent": 10 },
            ],
        }));
        assert_eq!(
            issue_line(&an_issue(Some("malformed"), &json!({}), ""), None, &de),
            "Die Datei hat nicht die Form einer HardwareCockpit-Konfiguration."
        );
        assert_eq!(
            issue_line(
                &an_issue(Some("trigger_gap"), &json!({}), "curves[1].load_celsius"),
                Some(&config),
                &de
            ),
            "Kurve „Zweite“, Lasttemperatur: Die Lasttemperatur muss über der Ruhetemperatur liegen."
        );
    }
}
