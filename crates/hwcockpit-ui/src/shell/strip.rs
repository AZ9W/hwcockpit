// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The strip with the log at the foot of the window: whether it is offered,
//! whether it is open, how high it is, and whether it follows (ADR-0126).
//!
//! # A choice, and what keeps the last word over it
//!
//! Two things decide what is drawn, and they are not the same kind of
//! thing. One is a choice somebody made - open or closed - which is stored
//! in `ui.json` (`log_strip`). The
//! other is whether the window has room for a strip and a page at once.
//! Where the two disagree the room wins: the strip is not *offered* - the
//! button is not drawn and the key does nothing - and the choice is kept and
//! comes back with the room. What is stored is the choice and never the
//! picture.
//!
//! # The height
//!
//! Dragged at the strip's upper edge and stored, or switched there by a
//! press between the default and the greatest ([`Strip::switch_height`]).
//! What is stored is the height somebody dragged or switched to; what is
//! drawn is that height cut to what the window allows now
//! ([`Strip::drawn`]). A height that no longer fits is cut
//! where it is read and not stored cut - the window that is low today is
//! tall again tomorrow.
//!
//! # "Folgen"
//!
//! The switch is stored with the rest, so the strip opens with it as it was
//! left. The clock it stands for is the feed's (`logs/feed.rs`), and the
//! feed is held here only while the strip is open: a switch that is on in a
//! strip that is closed asks nothing.
//!
//! The stored state is read from `ui.json` with the rest of the frame's
//! state before the first frame (`State::from_preferences`).

use egui::{Id, Key, Ui, Vec2};

use super::route::Page;
use crate::components::log_lines::Scroll;
use crate::logs::Row;
use crate::logs::feed::{Ask, Feed, Holder};
use crate::preferences::LogStrip;
use crate::words::Speech;

/// How high one line of the list is, in points (`look::TARGET`), and so the
/// step an arrow key moves the strip's edge by.
pub(crate) const LINE_HEIGHT: u32 = 24;

/// How high the strip's own apparatus is: the separator at its upper edge
/// (8), the row with the level, "Folgen" and the way to the page (32), and
/// the hairline the list begins under (1) (`HEAD_HEIGHT`, measured in the
/// mock on 2026-10-10 and again on 2026-10-30).
pub(crate) const HEAD_HEIGHT: u32 = 41;

/// The height the strip opens at until somebody has dragged it: its head and
/// five lines (`DEFAULT_HEIGHT`).
pub(crate) const DEFAULT_HEIGHT: u32 = HEAD_HEIGHT + 5 * LINE_HEIGHT;

/// The least height the strip can be dragged to: its head and four lines
/// (`LEAST_HEIGHT`).
pub(crate) const LEAST_HEIGHT: u32 = HEAD_HEIGHT + 4 * LINE_HEIGHT;

/// The window the strip is not offered in: lower than 500 or narrower than
/// 600 points.
const TOO_SMALL: Vec2 = Vec2::new(600.0, 500.0);

/// How long a height has to stand before it is written down, in seconds
/// (`SETTLES_IN`): a drag is a height per pixel of the pointer's way, and
/// each would be a write of a file.
const SETTLES_IN: f64 = 0.25;

/// The strip's state, kept with the frame's.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one fact of the window the strip is offered or drawn by"
)]
pub(crate) struct Strip {
    /// The strip as it was chosen, in the words it is stored in: open or
    /// closed, the height somebody dragged it to or none, and "Folgen".
    chosen: LogStrip,
    /// Whether the window is too small for it, as last measured. True until
    /// the window is measured: the strip ships closed, so a window whose size
    /// is not known offers none.
    small: bool,
    /// Whether the first-run setup holds the window (`setup.open`): a
    /// shape of the window without navigation, which a strip whose lines
    /// lead to a page would be.
    setup: bool,
    /// The window's inner height, as last measured.
    room: f32,
    /// When a height that is still to stand still is written down, in the
    /// frame's seconds.
    waiting: Option<f64>,
    /// The state to store now, where something changed.
    due: bool,
    /// The lines, while the strip is open.
    feed: Option<Feed>,
    /// How many feeds were made, which numbers the next one.
    feeds: u64,
    /// Where a drag of the separator began: the pointer's height and the
    /// strip's, and whether the pointer has moved the strip since.
    pub(super) held: Option<(f32, f32, bool)>,
    /// The strip's controls as the last frame drew them, to know whether the
    /// keyboard was in it when it closes.
    pub(super) controls: Vec<Id>,
    /// The keyboard goes to the status bar's button on the next frame: it
    /// was in the strip when the strip closed.
    pub(super) to_button: bool,
    /// How the list is scrolled.
    pub(super) scroll: Scroll,
    /// The rows as the list last made them, with the feed, the answer and
    /// the catalogue they were made from: a row's time is asked of
    /// Windows' clock, and five hundred of them are not asked again on
    /// every frame - nor copied for every frame, but shared with it.
    pub(super) rows: Option<(u64, u64, Speech, std::sync::Arc<[Row]>)>,
}

impl Default for Strip {
    fn default() -> Self {
        Self::from_stored(None)
    }
}

impl Strip {
    /// The strip as `ui.json` left it: a first start and a file from before
    /// the strip are closed, at no height of their own and not following; a
    /// height of no pixels is no height.
    pub(crate) fn from_stored(stored: Option<LogStrip>) -> Self {
        let stored = stored.unwrap_or_default();
        Self {
            chosen: LogStrip {
                height: stored.height.filter(|height| *height > 0),
                ..stored
            },
            small: true,
            setup: false,
            room: 0.0,
            waiting: None,
            due: false,
            feed: None,
            feeds: 0,
            held: None,
            controls: Vec::new(),
            to_button: false,
            scroll: Scroll::FOOT,
            rows: None,
        }
    }

    /// The window as it is now, in points: whether it has room for a strip,
    /// and the height two fifths are taken of.
    pub(crate) fn measure(&mut self, window: Vec2) {
        self.small = window.x < TOO_SMALL.x || window.y < TOO_SMALL.y;
        self.room = window.y;
    }

    /// Whether the strip is offered at all on this page: whether its button
    /// is drawn and its key does anything (`offered`). Not in a window too
    /// small for it, not on the log page, which is the strip's large form,
    /// and not while the setup holds the window.
    pub(crate) fn offered(&self, page: Page) -> bool {
        !self.small && page != Page::Logs && !self.setup
    }

    /// Whether the first-run setup holds the window, as the frame says it
    /// every frame.
    pub(crate) fn held_by_setup(&mut self, open: bool) {
        self.setup = open;
    }

    /// Whether the strip is drawn: chosen, and offered.
    pub(crate) fn open(&self, page: Page) -> bool {
        self.chosen.open && self.offered(page)
    }

    /// Whether "Folgen" is on.
    pub(crate) fn following(&self) -> bool {
        self.chosen.follow
    }

    /// The greatest height the strip may have in this window: two fifths of
    /// its inner height, and never less than the least height (`most`).
    pub(crate) fn most(&self) -> u32 {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "two fifths of a window's height in points"
        )]
        let share = (self.room * 2.0 / 5.0).floor().max(0.0) as u32;
        share.max(LEAST_HEIGHT)
    }

    /// The height the strip is drawn at: what was dragged, or the default,
    /// cut to what this window allows (`drawn`).
    pub(crate) fn drawn(&self) -> u32 {
        self.chosen
            .height
            .unwrap_or(DEFAULT_HEIGHT)
            .max(LEAST_HEIGHT)
            .min(self.most())
    }

    /// Opens the strip, or closes it again, and stores which (`toggle`): what
    /// the button and the key do.
    pub(crate) fn toggle(&mut self) {
        if self.chosen.open {
            self.close();
        } else {
            self.chosen.open = true;
            self.write();
        }
    }

    /// Closes the strip, and stores that (`close`). Where the keyboard was in
    /// the strip, it goes to the status bar's button
    /// ([`Strip::close_from`]).
    pub(crate) fn close(&mut self) {
        self.chosen.open = false;
        self.write();
    }

    /// Closes the strip from a frame that knows where the keyboard is: in
    /// the strip, it goes to the button that brings the strip back, which
    /// stands right under where the strip was; anywhere else it stays.
    pub(crate) fn close_from(&mut self, ui: &Ui) {
        let focused = ui.ctx().memory(egui::Memory::focused);
        if focused.is_some_and(|id| self.controls.contains(&id)) {
            self.to_button = true;
        }
        self.close();
    }

    /// Switches "Folgen" on or off, and stores which.
    pub(crate) fn set_following(&mut self, on: bool) {
        self.chosen.follow = on;
        self.write();
    }

    /// Sets the strip's height within what this window allows, in whole
    /// points, and stores it once it has stood still (`resize`).
    pub(crate) fn resize(&mut self, to: f32, now: f64) {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a height in points, held to the bounds"
        )]
        let whole = to.round().max(0.0) as u32;
        self.chosen.height = Some(whole.max(LEAST_HEIGHT).min(self.most()));
        self.waiting = Some(now + SETTLES_IN);
    }

    /// Makes the strip higher or lower by whole lines, from the height that
    /// is drawn (`nudge`): from a stored height the window cut, a step down
    /// could land above what is drawn and move nothing.
    pub(crate) fn nudge(&mut self, lines: i32, now: f64) {
        #[expect(
            clippy::cast_precision_loss,
            reason = "heights of a few hundred points"
        )]
        let to = self.drawn() as f32 + lines as f32 * LINE_HEIGHT as f32;
        self.resize(to, now);
    }

    /// The least height, for Home.
    pub(crate) fn shrink_to_least(&mut self, now: f64) {
        #[expect(clippy::cast_precision_loss, reason = "a height of a few points")]
        self.resize(LEAST_HEIGHT as f32, now);
    }

    /// The greatest height, for End.
    pub(crate) fn grow_to_most(&mut self, now: f64) {
        #[expect(clippy::cast_precision_loss, reason = "a height of a few points")]
        self.resize(self.most() as f32, now);
    }

    /// The greatest height from any other, and the default from the
    /// greatest (`switch_height`): what a press on the separator does that
    /// does not move it, so that a single press of the pointer changes the
    /// height as well as a drag (WCAG 2.2, 2.5.7). The default is always
    /// the lower of the two: a window that offers the strip is 500 points
    /// high at the least, and two fifths of that are over the default.
    pub(crate) fn switch_height(&mut self, now: f64) {
        let to = if self.drawn() >= self.most() {
            DEFAULT_HEIGHT
        } else {
            self.most()
        };
        #[expect(clippy::cast_precision_loss, reason = "a height of a few points")]
        self.resize(to as f32, now);
    }

    /// A height that has stood still long enough is written down; says how
    /// long until one is, while one waits.
    pub(crate) fn settle(&mut self, now: f64) -> Option<f64> {
        let at = self.waiting?;
        if now >= at {
            self.write();
            None
        } else {
            Some(at - now)
        }
    }

    /// Writes a height still waiting to stand still now (`flush`): for the
    /// window closing, so that a strip dragged a moment before is stored as
    /// dragged.
    pub(crate) fn flush(&mut self) {
        if self.waiting.is_some() {
            self.write();
        }
    }

    /// Marks the strip to be stored as it was chosen, in place of any write
    /// that is waiting.
    fn write(&mut self) {
        self.waiting = None;
        self.due = true;
    }

    /// What is to be stored, where something changed since the last time
    /// this was asked: the choice and never the picture - `chosen` and not
    /// `open`, `height` and not `drawn`.
    pub(crate) fn take_due(&mut self) -> Option<LogStrip> {
        std::mem::take(&mut self.due).then_some(self.chosen)
    }

    /// Holds a feed while the strip is open and none while it is closed: a
    /// strip that opens asks once, and one that closes takes its clock with
    /// it. A new feed starts at its own level and at the list's foot each
    /// time the strip opens.
    pub(crate) fn hold_feed(&mut self, open: bool) {
        if !open {
            self.feed = None;
            self.held = None;
            return;
        }
        if self.feed.is_none() {
            self.feeds += 1;
            self.feed = Some(Feed::new(Holder::Strip, self.feeds));
            self.scroll = Scroll::FOOT;
        }
    }

    /// The feed, while the strip is open.
    pub(crate) fn feed(&self) -> Option<&Feed> {
        self.feed.as_ref()
    }

    /// The feed, to change.
    pub(crate) fn feed_mut(&mut self) -> Option<&mut Feed> {
        self.feed.as_mut()
    }

    /// The asks the feed wrote down.
    pub(crate) fn take_asks(&mut self) -> Vec<Ask> {
        self.feed.as_mut().map(Feed::take_asks).unwrap_or_default()
    }

    /// An answer to one of them, where the feed that asked is still there.
    pub(crate) fn landed(
        &mut self,
        ask: Ask,
        answer: Option<Vec<hwcockpit_ipc::LogEntry>>,
        connected: bool,
    ) {
        if let Some(feed) = self.feed.as_mut().filter(|feed| feed.id() == ask.feed) {
            feed.landed(ask.number, answer, connected);
        }
    }

    /// The strip of a window opened again from the tray: the choice comes
    /// back, the
    /// lines are asked for again.
    pub(crate) fn reopen(&mut self) {
        self.feed = None;
        self.held = None;
        self.controls.clear();
        self.to_button = false;
        self.small = true;
    }
}

/// Ctrl+J from anywhere in the window (`shortcut`): Ctrl with the letter and
/// nothing else, not on repeat - and nothing where the strip is not offered,
/// where a key that recorded a choice for a strip nobody can see would be
/// the unkept promise ADR-0098 argues against. Taken from the input where it
/// acts, left there where it does not.
pub(crate) fn chord(ui: &Ui, offered: bool) -> bool {
    offered && super::keys::chord(ui, Key::J)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A strip in a window of this size, from what was stored.
    fn strip_in(width: f32, height: f32, stored: Option<LogStrip>) -> Strip {
        let mut strip = Strip::from_stored(stored);
        strip.measure(Vec2::new(width, height));
        strip
    }

    const fn stored(open: bool, height: Option<u32>, follow: bool) -> LogStrip {
        LogStrip {
            open,
            height,
            follow,
        }
    }

    #[test]
    fn it_is_not_offered_until_the_window_is_measured() {
        let strip = Strip::from_stored(Some(stored(true, None, false)));
        assert!(!strip.offered(Page::Overview));
        assert!(!strip.open(Page::Overview));
    }

    #[test]
    fn it_is_offered_where_there_is_room_and_not_on_the_log_page() {
        let mut strip = strip_in(1240.0, 760.0, Some(stored(true, None, false)));
        assert!(strip.open(Page::Overview));
        assert!(!strip.offered(Page::Logs));
        assert!(!strip.open(Page::Logs));
        // Too low, or too narrow: not offered, and the choice kept.
        strip.measure(Vec2::new(1240.0, 499.0));
        assert!(!strip.open(Page::Overview));
        strip.measure(Vec2::new(599.0, 760.0));
        assert!(!strip.open(Page::Overview));
        strip.measure(Vec2::new(760.0, 520.0));
        assert!(strip.open(Page::Overview), "the least window as it ships");
        assert_eq!(strip.take_due(), None, "the room changed no choice");
    }

    /// "Is not while the setup holds the window":
    /// neither offered nor open while it does, and open again as it was
    /// chosen once it no longer does.
    #[test]
    fn it_is_not_offered_while_the_setup_holds_the_window() {
        let mut strip = strip_in(1240.0, 760.0, Some(stored(true, None, false)));
        strip.held_by_setup(true);
        assert!(!strip.offered(Page::Overview));
        assert!(!strip.open(Page::Overview));
        strip.held_by_setup(false);
        assert!(strip.open(Page::Overview));
        assert_eq!(strip.take_due(), None, "the setup changed no choice");
    }

    #[test]
    fn it_comes_as_it_was_left() {
        let first = strip_in(1240.0, 760.0, None);
        assert!(!first.open(Page::Overview));
        assert!(!first.following());
        assert_eq!(first.drawn(), DEFAULT_HEIGHT);
        let left = strip_in(1240.0, 760.0, Some(stored(true, Some(233), true)));
        assert!(left.open(Page::Overview));
        assert!(left.following());
        assert_eq!(left.drawn(), 233);
        // A height of no pixels is no height.
        assert_eq!(
            strip_in(1240.0, 760.0, Some(stored(true, Some(0), false))).drawn(),
            DEFAULT_HEIGHT
        );
    }

    #[test]
    fn opening_closing_and_the_switch_are_stored_at_once() {
        let mut strip = strip_in(1240.0, 760.0, None);
        strip.toggle();
        assert_eq!(strip.take_due(), Some(stored(true, None, false)));
        strip.set_following(true);
        assert_eq!(strip.take_due(), Some(stored(true, None, true)));
        strip.toggle();
        assert_eq!(strip.take_due(), Some(stored(false, None, true)));
        assert_eq!(strip.take_due(), None);
    }

    /// What is stored is the choice: a strip chosen open on the log page,
    /// where it is not drawn, is stored open.
    #[test]
    fn what_was_chosen_is_stored_and_not_what_is_drawn() {
        let mut strip = strip_in(1240.0, 520.0, Some(stored(true, Some(300), false)));
        assert!(!strip.open(Page::Logs));
        strip.set_following(true);
        assert_eq!(strip.take_due(), Some(stored(true, Some(300), true)));
    }

    #[test]
    fn its_height_is_two_fifths_of_the_window_at_most() {
        let mut strip = strip_in(1240.0, 760.0, Some(stored(true, None, false)));
        assert_eq!(strip.most(), 304);
        strip.resize(9000.0, 0.0);
        assert_eq!(strip.drawn(), 304);
        strip.resize(3.0, 0.0);
        assert_eq!(strip.drawn(), LEAST_HEIGHT);
        // Five lines as it opens, four at the least.
        assert_eq!(DEFAULT_HEIGHT - LEAST_HEIGHT, LINE_HEIGHT);
        const { assert!(LEAST_HEIGHT > 4 * LINE_HEIGHT && LEAST_HEIGHT < 6 * LINE_HEIGHT) };
    }

    /// A press on the separator: to the greatest from any other height, the
    /// default from the greatest, stored once it has stood still - in the
    /// window it opens in and in the lowest that offers the strip, where
    /// the greatest is 200 and still over the default.
    #[test]
    fn a_press_switches_between_the_greatest_height_and_the_default() {
        let mut strip = strip_in(1240.0, 760.0, Some(stored(true, Some(200), false)));
        strip.switch_height(0.0);
        assert_eq!(strip.drawn(), 304);
        strip.switch_height(0.1);
        assert_eq!(strip.drawn(), DEFAULT_HEIGHT);
        strip.switch_height(0.2);
        assert_eq!(strip.drawn(), 304);
        assert_eq!(strip.settle(1.0), None);
        assert_eq!(strip.take_due(), Some(stored(true, Some(304), false)));
        let mut low = strip_in(600.0, 500.0, Some(stored(true, None, false)));
        assert!(low.offered(Page::Overview));
        low.switch_height(0.0);
        assert_eq!(low.drawn(), 200);
        low.switch_height(0.1);
        assert_eq!(low.drawn(), DEFAULT_HEIGHT);
    }

    #[test]
    fn a_stored_height_that_no_longer_fits_is_cut_where_it_is_drawn() {
        let mut strip = strip_in(1240.0, 520.0, Some(stored(true, Some(300), false)));
        assert_eq!(strip.most(), 208);
        assert_eq!(strip.drawn(), 208);
        assert_eq!(strip.take_due(), None, "nothing written for the cut");
        strip.measure(Vec2::new(1240.0, 900.0));
        assert_eq!(strip.most(), 360);
        assert_eq!(strip.drawn(), 300);
        // However low the window says it is, the bounds do not cross.
        strip.measure(Vec2::new(1240.0, 200.0));
        assert_eq!(strip.most(), LEAST_HEIGHT);
        assert_eq!(strip.drawn(), LEAST_HEIGHT);
    }

    #[test]
    fn a_height_is_held_to_whole_points_and_moves_by_lines_from_where_it_is_drawn() {
        let mut strip = strip_in(1240.0, 760.0, None);
        strip.resize(200.6, 0.0);
        assert_eq!(strip.chosen.height, Some(201));
        let mut low = strip_in(1240.0, 520.0, Some(stored(true, Some(300), false)));
        low.nudge(-1, 0.0);
        assert_eq!(low.drawn(), 208 - LINE_HEIGHT);
        low.nudge(1, 0.0);
        assert_eq!(low.drawn(), 208);
        low.nudge(1, 0.0);
        assert_eq!(low.drawn(), 208, "stops at the bound");
        low.shrink_to_least(0.0);
        assert_eq!(low.drawn(), LEAST_HEIGHT);
        low.grow_to_most(0.0);
        assert_eq!(low.drawn(), 208);
    }

    #[test]
    fn a_drag_is_stored_once_it_has_stood_still_and_not_per_pixel() {
        let mut strip = strip_in(1240.0, 760.0, Some(stored(true, None, false)));
        let mut now = 0.0;
        for height in [170.0, 180.0, 190.0, 200.0] {
            strip.resize(height, now);
            now += 0.04;
            assert!(strip.settle(now).is_some());
        }
        assert_eq!(strip.take_due(), None);
        assert_eq!(strip.settle(now + 0.25), None);
        assert_eq!(strip.take_due(), Some(stored(true, Some(200), false)));
        assert_eq!(strip.settle(now + 1.0), None);
        assert_eq!(strip.take_due(), None, "written once");
    }

    #[test]
    fn a_waiting_height_goes_out_with_the_next_choice_or_on_closing() {
        let mut strip = strip_in(1240.0, 760.0, Some(stored(true, None, false)));
        strip.resize(200.0, 0.0);
        strip.toggle();
        assert_eq!(strip.take_due(), Some(stored(false, Some(200), false)));
        assert_eq!(strip.settle(1.0), None);
        assert_eq!(strip.take_due(), None, "and not a second time");
        strip.resize(220.0, 2.0);
        strip.flush();
        assert_eq!(strip.take_due(), Some(stored(false, Some(220), false)));
        // Nothing waiting, nothing written on the way out.
        strip.flush();
        assert_eq!(strip.take_due(), None);
    }

    #[test]
    fn an_open_strip_holds_a_feed_that_asks_once_and_a_closed_one_none() {
        let mut strip = strip_in(1240.0, 760.0, None);
        strip.hold_feed(false);
        assert!(strip.feed().is_none());
        assert_eq!(strip.take_asks(), Vec::new());
        strip.hold_feed(true);
        let asks = strip.take_asks();
        assert_eq!(asks.len(), 1);
        strip.hold_feed(true);
        assert_eq!(strip.take_asks(), Vec::new(), "held, not made again");
        // An answer for a feed that has gone lands nowhere.
        strip.hold_feed(false);
        strip.hold_feed(true);
        let again = strip.take_asks();
        assert_ne!(again[0].feed, asks[0].feed);
        strip.landed(asks[0], Some(Vec::new()), true);
        assert!(
            strip
                .feed()
                .is_some_and(|feed| feed.unlisted(true).is_some())
        );
        strip.landed(again[0], Some(Vec::new()), true);
        assert_eq!(
            strip.feed().and_then(|feed| feed.unlisted(true)),
            Some(crate::logs::feed::Unlisted::Empty)
        );
    }
}
