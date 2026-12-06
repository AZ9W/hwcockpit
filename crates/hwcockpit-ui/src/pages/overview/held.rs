// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The outputs HardwareCockpit holds this cycle, as the system state's small cards
//! draw them (ADR-0164, cards since ADR-0165): which outputs are held and
//! which left, each with its reason ([`driving_of`]; the ones left are read
//! for those in trouble by `trouble.rs`, ADR-0241), the readings
//! ([`Reading`]), what an output is called
//! and does ([`doing`], [`curve_of`], [`source_of`], `tachometer_of`), and
//! the duty sensor of a board output ([`duty_sensor_of`]).
//!
//! What a card says is the control page's answer for the same output: the
//! duty the frame carries, the speed off the tachometer the output is paired
//! with, and the source as the row's column "Quelle" reads it.

use std::collections::BTreeMap;

use hwcockpit_config::{CurveDef, MixOperation, Mode};
use hwcockpit_ipc::{ControlInfo, SensorInfo, ValueQuality};

use crate::charts::history::{Readings, Taken};
use crate::charts::output::{Spark, spark_of};
use crate::pages::overview::figures::{short, valid};
use crate::words::Words;

/// Why a frame says an output is held by HardwareCockpit - `stall_full` as
/// `emergency`, every output at full for a pump or the processor's fan that
/// stands (ADR-0255).
const HELD: [&str; 6] = [
    "curve",
    "manual",
    "emergency",
    "stall_full",
    "calibration",
    "proof",
];

/// What holds an output that is not its profile (`NOT_THE_PROFILE`).
const NOT_THE_PROFILE: [&str; 4] = ["emergency", "stall_full", "calibration", "proof"];

/// A writable output with what the frame says of it this cycle: its duty
/// and why (`Driven`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Driven {
    pub(crate) control: ControlInfo,
    pub(crate) duty: Option<f64>,
    pub(crate) why: String,
}

/// The writable outputs, held and left, each with its duty and its reason -
/// the ones left as well, so that the band can tell those in trouble from
/// those with their board by choice (ADR-0241): none before a frame of the
/// current layout has said what each got. An output the frame names no
/// reason for is left, with none.
pub(crate) fn driving_of(
    controls: &[ControlInfo],
    frame: Option<&[(Option<f32>, String)]>,
) -> Option<(Vec<Driven>, Vec<Driven>)> {
    let frame = frame?;
    let mut held = Vec::new();
    let mut left = Vec::new();
    for (at, control) in controls.iter().enumerate() {
        if !control.writable {
            continue;
        }
        let (duty, why) = frame.get(at).map_or((None, String::new()), |(duty, why)| {
            (duty.map(f64::from), why.clone())
        });
        let driven = Driven {
            control: control.clone(),
            duty,
            why,
        };
        if HELD.contains(&driven.why.as_str()) {
            held.push(driven);
        } else {
            left.push(driven);
        }
    }
    Some((held, left))
}

/// The readings of a layout and a frame, as the control page reads them.
pub(crate) struct Reading<'a> {
    pub(crate) sensors: &'a [SensorInfo],
    pub(crate) now: &'a [Option<f64>],
    pub(crate) qualities: &'a BTreeMap<usize, ValueQuality>,
    /// What the frame says of each output, in layout order: the duty and
    /// why; none before a frame of this layout has come.
    pub(crate) controls: Option<&'a [(Option<f32>, String)]>,
}

impl Reading<'_> {
    /// The duty applied this cycle, by the output's place in the layout:
    /// nothing before the frame has said, `Some(None)` for an
    /// output with its board.
    #[expect(
        clippy::option_option,
        reason = "no frame yet, and an output with its board, are two answers"
    )]
    pub(crate) fn duty_of(&self, at: usize) -> Option<Option<f64>> {
        self.controls?.get(at).map(|(duty, _)| duty.map(f64::from))
    }

    /// Why that duty, as the service says it.
    pub(crate) fn why_of(&self, at: usize) -> Option<&str> {
        self.controls?.get(at).map(|(_, why)| why.as_str())
    }

    fn place(&self, id: &str) -> Option<usize> {
        self.sensors.iter().position(|sensor| sensor.id == id)
    }

    /// A sensor's reading this cycle (`now`).
    pub(crate) fn now(&self, id: &str) -> Option<f64> {
        valid(self.now.get(self.place(id)?).copied().flatten())
    }

    /// What the frame says of a reading that is not valid (`quality`).
    pub(crate) fn quality(&self, id: &str) -> Option<ValueQuality> {
        self.qualities.get(&self.place(id)?).cloned()
    }

    /// A sensor's name as the layout gives it.
    pub(crate) fn sensor_name(&self, id: &str) -> String {
        self.place(id)
            .and_then(|at| self.sensors.get(at))
            .map_or_else(|| short(id), |sensor| sensor.name.clone())
    }
}

/// What the stored configuration says of an output (`Known`).
#[derive(Debug, Clone, Default)]
pub(crate) struct Known {
    /// Names given to outputs, by identifier.
    pub(crate) names: BTreeMap<String, String>,
    /// Roles, by identifier, as the configuration writes them (`role`).
    pub(crate) roles: BTreeMap<String, String>,
    /// The tachometer each output is paired with (`tachometer`).
    pub(crate) tachometers: BTreeMap<String, String>,
}

/// What an output is called: asked by the
/// reckoning both pages share, of either page's record of the stored
/// configuration - this one, or the control page's
/// (`crate::owed::Known`).
pub(crate) trait Naming {
    fn display_name(&self, control: &ControlInfo) -> String;
}

impl Naming for Known {
    fn display_name(&self, control: &ControlInfo) -> String {
        self.names
            .get(&control.id)
            .cloned()
            .unwrap_or_else(|| control.name.clone())
    }
}

impl Naming for crate::owed::Known<'_> {
    fn display_name(&self, control: &ControlInfo) -> String {
        (self.name)(control)
    }
}

impl Known {
    /// The tachometer of an output: the one somebody paired it with, the
    /// hardware's otherwise.
    pub(crate) fn tachometer_of(&self, control: &ControlInfo) -> Option<String> {
        self.tachometers
            .get(&control.id)
            .cloned()
            .or_else(|| control.tachometer.clone())
    }
}

/// What a card says of its output's source (`Sourced`).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Sourced {
    /// The one sensor's reading, where the curve reads one.
    pub(crate) celsius: Option<f64>,
    pub(crate) quality: Option<ValueQuality>,
    /// Whether the sensor stands still (ADR-0212).
    pub(crate) still: bool,
    /// The sensor's name, or why there is none; nothing where the output
    /// follows no curve.
    pub(crate) note: Option<String>,
}

/// An output's card (`HeldOutput`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HeldOutput {
    pub(crate) control: ControlInfo,
    pub(crate) name: String,
    /// Its role, as the configuration writes it.
    pub(crate) role: Option<String>,
    /// What it is doing, where that is not a curve: "fest auf 45 %", or the
    /// reason it is held where that is not its profile.
    pub(crate) doing: Option<String>,
    /// The curve it follows, by identifier and name.
    pub(crate) curve: Option<(String, String)>,
    pub(crate) duty: Option<f64>,
    pub(crate) speed: Option<f64>,
    pub(crate) source: Sourced,
    /// Its last hour; none for an output with neither a duty sensor nor a
    /// tachometer.
    pub(crate) spark: Option<Spark>,
}

/// One sensor's hour, as the record keeps it, read in place.
pub(crate) type HourOf<'a> = dyn Fn(&str) -> Readings<'a> + 'a;

/// The cards of the outputs held.
#[expect(
    clippy::too_many_arguments,
    reason = "what the control page hands its rows, and the catalogue"
)]
pub(crate) fn held_outputs_of(
    held: &[Driven],
    assignments: &BTreeMap<String, Mode>,
    curves: &[CurveDef],
    controls: &[ControlInfo],
    read: &Reading<'_>,
    known: &Known,
    hour_of: &HourOf<'_>,
    frozen: &[String],
    words: &dyn Words,
) -> Vec<HeldOutput> {
    held.iter()
        .map(|driven| {
            let control = &driven.control;
            let assigned = assignments.get(&control.id);
            HeldOutput {
                control: control.clone(),
                name: known.display_name(control),
                role: known.roles.get(&control.id).cloned(),
                doing: doing_of(control, driven.duty, &driven.why, assigned, curves, words),
                curve: followed(&driven.why, assigned, curves),
                duty: driven.duty,
                speed: known
                    .tachometer_of(control)
                    .and_then(|sensor| read.now(&sensor)),
                source: assigned.map_or_else(Sourced::default, |mode| {
                    source_of(mode, curves, controls, read, known, frozen, words)
                }),
                spark: spark_for(control, read.sensors, known, hour_of),
            }
        })
        .collect()
}

/// What an output is doing, in the outputs' page's words: the
/// reason where something other than its profile holds it, what its mode
/// says otherwise, nothing where the profile does not name it.
fn doing_of(
    control: &ControlInfo,
    duty: Option<f64>,
    why: &str,
    mode: Option<&Mode>,
    curves: &[CurveDef],
    words: &dyn Words,
) -> Option<String> {
    if NOT_THE_PROFILE.contains(&why) {
        return Some(words.reason(why, duty, &control.id));
    }
    Some(doing(mode?, curves, &control.id, words))
}

/// What a mode does, in words (`doing`).
pub(crate) fn doing(mode: &Mode, curves: &[CurveDef], control: &str, words: &dyn Words) -> String {
    match mode {
        Mode::Curve { curve } => words.control_follows(&curve_name(curve, curves)),
        Mode::Manual { percent } => words.control_fixed(f64::from(*percent)),
        Mode::Auto => words.control_by_itself(control),
    }
}

/// The curve an output follows, where its profile holds it (`followed`).
fn followed(why: &str, mode: Option<&Mode>, curves: &[CurveDef]) -> Option<(String, String)> {
    if NOT_THE_PROFILE.contains(&why) {
        return None;
    }
    let curve = curve_of(mode?, curves)?;
    Some((curve.id().to_owned(), curve.name().to_owned()))
}

/// The curve a mode follows.
pub(crate) fn curve_of<'a>(mode: &Mode, curves: &'a [CurveDef]) -> Option<&'a CurveDef> {
    match mode {
        Mode::Curve { curve } => curves.iter().find(|each| each.id() == curve),
        _ => None,
    }
}

/// A curve's name, the end of its identifier where it is gone.
pub(crate) fn curve_name(id: &str, curves: &[CurveDef]) -> String {
    curves
        .iter()
        .find(|curve| curve.id() == id)
        .map_or_else(|| short(id), |curve| curve.name().to_owned())
}

/// A curve's kind, as `type` writes it.
pub(crate) fn kind_of(curve: &CurveDef) -> &'static str {
    match curve {
        CurveDef::Graph { .. } => "graph",
        CurveDef::Linear { .. } => "linear",
        CurveDef::Flat { .. } => "flat",
        CurveDef::Trigger { .. } => "trigger",
        CurveDef::Auto { .. } => "auto",
        CurveDef::Sync { .. } => "sync",
        CurveDef::Mix { .. } => "mix",
    }
}

/// A combination's operation, as the configuration writes it - said by its
/// word, not written out in the file's form for every card and frame.
fn operation_word(operation: MixOperation) -> &'static str {
    match operation {
        MixOperation::Max => "max",
        MixOperation::Min => "min",
        MixOperation::Average => "average",
        MixOperation::Sum => "sum",
        MixOperation::Subtract => "subtract",
    }
}

/// What a curve is, in words: its kind, and what it reads or
/// combines.
pub(crate) fn curve_what(
    curve: &CurveDef,
    controls: &[ControlInfo],
    read: &Reading<'_>,
    known: &dyn Naming,
    words: &dyn Words,
) -> String {
    let kind = words.curve_kind(kind_of(curve));
    match curve {
        CurveDef::Mix { operation, .. } => {
            format!(
                "{kind} · {}",
                words.mix_operation(operation_word(*operation))
            )
        }
        CurveDef::Sync { control, .. } => {
            let named = controls
                .iter()
                .find(|each| &each.id == control)
                .map_or_else(|| short(control), |found| known.display_name(found));
            format!("{kind} · {named}")
        }
        CurveDef::Flat { .. } => kind.to_owned(),
        _ => format!(
            "{kind} · {}",
            curve
                .sensor()
                .map_or_else(String::new, |sensor| read.sensor_name(sensor))
        ),
    }
}

/// The source's note: the sensor's name, or the curve and why it reads no
/// single sensor.
pub(crate) fn source_note(
    curve: Option<&CurveDef>,
    controls: &[ControlInfo],
    read: &Reading<'_>,
    known: &dyn Naming,
    words: &dyn Words,
) -> Option<String> {
    let curve = curve?;
    if let Some(sensor) = sole_sensor(curve) {
        return Some(read.sensor_name(sensor));
    }
    let what = curve_what(curve, controls, read, known, words);
    Some(if matches!(curve, CurveDef::Mix { .. }) {
        format!("{what} · {}", words.control_source_many())
    } else {
        format!("{what} · {}", words.control_source_none())
    })
}

/// The one sensor a curve reads, where it reads one.
pub(crate) fn sole_sensor(curve: &CurveDef) -> Option<&str> {
    match curve {
        CurveDef::Mix { .. } | CurveDef::Sync { .. } | CurveDef::Flat { .. } => None,
        _ => curve.sensor(),
    }
}

/// The source of a mode.
pub(crate) fn source_of(
    mode: &Mode,
    curves: &[CurveDef],
    controls: &[ControlInfo],
    read: &Reading<'_>,
    known: &dyn Naming,
    frozen: &[String],
    words: &dyn Words,
) -> Sourced {
    let curve = curve_of(mode, curves);
    let sensor = curve.and_then(sole_sensor);
    Sourced {
        celsius: sensor.and_then(|sensor| read.now(sensor)),
        quality: sensor.and_then(|sensor| read.quality(sensor)),
        still: sensor.is_some_and(|sensor| frozen.iter().any(|each| each == sensor)),
        note: source_note(curve, controls, read, known, words),
    }
}

/// The duty sensor of a board output:
/// `lpc/x/control/2` reports its duty as `lpc/x/pwm/2`.
pub(crate) fn duty_sensor_of(control: &str) -> Option<String> {
    let rest = control.strip_prefix("lpc/")?;
    let (chip, rest) = rest.split_once('/')?;
    let number = rest.strip_prefix("control/")?;
    if chip.is_empty() || number.is_empty() || !number.chars().all(|letter| letter.is_ascii_digit())
    {
        return None;
    }
    Some(format!("lpc/{chip}/pwm/{number}"))
}

/// An output's last hour: its duty where
/// the layout reports a duty sensor for it, its speed where it has a
/// tachometer; none where it has neither.
fn spark_for(
    control: &ControlInfo,
    sensors: &[SensorInfo],
    known: &Known,
    hour_of: &HourOf<'_>,
) -> Option<Spark> {
    let duty =
        duty_sensor_of(&control.id).filter(|duty| sensors.iter().any(|sensor| &sensor.id == duty));
    let speed = known.tachometer_of(control);
    if duty.is_none() && speed.is_none() {
        return None;
    }
    let duty_hour = duty.map(|id| Taken::of(hour_of(&id)));
    let speed_hour = speed.map(|id| Taken::of(hour_of(&id)));
    Some(spark_of(
        duty_hour.as_ref().map(Taken::hour),
        speed_hour.as_ref().map(Taken::hour),
    ))
}

#[cfg(test)]
mod tests {
    //! The outputs held, and what their cards say.

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const C: &str = "lpc/nct6798d";
    const CPU: &str = "cpu/0/temp/package";

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn control(id: &str, tachometer: Option<&str>) -> ControlInfo {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": id, "min_duty": 0.0, "supports_zero": true,
            "stopping_needs_release": false, "writable": true, "tachometer": tachometer,
        }))
        .expect("a control")
    }

    fn sensor(id: &str, kind: &str, name: &str) -> SensorInfo {
        serde_json::from_value(serde_json::json!({ "id": id, "kind": kind, "name": name }))
            .expect("a sensor")
    }

    fn curves() -> Vec<CurveDef> {
        serde_json::from_value(serde_json::json!([
            { "id": "cpu", "name": "Prozessor", "type": "graph", "sensor": CPU,
              "points": [[30, 20], [80, 100]] },
            { "id": "both", "name": "Beide", "type": "mix", "operation": "max",
              "curves": ["cpu", "cpu"] },
        ]))
        .expect("curves")
    }

    struct Fixture {
        one: ControlInfo,
        two: ControlInfo,
        sensors: Vec<SensorInfo>,
        now: Vec<Option<f64>>,
        qualities: BTreeMap<usize, ValueQuality>,
    }

    fn fixture() -> Fixture {
        Fixture {
            one: control(&format!("{C}/control/1"), Some(&format!("{C}/fan/1"))),
            two: control(&format!("{C}/control/2"), None),
            sensors: vec![
                sensor(CPU, "temperature", "CPU Package"),
                sensor(&format!("{C}/fan/1"), "speed", "fan/1"),
                sensor(&format!("{C}/fan/4"), "speed", "fan/4"),
                sensor(&format!("{C}/pwm/1"), "load", "Fan 2 output"),
            ],
            now: vec![Some(61.5), Some(1285.0), Some(940.0), Some(43.1)],
            qualities: BTreeMap::new(),
        }
    }

    /// Thirty seconds on record.
    fn moments() -> Vec<f64> {
        (0..30).map(|at| 1_700_000_000.0 + f64::from(at)).collect()
    }

    fn cards(
        fixture: &Fixture,
        held: &[Driven],
        assignments: &BTreeMap<String, Mode>,
        known: &Known,
    ) -> Vec<HeldOutput> {
        let read = Reading {
            sensors: &fixture.sensors,
            now: &fixture.now,
            qualities: &fixture.qualities,
            controls: None,
        };
        let moments = moments();
        let flat = |value: f64| vec![Some(value); 30];
        let (duty, speed, spare) = (flat(43.0), flat(1285.0), flat(940.0));
        let hour_of = |id: &str| {
            if id == format!("{C}/pwm/1") {
                Readings::given(&moments, &duty)
            } else if id == format!("{C}/fan/1") {
                Readings::given(&moments, &speed)
            } else if id == format!("{C}/fan/4") {
                Readings::given(&moments, &spare)
            } else {
                Readings::given(&[], &[])
            }
        };
        let speech = speech();
        held_outputs_of(
            held,
            assignments,
            &curves(),
            &[fixture.one.clone(), fixture.two.clone()],
            &read,
            known,
            &hour_of,
            &[],
            &*speech,
        )
    }

    fn held(control: &ControlInfo, duty: Option<f64>, why: &str) -> Driven {
        Driven {
            control: control.clone(),
            duty,
            why: why.to_owned(),
        }
    }

    fn assignments(fixture: &Fixture) -> BTreeMap<String, Mode> {
        BTreeMap::from([
            (
                fixture.one.id.clone(),
                Mode::Curve {
                    curve: "cpu".to_owned(),
                },
            ),
            (
                fixture.two.id.clone(),
                Mode::Curve {
                    curve: "both".to_owned(),
                },
            ),
        ])
    }

    #[test]
    fn each_is_named_by_the_stored_name_and_role_with_its_duty_speed_and_source() {
        let fixture = fixture();
        let known = Known {
            names: BTreeMap::from([(fixture.one.id.clone(), "CPU-Lüfter".to_owned())]),
            roles: BTreeMap::from([(fixture.one.id.clone(), "cpu".to_owned())]),
            ..Known::default()
        };
        let cards = cards(
            &fixture,
            &[
                held(&fixture.one, Some(43.1), "curve"),
                held(&fixture.two, None, "curve"),
            ],
            &assignments(&fixture),
            &known,
        );
        assert_eq!(cards[0].name, "CPU-Lüfter");
        assert_eq!(cards[0].role.as_deref(), Some("cpu"));
        assert_eq!(cards[1].name, fixture.two.id);
        assert_eq!(cards[0].duty, Some(43.1));
        assert_eq!(cards[0].speed, Some(1285.0));
        assert_eq!(cards[1].speed, None);
        assert_eq!(
            cards[0].source,
            Sourced {
                celsius: Some(61.5),
                quality: None,
                still: false,
                note: Some("CPU Package".to_owned())
            }
        );
        assert_eq!(cards[1].source.celsius, None);
        assert!(
            cards[1]
                .source
                .note
                .as_deref()
                .is_some_and(|note| note.contains("mehrere Fühler"))
        );
        assert_eq!(
            cards[1].source.note.as_deref(),
            Some("Kombination · Maximum · mehrere Fühler")
        );
        assert_eq!(
            cards[0].curve,
            Some(("cpu".to_owned(), "Prozessor".to_owned()))
        );
    }

    #[test]
    fn the_speed_is_read_off_the_tachometer_somebody_paired_the_output_with() {
        let fixture = fixture();
        let known = Known {
            tachometers: BTreeMap::from([(fixture.one.id.clone(), format!("{C}/fan/4"))]),
            ..Known::default()
        };
        let cards = cards(
            &fixture,
            &[held(&fixture.one, Some(43.1), "curve")],
            &assignments(&fixture),
            &known,
        );
        assert_eq!(cards[0].speed, Some(940.0));
    }

    #[test]
    fn nothing_is_said_of_the_source_where_the_profile_does_not_name_the_output() {
        let fixture = fixture();
        let cards = cards(
            &fixture,
            &[held(&fixture.one, Some(43.1), "curve")],
            &BTreeMap::new(),
            &Known::default(),
        );
        assert_eq!(cards[0].source, Sourced::default());
        assert_eq!(cards[0].doing, None);
        assert_eq!(cards[0].speed, Some(1285.0));
    }

    #[test]
    fn what_each_is_doing_is_said_in_the_control_page_s_words() {
        let fixture = fixture();
        let modes = BTreeMap::from([
            (fixture.one.id.clone(), Mode::Manual { percent: 45.0 }),
            (
                fixture.two.id.clone(),
                Mode::Curve {
                    curve: "cpu".to_owned(),
                },
            ),
        ]);
        let cards = cards(
            &fixture,
            &[
                held(&fixture.one, Some(45.0), "manual"),
                held(&fixture.two, Some(50.0), "emergency"),
            ],
            &modes,
            &Known::default(),
        );
        assert_eq!(cards[0].doing.as_deref(), Some("fest auf 45 %"));
        assert_eq!(cards[0].source.note, None);
        let speech = speech();
        assert_eq!(
            cards[1].doing.as_deref(),
            Some(
                speech
                    .reason("emergency", Some(50.0), &fixture.two.id)
                    .as_str()
            )
        );
        assert_eq!(cards[1].curve, None);
    }

    #[test]
    fn each_draws_its_last_hour_where_it_has_a_duty_sensor_or_a_tachometer() {
        let fixture = fixture();
        let cards = cards(
            &fixture,
            &[
                held(&fixture.one, Some(43.1), "curve"),
                held(&fixture.two, Some(50.0), "curve"),
            ],
            &assignments(&fixture),
            &Known::default(),
        );
        let one = cards[0].spark.as_ref().expect("an hour");
        assert!(one.duty.is_some() && one.speed.is_some());
        // Neither a duty sensor in the layout nor a tachometer.
        assert!(cards[1].spark.is_none());
        assert_eq!(
            duty_sensor_of(&format!("{C}/control/1")),
            Some(format!("{C}/pwm/1"))
        );
        assert_eq!(duty_sensor_of("hid/kraken/control/1"), None);
    }

    /// "say nothing of the source where the output follows no curve, as the
    /// control page's row": a duty held by hand and one its BIOS
    /// regulates, the row's source read by the same `source_of`
    /// (`outputs.rs`).
    #[test]
    fn say_nothing_of_the_source_where_the_output_follows_no_curve_as_the_control_page_s_row() {
        let fixture = fixture();
        let none = BTreeMap::from([
            (fixture.one.id.clone(), Mode::Manual { percent: 45.0 }),
            (fixture.two.id.clone(), Mode::Auto),
        ]);
        let cards = cards(
            &fixture,
            &[
                held(&fixture.one, Some(45.0), "manual"),
                held(&fixture.two, Some(50.0), "curve"),
            ],
            &none,
            &Known::default(),
        );
        assert_eq!(
            cards.iter().map(|card| &card.source).collect::<Vec<_>>(),
            [&Sourced::default(), &Sourced::default()]
        );
        assert_eq!(cards[0].doing.as_deref(), Some("fest auf 45 %"));
    }

    /// "say what each is doing in the words the control page says it in":
    /// a curve by the name it was given, a fixed duty by its figure, and
    /// the curve the head line links to only where it follows one.
    #[test]
    fn say_what_each_is_doing_in_the_words_the_control_page_says_it_in() {
        let fixture = fixture();
        let mixed = BTreeMap::from([
            (
                fixture.one.id.clone(),
                Mode::Curve {
                    curve: "cpu".to_owned(),
                },
            ),
            (fixture.two.id.clone(), Mode::Manual { percent: 45.0 }),
        ]);
        let cards = cards(
            &fixture,
            &[
                held(&fixture.one, Some(43.1), "curve"),
                held(&fixture.two, Some(45.0), "manual"),
            ],
            &mixed,
            &Known::default(),
        );
        let speech = speech();
        assert_eq!(
            cards
                .iter()
                .map(|card| card.doing.clone())
                .collect::<Vec<_>>(),
            [
                Some(doing(
                    &mixed[&fixture.one.id],
                    &curves(),
                    &fixture.one.id,
                    &*speech
                )),
                Some(doing(
                    &mixed[&fixture.two.id],
                    &curves(),
                    &fixture.two.id,
                    &*speech
                )),
            ]
        );
        assert_eq!(cards[0].doing.as_deref(), Some("folgt Prozessor"));
        assert_eq!(cards[1].doing.as_deref(), Some("fest auf 45 %"));
        assert_eq!(
            cards[0].curve,
            Some(("cpu".to_owned(), "Prozessor".to_owned()))
        );
        assert_eq!(cards[1].curve, None);
    }

    /// "draw the speed alone of an output without a duty sensor": a
    /// graphics card's cooler, whose duty is in the frame alone.
    #[test]
    fn draw_the_speed_alone_of_an_output_without_a_duty_sensor() {
        let fixture = fixture();
        let cooler = control("gpu/nvidia/0/cooler/0", Some(&format!("{C}/fan/4")));
        let cards = cards(
            &fixture,
            &[held(&cooler, Some(40.0), "curve")],
            &BTreeMap::new(),
            &Known::default(),
        );
        let spark = cards[0].spark.as_ref().expect("an hour");
        assert_eq!(spark.duty, None);
        assert_eq!(spark.speed.as_ref().map(Vec::len), Some(1));
    }

    /// "draw the speed alone where the layout reports no duty for a board
    /// output": the second output, paired by somebody with the spare fan.
    #[test]
    fn draw_the_speed_alone_where_the_layout_reports_no_duty_for_a_board_output() {
        let fixture = fixture();
        let paired = Known {
            tachometers: BTreeMap::from([(fixture.two.id.clone(), format!("{C}/fan/4"))]),
            ..Known::default()
        };
        let cards = cards(
            &fixture,
            &[held(&fixture.two, Some(50.0), "curve")],
            &assignments(&fixture),
            &paired,
        );
        let spark = cards[0].spark.as_ref().expect("an hour");
        assert_eq!(spark.duty, None);
        assert_eq!(spark.speed.as_ref().map(Vec::len), Some(1));
    }

    /// "draw a duty sensor's hour as nothing yet where the record has
    /// none": the box is there and draws nothing, the window just opened.
    #[test]
    fn draw_a_duty_sensor_s_hour_as_nothing_yet_where_the_record_has_none() {
        let fixture = fixture();
        let read = Reading {
            sensors: &fixture.sensors,
            now: &fixture.now,
            qualities: &fixture.qualities,
            controls: None,
        };
        let nothing = |_: &str| Readings::given(&[], &[]);
        let speech = speech();
        let cards = held_outputs_of(
            &[held(&fixture.one, Some(43.1), "curve")],
            &assignments(&fixture),
            &curves(),
            &[fixture.one.clone(), fixture.two.clone()],
            &read,
            &Known::default(),
            &nothing,
            &[],
            &*speech,
        );
        assert_eq!(
            cards[0].spark,
            Some(Spark {
                duty: Some(Vec::new()),
                speed: Some(Vec::new()),
                span: 0.0,
            })
        );
    }

    /// The cards worked out from the record's hour read in place say what
    /// they say worked out from a copy of it, as the band took one for every
    /// card's duty and speed each frame - and a copy with one reading changed
    /// draws another hour.
    #[test]
    fn the_cards_read_from_the_record_in_place_say_what_their_copy_says() {
        use crate::charts::history::{Copied, recorded};
        let fixture = fixture();
        let ids = [
            format!("{C}/pwm/1"),
            format!("{C}/fan/1"),
            format!("{C}/fan/4"),
        ];
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let record = recorded(&ids, 40, &|at, second| {
            let gap = second % 8 == 3;
            let second = f64::from(second);
            (!gap).then(|| match at {
                0 => 40.0 + second,
                1 => 1_200.0 + second * 9.0,
                _ => 900.0 + second % 5.0,
            })
        });
        let read = Reading {
            sensors: &fixture.sensors,
            now: &fixture.now,
            qualities: &fixture.qualities,
            controls: None,
        };
        let known = Known {
            tachometers: BTreeMap::from([(fixture.two.id.clone(), format!("{C}/fan/4"))]),
            ..Known::default()
        };
        let driven = [
            held(&fixture.one, Some(43.1), "curve"),
            held(&fixture.two, Some(50.0), "curve"),
        ];
        let assigned = assignments(&fixture);
        let curves = curves();
        let controls = [fixture.one.clone(), fixture.two.clone()];
        let speech = speech();
        let cards = |hour_of: &HourOf<'_>| {
            held_outputs_of(
                &driven,
                &assigned,
                &curves,
                &controls,
                &read,
                &known,
                hour_of,
                &[],
                &*speech,
            )
        };
        let copied = Copied::of(&record, &ids);
        let in_place = cards(&|id: &str| record.readings(id));
        assert_eq!(in_place, cards(&|id: &str| copied.readings(id)));
        // The hour was there to be read: the first card draws its duty and
        // its speed, the second the speed of the fan it was paired with.
        let drawn = |spark: Option<&Vec<_>>| spark.is_some_and(|runs| !runs.is_empty());
        let one = in_place[0].spark.as_ref().expect("an hour");
        assert!(drawn(one.duty.as_ref()) && drawn(one.speed.as_ref()));
        let two = in_place[1].spark.as_ref().expect("an hour");
        assert!(two.duty.is_none() && drawn(two.speed.as_ref()));
        for id in &ids {
            let changed = copied.clone().with(id, 5, Some(3_000.0));
            assert_ne!(in_place, cards(&|id: &str| changed.readings(id)), "{id}");
        }
    }

    /// The word an operation is said by is the word the file writes for it,
    /// so that a card, which reads the operation by it rather than by writing
    /// the file's form each frame, names every operation as before.
    #[test]
    fn the_word_an_operation_is_said_by_is_the_file_s() {
        for operation in [
            MixOperation::Max,
            MixOperation::Min,
            MixOperation::Average,
            MixOperation::Sum,
            MixOperation::Subtract,
        ] {
            let written = serde_json::to_value(operation).expect("an operation is written");
            assert_eq!(
                written.as_str(),
                Some(operation_word(operation)),
                "{operation:?}"
            );
        }
        // And the card says it in the window's words.
        let fixture = fixture();
        let cards = cards(
            &fixture,
            &[held(&fixture.two, Some(50.0), "curve")],
            &assignments(&fixture),
            &Known::default(),
        );
        assert_eq!(
            cards[0].source.note.as_deref(),
            Some("Kombination · Maximum · mehrere Fühler")
        );
    }

    #[test]
    fn none_are_held_where_nothing_is() {
        let fixture = fixture();
        let controls = [fixture.one.clone(), fixture.two.clone()];
        assert_eq!(driving_of(&controls, None), None);
        let frame = [
            (Some(43.0), "curve".to_owned()),
            (None, "hardware".to_owned()),
        ];
        let (held, left) = driving_of(&controls, Some(&frame)).expect("a frame");
        assert_eq!(held.len(), 1);
        assert_eq!(left.len(), 1);
    }
}

#[cfg(test)]
mod cases {
    //! The cases the tests above do not hold: taking a reading out of the
    //! frame, the source standing still, and which outputs are held
    //! (`driving_of`).

    use serde_json::json;

    use super::*;
    use crate::curves::fixtures::{a_control, a_sensor};
    use crate::model::Model;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    /// The layout of "taking a reading out of the frame": one sensor named
    /// twice.
    fn twice() -> Vec<SensorInfo> {
        vec![
            a_sensor("a/temp/0", "temperature", "a/temp/0"),
            a_sensor("b/temp/0", "temperature", "b/temp/0"),
            a_sensor("a/temp/0", "temperature", "a/temp/0"),
        ]
    }

    fn reading<'a>(
        sensors: &'a [SensorInfo],
        now: &'a [Option<f64>],
        qualities: &'a BTreeMap<usize, ValueQuality>,
    ) -> Reading<'a> {
        Reading {
            sensors,
            now,
            qualities,
            controls: None,
        }
    }

    /// "takes the first place where the layout names a sensor twice".
    #[test]
    fn takes_the_first_place_where_the_layout_names_a_sensor_twice() {
        let (sensors, qualities) = (twice(), BTreeMap::new());
        let now = [Some(40.0), Some(55.0), Some(99.0)];
        assert_eq!(
            reading(&sensors, &now, &qualities).now("a/temp/0"),
            Some(40.0)
        );
    }

    /// "reads nothing for a sensor the layout has not".
    #[test]
    fn reads_nothing_for_a_sensor_the_layout_has_not() {
        let (sensors, qualities) = (twice(), BTreeMap::new());
        let now = [Some(40.0), Some(55.0), Some(99.0)];
        assert_eq!(reading(&sensors, &now, &qualities).now("nowhere"), None);
    }

    /// "keeps a gap a gap rather than making it a nought".
    #[test]
    fn keeps_a_gap_a_gap_rather_than_making_it_a_nought() {
        let (sensors, qualities) = (twice(), BTreeMap::new());
        let now = [None, Some(f64::NAN), Some(99.0)];
        let read = reading(&sensors, &now, &qualities);
        assert_eq!(read.now("a/temp/0"), None);
        assert_eq!(read.now("b/temp/0"), None);
    }

    /// "names a sensor the layout has not by the end of its identifier".
    #[test]
    fn names_a_sensor_the_layout_has_not_by_the_end_of_its_identifier() {
        let (sensors, qualities) = (twice(), BTreeMap::new());
        let read = reading(&sensors, &[], &qualities);
        assert_ne!(
            read.sensor_name("lpc/nct6798d/temp/3"),
            "lpc/nct6798d/temp/3"
        );
        assert_eq!(read.sensor_name("a/temp/0"), "a/temp/0");
    }

    /// "the source an output's curve reads": "stands still where the
    /// status lists its one sensor, and not a mix's (ADR-0212)".
    #[test]
    fn stands_still_where_the_status_lists_its_one_sensor_and_not_a_mix_s() {
        const CPU: &str = "cpu/0/temp/package";
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let controls = [a_control("lpc/x/pwm/0", json!({}))];
        let curves: Vec<CurveDef> = serde_json::from_value(json!([
            { "id": "cpu", "name": "Prozessor", "type": "graph", "sensor": CPU,
              "points": [[30, 20], [80, 100]] },
            { "id": "both", "name": "Beide", "type": "mix", "operation": "max",
              "curves": ["cpu", "cpu"] },
            { "id": "flat", "name": "Konstant", "type": "flat", "percent": 35 }
        ]))
        .expect("curves");
        let sensors = [a_sensor(CPU, "temperature", "CPU Package")];
        let (now, qualities) = ([Some(61.5)], BTreeMap::new());
        let frame = [(Some(45.0), "manual".to_owned())];
        let read = Reading {
            controls: Some(&frame),
            ..reading(&sensors, &now, &qualities)
        };
        let still = |curve: &str, frozen: &[String]| {
            source_of(
                &Mode::Curve {
                    curve: curve.to_owned(),
                },
                &curves,
                &controls,
                &read,
                &Known::default(),
                frozen,
                &*speech,
            )
            .still
        };
        assert!(still("cpu", &[CPU.to_owned()]));
        assert!(!still("both", &[CPU.to_owned()]));
        assert!(!still("cpu", &[]));
    }

    /// The outputs, writable unless the name starts
    /// with `ro` (`outputs`).
    fn outputs(ids: &[&str]) -> Vec<ControlInfo> {
        ids.iter()
            .map(|id| a_control(id, json!({ "writable": !id.starts_with("ro") })))
            .collect()
    }

    /// A frame whose outputs got these reasons, in layout order, 50 % where
    /// HardwareCockpit writes (`reasons`).
    fn reasons(why: &[&str]) -> Vec<(Option<f32>, String)> {
        why.iter()
            .map(|why| {
                let duty = (!matches!(*why, "hardware" | "blind" | "foreign")).then_some(50.0);
                (duty, (*why).to_owned())
            })
            .collect()
    }

    /// Which outputs are held: the held ones named with their duty and the
    /// rest, in the layout's order.
    #[test]
    fn names_the_held_ones_with_their_duty_and_the_rest_in_the_layout_s_order() {
        let controls = outputs(&["a", "b", "ro-c", "d", "e"]);
        let frame = reasons(&["hardware", "curve", "curve", "emergency", "foreign"]);
        let (held, left) = driving_of(&controls, Some(&frame)).expect("a frame");
        assert_eq!(
            held.iter()
                .map(|driven| (driven.control.id.as_str(), driven.duty, driven.why.as_str()))
                .collect::<Vec<_>>(),
            [("b", Some(50.0), "curve"), ("d", Some(50.0), "emergency")]
        );
        // The read-only output is in neither list, as it is in neither count;
        // the ones left keep their reason (ADR-0241).
        assert_eq!(
            left.iter()
                .map(|driven| (driven.control.id.as_str(), driven.duty, driven.why.as_str()))
                .collect::<Vec<_>>(),
            [("a", None, "hardware"), ("e", None, "foreign")]
        );
    }

    /// "counts what the light counts" - the light's tally of the same
    /// layout and frame, in `shell/light.rs`, which keeps a list of what is
    /// held of its own.
    #[test]
    fn counts_what_the_light_counts() {
        let controls = outputs(&["a", "b", "c"]);
        let frame = reasons(&["manual", "blind", "calibration"]);
        let (held, left) = driving_of(&controls, Some(&frame)).expect("a frame");
        let model = Model {
            layout: Some(hwcockpit_ipc::Layout {
                layout: 1,
                sensors: Vec::new(),
                controls: controls.clone(),
            }),
            controls: Some(frame),
            ..Model::default()
        };
        assert_eq!(
            crate::shell::light::tally_of(&model),
            Some(crate::shell::light::Tally {
                held: held.len(),
                of: held.len() + left.len(),
            })
        );
    }
}
