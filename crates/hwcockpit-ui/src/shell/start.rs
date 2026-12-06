// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The start screen (ADR-0156): what the window shows while it gets ready,
//! instead of a window that fills itself in.
//!
//! The emblem, the name and the place for the steps; what each step is and
//! when the start ends; and how the screen goes.
//!
//! # The steps, and the three endings
//!
//! Five steps, each done when the model says so - the connection, the
//! machine's description, the layout with a frame in it, the configuration,
//! the hour on record - in the order the bridge brings them (`session` in
//! `bridge.rs`: the description, the connection and the layout together,
//! then the profiles from the configuration, then frames between the hour's
//! batches, and the hour whole after its last one). The start ends `ready`
//! when every step is done, `unreachable` at once when the bridge says why it
//! has no connection, and at `limit` three seconds after the window opened,
//! whatever is missing. Then the moment each step was done goes to the log,
//! once, as `start_measured`.
//!
//! # Behind it, to a screen reader, and in the system's settings
//!
//! - **The window behind is not drawn while the screen stands**: nothing of
//!   it can be reached, and egui has nothing to build ahead. It is drawn
//!   from the moment the screen goes, under the screen's fading ground.
//! - **To a screen reader** (`access.rs`) the steps are a list named
//!   `START_STEPS`, each step its name and its state in words, and the step
//!   under way is said in the screen's status region; the bar is hidden, as
//!   the list says what it counts.
//! - **Reduced motion**: with Windows' animation effects off no fade, no
//!   pulse and no growing bar ([`Start::reduced`]), as in the pictures
//!   ([`Start::still`]), which are taken with every animation stopped.
//! - **A contrast theme**: the bar is an
//!   outline of `CanvasText` on `Canvas` with its filling in `Highlight`;
//!   the text and the marks are text and take the system's colour.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{CornerRadius, Rect, Sense, Ui, ViewportCommand, pos2, vec2};

use super::icons;
use super::text::{Face, Text, line_height};
use crate::look::{self, Palette, size};
use crate::model::Model;
use crate::words::{Words, shared};

/// How long the screen stands at most, in seconds since the window opened.
pub(crate) const LIMIT: f64 = 3.0;

/// How long the screen's ground takes to fade, in seconds: `look::DUR`.
const LEAVING: f64 = 0.24;

/// One way of the running mark's pulse, in seconds, eased in and out and
/// back again without end, to an opacity of 0.35.
const PULSE: f64 = 0.9;
const PULSE_LOW: f32 = 0.35;

/// The emblem's side, "the 64 px drawing at 48".
const EMBLEM: f32 = 48.0;

/// The place for the steps: 280 px wide, as tall as five of them and the
/// bar.
const PROGRESS_WIDTH: f32 = 280.0;
const PROGRESS_HEIGHT: f32 = 150.0;

/// The bar's height and its corner.
const BAR: f32 = 4.0;

/// A step of the start, in the order the screen shows them and the log
/// names them (`STEP_NAMES`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StepName {
    Connected,
    Described,
    Sensors,
    Configured,
    Hour,
}

impl StepName {
    const ALL: [Self; 5] = [
        Self::Connected,
        Self::Described,
        Self::Sensors,
        Self::Configured,
        Self::Hour,
    ];

    /// What the screen calls it.
    fn word(self, words: &dyn Words) -> &'static str {
        match self {
            Self::Connected => words.start_connected(),
            Self::Described => words.start_described(),
            Self::Sensors => words.start_sensors(),
            Self::Configured => words.start_configured(),
            Self::Hour => words.start_hour(),
        }
    }

    /// What the log calls it.
    fn key(self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::Described => "described",
            Self::Sensors => "sensors",
            Self::Configured => "configured",
            Self::Hour => "hour",
        }
    }
}

/// Where a step stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StepState {
    Waiting,
    Running,
    Done,
    Failed,
}

impl StepState {
    /// The mark before the name: text.
    fn mark(self) -> &'static str {
        match self {
            Self::Waiting => "○",
            Self::Running => "●",
            Self::Done => "✓",
            Self::Failed => "✕",
        }
    }
}

/// How the start ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ending {
    Ready,
    Unreachable,
    Limit,
}

impl Ending {
    fn key(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Unreachable => "unreachable",
            Self::Limit => "limit",
        }
    }
}

/// Whether the service cannot be reached, as the connection says it: the
/// bridge sets a problem only once a session has failed.
fn unreachable(model: &Model) -> bool {
    !model.connected
        && model
            .connection
            .as_ref()
            .is_some_and(|connection| connection.problem.is_some())
}

/// The steps and where each stands: done
/// when the model says so; the connection failed where it is unreachable;
/// the others running once the connection stands - the bridge asks for the
/// rest at once - and waiting while it does not.
pub(crate) fn steps(model: &Model) -> [(StepName, StepState); 5] {
    let connected = model.connected;
    let unreachable = unreachable(model);
    StepName::ALL.map(|name| {
        let done = match name {
            StepName::Connected => connected,
            StepName::Described => model.info.is_some(),
            StepName::Sensors => model.layout.is_some() && model.controls.is_some(),
            StepName::Configured => model.configured,
            StepName::Hour => model.hour_heard,
        };
        let state = if done {
            StepState::Done
        } else if name == StepName::Connected {
            if unreachable {
                StepState::Failed
            } else {
                StepState::Running
            }
        } else if connected {
            StepState::Running
        } else {
            StepState::Waiting
        };
        (name, state)
    })
}

/// How the start ended, or nothing while it goes on (`ending`): unreachable
/// before everything else, ready when every step is done, and the limit.
pub(crate) fn ending(model: &Model, late: bool) -> Option<Ending> {
    if unreachable(model) {
        return Some(Ending::Unreachable);
    }
    if steps(model)
        .iter()
        .all(|(_, state)| *state == StepState::Done)
    {
        return Some(Ending::Ready);
    }
    late.then_some(Ending::Limit)
}

/// What the screen shows this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Shown {
    /// It stands, over everything: the window behind is not drawn.
    Standing,
    /// It fades: the window is drawn, and the ground over it at this
    /// opacity, with nothing on it.
    Leaving(f32),
    /// It is gone.
    Gone,
}

/// The start screen of one window, from its opening to its going.
#[derive(Debug, Clone, Default)]
pub(crate) struct Start {
    /// When the window began, by egui's clock - its input's `time`.
    began: Option<f64>,
    /// When each step was done, and since when each has been running.
    done_at: [Option<f64>; 5],
    running_since: [Option<f64>; 5],
    /// How it ended, and when.
    ended: Option<(Ending, f64)>,
    /// The bar's filling: from what share, to what, since when.
    bar: (f32, f32, f64),
    /// Nothing moves: no pulse, no growing bar, no fade - the pictures,
    /// which are taken with every animation stopped.
    pub(crate) still: bool,
    /// Nothing moves either, because Windows asks for no animation
    /// (`look::still`); unlike [`Self::still`], the screen is still drawn
    /// again at its limit.
    pub(crate) reduced: bool,
}

impl Start {
    /// The screen of a window that has just opened.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// The screen of a window that began at `began`, drawn still - for a
    /// picture of it at a moment after (`pictures.rs`).
    #[cfg(test)]
    #[cfg(feature = "mock")]
    pub(crate) fn still_since(began: f64) -> Self {
        Self {
            began: Some(began),
            still: true,
            ..Self::default()
        }
    }

    /// Whether anything on it moves.
    fn moves(&self) -> bool {
        !self.still && !self.reduced
    }

    /// Follows the model at `time`, in seconds by egui's clock, and says
    /// what to show. Notes the moments the steps are done at, and writes
    /// them to the log once the start has ended.
    pub(crate) fn follow(&mut self, model: &Model, time: f64) -> Shown {
        let began = *self.began.get_or_insert(time);
        let steps = steps(model);
        for (index, (_, state)) in steps.iter().enumerate() {
            if *state == StepState::Done {
                self.done_at[index].get_or_insert(time);
            }
            if *state == StepState::Running {
                self.running_since[index].get_or_insert(time);
            } else {
                self.running_since[index] = None;
            }
        }
        let share = share(&steps);
        if (share - self.bar.1).abs() > f32::EPSILON {
            self.bar = (self.filled(time), share, time);
        }
        if self.ended.is_none()
            && let Some(ending) = ending(model, time - began >= LIMIT)
        {
            self.ended = Some((ending, time));
            self.report(ending, began);
        }
        match self.ended {
            None => Shown::Standing,
            Some(_) if !self.moves() => Shown::Gone,
            Some((_, at)) => {
                let progress = (time - at) / LEAVING;
                if progress >= 1.0 {
                    Shown::Gone
                } else {
                    #[expect(clippy::cast_possible_truncation, reason = "a share of a fade")]
                    let eased = look::eased(look::EASE_OUT, progress as f32);
                    Shown::Leaving(1.0 - eased)
                }
            }
        }
    }

    /// Whether the start is over and the screen gone.
    pub(crate) fn gone(&self, time: f64) -> bool {
        match self.ended {
            None => false,
            Some(_) if !self.moves() => true,
            Some((_, at)) => time - at >= LEAVING,
        }
    }

    /// How long until the screen has to be drawn again without anything
    /// else happening, in seconds: the limit, or at once while something on
    /// it moves.
    pub(crate) fn again_in(&self, time: f64) -> Option<f64> {
        if self.still {
            return None;
        }
        if let Some((_, at)) = self.ended {
            return (time - at < LEAVING).then_some(0.0);
        }
        let moving = self.moves()
            && (self.running_since.iter().any(Option::is_some) || time - self.bar.2 < LEAVING);
        let limit = self.began.map_or(LIMIT, |began| began + LIMIT - time);
        Some(if moving { 0.0 } else { limit.max(0.0) })
    }

    /// How much of the bar is filled at `time`, moving over `look::DUR`
    /// with `look::EASE_OUT`.
    fn filled(&self, time: f64) -> f32 {
        let (from, to, since) = self.bar;
        if !self.moves() {
            return to;
        }
        #[expect(clippy::cast_possible_truncation, reason = "a share of a transition")]
        let progress = ((time - since) / LEAVING) as f32;
        from + (to - from) * look::eased(look::EASE_OUT, progress)
    }

    /// The running mark's opacity at `time` (`start-running`).
    fn pulse(&self, index: usize, time: f64) -> f32 {
        let Some(since) = self.running_since.get(index).copied().flatten() else {
            return 1.0;
        };
        if !self.moves() {
            return 1.0;
        }
        let phase = ((time - since) / PULSE).max(0.0);
        let way = phase.floor();
        #[expect(clippy::cast_possible_truncation, reason = "a share of a pulse")]
        let within = (phase - way) as f32;
        // Every second way runs back (`alternate`).
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a count of ways, positive and small"
        )]
        let back = (way as u64) % 2 == 1;
        let eased = look::eased(look::EASE_IN_OUT, within);
        let eased = if back { 1.0 - eased } else { eased };
        1.0 - (1.0 - PULSE_LOW) * eased
    }

    /// The moments the steps were done at, and how the start ended, to the
    /// log at `info`: `connected=12 described=12 …`, in whole milliseconds
    /// since the window began.
    fn report(&self, ending: Ending, began: f64) {
        let said = StepName::ALL
            .iter()
            .zip(self.done_at)
            .filter_map(|(name, at)| {
                let at = at?;
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "milliseconds of a start, positive and small"
                )]
                let ms = ((at - began).max(0.0) * 1000.0).round() as u64;
                Some(format!("{}={ms}", name.key()))
            })
            .collect::<Vec<_>>()
            .join(" ");
        tracing::info!(steps = %said, ended = ending.key(), "the window's start");
    }
}

/// Done of shown, for the bar: a count of steps and never a per cent.
fn share(steps: &[(StepName, StepState); 5]) -> f32 {
    let done = steps
        .iter()
        .filter(|(_, state)| *state == StepState::Done)
        .count();
    let done = u16::try_from(done).unwrap_or(5);
    f32::from(done) / 5.0
}

/// Draws the screen over `screen`: the ground, and on it the emblem, the
/// name, the steps and the bar - or, while it leaves, the ground alone at
/// the opacity it has come to.
#[expect(
    clippy::too_many_arguments,
    reason = "the screen's place, its state, the moment and its words"
)]
pub(crate) fn show(
    ui: &Ui,
    screen: Rect,
    start: &Start,
    shown: Shown,
    model: &Model,
    palette: &Palette,
    time: f64,
    words: &dyn Words,
) {
    let painter = ui.painter();
    match shown {
        Shown::Gone => {}
        Shown::Leaving(opacity) => {
            // What stands on it goes at once, and it takes no press.
            painter.rect_filled(
                screen,
                CornerRadius::ZERO,
                palette.bg.gamma_multiply(opacity),
            );
        }
        Shown::Standing => {
            painter.rect_filled(screen, CornerRadius::ZERO, palette.bg);
            // Pressed anywhere, it moves the window: the window has no title
            // bar while this stands.
            let ground = ui.interact(screen, ui.scope_id().with("start"), Sense::DRAG);
            if ground.drag_started() {
                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
            }
            // A region named by the brand under the emblem, so that what
            // stands here is inside a landmark while it stands.
            super::access::Told::new(egui::Role::Region)
                .named(shared::BRAND)
                .container()
                .keeps_texts()
                .at(ui, ui.scope_id().with("start region"), screen);
            standing(ui, screen, start, model, palette, time, words);
        }
    }
}

/// The screen while it stands: a column, centred both ways, 16 px between
/// its three parts.
#[expect(
    clippy::too_many_lines,
    reason = "the screen's three parts in their order, the steps with their words"
)]
fn standing(
    ui: &Ui,
    screen: Rect,
    start: &Start,
    model: &Model,
    palette: &Palette,
    time: f64,
    words: &dyn Words,
) {
    let painter = ui.painter();
    let gap = look::SPACE[7];
    let brand_line = line_height(size::BIG);
    let height = EMBLEM + gap + brand_line + gap + PROGRESS_HEIGHT;
    let centre = screen.center().x;
    let mut y = screen.center().y - height / 2.0;

    icons::emblem_large(
        ui,
        Rect::from_min_size(pos2(centre - EMBLEM / 2.0, y), vec2(EMBLEM, EMBLEM)),
    );
    y += EMBLEM + gap;

    // The name as the header writes it, at the window's largest size:
    // semibold, letters 0.1 em apart.
    let brand = Text::new(
        painter,
        shared::BRAND,
        Face::Semibold,
        size::BIG,
        0.1 * size::BIG,
        palette.ink,
    );
    brand.paint_in_line(painter, pos2(centre - brand.width() / 2.0, y), brand_line);
    y += brand_line + gap;

    // The steps: a column, 4 px apart; each a row on one baseline, the mark
    // in a column of 1.2 em, 8 px before the name.
    let width = PROGRESS_WIDTH.min(screen.width() - 2.0 * gap);
    let left = centre - width / 2.0;
    let line = line_height(size::BODY);
    let mark_width = 1.2 * size::BODY;
    let steps = steps(model);
    // To a screen reader the list of the steps (`START_STEPS`), each with
    // its state in words after its name, and the step under way said once
    // in the screen's status region; the bar is hidden.
    let list = Rect::from_min_size(
        pos2(left, y),
        vec2(width, 5.0 * line + 4.0 * look::SPACE[1]),
    );
    super::access::Told::new(egui::Role::List)
        .named(words.start_steps())
        .container()
        .keeps_texts()
        .at(ui, ui.scope_id().with("start steps"), list);
    let under_way = steps
        .iter()
        .find(|(_, state)| *state == StepState::Running)
        .map_or("", |(name, _)| name.word(words));
    super::access::region(
        ui,
        ui.scope_id().with("start said"),
        Rect::from_min_size(pos2(left, list.max.y), vec2(1.0, 1.0)),
        super::access::Tone::Status,
        under_way,
    );
    for (index, (name, state)) in steps.iter().enumerate() {
        let top = y + f32::from(u8::try_from(index).unwrap_or(0)) * (line + look::SPACE[1]);
        let said = words.start_step_state(match state {
            StepState::Waiting => "waiting",
            StepState::Running => "running",
            StepState::Done => "done",
            StepState::Failed => "failed",
        });
        super::access::Told::new(egui::Role::ListItem)
            .named(&format!("{} {said}", name.word(words)))
            .at(
                ui,
                ui.scope_id().with(("start step", index)),
                Rect::from_min_size(pos2(left, top), vec2(width, line)),
            );
        let (mark_colour, name_colour) = match state {
            StepState::Waiting => (palette.ink_faint, palette.ink_dim),
            StepState::Running => (
                palette.accent.gamma_multiply(start.pulse(index, time)),
                palette.ink,
            ),
            StepState::Done => (palette.good, palette.ink),
            StepState::Failed => (palette.bad, palette.ink_dim),
        };
        let mark = Text::new(
            painter,
            state.mark(),
            Face::Body,
            size::BODY,
            0.0,
            mark_colour,
        );
        mark.paint_in_line(
            painter,
            pos2(left + (mark_width - mark.width()) / 2.0, top),
            line,
        );
        Text::new(
            painter,
            name.word(words),
            Face::Body,
            size::BODY,
            0.0,
            name_colour,
        )
        .paint_in_line(painter, pos2(left + mark_width + look::SPACE[3], top), line);
    }
    let bar_top = y + 5.0 * line + 4.0 * look::SPACE[1] + look::SPACE[5];
    let bar = Rect::from_min_size(pos2(left, bar_top), vec2(width, BAR));
    // In a contrast theme an outline of `CanvasText` round `Canvas`: the
    // bar's ground would be `Canvas` and vanish.
    match palette.forced {
        Some(system) => {
            painter.rect_filled(bar, CornerRadius::same(2), system.canvas);
            painter.rect_stroke(
                bar,
                CornerRadius::same(2),
                egui::Stroke::new(1.0, system.canvas_text),
                egui::StrokeKind::Inside,
            );
        }
        None => {
            painter.rect_filled(bar, CornerRadius::same(2), palette.line);
        }
    }
    let filled = start.filled(time).clamp(0.0, 1.0);
    if filled > 0.0 {
        // Scaled from the left inside a bar that clips it to its corners.
        let fill = Rect::from_min_size(bar.min, vec2(width * filled, BAR));
        let corner = if filled >= 1.0 {
            CornerRadius::same(2)
        } else {
            CornerRadius {
                nw: 2,
                sw: 2,
                ne: 0,
                se: 0,
            }
        };
        painter.rect_filled(fill, corner, palette.mark(palette.accent));
    }
}

#[cfg(test)]
mod tests {
    use hwcockpit_ipc::{Layout, SystemInfo};

    use super::*;
    use crate::bridge::{Connection, FailureCode};

    fn connected() -> Connection {
        Connection {
            connected: true,
            ..Connection::default()
        }
    }

    fn states(model: &Model) -> Vec<StepState> {
        steps(model).iter().map(|(_, state)| *state).collect()
    }

    /// What the made-up machine says of itself (`mock/golden.json`).
    fn info() -> SystemInfo {
        let golden: serde_json::Value =
            serde_json::from_str(include_str!("../mock/golden.json")).expect("the file is JSON");
        serde_json::from_value(golden["opened"][0]["info"].clone()).expect("a description")
    }

    #[test]
    fn before_the_bridge_has_said_anything_the_connection_is_running() {
        use StepState::{Running, Waiting};
        let model = Model::default();
        assert_eq!(
            states(&model),
            [Running, Waiting, Waiting, Waiting, Waiting]
        );
        assert_eq!(ending(&model, false), None);
        assert_eq!(ending(&model, true), Some(Ending::Limit));
    }

    #[test]
    fn the_steps_are_done_in_the_bridge_s_order() {
        use StepState::{Done, Running};
        let mut model = Model {
            connected: true,
            connection: Some(connected()),
            info: Some(info()),
            ..Model::default()
        };
        assert_eq!(states(&model)[..2], [Done, Done]);
        assert_eq!(states(&model)[2..], [Running, Running, Running]);
        model.layout = Some(Layout {
            layout: 1,
            sensors: Vec::new(),
            controls: Vec::new(),
        });
        // A layout alone is not the sensors: a frame counted in it is.
        assert_eq!(states(&model)[2], Running);
        model.controls = Some(Vec::new());
        model.configured = true;
        assert_eq!(states(&model)[..4], [Done, Done, Done, Done]);
        assert_eq!(ending(&model, false), None);
        // The hour, last, ends it ready - before the limit or after.
        model.hour_heard = true;
        assert_eq!(ending(&model, false), Some(Ending::Ready));
        assert_eq!(ending(&model, true), Some(Ending::Ready));
    }

    #[test]
    fn a_service_that_cannot_be_reached_ends_it_at_once() {
        let model = Model {
            connection: Some(Connection {
                connected: false,
                problem: Some(FailureCode::Unreachable),
                ..Connection::default()
            }),
            ..Model::default()
        };
        assert_eq!(steps(&model)[0].1, StepState::Failed);
        assert!(
            steps(&model)[1..]
                .iter()
                .all(|(_, state)| *state == StepState::Waiting)
        );
        assert_eq!(ending(&model, false), Some(Ending::Unreachable));
    }

    #[test]
    fn the_screen_stands_until_the_limit_and_then_fades() {
        let model = Model::default();
        let mut start = Start::new();
        assert_eq!(start.follow(&model, 10.0), Shown::Standing);
        assert_eq!(start.follow(&model, 12.9), Shown::Standing);
        assert!(!start.gone(12.9));
        // Three seconds after the window began, whatever is missing.
        let Shown::Leaving(opacity) = start.follow(&model, 13.0) else {
            panic!("leaving at the limit");
        };
        assert!((opacity - 1.0).abs() < 1e-6);
        let Shown::Leaving(opacity) = start.follow(&model, 13.12) else {
            panic!("still leaving");
        };
        assert!(opacity > 0.0 && opacity < 0.5, "{opacity}");
        assert_eq!(start.follow(&model, 13.25), Shown::Gone);
        assert!(start.gone(13.25));
    }

    #[test]
    fn still_it_goes_at_once_and_the_bar_is_where_it_ends() {
        let mut model = Model {
            connected: true,
            connection: Some(connected()),
            ..Model::default()
        };
        let mut start = Start {
            still: true,
            ..Start::new()
        };
        assert_eq!(start.follow(&model, 0.0), Shown::Standing);
        assert!((start.filled(0.0) - 0.2).abs() < 1e-6);
        assert!((start.pulse(1, 0.45) - 1.0).abs() < 1e-6);
        model.connection = None;
        model.connected = false;
        assert_eq!(start.follow(&model, 3.0), Shown::Gone);
    }

    /// With Windows' animations off: no pulse, no growing bar, no fade - and the screen is
    /// still drawn again at its limit, unlike in a picture.
    #[test]
    fn reduced_motion_holds_it_still_and_it_still_ends_at_the_limit() {
        let model = Model {
            connected: true,
            connection: Some(connected()),
            ..Model::default()
        };
        let mut start = Start {
            reduced: true,
            ..Start::new()
        };
        assert_eq!(start.follow(&model, 10.0), Shown::Standing);
        assert!((start.filled(10.0) - 0.2).abs() < 1e-6);
        assert!((start.pulse(1, 10.45) - 1.0).abs() < 1e-6);
        assert_eq!(start.again_in(10.5), Some(2.5));
        assert_eq!(start.follow(&model, 13.0), Shown::Gone);
        assert!(start.gone(13.0));
    }

    /// What a screen reader is told of the screen standing over `model`:
    /// each node's role and name, in order.
    fn told(model: &Model) -> Vec<(egui::accesskit::Role, String)> {
        let speech = crate::words::Speech::default();
        let start = Start::new();
        let ctx = egui::Context::default();
        let tree = crate::shell::access::tests::tree_of(&ctx, |ui| {
            let screen = ui.max_rect();
            show(
                ui,
                screen,
                &start,
                Shown::Standing,
                model,
                &look::DARK,
                0.0,
                &*speech,
            );
        });
        crate::shell::access::tests::spoken(&tree)
            .into_iter()
            .map(|(_, role, name)| (role, name))
            .collect()
    }

    /// "Puts the window out of reach and
    /// names the steps": the steps in their order, the first under way, in
    /// a list a screen reader is told; the step under way said in the
    /// screen's status region; the bar not read. (Out of reach: the window
    /// is not drawn behind the screen at all, and the screen takes every
    /// press, `show`.)
    #[test]
    fn the_screen_names_the_steps_and_the_one_under_way() {
        use egui::accesskit::Role;
        let told = told(&Model::default());
        let items: Vec<&str> = told
            .iter()
            .filter(|(role, _)| *role == Role::ListItem)
            .map(|(_, name)| name.as_str())
            .collect();
        assert_eq!(
            items,
            [
                "Mit dem Dienst verbinden läuft",
                "Rechner beschreiben wartet",
                "Sensoren wartet",
                "Konfiguration wartet",
                "Letzte Stunde wartet",
            ]
        );
        assert!(told.contains(&(Role::List, "Fenster wird vorbereitet".to_owned())));
        assert!(told.contains(&(Role::Status, "Mit dem Dienst verbinden".to_owned())));
        // The screen a region named by its brand.
        assert!(told.contains(&(Role::Region, shared::BRAND.to_owned())));
        assert!(
            told.iter().all(|(role, _)| matches!(
                role,
                Role::Region | Role::List | Role::ListItem | Role::Status | Role::Label
            )),
            "{told:?}"
        );
    }

    /// "says the step under way, and not every tick": connected, the
    /// region says the machine's description is under way; the sensors'
    /// layout arriving moves nothing it says.
    #[test]
    fn the_screen_says_the_step_under_way_and_not_every_tick() {
        use egui::accesskit::Role;
        let mut model = Model {
            connected: true,
            connection: Some(connected()),
            ..Model::default()
        };
        let said = |model: &Model| {
            told(model)
                .into_iter()
                .filter(|(role, _)| *role == Role::Status)
                .map(|(_, name)| name)
                .collect::<Vec<_>>()
        };
        assert_eq!(said(&model), ["Rechner beschreiben"]);
        model.layout = Some(Layout {
            layout: 1,
            sensors: Vec::new(),
            controls: Vec::new(),
        });
        assert_eq!(said(&model), ["Rechner beschreiben"]);
    }

    /// "Lost after it was ready is not a second
    /// report": the start ends ready once; a connection lost afterwards
    /// ends nothing again, and the moment it ended stays where it was.
    #[test]
    fn a_connection_lost_after_ready_is_no_second_ending() {
        let ready = Model {
            connected: true,
            connection: Some(connected()),
            info: Some(info()),
            layout: Some(Layout {
                layout: 1,
                sensors: Vec::new(),
                controls: Vec::new(),
            }),
            controls: Some(Vec::new()),
            configured: true,
            hour_heard: true,
            ..Model::default()
        };
        let mut start = Start::new();
        start.follow(&ready, 1.0);
        assert_eq!(start.ended, Some((Ending::Ready, 1.0)));
        let lost = Model {
            connection: Some(Connection {
                connected: false,
                problem: Some(FailureCode::Unreachable),
                ..Connection::default()
            }),
            ..Model::default()
        };
        assert_eq!(ending(&lost, false), Some(Ending::Unreachable));
        start.follow(&lost, 2.0);
        assert_eq!(start.ended, Some((Ending::Ready, 1.0)));
    }

    #[test]
    fn the_running_mark_pulses_to_a_third_and_back() {
        let model = Model {
            connected: true,
            connection: Some(connected()),
            ..Model::default()
        };
        let mut start = Start::new();
        start.follow(&model, 0.0);
        assert!((start.pulse(1, 0.0) - 1.0).abs() < 1e-6);
        assert!((start.pulse(1, 0.9) - PULSE_LOW).abs() < 1e-3);
        assert!((start.pulse(1, 1.8) - 1.0).abs() < 1e-3);
        // A step that is done does not pulse.
        assert!((start.pulse(0, 0.45) - 1.0).abs() < 1e-6);
    }
}

/// "Does not scroll sideways in the narrowest window", on the window against the
/// made-up service (`testing.rs`): the screen standing two seconds into a
/// start whose hour is stuck (`--mock-boot=stuck`), in a window of 760 by
/// 520, the least the window takes - nothing it paints or tells of
/// reaches past the window's right edge.
#[cfg(test)]
#[cfg(feature = "mock")]
mod measured {
    use super::{BAR, Start};
    use crate::mock::address::{Address, Boot};
    use crate::testing::Opening;

    /// "Is drawn in the dark theme where the system is dark, and keeps its
    /// bar in forced colours": on a dark Windows the screen's ground is the
    /// dark theme's `bg`, rgb(13, 16, 20); in a contrast theme the bar keeps
    /// an edge of `CanvasText` round its `Canvas`, and its fill is drawn in
    /// `Highlight`.
    #[test]
    fn it_is_drawn_dark_where_the_system_is_dark_and_keeps_its_bar_in_a_contrast_theme() {
        let mut dark = Opening::default()
            .address(Address {
                boot: Boot::Stuck,
                ..Address::PLAIN
            })
            .seconds(2)
            .open();
        dark.state.start = Some(Start::new());
        dark.run(2);
        let size = dark.size();
        assert!(
            dark.drawn().iter().any(|each| {
                each.fill == Some(egui::Color32::from_rgb(13, 16, 20))
                    && each.rect.width() >= size.x
                    && each.rect.height() >= size.y
            }),
            "the screen's dark ground"
        );
        for system in [crate::look::CONTRAST_BLACK, crate::look::CONTRAST_WHITE] {
            let mut window = Opening::default()
                .address(Address {
                    boot: Boot::Stuck,
                    ..Address::PLAIN
                })
                .seconds(2)
                .forced(system)
                .open();
            window.state.start = Some(Start::new());
            window.run(2);
            let drawn = window.drawn();
            let bar = drawn
                .iter()
                .find(|each| {
                    (each.rect.height() - BAR).abs() < 0.6 && each.edge == Some(system.canvas_text)
                })
                .unwrap_or_else(|| panic!("the bar with its edge: {drawn:#?}"));
            assert!(
                drawn
                    .iter()
                    .any(|each| each.rect == bar.rect && each.fill == Some(system.canvas)),
                "the bar's ground"
            );
            let fill = drawn
                .iter()
                .find(|each| {
                    each.fill == Some(system.highlight)
                        && bar.rect.expand(0.5).contains_rect(each.rect)
                })
                .unwrap_or_else(|| panic!("the bar's fill"));
            assert!(fill.rect.width() > 0.0, "{fill:?}");
        }
    }

    #[test]
    fn it_does_not_scroll_sideways_in_the_narrowest_window() {
        let mut window = Opening::default()
            .address(Address {
                boot: Boot::Stuck,
                ..Address::PLAIN
            })
            .seconds(2)
            .size(760.0, 520.0)
            .open();
        window.state.start = Some(Start::new());
        window.run(2);
        assert!(
            window.state.start.is_some(),
            "the screen stands while the hour is stuck"
        );
        assert!(
            window
                .texts()
                .iter()
                .any(|text| text == crate::words::shared::BRAND),
            "the screen's name is painted"
        );
        let drawn = window.drawn();
        assert!(drawn.len() > 5, "{drawn:#?}");
        for each in drawn {
            assert!(each.rect.max.x <= 760.5, "{each:?}");
        }
        for widget in window.widgets() {
            assert!(widget.rect.max.x <= 760.5, "{widget:?}");
        }
    }
}
