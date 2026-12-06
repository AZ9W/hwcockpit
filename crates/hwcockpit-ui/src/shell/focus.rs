// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The keyboard in the frame: the order Tab walks, the ring that shows where
//! the keyboard is, and where it lands on the page.
//!
//! Tab walks the reading order; a ring of 2 px in the accent (`Highlight`
//! in a contrast theme, `Palette::focus`) stands 2 px outside a control
//! reached by keys and none round one clicked; the focus goes to the page's
//! heading when a page is opened and to `main` after the skip link. egui
//! walks the order its widgets are made in, moves the focus with the arrow
//! keys as well and drops it on Escape; none of that is wanted here. So the
//! frame takes Tab over ([`Focus::begin`] cancels egui's step, [`Focus::end`]
//! makes its own), and keeps the order itself: each control that Tab stops
//! at says so with [`Focus::stop`], in the reading order.
//!
//! Measured in the mock on 2026-10-30 at 1240 by 760, Tab
//! from the start: the skip link, the palette's field, "verbunden", the
//! light, the theme switch's chosen button, the three window buttons, the
//! side bar's entries, the fold, then into the page and on to the status
//! bar. A press on an entry opened its page with the focus on the page's
//! heading, and Tab went on from there into the page; after the skip link it
//! was `main`, ringed as well.
//!
//! The egui widgets of the frame are still focusable to egui
//! (`Sense::click`), so that a screen reader's focus and egui's own Enter
//! and Space reach them; only the stepping is the frame's.
//!
//! # A dialog's trap
//!
//! A dialog keeps the keyboard to itself while it stands
//! (`dialogs/shell.rs`): [`Focus::trap`] says a dialog stands this frame,
//! its controls are stops of its own order ([`Focus::trap_stop`]), and Tab
//! walks round them alone. As it opens, the keyboard goes to the control the
//! dialog names ([`Focus::trap_land`]) or its first stop; focus that lands
//! outside is pulled back in; Escape is taken from the page behind it and
//! kept for the dialog ([`Focus::escaped`]). A dialog that is not drawn in a
//! frame has gone, and the keyboard goes back to what held it when it
//! opened - or, where that control is gone or refuses it by then, to the
//! page's heading.
//!
//! # A sheet's hold
//!
//! The sheet an info mark opens (`components/explain.rs`)
//! holds the keyboard on itself while it stands - it has nothing Tab could
//! reach, so Tab goes nowhere - and gives it back to its mark on Escape.
//! Which mark's sheet stands is kept here ([`Focus::sheet`]), one at a time,
//! and a sheet whose mark was not drawn in a frame has gone with its page.
//!
//! # Into sight
//!
//! A control the keyboard reaches is scrolled into sight in every box round
//! it, centred where it was out of sight, whether Tab moved the keyboard
//! there, a dialog as it opened, or the window itself; a press with the
//! pointer moves nothing. The frame notes the control the keyboard
//! went to in a frame without a press ([`Focus::end`]), where it is drawn
//! in the next ([`Focus::mark`]), and each box that scrolls asks whether it
//! was drawn inside it ([`Focus::arrived_in`], `scroll.rs`).

use egui::{
    FocusDirection, Id, Key, LayerId, PointerButton, Rect, Response, Stroke, StrokeKind, Ui,
};

use super::snapped;
use crate::look::Palette;

/// Where the focus stands on the page rather than on a control of the
/// frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Landing {
    /// On `main`, after the skip link.
    Main,
    /// On the page's heading, after a change of page.
    Title,
    /// On a heading the window gives the keyboard and that shows no ring
    /// for it: the setup's step, as it appears. Tab goes on
    /// from it into the page.
    Heading,
}

/// The focus ring round a box: so far from its edge, following its corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Ring {
    rect: Rect,
    radius: f32,
    offset: f32,
    /// The layer of the control it rings, where that is not the frame's -
    /// a field over the status bar, a toast - so that the ring is drawn over
    /// it and not under.
    layer: Option<LayerId>,
    /// Where a ring on such a layer is cut: a dialog that scrolls cuts
    /// what it scrolled out of sight, the ring of a control there with it.
    clip: Option<Rect>,
}

impl Ring {
    /// The window's ring round a box with this corner: 2 px outside it.
    pub(crate) fn around(rect: Rect, radius: f32) -> Self {
        Self {
            rect,
            radius,
            offset: 2.0,
            layer: None,
            clip: None,
        }
    }

    /// The ring drawn 3 px inside the box instead: the window buttons touch
    /// the window's edge and each other.
    pub(crate) fn inside(rect: Rect) -> Self {
        Self {
            rect,
            radius: 0.0,
            offset: -3.0,
            layer: None,
            clip: None,
        }
    }

    /// The ring lying against the box: the zoom's button in the status bar,
    /// which has two and a half pixels to the window's lower edge.
    pub(crate) fn flush(rect: Rect, radius: f32) -> Self {
        Self {
            rect,
            radius,
            offset: 0.0,
            layer: None,
            clip: None,
        }
    }

    /// The ring drawn `by` points inside the box, square: the strip's
    /// separator, whose ring two pixels outside would lie over the page's
    /// last line - 2 px in.
    pub(crate) fn inset(rect: Rect, by: f32) -> Self {
        Self {
            rect,
            radius: 0.0,
            offset: -by,
            layer: None,
            clip: None,
        }
    }

    /// No ring of the window's: a control that draws its own - a point of
    /// the curve editor's plot, ringed by a circle - asks [Focus::visible]
    /// and paints it.
    pub(crate) fn own() -> Self {
        Self {
            rect: Rect::NOTHING,
            radius: 0.0,
            offset: 0.0,
            layer: None,
            clip: None,
        }
    }

    fn paint(self, ui: &Ui, palette: &Palette) {
        if !self.rect.is_positive() {
            return;
        }
        // The outline's inner edge is the box moved out by the offset, its
        // corner by as much; the 2 px go outwards from there.
        let edge = snapped(ui, self.rect.expand(self.offset));
        let corner = (self.radius + self.offset).max(0.0);
        let painter = self.layer.map_or_else(
            || ui.painter().clone(),
            |layer| ui.ctx().layer_painter(layer),
        );
        let painter = match self.clip {
            Some(clip) => painter.with_clip_rect(clip),
            None => painter,
        };
        painter.rect_stroke(
            edge,
            super::radius(corner),
            Stroke::new(2.0, palette.focus()),
            StrokeKind::Outside,
        );
    }
}

/// The mark of the chosen one while a contrast theme forces the colours: a
/// line of 2 px in `Highlight`, 2 px inside the edge, round every current,
/// chosen or checked one. Nothing otherwise - the component's own mark
/// says it there, and in that mode it is gone: a background or a bar of
/// the window's colour becomes `Canvas` on `Canvas`.
///
/// With the keyboard on the chosen one, a double line of 6 px stands from
/// 2 px inside the edge: this mark as its inner line, and the
/// ring the frame draws 2 px outside the box ([`Ring::around`]) as its
/// outer - so the two, each drawn, are that line.
pub(crate) fn chosen(painter: &egui::Painter, rect: Rect, radius: f32, palette: &Palette) {
    let Some(system) = palette.forced else {
        return;
    };
    painter.rect_stroke(
        rect,
        super::radius(radius),
        Stroke::new(2.0, system.highlight),
        StrokeKind::Inside,
    );
}

/// Where the controls drawn inside a box that scrolls begin among the
/// frame's controls ([`Focus::region`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Region(usize);

/// Where the control the keyboard went to was drawn: how many controls came
/// before it this frame, on which layer, in which box.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Arrival {
    at: usize,
    layer: LayerId,
    rect: Rect,
}

/// Which way Tab steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Next,
    Previous,
}

/// The keys that count as **operating** this window, and so put the
/// ring back on what has the focus (ADR-0283).
///
/// Two kinds, and nothing else:
///
/// - those that **move** the focus - `Tab` either way, and the arrows a
///   list, a trap or the theme switch walks with;
/// - those that **use** what has it - `Enter` and `Space` on a control,
///   `Escape` to leave, and the four a chart's slider takes
///   (`crates/hwcockpit-ui/src/charts/chart.rs`).
///
/// Everything else - a shortcut, a function key, a letter typed at
/// nothing - leaves the ring as it was. A key is not keyboard
/// operation just by being a key; that is what this list comes
/// from (`a_press_takes_the_ring_away_and_any_key_at_all_brings_it_back`
/// measured it before the change).
///
/// **Whoever teaches this window to walk something with a new key adds
/// it here**, or that key will move the focus without showing it.
/// `every_key_that_moves_the_focus_counts_as_operating` holds the list
/// against this module; it cannot hold it against a key nobody told it
/// about, which is the cost ADR-0283 names.
const OPERATING: [Key; 12] = [
    Key::Tab,
    Key::ArrowUp,
    Key::ArrowDown,
    Key::ArrowLeft,
    Key::ArrowRight,
    Key::Home,
    Key::End,
    Key::PageUp,
    Key::PageDown,
    Key::Enter,
    Key::Space,
    Key::Escape,
];

/// What the keys have done, as the ring asks it.
#[derive(Debug, Default)]
struct Keys {
    /// Whether the last thing done was done with keys: the ring stands
    /// round what keys reached and not round what was clicked. What
    /// counts as "with keys" is [`OPERATING`] (ADR-0283).
    operating: bool,
    /// Whether **any** key fell this frame, whatever it was. Not the
    /// ring's rule - [`OPERATING`] is - but what tells a focus the
    /// window moves itself this frame from one it moves after a press:
    /// a dialog opened with `Strg+K` is keyboard operation although `K`
    /// is on no list ([`Focus::hand`]).
    any_now: bool,
}

/// The frame's keyboard, kept from frame to frame by the frame's state.
#[derive(Debug, Default)]
pub(crate) struct Focus {
    /// What the keys have done ([`Keys`]).
    keys: Keys,
    /// The focus stands on the page and on no control of the frame.
    landed: Option<Landing>,
    /// What egui had the focus on at the end of the last frame, to give it
    /// back where egui dropped it on Escape.
    held: Option<Id>,
    /// This frame's Tab, taken from egui.
    step: Option<Step>,
    /// This frame's stops, in the document's order.
    order: Vec<Id>,
    /// Controls that hold the focus without being a stop of their own, and
    /// the stop they stand at: the theme switch's other buttons.
    members: Vec<(Id, usize)>,
    /// How many stops come before `main`.
    main_at: Option<usize>,
    /// The boxes the focus lands on, as this frame laid them out.
    main: Option<Rect>,
    title: Option<Rect>,
    /// The ring of the control with the focus, painted last.
    ring: Option<Ring>,
    /// The layer the frame is drawn on: a control on another one - a
    /// dialog's, a toast's - has its ring drawn on its own layer.
    base: Option<LayerId>,
    /// The dialogs that stand, the one over the others last.
    traps: Vec<Trap>,
    /// Escape, taken from the page for the dialog that stands.
    escape: bool,
    /// The control the keyboard goes back to at the start of the next
    /// frame, a dialog having gone - and whether the page's heading takes
    /// it where that control no longer can.
    hand_back: Option<Id>,
    /// Frames left before the page's heading takes the keyboard where the
    /// control handed it was not there to keep it: egui keeps a focus it
    /// gave in a frame through that frame and drops it at the end of the
    /// next where nothing claimed it.
    land_after: u8,
    /// The info mark whose sheet stands, whether its mark was drawn this
    /// frame, and the sentence of a sheet to be opened by the mark that
    /// says it (the pictures').
    sheet: Option<Id>,
    sheet_seen: bool,
    pub(crate) sheet_wanted: Option<String>,
    /// The ring of a control ringed whenever it has the focus,
    /// drawn after a press as well ([`Focus::ring_focused`]).
    forced: Option<Ring>,
    /// The control the keyboard went to in the last frame, to be brought
    /// into sight in this one, and where it was drawn.
    arrived: Option<Id>,
    arrival: Option<Arrival>,
    /// How many controls this frame has marked so far.
    marks: usize,
    /// The boxes that scroll round what is being drawn, the innermost last,
    /// each on its layer: a ring is cut at the edge of the innermost on its
    /// control's layer, at the box that scrolls it.
    clips: Vec<(LayerId, Rect)>,
}

/// A dialog that keeps the keyboard to itself.
#[derive(Debug, Clone)]
struct Trap {
    id: Id,
    /// What held the keyboard as it opened, and where it stood on the page
    /// if nothing did.
    before: Option<Id>,
    before_landed: Option<Landing>,
    /// Where the keyboard goes as it opens; its first stop where it names
    /// none.
    landing: Option<Id>,
    /// Whether the keyboard has gone in.
    arrived: bool,
    /// Whether it was drawn this frame.
    seen: bool,
    /// Its stops, in the order they were drawn.
    order: Vec<Id>,
    /// What holds the keyboard inside it without being a stop - a text that
    /// only takes it as the dialog opens, and that Tab never reaches.
    held: Vec<Id>,
    /// The layer it is drawn on: a control made there that asks for an
    /// ordinary stop - a list, a button of the components - is one of its
    /// stops.
    layer: Option<LayerId>,
}

/// What the keys of one frame struck.
struct Struck {
    /// Whether any key or character came at all.
    any: bool,
    /// Whether any of them operated this window ([`OPERATING`], or
    /// anything at all while the focus takes text).
    operating: bool,
}

/// What this frame's keys struck. `typing` is whether the focus is on
/// something that takes text, as the last frame left it: typing into a
/// field is keyboard operation whatever the letter, and the field was
/// very likely clicked into (ADR-0283).
fn struck(input: &egui::InputState, typing: bool) -> Struck {
    let mut struck = Struck {
        any: false,
        operating: false,
    };
    for event in &input.events {
        match event {
            egui::Event::Key {
                key, pressed: true, ..
            } => {
                struck.any = true;
                struck.operating |= typing || OPERATING.contains(key);
            }
            egui::Event::Text(_) => {
                struck.any = true;
                struck.operating |= typing;
            }
            _ => {}
        }
    }
    struck
}

/// The step this frame's `Tab` asks for, where it asks for one.
fn step_of(input: &egui::InputState) -> Option<Step> {
    input.events.iter().find_map(|event| match event {
        egui::Event::Key {
            key: Key::Tab,
            pressed: true,
            modifiers,
            ..
        } if modifiers.is_none() => Some(Step::Next),
        egui::Event::Key {
            key: Key::Tab,
            pressed: true,
            modifiers,
            ..
        } if modifiers.shift_only() => Some(Step::Previous),
        _ => None,
    })
}

impl Focus {
    /// Before anything of the frame is made: what the keys and the pointer
    /// did, and egui's own step taken away.
    pub(crate) fn begin(&mut self, ui: &Ui) {
        // Asked before the input is locked: reading the context from
        // inside  deadlocks it.
        let typing = ui.ctx().egui_wants_keyboard_input();
        let (step, struck, pressed, escape) = ui.input(|input| {
            (
                step_of(input),
                struck(input, typing),
                input.pointer.any_pressed(),
                input.key_pressed(Key::Escape),
            )
        });
        self.keys.any_now = struck.any;
        if struck.operating {
            self.keys.operating = true;
        }
        if pressed {
            self.keys.operating = false;
            self.keys.any_now = false;
            self.landed = None;
        }
        self.marks = 0;
        self.arrival = None;
        self.clips.clear();
        self.step = step;
        ui.ctx().memory_mut(|memory| {
            memory.move_focus(FocusDirection::None);
            if escape
                && memory.focused().is_none()
                && let Some(held) = self.held
            {
                memory.request_focus(held);
            }
        });
        // A sheet whose mark was not drawn last frame went with its page.
        if !self.sheet_seen {
            self.sheet = None;
        }
        self.sheet_seen = false;
        // Escape belongs to the dialog that stands, or to the sheet, and not
        // to the page behind either: taken out of the frame's input before
        // anything of the page reads it.
        self.escape = false;
        if escape && (!self.traps.is_empty() || self.sheet.is_some()) {
            self.escape = true;
            ui.ctx().input_mut(|input| {
                input.events.retain(|event| {
                    !matches!(
                        event,
                        egui::Event::Key {
                            key: Key::Escape,
                            ..
                        }
                    )
                });
            });
        }
        // A dialog went: the keyboard back to what held it, and to the
        // page's heading where that can no longer take it - looked at two
        // frames later, once egui has dropped a focus nothing claimed. The
        // frames are owed whether or not anything else asks for them.
        if self.land_after > 0 {
            self.land_after -= 1;
            if self.land_after > 0 {
                ui.ctx().request_repaint();
            } else if ui.ctx().memory(egui::Memory::focused).is_none()
                && self.landed.is_none()
                && self.traps.is_empty()
            {
                self.landed = Some(Landing::Title);
            }
        }
        if let Some(back) = self.hand_back.take() {
            ui.ctx().memory_mut(|memory| memory.request_focus(back));
            self.landed = None;
            self.land_after = 2;
            ui.ctx().request_repaint();
        }
        for trap in &mut self.traps {
            trap.seen = false;
        }
        self.base = Some(ui.layer_id());
        self.order.clear();
        self.members.clear();
        self.main_at = None;
        self.main = None;
        self.title = None;
        self.ring = None;
        self.forced = None;
    }

    /// Whether a dialog stood last frame: the frame's keys rest behind it,
    /// and the palette does not open over it.
    pub(crate) fn covered(&self) -> bool {
        !self.traps.is_empty()
    }

    /// A dialog stands this frame: the controls made
    /// after this up to the next dialog are its stops. Noted as it opens:
    /// what held the keyboard, to give it back to.
    pub(crate) fn trap(&mut self, ui: &Ui, id: Id) {
        if let Some(at) = self.traps.iter().position(|trap| trap.id == id) {
            // The one drawn now is the one the next stops belong to.
            let mut trap = self.traps.remove(at);
            trap.seen = true;
            trap.order.clear();
            trap.held.clear();
            self.traps.push(trap);
            return;
        }
        // What has the keyboard, or had it at the end of the last frame: a
        // pick in a list's popup takes it off the list's button in the frame
        // the dialog opens, and the list is what gets it back.
        let before = ui.ctx().memory(egui::Memory::focused).or(self.held);
        self.traps.push(Trap {
            id,
            before,
            before_landed: self.landed,
            landing: None,
            arrived: false,
            seen: true,
            order: Vec::new(),
            held: Vec::new(),
            layer: Some(ui.layer_id()),
        });
        // The ring of what opened it, or of the heading the keyboard stood
        // on, is not drawn over the scrim.
        self.ring = None;
        self.landed = None;
    }

    /// Where the keyboard goes as the dialog drawn now opens - the answer
    /// that changes nothing, in the questions that take something away.
    pub(crate) fn trap_land(&mut self, id: Id) {
        if let Some(trap) = self.traps.last_mut() {
            trap.landing = Some(id);
        }
    }

    /// After the dialog drawn now has made its stops, its view having changed
    /// under the keyboard: where the focus is no longer one of them - the
    /// control that had it went with the view it was in -, the new view's
    /// starting point takes it (the bench's dialogs). Focus still inside is
    /// left where it is.
    pub(crate) fn trap_settle(&mut self, ui: &Ui, id: Id) {
        let focused = ui.ctx().memory(egui::Memory::focused);
        let Some(trap) = self.traps.last() else {
            return;
        };
        let inside = focused
            .is_some_and(|focused| trap.order.contains(&focused) || trap.held.contains(&focused));
        if !inside {
            ui.ctx().memory_mut(|memory| memory.request_focus(id));
            self.landed = None;
        }
    }

    /// A stop of the dialog drawn now, in its own order. Says whether it has
    /// the focus.
    pub(crate) fn trap_stop(&mut self, ui: &Ui, response: &Response, ring: Ring) -> bool {
        if let Some(trap) = self.traps.last_mut() {
            trap.order.push(response.id);
        }
        self.mark(ui, response, ring)
    }

    /// A control of the dialog drawn now that holds the keyboard without
    /// being a stop of its own: Tab goes on from it to the dialog's first
    /// stop. Says whether it has the focus.
    pub(crate) fn trap_held(&mut self, ui: &Ui, response: &Response, ring: Ring) -> bool {
        if let Some(trap) = self.traps.last_mut() {
            trap.held.push(response.id);
        }
        self.mark(ui, response, ring)
    }

    /// Whether Escape was pressed this frame for the dialog that stands, or
    /// for the sheet: the page behind did not hear it.
    pub(crate) fn escaped(&self) -> bool {
        self.escape
    }

    /// Whether the sheet of the mark `id` stands, the mark drawn this frame.
    pub(crate) fn sheet(&mut self, id: Id) -> bool {
        let open = self.sheet == Some(id);
        if open {
            self.sheet_seen = true;
        }
        open
    }

    /// Opens the sheet of the mark `id`, closing any other: the keyboard on
    /// the sheet, off the mark, which shows no ring then.
    pub(crate) fn open_sheet(&mut self, ui: &Ui, id: Id) {
        self.sheet = Some(id);
        self.sheet_seen = true;
        ui.ctx().memory_mut(|memory| memory.surrender_focus(id));
        self.landed = None;
    }

    /// Closes the sheet; with `back`, the keyboard goes to its mark, as
    /// after Escape.
    pub(crate) fn close_sheet(&mut self, ui: &Ui, back: bool) {
        if let Some(mark) = self.sheet.take()
            && back
        {
            ui.ctx().memory_mut(|memory| memory.request_focus(mark));
        }
    }

    /// A control Tab stops at, in the document's order, with the ring it
    /// gets. Says whether it has the focus.
    pub(crate) fn stop(&mut self, ui: &Ui, response: &Response, ring: Ring) -> bool {
        // Made on the layer of the dialog drawn now: one of its stops.
        if let Some(trap) = self
            .traps
            .last_mut()
            .filter(|trap| trap.seen && trap.layer == Some(ui.layer_id()))
        {
            trap.order.push(response.id);
        } else {
            self.order.push(response.id);
        }
        self.mark(ui, response, ring)
    }

    /// Keeps a stop's place in the order for a control made later in the
    /// frame - the skip link, first in the document and drawn last over the
    /// header.
    pub(crate) fn reserve(&mut self, id: Id) {
        self.order.push(id);
    }

    /// The control a place was kept for. Says whether it has the focus.
    pub(crate) fn reserved(&mut self, ui: &Ui, response: &Response, ring: Ring) -> bool {
        self.mark(ui, response, ring)
    }

    /// A control that takes the focus without being a stop of its own: it
    /// counts as standing at the last stop made.
    pub(crate) fn member(&mut self, ui: &Ui, response: &Response, ring: Ring) -> bool {
        if let Some(at) = self.order.len().checked_sub(1) {
            self.members.push((response.id, at));
        }
        self.mark(ui, response, ring)
    }

    /// A control inside something that keeps the keyboard to itself - the
    /// zoom's field, the palette's field - which is no stop of the window's
    /// order: it takes the focus on a press and shows the ring, and its owner
    /// walks Tab through it ([`Focus::take_step`]). Says whether it has the
    /// focus.
    pub(crate) fn held(&mut self, ui: &Ui, response: &Response, ring: Ring) -> bool {
        self.mark(ui, response, ring)
    }

    /// Takes this frame's Tab from the window's order, for a control that
    /// keeps the keyboard to itself and walks it there: the zoom's field,
    /// the palette.
    pub(crate) fn take_step(&mut self) -> Option<Step> {
        self.step.take()
    }

    /// A press puts the focus on what was pressed, a button or a link;
    /// egui gives it to nothing.
    fn mark(&mut self, ui: &Ui, response: &Response, ring: Ring) -> bool {
        if response.is_pointer_button_down_on()
            && ui.input(|input| input.pointer.button_pressed(PointerButton::Primary))
        {
            response.request_focus();
            self.landed = None;
        }
        if self.arrived == Some(response.id) {
            self.arrival = Some(Arrival {
                at: self.marks,
                layer: response.layer_id,
                rect: response.rect,
            });
        }
        self.marks += 1;
        let focused = response.has_focus();
        if focused && self.keys.operating {
            // On its own layer where that is not the frame's, so that the
            // ring lies over a dialog's ground and not under it; cut where
            // the box it scrolls in ends, or where its layer is cut.
            let base = self.base.unwrap_or_else(|| ui.layer_id());
            let layer = Some(response.layer_id).filter(|layer| *layer != base);
            let boxed = self
                .clips
                .iter()
                .rev()
                .find(|(on, _)| *on == response.layer_id)
                .map(|(_, clip)| *clip);
            let clip = match (boxed, layer) {
                (Some(clip), _) => Some(clip),
                (None, Some(_)) => Some(ui.clip_rect()),
                (None, None) => None,
            };
            self.ring = Some(Ring {
                layer,
                clip,
                ..ring
            });
        }
        focused
    }

    /// Where the controls of a box that scrolls begin: those drawn from now
    /// on are inside it until it asks [`Focus::arrived_in`].
    pub(crate) fn region(&self) -> Region {
        Region(self.marks)
    }

    /// A box that scrolls stands round what is drawn from now on on `ui`'s
    /// layer, seen through `view`: the rings drawn in it are cut there.
    pub(crate) fn clip(&mut self, ui: &Ui, view: Rect) {
        self.clips.push((ui.layer_id(), view));
    }

    /// The box opened last by [`Focus::clip`] is drawn.
    pub(crate) fn unclip(&mut self) {
        self.clips.pop();
    }

    /// The controls drawn since `region` began stand `by` away from where
    /// they would stand without being held in sight - a bar that sticks to
    /// `main`'s foot: the one the keyboard went to is brought into sight by
    /// its place in the flow (measured on 2026-11-02: Tab to the setup's bar scrolled
    /// `main` to its foot).
    pub(crate) fn shift_arrival(&mut self, region: Region, by: egui::Vec2) {
        if let Some(arrival) = self
            .arrival
            .as_mut()
            .filter(|arrival| arrival.at >= region.0)
        {
            arrival.rect = arrival.rect.translate(by);
        }
    }

    /// Where the control the keyboard went to was drawn this frame, if it
    /// was drawn on `ui`'s layer since `region` began: the box asking holds
    /// it, and brings it into sight (`scroll.rs`).
    pub(crate) fn arrived_in(&self, ui: &Ui, region: Region) -> Option<Rect> {
        self.arrival
            .filter(|arrival| arrival.at >= region.0 && arrival.layer == ui.layer_id())
            .map(|arrival| arrival.rect)
    }

    /// Where `main` stands among the stops, and the boxes the focus lands
    /// on in it: `main` itself and the page's heading, where it has one.
    pub(crate) fn main(&mut self, main: Rect, title: Option<Rect>) {
        self.main_at.get_or_insert(self.order.len());
        self.main = Some(main);
        self.title = title;
    }

    /// `main` begins here among the stops, before what is drawn in it ahead
    /// of the page's heading - the connection panel - whose stops are then
    /// the page's first.
    pub(crate) fn main_begins(&mut self) {
        self.main_at = Some(self.order.len());
    }

    /// Puts the focus on the page: off the frame's
    /// controls, so that the next Tab goes into the page.
    pub(crate) fn land(&mut self, ui: &Ui, landing: Landing) {
        ui.ctx().memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
        self.landed = Some(landing);
    }

    /// Moves the focus to a control from the frame's own keys - the theme
    /// switch's arrows.
    pub(crate) fn give(&mut self, ui: &Ui, id: Id) {
        ui.ctx().memory_mut(|memory| memory.request_focus(id));
        self.landed = None;
        self.keys.operating = true;
    }

    /// Moves the focus to a control from the window itself - the strip's
    /// button after the strip closed round the keyboard, a dialog's first
    /// stop as it opens.
    ///
    /// **Ringed where a key fell this frame**, whatever that key was: a
    /// dialog opened with `Strg+K` is keyboard operation although `K` is
    /// on no list, and what it focuses must show where the keyboard went
    /// (ADR-0283). After a press, nothing is ringed.
    pub(crate) fn hand(&mut self, ui: &Ui, id: Id) {
        ui.ctx().memory_mut(|memory| memory.request_focus(id));
        self.landed = None;
        if self.keys.any_now {
            self.keys.operating = true;
        }
    }

    /// Nothing pressed yet, as in a window nobody has touched: what the
    /// window focuses is ringed then (the pictures').
    #[cfg(test)]
    #[cfg(feature = "mock")]
    pub(crate) fn unpressed(&mut self) {
        self.keys.operating = true;
    }

    /// Rings the control `id` whenever it has the focus, however it got it:
    /// a list to choose from takes keys of its own, and its ring holds after
    /// a press as well - the bench's dialogs focus theirs as they open.
    pub(crate) fn ring_focused(&mut self, ui: &Ui, id: Id, ring: Ring) {
        if ui.ctx().memory(|memory| memory.has_focus(id)) {
            let base = self.base.unwrap_or_else(|| ui.layer_id());
            let layer = Some(ui.layer_id()).filter(|layer| *layer != base);
            let clip = layer.map(|_| ui.clip_rect());
            self.forced = Some(Ring {
                layer,
                clip,
                ..ring
            });
        }
    }

    /// Whether a control that has the focus shows its ring: where the last
    /// thing done was a key.
    pub(crate) fn visible(&self, focused: bool) -> bool {
        focused && self.keys.operating
    }

    /// Whether the focus stands on the page, and where.
    pub(crate) fn landed(&self) -> Option<Landing> {
        self.landed
    }
    /// After everything of the frame is made: the step Tab asked for, and
    /// the ring.
    pub(crate) fn end(&mut self, ui: &Ui, palette: &Palette) {
        self.end_traps(ui);
        if let Some(step) = self.step.take()
            && let Some(next) = self.next(ui, step)
        {
            ui.ctx().memory_mut(|memory| memory.request_focus(next));
            self.landed = None;
            // Drawn this frame already: the control has it now.
            self.ring = None;
        }
        // The control the keyboard went to this frame - by Tab, by a dialog,
        // by a script - and not by a press: the next frame brings it into
        // sight.
        let now = ui.ctx().memory(egui::Memory::focused);
        let pressed = ui.input(|input| input.pointer.any_pressed());
        self.arrived = now.filter(|now| Some(*now) != self.held && !pressed);
        self.held = now;
        if !self.keys.operating {
            if let Some(forced) = self.forced.take() {
                forced.paint(ui, palette);
            }
            return;
        }
        let landing = match self.landed {
            Some(Landing::Title) => self.title.or(self.main),
            Some(Landing::Main) => self.main,
            Some(Landing::Heading) | None => None,
        };
        if let Some(rect) = landing {
            Ring::around(rect, 0.0).paint(ui, palette);
        } else if let Some(ring) = self.ring {
            ring.paint(ui, palette);
        }
    }

    /// The dialogs, after everything of the frame is made: those not drawn
    /// have gone, and the keyboard goes back to what held it as the first of
    /// them opened; the one that stands takes the keyboard as it opens,
    /// walks Tab round its own stops and pulls back a focus that went
    /// outside.
    fn end_traps(&mut self, ui: &Ui) {
        let (gone, standing): (Vec<Trap>, Vec<Trap>) = std::mem::take(&mut self.traps)
            .into_iter()
            .partition(|trap| !trap.seen);
        self.traps = standing;
        if let Some(first) = gone.first() {
            match first.before {
                Some(before) => {
                    self.hand_back = Some(before);
                }
                // Not while another dialog stands: the keyboard is that
                // one's, and the page behind could not take it.
                None if !self.traps.is_empty() => {}
                None => {
                    self.landed = first.before_landed.or(Some(Landing::Title));
                }
            }
            // A press that let it go may have handed the keyboard on to
            // nothing; the next frame gives it back.
            ui.ctx().memory_mut(|memory| {
                if let Some(id) = memory.focused() {
                    memory.surrender_focus(id);
                }
            });
        }
        let Some(trap) = self.traps.last_mut() else {
            return;
        };
        let step = self.step.take();
        let focused = ui.ctx().memory(egui::Memory::focused);
        let target = if trap.arrived {
            let at = focused.and_then(|id| trap.order.iter().position(|stop| *stop == id));
            let count = trap.order.len();
            match (step, at) {
                _ if count == 0 => None,
                (Some(Step::Next), Some(at)) => trap.order.get((at + 1) % count).copied(),
                (Some(Step::Previous), Some(at)) => {
                    trap.order.get((at + count - 1) % count).copied()
                }
                (Some(Step::Next), None) => trap.order.first().copied(),
                (Some(Step::Previous), None) => trap.order.last().copied(),
                // Something outside took it: pulled back in.
                (None, None) if focused.is_some_and(|id| !trap.held.contains(&id)) => {
                    trap.order.first().copied()
                }
                (None, _) => None,
            }
        } else {
            trap.arrived = true;
            trap.landing.or_else(|| trap.order.first().copied())
        };
        if let Some(target) = target {
            ui.ctx().memory_mut(|memory| memory.request_focus(target));
            self.landed = None;
            self.ring = None;
            // A dialog opened from a key takes the keyboard with it, even
            // where that key is on no list - `Strg+K` for the palette
            // (ADR-0283).
            if self.keys.any_now {
                self.keys.operating = true;
            }
        }
    }

    /// The stop a step leads to: the next or the one before the control
    /// with the focus, round from the end to the start; from the page, the first after
    /// `main` or the last before it; from nowhere, the first or the last.
    fn next(&self, ui: &Ui, step: Step) -> Option<Id> {
        let count = self.order.len();
        if count == 0 {
            return None;
        }
        let focused = ui.ctx().memory(egui::Memory::focused);
        let at = focused.and_then(|id| {
            self.order.iter().position(|stop| *stop == id).or_else(|| {
                self.members
                    .iter()
                    .find(|(member, _)| *member == id)
                    .map(|(_, at)| *at)
            })
        });
        let index = match (at, self.landed.and(self.main_at), step) {
            (Some(at), _, Step::Next) => (at + 1) % count,
            (Some(at), _, Step::Previous) => (at + count - 1) % count,
            (None, Some(main), Step::Next) => main % count,
            (None, Some(main), Step::Previous) => (main + count - 1) % count,
            (None, None, Step::Next) => 0,
            (None, None, Step::Previous) => count - 1,
        };
        self.order.get(index).copied()
    }
}

/// Whether a control was set off: pressed and let go on it, or Enter on it
/// with the focus there - and Space too, where it is a button and not a
/// link.
pub(crate) fn activated(ui: &Ui, response: &Response, link: bool) -> bool {
    if !response.clicked() {
        return false;
    }
    if link && !response.clicked_by(PointerButton::Primary) {
        return ui.input(|input| input.key_pressed(Key::Enter));
    }
    true
}

#[cfg(test)]
mod tests {
    use egui::{Context, Event, Modifiers, RawInput, Sense, pos2, vec2};

    use super::*;
    use crate::look;

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// Runs a frame, the textures it asks for dropped: nothing is drawn.
    fn run(ctx: &Context, input: RawInput, mut ui: impl FnMut(&mut Ui)) {
        let mut output = ctx.run_ui(input, |inner| ui(inner));
        output.textures_delta.clear();
    }

    /// The boxes a frame painted, each with its fill, its line and where the
    /// line lies.
    fn rects_painted(paint: impl Fn(&mut Ui)) -> Vec<egui::epaint::RectShape> {
        let ctx = Context::default();
        let mut output = ctx.run_ui(RawInput::default(), |ui| paint(ui));
        output.textures_delta.clear();
        output
            .shapes
            .into_iter()
            .filter_map(|clipped| match clipped.shape {
                egui::Shape::Rect(rect) => Some(rect),
                _ => None,
            })
            .collect()
    }

    /// A press takes the ring away, and only a key that **operates**
    /// this window brings it back (ADR-0283).
    ///
    /// Measured on 2026-11-22 before the change: *any* key at all
    /// brought it back - `F5`, a letter, `Strg+C` - on whatever the
    /// press had left the focus on. Those three are the ones held
    /// below to leave it alone.
    #[test]
    fn a_press_takes_the_ring_away_and_only_an_operating_key_brings_it_back() {
        let ctx = Context::default();
        let mut focus = Focus::default();
        let press = vec![Event::PointerButton {
            pos: pos2(20.0, 20.0),
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }];
        let step = |focus: &mut Focus, events: Vec<Event>| {
            let input = RawInput {
                events,
                ..RawInput::default()
            };
            run(&ctx, input, |ui| focus.begin(ui));
            focus.visible(true)
        };

        assert!(!step(&mut focus, Vec::new()), "nothing done yet");
        assert!(step(&mut focus, vec![key(Key::Tab, Modifiers::NONE)]));
        assert!(!step(&mut focus, press.clone()), "a press takes it away");

        // What does not operate this window leaves the ring where the
        // press left it: off.
        for idle in [
            key(Key::F5, Modifiers::NONE),
            key(Key::A, Modifiers::NONE),
            key(Key::C, Modifiers::COMMAND),
            Event::Text("a".to_owned()),
        ] {
            assert!(!step(&mut focus, vec![idle.clone()]), "{idle:?}");
        }

        // What does operate it brings the ring back, each from a press.
        for key_down in OPERATING {
            assert!(!step(&mut focus, press.clone()));
            assert!(
                step(&mut focus, vec![key(key_down, Modifiers::NONE)]),
                "{key_down:?}"
            );
        }
    }

    /// Every key this module itself walks the focus with stands in
    /// [`OPERATING`]. It can only hold what it is told about - a key
    /// taught elsewhere and not added here is the cost ADR-0283 names -
    /// but it catches the one this module is most likely to grow.
    #[test]
    fn every_key_that_moves_the_focus_counts_as_operating() {
        for walking in [
            Key::Tab,
            Key::ArrowUp,
            Key::ArrowDown,
            Key::ArrowLeft,
            Key::ArrowRight,
        ] {
            assert!(OPERATING.contains(&walking), "{walking:?}");
        }
        // And the four a chart's slider takes, which use what has the
        // focus rather than move it (`charts/chart.rs`).
        for using in [Key::Home, Key::End, Key::PageUp, Key::PageDown] {
            assert!(OPERATING.contains(&using), "{using:?}");
        }
        // A letter and a shortcut are on no list, which is the point.
        assert!(!OPERATING.contains(&Key::K));
        assert!(!OPERATING.contains(&Key::F5));
    }

    /// A dialog opened from a key keeps the ring, although the key that
    /// opened it is on no list: `Strg+K` for the command palette
    /// (ADR-0283). Opened from a press, nothing is ringed.
    #[test]
    fn what_the_window_focuses_in_a_frame_a_key_fell_is_ringed() {
        let ctx = Context::default();
        let press = vec![Event::PointerButton {
            pos: pos2(20.0, 20.0),
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }];
        let handed = |events: Vec<Event>| {
            let mut focus = Focus::default();
            let input = RawInput {
                events,
                ..RawInput::default()
            };
            run(&ctx, input, |ui| {
                focus.begin(ui);
                focus.hand(ui, Id::NULL.with("a field of a dialog"));
            });
            focus.visible(true)
        };
        assert!(
            handed(vec![key(Key::K, Modifiers::COMMAND)]),
            "a dialog opened with a shortcut shows where the keyboard went"
        );
        assert!(!handed(press), "one opened with a press does not");
    }

    /// In a contrast theme the chosen one is marked    /// In a contrast theme the chosen one is marked
    /// in `Highlight`, the system's own "this is selected", as a line and
    /// not a fill - a fill is what vanished in that mode in the first place -
    /// 2 px inside its edge; without one, nothing is drawn here and the
    /// component's own mark says it.
    #[test]
    fn the_chosen_one_is_marked_in_a_colour_the_forced_palette_keeps() {
        let field = Rect::from_min_size(pos2(10.0, 10.0), vec2(120.0, 30.0));
        for system in [look::CONTRAST_BLACK, look::CONTRAST_WHITE] {
            let palette = look::forced(system);
            let painted = rects_painted(|ui| chosen(ui.painter(), field, 4.0, &palette));
            assert_eq!(painted.len(), 1, "{painted:?}");
            let mark = &painted[0];
            assert_eq!(mark.rect, field);
            assert_eq!(mark.fill, egui::Color32::TRANSPARENT);
            assert_eq!(mark.stroke, Stroke::new(2.0, system.highlight));
            assert_eq!(mark.stroke_kind, StrokeKind::Inside);
        }
        for palette in [look::DARK, look::LIGHT] {
            assert_eq!(
                rects_painted(|ui| chosen(ui.painter(), field, 4.0, &palette)).len(),
                0
            );
        }
    }

    /// With the keyboard on the chosen one the mark and the ring are each
    /// drawn, in `Highlight`: the mark inside the edge, the ring 2 px
    /// outside it - the double line of 6 px, its middle left open.
    #[test]
    fn the_focus_ring_stays_visible_on_the_chosen_one() {
        let field = Rect::from_min_size(pos2(10.0, 10.0), vec2(120.0, 30.0));
        for system in [look::CONTRAST_BLACK, look::CONTRAST_WHITE] {
            let palette = look::forced(system);
            let painted = rects_painted(|ui| {
                chosen(ui.painter(), field, 4.0, &palette);
                Ring::around(field, 4.0).paint(ui, &palette);
            });
            assert_eq!(painted.len(), 2, "{painted:?}");
            let (mark, ring) = (&painted[0], &painted[1]);
            assert_eq!(mark.stroke_kind, StrokeKind::Inside);
            assert_eq!(ring.stroke_kind, StrokeKind::Outside);
            assert_eq!(ring.rect, field.expand(2.0));
            for line in [mark, ring] {
                assert_eq!(line.stroke, Stroke::new(2.0, system.highlight));
            }
            // From 2 px inside the edge to 4 px outside it, with the 2 px
            // between the two lines open: 6 px from inner to outer.
            let inner = mark.rect.shrink(2.0);
            let outer = ring.rect.expand(2.0);
            assert!((outer.width() - inner.width() - 2.0 * 6.0).abs() < 1e-3);
        }
    }

    /// Runs a frame with three stops, `a`, `b` and `c`, and `main` between
    /// `b` and `c`; says which has the focus afterwards.
    fn frame(ctx: &Context, focus: &mut Focus, events: Vec<Event>) -> Option<&'static str> {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0))),
            events,
            ..RawInput::default()
        };
        let mut ids = Vec::new();
        run(ctx, input, |ui| {
            focus.begin(ui);
            for (index, name) in ["a", "b", "c"].into_iter().enumerate() {
                if index == 2 {
                    focus.main(
                        Rect::from_min_size(pos2(0.0, 200.0), vec2(10.0, 10.0)),
                        None,
                    );
                }
                #[expect(clippy::cast_precision_loss, reason = "three stops")]
                let rect = Rect::from_min_size(pos2(index as f32 * 50.0, 0.0), vec2(40.0, 20.0));
                let response = ui.interact(rect, ui.scope_id().with(name), Sense::click());
                focus.stop(ui, &response, Ring::around(rect, 0.0));
                ids.push((response.id, name));
            }
            focus.end(ui, &look::DARK);
        });
        let focused = ctx.memory(egui::Memory::focused)?;
        ids.into_iter()
            .find(|(id, _)| *id == focused)
            .map(|(_, name)| name)
    }

    #[test]
    fn tab_walks_the_stops_in_order_and_comes_round() {
        let ctx = Context::default();
        let mut focus = Focus::default();
        let tab = || vec![key(Key::Tab, Modifiers::NONE)];
        let back = || vec![key(Key::Tab, Modifiers::SHIFT)];
        assert_eq!(frame(&ctx, &mut focus, Vec::new()), None);
        assert_eq!(frame(&ctx, &mut focus, tab()), Some("a"));
        assert_eq!(frame(&ctx, &mut focus, tab()), Some("b"));
        assert_eq!(frame(&ctx, &mut focus, tab()), Some("c"));
        assert_eq!(frame(&ctx, &mut focus, tab()), Some("a"));
        assert_eq!(frame(&ctx, &mut focus, back()), Some("c"));
        // The arrows and Escape are not egui's here: nothing moves, nothing
        // is dropped.
        let arrows = vec![key(Key::ArrowLeft, Modifiers::NONE)];
        assert_eq!(frame(&ctx, &mut focus, arrows), Some("c"));
        let escape = vec![key(Key::Escape, Modifiers::NONE)];
        assert_eq!(frame(&ctx, &mut focus, escape), Some("c"));
        assert_eq!(frame(&ctx, &mut focus, Vec::new()), Some("c"));
    }

    #[test]
    fn from_the_page_tab_goes_on_past_main() {
        let ctx = Context::default();
        let mut focus = Focus::default();
        let tab = || vec![key(Key::Tab, Modifiers::NONE)];
        assert_eq!(frame(&ctx, &mut focus, tab()), Some("a"));
        run(&ctx, RawInput::default(), |ui| {
            focus.land(ui, Landing::Main);
        });
        assert_eq!(frame(&ctx, &mut focus, Vec::new()), None);
        assert_eq!(focus.landed(), Some(Landing::Main));
        assert_eq!(frame(&ctx, &mut focus, tab()), Some("c"));
        run(&ctx, RawInput::default(), |ui| {
            focus.land(ui, Landing::Title);
        });
        let back = vec![key(Key::Tab, Modifiers::SHIFT)];
        assert_eq!(frame(&ctx, &mut focus, back), Some("b"));
        assert_eq!(focus.landed(), None);
    }

    /// Runs a frame with the page's stops `a` and `b` and, where `dialog`,
    /// a dialog's stops `x` and `y` over them; says which has the focus
    /// afterwards, and whether Escape was kept for the dialog.
    fn trapped(
        ctx: &Context,
        focus: &mut Focus,
        dialog: bool,
        events: Vec<Event>,
    ) -> (Option<&'static str>, bool) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0))),
            events,
            ..RawInput::default()
        };
        let mut ids = Vec::new();
        let mut escaped = false;
        run(ctx, input, |ui| {
            focus.begin(ui);
            for (index, name) in ["a", "b"].into_iter().enumerate() {
                #[expect(clippy::cast_precision_loss, reason = "two stops")]
                let rect = Rect::from_min_size(pos2(index as f32 * 50.0, 0.0), vec2(40.0, 20.0));
                let response = ui.interact(rect, ui.scope_id().with(name), Sense::click());
                focus.stop(ui, &response, Ring::around(rect, 0.0));
                ids.push((response.id, name));
            }
            if dialog {
                focus.trap(ui, ui.scope_id().with("dialog"));
                for (index, name) in ["x", "y"].into_iter().enumerate() {
                    #[expect(clippy::cast_precision_loss, reason = "two stops")]
                    let rect =
                        Rect::from_min_size(pos2(index as f32 * 50.0, 100.0), vec2(40.0, 20.0));
                    let response = ui.interact(rect, ui.scope_id().with(name), Sense::click());
                    focus.trap_stop(ui, &response, Ring::around(rect, 0.0));
                    ids.push((response.id, name));
                }
                escaped = focus.escaped();
            }
            focus.end(ui, &look::DARK);
        });
        let focused = ctx.memory(egui::Memory::focused).and_then(|focused| {
            ids.into_iter()
                .find(|(id, _)| *id == focused)
                .map(|(_, name)| name)
        });
        (focused, escaped)
    }

    /// The focus goes into the dialog as it
    /// opens, Tab stays inside, focus that lands outside is pulled back in,
    /// Escape is the dialog's, and the focus goes back to what held it once
    /// the dialog has gone.
    #[test]
    fn a_dialog_keeps_the_keyboard_and_gives_it_back() {
        let ctx = Context::default();
        let mut focus = Focus::default();
        let tab = || vec![key(Key::Tab, Modifiers::NONE)];
        let back = || vec![key(Key::Tab, Modifiers::SHIFT)];
        let escape = || vec![key(Key::Escape, Modifiers::NONE)];
        assert_eq!(trapped(&ctx, &mut focus, false, tab()).0, Some("a"));
        assert_eq!(trapped(&ctx, &mut focus, true, Vec::new()).0, Some("x"));
        assert_eq!(trapped(&ctx, &mut focus, true, tab()).0, Some("y"));
        assert_eq!(trapped(&ctx, &mut focus, true, tab()).0, Some("x"));
        assert_eq!(trapped(&ctx, &mut focus, true, back()).0, Some("y"));
        assert!(focus.covered());
        // Taken outside: pulled back in.
        ctx.memory_mut(|memory| memory.request_focus(Id::NULL.with("elsewhere")));
        assert_eq!(trapped(&ctx, &mut focus, true, Vec::new()).0, Some("x"));
        // Escape is kept for the dialog, and the focus stays.
        assert_eq!(trapped(&ctx, &mut focus, true, escape()), (Some("x"), true));
        // Gone: back where it was as the dialog opened, a frame later.
        let _ = trapped(&ctx, &mut focus, false, Vec::new());
        assert!(!focus.covered());
        assert_eq!(trapped(&ctx, &mut focus, false, Vec::new()).0, Some("a"));
    }

    /// "Is on the page's heading where the button that raised it is
    /// disabled by then": the opener drawn and no
    /// longer taking a press as the dialog goes, the keyboard lands on the
    /// page's heading, two frames on.
    #[test]
    fn the_heading_takes_the_keyboard_where_the_opener_is_disabled_by_then() {
        let ctx = Context::default();
        let mut focus = Focus::default();
        let frame = |focus: &mut Focus, dialog: bool, enabled: bool, events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0))),
                events,
                ..RawInput::default()
            };
            run(&ctx, input, |ui| {
                focus.begin(ui);
                let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(40.0, 20.0));
                let sense = if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                };
                let opener = ui.interact(rect, ui.scope_id().with("opener"), sense);
                if enabled {
                    focus.stop(ui, &opener, Ring::around(rect, 0.0));
                }
                if dialog {
                    focus.trap(ui, ui.scope_id().with("dialog"));
                    let rect = Rect::from_min_size(pos2(0.0, 100.0), vec2(40.0, 20.0));
                    let keep = ui.interact(rect, ui.scope_id().with("keep"), Sense::click());
                    focus.trap_stop(ui, &keep, Ring::around(rect, 0.0));
                }
                focus.end(ui, &look::DARK);
            });
        };
        frame(
            &mut focus,
            false,
            true,
            vec![key(Key::Tab, Modifiers::NONE)],
        );
        assert!(ctx.memory(egui::Memory::focused).is_some());
        frame(&mut focus, true, true, Vec::new());
        frame(&mut focus, true, false, Vec::new());
        for _ in 0..4 {
            frame(&mut focus, false, false, Vec::new());
        }
        assert_eq!(focus.landed(), Some(Landing::Title));
        assert_eq!(ctx.memory(egui::Memory::focused), None);
    }

    /// Runs a frame with two stops, `a` and `b` far down, inside a region;
    /// says where the control the keyboard went to was drawn, if in it.
    fn arrived(ctx: &Context, focus: &mut Focus, events: Vec<Event>) -> Option<Rect> {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0))),
            events,
            ..RawInput::default()
        };
        let mut seen = None;
        run(ctx, input, |ui| {
            focus.begin(ui);
            let region = focus.region();
            for (name, y) in [("a", 0.0), ("b", 900.0)] {
                let rect = Rect::from_min_size(pos2(0.0, y), vec2(40.0, 20.0));
                let response = ui.interact(rect, ui.scope_id().with(name), Sense::click());
                focus.stop(ui, &response, Ring::around(rect, 0.0));
            }
            seen = focus.arrived_in(ui, region);
            focus.end(ui, &look::DARK);
        });
        seen
    }

    /// A control Tab reaches is brought into sight in the frame after, once;
    /// one the pointer pressed is not.
    #[test]
    fn the_control_the_keyboard_reaches_is_brought_into_sight_and_a_pressed_one_not() {
        let ctx = Context::default();
        let mut focus = Focus::default();
        let tab = || vec![key(Key::Tab, Modifiers::NONE)];
        assert_eq!(arrived(&ctx, &mut focus, tab()), None);
        assert_eq!(
            arrived(&ctx, &mut focus, Vec::new()).map(|at| at.min.y),
            Some(0.0)
        );
        assert_eq!(arrived(&ctx, &mut focus, tab()), None);
        assert_eq!(
            arrived(&ctx, &mut focus, Vec::new()).map(|at| at.min.y),
            Some(900.0)
        );
        // Once only.
        assert_eq!(arrived(&ctx, &mut focus, Vec::new()), None);
        // A press on `a`: the focus moves, nothing is brought into sight.
        let at = pos2(10.0, 10.0);
        let press = vec![
            Event::PointerMoved(at),
            Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ];
        assert_eq!(arrived(&ctx, &mut focus, press), None);
        assert_eq!(arrived(&ctx, &mut focus, Vec::new()), None);
    }

    /// Runs a frame with the page's stop `a` and the dialogs named in
    /// `dialogs`, each with one stop of its own name, the last over the
    /// others; says which has the focus afterwards.
    fn under_dialogs(
        ctx: &Context,
        focus: &mut Focus,
        dialogs: &[&'static str],
    ) -> Option<&'static str> {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0))),
            ..RawInput::default()
        };
        let mut ids = Vec::new();
        run(ctx, input, |ui| {
            focus.begin(ui);
            let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(40.0, 20.0));
            let response = ui.interact(rect, ui.scope_id().with("a"), Sense::click());
            focus.stop(ui, &response, Ring::around(rect, 0.0));
            ids.push((response.id, "a"));
            for name in dialogs {
                focus.trap(ui, ui.scope_id().with(("dialog", *name)));
                let rect = Rect::from_min_size(pos2(0.0, 100.0), vec2(40.0, 20.0));
                let response = ui.interact(rect, ui.scope_id().with(*name), Sense::click());
                focus.trap_stop(ui, &response, Ring::around(rect, 0.0));
                ids.push((response.id, *name));
            }
            focus.end(ui, &look::DARK);
        });
        ctx.memory(egui::Memory::focused).and_then(|focused| {
            ids.into_iter()
                .find(|(id, _)| *id == focused)
                .map(|(_, name)| name)
        })
    }

    /// "Puts the focus on the page's heading where it
    /// fell to nothing": a dialog that opened with nothing holding the
    /// keyboard, and nothing to hand it back to, leaves it on the page's
    /// heading.
    #[test]
    fn a_dialog_that_found_nothing_with_the_keyboard_leaves_it_on_the_heading() {
        let ctx = Context::default();
        let mut focus = Focus::default();
        assert_eq!(under_dialogs(&ctx, &mut focus, &[]), None);
        assert_eq!(under_dialogs(&ctx, &mut focus, &["x"]), Some("x"));
        assert_eq!(under_dialogs(&ctx, &mut focus, &[]), None);
        for _ in 0..3 {
            let _ = under_dialogs(&ctx, &mut focus, &[]);
        }
        assert_eq!(focus.landed(), Some(Landing::Title));
        assert_eq!(ctx.memory(egui::Memory::focused), None);
    }

    /// "Does nothing while something else modal
    /// stands": a dialog opened over another at a moment nothing held the
    /// keyboard goes, and the page's heading behind the one that stands
    /// does not take the keyboard - neither as the dialog goes nor once
    /// nothing has claimed it since.
    #[test]
    fn a_dialog_going_from_over_another_lands_nothing_on_the_page() {
        let ctx = Context::default();
        let mut focus = Focus::default();
        assert_eq!(under_dialogs(&ctx, &mut focus, &["x"]), Some("x"));
        // The keyboard let go inside the first dialog.
        ctx.memory_mut(|memory| memory.surrender_focus(memory.focused().unwrap_or(Id::NULL)));
        assert_eq!(under_dialogs(&ctx, &mut focus, &["x"]), None);
        assert_eq!(under_dialogs(&ctx, &mut focus, &["x", "y"]), Some("y"));
        for _ in 0..4 {
            let _ = under_dialogs(&ctx, &mut focus, &["x"]);
            assert_eq!(focus.landed(), None);
        }
        assert!(focus.covered());
    }

    /// The control the dialog names takes the keyboard as it opens, not its
    /// first stop.
    #[test]
    fn a_dialog_lands_where_it_says() {
        let ctx = Context::default();
        let mut focus = Focus::default();
        let input = || RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0))),
            ..RawInput::default()
        };
        let mut second = None;
        run(&ctx, input(), |ui| {
            focus.begin(ui);
            focus.trap(ui, ui.scope_id().with("dialog"));
            for name in ["x", "y"] {
                let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(40.0, 20.0));
                let response = ui.interact(rect, ui.scope_id().with(name), Sense::click());
                focus.trap_stop(ui, &response, Ring::around(rect, 0.0));
                if name == "y" {
                    focus.trap_land(response.id);
                    second = Some(response.id);
                }
            }
            focus.end(ui, &look::DARK);
        });
        assert_eq!(ctx.memory(egui::Memory::focused), second);
    }
}

/// The keyboard on the window against the made-up
/// service (`testing.rs`): pressed in the order somebody presses them,
/// where the keyboard is read as a screen reader is told it.
#[cfg(test)]
#[cfg(feature = "mock")]
mod in_the_window {
    use egui::accesskit::Role;
    use egui::{Key, ViewportCommand};
    use egui_kittest::kittest::Queryable;

    use crate::mock::address::Address;
    use crate::testing::{Opening, Window};

    /// Where the keyboard is: the role and the name of what has it.
    fn at(window: &Window) -> Option<(Role, String)> {
        window.focused().map(|widget| (widget.role, widget.name))
    }

    /// "Marks every way this window says a thing
    /// is chosen": in a contrast theme the side bar's entry of the page on
    /// screen, the theme the header's switch has on, and the profile whose
    /// tab is open are each marked in `Highlight` - and the entries, themes
    /// and tabs that are not chosen are not.
    #[test]
    fn every_way_this_window_says_a_thing_is_chosen_is_marked_in_a_contrast_theme() {
        use egui::accesskit::Toggled;

        for system in [crate::look::CONTRAST_BLACK, crate::look::CONTRAST_WHITE] {
            let marked = |window: &Window, widget: &crate::testing::Widget| {
                window.colours_in(widget.rect).contains(&system.highlight)
            };
            let window = Opening::default().forced(system).open();
            let links = window.find_all(Role::Link);
            let (current, others): (Vec<_>, Vec<_>) = links
                .iter()
                .filter(|link| link.rect.min.x < 240.0)
                .partition(|link| link.name.starts_with("Übersicht"));
            assert_eq!(current.len(), 1, "{links:?}");
            assert!(marked(&window, current[0]), "the side bar's current entry");
            assert!(
                others.iter().all(|link| !marked(&window, link)),
                "{others:?}"
            );

            // The header's three, not the span of the overview's charts
            // further down.
            let themes: Vec<_> = window
                .find_all(Role::RadioButton)
                .into_iter()
                .filter(|theme| theme.rect.max.y < 60.0)
                .collect();
            assert_eq!(themes.len(), 3, "{themes:?}");
            let (on, off): (Vec<_>, Vec<_>) = themes
                .iter()
                .partition(|theme| theme.toggled == Some(Toggled::True));
            assert_eq!(on.len(), 1, "{themes:?}");
            assert!(marked(&window, on[0]), "the theme switched on");
            assert!(off.iter().all(|theme| !marked(&window, theme)), "{off:?}");

            let mut curves = Opening::default()
                .forced(system)
                .page("rules/profiles-and-curves")
                .open();
            curves.answer_from_mock();
            curves.run(2);
            // The profiles' tabs, each a button named by its profile, in
            // their group; the menu beside each and "new" left out.
            let speech = crate::words::Speech::default();
            let strip = curves.find(Role::Group, speech.profile_tabs()).rect;
            let menu = speech.profile_menu("");
            let tabs: Vec<_> = curves
                .find_all(Role::Button)
                .into_iter()
                .filter(|tab| strip.contains_rect(tab.rect))
                .filter(|tab| {
                    !tab.name.starts_with(menu.trim_end_matches(['„', '“', ' ']))
                        && tab.name != speech.new_profile()
                })
                .collect();
            assert!(tabs.len() > 1, "{tabs:?}");
            let open: Vec<_> = tabs.iter().filter(|tab| marked(&curves, tab)).collect();
            assert_eq!(open.len(), 1, "the open profile's tab alone: {tabs:?}");
        }
    }

    /// "Marks every way this window says a thing is chosen", the ways
    /// beyond the frame's three above: the radio a row of choices has
    /// checked (the processor page's form of its groups), the chosen row of
    /// a list (the curve on the workbench, the custom sensor open) and the
    /// setup's step under way are each marked in
    /// `Highlight`, and the radio not checked and a step to come are not.
    /// The log's picked line is marked by the same call
    /// (`components/log_lines.rs`), not opened here.
    fn every_chosen_radio_row_and_step_is_marked(system: crate::look::System) {
        use egui::accesskit::Toggled;

        let marked =
            |window: &Window, rect: egui::Rect| window.colours_in(rect).contains(&system.highlight);

        let mut processor = Opening::default()
            .forced(system)
            .page("hardware/cpu")
            .open();
        processor.answer_from_mock();
        let radios: Vec<_> = processor
            .find_all(Role::RadioButton)
            .into_iter()
            .filter(|radio| radio.name == "Zeilen" || radio.name == "Säulen")
            .collect();
        assert_eq!(radios.len(), 2, "{radios:?}");
        for radio in &radios {
            assert_eq!(
                marked(&processor, radio.rect),
                radio.toggled == Some(Toggled::True),
                "{radio:?}"
            );
        }

        // The curve on the workbench, and then the custom sensor.
        let mut curves = Opening::default()
            .forced(system)
            .page("rules/profiles-and-curves")
            .size(1240.0, 1600.0)
            .open();
        curves.answer_from_mock();
        curves.press(Role::Button, "CPU");
        curves.answer_from_mock();
        let current = |window: &Window| -> Vec<crate::testing::Widget> {
            window
                .widgets()
                .into_iter()
                .filter(|widget| widget.current && widget.role == Role::Button)
                .collect()
        };
        let rows = current(&curves);
        assert!(
            rows.iter().any(|row| row.name.starts_with("CPU")),
            "{rows:?}"
        );
        assert!(rows.iter().all(|row| marked(&curves, row.rect)), "{rows:?}");
        let sensor = curves
            .find_all(Role::Button)
            .into_iter()
            .find(|each| each.name.contains("CPU gemittelt"))
            .map_or(egui::Rect::NOTHING, |sensor| sensor.rect);
        assert!(sensor.is_positive(), "the custom sensor's line");
        curves.press_at(sensor.center());
        curves.answer_from_mock();
        let rows = current(&curves);
        assert!(
            rows.iter().any(|row| row.name.contains("CPU gemittelt")),
            "{rows:?}"
        );
        assert!(rows.iter().all(|row| marked(&curves, row.rect)), "{rows:?}");

        // The setup's step under way, by the words beside its bullet.
        let mut setup = Opening::default()
            .forced(system)
            .size(1240.0, 1200.0)
            .open();
        setup.press(Role::Button, "Suchen oder Befehl …");
        setup.type_text("Einrichtung");
        setup.key(Key::Enter);
        setup.answer_from_mock();
        let steps = crate::words::Speech::default().setup_steps();
        let painted = setup.painted();
        let step = |word: &str| {
            let rect = painted
                .iter()
                .find(|(text, _)| text == word)
                .map_or(egui::Rect::NOTHING, |(_, rect)| *rect);
            assert!(rect.is_positive(), "the step {word:?}: {painted:?}");
            rect
        };
        assert!(
            marked(&setup, step(steps[0]).expand(2.0)),
            "the step under way"
        );
        assert!(!marked(&setup, step(steps[2])), "a step to come");
    }

    #[test]
    fn every_chosen_radio_row_and_step_is_marked_in_high_contrast_black() {
        every_chosen_radio_row_and_step_is_marked(crate::look::CONTRAST_BLACK);
    }

    #[test]
    fn every_chosen_radio_row_and_step_is_marked_in_high_contrast_white() {
        every_chosen_radio_row_and_step_is_marked(crate::look::CONTRAST_WHITE);
    }

    /// "the skip link is the first stop and takes the keyboard to the
    /// content": in sight once it has the keyboard, and Enter puts it on
    /// `main`.
    #[test]
    fn the_skip_link_is_the_first_stop_and_takes_the_keyboard_to_the_content() {
        let mut window = Window::open(Address::PLAIN);
        window.key(Key::Tab);
        let skip = window.find(Role::Link, "Zum Inhalt");
        assert!(skip.focused, "{:?}", at(&window));
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, window.size());
        assert!(screen.contains_rect(skip.rect), "{skip:?}");
        window.key(Key::Enter);
        assert_eq!(at(&window), Some((Role::Main, String::new())));
    }

    /// To a screen reader the skip link is what the window begins with: read
    /// first, in no landmark, and out of sight where it does not have the
    /// keyboard - not in `main`, where its place out of the window once put
    /// it.
    #[test]
    fn the_skip_link_is_read_first_and_stands_in_no_landmark() {
        let window = Window::open(Address::PLAIN);
        let spoken = window.spoken();
        assert_eq!(
            spoken.first(),
            Some(&(0, Role::Link, "Zum Inhalt".to_owned())),
            "{spoken:#?}"
        );
        assert!(
            !window
                .under(Role::Main, "")
                .iter()
                .any(|node| node.role == Role::Link && node.name == "Zum Inhalt")
        );
    }

    /// "after a change of page the focus is on its heading and the title
    /// names it": Enter on the side bar's "Sensoren" lands the keyboard on
    /// the page's heading of the first level, and Windows is given the
    /// page's name as the window's title.
    #[test]
    fn after_a_change_of_page_the_focus_is_on_its_heading_and_the_title_names_it() {
        let mut window = Window::open(Address::PLAIN);
        let _ = window.take_commands();
        window.get_by_role_and_label(Role::Link, "Sensoren").focus();
        window.step();
        assert_eq!(at(&window), Some((Role::Link, "Sensoren".to_owned())));
        window.key(Key::Enter);
        let heading = window.find(Role::Heading, "Sensoren");
        assert!(heading.focused, "{:?}", at(&window));
        assert_eq!(heading.level, Some(1));
        let titles: Vec<String> = window
            .take_commands()
            .into_iter()
            .filter_map(|command| match command {
                ViewportCommand::Title(title) => Some(title),
                _ => None,
            })
            .collect();
        assert_eq!(
            titles.last().map(String::as_str),
            Some("Sensoren – HardwareCockpit")
        );
    }

    /// "Ctrl+K opens the command palette and Escape closes it": from the
    /// sensors page's search field, the palette's dialog stands with the
    /// keyboard in its field, and Escape closes it and gives the keyboard
    /// back to the search field. Each field is named: the searchbox "Name,
    /// Kennung oder Gerät suchen" (`SENSORS_SEARCH`), the palette's by
    /// `PALETTE_SEARCH`.
    #[test]
    fn ctrl_k_opens_the_palette_and_escape_gives_the_keyboard_back() {
        let mut window = Opening::default().page("sensors").open();
        let fields = window.find_all(Role::SearchInput);
        assert_eq!(fields.len(), 1, "{fields:#?}");
        assert_eq!(fields[0].name, window.state.speech.sensors_search());
        // Under a filter as well, where the text read before the field is
        // the count of what it found.
        let filtered = Opening::default().page("sensors?q=fan").open();
        let named: Vec<String> = filtered
            .find_all(Role::SearchInput)
            .into_iter()
            .map(|field| field.name)
            .collect();
        assert_eq!(named, [filtered.state.speech.sensors_search()]);
        window.press_at(fields[0].rect.center());
        let before = at(&window);
        assert_eq!(
            before.as_ref().map(|(role, _)| *role),
            Some(Role::SearchInput)
        );
        assert!(window.try_find(Role::Dialog, "Befehlspalette").is_none());
        window.ctrl(Key::K);
        assert!(window.try_find(Role::Dialog, "Befehlspalette").is_some());
        assert_eq!(
            at(&window).map(|(role, _)| role),
            Some(Role::EditableComboBox)
        );
        window.key(Key::Escape);
        assert!(window.try_find(Role::Dialog, "Befehlspalette").is_none());
        assert_eq!(at(&window), before);
    }

    /// "arrow keys move a curve point, and one Ctrl+Z takes the whole run
    /// back": on the curve "CPU", the third of five points from 62 °C and
    /// 38 % to 64 °C and 41 % in five presses, the keyboard staying on it,
    /// and one step of undo for all five.
    #[test]
    fn arrow_keys_move_a_curve_point_and_one_ctrl_z_takes_the_run_back() {
        let mut window = Opening::default()
            .page("rules/profiles-and-curves")
            .size(1240.0, 1200.0)
            .open();
        window.answer_from_mock();
        // Its card pressed: the button is named by the curve's name alone and
        // described by its fans (`curve_cards.rs`).
        window.press(Role::Button, "CPU");
        let point = "Stützpunkt 3 von 5";
        let undo = |window: &Window| window.find(Role::Button, "Rückgängig").disabled;
        assert_eq!(
            window.find(Role::Slider, point).value.as_deref(),
            Some("62 °C, 38 Prozent")
        );
        assert!(undo(&window));
        window.get_by_role_and_label(Role::Slider, point).focus();
        window.step();
        for key in [
            Key::ArrowUp,
            Key::ArrowUp,
            Key::ArrowUp,
            Key::ArrowRight,
            Key::ArrowRight,
        ] {
            window.key(key);
        }
        let moved = window.find(Role::Slider, point);
        assert_eq!(moved.value.as_deref(), Some("64 °C, 41 Prozent"));
        assert!(moved.focused);
        assert!(!undo(&window));
        window.ctrl(Key::Z);
        let back = window.find(Role::Slider, point);
        assert_eq!(back.value.as_deref(), Some("62 °C, 38 Prozent"));
        assert!(undo(&window));
        assert!(back.focused);
    }
}
