// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An answer the window asks the service for on a clock of its own, while
//! somebody reads it ([`Polled`]).
//!
//! - **Only while it is read.** The first page that reads it in a frame
//!   starts the clock and asks at once; a frame in which nobody read it stops
//!   the clock, and what was answered goes with it ([`Polled::settle`]
//!   after each frame).
//! - **Every so often**, on the clock the first read started: a turn that
//!   falls due while the last question is still out is dropped, one asked for
//!   meanwhile is owed and goes out when the answer lands.
//! - **Never while the window is minimised**: a turn then is owed and goes
//!   out once when it is shown again.
//! - **At once when the connection comes back** (`back`) and when the service
//!   enumerated anew (`renewed`, the layout's number).
//! - **A failed ask keeps the last answer**, and a question of an earlier
//!   round - one put before the clock was stopped and started again - lands
//!   nowhere.
//!
//! The questions themselves go through the bridge's desk (`requests.rs`):
//! [`Polled::read`] says when one is due and in which round, the caller
//! writes it down, and the answer comes back to [`Polled::landed`].

/// What a read is told about the window and the service.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Turn {
    /// The frame's time, in egui's seconds.
    pub(crate) now: f64,
    /// Whether there is a session.
    pub(crate) connected: bool,
    /// The layout's number, where there is a layout.
    pub(crate) renewed: Option<u64>,
    /// Whether the window is minimised.
    pub(crate) hidden: bool,
}

/// A clock while it runs (`pace`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Run {
    /// When the next turn is due.
    next: f64,
    /// Whether a question is out.
    busy: bool,
    /// Whether a turn is owed.
    owed: bool,
    /// The connection at the last read.
    back_was: bool,
    /// The layout's number at the last read.
    renewed_was: Option<u64>,
}

/// An answer asked for on a clock (`Polled`).
#[derive(Debug, Clone)]
pub(crate) struct Polled<T> {
    /// Seconds between two turns.
    every: f64,
    /// What it says before anything was answered.
    initial: T,
    value: T,
    answered: bool,
    /// Counts the clock's starts; an answer of another round is dropped.
    round: u64,
    run: Option<Run>,
    /// Whether it was read in this frame.
    read: bool,
}

impl<T: Clone> Polled<T> {
    /// A source asked every `every` seconds, saying `initial` until it has
    /// an answer.
    pub(crate) fn new(every: f64, initial: T) -> Self {
        Self {
            every,
            value: initial.clone(),
            initial,
            answered: false,
            round: 0,
            run: None,
            read: false,
        }
    }

    /// The last answer, or what it says before one.
    pub(crate) fn value(&self) -> &T {
        &self.value
    }

    /// Whether anything came back since the clock started, an answer or a
    /// failure.
    pub(crate) fn answered(&self) -> bool {
        self.answered
    }

    /// Read in this frame: starts the clock where it was not running, and
    /// says the round to put a question in where one is due now.
    pub(crate) fn read(&mut self, turn: Turn) -> Option<u64> {
        self.read = true;
        let started = self.run.is_none();
        if started {
            self.round += 1;
        }
        let every = self.every;
        let run = self.run.get_or_insert(Run {
            next: turn.now + every,
            busy: false,
            owed: false,
            back_was: turn.connected,
            renewed_was: turn.renewed,
        });
        let mut fire = false;
        let mut take = |run: &mut Run, scheduled: bool| {
            if turn.hidden {
                run.owed = true;
            } else if run.busy {
                if !scheduled {
                    run.owed = true;
                }
            } else {
                fire = true;
                run.busy = true;
                run.owed = false;
            }
        };
        if started {
            take(run, false);
        }
        if turn.connected && !run.back_was {
            take(run, false);
        }
        run.back_was = turn.connected;
        if let (Some(now), Some(was)) = (turn.renewed, run.renewed_was)
            && now != was
        {
            take(run, false);
        }
        run.renewed_was = turn.renewed;
        if turn.now >= run.next {
            // One turn however many fell due, as a timer that was held up
            // fires once.
            while turn.now >= run.next {
                run.next += every;
            }
            take(run, true);
        }
        // Shown again, or the answer landed: what is owed goes out.
        if !turn.hidden && run.owed && !run.busy {
            take(run, false);
        }
        fire.then_some(self.round)
    }

    /// Asks out of turn (`now` of `pace`): at the next read where nothing is
    /// out, once the answer lands where something is, once the window is
    /// shown where it is minimised. Nothing while the clock does not run.
    pub(crate) fn nudge(&mut self) {
        if let Some(run) = &mut self.run {
            run.owed = true;
        }
    }

    /// When the clock's next turn is due, for the frame to be drawn then.
    pub(crate) fn next_due(&self) -> Option<f64> {
        self.run.map(|run| run.next)
    }

    /// The answer to the question of `round`: what was asked for, or `None`
    /// where nobody answered, which keeps what was there.
    pub(crate) fn landed(&mut self, round: u64, answer: Option<T>) {
        if round != self.round {
            return;
        }
        if let Some(value) = answer {
            self.value = value;
        }
        self.answered = true;
        if let Some(run) = &mut self.run {
            run.busy = false;
        }
    }

    /// After a frame: a clock nobody read in it stops, and what it was told
    /// goes with it.
    pub(crate) fn settle(&mut self) {
        if !self.read && self.run.is_some() {
            self.run = None;
            self.round += 1;
            self.value = self.initial.clone();
            self.answered = false;
        }
        self.read = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(now: f64) -> Turn {
        Turn {
            now,
            connected: true,
            renewed: Some(1),
            hidden: false,
        }
    }

    #[test]
    fn the_first_read_asks_at_once_and_then_on_the_clock() {
        let mut polled = Polled::new(60.0, Vec::<u32>::new());
        let round = polled.read(at(0.0)).expect("asked at once");
        assert_eq!(polled.read(at(1.0)), None, "the question is out");
        polled.landed(round, Some(vec![1]));
        assert_eq!(polled.value(), &[1]);
        assert!(polled.answered());
        assert_eq!(polled.read(at(59.0)), None);
        assert_eq!(polled.read(at(60.0)), Some(round));
        assert_eq!(polled.next_due(), Some(120.0));
    }

    #[test]
    fn a_turn_due_while_a_question_is_out_is_dropped() {
        let mut polled = Polled::new(5.0, 0);
        let round = polled.read(at(0.0)).expect("asked");
        assert_eq!(polled.read(at(5.0)), None);
        polled.landed(round, Some(1));
        // Nothing owed: the scheduled turn was dropped.
        assert_eq!(polled.read(at(6.0)), None);
        assert_eq!(polled.read(at(10.0)), Some(round));
    }

    #[test]
    fn a_failure_keeps_the_last_answer() {
        let mut polled = Polled::new(5.0, 0);
        let round = polled.read(at(0.0)).expect("asked");
        polled.landed(round, Some(7));
        let round = polled.read(at(5.0)).expect("asked again");
        polled.landed(round, None);
        assert_eq!(*polled.value(), 7);
    }

    #[test]
    fn nobody_reading_it_stops_the_clock_and_forgets_the_answer() {
        let mut polled = Polled::new(5.0, 0);
        let round = polled.read(at(0.0)).expect("asked");
        polled.settle();
        polled.settle();
        assert_eq!(polled.next_due(), None);
        // An answer of the stopped clock lands nowhere.
        polled.landed(round, Some(3));
        assert_eq!(*polled.value(), 0);
        assert!(!polled.answered());
        let again = polled.read(at(9.0)).expect("asked at once");
        assert_ne!(again, round);
    }

    #[test]
    fn hidden_a_turn_is_owed_and_goes_out_once_when_shown() {
        let mut polled = Polled::new(5.0, 0);
        let round = polled.read(at(0.0)).expect("asked");
        polled.landed(round, Some(1));
        let hidden = Turn {
            hidden: true,
            ..at(5.0)
        };
        assert_eq!(polled.read(hidden), None);
        assert_eq!(
            polled.read(Turn {
                now: 12.0,
                ..hidden
            }),
            None
        );
        assert_eq!(polled.read(at(13.0)), Some(round));
        assert_eq!(polled.read(at(13.5)), None);
    }

    #[test]
    fn the_connection_back_and_a_new_layout_ask_at_once() {
        let mut polled = Polled::new(60.0, 0);
        let round = polled.read(at(0.0)).expect("asked");
        polled.landed(round, Some(1));
        let gone = Turn {
            connected: false,
            ..at(1.0)
        };
        assert_eq!(polled.read(gone), None);
        assert_eq!(polled.read(at(2.0)), Some(round), "back");
        polled.landed(round, Some(2));
        let renewed = Turn {
            renewed: Some(2),
            ..at(3.0)
        };
        assert_eq!(polled.read(renewed), Some(round), "a new layout");
    }

    /// "owes the first ask when it starts in a hidden window": nothing while
    /// minimised, the first ask as it is shown.
    #[test]
    fn started_hidden_it_owes_the_first_ask() {
        let mut polled = Polled::new(5.0, 0);
        let hidden = Turn {
            hidden: true,
            ..at(0.0)
        };
        assert_eq!(polled.read(hidden), None);
        assert!(polled.read(at(0.5)).is_some());
    }

    /// "holds an ask out of turn until the one in flight has landed": the
    /// connection came back while the first ask was out; the ask wanted
    /// goes out once that one has landed, answered or not.
    #[test]
    fn an_ask_out_of_turn_waits_for_the_one_in_flight() {
        let mut polled = Polled::new(60.0, 0);
        let round = polled.read(at(0.0)).expect("asked");
        polled.nudge();
        assert_eq!(polled.read(at(0.1)), None, "one is out");
        polled.landed(round, None);
        assert_eq!(polled.read(at(0.2)), Some(round));
    }

    /// "says it has heard after a first ask that failed", and still says
    /// what it says before any answer.
    #[test]
    fn a_first_ask_that_failed_is_heard() {
        let mut polled = Polled::new(5.0, Vec::<String>::new());
        let round = polled.read(at(0.0)).expect("asked");
        assert!(!polled.answered());
        polled.landed(round, None);
        assert!(polled.answered());
        assert_eq!(polled.value(), &Vec::<String>::new());
    }

    /// "asks once more each time `renewed` moves to another value, and not
    /// for the same one": not for the number it holds, not for a first
    /// layout after none - that is the window before its connection -, and
    /// once for numbers that follow while an ask is out.
    #[test]
    fn a_new_layout_asks_once_and_the_same_number_does_not() {
        let mut polled = Polled::new(60.0, 0);
        let numbered = |now: f64, renewed: Option<u64>| Turn { renewed, ..at(now) };
        let round = polled.read(numbered(0.0, Some(1))).expect("asked");
        polled.landed(round, Some(1));
        assert!(polled.read(numbered(1.0, Some(2))).is_some());
        polled.landed(round, Some(2));
        assert_eq!(polled.read(numbered(2.0, Some(2))), None, "the same number");
        assert_eq!(polled.read(numbered(3.0, None)), None);
        assert_eq!(
            polled.read(numbered(4.0, Some(3))),
            None,
            "a first after none"
        );
        let asked = polled.read(numbered(5.0, Some(4))).expect("a new number");
        assert_eq!(polled.read(numbered(5.1, Some(5))), None, "one is out");
        assert_eq!(polled.read(numbered(5.2, Some(6))), None, "one is out");
        polled.landed(asked, Some(4));
        assert!(
            polled.read(numbered(5.3, Some(6))).is_some(),
            "once for both"
        );
        polled.landed(asked, Some(6));
        assert_eq!(polled.read(numbered(5.4, Some(6))), None);
    }
}
