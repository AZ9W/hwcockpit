// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The mark beside a reading that is not valid (ADR-0117).
//!
//! A stale value is drawn as its last figure with "Stand 09:06" beside it in
//! amber, the sentence that says why behind the word. A missing or invalid
//! one draws nothing here: its dash carries the sentence (`figure_why` in
//! `quality.rs`), and its word is for a screen reader only, which comes
//! with the window's accessibility tree.

use egui::{Id, Painter, Pos2, Rect, Ui};
use hwcockpit_ipc::ValueQuality;

use crate::components::tag::Tag;
use crate::look::{Palette, mix_oklab};
use crate::quality::{Mark, mark_of, mark_text, mark_why};
use crate::shell::State;
use crate::words::Words;

/// A stale value's mark, laid out; none where the reading draws none.
pub(crate) struct ValueMark {
    tag: Tag,
    why: Option<String>,
}

impl ValueMark {
    /// The mark of a reading with this value and this quality, at the
    /// moment `now`, in milliseconds since the epoch; `explained` says
    /// whether its sentence stands behind it. `overdue` is whether the
    /// frames themselves are late (`live.overdue`), which outranks it.
    #[expect(
        clippy::too_many_arguments,
        reason = "the reading, the moment, and how it is said"
    )]
    pub(crate) fn new(
        painter: &Painter,
        value: Option<f64>,
        quality: Option<&ValueQuality>,
        overdue: bool,
        now: u64,
        explained: bool,
        palette: &Palette,
        words: &dyn Words,
    ) -> Option<Self> {
        let mark = mark_of(value, quality, overdue)?;
        if !matches!(mark, Mark::Stale(_)) {
            return None;
        }
        let edge = mix_oklab(palette.warn, 0.45, palette.line);
        let tag =
            Tag::new(painter, &mark_text(mark, now, words), palette.warn, edge).with_line(1.5);
        Some(Self {
            tag,
            why: explained.then(|| mark_why(mark, now, words)),
        })
    }

    pub(crate) fn width(&self) -> f32 {
        self.tag.width()
    }

    pub(crate) fn height(&self) -> f32 {
        self.tag.height()
    }

    /// How far its word's baseline lies under its top edge.
    pub(crate) fn baseline(&self) -> f32 {
        self.tag.baseline()
    }

    /// Draws it with its top left at `at`; says its box.
    pub(crate) fn show(
        &self,
        ui: &Ui,
        id: Id,
        at: Pos2,
        palette: &Palette,
        state: &mut State,
    ) -> Rect {
        self.tag
            .show(ui, id, at, self.why.as_deref(), palette, state)
    }

    /// The same inside a grid that keeps the keyboard to itself (the
    /// sensors' tree): no stop of Tab's, its sentence open while `here`.
    pub(crate) fn show_here(
        &self,
        ui: &Ui,
        id: Id,
        at: Pos2,
        here: bool,
        palette: &Palette,
        state: &mut State,
    ) -> Rect {
        self.tag
            .show_here(ui, id, at, self.why.as_deref(), here, palette, state)
    }
}

/// The word of a missing or unknown reading, which draws no mark, for a
/// screen reader alone beside its dash: a label at `rect`, where the dash stands, that
/// hides nothing drawn there. Nothing for a valid or a stale reading - the
/// stale one's mark says itself.
#[expect(
    clippy::too_many_arguments,
    reason = "the reading, the moment, and where it is said"
)]
pub(crate) fn said_alone(
    ui: &Ui,
    id: Id,
    rect: Rect,
    value: Option<f64>,
    quality: Option<&ValueQuality>,
    overdue: bool,
    now: u64,
    words: &dyn Words,
) {
    let Some(mark) = mark_of(value, quality, overdue) else {
        return;
    };
    if matches!(mark, Mark::Stale(_)) {
        return;
    }
    crate::shell::access::Told::new(egui::Role::Label)
        .named(&mark_text(mark, now, words))
        .keeps_texts()
        .at(ui, id, rect);
}
