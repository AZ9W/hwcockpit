// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The large hour of an output, and the order of the rows (ADR-0163):
//! which outputs stand quietened at the end ([`unturned`], [`rows_of`]),
//! where an output's hour is kept ([`traces_of`]), and the two charts of an
//! opened row ([`hours_of`]), drawn one under the other ([`show`]).
//!
//! **Two charts, one over the other, and not one with two scales**: the
//! duty in per cent and the speed in rpm, each a small hour with an axis
//! (`charts/hour_chart.rs`) drawn 72 px high, the speed's line dashed
//! (6 on, 4 off). Over each the caption: "Ansteuerung"
//! with the reason the service gives - in the alarm's or the warning's
//! colour where it is a state somebody has to notice - and the piece of the
//! range in which the fan does not turn; "Drehzahl" with the tachometer's
//! name. An output with no such sensor says why in the chart's place.

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::{ControlInfo, SensorInfo};

use crate::charts::history::{Readings, Taken, min_span};
use crate::charts::hour_chart::{self, Spec};
use crate::charts::hourchart::{HourChart, hour_chart_of};
use crate::charts::spark::Frame;
use crate::components::hint;
use crate::look::{self, Palette, size};
use crate::pages::overview::board::{fan_doubt, readings_of};
use crate::pages::overview::held::duty_sensor_of;
use crate::processor::hour_scale_of;
use crate::shell::State;
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The box of the large hour of an opened row (`OPEN_BOX`): stretched to
/// the row's width; the height is the drawing's.
pub(super) const OPEN_BOX: Frame = Frame {
    width: 600.0,
    height: 72.0,
    pad: 3.0,
    points: 240.0,
};

/// The dash of the speed's line in the large hour: 6 on, 4 off.
const SPEED_DASH: &[f32] = &[6.0, 4.0];

/// Where an output's hour is kept: its duty sensor where the layout reports
/// one, and the tachometer it is paired with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Traces {
    pub(crate) duty: Option<String>,
    pub(crate) speed: Option<String>,
}

/// Where one output's hour is kept.
pub(crate) fn traces_of(
    control: &ControlInfo,
    sensors: &[SensorInfo],
    tachometer: Option<String>,
) -> Traces {
    Traces {
        duty: duty_sensor_of(&control.id)
            .filter(|duty| sensors.iter().any(|sensor| &sensor.id == duty)),
        speed: tachometer,
    }
}

/// Whether an output is one the BIOS drives and nothing turns at - the row that
/// stands quietened at the end, with "kein Lüfter?" in it (ADR-0163): the frame
/// says `hardware`, and its tachometer read nought for the hour while its duty
/// sensor read above nought throughout.
pub(crate) fn unturned<'a>(
    traces: &Traces,
    why: Option<&str>,
    hour_of: &dyn Fn(&str) -> Readings<'a>,
    now_of: &dyn Fn(&str) -> Option<f64>,
) -> bool {
    let (Some(duty), Some(speed)) = (&traces.duty, &traces.speed) else {
        return false;
    };
    if why != Some("hardware") {
        return false;
    }
    let speeds = readings_of(hour_of(speed).iter(), now_of(speed));
    let duties = readings_of(hour_of(duty).iter(), now_of(duty));
    fan_doubt(&speeds, &duties) == Some("no_fan")
}

/// One row of the list: the output, its place in the layout, and whether it
/// is quietened (`Row`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Row<'a> {
    pub(crate) control: &'a ControlInfo,
    pub(crate) at: usize,
    pub(crate) quiet: bool,
}

/// The rows in the order they stand: the layout's, the quietened ones moved
/// to the end in the layout's order among themselves.
pub(crate) fn rows_of<'a>(
    controls: &'a [ControlInfo],
    quiet: &dyn Fn(&ControlInfo, usize) -> bool,
) -> Vec<Row<'a>> {
    let rows: Vec<Row<'a>> = controls
        .iter()
        .enumerate()
        .map(|(at, control)| Row {
            control,
            at,
            quiet: quiet(control, at),
        })
        .collect();
    let (loud, quiet): (Vec<_>, Vec<_>) = rows.into_iter().partition(|row| !row.quiet);
    loud.into_iter().chain(quiet).collect()
}

/// The large hour of an opened row as two charts; nothing where the output
/// has no such sensor (`Hours`).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Hours {
    pub(crate) duty: Option<HourChart>,
    pub(crate) speed: Option<HourChart>,
}

/// One quantity's hour as a chart.
fn chart_of(name: &str, kind: &str, taken: &Taken<'_>, words: &dyn Words) -> HourChart {
    hour_chart_of(
        name,
        taken.hour(),
        min_span(kind),
        OPEN_BOX,
        hour_scale_of(kind, None),
        &|value| {
            format!(
                "{} {}",
                words.reading(Some(value), kind),
                words.unit(kind, Some(value))
            )
            .trim()
            .to_owned()
        },
        &|value| words.reading(Some(value), kind),
        words,
    )
}

/// The large hour of an opened row.
pub(crate) fn hours_of<'a>(
    traces: &Traces,
    hour_of: &dyn Fn(&str) -> Readings<'a>,
    words: &dyn Words,
) -> Hours {
    let chart =
        |name: &str, kind: &str, id: &str| chart_of(name, kind, &Taken::of(hour_of(id)), words);
    Hours {
        duty: traces
            .duty
            .as_ref()
            .map(|id| chart(words.control_duty(), "load", id)),
        speed: traces
            .speed
            .as_ref()
            .map(|id| chart(words.control_speed(), "speed", id)),
    }
}

/// One of the two states somebody has to notice, or neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Alarm,
    Unheld,
}

/// What the opened row's hour says over its two charts.
pub(crate) struct Captions<'a> {
    pub(crate) duty_note: &'a str,
    pub(crate) duty_why: Option<&'a str>,
    pub(crate) tone: Option<Tone>,
    pub(crate) floor: Option<String>,
    pub(crate) tachometer: Option<&'a str>,
}

/// A caption's line, and a note's (`size::CAPS`, line height 1.5).
fn note_line() -> f32 {
    (size::CAPS * 1.5 * 64.0).floor() / 64.0
}

/// Draws the hour of an opened row across `rect`'s width from its top - the
/// heading, the duty's caption and chart, the speed's - and says how tall it
/// came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the hours, what is said over them, their place and the frame's state"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the heading, the two captions and the two charts in the order they stand"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    hours: &Hours,
    captions: &Captions<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let left = rect.min.x;
    let width = rect.width();
    let mut y = rect.min.y;
    y += heading(ui, left, y, words.control_hour(), palette);
    y += look::SPACE[4];
    let tone_ink = match captions.tone {
        Some(Tone::Alarm) => palette.bad,
        Some(Tone::Unheld) => palette.warn,
        None => palette.ink_faint,
    };
    // The duty: its label and the reason, on one baseline.
    let line = note_line();
    let label = Text::new(
        painter,
        words.control_duty(),
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_dim,
    );
    let baseline =
        y + 1.0 + Text::new(painter, "A", Face::Body, size::CAPS, 0.0, tone_ink).baseline_in(line);
    label.paint_on_baseline(painter, left, baseline);
    let mut x = left + label.width() + look::SPACE[3];
    if let Some(tone) = captions.tone {
        let glyph = size::CAPS;
        icons::paint(
            ui,
            if tone == Tone::Alarm {
                Icon::Emergency
            } else {
                Icon::Warning
            },
            Rect::from_min_size(pos2(x, baseline - glyph + 0.14 * glyph), vec2(glyph, glyph)),
            tone_ink,
        );
        x += glyph + look::SPACE[1];
    }
    let note = Text::new(
        painter,
        captions.duty_note,
        Face::Body,
        size::CAPS,
        0.0,
        tone_ink,
    );
    hint::show(
        ui,
        id.with("duty note"),
        &note,
        x,
        baseline,
        line,
        captions.duty_why,
        palette,
        state,
    );
    y += 1.0
        + line
        + if captions.duty_why.is_some() {
            1.0
        } else {
            0.0
        };
    if let Some(floor) = &captions.floor {
        y += look::SPACE[1];
        for text in wrapped(
            painter,
            floor,
            Face::Body,
            size::CAPS,
            palette.ink_faint,
            width,
            0.0,
        ) {
            text.paint_in_line(painter, pos2(left, y), line);
            y += line;
        }
    }
    y += look::SPACE[1];
    y += quantity(
        ui,
        id.with("duty"),
        pos2(left, y),
        width,
        hours.duty.as_ref(),
        (palette.series[0], &[]),
        "load",
        words.control_no_duty_hour(),
        palette,
        words,
        state,
    );
    y += look::SPACE[4];
    // The speed: its label and the tachometer's name.
    let label = Text::new(
        painter,
        words.control_speed(),
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_dim,
    );
    label.paint_on_baseline(painter, left, baseline_of(y, painter, palette));
    if let Some(tachometer) = captions.tachometer {
        Text::new(
            painter,
            tachometer,
            Face::Body,
            size::CAPS,
            0.0,
            palette.ink_faint,
        )
        .paint_on_baseline(
            painter,
            left + label.width() + look::SPACE[3],
            baseline_of(y, painter, palette),
        );
    }
    y += 1.0 + line + look::SPACE[1];
    y += quantity(
        ui,
        id.with("speed"),
        pos2(left, y),
        width,
        hours.speed.as_ref(),
        (palette.series[1], SPEED_DASH),
        "speed",
        words.control_no_tacho(),
        palette,
        words,
        state,
    );
    y - rect.min.y
}

/// The baseline of a caption whose box begins at `top`.
fn baseline_of(top: f32, painter: &egui::Painter, palette: &Palette) -> f32 {
    top + 1.0
        + Text::new(painter, "A", Face::Body, size::CAPS, 0.0, palette.ink_faint)
            .baseline_in(note_line())
}

/// A heading of the opened row: `size::SMALL`, 600, spaced
/// capitals, `ink_faint`; says its line.
pub(crate) fn heading(ui: &Ui, left: f32, top: f32, said: &str, palette: &Palette) -> f32 {
    let line = line_height(size::SMALL);
    Text::new(
        ui.painter(),
        &said.to_uppercase(),
        Face::Semibold,
        size::SMALL,
        0.06 * size::SMALL,
        palette.ink_faint,
    )
    .paint_in_line(ui.painter(), pos2(left, top), line);
    line
}

/// One quantity's chart, or why there is none; says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the chart, its place, its look and the frame's state"
)]
fn quantity(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    width: f32,
    chart: Option<&HourChart>,
    look: (egui::Color32, &'static [f32]),
    kind: &str,
    none: &str,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let Some(chart) = chart else {
        let line = note_line();
        let mut y = at.y;
        for text in wrapped(
            ui.painter(),
            none,
            Face::Body,
            size::CAPS,
            palette.ink_faint,
            width,
            0.0,
        ) {
            text.paint_in_line(ui.painter(), pos2(at.x, y), line);
            y += line;
        }
        return y - at.y;
    };
    let say = |value: f64| {
        format!(
            "{} {}",
            words.reading(Some(value), kind),
            words.unit(kind, Some(value))
        )
    };
    hour_chart::show_drawn(
        ui,
        Rect::from_min_size(at, vec2(width, OPEN_BOX_HEIGHT)),
        &Spec {
            id,
            chart,
            frame: OPEN_BOX,
            colour: look.0,
            moments: &[],
            say: &say,
        },
        (OPEN_BOX_HEIGHT, look.1),
        palette,
        &mut state.focus,
        words,
    )
}

/// The drawing's height in points.
const OPEN_BOX_HEIGHT: f32 = 72.0;

#[cfg(test)]
mod tests {
    //! The order of the rows and the charts of an opened row.

    use super::*;

    const DUTY: &str = "lpc/nct6779d/pwm/4";
    const FAN: &str = "lpc/nct6779d/fan/4";

    /// One sensor's hour: moments and values.
    type Column = (Vec<f64>, Vec<Option<f64>>);

    fn flat(count: u32, value: Option<f64>) -> Column {
        (
            (0..count)
                .map(|at| 1_700_000_000.0 + f64::from(at))
                .collect(),
            vec![value; count as usize],
        )
    }

    /// The record: an hour per sensor (`Recorded`).
    struct Recorded(Vec<(&'static str, Column)>);

    impl Recorded {
        /// One sensor's hour as the page reads the record's; nothing for a
        /// sensor without one.
        fn readings(&self, id: &str) -> Readings<'_> {
            self.0.iter().find(|(each, _)| *each == id).map_or_else(
                || Readings::given(&[], &[]),
                |(_, (moments, values))| Readings::given(moments, values),
            )
        }
    }

    fn record(hours: Vec<(&'static str, Column)>) -> Recorded {
        Recorded(hours)
    }

    fn traces() -> Traces {
        Traces {
            duty: Some(DUTY.to_owned()),
            speed: Some(FAN.to_owned()),
        }
    }

    const NOTHING_NOW: fn(&str) -> Option<f64> = |_| None;

    #[test]
    fn an_output_the_bios_drives_and_nothing_turns_at() {
        let kept = record(vec![
            (FAN, flat(30, Some(0.0))),
            (DUTY, flat(30, Some(45.0))),
        ]);
        let idle = |id: &str| kept.readings(id);
        // One whose fan read nought for the hour while its board drove it.
        assert!(unturned(&traces(), Some("hardware"), &idle, &NOTHING_NOW));
        // Not one HardwareCockpit drives, whatever its fan reads.
        assert!(!unturned(&traces(), Some("curve"), &idle, &NOTHING_NOW));
        assert!(!unturned(&traces(), Some("manual"), &idle, &NOTHING_NOW));
        // Not one whose fan turned at any time, or whose output stood at
        // nought.
        let turned = record(vec![
            (
                FAN,
                (vec![1.0, 2.0, 3.0], vec![Some(0.0), Some(0.0), Some(640.0)]),
            ),
            (DUTY, flat(3, Some(45.0))),
        ]);
        assert!(!unturned(
            &traces(),
            Some("hardware"),
            &|id: &str| turned.readings(id),
            &NOTHING_NOW
        ));
        let stood = record(vec![
            (FAN, flat(3, Some(0.0))),
            (
                DUTY,
                (vec![1.0, 2.0, 3.0], vec![Some(45.0), Some(0.0), Some(45.0)]),
            ),
        ]);
        assert!(!unturned(
            &traces(),
            Some("hardware"),
            &|id: &str| stood.readings(id),
            &NOTHING_NOW
        ));
        // Never one with nothing to judge it by.
        let speed_only = Traces {
            duty: None,
            ..traces()
        };
        let duty_only = Traces {
            speed: None,
            ..traces()
        };
        assert!(!unturned(
            &speed_only,
            Some("hardware"),
            &idle,
            &NOTHING_NOW
        ));
        assert!(!unturned(&duty_only, Some("hardware"), &idle, &NOTHING_NOW));
        let empty = record(Vec::new());
        let nothing = |id: &str| empty.readings(id);
        assert!(!unturned(
            &traces(),
            Some("hardware"),
            &nothing,
            &NOTHING_NOW
        ));
        // Judged by this cycle's readings too, before the record has an hour.
        let now = |id: &str| match id {
            FAN => Some(0.0),
            DUTY => Some(60.0),
            _ => None,
        };
        assert!(unturned(&traces(), Some("hardware"), &nothing, &now));
    }

    /// The order of the rows, an opened row's two charts and a row's small hour
    /// worked out from the record's hour read in place say what they say worked
    /// out from a copy of it, as the page took one for every output's duty and
    /// speed, up to three times each frame - and a copy with one reading
    /// changed says something else, so the hour was read at all.
    #[test]
    fn the_rows_read_from_the_record_in_place_say_what_their_copy_says() {
        use crate::charts::history::{Copied, recorded};
        use crate::charts::output::spark_of;
        /// What the page works out of one output's hour, from one way of
        /// reading it: whether it stands quietened, its opened row's charts
        /// and its row's small hour.
        fn worked<'a>(hour_of: &dyn Fn(&str) -> Readings<'a>, words: &dyn Words) -> String {
            let quiet = unturned(&traces(), Some("hardware"), hour_of, &NOTHING_NOW);
            let hours = hours_of(&traces(), hour_of, words);
            let duty = Taken::of(hour_of(DUTY));
            let speed = Taken::of(hour_of(FAN));
            let spark = spark_of(Some(duty.hour()), Some(speed.hour()));
            format!("{quiet} {hours:?} {spark:?}")
        }
        let speech = crate::words::Speech::new(crate::words::locale::Locale::restore(
            Some("de"),
            None,
            "de-DE",
        ));
        let ids = [DUTY, FAN];
        let record = recorded(&ids, 40, &|at, second| {
            (second % 9 != 4).then(|| {
                if at == 0 {
                    35.0 + f64::from(second % 11)
                } else {
                    0.0
                }
            })
        });
        let copied = Copied::of(&record, &ids);
        let read = worked(&|id: &str| record.readings(id), &*speech);
        assert_eq!(read, worked(&|id: &str| copied.readings(id), &*speech));
        // The hour was there to be read: the row stands quietened, as a fan
        // that read nought for the hour while its board drove it does.
        assert!(read.starts_with("true "), "{read}");
        for (id, at) in [(DUTY, 5), (FAN, 7)] {
            let changed = copied.clone().with(id, at, Some(640.0));
            let other = worked(&|id: &str| changed.readings(id), &*speech);
            assert_ne!(read, other, "{id}");
        }
    }

    #[test]
    fn the_rows_stand_in_the_layout_s_order_the_quietened_last() {
        let control = |id: &str| -> ControlInfo {
            serde_json::from_value(serde_json::json!({
                "id": id, "name": id, "min_duty": 0.0, "supports_zero": true,
                "stopping_needs_release": false, "writable": true
            }))
            .expect("a control")
        };
        let controls = [
            control("lpc/nct6779d/control/0"),
            control("lpc/nct6779d/control/1"),
            control("lpc/nct6779d/control/2"),
            control("gpu/nvidia/0/cooler/0"),
        ];
        let rows = rows_of(&controls, &|_, at| at == 0 || at == 2);
        let said: Vec<(&str, usize, bool)> = rows
            .iter()
            .map(|row| (row.control.id.as_str(), row.at, row.quiet))
            .collect();
        assert_eq!(
            said,
            [
                ("lpc/nct6779d/control/1", 1, false),
                ("gpu/nvidia/0/cooler/0", 3, false),
                ("lpc/nct6779d/control/0", 0, true),
                ("lpc/nct6779d/control/2", 2, true),
            ]
        );
    }

    #[test]
    fn what_an_opened_row_draws_of_its_hour() {
        let speech = crate::words::Speech::new(crate::words::locale::Locale::restore(
            Some("de"),
            None,
            "de-DE",
        ));
        let recorded = record(vec![
            (FAN, flat(30, Some(900.0))),
            (DUTY, flat(30, Some(45.0))),
        ]);
        let kept = |id: &str| recorded.readings(id);
        // Its duty and its speed, for a board output.
        let hours = hours_of(&traces(), &kept, &*speech);
        assert_eq!(hours.duty.map(|chart| chart.runs.len()), Some(1));
        assert_eq!(hours.speed.map(|chart| chart.runs.len()), Some(1));
        // Its speed alone, for a device's cooler with a tachometer.
        let cooler = Traces {
            duty: None,
            ..traces()
        };
        let hours = hours_of(&cooler, &kept, &*speech);
        assert!(hours.duty.is_none() && hours.speed.is_some());
        // Nothing at all for an output with neither.
        assert_eq!(
            hours_of(&Traces::default(), &kept, &*speech),
            Hours::default()
        );
        // Where the duty is kept: the board output's duty sensor, where the
        // layout reports it.
        let sensors: Vec<SensorInfo> = serde_json::from_value(serde_json::json!([
            { "id": DUTY, "kind": "load", "name": "Fan 5 output" }
        ]))
        .expect("sensors");
        let board: ControlInfo = serde_json::from_value(serde_json::json!({
            "id": "lpc/nct6779d/control/4", "name": "Fan 5", "min_duty": 0.0,
            "supports_zero": true, "stopping_needs_release": false, "writable": true
        }))
        .expect("a control");
        assert_eq!(traces_of(&board, &sensors, Some(FAN.to_owned())), traces());
        assert_eq!(traces_of(&board, &[], None), Traces::default());
    }
}
