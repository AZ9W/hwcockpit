// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The names the service gives in English and the window says in its own
//! language.
//!
//! The service names a mainboard sensor after its board where the hardware
//! template's board table describes the input - "Vcore", "+3.3V", "CMOS
//! Battery" - and keeps the chip's own name beside it, in
//! `SensorInfo::wiring`; the fixed inputs and the plain rails are written
//! the way the window writes them (`board_name`, ADR-0159). And it
//! names the fans of an ASUS notebook read through its firmware in English -
//! "CPU Fan", "Fan 2" - which the window names in its own language by the
//! end of the identifier (`notebook_fan_name`, ADR-0185).
//!
//! **Once, where the layout comes in**, and not on every surface that shows
//! a name: the sensors page, the palette, the curve editor's pickers and the
//! overview all read `Model::sensors`, which the feed fills from the layout
//! through [`named`] (`Feed::layout` in `model.rs`). After a change of
//! language the window names the layout it holds again
//! (`Model::name_sensors`, from `app.rs`). A name somebody gave in the
//! configuration is never in the layout, so it never comes here.

use hwcockpit_ipc::SensorInfo;

use crate::words::Words;

/// The front of a notebook's fans read through its firmware (ADR-0185).
const NOTEBOOK_FAN: &str = "acpi/asus/fan/";

/// A sensor's name as the window shows it (`named`): a notebook fan's by
/// its key, an input the board's table describes in the window's
/// language, any other as the service gave it.
fn name_of(sensor: &SensorInfo, words: &dyn Words) -> Option<String> {
    if let Some(key) = sensor.id.strip_prefix(NOTEBOOK_FAN) {
        return words.notebook_fan_name(key).map(str::to_owned);
    }
    sensor.wiring.as_ref()?;
    Some(words.board_name(&sensor.name))
}

/// The layout's sensors with every name the board's table or the
/// notebook's firmware gave written in the window's language;
/// everything else of each as the service sent it.
pub(crate) fn named(sensors: &[SensorInfo], words: &dyn Words) -> Vec<SensorInfo> {
    sensors
        .iter()
        .map(|sensor| match name_of(sensor, words) {
            Some(name) if name != sensor.name => SensorInfo {
                name,
                ..sensor.clone()
            },
            _ => sensor.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const C: &str = "lpc/nct6779d";

    fn sensor(id: &str, kind: &str, name: &str) -> SensorInfo {
        serde_json::from_value(serde_json::json!({ "id": id, "kind": kind, "name": name }))
            .expect("a sensor")
    }

    /// A sensor the board's table names, with the chip's name for the pin.
    fn wired(id: &str, kind: &str, name: &str, pin: &str) -> SensorInfo {
        serde_json::from_value(serde_json::json!({
            "id": id, "kind": kind, "name": name, "wiring": { "pin": pin },
        }))
        .expect("a wired sensor")
    }

    fn names(sensors: &[SensorInfo]) -> Vec<&str> {
        sensors.iter().map(|each| each.name.as_str()).collect()
    }

    /// "the layout as the window takes it in": what the board's table
    /// describes, in the window's language; the pin and the rest as the
    /// service sent them.
    #[test]
    fn what_the_board_s_table_describes_is_named_in_the_window_s_language() {
        let sensors = [
            wired(&format!("{C}/volt/0"), "voltage", "Vcore", "CPUVC"),
            wired(&format!("{C}/volt/3"), "voltage", "+3.3V", "3VCC"),
            wired(&format!("{C}/volt/8"), "voltage", "CMOS Battery", "VBAT"),
            wired(&format!("{C}/fan/0"), "speed", "CPU Fan", "Fan 1"),
        ];
        let named = named(&sensors, &*Speech::default());
        assert_eq!(
            names(&named),
            ["Vcore", "+3,3 V", "CMOS-Batterie", "CPU Fan"]
        );
        assert_eq!(
            named[1],
            SensorInfo {
                name: "+3,3 V".to_owned(),
                ..sensors[1].clone()
            }
        );
    }

    /// A sensor the table does not describe stays as it is, whatever its
    /// name: a custom sensor called "+12V", a processor's core voltage.
    #[test]
    fn a_sensor_the_table_does_not_describe_keeps_its_name() {
        let sensors = [
            sensor("custom/rail", "voltage", "+12V"),
            sensor("cpu/0/volt/core-0", "voltage", "CPU Core #1"),
        ];
        assert_eq!(named(&sensors, &*Speech::default()), sensors);
    }

    /// "a notebook's fans read through its firmware": named by the end of
    /// their identifier, in either language; a fan this build does not know
    /// keeps the service's name.
    #[test]
    fn a_notebook_s_fans_are_named_by_the_end_of_their_identifier() {
        let sensors = [
            sensor("acpi/asus/fan/cpu", "speed", "CPU Fan"),
            sensor("acpi/asus/fan/gpu", "speed", "Fan 2"),
            sensor("acpi/asus/fan/mid", "speed", "Middle Fan"),
            sensor("acpi/asus/fan/rear", "speed", "Rear Fan"),
        ];
        assert_eq!(
            names(&named(&sensors, &*Speech::default())),
            ["CPU-Lüfter", "Lüfter 2", "Mittlerer Lüfter", "Rear Fan"]
        );
        let english = Speech::new(Locale::restore(Some("en"), None, "de-DE"));
        assert_eq!(
            names(&named(&sensors, &*english)),
            ["CPU fan", "Fan 2", "Middle fan", "Rear Fan"]
        );
    }

    // The board's names in English.

    fn english() -> Speech {
        Speech::new(Locale::restore(Some("en"), None, "de-DE"))
    }

    /// "a board's name in German": "writes the chip's fixed inputs in the
    /// window's language".
    #[test]
    fn writes_the_chip_s_fixed_inputs_in_the_window_s_language() {
        let de = Speech::default();
        assert_eq!(de.board_name("+3.3V"), "+3,3 V");
        assert_eq!(de.board_name("+3V Standby"), "+3,3 V Standby");
        assert_eq!(de.board_name("CMOS Battery"), "CMOS-Batterie");
    }

    /// "leaves the table's other names as they are, and its own result
    /// too".
    #[test]
    fn leaves_the_table_s_other_names_as_they_are_and_its_own_result_too() {
        let de = Speech::default();
        for name in [
            "Vcore",
            "AVCC",
            "CPU Termination",
            "CPU Fan",
            "Chassis Fan #1",
            "VIN1",
        ] {
            assert_eq!(de.board_name(name), name);
        }
        // Not a rail of the table's spelling: no sign, or a space already.
        assert_eq!(de.board_name("12V"), "12V");
        assert_eq!(de.board_name("+3,3 V"), "+3,3 V");
    }

    /// "the layout as the window takes it in": "never touches a name
    /// somebody gave in the configuration" - the given name stands as
    /// typed, the table's spelling included (`name_of` of the board's
    /// values, `pages/overview/board.rs`).
    #[test]
    fn never_touches_a_name_somebody_gave_in_the_configuration() {
        use std::collections::BTreeMap;

        use crate::pages::overview::board::name_of;

        let sensor = named(
            &[wired(&format!("{C}/volt/4"), "voltage", "+12V", "VIN0")],
            &*Speech::default(),
        )
        .remove(0);
        assert_eq!(sensor.name, "+12 V");
        let given = |name: &str| BTreeMap::from([(sensor.id.clone(), name.to_owned())]);
        assert_eq!(name_of(&sensor, &given("+12V")), "+12V");
        assert_eq!(name_of(&sensor, &given("Netzteil")), "Netzteil");
        assert_eq!(name_of(&sensor, &BTreeMap::new()), "+12 V");
    }

    /// The chip's fixed inputs are written in the window's language.
    #[test]
    fn writes_the_chip_s_fixed_inputs_in_english() {
        let en = english();
        assert_eq!(en.board_name("+3.3V"), "+3.3 V");
        assert_eq!(en.board_name("+3V Standby"), "+3.3 V standby");
        assert_eq!(en.board_name("CMOS Battery"), "CMOS battery");
    }

    /// Any rail named by its voltage is written with the decimal point and
    /// a space.
    #[test]
    fn writes_any_rail_with_the_decimal_point_and_a_space() {
        let en = english();
        assert_eq!(en.board_name("+12V"), "+12 V");
        assert_eq!(en.board_name("+1.8V"), "+1.8 V");
        assert_eq!(en.board_name("-5V"), "-5 V");
    }

    /// The table's other names are left as they are.
    #[test]
    fn leaves_the_table_s_other_names_as_they_are_in_english() {
        let en = english();
        for name in [
            "Vcore",
            "AVCC",
            "CPU Termination",
            "CPU Fan",
            "Chassis Fan #1",
        ] {
            assert_eq!(en.board_name(name), name);
        }
    }

    /// The layout's described sensors are named so, and no other.
    #[test]
    fn names_the_layout_s_described_sensors_so_and_no_other() {
        let sensors = [
            wired("lpc/nct6779d/volt/7", "voltage", "+3V Standby", "3VSB"),
            sensor("custom/rail", "voltage", "+12V"),
        ];
        assert_eq!(
            names(&named(&sensors, &*english())),
            ["+3.3 V standby", "+12V"]
        );
    }
}
