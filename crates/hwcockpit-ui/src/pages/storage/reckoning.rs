// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the blocks of a drive's card are handed, under another name, as a
//! module `storage` inside `storage` would say the page twice.
//!
//! `seen_of` is the one that matters - what a drive reports turned into what
//! its card shows, everything in one pass, because half of it is one counter
//! held against another (`drives.rs`). Each figure is missing rather than
//! guessed where the drive keeps no such counter, and a field whose reading
//! is missing is left out altogether (ADR-0026): "0 Fehler" on a drive that
//! counts no errors reads as a drive in good order, and that would be an
//! invention.
//!
//! The lookups of the layout and the frame are the overview's
//! (`pages/overview/figures.rs`), where `has` is whether the layout places
//! the sensor at all; the hour of a sensor comes in as its column of the
//! record.

use hwcockpit_ipc::{DriveAttribute, DriveInfo, DriveProfile, ValueQuality};

use crate::charts::history::{Readings, min_span};
use crate::charts::hourchart::{HourChart, hour_chart_of, whole_axis};
use crate::charts::spark::Hour;
use crate::drives::{
    Health, Projection, Verdict, judgement_of, per_hour, projection, ratio, session,
};
use crate::extent::extent;
use crate::pages::overview::figures::{Lookup, said};
use crate::processor::{Fact as HourFact, SPARK, facts_in_words, hour_scale_of};
use crate::words::Words;

/// One sensor's hour as the record keeps it, read in place rather than
/// copied for every drive each frame (`column`).
pub(crate) type Column<'a> = &'a dyn Fn(&str) -> Readings<'a>;

/// The identifiers the service derives from a drive's prefix.
pub(crate) struct Sensors {
    pub(crate) temperature: String,
    pub(crate) life: String,
    pub(crate) spare: String,
    pub(crate) written: String,
    pub(crate) read: String,
    pub(crate) power_on: String,
    pub(crate) cycles: String,
    pub(crate) errors: String,
    pub(crate) activity: String,
    pub(crate) read_rate: String,
    pub(crate) write_rate: String,
}

impl Sensors {
    pub(crate) fn of(prefix: &str) -> Self {
        let id = |of: &str| format!("{prefix}/{of}");
        Self {
            temperature: id("temp/composite"),
            life: id("load/life"),
            spare: id("load/spare"),
            written: id("data/written"),
            read: id("data/read"),
            power_on: id("duration/power-on"),
            cycles: id("count/power-cycles"),
            errors: id("count/errors"),
            activity: id("load/activity"),
            read_rate: id("throughput/read"),
            write_rate: id("throughput/write"),
        }
    }
}

/// The whole scale of a share, in per cent: what a drive's activity is drawn
/// against (`SHARE`).
const SHARE: (f64, f64) = (0.0, 100.0);

/// A share of something, kept inside the bar that draws it (`bounded`).
pub(crate) fn bounded(value: f64) -> f64 {
    value.clamp(0.0, 100.0)
}

/// The two amounts a drive has moved, and the ratio between them (`Moved`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Moved {
    pub(crate) written: Option<f64>,
    pub(crate) read: Option<f64>,
    /// What the written amount is of the two together, in per cent; nothing
    /// where only one is kept or the two come to nought.
    pub(crate) share: Option<f64>,
    /// How much is written per running hour, and how the two compare.
    pub(crate) sub: Option<String>,
    /// Where the amounts come from, where a maker's profile read them.
    pub(crate) source: Option<String>,
}

/// One counter of a drive, as its field reads it out (`Fact`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Fact {
    pub(crate) key: &'static str,
    pub(crate) name: String,
    /// The reading itself, in the figures of the unit below.
    pub(crate) value: String,
    /// What the figure is counted in; nothing for a plain count or a flag.
    pub(crate) unit: Option<String>,
    /// What it comes to, held against another counter.
    pub(crate) sub: Option<String>,
    pub(crate) why: Option<&'static str>,
    /// Nought errors, no warning: the counts worth saying in a colour.
    pub(crate) good: bool,
}

/// What a drive is doing now, and its hour (`Activity`, ADR-0216).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Activity {
    /// The share of time it was busy, in per cent, where the reading is
    /// valid.
    pub(crate) busy: Option<f64>,
    /// What the frame says about that reading where it is not valid.
    pub(crate) quality: Option<ValueQuality>,
    /// Bytes read and written a second, as figures and a unit.
    pub(crate) read: Option<(String, String)>,
    pub(crate) written: Option<(String, String)>,
    /// The hour of the share as a small chart, on a scale of 0 to 100 %.
    pub(crate) chart: HourChart,
    /// What the hour came to in words, as the temperature's.
    pub(crate) facts: Vec<HourFact>,
}

/// Everything one card says, read out of the frame and the record once
/// (`Seen`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Seen {
    /// Whether the layout has the drive's temperature sensor at all.
    pub(crate) has: bool,
    /// What the drive reads now, where the reading is valid.
    pub(crate) temperature: Option<f64>,
    /// What the frame says about that reading where it is not valid.
    pub(crate) quality: Option<ValueQuality>,
    /// What the hour came to in words: the mean where there is a chart, all
    /// three where there is none, nothing without a reading.
    pub(crate) facts: Vec<HourFact>,
    /// The hour as a small chart.
    pub(crate) chart: HourChart,
    /// The thresholds the drive names, in words.
    pub(crate) thresholds: Option<String>,
    /// The far end of the temperature bar's scale: the harsher threshold
    /// the drive names, and nothing where it names none.
    pub(crate) ceiling: Option<f64>,
    /// The gentler threshold, marked inside the bar where there are two.
    pub(crate) limit: Option<f64>,
    /// The drive's further temperature sensors, as rows of its own table.
    pub(crate) sensors: Vec<DriveAttribute>,
    /// How much of the rated life is behind the drive, in per cent, and
    /// where that comes from where a profile read it.
    pub(crate) used: Option<f64>,
    pub(crate) used_source: Option<String>,
    pub(crate) spare: Option<f64>,
    /// The threshold the drive names for its spare blocks, in per cent.
    pub(crate) spare_limit: Option<f64>,
    /// What the spare blocks are, with the drive's own threshold where named.
    pub(crate) spare_why: String,
    pub(crate) moved: Option<Moved>,
    pub(crate) judged: Option<Verdict>,
    /// Why the drive is called that, as the badge's tip.
    pub(crate) judged_why: Option<String>,
    pub(crate) forecast: Option<Projection>,
    /// The readings of the row under the head, each one the drive keeps.
    pub(crate) counts: Vec<Fact>,
    /// Whose names the drive's table reads in, where a profile gave them.
    pub(crate) names: Option<String>,
    /// What the drive is doing; nothing where the layout has no activity
    /// sensor for it.
    pub(crate) activity: Option<Activity>,
}

/// Whether a row of a drive's table is a temperature sensor of its own
/// (`temperature-sensor-` and a number).
fn sensor_row(key: &str) -> bool {
    key.strip_prefix("temperature-sensor-")
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|digit| digit.is_ascii_digit()))
}

/// One row of the drive's own table, by its key; none where it keeps none.
pub(crate) fn row_value_of(rows: &[DriveAttribute], key: &str) -> Option<f64> {
    #[expect(clippy::cast_precision_loss, reason = "a drive's raw value")]
    rows.iter()
        .find(|row| row.key == key)
        .map(|row| row.raw as f64)
}

/// Where the card's derived figures come from, each where a profile read it
/// (`Sources`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Sources {
    pub(crate) life: Option<String>,
    pub(crate) moved: Option<String>,
}

/// Which of the three derived figures the card has this cycle.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Shown {
    pub(crate) life: bool,
    pub(crate) written: bool,
    pub(crate) read: bool,
}

/// Where the card's life and amounts come from, where a maker's profile read
/// them out of the drive's table, and only under a figure the card has
/// (ADR-0162, decision 3).
pub(crate) fn sources_of(
    profile: Option<&DriveProfile>,
    shown: Shown,
    words: &dyn Words,
) -> Sources {
    let Some(profile) = profile else {
        return Sources::default();
    };
    let life = profile.life.filter(|_| shown.life).map(u32::from);
    let moved: Vec<u32> = [
        profile.written.filter(|_| shown.written),
        profile.read.filter(|_| shown.read),
    ]
    .into_iter()
    .flatten()
    .map(u32::from)
    .collect();
    Sources {
        life: life.map(|number| words.drive_profile_source(&profile.name, &[number])),
        moved: (!moved.is_empty()).then(|| words.drive_profile_source(&profile.name, &moved)),
    }
}

/// An hour's three facts, the lowest, the highest and the mean, each said
/// with `say`; none for an hour without a reading.
fn three_of(
    values: &[Option<f64>],
    say: &dyn Fn(f64) -> String,
    words: &dyn Words,
) -> Vec<HourFact> {
    extent(values).map_or_else(Vec::new, |span| {
        vec![
            HourFact {
                name: words.span_lowest().to_owned(),
                value: say(span.low),
            },
            HourFact {
                name: words.span_highest().to_owned(),
                value: say(span.high),
            },
            HourFact {
                name: words.span_mean().to_owned(),
                value: say(span.mean),
            },
        ]
    })
}

/// A small hour of a drive's reading of `kind`, as the graphics page builds
/// a field's, with this page's box, the kind's least span and the scale of
/// its kind.
fn chart_of(name: &str, kind: &str, hour: Hour<'_>, words: &dyn Words) -> HourChart {
    hour_chart_of(
        name,
        hour,
        min_span(kind),
        SPARK,
        hour_scale_of(kind, None),
        &|value| said(Some(value), kind, words),
        &|value| words.reading(Some(value), kind),
        words,
    )
}

/// What a drive is doing, read out of the frame and its hour; nothing where
/// the layout has no activity sensor for it (ADR-0216). The
/// hour is drawn on the whole scale of a share, as the processor's load is,
/// and its axis frames that whole scale - "100,0" at the top, "0,0" at the
/// foot - whatever the hour reached, so that an idle drive's chart is as
/// tall as a busy one's (`whole_axis`, asked for on 2026-11-21).
pub(crate) fn activity_of(
    prefix: &str,
    look: &Lookup<'_>,
    column: Column<'_>,
    words: &dyn Words,
) -> Option<Activity> {
    let ids = Sensors::of(prefix);
    look.place(&ids.activity)?;
    let busy = look.now(Some(&ids.activity));
    let rate = |id: &str| {
        look.now(Some(id)).map(|value| {
            (
                words.reading(Some(value), "throughput"),
                words.unit("throughput", Some(value)),
            )
        })
    };
    // The moments in place, the readings copied out once for the small
    // chart, which draws them.
    let hour = column(&ids.activity);
    let values = hour.values();
    let mut chart = chart_of(words.drive_activity(), "load", hour.hour(&values), words);
    if chart.axis.is_some() {
        chart.axis = Some(whole_axis(SHARE, SPARK, &|value| {
            words.reading(Some(value), "load")
        }));
    }
    let three = three_of(&values, &|value| said(Some(value), "load", words), words);
    Some(Activity {
        busy,
        quality: busy
            .is_none()
            .then(|| look.quality(Some(&ids.activity)).cloned())
            .flatten(),
        read: rate(&ids.read_rate),
        written: rate(&ids.write_rate),
        facts: facts_in_words(three, &chart, words),
        chart,
    })
}

/// What one drive reads in this cycle.
#[expect(
    clippy::too_many_lines,
    reason = "every figure of a card, in the order they are worked out"
)]
pub(crate) fn seen_of(
    drive: &DriveInfo,
    look: &Lookup<'_>,
    column: Column<'_>,
    words: &dyn Words,
) -> Seen {
    let ids = Sensors::of(&drive.prefix);
    let rows = &drive.attributes;
    let now = |id: &str| look.now(Some(id));
    let temperature = now(&ids.temperature);
    let life = now(&ids.life);
    let spare = now(&ids.spare);
    let errors = now(&ids.errors);
    let written = now(&ids.written);
    let read = now(&ids.read);
    let power_on = now(&ids.power_on);
    let cycles = now(&ids.cycles);

    // This drive's own hour, as a small chart with no thresholds in it -
    // the bar over it carries them - and what it came to in words.
    let hour = column(&ids.temperature);
    let values = hour.values();
    let chart = chart_of(
        words.drive_temperature(),
        "temperature",
        hour.hour(&values),
        words,
    );
    let three = three_of(
        &values,
        &|value| said(Some(value), "temperature", words),
        words,
    );
    let facts = facts_in_words(three, &chart, words);

    // The bar's far end is the harsher of the two thresholds, the mark the
    // gentler one; one alone is the end, and neither is no bar.
    let warn = drive.warning.filter(|value| value.is_finite());
    let critical = drive.critical.filter(|value| value.is_finite());
    let ceiling = critical.or(warn);
    let limit = match (warn, critical) {
        (Some(warn), Some(critical)) if warn < critical => Some(warn),
        _ => None,
    };

    let sources = sources_of(
        drive.profile.as_ref(),
        Shown {
            life: life.is_some(),
            written: written.is_some(),
            read: read.is_some(),
        },
        words,
    );

    // The two amounts, in the decimal units drives are sold in.
    let moved = (written.is_some() || read.is_some()).then(|| {
        let said: Vec<String> = [
            per_hour(written, power_on).map(|rate| words.drive_per_hour(&words.drive_size(rate))),
            ratio(read, written).map(|times| words.drive_ratio(times)),
        ]
        .into_iter()
        .flatten()
        .collect();
        Moved {
            written,
            read,
            share: match (written, read) {
                (Some(written), Some(read)) if written + read > 0.0 => {
                    Some(written / (written + read) * 100.0)
                }
                _ => None,
            },
            sub: (!said.is_empty()).then(|| said.join(" · ")),
            source: sources.moved.clone(),
        }
    });

    // The row of readings under the head, each only where the drive keeps
    // it.
    let mut counts = Vec::new();
    if let Some(power_on) = power_on {
        counts.push(Fact {
            key: "power-on",
            name: words.drive_power_on().to_owned(),
            value: words.reading(Some(power_on), "duration"),
            unit: Some(words.unit("duration", Some(power_on))),
            sub: session(Some(power_on), cycles).map(|between| words.drive_session(between)),
            why: None,
            good: false,
        });
    }
    if let Some(cycles) = cycles {
        counts.push(Fact {
            key: "power-cycles",
            name: words.drive_word("power-cycles", None),
            value: words.reading(Some(cycles), "count"),
            unit: None,
            sub: None,
            why: None,
            good: false,
        });
    }
    if let Some(errors) = errors {
        counts.push(Fact {
            key: "errors",
            name: words.drive_errors().to_owned(),
            value: words.reading(Some(errors), "count"),
            unit: None,
            sub: cycles.map(|cycles| words.drive_errors_since(cycles)),
            why: Some(words.drive_errors_why()),
            good: errors == 0.0,
        });
    }
    // No sensor of its own: a byte of the health page, read out of the table.
    if let Some(flags) = row_value_of(rows, "critical-warning") {
        counts.push(Fact {
            key: "critical-warning",
            name: words.drive_word("critical-warning", None),
            value: words.drive_critical_warning(flags),
            unit: None,
            sub: None,
            why: None,
            good: flags == 0.0,
        });
    }

    let spare_limit = row_value_of(rows, "available-spare-threshold");
    let judgement = judgement_of(
        drive.judged.as_ref(),
        rows,
        Health {
            life_left: life,
            spare,
            errors,
        },
    );

    Seen {
        has: look.place(&ids.temperature).is_some(),
        temperature,
        quality: temperature
            .is_none()
            .then(|| look.quality(Some(&ids.temperature)).cloned())
            .flatten(),
        facts,
        chart,
        thresholds: words.drive_thresholds(drive.warning, drive.critical),
        ceiling,
        limit,
        sensors: rows
            .iter()
            .filter(|row| sensor_row(&row.key))
            .cloned()
            .collect(),
        // What the drive reports is the life it has left; what this card is
        // built round is what is behind it.
        used: life.map(|life| bounded(100.0 - life)),
        used_source: sources.life,
        spare,
        spare_limit,
        spare_why: spare_limit.map_or_else(
            || words.drive_spare_why().to_owned(),
            |limit| words.drive_spare_threshold(limit),
        ),
        moved,
        judged: judgement.as_ref().map(|judged| judged.verdict),
        judged_why: judgement.as_ref().map(|judged| {
            if judged.disk {
                words.drive_disk_verdict_why(
                    judged.verdict.code(),
                    judged
                        .attribute
                        .as_ref()
                        .map(|(key, number)| (key.as_str(), *number)),
                )
            } else {
                words.drive_verdict_why(judged.verdict.code())
            }
        }),
        forecast: projection(life, power_on),
        counts,
        names: drive
            .profile
            .as_ref()
            .map(|profile| words.drive_profile_names(&profile.name)),
        activity: activity_of(&drive.prefix, look, column, words),
    }
}

/// One partition of a drive, as its card's block names it (`PartitionRow`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PartitionRow {
    /// "#3", or nothing for the extended frame of an MBR disk, numbered 0.
    pub(crate) number: Option<String>,
    /// What it is for.
    pub(crate) kind: &'static str,
    /// "C:", where a letter begins on it.
    pub(crate) letter: Option<String>,
    /// How large it is, in the unit that suits it alone.
    pub(crate) size: String,
}

/// What the block of a drive's partitions draws (`Partitions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Partitions {
    /// Beside the heading: "GPT · 4 Partitionen".
    pub(crate) table: String,
    /// The partitions, in the order the table keeps them.
    pub(crate) rows: Vec<PartitionRow>,
    /// In place of the rows, for a disk without a table.
    pub(crate) none: Option<&'static str>,
}

/// The partitions of a drive, for its card; nothing where the service names
/// no style - the table could not be read, or the service is older than the
/// field (ADR-0042).
pub(crate) fn partitions_of(drive: &DriveInfo, words: &dyn Words) -> Option<Partitions> {
    let style = drive.partition_style.as_deref()?;
    let listed = &drive.partitions;
    Some(Partitions {
        table: words.drive_partition_table(style, listed.len()),
        rows: listed
            .iter()
            .map(|partition| {
                #[expect(clippy::cast_precision_loss, reason = "a partition's bytes")]
                let bytes = partition.bytes as f64;
                PartitionRow {
                    number: (partition.number > 0).then(|| format!("#{}", partition.number)),
                    kind: words.drive_partition_kind(&partition.kind),
                    letter: partition.letter.as_ref().map(|letter| format!("{letter}:")),
                    size: words.data_like(bytes, bytes),
                }
            })
            .collect(),
        none: (style == "raw").then(|| words.drive_partitions_none()),
    })
}

#[cfg(test)]
mod tests {
    //! What a drive's card is handed, case for case.

    use hwcockpit_ipc::{DrivePartition, SensorInfo};
    use serde_json::json;

    use super::*;
    use crate::model::Model;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// A drive as the service reports one.
    fn a_drive() -> DriveInfo {
        DriveInfo {
            prefix: "storage/0".to_owned(),
            model: "NVMe".to_owned(),
            bytes: Some(1_000_000_000_000),
            ..DriveInfo::default()
        }
    }

    /// A layout and a frame that hold these readings (`reading`).
    fn readings(values: &[(&str, Option<f64>)]) -> Model {
        let info = |id: &str| -> SensorInfo {
            serde_json::from_value(json!({ "id": id, "kind": "data", "name": id }))
                .unwrap_or_else(|error| panic!("{error}"))
        };
        Model {
            sensors: values.iter().map(|(id, _)| info(id)).collect(),
            now: values.iter().map(|(_, value)| *value).collect(),
            ..Model::default()
        }
    }

    /// No hour behind anything.
    fn no_hour<'a>(_: &str) -> Readings<'a> {
        Readings::given(&[], &[])
    }

    /// One hour, the same for every sensor asked (`Kept`).
    struct Kept(Vec<f64>, Vec<Option<f64>>);

    impl Kept {
        /// The hour, as the page reads the record's.
        fn readings(&self) -> Readings<'_> {
            Readings::given(&self.0, &self.1)
        }
    }

    /// Seconds, as the record holds them, one value per moment.
    fn hour_of(values: Vec<Option<f64>>) -> Kept {
        #[expect(clippy::cast_precision_loss, reason = "a few moments")]
        let moments = (0..values.len())
            .map(|at| 1_700_000_000.0 + at as f64)
            .collect();
        Kept(moments, values)
    }

    fn seen(drive: &DriveInfo, model: &Model, column: Column<'_>) -> Seen {
        let speech = speech();
        seen_of(drive, &Lookup::of(model), column, &*speech)
    }

    const TEMPERATURE: &str = "storage/0/temp/composite";

    #[test]
    fn whether_the_layout_knows_a_sensor_is_asked_of_the_map_and_nothing_else() {
        let model = readings(&[(TEMPERATURE, Some(31.0))]);
        let look = Lookup::of(&model);
        assert!(look.place(TEMPERATURE).is_some());
        assert!(look.place("storage/9/temp/composite").is_none());
        // The drive is there and said nothing this cycle.
        let model = readings(&[(TEMPERATURE, None)]);
        let look = Lookup::of(&model);
        assert!(look.place(TEMPERATURE).is_some());
        assert_eq!(look.now(Some(TEMPERATURE)), None);
        assert!(seen(&a_drive(), &model, &no_hour).has);
    }

    #[test]
    fn a_row_of_the_drive_s_own_table_tells_a_kept_nought_from_a_missing_row() {
        let rows = [
            DriveAttribute {
                key: "critical-warning".to_owned(),
                raw: 0,
                ..DriveAttribute::default()
            },
            DriveAttribute {
                key: "available-spare-threshold".to_owned(),
                raw: 10,
                ..DriveAttribute::default()
            },
        ];
        assert_eq!(row_value_of(&rows, "available-spare-threshold"), Some(10.0));
        assert_eq!(row_value_of(&rows, "media-errors"), None);
        assert_eq!(row_value_of(&[], "critical-warning"), None);
        assert_eq!(row_value_of(&rows, "critical-warning"), Some(0.0));
    }

    #[test]
    fn the_end_of_the_temperature_bar_is_the_harsher_threshold_with_the_gentler_marked() {
        let bar = |warning: Option<f64>, critical: Option<f64>| {
            let drive = DriveInfo {
                warning,
                critical,
                ..a_drive()
            };
            let seen = seen(&drive, &readings(&[(TEMPERATURE, Some(40.0))]), &no_hour);
            (seen.ceiling, seen.limit)
        };
        assert_eq!(bar(Some(70.0), Some(85.0)), (Some(85.0), Some(70.0)));
        assert_eq!(bar(Some(70.0), None), (Some(70.0), None));
        assert_eq!(bar(None, Some(85.0)), (Some(85.0), None));
        // The test machine's KIOXIA: no bar against a number this window picked.
        assert_eq!(bar(None, None), (None, None));
    }

    #[test]
    fn what_a_drive_has_moved_is_a_share_of_the_two_together_where_both_are_kept() {
        let moved = |written: Option<f64>, read: Option<f64>| {
            let mut values = Vec::new();
            if let Some(written) = written {
                values.push(("storage/0/data/written", Some(written)));
            }
            if let Some(read) = read {
                values.push(("storage/0/data/read", Some(read)));
            }
            seen(&a_drive(), &readings(&values), &no_hour).moved
        };
        assert_eq!(moved(None, None), None);
        let share = moved(Some(300.0), Some(100.0))
            .and_then(|moved| moved.share)
            .unwrap_or_default();
        assert!((share - 75.0).abs() < 1e-9);
        let alone = moved(Some(300.0), None).expect("an amount");
        assert_eq!((alone.share, alone.written), (None, Some(300.0)));
        assert_eq!(
            moved(Some(0.0), Some(0.0)).and_then(|moved| moved.share),
            None
        );
    }

    #[test]
    fn the_hour_of_a_drive_s_temperature_is_a_chart_with_no_line_for_its_thresholds() {
        let speech = speech();
        let chart = |values: Vec<Option<f64>>, warning, critical| {
            let drive = DriveInfo {
                warning,
                critical,
                ..a_drive()
            };
            let kept = hour_of(values);
            seen(
                &drive,
                &readings(&[(TEMPERATURE, Some(40.0))]),
                &|_: &str| kept.readings(),
            )
            .chart
        };
        let values: Vec<Option<f64>> = [34.0, 36.0, 41.0, 38.0, 35.0, 37.0]
            .into_iter()
            .map(Some)
            .collect();
        let plain = chart(values.clone(), None, None);
        assert_ne!(plain.runs.len(), 0);
        let figures: Vec<&str> = plain
            .axis
            .as_ref()
            .map(|axis| {
                axis.figures
                    .iter()
                    .map(|figure| figure.text.as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(figures, ["41,0", "34,0"]);
        assert!(plain.summary.contains(speech.drive_temperature()));
        let named = chart(values, Some(70.0), Some(85.0));
        assert_eq!(named, plain);
        for values in [vec![], vec![None, None], vec![Some(38.0)]] {
            let chart = chart(values, None, None);
            assert!(chart.runs.is_empty() && chart.axis.is_none() && chart.summary.is_empty());
        }
    }

    #[test]
    fn the_hour_in_words_is_the_mean_beside_a_chart_all_three_without_and_nothing_empty() {
        let speech = speech();
        let facts = |values: Vec<Option<f64>>| {
            let kept = hour_of(values);
            seen(
                &a_drive(),
                &readings(&[(TEMPERATURE, Some(40.0))]),
                &|_: &str| kept.readings(),
            )
            .facts
        };
        let said = |value: f64| said(Some(value), "temperature", &*speech);
        let mean = facts(
            [
                Some(34.0),
                Some(36.0),
                None,
                Some(41.0),
                Some(38.0),
                Some(35.0),
                Some(37.0),
            ]
            .to_vec(),
        );
        assert_eq!(
            mean,
            [HourFact {
                name: speech.span_mean().to_owned(),
                value: said(221.0 / 6.0),
            }]
        );
        assert_eq!(facts(vec![Some(38.0)]).len(), 3);
        assert_eq!(facts(vec![Some(38.0)])[0].value, said(38.0));
        assert_eq!(facts(vec![]).len(), 0);
        assert_eq!(facts(vec![None, None]).len(), 0);
    }

    #[test]
    fn where_a_drive_s_derived_figures_come_from() {
        let speech = speech();
        let samsung = DriveProfile {
            name: "samsung".to_owned(),
            life: Some(177),
            written: Some(241),
            read: None,
        };
        let all = Shown {
            life: true,
            written: true,
            read: true,
        };
        assert_eq!(
            sources_of(Some(&samsung), all, &*speech),
            Sources {
                life: Some("laut Samsung-Profil · Attribut 177".to_owned()),
                moved: Some("laut Samsung-Profil · Attribut 241".to_owned()),
            }
        );
        let with_read = DriveProfile {
            read: Some(242),
            ..samsung.clone()
        };
        assert_eq!(
            sources_of(Some(&with_read), all, &*speech).moved.as_deref(),
            Some("laut Samsung-Profil · Attribute 241 und 242")
        );
        assert_eq!(sources_of(None, all, &*speech), Sources::default());
        let only_read = Shown {
            life: false,
            written: false,
            read: true,
        };
        assert_eq!(
            sources_of(Some(&samsung), only_read, &*speech),
            Sources::default()
        );
        let bare = DriveProfile {
            name: "samsung".to_owned(),
            life: None,
            written: None,
            read: None,
        };
        assert_eq!(sources_of(Some(&bare), all, &*speech), Sources::default());
        let read_alone = DriveProfile {
            read: Some(242),
            ..bare
        };
        assert_eq!(
            sources_of(Some(&read_alone), all, &*speech)
                .moved
                .as_deref(),
            Some("laut Samsung-Profil · Attribut 242")
        );
        // A card of a profiled drive, and one without.
        let drive = DriveInfo {
            prefix: "storage/1".to_owned(),
            bus: "ata".to_owned(),
            profile: Some(samsung),
            ..a_drive()
        };
        let profiled = seen(
            &drive,
            &readings(&[
                ("storage/1/load/life", Some(92.0)),
                ("storage/1/data/written", Some(40_551_293_619.0 * 512.0)),
            ]),
            &no_hour,
        );
        assert_eq!(profiled.used, Some(8.0));
        assert_eq!(
            profiled.used_source.as_deref(),
            Some("laut Samsung-Profil · Attribut 177")
        );
        assert_eq!(
            profiled.moved.and_then(|moved| moved.source).as_deref(),
            Some("laut Samsung-Profil · Attribut 241")
        );
        assert_eq!(profiled.names.as_deref(), Some("Namen laut Samsung-Profil"));
        let plain = seen(
            &a_drive(),
            &readings(&[
                ("storage/0/load/life", Some(97.0)),
                ("storage/0/data/written", Some(28.4e12)),
            ]),
            &no_hour,
        );
        assert_eq!(plain.used, Some(3.0));
        assert_eq!(plain.used_source, None);
        assert_eq!(plain.moved.and_then(|moved| moved.source), None);
        assert_eq!(plain.names, None);
    }

    fn partition(number: u32, bytes: u64, kind: &str, letter: Option<&str>) -> DrivePartition {
        DrivePartition {
            number,
            bytes,
            kind: kind.to_owned(),
            letter: letter.map(str::to_owned),
        }
    }

    #[test]
    fn the_partitions_of_a_drive_are_named_in_the_table_s_order() {
        const MIB: u64 = 1024 * 1024;
        const GIB: u64 = 1024 * MIB;
        let speech = speech();
        let parts = partitions_of(
            &DriveInfo {
                partition_style: Some("gpt".to_owned()),
                partitions: vec![
                    partition(1, 100 * MIB, "efi", None),
                    partition(3, 250 * GIB, "data", Some("C")),
                    partition(2, 16 * MIB, "reserved", None),
                ],
                ..a_drive()
            },
            &*speech,
        )
        .expect("a table");
        assert_eq!(parts.table, speech.drive_partition_table("gpt", 3));
        assert_eq!(parts.none, None);
        let named: Vec<(Option<&str>, &str, Option<&str>)> = parts
            .rows
            .iter()
            .map(|row| (row.number.as_deref(), row.kind, row.letter.as_deref()))
            .collect();
        assert_eq!(
            named,
            [
                (Some("#1"), speech.drive_partition_kind("efi"), None),
                (Some("#3"), speech.drive_partition_kind("data"), Some("C:")),
                (Some("#2"), speech.drive_partition_kind("reserved"), None),
            ]
        );
        assert!(parts.rows[0].size.contains("MiB"));
        assert!(parts.rows[1].size.contains("GiB"));
        // No style, no table - even with partitions beside it.
        assert_eq!(partitions_of(&a_drive(), &*speech), None);
        let unstyled = DriveInfo {
            partitions: vec![partition(1, 1, "data", None)],
            ..a_drive()
        };
        assert_eq!(partitions_of(&unstyled, &*speech), None);
        // A disk without a table.
        let raw = partitions_of(
            &DriveInfo {
                partition_style: Some("raw".to_owned()),
                ..a_drive()
            },
            &*speech,
        )
        .expect("a block");
        assert_eq!(raw.rows.len(), 0);
        assert_eq!(raw.none, Some(speech.drive_partitions_none()));
        assert_eq!(raw.table, speech.drive_partition_table("raw", 0));
        // The extended frame of an MBR disk, and a kind this build does not know.
        let mbr = partitions_of(
            &DriveInfo {
                partition_style: Some("mbr".to_owned()),
                partitions: vec![
                    partition(0, GIB, "extended", None),
                    partition(5, GIB, "something-newer", None),
                ],
                ..a_drive()
            },
            &*speech,
        )
        .expect("a table");
        assert_eq!(mbr.rows[0].number, None);
        assert_eq!(mbr.rows[1].kind, speech.drive_partition_kind("other"));
    }

    #[test]
    fn what_a_drive_is_doing_is_read_where_the_layout_has_it_and_never_nought() {
        const ACTIVITY: &str = "storage/0/load/activity";
        const READ: &str = "storage/0/throughput/read";
        const WRITE: &str = "storage/0/throughput/write";
        let speech = speech();
        let only_temperature = readings(&[(TEMPERATURE, Some(40.0))]);
        assert_eq!(
            activity_of(
                "storage/0",
                &Lookup::of(&only_temperature),
                &no_hour,
                &*speech
            ),
            None
        );
        assert_eq!(seen(&a_drive(), &only_temperature, &no_hour).activity, None);
        let model = readings(&[
            (ACTIVITY, Some(12.5)),
            (READ, Some(142_141.0)),
            (WRITE, Some(20_306.0)),
        ]);
        let busy =
            activity_of("storage/0", &Lookup::of(&model), &no_hour, &*speech).expect("an activity");
        assert_eq!(busy.busy, Some(12.5));
        assert_eq!(busy.quality, None);
        assert_eq!(
            busy.read,
            Some((
                speech.reading(Some(142_141.0), "throughput"),
                speech.unit("throughput", Some(142_141.0))
            ))
        );
        assert_eq!(
            busy.written,
            Some((
                speech.reading(Some(20_306.0), "throughput"),
                speech.unit("throughput", Some(20_306.0))
            ))
        );
        let silent = readings(&[(ACTIVITY, None), (READ, None), (WRITE, None)]);
        let none = activity_of("storage/0", &Lookup::of(&silent), &no_hour, &*speech)
            .expect("an activity");
        assert_eq!((none.busy, none.read, none.written), (None, None, None));
        let hour = |_: &str| {
            Readings::given(
                &[1_700_000_000.0, 1_700_000_001.0, 1_700_000_002.0],
                &[Some(1.0), Some(3.0), Some(2.0)],
            )
        };
        let drawn = activity_of(
            "storage/0",
            &Lookup::of(&readings(&[(ACTIVITY, Some(2.0))])),
            &hour,
            &*speech,
        )
        .expect("an activity");
        assert_ne!(drawn.chart.runs.len(), 0);
        assert!(drawn.chart.summary.contains(speech.drive_activity()));
        assert_ne!(drawn.facts.len(), 0);
    }

    /// An idle drive's hour - about 1 %, or nought throughout - has the axis
    /// of a busy drive's that reached 80 %: the whole share framed, "100,0"
    /// on the hairline at the top of the line's room and "0,0" at the foot,
    /// the middle between them, so that its chart is as tall (asked for on
    /// 2026-11-21). The line itself stays where its readings put it.
    #[test]
    fn a_drive_s_activity_is_charted_against_the_whole_share_flat_or_busy() {
        const ACTIVITY: &str = "storage/0/load/activity";
        let speech = speech();
        let model = readings(&[(ACTIVITY, Some(1.0))]);
        let chart = |values: Vec<Option<f64>>| {
            let kept = hour_of(values);
            activity_of(
                "storage/0",
                &Lookup::of(&model),
                &|_: &str| kept.readings(),
                &*speech,
            )
            .expect("an activity")
            .chart
        };
        let flat = chart(
            [0.5, 0.6, 0.5, 1.1, 0.4, 0.6]
                .into_iter()
                .map(Some)
                .collect(),
        );
        let idle = chart(vec![Some(0.0); 6]);
        let busy = chart(
            [1.0, 80.0, 3.0, 40.0, 2.0, 1.0]
                .into_iter()
                .map(Some)
                .collect(),
        );
        let axis = busy.axis.clone().expect("an axis");
        assert_eq!(flat.axis.as_ref(), Some(&axis));
        assert_eq!(idle.axis.as_ref(), Some(&axis));
        let figures: Vec<(&str, f64)> = axis
            .figures
            .iter()
            .map(|figure| (figure.text.as_str(), figure.at))
            .collect();
        let top = SPARK.pad / SPARK.height * 100.0;
        assert_eq!(figures, [("100,0", top), ("0,0", 100.0)]);
        assert_eq!(axis.lines, [top, f64::midpoint(top, 100.0), 100.0]);
        // The lines where their readings put them: the idle one on the foot,
        // the busy one up to four fifths of the room.
        let highest = |chart: &HourChart| {
            chart
                .runs
                .iter()
                .flat_map(|run| run.line.iter().map(|(_, y)| *y))
                .fold(f64::INFINITY, f64::min)
        };
        assert!(highest(&idle) >= SPARK.height - 0.05, "{}", highest(&idle));
        assert!(highest(&busy) < SPARK.height * 0.4, "{}", highest(&busy));
    }

    /// A drive's card worked out from the
    /// record's hour read in place says what it says worked out from a copy
    /// of the hour, as the page took one for the temperature and the
    /// activity of every drive each frame - and a copy with one reading
    /// changed says something else, so the hour was read at all.
    #[test]
    fn a_drive_read_from_the_record_in_place_says_what_its_copy_says() {
        use crate::charts::history::{Copied, recorded};
        let ids = [TEMPERATURE, "storage/0/load/activity"];
        let record = recorded(&ids, 30, &|at, second| {
            let base = if at == 0 { 33.0 } else { 2.0 };
            (second % 6 != 1).then(|| base + f64::from(second % 9) * 0.7)
        });
        let model = readings(&[(ids[0], Some(38.0)), (ids[1], Some(4.0))]);
        let copied = Copied::of(&record, &ids);
        let read = seen(&a_drive(), &model, &|id: &str| record.readings(id));
        let copy = seen(&a_drive(), &model, &|id: &str| copied.readings(id));
        assert_eq!(read, copy);
        assert_ne!(read.chart.runs.len(), 0);
        assert!(
            read.activity
                .as_ref()
                .is_some_and(|activity| !activity.chart.runs.is_empty())
        );
        for id in ids {
            let changed = copied.clone().with(id, 4, Some(70.0));
            let other = seen(&a_drive(), &model, &|id: &str| changed.readings(id));
            assert_ne!(read, other, "{id}");
        }
    }

    #[test]
    fn the_colour_a_verdict_is_said_in_is_never_the_only_thing_that_says_it() {
        use crate::look::DARK;
        use crate::pages::overview::drives::tone;
        assert_ne!(tone(Verdict::Watch, &DARK), tone(Verdict::Serious, &DARK));
        assert_ne!(tone(Verdict::Serious, &DARK), tone(Verdict::Healthy, &DARK));
    }
}
