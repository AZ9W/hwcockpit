// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One row of a card of plain commands: what it does on the left, the
//! button on the right, and under the button why it cannot be pressed, when
//! it cannot. Export,
//! import and the saved copies and the hardware
//! report are drawn with it (`backup.rs`,
//! `report.rs`).
//!
//! **Refused, not switched off**, so a button that becomes unavailable
//! under the keyboard keeps the focus: at 45 %, the pointer "not allowed",
//! a press swallowed. **Why it is refused** is the row's own reason first -
//! no service, or a right it has not got -, failing that another file
//! operation (`transfer.busy`, [`Action::transfer_busy`]), which switches
//! off every one of these rows from the first click of an export or an
//! import to its last receipt - but not the row that is itself the one
//! waiting: its button says so, and a refusal beside it would read as a
//! refusal of what is under way.
//!
//! **The button**: padded 5 px above and below and 12 px beside, an edge of
//! `line` with the window's corner on `bg_sunken`, the word at the
//! body's size in the full ink; under the pointer the edge in
//! `ink_faint`. A command Windows answers with a prompt (`elevated`) is
//! the service page's shield button instead: tinted with the
//! colour of caution, the shield an em of the body 6 px before its
//! word. Waiting, it is not dimmed and its pointer waits. The same plain
//! button stands at the foot of the emergency rule's card ([`button`]).
//!
//! **Since ADR-0187 a row may carry more than its sentences** - the
//! detailed report's ticks and its progress (`more`), drawn by the caller
//! where `Shown::more` says -, and with them the button stands level
//! with the end of the words (`foot`).

use egui::{CursorIcon, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::components::settings_row::{self, Hint, Shape, Words as RowWords};
use crate::look::{self, Palette, SPACE, mix_oklab, mix_srgb, size};
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, line_height};
use crate::shell::{State, radius, snapped};

/// The button's padding above and below, and beside.
const PAD_Y: f32 = 5.0;
const PAD_X: f32 = SPACE[5];

/// Which of the two buttons a row has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A plain command: nothing is asked of Windows.
    Plain,
    /// A command Windows answers with a prompt.
    Shield,
}

/// How large the button stands with this word.
pub(crate) fn button_size(ui: &Ui, word: &str, kind: Kind) -> Vec2 {
    let text = Text::new(
        ui.painter(),
        word,
        Face::Body,
        size::BODY,
        0.0,
        egui::Color32::PLACEHOLDER,
    );
    let glyph = if kind == Kind::Shield {
        size::BODY + SPACE[2]
    } else {
        0.0
    };
    vec2(
        2.0 + 2.0 * PAD_X + glyph + text.width(),
        2.0 + 2.0 * PAD_Y + line_height(size::BODY),
    )
}

/// Draws the button with its top left at `at`; says whether it was pressed
/// while it could be - not `refused`, not `busy`.
#[expect(
    clippy::too_many_arguments,
    reason = "its place, its word, its kind, its two states and the frame's state"
)]
pub(crate) fn button(
    ui: &Ui,
    id: Id,
    at: Pos2,
    word: &str,
    kind: Kind,
    refused: bool,
    busy: bool,
    palette: &Palette,
    state: &mut State,
) -> bool {
    let rect = Rect::from_min_size(at, button_size(ui, word, kind));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(if busy {
            CursorIcon::Progress
        } else if refused {
            CursorIcon::NotAllowed
        } else {
            CursorIcon::PointingHand
        });
    state
        .focus
        .stop(ui, &response, Ring::around(rect, look::RADIUS));
    let faded = refused && !busy;
    Told::button(word)
        .disabled(refused || busy)
        .on(ui, &response);

    let fade = |colour: egui::Color32| {
        if faded {
            colour.gamma_multiply(0.45)
        } else {
            colour
        }
    };
    let hot = !refused && !busy && response.hovered();
    let boxed = snapped(ui, rect);
    let painter = ui.painter();
    let (ground, edge, ink) = match kind {
        Kind::Plain => (
            palette.bg_sunken,
            if hot { palette.ink_faint } else { palette.line },
            palette.ink,
        ),
        // 17 % under the pointer and not 20, the edge the warning's 40 % over
        // the card; in a contrast theme the tint a background, `Canvas`, and
        // the edge a border, `CanvasText`, as the mode forces them.
        Kind::Shield => (
            palette.tint(
                mix_oklab(
                    palette.warn,
                    if hot { 0.17 } else { 0.12 },
                    palette.bg_panel,
                ),
                palette.bg_panel,
            ),
            if palette.forced.is_some() {
                palette.ink
            } else {
                mix_srgb(palette.warn, 0.4, palette.bg_panel)
            },
            palette.warn,
        ),
    };
    painter.rect_filled(boxed, radius(look::RADIUS), fade(ground));
    painter.rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(1.0, fade(edge)),
        StrokeKind::Inside,
    );
    let line = line_height(size::BODY);
    let inside = pos2(rect.min.x + 1.0 + PAD_X, rect.min.y + 1.0 + PAD_Y);
    let mut x = inside.x;
    if kind == Kind::Shield {
        let glyph = size::BODY;
        icons::paint(
            ui,
            Icon::Shield,
            Rect::from_min_size(pos2(x, inside.y + (line - glyph) / 2.0), vec2(glyph, glyph)),
            fade(ink),
        );
        x += glyph + SPACE[2];
    }
    Text::new(painter, word, Face::Body, size::BODY, 0.0, fade(ink)).paint_in_line(
        painter,
        pos2(x, inside.y),
        line,
    );
    !refused && !busy && activated(ui, &response, false)
}

/// What a row says and how it stands.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Action<'a> {
    pub(crate) label: &'a str,
    pub(crate) why: &'a str,
    /// A second sentence under the first, where the row has one - the
    /// report's "only reading".
    pub(crate) note: Option<&'a str>,
    /// How tall what the caller draws under the sentences stands, nought
    /// for nothing (`more`); with it, the button stands at the foot.
    pub(crate) more: f32,
    /// Whether Windows asks for an administrator when it is pressed.
    pub(crate) elevated: bool,
    pub(crate) button: &'a str,
    /// What the button says while it waits; "Wartet auf die Auswahl …"
    /// where nothing is said (`running`).
    pub(crate) running: Option<&'a str>,
    /// The row's own reason it cannot be pressed (`refused`).
    pub(crate) refused: Option<&'a str>,
    pub(crate) waiting: bool,
    /// Whether an export or an import is under way (`transfer.busy`).
    pub(crate) transfer_busy: bool,
}

/// What a row came to.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Shown {
    /// How tall it is, its hairline included.
    pub(crate) height: f32,
    /// Whether its button was pressed while it could be.
    pub(crate) pressed: bool,
}

/// Why a row cannot be used, whichever of the two it is (`refused`): the
/// row's own reason first, failing that another file operation - not while
/// this row is the one waiting.
pub(crate) fn refusal<'a>(action: &Action<'a>, transfer_busy: &'a str) -> Option<&'a str> {
    action
        .refused
        .or((action.transfer_busy && !action.waiting).then_some(transfer_busy))
}

/// Draws the row from `left` and `top`, `width` wide - the card's inside -
/// with no row over it where `first`.
#[expect(
    clippy::too_many_arguments,
    reason = "the row's place, what it says and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    first: bool,
    action: &Action<'_>,
    palette: &Palette,
    state: &mut State,
) -> Shown {
    let laid = lay(ui, left, top, width, first, action, palette, state);
    press(ui, id, &laid, action, palette, state)
}

/// A row laid out with its words drawn and its button not yet ([`press`]):
/// what the caller draws under the words ([`Action::more`]) goes between
/// the two, so that it is read and reached by Tab before the button, the
/// words before the control.
pub(crate) struct Laid {
    row: settings_row::Laid,
}

impl Laid {
    /// Where the caller's own content goes, where [`Action::more`] asked
    /// for room.
    pub(crate) fn more(&self) -> Option<Pos2> {
        self.row.more
    }
}

/// Lays the row out and draws its words (`show`, first half).
#[expect(
    clippy::too_many_arguments,
    reason = "the row's place, what it says and the frame's state"
)]
pub(crate) fn lay(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    first: bool,
    action: &Action<'_>,
    palette: &Palette,
    state: &State,
) -> Laid {
    let speech = state.speech;
    let refused = refusal(action, speech.transfer_busy());
    let (word, kind) = word_and_kind(action, speech.waiting_for_choice());
    let size_of = button_size(ui, word, kind);
    let mut about = vec![Hint::of(action.why)];
    if let Some(note) = action.note {
        about.push(Hint::of(note));
    }
    let below: Vec<Hint<'_>> = refused.map(Hint::of).into_iter().collect();
    let row = settings_row::lay_shaped(
        ui,
        left,
        top,
        width,
        first,
        &RowWords {
            label: action.label,
            tag: None,
            about: &about,
            below: None,
            more: action.more,
        },
        &below,
        Shape::Single {
            width: size_of.x,
            foot: action.more > 0.0,
        },
        size_of.y,
        palette,
    );
    settings_row::paint(ui, &row, palette);
    Laid { row }
}

/// What the button says and whether it carries the shield.
fn word_and_kind<'a>(action: &Action<'a>, waiting_for_choice: &'a str) -> (&'a str, Kind) {
    let word = if action.waiting {
        action.running.unwrap_or(waiting_for_choice)
    } else {
        action.button
    };
    let kind = if action.elevated {
        Kind::Shield
    } else {
        Kind::Plain
    };
    (word, kind)
}

/// Draws the button of a row [`lay`] laid out (`show`, second half).
pub(crate) fn press(
    ui: &Ui,
    id: Id,
    laid: &Laid,
    action: &Action<'_>,
    palette: &Palette,
    state: &mut State,
) -> Shown {
    let speech = state.speech;
    let refused = refusal(action, speech.transfer_busy());
    let (word, kind) = word_and_kind(action, speech.waiting_for_choice());
    // Refused while it waits as well: a row that waits on something of its
    // own would otherwise be pressed a second time.
    let pressed = button(
        ui,
        id.with("button"),
        laid.row.control.min,
        word,
        kind,
        refused.is_some() || action.waiting,
        action.waiting,
        palette,
        state,
    );
    crate::shell::access::pointed(
        ui,
        id.with("button"),
        false,
        &std::iter::once(action.why)
            .chain(action.note)
            .chain(refused)
            .map(str::to_owned)
            .collect::<Vec<_>>(),
    );
    Shown {
        height: laid.row.height,
        pressed,
    }
}

#[cfg(test)]
mod tests {
    //! Which reason a row says, and when.

    use super::*;

    fn action(
        refused: Option<&'static str>,
        waiting: bool,
        transfer_busy: bool,
    ) -> Action<'static> {
        Action {
            label: "Export",
            why: "Schreibt die Konfiguration in eine Datei.",
            note: None,
            more: 0.0,
            elevated: false,
            button: "Exportieren …",
            running: None,
            refused,
            waiting,
            transfer_busy,
        }
    }

    #[test]
    fn a_row_names_its_own_reason_before_the_operation_running_elsewhere() {
        const BUSY: &str = "Ein Export oder Import läuft noch.";
        assert_eq!(refusal(&action(None, false, false), BUSY), None);
        assert_eq!(
            refusal(&action(Some("Kein Dienst."), false, false), BUSY),
            Some("Kein Dienst.")
        );
        // Refused while another file operation runs, and says so.
        assert_eq!(refusal(&action(None, false, true), BUSY), Some(BUSY));
        // Its own reason first.
        assert_eq!(
            refusal(&action(Some("Kein Dienst."), false, true), BUSY),
            Some("Kein Dienst.")
        );
        // Not for the operation it is itself waiting on.
        assert_eq!(refusal(&action(None, true, true), BUSY), None);
    }

    /// A row with room for the caller's own content under its sentences:
    /// the room 4 px under them, and the row as tall as it with its
    /// padding - the button at the foot does not make it taller.
    #[test]
    fn a_row_keeps_room_for_its_ticks_under_its_sentences() {
        let ctx = crate::charts::testing::context();
        crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            let mut state = State::default();
            let palette = look::DARK;
            let with_ticks = Action {
                more: 193.23,
                elevated: true,
                ..action(None, false, false)
            };
            let laid = lay(
                ui,
                233.0,
                1870.19,
                975.0,
                false,
                &with_ticks,
                &palette,
                &state,
            );
            let more = laid.more().expect("room for the ticks");
            let shown = press(
                ui,
                Id::NULL.with("row"),
                &laid,
                &with_ticks,
                &palette,
                &mut state,
            );
            let words = 1.0 + 12.0 + line_height(size::BODY) + 4.0 + line_height(size::TEXT);
            assert!((more.y - (1870.19 + words + 4.0)).abs() < 0.01);
            assert!((shown.height - (words + 4.0 + 193.23 + 12.0)).abs() < 0.01);
            assert!(!shown.pressed);
        });
    }
}
