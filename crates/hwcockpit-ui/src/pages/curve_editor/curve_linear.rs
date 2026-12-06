// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panel of a linear curve: two temperatures and
//! the two duties it runs between, under its kind and the unit switch.
//!
//! What leaves is the curve rebuilt whole with the one number changed
//! ([`Field::put`]), from the curve it was given and not from its last
//! answer; a temperature is typed in the unit chosen and stored in °C
//! (ADR-0115), shown to two places. A number is taken when its field is
//! done, an emptied field says nothing, and the field shows what became of
//! the number afterwards (`components/number_field.rs`).

use egui::{Id, Ui};
use hwcockpit_config::CurveDef;

use super::form::{self, Column, LINE_GAP, NUMBER_LINE};
use super::parameters::{Asked, Ctx, Unit, f32_of, unit_field};
use crate::shell::State;
use crate::words::locale::Locale;
use crate::words::shared::as_written;

/// The four numbers, in the panel's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    MinCelsius,
    MaxCelsius,
    MinPercent,
    MaxPercent,
}

impl Field {
    const ALL: [Self; 4] = [
        Self::MinCelsius,
        Self::MaxCelsius,
        Self::MinPercent,
        Self::MaxPercent,
    ];

    /// What the field shows of `curve`: a temperature in the unit chosen,
    /// a duty as stored.
    pub(crate) fn shown(self, curve: &CurveDef, locale: &Locale) -> String {
        let CurveDef::Linear {
            min_celsius,
            max_celsius,
            min_percent,
            max_percent,
            ..
        } = curve
        else {
            return String::new();
        };
        match self {
            Self::MinCelsius => as_written(locale.to_field(f64::from(*min_celsius))),
            Self::MaxCelsius => as_written(locale.to_field(f64::from(*max_celsius))),
            Self::MinPercent => crate::components::number_field::shown(*min_percent),
            Self::MaxPercent => crate::components::number_field::shown(*max_percent),
        }
    }

    /// The curve with this number replaced by `value`, as typed.
    pub(crate) fn put(self, curve: &CurveDef, value: f64, locale: &Locale) -> Option<CurveDef> {
        let mut changed = curve.clone();
        let CurveDef::Linear {
            min_celsius,
            max_celsius,
            min_percent,
            max_percent,
            ..
        } = &mut changed
        else {
            return None;
        };
        let celsius = f32_of(locale.from_shown(value));
        match self {
            Self::MinCelsius => *min_celsius = celsius,
            Self::MaxCelsius => *max_celsius = celsius,
            Self::MinPercent => *min_percent = f32_of(value),
            Self::MaxPercent => *max_percent = f32_of(value),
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
    let y = top;
    let y = unit_field(ui, id.with("unit"), column, y, unit, ctx, state, asked);
    let mut line = column.field(ui, y, true, ctx.palette);
    for (index, field) in Field::ALL.into_iter().enumerate() {
        if index > 0 {
            line += LINE_GAP;
        }
        let (label, symbol) = match field {
            Field::MinCelsius => (words.min_temperature(), ctx.locale.temperature_symbol()),
            Field::MaxCelsius => (words.max_temperature(), ctx.locale.temperature_symbol()),
            Field::MinPercent => (words.min_output(), unit.si(words)),
            Field::MaxPercent => (words.max_output(), unit.si(words)),
        };
        if let Some(value) = form::number_line(
            ui,
            id.with(("field", index)),
            column.inner_left(),
            column.inner_width(),
            line,
            label,
            &field.shown(curve, &ctx.locale),
            symbol,
            match field {
                Field::MinCelsius | Field::MaxCelsius => {
                    crate::components::number_field::Spin::by(1.0)
                }
                Field::MinPercent | Field::MaxPercent => unit.bounds(),
            },
            ctx.palette,
            state,
        ) && let Some(next) = field.put(curve, value, &ctx.locale)
        {
            asked.push(Asked::Curve(next));
        }
        line += NUMBER_LINE;
    }
    line + form::FIELD_Y
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_linear() -> CurveDef {
        serde_json::from_value(serde_json::json!({
            "type": "linear", "id": "c", "name": "Gehäuse", "profile": "p1",
            "sensor": "cpu/0/temp/package", "min_celsius": 40, "max_celsius": 80,
            "min_percent": 20, "max_percent": 100,
            "hysteresis": { "celsius": 0, "ignore_at_limits": true }
        }))
        .expect("a linear curve")
    }

    fn celsius() -> Locale {
        Locale::restore(Some("de"), None, "de-DE")
    }

    fn fahrenheit() -> Locale {
        Locale::restore(Some("de"), Some("fahrenheit"), "de-DE")
    }

    /// The four numbers the curve is made of.
    #[test]
    fn it_shows_the_four_numbers_the_curve_is_made_of() {
        let curve = a_linear();
        let shown: Vec<String> = Field::ALL
            .iter()
            .map(|field| field.shown(&curve, &celsius()))
            .collect();
        assert_eq!(shown, ["40", "80", "20", "100"]);
    }

    /// The whole curve with the one number changed, each by its own name,
    /// each built from the curve it was given.
    #[test]
    fn it_hands_back_the_whole_curve_with_the_one_number_changed() {
        let curve = a_linear();
        let next = Field::MinCelsius
            .put(&curve, 45.0, &celsius())
            .expect("changed");
        let mut wanted = serde_json::to_value(&curve).expect("json");
        wanted["min_celsius"] = serde_json::json!(45.0);
        assert_eq!(serde_json::to_value(&next).expect("json"), wanted);
        let fed = Field::MaxCelsius
            .put(&curve, 85.0, &celsius())
            .expect("changed");
        let fed = Field::MinPercent
            .put(&fed, 25.0, &celsius())
            .expect("changed");
        let fed = Field::MaxPercent
            .put(&fed, 90.0, &celsius())
            .expect("changed");
        let shown: Vec<String> = Field::ALL
            .iter()
            .map(|field| field.shown(&fed, &celsius()))
            .collect();
        assert_eq!(shown, ["40", "85", "25", "90"]);
        // Not from its last answer: a second report carries only its change.
        let second = Field::MinPercent
            .put(&curve, 25.0, &celsius())
            .expect("changed");
        assert_eq!(Field::MaxCelsius.shown(&second, &celsius()), "80");
    }

    /// The linear panel in °F: both ends shown in °F, an end typed in °F
    /// stored as the exact °C and read back as typed.
    #[test]
    fn the_ends_are_in_fahrenheit_where_it_is_chosen() {
        let curve = a_linear();
        assert_eq!(Field::MinCelsius.shown(&curve, &fahrenheit()), "104");
        assert_eq!(Field::MaxCelsius.shown(&curve, &fahrenheit()), "176");
        let next = Field::MaxCelsius
            .put(&curve, 130.0, &fahrenheit())
            .expect("changed");
        let CurveDef::Linear { max_celsius, .. } = &next else {
            panic!("linear");
        };
        assert!((f64::from(*max_celsius) - 54.444_444).abs() < 1e-4);
        assert_eq!(Field::MaxCelsius.shown(&next, &fahrenheit()), "130");
        // The duty is a duty in either unit.
        assert_eq!(Field::MinPercent.shown(&curve, &fahrenheit()), "20");
    }

    /// The panel mounted alone with a curve that does not change, and what
    /// it reports kept.
    mod mounted {
        use super::*;
        use crate::pages::curve_editor::parameters::mounted::{COLUMN, Draw, Mounted, Panel};

        fn a_panel(curve: CurveDef, locale: Locale) -> Mounted<Asked> {
            let mut draw: Box<Draw<'static, _>> = Box::new(
                move |ui: &Ui, ctx: &Ctx<'_>, state: &mut State, asked: &mut Vec<Asked>| {
                    let unit = Unit {
                        output: hwcockpit_config::Output::Percent,
                        calibrated: false,
                        measured: false,
                    };
                    show(
                        ui,
                        Id::NULL.with("linear"),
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
            (Panel::open(locale, &mut draw), draw)
        }

        /// 150 into a field whose curve says
        /// 100 is reported - what to do with it is the parent's -, and the
        /// field shows the curve's 100 again.
        #[test]
        fn shows_what_became_of_the_number_and_not_what_was_typed() {
            let (mut panel, mut draw) = a_panel(a_linear(), celsius());
            let most = panel.speech().max_output();
            panel.commit(most, "150", &mut draw);
            let said: Vec<f32> = panel
                .asked
                .iter()
                .filter_map(|asked| match asked {
                    Asked::Curve(CurveDef::Linear { max_percent, .. }) => Some(*max_percent),
                    _ => None,
                })
                .collect();
            assert_eq!(said, [150.0]);
            assert_eq!(panel.value(most), "100");
        }

        /// The linear panel in °F:
        /// "writes nothing for an end that is looked at and left" - 81 °C,
        /// no whole °F.
        #[test]
        fn writes_nothing_for_an_end_that_is_looked_at_and_left() {
            let mut curve = serde_json::to_value(a_linear()).expect("json");
            curve["max_celsius"] = serde_json::json!(81);
            let curve = serde_json::from_value(curve).expect("a linear curve");
            let (mut panel, mut draw) = a_panel(curve, fahrenheit());
            let end = panel.speech().max_temperature();
            panel.look_at(end, &mut draw);
            assert_eq!(panel.asked.len(), 0);
        }
    }
}
