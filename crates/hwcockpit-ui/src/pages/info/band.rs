// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The head of the info page (ADR-0095, ADR-0128): what the program is, that it
//! sends nothing, and at its far end whether its builds fit together, with
//! the button that takes the list of them for a bug report.
//!
//! **The program's name is the page's heading**, larger than a card's name and
//! spaced as the header spaces it, in the full ink. **The promise stands here
//! and not behind anything**. **The verdict is the list in a few words**
//! (`verdict_of` in `parts.rs`), nothing while an answer is on its way. **The
//! button copies and goes nowhere**: the plain text of the list (`report_of`)
//! onto the clipboard, with the receipt every copy gets.
//!
//! Laid out padded as a card's head (12 and 14), the
//! program taking the room there is with a basis of 26 em, the verdict with
//! its button at the far end as wide as its longest line - and under the
//! program, 12 px lower, where the two do not fit beside each other
//! with 16 px between them. Measured on 2026-11-01 at 1240 by 1900: the band 115.17 px from
//! 68.39, the emblem 2 under its top, the name 29 high with the build 10
//! after it on its baseline, the lede 4 under the name and the promise 4
//! under the lede; the verdict 296.33 wide, its head 20.30 with the mark of
//! 15 in its middle, a line 2 under it, the button 8 under that.

use egui::{Id, Rect, Ui, pos2, vec2};

use super::parts::{Tone, Verdict};
use crate::components::bar_button::{self, BarButton};
use crate::components::panel;
use crate::look::{Palette, SPACE, size};
use crate::service::ProgramBuild;
use crate::shell::State;
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::words::Words;

/// The brand's size and spacing: 20 px, its letters 0.06 em apart.
const BRAND: f32 = 20.0;

/// The emblem's side, and how far it stands under the band's padding
/// (24 px, and 2 px).
const EMBLEM: f32 = 24.0;

/// The program's basis: 26 em, growing and shrinking from there.
const ABOUT_BASIS: f32 = 26.0 * size::BODY;

/// Draws the band from `left` and `top`, `width` wide, framed; says how tall
/// it came out and whether its button was pressed.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the band's two halves in the document's order, and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    mine: Option<&ProgramBuild>,
    verdict: Option<&Verdict>,
    palette: &Palette,
    state: &mut State,
) -> (f32, bool) {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter().clone();
    let ground = panel::ground(ui);
    let x0 = left + 1.0 + SPACE[6];
    let y0 = top + 1.0 + SPACE[5];
    let inner = width - 2.0 - 2.0 * SPACE[6];

    // The verdict and the button: as wide as their longest line. The head is
    // set bold.
    let head_line = line_height(size::HEAD);
    let text_line = line_height(size::TEXT);
    let head = verdict.map(|verdict| {
        Text::new(
            &painter,
            verdict.head,
            Face::Bold,
            size::HEAD,
            0.0,
            palette.ink,
        )
    });
    let head_width = head
        .as_ref()
        .map_or(0.0, |head| size::GLYPH + SPACE[2] + head.width());
    let also_widest = verdict.map_or(0.0, |verdict| {
        verdict
            .more
            .iter()
            .map(|line| {
                Text::new(&painter, line, Face::Body, size::TEXT, 0.0, palette.ink_dim).width()
            })
            .fold(0.0, f32::max)
    });
    let button_width = bar_button::width(&painter, words.info_report_copy());
    let check_wanted = head_width.max(also_widest).max(button_width);
    let beside = ABOUT_BASIS + SPACE[7] + check_wanted <= inner + 0.01;
    let about_width = if beside {
        inner - SPACE[7] - check_wanted
    } else {
        inner
    };
    let check_width = check_wanted.min(inner);

    // The program: the emblem, and beside it the name with the build, the
    // lede and the promise.
    icons::emblem(
        ui,
        Rect::from_min_size(pos2(x0, y0 + SPACE[0]), vec2(EMBLEM, EMBLEM)),
    );
    let said_left = x0 + EMBLEM + SPACE[5];
    let said_width = (about_width - EMBLEM - SPACE[5]).max(0.0);
    let brand_line = line_height(BRAND);
    let brand = Text::new(
        &painter,
        "HardwareCockpit",
        Face::Semibold,
        BRAND,
        0.06 * BRAND,
        palette.ink,
    );
    let ident = mine.map(|mine| {
        Text::new(
            &painter,
            &words.build_named(&mine.version, &mine.commit, None),
            Face::Mono,
            size::TEXT,
            0.0,
            palette.ink_dim,
        )
    });
    let brand_above = baseline_in(Face::Semibold, BRAND, brand_line);
    let ident_above = baseline_in(Face::Mono, size::TEXT, text_line);
    let mut y = y0;
    // The page's top heading is the brand, where a screen reader's focus
    // lands with the
    // page's.
    crate::shell::access::Told::heading("HardwareCockpit", 1).at(
        ui,
        crate::shell::title::heading_id(ui),
        Rect::from_min_size(pos2(said_left, y0), vec2(brand.width(), brand_line)),
    );
    match &ident {
        Some(ident) if brand.width() + SPACE[4] + ident.width() <= said_width + 0.01 => {
            // On one baseline.
            let above = brand_above.max(ident_above);
            let baseline = y + above;
            brand.paint_on_baseline(&painter, said_left, baseline);
            ident.paint_on_baseline(&painter, said_left + brand.width() + SPACE[4], baseline);
            y += above + (brand_line - brand_above).max(text_line - ident_above);
        }
        Some(ident) => {
            brand.paint_in_line(&painter, pos2(said_left, y), brand_line);
            y += brand_line + SPACE[0];
            ident.paint_in_line(&painter, pos2(said_left, y), text_line);
            y += text_line;
        }
        None => {
            brand.paint_in_line(&painter, pos2(said_left, y), brand_line);
            y += brand_line;
        }
    }
    for (sentence, ink) in [
        (words.info_lede(), palette.ink_faint),
        (words.info_privacy(), palette.ink_dim),
    ] {
        y += SPACE[1];
        for line in wrapped(
            &painter,
            sentence,
            Face::Body,
            size::TEXT,
            ink,
            said_width,
            0.0,
        ) {
            line.paint_in_line(&painter, pos2(said_left, y), text_line);
            y += text_line;
        }
    }
    let about_bottom = y.max(y0 + SPACE[0] + EMBLEM);

    // The verdict, then the button.
    let (check_left, mut check_y) = if beside {
        (x0 + about_width + SPACE[7], y0)
    } else {
        (x0, about_bottom + SPACE[5])
    };
    if let (Some(verdict), Some(head)) = (verdict, &head) {
        let (mark, ink) = match verdict.tone {
            Tone::Good => (Icon::Check, palette.good),
            Tone::Warn => (Icon::Warning, palette.warn),
            Tone::Plain => (Icon::Info, palette.ink_faint),
        };
        icons::paint(
            ui,
            mark,
            Rect::from_min_size(
                pos2(check_left, check_y + (head_line - size::GLYPH) / 2.0),
                vec2(size::GLYPH, size::GLYPH),
            ),
            ink,
        );
        head.paint_in_line(
            &painter,
            pos2(check_left + size::GLYPH + SPACE[2], check_y),
            head_line,
        );
        check_y += head_line;
        for line in &verdict.more {
            check_y += SPACE[0];
            for text in wrapped(
                &painter,
                line,
                Face::Body,
                size::TEXT,
                palette.ink_dim,
                check_width,
                0.0,
            ) {
                text.paint_in_line(&painter, pos2(check_left, check_y), text_line);
                check_y += text_line;
            }
        }
        check_y += SPACE[3];
    }
    let (pressed, _) = BarButton {
        word: words.info_report_copy(),
        primary: false,
        off: false,
        behind: palette.bg_panel,
    }
    .show(
        ui,
        id.with("report"),
        pos2(check_left, check_y),
        palette,
        &mut state.focus,
    );
    let check_bottom = check_y + bar_button::height();

    let bottom = if beside {
        about_bottom.max(check_bottom)
    } else {
        check_bottom
    } + SPACE[5]
        + 1.0;
    let framed = Rect::from_min_max(pos2(left, top), pos2(left + width, bottom));
    panel::frame(ui, ground, framed, palette);
    // The band is a region named by its top heading.
    crate::pages::settings::card_region(ui, "HardwareCockpit", framed);
    (bottom - top, pressed)
}
