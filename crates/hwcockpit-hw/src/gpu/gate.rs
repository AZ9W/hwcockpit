// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One caller at a time inside a vendor's graphics library (ADR-0175).
//!
//! Whether NVAPI or ADL tolerates two threads inside it at once is said
//! nowhere this project may cite, and several threads of the service reach
//! each: the sampler that reads the cards, a request's thread that writes the
//! hardware report, the check at start. So each library has one gate for the
//! process - `GATE` in `nvapi.rs` and in `amd/library.rs` - and every call
//! into it passes that gate. Two gates and not one: a call into one vendor's
//! library has no reason to wait for the other's.
//!
//! Cut out of `nvapi.rs` on 2026-10-19, when ADL needed the same thing
//! (ADR-0118); its behaviour is unchanged.

use std::sync::{Condvar, Mutex, PoisonError};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

/// One caller at a time, and a caller may give up waiting.
///
/// A `Mutex<()>` would serialise the calls as well, but it cannot be waited
/// for with a deadline: a request's thread behind a call that hangs would
/// hang with it. So the gate is a holder under a mutex and a condition
/// variable, and a thread waits on that - for as long as it takes
/// ([`Gate::pass`]) or until a deadline ([`Gate::within`]).
///
/// **The thread that holds it passes again.** A probe holds the gate across
/// a whole report, whose every call passes it once more; and the first load
/// of a library runs under it while asking for its entry points through it.
/// A gate that did not let its holder through would stop that thread on
/// itself.
///
/// A lock poisoned by a panic elsewhere is taken as it is: the holder it
/// guards is two plain fields, and a gate that panicked would leave every
/// card unread.
#[derive(Debug)]
pub(crate) struct Gate {
    holder: Mutex<Holder>,
    freed: Condvar,
}

/// Who is inside the gate, and how many times over.
#[derive(Debug)]
struct Holder {
    thread: Option<ThreadId>,
    depth: usize,
}

/// Being inside the gate; leaving it is dropping this, on every way out -
/// a panic in the call included.
struct Passage<'a> {
    gate: &'a Gate,
}

impl Gate {
    pub(crate) const fn new() -> Self {
        Self {
            holder: Mutex::new(Holder {
                thread: None,
                depth: 0,
            }),
            freed: Condvar::new(),
        }
    }

    /// Runs `call` inside the gate, waiting as long as another thread is in
    /// it.
    pub(crate) fn pass<T>(&self, call: impl FnOnce() -> T) -> T {
        // Without a deadline `enter` waits until it is in; there is no other
        // way out of it.
        let passage = self.enter(None);
        let answer = call();
        drop(passage);
        answer
    }

    /// Runs `call` inside the gate, waiting at most `patience` for another
    /// thread to leave it; `None` when it did not.
    pub(crate) fn within<T>(&self, patience: Duration, call: impl FnOnce() -> T) -> Option<T> {
        let deadline = Instant::now().checked_add(patience);
        // A patience too long to add to the clock is no deadline at all.
        let passage = self.enter(deadline)?;
        let answer = call();
        drop(passage);
        Some(answer)
    }

    /// Comes in: at once where nobody is inside or this thread already is,
    /// otherwise once the holder leaves - or not, once `deadline` is past.
    fn enter(&self, deadline: Option<Instant>) -> Option<Passage<'_>> {
        let me = std::thread::current().id();
        let mut holder = self.holder.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            match holder.thread {
                None => {
                    holder.thread = Some(me);
                    holder.depth = 1;
                    return Some(Passage { gate: self });
                }
                Some(inside) if inside == me => {
                    holder.depth = holder.depth.saturating_add(1);
                    return Some(Passage { gate: self });
                }
                Some(_) => {}
            }
            holder = match deadline {
                None => self
                    .freed
                    .wait(holder)
                    .unwrap_or_else(PoisonError::into_inner),
                Some(deadline) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return None;
                    }
                    self.freed
                        .wait_timeout(holder, left)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
            };
        }
    }
}

impl Drop for Passage<'_> {
    fn drop(&mut self) {
        let mut holder = self
            .gate
            .holder
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        holder.depth = holder.depth.saturating_sub(1);
        if holder.depth == 0 {
            holder.thread = None;
            drop(holder);
            // Every waiter, not one: one whose deadline has passed takes no
            // turn, and the one that would have been woken in its place
            // must not sleep on.
            self.gate.freed.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two threads calling at once are taken one after the other: inside
    /// the gate there is never more than one (ADR-0175).
    ///
    /// Each call counts itself in, yields and sleeps to give the other thread
    /// every chance to overlap it, and counts itself out; the most ever
    /// counted in at once is what is asserted.
    #[test]
    fn the_gate_lets_one_thread_in_at_a_time() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let gate = Gate::new();
        let inside = AtomicUsize::new(0);
        let most = AtomicUsize::new(0);
        let calls = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    for _ in 0..200 {
                        gate.pass(|| {
                            let now = inside.fetch_add(1, Ordering::SeqCst) + 1;
                            most.fetch_max(now, Ordering::SeqCst);
                            std::thread::yield_now();
                            std::thread::sleep(Duration::from_micros(50));
                            inside.fetch_sub(1, Ordering::SeqCst);
                            calls.fetch_add(1, Ordering::SeqCst);
                        });
                    }
                });
            }
        });
        assert_eq!(calls.load(Ordering::SeqCst), 400, "every call was made");
        assert_eq!(
            most.load(Ordering::SeqCst),
            1,
            "two calls were inside the gate at once"
        );
    }

    /// A caller with a deadline is told the gate is busy while another
    /// thread holds it, and comes in once it is let go.
    #[test]
    fn a_caller_with_a_deadline_is_told_the_gate_is_busy() {
        use std::sync::mpsc;

        let gate = Gate::new();
        let (entered, inside) = mpsc::channel();
        let (release, released) = mpsc::channel::<()>();
        let gate = &gate;
        std::thread::scope(|scope| {
            scope.spawn(move || {
                gate.pass(|| {
                    entered.send(()).unwrap();
                    // As a call that does not come back, until let go.
                    released.recv().unwrap();
                });
            });
            inside.recv().unwrap();

            let started = Instant::now();
            assert_eq!(
                gate.within(Duration::from_millis(50), || "in"),
                None,
                "the holder is still inside"
            );
            assert!(
                started.elapsed() >= Duration::from_millis(50),
                "it waited its patience before it gave up"
            );

            release.send(()).unwrap();
            assert_eq!(
                gate.within(Duration::from_secs(5), || "in"),
                Some("in"),
                "the holder has left"
            );
        });
    }

    /// The thread that holds the gate passes it again, as a probe's calls
    /// do - a gate that stopped its own holder would hang the report on
    /// itself.
    #[test]
    fn the_holder_passes_its_own_gate() {
        let gate = Gate::new();
        let answer = gate.within(Duration::from_millis(50), || {
            gate.pass(|| gate.within(Duration::ZERO, || 7))
        });
        assert_eq!(answer, Some(Some(7)));
        // And it is free again afterwards, for another thread.
        std::thread::scope(|scope| {
            let other = scope.spawn(|| gate.within(Duration::from_millis(50), || 8));
            assert_eq!(other.join().unwrap(), Some(8));
        });
    }

    /// A call that panics inside the gate leaves it free.
    #[test]
    fn a_panic_inside_the_gate_lets_go_of_it() {
        let gate = Gate::new();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            gate.pass(|| panic!("a call that failed"));
        }));
        assert!(outcome.is_err());
        std::thread::scope(|scope| {
            let other = scope.spawn(|| gate.within(Duration::from_millis(50), || 9));
            assert_eq!(other.join().unwrap(), Some(9));
        });
    }
}
