// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The batteries the service reads (ADR-0186), as the window says them:
//! `batteries_of`, `maker_shown`, `battery_views` and `battery_view` of which
//! the battery's page and the battery's part of the overview's band
//! (ADR-0276) both take.
//!
//! - Only where a battery exists: a machine whose service lists none - a
//!   desktop, or a service from before 2026-10-20 - has no page, no part in
//!   the overview's band and no entry ([`batteries_of`] is empty).
//! - The rate keeps its sign in the sensor; the words say the direction. The
//!   wear is the full charge's share of the design, unclamped and without
//!   colour or verdict. A cycle count of nought is "nicht gemeldet". A
//!   relative battery shows no watt-hours and no rate.
//! - A card is headed "Akku", or "Akku 1", "Akku 2" where there are several,
//!   not by the name the firmware gives the battery, which on the notebook
//!   is a part code. That name is a row, "Bezeichnung"; the maker is a row
//!   only where it reads as a name ([`maker_shown`]). Both decided on
//!   2026-10-22.

use hwcockpit_ipc::{BatteryInfo, SystemInfo};

use crate::words::Words;
use crate::words::locale::Places;

/// The identifiers of one battery's sensors (`battery_sensors` in
/// ADR-0186).
pub(crate) struct BatterySensors {
    pub(crate) level: String,
    pub(crate) rate: String,
    pub(crate) voltage: String,
    pub(crate) time: String,
    pub(crate) temperature: String,
}

/// The sensors of the battery at `prefix`, `battery/0`.
pub(crate) fn battery_sensors(prefix: &str) -> BatterySensors {
    BatterySensors {
        level: format!("{prefix}/level/charge"),
        rate: format!("{prefix}/power/rate"),
        voltage: format!("{prefix}/volt/terminal"),
        time: format!("{prefix}/duration/remaining"),
        temperature: format!("{prefix}/temp/battery"),
    }
}

/// The batteries the service reads, none on a desktop.
pub(crate) fn batteries_of(info: Option<&SystemInfo>) -> &[BatteryInfo] {
    info.map_or(&[], |info| info.batteries.as_slice())
}

/// One row of the page: what it is, what it says, and the sentence behind
/// the value where it needs a reason (`BatteryRow`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BatteryRow {
    pub(crate) label: &'static str,
    pub(crate) value: String,
    pub(crate) why: Option<&'static str>,
}

/// The two sensors the page's hour draws: the level, and the rate where
/// there is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BatteryHistory {
    pub(crate) level: String,
    pub(crate) rate: Option<String>,
}

/// One battery as the window says it (`BatteryView`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BatteryView {
    /// Where its sensors' identifiers begin.
    pub(crate) prefix: String,
    /// "Akku", or "Akku 2" where there are several.
    pub(crate) title: String,
    /// The charge level with its unit, "79,5 %", or a dash.
    pub(crate) level: String,
    /// The charge level this cycle, where it read one.
    pub(crate) fill: Option<f64>,
    /// What it is doing, in words.
    pub(crate) state: String,
    /// "Kritisch" where Windows says so.
    pub(crate) critical: Option<String>,
    /// The rate in words - "lädt mit 23,4 W" -, where there is one.
    pub(crate) rate: Option<String>,
    /// The time left, only while it discharges and Windows knows one.
    pub(crate) remaining: Option<String>,
    /// The rows under the row of readings, in the page's order: not the
    /// rate and not the time left, which that row says (decided on
    /// 2026-10-22).
    pub(crate) rows: Vec<BatteryRow>,
    /// Why there are no watt-hours and no rate, for a relative battery.
    pub(crate) relative: Option<&'static str>,
    /// What the hour draws.
    pub(crate) history: BatteryHistory,
}

/// The maker the firmware names, where it reads as a maker's name
/// (`maker_shown`): **a maker with a digit in it is not shown**, nor one
/// that is empty once trimmed - the notebook's firmware answers with a code
/// of letters and digits, which is no maker. Decided on 2026-10-22.
pub(crate) fn maker_shown(maker: Option<&str>) -> Option<&str> {
    let name = maker.map_or("", str::trim);
    (!name.is_empty() && !name.chars().any(|c| c.is_ascii_digit())).then_some(name)
}

/// Every battery, numbered where there are several.
pub(crate) fn battery_views(
    batteries: &[BatteryInfo],
    value: impl Fn(&str) -> Option<f64>,
    words: &dyn Words,
) -> Vec<BatteryView> {
    batteries
        .iter()
        .enumerate()
        .map(|(index, battery)| {
            let number = (batteries.len() > 1).then_some(index + 1);
            battery_view(battery, &value, number, words)
        })
        .collect()
}

/// One battery. `value` answers a sensor's reading, none where it has none -
/// a reading missing is a dash, never a nought.
pub(crate) fn battery_view(
    battery: &BatteryInfo,
    value: &impl Fn(&str) -> Option<f64>,
    number: Option<usize>,
    words: &dyn Words,
) -> BatteryView {
    let ids = battery_sensors(&battery.prefix);
    let level = value(&ids.level);
    let rate = if battery.relative {
        None
    } else {
        value(&ids.rate)
    };
    let time = value(&ids.time);
    let row = |label, value| BatteryRow {
        label,
        value,
        why: None,
    };
    let mut rows = vec![row(
        words.battery_voltage(),
        format!("{} V", words.reading(value(&ids.voltage), "voltage")),
    )];
    if let Some(warmth) = value(&ids.temperature) {
        rows.push(row(
            words.battery_temperature(),
            words.locale().temperature(warmth, Places::default()),
        ));
    }
    rows.push(BatteryRow {
        label: words.battery_capacity(),
        value: words.battery_capacity_of(battery.full_wh, battery.design_wh, battery.full_percent),
        why: Some(words.battery_capacity_why()),
    });
    rows.push(row(
        words.battery_cycles(),
        words.battery_cycles_of(battery.cycles),
    ));
    if let Some(name) = &battery.name {
        rows.push(row(words.battery_name(), name.clone()));
    }
    if let Some(maker) = maker_shown(battery.maker.as_deref()) {
        rows.push(row(words.battery_maker(), maker.to_owned()));
    }
    if let Some(chemistry) = words.battery_chemistry_of(battery.chemistry.as_deref()) {
        rows.push(row(words.battery_chemistry(), chemistry.to_owned()));
    }
    if let Some(saver) = battery.saver {
        rows.push(row(
            words.battery_saver(),
            words.battery_saver_of(saver).to_owned(),
        ));
    }
    BatteryView {
        prefix: battery.prefix.clone(),
        title: number.map_or_else(
            || words.battery().to_owned(),
            |number| words.battery_numbered(number),
        ),
        level: match level {
            None => words.reading(None, "level"),
            Some(level) => format!("{} %", words.reading(Some(level), "level")),
        },
        fill: level,
        state: words.battery_state(&battery.state).to_owned(),
        critical: battery
            .critical
            .then(|| words.battery_critical().to_owned()),
        rate: rate.map(|rate| words.battery_rate_of(rate)),
        remaining: match time {
            Some(seconds) if battery.state == "discharging" => {
                Some(words.battery_time_left(seconds))
            }
            _ => None,
        },
        rows,
        relative: battery.relative.then(|| words.battery_relative()),
        history: BatteryHistory {
            level: ids.level,
            rate: (!battery.relative).then_some(ids.rate),
        },
    }
}

#[cfg(test)]
mod tests {
    //! The battery's sensors and words, as the page and the overview's band
    //! say them.

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// The notebook's battery as the service says it, on mains (`notebook`).
    fn notebook(state: &str, critical: bool) -> BatteryInfo {
        BatteryInfo {
            prefix: "battery/0".to_owned(),
            name: None,
            maker: None,
            chemistry: None,
            relative: false,
            design_wh: Some(75.002),
            full_wh: Some(75.034),
            full_percent: Some(100.042_665),
            cycles: None,
            state: state.to_owned(),
            on_mains: state != "discharging",
            critical,
            saver: Some(false),
        }
    }

    /// A battery in no unit (ADR-0186): no watt-hours, the share
    /// alone.
    fn relative_battery() -> BatteryInfo {
        BatteryInfo {
            relative: true,
            design_wh: None,
            full_wh: None,
            full_percent: Some(87.0),
            saver: None,
            ..notebook("discharging", false)
        }
    }

    /// Its readings, as the frame carries them (`READINGS`).
    fn readings(id: &str) -> Option<f64> {
        match id {
            "battery/0/level/charge" => Some(79.517),
            "battery/0/energy/remaining" => Some(59.665),
            "battery/0/energy/full" => Some(75.034),
            "battery/0/power/rate" => Some(0.0),
            "battery/0/volt/terminal" => Some(16.526),
            _ => None,
        }
    }

    #[test]
    fn says_the_state_in_words_and_the_time_left_in_hours_and_minutes() {
        let speech = speech();
        assert_eq!(speech.battery_state("charging"), "Lädt");
        assert_eq!(speech.battery_state("discharging"), "Entlädt");
        assert_eq!(speech.battery_state("idle"), "Netzbetrieb, lädt nicht");
        assert_eq!(speech.battery_state("something-new"), "Zustand unbekannt");
        assert_eq!(speech.battery_time_left(19_800.0), "noch 5 h 30 min");
        assert_eq!(speech.battery_time_left(1_500.0), "noch 25 min");
    }

    #[test]
    fn words_the_rate_s_direction_by_its_sign() {
        let speech = speech();
        assert_eq!(speech.battery_rate_of(23.4), "lädt mit 23,4 W");
        assert_eq!(speech.battery_rate_of(-9.12), "entlädt mit 9,1 W");
        assert_eq!(speech.battery_rate_of(0.0), "weder Laden noch Entladen");
    }

    #[test]
    fn says_the_capacity_against_the_design_unclamped_and_without_a_verdict() {
        let speech = speech();
        assert_eq!(
            speech.battery_capacity_of(Some(75.034), Some(75.002), Some(100.042_665)),
            "volle Ladung 75,0 Wh von 75,0 Wh bei Auslieferung (100 %)"
        );
        assert_eq!(
            speech.battery_capacity_of(Some(60.0), Some(75.0), Some(80.0)),
            "volle Ladung 60,0 Wh von 75,0 Wh bei Auslieferung (80 %)"
        );
        assert_eq!(
            speech.battery_capacity_of(None, None, Some(87.0)),
            "volle Ladung 87 % der Kapazität bei Auslieferung"
        );
        assert_eq!(
            speech.battery_capacity_of(None, None, None),
            "nicht gemeldet"
        );
    }

    #[test]
    fn says_a_cycle_count_of_nought_as_not_reported_and_a_chemistry_only_where_listed() {
        let speech = speech();
        assert_eq!(speech.battery_cycles_of(None), "nicht gemeldet");
        assert_eq!(speech.battery_cycles_of(Some(0)), "nicht gemeldet");
        assert_eq!(speech.battery_cycles_of(Some(312)), "312");
        assert_eq!(
            speech.battery_chemistry_of(Some("lithium_ion")),
            Some("Lithium-Ionen")
        );
        assert_eq!(speech.battery_chemistry_of(None), None);
        assert_eq!(speech.battery_chemistry_of(Some("something-new")), None);
    }

    #[test]
    fn keeps_a_maker_that_reads_as_a_name_and_leaves_out_a_code() {
        for maker in [
            "SMP",
            "LGC",
            "Simplo",
            "SANYO",
            "Panasonic",
            "Celxpert",
            "ASUSTeK",
        ] {
            assert_eq!(maker_shown(Some(maker)), Some(maker));
        }
        for maker in ["XK7QZ2M9PA", "123", "LGC1", "  ", ""] {
            assert_eq!(maker_shown(Some(maker)), None, "{maker:?}");
        }
        assert_eq!(maker_shown(None), None);
        assert_eq!(maker_shown(Some("  SANYO ")), Some("SANYO"));
    }

    #[test]
    fn says_the_firmware_s_name_as_a_row_and_its_maker_only_where_it_reads_as_one() {
        let speech = speech();
        let view = battery_view(
            &BatteryInfo {
                name: Some("B123456".to_owned()),
                maker: Some("XK7QZ2M9PA".to_owned()),
                ..notebook("idle", false)
            },
            &readings,
            None,
            &*speech,
        );
        assert_eq!(view.title, "Akku");
        assert!(
            view.rows
                .iter()
                .any(|row| row.label == "Bezeichnung" && row.value == "B123456")
        );
        assert!(view.rows.iter().all(|row| row.label != "Hersteller"));
        let named = battery_view(
            &BatteryInfo {
                maker: Some("Simplo".to_owned()),
                ..notebook("idle", false)
            },
            &readings,
            None,
            &*speech,
        );
        assert!(
            named
                .rows
                .iter()
                .any(|row| row.label == "Hersteller" && row.value == "Simplo")
        );
    }

    #[test]
    fn says_the_notebook_on_mains() {
        let speech = speech();
        let view = battery_view(&notebook("idle", false), &readings, None, &*speech);
        assert_eq!(view.title, "Akku");
        assert_eq!(view.level, "79,5 %");
        assert_eq!(view.fill, Some(79.517));
        assert_eq!(view.state, "Netzbetrieb, lädt nicht");
        assert_eq!(view.critical, None);
        assert_eq!(view.rate.as_deref(), Some("weder Laden noch Entladen"));
        assert_eq!(view.remaining, None);
        assert_eq!(view.relative, None);
        // The rate is the field over the rows, and not a row again:
        // "Leistung" stood twice on the notebook (2026-10-22).
        let rows: Vec<(&str, &str)> = view
            .rows
            .iter()
            .map(|row| (row.label, row.value.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("Spannung", "16,526 V"),
                (
                    "Kapazität",
                    "volle Ladung 75,0 Wh von 75,0 Wh bei Auslieferung (100 %)"
                ),
                ("Ladezyklen", "nicht gemeldet"),
                ("Energiesparmodus", "aus"),
            ]
        );
        assert!(view.rows[1].why.is_some_and(|why| why.contains("wertet")));
        assert_eq!(
            view.history,
            BatteryHistory {
                level: "battery/0/level/charge".to_owned(),
                rate: Some("battery/0/power/rate".to_owned()),
            }
        );
    }

    #[test]
    fn says_the_time_left_while_discharging_and_critical_where_the_battery_says_so() {
        let speech = speech();
        let view = battery_view(
            &notebook("discharging", true),
            &|id: &str| match id {
                "battery/0/power/rate" => Some(-9.12),
                "battery/0/duration/remaining" => Some(19_800.0),
                _ => readings(id),
            },
            None,
            &*speech,
        );
        assert_eq!(view.state, "Entlädt");
        assert_eq!(view.critical.as_deref(), Some("Kritisch"));
        assert_eq!(view.rate.as_deref(), Some("entlädt mit 9,1 W"));
        assert_eq!(view.remaining.as_deref(), Some("noch 5 h 30 min"));
        // Both are fields over the rows, and neither is a row again.
        assert!(
            view.rows
                .iter()
                .all(|row| row.label != "Leistung" && row.label != "Restlaufzeit")
        );
    }

    #[test]
    fn says_a_relative_battery_without_watt_hours_and_without_a_rate() {
        let speech = speech();
        let view = battery_view(
            &relative_battery(),
            &|id: &str| match id {
                "battery/0/level/charge" => Some(50.0),
                "battery/0/power/rate" => Some(-0.12),
                _ => None,
            },
            None,
            &*speech,
        );
        assert_eq!(view.rate, None);
        assert!(
            view.relative
                .is_some_and(|why| why.contains("ohne Einheit"))
        );
        assert!(view.rows.iter().any(|row| row.label == "Kapazität"
            && row.value == "volle Ladung 87 % der Kapazität bei Auslieferung"));
        assert_eq!(view.history.rate, None);
    }

    #[test]
    fn puts_a_dash_where_the_level_is_missing_never_a_nought() {
        let speech = speech();
        let view = battery_view(&notebook("charging", false), &|_| None, None, &*speech);
        assert_eq!(view.level, "–");
        assert_eq!(view.fill, None);
        assert_eq!(view.remaining, None);
        assert_eq!(view.critical, None);
    }

    #[test]
    fn heads_its_card_by_the_word_and_several_cards_by_their_number() {
        let speech = speech();
        let one = battery_views(&[notebook("charging", false)], |_| None, &*speech);
        assert_eq!(one[0].title, "Akku");
        let two = battery_views(
            &[
                notebook("charging", false),
                BatteryInfo {
                    prefix: "battery/1".to_owned(),
                    ..notebook("charging", false)
                },
            ],
            |_| None,
            &*speech,
        );
        assert_eq!(
            two.iter()
                .map(|view| (view.title.as_str(), view.prefix.as_str()))
                .collect::<Vec<_>>(),
            vec![("Akku 1", "battery/0"), ("Akku 2", "battery/1")]
        );
        assert_eq!(batteries_of(None), []);
    }

    /// A battery's sensors are an energy in Wh and a level in per cent - the
    /// two kinds a battery brings, their words, the words a search
    /// finds them by and their readings.
    #[test]
    fn are_an_energy_in_wh_and_a_level_in_per_cent() {
        let speech = speech();
        assert_eq!(speech.unit("energy", None), "Wh");
        assert_eq!(speech.unit("level", None), "%");
        assert_eq!(speech.kind_label("energy"), "Energie");
        assert_eq!(speech.kind_label("level"), "Füllstand");
        assert!(speech.kind_words("level").contains(&"Ladestand"));
        assert!(speech.kind_words("energy").contains(&"Wattstunden"));
        assert_eq!(speech.reading(Some(59.665), "energy"), "59,7");
        assert_eq!(speech.reading(Some(79.517), "level"), "79,5");
        assert_eq!(speech.reading(None, "level"), "–");
    }

    /// The same words, in English.
    mod english {
        use super::*;

        fn english() -> Speech {
            Speech::new(Locale::restore(Some("en"), None, "de-DE"))
        }

        #[test]
        fn names_its_kinds_and_itself() {
            let english = english();
            assert_eq!(english.kind_label("energy"), "Energy");
            assert_eq!(english.kind_label("level"), "Level");
            assert_eq!(english.unit("energy", None), "Wh");
            assert_eq!(english.battery(), "Battery");
            assert_eq!(
                english.sensor_source("battery/0/power/rate"),
                "Battery via Windows"
            );
        }

        #[test]
        fn says_its_state_rate_time_and_capacity() {
            let english = english();
            assert_eq!(english.battery_state("charging"), "Charging");
            assert_eq!(english.battery_state("idle"), "On mains, not charging");
            assert_eq!(english.battery_rate_of(23.4), "charging at 23.4 W");
            assert_eq!(english.battery_rate_of(-9.12), "discharging at 9.1 W");
            assert_eq!(english.battery_time_left(19_800.0), "5 h 30 min left");
            assert_eq!(
                english.battery_capacity_of(Some(75.034), Some(75.002), Some(100.04)),
                "full charge 75.0 Wh of 75.0 Wh as delivered (100 %)"
            );
            assert_eq!(english.battery_cycles_of(Some(0)), "not reported");
        }

        #[test]
        fn puts_the_page_together() {
            let english = english();
            let battery = BatteryInfo {
                full_percent: Some(100.04),
                saver: None,
                ..notebook("charging", false)
            };
            let view = battery_view(
                &battery,
                &|id: &str| match id {
                    "battery/0/level/charge" => Some(79.5),
                    "battery/0/power/rate" => Some(23.4),
                    _ => None,
                },
                None,
                &*english,
            );
            assert_eq!(view.level, "79.5 %");
            assert_eq!(view.state, "Charging");
            assert_eq!(view.rate.as_deref(), Some("charging at 23.4 W"));
            // The rate is the field over the rows, and not a row again.
            let labels: Vec<&str> = view.rows.iter().map(|row| row.label).collect();
            assert_eq!(labels, ["Voltage", "Capacity", "Charge cycles"]);
        }

        #[test]
        fn heads_one_battery_by_the_word_and_several_by_their_number() {
            let english = english();
            let battery = BatteryInfo {
                name: Some("B123456".to_owned()),
                design_wh: None,
                full_wh: None,
                full_percent: None,
                saver: None,
                ..notebook("charging", false)
            };
            let titles = |views: Vec<BatteryView>| -> Vec<String> {
                views.into_iter().map(|view| view.title).collect()
            };
            assert_eq!(
                titles(battery_views(
                    std::slice::from_ref(&battery),
                    |_| None,
                    &*english
                )),
                ["Battery"]
            );
            assert_eq!(
                titles(battery_views(
                    &[
                        battery.clone(),
                        BatteryInfo {
                            prefix: "battery/1".to_owned(),
                            ..battery.clone()
                        },
                    ],
                    |_| None,
                    &*english
                )),
                ["Battery 1", "Battery 2"]
            );
            let view = battery_view(&battery, &|_| None, None, &*english);
            assert_eq!(
                view.rows
                    .iter()
                    .find(|row| row.label == "Name")
                    .map(|row| row.value.as_str()),
                Some("B123456")
            );
        }
    }
}
