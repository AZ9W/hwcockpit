// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit asus-fans` - whether the service reads the fans of an ASUS
//! notebook whose firmware tables were not read, through the firmware's status
//! query (ADR-0185).
//!
//! Without an argument it says how the switch stands, what the service does
//! with the notebook's fans now and, on a model not listed, what reading
//! them costs; with one it changes it. Off is the default: on a firmware
//! nobody has read, the same status query can set a value or hand the call
//! to the firmware's system management mode for other IDs. A listed model's
//! fans are read without the switch, and on any other machine it changes
//! nothing.
//!
//! Changing it takes the right to manage (ADR-0142), as the embedded
//! controller's switch does.

use hwcockpit_config::Config;
use hwcockpit_ipc::{Client, ClientError, HelloResult, SystemInfo, Transport};
use hwcockpit_ipc::{ConfigResult, ConfigStored, Right};
use serde_json::json;

use crate::connection::{ANSWER_WITHIN, Problem};
use crate::event_log;
use crate::words::{Deed, Switch, speech};

/// How often a change is tried again when somebody else stored one in
/// between, as for the embedded controller.
const ATTEMPTS: usize = 3;

/// Reads `asus-fans [on|off]`, as `event-log` is read.
pub(crate) fn parse(arguments: &[String]) -> Result<Option<bool>, String> {
    event_log::parse(arguments)
}

/// Shows the setting, or changes it.
pub(crate) fn run<T: Transport>(
    client: &mut Client<T>,
    greeting: &HelloResult,
    wanted: Option<bool>,
) -> Result<(), Problem> {
    let Some(wanted) = wanted else {
        let stored: ConfigResult = client.call("config.get", json!({}), ANSWER_WITHIN)?;
        let info: SystemInfo = client.call("system.info", json!({}), ANSWER_WITHIN)?;
        show(&stored.config, &info);
        return Ok(());
    };

    if !greeting.rights.contains(&Right::Manage) {
        refused();
        return Err(Problem::Failed);
    }
    for _ in 0..ATTEMPTS {
        let stored: ConfigResult = client.call("config.get", json!({}), ANSWER_WITHIN)?;
        if stored.config.general.asus_firmware_fans == wanted {
            say!("{}", speech().already(Switch::AsusFans, wanted));
            return Ok(());
        }
        let mut config = stored.config;
        config.general.asus_firmware_fans = wanted;
        let answer: Result<ConfigStored, ClientError> = client.call(
            "config.put",
            json!({ "base_revision": stored.revision, "config": config }),
            ANSWER_WITHIN,
        );
        match answer {
            Ok(_) => {
                say!("{}", speech().af_changed(wanted));
                if wanted {
                    say!("{}", speech().af_risk());
                }
                return Ok(());
            }
            // Somebody stored a change in between. Start again from theirs.
            Err(ClientError::Refused(error)) if error.message == "conflict" => {}
            Err(ClientError::Refused(error))
                if error.message == "unauthorized"
                    && error
                        .data
                        .as_ref()
                        .is_some_and(|data| data["required"] == "manage") =>
            {
                refused();
                return Err(Problem::Failed);
            }
            Err(other) => return Err(other.into()),
        }
    }
    eprintln!("{}", speech().changed_elsewhere());
    Err(Problem::Failed)
}

/// How the switch stands, in a word.
/// Prints how it stands, what the service does now, and what it costs.
fn show(config: &Config, info: &SystemInfo) {
    let words = speech();
    let on = config.general.asus_firmware_fans;
    say!("{}", words.switch_line(Switch::AsusFans, on, !on));
    match &info.notebook_fans {
        Some(fans) => {
            if fans.listed {
                say!("{}", words.af_listed(fans.model.as_deref().unwrap_or("?")));
            }
            say!(
                "{}",
                words.af_state(&fans.state, fans.reason.as_deref(), fans.listed)
            );
            if !fans.sensors.is_empty() {
                say!("{}", words.af_read(&fans.sensors.join(", ")));
            }
            if !fans.listed && matches!(fans.state.as_str(), "off" | "reading" | "stopped") {
                say!("{}", words.af_risk());
            }
        }
        // A service from before ADR-0185 says nothing of them.
        None => say!("{}", words.silent_about(Switch::AsusFans)),
    }
}

/// Says why a change was not made, and how it would be.
fn refused() {
    eprintln!("{}", speech().needs_right(Deed::Switch(Switch::AsusFans)));
    eprintln!("{}", speech().then_as_administrator(None));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_read_as_the_event_log_is() {
        assert_eq!(parse(&[]), Ok(None));
        assert_eq!(parse(&["ein".to_owned()]), Ok(Some(true)));
        assert_eq!(parse(&["OFF".to_owned()]), Ok(Some(false)));
        assert!(parse(&["vielleicht".to_owned()]).is_err());
    }
}
