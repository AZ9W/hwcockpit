// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The head of the processor's card.
//!
//! The name the processor calls itself; the badge that opens its particulars
//! (`particulars.rs`, ADR-0285); badges for how many cores it
//! has (in the accent), that the
//! page only reads, how far the reading is from the rule's threshold, and
//! Windows' power plan and mode (ADR-0210); at the far end which of its
//! temperatures this is.
//!
//! **The state badge has four ways to stand** (ADR-0139, the decision of
//! 2026-10-12): the distance with the dot of all is well under the
//! threshold; hot at the threshold where something is regulated, and
//! whatever the reading while the rule holds outputs; the distance - "an der
//! Notfallschwelle" - as a notice at the threshold where nothing is
//! regulated, before the rule holds; and the state's quiet name as a notice
//! while the rule holds and has nothing to move. The words say the whole of
//! it; the edge and the dot follow them.

use egui::{Color32, Id, Rect, Ui, pos2};

use super::{Seen, particulars};
use crate::components::tag::Tag;
use crate::emergency::Hold;
use crate::look::{Palette, mix_srgb};
use crate::pages::overview::head::{self, Head, Inline};
use crate::shell::State;
use crate::shell::route::Page;
use crate::words::Words;

/// The state badge's dot and the gap after it (5 px).
const DOT: f32 = 7.0;
const DOT_GAP: f32 = 5.0;

/// How the state badge stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stand {
    /// Under the threshold: the dot of all is well.
    Calm,
    /// At it where something is regulated, or the rule holds outputs.
    Hot,
    /// At it where nothing is regulated, before the rule holds (`early`).
    Early,
    /// The rule holds and has nothing to move (`quiet`).
    Quiet,
}

/// The badge's state and its words; none where there is nothing to say
/// (`quiet`, `reached`, `hot`, `early`).
pub(super) fn stand_of(seen: &Seen, words: &dyn Words) -> Option<(Stand, String)> {
    if seen.hold == Some(Hold::Nothing) {
        return Some((Stand::Quiet, words.at_emergency_threshold().to_owned()));
    }
    let emergency = seen.emergency.as_ref()?;
    let value = seen.value?;
    let enter = f64::from(emergency.enter_celsius);
    let reached = value >= enter;
    let hot = seen.hold == Some(Hold::Outputs) || (reached && !seen.unregulated);
    let early = seen.hold.is_none() && reached && seen.unregulated;
    let stand = if hot {
        Stand::Hot
    } else if early {
        Stand::Early
    } else {
        Stand::Calm
    };
    Some((stand, words.below_the_rule(enter - value)))
}

/// The badge's ink, edge, fill and dot.
fn look_of(stand: Stand, palette: &Palette) -> (Color32, Color32, Option<Color32>, Color32) {
    match stand {
        Stand::Calm => (
            palette.ink_dim,
            // `good` at 45 % over nothing, mixed in Oklab.
            Color32::from_rgba_unmultiplied(
                palette.good.r(),
                palette.good.g(),
                palette.good.b(),
                115,
            ),
            None,
            palette.good,
        ),
        Stand::Hot => (
            palette.ink,
            palette.bad,
            Some(palette.tint(
                mix_srgb(palette.bad, 0.22, palette.bg_panel),
                palette.bg_panel,
            )),
            palette.bad,
        ),
        Stand::Early | Stand::Quiet => (
            palette.ink,
            palette.warn,
            Some(palette.tint(
                mix_srgb(palette.warn, 0.22, palette.bg_panel),
                palette.bg_panel,
            )),
            palette.warn,
        ),
    }
}

/// Draws the head at the top of `inner`; says how tall it came out, its
/// border included.
pub(super) fn show(
    ui: &Ui,
    id: Id,
    inner: Rect,
    seen: &Seen,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let cpu = &seen.cpu;
    let mut tags: Vec<(Tag, Option<&str>, Option<Color32>)> = Vec::new();
    // First after the name: the badge of its particulars, the one that is
    // pressed (`particulars::show` draws it).
    tags.push((particulars::badge(painter, palette, words), None, None));
    // How many cores, by every list of them and not by the temperatures'
    // alone: an AMD processor has none per core and has cores all the same
    // (decided on 2026-11-28).
    let cores = particulars::cores_of(cpu);
    if cores > 0 {
        tags.push((
            Tag::new(
                painter,
                &words.core_count(cores),
                palette.accent,
                palette.line,
            )
            .tabular(painter),
            None,
            None,
        ));
    }
    tags.push((
        Tag::plain(painter, words.read_only_tag(), palette),
        Some(words.read_only_why()),
        None,
    ));
    if let Some((stand, said)) = stand_of(seen, words) {
        let (ink, edge, fill, dot) = look_of(stand, palette);
        let mut tag = Tag::new(painter, &said, ink, edge)
            .with_lead(DOT + DOT_GAP)
            .tabular(painter);
        if let Some(fill) = fill {
            tag = tag.filled(fill);
        }
        tags.push((tag, None, Some(dot)));
    }
    if let Some(power) = &seen.power_now {
        tags.push((Tag::plain(painter, power, palette), None, None));
    }
    let aside = words.reading_name(&cpu.reading);
    let placed = head::show(
        ui,
        id,
        inner,
        &Head {
            name: &cpu.brand,
            // The processor's own card: the side bar's glyph of its page.
            glyph: Some(Page::Processor.glyph()),
            aside: Some(aside),
            // The state badge's first item, the dot,
            // has no text: its baseline is the dot's foot, centred in the
            // badge, which sets the badge half a pixel lower than a plain
            // one (measured: 114.17 against 113.64).
            badges: tags
                .iter()
                .map(|(tag, _, dot)| {
                    let baseline = if dot.is_some() {
                        1.0 + (tag.height() - 2.0) / 2.0 + DOT / 2.0
                    } else {
                        tag.baseline()
                    };
                    Inline::of(tag.width(), tag.height(), baseline)
                })
                .collect(),
            // The card's heading, the processor's brand.
            heading: Some(2),
            ..Head::default()
        },
        palette,
        state,
    );
    let power_at = seen.power_now.as_ref().map(|_| tags.len() - 1);
    for (index, ((tag, says, dot), at)) in tags.iter().zip(&placed.badges).enumerate() {
        if index == 0 {
            particulars::show(ui, id.with("particulars"), *at, seen, palette, words, state);
            continue;
        }
        let rect = tag.show(ui, id.with(("tag", index)), *at, *says, palette, state);
        if let Some(dot) = dot {
            // In the middle of the badge's height, after its edge and padding.
            let centre = pos2(rect.min.x + 6.0 + DOT / 2.0, rect.center().y);
            painter.circle_filled(centre, DOT / 2.0, *dot);
        }
        // The plan's badge, named for a screen reader by what it is
        // (`POWER_PLAN` before its words).
        if power_at == Some(index)
            && let Some(power) = &seen.power_now
        {
            crate::shell::access::hidden(ui, rect);
            crate::shell::access::Told::new(egui::Role::Label)
                .named(&format!("{}: {power}", words.power_plan()))
                .at(ui, id.with("power plan"), rect);
        }
    }
    placed.height
}
