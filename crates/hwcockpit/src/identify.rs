// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit identify` - which speed sensor a fan output drives (F-003,
//! ADR-0016).
//!
//! The service holds the output at two duties and watches every speed
//! sensor; this end asks for it, keeps the lease alive, and prints what
//! followed. Ctrl+C is an `identify.cancel`, after which the service hands the
//! fan back - as with `hwcockpit calibrate`.
//!
//! Nothing is stored. The answer is a proposal: the output is paired with a
//! sensor once its fan has been measured by it, in the interface or with
//! `hwcockpit calibrate`.

use std::time::{Duration, Instant};

use hwcockpit_ipc::{Client, Transport};
use hwcockpit_ipc::{IdentifyCancelled, IdentifyProgress, IdentifyStarted, IdentifyState};
use hwcockpit_platform::service::{Stopping, on_console_stop};
use serde_json::{Value, json};

use crate::connection::{ANSWER_WITHIN, Problem};
use crate::words::speech;

/// How often the lease is renewed while nothing else is said.
const PING_EVERY: Duration = Duration::from_secs(3);

/// Reads `identify <control>`. The error is the sentence to show.
pub(crate) fn parse(arguments: &[String]) -> Result<String, String> {
    match arguments {
        [] => Err(speech().which_output()),
        [flag, ..] if flag.starts_with('-') => Err(speech().unknown_option(flag)),
        [control] => Ok(control.clone()),
        [_, extra, ..] => Err(speech().extra_argument(extra)),
    }
}

/// Asks for the identification, follows it, and says what followed.
pub(crate) fn identify<T: Transport>(client: &mut Client<T>, control: &str) -> Result<(), Problem> {
    let started: IdentifyStarted = client.call(
        "identify.start",
        json!({ "control": control }),
        ANSWER_WITHIN,
    )?;
    let words = speech();
    say!(
        "{}",
        words.identify_running(
            &started.control,
            started.high,
            started.low,
            started.watching.len()
        )
    );
    say!("{}", words.identify_takes());

    let stopping = Stopping::new();
    if on_console_stop(&stopping).is_err() {
        eprintln!("{}", words.ctrl_c_hard_fan());
    }

    let mut last_word = Instant::now();
    let mut cancelled_at: Option<Instant> = None;
    loop {
        if stopping.asked() && cancelled_at.is_none() {
            let _: IdentifyCancelled = client.call("identify.cancel", json!({}), ANSWER_WITHIN)?;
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
        if notification.method != "identify.progress" {
            continue;
        }
        let Ok(progress) = serde_json::from_value::<IdentifyProgress>(notification.params) else {
            continue;
        };
        if progress.control == started.control && progress.state != IdentifyState::Running {
            return ended(&progress);
        }
    }
}

/// Says what followed - or why nothing was found out.
fn ended(progress: &IdentifyProgress) -> Result<(), Problem> {
    let words = speech();
    say!();
    if progress.state != IdentifyState::Done {
        eprintln!("{}", words.identify_failed(progress.problem.as_deref()));
        return Err(Problem::Failed);
    }
    let followers = progress.followers.as_deref().unwrap_or_default();
    match followers {
        // The window's finding and its question; the three things that look
        // alike from here are this program's, which names one more than the
        // window does - a fan on another output.
        [] => {
            for line in words.identify_none() {
                say!("{line}");
            }
        }
        [one] => {
            say!("{}", words.followed(&one.sensor));
            say!("{}", words.followed_rpm(one.rpm_high, one.rpm_low));
        }
        several => {
            say!("{}", words.several_followed());
            for follower in several {
                say!(
                    "  {:<28} {:>6.0} -> {:>6.0} rpm",
                    follower.sensor,
                    follower.rpm_high,
                    follower.rpm_low
                );
            }
        }
    }
    say!();
    say!("{}", words.nothing_stored());
    // With something to measure by: how the answer becomes a pairing.
    if let Some(first) = followers.first() {
        say!("{}", words.pair_by_calibrating());
        say!(
            "  hwcockpit calibrate {} --tachometer {}",
            progress.control,
            first.sensor
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn a_control_is_all_it_takes() {
        assert_eq!(
            parse(&words("lpc/nct6791d/control/2")),
            Ok("lpc/nct6791d/control/2".to_owned())
        );
    }

    #[test]
    fn anything_else_is_named_back() {
        assert!(parse(&[]).is_err());
        assert!(
            parse(&words("--all"))
                .err()
                .is_some_and(|sentence| sentence.contains("--all"))
        );
        assert!(
            parse(&words("a b"))
                .err()
                .is_some_and(|sentence| sentence.contains('b'))
        );
    }
}
