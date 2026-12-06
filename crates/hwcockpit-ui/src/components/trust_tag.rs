// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How far a source's readings are to be trusted (ADR-0043), as a tag.
//!
//! Nothing for a level with no word (`trust_mark` is empty for the verified
//! ones); "Vermutlich falsch" in amber, "Ungeprüft" plain, "Selbst geprüft"
//! without its edge. The sentence behind the word is `trust_why`, or what the
//! caller says instead.

use egui::{Color32, Id, Painter, Pos2, Rect, Ui};

use crate::components::tag::Tag;
use crate::look::{Palette, mix_oklab};
use crate::shell::State;
use crate::words::Words;

/// The trust marking, laid out; none where the level has no word.
pub(crate) struct TrustTag {
    tag: Tag,
    why: Option<String>,
}

impl TrustTag {
    /// The marking of `code`, with its sentence behind it where `explained`
    /// - `says` in place of `trust_why` where it is given.
    pub(crate) fn new(
        painter: &Painter,
        code: Option<&str>,
        explained: bool,
        says: Option<&str>,
        palette: &Palette,
        words: &dyn Words,
    ) -> Option<Self> {
        let mark = words.trust_mark(code);
        if mark.is_empty() {
            return None;
        }
        let (ink, edge) = match code {
            Some("contradicted") => (palette.warn, mix_oklab(palette.warn, 0.45, palette.line)),
            Some("self-checked") => (palette.ink_faint, Color32::TRANSPARENT),
            _ => (palette.ink_faint, palette.line),
        };
        Some(Self {
            tag: Tag::new(painter, mark, ink, edge),
            why: explained.then(|| says.unwrap_or_else(|| words.trust_why(code)).to_owned()),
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
}
