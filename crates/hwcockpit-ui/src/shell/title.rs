// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The title at the top of a page: the glyph the side bar shows for the
//! page and its name as a heading.
//!
//! Drawn by the frame for the pages that have one, which is all of them but
//! four: the overview's heading
//! is for screen readers only, the profiles and curves' as well, and the log
//! and the information page name themselves inside their first card. What a
//! page sets beside its title - the sentence of the sensors', the events',
//! the service's and the settings' page - is the page's, drawn by [`lede`]
//! with the words the page hands it.

use egui::{Rect, Ui, pos2, vec2};

use super::access::Told;
use super::icons;
use super::route::Page;
use super::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::look::{self, Palette, size};
use crate::words::Words;

/// How far a glyph standing in a line hangs under its baseline, in ems.
const ICON_DROP: f32 = 0.14;

/// Whether the page draws the shared title at its top.
fn titled(page: Page) -> bool {
    !matches!(
        page,
        Page::Overview | Page::Curves | Page::Logs | Page::Info
    )
}

/// Draws the page's title at the top of its column, and says where the
/// heading stands - where the focus lands when the page is opened
/// (`Landing::Title`).
pub(super) fn show(
    ui: &Ui,
    column: Rect,
    page: Page,
    graphics: usize,
    palette: &Palette,
    words: &dyn Words,
) -> Option<Rect> {
    if !titled(page) {
        return None;
    }
    let painter = ui.painter();
    let (icon, name) = page.mark(words, graphics);
    // The heading: `size::GAUGE`, semibold, a line of 1.25.
    let line = (size::GAUGE * 1.25 * 64.0).floor() / 64.0;
    let text = Text::new(
        painter,
        &name,
        Face::Semibold,
        size::GAUGE,
        0.0,
        palette.ink,
    );
    let top = column.min.y;
    let baseline = top + baseline_in(Face::Semibold, size::GAUGE, line);
    // The glyph, one em, on the heading's baseline, and 8 px before the
    // name.
    let glyph = size::GAUGE;
    icons::paint(
        ui,
        icon,
        Rect::from_min_size(
            pos2(column.min.x, baseline + ICON_DROP * glyph - glyph),
            vec2(glyph, glyph),
        ),
        palette.ink,
    );
    let x = column.min.x + glyph + look::SPACE[3];
    text.paint_on_baseline(painter, x, baseline);
    let rect = Rect::from_min_size(
        pos2(column.min.x, top),
        vec2(glyph + look::SPACE[3] + text.width(), line),
    );
    // The page's heading of the first level, its glyph hidden.
    Told::heading(&name, 1).at(ui, heading_id(ui), rect);
    Some(rect)
}

/// The node of the page's `h1` - the shared title's, the overview's and
/// the curve editor's for screen readers only, the log page's card name,
/// the information page's brand -,
/// where a screen reader's focus lands with the page's.
pub(crate) fn heading_id(ui: &Ui) -> egui::Id {
    ui.ctx().viewport_id().0.with("hwcockpit page heading")
}

/// The sentence a page sets beside its title: in `ink_faint`, on the
/// heading's baseline and 12 px after it, or under it where the line has no room. `heading`
/// is the page's name as the title says it. Says how tall the title's row
/// came out.
pub(crate) fn lede(ui: &Ui, column: Rect, heading: &str, sentence: &str, palette: &Palette) -> f32 {
    let painter = ui.painter();
    let heading_line = (size::GAUGE * 1.25 * 64.0).floor() / 64.0;
    let named = Text::new(
        painter,
        heading,
        Face::Semibold,
        size::GAUGE,
        0.0,
        palette.ink,
    );
    let title_width = size::GAUGE + look::SPACE[3] + named.width();
    let line = line_height(size::BODY);
    let said = Text::new(
        painter,
        sentence,
        Face::Body,
        size::BODY,
        0.0,
        palette.ink_faint,
    );
    let heading_baseline = baseline_in(Face::Semibold, size::GAUGE, heading_line);
    let lede_baseline = baseline_in(Face::Body, size::BODY, line);
    if title_width + look::SPACE[5] + said.width() <= column.width() + 0.01 {
        let top = heading_baseline - lede_baseline;
        said.paint_in_line(
            painter,
            pos2(
                column.min.x + title_width + look::SPACE[5],
                column.min.y + top,
            ),
            line,
        );
        // The row as tall as its two lines laid on one baseline.
        return heading_line.max(top + line) - top.min(0.0);
    }
    let lines = wrapped(
        painter,
        sentence,
        Face::Body,
        size::BODY,
        palette.ink_faint,
        column.width(),
        0.0,
    );
    let mut y = column.min.y + heading_line + look::SPACE[2];
    for text in &lines {
        text.paint_in_line(painter, pos2(column.min.x, y), line);
        y += line;
    }
    y - column.min.y
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pages with a title, and no other.
    #[test]
    fn the_pages_with_a_title_are_these() {
        for page in [
            Page::Sensors,
            Page::Events,
            Page::Processor,
            Page::Graphics(0),
            Page::Memory,
            Page::Drives,
            Page::Network,
            Page::Battery,
            Page::Control,
            Page::Service,
            Page::Settings,
        ] {
            assert!(titled(page), "{page:?}");
        }
        for page in [Page::Overview, Page::Curves, Page::Logs, Page::Info] {
            assert!(!titled(page), "{page:?}");
        }
    }
}

/// One top heading per page (WCAG 2.2, 1.3.1 and 2.4.6), on the window against
/// the made-up service (`testing.rs`). The focus lands on the page's heading
/// when the page changes, so a page with none, or with two, is a page where the
/// keyboard lands somewhere else than on its name.
#[cfg(test)]
#[cfg(feature = "mock")]
mod in_the_window {
    use egui::accesskit::Role;

    use super::Page;
    use crate::mock::address::{Address, BatteryWord, GraphicsWord, OutputsWord};
    use crate::testing::{Opening, Window};
    use crate::words::Speech;

    /// Every page there is, by its address, with the machine it is opened
    /// on: the battery's page only stands on a machine with one, and the
    /// states that change how a page is drawn - a graphics unit in the
    /// processor, outputs none of which may be driven, none at all - are
    /// opened as well.
    fn pages() -> Vec<(&'static str, Address)> {
        let plain = Address::PLAIN;
        vec![
            ("overview", plain),
            ("sensors", plain),
            ("events", plain),
            ("hardware/cpu", plain),
            ("hardware/gpu/0", plain),
            (
                "hardware/gpu/0",
                Address {
                    graphics: GraphicsWord::Integrated,
                    ..plain
                },
            ),
            ("hardware/memory", plain),
            ("hardware/drives", plain),
            ("hardware/network", plain),
            (
                "hardware/battery",
                Address {
                    battery: BatteryWord::Notebook,
                    ..plain
                },
            ),
            ("rules/profiles-and-curves", plain),
            ("rules/outputs", plain),
            (
                "rules/outputs",
                Address {
                    outputs: OutputsWord::None,
                    ..plain
                },
            ),
            (
                "rules/outputs",
                Address {
                    outputs: OutputsWord::ReadOnly,
                    ..plain
                },
            ),
            ("system/service", plain),
            ("system/logs", plain),
            ("settings", plain),
            ("system/info", plain),
        ]
    }

    fn opened(page: &str, address: Address) -> Window {
        let mut window = Opening::default().address(address).page(page).open();
        window.answer_from_mock();
        window.run(2);
        window
    }

    /// The page's name, as the side bar and its heading give it.
    fn name_of(page: &str, graphics: usize) -> String {
        let german = Speech::default();
        Page::of(&format!("#/{page}")).mark(&*german, graphics).1
    }

    #[test]
    fn every_page_has_one_top_heading_and_it_is_the_page_s_name() {
        for (page, address) in pages() {
            let window = opened(page, address);
            let top: Vec<String> = window
                .find_all(Role::Heading)
                .into_iter()
                .filter(|heading| heading.level == Some(1))
                .map(|heading| heading.name)
                .collect();
            let graphics = usize::from(address.graphics == GraphicsWord::Integrated) + 1;
            // The information page's is the program's name, as its band
            // has it; the curve editor's the curve's on its workbench
            // (`pages/curve_editor.rs`).
            let name = if page == "system/info" {
                "HardwareCockpit".to_owned()
            } else if let Some(curve) = window
                .state
                .curve_editor
                .curves
                .curve()
                .filter(|_| page == "rules/profiles-and-curves")
            {
                curve.name().to_owned()
            } else {
                name_of(page, graphics)
            };
            assert_eq!(top, [name], "{page} on {address:?}");
        }
    }

    /// The list above names every page the window has: each address of the
    /// side bar's and the first graphics unit's.
    #[test]
    fn every_page_there_is_is_asked() {
        let mut asked: Vec<Page> = pages()
            .into_iter()
            .map(|(page, _)| Page::of(&format!("#/{page}")))
            .collect();
        asked.dedup();
        assert_eq!(asked.len(), 15);
        let mut distinct = asked.clone();
        distinct.sort_by_key(|page| page.hash());
        distinct.dedup();
        assert_eq!(distinct.len(), 15, "{asked:?}");
    }

    /// "Is the page's name as a heading, with
    /// the side bar's glyph before it": a heading of the first level named
    /// by the page alone - the glyph before it is not read -, the glyph
    /// standing left of the words, and two pages drawing two glyphs.
    #[test]
    fn the_title_is_the_page_s_name_with_the_side_bar_s_glyph_before_it() {
        let window = opened("hardware/cpu", Address::PLAIN);
        let heading = window.find(Role::Heading, &name_of("hardware/cpu", 1));
        assert_eq!(heading.level, Some(1));
        assert_eq!(heading.name, "Prozessor");
        assert_eq!(window.under(Role::Heading, "Prozessor"), []);
        let words = window
            .widgets()
            .into_iter()
            .filter(|widget| widget.role == Role::Label && heading.rect.contains_rect(widget.rect))
            .count();
        assert_eq!(words, 0, "the heading is read once, by its name");
        let german = Speech::default();
        let (processor, _) = Page::Processor.mark(&*german, 1);
        let (settings, _) = Page::Settings.mark(&*german, 1);
        assert_ne!(processor, settings);
        // The words drawn after the glyph, in the heading's box (`show`).
        let texts = window.texts();
        assert!(texts.iter().any(|text| text == "Prozessor"));
    }

    /// No region on the outputs' page, with its outputs listed, is named
    /// like the page: the page's name is its heading's alone.
    #[test]
    fn no_region_of_the_outputs_page_is_named_like_the_page() {
        let window = opened("rules/outputs", Address::PLAIN);
        let name = name_of("rules/outputs", 1);
        assert!(window.try_find(Role::Heading, &name).is_some());
        for role in [Role::Region, Role::Group] {
            assert!(
                window
                    .find_all(role)
                    .iter()
                    .all(|region| region.name != name),
                "{role:?}"
            );
        }
    }
}
