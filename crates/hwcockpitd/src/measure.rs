// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The detailed hardware report: `hwcockpitd --diagnose --measure` (ADR-0187).
//!
//! ```text
//! hwcockpit-service.exe --diagnose --measure [--seconds N] [--load] [--firmware]
//!     [--registers] [--only s1,s2,...] [--out FILE]
//! ```
//!
//! A second depth of the report `--diagnose` writes, run standalone like it:
//! not through the pipe and not inside the running service, which may run
//! beside it or not run at all. It writes one file:
//!
//! - **the quick report** (`diagnose::build`) first, unless `--only` is
//!   given;
//! - **every section that applies to the machine** (`hwcockpit_hw::probe`,
//!   and the batteries, the graphics and the drives here), each asked once a
//!   second on a thread of its own and written into its own buffer, joined
//!   at the end under a heading each. Each line of a tick starts with the
//!   second since the start and the phase of the load.
//!
//! # How long
//!
//! 60 s, 120 s with `--load`; `--seconds N` sets the total, at least 10 and
//! at most an hour. With the load the first quarter is quiet, the middle half
//! under load, the last quarter after it ([`Timeline`]).
//!
//! # The ticks, each off unless given
//!
//! - **`--load`**: every core a tight integer loop for the middle half
//!   (`hwcockpit_hw::probe::load::Generator`); the processor grows warm and
//!   the fans loud. Stopped at the end whatever ends the run: the last
//!   second, Ctrl+C, an error - the generator stops when it is dropped.
//! - **`--firmware`**: commands to the processor's firmware - the SMU's
//!   table copied and read each second (ADR-0183) - and, on an ASUS notebook
//!   whose model is not listed, the firmware asked for its fans with the
//!   closed set of ADR-0185, as the stored switch
//!   `general.asus_firmware_fans` asks them. A listed model is asked in any
//!   case. Without the tick the SMU's section says in one line that it was
//!   not asked, and is not opened.
//! - **`--registers`**: the memory controller's registers through
//!   `IntelMCHBAR` (Intel only), where reading a reserved word is not ruled
//!   out to have an effect. Without the tick: one line, not opened.
//!
//! The processor's telemetry is read without a tick (ADR-0184).
//!
//! # Never
//!
//! A fan output written, the write path touched, a calibration or a proof
//! run (ADR-0173): no section can, and a test holds the run's sources to
//! naming none of it (`nothing_in_the_detailed_run_writes`). A section that
//! fails says so in its buffer, and the run goes on.
//!
//! # What can hang, and how it is bounded
//!
//! - A tick that takes longer than the second is not asked again until it
//!   has answered, as the service's sources are not; the seconds it missed
//!   are said after its answer.
//! - A section that does not open within the run, or does not answer at the
//!   end within [`TAIL_PATIENCE`], is said so and left; the process ends
//!   with it.
//! - The quick report is waited for at most [`QUICK_PATIENCE`].
//!
//! Ctrl+C (`hwcockpit_platform::service::on_console_stop`, the handler
//! `--console` uses) ends the run early: the load stops, the sections are
//! asked for their tail, and the file is written with what was read.
//!
//! # What leaves the machine
//!
//! The same as the quick report: no machine name, the report named by a
//! token drawn at random, serial numbers as salted pseudonyms in the quick
//! report and not at all in the sections - the drives by number and model,
//! the SMBIOS capture with every serial and asset tag replaced, the
//! telemetry without its raw regions, a battery never asked its serial
//! number, unique ID or manufacture date.

mod battery;
mod drives;
mod graphics;

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use hwcockpit_hw::cpu::{Processor, Vendor};
use hwcockpit_hw::probe::Section;
use hwcockpit_platform::service::Stopping;

/// How the arguments are written, for a mistake in them.
pub(crate) const USAGE: &str = "usage: hwcockpit-service --diagnose --measure [--seconds N] [--load] \
                                [--firmware] [--registers] [--only s1,s2,...] [--out FILE]";

/// How long a run takes without `--load` and `--seconds`.
pub(crate) const QUIET_SECONDS: u64 = 60;

/// How long a run takes with `--load` and without `--seconds`.
pub(crate) const LOADED_SECONDS: u64 = 120;

/// The shortest run `--seconds` takes: four seconds a quarter at least.
pub(crate) const LEAST_SECONDS: u64 = 10;

/// The longest: a watch over hours is a question of its own (ADR-0187,
/// "Not covered").
pub(crate) const MOST_SECONDS: u64 = 3600;

/// How long the quick report is waited for.
pub(crate) const QUICK_PATIENCE: Duration = Duration::from_secs(300);

/// How long the sections are waited for at the end, for their tail.
pub(crate) const TAIL_PATIENCE: Duration = Duration::from_secs(20);

/// The same after Ctrl+C: closing the window leaves the process five
/// seconds (`hwcockpit_platform::service`, `CONSOLE_GRACE`).
pub(crate) const TAIL_PATIENCE_STOPPED: Duration = Duration::from_secs(2);

// --- The sections -----------------------------------------------------------

/// A section of the detailed report, by the name `--only` takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Name {
    Processor,
    Energy,
    Board,
    Modules,
    Smu,
    Controller,
    Telemetry,
    NotebookFans,
    Battery,
    Graphics,
    Drives,
    Smbios,
}

impl Name {
    /// Every section, in the order of the report.
    pub(crate) const ORDER: [Self; 12] = [
        Self::Processor,
        Self::Energy,
        Self::Board,
        Self::Modules,
        Self::Smu,
        Self::Controller,
        Self::Telemetry,
        Self::NotebookFans,
        Self::Battery,
        Self::Graphics,
        Self::Drives,
        Self::Smbios,
    ];

    /// Its name on the command line and in the report.
    pub(crate) fn slug(self) -> &'static str {
        match self {
            Self::Processor => "processor",
            Self::Energy => "energy",
            Self::Board => "board",
            Self::Modules => "modules",
            Self::Smu => "smu",
            Self::Controller => "controller",
            Self::Telemetry => "telemetry",
            Self::NotebookFans => "notebook-fans",
            Self::Battery => "battery",
            Self::Graphics => "graphics",
            Self::Drives => "drives",
            Self::Smbios => "smbios",
        }
    }

    /// What it reads, for its heading.
    fn title(self) -> &'static str {
        match self {
            Self::Processor => "the processor, once a second",
            Self::Energy => "the processor's energy counters, once a second",
            Self::Board => "the mainboard chip, once a second",
            Self::Modules => "the memory modules on the SMBus",
            Self::Smu => "the SMU's power table (--firmware)",
            Self::Controller => "the memory controller's registers (--registers)",
            Self::Telemetry => "the processor's telemetry, once a second",
            Self::NotebookFans => "an ASUS notebook's fans through its firmware",
            Self::Battery => "the batteries, once a second",
            Self::Graphics => "the graphics, once a second",
            Self::Drives => "the drives, at the start and at the end",
            Self::Smbios => "the firmware's board and memory structures",
        }
    }

    fn from_slug(slug: &str) -> Option<Self> {
        Self::ORDER.into_iter().find(|name| name.slug() == slug)
    }
}

// --- The arguments ----------------------------------------------------------

/// What the command line asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Options {
    /// How long the run takes, in seconds.
    pub(crate) seconds: u64,
    /// `--load`.
    pub(crate) load: bool,
    /// `--firmware`.
    pub(crate) firmware: bool,
    /// `--registers`.
    pub(crate) registers: bool,
    /// `--only`, in the order of the report; `None` for every section.
    pub(crate) only: Option<Vec<Name>>,
    /// `--out`: a file that is not there yet - one that is is not overwritten.
    pub(crate) out: Option<PathBuf>,
}

/// Whether the command line asks for the detailed report.
pub(crate) fn asked(arguments: &[String]) -> bool {
    arguments.iter().any(|argument| argument == "--measure")
}

/// The options of a command line that holds `--diagnose --measure`; what
/// is wrong with it, in English, otherwise.
pub(crate) fn parse(arguments: &[String]) -> Result<Options, String> {
    let mut seconds: Option<u64> = None;
    let mut options = Options {
        seconds: QUIET_SECONDS,
        load: false,
        firmware: false,
        registers: false,
        only: None,
        out: None,
    };
    let mut given = arguments.iter();
    while let Some(argument) = given.next() {
        match argument.as_str() {
            "--diagnose" | "--measure" => {}
            "--load" => options.load = true,
            "--firmware" => options.firmware = true,
            "--registers" => options.registers = true,
            "--seconds" => {
                if seconds.is_some() {
                    return Err("--seconds is given twice".to_owned());
                }
                let text = given.next().ok_or("--seconds needs a number")?;
                match text.parse::<u64>() {
                    Ok(number) if (LEAST_SECONDS..=MOST_SECONDS).contains(&number) => {
                        seconds = Some(number);
                    }
                    _ => {
                        return Err(format!(
                            "--seconds: {text} is not a number from {LEAST_SECONDS} to {MOST_SECONDS}"
                        ));
                    }
                }
            }
            "--only" => {
                if options.only.is_some() {
                    return Err("--only is given twice".to_owned());
                }
                let text = given.next().ok_or("--only needs section names")?;
                options.only = Some(sections(text)?);
            }
            "--out" => {
                if options.out.is_some() {
                    return Err("--out is given twice".to_owned());
                }
                let path = given.next().ok_or("--out needs a file")?;
                if path.is_empty() || path.starts_with("--") {
                    return Err(format!("--out needs a file, not {path:?}"));
                }
                options.out = Some(PathBuf::from(path));
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    options.seconds = seconds.unwrap_or(if options.load {
        LOADED_SECONDS
    } else {
        QUIET_SECONDS
    });
    Ok(options)
}

/// The names of `--only`, comma-separated, each once, in the report's order.
fn sections(text: &str) -> Result<Vec<Name>, String> {
    let mut names = Vec::new();
    for part in text.split(',') {
        let slug = part.trim();
        if slug.is_empty() {
            return Err(format!("--only: an empty name in {text:?}"));
        }
        let Some(name) = Name::from_slug(slug) else {
            let known: Vec<&str> = Name::ORDER.iter().map(|name| name.slug()).collect();
            return Err(format!(
                "--only: {slug} is not a section; the sections are {}",
                known.join(", ")
            ));
        };
        names.push(name);
    }
    names.sort_unstable();
    names.dedup();
    Ok(names)
}

// --- The time line ----------------------------------------------------------

/// The phase a tick falls in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    /// A run without load.
    Idle,
    /// The first quarter of a run with load.
    Before,
    /// Its middle half, under load.
    Load,
    /// Its last quarter.
    After,
}

impl Phase {
    /// How a tick's line names it.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Before => "before",
            Self::Load => "load",
            Self::After => "after",
        }
    }
}

/// When each tick is and what phase it falls in.
///
/// Tick `s` reads at `s` seconds and stands for the second before it. With
/// the load, the load runs from `quarter` seconds to `seconds - quarter`:
/// ticks up to the quarter are before it, ticks after the load's end after
/// it, the rest under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Timeline {
    /// The ticks, one a second, numbered from one.
    pub(crate) seconds: u64,
    /// Whether the middle half is under load.
    pub(crate) load: bool,
}

impl Timeline {
    /// The seconds the load starts and stops at, where there is one.
    pub(crate) fn load_window(self) -> Option<(u64, u64)> {
        let quarter = self.seconds / 4;
        self.load
            .then(|| (quarter, self.seconds.saturating_sub(quarter)))
    }

    /// The phase of tick `second`.
    pub(crate) fn phase(self, second: u64) -> Phase {
        match self.load_window() {
            None => Phase::Idle,
            Some((start, _)) if second <= start => Phase::Before,
            Some((_, end)) if second <= end => Phase::Load,
            Some(_) => Phase::After,
        }
    }

    /// The phases in one line, for the header.
    fn said(self, threads: usize) -> String {
        match self.load_window() {
            None => format!("1-{} s without load", self.seconds),
            Some((start, end)) => format!(
                "1-{start} s before the load, {}-{end} s under load ({threads} threads, each a \
                 tight integer loop), {}-{} s after it",
                start.saturating_add(1),
                end.saturating_add(1),
                self.seconds
            ),
        }
    }
}

// --- What applies to the machine --------------------------------------------

/// What decides which sections apply: read before any of them opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Machine {
    /// The processor's vendor.
    pub(crate) vendor: Vendor,
    /// Whether the SMU's module knows the processor's code name.
    pub(crate) smu_known: bool,
    /// Whether the firmware names an ASUS board.
    pub(crate) asus: bool,
}

impl Machine {
    /// This machine: CPUID and the firmware's SMBIOS table, nothing more.
    fn this_one() -> Self {
        let processor = Processor::this_one();
        let (board, firmware) =
            hwcockpit_hw::memory::firmware::read_board_and_firmware().unwrap_or_default();
        let board = board.unwrap_or_default();
        let gate = hwcockpit_hw::acpi::asus::gate(
            board.maker.as_deref(),
            board.product.as_deref(),
            firmware.as_deref(),
        );
        Self {
            vendor: processor.vendor,
            smu_known: hwcockpit_hw::cpu::smu::CodeName::of(&processor).is_some(),
            asus: !matches!(gate, hwcockpit_hw::acpi::asus::Gate::Other),
        }
    }
}

/// What becomes of a section in this run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Planned {
    /// It runs.
    Run,
    /// Its tick was not given: one line, and it is not opened.
    NotAsked(&'static str),
    /// It does not apply to this machine.
    NotApplicable(&'static str),
}

/// What becomes of each section, in the report's order: those `--only`
/// names, or all.
pub(crate) fn plan(options: &Options, machine: Machine) -> Vec<(Name, Planned)> {
    Name::ORDER
        .into_iter()
        .filter(|name| options.only.as_ref().is_none_or(|only| only.contains(name)))
        .map(|name| (name, planned(name, options, machine)))
        .collect()
}

fn planned(name: Name, options: &Options, machine: Machine) -> Planned {
    let intel = machine.vendor == Vendor::Intel;
    match name {
        Name::Energy if machine.vendor == Vendor::Other => {
            Planned::NotApplicable("neither an Intel nor an AMD processor")
        }
        Name::Smu if machine.vendor != Vendor::Amd || !machine.smu_known => {
            Planned::NotApplicable("not an AMD processor whose SMU the module knows")
        }
        Name::Smu if !options.firmware => Planned::NotAsked(
            "Not asked: the tick --firmware was not given, so no command went to the SMU.",
        ),
        Name::Controller | Name::Telemetry if !intel => {
            Planned::NotApplicable("not an Intel processor")
        }
        Name::Controller if !options.registers => Planned::NotAsked(
            "Not asked: the tick --registers was not given, so the memory controller's \
             registers were not read.",
        ),
        Name::NotebookFans if !machine.asus => Planned::NotApplicable("not an ASUS machine"),
        _ => Planned::Run,
    }
}

/// Opens a section, on its own thread.
pub(crate) type Factory = Box<dyn FnOnce() -> Box<dyn Section> + Send>;

/// A factory for every section that runs, from `make`; none for a section
/// that does not - so a section whose tick was not given is never opened.
pub(crate) fn factories(
    plan: &[(Name, Planned)],
    mut make: impl FnMut(Name) -> Factory,
) -> Vec<(Name, Factory)> {
    plan.iter()
        .filter(|(_, planned)| *planned == Planned::Run)
        .map(|(name, _)| (*name, make(*name)))
        .collect()
}

/// The section `name` is, for a run of `seconds`; `unlisted` lets an ASUS
/// model that is not listed be asked for its fans.
fn section(name: Name, seconds: u64, unlisted: bool) -> Factory {
    use hwcockpit_hw::probe::{
        board, controller, energy, modules, notebook_fans, processor, smbios, smu, telemetry,
    };
    match name {
        Name::Processor => Box::new(move || Box::new(processor::Cpu::open(Some(seconds)))),
        Name::Energy => Box::new(move || Box::new(energy::Energy::open(Some(seconds)))),
        Name::Board => Box::new(move || Box::new(board::Board::open(Some(seconds)))),
        Name::Modules => Box::new(|| Box::new(modules::Modules::open())),
        Name::Smu => Box::new(|| Box::new(smu::Smu::open())),
        Name::Controller => Box::new(|| Box::new(controller::Controller::open(None))),
        Name::Telemetry => {
            Box::new(|| Box::new(telemetry::Telemetry::open(telemetry::Depth::Samples)))
        }
        Name::NotebookFans => Box::new(move || {
            Box::new(
                notebook_fans::NotebookFans::open(Some(seconds), unlisted)
                    .chosen_by("--firmware, or general.asus_firmware_fans"),
            )
        }),
        Name::Battery => Box::new(|| Box::new(battery::Batteries::open())),
        Name::Graphics => Box::new(|| Box::new(graphics::Graphics::open())),
        Name::Drives => Box::new(|| Box::new(drives::Drives::open())),
        Name::Smbios => Box::new(|| Box::new(smbios::Smbios::open())),
    }
}

// --- The load ---------------------------------------------------------------

/// What puts load on the machine: the generator, or a fake in a test.
pub(crate) trait Loader {
    /// Starts the load.
    fn start(&mut self);
    /// Stops it; stopping what is not running does nothing.
    fn stop(&mut self);
}

/// Every core busy (`hwcockpit_hw::probe::load::Generator`).
#[derive(Debug)]
struct Cores {
    threads: usize,
    running: Option<hwcockpit_hw::probe::load::Generator>,
}

impl Loader for Cores {
    fn start(&mut self) {
        if self.running.is_none() {
            self.running = Some(hwcockpit_hw::probe::load::Generator::cores(self.threads));
        }
    }

    fn stop(&mut self) {
        if let Some(mut running) = self.running.take() {
            running.stop();
        }
    }
}

/// Stops the load when it goes, whatever ends the run.
struct Stop<'a>(&'a mut dyn Loader);

impl Drop for Stop<'_> {
    fn drop(&mut self) {
        self.0.stop();
    }
}

// --- The run ----------------------------------------------------------------

/// The run's pace: a second, and how long the tails are waited for.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pace {
    /// One tick's length.
    pub(crate) second: Duration,
    /// How long the tails are waited for after the last tick.
    pub(crate) tail: Duration,
    /// The same after a stop.
    pub(crate) tail_stopped: Duration,
}

impl Pace {
    /// The run's own: a second a tick.
    const REAL: Self = Self {
        second: Duration::from_secs(1),
        tail: TAIL_PATIENCE,
        tail_stopped: TAIL_PATIENCE_STOPPED,
    };
}

/// What the main thread asks a section.
enum Ask {
    Tick(u64),
    Tail,
}

/// What a section answers.
enum Said {
    Head {
        text: String,
        ticks: bool,
        took: Duration,
    },
    Tick {
        second: u64,
        text: String,
        ticks: bool,
        took: Duration,
    },
    Tail(String),
    /// Its thread ended without a tail: it unwound.
    Gone,
}

/// Says [`Said::Gone`] when a section's thread ends without its tail.
struct Farewell {
    index: usize,
    said: Sender<(usize, Said)>,
    done: bool,
}

impl Drop for Farewell {
    fn drop(&mut self) {
        if !self.done {
            let _ = self.said.send((self.index, Said::Gone));
        }
    }
}

/// Where a section's thread stands, as the main thread sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Opening: its head has not come.
    Opening,
    /// Free for a tick.
    Free,
    /// Inside a tick.
    Busy,
    /// Its tail has come.
    Done,
    /// Its thread ended without a tail, or never started.
    Gone,
}

/// A section's thread, as the main thread keeps it.
struct Worker {
    asks: Option<Sender<Ask>>,
    buffer: String,
    state: State,
    /// Whether a tick has anything to read.
    ticks: bool,
    /// Seconds not asked while a tick ran.
    missed: u64,
}

impl Worker {
    /// Whether it is still to give its tail.
    fn waiting(&self) -> bool {
        !matches!(self.state, State::Done | State::Gone)
    }
}

/// What a run read, and how it went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ran {
    /// Each section's text, in the order handed in.
    pub(crate) buffers: Vec<(Name, String)>,
    /// The last tick asked.
    pub(crate) last: u64,
    /// Whether a stop ended the run before its last tick.
    pub(crate) stopped: bool,
    /// The seconds the load started and stopped at.
    pub(crate) load: Option<(u64, u64)>,
}

/// Starts a section's thread: it opens the section, says its head, then
/// answers each ask.
fn spawn(index: usize, name: Name, factory: Factory, said: Sender<(usize, Said)>) -> Worker {
    let (asks, asked) = mpsc::channel::<Ask>();
    let farewell = Farewell {
        index,
        said: said.clone(),
        done: false,
    };
    let started = std::thread::Builder::new()
        .name(format!("measure-{}", name.slug()))
        .spawn(move || answer(index, factory, &said, &asked, farewell));
    let mut worker = Worker {
        asks: Some(asks),
        buffer: String::new(),
        state: State::Opening,
        ticks: false,
        missed: 0,
    };
    if let Err(problem) = started {
        let _ = writeln!(
            worker.buffer,
            "Not read: the section's thread could not be started: {problem}"
        );
        worker.asks = None;
        worker.state = State::Gone;
    }
    worker
}

/// A section's thread.
fn answer(
    index: usize,
    factory: Factory,
    said: &Sender<(usize, Said)>,
    asked: &Receiver<Ask>,
    mut farewell: Farewell,
) {
    let began = Instant::now();
    let mut section = factory();
    let mut text = String::new();
    section.head(&mut text);
    let head = Said::Head {
        text,
        ticks: section.ticks(),
        took: began.elapsed(),
    };
    if said.send((index, head)).is_err() {
        farewell.done = true;
        return;
    }
    for ask in asked {
        match ask {
            Ask::Tick(second) => {
                let began = Instant::now();
                let mut text = String::new();
                section.tick(&mut text, second);
                let tick = Said::Tick {
                    second,
                    text,
                    ticks: section.ticks(),
                    took: began.elapsed(),
                };
                if said.send((index, tick)).is_err() {
                    break;
                }
            }
            Ask::Tail => {
                let mut text = String::new();
                section.tail(&mut text);
                farewell.done = true;
                let _ = said.send((index, Said::Tail(text)));
                return;
            }
        }
    }
    farewell.done = true;
}

/// A tick's text with the second and the phase before each of its lines.
fn stamped(second: u64, phase: Phase, text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let _ = writeln!(out, "{second:>4} s {:<6} {line}", phase.label());
    }
    out
}

/// Takes one answer into its worker's buffer.
fn take(workers: &mut [Worker], index: usize, said: Said, timeline: Timeline, pace: Pace) {
    let Some(worker) = workers.get_mut(index) else {
        return;
    };
    match said {
        Said::Head { text, ticks, took } => {
            worker.buffer.push_str(&text);
            if took > pace.second {
                let _ = writeln!(
                    worker.buffer,
                    "(opening took {:.1} s; the seconds before it were not asked)",
                    took.as_secs_f64()
                );
            }
            worker.state = State::Free;
            worker.ticks = ticks;
        }
        Said::Tick {
            second,
            text,
            ticks,
            took,
        } => {
            let phase = timeline.phase(second);
            worker.buffer.push_str(&stamped(second, phase, &text));
            if worker.missed > 0 {
                let _ = writeln!(
                    worker.buffer,
                    "{second:>4} s {:<6} (this tick took {:.1} s; the next {} seconds were not \
                     asked while it ran)",
                    phase.label(),
                    took.as_secs_f64(),
                    worker.missed
                );
                worker.missed = 0;
            }
            if worker.state == State::Busy {
                worker.state = State::Free;
            }
            worker.ticks = ticks;
        }
        Said::Tail(text) => {
            worker.buffer.push_str(&text);
            worker.state = State::Done;
        }
        Said::Gone => {
            let _ = writeln!(
                worker.buffer,
                "(the section's thread ended early; what it said until then is above)"
            );
            worker.state = State::Gone;
        }
    }
}

/// Waits until `until`, taking every answer that comes; `true` where a stop
/// was asked for in the meantime.
fn wait(
    until: Instant,
    said: &Receiver<(usize, Said)>,
    workers: &mut [Worker],
    stopping: &Stopping,
    (timeline, pace): (Timeline, Pace),
) -> bool {
    loop {
        if stopping.asked() {
            return true;
        }
        let now = Instant::now();
        if now >= until {
            return false;
        }
        let slice = until
            .saturating_duration_since(now)
            .min(Duration::from_millis(100));
        match said.recv_timeout(slice) {
            Ok((index, answer)) => take(workers, index, answer, timeline, pace),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                std::thread::sleep(slice);
            }
        }
    }
}

/// Asks every free section that has something to read for the tick of
/// `second`; one still inside its last tick is not asked, and the second is
/// counted as missed.
fn ask_ticks(workers: &mut [Worker], second: u64) {
    for worker in workers {
        if !worker.ticks {
            continue;
        }
        match worker.state {
            State::Busy => worker.missed = worker.missed.saturating_add(1),
            State::Free => {
                if let Some(asks) = &worker.asks
                    && asks.send(Ask::Tick(second)).is_ok()
                {
                    worker.state = State::Busy;
                }
            }
            State::Opening | State::Done | State::Gone => {}
        }
    }
}

/// Asks every section for its tail and waits for them at most `patience`;
/// one that does not give it is said so.
fn tails(
    workers: &mut [Worker],
    said: &Receiver<(usize, Said)>,
    patience: Duration,
    (timeline, pace): (Timeline, Pace),
) {
    for worker in workers.iter_mut() {
        if let Some(asks) = worker.asks.take()
            && worker.waiting()
        {
            let _ = asks.send(Ask::Tail);
        }
    }
    let until = Instant::now() + patience;
    while workers.iter().any(Worker::waiting) {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match said.recv_timeout(left) {
            Ok((index, answer)) => take(workers, index, answer, timeline, pace),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        }
    }
    for worker in workers.iter_mut().filter(|worker| worker.waiting()) {
        let said = if worker.state == State::Opening {
            "(it did not open within the run; nothing of it was read)".to_owned()
        } else {
            format!(
                "(no answer at the end within {} s; what it said until then is above)",
                patience.as_secs()
            )
        };
        let _ = writeln!(worker.buffer, "{said}");
    }
}

/// Runs `sections` over `timeline`: each on a thread of its own, a tick a
/// `pace.second` to each that is free, the load through `loader` for the
/// middle half, then the tails. Ends early where `stopping` is asked.
pub(crate) fn run(
    sections: Vec<(Name, Factory)>,
    timeline: Timeline,
    loader: &mut dyn Loader,
    stopping: &Stopping,
    pace: Pace,
) -> Ran {
    let stop = Stop(loader);
    let (said_by, said) = mpsc::channel::<(usize, Said)>();
    let names: Vec<Name> = sections.iter().map(|(name, _)| *name).collect();
    let mut workers: Vec<Worker> = sections
        .into_iter()
        .enumerate()
        .map(|(index, (name, factory))| spawn(index, name, factory, said_by.clone()))
        .collect();
    drop(said_by);

    let window = timeline.load_window();
    let mut load = None;
    let mut last = 0;
    let mut stopped = false;
    let start = Instant::now();
    for second in 1..=timeline.seconds {
        let due = start
            + pace
                .second
                .saturating_mul(u32::try_from(second).unwrap_or(u32::MAX));
        if wait(due, &said, &mut workers, stopping, (timeline, pace)) {
            stopped = true;
            break;
        }
        last = second;
        ask_ticks(&mut workers, second);
        if let Some((begin, end)) = window {
            if second == begin {
                stop.0.start();
                load = Some((begin, begin));
            }
            if second == end {
                stop.0.stop();
                load = load.map(|(begin, _)| (begin, end));
            }
        }
    }
    // Whatever ended the run, the load ends before the tails are asked.
    stop.0.stop();
    if let Some((begin, end)) = load
        && end <= begin
    {
        load = Some((begin, last));
    }
    let patience = if stopped {
        pace.tail_stopped
    } else {
        pace.tail
    };
    tails(&mut workers, &said, patience, (timeline, pace));
    drop(stop);

    Ran {
        buffers: names
            .into_iter()
            .zip(workers.into_iter().map(|worker| worker.buffer))
            .collect(),
        last,
        stopped,
        load,
    }
}

// --- The report -------------------------------------------------------------

/// What the header says besides the run.
#[derive(Debug, Clone)]
pub(crate) struct Facts {
    /// The report's token.
    pub(crate) token: String,
    /// Whether the run was elevated.
    pub(crate) elevated: bool,
    /// The threads of the load.
    pub(crate) threads: usize,
    /// Whether an unlisted ASUS model's fans were asked, and why.
    pub(crate) unlisted: Option<&'static str>,
    /// The quick report, or why it is not here.
    pub(crate) quick: Result<String, String>,
}

/// The report's header: what was asked, how it ran, what is in it.
fn header(options: &Options, plan: &[(Name, Planned)], ran: &Ran, facts: &Facts) -> String {
    let timeline = Timeline {
        seconds: options.seconds,
        load: options.load,
    };
    let yes = |flag: bool| if flag { "yes" } else { "no" };
    let mut report = String::with_capacity(64 * 1024);
    let _ = writeln!(report, "HardwareCockpit detailed hardware report");
    let _ = writeln!(report, "=================================");
    let _ = writeln!(report);
    let _ = writeln!(
        report,
        "Depth:        detailed - the quick report, then each section over time (ADR-0187)"
    );
    let _ = writeln!(
        report,
        "Tool:         hwcockpitd {}",
        env!("CARGO_PKG_VERSION")
    );
    let _ = writeln!(report, "Report:       {}", facts.token);
    let _ = writeln!(
        report,
        "Elevated:     {}",
        if facts.elevated { "yes" } else { "NO" }
    );
    let _ = writeln!(
        report,
        "Duration:     {} s, one tick a second{}",
        options.seconds,
        if ran.stopped {
            format!("; stopped after {} s (Ctrl+C)", ran.last)
        } else {
            String::new()
        }
    );
    let _ = writeln!(
        report,
        "Ticks:        --load {}, --firmware {}, --registers {}",
        yes(options.load),
        yes(options.firmware),
        yes(options.registers)
    );
    let _ = writeln!(report, "Phases:       {}", timeline.said(facts.threads));
    if options.load {
        let _ = writeln!(
            report,
            "Load:         {}",
            ran.load.map_or_else(
                || "not started".to_owned(),
                |(begin, end)| format!("from {begin} s to {end} s, then stopped")
            )
        );
    }
    if let Some(why) = facts.unlisted {
        let _ = writeln!(report, "ASUS fans:    {why}");
    }
    let running: Vec<&str> = plan
        .iter()
        .filter(|(_, planned)| !matches!(planned, Planned::NotApplicable(_)))
        .map(|(name, _)| name.slug())
        .collect();
    let _ = writeln!(report, "Sections:     {}", running.join(", "));
    if options.only.is_some() {
        let _ = writeln!(report, "Only:         as --only asked");
    }
    let absent: Vec<String> = plan
        .iter()
        .filter_map(|(name, planned)| match planned {
            Planned::NotApplicable(why) => Some(format!("{} ({why})", name.slug())),
            _ => None,
        })
        .collect();
    if !absent.is_empty() {
        let _ = writeln!(report, "Not here:     {}", absent.join("; "));
    }
    let _ = writeln!(
        report,
        "Quick report: {}",
        match &facts.quick {
            Ok(_) => "below",
            Err(why) => why.as_str(),
        }
    );
    let _ = writeln!(report);
    report
}

/// The whole report: the header, the quick report, then each section under
/// its heading, in the report's order.
pub(crate) fn compose(
    options: &Options,
    plan: &[(Name, Planned)],
    ran: &Ran,
    facts: &Facts,
) -> String {
    let mut report = header(options, plan, ran, facts);
    if let Ok(quick) = &facts.quick {
        report.push_str(quick);
        if !quick.ends_with('\n') {
            report.push('\n');
        }
    }

    for (name, planned) in plan {
        let text = match planned {
            Planned::Run => ran
                .buffers
                .iter()
                .find(|(ran_name, _)| ran_name == name)
                .map_or_else(
                    || "(not run)\n".to_owned(),
                    |(_, text)| {
                        if text.is_empty() {
                            "(it said nothing)\n".to_owned()
                        } else {
                            text.clone()
                        }
                    },
                ),
            Planned::NotAsked(line) => format!("{line}\n"),
            // Listed in the header; under a heading only where --only named
            // it, so that the asking is answered.
            Planned::NotApplicable(why) if options.only.is_some() => {
                format!("Does not apply to this machine: {why}.\n")
            }
            Planned::NotApplicable(_) => continue,
        };
        let heading = format!("Detailed: {} - {}", name.slug(), name.title());
        let _ = writeln!(report);
        let _ = writeln!(report, "{heading}");
        let _ = writeln!(report, "{}", "-".repeat(heading.chars().count()));
        report.push_str(&text);
        if !text.ends_with('\n') {
            report.push('\n');
        }
    }
    let _ = writeln!(report);
    let _ = writeln!(report, "-- end of detailed report --");
    report
}

// --- The program ------------------------------------------------------------

/// `hwcockpitd --diagnose --measure`: parses, runs, writes, says where.
///
/// A mistake on the command line ends the process with
/// [`crate::exit::USAGE`] after the usage is said.
pub(crate) fn main(arguments: &[String]) -> Result<()> {
    let options = match parse(arguments) {
        Ok(options) => options,
        Err(problem) => {
            say_usage(&problem);
            std::process::exit(crate::exit::USAGE);
        }
    };
    let stopping = Stopping::new();
    if let Err(problem) = hwcockpit_platform::service::on_console_stop(&stopping) {
        tracing::warn!(problem = %problem, "Ctrl+C will end the run without its file");
    }
    let written = write(&options, &stopping);
    hwcockpit_platform::service::console_finished();
    let path = written?;
    tracing::info!(report = %path.display(), "detailed hardware report written");
    crate::diagnose::announce(&path);
    Ok(())
}

/// Builds the report and writes it; where it was written.
fn write(options: &Options, stopping: &Stopping) -> Result<PathBuf> {
    let stored = crate::diagnose::Asked::stored();
    let stored_fans = stored.asus_firmware_fans;
    let elevated = hwcockpit_platform::is_elevated().unwrap_or(false);
    let quick = if options.only.is_some() {
        Err("left out: --only was given".to_owned())
    } else {
        quick_report(stored, stopping)
    };
    let token = match &quick {
        Ok((_, token)) => token.clone(),
        Err(_) => crate::diagnose::fresh_token(),
    };
    let quick = quick.map(|(text, _)| text);

    let machine = Machine::this_one();
    let plan = plan(options, machine);
    let unlisted = options.firmware || stored_fans;
    let threads = hwcockpit_hw::probe::load::threads();
    let ran = if stopping.asked() {
        Ran {
            buffers: Vec::new(),
            last: 0,
            stopped: true,
            load: None,
        }
    } else {
        let sections = factories(&plan, |name| section(name, options.seconds, unlisted));
        let mut loader = Cores {
            threads,
            running: None,
        };
        run(
            sections,
            Timeline {
                seconds: options.seconds,
                load: options.load,
            },
            &mut loader,
            stopping,
            Pace::REAL,
        )
    };
    let facts = Facts {
        token: token.clone(),
        elevated,
        threads,
        unlisted: machine.asus.then_some(if options.firmware {
            "an unlisted model is asked: --firmware was given"
        } else if unlisted {
            "an unlisted model is asked: general.asus_firmware_fans is on"
        } else {
            "an unlisted model is not asked: neither --firmware nor general.asus_firmware_fans"
        }),
        quick,
    };
    let text = compose(options, &plan, &ran, &facts);
    let path = match &options.out {
        Some(path) => path.clone(),
        None => crate::diagnose::report_place(&format!(
            "{}-detailed.txt",
            crate::diagnose::report_name(&token)
        ))?,
    };
    // A file of its own, never one that is there already: the window asks for
    // the report in the user's temporary folder and runs this elevated, and a
    // link put at that name beforehand would have this write wherever it
    // points, with an administrator's rights (CWE-59). Nor one that lies
    // elsewhere: a junction put in place of the folder after the window looked
    // at it is followed by the creation, so the file is asked where it lies,
    // and removed again before anything is written where that is not where it
    // was asked for. The run then ends with a code of its own,
    // `exit::REPORT_MISPLACED`, which the window and the command line say in
    // words of their own ([`Misplaced`], [`misplaced`]).
    let mut file = create(&path)?;
    std::io::Write::write_all(&mut file, text.as_bytes())
        .with_context(|| format!("writing the report to {}", path.display()))?;
    Ok(path)
}

/// Creates the report's file as a new one where it was asked for
/// (`create_new_where_asked`); [`Misplaced`] where it would have lain
/// elsewhere.
fn create(path: &std::path::Path) -> Result<std::fs::File> {
    match hwcockpit_platform::folder::create_new_where_asked(path) {
        Ok(file) => Ok(file),
        Err(refused @ hwcockpit_platform::PlatformError::Refused { .. }) => {
            Err(anyhow::Error::new(Misplaced {
                path: path.to_path_buf(),
                source: refused,
            }))
        }
        Err(other) => {
            Err(anyhow::Error::new(other)
                .context(format!("creating the report at {}", path.display())))
        }
    }
}

/// The report's new file did not lie where it was asked for, and is gone again:
/// a junction in place of a folder of its path.
#[derive(Debug, thiserror::Error)]
#[error("the report was not written: {} does not lie where it was asked for", path.display())]
pub(crate) struct Misplaced {
    /// The file asked for.
    path: PathBuf,
    /// What the platform said.
    #[source]
    source: hwcockpit_platform::PlatformError,
}

/// Whether a run failed because its file would not have lain where it was
/// asked for ([`Misplaced`]), which ends it with
/// [`crate::exit::REPORT_MISPLACED`] rather than the general failure.
pub(crate) fn misplaced(problem: &anyhow::Error) -> bool {
    problem.downcast_ref::<Misplaced>().is_some()
}

/// The quick report and its token, on a thread of its own, waited for at
/// most [`QUICK_PATIENCE`] and no longer than a stop.
fn quick_report(
    stored: crate::diagnose::Asked,
    stopping: &Stopping,
) -> Result<(String, String), String> {
    let (done, report) = mpsc::channel();
    let started = std::thread::Builder::new()
        .name("measure-quick".to_owned())
        .spawn(move || {
            let built = crate::diagnose::build(&stored);
            let _ = done.send((built.text, built.token));
        });
    if let Err(problem) = started {
        return Err(format!(
            "not built: its thread could not be started: {problem}"
        ));
    }
    let until = Instant::now() + QUICK_PATIENCE;
    loop {
        if stopping.asked() {
            return Err("not finished: the run was stopped".to_owned());
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(format!(
                "not finished within {} s",
                QUICK_PATIENCE.as_secs()
            ));
        }
        match report.recv_timeout(left.min(Duration::from_millis(200))) {
            Ok(built) => return Ok(built),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                return Err("not built: its thread ended early".to_owned());
            }
        }
    }
}

/// Tells the person at the keyboard what was wrong and how it is written.
#[expect(
    clippy::print_stderr,
    reason = "a command line mistake, said to the person who made it; not the service path"
)]
fn say_usage(problem: &str) {
    eprintln!("{problem}");
    eprintln!("{USAGE}");
    let names: Vec<&str> = Name::ORDER.iter().map(|name| name.slug()).collect();
    eprintln!("sections: {}", names.join(", "));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};

    fn arguments(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    fn parsed(text: &str) -> Result<Options, String> {
        parse(&arguments(text))
    }

    // --- The arguments --------------------------------------------------

    #[test]
    fn a_run_takes_a_minute_and_two_with_load() {
        let quiet = parsed("--diagnose --measure").expect("valid");
        assert_eq!(quiet.seconds, 60);
        assert!(!quiet.load && !quiet.firmware && !quiet.registers);
        assert_eq!(quiet.only, None);
        assert_eq!(quiet.out, None);
        let loaded = parsed("--diagnose --measure --load").expect("valid");
        assert_eq!(loaded.seconds, 120);
        // --seconds sets the total, wherever it stands.
        let set = parsed("--diagnose --seconds 30 --measure --load").expect("valid");
        assert_eq!(set.seconds, 30);
        assert!(set.load);
    }

    #[test]
    fn every_tick_and_the_file_are_taken() {
        let options = parsed(
            "--diagnose --measure --firmware --registers --load --seconds 10 --out C:\\x\\r.txt",
        )
        .expect("valid");
        assert!(options.firmware && options.registers && options.load);
        assert_eq!(options.seconds, 10);
        assert_eq!(options.out, Some(PathBuf::from("C:\\x\\r.txt")));
    }

    /// The names of --only, each once, in the report's order whatever order
    /// they were given in.
    #[test]
    fn only_takes_the_section_names() {
        let options =
            parsed("--diagnose --measure --only smbios,processor,energy,processor").expect("valid");
        assert_eq!(
            options.only,
            Some(vec![Name::Processor, Name::Energy, Name::Smbios])
        );
        let every = Name::ORDER
            .iter()
            .map(|name| name.slug())
            .collect::<Vec<_>>()
            .join(",");
        let options = parsed(&format!("--diagnose --measure --only {every}")).expect("valid");
        assert_eq!(options.only, Some(Name::ORDER.to_vec()));
        assert_eq!(
            Name::ORDER.map(Name::slug),
            [
                "processor",
                "energy",
                "board",
                "modules",
                "smu",
                "controller",
                "telemetry",
                "notebook-fans",
                "battery",
                "graphics",
                "drives",
                "smbios"
            ]
        );
    }

    #[test]
    fn a_bad_value_is_refused_with_what_is_wrong() {
        for (text, said) in [
            ("--diagnose --measure --seconds 9", "not a number from 10"),
            (
                "--diagnose --measure --seconds 3601",
                "not a number from 10",
            ),
            ("--diagnose --measure --seconds ten", "not a number"),
            ("--diagnose --measure --seconds", "needs a number"),
            ("--diagnose --measure --seconds 20 --seconds 30", "twice"),
            ("--diagnose --measure --only cpu", "cpu is not a section"),
            (
                "--diagnose --measure --only processor,,energy",
                "empty name",
            ),
            ("--diagnose --measure --only", "needs section names"),
            ("--diagnose --measure --out", "needs a file"),
            ("--diagnose --measure --out --load", "needs a file"),
            ("--diagnose --measure --quick", "unknown argument --quick"),
        ] {
            let problem = parsed(text).expect_err(text);
            assert!(problem.contains(said), "{text}: {problem}");
        }
    }

    #[test]
    fn the_detailed_report_is_asked_by_measure() {
        assert!(asked(&arguments("--diagnose --measure")));
        assert!(!asked(&arguments("--diagnose")));
    }

    // --- The time line --------------------------------------------------

    /// Two minutes with load: thirty seconds quiet, a minute under load,
    /// thirty seconds after it.
    #[test]
    fn the_load_has_the_middle_half() {
        let timeline = Timeline {
            seconds: 120,
            load: true,
        };
        assert_eq!(timeline.load_window(), Some((30, 90)));
        assert_eq!(timeline.phase(1), Phase::Before);
        assert_eq!(timeline.phase(30), Phase::Before);
        assert_eq!(timeline.phase(31), Phase::Load);
        assert_eq!(timeline.phase(90), Phase::Load);
        assert_eq!(timeline.phase(91), Phase::After);
        assert_eq!(timeline.phase(120), Phase::After);
        let count = |phase| (1..=120).filter(|s| timeline.phase(*s) == phase).count();
        assert_eq!(
            (
                count(Phase::Before),
                count(Phase::Load),
                count(Phase::After)
            ),
            (30, 60, 30)
        );
        let short = Timeline {
            seconds: 10,
            load: true,
        };
        assert_eq!(short.load_window(), Some((2, 8)));
        let quiet = Timeline {
            seconds: 60,
            load: false,
        };
        assert_eq!(quiet.load_window(), None);
        assert!((1..=60).all(|second| quiet.phase(second) == Phase::Idle));
        assert_eq!(
            timeline.said(8),
            "1-30 s before the load, 31-90 s under load (8 threads, each a tight integer \
             loop), 91-120 s after it"
        );
    }

    // --- What runs ------------------------------------------------------

    const AMD_ASUS: Machine = Machine {
        vendor: Vendor::Amd,
        smu_known: true,
        asus: true,
    };

    const INTEL: Machine = Machine {
        vendor: Vendor::Intel,
        smu_known: false,
        asus: false,
    };

    /// Without their ticks the SMU's and the memory controller's sections
    /// get a line and no factory - they are never opened.
    #[test]
    fn the_gated_sections_are_not_opened_without_their_tick() {
        let options = parsed("--diagnose --measure").expect("valid");
        for machine in [AMD_ASUS, INTEL] {
            let plan = plan(&options, machine);
            let mut made = Vec::new();
            let _ = factories(&plan, |name| {
                made.push(name);
                Box::new(|| Box::new(Quiet) as Box<dyn Section>)
            });
            assert!(!made.contains(&Name::Smu), "{machine:?}");
            assert!(!made.contains(&Name::Controller), "{machine:?}");
        }
        let amd = plan(&options, AMD_ASUS);
        assert!(matches!(
            amd.iter().find(|(name, _)| *name == Name::Smu),
            Some((_, Planned::NotAsked(line))) if line.contains("--firmware")
        ));
        let intel = plan(&options, INTEL);
        assert!(matches!(
            intel.iter().find(|(name, _)| *name == Name::Controller),
            Some((_, Planned::NotAsked(line))) if line.contains("--registers")
        ));

        let ticked = parsed("--diagnose --measure --firmware --registers").expect("valid");
        let mut made = Vec::new();
        let _ = factories(&plan(&ticked, AMD_ASUS), |name| {
            made.push(name);
            Box::new(|| Box::new(Quiet) as Box<dyn Section>)
        });
        assert!(made.contains(&Name::Smu));
        assert!(
            !made.contains(&Name::Controller),
            "the controller is Intel's"
        );
        let mut made = Vec::new();
        let _ = factories(&plan(&ticked, INTEL), |name| {
            made.push(name);
            Box::new(|| Box::new(Quiet) as Box<dyn Section>)
        });
        assert!(made.contains(&Name::Controller));
        assert!(!made.contains(&Name::Smu));
    }

    /// What does not apply is left out, and --only keeps to what it names.
    #[test]
    fn what_does_not_apply_is_left_out() {
        let options = parsed("--diagnose --measure").expect("valid");
        let intel = plan(&options, INTEL);
        for name in [Name::Smu, Name::NotebookFans] {
            assert!(matches!(
                intel.iter().find(|(planned, _)| *planned == name),
                Some((_, Planned::NotApplicable(_)))
            ));
        }
        let amd = plan(&options, AMD_ASUS);
        for name in [Name::Controller, Name::Telemetry] {
            assert!(matches!(
                amd.iter().find(|(planned, _)| *planned == name),
                Some((_, Planned::NotApplicable(_)))
            ));
        }
        let only = parsed("--diagnose --measure --only battery,processor").expect("valid");
        let names: Vec<Name> = plan(&only, INTEL).iter().map(|(name, _)| *name).collect();
        assert_eq!(names, [Name::Processor, Name::Battery]);
    }

    // --- The run --------------------------------------------------------

    /// A section that says nothing.
    struct Quiet;

    impl Section for Quiet {
        fn head(&mut self, _out: &mut dyn Write) {}
        fn tick(&mut self, _out: &mut dyn Write, _second: u64) {}
        fn tail(&mut self, _out: &mut dyn Write) {}
        fn ticks(&self) -> bool {
            false
        }
    }

    /// A section that says what it was asked, and takes `slow` over each
    /// tick of the seconds in `slow_at`.
    struct Saying {
        name: &'static str,
        slow: Duration,
        slow_at: Vec<u64>,
        opened: Arc<AtomicU32>,
    }

    impl Section for Saying {
        fn head(&mut self, out: &mut dyn Write) {
            self.opened.fetch_add(1, Ordering::SeqCst);
            let _ = writeln!(out, "{} opened", self.name);
        }
        fn tick(&mut self, out: &mut dyn Write, second: u64) {
            if self.slow_at.contains(&second) {
                std::thread::sleep(self.slow);
            }
            let _ = writeln!(out, "{} read", self.name);
        }
        fn tail(&mut self, out: &mut dyn Write) {
            let _ = writeln!(out, "{} done", self.name);
        }
    }

    /// The load's start and stop, as a test sees them.
    #[derive(Default)]
    struct Recorded(Arc<Mutex<Vec<&'static str>>>);

    impl Loader for Recorded {
        fn start(&mut self) {
            if let Ok(mut said) = self.0.lock() {
                said.push("start");
            }
        }
        fn stop(&mut self) {
            if let Ok(mut said) = self.0.lock() {
                said.push("stop");
            }
        }
    }

    const FAST: Pace = Pace {
        second: Duration::from_millis(20),
        tail: Duration::from_secs(2),
        tail_stopped: Duration::from_millis(200),
    };

    fn saying(name: &'static str, opened: &Arc<AtomicU32>) -> Factory {
        let opened = Arc::clone(opened);
        Box::new(move || {
            Box::new(Saying {
                name,
                slow: Duration::ZERO,
                slow_at: Vec::new(),
                opened,
            }) as Box<dyn Section>
        })
    }

    /// Every tick is stamped with its second and its phase, the load starts
    /// and stops once at the middle half's ends, and the tail comes last.
    #[test]
    fn a_run_stamps_each_tick_and_stops_the_load() {
        let opened = Arc::new(AtomicU32::new(0));
        let record = Recorded::default();
        let said = Arc::clone(&record.0);
        let mut loader = record;
        let ran = run(
            vec![
                (Name::Processor, saying("cpu", &opened)),
                (Name::Energy, saying("energy", &opened)),
            ],
            Timeline {
                seconds: 12,
                load: true,
            },
            &mut loader,
            &Stopping::new(),
            FAST,
        );
        assert_eq!(opened.load(Ordering::SeqCst), 2);
        assert!(!ran.stopped);
        assert_eq!(ran.last, 12);
        assert_eq!(ran.load, Some((3, 9)));
        let events = said.lock().map(|said| said.clone()).unwrap_or_default();
        assert_eq!(events.first(), Some(&"start"));
        assert_eq!(events.last(), Some(&"stop"));
        assert_eq!(events.iter().filter(|event| **event == "start").count(), 1);
        let (name, text) = &ran.buffers[0];
        assert_eq!(*name, Name::Processor);
        assert!(text.starts_with("cpu opened\n"), "{text}");
        assert!(text.ends_with("cpu done\n"), "{text}");
        // The ticks the run got to, in order, each with its phase; a tick
        // whose second came before the head answered is not asked.
        let ticks: Vec<&str> = text.lines().filter(|line| line.contains(" s ")).collect();
        assert_ne!(ticks, [] as [&str; 0]);
        for line in &ticks {
            let second: u64 = line
                .split_whitespace()
                .next()
                .and_then(|second| second.parse().ok())
                .expect("a second");
            let phase = Timeline {
                seconds: 12,
                load: true,
            }
            .phase(second);
            assert!(
                line.ends_with(&format!(" s {:<6} cpu read", phase.label())),
                "{line}"
            );
        }
        assert!(text.contains("  12 s after  cpu read"), "{text}");
    }

    /// A stop asked in the middle ends the run, stops the load all the same,
    /// and the sections still give their tails.
    #[test]
    fn a_stop_ends_the_run_and_the_load() {
        let opened = Arc::new(AtomicU32::new(0));
        let record = Recorded::default();
        let said = Arc::clone(&record.0);
        let mut loader = record;
        let stopping = Stopping::new();
        let asker = stopping.clone();
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            asker.ask();
        });
        let ran = run(
            vec![(Name::Processor, saying("cpu", &opened))],
            Timeline {
                seconds: 400,
                load: true,
            },
            &mut loader,
            &stopping,
            FAST,
        );
        let _ = stopper.join();
        assert!(ran.stopped);
        assert!(ran.last < 400);
        let events = said.lock().map(|said| said.clone()).unwrap_or_default();
        assert_eq!(events.last(), Some(&"stop"));
        assert!(
            ran.buffers[0].1.ends_with("cpu done\n"),
            "{:?}",
            ran.buffers
        );
    }

    /// A tick that takes longer than its second is not asked again until it
    /// answered, and what it missed is said after it.
    #[test]
    fn a_slow_tick_is_not_asked_again_until_it_answers() {
        let opened = Arc::new(AtomicU32::new(0));
        let slow: Factory = {
            let opened = Arc::clone(&opened);
            Box::new(move || {
                Box::new(Saying {
                    name: "slow",
                    slow: Duration::from_millis(110),
                    slow_at: vec![2],
                    opened,
                }) as Box<dyn Section>
            })
        };
        let ran = run(
            vec![(Name::Board, slow)],
            Timeline {
                seconds: 12,
                load: false,
            },
            &mut Recorded::default(),
            &Stopping::new(),
            FAST,
        );
        let text = &ran.buffers[0].1;
        let reads = text
            .lines()
            .filter(|line| line.ends_with("slow read"))
            .count();
        assert!(reads < 12, "{text}");
        assert!(
            text.contains("seconds were not asked while it ran"),
            "{text}"
        );
    }

    /// A section that never answers its head is left, said so, and the run
    /// ends on time.
    #[test]
    fn a_section_that_hangs_is_left() {
        struct Hanging;
        impl Section for Hanging {
            fn head(&mut self, _out: &mut dyn Write) {
                std::thread::sleep(Duration::from_secs(5));
            }
            fn tick(&mut self, _out: &mut dyn Write, _second: u64) {}
            fn tail(&mut self, _out: &mut dyn Write) {}
        }
        let started = Instant::now();
        let ran = run(
            vec![(
                Name::Drives,
                Box::new(|| Box::new(Hanging) as Box<dyn Section>),
            )],
            Timeline {
                seconds: 10,
                load: false,
            },
            &mut Recorded::default(),
            &Stopping::new(),
            Pace {
                tail: Duration::from_millis(100),
                ..FAST
            },
        );
        assert!(started.elapsed() < Duration::from_secs(3));
        assert!(
            ran.buffers[0].1.contains("did not open within the run"),
            "{:?}",
            ran.buffers
        );
    }

    // --- The report -----------------------------------------------------

    /// The header first, then the quick report, then each section under its
    /// heading in the report's order; a section not asked says so in one
    /// line, one that does not apply is named in the header alone.
    #[test]
    fn the_report_has_its_header_the_quick_report_and_the_headings_in_order() {
        let options = parsed("--diagnose --measure --load").expect("valid");
        let plan = plan(&options, AMD_ASUS);
        let ran = Ran {
            buffers: plan
                .iter()
                .filter(|(_, planned)| *planned == Planned::Run)
                .map(|(name, _)| (*name, format!("{} text\n", name.slug())))
                .collect(),
            last: 120,
            stopped: false,
            load: Some((30, 90)),
        };
        let facts = Facts {
            token: "0a1b2c3d".to_owned(),
            elevated: true,
            threads: 12,
            unlisted: Some("an unlisted model is not asked"),
            quick: Ok("HardwareCockpit hardware report\n-- end of report --\n".to_owned()),
        };
        let text = compose(&options, &plan, &ran, &facts);
        assert!(text.starts_with("HardwareCockpit detailed hardware report\n"));
        assert!(text.contains("Depth:        detailed"));
        assert!(text.contains("Duration:     120 s, one tick a second\n"));
        assert!(text.contains("Ticks:        --load yes, --firmware no, --registers no\n"));
        assert!(text.contains("Phases:       1-30 s before the load, 31-90 s under load"));
        assert!(text.contains("Load:         from 30 s to 90 s, then stopped\n"));
        assert!(text.contains("Not here:     controller (not an Intel processor)"));
        assert!(text.ends_with("\n-- end of detailed report --\n"));
        let quick = text
            .find("HardwareCockpit hardware report\n")
            .expect("the quick report");
        let mut at = quick;
        for (name, planned) in &plan {
            let heading = format!("\nDetailed: {} - {}\n", name.slug(), name.title());
            let found = text.find(&heading);
            if let Planned::NotApplicable(_) = planned {
                assert!(found.is_none(), "{heading}");
            } else {
                let found = found.unwrap_or_else(|| panic!("{heading} missing"));
                assert!(found > at, "{heading} out of order");
                at = found;
                let underline = "-".repeat(heading.trim().chars().count());
                assert!(text.get(found..).unwrap_or_default().contains(&underline));
            }
        }
        assert!(text.contains(
            "Detailed: smu - the SMU's power table (--firmware)\n\
             --------------------------------------------------\n\
             Not asked: the tick --firmware was not given"
        ));
        assert!(text.contains("processor text\n"));
    }

    /// With --only there is no quick report, and a named section that does
    /// not apply says so under its heading.
    #[test]
    fn only_leaves_the_quick_report_out_and_answers_what_it_named() {
        let options = parsed("--diagnose --measure --only telemetry,processor").expect("valid");
        let plan = plan(&options, AMD_ASUS);
        let ran = Ran {
            buffers: vec![(Name::Processor, "processor text\n".to_owned())],
            last: 60,
            stopped: false,
            load: None,
        };
        let facts = Facts {
            token: "0a1b2c3d".to_owned(),
            elevated: true,
            threads: 4,
            unlisted: None,
            quick: Err("left out: --only was given".to_owned()),
        };
        let text = compose(&options, &plan, &ran, &facts);
        assert!(text.contains("Quick report: left out: --only was given\n"));
        assert!(!text.contains("HardwareCockpit hardware report\n"));
        assert!(text.contains("Detailed: telemetry - the processor's telemetry, once a second\n"));
        assert!(text.contains("Does not apply to this machine: not an Intel processor.\n"));
        assert!(!text.contains("Detailed: energy"));
    }

    // --- What the run never does ------------------------------------------

    /// The run's sources - this file, its sections and the probes it opens -
    /// name no writer: no fan output, no takeover, no calibration, no proof,
    /// no cooler set. A test that reads text cannot prove the code calls
    /// none, but it catches the line that would.
    #[test]
    fn nothing_in_the_detailed_run_writes() {
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("the crates folder")
            .to_path_buf();
        let mut files = vec![
            crates.join("hwcockpitd/src/measure/battery.rs"),
            crates.join("hwcockpitd/src/measure/drives.rs"),
            crates.join("hwcockpitd/src/measure/graphics.rs"),
        ];
        let probes = crates.join("hwcockpit-hw/src/probe");
        files.push(crates.join("hwcockpit-hw/src/probe.rs"));
        for entry in std::fs::read_dir(&probes).expect("the probes") {
            let path = entry.expect("an entry").path();
            if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
        files.push(probes.join("load/scales.rs"));
        let calls = [
            ".set_level(",
            ".hand_back(",
            "SetControl",
            "set_control",
            "takeover",
            "Takeover",
            "calibrat",
            "prove(",
            "proving",
            "write_duty",
            "set_duty",
            "restore(",
        ];
        // The code, not what its comments say it does not do.
        let code = |text: &str| -> String {
            text.lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join(
                    "
",
                )
        };
        for file in &files {
            let text = code(&std::fs::read_to_string(file).expect("readable"));
            for call in calls {
                assert!(!text.contains(call), "{call} in {}", file.display());
            }
        }
        // This file names them only in this test.
        let own =
            std::fs::read_to_string(crates.join("hwcockpitd/src/measure.rs")).expect("readable");
        let before_tests = code(own.split("mod tests").next().unwrap_or_default());
        for call in calls {
            assert!(!before_tests.contains(call), "{call} in measure.rs");
        }
    }

    /// The memory controller's module is the detailed run's alone: no other
    /// source of the service names it (ADR-0187).
    #[test]
    fn only_the_detailed_run_names_the_memory_controller() {
        fn sources(folder: &std::path::Path, found: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(folder).expect("a folder") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    sources(&path, found);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    found.push(path);
                }
            }
        }
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        sources(&source, &mut files);
        assert!(files.len() > 10, "{files:?}");
        for file in files {
            if file.ends_with("measure.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&file).expect("readable");
            for name in ["IntelMCHBAR", "mchbar", "probe::controller", "INTEL_MCHBAR"] {
                assert!(!text.contains(name), "{name} in {}", file.display());
            }
        }
    }

    /// A report whose folder is a junction to somewhere else is not written -
    /// nothing is left where the junction points - and the failure is the one
    /// that ends the run with a code of its own, not the general one; a file
    /// that cannot be created at all is the general failure.
    #[test]
    #[cfg(windows)]
    fn a_report_behind_a_junction_is_misplaced() {
        let scratch = crate::testing::Scratch::new();
        let target = scratch.path().join("elsewhere");
        let junction = scratch.path().join("HardwareCockpit");
        std::fs::create_dir(&target).expect("target");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&target)
            .output()
            .expect("cmd runs");
        assert!(made.status.success(), "{made:?}");

        let refused = create(&junction.join("detailed-0123456789abcdef.txt"))
            .expect_err("not where it was asked for");
        assert!(misplaced(&refused), "{refused:#}");
        assert_eq!(
            std::fs::read_dir(&target).expect("readable").count(),
            0,
            "nothing left behind"
        );
        assert_eq!(crate::exit::REPORT_MISPLACED, 12);

        let missing =
            create(&scratch.path().join("absent").join("report.txt")).expect_err("no such folder");
        assert!(!misplaced(&missing), "{missing:#}");
        let written = create(&scratch.path().join("report.txt"));
        assert!(written.is_ok(), "{written:?}");
    }
}
