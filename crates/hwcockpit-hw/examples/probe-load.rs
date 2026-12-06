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

//! Puts known load on the machine in phases and reads, side by side, every
//! counter whose scale ADR-0184 left unproven - so that one run says which
//! scale fits.
//!
//! ```text
//! cargo build --release -p hwcockpit-hw --example probe-load --locked
//! target\release\examples\probe-load.exe [--seconds 10] [--buffer-mib 1024]
//!     [--threads N] [--no-telemetry] [--mchbar <path to IntelMCHBAR.bin>]
//! ```
//!
//! Built in release: the load is plain Rust, and unoptimised it would not
//! move enough memory to judge anything. Needs an elevated prompt and
//! PawnIO. The memory controller's module is embedded since ADR-0187
//! (`modules::INTEL_MCHBAR`); a file given with `--mchbar` is loaded in its
//! place only where its size and SHA-256 are the embedded module's. Where it
//! does not load, the run goes on without those counters.
//!
//! # The phases
//!
//! Five, each `--seconds` long (10 by default) after a second of settling:
//!
//! 1. **idle** - the probe runs nothing but its own readings;
//! 2. **all cores busy** - one thread per logical processor, each a tight
//!    integer loop;
//! 3. **memory read** - the same threads stream reads over a buffer far
//!    larger than the caches (1 GiB by default), each over its own part,
//!    counting the bytes read;
//! 4. **memory copy** - the threads copy the buffer's first half onto its
//!    second, counting the bytes read and the bytes written;
//! 5. **idle** again.
//!
//! The bytes the probe moves a second are the ground truth for the bandwidth
//! counters. Other programs add to every counter, so the probe's own figure
//! is a lower bound of what the memory saw; the last section compares each
//! counter's rise above the idle phases with it.
//!
//! # What is read, once a second
//!
//! - **The telemetry** (ADR-0184) through the service's own hardware API -
//!   `cpu::telemetry::open`, the discovery, the table's samples, a 64-bit
//!   counter read high, low, high as the sampler reads it: the package's
//!   energy, the VCCIA and VCCGT regulators' energy, the memory's read and
//!   write bandwidth, the I/O's read and write bandwidth, raw, and the fixed
//!   region's crystal count as the heartbeat.
//! - **The energy counters** through `rapl::EnergyCounter`, as the service
//!   reads them: the package (`0x611`), the cores PP0 (`0x639`), the
//!   graphics PP1 (`0x641`), the DRAM (`0x619`) and the platform (`0x64D`),
//!   where each answers.
//! - **MCHBAR**, on Meteor Lake, through `memory::mchbar`:
//!   `PWM_RDCAS_COUNT` (D858h), `PWM_WRCAS_COUNT` (D8A0h),
//!   `PWM_TOTAL_REQCOUNT` (D840h) and `PACKAGE_ENERGY_STATUS` (593Ch), every
//!   quarter of a second so that a 32-bit word cannot run over unseen
//!   between two readings; `PACKAGE_POWER_SKU_UNIT` (5938h) once.
//!
//! # What it does to the machine
//!
//! Loads three PawnIO modules and reads: `IntelOOBMSM` (three reads, no
//! write, `cpu::telemetry`), `IntelMSR` through the energy counters (reads of
//! the listed registers alone, `cpu::calls`), and `IntelMCHBAR` (two reads,
//! no write, `memory::mchbar`). Nothing is written to hardware. The load
//! is ordinary computation and memory traffic of a user-space program: the
//! processor heats up and the fans spin up while it runs, and it ends with
//! the process - Ctrl+C stops it at any time.
//!
//! # What it prints
//!
//! What it will do; the processor and each source opened or why not; a line
//! a second in each phase, the telemetry's memory bandwidth at the bytes a
//! count the table gives it; a table per phase - the probe's bytes a second,
//! each bandwidth counter in counts a second and at each of its candidate
//! scales (the telemetry's at 16, 32 and 64 bytes a count, MCHBAR's at 32
//! and 64) with its ratio to the probe's figure, the package's power from the MSR,
//! the telemetry and MCHBAR, the IA regulator beside PP0 and the GT
//! regulator beside PP1, each regulator at 1/16384 J and at 10 nJ a count;
//! then "what the run says": which scale fits, from the numbers. It ends
//! with "nothing was written".
//!
//! # Where it is read
//!
//! The load in `hwcockpit_hw::probe::load` - the generator the detailed
//! hardware report's tick `--load` runs as well (`hwcockpitd --diagnose
//! --measure`, ADR-0187) - and the comparison in
//! `hwcockpit_hw::probe::load::scales`: this file parses its arguments and
//! drives the five phases.

use std::ffi::OsString;
use std::fmt;
use std::hint::black_box;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use hwcockpit_hw::cpu::Processor;
use hwcockpit_hw::pawnio::Library;
use hwcockpit_hw::probe::load::scales::{SETTLE, Scales};
use hwcockpit_hw::probe::load::{self, Load, Moved};

const USAGE: &str = "usage: probe-load [--seconds N (2-600)] [--buffer-mib N (64-65536)] \
                     [--threads N] [--no-telemetry] [--mchbar <path to IntelMCHBAR.bin>]";

/// A phase's length without `--seconds`.
const DEFAULT_SECONDS: u64 = 10;

/// The buffer without `--buffer-mib`: far larger than any cache.
const DEFAULT_BUFFER_MIB: u64 = 1024;

/// Between the start banner and the first phase.
const COUNTDOWN: Duration = Duration::from_secs(5);

const PHASES: [Load; 5] = [Load::Idle, Load::Cores, Load::Read, Load::Copy, Load::Idle];

#[derive(Debug)]
struct Options {
    seconds: u64,
    buffer_mib: u64,
    threads: usize,
    telemetry: bool,
    mchbar: Option<PathBuf>,
}

fn options() -> Result<Options, String> {
    let mut options = Options {
        seconds: DEFAULT_SECONDS,
        buffer_mib: DEFAULT_BUFFER_MIB,
        threads: load::threads(),
        telemetry: true,
        mchbar: None,
    };
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--no-telemetry") => options.telemetry = false,
            Some("--seconds") => options.seconds = number(args.next(), "--seconds", 2, 600)?,
            Some("--buffer-mib") => {
                options.buffer_mib = number(args.next(), "--buffer-mib", 64, 65_536)?;
            }
            Some("--threads") => {
                let threads = number(args.next(), "--threads", 1, 4096)?;
                options.threads = usize::try_from(threads).map_err(|error| error.to_string())?;
            }
            Some("--mchbar") => {
                let path = args.next().ok_or("--mchbar needs a path")?;
                options.mchbar = Some(PathBuf::from(path));
            }
            _ => return Err(format!("unknown argument {}", arg.to_string_lossy())),
        }
    }
    Ok(options)
}

fn number(value: Option<OsString>, name: &str, least: u64, most: u64) -> Result<u64, String> {
    let text = value.ok_or_else(|| format!("{name} needs a number"))?;
    match text.to_str().map(str::parse::<u64>) {
        Some(Ok(number)) if (least..=most).contains(&number) => Ok(number),
        _ => Err(format!(
            "{name}: {} is not a number from {least} to {most}",
            text.to_string_lossy()
        )),
    }
}

/// The console: what is written into it is printed at once, so that the
/// lines of a phase come as they are read.
struct Console;

impl fmt::Write for Console {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        print!("{text}");
        Ok(())
    }
}

fn main() -> ExitCode {
    let options = match options() {
        Ok(options) => options,
        Err(problem) => {
            eprintln!("{problem}");
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let processor = Processor::this_one();
    println!("probe-load");
    println!(
        "processor:      {} ({:?}, family {:#x}, model {:#x})",
        processor.brand.trim(),
        processor.vendor,
        processor.family,
        processor.model
    );
    announce(&options);
    let library = match Library::shared() {
        Ok(library) => library,
        Err(error) => {
            eprintln!("PawnIO could not be loaded: {error} - is this prompt elevated?");
            println!("nothing was written");
            return ExitCode::FAILURE;
        }
    };
    let mut out = Console;
    let Some(mut scales) = Scales::open(
        &mut out,
        library,
        &processor,
        options.telemetry,
        options.mchbar.as_deref(),
    ) else {
        println!("nothing was written");
        return ExitCode::FAILURE;
    };
    let Some(mut buffer) = load::buffer(options.buffer_mib) else {
        eprintln!("{} MiB could not be allocated", options.buffer_mib);
        println!("nothing was written");
        return ExitCode::FAILURE;
    };

    scales.wait_until(Instant::now() + COUNTDOWN);
    let moved = Moved::default();
    let mut phases = Vec::new();
    for (index, load) in PHASES.into_iter().enumerate() {
        println!();
        println!(
            "phase {} of {}: {} - {}",
            index + 1,
            PHASES.len(),
            load.name(),
            load.what(options.threads, options.buffer_mib)
        );
        let phase = load::run_phase(load, options.threads, &mut buffer, &moved, || {
            scales.measure(&mut out, load, &moved, options.seconds)
        });
        scales.say_phase(&mut out, &phase);
        phases.push(phase);
    }
    black_box(&buffer);
    scales.say_verdict(&mut out, &phases);
    println!();
    println!("nothing was written");
    ExitCode::SUCCESS
}

/// What the probe will do, before it does it.
fn announce(options: &Options) {
    let phases: Vec<&str> = PHASES.iter().map(|load| load.name()).collect();
    let total = (options.seconds + SETTLE.as_secs()) * u64::try_from(PHASES.len()).unwrap_or(5);
    println!();
    println!("what this probe does:");
    println!(
        "  phases {} - {} s each, after {} s of settling",
        phases.join(", "),
        options.seconds,
        SETTLE.as_secs()
    );
    println!(
        "  load on all cores ({} threads) and streams over {} MiB of memory, about {total} s in all",
        options.threads, options.buffer_mib
    );
    println!("  the processor heats up and the fans will spin up while it runs");
    println!("  it only reads counters: nothing is written to hardware");
    println!("  Ctrl+C stops it at any time; the load ends with the process");
    println!(
        "it starts {} s after the sources below are open",
        COUNTDOWN.as_secs()
    );
}
