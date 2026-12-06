// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a screen reader is told of the window: the roles, names, states,
//! descriptions, live regions and the text itself, told through AccessKit,
//! which egui-winit hands to UI Automation on Windows (ADR-0218,
//! "Accessibility").
//!
//! egui makes a node of every control that can take the focus, without a
//! name or a role, and nothing of what is painted; the window draws nearly
//! everything with a painter, so this module adds the rest, in three parts:
//!
//! - **Every line of text painted** is a node of its own (`Role::Label`,
//!   [`text`], called by `Text::paint_on_baseline`). Text drawn where something already
//!   says it - a button named by its words, a heading, a region that names
//!   itself with its sentences - or where it is hidden on purpose
//!   ([`hidden`]) is hidden again at the frame's end, so that
//!   nothing is read twice.
//! - **A control is told what it is** by [`Told`]: its role, its name, its
//!   states (expanded, selected, checked, current, switched off, pressed),
//!   its description and its value, on the node egui made for it
//!   ([`Told::on`]) or on one of its own ([`Told::at`]) - a heading, a group,
//!   a landmark, a region.
//! - **Where things stand**: the nodes are put into the group, landmark,
//!   region or dialog they are drawn in at the frame's end ([`finish`]), in
//!   the order they were made, which is the reading order - egui would leave the
//!   texts beside the controls and every control under the `Ui` it was made
//!   in. What is scrolled out of sight stays in what it is drawn in,
//!   whatever is in sight: each
//!   box that scrolls is noted while it draws ([`view`]), and a node out of
//!   sight is put where it would stand in it, into the innermost container
//!   by what holds what rather than by size.
//!
//! A live region is a node with `live` set whose name changes: AccessKit
//! raises UI Automation's `LiveRegionChanged` for a node that is added with
//! a name or whose name changes while it is live (`node_added` and
//! `node_updated` in accesskit_windows' `adapter.rs`). [`region`] is a status
//! or an alert with its words, [`live`] one said by the texts drawn in it,
//! keyed by them, and [`announce`] the window's one announcer. A field
//! nothing names is labelled by the text before it ([`label_fields`]).
//!
//! Nothing here draws: a frame looks the same with a screen reader and
//! without. Where no screen reader asked for the tree, egui keeps no nodes,
//! and each function here ends at its first question.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::collections::{HashMap, HashSet};

use egui::accesskit::{self, AriaCurrent, HasPopup, Live, Role, SortDirection, Toggled};
use egui::{Context, Id, LayerId, Painter, Rect, Response, Ui};

/// Where the frame keeps what it told this pass.
fn ledger_id() -> Id {
    Id::NULL.with("hwcockpit access ledger")
}

/// What was told this pass, for [`finish`] to put in place.
#[derive(Debug, Clone, Default)]
struct Ledger {
    /// Whether a screen reader asked for the tree: egui keeps nodes only then.
    on: bool,
    /// The order the next node is made in, from one: the document's order.
    next: u64,
    /// The nodes to be put in place, in the order they were made.
    spots: Vec<Spot>,
    /// Where text is said by something else, or by nothing: on a layer, a
    /// box, and the box it is seen through.
    covers: Vec<(LayerId, Rect, Rect)>,
    /// What other nodes go into.
    containers: Vec<Container>,
    /// The words of each line of text, for a live box that says them.
    words: Vec<(Id, String)>,
    /// The lines broken inside a word ([`text`]'s `run_on`).
    run_on: HashSet<Id>,
    /// The live boxes, said by the texts drawn in them.
    live: Vec<LiveBox>,
    /// The nodes the screen reader's focus is put on where egui's focus is
    /// on no control, the first of them that was made (the page's heading,
    /// `main`).
    focus_to: Vec<Id>,
    /// The boxes that scroll what they hold, in the order they were opened
    /// ([`view`]).
    views: Vec<View>,
    /// The boxes open while the pass draws, innermost last: what is drawn
    /// now is drawn in the last of them on its layer.
    open_views: Vec<usize>,
}

/// A box that scrolls what it holds - `main`, the side bar's entries, a
/// dialog's body, the strip's lines -: what is drawn in it moves with it,
/// in sight or not, and stays in what it is drawn in whether it is
/// scrolled out of sight or not.
#[derive(Debug, Clone, Copy)]
struct View {
    layer: LayerId,
    /// The box, where it stands in what holds it.
    rect: Rect,
    /// The box it is drawn in, where it is drawn in one.
    parent: Option<usize>,
}

/// The innermost box open on `layer` while the pass draws.
fn current_view(ledger: &Ledger, layer: LayerId) -> Option<usize> {
    ledger.open_views.iter().rev().copied().find(|at| {
        ledger
            .views
            .get(*at)
            .is_some_and(|view| view.layer == layer)
    })
}

/// A box that scrolls, open while this lives ([`view`]).
#[derive(Debug)]
#[must_use = "a box is open only while it is held"]
pub(crate) struct Viewed {
    ctx: Context,
    at: Option<usize>,
}

impl Drop for Viewed {
    fn drop(&mut self) {
        if let Some(at) = self.at {
            with_ledger(&self.ctx, |ledger| {
                ledger.open_views.retain(|open| *open != at);
            });
        }
    }
}

/// Opens a box at `rect` on `ui`'s layer that scrolls what is drawn in it
/// while the guard lives: each node made meanwhile is noted as drawn in it,
/// so that one scrolled out of sight is put where it would stand in the box
/// rather than where the box is seen - into the card, the list's item or
/// the landmark it is drawn in.
pub(crate) fn view(ui: &Ui, rect: Rect) -> Viewed {
    let ctx = ui.ctx().clone();
    let at = on(&ctx).then(|| {
        with_ledger(&ctx, |ledger| {
            let parent = current_view(ledger, ui.layer_id());
            ledger.views.push(View {
                layer: ui.layer_id(),
                rect,
                parent,
            });
            let at = ledger.views.len() - 1;
            ledger.open_views.push(at);
            at
        })
    });
    Viewed { ctx, at }
}

/// A live region whose words are the texts drawn in it ([`live`]).
#[derive(Debug, Clone, Copy)]
struct LiveBox {
    layer: LayerId,
    rect: Rect,
    clip: Rect,
    tone: Tone,
    order: u64,
    view: Option<usize>,
}

/// A node made this pass, where it stands, and the node egui put it under.
#[derive(Debug, Clone, Copy)]
struct Spot {
    id: Id,
    layer: LayerId,
    rect: Rect,
    order: u64,
    /// The `Ui` it was made in; the tree's root where it is a node of its
    /// own.
    parent: Option<Id>,
    /// The box it is seen through - a box that scrolls, `main` -: what is
    /// scrolled out of sight is still in it.
    clip: Rect,
    /// A line of text, hidden where something covers it.
    text: bool,
    /// A field without a name of its own, labelled by the text before it
    /// ([`label_fields`]).
    wants_label: bool,
    /// The box that scrolls it, where one does ([`view`]).
    view: Option<usize>,
}

impl Spot {
    /// What is seen of it, where any of it is.
    fn seen(&self) -> Option<Rect> {
        Some(self.rect.intersect(self.clip)).filter(Rect::is_positive)
    }

    /// Where it stands for a container drawn in the box `within` (none: in
    /// no box that scrolls): the middle of what is seen of it; out of sight,
    /// the middle of where it would stand in that box - its own where it is
    /// drawn in the same box, else the middle of the box it scrolls in, as
    /// that box stands in `within`. Nothing where it is not drawn in that
    /// box at all: a container in a box that scrolls holds nothing drawn
    /// outside it - a card holds nothing of the header behind which it is
    /// scrolled, the strip nothing of the page scrolled under it.
    fn place_in(&self, within: Option<usize>, views: &[View]) -> Option<egui::Pos2> {
        let mut at = self.rect.center();
        let mut view = self.view;
        let mut moved = false;
        while view != within {
            let box_ = views.get(view?)?;
            at = box_.rect.center();
            view = box_.parent;
            moved = true;
        }
        Some(match self.seen() {
            Some(seen) => seen.center(),
            None if moved => at,
            None => self.rect.center(),
        })
    }
}

/// A node others are put into: a landmark, a group, a region, a dialog.
#[derive(Debug, Clone, Copy)]
struct Container {
    id: Id,
    layer: LayerId,
    /// Where it stands; a whole layer where it is the layer's own node.
    rect: Option<Rect>,
    order: u64,
    /// A control named by its words: it holds the texts drawn in it and
    /// none of the controls - a row's button beside its menu's.
    texts_only: bool,
    /// The box that scrolls it, where one does ([`view`]).
    view: Option<usize>,
}

impl Container {
    fn holds(&self, spot: &Spot, views: &[View]) -> bool {
        if self.layer != spot.layer || (self.texts_only && !spot.text) {
            return false;
        }
        let Some(rect) = self.rect else {
            return true;
        };
        let Some(at) = spot.place_in(self.view, views) else {
            return false;
        };
        // A control named by its words takes every text it reaches into: its
        // words' line box and the control's are drawn apart by a pixel or
        // two here and there. Not one that only meets its edge - the rest
        // of a line that goes on after a hint's words (the memory's modules,
        // whose tip hangs off the count alone).
        if self.texts_only && (spot.seen().is_some() || spot.view == self.view) {
            rect.intersect(spot.rect).is_positive()
        } else {
            rect.contains(at)
        }
    }

    fn area(&self) -> f32 {
        self.rect.map_or(f32::INFINITY, |rect| rect.area())
    }
}

fn with_ledger<R>(ctx: &Context, write: impl FnOnce(&mut Ledger) -> R) -> R {
    ctx.data_mut(|data| write(data.get_temp_mut_or_default::<Ledger>(ledger_id())))
}

/// Whether a screen reader asked for the tree this pass: where none did,
/// what only a screen reader is told need not be worked out at all.
pub(crate) fn on(ctx: &Context) -> bool {
    with_ledger(ctx, |ledger| ledger.on)
}

/// Before anything of the pass is drawn: what the last one told is gone.
pub(crate) fn begin(ctx: &Context) {
    let on = ctx
        .accesskit_node_builder(egui::accesskit_root_id(), |_| ())
        .is_some();
    with_ledger(ctx, |ledger| {
        // From one: nought is kept for what is read first
        // ([`Told::read_first`]).
        *ledger = Ledger {
            on,
            next: 1,
            ..Ledger::default()
        };
    });
}

/// The language the window speaks, on the tree's root: a screen reader
/// reads the words in its voice.
pub(crate) fn language(ctx: &Context, tag: &str) {
    if on(ctx) {
        ctx.accesskit_node_builder(egui::accesskit_root_id(), |root| {
            root.set_language(tag);
        });
    }
}

/// The nodes a screen reader's focus goes to while egui's is on no control,
/// the first of them that was made - the page's heading or `main`.
pub(crate) fn focus_to(ctx: &Context, ids: &[Id]) {
    with_ledger(ctx, |ledger| ids.clone_into(&mut ledger.focus_to));
}

/// After the pass: the screen reader's focus on the node [`focus_to`] named,
/// where egui's is on no control. Called on the pass's output, before it is
/// handed to egui-winit.
pub(crate) fn steer(ctx: &Context, output: &mut egui::PlatformOutput) {
    let targets = with_ledger(ctx, |ledger| ledger.focus_to.clone());
    let Some(update) = output.accesskit_update.as_mut() else {
        return;
    };
    let root = egui::accesskit_root_id().accesskit_id();
    if update.focus != root {
        return;
    }
    if let Some(target) = targets
        .iter()
        .map(Id::accesskit_id)
        .find(|target| update.nodes.iter().any(|(id, _)| id == target))
    {
        update.focus = target;
    }
}

/// The bounds of a rectangle, in points as egui's other nodes give theirs
/// (the root scales them to pixels).
fn bounds(rect: Rect) -> accesskit::Rect {
    accesskit::Rect {
        x0: rect.min.x.into(),
        y0: rect.min.y.into(),
        x1: rect.max.x.into(),
        y1: rect.max.y.into(),
    }
}

/// A line of text painted at `rect`: a node of its own. `run_on` where the line was broken
/// inside a word, which goes on in the next line.
pub(crate) fn text(painter: &Painter, rect: Rect, words: &str, run_on: bool) {
    let ctx = painter.ctx();
    if words.trim().is_empty() || !on(ctx) {
        return;
    }
    let layer = painter.layer_id();
    // Where it stands, to the half pixel: the same line drawn again in the
    // next frame is the same node, its words changed or not. The box it is
    // seen through belongs to it: a line of the page scrolled under the
    // strip stands where a line of the strip does.
    let clip = painter.clip_rect();
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a place in the window, in half pixels"
    )]
    let id = Id::NULL.with((
        "hwcockpit text",
        layer,
        (rect.min.x * 2.0).round() as i32,
        (rect.min.y * 2.0).round() as i32,
        (clip.min.x.round() as i32, clip.min.y.round() as i32),
    ));
    let made = ctx.accesskit_node_builder(id, |node| {
        node.set_role(Role::Label);
        node.set_value(words);
        node.set_bounds(bounds(rect));
    });
    if made.is_some() {
        with_ledger(ctx, |ledger| {
            let order = ledger.next;
            ledger.next += 1;
            ledger.words.push((id, words.to_owned()));
            if run_on {
                ledger.run_on.insert(id);
            }
            let view = current_view(ledger, layer);
            ledger.spots.push(Spot {
                id,
                layer,
                rect,
                order,
                parent: None,
                clip: painter.clip_rect(),
                text: true,
                wants_label: false,
                view,
            });
        });
    }
}

/// Nothing painted in `rect` on `ui`'s layer is read out: a glyph beside
/// its words, a chart's drawing that has its words elsewhere.
pub(crate) fn hidden(ui: &Ui, rect: Rect) {
    if on(ui.ctx()) {
        with_ledger(ui.ctx(), |ledger| {
            ledger.covers.push((ui.layer_id(), rect, ui.clip_rect()));
        });
    }
}

/// The same for what is painted in `rect` with `painter`, on its layer and
/// seen through its clip: for a drawing handed a painter and no `Ui`.
pub(crate) fn hidden_on(painter: &Painter, rect: Rect) {
    if on(painter.ctx()) {
        with_ledger(painter.ctx(), |ledger| {
            ledger
                .covers
                .push((painter.layer_id(), rect, painter.clip_rect()));
        });
    }
}

/// What a field is described by, and whether it is refused: `said` read with it
/// in order, the field marked invalid where `invalid` - the refusals then read
/// with the field rather than only once, as the alert they arrived as. A field
/// nothing is said about is left as it was, valid until it is said not to be.
/// Applied to the node egui made for the field drawn under `id` this pass, and
/// to nothing where there is none.
pub(crate) fn pointed(ui: &Ui, id: Id, invalid: bool, said: &[String]) {
    let said = said
        .iter()
        .map(|each| each.trim())
        .filter(|each| !each.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    // Only a field egui made a node for this pass: a node made here would
    // stand in the tree without a parent.
    if (said.is_empty() && !invalid) || !ui.ctx().has_accesskit_node(id) {
        return;
    }
    ui.ctx().accesskit_node_builder(id, |node| {
        if invalid {
            node.set_invalid(accesskit::Invalid::True);
        }
        if !said.is_empty() {
            node.set_description(said.as_str());
        }
    });
}

/// Names the node egui made for a control drawn under `id` this pass by the
/// label of its row: a list of the settings, which would
/// otherwise be labelled by the text read just before it - the last line of
/// its row's hint ([`label_fields`]). Nothing where egui made no node.
pub(crate) fn named(ui: &Ui, id: Id, name: &str) {
    if !ui.ctx().has_accesskit_node(id) {
        return;
    }
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_label(name));
}

/// A node egui made that says nothing - the ground of a dialog or a sheet
/// that takes the presses beside it, the window's edge, a field's spin
/// buttons, the label a press on ticks its box - taken out of what is read,
/// and offering nothing to be done with it: egui gives every widget that
/// senses a press the actions of one, and a hidden node a screen reader
/// could still put its focus on is a fault a checker finds. The window's own keys never reach
/// it: Tab walks `Focus`'s stops alone.
pub(crate) fn ground(response: &Response) {
    response.ctx.accesskit_node_builder(response.id, |node| {
        node.set_hidden();
        node.remove_action(accesskit::Action::Focus);
        node.remove_action(accesskit::Action::Click);
    });
}

/// An item of a list (`ListItem`) over `rect` on `ui`'s layer: what is
/// drawn in it - its texts and its controls - is read inside it, and it
/// inside its list, so that a screen reader counts the list's items.
pub(crate) fn item(ui: &Ui, id: Id, rect: Rect) {
    Told::new(Role::ListItem)
        .container()
        .keeps_texts()
        .at(ui, id, rect);
}

/// A part of a table over `rect` on `ui`'s layer - the table itself, a row,
/// a cell, a row's head (`Table`, `Row`, `Cell`, `RowHeader`, or the roles
/// of a grid): what is drawn in it is read inside it, and it inside the
/// part it stands in, so that a screen reader can walk the table by its
/// rows and columns.
pub(crate) fn part(ui: &Ui, id: Id, role: Role, rect: Rect) {
    Told::new(role).container().keeps_texts().at(ui, id, rect);
}

/// How a live region speaks: as a status, which waits for the screen
/// reader to finish, or as an alert, which interrupts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Status,
    Alert,
}

/// A live region over `rect`: `said` is what it says, and what a screen
/// reader reads out when it appears with words and whenever they change.
/// The text painted inside it is not read a second time; the controls
/// drawn inside it are its children.
pub(crate) fn region(ui: &Ui, id: Id, rect: Rect, tone: Tone, said: &str) {
    let (role, live) = match tone {
        Tone::Status => (Role::Status, Live::Polite),
        Tone::Alert => (Role::Alert, Live::Assertive),
    };
    Told::new(role)
        .named(said)
        .live(live)
        .container()
        .at(ui, id, rect);
}

/// A live region over `rect` on `ui`'s layer whose words are the texts
/// drawn in it this pass: an alert or a status on a banner, a
/// sentence, a box of the bench. Keyed by what it says, as the announcer's
/// sentences are: a box that appears with words, or whose words change, is
/// a node added with a name, which a screen reader reads out; one that
/// stands with the same words is the same node, read once; an empty one is
/// no node. Its texts are not read a second time.
pub(crate) fn live(ui: &Ui, rect: Rect, tone: Tone) {
    if !on(ui.ctx()) {
        return;
    }
    with_ledger(ui.ctx(), |ledger| {
        let order = ledger.next;
        ledger.next += 1;
        let view = current_view(ledger, ui.layer_id());
        ledger.live.push(LiveBox {
            layer: ui.layer_id(),
            rect,
            clip: ui.clip_rect(),
            tone,
            order,
            view,
        });
    });
}

/// The lines of a live box as the sentence they were broken from: a space
/// between two lines, none after a line broken inside a word - the text as
/// it was written, not its laid-out lines.
fn joined<'a>(lines: impl Iterator<Item = (Id, &'a str)>, run_on: &HashSet<Id>) -> String {
    let mut said = String::new();
    let mut glued = true;
    for (id, line) in lines {
        if !glued {
            said.push(' ');
        }
        said.push_str(line);
        glued = run_on.contains(&id);
    }
    said
}

/// The live boxes made nodes, named by the texts in them: their texts
/// covered, the nodes noted to be put in place.
fn live_boxes(ctx: &Context, ledger: &mut Ledger) {
    let words: HashMap<Id, &String> = ledger.words.iter().map(|(id, said)| (*id, said)).collect();
    for live in std::mem::take(&mut ledger.live) {
        let lines = ledger
            .spots
            .iter()
            .filter(|spot| {
                spot.text
                    && spot.layer == live.layer
                    && live.rect.contains(spot.rect.center())
                    && live.clip.intersect(spot.clip).is_positive()
            })
            .filter_map(|spot| words.get(&spot.id).map(|said| (spot.id, said.trim())));
        let said = joined(lines, &ledger.run_on);
        if said.trim().is_empty() {
            continue;
        }
        let (role, politeness) = match live.tone {
            Tone::Status => (Role::Status, Live::Polite),
            Tone::Alert => (Role::Alert, Live::Assertive),
        };
        let id = Id::NULL.with((
            "hwcockpit live",
            live.layer,
            live.tone == Tone::Alert,
            &said,
        ));
        let made = ctx.accesskit_node_builder(id, |node| {
            node.set_role(role);
            node.set_label(said.as_str());
            node.set_live(politeness);
            node.set_bounds(bounds(live.rect));
        });
        if made.is_some() {
            ledger.covers.push((live.layer, live.rect, live.clip));
            ledger.spots.push(Spot {
                id,
                layer: live.layer,
                rect: live.rect,
                order: live.order,
                parent: None,
                clip: live.clip,
                text: false,
                wants_label: false,
                view: live.view,
            });
        }
    }
}

/// The window's one status region: one node per sentence, keyed by the
/// sentence, so that a sentence that appears is read out, one that stands is
/// not read again however often it is drawn, and one that comes back after it
/// went is news again. Seen nowhere, as the region is visually hidden; the
/// bands say it on screen.
pub(crate) fn announce(ui: &Ui, sentences: &[String]) {
    if !on(ui.ctx()) {
        return;
    }
    let at = Rect::from_min_size(ui.ctx().content_rect().min, egui::vec2(1.0, 1.0));
    for sentence in sentences {
        Told::new(Role::Status)
            .named(sentence)
            .live(Live::Polite)
            .stays()
            .at(ui, announced_id(sentence), at);
    }
}

/// The node of a sentence of [`announce`].
fn announced_id(sentence: &str) -> Id {
    Id::NULL.with(("hwcockpit announced", sentence))
}

/// What a node is told: its role, its name and its states.
#[derive(Debug, Clone)]
#[must_use = "a node is told only by `on`, `at` or `layer`"]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the states of a node, each an attribute of its own"
)]
pub(crate) struct Told {
    role: Role,
    name: Option<String>,
    description: Option<String>,
    value: Option<String>,
    numeric: Option<(f64, f64, f64)>,
    disabled: bool,
    expanded: Option<bool>,
    selected: Option<bool>,
    toggled: Option<bool>,
    current: Option<AriaCurrent>,
    popup: Option<HasPopup>,
    shortcut: Option<String>,
    kind: Option<String>,
    url: Option<String>,
    level: Option<usize>,
    sort: Option<SortDirection>,
    live: Option<Live>,
    modal: bool,
    /// Its words are not the texts drawn inside it, which are read as well.
    keeps_texts: bool,
    /// Others drawn inside it are put under it.
    container: bool,
    /// Stays where egui put it.
    stays: bool,
    /// Holds the texts drawn in it and none of the controls.
    texts_only: bool,
    /// Where it covers and holds, where that is more than its own box.
    reach: Option<Rect>,
    /// Where it stands for what holds it and what it covers, where its own
    /// box reaches further.
    stand: Option<Rect>,
    /// Its place among the lines it shares a group with, and how many
    /// those are.
    in_set: Option<(usize, usize)>,
    /// How many columns a cell spans.
    span: Option<usize>,
    /// Read before everything else in what holds it, whenever it is drawn.
    first: bool,
    /// The box it is seen through, where that is not its `Ui`'s.
    within: Option<Rect>,
    /// The node it changes.
    controls: Option<Id>,
    /// Which way it runs: a scroll bar's.
    orientation: Option<accesskit::Orientation>,
}

impl Told {
    pub(crate) fn new(role: Role) -> Self {
        Self {
            role,
            name: None,
            description: None,
            value: None,
            numeric: None,
            disabled: false,
            expanded: None,
            selected: None,
            toggled: None,
            current: None,
            popup: None,
            shortcut: None,
            kind: None,
            url: None,
            level: None,
            sort: None,
            live: None,
            modal: false,
            keeps_texts: false,
            container: false,
            stays: false,
            texts_only: false,
            reach: None,
            stand: None,
            in_set: None,
            span: None,
            first: false,
            within: None,
            controls: None,
            orientation: None,
        }
    }

    /// A button named by its words or its name.
    pub(crate) fn button(name: &str) -> Self {
        Self::new(Role::Button).named(name)
    }

    /// A control named by the words drawn inside it, whatever they are: they
    /// are put under it, and a button, a link, a check box or a menu entry
    /// takes its name from the texts under it (accesskit's
    /// `labelled_by`).
    pub(crate) fn of_content(role: Role) -> Self {
        let mut said = Self::new(role).container().keeps_texts();
        said.texts_only = true;
        said
    }

    /// A link, named by its words.
    pub(crate) fn link(name: &str) -> Self {
        Self::new(Role::Link).named(name)
    }

    /// A heading of a level, 1 to 4, named by its words.
    pub(crate) fn heading(name: &str, level: usize) -> Self {
        Self::new(Role::Heading).named(name).level(level)
    }

    /// A group with a name that holds what
    /// is drawn inside it.
    pub(crate) fn group(role: Role, name: &str) -> Self {
        Self::new(role).named(name).container().keeps_texts()
    }

    /// Its name: its words, or the words of what names it.
    pub(crate) fn named(mut self, name: &str) -> Self {
        self.name = Some(name.to_owned());
        self
    }

    /// Its description.
    pub(crate) fn described(mut self, description: &str) -> Self {
        if !description.is_empty() {
            self.description = Some(description.to_owned());
        }
        self
    }

    /// Its value in words: a field's, a choice's, a slider's.
    pub(crate) fn value(mut self, value: &str) -> Self {
        self.value = Some(value.to_owned());
        self
    }

    /// Its value as a number between two ends.
    pub(crate) fn numeric(mut self, value: f64, min: f64, max: f64) -> Self {
        self.numeric = Some((value, min, max));
        self
    }

    /// Switched off, or refusing a press.
    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Whether what it discloses is open.
    pub(crate) fn expanded(mut self, open: bool) -> Self {
        self.expanded = Some(open);
        self
    }

    /// Selected: a tab, an option.
    pub(crate) fn selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    /// Checked or pressed, a switch's state.
    pub(crate) fn checked(mut self, on: bool) -> Self {
        self.toggled = Some(on);
        self
    }

    /// The current one of its kind where `current`.
    pub(crate) fn current(mut self, current: bool) -> Self {
        if current {
            self.current = Some(AriaCurrent::True);
        }
        self
    }

    /// The current page where `current`.
    pub(crate) fn current_page(mut self, current: bool) -> Self {
        if current {
            self.current = Some(AriaCurrent::Page);
        }
        self
    }

    /// What kind of popup it opens.
    pub(crate) fn popup(mut self, popup: HasPopup) -> Self {
        self.popup = Some(popup);
        self
    }

    /// What it covers and holds is drawn over `rect` and not only over its
    /// own: a check box and the label beside it that a press on it ticks.
    pub(crate) fn reaching(mut self, rect: Rect) -> Self {
        self.reach = Some(rect);
        self
    }

    /// The node told under `id` this pass is what it
    /// changes - only one that is drawn, as AccessKit's relations name
    /// nodes of the tree.
    pub(crate) fn controls(mut self, id: Id) -> Self {
        self.controls = Some(id);
        self
    }

    /// Stands at `rect` for what holds it and what it covers, its own box
    /// reaching further: a row's button stretched across the row
    /// that is its name's cell's, the row's header.
    pub(crate) fn standing(mut self, rect: Rect) -> Self {
        self.stand = Some(rect);
        self
    }

    /// A line's place among those it
    /// shares a group with, from one, and how many they are.
    pub(crate) fn in_set(mut self, position: usize, size: usize) -> Self {
        self.in_set = Some((position, size));
        self
    }

    /// Read before everything else in what holds it, though drawn last: the
    /// skip link, the document's first element, drawn over the header.
    pub(crate) fn read_first(mut self) -> Self {
        self.first = true;
        self
    }

    /// `colspan`: a cell across that many columns.
    pub(crate) fn spans(mut self, columns: usize) -> Self {
        self.span = Some(columns);
        self
    }

    /// Seen through `view`, a box that scrolls drawn with a clipped painter
    /// on a `Ui` that is not clipped to it: a row of the log's list.
    pub(crate) fn within(mut self, view: Rect) -> Self {
        self.within = Some(view);
        self
    }

    /// Which way it runs: a scroll bar down or across.
    pub(crate) fn oriented(mut self, orientation: accesskit::Orientation) -> Self {
        self.orientation = Some(orientation);
        self
    }

    /// Its level: a heading's, a row's in a tree.
    pub(crate) fn level(mut self, level: usize) -> Self {
        self.level = Some(level);
        self
    }

    /// How it sorts: ascending or descending, nothing where it sorts nothing.
    pub(crate) fn sorted(mut self, ascending: Option<bool>) -> Self {
        self.sort = ascending.map(|ascending| {
            if ascending {
                SortDirection::Ascending
            } else {
                SortDirection::Descending
            }
        });
        self
    }

    /// The keys that work it.
    pub(crate) fn shortcut(mut self, keys: &str) -> Self {
        self.shortcut = Some(keys.to_owned());
        self
    }

    /// What it is called in place of its role's name.
    pub(crate) fn kind(mut self, kind: &str) -> Self {
        self.kind = Some(kind.to_owned());
        self
    }

    /// Where a link leads: UI Automation is given a link's address as its
    /// value.
    pub(crate) fn url(mut self, url: &str) -> Self {
        self.url = Some(url.to_owned());
        self
    }

    /// A live region's politeness.
    pub(crate) fn live(mut self, live: Live) -> Self {
        self.live = Some(live);
        self
    }

    /// Modal.
    pub(crate) fn modal(mut self) -> Self {
        self.modal = true;
        self
    }

    /// The texts drawn inside it are read as well as its name: a group
    /// named round what it holds.
    pub(crate) fn keeps_texts(mut self) -> Self {
        self.keeps_texts = true;
        self
    }

    /// What is drawn inside it is put under it.
    pub(crate) fn container(mut self) -> Self {
        self.container = true;
        self
    }

    /// Stays where egui put it, under the tree's root: a landmark, which
    /// holds what is drawn in it and goes into nothing.
    pub(crate) fn stays(mut self) -> Self {
        self.stays = true;
        self
    }

    fn tell(&self, node: &mut accesskit::Node, rect: Rect) {
        node.set_role(self.role);
        node.set_bounds(bounds(rect));
        // An empty name would say "nothing" over a name the node has from
        // its content; a live region without words is quiet.
        match self.name.as_deref() {
            Some(name) if !name.is_empty() => node.set_label(name),
            _ => node.clear_label(),
        }
        if let Some(description) = &self.description {
            node.set_description(description.as_str());
        }
        if let Some(value) = &self.value {
            node.set_value(value.as_str());
        }
        if let Some((value, min, max)) = self.numeric {
            node.set_numeric_value(value);
            node.set_min_numeric_value(min);
            node.set_max_numeric_value(max);
        }
        if self.disabled {
            node.set_disabled();
        }
        if let Some(open) = self.expanded {
            node.set_expanded(open);
        }
        if let Some(controlled) = self.controls {
            node.set_controls(vec![controlled.accesskit_id()]);
        }
        if let Some(selected) = self.selected {
            node.set_selected(selected);
        }
        if let Some(on) = self.toggled {
            node.set_toggled(if on { Toggled::True } else { Toggled::False });
        }
        if let Some(current) = self.current {
            node.set_aria_current(current);
        }
        if let Some(popup) = self.popup {
            node.set_has_popup(popup);
        }
        if let Some(keys) = &self.shortcut {
            node.set_keyboard_shortcut(keys.as_str());
        }
        if let Some(kind) = &self.kind {
            node.set_role_description(kind.as_str());
        }
        if let Some(url) = &self.url {
            node.set_url(url.as_str());
        }
        if let Some((position, size)) = self.in_set {
            node.set_position_in_set(position);
            node.set_size_of_set(size);
        }
        if let Some(columns) = self.span {
            node.set_column_span(columns);
        }
        if let Some(level) = self.level {
            node.set_level(level);
        }
        if let Some(sort) = self.sort {
            node.set_sort_direction(sort);
        }
        if let Some(live) = self.live {
            node.set_live(live);
        }
        if self.modal {
            node.set_modal();
        }
        if let Some(orientation) = self.orientation {
            node.set_orientation(orientation);
        }
    }

    /// Tells the node egui made for a control `ui` made, where it is drawn.
    pub(crate) fn on(self, ui: &Ui, response: &Response) {
        let disabled = self.disabled || !response.enabled();
        let said = Self { disabled, ..self };
        let made = ui.ctx().accesskit_node_builder(response.id, |node| {
            said.tell(node, response.rect);
        });
        if made.is_some() {
            said.note(
                ui.ctx(),
                (response.id, response.layer_id),
                response.rect,
                said.within.unwrap_or_else(|| ui.clip_rect()),
                Some(ui.unique_id()),
            );
        }
    }

    /// Tells a node of its own, `id`, that stands at `rect` on `ui`'s layer
    /// and takes no input: a heading, a group, a landmark, a region.
    pub(crate) fn at(self, ui: &Ui, id: Id, rect: Rect) {
        let made = ui
            .ctx()
            .accesskit_node_builder(id, |node| self.tell(node, rect));
        if made.is_some() {
            let clip = self.within.unwrap_or_else(|| ui.clip_rect());
            self.note(ui.ctx(), (id, ui.layer_id()), rect, clip, None);
        }
    }

    /// Tells the node of a layer of its own - a dialog, a menu, a sheet -
    /// whose texts and controls go under it.
    pub(crate) fn layer(self, sheet: &Ui) {
        let rect = sheet.max_rect();
        let made = sheet
            .ctx()
            .accesskit_node_builder(sheet.unique_id(), |node| self.tell(node, rect));
        if made.is_some() {
            with_ledger(sheet.ctx(), |ledger| {
                let order = ledger.next;
                ledger.next += 1;
                ledger.containers.push(Container {
                    id: sheet.unique_id(),
                    layer: sheet.layer_id(),
                    rect: None,
                    order,
                    texts_only: false,
                    view: None,
                });
            });
        }
    }

    fn note(
        &self,
        ctx: &Context,
        (id, layer): (Id, LayerId),
        rect: Rect,
        clip: Rect,
        parent: Option<Id>,
    ) {
        let rect = self.stand.unwrap_or(rect);
        let rect = self.reach.map_or(rect, |reach| reach.union(rect));
        with_ledger(ctx, |ledger| {
            let order = if self.first { 0 } else { ledger.next };
            ledger.next += 1;
            let view = current_view(ledger, layer);
            if !self.keeps_texts {
                ledger.covers.push((layer, rect, clip));
            }
            if self.container {
                ledger.containers.push(Container {
                    id,
                    layer,
                    rect: Some(rect),
                    order,
                    texts_only: self.texts_only,
                    view,
                });
            }
            if !self.stays {
                ledger.spots.push(Spot {
                    id,
                    layer,
                    rect,
                    order,
                    parent,
                    clip,
                    text: false,
                    wants_label: self.name.is_none()
                        && matches!(
                            self.role,
                            Role::ComboBox
                                | Role::RadioGroup
                                | Role::SpinButton
                                | Role::Slider
                                | Role::TextInput
                                | Role::SearchInput
                        ),
                    view,
                });
            }
        });
    }
}

/// Names the node of a layer's own (a dialog's) once its words are known -
/// its heading drawn after it was opened.
pub(crate) fn name_layer(sheet: &Ui, name: &str) {
    sheet
        .ctx()
        .accesskit_node_builder(sheet.unique_id(), |node| node.set_label(name));
}

/// Describes the node of a layer's own (a dialog's description).
pub(crate) fn describe_layer(sheet: &Ui, description: &str) {
    if description.is_empty() {
        return;
    }
    sheet
        .ctx()
        .accesskit_node_builder(sheet.unique_id(), |node| {
            node.set_description(description);
        });
}

/// How far above a field its label may stand: a label on the line over it.
const LABEL_ABOVE: f32 = 40.0;

/// A field without a name of its own is labelled by the text read just
/// before it that stands beside it or over it: the label is drawn first, in the document's
/// order, on the field's line or the one above.
fn label_fields(ctx: &Context, spots: &[Spot], covered: &dyn Fn(&Spot) -> bool) {
    for field in spots.iter().filter(|spot| spot.wants_label) {
        let label = spots
            .iter()
            .filter(|text| {
                text.text
                    && text.order < field.order
                    && text.layer == field.layer
                    && text.rect.max.y >= field.rect.min.y - LABEL_ABOVE
                    && text.rect.min.y <= field.rect.max.y
                    && text.rect.min.x <= field.rect.max.x
                    && !covered(text)
            })
            .max_by_key(|text| text.order);
        if let Some(label) = label {
            ctx.accesskit_node_builder(field.id, |node| {
                if node.label().is_none() && node.labelled_by().is_empty() {
                    node.push_labelled_by(label.id.accesskit_id());
                }
            });
        }
    }
}

/// A field egui made - a text field, a number field - noted so that it is
/// labelled by the text before it where nothing names it
/// ([`label_fields`]), and put in place with the rest.
pub(crate) fn field(ui: &Ui, response: &Response) {
    if !on(ui.ctx()) {
        return;
    }
    with_ledger(ui.ctx(), |ledger| {
        let order = ledger.next;
        ledger.next += 1;
        let view = current_view(ledger, response.layer_id);
        ledger.spots.push(Spot {
            id: response.id,
            layer: response.layer_id,
            rect: response.rect,
            order,
            parent: Some(ui.unique_id()),
            clip: ui.clip_rect(),
            text: false,
            wants_label: true,
            view,
        });
    });
}

/// How tall a band of [`Near`] is, in points.
const BAND: f32 = 64.0;

/// The containers by the bands of the window's height they reach into, so
/// that a node is held against those that may hold it and not against
/// every one: a table of a hundred rows and their cells is some eight
/// hundred containers, each asked of every node of the pass otherwise.
struct Near {
    bands: HashMap<i32, Vec<usize>>,
    /// The layers' own containers, which hold whatever is on their layer.
    everywhere: Vec<usize>,
}

impl Near {
    fn band(y: f32) -> i32 {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a place in the window, in bands of a few dozen points"
        )]
        let band = (y / BAND).floor().clamp(-1.0e6, 1.0e6) as i32;
        band
    }

    fn of(containers: &[Container]) -> Self {
        let mut near = Self {
            bands: HashMap::new(),
            everywhere: Vec::new(),
        };
        for (at, container) in containers.iter().enumerate() {
            match container.rect {
                Some(rect) if rect.is_finite() => {
                    for band in Self::band(rect.min.y)..=Self::band(rect.max.y) {
                        near.bands.entry(band).or_default().push(at);
                    }
                }
                _ => near.everywhere.push(at),
            }
        }
        near
    }

    /// The containers that may hold `spot`: those reaching into a band of
    /// any place it may stand at ([`Spot::place_in`]), or, for a text, of
    /// any part of it (a control named by its words takes the texts it
    /// touches). In the order they were noted, each once.
    fn around(&self, spot: &Spot, views: &[View]) -> Vec<usize> {
        let mut ys = vec![spot.rect.center().y];
        if let Some(seen) = spot.seen() {
            ys.push(seen.center().y);
        }
        let mut view = spot.view;
        while let Some(box_) = view.and_then(|at| views.get(at)) {
            ys.push(box_.rect.center().y);
            view = box_.parent;
        }
        let mut bands: Vec<i32> = ys.into_iter().map(Self::band).collect();
        if spot.text && spot.rect.is_finite() {
            bands.extend(Self::band(spot.rect.min.y)..=Self::band(spot.rect.max.y));
        }
        bands.sort_unstable();
        bands.dedup();
        let mut found: Vec<usize> = self.everywhere.clone();
        for band in bands {
            if let Some(held) = self.bands.get(&band) {
                found.extend(held);
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }
}

/// Of the containers `candidates` that hold a node, the innermost: the one
/// furthest down what holds what (`depths`), the smaller of two as far
/// down, the later made of two as large.
fn innermost(
    candidates: impl Iterator<Item = usize>,
    containers: &[Container],
    depths: &[usize],
) -> Option<usize> {
    candidates.max_by(|a, b| {
        depths[*a]
            .cmp(&depths[*b])
            .then(containers[*b].area().total_cmp(&containers[*a].area()))
            .then(containers[*a].order.cmp(&containers[*b].order))
    })
}

/// How far down what holds what a container stands: one below the deepest
/// of those that may hold it (`holders`), none where nothing does or where
/// it is on its way already.
fn reach(
    at: usize,
    holders: &[Vec<usize>],
    memo: &mut [Option<usize>],
    busy: &mut [bool],
) -> usize {
    if let Some(depth) = memo[at] {
        return depth;
    }
    if busy[at] {
        return 0;
    }
    busy[at] = true;
    let depth = holders[at]
        .iter()
        .map(|holder| reach(*holder, holders, memo, busy) + 1)
        .max()
        .unwrap_or(0);
    busy[at] = false;
    memo[at] = Some(depth);
    depth
}

/// What each container is put into, where it is put into one, whatever is
/// in sight: a
/// card taller than the window is in `main` still, and a card scrolled out
/// of sight a region round what is drawn in it. A container goes into the
/// innermost of those that hold it and that it does not hold; of two that
/// hold each other the larger is the outer, of two as large the one made
/// first.
fn nesting(
    spots: &[Spot],
    containers: &[Container],
    views: &[View],
    near: &Near,
) -> Vec<Option<usize>> {
    let mut spot_of: HashMap<Id, &Spot> = HashMap::new();
    for spot in spots {
        spot_of.entry(spot.id).or_insert(spot);
    }
    let outer = |inner: usize, outer: usize| {
        let (a, b) = (&containers[inner], &containers[outer]);
        let Some(spot) = spot_of.get(&a.id) else {
            return false;
        };
        if a.id == b.id || !b.holds(spot, views) {
            return false;
        }
        spot_of.get(&b.id).is_none_or(|back| {
            !a.holds(back, views)
                || b.area() > a.area()
                || (b.area().total_cmp(&a.area()).is_eq() && b.order < a.order)
        })
    };
    let count = containers.len();
    let holders: Vec<Vec<usize>> = (0..count)
        .map(|inner| {
            spot_of
                .get(&containers[inner].id)
                .map_or_else(Vec::new, |spot| {
                    near.around(spot, views)
                        .into_iter()
                        .filter(|at| outer(inner, *at))
                        .collect()
                })
        })
        .collect();
    let mut memo = vec![None; count];
    let mut busy = vec![false; count];
    let reached: Vec<usize> = (0..count)
        .map(|at| reach(at, &holders, &mut memo, &mut busy))
        .collect();
    let mut parents: Vec<Option<usize>> = (0..count)
        .map(|at| innermost(holders[at].iter().copied(), containers, &reached))
        .collect();
    // No container in what it holds, however the boxes lie: a ring is cut
    // where it closes.
    for start in 0..count {
        let mut chain = HashSet::from([start]);
        let mut at = start;
        while let Some(parent) = parents[at] {
            if !chain.insert(parent) {
                parents[at] = None;
                break;
            }
            at = parent;
        }
    }
    parents
}

/// How far down what holds what each container stands, its parents given.
fn depths(parents: &[Option<usize>]) -> Vec<usize> {
    (0..parents.len())
        .map(|start| {
            let mut depth = 0;
            let mut at = start;
            while let Some(parent) = parents[at] {
                depth += 1;
                at = parent;
            }
            depth
        })
        .collect()
}

/// After the pass: the texts said by something else hidden, and every node
/// put into the innermost container it is drawn in, in the order it was
/// made.
#[expect(
    clippy::too_many_lines,
    reason = "taken from where egui put them and put in place in one, so that no node is lost"
)]
pub(crate) fn finish(ctx: &Context) {
    let mut ledger = with_ledger(ctx, |ledger| Ledger {
        spots: std::mem::take(&mut ledger.spots),
        covers: std::mem::take(&mut ledger.covers),
        containers: std::mem::take(&mut ledger.containers),
        words: std::mem::take(&mut ledger.words),
        run_on: std::mem::take(&mut ledger.run_on),
        live: std::mem::take(&mut ledger.live),
        views: std::mem::take(&mut ledger.views),
        ..ledger.clone()
    });
    if !ledger.on {
        return;
    }
    live_boxes(ctx, &mut ledger);
    let root = egui::accesskit_root_id();
    // The covers by the bands they reach into, as the containers ([`Near`]).
    let mut cover_bands: HashMap<i32, Vec<usize>> = HashMap::new();
    let mut cover_anywhere = Vec::new();
    for (at, (_, cover, _)) in ledger.covers.iter().enumerate() {
        if cover.is_finite() {
            for band in Near::band(cover.min.y)..=Near::band(cover.max.y) {
                cover_bands.entry(band).or_default().push(at);
            }
        } else {
            cover_anywhere.push(at);
        }
    }
    let covered = |spot: &Spot| {
        if !spot.text {
            return false;
        }
        let at = spot.seen().map_or(spot.rect.center(), |seen| seen.center());
        let near = cover_bands
            .get(&Near::band(at.y))
            .into_iter()
            .flatten()
            .chain(&cover_anywhere);
        near.map(|at| &ledger.covers[*at])
            .any(|(layer, cover, clip)| {
                *layer == spot.layer
                    && if let Some(seen) = spot.seen() {
                        // Where each is seen.
                        cover.intersect(*clip).contains(seen.center())
                    } else {
                        // Out of sight, in the same box that scrolls: a row
                        // of the strip covers nothing of the page scrolled
                        // under the strip.
                        cover.contains(spot.rect.center())
                            && clip.intersect(spot.clip).is_positive()
                    }
            })
    };
    label_fields(ctx, &ledger.spots, &covered);
    let views = ledger.views.as_slice();
    let containers = ledger.containers.as_slice();
    let near = Near::of(containers);
    let parents = nesting(&ledger.spots, containers, views, &near);
    let depths = depths(&parents);
    let index: HashMap<Id, usize> = containers
        .iter()
        .enumerate()
        .rev()
        .map(|(at, container)| (container.id, at))
        .collect();
    let mut seen = HashSet::new();
    // Where each node goes, and what it is taken from.
    let mut moving: HashMap<Id, Vec<Id>> = HashMap::new();
    let mut into: HashMap<Id, Vec<(u64, Id)>> = HashMap::new();
    for spot in &ledger.spots {
        if !seen.insert(spot.id) {
            continue;
        }
        // A control named by its words takes them first, whatever else lies
        // over them.
        let around = near.around(spot, views);
        let named_by = around
            .iter()
            .map(|at| &containers[*at])
            .filter(|container| container.texts_only && spot.text && container.holds(spot, views))
            .min_by(|a, b| a.area().total_cmp(&b.area()))
            .map(|container| container.id);
        if named_by.is_none() && covered(spot) {
            ctx.accesskit_node_builder(spot.id, accesskit::Node::set_hidden);
            continue;
        }
        // A container goes where the nesting put it; anything else into the
        // innermost container that holds it.
        let destination = match index.get(&spot.id) {
            Some(own) => parents[*own],
            None => innermost(
                around.iter().copied().filter(|at| {
                    containers[*at].id != spot.id && containers[*at].holds(spot, views)
                }),
                containers,
                &depths,
            ),
        }
        .map(|at| containers[at].id);
        // Outside every container, the tree's root: beside the texts, where
        // egui left a control under the `Ui` it was made in.
        let destination = named_by.or(destination).unwrap_or(root);
        moving
            .entry(spot.parent.unwrap_or(root))
            .or_default()
            .push(spot.id);
        into.entry(destination)
            .or_default()
            .push((spot.order, spot.id));
    }
    // Taken from where egui put them - only what is really there, so that no
    // node ends with two parents or none.
    let mut taken = HashSet::new();
    for (parent, children) in &moving {
        let wanted: HashSet<accesskit::NodeId> = children.iter().map(Id::accesskit_id).collect();
        ctx.accesskit_node_builder(*parent, |node| {
            let kept: Vec<accesskit::NodeId> = node
                .children()
                .iter()
                .copied()
                .filter(|child| {
                    if wanted.contains(child) {
                        taken.insert(*child);
                        false
                    } else {
                        true
                    }
                })
                .collect();
            node.set_children(kept);
        });
    }
    // Put into their containers, in the document's order: what egui put
    // there itself keeps its place after the node made before it.
    let orders: HashMap<accesskit::NodeId, u64> = ledger
        .spots
        .iter()
        .map(|spot| (spot.id.accesskit_id(), spot.order))
        .chain(
            ledger
                .containers
                .iter()
                .map(|container| (container.id.accesskit_id(), container.order)),
        )
        .collect();
    for (container, mut arriving) in into {
        arriving.retain(|(_, id)| taken.contains(&id.accesskit_id()));
        if arriving.is_empty() {
            continue;
        }
        ctx.accesskit_node_builder(container, |node| {
            let mut last = 0;
            let mut children: Vec<(u64, accesskit::NodeId)> = node
                .children()
                .iter()
                .map(|child| {
                    let key = orders.get(child).map_or(last * 2 + 1, |order| order * 2);
                    last = key / 2;
                    (key, *child)
                })
                .collect();
            children.extend(
                arriving
                    .iter()
                    .map(|(order, id)| (order * 2, id.accesskit_id())),
            );
            children.sort_by_key(|(key, _)| *key);
            node.set_children(children.into_iter().map(|(_, id)| id).collect::<Vec<_>>());
        });
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    use egui_kittest::kittest::{AccessKitNode, State};

    /// Runs `draw` as a pass with a screen reader asking - the second pass,
    /// as egui keeps nodes from the pass after it was asked - and gives the
    /// tree as AccessKit's consumer reads it, which is what UI Automation is
    /// given. The consumer refuses a tree with a node twice or none.
    pub(crate) fn tree_of(ctx: &Context, mut draw: impl FnMut(&mut Ui)) -> State {
        ctx.enable_accesskit();
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1240.0, 760.0),
            )),
            ..egui::RawInput::default()
        };
        let mut update = None;
        for _ in 0..2 {
            let mut output = ctx.run_ui(input(), |ui| {
                begin(ui.ctx());
                draw(ui);
                finish(ui.ctx());
            });
            output.textures_delta.clear();
            update = output.platform_output.accesskit_update;
        }
        State::new(update.expect("a tree, with a screen reader asking"))
    }

    /// Every node that is read, depth first, with its depth: what a screen
    /// reader walks, the hidden ones and egui's own containers left out.
    pub(crate) fn read(
        node: &AccessKitNode<'_>,
        depth: usize,
        into: &mut Vec<(usize, Role, String)>,
    ) {
        for child in node.children() {
            if child.is_hidden() {
                continue;
            }
            let role = child.role();
            if role == Role::GenericContainer {
                read(&child, depth, into);
                continue;
            }
            let name = child.label().or_else(|| child.value()).unwrap_or_default();
            into.push((depth, role, name));
            read(&child, depth + 1, into);
        }
    }

    pub(crate) fn spoken(state: &State) -> Vec<(usize, Role, String)> {
        let mut all = Vec::new();
        read(&state.root(), 0, &mut all);
        all
    }

    /// One node a screen reader is given: its role, its name, its box.
    #[cfg(feature = "mock")]
    pub(crate) type Read = (Role, String, Option<accesskit::Rect>);

    /// The whole window drawn once at `time` and `size` with a screen
    /// reader asking, and every node it is given that is read, depth first:
    /// for a test that finds a control by its role and name and presses it
    /// where it stands.
    #[cfg(feature = "mock")]
    pub(crate) fn window_read(
        ctx: &Context,
        model: &crate::model::Model,
        state: &mut crate::shell::State,
        time: f64,
        size: egui::Vec2,
    ) -> Vec<Read> {
        fn walk(node: &AccessKitNode<'_>, into: &mut Vec<Read>) {
            for child in node.children() {
                if child.is_hidden() {
                    continue;
                }
                let name = child.label().or_else(|| child.value()).unwrap_or_default();
                into.push((child.role(), name, child.bounding_box()));
                walk(&child, into);
            }
        }
        ctx.enable_accesskit();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
            time: Some(time),
            ..egui::RawInput::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            crate::app::content(ui, model, state, crate::shell::Window::default());
        });
        output.textures_delta.clear();
        let tree = State::new(
            output
                .platform_output
                .accesskit_update
                .unwrap_or_else(|| panic!("a tree, with a screen reader asking")),
        );
        let mut all = Vec::new();
        walk(&tree.root(), &mut all);
        all
    }

    /// The curve's limits and the custom sensor's form: a field described while
    /// nothing is against it, invalid and pointing at the refusal before the
    /// rest where something is; a field nothing was said about left alone; and
    /// two refusals said in their order.
    #[test]
    fn a_refused_field_is_invalid_and_points_at_its_refusals() {
        fn walk(node: &AccessKitNode<'_>, into: &mut Vec<(String, bool, Option<String>)>) {
            for child in node.children() {
                if child.role() == Role::SpinButton {
                    into.push((
                        child.label().unwrap_or_default(),
                        child.data().invalid().is_some(),
                        child.description(),
                    ));
                }
                walk(&child, into);
            }
        }
        let ctx = Context::default();
        let state = tree_of(&ctx, |ui| {
            for (index, (invalid, said)) in [
                (
                    false,
                    vec!["Ohne Messwert: Regelung des Boards.".to_owned()],
                ),
                (
                    true,
                    vec![
                        "Abgelehnt: zu klein.".to_owned(),
                        "Abgelehnt: zu groß.".to_owned(),
                        "Ohne Messwert: fest.".to_owned(),
                    ],
                ),
                (false, Vec::new()),
            ]
            .into_iter()
            .enumerate()
            {
                let id = Id::NULL.with(("field", index));
                #[expect(clippy::cast_precision_loss, reason = "three fields")]
                let rect = Rect::from_min_size(
                    egui::pos2(10.0, 10.0 + 40.0 * index as f32),
                    egui::vec2(80.0, 24.0),
                );
                let response = ui.interact(rect, id, egui::Sense::click());
                Told::new(Role::SpinButton)
                    .named(&format!("Feld {index}"))
                    .on(ui, &response);
                pointed(ui, id, invalid, &said);
            }
        });
        let mut fields = Vec::new();
        walk(&state.root(), &mut fields);
        assert_eq!(
            fields,
            vec![
                (
                    "Feld 0".to_owned(),
                    false,
                    Some("Ohne Messwert: Regelung des Boards.".to_owned())
                ),
                (
                    "Feld 1".to_owned(),
                    true,
                    Some(
                        "Abgelehnt: zu klein. Abgelehnt: zu groß. Ohne Messwert: fest.".to_owned()
                    )
                ),
                ("Feld 2".to_owned(), false, None),
            ]
        );
    }

    fn paint(ui: &Ui, words: &str, at: egui::Pos2) {
        text(
            ui.painter(),
            Rect::from_min_size(at, egui::vec2(60.0, 16.0)),
            words,
            false,
        );
    }

    #[test]
    fn a_painted_line_is_read_and_one_a_button_says_is_not_read_twice() {
        let ctx = Context::default();
        let state = tree_of(&ctx, |ui| {
            paint(ui, "Lüfter", egui::pos2(10.0, 10.0));
            let rect = Rect::from_min_size(egui::pos2(10.0, 40.0), egui::vec2(80.0, 24.0));
            let response = ui.interact(rect, Id::NULL.with("save"), egui::Sense::click());
            Told::button("Speichern").on(ui, &response);
            paint(ui, "Speichern", egui::pos2(14.0, 44.0));
            hidden(
                ui,
                Rect::from_min_size(egui::pos2(200.0, 0.0), egui::vec2(50.0, 50.0)),
            );
            paint(ui, "40 °C", egui::pos2(210.0, 10.0));
        });
        assert_eq!(
            spoken(&state),
            vec![
                (0, Role::Label, "Lüfter".to_owned()),
                (0, Role::Button, "Speichern".to_owned()),
            ]
        );
    }

    /// A button named by its words is named by them wherever it stands - out
    /// of sight under the box it scrolls in as well.
    #[test]
    fn a_button_is_named_by_its_words_out_of_sight_as_well() {
        let ctx = Context::default();
        let state = tree_of(&ctx, |ui| {
            let view = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 100.0));
            Told::new(Role::Main).container().keeps_texts().stays().at(
                ui,
                Id::NULL.with("main"),
                view,
            );
            let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(view));
            inside.set_clip_rect(view);
            let _viewed = super::view(&inside, view);
            let words = Rect::from_min_size(egui::pos2(10.0, 300.0), egui::vec2(60.0, 18.0));
            paint(&inside, "gesund", egui::pos2(10.0, 301.0));
            let response = inside.interact(words, Id::NULL.with("hint"), egui::Sense::click());
            Told::of_content(Role::Button).on(&inside, &response);
        });
        assert_eq!(
            spoken(&state),
            vec![
                (0, Role::Main, String::new()),
                (1, Role::Button, "gesund".to_owned()),
                (2, Role::Label, "gesund".to_owned()),
            ]
        );
    }

    /// `main` and the strip under it, as the frame draws them: what is
    /// scrolled out of `main`'s sight stays in what it is drawn in - a card
    /// in sight, a card scrolled under the strip, a line between them, a
    /// card taller than `main` - and none of it goes into the strip, over
    /// which it stands.
    #[test]
    fn what_is_scrolled_out_of_sight_stays_in_what_it_is_drawn_in() {
        let ctx = Context::default();
        let state = tree_of(&ctx, |ui| {
            let main = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 100.0));
            let strip = Rect::from_min_size(egui::pos2(0.0, 100.0), egui::vec2(400.0, 100.0));
            let landmark = |role: Role, name: &str, rect: Rect| {
                Told::new(role)
                    .named(name)
                    .container()
                    .keeps_texts()
                    .stays()
                    .at(ui, Id::NULL.with(name), rect);
            };
            landmark(Role::Main, "", main);
            landmark(Role::Region, "Protokoll", strip);
            {
                let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(main));
                inside.set_clip_rect(main);
                let _viewed = view(&inside, main);
                let card = |name: &str, rect: Rect| {
                    Told::new(Role::Region)
                        .named(name)
                        .container()
                        .keeps_texts()
                        .at(&inside, Id::NULL.with(("card", name)), rect);
                };
                card(
                    "Oben",
                    Rect::from_min_size(egui::pos2(0.0, 10.0), egui::vec2(400.0, 50.0)),
                );
                paint(&inside, "sichtbar", egui::pos2(10.0, 20.0));
                paint(&inside, "frei", egui::pos2(10.0, 120.0));
                card(
                    "Unten",
                    Rect::from_min_size(egui::pos2(0.0, 150.0), egui::vec2(400.0, 100.0)),
                );
                paint(&inside, "unten", egui::pos2(10.0, 160.0));
                let copy = inside.interact(
                    Rect::from_min_size(egui::pos2(10.0, 200.0), egui::vec2(80.0, 24.0)),
                    Id::NULL.with("copy"),
                    egui::Sense::click(),
                );
                Told::button("Pfad kopieren").on(&inside, &copy);
                card(
                    "Lang",
                    Rect::from_min_size(egui::pos2(0.0, 260.0), egui::vec2(400.0, 740.0)),
                );
                paint(&inside, "lang", egui::pos2(10.0, 300.0));
            }
            paint(ui, "Zeile", egui::pos2(10.0, 150.0));
        });
        assert_eq!(
            spoken(&state),
            vec![
                (0, Role::Main, String::new()),
                (1, Role::Region, "Oben".to_owned()),
                (2, Role::Label, "sichtbar".to_owned()),
                (1, Role::Label, "frei".to_owned()),
                (1, Role::Region, "Unten".to_owned()),
                (2, Role::Label, "unten".to_owned()),
                (2, Role::Button, "Pfad kopieren".to_owned()),
                (1, Role::Region, "Lang".to_owned()),
                (2, Role::Label, "lang".to_owned()),
                (0, Role::Region, "Protokoll".to_owned()),
                (1, Role::Label, "Zeile".to_owned()),
            ]
        );
    }

    /// A list taller than the box it scrolls in, as the side bar's at 760
    /// by 520 and the strip's lines: every item stays an item of the list,
    /// each control in its own item, scrolled out of sight or not.
    #[test]
    fn an_item_out_of_sight_stays_an_item_of_its_list() {
        let ctx = Context::default();
        let state = tree_of(&ctx, |ui| {
            let side = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 100.0));
            Told::group(Role::Navigation, "Hauptnavigation").stays().at(
                ui,
                Id::NULL.with("nav"),
                side,
            );
            let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(side));
            inside.set_clip_rect(side);
            let _viewed = view(&inside, side);
            Told::new(Role::List).named("Seiten").container().at(
                &inside,
                Id::NULL.with("list"),
                Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 300.0)),
            );
            for index in 0..10_u8 {
                let row = Rect::from_min_size(
                    egui::pos2(0.0, 30.0 * f32::from(index)),
                    egui::vec2(100.0, 30.0),
                );
                item(&inside, Id::NULL.with(("item", index)), row);
                let link = inside.interact(
                    row.shrink(4.0),
                    Id::NULL.with(("link", index)),
                    egui::Sense::click(),
                );
                Told::link(&format!("Seite {index}")).on(&inside, &link);
            }
        });
        let mut expected = vec![
            (0, Role::Navigation, "Hauptnavigation".to_owned()),
            (1, Role::List, "Seiten".to_owned()),
        ];
        for index in 0..10 {
            expected.push((2, Role::ListItem, String::new()));
            expected.push((3, Role::Link, format!("Seite {index}")));
        }
        assert_eq!(spoken(&state), expected);
    }

    #[test]
    fn what_is_drawn_inside_a_group_is_read_inside_it_in_the_order_it_was_drawn() {
        let ctx = Context::default();
        let state = tree_of(&ctx, |ui| {
            let side = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 300.0));
            Told::group(Role::Navigation, "Hauptnavigation").at(ui, Id::NULL.with("nav"), side);
            paint(ui, "Überwachung", egui::pos2(8.0, 8.0));
            let entry = ui.interact(
                Rect::from_min_size(egui::pos2(8.0, 30.0), egui::vec2(80.0, 20.0)),
                Id::NULL.with("overview"),
                egui::Sense::click(),
            );
            Told::link("Übersicht").current_page(true).on(ui, &entry);
            paint(ui, "Seite", egui::pos2(300.0, 8.0));
        });
        assert_eq!(
            spoken(&state),
            vec![
                (0, Role::Navigation, "Hauptnavigation".to_owned()),
                (1, Role::Label, "Überwachung".to_owned()),
                (1, Role::Link, "Übersicht".to_owned()),
                (0, Role::Label, "Seite".to_owned()),
            ]
        );
    }

    #[test]
    fn a_region_is_named_by_its_sentence_and_its_texts_are_not_read_again() {
        let ctx = Context::default();
        let state = tree_of(&ctx, |ui| {
            let band = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 40.0));
            region(
                ui,
                Id::NULL.with("band"),
                band,
                Tone::Alert,
                "Notfall. Alle Lüfter auf 100 %.",
            );
            paint(ui, "Notfall", egui::pos2(8.0, 8.0));
        });
        let read = spoken(&state);
        assert_eq!(
            read,
            vec![(0, Role::Alert, "Notfall. Alle Lüfter auf 100 %.".to_owned())]
        );
        let alert = state
            .root()
            .children()
            .find(|node| node.role() == Role::Alert)
            .expect("the region");
        assert_eq!(alert.live(), Live::Assertive);
    }

    /// The region changes only when a sentence
    /// comes or goes - a node per sentence, keyed by it, so that one that
    /// stands keeps its node and only the new one is added, which is what a
    /// polite region reads out.
    #[test]
    fn the_announcer_adds_a_sentence_and_keeps_the_ones_that_stand() {
        let ctx = Context::default();
        let said = |list: &[&str]| {
            list.iter()
                .map(|each| (*each).to_owned())
                .collect::<Vec<_>>()
        };
        let nodes = |state: &State| {
            state
                .root()
                .children()
                .filter(|node| node.role() == Role::Status)
                .map(|node| (node.id(), node.label().unwrap_or_default(), node.live()))
                .collect::<Vec<_>>()
        };
        let empty = tree_of(&ctx, |ui| announce(ui, &[]));
        assert_eq!(nodes(&empty), Vec::new());
        let one = tree_of(&ctx, |ui| announce(ui, &said(&["A."])));
        let two = tree_of(&ctx, |ui| announce(ui, &said(&["A.", "B."])));
        let one = nodes(&one);
        let two = nodes(&two);
        assert_eq!(one.len(), 1);
        assert_eq!(two.len(), 2);
        // "A." keeps its node; "B." is the one added.
        assert_eq!(one[0], two[0]);
        assert_eq!(two[1].1, "B.");
        assert!(two.iter().all(|(_, _, live)| *live == Live::Polite));
        // The same sentences again are the same nodes: nothing to announce.
        let again = tree_of(&ctx, |ui| announce(ui, &said(&["A.", "B."])));
        assert_eq!(nodes(&again), two);
        // Gone and back: a node of the same key, added anew.
        let gone = tree_of(&ctx, |ui| announce(ui, &said(&[])));
        assert_eq!(nodes(&gone), Vec::new());
    }

    /// The modules that say something as it happens - a status, an alert -
    /// each still calls on a live region.
    const LIVE: &[&str] = &[
        "components/driver_install.rs",
        "dialogs/calibration.rs",
        "dialogs/program.rs",
        "dialogs/proof.rs",
        "dialogs/said.rs",
        "dialogs/service_stop.rs",
        "pages/control/bands.rs",
        "pages/control/identify.rs",
        "pages/control/naming.rs",
        "pages/curve_editor/curve_findings.rs",
        "pages/curve_editor/curve_limits.rs",
        "pages/curve_editor/custom_sensor_form.rs",
        "pages/curve_editor/custom_sensors.rs",
        "pages/curve_editor/profile_new.rs",
        "pages/curve_editor/profile_tabs.rs",
        "pages/overview/board_choice.rs",
        "pages/service/band.rs",
        "pages/settings/operators.rs",
        "pages/setup_wizard.rs",
        "pages/setup_wizard/calibrate.rs",
        "shell/alarm.rs",
        "shell/bands.rs",
        "shell/connection.rs",
        "shell/messages.rs",
        "shell/toast_stack.rs",
    ];

    #[test]
    fn every_module_with_a_live_region_still_speaks() {
        let here = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
        for module in LIVE {
            let source = std::fs::read_to_string(here.join(module)).expect("the module");
            assert!(
                [
                    "access::live(",
                    "access::region(",
                    "access::announce(",
                    "notices("
                ]
                .iter()
                .any(|call| source.contains(call)),
                "{module}"
            );
        }
    }

    /// A box said by the texts drawn in it: keyed by its words, so the same
    /// words are the same node however often they are drawn, and other
    /// words another node, which a screen reader reads out.
    #[test]
    fn a_live_box_is_said_by_its_texts_and_keyed_by_them() {
        let ctx = Context::default();
        let alert = |state: &State| {
            state
                .root()
                .children()
                .find(|node| node.role() == Role::Alert)
                .map(|node| (node.id(), node.label().unwrap_or_default(), node.live()))
        };
        let banner = |words: &'static str| {
            move |ui: &mut Ui| {
                live(
                    ui,
                    Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(300.0, 40.0)),
                    Tone::Alert,
                );
                paint(ui, words, egui::pos2(10.0, 10.0));
            }
        };
        let first = alert(&tree_of(&ctx, banner("Nicht gespeichert."))).expect("a region");
        let again = alert(&tree_of(&ctx, banner("Nicht gespeichert."))).expect("a region");
        let other = alert(&tree_of(&ctx, banner("Abgelehnt."))).expect("a region");
        assert_eq!(first, again);
        assert_eq!(first.1, "Nicht gespeichert.");
        assert_eq!(first.2, Live::Assertive);
        assert_ne!(first.0, other.0);
        // No words, no region.
        assert!(alert(&tree_of(&ctx, banner(" "))).is_none());
    }

    /// A sentence broken into lines is said as the sentence: a space where
    /// a line was broken at one, none where it was broken after a hyphen
    /// inside a word - "Windows-Dienst", not "Windows- Dienst".
    #[test]
    fn a_live_box_says_its_sentence_not_its_lines_joined() {
        let ctx = Context::default();
        let state = tree_of(&ctx, |ui| {
            live(
                ui,
                Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(300.0, 200.0)),
                Tone::Alert,
            );
            let lines = crate::shell::text::wrapped(
                ui.painter(),
                "Der Windows-Dienst ist aus.",
                crate::shell::text::Face::Body,
                14.0,
                egui::Color32::WHITE,
                90.0,
                0.0,
            );
            assert!(
                lines.iter().any(|line| line.text().ends_with('-')),
                "broken after the hyphen: {:?}",
                lines
                    .iter()
                    .map(super::super::text::Text::text)
                    .collect::<Vec<_>>()
            );
            for (at, line) in lines.iter().enumerate() {
                #[expect(clippy::cast_precision_loss, reason = "a few lines")]
                let baseline = 20.0 + 20.0 * at as f32;
                line.paint_on_baseline(ui.painter(), 10.0, baseline);
            }
        });
        let said = state
            .root()
            .children()
            .find(|node| node.role() == Role::Alert)
            .and_then(|node| node.label());
        assert_eq!(said.as_deref(), Some("Der Windows-Dienst ist aus."));
    }

    #[test]
    fn the_focus_goes_to_the_named_node_where_egui_s_is_on_no_control() {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let heading = Id::NULL.with("heading");
        let mut output = egui::FullOutput::default();
        for _ in 0..2 {
            output = ctx.run_ui(egui::RawInput::default(), |ui| {
                begin(ui.ctx());
                Told::heading("Sensoren", 1).at(
                    ui,
                    heading,
                    Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 30.0)),
                );
                focus_to(ui.ctx(), &[Id::NULL.with("not made"), heading]);
                finish(ui.ctx());
            });
            output.textures_delta.clear();
        }
        steer(&ctx, &mut output.platform_output);
        let update = output.platform_output.accesskit_update.expect("a tree");
        assert_eq!(update.focus, heading.accesskit_id());
    }
}
