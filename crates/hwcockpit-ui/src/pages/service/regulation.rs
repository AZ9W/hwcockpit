// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the service regulates: the card "Regelung" of its page (ADR-0129):
//! how many outputs it holds, the profile in
//! force, what the emergency rule is doing, how many cycles it has run, and
//! the one switch that hands every output to the BIOS and takes them back.
//!
//! **Nothing here is this card's own.** The count is the header's light's
//! (`shell/light.rs`, `tally_of`), the profile's name the stored
//! configuration's, the rule's words the processor's page's, and the switch
//! the page "Ausgänge"'s: taking back and handing over are the same calls
//! (`handover::resume`, `handover::release`), neither asked about first
//! (ADR-0244).
//!
//! **The switch stands only where there is something to switch**, not where
//! the service says the machine has no output HardwareCockpit may write
//! (`nothing_to_control`); **without the service the card says so and shows
//! no rows**.
//!
//! Measured on 2026-10-31: the body padded 6,
//! 14 and 12, the rows as the window's rows of fields are, the switch 10 under
//! them over a hairline and 10 under it, the button and its sentence 6
//! apart.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::{SystemInfo, SystemStatus};

use crate::components::bar_button::{self, BarButton};
use crate::components::{explain, field};
use crate::look::{Palette, SPACE, size};
use crate::processor::nothing_to_control;
use crate::shell::light::Tally;
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::shell::{State, snapped};
use crate::words::Words;
use crate::words::locale::Digits;

/// What the card is handed.
pub(super) struct Regulation<'a> {
    pub(super) status: Option<&'a SystemStatus>,
    pub(super) info: Option<&'a SystemInfo>,
    pub(super) tally: Option<Tally>,
    /// The name of the profile in force, as stored (F-042).
    pub(super) profile: Option<&'a str>,
    pub(super) connected: bool,
    /// Whether this session may press the switch: the service is there and
    /// the session holds the right "operate" (`handover.allowed`).
    pub(super) allowed: bool,
    /// Whether a call of the switch is on its way (`handover.busy`).
    pub(super) busy: bool,
}

/// The rows' values: what the card says of the outputs, the profile, the
/// rule and the cycles - each a value, or the word that stands for none.
pub(super) fn rows(
    regulation: &Regulation<'_>,
    status: &SystemStatus,
    words: &dyn Words,
) -> [(String, bool); 4] {
    let offers_handing = !nothing_to_control(Some(status));
    // The rule's thresholds in one line, where `system.info` has them - and
    // where there is nothing to hand over, the threshold with nothing to
    // move (`thresholds`).
    let thresholds = regulation
        .info
        .and_then(|info| info.emergency.as_ref())
        .map(|rule| {
            if offers_handing {
                words.rule_handover(
                    f64::from(rule.enter_celsius),
                    f64::from(rule.hold_s),
                    f64::from(rule.exit_celsius),
                )
            } else {
                words.rule_with_nothing_to_move(f64::from(rule.enter_celsius))
            }
        });
    let outputs = if offers_handing {
        regulation
            .tally
            .map(|tally| words.service_outputs_held(tally.held, tally.of))
    } else {
        Some(
            words
                .service_no_outputs(status.holding.as_deref())
                .to_owned(),
        )
    };
    // A name somebody chose, or the identifier where it is all there is.
    let profile = regulation
        .profile
        .or(status.active_profile.as_deref())
        .map(str::to_owned);
    #[expect(
        clippy::cast_precision_loss,
        reason = "a count of cycles is far below 2^53"
    )]
    let cycles = words
        .locale()
        .figure(status.cycles as f64, Digits::default());
    [
        outputs.map_or_else(
            || (words.not_known().to_owned(), false),
            |said| (said, true),
        ),
        profile.map_or_else(|| ("–".to_owned(), false), |said| (said, true)),
        (
            words.service_rule(
                &status.emergency_state,
                thresholds.as_deref(),
                status.emergency,
            ),
            true,
        ),
        (cycles, true),
    ]
}

/// Draws the card from `left` and `top`, `width` wide; says how tall its
/// content came out and whether the switch was pressed - with whether
/// everything was with the BIOS then, so that the press takes it back.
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
    regulation: &Regulation<'_>,
    palette: &Palette,
    state: &mut State,
) -> (f32, Option<bool>) {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let band = crate::components::panel::ground(ui);
    let (_, head_bottom) = super::head_name(ui, left, top, words.regulation(), palette);
    crate::components::panel::head(
        ui,
        Some(band),
        left + 1.0,
        width - 2.0,
        top + 1.0,
        head_bottom,
        palette,
    );
    let inner_left = left + 1.0 + SPACE[6];
    let inner = width - 2.0 - 2.0 * SPACE[6];
    let mut y = head_bottom + 1.0 + SPACE[2];
    let text = line_height(size::TEXT);
    let Some(status) = regulation.status.filter(|_| regulation.connected) else {
        let lines = wrapped(
            painter,
            words.service_regulation_gone(),
            Face::Body,
            size::TEXT,
            palette.ink_dim,
            inner,
            0.0,
        );
        y = super::lines_at(ui, &lines, inner_left, y, text);
        return (y + SPACE[5] + 1.0 - top, None);
    };

    // The rows, each value in the digits' face, or the word for
    // none in the body's.
    let rows = rows(regulation, status, words);
    let body = line_height(size::BODY);
    let laid_lines: Vec<Option<Vec<Text>>> = rows
        .iter()
        .map(|(said, value)| value.then(|| field::text_lines(painter, said, inner, palette)))
        .collect();
    let heights: Vec<f32> = laid_lines
        .iter()
        .map(|lines| {
            lines
                .as_ref()
                .map_or(body, |lines| field::text_height(lines, None))
        })
        .collect();
    let laid = field::lay(inner_left, y, inner, &heights);
    field::paint(
        ui,
        &laid,
        &[
            words.service_outputs(),
            words.profile(),
            words.rule(),
            words.status_cycles(),
        ],
        palette,
    );
    for (at, ((said, _), lines)) in rows.iter().zip(&laid_lines).enumerate() {
        let place = laid.values[at];
        match lines {
            Some(lines) => field::show_text(
                ui,
                id.with(("row", at)),
                lines,
                place,
                inner,
                None,
                palette,
                state,
            ),
            None => Text::new(
                painter,
                said,
                Face::Body,
                size::TEXT,
                0.0,
                palette.ink_faint,
            )
            .paint_on_baseline(
                painter,
                place.x,
                place.y + baseline_in(Face::Mono, size::BODY, body),
            ),
        }
    }
    y += laid.height;

    // The switch, where there is something to switch: under a hairline, the
    // button and the mark beside it while the right is missing, and what it
    // does under them.
    let mut switched = None;
    if !nothing_to_control(Some(status)) {
        y += SPACE[4];
        painter.rect_filled(
            snapped(
                ui,
                Rect::from_min_size(pos2(inner_left, y), vec2(inner, 1.0)),
            ),
            0.0,
            palette.line_soft,
        );
        y += 1.0 + SPACE[4];
        let released = status.holding.as_deref() == Some("released");
        let word = if released {
            words.resume_all()
        } else {
            words.release_all()
        };
        let button = BarButton {
            word,
            primary: false,
            off: !regulation.allowed || regulation.busy,
            behind: palette.bg_panel,
        };
        let (pressed, _) = button.show(
            ui,
            id.with("switch"),
            pos2(inner_left, y),
            palette,
            &mut state.focus,
        );
        // Neither direction asks first (ADR-0244).
        if pressed {
            switched = Some(released);
        }
        if !regulation.allowed {
            let glyph = explain::glyph(size::BODY);
            explain::show(
                ui,
                id.with("why not"),
                pos2(
                    inner_left + bar_button::width(painter, word) + SPACE[3],
                    y + (bar_button::height() - glyph) / 2.0,
                ),
                size::BODY,
                &explain::Says::about(
                    words,
                    if released {
                        words.needs_operate_resume()
                    } else {
                        words.needs_operate_release()
                    },
                    word,
                ),
                palette,
                &mut state.focus,
            );
        }
        y += bar_button::height() + SPACE[2];
        let lines = wrapped(
            painter,
            if released {
                words.released_now_why()
            } else {
                words.release_all_why()
            },
            Face::Body,
            size::TEXT,
            palette.ink_dim,
            inner,
            0.0,
        );
        y = super::lines_at(ui, &lines, inner_left, y, text);
    }
    (y + SPACE[5] + 1.0 - top, switched)
}
