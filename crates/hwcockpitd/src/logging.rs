// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The service's log (ADR-0017, which asks it to follow the rules of the
//! interface's log).
//!
//! - **To a file** in the secured `logs` folder, one a day, the last seven
//!   kept. Two ways in, by level (ADR-0235):
//!   - warnings, errors - the panic report among them - and the audit are
//!     written as they are said, on the thread that says them: what a service
//!     says just before it stops or falls over is what is most worth reading,
//!     and it is on disk before any `process::exit`;
//!   - `info`, `debug` and `trace` go through a bounded queue to a thread of
//!     their own ([`QUEUE_LINES`]), so that a disk that stalls holds neither
//!     the control loop's passes nor the callbacks with the shortest
//!     deadlines. A line that finds the queue full is dropped rather than
//!     waited for, and counted; the first line that gets in again is preceded
//!     by a warning with the number and since when, where the gap is. The
//!     clean stop waits for the queue for [`DRAIN_DEADLINE`] at most
//!     ([`Logging::drain`]); a stop after a panic or a stall does not wait.
//!
//!   Both ways go into the same file through the same day's limit. A line
//!   written at once can stand before a queued one said a moment earlier:
//!   the file is in order by the time each line carries, not always by
//!   position.
//! - **To the console** for every run that has one, at `info` - what a person
//!   watching a console run wants to see.
//!
//! How much the file receives is a setting (`general.log_level`), taken over
//! while the service runs: somebody chasing a fault turns it up and down
//! again without a restart that might make the fault go away. The audit of
//! every write request is written at every level (`security-model.md`,
//! 3.3). The variable `HWCOCKPIT_LOG` still has the last word - whoever sets
//! it on the service is after something specific - and `system.info` says so,
//! rather than the setting quietly doing nothing.
//!
//! Without a secured folder there is no file, and the reason is the first
//! thing written wherever there is somewhere to write.
//!
//! A day's file takes `logsize::DAY_LIMIT` of detail and after that only
//! warnings, errors and the audit, so that a level turned up and forgotten
//! cannot fill a disk (ADR-0030).
//!
//! # What each level adds
//!
//! - `warn` - what went wrong and was survived, and the audit.
//! - `info` - what the service does: plans taken on, a duty that changed and
//!   why, controls handed back, clients coming and going.
//! - `debug` - the whole picture, every cycle: one line with every reading
//!   and every duty and how long the pass took, a line for every write to a
//!   control, every request that is not already in the audit, every step of a
//!   calibration. For finding a fault; a busy machine writes a few lines a
//!   second.
//!
//! The lines below are written out only when a line of their level is
//! wanted: `tracing` asks a value to format itself when the line is kept, so
//! a cycle at `warn` costs nothing for the readings it does not print.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fmt;
use std::hash::Hash;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use hwcockpit_config::LogLevel;
use hwcockpit_engine::Readings;
use hwcockpit_engine::backend::Inventory;
use hwcockpit_engine::model::SensorStatus;
use hwcockpit_engine::regulation::Decision;
use hwcockpit_platform::logsize::Cap;
use tracing::level_filters::LevelFilter;
use tracing::{info, warn};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::{EnvFilter, Registry, reload};

use crate::eventlog::Events;
use crate::ipc::AUDIT;
use crate::logbuffer;
use crate::settings::Settings;

/// The variable that sets what is logged, shared with the interface.
const LEVEL_VARIABLE: &str = "HWCOCKPIT_LOG";

/// How many daily files are kept (ADR-0017).
const FILES_KEPT: usize = 7;

/// The log once it is set up: where the file is, and the way to change how
/// much goes into it.
///
/// Cloning it is cheap, and every clone changes the same file's level.
#[derive(Debug, Clone, Default)]
pub(crate) struct Logging {
    /// The file's filter, when there is a file and the setting decides it.
    level: Option<reload::Handle<EnvFilter, Registry>>,
    /// The last lines, for `log.tail` (ADR-0034).
    ///
    /// It follows the setting the file follows, and for the same reason:
    /// somebody who turns the level up to chase a fault wants the detail in
    /// both places, and a viewer that showed less than the file would send them
    /// to the file for nothing. Its own level rather than a filter layer,
    /// because a filter there would have to name the type of everything below
    /// it.
    ///
    /// **Two exceptions, both deliberate.** With `HWCOCKPIT_LOG` set, [`level`]
    /// is `None`, [`Self::put_in_force`] returns at its first line, and this
    /// buffer is never told anything - it stays at its own default of `info`
    /// and therefore keeps more than the variable asks for. And a line carrying
    /// a `code` is kept whatever the level says, because the codes of
    /// ADR-0030 are what has to be reported (ADR-0057).
    ///
    /// Without the variable, [`init`] starts it at the setting's default and
    /// every [`Self::put_in_force`] sets it, the same level or not - until
    /// 2026-10-03 the default case was a third, undocumented exception.
    ///
    /// [`level`]: Self::level
    kept: logbuffer::Buffer,
    /// The folder the file is written to, when there is one.
    directory: Option<PathBuf>,
    /// Whether `HWCOCKPIT_LOG` decides instead of the setting.
    overridden: bool,
    /// Whether the few events of `eventlog.rs` also go to the Windows
    /// application log (ADR-0031). Off until the configuration says so.
    events: Option<Arc<AtomicBool>>,
    /// The level in force. Held while a change is made, so that two changes
    /// in quick succession end with the later one.
    applied: Arc<Mutex<LogLevel>>,
    /// Whether a `debug` line would end up anywhere: the setting, or what
    /// `HWCOCKPIT_LOG` asks for. Read through [`debug_wanted`].
    detail: Arc<AtomicBool>,
    /// The queue the file's `info`, `debug` and `trace` lines wait in, when
    /// there is a file and its writer thread started (ADR-0235).
    queue: Option<Arc<Queue>>,
}

/// The `detail` of the log [`init`] set up, for [`debug_wanted`].
///
/// Process-wide, like the subscriber it describes. A `Logging` a test builds
/// for itself is never put here, so a test that turns its own level up does
/// not turn up anybody else's.
static IN_FORCE: OnceLock<Arc<AtomicBool>> = OnceLock::new();

/// Whether anybody would see a `debug` line.
///
/// For work that exists only to be logged at `debug` - the mainboard backend
/// reads every fan output's registers each cycle to say which changed. Not
/// `tracing::enabled!(Level::DEBUG)`: beside the file's and the console's
/// filters this log has two layers without one, the application log and the
/// buffer for `log.tail`, and a layer without a filter makes every level
/// enabled. That answer was `true` at every setting, so the registers were
/// read on every cycle under the bus lock even at `warn` (measured against
/// `tracing-subscriber` 0.3.23).
pub(crate) fn debug_wanted() -> bool {
    IN_FORCE
        .get()
        .is_some_and(|detail| detail.load(Ordering::Relaxed))
}

/// Whether a filter lets `debug` through. A filter that cannot say is taken
/// to: what it costs is a few register reads, and what it saves is a
/// developer wondering why the lines asked for are missing.
fn lets_debug_through(filter: &EnvFilter) -> bool {
    filter
        .max_level_hint()
        .is_none_or(|most| most >= LevelFilter::DEBUG)
}

impl Logging {
    /// Puts the stored level in force, if it differs from the one that is.
    ///
    /// Called when the service has read its configuration, and after every
    /// change a client stores.
    pub(crate) fn follow(&self, settings: &Settings) {
        self.put_in_force(|| settings.current().general.log_level.unwrap_or_default());
        self.report_events(settings.current().general.event_log);
    }

    /// Puts the setting for the Windows application log in force.
    ///
    /// Written down when it changes, at every level and in the audit: a
    /// system-wide log that suddenly has entries in it - or suddenly none -
    /// should say who asked for that and when.
    fn report_events(&self, wanted: bool) {
        let Some(flag) = &self.events else {
            return;
        };
        if flag.swap(wanted, Ordering::Release) != wanted {
            info!(target: AUDIT, event_log = wanted, "the application log setting changed");
        }
    }

    /// Waits for the lines of detail still queued for the file, for
    /// [`DRAIN_DEADLINE`] at most (ADR-0235).
    ///
    /// For an orderly end - the clean stop, a stop on an error, the end of a
    /// console run or of a run that does one thing - and only there: a stop
    /// after a panic or a stall does not wait, because the disk may be why it
    /// stops, and the lines that explain it were written as they were said.
    /// What is still queued after the deadline is lost. The deadline lies
    /// well inside the stop's wait hint of five seconds
    /// (`hwcockpit_platform::service`).
    pub(crate) fn drain(&self) {
        if let Some(queue) = &self.queue {
            queue.drain(DRAIN_DEADLINE);
        }
    }

    /// The last lines the service said, for `log.tail` (ADR-0034).
    pub(crate) fn kept(&self) -> logbuffer::Buffer {
        self.kept.clone()
    }

    /// What `system.info` says about the log.
    pub(crate) fn about(&self) -> hwcockpit_ipc::LoggingInfo {
        hwcockpit_ipc::LoggingInfo {
            directory: self
                .directory
                .as_ref()
                .map(|directory| directory.display().to_string()),
            overridden: self.overridden,
        }
    }

    /// Puts a level in force. It is read while the lock is held: whichever
    /// thread gets here last reads the latest configuration, whatever order
    /// the changes themselves were stored in.
    fn put_in_force(&self, wanted: impl FnOnce() -> LogLevel) {
        let Some(handle) = &self.level else {
            return;
        };
        let mut applied = self.applied.lock().unwrap_or_else(PoisonError::into_inner);
        let wanted = wanted();
        // The buffer first, so that the line that says the level changed
        // is already kept at the new one - and before the comparison, because
        // the buffer has a default of its own and the file's level did not
        // move it. With the setting at its default, `applied` and `wanted` were
        // both `warn`, this returned before the buffer heard of it, and the
        // buffer went on keeping `info`.
        self.kept.keep_from(wanted);
        if *applied == wanted {
            return;
        }
        match handle.reload(EnvFilter::new(file_directives(wanted))) {
            Ok(()) => {
                *applied = wanted;
                // Relaxed: it guards extra reads, and publishes nothing a
                // reader would have to see together with it.
                self.detail
                    .store(wanted == LogLevel::Debug, Ordering::Relaxed);
                // With the audit, so that it is in the file at every level -
                // including the one that says why the file suddenly grew.
                info!(target: AUDIT, level = wanted.directive(), "log level changed");
            }
            Err(problem) => warn!(problem = %problem, "the log level could not be changed"),
        }
    }
}

/// Sets up logging. Called once, before anything else is said.
///
/// `directory` is the folder of the log, `audit` that of the audit
/// (ADR-0084): the lines of target [`AUDIT`] go into a file of their own,
/// which only SYSTEM and the administrators may read, and not into the log,
/// which every user may. Without a safe audit folder they are not written to
/// disk at all - into the log they would be read by whoever the window keeps
/// them from.
pub(crate) fn init((directory, audit): (Option<&Path>, Option<&Path>), console: bool) -> Logging {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    use tracing_subscriber::{Layer, fmt};

    let (audit, unaudited) = match audit.map(audit_file) {
        Some(Ok(appender)) => (Some(audit_layer(appender)), None),
        Some(Err(problem)) => (None, Some(problem)),
        None => (None, Some("no safe folder for it".to_owned())),
    };
    let (file, trouble) = match directory.map(|directory| (directory, log_file(directory))) {
        Some((directory, Ok(appender))) => (Some((directory, appender)), None),
        Some((_, Err(problem))) => (None, Some(problem)),
        None => (None, None),
    };

    let mut logging = Logging::default();
    // The variable decides for the console as well as the file, so it decides
    // here whether there is a file or not. Without it the setting does, and
    // its default (`warn`) wants no detail.
    let variable_decides = match EnvFilter::try_from_env(LEVEL_VARIABLE) {
        Ok(chosen) => {
            logging
                .detail
                .store(lets_debug_through(&chosen), Ordering::Relaxed);
            true
        }
        Err(_) => false,
    };
    // `init` runs once per process; a second call would describe a log that
    // was never installed (`try_init` below refuses it), so the first stays.
    let _ = IN_FORCE.set(Arc::clone(&logging.detail));
    let file = file.map(|(directory, appender)| {
        logging.directory = Some(directory.to_path_buf());
        let filter = if let Ok(chosen) = EnvFilter::try_from_env(LEVEL_VARIABLE) {
            logging.overridden = true;
            // Whatever the variable asks for, the audit stays out of the log
            // (ADR-0084).
            match format!("{AUDIT}=off").parse() {
                Ok(off) => chosen.add_directive(off),
                Err(_) => chosen,
            }
        } else {
            EnvFilter::new(file_directives(LogLevel::default()))
        };
        let (filter, handle) = reload::Layer::new(filter);
        if !logging.overridden {
            logging.level = Some(handle);
        }
        let file = Arc::new(DayFile::new(appender, Cap::new()));
        // Without its thread the detail is written as it is said, as every
        // line was before ADR-0235: slower on a stalling disk, but complete.
        let queue = Queue::started(&file, QUEUE_LINES);
        logging.queue.clone_from(&queue);
        fmt::layer()
            .with_writer(Capped { file, queue })
            .with_ansi(false)
            .with_target(false)
            .with_filter(filter)
    });
    let console = console.then(|| {
        let filter =
            EnvFilter::try_from_env(LEVEL_VARIABLE).unwrap_or_else(|_| EnvFilter::new("info"));
        // Colours only where the console shows them: the classic console
        // window printed the codes as text (`hwcockpit_platform::console`).
        fmt::layer()
            .with_target(false)
            .with_ansi(hwcockpit_platform::console::colours())
            .with_filter(filter)
    });
    // From the first line on, the buffer keeps what the file keeps: the
    // setting's default until the configuration has been read and
    // `put_in_force` says otherwise. With the variable set it keeps its own
    // default, as the field's documentation says.
    if !variable_decides {
        logging.kept.keep_from(LogLevel::default());
    }
    // The few events an administrator has to know, for the Windows
    // application log - silent until the configuration switches it on
    // (ADR-0030, ADR-0031).
    let (events, switched_on, unopened) = Events::open(crate::SERVICE_NAME);
    logging.events = Some(switched_on);
    // The last lines, for the window to ask about (ADR-0034). It keeps what
    // the file keeps; `put_in_force` moves both together.
    let kept = logging.kept.clone();
    let _ = tracing_subscriber::registry()
        .with(file)
        .with(audit)
        .with(console)
        .with(events)
        .with(kept)
        .try_init();

    if let Some(problem) = trouble {
        warn!(problem = problem.as_str(), "no log file");
    }
    // Only where there is a log to say it in: a run without either - the
    // hardware report, an unelevated console - has nothing to audit.
    if let (Some(problem), Some(_)) = (unaudited, directory) {
        warn!(
            problem = problem.as_str(),
            "no audit file - who changed what is not written to disk"
        );
    }
    if let Some(problem) = unopened {
        warn!(
            problem = problem.as_str(),
            "the Windows application log cannot be written to"
        );
    }
    logging
}

/// A log to a file in `directory`, set up the way [`init`] sets up the
/// service's - at the default level, the setting deciding - and the
/// subscriber a test installs for it.
#[cfg(test)]
pub(crate) fn to_file(
    directory: &Path,
) -> (Logging, impl tracing::Subscriber + Send + Sync + 'static) {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::{Layer, fmt};

    let appender = log_file(directory).unwrap_or_else(|problem| panic!("a log file: {problem}"));
    let (filter, handle) = reload::Layer::new(EnvFilter::new(file_directives(LogLevel::default())));
    let file = Arc::new(DayFile::new(appender, Cap::new()));
    let queue = Queue::started(&file, QUEUE_LINES);
    let logging = Logging {
        level: Some(handle),
        directory: Some(directory.to_path_buf()),
        queue: queue.clone(),
        ..Logging::default()
    };
    let subscriber = tracing_subscriber::registry().with(
        fmt::layer()
            .with_writer(Capped { file, queue })
            .with_ansi(false)
            .with_filter(filter),
    );
    (logging, subscriber)
}

/// How many lines of detail wait for the file at most (ADR-0235).
///
/// At `debug` the loop says a few lines a second, so this holds minutes of a
/// disk that does not answer; the longest line, every reading of a large
/// machine, is a few kilobytes, so a full queue stays a few megabytes.
const QUEUE_LINES: usize = 1024;

/// How long an orderly end waits for the queue (ADR-0235): long enough for a
/// disk that answers to take what is left, short beside the stop's wait hint
/// of five seconds.
const DRAIN_DEADLINE: Duration = Duration::from_millis(500);

/// One day's file and its limit, shared by the threads that write into it -
/// whoever says a warning, and the writer thread of the queue.
struct DayFile {
    appender: tracing_appender::rolling::RollingFileAppender,
    cap: Cap,
}

impl DayFile {
    fn new(appender: tracing_appender::rolling::RollingFileAppender, cap: Cap) -> Self {
        Self { appender, cap }
    }

    /// The file, counting what goes in.
    fn counted(&self) -> Counted<'_> {
        Counted {
            inner: self.appender.make_writer(),
            cap: &self.cap,
        }
    }
}

/// The file, with the size limit of a day (ADR-0030), and the way each
/// line takes into it (ADR-0235).
///
/// The judgement is here rather than in a filter because only the writer
/// knows how many bytes actually went in, and only the event's metadata says
/// whether a line is one to keep whatever the size - and whether it is one to
/// write at once.
struct Capped {
    file: Arc<DayFile>,
    /// Where `info`, `debug` and `trace` go; without it they are written at
    /// once like the rest. The audit's file has none: the audit is written as
    /// it is said.
    queue: Option<Arc<Queue>>,
}

impl<'a> MakeWriter<'a> for Capped {
    type Writer = Line<'a>;

    fn make_writer(&'a self) -> Self::Writer {
        Line::Keep(self.file.counted())
    }

    fn make_writer_for(&'a self, meta: &tracing::Metadata<'_>) -> Self::Writer {
        // Warnings, errors and the audit go in whatever the size: they are
        // what the file is for. The rest stops once the day is full.
        // Past the second limit nothing goes in, not even those (ADR-0202).
        let keep = *meta.level() <= tracing::Level::WARN || meta.target() == AUDIT;
        let now = SystemTime::now();
        if self.file.cap.closed(now) || (!keep && self.file.cap.full(now)) {
            return Line::Skip;
        }
        // The same lines are the ones written at once (ADR-0235): they explain
        // a stop, and have to be on disk before it.
        match &self.queue {
            Some(queue) if !keep => Line::Queue(Queuing {
                queue,
                line: Vec::new(),
            }),
            _ => self.make_writer(),
        }
    }
}

/// Where a line goes: into the file, into the queue for it, or nowhere.
enum Line<'a> {
    Keep(Counted<'a>),
    Queue(Queuing<'a>),
    Skip,
}

impl std::io::Write for Line<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Keep(file) => file.write(buf),
            Self::Queue(queuing) => {
                queuing.line.extend_from_slice(buf);
                Ok(buf.len())
            }
            // Taken and dropped: a line the day has no room for is not a
            // failure to write.
            Self::Skip => Ok(buf.len()),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Keep(file) => file.flush(),
            Self::Queue(_) | Self::Skip => Ok(()),
        }
    }
}

/// A line on its way into the queue, sent whole once it has been formatted.
///
/// Collected rather than sent with each `write`, so that a line is never
/// split between two of the queue's places.
struct Queuing<'a> {
    queue: &'a Queue,
    line: Vec<u8>,
}

impl Drop for Queuing<'_> {
    fn drop(&mut self) {
        if !self.line.is_empty() {
            self.queue.send(std::mem::take(&mut self.line));
        }
    }
}

/// The bounded queue between the threads that say `info`, `debug` and
/// `trace` and the thread that writes them (ADR-0235).
///
/// Nobody waits for it: a line that finds it full is dropped and counted,
/// and the count travels with the first line that gets in again, so the
/// writer says it right where the gap is.
#[derive(Debug)]
struct Queue {
    sender: SyncSender<Queued>,
    /// The lines dropped since the last that got in, when there are any.
    gap: Mutex<Option<Gap>>,
    /// Whether [`Self::gap`] holds anything, so that a line on the ordinary
    /// path does not take its lock.
    gap_open: AtomicBool,
    /// How many lines got into the queue.
    queued: AtomicU64,
    /// How far the writer thread has come.
    progress: Arc<Progress>,
}

/// A line in the queue, with the gap before it when there was one.
#[derive(Debug)]
struct Queued {
    line: Vec<u8>,
    gap: Option<Gap>,
}

/// Lines that found the queue full: how many, and when the first did.
#[derive(Debug)]
struct Gap {
    dropped: u64,
    since: String,
}

/// How many lines the writer thread has taken out of the queue, for
/// [`Queue::drain`] to wait on.
#[derive(Debug, Default)]
struct Progress {
    taken: Mutex<u64>,
    moved: Condvar,
}

impl Queue {
    /// A queue of `capacity` lines and its writer thread into `file`.
    ///
    /// `None` when the thread could not be started: the caller then writes
    /// every line at once.
    fn started(file: &Arc<DayFile>, capacity: usize) -> Option<Arc<Self>> {
        let (queue, receiver) = Self::new(capacity);
        Self::start_writer(Arc::clone(file), receiver, Arc::clone(&queue.progress))
            .ok()
            .map(|()| queue)
    }

    /// The queue without its thread yet.
    fn new(capacity: usize) -> (Arc<Self>, Receiver<Queued>) {
        let (sender, receiver) = std::sync::mpsc::sync_channel(capacity);
        let queue = Self {
            sender,
            gap: Mutex::new(None),
            gap_open: AtomicBool::new(false),
            queued: AtomicU64::new(0),
            progress: Arc::new(Progress::default()),
        };
        (Arc::new(queue), receiver)
    }

    /// Starts the thread that writes what arrives in `receiver` into `file`.
    ///
    /// It ends when every sender is gone - with the subscriber, which in the
    /// service is never; there the process ends around it.
    fn start_writer(
        file: Arc<DayFile>,
        receiver: Receiver<Queued>,
        progress: Arc<Progress>,
    ) -> std::io::Result<()> {
        std::thread::Builder::new()
            .name("log writer".to_owned())
            .spawn(move || {
                for queued in receiver {
                    write_queued(&file, &queued);
                    let mut taken = progress
                        .taken
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    *taken = taken.saturating_add(1);
                    progress.moved.notify_all();
                }
            })
            .map(drop)
    }

    /// Puts a line into the queue, or drops and counts it if the queue is
    /// full. Never waits for the writer.
    fn send(&self, line: Vec<u8>) {
        if !self.gap_open.load(Ordering::Acquire) {
            match self.sender.try_send(Queued { line, gap: None }) {
                Ok(()) => {
                    self.queued.fetch_add(1, Ordering::AcqRel);
                }
                Err(TrySendError::Full(_)) => {
                    let mut gap = self.gap.lock().unwrap_or_else(PoisonError::into_inner);
                    Self::count_dropped(&mut gap, None);
                    self.gap_open.store(true, Ordering::Release);
                }
                // The writer is gone: only once the subscriber is.
                Err(TrySendError::Disconnected(_)) => {}
            }
            return;
        }
        // Held across the attempt, so that the gap goes with exactly one line
        // or stays for the next.
        let mut gap = self.gap.lock().unwrap_or_else(PoisonError::into_inner);
        let before = gap.take();
        match self.sender.try_send(Queued { line, gap: before }) {
            Ok(()) => {
                self.queued.fetch_add(1, Ordering::AcqRel);
                self.gap_open.store(false, Ordering::Release);
            }
            Err(TrySendError::Full(refused)) => Self::count_dropped(&mut gap, refused.gap),
            Err(TrySendError::Disconnected(_)) => {}
        }
    }

    /// One more line dropped, into the gap `earlier` was before it.
    fn count_dropped(gap: &mut Option<Gap>, earlier: Option<Gap>) {
        let gap = gap.get_or_insert_with(|| {
            earlier.unwrap_or_else(|| Gap {
                dropped: 0,
                since: now_text(),
            })
        });
        gap.dropped = gap.dropped.saturating_add(1);
    }

    /// Waits until the writer has taken every line that was in the queue
    /// when this was called, for `within` at most. `true` if it did.
    fn drain(&self, within: Duration) -> bool {
        let wanted = self.queued.load(Ordering::Acquire);
        let taken = self
            .progress
            .taken
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (_taken, outcome) = self
            .progress
            .moved
            .wait_timeout_while(taken, within, |taken| *taken < wanted)
            .unwrap_or_else(PoisonError::into_inner);
        !outcome.timed_out()
    }
}

/// Writes a line from the queue, with the warning about the gap before it
/// when there was one (ADR-0235).
///
/// The day's limit is asked again here, because the day may have filled
/// while the line waited. The warning is a warning: it goes in whatever the
/// size, until the second limit.
fn write_queued(file: &DayFile, queued: &Queued) {
    use std::io::Write;

    let now = SystemTime::now();
    if file.cap.closed(now) {
        return;
    }
    if let Some(gap) = &queued.gap {
        let _ = file.counted().write_all(dropped_line(gap).as_bytes());
    }
    if !file.cap.full(SystemTime::now()) {
        let _ = file.counted().write_all(&queued.line);
    }
}

/// The warning that says a gap, in the shape of the lines around it.
fn dropped_line(gap: &Gap) -> String {
    format!(
        "{}  WARN lines of detail were dropped: the log file did not keep up dropped={} since={}\n",
        now_text(),
        gap.dropped,
        gap.since
    )
}

/// The time now, as the lines of the file carry it.
fn now_text() -> String {
    use tracing_subscriber::fmt::format::Writer;
    use tracing_subscriber::fmt::time::FormatTime;

    let mut text = String::new();
    let _ = tracing_subscriber::fmt::time::SystemTime.format_time(&mut Writer::new(&mut text));
    text
}

/// The file, counting what goes into it.
struct Counted<'a> {
    inner: tracing_appender::rolling::RollingWriter<'a>,
    cap: &'a Cap,
}

impl std::io::Write for Counted<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let written = self.inner.write(buf)?;
        if let Some(notice) = self.cap.wrote(
            u64::try_from(written).unwrap_or(u64::MAX),
            SystemTime::now(),
        ) {
            // Behind the line that filled it, so the gap that follows has a
            // reason right where it starts.
            let _ = self.inner.write_all(notice.as_bytes());
        }
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// What the file receives at a level: that level and worse - and never the
/// audit (target [`AUDIT`]), which has a file of its own that only SYSTEM and
/// the administrators may read (ADR-0084). It used to be written here,
/// in a folder every user may read, while `log.tail` kept the same lines from
/// a reader without the right to operate.
fn file_directives(level: LogLevel) -> String {
    format!("{},{AUDIT}=off", level.directive())
}

/// The audit's layer: every line of target [`AUDIT`] and nothing else.
///
/// Down to `debug`, because the request line that names who asked is a
/// `debug` line - written only while the log is at `debug` (`ipc::dispatch`),
/// so the audit does not fill with every read of every window.
fn audit_layer<S>(
    appender: tracing_appender::rolling::RollingFileAppender,
) -> impl tracing_subscriber::Layer<S>
where
    S: tracing::Subscriber + for<'span> tracing_subscriber::registry::LookupSpan<'span>,
{
    use tracing_subscriber::{Layer, fmt};

    fmt::layer()
        .with_writer(Capped {
            file: Arc::new(DayFile::new(appender, Cap::new())),
            queue: None,
        })
        .with_ansi(false)
        .with_target(false)
        .with_filter(
            tracing_subscriber::filter::Targets::new().with_target(AUDIT, tracing::Level::DEBUG),
        )
}

/// The daily audit file in an already secured folder (ADR-0084).
fn audit_file(directory: &Path) -> Result<tracing_appender::rolling::RollingFileAppender, String> {
    use tracing_appender::rolling::{Builder, Rotation};

    Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix("hwcockpitd-audit")
        .filename_suffix("log")
        .max_log_files(FILES_KEPT)
        .build(directory)
        .map_err(|error| error.to_string())
}

/// The daily log file in an already secured folder.
///
/// The folder is not created here: a folder the service writes to is one
/// `folders.rs` has made safe first.
fn log_file(directory: &Path) -> Result<tracing_appender::rolling::RollingFileAppender, String> {
    use tracing_appender::rolling::{Builder, Rotation};

    Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix("hwcockpitd")
        .filename_suffix("log")
        .max_log_files(FILES_KEPT)
        .build(directory)
        .map_err(|error| error.to_string())
}

/// What is going wrong right now, per thing that can keep going wrong.
///
/// A control that cannot be written fails every cycle, and so does a backend
/// that cannot be read. A warning every cycle would put a line a second into
/// the file at the default level and bury everything else in it. So a fault
/// is warned about when it starts and whenever it changes; the repeats go to
/// `debug`, and the end of it is said at `info` - which is what whoever reads
/// the file afterwards needs: when it began, what it was, when it stopped.
#[derive(Debug)]
pub(crate) struct Faults<K> {
    current: HashMap<K, String>,
}

impl<K> Default for Faults<K> {
    fn default() -> Self {
        Self {
            current: HashMap::new(),
        }
    }
}

impl<K: Eq + Hash> Faults<K> {
    /// Records a fault. `true` if it is news: the first for this key since it
    /// last worked, or a different one from before.
    pub(crate) fn failed(&mut self, key: K, problem: String) -> bool {
        match self.current.entry(key) {
            Entry::Occupied(entry) if *entry.get() == problem => false,
            Entry::Occupied(mut entry) => {
                entry.insert(problem);
                true
            }
            Entry::Vacant(entry) => {
                entry.insert(problem);
                true
            }
        }
    }

    /// Records that a key works. `true` if it had been failing.
    pub(crate) fn worked(&mut self, key: &K) -> bool {
        self.current.remove(key).is_some()
    }

    /// Takes out every key that was failing and no longer is, by what
    /// `still` says, and returns them.
    pub(crate) fn recovered(&mut self, still: impl Fn(&K) -> bool) -> Vec<K>
    where
        K: Clone,
    {
        let over: Vec<K> = self
            .current
            .keys()
            .filter(|key| !still(key))
            .cloned()
            .collect();
        for key in &over {
            self.current.remove(key);
        }
        over
    }

    /// Forgets everything: what fails after this is news again.
    pub(crate) fn forget(&mut self) {
        self.current.clear();
    }

    /// Whether anything is failing just now.
    pub(crate) fn is_empty(&self) -> bool {
        self.current.is_empty()
    }
}

/// How long a [`Throttle`] holds back the lines of one key after it wrote
/// one (ADR-0202).
pub(crate) const THROTTLE_WINDOW: Duration = Duration::from_secs(60);

/// Lines that anybody who may connect can cause, at most one a minute per key
/// (ADR-0202).
///
/// A standard user may send a request they may not make a hundred times a
/// second over eight connections; each refusal was a line in the audit, and
/// the audit has no size limit of its own before the second one. So the
/// first is written at once, with its time, and the ones after it in the
/// same minute are counted and said as a number - by the next line of the
/// key once the minute is over, or by [`Self::over`] if none comes.
#[derive(Debug)]
pub(crate) struct Throttle<K> {
    open: HashMap<K, Window>,
}

/// One key's minute: when its last line was written, and how many were held
/// back since.
#[derive(Debug, Clone, Copy)]
struct Window {
    since: Instant,
    held_back: u64,
}

impl<K> Default for Throttle<K> {
    fn default() -> Self {
        Self {
            open: HashMap::new(),
        }
    }
}

impl<K: Eq + Hash + Clone> Throttle<K> {
    /// Notes a line of `key`. `Some` if it is to be written, with how many
    /// of the key's were held back before it; `None` if it is held back.
    pub(crate) fn note(&mut self, key: K, now: Instant) -> Option<u64> {
        match self.open.entry(key) {
            Entry::Occupied(mut entry)
                if now.saturating_duration_since(entry.get().since) < THROTTLE_WINDOW =>
            {
                let window = entry.get_mut();
                window.held_back = window.held_back.saturating_add(1);
                None
            }
            Entry::Occupied(mut entry) => {
                let held_back = entry.get().held_back;
                entry.insert(Window {
                    since: now,
                    held_back: 0,
                });
                Some(held_back)
            }
            Entry::Vacant(entry) => {
                entry.insert(Window {
                    since: now,
                    held_back: 0,
                });
                Some(0)
            }
        }
    }

    /// Takes out every key whose minute is over, and returns those that held
    /// lines back, with how many - for the line that says so. A key with
    /// nothing held back is forgotten, so the throttle does not grow with
    /// every account that was ever refused.
    pub(crate) fn over(&mut self, now: Instant) -> Vec<(K, u64)> {
        let mut said = Vec::new();
        self.open.retain(|key, window| {
            if now.saturating_duration_since(window.since) < THROTTLE_WINDOW {
                return true;
            }
            if window.held_back > 0 {
                said.push((key.clone(), window.held_back));
            }
            false
        });
        said
    }
}

/// Every reading of a cycle, in the order of the layout, for one line of the
/// log: `lpc/nct6798d/temp/1=41.5 lpc/nct6798d/fan/2=1210`.
///
/// A value that is not current is marked rather than dropped - `=41.5?` for
/// one that is stale, `=-` for none at all. A sensor that disappears from
/// the line would look like a sensor that was never there.
pub(crate) struct ReadingsLine<'a>(pub(crate) &'a Inventory, pub(crate) &'a Readings);

impl fmt::Display for ReadingsLine<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, sensor) in self.0.sensors.iter().enumerate() {
            if index > 0 {
                f.write_str(" ")?;
            }
            write!(f, "{}=", sensor.id)?;
            match self.1.get(&sensor.id) {
                Some(value) => match value.status {
                    SensorStatus::Valid => write!(f, "{:.1}", value.value)?,
                    SensorStatus::Stale => write!(f, "{:.1}?", value.value)?,
                    SensorStatus::Unavailable => f.write_str("-")?,
                },
                None => f.write_str("-")?,
            }
        }
        Ok(())
    }
}

/// Every duty of a cycle and why, for the same line:
/// `lpc/nct6798d/control/2=35.0/curve`.
pub(crate) struct DutiesLine<'a>(pub(crate) &'a [Decision]);

impl fmt::Display for DutiesLine<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, decision) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str(" ")?;
            }
            let reason = decision.reason.code();
            match decision.duty {
                Some(duty) => write!(f, "{}={:.1}/{reason}", decision.control, duty.percent())?,
                None => write!(f, "{}=-/{reason}", decision.control)?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;
    use hwcockpit_engine::regulation::Reason;
    use hwcockpit_platform::logsize;
    use tracing::debug;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::{Layer, fmt};

    /// The text of the one log file in a folder.
    fn written(directory: &Path) -> String {
        written_as(directory, "hwcockpitd.")
    }

    /// The one log file in `directory`, whose name starts with `prefix`.
    fn written_as(directory: &Path, prefix: &str) -> String {
        let files: Vec<PathBuf> = std::fs::read_dir(directory)
            .expect("readable")
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.extension().is_some_and(|extension| extension == "log"))
            .collect();
        assert_eq!(files.len(), 1, "{files:?}");
        let name = files[0]
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        assert!(name.starts_with(prefix), "{name}");
        std::fs::read_to_string(&files[0]).expect("readable")
    }

    /// Every sensor of the layout, in its order, with a mark for a value that
    /// is not current - and a place for one that did not come at all.
    #[test]
    fn a_cycle_line_names_every_sensor_and_marks_what_is_not_current() {
        use hwcockpit_engine::backend::SensorDescriptor;
        use hwcockpit_engine::model::{SensorId, SensorKind, SensorValue};

        let sensor = |id: &str, kind| SensorDescriptor {
            wiring: None,
            id: SensorId::new(id).expect("identifier"),
            kind,
            name: id.to_owned(),
        };
        let inventory = Inventory {
            sensors: vec![
                sensor("mock/board/temp/1", SensorKind::Temperature),
                sensor("mock/board/temp/2", SensorKind::Temperature),
                sensor("mock/board/fan/1", SensorKind::Speed),
                sensor("mock/board/fan/2", SensorKind::Speed),
            ],
            controls: Vec::new(),
        };
        let mut readings = Readings::new();
        readings.set(
            SensorId::new("mock/board/temp/1").expect("identifier"),
            SensorValue::valid(41.46),
        );
        readings.set(
            SensorId::new("mock/board/temp/2").expect("identifier"),
            SensorValue {
                value: 38.0,
                status: SensorStatus::Stale,
            },
        );
        readings.set(
            SensorId::new("mock/board/fan/1").expect("identifier"),
            SensorValue::unavailable(),
        );

        assert_eq!(
            ReadingsLine(&inventory, &readings).to_string(),
            "mock/board/temp/1=41.5 mock/board/temp/2=38.0? mock/board/fan/1=- mock/board/fan/2=-"
        );
    }

    #[test]
    fn a_cycle_line_says_every_duty_and_why() {
        use hwcockpit_engine::model::{ControlId, Duty};

        let decision = |id: &str, percent, reason| Decision {
            control: ControlId::new(id).expect("identifier"),
            duty: Some(Duty::new(percent)),
            reason,
        };
        let decisions = [
            decision("mock/board/control/1", 35.0, Reason::Curve),
            decision("mock/board/control/2", 100.0, Reason::Emergency),
        ];

        assert_eq!(
            DutiesLine(&decisions).to_string(),
            "mock/board/control/1=35.0/curve mock/board/control/2=100.0/emergency"
        );
        assert_eq!(DutiesLine(&[]).to_string(), "");
    }

    /// A fault that goes on is news once; a different one is news again, and
    /// so is the same one after it has been over for a while.
    #[test]
    fn a_lasting_fault_is_news_once() {
        let mut faults = Faults::default();

        assert!(faults.failed("control/1", "refused".to_owned()));
        assert!(!faults.failed("control/1", "refused".to_owned()));
        assert!(faults.failed("control/1", "unplugged".to_owned()));
        assert!(faults.failed("control/2", "refused".to_owned()));

        assert!(faults.worked(&"control/1"));
        assert!(!faults.worked(&"control/1"));
        assert!(faults.failed("control/1", "refused".to_owned()));

        faults.forget();
        assert!(faults.failed("control/2", "refused".to_owned()));
    }

    /// A backend that is not among this cycle's problems has recovered, and
    /// is said to have once.
    #[test]
    fn what_no_longer_fails_is_recovered_once() {
        let mut faults = Faults::default();
        faults.failed("lpc/nct6798d".to_owned(), "timeout".to_owned());
        faults.failed("hid/aquacomputer".to_owned(), "gone".to_owned());

        let still = ["hid/aquacomputer".to_owned()];
        assert_eq!(
            faults.recovered(|key| still.contains(key)),
            vec!["lpc/nct6798d".to_owned()]
        );
        assert_eq!(
            faults.recovered(|key| still.contains(key)),
            [] as [String; 0]
        );
    }

    /// No level lets the audit into the log (ADR-0084): it has a file of its
    /// own, which keeps it at every level ([`audit_layer`]).
    #[test]
    fn no_level_lets_the_audit_into_the_log() {
        assert_eq!(file_directives(LogLevel::Error), "error,audit=off");
        assert_eq!(file_directives(LogLevel::default()), "warn,audit=off");
        assert_eq!(file_directives(LogLevel::Debug), "debug,audit=off");
    }

    /// What the service could not do reaches the file at the default level,
    /// and its ordinary chatter does not.
    #[test]
    fn a_warning_reaches_the_log_file_and_information_does_not() {
        let scratch = Scratch::new();
        let appender = log_file(scratch.path()).expect("a log file");
        let subscriber = tracing_subscriber::registry().with(
            fmt::layer()
                .with_writer(appender)
                .with_ansi(false)
                .with_filter(EnvFilter::new(file_directives(LogLevel::default()))),
        );
        // Statements only this test reaches, so no other test can leave them
        // cached as unheard.
        tracing::subscriber::with_default(subscriber, || {
            warn!(control = "mock/board/control/1", "could not hand it back");
            info!("decision");
        });

        let text = written(scratch.path());
        assert!(text.contains("could not hand it back"), "{text}");
        assert!(!text.contains("decision"), "{text}");
    }

    /// A warning says which pass and which connection it belongs to, at the
    /// file's shipped level. Spans at `info` would not be recorded
    /// there at all, and the line would stand without either.
    #[test]
    fn a_warning_names_its_pass_and_its_connection() {
        let scratch = Scratch::new();
        let appender = log_file(scratch.path()).expect("a log file");
        let subscriber = tracing_subscriber::registry().with(
            fmt::layer()
                .with_writer(appender)
                .with_ansi(false)
                .with_filter(EnvFilter::new(file_directives(LogLevel::default()))),
        );
        tracing::subscriber::with_default(subscriber, || {
            // `tracing` caches for the whole process whether a callsite is
            // wanted, and the spans' callsites are hit by other tests on
            // other threads with no subscriber at all. Under load the cache
            // could still say "never" for `connection` here, and the line
            // came out without its span (failed twice in full runs on
            // 2026-11-14, passed alone). Asked afresh, with this subscriber
            // among the ones alive.
            tracing::callsite::rebuild_interest_cache();
            let pass = crate::control::cycle_span(7).entered();
            warn!("a reading went stale");
            drop(pass);
            let _talk = crate::ipc::connection_span(3).entered();
            warn!("a request was refused");
        });

        let text = written(scratch.path());
        assert!(text.contains("cycle{n=7}"), "{text}");
        assert!(text.contains("connection{session=3}"), "{text}");
        // The session's number and not its account: the log every user may
        // read names nobody (ADR-0203). It said `user=` until 2026-10-25.
        assert!(!text.contains("user="), "{text}");
    }

    /// A day that has written enough takes only what matters: the chatter
    /// stops, a line says why, and warnings and the audit still go in
    /// (ADR-0030).
    #[test]
    fn a_full_day_keeps_the_important_lines_and_drops_the_detail() {
        let scratch = Scratch::new();
        let appender = log_file(scratch.path()).expect("a log file");
        let subscriber = tracing_subscriber::registry().with(
            fmt::layer()
                .with_writer(Capped {
                    file: Arc::new(DayFile::new(appender, Cap::with_limits(400, 100_000))),
                    queue: None,
                })
                .with_ansi(false)
                .with_target(false)
                .with_filter(EnvFilter::new(file_directives(LogLevel::Info))),
        );

        tracing::subscriber::with_default(subscriber, || {
            for pass in 0..20 {
                info!(pass, "chatter of a long day");
            }
            warn!("a warning belongs in the file whatever its size");
        });

        let text = written(scratch.path());
        assert!(text.contains("pass=0"), "the day started empty: {text}");
        assert!(text.contains(logsize::NOTICE.trim()), "{text}");
        assert!(!text.contains("pass=19"), "the chatter stopped: {text}");
        assert!(
            text.contains("a warning belongs in the file whatever its size"),
            "{text}"
        );
    }

    /// ADR-0202: the first line of a key is written at once, the rest of
    /// its minute are counted, and the count is said by the next line after
    /// the minute - or, if none comes, by `over`. Each key has its own.
    #[test]
    fn a_throttle_writes_the_first_and_counts_the_rest_of_the_minute() {
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mut throttle: Throttle<&str> = Throttle::default();

        assert_eq!(throttle.note("reader", at(0)), Some(0));
        assert_eq!(throttle.note("reader", at(1)), None);
        assert_eq!(throttle.note("reader", at(59)), None);
        assert_eq!(throttle.note("other", at(30)), Some(0), "a key of its own");
        assert_eq!(
            throttle.note("reader", at(60)),
            Some(2),
            "the next minute's first says what the last held back"
        );

        assert_eq!(throttle.note("reader", at(61)), None);
        assert_eq!(throttle.over(at(100)), Vec::new(), "the minute runs on");
        assert_eq!(
            throttle.over(at(120)),
            vec![("reader", 1)],
            "said once the minute is over; `other` held nothing back"
        );
        assert_eq!(throttle.over(at(500)), Vec::new(), "and forgotten");
        assert_eq!(throttle.note("other", at(500)), Some(0));
    }

    /// A file in `directory` with the day's limits given, the queue beside it
    /// without its writer thread yet, and the subscriber that writes there at
    /// `info` - the service's way, with the writer started when the test
    /// says (ADR-0235).
    fn queued(
        directory: &Path,
        cap: Cap,
        capacity: usize,
    ) -> (
        Arc<DayFile>,
        Arc<Queue>,
        Receiver<Queued>,
        impl tracing::Subscriber + Send + Sync + 'static,
    ) {
        let appender = log_file(directory).expect("a log file");
        let file = Arc::new(DayFile::new(appender, cap));
        let (queue, receiver) = Queue::new(capacity);
        let subscriber = tracing_subscriber::registry().with(
            fmt::layer()
                .with_writer(Capped {
                    file: Arc::clone(&file),
                    queue: Some(Arc::clone(&queue)),
                })
                .with_ansi(false)
                .with_target(false)
                .with_filter(EnvFilter::new(file_directives(LogLevel::Info))),
        );
        (file, queue, receiver, subscriber)
    }

    /// Starts the writer of a queue made by [`queued`].
    fn start(file: &Arc<DayFile>, queue: &Arc<Queue>, receiver: Receiver<Queued>) {
        Queue::start_writer(Arc::clone(file), receiver, Arc::clone(&queue.progress))
            .expect("a writer thread");
    }

    /// The text of the log file in `directory`, empty while there is none.
    fn written_so_far(directory: &Path) -> String {
        std::fs::read_dir(directory)
            .expect("readable")
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .find(|path| path.extension().is_some_and(|extension| extension == "log"))
            .map(|path| std::fs::read_to_string(path).expect("readable"))
            .unwrap_or_default()
    }

    /// ADR-0235: a line at `info` waits in the queue and reaches the file
    /// through the writer thread - not before it runs, and once drained.
    #[test]
    fn a_line_at_info_reaches_the_file_through_the_thread() {
        let scratch = Scratch::new();
        let (file, queue, receiver, subscriber) = queued(scratch.path(), Cap::new(), 16);

        tracing::subscriber::with_default(subscriber, || {
            info!("a step of the start, queued");
        });
        let before = written_so_far(scratch.path());
        start(&file, &queue, receiver);
        let drained = queue.drain(Duration::from_secs(10));

        assert!(!before.contains("a step of the start"), "{before}");
        assert!(drained, "the writer took the queue");
        let text = written(scratch.path());
        assert!(text.contains("a step of the start, queued"), "{text}");
        assert!(
            text.contains(" INFO "),
            "in the shape of every line: {text}"
        );
    }

    /// ADR-0235: a warning is in the file when the call returns, even with
    /// the writer of the detail not running at all.
    #[test]
    fn a_warning_is_in_the_file_when_the_call_returns() {
        let scratch = Scratch::new();
        let (_file, _queue, _receiver, subscriber) = queued(scratch.path(), Cap::new(), 16);

        tracing::subscriber::with_default(subscriber, || {
            info!("detail that waits for a writer");
            warn!("a warning that explains a stop");
            tracing::error!("an error that explains it too");
        });

        let text = written(scratch.path());
        assert!(text.contains("a warning that explains a stop"), "{text}");
        assert!(text.contains("an error that explains it too"), "{text}");
        assert!(!text.contains("detail that waits"), "{text}");
    }

    /// ADR-0235: a full queue drops what does not fit rather than waiting,
    /// and the first line that gets in again is preceded by a warning with
    /// how many and since when - where the gap is.
    #[test]
    fn a_full_queue_drops_and_the_next_line_says_how_many() {
        let scratch = Scratch::new();
        let (file, queue, receiver, subscriber) = queued(scratch.path(), Cap::new(), 2);

        let subscriber = tracing::Dispatch::new(subscriber);
        let started = Instant::now();
        tracing::dispatcher::with_default(&subscriber, || {
            for pass in 0..5 {
                info!(pass, "a pass while the disk stalls");
            }
        });
        let waited = started.elapsed();
        start(&file, &queue, receiver);
        assert!(queue.drain(Duration::from_secs(10)));
        tracing::dispatcher::with_default(&subscriber, || {
            info!("the disk answers again");
        });
        assert!(queue.drain(Duration::from_secs(10)));

        assert!(waited < Duration::from_secs(5), "nobody waited: {waited:?}");
        let text = written(scratch.path());
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 4, "{text}");
        assert!(lines[0].ends_with("pass=0"), "{text}");
        assert!(lines[1].ends_with("pass=1"), "{text}");
        assert!(lines[2].contains(" WARN "), "{text}");
        assert!(lines[2].contains("dropped=3"), "{text}");
        assert!(lines[2].contains("since=20"), "with its time: {text}");
        assert!(lines[3].contains("the disk answers again"), "{text}");
    }

    /// ADR-0235 and ADR-0030: the day's limit counts the queued lines - once
    /// they fill the day the detail stops and a warning still goes in.
    #[test]
    fn the_queued_detail_counts_against_the_day() {
        let scratch = Scratch::new();
        let (file, queue, receiver, subscriber) =
            queued(scratch.path(), Cap::with_limits(400, 100_000), 64);
        start(&file, &queue, receiver);

        tracing::subscriber::with_default(subscriber, || {
            for pass in 0..20 {
                info!(pass, "queued chatter of a long day");
                // One at a time, so that the day's limit is asked after each
                // line went in rather than for all twenty at once.
                assert!(queue.drain(Duration::from_secs(10)));
            }
            warn!("a warning belongs in the file however full the day");
        });

        let text = written(scratch.path());
        assert!(text.contains("pass=0"), "the day started empty: {text}");
        assert!(text.contains(logsize::NOTICE.trim()), "{text}");
        assert!(!text.contains("pass=19"), "the chatter stopped: {text}");
        assert!(
            text.contains("a warning belongs in the file however full the day"),
            "{text}"
        );
    }

    /// ADR-0235 and ADR-0030: the lines written at once count as well -
    /// warnings that fill the day stop the queued detail after them.
    #[test]
    fn the_lines_written_at_once_count_against_the_day_too() {
        let scratch = Scratch::new();
        let (file, queue, receiver, subscriber) =
            queued(scratch.path(), Cap::with_limits(400, 100_000), 64);
        start(&file, &queue, receiver);

        tracing::subscriber::with_default(subscriber, || {
            for refusal in 0..10 {
                warn!(refusal, "a warning that fills the day");
            }
            info!("detail after the warnings filled the day");
            assert!(queue.drain(Duration::from_secs(10)));
        });

        let text = written(scratch.path());
        assert!(text.contains("refusal=9"), "warnings go in: {text}");
        assert!(text.contains(logsize::NOTICE.trim()), "{text}");
        assert!(!text.contains("detail after the warnings"), "{text}");
    }

    /// The clean stop's wait ends at its deadline when the writer does not
    /// take the queue (ADR-0235): a disk that does not answer does not hold
    /// the stop.
    #[test]
    fn draining_gives_up_at_its_deadline() {
        let scratch = Scratch::new();
        let (_file, queue, _receiver, subscriber) = queued(scratch.path(), Cap::new(), 16);
        tracing::subscriber::with_default(subscriber, || {
            info!("a line no writer takes");
        });

        let started = Instant::now();
        let drained = queue.drain(Duration::from_millis(50));

        assert!(!drained);
        assert!(started.elapsed() < Duration::from_secs(5));
        // And with nothing queued there is nothing to wait for.
        let (empty, _receiver) = Queue::new(4);
        assert!(empty.drain(Duration::ZERO));
    }

    /// A day whose warnings fill even the second limit takes nothing more:
    /// the line that says so is the last (ADR-0202).
    #[test]
    fn a_day_past_its_second_limit_takes_nothing_more() {
        let scratch = Scratch::new();
        let appender = log_file(scratch.path()).expect("a log file");
        let subscriber = tracing_subscriber::registry().with(
            fmt::layer()
                .with_writer(Capped {
                    file: Arc::new(DayFile::new(appender, Cap::with_limits(400, 1000))),
                    queue: None,
                })
                .with_ansi(false)
                .with_target(false)
                .with_filter(EnvFilter::new(file_directives(LogLevel::Info))),
        );

        tracing::subscriber::with_default(subscriber, || {
            for refusal in 0..100 {
                warn!(refusal, "a warning anybody may cause");
            }
        });

        let text = written(scratch.path());
        assert!(
            text.lines().any(|line| line.ends_with("refusal=0")),
            "{text}"
        );
        assert!(
            !text.lines().any(|line| line.ends_with("refusal=99")),
            "the warnings stopped: {text}"
        );
        assert!(
            text.trim_end().ends_with(logsize::CLOSED.trim()),
            "the day's last line says why: {text}"
        );
    }

    /// The audit goes into its own file and not into the log (ADR-0084):
    /// the log is for every reader, the audit names who changed what.
    #[test]
    fn the_audit_has_a_file_of_its_own() {
        use tracing_subscriber::layer::SubscriberExt;

        let logs = Scratch::new();
        let audit = Scratch::new();
        let appender = log_file(logs.path()).expect("a log file");
        let subscriber = tracing_subscriber::registry()
            .with(
                fmt::layer()
                    .with_writer(Capped {
                        file: Arc::new(DayFile::new(appender, Cap::new())),
                        queue: None,
                    })
                    .with_ansi(false)
                    .with_filter(EnvFilter::new(file_directives(LogLevel::Debug))),
            )
            .with(audit_layer(
                audit_file(audit.path()).expect("an audit file"),
            ));

        tracing::subscriber::with_default(subscriber, || {
            info!(target: AUDIT, user = "PC\\ada", "write request");
            debug!(target: AUDIT, user = "PC\\ada", "request");
            info!("an ordinary line");
        });

        let log = written(logs.path());
        assert!(log.contains("an ordinary line"), "{log}");
        assert!(!log.contains("ada"), "the account reached the log: {log}");

        let audited = written_as(audit.path(), "hwcockpitd-audit.");
        assert!(audited.contains("write request"), "{audited}");
        assert!(audited.contains("request"), "{audited}");
        assert!(!audited.contains("an ordinary line"), "{audited}");
    }

    /// Turning the level up takes effect on the next line - on the very
    /// statement that was silent a moment ago - and is itself written down.
    #[test]
    fn a_new_level_takes_effect_while_the_service_runs() {
        fn detail(pass: u32) {
            debug!(pass, "a detail only a search needs");
        }

        let scratch = Scratch::new();
        let audit = Scratch::new();
        let appender = log_file(scratch.path()).expect("a log file");
        let (filter, handle) =
            reload::Layer::new(EnvFilter::new(file_directives(LogLevel::default())));
        let logging = Logging {
            level: Some(handle),
            ..Logging::default()
        };
        let subscriber = tracing_subscriber::registry()
            .with(
                fmt::layer()
                    .with_writer(appender)
                    .with_ansi(false)
                    .with_filter(filter),
            )
            .with(audit_layer(
                audit_file(audit.path()).expect("an audit file"),
            ));

        tracing::subscriber::with_default(subscriber, || {
            detail(1);
            // What the mainboard backend asks before it reads its output
            // registers (`hardware.rs`, through `debug_wanted`): it has to
            // follow the switch as well.
            assert!(!logging.detail.load(Ordering::Relaxed));
            logging.put_in_force(|| LogLevel::Debug);
            assert!(logging.detail.load(Ordering::Relaxed));
            detail(2);
            // The same level again changes nothing, and says nothing.
            logging.put_in_force(|| LogLevel::Debug);
        });

        let text = written(scratch.path());
        assert!(!text.contains("pass=1"), "{text}");
        assert!(text.contains("pass=2"), "{text}");
        // Who changed the level is the audit's, once (ADR-0084).
        assert!(!text.contains("log level changed"), "{text}");
        let audited = written_as(audit.path(), "hwcockpitd-audit.");
        assert_eq!(audited.matches("log level changed").count(), 1, "{audited}");
    }

    /// Why `debug_wanted` exists: with a layer that has no filter of
    /// its own - the buffer for `log.tail` is one - `tracing` calls every
    /// level enabled, the file's `warn` notwithstanding. The setting's answer
    /// has to come from the setting.
    #[test]
    fn a_layer_without_a_filter_makes_tracing_say_yes_to_debug() {
        use tracing_subscriber::layer::SubscriberExt;
        use tracing_subscriber::{Layer, fmt};

        let subscriber = tracing_subscriber::registry()
            .with(
                fmt::layer()
                    .with_writer(std::io::sink)
                    .with_filter(EnvFilter::new(file_directives(LogLevel::Warn))),
            )
            .with(logbuffer::Buffer::default());
        tracing::subscriber::with_default(subscriber, || {
            assert!(tracing::enabled!(tracing::Level::DEBUG));
        });

        assert!(!lets_debug_through(&EnvFilter::new(file_directives(
            LogLevel::Warn
        ))));
        assert!(lets_debug_through(&EnvFilter::new(file_directives(
            LogLevel::Debug
        ))));
        assert!(lets_debug_through(&EnvFilter::new("warn,hwcockpitd=trace")));
    }

    /// The setting at its default is still a setting the buffer follows.
    /// `applied` and the wanted level are both `warn` then, and the
    /// buffer, which starts at `info`, used never to hear of it.
    #[test]
    fn the_buffer_follows_the_default_level_too() {
        use tracing_subscriber::Registry;
        use tracing_subscriber::layer::SubscriberExt;

        let scratch = Scratch::new();
        let (logging, _file) = to_file(scratch.path());
        logging.put_in_force(LogLevel::default);

        let kept = logging.kept();
        tracing::subscriber::with_default(Registry::default().with(kept.clone()), || {
            info!("a line the file does not keep at warn");
            warn!("a line it does");
        });
        let lines = kept.tail(tracing::Level::TRACE, 100, true);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0].level, "warn");
    }

    /// Down again: the reads stop once the level does.
    #[test]
    fn turning_the_level_down_stops_the_detail() {
        let scratch = Scratch::new();
        let (logging, subscriber) = to_file(scratch.path());
        tracing::subscriber::with_default(subscriber, || {
            logging.put_in_force(|| LogLevel::Debug);
            assert!(logging.detail.load(Ordering::Relaxed));
            logging.put_in_force(|| LogLevel::Info);
            assert!(!logging.detail.load(Ordering::Relaxed));
        });
    }

    /// A service told what to log by `HWCOCKPIT_LOG` - or one without a file -
    /// has nothing for the setting to change, and the setting is ignored
    /// rather than failing.
    #[test]
    fn without_a_file_level_to_change_following_does_nothing() {
        let logging = Logging {
            overridden: true,
            ..Logging::default()
        };
        logging.put_in_force(|| LogLevel::Debug);
        assert_eq!(
            *logging
                .applied
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
            LogLevel::default()
        );
        assert!(logging.about().overridden);
    }
}
