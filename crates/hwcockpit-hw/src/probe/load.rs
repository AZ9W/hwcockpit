// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Known load on the machine: the load generator of `examples/probe-load.rs`
//! and of the detailed hardware report's tick `--load` (ADR-0187), and the
//! probe's comparison of the counters' scales under it ([`scales`]).
//!
//! # The loads
//!
//! - **[`Load::Cores`]** - one thread per logical processor, each a tight
//!   integer loop. What the report's run puts on, through [`Generator`]: it
//!   needs no memory of its own.
//! - **[`Load::Read`]** - the same threads stream reads over a buffer far
//!   larger than the caches, each over its own part, counting the bytes
//!   read.
//! - **[`Load::Copy`]** - the threads copy the buffer's first half onto its
//!   second, counting the bytes read and the bytes written.
//!
//! # What it does to the machine
//!
//! Ordinary computation and memory traffic of a user-space program: the
//! processor heats up and the fans spin up while it runs. Nothing is
//! written to hardware. It ends when it is stopped, when what holds it is
//! dropped, and with the process.

use std::hint::black_box;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{JoinHandle, Scope};

pub mod scales;

/// Words a load thread reads or copies before it counts and looks at the
/// stop flag: 64 KiB.
const BLOCK_WORDS: usize = 8192;

/// Steps of the integer loop between two looks at the stop flag.
const SPIN_STEPS: u32 = 1 << 16;

/// What a phase loads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Load {
    /// Nothing but the readings.
    Idle,
    /// Every core a tight integer loop.
    Cores,
    /// Reads streamed over the buffer.
    Read,
    /// The buffer's first half copied onto its second.
    Copy,
}

impl Load {
    /// Its name in the probe's text.
    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Cores => "all cores busy",
            Self::Read => "memory read",
            Self::Copy => "memory copy",
        }
    }

    /// What it puts on, with `threads` threads over a buffer of `mib` MiB.
    pub fn what(self, threads: usize, mib: u64) -> String {
        match self {
            Self::Idle => "the probe runs nothing but its readings".to_owned(),
            Self::Cores => format!("{threads} threads, each a tight integer loop"),
            Self::Read => format!("{threads} threads streaming reads over {mib} MiB"),
            Self::Copy => {
                format!("{threads} threads copying the first half of {mib} MiB onto the second")
            }
        }
    }
}

/// The threads to load the machine with: one per logical processor.
pub fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get)
}

/// The buffer, every word written once so that each page is the program's
/// before the first phase - a page never written may be read from nowhere.
/// `None` where it cannot be had.
pub fn buffer(mib: u64) -> Option<Vec<u64>> {
    let words = usize::try_from(mib.checked_mul(1024 * 1024 / 8)?).ok()?;
    let words = words - words % 2;
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(words).ok()?;
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    buffer.extend(
        std::iter::repeat_with(|| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            seed
        })
        .take(words),
    );
    Some(buffer)
}

/// The bytes the load itself moved.
#[derive(Debug, Default)]
pub struct Moved {
    /// Bytes read.
    pub read: AtomicU64,
    /// Bytes written.
    pub written: AtomicU64,
}

/// Sets the stop flag when it goes, so the load ends whatever ends the
/// measuring.
struct StopOnDrop<'a>(&'a AtomicBool);

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Runs `measure` while `load` runs on `threads` threads over `buffer`, and
/// stops the load when `measure` returns - or unwinds.
pub fn run_phase<T>(
    load: Load,
    threads: usize,
    buffer: &mut [u64],
    moved: &Moved,
    measure: impl FnOnce() -> T,
) -> T {
    let stop = AtomicBool::new(false);
    let stop = &stop;
    std::thread::scope(|scope| {
        let _stop = StopOnDrop(stop);
        spawn_load(scope, load, buffer, threads, stop, moved);
        measure()
    })
}

fn spawn_load<'scope>(
    scope: &'scope Scope<'scope, '_>,
    load: Load,
    buffer: &'scope mut [u64],
    threads: usize,
    stop: &'scope AtomicBool,
    moved: &'scope Moved,
) {
    let threads = threads.max(1);
    match load {
        Load::Idle => {}
        Load::Cores => {
            for seed in 0..threads {
                scope.spawn(move || spin(u64::try_from(seed).unwrap_or(0), stop));
            }
        }
        Load::Read => {
            let part = buffer.len().div_ceil(threads).max(1);
            for words in buffer.chunks(part) {
                scope.spawn(move || stream_read(words, stop, moved));
            }
        }
        Load::Copy => {
            let half = buffer.len() / 2;
            let (from, to) = buffer.split_at_mut(half);
            let part = half.div_ceil(threads).max(1);
            for (source, target) in from.chunks(part).zip(to.chunks_mut(part)) {
                scope.spawn(move || stream_copy(source, target, stop, moved));
            }
        }
    }
}

/// A tight integer loop until stopped.
fn spin(seed: u64, stop: &AtomicBool) {
    let mut state = seed | 1;
    while !stop.load(Ordering::Relaxed) {
        for _ in 0..SPIN_STEPS {
            state = black_box(state)
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
        }
    }
    black_box(state);
}

/// Reads `words` from end to end, over and over, counting the bytes read.
fn stream_read(words: &[u64], stop: &AtomicBool, moved: &Moved) {
    let mut sum = 0u64;
    while !stop.load(Ordering::Relaxed) {
        for block in words.chunks(BLOCK_WORDS) {
            let block = black_box(block);
            sum = block.iter().fold(sum, |sum, word| sum.wrapping_add(*word));
            moved.read.fetch_add(bytes(block), Ordering::Relaxed);
            if stop.load(Ordering::Relaxed) {
                break;
            }
        }
    }
    black_box(sum);
}

/// Copies `source` onto `target`, over and over, counting the bytes read
/// and written. The two have the same length: equal parts of equal halves.
fn stream_copy(source: &[u64], target: &mut [u64], stop: &AtomicBool, moved: &Moved) {
    while !stop.load(Ordering::Relaxed) {
        for (from, to) in source
            .chunks(BLOCK_WORDS)
            .zip(target.chunks_mut(BLOCK_WORDS))
        {
            let from = black_box(from);
            to.copy_from_slice(from);
            black_box(&mut *to);
            moved.read.fetch_add(bytes(from), Ordering::Relaxed);
            moved.written.fetch_add(bytes(to), Ordering::Relaxed);
            if stop.load(Ordering::Relaxed) {
                break;
            }
        }
    }
}

fn bytes(words: &[u64]) -> u64 {
    u64::try_from(size_of_val(words)).unwrap_or(u64::MAX)
}

/// Every core busy, on threads of its own, until it is stopped or dropped:
/// the detailed report's load (ADR-0187, "Last erzeugen").
///
/// Dropping it stops it, so that a run that ends early - an error, Ctrl+C,
/// a panic unwinding - does not leave the machine under load for as long as
/// the process lives.
#[derive(Debug)]
pub struct Generator {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl Generator {
    /// Starts [`Load::Cores`] on `threads` threads - as many as could be
    /// started.
    pub fn cores(threads: usize) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let threads = (0..threads.max(1))
            .filter_map(|seed| {
                let stop = Arc::clone(&stop);
                std::thread::Builder::new()
                    .name(format!("load-{seed}"))
                    .spawn(move || spin(u64::try_from(seed).unwrap_or(0), &stop))
                    .ok()
            })
            .collect();
        Self { stop, threads }
    }

    /// How many threads are running.
    pub fn running(&self) -> usize {
        self.threads.len()
    }

    /// Stops the load and waits for its threads: each looks at the flag
    /// every few milliseconds.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

impl Drop for Generator {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The generator starts its threads, and stopping it - or dropping it -
    /// ends every one of them.
    #[test]
    fn the_load_stops_when_asked_and_when_dropped() {
        let mut load = Generator::cores(2);
        assert_eq!(load.running(), 2);
        load.stop();
        assert_eq!(load.running(), 0);
        let dropped = Generator::cores(1);
        let flag = Arc::clone(&dropped.stop);
        drop(dropped);
        assert!(flag.load(Ordering::Relaxed));
    }

    /// A phase's load stops when its measuring returns: the threads of the
    /// scope are joined before `run_phase` gives the result back.
    #[test]
    fn a_phase_s_load_stops_with_its_measuring() {
        let mut buffer = buffer(1).expect("a MiB");
        let moved = Moved::default();
        let said = run_phase(Load::Read, 2, &mut buffer, &moved, || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            7
        });
        assert_eq!(said, 7);
        let read = moved.read.load(Ordering::Relaxed);
        assert!(read > 0);
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(moved.read.load(Ordering::Relaxed), read);
    }

    #[test]
    fn a_buffer_has_an_even_number_of_words() {
        let buffer = buffer(1).expect("a MiB");
        assert_eq!(buffer.len(), 131_072);
        assert_eq!(buffer.len() % 2, 0);
    }
}
