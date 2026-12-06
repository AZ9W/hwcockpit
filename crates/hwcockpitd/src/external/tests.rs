// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::BTreeMap;

use hwcockpit_config::{ApiClient, Config, ExternalKind, ExternalSensor};

use super::*;
use crate::testing::Scratch;

const MINE: &str = "S-1-5-21-1-2-3-1001";
const THEIRS: &str = "S-1-5-21-1-2-3-1002";

/// The connection a test's program asks on, unless it says another.
const SESSION: u64 = 1;

fn account(sid: &str) -> Account {
    Account {
        sid: sid.to_owned(),
        name: format!("PC\\{}", sid.rsplit('-').next().unwrap_or(sid)),
    }
}

fn sensor(id: &str, kind: ExternalKind) -> ExternalSensor {
    ExternalSensor {
        id: id.to_owned(),
        name: id.to_owned(),
        kind,
    }
}

/// The water loop's program: the water going in, the pump, the flow.
fn water() -> Vec<ExternalSensor> {
    vec![
        sensor("wasser-ein", ExternalKind::Temperature),
        sensor("pumpe", ExternalKind::Speed),
        sensor("durchfluss", ExternalKind::Flow),
    ]
}

fn registration(id: &str, sensors: Vec<ExternalSensor>) -> ExternalRegister {
    let mut asked: ExternalRegister = serde_json::from_value(serde_json::json!({
        "id": id, "name": "Wasser-Brücke", "sensors": []
    }))
    .expect("a registration");
    asked.sensors = sensors;
    asked
}

fn allowed(id: &str, sid: &str, sensors: Vec<ExternalSensor>) -> ApiClient {
    ApiClient {
        id: id.to_owned(),
        name: "Wasser-Brücke".to_owned(),
        account: sid.to_owned(),
        validity_s: 10,
        sensors,
    }
}

fn config_with(clients: Vec<ApiClient>) -> Config {
    Config {
        api_clients: clients,
        ..Config::default()
    }
}

fn values(pairs: &[(&str, Option<f64>)]) -> BTreeMap<String, Option<f64>> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), *value))
        .collect()
}

/// What a sensor reads at `now`, as a number or none.
fn value_at(deliveries: &Deliveries, id: &str, validity: Duration, now: Instant) -> Option<f64> {
    deliveries.reading(id, validity, now).as_valid()
}

fn refused_with<T: std::fmt::Debug>(outcome: Result<T, RpcError>) -> (i32, String) {
    let error = outcome.expect_err("refused");
    (error.code, error.message)
}

/// ADR-0214: a program that is not allowed waits, and one allowed with
/// every sensor it names delivers at once.
#[test]
fn a_program_waits_until_it_is_allowed_and_then_is_granted() {
    let deliveries = Deliveries::default();
    let asked = registration("wasser-bruecke", water());

    let state = deliveries
        .register(&Config::default(), &account(MINE), SESSION, &asked)
        .expect("taken");
    assert_eq!(state, ConsentState::Pending);
    let waiting = deliveries.waiting();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].account, MINE);
    assert_eq!(waiting[0].account_name, "PC\\1001");
    assert_eq!(waiting[0].validity_s, DEFAULT_VALIDITY_S);
    assert_eq!(waiting[0].sensors, water());

    let config = config_with(vec![allowed("wasser-bruecke", MINE, water())]);
    let state = deliveries
        .register(&config, &account(MINE), SESSION, &asked)
        .expect("taken");
    assert_eq!(state, ConsentState::Granted);
    assert_eq!(deliveries.waiting().len(), 0, "nothing left to ask");
}

/// Decided with the steps: a program that names more sensors later is
/// asked again, one that names fewer is not, and a sensor of another kind
/// is a new one.
#[test]
fn a_program_is_asked_again_for_what_it_was_not_allowed() {
    let deliveries = Deliveries::default();
    let config = config_with(vec![allowed("wasser-bruecke", MINE, water())]);

    let fewer = registration("wasser-bruecke", water()[..1].to_vec());
    assert_eq!(
        deliveries.register(&config, &account(MINE), SESSION, &fewer),
        Ok(ConsentState::Granted)
    );

    let mut more = water();
    more.push(sensor("wasser-aus", ExternalKind::Temperature));
    assert_eq!(
        deliveries.register(
            &config,
            &account(MINE),
            SESSION,
            &registration("wasser-bruecke", more)
        ),
        Ok(ConsentState::Pending)
    );

    let mut other_kind = water();
    other_kind[2].kind = ExternalKind::Speed;
    assert_eq!(
        deliveries.register(
            &config,
            &account(MINE),
            SESSION,
            &registration("wasser-bruecke", other_kind.clone())
        ),
        Ok(ConsentState::Pending)
    );
    // Asked again, the request is replaced rather than added.
    let waiting = deliveries.waiting();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].sensors, other_kind);
}

/// Decided with the steps: one program per identifier, whatever the
/// account - whether the other one is allowed or only waiting.
#[test]
fn a_name_another_account_holds_is_taken() {
    let deliveries = Deliveries::default();
    let config = config_with(vec![allowed("wasser-bruecke", THEIRS, water())]);
    assert_eq!(
        refused_with(deliveries.register(
            &config,
            &account(MINE),
            SESSION,
            &registration("wasser-bruecke", water())
        )),
        (code::NAME_TAKEN, "name_taken".to_owned())
    );

    deliveries
        .register(
            &Config::default(),
            &account(THEIRS),
            SESSION,
            &registration("pumpe", water()),
        )
        .expect("waiting");
    assert_eq!(
        refused_with(deliveries.register(
            &Config::default(),
            &account(MINE),
            SESSION,
            &registration("pumpe", water())
        )),
        (code::NAME_TAKEN, "name_taken".to_owned())
    );
    // The same account is the same program, compared as a SID is.
    assert_eq!(
        deliveries.register(
            &Config::default(),
            &account(&THEIRS.to_lowercase()),
            SESSION,
            &registration("pumpe", water())
        ),
        Ok(ConsentState::Pending)
    );
}

/// ADR-0214, limits: eight programs may be allowed, and eight may wait - a
/// ninth is refused either way, and one allowed already may still ask for more.
/// The eight in all stay beside the two of one account (ADR-0268): it takes
/// four accounts to fill them, and a fifth is told of the places of all, not of
/// a share.
#[test]
fn no_more_programs_than_may_be_ask() {
    let deliveries = Deliveries::default();
    let sid = |n: usize| format!("S-1-5-21-1-2-3-{}", 2000 + n / MAX_WAITING_PER_ACCOUNT);
    for n in 0..MAX_WAITING {
        deliveries
            .register(
                &Config::default(),
                &account(&sid(n)),
                SESSION,
                &registration(&format!("p{n}"), water()),
            )
            .expect("waiting");
    }
    assert_eq!(deliveries.waiting().len(), MAX_WAITING);
    let refused = deliveries
        .register(
            &Config::default(),
            &account(MINE),
            SESSION,
            &registration("p-late", water()),
        )
        .expect_err("refused");
    assert_eq!(refused.code, code::LIMIT_REACHED);
    assert_eq!(
        refused.data.expect("data"),
        serde_json::json!({ "max": MAX_WAITING })
    );

    let full = config_with(
        (0..MAX_API_CLIENTS)
            .map(|n| allowed(&format!("a{n}"), MINE, water()))
            .collect(),
    );
    let deliveries = Deliveries::default();
    let refused = deliveries
        .register(
            &full,
            &account(MINE),
            SESSION,
            &registration("a-late", water()),
        )
        .expect_err("refused");
    assert_eq!(refused.code, code::LIMIT_REACHED);
    assert_eq!(refused.data.expect("data")["max"], MAX_API_CLIENTS);

    let mut more = water();
    more.push(sensor("wasser-aus", ExternalKind::Temperature));
    assert_eq!(
        deliveries.register(&full, &account(MINE), SESSION, &registration("a0", more)),
        Ok(ConsentState::Pending)
    );
}

/// A registration that breaks a rule of the approvals is refused before
/// anybody is asked, each rule at its bound.
#[test]
fn a_registration_is_held_to_the_rules_of_the_approvals() {
    let deliveries = Deliveries::default();
    let config = Config::default();
    let mine = account(MINE);
    let many: Vec<ExternalSensor> = (0..MAX_EXTERNAL_SENSORS)
        .map(|n| sensor(&format!("s{n}"), ExternalKind::Temperature))
        .collect();

    let mut fine = registration(&"p".repeat(hwcockpit_config::MAX_EXTERNAL_ID), many.clone());
    fine.validity_s = Some(MIN_VALIDITY_S);
    assert_eq!(
        deliveries.register(&config, &mine, SESSION, &fine),
        Ok(ConsentState::Pending)
    );
    let mut fine = registration("q", water());
    fine.validity_s = Some(MAX_VALIDITY_S);
    assert_eq!(
        deliveries.register(&config, &mine, SESSION, &fine),
        Ok(ConsentState::Pending)
    );

    let mut too_many = many;
    too_many.push(sensor("s-late", ExternalKind::Temperature));
    let mut cases: Vec<ExternalRegister> = vec![
        registration(&"p".repeat(hwcockpit_config::MAX_EXTERNAL_ID + 1), water()),
        registration("Wasser", water()),
        registration("w", Vec::new()),
        registration("w", too_many),
        registration(
            "w",
            vec![
                sensor("a", ExternalKind::Flow),
                sensor("a", ExternalKind::Flow),
            ],
        ),
        registration("w", vec![sensor("a b", ExternalKind::Flow)]),
    ];
    let mut early = registration("w", water());
    early.validity_s = Some(MIN_VALIDITY_S - 1);
    cases.push(early);
    let mut late = registration("w", water());
    late.validity_s = Some(MAX_VALIDITY_S + 1);
    cases.push(late);
    let mut nameless = registration("w", water());
    nameless.name = " ".to_owned();
    cases.push(nameless);
    let mut unnamed_sensor = registration("w", water());
    unnamed_sensor.sensors[0].name = String::new();
    cases.push(unnamed_sensor);
    // Names that turn the text's direction, or hold a control character, are
    // refused - the program's and a sensor's.
    for name in ["Pr\u{202E}gramm", "zwei\nZeilen", "a\u{2066}b"] {
        let mut turned = registration("w", water());
        turned.name = name.to_owned();
        cases.push(turned);
        let mut turned_sensor = registration("w", water());
        turned_sensor.sensors[0].name = name.to_owned();
        cases.push(turned_sensor);
    }

    for case in cases {
        assert_eq!(
            refused_with(deliveries.register(&config, &mine, SESSION, &case)),
            (code::INVALID_PARAMS, "invalid_params".to_owned()),
            "{case:?}"
        );
    }
    assert_eq!(deliveries.waiting().len(), 2, "nothing refused was kept");
}

/// ADR-0214: no value is taken before the program is allowed, under its own
/// account, for a sensor it was allowed.
#[test]
fn a_value_is_taken_only_from_a_program_allowed_for_that_sensor() {
    let deliveries = Deliveries::default();
    let now = Instant::now();
    let one = values(&[("wasser-ein", Some(31.5))]);

    assert_eq!(
        refused_with(deliveries.push(
            &Config::default(),
            &account(MINE),
            "wasser-bruecke",
            &one,
            now
        )),
        (code::CONSENT_REQUIRED, "consent_required".to_owned())
    );
    let config = config_with(vec![allowed("wasser-bruecke", MINE, water())]);
    assert_eq!(
        refused_with(deliveries.push(&config, &account(THEIRS), "wasser-bruecke", &one, now)),
        (code::CONSENT_REQUIRED, "consent_required".to_owned())
    );
    assert_eq!(
        refused_with(deliveries.push(
            &config,
            &account(MINE),
            "wasser-bruecke",
            &values(&[("wasser-ein", Some(31.5)), ("vrm", Some(60.0))]),
            now
        )),
        (code::NOT_FOUND, "not_found".to_owned())
    );
    for bad in [
        values(&[("pumpe", Some(-1.0))]),
        values(&[("durchfluss", Some(-0.5))]),
        values(&[("wasser-ein", Some(f64::INFINITY))]),
    ] {
        assert_eq!(
            refused_with(deliveries.push(&config, &account(MINE), "wasser-bruecke", &bad, now)),
            (code::INVALID_PARAMS, "invalid_params".to_owned()),
            "{bad:?}"
        );
    }
    // Nothing of a refused request was taken.
    assert_eq!(
        value_at(
            &deliveries,
            "ext/wasser-bruecke/wasser-ein",
            Duration::from_secs(10),
            now
        ),
        None
    );

    let taken = deliveries
        .push(
            &config,
            &account(MINE),
            "wasser-bruecke",
            &values(&[
                ("wasser-ein", Some(-2.0)),
                ("pumpe", Some(0.0)),
                ("durchfluss", None),
            ]),
            now,
        )
        .expect("taken");
    assert_eq!(taken, 3);
    assert_eq!(
        value_at(
            &deliveries,
            "ext/wasser-bruecke/wasser-ein",
            Duration::from_secs(10),
            now
        ),
        Some(-2.0)
    );
}

/// ADR-0214, limits: one value per sensor and second - a second one within
/// [`SPACING`] refuses the whole request, and another sensor is not held up.
#[test]
fn a_second_value_within_a_second_is_too_often() {
    let deliveries = Deliveries::default();
    let config = config_with(vec![allowed("wasser-bruecke", MINE, water())]);
    let mine = account(MINE);
    let start = Instant::now();
    deliveries
        .push(
            &config,
            &mine,
            "wasser-bruecke",
            &values(&[("wasser-ein", Some(30.0))]),
            start,
        )
        .expect("taken");

    let early = start + SPACING.saturating_sub(Duration::from_millis(1));
    let refused = deliveries
        .push(
            &config,
            &mine,
            "wasser-bruecke",
            &values(&[("wasser-ein", Some(31.0)), ("pumpe", Some(2400.0))]),
            early,
        )
        .expect_err("too often");
    assert_eq!(refused.code, code::TOO_OFTEN);
    assert_eq!(
        refused.data.expect("data")["sensors"],
        serde_json::json!(["wasser-ein"])
    );
    let validity = Duration::from_secs(10);
    assert_eq!(
        value_at(
            &deliveries,
            "ext/wasser-bruecke/wasser-ein",
            validity,
            early
        ),
        Some(30.0)
    );
    assert_eq!(
        value_at(&deliveries, "ext/wasser-bruecke/pumpe", validity, early),
        None,
        "nothing of the refused request was taken"
    );

    assert_eq!(
        deliveries.push(
            &config,
            &mine,
            "wasser-bruecke",
            &values(&[("pumpe", Some(2400.0))]),
            early
        ),
        Ok(1)
    );
    assert_eq!(
        deliveries.push(
            &config,
            &mine,
            "wasser-bruecke",
            &values(&[("wasser-ein", Some(31.0))]),
            start + SPACING
        ),
        Ok(1)
    );
}

/// ADR-0214: a value counts for the program's validity time and no longer,
/// and `null` is no reading at once.
#[test]
fn a_value_counts_for_its_validity_time_and_null_for_nothing() {
    let deliveries = Deliveries::default();
    let config = config_with(vec![allowed("wasser-bruecke", MINE, water())]);
    let start = Instant::now();
    deliveries
        .push(
            &config,
            &account(MINE),
            "wasser-bruecke",
            &values(&[("wasser-ein", Some(30.0))]),
            start,
        )
        .expect("taken");
    let validity = Duration::from_secs(10);
    let id = "ext/wasser-bruecke/wasser-ein";

    assert_eq!(
        value_at(&deliveries, id, validity, start + validity),
        Some(30.0)
    );
    assert_eq!(
        value_at(
            &deliveries,
            id,
            validity,
            start + validity + Duration::from_millis(1)
        ),
        None
    );

    deliveries
        .push(
            &config,
            &account(MINE),
            "wasser-bruecke",
            &values(&[("wasser-ein", None)]),
            start + validity,
        )
        .expect("taken");
    assert_eq!(value_at(&deliveries, id, validity, start + validity), None);
}

/// The source with these approvals, in a configuration of its own.
fn source_with(clients: Vec<ApiClient>) -> (ExternalSensors, Deliveries, Settings, Scratch) {
    let scratch = Scratch::new();
    let settings = Settings::new(
        crate::settings::Store::at(scratch.path()),
        config_with(clients),
    );
    let deliveries = Deliveries::default();
    (
        ExternalSensors::new(deliveries.clone(), settings.clone()),
        deliveries,
        settings,
        scratch,
    )
}

/// ADR-0214: the layout is the approvals in force - every sensor of every
/// program allowed, under `ext/`, of its kind, named with its program.
#[test]
fn the_source_offers_every_sensor_allowed() {
    let (mut source, _, _, _scratch) = source_with(vec![
        allowed("wasser-bruecke", MINE, water()),
        allowed(
            "vrm",
            THEIRS,
            vec![sensor("spannungswandler", ExternalKind::Temperature)],
        ),
    ]);

    let inventory = source.enumerate().expect("enumerated");
    let offered: Vec<(&str, SensorKind, &str)> = inventory
        .sensors
        .iter()
        .map(|sensor| (sensor.id.as_str(), sensor.kind, sensor.name.as_str()))
        .collect();
    assert_eq!(
        offered,
        [
            (
                "ext/wasser-bruecke/wasser-ein",
                SensorKind::Temperature,
                "wasser-ein (Wasser-Brücke)"
            ),
            (
                "ext/wasser-bruecke/pumpe",
                SensorKind::Speed,
                "pumpe (Wasser-Brücke)"
            ),
            (
                "ext/wasser-bruecke/durchfluss",
                SensorKind::Flow,
                "durchfluss (Wasser-Brücke)"
            ),
            (
                "ext/vrm/spannungswandler",
                SensorKind::Temperature,
                "spannungswandler (Wasser-Brücke)"
            ),
        ]
    );
    assert_eq!(inventory.controls.len(), 0, "sensors only, never outputs");
}

/// ADR-0214: the sensors read what the program sent, and none where it sent
/// nothing - a program that went away leaves them standing without a
/// reading.
#[test]
fn the_source_reads_what_was_delivered_and_nothing_else() {
    let (mut source, deliveries, settings, _scratch) =
        source_with(vec![allowed("wasser-bruecke", MINE, water())]);
    source.enumerate().expect("enumerated");
    deliveries
        .push(
            &settings.current(),
            &account(MINE),
            "wasser-bruecke",
            &values(&[("wasser-ein", Some(31.5))]),
            Instant::now(),
        )
        .expect("taken");

    let mut readings = Readings::new();
    source.read(&mut readings).expect("read");
    let id = |text: &str| SensorId::new(text).expect("an identifier");
    assert_eq!(
        readings
            .get(&id("ext/wasser-bruecke/wasser-ein"))
            .map(SensorValue::as_valid),
        Some(Some(31.5))
    );
    assert_eq!(
        readings
            .get(&id("ext/wasser-bruecke/pumpe"))
            .map(SensorValue::as_valid),
        Some(None)
    );
}

/// Decided with the steps: the source follows the approvals - a program
/// allowed comes in, one taken back leaves at once - and looks only when
/// the configuration's revision moved.
#[test]
fn the_source_follows_the_approvals() {
    let (mut source, _, settings, _scratch) = source_with(Vec::new());
    assert_eq!(source.enumerate().expect("enumerated").sensors.len(), 0);
    assert!(!source.changed(), "nothing moved");

    settings
        .writable()
        .expect("writable")
        .amend("test", |config| {
            config.api_clients = vec![allowed("wasser-bruecke", MINE, water())];
        })
        .expect("stored");
    assert!(source.changed());
    assert_eq!(source.enumerate().expect("enumerated").sensors.len(), 3);
    assert!(!source.changed(), "the same approvals");

    settings
        .writable()
        .expect("writable")
        .amend("test", |config| config.general.history_minutes = 30)
        .expect("stored");
    assert!(!source.changed(), "another part of the file changed");

    settings
        .writable()
        .expect("writable")
        .amend("test", |config| config.api_clients.clear())
        .expect("stored");
    assert!(source.changed());
    assert_eq!(source.enumerate().expect("enumerated").sensors.len(), 0);
}

/// `security-model.md`: the emergency rule never follows a program's
/// sensor. Its source is the processor's, and whatever a program calls
/// itself, its sensors stand under `ext/` - a program named `cpu` cannot
/// offer `cpu/0/temp/package`.
#[test]
fn a_program_s_sensor_is_never_the_processor_s() {
    let (mut source, _, _, _scratch) = source_with(vec![allowed(
        "cpu",
        MINE,
        vec![sensor("0", ExternalKind::Temperature)],
    )]);

    assert_eq!(source.id(), "ext");
    let inventory = source.enumerate().expect("enumerated");
    assert_eq!(inventory.sensors[0].id.as_str(), "ext/cpu/0");
    assert!(
        inventory
            .sensors
            .iter()
            .all(|sensor| sensor.id.as_str().starts_with("ext/"))
    );
}

/// ADR-0214: a session is told of a request once - nothing at its first
/// look, every request asked since, and one asked again only where it asks
/// something else.
#[test]
fn a_request_is_news_once() {
    let deliveries = Deliveries::default();
    let config = Config::default();
    let mine = account(MINE);
    deliveries
        .register(&config, &mine, SESSION, &registration("alt", water()))
        .expect("waiting");

    let (known, told) = deliveries.news(None);
    assert_eq!(told.len(), 0, "the first look only learns the count");
    assert_eq!(deliveries.news(Some(known)).1.len(), 0, "nothing new");

    deliveries
        .register(
            &config,
            &mine,
            SESSION,
            &registration("wasser-bruecke", water()),
        )
        .expect("waiting");
    let (known, told) = deliveries.news(Some(known));
    assert_eq!(
        told.iter()
            .map(|request| request.id.as_str())
            .collect::<Vec<_>>(),
        ["wasser-bruecke"]
    );

    deliveries
        .register(
            &config,
            &mine,
            SESSION,
            &registration("wasser-bruecke", water()),
        )
        .expect("waiting");
    assert_eq!(
        deliveries.news(Some(known)).1.len(),
        0,
        "asked again, the same"
    );
    let mut more = water();
    more.push(sensor("wasser-aus", ExternalKind::Temperature));
    deliveries
        .register(
            &config,
            &mine,
            SESSION,
            &registration("wasser-bruecke", more),
        )
        .expect("waiting");
    assert_eq!(deliveries.news(Some(known)).1[0].sensors.len(), 4);
}

/// A request taken is no longer waiting, and an approval taken back takes
/// its program's values with it and no other's.
#[test]
fn a_request_is_taken_and_a_program_forgotten() {
    let deliveries = Deliveries::default();
    let mine = account(MINE);
    deliveries
        .register(
            &Config::default(),
            &mine,
            SESSION,
            &registration("wasser-bruecke", water()),
        )
        .expect("waiting");
    assert_eq!(
        deliveries.take("wasser-bruecke").map(|request| request.id),
        Some("wasser-bruecke".to_owned())
    );
    assert_eq!(deliveries.take("wasser-bruecke"), None);
    assert_eq!(deliveries.waiting().len(), 0);

    let config = config_with(vec![
        allowed("wasser-bruecke", MINE, water()),
        allowed("wasser", MINE, water()),
    ]);
    let now = Instant::now();
    for program in ["wasser-bruecke", "wasser"] {
        deliveries
            .push(
                &config,
                &mine,
                program,
                &values(&[("wasser-ein", Some(30.0))]),
                now,
            )
            .expect("taken");
    }
    deliveries.forget("wasser");
    let validity = Duration::from_secs(10);
    assert_eq!(
        value_at(&deliveries, "ext/wasser/wasser-ein", validity, now),
        None
    );
    assert_eq!(
        value_at(&deliveries, "ext/wasser-bruecke/wasser-ein", validity, now),
        Some(30.0),
        "a program whose name begins the same is not forgotten with it"
    );
}

/// The ids of the programs waiting, in the order they asked.
fn waiting_ids(deliveries: &Deliveries) -> Vec<String> {
    deliveries
        .waiting()
        .into_iter()
        .map(|request| request.id)
        .collect()
}

/// ADR-0268: two programs of one account wait, and a third is refused with
/// `limit_reached`, `data.per_account` 2 beside `data.max`. Another account is
/// not held up by it; a program asking again takes no place more; the account
/// is compared as a SID is; one allowed that asks for more counts with the
/// account's share, and one asking with nothing new is granted whatever waits.
#[test]
fn an_account_waits_with_two_programs_and_no_more() {
    let deliveries = Deliveries::default();
    let config = config_with(vec![allowed("a0", MINE, water())]);
    let mine = account(MINE);
    for id in ["p1", "p2"] {
        assert_eq!(
            deliveries.register(&config, &mine, SESSION, &registration(id, water())),
            Ok(ConsentState::Pending)
        );
    }

    let refused = deliveries
        .register(&config, &mine, SESSION, &registration("p3", water()))
        .expect_err("a third");
    assert_eq!(
        (refused.code, refused.message.as_str()),
        (code::LIMIT_REACHED, "limit_reached")
    );
    assert_eq!(
        refused.data,
        Some(serde_json::json!({ "max": MAX_WAITING, "per_account": 2 }))
    );
    assert_eq!(MAX_WAITING_PER_ACCOUNT, 2);

    assert_eq!(
        deliveries.register(
            &config,
            &account(THEIRS),
            SESSION,
            &registration("p3", water())
        ),
        Ok(ConsentState::Pending),
        "another account asks all the same"
    );
    let mut more = water();
    more.push(sensor("wasser-aus", ExternalKind::Temperature));
    assert_eq!(
        deliveries.register(&config, &mine, SESSION, &registration("p1", more.clone())),
        Ok(ConsentState::Pending),
        "asked again, it keeps its place"
    );
    assert_eq!(
        refused_with(deliveries.register(
            &config,
            &account(&MINE.to_lowercase()),
            SESSION,
            &registration("p4", water())
        )),
        (code::LIMIT_REACHED, "limit_reached".to_owned()),
        "the same account, written otherwise"
    );
    assert_eq!(
        refused_with(deliveries.register(&config, &mine, SESSION, &registration("a0", more))),
        (code::LIMIT_REACHED, "limit_reached".to_owned()),
        "asking for more is waiting too"
    );
    assert_eq!(
        deliveries.register(&config, &mine, SESSION, &registration("a0", water())),
        Ok(ConsentState::Granted),
        "nothing new to ask"
    );
    assert_eq!(waiting_ids(&deliveries), ["p1", "p2", "p3"]);

    // A request decided gives its place back.
    deliveries.take("p1");
    assert_eq!(
        deliveries.register(&config, &mine, SESSION, &registration("p4", water())),
        Ok(ConsentState::Pending)
    );
}

/// ADR-0268: when the connection that asked closes, its requests leave the list
/// and no other session's; the account's places are free again; and a program
/// that connects again asks again - news to whoever may allow it, as the first
/// time.
#[test]
fn a_request_goes_with_the_session_that_asked() {
    let deliveries = Deliveries::default();
    let config = Config::default();
    let mine = account(MINE);
    deliveries
        .register(&config, &mine, 1, &registration("wasser-bruecke", water()))
        .expect("waiting");
    deliveries
        .register(&config, &mine, 1, &registration("licht", water()))
        .expect("waiting");
    deliveries
        .register(
            &config,
            &account(THEIRS),
            2,
            &registration("pumpe", water()),
        )
        .expect("waiting");
    let (known, _) = deliveries.news(None);

    deliveries.disconnected(3);
    assert_eq!(
        waiting_ids(&deliveries),
        ["wasser-bruecke", "licht", "pumpe"],
        "a session that asked nothing takes nothing"
    );
    deliveries.disconnected(1);
    assert_eq!(waiting_ids(&deliveries), ["pumpe"]);
    assert_eq!(
        deliveries.news(Some(known)).1.len(),
        0,
        "a leaving is no news"
    );

    assert_eq!(
        deliveries.register(&config, &mine, 4, &registration("wasser-bruecke", water())),
        Ok(ConsentState::Pending)
    );
    assert_eq!(
        deliveries.register(&config, &mine, 4, &registration("licht", water())),
        Ok(ConsentState::Pending),
        "the account's places were given back"
    );
    let (_, told) = deliveries.news(Some(known));
    assert_eq!(
        told.iter()
            .map(|request| request.id.as_str())
            .collect::<Vec<_>>(),
        ["wasser-bruecke", "licht"],
        "asked again on a new connection, it is asked again"
    );
}

/// ADR-0268: a program that asks again on another connection - one that
/// connected again before the old one was seen to close - goes with the
/// later one, whether or not it asks something new.
#[test]
fn a_request_asked_again_goes_with_the_later_session() {
    let deliveries = Deliveries::default();
    let config = Config::default();
    let mine = account(MINE);
    deliveries
        .register(&config, &mine, 1, &registration("wasser-bruecke", water()))
        .expect("waiting");
    deliveries
        .register(&config, &mine, 2, &registration("wasser-bruecke", water()))
        .expect("waiting");

    deliveries.disconnected(1);
    assert_eq!(waiting_ids(&deliveries), ["wasser-bruecke"], "still asked");
    deliveries.disconnected(2);
    assert_eq!(waiting_ids(&deliveries), Vec::<String>::new());

    let mut more = water();
    more.push(sensor("wasser-aus", ExternalKind::Temperature));
    deliveries
        .register(&config, &mine, 3, &registration("wasser-bruecke", water()))
        .expect("waiting");
    deliveries
        .register(&config, &mine, 4, &registration("wasser-bruecke", more))
        .expect("waiting");
    deliveries.disconnected(3);
    assert_eq!(waiting_ids(&deliveries), ["wasser-bruecke"]);
    deliveries.disconnected(4);
    assert_eq!(waiting_ids(&deliveries), Vec::<String>::new());
}

/// ADR-0268: what is decided is not touched when the session ends. A program
/// allowed that asked for more loses the request and keeps its approval - it is
/// granted what it had when it asks with that again - and its values stay.
#[test]
fn a_session_s_end_leaves_what_is_decided() {
    let deliveries = Deliveries::default();
    let config = config_with(vec![allowed("wasser-bruecke", MINE, water())]);
    let mine = account(MINE);
    let now = Instant::now();
    deliveries
        .push(
            &config,
            &mine,
            "wasser-bruecke",
            &values(&[("wasser-ein", Some(30.0))]),
            now,
        )
        .expect("taken");
    let mut more = water();
    more.push(sensor("wasser-aus", ExternalKind::Temperature));
    assert_eq!(
        deliveries.register(&config, &mine, 1, &registration("wasser-bruecke", more)),
        Ok(ConsentState::Pending)
    );

    deliveries.disconnected(1);

    assert_eq!(waiting_ids(&deliveries), Vec::<String>::new());
    assert_eq!(
        deliveries.register(&config, &mine, 2, &registration("wasser-bruecke", water())),
        Ok(ConsentState::Granted),
        "still allowed, under its account"
    );
    assert_eq!(
        value_at(
            &deliveries,
            "ext/wasser-bruecke/wasser-ein",
            Duration::from_secs(10),
            now
        ),
        Some(30.0)
    );
}
