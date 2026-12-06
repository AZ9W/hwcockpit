// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panel of an auto curve: the loop it runs - the
//! temperature it works towards, how near counts as near enough, how fast it
//! moves - and the two ends it may never leave, each of the first three
//! with its sentence. No band section beside it: the dead band is this
//! curve's own number.
//!
//! What leaves is the curve rebuilt whole with the one number changed
//! ([`Field::put`]); the target is typed in the unit chosen and stored in
//! °C, the dead band - a difference - in kelvin by the factor alone
//! (ADR-0115).

use egui::{Id, Ui};
use hwcockpit_config::{CurveDef, MAX_DEADBAND};

use super::form::{self, Column, HINT_GAP, LINE_GAP, NUMBER_LINE};
use super::parameters::{Asked, Ctx, Unit, f32_of, unit_field};
use crate::components::number_field::{self, Spin};
use crate::shell::State;
use crate::words::locale::Locale;
use crate::words::shared::as_written;

/// The five numbers, in the panel's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Target,
    Deadband,
    Step,
    Floor,
    Ceiling,
}

impl Field {
    const ALL: [Self; 5] = [
        Self::Target,
        Self::Deadband,
        Self::Step,
        Self::Floor,
        Self::Ceiling,
    ];

    /// What the field shows of `curve`.
    pub(crate) fn shown(self, curve: &CurveDef, locale: &Locale) -> String {
        let CurveDef::Auto {
            target_celsius,
            deadband,
            step_per_s,
            min_percent,
            max_percent,
            ..
        } = curve
        else {
            return String::new();
        };
        match self {
            Self::Target => as_written(locale.to_field(f64::from(*target_celsius))),
            Self::Deadband => as_written(locale.to_field_delta(f64::from(*deadband))),
            Self::Step => number_field::shown(*step_per_s),
            Self::Floor => number_field::shown(*min_percent),
            Self::Ceiling => number_field::shown(*max_percent),
        }
    }

    /// The curve with this number replaced by `value`, as typed.
    pub(crate) fn put(self, curve: &CurveDef, value: f64, locale: &Locale) -> Option<CurveDef> {
        let mut changed = curve.clone();
        let CurveDef::Auto {
            target_celsius,
            deadband,
            step_per_s,
            min_percent,
            max_percent,
            ..
        } = &mut changed
        else {
            return None;
        };
        match self {
            Self::Target => *target_celsius = f32_of(locale.from_shown(value)),
            Self::Deadband => *deadband = f32_of(locale.from_shown_delta(value)),
            Self::Step => *step_per_s = f32_of(value),
            Self::Floor => *min_percent = f32_of(value),
            Self::Ceiling => *max_percent = f32_of(value),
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
    let si = unit.si(words);
    let step_unit = format!("{si}/s");
    let y = top;
    let y = unit_field(ui, id.with("unit"), column, y, unit, ctx, state, asked);
    let mut line = column.field(ui, y, true, palette);
    for (index, field) in Field::ALL.into_iter().enumerate() {
        if index > 0 {
            line += LINE_GAP;
        }
        let (label, symbol) = match field {
            Field::Target => (words.target_temperature(), ctx.locale.temperature_symbol()),
            Field::Deadband => (words.deadband(), ctx.locale.delta_symbol()),
            Field::Step => (words.step_size(), step_unit.as_str()),
            Field::Floor => (words.output_floor(), si),
            Field::Ceiling => (words.output_ceiling(), si),
        };
        if let Some(value) = form::number_line(
            ui,
            id.with(("field", index)),
            left,
            width,
            line,
            label,
            &field.shown(curve, &ctx.locale),
            symbol,
            match field {
                Field::Target => Spin::by(1.0),
                Field::Deadband => Spin::by(0.5).within(
                    Some(0.0),
                    Some(ctx.locale.to_field_delta(f64::from(MAX_DEADBAND))),
                ),
                Field::Step => Spin::by(0.5).within(Some(0.5), Some(100.0)),
                Field::Floor | Field::Ceiling => unit.bounds(),
            },
            palette,
            state,
        ) && let Some(next) = field.put(curve, value, &ctx.locale)
        {
            asked.push(Asked::Curve(next));
        }
        line += NUMBER_LINE;
        // The sentence of each of the loop's numbers under its line; the
        // line after it keeps the rhythm.
        let said = match field {
            Field::Deadband => Some(words.deadband_why()),
            Field::Step => Some(words.step_why(si == words.si_rpm())),
            _ => None,
        };
        if let Some(said) = said {
            line += HINT_GAP;
            line += form::hint(ui, said, left, width, line, palette.ink_faint);
        }
    }
    line += HINT_GAP;
    line += form::hint(ui, words.auto_why(), left, width, line, palette.ink_faint);
    line + form::FIELD_Y
}

#[cfg(test)]
mod tests {
    use super::*;

    fn an_auto() -> CurveDef {
        serde_json::from_value(serde_json::json!({
            "type": "auto", "id": "c", "name": "Ziel", "profile": "p1",
            "sensor": "cpu/0/temp/package", "target_celsius": 60, "deadband": 2,
            "step_per_s": 1, "min_percent": 20, "max_percent": 100
        }))
        .expect("an auto curve")
    }

    fn locale(unit: Option<&str>) -> Locale {
        Locale::restore(Some("de"), unit, "de-DE")
    }

    /// The five numbers, each reported by its
    /// own name, the whole curve back.
    #[test]
    fn it_shows_the_five_numbers_and_reports_each_by_its_name() {
        let here = locale(None);
        let curve = an_auto();
        let shown: Vec<String> = Field::ALL
            .iter()
            .map(|field| field.shown(&curve, &here))
            .collect();
        assert_eq!(shown, ["60", "2", "1", "20", "100"]);
        let mut fed = curve.clone();
        for (field, value) in [
            (Field::Target, 65.0),
            (Field::Deadband, 3.0),
            (Field::Step, 2.5),
            (Field::Floor, 25.0),
            (Field::Ceiling, 90.0),
        ] {
            fed = field.put(&fed, value, &here).expect("changed");
        }
        let shown: Vec<String> = Field::ALL
            .iter()
            .map(|field| field.shown(&fed, &here))
            .collect();
        assert_eq!(shown, ["65", "3", "2.5", "25", "90"]);
        let one = Field::Step.put(&curve, 0.5, &here).expect("changed");
        let mut wanted = serde_json::to_value(&curve).expect("json");
        wanted["step_per_s"] = serde_json::json!(0.5);
        assert_eq!(serde_json::to_value(&one).expect("json"), wanted);
    }

    /// The auto panel in °F: the
    /// target in °F, the dead band in °F without the offset; a dead band
    /// typed in °F stored as kelvin by the factor alone.
    #[test]
    fn the_target_and_the_dead_band_are_in_fahrenheit_where_it_is_chosen() {
        let fahrenheit = locale(Some("fahrenheit"));
        let curve = an_auto();
        assert_eq!(Field::Target.shown(&curve, &fahrenheit), "140");
        assert_eq!(Field::Deadband.shown(&curve, &fahrenheit), "3.6");
        let next = Field::Deadband
            .put(&curve, 9.0, &fahrenheit)
            .expect("changed");
        let CurveDef::Auto { deadband, .. } = &next else {
            panic!("an auto curve");
        };
        assert!((f64::from(*deadband) - 5.0).abs() < 1e-6);
        assert_eq!(Field::Deadband.shown(&next, &fahrenheit), "9");
        let next = Field::Target
            .put(&curve, 150.0, &fahrenheit)
            .expect("changed");
        assert_eq!(Field::Target.shown(&next, &fahrenheit), "150");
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
                        Id::NULL.with("auto"),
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
        /// 100 is reported, and the field shows the curve's 100 again.
        #[test]
        fn shows_what_became_of_the_number_and_not_what_was_typed() {
            let (mut panel, mut draw) = a_panel(an_auto(), None);
            let ceiling = panel.speech().output_ceiling();
            panel.commit(ceiling, "150", &mut draw);
            let said: Vec<f32> = panel
                .asked
                .iter()
                .filter_map(|asked| match asked {
                    Asked::Curve(CurveDef::Auto { max_percent, .. }) => Some(*max_percent),
                    _ => None,
                })
                .collect();
            assert_eq!(said, [150.0]);
            assert_eq!(panel.value(ceiling), "100");
        }

        /// The auto panel in °F:
        /// "writes nothing for a field that is looked at and left" - 61 °C
        /// and 1.5 K, whose °F are no whole numbers.
        #[test]
        fn writes_nothing_for_a_field_that_is_looked_at_and_left() {
            let mut curve = serde_json::to_value(an_auto()).expect("json");
            curve["target_celsius"] = serde_json::json!(61);
            curve["deadband"] = serde_json::json!(1.5);
            let curve = serde_json::from_value(curve).expect("an auto curve");
            let (mut panel, mut draw) = a_panel(curve, Some("fahrenheit"));
            let speech = panel.speech();
            panel.look_at(speech.target_temperature(), &mut draw);
            panel.look_at(speech.deadband(), &mut draw);
            assert_eq!(panel.asked.len(), 0);
        }
    }
}
