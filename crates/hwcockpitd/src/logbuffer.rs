// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The last lines the service said, kept for the window (ADR-0034).
//!
//! A second `tracing` layer beside the one that feeds the Windows
//! application log: it holds the newest lines in memory, structured - time,
//! level, target, message, the code where a line carries one, and the rest
//! of the fields as text.
//!
//! # Why not the file
//!
//! The window could read the log file, and then it would have to take apart
//! a text format nobody promised as an interface - and it would stand empty
//! on a machine whose data directory could not be secured, where there is
//! no file at all. The buffer is what the service itself saw, whatever
//! became of it afterwards.
//!
//! # What it costs
//!
//! [`KEPT`] lines and no more. The oldest falls out when the newest arrives,
//! so a service that runs for a month holds no more than one that started a
//! minute ago. What is older than the buffer is in the file; the window
//! offers the way to the folder rather than reading it.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use hwcockpit_config::LogLevel;
use hwcockpit_ipc::LogEntry;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;

/// How many lines are kept.
///
/// An enumeration alone says a line per sensor, so a few hundred is one
/// start of the service and a little around it. A thousand covers that
/// twice over and costs a few hundred kilobytes at the worst.
const KEPT: usize = 1000;

/// How many lines one request may ask for, whatever it asks for.
const MOST: usize = 500;

/// The lines, newest last.
///
/// Cloning it is cheap: it is a handle to the one buffer. The layer holds
/// one, the protocol another.
#[derive(Debug, Clone)]
pub(crate) struct Buffer {
    /// The lines themselves.
    lines: Arc<Mutex<VecDeque<LogEntry>>>,
    /// How deep it keeps, as a rank.
    ///
    /// Usually the setting the file follows, put here by `logging::init` and
    /// `logging::Logging::put_in_force` - but not always, and the difference
    /// has bitten twice. The second time, the default setting never reached it,
    /// and it kept `info` beside a file at `warn`. The first: with
    /// `HWCOCKPIT_LOG` set, `Logging::level` stays `None`, `put_in_force`
    /// returns at its first line, `keep_from` is never called, and this stays
    /// at the [`Default`] below. So an overridden service keeps *more* than it
    /// was configured to. Saying "the same setting as the file" was wrong in
    /// exactly that case, which is why it no longer says it.
    ///
    /// A line with a `code` is kept whatever this says (ADR-0057); see
    /// `on_event`.
    ///
    /// Its own number rather than a filter layer: a filter would have to
    /// name the type of every layer below it, and what it would buy - lines
    /// never built at all - is a comparison per line either way.
    least: Arc<AtomicU8>,
}

impl Default for Buffer {
    fn default() -> Self {
        Self {
            lines: Arc::new(Mutex::new(VecDeque::new())),
            least: Arc::new(AtomicU8::new(rank("info"))),
        }
    }
}

impl Buffer {
    /// Keeps from this level down, as the configuration asks.
    pub(crate) fn keep_from(&self, level: LogLevel) {
        self.least.store(rank(level.directive()), Ordering::Relaxed);
    }
    /// The newest lines at or above `least`, oldest first.
    ///
    /// Asking for more than [`MOST`] gets [`MOST`]: a window that wants the
    /// whole month is asking for the file, not for this.
    ///
    /// Audit lines are left out unless `audit` says to include them: they carry
    /// other people's account names, and `log.tail` needs only `read`. The
    /// target is [`crate::ipc::AUDIT`], spelled there and not again here - two
    /// spellings would be a filter that quietly stops filtering.
    pub(crate) fn tail(&self, least: Level, limit: usize, audit: bool) -> Vec<LogEntry> {
        let held = self.lock();
        let wanted = limit.min(MOST);
        let mut taken: Vec<LogEntry> = held
            .iter()
            .rev()
            .filter(|entry| rank(&entry.level) <= rank_of(least))
            .filter(|entry| audit || entry.target != crate::ipc::AUDIT)
            .take(wanted)
            .cloned()
            .collect();
        taken.reverse();
        taken
    }

    /// Takes one line in, as a test would have the service say it.
    ///
    /// The layer below builds the same entry out of a `tracing` event; this
    /// is the short way in for the tests of the protocol, which have no
    /// subscriber to say anything through.
    #[cfg(test)]
    pub(crate) fn remember(&self, level: Level, target: &str, message: &str, code: Option<&str>) {
        self.push(LogEntry {
            at: now(),
            level: name_of(level).to_owned(),
            target: target.to_owned(),
            message: message.to_owned(),
            code: code.map(str::to_owned),
            fields: String::new(),
        });
    }

    /// Takes one line in.
    fn push(&self, entry: LogEntry) {
        let mut held = self.lock();
        if held.len() >= KEPT {
            held.pop_front();
        }
        held.push_back(entry);
    }

    /// The buffer, whatever a previous panic did to the lock.
    ///
    /// A poisoned lock means a thread panicked while holding it. What is
    /// behind it is a queue of plain values, and refusing to keep a log
    /// because of a panic somewhere else would lose exactly the lines that
    /// explain the panic (rule 5).
    fn lock(&self) -> MutexGuard<'_, VecDeque<LogEntry>> {
        self.lines.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<S: Subscriber> Layer<S> for Buffer {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        // Before the fields are read at all: a line nobody keeps costs one
        // comparison this way, and a formatting run the other way.
        //
        // A line that carries a `code` is kept whatever the level says
        // (ADR-0057). Those codes are the short, fixed list ADR-0030 declares
        // as what has to be reported, and what has to be reported may not hang
        // on a preference about how talkative the log file is: two of the
        // eleven are `info` - `emergency_off` and `controls_resumed` - and the
        // shipped default keeps from `warn`, so on an untouched service the end
        // of an emergency never reached the window at all. The page then showed
        // every emergency as still running, for as long as the buffer held it.
        //
        // Asked of the metadata and not of the recorded fields: the field names
        // belong to the callsite, so this is the same one comparison as above
        // and not a reason to build the line first.
        //
        // The read side needs nothing: `tail` filters by level as well, but
        // the events tab asks from `info` down and no code sits below it. The
        // log tab asks for what somebody chose, and there that filter is
        // exactly right.
        if rank_of(*event.metadata().level()) > self.least.load(Ordering::Relaxed)
            && event.metadata().fields().field("code").is_none()
        {
            return;
        }
        let mut said = Said::default();
        event.record(&mut said);
        self.push(LogEntry {
            at: now(),
            level: name_of(*event.metadata().level()).to_owned(),
            target: event.metadata().target().to_owned(),
            message: capped(said.message),
            code: (!said.code.is_empty()).then_some(capped(said.code)),
            fields: said.fields.join(" "),
        });
    }
}

/// What a line said: its message, its code, and the fields around them.
#[derive(Default)]
struct Said {
    message: String,
    code: String,
    fields: Vec<String>,
}

impl Visit for Said {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "code" {
            value.clone_into(&mut self.code);
            return;
        }
        self.record_debug(field, &value);
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        match field.name() {
            "message" => format!("{value:?}")
                .trim_matches('"')
                .clone_into(&mut self.message),
            "code" => self.code = format!("{value:?}"),
            name => self.fields.push(capped(format!("{name}={value:?}"))),
        }
    }
}

/// Longest a message, a code or one field may be in the buffer, in bytes.
///
/// A line of this service is a few hundred bytes; what goes past this came from
/// somewhere else - a request, a file, a device - and a thousand lines of it
/// would be the service's memory. The file keeps the whole line.
const FIELD_LIMIT: usize = 1024;

/// The text, cut at [`FIELD_LIMIT`] on a character boundary, with a mark
/// that it was cut.
fn capped(mut text: String) -> String {
    if text.len() > FIELD_LIMIT {
        let mut end = FIELD_LIMIT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push('…');
    }
    text
}

/// The name a level travels under, which is what the interface filters by.
fn name_of(level: Level) -> &'static str {
    match level {
        Level::ERROR => "error",
        Level::WARN => "warn",
        Level::INFO => "info",
        Level::DEBUG => "debug",
        Level::TRACE => "trace",
    }
}

/// How severe a level is: the lower the number, the worse.
fn rank(name: &str) -> u8 {
    match name {
        "error" => 0,
        "warn" => 1,
        "info" => 2,
        "debug" => 3,
        _ => 4,
    }
}

/// The same for a level that is still one.
fn rank_of(level: Level) -> u8 {
    rank(name_of(level))
}

/// The level a name asks for, or `None` for a word that is no level.
///
/// The interface sends the same words this file writes, so anything else is
/// a mistake worth answering with the default rather than with silence.
pub(crate) fn level_named(name: &str) -> Option<Level> {
    match name {
        "error" => Some(Level::ERROR),
        "warn" => Some(Level::WARN),
        "info" => Some(Level::INFO),
        "debug" => Some(Level::DEBUG),
        "trace" => Some(Level::TRACE),
        _ => None,
    }
}

/// Now, in milliseconds since the Unix epoch - the same clock a frame is
/// stamped with, so that a line and a reading can be held against each
/// other.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(level: &str, message: &str) -> LogEntry {
        LogEntry {
            at: 1,
            level: level.to_owned(),
            target: "hwcockpitd".to_owned(),
            message: message.to_owned(),
            code: None,
            fields: String::new(),
        }
    }

    /// A line with a code survives a level that would have dropped it.
    ///
    /// The one test that goes through the layer instead of pushing an entry:
    /// what changed is the decision in `on_event`, and pushing would walk
    /// straight past it. Written with the shipped default in force - `warn` -
    /// and with the code that the default used to swallow.
    #[test]
    fn a_coded_event_is_kept_under_a_level_that_would_drop_it() {
        use tracing_subscriber::Registry;
        use tracing_subscriber::layer::SubscriberExt;

        let buffer = Buffer::default();
        buffer.keep_from(LogLevel::Warn);

        tracing::subscriber::with_default(Registry::default().with(buffer.clone()), || {
            tracing::info!("an ordinary line nobody asked to keep");
            tracing::info!(code = "emergency_off", "the emergency rule let go");
        });

        let kept = buffer.tail(Level::INFO, 100, true);
        assert_eq!(kept.len(), 1, "only the coded one: {kept:?}");
        assert_eq!(kept[0].code.as_deref(), Some("emergency_off"));
        assert_eq!(
            kept[0].level, "info",
            "kept at its own level, not raised to the one that let it in"
        );
    }

    /// A field from somewhere else may be any length; what the buffer keeps of
    /// it is not. Cut on a character, not in the middle of one.
    #[test]
    fn a_long_field_is_cut_and_says_so() {
        use tracing_subscriber::Registry;
        use tracing_subscriber::layer::SubscriberExt;

        let buffer = Buffer::default();
        buffer.keep_from(LogLevel::Warn);
        let long = "ä".repeat(FIELD_LIMIT);

        tracing::subscriber::with_default(Registry::default().with(buffer.clone()), || {
            tracing::warn!(name = long.as_str(), "{long}");
        });

        let kept = buffer.tail(Level::INFO, 1, true);
        assert_eq!(kept.len(), 1);
        assert!(kept[0].message.len() <= FIELD_LIMIT + '…'.len_utf8());
        assert!(kept[0].message.ends_with('…'));
        assert!(kept[0].fields.len() <= FIELD_LIMIT + '…'.len_utf8());
        assert!(kept[0].fields.starts_with("name=\"ää"));
    }

    #[test]
    fn the_newest_lines_come_back_oldest_first() {
        let buffer = Buffer::default();
        for index in 0..5 {
            buffer.push(entry("info", &format!("line {index}")));
        }

        let tail = buffer.tail(Level::INFO, 3, true);

        assert_eq!(tail.len(), 3);
        assert_eq!(tail[0].message, "line 2", "the oldest of the three");
        assert_eq!(tail[2].message, "line 4", "and the newest last");
    }

    #[test]
    fn a_level_lets_through_everything_worse_than_itself() {
        let buffer = Buffer::default();
        buffer.push(entry("debug", "a detail"));
        buffer.push(entry("info", "a fact"));
        buffer.push(entry("warn", "a warning"));
        buffer.push(entry("error", "a failure"));

        let warnings = buffer.tail(Level::WARN, 100, true);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert_eq!(warnings[0].message, "a warning");
        assert_eq!(warnings[1].message, "a failure");

        assert_eq!(buffer.tail(Level::ERROR, 100, true).len(), 1);
        assert_eq!(buffer.tail(Level::DEBUG, 100, true).len(), 4);
    }

    #[test]
    fn the_oldest_falls_out_when_the_buffer_is_full() {
        let buffer = Buffer::default();
        for index in 0..(KEPT + 10) {
            buffer.push(entry("info", &format!("line {index}")));
        }

        let tail = buffer.tail(Level::TRACE, MOST, true);
        assert_eq!(buffer.lock().len(), KEPT, "it does not grow past its size");
        assert_eq!(tail.len(), MOST, "and one request cannot have it all");
        assert_eq!(
            tail.last().expect("the newest").message,
            format!("line {}", KEPT + 9)
        );
    }

    #[test]
    fn asking_for_more_than_is_allowed_gets_what_is_allowed() {
        let buffer = Buffer::default();
        for index in 0..(MOST + 50) {
            buffer.push(entry("info", &format!("line {index}")));
        }
        assert_eq!(buffer.tail(Level::TRACE, usize::MAX, true).len(), MOST);
    }

    #[test]
    fn a_level_this_build_does_not_know_is_no_level() {
        assert_eq!(level_named("warn"), Some(Level::WARN));
        assert_eq!(
            level_named("WARN"),
            None,
            "the names are the ones the service writes"
        );
        assert_eq!(level_named("loud"), None);
    }
}
