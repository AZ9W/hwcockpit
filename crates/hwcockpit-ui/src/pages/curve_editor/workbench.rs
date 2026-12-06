// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the curve editor's page works out for itself: where the operating
//! point stands, what the plot
//! marks as target and actual with the band of the hysteresis
//! (ADR-0120), which curve the page opens on, what the question after a
//! stored document says, why applying is refused, what the question before
//! storing says, and how the outputs are offered for a preview.
//!
//! [`recent_values`] is here for a custom sensor worked out in the window,
//! and [`source_name`] and [`start_of`], which a new curve is named and
//! started by; the page asks them where it makes curves (`source_name`,
//! `create` in `curve_editor.rs`).

use std::collections::BTreeMap;

use hwcockpit_config::{Config, CurveDef, CustomSensor, Issue, Mode};
use hwcockpit_ipc::{ControlInfo, SensorInfo};

use super::plotting::as_drawn;
use crate::charts::history::Readings;
use crate::curves::derivations::held_at;
use crate::curves::math::{in_rpm, output_at};
use crate::curves::shape::{Against, Shaping, effective, effective_rpm};
use crate::words::Words;

/// A point on the plot: a temperature, and what the curve answers there
/// (`Marked`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Marked {
    pub(crate) celsius: f64,
    pub(crate) percent: f64,
}

/// Where the readings of the operating point come from (`Reads`): the
/// temperature a sensor stands at now, and the duty the service reports for
/// an output the curve drives.
pub(crate) struct Reads<'a> {
    pub(crate) celsius: &'a dyn Fn(&str) -> Option<f64>,
    pub(crate) driven: &'a dyn Fn(&str) -> Option<f64>,
}

/// Where a curve is being run right now: on its line for
/// a curve that answers a temperature, at the output's duty for a trigger
/// and an auto curve.
pub(crate) fn operating_point(
    curve: Option<&CurveDef>,
    by: &Shaping,
    reads: &Reads<'_>,
) -> Option<Marked> {
    let curve = curve?;
    let celsius = (reads.celsius)(curve.sensor()?)?;
    if matches!(curve, CurveDef::Trigger { .. } | CurveDef::Auto { .. }) {
        let driven = (reads.driven)(curve.id())?;
        let percent = as_drawn(driven, Some(curve), by)?;
        return Some(Marked { celsius, percent });
    }
    let value = output_at(curve, celsius)?;
    let percent = if in_rpm(Some(curve)) {
        effective_rpm(value, by)?
    } else {
        effective(value, by)
    };
    Some(Marked { celsius, percent })
}

/// The point the plot marks: on the previewed line in a
/// preview, none for a trigger or an auto curve there.
pub(crate) fn marked_point(
    curve: Option<&CurveDef>,
    now: Option<Marked>,
    against: &Against,
    reads: &Reads<'_>,
) -> Option<Marked> {
    if against.preview.is_none() {
        return now;
    }
    if matches!(
        curve,
        Some(CurveDef::Trigger { .. } | CurveDef::Auto { .. })
    ) {
        return None;
    }
    operating_point(curve, &against.shape, reads)
}

/// What the frame says one output gets this cycle (`Applied`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Applied {
    pub(crate) control: String,
    /// In percent; none where the output is with its board.
    pub(crate) duty: Option<f64>,
    /// The frame's reason.
    pub(crate) reason: String,
    /// The temperature the output's curve holds, where the frame lists one.
    pub(crate) held: Option<f64>,
}

/// What an output gets, read off the frame by its place.
pub(crate) fn applied_to(
    control: Option<&str>,
    controls: &[ControlInfo],
    frame: Option<&[(Option<f32>, String)]>,
    held: &BTreeMap<usize, f64>,
) -> Option<Applied> {
    let control = control.filter(|control| !control.is_empty())?;
    let at = controls.iter().position(|each| each.id == control)?;
    let (duty, reason) = frame?.get(at)?;
    Some(Applied {
        control: control.to_owned(),
        duty: duty.map(f64::from),
        reason: reason.clone(),
        held: held_at(held, Some(at)),
    })
}

/// The output whose actual duty the plot marks: the
/// previewed one, else the first follower.
pub(crate) fn marked_output<'a>(previewed: &'a str, following: &'a [String]) -> Option<&'a str> {
    if previewed.is_empty() {
        following.first().map(String::as_str)
    } else {
        Some(previewed)
    }
}

/// Whether what the service runs for this curve and output is not yet what
/// the draft says.
pub(crate) fn unapplied_for(
    curve: &str,
    control: &str,
    draft: Option<&Config>,
    saved: Option<&Config>,
) -> bool {
    let (Some(draft), Some(saved)) = (draft, saved) else {
        return false;
    };
    let curve_in = |config: &Config| {
        config
            .curves
            .iter()
            .find(|each| each.id() == curve)
            .cloned()
    };
    let assigned = |config: &Config| -> Option<Mode> {
        config
            .profiles
            .iter()
            .find(|profile| Some(&profile.id) == config.active_profile.as_ref())
            .and_then(|profile| profile.assignments.get(control).cloned())
    };
    curve_in(draft) != curve_in(saved)
        || draft.controls.get(control) != saved.controls.get(control)
        || assigned(draft) != assigned(saved)
}

/// The hysteresis band around the temperature a curve holds (`Band`,
/// ADR-0120).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Band {
    pub(crate) held: f64,
    pub(crate) from: f64,
    pub(crate) to: f64,
    pub(crate) room: f64,
}

/// The band around a held temperature for a reading inside it:
/// none for a kind without such a hysteresis, or one of nought.
pub(crate) fn band_of(curve: &CurveDef, held: f64, reading: f64) -> Option<Band> {
    let (hysteresis, ends): (_, Vec<f64>) = match curve {
        CurveDef::Graph {
            hysteresis, points, ..
        } => (
            hysteresis,
            points
                .iter()
                .map(|point| f64::from(point.celsius))
                .collect(),
        ),
        CurveDef::Linear {
            hysteresis,
            min_celsius,
            max_celsius,
            ..
        } => (
            hysteresis,
            vec![f64::from(*min_celsius), f64::from(*max_celsius)],
        ),
        _ => return None,
    };
    let width = f64::from(hysteresis.celsius);
    if width.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) || !held.is_finite() {
        return None;
    }
    let mut from = held - width;
    let mut to = held + width;
    if hysteresis.ignore_at_limits && !ends.is_empty() {
        from = from.max(ends.iter().copied().fold(f64::INFINITY, f64::min));
        to = to.min(ends.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    }
    if from.partial_cmp(&to) != Some(std::cmp::Ordering::Less) {
        return None;
    }
    Some(Band {
        held,
        from,
        to,
        room: (to - reading).min(reading - from).max(0.0),
    })
}

/// What the plot marks at the current reading (`Marks`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Marks {
    pub(crate) celsius: f64,
    pub(crate) target: Option<f64>,
    pub(crate) actual: Option<f64>,
    pub(crate) why: Option<String>,
    /// The sentence behind `why`, in the label's tip: only for
    /// a reason of the service's own.
    pub(crate) why_long: Option<String>,
    pub(crate) band: Option<Band>,
}

/// What the marks are read against (`MarkContext`).
pub(crate) struct MarkContext<'a> {
    pub(crate) by: &'a Shaping,
    pub(crate) follows: bool,
    pub(crate) unapplied: bool,
    pub(crate) tolerance: f64,
}

/// The two marks of the plot.
///
/// The sentence behind the label's reason is the label's tip
/// (`curve_plot.rs`).
pub(crate) fn marks_of(
    curve: Option<&CurveDef>,
    marked: Option<Marked>,
    applied: Option<&Applied>,
    context: &MarkContext<'_>,
    words: &dyn Words,
) -> Option<Marks> {
    let (curve, marked) = (curve?, marked?);
    if matches!(curve, CurveDef::Trigger { .. } | CurveDef::Auto { .. }) {
        return Some(Marks {
            celsius: marked.celsius,
            target: None,
            actual: Some(marked.percent),
            why: None,
            why_long: None,
            band: None,
        });
    }
    if let Some(held) = held_marks(curve, marked, applied, context, words) {
        return Some(held);
    }
    let plain = Marks {
        celsius: marked.celsius,
        target: Some(marked.percent),
        actual: None,
        why: None,
        why_long: None,
        band: None,
    };
    let Some(applied) = applied else {
        return Some(plain);
    };
    let Some(duty) = applied.duty else {
        let (why, why_long) = apart(applied, context, words);
        return Some(Marks {
            why: Some(why),
            why_long,
            ..plain
        });
    };
    let Some(actual) = as_drawn(duty, Some(curve), context.by) else {
        return Some(plain);
    };
    let (why, why_long) = if (actual - marked.percent).abs() > context.tolerance {
        let (why, why_long) = apart(applied, context, words);
        (Some(why), why_long)
    } else {
        (None, None)
    };
    Some(Marks {
        actual: Some(actual),
        why,
        why_long,
        ..plain
    })
}

/// The marks where the frame says which temperature the curve holds
/// (ADR-0120).
fn held_marks(
    curve: &CurveDef,
    marked: Marked,
    applied: Option<&Applied>,
    context: &MarkContext<'_>,
    words: &dyn Words,
) -> Option<Marks> {
    let applied = applied?;
    let held = applied.held?;
    let duty = applied.duty?;
    if applied.reason != "curve" || !context.follows || context.unapplied {
        return None;
    }
    let band = band_of(curve, held, marked.celsius)?;
    let target = operating_point(
        Some(curve),
        context.by,
        &Reads {
            celsius: &|_| Some(held),
            driven: &|_| None,
        },
    )?;
    let actual = as_drawn(duty, Some(curve), context.by);
    let together = actual.is_none_or(|actual| (actual - target.percent).abs() <= context.tolerance);
    Some(Marks {
        celsius: marked.celsius,
        target: Some(target.percent),
        actual,
        why: (!together).then(|| words.actual_held_and_ramps().to_owned()),
        why_long: None,
        band: Some(band),
    })
}

/// Why the output gets something other than the curve asks for, and the
/// sentence behind it where the reason is the service's (`apart`).
fn apart(
    applied: &Applied,
    context: &MarkContext<'_>,
    words: &dyn Words,
) -> (String, Option<String>) {
    if applied.reason == "curve" {
        let why = if context.unapplied {
            words.actual_unapplied()
        } else if context.follows {
            words.actual_lags()
        } else {
            words.actual_other_curve()
        }
        .to_owned();
        return (why, None);
    }
    (
        words.reason(&applied.reason, applied.duty, &applied.control),
        words.reason_why(&applied.reason, applied.duty, &applied.control),
    )
}

/// The curve that takes the workbench after one at `at` was deleted:
/// the one that moved up into its place, or the one before
/// it where it was the last.
pub(crate) fn neighbour_of(left: &[&CurveDef], at: usize) -> Option<String> {
    left.get(at.min(left.len().checked_sub(1)?))
        .map(|curve| curve.id().to_owned())
}

/// The curve the page opens on where nothing is on the workbench:
/// the first an output follows, else the first.
pub(crate) fn opening_curve_of(
    curves: &[&CurveDef],
    follows: impl Fn(&str) -> Vec<String>,
) -> Option<String> {
    curves
        .iter()
        .find(|curve| !follows(curve.id()).is_empty())
        .or_else(|| curves.first())
        .map(|curve| curve.id().to_owned())
}

/// The heading of the question after a store, which is only asked where the
/// store is heard (ADR-0242): the curve on the workbench, named where
/// an output of the running profile follows it (`in_force`); nothing where
/// it does not or nothing stands there - a store heard through another
/// curve, an output taken off its last curve, a custom sensor -, and the
/// question is the general one.
pub(crate) fn kept_of(name: Option<&str>, in_force: bool, words: &dyn Words) -> Option<String> {
    name.filter(|_| in_force).map(|name| words.curve_kept(name))
}

/// Why applying is not offered: no service, or no right.
pub(crate) fn refusal_of(stale: bool, may_operate: bool, words: &dyn Words) -> Option<String> {
    if stale {
        Some(words.no_service_edit().to_owned())
    } else if may_operate {
        None
    } else {
        Some(words.save_problem("unauthorized"))
    }
}

/// What the question before storing says under its heading:
/// each finding, then the sentence that puts them in
/// their place.
pub(crate) fn warning_body_of(warnings: Option<&[Issue]>, words: &dyn Words) -> String {
    warnings
        .unwrap_or_default()
        .iter()
        .map(|each| words.curve_warning(each))
        .chain(std::iter::once(words.curve_warning_body().to_owned()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// One output, as the choice of a preview offers it (`PreviewOption`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreviewOption {
    pub(crate) id: String,
    pub(crate) label: String,
}

/// Every output of this machine, as the choice of a preview offers it
/// (ADR-0111).
pub(crate) fn preview_options_of(
    controls: &[ControlInfo],
    following: &[String],
    named: impl Fn(&ControlInfo) -> String,
    words: &dyn Words,
) -> Vec<PreviewOption> {
    controls
        .iter()
        .map(|control| PreviewOption {
            id: control.id.clone(),
            label: words.preview_option(
                &named(control),
                following.contains(&control.id),
                control.writable,
            ),
        })
        .collect()
}

/// The readings of one sensor the window holds for the last `seconds`, for
/// a time average worked out in the window: counted back
/// from the last cycle on record, not from the clock - the record is what
/// was received. Empty where the record keeps nothing of it. The hour is
/// read in place; only the readings of the window are copied out.
pub(crate) fn recent_values(hour: Readings<'_>, seconds: f64) -> Vec<f64> {
    let Some(last) = hour.moments.last().copied() else {
        return Vec::new();
    };
    hour.iter()
        .zip(hour.moments)
        .filter_map(|(value, at)| value.filter(|_| *at > last - seconds))
        .collect()
}

/// What a curve made for one sensor is called to begin with:
/// the custom sensor's name, or the layout's; nothing where neither knows
/// the sensor or a custom sensor has not been named yet - the end of the
/// identifier, as the heading of a curve, is a name nobody chose.
pub(crate) fn source_name(
    id: Option<&str>,
    custom: &[CustomSensor],
    sensors: &[SensorInfo],
) -> Option<String> {
    let id = id.filter(|id| !id.is_empty())?;
    let name = match custom.iter().find(|each| each.id() == id) {
        Some(own) => own.name().to_owned(),
        None => sensors.iter().find(|each| each.id == id)?.name.clone(),
    };
    (!name.is_empty()).then_some(name)
}

/// What a new curve of one kind starts on: a sensor, an output, or neither
/// (`Start`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Start {
    pub(crate) sensor: Option<String>,
    pub(crate) control: Option<String>,
}

/// What a new curve of a kind starts on: the leading sensor for
/// the kinds that read one, the first output this machine offers for a sync
/// curve - a curve that does not exist yet drives nothing -, neither for a
/// fixed duty and a mix.
pub(crate) fn start_of(into: &str, leading: Option<String>, controls: &[ControlInfo]) -> Start {
    Start {
        sensor: (!matches!(into, "flat" | "mix" | "sync"))
            .then_some(leading)
            .flatten(),
        control: (into == "sync").then(|| super::retyping::first_other_control(controls, &[])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curves::shape::nothing;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(None, None, "de-DE"))
    }

    fn graph(hysteresis: f32, ignore: bool) -> CurveDef {
        serde_json::from_value(serde_json::json!({
            "type": "graph", "id": "g", "name": "CPU", "profile": "p", "sensor": "s",
            "points": [[30, 20], [70, 60]],
            "hysteresis": { "celsius": hysteresis, "ignore_at_limits": ignore }
        }))
        .expect("a graph")
    }

    fn reads(celsius: Option<f64>) -> (impl Fn(&str) -> Option<f64>, impl Fn(&str) -> Option<f64>) {
        (move |_: &str| celsius, |_: &str| Some(55.0))
    }

    fn context(shape: &Shaping) -> MarkContext<'_> {
        MarkContext {
            by: shape,
            follows: true,
            unapplied: false,
            tolerance: 0.5,
        }
    }

    /// The operating point on the line, shaped by the
    /// control; nothing without a reading.
    #[test]
    fn the_operating_point_stands_on_the_line() {
        let curve = graph(0.0, true);
        let shape = Shaping {
            minimum: 30.0,
            ..nothing()
        };
        let (celsius, driven) = reads(Some(40.0));
        let now = operating_point(
            Some(&curve),
            &shape,
            &Reads {
                celsius: &celsius,
                driven: &driven,
            },
        );
        assert_eq!(
            now,
            Some(Marked {
                celsius: 40.0,
                percent: 30.0
            })
        );
        let (none, driven) = reads(None);
        assert_eq!(
            operating_point(
                Some(&curve),
                &shape,
                &Reads {
                    celsius: &none,
                    driven: &driven
                }
            ),
            None
        );
    }

    /// Target and actual: one where they agree, the frame's reason where
    /// the output gets something else, the lag where the curve's own duty
    /// differs.
    #[test]
    fn target_and_actual_say_why_they_part() {
        let speech = speech();
        let curve = graph(0.0, true);
        let shape = nothing();
        let marked = Some(Marked {
            celsius: 50.0,
            percent: 40.0,
        });
        let applied = |duty: f64, reason: &str| Applied {
            control: "fan/1".to_owned(),
            duty: Some(duty),
            reason: reason.to_owned(),
            held: None,
        };
        let same = marks_of(
            Some(&curve),
            marked,
            Some(&applied(40.2, "curve")),
            &context(&shape),
            &*speech,
        )
        .expect("marks");
        assert_eq!(same.why, None);
        let lagging = marks_of(
            Some(&curve),
            marked,
            Some(&applied(47.0, "curve")),
            &context(&shape),
            &*speech,
        )
        .expect("marks");
        assert_eq!(lagging.why.as_deref(), Some(speech.actual_lags()));
        let emergency = marks_of(
            Some(&curve),
            marked,
            Some(&applied(100.0, "emergency")),
            &context(&shape),
            &*speech,
        )
        .expect("marks");
        assert!(emergency.why.is_some());
        assert_eq!(emergency.actual, Some(100.0));
    }

    /// The band of the hysteresis (ADR-0120): the target at the held
    /// temperature, the room to the nearer edge, the band stopped at an end
    /// the curve skips its hysteresis past.
    #[test]
    fn the_band_stands_around_the_held_temperature() {
        let band = band_of(&graph(4.0, false), 45.0, 46.0).expect("a band");
        assert_eq!(
            band,
            Band {
                held: 45.0,
                from: 41.0,
                to: 49.0,
                room: 3.0
            }
        );
        let ends = band_of(&graph(4.0, true), 68.0, 68.0).expect("a band");
        assert!((ends.to - 70.0).abs() < f64::EPSILON);
        assert_eq!(band_of(&graph(0.0, false), 45.0, 46.0), None);
        let speech = speech();
        let shape = nothing();
        let held = Applied {
            control: "fan/1".to_owned(),
            duty: Some(35.0),
            reason: "curve".to_owned(),
            held: Some(45.0),
        };
        let marks = marks_of(
            Some(&graph(4.0, false)),
            Some(Marked {
                celsius: 46.0,
                percent: 36.0,
            }),
            Some(&held),
            &context(&shape),
            &*speech,
        )
        .expect("marks");
        assert_eq!(marks.target, Some(35.0));
        assert_eq!(marks.why, None);
        assert!(marks.band.is_some());
    }

    #[test]
    fn the_question_after_a_store_names_the_curve() {
        let speech = speech();
        assert_eq!(
            kept_of(Some("CPU"), true, &*speech).as_deref(),
            Some("Kurve „CPU“ ist aktiv – behalten?")
        );
        assert_eq!(kept_of(Some("CPU"), false, &*speech), None);
        assert_eq!(kept_of(None, true, &*speech), None);
    }

    #[test]
    fn the_page_opens_on_the_curve_at_work() {
        let first = graph(0.0, true);
        let mut second = graph(0.0, true);
        second.set_id("h");
        let curves = [&first, &second];
        let follows = |id: &str| {
            if id == "h" {
                vec!["fan/1".to_owned()]
            } else {
                Vec::new()
            }
        };
        assert_eq!(opening_curve_of(&curves, follows).as_deref(), Some("h"));
        assert_eq!(
            opening_curve_of(&curves, |_| Vec::new()).as_deref(),
            Some("g")
        );
        assert_eq!(opening_curve_of(&[], |_| Vec::new()), None);
        assert_eq!(neighbour_of(&curves, 5).as_deref(), Some("h"));
    }

    #[test]
    fn applying_is_refused_for_want_of_a_service_then_of_a_right() {
        let speech = speech();
        assert_eq!(
            refusal_of(true, true, &*speech).as_deref(),
            Some(speech.no_service_edit())
        );
        assert!(refusal_of(false, false, &*speech).is_some());
        assert_eq!(refusal_of(false, true, &*speech), None);
        assert!(warning_body_of(None, &*speech).ends_with(speech.curve_warning_body()));
    }

    /// The readings within the window, counted back
    /// from the last on record, gaps left out.
    #[test]
    fn the_recent_readings_are_the_window_s() {
        let t = [100.0, 101.0, 102.0, 103.0];
        let values = [Some(1.0), Some(2.0), None, Some(4.0)];
        assert_eq!(recent_values(Readings::given(&t, &values), 2.5), [2.0, 4.0]);
        assert_eq!(recent_values(Readings::given(&[], &[]), 10.0).len(), 0);
    }

    /// The readings of the window read from
    /// the record in place are those read from a copy of the hour, as the
    /// page took one for every look at a time average, up to three times a
    /// frame - and a copy with one reading of the window changed gives
    /// another, so the hour was read at all.
    #[test]
    fn the_recent_readings_read_in_place_are_those_of_a_copy() {
        use crate::charts::history::{Copied, recorded};
        let ids = ["lpc/nct6798d/temp/1", "nowhere"];
        let record = recorded(&ids[..1], 50, &|_, second| {
            (second % 6 != 3).then(|| 40.0 + f64::from(second) * 0.25)
        });
        let copied = Copied::of(&record, &ids);
        for id in ids {
            for seconds in [0.5, 10.0, 30.0, 3600.0] {
                let read = recent_values(record.readings(id), seconds);
                assert_eq!(read, recent_values(copied.readings(id), seconds), "{id}");
            }
        }
        // The last ten seconds, the one gap among them left out.
        let read = recent_values(record.readings(ids[0]), 10.0);
        assert_eq!(read.len(), 9);
        let changed = copied.clone().with(ids[0], 45, Some(99.0));
        assert_ne!(read, recent_values(changed.readings(ids[0]), 10.0));
    }

    /// On fixtures of their own: the slope from
    /// 20 % at 30 °C over 50 % at 50 °C to 100 % at 70 °C, a trigger, a
    /// fixed duty.
    mod cases {
        use std::cell::RefCell;

        use serde_json::{Value, json};

        use super::*;
        use crate::curves::fixtures::{a_calibration, a_config, a_control, a_sensor};

        const SENSOR: &str = "lpc/nct6798d/temp/0";

        fn graph_json(parts: Value) -> Value {
            let mut graph = json!({
                "type": "graph", "id": "quiet", "name": "Leise", "profile": "p1",
                "sensor": SENSOR, "points": [[30, 20], [50, 50], [70, 100]],
                "hysteresis": { "celsius": 0, "ignore_at_limits": true }
            });
            if let (Some(base), Value::Object(parts)) = (graph.as_object_mut(), parts) {
                base.extend(parts);
            }
            graph
        }

        /// The slope, with `parts` laid over it.
        fn a_graph(parts: Value) -> CurveDef {
            serde_json::from_value(graph_json(parts)).expect("a graph")
        }

        fn trigger() -> CurveDef {
            serde_json::from_value(json!({
                "type": "trigger", "id": "t", "name": "T", "profile": "p1", "sensor": SENSOR,
                "idle_celsius": 45, "load_celsius": 65, "idle_percent": 25,
                "load_percent": 80, "hold_s": 20
            }))
            .expect("a trigger")
        }

        fn auto() -> CurveDef {
            serde_json::from_value(json!({
                "type": "auto", "id": "a", "name": "A", "profile": "p1", "sensor": SENSOR,
                "target_celsius": 55, "deadband": 3, "step_per_s": 2,
                "min_percent": 20, "max_percent": 90
            }))
            .expect("an auto curve")
        }

        fn flat() -> CurveDef {
            serde_json::from_value(json!({
                "type": "flat", "id": "half", "name": "Halb", "profile": "p1", "percent": 45
            }))
            .expect("a fixed duty")
        }

        /// The slope with a hysteresis of 3 K, kept past its ends as well.
        fn held_graph() -> CurveDef {
            a_graph(json!({ "hysteresis": { "celsius": 3, "ignore_at_limits": false } }))
        }

        type Read = Box<dyn Fn(&str) -> Option<f64>>;

        /// Readings that answer `celsius` for every sensor and `driven` for
        /// every curve (`reading`).
        struct Reading(Read, Read);

        impl Reading {
            fn reads(&self) -> Reads<'_> {
                Reads {
                    celsius: &*self.0,
                    driven: &*self.1,
                }
            }
        }

        fn reading(celsius: Option<f64>, driven: Option<f64>) -> Reading {
            Reading(Box::new(move |_| celsius), Box::new(move |_| driven))
        }

        fn at(celsius: f64, percent: f64) -> Marked {
            Marked { celsius, percent }
        }

        fn with_minimum(minimum: f64) -> Shaping {
            Shaping {
                minimum,
                ..nothing()
            }
        }

        fn measured() -> Shaping {
            Shaping {
                profile: Some(a_calibration(json!({}))),
                ..nothing()
            }
        }

        /// A follower whose draft is what the service runs, on a duty axis.
        fn follower(by: &Shaping) -> MarkContext<'_> {
            MarkContext {
                by,
                follows: true,
                unapplied: false,
                tolerance: 0.5,
            }
        }

        fn applied(control: &str, duty: Option<f64>, reason: &str, held: Option<f64>) -> Applied {
            Applied {
                control: control.to_owned(),
                duty,
                reason: reason.to_owned(),
                held,
            }
        }

        /// The frame's row for the output: its curve holds 44 °C, which is
        /// 41 %.
        fn holding() -> Applied {
            applied("pwm/0", Some(41.0), "curve", Some(44.0))
        }

        fn frame(rows: &[(f32, &str)]) -> Vec<(Option<f32>, String)> {
            rows.iter()
                .map(|(duty, reason)| (Some(*duty), (*reason).to_owned()))
                .collect()
        }

        // where the operating point stands

        #[test]
        fn marks_nothing_for_a_curve_that_reads_no_sensor_or_no_curve() {
            let reads = reading(Some(40.0), None);
            assert_eq!(
                operating_point(Some(&flat()), &nothing(), &reads.reads()),
                None
            );
            assert_eq!(operating_point(None, &nothing(), &reads.reads()), None);
        }

        #[test]
        fn asks_the_curve_s_own_sensor_and_the_outputs_of_the_curve_itself() {
            let asked = RefCell::new(Vec::new());
            let celsius = |sensor: &str| {
                asked.borrow_mut().push(sensor.to_owned());
                Some(50.0)
            };
            let driven = |curve: &str| {
                asked.borrow_mut().push(curve.to_owned());
                Some(60.0)
            };
            operating_point(
                Some(&trigger()),
                &nothing(),
                &Reads {
                    celsius: &celsius,
                    driven: &driven,
                },
            );
            assert_eq!(asked.into_inner(), [SENSOR, "t"]);
        }

        #[test]
        fn takes_a_trigger_s_duty_from_the_output_and_shapes_it_no_second_time() {
            // The minimum of 70 is already in the 50 the output runs.
            assert_eq!(
                operating_point(
                    Some(&trigger()),
                    &with_minimum(70.0),
                    &reading(Some(50.0), Some(50.0)).reads()
                ),
                Some(at(50.0, 50.0))
            );
            // No output running it, no point.
            assert_eq!(
                operating_point(
                    Some(&trigger()),
                    &nothing(),
                    &reading(Some(50.0), None).reads()
                ),
                None
            );
        }

        #[test]
        fn draws_a_speed_curve_s_point_as_the_speed_and_none_without_a_measurement() {
            let rpm = a_graph(json!({ "output": "rpm", "points": [[30, 600], [70, 1400]] }));
            // 50 °C asks for 1000 rpm, which the measured fan can run as it is.
            assert_eq!(effective_rpm(1000.0, &measured()), Some(1000.0));
            assert_eq!(
                operating_point(Some(&rpm), &measured(), &reading(Some(50.0), None).reads()),
                Some(at(50.0, 1000.0))
            );
            // Unmeasured, no speed can be shaped - and no point is put anywhere.
            assert_eq!(
                operating_point(Some(&rpm), &nothing(), &reading(Some(50.0), None).reads()),
                None
            );
        }

        // the point the plot marks

        #[test]
        fn is_the_point_in_force_while_there_is_no_preview() {
            let against = Against {
                shape: with_minimum(40.0),
                preview: None,
            };
            let now = at(40.0, 35.0);
            assert_eq!(
                marked_point(
                    Some(&a_graph(json!({}))),
                    Some(now),
                    &against,
                    &reading(Some(40.0), None).reads()
                ),
                Some(now)
            );
        }

        #[test]
        fn is_on_the_previewed_line_in_a_preview() {
            let against = Against {
                shape: with_minimum(40.0),
                preview: Some("pwm/1".to_owned()),
            };
            assert_eq!(
                marked_point(
                    Some(&a_graph(json!({}))),
                    Some(at(40.0, 35.0)),
                    &against,
                    &reading(Some(40.0), None).reads()
                ),
                Some(at(40.0, 40.0))
            );
        }

        #[test]
        fn is_none_for_a_trigger_or_an_auto_curve_in_a_preview() {
            // That duty is another fan's.
            let against = Against {
                shape: nothing(),
                preview: Some("pwm/1".to_owned()),
            };
            let reads = reading(Some(50.0), Some(50.0));
            for curve in [trigger(), auto()] {
                assert_eq!(
                    marked_point(Some(&curve), Some(at(40.0, 35.0)), &against, &reads.reads()),
                    None,
                    "{}",
                    curve.id()
                );
            }
        }

        // target and actual on the plot

        #[test]
        fn marks_the_target_alone_where_no_output_is_read() {
            let speech = speech();
            let shape = nothing();
            assert_eq!(
                marks_of(
                    Some(&a_graph(json!({}))),
                    Some(at(40.0, 35.0)),
                    None,
                    &follower(&shape),
                    &*speech
                ),
                Some(Marks {
                    celsius: 40.0,
                    target: Some(35.0),
                    actual: None,
                    why: None,
                    why_long: None,
                    band: None,
                })
            );
        }

        #[test]
        fn has_no_actual_mark_for_an_output_with_its_board_and_says_where_it_is() {
            let speech = speech();
            let shape = nothing();
            let control = "lpc/nct6798d/pwm/0";
            let marks = marks_of(
                Some(&a_graph(json!({}))),
                Some(at(40.0, 35.0)),
                Some(&applied(control, None, "hardware", None)),
                &follower(&shape),
                &*speech,
            )
            .expect("marks");
            assert_eq!(marks.actual, None);
            assert_eq!(marks.why, Some(speech.reason("hardware", None, control)));
        }

        #[test]
        fn explains_a_curve_s_own_duty_that_lags_is_not_applied_yet_or_is_another_curve_s() {
            let speech = speech();
            let shape = nothing();
            let graph = a_graph(json!({}));
            let off = applied("pwm/0", Some(50.0), "curve", None);
            let why = |context: &MarkContext<'_>| {
                marks_of(
                    Some(&graph),
                    Some(at(40.0, 35.0)),
                    Some(&off),
                    context,
                    &*speech,
                )
                .expect("marks")
            };
            assert_eq!(
                why(&follower(&shape)).why.as_deref(),
                Some(speech.actual_lags())
            );
            let unapplied = MarkContext {
                unapplied: true,
                ..follower(&shape)
            };
            assert_eq!(
                why(&unapplied).why.as_deref(),
                Some(speech.actual_unapplied())
            );
            let other = MarkContext {
                follows: false,
                ..follower(&shape)
            };
            assert_eq!(
                why(&other).why.as_deref(),
                Some(speech.actual_other_curve())
            );
            // The frame's "Kurve" explains nothing about why the two part.
            assert_eq!(why(&follower(&shape)).why_long, None);
        }

        #[test]
        fn marks_a_trigger_s_point_as_the_actual_alone() {
            // It has no target to compute.
            let speech = speech();
            let shape = nothing();
            assert_eq!(
                marks_of(
                    Some(&trigger()),
                    Some(at(40.0, 35.0)),
                    None,
                    &follower(&shape),
                    &*speech
                ),
                Some(Marks {
                    celsius: 40.0,
                    target: None,
                    actual: Some(35.0),
                    why: None,
                    why_long: None,
                    band: None,
                })
            );
        }

        #[test]
        fn puts_no_actual_on_an_axis_of_revolutions_without_a_calibration() {
            let speech = speech();
            let rpm = a_graph(json!({ "output": "rpm" }));
            let shape = nothing();
            let sixty = applied("pwm/0", Some(60.0), "curve", None);
            let marks = marks_of(
                Some(&rpm),
                Some(at(40.0, 35.0)),
                Some(&sixty),
                &follower(&shape),
                &*speech,
            )
            .expect("marks");
            assert_eq!(marks.target, Some(35.0));
            assert_eq!(marks.actual, None);
            assert_eq!(marks.why, None);
            // With one, the duty is drawn as the speed it gives.
            let by = measured();
            let measured = marks_of(
                Some(&rpm),
                Some(at(40.0, 1000.0)),
                Some(&sixty),
                &MarkContext {
                    tolerance: 10.0,
                    ..follower(&by)
                },
                &*speech,
            )
            .expect("marks");
            assert_eq!(measured.actual, Some(1000.0));
            assert_eq!(measured.why, None);
        }

        #[test]
        fn is_nothing_without_a_point() {
            let speech = speech();
            let shape = nothing();
            assert_eq!(
                marks_of(
                    Some(&a_graph(json!({}))),
                    None,
                    None,
                    &follower(&shape),
                    &*speech
                ),
                None
            );
        }

        #[test]
        fn reads_any_reason_off_the_frame_by_the_output_s_place_in_the_layout() {
            let controls = [a_control("pwm/0", json!({})), a_control("pwm/1", json!({}))];
            let frame = frame(&[(50.0, "curve"), (100.0, "emergency")]);
            let none = BTreeMap::new();
            assert_eq!(
                applied_to(Some("pwm/1"), &controls, Some(&frame), &none),
                Some(applied("pwm/1", Some(100.0), "emergency", None))
            );
            assert_eq!(
                applied_to(Some("pwm/9"), &controls, Some(&frame), &none),
                None
            );
            assert_eq!(applied_to(None, &controls, Some(&frame), &none), None);
            assert_eq!(applied_to(Some("pwm/0"), &controls, None, &none), None);
        }

        #[test]
        fn reads_the_previewed_output_else_the_first_follower() {
            let followers =
                |ids: &[&str]| -> Vec<String> { ids.iter().map(|id| (*id).to_owned()).collect() };
            assert_eq!(
                marked_output("pwm/1", &followers(&["pwm/0"])),
                Some("pwm/1")
            );
            assert_eq!(
                marked_output("", &followers(&["pwm/0", "pwm/2"])),
                Some("pwm/0")
            );
            assert_eq!(marked_output("", &[]), None);
        }

        #[test]
        fn knows_a_change_the_service_does_not_run_yet_the_curve_the_output_the_assignment() {
            let stored = |curve: Value, assignment: Value| {
                a_config(json!({
                    "curves": [curve],
                    "profiles": [{ "id": "p1", "name": "p1",
                        "assignments": { "pwm/0": assignment } }],
                    "active_profile": "p1",
                }))
            };
            let following = json!({ "mode": "curve", "curve": "quiet" });
            let saved = stored(graph_json(json!({})), following.clone());
            assert!(!unapplied_for(
                "quiet",
                "pwm/0",
                Some(&saved.clone()),
                Some(&saved)
            ));
            let moved = stored(graph_json(json!({ "points": [[30, 25]] })), following);
            assert!(unapplied_for("quiet", "pwm/0", Some(&moved), Some(&saved)));
            let manual = stored(
                graph_json(json!({})),
                json!({ "mode": "manual", "percent": 40 }),
            );
            assert!(unapplied_for("quiet", "pwm/0", Some(&manual), Some(&saved)));
            assert!(!unapplied_for("quiet", "pwm/0", None, Some(&saved)));
        }

        // the band of the hysteresis on the plot (ADR-0120)

        #[test]
        fn says_how_far_the_reading_is_from_the_nearer_edge_either_way() {
            let room = |reading: f64| band_of(&held_graph(), 44.0, reading).map(|band| band.room);
            assert_eq!(room(46.0), Some(1.0));
            assert_eq!(room(41.5), Some(0.5));
            assert_eq!(room(44.0), Some(3.0));
            // A reading that has left the band has no room left, and none
            // below nought.
            assert_eq!(room(48.0), Some(0.0));
        }

        #[test]
        fn names_ramp_or_start_beside_the_hysteresis_where_the_output_still_gets_something_else() {
            let speech = speech();
            let shape = nothing();
            let marks = marks_of(
                Some(&held_graph()),
                Some(at(46.0, 44.0)),
                Some(&Applied {
                    duty: Some(60.0),
                    ..holding()
                }),
                &follower(&shape),
                &*speech,
            )
            .expect("marks");
            assert_eq!(marks.target, Some(41.0));
            assert_eq!(marks.actual, Some(60.0));
            assert_eq!(marks.why.as_deref(), Some(speech.actual_held_and_ramps()));
            assert_eq!(marks.band.map(|band| band.held), Some(44.0));
        }

        #[test]
        fn puts_the_target_through_the_shaping_the_line_is_drawn_with() {
            let speech = speech();
            let shape = with_minimum(45.0);
            let marks = marks_of(
                Some(&held_graph()),
                Some(at(46.0, 44.0)),
                Some(&Applied {
                    duty: Some(45.0),
                    ..holding()
                }),
                &follower(&shape),
                &*speech,
            )
            .expect("marks");
            assert_eq!(marks.target, Some(45.0));
            assert_eq!(marks.why, None);
        }

        #[test]
        fn reads_a_linear_curve_s_ends_and_hysteresis_the_same_way() {
            let speech = speech();
            let shape = nothing();
            let linear: CurveDef = serde_json::from_value(json!({
                "type": "linear", "id": "l", "name": "L", "profile": "p1", "sensor": SENSOR,
                "min_celsius": 40, "max_celsius": 80, "min_percent": 20, "max_percent": 100,
                "hysteresis": { "celsius": 2, "ignore_at_limits": true }
            }))
            .expect("a linear curve");
            assert_eq!(
                band_of(&linear, 79.0, 79.5),
                Some(Band {
                    held: 79.0,
                    from: 77.0,
                    to: 80.0,
                    room: 0.5
                })
            );
            let marks = marks_of(
                Some(&linear),
                Some(at(51.0, 42.0)),
                Some(&Applied {
                    held: Some(50.0),
                    duty: Some(40.0),
                    ..holding()
                }),
                &follower(&shape),
                &*speech,
            )
            .expect("marks");
            assert_eq!(marks.target, Some(40.0));
            assert_eq!(
                marks.band,
                Some(Band {
                    held: 50.0,
                    from: 48.0,
                    to: 52.0,
                    room: 1.0
                })
            );
        }

        #[test]
        fn draws_no_band_for_a_hysteresis_of_nought_or_a_kind_that_holds_no_temperature() {
            let speech = speech();
            let shape = nothing();
            let graph = a_graph(json!({}));
            assert_eq!(band_of(&graph, 44.0, 46.0), None);
            assert_eq!(band_of(&trigger(), 44.0, 46.0), None);
            assert_eq!(band_of(&flat(), 44.0, 46.0), None);
            // And the marks are today's: the target at the reading.
            let marks = marks_of(
                Some(&graph),
                Some(at(46.0, 44.0)),
                Some(&holding()),
                &follower(&shape),
                &*speech,
            )
            .expect("marks");
            assert_eq!(marks.target, Some(44.0));
            assert_eq!(marks.band, None);
        }

        #[test]
        fn keeps_today_s_marks_where_the_frame_names_no_held_temperature() {
            let speech = speech();
            let shape = nothing();
            let marks = marks_of(
                Some(&held_graph()),
                Some(at(46.0, 44.0)),
                Some(&applied("pwm/0", Some(41.0), "curve", None)),
                &follower(&shape),
                &*speech,
            )
            .expect("marks");
            assert_eq!(marks.target, Some(44.0));
            assert_eq!(marks.band, None);
            assert_eq!(marks.why.as_deref(), Some(speech.actual_lags()));
        }

        #[test]
        fn keeps_today_s_marks_where_what_the_service_runs_is_not_what_is_drawn() {
            let speech = speech();
            let shape = nothing();
            let curve = held_graph();
            let marks = |applied: &Applied, context: &MarkContext<'_>| {
                marks_of(
                    Some(&curve),
                    Some(at(46.0, 44.0)),
                    Some(applied),
                    context,
                    &*speech,
                )
                .expect("marks")
            };
            // A draft not applied yet: the held temperature is the stored
            // curve's.
            let unapplied = marks(
                &holding(),
                &MarkContext {
                    unapplied: true,
                    ..follower(&shape)
                },
            );
            assert_eq!(unapplied.band, None);
            assert_eq!(unapplied.target, Some(44.0));
            assert_eq!(unapplied.why.as_deref(), Some(speech.actual_unapplied()));
            // A preview against an output that follows another curve.
            let other = marks(
                &holding(),
                &MarkContext {
                    follows: false,
                    ..follower(&shape)
                },
            );
            assert_eq!(other.band, None);
            assert_eq!(other.why.as_deref(), Some(speech.actual_other_curve()));
            // An output that is not following its curve this cycle.
            let emergency = marks(
                &Applied {
                    duty: Some(100.0),
                    reason: "emergency".to_owned(),
                    ..holding()
                },
                &follower(&shape),
            );
            assert_eq!(emergency.band, None);
            assert_eq!(
                emergency.why,
                Some(speech.reason("emergency", Some(100.0), "pwm/0"))
            );
        }

        #[test]
        fn draws_the_band_on_an_axis_of_revolutions_through_the_calibration_and_none_without_one() {
            let speech = speech();
            let rpm = a_graph(json!({
                "output": "rpm", "points": [[30, 600], [70, 1400]],
                "hysteresis": { "celsius": 3, "ignore_at_limits": false }
            }));
            // Nobody measured the fan: there is no speed to put a target at,
            // at the held temperature as little as at the reading.
            let unmeasured = nothing();
            let marks = marks_of(
                Some(&rpm),
                Some(at(46.0, 920.0)),
                Some(&holding()),
                &follower(&unmeasured),
                &*speech,
            )
            .expect("marks");
            assert_eq!(marks.band, None);
            // Measured, the target is the speed the curve asks for at 44 °C,
            // as the calibration lets the fan have it.
            let by = measured();
            let marks = marks_of(
                Some(&rpm),
                Some(at(46.0, 920.0)),
                Some(&Applied {
                    duty: Some(60.0),
                    ..holding()
                }),
                &MarkContext {
                    tolerance: 10.0,
                    ..follower(&by)
                },
                &*speech,
            )
            .expect("marks");
            assert_eq!(marks.target, effective_rpm(880.0, &by));
            assert_eq!(
                marks.band,
                Some(Band {
                    held: 44.0,
                    from: 41.0,
                    to: 47.0,
                    room: 1.0
                })
            );
        }

        #[test]
        fn reads_the_held_temperature_off_the_frame_with_the_duty_by_the_output_s_place() {
            let controls = [a_control("pwm/0", json!({})), a_control("pwm/1", json!({}))];
            let frame = frame(&[(41.0, "curve"), (50.0, "curve")]);
            let held = BTreeMap::from([(1, 52.0)]);
            assert_eq!(
                applied_to(Some("pwm/1"), &controls, Some(&frame), &held),
                Some(applied("pwm/1", Some(50.0), "curve", Some(52.0)))
            );
            // An output the frame does not list holds what it reads.
            assert_eq!(
                applied_to(Some("pwm/0"), &controls, Some(&frame), &held),
                Some(applied("pwm/0", Some(41.0), "curve", None))
            );
        }

        // what a new curve is called after its sensor

        fn custom() -> Vec<CustomSensor> {
            serde_json::from_value(json!([
                { "id": "custom/both", "name": "Beide", "type": "time_average",
                  "sensor": SENSOR, "window_s": 30 },
                { "id": "custom/new", "name": "", "type": "time_average",
                  "sensor": SENSOR, "window_s": 30 },
            ]))
            .expect("custom sensors")
        }

        #[test]
        fn takes_the_draft_s_name_for_a_custom_sensor_and_the_layout_s_for_a_hardware_one() {
            let sensors = [a_sensor(SENSOR, "temperature", "CPU Package")];
            assert_eq!(
                source_name(Some("custom/both"), &custom(), &sensors).as_deref(),
                Some("Beide")
            );
            assert_eq!(
                source_name(Some(SENSOR), &custom(), &sensors).as_deref(),
                Some("CPU Package")
            );
        }

        #[test]
        fn has_none_for_a_sensor_nobody_named_nobody_knows_or_no_sensor() {
            // Not the end of the identifier: as the heading of a curve that
            // is a name nobody chose.
            let sensors = [a_sensor(SENSOR, "temperature", "CPU Package")];
            for id in [Some("custom/new"), Some("temp/gone"), Some(""), None] {
                assert_eq!(source_name(id, &custom(), &sensors), None, "{id:?}");
            }
        }

        // what a new curve starts on

        #[test]
        fn gives_the_leading_sensor_to_the_kinds_that_read_one() {
            let controls = [a_control("pwm/0", json!({})), a_control("pwm/1", json!({}))];
            for kind in ["graph", "linear", "trigger", "auto"] {
                assert_eq!(
                    start_of(kind, Some(SENSOR.to_owned()), &controls),
                    Start {
                        sensor: Some(SENSOR.to_owned()),
                        control: None,
                    },
                    "{kind}"
                );
            }
        }

        #[test]
        fn gives_none_to_a_fixed_duty_and_a_mix_and_the_first_output_to_a_sync_curve() {
            let controls = [a_control("pwm/0", json!({})), a_control("pwm/1", json!({}))];
            let neither = Start {
                sensor: None,
                control: None,
            };
            assert_eq!(
                start_of("flat", Some(SENSOR.to_owned()), &controls),
                neither
            );
            assert_eq!(start_of("mix", Some(SENSOR.to_owned()), &controls), neither);
            assert_eq!(
                start_of("sync", Some(SENSOR.to_owned()), &controls),
                Start {
                    sensor: None,
                    control: Some("pwm/0".to_owned()),
                }
            );
        }

        // where the workbench goes after a delete

        #[test]
        fn takes_the_curve_that_moved_up_or_the_one_before_where_the_last_went() {
            let (a, b) = (a_graph(json!({ "id": "a" })), a_graph(json!({ "id": "b" })));
            let left = [&a, &b];
            assert_eq!(neighbour_of(&left, 0).as_deref(), Some("a"));
            assert_eq!(neighbour_of(&left, 1).as_deref(), Some("b"));
            assert_eq!(neighbour_of(&left, 2).as_deref(), Some("b"));
        }

        #[test]
        fn is_empty_where_nothing_is_left() {
            assert_eq!(neighbour_of(&[], 0), None);
        }

        // the question after a stored document (ADR-0242)

        #[test]
        fn does_not_name_a_curve_as_active_that_sent_its_last_output_back_to_the_board() {
            // ADR-0190. Taken off under "Verwendet von" in the running
            // profile: the store is heard (`store_heard` in `outputs.rs`),
            // and the question is the general one - the curve itself drives
            // nothing any more.
            let speech = speech();
            assert_eq!(kept_of(Some("Leise"), false, &*speech), None);
            // An output still follows: the curve is active, as before.
            assert_eq!(
                kept_of(Some("Leise"), true, &*speech),
                Some(speech.curve_kept("Leise"))
            );
        }

        // the question before storing (ADR-0039)

        #[test]
        fn reads_out_each_finding_then_the_sentence_that_puts_them_in_their_place() {
            let speech = speech();
            let warning: Issue = serde_json::from_value(json!({
                "path": "curves[0]", "message": "curve falls while it gets warmer",
                "code": "curve_falls", "params": {}
            }))
            .expect("a finding");
            assert_eq!(
                warning_body_of(Some(std::slice::from_ref(&warning)), &*speech),
                format!(
                    "{} {}",
                    speech.curve_warning(&warning),
                    speech.curve_warning_body()
                )
            );
            assert_eq!(warning_body_of(None, &*speech), speech.curve_warning_body());
        }

        // the outputs offered for a preview (ADR-0111)

        #[test]
        fn offers_every_output_by_its_name_a_follower_and_a_read_only_one_said_as_such() {
            let speech = speech();
            let controls = [
                a_control("pwm/0", json!({ "name": "front" })),
                a_control("pwm/1", json!({ "name": "pump", "writable": false })),
            ];
            assert_eq!(
                preview_options_of(
                    &controls,
                    &["pwm/0".to_owned()],
                    |control| control.name.to_uppercase(),
                    &*speech
                ),
                [
                    PreviewOption {
                        id: "pwm/0".to_owned(),
                        label: speech.preview_option("FRONT", true, true),
                    },
                    PreviewOption {
                        id: "pwm/1".to_owned(),
                        label: speech.preview_option("PUMP", false, false),
                    },
                ]
            );
        }
    }
}
