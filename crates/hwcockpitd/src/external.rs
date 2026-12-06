// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The sensors a program delivers itself (F-025, ADR-0214).
//!
//! A program connects to the pipe, names itself and its sensors
//! (`external.register`), and once whoever may operate has allowed it - the
//! approval is kept in the configuration's `api_clients` - it sends values
//! (`external.push`). They stand under `ext/<program>/<sensor>` as any other
//! sensor's: on the sensors page, in the curve editor, behind a curve.
//!
//! Two halves, joined by [`Deliveries`]:
//!
//! - **The pipe's side** takes a registration and the values, on the
//!   protocol's threads. It holds what programs asked for and was not
//!   answered yet - in memory only, at most [`MAX_WAITING`] and
//!   [`MAX_WAITING_PER_ACCOUNT`] of one account, each for as long as the
//!   connection that asked is open (ADR-0268) - and the last value of every
//!   sensor allowed.
//! - **The source** ([`ExternalSensors`]) is read on a sampler thread of its
//!   own like every source that is only read (ADR-0060). Its layout is the
//!   approvals in force, so an allowed program's sensors stand in it from
//!   the service's start, without a reading until the program sends one,
//!   and stay when the program goes away. A value counts for the program's
//!   validity time and then no longer, and the outputs following it go to
//!   their error behaviour (ADR-0025).
//!
//! # What is believed
//!
//! Nothing beyond a number of the sensor's kind. A temperature outside the
//! range a curve's temperatures can be in is screened by the loop as any
//! sensor's is (`CurveScreen`, ADR-0206); a speed or a flow below nought, or
//! a number that is no number, is refused when it is sent. The emergency
//! rule never sees these: its source is the processor's own temperature
//! (`security-model.md`), and a program's sensor stands under `ext/`, a
//! prefix no processor's sensor has.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hwcockpit_config::{
    ApiClient, Config, DEFAULT_VALIDITY_S, EXTERNAL_PREFIX, ExternalKind, ExternalSensor,
    MAX_API_CLIENTS, MAX_EXTERNAL_SENSORS, MAX_NAME, MAX_VALIDITY_S, MIN_VALIDITY_S,
    is_external_id,
};
use hwcockpit_engine::backend::{
    BackendError, Inventory, Readings, SensorDescriptor, SensorSource,
};
use hwcockpit_engine::model::{SensorId, SensorKind, SensorValue};
use hwcockpit_ipc::error_code as code;
use hwcockpit_ipc::{ConsentRequest, ConsentState, ExternalRegister, RpcError};
use serde_json::json;
use tracing::{info, warn};

use crate::settings::Settings;

/// The code of the line said when a program asks to be allowed, which the
/// window's events page words (ADR-0057).
pub(crate) const EXTERNAL_REQUESTED: &str = "external_requested";

/// And when somebody allowed one.
pub(crate) const EXTERNAL_GRANTED: &str = "external_granted";

/// And when somebody refused one that asked.
pub(crate) const EXTERNAL_DECLINED: &str = "external_declined";

/// And when somebody took an approval back.
pub(crate) const EXTERNAL_REVOKED: &str = "external_revoked";

/// The most programs waiting to be allowed at once, over all accounts
/// together (decided on 2026-10-26 with the steps ADR-0214 is built in, and
/// kept beside the share of one account by ADR-0268).
pub(crate) const MAX_WAITING: usize = 8;

/// The most programs of one account waiting at once (ADR-0268): no account
/// can take every place and keep every other program from asking.
pub(crate) const MAX_WAITING_PER_ACCOUNT: usize = 2;

/// How close two values of one sensor may follow each other.
///
/// One value per sensor and second (ADR-0214, limits), measured with a tenth
/// of a second to spare: a program that sends once a second on a timer of
/// its own is a few milliseconds early now and then, and refusing it for
/// that would refuse the program the limit was made for.
pub(crate) const SPACING: Duration = Duration::from_millis(900);

/// A program that asked, as it asked.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Waiting {
    request: ConsentRequest,
    /// When it asked, as the count of requests: what a session that may
    /// operate was told of last is compared with it.
    seq: u64,
    /// The session that asked last, whose end takes the request off the
    /// list (ADR-0268).
    session: u64,
}

/// The last value of one sensor, and when it came.
#[derive(Debug, Clone, Copy)]
struct Delivered {
    /// `None` where the program said it has no reading.
    value: Option<f64>,
    at: Instant,
}

#[derive(Debug, Default)]
struct Held {
    /// By the sensor's whole identifier, `ext/<program>/<sensor>`.
    values: HashMap<String, Delivered>,
    /// In the order they asked.
    waiting: Vec<Waiting>,
    /// How many times a program asked, for the news of the sessions.
    asked: u64,
}

/// What programs asked for and what they delivered, shared by the pipe and
/// the source.
#[derive(Debug, Clone, Default)]
pub(crate) struct Deliveries(Arc<Mutex<Held>>);

/// Who a program runs as, as the pipe established it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Account {
    /// Its SID as text, as the approval keeps it.
    pub(crate) sid: String,
    /// Its name, `PC\name`, for the question the window asks.
    pub(crate) name: String,
}

impl Deliveries {
    fn held(&self) -> MutexGuard<'_, Held> {
        // A thread that panicked while holding this left a value or a
        // request half written at worst; what is there is still numbers.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes a program's registration, sent on the connection numbered
    /// `session`: `Granted` where its account and its identifier are allowed
    /// with every sensor it names, `Pending` where it waits for somebody who
    /// may operate - until that session ends at the latest (ADR-0268) -, or
    /// the refusal.
    ///
    /// # Errors
    ///
    /// `invalid_params` for a registration that breaks a rule of the
    /// approvals, `name_taken` for an identifier another account's program
    /// holds, `limit_reached` where as many programs as may be are allowed
    /// or waiting - `data.per_account` beside `data.max` where it is the
    /// account's share that is taken (ADR-0268).
    pub(crate) fn register(
        &self,
        config: &Config,
        account: &Account,
        session: u64,
        asked: &ExternalRegister,
    ) -> Result<ConsentState, RpcError> {
        let validity_s = asked.validity_s.unwrap_or(DEFAULT_VALIDITY_S);
        if let Some(problem) = malformed(asked, validity_s) {
            return Err(RpcError::with_data(
                code::INVALID_PARAMS,
                "invalid_params",
                json!({ "problem": problem }),
            ));
        }
        let same_account = |sid: &str| sid.trim().eq_ignore_ascii_case(&account.sid);
        let allowed = config
            .api_clients
            .iter()
            .find(|client| client.id == asked.id);
        let mut held = self.held();
        let waiting = held
            .waiting
            .iter()
            .position(|waiting| waiting.request.id == asked.id);

        let taken = allowed.is_some_and(|client| !same_account(&client.account))
            || waiting
                .and_then(|at| held.waiting.get(at))
                .is_some_and(|waiting| !same_account(&waiting.request.account));
        if taken {
            return Err(RpcError::with_data(
                code::NAME_TAKEN,
                "name_taken",
                json!({ "id": asked.id }),
            ));
        }

        if let Some(client) = allowed
            && covers(client, &asked.sensors)
        {
            // Asked again with nothing new: a program that lost the question
            // is not left with it.
            if let Some(at) = waiting {
                held.waiting.remove(at);
            }
            return Ok(ConsentState::Granted);
        }

        let request = ConsentRequest {
            id: asked.id.clone(),
            name: asked.name.clone(),
            account: account.sid.clone(),
            account_name: account.name.clone(),
            validity_s,
            sensors: asked.sensors.clone(),
        };
        if let Some(at) = waiting {
            // Asked again: the same question with what it asks now, and
            // news again only where that differs. It goes with the session
            // that asked last, which is the program's now (ADR-0268).
            let news = held
                .waiting
                .get(at)
                .is_some_and(|waiting| waiting.request != request);
            if news {
                held.asked += 1;
            }
            let seq = held.asked;
            if let Some(slot) = held.waiting.get_mut(at) {
                slot.session = session;
                if news {
                    slot.request = request;
                    slot.seq = seq;
                }
            }
            return Ok(ConsentState::Pending);
        }
        if allowed.is_none() && config.api_clients.len() >= MAX_API_CLIENTS {
            return Err(limit_reached(MAX_API_CLIENTS));
        }
        // The account's share before the places of all: where both are
        // taken, it is the share the account can do something about.
        let of_account = held
            .waiting
            .iter()
            .filter(|waiting| same_account(&waiting.request.account))
            .count();
        if of_account >= MAX_WAITING_PER_ACCOUNT {
            return Err(account_full());
        }
        if held.waiting.len() >= MAX_WAITING {
            return Err(limit_reached(MAX_WAITING));
        }
        // The account is not named here: that is the audit's alone
        // (ADR-0203), and the window shows it with the question.
        info!(
            code = EXTERNAL_REQUESTED,
            program = asked.id.as_str(),
            name = asked.name.as_str(),
            sensors = asked.sensors.len(),
            "a program asks to deliver sensors of its own (ADR-0214)"
        );
        held.asked += 1;
        let seq = held.asked;
        held.waiting.push(Waiting {
            request,
            seq,
            session,
        });
        Ok(ConsentState::Pending)
    }

    /// Takes the values a program sends, all of them or none, and says how
    /// many.
    ///
    /// # Errors
    ///
    /// `consent_required` where the program and its account are not
    /// allowed, `not_found` for a sensor it was not allowed, `invalid_params`
    /// for a value its kind cannot have, `too_often` for a second value of a
    /// sensor within [`SPACING`].
    pub(crate) fn push(
        &self,
        config: &Config,
        account: &Account,
        program: &str,
        values: &std::collections::BTreeMap<String, Option<f64>>,
        now: Instant,
    ) -> Result<u32, RpcError> {
        let Some(client) = config.api_clients.iter().find(|client| {
            client.id == program && client.account.trim().eq_ignore_ascii_case(&account.sid)
        }) else {
            return Err(RpcError::with_data(
                code::CONSENT_REQUIRED,
                "consent_required",
                json!({ "id": program }),
            ));
        };
        let mut taken: Vec<(String, Option<f64>)> = Vec::with_capacity(values.len());
        for (name, value) in values {
            let Some(sensor) = client.sensors.iter().find(|sensor| &sensor.id == name) else {
                return Err(RpcError::with_data(
                    code::NOT_FOUND,
                    "not_found",
                    json!({ "sensor": name }),
                ));
            };
            if let Some(value) = value
                && !believable(sensor.kind, *value)
            {
                return Err(RpcError::with_data(
                    code::INVALID_PARAMS,
                    "invalid_params",
                    json!({ "problem": format!("{name}: not a value of its kind"), "sensor": name }),
                ));
            }
            taken.push((client.sensor_id(sensor), *value));
        }
        let mut held = self.held();
        let early: Vec<&str> = values
            .keys()
            .zip(&taken)
            .filter(|(_, (id, _))| {
                held.values
                    .get(id)
                    .is_some_and(|last| now.saturating_duration_since(last.at) < SPACING)
            })
            .map(|(name, _)| name.as_str())
            .collect();
        if !early.is_empty() {
            return Err(RpcError::with_data(
                code::TOO_OFTEN,
                "too_often",
                json!({ "sensors": early }),
            ));
        }
        let count = u32::try_from(taken.len()).unwrap_or(u32::MAX);
        for (id, value) in taken {
            held.values.insert(id, Delivered { value, at: now });
        }
        Ok(count)
    }

    /// The reading of one sensor at `now`: its last value while it is
    /// younger than `validity`, else none.
    fn reading(&self, id: &str, validity: Duration, now: Instant) -> SensorValue {
        match self.held().values.get(id) {
            Some(Delivered {
                value: Some(value),
                at,
            }) if now.saturating_duration_since(*at) <= validity => SensorValue::valid(*value),
            _ => SensorValue::unavailable(),
        }
    }

    /// The programs waiting to be allowed, in the order they asked.
    pub(crate) fn waiting(&self) -> Vec<ConsentRequest> {
        self.held()
            .waiting
            .iter()
            .map(|waiting| waiting.request.clone())
            .collect()
    }

    /// What a session is to be told since it last looked, and what it knows
    /// afterwards: nothing at the first look, which only learns the count -
    /// a window that connects asks `api.consents.list` anyway - and every
    /// request asked or asked again since then.
    pub(crate) fn news(&self, known: Option<u64>) -> (u64, Vec<ConsentRequest>) {
        let held = self.held();
        let told = known.map_or_else(Vec::new, |known| {
            held.waiting
                .iter()
                .filter(|waiting| waiting.seq > known)
                .map(|waiting| waiting.request.clone())
                .collect()
        });
        (held.asked, told)
    }

    /// The request of a program, taken out of the waiting.
    pub(crate) fn take(&self, program: &str) -> Option<ConsentRequest> {
        let mut held = self.held();
        let at = held
            .waiting
            .iter()
            .position(|waiting| waiting.request.id == program)?;
        Some(held.waiting.remove(at).request)
    }

    /// Takes every request the session numbered `session` asked off the
    /// list, now that its connection closed (ADR-0268): a request goes with
    /// the session that asked, and a program that connects again asks
    /// again. What is decided is not touched - an approval is the
    /// configuration's, and a program allowed stays allowed under its
    /// account, also one whose request for more sensors goes here.
    pub(crate) fn disconnected(&self, session: u64) {
        let mut held = self.held();
        if !held
            .waiting
            .iter()
            .any(|waiting| waiting.session == session)
        {
            return;
        }
        let (gone, kept): (Vec<Waiting>, Vec<Waiting>) = std::mem::take(&mut held.waiting)
            .into_iter()
            .partition(|waiting| waiting.session == session);
        held.waiting = kept;
        drop(held);
        // The account is not named here either: that is the audit's alone
        // (ADR-0203).
        for waiting in gone {
            info!(
                program = waiting.request.id.as_str(),
                "a waiting program's connection closed - its request is off the list until it asks again (ADR-0268)"
            );
        }
    }

    /// Forgets every value of a program whose approval was taken back: one
    /// allowed again later starts without a reading.
    pub(crate) fn forget(&self, program: &str) {
        let prefix = format!("{EXTERNAL_PREFIX}/{program}/");
        self.held().values.retain(|id, _| !id.starts_with(&prefix));
    }
}

/// The approval a program's request becomes once somebody allows it: what
/// it asked for, under the account it asked from.
pub(crate) fn approval_of(request: &ConsentRequest) -> ApiClient {
    ApiClient {
        id: request.id.clone(),
        name: request.name.clone(),
        account: request.account.clone(),
        validity_s: request.validity_s,
        sensors: request.sensors.clone(),
    }
}

/// What is wrong with a registration by the approvals' rules, in English.
fn malformed(asked: &ExternalRegister, validity_s: u32) -> Option<String> {
    if !is_external_id(&asked.id) {
        return Some(format!(
            "id: 1 to {} lower case letters, digits and -",
            hwcockpit_config::MAX_EXTERNAL_ID
        ));
    }
    if asked.name.trim().is_empty() || asked.name.chars().count() > MAX_NAME {
        return Some(format!("name: 1 to {MAX_NAME} characters"));
    }
    if !plain(&asked.name) {
        return Some(PLAIN.to_owned());
    }
    if asked.sensors.is_empty() || asked.sensors.len() > MAX_EXTERNAL_SENSORS {
        return Some(format!("sensors: 1 to {MAX_EXTERNAL_SENSORS}"));
    }
    if !(MIN_VALIDITY_S..=MAX_VALIDITY_S).contains(&validity_s) {
        return Some(format!(
            "validity_s: {MIN_VALIDITY_S} to {MAX_VALIDITY_S} seconds"
        ));
    }
    let mut seen: Vec<&str> = Vec::with_capacity(asked.sensors.len());
    for sensor in &asked.sensors {
        if !is_external_id(&sensor.id) || seen.contains(&sensor.id.as_str()) {
            let shown: String = sensor.id.chars().take(MAX_NAME).collect();
            return Some(format!(
                "sensors: '{shown}' is no identifier, or is named twice"
            ));
        }
        if sensor.name.trim().is_empty() || sensor.name.chars().count() > MAX_NAME {
            return Some(format!(
                "sensors.{}.name: 1 to {MAX_NAME} characters",
                sensor.id
            ));
        }
        if !plain(&sensor.name) {
            return Some(format!("sensors.{}.{PLAIN}", sensor.id));
        }
        seen.push(&sensor.id);
    }
    None
}

/// Why a name was refused that holds a character [`plain`] keeps out.
const PLAIN: &str = "name: no control character and none that turns the text's direction";

/// Whether a name a program chose for itself or its sensors is plain text: no
/// control character, and none of the marks and embeddings that turn the
/// direction text is laid out in (U+061C, U+200E, U+200F, U+202A to U+202E,
/// U+2066 to U+2069). The window shows these names in the question whether to
/// allow the program; one of them could make `Prüfprogramm` read as another
/// name there, or set a line apart.
fn plain(name: &str) -> bool {
    !name.chars().any(|character| {
        character.is_control()
            || matches!(
                character,
                '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
            )
    })
}

/// Whether an approval covers every sensor named, each of the same kind.
fn covers(client: &ApiClient, sensors: &[ExternalSensor]) -> bool {
    sensors.iter().all(|asked| {
        client
            .sensors
            .iter()
            .any(|allowed| allowed.id == asked.id && allowed.kind == asked.kind)
    })
}

/// Whether a value can be one of its kind: a number, and no speed or flow
/// below nought. A temperature's range is the loop's to screen (ADR-0206).
fn believable(kind: ExternalKind, value: f64) -> bool {
    value.is_finite() && (kind == ExternalKind::Temperature || value >= 0.0)
}

fn limit_reached(max: usize) -> RpcError {
    RpcError::with_data(code::LIMIT_REACHED, "limit_reached", json!({ "max": max }))
}

/// The refusal of a request past an account's share (ADR-0268): `max` as
/// every `limit_reached` of the waiting says it, the places of all, and
/// `per_account` beside it, which tells the two apart.
fn account_full() -> RpcError {
    RpcError::with_data(
        code::LIMIT_REACHED,
        "limit_reached",
        json!({ "max": MAX_WAITING, "per_account": MAX_WAITING_PER_ACCOUNT }),
    )
}

/// The engine's kind for a program's.
fn kind_of(kind: ExternalKind) -> SensorKind {
    match kind {
        ExternalKind::Temperature => SensorKind::Temperature,
        ExternalKind::Speed => SensorKind::Speed,
        ExternalKind::Flow => SensorKind::Flow,
    }
}

/// The sensors of the programs allowed, as a source the sampler reads.
pub(crate) struct ExternalSensors {
    deliveries: Deliveries,
    settings: Settings,
    /// The approvals of the last enumeration.
    clients: Vec<ApiClient>,
    /// The configuration's revision last looked at, so that the approvals
    /// are compared only when it moved.
    seen: Option<u64>,
}

impl ExternalSensors {
    /// The source; nothing is read until it is sampled.
    pub(crate) fn new(deliveries: Deliveries, settings: Settings) -> Self {
        Self {
            deliveries,
            settings,
            clients: Vec::new(),
            seen: None,
        }
    }

    /// The approvals in force.
    fn allowed(&self) -> Vec<ApiClient> {
        self.settings.current().api_clients
    }
}

impl SensorSource for ExternalSensors {
    fn id(&self) -> &str {
        EXTERNAL_PREFIX
    }

    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        self.seen = Some(self.settings.revision());
        self.clients = self.allowed();
        let mut sensors = Vec::new();
        for client in &self.clients {
            for sensor in &client.sensors {
                let Ok(id) = SensorId::new(client.sensor_id(sensor)) else {
                    // The configuration's check holds the shape; this is a
                    // file that was not checked.
                    warn!(
                        program = client.id.as_str(),
                        sensor = sensor.id.as_str(),
                        "a program's sensor has no identifier the engine takes"
                    );
                    continue;
                };
                sensors.push(SensorDescriptor {
                    id,
                    kind: kind_of(sensor.kind),
                    name: format!("{} ({})", sensor.name, client.name),
                    wiring: None,
                });
            }
        }
        Ok(Inventory {
            sensors,
            controls: Vec::new(),
        })
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        let now = Instant::now();
        for client in &self.clients {
            let validity = Duration::from_secs(u64::from(client.validity_s));
            for sensor in &client.sensors {
                let id = client.sensor_id(sensor);
                if let Ok(sensor_id) = SensorId::new(id.as_str()) {
                    out.set(sensor_id, self.deliveries.reading(&id, validity, now));
                }
            }
        }
        Ok(())
    }

    fn changed(&mut self) -> bool {
        let revision = self.settings.revision();
        if self.seen == Some(revision) {
            return false;
        }
        self.seen = Some(revision);
        self.allowed() != self.clients
    }
}

#[cfg(test)]
mod tests;
