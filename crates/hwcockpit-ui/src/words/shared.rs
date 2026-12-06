// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the catalogue says the same in every language.
//!
//! The test of what belongs here: would an English window have the same
//! value? An IEC unit symbol ("GiB"), the brand, the dash for a missing value
//! and the arithmetic of a duration are the same; a word, or a key's name on
//! the keyboard ("Strg"), are not, and stay in `de.rs` and `en.rs`.
//!
//! The functions here write numbers and units only, and each language's
//! catalogue says them through its own method that calls them - so that a
//! language that wanted them otherwise has its place to say so, and a
//! catalogue without the method does not compile.

use super::locale::{Digits, Locale, Moment, Places};

/// The program's name, in the header and on the start screen.
pub(crate) const BRAND: &str = "HardwareCockpit";

/// The dash where a value is missing (`reading` of nothing): a fan standing
/// still and a sensor that said nothing are different facts.
pub(crate) const MISSING: &str = "–";

/// Whether the service's safeguards run, for the status bar's word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Safeguards {
    Active,
    Missing,
    Unknown,
}

/// A kibibyte, a mebibyte and a gibibyte: bytes are counted in powers of two.
const KIB: f64 = 1024.0;
const MIB: f64 = KIB * KIB;
const GIB: f64 = MIB * KIB;

/// The binary unit an amount of bytes reads in. Memory and drives never reach
/// below the mebibyte; a network interface does, and "0,0 MiB/s" is not what
/// a trickle of a few hundred bytes a second says.
pub(crate) fn bytes_in(value: f64) -> &'static str {
    let size = value.abs();
    if size >= GIB {
        "GiB"
    } else if size >= MIB {
        "MiB"
    } else if size >= KIB {
        "KiB"
    } else {
        "B"
    }
}

/// How many bytes one of those units stands for.
pub(crate) fn bytes_per(named: &str) -> f64 {
    match named {
        "GiB" => GIB,
        "MiB" => MIB,
        "KiB" => KIB,
        _ => 1.0,
    }
}

/// The unit a duration in seconds reads in: hours from the first hour on,
/// minutes before.
pub(crate) fn duration_in(value: f64) -> &'static str {
    if value.abs() >= 3600.0 { "h" } else { "min" }
}

/// One reading, formatted for its kind (`reading`). A reading that is not
/// there is a dash, never a nought.
pub(crate) fn reading(locale: &Locale, value: Option<f64>, kind: &str) -> String {
    let Some(value) = value else {
        return MISSING.to_owned();
    };
    match kind {
        // Whole things, counted: a drive was switched on 842 times, not 842,0.
        "count" => locale.figure(value, Digits::most(0)),
        // Whole decibels, as Windows reports them (ADR-0157), with the minus
        // the window writes its negatives with.
        "signal" => locale.signed_whole(value),
        // In the unit `unit` names for the same value.
        "duration" => {
            let per = if duration_in(value) == "h" {
                3600.0
            } else {
                60.0
            };
            locale.figure(value / per, Digits::most(0))
        }
        // In the unit `unit` names for the same value: a tenth of a GiB,
        // whole MiB - and a rate to a tenth of a MiB, because the difference
        // between 2 and 2,4 MiB/s is the difference between two lines
        // somebody is watching.
        "data" | "throughput" => {
            let named = bytes_in(value);
            let places = usize::from(named == "GiB" || (named == "MiB" && kind == "throughput"));
            locale.figure(value / bytes_per(named), Digits::exactly(places))
        }
        // Carried in °C, shown in the unit chosen.
        "temperature" => locale.temperature_figure(value, Places::fixed(1)),
        // A voltage to the millivolt, as the chips report it, and a current
        // to the milliampere (ADR-0182); speeds and clocks whole; the rest to
        // a tenth.
        "speed" | "clock" => locale.figure(value, Digits::exactly(0)),
        "voltage" | "current" => locale.figure(value, Digits::exactly(3)),
        _ => locale.figure(value, Digits::exactly(1)),
    }
}

/// The unit a sensor kind is measured in (`unit`). For an amount of memory
/// the reading decides it, so it is passed along; without one there is no
/// unit to show, rather than a guessed one beside a dash. A temperature's is
/// the unit chosen, which [`reading`] converts to.
pub(crate) fn unit(locale: &Locale, kind: &str, value: Option<f64>) -> String {
    match kind {
        "temperature" => locale.temperature_symbol().to_owned(),
        "speed" => "rpm".to_owned(),
        "voltage" => "V".to_owned(),
        "load" | "level" => "%".to_owned(),
        "clock" => "MHz".to_owned(),
        "power" => "W".to_owned(),
        "throughput" => value.map_or_else(String::new, |value| format!("{}/s", bytes_in(value))),
        "data" => value.map_or_else(String::new, |value| bytes_in(value).to_owned()),
        "duration" => value.map_or_else(String::new, |value| duration_in(value).to_owned()),
        // A radio signal's strength, as Windows reports it (ADR-0157).
        "signal" => "dBm".to_owned(),
        // A fan channel's or a rail's current, a loop's flow (ADR-0182).
        "current" => "A".to_owned(),
        "flow" => "l/h".to_owned(),
        // What a battery holds (ADR-0186).
        "energy" => "Wh".to_owned(),
        _ => String::new(),
    }
}

/// A duration in hours, minutes and seconds (`duration`): "3 h 12 min",
/// "4 min 5 s", "7 s".
pub(crate) fn duration(seconds: u64) -> String {
    let hours = seconds / 3600;
    let minutes = seconds % 3600 / 60;
    if hours > 0 {
        format!("{hours} h {minutes} min")
    } else if minutes > 0 {
        format!("{minutes} min {} s", seconds % 60)
    } else {
        format!("{seconds} s")
    }
}

/// Minutes and seconds, "1:05", for the detailed report's clock
/// (`run_clock`, written alike in both languages).
pub(crate) fn run_clock(seconds: f64) -> String {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "whole seconds of a run of minutes, never below nought"
    )]
    let whole = seconds.max(0.0).floor() as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

/// Whether an output is a device's rather than a board chip's, for the words of
/// its mark and of its proof run: a USB device's, under `hid/` (ADR-0182), or a
/// graphics card's cooler, under `gpu/` (ADR-0188). `id` is an output's
/// identifier or a chip's prefix; without one, a chip's.
pub(crate) fn of_a_device(id: Option<&str>) -> bool {
    id.is_some_and(|id| id.starts_with("hid/") || id.starts_with("gpu/"))
}

/// How long an outage lasts, coarse enough to read at a glance
/// (`outage_lasted`): seconds for the first minute, whole minutes for the
/// first hour, then hours and minutes.
pub(crate) fn outage_lasted(seconds: u64) -> String {
    if seconds < 60 {
        return format!("{seconds} s");
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return format!("{minutes} min");
    }
    format!("{} h {} min", minutes / 60, minutes % 60)
}

/// How often the service reads: "1 Hz", "3,33 Hz".
pub(crate) fn sampling_rate(locale: &Locale, cycle_ms: u32) -> String {
    format!(
        "{} Hz",
        locale.figure(1000.0 / f64::from(cycle_ms), Digits::most(2))
    )
}

/// A load in whole per cent.
pub(crate) fn whole_load(locale: &Locale, percent: f64) -> String {
    format!(
        "{} {}",
        locale.figure(percent, Digits::most(0)),
        unit(locale, "load", None)
    )
}

/// A moment, as the clock of this machine writes it (`moment`).
pub(crate) fn moment(locale: &Locale, unix_ms: u64) -> String {
    locale.moment(unix_ms, Moment::Time)
}

/// A count, as the language writes a whole number: grouped by thousands.
pub(crate) fn count(locale: &Locale, many: usize) -> String {
    #[expect(clippy::cast_precision_loss, reason = "a count of sensors")]
    locale.figure(many as f64, Digits::exactly(0))
}

/// The road a reading is read on, by the front of its identifier
/// (`sensor_source`), for each language to name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    Board,
    Telemetry,
    Smu,
    Processor,
    Graphics,
    Memory,
    Storage,
    Usb,
    Battery,
    Controller,
    Firmware,
    Custom,
    Placeholder,
    Unknown,
}

/// The sensors of the SMU's power table (ADR-0183): TDC and EDC, the
/// fabric, uncore and memory clocks and the SoC's temperature, under the
/// processor's prefix (`SMU_SENSOR`).
fn smu_sensor(id: &str) -> bool {
    under_numbered(id, "cpu/").is_some_and(|rest| {
        matches!(
            rest,
            "current/tdc"
                | "current/edc"
                | "clock/fabric"
                | "clock/uncore"
                | "clock/memory"
                | "temp/soc"
        )
    })
}

/// The sensors of the processor's telemetry (ADR-0184): the parts round the
/// cores and the powers under the processor, the DRAM and the throughputs
/// under the memory, the graphics die under the graphics in the processor
/// (`TELEMETRY_SENSOR`).
fn telemetry_sensor(id: &str) -> bool {
    if let Some(rest) = under_numbered(id, "cpu/") {
        return matches!(
            rest,
            "temp/pch"
                | "temp/system-agent"
                | "temp/ipu"
                | "temp/display"
                | "temp/vpu"
                | "temp/media"
                | "temp/graphics-min"
                | "temp/graphics-max"
                | "power/package-telemetry"
                | "power/vr-ia"
                | "power/vr-gt"
        );
    }
    if let Some(rest) = under_numbered(id, "memory/") {
        return matches!(
            rest,
            "temp/dram"
                | "throughput/read"
                | "throughput/write"
                | "throughput/io-read"
                | "throughput/io-write"
        );
    }
    under_numbered(id, "gpu/intel/")
        .is_some_and(|rest| matches!(rest, "temp/die-min" | "temp/die-max" | "power/vr-gt"))
}

/// What follows `<front><number>/` in an identifier, where it begins so.
fn under_numbered<'a>(id: &'a str, front: &str) -> Option<&'a str> {
    let rest = id.strip_prefix(front)?;
    let (number, rest) = rest.split_once('/')?;
    (!number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit())).then_some(rest)
}

/// Where a reading comes from, read off its identifier.
pub(crate) fn source_of(id: &str) -> Source {
    const FRONTS: [(&str, Source); 10] = [
        ("cpu/", Source::Processor),
        ("gpu/", Source::Graphics),
        ("memory/", Source::Memory),
        ("storage/", Source::Storage),
        ("hid/", Source::Usb),
        ("battery/", Source::Battery),
        ("ec/", Source::Controller),
        ("acpi/", Source::Firmware),
        ("custom/", Source::Custom),
        ("mock/", Source::Placeholder),
    ];
    if id.starts_with("lpc/") {
        return Source::Board;
    }
    if telemetry_sensor(id) {
        return Source::Telemetry;
    }
    if smu_sensor(id) {
        return Source::Smu;
    }
    FRONTS
        .iter()
        .find(|(front, _)| id.starts_with(front))
        .map_or(Source::Unknown, |(_, source)| *source)
}

/// A control's name with the key that does the same thing, as one name
/// (`with_key`): "Zoom vergrößern (Strg+Plus)".
pub(crate) fn with_key(name: &str, key: &str) -> String {
    format!("{name} ({key})")
}

/// A zoom in whole per cent: "150 %", grouped as the tag groups, which a zoom
/// of at most 500 % never needs.
pub(crate) fn zoom_percent(locale: &Locale, percent: u32) -> String {
    format!("{} %", locale.figure(f64::from(percent), Digits::most(0)))
}

/// A length of a cycle in seconds, as the sampling rate's sentence says it
/// (`sampling_why`): up to two places.
pub(crate) fn cycle_seconds(locale: &Locale, cycle_ms: u32) -> String {
    locale.figure(f64::from(cycle_ms) / 1000.0, Digits::most(2))
}

/// A duty to two places at most, as a fixed value of an error behaviour is
/// said (`decimal`).
pub(crate) fn decimal(locale: &Locale, value: f64) -> String {
    locale.figure(value, Digits::most(2))
}

/// The word a mix's operation is written as, which `mix_operation` says.
pub(crate) fn operation_word(operation: hwcockpit_config::MixOperation) -> &'static str {
    match operation {
        hwcockpit_config::MixOperation::Max => "max",
        hwcockpit_config::MixOperation::Min => "min",
        hwcockpit_config::MixOperation::Average => "average",
        hwcockpit_config::MixOperation::Sum => "sum",
        hwcockpit_config::MixOperation::Subtract => "subtract",
    }
}

/// An offset sensor's shift as its line in the list says it, in either
/// language: "+ 2 K", "− 0,5 K" by the difference in the unit chosen, or "×
/// 1,1".
pub(crate) fn shift_said(locale: &Locale, offset: hwcockpit_config::SensorOffset) -> String {
    match offset {
        hwcockpit_config::SensorOffset::Absolute { celsius } => format!(
            "{} {}",
            if celsius < 0.0 { "−" } else { "+" },
            locale.temperature_delta(f64::from(celsius.abs()), Places::to(2))
        ),
        hwcockpit_config::SensorOffset::Proportional { factor } => {
            format!("× {}", decimal(locale, f64::from(factor)))
        }
    }
}

/// A reading with its unit after a space, or alone where its kind has none
/// - how a chart's sentences say a reading (`said` in `chart_line_summary`).
pub(crate) fn reading_with_unit(locale: &Locale, value: Option<f64>, kind: &str) -> String {
    let named = unit(locale, kind, value);
    let shown = reading(locale, value, kind);
    if named.is_empty() {
        shown
    } else {
        format!("{shown} {named}")
    }
}

/// A chart's heading with the unit its value axis counts in.
pub(crate) fn with_unit(title: &str, named: &str) -> String {
    if named.is_empty() {
        title.to_owned()
    } else {
        format!("{title} ({named})")
    }
}

/// The button of a chart's window: "5 min", "1 h".
pub(crate) fn range_label(minutes: u32) -> String {
    if minutes >= 60 {
        format!("{} h", minutes / 60)
    } else {
        format!("{minutes} min")
    }
}

/// How long ago a small hour's record begins, in the unit its left end
/// says it in (`hour_began`, ADR-0293): seconds under a minute, minutes up
/// to the hour and wherever the hours are not whole, whole hours past it -
/// "vor 6 h" rather than "vor 360 min".
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Began {
    Seconds(f64),
    Minutes(f64),
    Hours(f64),
}

/// The left end of a small hour whose record begins `seconds` ago.
pub(crate) fn began(seconds: f64) -> Began {
    let whole = crate::charts::band::round_half_up(seconds).max(0.0);
    if whole < 60.0 {
        return Began::Seconds(whole);
    }
    let minutes = crate::charts::band::round_half_up(whole / 60.0);
    if minutes > 60.0 && minutes % 60.0 == 0.0 {
        Began::Hours(minutes / 60.0)
    } else {
        Began::Minutes(minutes)
    }
}

#[cfg(test)]
mod began_tests {
    use super::{Began, began};

    /// "the left end says whole hours past the hour, minutes elsewhere"
    /// (ADR-0293).
    #[test]
    fn the_left_end_says_whole_hours_past_the_hour_and_minutes_elsewhere() {
        assert_eq!(began(30.0), Began::Seconds(30.0));
        assert_eq!(began(300.0), Began::Minutes(5.0));
        assert_eq!(began(3600.0), Began::Minutes(60.0));
        assert_eq!(began(5400.0), Began::Minutes(90.0));
        assert_eq!(began(21_570.0), Began::Hours(6.0));
    }
}

/// A text with its first letter in capitals: "letzte Stunde" as the entry
/// of a list says it.
pub(crate) fn capitalised(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// A byte amount in the unit and to the place another is said in
/// (`data_like`): a tenth of a GiB, whole MiB.
pub(crate) fn data_like(locale: &Locale, value: f64, like: f64) -> String {
    let named = bytes_in(like);
    let places = usize::from(named == "GiB");
    format!(
        "{} {named}",
        locale.figure(value / bytes_per(named), Digits::exactly(places))
    )
}

/// The moment a hard disk fell asleep, as `drive_asleep` writes it: the time
/// of day to the minute where it was today, with its day where it was not
/// (the calendar day compared, hour and minute as two digits).
pub(crate) fn asleep_moment(locale: &Locale, since: u64, now: u64) -> String {
    let day = |unix_ms: u64| {
        crate::words::locale::local_moment(unix_ms)
            .map(|moment| (moment.year, moment.month, moment.day))
    };
    let shape = if day(since) == day(now) {
        Moment::ShortTime
    } else {
        Moment::DayShortTime
    };
    locale.moment(since, shape)
}

/// An amount a drive has moved, in the decimal units drives are rated in
/// (`drive_size`, alike in both languages): a tenth where the figure is
/// under a hundred, whole above it, bytes below a megabyte.
pub(crate) fn drive_size(locale: &Locale, bytes: f64) -> String {
    for (size, name) in [(1e12, "TB"), (1e9, "GB"), (1e6, "MB")] {
        if bytes.abs() >= size {
            let places = usize::from(bytes / size < 100.0);
            return format!(
                "{} {name}",
                locale.figure(bytes / size, Digits::exactly(places))
            );
        }
    }
    format!("{} B", locale.figure(bytes, Digits::default()))
}

/// The maker a drive's profile is named after, by the service's code
/// (`drive_maker`, alike in both languages): only Samsung's profile
/// names anything yet, and a code this build does not know is shown as it
/// came.
pub(crate) fn drive_maker(code: &str) -> &str {
    match code {
        "samsung" => "Samsung",
        other => other,
    }
}

/// One value of a drive's table in the unit its quantity names
/// (`drive_value`, alike in both languages): flags in hexadecimal,
/// Kelvin as degrees in the unit chosen, the rest whole with its symbol.
pub(crate) fn drive_value(locale: &Locale, raw: f64, quantity: &str) -> String {
    let whole = |value: f64| locale.figure(value, Digits::most(0));
    match quantity {
        "flags" => {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a byte of flags"
            )]
            let byte = raw.max(0.0) as u64;
            format!("0x{byte:02X}")
        }
        "kelvin" => locale.temperature(raw - 273.0, Places::to(0)),
        "percent" => format!("{} %", whole(raw)),
        "hours" => format!("{} h", whole(raw)),
        "minutes" => format!("{} min", whole(raw)),
        "seconds" => format!("{} s", whole(raw)),
        "bytes" => drive_size(locale, raw),
        _ => whole(raw),
    }
}

/// A number rounded until it stops pretending: two significant digits
/// (`roughly`, alike in both languages).
pub(crate) fn roughly(locale: &Locale, value: f64) -> String {
    if value <= 0.0 {
        return "0".to_owned();
    }
    let size = 10_f64.powf((value.log10().floor() - 1.0).max(0.0));
    locale.figure((value / size).round() * size, Digits::default())
}

/// A number an errand or the service sent with a failure, where it is there
/// and a number.
pub(crate) fn number_in(data: Option<&serde_json::Value>, name: &str) -> Option<f64> {
    data?.get(name)?.as_f64()
}

/// A number as a sentence writes it: a whole one without a point.
pub(crate) fn plain(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a whole number well within an i64"
        )]
        let whole = value as i64;
        whole.to_string()
    } else {
        value.to_string()
    }
}

/// A number rounded to a whole one, a half up towards plus infinity, and
/// written as [`plain`] writes it.
pub(crate) fn rounded(value: f32) -> String {
    plain((f64::from(value) + 0.5).floor())
}

/// A file's size as a person reads it: in megabytes to a place from 1024
/// kibibytes, else in whole kilobytes, at least one.
pub(crate) fn file_size(locale: &Locale, bytes: f64) -> String {
    let kib = bytes / 1024.0;
    if kib >= 1024.0 {
        format!("{} MB", locale.figure(kib / 1024.0, Digits::most(1)))
    } else {
        format!(
            "{} KB",
            locale.figure(kib.round().max(1.0), Digits::default())
        )
    }
}

/// A session's length as `drive_session` writes it: "4 h 56 min" from an
/// hour, "48 min" below one.
pub(crate) fn session_length(seconds: f64) -> String {
    let hours = (seconds / 3600.0).floor();
    let minutes = ((seconds % 3600.0) / 60.0).round();
    if hours > 0.0 {
        format!("{hours} h {minutes:02} min")
    } else {
        format!("{minutes} min")
    }
}

/// How many whole minutes ago a table was read, at the moment `now`; none
/// under ninety seconds, which is "just read".
pub(crate) fn read_minutes_ago(at: u64, now: u64) -> Option<u64> {
    #[expect(clippy::cast_precision_loss, reason = "milliseconds of an age")]
    let seconds = (now.saturating_sub(at) as f64 / 1000.0).round();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "minutes of an age"
    )]
    (seconds >= 90.0).then(|| (seconds / 60.0).round() as u64)
}

/// Seconds as whole minutes, rounded and never under nought, and the whole
/// hours in them.
pub(crate) fn hours_and_minutes(seconds: f64) -> (u64, u64) {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a battery's time left, in minutes"
    )]
    let minutes = (seconds / 60.0).round().max(0.0) as u64;
    (minutes / 60, minutes)
}

/// A link speed in whole megabits a second, the figure alone; nothing where
/// the driver reports no speed, which nought is as well (for
/// `network_link`, `network_speed` and `network_link_tag`, alike in both
/// languages).
pub(crate) fn megabits(locale: &Locale, bits: Option<u64>) -> Option<String> {
    #[expect(clippy::cast_precision_loss, reason = "bits a second of a link")]
    bits.filter(|bits| *bits > 0)
        .map(|bits| locale.figure(bits as f64 / 1_000_000.0, Digits::most(0)))
}

/// The link speed as the tag beside an interface's name carries it
/// (`network_link_tag`, alike in both languages): the figure, both
/// directions only where they differ; nothing where the driver reports no
/// speed either way.
pub(crate) fn link_tag(locale: &Locale, into: Option<u64>, out: Option<u64>) -> Option<String> {
    let (down, up) = (megabits(locale, into), megabits(locale, out));
    if down.is_none() && up.is_none() {
        return None;
    }
    let figure = if down == up {
        down.unwrap_or_default()
    } else {
        format!(
            "{} / {}",
            down.as_deref().unwrap_or(MISSING),
            up.as_deref().unwrap_or(MISSING)
        )
    };
    Some(format!("{figure} Mbit/s"))
}

/// A share of the design, whole, as the capacity's sentence writes it
/// (`battery_share`).
pub(crate) fn battery_share(locale: &Locale, percent: f64) -> String {
    format!("{} %", locale.figure(percent, Digits::most(0)))
}

/// Watt-hours to the tenth.
pub(crate) fn battery_wh(locale: &Locale, wh: f64) -> String {
    format!("{} Wh", locale.figure(wh, Digits::exactly(1)))
}

/// The step an amount is snapped to before it is said: a tenth of a GiB, one
/// MiB, one KiB, one byte.
pub(crate) fn data_step(value: f64) -> f64 {
    let named = bytes_in(value);
    bytes_per(named) / if named == "GiB" { 10.0 } else { 1.0 }
}

/// A plain rail's name in the window's language (`rail_name`):
/// "+3.3V" as "+3,3 V" - the figure written for the tag with as many places
/// as the table gives it, and a space before the "V". Nothing where the name
/// is not one.
pub(crate) fn rail_name(locale: &Locale, name: &str) -> Option<String> {
    let rest = name.strip_suffix('V')?;
    let sign = rest
        .chars()
        .next()
        .filter(|sign| *sign == '+' || *sign == '-')?;
    let figure = rest.get(1..)?;
    let (whole, part) = figure
        .split_once('.')
        .map_or((figure, None), |(whole, part)| (whole, Some(part)));
    let digits =
        |text: &str| !text.is_empty() && text.chars().all(|letter| letter.is_ascii_digit());
    if !digits(whole) || part.is_some_and(|part| !digits(part)) {
        return None;
    }
    let places = part.map_or(0, str::len);
    let value: f64 = format!("{whole}.{}", part.unwrap_or("0")).parse().ok()?;
    Some(format!(
        "{sign}{} V",
        locale.figure(value, Digits::exactly(places).ungrouped())
    ))
}

/// The text of a named field among the fields of a log line, without the
/// quotes the service writes a string in (`field_word` in both languages,
/// and the events, which read it the same way).
///
/// The service joins the fields of a line into one string of `name=value`
/// separated by spaces, with the value as Rust's `Debug` writes it - a
/// string in quotes (`Said::record_debug` in `hwcockpitd/src/logbuffer.rs`).
/// Nothing where the field is not there: a line from an older service, or
/// one whose fields were cut.
pub(crate) fn field_word<'a>(fields: Option<&'a str>, name: &str) -> Option<&'a str> {
    fields?.split(' ').find_map(|part| {
        let (key, value) = part.split_once('=')?;
        if key.is_empty() || key != name {
            return None;
        }
        Some(
            value
                .strip_prefix('"')
                .and_then(|inner| inner.strip_suffix('"'))
                .unwrap_or(value),
        )
    })
}

/// A named field read as a number: nothing where it is not there or is not
/// one - a line from an older service carries fields this build has never
/// heard of, and fewer than it expects.
pub(crate) fn field_number(fields: Option<&str>, name: &str) -> Option<f64> {
    let value = field_word(fields, name)?;
    // A field written empty is read as nought.
    let many = if value.trim().is_empty() {
        0.0
    } else {
        value.trim().parse::<f64>().ok()?
    };
    many.is_finite().then_some(many)
}

/// A text field by its name, whole even where it holds blanks
/// (`field_quoted`): a plan's name may ("Ultimative Leistung"), and
/// [`field_word`] cuts at them.
pub(crate) fn field_quoted(fields: Option<&str>, name: &str) -> Option<String> {
    let text = fields?;
    let opening = format!("{name}=\"");
    let quoted = text.match_indices(&opening).find_map(|(at, _)| {
        let starts = at == 0 || text.get(..at).is_some_and(|before| before.ends_with(' '));
        let rest = text.get(at + opening.len()..)?;
        starts.then(|| rest.split_once('"').map(|(inside, _)| inside.to_owned()))?
    });
    quoted.or_else(|| field_word(fields, name).map(str::to_owned))
}

/// A name out of a field: an account, as the service writes it down
/// (`field_name`). Rust's `Debug` doubles the backslash between the machine
/// and the account, and a name with a blank in it arrives cut in two, its
/// first half with an opening quote and no closing one - half a name is
/// worse than none, and such a field is not said at all.
pub(crate) fn field_name(fields: Option<&str>, name: &str) -> Option<String> {
    let value = field_word(fields, name)?;
    if value.is_empty() || value.contains('"') {
        return None;
    }
    Some(value.replace("\\\\", "\\"))
}

/// The slowest ramp the service runs, in percent per second
/// (`MIN_STEP_PER_S` in `crates/hwcockpit-config/src/validate.rs`).
pub(crate) const RAMP_FLOOR: f64 = 0.5;

/// The emergency rule's thresholds as a line of the log writes them, three
/// numbers with strokes between ("98/12/20"), each finite
/// (`thresholds_said`); nothing otherwise.
pub(crate) fn three_numbers(word: &str) -> Option<[f64; 3]> {
    let parts: Vec<f64> = word
        .split('/')
        .map(|part| {
            // An empty part reads as nought.
            if part.trim().is_empty() {
                Some(0.0)
            } else {
                part.trim().parse::<f64>().ok()
            }
        })
        .collect::<Option<Vec<f64>>>()?;
    match parts.as_slice() {
        [enter, below, hold] if parts.iter().all(|part| part.is_finite()) => {
            Some([*enter, *below, *hold])
        }
        _ => None,
    }
}

/// Whether a number read from a line's fields is exactly `whole`.
pub(crate) fn exactly(value: f64, whole: f64) -> bool {
    value.partial_cmp(&whole) == Some(std::cmp::Ordering::Equal)
}

/// How long an occasion lasted: seconds up to a minute, minutes and seconds
/// beyond - nobody counts 143 seconds.
pub(crate) fn lasted_for(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds} s")
    } else {
        format!("{} min {:02} s", seconds / 60, seconds % 60)
    }
}

/// A clock in gigahertz, without its unit, to two places
/// (`gigahertz_figure`): megahertz is what the sensor carries.
pub(crate) fn gigahertz_figure(locale: &Locale, megahertz: f64) -> String {
    locale.figure(megahertz / 1000.0, Digits::exactly(2))
}

/// A clock in gigahertz with the unit joined on (`gigahertz`).
pub(crate) fn gigahertz(locale: &Locale, megahertz: f64) -> String {
    format!("{} GHz", gigahertz_figure(locale, megahertz))
}

/// A voltage without its unit, to three places as the chips report it
/// (`volt_figure`).
pub(crate) fn volt_figure(locale: &Locale, value: f64) -> String {
    locale.figure(value, Digits::exactly(3))
}

/// A power in watts, to a tenth where it has one: "28 W", "96,3 W".
pub(crate) fn watts_figure(locale: &Locale, watts: f64) -> String {
    format!("{} W", locale.figure(watts, Digits::most(1)))
}

/// The window a power limit is averaged over: seconds from one second up,
/// milliseconds below.
pub(crate) fn limit_window(locale: &Locale, seconds: f64) -> String {
    if seconds >= 1.0 {
        format!("{} s", locale.figure(seconds, Digits::most(1)))
    } else {
        format!("{} ms", locale.figure(seconds * 1000.0, Digits::most(1)))
    }
}

/// What a group of the cores measured over the hour, as two bare figures
/// (`group_range`): each in the figure its rows are set in.
pub(crate) fn group_range(locale: &Locale, measurement: &str, low: f64, high: f64) -> String {
    let figure = |value: f64| match measurement {
        "clock" => gigahertz_figure(locale, value),
        "voltage" => volt_figure(locale, value),
        "temperature" => locale.temperature_figure(value, Places::default()),
        "power" => reading(locale, Some(value), "power"),
        // Rounded half up, written with no separators and no "-0".
        _ => format!("{}", (value + 0.5).floor() + 0.0),
    };
    format!("{} – {}", figure(low), figure(high))
}

/// The number on one line of a band's rule: as many places as the step needs
/// and no more than three, a clock in gigahertz, a temperature in the unit
/// chosen.
pub(crate) fn group_mark(locale: &Locale, measurement: &str, value: f64, step: f64) -> String {
    let thousandth = if measurement == "clock" { 1000.0 } else { 1.0 };
    let grid = step / thousandth;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "held to 0..=3 before the cast"
    )]
    let places = (-grid.log10()).ceil().clamp(0.0, 3.0) as usize;
    let shown = if measurement == "temperature" {
        locale.to_shown(value)
    } else {
        value / thousandth
    };
    locale.figure(shown, Digits::exactly(places))
}

/// A core in the rows of the groups, by its place in the processor's
/// enumeration counted from one.
pub(crate) fn core_label(index: usize) -> String {
    format!("#{}", index + 1)
}

/// One run of equally ranked cores: "#1–#6 schnell", or one core alone.
pub(crate) fn core_class_run(from: &str, to: &str, badge: &str) -> String {
    if from == to {
        format!("{from} {badge}")
    } else {
        format!("{from}–{to} {badge}")
    }
}

/// A region's GUID of the processor's telemetry, in hex as Intel writes it
/// (`telemetry_guid`).
pub(crate) fn telemetry_guid(guid: u32) -> String {
    format!("GUID 0x{guid:08X}")
}

/// The power plan and the mode's name: once where the two say the same,
/// letters' case aside - Windows names the plan "Ausbalanciert" and the mode
/// is "Ausbalanciert" too -, and otherwise each after its own word,
/// `names`, with a dot between them - "Plan: Ausbalanciert · Modus: Beste
/// Leistung" -, either alone after its word as well. An empty one is none.
pub(crate) fn power_plan_said(
    plan: Option<&str>,
    mode: Option<&str>,
    names: (&str, &str),
) -> String {
    let plan = plan.map(str::trim).filter(|plan| !plan.is_empty());
    let mode = mode.map(str::trim).filter(|mode| !mode.is_empty());
    if let (Some(plan), Some(mode)) = (plan, mode)
        && plan.to_lowercase() == mode.to_lowercase()
    {
        return plan.to_owned();
    }
    [(names.0, plan), (names.1, mode)]
        .into_iter()
        .filter_map(|(name, part)| part.map(|part| format!("{name}: {part}")))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A device's group in the sensor picker, with its identifier where its
/// name is only a class word (`device_group`, alike in both catalogues).
pub(crate) fn device_group(title: &str, detail: Option<&str>) -> String {
    detail.map_or_else(|| title.to_owned(), |detail| format!("{title} ({detail})"))
}

/// A number written with no separators and as many places as it has -
/// 29, 28.5. The plot's captions and the
/// findings write their duties that way (`unreachable`, `warns_below_minimum`).
pub(crate) fn as_written(value: f64) -> String {
    format!("{value}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `field_word`, `field_number`, `field_quoted` and `field_name` as the two
    /// catalogues read a line's fields.
    #[test]
    fn a_line_s_fields_are_read_as_the_service_writes_them() {
        let fields =
            Some(r#"plan="Ultimative Leistung" mode="max_performance" n=3 user="PC\\ada""#);
        assert_eq!(field_word(fields, "mode"), Some("max_performance"));
        assert_eq!(field_word(fields, "plan"), Some("\"Ultimative"));
        assert_eq!(field_word(fields, "none"), None);
        assert_eq!(field_word(None, "mode"), None);
        assert_eq!(field_number(fields, "n"), Some(3.0));
        assert_eq!(field_number(fields, "mode"), None);
        assert_eq!(field_number(Some("controls=none"), "controls"), None);
        assert_eq!(
            field_quoted(fields, "plan").as_deref(),
            Some("Ultimative Leistung")
        );
        assert_eq!(
            field_quoted(fields, "mode").as_deref(),
            Some("max_performance")
        );
        assert_eq!(field_name(fields, "user").as_deref(), Some(r"PC\ada"));
        assert_eq!(field_name(Some(r#"user="PC\\Ada Lovelace""#), "user"), None);
        assert_eq!(lasted_for(16), "16 s");
        assert_eq!(lasted_for(125), "2 min 05 s");
    }

    /// Which output is a device's: a USB device's and a graphics card's
    /// count, as the command line counts them.
    #[test]
    fn a_usb_device_s_output_and_a_card_s_cooler_are_a_device_s() {
        assert!(of_a_device(Some("hid/kraken-x/0/control/0")));
        assert!(of_a_device(Some("gpu/nvidia/0/cooler/0")));
        assert!(!of_a_device(Some("lpc/nct6798d/control/1")));
        assert!(!of_a_device(Some("mock/fan/0")));
        assert!(!of_a_device(None));
    }

    #[test]
    fn a_rail_is_written_in_the_window_s_language() {
        let german = Locale::default();
        assert_eq!(rail_name(&german, "+3.3V").as_deref(), Some("+3,3 V"));
        assert_eq!(rail_name(&german, "+12V").as_deref(), Some("+12 V"));
        assert_eq!(rail_name(&german, "+1.80V").as_deref(), Some("+1,80 V"));
        assert_eq!(rail_name(&german, "-5V").as_deref(), Some("-5 V"));
        assert_eq!(rail_name(&german, "Vcore"), None);
        assert_eq!(rail_name(&german, "AVCC"), None);
    }

    #[test]
    fn readings_are_written_for_their_kind() {
        let german = Locale::default();
        assert_eq!(reading(&german, None, "temperature"), "–");
        assert_eq!(reading(&german, Some(47.25), "temperature"), "47,3");
        assert_eq!(reading(&german, Some(1234.4), "speed"), "1.234");
        assert_eq!(reading(&german, Some(0.85), "voltage"), "0,850");
        assert_eq!(reading(&german, Some(842.0), "count"), "842");
        assert_eq!(reading(&german, Some(-53.4), "signal"), "−53");
        assert_eq!(reading(&german, Some(7200.0), "duration"), "2");
        assert_eq!(unit(&german, "duration", Some(7200.0)), "h");
        // A trickle in bytes, a rate to a tenth of a MiB, memory in GiB.
        assert_eq!(reading(&german, Some(512.0), "throughput"), "512");
        assert_eq!(unit(&german, "throughput", Some(512.0)), "B/s");
        assert_eq!(reading(&german, Some(14.0 * KIB), "throughput"), "14");
        assert_eq!(reading(&german, Some(2.4 * MIB), "throughput"), "2,4");
        assert_eq!(reading(&german, Some(2.4 * MIB), "data"), "2");
        assert_eq!(reading(&german, Some(12.0 * GIB), "data"), "12,0");
        assert_eq!(unit(&german, "data", None), "", "no unit beside a dash");
    }

    #[test]
    fn numbers_without_words_are_written_as_the_window_writes_them() {
        let german = Locale::default();
        assert_eq!(sampling_rate(&german, 1000), "1 Hz");
        assert_eq!(sampling_rate(&german, 300), "3,33 Hz");
        assert_eq!(sampling_rate(&german, 2000), "0,5 Hz");
        assert_eq!(whole_load(&german, 41.6), "42 %");
        assert_eq!(duration(3 * 3600 + 12 * 60 + 5), "3 h 12 min");
        assert_eq!(duration(4 * 60 + 5), "4 min 5 s");
        assert_eq!(duration(7), "7 s");
        assert_eq!(outage_lasted(59), "59 s");
        assert_eq!(outage_lasted(60), "1 min");
        assert_eq!(outage_lasted(3725), "1 h 2 min");
    }
}
