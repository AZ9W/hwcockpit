// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit history export` - the hour the service recorded, as a CSV file
//! (ADR-0160).
//!
//! The service keeps an hour of every sensor (`sensors.history`); the window
//! draws it, and this writes it to a file - for a spreadsheet, or for a
//! measurement on a machine the developer cannot reach (ADR-0159).
//! What it asks is what the window asks, with the right "Lesen" every
//! session has.
//!
//! # The file
//!
//! One column per sensor and one row per moment, oldest first:
//!
//! ```text
//! t,time,lpc/nct6779d/temp/0,lpc/nct6779d/fan/1
//! ,,SYSTIN (°C),Fan #1 (rpm)
//! 1792224000000,2026-10-17T08:00:00.000Z,41,812
//! ```
//!
//! - The first row holds the identifiers, the second the names and units -
//!   one for a program, one for a person.
//! - `t` is the moment in milliseconds since the Unix epoch, as the service
//!   sends it; `time` the same in UTC, which a spreadsheet reads.
//! - A moment without a valid reading is an empty field, as the window
//!   leaves a gap (`null` in `ipc.md`).
//! - Separated by commas, with the decimal point, as RFC 4180 has it.
//!
//! # Asking in batches
//!
//! The service answers at most 32 identifiers a request (`ipc.md`), the
//! window asks in batches for the same reason (`HISTORY_PER_REQUEST`
//! in `crates/hwcockpit-ui-core/src/bridge.rs`). The first answer sets the moments;
//! every later batch asks for exactly that span, so that all columns share
//! one column of moments - the recorder moves on between two requests.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use hwcockpit_ipc::{Client, HelloResult, Pace, Transport};
use hwcockpit_ipc::{HistoryResult, Layout};
use serde_json::json;

use crate::connection::{ANSWER_WITHIN, Problem};
use crate::words::{self, speech};

/// What one history request may name - the service's `MAX_HISTORY_IDS`.
const PER_REQUEST: usize = 32;

/// What was asked for: the file, and the start of the identifiers wanted.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    /// Where the table goes.
    pub(crate) file: PathBuf,
    /// Only sensors whose identifier begins with this; empty for all.
    pub(crate) prefix: String,
}

/// Reads `history export <file> [prefix]`.
///
/// In any case. `verlauf` is still read for `history`, as the window calls
/// the hour "Verlauf", and `exportieren` for `export` - no longer shown since
/// 2026-10-21, when every word the command line takes became English.
pub(crate) fn parse(arguments: &[String]) -> Result<Asked, String> {
    let Some((verb, rest)) = arguments.split_first() else {
        return Err(speech().history_verb_missing().to_owned());
    };
    if !matches!(verb.to_lowercase().as_str(), "export" | "exportieren") {
        return Err(speech().unknown_subcommand(verb, &["export"]));
    }
    match rest {
        [] => Err(speech().history_file_missing().to_owned()),
        [file] => Ok(Asked {
            file: PathBuf::from(file),
            prefix: String::new(),
        }),
        [file, prefix] => Ok(Asked {
            file: PathBuf::from(file),
            prefix: prefix.clone(),
        }),
        [_, _, extra, ..] => Err(speech().extra_argument(extra)),
    }
}

/// Asks for the hour and writes it.
pub(crate) fn run<T: Transport>(
    client: &mut Client<T>,
    _greeting: &HelloResult,
    asked: &Asked,
) -> Result<(), Problem> {
    let layout: Layout = client.call("sensors.list", json!({}), ANSWER_WITHIN)?;
    let chosen: Vec<Column> = layout
        .sensors
        .iter()
        .filter(|sensor| sensor.id.starts_with(&asked.prefix))
        .map(|sensor| Column {
            id: sensor.id.clone(),
            name: sensor.name.clone(),
            unit: words::unit(&sensor.kind),
            values: Vec::new(),
        })
        .collect();
    if chosen.is_empty() {
        if asked.prefix.is_empty() {
            eprintln!("{}", speech().no_sensors());
        } else {
            eprintln!("{}", speech().no_sensor_with(&asked.prefix));
        }
        return Err(Problem::Failed);
    }

    let (times, columns) = gather(client, chosen)?;
    if let Err(error) = crate::files::write_whole(&asked.file, table(&times, &columns)) {
        eprintln!("{}", speech().not_written(&asked.file, &error));
        return Err(Problem::Failed);
    }
    say!("{}", written(&asked.file, columns.len(), &times));
    Ok(())
}

/// One sensor's column of the table.
#[derive(Debug)]
struct Column {
    id: String,
    name: String,
    unit: &'static str,
    /// One per moment; `None` where the reading was not valid.
    values: Vec<Option<f32>>,
}

/// Asks for the chosen sensors' hour, a batch at a time, and lines every
/// answer up under the first one's moments.
///
/// No more than two batches a second: the service refuses a third within a
/// second with `too_often` (decided on
/// 2026-11-14), so a third waits until the first answer is a second old.
fn gather<T: Transport>(
    client: &mut Client<T>,
    mut chosen: Vec<Column>,
) -> Result<(Vec<u64>, Vec<Column>), Problem> {
    let mut times: Option<Vec<u64>> = None;
    let mut pace = Pace::new();
    for batch in chosen.chunks_mut(PER_REQUEST) {
        let ids: Vec<&str> = batch.iter().map(|column| column.id.as_str()).collect();
        let params = match times.as_deref() {
            Some([from, .., to]) => json!({ "ids": ids, "from": from, "to": to }),
            Some([only]) => json!({ "ids": ids, "from": only, "to": only }),
            // No moments at all: the later batches cannot have any either,
            // and asking without a span would bring the ones since.
            Some([]) => break,
            None => json!({ "ids": ids }),
        };
        std::thread::sleep(pace.wait(Instant::now()));
        let answer = client.call::<HistoryResult>("sensors.history", params, ANSWER_WITHIN);
        pace.asked(Instant::now());
        let answer = answer?;
        let moments = times.get_or_insert_with(|| answer.t.clone());
        // The answer is read by position, as `ipc.md` promises: one series
        // per identifier asked, in that order.
        for (column, series) in batch.iter_mut().zip(answer.series) {
            column.values = vec![None; moments.len()];
            for (moment, value) in answer.t.iter().zip(series.values) {
                if let Ok(at) = moments.binary_search(moment) {
                    column.values[at] = value.is_finite().then_some(value);
                }
            }
        }
    }
    let times = times.unwrap_or_default();
    for column in &mut chosen {
        column.values.resize(times.len(), None);
    }
    Ok((times, chosen))
}

/// One value as the file writes it.
///
/// The record keeps an `f32`, and its shortest text is what reads back as
/// the same `f32`: 41.5 and 0.675 as they were measured, and a card's
/// 2147483648 bytes as `2147483600` - which reads back exactly, and is not
/// the card's number. A whole number that large is written in full, as the
/// `f32` holds it (measured on the test machine's export, 2026-10-17).
fn figure(value: f32) -> String {
    if value.fract() == 0.0 && value.abs() >= 1.0e7 {
        format!("{}", f64::from(value))
    } else {
        format!("{value}")
    }
}

/// The CSV text: identifiers, names, then one row per moment.
fn table(times: &[u64], columns: &[Column]) -> String {
    let mut csv = String::from("t,time");
    for column in columns {
        csv.push(',');
        csv.push_str(&field(&column.id));
    }
    csv.push_str("\n,");
    for column in columns {
        csv.push(',');
        if column.unit.is_empty() {
            csv.push_str(&field(&column.name));
        } else {
            csv.push_str(&field(&format!("{} ({})", column.name, column.unit)));
        }
    }
    csv.push('\n');
    for (row, moment) in times.iter().enumerate() {
        let _ = write!(csv, "{moment},{}", utc(*moment));
        for column in columns {
            csv.push(',');
            if let Some(value) = column.values.get(row).copied().flatten() {
                csv.push_str(&figure(value));
            }
        }
        csv.push('\n');
    }
    csv
}

/// One field, quoted when it holds what would end it (RFC 4180).
///
/// A name the service reports is the chip's or the vendor's; a name a user
/// gives one (ADR-0159) may hold anything.
fn field(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

/// A moment as ISO 8601 in UTC, to the millisecond.
///
/// The civil date from a day count is Howard Hinnant's `civil_from_days`
/// (<https://howardhinnant.github.io/date_algorithms.html>), for the
/// proleptic Gregorian calendar.
pub(crate) fn utc(ms: u64) -> String {
    let seconds = ms / 1000;
    let days = seconds / 86_400;
    let of_day = seconds % 86_400;
    // Shifted to start on 1 March of year 0, so that the leap day is the
    // last day of a year.
    let z = days + 719_468;
    let era = z / 146_097;
    let of_era = z % 146_097;
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let day_of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        of_day / 3600,
        of_day % 3600 / 60,
        of_day % 60,
        ms % 1000
    )
}

/// The receipt: how much went where, and over which span.
fn written(file: &Path, sensors: usize, times: &[u64]) -> String {
    // To the second, without the zone letter: the sentence names the zone.
    let said = |ms: u64| {
        utc(ms)
            .replace('T', " ")
            .chars()
            .take(19)
            .collect::<String>()
    };
    let span = match (times.first(), times.last()) {
        (Some(first), Some(last)) => Some((said(*first), said(*last))),
        _ => None,
    };
    speech().history_written(
        sensors,
        times.len(),
        file,
        span.as_ref()
            .map(|(first, last)| (first.as_str(), last.as_str())),
    )
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use hwcockpit_ipc::{Id, Response, encode};
    use serde_json::Value;

    use super::*;

    fn arguments(words: &[&str]) -> Vec<String> {
        words.iter().map(|&word| word.to_owned()).collect()
    }

    #[test]
    fn a_file_and_a_prefix_are_read_in_either_language() {
        assert_eq!(
            parse(&arguments(&["export", "a.csv"])),
            Ok(Asked {
                file: PathBuf::from("a.csv"),
                prefix: String::new()
            })
        );
        assert_eq!(
            parse(&arguments(&["Exportieren", "a.csv", "lpc/"])),
            Ok(Asked {
                file: PathBuf::from("a.csv"),
                prefix: "lpc/".to_owned()
            })
        );
    }

    #[test]
    fn anything_else_is_refused() {
        assert!(parse(&[]).is_err());
        assert!(parse(&arguments(&["export"])).is_err());
        assert!(parse(&arguments(&["import", "a.csv"])).is_err());
        assert!(parse(&arguments(&["export", "a.csv", "lpc/", "cpu/"])).is_err());
    }

    /// A service that answers the test's queue in order, and keeps what it
    /// was asked.
    #[derive(Debug, Default)]
    struct Script {
        answers: VecDeque<Vec<u8>>,
        asked: Arc<Mutex<Vec<Value>>>,
        /// When each request was sent.
        sent: Arc<Mutex<Vec<Instant>>>,
    }

    impl Script {
        fn will_answer(&mut self, id: i64, result: Value) {
            let response = Response::ok(Some(Id::Number(id)), result);
            let payload = serde_json::to_vec(&response).expect("serialise");
            self.answers.push_back(encode(&payload).expect("encode"));
        }
    }

    impl Transport for Script {
        fn send(&self, bytes: &[u8]) -> Result<(), std::io::Error> {
            // A frame is a four byte length and the JSON (`codec.rs`).
            let request: Value = serde_json::from_slice(&bytes[4..]).expect("a request");
            self.asked.lock().expect("lock").push(request);
            self.sent.lock().expect("lock").push(Instant::now());
            Ok(())
        }

        fn receive(&mut self, out: &mut Vec<u8>) -> Result<usize, std::io::Error> {
            Ok(self.answers.pop_front().map_or(0, |frame| {
                out.extend_from_slice(&frame);
                frame.len()
            }))
        }
    }

    fn columns(count: usize) -> Vec<Column> {
        (0..count)
            .map(|n| Column {
                id: format!("lpc/nct6779d/temp/{n}"),
                name: format!("Temp {n}"),
                unit: "°C",
                values: Vec::new(),
            })
            .collect()
    }

    /// Forty sensors are two requests; the second asks for the first's span,
    /// and a moment it does not carry stays empty rather than shifting the
    /// rest.
    #[test]
    fn later_batches_are_pinned_to_the_first_one_s_moments() {
        let mut script = Script::default();
        let asked = Arc::clone(&script.asked);
        let first: Vec<Value> = (0..32)
            .map(|n| json!({ "id": format!("lpc/nct6779d/temp/{n}"), "values": [n, null, n] }))
            .collect();
        script.will_answer(1, json!({ "t": [1000, 2000, 3000], "series": first }));
        let second: Vec<Value> = (32..40)
            .map(|n| json!({ "id": format!("lpc/nct6779d/temp/{n}"), "values": [n, n] }))
            .collect();
        script.will_answer(2, json!({ "t": [1000, 3000], "series": second }));
        let mut client = Client::new(script);

        let (times, gathered) = gather(&mut client, columns(40)).expect("gathered");

        assert_eq!(times, [1000, 2000, 3000]);
        assert_eq!(gathered[0].values, [Some(0.0), None, Some(0.0)]);
        assert_eq!(gathered[39].values, [Some(39.0), None, Some(39.0)]);
        let asked = asked.lock().expect("lock");
        assert_eq!(asked[0]["params"]["ids"].as_array().map(Vec::len), Some(32));
        assert!(asked[0]["params"].get("from").is_none());
        assert_eq!(asked[1]["params"]["from"], 1000);
        assert_eq!(asked[1]["params"]["to"], 3000);
        assert_eq!(asked[1]["params"]["ids"].as_array().map(Vec::len), Some(8));
    }

    /// Seventy sensors are three requests, and the third waits until the
    /// first answer is a second old: the service takes no more than two a
    /// second (decided on 2026-11-14).
    #[test]
    fn no_more_than_two_batches_are_asked_for_in_a_second() {
        let mut script = Script::default();
        let sent = Arc::clone(&script.sent);
        for (id, from) in [(1, 0), (2, 32), (3, 64)] {
            let series: Vec<Value> = (from..(from + 32).min(70))
                .map(|n| json!({ "id": format!("lpc/nct6779d/temp/{n}"), "values": [n] }))
                .collect();
            script.will_answer(id, json!({ "t": [1000], "series": series }));
        }
        let mut client = Client::new(script);

        let (_, gathered) = gather(&mut client, columns(70)).expect("gathered");

        assert_eq!(gathered[69].values, [Some(69.0)]);
        let sent = sent.lock().expect("lock");
        assert_eq!(sent.len(), 3);
        assert!(
            sent[2].duration_since(sent[0]) >= Pace::WITHIN,
            "the third after {:?}",
            sent[2].duration_since(sent[0])
        );
    }

    /// A service that has recorded nothing yet is asked once, and the table
    /// is its two header rows.
    #[test]
    fn an_empty_hour_is_asked_once() {
        let mut script = Script::default();
        let asked = Arc::clone(&script.asked);
        let series: Vec<Value> = (0..32)
            .map(|n| json!({ "id": format!("lpc/nct6779d/temp/{n}"), "values": [] }))
            .collect();
        script.will_answer(1, json!({ "t": [], "series": series }));
        let mut client = Client::new(script);

        let (times, gathered) = gather(&mut client, columns(40)).expect("gathered");

        assert_eq!(times, [] as [u64; 0]);
        assert_eq!(gathered.len(), 40);
        assert_eq!(asked.lock().expect("lock").len(), 1);
    }

    #[test]
    fn the_table_has_identifiers_names_and_gaps() {
        let columns = vec![
            Column {
                id: "lpc/nct6779d/temp/0".to_owned(),
                name: "SYSTIN".to_owned(),
                unit: "°C",
                values: vec![Some(41.5), None],
            },
            Column {
                id: "lpc/nct6779d/count/0".to_owned(),
                name: "Intrusion, \"case\"".to_owned(),
                unit: "",
                values: vec![Some(0.0), Some(1.0)],
            },
        ];

        let csv = table(&[1_792_224_000_000, 1_792_224_001_250], &columns);

        assert_eq!(
            csv,
            "t,time,lpc/nct6779d/temp/0,lpc/nct6779d/count/0\n\
             ,,SYSTIN (°C),\"Intrusion, \"\"case\"\"\"\n\
             1792224000000,2026-10-17T08:00:00.000Z,41.5,0\n\
             1792224001250,2026-10-17T08:00:01.250Z,,1\n"
        );
    }

    #[test]
    fn the_receipt_names_the_span_to_the_second() {
        assert_eq!(
            written(
                Path::new("a.csv"),
                2,
                &[1_792_224_000_000, 1_792_227_599_999]
            ),
            "2 Sensoren, 2 Zeitpunkte nach a.csv geschrieben, \
             2026-10-17 08:00:00 bis 2026-10-17 08:59:59 UTC."
        );
        assert_eq!(
            written(Path::new("a.csv"), 2, &[]),
            "2 Sensoren, 0 Zeitpunkte nach a.csv geschrieben."
        );
        // One of each in the singular, as the window counts.
        assert_eq!(
            written(Path::new("a.csv"), 1, &[1_792_224_000_000]),
            "1 Sensor, 1 Zeitpunkt nach a.csv geschrieben, \
             2026-10-17 08:00:00 bis 2026-10-17 08:00:00 UTC."
        );
    }

    /// Amounts in bytes stand in full, the rest as measured.
    #[test]
    fn a_large_amount_is_written_whole() {
        // 2^31 and 8 356 970 x 2^10: whole numbers an f32 holds exactly,
        // though written out they have more digits than it keeps.
        assert_eq!(figure(2.0_f32.powi(31)), "2147483648");
        assert_eq!(figure(8_356_970.0 * 1024.0), "8557537280");
        assert_eq!(figure(41.5), "41.5");
        assert_eq!(figure(0.675), "0.675");
        assert_eq!(figure(1227.5), "1227.5");
        assert_eq!(figure(-0.0), "-0");
    }

    #[test]
    fn moments_are_written_as_utc() {
        assert_eq!(utc(0), "1970-01-01T00:00:00.000Z");
        // The leap day, and the day after, of a year divisible by 400.
        assert_eq!(utc(951_782_400_000), "2000-02-29T00:00:00.000Z");
        assert_eq!(utc(951_868_799_999), "2000-02-29T23:59:59.999Z");
        assert_eq!(utc(951_868_800_000), "2000-03-01T00:00:00.000Z");
        assert_eq!(utc(1_735_689_599_000), "2024-12-31T23:59:59.000Z");
    }
}
