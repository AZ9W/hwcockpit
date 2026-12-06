// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The band over every page while the service's saved hardware state could not
//! be read (`STATE_UNREADABLE`, ADR-0223).
//!
//! Said here because nothing else on the page would say it: the service
//! writes nothing in such a run - its status holds with `state_unreadable` -
//! and an earlier run of this boot may have left fans in manual mode at
//! whatever duty it last wrote. The sentence is the one the ADR gives.
//!
//! The way out stands right under it: "Alle Lüfter auf 100 %"
//! (`controls.full`), which runs every output at full without a saved state and
//! needs the right "Verwalten". One button, so one mark, and only while that
//! right is missing (ADR-0051, decision D2): a switched-off button takes no
//! focus, so the reason stands at the mark beside it. Once the service says
//! `all_full`, the button gives way to the sentence that says so
//! (`ALL_FULL_DONE`): asking again would change nothing a person could see.
//!
//! Drawn as the sealed file's band is (`sealed.rs`): a warning's banner,
//! stacked - the name with its glyph, 2 px under it the sentence in
//! `ink_dim`, and 6 px under that the way out, the button the band's own.
//! The service raises the high alarm of the same name beside it, which the
//! notification and the tray say.
//!
//! The band is said once in the window's status region (`bands::notices`).
//!
//! A press the service refuses is said at once as a failure that stays until
//! closed ([`refused`]): the right missing after all, a run whose state is
//! readable by now, a service gone or silent. Still without a question,
//! before or after: it is an emergency's button (decided on 2026-11-12).

use egui::{Color32, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use hwcockpit_ipc::methods::{self, Nothing};

use super::State;
use super::focus::{Ring, activated};
use super::icons::{self, Icon};
use super::text::{Face, Text, line_height, wrapped};
use super::toasts::{ToastKind, Toasts};
use super::{radius, snapped};
use crate::bridge::Failure;
use crate::components::explain;
use crate::look::{self, Palette, SPACE, mix_srgb, size};
use crate::model::Model;
use crate::requests::Reply;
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

/// Where an inline glyph stands under its line's baseline, in em.
const GLYPH_DROP: f32 = 0.14;

/// How much of the button a switched-off one keeps.
const OFF: f32 = 0.45;

/// Whether the band stands: while the service holds for a state file it
/// could not read.
pub(crate) fn unreadable(model: &Model) -> bool {
    model
        .status
        .as_ref()
        .is_some_and(|status| status.holding.as_deref() == Some("state_unreadable"))
}

/// Whether every output already runs at full on request.
fn all_full(model: &Model) -> bool {
    model.status.as_ref().is_some_and(|status| status.all_full)
}

/// Whether this session may run every output at full: the right "Verwalten"
/// (ADR-0223).
fn can_manage(model: &Model) -> bool {
    model.connected
        && model
            .connection
            .as_ref()
            .is_some_and(|connection| connection.rights.contains(&hwcockpit_ipc::Right::Manage))
}

/// Says why "Alle Lüfter auf 100 %" was not done: a failure's toast, by
/// the refusal's code and the reason the service sent with it
/// (`all_full_refusal`).
pub(crate) fn refused(failure: &Failure, toasts: &mut Toasts, now: f64, words: &dyn Words) {
    let reason = failure
        .data
        .as_ref()
        .and_then(|data| data.get("reason"))
        .and_then(serde_json::Value::as_str);
    toasts.show(
        ToastKind::Crit,
        words.all_full_not_done(),
        Some(&words.all_full_refusal(&failure.code.to_string(), reason)),
        now,
    );
}

/// The band's parts, laid out for a width.
struct Laid {
    name: Vec<Text>,
    also: Vec<Text>,
    /// The button's word, or the sentence that stands in its place once
    /// every output runs at full.
    way: Vec<Text>,
    done: bool,
}

impl Laid {
    fn new(
        painter: &egui::Painter,
        width: f32,
        palette: &Palette,
        words: &dyn Words,
        done: bool,
    ) -> Self {
        let inner = width - EDGE_LEFT - EDGE - 2.0 * PAD_X;
        let way = if done {
            wrapped(
                painter,
                words.all_full_done(),
                Face::Body,
                size::BODY,
                palette.ink,
                inner,
                0.0,
            )
        } else {
            vec![Text::new(
                painter,
                words.all_full_do(),
                Face::Body,
                size::TEXT,
                0.0,
                palette.ink_dim,
            )]
        };
        Self {
            name: wrapped(
                painter,
                &format!(" {}", words.state_unreadable()),
                Face::Bold,
                size::BODY,
                palette.ink,
                inner,
                size::BODY,
            ),
            also: wrapped(
                painter,
                words.state_unreadable_why(),
                Face::Body,
                size::BODY,
                palette.ink_dim,
                inner,
                0.0,
            ),
            way,
            done,
        }
    }

    fn button_height() -> f32 {
        line_height(size::TEXT) + 2.0 * (BUTTON_Y + 1.0)
    }

    fn way_height(&self) -> f32 {
        if self.done {
            #[expect(clippy::cast_precision_loss, reason = "a few lines")]
            let lines = self.way.len() as f32;
            line_height(size::BODY) * lines
        } else {
            Self::button_height()
        }
    }

    fn height(&self) -> f32 {
        let line = line_height(size::BODY);
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let lines = (self.name.len() + self.also.len()) as f32;
        2.0 * (EDGE + PAD_Y) + line * lines + STACK_GAP + WAY_GAP + STACK_GAP + self.way_height()
    }
}

/// Draws the band from the top of `column` while the state file could not
/// be read; says where what follows begins.
pub(crate) fn show(
    ui: &Ui,
    column: Rect,
    model: &Model,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    if !unreadable(model) {
        return column.min.y;
    }
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let laid = Laid::new(painter, column.width(), palette, words, all_full(model));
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
    if laid.done {
        for text in &laid.way {
            text.paint_in_line(painter, pos2(left, y), line);
            y += line;
        }
    } else {
        way(ui, pos2(left, y), &laid, model, palette, state);
    }
    rect.max.y + look::GAP
}

/// The way out under the sentence: the button that runs every output at
/// full, and the mark beside it while the right to press it is missing.
fn way(ui: &Ui, at: egui::Pos2, laid: &Laid, model: &Model, palette: &Palette, state: &mut State) {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let (left, y) = (at.x, at.y);
    let manage = can_manage(model);
    let high = Laid::button_height();
    let word_width = laid.way.first().map_or(0.0, Text::width);
    let button = Rect::from_min_size(
        pos2(left, y),
        vec2(word_width + 2.0 * (BUTTON_X + 1.0), high),
    );
    let id = Id::NULL.with("unreadable band all full");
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
    super::access::Told::button(words.all_full_do())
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
    let said = Text::new(
        painter,
        words.all_full_do(),
        Face::Body,
        size::TEXT,
        0.0,
        faded(ink),
    );
    said.paint_in_line(
        painter,
        pos2(button.min.x + 1.0 + BUTTON_X, button.min.y + 1.0 + BUTTON_Y),
        line_height(size::TEXT),
    );
    if manage && activated(ui, &response, false) {
        state
            .requests
            .ask::<methods::ControlsFull>(&Nothing {}, Reply::AllFull);
    }
    if !manage {
        let glyph = explain::glyph(size::BODY);
        explain::show_coloured(
            ui,
            Id::NULL.with("unreadable band all full why"),
            pos2(button.max.x + MARK_GAP, y + (high - glyph) / 2.0),
            size::BODY,
            &explain::Says::about(words, words.needs_manage_all_full(), words.all_full_do()),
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

    fn status(holding: Option<&str>, all_full: bool) -> SystemStatus {
        let mut status: SystemStatus = serde_json::from_value(serde_json::json!({
            "regulating": false, "emergency": false, "emergency_state": "armed",
            "emergency_controls": 0, "uptime_s": 1, "cycles": 1,
        }))
        .expect("a status");
        status.holding = holding.map(str::to_owned);
        status.all_full = all_full;
        status
    }

    /// ADR-0223: the band stands while the service holds for a state file it
    /// could not read, its button takes the right to manage, and it gives way
    /// to what was done once every output runs at full.
    #[test]
    fn the_band_stands_while_the_state_is_unreadable_and_its_button_takes_the_right_to_manage() {
        let mut model = Model {
            status: Some(status(Some("nothing_assigned"), false)),
            connected: true,
            ..Model::default()
        };
        assert!(!unreadable(&model));
        model.status = Some(status(Some("state_unreadable"), false));
        assert!(unreadable(&model));
        assert!(!all_full(&model));
        assert!(!can_manage(&model));
        model.connection = Some(Connection {
            connected: true,
            rights: vec![Right::Read, Right::Operate],
            ..Connection::default()
        });
        assert!(!can_manage(&model), "operating is not enough");
        model.connection = Some(Connection {
            connected: true,
            rights: vec![Right::Read, Right::Operate, Right::Manage],
            ..Connection::default()
        });
        assert!(can_manage(&model));
        model.status = Some(status(Some("state_unreadable"), true));
        assert!(all_full(&model));
        model.connected = false;
        assert!(!can_manage(&model), "nobody to ask without the service");
    }

    /// Decided on 2026-11-12: a refused press is a failure that stays,
    /// worded by its code and the service's reason, in both languages.
    #[test]
    fn a_refused_press_is_said_as_a_failure() {
        use crate::bridge::FailureCode;
        use crate::words::Speech;
        use crate::words::locale::Locale;

        for language in ["de", "en"] {
            let speech = Speech::new(Locale::restore(Some(language), None, "de-DE"));
            let words: &dyn Words = &*speech;
            let mut toasts = Toasts::default();
            refused(
                &Failure::with(
                    FailureCode::Unsupported,
                    serde_json::json!({ "reason": "not_unreadable" }),
                ),
                &mut toasts,
                1.0,
                words,
            );
            refused(
                &Failure::of(FailureCode::Unauthorized),
                &mut toasts,
                2.0,
                words,
            );
            let said: Vec<_> = toasts.failures().collect();
            assert_eq!(said.len(), 2);
            assert!(
                said.iter()
                    .all(|toast| toast.title == words.all_full_not_done())
            );
            assert_eq!(
                said[0].hint.as_deref(),
                Some(
                    words
                        .all_full_refusal("unsupported", Some("not_unreadable"))
                        .as_str()
                )
            );
            assert_eq!(said[1].hint.as_deref(), Some(words.needs_manage_all_full()));
        }
    }

    /// On the tests' window: the band's button sends `controls.full` at
    /// once, with no question in between, and a refusal comes back as a
    /// failure on the screen - again without a question.
    #[cfg(feature = "mock")]
    #[test]
    fn the_button_asks_at_once_and_says_a_refusal() {
        use crate::bridge::FailureCode;
        use crate::mock::address::{Address, RightsWord, Scenario};
        use crate::requests::Reply;
        use crate::testing::Window;
        use egui::accesskit::Role;

        let mut window = Window::open(Address {
            scenario: Scenario::Unreadable,
            rights: RightsWord::Manage,
            ..Address::PLAIN
        });
        window.answer_from_mock();
        let speech = window.state.speech;
        window.press(Role::Button, speech.all_full_do());
        let asked = window.asked();
        assert_eq!(
            asked
                .iter()
                .map(|request| request.method)
                .collect::<Vec<_>>(),
            ["controls.full"]
        );
        assert!(!window.state.focus.covered(), "no question first");
        window.answer(Reply::AllFull, &Err(Failure::of(FailureCode::Timeout)));
        assert!(
            window
                .texts()
                .iter()
                .any(|text| text.contains(speech.all_full_not_done())),
            "{:?}",
            window.texts()
        );
        assert!(!window.state.focus.covered(), "no question after");
    }
}
