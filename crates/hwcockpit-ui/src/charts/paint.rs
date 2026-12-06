// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a chart is painted with.
//!
//! The window's tokens are colours already (`look.rs`), so what is here is
//! which token paints what ([`Frame::themed`]) - in a contrast theme the
//! system's own two levels, which the window reads from Windows itself
//! (`look::forced`) -, a line's dash ([`dash_of`]) and the see-through colour
//! of a band ([`veiled`]).

use egui::Color32;

use crate::look::{self, Palette};

/// The colours of a chart's frame: everything on it but the lines
/// (`Frame`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Frame {
    /// The numbers along both axes.
    pub(crate) ink: Color32,
    pub(crate) grid: Color32,
    pub(crate) ticks: Color32,
    /// A mark where something happens (`Mark` in `chart.rs`).
    pub(crate) bad: Color32,
    /// Every other mark.
    pub(crate) dim: Color32,
}

impl Frame {
    /// The frame in the colours of the theme in force:
    /// the numbers in the faintest ink, the grid in the softer of the two
    /// rules and the ticks in the other, a mark where something happens in
    /// `bad` and every other in the second ink.
    ///
    /// In a contrast theme the system's own two levels instead: `CanvasText`
    /// for what is read, `GrayText` for what only frames it.
    pub(crate) fn themed(palette: &Palette) -> Self {
        if let Some(system) = palette.forced {
            return Self {
                ink: system.canvas_text,
                grid: system.gray_text,
                ticks: system.gray_text,
                bad: system.canvas_text,
                dim: system.gray_text,
            };
        }
        Self {
            ink: palette.ink_faint,
            grid: palette.rule_soft,
            ticks: palette.rule,
            bad: palette.bad,
            dim: palette.ink_dim,
        }
    }
}

/// The dash pattern of a slot, dash and gap in turn: empty for a solid
/// line. A slot
/// outside the palette is solid.
pub(crate) fn dash_of(slot: usize) -> &'static [f32] {
    slot.checked_sub(1)
        .and_then(|at| look::SERIES_DASH.get(at))
        .copied()
        .unwrap_or(&[])
}

/// The colour of a slot; the first where the slot is
/// outside the palette.
pub(crate) fn series_of(slot: usize, palette: &Palette) -> Color32 {
    slot.checked_sub(1)
        .and_then(|at| palette.series.get(at))
        .copied()
        .unwrap_or(palette.series[0])
}

/// How see-through a band is: 0.22 written to two places, 56 of 255.
const BAND_ALPHA: u8 = 56;

/// A colour made see-through, for the band behind a line (`veiled`).
pub(crate) fn veiled(colour: Color32) -> Color32 {
    Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), BAND_ALPHA)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{DARK, LIGHT};

    #[test]
    fn reads_every_slot_the_four_lines_have_and_only_the_first_is_solid() {
        assert_eq!(dash_of(1).len(), 0);
        assert_eq!(dash_of(2), [8.0, 3.0]);
        assert_eq!(dash_of(3), [2.0, 2.5]);
        assert_eq!(dash_of(4), [8.0, 3.0, 2.0, 3.0]);
        assert!(dash_of(0).is_empty() && dash_of(5).is_empty());
    }

    #[test]
    fn a_band_is_the_line_s_colour_see_through() {
        let band = veiled(Color32::from_rgb(0x2f, 0x9f, 0xb8));
        // Kept premultiplied, so its colour comes back to within a step.
        let [r, g, b, a] = band.to_srgba_unmultiplied();
        for (got, wanted) in [(r, 0x2f), (g, 0x9f), (b, 0xb8)] {
            assert!(got.abs_diff(wanted) <= 2, "{got} against {wanted}");
        }
        assert_eq!(a, 56);
    }

    #[test]
    fn the_frame_is_painted_with_five_tokens_of_either_theme() {
        for palette in [&DARK, &LIGHT] {
            let frame = Frame::themed(palette);
            assert_eq!(frame.ink, palette.ink_faint);
            assert_eq!(frame.grid, palette.rule_soft);
            assert_eq!(frame.ticks, palette.rule);
            assert_eq!(frame.bad, palette.bad);
            assert_eq!(frame.dim, palette.ink_dim);
        }
    }

    /// Painted in the system's colours and in
    /// none of the window's: `CanvasText` for what is read, `GrayText`
    /// for what only frames it.
    #[test]
    fn the_frame_is_painted_in_the_system_s_colours_in_a_contrast_theme() {
        for system in [look::CONTRAST_BLACK, look::CONTRAST_WHITE] {
            let palette = look::forced(system);
            let frame = Frame::themed(&palette);
            assert_eq!(frame.ink, system.canvas_text);
            assert_eq!(frame.bad, system.canvas_text);
            assert_eq!(frame.grid, system.gray_text);
            assert_eq!(frame.ticks, system.gray_text);
            assert_eq!(frame.dim, system.gray_text);
            for theirs in [&DARK, &LIGHT] {
                let window = Frame::themed(theirs);
                assert_ne!(frame, window);
            }
        }
    }
}
