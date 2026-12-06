// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![forbid(unsafe_code)]
#![expect(
    clippy::print_stderr,
    reason = "the command line deliberately writes to stderr; everywhere else tracing is used"
)]
// An index or a slice out of range is a panic that `unwrap_used` does not see:
// `get`, iterators and checked splits instead. Turned on as a ratchet: what
// indexed on that day says so with `#[expect]`, to be dropped when it is next
// worked on, and new code is held to it from the start. Tests may index;
// `clippy.toml` allows it there.
#![warn(clippy::indexing_slicing)]
//! HardwareCockpit command line (F-043).
//!
//! Console program with exit codes and piping; the user interface is a separate
//! program (ADR-0218). The CLI also serves as the elevated path for actions of
//! the "manage" level (ADR-0006).
//!
//! Text printed here is user facing and therefore in the person's language:
//! German, the product's default, or English (NF-012, ADR-0240), chosen once
//! at the start (`language.rs`) and said through `words.rs`. Comments,
//! identifiers and log output stay English.
//!
//! # It translates, the service does not
//!
//! The service reports language-neutral codes - `no_mainboard_chip`,
//! `driver_unavailable` - and every surface that shows them to a person turns
//! them into words. This is one of those surfaces. A code with no words for
//! it is printed as it stands rather than swallowed: an unfamiliar code is
//! still information.

/// Writes one line to standard output, as `println!` would.
///
/// Not `println!`: that panics when the output cannot be written, and the
/// ordinary way for that to happen is somebody piping into a pager and
/// leaving it - `hwcockpit config | more`, then `q`. That is the reader
/// having had enough, not a failure, and it ends the program quietly. See
/// [`line()`].
macro_rules! say {
    () => {
        $crate::line(::std::format_args!(""))
    };
    ($($argument:tt)*) => {
        $crate::line(::std::format_args!($($argument)*))
    };
}

mod asus_fans;
mod calibrate;
mod config;
mod connection;
mod consent;
mod driver;
mod embedded;
mod event_log;
mod external;
mod files;
mod floor;
mod full_speed;
mod history;
mod identify;
mod language;
mod log_level;
mod prove;
mod refresh;
mod report;
mod service;
mod smu;
mod window;
mod words;

use std::time::Duration;

use hwcockpit_ipc::{Client, ClientError, HelloResult, Transport};
use hwcockpit_ipc::{Frame, Layout, SystemInfo, SystemStatus};
use hwcockpit_platform::service::{Stopping, on_console_stop};
use hwcockpit_platform::userlog;
use serde_json::json;

use connection::{ANSWER_WITHIN, Pipe, Problem, open};
use words::{Label, labelled, speech};

// The exit codes, from where the interface reads them too.
use hwcockpit_ipc::exit_code::{FAILED, MISUSE, OK, UNREACHABLE};

/// The line [`say!`] writes.
///
/// A reader that has gone away ends the program with [`OK`]: what it wanted
/// it has. Any other failure to write ends it with [`FAILED`] - there is
/// nowhere left to say why, and carrying on would only fail again at the
/// next line.
#[expect(
    clippy::exit,
    reason = "called from every `say!`, which has nowhere to hand a failure back to: a line that cannot be written ends the command line on the spot, with the code above"
)]
pub(crate) fn line(text: std::fmt::Arguments<'_>) {
    use std::io::Write;

    if let Err(error) = writeln!(std::io::stdout().lock(), "{text}") {
        std::process::exit(if error.kind() == std::io::ErrorKind::BrokenPipe {
            OK
        } else {
            FAILED
        });
    }
}

/// Has a panic said on the error output and written to the command line's log,
/// in place of the standard hook (the log decided on 2026-11-11).
///
/// The standard hook said a panic on the error output already, but without
/// a backtrace unless `RUST_BACKTRACE` was set, which nobody who meets the
/// panic has. This says that it is a fault of the program, then the message,
/// the place and a backtrace, as the service and the window write theirs to
/// their logs - and writes the same to the log, at `error`: a run the window
/// started elevated has an error output nobody sees. The exit code stays
/// the one a panic ends with, 101, which the window's elevated runs read as
/// a failure (`answer_of` in `crates/hwcockpit-ui/src/control.rs`).
fn report_panics() {
    std::panic::set_hook(Box::new(|info| {
        let (what, at) = userlog::panic_parts(info);
        let backtrace = std::backtrace::Backtrace::force_capture();
        tracing::error!(
            at = %at,
            backtrace = %backtrace,
            "the command line panicked: {what}"
        );
        panic_report(&mut std::io::stderr().lock(), &what, &at, &backtrace);
    }));
}

/// The name the log gives a first argument that is no command `main` knows, in
/// place of the argument itself: it is said to the person as typed, and may be
/// a path or an account, as any other argument may.
const UNKNOWN_COMMAND: &str = "unknown";

/// Has a command that did not succeed written to the log, at `warn`: the
/// command's name and its exit code, not its arguments, which may name
/// files and accounts - nor a first argument that is no command, which
/// `main` hands over as [`UNKNOWN_COMMAND`]. What went wrong in words the
/// error output has already said.
fn log_the_end(command: Option<&str>, code: i32) {
    if code != OK {
        tracing::warn!(
            command = command.unwrap_or("none"),
            code,
            "the command did not succeed"
        );
    }
}

/// What [`report_panics`] writes to `out`. Nothing it fails to write is
/// said: a hook that panicked a second time would end the process on the
/// spot.
fn panic_report(
    out: &mut dyn std::io::Write,
    what: &str,
    at: &str,
    backtrace: &dyn std::fmt::Display,
) {
    let _ = writeln!(
        out,
        "{}\n\
         the command line panicked at {at}: {what}\n\
         backtrace:\n{backtrace}",
        speech().internal_error()
    );
}

#[expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and slice patterns when this is next worked on"
)]
fn main() {
    // First, before anything can load a library: the interface starts this
    // elevated for what only `manage` may do, and a DLL beside the working
    // directory or on a path the user can write to would then be loaded with
    // those rights. Not fatal: a process that could not narrow its search is no
    // worse off than every build before this one, and there is no log here to
    // say it to.
    let _ = hwcockpit_platform::restrict_dll_search();
    // The command line's own log, `cli.<date>.log` beside the window's
    // (`hwcockpit_platform::userlog`); without one it carries on, as the
    // window does. Never on the error output as well: that is where the
    // command line speaks to the person.
    let _ = userlog::install(userlog::COMMAND_LINE, false);
    // The language, before the first word: the one of `HWCOCKPIT_LANG`, else
    // the window's (ADR-0240).
    words::speak(language::at_start());
    report_panics();

    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let command = arguments.first().map(String::as_str);
    let mut logged = command;

    let code = match command {
        Some("status") => bare(&arguments[1..], || run(status)),
        Some("sensors") => match &arguments[1..] {
            [] => run(sensors),
            [verb] if verb == "refresh" => run(refresh::refresh),
            [verb] => {
                eprintln!("{}", speech().unknown_subcommand(verb, &["refresh"]));
                MISUSE
            }
            [_, extra, ..] => {
                eprintln!("{}", speech().extra_argument(extra));
                MISUSE
            }
        },
        Some("watch") => bare(&arguments[1..], || run(watch)),
        Some("config") => match config::parse(&arguments[1..]) {
            Ok(asked) => run(|client, greeting| config::run(client, greeting, &asked)),
            Err(sentence) => {
                eprintln!("{sentence}");
                MISUSE
            }
        },
        Some("calibrate") => asked(calibrate::parse(&arguments[1..]), |asked| {
            run(|client, _greeting| calibrate::calibrate(client, &asked))
        }),
        // `verlauf` is the German word it took until 2026-10-21, still read
        // and no longer shown.
        Some("history" | "verlauf") => match history::parse(&arguments[1..]) {
            Ok(asked) => run(|client, greeting| history::run(client, greeting, &asked)),
            Err(sentence) => {
                eprintln!("{sentence}");
                MISUSE
            }
        },
        Some("identify") => asked(identify::parse(&arguments[1..]), |control| {
            run(|client, _greeting| identify::identify(client, &control))
        }),
        Some("consent") => asked(consent::parse(&arguments[1..]), |asked| {
            run(|client, _greeting| consent::give(client, &asked))
        }),
        // One field of one output that holds its floor, which the window
        // runs elevated for what takes `manage` (ADR-0263).
        Some("floor") => asked(floor::parse(&arguments[1..]), |asked| {
            run(|client, _greeting| floor::run(client, &asked))
        }),
        Some("external") => asked(external::parse(&arguments[1..]), |asked| {
            run(|client, greeting| external::run(client, greeting, &asked))
        }),
        Some("prove") => asked(calibrate::parse(&arguments[1..]), |asked| {
            run(|client, _greeting| prove::prove(client, &asked))
        }),
        // The way out of a run whose saved state could not be read, as the
        // window's band offers it (ADR-0223).
        Some("full-speed") => bare(&arguments[1..], || run(full_speed::run)),
        Some("event-log") => asked(event_log::parse(&arguments[1..]), |wanted| {
            run(|client, greeting| event_log::run(client, greeting, wanted))
        }),
        Some("embedded-controller") => asked(embedded::parse(&arguments[1..]), |wanted| {
            run(|client, greeting| embedded::run(client, greeting, wanted))
        }),
        Some("smu-table") => asked(smu::parse(&arguments[1..]), |wanted| {
            run(|client, greeting| smu::run(client, greeting, wanted))
        }),
        Some("asus-fans") => asked(asus_fans::parse(&arguments[1..]), |wanted| {
            run(|client, greeting| asus_fans::run(client, greeting, wanted))
        }),
        Some("report") => report::command(&arguments[1..]),
        Some("log-level") => asked(log_level::parse(&arguments[1..]), |wanted| {
            run(|client, greeting| log_level::run(client, greeting, wanted))
        }),
        // Neither of these goes through the service: stopping it is Windows'
        // business, and the window belongs to the person (ADR-0027).
        Some("service") => match service::parse(&arguments[1..]) {
            Ok(asked) => service::run(asked),
            Err(sentence) => {
                eprintln!("{sentence}");
                MISUSE
            }
        },
        // Not through the service either: the package is installed by its own
        // setup, and the service is restarted through Windows (ADR-0013).
        Some("driver") => driver::command(&arguments[1..]),
        Some("window") => match window::parse(&arguments[1..]) {
            Ok(asked) => window::run(asked),
            Err(sentence) => {
                eprintln!("{sentence}");
                MISUSE
            }
        },
        Some("version") => match &arguments[1..] {
            [plain, rest @ ..] if plain == "--plain" => bare(rest, version_plain),
            rest => bare(rest, version),
        },
        Some("help" | "--help" | "-h") | None => {
            usage();
            OK
        }
        Some(unknown) => unknown_command(unknown, &mut logged),
    };

    log_the_end(logged, code);
    if code != OK {
        std::process::exit(code);
    }
}

/// Says that `word` is no command this program knows, with the usage, and
/// has the end logged as [`UNKNOWN_COMMAND`] rather than as typed.
fn unknown_command(word: &str, logged: &mut Option<&str>) -> i32 {
    *logged = Some(UNKNOWN_COMMAND);
    eprintln!("{}", speech().unknown_command(word));
    usage();
    MISUSE
}

/// Runs a command that takes no further argument, and refuses one that is
/// there, as `sensors` refuses it: a `hwcockpit status sensoren` that answered
/// with the status said nothing about the word the person meant. The other
/// commands parse their own.
fn bare(extra: &[String], command: impl FnOnce() -> i32) -> i32 {
    match extra.first() {
        Some(first) => {
            eprintln!("{}", speech().extra_argument(first));
            MISUSE
        }
        None => command(),
    }
}

/// Opens a session, runs a command with it, and turns a failure into a code.
///
/// The commands stay generic over the transport although only one exists: it
/// keeps them from reaching past the protocol into the pipe, which is the
/// separation ADR-0012 asks for.
/// Does what a command's arguments ask for, or says why they ask for nothing
/// this program knows.
fn asked<T>(parsed: Result<T, String>, then: impl FnOnce(T) -> i32) -> i32 {
    match parsed {
        Ok(asked) => then(asked),
        Err(sentence) => {
            eprintln!("{sentence}");
            MISUSE
        }
    }
}

fn run(command: impl FnOnce(&mut Client<Pipe>, &HelloResult) -> Result<(), Problem>) -> i32 {
    let (mut client, greeting) = match open() {
        Ok(session) => session,
        Err(problem) => {
            report(&problem);
            return problem_code(&problem);
        }
    };

    match command(&mut client, &greeting) {
        Ok(()) => OK,
        Err(problem) => {
            report(&problem);
            problem_code(&problem)
        }
    }
}

/// Says what went wrong, in words rather than in types.
fn report(problem: &Problem) {
    let words = speech();
    match problem {
        // The window's sentence, then what only a console can be told: the
        // command that answers the question.
        Problem::Unreachable(_) => {
            eprintln!("{}", words.unreachable());
            eprintln!("{}", words.unreachable_check());
        }
        Problem::Untrusted(trust) => {
            eprintln!("{}", words.untrusted());
            if let hwcockpit_platform::pipe::ServerTrust::Other {
                server, service, ..
            } = trust
            {
                eprintln!("{}", words.untrusted_other(*server, *service));
            } else {
                eprintln!("{}", words.untrusted_unregistered());
            }
            eprintln!("{}", words.untrusted_nothing_sent());
        }
        Problem::Conversation(ClientError::Timeout(within)) => {
            eprintln!("{}", words.timeout(*within));
        }
        Problem::Conversation(ClientError::Refused(error)) => {
            eprintln!("{}", words.refused_by_service(&words.refusal(error)));
        }
        // The English underneath goes along for a bug report; what a person
        // reads first is in their language (NF-012).
        Problem::Conversation(transport @ ClientError::Transport(_)) => {
            eprintln!("{}", words.connection_dropped());
            eprintln!("  ({transport})");
        }
        Problem::Conversation(protocol @ ClientError::Protocol(_)) => {
            eprintln!("{}", words.not_understood());
            eprintln!("  ({protocol})");
        }
        // Said already, by the command that knew what it was about.
        Problem::Failed | Problem::Ending(_) => {}
    }
}

/// The exit code a problem ends with.
fn problem_code(problem: &Problem) -> i32 {
    match problem {
        // An untrusted server counts as unreachable: the service this command
        // meant to talk to was not reached, whatever answered instead.
        Problem::Unreachable(_)
        | Problem::Untrusted(_)
        | Problem::Conversation(ClientError::Transport(_)) => UNREACHABLE,
        Problem::Conversation(_) | Problem::Failed => FAILED,
        Problem::Ending(code) => *code,
    }
}

/// `hwcockpit status` - what the service is doing.
fn status<T: Transport>(client: &mut Client<T>, greeting: &HelloResult) -> Result<(), Problem> {
    let info: SystemInfo = client.call("system.info", json!({}), ANSWER_WITHIN)?;
    let state: SystemStatus = client.call("system.status", json!({}), ANSWER_WITHIN)?;
    // What an emergency is, is the service's to decide (ADR-0139): the rule
    // holding at least one output at 100 %. A service from before 2026-10-12
    // says "emergency" and raises its alarm whenever the rule holds; its
    // status is read here as this build means it, so that every line below
    // says of such a service what the window says of it.
    let state = state.with_the_emergency_decided();

    let words = speech();
    say!("HardwareCockpit {}", env!("CARGO_PKG_VERSION"));
    fact(
        Label::Service,
        words.connected(&info.service, info.protocol),
    );
    fact(
        Label::SignedIn,
        format!("{} ({})", greeting.user, words.rights(&greeting.rights)),
    );
    fact(Label::Regulation, words.regulating(&state));
    // A configuration the service cannot write, damaged or of a newer
    // version (ADR-0062, ADR-0231): the reason nothing is regulated, so it
    // stands right under the line that says so.
    if let Some(sealed) = words.config_sealed(&state) {
        fact(Label::Configuration, sealed);
    }
    // Said where the regulation is, because it is the reason the mainboard's
    // fans are not regulated and its values missing (ADR-0083). One line for
    // all the sources another program holds, as the window's band names them
    // in one sentence; a line a source until 2026-10-12.
    if !state.busy.is_empty() {
        fact(Label::BusBusy, words.bus_busy(&state.busy));
    }
    // The outputs given up on after their writes kept failing (ADR-0223), and
    // every output at full on request in a run whose state file could not be
    // read: the status's two fields of that ADR.
    if !state.undriveable.is_empty() {
        fact(Label::Undriveable, words.undriveable(&state.undriveable));
    }
    if state.all_full {
        fact(Label::AllFull, words.all_full());
    }
    // The outputs the board keeps until they are calibrated (ADR-0173): without
    // the line a fan that is not regulated looks like a fault. The outputs
    // nothing writes until somebody agreed (ADR-0173), and the command that
    // agrees.
    if !state.awaiting_consent.is_empty() {
        fact(
            Label::Waiting,
            words.awaiting_consent(&state.awaiting_consent),
        );
    }
    // The outputs nothing can check beforehand - a pump, or one without a
    // speed signal - on a chip no proof has passed on here, which wait for a
    // consent of their own (ADR-0252), and the command that gives it.
    if !state.uncheckable.is_empty() {
        fact(Label::Waiting, words.uncheckable(&state.uncheckable));
    }
    // The outputs of a USB device that wait for its proof run (ADR-0182): the
    // device keeps them meanwhile.
    if !state.unproven.is_empty() {
        fact(Label::ProveFirst, words.unproven(&state.unproven));
    }
    // The temperatures a curve follows that stand still (ADR-0212): a fan
    // that does not speed up has its reason here.
    if !state.frozen.is_empty() {
        fact(Label::StandingStill, words.frozen(&state.frozen));
    }
    if !state.unchecked.is_empty() {
        fact(Label::CalibrateFirst, words.unchecked(&state.unchecked));
    }
    if let Some(profile) = &state.active_profile {
        fact(Label::Profile, profile);
    }
    fact(Label::Uptime, words::duration(state.uptime_s));
    fact(Label::Cycles, state.cycles);
    fact(Label::Driver, words.driver(&info.driver));
    // Read once by the service at its start (ADR-0210); absent from a
    // service before 2026-10-25.
    if let Some(windows) = &info.windows {
        fact(Label::Windows, words.windows(windows));
    }

    if info.chips.is_empty() {
        fact(Label::Chips, words.no_chip());
    } else {
        for chip in &info.chips {
            fact(
                Label::Chip,
                format!(
                    "{} ({}, {})",
                    chip.model,
                    chip.prefix,
                    words.writable(chip.writable)
                ),
            );
        }
    }

    if let Some(processor) = &info.processor {
        fact(Label::Processor, words.processor(processor));
    }
    for graphics in &info.graphics {
        fact(Label::Graphics, words.graphics(graphics));
    }
    // The thresholds - and, while the rule holds with nothing to move, the
    // state in front of them: that is no emergency, so the line "Regelung"
    // above does not say it, and this one does (ADR-0139).
    match &info.emergency {
        Some(rule) => fact(Label::Rule, words.rule(rule, &state)),
        None => fact(Label::Rule, words.rule_unarmed()),
    }

    // The service's alarm list (ADR-0105): the same one every window reads,
    // in the order the window's list shows it. After the rule and before the
    // warnings, as in the list under the window's light.
    fact(Label::Alarms, words.alarm_counts(&state.alarms));
    let now = now_ms();
    for alarm in words::ordered(&state.alarms) {
        fact(Label::Alarm, words.alarm(alarm, now));
    }

    for warning in &info.warnings {
        fact(Label::Note, words.warning(warning));
    }
    Ok(())
}

/// One line of `hwcockpit status`: its label in the column, then what it
/// says.
fn fact(label: Label, said: impl std::fmt::Display) {
    say!("{}{said}", labelled(label));
}

/// This machine's clock, in milliseconds since the Unix epoch - the clock the
/// service stamps an alarm with. Nought for a clock set before 1970, which
/// makes every span read as nought rather than fail.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// `hwcockpit sensors` - one reading of everything.
fn sensors<T: Transport>(client: &mut Client<T>, _greeting: &HelloResult) -> Result<(), Problem> {
    one_reading(client, ANSWER_WITHIN)
}

/// What [`sensors`] does, with the wait for the frame as a parameter.
///
/// A wait that ends without a frame ends with [`FAILED`], not with nought: the
/// reading asked for did not come, and a script reading the exit code would
/// otherwise take the empty output for a machine without sensors
/// (`crates/hwcockpit-ipc/src/exit_code.rs`).
fn one_reading<T: Transport>(client: &mut Client<T>, within: Duration) -> Result<(), Problem> {
    let layout: Layout = client.call("sensors.subscribe", json!({}), ANSWER_WITHIN)?;
    let words = speech();
    let Some(frame) = next_frame(client, within)? else {
        eprintln!("{}", words.no_reading());
        return Err(Problem::Failed);
    };

    say!(
        "{:<28} {:<18} {:>12}",
        words.column_id(),
        words.column_name(),
        words.column_value()
    );
    for (index, sensor) in layout.sensors.iter().enumerate() {
        say!(
            "{:<28} {:<18} {:>12}",
            sensor.id,
            sensor.name,
            words::shown(&frame, index, &sensor.kind)
        );
    }
    if words::any_stale(&frame) {
        say!("{}", words.stale_legend());
    }

    if !layout.controls.is_empty() {
        say!();
        say!(
            "{:<28} {:<18} {:>12}",
            words.output(),
            words.column_name(),
            words.column_duty()
        );
        for (index, control) in layout.controls.iter().enumerate() {
            let applied = frame.c.get(index);
            say!(
                "{:<28} {:<18} {:>12}",
                control.id,
                control.name,
                applied.map_or_else(
                    || "–".to_owned(),
                    // The reason is worded by the duty and by the output it
                    // came with: who has an output HardwareCockpit does not drive
                    // is read off its identifier (`words::reason`).
                    |(duty, reason)| {
                        let why = words.reason(reason, *duty, &control.id);
                        match duty {
                            Some(duty) => format!("{duty:.0} % ({why})"),
                            None => why,
                        }
                    }
                )
            );
        }
    }
    Ok(())
}

/// How often `watch` says it is still there while it only listens.
///
/// The service closes a connection that has asked nothing for a minute
/// (ADR-0061; `IDLE_WITHIN` in `crates/hwcockpitd/src/ipc/session.rs`), and the
/// frames it pushes are not questions. Until 2026-11-13 `watch` ended after
/// that minute with a broken connection instead of at Ctrl+C. A third of the
/// minute, as the commands holding a lease ping well inside theirs
/// (`calibrate.rs`).
const WATCH_PING_EVERY: Duration = Duration::from_secs(20);

// Well inside the service's minute, with room for a slow answer.
const _: () = assert!(WATCH_PING_EVERY.as_secs() * 2 < 60);

/// `hwcockpit watch` - the frames as they arrive, until Ctrl+C.
fn watch<T: Transport>(client: &mut Client<T>, _greeting: &HelloResult) -> Result<(), Problem> {
    let layout: Layout = client.call("sensors.subscribe", json!({}), ANSWER_WITHIN)?;

    let stopping = Stopping::new();
    let words = speech();
    if on_console_stop(&stopping).is_err() {
        eprintln!("{}", words.ctrl_c_hard());
    }

    say!("{:<6}  {}", words.cycle(), words::header(&layout));
    follow(client, &layout, || stopping.asked(), WATCH_PING_EVERY)
}

/// The rows of `watch` until `stop` says so, and a ping whenever nothing has
/// been asked for `ping_every`.
fn follow<T: Transport>(
    client: &mut Client<T>,
    layout: &Layout,
    stop: impl Fn() -> bool,
    ping_every: Duration,
) -> Result<(), Problem> {
    let words = speech();
    let mut last_word = std::time::Instant::now();
    while !stop() {
        if last_word.elapsed() >= ping_every {
            let _: serde_json::Value = client.call("session.ping", json!({}), ANSWER_WITHIN)?;
            last_word = std::time::Instant::now();
        }
        let Some(frame) = next_frame(client, Duration::from_millis(500))? else {
            continue;
        };
        if frame.layout != layout.layout {
            // The hardware changed under the CLI. Reading the values against the
            // old order would put the wrong number under the wrong name.
            say!("{}", words.hardware_changed());
            return Ok(());
        }
        say!("{:>6}  {}", frame.seq, words::row(&frame, layout));
    }
    Ok(())
}

/// Waits for the next sensor frame, up to `within`.
///
/// Whatever else arrives meanwhile is passed over, not taken for the end of the
/// wait: a `config.changed` just after subscribing used to make `hwcockpit
/// sensors` say the service had delivered no reading, while the frame was on
/// its way.
///
/// A frame this build cannot read is passed over as well, and written to the
/// log at `debug`: until then nothing said why a service that sent frames had
/// delivered no reading.
fn next_frame<T: Transport>(
    client: &mut Client<T>,
    within: Duration,
) -> Result<Option<Frame>, Problem> {
    let deadline = std::time::Instant::now() + within;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let Some(notification) = client.next_notification(left)? else {
            return Ok(None);
        };
        if notification.method == "sensors.frame" {
            match serde_json::from_value(notification.params) {
                Ok(frame) => return Ok(Some(frame)),
                Err(error) => tracing::debug!(%error, "a sensor frame could not be read"),
            }
        }
        if left.is_zero() {
            return Ok(None);
        }
    }
}

/// `hwcockpit version --plain` - this build and nothing else, one fact a
/// line, for a program to read (ADR-0128).
///
/// The window asks this of the command line beside it, to say on the
/// info page which build that is. So it opens no pipe and waits for nobody:
/// three strings the compiler put here, and no word of any language between
/// them that a later wording - or `HWCOCKPIT_LANG` - could move.
fn version_plain() -> i32 {
    say!("version={}", env!("CARGO_PKG_VERSION"));
    say!("commit={}", env!("HWCOCKPIT_COMMIT"));
    say!("committed={}", env!("HWCOCKPIT_COMMITTED"));
    OK
}

/// `hwcockpit version` - this build, and the service if it answers.
fn version() -> i32 {
    let words = speech();
    say!("hwcockpit {}", env!("CARGO_PKG_VERSION"));
    say!(
        "{}",
        words.build(env!("HWCOCKPIT_COMMIT"), env!("HWCOCKPIT_COMMITTED"))
    );
    say!(
        "{} {}",
        words.protocol_version(),
        hwcockpit_ipc::PROTOCOL_VERSION
    );

    if let Ok((_, greeting)) = open() {
        say!(
            "{}",
            words.service_version(&greeting.server, greeting.protocol)
        );
    } else {
        // Not a failure: asking for the version of a service that is not
        // running is a fair question with a fair answer.
        say!("{}", words.service_unreachable_short());
    }
    OK
}

/// Prints the available commands.
///
/// The name in the first line is the installed one, `hwcockpit-cli`, and not
/// the one Cargo gives this binary (ADR-0096). Whoever reads this has run an
/// installed program and typed a name; the name they typed is the one the
/// sidecar carries. In a checkout the file is `hwcockpit.exe` and the line is a
/// word out, which is the smaller of the two wrongs - and `cargo run -p
/// hwcockpit -- status` is how AGENTS.md says to run it there anyway, where no
/// file name appears at all.
///
/// Every word a command takes is shown in English, since 2026-10-21; the
/// German words some of them took before are still read, and not shown
/// here. What the lines say about the words is in the language spoken
/// (NF-012, ADR-0240; the lines are `usage` in `words/de.rs` and
/// `words/en.rs`).
fn usage() {
    for line in usage_lines() {
        say!("{line}");
    }
}

/// The lines [`usage`] prints: the command, then what it does, indented.
fn usage_lines() -> Vec<String> {
    speech().usage()
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::io::ErrorKind;

    /// What a test's log is written to.
    #[derive(Clone, Default)]
    struct Kept(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Kept {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// A command that did not succeed is a line of the log at the default
    /// level, with its name and code and nothing of its arguments; one that
    /// did is none (decided on 2026-11-11).
    #[test]
    fn a_command_that_failed_is_a_line_of_the_log() {
        use tracing_subscriber::layer::SubscriberExt;

        let kept = Kept::default();
        let writer = kept.clone();
        let subscriber = tracing_subscriber::registry()
            .with(tracing_subscriber::EnvFilter::new(userlog::DEFAULT_LEVEL))
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(move || writer.clone())
                    .with_ansi(false),
            );
        tracing::subscriber::with_default(subscriber, || {
            log_the_end(Some("status"), OK);
            log_the_end(Some("config"), UNREACHABLE);
        });
        let text = String::from_utf8(
            kept.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone(),
        )
        .expect("text");
        assert!(text.contains("WARN"), "{text}");
        assert!(text.contains("command=\"config\""), "{text}");
        assert!(text.contains(&format!("code={UNREACHABLE}")), "{text}");
        assert!(!text.contains("status"), "{text}");
    }

    /// A first argument that is no command ends as wrong usage and is handed to
    /// the log as `unknown`, not as typed.
    #[test]
    fn a_first_argument_that_is_no_command_is_logged_as_unknown() {
        let mut logged = Some(r"D:\Konten\beispiel-konto.json");
        assert_eq!(
            unknown_command("D:\\Konten\\beispiel-konto.json", &mut logged),
            MISUSE
        );
        assert_eq!(logged, Some("unknown"));
    }

    /// A panic is said as a fault of the program, with its message, its place
    /// and the backtrace, on the error output.
    #[test]
    fn a_panic_is_said_with_its_place_and_backtrace() {
        let mut out = Vec::new();
        panic_report(
            &mut out,
            "index out of bounds",
            r"crates\hwcockpit\src\config.rs:12:5",
            &"   0: hwcockpit::config::run",
        );
        let text = String::from_utf8(out).expect("text");
        assert!(text.starts_with("Interner Fehler im Programm"), "{text}");
        assert!(
            text.contains(
                r"the command line panicked at crates\hwcockpit\src\config.rs:12:5: index out of bounds"
            ),
            "{text}"
        );
        assert!(
            text.contains("backtrace:\n   0: hwcockpit::config::run"),
            "{text}"
        );
    }

    /// A command that takes nothing more refuses what is there, rather than
    /// running and passing it over.
    #[test]
    fn an_argument_a_command_does_not_take_is_refused() {
        assert_eq!(bare(&[], || OK), OK);
        assert_eq!(bare(&["extra".to_owned()], || OK), MISUSE);
    }

    use hwcockpit_ipc::{Notification, encode};
    use serde_json::json;

    use super::*;

    /// Windows has two codes for "the reader has gone", and [`line`] rests on
    /// both of them reading as [`ErrorKind::BrokenPipe`].
    ///
    /// 109 is `ERROR_BROKEN_PIPE`, the one a pipe gives whose far end is
    /// closed. 232 is `ERROR_NO_DATA`, "Die Pipe wird gerade geschlossen",
    /// which is what a write gets while the close is still going through - it
    /// is the one seen in the wild (2026-10-04, a full test run).
    ///
    /// This is a fact about the standard library and not about this program,
    /// and that is why it is written down: [`line`] has one branch for the
    /// reader leaving and another for everything else, and if the mapping ever
    /// moved, a pager closed early would start ending with [`FAILED`] and the
    /// branch that is right would look like the branch that is wrong.
    #[test]
    fn a_departed_reader_reads_as_a_broken_pipe() {
        for raw in [109, 232] {
            assert_eq!(
                std::io::Error::from_raw_os_error(raw).kind(),
                ErrorKind::BrokenPipe,
                "os error {raw}"
            );
        }
    }

    /// Anything else is a failure to write and not a reader with enough.
    ///
    /// The other half of the same branch: a redirection to a full disk or to a
    /// handle this process may not write is not somebody closing a pager, and
    /// ending with 0 there would say the output was delivered.
    #[test]
    fn every_other_failure_is_not_a_departed_reader() {
        for raw in [5, 28, 32] {
            assert_ne!(
                std::io::Error::from_raw_os_error(raw).kind(),
                ErrorKind::BrokenPipe,
                "os error {raw}"
            );
        }
    }

    /// The help names every word a command takes in English, and none of the
    /// German words still read beside them (2026-10-21).
    #[test]
    fn the_help_shows_only_the_english_words() {
        let lines = usage_lines();
        let commands: Vec<&String> = lines
            .iter()
            .filter(|line| line.starts_with("  ") && !line.starts_with("    "))
            .collect();
        for german in [
            "ein|aus",
            "fehler",
            "warnung",
            "ausführlich",
            "automatisch",
            "manuell",
            "deaktiviert",
            "verlauf",
            "exportieren",
            "prüfen",
            "bericht",
        ] {
            for line in &commands {
                assert!(!line.to_lowercase().contains(german), "{german}: {line}");
            }
        }
        for english in [
            "  log-level [error|warn|info|debug]",
            "  event-log [on|off]",
            "  asus-fans [on|off]",
            "  service start-type automatic|manual|disabled",
            "  report [<Datei>]",
            "  report --detailed [--load] [--firmware] [--registers] [--seconds <N>] [<Datei>]",
            "  full-speed",
            "  config backups",
        ] {
            assert!(lines.iter().any(|line| line == english), "{english}");
        }
    }

    /// The German words go on being read, so that calls written before
    /// 2026-10-21 still work.
    #[test]
    fn the_german_words_are_still_read() {
        let words =
            |line: &str| -> Vec<String> { line.split_whitespace().map(str::to_owned).collect() };
        assert_eq!(event_log::parse(&words("ein")), Ok(Some(true)));
        assert_eq!(asus_fans::parse(&words("aus")), Ok(Some(false)));
        assert_eq!(
            log_level::parse(&words("ausführlich")),
            Ok(Some(hwcockpit_config::LogLevel::Debug))
        );
        assert!(service::parse(&words("start-type deaktiviert")).is_ok());
        assert!(config::parse(&words("prüfen a.json")).is_ok());
        assert!(history::parse(&words("exportieren a.csv")).is_ok());
    }

    /// A service that says what the test queued, one message a read.
    #[derive(Debug, Default)]
    struct Script(VecDeque<Vec<u8>>);

    impl Script {
        fn will_send(&mut self, notification: &Notification) {
            let payload = serde_json::to_vec(notification).expect("serialise");
            self.0.push_back(encode(&payload).expect("encode"));
        }
    }

    impl Transport for Script {
        fn send(&self, _bytes: &[u8]) -> Result<(), std::io::Error> {
            Ok(())
        }

        fn receive(&mut self, out: &mut Vec<u8>) -> Result<usize, std::io::Error> {
            Ok(self.0.pop_front().map_or(0, |frame| {
                out.extend_from_slice(&frame);
                frame.len()
            }))
        }
    }

    /// Another notification before the frame is passed over, not taken for the
    /// end of the wait.
    #[test]
    fn a_frame_after_another_notification_is_still_the_answer() {
        let mut script = Script::default();
        script.will_send(&Notification::new(
            "config.changed",
            json!({ "revision": 4 }),
        ));
        script.will_send(&Notification::new(
            "sensors.frame",
            json!({ "seq": 9, "t": 1, "layout": 1, "s": [40.5], "c": [] }),
        ));
        let mut client = Client::new(script);

        let frame = next_frame(&mut client, Duration::from_secs(2))
            .expect("no failure")
            .expect("the frame that came second");
        assert_eq!(frame.seq, 9);
    }

    /// A reading that does not come is a failure, not an empty answer with
    /// nought - and a frame that cannot be read is no frame, said in the log at
    /// `debug` rather than passed over in silence.
    #[test]
    fn a_reading_that_does_not_come_is_a_failure() {
        use tracing_subscriber::layer::SubscriberExt;

        let layout = hwcockpit_ipc::Response::ok(
            Some(hwcockpit_ipc::Id::Number(1)),
            json!({ "layout": 1, "sensors": [], "controls": [] }),
        );
        let unreadable = Notification::new("sensors.frame", json!({ "seq": "nine" }));
        let mut service = Answering::default();
        for message in [
            serde_json::to_vec(&layout).expect("serialise"),
            serde_json::to_vec(&unreadable).expect("serialise"),
        ] {
            service.queued.push_back(encode(&message).expect("encode"));
        }
        let mut client = Client::new(service);

        let kept = Kept::default();
        let writer = kept.clone();
        let subscriber = tracing_subscriber::registry()
            .with(tracing_subscriber::EnvFilter::new("debug"))
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(move || writer.clone())
                    .with_ansi(false),
            );
        let answer = tracing::subscriber::with_default(subscriber, || {
            one_reading(&mut client, Duration::from_millis(200))
        });

        assert!(matches!(answer, Err(Problem::Failed)), "{answer:?}");
        assert_eq!(problem_code(&Problem::Failed), FAILED);
        let text = String::from_utf8(
            kept.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone(),
        )
        .expect("text");
        assert!(text.contains("a sensor frame could not be read"), "{text}");
    }

    /// A service that answers what the test queued and keeps the methods it
    /// was asked.
    #[derive(Debug, Default)]
    struct Answering {
        queued: VecDeque<Vec<u8>>,
        asked: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Transport for Answering {
        fn send(&self, bytes: &[u8]) -> Result<(), std::io::Error> {
            let request: hwcockpit_ipc::Request =
                serde_json::from_slice(bytes.get(4..).unwrap_or_default()).expect("a request");
            self.asked
                .lock()
                .expect("not poisoned")
                .push(request.method);
            Ok(())
        }

        fn receive(&mut self, out: &mut Vec<u8>) -> Result<usize, std::io::Error> {
            Ok(self.queued.pop_front().map_or(0, |frame| {
                out.extend_from_slice(&frame);
                frame.len()
            }))
        }
    }

    /// `watch` only listens, and the service closes a connection that has asked
    /// nothing for a minute - so it pings in between, and a ping it sends is
    /// answered before it goes on listening.
    #[test]
    fn watching_pings_while_it_only_listens() {
        let answer = hwcockpit_ipc::Response::ok(Some(hwcockpit_ipc::Id::Number(1)), json!({}));
        let mut service = Answering::default();
        service
            .queued
            .push_back(encode(&serde_json::to_vec(&answer).expect("serialise")).expect("encode"));
        let asked = std::sync::Arc::clone(&service.asked);
        let mut client = Client::new(service);
        let layout: Layout = serde_json::from_value(json!({
            "layout": 1, "sensors": [], "controls": []
        }))
        .expect("a layout");

        let passes = std::cell::Cell::new(0);
        let stop = || {
            passes.set(passes.get() + 1);
            passes.get() > 1
        };
        follow(&mut client, &layout, stop, Duration::ZERO).expect("no failure");

        assert_eq!(*asked.lock().expect("not poisoned"), ["session.ping"]);
    }
}
