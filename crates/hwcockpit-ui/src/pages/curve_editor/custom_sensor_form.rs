// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One custom sensor on the workbench (ADR-0022).
//!
//! **Two columns**, the way a curve has its shape and its parameters: on the
//! left what the sensor is made of - its name, its inputs, and the one
//! number its kind has - in a panel headed by its kind; on the right what it
//! is doing now, its identifier, and what reads it, with the way to delete
//! it while nothing does. The columns are the widths the editor gives its
//! middle and right ones (the rest, and 220 to 300 px), one under
//! the other below 1100 px of window. The kind itself is switched in the bar
//! above (`sensor_head.rs`), as a curve's is.
//!
//! **The labels of the left panel** stand in a column of their own beside
//! the fields where the panel is wider than 34 times the body's size, and
//! over each field where it is not - which is the panel at 1240 px of
//! window.
//!
//! **Every change leaves as a whole sensor** ([`Asked::Change`]), the one
//! that came in never touched; a name is written on every key, as one step
//! back that leaving the field closes ([`Asked::Settled`]). The limits the
//! service checks are held to here (`crate::custom`): a window brought to the
//! nearest one it takes, a shift likewise, a factor of nought or below
//! refused. What the service refused stands at the field it is about, in its
//! colour; what has no field on screen - a loop, said of the sensor as a
//! whole - at the top.
//!
//! **What may be taken in** is the hardware's temperatures and every custom
//! sensor of the draft except this one and those computed from it, which
//! would be a loop (ADR-0022); that something was left out is said. An
//! input no choice holds is kept as a choice of its own, its name or the end
//! of its identifier.
//!
//! What the service refused is said in the window's language
//! (`issue_said`, through `Curves::issues_by_sensor`). The mark beside a
//! full mix opens its sheet (`explain.rs`).
//!
//! To a screen reader (`shell/access.rs`) a refusal is an alert as it
//! appears, the arrows named with the input they move, and a refused field
//! invalid and pointing at its refusals - a name that is missing at the
//! sentence that says so (`flagged`); a field nothing was said about
//! is left alone.

use egui::{CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use hwcockpit_config::{CustomSensor, MixOperation, SensorOffset};
use hwcockpit_ipc::SensorInfo;

use super::form::{self, HINT_GAP};
use super::parameters::Ctx;
use crate::components::clipped::Clipped;
use crate::components::minor::Minor;
use crate::components::number_field;
use crate::components::select::{self, Select};
use crate::components::tag::Tag;
use crate::components::{explain, panel, text_field};
use crate::custom::{
    MAX_SENSOR_INPUTS, MAX_SENSOR_NAME, MIN_SENSOR_INPUTS, SensorIssue, bounded_offset,
    bounded_window, closes_loop, kind_of,
};
use crate::look::{self, Palette, mix_srgb, size};
use crate::pages::overview::figures::short;
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height, wrapped};

/// The right column's width: 220 px at least, 300 px at most.
const ASIDE: f32 = 300.0;

/// Where the labels go over their fields: a panel of 34 times the body's
/// size and less.
const STACKED_UP_TO: f32 = 34.0 * 14.0;

/// The labels' column and the fields' width beside it, 9.5 and at most 26
/// times the body's size.
const LABELS: f32 = 9.5 * 14.0;
const FIELDS: f32 = 26.0 * 14.0;

/// The heights as measured: a text field and a number field (padded 2 px
/// and 6 px), a list of choices, a line of a minor button.
const TEXT_FIELD: f32 = 23.39;
const SELECT: f32 = 24.0;
const NUMBER_WIDTH: f32 = 76.0;
const MINOR_LINE: f32 = 24.0;

/// The value now: the mono face at 20 px on its line of 29.
const NOW_SIZE: f32 = 20.0;

/// The five ways a mix combines its inputs, as a mix curve has them.
const OPERATIONS: [(MixOperation, &str); 5] = [
    (MixOperation::Max, "max"),
    (MixOperation::Min, "min"),
    (MixOperation::Average, "average"),
    (MixOperation::Sum, "sum"),
    (MixOperation::Subtract, "subtract"),
];

/// What the workbench is handed.
pub(crate) struct Form<'a> {
    pub(crate) sensor: &'a CustomSensor,
    /// Every custom sensor of the draft, this one included.
    pub(crate) all: &'a [CustomSensor],
    /// The temperatures of the hardware, from the layout.
    pub(crate) hardware: &'a [SensorInfo],
    /// A sensor's current value.
    pub(crate) reading: &'a dyn Fn(&str) -> Option<f64>,
    /// Whether this sensor exists only in the draft.
    pub(crate) pending: bool,
    /// Whether it differs from the stored one it has a value for.
    pub(crate) changed: bool,
    /// The same question, about any custom sensor.
    pub(crate) is_pending: &'a dyn Fn(&str) -> bool,
    /// What reads this sensor, by a key and the words of its tag.
    pub(crate) users: &'a [(String, String)],
    /// What the service said about this sensor when it last refused.
    pub(crate) issues: &'a [SensorIssue],
}

/// What the workbench asks of the page.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Asked {
    /// The sensor, changed and whole; `true` while a name is being typed.
    Change(CustomSensor, bool),
    /// A run of continuing changes is over.
    Settled,
    /// The sensor taken out.
    Remove,
}

/// One sensor that may be taken in, and what it reads now (`Choice`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Choice {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) value: Option<f64>,
    pub(crate) pending: bool,
}

/// What this sensor may read, in two groups, and whether a custom sensor was
/// left out because it would close a loop (`offered`).
pub(crate) struct Offered {
    pub(crate) hardware: Vec<Choice>,
    pub(crate) custom: Vec<Choice>,
    pub(crate) left_out: bool,
}

/// What this sensor may read (`offered`).
pub(crate) fn offered(form: &Form<'_>) -> Offered {
    let own = form.sensor.id();
    let numeric = |id: &str| (form.reading)(id).filter(|value| value.is_finite());
    let others: Vec<&CustomSensor> = form
        .all
        .iter()
        .filter(|each| !closes_loop(form.all, own, each.id()))
        .collect();
    Offered {
        hardware: form
            .hardware
            .iter()
            .map(|each| Choice {
                id: each.id.clone(),
                name: each.name.clone(),
                value: numeric(&each.id),
                pending: false,
            })
            .collect(),
        custom: others
            .iter()
            .map(|each| Choice {
                id: each.id().to_owned(),
                name: if each.name().is_empty() {
                    each.id().to_owned()
                } else {
                    each.name().to_owned()
                },
                value: numeric(each.id()),
                pending: (form.is_pending)(each.id()),
            })
            .collect(),
        // Itself does not count: nobody expects a sensor to read itself.
        left_out: form.all.len().saturating_sub(1) > others.len(),
    }
}

/// An option's words: the name, what it reads now, and whether it is saved
/// (`label`).
fn label(choice: &Choice, ctx: &Ctx<'_>) -> String {
    let named = choice.value.map_or_else(
        || choice.name.clone(),
        |value| ctx.words.with_reading(&choice.name, value),
    );
    if choice.pending {
        format!("{named} ({})", ctx.words.pending())
    } else {
        named
    }
}

/// What an input is called: a custom sensor's name or
/// identifier, the hardware's name, the end of its identifier.
fn name_of(id: &str, form: &Form<'_>) -> String {
    if let Some(custom) = form.all.iter().find(|each| each.id() == id) {
        return if custom.name().is_empty() {
            custom.id().to_owned()
        } else {
            custom.name().to_owned()
        };
    }
    form.hardware
        .iter()
        .find(|each| each.id == id)
        .map_or_else(|| short(id), |each| each.name.clone())
}

/// An input as a row of a mix shows it.
fn input_label(id: &str, form: &Form<'_>, ctx: &Ctx<'_>) -> String {
    match (form.reading)(id).filter(|value| value.is_finite()) {
        Some(value) => ctx.words.with_reading(&name_of(id, form), value),
        None => name_of(id, form),
    }
}

/// Whether an issue has a field on screen to stand at (`placed`); one that
/// has none stands at the top.
pub(crate) fn placed(at: &str, sensor: &CustomSensor) -> bool {
    if at == "name" || at == "id" {
        return true;
    }
    match sensor {
        CustomSensor::TimeAverage { .. } => at == "sensor" || at == "window_s",
        CustomSensor::Mix { sensors, .. } => {
            let row = at
                .strip_prefix("sensors[")
                .and_then(|rest| rest.strip_suffix(']'))
                .and_then(|index| index.parse::<usize>().ok());
            at == "sensors" || at == "operation" || row.is_some_and(|row| row < sensors.len())
        }
        CustomSensor::Offset { .. } => {
            at == "sensor" || at == "offset" || at.starts_with("offset.")
        }
    }
}

/// The issues at one field (`said`).
fn said<'a>(issues: &'a [SensorIssue], at: &str) -> Vec<&'a SensorIssue> {
    issues.iter().filter(|each| each.at == at).collect()
}

/// A mix taking in one more input, as its button does: a choice
/// no longer on offer, or a full mix, takes nothing.
pub(crate) fn with_input(form: &Form<'_>, taking: &str) -> Option<CustomSensor> {
    let CustomSensor::Mix { sensors, .. } = form.sensor else {
        return None;
    };
    if taking.is_empty() || sensors.len() >= MAX_SENSOR_INPUTS {
        return None;
    }
    let offered = offered(form);
    let free = |choice: &&Choice| !sensors.contains(&choice.id);
    if !offered
        .hardware
        .iter()
        .chain(&offered.custom)
        .filter(free)
        .any(|choice| choice.id == taking)
    {
        return None;
    }
    let mut next = form.sensor.clone();
    if let CustomSensor::Mix { sensors, .. } = &mut next {
        sensors.push(taking.to_owned());
    }
    Some(next)
}

/// The sensor with its inputs changed: one taken out, or swapped with its
/// neighbour, a place at a time, because for a difference the order is the
/// result.
fn with_inputs(
    sensor: &CustomSensor,
    change: impl FnOnce(&mut Vec<String>) -> bool,
) -> Option<CustomSensor> {
    let mut next = sensor.clone();
    let CustomSensor::Mix { sensors, .. } = &mut next else {
        return None;
    };
    change(sensors).then_some(next)
}

/// The sensor with another one input.
fn with_sensor(sensor: &CustomSensor, input: &str) -> Option<CustomSensor> {
    let mut next = sensor.clone();
    match &mut next {
        CustomSensor::TimeAverage { sensor, .. } | CustomSensor::Offset { sensor, .. } => {
            input.clone_into(sensor);
        }
        CustomSensor::Mix { .. } => return None,
    }
    Some(next)
}

/// The sensor with a new name (`rename`).
fn with_name(sensor: &CustomSensor, to: &str) -> CustomSensor {
    let mut next = sensor.clone();
    match &mut next {
        CustomSensor::TimeAverage { name, .. }
        | CustomSensor::Mix { name, .. }
        | CustomSensor::Offset { name, .. } => to.clone_into(name),
    }
    next
}

/// An offset typed into its field, as the sensor stores it:
/// degrees in the unit chosen stored in kelvin by the factor alone, a factor
/// as it is; nothing for one the service could never take.
pub(crate) fn shift_typed(
    offset: SensorOffset,
    typed: f64,
    locale: &crate::words::locale::Locale,
) -> Option<SensorOffset> {
    let next = match offset {
        SensorOffset::Absolute { .. } => SensorOffset::Absolute {
            celsius: crate::custom::stored(locale.from_shown_delta(typed)),
        },
        SensorOffset::Proportional { .. } => SensorOffset::Proportional {
            factor: crate::custom::stored(typed),
        },
    };
    bounded_offset(next)
}

/// The left panel's lines: its labels in a column of their own, or over
/// their fields.
#[derive(Clone, Copy)]
struct Lines {
    left: f32,
    width: f32,
    /// The labels' column and the fields' width beside it; none where the
    /// labels stand over the fields.
    beside: Option<(f32, f32)>,
}

impl Lines {
    /// A line of `label` and a control `height` tall from `top`; says where
    /// the control goes, how wide it may be, and where the line ends.
    fn line(
        self,
        ui: &Ui,
        label: &str,
        top: f32,
        height: f32,
        palette: &Palette,
    ) -> (f32, f32, f32, f32) {
        let body = form::body_line();
        match self.beside {
            None => {
                form::name(ui, label, self.left, top, palette);
                let control = top + body + look::SPACE[1];
                (self.left, control, self.width, control + height)
            }
            Some((labels, fields)) => {
                let tall = height.max(body);
                form::name(ui, label, self.left, top + (tall - body) / 2.0, palette);
                let x = self.left + labels + look::SPACE[4];
                (x, top + (tall - height) / 2.0, fields, top + tall)
            }
        }
    }

    /// Where what is said under a field begins, and how wide it runs: from
    /// the field to the panel's edge.
    fn under(self) -> (f32, f32) {
        match self.beside {
            None => (self.left, self.width),
            Some((labels, _)) => {
                let indent = labels + look::SPACE[4];
                (self.left + indent, self.width - indent)
            }
        }
    }
}

/// Draws the workbench across `place` from its top; says how tall it came
/// out and what was asked. `one_column` is the window under 1100 px.
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    place: Rect,
    form: &Form<'_>,
    one_column: bool,
    ctx: &Ctx<'_>,
    state: &mut State,
) -> (f32, Vec<Asked>) {
    let mut asked = Vec::new();
    let (definition, aside) = if one_column {
        (place, place)
    } else {
        let left = place.width() - ASIDE - look::GAP;
        (
            Rect::from_min_size(place.min, vec2(left, 0.0)),
            Rect::from_min_size(pos2(place.max.x - ASIDE, place.min.y), vec2(ASIDE, 0.0)),
        )
    };
    let left_height = definition_panel(
        ui,
        id.with("definition"),
        definition,
        form,
        ctx,
        state,
        &mut asked,
    );
    let aside_place = if one_column {
        Rect::from_min_size(
            pos2(place.min.x, place.min.y + left_height + look::GAP),
            vec2(place.width(), 0.0),
        )
    } else {
        aside
    };
    let right_height = aside_panel(
        ui,
        id.with("aside"),
        aside_place,
        form,
        ctx,
        state,
        &mut asked,
    );
    let height = if one_column {
        left_height + look::GAP + right_height
    } else {
        left_height.max(right_height)
    };
    (height, asked)
}

/// What a field points at (`flagged`): the notes that make it invalid, then
/// its refusals, each in the window's words; invalid where there is any.
fn flagged(ui: &Ui, id: Id, issues: &[&SensorIssue], notes: &[&str], ctx: &Ctx<'_>) {
    let said: Vec<String> = notes
        .iter()
        .map(|note| (*note).to_owned())
        .chain(
            issues
                .iter()
                .map(|issue| ctx.words.refused_here(&issue.message)),
        )
        .collect();
    crate::shell::access::pointed(ui, id, !said.is_empty(), &said);
}

/// The refusals at one field, each a sentence in the colour of a refusal
/// under it; says where they end.
fn refusals(
    ui: &Ui,
    issues: &[&SensorIssue],
    left: f32,
    width: f32,
    top: f32,
    ctx: &Ctx<'_>,
) -> f32 {
    let mut y = top;
    for issue in issues {
        y += HINT_GAP;
        let tall = form::hint(
            ui,
            &ctx.words.refused_here(&issue.message),
            left,
            width,
            y,
            ctx.palette.bad,
        );
        // The refusal is an alert.
        crate::shell::access::live(
            ui,
            Rect::from_min_size(pos2(left, y), vec2(width, tall)),
            crate::shell::access::Tone::Alert,
        );
        y += tall;
    }
    y
}

/// The left panel, headed by the sensor's kind; says
/// how tall it is.
#[expect(
    clippy::too_many_lines,
    reason = "the panel's fields in the document's order"
)]
fn definition_panel(
    ui: &Ui,
    id: Id,
    place: Rect,
    form: &Form<'_>,
    ctx: &Ctx<'_>,
    state: &mut State,
    asked: &mut Vec<Asked>,
) -> f32 {
    let palette = ctx.palette;
    let words = ctx.words;
    let sensor = form.sensor;
    let ground = panel::ground(ui);
    let column = form::Column {
        left: place.min.x + 1.0,
        width: place.width() - 2.0,
    };
    let lines = Lines {
        left: column.inner_left(),
        width: column.inner_width(),
        beside: (place.width() > STACKED_UP_TO).then(|| {
            (
                LABELS,
                FIELDS.min(column.inner_width() - LABELS - look::SPACE[4]),
            )
        }),
    };
    let (under_left, under_width) = lines.under();
    let mut y = column.band(
        ui,
        place.min.y + 1.0,
        words.custom_type(kind_of(sensor)),
        false,
        palette,
    );
    let mut follows = false;
    let mut field = |ui: &Ui, y: f32| {
        let top = column.field(ui, y, follows, palette);
        follows = true;
        top
    };

    // What has no field on screen to stand at.
    let general: Vec<&SensorIssue> = form
        .issues
        .iter()
        .filter(|each| !placed(&each.at, sensor))
        .collect();
    if !general.is_empty() {
        let top = field(ui, y);
        y = refusals(ui, &general, under_left, under_width, top, ctx) + form::FIELD_Y;
    }

    // The name, written on every key.
    let top = field(ui, y);
    let (x, control, width, mut bottom) =
        lines.line(ui, words.name_label(), top, TEXT_FIELD, palette);
    let mut name = sensor.name().to_owned();
    let typed = text_field::show(
        ui,
        id.with("name"),
        Rect::from_min_size(pos2(x, control), vec2(width, TEXT_FIELD)),
        &mut name,
        MAX_SENSOR_NAME,
        None,
        palette,
        &mut state.focus,
    );
    if typed.changed {
        asked.push(Asked::Change(with_name(sensor, &name), true));
    }
    if typed.done {
        asked.push(Asked::Settled);
    }
    if sensor.name().is_empty() {
        bottom += HINT_GAP;
        bottom += form::hint(
            ui,
            words.name_needed(),
            under_left,
            under_width,
            bottom,
            palette.warn,
        );
    }
    let needed: &[&str] = if sensor.name().is_empty() {
        &[words.name_needed()]
    } else {
        &[]
    };
    flagged(ui, id.with("name"), &said(form.issues, "name"), needed, ctx);
    bottom = refusals(
        ui,
        &said(form.issues, "name"),
        under_left,
        under_width,
        bottom,
        ctx,
    );
    y = bottom + form::FIELD_Y;

    let offered = offered(form);
    // The one input of an average or an offset.
    if let CustomSensor::TimeAverage { sensor: input, .. }
    | CustomSensor::Offset { sensor: input, .. } = sensor
    {
        let top = field(ui, y);
        let (x, control, width, mut bottom) =
            lines.line(ui, words.sensor_label(), top, SELECT, palette);
        let stray = (!offered
            .hardware
            .iter()
            .chain(&offered.custom)
            .any(|each| each.id == *input))
        .then(|| input.clone());
        let mut values: Vec<String> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        if let Some(stray) = &stray {
            values.push(stray.clone());
            names.push(if stray.is_empty() {
                "–".to_owned()
            } else {
                name_of(stray, form)
            });
        }
        let mut groups: Vec<(usize, &str)> = Vec::new();
        if !offered.hardware.is_empty() {
            groups.push((values.len(), words.sensors_hardware()));
        }
        for choice in &offered.hardware {
            values.push(choice.id.clone());
            names.push(label(choice, ctx));
        }
        if !offered.custom.is_empty() {
            groups.push((values.len(), words.custom_sensors()));
        }
        for choice in &offered.custom {
            values.push(choice.id.clone());
            names.push(label(choice, ctx));
        }
        let chosen = values.iter().position(|each| each == input).unwrap_or(0);
        if let Some(picked) = select::show_kept(
            ui,
            id.with("input"),
            Rect::from_min_size(pos2(x, control), vec2(width, SELECT)),
            &Select {
                names: &names,
                chosen,
                enabled: true,
                groups: &groups,
            },
            palette,
            &mut state.focus,
        ) && picked != chosen
            && let Some(value) = values.get(picked)
            && let Some(next) = with_sensor(sensor, value)
        {
            asked.push(Asked::Change(next, false));
        }
        if offered.left_out {
            bottom += HINT_GAP;
            bottom += form::hint(
                ui,
                words.loops_left_out(),
                under_left,
                under_width,
                bottom,
                palette.ink_faint,
            );
        }
        flagged(ui, id.with("input"), &said(form.issues, "sensor"), &[], ctx);
        bottom = refusals(
            ui,
            &said(form.issues, "sensor"),
            under_left,
            under_width,
            bottom,
            ctx,
        );
        y = bottom + form::FIELD_Y;
    }

    match sensor {
        CustomSensor::TimeAverage { window_s, .. } => {
            let top = field(ui, y);
            let (x, control, _, mut bottom) =
                lines.line(ui, words.time_window(), top, TEXT_FIELD, palette);
            let rect = Rect::from_min_size(pos2(x, control), vec2(NUMBER_WIDTH, TEXT_FIELD));
            if let Some(typed) = number_field::show(
                ui,
                id.with("window"),
                rect,
                &number_field::shown(*window_s),
                number_field::Spin::by(1.0).within(
                    Some(crate::custom::MIN_WINDOW_S),
                    Some(crate::custom::MAX_WINDOW_S),
                ),
                palette,
                &mut state.focus,
            ) {
                let mut next = sensor.clone();
                if let CustomSensor::TimeAverage { window_s, .. } = &mut next {
                    *window_s = crate::custom::stored(bounded_window(typed));
                }
                if next != *sensor {
                    asked.push(Asked::Change(next, false));
                }
            }
            unit_after(ui, "s", rect, palette);
            bottom += HINT_GAP;
            bottom += form::hint(
                ui,
                &words.window_why(f64::from(*window_s)),
                under_left,
                under_width,
                bottom,
                palette.ink_faint,
            );
            flagged(
                ui,
                id.with("window"),
                &said(form.issues, "window_s"),
                &[],
                ctx,
            );
            bottom = refusals(
                ui,
                &said(form.issues, "window_s"),
                under_left,
                under_width,
                bottom,
                ctx,
            );
            y = bottom + form::FIELD_Y;
        }
        CustomSensor::Offset { offset, .. } => {
            let top = field(ui, y);
            let (x, control, _, mut bottom) = lines.line(ui, words.shift(), top, SELECT, palette);
            let kinds = vec![
                words.shift_degrees().to_owned(),
                words.shift_factor().to_owned(),
            ];
            let painter = ui.painter();
            let wide = select::width(painter, &kinds, under_width);
            let proportional = matches!(offset, SensorOffset::Proportional { .. });
            if let Some(picked) = select::show_kept(
                ui,
                id.with("shift kind"),
                Rect::from_min_size(pos2(x, control), vec2(wide, SELECT)),
                &Select {
                    names: &kinds,
                    chosen: usize::from(proportional),
                    enabled: true,
                    groups: &[],
                },
                palette,
                &mut state.focus,
            ) && (picked == 1) != proportional
            {
                // The old number cannot come across: each kind starts at the
                // value that changes nothing.
                let mut next = sensor.clone();
                if let CustomSensor::Offset { offset, .. } = &mut next {
                    *offset = if picked == 1 {
                        SensorOffset::Proportional { factor: 1.0 }
                    } else {
                        SensorOffset::Absolute { celsius: 0.0 }
                    };
                }
                asked.push(Asked::Change(next, false));
            }
            let rect = Rect::from_min_size(
                pos2(
                    x + wide + look::SPACE[2],
                    control + (SELECT - TEXT_FIELD) / 2.0,
                ),
                vec2(NUMBER_WIDTH, TEXT_FIELD),
            );
            let (shown, unit) = match offset {
                SensorOffset::Absolute { celsius } => (
                    crate::words::shared::as_written(
                        ctx.locale.to_field_delta(f64::from(*celsius)),
                    ),
                    ctx.locale.delta_symbol(),
                ),
                SensorOffset::Proportional { factor } => (number_field::shown(*factor), "×"),
            };
            // `step="0.5"` between the largest shifts either way, and
            // `step="0.05" min="0.05"` up to the largest factor.
            let spin = if proportional {
                number_field::Spin::by(0.05)
                    .within(Some(0.05), Some(crate::custom::MAX_SENSOR_FACTOR))
            } else {
                let most = ctx.locale.to_field_delta(crate::custom::MAX_OFFSET_CELSIUS);
                number_field::Spin::by(0.5).within(Some(-most), Some(most))
            };
            if let Some(typed) = number_field::show(
                ui,
                id.with(("shift", usize::from(proportional))),
                rect,
                &shown,
                spin,
                palette,
                &mut state.focus,
            ) && let Some(next_offset) = shift_typed(*offset, typed, &ctx.locale)
            {
                let mut next = sensor.clone();
                if let CustomSensor::Offset { offset, .. } = &mut next {
                    *offset = next_offset;
                }
                if next != *sensor {
                    asked.push(Asked::Change(next, false));
                }
            }
            // Named after the quantity it holds.
            number_field::name(
                ui,
                id.with(("shift", usize::from(proportional))),
                if proportional {
                    words.shift_factor()
                } else {
                    words.shift_degrees()
                },
            );
            unit_after(ui, unit, rect, palette);
            bottom += HINT_GAP;
            bottom += form::hint(
                ui,
                &words.shift_why(*offset),
                under_left,
                under_width,
                bottom,
                palette.ink_faint,
            );
            let shift_issues: Vec<&SensorIssue> = form
                .issues
                .iter()
                .filter(|each| each.at == "offset" || each.at.starts_with("offset."))
                .collect();
            // The kind and the number both, flagged by the offset's issues.
            flagged(ui, id.with("shift kind"), &shift_issues, &[], ctx);
            flagged(
                ui,
                id.with(("shift", usize::from(proportional))),
                &shift_issues,
                &[],
                ctx,
            );
            bottom = refusals(ui, &shift_issues, under_left, under_width, bottom, ctx);
            y = bottom + form::FIELD_Y;
        }
        CustomSensor::Mix {
            operation, sensors, ..
        } => {
            y = mix_fields(
                ui,
                id,
                lines,
                &mut field,
                y,
                form,
                (*operation, sensors),
                &offered,
                ctx,
                state,
                asked,
            );
        }
    }

    let height = y + 1.0 - place.min.y;
    panel::frame(
        ui,
        ground,
        Rect::from_min_size(place.min, vec2(place.width(), height)),
        palette,
    );
    height
}

/// The space between two inputs of a mix (4 px).
const fn gap_rows() -> f32 {
    look::SPACE[1]
}

/// A unit after a number field: 6 px and 3 px after it,
/// in the middle of the field.
fn unit_after(ui: &Ui, unit: &str, field: Rect, palette: &Palette) {
    let text = Text::new(
        ui.painter(),
        unit,
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    text.paint_in_line(
        ui.painter(),
        pos2(
            field.max.x + look::SPACE[2] + 3.0,
            field.center().y - form::hint_line() / 2.0,
        ),
        form::hint_line(),
    );
}

/// A mix's two fields: its function, and its inputs with the line that takes
/// one more and what is true of the list. Says where they end.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the two fields' place, their facts and the frame's state"
)]
fn mix_fields(
    ui: &Ui,
    id: Id,
    lines: Lines,
    field: &mut dyn FnMut(&Ui, f32) -> f32,
    top: f32,
    form: &Form<'_>,
    (operation, inputs): (MixOperation, &[String]),
    offered: &Offered,
    ctx: &Ctx<'_>,
    state: &mut State,
    asked: &mut Vec<Asked>,
) -> f32 {
    let palette = ctx.palette;
    let words = ctx.words;
    let sensor = form.sensor;
    let (under_left, under_width) = lines.under();

    // The function.
    let line_top = field(ui, top);
    let (x, control, width, mut bottom) =
        lines.line(ui, words.mix_function(), line_top, SELECT, palette);
    let names: Vec<String> = OPERATIONS
        .iter()
        .map(|(_, word)| words.mix_operation(word).to_owned())
        .collect();
    let chosen = OPERATIONS
        .iter()
        .position(|(each, _)| *each == operation)
        .unwrap_or(0);
    if let Some(picked) = select::show_kept(
        ui,
        id.with("operation"),
        Rect::from_min_size(pos2(x, control), vec2(width, SELECT)),
        &Select {
            names: &names,
            chosen,
            enabled: true,
            groups: &[],
        },
        palette,
        &mut state.focus,
    ) && picked != chosen
        && let Some((next_operation, _)) = OPERATIONS.get(picked)
    {
        let mut next = sensor.clone();
        if let CustomSensor::Mix { operation, .. } = &mut next {
            *operation = *next_operation;
        }
        asked.push(Asked::Change(next, false));
    }
    flagged(
        ui,
        id.with("operation"),
        &said(form.issues, "operation"),
        &[],
        ctx,
    );
    bottom = refusals(
        ui,
        &said(form.issues, "operation"),
        under_left,
        under_width,
        bottom,
        ctx,
    );
    let y = bottom + form::FIELD_Y;

    // The inputs.
    let line_top = field(ui, y);
    form::name(ui, words.sensor_inputs(), lines.left, line_top, palette);
    // The list is as wide as a field at most.
    let list_width = under_width.min(FIELDS);
    let right = under_left + list_width;
    // The list 5 px under its label.
    let mut y = line_top + form::body_line();
    if !inputs.is_empty() {
        y += 5.0;
    }
    let painter = ui.painter();
    let position_width = 1.6 * size::BODY;
    let gap = look::SPACE[2];
    let full = inputs.len() >= MAX_SENSOR_INPUTS;
    for (index, input) in inputs.iter().enumerate() {
        if index > 0 {
            y += gap_rows();
        }
        let position = Text::new(
            painter,
            &format!("{}.", index + 1),
            Face::Mono,
            size::SMALL,
            0.0,
            palette.ink_faint,
        );
        position.paint_in_line(
            painter,
            pos2(
                under_left + position_width - position.width(),
                y + (MINOR_LINE - form::hint_line()) / 2.0,
            ),
            form::hint_line(),
        );
        // Named with what they move or take away.
        let input_named = input_label(input, form, ctx);
        let up = Minor::new(painter, "↑", palette)
            .mono(painter, palette)
            .says(words.move_up())
            .named(&format!("{}: {input_named}", words.move_up()));
        let down = Minor::new(painter, "↓", palette)
            .mono(painter, palette)
            .says(words.move_down())
            .named(&format!("{}: {input_named}", words.move_down()));
        let remove = Minor::new(painter, words.remove(), palette)
            .hot_edged(palette.bad)
            .named(&format!("{}: {input_named}", words.remove()));
        let remove_x = right - remove.width();
        let down_x = remove_x - look::SPACE[1] - down.width();
        let up_x = down_x - look::SPACE[1] - up.width();
        let name_left = under_left + position_width + gap;
        let shown = Clipped::new(
            painter,
            &input_label(input, form, ctx),
            Face::Body,
            size::BODY,
            0.0,
            palette.ink,
            (up_x - gap - name_left).max(0.0),
        );
        let body = form::body_line();
        let name_top = y + (MINOR_LINE - body) / 2.0;
        shown
            .text
            .paint_in_line(painter, pos2(name_left, name_top), body);
        // The identifier behind the name, which nothing on this page prints.
        let words_rect = Rect::from_min_size(pos2(name_left, name_top), vec2(shown.width(), body));
        let response = ui
            .interact(words_rect, id.with(("input id", index)), Sense::hover())
            .on_hover_cursor(CursorIcon::Help);
        let keyboard = state.focus.visible(false);
        state.tips.show(
            ui,
            &response,
            Some(input),
            crate::components::tip::Side::Top,
            palette,
            keyboard,
        );
        let swap = |by_up: bool| {
            with_inputs(sensor, |list| {
                let other = if by_up {
                    index.checked_sub(1)
                } else {
                    Some(index + 1).filter(|at| *at < list.len())
                };
                other.is_some_and(|other| {
                    list.swap(index, other);
                    true
                })
            })
        };
        if up.show(
            ui,
            id.with(("up", index)),
            pos2(up_x, y),
            index > 0,
            palette,
            state,
        ) && let Some(next) = swap(true)
        {
            asked.push(Asked::Change(next, false));
        }
        if down.show(
            ui,
            id.with(("down", index)),
            pos2(down_x, y),
            index + 1 < inputs.len(),
            palette,
            state,
        ) && let Some(next) = swap(false)
        {
            asked.push(Asked::Change(next, false));
        }
        // Never switched off: removing one before adding another is how an
        // input is swapped.
        if remove.show(
            ui,
            id.with(("remove", index)),
            pos2(remove_x, y),
            true,
            palette,
            state,
        ) && let Some(next) = with_inputs(sensor, |list| {
            list.remove(index);
            true
        }) {
            asked.push(Asked::Change(next, false));
        }
        // The grid's second row, under the name: what the service said of
        // this input, 6 px under the first even while it is empty.
        y += MINOR_LINE + gap;
        let row_issues = said(form.issues, &format!("sensors[{index}]"));
        y = refusals(ui, &row_issues, name_left, right - name_left, y, ctx);
    }
    // The list's own margin under it - an em of the body, which the line
    // after it takes in with its own 6 px; the list's margins run
    // together where it is empty.
    y += size::BODY;

    // One more: the select chooses, the button acts.
    // Kept with the window's state, not in egui's memory, so that it
    // outlasts a window closed to the tray (ADR-0226); only while the sensor still offers it.
    let free = |choice: &&Choice| !inputs.contains(&choice.id);
    let addable_hardware: Vec<&Choice> = offered.hardware.iter().filter(free).collect();
    let addable_custom: Vec<&Choice> = offered.custom.iter().filter(free).collect();
    let mut chosen: String = state
        .curve_picks
        .sensor_inputs
        .get(form.sensor.id())
        .filter(|chosen| {
            addable_hardware
                .iter()
                .chain(&addable_custom)
                .any(|each| each.id == **chosen)
        })
        .cloned()
        .unwrap_or_default();
    let add_label = Text::new(
        painter,
        words.add_input(),
        Face::Body,
        size::BODY,
        0.0,
        palette.ink_dim,
    );
    add_label.paint_in_line(
        painter,
        pos2(under_left, y + (MINOR_LINE - form::body_line()) / 2.0),
        form::body_line(),
    );
    let line_gap = if lines.beside.is_some() {
        look::SPACE[4]
    } else {
        look::SPACE[1]
    };
    let add = Minor::new(painter, words.add_word(), palette);
    let mut end = right;
    if full {
        let glyph = explain::glyph(size::BODY);
        explain::show_end(
            ui,
            id.with("full"),
            pos2(end - glyph, y + (MINOR_LINE - glyph) / 2.0),
            size::BODY,
            &explain::Says::plain(words, words.too_many_inputs()),
            palette,
            &mut state.focus,
        );
        end -= glyph + line_gap;
    }
    let add_x = end - add.width();
    let mut values = vec![String::new()];
    let mut names = vec!["–".to_owned()];
    let mut groups: Vec<(usize, &str)> = Vec::new();
    if !addable_hardware.is_empty() {
        groups.push((values.len(), words.sensors_hardware()));
    }
    for choice in &addable_hardware {
        values.push(choice.id.clone());
        names.push(label(choice, ctx));
    }
    if !addable_custom.is_empty() {
        groups.push((values.len(), words.custom_sensors()));
    }
    for choice in &addable_custom {
        values.push(choice.id.clone());
        names.push(label(choice, ctx));
    }
    let at = values.iter().position(|each| *each == chosen).unwrap_or(0);
    let select_left = under_left + add_label.width() + line_gap;
    let rect = Rect::from_min_max(
        pos2(select_left, y),
        pos2((add_x - line_gap).max(select_left), y + SELECT),
    );
    if let Some(picked) = select::show_kept(
        ui,
        id.with("add"),
        rect,
        &Select {
            names: &names,
            chosen: at,
            enabled: !full,
            groups: &groups,
        },
        palette,
        &mut state.focus,
    ) {
        chosen = values.get(picked).cloned().unwrap_or_default();
    }
    if add.show(
        ui,
        id.with("take"),
        pos2(add_x, y),
        !full && !chosen.is_empty(),
        palette,
        state,
    ) {
        if let Some(next) = with_input(form, &chosen) {
            asked.push(Asked::Change(next, false));
        }
        chosen.clear();
    }
    if chosen.is_empty() {
        state.curve_picks.sensor_inputs.remove(form.sensor.id());
    } else {
        state
            .curve_picks
            .sensor_inputs
            .insert(form.sensor.id().to_owned(), chosen);
    }
    let mut bottom = y + MINOR_LINE;

    // What is true of the list.
    let hint = |ui: &Ui, said: &str, colour: egui::Color32, bottom: &mut f32| {
        *bottom += HINT_GAP;
        *bottom += form::hint(ui, said, under_left, under_width, *bottom, colour);
    };
    if operation == MixOperation::Subtract {
        hint(ui, words.subtract_order(), palette.ink_faint, &mut bottom);
    }
    if inputs.len() < MIN_SENSOR_INPUTS {
        hint(ui, words.sensor_too_few(), palette.warn, &mut bottom);
    } else if full {
        hint(ui, words.too_many_inputs(), palette.ink_faint, &mut bottom);
    }
    if offered.left_out {
        hint(ui, words.loops_left_out(), palette.ink_faint, &mut bottom);
    }
    hint(ui, words.mix_invalid_why(), palette.ink_faint, &mut bottom);
    flagged(ui, id.with("add"), &said(form.issues, "sensors"), &[], ctx);
    bottom = refusals(
        ui,
        &said(form.issues, "sensors"),
        under_left,
        under_width,
        bottom,
        ctx,
    );
    bottom + form::FIELD_Y
}

/// The right panel: what the sensor reads now, its
/// identifier, and what reads it with the way to delete it. Says how tall it
/// is.
#[expect(
    clippy::too_many_lines,
    reason = "the panel's three sections in the document's order"
)]
fn aside_panel(
    ui: &Ui,
    id: Id,
    place: Rect,
    form: &Form<'_>,
    ctx: &Ctx<'_>,
    state: &mut State,
    asked: &mut Vec<Asked>,
) -> f32 {
    let palette = ctx.palette;
    let words = ctx.words;
    let ground = panel::ground(ui);
    let column = form::Column {
        left: place.min.x + 1.0,
        width: place.width() - 2.0,
    };
    let (left, width) = (column.inner_left(), column.inner_width());
    let painter = ui.painter().clone();

    // Now.
    let mut y = column.band(
        ui,
        place.min.y + 1.0,
        words.right_now_heading(),
        false,
        palette,
    );
    y = column.field(ui, y, false, palette);
    let now_line = line_height(NOW_SIZE);
    if form.pending {
        // Not a dash with an excuse: the service has never seen it.
        let dash = Text::new(&painter, "–", Face::Mono, NOW_SIZE, 0.0, palette.ink_faint);
        form::paint_from(ui, &dash, Face::Mono, NOW_SIZE, left, y + 2.0);
        y += now_line + HINT_GAP;
        let tag = Tag::new(
            &painter,
            words.pending(),
            palette.warn,
            mix_srgb(palette.warn, 0.5, palette.line),
        );
        tag.paint(&painter, pos2(left, y));
        y += tag.height();
        y += HINT_GAP;
        y += form::hint(ui, words.pending_why(), left, width, y, palette.ink_faint);
    } else {
        let value = (form.reading)(form.sensor.id());
        let figure = Text::new(
            &painter,
            &words.reading(value, "temperature"),
            Face::Mono,
            NOW_SIZE,
            0.0,
            palette.ink,
        );
        form::paint_from(ui, &figure, Face::Mono, NOW_SIZE, left, y + 2.0);
        let unit = Text::new(
            &painter,
            &words.unit("temperature", value),
            Face::Body,
            size::TEXT,
            0.0,
            palette.ink_faint,
        );
        let (figure_ascent, _) = crate::shell::text::letters(Face::Mono, NOW_SIZE);
        unit.paint_on_baseline(
            &painter,
            left + figure.width() + 3.0,
            y + 2.0 + figure_ascent,
        );
        y += now_line;
        if value.is_none() {
            y += HINT_GAP;
            y += form::hint(
                ui,
                words.custom_no_value(),
                left,
                width,
                y,
                palette.ink_faint,
            );
        }
        if form.changed {
            y += HINT_GAP;
            y += form::hint(
                ui,
                words.custom_value_stored(),
                left,
                width,
                y,
                palette.warn,
            );
        }
    }
    y += form::FIELD_Y;

    // The identifier.
    y = column.band(ui, y, words.id_label(), true, palette);
    y = column.field(ui, y, false, palette);
    let id_line = line_height(size::TEXT);
    for line in wrapped(
        &painter,
        form.sensor.id(),
        Face::Mono,
        size::TEXT,
        palette.ink,
        width,
        0.0,
    ) {
        line.paint_in_line(&painter, pos2(left, y), id_line);
        y += id_line;
    }
    y += HINT_GAP;
    y += form::hint(ui, words.id_stays(), left, width, y, palette.ink_faint);
    y = refusals(ui, &said(form.issues, "id"), left, width, y, ctx);
    y += form::FIELD_Y;

    // What reads it.
    y = column.band(ui, y, words.used_by(), true, palette);
    y = column.field(ui, y, false, palette);
    if form.users.is_empty() {
        y += HINT_GAP;
        y += form::hint(ui, words.unused(), left, width, y, palette.ink_faint);
    } else {
        let mut x = left;
        let mut row_bottom = y;
        for (_, said) in form.users {
            let tag = Tag::plain(&painter, said, palette);
            if x > left && x + tag.width() > left + width {
                x = left;
                y = row_bottom + look::SPACE[1];
            }
            tag.paint(&painter, pos2(x, y));
            row_bottom = y + tag.height();
            x += tag.width() + look::SPACE[1];
        }
        y = row_bottom;
    }
    y += form::FIELD_Y;
    y = column.field(ui, y, true, palette);
    let used = !form.users.is_empty();
    if delete_button(
        ui,
        id.with("delete"),
        pos2(left, y),
        words.delete_sensor(),
        !used,
        palette,
        state,
    ) {
        asked.push(Asked::Remove);
    }
    y += line_height(size::TEXT) + 2.0 * (look::SPACE[1] + 1.0);
    if used {
        let users: Vec<&str> = form.users.iter().map(|(_, said)| said.as_str()).collect();
        y += HINT_GAP;
        y += form::hint(
            ui,
            &words.still_used(&users),
            left,
            width,
            y,
            palette.ink_faint,
        );
    }
    y += form::FIELD_Y;
    let height = y + 1.0 - place.min.y;
    panel::frame(
        ui,
        ground,
        Rect::from_min_size(place.min, vec2(place.width(), height)),
        palette,
    );
    height
}

/// "Sensor löschen", a minor button: 4 px above and below and 10 px beside
/// its word at `size::TEXT`, an edge of `line`,
/// `bg_row`, the full ink and the edge of a refusal under the pointer;
/// switched off at 40 % while anything reads the sensor. Says whether it was
/// set off.
fn delete_button(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    word: &str,
    enabled: bool,
    palette: &Palette,
    state: &mut State,
) -> bool {
    let painter = ui.painter();
    let line = line_height(size::TEXT);
    let text = Text::new(painter, word, Face::Body, size::TEXT, 0.0, palette.ink_dim);
    let rect = Rect::from_min_size(
        at,
        vec2(
            text.width() + 2.0 * (look::SPACE[4] + 1.0),
            line + 2.0 * (look::SPACE[1] + 1.0),
        ),
    );
    let response = ui.interact(
        rect,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let response = response.on_hover_cursor(if enabled {
        CursorIcon::PointingHand
    } else {
        CursorIcon::NotAllowed
    });
    if enabled {
        state.focus.stop(ui, &response, Ring::around(rect, 4.0));
    }
    Told::button(word).disabled(!enabled).on(ui, &response);
    let fade = |colour: egui::Color32| {
        if enabled {
            colour
        } else {
            colour.gamma_multiply(0.4)
        }
    };
    let hot = enabled && response.hovered();
    let boxed = snapped(ui, rect);
    if hot {
        painter.rect_filled(boxed, crate::shell::radius(4.0), palette.bg_row);
    }
    painter.rect_stroke(
        boxed,
        crate::shell::radius(4.0),
        Stroke::new(1.0, fade(if hot { palette.bad } else { palette.line })),
        StrokeKind::Inside,
    );
    Text::new(
        painter,
        word,
        Face::Body,
        size::TEXT,
        0.0,
        fade(if hot { palette.ink } else { palette.ink_dim }),
    )
    .paint_in_line(
        painter,
        pos2(
            rect.min.x + 1.0 + look::SPACE[4],
            rect.min.y + 1.0 + look::SPACE[1],
        ),
        line,
    );
    enabled && activated(ui, &response, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn sensor(json: serde_json::Value) -> CustomSensor {
        serde_json::from_value(json).expect("a sensor")
    }

    fn hardware() -> Vec<SensorInfo> {
        ["cpu/0/temp/package", "storage/0/temperature"]
            .iter()
            .zip(["Prozessor", "SSD"])
            .map(|(id, name)| SensorInfo {
                id: (*id).to_owned(),
                kind: "temperature".to_owned(),
                name: name.to_owned(),
                trust: None,
                wiring: None,
            })
            .collect()
    }

    fn mix() -> CustomSensor {
        sensor(serde_json::json!({
            "type": "mix", "id": "custom/mix", "name": "Mischung",
            "operation": "max", "sensors": ["cpu/0/temp/package"]
        }))
    }

    /// Adding an input to a mix: a choice takes nothing in, the button the chosen one; a
    /// choice no longer on offer, or nothing chosen, takes nothing.
    #[test]
    fn a_mix_takes_in_the_input_chosen_on_its_button() {
        let mix = mix();
        let all = [mix.clone()];
        let hardware = hardware();
        let reading = |_: &str| Some(50.0);
        let pending = |_: &str| false;
        let form = Form {
            sensor: &mix,
            all: &all,
            hardware: &hardware,
            reading: &reading,
            pending: false,
            changed: false,
            is_pending: &pending,
            users: &[],
            issues: &[],
        };
        let next = with_input(&form, "storage/0/temperature").expect("taken in");
        assert_eq!(
            next.inputs(),
            ["cpu/0/temp/package", "storage/0/temperature"]
        );
        assert_eq!(with_input(&form, ""), None);
        assert_eq!(with_input(&form, "cpu/0/temp/package"), None);
        assert_eq!(with_input(&form, "gone/temp/0"), None);
    }

    /// "a field the service refused": a refusal stands at the field
    /// it names; one about the sensor as a whole, or a row the list no longer
    /// has, stands at the top.
    #[test]
    fn a_refusal_stands_at_its_field() {
        let average = sensor(serde_json::json!({
            "type": "time_average", "id": "custom/avg", "name": "Mittel",
            "sensor": "cpu/0/temp/package", "window_s": 30
        }));
        assert!(placed("window_s", &average));
        assert!(placed("name", &average));
        assert!(!placed("", &average));
        assert!(!placed("operation", &average));
        let mix = mix();
        assert!(placed("sensors[0]", &mix));
        assert!(!placed("sensors[1]", &mix));
        assert!(placed("sensors", &mix));
        let issues = [
            SensorIssue {
                at: "window_s".to_owned(),
                message: "window out of range".to_owned(),
            },
            SensorIssue {
                at: String::new(),
                message: "a loop".to_owned(),
            },
        ];
        assert_eq!(said(&issues, "window_s").len(), 1);
        assert_eq!(said(&issues, "name").len(), 0);
    }

    /// A custom sensor's offset in °F: a shift typed in °F is stored in
    /// kelvin by the factor alone; a factor of nought is refused, one past
    /// ten brought back.
    #[test]
    fn a_shift_typed_in_fahrenheit_is_stored_in_kelvin() {
        let fahrenheit = Locale::restore(Some("de"), Some("fahrenheit"), "de-DE");
        assert_eq!(
            shift_typed(SensorOffset::Absolute { celsius: 0.0 }, -4.5, &fahrenheit),
            Some(SensorOffset::Absolute { celsius: -2.5 })
        );
        assert!((fahrenheit.to_field_delta(5.0) - 9.0).abs() < f64::EPSILON);
        let celsius = Locale::restore(Some("de"), None, "de-DE");
        assert_eq!(
            shift_typed(SensorOffset::Proportional { factor: 1.0 }, 0.0, &celsius),
            None
        );
        assert_eq!(
            shift_typed(SensorOffset::Proportional { factor: 1.0 }, 99.0, &celsius),
            Some(SensorOffset::Proportional { factor: 10.0 })
        );
        let speech = Speech::new(fahrenheit);
        assert_eq!(speech.shift_degrees(), "Grad Fahrenheit");
    }

    /// What may be taken in: the hardware, and every custom sensor except
    /// itself and those computed from it, which is said.
    #[test]
    fn a_loop_is_never_offered() {
        let a = sensor(serde_json::json!({
            "type": "time_average", "id": "custom/a", "name": "A",
            "sensor": "cpu/0/temp/package", "window_s": 10
        }));
        let b = sensor(serde_json::json!({
            "type": "offset", "id": "custom/b", "name": "",
            "sensor": "custom/a", "offset": { "kind": "absolute", "celsius": 2 }
        }));
        let all = [a.clone(), b];
        let hardware = hardware();
        let reading = |_: &str| None;
        let pending = |id: &str| id == "custom/b";
        let form = Form {
            sensor: &a,
            all: &all,
            hardware: &hardware,
            reading: &reading,
            pending: false,
            changed: false,
            is_pending: &pending,
            users: &[],
            issues: &[],
        };
        let offered = offered(&form);
        assert_eq!(offered.hardware.len(), 2);
        assert_eq!(offered.custom.len(), 0);
        assert!(offered.left_out);
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let ctx = Ctx {
            palette: &look::DARK,
            words: &*speech,
            locale: *speech.locale(),
        };
        let choice = Choice {
            id: "custom/b".to_owned(),
            name: "custom/b".to_owned(),
            value: Some(47.0),
            pending: true,
        };
        assert_eq!(
            label(&choice, &ctx),
            "custom/b · 47,0 °C (noch nicht übernommen)"
        );
    }

    /// A custom sensor's offset in °F, on the form mounted alone: an offset of the
    /// processor, which reads 50.
    mod mounted {
        use super::*;
        use crate::pages::curve_editor::parameters::mounted::{Draw, Mounted, Panel};

        fn a_sheet(celsius: f64) -> Mounted<Asked> {
            let shifted = sensor(serde_json::json!({
                "type": "offset", "id": "custom/versatz", "name": "Versatz",
                "sensor": "cpu/0/temp/package",
                "offset": { "kind": "absolute", "celsius": celsius }
            }));
            let hardware = hardware();
            let mut draw: Box<Draw<'static, _>> = Box::new(
                move |ui: &Ui, ctx: &Ctx<'_>, state: &mut State, asked: &mut Vec<Asked>| {
                    let all = [shifted.clone()];
                    let reading = |_: &str| Some(50.0);
                    let pending = |_: &str| false;
                    let form = Form {
                        sensor: &shifted,
                        all: &all,
                        hardware: &hardware,
                        reading: &reading,
                        pending: false,
                        changed: false,
                        is_pending: &pending,
                        users: &[],
                        issues: &[],
                    };
                    let place = Rect::from_min_size(pos2(20.0, 20.0), vec2(760.0, 0.0));
                    let (_, made) =
                        show(ui, Id::NULL.with("form"), place, &form, false, ctx, state);
                    asked.extend(made);
                },
            );
            let fahrenheit = Locale::restore(Some("de"), Some("fahrenheit"), "de-DE");
            (Panel::open(fahrenheit, &mut draw), draw)
        }

        #[test]
        fn shows_the_offset_as_a_difference_in_fahrenheit_with_the_service_s_bounds() {
            let (panel, _) = a_sheet(5.0);
            let speech = panel.speech();
            assert_eq!(speech.shift_degrees(), "Grad Fahrenheit");
            let field = panel
                .every()
                .into_iter()
                .find(|said| {
                    said.role == egui::Role::SpinButton && said.name == speech.shift_degrees()
                })
                .unwrap_or_else(|| panic!("the field in {:#?}", panel.every()));
            assert_eq!(field.value.as_deref(), Some("9"));
            assert_eq!(field.min, Some(-90.0));
            assert_eq!(field.max, Some(90.0));
            let texts = panel.texts().join(" ");
            assert!(!texts.contains("°C"), "{texts}");
        }

        #[test]
        fn writes_nothing_for_an_offset_that_is_looked_at_and_left() {
            let fahrenheit = Locale::restore(Some("de"), Some("fahrenheit"), "de-DE");
            let (mut panel, mut draw) = a_sheet(fahrenheit.from_shown_delta(5.0));
            let degrees = panel.speech().shift_degrees();
            let field = panel
                .every()
                .into_iter()
                .find(|said| said.role == egui::Role::SpinButton && said.name == degrees)
                .unwrap_or_else(|| panic!("the field in {:#?}", panel.every()));
            assert_eq!(field.value.as_deref(), Some("5"));
            panel.press_at(field.rect.center(), &mut draw);
            panel.blur(&mut draw);
            assert_eq!(panel.asked.len(), 0);
        }
    }
}
