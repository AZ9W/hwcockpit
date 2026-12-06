// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The log page: which ask goes out when it opens, what the switch does, that
//! the clock the switch starts ends when the page is left (ADR-0094, decision
//! 3, which asks for that to be checked rather than believed), and the line
//! the strip hands over.

use super::*;

/// A declined prompt is somebody's answer and a warning; anything else is
/// a failure.
#[test]
fn a_refusal_says_which_it_was() {
    let speech = Speech::default();
    let mut logs = Logs::default();
    let mut toasts = Toasts::default();
    let declined = crate::bridge::Failure {
        code: FailureCode::Declined,
        data: None,
    };
    logs.storing = Some(LogLevel::Debug);
    logs.answered(LogLevel::Debug, &Err(declined), &mut toasts, 1.0, &*speech);
    assert_eq!(logs.storing, None);
    let failed = crate::bridge::Failure {
        code: FailureCode::ElevatedFailed,
        data: None,
    };
    logs.answered(LogLevel::Debug, &Err(failed), &mut toasts, 1.0, &*speech);
    let kinds: Vec<ToastKind> = toasts
        .receipts()
        .chain(toasts.failures())
        .map(|toast| toast.kind)
        .collect();
    assert!(kinds.contains(&ToastKind::Warn), "{kinds:?}");
    assert!(kinds.contains(&ToastKind::Crit), "{kinds:?}");
}

/// One line of the buffer, said at `at` milliseconds.
fn a_line(at: u64) -> LogEntry {
    LogEntry {
        at,
        level: "info".to_owned(),
        target: "hwcockpitd::loop".to_owned(),
        message: format!("cycle {at}"),
        code: None,
        fields: String::new(),
    }
}

/// The lines `from` to `to` of a full buffer, oldest first.
fn lines(from: u64, to: u64) -> Vec<LogEntry> {
    (from..to).map(a_line).collect()
}

/// With the buffer full, every answer moves
/// the lines along; the line picked stays the line picked, wherever it now
/// stands, and a line that has left the buffer is picked no more.
#[test]
fn the_line_picked_is_found_again_in_every_answer() {
    let mut logs = Logs::default();
    logs.hold(true, &mut None);
    let full = u64::from(crate::logs::feed::LINES);
    for ask in logs.take_asks() {
        logs.landed(ask, Some(lines(0, full)), true);
    }
    logs.picked = Some(300);
    let picked = a_line(300);
    assert_eq!(
        logs.feed.as_ref().map(|feed| &feed.entries()[300]),
        Some(&picked)
    );

    // Three lines more: the buffer drops its three oldest.
    if let Some(feed) = logs.feed.as_mut() {
        feed.reload();
    }
    for ask in logs.take_asks() {
        logs.landed(ask, Some(lines(3, full + 3)), true);
    }
    let at = logs.picked.unwrap_or_else(|| panic!("still picked"));
    assert_eq!(at, 297);
    assert_eq!(
        logs.feed.as_ref().map(|feed| &feed.entries()[at]),
        Some(&picked)
    );

    // Once it has left the buffer, nothing is picked rather than another.
    if let Some(feed) = logs.feed.as_mut() {
        feed.reload();
    }
    for ask in logs.take_asks() {
        logs.landed(ask, Some(lines(400, full + 400)), true);
    }
    assert_eq!(logs.picked, None);

    // And an answer that failed leaves nothing to point at.
    logs.picked = Some(10);
    if let Some(feed) = logs.feed.as_mut() {
        feed.reload();
    }
    for ask in logs.take_asks() {
        logs.landed(ask, None, true);
    }
    assert_eq!(logs.picked, None);
}

/// The rows listed are sifted once for an
/// answer and a search and shared with every frame after it, not copied
/// for each; a search typed sifts them anew.
#[test]
fn the_rows_listed_are_shared_with_the_frames_not_copied() {
    let speech = Speech::default();
    let mut logs = Logs::default();
    logs.hold(true, &mut None);
    for ask in logs.take_asks() {
        logs.landed(
            ask,
            Some(lines(0, u64::from(crate::logs::feed::LINES))),
            true,
        );
    }
    let first = logs.sifted(speech);
    assert_eq!(first.rows.len(), 500);
    let again = logs.sifted(speech);
    assert!(Arc::ptr_eq(&first, &again), "the same rows, not a copy");
    logs.needle = "cycle 49".to_owned();
    let searched = logs.sifted(speech);
    assert!(!Arc::ptr_eq(&first, &searched));
    assert_eq!(searched.rows.len(), 11, "49 and 490 to 499");
}

/// Never a dead switch: the row where this window may change the level,
/// none of it marked while the stored level is unknown; the word alone
/// where it may not, and nothing while that is unknown too.
#[test]
fn the_recording_level_is_a_choice_a_word_or_nothing() {
    assert_eq!(recording(None, true), Recording::Choice(None));
    assert_eq!(
        recording(Some(LogLevel::Warn), true),
        Recording::Choice(Some(LogLevel::Warn))
    );
    assert_eq!(
        recording(Some(LogLevel::Warn), false),
        Recording::Word(LogLevel::Warn)
    );
    assert_eq!(recording(None, false), Recording::Nothing);
}

/// The two rows of a narrow card share its height as measured on
/// 2026-10-31 at 1240 by 760.
#[test]
fn the_list_and_the_line_share_a_narrow_card_as_the_grid_does() {
    // Nothing picked: the list wants its eleven rows, the column its
    // sentence; the rest shared equally.
    let (list, side) = shared(471.53 - 12.0, 266.0, 17.39);
    assert!((list - 354.06).abs() < 0.02, "{list}");
    assert!((side - 105.47).abs() < 0.02, "{side}");
    // A line picked that wants more than half: half each.
    let (list, side) = shared(471.53 - 12.0, 266.0, 230.81);
    assert!((list - 229.77).abs() < 0.02 && (side - 229.77).abs() < 0.02);
    // One row found by the search: the list at its floor of 200.
    let (list, side) = shared(471.53 - 12.0, 200.0, 17.39);
    assert!((list - 321.06).abs() < 0.02, "{list}");
    assert!((side - 138.47).abs() < 0.02, "{side}");
}

/// The bar wraps as measured: at a card of 977 px the
/// switch and the two buttons go to a second row, at 1177 they stand in
/// one with the search narrower.
#[test]
fn the_bar_wraps_where_its_items_do_not_fit() {
    let items = [
        Item {
            width: 260.81,
            height: 25.39,
            grows: false,
            pushed: false,
        },
        Item {
            width: SEARCH_BASIS,
            height: 30.30,
            grows: true,
            pushed: false,
        },
        Item {
            width: 16.09,
            height: 16.09,
            grows: false,
            pushed: false,
        },
        Item {
            width: 182.16,
            height: 24.0,
            grows: false,
            pushed: false,
        },
        Item {
            width: 298.03,
            height: 24.0,
            grows: false,
            pushed: true,
        },
    ];
    let (boxes, bottom) = flow(&items, 247.0, 947.0, 129.78);
    assert!((boxes[1].min.x - 519.81).abs() < 0.01);
    assert!((boxes[1].width() - 451.91).abs() < 0.05, "{:?}", boxes[1]);
    assert!((boxes[0].min.y - 132.23).abs() < 0.01);
    assert!((boxes[4].min.x - 895.97).abs() < 0.01, "{:?}", boxes[4]);
    assert!((boxes[4].min.y - 168.08).abs() < 0.01);
    assert!((bottom - 192.08).abs() < 0.01);
    let (boxes, bottom) = flow(&items, 247.0, 1147.0, 129.78);
    assert!((boxes[1].width() - 341.88).abs() < 0.05, "{:?}", boxes[1]);
    assert!((boxes[4].min.x - 1095.97).abs() < 0.01);
    assert!((bottom - 160.08).abs() < 0.01);
}

#[cfg(feature = "mock")]
mod pressed {
    //! The page in the tests' window against the made-up service
    //! (`testing.rs`), at 1240 by 760, its lines answered by the cases.

    use egui::{Event, Pos2, pos2};

    use super::*;
    use crate::logs::feed::Unlisted;
    use crate::shell::route::Page;
    use crate::testing::{Opening, Window};
    use hwcockpit_ipc::LogEntry;

    /// How long the page waits between two asks.
    const FOLLOW: f64 = 2.0;

    /// A line of the service.
    fn a_line(at: u64, level: &str, message: &str) -> LogEntry {
        LogEntry {
            at,
            level: level.to_owned(),
            target: "hwcockpitd".to_owned(),
            message: message.to_owned(),
            code: None,
            fields: String::new(),
        }
    }

    /// The window on the log page, with what the cases ask of it.
    struct Harness {
        window: Window,
    }

    impl std::ops::Deref for Harness {
        type Target = Window;

        fn deref(&self) -> &Window {
            &self.window
        }
    }

    impl std::ops::DerefMut for Harness {
        fn deref_mut(&mut self) -> &mut Window {
            &mut self.window
        }
    }

    impl Harness {
        fn new() -> Self {
            Self {
                window: Opening::default().page("system/logs").open(),
            }
        }

        /// One frame more.
        fn frame(&mut self) {
            self.window.run(1);
        }

        /// The clock put on to `until`, a frame every tenth of a second,
        /// the window minimised meanwhile where `hidden`.
        fn run_to(&mut self, until: f64, hidden: bool) {
            self.window.minimise(hidden);
            while self.window.time() + 0.05 < until {
                let next = self.window.time() + 0.1;
                self.window.leap_to(next);
            }
            self.window.minimise(false);
        }

        /// The asks of the page, taken.
        fn asks(&mut self) -> Vec<Ask> {
            self.window.state.take_line_asks()
        }

        /// Every ask waiting answered with these lines; says how many there
        /// were.
        fn answer(&mut self, lines: &[LogEntry]) -> usize {
            let asks = self.asks();
            let connected = self.window.model.connected;
            for ask in &asks {
                self.window
                    .state
                    .lines_landed(*ask, Some(lines.to_vec()), connected);
            }
            asks.len()
        }

        /// A press of the main button at a point, and the pointer gone.
        fn press(&mut self, at: Pos2) {
            self.window.press_at(at);
            self.window.frame(vec![Event::PointerGone]);
        }

        fn logs(&mut self) -> &mut Logs {
            &mut self.window.state.logs
        }

        fn feed(&self) -> &Feed {
            self.window
                .state
                .logs
                .feed
                .as_ref()
                .expect("a feed while the page stands")
        }
    }

    /// The keyboard's focus stays on the line
    /// it is on when an answer of a full buffer moves the lines along, and
    /// does not pass to the line that now stands in its place.
    #[test]
    fn the_focus_stays_on_its_line_when_a_full_buffer_moves_along() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;

        let mut page = Harness::new();
        let full = u64::from(crate::logs::feed::LINES);
        let lines = |from: u64| -> Vec<LogEntry> {
            (from..from + full)
                .map(|at| a_line(at * 1000, "info", &format!("Zyklus {at}")))
                .collect()
        };
        page.answer(&lines(0));
        page.frame();
        let line = page
            .find_all(Role::Button)
            .into_iter()
            .map(|button| button.name)
            .find(|name| name.ends_with("Zyklus 499"))
            .unwrap_or_else(|| panic!("the newest line in {:#?}", page.spoken()));
        page.window
            .get_by_role_and_label(Role::Button, &line)
            .focus();
        page.window.step();
        let focused = |page: &Harness| page.focused().map(|widget| widget.name);
        assert_eq!(focused(&page), Some(line.clone()));

        // Three lines more: the buffer drops its three oldest.
        if let Some(feed) = page.logs().feed.as_mut() {
            feed.reload();
        }
        assert_eq!(page.answer(&lines(3)), 1);
        page.frame();
        page.frame();
        assert_eq!(focused(&page), Some(line));
    }

    #[test]
    fn it_asks_once_as_it_opens_for_its_own_level_and_not_the_setting_s() {
        let mut window = Harness::new();
        window.frame();
        let asks = window.asks();
        assert_eq!(asks.len(), 1);
        assert_eq!(asks[0].holder, Holder::Page);
        // `info` is the page's own floor, below a stored `warn`: somebody who
        // opened the log wants to see what the service has been doing.
        assert_eq!(asks[0].level, Level::Info);
        assert_eq!(crate::logs::feed::LINES, 500);
    }

    #[test]
    fn it_asks_nothing_further_of_its_own_accord_while_the_switch_is_off() {
        let mut window = Harness::new();
        window.frame();
        window.answer(&[a_line(1, "info", "pipe accepted")]);
        window.run_to(20.0 * FOLLOW, false);
        assert_eq!(window.asks(), Vec::new());
    }

    #[test]
    fn it_asks_again_every_two_seconds_once_the_switch_is_on_and_not_once_it_is_off() {
        let mut window = Harness::new();
        window.frame();
        window.answer(&[a_line(1, "info", "pipe accepted")]);
        window.logs().following = true;
        // The first turn an interval after the first frame that saw the switch.
        window.run_to(window.time() + FOLLOW + 0.2, false);
        assert_eq!(window.answer(&[]), 1);
        window.run_to(window.time() + FOLLOW, false);
        assert_eq!(window.answer(&[]), 1);
        // Off again: nothing more.
        window.logs().following = false;
        window.run_to(window.time() + 10.0 * FOLLOW, false);
        assert_eq!(window.asks(), Vec::new());
    }

    /// What the window does when somebody goes to another page: nothing
    /// switches the switch off first - that is the point.
    #[test]
    fn it_stops_asking_when_the_page_is_left() {
        let mut window = Harness::new();
        window.frame();
        window.answer(&[a_line(1, "info", "pipe accepted")]);
        window.logs().following = true;
        window.run_to(window.time() + FOLLOW + 0.2, false);
        assert_eq!(window.answer(&[]), 1);
        window.state.go(Page::Overview);
        window.frame();
        assert!(window.state.logs.feed.is_none(), "the clock went with it");
        window.run_to(window.time() + 10.0 * FOLLOW, false);
        assert_eq!(window.asks(), Vec::new());
        // Back on the page, "Folgen" is off as it comes, and one ask goes out.
        window.state.go(Page::Logs);
        window.frame();
        assert!(!window.state.logs.following);
        assert_eq!(window.answer(&[]), 1);
    }

    #[test]
    fn it_asks_nothing_while_the_window_is_hidden_and_once_when_it_is_shown_again() {
        let mut window = Harness::new();
        window.frame();
        window.answer(&[a_line(1, "info", "pipe accepted")]);
        window.logs().following = true;
        window.frame();
        window.run_to(window.time() + 10.0 * FOLLOW, true);
        assert_eq!(window.asks(), Vec::new());
        // One ask for all ten, and the switch goes on ticking from there.
        window.frame();
        assert_eq!(window.answer(&[]), 1);
        window.run_to(window.time() + FOLLOW, false);
        assert_eq!(window.answer(&[]), 1);
    }

    #[test]
    fn it_asks_nothing_on_the_way_back_where_no_turn_fell_due_or_the_switch_is_off() {
        let mut window = Harness::new();
        window.frame();
        window.answer(&[a_line(1, "info", "pipe accepted")]);
        window.logs().following = true;
        window.frame();
        // A glance at another window between two turns.
        window.run_to(window.time() + FOLLOW / 2.0, true);
        window.frame();
        assert_eq!(window.asks(), Vec::new());
        // Coming back is not a reason to ask; the switch is.
        window.logs().following = false;
        window.run_to(window.time() + 10.0 * FOLLOW, true);
        window.frame();
        assert_eq!(window.asks(), Vec::new());
    }

    /// No lines because there are none on this level, and no lines because
    /// nobody answered, are two sentences, and neither is the other.
    #[test]
    fn what_stands_where_the_list_would_be() {
        let mut window = Harness::new();
        window.frame();
        let ask = window.asks()[0];
        // Refused with a connection standing: the service's own failure.
        window.state.lines_landed(ask, None, true);
        assert_eq!(window.feed().unlisted(true), Some(Unlisted::Failed));
        // Refused without one: nobody could have answered.
        if let Some(feed) = window.logs().feed.as_mut() {
            feed.reload();
        }
        let ask = window.asks()[0];
        window.state.lines_landed(ask, None, false);
        assert_eq!(window.feed().unlisted(false), Some(Unlisted::Offline));
        // The connection back: the button is named, and nothing asked by itself.
        assert_eq!(window.feed().unlisted(true), Some(Unlisted::Back));
        window.frame();
        assert_eq!(window.asks(), Vec::new());
        // An answer with nothing in it.
        if let Some(feed) = window.logs().feed.as_mut() {
            feed.reload();
        }
        window.answer(&[]);
        assert_eq!(window.feed().unlisted(true), Some(Unlisted::Empty));
        // No badge of a count but after an answer with lines in it.
        assert!(window.feed().ready() && !window.feed().failed());
    }

    #[test]
    fn the_search_narrows_the_lines_in_hand_without_asking_again() {
        let mut window = Harness::new();
        window.frame();
        window.answer(&[
            a_line(1, "info", "pipe accepted"),
            a_line(2, "info", "fan curve applied"),
        ]);
        window.frame();
        window.logs().searched("curve");
        window.frame();
        let speech = window.state.speech;
        let sifted = window.logs().sifted(speech);
        assert_eq!(sifted.rows.len(), 1);
        assert_eq!(sifted.rows[0].message, "fan curve applied");
        assert_eq!(sifted.held, 2);
        assert_eq!(window.asks(), Vec::new());
        // Nothing matched is not an empty level.
        window.logs().searched("nichts davon");
        let sifted = window.logs().sifted(speech);
        assert_eq!(sifted.rows, Vec::new());
        assert_eq!(window.feed().unlisted(true), None);
    }

    #[test]
    fn reload_asks_again_and_the_level_picked_during_an_ask_is_the_one_shown() {
        let mut window = Harness::new();
        window.frame();
        let first = window.asks()[0];
        // "Neu laden" while the first ask is on its way: the answer that is
        // coming is the one it asked for, so nothing goes out.
        if let Some(feed) = window.logs().feed.as_mut() {
            feed.reload();
        }
        assert_eq!(window.asks(), Vec::new());
        // Another level while it is on its way goes out ...
        if let Some(feed) = window.logs().feed.as_mut() {
            feed.choose(Level::Error);
        }
        let second = window.asks()[0];
        assert_eq!(second.level, Level::Error);
        // ... and the late answer to the first does not land on it.
        window
            .state
            .lines_landed(second, Some(vec![a_line(2, "error", "fan stalled")]), true);
        window
            .state
            .lines_landed(first, Some(vec![a_line(1, "info", "pipe accepted")]), true);
        assert_eq!(window.feed().entries()[0].message, "fan stalled");
        // Answered, "Neu laden" asks again.
        if let Some(feed) = window.logs().feed.as_mut() {
            feed.reload();
        }
        assert_eq!(window.asks().len(), 1);
    }

    #[test]
    fn a_turn_of_the_switch_while_an_ask_is_on_its_way_asks_nothing() {
        let mut window = Harness::new();
        window.frame();
        let first = window.asks()[0];
        window.logs().following = true;
        window.run_to(window.time() + 3.0 * FOLLOW, false);
        assert_eq!(window.asks(), Vec::new());
        // Once it has come back, the next turn asks again.
        window
            .state
            .lines_landed(first, Some(vec![a_line(1, "info", "a")]), true);
        window.run_to(window.time() + FOLLOW, false);
        assert_eq!(window.asks().len(), 1);
    }

    #[test]
    fn a_recording_level_goes_out_through_the_elevated_command_line_and_the_list_s_own_does_not() {
        let mut window = Harness::new();
        window.frame();
        window.answer(&[a_line(1, "info", "a")]);
        let mut requests = Requests::default();
        window.logs().store(LogLevel::Debug, true, &mut requests);
        // A second press while the first is on its way starts no second prompt.
        window.logs().store(LogLevel::Error, false, &mut requests);
        assert_eq!(
            requests.take_errands(),
            vec![(
                Errand::LogLevel(LogLevel::Debug),
                Reply::RecordingSet(LogLevel::Debug)
            )]
        );
        // The receipt says where the variable decides instead.
        let speech = window.state.speech;
        let mut toasts = Toasts::default();
        window.logs().answered(
            LogLevel::Debug,
            &Ok(serde_json::Value::Null),
            &mut toasts,
            1.0,
            &*speech,
        );
        let receipt = toasts.receipts().next().expect("a receipt");
        assert_eq!(receipt.title, speech.log_level_changed(LogLevel::Debug));
        assert_eq!(receipt.hint.as_deref(), Some(speech.log_level_overridden()));
        assert_eq!(window.state.logs.storing, None);
        // The list's own level asks the service again and stores nothing.
        if let Some(feed) = window.logs().feed.as_mut() {
            feed.choose(Level::Error);
        }
        assert_eq!(window.asks()[0].level, Level::Error);
        assert_eq!(window.state.take_errands(), Vec::new());
    }

    /// Disabled and not absent where nothing is listed; a press on it where
    /// something is puts it on the clipboard and says so.
    #[test]
    fn it_copies_only_what_is_listed() {
        // "Alle sichtbaren kopieren" at the bar's right end, where the
        // made-up service's recording level leaves it.
        let mut window = Harness::new();
        window.frame();
        window.answer(&[]);
        window.frame();
        let copy = window
            .find(
                egui::accesskit::Role::Button,
                window.state.speech.log_copy(),
            )
            .rect
            .center();
        window.press(copy);
        assert_eq!(window.state.toasts.receipts().count(), 0);
        if let Some(feed) = window.logs().feed.as_mut() {
            feed.reload();
        }
        window.answer(&[a_line(1, "info", "pipe accepted")]);
        window.frame();
        window.press(copy);
        assert_eq!(
            window
                .state
                .toasts
                .receipts()
                .map(|toast| toast.title.clone())
                .collect::<Vec<_>>(),
            [window.state.speech.log_copied()]
        );
    }

    /// A line's fields stand after its message, on its line and in the ink
    /// of its source - the picked one's as well -, and a line without any
    /// draws nothing after its message.
    #[test]
    fn a_line_s_fields_stand_after_its_message_in_the_list() {
        let mut window = Harness::new();
        window.frame();
        window.answer(&[
            LogEntry {
                fields: "revision=24".to_owned(),
                ..a_line(1, "info", "configuration stored")
            },
            a_line(2, "info", "pipe accepted"),
            LogEntry {
                fields: "drives=2 ms=171".to_owned(),
                ..a_line(3, "debug", "drive tables read")
            },
        ]);
        window.logs().picked = Some(2);
        window.frame();
        let drawn = window.drawn();
        let text = |said: &str| {
            drawn
                .iter()
                .find(|drawn| drawn.text.as_deref() == Some(said))
                .unwrap_or_else(|| panic!("{said} drawn"))
        };
        let on_its_line = |message: &crate::testing::Drawn| {
            drawn
                .iter()
                .filter(|drawn| {
                    drawn.text.is_some()
                        && (drawn.boxed.center().y - message.boxed.center().y).abs() < 0.5
                        && drawn.boxed.min.x > message.boxed.max.x
                })
                .filter_map(|drawn| drawn.text.clone())
                .collect::<Vec<_>>()
        };
        for (message, fields) in [
            ("configuration stored", "revision=24"),
            ("drive tables read", "drives=2 ms=171"),
        ] {
            let message = text(message);
            let after = text(fields);
            assert!(
                after.boxed.min.x >= message.boxed.max.x + 9.5,
                "{after:?} after {message:?}"
            );
            assert!((after.boxed.center().y - message.boxed.center().y).abs() < 0.5);
            assert_eq!(on_its_line(message), [fields]);
            let source = drawn
                .iter()
                .find(|drawn| {
                    drawn.text.as_deref() == Some("hwcockpitd")
                        && (drawn.boxed.center().y - message.boxed.center().y).abs() < 0.5
                })
                .expect("the line's source");
            assert_eq!(after.ink, source.ink);
        }
        assert_eq!(on_its_line(text("pipe accepted")), Vec::<String>::new());
    }

    /// The line somebody pressed in the strip, and what the page's
    /// own ask comes back with: the pressed line among others (`ANSWER`).
    fn pressed_line() -> LogEntry {
        LogEntry {
            target: "hwcockpitd::control".to_owned(),
            fields: "ms=212".to_owned(),
            ..a_line(7, "debug", "cycle took longer than usual")
        }
    }

    fn answer_with_it() -> Vec<LogEntry> {
        vec![
            a_line(5, "info", "configuration stored"),
            a_line(6, "debug", "drive tables read"),
            pressed_line(),
            a_line(8, "info", "profile activated"),
        ]
    }

    /// A window whose strip handed the page a line at a level.
    /// Opened from another page, as the strip opens it.
    fn handed(line: LogEntry, level: Level) -> Harness {
        let mut window = Harness {
            window: Opening::default().open(),
        };
        let _ = window.state.take_line_asks();
        window.state.wanted_line = Some(LineWish { line, level });
        window.state.go(Page::Logs);
        window.frame();
        window
    }

    #[test]
    fn opened_from_the_strip_it_asks_at_the_strip_s_level_and_picks_the_line() {
        let mut window = handed(pressed_line(), Level::Debug);
        let asks = window.asks();
        assert_eq!(asks.last().map(|ask| ask.level), Some(Level::Debug));
        for ask in asks {
            window.state.lines_landed(ask, Some(answer_with_it()), true);
        }
        window.frame();
        assert_eq!(window.state.logs.least(), Some(Level::Debug));
        assert_eq!(window.state.logs.picked, Some(2));
        // Its one field taken apart into a name and a value in the column.
        let speech = window.state.speech;
        let sifted = window.logs().sifted(speech);
        let picked = sifted.rows.iter().find(|row| row.at == 2).expect("listed");
        assert_eq!(picked.message, "cycle took longer than usual");
        assert_eq!(
            crate::logs::fields_of(&picked.fields),
            [crate::logs::Field {
                name: "ms".to_owned(),
                value: "212".to_owned()
            }]
        );
    }

    /// "is handed over once and not again to the next page": the page that
    /// took the wish was left and opened
    /// again; nobody pressed a line since, so the new page picks nothing.
    #[test]
    fn is_handed_over_once_and_not_again_to_the_next_page() {
        let mut window = handed(pressed_line(), Level::Debug);
        for ask in window.asks() {
            window.state.lines_landed(ask, Some(answer_with_it()), true);
        }
        assert_eq!(window.state.logs.picked, Some(2));
        window.state.go(Page::Overview);
        window.frame();
        window.state.go(Page::Logs);
        window.frame();
        assert_eq!(window.state.wanted_line, None);
        assert_eq!(window.state.logs.wanted(), None);
        let asks = window.asks();
        assert_eq!(asks.len(), 1);
        // The page's own floor, and not the strip's level of before.
        assert_eq!(asks[0].level, Level::Info);
        window
            .state
            .lines_landed(asks[0], Some(answer_with_it()), true);
        assert_eq!(window.state.logs.picked, None);
    }

    /// "is forgotten with the window": a line pressed on
    /// its way to a page that was never built goes with the window, and the
    /// page of the window opened again from the tray picks nothing.
    #[test]
    fn is_forgotten_with_the_window() {
        let mut window = Harness {
            window: Opening::default().open(),
        };
        window.state.wanted_line = Some(LineWish {
            line: pressed_line(),
            level: Level::Debug,
        });
        window.state.reopen();
        assert_eq!(window.state.wanted_line, None);
        window.state.go(Page::Logs);
        window.frame();
        let asks = window.asks();
        assert_eq!(asks.last().map(|ask| ask.level), Some(Level::Info));
        for ask in asks {
            window.state.lines_landed(ask, Some(answer_with_it()), true);
        }
        assert_eq!(window.state.logs.picked, None);
        assert_eq!(window.state.logs.wanted(), None);
    }

    #[test]
    fn opened_from_the_strip_at_its_own_level_it_asks_once() {
        let line = answer_with_it()[3].clone();
        let mut window = handed(line, Level::Info);
        // The opening ask is the ask: the wish sends no second for the level.
        assert_eq!(window.answer(&answer_with_it()), 1);
        assert_eq!(window.state.logs.picked, Some(3));
    }

    #[test]
    fn it_picks_nothing_where_the_answer_no_longer_holds_the_line_nor_in_a_later_one() {
        let mut window = handed(pressed_line(), Level::Debug);
        let first = vec![answer_with_it()[0].clone()];
        for ask in window.asks() {
            window.state.lines_landed(ask, Some(first.clone()), true);
        }
        assert_eq!(window.state.logs.picked, None);
        // The line turns up after all, ticks of "Folgen" later: looked for once,
        // in the first answer.
        window.logs().following = true;
        window.run_to(window.time() + 3.0 * FOLLOW, false);
        window.answer(&answer_with_it());
        assert_eq!(window.feed().entries().len(), 4);
        assert_eq!(window.state.logs.picked, None);
    }

    #[test]
    fn opened_without_a_line_it_starts_as_it_always_did() {
        let mut window = Harness::new();
        window.frame();
        assert_eq!(window.asks()[0].level, Level::Info);
        assert_eq!(window.state.logs.picked, None);
    }

    #[test]
    fn a_line_handed_over_while_it_stands_is_asked_for_and_picked() {
        let mut window = Harness::new();
        window.frame();
        window.answer(&answer_with_it());
        window.state.wanted_line = Some(LineWish {
            line: pressed_line(),
            level: Level::Debug,
        });
        window.frame();
        let asks = window.asks();
        assert_eq!(asks.len(), 1);
        assert_eq!(asks[0].level, Level::Debug);
        window
            .state
            .lines_landed(asks[0], Some(answer_with_it()), true);
        assert_eq!(window.state.logs.picked, Some(2));
    }

    #[test]
    fn the_pick_stays_while_the_search_lists_it_and_a_press_replaces_it() {
        let mut window = handed(pressed_line(), Level::Debug);
        for ask in window.asks() {
            window.state.lines_landed(ask, Some(answer_with_it()), true);
        }
        window.logs().searched("cycle");
        window.frame();
        let speech = window.state.speech;
        let sifted = window.logs().sifted(speech);
        assert!(
            sifted
                .rows
                .iter()
                .any(|row| Some(row.at) == window.state.logs.picked)
        );
        // Its place held by where it stands in the answer, not in the list.
        assert_eq!(sifted.rows[0].at, 2);
        window.logs().searched("");
        window.frame();
        // The first row of the list, under the bar: a press picks it.
        window.press(pos2(700.0, 203.08 + 12.0));
        assert_eq!(window.state.logs.picked, Some(0));
        assert_eq!(window.state.logs.wanted, None);
    }
}
