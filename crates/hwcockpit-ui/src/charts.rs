// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window's charts, shared by the pages, and the hour they draw
//! (`history.rs`, the recorder).
//!
//! Painted with egui's painter, not with `egui_plot`: the padding, the
//! ticks and the pixels a line's points are rounded to are the window's own
//! (`plot.rs`). `egui_plot` lays its own axes out, and a second library of
//! charts would be one more dependency for what is a few hundred lines of
//! arithmetic.
//!
//! The arithmetic modules hold no egui (`band.rs`, `axis_unit.rs`,
//! `marks.rs`, `text.rs`, `spark.rs`, `hourchart.rs`, `ring.rs`, `slots.rs`,
//! `plot.rs`); the drawing modules draw what those work out (`chart.rs`,
//! `swatch.rs`, `sparkline.rs`, `hour_chart.rs`, `ring_chart.rs`, `arc.rs`,
//! `output.rs`).

pub(crate) mod arc;
pub(crate) mod axis_unit;
pub(crate) mod band;
pub(crate) mod chart;
pub(crate) mod history;
pub(crate) mod hour_chart;
pub(crate) mod hourchart;
pub(crate) mod marks;
pub(crate) mod output;
pub(crate) mod paint;
pub(crate) mod plot;
pub(crate) mod ring;
pub(crate) mod ring_chart;
pub(crate) mod slots;
pub(crate) mod spans;
pub(crate) mod spark;
pub(crate) mod sparkline;
pub(crate) mod swatch;
pub(crate) mod text;

/// A window to draw the charts' tests in: a context with the window's fonts
/// and glyphs, and a frame of it run with these events.
#[cfg(test)]
pub(crate) mod testing {
    use egui::{Context, Event, Modifiers, Pos2, RawInput, Rect, Ui, vec2};

    /// A context as the window sets it up, in its dark theme.
    pub(crate) fn context() -> Context {
        let ctx = Context::default();
        crate::look::apply(&ctx, true);
        ctx
    }

    /// One frame of 1240 by 760 at `time`, with these events, drawn by
    /// `draw`; says what it painted.
    pub(crate) fn frame(
        ctx: &Context,
        time: f64,
        events: Vec<Event>,
        mut draw: impl FnMut(&Ui),
    ) -> Vec<egui::epaint::ClippedShape> {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 760.0))),
            time: Some(time),
            events,
            ..RawInput::default()
        };
        let mut output = ctx.run_ui(input, |ui| draw(ui));
        output.textures_delta.clear();
        output.shapes
    }

    /// One frame as [`frame`] runs it, with a screen reader asking: what it
    /// painted, and the tree it told - the second pass, as egui keeps nodes
    /// from the pass after it was asked, the events in the first.
    pub(crate) fn told(
        ctx: &Context,
        time: f64,
        events: Vec<Event>,
        mut draw: impl FnMut(&Ui),
    ) -> (
        Vec<egui::epaint::ClippedShape>,
        egui_kittest::kittest::State,
    ) {
        ctx.enable_accesskit();
        let mut shapes = Vec::new();
        let mut update = None;
        for (pass, events) in [events, Vec::new()].into_iter().enumerate() {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 760.0))),
                #[expect(clippy::cast_precision_loss, reason = "two passes")]
                time: Some(time + pass as f64 * 0.001),
                events,
                ..RawInput::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                crate::shell::access::begin(ui.ctx());
                draw(ui);
                crate::shell::access::finish(ui.ctx());
            });
            output.textures_delta.clear();
            shapes = output.shapes;
            update = output.platform_output.accesskit_update;
        }
        (
            shapes,
            egui_kittest::kittest::State::new(update.expect("a tree, with a screen reader asking")),
        )
    }

    /// Every text these shapes paint, with the box of its galley.
    pub(crate) fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Rect)> {
        shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    Rect::from_min_size(text.pos, text.galley.size()),
                )),
                _ => None,
            })
            .collect()
    }

    /// What a screen reader reads of a tree, node by node: its role, its
    /// name or its value, and what describes it, the hidden ones and egui's
    /// own containers left out.
    pub(crate) fn read(
        state: &egui_kittest::kittest::State,
    ) -> Vec<(egui::accesskit::Role, String, Option<String>)> {
        fn walk(
            node: &egui_kittest::kittest::AccessKitNode<'_>,
            into: &mut Vec<(egui::accesskit::Role, String, Option<String>)>,
        ) {
            for child in node.children() {
                if child.is_hidden() {
                    continue;
                }
                if child.role() == egui::accesskit::Role::GenericContainer {
                    walk(&child, into);
                    continue;
                }
                into.push((
                    child.role(),
                    child.label().or_else(|| child.value()).unwrap_or_default(),
                    child.description(),
                ));
                walk(&child, into);
            }
        }
        let mut nodes = Vec::new();
        walk(&state.root(), &mut nodes);
        nodes
    }

    /// What the first slider of a tree tells a screen reader of a chart.
    #[derive(Debug, Clone, PartialEq)]
    pub(crate) struct Slider {
        pub(crate) name: Option<String>,
        pub(crate) value: Option<String>,
        pub(crate) description: Option<String>,
        pub(crate) now: Option<f64>,
        pub(crate) last: Option<f64>,
    }

    /// The first slider of a tree.
    pub(crate) fn slider(state: &egui_kittest::kittest::State) -> Option<Slider> {
        fn find(node: &egui_kittest::kittest::AccessKitNode<'_>) -> Option<Slider> {
            node.children().find_map(|child| {
                if child.role() == egui::accesskit::Role::Slider {
                    Some(Slider {
                        name: child.label(),
                        value: child.value(),
                        description: child.description(),
                        now: child.numeric_value(),
                        last: child.max_numeric_value(),
                    })
                } else {
                    find(&child)
                }
            })
        }
        find(&state.root())
    }

    /// A key pressed with nothing held.
    pub(crate) fn key(key: egui::Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }
}
