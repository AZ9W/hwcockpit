// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit smu-table` - whether the service reads the power table of the
//! processor's system management unit (ADR-0183).
//!
//! Without an argument it says how the switch stands, what the service does
//! with the table now and what reading it costs; with one it changes it. Off
//! is the default: reading the table sends the SMU a command with every
//! reading, through a mailbox other processes share. On a processor whose
//! table layout the service does not know, the switch changes nothing.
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

/// Reads `smu-table [on|off]`, as `event-log` is read.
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
        if stored.config.general.smu_table == wanted {
            say!("{}", speech().already(Switch::SmuTable, wanted));
            return Ok(());
        }
        let mut config = stored.config;
        config.general.smu_table = wanted;
        let answer: Result<ConfigStored, ClientError> = client.call(
            "config.put",
            json!({ "base_revision": stored.revision, "config": config }),
            ANSWER_WITHIN,
        );
        match answer {
            Ok(_) => {
                say!("{}", speech().smu_changed(wanted));
                if wanted {
                    say!("{}", speech().smu_risk());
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
    let on = config.general.smu_table;
    say!("{}", words.switch_line(Switch::SmuTable, on, !on));
    match info
        .processor
        .as_ref()
        .and_then(|processor| processor.smu.as_ref())
    {
        Some(smu) => {
            say!("{}", words.smu_state(&smu.state, smu.reason.as_deref()));
            if let Some(version) = smu.version {
                say!("{}", words.smu_version(version));
            }
            if let (Some(found), Some(expected)) = (smu.found_mhz, smu.expected_mhz) {
                say!("{}", words.smu_memory_clock(found, expected));
            }
            if smu.offered {
                say!("{}", words.smu_risk());
            }
        }
        // A service from before ADR-0183, or a processor that is not AMD's.
        None => say!("{}", words.silent_about(Switch::SmuTable)),
    }
}

/// Says why a change was not made, and how it would be.
fn refused() {
    eprintln!("{}", speech().needs_right(Deed::Switch(Switch::SmuTable)));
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
