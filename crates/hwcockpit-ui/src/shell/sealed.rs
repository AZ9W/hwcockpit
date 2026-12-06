// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The band over every page while the configuration file cannot be read
//! (`CONFIG_SEALED`, ADR-0062).
//!
//! Said here because nothing else on the page would say it: a window
//! without curves looks the same on a machine nobody has set up as on one
//! whose file is damaged. The service runs on its defaults and writes
//! nothing over what it could not read, which the sentence says first.
//!
//! The way out the sentence names stands right under it (ADR-0069):
//! "Sicherung wiederherstellen" opens the saved copies (`dialogs/backups.rs`),
//! which the service puts back and the window only asks for. One button,
//! so one mark, and only while the right "Verwalten" to press it is missing
//! (ADR-0051): a switched-off button takes no focus, so the
//! reason stands at the mark beside it.
//!
//! A warning and not an alarm: nothing is wrong with the fans. Drawn as a
//! warning's banner - an edge of `line` with the left one 3 px of `warn`,
//! `bg_panel`, padded 8 px by 12 px - and stacked: the name with its glyph,
//! 2 px under it the sentence in `ink_dim`, and 6 px under that the way
//! out. The button is the band's own: padded 4 px by 11 px, an edge of
//! `line` on `bg_panel`, the word at `size::TEXT` in `ink_dim`, edge and
//! word lighter under the pointer, at 45 % switched off. Measured in the
//! mock under `--mock-config=sealed` at 1240
//! by 760 on 2026-11-02: the band 977 by 136.58 at the column's top, the
//! name's line from 77.39, the sentence from 99.69 in three lines, the
//! button 144 by 27.39 from 168.58, the mark's glyph 6 after it.
//!
//! The band is said once in the window's status region (`bands::notices`).

use egui::{Color32, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::State;
use super::focus::{Ring, activated};
use super::icons::{self, Icon};
use super::text::{Face, Text, line_height, wrapped};
use super::{radius, snapped};
use crate::components::explain;
use crate::look::{self, Palette, SPACE, mix_srgb, size};
use crate::model::Model;
use crate::words::Words;

/// The band's edges and padding.
const EDGE_LEFT: f32 = 3.0;
const EDGE: f32 = 1.0;
const PAD_Y: f32 = SPACE[3];
const PAD_X: f32 = SPACE[5];

/// Between the name and the sentence (2 px), and what the way out adds
/// above itself (6 px).
const STACK_GAP: f32 = SPACE[0];
const WAY_GAP: f32 = SPACE[2];

/// The button's padding and the gap to the mark beside it (6 px).
const BUTTON_Y: f32 = SPACE[1];
const BUTTON_X: f32 = 11.0;
const MARK_GAP: f32 = SPACE[2];

/// Where an inline glyph stands under its line's baseline, in em; the
/// glyph is an em of the type wide.
const GLYPH_DROP: f32 = 0.14;

/// How much of the button a switched-off one keeps.
const OFF: f32 = 0.45;

/// Whether the band stands: while the service says its file is sealed.
pub(crate) fn sealed(model: &Model) -> bool {
    model
        .status
        .as_ref()
        .is_some_and(|status| status.config_sealed.is_some())
}

/// The band's name and sentence: a file written by a newer version is said
/// as what it is - its format, the one this version knows, and the copy
/// kept before the newer version moved the format on (ADR-0231) - and every
/// other seal as a file that cannot be read (ADR-0062). A code this build
/// does not know is said as the latter.
pub(crate) fn said(model: &Model, words: &dyn Words) -> (String, String) {
    let too_new = model
        .status
        .as_ref()
        .filter(|status| status.config_sealed.as_deref() == Some("too_new"))
        .and_then(|status| status.config_too_new);
    match too_new {
        Some(too_new) => (
            words.config_too_new().to_owned(),
            words.config_too_new_why(too_new.found, too_new.known, too_new.kept),
        ),
        None => (
            words.config_sealed().to_owned(),
            words.config_sealed_why().to_owned(),
        ),
    }
}

/// Whether this session may put a saved copy back: the right "Verwalten".
fn can_manage(model: &Model) -> bool {
    model.connected
        && model
            .connection
            .as_ref()
            .is_some_and(|connection| connection.rights.contains(&hwcockpit_ipc::Right::Manage))
}

/// The band's parts, laid out for a width.
struct Laid {
    name: Vec<Text>,
    also: Vec<Text>,
    button: Text,
}

impl Laid {
    fn new(
        painter: &egui::Painter,
        width: f32,
        palette: &Palette,
        words: &dyn Words,
        (name, why): (&str, &str),
    ) -> Self {
        let inner = width - EDGE_LEFT - EDGE - 2.0 * PAD_X;
        let glyph = size::BODY;
        Self {
            name: wrapped(
                painter,
                &format!(" {name}"),
                Face::Bold,
                size::BODY,
                palette.ink,
                inner,
                glyph,
            ),
            also: wrapped(
                painter,
                why,
                Face::Body,
                size::BODY,
                palette.ink_dim,
                inner,
                0.0,
            ),
            button: Text::new(
                painter,
                words.backups_open(),
                Face::Body,
                size::TEXT,
                0.0,
                palette.ink_dim,
            ),
        }
    }

    fn button_height() -> f32 {
        line_height(size::TEXT) + 2.0 * (BUTTON_Y + 1.0)
    }

    fn height(&self) -> f32 {
        let line = line_height(size::BODY);
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let lines = (self.name.len() + self.also.len()) as f32;
        2.0 * (EDGE + PAD_Y)
            + line * lines
            + STACK_GAP
            + WAY_GAP
            + STACK_GAP
            + Self::button_height()
    }
}

/// Draws the band from the top of `column` while the file is sealed; says
/// where what follows begins.
pub(crate) fn show(
    ui: &Ui,
    column: Rect,
    model: &Model,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    if !sealed(model) {
        return column.min.y;
    }
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let (name, why) = said(model, words);
    let laid = Laid::new(painter, column.width(), palette, words, (&name, &why));
    let rect = Rect::from_min_size(column.min, vec2(column.width(), laid.height()));
    crate::pages::curve_editor::curve_findings::frame(ui, rect, palette.warn, palette);
    let left = rect.min.x + EDGE_LEFT + PAD_X;
    let line = line_height(size::BODY);
    let mut y = rect.min.y + EDGE + PAD_Y;
    for (index, text) in laid.name.iter().enumerate() {
        let mut x = left;
        if index == 0 {
            let baseline = y + text.baseline_in(line);
            icons::paint(
                ui,
                Icon::Warning,
                Rect::from_min_size(
                    pos2(x, baseline + GLYPH_DROP * size::BODY - size::BODY),
                    vec2(size::BODY, size::BODY),
                ),
                palette.warn,
            );
            x += size::BODY;
        }
        text.paint_in_line(painter, pos2(x, y), line);
        y += line;
    }
    y += STACK_GAP;
    for text in &laid.also {
        text.paint_in_line(painter, pos2(left, y), line);
        y += line;
    }
    y += WAY_GAP + STACK_GAP;
    way(ui, pos2(left, y), &laid, model, palette, state);
    rect.max.y + look::GAP
}

/// The way out under the sentence: the button that opens the
/// saved copies, and the mark beside it while the right to press it is
/// missing.
fn way(ui: &Ui, at: egui::Pos2, laid: &Laid, model: &Model, palette: &Palette, state: &mut State) {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let (left, y) = (at.x, at.y);
    let manage = can_manage(model);
    let high = Laid::button_height();
    let button = Rect::from_min_size(
        pos2(left, y),
        vec2(laid.button.width() + 2.0 * (BUTTON_X + 1.0), high),
    );
    let id = Id::NULL.with("sealed band backups");
    let response = if manage {
        ui.interact(button, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
    } else {
        ui.interact(button, id, Sense::hover())
    };
    if manage {
        state
            .focus
            .stop(ui, &response, Ring::around(button, look::RADIUS));
    }
    super::access::Told::button(laid.button.text())
        .disabled(!manage)
        .on(ui, &response);
    let hot = manage && response.hovered();
    let faded = |colour: Color32| {
        if manage {
            colour
        } else {
            mix_srgb(colour, OFF, palette.bg_panel)
        }
    };
    let (edge, ink) = if hot {
        (palette.ink_faint, palette.ink)
    } else {
        (palette.line, palette.ink_dim)
    };
    let boxed = snapped(ui, button);
    painter.rect_filled(boxed, radius(look::RADIUS), faded(palette.bg_panel));
    painter.rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(1.0, faded(edge)),
        StrokeKind::Inside,
    );
    let word = line_height(size::TEXT);
    let said = Text::new(
        painter,
        words.backups_open(),
        Face::Body,
        size::TEXT,
        0.0,
        faded(ink),
    );
    said.paint_in_line(
        painter,
        pos2(button.min.x + 1.0 + BUTTON_X, button.min.y + 1.0 + BUTTON_Y),
        word,
    );
    if manage && activated(ui, &response, false) {
        state.backups.show(&mut state.requests);
    }
    if !manage {
        let glyph = explain::glyph(size::BODY);
        explain::show_coloured(
            ui,
            Id::NULL.with("sealed band backups why"),
            pos2(button.max.x + MARK_GAP, y + (high - glyph) / 2.0),
            size::BODY,
            &explain::Says::about(words, words.needs_manage_backups(), words.backups_open()),
            palette.warn,
            palette,
            &mut state.focus,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::Connection;
    use hwcockpit_ipc::{Right, SystemStatus};

    fn status(sealed: Option<&str>) -> SystemStatus {
        let mut status: SystemStatus = serde_json::from_value(serde_json::json!({
            "regulating": true, "emergency": false, "emergency_state": "armed",
            "emergency_controls": 0, "uptime_s": 1, "cycles": 1,
        }))
        .expect("a status");
        status.config_sealed = sealed.map(str::to_owned);
        status
    }

    #[test]
    fn the_band_stands_while_the_file_is_sealed_and_its_button_takes_the_right_to_manage() {
        let mut model = Model {
            status: Some(status(None)),
            connected: true,
            ..Model::default()
        };
        assert!(!sealed(&model));
        model.status = Some(status(Some("the file cannot be used")));
        assert!(sealed(&model));
        assert!(!can_manage(&model));
        model.connection = Some(Connection {
            connected: true,
            rights: vec![Right::Read, Right::Operate, Right::Manage],
            ..Connection::default()
        });
        assert!(can_manage(&model));
        assert!(
            model
                .connection
                .as_ref()
                .is_some_and(|connection| connection.rights.contains(&Right::Manage))
        );
        // Without the service there is nobody to put a copy back.
        model.connected = false;
        assert!(!can_manage(&model));
    }

    /// A file written by a newer version is said as what it is - both
    /// formats and the copy kept before the change, by its date - and not
    /// as a file to repair; every other seal as before (ADR-0231). In both
    /// languages (NF-012).
    #[test]
    fn a_file_of_a_newer_version_is_said_as_such_and_not_as_damaged() {
        let mut too_new = status(Some("too_new"));
        too_new.config_too_new = Some(
            serde_json::from_value(serde_json::json!({
                "found": 2, "known": 1, "kept": 1_791_788_760_u64, "kept_format": 1,
            }))
            .expect("the formats"),
        );
        let model = Model {
            status: Some(too_new.clone()),
            connected: true,
            ..Model::default()
        };
        let german = crate::words::Speech::new(crate::words::locale::Locale::restore(
            Some("de"),
            None,
            "de-DE",
        ));
        let (name, why) = said(&model, &*german);
        assert_eq!(name, german.config_too_new());
        assert!(why.contains("Format 2"), "{why}");
        assert!(why.contains("Format 1"), "{why}");
        assert!(why.contains(&german.backup_taken(1_791_788_760)), "{why}");
        assert!(
            !why.contains("repariere"),
            "nothing is to be repaired: {why}"
        );

        let english = crate::words::Speech::new(crate::words::locale::Locale::restore(
            Some("en"),
            None,
            "de-DE",
        ));
        let (name, why) = said(&model, &*english);
        assert_eq!(name, english.config_too_new());
        assert!(
            why.contains("format 2") && why.contains("format 1"),
            "{why}"
        );
        assert!(!why.contains("repair"), "{why}");

        // Without a kept copy, the way back that is left.
        let mut without = too_new;
        if let Some(formats) = without.config_too_new.as_mut() {
            formats.kept = None;
        }
        let (_, why) = said(
            &Model {
                status: Some(without),
                ..Model::default()
            },
            &*german,
        );
        assert!(why.contains("neuere Version wieder"), "{why}");

        // A file that cannot be read, and a code this build does not know.
        for code in ["unreadable", "newer_still"] {
            let (name, why) = said(
                &Model {
                    status: Some(status(Some(code))),
                    ..Model::default()
                },
                &*german,
            );
            assert_eq!(name, german.config_sealed());
            assert_eq!(why, german.config_sealed_why());
        }
    }
}
