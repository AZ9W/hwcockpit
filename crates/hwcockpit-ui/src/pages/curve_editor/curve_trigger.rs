// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panel of a trigger curve: two temperatures,
//! two duties and a hold time, under its kind and the unit switch. The two
//! temperatures are the band, set together above the sentence that says so;
//! the hold time stands in a field of its own, the one number that is a
//! delay and not a threshold.
//!
//! What leaves is the curve rebuilt whole with the one number changed
//! ([`Field::put`]); a temperature is typed in the unit chosen and stored in
//! °C (ADR-0115).

use egui::{Id, Ui};
use hwcockpit_config::CurveDef;

use super::form::{self, Column, HINT_GAP, LINE_GAP, NUMBER_LINE};
use super::parameters::{Asked, Ctx, Unit, f32_of, unit_field};
use crate::components::number_field::{self, Spin};
use crate::shell::State;
use crate::words::locale::Locale;
use crate::words::shared::as_written;

/// The five numbers, in the panel's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    IdleCelsius,
    LoadCelsius,
    IdlePercent,
    LoadPercent,
    Hold,
}

impl Field {
    const BAND: [Self; 4] = [
        Self::IdleCelsius,
        Self::LoadCelsius,
        Self::IdlePercent,
        Self::LoadPercent,
    ];

    /// What the field shows of `curve`.
    pub(crate) fn shown(self, curve: &CurveDef, locale: &Locale) -> String {
        let CurveDef::Trigger {
            idle_celsius,
            load_celsius,
            idle_percent,
            load_percent,
            hold_s,
            ..
        } = curve
        else {
            return String::new();
        };
        match self {
            Self::IdleCelsius => as_written(locale.to_field(f64::from(*idle_celsius))),
            Self::LoadCelsius => as_written(locale.to_field(f64::from(*load_celsius))),
            Self::IdlePercent => number_field::shown(*idle_percent),
            Self::LoadPercent => number_field::shown(*load_percent),
            Self::Hold => number_field::shown(*hold_s),
        }
    }

    /// The curve with this number replaced by `value`, as typed.
    pub(crate) fn put(self, curve: &CurveDef, value: f64, locale: &Locale) -> Option<CurveDef> {
        let mut changed = curve.clone();
        let CurveDef::Trigger {
            idle_celsius,
            load_celsius,
            idle_percent,
            load_percent,
            hold_s,
            ..
        } = &mut changed
        else {
            return None;
        };
        let celsius = f32_of(locale.from_shown(value));
        match self {
            Self::IdleCelsius => *idle_celsius = celsius,
            Self::LoadCelsius => *load_celsius = celsius,
            Self::IdlePercent => *idle_percent = f32_of(value),
            Self::LoadPercent => *load_percent = f32_of(value),
            Self::Hold => *hold_s = f32_of(value),
        }
        Some(changed)
    }
}

/// Draws the panel from `top`; says where it ends.
#[expect(
    clippy::too_many_arguments,
    reason = "the panel's place, its curve and unit, and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    column: Column,
    top: f32,
    curve: &CurveDef,
    unit: Unit,
    ctx: &Ctx<'_>,
    state: &mut State,
    asked: &mut Vec<Asked>,
) -> f32 {
    let words = ctx.words;
    let palette = ctx.palette;
    let (left, width) = (column.inner_left(), column.inner_width());
    let y = top;
    let y = unit_field(ui, id.with("unit"), column, y, unit, ctx, state, asked);
    let mut line = column.field(ui, y, true, palette);
    let mut take = |field: Field, line: f32, label: &str, symbol: &str, state: &mut State| {
        if let Some(value) = form::number_line(
            ui,
            id.with(("field", field as u8)),
            left,
            width,
            line,
            label,
            &field.shown(curve, &ctx.locale),
            symbol,
            match field {
                Field::IdleCelsius | Field::LoadCelsius => Spin::by(1.0),
                Field::IdlePercent | Field::LoadPercent => unit.bounds(),
                Field::Hold => Spin::by(1.0).within(Some(0.0), None),
            },
            palette,
            state,
        ) && let Some(next) = field.put(curve, value, &ctx.locale)
        {
            asked.push(Asked::Curve(next));
        }
    };
    for (index, field) in Field::BAND.into_iter().enumerate() {
        if index > 0 {
            line += LINE_GAP;
        }
        let (label, symbol) = match field {
            Field::IdleCelsius => (words.idle_temperature(), ctx.locale.temperature_symbol()),
            Field::LoadCelsius => (words.load_temperature(), ctx.locale.temperature_symbol()),
            Field::IdlePercent => (words.idle_output(), unit.si(words)),
            _ => (words.load_output(), unit.si(words)),
        };
        take(field, line, label, symbol, state);
        line += NUMBER_LINE;
    }
    line += HINT_GAP;
    line += form::hint(
        ui,
        words.trigger_why(),
        left,
        width,
        line,
        palette.ink_faint,
    );
    let y = line + form::FIELD_Y;

    // The hold, on its own.
    let line = column.field(ui, y, true, palette);
    take(Field::Hold, line, words.hold_time(), "s", state);
    let mut y = line + NUMBER_LINE + HINT_GAP;
    y += form::hint(ui, words.hold_why(), left, width, y, palette.ink_faint);
    y + form::FIELD_Y
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_trigger() -> CurveDef {
        serde_json::from_value(serde_json::json!({
            "type": "trigger", "id": "c", "name": "Gehäuse", "profile": "p1",
            "sensor": "cpu/0/temp/package", "idle_celsius": 40, "load_celsius": 60,
            "idle_percent": 30, "load_percent": 80, "hold_s": 10
        }))
        .expect("a trigger")
    }

    fn locale(unit: Option<&str>) -> Locale {
        Locale::restore(Some("de"), unit, "de-DE")
    }

    /// The five numbers, and the whole curve
    /// back with the one changed.
    #[test]
    fn it_shows_the_five_numbers_and_hands_back_the_whole_curve() {
        let curve = a_trigger();
        let all = [
            Field::IdleCelsius,
            Field::LoadCelsius,
            Field::IdlePercent,
            Field::LoadPercent,
            Field::Hold,
        ];
        let shown: Vec<String> = all
            .iter()
            .map(|field| field.shown(&curve, &locale(None)))
            .collect();
        assert_eq!(shown, ["40", "60", "30", "80", "10"]);
        let next = Field::Hold
            .put(&curve, 30.0, &locale(None))
            .expect("changed");
        let mut wanted = serde_json::to_value(&curve).expect("json");
        wanted["hold_s"] = serde_json::json!(30.0);
        assert_eq!(serde_json::to_value(&next).expect("json"), wanted);
    }

    /// The idle pair and the load pair kept apart.
    #[test]
    fn it_keeps_the_idle_pair_and_the_load_pair_apart() {
        let here = locale(None);
        let mut curve = a_trigger();
        for (field, value) in [
            (Field::IdleCelsius, 35.0),
            (Field::LoadCelsius, 70.0),
            (Field::IdlePercent, 25.0),
            (Field::LoadPercent, 95.0),
        ] {
            curve = field.put(&curve, value, &here).expect("changed");
        }
        let shown: Vec<String> = Field::BAND
            .iter()
            .map(|field| field.shown(&curve, &here))
            .collect();
        assert_eq!(shown, ["35", "70", "25", "95"]);
        assert_eq!(Field::Hold.shown(&curve, &here), "10");
    }

    /// The trigger panel in °F: both thresholds in °F, one typed in °F stored
    /// as the exact °C and read back as typed.
    #[test]
    fn the_thresholds_are_in_fahrenheit_where_it_is_chosen() {
        let fahrenheit = locale(Some("fahrenheit"));
        let curve = a_trigger();
        assert_eq!(Field::IdleCelsius.shown(&curve, &fahrenheit), "104");
        assert_eq!(Field::LoadCelsius.shown(&curve, &fahrenheit), "140");
        let next = Field::LoadCelsius
            .put(&curve, 150.0, &fahrenheit)
            .expect("changed");
        assert_eq!(Field::LoadCelsius.shown(&next, &fahrenheit), "150");
        let CurveDef::Trigger { load_celsius, .. } = next else {
            panic!("a trigger");
        };
        assert!((f64::from(load_celsius) - 65.555_556).abs() < 1e-4);
    }

    /// The panel mounted alone with a curve that does not change, and what
    /// it reports kept.
    mod mounted {
        use super::*;
        use crate::pages::curve_editor::parameters::mounted::{COLUMN, Draw, Mounted, Panel};

        fn a_panel(curve: CurveDef, unit: Option<&str>) -> Mounted<Asked> {
            let mut draw: Box<Draw<'static, _>> = Box::new(
                move |ui: &Ui, ctx: &Ctx<'_>, state: &mut State, asked: &mut Vec<Asked>| {
                    let unit = Unit {
                        output: hwcockpit_config::Output::Percent,
                        calibrated: false,
                        measured: false,
                    };
                    show(
                        ui,
                        Id::NULL.with("trigger"),
                        COLUMN,
                        20.0,
                        &curve,
                        unit,
                        ctx,
                        state,
                        asked,
                    );
                },
            );
            (Panel::open(locale(unit), &mut draw), draw)
        }

        /// 150 into a field whose curve says
        /// 80 is reported, and the field shows the curve's 80 again.
        #[test]
        fn shows_what_became_of_the_number_and_not_what_was_typed() {
            let (mut panel, mut draw) = a_panel(a_trigger(), None);
            let load = panel.speech().load_output();
            panel.commit(load, "150", &mut draw);
            let said: Vec<f32> = panel
                .asked
                .iter()
                .filter_map(|asked| match asked {
                    Asked::Curve(CurveDef::Trigger { load_percent, .. }) => Some(*load_percent),
                    _ => None,
                })
                .collect();
            assert_eq!(said, [150.0]);
            assert_eq!(panel.value(load), "80");
        }

        /// The trigger panel in °F: "writes nothing for a threshold that is looked at and left" -
        /// 41 °C, no whole °F.
        #[test]
        fn writes_nothing_for_a_threshold_that_is_looked_at_and_left() {
            let mut curve = serde_json::to_value(a_trigger()).expect("json");
            curve["idle_celsius"] = serde_json::json!(41);
            let curve = serde_json::from_value(curve).expect("a trigger");
            let (mut panel, mut draw) = a_panel(curve, Some("fahrenheit"));
            let idle = panel.speech().idle_temperature();
            panel.look_at(idle, &mut draw);
            assert_eq!(panel.asked.len(), 0);
        }
    }
}
