// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How the service is reached: the card "Verbindung zum Dienst" of the info
//! page (ADR-0110).
//!
//! The pipe, the protocol's version, where the protocol is described, and
//! the three rights. **The pipe and the description stand without a
//! service** - one is decided by the code, the other is a path in the
//! repository - and are copied with the gesture the page uses for every
//! path; the protocol's version stands only while the service is there.
//! **The three rights are three marks, and their sentences are behind them**:
//! each says how this window's own session stands to it - holds it, does
//! not, or, for the right to manage, Windows asks first -; without a
//! connection no right carries a state, and the card says once that it is
//! not connected. **What another program gets** is behind a mark of its own.
//!
//! Measured on 2026-11-01: the sentence 10 under
//! the head, the rows 10 under it - the pipe's 55.22 high, the protocol's
//! 51.52, the description's 47.30 with its mark 7 after the button -, the
//! group 10 under them: its caption 15.22, the rights 4 under it, 28.50
//! each, the line about other programs 4 under them; the mark of each right
//! of the body's size, 8 after its words.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::Right;

use crate::components::copy_text::{self, CopyText};
use crate::components::{explain, field};
use crate::look::{Palette, SPACE, size};
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::words::Words;

/// The pipe the service answers on (ADR-0006, ADR-0110), written out because
/// the window has no way to ask: the name everybody connects by
/// (`hwcockpit_ipc::PIPE_NAME`), prefixed as the listener prefixes it
/// (`hwcockpit-platform/src/pipe.rs`). `the_pipe_is_the_one_the_service_listens_on`
/// holds it against that constant.
pub(crate) const PIPE: &str = r"\\.\pipe\hwcockpit";

/// Where the protocol is described, in the source repository.
pub(crate) const PROTOCOL_DOCS: &str = "docs/02-architecture/ipc.md";

/// The three rights, in the order each builds on the one before.
pub(super) const RIGHTS: [Right; 3] = [Right::Read, Right::Operate, Right::Manage];

/// How this window's session stands to a right (`Stand`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stand {
    Held,
    Request,
    Not,
}

/// How the session stands to one right, or nothing where there is no
/// session: the right to manage is the one a session not started
/// elevated gets on request.
pub(crate) fn stand_of(right: Right, connected: bool, held: &[Right]) -> Option<Stand> {
    if !connected {
        return None;
    }
    if held.contains(&right) {
        return Some(Stand::Held);
    }
    Some(if right == Right::Manage {
        Stand::Request
    } else {
        Stand::Not
    })
}

/// What the card is handed.
pub(super) struct Link<'a> {
    pub(super) connected: bool,
    /// The protocol version both ends agreed on; nothing without a service.
    pub(super) protocol: Option<u32>,
    /// The rights this window's own session holds.
    pub(super) held: &'a [Right],
}

/// Lines of a sentence to be read, in the dimmer ink, from `top`; says where
/// they end.
pub(super) fn sentence(
    ui: &Ui,
    said: &str,
    left: f32,
    top: f32,
    width: f32,
    palette: &Palette,
) -> f32 {
    let line = line_height(size::TEXT);
    let mut y = top;
    for text in wrapped(
        ui.painter(),
        said,
        Face::Body,
        size::TEXT,
        palette.ink_dim,
        width,
        0.0,
    ) {
        text.paint_in_line(ui.painter(), pos2(left, y), line);
        y += line;
    }
    y
}

/// A path to copy as a row's value, at the body's size in the full ink
/// (`CopyText` in a `Field` of shape `baseline`), with the mark of a
/// sentence after it where there is one - with the label it is named after
/// (`topic`) -; laid out and drawn.
pub(super) struct PathValue {
    copy: CopyText,
    says: Option<(&'static str, &'static str)>,
    /// What the text says and the address a press on it opens, where the
    /// value is an address rather than a path.
    opens: Option<(String, &'static str)>,
}

impl PathValue {
    pub(super) fn new(
        ui: &Ui,
        path: &str,
        says: Option<(&'static str, &'static str)>,
        words: &dyn Words,
        palette: &Palette,
    ) -> Self {
        Self {
            copy: CopyText::new(
                ui.painter(),
                path,
                size::BODY,
                palette.ink,
                words.info_copy_path(),
                palette,
            ),
            says,
            opens: None,
        }
    }

    /// An address as a row's value (ADR-0297): `shown` in the link's ink and
    /// underlined, a press on it - or Enter on it - handing `address` to the
    /// browser Windows opens addresses with, and the button copying
    /// `address`. The window itself opens no connection (NF-010).
    pub(super) fn address(
        ui: &Ui,
        shown: &str,
        address: &'static str,
        words: &dyn Words,
        palette: &Palette,
    ) -> Self {
        Self {
            copy: CopyText::new(
                ui.painter(),
                shown,
                size::BODY,
                palette.link(palette.accent),
                words.info_copy_address(),
                palette,
            ),
            says: None,
            opens: Some((shown.to_owned(), address)),
        }
    }

    /// Whether the mark stands beside the copy, 7 px after it, or 2 px under
    /// it.
    fn mark_beside(&self, width: f32) -> bool {
        self.copy.fits(width)
            && self.copy.width() + 7.0 + explain::glyph(size::BODY) <= width + 0.01
    }

    /// How far the baseline lies under the top, and how tall it stands.
    fn reach(&self, width: f32) -> (f32, f32) {
        let baseline = self.copy.baseline(width);
        let height = self.copy.height(width);
        match self.says {
            Some(_) if self.mark_beside(width) => {
                let glyph = explain::glyph(size::BODY);
                let above = baseline.max(glyph);
                (above, above + (height - baseline))
            }
            Some(_) => (baseline, height + SPACE[0] + explain::glyph(size::BODY)),
            None => (baseline, height),
        }
    }

    pub(super) fn height(&self, width: f32) -> f32 {
        self.reach(width).1
    }

    /// Draws it from `at`; says whether the button was pressed.
    pub(super) fn show(
        &self,
        ui: &Ui,
        id: Id,
        at: egui::Pos2,
        width: f32,
        palette: &Palette,
        state: &mut State,
    ) -> bool {
        let (above, height) = self.reach(width);
        let baseline = at.y + above;
        let top = baseline - self.copy.baseline(width);
        // The address before its button, so that Tab reaches it first.
        if let Some((shown, address)) = &self.opens {
            let (line, on) = self.copy.text_line(pos2(at.x, top), width);
            ui.painter().hline(
                line.min.x..=line.max.x,
                (on + 1.5).round() + 0.5,
                egui::Stroke::new(1.0, palette.link(palette.accent)),
            );
            let response = ui
                .interact(line, id.with("open"), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            Told::link(shown).on(ui, &response);
            state.focus.stop(ui, &response, Ring::around(line, 0.0));
            if activated(ui, &response, true) {
                ui.ctx().open_url(egui::OpenUrl::new_tab(*address));
            }
        }
        let pressed = self
            .copy
            .show(ui, id, pos2(at.x, top), width, palette, state);
        if let Some((says, topic)) = self.says {
            let glyph = explain::glyph(size::BODY);
            let mark = if self.mark_beside(width) {
                pos2(at.x + self.copy.width() + 7.0, baseline - glyph)
            } else {
                pos2(at.x, at.y + height - glyph)
            };
            explain::show(
                ui,
                id.with("why"),
                mark,
                size::BODY,
                &explain::Says::about(&*state.speech, says, topic),
                palette,
                &mut state.focus,
            );
        }
        pressed
    }
}

/// Draws the card's body from `left` and `top` inside its edge, `width`
/// wide; says where it ends.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the card's parts in the document's order, and the frame's state"
)]
pub(super) fn body(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    link: &Link<'_>,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter().clone();
    let x = left + SPACE[6];
    let inner = width - 2.0 * SPACE[6];
    let mut y = sentence(ui, words.info_api_lede(), x, top + SPACE[4], inner, palette);
    y += SPACE[4];

    // The rows: the pipe, the protocol where there is one, the description.
    let (_, wide) = field::columns(inner, if link.protocol.is_some() { 3 } else { 2 });
    let pipe = PathValue::new(ui, PIPE, None, words, palette);
    let docs = PathValue::new(
        ui,
        PROTOCOL_DOCS,
        Some((words.info_docs_where(), words.info_api_docs())),
        words,
        palette,
    );
    let protocol = link
        .protocol
        .map(|protocol| field::text_lines(&painter, &protocol.to_string(), wide, palette));
    let mut labels = vec![words.info_api_pipe()];
    let mut heights = vec![pipe.height(wide)];
    if let Some(lines) = &protocol {
        labels.push(words.info_api_protocol());
        heights.push(field::text_height(lines, None));
    }
    labels.push(words.info_api_docs());
    heights.push(docs.height(wide));
    let laid = field::lay(x, y, inner, &heights);
    field::paint(ui, &laid, &labels, palette);
    let mut copied = None;
    if pipe.show(
        ui,
        id.with("pipe"),
        laid.values[0],
        laid.wide,
        palette,
        state,
    ) {
        copied = Some(PIPE);
    }
    if let Some(lines) = &protocol {
        field::show_text(
            ui,
            id.with("protocol"),
            lines,
            laid.values[1],
            laid.wide,
            None,
            palette,
            state,
        );
    }
    let docs_at = laid.values[laid.values.len() - 1];
    if docs.show(ui, id.with("docs"), docs_at, laid.wide, palette, state) {
        copied = Some(PROTOCOL_DOCS);
    }
    if let Some(path) = copied {
        copy_text::copy(ui, state, path.to_owned());
    }
    y += laid.height + SPACE[4];

    // The group: its caption, the three rights, what other programs get.
    let caps_line = line_height(size::CAPS);
    let text_line = line_height(size::TEXT);
    let caption = Text::new(
        &painter,
        &words.fact_rights().to_uppercase(),
        Face::Semibold,
        size::CAPS,
        0.08 * size::CAPS,
        palette.ink_faint,
    );
    if link.connected {
        caption.paint_in_line(&painter, pos2(x, y), caps_line);
        y += caps_line;
    } else {
        let gone = Text::new(
            &painter,
            words.info_not_connected(),
            Face::Body,
            size::TEXT,
            0.0,
            palette.ink_faint,
        );
        let caps_above = baseline_in(Face::Semibold, size::CAPS, caps_line);
        let text_above = baseline_in(Face::Body, size::TEXT, text_line);
        let above = caps_above.max(text_above);
        caption.paint_on_baseline(&painter, x, y + above);
        gone.paint_on_baseline(&painter, x + caption.width() + SPACE[3], y + above);
        y += above + (caps_line - caps_above).max(text_line - text_above);
    }
    y += SPACE[1];
    let glyph = explain::glyph(size::BODY);
    let text_above = baseline_in(Face::Body, size::TEXT, text_line);
    let above = text_above.max(glyph);
    let row_height = 2.0 * SPACE[1] + above + (text_line - text_above);
    for right in RIGHTS {
        let stand = stand_of(right, link.connected, link.held);
        let baseline = y + SPACE[1] + above;
        let mut at = x;
        if let Some(stand) = stand {
            let (icon, colour) = match stand {
                Stand::Held => (Icon::Check, palette.good),
                Stand::Request => (Icon::Shield, palette.ink_faint),
                Stand::Not => (Icon::Absent, palette.ink_faint),
            };
            let middle = baseline - text_above + text_line / 2.0;
            icons::paint(
                ui,
                icon,
                Rect::from_min_size(
                    pos2(at, middle - size::TEXT / 2.0),
                    vec2(size::TEXT, size::TEXT),
                ),
                colour,
            );
            at += size::TEXT + SPACE[2];
        }
        let name = Text::new(
            &painter,
            words.right(right),
            Face::Semibold,
            size::TEXT,
            0.0,
            palette.ink,
        );
        name.paint_on_baseline(&painter, at, baseline);
        at += name.width() + SPACE[3];
        if let Some(stand) = stand {
            let said = Text::new(
                &painter,
                match stand {
                    Stand::Held => words.info_api_held(),
                    Stand::Request => words.info_api_on_request(),
                    Stand::Not => words.info_api_not_held(),
                },
                Face::Body,
                size::TEXT,
                0.0,
                palette.ink_dim,
            );
            said.paint_on_baseline(&painter, at, baseline);
            at += said.width() + SPACE[3];
        }
        explain::show(
            ui,
            id.with(("right", words.right(right))),
            pos2(at, baseline - glyph),
            size::BODY,
            &explain::Says::about(words, words.info_right_note(right), words.right(right)),
            palette,
            &mut state.focus,
        );
        y += row_height;
    }
    y += SPACE[1];
    let others = Text::new(
        &painter,
        words.info_api_others_topic(),
        Face::Semibold,
        size::TEXT,
        0.0,
        palette.ink,
    );
    let baseline = y + SPACE[1] + above;
    others.paint_on_baseline(&painter, x, baseline);
    explain::show(
        ui,
        id.with("others"),
        pos2(x + others.width() + SPACE[3], baseline - glyph),
        size::BODY,
        &explain::Says::about(
            words,
            words.info_api_others(),
            words.info_api_others_topic(),
        ),
        palette,
        &mut state.focus,
    );
    y + row_height + SPACE[5]
}
