// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The detailed report while it runs and until it is read (ADR-0187): the third
//! row of the report's card (`report.rs`).
//!
//! **Held by the frame's state, not the page** (`State::detailed`): the run
//! takes a minute, two with load, and the window waits a minute beyond that
//! (`detailed.rs` at the crate's root). Somebody who starts it and goes to
//! the processor's page to watch the load comes back to a card that still
//! knows the run, and to its text:
//!
//! - **while it runs** the card shows the ticks it runs with, the length it
//!   measures and how far it is ([`Detailed::running`]);
//! - **a text that arrived** waits in [`Detailed::result`] until it has
//!   been shown and let go; the card puts it in the report's dialog the
//!   moment the settings page is open. Where another page is open when it
//!   arrives, a receipt says so;
//! - **a failure** is said in a receipt wherever the window stands.
//!
//! The run is an errand to Windows (`Errand::Detailed`, `Control::detailed` in
//! `control.rs`): the service's binary run elevated in the real window, the
//! made-up one of `mock/detailed.rs` against the made-up service. Nothing is
//! saved here: the text goes to a file only through the dialog. The receipt of
//! a text that arrived while another page was open offers "Anzeigen", which
//! leads to the settings page, and stays until it is closed.

use serde_json::Value;

use crate::bridge::Failure;
use crate::requests::{Answer, Errand, Reply, Requests};
use crate::shell::toasts::{Does, ToastAction, ToastKind, Toasts};
use crate::words::Words;

/// The three ticks of the row, each off unless set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Ticks {
    /// Load on the processor and the memory; the run takes two minutes.
    pub(crate) load: bool,
    /// The SMU's table, and an unlisted ASUS notebook's fans.
    pub(crate) firmware: bool,
    /// The memory controller's registers the service does not read.
    pub(crate) registers: bool,
}

/// A run under way: what it was started with, when, and how long it
/// measures.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Running {
    pub(crate) ticks: Ticks,
    /// When the button was pressed, in egui's seconds - the prompt
    /// included.
    pub(crate) since: f64,
    /// What the run measures: 60 s, or 120 s with load.
    pub(crate) seconds: u32,
}

/// A text that arrived: the report and the name it saves under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Text {
    pub(crate) text: String,
    pub(crate) name: String,
}

/// What the run measures, as the window sets it (`PLAIN_SECONDS` and
/// `LOADED_SECONDS` in `detailed.rs`).
pub(crate) fn seconds_for(load: bool) -> u32 {
    if load { 120 } else { 60 }
}

/// The detailed report's run, one for the window.
#[derive(Debug, Default)]
pub(crate) struct Detailed {
    /// The run under way, or nothing.
    pub(crate) running: Option<Running>,
    /// A text that arrived and has not been let go yet.
    pub(crate) result: Option<Text>,
    /// Counts the runs, so that an answer to one forgotten changes nothing.
    run: u64,
}

impl Detailed {
    /// Starts the run with these ticks at `now`, unless one is under way or
    /// a text waits to be read.
    pub(crate) fn start(&mut self, ticks: Ticks, now: f64, requests: &mut Requests) {
        if self.running.is_some() || self.result.is_some() {
            return;
        }
        self.run += 1;
        self.running = Some(Running {
            ticks,
            since: now,
            seconds: seconds_for(ticks.load),
        });
        requests.run(
            Errand::Detailed {
                load: ticks.load,
                firmware: ticks.firmware,
                registers: ticks.registers,
            },
            Reply::Detailed(self.run),
        );
    }

    /// Takes the run's answer: the text kept and, where another page is
    /// open (`away`), said to wait; a failure said wherever the window
    /// stands.
    pub(crate) fn answered(
        &mut self,
        number: u64,
        answer: &Answer,
        away: bool,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        if number != self.run {
            return;
        }
        self.running = None;
        match answer {
            Ok(value) => {
                let read = |key: &str| value[key].as_str().map(str::to_owned);
                let (Some(text), Some(name)) = (read("text"), read("report")) else {
                    Self::failed(
                        &Failure::of(crate::bridge::FailureCode::ProtocolError),
                        toasts,
                        now,
                        words,
                    );
                    return;
                };
                self.result = Some(Text { text, name });
                // With the way there, so it stays until it is closed.
                if away {
                    toasts.offer(
                        ToastKind::Ok,
                        words.detailed_ready(),
                        Some(words.detailed_ready_hint()),
                        Some(ToastAction::new(
                            words.detailed_show(),
                            Does::Go(crate::shell::route::Page::Settings),
                        )),
                        now,
                    );
                }
            }
            Err(failure) => Self::failed(failure, toasts, now, words),
        }
    }

    /// Why the run did not come about, by the code and what came with it.
    fn failed(failure: &Failure, toasts: &mut Toasts, now: f64, words: &dyn Words) {
        let data = failure.data.as_ref();
        let exit_code = data.and_then(|data| data["exit_code"].as_i64());
        let no_file = data.is_some_and(|data| data["no_file"] == Value::Bool(true));
        toasts.show(
            ToastKind::Crit,
            words.detailed_failed(),
            Some(&words.detailed_problem(&failure.code.to_string(), exit_code, no_file)),
            now,
        );
    }

    /// Lets the text go once it has been read. Nothing of it is kept.
    pub(crate) fn dismiss(&mut self) {
        self.result = None;
    }

    /// How far the run is at `now`, while one goes on: the seconds since
    /// the press against the length it measures, and whether it ran past
    /// that length (`progress` of the card).
    pub(crate) fn progress(&self, now: f64) -> Option<(f64, u32, bool)> {
        self.running.map(|run| {
            let elapsed = (now - run.since).max(0.0);
            (elapsed, run.seconds, elapsed > f64::from(run.seconds))
        })
    }
}

#[cfg(test)]
mod tests {
    //! The detailed report's run.

    use serde_json::json;

    use super::*;
    use crate::bridge::FailureCode;
    use crate::words::Speech;

    #[test]
    fn it_asks_with_the_ticks_as_they_stand_once_while_it_runs() {
        let mut run = Detailed::default();
        let mut requests = Requests::default();
        run.start(Ticks::default(), 10.0, &mut requests);
        assert_eq!(
            requests.take_errands(),
            [(
                Errand::Detailed {
                    load: false,
                    firmware: false,
                    registers: false,
                },
                Reply::Detailed(1)
            )]
        );
        // A second press while it runs asks nothing.
        run.start(
            Ticks {
                load: true,
                ..Ticks::default()
            },
            11.0,
            &mut requests,
        );
        assert_eq!(requests.take_errands(), []);
        assert_eq!(run.progress(22.0), Some((12.0, 60, false)));
        let words = Speech::default();
        assert_eq!(words.detailed_progress(12.0, 60), "0:12 von etwa 1:00");
    }

    #[test]
    fn with_load_it_measures_two_minutes_and_says_so() {
        let mut run = Detailed::default();
        let mut requests = Requests::default();
        let ticks = Ticks {
            load: true,
            firmware: false,
            registers: true,
        };
        run.start(ticks, 0.0, &mut requests);
        assert_eq!(
            requests.take_errands()[0].0,
            Errand::Detailed {
                load: true,
                firmware: false,
                registers: true,
            }
        );
        let words = Speech::default();
        assert_eq!(
            words.detailed_expect(120),
            "Erst fragt Windows nach Administratorrechten, dann misst der Lauf etwa zwei Minuten."
        );
        assert_eq!(run.running.map(|running| running.ticks), Some(ticks));
    }

    /// "no longer claims to know how far it is once it runs past its
    /// length".
    #[test]
    fn past_its_length_it_no_longer_claims_to_know_how_far_it_is() {
        let run = Detailed {
            running: Some(Running {
                ticks: Ticks::default(),
                since: 0.0,
                seconds: 60,
            }),
            ..Detailed::default()
        };
        let (elapsed, seconds, over) = run.progress(75.0).expect("a run");
        assert!(over);
        assert_eq!(
            Speech::default().detailed_progress(elapsed, seconds),
            "1:15 – länger als erwartet. HardwareCockpit wartet noch bis zu einer Minute."
        );
    }

    /// "outlasts the page: announced elsewhere, and shown on coming back".
    #[test]
    fn a_text_that_arrives_elsewhere_is_announced_and_waits_to_be_read() {
        let words = Speech::default();
        let mut run = Detailed::default();
        let mut requests = Requests::default();
        let mut toasts = Toasts::default();
        run.start(Ticks::default(), 0.0, &mut requests);
        run.answered(
            1,
            &Ok(json!({ "text": "Report:       d3t41l3d", "report": "detailed-d3t41l3d" })),
            true,
            &mut toasts,
            1.0,
            &*words,
        );
        assert!(run.running.is_none());
        assert_eq!(
            run.result,
            Some(Text {
                text: "Report:       d3t41l3d".to_owned(),
                name: "detailed-d3t41l3d".to_owned(),
            })
        );
        let said: Vec<_> = toasts.receipts().cloned().collect();
        assert_eq!(said[0].title, words.detailed_ready());
        // With the way to the settings page, so it stays until closed.
        let action = said[0].action.clone().expect("the way there");
        assert_eq!(action.label, words.detailed_show());
        assert_eq!(action.does, Does::Go(crate::shell::route::Page::Settings));
        assert_eq!(toasts.follow(60.0), None);
        // A new run waits until the text is let go.
        run.start(Ticks::default(), 2.0, &mut requests);
        let _ = requests.take_errands();
        assert!(run.running.is_none());
        run.dismiss();
        run.start(Ticks::default(), 3.0, &mut requests);
        assert!(run.running.is_some());
    }

    /// "words %s (%j), and shows no dialog".
    #[test]
    fn each_failure_is_worded_and_shows_no_text() {
        let words = Speech::default();
        for (failure, said) in [
            (
                Failure::of(FailureCode::Declined),
                "Die Frage nach Administratorrechten wurde abgelehnt – es lief nichts.",
            ),
            (
                Failure::of(FailureCode::Missing),
                "Neben dem Fenster fehlt das Programm des Dienstes, das den Lauf macht. Eine Neuinstallation von HardwareCockpit legt es wieder dorthin.",
            ),
            (
                Failure::with(FailureCode::Failed, json!({ "exit_code": 1 })),
                "Der Lauf endete mit dem Code 1 und ohne Bericht.",
            ),
            (
                Failure::with(
                    FailureCode::Failed,
                    json!({ "exit_code": 0, "no_file": true }),
                ),
                "Der Lauf endete, schrieb aber keinen Bericht: Das Programm des Dienstes ist älter als der ausführliche Bericht. Eine aktuelle Installation bringt ihn mit.",
            ),
            (
                Failure::of(FailureCode::Failed),
                "Windows hat das Programm des Dienstes nicht gestartet.",
            ),
            (
                Failure::of(FailureCode::Timeout),
                "Der Lauf wurde nicht rechtzeitig fertig. Er läuft weiter und legt seinen Bericht im Temp-Ordner deines Kontos ab, unter HardwareCockpit.",
            ),
            (
                Failure::of(FailureCode::Busy),
                "Ein ausführlicher Bericht läuft schon. HardwareCockpit macht nur einen auf einmal.",
            ),
        ] {
            let mut run = Detailed::default();
            let mut requests = Requests::default();
            let mut toasts = Toasts::default();
            run.start(Ticks::default(), 0.0, &mut requests);
            run.answered(1, &Err(failure), false, &mut toasts, 1.0, &*words);
            let shown: Vec<_> = toasts.failures().cloned().collect();
            assert_eq!(shown[0].title, words.detailed_failed());
            assert_eq!(shown[0].hint.as_deref(), Some(said));
            assert!(run.result.is_none() && run.running.is_none());
        }
    }
}
