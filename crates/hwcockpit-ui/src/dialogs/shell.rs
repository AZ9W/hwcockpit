// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window's one dialog frame: the frame, the scrim, the heading and the
//! foot's buttons.
//!
//! There is one primitive for every dialog: a layer of its own over the
//! window with the scrim over everything, the frame in the window's middle,
//! as wide as the dialog asks and no wider than the window less 32 px, and
//! what every dialog takes for granted: the keyboard kept inside (the trap of
//! [`Focus::trap`]), the keyboard put on the control the dialog names as it
//! opens or its first, given back to what held it as it
//! closes, Escape, and a press beside a plain dialog that lets it go - not
//! beside an alert dialog, which stands in front of a question. The dialog
//! says what letting go means; the shell only says that it was asked for.
//!
//! What each dialog draws inside is its own: its heading's row, its body,
//! its foot. The frame's padding and edge, the heading's face and the foot's
//! buttons are here.
//!
//! What a screen reader is told (`shell/access.rs`): the layer is the
//! dialog - a dialog, or an alert dialog for an alert, modal -, named by its
//! heading ([`Dialog::heading`]) or by the words a dialog without one hands
//! it ([`Dialog::name`]), and described by what the dialog says it is about
//! ([`Dialog::describe`]); its texts and its controls are read inside it.

use egui::{
    Color32, CornerRadius, CursorIcon, Id, Order, Painter, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, pos2, vec2,
};

use crate::look::{self, Palette, mix_oklab, size};
use crate::shell::access::{self, Told};
use crate::shell::focus::{Focus, Ring};
use crate::shell::icons::{self, Icon};
use crate::shell::scroll::{Axis, Scroller};
use crate::shell::text::{Face, Text, line_height};
use crate::shell::{layer, radius, shadow, snapped};

/// How far the frame keeps from the window's sides and from its top and
/// foot together.
const MARGIN_X: f32 = 16.0;
pub(crate) const KEEP_CLEAR: f32 = 48.0;

/// The frame's padding (16 px) and its edge.
pub(crate) const PAD: f32 = look::SPACE[7];
const EDGE: f32 = 1.0;

/// The gap between the shell's parts (10 px).
pub(crate) const GAP: f32 = look::SPACE[4];

/// A foot button's padding (5 px above and below, 12 px beside), and the
/// gap between a glyph and its words where a button carries one (6 px).
const ACTION_Y: f32 = 5.0;
const ACTION_X: f32 = look::SPACE[5];
const GLYPH_GAP: f32 = look::SPACE[2];

/// The gap between the foot's buttons (8 px).
pub(crate) const FOOT_GAP: f32 = look::SPACE[3];

/// How a dialog stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spec {
    /// As wide as what it shows reads well.
    pub(crate) width: f32,
    /// An alert dialog: a press beside it is not an answer (`alert`).
    pub(crate) alert: bool,
    /// Whether the content is laid out from the fraction the centring
    /// leaves, the frame alone on whole pixels; otherwise the content is put
    /// on whole pixels with the frame.
    pub(crate) fractional: bool,
}

/// How wide a dialog of `width` stands in a window `screen` wide, and how
/// wide its content is inside the padding and the edge.
pub(crate) fn widths(screen: Rect, width: f32) -> (f32, f32) {
    let outer = width.min(screen.width() - 2.0 * MARGIN_X);
    (outer, outer - 2.0 * (PAD + EDGE))
}

/// How wide a dialog stands whose content is `inner` wide: the content in
/// its padding and edge.
pub(crate) fn width_for(inner: f32) -> f32 {
    inner + 2.0 * (PAD + EDGE)
}

/// How tall a dialog's content may stand in a window `screen` high: the
/// frame no taller than the window less 48 px.
pub(crate) fn most_content(screen: Rect) -> f32 {
    screen.height() - KEEP_CLEAR - 2.0 * (PAD + EDGE)
}

/// A dialog standing this frame: its layer, its frame and the room inside.
pub(crate) struct Dialog {
    /// The layer it is drawn in, over the window.
    pub(crate) sheet: Ui,
    pub(crate) painter: Painter,
    /// The content's box: the frame less its edge and padding.
    pub(crate) inner: Rect,
    id: Id,
    scrim: Response,
    alert: bool,
    /// The dialog as a box that scrolls, where it scrolls as a whole.
    scroller: Option<Scroller>,
    /// The colours it is drawn in, for its scroll bar.
    palette: Palette,
}

/// Opens the frame over the window for a content `content` high: the scrim,
/// the shadow, the ground and the edge, and the trap that keeps the keyboard
/// inside. The content is the dialog's to draw, in [`Dialog::inner`].
pub(crate) fn open(
    ui: &Ui,
    id: Id,
    spec: Spec,
    content: f32,
    palette: &Palette,
    focus: &mut Focus,
) -> Dialog {
    let screen = ui.ctx().content_rect();
    let (width, _) = widths(screen, spec.width);
    let height = content + 2.0 * (PAD + EDGE);
    let sheet = layer(ui, &format!("dialog {id:?}"), Order::Foreground, screen);
    let painter = sheet.painter().clone();
    // In the middle of the window: the box painted on whole pixels, and
    // what stands in it laid out from there or from the fraction
    // (`Spec::fractional`).
    let laid = Rect::from_center_size(screen.center(), vec2(width, height));
    let frame = snapped(&sheet, laid);
    let laid = if spec.fractional { laid } else { frame };
    painter.rect_filled(screen, CornerRadius::ZERO, look::colour(palette.scrim));
    let scrim = sheet.interact(screen, id.with("scrim"), Sense::click());
    let ground = sheet.interact(frame, id.with("frame"), Sense::click());
    // The scrim and the frame take the presses beside the controls, and say
    // nothing.
    access::ground(&scrim);
    access::ground(&ground);
    Told::new(if spec.alert {
        egui::Role::AlertDialog
    } else {
        egui::Role::Dialog
    })
    .modal()
    .layer(&sheet);
    shadow(&painter, frame, look::RADIUS, &palette.shadow_pop);
    painter.rect_filled(frame, radius(look::RADIUS), palette.bg_panel);
    painter.rect_stroke(
        frame,
        radius(look::RADIUS),
        Stroke::new(EDGE, palette.line),
        StrokeKind::Inside,
    );
    focus.trap(&sheet, id);
    Dialog {
        inner: laid.shrink(PAD + EDGE),
        sheet,
        painter,
        id,
        scrim,
        alert: spec.alert,
        scroller: None,
        palette: *palette,
    }
}

/// The same for a dialog that scrolls as a whole where the window is shorter
/// than it (the bench's dialogs): the frame no taller than the window less 32 px, the content
/// moved up by how far it was scrolled with the wheel over it and cut at the
/// frame's edge. The content's box is as tall as the content, beyond the
/// frame. Once its content is drawn, [`Dialog::end_scroll`] brings a control
/// the keyboard reached in it into sight and draws the scroll bar, which
/// stands inside the edge in the frame's right padding: the padding's 16 px
/// hold its strip (`scroll.rs`).
pub(crate) fn open_scrolling(
    ui: &Ui,
    id: Id,
    spec: Spec,
    content: f32,
    palette: &Palette,
    focus: &mut Focus,
) -> Dialog {
    let screen = ui.ctx().content_rect();
    let whole = content + 2.0 * (PAD + EDGE);
    let most = (screen.height() - 2.0 * MARGIN_X).max(0.0);
    let shown = whole.min(most);
    let mut dialog = open(ui, id, spec, shown - 2.0 * (PAD + EDGE), palette, focus);
    let frame = dialog.inner.expand(PAD + EDGE);
    let scroller = Scroller::kept(
        &dialog.sheet,
        id.with("scrolled"),
        frame.shrink(EDGE),
        whole - 2.0 * EDGE,
        Axis::Down,
        focus,
    );
    let moved = scroller.offset();
    dialog.scroller = Some(scroller);
    dialog.sheet.set_clip_rect(frame.shrink(EDGE));
    dialog.painter = dialog.sheet.painter().clone();
    dialog.inner = Rect::from_min_size(
        dialog.inner.min - vec2(0.0, moved),
        vec2(dialog.inner.width(), content),
    );
    dialog
}

/// The body of a dialog that gives way alone where the window is too short
/// for the whole dialog: seen through its box, what it holds moved by how
/// far it is scrolled, and the heading and the foot standing round it.
pub(crate) struct Body {
    /// Where what the body holds is drawn: a part of the dialog's layer cut
    /// at the body's box.
    pub(crate) ui: Ui,
    pub(crate) painter: Painter,
    /// The box the body is seen through.
    pub(crate) view: Rect,
    /// Where the body's content begins: the box's top, less how far it is
    /// scrolled.
    pub(crate) top: f32,
    scroller: Scroller,
    palette: Palette,
}

impl Body {
    /// Brings a part of the body drawn this frame whole into sight from the
    /// next one, by the least that shows it.
    pub(crate) fn reveal(&mut self, rect: Rect) {
        self.scroller.reveal(rect);
    }

    /// After what the body holds is drawn: a control the keyboard went to in
    /// it brought into sight. Says where the body's box ends, for the foot.
    pub(crate) fn end(self, focus: &mut Focus) -> f32 {
        let _ = self.scroller.end(&self.ui, &self.palette, focus);
        self.view.max.y
    }
}

/// Opens a dialog whose body alone gives way on a short window, the frame
/// no taller than the window less 48 px (the saved copies and the import):
/// what stands `above` the body and `below` it keeps
/// its height, and the body is as tall as the room they leave, scrolled with
/// the wheel over it and to a control the keyboard reaches in it. The body
/// is drawn in [`Body::ui`] from [`Body::top`], `id` keeping how far it is
/// scrolled. Its scroll bar stands beside it in the frame's right padding,
/// whose 16 px hold the strip: the box that scrolls reaches to the edge,
/// and what the body holds is cut at its own box.
#[expect(
    clippy::too_many_arguments,
    reason = "the dialog's spec and the three heights it is laid out from"
)]
pub(crate) fn open_with_body(
    ui: &Ui,
    id: Id,
    spec: Spec,
    above: f32,
    body: f32,
    below: f32,
    palette: &Palette,
    focus: &mut Focus,
) -> (Dialog, Body) {
    let screen = ui.ctx().content_rect();
    let most = most_content(screen).max(0.0);
    let shown = body.min((most - above - below).max(0.0));
    let dialog = open(ui, id, spec, above + shown + below, palette, focus);
    let view = Rect::from_min_size(
        pos2(dialog.inner.min.x, dialog.inner.min.y + above),
        vec2(dialog.inner.width(), shown),
    );
    let inside = crate::shell::scroll::inside(&dialog.sheet, id.with("body"), view);
    let boxed = Rect::from_min_max(view.min, pos2(view.max.x + PAD, view.max.y));
    let scroller = Scroller::kept(
        &dialog.sheet,
        id.with("body"),
        boxed,
        body,
        Axis::Down,
        focus,
    );
    let painter = inside.painter().clone();
    let top = view.min.y - scroller.offset();
    (
        dialog,
        Body {
            ui: inside,
            painter,
            view,
            top,
            scroller,
            palette: *palette,
        },
    )
}

/// How a foot button is set: the plain one, or the one accented that does
/// what the dialog was opened for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Plain,
    Primary,
}

/// One button at the foot: its words, a glyph before them where it carries
/// one, its tone, and whether it refuses a press - working on what was asked
/// of it (drawn whole) or refused (faded).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Action<'a> {
    pub(crate) words: &'a str,
    pub(crate) glyph: Option<Icon>,
    pub(crate) tone: Tone,
    pub(crate) refused: bool,
    pub(crate) busy: bool,
    /// Whether it is a stop of Tab's: a button switched off is none, one
    /// that only refuses a press is.
    pub(crate) stop: bool,
    /// What it is described by beyond its words, where something is.
    pub(crate) description: Option<&'a str>,
}

impl<'a> Action<'a> {
    /// A plain button that takes a press.
    pub(crate) const fn plain(words: &'a str) -> Self {
        Self {
            words,
            glyph: None,
            tone: Tone::Plain,
            refused: false,
            busy: false,
            stop: true,
            description: None,
        }
    }

    /// The same, described by `description`.
    pub(crate) const fn described(self, description: &'a str) -> Self {
        Self {
            description: Some(description),
            ..self
        }
    }

    /// The accented one.
    pub(crate) const fn primary(words: &'a str) -> Self {
        Self {
            tone: Tone::Primary,
            ..Self::plain(words)
        }
    }

    /// The same, with a glyph before its words.
    pub(crate) const fn with_glyph(self, glyph: Icon) -> Self {
        Self {
            glyph: Some(glyph),
            ..self
        }
    }

    /// The same, `disabled` where `off`: faded, and no stop of Tab's.
    pub(crate) const fn disabled(self, off: bool) -> Self {
        Self {
            refused: off,
            stop: !off,
            ..self
        }
    }

    /// The same, refusing a press while `refused`; drawn whole while `busy`.
    pub(crate) const fn refusing(self, refused: bool, busy: bool) -> Self {
        Self {
            refused,
            busy,
            ..self
        }
    }
}

/// A foot button's height: a line of the body's type in its padding and
/// edge.
pub(crate) fn action_height() -> f32 {
    line_height(size::BODY) + 2.0 * (ACTION_Y + EDGE)
}

impl Dialog {
    /// After the content of a dialog that scrolls as a whole is drawn: a
    /// control the keyboard went to in it brought into sight.
    pub(crate) fn end_scroll(&mut self, focus: &mut Focus) {
        if let Some(scroller) = self.scroller.take() {
            let _ = scroller.end(&self.sheet, &self.palette, focus);
        }
    }

    /// The dialog's heading at the top of its content (`size::HEAD`,
    /// semibold, in the ink): says where the next part
    /// begins, the shell's gap under it.
    pub(crate) fn heading(&self, words: &str, palette: &Palette) -> f32 {
        let line = line_height(size::HEAD);
        Text::new(
            &self.painter,
            words,
            Face::Semibold,
            size::HEAD,
            0.0,
            palette.ink,
        )
        .paint_in_line(&self.painter, self.inner.min, line);
        // The heading names the dialog, and is a heading of its own, of the
        // second level.
        self.name(words);
        Told::heading(words, 2).at(
            &self.sheet,
            self.id.with("heading"),
            Rect::from_min_size(self.inner.min, vec2(self.inner.width(), line)),
        );
        self.inner.min.y + line + GAP
    }

    /// Names the dialog: by its heading,
    /// or by the words a dialog that draws its own heading hands it.
    pub(crate) fn name(&self, words: &str) {
        access::name_layer(&self.sheet, words);
    }

    /// Describes the dialog: the sentence that says
    /// what it asks or tells.
    pub(crate) fn describe(&self, words: &str) {
        access::describe_layer(&self.sheet, words);
    }

    /// How wide a foot button stands.
    pub(crate) fn action_width(&self, action: &Action<'_>) -> f32 {
        action_width(&self.painter, action)
    }

    /// Draws a row of foot buttons at its right end from `top`, `FOOT_GAP`
    /// apart, each a stop of the dialog's; says which was set off, by its
    /// index.
    pub(crate) fn foot(
        &self,
        top: f32,
        actions: &[(Id, Action<'_>)],
        palette: &Palette,
        focus: &mut Focus,
    ) -> Option<usize> {
        let widths: Vec<f32> = actions
            .iter()
            .map(|(_, action)| self.action_width(action))
            .collect();
        let total = widths.iter().sum::<f32>() + crate::shell::gaps(actions.len(), FOOT_GAP);
        let mut x = self.inner.max.x - total;
        let mut pressed = None;
        for (index, ((id, action), width)) in actions.iter().zip(&widths).enumerate() {
            let rect = Rect::from_min_size(pos2(x, top), vec2(*width, action_height()));
            if self.action(*id, rect, action, palette, focus) {
                pressed = Some(index);
            }
            x += width + FOOT_GAP;
        }
        pressed
    }

    /// Draws one foot button in `rect`, a stop of the dialog's; says whether
    /// it was set off.
    pub(crate) fn action(
        &self,
        id: Id,
        rect: Rect,
        action: &Action<'_>,
        palette: &Palette,
        focus: &mut Focus,
    ) -> bool {
        let response = self
            .sheet
            .interact(
                rect,
                id,
                if action.stop {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            )
            .on_hover_cursor(if action.busy {
                CursorIcon::Progress
            } else if action.refused {
                CursorIcon::NotAllowed
            } else {
                CursorIcon::PointingHand
            });
        if action.stop {
            focus.trap_stop(&self.sheet, &response, Ring::around(rect, look::RADIUS));
        }
        // Named by its words, its glyph hidden; told as switched off while
        // refused or at work.
        let told = Told::button(action.words).disabled(action.refused || action.busy);
        match action.description {
            Some(description) => told.described(description),
            None => told,
        }
        .on(&self.sheet, &response);
        let hot = response.hovered() && !action.refused;
        let (fill, edge) = match action.tone {
            Tone::Primary => (
                palette.tint(
                    mix_oklab(
                        palette.accent,
                        if hot { 0.34 } else { 0.22 },
                        palette.bg_panel,
                    ),
                    palette.bg_panel,
                ),
                palette.accent,
            ),
            Tone::Plain => (
                palette.bg_sunken,
                if hot { palette.ink_faint } else { palette.line },
            ),
        };
        // Refused and not at work: faded to 0.45 of its colours.
        let faded = |colour: Color32| {
            if action.refused && !action.busy {
                colour.gamma_multiply(0.45)
            } else {
                colour
            }
        };
        let boxed = snapped(&self.sheet, rect);
        self.painter
            .rect_filled(boxed, radius(look::RADIUS), faded(fill));
        self.painter.rect_stroke(
            boxed,
            radius(look::RADIUS),
            Stroke::new(EDGE, faded(edge)),
            StrokeKind::Inside,
        );
        let line = line_height(size::BODY);
        let mut x = rect.min.x + EDGE + ACTION_X;
        let top = rect.min.y + EDGE + ACTION_Y;
        if let Some(glyph) = action.glyph {
            // An em of the type, in the middle of the line.
            icons::paint(
                &self.sheet,
                glyph,
                Rect::from_min_size(
                    pos2(x, top + (line - size::BODY) / 2.0),
                    vec2(size::BODY, size::BODY),
                ),
                faded(palette.ink),
            );
            x += size::BODY + GLYPH_GAP;
        }
        Text::new(
            &self.painter,
            action.words,
            Face::Body,
            size::BODY,
            0.0,
            faded(palette.ink),
        )
        .paint_in_line(&self.painter, pos2(x, top), line);
        !action.refused && crate::shell::focus::activated(&self.sheet, &response, false)
    }

    /// After the dialog's own parts: whether it was asked to go - Escape,
    /// or a press on the scrim beside a dialog that is not an alert. The
    /// dialog decides whether it really closes (`onclose`).
    pub(crate) fn let_go(&self, focus: &Focus) -> bool {
        let _ = self.id;
        focus.escaped() || (!self.alert && self.scrim.clicked())
    }
}

/// The words of a dialog's paragraphs, laid out in lines, as one sentence
/// for its description.
pub(crate) fn said_of(parts: &[Vec<Text>]) -> String {
    parts
        .iter()
        .flatten()
        .map(Text::text)
        .collect::<Vec<_>>()
        .join(" ")
}

/// How wide a foot button stands in this painter's type.
pub(crate) fn action_width(painter: &Painter, action: &Action<'_>) -> f32 {
    let words = Text::new(
        painter,
        action.words,
        Face::Body,
        size::BODY,
        0.0,
        Color32::PLACEHOLDER,
    )
    .width();
    let glyph = action.glyph.map_or(0.0, |_| size::BODY + GLYPH_GAP);
    words + glyph + 2.0 * (ACTION_X + EDGE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As wide as it asks and never wider than the window less 32 px, and
    /// the padding and the edge inside.
    #[test]
    fn a_dialog_is_as_wide_as_it_asks_and_never_wider_than_the_window_less_32() {
        let wide = Rect::from_min_size(pos2(0.0, 0.0), vec2(1240.0, 760.0));
        assert_eq!(widths(wide, 480.0), (480.0, 446.0));
        let narrow = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 760.0));
        assert_eq!(widths(narrow, 480.0), (368.0, 334.0));
        assert!((most_content(wide) - 678.0).abs() < 0.01);
    }

    /// A dialog opened with this heading and description, as a screen reader
    /// is told it: its role, whether it is modal, its name, its description,
    /// and the level of the heading named by its words.
    fn told(alert: bool) -> (egui::Role, bool, String, String, Option<usize>) {
        use egui_kittest::kittest::AccessKitNode;

        fn find<'a>(node: &AccessKitNode<'a>, role: &[egui::Role]) -> Option<AccessKitNode<'a>> {
            node.children().find_map(|child| {
                if role.contains(&child.role()) {
                    Some(child)
                } else {
                    find(&child, role)
                }
            })
        }
        let ctx = egui::Context::default();
        look::apply(&ctx, true);
        let mut focus = Focus::default();
        let tree = access::tests::tree_of(&ctx, |ui| {
            focus.begin(ui);
            let dialog = open(
                ui,
                Id::NULL.with("shelled"),
                Spec {
                    width: 480.0,
                    alert,
                    fractional: false,
                },
                100.0,
                &look::DARK,
                &mut focus,
            );
            let _ = dialog.heading("heading", &look::DARK);
            dialog.describe("description");
            focus.end(ui, &look::DARK);
        });
        let root = tree.root();
        let dialog = find(&root, &[egui::Role::Dialog, egui::Role::AlertDialog])
            .unwrap_or_else(|| panic!("a dialog in {:#?}", access::tests::spoken(&tree)));
        let heading = find(&dialog, &[egui::Role::Heading]);
        (
            dialog.role(),
            dialog.data().is_modal(),
            dialog.label().unwrap_or_default(),
            dialog.description().unwrap_or_default(),
            heading
                .filter(|heading| heading.label().as_deref() == Some("heading"))
                .and_then(|heading| heading.level()),
        )
    }

    /// Modal, named by its heading and described by its description.
    #[test]
    fn a_dialog_is_modal_named_by_its_heading_and_described_by_its_description() {
        assert_eq!(
            told(false),
            (
                egui::Role::Dialog,
                true,
                "heading".to_owned(),
                "description".to_owned(),
                Some(2)
            )
        );
    }

    /// An alert dialog where it is asked to be one.
    #[test]
    fn a_dialog_is_an_alert_dialog_where_it_is_asked_to_be_one() {
        let (role, modal, ..) = told(true);
        assert_eq!((role, modal), (egui::Role::AlertDialog, true));
    }
}
