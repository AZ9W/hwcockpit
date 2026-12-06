// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A new curve: what it starts from, what it is called, and the identifiers
//! made from names: the templates of "Neue Kurve" ([`Template`],
//! [`template_shape`]), the blank shape of each kind ([`blank`]), and `slug`,
//! `fresh` and `custom_id`, which the store numbers a new curve, a new profile
//! and a new custom sensor with.

use hwcockpit_config::{CurveDef, Hysteresis, Point};
use serde_json::json;

use crate::presets::{self, Preset};

/// Longest identifier the service accepts (`MAX_ID`, `MAX_NAME` in
/// `validate.rs`).
pub(crate) const MAX_ID: usize = 64;

/// How much of an identifier is left for the suffix (`SUFFIX_ROOM`): `-65`
/// is the longest [`fresh`] appends when sixty-four of them are taken.
pub(crate) const SUFFIX_ROOM: usize = 3;

/// What "Neue Kurve" can start from: one of the setup's three presets, or the
/// plain shape a new graph has always had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Template {
    Preset(Preset),
    Empty,
}

impl Template {
    /// The word a template is named by in the catalogue:
    /// the preset's identifier, or `empty`.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Preset(preset) => preset.id(),
            Self::Empty => "empty",
        }
    }
}

/// The templates, in the order they are offered: quietest first, then
/// empty (`TEMPLATES`).
pub(crate) const TEMPLATES: [Template; 4] = [
    Template::Preset(Preset::Leise),
    Template::Preset(Preset::Ausgewogen),
    Template::Preset(Preset::Leistung),
    Template::Empty,
];

/// The shape of a new graph that starts from nothing in particular
/// (`BLANK_POINTS`).
const BLANK_POINTS: [[f32; 2]; 3] = [[30.0, 20.0], [60.0, 45.0], [80.0, 100.0]];

/// The hysteresis a new curve starts with: the one the preset "Ausgewogen"
/// writes, and its `ignore_at_limits` with it.
fn starting_hysteresis() -> Hysteresis {
    Hysteresis {
        celsius: presets::preset_hysteresis(Preset::Ausgewogen),
        ignore_at_limits: false,
    }
}

/// The points and the hysteresis a template gives a new graph curve:
/// a preset's own numbers, exactly as the setup writes
/// them - the case's shape where `air` says the sensor reads the air in the
/// case -, or the blank shape with the starting hysteresis.
pub(crate) fn template_shape(template: Template, air: bool) -> (Vec<Point>, Hysteresis) {
    match template {
        Template::Empty => (
            BLANK_POINTS.iter().copied().map(Point::from).collect(),
            starting_hysteresis(),
        ),
        Template::Preset(preset) => {
            let shape = if air {
                presets::case_points(preset)
            } else {
                presets::preset_points(preset)
            };
            (
                shape.iter().copied().map(Point::from).collect(),
                Hysteresis {
                    celsius: presets::preset_hysteresis(preset),
                    ignore_at_limits: false,
                },
            )
        }
    }
}

/// A curve of that kind, with values somebody can work from (`blank`): the
/// graph the template "Leer", a straight line from 40 to 80 °C, a trigger
/// whose two temperatures are twenty kelvin apart, an auto curve with two
/// kelvin of dead band, a sync curve following exactly, a fixed half, a
/// mix of nothing yet. The sensor is left empty where none was offered, as
/// the output a sync curve follows is: the service names it as an issue.
/// Nothing for a kind the window does not know.
pub(crate) fn blank(
    kind: &str,
    id: &str,
    name: &str,
    profile: &str,
    sensor: Option<&str>,
    control: Option<&str>,
) -> Option<CurveDef> {
    let sensor = sensor.unwrap_or_default();
    let hysteresis = starting_hysteresis();
    let value = match kind {
        "graph" => {
            let (points, hysteresis) = template_shape(Template::Empty, false);
            return Some(CurveDef::Graph {
                id: id.to_owned(),
                name: name.to_owned(),
                profile: profile.to_owned(),
                sensor: sensor.to_owned(),
                points,
                hysteresis,
                output: hwcockpit_config::Output::Percent,
            });
        }
        "linear" => json!({
            "type": "linear", "id": id, "name": name, "profile": profile,
            "sensor": sensor, "min_celsius": 40, "max_celsius": 80,
            "min_percent": 20, "max_percent": 100,
            "hysteresis": { "celsius": hysteresis.celsius, "ignore_at_limits": false },
        }),
        "trigger" => json!({
            "type": "trigger", "id": id, "name": name, "profile": profile,
            "sensor": sensor, "idle_celsius": 45, "load_celsius": 65,
            "idle_percent": 25, "load_percent": 80, "hold_s": 20,
        }),
        "auto" => json!({
            "type": "auto", "id": id, "name": name, "profile": profile,
            "sensor": sensor, "target_celsius": 40, "deadband": 2,
            "step_per_s": 2, "min_percent": 20, "max_percent": 100,
        }),
        "sync" => json!({
            "type": "sync", "id": id, "name": name, "profile": profile,
            "control": control.unwrap_or_default(),
            "offset": { "kind": "absolute", "percent": 0 },
        }),
        "flat" => json!({
            "type": "flat", "id": id, "name": name, "profile": profile, "percent": 50,
        }),
        "mix" => json!({
            "type": "mix", "id": id, "name": name, "profile": profile,
            "operation": "max", "curves": [],
        }),
        _ => return None,
    };
    serde_json::from_value(value).ok()
}

/// A letter with its accent taken off, for the letters of the languages the
/// window is used in: what `normalize("NFD")` and the removal of the
/// combining marks leave of them. A letter not listed stays as it is and is
/// folded to a dash with everything else outside `a-z0-9`.
fn unaccented(letter: char) -> char {
    match letter {
        'à' | 'á' | 'â' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ĥ' => 'h',
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' => 'i',
        'ĵ' => 'j',
        'ķ' => 'k',
        'ĺ' | 'ļ' | 'ľ' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' => 's',
        'ţ' | 'ť' => 't',
        'ù' | 'ú' | 'û' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ŵ' => 'w',
        'ý' | 'ÿ' | 'ŷ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

/// An identifier made from a display name (`slug`): lower case ASCII
/// letters and digits joined by single dashes - the umlauts spelled out, the
/// other accents taken off -, at most `room` characters and never ending on
/// a dash; `fallback` where nothing of the name survives.
pub(crate) fn slug(name: &str, fallback: &str, room: usize) -> String {
    let mut spelled = String::new();
    for letter in name.to_lowercase().chars() {
        match letter {
            'ä' => spelled.push_str("ae"),
            'ö' => spelled.push_str("oe"),
            'ü' => spelled.push_str("ue"),
            'ß' => spelled.push_str("ss"),
            other => spelled.push(unaccented(other)),
        }
    }
    let mut folded = String::new();
    let mut dash = false;
    for letter in spelled.chars() {
        if letter.is_ascii_lowercase() || letter.is_ascii_digit() {
            if dash && !folded.is_empty() {
                folded.push('-');
            }
            dash = false;
            folded.push(letter);
        } else {
            dash = true;
        }
    }
    let cut: String = folded.chars().take(room).collect();
    let cut = cut.trim_end_matches('-');
    if cut.is_empty() {
        fallback.to_owned()
    } else {
        cut.to_owned()
    }
}

/// A variant of `wanted` that nothing in `taken` answers to (`fresh`):
/// numbered on from two, joined by `join`.
pub(crate) fn fresh(wanted: &str, taken: &[&str], join: &str) -> String {
    if !taken.contains(&wanted) {
        return wanted.to_owned();
    }
    for number in 2..=taken.len() + 2 {
        let candidate = format!("{wanted}{join}{number}");
        if !taken.contains(&candidate.as_str()) {
            return candidate;
        }
    }
    format!("{wanted}{join}{}", taken.len() + 3)
}

/// The identifier a custom sensor of that name gets (ADR-0022):
/// `custom/` and the name folded, numbered on where it is taken - made once
/// and never again, since a curve names its sensor by it.
pub(crate) fn custom_id(name: &str, taken: &[&str]) -> String {
    let prefix = hwcockpit_config::CUSTOM_PREFIX;
    let room = MAX_ID - prefix.len() - SUFFIX_ROOM;
    fresh(
        &format!("{prefix}{}", slug(name, "sensor", room)),
        taken,
        "-",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The umlauts spelled
    /// out, everything else a dash, no dash at the ends, a fallback for a
    /// name of punctuation, and a taken one numbered on.
    #[test]
    fn a_name_is_folded_into_an_identifier() {
        assert_eq!(slug("Lüftergraph", "curve", MAX_ID), "lueftergraph");
        assert_eq!(slug("CPU, gemittelt", "curve", MAX_ID), "cpu-gemittelt");
        assert_eq!(slug("  Größe – Café  ", "curve", MAX_ID), "groesse-cafe");
        assert_eq!(slug("!!!", "sensor", MAX_ID), "sensor");
        assert_eq!(slug("abc def", "x", 4), "abc");
        assert_eq!(custom_id("Zeitmittel", &[]), "custom/zeitmittel");
        assert_eq!(
            custom_id("Zeitmittel", &["custom/zeitmittel"]),
            "custom/zeitmittel-2"
        );
        assert_eq!(fresh("a", &["a", "a-2"], "-"), "a-3");
        assert!(custom_id(&"x".repeat(100), &[]).len() <= MAX_ID - SUFFIX_ROOM);
    }
}
