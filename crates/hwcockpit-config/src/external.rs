// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The programs allowed to deliver sensors of their own (F-025, ADR-0214).
//!
//! A program connects to the pipe, names itself and its sensors, and once
//! whoever may operate has allowed it, its values stand under
//! `ext/<program>/<sensor>` as any other sensor's. This section is what was
//! allowed: which program, under which account, with which sensors. A
//! program that asked and was not answered yet is not in it - the service
//! holds those in memory alone.
//!
//! A program is known by its account and the name it gives itself, not by
//! the file it runs from: a program of the same account can give the same
//! name, as it could write the same sensor file (ADR-0214, consequences).

use serde::{Deserialize, Serialize};

#[cfg(feature = "schema")]
use schemars::JsonSchema;

/// The prefix of the sensors a program delivers (`data-model.md`, 1).
pub const EXTERNAL_PREFIX: &str = "ext";

/// The most programs that may be allowed (ADR-0214).
pub const MAX_API_CLIENTS: usize = 8;

/// The most sensors one program may deliver (ADR-0214).
pub const MAX_EXTERNAL_SENSORS: usize = 32;

/// The longest identifier of a program or of one of its sensors.
pub const MAX_EXTERNAL_ID: usize = 32;

/// The shortest time a value may count, in seconds (ADR-0214).
pub const MIN_VALIDITY_S: u32 = 5;

/// The longest time a value may count, in seconds.
///
/// Five minutes: a value older than that says nothing about a water loop
/// that may have warmed by ten degrees since, and an output following it
/// should be in its error behaviour by then.
pub const MAX_VALIDITY_S: u32 = 300;

/// How long a value counts where the program names no time (ADR-0214).
pub const DEFAULT_VALIDITY_S: u32 = 30;

/// One program allowed to deliver sensors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ApiClient {
    /// The program's identifier, as it named itself - `wasser-bruecke`: the
    /// middle of its sensors' identifiers, `ext/wasser-bruecke/<sensor>`.
    /// Lower case letters, digits and `-`, at most [`MAX_EXTERNAL_ID`]
    /// characters ([`is_external_id`]); one program per identifier, whatever
    /// the account, so that two programs never stand under one name.
    pub id: String,
    /// The name the program gave itself, as the window shows it -
    /// `Wasser-Brücke`.
    pub name: String,
    /// The account the program runs under, by its SID as text, as the
    /// operators in `security` are: a SID stays when an account is renamed.
    /// The window shows the account's name.
    pub account: String,
    /// How long a value counts after it came, in seconds, between
    /// [`MIN_VALIDITY_S`] and [`MAX_VALIDITY_S`]; [`DEFAULT_VALIDITY_S`] where
    /// the file does not say. Past it the sensor has no reading, and an
    /// output following it goes to its error behaviour (ADR-0025).
    #[serde(default = "default_validity")]
    pub validity_s: u32,
    /// The sensors it was allowed to deliver, in the order it named them.
    #[serde(default)]
    pub sensors: Vec<ExternalSensor>,
}

/// One sensor a program delivers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ExternalSensor {
    /// The sensor's identifier within its program - `wasser-ein`, the last
    /// part of `ext/wasser-bruecke/wasser-ein`. The same rule as the
    /// program's.
    pub id: String,
    /// The name the program gave it - `Wasser ein`.
    pub name: String,
    /// What it measures.
    pub kind: ExternalKind,
}

/// What a program's sensor may measure (ADR-0214): what a water
/// loop reports. A curve follows temperatures only, as it does any sensor's;
/// a speed and a flow are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ExternalKind {
    /// Degrees Celsius.
    Temperature,
    /// Revolutions per minute - a pump's or a fan's the program reads.
    Speed,
    /// Litres per hour.
    Flow,
}

fn default_validity() -> u32 {
    DEFAULT_VALIDITY_S
}

impl ApiClient {
    /// The identifier a sensor of this program stands under,
    /// `ext/<program>/<sensor>`.
    #[must_use]
    pub fn sensor_id(&self, sensor: &ExternalSensor) -> String {
        format!("{EXTERNAL_PREFIX}/{}/{}", self.id, sensor.id)
    }
}

/// Whether a text is a program's or a sensor's identifier: one to
/// [`MAX_EXTERNAL_ID`] characters, each a lower case letter, a digit or `-`
/// (decided on 2026-10-26 with the steps ADR-0214 is built in;
/// `docs/02-architecture/data-model.md`, section 7).
#[must_use]
pub fn is_external_id(text: &str) -> bool {
    (1..=MAX_EXTERNAL_ID).contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_identifier_is_lower_case_letters_digits_and_hyphens() {
        assert!(is_external_id("wasser-bruecke"));
        assert!(is_external_id("a"));
        assert!(is_external_id("loop-2"));
        assert!(is_external_id(&"a".repeat(MAX_EXTERNAL_ID)));

        assert!(!is_external_id(""));
        assert!(!is_external_id(&"a".repeat(MAX_EXTERNAL_ID + 1)));
        assert!(!is_external_id("Wasser"));
        assert!(!is_external_id("wasser brücke"));
        assert!(!is_external_id("wasser_bruecke"));
        assert!(!is_external_id("wasser.bruecke"));
        assert!(!is_external_id("ext/wasser"));
        // Counted in bytes and every byte checked: a letter outside ASCII is
        // refused, not counted as one.
        assert!(!is_external_id("brücke"));
    }

    #[test]
    fn a_sensor_stands_under_its_program() {
        let client = ApiClient {
            id: "wasser-bruecke".to_owned(),
            name: "Wasser-Brücke".to_owned(),
            account: "S-1-5-21-1-2-3-1001".to_owned(),
            validity_s: DEFAULT_VALIDITY_S,
            sensors: Vec::new(),
        };
        let sensor = ExternalSensor {
            id: "wasser-ein".to_owned(),
            name: "Wasser ein".to_owned(),
            kind: ExternalKind::Temperature,
        };

        assert_eq!(client.sensor_id(&sensor), "ext/wasser-bruecke/wasser-ein");
    }

    #[test]
    fn a_program_without_a_time_counts_its_values_thirty_seconds() {
        let client: ApiClient = serde_json::from_value(serde_json::json!({
            "id": "w", "name": "W", "account": "S-1-5-21-1-2-3-1001",
            "sensors": [{ "id": "a", "name": "A", "kind": "flow" }]
        }))
        .expect("an approval");

        assert_eq!(client.validity_s, DEFAULT_VALIDITY_S);
        assert_eq!(client.sensors[0].kind, ExternalKind::Flow);
    }

    #[test]
    fn a_kind_a_program_may_not_deliver_is_not_read() {
        let refused = serde_json::from_value::<ExternalSensor>(serde_json::json!({
            "id": "a", "name": "A", "kind": "voltage"
        }));

        assert!(refused.is_err());
    }
}
