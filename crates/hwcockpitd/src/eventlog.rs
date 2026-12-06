// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the service tells the Windows application log (ADR-0030, ADR-0031).
//!
//! A `tracing` layer. A statement marked with [`TARGET`] and a `code` goes
//! into the service's own file like any other and, when the setting says so,
//! into the application log as well. One statement, two places: nothing to
//! keep in step, and nothing said twice.
//!
//! # The list is closed on purpose
//!
//! [`Event`] holds what an administrator has to know and nothing else
//! (ADR-0030). A warning that a sensor is briefly unreadable belongs in the
//! file; an emergency, a control that would not go back, a service that did not
//! start belong where their tools look. Adding one is a line here and a
//! `target` on the statement.
//!
//! # Off unless somebody asks for it
//!
//! `general.event_log` decides, and it is off (ADR-0031). The flag is shared
//! with [`crate::logging::Logging`], which sets it from the configuration at
//! the start and after every change a client stores.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use hwcockpit_platform::eventlog::{Kind, Source};
use tracing::field::{Field, Visit};
// `tracing::Event` is spelled out at its one use below: the `Event` of
// this module is the occasion, and two things called `Event` in one file is
// exactly the confusion ADR-0063 is about.
use tracing::{Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

/// The target that marks a statement as one for the application log.
pub(crate) const TARGET: &str = "eventlog";

/// One occasion the Windows application log carries - an **Ereignis**
/// (ADR-0063).
///
/// Two kinds of line in this service carry a `code`, and until ADR-0063 they
/// shared one name, which is how ADR-0057 came to count them together:
///
/// - An **Ereignis** is this type. It reaches the application log under a
///   number an administrator filters by, and it is written through
///   [`report!`] and nowhere else. A code without a number therefore cannot be
///   written: the value does not exist.
/// - A **Meldung** carries a `code` and not this target. It survives the
///   configured log level in the ring buffer (`crate::logbuffer`) and so
///   reaches the interface's event page, and it never reaches the application
///   log. `controls_released` and `controls_resumed` are two of them (ADR-0037;
///   that they stay Meldungen was decided in ADR-0063). Since ADR-0139 the
///   emergency rule holding with nothing to move is one as well, under the
///   codes of [`Event::EmergencyOn`] and [`Event::EmergencyOff`]: the event
///   page pairs and words its line by those codes (ADR-0075), and the
///   application log is not to hear of it (`control::announce_emergency`).
///
/// **The numbers are final.** One that meant a thing in one version and
/// something else in the next would make every saved filter wrong and every
/// entry from yesterday a lie. A retired occasion keeps its number rather than
/// handing it on. The message table in `build.rs` holds more than these, so a
/// new occasion needs no new resource - only a variant here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Event {
    /// The service did not start, or ended on an error.
    ServiceFailed,
    /// An emergency began: the emergency rule moved at least one output - to
    /// 100 %, or back to its own automatic (ADR-0139, ADR-0175).
    ///
    /// Until 2026-10-12 this was written whenever the rule took hold, also
    /// where it had no output to move - 73 warnings in the application log
    /// of one notebook in one day. A rule that holds and moves nothing is
    /// said as a notice with the same code and without this target
    /// (`control::announce_emergency`), so it never arrives here.
    EmergencyOn,
    /// That emergency is over: the rule let go, or the last output it held
    /// was handed to the BIOS while it holds on.
    EmergencyOff,
    /// A control would not go back to its firmware.
    HandBackFailed,
    /// A `--restore-only` run put something back that an earlier run left.
    RestoreRescued,
    /// A `--restore-only` run could not put everything back.
    RestoreIncomplete,
    /// The configuration is there and cannot be read.
    ConfigurationUnreadable,
    /// Another program wrote to an output this service had taken over
    /// (ADR-0065).
    ForeignWrite,
    /// The firmware set the chip while the machine slept, so the original
    /// state was captured again (ADR-0067).
    StateRecaptured,
    /// The control loop hung inside a hardware call.
    LoopStalled,
    /// A thread panicked (ADR-0052).
    Panicked,
    /// Where the panic was and what it said.
    ///
    /// Written whether the setting is on or off ([`ALWAYS`]). ADR-0052: this is
    /// the report somebody needs after the fact, and the service is about to
    /// stop being able to write anything at all.
    PanicReport,
    /// The IPC server cannot accept connections (ADR-0061).
    IpcUnreachable,
    /// The watchdog or the suspend notification did not start, so nothing
    /// is taken over (ADR-0082).
    Unguarded,
    /// A request panicked, and only its connection was closed (ADR-0085).
    RequestPanicked,
    /// The service was started without an elevated token.
    ///
    /// As a service it never is: the control manager runs it as LocalSystem.
    /// This is `--console` started from an ordinary window, and the reason it
    /// is worth an occasion of its own rather than a line in the log is what
    /// such a run looks like from the outside: the service starts, says
    /// nothing, and then fails at every single thing it exists for - no
    /// mainboard, no model specific register and so no processor temperature
    /// and no emergency rule, no drive health, no file in the secured log
    /// folder, and a pipe that takes one client and refuses the next. Each of
    /// those failures is reported somewhere, none of them says why, and
    /// together they look exactly like a program that has broken.
    ///
    /// `hwcockpit_platform::is_elevated` was written for this and says so in
    /// its own comment: without the check "a run as a normal user looks
    /// exactly like a machine without a supported chip, which is the most
    /// misleading failure mode a diagnostic tool can have". It was called
    /// everywhere except where the service starts.
    NotElevated,
    /// A fan with a paired tachometer stands still although its duty is at or
    /// above its start (ADR-0105).
    FanStopped,
    /// That fan turns again.
    FanTurnsAgain,
    /// The same for an output with the role pump - the worst case of it,
    /// and an occasion of its own so that an administrator can filter by it
    /// (ADR-0105).
    PumpStopped,
    /// That pump turns again.
    PumpTurnsAgain,
    /// The emergency rule has lost its source (ADR-0059, ADR-0081): it
    /// could not take hold if the processor got hot.
    EmergencySourceLost,
    /// It has its source back.
    EmergencySourceBack,
    /// A source that only reads panicked, and only it was switched off - its
    /// sensors go stale, the regulation runs on (ADR-0201).
    SourcePanicked,
    /// Another program holds the bus of a source with outputs taken over, for
    /// longer than the watchdog's patience: they stay at their last duty until
    /// it is free (ADR-0220). Written whatever the setting says ([`ALWAYS`]).
    BusHeld,
    /// That bus is free again, or nothing on it is taken over any more.
    /// Written whatever the setting says, as the occasion it ends is.
    BusFree,
    /// The data directory could not be made the service's own, so this run
    /// only reads: nothing is written there and nothing taken over
    /// (ADR-0221). Written whatever the setting says.
    DataDirectoryUnsafe,
    /// The writes to an output kept failing for longer than the watchdog's
    /// patience, and it was given up on: handed back, run at full where that
    /// was refused, or reached by neither (ADR-0223). Written whatever the
    /// setting says.
    ControlUndriveable,
    /// An output given up on is taken back (ADR-0223). Written whatever the
    /// setting says, as the occasion it ends is.
    ControlDrivenAgain,
    /// The emergency rule has had no source for its grace time, and every
    /// output goes back to its firmware - a USB device's to full (ADR-0223).
    /// Written whatever the setting says.
    LostSourceHandback,
    /// Its source has delivered for the grace time again, and the curves decide
    /// again (ADR-0223). Written whatever the setting says.
    LostSourceTakeover,
    /// The state file could not be read at the start, so this run writes
    /// nothing - and an earlier run of this boot may have left outputs in
    /// manual mode (ADR-0223). Written whatever the setting says.
    StateUnreadable,
    /// Another run of the service holds the hardware, and this one ended
    /// without touching anything (ADR-0248). Written whatever the setting
    /// says: the refused run reads no configuration, so it never learns it.
    AlreadyRunning,
    /// A start that adopted outputs a run before it left driven did not
    /// reach the control loop within `watchdog::LONGEST_START`, and they went
    /// back to their firmware - to full where that was refused - until the
    /// loop takes them over (ADR-0256). Written whatever the setting says.
    StartStalled,
    /// An emergency began for a graphics card or a drive at its own limit:
    /// that device's emergency rule moved at least one output - to 100 %, or
    /// back to its own automatic (ADR-0253). The field `sensor` names the
    /// device's temperature. As for the processor's rule, one that holds and
    /// moves nothing is a notice under this code (`control::announce_devices`).
    DeviceEmergencyOn,
    /// That emergency is over: the device's rule let go, or the last output
    /// it held was handed to the BIOS while it holds on.
    DeviceEmergencyOff,
}

/// The occasions written to the application log whether the setting is on
/// or off.
///
/// The panic report (ADR-0052): the report somebody needs after the fact,
/// written as the service is about to stop being able to write anything. The
/// held bus and its end (ADR-0220): outputs taken over stay at their last duty,
/// perhaps at nought, and the setting is off by default (ADR-0031). A data
/// directory the service could not secure (ADR-0221): the run regulates nothing
/// until an administrator removes what is in the way. And the three cases of
/// ADR-0223, D, with their ends: an output given up on, every output with its
/// firmware for want of a source of the rule, and a state file that could not
/// be read - each a fan that may stand where nobody chose. And a run that found
/// another holding the hardware (ADR-0248): it ends before it reads the
/// configuration, so the setting is not known to it. And a start that did not
/// reach its loop in time with outputs a dead run left driven (ADR-0256): until
/// its watch acted, they stood where that run left them, perhaps at nought, and
/// the event is what says afterwards that they did and why they went to the
/// board. Everything else obeys ADR-0031.
pub(crate) const ALWAYS: [Event; 11] = [
    Event::PanicReport,
    Event::BusHeld,
    Event::BusFree,
    Event::DataDirectoryUnsafe,
    Event::ControlUndriveable,
    Event::ControlDrivenAgain,
    Event::LostSourceHandback,
    Event::LostSourceTakeover,
    Event::StateUnreadable,
    Event::AlreadyRunning,
    Event::StartStalled,
];

/// How bad an occasion is.
///
/// A property of the event and not of the call site (ADR-0063), so that one
/// occasion cannot be `info` in one place and `warn` in another - which is
/// what a level chosen by whoever wrote the line invites.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Severity {
    /// Something did not work and somebody has to look.
    Error,
    /// It was survived, and it is worth knowing.
    Warning,
    /// Worth recording, nothing to do.
    Information,
}

impl Event {
    /// Every occasion there is. The list, in one place, for the lookup below
    /// and for the test that holds the numbers apart.
    const ALL: [Self; 35] = [
        Self::ServiceFailed,
        Self::EmergencyOn,
        Self::EmergencyOff,
        Self::HandBackFailed,
        Self::RestoreRescued,
        Self::RestoreIncomplete,
        Self::ConfigurationUnreadable,
        Self::ForeignWrite,
        Self::StateRecaptured,
        Self::LoopStalled,
        Self::Panicked,
        Self::PanicReport,
        Self::IpcUnreachable,
        Self::Unguarded,
        Self::RequestPanicked,
        Self::NotElevated,
        Self::FanStopped,
        Self::FanTurnsAgain,
        Self::PumpStopped,
        Self::PumpTurnsAgain,
        Self::EmergencySourceLost,
        Self::EmergencySourceBack,
        Self::SourcePanicked,
        Self::BusHeld,
        Self::BusFree,
        Self::DataDirectoryUnsafe,
        Self::ControlUndriveable,
        Self::ControlDrivenAgain,
        Self::LostSourceHandback,
        Self::LostSourceTakeover,
        Self::StateUnreadable,
        Self::AlreadyRunning,
        Self::StartStalled,
        Self::DeviceEmergencyOn,
        Self::DeviceEmergencyOff,
    ];

    /// The code, the number and the severity together.
    ///
    /// One arm per occasion rather than three functions: three tables would be
    /// three places to add a line to, and the one somebody forgets is the one
    /// that goes wrong quietly.
    const fn facts(self) -> (&'static str, u32, Severity) {
        match self {
            Self::ServiceFailed => ("service_failed", 1, Severity::Error),
            Self::EmergencyOn => ("emergency_on", 2, Severity::Warning),
            Self::EmergencyOff => ("emergency_off", 3, Severity::Information),
            Self::HandBackFailed => ("hand_back_failed", 4, Severity::Error),
            Self::RestoreRescued => ("restore_rescued", 5, Severity::Warning),
            Self::RestoreIncomplete => ("restore_incomplete", 6, Severity::Error),
            Self::ConfigurationUnreadable => ("configuration_unreadable", 7, Severity::Error),
            Self::LoopStalled => ("loop_stalled", 8, Severity::Warning),
            Self::Panicked => ("panicked", 9, Severity::Warning),
            Self::PanicReport => ("panic_report", 10, Severity::Error),
            Self::IpcUnreachable => ("ipc_unreachable", 11, Severity::Error),
            // A warning and not an error: nothing is broken, and the fan is
            // with its firmware - which is the safe place. What is lost is
            // that this service regulates it (ADR-0065).
            Self::ForeignWrite => ("foreign_write", 12, Severity::Warning),
            // Information and not a warning: nothing went wrong, and the
            // service has just made sure it can still give the hardware back
            // the way it found it. Worth finding again all the same - it is
            // the one occasion on which the saved original changes without
            // anybody asking (ADR-0067).
            Self::StateRecaptured => ("state_recaptured", 13, Severity::Information),
            // An error and not a warning, unlike the foreign write: the fans
            // are safe with their firmware, but this service regulates nothing
            // until somebody finds out why a thread or a registration was
            // refused (ADR-0082).
            Self::Unguarded => ("unguarded", 14, Severity::Error),
            // A warning: the service runs on and no fan was touched, but a
            // panic is a bug, and the backtrace is what somebody needs to
            // find it (ADR-0085).
            Self::RequestPanicked => ("request_panicked", 15, Severity::Warning),
            Self::NotElevated => ("not_elevated", 16, Severity::Warning),
            // ADR-0105: what an administrator has to know about the alarms, and
            // only these three of them (ADR-0030). A stopped fan is a warning -
            // the others still move air - and a stopped pump an error: nothing
            // carries the heat away from the processor. An emergency rule
            // without a source is an error as well, because the one safeguard
            // for a machine nobody watches is gone. Each comes back as
            // information.
            Self::FanStopped => ("fan_stopped", 17, Severity::Warning),
            Self::FanTurnsAgain => ("fan_turns_again", 18, Severity::Information),
            Self::PumpStopped => ("pump_stopped", 19, Severity::Error),
            Self::PumpTurnsAgain => ("pump_turns_again", 20, Severity::Information),
            Self::EmergencySourceLost => ("emergency_source_lost", 21, Severity::Error),
            Self::EmergencySourceBack => ("emergency_source_back", 22, Severity::Information),
            // A warning, as a request's panic is: no fan was touched and the
            // service runs on, but a reader has a bug and its sensors are gone
            // until the service restarts (ADR-0201).
            Self::SourcePanicked => ("source_panicked", 23, Severity::Warning),
            // An error, as a stopped pump is: an output taken over may stand
            // at nought, and nothing this service has reaches it (ADR-0220).
            // Its end is information.
            Self::BusHeld => ("bus_held", 24, Severity::Error),
            Self::BusFree => ("bus_free", 25, Severity::Information),
            // An error: nothing is regulated until somebody looks (ADR-0221).
            Self::DataDirectoryUnsafe => ("data_directory_unsafe", 26, Severity::Error),
            // Errors, as a held bus is: each is an output that may stand
            // where nobody chose, or with its firmware against the curves
            // (ADR-0223). Their ends are information.
            Self::ControlUndriveable => ("control_undriveable", 27, Severity::Error),
            Self::ControlDrivenAgain => ("control_driven_again", 28, Severity::Information),
            Self::LostSourceHandback => ("lost_source_handback", 29, Severity::Error),
            Self::LostSourceTakeover => ("lost_source_takeover", 30, Severity::Information),
            Self::StateUnreadable => ("state_unreadable", 31, Severity::Error),
            // A warning: nothing is broken, and the run that holds the lock
            // regulates and hands back as it would alone - but a run that
            // was asked for did not happen, and a service that did not start
            // is what an administrator looks for (ADR-0248).
            Self::AlreadyRunning => ("already_running", 32, Severity::Warning),
            // A warning, as the loop's stall is: the outputs are with their
            // firmware, or at full, and the loop takes them over once it runs
            // - but a start that hung is worth knowing (ADR-0256).
            Self::StartStalled => ("start_stalled", 33, Severity::Warning),
            // As the processor's: a warning when every fan goes to full for
            // a device at its own limit, its end information (ADR-0253).
            Self::DeviceEmergencyOn => ("device_emergency_on", 34, Severity::Warning),
            Self::DeviceEmergencyOff => ("device_emergency_off", 35, Severity::Information),
        }
    }

    /// The language-neutral code, as it appears on the line and in `log.tail`.
    pub(crate) const fn code(self) -> &'static str {
        self.facts().0
    }

    /// The number an administrator filters by.
    const fn id(self) -> u32 {
        self.facts().1
    }

    /// How bad it is.
    pub(crate) const fn severity(self) -> Severity {
        self.facts().2
    }
}

/// Writes an [`Event`] - the only way one is written.
///
/// The severity comes from the occasion, so the three arms are the same
/// statement at the level the occasion has rather than the level whoever wrote
/// the line felt like. Fields and message follow as `tracing` takes them.
macro_rules! report {
    ($event:expr, $($rest:tt)*) => {{
        let occasion: $crate::eventlog::Event = $event;
        match occasion.severity() {
            $crate::eventlog::Severity::Error => tracing::error!(
                target: $crate::eventlog::TARGET, code = occasion.code(), $($rest)*
            ),
            $crate::eventlog::Severity::Warning => tracing::warn!(
                target: $crate::eventlog::TARGET, code = occasion.code(), $($rest)*
            ),
            $crate::eventlog::Severity::Information => tracing::info!(
                target: $crate::eventlog::TARGET, code = occasion.code(), $($rest)*
            ),
        }
    }};
}
pub(crate) use report;

/// The identifier of `code`, or `None` for a statement that names one this
/// build does not know - which is a mistake here, not something to report
/// under a number that means something else.
fn identifier(code: &str) -> Option<u32> {
    Event::ALL
        .iter()
        .find(|occasion| occasion.code() == code)
        .map(|occasion| occasion.id())
}

/// The service's voice in the application log.
pub(crate) struct Events {
    /// The open source, or nothing where it could not be opened - which is
    /// no reason for the service not to run.
    source: Option<Source>,
    /// Whether the setting says to write there.
    on: Arc<AtomicBool>,
}

impl Events {
    /// Opens the source `name`.
    ///
    /// Hands back the flag the configuration sets, and why the source could
    /// not be opened where that happened - said by the caller once there is
    /// a log to say it in, rather than here, before there is one.
    pub(crate) fn open(name: &str) -> (Self, Arc<AtomicBool>, Option<String>) {
        let (source, problem) = match hwcockpit_platform::eventlog::open(name) {
            Ok(source) => (Some(source), None),
            Err(problem) => (None, Some(problem.to_string())),
        };
        let on = Arc::new(AtomicBool::new(false));
        (
            Self {
                source,
                on: Arc::clone(&on),
            },
            on,
            problem,
        )
    }
}

impl<S: Subscriber> Layer<S> for Events {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        if event.metadata().target() != TARGET {
            return;
        }
        let Some(source) = &self.source else {
            return;
        };

        // Read before the setting is consulted, which the switch below needs:
        // a few occasions are written whether it is on or off, and which occasion
        // this is only the recorded code can say. The cost is an entry built
        // for a statement that is then dropped - but only for statements aimed
        // at this target, and there are eleven of those in the whole service.
        let mut entry = Entry::default();
        event.record(&mut entry);
        let Some(id) = identifier(&entry.code) else {
            return;
        };
        if !self.on.load(Ordering::Relaxed)
            && !ALWAYS.iter().any(|occasion| occasion.code() == entry.code)
        {
            return;
        }
        let kind = match *event.metadata().level() {
            Level::ERROR => Kind::Error,
            Level::WARN => Kind::Warning,
            _ => Kind::Information,
        };
        // A log that cannot be written is not worth stopping a fan over, and
        // saying so through `tracing` here would be a loop.
        let _ = source.report(kind, id, &entry.text());
    }
}

/// What an entry says: the message, the code, and the fields around them.
#[derive(Default)]
struct Entry {
    message: String,
    code: String,
    fields: Vec<String>,
}

impl Entry {
    /// The line the application log shows: the message, then the fields.
    fn text(&self) -> String {
        if self.fields.is_empty() {
            return self.message.clone();
        }
        format!("{} ({})", self.message, self.fields.join(", "))
    }
}

impl Visit for Entry {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "code" {
            value.clone_into(&mut self.code);
            return;
        }
        self.record_debug(field, &value);
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        match field.name() {
            "message" => self.message = format!("{value:?}"),
            "code" => self.code = format!("{value:?}"),
            name => self.fields.push(format!("{name}={value:?}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_occasion_has_a_code_and_a_number_of_its_own() {
        for (index, occasion) in Event::ALL.iter().enumerate() {
            let (code, id, _) = occasion.facts();
            assert_eq!(identifier(code), Some(id), "{code}");
            assert!(id > 0, "{code}");
            for other in &Event::ALL[index + 1..] {
                assert_ne!(
                    other.id(),
                    id,
                    "{code} shares its number with {}",
                    other.code()
                );
                assert_ne!(other.code(), code, "{code} appears twice");
            }
        }
        assert_eq!(identifier("something_else"), None);
    }

    /// The message table `build.rs` writes holds a text for every number in
    /// use. A number past its end reaches the event viewer as an error in
    /// front of the entry instead of the entry's text - which is what the six
    /// occasions of ADR-0105 would have done.
    #[test]
    fn every_number_has_a_text_in_the_message_table() {
        let last: u32 = env!("HWCOCKPIT_EVENTLOG_LAST_ID")
            .parse()
            .expect("build.rs writes a number");
        for occasion in Event::ALL {
            assert!(occasion.id() <= last, "{}", occasion.code());
        }
    }

    /// The severity on the line is the one the occasion declares (ADR-0063).
    ///
    /// The claim the whole change rests on, and the one thing the type cannot
    /// enforce by itself: [`report!`] picks a `tracing` macro per arm, and an
    /// arm that drifted from `severity()` would put an occasion on the wrong
    /// level with nothing to notice. The ring buffer is the capture layer here
    /// because it already records exactly the two things in question.
    #[test]
    fn an_occasion_is_written_at_the_severity_it_declares() {
        use hwcockpit_config::LogLevel;
        use tracing_subscriber::layer::SubscriberExt as _;
        use tracing_subscriber::registry::Registry;

        let buffer = crate::logbuffer::Buffer::default();
        buffer.keep_from(LogLevel::Info);

        tracing::subscriber::with_default(Registry::default().with(buffer.clone()), || {
            for occasion in Event::ALL {
                report!(occasion, "for the test");
            }
        });

        let written = buffer.tail(Level::INFO, 100, true);
        assert_eq!(written.len(), Event::ALL.len(), "{written:?}");
        for occasion in Event::ALL {
            let line = written
                .iter()
                .find(|entry| entry.code.as_deref() == Some(occasion.code()))
                .unwrap_or_else(|| panic!("{} was not written", occasion.code()));
            let expected = match occasion.severity() {
                Severity::Error => "error",
                Severity::Warning => "warn",
                Severity::Information => "info",
            };
            assert_eq!(line.level, expected, "{}", occasion.code());
        }
    }

    /// The list and the enumeration cannot drift apart, because there is only
    /// one of each - but a variant that nobody put in `ALL` would drop out of
    /// the lookup silently, and that is the one thing the type does not catch.
    #[test]
    fn the_list_holds_every_occasion_there_is() {
        // Written out rather than counted from `ALL`, so that adding a variant
        // and forgetting the list fails here instead of passing quietly.
        assert_eq!(Event::ALL.len(), 35);
        for occasion in [
            Event::ServiceFailed,
            Event::EmergencyOn,
            Event::EmergencyOff,
            Event::HandBackFailed,
            Event::RestoreRescued,
            Event::RestoreIncomplete,
            Event::ConfigurationUnreadable,
            Event::ForeignWrite,
            Event::StateRecaptured,
            Event::LoopStalled,
            Event::Panicked,
            Event::PanicReport,
            Event::IpcUnreachable,
            Event::Unguarded,
            Event::RequestPanicked,
            Event::NotElevated,
            Event::FanStopped,
            Event::FanTurnsAgain,
            Event::PumpStopped,
            Event::PumpTurnsAgain,
            Event::EmergencySourceLost,
            Event::EmergencySourceBack,
            Event::SourcePanicked,
            Event::BusHeld,
            Event::BusFree,
            Event::DataDirectoryUnsafe,
            Event::ControlUndriveable,
            Event::ControlDrivenAgain,
            Event::LostSourceHandback,
            Event::LostSourceTakeover,
            Event::StateUnreadable,
            Event::AlreadyRunning,
            Event::StartStalled,
            Event::DeviceEmergencyOn,
            Event::DeviceEmergencyOff,
        ] {
            assert!(Event::ALL.contains(&occasion), "{occasion:?} is not in ALL");
        }
    }

    #[test]
    fn an_entry_reads_as_the_line_did() {
        let bare = Entry {
            message: "the emergency rule took hold".to_owned(),
            ..Entry::default()
        };
        assert_eq!(bare.text(), "the emergency rule took hold");

        let with_fields = Entry {
            fields: vec![
                "celsius=96".to_owned(),
                "source=\"cpu/0/temp/package\"".to_owned(),
            ],
            ..bare
        };
        assert_eq!(
            with_fields.text(),
            "the emergency rule took hold (celsius=96, source=\"cpu/0/temp/package\")"
        );
    }
}
