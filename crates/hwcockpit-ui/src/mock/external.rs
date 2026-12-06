// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Whether a program asks to deliver sensors of its own
//! (ADR-0214).
//!
//! `--mock-external=asks`: a made-up program, "Wasser-Brücke"
//! (`wasser-bruecke`), which reads a water loop off a microcontroller, runs
//! under the made-up account `PC\Wasser` and asks [`ASKS_AFTER_MS`] after the
//! made-up service was opened to deliver three sensors: the water going in,
//! the pump's speed and the flow ([`request`]). The made-up service then
//! tells every connection `api.consent_requested`, writes the notice
//! `external_requested`, and lists the request in `api.consents.list` until
//! it is answered (`service.rs`):
//!
//! - allowed, the program enters `api_clients` of the made-up
//!   configuration, the notice `external_granted` is written, and its three
//!   sensors join the next layout under `ext/wasser-bruecke/…`, named
//!   "<sensor> (Wasser-Brücke)", their values wandering round 31 °C,
//!   2400 rpm and 90 l/h ([`probes`]);
//! - refused, the request is gone (`external_declined`), and nothing else
//!   changes; refused with nothing waiting, nothing changes at all and the
//!   answer is `not_found` (ADR-0270);
//! - taken back on the settings page (`revoke`, ADR-0270), the approval
//!   leaves the configuration (`external_revoked`) and the sensors leave the
//!   layout.
//!
//! Without the word no program asks and the list is empty. The made-up
//! session holds "Bedienen" in every case, which is what deciding takes.
//! The window's question about a new request is a dialog; until it is
//! built, the settings page's card answers the request with
//! the same two buttons.

use hwcockpit_config::ApiClient;
use hwcockpit_ipc::ConsentRequest;

use super::machine::{Probe, probe};
use super::signals::{cpu_heat, jitter, quantise, wave};

/// How long after the made-up service was opened the program asks, in
/// milliseconds (`ASKS_AFTER_MS`).
pub(crate) const ASKS_AFTER_MS: u64 = 4000;

/// The made-up account the program runs under, by SID - one the made-up
/// Windows knows as `PC\Wasser` (`accounts.rs`).
pub(crate) const PROGRAM_ACCOUNT: &str = "S-1-5-21-1000-2000-3000-1002";

/// The program's identifier (`PROGRAM.id`).
pub(crate) const PROGRAM_ID: &str = "wasser-bruecke";

/// The program's request, as the service lists it and announces it
/// (`PROGRAM`).
pub(crate) fn request() -> ConsentRequest {
    serde_json::from_value(serde_json::json!({
        "id": PROGRAM_ID,
        "name": "Wasser-Brücke",
        "account": PROGRAM_ACCOUNT,
        "account_name": r"PC\Wasser",
        "validity_s": 30,
        "sensors": [
            { "id": "wasser-ein", "name": "Wasser ein", "kind": "temperature" },
            { "id": "pumpe", "name": "Pumpe", "kind": "speed" },
            { "id": "durchfluss", "name": "Durchfluss", "kind": "flow" },
        ],
    }))
    .unwrap_or_else(|_| ConsentRequest {
        id: PROGRAM_ID.to_owned(),
        name: "Wasser-Brücke".to_owned(),
        account: PROGRAM_ACCOUNT.to_owned(),
        account_name: r"PC\Wasser".to_owned(),
        validity_s: 30,
        sensors: Vec::new(),
    })
}

/// The approval a request becomes once it is allowed (`approval_of`,
/// `approval_of` in the service).
pub(crate) fn approval_of(request: &ConsentRequest) -> ApiClient {
    ApiClient {
        id: request.id.clone(),
        name: request.name.clone(),
        account: request.account.clone(),
        validity_s: request.validity_s,
        sensors: request.sensors.clone(),
    }
}

/// How the made-up program's sensors read, by their identifier within it
/// (`READINGS`): the water slow and some degrees over the room, warming with
/// the load; the pump near its set speed with a little ripple; the flow
/// following the pump, in litres an hour.
fn reading(sensor: &str) -> Option<fn(f64) -> f64> {
    match sensor {
        "wasser-ein" => {
            Some(|t| quantise(29.5 + 3.0 * cpu_heat(t) + 0.4 * wave(t, 900.0, 0.0), 0.1))
        }
        "pumpe" => Some(|t| (2400.0 + 25.0 * wave(t, 240.0, 0.0) + 8.0 * jitter(t, 211.0)).round()),
        "durchfluss" => Some(|t| {
            quantise(
                90.0 + 2.0 * wave(t, 240.0, 0.0) + 0.6 * jitter(t, 212.0),
                0.1,
            )
        }),
        _ => None,
    }
}

/// The sensors of every program allowed, as the service's layout lists them
/// (`ext/<program>/<sensor>`, named "<sensor>
/// (<program>)"). The made-up program reads as above; any other in the
/// configuration sends nothing, and its sensors have no reading.
pub(crate) fn probes(clients: &[ApiClient]) -> Vec<Probe> {
    clients
        .iter()
        .flat_map(|client| {
            client.sensors.iter().map(move |sensor| {
                let read = if client.id == PROGRAM_ID {
                    reading(&sensor.id)
                } else {
                    None
                };
                let kind = match sensor.kind {
                    hwcockpit_config::ExternalKind::Temperature => "temperature",
                    hwcockpit_config::ExternalKind::Speed => "speed",
                    hwcockpit_config::ExternalKind::Flow => "flow",
                };
                probe(
                    &format!("ext/{}/{}", client.id, sensor.id),
                    kind,
                    &format!("{} ({})", sensor.name, client.name),
                    move |t| read.map(|read| read(t)),
                )
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    //! as far as it is this module's; what asking, allowing, refusing and
    //! taking back do to the made-up service is held in `service.rs`
    //! (`a_program_asks_is_allowed_taken_back_or_refused`).

    use super::*;

    #[test]
    fn the_program_runs_under_an_account_the_made_up_windows_knows() {
        let asked = request();
        assert_eq!(asked.sensors.len(), 3);
        assert_eq!(
            crate::mock::accounts::name_of(&asked.account).as_deref(),
            Some(asked.account_name.as_str())
        );
    }

    #[test]
    fn an_approval_brings_its_sensors_under_the_program_s_name() {
        let allowed = probes(&[approval_of(&request())]);
        let infos: Vec<_> = allowed.iter().map(|probe| probe.info.clone()).collect();
        assert_eq!(
            infos[1],
            serde_json::json!({
                "id": "ext/wasser-bruecke/pumpe",
                "kind": "speed",
                "name": "Pumpe (Wasser-Brücke)",
            })
        );
        let none = |_: usize| 0.0;
        let t = 1_790_000_000.0;
        let water = (allowed[0].read)(t, &none).expect("a reading");
        let pump = (allowed[1].read)(t, &none).expect("a reading");
        let flow = (allowed[2].read)(t, &none).expect("a reading");
        assert!((27.0..35.0).contains(&water), "{water}");
        assert!((2300.0..2500.0).contains(&pump), "{pump}");
        assert!((85.0..95.0).contains(&flow), "{flow}");
        // Another program's sensors read nothing.
        let other = ApiClient {
            id: "anderes".to_owned(),
            ..approval_of(&request())
        };
        assert_eq!((probes(&[other])[0].read)(t, &none), None);
    }
}
