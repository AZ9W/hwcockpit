// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command line tool whose whole job is printing what it saw"
)]

//! Writes the hour the service has recorded of the mainboard chip's
//! sensors to a CSV file, for a measurement (ADR-0159).
//!
//! ```text
//! cargo run -p hwcockpit --example dump-history -- <file.csv> [prefix]
//! ```
//!
//! ADR-0159 marks a value that cannot be right - an input of the chip with
//! no thermistor on it - and says how that is recognised is to be measured
//! first: a range alone does not do (AUXTIN3 read 26, 12, 11 and 7 °C on the
//! test machine within a few hours). This asks the running service for the
//! hour it keeps of every sensor whose identifier begins with `prefix`
//! (`lpc/` unless given) and writes one row per moment, one column per
//! sensor, with the sensors' names in a second header row.
//!
//! # What it does to the machine
//!
//! Nothing: it reads `sensors.list` and `sensors.history` as the window
//! does, with the right "Lesen" every user has. It checks, as the command
//! line does, that the pipe is held by the registered service before it
//! says a word.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use hwcockpit_ipc::{Client, Pace, Transport};
use hwcockpit_ipc::{ClientInfo, ClientKind, HistoryResult, Layout};
use hwcockpit_platform::pipe::{PipeConnection, connect};
use serde_json::json;

/// How long to wait for any one answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);

/// What one history request may name (`MAX_HISTORY_IDS` in the service).
const PER_REQUEST: usize = 32;

/// The pipe, as the protocol client sees it.
struct Pipe(PipeConnection);

impl Transport for Pipe {
    fn send(&self, bytes: &[u8]) -> Result<(), std::io::Error> {
        self.0
            .write_all(bytes)
            .map_err(|error| std::io::Error::other(error.to_string()))
    }

    fn receive(&mut self, out: &mut Vec<u8>) -> Result<usize, std::io::Error> {
        self.0
            .read_available(out)
            .map_err(|error| std::io::Error::other(error.to_string()))
    }
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let Some(file) = arguments.next() else {
        eprintln!("usage: dump-history <file.csv> [prefix]");
        std::process::exit(2);
    };
    let prefix = arguments.next().unwrap_or_else(|| "lpc/".to_owned());
    match run(&file, &prefix) {
        Ok(summary) => println!("{summary}"),
        Err(problem) => {
            eprintln!("{problem}");
            std::process::exit(1);
        }
    }
}

/// Asks, writes, and says how much it wrote.
fn run(file: &str, prefix: &str) -> Result<String, String> {
    let connection = connect("hwcockpit").map_err(|error| format!("no service: {error}"))?;
    let trust = hwcockpit_platform::pipe::server_trust(
        &connection,
        hwcockpit_platform::registration::SERVICE_NAME,
    )
    .map_err(|error| format!("the pipe's server could not be checked: {error}"))?;
    if !trust.accepted() {
        return Err("the server on the pipe is not the registered service".to_owned());
    }
    let mut client = Client::new(Pipe(connection));
    client
        .hello(
            ClientInfo {
                kind: ClientKind::Cli,
                name: "dump-history".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
            },
            ANSWER_WITHIN,
        )
        .map_err(|error| format!("hello: {error}"))?;

    let layout: Layout = client
        .call("sensors.list", json!({}), ANSWER_WITHIN)
        .map_err(|error| format!("sensors.list: {error}"))?;
    let chosen: Vec<(String, String, String)> = layout
        .sensors
        .iter()
        .filter(|sensor| sensor.id.starts_with(prefix))
        .map(|sensor| (sensor.id.clone(), sensor.name.clone(), sensor.kind.clone()))
        .collect();
    if chosen.is_empty() {
        return Err(format!("no sensor begins with {prefix}"));
    }

    // The first batch sets the window of time; the others are pinned to it,
    // so that every column shares one column of moments. No more than two a
    // second, which is what the service takes from a connection.
    let mut times: Vec<u64> = Vec::new();
    let mut columns: Vec<Vec<Option<f32>>> = Vec::new();
    let mut pace = Pace::new();
    for batch in chosen.chunks(PER_REQUEST) {
        let ids: Vec<&str> = batch.iter().map(|(id, _, _)| id.as_str()).collect();
        let params = match (times.first(), times.last()) {
            (Some(from), Some(to)) => json!({ "ids": ids, "from": from, "to": to }),
            _ => json!({ "ids": ids }),
        };
        std::thread::sleep(pace.wait(Instant::now()));
        let answer = client.call::<HistoryResult>("sensors.history", params, ANSWER_WITHIN);
        pace.asked(Instant::now());
        let answer = answer.map_err(|error| format!("sensors.history: {error}"))?;
        if times.is_empty() {
            times.clone_from(&answer.t);
        }
        for series in answer.series {
            let mut column = vec![None; times.len()];
            for (moment, value) in answer.t.iter().zip(series.values) {
                if let Ok(at) = times.binary_search(moment) {
                    column[at] = value.is_finite().then_some(value);
                }
            }
            columns.push(column);
        }
    }

    let mut csv = String::from("t");
    for (id, _, _) in &chosen {
        let _ = write!(csv, ",{id}");
    }
    csv.push_str("\nname");
    for (_, name, kind) in &chosen {
        let _ = write!(csv, ",{name} ({kind})");
    }
    csv.push('\n');
    for (row, moment) in times.iter().enumerate() {
        let _ = write!(csv, "{moment}");
        for column in &columns {
            match column.get(row).copied().flatten() {
                Some(value) => {
                    let _ = write!(csv, ",{value}");
                }
                None => csv.push(','),
            }
        }
        csv.push('\n');
    }
    std::fs::write(file, csv).map_err(|error| format!("{file}: {error}"))?;
    Ok(format!(
        "{} sensors, {} moments written to {file}",
        chosen.len(),
        times.len()
    ))
}
