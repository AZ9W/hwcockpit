// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panel of a fixed curve: the one duty it always
//! asks for, under its kind and the unit switch. What leaves is the curve
//! rebuilt whole with that duty ([`with_percent`]); the field takes a number
//! when it is done and shows what became of it (`components/number_field.rs`).

use egui::{Id, Ui};
use hwcockpit_config::CurveDef;

use super::form::{self, Column, NUMBER_LINE};
use super::parameters::{Asked, Ctx, Unit, f32_of, unit_field};
use crate::shell::State;

/// The fixed curve with another duty; nothing for another kind.
pub(crate) fn with_percent(curve: &CurveDef, value: f64) -> Option<CurveDef> {
    let mut changed = curve.clone();
    let CurveDef::Flat { percent, .. } = &mut changed else {
        return None;
    };
    *percent = f32_of(value);
    Some(changed)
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
    let CurveDef::Flat { percent, .. } = curve else {
        return top;
    };
    let y = top;
    let y = unit_field(ui, id.with("unit"), column, y, unit, ctx, state, asked);
    let line = column.field(ui, y, true, ctx.palette);
    if let Some(value) = form::number_line(
        ui,
        id.with("percent"),
        column.inner_left(),
        column.inner_width(),
        line,
        ctx.words.output_column(),
        &crate::components::number_field::shown(*percent),
        unit.si(ctx.words),
        unit.bounds(),
        ctx.palette,
        state,
    ) && let Some(next) = with_percent(curve, value)
    {
        asked.push(Asked::Curve(next));
    }
    line + NUMBER_LINE + form::FIELD_Y
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The whole curve with the one duty changed, nothing added.
    #[test]
    fn the_duty_is_the_curve() {
        let flat: CurveDef = serde_json::from_value(serde_json::json!({
            "type": "flat", "id": "f", "name": "Fest", "profile": "p", "percent": 45
        }))
        .expect("a fixed curve");
        let next = with_percent(&flat, 50.0).expect("changed");
        assert_eq!(
            serde_json::to_value(&next).expect("json"),
            serde_json::json!({
                "type": "flat", "id": "f", "name": "Fest", "profile": "p", "percent": 50.0
            })
        );
    }
}
