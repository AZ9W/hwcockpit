// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The whole window against the made-up service, for tests: one tool for
//! the tests that press, type, resize and look.
//!
//! [`Opening`] says where the window opens - the made-up service's switches
//! (`mock/address.rs`), the instant and the second it is drawn at, the page,
//! the size - and [`Window`] is the window then: the frame drawn by
//! `app::content` as `App::paint` draws it, on egui's own input, with the
//! made-up service's model at that moment (`mock::model_after`).
//!
//! # What it offers
//!
//! - **Time:** each frame moves egui's clock on by [`STEP`]; [`Window::run_to`]
//!   runs frames to a moment, the model read again from the made-up service
//!   at every whole second it passes; [`Window::leap_to`] puts the clock
//!   forward with one frame, the model left standing; [`Window::pass_to`]
//!   puts it forward with the model read there, for what the made-up
//!   service does over a minute.
//! - **The window's size:** [`Window::resize`], within a test as a person
//!   drags it; [`Window::minimise`], as Windows hides it;
//!   [`Window::maximise`], as Windows reports it maximised; [`Opening::zoom`]
//!   opens it zoomed.
//! - **Keys:** [`Window::key`], [`Window::key_with`] (Ctrl is [`CTRL`], as
//!   egui-winit reports it on Windows), [`Window::held`] for a key held down
//!   until it repeats, [`Window::type_text`].
//! - **The pointer:** [`Window::press_at`] a point, [`Window::press`] a
//!   control by its role and name, [`Window::hover`], [`Window::drag`],
//!   [`Window::wheel`].
//! - **What a screen reader is told**, which is how a control is found: by
//!   its AccessKit role and name ([`Window::find`], [`Window::try_find`],
//!   [`Window::find_all`]), each as a [`Widget`] with its box - the bounds
//!   AccessKit is given, in points - its value and its states; where the
//!   keyboard is ([`Window::focused`]); what a node holds
//!   ([`Window::under`]); the whole tree as it is read
//!   ([`Window::spoken`]); and every query of egui_kittest's `Queryable`,
//!   whose nodes take AccessKit's actions.
//! - **What is painted** in a box, its colours ([`Window::colours_in`]), for
//!   the contrast probes; and every text with the box it stands in
//!   ([`Window::painted`]), for what no screen reader is told.
//! - **What the window hands Windows:** the text put on the clipboard
//!   ([`Window::take_copied`]), the addresses handed to the browser
//!   ([`Window::take_opened`]) and the viewport's commands - a title, a
//!   drag, a close ([`Window::take_commands`]) -, each close answered as
//!   `App::close_asked` answers it ([`Window::take_closes`]).
//! - **The made-up service's errands:** the questions the pages put
//!   ([`Window::asked`]) and the errands to Windows ([`Window::errands`]),
//!   answered by hand ([`Window::answer`]) or by the made-up service at the
//!   window's moment ([`Window::answer_from_mock`]); what "Dienst starten"
//!   came to ([`Window::answer_start`]); and the made-up service switched
//!   as a stop, a start or "Alles ans BIOS" leaves it
//!   ([`Window::readdress`]), since it keeps nothing itself.
//!
//! # Why not egui_kittest's own `Harness`
//!
//! Its node type, its event queue and AccessKit's consumer are used here,
//! and its queries; its `Harness` is not, for three reasons found in
//! egui_kittest 0.38's source (`app_kind.rs`, `lib.rs`). It draws what it
//! runs inside a `Frame::central_panel` with an outer margin of 8 points, so
//! the window would be laid out 8 points in from every edge and 16 smaller,
//! and every box a test measures would be another than the window's, the
//! panel's fill painted under it as well. It hands the pass's AccessKit tree
//! to its consumer before the caller sees the output, so the frame's own
//! landing of the screen reader's focus (`shell::access::steer`, which
//! `App::paint` applies) could not be applied. And it switches every
//! style's animations off after the context is set up, where the window has
//! a switch of its own for that (`look::hold_still`) that tests must reach.
//! So the passes are run here as `App::paint` runs them.
//!
//! # What it leaves out
//!
//! Nothing is written: what the window would keep in `ui.json` stays in the
//! frame's state for a test to read (`State::take_kept`), and the language
//! is not made the process's own (`words::speak`), which tests running side
//! by side would share. The made-up service answers every question as it
//! would at that moment on a service that has had nothing done to it but
//! [`Opening::steps`]: what a page stored is not read back from it. The
//! model stands at the whole second between two of them, as the bridge's
//! frames do; a configuration a page stored stands in it as the bridge
//! reads it back, until [`Window::run_to`] reads the made-up service's again,
//! and the revision of every store of the window is told as its own first,
//! as the bridge tells it (`Model::stored_here`, ADR-0243).

use egui::accesskit::{Role, Toggled};
use egui::epaint::{ClippedPrimitive, ClippedShape, Primitive};
use egui::{
    Color32, Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, RawInput, Rect, Vec2,
    ViewportCommand, ViewportId, pos2, vec2,
};
use egui_kittest::kittest::{AccessKitNode, By, Queryable, State as Tree};
use egui_kittest::{EventQueue, Node};
use serde_json::Value;

use crate::bridge::Failure;
use crate::mock::Step;
use crate::mock::address::Address;
use crate::model::Model;
use crate::preferences::Preferences;
use crate::requests::{Answer, Errand, Reply, Request};
use crate::shell::State;
use crate::words::Speech;
use crate::words::locale::Locale;

/// The instant the tests open the made-up machine at.
pub(crate) const INSTANT: &str = "2026-10-12T07:06:00Z";

/// The size the window opens in (`OPEN_SIZE` in `app.rs`, `viewport`).
pub(crate) const SIZE: Vec2 = vec2(1240.0, 760.0);

/// One frame's time on egui's clock.
pub(crate) const STEP: f64 = 0.05;

/// Ctrl as egui's Windows integration reports it: Ctrl, and the command key
/// with it.
pub(crate) const CTRL: Modifiers = Modifiers {
    ctrl: true,
    command: true,
    ..Modifiers::NONE
};

/// The display language the pictures are taken in, so that a test reads
/// the same words on every Windows: the one every test reads in place of
/// Windows' own (`TEST_DISPLAY`).
pub(crate) const DISPLAY: &str = crate::words::locale::TEST_DISPLAY;

/// Where and how the window opens.
#[derive(Debug, Clone)]
pub(crate) struct Opening {
    /// The made-up service's switches.
    pub(crate) address: Address,
    /// When the made-up machine was opened.
    pub(crate) instant: &'static str,
    /// How long after it the window is first drawn.
    pub(crate) seconds: u64,
    /// What was done to the made-up service first (`mock::Step`).
    pub(crate) steps: &'static [Step],
    /// The window's size, in points.
    pub(crate) size: Vec2,
    /// What `ui.json` holds as the window opens: the page, the theme, the
    /// fold, the strip.
    pub(crate) preferences: Preferences,
    /// Whether Windows is dark, which the theme "System" follows.
    pub(crate) dark: bool,
    /// The contrast theme Windows forces its colours in, or none
    /// (`--mock-contrast=`).
    pub(crate) contrast: Option<crate::look::System>,
}

impl Default for Opening {
    /// The made-up machine as the tests open it, five seconds in,
    /// at the size the window opens in, on the overview, in German.
    fn default() -> Self {
        Self {
            address: Address::PLAIN,
            instant: INSTANT,
            seconds: 5,
            steps: &[],
            size: SIZE,
            // The notice before the setup read already (ADR-0286, edge case
            // 6): a test of the setup's steps begins at the first; one of
            // the notice opens `untold`.
            preferences: Preferences {
                notice_read: Some(crate::setup::NOTICE),
                ..Preferences::default()
            },
            dark: true,
            contrast: None,
        }
    }
}

impl Opening {
    /// The made-up service switched as `address` says.
    pub(crate) fn address(self, address: Address) -> Self {
        Self { address, ..self }
    }

    /// Drawn first `seconds` after the made-up machine was opened.
    pub(crate) fn seconds(self, seconds: u64) -> Self {
        Self { seconds, ..self }
    }

    /// A window of this size.
    pub(crate) fn size(self, width: f32, height: f32) -> Self {
        Self {
            size: vec2(width, height),
            ..self
        }
    }

    /// Opened on this page, by its address as the side bar writes it
    /// (`settings`, `hardware/cpu`).
    pub(crate) fn page(mut self, page: &str) -> Self {
        self.preferences.last_page = Some(format!("#/{page}"));
        self
    }

    /// In this contrast theme, as Windows forces it: `look::CONTRAST_BLACK`
    /// or `look::CONTRAST_WHITE`, the colours the pictures are taken in.
    pub(crate) fn forced(self, system: crate::look::System) -> Self {
        Self {
            contrast: Some(system),
            ..self
        }
    }

    /// Zoomed to `factor`, as `ui.json` keeps it (`zoom`).
    pub(crate) fn zoom(mut self, factor: f64) -> Self {
        self.preferences.zoom = Some(factor);
        self
    }

    /// As an account that has not read the notice before the setup
    /// (ADR-0286): `ui.json` without `notice_read`.
    pub(crate) fn untold(mut self) -> Self {
        self.preferences.notice_read = None;
        self
    }

    /// Spoken in English (`ui.json`'s `language`).
    pub(crate) fn english(mut self) -> Self {
        self.preferences.language = Some("en".to_owned());
        self
    }

    /// The window, drawn twice: the first pass loads the fonts and lays out
    /// what the second lays out again once it knows the sizes.
    pub(crate) fn open(self) -> Window {
        let speech = Speech::new(Locale::restore(
            self.preferences.language.as_deref(),
            self.preferences.temperature_unit.as_deref(),
            DISPLAY,
        ));
        let model = model_of(&self, self.seconds, 0, &speech);
        let mut state = State::from_preferences(&self.preferences);
        state.speech = speech;
        state.system_dark = self.dark;
        state.asked.contrast = self.contrast;
        // A press on "Jetzt suchen" answers from the made-up
        // neighbourhood, never from a radio: a test transmits nothing
        // (ADR-0278; `mock/wireless.rs`).
        state.wireless.source = Some(crate::mock::wireless::source(self.address.wifi));
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let drawn = state.ground_palette();
        crate::look::apply(&ctx, drawn.is_dark());
        crate::look::show(&ctx, &drawn);
        ctx.set_zoom_factor(state.zoom.factor());
        let mut window = Window {
            ctx,
            model,
            state,
            #[expect(clippy::cast_precision_loss, reason = "a few minutes in seconds")]
            time: self.seconds as f64 - STEP,
            size: self.size,
            framed: self.seconds,
            drawn,
            queue: EventQueue::default(),
            tree: None,
            shapes: Vec::new(),
            pixels_per_point: 1.0,
            copied: Vec::new(),
            opened: Vec::new(),
            commands: Vec::new(),
            closes: Vec::new(),
            opening: self,
            shown: crate::shell::Window::default(),
            wraps: Vec::new(),
            rows: Vec::new(),
            overview: crate::pages::overview::noted::Noted::default(),
        };
        window.frame(Vec::new());
        window.frame(Vec::new());
        window
    }
}

/// The model of the made-up service `seconds` and `after_ms` after it was
/// opened.
fn model_of(opening: &Opening, seconds: u64, after_ms: u64, speech: &Speech) -> Model {
    crate::mock::model_after(
        opening.instant,
        seconds,
        after_ms,
        opening.address,
        &**speech,
        opening.steps,
    )
    .unwrap_or_else(|| panic!("the made-up service answers at {seconds} s"))
}

/// A control or a text as a screen reader is told it, at one frame.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Widget {
    pub(crate) role: Role,
    /// Its name - for a label, its text.
    pub(crate) name: String,
    /// What it says beyond its name: a field's text, a slider's value.
    pub(crate) value: Option<String>,
    /// Its description.
    pub(crate) description: Option<String>,
    /// Its box, in points: the bounds AccessKit is given.
    pub(crate) rect: Rect,
    pub(crate) focused: bool,
    pub(crate) disabled: bool,
    /// A switch's or a check box's state.
    pub(crate) toggled: Option<Toggled>,
    pub(crate) expanded: Option<bool>,
    pub(crate) selected: Option<bool>,
    /// Whether it is the current one, of whatever kind.
    pub(crate) current: bool,
    /// A heading's level.
    pub(crate) level: Option<usize>,
    /// The number a spin button, a slider or a separator stands at
    /// (its value).
    pub(crate) number: Option<f64>,
    /// The least and the most a spin button or a slider takes (`min`,
    /// `max`).
    pub(crate) range: (Option<f64>, Option<f64>),
    /// What a press opens.
    pub(crate) popup: Option<egui::accesskit::HasPopup>,
    /// Whether it is a live region, and how politely it speaks.
    pub(crate) live: Option<egui::accesskit::Live>,
}

impl Widget {
    fn of(node: &AccessKitNode<'_>, pixels_per_point: f32) -> Self {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a window's coordinates fit an f32"
        )]
        let rect = node.bounding_box().map_or(Rect::NOTHING, |bounds| {
            Rect::from_min_max(
                pos2(bounds.x0 as f32, bounds.y0 as f32) / pixels_per_point,
                pos2(bounds.x1 as f32, bounds.y1 as f32) / pixels_per_point,
            )
        });
        let name = if node.role() == Role::Label {
            node.value().or_else(|| node.label())
        } else {
            node.label()
        };
        Self {
            role: node.role(),
            name: name.unwrap_or_default(),
            value: node.value(),
            description: node.description(),
            rect,
            focused: node.is_focused(),
            disabled: node.is_disabled(),
            toggled: node.toggled(),
            expanded: node.data().is_expanded(),
            selected: node.is_selected(),
            current: node
                .data()
                .aria_current()
                .is_some_and(|current| current != egui::accesskit::AriaCurrent::False),
            level: node.level(),
            number: node.data().numeric_value(),
            range: (
                node.data().min_numeric_value(),
                node.data().max_numeric_value(),
            ),
            popup: node.data().has_popup(),
            live: node.data().live(),
        }
    }
}

/// One shape the last frame painted ([`Window::drawn`]).
#[derive(Debug, Clone)]
pub(crate) struct Drawn {
    /// Its words, for a text; none for any other shape.
    pub(crate) text: Option<String>,
    /// The box it is painted in, in points, whatever cuts it off.
    pub(crate) rect: Rect,
    /// The box it is cut off at: the window, a scrolled page, a list that
    /// scrolls by itself.
    pub(crate) clip: Rect,
    /// A rectangle's or a circle's fill; none for any other shape.
    pub(crate) fill: Option<Color32>,
    /// The colour of a rectangle's edge, where it has one: the band over
    /// the page, a tag.
    pub(crate) edge: Option<Color32>,
    /// Whether it is a picture: a rectangle filled with an image - a glyph,
    /// the emblem.
    pub(crate) picture: bool,
    /// Where a text's line begins, before its letters' own bearing: the
    /// left end of the line box; a rectangle's corner; the box's corner of
    /// anything else.
    pub(crate) origin: Pos2,
    /// A text's line boxes taken together, as wide as its letters advance
    /// and as tall as its lines; [`Drawn::rect`] for any other shape.
    pub(crate) boxed: Rect,
    /// The colour its lines are drawn in, for the contrast probes
    /// (`sweeps::forced`): a text's letters, a path's or a line's stroke -
    /// a closed path's fill where it has no stroke -, a circle's ring, a
    /// mesh's first colour; none for a rectangle, whose line is
    /// [`Drawn::edge`].
    pub(crate) ink: Option<Color32>,
    /// How wide the edge or the line is, in points; nought for a text, a
    /// mesh and a shape with neither.
    pub(crate) line: f32,
    /// The size a text's letters are laid out at, in points - the largest of
    /// its sections, for the probes of the smallest type
    /// (`sweeps::legibility`); nought for any other shape.
    pub(crate) size: f32,
    /// Whether it is a circle: a dot on a line, not a square swatch of
    /// the same size.
    pub(crate) round: bool,
}

/// The window against the made-up service.
pub(crate) struct Window {
    ctx: egui::Context,
    /// What the bridge would have delivered by now.
    pub(crate) model: Model,
    /// The frame's state: the page, the theme, the keyboard, every page's
    /// own.
    pub(crate) state: State,
    /// egui's clock: seconds since the made-up machine was opened.
    time: f64,
    size: Vec2,
    /// The whole second the model was last read at.
    framed: u64,
    /// The colours the context's visuals were last given (`look::show`).
    drawn: crate::look::Palette,
    /// The events egui_kittest's nodes put here for the next frames.
    queue: EventQueue,
    /// The AccessKit tree, as UI Automation would be given it.
    tree: Option<Tree>,
    /// What the last frame painted.
    shapes: Vec<ClippedShape>,
    pixels_per_point: f32,
    copied: Vec<String>,
    opened: Vec<String>,
    commands: Vec<ViewportCommand>,
    /// How each close the frame asked for was answered: whether the window
    /// went.
    closes: Vec<bool>,
    opening: Opening,
    /// How Windows shows the window: minimised or not.
    shown: crate::shell::Window,
    /// The paragraphs the last frame broke into lines.
    wraps: Vec<crate::shell::text::wraps::Wrap>,
    /// The settings rows the last frame drew.
    rows: Vec<crate::components::settings_row::rows::Row>,
    /// The boxes the overview laid out in the last frame.
    overview: crate::pages::overview::noted::Noted,
}

impl std::fmt::Debug for Window {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Window")
            .field("time", &self.time)
            .field("size", &self.size)
            .field("page", &self.state.route.page())
            .finish_non_exhaustive()
    }
}

impl Window {
    /// The window on the made-up service switched as `address` says, as
    /// [`Opening`] opens it otherwise.
    pub(crate) fn open(address: Address) -> Self {
        Opening::default().address(address).open()
    }

    /// Seconds since the made-up machine was opened, on egui's clock.
    pub(crate) fn time(&self) -> f64 {
        self.time
    }

    /// The window's moment as the made-up service counts it: whole seconds
    /// and the milliseconds after.
    fn moment(&self) -> (u64, u64) {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a few minutes in milliseconds"
        )]
        let ms = (self.time * 1000.0).round().max(0.0) as u64;
        (ms / 1000, ms % 1000)
    }

    /// One frame with these events, as `App::paint` draws one: the zoom
    /// and the animations as the frame chose them, the screen reader's
    /// focus landed where the frame put it, the tree, the clipboard and the
    /// viewport's commands kept, a close asked for answered by the frame's
    /// state (`State::close_requested`), and a changed theme or language
    /// drawn from the next frame on (`App::settle_frame`).
    pub(crate) fn frame(&mut self, events: Vec<Event>) {
        self.time += STEP;
        if (self.ctx.zoom_factor() - self.state.zoom.factor()).abs() > f32::EPSILON {
            self.ctx.set_zoom_factor(self.state.zoom.factor());
        }
        crate::look::hold_still(&self.ctx, self.state.asked.still);
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..RawInput::default()
        };
        if let Some(viewport) = input.viewports.get_mut(&ViewportId::ROOT) {
            viewport.native_pixels_per_point = Some(1.0);
        }
        let locale = *self.state.speech.locale();
        let (model, state, shown) = (&self.model, &mut self.state, self.shown);
        let _ = crate::shell::text::wraps::take();
        let _ = crate::components::settings_row::rows::take();
        let _ = crate::pages::overview::noted::take();
        let mut output = self.ctx.run_ui(input, |ui| {
            crate::app::content(ui, model, state, shown);
        });
        self.wraps = crate::shell::text::wraps::take();
        self.rows = crate::components::settings_row::rows::take();
        self.overview = crate::pages::overview::noted::take();
        crate::shell::access::steer(&self.ctx, &mut output.platform_output);
        if let Some(update) = output.platform_output.accesskit_update.take() {
            match &mut self.tree {
                Some(tree) => tree.update(update),
                None => self.tree = Some(Tree::new(update)),
            }
        }
        for command in output.platform_output.commands {
            match command {
                egui::OutputCommand::CopyText(text) => self.copied.push(text),
                egui::OutputCommand::OpenUrl(open) => self.opened.push(open.url),
                _ => {}
            }
        }
        if let Some(viewport) = output.viewport_output.remove(&ViewportId::ROOT) {
            for command in &viewport.commands {
                if matches!(command, ViewportCommand::Close) {
                    let went = self.state.close_requested();
                    self.closes.push(went);
                }
            }
            self.commands.extend(viewport.commands);
        }
        output.textures_delta.clear();
        self.shapes = output.shapes;
        self.pixels_per_point = output.pixels_per_point;
        let ground = self.state.ground_palette();
        if ground != self.drawn {
            self.drawn = ground;
            crate::look::show(&self.ctx, &ground);
        }
        // The sensors the board's table names, in the language now spoken, as
        // `App::settle_frame` names them anew.
        if *self.state.speech.locale() != locale {
            self.model.name_sensors(&*self.state.speech);
        }
    }

    /// The events egui_kittest's nodes queued, one frame each, and one
    /// frame more: a node's `click`, `focus` or `type_text`, or AccessKit's
    /// actions on it.
    pub(crate) fn step(&mut self) {
        let events = std::mem::take(&mut *self.queue.lock());
        for event in events {
            self.frame(vec![event]);
        }
        self.frame(Vec::new());
    }

    /// `count` frames without input.
    pub(crate) fn run(&mut self, count: usize) {
        for _ in 0..count {
            self.frame(Vec::new());
        }
    }

    /// Frames until egui's clock reaches `seconds` since the made-up
    /// machine was opened, the model read again at every whole second.
    pub(crate) fn run_to(&mut self, seconds: f64) {
        while self.time + STEP <= seconds + 1e-9 {
            let (whole, _) = self.moment_after(STEP);
            if whole != self.framed {
                self.framed = whole;
                self.model = model_of(&self.opening, whole, 0, &self.state.speech);
            }
            self.frame(Vec::new());
        }
    }

    /// egui's clock put forward to `seconds` since the made-up machine was
    /// opened, with one frame there and the model left as it stands: for
    /// what waits on the window's clock and not on the readings or the
    /// frames between - a turn of the log's lines, a height that settles.
    pub(crate) fn leap_to(&mut self, seconds: f64) {
        if seconds - STEP > self.time {
            self.time = seconds - STEP;
        }
        self.frame(Vec::new());
    }

    /// egui's clock put forward to `seconds` since the made-up machine was
    /// opened, the model read from the made-up service at that whole second
    /// and one frame drawn there: for what the made-up service does over a
    /// minute that the frames between need not draw - a throttling point
    /// that moves, an outage that comes.
    pub(crate) fn pass_to(&mut self, seconds: f64) {
        if seconds - STEP > self.time {
            self.time = seconds - STEP;
        }
        let (whole, _) = self.moment_after(STEP);
        self.framed = whole;
        self.model = model_of(&self.opening, whole, 0, &self.state.speech);
        self.frame(Vec::new());
    }

    /// The made-up service switched as `address` says from now on, the
    /// model read from it at the window's moment and a frame drawn: what a
    /// stop, a start or "Alles ans BIOS" at the made-up Windows and service
    /// changes, which a running window's made-up service keeps
    /// (`mock::standing::Standing`, `MadeUp::release`) and this one, which
    /// keeps nothing, is told. Stopped is `--mock-scenario=offline` past its
    /// outage, running `normal`; everything handed to the BIOS while the
    /// rule holds is `throttling`, taken back `emergency`.
    pub(crate) fn readdress(&mut self, address: Address) {
        self.opening.address = address;
        let (whole, _) = self.moment();
        self.framed = whole;
        self.model = model_of(&self.opening, whole, 0, &self.state.speech);
        self.frame(Vec::new());
    }

    /// What "Dienst starten" came to, handed back as the event loop hands
    /// it (`UserEvent::Started` in `app.rs`), and a frame that draws it.
    /// Says whether a press waited for it (`Starting::take_wanted`).
    pub(crate) fn answer_start(
        &mut self,
        answer: Result<(), crate::bridge::FailureCode>,
        now: std::time::Instant,
    ) -> bool {
        let wanted = self.state.starting.take_wanted();
        self.state
            .starting
            .answered(answer, self.model.connected, now);
        self.frame(Vec::new());
        wanted
    }

    /// The window closed to the tray and opened from it again, as the event
    /// loop opens it (`App::open`): the state as `State::reopen` leaves it,
    /// drawn in a new egui context, with nothing of the last one's memory;
    /// drawn twice, as a window opens.
    pub(crate) fn reopen(&mut self) {
        self.state.reopen();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        self.drawn = self.state.ground_palette();
        crate::look::apply(&ctx, self.drawn.is_dark());
        crate::look::show(&ctx, &self.drawn);
        ctx.set_zoom_factor(self.state.zoom.factor());
        self.ctx = ctx;
        self.tree = None;
        self.frame(Vec::new());
        self.frame(Vec::new());
    }

    /// Frames until the start screen a window opens with has gone, the
    /// model left as it is - ten seconds at most.
    pub(crate) fn past_start(&mut self) {
        for _ in 0..200 {
            if self.state.start.is_none() {
                return;
            }
            self.frame(Vec::new());
        }
        assert!(self.state.start.is_none(), "the start screen stays");
    }

    fn moment_after(&self, later: f64) -> (u64, u64) {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a few minutes in milliseconds"
        )]
        let ms = ((self.time + later) * 1000.0).round().max(0.0) as u64;
        (ms / 1000, ms % 1000)
    }

    /// The window made this size, as a person drags its edge; drawn at it.
    pub(crate) fn resize(&mut self, width: f32, height: f32) {
        self.size = vec2(width, height);
        self.run(2);
    }

    /// The window's size, in points.
    pub(crate) fn size(&self) -> Vec2 {
        self.size
    }

    /// The window minimised, or shown again.
    pub(crate) fn minimise(&mut self, hidden: bool) {
        self.shown.hidden = hidden;
    }

    /// The window maximised, or restored, as Windows reports it - by the
    /// header's button, a double click on the bar or a snap to the top of
    /// the screen alike -, and drawn so.
    pub(crate) fn maximise(&mut self, maximised: bool) {
        self.shown.maximised = maximised;
        self.run(2);
    }

    /// A key pressed and let go of.
    pub(crate) fn key(&mut self, key: Key) {
        self.key_with(Modifiers::NONE, key);
    }

    /// A key pressed with modifiers held and let go of, a frame each, the
    /// modifiers changing round it as egui-winit reports them.
    pub(crate) fn key_with(&mut self, modifiers: Modifiers, key: Key) {
        let mut down = Vec::new();
        if modifiers != Modifiers::NONE {
            down.push(Event::ModifiersChanged(modifiers));
        }
        down.push(pressed(key, modifiers, false));
        self.frame(down);
        let mut up = vec![Event::Key {
            key,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers,
        }];
        if modifiers != Modifiers::NONE {
            up.push(Event::ModifiersChanged(Modifiers::NONE));
        }
        self.frame(up);
    }

    /// Ctrl with a key.
    pub(crate) fn ctrl(&mut self, key: Key) {
        self.key_with(CTRL, key);
    }

    /// A key held down until it came again `repeats` times, a frame each,
    /// and let go of.
    pub(crate) fn held(&mut self, modifiers: Modifiers, key: Key, repeats: usize) {
        if modifiers != Modifiers::NONE {
            self.frame(vec![Event::ModifiersChanged(modifiers)]);
        }
        self.frame(vec![pressed(key, modifiers, false)]);
        for _ in 0..repeats {
            self.frame(vec![pressed(key, modifiers, true)]);
        }
        self.frame(vec![
            Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers,
            },
            Event::ModifiersChanged(Modifiers::NONE),
        ]);
    }

    /// Text typed where the keyboard is.
    pub(crate) fn type_text(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.to_owned())]);
        self.frame(Vec::new());
    }

    /// The pointer moved here.
    pub(crate) fn hover(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
    }

    /// A press with the primary button at a point: moved there, pressed,
    /// let go of, a frame each, and a frame for what it changed.
    pub(crate) fn press_at(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![button(at, true)]);
        self.frame(vec![button(at, false)]);
        self.frame(Vec::new());
    }

    /// A press in the middle of the control a screen reader is told of by
    /// this role and name.
    pub(crate) fn press(&mut self, role: Role, name: &str) {
        let at = self.find(role, name).rect.center();
        self.press_at(at);
    }

    /// The primary button pressed at `from`, moved to `to` in four steps
    /// and let go of there.
    pub(crate) fn drag(&mut self, from: Pos2, to: Pos2) {
        self.frame(vec![Event::PointerMoved(from)]);
        self.frame(vec![button(from, true)]);
        for step in 1..=4u8 {
            self.frame(vec![Event::PointerMoved(
                from.lerp(to, f32::from(step) / 4.0),
            )]);
        }
        self.frame(vec![button(to, false)]);
        self.frame(Vec::new());
    }

    /// The wheel turned over a point, `delta` in points as egui counts it:
    /// a positive `y` moves the content down, the way a turn towards the
    /// person does.
    pub(crate) fn wheel(&mut self, at: Pos2, delta: Vec2) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        }]);
        self.frame(Vec::new());
    }

    /// The tree a screen reader was last given.
    fn tree(&self) -> &Tree {
        self.tree
            .as_ref()
            .unwrap_or_else(|| panic!("a tree, with a screen reader asking"))
    }

    /// Every node a screen reader is told of, depth first, hidden ones
    /// left out.
    fn every(&self) -> Vec<Widget> {
        fn walk(node: &AccessKitNode<'_>, scale: f32, into: &mut Vec<Widget>) {
            for child in node.children() {
                if child.is_hidden() {
                    continue;
                }
                into.push(Widget::of(&child, scale));
                walk(&child, scale, into);
            }
        }
        let mut all = Vec::new();
        walk(&self.tree().root(), self.pixels_per_point, &mut all);
        all
    }

    /// The first node of this role and name in the order a screen reader
    /// reads them, if there is one.
    pub(crate) fn try_find(&self, role: Role, name: &str) -> Option<Widget> {
        self.every()
            .into_iter()
            .find(|widget| widget.role == role && widget.name == name)
    }

    /// The same, and a failure that prints what is read where there is
    /// none.
    pub(crate) fn find(&self, role: Role, name: &str) -> Widget {
        self.try_find(role, name).unwrap_or_else(|| {
            let read: Vec<String> = self
                .spoken()
                .into_iter()
                .map(|(depth, role, name)| {
                    format!("{:indent$}{role:?} {name:?}", "", indent = depth * 2)
                })
                .collect();
            panic!("no {role:?} {name:?} in the tree:\n{}", read.join("\n"))
        })
    }

    /// Every node a screen reader is told of, with its box, in the order
    /// they are read: for what stands in one part of the window, the nodes
    /// between two places of it.
    pub(crate) fn widgets(&self) -> Vec<Widget> {
        self.every()
    }

    /// Every node under the first of this role and name - what a landmark,
    /// a dialog or a list holds -, in the order they are read; none where
    /// there is no such node.
    pub(crate) fn under(&self, role: Role, name: &str) -> Vec<Widget> {
        fn walk(node: &AccessKitNode<'_>, scale: f32, into: &mut Vec<Widget>) {
            for child in node.children() {
                if child.is_hidden() {
                    continue;
                }
                into.push(Widget::of(&child, scale));
                walk(&child, scale, into);
            }
        }
        fn seek<'tree>(
            node: AccessKitNode<'tree>,
            role: Role,
            name: &str,
            scale: f32,
        ) -> Option<AccessKitNode<'tree>> {
            for child in node.children() {
                if child.is_hidden() {
                    continue;
                }
                let widget = Widget::of(&child, scale);
                if widget.role == role && widget.name == name {
                    return Some(child);
                }
                if let Some(found) = seek(child, role, name, scale) {
                    return Some(found);
                }
            }
            None
        }
        let mut all = Vec::new();
        if let Some(found) = seek(self.tree().root(), role, name, self.pixels_per_point) {
            walk(&found, self.pixels_per_point, &mut all);
        }
        all
    }

    /// Every node of this role, in the order they are read.
    pub(crate) fn find_all(&self, role: Role) -> Vec<Widget> {
        self.every()
            .into_iter()
            .filter(|widget| widget.role == role)
            .collect()
    }

    /// Where the keyboard is, as a screen reader is told: the control
    /// egui's focus is on, or the page's heading or `main` where the frame
    /// landed it.
    pub(crate) fn focused(&self) -> Option<Widget> {
        self.every().into_iter().find(|widget| widget.focused)
    }

    /// What a screen reader reads, depth first with each node's depth, its
    /// role and its name (`shell::access::tests::spoken`).
    pub(crate) fn spoken(&self) -> Vec<(usize, Role, String)> {
        crate::shell::access::tests::spoken(self.tree())
    }

    /// The colours painted inside a box by the last frame, once each, in the
    /// order they were painted: every triangle egui's tessellator makes
    /// whose bounds reach into the box and are not cut off by its clip,
    /// with the colours of its corners - the fills, the lines and the text.
    /// The fringe egui feathers an edge with, which fades to nothing, is
    /// left out.
    pub(crate) fn colours_in(&self, rect: Rect) -> Vec<Color32> {
        let primitives = self
            .ctx
            .tessellate(self.shapes.clone(), self.pixels_per_point);
        let mut colours = Vec::new();
        for ClippedPrimitive {
            clip_rect,
            primitive,
        } in primitives
        {
            let Primitive::Mesh(mesh) = primitive else {
                continue;
            };
            let seen = clip_rect.intersect(rect);
            if !seen.is_positive() {
                continue;
            }
            for triangle in mesh.indices.as_chunks::<3>().0 {
                let corners: Vec<_> = triangle
                    .iter()
                    .filter_map(|index| mesh.vertices.get(*index as usize))
                    .collect();
                let bounds = Rect::from_points(&corners.iter().map(|v| v.pos).collect::<Vec<_>>());
                if !bounds.intersects(seen) {
                    continue;
                }
                for corner in corners {
                    if corner.color.a() > 0 && !colours.contains(&corner.color) {
                        colours.push(corner.color);
                    }
                }
            }
        }
        colours
    }

    /// Every text the last frame painted, in the order it was painted:
    /// what a person reads, whether a screen reader is told it or not.
    pub(crate) fn texts(&self) -> Vec<String> {
        fn walk(shape: &egui::Shape, into: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => into.push(text.galley.text().to_owned()),
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        walk(shape, into);
                    }
                }
                _ => {}
            }
        }
        let mut texts = Vec::new();
        for clipped in &self.shapes {
            walk(&clipped.shape, &mut texts);
        }
        texts
    }

    /// Every text the last frame painted with the box it was painted in,
    /// in the order it was painted: for what a screen reader is not told -
    /// the keys of a picture hidden from it - and where it stands.
    pub(crate) fn painted(&self) -> Vec<(String, Rect)> {
        fn walk(shape: &egui::Shape, into: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Text(text) => {
                    into.push((text.galley.text().to_owned(), text.visual_bounding_rect()));
                }
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        walk(shape, into);
                    }
                }
                _ => {}
            }
        }
        let mut texts = Vec::new();
        for clipped in &self.shapes {
            walk(&clipped.shape, &mut texts);
        }
        texts
    }

    /// Everything the last frame painted, in the order it was painted, each
    /// with its box and the box it is cut off at: for the probes of where
    /// things stand (`sweeps`), which ask what is drawn.
    pub(crate) fn drawn(&self) -> Vec<Drawn> {
        fn walk(shape: &egui::Shape, clip: Rect, into: &mut Vec<Drawn>) {
            match shape {
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        walk(shape, clip, into);
                    }
                }
                egui::Shape::Noop => {}
                egui::Shape::Text(text) => into.push(Drawn {
                    text: Some(text.galley.text().to_owned()),
                    rect: text.visual_bounding_rect(),
                    clip,
                    fill: None,
                    edge: None,
                    picture: false,
                    origin: text.pos,
                    boxed: text.galley.rect.translate(text.pos.to_vec2()),
                    ink: Some(letters_of(text)),
                    line: 0.0,
                    size: text
                        .galley
                        .job
                        .sections
                        .iter()
                        .map(|section| section.format.font_id.size)
                        .fold(0.0, f32::max),
                    round: false,
                }),
                egui::Shape::Rect(rect) => into.push(Drawn {
                    text: None,
                    rect: rect.visual_bounding_rect(),
                    clip,
                    fill: Some(rect.fill),
                    edge: (rect.stroke.width > 0.0).then_some(rect.stroke.color),
                    picture: rect.brush.is_some(),
                    origin: rect.rect.min,
                    boxed: rect.visual_bounding_rect(),
                    ink: None,
                    line: rect.stroke.width,
                    size: 0.0,
                    round: false,
                }),
                egui::Shape::Circle(circle) => into.push(Drawn {
                    text: None,
                    rect: circle.visual_bounding_rect(),
                    clip,
                    fill: Some(circle.fill),
                    edge: None,
                    picture: false,
                    origin: circle.center - Vec2::splat(circle.radius),
                    boxed: circle.visual_bounding_rect(),
                    ink: (circle.stroke.width > 0.0).then_some(circle.stroke.color),
                    line: circle.stroke.width,
                    size: 0.0,
                    round: true,
                }),
                other => {
                    let rect = other.visual_bounding_rect();
                    let (ink, line) = lines_of(other);
                    into.push(Drawn {
                        text: None,
                        rect,
                        clip,
                        fill: None,
                        edge: None,
                        picture: false,
                        origin: rect.min,
                        boxed: rect,
                        ink,
                        line,
                        size: 0.0,
                        round: false,
                    });
                }
            }
        }
        let mut drawn = Vec::new();
        for clipped in &self.shapes {
            walk(&clipped.shape, clipped.clip_rect, &mut drawn);
        }
        drawn
    }

    /// Every glyph of `shell/icons.rs` the last frame painted upright, in
    /// the order it was painted, with its box and its tint: a rectangle
    /// filled with the texture the loader made of the glyph's address. A
    /// glyph painted turned - the tree's chevron on its way open - is a
    /// mesh, and not among them.
    pub(crate) fn glyphs(&self) -> Vec<(crate::shell::icons::Icon, Rect, Color32)> {
        fn walk(shape: &egui::Shape, into: &mut Vec<(egui::TextureId, Rect, Color32)>) {
            match shape {
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        walk(shape, into);
                    }
                }
                egui::Shape::Rect(rect) => {
                    if let Some(brush) = &rect.brush {
                        into.push((brush.fill_texture_id, rect.rect, rect.fill));
                    }
                }
                _ => {}
            }
        }
        let mut pictures = Vec::new();
        for clipped in &self.shapes {
            walk(&clipped.shape, &mut pictures);
        }
        let textures = self.ctx.tex_manager();
        let textures = textures.read();
        pictures
            .into_iter()
            .filter_map(|(texture, rect, tint)| {
                let name = &textures.meta(texture)?.name;
                Some((crate::shell::icons::Icon::at_uri(name)?, rect, tint))
            })
            .collect()
    }

    /// The glyph painted just before a text told by this `name` inside
    /// `within` - a card's name -, with its box and its tint, and the text's
    /// box: the nearest glyph whose right edge lies at most 16 points before
    /// the text and whose middle stands on the text's line, before the first
    /// such text that has one. A text is found as a screen reader is told
    /// it: a line of text by its words, its box the letters' box
    /// (`Text::paint_on_baseline`); a heading by its words and a link by its
    /// name, each with the name's line box - all from where the words begin.
    /// None where no glyph stands before any; a failure where no such text
    /// was told.
    pub(crate) fn glyph_before(
        &self,
        name: &str,
        within: Rect,
    ) -> Option<(crate::shell::icons::Icon, Rect, Color32, Rect)> {
        let texts: Vec<Rect> = self
            .every()
            .into_iter()
            .filter(|told| {
                matches!(told.role, Role::Label | Role::Heading | Role::Link)
                    && told.name == name
                    && within.contains_rect(told.rect)
            })
            .map(|told| told.rect)
            .collect();
        assert!(!texts.is_empty(), "no text {name:?} told in {within:?}");
        let glyphs = self.glyphs();
        texts.into_iter().find_map(|text| {
            glyphs
                .iter()
                .filter(|(_, rect, _)| {
                    let before = text.min.x - rect.max.x;
                    (-0.5..=16.0).contains(&before)
                        && (text.min.y..=text.max.y).contains(&rect.center().y)
                })
                .max_by(|a, b| a.1.max.x.total_cmp(&b.1.max.x))
                .map(|(icon, rect, tint)| (*icon, *rect, *tint, text))
        })
    }

    /// The paragraphs the last frame broke into lines, each with the width
    /// it was broken at (`shell::text::wraps`).
    pub(crate) fn wrapped(&self) -> &[crate::shell::text::wraps::Wrap] {
        &self.wraps
    }

    /// The settings rows the last frame drew, each with where its words and
    /// its control's column stand (`components::settings_row::rows`).
    pub(crate) fn rows(&self) -> &[crate::components::settings_row::rows::Row] {
        &self.rows
    }

    /// The boxes the overview laid out in the last frame: its band, the
    /// cards of its rows and the memory's ring
    /// (`pages::overview::noted`).
    pub(crate) fn overview(&self) -> &crate::pages::overview::noted::Noted {
        &self.overview
    }

    /// Whether a press anywhere in a box would land on what is drawn there:
    /// the points of a grid of 10 points, 8 in from the box's edges and
    /// inside the window, each asked which layer is the top one under it
    /// (egui's `Context::layer_id_at`). Says how many points were asked and
    /// those where another layer than the one under the box's middle is on
    /// top - a sheet that is covered by nothing has none.
    pub(crate) fn cover_of(&self, rect: Rect) -> (usize, Vec<Pos2>) {
        const INSET: f32 = 8.0;
        const STEP: f32 = 10.0;
        let own = self.ctx.layer_id_at(rect.center());
        let screen = Rect::from_min_size(Pos2::ZERO, self.size);
        let (mut sampled, mut covered) = (0, Vec::new());
        let mut y = rect.min.y + INSET;
        while y <= rect.max.y - INSET {
            let mut x = rect.min.x + INSET;
            while x <= rect.max.x - INSET {
                let at = pos2(x, y);
                if screen.contains(at) {
                    sampled += 1;
                    if self.ctx.layer_id_at(at) != own {
                        covered.push(at);
                    }
                }
                x += STEP;
            }
            y += STEP;
        }
        (sampled, covered)
    }

    /// The texts put on the clipboard since this was last asked.
    pub(crate) fn take_copied(&mut self) -> Vec<String> {
        std::mem::take(&mut self.copied)
    }

    /// The addresses handed to the browser since this was last asked.
    pub(crate) fn take_opened(&mut self) -> Vec<String> {
        std::mem::take(&mut self.opened)
    }

    /// The viewport's commands since this was last asked: the window's
    /// title, a drag, a resize, a close.
    pub(crate) fn take_commands(&mut self) -> Vec<ViewportCommand> {
        std::mem::take(&mut self.commands)
    }

    /// How each close asked for since this was last asked was answered:
    /// `true` where the window went, `false` where it was held back for
    /// the question over an unsaved curve draft.
    pub(crate) fn take_closes(&mut self) -> Vec<bool> {
        std::mem::take(&mut self.closes)
    }

    /// The questions the window put to the service since this was last
    /// asked, unanswered.
    pub(crate) fn asked(&mut self) -> Vec<Request> {
        self.state.take_requests()
    }

    /// The errands to Windows since this was last asked, unanswered.
    pub(crate) fn errands(&mut self) -> Vec<(Errand, Reply)> {
        self.state.take_errands()
    }

    /// An answer handed to whoever asked, and a frame that draws it.
    pub(crate) fn answer(&mut self, reply: Reply, answer: &Answer) {
        self.state.answered(reply, answer);
        self.frame(Vec::new());
    }

    /// Every question, errand and ask for the log's lines answered by the
    /// made-up service at the window's moment, a frame after each round,
    /// until nothing more is asked - as the bridge, the made-up Windows and
    /// `App::settle_frame` answer them. Says what was answered: each
    /// question's method, each errand as it is written, `log.tail` for the
    /// lines.
    pub(crate) fn answer_from_mock(&mut self) -> Vec<String> {
        self.answer_from_mock_but(&|_, _, _| None)
    }

    /// The same, a question `by_hand` answers - by its method, its
    /// parameters and the window's moment in milliseconds since the epoch -
    /// answered so: what a running made-up service would say after what it
    /// kept, which this one does not keep (the head of this file) - the
    /// processor's programs at a second question, which it answers as a
    /// first.
    pub(crate) fn answer_from_mock_but(&mut self, by_hand: ByHand<'_>) -> Vec<String> {
        let mut answered = Vec::new();
        for _ in 0..8 {
            let lines = self.state.take_line_asks();
            let requests = self.state.take_requests();
            let errands = self.state.take_errands();
            if lines.is_empty() && requests.is_empty() && errands.is_empty() {
                break;
            }
            let (seconds, after_ms) = self.moment();
            let opening = &self.opening;
            for ask in lines {
                let lines =
                    crate::mock::log_at(opening.instant, ask.level.word(), &*self.state.speech);
                self.state.lines_landed(ask, lines, self.model.connected);
                answered.push("log.tail".to_owned());
            }
            for (errand, reply) in errands {
                answered.push(format!("{errand:?}"));
                let answer = crate::mock::errand_at(
                    opening.instant,
                    seconds,
                    after_ms,
                    opening.address,
                    errand,
                );
                self.state.answered(reply, &answer);
            }
            for request in requests {
                answered.push(request.method.to_owned());
                let document = request.params.get("config").cloned();
                let now = crate::mock::instant_ms(opening.instant).unwrap_or_default()
                    + seconds * 1000
                    + after_ms;
                let answer: Result<Value, Failure> = by_hand(request.method, &request.params, now)
                    .unwrap_or_else(|| {
                        crate::mock::answer_after(
                            opening.instant,
                            seconds,
                            after_ms,
                            opening.address,
                            &*self.state.speech,
                            opening.steps,
                            request.method,
                            request.params,
                        )
                        .map_err(Failure::refused)
                    });
                if STORES_HERE.contains(&request.method)
                    && let Ok(value) = &answer
                    && let Some(revision) = value.get("revision").and_then(Value::as_u64)
                {
                    self.model.stored_here.push(revision);
                }
                if STORES.contains(&request.method)
                    && let (Ok(value), Some(document)) = (&answer, document)
                {
                    read_back(&mut self.model, value, document);
                }
                self.state.answered(request.reply, &answer);
            }
            self.frame(Vec::new());
        }
        answered
    }

    /// The context the window is drawn on, for what egui itself keeps -
    /// its memory, its focus by id.
    pub(crate) fn ctx(&self) -> &egui::Context {
        &self.ctx
    }
}

impl<'tree, 'node> Queryable<'tree, 'node, Node<'tree>> for Window
where
    'node: 'tree,
{
    fn queryable_node(&'node self) -> Node<'tree> {
        Node::new(self.tree().root(), &self.queue, self.pixels_per_point)
    }
}

/// A configuration the made-up service stored, put where the bridge puts it
/// before the answer goes back (`serve_the_window` in `bridge.rs` reads it
/// again): the document asked to be stored, at the revision the answer
/// names.
fn read_back(model: &mut Model, answer: &Value, document: Value) {
    let Some(revision) = answer.get("revision").and_then(Value::as_u64) else {
        return;
    };
    let Ok(config) = serde_json::from_value(document) else {
        return;
    };
    let read = hwcockpit_ipc::ConfigResult {
        revision,
        config,
        withheld: Vec::new(),
        board: None,
    };
    model.profiles = Some(crate::bridge::Profiles::of(&read));
}

/// The colour a text's letters are drawn in: the colour the window wrote
/// over the galley's, or that of its first section with letters in it, the
/// text's own colour where the section left it to that.
fn letters_of(text: &egui::epaint::TextShape) -> Color32 {
    if let Some(colour) = text.override_text_color {
        return colour;
    }
    let job = &text.galley.job;
    let colour = job
        .sections
        .iter()
        .find(|section| {
            job.text
                .get(section.byte_range.start.0..section.byte_range.end.0)
                .is_some_and(|part| !part.trim().is_empty())
        })
        .map_or(Color32::PLACEHOLDER, |section| section.format.color);
    if colour == Color32::PLACEHOLDER {
        text.fallback_color
    } else {
        colour
    }
}

/// The colour a shape other than a text, a rectangle or a circle draws its
/// lines in ([`Drawn::ink`]), and how wide they are ([`Drawn::line`]).
fn lines_of(shape: &egui::Shape) -> (Option<Color32>, f32) {
    let solid = |stroke: &egui::epaint::PathStroke| match stroke.color {
        egui::epaint::ColorMode::Solid(colour) if stroke.width > 0.0 => {
            Some((colour, stroke.width))
        }
        _ => None,
    };
    let stroked =
        |stroke: &egui::Stroke| (stroke.width > 0.0).then_some((stroke.color, stroke.width));
    let filled = |fill: Color32| (fill.a() > 0).then_some((fill, 0.0));
    let found = match shape {
        egui::Shape::LineSegment { stroke, .. } => stroked(stroke),
        egui::Shape::Path(path) => solid(&path.stroke).or_else(|| filled(path.fill)),
        egui::Shape::QuadraticBezier(curve) => solid(&curve.stroke).or_else(|| filled(curve.fill)),
        egui::Shape::CubicBezier(curve) => solid(&curve.stroke).or_else(|| filled(curve.fill)),
        egui::Shape::Ellipse(ellipse) => stroked(&ellipse.stroke).or_else(|| filled(ellipse.fill)),
        egui::Shape::Band(band) => stroked(&band.stroke).or_else(|| filled(band.fill)),
        egui::Shape::Mesh(mesh) => mesh
            .vertices
            .iter()
            .map(|vertex| vertex.color)
            .find(|colour| colour.a() > 0)
            .map(|colour| (colour, 0.0)),
        _ => None,
    };
    found.map_or((None, 0.0), |(colour, width)| (Some(colour), width))
}

/// What answers a question by hand in [`Window::answer_from_mock_but`]: by
/// its method, its parameters and the moment in milliseconds since the
/// epoch, or nothing for the made-up service to answer.
pub(crate) type ByHand<'a> = &'a dyn Fn(&str, &Value, u64) -> Option<Result<Value, Failure>>;

/// The questions that store a configuration and carry it, which the bridge
/// follows by reading the configuration again (`STORES_A_CONFIGURATION` in
/// `bridge.rs`; the other two carry no document).
const STORES: [&str; 2] = ["config.put", "config.import"];

/// The questions whose revision the bridge tells as this window's before
/// anything reads what was stored (`STORES_HERE` and `Sink::stored_here`
/// in `bridge.rs`, ADR-0243).
const STORES_HERE: [&str; 4] = [
    "config.put",
    "config.import",
    "config.restore_backup",
    "profiles.activate",
];

/// A key pressed.
fn pressed(key: Key, modifiers: Modifiers, repeat: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat,
        modifiers,
    }
}

/// The primary button pressed or let go of at a point.
fn button(at: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// A query of egui_kittest's, for what [`Window::find`] does not ask: a
/// name that begins with these words.
pub(crate) fn starting(role: Role, words: &str) -> By<'_> {
    By::new()
        .role(role)
        .predicate(move |node| node.label().is_some_and(|label| label.starts_with(words)))
}

/// Whether a button of this name is a mark of `components/explain.rs`: named
/// after its topic or, without one, `EXPLANATION_OPEN`.
pub(crate) fn is_mark(words: &dyn crate::words::Words, name: &str) -> bool {
    name == words.explanation_open() || name.starts_with(&words.explanation_of(""))
}

/// Whether a dialog of this name is a mark's sheet, named as its mark is
/// or, without a topic, `EXPLANATION`.
pub(crate) fn is_sheet(words: &dyn crate::words::Words, name: &str) -> bool {
    name == words.explanation() || name.starts_with(&words.explanation_of(""))
}

impl Window {
    /// What the first node named `name` changes: each
    /// node it points at, by its role and its name.
    pub(crate) fn controlled(&self, name: &str) -> Vec<(Role, String)> {
        fn walk<'tree>(node: &AccessKitNode<'tree>, into: &mut Vec<AccessKitNode<'tree>>) {
            for child in node.children() {
                into.push(child);
                walk(&child, into);
            }
        }
        let mut all = Vec::new();
        walk(&self.tree().root(), &mut all);
        let Some(control) = all
            .iter()
            .find(|node| node.label().as_deref() == Some(name))
        else {
            return Vec::new();
        };
        control
            .data()
            .controls()
            .iter()
            .filter_map(|target| all.iter().find(|node| node.locate().0 == *target))
            .map(|node| (node.role(), node.label().unwrap_or_default()))
            .collect()
    }

    /// Every node in the open sheet of a mark, in the order they are read;
    /// none while no sheet stands.
    pub(crate) fn in_sheet(&self) -> Vec<Widget> {
        let speech = self.state.speech;
        self.find_all(Role::Dialog)
            .into_iter()
            .find(|each| is_sheet(&*speech, &each.name))
            .map(|sheet| self.under(Role::Dialog, &sheet.name))
            .unwrap_or_default()
    }
}

mod sweeps;

#[cfg(test)]
mod tests {
    //! One use of each of the harness's means, on the made-up machine.

    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    use super::*;
    use crate::shell::route::Page;

    /// Opened on a page, the window shows it, at the size asked for and at
    /// the second asked for; the model is the made-up service's then.
    #[test]
    fn it_opens_on_the_page_at_the_moment_and_size_asked_for() {
        let window = Opening::default()
            .page("settings")
            .seconds(7)
            .size(1600.0, 900.0)
            .open();
        assert_eq!(window.state.route.page(), Page::Settings);
        assert_eq!(window.size(), vec2(1600.0, 900.0));
        assert!((window.time() - 7.05).abs() < 1e-9, "{}", window.time());
        assert!(window.model.connected);
        let heading = window.find(Role::Heading, "Einstellungen");
        assert!(heading.rect.min.x > 216.0, "{heading:?}");
    }

    /// A control is found by its role and name, with its box and its
    /// states; a press in its middle does what a click does.
    #[test]
    fn a_control_is_found_by_its_name_and_pressed_where_it_stands() {
        let mut window = Window::open(Address::PLAIN);
        let link = window.find(Role::Link, "Sensoren");
        assert!(
            link.rect.width() > 100.0 && link.rect.height() > 20.0,
            "{link:?}"
        );
        assert!(!link.disabled);
        window.press(Role::Link, "Sensoren");
        assert_eq!(window.state.route.page(), Page::Sensors);
        assert!(window.try_find(Role::Link, "Nicht da").is_none());
        // egui_kittest's queries reach the same tree, and its nodes press.
        let rect = window.get_by_role_and_label(Role::Link, "Übersicht").rect();
        window
            .get_by_role_and_label(Role::Link, "Übersicht")
            .click();
        window.step();
        assert_eq!(window.state.route.page(), Page::Overview);
        assert_eq!(window.find(Role::Link, "Übersicht").rect, rect);
        let fold = window.get(starting(Role::Button, "Seitenleiste einklappen"));
        assert!(fold.rect().width() >= 24.0);
    }

    /// Ctrl+K and Escape, a key held down, and text typed where the
    /// keyboard is; where the keyboard is, as a screen reader is told.
    #[test]
    fn keys_and_text_reach_the_control_with_the_keyboard() {
        let mut window = Window::open(Address::PLAIN);
        window.ctrl(Key::K);
        let field = window
            .focused()
            .unwrap_or_else(|| panic!("the palette's field has the keyboard"));
        assert_eq!(field.role, Role::EditableComboBox, "{field:?}");
        assert_eq!(field.expanded, Some(true));
        window.type_text("temp");
        assert_eq!(window.state.command_palette.query, "temp");
        // Held down, the arrow walks on with every repeat, as three presses
        // walk.
        window.held(Modifiers::NONE, Key::ArrowDown, 2);
        let held = window.state.command_palette.selected.clone();
        let mut pressed = Window::open(Address::PLAIN);
        pressed.ctrl(Key::K);
        pressed.type_text("temp");
        let first = pressed.state.command_palette.selected.clone();
        for _ in 0..3 {
            pressed.key(Key::ArrowDown);
        }
        assert_eq!(held, pressed.state.command_palette.selected);
        assert_ne!(held, first);
        window.key(Key::Escape);
        assert!(!window.state.command_palette.open);
    }

    /// Time runs on to a moment, and the model with it.
    #[test]
    fn time_runs_to_a_moment_and_the_model_follows() {
        let mut window = Window::open(Address::PLAIN);
        let before = window.model.last_frame_at;
        window.run_to(8.0);
        assert!((window.time() - 8.0).abs() < 1e-6, "{}", window.time());
        let after = window.model.last_frame_at;
        assert_ne!(before, after);
    }

    /// The window made narrower and lower within a test, as a person drags
    /// it: the side bar folds by itself below 1180 px (ADR-0098).
    #[test]
    fn the_window_is_resized_within_a_test() {
        let mut window = Window::open(Address::PLAIN);
        let wide = window.find(Role::Navigation, "Hauptnavigation").rect;
        window.resize(1100.0, 600.0);
        let narrow = window.find(Role::Navigation, "Hauptnavigation").rect;
        assert!(narrow.width() < wide.width(), "{wide:?} {narrow:?}");
        assert_eq!(window.find(Role::Banner, "").rect.width(), 1100.0);
    }

    /// The pointer drags, turns the wheel and rests: a drag on the header's
    /// brand asks Windows to move the window, the wheel scrolls the page.
    #[test]
    fn the_pointer_drags_and_turns_the_wheel() {
        let mut window = Window::open(Address::PLAIN);
        let _ = window.take_commands();
        let at = window.find(Role::Label, "HardwareCockpit").rect.center();
        window.drag(at, at + vec2(40.0, 0.0));
        assert!(
            window
                .take_commands()
                .iter()
                .any(|command| matches!(command, ViewportCommand::StartDrag)),
        );
        let main = window.find(Role::Main, "").rect;
        let before = window.find(Role::Heading, "Übersicht").rect;
        window.wheel(main.center(), vec2(0.0, -200.0));
        window.run(4);
        let after = window.find(Role::Heading, "Übersicht").rect;
        assert!(after.min.y < before.min.y, "{before:?} {after:?}");
        window.hover(main.center());
    }

    /// The colours painted in a box: the side bar's own ground, and the
    /// text of its entries.
    #[test]
    fn the_colours_painted_in_a_box_are_read() {
        let window = Window::open(Address::PLAIN);
        let palette = window.state.palette();
        let entry = window.find(Role::Link, "Sensoren").rect;
        let colours = window.colours_in(entry);
        assert!(colours.contains(&palette.bg_panel), "{colours:?}");
        assert!(colours.len() > 1, "{colours:?}");
        assert_eq!(
            window.colours_in(Rect::from_min_size(pos2(-50.0, -50.0), vec2(10.0, 10.0))),
            []
        );
    }

    /// What goes to Windows: the window's title named after the page, and
    /// a text put on the clipboard.
    #[test]
    fn the_title_and_the_clipboard_are_read_from_the_output() {
        let mut window = Window::open(Address::PLAIN);
        let _ = window.take_commands();
        window.press(Role::Link, "Sensoren");
        let titles: Vec<String> = window
            .take_commands()
            .into_iter()
            .filter_map(|command| match command {
                ViewportCommand::Title(title) => Some(title),
                _ => None,
            })
            .collect();
        assert_eq!(titles, ["Sensoren – HardwareCockpit"]);
        window.ctx().copy_text("abc".to_owned());
        window.run(1);
        assert_eq!(window.take_copied(), ["abc"]);
    }

    /// The questions the pages put, answered by the made-up service at the
    /// window's moment; an errand answered by hand.
    #[test]
    fn the_made_up_service_answers_what_the_window_asks() {
        let mut window = Opening::default().page("settings").open();
        let errands = window.errands();
        assert_eq!(errands.len(), 1, "{errands:?}");
        assert_eq!(errands[0].0, Errand::Autostart);
        window.answer(errands[0].1, &Ok(Value::Bool(true)));
        let answered = window.answer_from_mock();
        assert!(
            answered.iter().any(|method| method == "api.consents.list"),
            "{answered:?}"
        );
        assert_eq!(window.asked(), []);
    }

    /// What a screen reader reads, in order: the landmarks first.
    #[test]
    fn the_spoken_tree_is_read() {
        let window = Window::open(Address::PLAIN);
        let spoken = window.spoken();
        let roles: Vec<Role> = spoken.iter().map(|(_, role, _)| *role).collect();
        assert!(roles.contains(&Role::Banner), "{spoken:#?}");
        assert!(roles.contains(&Role::Main), "{spoken:#?}");
        assert!(
            spoken
                .iter()
                .any(|(_, role, name)| *role == Role::Navigation && name == "Hauptnavigation"),
        );
        // One heading of the first level, the page's.
        let headings: Vec<Widget> = window
            .find_all(Role::Heading)
            .into_iter()
            .filter(|heading| heading.name == "Übersicht")
            .collect();
        assert_eq!(headings.len(), 1, "{headings:#?}");
    }
}
