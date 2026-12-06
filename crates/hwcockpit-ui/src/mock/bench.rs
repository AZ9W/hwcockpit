// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The made-up service's workbench, as far as the page "Ausgänge" drives it:
//! an identification, its refusals and its course - the fan held at full for
//! four steps, then lower for four, a step every second after the first 0.7 s
//! (`STEP_MS`, `STEP_MS + 300`), and the end with the sensor that followed.
//!
//! Nothing here reads a clock: the run keeps the moment it began, and the
//! service asks [`Identification::at`] where it stands at the moment it is
//! asked, as `mock.rs` asks the frames.
//!
//! The calibration the setup and its dialog measure with is here as well, its
//! steps 0.7 s apart, and the proof run ([`prove`], ADR-0173): its
//! refusals, its four parts a step of 0.7 s each, and its end with the record -
//! passed, or `did_not_move` under `--mock-proof=fails`.

use hwcockpit_ipc::{RpcError, error_code};
use serde_json::{Value, json};

use super::address::Scenario;
use super::graphics::{gtx_level_at, gtx_speed_at};
use super::machine::{FANS, Fan, LPC, board_duty, rpm_for, tachometer_id};
use super::signals::{number, round};

/// The first step's wait and every other one's (`STEP_MS`, `STEP_MS + 300`).
const FIRST_STEP_MS: u64 = 700;
const STEP_MS: u64 = 1000;

/// An identification on the workbench.
#[derive(Debug, Clone)]
pub(crate) struct Identification {
    pub(crate) control: String,
    output: usize,
    fan: Fan,
    high: f64,
    low: f64,
    began: u64,
}

/// Where a run stands at a moment.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Stand {
    /// Not driven yet.
    Starting,
    /// Held at a duty, by the step's number.
    Running(usize, f64),
    /// Over, with what followed.
    Done(Value),
}

impl Identification {
    /// The duties of its eight steps.
    fn duties(&self) -> [f64; 8] {
        let (high, low) = (self.high, self.low);
        [high, high, high, high, low, low, low, low]
    }

    /// Where it stands at `now_ms`.
    pub(crate) fn at(&self, now_ms: u64) -> Stand {
        let since = now_ms.saturating_sub(self.began);
        if since < FIRST_STEP_MS {
            return Stand::Starting;
        }
        let step = usize::try_from((since - FIRST_STEP_MS) / STEP_MS).unwrap_or(usize::MAX);
        match self.duties().get(step) {
            Some(duty) => Stand::Running(step, *duty),
            None => Stand::Done(json!({
                "control": self.control,
                "state": "done",
                "followers": [{
                    "sensor": tachometer_id(self.output),
                    "rpm_high": rpm_for(self.fan, self.high, 0.0, 0.0),
                    "rpm_low": rpm_for(self.fan, self.low, 0.0, 0.0),
                }],
            })),
        }
    }
}

/// A refusal as the service words it.
fn refuse(code: &'static str, data: Value) -> RpcError {
    RpcError::with_data(error_code::INVALID_PARAMS, code, data)
}

/// What the service knows of an output, for the refusals.
pub(crate) struct Output<'a> {
    pub(crate) id: &'a str,
    /// Its place in the layout and whether this build writes it; none where
    /// the layout has no such output.
    pub(crate) place: Option<(usize, bool)>,
    /// What holds it back from the bench, if anything.
    pub(crate) held: Held,
    /// Marked `writing: "unproven"`: a card's cooler that waits for its
    /// proof is taken over by the proof run alone.
    pub(crate) unproven: bool,
    /// Its stored minimum and the start its calibration measured.
    pub(crate) floor: f64,
}

/// What holds an output back from the bench: the first that holds, in the
/// service's order (`held_back` in
/// `crates/hwcockpitd/src/ipc/handlers/calibration.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Held {
    /// Nothing.
    Free,
    /// Its chip waits for consent to its first takeover (ADR-0173):
    /// `no_consent`, for the proof run as well.
    Chip,
    /// It waits for a consent of its own (ADR-0252): neither identified nor
    /// calibrated before somebody agreed to its takeover, `uncheckable`; the
    /// proof run does not ask it.
    Own,
    /// Its device waits for its proof (ADR-0182): `unproven`.
    Device,
}

impl Held {
    /// The first of the chip's consent, the output's own and the device's
    /// proof that holds it back.
    pub(crate) fn of(chip: bool, own: bool, device: bool) -> Self {
        if chip {
            Self::Chip
        } else if own {
            Self::Own
        } else if device {
            Self::Device
        } else {
            Self::Free
        }
    }
}

/// What holds an identification or a calibration of `output` back, in the
/// service's order: the chip's consent (`no_consent`), then a consent of the
/// output's own (`uncheckable`, ADR-0252), then its device's proof
/// (`unproven`).
fn held_back(output: &Output<'_>) -> Option<RpcError> {
    let reason = match output.held {
        Held::Free => return None,
        Held::Chip => "no_consent",
        Held::Own => "uncheckable",
        Held::Device => "unproven",
    };
    Some(refuse(
        "unsupported",
        json!({ "control": output.id, "reason": reason }),
    ))
}

/// Why the made-up service takes nothing over, as the bench is refused for
/// it: the data directory first, then the rule without a source (`unarmed`
/// in `crates/hwcockpitd/src/control.rs`).
fn unarmed(scenario: Scenario) -> Option<&'static str> {
    match scenario {
        Scenario::Unsecured => Some("data_directory_unsafe"),
        // The saved hardware state could not be read (ADR-0223, C).
        Scenario::Unreadable => Some("state_unreadable"),
        Scenario::Unarmed => Some("emergency_unarmed"),
        _ => None,
    }
}

/// Starts an identification of `output` at `now_ms`, or refuses it as the
/// service would; `busy` names the run on the bench.
pub(crate) fn identify(
    output: &Output<'_>,
    scenario: Scenario,
    busy: Option<&str>,
    now_ms: u64,
    sensors: &[String],
) -> Result<(Identification, Value), RpcError> {
    if let Some(reason) = unarmed(scenario) {
        return Err(refuse("unsupported", json!({ "reason": reason })));
    }
    if let Some(running) = busy {
        return Err(refuse("busy", json!({ "running": running })));
    }
    let Some((place, writable)) = output.place else {
        return Err(refuse("not_found", json!({ "control": output.id })));
    };
    if output.id.starts_with("gpu/") {
        return Err(refuse(
            "unsupported",
            json!({ "control": output.id, "reason": "card" }),
        ));
    }
    let fan = FANS.get(place).copied();
    if !writable || (fan.is_none() && !output.id.starts_with("hid/")) {
        return Err(refuse("unsupported", json!({ "reason": "not_writable" })));
    }
    if let Some(refused) = held_back(output) {
        return Err(refused);
    }
    let Some(fan) = fan else {
        return Err(refuse(
            "unsupported",
            json!({ "reason": "no_speed_sensor" }),
        ));
    };
    // Ten points above the stored floor where that is above half, at most
    // eighty (`ipc.md`, `identify.start`).
    let high = 100.0;
    let low = if output.floor > 50.0 {
        (output.floor + 10.0).min(80.0)
    } else {
        60.0
    };
    let run = Identification {
        control: output.id.to_owned(),
        output: place,
        fan,
        high,
        low,
        began: now_ms,
    };
    let answer = json!({ "control": output.id, "high": high, "low": low, "watching": sensors });
    Ok((run, answer))
}

/// A calibration on the workbench: down from full in steps of ten, in fives
/// near the end, until the fan stands, then up again in fives until it turns;
/// each duty held two steps of 0.7 s, so that the speed that arrives with the
/// next duty is the settled answer to this one.
#[derive(Debug, Clone)]
pub(crate) struct Calibration {
    pub(crate) control: String,
    pub(crate) tachometer: String,
    /// Each step's duty and the speed it settles at.
    steps: Vec<(f64, f64)>,
    /// What the output ran at before the run, for the first step's speed.
    before: f64,
    fan: Fan,
    began: u64,
    /// What is stored at the end.
    pub(crate) result: Value,
}

/// Where a calibration stands at a moment.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Measuring {
    Starting,
    /// The step's number, its duty and the speed read with it.
    Running(usize, f64, f64),
    Done,
}

impl Calibration {
    /// Where it stands at `now_ms`: every step `STEP_MS` after the one
    /// before, the first one `STEP_MS` after the start.
    pub(crate) fn at(&self, now_ms: u64) -> Measuring {
        let since = now_ms.saturating_sub(self.began);
        let Ok(step) = usize::try_from(since / FIRST_STEP_MS) else {
            return Measuring::Done;
        };
        if step == 0 {
            return Measuring::Starting;
        }
        let step = step - 1;
        match self.steps.get(step) {
            Some((duty, _)) => {
                // The speed read this cycle answers the duty of the cycle
                // before - for the first step, whatever the output ran at.
                let rpm = step
                    .checked_sub(1)
                    .and_then(|before| self.steps.get(before))
                    .map_or_else(
                        || rpm_for(self.fan, self.before, 0.0, 70.0),
                        |(_, rpm)| *rpm,
                    );
                Measuring::Running(step, *duty, rpm)
            }
            None => Measuring::Done,
        }
    }
}

/// Starts a calibration of `output` against `tachometer` (the paired one
/// where none is given) at `now_ms`, or refuses it as the service would;
/// `stored` is what is stored of the output, `busy` the run on the bench,
/// `before` the duty it runs at.
#[expect(
    clippy::too_many_lines,
    reason = "the refusals and the course of a calibration, in their order"
)]
pub(crate) fn calibrate(
    output: &Output<'_>,
    stored: Option<&hwcockpit_config::ControlConfig>,
    tachometer: Option<&str>,
    scenario: Scenario,
    busy: Option<(&str, bool)>,
    before: Option<f64>,
    now_ms: u64,
) -> Result<(Calibration, Value), RpcError> {
    if let Some(reason) = unarmed(scenario) {
        return Err(refuse("unsupported", json!({ "reason": reason })));
    }
    if let Some((running, calibrating)) = busy {
        return Err(refuse(
            "busy",
            if calibrating {
                json!({ "calibrating": running })
            } else {
                json!({ "running": running })
            },
        ));
    }
    let Some((place, writable)) = output.place else {
        return Err(refuse("not_found", json!({ "control": output.id })));
    };
    if output.id.starts_with("gpu/") {
        return Err(refuse(
            "unsupported",
            json!({ "control": output.id, "reason": "card" }),
        ));
    }
    let fan = FANS.get(place).copied();
    if !writable || (fan.is_none() && !output.id.starts_with("hid/")) {
        return Err(refuse("unsupported", json!({ "reason": "not_writable" })));
    }
    if stored.and_then(|stored| stored.role) == Some(hwcockpit_config::FanRole::Pump) {
        return Err(refuse("unsupported", json!({ "reason": "pump" })));
    }
    if stored.and_then(|stored| stored.pump_ruled_out) != Some(true) {
        return Err(refuse(
            "unsupported",
            json!({ "reason": "pump_not_ruled_out" }),
        ));
    }
    if let Some(refused) = held_back(output) {
        return Err(refused);
    }
    let Some(tachometer) = tachometer
        .map(str::to_owned)
        .or_else(|| stored.and_then(|stored| stored.paired_sensor.clone()))
    else {
        return Err(refuse("invalid_params", json!({ "missing": "tachometer" })));
    };
    let Some(fan) = fan else {
        return Err(refuse("unsupported", json!({ "reason": "not_writable" })));
    };
    let mut down: Vec<(f64, f64)> = Vec::new();
    let mut duty = 100.0;
    while duty > fan.stop - 5.0 {
        down.push((
            duty,
            if duty >= fan.stop {
                rpm_for(fan, duty, duty, 70.0)
            } else {
                0.0
            },
        ));
        duty -= if duty > 40.0 { 10.0 } else { 5.0 };
    }
    let mut up: Vec<(f64, f64)> = Vec::new();
    let mut duty = down.last().map_or(0.0, |(duty, _)| *duty) + 5.0;
    while duty <= 100.0 {
        let turns = duty >= fan.start;
        up.push((
            duty,
            if turns {
                rpm_for(fan, duty, duty, 71.0)
            } else {
                0.0
            },
        ));
        if turns {
            break;
        }
        duty += 5.0;
    }
    let turning: Vec<(f64, f64)> = down.iter().copied().filter(|(_, rpm)| *rpm > 0.0).collect();
    let lowest = turning.last().copied().unwrap_or((fan.stop, fan.rpm_min));
    let result = json!({
        "start": up.iter().find(|(_, rpm)| *rpm > 0.0).map_or(fan.start, |(duty, _)| *duty),
        "stop": lowest.0,
        "rpm_min": number(lowest.1),
        "rpm_max": number(turning.first().map_or(fan.rpm_max, |(_, rpm)| *rpm)),
        "table": turning.iter().rev().map(|(duty, rpm)| json!([number(*duty), number(*rpm)])).collect::<Vec<_>>(),
    });
    let steps: Vec<(f64, f64)> = down
        .iter()
        .chain(&up)
        .flat_map(|point| [*point, *point])
        .collect();
    let answer = json!({ "control": output.id, "tachometer": tachometer });
    Ok((
        Calibration {
            control: output.id.to_owned(),
            tachometer,
            steps,
            before: before.unwrap_or(50.0),
            fan,
            began: now_ms,
            result,
        },
        answer,
    ))
}

/// Where a graphics card's cooler is driven for its proof (ADR-0188): to
/// 80 %, or to where the card holds it plus 30 points, whichever is further
/// from where it holds it - within the cooler's range, 41 to 100 % on the
/// GTX 1650.
fn away_from(standing: f64) -> f64 {
    let (lowest, highest) = (41.0_f64, 100.0_f64);
    let within = |level: f64| level.max(lowest).min(highest.max(lowest));
    let eighty = within(80.0);
    let further = within(standing + 30.0);
    if (eighty - standing).abs() > (further - standing).abs() {
        eighty
    } else {
        further
    }
}

/// What a record is named after: the USB device, the card, or the chip, as
/// the service names it.
fn record_stem(control: &str) -> &'static str {
    if control.starts_with("hid/") {
        "kraken-x-0"
    } else if control.starts_with("gpu/") {
        "gpu-nvidia-0"
    } else {
        "nct6779d"
    }
}

/// A moment in milliseconds as the date and time of UTC, to the second
/// (Howard Hinnant's `civil_from_days`).
pub(super) fn utc(at_ms: u64) -> (i64, u32, u32, u64, u64, u64) {
    let seconds = at_ms / 1000;
    let days = i64::try_from(seconds / 86_400).unwrap_or_default() + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = u32::try_from(day_of_year - (153 * month_index + 2) / 5 + 1).unwrap_or(1);
    let month = u32::try_from(if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    })
    .unwrap_or(1);
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    let within = seconds % 86_400;
    (
        year,
        month,
        day,
        within / 3600,
        within % 3600 / 60,
        within % 60,
    )
}

/// The record's file name, as the service names the copy it keeps:
/// `proof-<chip>-<date and time>.txt`, the time in UTC.
fn record_file(control: &str, at_ms: u64) -> String {
    let (year, month, day, hour, minute, _) = utc(at_ms);
    format!(
        "proof-{}-{year:04}-{month:02}-{day:02}-{hour:02}-{minute:02}.txt",
        record_stem(control)
    )
}

/// What the made-up run measured, for its record (`Measured`).
#[derive(Debug, Clone, PartialEq)]
struct Figures {
    before: f64,
    wobble: f64,
    driven: f64,
    after: Option<f64>,
    problem: Option<&'static str>,
}

/// A short made-up record in the shape of the service's: its four parts and
/// the result, nothing of anybody's machine in it.
fn record_text(
    control: &str,
    tachometer: &str,
    duty: f64,
    figures: &Figures,
    at_ms: u64,
) -> String {
    let rpm = |value: Option<f64>| {
        value.map_or_else(
            || "not reached".to_owned(),
            |value| format!("{:.0} rpm", value.round()),
        )
    };
    let passed = figures.problem.is_none();
    let reached_back = passed || figures.problem == Some("did_not_return");
    let (year, month, day, hour, minute, second) = utc(at_ms);
    [
        "# HardwareCockpit proof run (made up by the mock)".to_owned(),
        if control.starts_with("hid/") {
            "# Device:   NZXT Kraken X, hid/kraken-x/0".to_owned()
        } else if control.starts_with("gpu/") {
            "# Device:   NVIDIA GeForce GTX 1650, gpu/nvidia/0".to_owned()
        } else {
            "# Chip:     NCT6779D at lpc/nct6779d".to_owned()
        },
        format!("# Output:   {control}, measured by {tachometer}"),
        format!("# Run:      {year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC"),
        String::new(),
        "## 1 - watched while the board regulates it".to_owned(),
        format!(
            "speed:  {}, wobbling by {:.0}",
            rpm(Some(figures.before)),
            figures.wobble.round()
        ),
        String::new(),
        "## 2 - taken over and driven".to_owned(),
        format!("duty:   {duty:.0} %"),
        "saved:  0x0102 = 0x7F".to_owned(),
        "saved:  0x0109 = 0x40".to_owned(),
        format!("speed:  {}", rpm(Some(figures.driven))),
        String::new(),
        "## 3 - handed back".to_owned(),
        if reached_back {
            "check:  every byte the hand-back puts back is in its register again".to_owned()
        } else {
            "check:  not reached".to_owned()
        },
        String::new(),
        "## 4 - the board regulates it again".to_owned(),
        if passed {
            format!("speed:  {}", rpm(figures.after))
        } else {
            "not reached".to_owned()
        },
        String::new(),
        if passed {
            "result: PASSED".to_owned()
        } else {
            format!("result: FAILED - {}", figures.problem.unwrap_or_default())
        },
        String::new(),
    ]
    .join("\n")
}

/// A proof run on the workbench: its parts, one a step of 0.7 s - watched
/// while the board has the output, driven, handed back, watched again - and,
/// where the write is not felt, the end straight after the driven part.
#[derive(Debug, Clone)]
pub(crate) struct Proof {
    pub(crate) control: String,
    tachometer: String,
    pub(crate) duty: f64,
    /// Each step's part, its duty while driven, and the speed it says.
    parts: Vec<(&'static str, Option<f64>, f64)>,
    pub(crate) follows: bool,
    figures: Figures,
    began: u64,
}

/// Where a proof run stands at a moment.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Proving {
    Starting,
    /// The step's number, its part, its duty while driven, its speed.
    Running(usize, &'static str, Option<f64>, f64),
    /// Over, with the word that ends it, passed or not.
    Done(Value),
}

impl Proof {
    /// Where it stands at `now_ms`: every step `STEP_MS` (0.7 s) after the
    /// one before, the first one 0.7 s after the start, the end a step after
    /// the last part.
    pub(crate) fn at(&self, now_ms: u64) -> Proving {
        let since = now_ms.saturating_sub(self.began);
        let Ok(step) = usize::try_from(since / FIRST_STEP_MS) else {
            return Proving::Starting;
        };
        if step == 0 {
            return Proving::Starting;
        }
        let step = step - 1;
        if let Some((part, duty, rpm)) = self.parts.get(step) {
            return Proving::Running(step, part, *duty, *rpm);
        }
        let at = self.began + FIRST_STEP_MS * (self.parts.len() as u64 + 1);
        Proving::Done(self.ended(None, at))
    }

    /// The word that ends it at `at_ms`: passed with its figures, or not
    /// with `problem` - `did_not_move` where the write was not felt - and
    /// the record either way.
    pub(crate) fn ended(&self, problem: Option<&'static str>, at_ms: u64) -> Value {
        let problem = problem.or((!self.follows).then_some("did_not_move"));
        let mut figures = Figures {
            problem,
            ..self.figures.clone()
        };
        let record_file = record_file(&self.control, at_ms);
        match problem {
            None => {
                let record =
                    record_text(&self.control, &self.tachometer, self.duty, &figures, at_ms);
                json!({
                    "control": self.control,
                    "state": "done",
                    "duty": number(self.duty),
                    "before_rpm": number(figures.before),
                    "wobble_rpm": number(figures.wobble),
                    "driven_rpm": number(figures.driven),
                    "after_rpm": figures.after.map(number),
                    "record": record,
                    "record_file": record_file,
                })
            }
            Some("did_not_move") => {
                figures.after = None;
                let record =
                    record_text(&self.control, &self.tachometer, self.duty, &figures, at_ms);
                json!({
                    "control": self.control,
                    "state": "aborted",
                    "problem": "did_not_move",
                    "before_rpm": number(figures.before),
                    "driven_rpm": number(figures.driven),
                    "record": record,
                    "record_file": record_file,
                })
            }
            Some(other) => {
                figures.after = None;
                let record =
                    record_text(&self.control, &self.tachometer, self.duty, &figures, at_ms);
                json!({
                    "control": self.control,
                    "state": "aborted",
                    "problem": other,
                    "record": record,
                    "record_file": record_file,
                })
            }
        }
    }
}

/// What the proof run needs to know of the output beyond [`Output`]: what is
/// stored of it, what drives it this second and why, where its board or
/// card holds it, and the second the readings stand at.
pub(crate) struct Standing<'a> {
    pub(crate) stored: Option<&'a hwcockpit_config::ControlConfig>,
    pub(crate) tachometer: Option<&'a str>,
    pub(crate) driving: Option<f64>,
    pub(crate) why: &'a str,
    pub(crate) second: f64,
}

/// Starts a proof run of `output` measured by `tachometer` (the stored
/// pairing, else the output's own, where none is given) at `now_ms`, or
/// refuses it with the reasons the service gives - an unarmed rule, another
/// run on the bench, an output it may not write; `busy` names the run on
/// the bench.
#[expect(
    clippy::too_many_lines,
    reason = "the refusals and the course of a proof run, in their order"
)]
pub(crate) fn prove(
    output: &Output<'_>,
    standing: &Standing<'_>,
    tachometer: Option<&str>,
    scenario: Scenario,
    busy: Option<(&str, bool)>,
    follows: bool,
    now_ms: u64,
) -> Result<(Proof, Value), RpcError> {
    if let Some(reason) = unarmed(scenario) {
        return Err(refuse("unsupported", json!({ "reason": reason })));
    }
    if let Some((running, calibrating)) = busy {
        return Err(refuse(
            "busy",
            if calibrating {
                json!({ "calibrating": running })
            } else {
                json!({ "running": running })
            },
        ));
    }
    let Some((place, writable)) = output.place else {
        return Err(refuse("not_found", json!({ "control": output.id })));
    };
    let usb = output.id.starts_with("hid/");
    let card = output.id.starts_with("gpu/");
    let fan = FANS.get(place).copied();
    // A card's cooler that waits for its proof is the one job the service
    // takes it over for (`Proven::bench`).
    if !(card && output.unproven) && (!writable || (fan.is_none() && !usb)) {
        return Err(refuse("unsupported", json!({ "reason": "not_writable" })));
    }
    if output.held == Held::Chip {
        return Err(refuse(
            "unsupported",
            json!({ "control": output.id, "reason": "no_consent" }),
        ));
    }
    if !usb && !card && (fan.is_none() || !output.id.starts_with(&format!("{LPC}/"))) {
        return Err(refuse(
            "unsupported",
            json!({ "control": output.id, "reason": "no_chip" }),
        ));
    }
    let stored = standing.stored;
    let Some(tachometer) = tachometer
        .map(str::to_owned)
        .or_else(|| stored.and_then(|stored| stored.paired_sensor.clone()))
        .or_else(|| standing.tachometer.map(str::to_owned))
    else {
        return Err(refuse(
            "unsupported",
            json!({ "control": output.id, "reason": "no_speed_sensor" }),
        ));
    };
    if standing.driving.is_some() {
        return Err(refuse(
            "unsupported",
            json!({ "control": output.id, "reason": "driven" }),
        ));
    }
    if standing.why == "foreign" {
        return Err(refuse(
            "unsupported",
            json!({ "control": output.id, "reason": "foreign" }),
        ));
    }
    let second = standing.second;
    // Where it stands: the board's duty for the board's outputs, where its
    // card holds the card's cooler, nothing for the USB cooler - which is
    // driven to full, as an output nothing says the standing of.
    let held = if usb {
        None
    } else if card {
        Some(gtx_level_at(second))
    } else {
        Some(board_duty(second))
    };
    let pump = !card
        && (stored.and_then(|stored| stored.role) == Some(hwcockpit_config::FanRole::Pump)
            || stored.and_then(|stored| stored.pump_ruled_out) != Some(true));
    if held.is_some_and(|held| held > 60.0) && pump {
        return Err(refuse(
            "unsupported",
            json!({ "control": output.id, "reason": "pump_runs_high" }),
        ));
    }
    let duty = match held {
        Some(held) if card => away_from(held),
        Some(held) if held > 60.0 => output.floor.max(40.0),
        _ => 100.0,
    };
    let speed_at = |at: Option<f64>, salt: f64| -> f64 {
        if card {
            gtx_speed_at(second, at, salt)
        } else if let Some(fan) = fan.filter(|_| !usb) {
            rpm_for(fan, at.unwrap_or_else(|| board_duty(second)), second, salt)
        } else {
            super::usb::speed_at(output.id, second, at, salt)
        }
    };
    let before = speed_at(None, 72.0);
    let wobble = 8.0_f64.max(round(before * 0.012));
    let driven = if follows {
        speed_at(Some(duty), 73.0)
    } else {
        speed_at(None, 74.0)
    };
    let after = speed_at(None, 75.0);
    let mut parts: Vec<(&'static str, Option<f64>, f64)> = (0..4)
        .map(|index| {
            (
                "before",
                None,
                before
                    + if index % 2 == 0 {
                        wobble / 2.0
                    } else {
                        -wobble / 2.0
                    },
            )
        })
        .collect();
    parts.extend((0..5).map(|index| {
        (
            "driven",
            Some(duty),
            if index == 0 { before } else { driven },
        )
    }));
    if follows {
        parts.push(("handing_back", None, driven));
        parts.extend((0..4).map(|index| {
            (
                "returning",
                None,
                if index == 0 {
                    round(f64::midpoint(driven, after))
                } else {
                    after
                },
            )
        }));
    }
    let answer = json!({ "control": output.id, "tachometer": tachometer, "duty": number(duty) });
    Ok((
        Proof {
            control: output.id.to_owned(),
            tachometer,
            duty,
            parts,
            follows,
            figures: Figures {
                before,
                wobble,
                driven,
                after: Some(after),
                problem: None,
            },
            began: now_ms,
        },
        answer,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A calibration measured on the made-up fan: down to its stop, up to
    /// its start, two steps a duty, and the result it stores.
    #[test]
    fn a_calibration_runs_down_and_up_and_stores_what_it_measured() {
        let stored: hwcockpit_config::ControlConfig = serde_json::from_value(
            json!({ "pump_ruled_out": true, "paired_sensor": "lpc/nct6779d/fan/0" }),
        )
        .expect("stored");
        let (run, answer) = calibrate(
            &output("lpc/nct6779d/control/0"),
            Some(&stored),
            None,
            Scenario::Normal,
            None,
            Some(40.0),
            0,
        )
        .expect("started");
        assert_eq!(answer["tachometer"], "lpc/nct6779d/fan/0");
        assert_eq!(run.at(500), Measuring::Starting);
        let Measuring::Running(0, duty, _) = run.at(700) else {
            panic!("not running");
        };
        assert!((duty - 100.0).abs() < f64::EPSILON);
        assert_eq!(run.result["stop"], 20.0);
        assert_eq!(run.result["start"], 30.0);
        assert_eq!(run.at(700 * 100), Measuring::Done);
        // Nobody ruled a pump out: refused with that reason.
        let refused = calibrate(
            &output("lpc/nct6779d/control/0"),
            None,
            Some("x"),
            Scenario::Normal,
            None,
            None,
            0,
        )
        .err()
        .and_then(|error| error.data);
        assert_eq!(refused, Some(json!({ "reason": "pump_not_ruled_out" })));
    }

    /// A proof run on the made-up board: four parts a step of 0.7 s each,
    /// its end with the figures and the record; or, the write not felt,
    /// `did_not_move` after the driven part. A profile's output is refused.
    #[test]
    fn a_proof_runs_its_four_parts_and_ends_passed_or_not() {
        let stored: hwcockpit_config::ControlConfig =
            serde_json::from_value(json!({ "pump_ruled_out": true })).expect("stored");
        let standing = Standing {
            stored: Some(&stored),
            tachometer: Some("lpc/nct6779d/fan/0"),
            driving: None,
            why: "hardware",
            second: 1_791_788_765.0,
        };
        let (run, answer) = prove(
            &output("lpc/nct6779d/control/0"),
            &standing,
            None,
            Scenario::Normal,
            None,
            true,
            0,
        )
        .expect("started");
        assert_eq!(answer["tachometer"], "lpc/nct6779d/fan/0");
        assert_eq!(run.at(600), Proving::Starting);
        assert!(matches!(
            run.at(700),
            Proving::Running(0, "before", None, _)
        ));
        assert!(matches!(
            run.at(700 * 5),
            Proving::Running(4, "driven", Some(_), _)
        ));
        assert!(matches!(
            run.at(700 * 10),
            Proving::Running(9, "handing_back", None, _)
        ));
        let Proving::Done(done) = run.at(700 * 15) else {
            panic!("not done");
        };
        assert_eq!(done["state"], "done");
        assert!(
            done["record"]
                .as_str()
                .is_some_and(|record| record.ends_with(
                    "result: PASSED
"
                ))
        );
        assert_eq!(done["record_file"], "proof-nct6779d-1970-01-01-00-00.txt");

        let (run, _) = prove(
            &output("lpc/nct6779d/control/0"),
            &standing,
            None,
            Scenario::Normal,
            None,
            false,
            0,
        )
        .expect("started");
        let Proving::Done(failed) = run.at(700 * 10) else {
            panic!("not over after the driven part");
        };
        assert_eq!(failed["state"], "aborted");
        assert_eq!(failed["problem"], "did_not_move");

        let driven = Standing {
            driving: Some(60.0),
            ..standing
        };
        let refused = prove(
            &output("lpc/nct6779d/control/0"),
            &driven,
            None,
            Scenario::Normal,
            None,
            true,
            0,
        )
        .err()
        .and_then(|error| error.data);
        assert_eq!(
            refused,
            Some(json!({ "control": "lpc/nct6779d/control/0", "reason": "driven" }))
        );
        assert!((away_from(43.0) - 80.0).abs() < f64::EPSILON);
        assert!((away_from(70.0) - 100.0).abs() < f64::EPSILON);
    }

    fn output(id: &str) -> Output<'_> {
        Output {
            id,
            place: Some((0, true)),
            held: Held::Free,
            unproven: false,
            floor: 0.0,
        }
    }

    /// ADR-0252, as the service refuses it (decided on 2026-11-20): an
    /// output that waits for a consent of its own is neither identified nor
    /// calibrated, refused as `uncheckable` - after the chip's own consent,
    /// which is asked first -, and a proof run on it is not refused for it.
    #[test]
    fn an_output_waiting_for_its_consent_is_neither_identified_nor_calibrated() {
        let reason = |error: RpcError| error.data.map(|data| data["reason"].clone());
        let waiting = Output {
            held: Held::of(false, true, false),
            ..output("lpc/nct6779d/control/0")
        };
        assert_eq!(
            identify(&waiting, Scenario::Normal, None, 0, &[])
                .err()
                .and_then(reason),
            Some(json!("uncheckable"))
        );
        let stored: hwcockpit_config::ControlConfig = serde_json::from_value(
            json!({ "pump_ruled_out": true, "paired_sensor": "lpc/nct6779d/fan/0" }),
        )
        .expect("stored");
        assert_eq!(
            calibrate(
                &waiting,
                Some(&stored),
                None,
                Scenario::Normal,
                None,
                None,
                0
            )
            .err()
            .and_then(reason),
            Some(json!("uncheckable"))
        );
        let chip_first = Output {
            held: Held::of(true, true, false),
            ..output("lpc/nct6779d/control/0")
        };
        assert_eq!(
            identify(&chip_first, Scenario::Normal, None, 0, &[])
                .err()
                .and_then(reason),
            Some(json!("no_consent"))
        );
        assert_eq!(Held::of(false, true, true), Held::Own);
        let standing = Standing {
            stored: Some(&stored),
            tachometer: Some("lpc/nct6779d/fan/0"),
            driving: None,
            why: "hardware",
            second: 1_791_788_765.0,
        };
        assert!(
            prove(&waiting, &standing, None, Scenario::Normal, None, true, 0).is_ok(),
            "the proof run is the way out"
        );
    }

    #[test]
    fn an_identification_runs_its_eight_steps_and_names_the_fan() {
        let (run, answer) = identify(
            &output("lpc/nct6779d/control/0"),
            Scenario::Normal,
            None,
            1_000,
            &[],
        )
        .expect("started");
        assert_eq!(answer["low"], 60.0);
        assert_eq!(run.at(1_500), Stand::Starting);
        assert_eq!(run.at(1_700), Stand::Running(0, 100.0));
        assert_eq!(run.at(5_700), Stand::Running(4, 60.0));
        let Stand::Done(done) = run.at(9_700) else {
            panic!("not done");
        };
        assert_eq!(done["followers"][0]["sensor"], "lpc/nct6779d/fan/0");
    }

    #[test]
    fn an_identification_is_refused_as_the_service_refuses_it() {
        let code = |result: Result<(Identification, Value), RpcError>| {
            result.err().map(|error| error.message)
        };
        assert_eq!(
            code(identify(&output("x"), Scenario::Normal, Some("y"), 0, &[])).as_deref(),
            Some("busy")
        );
        let waiting = Output {
            held: Held::Chip,
            ..output("lpc/nct6779d/control/0")
        };
        assert_eq!(
            code(identify(&waiting, Scenario::Normal, None, 0, &[])).as_deref(),
            Some("unsupported")
        );
        let card = output("gpu/nvidia/0/cooler/0");
        assert_eq!(
            code(identify(&card, Scenario::Normal, None, 0, &[])).as_deref(),
            Some("unsupported")
        );
        let gone = Output {
            place: None,
            ..output("lpc/nct6779d/control/9")
        };
        assert_eq!(
            code(identify(&gone, Scenario::Normal, None, 0, &[])).as_deref(),
            Some("not_found")
        );
    }
}
