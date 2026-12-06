// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The head of a graphics unit's card.
//!
//! The name the unit calls itself; a badge for what it is - in the
//! processor or a card of its own - in the accent; and what HardwareCockpit does
//! with it: "nur lesend", "Lüfter regelbar" once a proof has passed on the
//! card's model, or the mark of the cooler that waits for that proof,
//! "Gerät ungeprüft" (ADR-0188). At the far end the
//! front of every sensor identifier of the unit, in the mono face.

use egui::{Id, Rect, Ui};
use hwcockpit_ipc::ControlInfo;

use crate::components::tag::Tag;
use crate::look::Palette;
use crate::pages::overview::head::{self, Head, Inline};
use crate::shell::State;
use crate::shell::route::Page;
use crate::words::{CoolersStand, Words};

/// Draws the head at the top of `inner`; says how tall it came out, its
/// border included. `waiting` is the cooler that waits for its proof.
#[expect(
    clippy::too_many_arguments,
    reason = "the head's place, what it says and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    inner: Rect,
    adapter: &hwcockpit_ipc::GraphicsInfo,
    stand: Option<CoolersStand>,
    waiting: Option<&ControlInfo>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let kind = Tag::new(
        painter,
        words.build_name(adapter.integrated),
        palette.accent,
        palette.line,
    );
    let (word, why) = match (waiting, stand) {
        (Some(cooler), _) => (
            words.writing_mark(cooler.writing.as_deref(), Some(&cooler.id)),
            words.writing_why(cooler.writing.as_deref(), Some(&cooler.id)),
        ),
        (None, Some(CoolersStand::Writable)) => (
            words.graphics_fans_written_tag(),
            words.graphics_fans_written_why(),
        ),
        _ => (words.read_only_tag(), words.graphics_read_only_why()),
    };
    let doing = Tag::plain(painter, word, palette);
    let aside = format!("{}/…", adapter.prefix);
    let tags = [(kind, None), (doing, Some(why))];
    let placed = head::show(
        ui,
        id,
        inner,
        &Head {
            name: &adapter.name,
            // The unit's own card: the side bar's glyph of its page, every
            // unit's the same.
            glyph: Some(Page::Graphics(0).glyph()),
            aside: Some(&aside),
            why: Some(words.graphics_ids_why()),
            badges: tags
                .iter()
                .map(|(tag, _)| Inline::of(tag.width(), tag.height(), tag.baseline()))
                .collect(),
            mono: true,
            // The unit's card is a region named by its heading.
            heading: Some(2),
            ..Head::default()
        },
        palette,
        state,
    );
    for (index, ((tag, says), at)) in tags.iter().zip(&placed.badges).enumerate() {
        tag.show(ui, id.with(("tag", index)), *at, *says, palette, state);
    }
    placed.height
}
