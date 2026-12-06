// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The page "Profile & Kurven" (ADR-0193; `docs/04-design/curve-editor.md`):
//! its frame and its core.
//!
//! Profile → curves → fans, as the person thinks of them. The profiles are
//! tabs at the top (`profile_tabs.rs`); under them the bar for open changes
//! (`changes_bar.rs`) and, while the profile shown does not run, the bar
//! that says so. Then two areas (ADR-0275): on the left the curves of that
//! profile as cards (`curve_cards.rs`) with the custom sensors' cards under
//! them in the same grid (`custom_sensors.rs`), and on the right the editor
//! of the chosen curve - its bar (`curve_head.rs`), the band of findings
//! (`curve_findings.rs`), the surface with the plot (`curve_surface.rs`,
//! `curve_plot.rs`), the points as numbers (`point_table.rs`) and under
//! them its settings, each section folding open and shut (`parameters.rs`,
//! `folds.rs`), the fans of the curve first. An empty profile has its
//! offers as cards and the outputs beside or under them in the editor's
//! place (`empty_profile.rs`). Beside the editor the cards stand in two
//! columns, taking two fifths of the page ([`areas`]); below 900 px of page
//! they stand over it, in one or two columns.
//!
//! The draft every piece works on is the store's (`crate::curves::editor`):
//! profiles and curves in one document, applied by one "Übernehmen" - or
//! Ctrl+S, where the button would take a press ([`CurveEditor::apply_now`]) -,
//! undone with Ctrl+Z and done again with Ctrl+Y. What is left here is what
//! belongs to none of the pieces: which profile is shown, turning the readings
//! into the operating point and the marks the plot draws (`workbench.rs`), and
//! the decisions that leave the window - storing, the question before it
//! (ADR-0039) and the one after it (`crate::dialogs::apply`) where the store is
//! heard, a receipt where it is not (ADR-0242, by the rule of the page
//! "Ausgänge", `store_heard` in `crate::outputs`), taking back, discarding.
//!
//! **The settings under the graph** are
//! `parameters.rs` with a module per section, placed by [`aside`], which
//! hands it what [`Workbench`] works out and does what it asks: a changed
//! curve into the draft as one step (`Curves::replace`), a decision about
//! an output as a change of that output (`Curves::allow_standing`,
//! `Curves::set_fallback`) - an output allowed to stand still where that
//! takes the right to manage and the session lacks it to the command line
//! run elevated instead, at once (`Curves::allow_standing_elevated`,
//! ADR-0263) -, the unit carried across (`curve_in`), a mix taking the
//! curve put on the workbench, the way to an output's card.
//!
//! **The fans and the custom sensors**: "Lüfter dieser Kurve" at
//! the top of the settings (`curve_fans.rs`, with `fans.rs` and
//! `assigning.rs`), its "+" and bin going into the draft as
//! `Curves::assign` and `Curves::release`; the custom sensors' cards under
//! the curves' (`custom_sensors.rs`); and the workbench of a custom sensor -
//! its bar (`sensor_head.rs`) and its two columns (`custom_sensor_form.rs`),
//! one under the other in an editor narrower than [`SENSOR_ABREAST_FROM`] -
//! where [`bench()`] draws a curve's. A curve following a custom sensor not applied yet reads
//! it as the window works it out (`computed_here` in `crate::custom`,
//! ADR-0111), said as such beside its source, at its operating point and in
//! the plot's legend.
//!
//! **The menus and the dialogues**: the tabs' menus and
//! renaming in a tab (`profile_tabs.rs`), "+" over the cards and each card's
//! menu (`curve_cards.rs`), one menu standing at a time ([`MenuOf`]);
//! "Neues Profil" (`profile_new.rs`), the copy of a curve between profiles
//! (`curve_copy.rs`) and the two questions before a profile or a curve goes
//! (`crate::dialogs::apply`), one at a time (`dialogs`); the offers of an
//! empty profile and the outputs it lists beside them (`empty_profile.rs`,
//! [`controllable_of`]); "aktivieren" in the bar over a
//! profile that does not run, with the mark that says why while it cannot be
//! pressed. Each change is a step of the draft (`Curves::add`,
//! `Curves::add_from`, `Curves::duplicate`, `Curves::copy_to`,
//! `Curves::remove`, `Curves::add_profile`, `Curves::rename_profile`,
//! `Curves::remove_profile`), stored by "Übernehmen"; putting a profile in
//! force goes to the service at once through the window's one switch
//! (`profile_switch::ask`). A curve made, copied, duplicated or renamed is put
//! on the workbench with its name field taking the keyboard
//! (`BENCH_FRAMES`).
//!
//! **What is stored elsewhere** comes into the draft by the store's merge
//! (`crate::curves::merging`, ADR-0243), followed each frame with the
//! revisions the bridge told as this window's (`Model::stored_here`). Over
//! the workbench, whatever stands on it, each curve, output, custom sensor
//! and profile changed here and elsewhere has a banner of its own with
//! "Meine behalten" and "Gespeicherte übernehmen" (`curve_findings::choice`),
//! and "Übernehmen" waits with the reason at its mark; a change from another
//! window, the command line or the file is said under them, with "Neu
//! laden", which asks first and leaves the draft one Ctrl+Z away.
//!
//! Before a configuration there is none of this: the page's place holds a
//! sentence why - no connection, or still loading - or, where the service
//! refused the read or left it unanswered, the panel that says so with
//! "Neu laden" under it, as an alert ([`unloaded`]).
//!
//! **Not built yet:** the name field scrolled into sight where it takes the
//! keyboard below the window's edge.

mod assigning;
mod card;
mod changes_bar;
mod curve_auto;
mod curve_cards;
mod curve_copy;
mod curve_fans;
pub(crate) mod curve_findings;
mod curve_flat;
mod curve_head;
mod curve_hysteresis;
mod curve_limits;
mod curve_linear;
mod curve_mix;
pub(crate) mod curve_now;
mod curve_plot;
mod curve_sensor;
mod curve_surface;
mod curve_sync;
mod curve_trigger;
mod custom_sensor_form;
mod custom_sensors;
mod empty_profile;
mod fans;
mod findings;
mod folds;
mod form;
mod parameters;
mod plotting;
mod point_table;
mod preview;
mod profile_new;
mod profile_tabs;
mod retyping;
mod sensor_head;
mod sensorpick;
pub(crate) mod workbench;

/// Which sections of a curve's settings are open, kept with the window's
/// state (`State::curve_folds`, ADR-0275).
pub(crate) use self::folds::Folds;
/// What a panel draws with: the page's own, and that of the tests of the
/// other pages' parts that are drawn the same way. One import for both
/// builds, so that the page names it alike with and without the tests.
pub(crate) use self::parameters::Ctx;
/// A panel mounted alone, for the tests of the other pages' parts that are
/// drawn the same way: what the frame's keyboard, tips and screen reader
/// need round them (`parameters::mounted`).
#[cfg(test)]
pub(crate) use self::parameters::mounted;

use hwcockpit_ipc::methods::{self, Nothing};

use egui::{Id, Key, Rect, Ui, pos2, vec2};
use hwcockpit_config::{Config, CurveDef};
use hwcockpit_ipc::{ControlInfo, Right};

use self::curve_copy::Copying;
use self::curve_head::{Asked, Head, HeadState};
use self::curve_plot::{Edit, Plot};
use self::curve_surface::{Surface, SurfaceState};
use self::point_table::{Change, Table, TableState};
use self::preview::Previews;
use self::profile_new::Making;
use self::profile_tabs::{ProfileOffer, TabsState, profile_offers_of, shown_of};
use self::workbench::{MarkContext, Reads};
use crate::components::menu::Menu;
use crate::curves::copying::{curves_in, mixes_taking};
use crate::curves::derivations::{self, standstill_said};
use crate::curves::editor::{Curves, Outcome};
use crate::curves::making::Template;
use crate::curves::math::{in_rpm, kind_of, pairs};
use crate::curves::merging::Subject;
use crate::curves::points::{added_point, moved_point, removed_point};
use crate::curves::profiles::{MAX_PROFILES, delete_refusal, name_refusal};
use crate::curves::shape::{Shaping, effective_rpm};
use crate::curves::steps::step_of;
use crate::curves::{Pair, stored};
use crate::dialogs::apply::{self, Answer as DialogAnswer, Question};
use crate::look::{self, Palette};
use crate::model::Model;
use crate::outputs::{Heard, curve_in_force, store_heard};
use crate::requests::{Answer, Reply};
use crate::shell::State;
use crate::shell::toasts::{ToastKind, Toasts};
use crate::words::Words;

/// The share of the page the cards take beside the editor (two fifths), and the
/// most a card is wide there (300 px): two cards a row at least 180 px wide, at
/// most 300 (ADR-0275).
const CARDS_SHARE: f32 = 0.4;
const CARD_MOST: f32 = 300.0;

/// The editor's width from which a custom sensor's workbench sets its two
/// columns abreast: its definition at least as wide as the column of 300 px
/// beside it.
const SENSOR_ABREAST_FROM: f32 = 2.0 * 300.0 + look::GAP;

/// Where the cards and the editor stand across the page.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Areas {
    /// The cards' left edge and width.
    cards: (f32, f32),
    /// The editor's left edge and width.
    editor: (f32, f32),
    /// Whether the editor stands beside the cards rather than under them.
    beside: bool,
}

/// From 900 px of page - the width from which the page "Ausgänge" sets its
/// lanes abreast and an empty profile its outputs beside its offers
/// (`ABREAST_FROM`) - the cards take two fifths of the page on the left, two of
/// at least 180 and at most 300 px a row, and the editor the rest beside them;
/// below it both take the whole page, the editor under the cards (ADR-0275).
/// The window opens on 977 px of page (`app.rs`, `shell.rs`): the cards 391 px,
/// the editor 574.
fn areas(left: f32, width: f32) -> Areas {
    if width >= crate::pages::control::ABREAST_FROM {
        let least = 2.0 * card::CARD_LEAST + card::CARD_GAP;
        let most = 2.0 * CARD_MOST + card::CARD_GAP;
        let cards = (width * CARDS_SHARE).clamp(least, most);
        Areas {
            cards: (left, cards),
            editor: (left + cards + look::GAP, width - cards - look::GAP),
            beside: true,
        }
    } else {
        Areas {
            cards: (left, width),
            editor: (left, width),
            beside: false,
        }
    }
}

/// What the page keeps from frame to frame.
#[derive(Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each says which question or banner stands, as the page's state did"
)]
pub(crate) struct CurveEditor {
    /// The draft and what is stored (`curves`).
    pub(crate) curves: Curves,
    /// The profile whose tab was chosen (`picked`).
    picked: Option<String>,
    /// Whether the page has put a curve on the workbench once (`opened`).
    opened: bool,
    /// The question after a stored document, while it stands (`confirming`),
    /// and its heading where it names the curve on the workbench.
    confirming: bool,
    kept: Option<String>,
    /// The question before storing, while it stands (`asking`).
    asking: bool,
    /// A take-back that did not go through (`stuck`).
    stuck: bool,
    /// What each curve is previewed against.
    previews: Previews,
    head: HeadState,
    surface: SurfaceState,
    table: TableState,
    /// Whether every output was with the BIOS in the last frame drawn, for
    /// whether a store is heard (ADR-0242).
    released: bool,
    /// The one menu that stands, of a tab, of "+" or of a row.
    pub(crate) menu: Option<(MenuOf, Menu)>,
    /// The tab whose name is being edited.
    pub(crate) tabs: TabsState,
    /// "Neues Profil", while it stands (`making`).
    pub(crate) making: Option<Making>,
    /// The dialogue that copies a curve, while it stands (`copying`).
    pub(crate) copying: Option<Copying>,
    /// The profile and the curve asked about before they go.
    pub(crate) deleting_profile: Option<ProfileOffer>,
    pub(crate) deleting_curve: Option<CurveDef>,
    /// The name field over the workbench to take the keyboard, its name
    /// selected where `.1`, once the frames a
    /// closing dialog gives the keyboard back in have passed.
    on_bench: Option<(u8, bool)>,
    /// "Neu laden" asked and not answered yet (`busy` of `reload`).
    reloading: bool,
    /// The question before "Neu laden" in the banner of a change made
    /// elsewhere puts what is stored in place of the draft, while it stands
    /// (ADR-0243).
    asking_reload: bool,
    /// Why the read "Neu laden" asked for did not go through (`trouble` of
    /// `reload`); the bridge's own first read says it otherwise
    /// (`Model::unread`).
    reload_failed: Option<crate::bridge::Failure>,
    /// What the last store sent by [`CurveEditor::apply_now`] came to, once
    /// nothing more is asked about it: whether it stands. For the close
    /// question's "Übernehmen und schließen" (`shell/closing.rs`), taken
    /// once ([`CurveEditor::take_settled`]).
    settled: Option<bool>,
}

/// Which menu stands: a tab's, by its profile, the one of "+" over the
/// list, or a row's, by its curve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MenuOf {
    Tab(String),
    Add,
    Row(String),
}

/// How many frames the name field waits before it takes the keyboard: a
/// dialog that closed gives the keyboard back to what opened it at the
/// start of the second frame after it was last drawn (`Focus::begin`), and
/// the field comes after that.
const BENCH_FRAMES: u8 = 3;

/// The gap between the parts of the bar over a profile that does not run
/// (4 px between lines, 8 px between parts).
const IDLE_GAP: f32 = look::SPACE[3];

/// How far the mark after "aktivieren" lowers the bar's line: set on the
/// line's baseline, its box of `TARGET` less its negative margin reaches
/// further above the baseline than a line of the body does - 1.11 px, as
/// measured on 2026-11-02 (the bar 39.41 high
/// with the mark, 38.30 without); its glyph stands at the line's old top.
const MARK_RAISES: f32 = 1.11;

/// What the workbench works out about the curve on it, for its settings.
pub(crate) struct Workbench<'a> {
    pub(crate) curve: CurveDef,
    /// What is in force for it (`shape`).
    pub(crate) shape: Shaping,
    /// The operating point as it is in force (`now`).
    pub(crate) now: Option<workbench::Marked>,
    /// The outputs that follow it in its profile, by identifier.
    pub(crate) follows: Vec<String>,
    /// The temperatures the service found standing still (ADR-0212), for
    /// the source's mark.
    pub(crate) frozen: &'a [String],
}

impl CurveEditor {
    /// Stores the draft as "Übernehmen" does, where its button would take a
    /// press: a draft with changes, nothing out with the service yet, the
    /// service there and the right "Bedienen", and no part changed here and
    /// elsewhere waiting for a decision (ADR-0243). The button, Ctrl+S and
    /// the close question's "Übernehmen und schließen" all store through
    /// here. Says whether the store was sent; what it came to is
    /// [`Self::take_settled`]'s.
    pub(crate) fn apply_now(
        &mut self,
        model: &Model,
        requests: &mut crate::requests::Requests,
    ) -> bool {
        let may_operate = model
            .connection
            .as_ref()
            .is_some_and(|connection| connection.rights.contains(&Right::Operate));
        if !model.connected
            || !may_operate
            || !self.curves.dirty()
            || self.curves.busy()
            || !self.curves.subjects().is_empty()
        {
            return false;
        }
        self.stuck = false;
        self.settled = None;
        self.curves.apply(false, requests)
    }

    /// What the last store came to, once nothing more is asked about it:
    /// `true` where it stands - heard nowhere yet, or kept on the question
    /// after it -, `false` where it was refused, not confirmed on the
    /// question before it, or taken back. Nothing while it is out with the
    /// service or a question about it stands. Asked once.
    pub(crate) fn take_settled(&mut self) -> Option<bool> {
        self.settled.take()
    }

    /// Takes the service's answer to one of the page's questions: a store
    /// heard now raises the question after it, one heard nowhere yet a
    /// receipt (ADR-0242); a warning the question before it, a take-back
    /// that failed its banner.
    pub(crate) fn answered(
        &mut self,
        reply: Reply,
        answer: &Answer,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        if let Reply::StandingAllowed(number) = reply {
            self.curves.standing_answered(number, answer);
            return;
        }
        if reply == Reply::CurvesReloaded {
            // Read: the bridge hands what was read to every page, and the
            // store takes it from there (`follow`).
            self.reloading = false;
            self.reload_failed = answer.as_ref().err().cloned();
            return;
        }
        let Some(outcome) = self.curves.answered(reply, answer, now) else {
            return;
        };
        match outcome {
            Outcome::Stored => self.stored(toasts, now, words),
            Outcome::Warned => self.asking = true,
            Outcome::Refused => self.settled = Some(false),
            Outcome::Reverted(through) => self.stuck = !through,
        }
    }

    /// A store that went through, by the rule the page "Ausgänge" asks by
    /// (`store_heard` in `crate::outputs`, ADR-0242). Heard now: the question
    /// whether to keep it, named after the curve on the workbench where an
    /// output of the running profile follows it. Heard nowhere yet - every
    /// output with the BIOS, or nothing it changed followed by an output of
    /// the running profile -: a receipt that says so, and what was stored in
    /// the words of the undo button (`step_said`), with no question, since
    /// there is nothing to listen to.
    fn stored(&mut self, toasts: &mut Toasts, now: f64, words: &dyn Words) {
        let (before, after) = (self.curves.before(), self.curves.saved());
        let heard = store_heard(before, after, self.released);
        if heard == Heard::Now {
            let chosen = self.curves.curve();
            self.kept = workbench::kept_of(
                chosen.map(CurveDef::name),
                chosen.is_some_and(|curve| curve_in_force(after, curve.id(), false)),
                words,
            );
            self.confirming = true;
            return;
        }
        self.settled = Some(true);
        let said = before.zip(after).map(|(before, after)| {
            let step = step_of(before, after, self.curves.chosen.as_deref());
            words.step_said(step.what.word(), step.name.as_deref())
        });
        toasts.show(
            ToastKind::Ok,
            &words.curve_not_in_force(heard == Heard::Released),
            said.as_deref(),
            now,
        );
    }
}

/// The panel for a configuration that could not be read: the sentence, and
/// under it, a gap of 8 px below, "Neu laden" - the whole an alert.
/// Says how tall it stands and whether the button was pressed.
fn unloaded(
    ui: &Ui,
    id: Id,
    column: Rect,
    said: &str,
    palette: &Palette,
    state: &mut State,
) -> (f32, bool) {
    use crate::components::bar_button::{self, BarButton};
    use crate::shell::text::{Face, line_height, wrapped};
    let painter = ui.painter();
    let line = line_height(look::size::BODY);
    let pad = look::SPACE[5];
    let lines = wrapped(
        painter,
        said,
        Face::Body,
        look::size::BODY,
        palette.ink_faint,
        column.width() - 2.0 * (pad + 1.0),
        0.0,
    );
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let words_tall = line * lines.len() as f32;
    let height = 2.0 * (pad + 1.0) + words_tall + look::SPACE[3] + bar_button::height();
    let ground = crate::components::panel::ground(ui);
    let card = Rect::from_min_size(column.min, vec2(column.width(), height));
    crate::components::panel::frame(ui, ground, card, palette);
    crate::shell::access::live(ui, card, crate::shell::access::Tone::Alert);
    let mut y = column.min.y + 1.0 + pad;
    for text in &lines {
        text.paint_in_line(painter, pos2(column.min.x + 1.0 + pad, y), line);
        y += line;
    }
    let speech = state.speech;
    let (pressed, _) = BarButton {
        word: speech.reload(),
        primary: false,
        off: false,
        behind: palette.bg_panel,
    }
    .show(
        ui,
        id.with("reload"),
        pos2(column.min.x + 1.0 + pad, y + look::SPACE[3]),
        palette,
        &mut state.focus,
    );
    (height, pressed)
}

/// Whether every output is with the BIOS, as the status says: nothing the
/// editor stores is heard until regulation is resumed (ADR-0242).
fn released_of(model: &Model) -> bool {
    model
        .status
        .as_ref()
        .and_then(|status| status.holding.as_deref())
        == Some("released")
}

impl CurveEditor {
    /// A visit of the page begins: the tab chosen is forgotten, and the page opens on a curve
    /// again where nothing stands on the workbench; the draft stays.
    pub(crate) fn visit(&mut self) {
        self.picked = None;
        self.opened = false;
    }

    /// Puts a curve of a profile on the workbench, for the way here from
    /// another page: the name of the curve an output follows on
    /// the page "Ausgänge". Its profile's tab is the one shown, as the
    /// curve's.
    pub(crate) fn show_in(&mut self, curve: &str) {
        self.curves.choose(Some(curve.to_owned()));
    }

    /// What the page's heading says where something stands on the workbench:
    /// the curve's name, the custom sensor's - its identifier where it has
    /// none; nothing where the workbench is empty, and the page is named by its
    /// own name.
    pub(crate) fn heading_of(&self) -> Option<String> {
        if let Some(curve) = self.curves.curve() {
            return Some(curve.name().to_owned());
        }
        self.curves.custom_sensor().map(|sensor| {
            if sensor.name().is_empty() {
                sensor.id()
            } else {
                sensor.name()
            }
            .to_owned()
        })
    }
}

/// The followers of a curve where its profile is the one in force, none
/// where it is not.
fn following_running(curves: &Curves, curve: &CurveDef) -> Vec<String> {
    let running = curves
        .draft()
        .and_then(|draft| draft.active_profile.as_deref());
    if running == Some(curve.profile()) {
        curves.follows(curve.id())
    } else {
        Vec::new()
    }
}

/// Whether the store's draft has a graph of that identifier, and its points.
fn graph_points(curve: Option<&CurveDef>) -> Option<Vec<Pair>> {
    match curve {
        Some(CurveDef::Graph { points, .. }) => Some(pairs(points)),
        _ => None,
    }
}

/// The same graph with other points.
fn with_points(curve: &CurveDef, next: &[Pair]) -> CurveDef {
    let mut changed = curve.clone();
    if let CurveDef::Graph { points, .. } = &mut changed {
        *points = next.iter().copied().map(stored).collect();
    }
    changed
}

/// Draws the page in its column, from its top; says how tall it came out.
pub(crate) fn show(ui: &Ui, column: Rect, model: &Model, state: &mut State) -> f32 {
    let mut editor = std::mem::take(&mut state.curve_editor);
    let height = page(ui, column, model, &mut editor, state);
    state.curve_editor = editor;
    height
}

/// The controls of the layout.
fn controls_of(model: &Model) -> &[ControlInfo] {
    model.layout.as_ref().map_or(&[], |layout| &layout.controls)
}

#[expect(
    clippy::too_many_lines,
    reason = "the page's rows and columns in the document's order"
)]
fn page(ui: &Ui, column: Rect, model: &Model, editor: &mut CurveEditor, state: &mut State) -> f32 {
    let now = state.now;
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let base = state.palette();
    let id = Id::NULL.with("curve editor");
    let stored = model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.stored.as_ref());
    editor
        .curves
        .follow(stored.map(|stored| &*stored.0), &model.stored_here, now);
    if let Some(due) = editor.curves.check(now, &mut state.requests) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(due.max(0.0)));
    }
    if !editor.curves.ready() {
        // No configuration yet, and the reason said: nobody to ask, an ask that
        // was refused, or an answer still on its way.
        if model.connection.is_some() && !model.connected {
            return crate::components::panel::sentence(
                ui,
                column,
                column.min.y,
                words.no_config_offline(),
                &base,
            );
        }
        let trouble = editor.reload_failed.as_ref().or(model.unread.as_ref());
        if let Some(trouble) = trouble.filter(|_| !editor.reloading) {
            let said = words.config_load_failed(&trouble.code.to_string());
            let (height, pressed) = unloaded(ui, id.with("unloaded"), column, &said, &base, state);
            if pressed {
                editor.reloading = true;
                state
                    .requests
                    .ask::<methods::ConfigGet>(&Nothing {}, Reply::CurvesReloaded);
            }
            return height;
        }
        return crate::components::panel::sentence(
            ui,
            column,
            column.min.y,
            words.loading(),
            &base,
        );
    }

    // Undo and redo hang on the window, not on a bar: Ctrl+Z,
    // Ctrl+Y and Ctrl+Shift+Z, left to a field that is typed into or a
    // list of choices - and only to those: a curve's point or
    // a button with the keyboard takes them. Ctrl+S stores as "Übernehmen"
    // does, where that button would take a press (`apply_now`), with the
    // same exceptions: a name typed into a field is not in the draft yet.
    if !ui.ctx().text_edit_focused()
        && !crate::components::select::has_keyboard(ui.ctx())
        && !editor.confirming
        && !editor.asking
        && !editor.asking_reload
        && !state.focus.covered()
    {
        // Ctrl, and Alt not held - AltGr is Ctrl with Alt -, whatever
        // else is; Shift turns Z forward. The system key is no
        // modifier egui reports on Windows.
        let (undo, redo, store) = ui.input(|input| {
            let ctrl = input.modifiers.command && !input.modifiers.alt;
            let z = input.key_pressed(Key::Z);
            (
                ctrl && z && !input.modifiers.shift,
                ctrl && (input.key_pressed(Key::Y) || (z && input.modifiers.shift)),
                ctrl && !input.modifiers.shift && input.key_pressed(Key::S),
            )
        });
        if undo {
            editor.curves.undo(now);
        } else if redo {
            editor.curves.redo(now);
        } else if store {
            editor.apply_now(model, &mut state.requests);
        }
    }

    // Without a connection the readings are the last that came, and nothing
    // can be applied: the page dims.
    let offline = !model.connected;
    let palette = if offline {
        Palette {
            ink: base.ink_dim,
            ..base
        }
    } else {
        base
    };
    let may_operate = model
        .connection
        .as_ref()
        .is_some_and(|connection| connection.rights.contains(&Right::Operate));

    let draft: Option<&Config> = editor.curves.draft();
    let offers = profile_offers_of(draft);
    let shown: Option<ProfileOffer> = shown_of(
        &offers,
        editor
            .curves
            .curve()
            .map(CurveDef::profile)
            .or(editor.picked.as_deref()),
    )
    .cloned();
    let running = offers.iter().find(|each| each.running).cloned();

    // The page opens on a curve: the one at work, else the first - once a
    // visit, and only where nothing stands on the workbench yet.
    if !editor.opened {
        editor.opened = true;
        if editor.curves.chosen.is_none() && editor.curves.chosen_sensor.is_none() {
            let listed = curves_in(
                editor.curves.draft(),
                shown.as_ref().map(|each| each.id.as_str()),
            );
            let opening =
                workbench::opening_curve_of(&listed, |curve| editor.curves.follows(curve));
            editor.curves.choose(opening);
        }
    }

    editor.released = released_of(model);
    let mut y = column.min.y;

    // Putting a profile in force (ADR-0193): why it cannot be done, or nothing
    // while it can - no connection, no right "Bedienen", changes open.
    let activate_locked = if offline {
        Some(words.no_service_edit())
    } else if !may_operate {
        Some(words.needs_operate_profile())
    } else if editor.curves.dirty() {
        Some(words.activate_after_apply())
    } else {
        None
    };
    let full = editor
        .curves
        .draft()
        .is_some_and(|draft| draft.profiles.len() >= MAX_PROFILES);

    // The profiles as tabs, over the cards and the editor.
    let tabs = Rect::from_min_size(pos2(column.min.x, y), vec2(column.width(), 0.0));
    let snapshot = editor.curves.draft().cloned();
    let refusal = |name: &str, except: &str| name_refusal(snapshot.as_ref(), name, Some(except));
    let delete_refused = |profile: &str| delete_refusal(snapshot.as_ref(), profile);
    let judged = profile_tabs::Judged {
        activate_locked,
        full,
        refusal: &refusal,
        delete_refused: &delete_refused,
    };
    let (tabs_height, asked) = profile_tabs::show(
        ui,
        id.with("tabs"),
        tabs,
        &offers,
        shown.as_ref().map(|each| each.id.as_str()),
        &judged,
        &mut editor.tabs,
        &mut editor.menu,
        &palette,
        words,
        &mut state.focus,
    );
    match asked {
        Some(profile_tabs::Asked::Show(picked)) => show_profile(editor, &picked),
        Some(profile_tabs::Asked::Activate(profile)) => {
            if activate_locked.is_none() {
                activate(editor, &profile, state);
            }
        }
        Some(profile_tabs::Asked::Rename(profile, name)) => {
            editor.curves.rename_profile(&profile, &name, now);
        }
        Some(profile_tabs::Asked::Copy(from)) => {
            editor.making = Some(Making::new(&offers, Some(&from), true));
        }
        Some(profile_tabs::Asked::Delete(profile)) => {
            editor.deleting_profile = offers.iter().find(|each| each.id == profile).cloned();
        }
        Some(profile_tabs::Asked::New) => editor.making = Some(Making::new(&offers, None, false)),
        None => {}
    }
    y += tabs_height + look::GAP;

    // The bar for open changes.
    if editor.curves.dirty() {
        // What waits for a decision about a part changed here and elsewhere
        // (ADR-0243), after the reasons nobody here can change.
        let refused = workbench::refusal_of(offline, may_operate, words).or_else(|| {
            let subjects = editor.curves.subjects();
            (!subjects.is_empty()).then(|| {
                let names: Vec<String> = subjects
                    .iter()
                    .map(|subject| subject_name(&editor.curves, model, subject))
                    .collect();
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                words.conflicts_first(&names)
            })
        });
        let place = Rect::from_min_size(pos2(column.min.x, y), vec2(column.width(), 0.0));
        match changes_bar::show(
            ui,
            id.with("changes"),
            place,
            editor.curves.changes(),
            editor.curves.busy(),
            refused.as_deref(),
            &palette,
            words,
            &mut state.focus,
            &mut state.tips,
        ) {
            Some(changes_bar::Pressed::Discard) => editor.curves.discard(now),
            Some(changes_bar::Pressed::Apply) => {
                editor.apply_now(model, &mut state.requests);
            }
            None => {}
        }
        y += changes_bar::height() + look::GAP;
    }

    // The profile shown that does not run.
    if let Some(shown) = shown.as_ref().filter(|shown| !shown.running) {
        let said =
            words.profile_not_running(&shown.name, running.as_ref().map(|each| each.name.as_str()));
        let place = Rect::from_min_size(pos2(column.min.x, y), vec2(column.width(), 0.0));
        // One button, so one mark, and only while it cannot be pressed.
        let pending = state.overview.band.switch.pending.is_some();
        let named = words.activate_named(&shown.name);
        let (height, pressed, word) = curve_findings::banner_word(
            ui,
            id.with("idle"),
            place,
            palette.warn,
            &said,
            Some((&named, activate_locked.is_none() && !pending)),
            Some(curve_findings::Gapped {
                gap: IDLE_GAP,
                raised: if activate_locked.is_some() {
                    MARK_RAISES
                } else {
                    0.0
                },
            }),
            &palette,
            &mut state.focus,
        );
        if let (Some(locked), Some(word)) = (activate_locked, word) {
            crate::components::explain::show_coloured(
                ui,
                id.with("idle why"),
                pos2(word.max.x + IDLE_GAP, word.min.y - MARK_RAISES),
                look::size::BODY,
                &crate::components::explain::Says::about(words, locked, &named),
                palette.warn,
                &palette,
                &mut state.focus,
            );
        }
        if pressed {
            activate(editor, &shown.id, state);
        }
        y += height + look::GAP;
    }

    // The cards on the left and the editor beside them, or the one over
    // the other (ADR-0275). The editor's place holds a curve's editor, a
    // custom sensor's workbench, or an empty profile's offers and outputs.
    let laid = areas(column.min.x, column.width());
    let columns_top = y;

    // The cards: the curves of the profile shown, and the custom sensors'
    // under them.
    let listed: Vec<&CurveDef> = curves_in(
        editor.curves.draft(),
        shown.as_ref().map(|each| each.id.as_str()),
    );
    let sensors = &model.sensors;
    let reading = |id: &str| derivations::reading_of(id, sensors, &model.now).flatten();
    let warnings = editor.curves.warnings_by_curve();
    let names = |control: &str| control_name(model, control);
    let cards: Vec<curve_cards::Card<'_>> = listed
        .iter()
        .map(|curve| curve_cards::Card {
            curve,
            output: derivations::output_of(curve.id(), &listed, reading),
            reading: curve.sensor().and_then(reading),
            fans: editor
                .curves
                .follows(curve.id())
                .iter()
                .map(|control| names(control))
                .collect(),
            warned: warnings
                .get(curve.id())
                .filter(|found| !found.is_empty())
                .map(|found| {
                    found
                        .iter()
                        .map(|each| words.curve_warning(each))
                        .collect::<Vec<_>>()
                        .join(" ")
                }),
        })
        .collect();
    let cards_place = Rect::from_min_size(pos2(laid.cards.0, columns_top), vec2(laid.cards.1, 0.0));
    let chosen = editor.curves.chosen.clone();
    // Why nothing can be copied between profiles - for "+" as for the empty
    // profile's card (decided on 2026-11-21) -, and why a curve cannot be
    // deleted - a mix takes it.
    let copy_refused = match shown.as_ref() {
        Some(shown) => copy_from_refused(editor.curves.draft(), &shown.id, words),
        None => (offers.len() < 2).then(|| words.no_other_profile()),
    };
    let delete_refused = |curve: &str| {
        let taking = mixes_taking(snapshot.as_ref(), curve);
        (!taking.is_empty()).then(|| {
            let names: Vec<&str> = taking.iter().map(|mix| mix.name()).collect();
            words.curve_in_mix(&names)
        })
    };
    let mut menu = editor.menu.take();
    let (cards_height, asked) = curve_cards::show(
        ui,
        id.with("cards"),
        cards_place,
        &cards,
        chosen.as_deref(),
        &mut curve_cards::Menus {
            copy_refused,
            delete_refused: &delete_refused,
            open: &mut menu,
        },
        &palette,
        words,
        state,
    );
    drop(cards);
    editor.menu = menu;
    if let Some(asked) = asked {
        listed_asked(
            ui,
            editor,
            model,
            asked,
            shown.as_ref(),
            &offers,
            words,
            now,
        );
    }
    // The custom sensors, a section of their own under the curves' cards
    // (ADR-0275).
    let sensors_top = columns_top + cards_height + look::GAP;
    let cards_bottom = sensors_top
        + custom_sensors(
            ui,
            id.with("custom sensors"),
            Rect::from_min_size(pos2(laid.cards.0, sensors_top), vec2(laid.cards.1, 0.0)),
            model,
            editor,
            &palette,
            state,
            shown.as_ref(),
        );

    // The editor: beside the cards, or under them on a narrow page.
    let bench_top = if laid.beside {
        columns_top
    } else {
        cards_bottom + look::GAP
    };
    let bench_bottom = bench(
        ui,
        id,
        Rect::from_min_size(pos2(laid.editor.0, bench_top), vec2(laid.editor.1, 0.0)),
        model,
        editor,
        &palette,
        words,
        state,
        shown.as_ref(),
    );

    // Under the graph and the table of points, the curve's settings: the
    // fans of the curve first, each section folding open and shut.
    let aside_top = bench_bottom + look::GAP;
    let frozen: Vec<String> = model
        .status
        .as_ref()
        .map_or_else(Vec::new, |status| status.frozen.clone());
    let aside_bottom = match workbench_of(editor, model, &frozen) {
        Some(workbench) => {
            aside_top
                + aside(
                    ui,
                    id.with("aside"),
                    Rect::from_min_size(pos2(laid.editor.0, aside_top), vec2(laid.editor.1, 0.0)),
                    &workbench,
                    model,
                    editor,
                    &palette,
                    state,
                )
        }
        None => bench_bottom,
    };

    // The questions: after a store that is heard (ADR-0242), and before one.
    if editor.confirming {
        let body = words.confirm_body();
        let heading = editor
            .kept
            .clone()
            .unwrap_or_else(|| words.confirm_title().to_owned());
        let question = Question {
            heading: &heading,
            body: &body,
            confirm: words.keep(),
            cancel: words.take_back(),
        };
        match apply::show(ui, id.with("kept"), &question, &base, state) {
            Some(DialogAnswer::Keep) => {
                editor.confirming = false;
                editor.settled = Some(true);
            }
            Some(DialogAnswer::Revert) => {
                editor.confirming = false;
                editor.settled = Some(false);
                editor.curves.revert(&mut state.requests);
            }
            None => {}
        }
    } else if editor.asking {
        let body = workbench::warning_body_of(editor.curves.warnings_to_accept.as_deref(), words);
        let question = Question {
            heading: words.curve_warning_title(),
            body: &body,
            confirm: words.curve_warning_keep(),
            cancel: words.cancel(),
        };
        match apply::show(ui, id.with("asking"), &question, &base, state) {
            Some(DialogAnswer::Keep) => {
                editor.asking = false;
                if !editor.curves.apply(true, &mut state.requests) {
                    editor.settled = Some(false);
                }
            }
            Some(DialogAnswer::Revert) => {
                editor.asking = false;
                editor.settled = Some(false);
            }
            None => {}
        }
    } else if editor.asking_reload {
        // "Neu laden" asks first, and leaves the draft it replaces one
        // Ctrl+Z away (ADR-0243).
        let question = Question {
            heading: words.reload_question(),
            body: words.reload_body(),
            confirm: words.reload(),
            cancel: words.cancel(),
        };
        match apply::show(ui, id.with("reload"), &question, &base, state) {
            Some(DialogAnswer::Keep) => {
                editor.asking_reload = false;
                editor.curves.reload(now);
            }
            Some(DialogAnswer::Revert) => editor.asking_reload = false,
            None => {}
        }
    }
    dialogs(ui, id, model, editor, &offers, &base, state);

    // As tall as the cards or the editor, whichever ends lower, from the
    // column's top.
    cards_bottom.max(bench_bottom).max(aside_bottom).max(y) - column.min.y
}

/// Shows another profile: its tab chosen, and on the
/// workbench the curve of it at work, else its first - none in an empty
/// profile, where the middle of the page says so.
fn show_profile(editor: &mut CurveEditor, profile: &str) {
    editor.picked = Some(profile.to_owned());
    let listed = curves_in(editor.curves.draft(), Some(profile));
    let opening = workbench::opening_curve_of(&listed, |curve| editor.curves.follows(curve));
    editor.curves.choose(opening);
}

/// Puts a profile in force (`activate`), through the window's one switch
/// (`activation.activate`): nothing while one is on its way.
fn activate(editor: &CurveEditor, profile: &str, state: &mut State) {
    let Some(found) = editor
        .curves
        .draft()
        .and_then(|draft| draft.profiles.iter().find(|each| each.id == profile))
    else {
        return;
    };
    let switch = &mut state.overview.band.switch;
    if switch.pending.is_some() {
        return;
    }
    crate::pages::overview::profile_switch::ask(
        switch,
        &found.id,
        &found.name,
        crate::pages::overview::profile_switch::decides_nothing(found),
        &mut state.requests,
    );
}

/// What a curve made for one sensor is called to begin with:
/// the custom sensor's name, or the layout's; nothing where it has none.
fn source_name(editor: &CurveEditor, model: &Model, sensor: Option<&str>) -> Option<String> {
    workbench::source_name(sensor, editor.curves.custom_sensors(), &model.sensors)
}

/// Puts a curve that has just been made on the workbench with its name
/// ready to be typed over, once the frames a closing dialog
/// takes have passed.
fn on_bench(ui: &Ui, editor: &mut CurveEditor, made: Option<String>, select: bool) {
    let Some(made) = made else {
        return;
    };
    editor.curves.choose(Some(made));
    editor.on_bench = Some((BENCH_FRAMES, select));
    ui.ctx().request_repaint();
}

/// A new graph curve out of a template in the profile shown: on the sensor the
/// presets lead with, named after it, the case's shape where it reads the air
/// in the case.
fn create_from(
    ui: &Ui,
    editor: &mut CurveEditor,
    model: &Model,
    template: Template,
    shown: Option<&ProfileOffer>,
    words: &dyn Words,
    now: f64,
) {
    let Some(shown) = shown else {
        return;
    };
    let leading = crate::curves::leading_sensor(&model.sensors);
    let air = model
        .sensors
        .iter()
        .find(|each| Some(&each.id) == leading.as_ref())
        .is_some_and(crate::presets::air_of_case);
    let called = source_name(editor, model, leading.as_deref());
    let made = editor.curves.add_from(
        template,
        &shown.id,
        leading.as_deref(),
        called.as_deref(),
        air,
        words.curve_kind("graph"),
        now,
    );
    on_bench(ui, editor, made, true);
}

/// A new curve of a kind in the profile shown, on what `start_of` says it
/// starts on: the output first where one is offered - a sync
/// curve follows an output -, else the sensor, as its name.
fn create(
    ui: &Ui,
    editor: &mut CurveEditor,
    model: &Model,
    kind: &str,
    shown: Option<&ProfileOffer>,
    words: &dyn Words,
    now: f64,
) {
    let Some(shown) = shown else {
        return;
    };
    let workbench::Start { sensor, control } = workbench::start_of(
        kind,
        crate::curves::leading_sensor(&model.sensors),
        controls_of(model),
    );
    let control = control.filter(|control| !control.is_empty());
    let called = derivations::output_named(control.as_deref(), controls_of(model), &|each| {
        control_name(model, &each.id)
    })
    .or_else(|| source_name(editor, model, sensor.as_deref()));
    let made = editor.curves.add(
        kind,
        &shown.id,
        sensor.as_deref(),
        control.as_deref(),
        called.as_deref(),
        words.curve_kind(kind),
        now,
    );
    on_bench(ui, editor, made, true);
}

/// Does what the cards asked.
#[expect(
    clippy::too_many_arguments,
    reason = "what was asked, and the page's facts it is done with"
)]
fn listed_asked(
    ui: &Ui,
    editor: &mut CurveEditor,
    model: &Model,
    asked: curve_cards::Asked,
    shown: Option<&ProfileOffer>,
    offers: &[ProfileOffer],
    words: &dyn Words,
    now: f64,
) {
    match asked {
        curve_cards::Asked::Choose(curve) => editor.curves.choose(Some(curve)),
        curve_cards::Asked::New(template) => {
            create_from(ui, editor, model, template, shown, words, now);
        }
        curve_cards::Asked::Create(kind) => create(ui, editor, model, kind, shown, words, now),
        curve_cards::Asked::CopyFrom => {
            let draft = editor.curves.draft();
            let curves_of = |profile: &str| -> Vec<CurveDef> {
                curves_in(draft, Some(profile))
                    .into_iter()
                    .cloned()
                    .collect()
            };
            editor.copying = Some(Copying::new(shown.cloned(), None, offers, &curves_of));
        }
        // The curve on the workbench, its name field ready to be typed over.
        curve_cards::Asked::Rename(curve) => on_bench(ui, editor, Some(curve), true),
        curve_cards::Asked::Duplicate(curve) => {
            let called = editor
                .curves
                .draft()
                .and_then(|draft| draft.curves.iter().find(|each| each.id() == curve))
                .map(|original| words.copy_of(original.name()));
            if let Some(called) = called {
                let made = editor.curves.duplicate(&curve, &called, now);
                on_bench(ui, editor, made, true);
            }
        }
        curve_cards::Asked::CopyTo(curve) => {
            let given = editor
                .curves
                .draft()
                .and_then(|draft| draft.curves.iter().find(|each| each.id() == curve))
                .cloned();
            let draft = editor.curves.draft();
            let curves_of = |profile: &str| -> Vec<CurveDef> {
                curves_in(draft, Some(profile))
                    .into_iter()
                    .cloned()
                    .collect()
            };
            if given.is_some() {
                editor.copying = Some(Copying::new(None, given, offers, &curves_of));
            }
        }
        curve_cards::Asked::Delete(curve) => {
            editor.deleting_curve = editor
                .curves
                .draft()
                .and_then(|draft| draft.curves.iter().find(|each| each.id() == curve))
                .cloned();
        }
    }
}

/// The dialogues of the page's menus (the new profile, the copy of a curve,
/// the two questions before something goes), one at a time; does what they answer.
#[expect(
    clippy::too_many_lines,
    reason = "each dialogue and what its answer does, in turn"
)]
fn dialogs(
    ui: &Ui,
    id: Id,
    model: &Model,
    editor: &mut CurveEditor,
    offers: &[ProfileOffer],
    palette: &Palette,
    state: &mut State,
) {
    let now = state.now;
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    if let Some(mut making) = editor.making.take() {
        let draft = editor.curves.draft().cloned();
        let refusal = |name: &str| name_refusal(draft.as_ref(), name, None);
        match profile_new::show(ui, &mut making, offers, &refusal, palette, state) {
            Some(profile_new::Answer::Create { name, from }) => {
                // Made, the dialogue closed, the new one shown.
                match editor.curves.add_profile(&name, from.as_deref(), now) {
                    Some(made) => show_profile(editor, &made),
                    None => editor.making = Some(making),
                }
            }
            Some(profile_new::Answer::Close) => {}
            None => editor.making = Some(making),
        }
    } else if let Some(mut copying) = editor.copying.take() {
        let draft = editor.curves.draft().cloned();
        let curves_of = |profile: &str| -> Vec<CurveDef> {
            curves_in(draft.as_ref(), Some(profile))
                .into_iter()
                .cloned()
                .collect()
        };
        let name_of = |curve: &str| {
            draft
                .as_ref()
                .and_then(|draft| draft.curves.iter().find(|each| each.id() == curve))
                .map_or_else(|| curve.to_owned(), |each| each.name().to_owned())
        };
        match curve_copy::show(
            ui,
            &mut copying,
            offers,
            &curves_of,
            &name_of,
            palette,
            state,
        ) {
            // The copy on the workbench in its profile, with its
            // name ready to be typed over - its fans are chosen there next.
            Some(curve_copy::Answer::Copy { curve, profile }) => {
                if let Some(made) = editor.curves.copy_to(&curve, &profile, now) {
                    editor.picked = Some(profile);
                    on_bench(ui, editor, Some(made), true);
                }
            }
            Some(curve_copy::Answer::Close) => {}
            None => editor.copying = Some(copying),
        }
    } else if let Some(going) = editor.deleting_profile.clone() {
        // Nothing is stored by a yes: the profile leaves the draft, as one
        // step, its curves with it (ADR-0193).
        let curves: Vec<String> = curves_in(editor.curves.draft(), Some(&going.id))
            .iter()
            .map(|curve| curve.name().to_owned())
            .collect();
        let names: Vec<&str> = curves.iter().map(String::as_str).collect();
        let heading = words.delete_profile_question(&going.name);
        let body = words.profile_delete_body(&names);
        let question = Question {
            heading: &heading,
            body: &body,
            confirm: words.profile_delete(),
            cancel: words.cancel(),
        };
        match apply::show(ui, id.with("delete profile"), &question, palette, state) {
            Some(DialogAnswer::Keep) => {
                editor.deleting_profile = None;
                let shown = shown_of(
                    offers,
                    editor
                        .curves
                        .curve()
                        .map(CurveDef::profile)
                        .or(editor.picked.as_deref()),
                )
                .map(|each| each.id.clone());
                if editor.curves.remove_profile(&going.id, now)
                    && (shown.as_deref() == Some(going.id.as_str())
                        || editor.picked.as_deref() == Some(going.id.as_str()))
                {
                    let back = profile_offers_of(editor.curves.draft());
                    let to = back
                        .iter()
                        .find(|each| each.running)
                        .or_else(|| back.first())
                        .map(|each| each.id.clone())
                        .unwrap_or_default();
                    show_profile(editor, &to);
                }
            }
            Some(DialogAnswer::Revert) => editor.deleting_profile = None,
            None => {}
        }
    } else if let Some(going) = editor.deleting_curve.clone() {
        // Its fans, named, go back to their board (ADR-0193).
        let fans = editor.curves.follows(going.id());
        let names: Vec<String> = fans
            .iter()
            .map(|control| control_name(model, control))
            .collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let heading = words.delete_curve_question(going.name());
        let body = words.delete_curve_body(
            &names,
            &words.mode_auto(fans.first().map_or("", String::as_str)),
        );
        let question = Question {
            heading: &heading,
            body: &body,
            confirm: words.profile_delete(),
            cancel: words.cancel(),
        };
        match apply::show(ui, id.with("delete curve"), &question, palette, state) {
            Some(DialogAnswer::Keep) => {
                // Deleted into the draft, and its
                // neighbour in the list on the workbench where it stood
                // there; Ctrl+Z brings it back.
                editor.deleting_curve = None;
                let listed = curves_in(editor.curves.draft(), Some(going.profile()));
                let at = listed
                    .iter()
                    .position(|each| each.id() == going.id())
                    .unwrap_or(0);
                let on_it = editor.curves.chosen.as_deref() == Some(going.id());
                if editor.curves.remove(going.id(), now) && on_it {
                    let left = curves_in(editor.curves.draft(), Some(going.profile()));
                    let neighbour = workbench::neighbour_of(&left, at);
                    on_bench(ui, editor, neighbour, false);
                }
            }
            Some(DialogAnswer::Revert) => editor.deleting_curve = None,
            None => {}
        }
    }
}

/// What the workbench works out about the curve on it, for its settings:
/// its shape and what runs now.
fn workbench_of<'a>(
    editor: &CurveEditor,
    model: &Model,
    frozen: &'a [String],
) -> Option<Workbench<'a>> {
    let curve = editor.curves.curve()?.clone();
    let controls = controls_of(model);
    let follows = editor.curves.follows(curve.id());
    let shape = derivations::shape(Some(&curve), editor.curves.draft(), controls, &follows);
    let running = following_running(&editor.curves, &curve);
    let sensors = &model.sensors;
    let computed = computed_of(editor, model).map(|found| found.value);
    let celsius =
        |id: &str| computed.or_else(|| derivations::reading_of(id, sensors, &model.now).flatten());
    let driven = |_: &str| derivations::driven_by(&running, controls, model.controls.as_deref());
    let now = workbench::operating_point(
        Some(&curve),
        &shape,
        &Reads {
            celsius: &celsius,
            driven: &driven,
        },
    );
    Some(Workbench {
        curve,
        shape,
        now,
        follows,
        frozen,
    })
}

/// What an output is called: the name somebody gave it, else the hardware's,
/// else - an output this machine does not have - its whole
/// identifier.
fn control_name(model: &Model, control: &str) -> String {
    let hardware = controls_of(model)
        .iter()
        .find(|each| each.id == control)
        .map(|each| each.name.as_str());
    match (model.profiles.as_ref(), hardware) {
        (Some(profiles), Some(hardware)) => profiles.display_name(control, hardware).to_owned(),
        (None, Some(hardware)) => hardware.to_owned(),
        _ => control.to_owned(),
    }
}

/// Why "Kurve aus anderem Profil kopieren …" - the empty profile's card and
/// the entry of "+" alike - is switched off where it is (decided on
/// 2026-11-21): there is no profile but `shown`, or none of the others has
/// a curve to copy. None where one has.
fn copy_from_refused(
    draft: Option<&Config>,
    shown: &str,
    words: &dyn Words,
) -> Option<&'static str> {
    let others: Vec<ProfileOffer> = profile_offers_of(draft)
        .into_iter()
        .filter(|offer| offer.id != shown)
        .collect();
    if others.is_empty() {
        Some(words.no_other_profile())
    } else if others
        .iter()
        .all(|offer| curves_in(draft, Some(&offer.id)).is_empty())
    {
        Some(words.no_other_profile_curve())
    } else {
        None
    }
}

/// The tag "Hier regelbar" puts beside an output's name, and the sentence
/// in its tip, in the words of the page "Ausgänge" (decided on
/// 2026-11-21): "nur lesend" for one this build only reads, as a row's
/// opened part and the picture mark it (`read_only_tag`, `output_read_only`
/// in `pages/control/output_card.rs` and `pages/control/flow.rs`); else what
/// its row there says it waits for, and why, in that row's order and off
/// the same lists of the status - the consent to its chip, the consent of
/// its own (ADR-0252), its device's proof, its calibration (`line` in
/// `pages/control/cards.rs`). None for an output that is driven.
fn controllable_tag(
    control: &ControlInfo,
    waits: &crate::owed::Waits,
    pump: bool,
    words: &dyn Words,
) -> Option<(&'static str, String)> {
    let id = &control.id;
    if !control.writable {
        Some((words.read_only_tag(), words.output_read_only().to_owned()))
    } else if waits.awaiting.contains(id) {
        Some((
            words.consent_waiting(),
            words.consent_waiting_why().to_owned(),
        ))
    } else if waits.uncheckable.contains(id) {
        Some((
            words.consent_waiting(),
            words.output_consent_waiting_why(pump),
        ))
    } else if waits.unproven.contains(id) {
        Some((words.prove_first(), words.prove_first_why().to_owned()))
    } else if waits.unchecked.contains(id) {
        Some((
            words.calibrate_first(),
            words.calibrate_first_why().to_owned(),
        ))
    } else {
        None
    }
}

/// The outputs an empty profile lists beside its offers, in the layout's
/// order: each by its name, with what it does now - the speed off the
/// tachometer it is paired with, else the duty the frame says is written,
/// and where nothing drives it, the BIOS (`empty_profile::doing_now`) -,
/// and the tag of one only read or waiting (`controllable_tag`). None
/// before the layout came.
fn controllable_of(
    model: &Model,
    draft: Option<&Config>,
    words: &dyn Words,
) -> Option<Vec<empty_profile::Controllable>> {
    let layout = model.layout.as_ref()?;
    let name = |control: &ControlInfo| control_name(model, &control.id);
    let known = crate::owed::Known {
        config: draft,
        name: &name,
    };
    let chips = model.info.as_ref().map_or(&[][..], |info| &info.chips[..]);
    let waits = crate::owed::Waits::of(model.status.as_ref(), chips);
    Some(
        layout
            .controls
            .iter()
            .enumerate()
            .map(|(at, control)| {
                let speed = crate::owed::tachometer_of(control, &known).and_then(|sensor| {
                    derivations::reading_of(&sensor, &model.sensors, &model.now)
                        .flatten()
                        .filter(|rpm| rpm.is_finite())
                });
                let duty = model
                    .controls
                    .as_ref()
                    .and_then(|frame| frame.get(at))
                    .map(|(duty, _)| duty.map(f64::from));
                let pump = known
                    .role(&control.id)
                    .is_some_and(hwcockpit_config::FanRole::is_pump);
                empty_profile::Controllable {
                    name: name(control),
                    now: empty_profile::doing_now(speed, duty, &control.id, words),
                    writable: control.writable,
                    tag: controllable_tag(control, &waits, pump, words),
                }
            })
            .collect(),
    )
}

/// What a curve, an output, a custom sensor or a profile in conflict is
/// called (ADR-0243): as the draft names it, as it is stored where the
/// draft no longer holds it, by its identifier where neither names it.
fn subject_name(curves: &Curves, model: &Model, subject: &Subject) -> String {
    let documents = [curves.draft(), curves.saved()];
    let named = |name: &dyn Fn(&Config) -> Option<String>| {
        documents
            .iter()
            .flatten()
            .find_map(|config| name(config))
            .filter(|name| !name.is_empty())
    };
    match subject {
        Subject::Curve(id) => named(&|config| {
            config
                .curves
                .iter()
                .find(|each| each.id() == id)
                .map(|each| each.name().to_owned())
        })
        .unwrap_or_else(|| id.clone()),
        Subject::Output(control) => control_name(model, control),
        Subject::Sensor(id) => named(&|config| {
            config
                .sensors
                .custom
                .iter()
                .find(|each| each.id() == id)
                .map(|each| each.name().to_owned())
        })
        .unwrap_or_else(|| id.clone()),
        Subject::Profile(id) => named(&|config| {
            config
                .profiles
                .iter()
                .find(|each| &each.id == id)
                .map(|each| each.name.clone())
        })
        .unwrap_or_else(|| id.clone()),
    }
}

/// The value of the curve's sensor worked out in the window, where the
/// service does not compute it yet: a custom sensor that exists only in the
/// draft (`computed`, ADR-0111). From what the frame reads, and for a time
/// average from what the window's record holds of its input.
fn computed_of(editor: &CurveEditor, model: &Model) -> Option<crate::custom::ComputedHere> {
    let sensor = editor.curves.curve()?.sensor()?;
    if !(hwcockpit_config::is_custom(sensor) && editor.curves.pending(sensor)) {
        return None;
    }
    let read = |id: &str| derivations::reading_of(id, &model.sensors, &model.now).flatten();
    let recent =
        |id: &str, seconds: f64| workbench::recent_values(model.record.readings(id), seconds);
    crate::custom::computed_here(sensor, editor.curves.custom_sensors(), &read, &recent)
}

/// Why a temperature was worked out in the window (`COMPUTED_HERE_WHY`,
/// `COMPUTED_HERE_UNAVERAGED`).
fn computed_note(found: crate::custom::ComputedHere, words: &dyn Words) -> &'static str {
    if found.unaveraged {
        words.computed_here_unaveraged()
    } else {
        words.computed_here_why()
    }
}

/// The custom sensors' cards under the curves', handed what
/// the draft and the frame say of them; does what they ask. Says how tall
/// the section is.
#[expect(
    clippy::too_many_arguments,
    reason = "the section's place, the page's facts and the frame's state"
)]
fn custom_sensors(
    ui: &Ui,
    id: Id,
    place: Rect,
    model: &Model,
    editor: &mut CurveEditor,
    palette: &Palette,
    state: &mut State,
    shown: Option<&ProfileOffer>,
) -> f32 {
    let now = state.now;
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let curves = &editor.curves;
    let sensors = &model.sensors;
    let reading = |id: &str| derivations::reading_of(id, sensors, &model.now).flatten();
    let pending = |id: &str| curves.pending(id);
    let name_of = |id: &str| derivations::name_of(id, sensors, curves.custom_sensors());
    let describe = |sensor: &hwcockpit_config::CustomSensor| words.custom_summary(sensor, &name_of);
    let refused = curves.issues_by_sensor(words.locale());
    let flagged = |id: &str| refused.contains_key(id);
    let problems = curves.list_problems(words.locale());
    let id_for = |name: &str| curves.id_for(name);
    let list = custom_sensors::List {
        sensors: curves.custom_sensors(),
        chosen: curves.chosen_sensor.as_deref(),
        reading: &reading,
        pending: &pending,
        describe: &describe,
        flagged: &flagged,
        problems: &problems,
        id_for: &id_for,
    };
    let (height, asked) = custom_sensors::show(ui, id, place, &list, palette, words, state);
    // The tab shown stays where it was: the workbench leaves the curves of
    // its profile for a sensor that belongs to none.
    let mut keep_tab = || editor.picked = shown.map(|each| each.id.clone());
    match asked {
        Some(custom_sensors::Asked::Create(kind, name)) => {
            keep_tab();
            let hardware = derivations::hardware(sensors);
            let starting = derivations::starting_inputs(&hardware);
            if let Some(made) = editor.curves.add_sensor(kind, &name, &starting, now) {
                editor.curves.choose_sensor(Some(made));
            }
        }
        Some(custom_sensors::Asked::Choose(chosen)) => {
            keep_tab();
            editor.curves.choose_sensor(Some(chosen));
        }
        None => {}
    }
    height
}

/// The editor's place: the banners, the curve's bar, its
/// findings, its surface and its points - or a custom sensor's bar and its
/// two columns, or an empty profile's offers. Says where it ends; the
/// curve's settings under it are [`aside`]'s.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the workbench's bands in the document's order"
)]
fn bench(
    ui: &Ui,
    id: Id,
    place: Rect,
    model: &Model,
    editor: &mut CurveEditor,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
    shown: Option<&ProfileOffer>,
) -> f32 {
    let now_s = state.now;
    let locale = *words.locale();
    let mut y = place.min.y;
    let row = |height: f32, y: &mut f32| {
        if height > 0.0 {
            *y += height + look::GAP;
        }
    };
    let at = |y: f32| Rect::from_min_size(pos2(place.min.x, y), vec2(place.width(), 0.0));

    // Each curve, output, custom sensor and profile changed here and
    // elsewhere, whatever stands on the workbench, with its two answers
    // (ADR-0243).
    for subject in editor.curves.subjects() {
        let kind = match &subject {
            Subject::Curve(_) => "curve",
            Subject::Output(_) => "output",
            Subject::Sensor(_) => "sensor",
            Subject::Profile(_) => "profile",
        };
        let said = words.conflict_said(kind, &subject_name(&editor.curves, model, &subject));
        let (height, chosen) = curve_findings::choice(
            ui,
            id.with(("conflict", &subject)),
            at(y),
            palette.warn,
            &said,
            [words.keep_mine(), words.take_stored()],
            palette,
            &mut state.focus,
        );
        row(height, &mut y);
        match chosen {
            Some(curve_findings::Chosen::First) => editor.curves.keep_mine(&subject),
            Some(curve_findings::Chosen::Second) => editor.curves.take_stored(&subject, now_s),
            None => {}
        }
    }
    if editor.curves.elsewhere.is_some() {
        let (height, reload) = curve_findings::banner(
            ui,
            id.with("elsewhere"),
            at(y),
            palette.warn,
            words.changed_elsewhere(),
            Some((words.reload(), !editor.curves.busy())),
            palette,
            &mut state.focus,
        );
        row(height, &mut y);
        if reload {
            editor.asking_reload = true;
        }
    }
    if let Some(trouble) = editor.curves.trouble.clone() {
        let height = curve_findings::refused(
            ui,
            id.with("refused"),
            at(y),
            &trouble,
            editor.curves.refused(),
            palette,
            words,
            &mut state.focus,
        );
        row(height, &mut y);
    }
    if editor.stuck {
        let (height, _) = curve_findings::banner(
            ui,
            id.with("stuck"),
            at(y),
            palette.bad,
            words.revert_failed(),
            None,
            palette,
            &mut state.focus,
        );
        row(height, &mut y);
    }

    if editor.curves.curve().is_none()
        && let Some(sensor) = editor.curves.custom_sensor().cloned()
    {
        let one_column = place.width() < SENSOR_ABREAST_FROM;
        return sensor_bench(
            ui, id, place, y, &sensor, model, editor, palette, words, state, one_column,
        );
    }
    let Some(curve) = editor.curves.curve().cloned() else {
        // An empty profile says so and offers what is worth starting from
        // (ADR-0193), beside the outputs a curve could drive - in the editor's
        // place, beside the cards (ADR-0275).
        if let Some(shown) = shown
            && curves_in(editor.curves.draft(), Some(&shown.id)).is_empty()
        {
            let outputs = controllable_of(model, editor.curves.draft(), words);
            let empty = empty_profile::Empty {
                shown,
                copy_refused: copy_from_refused(editor.curves.draft(), &shown.id, words),
                outputs: outputs.as_deref(),
            };
            let (height, offered) =
                empty_profile::show(ui, id.with("empty"), at(y), &empty, palette, words, state);
            y += height;
            match offered {
                Some(empty_profile::Offered::Template(template)) => {
                    create_from(ui, editor, model, template, Some(shown), words, now_s);
                }
                Some(empty_profile::Offered::Flat) => {
                    create(ui, editor, model, "flat", Some(shown), words, now_s);
                }
                Some(empty_profile::Offered::Copy) => {
                    let offers = profile_offers_of(editor.curves.draft());
                    let draft = editor.curves.draft();
                    let curves_of = |profile: &str| -> Vec<CurveDef> {
                        curves_in(draft, Some(profile))
                            .into_iter()
                            .cloned()
                            .collect()
                    };
                    editor.copying =
                        Some(Copying::new(Some(shown.clone()), None, &offers, &curves_of));
                }
                None => {}
            }
        }
        return y;
    };
    // The name field takes the keyboard, its name selected, once the frames
    // a closing dialog gives the keyboard back in have passed.
    if let Some((frames, select)) = editor.on_bench {
        if frames > 0 {
            editor.on_bench = Some((frames - 1, select));
            ui.ctx().request_repaint();
        } else {
            editor.on_bench = None;
            let field = curve_head::name_field(id.with("head"));
            if select {
                crate::components::text_field::take_selected(ui.ctx(), field, curve.name());
            } else {
                ui.ctx().memory_mut(|memory| memory.request_focus(field));
            }
        }
    }

    // The facts of the curve on the workbench.
    let controls = controls_of(model);
    let follows = editor.curves.follows(curve.id());
    let draft = editor.curves.draft();
    let shape = derivations::shape(Some(&curve), draft, controls, &follows);
    let previewed = editor.previews.against(curve.id(), &follows, controls);
    let against = derivations::against(Some(&curve), draft, controls, &follows, &previewed);
    let preview_name = against
        .preview
        .as_deref()
        .map(|control| control_name(model, control));
    let options = workbench::preview_options_of(
        controls,
        &follows,
        |control| control_name(model, &control.id),
        words,
    );
    let in_revolutions = in_rpm(Some(&curve));
    let unit = plotting::unit_of(Some(&curve));
    let ceiling = plotting::ceiling_for(Some(&curve));
    let kind = kind_of(&curve);
    let editable = kind == "graph";
    let drawable = plotting::drawable(Some(kind));
    let points = plotting::drawn(Some(&curve));
    let falling = plotting::falling_of(Some(&curve));
    let axis = plotting::axis_of(Some(&curve), &against.shape, &points, &falling);
    let drawn_shape = plotting::drawn_shaping(Some(&curve), &against.shape);
    let effective_line = plotting::effective_line_of(Some(&curve), &against.shape, &points);
    let falling_line = plotting::falling_line_of(Some(&curve), &against.shape, &falling);
    let guides = plotting::guides_of(Some(&curve), unit, words);
    let deadband = plotting::deadband_of(Some(&curve), words);
    let ghost = plotting::ghost_of(editor.curves.ghost(), Some(&curve));
    let running_follows = following_running(&editor.curves, &curve);
    let frame = model.controls.as_deref();
    let sensors = &model.sensors;
    let computed = computed_of(editor, model);
    let computed_value = computed.map(|found| found.value);
    let celsius = |id: &str| {
        computed_value.or_else(|| derivations::reading_of(id, sensors, &model.now).flatten())
    };
    let driven = |_: &str| derivations::driven_by(&running_follows, controls, frame);
    let reads = Reads {
        celsius: &celsius,
        driven: &driven,
    };
    let now = workbench::operating_point(Some(&curve), &shape, &reads);
    let drawn_now = workbench::marked_point(Some(&curve), now, &against, &reads);
    let marked = workbench::marked_output(&previewed, &follows);
    let applied = workbench::applied_to(marked, controls, frame, &model.held);
    let marks = workbench::marks_of(
        Some(&curve),
        drawn_now,
        applied.as_ref(),
        &MarkContext {
            by: &against.shape,
            follows: marked.is_some_and(|marked| follows.iter().any(|each| each == marked))
                && shown.is_some_and(|shown| shown.running),
            unapplied: marked.is_some_and(|marked| {
                workbench::unapplied_for(curve.id(), marked, draft, editor.curves.saved())
            }),
            tolerance: axis.0 * 0.005,
        },
        words,
    );
    let warnings = editor.curves.warnings_by_curve();
    let dangers = warnings.get(curve.id()).cloned().unwrap_or_default();
    let own = findings::own_findings(
        Some(&curve),
        &shape,
        &points,
        standstill_said(&dangers),
        model
            .info
            .as_ref()
            .map_or(&[][..], |info| info.emergency_devices.as_slice()),
        words,
    );
    let said: Vec<String> = dangers
        .iter()
        .map(|each| words.curve_warning(each))
        .chain(own)
        .collect();

    // The bar over the curve.
    let undo_step = editor.curves.undo_step().cloned();
    let redo_step = editor.curves.redo_step().cloned();
    let head = Head {
        id: curve.id(),
        name: curve.name(),
        kind,
        undo: undo_step.as_ref(),
        redo: redo_step.as_ref(),
    };
    let (height, asked) = curve_head::show(
        ui,
        id.with("head"),
        at(y),
        &head,
        &mut editor.head,
        palette,
        words,
        state,
    );
    row(height, &mut y);
    match asked {
        Some(Asked::Rename(name)) => editor.curves.rename(curve.id(), &name, now_s),
        Some(Asked::Kind(into)) => {
            let starting = retyping::Starting {
                sensor: crate::curves::leading_sensor(sensors).unwrap_or_default(),
                control: retyping::first_other_control(controls, &follows),
            };
            if let Some(next) = retyping::retyped(&curve, into, &starting) {
                editor.curves.replace(next, false, now_s);
            }
        }
        Some(Asked::Undo) => editor.curves.undo(now_s),
        Some(Asked::Redo) => editor.curves.redo(now_s),
        None => {}
    }

    // The findings.
    let height = curve_findings::findings(ui, at(y), !dangers.is_empty(), &said, palette, words);
    row(height, &mut y);

    // The surface.
    if drawable {
        let surface = Surface {
            kind,
            rpm: in_revolutions,
            line: !points.is_empty(),
            ghost: ghost.is_some(),
            computed: computed.is_some(),
            target: marks.as_ref().is_some_and(|marks| marks.target.is_some()),
            actual: marks.as_ref().is_some_and(|marks| marks.actual.is_some()),
            held: marks.as_ref().is_some_and(|marks| marks.band.is_some()),
            editable,
            options: &options,
            previewed: &previewed,
            preview_name: preview_name.as_deref(),
        };
        let plot = Plot {
            points: &points,
            ghost: ghost.as_deref(),
            falling: &falling_line,
            guides: &guides,
            band: deadband.as_ref(),
            shape: &drawn_shape,
            axis,
            effective_line: effective_line.as_deref(),
            now: marks.as_ref(),
            selected: editor.curves.point,
            editable,
        };
        let drawn = curve_surface::show(
            ui,
            id.with("surface"),
            at(y),
            &surface,
            &plot,
            &mut editor.surface,
            palette,
            &locale,
            words,
            state,
        );
        row(drawn.height, &mut y);
        if let Some(control) = drawn.previewed {
            editor.previews.choose(curve.id(), &control);
        }
        for edit in drawn.edits {
            plot_edit(editor, &curve, edit, ceiling, &locale, now_s);
        }
    }

    // The points as numbers, or why a kind has none.
    if editable && let Some(points) = graph_points(editor.curves.curve()) {
        let ground = crate::components::panel::ground(ui);
        let head_line = crate::shell::text::line_height(look::size::TEXT);
        let top = y + 1.0;
        let head_bottom = top + 2.0 * look::SPACE[3] + head_line;
        crate::components::panel::head(
            ui,
            None,
            place.min.x + 1.0,
            place.width() - 2.0,
            top,
            head_bottom,
            palette,
        );
        crate::shell::text::Text::new(
            ui.painter(),
            &words.points_heading().to_uppercase(),
            crate::shell::text::Face::Semibold,
            look::size::TEXT,
            0.08 * look::size::TEXT,
            palette.ink_dim,
        )
        .paint_in_line(
            ui.painter(),
            pos2(place.min.x + 1.0 + look::SPACE[5], top + look::SPACE[3]),
            head_line,
        );
        let shape_now = against.shape.clone();
        let effective_of = move |value: f64| effective_rpm(value, &shape_now);
        let table = Table {
            points: &points,
            shape: &drawn_shape,
            selected: editor.curves.point,
            effective_of: in_revolutions.then_some(&effective_of as &dyn Fn(f64) -> Option<f64>),
            unit,
            preview: preview_name.as_deref(),
        };
        let (height, changes) = point_table::show(
            ui,
            id.with("table"),
            place.min.x + 1.0,
            place.width() - 2.0,
            head_bottom + 1.0,
            &table,
            &mut editor.table,
            palette,
            &locale,
            words,
            state,
        );
        let total = head_bottom + 1.0 + height + 1.0 - y;
        crate::components::panel::frame(
            ui,
            ground,
            Rect::from_min_size(pos2(place.min.x, y), vec2(place.width(), total)),
            palette,
        );
        y += total;
        for change in changes {
            table_change(editor, change, ceiling, &locale, now_s);
        }
    } else if !drawable {
        let height = crate::components::panel::sentence(ui, place, y, words.no_points(), palette);
        y += height;
    } else {
        y -= look::GAP;
    }
    y
}

/// The workbench of a custom sensor: its bar and its
/// two columns, from `top`; does what they ask.
/// Says where it ends.
#[expect(
    clippy::too_many_arguments,
    reason = "the workbench's place, the sensor, the page's facts and the frame's state"
)]
fn sensor_bench(
    ui: &Ui,
    id: Id,
    place: Rect,
    top: f32,
    sensor: &hwcockpit_config::CustomSensor,
    model: &Model,
    editor: &mut CurveEditor,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
    one_column: bool,
) -> f32 {
    let now = state.now;
    let at = |y: f32| Rect::from_min_size(pos2(place.min.x, y), vec2(place.width(), 0.0));
    let said = |step: Option<&crate::curves::steps::Step>| {
        step.map(|step| words.step_said(step.what.word(), step.name.as_deref()))
    };
    let undo = said(editor.curves.undo_step());
    let redo = said(editor.curves.redo_step());
    let head = sensor_head::Head {
        id: sensor.id(),
        name: sensor.name(),
        kind: crate::custom::kind_of(sensor),
        undo: undo.as_deref(),
        redo: redo.as_deref(),
    };
    let (height, asked) = sensor_head::show(
        ui,
        id.with("sensor head"),
        at(top),
        &head,
        palette,
        words,
        state,
    );
    let sensors = &model.sensors;
    let hardware = derivations::hardware(sensors);
    match asked {
        // The same sensor, read as another kind.
        Some(sensor_head::Asked::Kind(into)) => {
            let starting = derivations::starting_inputs(&hardware);
            if let Some(next) =
                crate::custom::retyped_sensor(sensor, into, starting.first().map(String::as_str))
            {
                editor.curves.replace_sensor(next, false, now);
            }
        }
        Some(sensor_head::Asked::Undo) => editor.curves.undo(now),
        Some(sensor_head::Asked::Redo) => editor.curves.redo(now),
        None => {}
    }
    // What was asked may have taken the sensor off the workbench.
    let Some(sensor) = editor.curves.custom_sensor().cloned() else {
        return top + height;
    };
    let y = top + height + look::GAP;
    let reading = |id: &str| derivations::reading_of(id, sensors, &model.now).flatten();
    let curves = &editor.curves;
    let is_pending = |id: &str| curves.pending(id);
    let users = derivations::users(Some(&sensor), curves.draft(), words);
    let issues = curves
        .issues_by_sensor(words.locale())
        .remove(sensor.id())
        .unwrap_or_default();
    let changed = curves
        .stored_sensor()
        .is_some_and(|stored| *stored != sensor);
    let form = custom_sensor_form::Form {
        sensor: &sensor,
        all: curves.custom_sensors(),
        hardware: &hardware,
        reading: &reading,
        pending: curves.pending(sensor.id()),
        changed,
        is_pending: &is_pending,
        users: &users,
        issues: &issues,
    };
    let ctx = Ctx {
        palette,
        words,
        locale: *words.locale(),
    };
    let (height, asked) = custom_sensor_form::show(
        ui,
        id.with(("sensor", sensor.id())),
        at(y),
        &form,
        one_column,
        &ctx,
        state,
    );
    for asked in asked {
        match asked {
            custom_sensor_form::Asked::Change(next, continuing) => {
                editor.curves.replace_sensor(next, continuing, now);
            }
            custom_sensor_form::Asked::Settled => editor.curves.end_step(),
            custom_sensor_form::Asked::Remove => {
                editor.curves.remove_sensor(sensor.id(), now);
            }
        }
    }
    y + height
}

/// What the plot asked, done to the draft: a point moved, added, removed or
/// chosen, a step ended or called off.
fn plot_edit(
    editor: &mut CurveEditor,
    curve: &CurveDef,
    edit: Edit,
    ceiling: f64,
    locale: &crate::words::locale::Locale,
    now: f64,
) {
    let Some(points) = graph_points(editor.curves.curve()) else {
        return;
    };
    match edit {
        Edit::Move {
            index,
            celsius,
            percent,
            continuing,
        } => {
            let next = moved_point(&points, index, celsius, percent, ceiling, locale);
            editor
                .curves
                .replace(with_points(curve, &next), continuing, now);
        }
        Edit::Add { celsius, percent } => add_point(
            editor, curve, &points, celsius, percent, ceiling, locale, now,
        ),
        Edit::Remove(index) => {
            let next = removed_point(&points, index);
            editor.curves.replace(with_points(curve, &next), false, now);
        }
        Edit::Select(index) => editor.curves.point = Some(index),
        Edit::Settled => editor.curves.end_step(),
        Edit::Cancel => editor.curves.cancel_step(now),
    }
}

/// A new point, and it is the selected one afterwards.
#[expect(
    clippy::too_many_arguments,
    reason = "the curve, the point and where it may go"
)]
fn add_point(
    editor: &mut CurveEditor,
    curve: &CurveDef,
    before: &[Pair],
    celsius: f64,
    percent: f64,
    ceiling: f64,
    locale: &crate::words::locale::Locale,
    now: f64,
) {
    let next = added_point(before, celsius, percent, ceiling, locale);
    editor.curves.replace(with_points(curve, &next), false, now);
    // Adding a point keeps every old point, so the new one is the first that
    // is not one of them.
    editor.curves.point = next
        .iter()
        .enumerate()
        .position(|(at, point)| before.get(at) != Some(point));
}

/// What the table asked, done to the draft.
fn table_change(
    editor: &mut CurveEditor,
    change: Change,
    ceiling: f64,
    locale: &crate::words::locale::Locale,
    now: f64,
) {
    let Some(curve) = editor.curves.curve().cloned() else {
        return;
    };
    let Some(points) = graph_points(Some(&curve)) else {
        return;
    };
    match change {
        Change::Point {
            index,
            celsius,
            percent,
        } => {
            let next = moved_point(&points, index, celsius, percent, ceiling, locale);
            editor
                .curves
                .replace(with_points(&curve, &next), false, now);
        }
        Change::Add { celsius, percent } => add_point(
            editor, &curve, &points, celsius, percent, ceiling, locale, now,
        ),
        Change::Remove(index) => {
            let next = removed_point(&points, index);
            editor
                .curves
                .replace(with_points(&curve, &next), false, now);
        }
        Change::Select(index) => editor.curves.point = Some(index),
    }
}

/// The first point of the curve on the workbench moved up a step, as its
/// arrow key moves it, and let go - for the picture of a draft with a change
/// (`curves-changed-dark`).
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) fn nudged(state: &mut State) {
    let now = state.now;
    let locale = *state.speech.locale();
    let editor = &mut state.curve_editor;
    let Some(curve) = editor.curves.curve().cloned() else {
        return;
    };
    let Some(first) = graph_points(Some(&curve)).and_then(|points| points.first().copied()) else {
        return;
    };
    for edit in [
        Edit::Select(0),
        Edit::Move {
            index: 0,
            celsius: first[0],
            percent: first[1] + 1.0,
            continuing: true,
        },
        Edit::Settled,
    ] {
        plot_edit(
            editor,
            &curve,
            edit,
            plotting::ceiling_for(Some(&curve)),
            &locale,
            now,
        );
    }
}

/// Another curve put on the workbench, as a press on its card puts it -
/// for the pictures of each kind's settings.
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) fn chosen(state: &mut State, curve: &str) {
    state.curve_editor.curves.choose(Some(curve.to_owned()));
}

/// What a picture of the page's menus and dialogues shows, pressed its way
/// there.
#[cfg(test)]
#[cfg(feature = "mock")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pictured {
    /// A menu standing, opened by a press.
    Menu(PicturedMenu),
    /// "+ Profil": "Neues Profil".
    ProfileNew,
    /// The first curve's "In anderes Profil kopieren …".
    CopyTo,
    /// "+"'s "Aus anderem Profil kopieren …".
    CopyFrom,
    /// The first curve's "Löschen …".
    DeleteCurve,
    /// A profile's tab pressed, and its "Löschen …".
    DeleteProfile(&'static str),
    /// An empty profile of this name made by "+ Profil", and shown.
    Empty(&'static str),
}

/// Which menu a picture shows: the first tab's, "+"'s, the first row's.
#[cfg(test)]
#[cfg(feature = "mock")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PicturedMenu {
    Tab,
    Add,
    Row,
}

/// The page put where a picture shows it, once it has read the
/// configuration (`Pictured`).
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) fn pictured(state: &mut State, what: Pictured) {
    let now = state.now;
    let editor = &mut state.curve_editor;
    let offers = profile_offers_of(editor.curves.draft());
    let shown = shown_of(
        &offers,
        editor
            .curves
            .curve()
            .map(CurveDef::profile)
            .or(editor.picked.as_deref()),
    )
    .cloned();
    let first_curve = curves_in(
        editor.curves.draft(),
        shown.as_ref().map(|each| each.id.as_str()),
    )
    .first()
    .map(|curve| (*curve).clone());
    let draft = editor.curves.draft().cloned();
    let curves_of = |profile: &str| -> Vec<CurveDef> {
        curves_in(draft.as_ref(), Some(profile))
            .into_iter()
            .cloned()
            .collect()
    };
    match what {
        Pictured::Menu(which) => {
            let of = match which {
                PicturedMenu::Tab => MenuOf::Tab(
                    offers
                        .first()
                        .map(|each| each.id.clone())
                        .unwrap_or_default(),
                ),
                PicturedMenu::Add => MenuOf::Add,
                PicturedMenu::Row => MenuOf::Row(
                    first_curve
                        .map(|curve| curve.id().to_owned())
                        .unwrap_or_default(),
                ),
            };
            editor.menu = Some((of, Menu::pressed()));
        }
        Pictured::ProfileNew => editor.making = Some(Making::new(&offers, None, false)),
        Pictured::CopyTo => {
            editor.copying = Some(Copying::new(None, first_curve, &offers, &curves_of));
        }
        Pictured::CopyFrom => {
            editor.copying = Some(Copying::new(shown, None, &offers, &curves_of));
        }
        Pictured::DeleteCurve => editor.deleting_curve = first_curve,
        Pictured::DeleteProfile(profile) => {
            show_profile(editor, profile);
            editor.deleting_profile = offers.iter().find(|each| each.id == profile).cloned();
        }
        Pictured::Empty(name) => {
            if let Some(made) = editor.curves.add_profile(name, None, now) {
                show_profile(editor, &made);
            }
        }
    }
}

/// Every section of a curve's settings open, as their bands open them -
/// for the pictures of each kind's settings whole (ADR-0275).
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) fn unfolded(state: &mut State) {
    state.curve_folds = Folds::every_open();
}

/// A custom sensor put on the workbench, as a press on its card puts it -
/// for the picture of its workbench.
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) fn chosen_sensor(state: &mut State, sensor: &str) {
    state
        .curve_editor
        .curves
        .choose_sensor(Some(sensor.to_owned()));
}

/// Outputs put on the curve on the workbench in its profile, as the
/// selection behind "+" puts them - for the picture of a curve with several
/// fans.
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) fn assigned(state: &mut State, controls: &[&str]) {
    let now = state.now;
    let curves = &mut state.curve_editor.curves;
    let Some(curve) = curves.curve().cloned() else {
        return;
    };
    let controls: Vec<String> = controls.iter().map(|each| (*each).to_owned()).collect();
    curves.assign(curve.profile(), &controls, curve.id(), now);
}

/// The curve on the workbench read as another kind, as a press on the kind
/// in its bar reads it (`retyped`) - for the pictures of the kinds the
/// made-up profiles do not hold.
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) fn retyped(state: &mut State, model: &Model, into: &str) {
    let now = state.now;
    let editor = &mut state.curve_editor;
    let Some(curve) = editor.curves.curve().cloned() else {
        return;
    };
    let controls = controls_of(model);
    let follows = editor.curves.follows(curve.id());
    let starting = retyping::Starting {
        sensor: crate::curves::leading_sensor(&model.sensors).unwrap_or_default(),
        control: retyping::first_other_control(controls, &follows),
    };
    if let Some(next) = retyping::retyped(&curve, into, &starting) {
        editor.curves.replace(next, false, now);
    }
}

/// The curve's settings under its graph and its table of points, with the
/// fans of the curve as their first section, handed what the workbench
/// works out; does what they ask. Says how tall they are.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "what the column is handed, and what it asks"
)]
fn aside(
    ui: &Ui,
    id: Id,
    place: Rect,
    workbench: &Workbench<'_>,
    model: &Model,
    editor: &mut CurveEditor,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let now_s = state.now;
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let curve = &workbench.curve;
    let draft = editor.curves.draft();
    let controls = controls_of(model);
    let follows = &workbench.follows;
    let name = |control: &ControlInfo| control_name(model, &control.id);
    let listed = curves_in(draft, Some(curve.profile()));
    let sources = derivations::sources(&model.sensors, draft);
    let pending = |id: &str| hwcockpit_config::is_custom(id) && editor.curves.pending(id);
    let sensors = &model.sensors;
    let reading = |id: &str| derivations::reading_of(id, sensors, &model.now).flatten();
    let quality = |id: &str| {
        sensors
            .iter()
            .position(|sensor| sensor.id == id)
            .and_then(|at| model.qualities.get(&at).cloned())
    };
    // The devices named as the setup names them, the drives and the
    // interfaces asked for while the editor stands, as the sensors page
    // asks.
    let turn = crate::polled::Turn {
        now: now_s,
        connected: model.connected,
        renewed: model.layout.as_ref().map(|layout| layout.layout),
        hidden: state.hidden,
    };
    let drives = state.inventory.drives(turn, &mut state.requests).to_vec();
    let interfaces = state
        .inventory
        .interfaces(turn, &mut state.requests)
        .to_vec();
    let naming = crate::devices::Naming::new(
        model.info.as_ref(),
        crate::devices::known_names(&drives, &interfaces, words),
        words,
    );
    let device = |id: &str| naming.of(id);
    let refused = derivations::refusals_said(editor.curves.fallback_issues(), words.locale());
    let standing = derivations::standing(Some(curve), draft, controls, follows, &name);
    let fallbacks = derivations::fallbacks(Some(curve), draft, controls, &refused, follows, &name);
    let ramps: Vec<(Option<f64>, Option<f64>)> = standing
        .iter()
        .map(|control| {
            let params = draft
                .and_then(|draft| draft.controls.get(&control.id))
                .map(|entry| &entry.params);
            (
                curve_limits::ramp_seconds(params.and_then(|params| params.step_up)),
                curve_limits::ramp_seconds(params.and_then(|params| params.step_down)),
            )
        })
        .collect();
    let mixes: Vec<(String, String)> = mixes_taking(draft, curve.id())
        .iter()
        .map(|mix| (mix.id().to_owned(), mix.name().to_owned()))
        .collect();
    // "Lüfter dieser Kurve": each fan with its live state, and what the
    // selection behind "+" offers in the curve's profile.
    let chips = model.info.as_ref().map_or(&[][..], |info| &info.chips[..]);
    let waits = crate::owed::Waits::of(model.status.as_ref(), chips);
    let known = crate::owed::Known {
        config: draft,
        name: &name,
    };
    let duty = |control: &str| {
        controls
            .iter()
            .position(|each| each.id == control)
            .and_then(|at| model.controls.as_ref()?.get(at)?.0)
            .map(f64::from)
    };
    let rows = fans::fan_rows_of(
        Some(curve),
        draft,
        controls,
        draft.and_then(|draft| draft.active_profile.as_deref()) == Some(curve.profile()),
        &fans::FanReads {
            sensor: &reading,
            duty: &duty,
        },
        &known,
        &waits,
    );
    let offers = assigning::offers_of(
        curve.id(),
        draft,
        Some(curve.profile()),
        controls,
        &waits,
        &known,
    );
    let fan_section = curve_fans::Fans {
        rows: &rows,
        offers: &offers,
        outputs: controls.len(),
        controllable: !crate::processor::nothing_to_control(model.status.as_ref()),
        chip: !chips.is_empty(),
    };
    let computed = computed_of(editor, model);
    let manage = model
        .connection
        .as_ref()
        .is_some_and(|connection| connection.rights.contains(&Right::Manage));
    let given = parameters::Parameters {
        curve,
        all: &listed,
        sensors: &sources,
        pending: &pending,
        controls,
        control_name: &name,
        reading: &reading,
        quality: &quality,
        frozen: workbench.frozen,
        device: &device,
        shape: &workbench.shape,
        calibrated: derivations::calibrated(Some(curve), draft, follows),
        now: workbench.now.map(|now| (now.celsius, now.percent)),
        standing: &standing,
        fallbacks: &fallbacks,
        ramps: &ramps,
        manage,
        elevating: editor
            .curves
            .elevating
            .as_ref()
            .map(|(_, control)| control.as_str()),
        elevation_refused: editor
            .curves
            .elevation_refused
            .as_ref()
            .map(|(control, code)| (control.as_str(), *code)),
        mixes: &mixes,
        fans: &fan_section,
        computed: computed.map(|found| (found.value, computed_note(found, words))),
        now_ms: model.clock.now_ms(),
    };
    let ctx = Ctx {
        palette,
        words,
        locale: *words.locale(),
    };
    let (height, asked) = parameters::show(ui, id, place, &given, &ctx, state);
    let measured = workbench.shape.profile.clone();
    for asked in asked {
        match asked {
            parameters::Asked::Curve(next) => editor.curves.replace(next, false, now_s),
            parameters::Asked::Unit(next) => {
                if let Some(turned) = crate::curves::math::curve_in(curve, next, measured.as_ref())
                {
                    editor.curves.replace(turned, false, now_s);
                }
            }
            // Allowing what takes a floor away is the right to manage's
            // (ADR-0225): without it, the command line run elevated carries it
            // out at once, not the draft (ADR-0263). With it - a window started
            // as administrator by hand - the draft, as every other change.
            parameters::Asked::Standing(control, allowed) => {
                if allowed && !manage && editor.curves.standing_takes_manage(&control) {
                    editor
                        .curves
                        .allow_standing_elevated(&control, &mut state.requests, now_s);
                } else {
                    editor.curves.allow_standing(&control, allowed, now_s);
                }
            }
            parameters::Asked::Fallback(control, fixed) => {
                editor.curves.set_fallback(&control, fixed, now_s);
            }
            parameters::Asked::Choose(mix) => editor.curves.choose(Some(mix)),
            parameters::Asked::Release(control) => {
                editor.curves.release(curve.profile(), &control, now_s);
            }
            parameters::Asked::Assign(controls) => {
                editor
                    .curves
                    .assign(curve.profile(), &controls, curve.id(), now_s);
            }
            parameters::Asked::Card(control) => {
                let run = match control {
                    Some(control) => crate::shell::palette::Run::Control(control),
                    None => crate::shell::palette::Run::Go(crate::shell::route::Page::Control),
                };
                state.run(ui, run, true);
            }
        }
    }
    height
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A new point is the selected one afterwards.
    #[test]
    fn a_point_added_is_selected() {
        let mut editor = CurveEditor::default();
        let stored: hwcockpit_ipc::ConfigResult = serde_json::from_value(serde_json::json!({
            "revision": 1, "config": crate::curves::editor::tests::config()
        }))
        .expect("stored");
        editor.curves.follow(Some(&stored), &[], 0.0);
        editor.curves.choose(Some("cpu".to_owned()));
        let curve = editor.curves.curve().cloned().expect("a curve");
        let locale = crate::words::locale::Locale::restore(None, None, "de-DE");
        plot_edit(
            &mut editor,
            &curve,
            Edit::Add {
                celsius: 45.2,
                percent: 30.0,
            },
            100.0,
            &locale,
            1.0,
        );
        assert_eq!(editor.curves.point, Some(1));
        assert_eq!(
            graph_points(editor.curves.curve()).map(|points| points.len()),
            Some(4)
        );
    }

    /// An output this machine does not have is named by its whole
    /// identifier, not by the end of it.
    #[test]
    fn an_output_the_machine_has_not_got_is_named_by_its_whole_identifier() {
        let model = Model::default();
        assert_eq!(
            control_name(&model, "lpc/nct6798d/control/7"),
            "lpc/nct6798d/control/7"
        );
    }

    /// One kind's edit, as its panel makes it.
    type KindChange = Box<dyn Fn(&CurveDef) -> Option<CurveDef>>;

    /// The document `config.put` carries, read back as the configuration the
    /// service reads it - `deny_unknown_fields` and all.
    fn put_back(editor: &mut CurveEditor) -> Config {
        let mut requests = crate::requests::Requests::default();
        assert!(editor.curves.apply(false, &mut requests), "nothing sent");
        let asked = requests.take();
        assert_eq!(asked[0].method, "config.put");
        serde_json::from_value(asked[0].params["config"].clone()).expect("the service reads it")
    }

    /// A draft of every kind of curve, on the workbench of the one asked.
    fn opened_on(curve: &str) -> CurveEditor {
        let mut config = crate::curves::editor::tests::config();
        let more: Vec<CurveDef> = serde_json::from_value(serde_json::json!([
            { "type": "linear", "id": "lin", "name": "L", "profile": "quiet",
              "sensor": "cpu/0/temp/package", "min_celsius": 40, "max_celsius": 80,
              "min_percent": 20, "max_percent": 100 },
            { "type": "trigger", "id": "trig", "name": "T", "profile": "quiet",
              "sensor": "cpu/0/temp/package", "idle_celsius": 40, "load_celsius": 60,
              "idle_percent": 30, "load_percent": 80, "hold_s": 10 },
            { "type": "auto", "id": "auto", "name": "A", "profile": "quiet",
              "sensor": "cpu/0/temp/package", "target_celsius": 60, "deadband": 2,
              "step_per_s": 1, "min_percent": 20, "max_percent": 100 },
            { "type": "sync", "id": "sync", "name": "S", "profile": "quiet",
              "control": "fan/1", "offset": { "kind": "absolute", "percent": 0 } },
            { "type": "mix", "id": "mix", "name": "M", "profile": "quiet",
              "operation": "max", "curves": ["cpu", "case"] },
            { "type": "flat", "id": "flat", "name": "F", "profile": "quiet", "percent": 45 }
        ]))
        .expect("curves");
        config.curves.extend(more);
        let stored: hwcockpit_ipc::ConfigResult =
            serde_json::from_value(serde_json::json!({ "revision": 1, "config": config }))
                .expect("stored");
        let mut editor = CurveEditor::default();
        editor.curves.follow(Some(&stored), &[], 0.0);
        editor.curves.choose(Some(curve.to_owned()));
        editor
    }

    /// Every kind's edits go out with `config.put` whole: the panel's change
    /// is in the document the service reads, and nothing else of the curve
    /// moved.
    #[test]
    fn every_kind_s_edits_go_out_with_config_put() {
        let celsius = crate::words::locale::Locale::restore(Some("de"), None, "de-DE");
        let cases: Vec<(&str, KindChange)> = vec![
            (
                "flat",
                Box::new(|curve| curve_flat::with_percent(curve, 50.0)),
            ),
            (
                "lin",
                Box::new(move |curve| curve_linear::Field::MaxCelsius.put(curve, 85.0, &celsius)),
            ),
            (
                "trig",
                Box::new(move |curve| curve_trigger::Field::Hold.put(curve, 30.0, &celsius)),
            ),
            (
                "auto",
                Box::new(move |curve| curve_auto::Field::Deadband.put(curve, 3.0, &celsius)),
            ),
            ("sync", Box::new(|curve| curve_sync::with_kind(curve, true))),
            (
                "mix",
                Box::new(|curve| {
                    curve_mix::with_operation(curve, hwcockpit_config::MixOperation::Subtract)
                }),
            ),
            (
                "cpu",
                Box::new(|curve| {
                    parameters::with_hysteresis(
                        curve,
                        hwcockpit_config::Hysteresis {
                            celsius: 3.0,
                            ignore_at_limits: false,
                        },
                    )
                }),
            ),
            (
                "lin",
                Box::new(|curve| parameters::with_sensor(curve, "lpc/temp/1")),
            ),
        ];
        for (id, change) in cases {
            let mut editor = opened_on(id);
            let curve = editor.curves.curve().cloned().expect("a curve");
            let next = change(&curve).expect("changed");
            assert_ne!(next, curve, "{id}");
            editor.curves.replace(next.clone(), false, 1.0);
            assert_eq!(editor.curves.changes(), 1, "{id}");
            let sent = put_back(&mut editor);
            let out = sent
                .curves
                .iter()
                .find(|each| each.id() == id)
                .expect("sent");
            assert_eq!(out, &next, "{id}");
        }
    }

    /// The unit switched carries the numbers across and goes out as the
    /// service writes it; an output's standing and its error behaviour go
    /// out as the output's.
    #[test]
    fn the_unit_and_the_outputs_settings_go_out_with_config_put() {
        let mut editor = opened_on("flat");
        let curve = editor.curves.curve().cloned().expect("a curve");
        let turned = crate::curves::math::curve_in(&curve, hwcockpit_config::Output::Rpm, None)
            .expect("turned");
        editor.curves.replace(turned, false, 1.0);
        let sent = put_back(&mut editor);
        let out = sent
            .curves
            .iter()
            .find(|each| each.id() == "flat")
            .expect("sent");
        assert_eq!(out.output(), hwcockpit_config::Output::Rpm);

        let mut editor = opened_on("cpu");
        editor.curves.allow_standing("fan/1", false, 1.0);
        editor.curves.set_fallback("fan/1", Some(60.0), 2.0);
        assert_eq!(editor.curves.changes(), 1);
        let sent = put_back(&mut editor);
        let entry = sent.controls.get("fan/1").expect("the output's entry");
        assert_eq!(entry.zero_rpm_allowed, Some(false));
        assert_eq!(entry.on_error, Some(hwcockpit_config::OnError::Fixed(60.0)));
        // Back to the board's own control and allowed again: the entry the
        // stored document did not have is gone, and nothing is unsaved.
        let mut editor = opened_on("cpu");
        editor.curves.set_fallback("fan/1", Some(60.0), 1.0);
        editor.curves.set_fallback("fan/1", None, 2.0);
        assert!(
            editor
                .curves
                .draft()
                .is_some_and(|draft| !draft.controls.contains_key("fan/1"))
        );
        assert!(!editor.curves.dirty());
    }

    /// The real page, through egui's own input: a fixed curve put on the
    /// workbench, its duty typed into its field and taken on Enter - one step
    /// in the draft, out with `config.put`.
    #[cfg(feature = "mock")]
    #[test]
    fn a_duty_typed_into_the_column_goes_into_the_draft() {
        use crate::mock::address::Address;
        use egui::{Event, Modifiers, Pos2, RawInput};

        let speech = crate::words::Speech::new(crate::words::locale::Locale::restore(
            Some("de"),
            None,
            "de-DE",
        ));
        let model = crate::mock::model_at("2026-10-12T07:06:00Z", 5, 100, Address::PLAIN, &*speech)
            .unwrap_or_else(|| panic!("the made-up service answers"));
        let mut state = State::from_preferences(&crate::preferences::Preferences {
            last_page: Some("#/rules/profiles-and-curves".to_owned()),
            ..crate::preferences::Preferences::default()
        });
        state.speech = speech;
        let ctx = egui::Context::default();
        look::apply(&ctx, true);
        let frame = |state: &mut State, time: f64, events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 1200.0))),
                time: Some(time),
                events,
                ..RawInput::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                crate::app::content(ui, &model, state, crate::shell::Window::default());
            });
            output.textures_delta.clear();
        };
        frame(&mut state, 1.0, Vec::new());
        chosen(&mut state, "fixed-45-leise");
        frame(&mut state, 1.1, Vec::new());
        let field = Id::NULL
            .with("curve editor")
            .with("aside")
            .with("flat")
            .with("percent");
        ctx.memory_mut(|memory| memory.request_focus(field));
        frame(&mut state, 1.2, Vec::new());
        let key = |key: Key, modifiers: Modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        frame(&mut state, 1.3, vec![key(Key::A, Modifiers::COMMAND)]);
        frame(&mut state, 1.4, vec![Event::Text("50".to_owned())]);
        // Typed is not taken: half a number is no instruction.
        assert!(!state.curve_editor.curves.dirty());
        frame(&mut state, 1.5, vec![key(Key::Enter, Modifiers::NONE)]);
        frame(&mut state, 1.6, Vec::new());
        let curve = state.curve_editor.curves.curve().cloned().expect("a curve");
        let CurveDef::Flat { percent, .. } = curve else {
            panic!("the fixed curve");
        };
        assert!((percent - 50.0).abs() < f32::EPSILON, "{percent}");
        assert_eq!(state.curve_editor.curves.changes(), 1);
        let sent = put_back(&mut state.curve_editor);
        let out = sent
            .curves
            .iter()
            .find(|each| each.id() == "fixed-45-leise")
            .expect("sent");
        assert_eq!(out, &curve);
    }

    /// The sensor picked through egui's own input: typed into, the list
    /// narrowed, an option pressed - the curve follows it.
    #[cfg(feature = "mock")]
    #[test]
    fn a_sensor_is_picked_from_the_list() {
        use egui::accesskit::Role;

        let mut window = crate::testing::Opening::default()
            .page("rules/profiles-and-curves")
            .size(1240.0, 1800.0)
            .open();
        let _ = window.answer_from_mock();
        let speech = window.state.speech;
        // The source's section opened under the graph (ADR-0275), then its
        // field, a search typed, and the option under the list's group
        // heading.
        on_the_page::unfold(&mut window, speech.source());
        window.press(Role::EditableComboBox, speech.sensor_label());
        window.type_text("systin");
        window.run(1);
        let option = window
            .find_all(Role::ListBoxOption)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("an option: {:#?}", window.spoken()));
        window.press_at(option.rect.center());
        let curve = window
            .state
            .curve_editor
            .curves
            .curve()
            .cloned()
            .expect("a curve");
        assert_eq!(parameters::sensor_of(&curve), Some("lpc/nct6779d/temp/1"));
    }

    /// The mix curves that take the curve on
    /// the workbench are named under its settings, each a way there.
    #[cfg(feature = "mock")]
    #[test]
    fn the_mixes_taking_a_curve_are_each_a_way_there() {
        use egui::accesskit::Role;

        let mut window = crate::testing::Opening::default()
            .page("rules/profiles-and-curves")
            .size(1240.0, 1800.0)
            .open();
        let _ = window.answer_from_mock();
        chosen(&mut window.state, "gpu-air");
        window.run(2);
        let mixes: Vec<String> = mixes_taking(window.state.curve_editor.curves.draft(), "gpu-air")
            .iter()
            .map(|mix| mix.name().to_owned())
            .collect();
        assert_eq!(mixes, ["Gehäuse oder Grafik"]);
        // The link after "Kombiniert in", at the end of the settings under
        // the graph: a button of the mix's name that no fans describe, as
        // the mix's card is.
        let link = window
            .find_all(Role::Button)
            .into_iter()
            .find(|each| each.name == mixes[0] && each.description.is_none())
            .unwrap_or_else(|| panic!("the link: {:#?}", window.spoken()));
        let card = window
            .find_all(Role::Button)
            .into_iter()
            .find(|each| each.name == mixes[0] && each.description.is_some())
            .expect("the mix's card");
        assert!(link.rect.min.x > card.rect.max.x);
        window.press_at(link.rect.center());
        assert_eq!(
            window.state.curve_editor.curves.chosen.as_deref(),
            Some("case-or-gpu")
        );
    }

    /// A store that sent the last fan of the
    /// curve back to the board is a move in the running profile: heard, so
    /// the question after it stands - the general one, since the curve
    /// drives nothing any more - and no receipt of a change heard nowhere.
    #[test]
    fn a_store_that_hands_the_last_fan_back_is_not_called_idle() {
        let mut editor = opened_on("cpu");
        editor.curves.release("quiet", "fan/1", 1.0);
        let speech = crate::words::Speech::new(crate::words::locale::Locale::restore(
            Some("de"),
            None,
            "de-DE",
        ));
        let mut requests = crate::requests::Requests::default();
        let mut toasts = Toasts::default();
        assert!(editor.curves.apply(false, &mut requests));
        editor.answered(
            Reply::CurvesStored,
            &Ok(serde_json::json!({ "revision": 2 })),
            &mut toasts,
            2.0,
            &*speech,
        );
        assert!(editor.confirming);
        assert_eq!(editor.kept, None);
        assert_eq!(toasts.receipts().count(), 0);
    }
    /// The real page against the made-up service at 1240 by 1200, driven
    /// through egui's own input.
    /// The window the page is drawn in: tall enough for the curve's
    /// settings under its graph and its table (ADR-0275).
    #[cfg(feature = "mock")]
    const PAGE_SIZE: egui::Vec2 = vec2(1240.0, 1800.0);

    #[cfg(feature = "mock")]
    struct Page {
        ctx: egui::Context,
        model: Model,
        state: State,
        time: f64,
    }

    #[cfg(feature = "mock")]
    impl Page {
        fn open() -> Self {
            use crate::mock::address::Address;
            let speech = crate::words::Speech::new(crate::words::locale::Locale::restore(
                Some("de"),
                None,
                "de-DE",
            ));
            let model =
                crate::mock::model_at("2026-10-12T07:06:00Z", 5, 100, Address::PLAIN, &*speech)
                    .unwrap_or_else(|| panic!("the made-up service answers"));
            let mut state = State::from_preferences(&crate::preferences::Preferences {
                last_page: Some("#/rules/profiles-and-curves".to_owned()),
                ..crate::preferences::Preferences::default()
            });
            state.speech = speech;
            let ctx = egui::Context::default();
            look::apply(&ctx, true);
            let mut page = Self {
                ctx,
                model,
                state,
                time: 1.0,
            };
            page.frame(Vec::new());
            page.frame(Vec::new());
            page
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, PAGE_SIZE)),
                time: Some(self.time),
                events,
                ..egui::RawInput::default()
            };
            self.time += 0.1;
            let (model, state) = (&self.model, &mut self.state);
            let mut output = self.ctx.run_ui(input, |ui| {
                crate::app::content(ui, model, state, crate::shell::Window::default());
            });
            output.textures_delta.clear();
        }

        /// A press and its release at `at`, as a pointer makes them.
        fn press(&mut self, x: f32, y: f32) {
            use egui::{Event, Modifiers, PointerButton, Pos2};
            let at = Pos2::new(x, y);
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![button(true)]);
            self.frame(vec![button(false)]);
            self.frame(Vec::new());
        }

        fn typed(&mut self, text: &str) {
            self.frame(vec![egui::Event::Text(text.to_owned())]);
        }

        /// What a screen reader is given in a frame: each node that is
        /// read, its role, its name and its box.
        fn read(&mut self) -> Vec<crate::shell::access::tests::Read> {
            self.time += 0.1;
            crate::shell::access::tests::window_read(
                &self.ctx,
                &self.model,
                &mut self.state,
                self.time,
                PAGE_SIZE,
            )
        }

        /// The middle of the control a screen reader is told of by `role`
        /// and `name` - by its role alone where `name` is empty -, the first
        /// where several are.
        fn spot(&mut self, role: egui::accesskit::Role, name: &str) -> (f32, f32) {
            let read = self.read();
            let found = read
                .iter()
                .find(|(each, said, _)| *each == role && (name.is_empty() || said == name))
                .and_then(|(_, _, rect)| *rect)
                .unwrap_or_else(|| panic!("no {role:?} {name:?} in {read:#?}"));
            #[expect(clippy::cast_possible_truncation, reason = "a window's coordinates")]
            let middle = (
                f64::midpoint(found.x0, found.x1) as f32,
                f64::midpoint(found.y0, found.y1) as f32,
            );
            middle
        }

        /// A press in the middle of the control of `role` and `name`.
        fn press_named(&mut self, role: egui::accesskit::Role, name: &str) {
            let (x, y) = self.spot(role, name);
            self.press(x, y);
        }

        fn key(&mut self, key: Key) {
            self.frame(vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]);
            self.frame(Vec::new());
        }

        fn assignments(
            &self,
            profile: &str,
        ) -> std::collections::BTreeMap<String, hwcockpit_config::Mode> {
            self.state
                .curve_editor
                .curves
                .draft()
                .and_then(|draft| draft.profiles.iter().find(|each| each.id == profile))
                .map(|profile| profile.assignments.clone())
                .unwrap_or_default()
        }
    }

    /// The surface is described by what runs now and its points by the keys
    /// that move them.
    #[cfg(feature = "mock")]
    #[test]
    fn the_surface_says_what_runs_now_and_a_point_its_keys() {
        use egui_kittest::kittest::{AccessKitNode, State as Tree};
        fn walk(node: &AccessKitNode<'_>, into: &mut Vec<(egui::Role, Option<String>)>) {
            for child in node.children() {
                into.push((child.role(), child.description()));
                walk(&child, into);
            }
        }
        let mut page = Page::open();
        page.ctx.enable_accesskit();
        page.frame(Vec::new());
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1240.0, 1200.0))),
            time: Some(page.time),
            ..egui::RawInput::default()
        };
        let (model, state) = (&page.model, &mut page.state);
        let mut output = page.ctx.run_ui(input, |ui| {
            crate::app::content(ui, model, state, crate::shell::Window::default());
        });
        output.textures_delta.clear();
        let tree = Tree::new(output.platform_output.accesskit_update.expect("a tree"));
        let mut nodes = Vec::new();
        walk(&tree.root(), &mut nodes);
        let keys = page
            .state
            .speech
            .curve_point_keys(false, curve_plot::BIG_STEP);
        assert!(
            nodes
                .iter()
                .any(|(role, said)| *role == egui::Role::Slider && said.as_deref() == Some(&*keys)),
            "{nodes:#?}"
        );
        assert!(
            nodes
                .iter()
                .any(|(role, said)| *role == egui::Role::Application
                    && said
                        .as_deref()
                        .is_some_and(|said| said.starts_with("Betriebspunkt bei "))),
            "{nodes:#?}"
        );
    }

    /// The configuration that could not be read: the page says so as an
    /// alert, with why, and "Neu laden" asks once more; while that is out it
    /// is loading, and a refusal of it is said in its place.
    #[cfg(feature = "mock")]
    #[test]
    fn a_configuration_that_could_not_be_read_is_said_and_asked_for_again() {
        use crate::bridge::{Failure, FailureCode};
        use egui::accesskit::Role;
        let mut page = Page::open();
        if let Some(profiles) = page.model.profiles.as_mut() {
            profiles.stored = None;
        }
        page.model.unread = Some(Failure::of(FailureCode::Unauthorized));
        page.state.curve_editor = CurveEditor::default();
        page.frame(Vec::new());
        let read = page.read();
        let said = "Die Konfiguration ließ sich nicht laden. Zum Lesen fehlt das nötige Recht.";
        assert!(
            read.iter()
                .any(|(role, name, _)| *role == Role::Alert && name.contains(said)),
            "{read:#?}"
        );
        let (_, _, Some(button)) = read
            .iter()
            .find(|(role, name, _)| *role == Role::Button && name == "Neu laden")
            .cloned()
            .unwrap_or_else(|| panic!("the button, in {read:#?}"))
        else {
            panic!("the button's box");
        };
        let _ = page.state.requests.take();
        #[expect(clippy::cast_possible_truncation, reason = "a point on the screen")]
        page.press(
            f64::midpoint(button.x0, button.x1) as f32,
            f64::midpoint(button.y0, button.y1) as f32,
        );
        let asked = page.state.requests.take();
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].method, "config.get");
        assert_eq!(asked[0].reply, Reply::CurvesReloaded);
        assert!(page.state.curve_editor.reloading);
        assert!(
            !page.read().iter().any(|(role, _, _)| *role == Role::Alert),
            "loading while it is out"
        );
        page.state.answered(
            Reply::CurvesReloaded,
            &Err(Failure::of(FailureCode::Timeout)),
        );
        assert!(
            page.read()
                .iter()
                .any(|(role, name, _)| *role == Role::Alert
                    && name.contains(
                        "Die Konfiguration ließ sich nicht laden. Der Dienst hat nicht geantwortet."
                    ))
        );
    }

    /// "Lüfter dieser Kurve", the first section under the curve's graph
    /// and its table (ADR-0275): "+" offers every
    /// output the curve does not drive, two ticked and "Hinzufügen" put on it
    /// in one step - the one that followed another curve moved from it -; the
    /// bin hands one back to the board, Ctrl+Z puts it back, and the fans go
    /// out with `config.put`. Each found by what a screen reader is told of
    /// it.
    #[cfg(feature = "mock")]
    #[test]
    fn fans_are_put_on_a_curve_and_handed_back_through_the_page() {
        use egui::accesskit::Role;
        const REAR: &str = "lpc/nct6779d/control/2";
        const FIFTH: &str = "lpc/nct6779d/control/4";
        const CARD: &str = "gpu/nvidia/0/cooler/0";
        let mut page = Page::open();
        assert_eq!(
            page.state.curve_editor.curves.chosen.as_deref(),
            Some("setup-leise-cpu")
        );
        let speech = page.state.speech;
        let name = |page: &Page, control: &str| control_name(&page.model, control);
        page.press_named(Role::Button, speech.add_fans());
        // "Gehäuse hinten", then "Fan 5 output"; the card's fan is only
        // read and takes no tick.
        let (rear, fifth, card) = (name(&page, REAR), name(&page, FIFTH), name(&page, CARD));
        page.press_named(Role::CheckBox, &rear);
        page.press_named(Role::CheckBox, &fifth);
        page.press_named(Role::CheckBox, &card);
        page.press_named(Role::Button, speech.add_word());
        let quiet = page.assignments("leise");
        let follows = |id: &str| matches!(quiet.get(id), Some(hwcockpit_config::Mode::Curve { curve }) if curve == "setup-leise-cpu");
        assert!(follows(REAR) && follows(FIFTH), "{quiet:?}");
        assert!(!quiet.contains_key(CARD));
        assert_eq!(page.state.curve_editor.curves.changes(), 2);
        assert_eq!(
            page.state
                .curve_editor
                .curves
                .undo_step()
                .map(|step| step.what),
            Some(crate::curves::steps::What::Assigned)
        );
        // The bin of "Gehäuse hinten", the second fan: back to the board.
        page.press_named(Role::Button, &speech.release_fan(&rear, REAR));

        assert_eq!(
            page.assignments("leise").get(REAR),
            Some(&hwcockpit_config::Mode::Auto)
        );
        page.frame(vec![
            egui::Event::ModifiersChanged(egui::Modifiers::COMMAND),
            egui::Event::Key {
                key: Key::Z,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            },
        ]);
        page.frame(vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
        assert!(matches!(
            page.assignments("leise").get(REAR),
            Some(hwcockpit_config::Mode::Curve { curve }) if curve == "setup-leise-cpu"
        ));
        let sent = put_back(&mut page.state.curve_editor);
        let leise = sent
            .profiles
            .iter()
            .find(|each| each.id == "leise")
            .expect("sent");
        assert!(matches!(
            leise.assignments.get(FIFTH),
            Some(hwcockpit_config::Mode::Curve { curve }) if curve == "setup-leise-cpu"
        ));
    }

    /// "Neuer Sensor", the last card under the custom sensors' (ADR-0275), a
    /// name typed into the field that took the keyboard, Enter - the sensor
    /// made under the identifier of its name and put on the workbench; its
    /// window typed into its field; a curve put on it reads it as the window
    /// works it out (ADR-0111); and all of it goes out with `config.put`. Then
    /// a second one, taken out by "Sensor löschen". Each found by what a screen
    /// reader is told of it.
    #[cfg(feature = "mock")]
    #[test]
    fn a_custom_sensor_is_made_followed_and_taken_out_through_the_page() {
        use egui::accesskit::Role;
        let mut page = Page::open();
        let speech = page.state.speech;
        page.press_named(Role::Button, speech.new_sensor());
        page.typed("Zeitmittel");
        page.key(Key::Enter);
        let curves = &page.state.curve_editor.curves;
        assert_eq!(curves.chosen_sensor.as_deref(), Some("custom/zeitmittel"));
        assert!(curves.pending("custom/zeitmittel"));
        // The window, the form's one number field: typed, taken on Enter.
        page.press_named(Role::SpinButton, "");
        page.frame(vec![egui::Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }]);
        page.typed("30");
        page.key(Key::Enter);
        let sensor = page
            .state
            .curve_editor
            .curves
            .custom_sensor()
            .cloned()
            .expect("on the workbench");
        assert!(
            matches!(&sensor, hwcockpit_config::CustomSensor::TimeAverage { window_s, .. } if (*window_s - 30.0).abs() < f32::EPSILON),
            "{sensor:?}"
        );
        // A curve that follows it reads it as the window works it out.
        chosen(&mut page.state, "setup-leise-case");
        let curve = page
            .state
            .curve_editor
            .curves
            .curve()
            .cloned()
            .expect("a curve");
        let followed = parameters::with_sensor(&curve, "custom/zeitmittel").expect("a graph");
        let now = page.state.now;
        page.state.curve_editor.curves.replace(followed, false, now);
        page.frame(Vec::new());
        let computed = computed_of(&page.state.curve_editor, &page.model).expect("worked out");
        assert!(computed.value > 0.0);
        let sent = put_back(&mut page.state.curve_editor);
        assert!(
            sent.sensors
                .custom
                .iter()
                .any(|each| each.id() == "custom/zeitmittel")
        );
        assert_eq!(
            sent.curves
                .iter()
                .find(|each| each.id() == "setup-leise-case")
                .and_then(CurveDef::sensor),
            Some("custom/zeitmittel")
        );

        // A second one, read by nothing, taken out.
        let mut page = Page::open();
        page.press_named(Role::Button, speech.new_sensor());
        page.typed("Weg");
        page.key(Key::Enter);
        assert_eq!(
            page.state.curve_editor.curves.chosen_sensor.as_deref(),
            Some("custom/weg")
        );
        // Under the dash and the tag of a sensor not applied yet.
        page.press_named(Role::Button, speech.delete_sensor());
        let curves = &page.state.curve_editor.curves;
        assert!(
            curves
                .custom_sensors()
                .iter()
                .all(|each| each.id() != "custom/weg")
        );
        assert_eq!(curves.chosen_sensor, None);
        assert!(!curves.dirty());
    }

    #[cfg(feature = "mock")]
    impl Page {
        /// A key with modifiers, and a frame after it.
        fn chord(&mut self, key: Key, modifiers: egui::Modifiers) {
            self.frame(vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }]);
            self.frame(Vec::new());
        }

        /// A press and its release at `at` within one frame each, twice
        /// in a row: a double click.
        fn double(&mut self, x: f32, y: f32) {
            use egui::{Event, Modifiers, PointerButton, Pos2};
            let at = Pos2::new(x, y);
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![button(true), button(false)]);
            self.frame(vec![button(true), button(false)]);
            self.frame(Vec::new());
        }

        fn names(&self, profile: &str) -> Vec<String> {
            curves_in(self.state.curve_editor.curves.draft(), Some(profile))
                .iter()
                .map(|curve| curve.name().to_owned())
                .collect()
        }

        fn name_field_has_keyboard(&self) -> bool {
            let field = curve_head::name_field(Id::NULL.with("curve editor").with("head"));
            self.ctx.memory(|memory| memory.has_focus(field))
        }
    }

    /// The curves of the profile shown: the first curve's "⋯" pressed,
    /// "Duplizieren" - the copy beside it under "Kopie von …", on the workbench
    /// with its name field taking the keyboard -; then by the keys, the down
    /// arrow to the first entry, End to "Löschen …" and Enter: the question,
    /// Tab to "Löschen" and Enter - the curve gone, its fan handed back to the
    /// board, Ctrl+Z bringing it back. The menu "⋯" is the first card's
    /// (ADR-0275), each found by what a screen reader is told of it.
    #[cfg(feature = "mock")]
    #[test]
    fn a_curve_is_duplicated_and_deleted_through_its_menu() {
        use egui::accesskit::Role;
        let mut page = Page::open();
        let first = page.names("leise");
        let speech = page.state.speech;
        let menu = speech.curve_menu(&first[0]);
        page.press_named(Role::Button, &menu);
        assert!(matches!(
            page.state.curve_editor.menu,
            Some((MenuOf::Row(_), _))
        ));
        page.press_named(Role::MenuItem, speech.duplicate_curve());
        assert_eq!(page.state.curve_editor.menu, None);
        let copy = format!("Kopie von {}", first[0]);
        let names = page.names("leise");
        assert_eq!(names[1], copy);
        assert_eq!(
            page.state.curve_editor.curves.curve().map(CurveDef::name),
            Some(copy.as_str())
        );
        for _ in 0..4 {
            page.frame(Vec::new());
        }
        assert!(page.name_field_has_keyboard());

        // By the keys, on the first curve.
        let mut page = Page::open();
        let controlled = page.state.curve_editor.curves.follows("setup-leise-cpu");
        assert_ne!(controlled.len(), 0);
        page.press_named(Role::Button, &menu);
        page.key(Key::ArrowDown);
        assert_eq!(
            page.state
                .curve_editor
                .menu
                .as_ref()
                .and_then(|(_, menu)| menu.highlighted),
            Some(0)
        );
        page.key(Key::End);
        page.key(Key::Enter);
        assert_eq!(page.state.curve_editor.menu, None);
        assert_eq!(
            page.state
                .curve_editor
                .deleting_curve
                .as_ref()
                .map(CurveDef::id),
            Some("setup-leise-cpu")
        );
        page.key(Key::Tab);
        page.key(Key::Enter);
        assert_eq!(page.state.curve_editor.deleting_curve, None);
        assert!(page.state.curve_editor.curves.draft().is_some_and(|draft| {
            draft
                .curves
                .iter()
                .all(|curve| curve.id() != "setup-leise-cpu")
        }));
        assert_eq!(
            page.assignments("leise").get(&controlled[0]),
            Some(&hwcockpit_config::Mode::Auto)
        );
        // The neighbour's name field takes the keyboard, and keeps Ctrl+Z
        // for its own text: taken off it first.
        for _ in 0..4 {
            page.frame(Vec::new());
        }
        assert!(page.name_field_has_keyboard());
        page.ctx.memory_mut(|memory| {
            if let Some(focused) = memory.focused() {
                memory.surrender_focus(focused);
            }
        });
        page.frame(vec![egui::Event::ModifiersChanged(
            egui::Modifiers::COMMAND,
        )]);
        page.chord(Key::Z, egui::Modifiers::COMMAND);
        page.frame(vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
        assert!(!page.state.curve_editor.curves.dirty());
    }

    /// The profiles as tabs: "+ Profil",
    /// a name typed into the field that took the keyboard, Enter - the
    /// profile made as a copy of the running one with copies of its curves,
    /// and shown; "Ausgewogen" renamed by a double click in its tab, its
    /// identifier kept; its menu's "Aktivieren" asking the service. Where
    /// they stand: "+ Profil" at 547.78 by 68.39, the tab
    /// "Ausgewogen" from 324.42, its "⋯" at 420.70 by 71.53 and its menu's
    /// first entry from 105.
    #[cfg(feature = "mock")]
    #[test]
    fn a_profile_is_made_renamed_and_activated_through_the_tabs() {
        let mut page = Page::open();
        let running = page.names("leise");
        page.press(583.0, 83.0);
        assert!(page.state.curve_editor.making.is_some());
        page.frame(Vec::new());
        page.typed("Abend");
        page.key(Key::Enter);
        assert_eq!(page.state.curve_editor.making, None);
        assert_eq!(page.names("abend"), running);
        assert_eq!(
            page.state
                .curve_editor
                .curves
                .curve()
                .map(CurveDef::profile),
            Some("abend")
        );
        assert_eq!(
            page.state
                .curve_editor
                .curves
                .undo_step()
                .map(|step| step.what),
            Some(crate::curves::steps::What::ProfileAdded)
        );

        // Renamed in its tab: the name selected, typed over, Enter.
        let mut page = Page::open();
        page.double(370.0, 83.0);
        assert!(page.state.curve_editor.tabs.renaming.is_some());
        page.typed("Ruhe");
        page.key(Key::Enter);
        let renamed = page
            .state
            .curve_editor
            .curves
            .draft()
            .and_then(|draft| draft.profiles.iter().find(|each| each.id == "ausgewogen"))
            .map(|profile| profile.name.clone());
        assert_eq!(renamed.as_deref(), Some("Ruhe"));

        // "Aktivieren" in its menu.
        let mut page = Page::open();
        let _ = page.state.requests.take();
        page.press(432.7, 83.5);
        assert!(matches!(
            page.state.curve_editor.menu,
            Some((MenuOf::Tab(ref profile), _)) if profile == "ausgewogen"
        ));
        page.press(500.0, 120.0);
        let asked = page.state.requests.take();
        assert!(
            asked
                .iter()
                .any(|each| each.method == "profiles.activate"
                    && each.params["profile"] == "ausgewogen"),
            "{asked:?}"
        );
    }

    /// What the page holds rather than what is pressed on it, on the tests' window
    /// (`testing.rs`) against the made-up machine.
    #[cfg(feature = "mock")]
    mod in_the_window {
        use egui::accesskit::Role;

        use super::*;
        use crate::testing::{Opening, Window};

        const PAGE: &str = "rules/profiles-and-curves";

        fn editor() -> Window {
            Opening::default().page(PAGE).size(1240.0, 1200.0).open()
        }

        /// The page's top headings.
        fn headings(window: &Window) -> Vec<String> {
            window
                .find_all(Role::Heading)
                .into_iter()
                .filter(|heading| heading.level == Some(1))
                .map(|heading| heading.name)
                .collect()
        }

        fn page_name(window: &Window) -> String {
            crate::shell::route::Page::Curves
                .mark(&*window.state.speech, 1)
                .1
        }

        /// The editor before it has read anything, the bridge's read gone.
        fn unread(window: &mut Window) -> Option<crate::bridge::Stored> {
            window.state.curve_editor = CurveEditor::default();
            window
                .model
                .profiles
                .as_mut()
                .and_then(|profiles| profiles.stored.take())
        }

        /// "says there is no connection, rather than loading for ever"; and
        /// "asks again by itself when the connection comes back": the bridge
        /// reads the configuration again as it connects
        /// (`STORES_A_CONFIGURATION` in `bridge.rs`), and the page takes it.
        #[test]
        fn says_there_is_no_connection_and_takes_the_configuration_when_it_comes_back() {
            let mut window = editor();
            let stored = unread(&mut window);
            window.model.connected = false;
            window.run(2);
            let speech = window.state.speech;
            let texts = window.texts();
            assert!(
                texts.iter().any(|text| text == speech.no_config_offline()),
                "{texts:?}"
            );
            assert!(
                !texts.iter().any(|text| text == speech.loading()),
                "{texts:?}"
            );

            window.model.connected = true;
            if let Some(profiles) = window.model.profiles.as_mut() {
                profiles.stored = stored;
            }
            window.run(2);
            assert!(window.state.curve_editor.curves.ready());
            assert!(
                !window
                    .texts()
                    .iter()
                    .any(|text| text == speech.no_config_offline())
            );
        }

        /// "is the page's name while there is no configuration".
        #[test]
        fn is_the_page_s_name_while_there_is_no_configuration() {
            let mut window = editor();
            unread(&mut window);
            window.model.unread = Some(crate::bridge::Failure::of(
                crate::bridge::FailureCode::Unauthorized,
            ));
            window.run(2);
            assert!(!window.state.curve_editor.curves.ready());
            assert_eq!(headings(&window), [page_name(&window)]);
        }

        /// "is the curve's name, once, with a curve on the workbench".
        #[test]
        fn is_the_curve_s_name_once_with_a_curve_on_the_workbench() {
            let mut window = editor();
            chosen(&mut window.state, "fixed-45-leise");
            window.run(2);
            assert_eq!(headings(&window), ["Fest 45 %"]);
        }

        /// "is the page's name where there is no curve yet": an empty profile
        /// shown.
        #[test]
        fn is_the_page_s_name_where_there_is_no_curve_yet() {
            let mut window = editor();
            let now = window.state.now;
            let empty = window
                .state
                .curve_editor
                .curves
                .add_profile("Leer", None, now)
                .expect("a profile");
            show_profile(&mut window.state.curve_editor, &empty);
            window.run(2);
            assert_eq!(window.state.curve_editor.curves.chosen, None);
            assert_eq!(headings(&window), [page_name(&window)]);
        }

        /// "keeps a curve chosen before the page opened": chosen on another
        /// page, as the command palette does it, then the page.
        #[test]
        fn keeps_a_curve_chosen_before_the_page_opened() {
            let mut window = Opening::default().size(1240.0, 1200.0).open();
            window
                .state
                .curve_editor
                .curves
                .choose(Some("gpu-air".to_owned()));
            let name = page_name(&window);
            window.press(Role::Link, &name);
            window.run(2);
            assert_eq!(
                window.state.curve_editor.curves.chosen.as_deref(),
                Some("gpu-air")
            );
            assert_eq!(headings(&window), ["Grafikkarte · Abluft"]);
        }

        /// "does not hand a curve back to a workbench somebody cleared".
        #[test]
        fn does_not_hand_a_curve_back_to_a_workbench_somebody_cleared() {
            let mut window = editor();
            window.state.curve_editor.curves.choose(None);
            window.run(2);
            let now = window.state.now;
            window
                .state
                .curve_editor
                .curves
                .rename("setup-leise-cpu", "Ganz leise", now);
            window.run(2);
            assert_eq!(window.state.curve_editor.curves.chosen, None);
            assert_eq!(headings(&window), [page_name(&window)]);
        }

        /// "sends nothing and changes nothing in the draft while choosing":
        /// the output a curve is previewed against chosen three times, and
        /// more than the check's wait after it nothing asked.
        #[test]
        fn sends_nothing_and_changes_nothing_in_the_draft_while_choosing() {
            let mut window = editor();
            chosen(&mut window.state, "steady-35");
            window.run(2);
            window.answer_from_mock();
            let _ = window.asked();
            let controls: Vec<String> = controls_of(&window.model)
                .iter()
                .map(|control| control.id.clone())
                .collect();
            for control in [controls[1].as_str(), controls[2].as_str(), ""] {
                window
                    .state
                    .curve_editor
                    .previews
                    .choose("steady-35", control);
                window.run(1);
            }
            let until = window.time() + 0.6;
            window.run_to(until);
            let asked: Vec<&str> = window
                .asked()
                .iter()
                .map(|request| request.method)
                .filter(|method| method.starts_with("config."))
                .collect();
            assert_eq!(asked, Vec::<&str>::new());
            assert!(!window.state.curve_editor.curves.dirty());
        }
    }

    /// Beside the editor from 900 px of page the cards take two fifths of it,
    /// two of 180 to 300 px a row; below it the editor stands under them, both
    /// as wide as the page (ADR-0275). The window opens on 977 px of page.
    #[test]
    fn the_cards_take_two_fifths_beside_the_editor_from_900_px_of_page_and_stand_over_it_below() {
        let opening = areas(232.0, 977.0);
        assert!(opening.beside);
        assert!((opening.cards.1 - 390.8).abs() < 0.01, "{opening:?}");
        assert!((opening.editor.0 - (232.0 + 390.8 + look::GAP)).abs() < 0.01);
        assert!((opening.editor.1 - 574.2).abs() < 0.01, "{opening:?}");
        let least = areas(232.0, 900.0);
        assert!(least.beside);
        assert!((least.cards.1 - 368.0).abs() < 0.01, "{least:?}");
        let widest = areas(0.0, look::PAGE_WIDTH_WIDE);
        assert!((widest.cards.1 - 608.0).abs() < 0.01, "{widest:?}");
        assert!((widest.editor.1 - 980.0).abs() < 0.01, "{widest:?}");
        let narrow = areas(232.0, 899.0);
        assert!(!narrow.beside);
        assert_eq!(narrow.cards, (232.0, 899.0));
        assert_eq!(narrow.editor, (232.0, 899.0));
    }

    /// The cards beside the editor and the curve's settings folding under
    /// its graph (ADR-0275), on the made-up machine, whose running profile
    /// "Leise" holds seven curves and one custom sensor.
    #[cfg(feature = "mock")]
    mod cards_beside_the_editor {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;

        use super::*;
        use crate::testing::{Opening, Widget, Window};

        const PAGE: &str = "rules/profiles-and-curves";

        fn editor_at(width: f32, height: f32) -> Window {
            let mut window = Opening::default().page(PAGE).size(width, height).open();
            let _ = window.answer_from_mock();
            window.run(2);
            window
        }

        /// The cards of the curves, in the order drawn: each a button
        /// described by the sentence of its fans.
        fn cards(window: &Window) -> Vec<Widget> {
            let editor = &window.state.curve_editor;
            let names: Vec<String> = curves_in(
                editor.curves.draft(),
                editor
                    .curves
                    .curve()
                    .map(CurveDef::profile)
                    .or(editor.picked.as_deref())
                    .or(Some("leise")),
            )
            .iter()
            .map(|curve| curve.name().to_owned())
            .collect();
            names
                .iter()
                .filter_map(|name| {
                    window
                        .find_all(Role::Button)
                        .into_iter()
                        .find(|widget| widget.name == *name && widget.description.is_some())
                })
                .collect()
        }

        /// How many columns the cards stand in: their left edges, a point
        /// apart at least.
        fn columns_of(cards: &[Widget]) -> usize {
            let mut lefts: Vec<f32> = cards.iter().map(|card| card.rect.min.x).collect();
            lefts.sort_by(f32::total_cmp);
            lefts.dedup_by(|a, b| (*a - *b).abs() < 1.0);
            lefts.len()
        }

        /// The plot of the curve on the workbench.
        fn plot(window: &Window) -> Widget {
            window
                .find_all(Role::Application)
                .into_iter()
                .next()
                .unwrap_or_else(|| panic!("the plot: {:#?}", window.spoken()))
        }

        /// A section's band, the button that folds it.
        fn fold(window: &Window, heading: &str) -> Widget {
            window.find(Role::Button, heading)
        }

        fn open(window: &Window, heading: &str) -> bool {
            fold(window, heading).expanded == Some(true)
        }

        /// The editor stands beside the cards - the plot right of every
        /// card -, and under its graph and its table of points the curve's
        /// settings, "Lüfter dieser Kurve" first, as wide as the table.
        #[test]
        fn the_editor_stands_beside_the_cards_and_its_settings_under_its_table() {
            let window = editor_at(1240.0, 1400.0);
            let speech = window.state.speech;
            let cards = cards(&window);
            assert_eq!(cards.len(), 7, "{:#?}", window.spoken());
            let plot = plot(&window);
            assert!(cards.iter().all(|card| card.rect.max.x < plot.rect.min.x));
            // Two columns of cards.
            assert_eq!(columns_of(&cards), 2, "{cards:#?}");
            let table = window.find(Role::Table, speech.points_heading());
            let fans = fold(&window, speech.fans_of_curve());
            assert!(table.rect.min.y > plot.rect.max.y);
            assert!(fans.rect.min.y > table.rect.max.y, "{table:?} {fans:?}");
            assert!(
                (fans.rect.min.x - table.rect.min.x).abs() < 2.0,
                "{table:?} {fans:?}"
            );
            // In today's order, each band under the one before.
            let order = [
                speech.fans_of_curve(),
                speech.curve_kind("graph"),
                speech.source(),
                speech.behaviour(),
                speech.limits(),
                speech.right_now_heading(),
            ];
            let tops: Vec<f32> = order
                .iter()
                .map(|heading| fold(&window, heading).rect.min.y)
                .collect();
            assert!(tops.windows(2).all(|pair| pair[0] < pair[1]), "{tops:?}");
        }

        /// The page opens on the running profile's first curve, its card marked
        /// and its editor open.
        #[test]
        fn the_page_opens_on_the_first_curve_with_its_editor_open() {
            let window = editor_at(1240.0, 760.0);
            let editor = &window.state.curve_editor;
            let first = curves_in(editor.curves.draft(), Some("leise"))
                .first()
                .map(|curve| curve.id().to_owned());
            assert_eq!(editor.curves.chosen, first);
            let cards = cards(&window);
            assert!(cards.first().is_some_and(|card| card.current), "{cards:#?}");
            assert_eq!(cards.iter().filter(|card| card.current).count(), 1);
            assert!(
                window
                    .try_find(Role::Application, &plot(&window).name)
                    .is_some()
            );
        }

        /// "Lüfter dieser Kurve" and the kind's section start open, source,
        /// behaviour, limits and the operating point shut; a press on a band
        /// folds it, and so do Enter and Space on it; what is open stays so for
        /// the next curve and the next visit.
        #[test]
        fn the_sections_fold_by_pointer_and_keyboard_and_keep_their_state_for_another_curve() {
            let mut window = editor_at(1240.0, 1400.0);
            let speech = window.state.speech;
            assert!(open(&window, speech.fans_of_curve()));
            assert!(open(&window, speech.curve_kind("graph")));
            for shut in [
                speech.source(),
                speech.behaviour(),
                speech.limits(),
                speech.right_now_heading(),
            ] {
                assert!(!open(&window, shut), "{shut}");
            }
            let minimum =
                |window: &Window| window.texts().iter().any(|text| text == speech.minimum());
            assert!(!minimum(&window));

            // By the pointer.
            let at = fold(&window, speech.limits()).rect.center();
            window.press_at(at);
            assert!(open(&window, speech.limits()));
            assert!(minimum(&window), "{:?}", window.texts());

            // By the keyboard: Enter opens the source, Space shuts the fans,
            // and their "+" goes with them.
            window
                .get_by_role_and_label(Role::Button, speech.source())
                .focus();
            window.step();
            window.key(Key::Enter);
            window.run(1);
            assert!(open(&window, speech.source()));
            assert!(
                window
                    .texts()
                    .iter()
                    .any(|text| text == speech.sensor_label())
            );
            assert!(window.try_find(Role::Button, speech.add_fans()).is_some());
            window
                .get_by_role_and_label(Role::Button, speech.fans_of_curve())
                .focus();
            window.step();
            window.key(Key::Space);
            window.run(1);
            assert!(!open(&window, speech.fans_of_curve()));
            assert!(window.try_find(Role::Button, speech.add_fans()).is_none());

            // Another curve keeps what is open, per section.
            let linear = cards(&window)
                .into_iter()
                .find(|card| card.name == "Grafikkarte · Abluft")
                .expect("the linear curve's card");
            window.press_at(linear.rect.center());
            assert_eq!(
                window.state.curve_editor.curves.chosen.as_deref(),
                Some("gpu-air")
            );
            assert!(!open(&window, speech.fans_of_curve()));
            assert!(open(&window, speech.curve_kind("linear")));
            assert!(open(&window, speech.source()));
            assert!(!open(&window, speech.behaviour()));
            assert!(open(&window, speech.limits()));
            assert!(!open(&window, speech.right_now_heading()));

            // And so does another page and the way back.
            window.state.route.go(crate::shell::route::Page::Overview);
            window.run(2);
            window.state.route.go(crate::shell::route::Page::Curves);
            window.run(2);
            assert!(open(&window, speech.limits()));
            assert!(!open(&window, speech.fans_of_curve()));
        }

        /// "Lüfter dieser Kurve" under the graph puts a fan on the curve and
        /// hands it back, as the right column did.
        #[test]
        fn the_fans_of_the_curve_put_a_fan_on_and_take_it_off_from_under_the_graph() {
            const REAR: &str = "lpc/nct6779d/control/2";
            let mut window = editor_at(1240.0, 1400.0);
            let speech = window.state.speech;
            let rear = control_name(&window.model, REAR);
            window.press(Role::Button, speech.add_fans());
            window.press(Role::CheckBox, &rear);
            window.press(Role::Button, speech.add_word());
            let follows = |window: &Window| {
                window
                    .state
                    .curve_editor
                    .curves
                    .follows("setup-leise-cpu")
                    .contains(&REAR.to_owned())
            };
            assert!(follows(&window));
            let bin = speech.release_fan(&rear, REAR);
            assert!(window.find(Role::Button, &bin).rect.min.y > plot(&window).rect.max.y);
            window.press(Role::Button, &bin);
            assert!(!follows(&window));
        }

        /// Below 900 px of page the cards stand over the editor, in two columns
        /// at most, as wide as the page - in a window 960 px wide, whose side
        /// bar folds, 856 px of page -; from it, beside it.
        #[test]
        fn below_900_px_of_page_the_cards_stand_over_the_editor() {
            let mut window = editor_at(960.0, 2400.0);
            let over = cards(&window);
            assert_eq!(over.len(), 7);
            let surface = plot(&window);
            assert!(
                over.iter().all(|card| card.rect.max.y < surface.rect.min.y),
                "{over:#?} {surface:?}"
            );
            assert_eq!(columns_of(&over), 2, "{over:#?}");
            let left = over
                .iter()
                .map(|card| card.rect.min.x)
                .fold(f32::MAX, f32::min);
            let right = over.iter().map(|card| card.rect.max.x).fold(0.0, f32::max);
            assert!(surface.rect.max.x <= right + 1.0 && surface.rect.min.x >= left - 1.0);

            window.resize(1240.0, 2400.0);
            window.run(3);
            let beside = cards(&window);
            let surface = plot(&window);
            assert!(
                beside
                    .iter()
                    .all(|card| card.rect.max.x < surface.rect.min.x)
            );
        }

        /// An empty profile keeps its start page, in the editor's place beside
        /// the cards: "Noch keine Kurve angelegt." under "Kurven" and the
        /// custom sensors' cards on the left.
        #[test]
        fn an_empty_profile_shows_its_start_page_beside_the_cards() {
            let mut window = editor_at(1240.0, 1200.0);
            pictured(&mut window.state, Pictured::Empty("Leer"));
            window.run(2);
            let speech = window.state.speech;
            assert_eq!(cards(&window).len(), 0);
            let said = window
                .painted()
                .into_iter()
                .find(|(text, _)| text == speech.no_curves())
                .map_or_else(|| panic!("{:?}", window.texts()), |(_, rect)| rect);
            let offers = window.find(Role::Group, speech.new_from_template());
            let new_sensor = window.find(Role::Button, speech.new_sensor());
            assert!(said.max.x < offers.rect.min.x, "{said:?} {offers:?}");
            assert!(new_sensor.rect.max.x < offers.rect.min.x);
            assert!(new_sensor.rect.min.y > said.max.y);
            // The start page's offers make what they offer, as before.
            window.press(Role::Button, speech.template_name("leise"));
            assert!(window.state.curve_editor.curves.curve().is_some());
        }

        /// The hint over the hatched zone keeps clear of the operating
        /// point's marks and of its label, in German and in English, in the
        /// window as it opens and on the widest page, on the curve the
        /// pictures show (decided on 2026-11-21): its box meets neither the
        /// target's ring, the actual's dot nor a line of the label.
        #[test]
        fn the_hint_over_the_hatched_zone_keeps_clear_of_the_marks_and_the_label() {
            for (english, width) in [
                (false, 1240.0),
                (true, 1240.0),
                (false, 1900.0),
                (true, 1900.0),
            ] {
                let mut opening = Opening::default().page(PAGE).size(width, 1200.0);
                if english {
                    opening = opening.english();
                }
                let mut window = opening.open();
                let _ = window.answer_from_mock();
                window.run(2);
                let case = format!("{} at {width}", if english { "en" } else { "de" });
                let speech = window.state.speech;
                let accent = window.state.palette().accent;
                let surface = plot(&window).rect;
                let scale = surface.width() / curve_plot::WIDTH;
                let whole = speech.unreachable(30.0, false, "%");
                let lead = whole.split(" · ").next().unwrap_or_default().to_owned();
                let drawn: Vec<crate::testing::Drawn> = window
                    .drawn()
                    .into_iter()
                    .filter(|drawn| surface.contains(drawn.rect.center()))
                    .collect();
                let hint = drawn
                    .iter()
                    .find(|drawn| {
                        drawn
                            .text
                            .as_deref()
                            .is_some_and(|text| text.starts_with(&lead))
                    })
                    .unwrap_or_else(|| panic!("{case}: no hint {lead:?}"))
                    .rect;
                let label: Vec<Rect> = drawn
                    .iter()
                    .filter(|drawn| {
                        drawn.text.as_deref().is_some_and(|text| !text.is_empty())
                            && (drawn.size - 11.0 * scale).abs() < 0.05
                    })
                    .map(|drawn| drawn.rect)
                    .collect();
                let marks: Vec<Rect> = drawn
                    .iter()
                    .filter(|drawn| {
                        drawn.text.is_none()
                            && ((drawn.fill == Some(accent) && drawn.ink.is_none())
                                || (drawn.fill == Some(egui::Color32::TRANSPARENT)
                                    && drawn.ink == Some(accent)))
                    })
                    .map(|drawn| drawn.rect)
                    .collect();
                assert!(!label.is_empty(), "{case}: no label");
                assert!(!marks.is_empty(), "{case}: no marks");
                for other in label.iter().chain(&marks) {
                    assert!(
                        !hint.intersect(*other).is_positive(),
                        "{case}: the hint {hint:?} meets {other:?}"
                    );
                }
            }
        }

        /// The custom sensors' cards stand under the curves' in the same grid -
        /// the same left edge and width as a curve's card -; a press on one
        /// opens its workbench, and "Neuer Sensor" makes one.
        #[test]
        fn the_custom_sensors_cards_stand_under_the_curves_in_the_same_grid() {
            let mut window = editor_at(1240.0, 1400.0);
            let speech = window.state.speech;
            let cards = cards(&window);
            let sensor = window
                .find_all(Role::Button)
                .into_iter()
                .find(|each| each.name.contains("CPU gemittelt"))
                .unwrap_or_else(|| panic!("the custom sensor's card: {:#?}", window.spoken()));
            let first = cards.first().expect("a curve's card");
            let last = cards.last().expect("a curve's card");
            assert!((sensor.rect.min.x - first.rect.min.x).abs() < 0.5);
            assert!((sensor.rect.width() - first.rect.width()).abs() < 0.5);
            assert!(sensor.rect.min.y > last.rect.max.y);
            window.press_at(sensor.rect.center());
            assert_eq!(
                window.state.curve_editor.curves.chosen_sensor.as_deref(),
                Some("custom/cpu-avg")
            );
            assert_eq!(
                window.state.curve_editor.heading_of().as_deref(),
                Some("CPU gemittelt")
            );

            let new = window.find(Role::Button, speech.new_sensor());
            assert!((new.rect.width() - first.rect.width()).abs() < 0.5);
            window.press(Role::Button, speech.new_sensor());
            window.type_text("Wasser");
            window.key(Key::Enter);
            window.run(2);
            assert_eq!(
                window.state.curve_editor.heading_of().as_deref(),
                Some("Wasser")
            );
        }
    }

    /// The band of the hysteresis in the
    /// editor (ADR-0120), on the tests' window with a configuration of its
    /// own - a graph from 20 % at 30 °C to 50 % at 70 °C, 3 K of hysteresis,
    /// followed by the made-up machine's first output - and frames written
    /// by the test: the sensor at 48 °C, and what the frame says of the
    /// output and of the temperature its curve holds.
    #[cfg(feature = "mock")]
    mod held {
        use egui::accesskit::Role;

        use super::*;
        use crate::testing::{Opening, Window};

        /// The made-up processor's package temperature (`PACKAGE` of
        /// `mock/machine.rs`).
        const PACKAGE: &str = "cpu/0/temp/package";

        /// The curve, its second duty at `top`.
        fn a_curve(top: f32) -> CurveDef {
            serde_json::from_value(serde_json::json!({
                "type": "graph", "id": "c1", "name": "Prozessor", "profile": "p1",
                "sensor": PACKAGE,
                "points": [[30, 20], [70, top]],
                "hysteresis": { "celsius": 3, "ignore_at_limits": false }
            }))
            .expect("a graph")
        }

        /// The editor with that curve, followed by the first output.
        fn an_editor() -> Window {
            let mut window = Opening::default()
                .page("rules/profiles-and-curves")
                .size(1240.0, 1200.0)
                .open();
            let fan = controls_of(&window.model)[0].id.clone();
            let config = Config {
                curves: vec![a_curve(50.0)],
                profiles: serde_json::from_value(serde_json::json!([
                    { "id": "p1", "name": "Alltag",
                      "assignments": { fan: { "mode": "curve", "curve": "c1" } } }
                ]))
                .expect("a profile"),
                active_profile: Some("p1".to_owned()),
                revision: 3,
                ..Config::default()
            };
            let stored = hwcockpit_ipc::ConfigResult {
                revision: 3,
                config,
                withheld: Vec::new(),
                board: None,
            };
            if let Some(profiles) = window.model.profiles.as_mut() {
                profiles.stored = Some(crate::bridge::Stored(std::sync::Arc::new(stored)));
            }
            window.state.curve_editor = CurveEditor::default();
            window.run(2);
            window
                .state
                .curve_editor
                .curves
                .choose(Some("c1".to_owned()));
            window.run(1);
            window
        }

        /// One cycle: the sensor reads 48 °C, the output gets `duty` for
        /// `reason`, and the curve holds `held` where the frame says so.
        fn frame(window: &mut Window, duty: f32, reason: &str, held: Option<f64>) {
            let sensor = window
                .model
                .sensors
                .iter()
                .position(|sensor| sensor.id == PACKAGE)
                .expect("the processor's temperature");
            if let Some(now) = window.model.now.get_mut(sensor) {
                *now = Some(48.0);
            }
            if let Some(first) = window
                .model
                .controls
                .as_mut()
                .and_then(|controls| controls.first_mut())
            {
                *first = (Some(duty), reason.to_owned());
            }
            window.model.held = held.map(|held| [(0, held)].into()).unwrap_or_default();
            window.run(2);
        }

        /// What the surface is described by.
        fn described(window: &Window) -> String {
            window
                .find_all(Role::Application)
                .into_iter()
                .find_map(|surface| surface.description)
                .unwrap_or_default()
        }

        fn painted(window: &Window, text: &str) -> bool {
            window.texts().iter().any(|each| each == text)
        }

        fn band(window: &Window) -> String {
            window.state.speech.band_said(46.0, 43.0, 49.0, 1.0)
        }

        /// "draws the band and puts the marks at the temperature the frame
        /// says is held": the band from 43 to 49 °C, the target and the
        /// actual one mark at 46 °C's 32 %, the reading at 48 °C.
        #[test]
        fn draws_the_band_and_puts_the_marks_at_the_temperature_the_frame_says_is_held() {
            let mut window = an_editor();
            frame(&mut window, 32.0, "curve", Some(46.0));
            let speech = window.state.speech;
            assert!(
                described(&window).ends_with(&band(&window)),
                "{}",
                described(&window)
            );
            assert!(painted(
                &window,
                &speech.right_now(48.0, 32.0, plotting::SI_PERCENT)
            ));
        }

        /// "says hysteresis alone, and how far the reading may still move".
        #[test]
        fn says_hysteresis_alone_and_how_far_the_reading_may_still_move() {
            let mut window = an_editor();
            frame(&mut window, 32.0, "curve", Some(46.0));
            let speech = window.state.speech;
            assert!(painted(
                &window,
                &speech.right_now(48.0, 32.0, plotting::SI_PERCENT)
            ));
            assert_eq!(
                speech.hysteresis_holds(1.0),
                "Hysterese, noch 1 K bis zur Reaktion"
            );
            assert!(painted(&window, &speech.hysteresis_holds(1.0)));
            assert_eq!(
                described(&window),
                format!(
                    "{} {}",
                    speech.now_said(48.0, Some(32.0), Some(32.0), None, plotting::SI_PERCENT),
                    band(&window)
                )
            );
        }

        /// "names the band in the legend, and the target as the curve at the
        /// held temperature".
        #[test]
        fn names_the_band_in_the_legend_and_the_target_as_the_curve_at_the_held_temperature() {
            let mut window = an_editor();
            frame(&mut window, 32.0, "curve", Some(46.0));
            let speech = window.state.speech;
            assert!(painted(&window, speech.plot_target_held()));
            assert!(painted(&window, speech.plot_actual()));
            assert!(painted(&window, speech.plot_hysteresis_band()));
            assert!(!painted(&window, speech.plot_target()));
        }

        /// "says both causes where the fan is still on its way to the held
        /// duty".
        #[test]
        fn says_both_causes_where_the_fan_is_still_on_its_way_to_the_held_duty() {
            let mut window = an_editor();
            frame(&mut window, 45.0, "curve", Some(46.0));
            let speech = window.state.speech;
            assert!(painted(
                &window,
                &speech.right_now_apart(
                    48.0,
                    32.0,
                    Some(45.0),
                    speech.actual_held_and_ramps(),
                    plotting::SI_PERCENT
                )
            ));
            assert!(
                !window
                    .texts()
                    .iter()
                    .any(|text| text.starts_with("Hysterese, noch"))
            );
            assert!(described(&window).ends_with(&band(&window)));
        }

        /// "draws what it drew before for a frame that names nothing held".
        #[test]
        fn draws_what_it_drew_before_for_a_frame_that_names_nothing_held() {
            let mut window = an_editor();
            frame(&mut window, 32.0, "curve", Some(46.0));
            assert!(painted(&window, window.state.speech.plot_hysteresis_band()));
            frame(&mut window, 32.0, "curve", None);
            let speech = window.state.speech;
            assert!(!described(&window).contains(&band(&window)));
            assert!(painted(
                &window,
                &speech.right_now_apart(
                    48.0,
                    33.5,
                    Some(32.0),
                    speech.actual_lags(),
                    plotting::SI_PERCENT
                )
            ));
            assert!(
                !window
                    .texts()
                    .iter()
                    .any(|text| text.starts_with("Hysterese, noch"))
            );
            assert!(painted(&window, speech.plot_target()));
            assert!(!painted(&window, speech.plot_hysteresis_band()));
        }

        /// "draws no band while the draft is not what the service runs".
        #[test]
        fn draws_no_band_while_the_draft_is_not_what_the_service_runs() {
            let mut window = an_editor();
            frame(&mut window, 32.0, "curve", Some(46.0));
            let now = window.state.now;
            window
                .state
                .curve_editor
                .curves
                .replace(a_curve(90.0), false, now);
            window.run(2);
            let speech = window.state.speech;
            assert!(!described(&window).contains(&band(&window)));
            assert!(
                window
                    .texts()
                    .iter()
                    .any(|text| text.contains(speech.actual_unapplied())),
                "{:?}",
                window.texts()
            );
        }

        /// "draws no band while the output is not following its curve": a
        /// frame the service would not send, read as its reason says.
        #[test]
        fn draws_no_band_while_the_output_is_not_following_its_curve() {
            let mut window = an_editor();
            frame(&mut window, 100.0, "emergency", Some(46.0));
            let said = described(&window);
            assert!(!said.contains(&band(&window)), "{said}");
            let at_reading = window.state.speech.now_said(
                48.0,
                Some(33.5),
                Some(100.0),
                None,
                plotting::SI_PERCENT,
            );
            let (lead, _) = at_reading.split_once("100").unwrap_or_default();
            assert!(said.starts_with(lead), "{said} / {lead}");
        }
    }

    /// What is pressed on the page, each on the tests' window with a
    /// configuration and outputs of its own (`on_the_page`), as the fixtures
    /// below build them.
    #[cfg(feature = "mock")]
    mod pressed {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;
        use serde_json::json;

        use super::*;
        use crate::contents::tests::a_profile;
        use crate::curves::fixtures::a_control;
        use crate::pages::curve_editor::on_the_page::{
            READ, a_graph, an_editor, frame, outputs, points_now, says,
        };
        use crate::testing::{Opening, Window};

        const FRONT: &str = "lpc/nct6798d/pwm/0";
        const REAR: &str = "lpc/nct6798d/pwm/1";
        const PUMP: &str = "lpc/nct6798d/pwm/2";
        const SIDE: &str = "lpc/nct6798d/pwm/3";
        const SIDE_FAN: &str = "lpc/nct6798d/fan/3";
        const FRONT_FAN: &str = "lpc/nct6798d/fan/0";
        const CARD: &str = "gpu/nvidia/0/cooler/0";
        const RADEON: &str = "gpu/amd/0/fan/0";
        const SI: &str = plotting::SI_PERCENT;

        /// `c1` followed by the front fan and mixed by `m1`,
        /// `c3` used by nothing, `chosen` on the workbench.
        fn an_editor_on(chosen: &str) -> Window {
            let mut window = an_editor(
                Opening::default(),
                json!({
                    "curves": [
                        a_graph("c1", "Prozessor", 50.0, "temp/0"),
                        { "profile": "p1", "type": "mix", "id": "m1", "name": "Beides",
                          "operation": "max", "curves": ["c1"] },
                        a_graph("c3", "Leise", 50.0, "temp/0"),
                    ],
                    "profiles": [a_profile("p1", json!({ FRONT: { "mode": "curve", "curve": "c1" } }), "Alltag")],
                    "active_profile": "p1",
                }),
            );
            outputs(
                &mut window,
                vec![a_control(
                    FRONT,
                    json!({ "name": "Frontlüfter", "min_duty": 0 }),
                )],
            );
            window
                .state
                .curve_editor
                .curves
                .choose(Some(chosen.to_owned()));
            window.run(2);
            window
        }

        /// The three outputs of the preview's and the marks' cases: the
        /// front fan, the rear fan with a minimum of 35, the pump that may
        /// only be read.
        fn three_outputs(window: &mut Window) {
            outputs(
                window,
                vec![
                    a_control(FRONT, json!({ "name": "Frontlüfter", "min_duty": 0 })),
                    a_control(REAR, json!({ "name": "Hecklüfter", "min_duty": 35 })),
                    a_control(PUMP, json!({ "name": "Pumpe", "writable": false })),
                ],
            );
        }

        /// The front fan follows `c1`, the rear fan follows
        /// nothing and starts at 60.
        fn a_preview_editor(chosen: &str) -> Window {
            let mut window = an_editor(
                Opening::default(),
                json!({
                    "curves": [
                        a_graph("c1", "Prozessor", 50.0, "temp/0"),
                        a_graph("c3", "Leise", 50.0, "temp/0"),
                    ],
                    "controls": { REAR: { "params": { "start": 60 } } },
                    "profiles": [a_profile("p1", json!({ FRONT: { "mode": "curve", "curve": "c1" } }), "Alltag")],
                    "active_profile": "p1",
                }),
            );
            three_outputs(&mut window);
            window
                .state
                .curve_editor
                .curves
                .choose(Some(chosen.to_owned()));
            window.run(2);
            window
        }

        /// Both curves on the sensor the frame reads, each
        /// asking for 35 % at 50 °C; `c1` followed by the front fan.
        fn a_marked_editor(chosen: &str) -> Window {
            let mut window = an_editor(
                Opening::default(),
                json!({
                    "curves": [
                        a_graph("c1", "Prozessor", 50.0, READ),
                        a_graph("c3", "Leise", 50.0, READ),
                    ],
                    "profiles": [a_profile("p1", json!({ FRONT: { "mode": "curve", "curve": "c1" } }), "Alltag")],
                    "active_profile": "p1",
                }),
            );
            three_outputs(&mut window);
            window
                .state
                .curve_editor
                .curves
                .choose(Some(chosen.to_owned()));
            window.run(2);
            window
        }

        /// Five outputs and two profiles. In "Alltag", which
        /// runs, the front fan follows `c1` and the rear fan `c3`; "Nacht"
        /// holds `c5` "Stille", which the side fan follows there.
        fn a_profile_page(rights: &[Right]) -> Window {
            let mut stille = a_graph("c5", "Stille", 30.0, READ);
            stille["profile"] = json!("p2");
            let mut window = an_editor(
                Opening::default(),
                json!({
                    "curves": [
                        a_graph("c1", "Prozessor", 50.0, READ),
                        a_graph("c3", "Leise", 50.0, READ),
                        stille,
                    ],
                    "profiles": [
                        a_profile("p1", json!({
                            FRONT: { "mode": "curve", "curve": "c1" },
                            REAR: { "mode": "curve", "curve": "c3" },
                        }), "Alltag"),
                        a_profile("p2", json!({ SIDE: { "mode": "curve", "curve": "c5" } }), "Nacht"),
                    ],
                    "active_profile": "p1",
                }),
            );
            outputs(
                &mut window,
                vec![
                    a_control(
                        FRONT,
                        json!({ "name": "Frontlüfter", "tachometer": FRONT_FAN, "min_duty": 0 }),
                    ),
                    a_control(REAR, json!({ "name": "Hecklüfter", "min_duty": 0 })),
                    a_control(
                        SIDE,
                        json!({ "name": "Seitenlüfter", "writing": "unproven", "tachometer": SIDE_FAN }),
                    ),
                    a_control(
                        CARD,
                        json!({ "name": "Grafikkarte", "writable": false, "writing": "unproven" }),
                    ),
                    a_control(RADEON, json!({ "name": "Radeon", "writable": false })),
                ],
            );
            if let Some(connection) = window.model.connection.as_mut() {
                connection.rights = rights.to_vec();
            }
            window.run(2);
            window
        }

        fn rename(window: &mut Window, curve: &str, name: &str) {
            let now = window.state.now;
            window.state.curve_editor.curves.rename(curve, name, now);
            window.run(2);
        }

        fn undo(window: &mut Window) {
            let now = window.state.now;
            window.state.curve_editor.curves.undo(now);
        }

        fn name_in_draft(window: &Window, curve: &str) -> Option<String> {
            window
                .state
                .curve_editor
                .curves
                .draft()
                .and_then(|draft| draft.curves.iter().find(|each| each.id() == curve))
                .map(|each| each.name().to_owned())
        }

        fn painted(window: &Window, text: &str) -> bool {
            window.texts().iter().any(|each| each == text)
        }

        // the curve editor with a curve on the workbench

        #[test]
        fn keeps_the_two_keys_with_the_window_ctrl_z_and_ctrl_y_step_with_no_bar_drawn() {
            let mut window = an_editor_on("c3");
            rename(&mut window, "c3", "Ganz leise");
            window.state.curve_editor.curves.choose(None);
            window.run(2);
            let speech = window.state.speech;
            assert_eq!(window.try_find(Role::Button, speech.undo()), None);

            window.ctrl(Key::Z);
            assert_eq!(name_in_draft(&window, "c3").as_deref(), Some("Leise"));

            window.state.curve_editor.curves.choose(None);
            window.run(2);
            window.ctrl(Key::Y);
            assert_eq!(name_in_draft(&window, "c3").as_deref(), Some("Ganz leise"));
        }

        // The keys of the undo stack.

        /// "takes Strg+Z back, and Strg+Y or Strg+Umschalt+Z forward".
        #[test]
        fn takes_ctrl_z_back_and_ctrl_y_or_ctrl_shift_z_forward() {
            let mut window = an_editor_on("c3");
            rename(&mut window, "c3", "Ganz leise");
            window.state.curve_editor.curves.choose(None);
            window.run(2);
            window.ctrl(Key::Z);
            assert_eq!(name_in_draft(&window, "c3").as_deref(), Some("Leise"));
            window.key_with(crate::testing::CTRL.plus(egui::Modifiers::SHIFT), Key::Z);
            assert_eq!(name_in_draft(&window, "c3").as_deref(), Some("Ganz leise"));
            window.ctrl(Key::Z);
            assert_eq!(name_in_draft(&window, "c3").as_deref(), Some("Leise"));
            window.ctrl(Key::Y);
            assert_eq!(name_in_draft(&window, "c3").as_deref(), Some("Ganz leise"));
        }

        /// "leaves every other key, and the two with Alt or the system key
        /// held": Z alone, Ctrl+X, Ctrl+Alt+Z - AltGr with Z -, and Alt
        /// with the keys forward, from a draft that has a step to take back
        /// and one to take forward.
        #[test]
        fn leaves_every_other_key_and_the_two_with_alt_held() {
            let mut window = an_editor_on("c3");
            rename(&mut window, "c3", "Ganz leise");
            rename(&mut window, "c3", "Sehr leise");
            undo(&mut window);
            window.state.curve_editor.curves.choose(None);
            window.run(2);
            assert_eq!(name_in_draft(&window, "c3").as_deref(), Some("Ganz leise"));
            let ctrl = crate::testing::CTRL;
            for (held, key) in [
                (egui::Modifiers::NONE, Key::Z),
                (ctrl, Key::X),
                (ctrl.plus(egui::Modifiers::ALT), Key::Z),
                (
                    ctrl.plus(egui::Modifiers::ALT).plus(egui::Modifiers::SHIFT),
                    Key::Z,
                ),
                (ctrl.plus(egui::Modifiers::ALT), Key::Y),
            ] {
                window.key_with(held, key);
                assert_eq!(
                    name_in_draft(&window, "c3").as_deref(),
                    Some("Ganz leise"),
                    "{held:?} {key:?}"
                );
            }
        }

        /// "leaves Strg+Z to a field, which is undoing what was typed in
        /// it": the curve's name field with the keyboard keeps the key, and
        /// the draft stays; off the field, the same key steps back.
        #[test]
        fn leaves_ctrl_z_to_a_field() {
            let mut window = an_editor_on("c3");
            rename(&mut window, "c3", "Ganz leise");
            let field = window
                .find_all(Role::TextInput)
                .into_iter()
                .find(|field| field.value.as_deref() == Some("Ganz leise"))
                .unwrap_or_else(|| panic!("the curve's name field"));
            window.press_at(field.rect.center());
            assert!(window.ctx().text_edit_focused());
            window.ctrl(Key::Z);
            assert_eq!(name_in_draft(&window, "c3").as_deref(), Some("Ganz leise"));
            window.key(Key::Escape);
            window.ctx().memory_mut(|memory| {
                if let Some(focused) = memory.focused() {
                    memory.surrender_focus(focused);
                }
            });
            window.run(2);
            assert!(!window.ctx().text_edit_focused());
            window.ctrl(Key::Z);
            assert_eq!(name_in_draft(&window, "c3").as_deref(), Some("Leise"));

            // And to a select with the keyboard: the mix's.
            let mut window = an_editor_on("m1");
            rename(&mut window, "m1", "Beides lauter");
            let select = window
                .find_all(Role::ComboBox)
                .into_iter()
                .next()
                .unwrap_or_else(|| panic!("a select of the mix"));
            window
                .get_by_role_and_label(Role::ComboBox, &select.name)
                .focus();
            window.step();
            assert!(crate::components::select::has_keyboard(window.ctx()));
            window.ctrl(Key::Z);
            assert_eq!(
                name_in_draft(&window, "m1").as_deref(),
                Some("Beides lauter")
            );
        }

        // Strg+S, as "Übernehmen" in the bar for open changes.

        /// Whether a store was asked for since this was last asked.
        fn put(window: &mut Window) -> bool {
            window
                .asked()
                .iter()
                .any(|request| request.method == "config.put")
        }

        /// "stores with Strg+S as „Übernehmen“ does": the draft with its
        /// change sent, once, and nothing more while it is out.
        #[test]
        fn stores_with_ctrl_s_as_the_button_does() {
            let mut window = an_editor_on("c3");
            rename(&mut window, "c3", "Ganz leise");
            window.state.curve_editor.curves.choose(None);
            window.run(2);
            let _ = window.asked();
            window.ctrl(Key::S);
            let asked = window.asked();
            let stored: Vec<_> = asked
                .iter()
                .filter(|request| request.method == "config.put")
                .collect();
            assert_eq!(stored.len(), 1, "{asked:?}");
            assert!(
                stored[0].params["config"]
                    .to_string()
                    .contains("Ganz leise")
            );
            assert!(window.state.curve_editor.curves.busy());
            window.ctrl(Key::S);
            assert!(!put(&mut window), "not while the store is out");
        }

        /// "leaves Strg+S where „Übernehmen“ would not take a press, and to
        /// a field typed into": nothing changed, a session without the
        /// right "Bedienen", the curve's name field with the keyboard.
        #[test]
        fn leaves_ctrl_s_where_the_button_would_not_store_and_to_a_field() {
            let mut window = an_editor_on("c3");
            let _ = window.asked();
            window.ctrl(Key::S);
            assert!(!put(&mut window), "nothing changed");

            rename(&mut window, "c3", "Ganz leise");
            let field = window
                .find_all(Role::TextInput)
                .into_iter()
                .find(|field| field.value.as_deref() == Some("Ganz leise"))
                .unwrap_or_else(|| panic!("the curve's name field"));
            window.press_at(field.rect.center());
            assert!(window.ctx().text_edit_focused());
            let _ = window.asked();
            window.ctrl(Key::S);
            assert!(!put(&mut window), "a field typed into");
            window.key(Key::Escape);
            window.ctx().memory_mut(|memory| {
                if let Some(focused) = memory.focused() {
                    memory.surrender_focus(focused);
                }
            });
            window.run(2);

            if let Some(connection) = window.model.connection.as_mut() {
                connection.rights = vec![Right::Read];
            }
            window.run(2);
            let _ = window.asked();
            window.ctrl(Key::S);
            assert!(!put(&mut window), "no right to operate");
        }

        /// "names Strg+S in the tip of „Übernehmen“, as undo names Strg+Z".
        #[test]
        fn names_ctrl_s_in_the_tip_of_the_apply_button() {
            let mut window = an_editor_on("c3");
            rename(&mut window, "c3", "Ganz leise");
            let speech = window.state.speech;
            assert_eq!(speech.apply_tip(), "Übernehmen (Strg+S)");
            let apply = window.find(Role::Button, speech.apply());
            window.hover(apply.rect.center());
            let until = window.time() + 0.7;
            window.leap_to(until);
            window.run(1);
            assert!(painted(&window, speech.apply_tip()));
        }

        // The plot's ghost of what is stored.

        /// "shows „Vorher gespeichert“ and the dashed line only where the
        /// stored curve draws another line than the draft": not for the
        /// curve as stored, nor for a change of its name; for a point moved.
        #[test]
        fn names_the_stored_curve_in_the_legend_only_where_it_differs() {
            let mut window = an_editor_on("c3");
            let speech = window.state.speech;
            assert!(!painted(&window, speech.saved_curve()));
            rename(&mut window, "c3", "Ganz leise");
            assert!(!painted(&window, speech.saved_curve()));
            let now = window.state.now;
            let curves = &mut window.state.curve_editor.curves;
            let mut moved = curves.curve().expect("the curve").clone();
            if let CurveDef::Graph { points, .. } = &mut moved
                && let Some(first) = points.first_mut()
            {
                first.percent = 35.0;
            }
            curves.replace(moved, false, now);
            window.run(2);
            assert!(painted(&window, speech.saved_curve()));
        }

        #[test]
        fn offers_the_reload_in_the_notice_of_a_change_made_elsewhere_as_a_link_not_as_a_bar_button()
         {
            let mut window = an_editor_on("c3");
            rename(&mut window, "c3", "Ganz leise");
            let stored = window
                .state
                .curve_editor
                .curves
                .saved()
                .cloned()
                .expect("stored");
            on_the_page::stored(
                &mut window,
                Config {
                    revision: 11,
                    ..stored
                },
            );
            window.run(2);
            let speech = window.state.speech;
            assert!(says(&window, speech.changed_elsewhere()));
            assert!(window.try_find(Role::Link, speech.reload()).is_some());
            assert_eq!(window.try_find(Role::Button, speech.reload()), None);
        }

        // the draft follows what is stored elsewhere (ADR-0243)

        /// What is stored, as the editor read it.
        fn saved_of(window: &Window) -> Config {
            window
                .state
                .curve_editor
                .curves
                .saved()
                .cloned()
                .expect("a stored configuration")
        }

        /// A configuration this window stored where the bridge puts it: its
        /// revision told as this window's first (`Sink::stored_here`), then
        /// the configuration read at it - a frame drawn after.
        fn stored_here(window: &mut Window, config: Config) {
            window.model.stored_here.push(config.revision);
            on_the_page::stored(window, config);
            window.run(2);
        }

        /// The second point of `curve` in the draft, its duty.
        fn second_point(window: &Window, curve: &str) -> Option<f64> {
            let draft = window.state.curve_editor.curves.draft()?;
            graph_points(draft.curves.iter().find(|each| each.id() == curve))?
                .get(1)
                .map(|point| point[1])
        }

        /// "a profile switched from the tray leaves a half-built curve as
        /// it was, and Übernehmen then stores it": the point raised on
        /// "Prozessor" stays, the profile switched comes into the draft,
        /// nothing says the configuration was changed elsewhere, and the
        /// store goes out on the new revision with both.
        #[test]
        fn a_profile_switched_from_the_tray_leaves_the_draft_and_is_stored_with_it() {
            let mut window = a_profile_page(&[Right::Read, Right::Operate]);
            window
                .state
                .curve_editor
                .curves
                .choose(Some("c1".to_owned()));
            raise(&mut window, "c1");
            let raised = second_point(&window, "c1");
            // What the bridge does after a switch from the tray: the answer's
            // revision told, then what `config.changed` brings read.
            let switched = Config {
                revision: 4,
                active_profile: Some("p2".to_owned()),
                ..saved_of(&window)
            };
            stored_here(&mut window, switched);

            let speech = window.state.speech;
            let curves = &window.state.curve_editor.curves;
            assert_eq!(second_point(&window, "c1"), raised);
            assert_eq!(curves.changes(), 1);
            assert_eq!(
                curves
                    .draft()
                    .and_then(|draft| draft.active_profile.as_deref()),
                Some("p2")
            );
            assert_eq!(curves.elsewhere, None);
            assert!(!says(&window, speech.changed_elsewhere()));
            assert!(!window.find(Role::Button, speech.apply()).disabled);

            applied(&mut window);
            let stored = saved_of(&window);
            assert_eq!(stored.revision, 5, "stored on the revision of the switch");
            assert_eq!(stored.active_profile.as_deref(), Some("p2"));
            assert_eq!(second_point(&window, "c1"), raised);
            assert!(!window.state.curve_editor.curves.dirty());
        }

        /// The same for a switch from the overview's profile box, the
        /// palette or the tabs (`profile_switch::ask`): `profiles.activate`
        /// answered with its revision, which the bridge tells as this
        /// window's, and the read after it - the draft stays, nothing is
        /// said.
        #[test]
        fn a_profile_switched_from_the_overview_leaves_the_draft() {
            let mut window = a_profile_page(&[Right::Read, Right::Operate]);
            window
                .state
                .curve_editor
                .curves
                .choose(Some("c1".to_owned()));
            raise(&mut window, "c1");
            let raised = second_point(&window, "c1");
            let switched = Config {
                revision: 4,
                active_profile: Some("p2".to_owned()),
                ..saved_of(&window)
            };
            let read = json!({ "revision": 4, "config": switched.clone() });
            crate::pages::overview::profile_switch::ask(
                &mut window.state.overview.band.switch,
                "p2",
                "Nacht",
                false,
                &mut window.state.requests,
            );
            let answered = window.answer_from_mock_but(&|method, _, _| match method {
                "profiles.activate" => Some(Ok(json!({ "profile": "p2", "revision": 4 }))),
                "config.get" => Some(Ok(read.clone())),
                _ => None,
            });
            assert!(answered.iter().any(|method| method == "profiles.activate"));
            assert_eq!(window.model.stored_here, [4]);
            on_the_page::stored(&mut window, switched);
            window.run(2);

            let curves = &window.state.curve_editor.curves;
            assert_eq!(second_point(&window, "c1"), raised);
            assert_eq!(curves.saved().map(|saved| saved.revision), Some(4));
            assert_eq!(curves.elsewhere, None);
            assert_eq!(curves.subjects(), []);
        }

        /// The output's row on the page "Ausgänge" opened, by a press on its
        /// line - the button as wide as the card that names it first.
        fn open_output(window: &mut Window, name: &str) {
            let line = window
                .find_all(Role::Button)
                .into_iter()
                .find(|each| {
                    each.expanded.is_some()
                        && each.rect.width() > 600.0
                        && each.name.starts_with(name)
                })
                .unwrap_or_else(|| panic!("no row of {name}"))
                .rect;
            window.press_at(line.center());
        }

        /// Every question the window put answered as the service and the
        /// bridge would: `config.get` with what is stored, a `config.put`
        /// stored one revision on and told as this window's, the rest with
        /// nothing.
        fn served(window: &mut Window) {
            for _ in 0..6 {
                let asked = window.asked();
                if asked.is_empty() {
                    break;
                }
                for request in asked {
                    let answer: Answer = match request.method {
                        "config.get" => {
                            let stored = window
                                .model
                                .profiles
                                .as_ref()
                                .and_then(|profiles| profiles.stored.as_ref())
                                .map(|stored| (*stored.0).clone())
                                .expect("a stored configuration");
                            Ok(json!({ "revision": stored.revision, "config": stored.config }))
                        }
                        "config.put" => {
                            let base = request.params["base_revision"].as_u64().unwrap_or_default();
                            let mut config: Config =
                                serde_json::from_value(request.params["config"].clone())
                                    .unwrap_or_else(|refused| panic!("a configuration: {refused}"));
                            config.revision = base + 1;
                            window.model.stored_here.push(base + 1);
                            on_the_page::stored(window, config);
                            Ok(json!({ "revision": base + 1 }))
                        }
                        _ => Ok(serde_json::Value::Null),
                    };
                    window.answer(request.reply, &answer);
                }
                window.run(2);
            }
        }

        /// "a change on the page Ausgänge while a draft is open is merged":
        /// "Stillstand" allowed for the front fan in the draft, then its
        /// minimum stored on its card - back on the page, the draft holds
        /// both, with nothing said and nothing to decide, and "Übernehmen"
        /// stores both.
        #[test]
        fn a_change_on_the_page_ausgaenge_is_merged_into_the_draft() {
            let mut window = an_editor_on("c1");
            window.resize(1240.0, 2600.0);
            let now = window.state.now;
            window
                .state
                .curve_editor
                .curves
                .allow_standing(FRONT, true, now);
            raise(&mut window, "c1");
            let raised = second_point(&window, "c1");

            window.state.go(crate::shell::route::Page::Control);
            window.run(3);
            let _ = window.asked();
            open_output(&mut window, "Frontlüfter");
            let speech = window.state.speech;
            window.press(Role::SpinButton, speech.control_minimum());
            window.ctrl(Key::A);
            window.type_text("25");
            window.key(Key::Enter);
            window.run(1);
            served(&mut window);
            let stored = window
                .model
                .profiles
                .as_ref()
                .and_then(|profiles| profiles.stored.as_ref())
                .map(|stored| stored.0.config.clone())
                .expect("a stored configuration");
            assert_eq!(
                stored.controls[FRONT].params.minimum, 25.0,
                "stored at once"
            );
            assert_eq!(
                stored.controls[FRONT].zero_rpm_allowed, None,
                "not the draft's"
            );
            assert_eq!(window.model.stored_here, [4]);

            window.state.go(crate::shell::route::Page::Curves);
            window.run(3);
            let curves = &window.state.curve_editor.curves;
            let draft = curves.draft().expect("a draft");
            assert_eq!(draft.revision, 4);
            assert_eq!(draft.controls[FRONT].params.minimum, 25.0);
            assert_eq!(draft.controls[FRONT].zero_rpm_allowed, Some(true));
            assert_eq!(second_point(&window, "c1"), raised);
            assert_eq!(curves.elsewhere, None);
            assert_eq!(curves.subjects(), []);
            assert!(!says(&window, speech.changed_elsewhere()));

            applied(&mut window);
            let stored = saved_of(&window);
            assert_eq!(stored.revision, 5);
            assert_eq!(stored.controls[FRONT].params.minimum, 25.0);
            assert_eq!(stored.controls[FRONT].zero_rpm_allowed, Some(true));
            assert_eq!(second_point(&window, "c1"), raised);
        }

        /// "Prozessor" renamed here to "Hauptkurve" and in another window to
        /// "CPU-Kurve": the conflict is said over the workbench with its two
        /// answers, the curve's row carries it, and "Übernehmen" waits.
        fn a_conflict_over_the_curve() -> Window {
            let mut window = an_editor_on("c1");
            rename(&mut window, "c1", "Hauptkurve");
            let mut theirs = saved_of(&window);
            theirs.revision = 11;
            if let Some(curve) = theirs.curves.iter_mut().find(|each| each.id() == "c1") {
                curve.set_name("CPU-Kurve");
            }
            on_the_page::stored(&mut window, theirs);
            window.run(2);
            window
        }

        /// "a conflicting change of the same curve shows the conflict with
        /// both answers": the sentence names the curve as the draft has it,
        /// over the workbench whichever curve stands on it; both answers are
        /// links the keyboard stops at; "Übernehmen" is off; "Gespeicherte
        /// übernehmen" puts the stored curve in, one Ctrl+Z from the
        /// draft's.
        #[test]
        fn a_conflict_over_a_curve_is_said_and_the_stored_one_taken() {
            let mut window = a_conflict_over_the_curve();
            let speech = window.state.speech;
            let said = speech.conflict_said("curve", "Hauptkurve");
            assert!(says(&window, &said));
            assert!(window.find(Role::Button, speech.apply()).disabled);
            window
                .state
                .curve_editor
                .curves
                .choose(Some("c3".to_owned()));
            window.run(2);
            assert!(
                says(&window, &said),
                "over another curve's workbench as well"
            );
            // Reached with Tab from the bar for open changes, the two answers
            // one after the other.
            window
                .get_by_role_and_label(Role::Button, speech.discard())
                .focus();
            window.step();
            let mut reached = false;
            for _ in 0..80 {
                window.key(Key::Tab);
                if window.focused().map(|widget| widget.name).as_deref() == Some(speech.keep_mine())
                {
                    reached = true;
                    break;
                }
            }
            assert!(reached, "Tab reaches \"{}\"", speech.keep_mine());
            window.key(Key::Tab);
            assert_eq!(
                window.focused().map(|widget| widget.name).as_deref(),
                Some(speech.take_stored())
            );

            window.press(Role::Link, speech.take_stored());
            window.run(2);
            assert!(!says(&window, &said));
            assert_eq!(name_in_draft(&window, "c1").as_deref(), Some("CPU-Kurve"));
            assert!(!window.state.curve_editor.curves.dirty());
            window.hover(pos2(2.0, 2.0));
            window.ctrl(Key::Z);
            window.run(2);
            assert_eq!(name_in_draft(&window, "c1").as_deref(), Some("Hauptkurve"));
            assert!(!says(&window, &said), "decided, and not asked again");
        }

        /// "Meine behalten" keeps the draft's curve and lets "Übernehmen"
        /// store it over the stored one, on the revision stored elsewhere.
        #[test]
        fn a_conflict_over_a_curve_is_said_and_mine_kept() {
            let mut window = a_conflict_over_the_curve();
            let speech = window.state.speech;
            window.press(Role::Link, speech.keep_mine());
            window.run(2);
            assert!(!says(&window, &speech.conflict_said("curve", "Hauptkurve")));
            assert!(!window.find(Role::Button, speech.apply()).disabled);
            applied(&mut window);
            let stored = saved_of(&window);
            assert_eq!(stored.revision, 12);
            assert_eq!(
                stored
                    .curves
                    .iter()
                    .find(|each| each.id() == "c1")
                    .map(CurveDef::name),
                Some("Hauptkurve")
            );
        }

        // the question after a store, only where it is heard (ADR-0242)

        /// The second point of `curve` ten per cent higher, one step in the
        /// draft.
        fn raise(window: &mut Window, curve: &str) {
            let now = window.state.now;
            let curves = &mut window.state.curve_editor.curves;
            let found = curves
                .draft()
                .and_then(|draft| draft.curves.iter().find(|each| each.id() == curve))
                .cloned()
                .unwrap_or_else(|| panic!("no curve {curve}"));
            let raised: Vec<Pair> = graph_points(Some(&found))
                .unwrap_or_default()
                .into_iter()
                .enumerate()
                .map(|(at, [celsius, percent])| {
                    [celsius, if at == 1 { percent + 10.0 } else { percent }]
                })
                .collect();
            curves.replace(with_points(&found, &raised), false, now);
            window.run(2);
        }

        /// "Übernehmen" pressed, and every question it puts answered as the
        /// service and the bridge would: a `config.put` stored at the next
        /// revision and read back (`on_the_page::stored`), the rest with
        /// nothing.
        fn applied(window: &mut Window) {
            let apply = window.state.speech.apply();
            window.press(Role::Button, apply);
            for _ in 0..4 {
                let asked = window.asked();
                if asked.is_empty() {
                    break;
                }
                for request in asked {
                    let answer: Answer = if request.method == "config.put" {
                        let base = request.params["base_revision"].as_u64().unwrap_or_default();
                        let mut config: Config =
                            serde_json::from_value(request.params["config"].clone())
                                .unwrap_or_else(|refused| panic!("a configuration: {refused}"));
                        config.revision = base + 1;
                        on_the_page::stored(window, config);
                        Ok(json!({ "revision": base + 1 }))
                    } else {
                        Ok(serde_json::Value::Null)
                    };
                    window.answer(request.reply, &answer);
                }
                window.run(2);
            }
        }

        /// The question after a store, by the heading it is named after.
        fn question(window: &Window) -> Option<String> {
            window
                .find_all(Role::AlertDialog)
                .into_iter()
                .map(|dialog| dialog.name)
                .next()
        }

        /// The receipts standing, each its title and what it names.
        fn receipts(window: &Window) -> Vec<(String, Option<String>)> {
            window
                .state
                .toasts
                .receipts()
                .map(|toast| (toast.title.clone(), toast.hint.clone()))
                .collect()
        }

        /// "asks where the stored curve moves an output now": "Prozessor",
        /// which the front fan follows in the running profile, raised and
        /// stored - the question names it, and there is no receipt.
        #[test]
        fn asks_where_the_stored_curve_moves_an_output_now() {
            let mut window = an_editor_on("c1");
            raise(&mut window, "c1");
            applied(&mut window);
            let speech = window.state.speech;
            assert_eq!(
                question(&window).as_deref(),
                Some(speech.curve_kept("Prozessor").as_str())
            );
            assert_eq!(receipts(&window), []);
        }

        /// "gives a receipt and no question where no output of the running
        /// profile follows the curve": "Leise", which nothing follows,
        /// raised and stored - stored, said so with what was stored in the
        /// undo button's words, and nothing to answer.
        #[test]
        fn gives_a_receipt_where_no_output_of_the_running_profile_follows_the_curve() {
            let mut window = an_editor_on("c3");
            raise(&mut window, "c3");
            applied(&mut window);
            let speech = window.state.speech;
            assert_eq!(question(&window), None);
            assert!(!window.state.curve_editor.curves.dirty());
            let title = speech.curve_not_in_force(false);
            let said = speech.step_said("point_moved", Some("Leise"));
            assert_eq!(receipts(&window), [(title.clone(), Some(said.clone()))]);
            assert!(says(&window, &title) && says(&window, &said));
            assert_eq!(window.asked(), []);
        }

        /// "gives a receipt and no question while every output is with the
        /// BIOS": "Prozessor", followed, raised and stored while regulation
        /// is handed over - nothing is heard until it is resumed, and the
        /// receipt says so in the words of the page "Ausgänge".
        #[test]
        fn gives_a_receipt_while_every_output_is_with_the_bios() {
            let mut window = an_editor_on("c1");
            if let Some(status) = window.model.status.as_mut() {
                status.holding = Some("released".to_owned());
            }
            window.run(2);
            raise(&mut window, "c1");
            applied(&mut window);
            let speech = window.state.speech;
            assert_eq!(question(&window), None);
            assert_eq!(
                receipts(&window),
                [(
                    speech.tuned_not_in_force(true),
                    Some(speech.step_said("point_moved", Some("Prozessor")))
                )]
            );
        }

        /// An editor on "Alltag", the one profile, which has no curve
        /// (ADR-0193).
        fn an_empty_editor(opening: Opening) -> Window {
            an_editor(
                opening,
                json!({
                    "curves": [],
                    "profiles": [a_profile("p1", json!({}), "Alltag")],
                    "active_profile": "p1",
                }),
            )
        }

        /// The offers of an empty profile as a screen reader is told them:
        /// the buttons in their group, each by its name, what describes it
        /// and whether it is switched off.
        fn offer_cards(window: &Window) -> Vec<(String, Option<String>, bool)> {
            let speech = window.state.speech;
            window
                .under(Role::Group, speech.new_from_template())
                .into_iter()
                .filter(|node| node.role == Role::Button)
                .map(|node| (node.name, node.description, node.disabled))
                .collect()
        }

        /// The group of an empty profile's offers, and the head of the
        /// outputs' panel, by their boxes.
        fn offers_and_outputs(window: &Window) -> (Rect, Rect) {
            let speech = window.state.speech;
            let head = speech.controllable_here().to_uppercase();
            (
                window.find(Role::Group, speech.new_from_template()).rect,
                window.find(Role::Label, &head).rect,
            )
        }

        #[test]
        fn offers_the_templates_in_an_empty_editor_and_makes_the_one_pressed() {
            let mut window = an_empty_editor(Opening::default());
            let speech = window.state.speech;
            assert!(
                window
                    .try_find(Role::Group, speech.new_from_template())
                    .is_some()
            );
            window.press(Role::Button, speech.template_name("leise"));
            let curve = window
                .state
                .curve_editor
                .curves
                .curve()
                .cloned()
                .expect("a curve made");
            // The preset's own numbers, on the sensor the presets lead
            // with, named after it alone - the layout's name for it.
            let leading = crate::curves::leading_sensor(&window.model.sensors).expect("a sensor");
            let named = window
                .model
                .sensors
                .iter()
                .find(|each| each.id == leading)
                .map(|each| each.name.clone());
            let preset = crate::presets::Preset::Leise;
            let made = serde_json::to_value(&curve).expect("json");
            assert_eq!(made["type"], "graph");
            assert_eq!(Some(curve.name().to_owned()), named);
            assert_eq!(curve.sensor(), Some(leading.as_str()));
            assert_eq!(
                made["points"],
                serde_json::to_value(crate::presets::preset_points(preset)).expect("json")
            );
            assert_eq!(
                made["hysteresis"]["celsius"],
                json!(crate::presets::preset_hysteresis(preset))
            );
        }

        /// An empty profile offers one card per template, each named by the
        /// template and described by its line, then "Fest anlegen" described by
        /// what a fixed curve is, then the copy - switched off, and saying why,
        /// where there is no other profile (ADR-0193).
        #[test]
        fn offers_a_card_per_template_the_fixed_duty_and_the_copy_switched_off_alone() {
            let window = an_empty_editor(Opening::default());
            let speech = window.state.speech;
            let mut wanted: Vec<(String, Option<String>, bool)> = crate::curves::making::TEMPLATES
                .iter()
                .map(|template| {
                    let kelvin = f64::from(
                        crate::curves::making::template_shape(*template, false)
                            .1
                            .celsius,
                    );
                    (
                        speech.template_name(template.word()).to_owned(),
                        Some(speech.template_hint(template.word(), kelvin)),
                        false,
                    )
                })
                .collect();
            wanted.push((
                speech.new_of_kind("flat"),
                Some(speech.curve_kind_hint("flat").to_owned()),
                false,
            ));
            wanted.push((
                speech.copy_curve_from_profile().to_owned(),
                Some(speech.no_other_profile().to_owned()),
                true,
            ));
            assert_eq!(offer_cards(&window), wanted);
        }

        /// A card takes the keyboard and Enter presses it, as the pointer
        /// does: "Ausgewogen" makes the preset's curve; Space on "Fest
        /// anlegen" makes a fixed one.
        #[test]
        fn a_card_with_the_keyboard_makes_what_its_press_makes() {
            let mut window = an_empty_editor(Opening::default());
            let speech = window.state.speech;
            window
                .get_by_role_and_label(Role::Button, speech.template_name("ausgewogen"))
                .focus();
            window.step();
            window.key(Key::Enter);
            window.run(2);
            let made = window.state.curve_editor.curves.curve().cloned();
            let made = serde_json::to_value(made.expect("a curve made")).expect("json");
            assert_eq!(made["type"], "graph");
            assert_eq!(
                made["points"],
                serde_json::to_value(crate::presets::preset_points(
                    crate::presets::Preset::Ausgewogen
                ))
                .expect("json")
            );

            let mut window = an_empty_editor(Opening::default());
            window
                .get_by_role_and_label(Role::Button, &speech.new_of_kind("flat"))
                .focus();
            window.step();
            window.key(Key::Space);
            window.run(2);
            let made = window.state.curve_editor.curves.curve().cloned();
            assert_eq!(made.as_ref().map(kind_of), Some("flat"));
        }

        /// Beside the offers, every output of the machine with what it does
        /// now: its speed where its tachometer reads, else the duty written;
        /// "beim BIOS" - or "beim Gerät" - where nothing drives it.
        #[test]
        fn lists_the_outputs_with_what_each_does_now() {
            const FAN: &str = "lpc/nct6779d/fan/0";
            let mut window = an_empty_editor(Opening::default());
            outputs(
                &mut window,
                vec![
                    a_control(FRONT, json!({ "name": "Frontlüfter", "tachometer": FAN })),
                    a_control(REAR, json!({ "name": "Hecklüfter" })),
                    a_control(PUMP, json!({ "name": "Pumpe" })),
                    a_control(CARD, json!({ "name": "Grafikkarte", "writable": false })),
                ],
            );
            frame(
                &mut window,
                READ,
                50.0,
                &[
                    (Some(40.0), "curve"),
                    (Some(55.0), "curve"),
                    (None, "hardware"),
                    (None, "hardware"),
                ],
                None,
            );
            let speech = window.state.speech;
            let rpm = derivations::reading_of(FAN, &window.model.sensors, &window.model.now)
                .flatten()
                .expect("the fan's reading");
            let texts = window.texts();
            let said = |text: &str| texts.iter().any(|each| each == text);
            for name in ["Frontlüfter", "Hecklüfter", "Pumpe", "Grafikkarte"] {
                assert!(said(name), "{name}: {texts:?}");
            }
            assert!(
                said(&format!("{} rpm", speech.reading(Some(rpm), "speed"))),
                "{texts:?}"
            );
            assert!(said("55,0 %"), "{texts:?}");
            assert!(said("beim BIOS"), "{texts:?}");
            assert!(said("beim Gerät"), "{texts:?}");
            assert!(!says(&window, speech.no_outputs_here()));
            // Outputs that can be driven: every fan stays with the BIOS.
            assert!(says(&window, &speech.profile_has_no_curve("Alltag", true)));
        }

        /// On a machine that reports no output (`--mock-outputs=none`, the
        /// notebook's case) the panel says so: curves can be made and looked
        /// at against a sensor, and drive nothing here; and the head says
        /// there is no fan to control on it, not that every fan stays with
        /// the BIOS (decided on 2026-11-21).
        #[test]
        fn says_that_curves_drive_nothing_on_a_machine_without_an_output() {
            let window =
                an_empty_editor(Opening::default().address(crate::mock::address::Address {
                    outputs: crate::mock::address::OutputsWord::None,
                    ..crate::mock::address::Address::PLAIN
                }));
            let speech = window.state.speech;
            assert_eq!(controls_of(&window.model), []);
            assert!(
                says(&window, speech.no_outputs_here()),
                "{:?}",
                window.texts()
            );
            assert!(says(&window, &speech.profile_has_no_curve("Alltag", false)));
            assert!(!says(&window, &speech.profile_has_no_curve("Alltag", true)));
            // The offers stand as on any machine.
            assert_eq!(
                offer_cards(&window).len(),
                crate::curves::making::TEMPLATES.len() + 2
            );
        }

        /// On a machine whose outputs this build only reads
        /// (`--mock-outputs=readonly`) the head says there is no fan to
        /// control as well, and the panel lists each output with the tag
        /// "nur lesend" of the page "Ausgänge" (decided on 2026-11-21).
        #[test]
        fn says_there_is_no_fan_to_control_where_every_output_is_only_read() {
            let window =
                an_empty_editor(Opening::default().address(crate::mock::address::Address {
                    outputs: crate::mock::address::OutputsWord::ReadOnly,
                    ..crate::mock::address::Address::PLAIN
                }));
            let speech = window.state.speech;
            let outputs = controls_of(&window.model);
            assert!(!outputs.is_empty() && outputs.iter().all(|each| !each.writable));
            assert!(says(&window, &speech.profile_has_no_curve("Alltag", false)));
            assert!(!says(&window, speech.no_outputs_here()));
            let tags = window
                .texts()
                .iter()
                .filter(|text| *text == speech.read_only_tag())
                .count();
            assert_eq!(tags, outputs.len(), "{:?}", window.texts());
        }

        /// The words a line of "Hier regelbar" paints after the output's
        /// name, on its line: its tag, where it has one.
        fn tag_after(window: &Window, name: &str) -> Option<String> {
            let painted = window.painted();
            let (_, named) = painted
                .iter()
                .find(|(text, _)| text == name)
                .unwrap_or_else(|| panic!("no {name}: {painted:?}"))
                .clone();
            painted
                .iter()
                .filter(|(_, rect)| {
                    rect.min.x > named.max.x
                        && rect.min.x < named.max.x + 20.0
                        && (rect.center().y - named.center().y).abs() < 4.0
                })
                .map(|(text, _)| text.clone())
                .next()
        }

        /// "Hier regelbar" marks an output this build only reads, and one
        /// that waits, with a tag beside its name in the words of the page
        /// "Ausgänge" - "nur lesend", and what its row there says it waits
        /// for, off the same lists of the status -, the reason in the tag's
        /// tip; an output that is driven has none (decided on 2026-11-21).
        #[test]
        fn marks_an_output_only_read_or_waiting_with_the_tag_of_the_outputs_page() {
            let mut window = an_empty_editor(Opening::default().size(1240.0, 1600.0));
            outputs(
                &mut window,
                vec![
                    a_control(FRONT, json!({ "name": "Frontlüfter" })),
                    a_control(REAR, json!({ "name": "Hecklüfter" })),
                    a_control(PUMP, json!({ "name": "Pumpe" })),
                    a_control(SIDE, json!({ "name": "Seitenlüfter" })),
                    a_control(RADEON, json!({ "name": "Radeon" })),
                    a_control(CARD, json!({ "name": "Grafikkarte", "writable": false })),
                ],
            );
            if let Some(status) = window.model.status.as_mut() {
                status.unchecked = vec![REAR.to_owned()];
                status.awaiting_consent = vec![PUMP.to_owned()];
                status.unproven = vec![SIDE.to_owned()];
                status.uncheckable = vec![RADEON.to_owned()];
            }
            window.run(2);
            let speech = window.state.speech;
            assert_eq!(tag_after(&window, "Frontlüfter"), None);
            for (name, tag) in [
                ("Hecklüfter", speech.calibrate_first()),
                ("Pumpe", speech.consent_waiting()),
                ("Seitenlüfter", speech.prove_first()),
                ("Radeon", speech.consent_waiting()),
                ("Grafikkarte", speech.read_only_tag()),
            ] {
                assert_eq!(tag_after(&window, name).as_deref(), Some(tag), "{name}");
            }
            // An output can be driven: the head keeps every fan with the
            // BIOS.
            assert!(says(&window, &speech.profile_has_no_curve("Alltag", true)));
            // The reason in the tag's tip, as on the page "Ausgänge".
            let tag = window
                .painted()
                .into_iter()
                .find(|(text, _)| text == speech.read_only_tag())
                .map(|(_, rect)| rect)
                .expect("the tag");
            assert!(!says(&window, speech.output_read_only()));
            window.hover(tag.center());
            let until = window.time() + 0.7;
            window.leap_to(until);
            window.run(1);
            assert!(
                says(&window, speech.output_read_only()),
                "{:?}",
                window.texts()
            );
        }

        /// The copy's card is switched off where no other profile has a
        /// curve, as where there is no other profile, and in either case
        /// says why in its tip as well as to a screen reader (decided on
        /// 2026-11-21).
        #[test]
        fn the_copy_is_switched_off_where_no_other_profile_has_a_curve_and_says_why() {
            let mut window = an_editor(
                Opening::default(),
                json!({
                    "curves": [],
                    "profiles": [
                        a_profile("p1", json!({}), "Alltag"),
                        a_profile("p2", json!({}), "Nacht"),
                    ],
                    "active_profile": "p1",
                }),
            );
            let speech = window.state.speech;
            let copy = window.find(Role::Button, speech.copy_curve_from_profile());
            assert!(copy.disabled, "{copy:?}");
            assert_eq!(
                copy.description.as_deref(),
                Some(speech.no_other_profile_curve())
            );
            assert!(!says(&window, speech.no_other_profile_curve()));
            window.hover(copy.rect.center());
            let until = window.time() + 0.7;
            window.leap_to(until);
            window.run(1);
            assert!(says(&window, speech.no_other_profile_curve()));

            // The entry of "+" agrees with the card: switched off, for the
            // same reason.
            window.press(Role::Button, speech.add_curve());
            let items = window.find_all(Role::MenuItem);
            let entry = items.last().expect("the copy's entry");
            assert!(entry.disabled, "{entry:?}");
            assert_eq!(
                entry.description.as_deref(),
                Some(speech.no_other_profile_curve())
            );

            // The one profile: switched off, and its tip says there is no
            // other.
            let mut window = an_empty_editor(Opening::default());
            let copy = window.find(Role::Button, speech.copy_curve_from_profile());
            assert!(copy.disabled);
            window.hover(copy.rect.center());
            let until = window.time() + 0.7;
            window.leap_to(until);
            window.run(1);
            assert!(says(&window, speech.no_other_profile()));
        }

        /// From 900 px of room beside the cards the outputs stand beside the
        /// offers, on the right, from the same top - on the widest page, where
        /// the room is 980 px -; in a narrower room under them, from the same
        /// left, as at the window's opening size, where the room is 574 px
        /// (ADR-0275).
        #[test]
        fn the_outputs_stand_beside_the_offers_from_900_px_of_room_and_under_them_below() {
            let mut window = an_empty_editor(Opening::default().size(1900.0, 1200.0));
            let (offers, outputs) = offers_and_outputs(&window);
            assert!(outputs.min.x > offers.max.x, "{offers:?} {outputs:?}");
            assert!(
                (outputs.min.y - offers.min.y).abs() < 20.0,
                "{offers:?} {outputs:?}"
            );
            let wide = offer_cards(&window).len();
            assert_eq!(wide, crate::curves::making::TEMPLATES.len() + 2);

            window.resize(1240.0, 1200.0);
            window.run(3);
            let (offers, outputs) = offers_and_outputs(&window);
            assert!(outputs.min.y > offers.max.y, "{offers:?} {outputs:?}");
            assert!(
                outputs.min.x < offers.min.x + 20.0,
                "{offers:?} {outputs:?}"
            );
        }

        #[test]
        fn says_what_each_kind_does_before_it_is_chosen() {
            let mut window = an_editor_on("c3");
            let speech = window.state.speech;
            // Focused by a script in a window nobody has pressed in, as the
            // case focuses it.
            window.state.focus.unpressed();
            let mix = window.get_by_role_and_label(Role::RadioButton, speech.curve_kind("mix"));
            mix.focus();
            window.step();
            window.run(4);
            assert!(
                says(&window, speech.curve_kind_hint("mix")),
                "{:?}",
                window.texts()
            );
            // A combination is not the custom sensor of the same old name:
            // the line says what it combines.
            assert!(speech.curve_kind_hint("mix").contains("Kurven"));
        }

        // previewing a curve against an output (ADR-0111)

        /// The select over the plot whose name is `chosen`: its box.
        fn preview_choice(window: &Window, chosen: &str) -> crate::testing::Widget {
            window
                .find_all(Role::ComboBox)
                .into_iter()
                .find(|each| each.value.as_deref() == Some(chosen))
                .unwrap_or_else(|| {
                    panic!(
                        "no select showing {chosen}: {:?}",
                        window.find_all(Role::ComboBox)
                    )
                })
        }

        /// The output named `option` picked in the select showing `chosen`.
        fn pick(window: &mut Window, chosen: &str, option: &str) {
            let select = preview_choice(window, chosen);
            window.press_at(select.rect.center());
            window.press(Role::ListBoxOption, option);
            window.run(2);
        }

        #[test]
        fn lists_every_output_read_only_ones_too_and_preselects_the_follower() {
            let mut window = a_preview_editor("c1");
            let speech = window.state.speech;
            let front = speech.preview_option("Frontlüfter", true, true);
            let select = preview_choice(&window, &front);
            window.press_at(select.rect.center());
            let options: Vec<String> = window
                .find_all(Role::ListBoxOption)
                .into_iter()
                .map(|option| option.name)
                .collect();
            assert_eq!(
                options,
                [
                    speech.preview_none().to_owned(),
                    front,
                    speech.preview_option("Hecklüfter", false, true),
                    speech.preview_option("Pumpe", false, false),
                ]
            );
            // The follower is what is in force: drawn as before, and not
            // called a preview.
            assert!(!says(&window, &speech.preview_of("Frontlüfter")));
        }

        #[test]
        fn preselects_nothing_for_a_curve_no_output_follows_and_draws_no_limits() {
            let window = a_preview_editor("c3");
            let speech = window.state.speech;
            let _ = preview_choice(&window, speech.preview_none());
            let lead: String = speech
                .unreachable(35.0, true, SI)
                .chars()
                .take(12)
                .collect();
            assert!(
                !window.texts().iter().any(|text| text.starts_with(&lead)),
                "{:?}",
                window.texts()
            );
        }

        #[test]
        fn draws_the_chosen_output_s_zone_start_and_effective_column_called_a_preview() {
            let mut window = a_preview_editor("c3");
            let speech = window.state.speech;
            pick(
                &mut window,
                speech.preview_none(),
                &speech.preview_option("Hecklüfter", false, true),
            );
            assert_eq!(
                window
                    .state
                    .curve_editor
                    .previews
                    .against("c3", &[], controls_of(&window.model)),
                REAR
            );
            // The hatched zone under the rear fan's minimum, with its
            // caption; the line lifted onto it with the curve as set beside
            // it; the start duty over the range where it is more than the
            // line, with its caption.
            let curve = window
                .state
                .curve_editor
                .curves
                .curve()
                .cloned()
                .expect("c3");
            let against = derivations::against(
                Some(&curve),
                window.state.curve_editor.curves.draft(),
                controls_of(&window.model),
                &[],
                REAR,
            );
            assert!((against.shape.minimum - 35.0).abs() < 1e-9);
            assert!(painted(
                &window,
                &speech.unreachable(35.0, against.shape.may_stop, SI)
            ));
            assert!(crate::curves::shape::reshapes(
                &plotting::drawn(Some(&curve)),
                &against.shape
            ));
            assert!(painted(&window, &speech.starts_with(60.0, SI)));
            // Said beside the legend and over the column, so it is not
            // taken for what is in force.
            let preview = speech.preview_of("Hecklüfter");
            assert_eq!(
                window
                    .texts()
                    .iter()
                    .filter(|text| **text == preview)
                    .count(),
                2,
                "{:?}",
                window.texts()
            );
            // The first point asks for 20 and the rear fan cannot go below
            // 35: the first figure of the column.
            let column = window
                .texts()
                .into_iter()
                .skip_while(|text| *text != "1")
                .nth(5);
            assert_eq!(column.as_deref(), Some("35,0"), "{:?}", window.texts());
        }

        #[test]
        fn works_out_a_custom_sensor_that_is_not_applied_yet_and_says_so() {
            let mut window = a_preview_editor("c3");
            let speech = window.state.speech;
            let now = window.state.now;
            let curves = &mut window.state.curve_editor.curves;
            let id = curves
                .add_sensor("offset", "Versatz", &[READ.to_owned()], now)
                .expect("the offset sensor");
            let sensor = curves
                .custom_sensors()
                .iter()
                .find(|each| each.id() == id)
                .cloned()
                .expect("made");
            let mut shifted = serde_json::to_value(&sensor).expect("json");
            shifted["offset"] = json!({ "kind": "absolute", "celsius": 5 });
            curves.replace_sensor(
                serde_json::from_value(shifted).expect("a sensor"),
                false,
                now,
            );
            let mut quiet = serde_json::to_value(
                curves
                    .draft()
                    .map(|draft| draft.curves.iter().find(|each| each.id() == "c3").cloned()),
            )
            .expect("json");
            quiet["sensor"] = json!(id);
            curves.replace(serde_json::from_value(quiet).expect("a graph"), false, now);
            curves.choose(Some("c3".to_owned()));
            // The source's section and the operating point's open under
            // the graph, where the tag stands (ADR-0275).
            window.state.curve_folds = Folds::every_open();
            frame(
                &mut window,
                READ,
                42.0,
                &[
                    (Some(50.0), "curve"),
                    (Some(0.0), "auto"),
                    (Some(0.0), "auto"),
                ],
                None,
            );
            // 42 °C measured, five added - and marked as the window's own
            // number.
            let texts = window.texts();
            assert!(
                texts.iter().any(|text| text.contains("jetzt 47 °C")),
                "{texts:?}"
            );
            assert!(painted(&window, speech.computed_here()), "{texts:?}");
            // The curve has no follower and no preview: a target, and
            // nothing else.
            assert!(
                painted(&window, &speech.mark_computed(speech.plot_target())),
                "{texts:?}"
            );
            assert!(!painted(&window, speech.plot_actual()));
        }

        // a run of arrow keys on one point is one step

        /// The keyboard handed to a point of the plot, as a script focuses
        /// it: the sliders whose kind is a curve's point, by their order.
        fn focus_point(window: &mut Window, index: usize) {
            let role = window.state.speech.curve_point_role();
            let points = window.query_all_by(|node| {
                node.role() == Role::Slider && node.data().role_description() == Some(role)
            });
            let point = points.into_iter().nth(index).expect("the point");
            point.focus();
            window.step();
        }

        fn blur(window: &mut Window) {
            window.ctx().memory_mut(|memory| {
                if let Some(focused) = memory.focused() {
                    memory.surrender_focus(focused);
                }
            });
            window.run(2);
        }

        fn can_undo(window: &Window) -> bool {
            window.state.curve_editor.curves.undo_step().is_some()
        }

        #[test]
        fn does_not_cut_the_run_at_the_shift_held_for_a_big_step() {
            let mut window = an_editor_on("c3");
            focus_point(&mut window, 0);
            window.key(Key::ArrowUp);
            window.key_with(egui::Modifiers::SHIFT, Key::ArrowUp);
            undo(&mut window);
            assert_eq!(points_now(&window), Some(vec![[30.0, 20.0], [70.0, 50.0]]));
            assert!(!can_undo(&window));
        }

        #[test]
        fn starts_a_new_step_when_another_point_is_chosen() {
            let mut window = an_editor_on("c3");
            focus_point(&mut window, 0);
            window.key(Key::ArrowUp);
            window.key(Key::ArrowUp);
            focus_point(&mut window, 1);
            window.key(Key::ArrowDown);
            undo(&mut window);
            assert_eq!(points_now(&window), Some(vec![[30.0, 22.0], [70.0, 50.0]]));
            undo(&mut window);
            assert_eq!(points_now(&window), Some(vec![[30.0, 20.0], [70.0, 50.0]]));
            assert!(!can_undo(&window));
        }

        #[test]
        fn starts_a_new_step_once_the_point_has_lost_the_keyboard() {
            let mut window = an_editor_on("c3");
            focus_point(&mut window, 0);
            window.key(Key::ArrowUp);
            blur(&mut window);
            focus_point(&mut window, 0);
            window.key(Key::ArrowUp);
            undo(&mut window);
            assert_eq!(points_now(&window), Some(vec![[30.0, 21.0], [70.0, 50.0]]));
        }

        // target and actual on the plot

        fn mark_frame(window: &mut Window, outputs: &[(Option<f32>, &str)]) {
            frame(window, READ, 50.0, outputs, None);
        }

        /// What the surface is described by.
        fn described(window: &Window) -> String {
            window
                .find_all(Role::Application)
                .into_iter()
                .find_map(|surface| surface.description)
                .unwrap_or_default()
        }

        #[test]
        fn draws_the_dot_inside_the_ring_where_the_output_gets_what_the_curve_asks() {
            let mut window = a_marked_editor("c1");
            mark_frame(
                &mut window,
                &[
                    (Some(35.0), "curve"),
                    (None, "hardware"),
                    (None, "hardware"),
                ],
            );
            let speech = window.state.speech;
            assert!(
                painted(&window, &speech.right_now(50.0, 35.0, SI)),
                "{:?}",
                window.texts()
            );
            // Both at one duty, said once each.
            assert_eq!(
                described(&window),
                speech.now_said(50.0, Some(35.0), Some(35.0), None, SI)
            );
            // Both named in the legend, each by what it shows.
            assert!(painted(&window, speech.plot_target()));
            assert!(painted(&window, speech.plot_actual()));
        }

        #[test]
        fn says_the_frame_s_reason_where_they_part_and_says_it_to_a_screen_reader_too() {
            let mut window = a_marked_editor("c1");
            mark_frame(
                &mut window,
                &[
                    (Some(100.0), "emergency"),
                    (None, "hardware"),
                    (None, "hardware"),
                ],
            );
            let speech = window.state.speech;
            let why = speech.reason("emergency", Some(100.0), FRONT);
            assert!(
                painted(
                    &window,
                    &speech.right_now_apart(50.0, 35.0, Some(100.0), &why, SI)
                ),
                "{:?}",
                window.texts()
            );
            assert!(speech.reason_why("emergency", Some(100.0), FRONT).is_some());
            assert_eq!(
                described(&window),
                speech.now_said(50.0, Some(35.0), Some(100.0), Some(&why), SI)
            );
        }

        #[test]
        fn explains_a_lagging_duty_and_one_the_draft_has_not_applied_yet() {
            let mut window = a_marked_editor("c1");
            mark_frame(
                &mut window,
                &[
                    (Some(40.0), "curve"),
                    (None, "hardware"),
                    (None, "hardware"),
                ],
            );
            let speech = window.state.speech;
            assert!(painted(
                &window,
                &speech.right_now_apart(50.0, 35.0, Some(40.0), speech.actual_lags(), SI)
            ));
            // The draft now asks for more at 50 °C; the service still runs
            // what is stored.
            let now = window.state.now;
            window.state.curve_editor.curves.replace(
                serde_json::from_value(a_graph("c1", "Prozessor", 90.0, READ)).expect("a graph"),
                false,
                now,
            );
            window.run(2);
            assert!(
                window
                    .texts()
                    .iter()
                    .any(|text| text.contains(speech.actual_unapplied())),
                "{:?}",
                window.texts()
            );
        }

        #[test]
        fn marks_no_actual_for_an_output_with_its_board_and_says_where_it_is() {
            let mut window = a_marked_editor("c1");
            mark_frame(
                &mut window,
                &[(None, "blind"), (None, "hardware"), (None, "hardware")],
            );
            let speech = window.state.speech;
            let why = speech.reason("blind", None, FRONT);
            assert!(painted(
                &window,
                &speech.right_now_apart(50.0, 35.0, None, &why, SI)
            ));
            assert!(painted(&window, speech.plot_target()));
            assert!(!painted(&window, speech.plot_actual()));
        }

        #[test]
        fn reads_the_previewed_output_and_names_another_curve_as_its_reason() {
            let mut window = a_marked_editor("c3");
            let speech = window.state.speech;
            pick(
                &mut window,
                speech.preview_none(),
                &speech.preview_option("Hecklüfter", false, true),
            );
            mark_frame(
                &mut window,
                &[
                    (Some(35.0), "curve"),
                    (Some(45.0), "curve"),
                    (None, "hardware"),
                ],
            );
            // The rear fan's own curve gives it 45; this one would give it
            // 35.
            assert!(
                painted(
                    &window,
                    &speech.right_now_apart(
                        50.0,
                        35.0,
                        Some(45.0),
                        speech.actual_other_curve(),
                        SI
                    )
                ),
                "{:?}",
                window.texts()
            );
        }

        #[test]
        fn marks_only_the_target_for_a_curve_no_output_follows() {
            let mut window = a_marked_editor("c3");
            mark_frame(
                &mut window,
                &[
                    (Some(35.0), "curve"),
                    (Some(45.0), "curve"),
                    (None, "hardware"),
                ],
            );
            let speech = window.state.speech;
            assert!(painted(&window, &speech.right_now(50.0, 35.0, SI)));
            assert!(painted(&window, speech.plot_target()));
            assert!(!painted(&window, speech.plot_actual()));
        }

        // the profiles as tabs (ADR-0193)

        /// The names of the curves listed, in their order: the cards'
        /// buttons, each named by its curve and described by the sentence
        /// of its fans (`curve_cards.rs`).
        fn listed(window: &Window) -> Vec<String> {
            let speech = window.state.speech;
            let none = speech.fans_listed(&[]);
            let some = speech.fans_listed(&["\u{0}"]);
            let (lead, _) = some.split_once('\u{0}').unwrap_or_default();
            window
                .find_all(Role::Button)
                .into_iter()
                .filter(|button| {
                    button
                        .description
                        .as_deref()
                        .is_some_and(|said| said == none || said.starts_with(lead))
                })
                .map(|button| button.name)
                .collect()
        }

        /// The tab of a profile, by its name.
        fn tab(window: &Window, name: &str) -> crate::testing::Widget {
            window.find(Role::Button, name)
        }

        /// A tab's menu opened by its button, as a press opens it.
        fn menu(window: &mut Window, profile: &str) -> Vec<crate::testing::Widget> {
            let named = window.state.speech.profile_menu(profile);
            window.press(Role::Button, &named);
            window.find_all(Role::MenuItem)
        }

        fn item(items: &[crate::testing::Widget], word: &str) -> crate::testing::Widget {
            items
                .iter()
                .find(|each| each.name.starts_with(word))
                .cloned()
                .unwrap_or_else(|| panic!("no entry {word} in {items:?}"))
        }

        fn shown_tab_has_dot(window: &Window, name: &str) -> bool {
            let good = window.state.palette().good;
            window.colours_in(tab(window, name).rect).contains(&good)
        }

        #[test]
        fn opens_on_the_running_profile_with_its_dot_and_lists_that_profile_s_curves_alone() {
            let window = a_profile_page(&[Right::Read, Right::Operate]);
            assert!(tab(&window, "Alltag").current);
            assert!(!tab(&window, "Nacht").current);
            assert!(shown_tab_has_dot(&window, "Alltag"));
            assert!(!shown_tab_has_dot(&window, "Nacht"));
            assert_eq!(listed(&window), ["Prozessor", "Leise"]);
            // The curve at work on the workbench, as the page opened before.
            assert_eq!(
                window.state.curve_editor.curves.chosen.as_deref(),
                Some("c1")
            );
            let speech = window.state.speech;
            assert!(!says(&window, &speech.profile_not_running("Alltag", None)));
        }

        #[test]
        fn shows_another_profile_with_its_own_curves_marks_its_tab_and_says_what_runs() {
            let mut window = a_profile_page(&[Right::Read, Right::Operate]);
            window.press(Role::Button, "Nacht");
            assert_eq!(listed(&window), ["Stille"]);
            assert_eq!(
                window.state.curve_editor.curves.chosen.as_deref(),
                Some("c5")
            );
            assert!(tab(&window, "Nacht").current);
            // Underlined in the colour of a profile that does not run.
            let warn = window.state.palette().warn;
            assert!(
                window
                    .colours_in(tab(&window, "Nacht").rect.expand(2.0))
                    .contains(&warn)
            );
            let speech = window.state.speech;
            assert!(says(
                &window,
                &speech.profile_not_running("Nacht", Some("Alltag"))
            ));
            assert!(
                window
                    .try_find(Role::Link, &speech.activate_named("Nacht"))
                    .is_some()
            );
        }

        #[test]
        fn makes_an_empty_profile_which_says_so_and_offers_what_to_start_from() {
            let mut window = a_profile_page(&[Right::Read, Right::Operate]);
            let speech = window.state.speech;
            window.press(Role::Button, speech.new_profile());
            window.run(1);
            window.type_text("Leer");
            window.press(Role::RadioButton, speech.profile_empty());
            window.press(Role::Button, speech.create_profile());
            window.run(2);
            assert_eq!(listed(&window), Vec::<String>::new());
            assert_eq!(window.state.curve_editor.curves.chosen, None);
            assert!(says(&window, &speech.profile_has_no_curve("Leer", true)));
            // The copy's card takes a press where other profiles have
            // curves, and says nothing of why not.
            let copy = window.find(Role::Button, speech.copy_curve_from_profile());
            assert!(!copy.disabled && copy.description.is_none(), "{copy:?}");
            // A curve made there is that profile's.
            window.press(Role::Button, speech.template_name("leise"));
            assert_eq!(
                window
                    .state
                    .curve_editor
                    .curves
                    .curve()
                    .map(CurveDef::profile),
                Some("leer")
            );
        }

        #[test]
        fn deletes_a_profile_after_a_question_naming_its_curves_which_go_with_it() {
            let mut window = a_profile_page(&[Right::Read, Right::Operate]);
            window.press(Role::Button, "Nacht");
            let speech = window.state.speech;
            let items = menu(&mut window, "Nacht");
            window.press_at(item(&items, speech.profile_delete_ask()).rect.center());
            window.run(1);
            assert!(says(&window, &speech.delete_profile_question("Nacht")));
            assert!(says(&window, &speech.profile_delete_body(&["Stille"])));
            assert!(!window.state.curve_editor.curves.dirty());
            window.press(Role::Button, speech.profile_delete());
            window.run(2);
            assert!(window.try_find(Role::Button, "Nacht").is_none());
            assert!(
                window
                    .state
                    .curve_editor
                    .curves
                    .draft()
                    .is_some_and(|draft| draft.curves.iter().all(|each| each.id() != "c5"))
            );
            // Back on the running profile.
            assert!(tab(&window, "Alltag").current);
            assert_eq!(listed(&window), ["Prozessor", "Leise"]);
        }

        #[test]
        fn keeps_the_running_profile_and_the_last_one_each_with_its_reason_in_the_menu() {
            let mut window = a_profile_page(&[Right::Read, Right::Operate]);
            let speech = window.state.speech;
            let items = menu(&mut window, "Alltag");
            let remove = item(&items, speech.profile_delete_ask());
            assert!(remove.disabled);
            assert!(
                remove
                    .description
                    .as_deref()
                    .is_some_and(|said| said.contains(speech.delete_running())),
                "{remove:?}"
            );
            let activate = item(&items, speech.activate());
            assert!(
                activate
                    .description
                    .as_deref()
                    .is_some_and(|said| said.contains(speech.already_running())),
                "{activate:?}"
            );
            window.press_at(remove.rect.center());
            window.run(1);
            assert_eq!(window.state.curve_editor.deleting_profile, None);
            assert!(!window.state.curve_editor.curves.dirty());
        }

        // the bars over the page (ADR-0193)

        #[test]
        fn holds_aktivieren_while_changes_are_open_in_the_bar_and_in_the_menu_and_says_why() {
            let mut window = a_profile_page(&[Right::Read, Right::Operate]);
            window.press(Role::Button, "Nacht");
            rename(&mut window, "c5", "Ganz still");
            let speech = window.state.speech;
            let _ = window.asked();
            assert!(
                window
                    .find(Role::Link, &speech.activate_named("Nacht"))
                    .disabled
            );
            let items = menu(&mut window, "Nacht");
            let activate = item(&items, speech.activate());
            assert!(activate.disabled);
            assert!(
                activate
                    .description
                    .as_deref()
                    .is_some_and(|said| said.contains(speech.activate_after_apply())),
                "{activate:?}"
            );
            window.press_at(activate.rect.center());
            window.run(1);
            assert!(
                !window
                    .asked()
                    .iter()
                    .any(|request| request.method == "profiles.activate")
            );
        }

        /// The tabs' group, "+ Profil", each tab's menu button and the field
        /// a profile is renamed in are named in the window's words, as
        /// every word of the tabs is (`PROFILE_TABS`, `NEW_PROFILE`,
        /// `profile_menu`, `profile_name_for`): in English in an English
        /// window, not in the process's German.
        #[test]
        fn names_the_tabs_controls_in_the_window_s_words() {
            let mut window = an_editor(
                Opening::default().english(),
                json!({
                    "curves": [a_graph("c1", "Prozessor", 50.0, READ)],
                    "profiles": [a_profile("p1", json!({}), "Alltag")],
                    "active_profile": "p1",
                }),
            );
            let speech = window.state.speech;
            assert!(
                window
                    .try_find(Role::Group, speech.profile_tabs())
                    .is_some()
            );
            assert!(
                window
                    .try_find(Role::Button, speech.new_profile())
                    .is_some()
            );
            let menu = speech.profile_menu("Alltag");
            assert!(window.try_find(Role::Button, &menu).is_some(), "{menu}");
            window.state.curve_editor.tabs.renaming = Some(("p1".to_owned(), "Alltag".to_owned()));
            window.run(2);
            let field = speech.profile_name_for("Alltag");
            assert!(
                window
                    .widgets()
                    .iter()
                    .any(|each| each.role == Role::TextInput && each.name == field),
                "{field} in {:#?}",
                window.spoken()
            );
        }

        #[test]
        fn locks_aktivieren_without_the_right_to_operate() {
            let mut window = a_profile_page(&[Right::Read]);
            window.press(Role::Button, "Nacht");
            let speech = window.state.speech;
            let word = window.find(Role::Link, &speech.activate_named("Nacht"));
            assert!(word.disabled);
            // The mark after it, that says why, named after it.
            let mark = window
                .find_all(Role::Button)
                .into_iter()
                .filter(|each| each.name == speech.explanation_of(&word.name))
                .min_by(|a, b| {
                    let off = |each: &crate::testing::Widget| {
                        (each.rect.center().y - word.rect.center().y).abs()
                            + (each.rect.min.x - word.rect.max.x).abs()
                    };
                    off(a).total_cmp(&off(b))
                })
                .expect("the mark");
            window.press_at(mark.rect.center());
            window.run(1);
            assert!(
                says(&window, speech.needs_operate_profile()),
                "{:?}",
                window.texts()
            );
        }

        // Lüfter dieser Kurve (ADR-0193)

        #[test]
        fn offers_no_plus_where_the_machine_reports_no_output_hwcockpit_may_write_and_says_so() {
            for holding in ["no_control", "no_writable_control"] {
                let mut window = a_profile_page(&[Right::Read, Right::Operate]);
                let speech = window.state.speech;
                // A curve no fan follows any more, on the machine as the
                // status bar sees it.
                window.press(Role::Button, &speech.release_fan("Frontlüfter", FRONT));
                if let Some(status) = window.model.status.as_mut() {
                    status.regulating = false;
                    status.holding = Some(holding.to_owned());
                }
                window.run(2);
                assert_eq!(
                    window.try_find(Role::Button, speech.add_fans()),
                    None,
                    "{holding}"
                );
                assert!(says(&window, speech.no_output_to_control()), "{holding}");
                assert!(!says(&window, speech.no_fans_yet()), "{holding}");

                // And back as soon as the service has an output to drive.
                if let Some(status) = window.model.status.as_mut() {
                    status.regulating = true;
                    status.holding = None;
                }
                window.run(2);
                assert!(window.try_find(Role::Button, speech.add_fans()).is_some());
            }
        }

        // the editor's graph in °F, mounted

        /// The editor in German in °F with one graph on the processor,
        /// followed by the first output, with a hysteresis in kelvin.
        fn in_fahrenheit(hysteresis: f64) -> Window {
            let mut opening = Opening::default();
            opening.preferences.temperature_unit = Some("fahrenheit".to_owned());
            let mut curve = a_graph("c1", "Prozessor", 50.0, READ);
            curve["hysteresis"] = json!({ "celsius": hysteresis, "ignore_at_limits": true });
            let mut window = an_editor(
                opening,
                json!({
                    "curves": [curve],
                    "profiles": [a_profile("p1", json!({ FRONT: { "mode": "curve", "curve": "c1" } }), "Alltag")],
                    "active_profile": "p1",
                }),
            );
            outputs(
                &mut window,
                vec![a_control(
                    FRONT,
                    json!({ "name": "Frontlüfter", "min_duty": 0 }),
                )],
            );
            window
                .state
                .curve_editor
                .curves
                .choose(Some("c1".to_owned()));
            window.run(2);
            window
        }

        #[test]
        fn takes_three_fahrenheit_steps_back_with_one_undo_to_the_exact_celsius() {
            let mut window = in_fahrenheit(0.0);
            focus_point(&mut window, 0);
            for _ in 0..3 {
                window.key(Key::ArrowRight);
            }
            // 86 °F and three to the right: 89 °F, stored as the °C it is.
            let locale = *window.state.speech.locale();
            let first = points_now(&window).expect("a graph")[0][0];
            assert!((locale.to_field(first) - 89.0).abs() < 1e-9, "{first}");
            window.ctrl(Key::Z);
            assert_eq!(points_now(&window), Some(vec![[30.0, 20.0], [70.0, 50.0]]));
            assert!(!can_undo(&window));
        }

        #[test]
        fn puts_a_point_moved_in_fahrenheit_back_on_escape() {
            let mut window = in_fahrenheit(0.0);
            focus_point(&mut window, 1);
            window.key_with(egui::Modifiers::SHIFT, Key::ArrowLeft);
            window.key(Key::ArrowLeft);
            window.key(Key::Escape);
            assert_eq!(
                points_now(&window).map(|points| points[1]),
                Some([70.0, 50.0])
            );
            assert!(!can_undo(&window));
        }

        #[test]
        fn says_target_and_actual_at_the_reading_in_fahrenheit() {
            let mut window = in_fahrenheit(0.0);
            // 50 °C is 122 °F; the curve asks for 35 % there, the emergency
            // runs 100 %.
            frame(&mut window, READ, 50.0, &[(Some(100.0), "emergency")], None);
            let speech = window.state.speech;
            let why = speech.reason("emergency", Some(100.0), FRONT);
            let said = speech.right_now_apart(50.0, 35.0, Some(100.0), &why, SI);
            assert!(said.contains("jetzt 122 °F"), "{said}");
            assert!(painted(&window, &said), "{:?}", window.texts());
            assert!(!described(&window).contains("°C"));
        }

        #[test]
        fn draws_the_band_of_the_hysteresis_on_the_fahrenheit_axis_and_says_it_in_fahrenheit() {
            // 2.5 K of hysteresis is 4.5 °F.
            let mut window = in_fahrenheit(2.5);
            // The curve holds 45 °C (113 °F, 31.25 %) while the sensor reads
            // 46.5 °C.
            frame(
                &mut window,
                READ,
                46.5,
                &[(Some(31.25), "curve")],
                Some(45.0),
            );
            let speech = window.state.speech;
            // 46.5 °C is 1 K short of the warm edge: 1.8 °F, a difference
            // without the 32 °F.
            assert_eq!(
                speech.hysteresis_holds(1.0),
                "Hysterese, noch 1,8 °F bis zur Reaktion"
            );
            let texts = window.texts();
            assert!(
                texts
                    .iter()
                    .any(|text| text.contains("jetzt 116 °F → 31 %")),
                "{texts:?}"
            );
            assert!(painted(&window, &speech.hysteresis_holds(1.0)), "{texts:?}");
            let band = speech.band_said(45.0, 42.5, 47.5, 1.0);
            assert_eq!(
                band,
                "Die Kurve hält 113 °F; ihr Hystereseband reicht von 108,5 °F bis 117,5 °F, noch 1,8 °F bis zur Reaktion."
            );
            let said = described(&window);
            assert!(said.ends_with(&band), "{said}");
            assert!(!said.contains("°C"), "{said}");
            assert!(
                !said
                    .split_whitespace()
                    .any(|word| word == "K" || word == "K,"),
                "{said}"
            );
        }

        // What was begun and not acted on yet, through a window closed to the
        // tray (ADR-0226)

        /// Whether the window shows a control whose value is `value`.
        fn showing(window: &Window, value: &str) -> bool {
            window
                .widgets()
                .iter()
                .any(|widget| widget.value.as_deref() == Some(value))
        }

        /// The select whose value is `value`.
        fn select_showing(window: &Window, value: &str) -> crate::testing::Widget {
            window
                .find_all(Role::ComboBox)
                .into_iter()
                .find(|each| each.value.as_deref() == Some(value))
                .unwrap_or_else(|| {
                    panic!(
                        "no select showing {value}: {:?}",
                        window.find_all(Role::ComboBox)
                    )
                })
        }

        /// An input picked under "Eingabe hinzufügen" of a mix curve stays
        /// picked past the frame it was picked in - "Hinzufügen" comes on -,
        /// outlasts the tray, and is taken in by "Hinzufügen".
        #[test]
        fn an_input_picked_for_a_mix_curve_comes_to_its_button_and_outlasts_the_tray() {
            let mut window = an_editor_on("m1");
            let speech = window.state.speech;
            let add = select_showing(&window, "–");
            window.press_at(add.rect.center());
            window.press(Role::ListBoxOption, "Leise");
            window.run(2);
            assert!(select_showing(&window, "Leise").rect.is_positive());
            assert!(
                !window.find(Role::Button, speech.add_word()).disabled,
                "Hinzufügen comes on"
            );

            window.reopen();
            window.past_start();
            window
                .state
                .curve_editor
                .curves
                .choose(Some("m1".to_owned()));
            window.run(2);
            assert!(select_showing(&window, "Leise").rect.is_positive());
            assert!(!window.find(Role::Button, speech.add_word()).disabled);

            window.press(Role::Button, speech.add_word());
            window.run(2);
            let inputs = match window.state.curve_editor.curves.curve() {
                Some(CurveDef::Mix { curves, .. }) => curves.clone(),
                other => panic!("the mix on the workbench, not {other:?}"),
            };
            assert_eq!(inputs, ["c1", "c3"]);
            assert!(select_showing(&window, "–").rect.is_positive());
            assert!(window.find(Role::Button, speech.add_word()).disabled);
            assert!(window.state.curve_picks.mix_inputs.is_empty());
        }

        #[test]
        fn the_questions_for_a_new_sensor_outlast_the_tray() {
            let mut window = an_editor_on("c1");
            let speech = window.state.speech;
            window.press(Role::Button, speech.new_sensor());
            window.type_text("Wasser");
            window.run(1);
            let first = speech.custom_type(crate::custom::CUSTOM_TYPES[0]);
            let second = speech.custom_type(crate::custom::CUSTOM_TYPES[1]);
            let kind = select_showing(&window, first);
            window.press_at(kind.rect.center());
            window.press(Role::ListBoxOption, second);
            window.run(2);
            assert!(showing(&window, "Wasser"), "{:#?}", window.spoken());
            assert!(showing(&window, second));

            window.reopen();
            window.past_start();
            assert!(showing(&window, "Wasser"), "{:#?}", window.spoken());
            assert!(showing(&window, second));
            assert_eq!(window.try_find(Role::Button, speech.new_sensor()), None);
        }

        #[test]
        fn an_input_picked_for_a_custom_sensor_outlasts_the_tray() {
            let mut window = an_editor(
                Opening::default(),
                json!({
                    "curves": [a_graph("c1", "Prozessor", 50.0, READ)],
                    "sensors": { "custom": [{
                        "type": "mix", "id": "custom/mix", "name": "Mischung",
                        "operation": "max", "sensors": [READ]
                    }] },
                    "profiles": [a_profile("p1", json!({}), "Alltag")],
                    "active_profile": "p1",
                }),
            );
            chosen_sensor(&mut window.state, "custom/mix");
            window.run(2);
            let add = select_showing(&window, "–");
            window.press_at(add.rect.center());
            let option = window
                .find_all(Role::ListBoxOption)
                .into_iter()
                .find(|option| option.name != "–")
                .unwrap_or_else(|| panic!("an input to add in {:#?}", window.spoken()));
            window.press_at(option.rect.center());
            window.run(2);
            let picked = select_showing(&window, &option.name);
            assert!(picked.rect.is_positive());

            window.reopen();
            window.past_start();
            chosen_sensor(&mut window.state, "custom/mix");
            window.run(2);
            assert!(showing(&window, &option.name), "{:#?}", window.spoken());
        }

        #[test]
        fn the_fans_ticked_for_a_curve_outlast_the_tray() {
            let mut window = a_profile_page(&[Right::Read, Right::Operate]);
            let speech = window.state.speech;
            window.press(Role::Button, speech.add_fans());
            let in_sheet = |window: &Window| {
                window
                    .under(Role::Dialog, speech.add_fans())
                    .into_iter()
                    .filter(|each| each.role == Role::CheckBox)
                    .collect::<Vec<_>>()
            };
            let offered = in_sheet(&window)
                .into_iter()
                .find(|each| !each.disabled)
                .unwrap_or_else(|| panic!("a fan to tick in {:#?}", window.spoken()));
            window.press_at(offered.rect.center());
            window.run(2);
            let ticked = |window: &Window| {
                in_sheet(window)
                    .into_iter()
                    .filter(|each| each.toggled == Some(egui::accesskit::Toggled::True))
                    .map(|each| each.name)
                    .collect::<Vec<_>>()
            };
            assert_eq!(ticked(&window), std::slice::from_ref(&offered.name));

            window.reopen();
            window.past_start();
            assert_eq!(ticked(&window), [offered.name]);
        }
    }
}

/// The curve editor on the tests' window with a configuration and outputs
/// of its own, for the tests of the page and of its parts.
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) mod on_the_page {
    use hwcockpit_config::Config;
    use hwcockpit_ipc::ControlInfo;
    use serde_json::{Value, json};

    use super::CurveEditor;
    use crate::contents::tests::a_config;
    use crate::curves::Pair;
    use crate::curves::math::pairs;
    use crate::testing::{Opening, Window};

    /// The page's address.
    pub(crate) const PAGE: &str = "rules/profiles-and-curves";

    /// The temperature the cases' curves read where a frame says what it
    /// reads: the made-up processor's package (`PACKAGE` of
    /// `mock/machine.rs`).
    pub(crate) const READ: &str = "cpu/0/temp/package";

    /// A graph: 20 % at 30 °C to `percent` at 70 °C, no hysteresis, in
    /// `p1`.
    pub(crate) fn a_graph(id: &str, name: &str, percent: f64, sensor: &str) -> Value {
        json!({
            "profile": "p1", "type": "graph", "id": id, "name": name, "sensor": sensor,
            "points": [[30, 20], [70, percent]],
            "hysteresis": { "celsius": 0, "ignore_at_limits": true }
        })
    }

    /// The configuration where the bridge would have delivered it, at its
    /// revision.
    pub(crate) fn stored(window: &mut Window, config: Config) {
        let revision = config.revision;
        let read = hwcockpit_ipc::ConfigResult {
            revision,
            config,
            withheld: Vec::new(),
            board: None,
        };
        if let Some(profiles) = window.model.profiles.as_mut() {
            profiles.stored = Some(crate::bridge::Stored(std::sync::Arc::new(read)));
        }
    }

    /// The window opened on the page - as wide as `opening` says, at least
    /// 1200 px high: 1240 by 1200 as the tests open it -, with `parts` laid
    /// over an empty configuration of revision 3, read by an editor that
    /// has read nothing before.
    pub(crate) fn an_editor(opening: Opening, parts: Value) -> Window {
        let size = opening.size;
        let mut window = opening.page(PAGE).size(size.x, size.y.max(1200.0)).open();
        let mut whole = json!({ "revision": 3 });
        if let (Some(base), Value::Object(parts)) = (whole.as_object_mut(), parts) {
            base.extend(parts);
        }
        stored(&mut window, a_config(whole));
        window.state.curve_editor = CurveEditor::default();
        window.run(2);
        window
    }

    /// The machine's outputs made these, none of them driven yet.
    pub(crate) fn outputs(window: &mut Window, controls: Vec<ControlInfo>) {
        window.model.controls = Some(vec![(None, "hardware".to_owned()); controls.len()]);
        if let Some(layout) = window.model.layout.as_mut() {
            layout.controls = controls;
        }
        window.run(2);
    }

    /// One cycle: `sensor` reads `celsius`, each output gets what
    /// `outputs` says and why, and the first one's curve holds `held` where
    /// the frame says so.
    pub(crate) fn frame(
        window: &mut Window,
        sensor: &str,
        celsius: f64,
        outputs: &[(Option<f32>, &str)],
        held: Option<f64>,
    ) {
        let at = window
            .model
            .sensors
            .iter()
            .position(|each| each.id == sensor)
            .unwrap_or_else(|| panic!("no sensor {sensor}"));
        if let Some(now) = window.model.now.get_mut(at) {
            *now = Some(celsius);
        }
        window.model.controls = Some(
            outputs
                .iter()
                .map(|(duty, reason)| (*duty, (*reason).to_owned()))
                .collect(),
        );
        window.model.held = held.map(|held| [(0, held)].into()).unwrap_or_default();
        window.run(2);
    }

    /// The points of the graph on the workbench.
    pub(crate) fn points_now(window: &Window) -> Option<Vec<Pair>> {
        match window.state.curve_editor.curves.curve() {
            Some(hwcockpit_config::CurveDef::Graph { points, .. }) => Some(pairs(points)),
            _ => None,
        }
    }

    /// Whether the window paints this sentence, over as many lines as it
    /// takes.
    pub(crate) fn says(window: &Window, sentence: &str) -> bool {
        let plain = |text: &str| text.split_whitespace().collect::<String>();
        plain(&window.texts().join(" ")).contains(&plain(sentence))
    }

    /// The section of the curve's settings under `heading` opened by a press on
    /// its band, where it is shut (ADR-0275).
    pub(crate) fn unfold(window: &mut Window, heading: &str) {
        let band = window.find(egui::accesskit::Role::Button, heading);
        if band.expanded == Some(false) {
            window.press_at(band.rect.center());
        }
        assert_eq!(
            window.find(egui::accesskit::Role::Button, heading).expanded,
            Some(true),
            "{heading}"
        );
    }
}

/// Pressed on the window against the made-up service (`testing.rs`): undo
/// and redo from
/// the keyboard over a curve and over a custom sensor, the two reloads
/// pressed and under the pointer, and a stored curve that falls marked and
/// banded with nothing pressed but the curves' names. Where the pair of
/// undo and redo stands in its two bars is the pictures'.
#[cfg(test)]
#[cfg(feature = "mock")]
mod as_pressed {
    use egui::accesskit::Role;
    use egui::{Key, pos2};
    use egui_kittest::kittest::Queryable;

    use super::on_the_page::{says, stored, unfold};
    use crate::bridge::{Failure, FailureCode};
    use crate::mock::address::{Address, CurveWord};
    use crate::pages::curve_editor::CurveEditor;
    use crate::testing::{CTRL, Opening, Window};

    const POINT: &str = "Stützpunkt 3 von 5";
    const STORED: &str = "62 °C, 38 Prozent";
    const MOVED: &str = "62 °C, 39 Prozent";
    /// The custom sensor of the made-up configuration (`mock/config.rs`).
    const SENSOR: &str = "CPU gemittelt";

    /// The editor in a window tall enough for the curve's limits under
    /// its graph, its table and the bands over them (ADR-0275).
    fn editor(address: Address) -> Window {
        let mut window = Opening::default()
            .address(address)
            .page("rules/profiles-and-curves")
            .size(1240.0, 1800.0)
            .open();
        window.answer_from_mock();
        window
    }

    fn point(window: &Window) -> Option<String> {
        window.find(Role::Slider, POINT).value
    }

    /// The curve "CPU" on the workbench, its limits opened.
    fn to_curve(window: &mut Window) {
        window.press(Role::Button, "CPU");
        assert!(window.try_find(Role::Slider, POINT).is_some());
        let limits = window.state.speech.limits();
        unfold(window, limits);
    }

    /// The custom sensor on the workbench, by the first button that names
    /// it.
    fn to_sensor(window: &mut Window) {
        let row = window
            .find_all(Role::Button)
            .into_iter()
            .find(|button| button.name.contains(SENSOR))
            .unwrap_or_else(|| panic!("a button naming {SENSOR}"))
            .rect;
        window.press_at(row.center());
        assert_eq!(window.find(Role::Heading, SENSOR).level, Some(1));
    }

    /// One step on the stack: the third point of "CPU", one per cent up.
    fn change(window: &mut Window) {
        to_curve(window);
        assert_eq!(point(window).as_deref(), Some(STORED));
        window.get_by_role_and_label(Role::Slider, POINT).focus();
        window.step();
        window.key(Key::ArrowUp);
        assert_eq!(point(window).as_deref(), Some(MOVED));
    }

    /// A button given the keyboard, by its name.
    fn focus(window: &mut Window, name: &str) {
        window.get_by_role_and_label(Role::Button, name).focus();
        window.step();
        assert_eq!(
            window.focused().map(|widget| widget.name).as_deref(),
            Some(name)
        );
    }

    /// "Ctrl+Z and Ctrl+Y step from the keyboard, over a custom sensor as
    /// well": over the point, back and forward; with the sensor's bar over
    /// the workbench and the keyboard on its undo - a button, no field - the
    /// keys are the window's and bring the curve back with its step.
    #[test]
    fn ctrl_z_and_ctrl_y_step_from_the_keyboard_over_a_custom_sensor_as_well() {
        let mut window = editor(Address::PLAIN);
        change(&mut window);
        window.ctrl(Key::Z);
        assert_eq!(point(&window).as_deref(), Some(STORED));
        window.ctrl(Key::Y);
        assert_eq!(point(&window).as_deref(), Some(MOVED));

        let speech = window.state.speech;
        to_sensor(&mut window);
        focus(&mut window, speech.undo());
        window.ctrl(Key::Z);
        assert_eq!(point(&window).as_deref(), Some(STORED));

        to_sensor(&mut window);
        focus(&mut window, speech.redo());
        window.key_with(CTRL, Key::Y);
        assert_eq!(point(&window).as_deref(), Some(MOVED));
    }

    /// "the reload under a configuration that did not load is a bar button
    /// of at least the smallest size": the alert's "Neu laden" is
    /// `TARGET` each way at least, filled as a bar button is, and filled
    /// otherwise under the pointer.
    #[test]
    fn the_reload_under_a_configuration_that_did_not_load_is_a_bar_button() {
        let mut window = editor(Address::PLAIN);
        if let Some(profiles) = window.model.profiles.as_mut() {
            profiles.stored = None;
        }
        window.model.unread = Some(Failure::of(FailureCode::Unauthorized));
        window.state.curve_editor = CurveEditor::default();
        window.run(2);
        let speech = window.state.speech;
        assert!(
            window.find_all(Role::Alert).iter().any(|alert| alert
                .name
                .contains("Die Konfiguration ließ sich nicht laden.")),
            "{:#?}",
            window.find_all(Role::Alert)
        );
        let reload = window.find(Role::Button, speech.reload()).rect;
        assert!(
            reload.width() >= crate::look::TARGET && reload.height() >= crate::look::TARGET,
            "{reload:?}"
        );
        let palette = window.state.palette();
        window.hover(pos2(2.0, 2.0));
        window.run(1);
        assert!(
            window
                .colours_in(reload.shrink(2.0))
                .contains(&palette.bg_row)
        );
        window.hover(reload.center());
        window.run(1);
        assert!(
            window
                .colours_in(reload.shrink(2.0))
                .contains(&palette.bg_row_hot)
        );
    }

    /// "the reload in the notice of a change made elsewhere is a link the
    /// pointer does not fill": a store elsewhere under an unsaved draft is
    /// said with "Neu laden" as a link; under the pointer it is painted as
    /// it is at rest, with no fill of a row; and a press asks first
    /// (ADR-0243) - "Abbrechen" leaves everything as it was, "Neu laden"
    /// puts what is stored in place, the notice goes, and the draft is one
    /// Ctrl+Z away.
    #[test]
    fn the_reload_in_the_notice_of_a_change_made_elsewhere_is_a_link_the_pointer_does_not_fill() {
        let mut window = editor(Address::PLAIN);
        change(&mut window);
        let saved = window
            .state
            .curve_editor
            .curves
            .saved()
            .cloned()
            .unwrap_or_else(|| panic!("a stored configuration"));
        stored(
            &mut window,
            hwcockpit_config::Config {
                revision: 9999,
                ..saved
            },
        );
        window.run(2);
        let speech = window.state.speech;
        assert!(says(&window, speech.changed_elsewhere()));
        let link = window.find(Role::Link, speech.reload()).rect;
        let palette = window.state.palette();
        window.hover(pos2(2.0, 2.0));
        window.run(1);
        let resting = window.colours_in(link);
        window.hover(link.center());
        window.run(1);
        let hovered = window.colours_in(link);
        assert!(!hovered.contains(&palette.bg_row_hot), "{hovered:?}");
        assert!(resting.contains(&palette.accent), "{resting:?}");
        assert!(hovered.contains(&palette.accent), "{hovered:?}");

        // Asked first, and called off: nothing changed.
        window.press_at(link.center());
        window.run(2);
        assert!(
            window
                .try_find(Role::AlertDialog, speech.reload_question())
                .is_some()
        );
        window.press(Role::Button, speech.cancel());
        window.run(2);
        assert!(says(&window, speech.changed_elsewhere()));
        assert_eq!(point(&window).as_deref(), Some(MOVED));

        // Asked again, and answered: what is stored stands, one step back.
        let link = window.find(Role::Link, speech.reload()).rect;
        window.press_at(link.center());
        window.run(2);
        window.press(Role::Button, speech.reload());
        window.answer_from_mock();
        window.run(2);
        assert!(!says(&window, speech.changed_elsewhere()));
        to_curve(&mut window);
        assert_eq!(point(&window).as_deref(), Some(STORED));
        assert!(!window.state.curve_editor.curves.dirty());
        window.hover(pos2(2.0, 2.0));
        window.ctrl(Key::Z);
        window.run(2);
        assert_eq!(point(&window).as_deref(), Some(MOVED));
        assert!(window.state.curve_editor.curves.dirty());
    }

    /// The curve `--mock-curve=falling` stores, and one that rises.
    const FALLING: &str = "Abluft · fallend";
    const RISING: &str = "CPU";

    /// The rows the mark "Gefährlich" stands in, by their curve's name.
    fn marked(window: &Window) -> Vec<String> {
        let word = window.state.speech.curve_dangerous();
        let marks: Vec<egui::Rect> = window
            .find_all(Role::Button)
            .into_iter()
            .filter(|button| button.name == word)
            .map(|mark| mark.rect)
            .collect();
        [FALLING, RISING]
            .into_iter()
            .filter(|name| {
                let row = window.find(Role::Button, name).rect;
                marks
                    .iter()
                    .any(|mark| (row.min.y..=row.max.y).contains(&mark.center().y))
            })
            .map(str::to_owned)
            .collect()
    }

    /// "a stored curve that falls carries its mark in the list and its band
    /// over the plot, with nothing pressed": the check asked as the page
    /// opens marks the falling curve alone; the rising one, chosen, has no
    /// band; the falling one, chosen, has the band with the service's
    /// sentence under the lead, no "Übernehmen" and no question; and the
    /// band goes with it when the rising one is chosen again.
    #[test]
    fn a_stored_curve_that_falls_carries_its_mark_and_its_band_with_nothing_pressed() {
        let mut window = editor(Address {
            curve: CurveWord::Falling,
            ..Address::PLAIN
        });
        window.run(2);
        let speech = window.state.speech;
        assert_eq!(marked(&window), [FALLING]);
        let lead = speech.curve_warning_lead();
        let falls =
            "Sie fällt, während es wärmer wird – der Lüfter dreht langsamer, je heißer es ist.";

        window.press(Role::Button, RISING);
        assert_eq!(window.find(Role::Heading, RISING).level, Some(1));
        assert!(!says(&window, lead));

        window.press(Role::Button, FALLING);
        assert_eq!(window.find(Role::Heading, FALLING).level, Some(1));
        assert!(says(&window, lead));
        assert!(says(&window, falls));
        assert!(window.try_find(Role::Button, speech.apply()).is_none());
        assert_eq!(window.find_all(Role::Dialog), []);
        assert_eq!(window.find_all(Role::AlertDialog), []);
        assert_eq!(window.asked(), []);

        window.press(Role::Button, RISING);
        assert!(!says(&window, lead));
        assert_eq!(marked(&window), [FALLING]);
    }

    /// The pair of undo and redo in the bar on the workbench, each from the
    /// bar's right and lower edge, and the colours each is painted in: the
    /// bar is the smallest ground painted round the pair.
    fn pair_of(window: &mut Window) -> [(egui::Vec2, egui::Vec2, Vec<egui::Color32>); 3] {
        // Off the buttons, so that neither is measured under the pointer.
        window.hover(pos2(2.0, 2.0));
        let undo = window.find(Role::Button, "Rückgängig").rect;
        let redo = window.find(Role::Button, "Wiederholen").rect;
        let pair = undo.union(redo);
        let bar = window
            .drawn()
            .into_iter()
            .filter(|drawn| drawn.fill.is_some_and(|fill| fill.a() > 0))
            .map(|drawn| drawn.rect)
            .filter(|rect| rect.contains_rect(pair) && rect.width() > 2.0 * pair.width())
            .min_by(|a, b| a.area().total_cmp(&b.area()))
            .unwrap_or_else(|| panic!("a bar round the pair"));
        [pair, undo, redo].map(|part| {
            (
                bar.max - part.max,
                part.size(),
                window.colours_in(part.shrink(1.0)),
            )
        })
    }

    /// Undo and redo stand at the far end of both bars, drawn the same: over
    /// the curve and over the custom sensor the pair, undo and redo each
    /// stand as far from the bar's far corner and are as large, a tenth of a
    /// point at most apart; redo closes the pair and undo is left of it by
    /// more than its width; and each is painted in the same colours in both
    /// bars.
    #[test]
    fn undo_and_redo_stand_at_the_far_end_of_both_bars_drawn_the_same() {
        let mut window = editor(Address::PLAIN);
        to_curve(&mut window);
        let over_curve = pair_of(&mut window);
        to_sensor(&mut window);
        let over_sensor = pair_of(&mut window);
        for (at, part) in ["pair", "undo", "redo"].iter().enumerate() {
            let (curve, sensor) = (&over_curve[at], &over_sensor[at]);
            assert!(
                (curve.0 - sensor.0).length() <= 0.1,
                "{part}: {curve:?} {sensor:?}"
            );
            assert!(
                (curve.1 - sensor.1).length() <= 0.1,
                "{part}: {curve:?} {sensor:?}"
            );
            assert_eq!(curve.2, sensor.2, "{part}");
        }
        let [pair, undo, redo] = &over_curve;
        assert!((redo.0.x - pair.0.x).abs() <= 0.1);
        assert!(undo.0.x > redo.0.x + redo.1.x);
    }

    /// The box "Darf stillstehen" of the curve's first output.
    fn standing_box(window: &Window) -> crate::testing::Widget {
        let speech = window.state.speech;
        window
            .find_all(Role::CheckBox)
            .into_iter()
            .find(|found| found.name == speech.may_stand())
            .unwrap_or_else(|| panic!("the box"))
    }

    /// The output a change of `floor` is for.
    fn floor_of(errand: &crate::requests::Errand) -> (String, hwcockpit_config::FloorChange) {
        match errand {
            crate::requests::Errand::Floor { control, change } => (control.clone(), *change),
            other => panic!("not a floor's change: {other:?}"),
        }
    }

    /// ADR-0263: the curve "CPU" drives the processor's fan, which nobody
    /// allowed to stand (ADR-0225). Without the right to manage its box can be
    /// ticked all the same and says that Windows asks; ticked, it is the
    /// command line's `floor <output> may-stand` run elevated, at once and not
    /// in the draft - the box resting while Windows asks. A declined prompt
    /// leaves it clear and says so.
    #[test]
    fn the_processor_fan_is_allowed_to_stand_by_the_command_line_without_the_right() {
        use crate::requests::Reply;

        let mut window = editor(Address::PLAIN);
        to_curve(&mut window);
        let speech = window.state.speech;
        assert!(says(&window, speech.standing_processor()));
        assert!(says(&window, speech.needs_manage_standing()));
        let the_box = standing_box(&window);
        assert!(!the_box.disabled, "{the_box:?}");
        let _ = window.errands();
        window.press_at(the_box.rect.center());
        let errands = window.errands();
        let [(errand, reply)] = errands.as_slice() else {
            panic!("one errand: {errands:?}");
        };
        let (output, change) = floor_of(errand);
        assert_eq!(change, hwcockpit_config::FloorChange::MayStand);
        assert!(matches!(reply, Reply::StandingAllowed(_)), "{reply:?}");
        let curves = &window.state.curve_editor.curves;
        assert!(!curves.dirty(), "not kept in the draft");
        assert!(standing_box(&window).disabled, "resting while Windows asks");
        window.press_at(the_box.rect.center());
        assert!(window.errands().is_empty(), "one prompt at a time");

        window.answer(*reply, &Err(Failure::of(FailureCode::Declined)));
        window.run(2);
        assert!(says(&window, &speech.floor_refusal("declined", "")));
        let the_box = standing_box(&window);
        assert!(!the_box.disabled);
        assert_eq!(
            the_box.toggled,
            Some(egui::accesskit::Toggled::False),
            "as it was"
        );
        let draft = window.state.curve_editor.curves.draft().cloned();
        assert_eq!(
            draft
                .as_ref()
                .and_then(|draft| draft.controls.get(&output))
                .and_then(|entry| entry.zero_rpm_allowed),
            None
        );
    }

    /// ADR-0263: after the command line has allowed it, the window takes the
    /// revision it stored up as any other client's, by the merge - the person's
    /// other unsaved change in the draft kept -, and says nothing of a change
    /// made elsewhere, since it was this window's.
    #[test]
    fn the_command_line_s_revision_is_merged_with_what_is_unsaved() {
        let mut window = editor(Address::PLAIN);
        change(&mut window);
        let the_box = standing_box(&window);
        window.press_at(the_box.rect.center());
        let errands = window.errands();
        let [(errand, reply)] = errands.as_slice() else {
            panic!("one errand: {errands:?}");
        };
        let (output, _) = floor_of(errand);
        window.answer(*reply, &Ok(serde_json::Value::Null));
        // What `config.changed` brings: the revision the command line
        // stored, read as the bridge reads it.
        let mut theirs = window
            .state
            .curve_editor
            .curves
            .saved()
            .cloned()
            .expect("stored");
        theirs.revision += 1;
        theirs
            .controls
            .entry(output.clone())
            .or_default()
            .zero_rpm_allowed = Some(true);
        stored(&mut window, theirs);
        window.run(2);

        let speech = window.state.speech;
        let curves = &window.state.curve_editor.curves;
        assert_eq!(point(&window).as_deref(), Some(MOVED), "the edit kept");
        assert!(curves.dirty());
        assert_eq!(
            curves
                .draft()
                .and_then(|draft| draft.controls.get(&output))
                .and_then(|entry| entry.zero_rpm_allowed),
            Some(true)
        );
        assert_eq!(curves.elsewhere, None);
        assert!(!says(&window, speech.changed_elsewhere()));
        assert_eq!(
            standing_box(&window).toggled,
            Some(egui::accesskit::Toggled::True)
        );
    }

    /// ADR-0263: a window with the right to manage - started as administrator
    /// by hand - ticks the box into the draft, as every other change, with no
    /// errand and nothing said of Windows asking.
    #[test]
    fn with_the_right_to_manage_the_box_changes_the_draft() {
        let mut window = editor(Address {
            rights: crate::mock::address::RightsWord::Manage,
            ..Address::PLAIN
        });
        to_curve(&mut window);
        let speech = window.state.speech;
        assert!(says(&window, speech.standing_processor()));
        assert!(!says(&window, speech.needs_manage_standing()));
        let the_box = standing_box(&window);
        assert!(!the_box.disabled, "{the_box:?}");
        let _ = window.errands();
        window.press_at(the_box.rect.center());
        assert_eq!(window.errands(), Vec::new());
        let curves = &window.state.curve_editor.curves;
        assert!(curves.dirty(), "kept in the draft");
        let allowed = curves.draft().is_some_and(|draft| {
            draft
                .controls
                .values()
                .any(|entry| entry.zero_rpm_allowed == Some(true))
        });
        assert!(allowed);
    }
}
