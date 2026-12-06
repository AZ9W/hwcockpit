// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The made-up service held to what it answers, written down.
//!
//! `golden.json` is what the made-up service answers without a switch,
//! opened at two instants - its description, layout, status and
//! configuration, frames of eight seconds up to twenty minutes in,
//! statuses on the way, and a sample of the hour it sent and of the hour it
//! answered at the end. No program in the tree writes it: a change to the
//! default mock that moves an answer fails here, and the file is changed
//! with it on purpose.
//!
//! The made-up service is asked here at the same moments, and every answer
//! compared: strings, booleans and whole numbers exactly, fractions within
//! a billionth of their size - a sine may part in the last bit from one
//! library to another, and nothing that is drawn does.

use hwcockpit_ipc::{ConfigResult, Frame, HistoryResult, Layout, SystemInfo, SystemStatus};
use serde_json::Value;

use super::instant_ms;
use super::service::MadeUp;
use crate::words::Speech;

/// What the made-up service answers, written down.
const GOLDEN: &str = include_str!("golden.json");

/// How far a fraction may be from the one written down, relative to its
/// size.
const WITHIN: f64 = 1e-9;

/// Where two answers differ, as paths into them; at most a page of them.
fn differences(path: &str, ours: &Value, theirs: &Value, found: &mut Vec<String>) {
    if found.len() >= 40 {
        return;
    }
    match (ours, theirs) {
        (Value::Number(ours), Value::Number(theirs)) => {
            let whole = |number: &serde_json::Number| number.is_i64() || number.is_u64();
            let agree = if whole(theirs) || whole(ours) {
                whole(theirs) && whole(ours) && ours.as_i128() == theirs.as_i128()
            } else {
                let (ours, theirs) = (
                    ours.as_f64().unwrap_or(f64::NAN),
                    theirs.as_f64().unwrap_or(f64::NAN),
                );
                (ours - theirs).abs() <= WITHIN * ours.abs().max(theirs.abs())
            };
            if !agree {
                found.push(format!("{path}: {ours} where golden.json has {theirs}"));
            }
        }
        (Value::Array(ours), Value::Array(theirs)) => {
            if ours.len() != theirs.len() {
                found.push(format!(
                    "{path}: {} entries where golden.json has {}",
                    ours.len(),
                    theirs.len()
                ));
                return;
            }
            for (at, (ours, theirs)) in ours.iter().zip(theirs).enumerate() {
                differences(&format!("{path}[{at}]"), ours, theirs, found);
            }
        }
        (Value::Object(ours), Value::Object(theirs)) => {
            for key in theirs.keys().filter(|key| !ours.contains_key(*key)) {
                found.push(format!("{path}.{key}: missing"));
            }
            for key in ours.keys().filter(|key| !theirs.contains_key(*key)) {
                found.push(format!("{path}.{key}: not in golden.json"));
            }
            for (key, theirs) in theirs {
                if let Some(ours) = ours.get(key) {
                    differences(&format!("{path}.{key}"), ours, theirs, found);
                }
            }
        }
        _ => {
            if ours != theirs {
                found.push(format!("{path}: {ours} where golden.json has {theirs}"));
            }
        }
    }
}

/// A history with only the rows the golden file kept of it.
fn sampled(history: &Value, rows: &[usize]) -> Value {
    let pick = |values: &Value| -> Value {
        let values = values.as_array().expect("an array");
        Value::Array(rows.iter().map(|&row| values[row].clone()).collect())
    };
    let series: Vec<Value> = history["series"]
        .as_array()
        .expect("series")
        .iter()
        .map(|series| serde_json::json!({ "id": series["id"], "values": pick(&series["values"]) }))
        .collect();
    serde_json::json!({
        "length": history["t"].as_array().expect("t").len(),
        "rows": rows,
        "t": pick(&history["t"]),
        "series": series,
    })
}

/// The rows a golden history kept.
fn rows_of(golden: &Value) -> Vec<usize> {
    golden["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| usize::try_from(row.as_u64().expect("a row")).expect("a place"))
        .collect()
}

/// Says every difference at once, rather than the first.
fn agree(what: &str, ours: &Value, theirs: &Value) {
    let mut found = Vec::new();
    differences(what, ours, theirs, &mut found);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn the_made_up_service_answers_as_written_down() {
    let golden: Value = serde_json::from_str(GOLDEN).expect("the golden file is JSON");
    let opened = golden["opened"].as_array().expect("instants");
    assert!(opened.len() >= 2, "both instants");
    for theirs in opened {
        let instant = theirs["instant"].as_str().expect("an instant");
        let at = instant_ms(instant).expect("an instant the mock reads");
        let mut made_up = MadeUp::new(at, &*Speech::default()).expect("the made-up service");

        agree(
            &format!("{instant} info"),
            &made_up.info(at),
            &theirs["info"],
        );
        agree(
            &format!("{instant} layout"),
            &made_up.layout(),
            &theirs["layout"],
        );
        agree(
            &format!("{instant} status"),
            &made_up.status(at),
            &theirs["status"],
        );
        agree(
            &format!("{instant} config"),
            &made_up.config(),
            &theirs["config"],
        );
        // The hour the window is sent before the first frame.
        let hour = &theirs["hour"];
        agree(
            &format!("{instant} hour"),
            &sampled(&made_up.hour(at), &rows_of(hour)),
            hour,
        );

        // Every second from the first frame on, as the made-up service's clock
        // ticks: what the curves hold depends on every one of them.
        let frames = theirs["frames"].as_array().expect("frames");
        let last = frames
            .iter()
            .filter_map(|frame| frame["t"].as_u64())
            .max()
            .expect("a frame");
        let mut kept = Vec::new();
        let mut now = at - at % 1000 + 1000;
        while now <= last {
            let (_, frame) = made_up.tick(now).expect("a frame every second");
            if frames
                .iter()
                .any(|theirs| theirs["t"].as_u64() == Some(now))
            {
                kept.push(frame.clone());
            }
            now += 1000;
        }
        agree(
            &format!("{instant} frames"),
            &Value::Array(kept),
            &theirs["frames"],
        );

        for asked in theirs["statuses"].as_array().expect("statuses") {
            let moment = asked["at"].as_u64().expect("a moment");
            agree(
                &format!("{instant} status at {moment}"),
                &made_up.status(moment),
                &asked["status"],
            );
        }

        // The hour asked for at the end: its last second is the one the
        // curves were stepped to, and answers for what they hold.
        let ids: Vec<String> = made_up.layout()["sensors"]
            .as_array()
            .expect("sensors")
            .iter()
            .map(|sensor| sensor["id"].as_str().expect("an id").to_owned())
            .collect();
        let asked = &theirs["asked"];
        agree(
            &format!("{instant} asked"),
            &sampled(&made_up.history(last, &ids, None, None), &rows_of(asked)),
            asked,
        );
    }
}

/// What the made-up service answers is what the window's parser reads: a
/// field of the wrong kind - a fraction where the protocol counts - ends a
/// session there, whatever the golden file says.
#[test]
fn every_answer_reads_as_the_protocol_s_type() {
    let at = instant_ms("2026-10-12T07:06:00Z").expect("an instant");
    let mut made_up = MadeUp::new(at, &*Speech::default()).expect("the made-up service");
    let info: SystemInfo = serde_json::from_value(made_up.info(at)).expect("system.info");
    assert_eq!(
        info.processor.map(|cpu| cpu.sensor).as_deref(),
        Some("cpu/0/temp/package")
    );
    let layout: Layout = serde_json::from_value(made_up.layout()).expect("sensors.list");
    let status: SystemStatus = serde_json::from_value(made_up.status(at)).expect("system.status");
    assert!(status.regulating);
    let stored: ConfigResult = serde_json::from_value(made_up.config()).expect("config.get");
    assert_eq!(stored.config.active_profile.as_deref(), Some("leise"));
    let (_, frame) = made_up.tick(at + 1000).expect("a frame");
    let frame: Frame = serde_json::from_value(frame.clone()).expect("sensors.frame");
    assert_eq!(frame.s.len(), layout.sensors.len());
    assert_eq!(frame.c.len(), layout.controls.len());
    let ids: Vec<String> = layout
        .sensors
        .iter()
        .map(|sensor| sensor.id.clone())
        .collect();
    let hour: HistoryResult =
        serde_json::from_value(made_up.history(at + 1000, &ids, None, None)).expect("history");
    assert_eq!(hour.t.len(), 3600);
    // The service's own limit, which the bridge's batches are cut to.
    assert_eq!(hour.series.len(), 32);
}

/// A later batch of the hour, pinned to the first one's moments, gets those
/// moments - although a frame came between the two.
#[test]
fn a_later_batch_of_the_hour_keeps_the_first_one_s_moments() {
    let at = instant_ms("2026-10-12T07:06:00Z").expect("an instant");
    let mut made_up = MadeUp::new(at, &*Speech::default()).expect("the made-up service");
    let ids = vec!["cpu/0/temp/package".to_owned()];
    let first = made_up.history(at, &ids, None, None);
    let t = first["t"].as_array().expect("t");
    let (from, to) = (
        t.first().and_then(Value::as_u64),
        t.last().and_then(Value::as_u64),
    );
    made_up.tick(at + 1500);
    let later = made_up.history(at + 1500, &["lpc/nct6779d/temp/1".to_owned()], from, to);
    assert_eq!(later["t"], first["t"]);
}
