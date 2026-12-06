// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The strip with the log, between the page and the status bar (ADR-0126).
//! What it draws of the list it shares with the log page is shared with it:
//! the lines, flush and pinned (`components/log_lines.rs`), the level
//! (`components/log_level.rs`) and "Folgen" (`components/log_follow.rs`).
//!
//! The list and nothing of the page's apparatus: the choice of level, the
//! switch "Folgen", a way to ask once, and the lines, the newest at the
//! lower edge. A line pressed here opens the page with that line picked, and
//! the head carries the plain way to the page. What the strip asks the
//! service, and when, is the feed's (`logs/feed.rs`); how high it is, and
//! what is stored of it, the strip's state (`strip.rs`).
//!
//! Measured in the mock at 1240 by 760 with the strip open on 2026-10-30:
//! the separator 8 px, the head 32, the list
//! from 609 under a hairline, the level's buttons 25.39 px high from 316.44,
//! "Folgen" at 589.25, the mark at 652.25, the three at the far end from
//! 992.11 to 1226, the rows 24 px with their columns at 226, 316.86, 413.11
//! and 538.11.

use std::sync::Arc;

use egui::{CornerRadius, CursorIcon, Key, Rect, Sense, Ui, pos2, vec2};

use super::access::Told;
use super::focus::{Landing, Ring, activated};
use super::route::Page;
use super::snapped;
use super::state::State;
use super::text::{Face, Text, line_height, wrapped};
use crate::components::log_lines::{self, Lines, Look};
use crate::components::minor::Minor;
use crate::components::{log_follow, log_level};
use crate::logs::{LineWish, Row, sift};
use crate::look::{self, Palette, size};
use crate::model::Model;
use crate::words::Words;

/// The separator's height.
const GRIP: f32 = 8.0;

/// The head's least height, padding under the controls included.
const HEAD: f32 = 32.0;

/// Under the controls in the head.
const HEAD_FOOT: f32 = 6.0;

/// Where the head drops its name, from the screen and not from the order: a
/// strip narrower than this.
const NAMED_FROM: f32 = 724.0;

/// Draws the strip into its rectangle, under the page and over the status
/// bar, and does what is done in it.
pub(super) fn show(ui: &Ui, rect: Rect, model: &Model, palette: &Palette, state: &mut State) {
    let painter = ui.painter().clone();
    painter.rect_filled(snapped(ui, rect), CornerRadius::ZERO, palette.bg_panel);
    state.strip.controls.clear();
    grip(ui, rect, palette, state);
    let head = Rect::from_min_size(
        pos2(rect.min.x, rect.min.y + GRIP),
        vec2(rect.width(), HEAD),
    );
    head_row(ui, head, palette, state);
    let list = Rect::from_min_max(pos2(rect.min.x, head.max.y), rect.max);
    lines(ui, list, model, palette, state);
}

/// The strip's upper edge, as the thing it is dragged by: a separator that
/// takes the focus, whose arrows move it by a line, Home and End to its two
/// bounds - up makes the strip higher, because up is where the separator
/// goes (WAI-ARIA Authoring Practices, "Window Splitter"). A press on it
/// that does not move it - the pointer's, Enter or Space with the focus on
/// it, or a screen reader's - switches between the default height and the
/// greatest (`Strip::switch_height` in `strip.rs`), the way a single press
/// has besides the drag (WCAG 2.2, 2.5.7), and its description says so.
/// Its top line is the strip's border, in the accent under the pointer,
/// held, and with the focus.
fn grip(ui: &Ui, rect: Rect, palette: &Palette, state: &mut State) {
    let edge = Rect::from_min_size(rect.min, vec2(rect.width(), GRIP));
    let response = ui
        .interact(
            edge,
            ui.scope_id().with("strip-grip"),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(CursorIcon::ResizeRow);
    state.strip.controls.push(response.id);
    let focused = state.focus.stop(ui, &response, Ring::inset(edge, 2.0));
    // A separator named `log_strip_height`, its value the strip's height
    // between its bounds, described by what a drag, a press and its keys do.
    Told::new(egui::Role::Splitter)
        .named(state.speech.log_strip_height())
        .described(state.speech.log_strip_press())
        // It changes the strip's height.
        .controls(crate::shell::strip_id())
        .numeric(
            f64::from(state.strip.drawn()),
            f64::from(crate::shell::strip::LEAST_HEIGHT),
            f64::from(state.strip.most()),
        )
        .on(ui, &response);
    let now = ui.input(|input| input.time);
    let pointer = ui.input(|input| input.pointer.interact_pos());

    // Only the main button takes hold, on the press itself and not after
    // egui's threshold for a drag; the drag goes on wherever the pointer
    // goes, as a captured pointer does, and ends where the button is let go.
    // A press that does not move resizes nothing (`grab`, `drag`,
    // `release`), and switches the height once it is let go.
    let (pressed, down, moved) = ui.input(|input| {
        (
            input.pointer.primary_pressed(),
            input.pointer.primary_down(),
            input.pointer.delta() != egui::Vec2::ZERO,
        )
    });
    if pressed
        && response.is_pointer_button_down_on()
        && let Some(at) = pointer
    {
        #[expect(
            clippy::cast_precision_loss,
            reason = "a height of a few hundred points"
        )]
        let height = state.strip.drawn() as f32;
        state.strip.held = Some((at.y, height, false));
    }
    // Whether the press let go now - or still held - has not moved the
    // strip: the pointer never left the height it was pressed at.
    let still = state.strip.held.is_some_and(|(_, _, dragged)| !dragged);
    if !down {
        state.strip.held = None;
    }
    if let (Some((from, height, dragged)), Some(at)) = (&mut state.strip.held, pointer)
        && moved
    {
        // A drag from the first point of travel up or down on, back to
        // where it began as well.
        *dragged |= (at.y - *from).abs() > f32::EPSILON;
        if *dragged {
            let to = *height + (*from - at.y);
            state.strip.resize(to, now);
        }
    }
    // The press, let go where it was taken: egui's click of the main
    // button, which a few points of travel still is, counts only where the
    // strip did not move under it; Enter, Space and a screen reader's press
    // always.
    let by_pointer = response.clicked_by(egui::PointerButton::Primary);
    if activated(ui, &response, false) && (!by_pointer || still) {
        state.strip.switch_height(now);
    }

    if focused {
        // Every key of the frame in its order, a held arrow's repeats too.
        let keys: Vec<Key> = ui.input(|input| {
            input
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } if modifiers.is_none() => Some(*key),
                    _ => None,
                })
                .collect()
        });
        for key in keys {
            match key {
                Key::ArrowUp => state.strip.nudge(1, now),
                Key::ArrowDown => state.strip.nudge(-1, now),
                Key::Home => state.strip.shrink_to_least(now),
                Key::End => state.strip.grow_to_most(now),
                _ => {}
            }
        }
    }

    // The ring's mark: reached by the keys.
    let lit = response.hovered() || state.strip.held.is_some() || state.focus.visible(focused);
    let line = Rect::from_min_size(rect.min, vec2(rect.width(), 1.0));
    ui.painter().rect_filled(
        snapped(ui, line),
        CornerRadius::ZERO,
        if lit { palette.accent } else { palette.line },
    );
}

/// The row under the edge: the strip's name, the level, the switch and its
/// mark, and at the far end what a reader does with the list. 14 px
/// in from the side, as the status bar pads, the controls in the middle of
/// what its padding leaves.
fn head_row(ui: &Ui, head: Rect, palette: &Palette, state: &mut State) {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let middle = head.min.y + (HEAD - HEAD_FOOT) / 2.0;
    let mut x = head.min.x + look::SPACE[6];
    let line = line_height(size::TEXT);

    // The name, as the window writes every second-level heading: the small
    // capitals of a caption. Gone from the screen in a narrow strip, and
    // not from what a screen reader reads.
    let heading = ui.scope_id().with("strip-heading");
    if head.width() >= NAMED_FROM {
        let name = Text::new(
            painter,
            &words.logs_page().to_uppercase(),
            Face::Semibold,
            size::TEXT,
            0.08 * size::TEXT,
            palette.ink_dim,
        );
        let at = pos2(x, middle - line / 2.0);
        name.paint_in_line(painter, at, line);
        Told::heading(words.logs_page(), 2).at(
            ui,
            heading,
            Rect::from_min_size(at, vec2(name.width(), line)),
        );
        x += name.width() + look::SPACE[5];
    } else {
        Told::heading(words.logs_page(), 2).at(
            ui,
            heading,
            Rect::from_min_size(pos2(x, middle), vec2(1.0, 1.0)),
        );
    }

    // The choice of how much of the log is asked for.
    if let Some(least) = state.strip.feed().map(crate::logs::feed::Feed::least) {
        let top = middle - crate::components::choice::height() / 2.0;
        let (picked, row, controls) = log_level::show(
            ui,
            ui.scope_id().with("strip-level"),
            pos2(x, top),
            f32::INFINITY,
            least,
            palette,
            &mut state.focus,
            words,
        );
        state.strip.controls.extend(controls);
        if let Some(level) = picked
            && let Some(feed) = state.strip.feed_mut()
        {
            feed.choose(level);
        }
        x = row.max.x + look::SPACE[5];
    }

    // "Folgen", stored with the strip (`strip.rs`).
    let mut on = state.strip.following();
    let (flipped, _, controls) = log_follow::show(
        ui,
        ui.scope_id().with("strip-follow"),
        x,
        middle,
        look::SPACE[5],
        &mut on,
        words.log_strip_follow_why(),
        palette,
        state,
    );
    state.strip.controls.extend(controls);
    if flipped {
        state.strip.set_following(on);
    }
    doing(ui, head.max.x - look::SPACE[6], middle, palette, state);
}

/// What a reader does with the list, at the far end of the row: asking
/// once, going to the page, closing - 8 px apart, laid out from
/// the right.
fn doing(ui: &Ui, right: f32, middle: f32, palette: &Palette, state: &mut State) {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let small = line_height(size::SMALL);
    let top = middle - look::TARGET / 2.0;
    let close = Minor::new(painter, words.close(), palette);
    let close_at = pos2(right - close.width(), top);
    let link_word = Text::new(
        painter,
        words.log_strip_to_page(),
        Face::Body,
        size::SMALL,
        0.0,
        palette.link(palette.accent),
    );
    let link = Rect::from_min_size(
        pos2(close_at.x - look::SPACE[3] - link_word.width(), top),
        vec2(link_word.width(), look::TARGET),
    );
    let reload = Minor::new(painter, words.log_reload(), palette);
    let reload_at = pos2(link.min.x - look::SPACE[3] - reload.width(), top);

    // In the document's order: "Neu laden", the link, "Schließen".
    let reload_id = ui.scope_id().with("strip-reload");
    state.strip.controls.push(reload_id);
    if reload.show(ui, reload_id, reload_at, true, palette, state)
        && let Some(feed) = state.strip.feed_mut()
    {
        feed.reload();
    }

    // A link to the page, the accent and underlined, so that it is a link by
    // more than its colour; a press with the main button or Enter opens
    // the page, the middle button nothing.
    let response = ui
        .interact(link, ui.scope_id().with("strip-to-page"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    state.strip.controls.push(response.id);
    state.focus.stop(ui, &response, Ring::around(link, 0.0));
    Told::link(link_word.text()).on(ui, &response);
    let baseline = link.min.y + (look::TARGET - small) / 2.0 + link_word.baseline_in(small);
    link_word.paint_on_baseline(painter, link.min.x, baseline);
    let underline = Rect::from_min_size(
        pos2(link.min.x, baseline.round() + 1.0),
        vec2(link_word.width(), 1.0),
    );
    painter.rect_filled(
        snapped(ui, underline),
        CornerRadius::ZERO,
        palette.link(palette.accent),
    );
    if activated(ui, &response, true) && state.go(Page::Logs) {
        state.focus.land(ui, Landing::Title);
    }

    let close_id = ui.scope_id().with("strip-close");
    state.strip.controls.push(close_id);
    if close.show(ui, close_id, close_at, true, palette, state) {
        state.strip.close_from(ui);
    }
}

/// The list under the head, flush and pinned: from one edge of the strip to
/// the other under a hairline, kept at its lower end while a reader is there -
/// or, where there is no list, the sentence that says why.
fn lines(ui: &Ui, rect: Rect, model: &Model, palette: &Palette, state: &mut State) {
    let speech = state.speech;
    let painter = ui.painter();
    let Some(feed) = state.strip.feed() else {
        return;
    };
    if let Some(unlisted) = feed.unlisted(model.connected) {
        let rule = Rect::from_min_size(rect.min, vec2(rect.width(), 1.0));
        painter.rect_filled(snapped(ui, rule), CornerRadius::ZERO, palette.line_soft);
        none(ui, rect, &unlisted.said(&*speech), palette);
        return;
    }
    let rows = rows_of(state);
    let mut controls = Vec::new();
    let mut scroll = state.strip.scroll;
    let pressed = log_lines::show(
        ui,
        ui.scope_id().with("strip-line"),
        rect,
        &Lines {
            rows: &rows,
            picked: None,
            look: Look::Flush,
            pinned: true,
            says: Some(speech.log_strip_lines()),
        },
        &mut scroll,
        &mut None,
        palette,
        &mut state.focus,
        &mut controls,
    );
    state.strip.scroll = scroll;
    state.strip.controls.extend(controls);
    if let Some(at) = pressed {
        pick(ui, at, state);
    }
}

/// What is said where the list would be: in the ink of a note, on
/// the line the list would begin on, under the hairline the list would
/// have, 6 px and 14 px in.
fn none(ui: &Ui, rect: Rect, said: &str, palette: &Palette) {
    let painter = ui.painter();
    let line = line_height(size::TEXT);
    let mut y = rect.min.y + 1.0 + look::SPACE[2];
    for row in wrapped(
        painter,
        said,
        Face::Body,
        size::TEXT,
        palette.ink_faint,
        rect.width() - 2.0 * look::SPACE[6],
        0.0,
    ) {
        row.paint_in_line(painter, pos2(rect.min.x + look::SPACE[6], y), line);
        y += line;
    }
}

/// The feed's lines as rows (`sift` in `logs.rs`, with nothing to look for
/// and no target), made again only where the answer or the language
/// changed, and shared rather than copied for the frame.
fn rows_of(state: &mut State) -> Arc<[Row]> {
    let speech = state.speech;
    let Some(feed) = state.strip.feed() else {
        return Arc::from([]);
    };
    let key = (feed.id(), feed.taken(), speech);
    let fresh = state
        .strip
        .rows
        .as_ref()
        .is_none_or(|(id, taken, said, _)| (*id, *taken, *said) != key);
    if fresh {
        let rows = sift(feed.entries(), "", "", &*speech).rows;
        state.strip.rows = Some((key.0, key.1, key.2, Arc::from(rows)));
    }
    state
        .strip
        .rows
        .as_ref()
        .map_or_else(|| Arc::from([]), |(_, _, _, rows)| Arc::clone(rows))
}

// A line was pressed: the log page opens with that line picked, at the
/// level it was listed at. The strip is
/// not drawn on that page, so going there also closes it, and its clock with
/// it.
fn pick(ui: &Ui, at: usize, state: &mut State) {
    let Some(feed) = state.strip.feed() else {
        return;
    };
    let Some(line) = feed.entries().get(at).cloned() else {
        return;
    };
    state.wanted_line = Some(LineWish {
        line,
        level: feed.least(),
    });
    if state.go(Page::Logs) {
        state.focus.land(ui, Landing::Title);
    }
}

#[cfg(test)]
mod tests {
    use super::super::strip::HEAD_HEIGHT;
    use super::*;

    /// How high the strip's head and hairline are, as drawn here.
    fn apparatus() -> f32 {
        GRIP + HEAD + 1.0
    }

    #[test]
    fn the_head_is_the_height_the_strip_reckons_with() {
        #[expect(clippy::cast_precision_loss, reason = "a few points")]
        let reckoned = HEAD_HEIGHT as f32;
        assert!((apparatus() - reckoned).abs() < f32::EPSILON);
    }
}

#[cfg(test)]
#[cfg(feature = "mock")]
mod pressed {
    //! The strip in the window against the made-up service, 1240 by 760
    //! (`testing.rs`): opened and closed, asking and resting, dragged, its
    //! lines pressed, and what a screen reader is told of it.

    use egui::accesskit::Role;
    use egui::{Event, Modifiers, PointerButton};
    use hwcockpit_ipc::LogEntry;

    use super::*;
    use crate::logs::Level;
    use crate::preferences::{LogStrip, Preferences};
    use crate::shell::strip::LEAST_HEIGHT;
    use crate::testing::{CTRL, Opening, Widget, Window};

    /// The window as `ui.json` left the strip.
    fn window(strip: Option<LogStrip>) -> Window {
        Opening {
            preferences: Preferences {
                log_strip: strip,
                ..Preferences::default()
            },
            ..Opening::default()
        }
        .open()
    }

    /// The same, in English.
    fn english(strip: Option<LogStrip>) -> Window {
        Opening {
            preferences: Preferences {
                log_strip: strip,
                ..Preferences::default()
            },
            ..Opening::default()
        }
        .english()
        .open()
    }

    /// Ctrl+J pressed and let go.
    fn ctrl_j(window: &mut Window) {
        window.ctrl(Key::J);
    }

    /// The asks the strip made, answered with `lines` lines, the oldest
    /// first, a second apart.
    fn answer(window: &mut Window, lines: usize) -> usize {
        let asks = window.state.strip.take_asks();
        for ask in &asks {
            let entries = (0..lines)
                .map(|at| LogEntry {
                    at: 1000 * u64::try_from(at).unwrap_or(0),
                    level: "info".to_owned(),
                    target: "hwcockpitd".to_owned(),
                    message: format!("line {at}"),
                    code: None,
                    fields: String::new(),
                })
                .collect();
            let connected = window.model.connected;
            window.state.strip.landed(*ask, Some(entries), connected);
        }
        asks.len()
    }

    fn open(window: &Window) -> bool {
        window.state.strip.open(window.state.route.page())
    }

    /// egui's clock put `later` seconds past `from`, a frame there and one
    /// at every tenth of a second on the way, as the strip's clock is read.
    fn at(window: &mut Window, from: f64, later: f64) {
        let mut now = window.time();
        while now + 0.1 < from + later {
            now += 0.1;
            window.leap_to(now);
        }
        window.leap_to(from + later);
    }

    const STORED_OPEN: LogStrip = LogStrip {
        open: true,
        height: None,
        follow: false,
    };

    /// The strip's button in the status bar.
    const BUTTON: &str = "Protokoll (Strg+J)";

    /// What is read inside the strip, in order.
    fn inside(window: &Window) -> Vec<Widget> {
        let inside = window.under(Role::Region, window.state.speech.log_strip());
        assert!(!inside.is_empty(), "the strip holds what is drawn in it");
        inside
    }

    /// A full buffer's rows are made once for
    /// an answer and shared with every frame after it, not copied for each;
    /// a new answer makes them anew.
    #[test]
    fn a_full_buffer_s_rows_are_shared_with_the_frames_not_copied() {
        let mut window = window(Some(STORED_OPEN));
        let full = usize::try_from(crate::logs::feed::LINES).unwrap_or(500);
        assert_eq!(answer(&mut window, full), 1);
        window.run(2);
        let first = rows_of(&mut window.state);
        assert_eq!(first.len(), full);
        window.run(2);
        let again = rows_of(&mut window.state);
        assert!(Arc::ptr_eq(&first, &again), "the same rows, not a copy");
        if let Some(feed) = window.state.strip.feed_mut() {
            feed.reload();
        }
        assert_eq!(answer(&mut window, full), 1);
        let anew = rows_of(&mut window.state);
        assert!(!Arc::ptr_eq(&first, &anew), "made anew for a new answer");
        assert_eq!(&*first, &*anew, "out of the same lines");
    }

    /// A line's name for a screen reader is
    /// written where one asked for the tree, and only there - every line of
    /// the strip a button named by it.
    #[test]
    fn a_line_is_named_where_a_screen_reader_asks_and_only_there() {
        let mut window = window(Some(STORED_OPEN));
        assert_eq!(answer(&mut window, 3), 1);
        window.run(2);
        let named: Vec<String> = inside(&window)
            .into_iter()
            .filter(|widget| widget.role == Role::Button && widget.name.contains("line "))
            .map(|widget| widget.name)
            .collect();
        assert_eq!(named.len(), 3, "{named:?}");
        assert!(named[2].ends_with("line 2"), "{named:?}");
        // Without a screen reader, the passes that draw the lines write no
        // name for any of them.
        let written = || log_lines::NAMED.with(std::cell::Cell::get);
        let ctx = window.ctx().clone();
        ctx.disable_accesskit();
        let before = written();
        window.run(3);
        assert_eq!(written(), before, "no name written without a reader");
        ctx.enable_accesskit();
        let before = written();
        window.run(1);
        assert!(written() >= before + 3, "one for every line again");
    }

    #[test]
    fn closed_it_asks_nothing_and_its_key_opens_it_and_closes_it_again() {
        let mut window = window(None);
        assert!(!open(&window));
        assert_eq!(answer(&mut window, 1), 0);
        window.frame(vec![
            Event::ModifiersChanged(CTRL),
            Event::Key {
                key: Key::J,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: CTRL,
            },
        ]);
        assert!(open(&window));
        assert_eq!(answer(&mut window, 1), 1, "one ask as it opens");
        // Held down, the key comes again as its repeat, and does nothing.
        window.frame(vec![Event::Key {
            key: Key::J,
            physical_key: None,
            pressed: true,
            repeat: true,
            modifiers: CTRL,
        }]);
        assert!(open(&window));
        assert_eq!(answer(&mut window, 1), 0);
        window.frame(vec![
            Event::Key {
                key: Key::J,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: CTRL,
            },
            Event::ModifiersChanged(Modifiers::NONE),
        ]);
        ctrl_j(&mut window);
        assert!(!open(&window));
        assert_eq!(
            window.state.take_kept().last(),
            Some(&crate::shell::state::Keep::LogStrip(LogStrip {
                open: false,
                height: None,
                follow: false,
            }))
        );
    }

    #[test]
    fn the_status_bar_s_button_opens_it_and_closes_it() {
        let mut window = window(None);
        // The button's right end is the bar's, 14 px in.
        window.press_at(pos2(1218.0, 745.0));
        assert!(open(&window));
        window.press_at(pos2(1218.0, 745.0));
        assert!(!open(&window));
    }

    /// Following, it asks every two seconds while it is open, and nothing
    /// once it closes - whichever way it closes (ADR-0126 asks for that to
    /// be tested, not believed).
    #[test]
    fn closing_it_stops_the_asking() {
        let follows = LogStrip {
            follow: true,
            ..STORED_OPEN
        };
        let closings: [fn(&mut Window); 4] = [
            ctrl_j,
            |window| {
                window.state.go(Page::Logs);
                window.run(1);
            },
            |window| window.resize(1240.0, 480.0),
            // "Schließen" in its own head, 14 px in from the right.
            |window| window.press_at(pos2(1218.0, 730.0 - 161.0 + 8.0 + 13.0)),
        ];
        for close in closings {
            let mut window = window(Some(follows));
            let from = window.time();
            assert_eq!(answer(&mut window, 3), 1);
            at(&mut window, from, 2.5);
            assert_eq!(answer(&mut window, 3), 1, "a turn two seconds on");
            close(&mut window);
            assert!(
                window.state.strip.feed().is_none(),
                "the clock went with it"
            );
            for second in 3..10 {
                window.leap_to(from + f64::from(second));
                assert_eq!(answer(&mut window, 3), 0);
            }
        }
    }

    #[test]
    fn minimised_it_asks_nothing_and_once_when_shown_again() {
        let mut window = window(Some(LogStrip {
            follow: true,
            ..STORED_OPEN
        }));
        let from = window.time();
        answer(&mut window, 3);
        window.minimise(true);
        for second in 1..=7 {
            window.leap_to(from + f64::from(second));
            assert_eq!(answer(&mut window, 3), 0);
        }
        window.minimise(false);
        window.leap_to(from + 7.5);
        assert_eq!(answer(&mut window, 3), 1, "the one owed ask");
    }

    #[test]
    fn the_separator_moves_by_a_line_on_its_arrows_and_to_its_bounds() {
        let mut window = window(Some(STORED_OPEN));
        let grip = window.state.strip.controls[0];
        window.ctx().memory_mut(|memory| memory.request_focus(grip));
        window.run(1);
        window.key(Key::ArrowUp);
        assert_eq!(window.state.strip.drawn(), 161 + 24);
        window.frame(vec![
            Event::Key {
                key: Key::ArrowDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
            Event::Key {
                key: Key::ArrowDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
        ]);
        assert_eq!(window.state.strip.drawn(), 161 - 24, "one step a frame");
        window.key(Key::End);
        assert_eq!(window.state.strip.drawn(), 304);
        window.key(Key::Home);
        assert_eq!(window.state.strip.drawn(), 137);
        // With a modifier the key is somebody else's.
        window.key_with(Modifiers::SHIFT, Key::End);
        assert_eq!(window.state.strip.drawn(), 137);
        // Stored once it has stood still.
        let now = window.time();
        window.leap_to(now + 1.0);
        assert!(
            window
                .state
                .take_kept()
                .contains(&crate::shell::state::Keep::LogStrip(LogStrip {
                    height: Some(137),
                    ..STORED_OPEN
                }))
        );
    }

    #[test]
    fn the_separator_is_dragged_as_far_as_the_pointer_went_up_and_to_its_bounds() {
        let mut window = window(Some(STORED_OPEN));
        let grip = pos2(700.0, 730.0 - 161.0 + 3.0);
        let button = |at, pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        window.frame(vec![Event::PointerMoved(grip), button(grip, true)]);
        for step in 1..=6u8 {
            let at = grip - vec2(0.0, 8.0 * f32::from(step));
            window.frame(vec![Event::PointerMoved(at)]);
        }
        assert_eq!(window.state.strip.drawn(), 161 + 48);
        // Past the bound, under the pointer, it stops there.
        window.frame(vec![Event::PointerMoved(pos2(700.0, 60.0))]);
        assert_eq!(window.state.strip.drawn(), 304);
        window.frame(vec![button(pos2(700.0, 60.0), false)]);
        // Let go, moving the pointer moves nothing.
        window.frame(vec![Event::PointerMoved(pos2(700.0, 500.0))]);
        assert_eq!(window.state.strip.drawn(), 304);
    }

    /// "a press on the separator that does not move switches between the
    /// default height and the largest" (WCAG 2.2, 2.5.7; no probe of the
    /// pointer's ways is built, so this holds it): a press of the pointer
    /// that stays where it was taken - to the largest, stored once it has
    /// stood still, and back; one that travels three points is a drag of
    /// three points and switches nothing; Enter and Space with the keyboard
    /// on the separator and a screen reader's press switch as the pointer's
    /// does; and the separator's description says so.
    #[test]
    fn a_press_on_the_separator_switches_between_its_default_and_its_largest_height() {
        use egui_kittest::kittest::Queryable;

        let mut window = window(Some(STORED_OPEN));
        let button = |at, pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        // The separator, 3 points under the strip's top at this height.
        let grip = |height: f32| pos2(700.0, 730.0 - height + 3.0);
        let _ = window.state.take_kept();
        window.frame(vec![
            Event::PointerMoved(grip(161.0)),
            button(grip(161.0), true),
        ]);
        window.frame(vec![button(grip(161.0), false)]);
        assert_eq!(window.state.strip.drawn(), 304);
        let now = window.time();
        window.leap_to(now + 1.0);
        assert!(
            window
                .state
                .take_kept()
                .contains(&crate::shell::state::Keep::LogStrip(LogStrip {
                    height: Some(304),
                    ..STORED_OPEN
                }))
        );
        window.frame(vec![
            Event::PointerMoved(grip(304.0)),
            button(grip(304.0), true),
        ]);
        window.frame(vec![button(grip(304.0), false)]);
        assert_eq!(window.state.strip.drawn(), 161);
        // Three points up and let go, once the separator is drawn where the
        // strip's top is now: still a click to egui, and a drag of three
        // points here.
        window.run(1);
        let from = grip(161.0);
        window.frame(vec![Event::PointerMoved(from), button(from, true)]);
        window.frame(vec![Event::PointerMoved(from - vec2(0.0, 3.0))]);
        window.frame(vec![button(from - vec2(0.0, 3.0), false)]);
        assert_eq!(window.state.strip.drawn(), 164);

        let speech = window.state.speech;
        let separator = window.find(Role::Splitter, speech.log_strip_height());
        assert_eq!(
            separator.description.as_deref(),
            Some(speech.log_strip_press())
        );
        let id = window.state.strip.controls[0];
        window.ctx().memory_mut(|memory| memory.request_focus(id));
        window.run(1);
        window.key(Key::Enter);
        assert_eq!(window.state.strip.drawn(), 304);
        window.key(Key::Space);
        assert_eq!(window.state.strip.drawn(), 161);
        window
            .get_by_role_and_label(Role::Splitter, speech.log_strip_height())
            .click_accesskit();
        window.step();
        assert_eq!(window.state.strip.drawn(), 304);
    }

    #[test]
    fn closed_round_the_keyboard_it_hands_the_keyboard_to_its_button() {
        let mut window = window(Some(STORED_OPEN));
        let inside = window.state.strip.controls.clone();
        window
            .ctx()
            .memory_mut(|memory| memory.request_focus(inside[0]));
        window.run(1);
        ctrl_j(&mut window);
        window.run(1);
        let focused = window.ctx().memory(egui::Memory::focused);
        assert!(
            focused.is_some_and(|id| !inside.contains(&id)),
            "{focused:?}"
        );
        assert_eq!(
            window.focused().map(|widget| widget.name).as_deref(),
            Some(BUTTON)
        );
        // Opened by the key, the keyboard stays where it was.
        ctrl_j(&mut window);
        window.run(1);
        assert_eq!(window.ctx().memory(egui::Memory::focused), focused);
    }

    #[test]
    fn a_line_pressed_opens_the_log_page_with_the_line_and_the_level() {
        let mut window = window(Some(STORED_OPEN));
        answer(&mut window, 2);
        window.run(1);
        // The first row, under the head and the hairline.
        window.press_at(pos2(700.0, 730.0 - 161.0 + 41.0 + 12.0));
        assert_eq!(window.state.route.page(), Page::Logs);
        assert!(!open(&window));
        // The page took the wish as it stood, and waits for the line in its
        // own answer, asked at the strip's level.
        assert_eq!(window.state.wanted_line, None);
        let line = window.state.logs.wanted().expect("a line on its way");
        assert_eq!(line.message, "line 0");
        assert_eq!(window.state.logs.least(), Some(Level::Info));
    }

    #[test]
    fn where_there_are_no_lines_it_says_why() {
        let mut window = window(Some(STORED_OPEN));
        let feed = window.state.strip.feed().expect("a feed");
        assert_eq!(
            feed.unlisted(true),
            Some(crate::logs::feed::Unlisted::Loading)
        );
        answer(&mut window, 0);
        window.run(1);
        assert_eq!(
            window
                .state
                .strip
                .feed()
                .and_then(|feed| feed.unlisted(true)),
            Some(crate::logs::feed::Unlisted::Empty)
        );
    }

    // The strip's own cases.

    /// "draws the list and nothing of the page's apparatus": the level, the
    /// switch, a way to ask once, the way to the page, a way to close and
    /// the lines - not the search, not the recording level, not the column
    /// with one line whole.
    #[test]
    fn it_draws_the_list_and_nothing_of_the_page_s_apparatus() {
        let mut window = window(Some(STORED_OPEN));
        answer(&mut window, 2);
        window.run(1);
        let speech = window.state.speech;
        let named: Vec<String> = inside(&window)
            .into_iter()
            .map(|widget| widget.name)
            .collect();
        for word in [
            speech.log_follow(),
            speech.log_reload(),
            speech.log_strip_to_page(),
            speech.close(),
        ] {
            assert!(named.iter().any(|name| name == word), "{word}: {named:?}");
        }
        assert!(
            named.iter().any(|name| name.contains("line 1")),
            "{named:?}"
        );
        for word in [speech.log_search(), speech.log_recording()] {
            assert!(!named.iter().any(|name| name == word), "{word}");
        }
        assert!(!window.texts().iter().any(|text| text == speech.log_pick()));
        // The level is a choice of its own, one option a level.
        let level = inside(&window)
            .into_iter()
            .filter(|widget| widget.role == Role::RadioButton)
            .count();
        assert!(level >= 2, "{named:?}");
    }

    /// "is named, and carries a heading under the page's own": one region
    /// named so, a heading of the second level inside it.
    #[test]
    fn it_is_named_and_carries_a_heading_under_the_page_s_own() {
        let window = window(Some(STORED_OPEN));
        let speech = window.state.speech;
        let regions: Vec<Widget> = window
            .find_all(Role::Region)
            .into_iter()
            .filter(|region| region.name == speech.log_strip())
            .collect();
        assert_eq!(regions.len(), 1);
        let heading = inside(&window)
            .into_iter()
            .find(|widget| widget.role == Role::Heading)
            .unwrap_or_else(|| panic!("a heading in the strip"));
        assert_eq!(heading.name, speech.logs_page());
        assert_eq!(heading.level, Some(2));
        // Gone from the screen in a narrow strip, and still read.
        let mut narrow = window_narrow();
        narrow.run(1);
        let heading = narrow
            .find_all(Role::Heading)
            .into_iter()
            .find(|heading| heading.level == Some(2) && heading.name == speech.logs_page());
        assert!(heading.is_some());
    }

    /// The strip open in a window whose strip is narrower than its row's
    /// name leaves room for: 700 wide, the side bar folded by itself.
    fn window_narrow() -> Window {
        Opening {
            preferences: Preferences {
                log_strip: Some(STORED_OPEN),
                ..Preferences::default()
            },
            ..Opening::default()
        }
        .size(760.0, 700.0)
        .open()
    }

    /// "lists the lines oldest first, so that the newest stands at the
    /// lower edge", in a list named for what a press on a line does.
    #[test]
    fn it_lists_the_lines_oldest_first() {
        let mut window = window(Some(STORED_OPEN));
        answer(&mut window, 2);
        window.run(1);
        let lines: Vec<Widget> = inside(&window)
            .into_iter()
            .filter(|widget| widget.role == Role::Button && widget.name.contains("line "))
            .collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].name.contains("line 0"));
        assert!(lines[1].name.contains("line 1"));
        assert!(lines[0].rect.min.y < lines[1].rect.min.y);
        let list = window.find(Role::List, window.state.speech.log_strip_lines());
        assert!(list.rect.contains_rect(lines[1].rect));
    }

    /// A line's fields stand after its message, on its line and in the ink
    /// of its source, and its button is named by them as well: the made-up
    /// service's newest line at `info`, the slow answer of NVAPI.
    #[test]
    fn a_line_s_fields_stand_after_its_message() {
        let mut window = window(Some(STORED_OPEN));
        let _ = window.answer_from_mock();
        window.run(2);
        let drawn = window.drawn();
        let text = |said: &str| {
            drawn
                .iter()
                .rfind(|drawn| drawn.text.as_deref() == Some(said))
                .unwrap_or_else(|| panic!("{said} drawn"))
        };
        let (source, message, fields) = (
            text("hwcockpitd::nvidia"),
            text("NVAPI answered slowly"),
            text("ms=840"),
        );
        assert!((source.boxed.center().y - message.boxed.center().y).abs() < 0.5);
        assert!(
            fields.boxed.min.x >= message.boxed.max.x + 9.5,
            "{fields:?} after {message:?}"
        );
        assert!((fields.boxed.center().y - message.boxed.center().y).abs() < 0.5);
        assert_eq!(fields.ink, source.ink);
        assert_ne!(fields.ink, message.ink);
        assert!(
            inside(&window)
                .iter()
                .any(|widget| widget.role == Role::Button
                    && widget.name.ends_with("NVAPI answered slowly ms=840")),
            "the line's button"
        );
    }

    /// "has a plain link to the page in its head".
    #[test]
    fn it_has_a_plain_link_to_the_page_in_its_head() {
        let mut window = window(Some(STORED_OPEN));
        let link = window.find(Role::Link, window.state.speech.log_strip_to_page());
        let grip = window.find(Role::Splitter, window.state.speech.log_strip_height());
        assert!(link.rect.min.y > grip.rect.min.y);
        assert!(link.rect.max.y < grip.rect.min.y + 41.0 + 1.0);
        window.press_at(link.rect.center());
        assert_eq!(window.state.route.page(), Page::Logs);
    }

    /// "is a separator that takes the focus and says its value and its
    /// bounds", the first control in the strip. (What it changes is not
    /// told here: AccessKit's relation is set by no node of the window.)
    #[test]
    fn the_separator_takes_the_focus_and_says_its_value_and_bounds() {
        let mut window = window(Some(LogStrip {
            height: Some(185),
            ..STORED_OPEN
        }));
        let speech = window.state.speech;
        // The first control: texts of the page scrolled out of sight under
        // the strip are put into it by where their box is seen through
        // (`Spot::place` in `access.rs`), which is no control.
        let first = inside(&window)
            .into_iter()
            .find(|widget| widget.role != Role::Label)
            .unwrap_or_else(|| panic!("something in the strip"));
        assert_eq!(first.role, Role::Splitter);
        assert_eq!(first.name, speech.log_strip_height());
        assert_eq!(first.number, Some(185.0));
        assert_eq!(
            first.range,
            (
                Some(f64::from(LEAST_HEIGHT)),
                Some(f64::from(window.state.strip.most()))
            )
        );
        let grip = window.state.strip.controls[0];
        window.ctx().memory_mut(|memory| memory.request_focus(grip));
        window.run(1);
        let focused = window.focused().unwrap_or_else(|| panic!("focused"));
        assert_eq!(focused.role, Role::Splitter);
    }

    /// "stays on the button that opened the strip".
    #[test]
    fn the_keyboard_stays_on_the_button_that_opened_the_strip() {
        let mut window = window(None);
        for _ in 0..6 {
            if window.focused().is_some_and(|widget| widget.name == BUTTON) {
                break;
            }
            window.key_with(Modifiers::SHIFT, Key::Tab);
        }
        window.press(Role::Button, BUTTON);
        window.run(1);
        assert!(open(&window));
        assert_eq!(
            window.focused().map(|widget| widget.name).as_deref(),
            Some(BUTTON)
        );
    }

    /// "stays where it was when the key closes the strip from the page";
    /// "stays where it was, where it was not in the strip".
    #[test]
    fn the_keyboard_stays_where_it_was_when_the_key_closes_the_strip_from_the_page() {
        let mut window = window(Some(STORED_OPEN));
        window.key(Key::Tab);
        window.key(Key::Tab);
        let before = window.focused().map(|widget| widget.name);
        assert_eq!(before.as_deref(), Some("Suchen oder Befehl …"));
        ctrl_j(&mut window);
        window.run(1);
        assert!(!open(&window));
        assert_eq!(window.focused().map(|widget| widget.name), before);
    }

    /// "Names its button with the English
    /// word and key".
    #[test]
    fn in_english_the_button_is_named_with_the_english_word_and_key() {
        let window = english(None);
        let button = window.find(Role::Button, "Log (Ctrl+J)");
        assert!(window.texts().iter().any(|text| text == "Log"));
        assert!(button.rect.min.y > 700.0);
    }

    /// "says what a press does in its tip", reached with the keyboard.
    #[test]
    fn in_english_the_tip_says_what_a_press_does() {
        let mut window = english(None);
        for _ in 0..6 {
            if window
                .focused()
                .is_some_and(|widget| widget.name == "Log (Ctrl+J)")
            {
                break;
            }
            window.key_with(Modifiers::SHIFT, Key::Tab);
        }
        window.run(5);
        assert!(
            window
                .texts()
                .iter()
                .any(|text| text == "Show the log under the page (Ctrl+J)")
        );
    }

    // Ctrl+J.

    /// "is the key the button says it is": the word the button says,
    /// taken apart and pressed.
    #[test]
    fn ctrl_j_is_the_key_the_button_says_it_is() {
        let mut window = window(None);
        let said = window.state.speech.log_strip_key();
        assert_eq!(said, "Strg+J");
        let parts: Vec<&str> = said.split('+').collect();
        let key = parts
            .last()
            .and_then(|letter| Key::from_name(letter))
            .unwrap_or_else(|| panic!("{said} ends in a key"));
        let modifiers = Modifiers {
            ctrl: parts.contains(&"Strg"),
            command: parts.contains(&"Strg"),
            shift: parts.contains(&"Umschalt"),
            alt: parts.contains(&"Alt"),
            ..Modifiers::NONE
        };
        window.key_with(modifiers, key);
        assert!(open(&window));
    }

    /// "leaves the key alone with %s": Alt or Shift held as well, no Ctrl
    /// at all, another letter. (A key held down is
    /// `closed_it_asks_nothing_and_its_key_opens_it_and_closes_it_again`.)
    #[test]
    fn ctrl_j_is_left_alone_with_anything_else_held_or_another_letter() {
        let presses = [
            ("Alt held as well", CTRL | Modifiers::ALT, Key::J),
            ("Shift held as well", CTRL | Modifiers::SHIFT, Key::J),
            ("no Ctrl at all", Modifiers::NONE, Key::J),
            ("another letter", CTRL, Key::B),
        ];
        for (what, modifiers, key) in presses {
            let mut window = window(None);
            let _ = window.state.take_kept();
            window.key_with(modifiers, key);
            assert!(!open(&window), "{what}");
            assert!(
                !window
                    .state
                    .take_kept()
                    .iter()
                    .any(|kept| matches!(kept, crate::shell::state::Keep::LogStrip(_))),
                "{what}"
            );
        }
    }

    /// "rests where the window is too small for a strip": nothing chosen,
    /// nothing written.
    #[test]
    fn ctrl_j_rests_where_the_window_is_too_small_for_a_strip() {
        let mut window = Opening::default().size(1240.0, 480.0).open();
        let _ = window.state.take_kept();
        ctrl_j(&mut window);
        window.resize(1240.0, 760.0);
        assert!(!open(&window));
        assert!(
            !window
                .state
                .take_kept()
                .iter()
                .any(|kept| matches!(kept, crate::shell::state::Keep::LogStrip(_)))
        );
    }

    /// "rests on the log page, and closes nothing there either": the strip
    /// comes back as it was on the next page.
    #[test]
    fn ctrl_j_rests_on_the_log_page_and_closes_nothing_there() {
        let mut window = window(Some(STORED_OPEN));
        window.state.go(Page::Logs);
        window.run(1);
        let _ = window.state.take_kept();
        ctrl_j(&mut window);
        assert!(
            !window
                .state
                .take_kept()
                .iter()
                .any(|kept| matches!(kept, crate::shell::state::Keep::LogStrip(_)))
        );
        window.state.go(Page::Overview);
        window.run(1);
        assert!(open(&window));
    }
}

/// The strip on the window against the made-up
/// service (`testing.rs`), the cases no test of [`pressed`] held: the list
/// kept where it was scrolled to, the keyboard's walk through the strip's
/// head, its name in a wide window, and what the status bar keeps beside
/// its button as the window narrows. The asks for lines are answered by
/// hand, as [`pressed`] answers them (`answer`).
#[cfg(test)]
#[cfg(feature = "mock")]
mod drawn {
    use egui::accesskit::Role;
    use egui::{Modifiers, Rect, vec2};
    use egui_kittest::kittest::Queryable;
    use hwcockpit_ipc::LogEntry;

    use super::*;
    use crate::preferences::{LogStrip, Preferences};
    use crate::testing::{Opening, Widget, Window};

    /// The strip's button in the status bar.
    const BUTTON: &str = "Protokoll (Strg+J)";

    const OPEN: LogStrip = LogStrip {
        open: true,
        height: None,
        follow: false,
    };

    /// The window with the strip open, as `ui.json` left it.
    fn window_at(width: f32, height: f32) -> Window {
        Opening {
            preferences: Preferences {
                log_strip: Some(OPEN),
                ..Preferences::default()
            },
            ..Opening::default()
        }
        .size(width, height)
        .open()
    }

    /// The asks the strip made, answered with `lines` lines, the oldest
    /// first, a second apart; a frame that draws them.
    fn answer(window: &mut Window, lines: usize) {
        for ask in window.state.strip.take_asks() {
            let entries = (0..lines)
                .map(|at| LogEntry {
                    at: 1000 * u64::try_from(at).unwrap_or(0),
                    level: "info".to_owned(),
                    target: "hwcockpitd".to_owned(),
                    message: format!("line {at}"),
                    code: None,
                    fields: String::new(),
                })
                .collect();
            let connected = window.model.connected;
            window.state.strip.landed(ask, Some(entries), connected);
        }
        window.run(2);
    }

    /// The list's box, and the lines drawn inside it, top to bottom.
    fn lines(window: &Window) -> (Rect, Vec<Widget>) {
        let list = window
            .find(Role::List, window.state.speech.log_strip_lines())
            .rect;
        let lines = window
            .find_all(Role::Button)
            .into_iter()
            .filter(|line| line.name.contains("line ") && list.intersects(line.rect))
            .collect();
        (list, lines)
    }

    /// The line at the top of the list and the one at its foot.
    fn ends(window: &Window) -> (String, String) {
        let (list, lines) = lines(window);
        let seen: Vec<&Widget> = lines
            .iter()
            .filter(|line| list.contains(line.rect.center()))
            .collect();
        let name = |line: Option<&&Widget>| line.map(|line| line.name.clone()).unwrap_or_default();
        (name(seen.first()), name(seen.last()))
    }

    /// "the list stays where a reader scrolled it to, and follows again
    /// from its end": scrolled up to its first line, more lines asked for
    /// with "Neu laden" leave that line where it was; scrolled back to its
    /// end, the next lines are followed, the newest at the foot.
    #[test]
    fn the_list_stays_where_it_was_scrolled_and_follows_from_its_end() {
        let mut window = window_at(1240.0, 760.0);
        answer(&mut window, 20);
        assert!(ends(&window).1.contains("line 19"), "{:?}", ends(&window));
        let (list, _) = lines(&window);
        window.wheel(list.center(), vec2(0.0, 2000.0));
        window.run(4);
        let (top, _) = ends(&window);
        assert!(top.contains("line 0"), "{top}");
        let held = lines(&window).1[0].rect;

        let reload = window.state.speech.log_reload();
        window.press(Role::Button, reload);
        answer(&mut window, 23);
        assert!(ends(&window).0.contains("line 0"));
        assert_eq!(lines(&window).1[0].rect, held, "the line under the eye");

        window.wheel(list.center(), vec2(0.0, -4000.0));
        window.run(4);
        assert!(ends(&window).1.contains("line 22"), "{:?}", ends(&window));
        window.press(Role::Button, reload);
        answer(&mut window, 26);
        window.run(4);
        assert!(ends(&window).1.contains("line 25"), "{:?}", ends(&window));
    }

    /// The name and the role of what has the keyboard.
    fn at(window: &Window) -> Option<(Role, String)> {
        window.focused().map(|widget| (widget.role, widget.name))
    }

    /// "the strip's own button closes it, and the keyboard goes to the
    /// button in the status bar": from its edge Tab walks the level - one
    /// stop for the four -, the switch to follow and its mark, "Neu laden",
    /// the way to the page, "Schließen" and the lines; Shift+Tab from the
    /// edge is in the page; Enter on "Schließen" closes the strip with the
    /// keyboard on the status bar's button, which says it is closed.
    #[test]
    fn its_own_button_closes_it_and_the_keyboard_goes_to_the_status_bar() {
        let mut window = window_at(1240.0, 760.0);
        answer(&mut window, 3);
        let speech = window.state.speech;
        let grip = speech.log_strip_height();
        window.get_by_role_and_label(Role::Splitter, grip).focus();
        window.step();
        assert_eq!(at(&window), Some((Role::Splitter, grip.to_owned())));
        window.key(Key::Tab);
        let level = window
            .focused()
            .unwrap_or_else(|| panic!("the keyboard on the level"));
        assert_eq!(level.role, Role::RadioButton, "{level:?}");
        window.key(Key::Tab);
        assert_eq!(
            at(&window),
            Some((Role::CheckBox, speech.log_follow().to_owned()))
        );
        window.key(Key::Tab);
        let mark = window
            .focused()
            .unwrap_or_else(|| panic!("the keyboard on the switch's mark"));
        assert_eq!(mark.role, Role::Button, "{mark:?}");
        window.key(Key::Tab);
        assert_eq!(
            at(&window),
            Some((Role::Button, speech.log_reload().to_owned()))
        );
        window.key(Key::Tab);
        assert_eq!(
            at(&window),
            Some((Role::Link, speech.log_strip_to_page().to_owned()))
        );
        window.key(Key::Tab);
        assert_eq!(at(&window), Some((Role::Button, speech.close().to_owned())));
        window.key(Key::Tab);
        let line = window
            .focused()
            .unwrap_or_else(|| panic!("the keyboard on a line"));
        assert!(line.name.contains("line 0"), "{line:?}");

        window.get_by_role_and_label(Role::Splitter, grip).focus();
        window.step();
        window.key_with(Modifiers::SHIFT, Key::Tab);
        let before = window
            .focused()
            .unwrap_or_else(|| panic!("the keyboard in the page"));
        assert!(window.under(Role::Main, "").contains(&before), "{before:?}");

        // Back to "Schließen" the way it came, from the edge.
        window.get_by_role_and_label(Role::Splitter, grip).focus();
        window.step();
        for _ in 0..6 {
            window.key(Key::Tab);
        }
        assert_eq!(at(&window), Some((Role::Button, speech.close().to_owned())));
        window.key(Key::Enter);
        window.run(1);
        assert!(window.try_find(Role::Region, speech.log_strip()).is_none());
        let button = window.find(Role::Button, BUTTON);
        assert!(button.focused, "{:?}", at(&window));
        assert_eq!(button.expanded, Some(false));
    }

    /// "in a window wide enough the strip's head says its name": its heading
    /// is painted in its head, in capitals as a second-level heading, more
    /// than 40 points wide, where the narrow strip of [`pressed`] reads it
    /// without painting it. (The head's 32 points are the pictures'.)
    #[test]
    fn in_a_wide_window_its_head_says_its_name() {
        let window = window_at(1240.0, 760.0);
        let speech = window.state.speech;
        let strip = window.find(Role::Region, speech.log_strip()).rect;
        let word = speech.logs_page().to_uppercase();
        let name: Vec<Rect> = window
            .painted()
            .into_iter()
            .filter(|(text, rect)| *text == word && strip.contains_rect(*rect))
            .map(|(_, rect)| rect)
            .collect();
        assert_eq!(name.len(), 1, "{name:?}");
        assert!(name[0].width() > 40.0, "{name:?}");
    }

    /// The facts the status bar paints, by their names.
    fn facts(window: &Window) -> Vec<String> {
        let bar = window.find(Role::ContentInfo, "Zustand des Dienstes").rect;
        window
            .painted()
            .into_iter()
            .filter(|(_, rect)| bar.contains_rect(*rect))
            .map(|(text, _)| text)
            .collect()
    }

    /// "the bar keeps its cycles down to 760 px with the strip's button
    /// drawn": at 1240 and 760 the cycles and the running time stand beside
    /// the button; narrower the cycles give way at 740 - and so are not
    /// shown in the least window, 640 px since 2026-11-14 (`LEAST_SIZE` in
    /// `app.rs`), which keeps the running time - and the running time with
    /// them gone at 600, where the control, the profile and the button stay.
    #[test]
    fn the_bar_keeps_its_cycles_down_to_760_beside_the_button() {
        let mut window = Window::open(crate::mock::address::Address::PLAIN);
        let has = |window: &Window, word: &str| facts(window).iter().any(|text| text == word);
        assert!(has(&window, "Zyklen"), "{:?}", facts(&window));
        window.resize(760.0, 760.0);
        assert!(has(&window, "Zyklen"), "{:?}", facts(&window));
        assert!(has(&window, "Laufzeit"));
        window.resize(740.0, 760.0);
        assert!(!has(&window, "Zyklen"), "{:?}", facts(&window));
        assert!(has(&window, "Laufzeit"));
        window.resize(crate::app::LEAST_SIZE.0, crate::app::LEAST_SIZE.1);
        assert!(!has(&window, "Zyklen"), "{:?}", facts(&window));
        assert!(has(&window, "Laufzeit"), "{:?}", facts(&window));
        assert!(window.try_find(Role::Button, BUTTON).is_some());
        window.resize(600.0, 760.0);
        assert!(!has(&window, "Zyklen"));
        assert!(has(&window, "Laufzeit"), "{:?}", facts(&window));
        assert!(has(&window, "Regelung"));
        assert!(has(&window, "Profil"));
        assert!(window.try_find(Role::Button, BUTTON).is_some());
    }
}
