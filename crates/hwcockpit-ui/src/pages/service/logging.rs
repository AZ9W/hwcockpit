// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the service writes: the card "Logs" of its page (ADR-0129): the
//! level of its log, the Windows application
//! log (ADR-0030, ADR-0031, ADR-0034), where the files are, and the two ways
//! to the lines themselves.
//!
//! **Both settings are the service's**, and this window never holds the
//! right to change them: each change goes out through the elevated command
//! line and Windows asks first (`control::Control`, `Errand::LogLevel`,
//! `Errand::EventLog`). A pick waits for its button; a receipt says what was
//! stored, a declined prompt is a warning and keeps the pick, a failure is a
//! failure. The pick is let go once the stored configuration says what was
//! picked - the command line is a session of its own, and this window hears
//! of the change as of any other (`config.changed`).
//!
//! **The foot**: the folder of the log to copy, said as the default where
//! the service has never spoken, and nothing where it said it writes no
//! file; the way to the log's page, and the button that opens the log in
//! the strip under the page where the window offers a strip.
//!
//! Measured on 2026-10-31: the two rows as the
//! settings' rows are, their lists 165.48 by 31 beside the shield's button
//! of 32.30; the foot under a hairline, padded 12 and 14, its sentence and
//! its buttons 8 apart.

use egui::{CursorIcon, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use hwcockpit_config::LogLevel;
use hwcockpit_ipc::SystemInfo;

use crate::components::minor::Minor;
use crate::components::select::{self, Look, Select};
use crate::components::settings_row::{self, Hint, Words as RowWords};
use crate::logs::DEFAULT_LOG_FOLDER;
use crate::look::{Palette, SPACE, mix_oklab, mix_srgb, size};
use crate::requests::{Answer, Errand, Reply};
use crate::shell::access::Told;
use crate::shell::focus::{Landing, Ring, activated};
use crate::shell::icons::{self, Icon};
use crate::shell::route::Page;
use crate::shell::text::{Face, Text, baseline_in, line_height};
use crate::shell::toasts::{ToastKind, Toasts};
use crate::shell::{State, radius, snapped};
use crate::words::Words;

/// Every level there is, from the quietest to the most talkative.
const LEVELS: [LogLevel; 4] = [
    LogLevel::Error,
    LogLevel::Warn,
    LogLevel::Info,
    LogLevel::Debug,
];

/// The shield's button: padded 5 px above and below and 12 px beside, the
/// shield an em of the body, 6 px before its word.
const SHIELD_PAD_Y: f32 = 5.0;
const SHIELD_PAD_X: f32 = SPACE[5];

/// What the card keeps from frame to frame: the picks not stored yet, and
/// whether each is on its way - separate on purpose, as each row asks
/// Windows for itself.
#[derive(Debug, Default)]
pub(super) struct Logging {
    chosen: Option<LogLevel>,
    busy: bool,
    /// Whether `HWCOCKPIT_LOG` decided when the level went out, for the
    /// receipt.
    overridden: bool,
    chosen_event_log: Option<bool>,
    busy_event_log: bool,
}

/// What the card reads of the service.
pub(super) struct Stored<'a> {
    pub(super) info: Option<&'a SystemInfo>,
    pub(super) connected: bool,
    /// The level as stored - the default where the configuration names none
    /// -, absent until the configuration has been read.
    pub(super) level: Option<LogLevel>,
    /// The application log as stored, absent until then.
    pub(super) event_log: Option<bool>,
}

impl Logging {
    /// Whether a change is on its way.
    pub(super) fn busy(&self) -> bool {
        self.busy || self.busy_event_log
    }

    /// A pick the stored setting caught up with leaves nothing to apply, and
    /// is let go: that is what was stored.
    pub(super) fn settle(&mut self, level: Option<LogLevel>, event_log: Option<bool>) {
        if !self.busy && self.chosen.is_some() && self.chosen == level {
            self.chosen = None;
        }
        if !self.busy_event_log
            && self.chosen_event_log.is_some()
            && self.chosen_event_log == event_log
        {
            self.chosen_event_log = None;
        }
    }

    /// Whether the level can be applied: something picked that is not what
    /// is stored, a service to apply it to, and nothing on its way (`ready`).
    pub(super) fn ready(&self, stored: &Stored<'_>) -> bool {
        stored.connected
            && stored.level.is_some()
            && self.chosen.is_some()
            && self.chosen != stored.level
            && !self.busy
    }

    /// The same for the application log.
    pub(super) fn ready_event_log(&self, stored: &Stored<'_>) -> bool {
        stored.connected
            && stored.event_log.is_some()
            && self.chosen_event_log.is_some()
            && self.chosen_event_log != stored.event_log
            && !self.busy_event_log
    }

    /// Takes what came of a change.
    pub(super) fn answered(
        &mut self,
        reply: Reply,
        answer: &Answer,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        match reply {
            Reply::LogLevelSet(level) => {
                self.busy = false;
                match answer {
                    // Stored, and still without effect where the variable
                    // decides: said with the receipt.
                    Ok(_) => {
                        toasts.show(
                            ToastKind::Ok,
                            &words.log_level_changed(level),
                            self.overridden.then(|| words.log_level_overridden()),
                            now,
                        );
                    }
                    // A declined prompt is somebody's answer; the pick stays
                    // either way, so trying again is one click.
                    Err(failure) => {
                        toasts.show(
                            refused_kind(failure.code),
                            words.log_level_not_changed(),
                            Some(&words.log_level_refusal(&failure.code.to_string())),
                            now,
                        );
                    }
                }
            }
            Reply::EventLogSet(on) => {
                self.busy_event_log = false;
                match answer {
                    Ok(_) => {
                        toasts.show(ToastKind::Ok, words.event_log_changed(on), None, now);
                    }
                    Err(failure) => {
                        toasts.show(
                            refused_kind(failure.code),
                            words.event_log_not_changed(),
                            Some(&words.event_log_refusal(&failure.code.to_string())),
                            now,
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

/// A declined prompt is a warning, everything else a failure.
fn refused_kind(code: crate::bridge::FailureCode) -> ToastKind {
    super::refused_kind(code)
}

/// Why a setting cannot be changed right now: without the
/// service there is nobody to store anything, and with the service but
/// without an answer there is nothing to change from.
pub(super) fn refused(connected: bool, read: bool, words: &dyn Words) -> Option<&str> {
    if !connected {
        Some(words.setting_needs_service())
    } else if !read {
        Some(words.setting_not_read())
    } else {
        None
    }
}

/// An elevated control points at the page's one sentence that Windows will ask
/// (`elevation`, said once under the cards), and at the refusal where it cannot
/// be pressed.
pub(super) fn elevated(ui: &Ui, id: Id, refused: Option<&str>, words: &dyn Words) {
    let said: Vec<String> = std::iter::once(words.elevation_why().to_owned())
        .chain(refused.map(str::to_owned))
        .collect();
    crate::shell::access::pointed(ui, id, false, &said);
}

/// The shield's button's size with this word.
fn shield_size(ui: &Ui, word: &str) -> egui::Vec2 {
    let text = Text::new(
        ui.painter(),
        word,
        Face::Body,
        size::BODY,
        0.0,
        egui::Color32::PLACEHOLDER,
    );
    vec2(
        2.0 + 2.0 * SHIELD_PAD_X + size::BODY + SPACE[2] + text.width(),
        2.0 + 2.0 * SHIELD_PAD_Y + line_height(size::BODY),
    )
}

/// The shield's button: tinted with the colour of caution, because a click
/// is followed by Windows asking for an administrator; at 45 % while there
/// is nothing to apply, keeping its focus, and not dimmed
/// while its change is on its way. Says whether it was pressed while it
/// could be.
#[expect(
    clippy::too_many_arguments,
    reason = "its place, its word, its two states and the frame's state"
)]
fn shield(
    ui: &Ui,
    id: Id,
    at: Pos2,
    word: &str,
    ready: bool,
    busy: bool,
    palette: &Palette,
    state: &mut State,
) -> bool {
    let size_of = shield_size(ui, word);
    let rect = Rect::from_min_size(at, size_of);
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(if busy {
            CursorIcon::Progress
        } else if ready {
            CursorIcon::PointingHand
        } else {
            CursorIcon::NotAllowed
        });
    state
        .focus
        .stop(ui, &response, Ring::around(rect, crate::look::RADIUS));
    let off = !ready && !busy;
    Told::button(word).disabled(off || busy).on(ui, &response);

    let faded = |colour| {
        if off {
            mix_srgb(colour, 0.45, palette.bg_panel)
        } else {
            colour
        }
    };
    // 17 % under the pointer and not 20, the edge the warning's 40 % over the
    // card.
    let share = if ready && response.hovered() {
        0.17
    } else {
        0.12
    };
    // In a contrast theme the tint is a background, `Canvas` there, and
    // the edge a border, `CanvasText`; the opacity stays, as the mode forces
    // the colours and leaves the fading.
    let edge = if palette.forced.is_some() {
        palette.ink
    } else {
        mix_srgb(palette.warn, 0.4, palette.bg_panel)
    };
    let boxed = snapped(ui, rect);
    ui.painter().rect_filled(
        boxed,
        radius(crate::look::RADIUS),
        faded(palette.tint(
            mix_oklab(palette.warn, share, palette.bg_panel),
            palette.bg_panel,
        )),
    );
    ui.painter().rect_stroke(
        boxed,
        radius(crate::look::RADIUS),
        Stroke::new(1.0, faded(edge)),
        StrokeKind::Inside,
    );
    let line = line_height(size::BODY);
    let inside = pos2(
        rect.min.x + 1.0 + SHIELD_PAD_X,
        rect.min.y + 1.0 + SHIELD_PAD_Y,
    );
    let glyph = size::BODY;
    icons::paint(
        ui,
        Icon::Shield,
        Rect::from_min_size(
            pos2(inside.x, inside.y + (line - glyph) / 2.0),
            vec2(glyph, glyph),
        ),
        faded(palette.warn),
    );
    Text::new(
        ui.painter(),
        word,
        Face::Body,
        size::BODY,
        0.0,
        faded(palette.warn),
    )
    .paint_in_line(
        ui.painter(),
        pos2(inside.x + glyph + SPACE[2], inside.y),
        line,
    );
    ready && activated(ui, &response, false)
}

/// What a press in the card asks for, carried out once it is drawn.
enum Pressed {
    Copy(String),
    Logs,
    Strip,
}

/// Draws the card from `left` and `top`, `width` wide; says how tall its
/// content came out.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the card's parts in the document's order, and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    logging: &mut Logging,
    stored: &Stored<'_>,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let band = crate::components::panel::ground(ui);
    let (_, head_bottom) = super::head_name(ui, left, top, words.service_logging(), palette);
    crate::components::panel::head(
        ui,
        Some(band),
        left + 1.0,
        width - 2.0,
        top + 1.0,
        head_bottom,
        palette,
    );
    let look_of = Look {
        font: size::BODY,
        behind: Some(palette.bg_panel),
    };
    let apply = words.apply_elevated();
    let waiting = words.waiting_for_windows();
    let mut y = head_bottom + 1.0;
    let mut pressed = None;

    // The level.
    let overridden = stored.info.is_some_and(|info| info.logging.overridden);
    let files = stored
        .info
        .and_then(|info| info.logging.directory.as_deref());
    let no_file = stored.info.is_some() && files.is_none();
    let level_refused = refused(stored.connected, stored.level.is_some(), words);
    let default_tag = words.log_level_default();
    let mut about = vec![
        Hint::of(words.log_level_hint()),
        Hint::of(words.log_level_keeps_events()),
    ];
    if no_file {
        about.push(Hint::of(words.log_no_file()));
    }
    if overridden {
        about.push(Hint::overridden(words.log_level_overridden()));
    }
    let shield_word = if logging.busy { waiting } else { apply };
    let button = shield_size(ui, shield_word);
    let row = settings_row::lay(
        ui,
        left + 1.0,
        y,
        width - 2.0,
        true,
        &RowWords {
            label: words.log_level(),
            tag: Some(&default_tag),
            about: &about,
            below: level_refused,
            more: 0.0,
        },
        button.y,
        palette,
    );
    settings_row::paint(ui, &row, palette);
    let (list, button_at) = settings_row::paired(row.control, select::SETTINGS_HEIGHT, button);
    let names: Vec<String> = LEVELS
        .iter()
        .map(|level| {
            let suffix = if *level == LogLevel::default() {
                words.default_suffix()
            } else {
                ""
            };
            format!("{}{suffix}", words.log_level_name(*level))
        })
        .collect();
    // The pick, else what is stored - and nothing at all while neither is
    // known.
    let shown = logging.chosen.or(stored.level);
    let chosen = shown
        .and_then(|shown| LEVELS.iter().position(|level| *level == shown))
        .unwrap_or(names.len());
    if let Some(picked) = select::show_kept_as(
        ui,
        id.with("level"),
        list,
        &Select {
            names: &names,
            chosen,
            enabled: level_refused.is_none() && !logging.busy,
            groups: &[],
        },
        palette,
        &mut state.focus,
        look_of,
    ) {
        logging.chosen = LEVELS.get(picked).copied();
    }
    let ready = logging.ready(stored);
    let pressed_level = shield(
        ui,
        id.with("apply level"),
        button_at,
        shield_word,
        ready,
        logging.busy,
        palette,
        state,
    );
    // The page's sentence that Windows will ask, and the refusal where
    // there is one, at the button; the list points
    // at its hints and the refusal.
    elevated(ui, id.with("apply level"), level_refused, words);
    crate::shell::access::named(ui, id.with("level"), words.log_level());
    crate::shell::access::pointed(
        ui,
        id.with("level"),
        false,
        &about
            .iter()
            .map(|hint| hint.says.to_owned())
            .chain(level_refused.map(str::to_owned))
            .collect::<Vec<_>>(),
    );
    if pressed_level && let Some(next) = logging.chosen {
        // What goes to Windows is what the receipt names, read once before
        // a wait as long as somebody takes to answer the prompt.
        logging.busy = true;
        logging.overridden = overridden;
        state
            .requests
            .run(Errand::LogLevel(next), Reply::LogLevelSet(next));
    }
    y += row.height;

    // The Windows application log: the badge only while it is off, where
    // the level shows its badge whatever is chosen.
    let event_refused = refused(stored.connected, stored.event_log.is_some(), words);
    let about = [Hint::of(words.event_log_hint())];
    let shield_word = if logging.busy_event_log {
        waiting
    } else {
        apply
    };
    let button = shield_size(ui, shield_word);
    let row = settings_row::lay(
        ui,
        left + 1.0,
        y,
        width - 2.0,
        false,
        &RowWords {
            label: words.event_log(),
            tag: (stored.event_log != Some(true)).then(|| words.event_log_default()),
            about: &about,
            below: event_refused,
            more: 0.0,
        },
        button.y,
        palette,
    );
    settings_row::paint(ui, &row, palette);
    let (list, button_at) = settings_row::paired(row.control, select::SETTINGS_HEIGHT, button);
    let names = [
        words.event_log_name(true).to_owned(),
        format!("{}{}", words.event_log_name(false), words.default_suffix()),
    ];
    let shown = logging.chosen_event_log.or(stored.event_log);
    let chosen = match shown {
        Some(true) => 0,
        Some(false) => 1,
        None => names.len(),
    };
    if let Some(picked) = select::show_kept_as(
        ui,
        id.with("event log"),
        list,
        &Select {
            names: &names,
            chosen,
            enabled: event_refused.is_none() && !logging.busy_event_log,
            groups: &[],
        },
        palette,
        &mut state.focus,
        look_of,
    ) {
        logging.chosen_event_log = Some(picked == 0);
    }
    let ready = logging.ready_event_log(stored);
    let pressed_event_log = shield(
        ui,
        id.with("apply event log"),
        button_at,
        shield_word,
        ready,
        logging.busy_event_log,
        palette,
        state,
    );
    // What the button and the choice point at.
    elevated(ui, id.with("apply event log"), event_refused, words);
    crate::shell::access::named(ui, id.with("event log"), words.event_log());
    crate::shell::access::pointed(
        ui,
        id.with("event log"),
        false,
        &[words.event_log_hint().to_owned()]
            .into_iter()
            .chain(event_refused.map(str::to_owned))
            .collect::<Vec<_>>(),
    );
    if pressed_event_log && let Some(next) = logging.chosen_event_log {
        logging.busy_event_log = true;
        state
            .requests
            .run(Errand::EventLog(next), Reply::EventLogSet(next));
    }
    y += row.height;

    // The foot, under a hairline.
    ui.painter().rect_filled(
        snapped(
            ui,
            Rect::from_min_size(pos2(left + 1.0, y), vec2(width - 2.0, 1.0)),
        ),
        0.0,
        palette.line_soft,
    );
    let inner_left = left + 1.0 + SPACE[6];
    let inner = width - 2.0 - 2.0 * SPACE[6];
    y += 1.0 + SPACE[5];
    let copy = Minor::new(ui.painter(), words.info_copy_path(), palette);
    let where_said = match files {
        Some(directory) => {
            let sentence = words.log_files_in(directory);
            Some(match sentence.split_once(directory) {
                Some((before, after)) => {
                    (before.to_owned(), directory.to_owned(), after.to_owned())
                }
                None => (sentence.clone(), String::new(), String::new()),
            })
        }
        // Where the service has never spoken: the default folder, said as
        // the default, in the shape the connection panel gives the line.
        None if stored.info.is_none() => Some((
            format!("{} ", words.connection_log_default()),
            DEFAULT_LOG_FOLDER.to_owned(),
            String::new(),
        )),
        None => None,
    };
    if let Some((before, path, after)) = &where_said {
        let runs = [
            (before.as_str(), Face::Body),
            (path.as_str(), Face::Mono),
            (after.as_str(), Face::Body),
        ];
        let (bottom, last_right, count) = mixed(ui, &runs, inner_left, y, inner, palette);
        if path.is_empty() {
            y = bottom;
        } else {
            // The button after the sentence on its last line where it fits,
            // on a line of its own 4 px under it otherwise.
            let line = line_height(size::TEXT);
            // A sentence that broke takes the line's whole width.
            let beside =
                count == 1 && last_right + SPACE[3] + copy.width() <= inner_left + inner + 0.01;
            let (button_at, end) = if beside {
                let baseline = bottom - line + baseline_in(Face::Body, size::TEXT, line);
                (
                    pos2(last_right + SPACE[3], baseline - Minor::baseline()),
                    bottom.max(baseline - Minor::baseline() + Minor::height()),
                )
            } else {
                (
                    pos2(inner_left, bottom + SPACE[1]),
                    bottom + SPACE[1] + Minor::height(),
                )
            };
            if copy.show(ui, id.with("copy"), button_at, true, palette, state) {
                pressed = Some(Pressed::Copy(path.clone()));
            }
            y = end;
        }
        y += SPACE[3];
    }
    // The two ways to the lines, side by side.
    let to_page = Minor::new(ui.painter(), words.log_strip_to_page(), palette);
    if to_page.show(
        ui,
        id.with("logs"),
        pos2(inner_left, y),
        true,
        palette,
        state,
    ) {
        pressed = Some(Pressed::Logs);
    }
    if state.strip.offered(Page::Service) {
        let open = state.strip.open(Page::Service);
        let strip = Minor::new(
            ui.painter(),
            if open {
                words.log_strip_hide()
            } else {
                words.log_strip_show()
            },
            palette,
        )
        // It discloses the strip, as the status bar's button for the same
        // strip does.
        .discloses(open)
        .controls(open.then(crate::shell::strip_id));
        if strip.show(
            ui,
            id.with("strip"),
            pos2(inner_left + to_page.width() + SPACE[3], y),
            true,
            palette,
            state,
        ) {
            pressed = Some(Pressed::Strip);
        }
    }
    y += Minor::height();

    match pressed {
        Some(Pressed::Copy(path)) => {
            // Put on the clipboard, and said: egui hears of no refusal, so
            // the receipt follows every copy.
            ui.ctx().copy_text(path);
            let now = ui.input(|input| input.time);
            let said = state.speech.log_copied();
            state.toasts.show(ToastKind::Ok, said, None, now);
        }
        Some(Pressed::Logs) => {
            if state.go(Page::Logs) {
                state.focus.land(ui, Landing::Title);
            }
        }
        Some(Pressed::Strip) => {
            if state.strip.open(Page::Service) {
                state.strip.close_from(ui);
            } else {
                state.strip.toggle();
            }
        }
        None => {}
    }
    y + SPACE[5] + 1.0 - top
}

/// Lays text of two faces out in lines of `width` from `left` and `top`,
/// breaking after spaces, and paints it at `size::TEXT` in `ink_dim`: a
/// sentence with a path in the digits' face. A line that holds both faces is
/// as tall as their boxes on one baseline. Says where the last line ends,
/// how far right its words reach, and how many lines it took.
fn mixed(
    ui: &Ui,
    runs: &[(&str, Face)],
    left: f32,
    top: f32,
    width: f32,
    palette: &Palette,
) -> (f32, f32, usize) {
    let painter = ui.painter();
    let line = line_height(size::TEXT);
    // The pieces a line may end after, each with its face.
    let mut pieces: Vec<(String, Face)> = Vec::new();
    for (text, face) in runs {
        let mut piece = String::new();
        for letter in text.chars() {
            piece.push(letter);
            if letter == ' ' {
                pieces.push((std::mem::take(&mut piece), *face));
            }
        }
        if !piece.is_empty() {
            pieces.push((piece, *face));
        }
    }
    let measure = |text: &str, face: Face| {
        Text::new(painter, text, face, size::TEXT, 0.0, palette.ink_dim).width()
    };
    // Lines of pieces, greedy.
    let mut lines: Vec<Vec<(String, Face)>> = vec![Vec::new()];
    let mut x = 0.0;
    for (piece, face) in pieces {
        let trimmed = measure(piece.trim_end(), face);
        let current = lines.last().map_or(0, Vec::len);
        if current > 0 && x + trimmed > width + 0.01 {
            lines.push(Vec::new());
            x = 0.0;
        }
        x += measure(&piece, face);
        if let Some(last) = lines.last_mut() {
            last.push((piece, face));
        }
    }
    let mut y = top;
    let mut right = left;
    for pieces in &lines {
        let above = pieces
            .iter()
            .map(|(_, face)| baseline_in(*face, size::TEXT, line))
            .fold(0.0_f32, f32::max);
        let below = pieces
            .iter()
            .map(|(_, face)| line - baseline_in(*face, size::TEXT, line))
            .fold(0.0_f32, f32::max);
        let baseline = y + above;
        let mut x = left;
        for (piece, face) in pieces {
            let text = Text::new(
                painter,
                piece.trim_end(),
                *face,
                size::TEXT,
                0.0,
                palette.ink_dim,
            );
            text.paint_on_baseline(painter, x, baseline);
            right = x + text.width();
            x += measure(piece, *face);
        }
        y += (above + below).max(line);
    }
    (y, right, lines.len())
}

#[cfg(test)]
mod tests {
    //! What can be stored, what is refused and why, and
    //! what the receipts say.

    use super::*;
    use crate::bridge::{Failure, FailureCode};
    use crate::words::Speech;

    fn stored(connected: bool, level: Option<LogLevel>) -> Stored<'static> {
        Stored {
            info: None,
            connected,
            level,
            event_log: level.map(|_| false),
        }
    }

    #[test]
    fn a_level_is_stored_only_where_one_was_chosen_and_differs() {
        let mut logging = Logging::default();
        let here = stored(true, Some(LogLevel::Warn));
        // Nobody chose anything.
        assert!(!logging.ready(&here));
        logging.chosen = Some(LogLevel::Warn);
        assert!(!logging.ready(&here));
        logging.chosen = Some(LogLevel::Info);
        assert!(logging.ready(&here));
        // Nothing while there is no service, or nothing read to change from.
        assert!(!logging.ready(&stored(false, Some(LogLevel::Warn))));
        assert!(!logging.ready(&stored(true, None)));
        // Nor while Windows is asking.
        logging.busy = true;
        assert!(!logging.ready(&here));
    }

    #[test]
    fn why_a_setting_cannot_be_changed_is_said_in_the_order_it_matters() {
        let words = Speech::default();
        assert_eq!(
            refused(false, false, &*words),
            Some(words.setting_needs_service())
        );
        assert_eq!(
            refused(true, false, &*words),
            Some(words.setting_not_read())
        );
        assert_eq!(refused(true, true, &*words), None);
    }

    #[test]
    fn the_receipt_names_what_went_to_windows_and_a_declined_prompt_keeps_the_pick() {
        let words = Speech::default();
        let mut toasts = Toasts::default();
        let mut logging = Logging {
            chosen: Some(LogLevel::Debug),
            busy: true,
            ..Logging::default()
        };
        logging.answered(
            Reply::LogLevelSet(LogLevel::Debug),
            &Ok(serde_json::Value::Null),
            &mut toasts,
            0.0,
            &*words,
        );
        assert!(!logging.busy);
        let said: Vec<_> = toasts.receipts().cloned().collect();
        assert_eq!(
            said[0].title,
            "Protokollstufe „Ausführlich“ gilt ab sofort."
        );
        assert_eq!(said[0].kind, ToastKind::Ok);
        // Let go once the stored level says it.
        logging.settle(Some(LogLevel::Warn), Some(false));
        assert_eq!(logging.chosen, Some(LogLevel::Debug));
        logging.settle(Some(LogLevel::Debug), Some(false));
        assert_eq!(logging.chosen, None);
        // Declined: a warning, and the pick stays.
        logging.chosen = Some(LogLevel::Info);
        logging.busy = true;
        logging.answered(
            Reply::LogLevelSet(LogLevel::Info),
            &Err(Failure::of(FailureCode::Declined)),
            &mut toasts,
            0.0,
            &*words,
        );
        let said: Vec<_> = toasts.receipts().cloned().collect();
        assert_eq!(said[1].kind, ToastKind::Warn);
        assert_eq!(said[1].title, "Protokollstufe nicht geändert.");
        assert_eq!(logging.chosen, Some(LogLevel::Info));
        // A service that is not there is a failure.
        logging.answered(
            Reply::EventLogSet(true),
            &Err(Failure::of(FailureCode::Unreachable)),
            &mut toasts,
            0.0,
            &*words,
        );
        let failures: Vec<_> = toasts.failures().cloned().collect();
        assert_eq!(
            failures[0].title,
            "Windows-Ereignisprotokoll nicht geändert."
        );
    }
}
