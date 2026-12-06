// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit calibrate` - measuring a fan from the command line (F-004).
//!
//! The service does the measuring; this end asks for it, keeps the lease
//! alive, and prints what arrives. Ctrl+C is not the end of the process but a
//! `calibration.cancel`, followed by the service's own word that the fan is
//! back - a command line that simply died would leave the fan ramping until
//! the lease ran out ten seconds later (`ipc.md`, section 7).

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::time::{Duration, Instant};

use hwcockpit_ipc::{
    CalibrationCancelled, CalibrationProgress, CalibrationStarted, CalibrationState, Layout,
};
use hwcockpit_ipc::{Client, ClientError, Transport};
use hwcockpit_platform::service::{Stopping, on_console_stop};
use serde_json::{Value, json};

use crate::connection::{ANSWER_WITHIN, Problem};
use crate::words::{self, speech};

/// How often the lease is renewed while nothing else is said.
///
/// Well inside the ten seconds a lease lasts, so that one slow answer does not
/// cost the fan its calibration.
const PING_EVERY: Duration = Duration::from_secs(3);

/// What was asked for on the command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Asked {
    /// The control to measure.
    pub(crate) control: String,
    /// The speed sensor to measure it by, if one was named.
    pub(crate) tachometer: Option<String>,
}

/// Reads `calibrate <control> [--tachometer <sensor>]`.
///
/// The error is the sentence to show, because the only thing to do with it is
/// to show it.
pub(crate) fn parse(arguments: &[String]) -> Result<Asked, String> {
    let mut control = None;
    let mut tachometer = None;
    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        match argument.as_str() {
            "--tachometer" | "-t" => {
                let Some(sensor) = rest.next() else {
                    return Err(speech().tachometer_missing().to_owned());
                };
                tachometer = Some(sensor.clone());
            }
            flag if flag.starts_with('-') => {
                return Err(speech().unknown_option(flag));
            }
            named if control.is_none() => control = Some(named.to_owned()),
            extra => return Err(speech().extra_argument(extra)),
        }
    }

    let Some(control) = control else {
        return Err(speech().which_output());
    };
    Ok(Asked {
        control,
        tachometer,
    })
}

/// Asks for the calibration, follows it, and says how it ended.
pub(crate) fn calibrate<T: Transport>(
    client: &mut Client<T>,
    asked: &Asked,
) -> Result<(), Problem> {
    let started = start(client, asked)?;
    let words = speech();

    say!(
        "{}",
        words.calibrating(&started.control, &started.tachometer)
    );
    // What the window's dialog says before the start, in its words; the key
    // that cancels is this program's to name.
    say!("{}", words.calibration_what());
    say!("{}", words.calibration_loud());
    say!("{}", words.ctrl_c_cancels());
    say!();

    let stopping = Stopping::new();
    if on_console_stop(&stopping).is_err() {
        eprintln!("{}", words.ctrl_c_hard_fan());
    }

    say!("{:>9}  {:>10}", words.duty_column(), words.speed_column());
    let mut last_word = Instant::now();
    let mut cancelled_at: Option<Instant> = None;
    let mut measuring: Option<f32> = None;
    loop {
        if stopping.asked() && cancelled_at.is_none() {
            let _: CalibrationCancelled =
                client.call("calibration.cancel", json!({}), ANSWER_WITHIN)?;
            cancelled_at = Some(Instant::now());
        }
        if cancelled_at.is_some_and(|at| at.elapsed() > ANSWER_WITHIN) {
            eprintln!("{}", words.cancel_unconfirmed());
            return Err(Problem::Failed);
        }
        if last_word.elapsed() >= PING_EVERY {
            let _: Value = client.call("session.ping", json!({}), ANSWER_WITHIN)?;
            last_word = Instant::now();
        }

        let Some(notification) = client.next_notification(Duration::from_millis(500))? else {
            continue;
        };
        if notification.method != "calibration.progress" {
            continue;
        }
        let Ok(progress) = serde_json::from_value::<CalibrationProgress>(notification.params)
        else {
            continue;
        };
        if progress.control != started.control {
            continue;
        }

        if progress.state != CalibrationState::Running {
            return ended(&progress, &started.tachometer);
        }
        // A new duty means the one before it has settled, and the speed read
        // in this cycle is what it settled at.
        if let Some(duty) = progress.duty {
            if let Some(before) = measuring
                && (before - duty).abs() > 0.05
            {
                say!(
                    "{:>7.1} %  {:>10}",
                    before,
                    words::reading(progress.rpm.map(f64::from), "speed")
                );
            }
            measuring = Some(duty);
        }
    }
}

/// Sends `calibration.start`.
///
/// The tachometer named on the command line, else the one the control is
/// paired with - the service's own choice - else the candidate the hardware
/// reports for it (`data-model.md`, section 3), said out loud before it is
/// used. The service never guesses; this end asks the hardware, and says so.
fn start<T: Transport>(
    client: &mut Client<T>,
    asked: &Asked,
) -> Result<CalibrationStarted, Problem> {
    match request_start(client, &asked.control, asked.tachometer.as_deref()) {
        Err(Problem::Conversation(ClientError::Refused(error)))
            if asked.tachometer.is_none() && missing_tachometer(&error) =>
        {
            let layout: Layout = client.call("sensors.list", json!({}), ANSWER_WITHIN)?;
            let Some(candidate) = candidate(&layout, &asked.control) else {
                return no_tachometer();
            };
            say!("{}", speech().candidate_named(candidate));
            say!("{}", speech().candidate_used());
            let candidate = candidate.to_owned();
            request_start(client, &asked.control, Some(&candidate))
        }
        other => other,
    }
}

/// Asks the service to start a calibration.
fn request_start<T: Transport>(
    client: &mut Client<T>,
    control: &str,
    tachometer: Option<&str>,
) -> Result<CalibrationStarted, Problem> {
    let mut params = json!({ "control": control });
    if let Some(tachometer) = tachometer {
        params["tachometer"] = json!(tachometer);
    }
    match client.call("calibration.start", params, ANSWER_WITHIN) {
        Ok(started) => Ok(started),
        // The one refusal worth more than its translation: the service will
        // not guess which sensor belongs to the fan, and this says how to
        // tell it.
        Err(ClientError::Refused(error)) if tachometer.is_some() && missing_tachometer(&error) => {
            no_tachometer()
        }
        Err(other) => Err(other.into()),
    }
}

/// Whether a refusal says that no tachometer was named or paired.
fn missing_tachometer(error: &hwcockpit_ipc::RpcError) -> bool {
    error
        .data
        .as_ref()
        .is_some_and(|data| data["missing"] == "tachometer")
}

/// The tachometer the hardware reports as a control's candidate.
fn candidate<'a>(layout: &'a Layout, control: &str) -> Option<&'a str> {
    layout
        .controls
        .iter()
        .find(|info| info.id == control)
        .and_then(|info| info.tachometer.as_deref())
}

/// Says how to name a tachometer, when neither the command line, a pairing
/// nor the hardware did.
fn no_tachometer() -> Result<CalibrationStarted, Problem> {
    eprintln!("{}", speech().which_tachometer());
    eprintln!("{}", speech().name_tachometer());
    Err(Problem::Failed)
}

/// Says how a calibration ended. Success only if the result is stored -
/// and with it the pairing with the sensor it was measured by (F-003).
fn ended(progress: &CalibrationProgress, tachometer: &str) -> Result<(), Problem> {
    let words = speech();
    say!();
    if progress.state == CalibrationState::Done {
        match &progress.result {
            Some(result) => {
                say!("{}", words.calibration_stored());
                // The two thresholds under the window's labels for them; the
                // column is as wide as the longer of the two.
                say!("  {:<25} : {:.1} %", words.result_start(), result.start);
                say!("  {:<25} : {:.1} %", words.result_stop(), result.stop);
                say!(
                    "  {:<25} : {}",
                    words.speed_label(),
                    words.rpm_range(result.rpm_min, result.rpm_max)
                );
                say!("  {:<25} : {}", words.points_label(), result.table.len());
                say!("  {:<25} : {tachometer}", words.paired_label());
            }
            None => say!("{}", words.done()),
        }
        return Ok(());
    }

    eprintln!("{}", words.calibration_failed(progress.problem.as_deref()));
    eprintln!("{}", words.handed_back());
    Err(Problem::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    /// The candidate is the hardware's word for one control - nobody else's.
    #[test]
    fn the_candidate_is_the_one_the_hardware_reports_for_the_control() {
        let layout: Layout = serde_json::from_value(serde_json::json!({
            "layout": 1,
            "sensors": [],
            "controls": [
                { "id": "lpc/nct6791d/control/0", "name": "Fan 1 output",
                  "min_duty": 0.0, "supports_zero": true,
                  "stopping_needs_release": false, "writable": true,
                  "tachometer": "lpc/nct6791d/fan/0" },
                { "id": "lpc/nct6791d/control/1", "name": "Fan 2 output",
                  "min_duty": 0.0, "supports_zero": true,
                  "stopping_needs_release": false, "writable": true }
            ]
        }))
        .expect("a layout");

        assert_eq!(
            candidate(&layout, "lpc/nct6791d/control/0"),
            Some("lpc/nct6791d/fan/0")
        );
        assert_eq!(candidate(&layout, "lpc/nct6791d/control/1"), None);
        assert_eq!(candidate(&layout, "lpc/nct6791d/control/9"), None);
    }

    #[test]
    fn a_control_is_all_it_takes() {
        assert_eq!(
            parse(&words("mock/board/control/1")),
            Ok(Asked {
                control: "mock/board/control/1".to_owned(),
                tachometer: None,
            })
        );
    }

    #[test]
    fn the_tachometer_may_be_named_before_or_after() {
        let expected = Ok(Asked {
            control: "lpc/nct6798d/control/2".to_owned(),
            tachometer: Some("lpc/nct6798d/fan/2".to_owned()),
        });
        assert_eq!(
            parse(&words(
                "lpc/nct6798d/control/2 --tachometer lpc/nct6798d/fan/2"
            )),
            expected
        );
        assert_eq!(
            parse(&words("-t lpc/nct6798d/fan/2 lpc/nct6798d/control/2")),
            expected
        );
    }

    #[test]
    fn what_cannot_be_meant_is_refused_rather_than_guessed() {
        assert!(parse(&[]).is_err(), "no control");
        assert!(parse(&words("a/b --tachometer")).is_err(), "no sensor");
        assert!(parse(&words("a/b --fast")).is_err(), "unknown option");
        assert!(parse(&words("a/b c/d")).is_err(), "two controls");
    }
}
