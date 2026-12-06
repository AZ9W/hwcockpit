// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![forbid(unsafe_code)]
// No index or slice that can panic in the service path (AGENTS.md, rule 5):
// `get`, iterators and checked splits instead. Tests may index; `clippy.toml`
// allows it there.
#![warn(clippy::indexing_slicing)]
//! HardwareCockpit service.
//!
//! Runs as a Windows service under LocalSystem and is the only process that
//! writes to hardware (ADR-0005). It owns the control loop, the watchdog and
//! the IPC server.
//!
//! # Status
//!
//! The lifecycle, the control loop, the watchdog and the IPC server are here.
//! The loop follows the stored configuration (`settings`), which a client
//! changes over the protocol and which takes effect on the next cycle.

/// The service will not build without unwinding (ADR-0052).
///
/// Two of the three layers that get a fan back to its firmware after a panic
/// need it: the control loop catching its own panic, and the watchdog acting
/// once the dropped guard has freed the lock. With `panic = "abort"` neither
/// exists, and the comments that describe them become promises the build has
/// removed - which is how this was missed for as long as it was.
///
/// A test cannot stand guard here, because Cargo always builds tests with
/// unwinding. So the compiler does.
#[cfg(not(panic = "unwind"))]
compile_error!(
    "hwcockpitd needs `panic = \"unwind\"`: the control loop catches its own \
     panic and hands every control back before it ends (ADR-0052). Building \
     with `abort` would leave the fans on their last duty until the service is \
     restarted."
);

use crate::control::places::{places_from, write_down_places, write_places_beside_the_loop};
use crate::control::{
    Regulating, merged, regulate_catching_a_panic, watch_the_loop, watch_the_start,
};
use crate::eventlog::{Event, report};
use crate::startup::{
    Devices, Opened, backends_with, open_coolers_alone, open_devices, open_mainboard,
    report_elevation, report_first_reading, report_privileges, start_hardware,
};
use anyhow::Result;
use calibrating::Desk;
use history::Recorder;
use hwcockpit_engine::backend::Inventory;
use hwcockpit_engine::calibration::{
    Calibration, Settings as CalibrationSettings, Step as CalibrationStep,
};
use hwcockpit_engine::model::{Duty, SensorKind, Step};
use hwcockpit_engine::{CustomSensors, Readings};
use hwcockpit_platform::power::{PowerEvent, PowerHandler};
use hwcockpit_platform::run_lock::{self, Before, Taken};
use hwcockpit_platform::service::{ServiceError, Stopping};
use ipc::{Board, Rescan};
use machine::Shared;
use restore::Store;
use settings::Settings;
use std::sync::Arc;
use tracing::{error, info, warn};
use watchdog::Heartbeat;

mod alarms;
mod amd;
mod battery;
mod calibrating;
mod control;
mod cpu;
mod diagnose;
mod embedded;
mod emergency;
mod eventlog;
mod exit;
mod external;
mod folders;
mod gpu;
mod graphics;
mod hardware;
mod history;
mod install;
mod ipc;
mod logbuffer;
mod logging;
mod machine;
mod measure;
mod memory;
mod network;
mod notebook_fans;
mod npu;
mod nvidia;
mod panic;
mod places;
mod power_plan;
mod proven;
mod proving;
mod recovery;
mod restore;
mod settings;
mod slots;
mod smu;
mod startup;
mod storage;
mod telemetry;
#[cfg(test)]
mod testing;
mod throttle;
mod usb;
mod watchdog;

/// What `main` sets before anything else can load a library, kept until
/// there is a log to say it in.
struct Hardened {
    /// The DLL search path narrowed to System32 (ADR-0249).
    dll_search: Result<(), hwcockpit_platform::PlatformError>,
    /// Two of Windows' process mitigations (`hwcockpit_platform::mitigate` says
    /// which, and why not more).
    mitigated: Result<(), hwcockpit_platform::PlatformError>,
}

impl Hardened {
    /// Both, at once. Neither is fatal: a process without them is no worse
    /// off than every build before them, and refusing to run would turn a
    /// hardening measure into an outage.
    fn now() -> Self {
        Self {
            dll_search: hwcockpit_platform::restrict_dll_search(),
            mitigated: hwcockpit_platform::mitigate(),
        }
    }

    /// Said once there is a log, rather than where it happened, because at that
    /// point there was nowhere to say it. Worth a line either way: a hardening
    /// measure that quietly did not take hold is the kind of thing a security
    /// model should not keep claiming.
    fn say(self) {
        if let Err(error) = self.dll_search {
            warn!(problem = %error, "the DLL search path could not be narrowed");
        }
        if let Err(error) = self.mitigated {
            warn!(problem = %error, "a process mitigation could not be set");
        }
    }
}

fn main() -> Result<()> {
    // First, before anything else can load a library. Not fatal when it fails:
    // a process that could not narrow its search path is no worse off than
    // every build before this one, and refusing to run would turn a hardening
    // measure into an outage. No logging yet either - there is no log at this
    // point, and the line below would be the first thing to open a file. With
    // it, two of Windows' mitigations ([`Hardened`]).
    let hardened = Hardened::now();

    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let diagnosing = arguments.iter().any(|arg| arg == "--diagnose");
    let recovering = arguments.iter().any(|arg| arg == "--restore-only");
    let rehearsing = arguments.iter().any(|arg| arg == "--rehearse");
    let installing = arguments.iter().any(|arg| arg == "--install");
    let uninstalling = arguments.iter().any(|arg| arg == "--uninstall");
    // The installer reads what --install and --uninstall print; it wants
    // UTF-16 to show an umlaut as one (`install::for_the_installer`).
    let for_the_installer = arguments.iter().any(|arg| arg == "--utf16");
    if for_the_installer {
        install::for_the_installer();
    }
    let in_console = rehearsing || arguments.iter().any(|arg| arg == "--console");

    // One run at a time (ADR-0248): taken before the data directory is
    // touched or the configuration read, and held to the end of `main` - on
    // this thread, which is the one a mutex belongs to. A run that finds it
    // held ends here, having touched nothing; which runs take it, and how
    // long each waits, `patience_for` says - `--uninstall` takes it later,
    // once it has stopped the service (`install::uninstall`).
    let taken = patience_for(diagnosing, recovering, installing || uninstalling)
        .map(|patience| run_lock::take(run_lock::SERVICE, patience));
    let (_run, before, unlocked, squatted) = match taken {
        None => (None, None, None, None),
        Some(Ok(Taken::Ours(lock, before))) => (Some(lock), Some(before), None, None),
        Some(Ok(Taken::Held)) => {
            refuse_a_second_run(recovering, (recovering || in_console) && !for_the_installer)
        }
        // Not another run's lock: an object no run of the service made has
        // the name - another account's, one this run may not open, or not a
        // mutex at all. Turning the run away over it would let any account
        // keep the service from starting; it goes on without a lock, as
        // before ADR-0248, and says so once there is a log.
        Some(Ok(Taken::Foreign(owner))) => (None, None, None, Some(owner)),
        // Not fatal, as the DLL search path above is not: the lock could not
        // be had at all - not held by another run -, and refusing to run
        // over it would turn a safeguard into an outage. Said once there is
        // a log to say it in.
        Some(Err(problem)) => (None, None, Some(problem), None),
    };

    // The data directory is made safe before anything is written to it, the
    // log included (`folders.rs`). Not for the hardware report: it reads,
    // writes its one text file and leaves nothing behind (`support.md`).
    // Kept for the rest of the process: every writer takes its folder from
    // what this came to, and a run whose data directory could not be made
    // the service's own only reads (ADR-0221).
    let prepared = folders::keep(if diagnosing {
        folders::Prepared::default()
    } else {
        folders::prepare()
    });
    // Only the service itself has no console to write to - and the installer
    // reads its output as one text: a log line in UTF-8, with its colours,
    // in front of the UTF-16 lines made it read all of it wrongly (measured
    // 2026-10-17). What the log says still goes to its file.
    let logging = logging::init(
        (prepared.logs.as_deref(), prepared.audit.as_deref()),
        (diagnosing || recovering || in_console || installing || uninstalling)
            && !for_the_installer,
    );
    // The first thing once there is a log to say it in (ADR-0052): a panic
    // while the settings load or the devices open used to end the process with
    // no line anywhere, and a start that failed that way every time restarted
    // in a loop nobody could explain. It hands back only once the machine
    // exists (`panic::arm`, below in `serve`).
    panic::install();
    for finding in &prepared.findings {
        warn!(finding = finding.as_str(), "data directory");
    }
    hardened.say();
    if let Some(problem) = unlocked {
        warn!(
            problem = %problem,
            "the lock that keeps a second run of the service off could not be taken - this run goes on without it"
        );
    }
    // Only the log: none of the events of the Windows log is this one.
    if let Some(owner) = squatted {
        warn!(
            name = run_lock::SERVICE,
            owner = owner.as_deref().unwrap_or("unknown"),
            "the run lock's name is taken by an object HardwareCockpit did not make - the run goes on without it"
        );
    }
    if before == Some(Before::Abandoned) {
        info!(
            "the run before this one ended without letting go of its lock - it crashed, or ended on an exit code"
        );
    }

    // The detailed report (ADR-0187) is its own program as well: a minute or
    // two of readings, written to one file, and nothing left running.
    if diagnosing && measure::asked(&arguments) {
        return match measure::main(&arguments) {
            // A code of its own, which the window and the command line say in
            // words of their own: what helps is another folder, not another
            // run.
            Err(problem) if measure::misplaced(&problem) => {
                error!(problem = %problem, "the detailed report was not written");
                logging.drain();
                std::process::exit(exit::REPORT_MISPLACED)
            }
            other => other,
        };
    }

    // Diagnosis is its own program that happens to live in this binary: it
    // reports and exits, and starts nothing that would keep running.
    if diagnosing {
        return match diagnose::run() {
            Ok(path) => {
                info!(report = %path.display(), "hardware report written");
                diagnose::announce(&path);
                Ok(())
            }
            Err(error) => {
                error!(problem = %error, "could not write the report");
                Err(error)
            }
        };
    }

    // The recovery run is its own program too, and the one that has to work
    // when the service does not: after repeated failed starts, and before an
    // installer removes it (`security-model.md`, 2.2).
    if recovering {
        return run_restore_only(&logging);
    }

    // Registering is the installer's work, done here until there is one
    // (ADR-0029). Both end with an exit code a script can act on.
    if installing || uninstalling {
        let code = if installing {
            install::install()
        } else {
            install::uninstall(&logging)
        };
        // An orderly end: what is still queued for the log goes in first
        // (ADR-0235).
        logging.drain();
        if code == exit::OK {
            return Ok(());
        }
        std::process::exit(code);
    }

    if in_console {
        return run_in_console(rehearsing, &logging);
    }

    run_as_service(logging)
}

/// The name the service is registered under.
///
/// Taken from `hwcockpit-platform` rather than spelled again: the clients ask
/// the service control manager for this same name to learn which process should
/// be answering on the pipe, and two spellings of it would be a check that
/// quietly stops checking.
const SERVICE_NAME: &str = hwcockpit_platform::registration::SERVICE_NAME;

/// The pipe clients reach the service through, named where they find it too.
const PIPE_NAME: &str = hwcockpit_ipc::PIPE_NAME;

/// How long `--restore-only` waits for the lock that keeps a second run off
/// (ADR-0248) - and `--uninstall`, which hands back as it does, once it has
/// stopped the service (`install::uninstall`, decided on 2026-11-15).
///
/// A few seconds, for a run that crashed or stopped and is still on its way
/// out: the service control manager starts the recovery run once the service
/// has reported its stop, a moment before its process is gone, and a lock
/// whose holder died is handed on at once. Longer than that, and what holds
/// it is a run that regulates - which hands back itself when it stops.
const RECOVERY_PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);

/// How long a run waits for the lock that keeps a second one off
/// (ADR-0248) when it takes it first thing in `main` - or `None` where it
/// takes none there. In the order `main` tells the runs apart.
///
/// Every run that may drive or hand back a fan takes it: the service,
/// `--console` and `--rehearse` without waiting, `--restore-only` for
/// [`RECOVERY_PATIENCE`]. Three runs take none here:
///
/// - `--diagnose`, with `--measure` or without, reads, and writes its one
///   report file - nothing in the data directory and nothing to a fan. And
///   the window and the command line start it elevated beside the running
///   service (`crates/hwcockpit-ui/src/detailed.rs`,
///   `crates/hwcockpit/src/report.rs`), which the lock would turn away every
///   time.
/// - `--install` copies the programs, registers the service and starts it;
///   the service it starts takes the lock itself, and would find it held by
///   this very run.
/// - `--uninstall` takes it later, once it has stopped the service, for
///   [`RECOVERY_PATIENCE`] as `--restore-only` does: here it would find the
///   lock held by the very service it is about to stop, and turn itself
///   away (`install::uninstall`, decided on 2026-11-15).
///
/// `installer` is `--install` or `--uninstall`.
fn patience_for(
    diagnosing: bool,
    recovering: bool,
    installer: bool,
) -> Option<std::time::Duration> {
    if diagnosing {
        None
    } else if recovering {
        Some(RECOVERY_PATIENCE)
    } else if installer {
        None
    } else {
        Some(std::time::Duration::ZERO)
    }
}

/// Ends a run that found another holding the lock, before it has touched
/// anything (ADR-0248): no data directory, no configuration, no fan.
///
/// What it says goes to the console where there is one, and as
/// `already_running` to the Windows event log whatever the setting says,
/// which this run has not read - with no file: the data directory is the
/// other run's. A service says it to the service control manager as well, as
/// a stop with the code; started and gone without a word to it, the manager
/// would wait for a start that never comes.
#[expect(
    clippy::exit,
    reason = "ADR-0248: a second run ends with its own code without touching anything, its log drained just above"
)]
fn refuse_a_second_run(recovering: bool, console: bool) -> ! {
    let logging = logging::init((None, None), console);
    if recovering {
        report!(
            Event::AlreadyRunning,
            waited_s = RECOVERY_PATIENCE.as_secs(),
            "restore-only: another run of the service still holds the hardware - nothing was handed back; that run hands back itself when it stops"
        );
    } else {
        report!(
            Event::AlreadyRunning,
            "another run of the service holds the hardware - this one ends without touching anything; stop the other one first"
        );
    }
    logging.drain();
    if !recovering && !console {
        let code = exit::ALREADY_RUNNING.unsigned_abs();
        // Started by hand rather than by Windows there is no manager to
        // tell, and the exit code below is all there is.
        let _ = hwcockpit_platform::service::run(SERVICE_NAME, move |_| code);
    }
    std::process::exit(exit::ALREADY_RUNNING)
}

/// Runs under the service control manager.
///
/// The ordinary way this starts. `hwcockpit_platform::service` reports the
/// states Windows expects and turns a stop or a preshutdown into a request;
/// [`serve`] answers it between passes, never in the middle of one.
///
/// A panic in the body is a stop with code 3, the controls handed back if
/// anything was taken over (`panic::stop_on_a_panic`, ADR-0233); the log's
/// queue is not waited for then, since the lines that explain it were
/// written as they were said (ADR-0235).
fn run_as_service(logging: logging::Logging) -> Result<()> {
    match hwcockpit_platform::service::run(SERVICE_NAME, move |stopping| {
        panic::stop_on_a_panic(|| {
            let code = match serve(stopping, false, &logging) {
                Ok(()) => exit::OK.unsigned_abs(),
                Err(error) => {
                    report!(
                        Event::ServiceFailed,
                        problem = %error,
                        "the service stopped on an error"
                    );
                    // With a code, or the recovery actions never start it
                    // again.
                    exit::SERVICE_FAILED.unsigned_abs()
                }
            };
            // Before the stop is reported: from then on Windows may end the
            // process at any moment.
            logging.drain();
            code
        })
    }) {
        Ok(()) => Ok(()),
        Err(ServiceError::NotAService) => {
            // The commonest way to meet this: somebody ran the executable. A
            // hint beats a Windows error number.
            error!("started by hand rather than by Windows - use --console to run it here");
            anyhow::bail!("not started by the service control manager")
        }
        Err(error) => Err(error.into()),
    }
}

/// Runs the same work in a console window.
///
/// Ctrl+C and closing the window end it the way a service stop does, so a
/// development run leaves the hardware as it found it instead of being killed
/// with the fans still taken over. Closing the window only does so because the
/// handler waits for the word that the body is done: Windows ends the process
/// the moment it returns.
fn run_in_console(rehearsing: bool, logging: &logging::Logging) -> Result<()> {
    let stopping = Stopping::new();
    if let Err(error) = hwcockpit_platform::service::on_console_stop(&stopping) {
        warn!(problem = %error, "Ctrl+C will not stop this cleanly");
    }
    let served = serve(&stopping, rehearsing, logging);
    // Before the console handler is told: closing the window ends the process
    // the moment it returns (ADR-0235).
    logging.drain();
    hwcockpit_platform::service::console_finished();
    served
}

/// The sources whose reading a setting decides, built where the
/// configuration with their switches is known, and what each says shared
/// into the facts. None touches anything here.
fn with_switched_sources(devices: Devices, facts: &mut ipc::Facts, settings: &Settings) -> Devices {
    // The board's embedded controller (ADR-0181): looked up in its table.
    // Nothing is touched until the switch is on.
    let ec = embedded::open(facts.board.as_ref(), facts.driver.usable, settings);
    facts.embedded_controller = ec.status;
    let devices = devices.with_embedded(ec.source);
    // An ASUS notebook's fans (ADR-0185): the model looked up; the switch
    // for a model not listed is in the configuration. The interface is
    // opened and asked on the source's own thread; the start waits for
    // neither.
    let fans = notebook_fans::open(
        facts.board.as_ref(),
        notebook_fans::firmware_version(),
        settings,
    );
    facts.notebook_fans = fans.status;
    let devices = devices.with_notebook_fans(fans.source);
    // The SMU's power table (ADR-0183): offered where the firmware's memory
    // speed is known. Nothing is sent until the switch is on.
    let (devices, smu) = devices.with_smu(facts.driver.usable, &facts.memory_modules, settings);
    facts.smu = smu;
    // The sensors programs deliver themselves (ADR-0214): read from what
    // the pipe fills in, and laid out by the approvals in force.
    devices.with_external(external::ExternalSensors::new(
        facts.external.clone(),
        settings.clone(),
    ))
}

/// Everything the service does between starting and stopping.
///
/// One body for both modes, so that what runs in a console is what runs as a
/// service rather than a second version of it.
#[expect(
    clippy::too_many_lines,
    reason = "the start in the order it has to happen, each step with why it stands there; the \
              line that watches what was adopted from the moment there is a machine (ADR-0256) \
              took it past a hundred, and that order is what the tests hold `serve` to - cut \
              apart for a lint, it would stand in several functions instead of one"
)]
fn serve(stopping: &Stopping, rehearsing: bool, logging: &logging::Logging) -> Result<()> {
    // Before anything is said: the configuration decides how much of it the
    // file receives. Read later, the file stays at its default until the
    // hardware has been opened, and the lines a support request needs most -
    // the driver, why a chip was or was not found - never reach it. Nothing
    // is taken over before this either way, so reading it first changes
    // nothing a fan would notice.
    let (settings, found) = load_settings(logging)?;
    info!(
        version = env!("CARGO_PKG_VERSION"),
        "HardwareCockpit service starting"
    );
    // Before anything is opened: a run whose data directory is not the
    // service's own takes nothing over and writes nothing there (ADR-0221).
    let secured = secured(folders::own().is_some());
    // Both numbers, because which of them is in force decides how a state
    // file is judged: a counter the system gave is compared exactly, one
    // worked out from the clock with a tolerance (ADR-0058). A support
    // request that shows neither cannot tell the two apart.
    let boot = hwcockpit_platform::boot_identity();
    info!(
        boot_counter = boot.counter,
        boot_id = boot.reckoned,
        uptime_s = hwcockpit_platform::system_uptime().as_secs(),
        "system"
    );
    report_elevation(hwcockpit_platform::is_elevated());
    report_privileges();
    found.report();
    convert_back(&settings, &found);

    // The places first, because opening a device is where it is given one. What
    // a previous run wrote down goes in here; what this run hands out comes
    // back out, and the loop writes the difference.
    let mut anchored = places_from(&kept_places(&settings, &found));

    let Opened {
        devices,
        emergency,
        mut facts,
    } = open_devices(&anchored);
    let devices = with_switched_sources(devices, &mut facts, &settings);

    let cycle_ms = settings.current().general.cycle_ms;

    // Several sources, addressed as one: every mainboard chip with a map
    // (ADR-0228) or the mock, and the rest. The drives bring what a previous
    // run wrote down about their places, and hand back what this one gave them;
    // the interfaces too (F-034, ADR-0033; F-036, ADR-0035).
    let drive_reports = storage::Kept::following(&anchored.kept, anchored.drives.clone());
    let network_reports = network::Kept::following(&anchored.kept, anchored.networks.clone());

    let (machine, sampling, backend_count) = start_hardware(
        devices,
        (&drive_reports, &network_reports),
        rehearsing,
        cycle_ms,
    )?;
    // The hook hands back from here on: installed in `main`, before anything
    // could panic, and given the machine the moment there is one - before
    // anything can panic while holding a control (`security-model.md`, 2.2).
    panic::arm(machine.clone());
    // And what a run before this one left driven is watched from here, the
    // moment there is a machine to hand it back through, until the loop's
    // first pass: the state was adopted inside `start_hardware`, and nothing
    // between there and here waits for anything (ADR-0256). Nothing adopted,
    // nothing watched.
    let (heartbeat, start_watch) = watch_the_start(&machine);
    // After the hardware is started and not before: the drives and the
    // interfaces hand out their places when they are opened in it, and until
    // then their lists are empty - written down then, they would empty the
    // two lists of `state\places.json` and lose what the previous run kept
    // there. Here and not through the writer below: nothing is regulating
    // yet, and the places belong on disk before the first pass.
    write_down_places(&anchored);
    write_places_beside_the_loop(&mut anchored);
    let power = watch_for_sleep(&machine);
    // The power plan and mode, followed for as long as the service runs
    // (ADR-0210): held here, so that dropping it at the end gives the
    // registrations back.
    let _plan = power_plan::follow(&facts.power_plan);

    let (offered, problems) = machine.lock().enumerate();
    for (prefix, error) in &problems {
        warn!(backend = prefix, problem = %error, "backend could not be enumerated");
    }
    // What can be driven first, then what is only read - the order the
    // sources were given, because that order is the layout the interface
    // draws and the history keeps its columns in.
    let inventory = merged(&offered, &sampling);

    report_first_reading(&machine, &sampling, &inventory, backend_count);

    // The one way in from outside. It reads from a board the loop writes to
    // and never takes the hardware lock, so a client can neither delay a
    // hand-back nor hold up the loop (`docs/02-architecture/ipc.md`).
    let board = Board::new();
    // With the sensors computed from the others after the hardware's own
    // (ADR-0022), so the first client already sees them. The loop builds
    // them again and says what it cannot compute.
    board.set_layout(CustomSensors::build(&settings.current(), &inventory).extend(&inventory));
    let history = history_for(&settings, cycle_ms);
    // Where a calibration asked for over the pipe meets the loop that carries
    // it out (F-004): the protocol thread never touches the hardware.
    let calibrations = Desk::new();
    // Where `sensors.rescan` meets the loop that carries it out (ADR-0027).
    let rescan = Rescan::default();
    // And where "everything to the firmware" does (ADR-0037). A state rather
    // than a request: the loop follows it until somebody clears it.
    let released = ipc::Release::default();
    // And where the answer to a foreign write does (ADR-0065): the window asks
    // for an output back, the loop takes it back.
    let reclaim = ipc::Reclaim::default();

    // The watchdog last, right before the loop it watches: enumerating and the
    // first reading may wait for a bus another process holds, and a watchdog
    // already counting would take that for a loop that hangs. What was adopted
    // has been watched since the adoption, with a patience that allows for such
    // a wait (`watch_the_start`, ADR-0256).
    let watchdog = watch_the_loop(&machine, &heartbeat, cycle_ms);
    // Both safeguards, or nothing is taken over (ADR-0082) - checked before the
    // protocol starts, so the first client already reads why. And the watch
    // over the start where outputs were adopted: one that could not be started
    // counts as the watchdog's would (decided on 2026-11-20). A start that
    // adopted nothing has none to start, and is guarded without it (ADR-0256).
    let guarded = guarded(
        power.is_some(),
        watchdog.watching(),
        watchdog::start_guarded(start_watch.as_ref()),
    );
    // And a data directory that was not made the service's own: this run
    // reads and drives nothing (ADR-0221). Said at the start of `serve`;
    // recorded here with the safeguards, so the first client reads why.
    facts.record_safeguards(guarded, secured);
    // And a state file that could not be read: this run writes nothing, and
    // the protocol refuses a calibration for it as the loop takes nothing
    // over (ADR-0223, C).
    facts.readable = !machine.lock().unreadable();
    // The graphics cards' and the drives' own emergency rules (ADR-0253):
    // the cards as the start found them, the drives as they say about
    // themselves while the service runs - the same that `system.info`
    // describes them from.
    let devices = emergency::Devices::new(facts.graphics.clone(), drive_reports.drives.clone());

    let service = ipc::Service {
        board: board.clone(),
        facts,
        history: history.clone(),
        settings: settings.clone(),
        calibrations: calibrations.clone(),
        logging: logging.clone(),
        rescan: rescan.clone(),
        released: released.clone(),
        reclaim: reclaim.clone(),
        reports: ipc::Reports::default(),
        drives: drive_reports.drives.clone(),
        interfaces: network_reports.interfaces.clone(),
        busiest: ipc::Busiest::default(),
        log: logging.kept(),
        refusals: ipc::Refusals::default(),
    };
    // The file was read before anything else, but what it is warned about
    // needs the machine: the layout is on the board, and the drives said
    // their warning temperatures when they were opened.
    // Loading does not reject; the warnings go to the log (ADR-0039, ADR-0109).
    ipc::say_loaded(&service);
    ipc::start(PIPE_NAME, service, stopping.clone());

    if rehearsing {
        // The demonstration the skeleton used to run on every start: a
        // calibration and the two paths that are otherwise only visible in
        // tests. It ends by itself, which a service must not.
        run_calibration(&machine, &heartbeat, &inventory);
        rehearse_a_suspend(&machine);
        rehearse_a_stall(&machine, &heartbeat);
    } else {
        let regulating = Regulating {
            machine: &machine,
            heartbeat: &heartbeat,
            board: &board,
            history: &history,
            settings: &settings,
            calibrations: &calibrations,
            rescan: &rescan,
            released: &released,
            reclaim: &reclaim,
            anchored: &anchored,
            emergency,
            devices,
            guarded,
            secured,
            cycle_ms,
            sampling: &sampling,
        };

        regulate_catching_a_panic(&regulating, &inventory, stopping, &machine);
    }

    stop_cleanly(&machine, watchdog, start_watch);
    Ok(())
}

/// An hour of readings, in memory only, so a window that opens has a chart
/// worth looking at rather than one that fills a pixel a second (F-052).
fn history_for(settings: &Settings, cycle_ms: u32) -> Recorder {
    let asked_for = settings.current().general.history_minutes;
    let history = Recorder::new(asked_for, cycle_ms);
    // Said whenever the budget had the last word, and not otherwise: a chart
    // with minutes where it might have had seconds is a surprise unless
    // somebody was told, and a line every start would be noise. Since ADR-0056
    // the whole span is kept; what the budget cuts is how much of it has every
    // reading.
    let fine = history.fine_minutes(cycle_ms);
    if fine < asked_for.min(60) {
        warn!(
            asked_for_minutes = asked_for,
            every_reading_minutes = fine,
            kept_minutes = history.minutes_kept(cycle_ms),
            "the history keeps every reading for less than an hour, to fit its memory budget (NF-004)"
        );
    }
    history
}

/// Whether the safeguards a takeover needs are running, and if not, says so
/// where an administrator looks (ADR-0082).
///
/// The watchdog ends a loop that hangs; the suspend notification hands back
/// before the machine sleeps. Without either, a fan taken over can be left at
/// whatever duty it had - so nothing is, as without an emergency rule
/// (ADR-0020). Each failure has already been logged with its cause where it
/// happened; this is the one line that says what follows from it.
///
/// `start_watch` is the watch over a start that adopted outputs from the state
/// file (ADR-0256): `true` where it runs, and where nothing was adopted and
/// there is none to run. One that could not be started is treated as a watchdog
/// that could not: nothing is taken over, and what was adopted goes back to its
/// firmware at the loop's first pass, which drives nothing (decided on
/// 2026-11-20; `run` in `crates/hwcockpitd/src/control.rs`, the set `driving`).
fn guarded(power: bool, watchdog: bool, start_watch: bool) -> bool {
    if power && watchdog && start_watch {
        return true;
    }
    report!(
        Event::Unguarded,
        suspend_notification = power,
        watchdog,
        start_watch,
        "a safeguard did not start - every control stays with its firmware"
    );
    false
}

/// Whether the data directory is the service's own, and if not, says so where
/// an administrator looks - whatever the setting of the event log says
/// (ADR-0221).
///
/// What was found has been said with the rest of the data directory's
/// findings; this is the one line that says what follows from it.
fn secured(own: bool) -> bool {
    if !own {
        report!(
            Event::DataDirectoryUnsafe,
            "the data directory could not be made the service's own - this run writes nothing \
             there and takes nothing over; remove what is in the way and start the service again"
        );
    }
    own
}

/// The clean stop, and the only hand-back that ends the claim on the
/// hardware: everything back, and the state file gone because there is
/// nothing left to undo (F-006).
///
/// The watchdog goes first. The loop has ended, so there is nothing left to
/// watch - and the hand-back may wait seconds for a bus another program holds,
/// which the watchdog would take for a loop that hangs, and end the process in
/// the middle of handing back. The watch over the start with it, for the same
/// reason: it is over once the loop has beaten, but a rehearsal runs no loop
/// and may end without a beat (ADR-0256).
fn stop_cleanly(machine: &Shared, watchdog: watchdog::Running, start: Option<watchdog::Running>) {
    drop(watchdog);
    drop(start);
    machine.lock().finish();
    info!("stopped");
}

/// Reads the configuration, whatever state it is in.
///
/// A machine nobody has configured yet regulates nothing - which is what the
/// default says, and what a fresh installation should do. A file that is there
/// and cannot be read is not repaired, not overwritten and not guessed at: it
/// stays exactly as it is so that somebody can look at it or restore a backup,
/// and this run drives nothing until they do (ADR-0008).
fn load_settings(logging: &logging::Logging) -> Result<(Settings, Found)> {
    Ok(settings_following(settings::Store::open()?, logging))
}

/// Reads the configuration from `store` and puts its log level in force.
///
/// What was found is handed back rather than said, so that the start can be
/// reported in its order - and every line of it at the level now in force.
/// A file that cannot be read is no reason to stop: the service runs without
/// regulating anything until it is repaired (ADR-0008), and says why.
fn settings_following(store: settings::Store, logging: &logging::Logging) -> (Settings, Found) {
    let path = store.path().display().to_string();
    let (config, found) = match store.load_moving() {
        Ok((settings::Loaded::Stored(config), older_places)) => {
            let found = Found::Stored {
                path,
                revision: config.revision,
                curves: config.curves.len(),
                converted: None,
                older_places,
            };
            (config, found)
        }
        Ok((settings::Loaded::Converted(config, conversion), older_places)) => {
            let found = Found::Stored {
                path,
                revision: config.revision,
                curves: config.curves.len(),
                converted: Some(conversion),
                older_places,
            };
            (config, found)
        }
        Ok((settings::Loaded::Fresh(config), _)) => (config, Found::Fresh { path }),
        // Not `Config::default()` in a `Settings` that may be written: that is
        // exactly how the user's file came to be overwritten with defaults by
        // the next caller along. It is sealed, and the way out is a person -
        // repair the file or restore a backup, then `config.reload` (ADR-0062).
        // The log keeps the path; the seal, which clients are told, does not.
        Err(problem) => {
            let found = Found::Unreadable {
                path,
                problem: problem.to_string(),
            };
            // A file of a newer format is sealed as what it is (ADR-0231).
            let settings = Settings::sealed_by(store, settings::Sealed::of(&problem));
            logging.follow(&settings);
            return (settings, found);
        }
    };
    let settings = Settings::new(store, config);
    // From here on the file receives what the configuration asks for.
    logging.follow(&settings);
    (settings, found)
}

/// Writes a configuration converted as it was read back to its file, once
/// (ADR-0193) - through `amend`, so with the backup every write keeps and the
/// next revision - and says so in one line. Answers the revision it was stored
/// as, or nothing where there was nothing to write.
///
/// Here and not in [`settings_following`]: that one also reads the file for
/// `--restore-only`, a run that is to hand the hardware back and leave
/// everything else alone. A write that fails is no reason to stop: the
/// converted configuration is in force all the same, and the next write
/// stores it.
fn convert_back(settings: &Settings, found: &Found) -> Option<u64> {
    let Found::Stored {
        converted: Some(conversion),
        ..
    } = found
    else {
        return None;
    };
    let written = settings
        .writable()
        .map_err(|sealed| sealed.why)
        .and_then(|writable| {
            writable
                .amend("service", |_| {})
                .map_err(|problem| problem.to_string())
        });
    match written {
        Ok(revision) => {
            settings::say_converted(conversion, revision);
            Some(revision)
        }
        Err(problem) => {
            warn!(
                problem = problem.as_str(),
                "the configuration was converted to curves that belong to a profile (ADR-0193) and could not be written back - it is in force all the same"
            );
            None
        }
    }
}

/// Moves the places of the devices a configuration from before ADR-0228
/// held to `state\places.json`, where none are kept there yet, and writes
/// the configuration back once without them - through `amend`, with the
/// backup every write keeps, as a converted file is written back
/// ([`convert_back`]). Once per machine: the next start finds a file
/// without places.
///
/// A write that fails is said and is no reason to stop: the places hold for
/// this run from what the file said, and the next start tries again.
fn move_places(settings: &Settings, found: &Found, kept: &places::KeptPlaces) {
    let Found::Stored {
        older_places: Some(older),
        ..
    } = found
    else {
        return;
    };
    match kept.adopt(older.clone()) {
        Ok(adopted) => info!(
            adopted,
            "the places of the devices moved out of the configuration (ADR-0228)"
        ),
        Err(problem) => {
            warn!(
                problem = %problem,
                "the places of the devices could not be moved out of the configuration - they hold for this run"
            );
            // Held for this run at least, so that its devices find them.
            kept.hold(older.clone());
            return;
        }
    }
    let written = settings
        .writable()
        .map_err(|sealed| sealed.why)
        .and_then(|writable| {
            writable
                .amend("service", |_| {})
                .map_err(|problem| problem.to_string())
        });
    if let Err(problem) = written {
        warn!(
            problem = problem.as_str(),
            "the configuration could not be written back without the places - the next start moves them again"
        );
    }
}

/// The places a previous run kept, `state\places.json` (ADR-0228) and not the
/// configuration, with those of a configuration from before moved in
/// ([`move_places`]).
fn kept_places(settings: &Settings, found: &Found) -> places::KeptPlaces {
    let kept = places::KeptPlaces::open();
    move_places(settings, found, &kept);
    kept
}

/// What reading the configuration found, for the log.
#[derive(Debug)]
enum Found {
    /// A stored configuration.
    Stored {
        path: String,
        revision: u64,
        curves: usize,
        /// What the conversion of ADR-0193 did as it was read, if it had to
        /// convert: written back once by [`convert_back`].
        converted: Option<hwcockpit_config::Conversion>,
        /// The places of the devices a file from before ADR-0228 held:
        /// moved to `state\places.json` by [`move_places`].
        older_places: Option<hwcockpit_config::Places>,
    },
    /// No file yet.
    Fresh { path: String },
    /// A file that cannot be used; the defaults stand in for it.
    Unreadable { path: String, problem: String },
}

impl Found {
    /// Says what was found.
    fn report(&self) {
        match self {
            Self::Stored {
                path,
                revision,
                curves,
                ..
            } => info!(
                path = path.as_str(),
                revision, curves, "configuration loaded"
            ),
            Self::Fresh { path } => info!(
                path = path.as_str(),
                "no configuration yet - nothing is regulated until one is stored"
            ),
            Self::Unreadable { path, problem } => report!(
                Event::ConfigurationUnreadable,
                path = path.as_str(),
                problem = problem.as_str(),
                "the configuration cannot be read - regulating nothing until it is repaired"
            ),
        }
    }
}

/// Measures one fan and reports what it found (F-004).
///
/// The first procedure in this project that has to write, which is why it ends
/// the same way whatever happens: the control goes back to its hardware. On a
/// real chip the first write is refused today, because no register family has
/// reached the level that permits writing (ADR-0014) - and a refusal that
/// arrives immediately is exactly what should happen.
fn run_calibration(machine: &Shared, heartbeat: &Heartbeat, inventory: &Inventory) {
    let Some(control) = inventory.controls.first() else {
        return;
    };
    let Some(tachometer) = inventory
        .sensors
        .iter()
        .find(|sensor| sensor.kind == SensorKind::Speed)
    else {
        info!("no tachometer for this control - nothing to calibrate against");
        return;
    };

    let mut calibration = Calibration::start(
        control.id.clone(),
        tachometer.id.clone(),
        CalibrationSettings::default(),
    );
    info!(
        control = control.id.as_str(),
        measured_by = tachometer.id.as_str(),
        "calibration starting"
    );

    let mut readings = Readings::new();
    let outcome = loop {
        readings.clear();
        // A calibration is the service working, not the service hanging. A run
        // that did not say so would be handed its controls back halfway
        // through a ramp.
        heartbeat.beat();
        for (prefix, error) in machine.lock().read(&mut readings) {
            warn!(backend = prefix, problem = %error, "backend could not be read");
        }

        // The emergency rule is not armed in this skeleton, so nothing can be
        // in force. Once it is, its state belongs here: a calibration runs
        // fans slowly and must not do that to a machine at its limit.
        // A second a pass, as a real run at the default cycle has it: the
        // simulator's fan is where it is told to be at once, and a rehearsal
        // that waited the real seconds would only be slower.
        match calibration.tick(&readings, false, Step::of_seconds(1.0)) {
            CalibrationStep::Apply(duty) => {
                if let Err(error) = machine.lock().write(calibration.control(), duty) {
                    warn!(problem = %error, "calibration stopped - the control cannot be written");
                    break None;
                }
            }
            CalibrationStep::Done(profile) => break Some(profile),
            CalibrationStep::Abort(reason) => {
                warn!(problem = %reason, "calibration stopped");
                break None;
            }
        }
    };

    // Whatever happened, the control goes back (F-006). A calibration leaves a
    // fan at an arbitrary duty, possibly stopped, so this is not optional.
    if let Err(error) = machine.lock().restore(&control.id) {
        warn!(problem = %error, "could not hand the control back after calibrating");
    }

    if let Some(profile) = outcome {
        info!(
            start = format!("{:.0} %", profile.start_percent),
            stop = format!("{:.0} %", profile.stop_percent),
            min_rpm = profile.min_rpm,
            max_rpm = profile.max_rpm,
            points = profile.points.len(),
            "calibration finished"
        );
    }
}

/// Puts the hardware back and ends, without starting a service.
///
/// Nothing that the ordinary start does around the state file runs here - no
/// control loop, no watchdog, no hardware lock, no power notifications -
/// because all of that is what may have been failing. The one thing taken is
/// the lock that keeps a second run off, in `main` and after waiting for a run
/// on its way out (ADR-0248, [`RECOVERY_PATIENCE`]): what this hands back must
/// not be what a running service drives. And no mock backend: a recovery run
/// that handed a simulated control back would report a success it did not
/// have.
#[expect(
    clippy::exit,
    reason = "the code says how the hand-back went, which an error from `main` cannot; the log is drained just above (ADR-0235)"
)]
fn run_restore_only(logging: &logging::Logging) -> Result<()> {
    let code = restore_only(logging);
    // An orderly end, whatever its code: what is still queued for the log
    // goes in first (ADR-0235).
    logging.drain();
    if code == exit::OK {
        Ok(())
    } else {
        std::process::exit(code)
    }
}

/// Hands back what the state file names, and says how it went as an exit
/// code - for `--restore-only`, and for `--uninstall` before it removes the
/// service (ADR-0029).
///
/// At the log level the configuration asks for, as the service writes: this
/// run reads the configuration for that alone. One that cannot be read
/// leaves the default - this run has to work when nothing else does.
fn restore_only(logging: &logging::Logging) -> i32 {
    if let Ok(store) = settings::Store::open() {
        let _ = settings_following(store, logging);
    }
    info!("restore-only: handing the hardware back, then stopping");
    // What this run may do, said as the service says it: started by the service
    // control manager's recovery action, it need not hold the service's trimmed
    // list, and only the log can show which it holds.
    report_elevation(hwcockpit_platform::is_elevated());
    report_privileges();

    let store = match Store::open() {
        Ok(store) => store,
        Err(error) => {
            error!(problem = %error, "the saved hardware state is unreachable");
            return exit::FAILED;
        }
    };
    info!(file = %store.path().display(), "saved hardware state");

    let driver = hwcockpit_hw::driver_status();
    if !driver.is_usable() {
        // Worth saying before the outcome rather than after: without the
        // driver a mainboard control cannot be reached at all, and "nothing to
        // hand back" would then be a statement about the service, not about
        // the chip.
        warn!(
            problem = driver.problem.as_deref().unwrap_or("unknown"),
            "PawnIO unavailable - mainboard controls cannot be reached"
        );
    }

    // Never the simulator: a recovery run hands back what a service run left
    // driven, and a simulated control was never driven by anything that
    // outlived its own process. The NVIDIA cards' coolers beside the
    // mainboard, without their readings (ADR-0175): opened on a thread of
    // their own and waited for a while, so that a driver that does not
    // answer cannot hold this run up. And the written USB devices' outputs
    // (ADR-0182), which need no driver: a call to them waits a second at
    // most.
    let mut backends = match backends_with(
        Devices::only(open_mainboard(driver.is_usable()))
            .with_coolers(open_coolers_alone())
            .with_usb_outputs(Some(usb::outputs::UsbOutputs::alone())),
        &storage::Kept::default(),
        &network::Kept::default(),
        false,
    ) {
        Ok(backends) => backends,
        Err(error) => {
            error!(problem = %error, "the backends could not be put together");
            return exit::FAILED;
        }
    };

    // Only the writable half. A recovery run hands controls back, and the
    // sources that are merely read have none - nor any thread here to read
    // them with.
    let outcome = recovery::hand_everything_back(store, &mut backends.writable);
    outcome.report();
    outcome.exit_code()
}

/// Walks the watchdog path once, with a loop that stops beating.
///
/// The same looks the watchdog thread takes, from here, so an ordinary run
/// shows in its log what a stalled loop leads to. The escalation is replaced:
/// the real one ends the process, which would be an odd way to finish a
/// rehearsal.
fn rehearse_a_stall(machine: &Shared, heartbeat: &Heartbeat) {
    let Some(control) = machine.lock().controls().first().cloned() else {
        return;
    };
    if machine.lock().write(&control, Duty::new(60.0)).is_err() {
        return;
    }

    info!("rehearsing a stalled control loop - nothing has actually stopped");
    let mut watch = watchdog::Watchdog::with_escalation(
        machine.clone(),
        heartbeat.clone(),
        watchdog::PATIENCE,
        Box::new(|| error!("the real watchdog would end the process here")),
    );

    // No beat: as far as this watchdog can tell, the loop is gone.
    for _ in 0..watchdog::PATIENCE {
        watch.look();
    }

    if let Err(error) = machine.lock().write(&control, Duty::new(60.0)) {
        info!(problem = %error, "and the control stays with its hardware for now");
    }

    // The loop comes back. It has to earn the controls, one good pass at a
    // time.
    heartbeat.beat();
    for _ in 0..=watchdog::PATIENCE {
        machine.lock().begin_cycle();
    }
    match machine.lock().write(&control, Duty::new(60.0)) {
        Ok(()) => info!("the loop has settled and has its control back"),
        Err(error) => error!(problem = %error, "the control was never taken back over"),
    }
}

/// Asks the power manager to report suspend and resume (F-045).
///
/// A failure here is not a reason to stop. The service regulates as before;
/// what it loses is the chance to hand the fans back before the machine
/// sleeps, and that is worth a loud line rather than an exit.
fn watch_for_sleep(machine: &Shared) -> Option<hwcockpit_platform::power::PowerWatch> {
    match hwcockpit_platform::power::watch_power(Arc::new(machine.clone())) {
        Ok(watch) => {
            info!("listening for suspend and resume");
            Some(watch)
        }
        Err(error) => {
            error!(
                problem = %error,
                "no suspend notification - fans would stay taken over while the machine sleeps"
            );
            None
        }
    }
}

/// Walks the suspend and resume path once, without suspending anything.
///
/// The same calls the power manager makes, from here, so the log of an
/// ordinary run shows what happens around a sleep. What it cannot show is
/// whether Windows delivers the notification - that needs a machine that
/// really sleeps.
fn rehearse_a_suspend(machine: &Shared) {
    // The machine's own list rather than the inventory taken at startup: after
    // a wake it is the one that has been refreshed.
    let Some(control) = machine.lock().controls().first().cloned() else {
        return;
    };

    info!("rehearsing a suspend - nothing is actually going to sleep");

    // Something has to be taken over, or the hand-back has nothing to do and
    // the rehearsal would prove nothing.
    if let Err(error) = machine.lock().write(&control, Duty::new(60.0)) {
        info!(problem = %error, "nothing to rehearse with - this control cannot be driven");
        return;
    }

    machine.on_power_event(PowerEvent::Suspending);

    if let Err(error) = machine.lock().write(&control, Duty::new(50.0)) {
        info!(problem = %error, "and a write during the sleep is refused");
    } else {
        error!("a control was driven while the machine was meant to be asleep");
    }

    machine.on_power_event(PowerEvent::Resumed);
    if machine.lock().catch_up().is_some() {
        // The wake asks the chip what it holds now (ADR-0067). Nothing has
        // touched the simulator in between, so it answers "the bytes that were
        // put back" and the saved state stands - which is the ordinary outcome
        // and the one worth showing here. What a rehearsal cannot show is the
        // other one: no POST runs in this process.
        info!("the chip was asked again after the wake - the saved state still describes it");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::duties;
    use hwcockpit_engine::Backends;
    use hwcockpit_engine::backend::mock::MockBackend;
    use hwcockpit_engine::model::ControlId;
    use hwcockpit_engine::sampling::Sampling;
    use std::time::Duration;

    use crate::machine::Machine;
    use crate::restore::{Driver, Store};

    use crate::testing::{Scratch, SharedMock, run_a_calibration};
    use std::time::Instant;

    /// ADR-0248: every run that may drive or hand back a fan takes the lock,
    /// the service, `--console` and `--rehearse` without waiting and the
    /// recovery run after a few seconds; the hardware report and the two
    /// runs of the installer take none here - `--uninstall` takes it once it
    /// has stopped the service (decided on 2026-11-15; held by
    /// `an_uninstallation_takes_the_lock_after_the_stop_and_before_anything_else`
    /// in `install.rs`). In the order `main` tells the runs apart:
    /// `--diagnose` before `--restore-only` before `--install`.
    #[test]
    fn only_the_runs_that_drive_a_fan_take_the_lock() {
        // diagnosing, recovering, `--install` or `--uninstall`
        let service = patience_for(false, false, false);
        assert_eq!(
            service,
            Some(Duration::ZERO),
            "service, --console, --rehearse"
        );
        assert_eq!(
            patience_for(false, true, false),
            Some(RECOVERY_PATIENCE),
            "--restore-only waits"
        );
        assert!(RECOVERY_PATIENCE >= Duration::from_secs(1));
        assert!(
            RECOVERY_PATIENCE <= Duration::from_secs(30),
            "a few seconds"
        );
        assert_eq!(patience_for(true, false, false), None, "--diagnose");
        assert_eq!(patience_for(true, true, false), None, "--diagnose first");
        assert_eq!(
            patience_for(false, false, true),
            None,
            "--install, and --uninstall before its stop"
        );
        assert_eq!(
            patience_for(false, true, true),
            Some(RECOVERY_PATIENCE),
            "--restore-only before --install"
        );
    }

    /// ADR-0248: the lock is taken in `main` before the data directory is
    /// prepared - the first thing that writes - and before the log is set
    /// up or the configuration read. Read from this file, as the order of
    /// the calls in `main`; the compiler holds none of it.
    #[test]
    fn the_lock_is_taken_before_anything_is_written_or_read() {
        let source = include_str!("main.rs");
        let body = source
            .split("fn main() -> Result<()> {")
            .nth(1)
            .and_then(|rest| rest.split("\n}").next())
            .expect("main is in this file");
        let at = |call: &str| {
            body.find(call)
                .unwrap_or_else(|| panic!("main calls {call}"))
        };
        let taken = at("run_lock::take(");
        for later in [
            "folders::prepare()",
            "logging::init(",
            "run_restore_only(",
            "run_in_console(",
            "run_as_service(",
        ] {
            assert!(taken < at(later), "the lock is taken before {later}");
        }
    }

    /// Every Rust file under `src`, with its path, in no particular order.
    fn sources(folder: &std::path::Path, found: &mut Vec<(std::path::PathBuf, String)>) {
        for entry in std::fs::read_dir(folder).expect("the folder is readable") {
            let path = entry.expect("an entry of the folder").path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let text = std::fs::read_to_string(&path).expect("the source is readable");
                found.push((path, text));
            }
        }
    }

    /// The service runs in no desktop, and a review of what it runs reads
    /// `hwcockpit-platform` without its `desktop` part (ADR-0230). The line
    /// between the two is a module path, not a crate, so the compiler does
    /// not hold it; this does. A source that names the part - a path through
    /// it, a `use` of it in a group, or a path that starts at it after a
    /// glob - fails here with its file.
    ///
    /// The words are put together at run time, so this file does not find
    /// itself.
    #[test]
    fn the_service_names_no_desktop_function() {
        let part = ["desk", "top"].concat();
        let through = format!("hwcockpit_platform::{part}");
        let below = format!("{part}::");
        let mut found = Vec::new();
        sources(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut found,
        );
        assert!(found.len() > 50, "the service's sources were found");
        for (path, text) in &found {
            let squeezed: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            assert!(
                !squeezed.contains(&through),
                "{} names {through}",
                path.display()
            );
            assert!(
                !squeezed.contains(&below),
                "{} names {below}",
                path.display()
            );
            for group in squeezed.split("hwcockpit_platform::{").skip(1) {
                let names = group.split('}').next().unwrap_or_default();
                assert!(
                    !names.split([',', '{']).any(|name| name == part),
                    "{} uses {part} in a group",
                    path.display()
                );
            }
        }
    }

    /// A machine with the simulator in it, what it offers, and a way back to
    /// the simulator itself - which is how a test sees what was written. A
    /// machine with no supported chip gets no invented one (ADR-0044).
    ///
    /// The simulator used to stand in wherever no chip was found, so a
    /// delivered service announced a case fan on machines that had none and
    /// regulated it once a second. What makes this worth a test is that
    /// nothing else notices: every other test builds its own scenery, so the
    /// one function that decides this was covered by none of them, and the
    /// change that removed the stand-in broke not a single one.
    #[test]
    fn a_machine_with_no_chip_is_offered_no_control() {
        let mut backends = backends_with(
            Devices::only(Vec::new()),
            &storage::Kept::default(),
            &network::Kept::default(),
            false,
        )
        .expect("the backends of a machine with no mainboard chip");

        let (inventory, _problems) = backends.writable.enumerate();
        let invented = inventory
            .controls
            .iter()
            .any(|control| control.id == MockBackend::control_id());
        assert!(!invented, "no control that only exists in this process");
    }

    /// Asked for, it is there - and only then.
    ///
    /// `--rehearse` already means "the same service, but it gives everything
    /// back when it stops". The workbench hangs there now instead of on the
    /// absence of real hardware (ADR-0044).
    #[test]
    fn rehearsing_is_where_the_simulator_lives() {
        let mut backends = backends_with(
            Devices::only(Vec::new()),
            &storage::Kept::default(),
            &network::Kept::default(),
            true,
        )
        .expect("the backends of a rehearsal");

        let (inventory, _problems) = backends.writable.enumerate();
        let offered = inventory
            .controls
            .iter()
            .any(|control| control.id == MockBackend::control_id());
        assert!(offered, "somebody asked for the workbench");
    }

    fn simulated(scratch: &Scratch) -> (Shared, Inventory, SharedMock) {
        let mock = SharedMock::new();
        let mut backends = Backends::new();
        backends
            .add(Box::new(mock.clone()))
            .expect("the simulator is the only backend here");
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        let (driver, _) = Driver::start(store, &mut backends);

        let machine = Shared::new(Machine::new(backends, driver));
        let (inventory, _) = machine.lock().enumerate();
        (machine, inventory, mock)
    }

    /// A configuration in that directory, with nothing assigned.
    fn nothing_assigned(scratch: &Scratch) -> Settings {
        Settings::new(
            settings::Store::at(scratch.path()),
            hwcockpit_config::Config::default(),
        )
    }

    /// The same, with the simulated fan following the simulated temperature.
    ///
    /// The curve is beside the point in these tests; what matters is that
    /// there is one, so the loop writes to hardware and the paths that hand it
    /// back are the ones a running service takes.
    fn following_a_curve(scratch: &Scratch) -> Settings {
        let settings = nothing_assigned(scratch);
        let mut config = settings.current();
        config.curves.push(hwcockpit_config::CurveDef::Linear {
            id: "test".to_owned(),
            name: "Test".to_owned(),
            profile: "standard".to_owned(),
            sensor: "mock/board/temp/1".to_owned(),
            min_celsius: 40.0,
            max_celsius: 80.0,
            min_percent: 20.0,
            max_percent: 100.0,
            hysteresis: hwcockpit_config::Hysteresis::default(),
            output: hwcockpit_config::Output::Percent,
        });
        config.profiles[0].assignments.insert(
            MockBackend::control_id().as_str().to_owned(),
            hwcockpit_config::Mode::Curve {
                curve: "test".to_owned(),
            },
        );
        settings
            .writable()
            .expect("a fresh configuration is writable")
            .put(0, config, "test", true)
            .expect("the configuration should be storable");
        settings
    }

    #[test]
    fn the_control_loop_stops_when_it_is_asked_to() {
        // What a service stop and a preshutdown come down to. A loop that only
        // looked at the flag between waits would take a whole cycle to notice;
        // this one is woken.
        let scratch = Scratch::new();
        let (machine, inventory, _mock) = simulated(&scratch);
        let heartbeat = Heartbeat::new();
        let stopping = Stopping::new();

        let asker = stopping.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            asker.ask();
        });

        let started = Instant::now();
        let cycles = Regulating {
            machine: &machine,
            heartbeat: &heartbeat,
            board: &Board::new(),
            history: &Recorder::new(60, 1000),
            settings: &following_a_curve(&scratch),
            calibrations: &Desk::new(),
            rescan: &Rescan::default(),
            released: &ipc::Release::default(),
            reclaim: &ipc::Reclaim::default(),
            anchored: &slots::Anchored::default(),
            emergency: Some(emergency::for_simulator()),
            devices: emergency::Devices::default(),
            guarded: true,
            secured: true,
            cycle_ms: 60_000,
            sampling: &testing::nothing_sampled(),
        }
        .run(&inventory, &stopping);
        let ran_for = started.elapsed();

        assert!(cycles >= 1, "it should have regulated at least once");
        assert!(
            ran_for < Duration::from_secs(5),
            "a stop should not wait out the cycle, waited {ran_for:?}"
        );
    }

    /// The test ADR-0065 asked for: the detection had one, the reaction none.
    ///
    /// A second program writes to an output between two cycles. What has to
    /// follow is that the output goes back to its firmware, stays there, and
    /// comes back only when somebody asks - and that the frame says so, since
    /// an output nobody drives must not be shown following a curve.
    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the story of one output in its order; a hundred lines until the loop's \
                  description grew the devices' rules (ADR-0253)"
    )]
    fn an_output_another_program_wrote_to_goes_back_and_stays_there() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let control = MockBackend::control_id();
        let settings = following_a_curve(&scratch);
        let reclaim = ipc::Reclaim::default();
        let board = Board::new();

        let regulating = |stopping: &Stopping| {
            Regulating {
                machine: &machine,
                heartbeat: &Heartbeat::new(),
                board: &board,
                history: &Recorder::new(60, 1000),
                settings: &settings,
                calibrations: &Desk::new(),
                rescan: &Rescan::default(),
                released: &ipc::Release::default(),
                reclaim: &reclaim,
                anchored: &slots::Anchored::default(),
                emergency: Some(emergency::for_simulator()),
                devices: emergency::Devices::default(),
                guarded: true,
                secured: true,
                cycle_ms: 1,
                sampling: &testing::nothing_sampled(),
            }
            .run(&inventory, stopping)
        };

        // A few cycles of ordinary regulation, so the output is genuinely
        // taken over before anybody else touches it.
        let stopping = Stopping::new();
        stopping.ask();
        regulating(&stopping);
        assert!(
            mock.with(|mock| mock.last_written(&control)).is_some(),
            "the fan should be following its curve to begin with"
        );
        let handed_back_before = mock.with(|mock| mock.restore_calls);

        // The second program.
        mock.with(|mock| mock.meddled_with(&control, 97.0));

        let stopping = Stopping::new();
        stopping.ask();
        regulating(&stopping);

        assert!(
            mock.with(|mock| mock.restore_calls) > handed_back_before,
            "the output should have gone back to its firmware"
        );
        assert_eq!(
            machine.lock().displaced(),
            vec![control.clone()],
            "and be recorded as taken by somebody else"
        );
        assert_eq!(
            board.displaced(),
            vec![control.as_str().to_owned()],
            "so a window can see it without taking the hardware lock"
        );

        // It must not come back on its own. Several more cycles, and the
        // curve still wants it.
        let handed_back = mock.with(|mock| mock.restore_calls);
        for _ in 0..3 {
            let stopping = Stopping::new();
            stopping.ask();
            regulating(&stopping);
        }
        assert_eq!(
            mock.with(|mock| mock.restore_calls),
            handed_back,
            "it must be left alone, not handed back once a cycle"
        );
        assert_eq!(
            machine.lock().displaced(),
            vec![control.clone()],
            "and still be with its firmware"
        );

        // What the frame says about it: not the curve's number, which the
        // regulator is still producing, but "with its board".
        let published = board.read_for_test();
        assert_eq!(
            published.iter().find(|(_, why)| why == "foreign"),
            Some(&(None, "foreign".to_owned())),
            "an output nobody drives must not be shown following a curve"
        );
        // And on the alarm list, raised by the loop from that same row
        // (ADR-0105) - for a window that opens only now.
        assert_eq!(
            alarms_on(&board),
            [format!(
                "foreign_writer active_unacknowledged {}",
                control.as_str()
            )]
        );

        // And back, when somebody asks.
        reclaim.ask([control.clone()]);
        let stopping = Stopping::new();
        stopping.ask();
        regulating(&stopping);
        assert!(
            machine.lock().displaced().is_empty(),
            "the answer to the question the state asks"
        );
        assert!(
            mock.with(|mock| mock.last_written(&control)).is_some(),
            "and the curve decides again"
        );
        // Over, and waiting for somebody to have seen it.
        assert_eq!(
            alarms_on(&board),
            [format!(
                "foreign_writer cleared_unacknowledged {}",
                control.as_str()
            )]
        );
    }

    /// The test ADR-0272 asked for: another program writes to an output, and
    /// the hand-back that follows is refused - the bus held, the chip
    /// refusing. The output is left with that program: nothing is written to
    /// it any more - neither full speed nor the curve's duty - and the
    /// hand-back is not asked for again. The frame says `foreign_unreturned`
    /// rather than `foreign`, and the alarm `foreign_writer` carries
    /// `unreturned`, so that no window claims a hand-back that did not
    /// happen. Taken back, it is regulated again, and the cleared alarm
    /// keeps what it said.
    #[test]
    fn a_foreign_write_whose_hand_back_is_refused_leaves_the_output_with_the_other_program() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let control = MockBackend::control_id();
        let settings = following_a_curve(&scratch);
        let reclaim = ipc::Reclaim::default();
        let board = Board::new();
        mock.with(|mock| mock.set_temperature(50.0));

        let regulating = || {
            let stopping = Stopping::new();
            stopping.ask();
            Regulating {
                machine: &machine,
                heartbeat: &Heartbeat::new(),
                board: &board,
                history: &Recorder::new(60, 1000),
                settings: &settings,
                calibrations: &Desk::new(),
                rescan: &Rescan::default(),
                released: &ipc::Release::default(),
                reclaim: &reclaim,
                anchored: &slots::Anchored::default(),
                emergency: Some(emergency::for_simulator()),
                devices: emergency::Devices::default(),
                guarded: true,
                secured: true,
                cycle_ms: 1,
                sampling: &testing::nothing_sampled(),
            }
            .run(&inventory, &stopping)
        };

        // Taken over, and following its curve.
        regulating();
        assert!(mock.with(|mock| mock.last_written(&control)).is_some());

        // The second program, and a chip that refuses every hand-back from
        // now on.
        mock.with(|mock| {
            mock.meddled_with(&control, 97.0);
            mock.refuse_restores = 50;
        });
        regulating();
        assert_eq!(
            mock.with(|mock| mock.refuse_restores),
            49,
            "the hand-back was asked for once, and refused"
        );
        assert_eq!(machine.lock().displaced(), vec![control.clone()]);
        assert_eq!(machine.lock().left_with_another(), vec![control.clone()]);

        // Nothing written to it after that: not full speed, not the curve's
        // duty for a hotter board - and no hand-back asked for again.
        let last = mock.with(|mock| mock.last_written(&control));
        mock.with(|mock| mock.set_temperature(75.0));
        for _ in 0..3 {
            regulating();
        }
        assert_eq!(
            mock.with(|mock| mock.last_written(&control)),
            last,
            "the other program alone drives it"
        );
        assert_eq!(mock.with(|mock| mock.refuse_restores), 49);

        // The frame and the alarm say where the output is.
        let published = board.read_for_test();
        assert!(
            published.contains(&(None, "foreign_unreturned".to_owned())),
            "{published:?}"
        );
        assert!(
            !published.iter().any(|(_, why)| why == "foreign"),
            "{published:?}"
        );
        let alarms = board.alarms().list();
        assert_eq!(
            alarms_on(&board),
            [format!(
                "foreign_writer active_unacknowledged {}",
                control.as_str()
            )]
        );
        assert!(alarms[0].unreturned, "{alarms:?}");

        // Taken back, the curve decides again; the alarm clears as it was.
        mock.with(|mock| mock.refuse_restores = 0);
        reclaim.ask([control.clone()]);
        regulating();
        assert_eq!(machine.lock().displaced(), [] as [ControlId; 0]);
        assert_eq!(machine.lock().left_with_another(), [] as [ControlId; 0]);
        assert_ne!(mock.with(|mock| mock.last_written(&control)), last);
        let alarms = board.alarms().list();
        assert_eq!(
            alarms_on(&board),
            [format!(
                "foreign_writer cleared_unacknowledged {}",
                control.as_str()
            )]
        );
        assert!(alarms[0].unreturned, "{alarms:?}");
    }

    /// ADR-0253 through the loop: a graphics card at its own limit takes the
    /// output to full while the processor's rule is only armed, the status
    /// counts it as an emergency and names the card, the alarm `emergency`
    /// names the card's temperature - and when the card is ten kelvin under
    /// its limit the curve has the output back and the alarm clears. A card
    /// whose temperature is not read takes nothing over and holds nothing.
    #[test]
    fn a_hot_card_takes_the_outputs_to_full_and_lets_go() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let control = MockBackend::control_id();
        let card = MockBackend::device_id();
        let settings = following_a_curve(&scratch);
        let board = Board::new();
        mock.with(|mock| mock.set_temperature(50.0));

        let regulating = || {
            let stopping = Stopping::new();
            stopping.ask();
            Regulating {
                machine: &machine,
                heartbeat: &Heartbeat::new(),
                board: &board,
                history: &Recorder::new(60, 1000),
                settings: &settings,
                calibrations: &Desk::new(),
                rescan: &Rescan::default(),
                released: &ipc::Release::default(),
                reclaim: &ipc::Reclaim::default(),
                anchored: &slots::Anchored::default(),
                emergency: Some(emergency::for_simulator()),
                devices: emergency::Devices::a_card(card.as_str(), 85.0),
                guarded: true,
                secured: true,
                cycle_ms: 1,
                sampling: &testing::nothing_sampled(),
            }
            .run(&inventory, &stopping)
        };
        let written = || {
            mock.with(|mock| mock.last_written(&control))
                .map(Duty::percent)
        };

        // No reading of the card: the curve has the output, nothing held.
        regulating();
        assert_eq!(written(), Some(40.0), "the curve at fifty degrees");
        assert!(!board.status().emergency);

        // Cool: the curve still.
        mock.with(|mock| mock.device = Some(60.0));
        regulating();
        assert_eq!(written(), Some(40.0));
        assert_eq!(board.alarms().list(), Vec::new());

        // At its limit: every output at full, under the reason `emergency`.
        mock.with(|mock| mock.device = Some(88.0));
        regulating();
        assert_eq!(written(), Some(100.0), "at full for the card");
        assert!(
            board
                .read_for_test()
                .contains(&(Some(100.0), "emergency".to_owned()))
        );
        let status = board.status();
        assert!(status.emergency);
        assert_eq!(status.emergency_controls, Some(1));
        assert_eq!(status.emergency_devices, vec![card.as_str().to_owned()]);
        assert_eq!(status.emergency_state, "armed", "the processor's is armed");
        assert_eq!(
            alarms_on(&board),
            [format!("emergency active_unacknowledged {}", card.as_str())]
        );

        // Ten kelvin under its limit: the curve has it back, the alarm clears.
        mock.with(|mock| mock.device = Some(74.0));
        regulating();
        assert_eq!(written(), Some(40.0), "the curve again");
        let status = board.status();
        assert!(!status.emergency);
        assert_eq!(status.emergency_devices, Vec::<String>::new());
        assert_eq!(
            alarms_on(&board),
            [format!(
                "emergency cleared_unacknowledged {}",
                card.as_str()
            )]
        );
    }

    /// Decided on 2026-11-21, through the loop: the card's rule holds the
    /// output at full, and the card's reading goes missing. For the gap the
    /// output follows its curve and the frame says so, while the emergency
    /// stands - the status says it and names the card, with nothing moved
    /// for it -, the card's alarm stays as it was raised, and the log
    /// writes neither `device_emergency_off` nor, at the reading back above
    /// its exit, a second `device_emergency_on`; the output is at full again
    /// under the same alarm, from the same moment. A reading under its exit
    /// ends it: the alarm clears and `device_emergency_off` is written,
    /// once.
    #[test]
    fn a_gap_in_a_card_s_reading_ends_neither_its_emergency_nor_its_alarm() {
        use tracing_subscriber::layer::SubscriberExt as _;
        use tracing_subscriber::registry::Registry;

        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let card = MockBackend::device_id().as_str().to_owned();
        let settings = following_a_curve(&scratch);
        let board = Board::new();
        mock.with(|mock| {
            mock.set_temperature(50.0);
            mock.device = Some(88.0);
        });

        let stopping = Stopping::new();
        let asker = stopping.clone();
        let watching = board.clone();
        let watched = mock.clone();
        let seen = std::thread::spawn(move || {
            let full = [(Some(100.0), "emergency".to_owned())];
            let curve = [(Some(40.0), "curve".to_owned())];
            let gap_of =
                |status: &hwcockpit_ipc::SystemStatus| status.emergency_controls == Some(0);
            let held = testing::waited_for(|| watching.read_for_test() == full);
            let raised = watching.status().alarms;
            watched.with(|mock| mock.device = None);
            let gap = testing::waited_for(|| {
                watching.read_for_test() == curve && gap_of(&watching.status())
            });
            let in_gap = watching.status();
            watched.with(|mock| mock.device = Some(80.0));
            let back = testing::waited_for(|| watching.read_for_test() == full);
            let after_gap = watching.status().alarms;
            watched.with(|mock| mock.device = Some(74.0));
            let let_go = testing::waited_for(|| {
                watching.read_for_test() == curve && !watching.status().emergency
            });
            let cleared = watching.status();
            asker.ask();
            (
                (held, raised),
                (gap, in_gap),
                (back, after_gap),
                (let_go, cleared),
            )
        });
        let buffer = logbuffer::Buffer::default();
        buffer.keep_from(hwcockpit_config::LogLevel::default());
        tracing::subscriber::with_default(Registry::default().with(buffer.clone()), || {
            Regulating {
                machine: &machine,
                heartbeat: &Heartbeat::new(),
                board: &board,
                history: &Recorder::new(60, 1000),
                settings: &settings,
                calibrations: &Desk::new(),
                rescan: &Rescan::default(),
                released: &ipc::Release::default(),
                reclaim: &ipc::Reclaim::default(),
                anchored: &slots::Anchored::default(),
                emergency: Some(emergency::for_simulator()),
                devices: emergency::Devices::a_card(&card, 85.0),
                guarded: true,
                secured: true,
                cycle_ms: 10,
                sampling: &testing::nothing_sampled(),
            }
            .run(&inventory, &stopping);
        });
        let ((held, raised), (gap, in_gap), (back, after_gap), (let_go, cleared)) =
            seen.join().expect("the test thread");

        assert!(held, "at full for the card: {:?}", board.read_for_test());
        assert_eq!(raised.len(), 1, "{raised:?}");
        assert_eq!(raised[0].source.as_deref(), Some(card.as_str()));

        assert!(gap, "the curve for the gap: {:?}", board.status());
        assert!(in_gap.emergency, "the emergency stands through the gap");
        assert_eq!(in_gap.emergency_devices, vec![card.clone()]);
        assert_eq!(in_gap.alarms, raised, "the alarm as it was raised");

        assert!(back, "at full again: {:?}", board.read_for_test());
        assert_eq!(after_gap, raised, "the same alarm, from the same moment");

        assert!(let_go, "let go under its exit: {:?}", board.status());
        assert_eq!(cleared.emergency_devices, Vec::<String>::new());
        assert_eq!(cleared.alarms.len(), 1, "{:?}", cleared.alarms);
        assert_eq!(cleared.alarms[0].state, "cleared_unacknowledged");

        let events: Vec<String> = buffer
            .tail(tracing::Level::INFO, 1000, true)
            .into_iter()
            .filter_map(|line| line.code)
            .filter(|code| code.starts_with("device_emergency"))
            .collect();
        assert_eq!(
            events,
            ["device_emergency_on", "device_emergency_off"],
            "one stretch, the gap inside it"
        );
    }

    /// What the board's alarm list holds: code, state and source (ADR-0105).
    fn alarms_on(board: &Board) -> Vec<String> {
        board
            .alarms()
            .list()
            .iter()
            .map(|alarm| {
                let source = alarm.source.as_deref().unwrap_or_default();
                format!("{} {} {source}", alarm.code, alarm.state)
            })
            .collect()
    }

    /// The test ADR-0060 asked for, and without which the rebuild is a claim.
    ///
    /// A source is held inside its read for the whole run. What has to keep
    /// working is everything that was hanging off that read: the control loop,
    /// the writes it makes, and the way the fans get back to their board.
    #[test]
    fn a_source_stuck_inside_a_read_stops_neither_the_loop_nor_the_hand_back() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let (wedge, held) = testing::Wedge::new();
        let sampling = Sampling::start(
            vec![Box::new(wedge)],
            &["mock/board"],
            Duration::from_millis(10),
        )
        .expect("the wedge claims a prefix of its own");

        // It answers first, so that what follows is a source that stopped
        // answering rather than one that never did.
        assert!(
            testing::waited_for(|| held.passes() >= 1),
            "the wedge should answer before it is held"
        );
        held.hold();
        assert!(held.inside_a_read(), "and then be inside a read");

        let stopping = Stopping::new();
        let asker = stopping.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            asker.ask();
        });

        let began = Instant::now();
        let cycles = Regulating {
            machine: &machine,
            heartbeat: &Heartbeat::new(),
            board: &Board::new(),
            history: &Recorder::new(60, 1000),
            settings: &following_a_curve(&scratch),
            calibrations: &Desk::new(),
            rescan: &Rescan::default(),
            released: &ipc::Release::default(),
            reclaim: &ipc::Reclaim::default(),
            anchored: &slots::Anchored::default(),
            emergency: Some(emergency::for_simulator()),
            devices: emergency::Devices::default(),
            guarded: true,
            secured: true,
            cycle_ms: 10,
            sampling: &sampling,
        }
        .run(&inventory, &stopping);

        assert!(
            cycles >= 3,
            "the loop should have kept going, ran {cycles} cycles"
        );
        assert!(
            mock.with(|mock| mock.last_written(&MockBackend::control_id()))
                .is_some(),
            "and it should have driven the fan, not merely spun"
        );

        // The hand-back, while the source is still in there. This is the one
        // that mattered: before the rebuild it queued behind the same lock the
        // reads were held under, and a machine going to sleep got 1.5 seconds
        // for it (`machine::SUSPEND_BUDGET`).
        let handing_back = Instant::now();
        machine.lock().finish();
        let took = handing_back.elapsed();

        assert!(
            held.inside_a_read(),
            "the control: if the wedge had come out, this test would prove nothing"
        );
        assert!(
            took < Duration::from_millis(500),
            "the hand-back should not wait on a read, took {took:?}"
        );
        assert!(
            began.elapsed() < Duration::from_secs(5),
            "and none of this should have waited out the stuck read"
        );

        held.release();
    }

    /// A drive plugged in while the service runs is given a place, and the loop
    /// writes it down (ADR-0033) - not only at a wake or a rescan, whose pass
    /// ran before the drives, on their sampler thread, had looked again
    /// (2026-10-21).
    #[test]
    fn a_drive_that_came_while_the_service_ran_is_written_down() {
        use crate::storage::made::{Made, ssd};

        let scratch = Scratch::new();
        let (machine, inventory, _mock) = simulated(&scratch);
        let settings = nothing_assigned(&scratch);
        let anchored = slots::Anchored::default();
        let made = Made::default();
        made.plug(ssd(0, "A"));
        let kept = storage::Kept::following(&anchored.kept, anchored.drives.clone());
        let drives =
            storage::StorageBackend::over(Box::new(made.clone()), kept, Duration::from_millis(1))
                .expect("a drive answers");
        // What the start does before the first pass.
        write_down_places(&anchored);
        assert_eq!(anchored.kept.places().drives.len(), 1);

        let sampling = Sampling::start(
            vec![Box::new(drives)],
            &["mock/board"],
            Duration::from_millis(10),
        )
        .expect("the drives claim a prefix of their own");
        made.plug(ssd(1, "B"));

        let stopping = Stopping::new();
        let asker = stopping.clone();
        let watched = anchored.kept.clone();
        std::thread::spawn(move || {
            testing::waited_for(|| watched.places().drives.len() == 2);
            asker.ask();
        });
        Regulating {
            machine: &machine,
            heartbeat: &Heartbeat::new(),
            board: &Board::new(),
            history: &Recorder::new(60, 1000),
            settings: &settings,
            calibrations: &Desk::new(),
            rescan: &Rescan::default(),
            released: &ipc::Release::default(),
            reclaim: &ipc::Reclaim::default(),
            anchored: &anchored,
            emergency: Some(emergency::for_simulator()),
            devices: emergency::Devices::default(),
            guarded: true,
            secured: true,
            cycle_ms: 10,
            sampling: &sampling,
        }
        .run(&inventory, &stopping);

        assert_eq!(
            anchored.kept.places().drives.len(),
            2,
            "the drive that came holds a place in state\\places.json"
        );
    }

    /// A drive that came after the start wrote the places down but before the
    /// loop began is written down as well: its enumeration is the one the loop
    /// takes as seen, so no generation moves for it afterwards, and the loop
    /// compares the places once as it begins (ADR-0033).
    #[test]
    fn a_drive_that_came_before_the_loop_began_is_written_down() {
        use crate::storage::made::{Made, ssd};

        let scratch = Scratch::new();
        let (machine, inventory, _mock) = simulated(&scratch);
        let settings = nothing_assigned(&scratch);
        let anchored = slots::Anchored::default();
        let made = Made::default();
        made.plug(ssd(0, "A"));
        let kept = storage::Kept::following(&anchored.kept, anchored.drives.clone());
        let drives =
            storage::StorageBackend::over(Box::new(made.clone()), kept, Duration::from_secs(60))
                .expect("a drive answers");
        write_down_places(&anchored);
        assert_eq!(anchored.kept.places().drives.len(), 1);

        // Plugged before the sampler's first pass, whose enumeration then
        // finds it - and done before the loop takes its generation.
        made.plug(ssd(1, "B"));
        let sampling = Sampling::start(
            vec![Box::new(drives)],
            &["mock/board"],
            Duration::from_millis(10),
        )
        .expect("the drives claim a prefix of their own");
        assert!(
            testing::waited_for(|| sampling.generation() >= 1 && anchored.drives.taken().len() == 2),
            "the sampler's first enumeration found both drives"
        );

        let stopping = Stopping::new();
        let asker = stopping.clone();
        let watched = anchored.kept.clone();
        std::thread::spawn(move || {
            testing::waited_for(|| watched.places().drives.len() == 2);
            asker.ask();
        });
        Regulating {
            machine: &machine,
            heartbeat: &Heartbeat::new(),
            board: &Board::new(),
            history: &Recorder::new(60, 1000),
            settings: &settings,
            calibrations: &Desk::new(),
            rescan: &Rescan::default(),
            released: &ipc::Release::default(),
            reclaim: &ipc::Reclaim::default(),
            anchored: &anchored,
            emergency: Some(emergency::for_simulator()),
            devices: emergency::Devices::default(),
            guarded: true,
            secured: true,
            cycle_ms: 10,
            sampling: &sampling,
        }
        .run(&inventory, &stopping);

        assert_eq!(
            anchored.kept.places().drives.len(),
            2,
            "the drive found before the loop began holds a place in state\\places.json"
        );
    }

    /// A start keeps the places a previous run wrote down: it writes them after
    /// the drives are opened, which is where they are handed out, and a drive
    /// that is still there gets its old place back - so nothing is written.
    /// Written before the opening, the empty list would have replaced them
    /// (ADR-0033).
    #[test]
    fn a_start_keeps_the_places_a_previous_run_wrote_down() {
        use crate::storage::made::{Made, ssd};

        let scratch = Scratch::new();
        let path = scratch.path().join("state").join("places.json");
        let made = Made::default();
        made.plug(ssd(0, "A"));
        made.plug(ssd(1, "B"));

        // The previous run.
        let first = places_from(&places::KeptPlaces::at(path.clone()));
        let kept = storage::Kept::following(&first.kept, first.drives.clone());
        let _drives =
            storage::StorageBackend::over(Box::new(made.clone()), kept, Duration::from_secs(60))
                .expect("the drives answer");
        write_down_places(&first);
        let written = first.kept.places().drives;
        assert_eq!(written.len(), 2);
        let modified = || {
            std::fs::metadata(&path)
                .and_then(|meta| meta.modified())
                .expect("the places are on disk")
        };
        let before = modified();

        // This one, in the order `serve` takes: the places read, the drives
        // opened, then the places written down.
        let anchored = places_from(&places::KeptPlaces::at(path.clone()));
        let kept = storage::Kept::following(&anchored.kept, anchored.drives.clone());
        let _drives =
            storage::StorageBackend::over(Box::new(made.clone()), kept, Duration::from_secs(60))
                .expect("the drives answer");
        write_down_places(&anchored);

        assert_eq!(anchored.kept.places().drives, written, "the places stand");
        assert_eq!(modified(), before, "and nothing was written");
    }

    /// A configuration from before ADR-0228 holds the places of the devices
    /// in sections of its own. The start moves them to `state\places.json`
    /// and writes the configuration back once without them (A2); the next
    /// start finds nothing to move.
    #[test]
    fn the_places_of_an_older_configuration_move_to_their_own_file() {
        let scratch = Scratch::new();
        let logs = scratch.path().join("logs");
        std::fs::create_dir_all(&logs).expect("a log folder");
        let (logging, _subscriber) = logging::to_file(&logs);
        let mut older = serde_json::to_value(hwcockpit_config::Config::default()).expect("json");
        older["drives"] = serde_json::json!([{ "slot": 2, "fingerprint": "0123456789abcdef" }]);
        let path = scratch.path().join("config.json");
        std::fs::write(&path, older.to_string()).expect("an older file");

        let (settings, found) = settings_following(settings::Store::at(scratch.path()), &logging);
        assert!(settings.sealed().is_none(), "an older file is read");
        let kept = places::KeptPlaces::at(scratch.path().join("state").join("places.json"));
        move_places(&settings, &found, &kept);

        assert_eq!(kept.places().drives.len(), 1);
        assert_eq!(kept.places().drives[0].slot, 2);
        assert!(
            !std::fs::read_to_string(&path)
                .expect("the configuration")
                .contains("drives"),
            "written back without the places"
        );
        let (_, again) = settings_following(settings::Store::at(scratch.path()), &logging);
        assert!(
            matches!(
                again,
                Found::Stored {
                    older_places: None,
                    ..
                }
            ),
            "nothing left to move"
        );
    }

    /// The service's start writes the places down after it has started the
    /// hardware, not before: the test above holds what that order keeps, this
    /// one holds `serve` to it.
    #[test]
    fn the_start_writes_the_places_after_the_hardware_is_started() {
        let source = include_str!("main.rs");
        let body = source
            .split_once("fn serve(")
            .and_then(|(_, rest)| rest.split_once("\nfn "))
            .map(|(body, _)| body)
            .expect("serve stands in main.rs");
        let started = body
            .find("start_hardware(")
            .expect("serve starts the hardware");
        let written = body
            .find("write_down_places(&anchored);")
            .expect("serve writes the places down");
        assert!(started < written, "the places are written after the start");
    }

    /// What the start adopted is watched from the moment there is a machine
    /// to hand it back through - before the power watch, the enumeration and
    /// the first reading, any of which may wait - and the watchdog over the
    /// loop counts the heartbeat that watch handed out (ADR-0256). The tests
    /// in `watchdog.rs` hold what the watch does; this one holds `serve` to
    /// where it starts.
    #[test]
    fn the_start_is_watched_from_the_adoption() {
        let source = include_str!("main.rs");
        let body = source
            .split_once("fn serve(")
            .and_then(|(_, rest)| rest.split_once("\nfn "))
            .map(|(body, _)| body)
            .expect("serve stands in main.rs");
        let at = |what: &str| {
            body.find(what)
                .unwrap_or_else(|| panic!("serve has {what}"))
        };
        let adopted = at("start_hardware(");
        let watched = at("let (heartbeat, start_watch) = watch_the_start(&machine);");
        assert!(adopted < watched, "watched after the adoption");
        for later in [
            "watch_for_sleep(&machine)",
            "machine.lock().enumerate()",
            "report_first_reading(",
            "watch_the_loop(&machine, &heartbeat, cycle_ms)",
        ] {
            assert!(watched < at(later), "watched before {later}");
        }
    }

    /// The emergency rule's source across a sleep, through the loop - the
    /// sequence of the test machine's log of 2026-10-19.
    ///
    /// The source reads on a thread of its own, as the processor's package
    /// temperature does. The sleep is the source held inside a read and the
    /// hardware lock held, so that neither it nor the loop runs; the wake is
    /// both let go, with the loop's pass first and Windows' word that the
    /// machine has woken after it - the order the log shows. `answers` says
    /// whether the source reads again after the wake.
    ///
    /// Returns whether the source was taken for lost by the moment the wake
    /// was announced, and how long after the wake it was taken for lost, if
    /// it was.
    fn a_sleep_through_the_loop(answers: bool) -> (bool, Option<Duration>) {
        // A source's patience is three of its intervals (`sampling::PATIENCE`):
        // 900 ms, well over the passes this test waits for, well under the
        // time it sleeps.
        const INTERVAL: Duration = Duration::from_millis(300);
        const ASLEEP: Duration = Duration::from_millis(1500);
        let lost = |board: &Board| {
            alarms_on(board)
                .iter()
                .any(|alarm| alarm.starts_with("emergency_source_lost"))
        };

        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let (wedge, held) = testing::Wedge::new();
        let sampling = Sampling::start(vec![Box::new(wedge)], &["mock/board"], INTERVAL)
            .expect("the wedge claims a prefix of its own");
        let mut given = emergency::for_simulator();
        given.rule.sources = vec![testing::Wedge::sensor()];
        let board = Board::new();
        let settings = following_a_curve(&scratch);
        let stopping = Stopping::new();

        std::thread::scope(|scope| {
            scope.spawn(|| {
                Regulating {
                    machine: &machine,
                    heartbeat: &Heartbeat::new(),
                    board: &board,
                    history: &Recorder::new(60, 1000),
                    settings: &settings,
                    calibrations: &Desk::new(),
                    rescan: &Rescan::default(),
                    released: &ipc::Release::default(),
                    reclaim: &ipc::Reclaim::default(),
                    anchored: &slots::Anchored::default(),
                    emergency: Some(given),
                    devices: emergency::Devices::default(),
                    guarded: true,
                    secured: true,
                    cycle_ms: 20,
                    sampling: &sampling,
                }
                .run(&inventory, &stopping)
            });
            assert!(
                testing::waited_for(|| mock
                    .with(|mock| mock.last_written(&MockBackend::control_id()))
                    .is_some()),
                "the loop should regulate before the sleep"
            );
            assert!(!lost(&board), "the source answers before the sleep");

            machine.on_power_event(PowerEvent::Suspending);
            held.hold();
            let asleep = machine.lock();
            std::thread::sleep(ASLEEP);
            let before = board.frame().0;
            drop(asleep);
            let woke = Instant::now();

            // Two passes, so that one of them has copied the readings after
            // the sleep - before Windows says the machine has woken.
            assert!(
                testing::waited_for(|| board.frame().0 >= before + 2),
                "the loop should run on after the wake"
            );
            let lost_at_the_wake = lost(&board);
            machine.on_power_event(PowerEvent::Resumed);
            if answers {
                held.release();
            }

            let deadline = woke + INTERVAL * 3 + Duration::from_millis(1000);
            let mut lost_after = None;
            while Instant::now() < deadline {
                if lost(&board) {
                    lost_after = Some(woke.elapsed());
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            stopping.ask();
            held.release();
            (lost_at_the_wake, lost_after)
        })
    }

    /// The first pass after the wake took the source for lost, for one pass -
    /// an error in the Windows event log on every wake.
    #[test]
    fn a_wake_does_not_lose_the_emergency_rules_source() {
        let (at_the_wake, after) = a_sleep_through_the_loop(true);
        assert!(!at_the_wake, "the sleep is no time the source missed");
        assert_eq!(after, None, "and the source answers after the wake");
    }

    /// The other half: a source that stays silent after the wake is lost as
    /// a source that falls silent while the machine is awake is - once its
    /// time awake reaches its patience, and not later.
    #[test]
    fn a_source_silent_after_the_wake_is_still_lost() {
        let (at_the_wake, after) = a_sleep_through_the_loop(false);
        assert!(!at_the_wake, "not for the sleep");
        let after = after.expect("the alarm should be raised");
        // Three intervals of patience counted from the last reading before
        // the sleep, and the cycles and polling on top of them.
        assert!(
            after <= Duration::from_millis(900 + 500),
            "raised {after:?} after the wake"
        );
    }

    /// A sleep whose suspend could not hand the fan back, through the loop.
    ///
    /// The fan follows its curve; the hand-back is refused from the suspend
    /// on, as a chip refuses while another process holds its bus; and while the
    /// machine sleeps the configuration either takes the fan off its curve
    /// or leaves it on. The machine wakes, the loop catches up with the wake
    /// (`Machine::slept` turns false), and only then do the refusals end.
    ///
    /// Returns the simulator, the machine and how many hand-backs the
    /// simulator had taken at the wake, with the loop stopped and nothing
    /// done to the machine after it - the clean stop is the caller's.
    fn a_suspend_that_could_not_hand_back(still_named: bool) -> (SharedMock, Shared, usize) {
        let control = MockBackend::control_id();
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        let board = Board::new();
        let stopping = Stopping::new();

        let at_the_wake = std::thread::scope(|scope| {
            scope.spawn(|| {
                Regulating {
                    machine: &machine,
                    heartbeat: &Heartbeat::new(),
                    board: &board,
                    history: &Recorder::new(60, 1000),
                    settings: &settings,
                    calibrations: &Desk::new(),
                    rescan: &Rescan::default(),
                    released: &ipc::Release::default(),
                    reclaim: &ipc::Reclaim::default(),
                    anchored: &slots::Anchored::default(),
                    emergency: Some(emergency::for_simulator()),
                    devices: emergency::Devices::default(),
                    guarded: true,
                    secured: true,
                    cycle_ms: 10,
                    sampling: &testing::nothing_sampled(),
                }
                .run(&inventory, &stopping)
            });
            let passes = |more: u64| {
                let from = board.frame().0;
                assert!(
                    testing::waited_for(|| board.frame().0 >= from + more),
                    "the loop should run on"
                );
            };
            assert!(
                testing::waited_for(|| mock.with(|mock| mock.last_written(&control)).is_some()),
                "the loop should regulate before the sleep"
            );

            mock.with(|mock| mock.refuse_restores = usize::MAX);
            machine.on_power_event(PowerEvent::Suspending);
            assert_eq!(
                machine.lock().held(),
                vec![control.clone()],
                "the suspend could not hand it back"
            );
            if !still_named {
                let mut config = settings.current();
                config.profiles[0]
                    .assignments
                    .insert(control.as_str().to_owned(), hwcockpit_config::Mode::Auto);
                settings
                    .writable()
                    .expect("a readable configuration may be written")
                    .put(config.revision, config, "test", true)
                    .expect("the change should be storable");
            }
            passes(3);

            machine.on_power_event(PowerEvent::Resumed);
            assert!(
                testing::waited_for(|| !machine.lock().slept()),
                "the loop should catch up with the wake"
            );
            passes(2);
            let at_the_wake = mock.with(|mock| mock.restore_calls);
            mock.with(|mock| mock.refuse_restores = 0);
            passes(5);
            stopping.ask();
            at_the_wake
        });
        (mock, machine, at_the_wake)
    }

    /// A fan the suspend could not hand back is still driven after the wake,
    /// and a plan that no longer names it hands it back - it used to be
    /// forgotten with everything else the loop counted as driven, and held its
    /// last duty until the service stopped (found on 2026-10-19).
    #[test]
    fn a_fan_the_suspend_could_not_hand_back_is_handed_back_after_the_wake() {
        let control = MockBackend::control_id();
        let (mock, machine, at_the_wake) = a_suspend_that_could_not_hand_back(false);

        assert!(
            machine.lock().held().is_empty(),
            "handed back, and out of the state file"
        );
        assert_eq!(
            mock.with(|mock| mock.last_written(&control)),
            None,
            "nothing of the service's left on it"
        );
        assert!(
            mock.with(|mock| mock.restore_calls) > at_the_wake,
            "handed back once the refusals ended"
        );
    }

    /// The other half: a fan the suspend could not hand back and the plan
    /// still names is driven on after the wake and not handed back for it -
    /// and the clean stop still hands it back.
    #[test]
    fn a_fan_the_suspend_could_not_hand_back_is_driven_on_after_the_wake() {
        let control = MockBackend::control_id();
        let (mock, machine, at_the_wake) = a_suspend_that_could_not_hand_back(true);

        assert_eq!(
            mock.with(|mock| mock.restore_calls),
            at_the_wake,
            "not handed back while its curve has it"
        );
        assert!(
            mock.with(|mock| mock.last_written(&control)).is_some(),
            "its curve drives it"
        );
        assert_eq!(machine.lock().held(), vec![control.clone()]);

        machine.lock().finish();
        assert!(machine.lock().held().is_empty(), "the stop hands it back");
        assert_eq!(mock.with(|mock| mock.last_written(&control)), None);
    }

    #[test]
    fn a_loop_asked_to_stop_before_it_starts_still_regulates_once() {
        // The pass happens, then the wait ends it. Stopping before the first
        // write would be a service that starts and leaves the fans wherever
        // the firmware had them - correct, but it would never regulate at all
        // on a machine that stops it quickly.
        let scratch = Scratch::new();
        let (machine, inventory, _mock) = simulated(&scratch);
        let stopping = Stopping::new();
        stopping.ask();

        let cycles = Regulating {
            machine: &machine,
            heartbeat: &Heartbeat::new(),
            board: &Board::new(),
            history: &Recorder::new(60, 1000),
            settings: &following_a_curve(&scratch),
            calibrations: &Desk::new(),
            rescan: &Rescan::default(),
            released: &ipc::Release::default(),
            reclaim: &ipc::Reclaim::default(),
            anchored: &slots::Anchored::default(),
            emergency: Some(emergency::for_simulator()),
            devices: emergency::Devices::default(),
            guarded: true,
            secured: true,
            cycle_ms: 60_000,
            sampling: &testing::nothing_sampled(),
        }
        .run(&inventory, &stopping);
        assert_eq!(cycles, 1);
    }

    /// The point of the whole write path: somebody saves a curve and the fan
    /// follows it, without the service being restarted.
    #[test]
    fn a_configuration_saved_while_the_loop_runs_takes_effect() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = nothing_assigned(&scratch);
        let stopping = Stopping::new();

        let writer = settings.clone();
        let asker = stopping.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            let mut config = writer.current();
            config.profiles[0].assignments.insert(
                MockBackend::control_id().as_str().to_owned(),
                hwcockpit_config::Mode::Manual { percent: 77.0 },
            );
            writer
                .writable()
                .expect("a readable configuration may be written")
                .put(0, config, "test", true)
                .expect("the change should be storable");
            std::thread::sleep(Duration::from_millis(150));
            asker.ask();
        });

        Regulating {
            machine: &machine,
            heartbeat: &Heartbeat::new(),
            board: &Board::new(),
            history: &Recorder::new(60, 1000),
            settings: &settings,
            calibrations: &Desk::new(),
            rescan: &Rescan::default(),
            released: &ipc::Release::default(),
            reclaim: &ipc::Reclaim::default(),
            anchored: &slots::Anchored::default(),
            emergency: Some(emergency::for_simulator()),
            devices: emergency::Devices::default(),
            guarded: true,
            secured: true,
            cycle_ms: 10,
            sampling: &testing::nothing_sampled(),
        }
        .run(&inventory, &stopping);

        assert_eq!(
            mock.with(|mock| mock.last_written(&MockBackend::control_id())),
            Some(Duty::new(77.0)),
            "the fan should be following the configuration that was saved"
        );
    }

    /// A bus another program holds for good is said, in the status, and no fan
    /// behind it is taken over (ADR-0083). Once it lets go, the state is gone
    /// and the fan follows its curve.
    #[test]
    fn a_bus_held_by_another_program_is_reported_and_nothing_taken_over() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        mock.with(|mock| mock.busy = true);

        let board = regulate_for_a_while(
            &machine,
            &inventory,
            &settings,
            (Some(emergency::for_simulator()), true),
        );
        assert_eq!(board.status().busy, vec!["mock/board".to_owned()]);
        assert_eq!(
            mock.with(|mock| mock.last_written(&MockBackend::control_id())),
            None
        );
        assert_eq!(machine.lock().held(), [] as [ControlId; 0]);

        mock.with(|mock| mock.busy = false);
        let board = regulate_for_a_while(
            &machine,
            &inventory,
            &settings,
            (Some(emergency::for_simulator()), true),
        );
        assert_eq!(board.status().busy, [] as [String; 0]);
        assert!(
            mock.with(|mock| mock.last_written(&MockBackend::control_id()))
                .is_some()
        );
    }

    /// ADR-0220: a bus held while an output of its source is taken over raises
    /// `bus_held` once the watchdog's patience has passed - one alarm, about
    /// that source - and nothing is written meanwhile: neither the curve's
    /// duty, nor the handback, nor full speed reaches it.
    ///
    /// Four seconds of the loop, because the patience is three at the
    /// least (`watchdog::SHORTEST_STALL`) and a pass stands for no more than
    /// its cycle.
    #[test]
    fn a_bus_held_while_an_output_is_taken_over_is_an_alarm_and_nothing_is_written() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        regulate_for_a_while(
            &machine,
            &inventory,
            &settings,
            (Some(emergency::for_simulator()), true),
        );
        assert_eq!(machine.lock().held(), [MockBackend::control_id()]);
        let before = mock.with(|mock| mock.last_written(&MockBackend::control_id()));
        assert!(before.is_some(), "taken over and driven");

        mock.with(|mock| mock.busy = true);
        let board = regulate_for(
            &machine,
            &inventory,
            &settings,
            (Some(emergency::for_simulator()), true, true),
            Duration::from_secs(4),
        );
        mock.with(|mock| mock.busy = false);

        // The rule's source is behind the same bus, so the alarm that it is
        // lost stands beside this one; it is not what the test is about.
        let alarms = board.alarms().list();
        let held: Vec<_> = alarms
            .iter()
            .filter(|alarm| alarm.code == "bus_held")
            .collect();
        assert_eq!(held.len(), 1, "{alarms:?}");
        assert_eq!(held[0].priority, "high");
        assert_eq!(held[0].source.as_deref(), Some("mock/board"));
        assert_eq!(
            mock.with(|mock| mock.last_written(&MockBackend::control_id())),
            before,
            "nothing reached the output while the bus was held"
        );
    }

    /// ADR-0223: an output whose writes keep failing is handed back once they
    /// have failed for the watchdog's patience - the alarm
    /// `control_undriveable` raised, the frame's reason `undriveable`, the
    /// status naming it - and it stays with its firmware when its writes would
    /// work again, until somebody takes it back.
    ///
    /// Four and a half seconds of the loop: the patience is three at the
    /// least (`watchdog::SHORTEST_STALL`), and a pass stands for no more than
    /// its cycle.
    #[test]
    fn an_output_whose_writes_keep_failing_is_handed_back_and_stays_so_until_taken_back() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        let control = MockBackend::control_id();
        let rule = || (Some(emergency::for_simulator()), true);
        regulate_for_a_while(&machine, &inventory, &settings, rule());
        assert_eq!(machine.lock().held(), std::slice::from_ref(&control));

        mock.with(|mock| mock.refuse_writes = true);
        let board = regulate_for(
            &machine,
            &inventory,
            &settings,
            (Some(emergency::for_simulator()), true, true),
            Duration::from_millis(4500),
        );
        mock.with(|mock| {
            assert_eq!(mock.restore_calls, 1, "handed back once");
            assert_eq!(mock.last_written(&control), None);
        });
        assert_eq!(
            machine.lock().undriveable(),
            [(control.clone(), machine::Undriveable::WithFirmware)]
        );
        assert!(
            machine.lock().held().is_empty(),
            "nothing left to hand back"
        );
        let status = board.status();
        assert_eq!(status.undriveable, [control.as_str().to_owned()]);
        let alarms: Vec<_> = status
            .alarms
            .iter()
            .filter(|alarm| alarm.code == "control_undriveable")
            .collect();
        assert_eq!(alarms.len(), 1, "{:?}", status.alarms);
        assert_eq!(alarms[0].priority, "high");
        assert_eq!(alarms[0].source.as_deref(), Some(control.as_str()));
        assert_eq!(board.read_for_test(), [(None, "undriveable".to_owned())]);

        // The register takes values again; the output stays with its
        // firmware all the same.
        mock.with(|mock| mock.refuse_writes = false);
        let board = regulate_for_a_while(&machine, &inventory, &settings, rule());
        assert_eq!(mock.with(|mock| mock.last_written(&control)), None);
        assert_eq!(board.read_for_test(), [(None, "undriveable".to_owned())]);

        // Taken back: the curve has it again.
        assert!(machine.lock().reclaim(&control));
        let board = regulate_for_a_while(&machine, &inventory, &settings, rule());
        assert!(mock.with(|mock| mock.last_written(&control)).is_some());
        assert_eq!(
            board.read_for_test().first().map(|(_, why)| why.as_str()),
            Some("curve")
        );
        assert!(board.status().undriveable.is_empty(), "taken back");
    }

    /// A write refused for a held bus is not counted towards giving the output
    /// up (ADR-0223): that bus has its own alarm (ADR-0220), and the output
    /// takes its curve again the moment it is free.
    #[test]
    fn a_held_bus_does_not_give_an_output_up() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        regulate_for_a_while(
            &machine,
            &inventory,
            &settings,
            (Some(emergency::for_simulator()), true),
        );
        mock.with(|mock| mock.busy = true);
        regulate_for(
            &machine,
            &inventory,
            &settings,
            (Some(emergency::for_simulator()), true, true),
            Duration::from_secs(4),
        );
        mock.with(|mock| mock.busy = false);
        assert!(
            machine.lock().undriveable().is_empty(),
            "a held bus gives nothing up"
        );
    }

    /// ADR-0223, in the loop: a rule whose source does not deliver hands the
    /// output it took over back to its firmware once the grace time has
    /// passed - shortened here to a third of a second, the loop running in real
    /// time - and the status says why nothing is regulated.
    #[test]
    fn a_rule_without_its_source_for_the_grace_time_hands_the_output_back() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        let mut given = emergency::for_simulator();
        given.rule.sources =
            vec![hwcockpit_engine::model::SensorId::new("cpu/0/temp/package").expect("id")];
        given.lost_grace_s = 0.3;

        let board = regulate_for(
            &machine,
            &inventory,
            &settings,
            (Some(given), true, true),
            Duration::from_millis(900),
        );

        mock.with(|mock| {
            assert!(mock.restore_calls >= 1, "taken over, then handed back");
            assert_eq!(mock.last_written(&MockBackend::control_id()), None);
        });
        let status = board.status();
        assert!(!status.regulating);
        assert_eq!(status.holding.as_deref(), Some("emergency_source_lost"));
        assert_eq!(status.emergency_state, "source_lost");
        assert_eq!(board.read_for_test(), [(None, "source_lost".to_owned())]);
    }

    /// The simulated fan as a pump following the curve of
    /// [`following_a_curve`]: never below its floor of sixty (ADR-0079).
    fn a_pump_following_a_curve(scratch: &Scratch) -> Settings {
        let settings = nothing_assigned(scratch);
        let mut config = settings.current();
        let control = MockBackend::control_id().as_str().to_owned();
        config.curves.push(hwcockpit_config::CurveDef::Linear {
            id: "test".to_owned(),
            name: "Test".to_owned(),
            profile: "standard".to_owned(),
            sensor: "mock/board/temp/1".to_owned(),
            min_celsius: 40.0,
            max_celsius: 80.0,
            min_percent: 20.0,
            max_percent: 100.0,
            hysteresis: hwcockpit_config::Hysteresis::default(),
            output: hwcockpit_config::Output::Percent,
        });
        config.profiles[0].assignments.insert(
            control.clone(),
            hwcockpit_config::Mode::Curve {
                curve: "test".to_owned(),
            },
        );
        config.controls.insert(
            control,
            hwcockpit_config::ControlConfig {
                role: Some(hwcockpit_config::FanRole::Pump),
                // Somebody's, as a pump on a curve needs one.
                params: hwcockpit_config::ControlParams {
                    minimum: hwcockpit_config::PUMP_FLOOR,
                    ..hwcockpit_config::ControlParams::default()
                },
                ..hwcockpit_config::ControlConfig::default()
            },
        );
        settings
            .writable()
            .expect("a fresh configuration is writable")
            .put(0, config, "test", true)
            .expect("the configuration should be storable");
        settings
    }

    /// ADR-0255 in the loop: a pump that stands although it is driven runs
    /// every output at full - here the only one, the standing pump itself -
    /// with the reason `stall_full`, from the pass after its alarm is raised;
    /// once it has turned again for as long as clears the alarm, it follows its
    /// curve again. The alarm's twenty seconds and five are a fifth of a second
    /// each here, the loop running in real time.
    #[test]
    fn a_pump_that_stands_runs_the_outputs_at_full_until_it_turns_again() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        mock.with(|mock| {
            mock.set_temperature(45.0);
            mock.stalled = true;
        });
        let settings = a_pump_following_a_curve(&scratch);

        let board = Board::new();
        board.alarms().hurry_stalls(0.2, 0.2);
        let stopping = Stopping::new();
        let asker = stopping.clone();
        let watching = board.clone();
        let watched = mock.clone();
        let seen = std::thread::spawn(move || {
            let full = [(Some(100.0), "stall_full".to_owned())];
            let floor = [(Some(60.0), "curve".to_owned())];
            let first = testing::waited_for(|| watching.read_for_test() == floor);
            let reacted = testing::waited_for(|| watching.read_for_test() == full);
            let alarm = watching
                .status()
                .alarms
                .into_iter()
                .find(|alarm| alarm.code == "pump_stopped");
            let written = watched.with(|mock| mock.last_written(&MockBackend::control_id()));
            watched.with(|mock| mock.stalled = false);
            let back = testing::waited_for(|| watching.read_for_test() == floor);
            let after = watching.status().alarms;
            asker.ask();
            (first, reacted, alarm, written, back, after)
        });
        Regulating {
            machine: &machine,
            heartbeat: &Heartbeat::new(),
            board: &board,
            history: &Recorder::new(60, 1000),
            settings: &settings,
            calibrations: &Desk::new(),
            rescan: &Rescan::default(),
            released: &ipc::Release::default(),
            reclaim: &ipc::Reclaim::default(),
            anchored: &slots::Anchored::default(),
            emergency: Some(emergency::for_simulator()),
            devices: emergency::Devices::default(),
            guarded: true,
            secured: true,
            cycle_ms: 10,
            sampling: &testing::nothing_sampled(),
        }
        .run(&inventory, &stopping);
        let (first, reacted, alarm, written, back, after) = seen.join().expect("the test thread");

        assert!(first, "the pump follows its curve, at its floor, first");
        assert!(
            reacted,
            "at full for the stopped pump: {:?}",
            board.read_for_test()
        );
        let alarm = alarm.expect("the alarm that brought it");
        assert_eq!(alarm.priority, "high");
        assert_eq!(alarm.state, "active_unacknowledged");
        assert_eq!(written, Some(Duty::FULL), "written, not only said");
        assert!(back, "on its curve again: {:?}", board.read_for_test());
        assert!(
            after
                .iter()
                .all(|alarm| alarm.state == "cleared_unacknowledged"),
            "the alarm cleared: {after:?}"
        );
        assert!(!board.status().emergency, "no emergency at any point");
    }

    /// ADR-0223: a state file of this boot that cannot be read leaves the run
    /// writing nothing, with `state_unreadable` in the status and as a high
    /// alarm - and on request every output runs at full without a saved state,
    /// which nothing of this run hands back: not the stop, and the file stays
    /// as it was.
    #[test]
    fn an_unreadable_state_file_holds_the_run_and_full_speed_is_asked_for() {
        let scratch = Scratch::new();
        let path = scratch.store_path();
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
        std::fs::write(&path, b"{ not json").expect("a damaged file");
        let (machine, inventory, mock) = simulated(&scratch);
        assert!(machine.lock().unreadable());
        let settings = following_a_curve(&scratch);
        let control = MockBackend::control_id();

        let board = Board::new();
        let stopping = Stopping::new();
        let asker = stopping.clone();
        let asking = board.clone();
        let watched = mock.clone();
        let held_before = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            let before = watched.with(|mock| mock.last_written(&MockBackend::control_id()));
            let status = asking.status();
            asking.ask_all_full();
            testing::waited_for(|| asking.status().all_full);
            std::thread::sleep(Duration::from_millis(30));
            asker.ask();
            (before, status)
        });
        Regulating {
            machine: &machine,
            heartbeat: &Heartbeat::new(),
            board: &board,
            history: &Recorder::new(60, 1000),
            settings: &settings,
            calibrations: &Desk::new(),
            rescan: &Rescan::default(),
            released: &ipc::Release::default(),
            reclaim: &ipc::Reclaim::default(),
            anchored: &slots::Anchored::default(),
            emergency: Some(emergency::for_simulator()),
            devices: emergency::Devices::default(),
            guarded: true,
            secured: true,
            cycle_ms: 10,
            sampling: &testing::nothing_sampled(),
        }
        .run(&inventory, &stopping);
        let (before, held) = held_before.join().expect("the test thread");

        assert_eq!(before, None, "nothing written before it was asked for");
        assert!(!held.regulating);
        assert_eq!(held.holding.as_deref(), Some("state_unreadable"));
        let alarm = held
            .alarms
            .iter()
            .find(|alarm| alarm.code == "state_unreadable")
            .expect("the alarm");
        assert_eq!(alarm.priority, "high");

        assert_eq!(
            mock.with(|mock| mock.last_written(&control)),
            Some(Duty::FULL)
        );
        assert!(board.status().all_full);
        assert_eq!(
            board.read_for_test(),
            [(Some(100.0), "all_full".to_owned())],
            "the frame says what the fan was given"
        );
        machine.lock().finish();
        mock.with(|mock| {
            assert_eq!(mock.restore_calls, 0, "nothing handed back");
            assert_eq!(mock.last_written(&control), Some(Duty::FULL));
        });
        assert_eq!(
            std::fs::read(&path).expect("the file"),
            b"{ not json",
            "the record is kept as it was"
        );
    }

    /// A chip busy when the service started answers later, and the loop then
    /// regulates its fan - without a restart, and without anything handed back
    /// for it.
    #[test]
    fn a_backend_that_answers_late_is_regulated() {
        let scratch = Scratch::new();
        let mock = SharedMock::new();
        mock.with(|mock| mock.refuse_enumerations = 1);
        let mut backends = Backends::new();
        backends
            .add(Box::new(mock.clone()))
            .expect("the simulator is the only backend here");
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        let (driver, _) = Driver::start(store, &mut backends);
        let mut busy = Machine::new(backends, driver);
        busy.ask_again_after(Duration::from_millis(20));
        let (inventory, problems) = busy.enumerate();
        assert_eq!(problems.len(), 1, "the chip was busy");
        assert_eq!(
            inventory.controls,
            [] as [hwcockpit_engine::ControlDescriptor; 0]
        );
        let machine = Shared::new(busy);

        let board = regulate_for_a_while(
            &machine,
            &inventory,
            &following_a_curve(&scratch),
            (Some(emergency::for_simulator()), true),
        );

        assert!(
            mock.with(|mock| mock.last_written(&MockBackend::control_id()))
                .is_some(),
            "the fan of the chip that answered late should be driven"
        );
        let (_, frame) = board.frame();
        assert_eq!(frame.c.first().map(|(_, why)| why.as_str()), Some("curve"));
    }

    /// A save is not a start: a fan held at 30 % and then asked for 90 % climbs
    /// at its step limit, rather than being kicked there by a loop that forgot
    /// it was already running.
    #[test]
    fn a_saved_configuration_does_not_kick_a_running_fan() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = nothing_assigned(&scratch);
        let held_at = |percent: f32| {
            let mut config = settings.current();
            config
                .controls
                .entry(MockBackend::control_id().as_str().to_owned())
                .or_default()
                .params
                .step_up = Some(10.0);
            config.profiles[0].assignments.insert(
                MockBackend::control_id().as_str().to_owned(),
                hwcockpit_config::Mode::Manual { percent },
            );
            config
        };
        let first = held_at(30.0);
        settings
            .writable()
            .expect("a fresh configuration is writable")
            .put(0, first, "test", true)
            .expect("the configuration should be storable");
        let second = held_at(90.0);

        let writer = settings.clone();
        let stopping = Stopping::new();
        let asker = stopping.clone();
        let watched = mock.clone();
        std::thread::spawn(move || {
            // Running first, at the 30 % it was given. Waited for rather than
            // slept for: with the whole suite at once the loop may not have
            // made its first pass yet, and a fan saved to 90 % before it ever
            // ran is started there - rightly.
            testing::waited_for(|| {
                watched
                    .with(|mock| mock.last_written(&MockBackend::control_id()))
                    .is_some()
            });
            let revision = writer.current().revision;
            writer
                .writable()
                .expect("a readable configuration may be written")
                .put(revision, second, "test", true)
                .expect("the change should be storable");
            std::thread::sleep(Duration::from_millis(150));
            asker.ask();
        });

        Regulating {
            machine: &machine,
            heartbeat: &Heartbeat::new(),
            board: &Board::new(),
            history: &Recorder::new(60, 1000),
            settings: &settings,
            calibrations: &Desk::new(),
            rescan: &Rescan::default(),
            released: &ipc::Release::default(),
            reclaim: &ipc::Reclaim::default(),
            anchored: &slots::Anchored::default(),
            emergency: Some(emergency::for_simulator()),
            devices: emergency::Devices::default(),
            guarded: true,
            secured: true,
            cycle_ms: 10,
            sampling: &testing::nothing_sampled(),
        }
        .run(&inventory, &stopping);

        let last = mock
            .with(|mock| mock.last_written(&MockBackend::control_id()))
            .expect("the fan was driven");
        assert!(
            last.percent() > 30.0 && last.percent() < 50.0,
            "the fan should be climbing from 30 % at 10 %/s, found {} %",
            last.percent()
        );
    }

    /// The other direction, and the one that matters more: a control taken off
    /// its curve goes back to the board at once. Leaving it at the last duty
    /// it was written would be a fan stuck wherever the editor left it.
    #[test]
    fn a_control_taken_off_its_curve_is_handed_back() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        let stopping = Stopping::new();

        let writer = settings.clone();
        let asker = stopping.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            let mut config = writer.current();
            config.profiles[0].assignments.insert(
                MockBackend::control_id().as_str().to_owned(),
                hwcockpit_config::Mode::Auto,
            );
            let base = config.revision;
            writer
                .writable()
                .expect("a readable configuration may be written")
                .put(base, config, "test", true)
                .expect("the change should be storable");
            std::thread::sleep(Duration::from_millis(150));
            asker.ask();
        });

        Regulating {
            machine: &machine,
            heartbeat: &Heartbeat::new(),
            board: &Board::new(),
            history: &Recorder::new(60, 1000),
            settings: &settings,
            calibrations: &Desk::new(),
            rescan: &Rescan::default(),
            released: &ipc::Release::default(),
            reclaim: &ipc::Reclaim::default(),
            anchored: &slots::Anchored::default(),
            emergency: Some(emergency::for_simulator()),
            devices: emergency::Devices::default(),
            guarded: true,
            secured: true,
            cycle_ms: 10,
            sampling: &testing::nothing_sampled(),
        }
        .run(&inventory, &stopping);

        assert_eq!(
            mock.with(|mock| mock.last_written(&MockBackend::control_id())),
            None,
            "the control should have been handed back, not left where it was"
        );
    }

    /// A restart within the boot, after a run that did not stop cleanly: the
    /// fan it left taken over is adopted from the state file - and since
    /// nothing drives it now, it goes back to the board on the first cycle,
    /// not at the stop.
    #[test]
    fn a_control_an_earlier_run_left_driven_is_handed_back_if_nothing_drives_it() {
        let scratch = Scratch::new();
        {
            let (machine, _, _) = simulated(&scratch);
            machine
                .lock()
                .write(&MockBackend::control_id(), Duty::new(90.0))
                .expect("driven");
            // Dropped without `finish`: the run that ended badly.
        }

        let (machine, inventory, mock) = simulated(&scratch);
        assert_eq!(machine.lock().held(), vec![MockBackend::control_id()]);
        let stopping = Stopping::new();
        let asker = stopping.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            asker.ask();
        });

        Regulating {
            machine: &machine,
            heartbeat: &Heartbeat::new(),
            board: &Board::new(),
            history: &Recorder::new(60, 1000),
            settings: &nothing_assigned(&scratch),
            calibrations: &Desk::new(),
            rescan: &Rescan::default(),
            released: &ipc::Release::default(),
            reclaim: &ipc::Reclaim::default(),
            anchored: &slots::Anchored::default(),
            emergency: Some(emergency::for_simulator()),
            devices: emergency::Devices::default(),
            guarded: true,
            secured: true,
            cycle_ms: 10,
            sampling: &testing::nothing_sampled(),
        }
        .run(&inventory, &stopping);

        assert_eq!(mock.with(|mock| mock.restore_calls), 1);
        assert!(
            machine.lock().held().is_empty(),
            "nothing left to hand back"
        );
    }

    /// Runs the simulator's loop for a while with the given rule and
    /// safeguards, and returns what the window would read.
    fn regulate_for_a_while(
        machine: &Shared,
        inventory: &Inventory,
        settings: &Settings,
        (emergency, guarded): (Option<emergency::Given>, bool),
    ) -> Board {
        regulate_in(machine, inventory, settings, (emergency, guarded, true))
    }

    /// The same, with the data directory the service's own or not
    /// (ADR-0221).
    fn regulate_in(
        machine: &Shared,
        inventory: &Inventory,
        settings: &Settings,
        safeguards: (Option<emergency::Given>, bool, bool),
    ) -> Board {
        regulate_for(
            machine,
            inventory,
            settings,
            safeguards,
            Duration::from_millis(80),
        )
    }

    /// The same, for as long as `lasting`.
    fn regulate_for(
        machine: &Shared,
        inventory: &Inventory,
        settings: &Settings,
        (emergency, guarded, secured): (Option<emergency::Given>, bool, bool),
        lasting: Duration,
    ) -> Board {
        let board = Board::new();
        let stopping = Stopping::new();
        let asker = stopping.clone();
        std::thread::spawn(move || {
            std::thread::sleep(lasting);
            asker.ask();
        });
        Regulating {
            machine,
            heartbeat: &Heartbeat::new(),
            board: &board,
            history: &Recorder::new(60, 1000),
            settings,
            calibrations: &Desk::new(),
            rescan: &Rescan::default(),
            released: &ipc::Release::default(),
            reclaim: &ipc::Reclaim::default(),
            anchored: &slots::Anchored::default(),
            emergency,
            devices: emergency::Devices::default(),
            guarded,
            secured,
            cycle_ms: 10,
            sampling: &testing::nothing_sampled(),
        }
        .run(inventory, &stopping);
        board
    }

    /// No source for the emergency rule, nothing taken over (ADR-0020): a curve
    /// assigned to the fan changes nothing, and the status says why.
    #[test]
    fn without_an_emergency_rule_no_fan_is_taken_over() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);

        let board = regulate_for_a_while(&machine, &inventory, &settings, (None, true));

        mock.with(|mock| {
            assert_eq!(mock.last_written(&MockBackend::control_id()), None);
        });
        assert_eq!(machine.lock().held(), [] as [ControlId; 0]);
        let status = board.status();
        assert!(!status.regulating);
        assert_eq!(status.holding.as_deref(), Some("emergency_unarmed"));
    }

    /// No watchdog or no suspend notification, nothing taken over either
    /// (ADR-0082) - with an emergency rule armed and a curve assigned, which is
    /// exactly the machine that used to be regulated unwatched.
    #[test]
    fn without_a_safeguard_no_fan_is_taken_over() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);

        let board = regulate_for_a_while(
            &machine,
            &inventory,
            &settings,
            (Some(emergency::for_simulator()), false),
        );

        mock.with(|mock| {
            assert_eq!(mock.last_written(&MockBackend::control_id()), None);
        });
        assert_eq!(machine.lock().held(), [] as [ControlId; 0]);
        let status = board.status();
        assert!(!status.regulating);
        assert_eq!(status.holding.as_deref(), Some("unguarded"));
    }

    /// A data directory that was not made the service's own: nothing taken
    /// over, with the rule armed, both safeguards running and a curve
    /// assigned - the run only reads, and the status says why (ADR-0221).
    #[test]
    fn without_a_data_directory_of_its_own_no_fan_is_taken_over() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);

        let board = regulate_in(
            &machine,
            &inventory,
            &settings,
            (Some(emergency::for_simulator()), true, false),
        );

        mock.with(|mock| {
            assert_eq!(mock.last_written(&MockBackend::control_id()), None);
        });
        assert_eq!(machine.lock().held(), [] as [ControlId; 0]);
        let status = board.status();
        assert!(!status.regulating);
        assert_eq!(status.holding.as_deref(), Some("data_directory_unsafe"));
    }

    /// The data directory comes before the safeguards and the rule, and each
    /// is said by its own code (ADR-0221, ADR-0082, ADR-0020).
    #[test]
    fn the_data_directory_is_the_first_reason_nothing_is_taken_over() {
        assert_eq!(
            control::unarmed(false, false, false),
            Some("data_directory_unsafe")
        );
        assert_eq!(control::unarmed(true, false, false), Some("unguarded"));
        assert_eq!(
            control::unarmed(true, true, false),
            Some("emergency_unarmed")
        );
        assert_eq!(control::unarmed(true, true, true), None);
        assert!(secured(true));
        assert!(!secured(false));
    }

    /// The start says why when a safeguard is missing, and goes on only when
    /// both are there (ADR-0082) - and the watch over a start that adopted
    /// outputs, where there is one to run (ADR-0256; decided on 2026-11-20).
    #[test]
    fn a_takeover_needs_both_safeguards() {
        assert!(guarded(true, true, true));
        assert!(!guarded(false, true, true));
        assert!(!guarded(true, false, true));
        assert!(!guarded(false, false, true));
        assert!(!guarded(true, true, false));
        assert!(!guarded(false, false, false));
    }

    /// Through the loop (decided on 2026-11-20): a start whose watch could
    /// not be started is unguarded, and what a run before it left driven is
    /// handed back at the loop's first pass and taken over no more - the
    /// curve writes nothing, the status says `unguarded` - rather than driven
    /// on with nothing watching the start (`guarded`,
    /// `watchdog::start_guarded`).
    #[test]
    fn an_unguarded_start_hands_back_what_a_run_before_it_left_driven() {
        let scratch = Scratch::new();
        {
            let (machine, _, _) = simulated(&scratch);
            machine
                .lock()
                .write(&MockBackend::control_id(), Duty::new(90.0))
                .expect("driven");
            // Dropped without `finish`: the run that ended badly.
        }

        let (machine, inventory, mock) = simulated(&scratch);
        assert_eq!(machine.lock().held(), vec![MockBackend::control_id()]);
        let board = regulate_for_a_while(
            &machine,
            &inventory,
            &following_a_curve(&scratch),
            (Some(emergency::for_simulator()), false),
        );

        assert_eq!(mock.with(|mock| mock.restore_calls), 1, "handed back once");
        assert_eq!(
            mock.with(|mock| mock.last_written(&MockBackend::control_id())),
            None,
            "and not written since"
        );
        assert!(machine.lock().held().is_empty(), "nothing taken over");
        assert_eq!(board.status().holding.as_deref(), Some("unguarded"));
    }

    /// Nought degrees from the rule's source is a read that went wrong, not a
    /// cold processor (ADR-0081): the rule says its source is lost rather than
    /// standing armed, and the curve on that sensor goes to its error behaviour
    /// rather than to its lowest duty - saying that its source is not believed,
    /// rather than silent (ADR-0206).
    #[test]
    fn a_source_at_nought_degrees_counts_as_lost() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        mock.with(|mock| mock.set_temperature(0.0));

        let board = regulate_for_a_while(
            &machine,
            &inventory,
            &settings,
            (Some(emergency::for_simulator()), true),
        );

        let (_, frame) = board.frame();
        assert_eq!(
            frame.c.first(),
            Some(&(None, "implausible".to_owned())),
            "{frame:?}"
        );
        assert_eq!(board.status().emergency_state, "source_lost");
    }

    /// Hot for three readings in a row: the fan goes to full, the frame says
    /// why, and the status says the rule is in force (ADR-0020).
    #[test]
    fn an_emergency_brings_the_fan_to_full_through_the_loop() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        // Past the simulator's limit of 100.
        mock.with(|mock| mock.set_temperature(120.0));

        let board = regulate_for_a_while(
            &machine,
            &inventory,
            &settings,
            (Some(emergency::for_simulator()), true),
        );

        let (_, frame) = board.frame();
        assert_eq!(
            frame.c.first(),
            Some(&(Some(100.0), "emergency".to_owned())),
            "{frame:?}"
        );
        assert!(board.status().emergency);
    }

    /// The same through the loop, as every program reads it since ADR-0139:
    /// the rule holds one output at full, so it is an emergency - the status
    /// says so and how many, and the alarm stands on the list.
    #[test]
    fn an_emergency_that_moves_a_fan_is_one_for_every_program() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        mock.with(|mock| mock.set_temperature(120.0));

        let board = regulate_for_a_while(
            &machine,
            &inventory,
            &settings,
            (Some(emergency::for_simulator()), true),
        );

        let status = board.status();
        assert!(status.emergency);
        assert_eq!(status.emergency_state, "active");
        assert_eq!(status.emergency_controls, Some(1));
        assert_eq!(
            status
                .alarms
                .iter()
                .map(|alarm| (alarm.code.as_str(), alarm.state.as_str()))
                .collect::<Vec<_>>(),
            [("emergency", "active_unacknowledged")]
        );
    }

    /// ADR-0139: as hot, and nothing for the rule to move - no curve is
    /// assigned. The rule holds all the same, and its state says so; there
    /// is no emergency and no alarm, and no output was written.
    #[test]
    fn a_rule_that_holds_with_nothing_to_move_is_no_emergency() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = nothing_assigned(&scratch);
        mock.with(|mock| mock.set_temperature(120.0));

        let board = regulate_for_a_while(
            &machine,
            &inventory,
            &settings,
            (Some(emergency::for_simulator()), true),
        );

        let (_, frame) = board.frame();
        assert_eq!(
            frame.c.first(),
            Some(&(None, "hardware".to_owned())),
            "{frame:?}"
        );
        mock.with(|mock| {
            assert_eq!(mock.last_written(&MockBackend::control_id()), None);
        });
        let status = board.status();
        assert_eq!(status.emergency_state, "active", "the rule holds");
        assert!(!status.emergency, "and that is no emergency");
        assert_eq!(status.emergency_controls, Some(0));
        assert!(status.holds_and_moves_nothing());
        assert!(status.alarms.is_empty(), "{:?}", status.alarms);
        assert_eq!(status.holding.as_deref(), Some("nothing_assigned"));
    }

    /// Decided on 2026-11-21: a pump on a chip nothing has checked waits for
    /// a consent of its own also where the profile gives it no curve. The
    /// status names it in `uncheckable` - the list "Alle Lüfter auf 100 %"
    /// leaves out (`waiting_for_consent` in `control.rs`) -, and the board
    /// answers for it what `controls.consent` and the refusal of a
    /// calibration and an identification ask (`Board::waits_for_consent`).
    /// Nothing is written to it. On a proven chip it waits for nothing.
    #[test]
    fn a_pump_without_a_curve_on_an_unchecked_chip_waits_for_its_consent() {
        let scratch = Scratch::new();
        let (machine, _, mock) = simulated(&scratch);
        mock.with(|mock| mock.unproven = true);
        let (inventory, _) = machine.lock().enumerate();
        assert!(inventory.controls[0].calibrate_first);
        let control = MockBackend::control_id();
        let settings = nothing_assigned(&scratch);
        let mut config = settings.current();
        config.controls.insert(
            control.as_str().to_owned(),
            hwcockpit_config::ControlConfig {
                role: Some(hwcockpit_config::FanRole::Pump),
                ..hwcockpit_config::ControlConfig::default()
            },
        );
        settings
            .writable()
            .expect("a fresh configuration is writable")
            .put(0, config, "test", true)
            .expect("the configuration should be storable");

        let board = regulate_for_a_while(
            &machine,
            &inventory,
            &settings,
            (Some(emergency::for_simulator()), true),
        );
        let status = board.status();
        assert_eq!(status.uncheckable, [control.as_str()], "{status:?}");
        assert!(board.waits_for_consent(control.as_str()));
        assert!(status.unchecked.is_empty(), "a pump is never calibrated");
        mock.with(|mock| assert_eq!(mock.last_written(&control), None));

        // The chip proven: nothing to wait for.
        mock.with(|mock| mock.unproven = false);
        let (proven, _) = machine.lock().enumerate();
        let board = regulate_for_a_while(
            &machine,
            &proven,
            &settings,
            (Some(emergency::for_simulator()), true),
        );
        assert_eq!(board.status().uncheckable, Vec::<String>::new());
        assert!(!board.waits_for_consent(control.as_str()));
    }

    /// The simulator, for the emergency rule's source, and beside it the fake
    /// NVIDIA card's coolers, taken over as the service does not yet
    /// (ADR-0177) - with the place of the card's first cooler in the layout.
    fn with_a_card(scratch: &Scratch) -> (Shared, Inventory, SharedMock, testing::FakeCard, usize) {
        let mock = SharedMock::new();
        let card = testing::FakeCard::new();
        let mut backends = Backends::new();
        backends
            .add(Box::new(mock.clone()))
            .expect("the simulator, for the rule's source");
        backends
            .add(Box::new(
                nvidia::NvidiaCoolers::of_cards(Arc::new(card.clone()), Duration::from_millis(5))
                    .taking_over(),
            ))
            .expect("the card's coolers beside the simulator");
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        let (driver, _) = Driver::start(store, &mut backends);
        let machine = Shared::new(Machine::new(backends, driver));
        let (inventory, _) = machine.lock().enumerate();
        let at = inventory
            .controls
            .iter()
            .position(|control| control.id.as_str() == "gpu/nvidia/0/cooler/0")
            .expect("the cooler is offered");
        assert!(inventory.controls[at].automatic_of_its_own);
        (machine, inventory, mock, card, at)
    }

    /// A configuration with the card's first cooler at a fixed 60 %, and
    /// nothing else driven.
    fn the_cooler_by_hand(scratch: &Scratch) -> Settings {
        let settings = nothing_assigned(scratch);
        let mut config = settings.current();
        config.profiles[0].assignments.insert(
            "gpu/nvidia/0/cooler/0".to_owned(),
            hwcockpit_config::Mode::Manual { percent: 60.0 },
        );
        settings
            .writable()
            .expect("a fresh configuration is writable")
            .put(0, config, "test", true)
            .expect("the configuration should be storable");
        settings
    }

    /// ADR-0175, and ADR-0041, through the loop: a machine whose only driven
    /// output is an NVIDIA card's cooler. When the rule takes hold the cooler
    /// is handed back to the card's own automatic and never written to full,
    /// the frame says `(null, "emergency")` for it, and that is an output the
    /// rule moved - an emergency for every program, with its alarm, and not the
    /// rule holding "with nothing to move" (ADR-0139).
    ///
    /// Never to full also not by the fallback of `control::hand_back`, which
    /// writes 100 % while a restore fails: the card's backend answers a
    /// restore by asking its writer for the hand-back and does not fail while
    /// the writer lives (`NvidiaCoolers::restore`). The card here is the
    /// fake one, taken over as the service does not yet (ADR-0177).
    #[test]
    fn a_card_handed_back_in_an_emergency_is_moved_and_never_written_to_full() {
        use crate::testing::{CardCall, POLICY_OWN};
        use hwcockpit_hw::gpu::nvapi::POLICY_AUTO;

        /// Asks the loop to stop on the way out however the test ends.
        struct Stop(Stopping);
        impl Drop for Stop {
            fn drop(&mut self) {
                self.0.ask();
            }
        }

        let scratch = Scratch::new();
        let (machine, inventory, mock, card, at) = with_a_card(&scratch);
        let settings = the_cooler_by_hand(&scratch);
        mock.with(|mock| mock.set_temperature(50.0));

        let board = Board::new();
        let stopping = Stopping::new();
        let until = |what: &dyn Fn(&hwcockpit_ipc::SystemStatus) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                let status = board.status();
                if what(&status) {
                    return status;
                }
                assert!(Instant::now() < deadline, "never reached: {status:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let waited = |what: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(20);
            while !what() {
                assert!(
                    Instant::now() < deadline,
                    "never reached: the card at {:?}",
                    card.state()
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        };

        std::thread::scope(|scope| {
            scope.spawn(|| {
                Regulating {
                    machine: &machine,
                    heartbeat: &Heartbeat::new(),
                    board: &board,
                    history: &Recorder::new(60, 1000),
                    settings: &settings,
                    calibrations: &Desk::new(),
                    rescan: &Rescan::default(),
                    released: &ipc::Release::default(),
                    reclaim: &ipc::Reclaim::default(),
                    anchored: &slots::Anchored::default(),
                    emergency: Some(emergency::for_simulator()),
                    devices: emergency::Devices::default(),
                    guarded: true,
                    secured: true,
                    cycle_ms: 10,
                    sampling: &testing::nothing_sampled(),
                }
                .run(&inventory, &stopping);
            });
            let _stop = Stop(stopping.clone());

            // Taken over: the card has the level, set by hand.
            waited(&|| card.state() == (60, 1));
            assert!(!board.status().emergency);

            // Past the simulator's limit of 100.
            mock.with(|mock| mock.set_temperature(120.0));
            let held = until(&|status| {
                status.emergency
                    && status
                        .alarms
                        .first()
                        .is_some_and(|alarm| alarm.state == "active_unacknowledged")
            });
            assert_eq!(held.emergency_state, "active");
            assert_eq!(held.emergency_controls, Some(1), "the card is moved");
            assert!(!held.holds_and_moves_nothing());
            assert_eq!(held.alarms[0].code, "emergency");

            // Back with its own automatic, as the card was found.
            waited(&|| card.state() == (30, POLICY_OWN));
            // And a few passes more under the rule, which must not write it.
            let then = board.status().cycles;
            let later = until(&|status| status.cycles >= then + 5);
            assert!(later.emergency, "the rule holds on");
            let (_, frame) = board.frame();
            let with_its_own = (None, "emergency".to_owned());
            assert_eq!(frame.c.get(at), Some(&with_its_own), "{frame:?}");
        });

        let calls = card.calls();
        assert!(
            calls
                .iter()
                .all(|call| !matches!(call, CardCall::SetLevel(level) if *level != 60)),
            "only the level set by hand was written: {calls:?}"
        );
        let back = calls
            .iter()
            .position(|call| *call == CardCall::HandBack(POLICY_AUTO))
            .expect("handed back");
        assert!(
            calls[back..]
                .iter()
                .all(|call| !matches!(call, CardCall::SetLevel(_))),
            "nothing written after the hand-back: {calls:?}"
        );
        assert_eq!(card.state(), (30, POLICY_OWN));
    }

    /// The reason the board's last frame gives `control`, by its place in
    /// `inventory`.
    fn reason_of(board: &Board, inventory: &Inventory, control: &ControlId) -> Option<String> {
        let place = inventory
            .controls
            .iter()
            .position(|each| each.id == *control)?;
        board
            .read_for_test()
            .get(place)
            .map(|(_, reason)| reason.clone())
    }

    /// Through the loop: a card taken over whose driver, after a reset, refuses
    /// every level is given up on once that has lasted the watchdog's patience
    /// (ADR-0223) - the status naming the cooler `undriveable`, the alarm
    /// `control_undriveable` raised - where the loop used to take the levels it
    /// left in the writer's mailbox for a cooler driven. The card here is the
    /// fake one, taken over as the service does not yet (ADR-0177).
    ///
    /// And where it stands: `unreached` while the card refuses the hand-back
    /// as well, with its firmware once the card has confirmed it - not
    /// `handed_back` from the moment the hand-back was asked for (decided on
    /// 2026-11-18) -, the frame saying the one apart from the other, and the
    /// alarm standing through both (found on 2026-11-20).
    #[test]
    fn a_card_whose_driver_keeps_refusing_levels_is_given_up_through_the_loop() {
        use crate::testing::CardCall;

        /// Asks the loop to stop on the way out however the test ends.
        struct Stop(Stopping);
        impl Drop for Stop {
            fn drop(&mut self) {
                self.0.ask();
            }
        }

        let scratch = Scratch::new();
        let (machine, inventory, mock, card, _) = with_a_card(&scratch);
        let settings = the_cooler_by_hand(&scratch);
        mock.with(|mock| mock.set_temperature(50.0));
        let control = ControlId::new("gpu/nvidia/0/cooler/0").expect("an id");
        let with_its_card = [(control.clone(), machine::Undriveable::WithFirmware)];

        let board = Board::new();
        let stopping = Stopping::new();
        let until = |what: &dyn Fn(&hwcockpit_ipc::SystemStatus) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                let status = board.status();
                if what(&status) {
                    return status;
                }
                assert!(Instant::now() < deadline, "never reached: {status:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };

        std::thread::scope(|scope| {
            scope.spawn(|| {
                Regulating {
                    machine: &machine,
                    heartbeat: &Heartbeat::new(),
                    board: &board,
                    history: &Recorder::new(60, 1000),
                    settings: &settings,
                    calibrations: &Desk::new(),
                    rescan: &Rescan::default(),
                    released: &ipc::Release::default(),
                    reclaim: &ipc::Reclaim::default(),
                    anchored: &slots::Anchored::default(),
                    emergency: Some(emergency::for_simulator()),
                    devices: emergency::Devices::default(),
                    guarded: true,
                    secured: true,
                    cycle_ms: 10,
                    sampling: &testing::nothing_sampled(),
                }
                .run(&inventory, &stopping);
            });
            let _stop = Stop(stopping.clone());

            // Taken over: the card has the level, set by hand.
            let taken = until(&|_| card.state() == (60, 1));
            assert_eq!(taken.undriveable, [] as [String; 0]);

            // A driver reset, after which the driver refuses every level:
            // the writer enumerates the cards again - the same ones - and
            // writes the level afresh, and that is refused round after round.
            card.refuse(true);
            card.reset();
            let given_up = until(&|status| {
                status
                    .alarms
                    .iter()
                    .any(|alarm| alarm.code == "control_undriveable")
            });
            assert_eq!(given_up.undriveable, [control.as_str().to_owned()]);
            let alarm = given_up
                .alarms
                .iter()
                .find(|alarm| alarm.code == "control_undriveable")
                .expect("the alarm");
            assert_eq!(alarm.priority, "high");
            assert_eq!(alarm.source.as_deref(), Some(control.as_str()));

            // Said as what it is: the hand-back is asked for, and the card
            // refuses it as it refuses every level - nothing has reached it
            // (decided on 2026-11-18; `Machine::confirmed_back`).
            assert_eq!(
                machine.lock().undriveable(),
                [(control.clone(), machine::Undriveable::Unreached)]
            );
            // And the frame says it apart from a hand-back that went through
            // (found on 2026-11-20): the alarm was raised from the row that
            // says so.
            let said = || reason_of(&board, &inventory, &control);
            assert_eq!(said().as_deref(), Some("undriveable_unreached"));
            // Once the driver answers again, the card confirms the hand-back,
            // and the next pass finds the cooler with its firmware - given up
            // on still, until somebody takes it back.
            card.refuse(false);
            let back = until(&|_| machine.lock().undriveable() == with_its_card);
            assert_eq!(card.state(), (30, testing::POLICY_OWN));
            assert_eq!(back.undriveable, [control.as_str().to_owned()]);
            let still = until(&|_| said().as_deref() == Some("undriveable"));
            assert!(
                still
                    .alarms
                    .iter()
                    .any(|alarm| alarm.code == "control_undriveable"
                        && alarm.state.starts_with("active"))
            );
        });

        assert_eq!(machine.lock().undriveable(), with_its_card);
        let calls = card.calls();
        let enumerated = calls
            .iter()
            .position(|call| *call == CardCall::EnumerateAgain)
            .expect("enumerated again after the reset");
        assert!(
            calls[enumerated..].contains(&CardCall::SetLevel(60)),
            "the level written afresh, and refused: {calls:?}"
        );
    }

    /// ADR-0139, through the loop: everything is handed to the BIOS while the
    /// rule holds a fan at full. The emergency ends for every program at that
    /// moment although the processor is as hot as before - the rule holds on,
    /// its alarm clears - and when regulation is resumed while it still holds,
    /// it is an emergency again.
    ///
    /// Waits for what the status says rather than for a time, so that a slow
    /// machine makes the test longer and not wrong.
    #[test]
    fn handing_everything_to_the_bios_ends_the_emergency_while_the_rule_holds() {
        /// Asks the loop to stop on the way out however the test ends: a
        /// failed assertion would otherwise leave the loop running, and the
        /// scope waiting for it for good.
        struct Stop(Stopping);
        impl Drop for Stop {
            fn drop(&mut self) {
                self.0.ask();
            }
        }

        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        mock.with(|mock| mock.set_temperature(120.0));

        let board = Board::new();
        let stopping = Stopping::new();
        let released = ipc::Release::default();
        let until = |what: &dyn Fn(&hwcockpit_ipc::SystemStatus) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                let status = board.status();
                if what(&status) {
                    return status;
                }
                assert!(Instant::now() < deadline, "never reached: {status:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };

        std::thread::scope(|scope| {
            scope.spawn(|| {
                Regulating {
                    machine: &machine,
                    heartbeat: &Heartbeat::new(),
                    board: &board,
                    history: &Recorder::new(60, 1000),
                    settings: &settings,
                    calibrations: &Desk::new(),
                    rescan: &Rescan::default(),
                    released: &released,
                    reclaim: &ipc::Reclaim::default(),
                    anchored: &slots::Anchored::default(),
                    emergency: Some(emergency::for_simulator()),
                    devices: emergency::Devices::default(),
                    guarded: true,
                    secured: true,
                    cycle_ms: 10,
                    sampling: &testing::nothing_sampled(),
                }
                .run(&inventory, &stopping);
            });

            let _stop = Stop(stopping.clone());
            // The status takes the rule's state a moment before the alarms
            // take the pass (`Regulating::publish`), so both are waited for.
            let raised = |status: &hwcockpit_ipc::SystemStatus| {
                status.emergency
                    && status
                        .alarms
                        .first()
                        .is_some_and(|alarm| alarm.state == "active_unacknowledged")
            };

            let held = until(&raised);
            assert_eq!(held.emergency_controls, Some(1));
            assert_eq!(held.alarms[0].code, "emergency");

            released.set(true);
            let quiet = until(&|status| !status.emergency);
            assert_eq!(quiet.emergency_state, "active", "the rule has not let go");
            assert_eq!(quiet.emergency_controls, Some(0));
            assert_eq!(quiet.holding.as_deref(), Some("released"));
            assert!(!quiet.regulating);
            // And the frame shows the fan where it is: with its board, not
            // at the 100 % the regulator still decides for it.
            let (_, frame) = board.frame();
            assert_eq!(
                frame.c.first(),
                Some(&(None, "hardware".to_owned())),
                "{frame:?}"
            );
            let cleared = until(&|status| {
                status
                    .alarms
                    .first()
                    .is_some_and(|alarm| alarm.state == "cleared_unacknowledged")
            });
            assert_eq!(cleared.alarms[0].code, "emergency");

            released.set(false);
            let again = until(&raised);
            assert_eq!(again.emergency_controls, Some(1));
            assert_eq!(
                again.alarms[0].id, cleared.alarms[0].id,
                "the same alarm, active again"
            );
        });
    }

    /// ADR-0142: the thresholds somebody sets are the ones the loop runs
    /// with, from the pass after they are stored - and taking them away
    /// gives the rule back to the machine.
    ///
    /// The simulator's rule enters at 100 by itself. At 85 degrees nothing
    /// happens; with an entry of 80 set, the same 85 degrees are an
    /// emergency; with the section gone again, 85 is under the machine's
    /// exit of 90 and the rule lets go.
    #[test]
    fn the_loop_runs_with_the_thresholds_somebody_set() {
        struct Stop(Stopping);
        impl Drop for Stop {
            fn drop(&mut self) {
                self.0.ask();
            }
        }

        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        mock.with(|mock| mock.set_temperature(85.0));

        let board = Board::new();
        let stopping = Stopping::new();
        let until = |what: &dyn Fn(&hwcockpit_ipc::SystemStatus) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                let status = board.status();
                if what(&status) {
                    return status;
                }
                assert!(Instant::now() < deadline, "never reached: {status:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let set = |thresholds: Option<hwcockpit_config::EmergencyThresholds>| {
            settings
                .writable()
                .expect("writable")
                .amend("test", |config| config.safety.emergency = thresholds)
                .expect("stored");
        };

        std::thread::scope(|scope| {
            scope.spawn(|| {
                Regulating {
                    machine: &machine,
                    heartbeat: &Heartbeat::new(),
                    board: &board,
                    history: &Recorder::new(60, 1000),
                    settings: &settings,
                    calibrations: &Desk::new(),
                    rescan: &Rescan::default(),
                    released: &ipc::Release::default(),
                    reclaim: &ipc::Reclaim::default(),
                    anchored: &slots::Anchored::default(),
                    emergency: Some(emergency::for_simulator()),
                    devices: emergency::Devices::default(),
                    guarded: true,
                    secured: true,
                    cycle_ms: 10,
                    sampling: &testing::nothing_sampled(),
                }
                .run(&inventory, &stopping);
            });
            let _stop = Stop(stopping.clone());

            // Regulating, and the rule armed and quiet: 85 is under 100.
            let quiet = until(&|status| status.regulating && status.emergency_state == "armed");
            assert!(!quiet.emergency);

            set(Some(hwcockpit_config::EmergencyThresholds {
                enter_celsius: 80.0,
                exit_below_kelvin: 10.0,
                hold_s: 0.0,
            }));
            let held = until(&|status| status.emergency);
            assert_eq!(held.emergency_controls, Some(1));

            set(None);
            let again = until(&|status| !status.emergency && status.emergency_state == "armed");
            assert!(again.regulating);
        });
    }
    /// While everything is with the firmware on request, the loop does nothing
    /// to an output: it tries no write that would be refused, and it hands
    /// nothing back - which would give up the claim a release only pauses
    /// (`Machine::release_all`, ADR-0037).
    ///
    /// `apply` is called as the loop calls it, with decisions made up for
    /// the purpose: what is asked here is what the loop does with a decision,
    /// not how one comes about.
    #[test]
    fn while_everything_is_with_the_bios_the_loop_writes_nothing_and_gives_nothing_up() {
        use hwcockpit_engine::regulation::{Decision, Outcome, Reason};

        let scratch = Scratch::new();
        let (machine, _inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        let regulating = Regulating {
            machine: &machine,
            heartbeat: &Heartbeat::new(),
            board: &Board::new(),
            history: &Recorder::new(60, 1000),
            settings: &settings,
            calibrations: &Desk::new(),
            rescan: &Rescan::default(),
            released: &ipc::Release::default(),
            reclaim: &ipc::Reclaim::default(),
            anchored: &slots::Anchored::default(),
            emergency: Some(emergency::for_simulator()),
            devices: emergency::Devices::default(),
            guarded: true,
            secured: true,
            cycle_ms: 10,
            sampling: &testing::nothing_sampled(),
        };
        let control = MockBackend::control_id();
        let decided = |duty: Option<f32>, reason| Outcome {
            decisions: vec![Decision {
                control: control.clone(),
                duty: duty.map(Duty::new),
                reason,
            }],
            ..Outcome::default()
        };
        let mut applied = std::collections::HashMap::new();
        let mut unwritten = logging::Faults::default();
        let mut unreturned = logging::Faults::default();
        let mut driving = std::collections::HashSet::new();
        let last = || mock.with(|mock| mock.last_written(&control));

        // An ordinary pass first: the fan is taken over and has its duty.
        regulating.apply(
            &decided(Some(40.0), Reason::Curve),
            None,
            1,
            (&mut applied, &mut unwritten, &mut unreturned),
            &mut driving,
        );
        assert_eq!(last(), Some(Duty::new(40.0)));
        assert!(driving.contains(&control));
        assert_eq!(machine.lock().held(), std::slice::from_ref(&control));

        machine.lock().release_all();

        // The regulator goes on deciding. Nothing is tried, so nothing is
        // refused and written down as a control that cannot be written.
        regulating.apply(
            &decided(Some(75.0), Reason::Curve),
            None,
            2,
            (&mut applied, &mut unwritten, &mut unreturned),
            &mut driving,
        );
        assert!(unwritten.is_empty(), "no write was tried");
        assert!(applied.is_empty(), "and no duty counts as said");
        assert_eq!(
            last(),
            None,
            "the board has the fan, and the backend saw no write"
        );

        // A reading that went missing meanwhile asks for the board, which
        // has the fan already. The claim stands: it is paused, not given up.
        regulating.apply(
            &decided(None, Reason::Blind),
            None,
            3,
            (&mut applied, &mut unwritten, &mut unreturned),
            &mut driving,
        );
        assert!(driving.contains(&control));
        assert_eq!(machine.lock().held(), std::slice::from_ref(&control));
        assert!(
            unreturned.is_empty(),
            "and no hand-back was tried and failed"
        );

        // And back: the very next decision is written.
        machine.lock().resume();
        regulating.apply(
            &decided(Some(75.0), Reason::Curve),
            None,
            4,
            (&mut applied, &mut unwritten, &mut unreturned),
            &mut driving,
        );
        assert_eq!(last(), Some(Duty::new(75.0)));
        assert!(unwritten.is_empty());
    }
    /// A pass that decides after the suspend has handed every control back is
    /// refused, and that is the sleep, not a control that cannot be written:
    /// it is not written down as one, which would be a warning on every
    /// ordinary sleep (found on 2026-10-19).
    #[test]
    fn a_duty_refused_for_the_sleep_is_no_control_that_cannot_be_written() {
        use hwcockpit_engine::regulation::{Decision, Outcome, Reason};
        use hwcockpit_platform::power::{PowerEvent, PowerHandler as _};

        let scratch = Scratch::new();
        let (machine, _inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        let regulating = Regulating {
            machine: &machine,
            heartbeat: &Heartbeat::new(),
            board: &Board::new(),
            history: &Recorder::new(60, 1000),
            settings: &settings,
            calibrations: &Desk::new(),
            rescan: &Rescan::default(),
            released: &ipc::Release::default(),
            reclaim: &ipc::Reclaim::default(),
            anchored: &slots::Anchored::default(),
            emergency: Some(emergency::for_simulator()),
            devices: emergency::Devices::default(),
            guarded: true,
            secured: true,
            cycle_ms: 10,
            sampling: &testing::nothing_sampled(),
        };
        let control = MockBackend::control_id();
        let decided = |duty: f32| Outcome {
            decisions: vec![Decision {
                control: control.clone(),
                duty: Some(Duty::new(duty)),
                reason: Reason::Curve,
            }],
            ..Outcome::default()
        };
        let mut applied = std::collections::HashMap::new();
        let mut unwritten = logging::Faults::default();
        let mut unreturned = logging::Faults::default();
        let mut driving = std::collections::HashSet::new();
        let last = || mock.with(|mock| mock.last_written(&control));

        regulating.apply(
            &decided(40.0),
            None,
            1,
            (&mut applied, &mut unwritten, &mut unreturned),
            &mut driving,
        );
        assert_eq!(last(), Some(Duty::new(40.0)));

        machine.on_power_event(PowerEvent::Suspending);
        regulating.apply(
            &decided(55.0),
            None,
            2,
            (&mut applied, &mut unwritten, &mut unreturned),
            &mut driving,
        );
        machine.on_power_event(PowerEvent::Resumed);

        assert!(
            unwritten.is_empty(),
            "the refusal is the sleep, not a control that cannot be written"
        );
        assert_ne!(last(), Some(Duty::new(55.0)), "and nothing was written");
    }
    /// A custom sensor stands after the hardware in the frame, is worked out
    /// every cycle, and a curve can follow it (ADR-0022).
    #[test]
    fn a_curve_follows_a_custom_sensor_through_the_loop() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        let mut config = settings.current();
        config
            .sensors
            .custom
            .push(hwcockpit_config::CustomSensor::Offset {
                id: "custom/board-plus".to_owned(),
                name: "Mainboard + 10".to_owned(),
                sensor: "mock/board/temp/1".to_owned(),
                offset: hwcockpit_config::SensorOffset::Absolute { celsius: 10.0 },
            });
        if let Some(hwcockpit_config::CurveDef::Linear { sensor, .. }) = config.curves.first_mut() {
            "custom/board-plus".clone_into(sensor);
        }
        let revision = config.revision;
        settings
            .writable()
            .expect("a fresh configuration is writable")
            .put(revision, config, "test", true)
            .expect("the configuration should be storable");
        mock.with(|mock| mock.set_temperature(50.0));

        let board = regulate_for_a_while(
            &machine,
            &inventory,
            &settings,
            (Some(emergency::for_simulator()), true),
        );

        let (_, frame) = board.frame();
        assert_eq!(frame.s.len(), inventory.sensors.len() + 1, "{frame:?}");
        assert_eq!(frame.s.last(), Some(&Some(60.0)), "{frame:?}");
        // 60 degrees on a line from 40 to 80 and 20 % to 100 %: 60 %. On the
        // simulator's own 50 degrees it would have been 40 %.
        assert_eq!(
            frame.c.first(),
            Some(&(Some(60.0), "curve".to_owned())),
            "{frame:?}"
        );
    }

    /// A fan whose curve loses its sensor goes back to the board by default
    /// (ADR-0025): handed back once, and the frame says so rather than showing
    /// a duty nobody wrote.
    #[test]
    fn a_fan_without_a_reading_goes_back_to_the_board() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        let board = Board::new();
        let stopping = Stopping::new();

        let asker = stopping.clone();
        let changer = settings.clone();
        let watched = mock.clone();
        std::thread::spawn(move || {
            // Driven first, then the curve follows a sensor this machine does
            // not have. Waited for rather than slept for: the two fixed
            // sleeps this had were too short about one run in twenty when
            // the whole suite ran at once - the loop had not written the fan
            // yet, so there was nothing to hand back.
            testing::waited_for(|| {
                watched
                    .with(|mock| mock.last_written(&MockBackend::control_id()))
                    .is_some()
            });
            let mut config = changer.current();
            if let Some(hwcockpit_config::CurveDef::Linear { sensor, .. }) =
                config.curves.first_mut()
            {
                "mock/board/temp/9".clone_into(sensor);
            }
            let revision = config.revision;
            changer
                .writable()
                .expect("a readable configuration may be written")
                .put(revision, config, "test", true)
                .expect("the configuration should be storable");
            // Stopped once it has been handed back - or after the wait gives
            // up, so that a loop that never hands it back fails the assertion
            // below instead of hanging the test.
            testing::waited_for(|| watched.with(|mock| mock.restore_calls >= 1));
            asker.ask();
        });
        Regulating {
            machine: &machine,
            heartbeat: &Heartbeat::new(),
            board: &board,
            history: &Recorder::new(60, 1000),
            settings: &settings,
            calibrations: &Desk::new(),
            rescan: &Rescan::default(),
            released: &ipc::Release::default(),
            reclaim: &ipc::Reclaim::default(),
            anchored: &slots::Anchored::default(),
            emergency: Some(emergency::for_simulator()),
            devices: emergency::Devices::default(),
            guarded: true,
            secured: true,
            cycle_ms: 10,
            sampling: &testing::nothing_sampled(),
        }
        .run(&inventory, &stopping);

        let (_, frame) = board.frame();
        assert_eq!(
            frame.c.first(),
            Some(&(None, "blind".to_owned())),
            "{frame:?}"
        );
        mock.with(|mock| {
            assert!(
                mock.restore_calls >= 1,
                "the fan it drove should have been handed back"
            );
        });
    }

    /// The same blind fan, while another process holds the bus (ADR-0078): the
    /// hand-back is refused three times. Meanwhile the fan runs at full - not
    /// at whatever it last had, which may have been nought - and the loop asks
    /// again until the board has it.
    #[test]
    fn a_refused_hand_back_runs_the_fan_at_full_until_the_board_has_it() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        let board = Board::new();
        let stopping = Stopping::new();
        let control = MockBackend::control_id();

        let asker = stopping.clone();
        let changer = settings.clone();
        let watched = mock.clone();
        let watched_control = control.clone();
        let at_full = std::thread::spawn(move || {
            testing::waited_for(|| {
                watched
                    .with(|mock| mock.last_written(&watched_control))
                    .is_some()
            });
            watched.with(|mock| mock.refuse_restores = 3);
            let mut config = changer.current();
            if let Some(hwcockpit_config::CurveDef::Linear { sensor, .. }) =
                config.curves.first_mut()
            {
                "mock/board/temp/9".clone_into(sensor);
            }
            let revision = config.revision;
            changer
                .writable()
                .expect("a readable configuration may be written")
                .put(revision, config, "test", true)
                .expect("the configuration should be storable");
            // While refusals are still to come, a refusal has happened and
            // what the fan was given after it is full.
            let at_full = testing::waited_for(|| {
                watched.with(|mock| {
                    mock.refuse_restores < 3
                        && mock.last_written(&watched_control) == Some(Duty::FULL)
                })
            });
            testing::waited_for(|| watched.with(|mock| mock.restore_calls >= 1));
            asker.ask();
            at_full
        });
        Regulating {
            machine: &machine,
            heartbeat: &Heartbeat::new(),
            board: &board,
            history: &Recorder::new(60, 1000),
            settings: &settings,
            calibrations: &Desk::new(),
            rescan: &Rescan::default(),
            released: &ipc::Release::default(),
            reclaim: &ipc::Reclaim::default(),
            anchored: &slots::Anchored::default(),
            emergency: Some(emergency::for_simulator()),
            devices: emergency::Devices::default(),
            guarded: true,
            secured: true,
            cycle_ms: 10,
            sampling: &testing::nothing_sampled(),
        }
        .run(&inventory, &stopping);

        assert!(
            at_full.join().expect("the test thread"),
            "a refused hand-back should leave the fan at full"
        );
        mock.with(|mock| {
            assert_eq!(mock.refuse_restores, 0, "every refusal was asked through");
            assert!(mock.restore_calls >= 1, "and then it was handed back");
        });
    }

    /// A fan a new plan lets go of, while the bus is held (ADR-0078). It has no
    /// curve left to come back through, so it stays driven, at full, and the
    /// next look at what the plan does not drive hands it back.
    #[test]
    fn a_refused_hand_back_on_a_new_plan_is_asked_again() {
        let scratch = Scratch::new();
        let (machine, _inventory, mock) = simulated(&scratch);
        let control = MockBackend::control_id();
        machine
            .lock()
            .write(&control, Duty::new(30.0))
            .expect("write");
        let mut driving = std::collections::HashSet::from([control.clone()]);
        let mut unreturned = logging::Faults::default();
        let nothing = hwcockpit_engine::Plan::default();
        mock.with(|mock| mock.refuse_restores = 1);

        control::take_on(&machine, &nothing, &mut driving, None, &mut unreturned);
        assert!(
            driving.contains(&control),
            "not handed back, so still the service's"
        );
        assert!(!unreturned.is_empty());
        mock.with(|mock| {
            assert_eq!(mock.last_written(&control), Some(Duty::FULL));
            assert_eq!(mock.restore_calls, 0);
        });

        control::take_on(&machine, &nothing, &mut driving, None, &mut unreturned);
        assert!(!driving.contains(&control), "the board has it now");
        assert!(unreturned.is_empty());
        mock.with(|mock| assert_eq!(mock.restore_calls, 1));
    }

    /// One entry per control of the layout, in its order, whatever the plan
    /// drives - the frame is read by position (ADR-0025).
    #[test]
    fn the_frame_has_a_duty_for_every_control_in_layout_order() {
        use hwcockpit_engine::backend::ControlDescriptor;
        use hwcockpit_engine::regulation::{Decision, EmergencyState, Outcome, Reason};

        let descriptor = |id: &str| ControlDescriptor {
            id: ControlId::new(id).expect("id"),
            name: id.to_owned(),
            min_duty: Duty::new(0.0),
            supports_zero: true,
            stopping_needs_release: false,
            automatic_of_its_own: false,
            no_firmware_automatic: false,
            calibrate_first: false,
            consent_first: false,
            prove_first: false,
            consented: false,
            writable: true,
            tachometer: None,
        };
        let inventory = Inventory {
            sensors: Vec::new(),
            controls: vec![
                descriptor("lpc/x/control/1"),
                descriptor("lpc/x/control/2"),
                descriptor("lpc/x/control/3"),
            ],
        };
        let outcome = Outcome {
            decisions: vec![
                Decision {
                    control: ControlId::new("lpc/x/control/3").expect("id"),
                    duty: None,
                    reason: Reason::Blind,
                },
                Decision {
                    control: ControlId::new("lpc/x/control/2").expect("id"),
                    duty: Some(Duty::new(40.0)),
                    reason: Reason::Curve,
                },
            ],
            emergency: false,
            emergency_state: EmergencyState::Armed,
            devices: Vec::new(),
            standing: Vec::new(),
        };
        let measuring = (
            ControlId::new("lpc/x/control/1").expect("id"),
            Duty::new(75.0),
            "calibration",
        );

        assert_eq!(
            duties(&inventory, &outcome, Some(&measuring), &[]),
            vec![
                (Some(75.0), "calibration".to_owned()),
                (Some(40.0), "curve".to_owned()),
                (None, "blind".to_owned()),
            ]
        );
        // Nothing driven, nothing measured: every control with its board.
        assert_eq!(
            duties(&inventory, &Outcome::default(), None, &[]),
            vec![(None, "hardware".to_owned()); 3]
        );
    }

    /// The held temperature of ADR-0120 goes beside the duties, per control
    /// of the layout: for the one that follows a curve which holds one, and
    /// for no other - not while the frame says the control is somewhere
    /// else than on its curve.
    #[test]
    fn the_held_temperature_goes_with_a_control_that_follows_its_curve() {
        use hwcockpit_engine::backend::ControlDescriptor;
        use hwcockpit_engine::curve::Curve;
        use hwcockpit_engine::model::{SensorId, SensorValue};
        use hwcockpit_engine::regulation::{
            Assignment, ControlParameters, Origin, Output, Regulator,
        };

        let descriptor = |id: &str| ControlDescriptor {
            id: ControlId::new(id).expect("id"),
            name: id.to_owned(),
            min_duty: Duty::new(0.0),
            supports_zero: true,
            stopping_needs_release: false,
            automatic_of_its_own: false,
            no_firmware_automatic: false,
            calibrate_first: false,
            consent_first: false,
            prove_first: false,
            consented: false,
            writable: true,
            tachometer: None,
        };
        let inventory = Inventory {
            sensors: Vec::new(),
            controls: vec![
                descriptor("lpc/x/control/1"),
                descriptor("lpc/x/control/2"),
                descriptor("lpc/x/control/3"),
            ],
        };
        let sensor = SensorId::new("lpc/x/temp/1").expect("id");
        let assignment = |control: &str, curve: Curve| Assignment {
            control: ControlId::new(control).expect("id"),
            curve,
            parameters: ControlParameters::default(),
            output: Output::default(),
            origin: Origin::Curve,
        };
        let mut regulator = Regulator::new();
        // The second and the third of the layout; the first is driven by
        // nothing.
        regulator.assign(assignment(
            "lpc/x/control/2",
            Curve::Linear {
                source: sensor.clone(),
                min_celsius: 40.0,
                max_celsius: 80.0,
                min_percent: 0.0,
                max_percent: 100.0,
                hysteresis: 3.0,
                free_at_ends: false,
            },
        ));
        regulator.assign(assignment("lpc/x/control/3", Curve::Flat { percent: 50.0 }));
        for celsius in [60.0, 62.0] {
            let mut readings = Readings::new();
            readings.set(sensor.clone(), SensorValue::valid(celsius));
            regulator.tick(&readings, Step::of_seconds(1.0));
        }

        let row = |second: &str| {
            vec![
                (None, "hardware".to_owned()),
                (Some(50.0), second.to_owned()),
                (Some(50.0), "curve".to_owned()),
            ]
        };
        assert_eq!(
            control::held_temperatures(&inventory, &regulator, &row("curve")),
            vec![None, Some((sensor, 60.0)), None],
            "the reading it took, not the 62 degrees inside the band"
        );
        // Its curve still holds 60 degrees, and the fan is not following it.
        for elsewhere in ["foreign", "calibration", "emergency", "blind", "manual"] {
            assert_eq!(
                control::held_temperatures(&inventory, &regulator, &row(elsewhere)),
                vec![None, None, None],
                "{elsewhere}"
            );
        }
    }

    /// The text of the one log file in `directory`.
    fn log_text(directory: &std::path::Path) -> String {
        let file = std::fs::read_dir(directory)
            .expect("readable")
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .find(|path| path.extension().is_some_and(|extension| extension == "log"))
            .expect("a log file");
        std::fs::read_to_string(file).expect("readable")
    }

    /// Once the configuration is read, its level is in force: what the start
    /// then says about the driver, the chips and the processor reaches the
    /// file at it, not at the default (`support.md`). `serve` reads it first
    /// for exactly that.
    #[test]
    fn the_configured_level_is_in_force_before_the_start_is_reported() {
        let scratch = Scratch::new();
        let store = settings::Store::at(scratch.path());
        let mut config = hwcockpit_config::Config::default();
        config.general.log_level = Some(hwcockpit_config::LogLevel::Info);
        store.save(&config).expect("stored");
        let logs = scratch.path().join("logs");
        std::fs::create_dir_all(&logs).expect("a log folder");
        let (logging, subscriber) = logging::to_file(&logs);

        tracing::subscriber::with_default(subscriber, || {
            let (_settings, found) = settings_following(store, &logging);
            info!(chips = 0, "what the start says about the hardware");
            found.report();
        });
        // The `info` lines come through the log's queue (ADR-0235).
        logging.drain();

        let text = log_text(&logs);
        assert!(
            text.contains("what the start says about the hardware"),
            "{text}"
        );
        assert!(text.contains("configuration loaded"), "{text}");
    }

    /// A file that cannot be read stops nothing and regulates nothing
    /// (ADR-0008), and says why at every level.
    #[test]
    fn an_unreadable_configuration_leaves_the_defaults_and_says_so() {
        let scratch = Scratch::new();
        std::fs::write(scratch.path().join("config.json"), "{ not json").expect("a file");
        let logs = scratch.path().join("logs");
        std::fs::create_dir_all(&logs).expect("a log folder");
        let (logging, subscriber) = logging::to_file(&logs);

        let settings = tracing::subscriber::with_default(subscriber, || {
            let (settings, found) =
                settings_following(settings::Store::at(scratch.path()), &logging);
            found.report();
            settings
        });

        assert_eq!(settings.current(), hwcockpit_config::Config::default());
        let text = log_text(&logs);
        assert!(text.contains("the configuration cannot be read"), "{text}");
    }

    /// The test ADR-0062 asked for.
    ///
    /// A file that cannot be read is left exactly as it is - byte for byte -
    /// even though the very next thing the service does is write down where
    /// the drives and the interfaces sit. That write is what used to destroy
    /// it: the configuration in force was the defaults, and `amend` put them
    /// on the disk over the user's file.
    #[test]
    fn an_unreadable_configuration_is_not_overwritten_by_the_start() {
        let scratch = Scratch::new();
        let path = scratch.path().join("config.json");
        // Not JSON, and recognisably somebody's: if this reappears in the
        // assertion it is the original, and if it does not, it is gone.
        let original = br#"{ "curves": [ "the afternoon somebody spent on this" "#;
        std::fs::write(&path, original).expect("a file");

        let logs = scratch.path().join("logs");
        std::fs::create_dir_all(&logs).expect("a log folder");
        let (logging, _subscriber) = logging::to_file(&logs);
        let (settings, _found) = settings_following(settings::Store::at(scratch.path()), &logging);

        // What every machine has: at least one drive and one interface, so the
        // places differ from what the (default) configuration says and the
        // write is attempted for real.
        let anchored = slots::Anchored::default();
        anchored.drives.publish(vec![hwcockpit_config::Anchor {
            slot: 0,
            fingerprint: "0123456789abcdef".to_owned(),
        }]);
        write_down_places(&anchored);

        assert_eq!(
            std::fs::read(&path).expect("the file is still there"),
            original,
            "the file must be exactly as it was found"
        );
        assert!(
            settings.sealed().is_some(),
            "and the service must know why it is not writing"
        );
        // The control: without it this test would also pass on a build that
        // simply never tried, which is not what is being claimed.
        assert!(
            !scratch.path().join("backups").exists(),
            "nothing was written, so nothing was backed up either"
        );
    }

    /// Which half of the machine a backend lands in (ADR-0070).
    ///
    /// The first test of `backends_with`, written before the cut that moves it
    /// (ADR-0070): what it decides is which sources may be written and which
    /// are only read, and that split is in one function. A cut that got it
    /// wrong would put a source that hangs behind the hardware lock, or a fan
    /// behind nothing.
    ///
    /// Three of the classes open themselves in here: memory, drives and
    /// network. They need no driver and no rights, so they really do open on
    /// the machine running the test, and what is asserted is therefore about
    /// membership and not about counts - a machine with no drive answers
    /// differently from one with four, and neither is wrong.
    #[test]
    fn what_may_be_written_and_what_is_only_read_go_to_different_halves() {
        let anchored = slots::Anchored::default();
        let drives = storage::Kept::following(&anchored.kept, anchored.drives.clone());
        let interfaces = network::Kept::following(&anchored.kept, anchored.networks.clone());

        // No mainboard, and not rehearsing: nothing may be driven.
        let hardware = backends_with(Devices::only(Vec::new()), &drives, &interfaces, false)
            .expect("the sets should be built");
        assert!(
            hardware.writable.is_empty(),
            "nothing may be driven on a machine with no chip: {:?}",
            hardware.writable.prefixes()
        );

        // The read-only sources are what this machine has, and the one that
        // is always there is the memory: it needs no driver and no rights
        // (F-046, ADR-0032).
        let read_only: Vec<&str> = hardware.sampled.iter().map(|source| source.id()).collect();
        assert!(
            read_only.iter().any(|id| id.starts_with("memory")),
            "the memory is there whatever else is missing: {read_only:?}"
        );
    }

    /// A rehearsal drives the simulator, and a service run drives nothing
    /// (ADR-0070).
    ///
    /// The one branch of `backends_with` that creates a backend rather than
    /// placing one, and the one where a mistake would be worst: a rehearsal
    /// that silently drove real hardware, or a service run that silently
    /// drove a simulator and reported its numbers as the machine's.
    #[test]
    fn a_rehearsal_drives_the_simulator_and_nothing_else_does() {
        let anchored = slots::Anchored::default();
        let drives = storage::Kept::following(&anchored.kept, anchored.drives.clone());
        let interfaces = network::Kept::following(&anchored.kept, anchored.networks.clone());

        let rehearsing = backends_with(Devices::only(Vec::new()), &drives, &interfaces, true)
            .expect("the sets should be built");
        assert_eq!(
            rehearsing.writable.len(),
            1,
            "a rehearsal has exactly the simulator to drive: {:?}",
            rehearsing.writable.prefixes()
        );

        let serving = backends_with(Devices::only(Vec::new()), &drives, &interfaces, false)
            .expect("the sets should be built");
        assert!(
            serving.writable.is_empty(),
            "and a service run on the same machine has nothing: {:?}",
            serving.writable.prefixes()
        );
    }

    /// The places reach the configuration without the caller touching a disk.
    #[test]
    fn the_places_are_written_down_somewhere_other_than_here() {
        let mut anchored = slots::Anchored::default();
        assert!(
            !anchored.handed_over(),
            "with nobody to hand it to, the caller writes them itself"
        );

        write_places_beside_the_loop(&mut anchored);
        anchored.drives.publish(vec![hwcockpit_config::Anchor {
            slot: 0,
            fingerprint: "0123456789abcdef".to_owned(),
        }]);

        assert!(anchored.handed_over(), "somebody took the errand");

        // Which is the whole point: the caller is past this line while the
        // disk is still being written, so it is waited for here instead of in
        // the control loop.
        let deadline = Instant::now() + Duration::from_secs(5);
        while anchored.kept.places().drives.is_empty() {
            assert!(Instant::now() < deadline, "the places never arrived");
            std::thread::yield_now();
        }
        assert_eq!(anchored.kept.places().drives[0].slot, 0);
    }

    /// The Ryzen machine's file of 2026-10-22, from before curves belonged to
    /// a profile (ADR-0193): three presets, "Nacht" made as a copy of
    /// "Ausgewogen", "test" made empty, "Ausgewogen" following "Leistung ·
    /// CPU", the pump held at 100 % by the setup, and a mix of "Leise" that
    /// takes a curve "Leistung" follows as well.
    const BEFORE_ADR_0193: &str = r#"{
      "schema_version": 1, "revision": 41,
      "general": { "cycle_ms": 1000, "history_minutes": 60 },
      "curves": [
        { "type": "graph", "id": "setup-leise-cpu", "name": "Leise · CPU",
          "sensor": "cpu/0/temp/tctl", "points": [[30, 20], [88, 100]],
          "hysteresis": { "celsius": 4, "ignore_at_limits": false } },
        { "type": "graph", "id": "setup-ausgewogen-cpu", "name": "Ausgewogen · CPU",
          "sensor": "cpu/0/temp/tctl", "points": [[30, 30], [84, 100]],
          "hysteresis": { "celsius": 3, "ignore_at_limits": false } },
        { "type": "graph", "id": "setup-leistung-cpu", "name": "Leistung · CPU",
          "sensor": "cpu/0/temp/tctl", "points": [[30, 40], [78, 100]],
          "hysteresis": { "celsius": 2, "ignore_at_limits": false } },
        { "type": "mix", "id": "case-or-cpu", "name": "Gehäuse oder CPU",
          "operation": "max", "curves": ["setup-leistung-cpu", "setup-leise-cpu"] }
      ],
      "controls": {
        "lpc/x/control/1": { "role": "cpu", "params": { "minimum": 25 } },
        "lpc/x/control/2": { "role": "pump" },
        "lpc/x/control/3": { "role": "case" }
      },
      "profiles": [
        { "id": "leise", "name": "Leise", "assignments": {
            "lpc/x/control/1": { "mode": "curve", "curve": "setup-leise-cpu" },
            "lpc/x/control/2": { "mode": "manual", "percent": 100 },
            "lpc/x/control/3": { "mode": "curve", "curve": "case-or-cpu" } } },
        { "id": "ausgewogen", "name": "Ausgewogen", "assignments": {
            "lpc/x/control/1": { "mode": "curve", "curve": "setup-leistung-cpu" },
            "lpc/x/control/2": { "mode": "manual", "percent": 100 } } },
        { "id": "leistung", "name": "Leistung", "assignments": {
            "lpc/x/control/1": { "mode": "curve", "curve": "setup-leistung-cpu" },
            "lpc/x/control/2": { "mode": "manual", "percent": 100 } } },
        { "id": "nacht", "name": "Nacht", "assignments": {
            "lpc/x/control/1": { "mode": "curve", "curve": "setup-leistung-cpu" },
            "lpc/x/control/2": { "mode": "manual", "percent": 100 } } },
        { "id": "test", "name": "test" }
      ],
      "active_profile": "ausgewogen"
    }"#;

    /// ADR-0193: the start reads such a file converted, writes it back once
    /// with the backup every write keeps, and reads it as it is from then on.
    #[test]
    fn a_file_from_before_adr_0193_is_converted_and_written_back_once() {
        let scratch = Scratch::new();
        let path = scratch.path().join("config.json");
        std::fs::write(&path, BEFORE_ADR_0193).expect("a file");
        let logs = scratch.path().join("logs");
        std::fs::create_dir_all(&logs).expect("a log folder");
        let (logging, _subscriber) = logging::to_file(&logs);

        let (settings, found) = settings_following(settings::Store::at(scratch.path()), &logging);
        assert!(
            matches!(
                found,
                Found::Stored {
                    converted: Some(_),
                    ..
                }
            ),
            "{found:?}"
        );
        assert_eq!(convert_back(&settings, &found), Some(42));

        let written = std::fs::read_to_string(&path).expect("the file");
        let read = hwcockpit_config::open_json(&written).expect("it reads");
        assert_eq!(read.converted, None, "converted once");
        assert_eq!(read.config, settings.current());
        assert!(
            read.config
                .curves
                .iter()
                .all(|curve| !curve.profile().is_empty()),
            "{written}"
        );

        // What was there before is kept as it was.
        let kept: Vec<String> = std::fs::read_dir(scratch.path().join("backups"))
            .expect("a backup folder")
            .map(|entry| std::fs::read_to_string(entry.expect("an entry").path()).expect("read"))
            .collect();
        assert_eq!(kept, [BEFORE_ADR_0193.to_owned()]);

        // And the next start finds nothing to convert.
        let (again, found) = settings_following(settings::Store::at(scratch.path()), &logging);
        assert!(
            matches!(
                found,
                Found::Stored {
                    converted: None,
                    ..
                }
            ),
            "{found:?}"
        );
        assert_eq!(convert_back(&again, &found), None);
    }

    /// What the service regulates does not change with the conversion
    /// (ADR-0193): in every profile, put in force, each output follows the
    /// same rule with the same parameters as before. The one difference is
    /// where a fixed duty comes from - a curve "Fest" now, and no longer a
    /// duty set by hand.
    #[test]
    fn a_converted_file_plans_what_it_planned_before() {
        use hwcockpit_engine::backend::{ControlDescriptor, Inventory, SensorDescriptor};
        use hwcockpit_engine::model::{Duty, SensorId, SensorKind};
        use hwcockpit_engine::regulation::Origin;

        let descriptor = |id: &str| ControlDescriptor {
            id: ControlId::new(id).expect("id"),
            name: id.to_owned(),
            min_duty: Duty::new(0.0),
            supports_zero: true,
            stopping_needs_release: false,
            automatic_of_its_own: false,
            no_firmware_automatic: false,
            calibrate_first: false,
            consent_first: false,
            prove_first: false,
            consented: false,
            writable: true,
            tachometer: None,
        };
        let inventory = Inventory {
            sensors: vec![SensorDescriptor {
                id: SensorId::new("cpu/0/temp/tctl").expect("id"),
                kind: SensorKind::Temperature,
                name: "Tctl".to_owned(),
                wiring: None,
            }],
            controls: vec![
                descriptor("lpc/x/control/1"),
                descriptor("lpc/x/control/2"),
                descriptor("lpc/x/control/3"),
            ],
        };
        // As the service read the file before: the curves with no profile.
        let before: hwcockpit_config::Config =
            serde_json::from_str(BEFORE_ADR_0193).expect("the shape of a configuration");
        let after = hwcockpit_config::from_json(BEFORE_ADR_0193).expect("converted");

        for profile in &before.profiles {
            let in_force = |config: &hwcockpit_config::Config| {
                let mut config = config.clone();
                config.active_profile = Some(profile.id.clone());
                hwcockpit_engine::plan(&config, &inventory)
            };
            let (was, is) = (in_force(&before), in_force(&after));
            assert_eq!(was.released, is.released, "{}", profile.id);
            assert_eq!(was.complaints, is.complaints, "{}", profile.id);
            assert_eq!(
                was.assignments.len(),
                is.assignments.len(),
                "{}",
                profile.id
            );
            for (was, is) in was.assignments.iter().zip(&is.assignments) {
                assert_eq!(was.control, is.control, "{}", profile.id);
                assert_eq!(
                    was.curve,
                    is.curve,
                    "{} {}",
                    profile.id,
                    was.control.as_str()
                );
                assert_eq!(was.parameters, is.parameters, "{}", profile.id);
                assert_eq!(was.output, is.output, "{}", profile.id);
                let origin = if was.origin == Origin::Manual {
                    Origin::Curve
                } else {
                    was.origin
                };
                assert_eq!(origin, is.origin, "{}", profile.id);
            }
        }
        // And the pump was held by hand before, in every profile that
        // drives it, so the comparison above did look at a fixed duty.
        let mut held = before.clone();
        held.active_profile = Some("leise".to_owned());
        assert!(
            hwcockpit_engine::plan(&held, &inventory)
                .assignments
                .iter()
                .any(|assignment| assignment.origin == Origin::Manual)
        );
    }

    /// The way out: repair the file, `config.reload`, and writing works again.
    #[test]
    fn a_repaired_file_ends_the_seal() {
        let scratch = Scratch::new();
        let path = scratch.path().join("config.json");
        std::fs::write(&path, "{ not json").expect("a file");

        let logs = scratch.path().join("logs");
        std::fs::create_dir_all(&logs).expect("a log folder");
        let (logging, _subscriber) = logging::to_file(&logs);
        let (settings, _found) = settings_following(settings::Store::at(scratch.path()), &logging);
        assert!(settings.writable().is_err(), "sealed to begin with");
        let why = settings.sealed().expect("a seal").why;
        assert!(why.starts_with("the file cannot be used: "), "{why}");
        assert!(
            !why.contains(&*scratch.path().to_string_lossy()),
            "a client is told what is wrong, not where the file is: {why}"
        );

        // What a person does: put something readable there and ask the service
        // to read it again. `config.reload` takes the replacing side, which is
        // the one way out (ADR-0062).
        let repaired = hwcockpit_config::to_json(&hwcockpit_config::Config::default())
            .expect("the defaults serialise");
        std::fs::write(&path, repaired).expect("the repaired file");
        let Ok(settings::Loaded::Stored(config)) = settings.reread() else {
            panic!("the repaired file should read");
        };
        settings
            .replacing()
            .put(settings.revision(), config, "Bediener", true)
            .expect("the reload should be allowed through the seal");

        assert!(settings.sealed().is_none(), "the seal is spent");
        settings
            .writable()
            .expect("and ordinary writes work again")
            .amend("service", |config| {
                config.active_profile = None;
            })
            .expect("stored");
    }

    /// ADR-0028: in an emergency the regulated control runs at full, and one
    /// no profile regulates stays with its board - in the frame as well.
    #[test]
    fn in_an_emergency_a_control_without_a_profile_stays_with_its_board() {
        use hwcockpit_engine::backend::ControlDescriptor;
        use hwcockpit_engine::regulation::{Decision, EmergencyState, Outcome, Reason};

        let descriptor = |id: &str| ControlDescriptor {
            id: ControlId::new(id).expect("id"),
            name: id.to_owned(),
            min_duty: Duty::new(0.0),
            supports_zero: true,
            stopping_needs_release: false,
            automatic_of_its_own: false,
            no_firmware_automatic: false,
            calibrate_first: false,
            consent_first: false,
            prove_first: false,
            consented: false,
            writable: true,
            tachometer: None,
        };
        let inventory = Inventory {
            sensors: Vec::new(),
            controls: vec![descriptor("lpc/x/control/1"), descriptor("lpc/x/control/2")],
        };
        let outcome = Outcome {
            decisions: vec![Decision {
                control: ControlId::new("lpc/x/control/1").expect("id"),
                duty: Some(Duty::FULL),
                reason: Reason::Emergency,
            }],
            emergency: true,
            emergency_state: EmergencyState::Active,
            devices: Vec::new(),
            standing: Vec::new(),
        };

        assert_eq!(
            duties(&inventory, &outcome, None, &[]),
            vec![
                (Some(100.0), "emergency".to_owned()),
                (None, "hardware".to_owned()),
            ]
        );
    }

    /// A duty set by hand reaches the window as `manual`, not as a curve
    /// (F-001, `ipc.md` section 5) - and a curve still as `curve`.
    #[test]
    fn a_frame_names_a_duty_set_by_hand_as_manual() {
        for (mode, code) in [
            (hwcockpit_config::Mode::Manual { percent: 70.0 }, "manual"),
            (
                hwcockpit_config::Mode::Curve {
                    curve: "test".to_owned(),
                },
                "curve",
            ),
        ] {
            let scratch = Scratch::new();
            let (machine, inventory, _) = simulated(&scratch);
            let settings = following_a_curve(&scratch);
            let mut config = settings.current();
            config.profiles[0]
                .assignments
                .insert(MockBackend::control_id().as_str().to_owned(), mode);
            settings
                .writable()
                .expect("a fresh configuration is writable")
                .put(config.revision, config, "test", true)
                .expect("the configuration should be storable");

            let board = Board::new();
            let stopping = Stopping::new();
            let asker = stopping.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(60));
                asker.ask();
            });
            Regulating {
                machine: &machine,
                heartbeat: &Heartbeat::new(),
                board: &board,
                history: &Recorder::new(60, 1000),
                settings: &settings,
                calibrations: &Desk::new(),
                rescan: &Rescan::default(),
                released: &ipc::Release::default(),
                reclaim: &ipc::Reclaim::default(),
                anchored: &slots::Anchored::default(),
                emergency: Some(emergency::for_simulator()),
                devices: emergency::Devices::default(),
                guarded: true,
                secured: true,
                cycle_ms: 10,
                sampling: &testing::nothing_sampled(),
            }
            .run(&inventory, &stopping);

            let (_, frame) = board.frame();
            assert_eq!(
                frame.c.first().map(|(_, reason)| reason.as_str()),
                Some(code),
                "{frame:?}"
            );
        }
    }

    /// A rescan asked for over the protocol publishes the layout afresh, and
    /// the loop drives the fan again straight after (ADR-0027).
    #[test]
    fn a_rescan_publishes_the_layout_afresh_and_takes_over_again() {
        let mut layouts = Vec::new();
        for asked in [false, true] {
            let scratch = Scratch::new();
            let (machine, inventory, _) = simulated(&scratch);
            let settings = following_a_curve(&scratch);
            let mut config = settings.current();
            config.profiles[0].assignments.insert(
                MockBackend::control_id().as_str().to_owned(),
                hwcockpit_config::Mode::Manual { percent: 70.0 },
            );
            settings
                .writable()
                .expect("a fresh configuration is writable")
                .put(config.revision, config, "test", true)
                .expect("the configuration should be storable");

            let rescan = Rescan::default();
            if asked {
                rescan.ask();
            }
            let board = Board::new();
            let stopping = Stopping::new();
            let asker = stopping.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(60));
                asker.ask();
            });
            Regulating {
                machine: &machine,
                heartbeat: &Heartbeat::new(),
                board: &board,
                history: &Recorder::new(60, 1000),
                settings: &settings,
                calibrations: &Desk::new(),
                rescan: &rescan,
                released: &ipc::Release::default(),
                reclaim: &ipc::Reclaim::default(),
                anchored: &slots::Anchored::default(),
                emergency: Some(emergency::for_simulator()),
                devices: emergency::Devices::default(),
                guarded: true,
                secured: true,
                cycle_ms: 10,
                sampling: &testing::nothing_sampled(),
            }
            .run(&inventory, &stopping);

            let (_, frame) = board.frame();
            assert_eq!(
                frame.c.first(),
                Some(&(Some(70.0), "manual".to_owned())),
                "driven again: {frame:?}"
            );
            assert!(machine.lock().held().contains(&MockBackend::control_id()));
            layouts.push(frame.layout);
        }
        assert_eq!(
            layouts[1],
            layouts[0] + 1,
            "published once more: {layouts:?}"
        );
    }

    /// The simulated fan, measured by its own tachometer, for session 1.
    fn calibrating_the_simulated_fan() -> calibrating::Run {
        calibrating::Run {
            control: MockBackend::control_id(),
            tachometer: MockBackend::tachometer_id(),
            procedure: testing::quick_procedure(),
            session: 1,
            by: "PC\\Bediener".to_owned(),
        }
    }

    /// A calibration under way when the service stops ends with news that
    /// says so - the control and why - rather than leaving a window waiting
    /// for a result that will not come (found by `cargo mutants` on
    /// 2026-10-25: `Bench::abandon` could do nothing unnoticed).
    #[test]
    fn a_calibration_under_way_when_the_service_stops_says_so() {
        let scratch = Scratch::new();
        let (machine, inventory, _) = simulated(&scratch);
        let settings = nothing_assigned(&scratch);

        let news = testing::stop_a_calibration_under_way(
            &machine,
            &inventory,
            &settings,
            calibrating_the_simulated_fan(),
        );

        let Some(calibrating::News::Calibration(last)) = news else {
            panic!("calibration news: {news:?}");
        };
        assert_eq!(
            last.state,
            hwcockpit_ipc::CalibrationState::Aborted,
            "{last:?}"
        );
        assert_eq!(last.control, MockBackend::control_id().as_str());
        assert_eq!(last.problem.as_deref(), Some("stopping"));
    }

    /// A calibration whose result cannot be stored - the file is sealed -
    /// ends aborted with `not_stored`, naming its control.
    #[test]
    fn a_calibration_that_cannot_be_stored_says_so() {
        let scratch = Scratch::new();
        let (machine, inventory, _) = simulated(&scratch);
        let settings = Settings::unreadable(
            settings::Store::at(scratch.path()),
            "the file cannot be used: made up".to_owned(),
        );

        let watched = run_a_calibration(
            &machine,
            &inventory,
            &settings,
            calibrating_the_simulated_fan(),
            None,
        );

        let last = watched.last.expect("the calibration should have ended");
        assert_eq!(
            last.state,
            hwcockpit_ipc::CalibrationState::Aborted,
            "{last:?}"
        );
        assert_eq!(last.control, MockBackend::control_id().as_str());
        assert_eq!(last.problem.as_deref(), Some("not_stored"));
    }

    /// A calibration ends once the emergency rule has had no source for its
    /// grace time - nought here, so the first pass - as at the rule taking
    /// hold, with `source_lost`, and the fan goes back to its board with every
    /// other. It used to go on driving its fan down to a standstill, the one
    /// output the hand-back of ADR-0223 left out.
    #[test]
    fn a_calibration_ends_once_the_rule_has_lost_its_source() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = nothing_assigned(&scratch);
        let mut given = emergency::for_simulator();
        given.rule.sources =
            vec![hwcockpit_engine::model::SensorId::new("cpu/0/temp/package").expect("id")];
        given.lost_grace_s = 0.0;

        let watched = testing::run_a_calibration_under(
            &machine,
            &inventory,
            &settings,
            calibrating_the_simulated_fan(),
            None,
            given,
        );

        let last = watched.last.expect("the calibration should have ended");
        assert_eq!(
            last.state,
            hwcockpit_ipc::CalibrationState::Aborted,
            "{last:?}"
        );
        assert_eq!(last.control, MockBackend::control_id().as_str());
        assert_eq!(last.problem.as_deref(), Some("source_lost"));
        assert!(
            watched.running.is_empty(),
            "not one step: {:?}",
            watched.running
        );
        mock.with(|mock| {
            assert_eq!(mock.last_written(&MockBackend::control_id()), None);
        });
    }

    /// Decided on 2026-11-20: a calibration or an identification on the
    /// bench ends in the pass every other output runs at full for a standing
    /// pump or processor fan (ADR-0255) - as it ends for the emergency,
    /// before its procedure takes another step, with the code `stall_full`,
    /// and the fan goes to the regulator in the same pass. It used to go on
    /// driving its fan down while every other one ran at full. The pass is
    /// stepped here as the loop steps it (`run` in
    /// `crates/hwcockpitd/src/control.rs`): with one simulated output, the
    /// bench's own, no second one can stand while it is measured.
    #[test]
    fn a_job_on_the_bench_ends_while_a_standing_pump_runs_every_output_at_full() {
        let scratch = Scratch::new();
        let (machine, _, mock) = simulated(&scratch);
        let settings = nothing_assigned(&scratch);
        let control = MockBackend::control_id();
        let pass = Step::of_seconds(1.0);
        let probe = calibrating::Probe {
            control: control.clone(),
            sensors: vec![MockBackend::tachometer_id()],
            settings: hwcockpit_engine::identify::Settings::default(),
            session: 1,
        };
        let jobs = [
            (
                "calibration",
                calibrating::Job::Calibrate(calibrating_the_simulated_fan()),
            ),
            ("identification", calibrating::Job::Identify(probe)),
        ];
        for (kind, job) in jobs {
            let desk = Desk::new();
            assert_eq!(
                desk.request_job(job, Instant::now()),
                calibrating::Claim::Taken
            );
            let mut bench = calibrating::Bench::new(desk.clone());
            let mut readings = Readings::new();
            machine.lock().read(&mut readings);

            let first = bench.step(
                &machine,
                &settings,
                &readings,
                (calibrating::Guard::of(false, false, false), pass),
                Instant::now(),
            );
            assert!(
                matches!(&first, calibrating::Turn::Applied(on, _, _) if *on == control),
                "{kind:?}: {first:?}"
            );
            let written = mock.with(|mock| mock.last_written(&control));

            let turn = bench.step(
                &machine,
                &settings,
                &readings,
                (calibrating::Guard::of(false, true, false), pass),
                Instant::now(),
            );
            assert_eq!(
                turn,
                calibrating::Turn::Released(control.clone()),
                "{kind:?}"
            );
            assert_eq!(bench.control(), None, "{kind:?}: off the bench");
            assert_eq!(
                mock.with(|mock| mock.last_written(&control)),
                written,
                "{kind:?}: not one step more"
            );
            let problem = match desk.news().1 {
                Some(calibrating::News::Calibration(news)) => {
                    assert_eq!(news.state, hwcockpit_ipc::CalibrationState::Aborted);
                    news.problem
                }
                Some(calibrating::News::Identification(news)) => {
                    assert_eq!(news.state, hwcockpit_ipc::IdentifyState::Aborted);
                    news.problem
                }
                other => panic!("{kind:?}: {other:?}"),
            };
            assert_eq!(problem.as_deref(), Some("stall_full"), "{kind:?}");
        }
    }

    /// The whole way through (F-004): ramped, measured, stored with the
    /// control - paired with the sensor it was measured by (F-003) - and the
    /// fan handed back - nothing in this configuration drives it, so the
    /// board has it again (rule 1).
    #[test]
    fn a_calibration_is_measured_stored_and_the_fan_handed_back() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = nothing_assigned(&scratch);

        let watched = run_a_calibration(
            &machine,
            &inventory,
            &settings,
            calibrating_the_simulated_fan(),
            None,
        );

        let last = watched.last.expect("the calibration should have ended");
        assert_eq!(
            last.state,
            hwcockpit_ipc::CalibrationState::Done,
            "{last:?}"
        );
        let result = last.result.expect("a finished calibration has a result");
        // The simulator's fan starts at 35 % and gives up below 20 %, and
        // turns at 300 rpm plus 15 per per cent.
        assert!((result.start - 35.0).abs() < 0.01, "{result:?}");
        assert!((result.stop - 15.0).abs() < 0.01, "{result:?}");
        assert_eq!(result.rpm_min, 600);
        assert_eq!(result.rpm_max, 1800);
        assert!(result.table.len() >= 2, "{result:?}");

        let stored = settings.current();
        assert_eq!(stored.revision, 1, "stored once, as one change");
        assert_eq!(
            stored
                .controls
                .get(MockBackend::control_id().as_str())
                .and_then(|entry| entry.calibration.as_ref()),
            Some(&result),
            "what was announced is what is stored"
        );
        assert_eq!(
            stored
                .controls
                .get(MockBackend::control_id().as_str())
                .and_then(|entry| entry.paired_sensor.as_deref()),
            Some(MockBackend::tachometer_id().as_str()),
            "paired in the same change"
        );
        // And the measured start and stop are what the engine applies from now
        // on (ADR-0113), in the same change again.
        let params = stored
            .controls
            .get(MockBackend::control_id().as_str())
            .map(|entry| (entry.params.start, entry.params.stop));
        assert_eq!(params, Some((Some(result.start), Some(result.stop))));

        mock.with(|mock| {
            assert_eq!(
                mock.last_written(&MockBackend::control_id()),
                None,
                "the fan should be back with the board"
            );
            assert!(mock.restore_calls >= 1);
        });
    }

    /// A pairing made earlier with another sensor gives way to the one the
    /// fan has just been measured by: the curve stored belongs to that one.
    /// So does a start and stop written by hand to the measured ones
    /// (ADR-0113). The rest of the entry stays as it was.
    #[test]
    fn a_calibration_replaces_a_pairing_with_the_sensor_it_was_measured_by() {
        let scratch = Scratch::new();
        let (machine, inventory, _) = simulated(&scratch);
        let settings = nothing_assigned(&scratch);
        let mut config = settings.current();
        let entry = config
            .controls
            .entry(MockBackend::control_id().as_str().to_owned())
            .or_default();
        entry.name = Some("Front".to_owned());
        entry.paired_sensor = Some("mock/board/fan/2".to_owned());
        // Written by hand, and given way to by the measurement (ADR-0113).
        entry.params.start = Some(50.0);
        entry.params.stop = Some(45.0);
        entry.params.minimum = 25.0;
        settings
            .writable()
            .expect("a fresh configuration is writable")
            .put(0, config, "test", true)
            .expect("the configuration should be storable");

        let watched = run_a_calibration(
            &machine,
            &inventory,
            &settings,
            calibrating_the_simulated_fan(),
            None,
        );

        let last = watched.last.expect("the calibration should have ended");
        assert_eq!(
            last.state,
            hwcockpit_ipc::CalibrationState::Done,
            "{last:?}"
        );
        let stored = settings.current();
        assert_eq!(stored.revision, 2, "one change for curve and pairing");
        let entry = stored
            .controls
            .get(MockBackend::control_id().as_str())
            .expect("the entry");
        assert_eq!(
            entry.paired_sensor.as_deref(),
            Some(MockBackend::tachometer_id().as_str())
        );
        assert_eq!(entry.name.as_deref(), Some("Front"));
        let measured = entry.calibration.as_ref().expect("the calibration");
        assert_eq!(
            entry.params.start,
            Some(measured.start),
            "a new measurement"
        );
        assert_eq!(entry.params.stop, Some(measured.stop));
        assert!(
            (entry.params.minimum - 25.0).abs() < f32::EPSILON,
            "the rest of the parameters as they were"
        );
    }

    /// The simulator's one fan, found by driving its one output (ADR-0016) -
    /// and the output back with the board afterwards, nothing stored.
    #[test]
    fn an_identification_finds_the_simulated_fan_and_hands_it_back() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = nothing_assigned(&scratch);

        let last = testing::run_an_identification(
            &machine,
            &inventory,
            &settings,
            MockBackend::control_id(),
        )
        .expect("the identification should have ended");

        assert_eq!(last.state, hwcockpit_ipc::IdentifyState::Done, "{last:?}");
        let followers = last.followers.expect("a done identification names them");
        let named: Vec<&str> = followers.iter().map(|f| f.sensor.as_str()).collect();
        assert_eq!(named, vec!["mock/board/fan/1"]);
        assert!(followers[0].rpm_high > followers[0].rpm_low);

        assert_eq!(settings.current().revision, 0, "nothing is stored");
        mock.with(|mock| {
            assert_eq!(mock.last_written(&MockBackend::control_id()), None);
            assert!(mock.restore_calls >= 1, "handed back");
        });
        assert_eq!(machine.lock().held(), [] as [ControlId; 0]);
    }

    /// A proof run the whole way through (ADR-0173): watched, driven, handed
    /// back with every byte home, watched return - and the chip proven on this
    /// machine, with a record that says so.
    #[test]
    fn a_proof_run_moves_the_fan_hands_it_back_and_proves_the_chip() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = nothing_assigned(&scratch);
        mock.with(|mock| mock.board_drives(40));
        let proven = proven::Proven::at(scratch.path().join("proven.json"));
        let board = proven::Board {
            maker: "Simulated".to_owned(),
            product: "Board".to_owned(),
        };

        let (last, running, layout) = testing::run_a_proof_seen(
            &machine,
            &inventory,
            &settings,
            (MockBackend::control_id(), MockBackend::tachometer_id()),
            proving::Witness {
                model: "Simulated chip".to_owned(),
                prefix: "mock/board".to_owned(),
                writing: "unproven".to_owned(),
                board: board.clone(),
                proven: proven.clone(),
                logs: Some(scratch.path().to_path_buf()),
                device: None,
            },
        );
        let last = last.expect("the proof run should have ended");

        assert_eq!(last.state, hwcockpit_ipc::ProofState::Done, "{last:?}");
        // What a window was told while it ran, part by part: this output,
        // running, with the speed - and the duty while driven (found by
        // `cargo mutants` on 2026-10-25, no test read these). Every news
        // the run gave, not the ones a watcher happened to ask in time for:
        // the hand-back lasts one cycle, here a millisecond.
        let control = MockBackend::control_id();
        assert_eq!(last.control, control.as_str());
        for news in &running {
            assert_eq!(news.control, control.as_str(), "{news:?}");
            assert_eq!(news.state, hwcockpit_ipc::ProofState::Running, "{news:?}");
        }
        for part in ["before", "driven", "handing_back", "returning"] {
            let of: Vec<_> = running
                .iter()
                .filter(|news| news.part.as_deref() == Some(part))
                .collect();
            assert!(!of.is_empty(), "no news of {part}: {running:?}");
            assert!(of.iter().any(|news| news.rpm.is_some()), "{part}: {of:?}");
        }
        assert!(
            running
                .iter()
                .filter(|news| news.part.as_deref() == Some("driven"))
                .all(|news| news.duty.is_some()),
            "{running:?}"
        );
        assert!(
            layout >= 2,
            "listed again, so its outputs lose the mark: layout {layout}"
        );
        let (before, driven, after) = (
            last.before_rpm.expect("before"),
            last.driven_rpm.expect("driven"),
            last.after_rpm.expect("after"),
        );
        assert!(driven > before + 150.0, "{last:?}");
        assert!((after - before).abs() < 150.0, "{last:?}");
        let record = last.record.expect("a record");
        assert!(record.contains("result: PASSED"), "{record}");
        assert!(
            record.contains("every byte the hand-back puts back"),
            "{record}"
        );
        assert!(proven.holds("mock/board", &board), "proven on this machine");
        let file = last.record_file.expect("kept beside the logs");
        assert!(file.starts_with("proof-board-"), "{file}");
        assert_eq!(
            std::fs::read_to_string(scratch.path().join(&file)).expect("the kept record"),
            record
        );

        assert_eq!(settings.current().revision, 0, "nothing configured");
        mock.with(|mock| {
            assert_eq!(mock.last_written(&MockBackend::control_id()), None);
            assert!(mock.restore_calls >= 1, "handed back");
        });
        assert_eq!(machine.lock().held(), [] as [ControlId; 0]);
    }

    /// The GTX 1650 as the service opens it (ADR-0188): its readings on a
    /// sampler of their own, its coolers on the writable side beside the
    /// simulator - the emergency rule's source -, sharing `proven`.
    fn with_a_gtx(
        scratch: &Scratch,
        proven: &proven::Proven,
    ) -> (Shared, Inventory, testing::FakeCard, Sampling) {
        use crate::graphics::Found as _;
        let card = testing::FakeCard::gtx_1650();
        let mut readings = testing::nvidia_cards(
            vec![card.clone()],
            vec![testing::nvidia_instance(8)],
            Vec::new(),
            &slots::Anchors::default(),
        )
        .expect("the card");
        readings.remember(proven);
        let coolers = readings.coolers_every(Duration::from_millis(5));
        let mock = SharedMock::new();
        mock.with(|mock| mock.set_temperature(50.0));
        let mut backends = Backends::new();
        backends.add(Box::new(mock)).expect("the simulator");
        backends.add(Box::new(coolers)).expect("the card's coolers");
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        let (driver, _) = Driver::start(store, &mut backends);
        let machine = Shared::new(Machine::new(backends, driver));
        let sampling = Sampling::start(
            vec![Box::new(readings)],
            &["gpu/nvidia"],
            Duration::from_millis(5),
        )
        .expect("its readings beside its coolers");
        let (inventory, _) = machine.lock().enumerate();
        (machine, inventory, card, sampling)
    }

    /// Runs the proof ADR-0188 decided on the GTX 1650's cooler: driven to
    /// 80 % from the 43 % its card holds it at, measured by its own fan.
    fn prove_the_gtx(
        scratch: &Scratch,
        proven: &proven::Proven,
        steady: bool,
    ) -> (
        hwcockpit_ipc::ProofProgress,
        Shared,
        testing::FakeCard,
        String,
    ) {
        use hwcockpit_hw::gpu::nvapi::Coolers as _;
        let (machine, inventory, card, sampling) = with_a_gtx(scratch, proven);
        card.fans_stand_still(steady);
        let identity = nvidia::identity_of(card.identifiers(0).expect("answers"));
        let settings = nothing_assigned(scratch);
        let (last, _) = testing::run_a_proof_with(
            &machine,
            &inventory,
            &settings,
            (
                ControlId::new("gpu/nvidia/0/cooler/0").expect("an id"),
                hwcockpit_engine::model::SensorId::new("gpu/nvidia/0/fan/0").expect("an id"),
            ),
            proving::Witness {
                model: "NVIDIA GeForce GTX 1650".to_owned(),
                prefix: "gpu/nvidia/0".to_owned(),
                writing: "unproven".to_owned(),
                board: proven::Board::default(),
                proven: proven.clone(),
                logs: Some(scratch.path().to_path_buf()),
                device: Some(identity.clone()),
            },
            (
                (
                    hwcockpit_engine::proof::away_from(43.0, (41.0, 100.0)),
                    Some(43.0),
                    // Long enough for the writer's thread and the sampler's
                    // to have acted under a machine that runs every test at
                    // once: a part of ten milliseconds measured nothing on
                    // 2026-10-21.
                    hwcockpit_engine::proof::Settings {
                        watch: Duration::from_millis(100),
                        settle: Duration::from_millis(150),
                        measure: Duration::from_millis(100),
                        returned_for: Duration::from_millis(20),
                        return_within: Duration::from_secs(10),
                        ..hwcockpit_engine::proof::Settings::default()
                    },
                ),
                &sampling,
            ),
        );
        (
            last.expect("the proof run should have ended"),
            machine,
            card,
            identity,
        )
    }

    /// ADR-0188 through the loop: the proof run takes the GTX 1650's cooler
    /// over although it is offered `writable: false` - the one writer it
    /// takes -, drives it to 80 %, the speed follows, it is handed back to
    /// mode 0 and the speed returns. The card's model is proven, the cooler
    /// is offered writable from then on, and nothing is left held.
    #[test]
    fn a_proof_run_on_the_gtx_1650_moves_its_fan_hands_it_back_and_proves_its_model() {
        use crate::testing::CardCall;
        let scratch = Scratch::new();
        let proven = proven::Proven::at(scratch.path().join("proven.json"));
        let (last, machine, card, identity) = prove_the_gtx(&scratch, &proven, false);

        assert_eq!(last.state, hwcockpit_ipc::ProofState::Done, "{last:?}");
        let (before, driven, after) = (
            last.before_rpm.expect("before"),
            last.driven_rpm.expect("driven"),
            last.after_rpm.expect("after"),
        );
        assert!(driven > before + 150.0, "{last:?}");
        assert!((after - before).abs() < 200.0, "{last:?}");
        assert!((last.duty.expect("a duty") - 80.0).abs() < 0.01);
        let record = last.record.expect("a record");
        assert!(record.contains("result: PASSED"), "{record}");
        assert!(
            record.contains("# Device:   NVIDIA GeForce GTX 1650, gpu/nvidia/0"),
            "{record}"
        );
        assert!(record.contains("kind:   nvapi-fan-control-v1"), "{record}");
        assert!(proven.holds_device(&identity), "the model is proven");
        assert!(!proven.on_the_bench("gpu/nvidia/0/cooler/0"), "let go of");

        let calls = card.calls();
        assert!(
            calls.contains(&CardCall::SetControl {
                id: 1,
                level: 80,
                mode: 1
            }),
            "{calls:?}"
        );
        assert_eq!(
            calls.last(),
            Some(&CardCall::SetControl {
                id: 1,
                level: 0,
                mode: 0
            }),
            "handed back to its automatic"
        );
        assert_eq!(card.control(1), Some((0, 0)));
        assert_eq!(machine.lock().held(), [] as [ControlId; 0]);
        let (inventory, _) = machine.lock().enumerate();
        let cooler = inventory
            .controls
            .iter()
            .find(|control| control.id.as_str() == "gpu/nvidia/0/cooler/0")
            .expect("offered");
        assert!(cooler.writable, "writable once its model is proven");
    }

    /// The fan does not follow the level: the run fails with `did_not_move`,
    /// the cooler is handed back all the same, and the model stays unproven.
    #[test]
    fn a_proof_run_on_a_fan_that_does_not_follow_fails_and_hands_back() {
        let scratch = Scratch::new();
        let proven = proven::Proven::at(scratch.path().join("proven.json"));
        let (last, machine, card, identity) = prove_the_gtx(&scratch, &proven, true);

        assert_eq!(last.state, hwcockpit_ipc::ProofState::Aborted, "{last:?}");
        assert_eq!(last.problem.as_deref(), Some("did_not_move"), "{last:?}");
        assert!(!proven.holds_device(&identity));
        assert!(!proven.on_the_bench("gpu/nvidia/0/cooler/0"));
        let mut handed_back = false;
        for _ in 0..400 {
            handed_back = card.control(1) == Some((0, 0)) && machine.lock().held().is_empty();
            if handed_back {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
            let mut readings = Readings::new();
            machine.lock().read(&mut readings);
        }
        assert!(handed_back, "the card at {:?}", card.control(1));
        let (inventory, _) = machine.lock().enumerate();
        assert!(
            inventory
                .controls
                .iter()
                .filter(|control| control.id.as_str().starts_with("gpu/nvidia/"))
                .all(|control| !control.writable),
            "still shut"
        );
    }

    /// ADR-0041, through the loop, on a card written through the newer
    /// interface: the rule hands the cooler back to the card's own automatic
    /// - mode 0 - and never writes it to full.
    #[test]
    fn a_card_on_the_newer_interface_is_handed_back_in_an_emergency() {
        use crate::testing::CardCall;

        struct Stop(Stopping);
        impl Drop for Stop {
            fn drop(&mut self) {
                self.0.ask();
            }
        }

        let scratch = Scratch::new();
        let mock = SharedMock::new();
        let card = testing::FakeCard::gtx_1650();
        let mut backends = Backends::new();
        backends.add(Box::new(mock.clone())).expect("the simulator");
        backends
            .add(Box::new(
                nvidia::NvidiaCoolers::of_cards(Arc::new(card.clone()), Duration::from_millis(5))
                    .taking_over(),
            ))
            .expect("the card's coolers");
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        let (driver, _) = Driver::start(store, &mut backends);
        let machine = Shared::new(Machine::new(backends, driver));
        let (inventory, _) = machine.lock().enumerate();
        let settings = the_cooler_by_hand(&scratch);
        mock.with(|mock| mock.set_temperature(50.0));

        let board = Board::new();
        let stopping = Stopping::new();
        let waited = |what: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(20);
            while !what() {
                assert!(
                    Instant::now() < deadline,
                    "never reached: the card at {:?}",
                    card.control(1)
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        std::thread::scope(|scope| {
            scope.spawn(|| {
                Regulating {
                    machine: &machine,
                    heartbeat: &Heartbeat::new(),
                    board: &board,
                    history: &Recorder::new(60, 1000),
                    settings: &settings,
                    calibrations: &Desk::new(),
                    rescan: &Rescan::default(),
                    released: &ipc::Release::default(),
                    reclaim: &ipc::Reclaim::default(),
                    anchored: &slots::Anchored::default(),
                    emergency: Some(emergency::for_simulator()),
                    devices: emergency::Devices::default(),
                    guarded: true,
                    secured: true,
                    cycle_ms: 10,
                    sampling: &testing::nothing_sampled(),
                }
                .run(&inventory, &stopping);
            });
            let _stop = Stop(stopping.clone());
            waited(&|| card.control(1) == Some((60, 1)));
            mock.with(|mock| mock.set_temperature(120.0));
            waited(&|| board.status().emergency);
            waited(&|| card.control(1) == Some((0, 0)));
            let then = board.status().cycles;
            waited(&|| board.status().cycles >= then + 5);
            assert!(board.status().emergency, "the rule holds on");
        });

        let calls = card.calls();
        assert!(
            calls.iter().all(|call| !matches!(
                call,
                CardCall::SetControl { id: 1, level, mode: 1 } if *level != 60
            )),
            "only the level set by hand was written: {calls:?}"
        );
        let back = calls
            .iter()
            .position(|call| {
                *call
                    == CardCall::SetControl {
                        id: 1,
                        level: 0,
                        mode: 0,
                    }
            })
            .expect("handed back");
        assert!(
            calls[back..]
                .iter()
                .all(|call| !matches!(call, CardCall::SetControl { mode: 1, .. })),
            "nothing written after the hand-back: {calls:?}"
        );
        assert_eq!(card.control(1), Some((0, 0)));
    }

    /// Cancelled halfway down the ramp: the fan goes back at once and
    /// nothing half-measured reaches the configuration.
    #[test]
    fn a_cancelled_calibration_hands_the_fan_back_and_stores_nothing() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = nothing_assigned(&scratch);

        let watched = run_a_calibration(
            &machine,
            &inventory,
            &settings,
            calibrating_the_simulated_fan(),
            Some(12),
        );

        let last = watched.last.expect("the calibration should have ended");
        assert_eq!(last.state, hwcockpit_ipc::CalibrationState::Aborted);
        assert_eq!(last.problem.as_deref(), Some("cancelled"));
        assert!(last.result.is_none());
        assert_eq!(
            settings.revision(),
            0,
            "nothing was stored, no pairing either"
        );

        mock.with(|mock| {
            assert_eq!(
                mock.last_written(&MockBackend::control_id()),
                None,
                "the fan should be back with the board"
            );
            assert!(mock.restore_calls >= 1);
        });
    }

    /// A fan on a curve is the calibration's while it runs and the curve's
    /// again the moment it ends - not the board's in between.
    #[test]
    fn a_fan_on_a_curve_goes_back_to_its_curve_after_calibrating() {
        let scratch = Scratch::new();
        let (machine, inventory, mock) = simulated(&scratch);
        let settings = following_a_curve(&scratch);
        // 60 degrees on a line from 40 to 80 is 60 % - and 1200 rpm on the
        // simulated fan, where full duty is 1800.
        mock.with(|mock| mock.set_temperature(60.0));

        let watched = run_a_calibration(
            &machine,
            &inventory,
            &settings,
            calibrating_the_simulated_fan(),
            Some(12),
        );

        let last = watched.last.expect("the calibration should have ended");
        assert_eq!(last.problem.as_deref(), Some("cancelled"));
        assert!(
            watched.fastest > 1700.0,
            "full duty should have reached the fan, not the curve's 60 %: {}",
            watched.fastest
        );
        assert_eq!(
            mock.with(|mock| mock.last_written(&MockBackend::control_id())),
            Some(Duty::new(60.0)),
            "the curve should have the fan again"
        );
    }

    #[test]
    fn the_loop_beats_once_per_pass() {
        // The watchdog counts these. A loop that forgot to beat would be
        // handed its controls back while it was working.
        let scratch = Scratch::new();
        let (machine, inventory, _mock) = simulated(&scratch);
        let heartbeat = Heartbeat::new();
        let stopping = Stopping::new();
        stopping.ask();

        let mut watch = watchdog::Watchdog::with_escalation(
            machine.clone(),
            heartbeat.clone(),
            watchdog::PATIENCE,
            Box::new(|| panic!("the hardware is reachable in this test")),
        );
        Regulating {
            machine: &machine,
            heartbeat: &heartbeat,
            board: &Board::new(),
            history: &Recorder::new(60, 1000),
            settings: &following_a_curve(&scratch),
            calibrations: &Desk::new(),
            rescan: &Rescan::default(),
            released: &ipc::Release::default(),
            reclaim: &ipc::Reclaim::default(),
            anchored: &slots::Anchored::default(),
            emergency: Some(emergency::for_simulator()),
            devices: emergency::Devices::default(),
            guarded: true,
            secured: true,
            cycle_ms: 60_000,
            sampling: &testing::nothing_sampled(),
        }
        .run(&inventory, &stopping);

        assert_eq!(watch.look(), watchdog::Verdict::Beating);
    }
}
