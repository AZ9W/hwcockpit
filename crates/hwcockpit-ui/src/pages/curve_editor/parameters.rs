// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A curve's settings: how it behaves, as opposed to what shape it has.
//! Until ADR-0275 the right column of the page; since then one panel in the
//! editor under the graph and the table of points, its sections folding
//! open and shut.
//!
//! From the top: the fans of the curve (`curve_fans.rs`); the panel of the
//! curve's own kind - the unit for a graph ([`unit_field`]), `curve_flat.rs`,
//! `curve_linear.rs`, `curve_mix.rs`, `curve_trigger.rs`, `curve_sync.rs`,
//! `curve_auto.rs`; the four sections that ask the same question of every
//! curve that has it - `curve_sensor.rs` for the four kinds that read a
//! sensor, `curve_hysteresis.rs` for a graph and a linear curve,
//! `curve_limits.rs` and `curve_now::show` for every one -; and the one line
//! that names the mixes taking the curve, each a way there (ADR-0193).
//!
//! **Each section's band is the button that folds it** (`folds.rs`): drawn
//! here, the section's own module drawing what stands under it while it is
//! open. What is open is the window's (`State::curve_folds`), per section
//! and not per curve. A shut "Lüfter dieser Kurve" has no "+", and its
//! selection closes with it.
//!
//! **Every change leaves as a whole curve** ([`Asked::Curve`]), rebuilt
//! from the one that came in and nothing added to it - the service refuses
//! a field it does not know -, and goes into the draft as one step of undo
//! (`Curves::replace`); a decision about an output - may it stand still,
//! what does it do without a reading - is a change of that output in the
//! same draft (`Curves::allow_standing`, `Curves::set_fallback`). All of it
//! leaves with the next "Übernehmen" in `config.put`.
//!
//! **The unit** (F-017) is here ([`unit_field`]): five
//! of the seven panels show it, and carrying the numbers across needs the
//! kind (`curve_in` in `curves/math.rs`). The switch to revolutions is
//! locked where an output following the curve has no measurement.

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_config::{CurveDef, Output};
use hwcockpit_ipc::{ControlInfo, SensorInfo, ValueQuality};

use super::curve_now;
use super::folds::{self, Folds, Section};
use super::form::{self, CONTROL_LINE, Column, HINT_GAP};
use crate::components::minor::Minor;
use crate::curves::derivations::{Fallback, Standing};
use crate::curves::shape::Shaping;
use crate::devices::DeviceName;
use crate::look::{Palette, size};
use crate::shell::State;
use crate::shell::text::{Face, Text};
use crate::words::Words;
use crate::words::locale::Locale;

/// What the column asks of the page in a frame.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Asked {
    /// The curve, changed and whole.
    Curve(CurveDef),
    /// The unit switched; the page carries the numbers across.
    Unit(Output),
    /// Whether an output may stand still (F-031).
    Standing(String, bool),
    /// What an output does without a reading: a fixed duty, already held to
    /// its floor, or nothing for the board's own control (ADR-0025).
    Fallback(String, Option<f64>),
    /// A mix taking the curve, to be put on the workbench.
    Choose(String),
    /// To the card of an output on the page "Ausgänge", or to the page.
    Card(Option<String>),
    /// One fan handed back to its board in the curve's profile.
    Release(String),
    /// Outputs put on the curve in its profile, as one step.
    Assign(Vec<String>),
}

/// What every panel draws with.
pub(crate) struct Ctx<'a> {
    pub(crate) palette: &'a Palette,
    pub(crate) words: &'a dyn Words,
    pub(crate) locale: Locale,
}

/// What the unit switch needs to know (`calibrated`, `output`,
/// `shape.profile`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Unit {
    /// What the numbers of the curve mean.
    pub(crate) output: Output,
    /// Whether every output following the curve has been measured.
    pub(crate) calibrated: bool,
    /// Whether the first of them has a measurement to convert through.
    pub(crate) measured: bool,
}

impl Unit {
    /// How a duty's field steps:
    /// from nought to a hundred by one, or in revolutions to the highest a
    /// curve may ask for by ten - single revolutions are finer than any fan
    /// is steady.
    pub(crate) fn bounds(self) -> crate::components::number_field::Spin {
        use crate::components::number_field::Spin;
        if self.output == Output::Rpm {
            Spin::by(10.0).within(Some(0.0), Some(crate::curves::MAX_RPM))
        } else {
            Spin::by(1.0).within(Some(0.0), Some(100.0))
        }
    }

    /// The symbol beside each number (`si`).
    pub(crate) fn si(self, words: &dyn Words) -> &'static str {
        if self.output == Output::Rpm {
            words.si_rpm()
        } else {
            words.si_percent()
        }
    }
}

/// A typed number as the configuration stores it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a temperature, a duty or a time, stored as the configuration's f32"
)]
pub(crate) fn f32_of(value: f64) -> f32 {
    value as f32
}

/// The column's facts, handed in by the page.
pub(crate) struct Parameters<'a> {
    pub(crate) curve: &'a CurveDef,
    /// The curves of its profile, for a mix's inputs (`all`).
    pub(crate) all: &'a [&'a CurveDef],
    /// The temperatures a curve may follow (`sources`).
    pub(crate) sensors: &'a [SensorInfo],
    /// Whether a custom sensor exists only in the draft (`unsaved`).
    pub(crate) pending: &'a dyn Fn(&str) -> bool,
    pub(crate) controls: &'a [ControlInfo],
    /// What an output is called on screen.
    pub(crate) control_name: &'a dyn Fn(&ControlInfo) -> String,
    /// A sensor's reading now.
    pub(crate) reading: &'a dyn Fn(&str) -> Option<f64>,
    /// What the frame says of a reading that is not valid.
    pub(crate) quality: &'a dyn Fn(&str) -> Option<ValueQuality>,
    /// The temperatures the service found standing still (ADR-0212).
    pub(crate) frozen: &'a [String],
    /// The device of a sensor, named.
    pub(crate) device: &'a dyn Fn(&str) -> DeviceName,
    pub(crate) shape: &'a Shaping,
    pub(crate) calibrated: bool,
    /// The operating point, in °C and the curve's unit (`now`).
    pub(crate) now: Option<(f64, f64)>,
    pub(crate) standing: &'a [Standing],
    pub(crate) fallbacks: &'a [Fallback],
    /// Each following output's ramps in seconds, rise and fall (ADR-0108).
    pub(crate) ramps: &'a [(Option<f64>, Option<f64>)],
    /// Whether the session may manage, which allowing an output to stand
    /// still takes (ADR-0225).
    pub(crate) manage: bool,
    /// The output being allowed to stand still by the command line run
    /// elevated, while Windows asks, and why the last such change did not
    /// happen, by the output (ADR-0263).
    pub(crate) elevating: Option<&'a str>,
    pub(crate) elevation_refused: Option<(&'a str, crate::bridge::FailureCode)>,
    /// The mixes taking the curve, by identifier and name.
    pub(crate) mixes: &'a [(String, String)],
    /// The fans of the curve and what the selection behind "+" offers.
    pub(crate) fans: &'a super::curve_fans::Fans<'a>,
    /// The curve's sensor worked out in the window, where the service does
    /// not compute it yet, and why (`computed`, ADR-0111).
    pub(crate) computed: Option<(f64, &'a str)>,
    /// The moment, in milliseconds since the epoch, for a reading's mark.
    pub(crate) now_ms: u64,
}

/// A section's band across `column` from `top`, folding the section where
/// it is pressed; says the band and whether the section is open now.
#[expect(
    clippy::too_many_arguments,
    reason = "the band's place, its section, its words and the frame's state"
)]
fn fold(
    ui: &Ui,
    id: Id,
    column: Column,
    top: f32,
    (section, heading): (Section, &str),
    kept: f32,
    folds: &mut Folds,
    palette: &Palette,
    state: &mut State,
) -> (folds::Band, bool) {
    let over = section != Section::Fans;
    let band = folds::band(
        ui,
        id.with(("fold", heading)),
        column,
        top,
        (heading, over),
        folds.open(section),
        kept,
        palette,
        &mut state.focus,
    );
    if band.pressed {
        folds.flip(section);
    }
    (band, folds.open(section))
}

/// Draws the panel in `place` from its top, each section under the band
/// that folds it; says how tall it came out and what it asks.
#[expect(
    clippy::too_many_lines,
    reason = "the panel's sections in the document's order"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    place: Rect,
    given: &Parameters<'_>,
    ctx: &Ctx<'_>,
    state: &mut State,
) -> (f32, Vec<Asked>) {
    let ground = crate::components::panel::ground(ui);
    let column = Column {
        left: place.min.x + 1.0,
        width: place.width() - 2.0,
    };
    let mut asked = Vec::new();
    let curve = given.curve;
    let unit = Unit {
        output: curve.output(),
        calibrated: given.calibrated,
        measured: given.shape.profile.is_some(),
    };
    let mut folds = state.curve_folds;
    let palette = ctx.palette;
    let words = ctx.words;

    // "Lüfter dieser Kurve", its "+" at the band's end while it is open.
    let kept = if given.fans.controllable && folds.open(Section::Fans) {
        super::curve_fans::ADD_ROOM
    } else {
        0.0
    };
    let (band, open) = fold(
        ui,
        id,
        column,
        place.min.y + 1.0,
        (Section::Fans, words.fans_of_curve()),
        kept,
        &mut folds,
        palette,
        state,
    );
    let mut y = band.bottom;
    if open {
        let (bottom, fans) = super::curve_fans::show(
            ui,
            id.with("fans"),
            column,
            (band.rect.min.y, band.rect.max.y),
            given.fans,
            ctx,
            state,
        );
        y = bottom;
        match fans {
            Some(super::curve_fans::Asked::Release(control)) => {
                asked.push(Asked::Release(control));
            }
            Some(super::curve_fans::Asked::Add(controls)) => asked.push(Asked::Assign(controls)),
            None => {}
        }
    } else {
        // Its selection goes with it.
        state.curve_picks.fans = crate::curve_picks::FanSheet::default();
    }

    // The panel of the curve's own kind.
    let kind = crate::curves::math::kind_of(curve);
    let (band, open) = fold(
        ui,
        id,
        column,
        y,
        (Section::Kind, words.curve_kind(kind)),
        0.0,
        &mut folds,
        palette,
        state,
    );
    y = band.bottom;
    if open {
        y = kind_panel(ui, id, column, y, given, unit, ctx, state, &mut asked);
    }

    // The source, for the four kinds that read a sensor.
    if let Some(sensor) = sensor_of(curve) {
        let (band, open) = fold(
            ui,
            id,
            column,
            y,
            (Section::Source, words.source()),
            0.0,
            &mut folds,
            palette,
            state,
        );
        y = band.bottom;
        if open {
            let source = super::curve_sensor::Source {
                sensor_id: sensor,
                sensors: given.sensors,
                pending: given.pending,
                reading: given.reading,
                quality: given.quality,
                frozen: given.frozen,
                device: given.device,
                now_ms: given.now_ms,
                computed: given.computed,
            };
            let (bottom, picked) =
                super::curve_sensor::show(ui, id.with("sensor"), column, y, &source, ctx, state);
            y = bottom;
            if let Some(picked) = picked
                && let Some(next) = with_sensor(curve, &picked)
            {
                asked.push(Asked::Curve(next));
            }
        }
    }

    // The band, for a graph and a linear curve.
    if let CurveDef::Graph { hysteresis, .. } | CurveDef::Linear { hysteresis, .. } = curve {
        let (band, open) = fold(
            ui,
            id,
            column,
            y,
            (Section::Behaviour, words.behaviour()),
            0.0,
            &mut folds,
            palette,
            state,
        );
        y = band.bottom;
        if open {
            let (bottom, changed) = super::curve_hysteresis::show(
                ui,
                id.with("hysteresis"),
                column,
                y,
                *hysteresis,
                ctx,
                state,
            );
            y = bottom;
            if let Some(changed) = changed
                && let Some(next) = with_hysteresis(curve, changed)
            {
                asked.push(Asked::Curve(next));
            }
        }
    }

    let (band, open) = fold(
        ui,
        id,
        column,
        y,
        (Section::Limits, words.limits()),
        0.0,
        &mut folds,
        palette,
        state,
    );
    y = band.bottom;
    if open {
        y = super::curve_limits::show(
            ui,
            id.with("limits"),
            column,
            y,
            &super::curve_limits::Limits {
                shape: given.shape,
                standing: given.standing,
                fallbacks: given.fallbacks,
                ramps: given.ramps,
                manage: given.manage,
                elevating: given.elevating,
                elevation_refused: given.elevation_refused,
            },
            ctx,
            state,
            &mut asked,
        );
    }

    let (band, open) = fold(
        ui,
        id,
        column,
        y,
        (Section::Now, words.right_now_heading()),
        0.0,
        &mut folds,
        palette,
        state,
    );
    y = band.bottom;
    if open {
        let (no_point, point_from) = whys(curve, words);
        y += curve_now::show(
            ui,
            id.with("now"),
            Rect::from_min_size(pos2(column.left, y), vec2(column.width, 0.0)),
            given.now,
            unit.si(words),
            given.computed.map(|(_, note)| note),
            point_from,
            no_point,
            palette,
            words,
            state,
        );
    }
    state.curve_folds = folds;

    if !given.mixes.is_empty() {
        y = mixed(
            ui,
            id.with("mixed"),
            column,
            y,
            given.mixes,
            ctx,
            state,
            &mut asked,
        );
    }

    let height = y + 1.0 - place.min.y;
    crate::components::panel::frame(
        ui,
        ground,
        Rect::from_min_size(place.min, vec2(place.width(), height)),
        palette,
    );
    (height, asked)
}

/// The panel of the curve's own kind under its band, from `top`; says
/// where it ends.
#[expect(
    clippy::too_many_arguments,
    reason = "the panel's place, the curve's facts and the frame's state"
)]
fn kind_panel(
    ui: &Ui,
    id: Id,
    column: Column,
    y: f32,
    given: &Parameters<'_>,
    unit: Unit,
    ctx: &Ctx<'_>,
    state: &mut State,
    asked: &mut Vec<Asked>,
) -> f32 {
    let curve = given.curve;
    match curve {
        CurveDef::Graph { .. } => {
            unit_field(ui, id.with("unit"), column, y, unit, ctx, state, asked)
        }
        CurveDef::Flat { .. } => super::curve_flat::show(
            ui,
            id.with("flat"),
            column,
            y,
            curve,
            unit,
            ctx,
            state,
            asked,
        ),
        CurveDef::Linear { .. } => super::curve_linear::show(
            ui,
            id.with("linear"),
            column,
            y,
            curve,
            unit,
            ctx,
            state,
            asked,
        ),
        CurveDef::Trigger { .. } => super::curve_trigger::show(
            ui,
            id.with("trigger"),
            column,
            y,
            curve,
            unit,
            ctx,
            state,
            asked,
        ),
        CurveDef::Auto { .. } => super::curve_auto::show(
            ui,
            id.with("auto"),
            column,
            y,
            curve,
            unit,
            ctx,
            state,
            asked,
        ),
        CurveDef::Mix { .. } => super::curve_mix::show(
            ui,
            id.with("mix"),
            column,
            y,
            curve,
            given.all,
            ctx,
            state,
            asked,
        ),
        CurveDef::Sync { .. } => super::curve_sync::show(
            ui,
            id.with("sync"),
            column,
            y,
            curve,
            given.controls,
            given.control_name,
            ctx,
            state,
            asked,
        ),
    }
}

/// The sensor of a curve that reads one: a graph, a linear
/// curve, a trigger and an auto curve.
pub(crate) fn sensor_of(curve: &CurveDef) -> Option<&str> {
    match curve {
        CurveDef::Graph { sensor, .. }
        | CurveDef::Linear { sensor, .. }
        | CurveDef::Trigger { sensor, .. }
        | CurveDef::Auto { sensor, .. } => Some(sensor),
        _ => None,
    }
}

/// The curve with another sensor; nothing for a kind that
/// reads none.
pub(crate) fn with_sensor(curve: &CurveDef, next: &str) -> Option<CurveDef> {
    let mut changed = curve.clone();
    match &mut changed {
        CurveDef::Graph { sensor, .. }
        | CurveDef::Linear { sensor, .. }
        | CurveDef::Trigger { sensor, .. }
        | CurveDef::Auto { sensor, .. } => next.clone_into(sensor),
        _ => return None,
    }
    Some(changed)
}

/// The curve with its band changed; nothing for a kind
/// that has none.
pub(crate) fn with_hysteresis(
    curve: &CurveDef,
    next: hwcockpit_config::Hysteresis,
) -> Option<CurveDef> {
    let mut changed = curve.clone();
    match &mut changed {
        CurveDef::Graph { hysteresis, .. } | CurveDef::Linear { hysteresis, .. } => {
            *hysteresis = next;
        }
        _ => return None,
    }
    Some(changed)
}

/// Why there is no operating point, in the words that fit the curve,
/// and where one came from where that is worth saying.
fn whys<'a>(curve: &CurveDef, words: &'a dyn Words) -> (&'a str, Option<&'a str>) {
    match curve {
        CurveDef::Trigger { .. } | CurveDef::Auto { .. } => (
            words.no_operating_point_control(),
            Some(words.point_from_control()),
        ),
        CurveDef::Sync { .. } | CurveDef::Mix { .. } => (words.no_operating_point_kind(), None),
        _ => (words.no_operating_point(), None),
    }
}

/// The unit switch: its name and the two buttons at the
/// line's end, the one in force pressed, the switch to revolutions locked
/// without a measurement - and under them why, or that nothing can be
/// worked out from the speeds. A field, the first under its section's band;
/// says where it ends.
#[expect(
    clippy::too_many_arguments,
    reason = "the field's place, the unit and the frame's state"
)]
pub(crate) fn unit_field(
    ui: &Ui,
    id: Id,
    column: Column,
    top: f32,
    unit: Unit,
    ctx: &Ctx<'_>,
    state: &mut State,
    asked: &mut Vec<Asked>,
) -> f32 {
    let words = ctx.words;
    let palette = ctx.palette;
    let line = column.field(ui, top, false, palette);
    let left = column.inner_left();
    let right = left + column.inner_width();
    form::name(ui, words.unit_heading(), left, line + 1.85, palette);
    let painter = ui.painter();
    let percent = Minor::new(painter, words.si_percent(), palette)
        .pressed(unit.output == Output::Percent)
        .says(words.percent_mode());
    let rpm = Minor::new(painter, words.si_rpm(), palette)
        .pressed(unit.output == Output::Rpm)
        .says(words.rpm_mode());
    let rpm_x = right - rpm.width();
    let percent_x = rpm_x - crate::look::SPACE[2] - percent.width();
    if percent.show(
        ui,
        id.with("percent"),
        pos2(percent_x, line),
        true,
        palette,
        state,
    ) && unit.output != Output::Percent
    {
        asked.push(Asked::Unit(Output::Percent));
    }
    if rpm.show(
        ui,
        id.with("rpm"),
        pos2(rpm_x, line),
        unit.calibrated,
        palette,
        state,
    ) && unit.output != Output::Rpm
    {
        asked.push(Asked::Unit(Output::Rpm));
    }
    let mut y = line + CONTROL_LINE;
    let said = if !unit.calibrated {
        Some((words.not_calibrated(), palette.warn))
    } else if unit.output == Output::Rpm && !unit.measured {
        Some((words.no_conversion(), palette.ink_faint))
    } else {
        None
    };
    if let Some((said, colour)) = said {
        y += HINT_GAP;
        y += form::hint(ui, said, left, column.inner_width(), y, colour);
    }
    y + form::FIELD_Y
}

/// The one line under a curve's settings that names the mixes taking it:
/// a line of `line` over it, padded 8 px above and below and 12 px beside,
/// "Kombiniert in" in the small faint type and each
/// mix a link to it, a comma between them, the line wrapping where they do
/// not fit. Says where it ends.
#[expect(
    clippy::too_many_arguments,
    reason = "the line's place, its mixes and the frame's state"
)]
fn mixed(
    ui: &Ui,
    id: Id,
    column: Column,
    top: f32,
    mixes: &[(String, String)],
    ctx: &Ctx<'_>,
    state: &mut State,
    asked: &mut Vec<Asked>,
) -> f32 {
    let palette = ctx.palette;
    form::rule(ui, column.left, column.width, top, palette.line);
    let left = column.inner_left();
    let right = left + column.inner_width();
    let line = form::hint_line();
    let (gap_y, gap_x) = (crate::look::SPACE[0], crate::look::SPACE[1]);
    let mut y = top + 1.0 + form::FIELD_Y;
    let painter = ui.painter();
    let lead = Text::new(
        painter,
        ctx.words.mixed_into(),
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    lead.paint_in_line(painter, pos2(left, y), line);
    let mut x = left + lead.width() + gap_x;
    let comma = Text::new(
        painter,
        ",",
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    for (index, (mix, name)) in mixes.iter().enumerate() {
        if index > 0 {
            comma.paint_in_line(painter, pos2(x, y), line);
            x += comma.width() + gap_x;
        }
        let wide = Text::new(painter, name, Face::Body, size::SMALL, 0.0, palette.accent).width();
        if x + wide > right + 0.01 && x > left {
            x = left;
            y += line + gap_y;
        }
        let (rect, followed) = form::link(ui, id.with(index), name, x, y, palette, state);
        if followed {
            asked.push(Asked::Choose(mix.clone()));
        }
        x = rect.max.x + gap_x;
    }
    y + line + form::FIELD_Y
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(json: serde_json::Value) -> CurveDef {
        serde_json::from_value(json).expect("a curve")
    }

    /// The sensor and the band are rebuilt in the kind they belong to, and
    /// nothing comes of either for a kind without them.
    #[test]
    fn a_sensor_and_a_band_are_changed_in_the_kind_that_has_them() {
        let trigger = curve(serde_json::json!({
            "type": "trigger", "id": "t", "name": "T", "profile": "p",
            "sensor": "a", "idle_celsius": 40, "load_celsius": 60,
            "idle_percent": 30, "load_percent": 80, "hold_s": 10
        }));
        let moved = with_sensor(&trigger, "b").expect("changed");
        assert_eq!(sensor_of(&moved), Some("b"));
        assert_eq!(
            with_hysteresis(&trigger, hwcockpit_config::Hysteresis::default()),
            None
        );
        let mix = curve(serde_json::json!({
            "type": "mix", "id": "m", "name": "M", "profile": "p",
            "operation": "max", "curves": []
        }));
        assert_eq!(sensor_of(&mix), None);
        assert_eq!(with_sensor(&mix, "b"), None);
    }

    /// The absence of a point is said in the
    /// words of the kind, and a point read off the output says so.
    #[test]
    fn the_absence_of_a_point_is_said_by_kind() {
        let speech = crate::words::Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let words: &dyn Words = &*speech;
        let mix = curve(serde_json::json!({
            "type": "mix", "id": "m", "name": "M", "profile": "p",
            "operation": "max", "curves": []
        }));
        assert_eq!(whys(&mix, words), (words.no_operating_point_kind(), None));
        let flat = curve(serde_json::json!({
            "type": "flat", "id": "f", "name": "F", "profile": "p", "percent": 40
        }));
        assert_eq!(whys(&flat, words), (words.no_operating_point(), None));
    }
}

/// A panel of the column drawn alone (`showing`), for the tests of its
/// module: frame by frame on egui's own
/// input, with the window's keyboard round it (`Focus::begin` and `end`)
/// and a screen reader asking. What the panel asks is kept; the panel is drawn by the test's own
/// closure, so it stays as it was handed - a view onto a curve that does
/// not change unless the test changes it.
#[cfg(test)]
pub(crate) mod mounted {
    use egui::epaint::ClippedShape;
    use egui::{Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput};
    use egui_kittest::kittest::{AccessKitNode, Queryable, State as Tree};
    use egui_kittest::{EventQueue, Node};

    use super::*;
    use crate::preferences::Preferences;
    use crate::shell::State;
    use crate::words::Speech;

    /// The column a panel is drawn in: 300 px from 20, as the right column
    /// was wide before ADR-0275.
    pub(crate) const COLUMN: Column = Column {
        left: 20.0,
        width: 300.0,
    };

    /// A control as a screen reader is told it.
    #[derive(Debug, Clone)]
    pub(crate) struct Said {
        pub(crate) role: egui::Role,
        pub(crate) name: String,
        pub(crate) value: Option<String>,
        pub(crate) disabled: bool,
        /// A spin button's or a slider's bounds (`min`, `max`).
        pub(crate) min: Option<f64>,
        pub(crate) max: Option<f64>,
        pub(crate) rect: Rect,
    }

    /// What a panel is drawn by in a frame: the panel's call, which keeps
    /// what it asks in the list it is handed.
    pub(crate) type Draw<'a, T> = dyn FnMut(&Ui, &Ctx<'_>, &mut State, &mut Vec<T>) + 'a;

    /// A panel mounted, and what draws it from frame to frame.
    pub(crate) type Mounted<T> = (Panel<T>, Box<Draw<'static, T>>);

    /// The panel, and what it asked.
    pub(crate) struct Panel<T> {
        ctx: Context,
        pub(crate) state: State,
        speech: Speech,
        time: f64,
        queue: EventQueue,
        tree: Option<Tree>,
        shapes: Vec<ClippedShape>,
        pub(crate) asked: Vec<T>,
    }

    fn key_event(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn button(at: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    impl<T> Panel<T> {
        /// The panel in the words of `locale`, drawn twice: the second pass
        /// tells a screen reader what the first laid out.
        pub(crate) fn open(locale: Locale, draw: &mut Draw<'_, T>) -> Self {
            let ctx = crate::charts::testing::context();
            ctx.enable_accesskit();
            let speech = Speech::new(locale);
            let mut state = State::from_preferences(&Preferences::default());
            state.speech = speech;
            let mut panel = Self {
                ctx,
                state,
                speech,
                time: 0.0,
                queue: EventQueue::default(),
                tree: None,
                shapes: Vec::new(),
                asked: Vec::new(),
            };
            panel.frame(Vec::new(), draw);
            panel.frame(Vec::new(), draw);
            panel
        }

        /// The words the panel is drawn in.
        pub(crate) fn speech(&self) -> Speech {
            self.speech
        }

        /// One frame with these events.
        pub(crate) fn frame(&mut self, events: Vec<Event>, draw: &mut Draw<'_, T>) {
            self.time += 0.05;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let speech = self.speech;
            let (state, asked) = (&mut self.state, &mut self.asked);
            let mut output = self.ctx.run_ui(input, |ui| {
                crate::shell::access::begin(ui.ctx());
                state.focus.begin(ui);
                state.tips.begin();
                let ctx = Ctx {
                    palette: &crate::look::DARK,
                    words: &*speech,
                    locale: *speech.locale(),
                };
                draw(ui, &ctx, state, asked);
                state.tips.end(ui);
                state.focus.end(ui, &crate::look::DARK);
                crate::shell::access::finish(ui.ctx());
            });
            output.textures_delta.clear();
            if let Some(update) = output.platform_output.accesskit_update.take() {
                match &mut self.tree {
                    Some(tree) => tree.update(update),
                    None => self.tree = Some(Tree::new(update)),
                }
            }
            self.shapes = output.shapes;
        }

        /// The events a node queued, a frame each, and one frame more.
        fn step(&mut self, draw: &mut Draw<'_, T>) {
            let events = std::mem::take(&mut *self.queue.lock());
            for event in events {
                self.frame(vec![event], draw);
            }
            self.frame(Vec::new(), draw);
        }

        /// Every node a screen reader is told of, depth first.
        pub(crate) fn every(&self) -> Vec<Said> {
            fn walk(node: &AccessKitNode<'_>, into: &mut Vec<Said>) {
                for child in node.children() {
                    #[expect(
                        clippy::cast_possible_truncation,
                        reason = "a window's coordinates fit an f32"
                    )]
                    let rect = child.bounding_box().map_or(Rect::NOTHING, |bounds| {
                        Rect::from_min_max(
                            pos2(bounds.x0 as f32, bounds.y0 as f32),
                            pos2(bounds.x1 as f32, bounds.y1 as f32),
                        )
                    });
                    into.push(Said {
                        role: child.role(),
                        name: child.label().unwrap_or_default(),
                        value: child.value(),
                        disabled: child.is_disabled(),
                        min: child.min_numeric_value(),
                        max: child.max_numeric_value(),
                        rect,
                    });
                    walk(&child, into);
                }
            }
            let mut all = Vec::new();
            if let Some(tree) = &self.tree {
                walk(&tree.root(), &mut all);
            }
            all
        }

        /// The control a screen reader is told of by this name, if there
        /// is one.
        pub(crate) fn try_control(&self, name: &str) -> Option<Said> {
            self.every().into_iter().find(|said| said.name == name)
        }

        /// The same, and a failure that prints what is read where there is
        /// none.
        pub(crate) fn control(&self, name: &str) -> Said {
            self.try_control(name)
                .unwrap_or_else(|| panic!("no {name:?} in {:#?}", self.every()))
        }

        /// What a field shows.
        pub(crate) fn value(&self, name: &str) -> String {
            self.control(name).value.unwrap_or_default()
        }

        /// Every text the last frame painted.
        pub(crate) fn texts(&self) -> Vec<String> {
            crate::charts::testing::texts(&self.shapes)
                .into_iter()
                .map(|(text, _)| text)
                .collect()
        }

        /// The control of this name given the keyboard, as a script
        /// focuses it.
        pub(crate) fn focus(&mut self, name: &str, draw: &mut Draw<'_, T>) {
            let named = name.to_owned();
            // The control, not the text of its label.
            self.get_by(move |node| {
                node.role() != egui::Role::Label && node.label().as_deref() == Some(named.as_str())
            })
            .focus();
            self.step(draw);
        }

        /// The keyboard taken off whatever has it, as a script blurs it.
        pub(crate) fn blur(&mut self, draw: &mut Draw<'_, T>) {
            self.ctx.memory_mut(|memory| {
                if let Some(focused) = memory.focused() {
                    memory.surrender_focus(focused);
                }
            });
            self.frame(Vec::new(), draw);
            self.frame(Vec::new(), draw);
        }

        /// A field given the keyboard and left without a key.
        pub(crate) fn look_at(&mut self, name: &str, draw: &mut Draw<'_, T>) {
            self.focus(name, draw);
            self.blur(draw);
        }

        /// A field's text typed over with `text` and taken with Enter
        /// (`commit`).
        pub(crate) fn commit(&mut self, name: &str, text: &str, draw: &mut Draw<'_, T>) {
            self.focus(name, draw);
            self.frame(vec![key_event(Key::A, Modifiers::COMMAND)], draw);
            self.frame(vec![Event::Text(text.to_owned())], draw);
            self.frame(vec![key_event(Key::Enter, Modifiers::NONE)], draw);
            self.frame(Vec::new(), draw);
        }

        /// A press in the middle of the control of this name.
        pub(crate) fn press(&mut self, name: &str, draw: &mut Draw<'_, T>) {
            let at = self.control(name).rect.center();
            self.press_at(at, draw);
        }

        /// A press at a point: moved there, pressed, let go of, a frame
        /// each, and a frame for what it changed.
        pub(crate) fn press_at(&mut self, at: Pos2, draw: &mut Draw<'_, T>) {
            self.frame(vec![Event::PointerMoved(at)], draw);
            self.frame(vec![button(at, true)], draw);
            self.frame(vec![button(at, false)], draw);
            self.frame(Vec::new(), draw);
        }
    }

    impl<'tree, 'node, T> Queryable<'tree, 'node, Node<'tree>> for Panel<T>
    where
        'node: 'tree,
    {
        fn queryable_node(&'node self) -> Node<'tree> {
            let tree = self
                .tree
                .as_ref()
                .unwrap_or_else(|| panic!("a tree, with a screen reader asking"));
            Node::new(tree.root(), &self.queue, 1.0)
        }
    }
}
