// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Asking the service for its lines: the one ask, the level, and "Folgen".
//!
//! The log is drawn in two sizes since ADR-0126, as the page and as the
//! strip at the foot of the window, and ADR-0094 refused two places for one
//! buffer unless they are one list drawn twice. This is the one
//! implementation of what the list is made of: which ask goes out and when,
//! which answer counts, whose failure an empty answer is, and the one clock
//! in the window that asks of its own accord.
//!
//! # Asks, not calls
//!
//! The frame does not wait for the pipe. An ask is written down here
//! ([`Feed::take_asks`]), the event loop puts it to the service on a thread
//! of its own and hands the answer back with the ask's number
//! ([`Feed::landed`]).
//!
//! # Why "Folgen" is a switch, and where its clock lives
//!
//! Everywhere else the service speaks first and nothing runs while nobody is
//! looking (ADR-0034; NF-004). The clock exists only while the switch is
//! on *and* this feed exists ([`Feed::follow`] drops it when the switch goes
//! off), and the feed exists only while whatever draws it is drawn: the
//! strip holds one while it is open and drops it when it closes
//! (`shell/strip.rs`), the log page one while it is on screen
//! (`pages/logs.rs`, `Logs::hold`), which is the whole of the assurance of
//! ADR-0126 and of ADR-0094, decision 3. While the
//! window is minimised even a switch that is on asks nothing: a turn that
//! falls due then is owed, and paid once when the window is shown again.

use hwcockpit_ipc::LogEntry;

use super::Level;
use crate::words::Words;

/// How many lines one ask is for: as many as the service will part with
/// (`LINES`).
pub(crate) const LINES: u32 = 500;

/// How long between two asks while the switch is on, in seconds
/// (`FOLLOW_MS`, ADR-0094, decision 3).
pub(crate) const FOLLOW_S: f64 = 2.0;

/// Who holds a feed: the strip at the foot of the window, or the log page.
/// Each numbers its own feeds, so an answer goes back to the one that asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Holder {
    Strip,
    Page,
}

/// One ask of `log.tail`, to be put to the service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ask {
    /// Who holds the feed that asked.
    pub(crate) holder: Holder,
    /// The feed that asked, so that an answer for a feed that has gone -
    /// the strip closed meanwhile, the page left - lands nowhere.
    pub(crate) feed: u64,
    /// The ask's number within that feed: the latest ask wins.
    pub(crate) number: u64,
    /// This level and everything worse.
    pub(crate) level: Level,
}

/// Why there is no list to draw (`unlisted`): five different absences, and
/// the difference is what a list alone cannot make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unlisted {
    /// Nothing heard yet.
    Loading,
    /// Nobody there to ask.
    Offline,
    /// Somebody there who has not been asked since they came back - which
    /// names the button rather than blaming a service just returned.
    Back,
    /// The service answering with nothing.
    Failed,
    /// Nothing said at this level.
    Empty,
}

impl Unlisted {
    /// The sentence the strip and the page say for it.
    pub(crate) fn said(self, words: &dyn Words) -> String {
        match self {
            Self::Loading => words.loading().to_owned(),
            Self::Offline => words.log_offline().to_owned(),
            Self::Back => words.log_back(words.log_reload()),
            Self::Failed => words.log_failed().to_owned(),
            Self::Empty => words.log_empty().to_owned(),
        }
    }
}

/// The clock of "Folgen" (with `first:
/// "turn"`): its first turn one interval after it was started, its phase
/// kept from then on.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pace {
    /// When the next turn falls due, in the frame's seconds.
    next: f64,
    /// A turn fell due while the window was hidden.
    owed: bool,
}

/// The lines of one list, and everything about fetching them (`LogFeed`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Feed {
    /// Who holds it, for its asks.
    holder: Holder,
    /// Which feed this is, for its asks.
    id: u64,
    /// The lowest level the service is asked for: the list's own, and
    /// nothing to do with the service's setting.
    least: Level,
    /// The last answer, as it arrived: oldest first.
    entries: Vec<LogEntry>,
    /// Whether that ask came back with nothing at all.
    failed: bool,
    /// Whether that failed ask came back while there was no connection,
    /// which decides whose failure it is.
    lost: bool,
    /// False until the first answer has arrived, whatever it said.
    ready: bool,
    /// The level an ask is in flight for, while one is. An ask for the level
    /// on its way is dropped - the answer coming is the one it asked for -
    /// and an ask for another level never is.
    asking_for: Option<Level>,
    /// How many asks have gone out: an answer is taken only if no ask went
    /// out after it.
    asks: u64,
    /// Asks written down and not yet put to the service.
    wanted: Vec<Ask>,
    /// How many answers were taken, which tells a list drawn from the lines
    /// whether they are still the ones it drew.
    taken: u64,
    /// The clock, while the switch is on.
    pace: Option<Pace>,
}

impl Feed {
    /// A feed for whatever is drawn now, which asks once at once: "whatever
    /// draws this opens" is one of the two moments the service is asked.
    pub(crate) fn new(holder: Holder, id: u64) -> Self {
        let mut feed = Self {
            holder,
            id,
            least: Level::default(),
            entries: Vec::new(),
            failed: false,
            lost: false,
            ready: false,
            asking_for: None,
            asks: 0,
            wanted: Vec::new(),
            taken: 0,
            pace: None,
        };
        feed.load(feed.least);
        feed
    }

    /// Which feed this is.
    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    /// The level asked for.
    pub(crate) fn least(&self) -> Level {
        self.least
    }

    /// The last answer, oldest first.
    pub(crate) fn entries(&self) -> &[LogEntry] {
        &self.entries
    }

    /// How many answers were taken so far.
    pub(crate) fn taken(&self) -> u64 {
        self.taken
    }

    /// Whether an answer has arrived, whatever it said (`ready`).
    pub(crate) fn ready(&self) -> bool {
        self.ready
    }

    /// Whether the last answer came back with nothing at all (`failed`).
    pub(crate) fn failed(&self) -> bool {
        self.failed
    }

    /// Asks for another level: the other moment the service is asked. The
    /// level chosen again asks nothing (a second press on the chosen button
    /// is dropped).
    pub(crate) fn choose(&mut self, level: Level) {
        if level != self.least {
            self.least = level;
            self.load(level);
        }
    }

    /// Asks again for the level in force: what "Neu laden" does.
    pub(crate) fn reload(&mut self) {
        self.load(self.least);
    }

    /// One ask of `log.tail` (`load`): this level and everything worse,
    /// five hundred.
    fn load(&mut self, at: Level) {
        if self.asking_for == Some(at) {
            return;
        }
        self.asking_for = Some(at);
        self.asks += 1;
        self.wanted.push(Ask {
            holder: self.holder,
            feed: self.id,
            number: self.asks,
            level: at,
        });
    }

    /// The asks written down since the last time this was asked.
    pub(crate) fn take_asks(&mut self) -> Vec<Ask> {
        std::mem::take(&mut self.wanted)
    }

    /// The answer to an ask: the lines, or nothing where the ask failed,
    /// with whether there is a connection now. Taken only where no ask went
    /// out after it, so a late answer cannot land on a newer one. Says
    /// whether lines were taken - what the page looks for a line in that
    /// the strip handed over (`landed` of `FeedOptions`).
    pub(crate) fn landed(
        &mut self,
        number: u64,
        answer: Option<Vec<LogEntry>>,
        connected: bool,
    ) -> bool {
        if number != self.asks {
            return false;
        }
        let lines = answer.is_some();
        if let Some(entries) = answer {
            self.entries = entries;
            self.failed = false;
            self.lost = false;
        } else {
            self.entries.clear();
            self.failed = true;
            self.lost = !connected;
        }
        self.asking_for = None;
        self.ready = true;
        self.taken += 1;
        lines
    }

    /// What stands where the list would be, while there is no list to draw;
    /// nothing where there are lines (`unlisted`). One derivation for the
    /// page and the strip, so that the two cannot say different things about
    /// one state of the service.
    pub(crate) fn unlisted(&self, connected: bool) -> Option<Unlisted> {
        if !self.ready {
            return Some(Unlisted::Loading);
        }
        if self.failed {
            if !connected {
                return Some(Unlisted::Offline);
            }
            return Some(if self.lost {
                Unlisted::Back
            } else {
                Unlisted::Failed
            });
        }
        self.entries.is_empty().then_some(Unlisted::Empty)
    }

    /// The clock of "Folgen", once a frame, at `now` in the frame's seconds:
    /// started a turn ahead where the switch has just gone on, gone where it
    /// is off. Says how long until the next turn, for the frame to wake by,
    /// while the clock runs.
    ///
    /// A turn while the window is `hidden` is owed and paid once it is
    /// shown; a turn while an ask is in flight is skipped - a slow service is
    /// not helped by being asked twice. The clock reads the level when it
    /// turns, so following never pins the list to the level it was switched
    /// on at.
    pub(crate) fn follow(&mut self, following: bool, now: f64, hidden: bool) -> Option<f64> {
        if !following {
            self.pace = None;
            return None;
        }
        let mut pace = self.pace.unwrap_or(Pace {
            next: now + FOLLOW_S,
            owed: false,
        });
        let busy = self.asking_for.is_some();
        if now >= pace.next {
            // However many turns went by: the phase is kept, and one is
            // taken.
            while now >= pace.next {
                pace.next += FOLLOW_S;
            }
            if hidden {
                pace.owed = true;
            } else if !busy {
                pace.owed = false;
                self.load(self.least);
            }
        } else if pace.owed && !hidden && !busy {
            pace.owed = false;
            self.load(self.least);
        }
        self.pace = Some(pace);
        Some(pace.next - now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::Speech;

    fn entry(message: &str) -> LogEntry {
        LogEntry {
            at: 1,
            level: "info".to_owned(),
            target: "hwcockpitd".to_owned(),
            message: message.to_owned(),
            code: None,
            fields: String::new(),
        }
    }

    /// Answers every ask that is waiting with these lines.
    fn answer(feed: &mut Feed, lines: &[&str]) -> Vec<Ask> {
        let asks = feed.take_asks();
        for ask in &asks {
            feed.landed(
                ask.number,
                Some(lines.iter().map(|line| entry(line)).collect()),
                true,
            );
        }
        asks
    }

    #[test]
    fn it_asks_once_when_it_is_made_for_its_own_level() {
        let mut feed = Feed::new(Holder::Strip, 7);
        let asks = feed.take_asks();
        assert_eq!(
            asks,
            vec![Ask {
                holder: Holder::Strip,
                feed: 7,
                number: 1,
                level: Level::Info
            }]
        );
        assert_eq!(feed.take_asks(), Vec::new());
    }

    #[test]
    fn it_asks_nothing_of_its_own_accord_while_the_switch_is_off() {
        let mut feed = Feed::new(Holder::Strip, 1);
        answer(&mut feed, &["a"]);
        for second in 0..10 {
            assert_eq!(feed.follow(false, f64::from(second), false), None);
        }
        assert_eq!(feed.take_asks(), Vec::new());
    }

    #[test]
    fn it_asks_again_on_the_button_and_at_another_level() {
        let mut feed = Feed::new(Holder::Strip, 1);
        answer(&mut feed, &["a"]);
        feed.reload();
        assert_eq!(answer(&mut feed, &["a", "b"]).len(), 1);
        assert_eq!(feed.entries().len(), 2);
        feed.choose(Level::Debug);
        let asks = feed.take_asks();
        assert_eq!(asks.len(), 1);
        assert_eq!(asks[0].level, Level::Debug);
        // The level chosen again asks nothing.
        feed.choose(Level::Debug);
        assert_eq!(feed.take_asks(), Vec::new());
    }

    /// An ask for the level on its way is dropped; one for another level
    /// goes out, and the answer to the older ask does not land on it.
    #[test]
    fn the_latest_ask_wins() {
        let mut feed = Feed::new(Holder::Strip, 1);
        let first = feed.take_asks()[0];
        feed.reload();
        assert_eq!(feed.take_asks(), Vec::new(), "the same level is on its way");
        feed.choose(Level::Warn);
        let second = feed.take_asks()[0];
        feed.landed(second.number, Some(vec![entry("warned")]), true);
        feed.landed(first.number, Some(vec![entry("late")]), true);
        assert_eq!(feed.entries()[0].message, "warned");
    }

    #[test]
    fn following_asks_every_two_seconds_from_the_switch_on() {
        let mut feed = Feed::new(Holder::Strip, 1);
        answer(&mut feed, &["a"]);
        // The first turn one interval after the switch, not at once: the
        // lines in hand are the ones just asked for.
        assert_eq!(feed.follow(true, 10.0, false), Some(2.0));
        assert_eq!(feed.take_asks(), Vec::new());
        assert_eq!(feed.follow(true, 11.9, false).map(|s| s > 0.0), Some(true));
        assert_eq!(feed.take_asks(), Vec::new());
        feed.follow(true, 12.0, false);
        assert_eq!(answer(&mut feed, &["a", "b"]).len(), 1);
        feed.follow(true, 14.1, false);
        assert_eq!(answer(&mut feed, &["a", "b", "c"]).len(), 1);
        // Off, and the clock is gone: nothing more.
        assert_eq!(feed.follow(false, 16.0, false), None);
        assert_eq!(feed.take_asks(), Vec::new());
        // On again: a turn ahead from now, not from the old phase.
        assert_eq!(feed.follow(true, 17.0, false), Some(2.0));
        assert_eq!(feed.take_asks(), Vec::new());
    }

    /// "owes nothing for a first turn that has not fallen due, where it waits
    /// for it": switched on while minimised and shown before the first turn,
    /// nothing was missed; the turn asks when it falls due.
    #[test]
    fn shown_before_the_first_turn_it_owes_nothing() {
        let mut feed = Feed::new(Holder::Strip, 1);
        answer(&mut feed, &["a"]);
        feed.follow(true, 0.0, true);
        feed.follow(true, 1.0, false);
        assert_eq!(feed.take_asks(), Vec::new());
        feed.follow(true, 2.0, false);
        assert_eq!(answer(&mut feed, &["a", "b"]).len(), 1);
    }

    #[test]
    fn a_turn_while_an_ask_is_in_flight_is_skipped() {
        let mut feed = Feed::new(Holder::Strip, 1);
        // The first ask is still on its way.
        feed.take_asks();
        feed.follow(true, 0.0, false);
        feed.follow(true, 2.0, false);
        assert_eq!(feed.take_asks(), Vec::new());
    }

    #[test]
    fn hidden_it_asks_nothing_and_once_when_it_is_shown_again() {
        let mut feed = Feed::new(Holder::Strip, 1);
        answer(&mut feed, &["a"]);
        feed.follow(true, 0.0, false);
        for second in [2.0, 4.0, 6.0, 8.0] {
            feed.follow(true, second, true);
        }
        assert_eq!(feed.take_asks(), Vec::new());
        // Shown between two turns: the one owed ask, however many were
        // missed.
        feed.follow(true, 9.0, false);
        assert_eq!(answer(&mut feed, &["a"]).len(), 1);
        feed.follow(true, 9.5, false);
        assert_eq!(feed.take_asks(), Vec::new());
    }

    #[test]
    fn what_stands_in_place_of_the_list() {
        let words = Speech::default();
        let mut feed = Feed::new(Holder::Strip, 1);
        assert_eq!(feed.unlisted(true), Some(Unlisted::Loading));
        let ask = feed.take_asks()[0];
        // Failed while the connection was gone, and still gone.
        feed.landed(ask.number, None, false);
        assert_eq!(feed.unlisted(false), Some(Unlisted::Offline));
        // The connection is back, and nobody asked since: the button is
        // named, and nothing is asked by itself.
        assert_eq!(feed.unlisted(true), Some(Unlisted::Back));
        assert_eq!(feed.take_asks(), Vec::new());
        assert!(Unlisted::Back.said(&*words).contains(words.log_reload()));
        // Failed with a connection standing.
        feed.reload();
        let ask = feed.take_asks()[0];
        feed.landed(ask.number, None, true);
        assert_eq!(feed.unlisted(true), Some(Unlisted::Failed));
        // Answered with nothing at this level.
        feed.reload();
        answer(&mut feed, &[]);
        assert_eq!(feed.unlisted(true), Some(Unlisted::Empty));
        // And lines.
        feed.reload();
        answer(&mut feed, &["a"]);
        assert_eq!(feed.unlisted(true), None);
    }
}
