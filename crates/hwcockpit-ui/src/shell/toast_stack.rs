// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The toasts at the window's lower right corner, drawing what `toasts.rs`
//! holds.
//!
//! Over everything, the palette and its scrim as well, in a
//! column 24 px from the window's right and lower edges, as wide as 360 px
//! or the window less 32. The failures stand above the receipts: they stay,
//! and the receipts that come and go below them should not push them about.
//! Each toast slides in from the side it is anchored to over 200 ms
//! (`arrive`), and only in: going, it just goes.
//!
//! Every toast the store holds stands, however tall the column grows - no
//! number is set at which one gives way -; `main` keeps free what the
//! column covers of its foot, from the topmost toast's box down ([`top`]),
//! so that a control the keyboard brings into sight is brought above it.
//!
//! A toast holds while the pointer is on it or the keyboard is in it, and is
//! let go - its full time from then on - once neither is. Its cross is a stop
//! for Tab, after the status bar, as the stack follows the frame in the reading
//! order. What a toast offers to do is a small button in the full ink under its
//! sentence, 8 px below it and before the cross in the keyboard's order; a
//! press closes the toast and hands what it does to the frame's state
//! (`State::act`).
//!
//! To a screen reader each toast is said as it arrives, a failure as an
//! alert and a receipt as a status. The slide is left out for anybody who
//! asked Windows not to animate (`look::still`).

use egui::{Color32, CursorIcon, Order, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::access::{self, Told};
use super::focus::{Ring, activated};
use super::icons::{self, Icon};
use super::state::State;
use super::text::{Face, Text, line_height, wrapped};
use super::toasts::{Toast, ToastKind};
use super::{layer, radius, shadow, snapped};
use crate::components::minor::Minor;
use crate::look::{self, Palette, size};

/// The column's distance from the window's right and lower edges.
const INSET: f32 = 24.0;

/// How wide the column is where the window has room.
const WIDTH: f32 = 360.0;

/// How long a toast takes to arrive, in seconds, and from how far.
const ARRIVE: f64 = 0.2;
const ARRIVE_FROM: f32 = 16.0;

/// The cross's text, drawn at 16 px and hit at `look::TARGET`.
const CROSS: &str = "×";
const CROSS_SIZE: f32 = 16.0;

/// One toast laid out: its height, its lines, and the button of what it
/// offers to do.
struct Laid {
    title: Vec<Text>,
    hint: Vec<Text>,
    action: Option<Minor>,
    height: f32,
}

/// How far the button of what a toast offers stands under its sentence.
const ACT_ABOVE: f32 = look::SPACE[3];

/// The gap above each toast in the column.
const GAP: f32 = look::SPACE[3];

/// The toast's tint, edge and glyph, by its kind:
/// tinted, not filled - a receipt sits beside the work, not over it.
fn colours(kind: ToastKind, palette: &Palette) -> (Color32, Color32, Color32, Icon) {
    let (tone, fill, edge, icon) = match kind {
        ToastKind::Ok => (palette.good, 0.12, 0.40, Icon::Done),
        ToastKind::Warn => (palette.warn, 0.12, 0.40, Icon::Warning),
        ToastKind::Crit => (palette.bad, 0.14, 0.45, Icon::Failed),
    };
    // The edge is the tone mixed with `transparent`: the tone, at that
    // share of its opacity.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a share of 255"
    )]
    let alpha = (edge * 255.0_f32).round().clamp(0.0, 255.0) as u8;
    let edge = Color32::from_rgba_unmultiplied(tone.r(), tone.g(), tone.b(), alpha);
    (
        look::mix_oklab(tone, fill, palette.bg_panel),
        edge,
        tone,
        icon,
    )
}

/// The text column's width in a toast this wide: its edge and padding, the
/// glyph and the gap after it, and the cross's room, which gives 8 px of it
/// back into the padding.
fn text_width(width: f32) -> f32 {
    let close = look::TARGET - look::SPACE[3];
    width - 2.0 * (1.0 + look::SPACE[5]) - size::GLYPH - 2.0 * look::SPACE[4] - close
}

/// Lays a toast out at a width.
fn laid(painter: &egui::Painter, toast: &Toast, width: f32, palette: &Palette) -> Laid {
    let room = text_width(width);
    let title = wrapped(
        painter,
        &toast.title,
        Face::Semibold,
        size::DETAIL,
        palette.ink,
        room,
        0.0,
    );
    let hint = toast.hint.as_deref().map_or_else(Vec::new, |hint| {
        wrapped(
            painter,
            hint,
            Face::Body,
            size::DETAIL,
            palette.ink_dim,
            room,
            0.0,
        )
    });
    let line = line_height(size::DETAIL);
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let lines = (title.len() + hint.len()) as f32;
    // The way back, a small button in the full ink, on a line of its
    // own under the sentence.
    let action = toast
        .action
        .as_ref()
        .map(|action| Minor::new(painter, &action.label, palette).inked(palette.ink));
    let acting = if action.is_some() {
        ACT_ABOVE + Minor::height()
    } else {
        0.0
    };
    // The text's lines, or the glyph with its pixel above, whichever is
    // taller; the cross's box gives back what it grew by.
    let content = (line * lines + acting).max(size::GLYPH + 1.0);
    Laid {
        title,
        hint,
        action,
        height: content + 2.0 * (1.0 + look::SPACE[4]),
    }
}

/// How wide the column is on `screen`.
fn width_on(screen: Rect) -> f32 {
    WIDTH.min(screen.width() - 32.0)
}

/// The toasts that stand, in the column's order - the failures above the
/// receipts -, each laid out at `width`.
fn standing(
    painter: &egui::Painter,
    width: f32,
    palette: &Palette,
    state: &State,
) -> Vec<(Toast, Laid)> {
    state
        .toasts
        .failures()
        .chain(state.toasts.receipts())
        .map(|toast| (toast.clone(), laid(painter, toast, width, palette)))
        .collect()
}

/// How far the column reaches up from its foot: each toast and the gap
/// above it.
fn reach(standing: &[(Toast, Laid)]) -> f32 {
    standing.iter().map(|(_, laid)| laid.height + GAP).sum()
}

/// Where the topmost toast's box begins on `screen`, laid out as [`show`]
/// lays the column out; none while no toast stands. `main` keeps what lies
/// under it free of a control the keyboard brings into sight, and scrolls
/// past the page's foot by it (`wanted_offset` and `under_toasts` in
/// `shell.rs`, WCAG 2.2, 2.4.11), so that the room follows the stack as it
/// grows and shrinks.
pub(super) fn top(ui: &Ui, screen: Rect, palette: &Palette, state: &State) -> Option<f32> {
    let standing = standing(ui.painter(), width_on(screen), palette, state);
    (!standing.is_empty()).then(|| screen.max.y - INSET - reach(&standing) + GAP)
}

/// Draws the stack over everything, and lets the toasts that fell due go.
pub(super) fn show(ui: &Ui, screen: Rect, palette: &Palette, state: &mut State) {
    let now = ui.input(|input| input.time);
    if let Some(next) = state.toasts.follow(now) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(next.max(0.0)));
    }
    let width = width_on(screen);
    let standing = standing(ui.painter(), width, palette, state);
    if standing.is_empty() {
        return;
    }
    let total = reach(&standing);
    let right = screen.max.x - INSET;
    let bottom = screen.max.y - INSET;
    let column = Rect::from_min_max(pos2(right - width, bottom - total), pos2(right, bottom));
    // egui's topmost order and not the dialogs' own: within one order the
    // layers keep the stacking they first came in, whatever asks to be on
    // top in a frame (`Areas::move_to_top` in egui 0.38.0), so a dialog
    // opened after the first receipt would stand over every later one - a
    // save's receipt under the report's dialog. The toasts stand over the
    // dialogs and the tips alike.
    let ui = layer(ui, "toasts", Order::Debug, column.expand(ARRIVE_FROM));
    let mut top = column.min.y;
    for (toast, laid) in &standing {
        top += GAP;
        let rect = Rect::from_min_size(pos2(column.min.x, top), vec2(width, laid.height));
        card(&ui, rect, toast, laid, palette, state, now);
        top += laid.height;
    }
}

/// One toast in its box.
#[expect(
    clippy::too_many_lines,
    reason = "the toast's parts in the document's order, its live region with them"
)]
fn card(
    ui: &Ui,
    rect: Rect,
    toast: &Toast,
    laid: &Laid,
    palette: &Palette,
    state: &mut State,
    now: f64,
) {
    // In from the side, `look::EASE` over 200 ms: from 16 px to the right and
    // from nothing.
    #[expect(clippy::cast_possible_truncation, reason = "a fraction of a second")]
    let progress = if look::still(ui.ctx()) {
        1.0
    } else {
        (((now - toast.arrived) / ARRIVE).clamp(0.0, 1.0)) as f32
    };
    let eased = look::eased(look::EASE_OUT, progress);
    if progress < 1.0 {
        ui.ctx().request_repaint();
    }
    let rect = rect.translate(vec2(ARRIVE_FROM * (1.0 - eased), 0.0));
    let mut painter = ui.painter().clone();
    painter.multiply_opacity(eased);

    let (fill, edge, tone, icon) = colours(toast.kind, palette);
    let boxed = snapped(ui, rect);
    shadow(&painter, boxed, look::RADIUS, &palette.shadow_pop);
    painter.rect_filled(boxed, radius(look::RADIUS), fill);
    painter.rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(1.0, edge),
        StrokeKind::Inside,
    );

    // Said as it arrives, in the region of its kind: a failure interrupts
    // as an alert, a receipt waits as a status; a node of its own per toast, so that each is read
    // once, as it is added, and its buttons are read inside it.
    let said = toast.hint.as_deref().map_or_else(
        || toast.title.clone(),
        |hint| format!("{} {hint}", toast.title),
    );
    access::region(
        ui,
        ui.scope_id().with(("toast said", toast.id)),
        rect,
        if toast.kind == ToastKind::Crit {
            access::Tone::Alert
        } else {
            access::Tone::Status
        },
        &said,
    );
    let inner = rect.shrink2(vec2(1.0 + look::SPACE[5], 1.0 + look::SPACE[4]));
    icons::paint(
        ui,
        icon,
        Rect::from_min_size(inner.min + vec2(0.0, 1.0), vec2(size::GLYPH, size::GLYPH)),
        tone.gamma_multiply(eased),
    );
    let line = line_height(size::DETAIL);
    let left = inner.min.x + size::GLYPH + look::SPACE[4];
    let mut y = inner.min.y;
    for text in laid.title.iter().chain(&laid.hint) {
        text.paint_in_line(&painter, pos2(left, y), line);
        y += line;
    }
    // What it offers to do, under what it says and before the cross in
    // the keyboard's order; the toast is gone before it is done
    // (`toasts.act`).
    let mut does = None;
    if let Some(action) = &laid.action
        && action.show(
            ui,
            ui.scope_id().with(("toast act", toast.id)),
            pos2(left, y + ACT_ABOVE),
            true,
            palette,
            state,
        )
    {
        does = state.toasts.act(toast.id);
    }

    // The cross, `look::TARGET` square, standing 5 px into the padding above
    // and below and 8 px into it at the right.
    let cross = Rect::from_min_size(
        pos2(
            inner.max.x + look::SPACE[3] - look::TARGET,
            inner.min.y - 5.0,
        ),
        vec2(look::TARGET, look::TARGET),
    );
    let id = ui.scope_id().with(("toast", toast.id));
    let response = ui
        .interact(cross, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let focused = state.focus.stop(ui, &response, Ring::around(cross, 3.0));
    // Named `dismiss`, its cross hidden.
    Told::button(state.speech.dismiss()).on(ui, &response);
    let ink = if response.hovered() {
        palette.ink
    } else {
        palette.ink_faint
    };
    let glyph = Text::new(&painter, CROSS, Face::Body, CROSS_SIZE, 0.0, ink);
    glyph.paint_in_line(
        &painter,
        pos2(
            cross.center().x - glyph.width() / 2.0,
            cross.center().y - CROSS_SIZE / 2.0,
        ),
        CROSS_SIZE,
    );

    // Held while the pointer or the keyboard is in it, let go once neither
    // is (`holding`).
    let hovering = ui.input(|input| input.pointer.hover_pos());
    let inside = hovering.is_some_and(|at| rect.contains(at)) || focused;
    if inside {
        state.toasts.hold(toast.id);
    } else if state.toasts.held(toast.id) {
        state.toasts.release(toast.id, now);
    }
    // The box takes the pointer from what lies under it.
    let _ = ui.interact(
        rect,
        ui.scope_id().with(("toast box", toast.id)),
        Sense::hover(),
    );
    if activated(ui, &response, false) {
        state.toasts.dismiss(toast.id);
    }
    if let Some(does) = does {
        state.act(ui, does);
    }
}

#[cfg(test)]
#[cfg(feature = "mock")]
mod tests {
    //! A toast with an action, and the room `main` keeps under the column:
    //! the cases that ask the column as it is drawn; what the store does
    //! with a press is `toasts.rs`.

    use egui::Key;
    use egui::accesskit::Role;

    use super::super::route::Page;
    use super::super::toasts::{Does, ToastAction, ToastKind};
    use crate::testing::{Opening, Window};

    /// The made-up machine's window with the profile switch's warning in
    /// the corner, offering `action` where it offers anything.
    fn warned(action: Option<ToastAction>) -> Window {
        let mut window = Opening::default().open();
        let now = window.time();
        window.state.toasts.offer(
            ToastKind::Warn,
            "Profil „Aus“ ist aktiv.",
            Some("Dieses Profil regelt keinen Lüfter."),
            action,
            now,
        );
        window.run(6);
        window
    }

    /// The buttons of the toast, in the order they are read: those read
    /// after what it says, inside its box, up to its cross.
    fn buttons(window: &Window) -> Vec<(String, egui::Rect)> {
        let read = window.widgets();
        let said = read
            .iter()
            .position(|widget| {
                matches!(widget.role, Role::Status | Role::Alert)
                    && widget.name.starts_with("Profil „Aus“")
            })
            .unwrap_or_else(|| panic!("the toast's region"));
        let toast = read[said].rect;
        let mut buttons = Vec::new();
        for widget in &read[said + 1..] {
            if widget.role == Role::Button && toast.contains_rect(widget.rect) {
                buttons.push((widget.name.clone(), widget.rect));
                if widget.name == window.state.speech.dismiss() {
                    break;
                }
            }
        }
        buttons
    }

    /// "draws it as a button between the sentence and the cross": read
    /// after the sentence and before the cross, and standing under the
    /// sentence.
    #[test]
    fn the_action_is_a_button_between_the_sentence_and_the_cross() {
        let window = warned(Some(ToastAction::new(
            "Rückgängig",
            Does::Go(Page::Sensors),
        )));
        let buttons = buttons(&window);
        let named: Vec<&str> = buttons.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(named, ["Rückgängig", window.state.speech.dismiss()]);
        let texts = window.texts();
        assert!(
            texts
                .iter()
                .any(|text| text == "Dieses Profil regelt keinen Lüfter."),
            "{texts:?}"
        );
        // Under the sentence's two lines, and left of the cross.
        let (action, cross) = (buttons[0].1, buttons[1].1);
        assert!(action.min.y > cross.max.y, "{action:?} {cross:?}");
        assert!(action.max.x < cross.min.x, "{action:?} {cross:?}");
    }

    /// "Is a button on the receipt somebody can
    /// press": the export's receipt as the window draws it, its button
    /// pressed - the receipt gone, and Windows asked to show that export's
    /// file in its folder.
    #[test]
    fn the_export_s_receipt_has_a_button_somebody_can_press() {
        const PATH: &str = r"C:\Users\somebody\Documents\hwcockpit.json";
        let mut window = Opening::default().open();
        let state = &mut window.state;
        state.transfer.export(&mut state.requests);
        let errands = window.errands();
        let (_, reply) = errands
            .into_iter()
            .find(|(errand, _)| *errand == crate::requests::Errand::ExportConfig)
            .unwrap_or_else(|| panic!("the export asks for a file"));
        window.answer(reply, &Ok(serde_json::json!(PATH)));
        window.run(6);
        let speech = window.state.speech;
        assert!(
            window
                .texts()
                .iter()
                .any(|text| text.contains(&speech.exported_to(PATH))
                    || speech.exported_to(PATH).starts_with(text.as_str())),
            "{:?}",
            window.texts()
        );
        window.press(Role::Button, speech.export_reveal());
        window.run(1);
        assert_eq!(
            window.errands(),
            [(
                crate::requests::Errand::Reveal(PATH.to_owned()),
                crate::requests::Reply::Revealed
            )]
        );
        assert_eq!(window.state.toasts.receipts().count(), 0);
    }

    /// "draws none where the toast offers nothing": the cross alone.
    #[test]
    fn no_button_is_drawn_where_the_toast_offers_nothing() {
        let window = warned(None);
        let buttons = buttons(&window);
        let named: Vec<&str> = buttons.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(named, [window.state.speech.dismiss()]);
    }

    /// The two toasts of the cases below on the settings page, offered at
    /// the window's moment - a failure of one line, then a warning with a
    /// hint and a button -: their identifiers, failure first.
    fn two_toasts(window: &mut Window) -> (u64, u64) {
        let now = window.time();
        let failure =
            window
                .state
                .toasts
                .offer(ToastKind::Crit, "Nicht gespeichert.", None, None, now);
        window.run(6);
        let warning = window.state.toasts.offer(
            ToastKind::Warn,
            "Profil „Aus“ ist aktiv.",
            Some("Dieses Profil regelt keinen Lüfter."),
            Some(ToastAction::new("Rückgängig", Does::Go(Page::Sensors))),
            now,
        );
        window.run(6);
        (failure, warning)
    }

    /// "the room `main` keeps free at its foot follows the stack" (WCAG 2.2,
    /// 2.4.11; the made-up service raises no toasts in the sweeps' cases,
    /// so this holds it): on the settings page, a failure of one line, and
    /// then a warning with a hint and a button above it - the frame knows
    /// where the topmost box begins, as it is drawn, higher with the second;
    /// the two stand higher than the 72 points once kept; and every stop of
    /// the page the keyboard reaches is brought into sight above them, at
    /// the page's foot as well (the case below).
    #[test]
    fn a_control_the_keyboard_reaches_is_brought_above_the_toasts_however_many_stand() {
        let mut window = Opening::default().page("settings").open();
        let _ = window.answer_from_mock();
        window.run(2);
        let now = window.time();
        window
            .state
            .toasts
            .offer(ToastKind::Crit, "Nicht gespeichert.", None, None, now);
        window.run(6);
        let one = window
            .state
            .toast_top
            .unwrap_or_else(|| panic!("where the toast stands"));
        window.state.toasts.offer(
            ToastKind::Warn,
            "Profil „Aus“ ist aktiv.",
            Some("Dieses Profil regelt keinen Lüfter."),
            Some(ToastAction::new("Rückgängig", Does::Go(Page::Sensors))),
            now,
        );
        window.run(6);
        let top = window
            .state
            .toast_top
            .unwrap_or_else(|| panic!("where the toasts stand"));
        assert!(top < one - 40.0, "{top} under {one}");
        let drawn = window
            .widgets()
            .into_iter()
            .filter(|widget| {
                matches!(widget.role, Role::Status | Role::Alert)
                    && (widget.name.starts_with("Nicht gespeichert")
                        || widget.name.starts_with("Profil „Aus“"))
            })
            .map(|widget| widget.rect.min.y)
            .fold(f32::INFINITY, f32::min);
        assert!((drawn - top).abs() < 0.5, "drawn from {drawn}, said {top}");
        let main = window.find(Role::Main, "").rect;
        assert!(main.max.y - top > 72.0, "{main:?} under {top}");

        window.state.scroll.1 = 0.0;
        window.run(2);
        let mut brought = 0;
        for (stop, offset) in walk_main(&mut window) {
            assert!(
                stop.rect.max.y <= top + 0.5,
                "{:?} {:?} at {:?} under the toasts from {top}, scrolled {offset}",
                stop.role,
                stop.name,
                stop.rect
            );
            if offset > 0.0 {
                brought += 1;
            }
        }
        assert!(brought > 3, "{brought} stops brought into sight");
    }

    /// Every stop of `main` the keyboard reaches with Tab from where it
    /// stands, until it leaves `main`: each as it stood once reached, with
    /// how far `main` was scrolled then.
    fn walk_main(window: &mut Window) -> Vec<(crate::testing::Widget, f32)> {
        let mut reached = Vec::new();
        for _ in 0..200 {
            window.key(Key::Tab);
            window.run(3);
            let Some(stop) = window.focused() else {
                continue;
            };
            if !window.under(Role::Main, "").contains(&stop) {
                if reached.is_empty() {
                    continue;
                }
                break;
            }
            reached.push((stop, window.state.scroll.1));
        }
        reached
    }

    /// "a control at the page's foot is brought above them as well: `main`
    /// scrolls past the page's foot by what they cover while they stand,
    /// and no further than the foot without them" (WCAG 2.2, 2.4.11;
    /// `docs/06-quality/accessibility.md`, G-25, closed): on the settings
    /// page, the two toasts of the case above standing, its last stop -
    /// "Diagnosepaket erstellen …", which stood under them at the foot -
    /// reached from the keyboard stands above the topmost box, `main`
    /// scrolled further than the foot it reaches without toasts; and once
    /// they are closed, `main` stands at that foot again.
    #[test]
    fn a_control_at_the_page_s_foot_is_brought_above_the_toasts() {
        let mut window = Opening::default().page("settings").open();
        let _ = window.answer_from_mock();
        window.run(2);
        // The foot without toasts: asked for past it, held there.
        window.state.scroll.1 = 100_000.0;
        window.run(2);
        let foot = window.state.scroll.1;
        assert!(foot > 0.0, "the page is longer than `main`");
        window.state.scroll.1 = 0.0;
        window.run(2);

        let (failure, warning) = two_toasts(&mut window);
        let top = window
            .state
            .toast_top
            .unwrap_or_else(|| panic!("where the toasts stand"));
        let (last, offset) = walk_main(&mut window)
            .pop()
            .unwrap_or_else(|| panic!("a stop in `main`"));
        assert_eq!(last.name, window.state.speech.bundle_button());
        assert!(
            last.rect.max.y <= top + 0.5,
            "{:?} at {:?} under the toasts from {top}, scrolled {offset}",
            last.name,
            last.rect
        );
        assert!(offset > foot + 0.5, "scrolled {offset}, the foot at {foot}");

        window.state.toasts.dismiss(failure);
        window.state.toasts.dismiss(warning);
        window.run(2);
        assert_eq!(window.state.toast_top, None);
        assert!(
            (window.state.scroll.1 - foot).abs() < 0.5,
            "scrolled {}, the foot at {foot}",
            window.state.scroll.1
        );
    }
}
