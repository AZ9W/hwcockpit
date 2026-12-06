// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panel of a sync curve: the output it follows,
//! and the shift off it (F-015). No unit switch: it copies a duty.
//!
//! - **The output** is chosen among every output this machine has, the one
//!   the curve itself drives included - a ring is refused when the document
//!   is stored, which names the profile. A stored output the machine no
//!   longer reports is kept as a choice of its own, its identifier's end, and
//!   a curve without one shows a dash ([`choices`]); while none is chosen, a
//!   hint says what that costs, in the colour of something unfinished.
//! - **The shift** is a kind and a number: points added, or a factor. A
//!   switch of the kind starts the number at what means "follow exactly" -
//!   nought points, a factor of one ([`with_kind`]).

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_config::{CurveDef, SyncOffset};
use hwcockpit_ipc::ControlInfo;

use super::form::{self, CONTROL_LINE, Column, HINT_GAP};
use super::parameters::{Asked, Ctx, f32_of};
use crate::components::number_field;
use crate::components::select::{self, Select};
use crate::look;
use crate::shell::State;

/// The choices of the output's select, by identifier and name, and which is
/// chosen: a stored output the machine no longer reports - or none at all -
/// first, as itself, then every output.
pub(crate) fn choices(
    chosen: &str,
    controls: &[ControlInfo],
    name: &dyn Fn(&ControlInfo) -> String,
) -> (Vec<(String, String)>, usize) {
    let mut listed = Vec::new();
    if !controls.iter().any(|each| each.id == chosen) {
        let shown = if chosen.is_empty() {
            "–".to_owned()
        } else {
            crate::pages::overview::figures::short(chosen)
        };
        listed.push((chosen.to_owned(), shown));
    }
    listed.extend(
        controls
            .iter()
            .map(|control| (control.id.clone(), name(control))),
    );
    let at = listed.iter().position(|(id, _)| id == chosen).unwrap_or(0);
    (listed, at)
}

/// The sync curve following another output.
pub(crate) fn with_control(curve: &CurveDef, next: &str) -> Option<CurveDef> {
    let mut changed = curve.clone();
    let CurveDef::Sync { control, .. } = &mut changed else {
        return None;
    };
    next.clone_into(control);
    Some(changed)
}

/// The sync curve with its shift of the other kind, at the value that
/// means "follow exactly".
pub(crate) fn with_kind(curve: &CurveDef, proportional: bool) -> Option<CurveDef> {
    let mut changed = curve.clone();
    let CurveDef::Sync { offset, .. } = &mut changed else {
        return None;
    };
    *offset = if proportional {
        SyncOffset::Proportional { factor: 1.0 }
    } else {
        SyncOffset::Absolute { percent: 0.0 }
    };
    Some(changed)
}

/// The sync curve with its shift's number replaced, of the kind it is.
pub(crate) fn with_offset(curve: &CurveDef, value: f64) -> Option<CurveDef> {
    let mut changed = curve.clone();
    let CurveDef::Sync { offset, .. } = &mut changed else {
        return None;
    };
    *offset = match offset {
        SyncOffset::Absolute { .. } => SyncOffset::Absolute {
            percent: f32_of(value),
        },
        SyncOffset::Proportional { .. } => SyncOffset::Proportional {
            factor: f32_of(value),
        },
    };
    Some(changed)
}

/// Draws the panel from `top`; says where it ends.
#[expect(
    clippy::too_many_arguments,
    reason = "the panel's place, its curve and outputs, and the frame's state"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the output, the kind of shift and its field, in the order they stand"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    column: Column,
    top: f32,
    curve: &CurveDef,
    controls: &[ControlInfo],
    name: &dyn Fn(&ControlInfo) -> String,
    ctx: &Ctx<'_>,
    state: &mut State,
    asked: &mut Vec<Asked>,
) -> f32 {
    let CurveDef::Sync {
        control, offset, ..
    } = curve
    else {
        return top;
    };
    let words = ctx.words;
    let palette = ctx.palette;
    let (left, width) = (column.inner_left(), column.inner_width());
    let right = left + width;
    let painter = ui.painter();
    let y = top;

    // The output it follows.
    let line = column.field(ui, y, false, palette);
    form::name(ui, words.follows(), left, line + 1.85, palette);
    let (listed, at) = choices(control, controls, name);
    let names: Vec<String> = listed.iter().map(|(_, shown)| shown.clone()).collect();
    let wide = select::width(painter, &names, 0.6 * width);
    if let Some(picked) = select::show_kept(
        ui,
        id.with("control"),
        Rect::from_min_size(pos2(right - wide, line), vec2(wide, select::HEIGHT)),
        &Select {
            names: &names,
            chosen: at,
            enabled: true,
            groups: &[],
        },
        palette,
        &mut state.focus,
    ) && picked != at
        && let Some((next, _)) = listed.get(picked)
        && let Some(next) = with_control(curve, next)
    {
        asked.push(Asked::Curve(next));
    }
    let mut y = line + CONTROL_LINE;
    if control.is_empty() {
        y += HINT_GAP;
        y += form::hint(ui, words.sync_no_control(), left, width, y, palette.warn);
    }
    let y = y + form::FIELD_Y;

    // The shift: its kind and its number, as a pair at the line's end.
    let line = column.field(ui, y, true, palette);
    form::name(ui, words.sync_offset(), left, line + 1.85, palette);
    let (absolute, shown) = match offset {
        SyncOffset::Absolute { percent } => (true, number_field::shown(*percent)),
        SyncOffset::Proportional { factor } => (false, number_field::shown(*factor)),
    };
    let field = Rect::from_min_size(
        pos2(
            right - number_field::WIDTH,
            line + (CONTROL_LINE - number_field::HEIGHT) / 2.0,
        ),
        vec2(number_field::WIDTH, number_field::HEIGHT),
    );
    let kinds = vec![
        words.sync_absolute().to_owned(),
        words.sync_proportional().to_owned(),
    ];
    let wide = select::width(painter, &kinds, f32::INFINITY);
    let kind = Rect::from_min_size(
        pos2(field.min.x - look::SPACE[2] - wide, line),
        vec2(wide, select::HEIGHT),
    );
    if let Some(picked) = select::show_kept(
        ui,
        id.with("kind"),
        kind,
        &Select {
            names: &kinds,
            chosen: usize::from(!absolute),
            enabled: true,
            groups: &[],
        },
        palette,
        &mut state.focus,
    ) && (picked == 1) == absolute
        && let Some(next) = with_kind(curve, picked == 1)
    {
        asked.push(Asked::Curve(next));
    }
    // Two fields and not one: a kind of its own each.
    let field_id = id.with(if absolute { "points" } else { "factor" });
    // `step="1" min="-100" max="100"`, and `step="0.05" min="0" max="10"`.
    let spin = if absolute {
        number_field::Spin::by(1.0).within(Some(-100.0), Some(100.0))
    } else {
        number_field::Spin::by(0.05).within(Some(0.0), Some(10.0))
    };
    if let Some(value) =
        number_field::show(ui, field_id, field, &shown, spin, palette, &mut state.focus)
        && let Some(next) = with_offset(curve, value)
    {
        asked.push(Asked::Curve(next));
    }
    // Named after the quantity it holds, points added or a factor.
    number_field::name(
        ui,
        field_id,
        if absolute {
            words.sync_absolute()
        } else {
            words.sync_proportional()
        },
    );
    let mut y = line + CONTROL_LINE + HINT_GAP;
    y += form::hint(ui, words.sync_why(), left, width, y, palette.ink_faint);
    y += HINT_GAP;
    y += form::hint(
        ui,
        words.sync_offset_why(absolute),
        left,
        width,
        y,
        palette.ink_faint,
    );
    y + form::FIELD_Y
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_sync(control: &str, offset: &serde_json::Value) -> CurveDef {
        serde_json::from_value(serde_json::json!({
            "type": "sync", "id": "c", "name": "Hinten", "profile": "p1",
            "control": control, "offset": offset
        }))
        .expect("a sync curve")
    }

    fn controls() -> Vec<ControlInfo> {
        (0..3)
            .map(|at| {
                serde_json::from_value(serde_json::json!({
                    "id": format!("lpc/nct6798d/pwm/{at}"), "name": format!("PWM {at}"),
                    "min_duty": 0.0, "supports_zero": true,
                    "stopping_needs_release": false, "writable": true
                }))
                .expect("a control")
            })
            .collect()
    }

    fn named(control: &ControlInfo) -> String {
        control.name.clone()
    }

    /// Every output this machine has, the one
    /// stored chosen; a stored one it no longer has kept and chosen.
    #[test]
    fn every_output_is_offered_and_a_stray_one_kept() {
        let outputs = controls();
        let (listed, at) = choices("lpc/nct6798d/pwm/0", &outputs, &named);
        assert_eq!(listed.len(), 3);
        assert_eq!(at, 0);
        let (listed, at) = choices("lpc/nct6798d/pwm/9", &outputs, &named);
        assert_eq!(listed.len(), 4);
        assert_eq!(listed[at].0, "lpc/nct6798d/pwm/9");
        let (listed, at) = choices("", &outputs, &named);
        assert_eq!(listed[at].1, "–");
    }

    /// The output chosen is reported; a switch of the shift's kind starts at
    /// what means "follow exactly", whichever way.
    #[test]
    fn the_shift_starts_at_following_exactly() {
        let absolute = a_sync(
            "lpc/nct6798d/pwm/0",
            &serde_json::json!({ "kind": "absolute", "percent": 0 }),
        );
        let chosen = with_control(&absolute, "lpc/nct6798d/pwm/2").expect("changed");
        assert_eq!(chosen.control(), Some("lpc/nct6798d/pwm/2"));
        let proportional = with_kind(&absolute, true).expect("changed");
        assert_eq!(
            serde_json::to_value(&proportional).expect("json")["offset"],
            serde_json::json!({ "kind": "proportional", "factor": 1.0 })
        );
        let half = a_sync(
            "lpc/nct6798d/pwm/0",
            &serde_json::json!({ "kind": "proportional", "factor": 0.5 }),
        );
        let back = with_kind(&half, false).expect("changed");
        assert_eq!(
            serde_json::to_value(&back).expect("json")["offset"],
            serde_json::json!({ "kind": "absolute", "percent": 0.0 })
        );
        let shifted = with_offset(&absolute, 5.0).expect("changed");
        assert_eq!(
            serde_json::to_value(&shifted).expect("json")["offset"],
            serde_json::json!({ "kind": "absolute", "percent": 5.0 })
        );
    }

    /// What the panel says, on the panel mounted alone (`a_panel`) with the
    /// three outputs.
    mod mounted {
        use super::*;
        use crate::pages::curve_editor::parameters::mounted::{COLUMN, Panel};
        use crate::words::locale::Locale;

        fn a_panel(curve: CurveDef) -> Panel<Asked> {
            let outputs = controls();
            let mut draw =
                move |ui: &Ui, ctx: &Ctx<'_>, state: &mut State, asked: &mut Vec<Asked>| {
                    show(
                        ui,
                        Id::NULL.with("sync"),
                        COLUMN,
                        20.0,
                        &curve,
                        &outputs,
                        &named,
                        ctx,
                        state,
                        asked,
                    );
                };
            Panel::open(Locale::restore(Some("de"), None, "de-DE"), &mut draw)
        }

        /// Whether the panel paints this sentence, over as many lines as it
        /// takes.
        fn says(panel: &Panel<Asked>, sentence: &str) -> bool {
            let plain = |text: &str| text.split_whitespace().collect::<String>();
            plain(&panel.texts().join(" ")).contains(&plain(sentence))
        }

        fn absolute() -> serde_json::Value {
            serde_json::json!({ "kind": "absolute", "percent": 0 })
        }

        #[test]
        fn warns_while_no_output_is_named_without_calling_it_an_error() {
            let panel = a_panel(a_sync("", &absolute()));
            assert!(says(&panel, panel.speech().sync_no_control()));
        }

        #[test]
        fn says_nothing_of_the_sort_once_an_output_is_named() {
            let panel = a_panel(a_sync("lpc/nct6798d/pwm/0", &absolute()));
            assert!(!says(&panel, panel.speech().sync_no_control()));
        }

        #[test]
        fn names_the_offset_field_after_the_kind_it_is_holding() {
            let panel = a_panel(a_sync("lpc/nct6798d/pwm/0", &absolute()));
            assert_eq!(panel.value(panel.speech().sync_absolute()), "0");
            let factor = a_panel(a_sync(
                "lpc/nct6798d/pwm/0",
                &serde_json::json!({ "kind": "proportional", "factor": 1 }),
            ));
            assert_eq!(factor.value(factor.speech().sync_proportional()), "1");
        }
    }
}
